//! La interfaz completa contra una terminal en memoria, manejada solo con teclas. Las
//! respuestas de YouTube Music y del motor de audio son de mentira y llegan cuando la prueba lo
//! dice.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Cell;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Color, Modifier};
use unicode_width::UnicodeWidthStr;
use ytmusic_tui::app::{App, Focus, Look, Moment};
use ytmusic_tui::audio::{self, Command, Event};
use ytmusic_tui::config::{Config, Font};
use ytmusic_tui::image::{Picture, Tone};
use ytmusic_tui::library::Library;
use ytmusic_tui::model::{Collection, CollectionKind, Item, Track};
use ytmusic_tui::pictures::{self, Film, Source, Wanted};
use ytmusic_tui::shades::Shades;
use ytmusic_tui::ui;
use ytmusic_tui::window::Place;
use ytmusic_tui::youtube::{Error, Filter, Page, Reply, Request};

#[path = "ui/designs.rs"]
mod designs;
#[path = "ui/keyboard.rs"]
mod keyboard;
#[path = "ui/links.rs"]
mod links;
#[path = "ui/lyrics.rs"]
mod lyrics;
#[path = "ui/sections.rs"]
mod sections;
#[path = "ui/session.rs"]
mod session;

fn song(title: &str, secs: u64) -> Item {
    Item::Track(Arc::new(Track {
        id: title.into(),
        title: title.into(),
        artist: "Marea Alta".into(),
        album: "Costa Norte".into(),
        duration: (secs > 0).then(|| Duration::from_secs(secs)),
    }))
}

fn collection(kind: CollectionKind, title: &str) -> Item {
    Item::Collection(Arc::new(Collection { kind, id: title.into(), title: title.into(), detail: "2024".into() }))
}

fn songs() -> Page {
    Page {
        items: vec![song("Luz", 214), song("Faro", 187), song("夜の電車", 246), song("Corriente", 201)], more: None
    }
}

fn home() -> Page {
    let items = vec![
        Item::Heading("Selección rápida".into()),
        song("Sin duración", 0),
        song("Vagón 9", 167),
        Item::Heading("Álbumes nuevos".into()),
        collection(CollectionKind::Album, "Última estación"),
    ];
    Page { items, more: None }
}

/// Una carpeta para la biblioteca, que se borra al acabar la prueba.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ytmusic-tui-ui-{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed));
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Screen {
    folder: Folder,
    app: App,
    terminal: Terminal<TestBackend>,
    now: Instant,
    /// La última orden que recibió el motor de audio.
    audio: u32,
}

impl Screen {
    fn new(width: u16, height: u16) -> Self {
        Self::with(width, height, "")
    }

    fn with(width: u16, height: u16, config: &str) -> Self {
        let folder = Folder::new();
        Self {
            app: App::new(Config::parse(config).unwrap(), Library::open(Some(folder.0.clone()))),
            folder,
            terminal: Terminal::new(TestBackend::new(width, height)).unwrap(),
            now: Instant::now(),
            audio: 0,
        }
    }

    /// Con la configuración en un archivo, como en la aplicación.
    fn on_disk(width: u16, height: u16, config: &str) -> Self {
        let mut s = Self::new(width, height);
        s.file("config.toml", config);
        s.app.config = Config::load(&s.folder.0.join("config.toml")).unwrap();
        s.reply(Ok(songs()));
        s
    }

    /// Escribe un archivo con otro programa.
    fn file(&mut self, name: &str, text: &str) -> &mut Self {
        let path = self.folder.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        self
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.0.join(name)).unwrap()
    }

    /// El color de la última celda con ese texto.
    #[track_caller]
    fn color(&mut self, symbol: &str) -> Color {
        self.text();
        let cells = &self.terminal.backend().buffer().content;
        cells.iter().rfind(|c| c.symbol() == symbol).unwrap_or_else(|| panic!("no está {symbol:?}")).fg
    }

    /// Deja pasar el tiempo como el bucle principal, hasta que nada se mueva o `max` veces.
    fn run(&mut self, max: usize) -> usize {
        for n in 0..max {
            self.app.animate(self.now, |out| {
                out.fill(0.0);
                44_100
            });
            self.text();
            let Some(wait) = self.app.next_update(self.now) else { return n };
            assert!(!wait.is_zero(), "no puede volver a despertar sin dejar pasar tiempo");
            self.now += wait;
        }
        max
    }

    /// Cierra la aplicación y la vuelve a abrir con lo que haya guardado.
    fn restart(&mut self) -> &mut Self {
        self.app = App::new(Config::parse("").unwrap(), Library::open(Some(self.folder.0.clone())));
        self
    }

    /// Abre la fila `row` de la barra lateral.
    fn go(&mut self, row: usize) -> &mut Self {
        self.app.focus = Focus::Sidebar;
        self.press(KeyCode::Home);
        (0..row).for_each(|_| {
            self.press(KeyCode::Down);
        });
        self.press(KeyCode::Enter)
    }

    /// Con las canciones de `songs` en Home y el foco en ellas.
    fn with_songs(width: u16, height: u16) -> Self {
        let mut s = Self::new(width, height);
        s.reply(Ok(songs()));
        s.press(KeyCode::Tab);
        s
    }

    fn press(&mut self, code: KeyCode) -> &mut Self {
        self.app.key(&KeyEvent::from(code), self.now);
        self
    }

    fn write(&mut self, text: &str) -> &mut Self {
        text.chars().for_each(|c| {
            self.press(KeyCode::Char(c));
        });
        self
    }

    /// Abre el menú de personalizar en una fila.
    fn row(&mut self, look: Look) -> &mut Self {
        self.app.dialog = None;
        self.write("o");
        let (group, row) = look.place();
        (0..group).for_each(|_| {
            self.press(KeyCode::Tab);
        });
        (0..row).for_each(|_| {
            self.press(KeyCode::Down);
        });
        self.shows(&[look.name()])
    }

    fn wait(&mut self, secs: u64) -> &mut Self {
        self.now += Duration::from_secs(secs);
        self
    }

    /// El motor cumple lo que se le ha pedido y empieza a sonar.
    fn sound(&mut self) -> &mut Self {
        let mut at = None;
        for command in std::mem::take(&mut self.app.player.outbox) {
            match command {
                Command::Play { id, at: start, .. } | Command::Seek { id, at: start, .. } => {
                    (self.audio, at) = (id, Some(start));
                }
                Command::Resume => at = Some(self.app.player.position(self.now)),
                Command::Pause | Command::Stop => at = None,
                Command::Volume(_) | Command::Follow(_) => {}
            }
        }
        let at = at.expect("no se ha pedido que suene nada");
        self.tell(Event::Playing { at, length: None })
    }

    fn tell(&mut self, event: Event) -> &mut Self {
        self.app.hear(audio::Reply { id: self.audio, event }, self.now);
        self
    }

    /// Responde a la única petición pendiente y la devuelve.
    #[track_caller]
    fn reply(&mut self, result: Result<Page, Error>) -> Request {
        assert_eq!(self.app.outbox.len(), 1);
        let job = self.app.outbox.pop().unwrap();
        self.app.receive(Reply { id: job.id, result });
        job.request
    }

    fn text(&mut self) -> String {
        let (app, now) = (&self.app, self.now);
        self.terminal.draw(|f| ui::draw(f, app, now)).unwrap();
        self.terminal.backend().to_string()
    }

    #[track_caller]
    fn shows(&mut self, parts: &[&str]) -> &mut Self {
        let text = self.text();
        for part in parts {
            assert!(text.contains(part), "falta {part:?} en:\n{text}");
        }
        self
    }

    #[track_caller]
    fn hides(&mut self, part: &str) -> &mut Self {
        let text = self.text();
        assert!(!text.contains(part), "sobra {part:?} en:\n{text}");
        self
    }
}

#[test]
fn first_screen_has_the_three_areas() {
    let mut s = Screen::new(120, 34);
    s.shows(&["… Cargando"]);
    assert_eq!(s.reply(Ok(songs())), Request::home());
    s.shows(&[
        "Home",
        "Search",
        "Explore",
        "Your Library",
        "Liked Songs",
        "Recently Played",
        "Playlists",
        "Albums",
        "Artists",
        "Título",
        "Artista",
        "Álbum",
        "Duración",
        "Luz",
        "3:34",
        "Detenido",
        "Shuffle: no",
        "Repeat: no",
        "▇▇██  70%",
        "Nada en reproducción",
    ]);
}

#[test]
fn every_size_draws_without_panicking() {
    // Los límites de cada distribución y sus vecinos.
    for width in [1, 2, 39, 40, 41, 50, 51, 61, 65, 66, 71, 72, 73, 100, 200] {
        for height in [1, 2, 13, 14, 15, 21, 22, 23, 40, 60] {
            let mut s = Screen::new(width, height);
            s.text();
            s.reply(Ok(home()));
            s.press(KeyCode::Tab).press(KeyCode::Enter).text();
            s.press(KeyCode::End).text();
            s.write("c").text();
            s.write("/faro").text();
            s.press(KeyCode::Enter).text();
            s.reply(Err(Error::Timeout));
            s.write("?").text();
            s.press(KeyCode::Esc).write("g").text();
            s.press(KeyCode::Esc).go(PLAYLISTS).press(KeyCode::Enter).write("una").text();
            s.press(KeyCode::Enter).text();
            s.press(KeyCode::Down).write("d").text();
            s.press(KeyCode::Esc).write("v").text();
            s.app.animate(s.now, noise);
            s.text();
        }
    }
}

/// Un sonido con todas las frecuencias.
fn noise(out: &mut [f32]) -> u32 {
    out.fill(0.0);
    out[out.len() / 2] = 1.0;
    44_100
}

#[test]
fn the_visualizer_only_works_while_there_is_sound() {
    let mut s = Screen::with_songs(120, 34);
    let silence = |out: &mut [f32]| {
        out.fill(0.0);
        44_100
    };
    let frame = Duration::from_millis(34);
    s.press(KeyCode::Enter).sound().hides("▁▁ ▁▁");
    // Apagado, solo se despierta para el reloj.
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
    assert!(!s.app.animate(s.now, noise));
    s.write("v").shows(&["Visualizador: sí", "▁▁ ▁▁"]).hides("██ ██");
    for _ in 0..20 {
        s.now += frame;
        assert!(s.app.animate(s.now, noise));
        assert!(!s.app.animate(s.now, noise));
        s.text();
        assert!(s.app.next_update(s.now).unwrap() < frame);
    }
    s.shows(&["██ ██"]);
    // En pausa las barras bajan y después no despierta.
    s.press(KeyCode::Char(' '));
    let mut frames = 0;
    s.text();
    while s.app.next_update(s.now).is_some() {
        s.now += frame;
        assert!(s.app.animate(s.now, silence));
        s.text();
        frames += 1;
    }
    assert!((5..40).contains(&frames), "{frames} fotogramas");
    s.shows(&["En pausa", "▁▁ ▁▁"]).hides("██ ██");
    s.write("v").shows(&["Visualizador: no"]).hides("▁▁ ▁▁");
    // Donde no cabe, lo dice y tampoco despierta.
    let mut s = Screen::with(100, 14, "[visualizer]\nenabled = true");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().hides("▁▁ ▁▁");
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
    s.write("vv").shows(&["hace falta una ventana más alta"]);
}

#[test]
fn plays_from_a_list_and_time_advances() {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Down).press(KeyCode::Enter);
    s.shows(&["Cargando", "Marea Alta · Costa Norte", "0:00", "3:07"]);
    s.wait(9).shows(&["Cargando", "0:00"]).sound().shows(&["Reproduciendo", "0:00"]);
    s.wait(65).shows(&["1:05"]);
    s.press(KeyCode::Right).shows(&["1:15"]).press(KeyCode::Left).press(KeyCode::Left).shows(&["0:55"]);
    s.sound().press(KeyCode::Char(' ')).wait(30).shows(&["En pausa", "0:55"]);
    s.write("n").shows(&["En pausa", "0:00"]);
    s.press(KeyCode::Char(' ')).sound().wait(246).shows(&["Reproduciendo", "4:06"]);
    s.tell(Event::Ended).shows(&["Cargando", "Corriente", "0:00"]);
    s.sound().tell(Event::Buffering).shows(&["Cargando"]);
    s.tell(Event::Ended).shows(&["Detenido"]);
}

#[test]
fn a_song_that_cannot_play_says_why() {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Enter).sound().wait(20);
    s.tell(Event::Failed("YouTube no permite reproducirla: motivo".into()));
    s.shows(&["No suena", "Luz", "YouTube no permite reproducirla: motivo", "0:20"]);
    s.press(KeyCode::Char(' ')).shows(&["Cargando", "0:20"]).hides("motivo");
    s.sound().shows(&["Reproduciendo", "0:20"]);
}

#[test]
fn groups_are_titled_and_play_on_their_own() {
    let mut s = Screen::new(120, 34);
    s.reply(Ok(home()));
    s.press(KeyCode::Tab).shows(&["Selección rápida", "Álbumes nuevos", "Última estación"]);
    s.press(KeyCode::Enter).sound().wait(1000).shows(&["16:40", "?:??"]);
    assert_eq!(s.app.player.queue.len(), 2);
    // La selección salta los títulos en los dos sentidos.
    s.press(KeyCode::Down).press(KeyCode::Down);
    assert_eq!(s.app.view().selected, 4);
    s.press(KeyCode::Up);
    assert_eq!(s.app.view().selected, 2);
    s.press(KeyCode::Home);
    assert_eq!(s.app.view().selected, 1);
    s.press(KeyCode::End).press(KeyCode::Enter).shows(&["Álbum: Última estación", "… Cargando"]);
    assert_eq!(s.reply(Ok(songs())), Request::Browse("Última estación".into()));
    s.shows(&["Corriente"]).press(KeyCode::Esc).shows(&["Selección rápida"]);
    assert!(s.app.outbox.is_empty());
}

#[test]
fn modes_volume_and_likes() {
    let mut s = Screen::with_songs(120, 34);
    s.write("srr+-").shows(&["Shuffle: sí", "Repeat: una", "▇▇██  70%"]);
    s.write("---").shows(&[" 55%"]);
    s.press(KeyCode::Down).write("l").shows(&["♥ Faro"]);
    s.write("l").shows(&["Ya no te gusta: Faro"]).press(KeyCode::Down).hides("♥ Faro");
}

#[test]
fn every_shortcut_says_what_it_did() {
    let mut s = Screen::new(60, 20);
    s.reply(Ok(songs()));
    // El foco está en la barra lateral y no hay ninguna canción: aun así se ve la respuesta.
    for (key, notice) in [
        ("r", "Repetir: todo"),
        ("R", "Repetir: una"),
        ("s", "Aleatorio: sí"),
        ("+", "Volumen 75%"),
        (" ", "No hay nada que reproducir"),
        ("n", "No hay nada que reproducir"),
        ("l", "Elige una canción"),
        ("a", "Elige una canción"),
        ("t", "Tema: terminal-azul"),
    ] {
        s.write(key).shows(&[notice]);
    }
    s.press(KeyCode::Right).shows(&["No hay nada que reproducir"]);
    s.press(KeyCode::Down).hides("No hay nada que reproducir");
}

#[test]
fn shortcuts_work_from_the_help_and_after_leaving_the_search() {
    let mut s = Screen::with_songs(120, 34);
    s.write("?").shows(&["Canción siguiente"]).write("r").hides("Canción siguiente").shows(&["Repeat: todo"]);
    s.write("/r").shows(&["Esc: cerrar"]);
    let repeat = s.app.player.repeat;
    s.press(KeyCode::Esc).hides("Esc: cerrar").write("r");
    assert_ne!(s.app.player.repeat, repeat);
}

#[test]
fn the_terminal_theme_leaves_its_colors_alone() {
    let mut s = Screen::with_songs(120, 34);
    let backgrounds = |s: &mut Screen| {
        s.press(KeyCode::Enter).sound().wait(20).write("?").text();
        let mut seen: Vec<_> = s.terminal.backend().buffer().content.iter().map(|c| c.bg).collect();
        seen.dedup();
        s.press(KeyCode::Esc);
        seen
    };
    assert_eq!(backgrounds(&mut s), [Color::Reset]);
    s.write("ttt").shows(&["Tema: rojo"]);
    assert_eq!(backgrounds(&mut s), [Color::Rgb(0x0f, 0x0f, 0x0f)]);
}

#[test]
fn search_asks_for_each_category_when_it_is_opened() {
    let mut s = Screen::new(120, 34);
    s.reply(Ok(home()));
    s.write("/nqs").shows(&["nqs"]);
    assert!(!s.app.quit);
    (0..3).for_each(|_| {
        s.press(KeyCode::Backspace);
    });
    s.write("mrea").press(KeyCode::Home).press(KeyCode::Right).write("a").press(KeyCode::Enter);
    s.shows(&["Resultados de \"marea\"", "Canciones (…)", "… Cargando"]);
    let asked = |filter| Request::Search { query: "marea".into(), filter };
    assert_eq!(s.reply(Ok(Page { more: Some("sigue".into()), ..songs() })), asked(Filter::Songs));
    s.shows(&["Canciones (4+)", "Corriente"]);
    s.press(KeyCode::Tab);
    let artists = Page { items: vec![collection(CollectionKind::Artist, "Marea Alta")], more: None };
    assert_eq!(s.reply(Ok(artists)), asked(Filter::Artists));
    s.shows(&["Artistas (1)", "Nombre", "Tipo"]).press(KeyCode::Enter).shows(&["Artista: Marea Alta"]);
    s.reply(Ok(songs()));
    s.press(KeyCode::Esc).shows(&["Resultados de \"marea\""]);
    s.write("/").write("zzz").press(KeyCode::Enter);
    s.reply(Ok(Page::default()));
    s.shows(&["Sin resultados"]);
}

#[test]
fn long_lists_load_as_they_are_read() {
    let mut s = Screen::new(120, 34);
    let page = |from: usize, more: Option<&str>| Page {
        items: (from..from + 40).map(|i| song(&format!("Canción {i}"), 60)).collect(),
        more: more.map(Into::into),
    };
    s.reply(Ok(page(0, Some("a"))));
    s.press(KeyCode::Tab).press(KeyCode::Down);
    assert!(s.app.outbox.is_empty());
    s.press(KeyCode::End).shows(&["… Cargando", "Canción 39"]);
    // Mientras carga no se vuelve a pedir.
    s.press(KeyCode::Up).press(KeyCode::Down);
    // Si falla, lo cargado sigue ahí y Enter en el final reintenta.
    s.reply(Err(Error::Timeout));
    s.shows(&["Canción 39", "tarda demasiado", "Pulsa Enter"]).press(KeyCode::Enter);
    assert_eq!(s.reply(Ok(page(40, None))), Request::More { search: false, token: "a".into() });
    s.press(KeyCode::End).shows(&["Canción 79"]);
    assert!(s.app.outbox.is_empty());
}

#[test]
fn errors_are_shown_and_can_be_retried() {
    let mut s = Screen::new(120, 34);
    s.reply(Err(Error::Connection("no se encuentra el servidor".into())));
    s.shows(&["Sin conexión", "no se encuentra el servidor"]);
    s.press(KeyCode::Tab).press(KeyCode::Enter).shows(&["… Cargando"]);
    s.reply(Ok(songs()));
    s.shows(&["Corriente"]);
}

#[test]
fn an_answer_nobody_waits_for_is_ignored() {
    let mut s = Screen::new(120, 34);
    let late = s.app.outbox.pop().unwrap();
    s.press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Enter);
    assert!(!s.app.receive(Reply { id: late.id, result: Ok(songs()) }));
    s.hides("Corriente");
    assert_eq!(s.reply(Ok(home())), Request::explore());
    s.shows(&["Selección rápida"]);
}

#[test]
fn queue_can_be_filled_and_emptied() {
    let mut s = Screen::with_songs(120, 34);
    s.write("c").shows(&["Cola (0)", "La cola está vacía"]).press(KeyCode::Esc);
    assert_eq!(s.app.focus, Focus::Content);
    s.write("a").press(KeyCode::Down).write("a").shows(&["Añadida a la cola: Faro"]);
    s.write("c").shows(&["Cola (2)"]);
    s.press(KeyCode::Char(' ')).sound().shows(&["Reproduciendo"]);
    s.write("d").shows(&["Cola (1)", "Marea Alta · Costa Norte"]);
    s.write("d").shows(&["Cola (0)", "Detenido"]);
}

const LIKED: usize = 4;
const RECENT: usize = 5;
const PLAYLISTS: usize = 6;
const ALBUMS: usize = 7;
const ARTISTS: usize = 8;

#[test]
fn likes_and_history_are_still_there_after_a_restart() {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Down).write("l");
    s.go(RECENT).shows(&["Todavía no has reproducido nada"]);
    s.go(LIKED).shows(&["♥ Faro"]).press(KeyCode::Enter);
    s.go(RECENT).shows(&["♥ Faro", "Recently Played"]);
    s.restart().go(RECENT).shows(&["♥ Faro"]);
    s.go(LIKED).shows(&["♥ Faro", "Marea Alta", "3:07"]).write("l").shows(&["Ya no te gusta: Faro"]);
    s.restart().go(LIKED).shows(&["Todavía no has marcado canciones"]);
}

#[test]
fn a_playlist_from_beginning_to_end() {
    let mut s = Screen::with_songs(120, 34);
    // Se crea al guardar la primera canción, con un nombre lleno de atajos.
    s.write("g").shows(&["Guardar «Luz» en", "+ Nueva playlist"]).press(KeyCode::Enter);
    s.shows(&["Nueva playlist", "Enter: guardar"]).press(KeyCode::Enter).shows(&["Escribe un nombre"]);
    s.write("quédate n").press(KeyCode::Enter).shows(&["Añadida a quédate n: Luz"]);
    assert!(!s.app.quit);
    s.press(KeyCode::Down).write("g").press(KeyCode::Down).press(KeyCode::Enter).shows(&["Añadida a quédate n: Faro"]);
    s.write("g").press(KeyCode::Down).press(KeyCode::Enter).shows(&["Ya estaba en quédate n: Faro"]);
    // Está en la barra lateral, y suena entera.
    s.go(9).shows(&["Tu playlist: quédate n", "Luz", "Faro"]).hides("Corriente").press(KeyCode::Enter);
    assert_eq!(s.app.player.queue.len(), 2);
    s.write("d").shows(&["Quitada de la playlist: Luz"]);
    s.write("e").shows(&["Cambiar el nombre"]).write("oche").press(KeyCode::Enter);
    s.shows(&["Tu playlist: quédate noche", "La playlist se llama ahora"]);
    s.restart().go(PLAYLISTS).shows(&["+ Nueva playlist", "quédate noche", "En este PC"]);
    // Otra, desde la sección, que no puede llamarse igual.
    s.press(KeyCode::Enter).write("quédate noche").press(KeyCode::Enter).shows(&["Ya tienes una playlist"]);
    s.write(" 2").press(KeyCode::Enter).shows(&["Playlist creada: quédate noche 2"]);
    s.press(KeyCode::Down).press(KeyCode::Down).write("d").shows(&["¿Borrar «quédate noche»?", "Tiene 1 canción."]);
    s.press(KeyCode::Esc).write("d").press(KeyCode::Enter).shows(&["Playlist borrada: quédate noche"]);
    assert_eq!(s.app.library.playlists().iter().map(|p| &*p.name).collect::<Vec<_>>(), ["quédate noche 2"]);
    // Desde la barra lateral también, aunque sea la que está abierta.
    s.go(9).shows(&["Esta playlist está vacía"]);
    s.app.focus = Focus::Sidebar;
    s.write("d").press(KeyCode::Enter).shows(&["Playlist borrada: quédate noche 2", "+ Nueva playlist"]);
    assert!(s.app.library.playlists().is_empty() && s.app.side < 9);
}

#[test]
fn albums_and_artists_can_be_saved() {
    let mut s = Screen::new(120, 34);
    s.reply(Ok(home()));
    s.go(ALBUMS).shows(&["Todavía no has guardado álbumes"]);
    s.go(ARTISTS).shows(&["Todavía no has guardado artistas"]);
    s.go(0);
    s.reply(Ok(home()));
    s.press(KeyCode::End).write("g").shows(&["Guardado en tu biblioteca: Última estación"]);
    s.restart().go(3).shows(&["Playlists", "+ Nueva playlist", "Álbumes", "Última estación"]);
    s.go(ALBUMS).shows(&["Última estación"]).press(KeyCode::Enter);
    s.app.outbox.drain(..1);
    assert_eq!(s.reply(Ok(songs())), Request::Browse("Última estación".into()));
    s.shows(&["Corriente"]).press(KeyCode::Esc).write("d").shows(&["Quitado de tu biblioteca", "Todavía no has"]);
    s.write("d").shows(&["Aquí no hay nada que quitar"]);
}

#[test]
fn the_sidebar_reaches_the_playlists_in_any_window() {
    for height in [14, 20, 34] {
        let mut s = Screen::new(100, height);
        for i in 0..30 {
            s.app.library.create(&format!("Lista {i}")).unwrap();
        }
        s.press(KeyCode::End).shows(&["▸ Lista 29"]).press(KeyCode::Enter).shows(&["Tu playlist: Lista 29"]);
        s.app.focus = Focus::Sidebar;
        s.press(KeyCode::Home).shows(&["▸ Home"]);
    }
}

#[test]
fn help_lists_the_configured_keys() {
    let mut s = Screen::with(100, 40, "[keys]\nnext = \"f9\"");
    s.write("?").shows(&["F9", "Canción siguiente", "Ctrl+c"]).press(KeyCode::Esc).hides("Canción siguiente");
    // En una terminal baja se llega a la última línea.
    let mut s = Screen::new(60, 14);
    s.write("?").hides("Salir");
    (0..60).for_each(|_| {
        s.press(KeyCode::Down);
        s.text();
    });
    s.shows(&["Salir"]);
}

#[test]
fn narrow_terminals_show_one_panel() {
    let mut s = Screen::new(60, 20);
    s.reply(Ok(songs()));
    s.shows(&["Your Library"]).hides("Título");
    s.press(KeyCode::Tab).shows(&["Título"]).hides("Your Library");
}

#[test]
fn a_second_only_changes_the_player_bar() {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Enter).sound().text();
    let before = s.terminal.backend().buffer().clone();
    s.wait(1).text();
    let changed = before.diff(s.terminal.backend().buffer());
    assert!((1..=2).contains(&changed.len()), "cambiaron {} celdas", changed.len());
}

#[test]
fn own_themes_are_files_and_come_after_the_others() {
    let mut s = Screen::on_disk(120, 34, "[theme]\nname = \"verde\"\n");
    s.file("themes/Atardecer.toml", "[theme]\nbase = \"nord\"\naccent = \"#ff8800\"\n[layout]\nborders = \"double\"\n");
    s.file("themes/roto.toml", "[theme]\naccent = \"naranja\"\n").file("themes/notas.txt", "no es un tema");
    s.write("t").shows(&["Tema: Atardecer", "╔"]);
    assert_eq!(s.app.config.theme.background, Color::Rgb(0x2e, 0x34, 0x40));
    assert_eq!(s.color("▸"), Color::Rgb(0xff, 0x88, 0));
    assert_eq!(s.read("config.toml"), "[theme]\nname = \"Atardecer\"\n");
    // El que tiene un error se salta y se dice cuál es.
    s.write("t").shows(&["Tema: terminal ·", "roto.toml", "╭"]);
}

#[test]
fn colors_changed_in_the_menu_make_a_theme_of_your_own() {
    let mut s = Screen::on_disk(120, 40, "[theme]\nname = \"nord\"\n");
    s.write("o").shows(&["Personalizar", "Tema", "nord", "Animación"]);
    s.press(KeyCode::Down).press(KeyCode::Enter).shows(&["Colores de nord", "Fondo", "#2e3440"]);
    (0..3).for_each(|_| {
        s.press(KeyCode::Down);
    });
    // Lo que no es un color se dice y no se guarda.
    s.press(KeyCode::Enter).write("zz").press(KeyCode::Enter).shows(&["Color principal", "color desconocido"]);
    s.press(KeyCode::Esc).press(KeyCode::Enter);
    (0..7).for_each(|_| {
        s.press(KeyCode::Backspace);
    });
    s.write("#ff8800").press(KeyCode::Enter).shows(&["Colores de mi-tema", "a partir de nord", "#ff8800"]);
    assert_eq!(s.color("▸"), Color::Rgb(0xff, 0x88, 0));
    let file = s.read("themes/mi-tema.toml");
    assert!(file.contains("base = \"nord\"\n") && file.contains("\naccent = \"#ff8800\""), "{file}");
    assert_eq!(s.read("config.toml"), "[theme]\nname = \"mi-tema\"\n");
    // Se puede quitar, y vuelve el del tema del que parte.
    s.press(KeyCode::Delete).shows(&["#88c0d0"]);
    assert!(s.read("themes/mi-tema.toml").contains("\n# accent = \"#ff8800\""));
    // Las flechas recorren los colores, también los degradados.
    s.press(KeyCode::End);
    (0..6).for_each(|_| {
        s.press(KeyCode::Up);
    });
    s.press(KeyCode::Left).press(KeyCode::Left).press(KeyCode::Left).shows(&["#1db954, #fabd2f, #ff5a50"]);
    assert!(s.read("themes/mi-tema.toml").contains("\nvisualizer = [\"#1db954\", \"#fabd2f\", \"#ff5a50\"]"));
    s.press(KeyCode::Esc).shows(&["Personalizar"]).press(KeyCode::Esc).hides("Personalizar");
}

#[test]
fn every_row_of_the_menu_changes_something_and_goes_back() {
    let mut s = Screen::on_disk(120, 40, "");
    let before = s.text();
    s.write("v").file("fondos/a.png", "").file("fondos/dibujo.txt", "(-_-)");
    s.app.pictures.cell = Some((10, 20));
    // Como en la ventana propia: así se puede cambiar todo.
    s.app.place = Place::Own;
    for (look, name) in Look::GROUPS.into_iter().flat_map(|(_, rows)| rows).copied() {
        // Las que abren otra cosa no tienen valores que recorrer; la ventana se prueba aparte.
        if matches!(look, Look::Colors | Look::NewTheme | Look::File | Look::Keys | Look::Lyrics | Look::Window) {
            continue;
        }
        s.row(look);
        let mut seen = vec![s.app.look(look)];
        loop {
            s.press(KeyCode::Right).shows(&[name]);
            let value = s.app.look(look);
            if value == seen[0] {
                break;
            }
            // Letras instaladas puede haber muchas.
            let few = seen.len() < 20 || look == Look::Font;
            assert!(!seen.contains(&value) && few, "{name}: {seen:?} y {value}");
            seen.push(value);
            // Estas no dan la vuelta.
            if matches!(look, Look::BarsHeight | Look::LyricsOffset) {
                s.press(KeyCode::Left);
                break;
            }
        }
    }
    s.app.place = Place::Terminal;
    s.press(KeyCode::Esc).write("v").press(KeyCode::Down).press(KeyCode::Up);
    let after = s.text();
    // Lo que hay detrás de un carácter doble no se ve.
    let seen = |line: &str| line.split("Hidden").next().map(String::from);
    let changed: Vec<_> = before.lines().zip(after.lines()).filter(|(a, b)| seen(a) != seen(b)).collect();
    assert!(changed.is_empty(), "{changed:#?}");
    let saved = Config::parse(&s.read("config.toml")).unwrap();
    assert_eq!((saved.theme.name.as_str(), saved.visualizer.enabled), ("terminal", false));
}

#[test]
fn some_values_can_be_written() {
    let mut s = Screen::on_disk(100, 30, "[ui]\nfps = 70\n");
    s.row(Look::Frames);
    // Las flechas van al siguiente de los suyos aunque se parta de otro.
    s.press(KeyCode::Right).shows(&["Fotogramas por segundo de todo", " 75 "]).press(KeyCode::Left).shows(&[" 60 "]);
    s.press(KeyCode::Enter).shows(&["Un número entre 10 y 240"]);
    let write = |s: &mut Screen, text: &str| {
        for _ in 0..20 {
            s.press(KeyCode::Backspace);
        }
        s.write(text).press(KeyCode::Enter);
    };
    write(&mut s, "999");
    s.shows(&["ui.fps: debe estar entre 10-240", "999"]);
    write(&mut s, "mil");
    s.shows(&["Escribe un número"]);
    write(&mut s, "144");
    s.shows(&["Personalizar", " 144 "]);
    assert_eq!(s.read("config.toml"), "[ui]\nfps = 144\n");
    s.press(KeyCode::Enter).press(KeyCode::Esc).shows(&["Personalizar", " 144 "]);

    // Lo que va con cada tema se guarda en él.
    s.row(Look::SceneDensity).press(KeyCode::Enter);
    write(&mut s, "77");
    s.shows(&["Personalizar", " 77 % "]);
    assert!(s.read("themes/terminal.toml").contains("\n[scene]\ndensity = 77\n"));
}

#[test]
fn the_font_belongs_to_the_own_window() {
    let mut s = Screen::on_disk(110, 34, "");
    // En una terminal cualquiera se explica por qué no se puede y se ofrece la ventana.
    s.row(Look::Font).shows(&["de la terminal"]).press(KeyCode::Right);
    if !cfg!(windows) {
        s.shows(&["eso se cambia en los ajustes de la terminal"]);
        s.row(Look::Window).press(KeyCode::Enter).shows(&["La ventana propia solo está en Windows"]);
        assert!(!s.app.reopen);
    } else {
        s.shows(&["Ventana propia", "los pone tu terminal", "Enter: abrirla"]);
        s.press(KeyCode::Esc);
        assert!(!s.app.reopen && !s.app.config.window.own);
        s.row(Look::Window).press(KeyCode::Enter).press(KeyCode::Enter);
        assert!(s.app.config.window.own && std::mem::take(&mut s.app.reopen));
    }
    // En ella, cada cambio se manda a la ventana.
    s.app.place = Place::Own;
    s.app.restyle = false;
    s.row(Look::FontSize).shows(&["automático"]).press(KeyCode::Right).shows(&["8 puntos"]);
    assert!(std::mem::take(&mut s.app.restyle));
    s.row(Look::Font).press(KeyCode::Enter).write("Cascadia Code").press(KeyCode::Enter).shows(&["Cascadia Code"]);
    assert_eq!(s.app.style().font, Font { name: "Cascadia Code".into(), size: 8 });
    s.press(KeyCode::Enter).write(&"x".repeat(32)).press(KeyCode::Enter).shows(&["font.name"]).press(KeyCode::Esc);
    s.row(Look::Opacity).press(KeyCode::Left).shows(&["90 %"]);
    assert_eq!(s.app.style().window.opacity, 90);
    // Al decir que no, se quita el perfil.
    s.app.config.window.own = true;
    s.row(Look::Window).press(KeyCode::Right);
    assert_eq!(s.app.forget, cfg!(windows));
}

#[test]
fn the_own_window_paints_the_background_itself() {
    let mut s = Screen::on_disk(100, 30, "[theme]\nname = \"nord\"\n[background]\nstrength = 50\n");
    s.file("fondos/a.png", "").row(Look::Background).press(KeyCode::Right).press(KeyCode::Esc);
    let asks = |s: &mut Screen| {
        s.text();
        s.app.ask_pictures().iter().any(|wanted| matches!(wanted.source, Source::File { .. }))
    };
    assert!(asks(&mut s));
    s.app.place = Place::Own;
    assert!(!asks(&mut s));
    let style = s.app.style();
    assert_eq!((style.background, style.strength), (Some([0x2e, 0x34, 0x40]), 50));
    assert_eq!(style.image, Some(s.folder.0.join("fondos/a.png")));
    // Un color de fondo la taparía.
    // La fila elegida va con los colores al revés.
    let covers = |cell: &&Cell| cell.bg != Color::Reset && !cell.modifier.contains(Modifier::REVERSED);
    // Las que tapa «夜の電車» se quedan como estaban.
    s.text();
    assert!(s.terminal.backend().buffer().content.iter().filter(covers).count() <= 4);
    s.app.config.background.native = false;
    assert!(asks(&mut s));
    assert_eq!(s.app.style().image, None);
}

#[test]
fn the_volume_is_drawn_and_shown_large_for_a_moment() {
    let mut s = Screen::with_songs(110, 34);
    s.shows(&["▁▁▂▂▃▃▄▄▅▅▆▆▇▇██  70%"]).hides("Volumen");
    s.write("+").shows(&["Volumen 75%", " 75%"]);
    let left = s.app.next_update(s.now).unwrap();
    s.now += left;
    s.hides("Volumen 75%");
    assert_eq!(s.app.next_update(s.now), None);
    let lit = |style: &str, volume: u8| {
        let mut s =
            Screen::with(110, 34, &format!("[player]\ninitial_volume = {volume}\n[volume]\npopup = false\n{style}"));
        let text = s.text();
        text.lines().find(|line| line.contains("Detenido")).unwrap().to_owned()
    };
    for (style, volume, expected) in [
        ("style = \"bars\"\nwidth = 10", 50, "┃┃┃┃┃╎╎╎╎╎  50%"),
        ("style = \"blocks\"\nwidth = 10", 45, "████▌░░░░░  45%"),
        ("style = \"slider\"\nwidth = 10", 30, "━━●───────  30%"),
        ("style = \"dots\"\nwidth = 10", 100, "●●●●●●●●●● 100%"),
        ("style = \"ascii\"\nwidth = 5", 0, "[-----]   0%"),
        ("style = \"ascii\"\nwidth = 10\npercent = false", 1, "[#---------] ╮"),
        ("style = \"text\"", 40, "Vol: 40%"),
        ("filled = \"░▒▓█\"\nempty = \" \"\nwidth = 4", 75, "░▒▓   75%"),
    ] {
        let line = lit(style, volume);
        assert!(line.contains(expected), "{style}: {line}");
    }
    // Donde no cabe, queda el número.
    let mut s = Screen::with(45, 30, "");
    s.shows(&["V:70%"]);
}

#[test]
fn the_background_is_chosen_with_a_sample() {
    let mut s = Screen::on_disk(110, 34, "[theme]\nname = \"nord\"\n");
    s.file("fondos/a.png", "").file("fondos/b.gif", "");
    s.row(Look::Background).press(KeyCode::Enter).shows(&["Imagen del tema nord", "Ninguna", "✓", "a.png", "b.gif"]);
    s.press(KeyCode::Down).shows(&["Abriendo la imagen"]);
    let wanted = s.app.ask_pictures().remove(0);
    assert_eq!(wanted.source, Source::Sample(s.folder.0.join("fondos/a.png")));
    let film = picture(wanted.width, wanted.height);
    s.app.picture(pictures::Reply { wanted, film: Ok(Arc::new(film)) });
    s.shows(&["▌▌▌"]).press(KeyCode::Down).hides("▌▌▌");
    let wanted = s.app.ask_pictures().remove(0);
    s.app.picture(pictures::Reply { wanted, film: Err("está roto".into()) });
    s.shows(&["No se puede usar: está roto"]).press(KeyCode::Up).press(KeyCode::Enter);
    s.shows(&["El tema nord se queda con esta imagen"]).press(KeyCode::Right).shows(&["50 %"]);
    let file = s.read("themes/nord.toml");
    assert!(file.contains("image = \"fondos/a.png\"") && file.contains("strength = 50"), "{file}");
    // Cada tema tiene la suya.
    s.press(KeyCode::Esc).shows(&["Personalizar", "a.png"]).press(KeyCode::Esc).write("t");
    s.row(Look::Background).shows(&["ninguna"]);
    // Una del equipo se copia en la carpeta.
    s.file("fotos/playa.png", "x");
    let photo = s.folder.0.join("fotos/playa.png");
    s.app.browsed(&photo);
    s.shows(&["El tema dracula se queda con esta imagen", "playa.png"]);
    assert_eq!(
        (s.app.config.background.image.as_str(), s.read("fondos/playa.png").as_str()),
        ("fondos/playa.png", "x")
    );
}

#[test]
fn transitions_go_from_one_thing_to_another() {
    let options = "[ui]\nfps = 20\nlist_covers = 0\n[animations]\nenabled = true\nborder = false\nplaying = []\n\
                   [transitions]\nduration = 400\nsection = \"wipe\"\ntab = \"slide\"\nload = \"type\"\n\
                   dialog = \"dissolve\"\nsong = \"wipe\"\ntheme = \"wipe\"";
    let mut s = Screen::with(100, 30, options);
    // Al abrirla no hay nada de antes.
    s.shows(&["Cargando"]);
    s.reply(Ok(songs()));
    // El último de sus fotogramas es igual que sin animaciones, y después no despierta más.
    let quiet = |s: &mut Screen| {
        let frames = s.run(40);
        assert!((5..12).contains(&frames), "{frames} fotogramas");
        assert_eq!(s.app.next_update(s.now), None);
    };
    s.shows(&["Luz"]).hides("Faro");
    quiet(&mut s);
    s.shows(&["Luz", "Faro"]).hides("███");
    // Otra sección: a la izquierda ya está la nueva, y a la derecha sigue la de antes.
    s.go(6).shows(&["▓█▓", "3:34"]);
    quiet(&mut s);
    s.hides("3:34").hides("▓").shows(&["Nueva playlist"]);
    // Un cuadro que se abre y se cierra.
    s.write("?");
    quiet(&mut s);
    s.shows(&["Ir al principio"]).press(KeyCode::Esc);
    s.text();
    quiet(&mut s);
    s.hides("Ir al principio");
    // Un cambio de tema en mitad de otro, y otro tamaño de ventana.
    s.write("t").text();
    s.write("t").text();
    s.terminal.backend_mut().resize(80, 24);
    s.text();
    assert_eq!(s.app.next_update(s.now), None);
    // Apagadas no hay ni un fotograma de más.
    let mut s = Screen::with_songs(100, 30);
    s.go(6).shows(&["Nueva playlist"]).write("t").write("?").text();
    assert_eq!(s.app.next_update(s.now), None);
}

#[test]
fn something_can_move_behind() {
    let mut s =
        Screen::with(100, 30, "[ui]\nlist_covers = 0\n[scene]\nname = \"plasma\"\ndensity = 50\ncharacters = \"@\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab);
    let marks = |s: &mut Screen| s.text().matches('@').count();
    // Quieto sin música, y nunca pegado a un texto.
    assert!(marks(&mut s) > 300);
    assert_eq!(s.app.next_update(s.now), None);
    let text = s.text();
    assert!(!text.contains("@Luz") && !text.contains("Luz@") && !text.contains("@│"), "{text}");
    let before = s.press(KeyCode::Enter).sound().text();
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1) / 60));
    s.now += Duration::from_millis(100);
    assert!(s.app.animate(s.now, noise));
    assert_ne!(s.text(), before);
    s.press(KeyCode::Char(' ')).text();
    assert_eq!(s.app.next_update(s.now), None);
    // Si se pide, se mueve siempre.
    let mut s = Screen::with(100, 30, "[scene]\nname = \"snow\"\nalways = true");
    s.reply(Ok(songs()));
    assert_eq!(s.run(10), 10);
    // Uno de la persona; si no vale, se dice.
    let mut s = Screen::on_disk(100, 30, "");
    s.file("fondos/gato.txt", "(=^.^=)\n---\n(=-.-=)").row(Look::Scene).press(KeyCode::Left).shows(&["gato"]);
    s.press(KeyCode::Esc).shows(&["(=^.^=)"]);
    s.file("fondos/gato.txt", "");
    assert!(s.app.reload());
    s.shows(&["No se puede usar fondos/gato.txt: el archivo está vacío"]).hides("(=^.^=)");
}

#[test]
fn the_screen_can_be_arranged() {
    let layout = |text: &str| {
        let mut s = Screen::with(120, 34, &format!("[search]\nbar = true\n[layout]\n{text}"));
        s.reply(Ok(songs()));
        s
    };
    let line = |s: &mut Screen, text: &str| s.text().lines().position(|l| l.contains(text));
    let mut s = layout("rows = [\"player\", \"panels\", \"search\"]\npanels = [\"content\", \"sidebar\"]");
    assert_eq!(
        [line(&mut s, "Detenido"), line(&mut s, "Home"), line(&mut s, "Search ─")],
        [Some(0), Some(5), Some(31)]
    );
    s.shows(&["╮╭ Library"]);
    s.shows(&["Pulsa / para buscar", "Ayuda: ?"]).write("/faro").press(KeyCode::Enter).hides("Pulsa / para buscar");
    // Sin barra lateral se llega a ella con Tab.
    let mut s = layout("rows = [\"panels\"]\npanels = [\"content\"]\ncolumns = [\"artist\", \"title\"]");
    s.hides("Luz").shows(&["Library"]).press(KeyCode::Tab).shows(&["Luz"]).hides("Library").hides("3:34");
    let text = s.text();
    let head = text.lines().nth(1).unwrap();
    assert!(head.find("Artista") < head.find("Título"), "{text}");
    // Sin reproductor, un error se lee en el borde.
    s.press(KeyCode::Enter).sound().tell(Event::Failed("motivo".into())).shows(&["motivo"]);
    s.hides("Pulsa");
    // En una línea.
    let mut s = layout("player = \"compact\"\nborders = \"none\"");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().wait(5).hides("│");
    let text = s.text();
    let last = text.lines().last().unwrap();
    assert!(["▶", "Luz · Marea Alta", "0:05 ━", "3:34"].iter().all(|part| last.contains(part)), "{text}");
}

#[test]
fn any_arrangement_draws_at_any_size() {
    let configs = [
        "[search]\nbar = true\nwidth = 160\nrows = 20\n\
         [layout]\nrows = [\"player\", \"visualizer\", \"panels\", \"search\"]\npanels = [\"content\", \"sidebar\"]\n\
         sidebar_width = 80\n[visualizer]\nenabled = true\nstyle = \"mirror\"\nheight = 3\nbar_width = 8\nbar_gap = 0",
        "[layout]\nrows = [\"panels\", \"visualizer\"]\npanels = [\"content\"]\ncolumns = [\"title\"]\n\
         [visualizer]\nenabled = true\nstyle = \"line\"\n[animations]\nenabled = true\n\
         [theme]\nborder_active = [\"#ff0000\", \"#0000ff\"]",
        "[layout]\nplayer = \"compact\"\ncolumns = [\"album\", \"duration\", \"title\", \"number\", \"artist\"]\n\
         [symbols]\nprogress_head = \"●\"\nplaying = \"夜\"\n[animations]\nenabled = true\nplaying = [\"夜\", \"\"]",
    ];
    for config in configs {
        for width in [1, 39, 40, 41, 61, 65, 71, 72, 73, 100, 200] {
            for height in [1, 13, 14, 15, 21, 40] {
                let mut s = Screen::with(width, height, config);
                s.reply(Ok(home()));
                s.run(8);
                s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
                s.app.animate(s.now, noise);
                s.run(8);
                s.write("/faro").text();
                s.press(KeyCode::Esc).write(":").text();
                s.write("play faro 2 ").press(KeyCode::Down).text();
                s.press(KeyCode::Esc).write("o").text();
                s.press(KeyCode::Down).press(KeyCode::Enter).text();
                s.press(KeyCode::Enter).text();
            }
        }
    }
}

#[test]
fn animations_only_wake_while_something_plays_or_loads() {
    let on = "[animations]\nenabled = true\n[theme]\nborder_active = [\"#ff0000\", \"#0000ff\"]\n\
              [ui]\nfps = 10\nlist_covers = 0\n[transitions]\nsong = \"none\"";
    let mut s = Screen::with(120, 34, on);
    // Mientras carga se mueve su dibujo; cuando llega, la lista aparece y todo se queda quieto.
    s.shows(&["|  A ", "Cargando"]);
    assert_eq!(s.run(30), 30);
    s.reply(Ok(Page { items: (0..20).map(|i| song(&format!("Canción {i}"), 60)).collect(), more: None }));
    s.hides("Canción 19");
    assert!((2..6).contains(&s.run(30)));
    s.shows(&["Canción 19"]);
    assert_eq!(s.app.next_update(s.now), None);
    // Sonando se mueven la marca y el borde.
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().hides("Título ▶");
    let frame = Duration::from_millis(100);
    s.run(1);
    let (first, corner) = (s.text(), s.color("╭"));
    for _ in 0..3 {
        assert!(s.app.next_update(s.now).unwrap() <= frame);
        s.run(1);
    }
    assert_ne!(first, s.text());
    assert_ne!(corner, s.color("╭"));
    // En pausa, nada: ni despierta ni cambia.
    s.press(KeyCode::Char(' ')).text();
    assert_eq!(s.app.next_update(s.now), None);
    let paused = s.text();
    s.wait(5);
    s.app.animate(s.now, noise);
    assert_eq!(s.text(), paused);
    // Apagadas, solo queda el reloj.
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Enter).sound().shows(&["▶ Luz"]);
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
}

#[test]
fn long_titles_slide_only_with_animations() {
    let long = "Una canción con un título larguísimo que no cabe de ninguna manera en una ventana pequeña";
    let mut s = Screen::with(50, 20, "[ui]\nfps = 10\n[animations]\nenabled = true");
    s.reply(Ok(Page { items: vec![song(long, 600)], more: None }));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.run(5);
    s.shows(&["│ Una canción con"]);
    s.run(80);
    s.hides("│ Una canción con").shows(&["Reproduciendo"]);
    s.press(KeyCode::Char(' ')).shows(&["│ Una canción con", "…"]);
}

#[test]
fn changes_made_in_the_files_are_applied_without_closing() {
    let mut s = Screen::on_disk(120, 34, "[theme]\nname = \"nord\"\n");
    assert!(!s.app.reload());
    s.file("themes/mio.toml", "[theme]\nbase = \"claro\"\n");
    s.file("config.toml", "[theme]\nname = \"mio\"\n[player]\nvolume_step = 20\n[visualizer]\nenabled = true\n");
    assert!(s.app.reload());
    s.shows(&["Se han aplicado los cambios", "▁▁ ▁▁"]).write("+").shows(&["Volumen 90%"]);
    assert_eq!(s.app.config.theme.background, Color::Rgb(0xfa, 0xf6, 0xee));
    assert!(!s.app.reload());
    // También los de un tema o de su base.
    s.file("themes/mio.toml", "[theme]\nbase = \"claro\"\n[symbols]\nselected = \"»\"\n");
    assert!(s.app.reload());
    s.shows(&["» Home"]);
    // Un error se explica y lo que se ve sigue como estaba.
    s.file("themes/mio.toml", "[theme]\nbase = \"claro\"\n\nborder = \n");
    assert!(s.app.reload());
    s.shows(&["No se han aplicado tus cambios", "mio.toml", "línea 4", "» Home"]);
    // Al arreglarlo, el cuadro se cierra solo.
    s.file("themes/mio.toml", "[theme]\nbase = \"claro\"\n");
    assert!(s.app.reload());
    s.hides("línea 4").shows(&["▸ Home"]);
    // Lo cambiado con el teclado no cuenta como un cambio de fuera.
    s.file("themes/mio.toml", "").write("t");
    assert!(!s.app.reload());
}

#[test]
fn the_cover_of_the_song_is_in_the_sidebar() {
    let mut s = Screen::with(120, 34, "[ui]\nlist_covers = 0");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab);
    s.shows(&["Playlists ─"]);
    assert!(s.app.ask_pictures().is_empty());
    s.press(KeyCode::Enter).text();
    let asked = s.app.ask_pictures();
    let [cover] = &*asked else { panic!("{asked:?}") };
    assert_eq!((&cover.source, cover.width, cover.height), (&Source::Cover("Luz".into()), 22, 11));
    // Se pide una vez, y otra si cambia la canción o el hueco.
    s.text();
    assert!(s.app.ask_pictures().is_empty());
    let film = || Ok(Arc::new(picture(22, 11)));
    assert!(s.app.picture(pictures::Reply { wanted: cover.clone(), film: film() }));
    assert_eq!(s.color("▌"), Color::Rgb(250, 10, 10));
    s.write("n").hides("▌");
    let next = s.app.ask_pictures().remove(0);
    assert_eq!(next.source, Source::Cover("Faro".into()));
    // La que llega tarde ya no vale, y la que falla no deja un hueco sin explicar.
    assert!(!s.app.picture(pictures::Reply { wanted: cover.clone(), film: film() }));
    s.hides("▌").hides("Sin portada");
    assert!(s.app.picture(pictures::Reply { wanted: next, film: Err("no".into()) }));
    s.shows(&["Sin portada"]);
    // Un vídeo, que no tiene álbum, es apaisado.
    let video = Track {
        id: "Vídeo".into(),
        title: "Vídeo".into(),
        artist: "Marea Alta".into(),
        album: "".into(),
        duration: None,
    };
    let mut s = Screen::with(120, 34, "[ui]\nlist_covers = 0");
    s.reply(Ok(Page { items: vec![Item::Track(Arc::new(video))], more: None }));
    s.press(KeyCode::Tab).press(KeyCode::Enter).text();
    let wide = s.app.ask_pictures().remove(0);
    assert_eq!((wide.width, wide.height), (22, 6));

    // Con poco sitio se queda la lista, y se puede quitar.
    let mut s = Screen::with(100, 20, "[ui]\nlist_covers = 0");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).text();
    assert!(s.app.ask_pictures().is_empty());
    let mut s = Screen::with(120, 34, "[ui]\nshow_covers = false\nlist_covers = 0");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).shows(&["Playlists ─"]);
    assert!(s.app.ask_pictures().is_empty());
}

#[test]
fn every_song_of_a_list_has_its_cover_beside() {
    let mut s = Screen::with(120, 31, "[ui]\nshow_covers = false");
    s.reply(Ok(Page { items: (0..20).map(|i| song(&format!("Canción {i}."), 60)).collect(), more: None }));
    s.press(KeyCode::Tab);
    let row = |s: &mut Screen, text: &str| s.text().lines().position(|l| l.contains(text));
    assert_eq!([row(&mut s, "Canción 0."), row(&mut s, "Canción 1.")], [Some(3), Some(6)]);
    // Solo se piden las que se ven, y una vez.
    let [wanted] = &*s.app.ask_pictures() else { panic!() };
    let Source::List(ids) = &wanted.source else { panic!("{wanted:?}") };
    assert_eq!((ids.len(), &*ids[0], wanted.width, wanted.height), (8, "Canción 0.", 6, 3));
    s.text();
    assert!(s.app.ask_pictures().is_empty());
    let arrives = |s: &mut Screen, wanted: &Wanted, id: &str, ok: bool| {
        let film = if ok { Ok(Arc::new(picture(wanted.width, wanted.height))) } else { Err("no".into()) };
        s.app.picture(pictures::Reply {
            wanted: Wanted { source: Source::List(vec![id.into()]), ..wanted.clone() },
            film,
        })
    };
    assert!(arrives(&mut s, wanted, "Canción 0.", true) && arrives(&mut s, wanted, "Canción 2.", true));
    assert!(arrives(&mut s, wanted, "Canción 1.", false));
    let covers = |s: &mut Screen| {
        let text = s.text();
        text.lines().enumerate().filter(|(_, l)| l.contains("▌▌▌▌")).map(|(y, _)| y).collect::<Vec<_>>()
    };
    assert_eq!(covers(&mut s), [2, 3, 4, 8, 9, 10]);
    // La que suena se marca junto al título, porque no hay números.
    s.press(KeyCode::Enter).sound().shows(&["▌ ▶ Canción 0."]);
    // Al bajar se piden las nuevas, y la última fila se ve entera.
    (0..8).for_each(|_| {
        s.press(KeyCode::Down);
    });
    s.shows(&["Canción 8."]).hides("Canción 1.");
    let next = s.app.ask_pictures();
    assert!(
        matches!(&next[..], [Wanted { source: Source::List(ids), .. }] if ids.iter().any(|id| **id == *"Canción 8."))
    );
    // De otro tamaño ya no valen.
    s.app.config.ui.list_covers = 2;
    s.press(KeyCode::Home);
    assert!(covers(&mut s).is_empty());
    let small = s.app.ask_pictures().remove(0);
    assert_eq!((small.width, small.height), (4, 2));
    assert!(!arrives(&mut s, wanted, "Canción 0.", true) && arrives(&mut s, &small, "Canción 0.", true));
    // Ni las hechas con caracteres si la terminal sabe pintarlas.
    s.app.pictures.cell = Some((10, 20));
    s.text();
    assert_eq!(s.app.ask_pictures().remove(0).cell, Some((10, 20)));
    s.app.config.ui.sharp_images = false;
    assert_eq!(covers(&mut s), [2, 3]);
    // Sin sitio, sin canciones o sin quererlas, la lista es la de siempre.
    let plain = |width, config, page| {
        let mut s = Screen::with(width, 34, config);
        s.reply(Ok(page));
        s.press(KeyCode::Tab).shows(&["#"]);
        assert!(s.app.ask_pictures().is_empty());
    };
    plain(50, "", songs());
    plain(120, "", Page { items: vec![collection(CollectionKind::Album, "Última estación")], more: None });
    plain(120, "[ui]\nlist_covers = 0", songs());
}

#[test]
fn the_home_starts_with_songs_like_the_ones_that_sound() {
    let mut s = Screen::with_songs(120, 60);
    assert!(s.app.outbox.is_empty());
    // Suenan «Luz» y «Faro», del mismo artista, y otra de otro.
    s.press(KeyCode::Enter).sound().press(KeyCode::Down).press(KeyCode::Enter).sound();
    let other =
        Track { id: "Otra".into(), title: "Otra".into(), artist: "Otro".into(), album: "".into(), duration: None };
    s.app.library.played(&other).unwrap();
    s.restart();
    let group = |name: &str, ids: std::ops::Range<usize>, next: &str| {
        let songs = ids.map(|i| song(&format!("Nueva {i}."), 60));
        let items = std::iter::once(Item::Heading(format!("Porque escuchaste {name}").into())).chain(songs);
        Ok(Page { items: items.chain([song("Luz", 214)]).collect(), more: Some(next.into()) })
    };
    let first = s.reply(group("Otra", 0..15, "1"));
    let Request::ForYou { seeds, at: 0 } = &first else { panic!("{first:?}") };
    assert_eq!(seeds.iter().map(|t| &*t.title).collect::<Vec<_>>(), ["Otra", "Faro"]);
    // Diez de cada una, sin las ya escuchadas ni las repetidas; y como cabe más, se pide más.
    s.shows(&["Porque escuchaste Otra", "Nueva 9."]).hides("Nueva 10.").hides("Luz");
    assert!(matches!(s.reply(group("Faro", 5..12, "2")), Request::ForYou { at: 1, .. }));
    s.press(KeyCode::Tab).press(KeyCode::End).shows(&["Porque escuchaste Faro", "Nueva 10."]);
    // Después, el inicio de siempre, entero, que sigue por donde diga.
    let rest = Page { more: Some("Cg4t".into()), ..home() };
    assert!(matches!(s.reply(Ok(rest)), Request::ForYou { at: 2, .. }));
    s.press(KeyCode::End).shows(&["Vagón 9", "Última estación"]);
    assert!(matches!(s.reply(Ok(songs())), Request::More { search: false, .. }));
    s.press(KeyCode::End).shows(&["Luz"]);
    // Se puede quitar.
    s.app.config.ui.for_you = false;
    s.go(0);
    assert_eq!(s.app.outbox.pop().unwrap().request, Request::home());
}

#[test]
fn an_image_can_be_behind_everything() {
    let mut s = Screen::on_disk(100, 30, "");
    s.press(KeyCode::Tab).row(Look::Background);
    // Sin ninguna, enseña cómo ponerlas; con ellas, las recorre.
    s.press(KeyCode::Right).shows(&["Escribir la ruta", "Abrir la carpeta"]).press(KeyCode::Esc);
    s.file("fondos/b.gif", "").file("fondos/a.PNG", "").file("fondos/notas.txt", "");
    s.press(KeyCode::Right).shows(&[" a.PNG "]).press(KeyCode::Right).shows(&[" b.gif "]);
    assert_eq!(s.app.config.background.image, "fondos/b.gif");
    let wanted = s.app.ask_pictures().remove(0);
    let Source::File { path, tone, fps } = &wanted.source else { panic!("{wanted:?}") };
    assert_eq!(*path, s.folder.0.join("fondos/b.gif"));
    assert_eq!((wanted.width, wanted.height, tone.strength, *fps), (100, 30, 35, 25));
    s.press(KeyCode::Right).shows(&["ninguna"]);
    assert!(s.app.ask_pictures().is_empty());
    // Se puede escribir una ruta, como la copia el Explorador.
    s.press(KeyCode::Enter).press(KeyCode::End).press(KeyCode::Up).press(KeyCode::Enter);
    s.write("\"C:\\Fotos\\mi gato.gif\"").press(KeyCode::Enter).shows(&[" mi gato.gif "]);
    assert_eq!(s.app.config.background.image, "C:\\Fotos\\mi gato.gif");
    s.press(KeyCode::Right).shows(&["50 %"]).press(KeyCode::Esc).press(KeyCode::Esc);

    // Lo que hay encima se lee aunque el tema use los colores de la terminal.
    let wanted = s.app.ask_pictures().remove(0);
    let mut film = picture(100, 30);
    film.0.extend(picture(100, 30).0);
    assert!(s.app.picture(pictures::Reply { wanted: wanted.clone(), film: Ok(Arc::new(film)) }));
    s.text();
    let cells = &s.terminal.backend().buffer().content;
    // Las que faltan son las que tapa «夜の電車», que ocupa dos celdas por letra.
    assert_eq!(cells.iter().filter(|c| c.fg == Color::Reset || c.bg == Color::Reset).count(), 4);
    let text = cells.iter().find(|c| c.symbol() == "L").unwrap();
    assert_eq!((text.fg, text.bg), (Color::Cyan, Color::Rgb(10, 10, 250)));
    assert_eq!(s.app.margin(), Color::Rgb(10, 10, 250));
    // La fila elegida no deja ver la imagen.
    assert_eq!(cells.iter().filter(|c| c.symbol() == "▌" && c.modifier.contains(Modifier::REVERSED)).count(), 0);

    // Un GIF solo se mueve con la música.
    assert_eq!(s.app.next_update(s.now), None);
    s.press(KeyCode::Enter).sound();
    assert!(s.app.animate(s.now, |_| 44_100));
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_millis(80)));
    s.press(KeyCode::Char(' '));
    assert_eq!(s.app.next_update(s.now), None);
    // Si el archivo no vale, se dice y queda el fondo del tema.
    assert!(s.app.picture(pictures::Reply { wanted, film: Err("es un vídeo".into()) }));
    s.shows(&["No se puede usar la imagen de fondo: es un vídeo"]).hides("▌");
    assert_eq!(s.app.margin(), Color::Reset);
}

#[test]
fn a_theme_can_leave_the_background_to_the_terminal() {
    let mut s = Screen::on_disk(100, 30, "[theme]\nname = \"nord\"\n");
    s.press(KeyCode::Tab).row(Look::Ground);
    s.shows(&["el del tema"]).press(KeyCode::Right).shows(&["el de la terminal"]);
    assert_eq!((s.app.margin(), s.app.config.theme.text), (Color::Reset, Color::Reset));
    // Los demás colores son los del tema, también al cambiar a otro.
    assert_eq!(s.app.config.theme.accent().fg, Some(Color::Rgb(0x88, 0xc0, 0xd0)));
    s.press(KeyCode::Right).shows(&["el del tema"]);
    assert_eq!(s.app.margin(), Color::Rgb(0x2e, 0x34, 0x40));
    // Usarlo muchas veces no llena el archivo de líneas.
    let file = s.read("config.toml");
    s.press(KeyCode::Right).press(KeyCode::Right);
    assert_eq!((s.read("config.toml"), s.app.config.overrides("background")), (file, false));

    let mut s = Screen::on_disk(100, 30, "");
    s.press(KeyCode::Tab).row(Look::Ground);
    s.press(KeyCode::Enter).shows(&["Este tema ya usa el fondo de la terminal"]);
}

/// Una imagen con la mitad izquierda de cada celda roja y la otra azul.
fn picture(width: u16, height: u16) -> Film {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, u32::from(width) * 2, u32::from(height) * 4);
    encoder.set_color(png::ColorType::Rgb);
    let points = usize::from(width) * usize::from(height) * 4;
    encoder.write_header().unwrap().write_image_data(&[250, 10, 10, 10, 10, 250].repeat(points)).unwrap();
    let mut film = Film::default();
    ytmusic_tui::image::open(&file, [0; 3], |image, _| {
        film.0.push((Picture::new(image, width, height, Tone::FULL, false), Duration::from_millis(80)));
        true
    })
    .unwrap();
    film
}

#[test]
fn the_cover_can_be_seen_large() {
    use ytmusic_tui::pictures::Source;
    let mut s = Screen::with_songs(120, 34);
    s.write("f").shows(&["No hay nada que reproducir"]);
    s.press(KeyCode::Enter).sound().write("f");
    s.shows(&["Suena ahora", "Costa Norte", "Después", "Corriente · Marea Alta", "n: otra canción", "Reproduciendo"]);
    // Solo se pide la grande, y con la forma de la portada de un álbum.
    let covers = |s: &mut Screen| {
        let all = s.app.ask_pictures();
        let covers = all.into_iter().filter(|wanted| matches!(wanted.source, Source::Cover(_)));
        covers.map(|wanted| (wanted.width, wanted.height)).collect::<Vec<_>>()
    };
    assert_eq!(covers(&mut s), [(54, 27)]);
    // Sigue abierta mientras se maneja la música, y cambia con ella.
    s.write("n").sound().shows(&["Suena ahora"]);
    assert_eq!(covers(&mut s), [(54, 27)]);
    s.write("+ s").shows(&["Suena ahora", "En pausa", " 75%", "Aleatorio: sí"]);
    // Al volver, la de siempre; y lo que abre otra cosa la quita.
    s.write("f").hides("Suena ahora");
    let small = covers(&mut s);
    assert!(small.len() == 1 && small[0].1 < 24, "{small:?}");
    s.write("f").write("?").hides("Suena ahora").shows(&["Ayuda", "Ver la portada en grande"]);
}

/// Escribe una orden entera y la da.
impl Screen {
    fn order(&mut self, line: &str) -> &mut Self {
        self.app.dialog = None;
        self.write("/").write(line).press(KeyCode::Enter)
    }

    fn queue(&self) -> Vec<&str> {
        let queue = &self.app.player.queue;
        (0..queue.len()).map(|i| &*queue.get(i).unwrap().title).collect()
    }

    /// La canción por la que va.
    fn plays(&self) -> &str {
        self.app.player.track().map_or("", |track| &track.title)
    }

    /// Con las canciones de `songs` en Home y en una playlist propia que se llama así.
    fn with_playlist(name: &str) -> Self {
        let mut s = Self::with_songs(120, 34);
        for i in 0..4 {
            s.press(KeyCode::Home);
            (0..i).for_each(|_| {
                s.press(KeyCode::Down);
            });
            s.order(&format!("/guardar {name}"));
        }
        s
    }
}

#[test]
fn the_search_box_opens_in_the_middle_and_says_what_enter_does() {
    let mut s = Screen::with_playlist("Rock en español");
    s.press(KeyCode::Home).press(KeyCode::Down).write("l").press(KeyCode::Esc).write("/");
    s.shows(&["Busca música, o escribe / para dar una orden", "/guardar Rock en español", "Dar una orden"]);
    // En el centro, y al escribir no se mueve de sitio.
    let place = |s: &mut Screen| {
        let text = s.text();
        let (y, line) = text.lines().enumerate().find(|(_, l)| l.contains('⌕')).unwrap();
        (y, line.chars().position(|c| c == '⌕'))
    };
    let at = place(&mut s);
    assert!((9..14).contains(&at.0) && at.1.is_some_and(|x| (18..30).contains(&x)), "{at:?}");
    s.write("fáro");
    assert_eq!(place(&mut s), at);
    // Primero, buscarlo; después, lo de este PC, que se encuentra también sin acentos.
    s.shows(&["Buscar →", "Faro — Marea Alta", "canción", "Esc: cerrar"]);
    s.press(KeyCode::Down).shows(&["Poner →"]).press(KeyCode::Enter).hides("Esc: cerrar");
    assert_eq!(s.plays(), "Faro");
    s.write("/ROCK").shows(&["Rock en español — En este PC", "playlist"]).press(KeyCode::Down).shows(&["Abrir →"]);
    s.press(KeyCode::Enter).shows(&["Tu playlist: Rock en español"]);
    // Las secciones, también en español, y las órdenes sin su barra.
    s.write("/historial").press(KeyCode::Esc).write("/recientes").press(KeyCode::Down).press(KeyCode::Enter);
    s.shows(&["Recently Played ─"]);
    s.write("/volumen 30").press(KeyCode::Down).press(KeyCode::Enter).shows(&["›  /volumen 30"]).press(KeyCode::Enter);
    assert_eq!(s.app.player.volume, 30);
    // Lo último que se ha escrito vuelve a estar a mano.
    s.write("/").shows(&["/volumen 30", "lo último", "recientes"]);
}

#[test]
fn what_is_behind_the_search_box_fades() {
    let mut s = Screen::with(120, 34, "[theme]\nname = \"nord\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab);
    let colors = |s: &mut Screen| {
        s.text();
        let cells = &s.terminal.backend().buffer().content;
        let of = |symbol: &str| cells.iter().find(|c| c.symbol() == symbol).map(|c| (c.fg, c.bg)).unwrap();
        // El título de una canción, la fila elegida de la barra lateral y el volumen.
        [of("C"), of("▸"), of("█")]
    };
    let before = colors(&mut s);
    s.write("/ñññ");
    let behind = colors(&mut s);
    let dim = s.app.config.theme.dim().fg.unwrap();
    assert!(behind.iter().all(|(fg, bg)| (*fg, *bg) == (dim, s.app.config.theme.background)), "{behind:?}");
    // El cuadro no se apaga, y al cerrarlo todo vuelve a estar como estaba.
    let cells = &s.terminal.backend().buffer().content;
    assert_eq!(cells.iter().find(|c| c.symbol() == "ñ").unwrap().fg, s.app.config.theme.text);
    s.press(KeyCode::Esc);
    assert_eq!(colors(&mut s), before);
    let mut s = Screen::with(120, 34, "[theme]\nname = \"nord\"\n[search]\ndim = false");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).write("/ñññ");
    assert_eq!(colors(&mut s), before);
}

fn suggestions() -> Page {
    let items = vec![
        Item::Heading("marea".into()),
        Item::Heading("marea baja".into()),
        song("Marea viva", 0),
        collection(CollectionKind::Album, "Pleamar"),
        collection(CollectionKind::Artist, "La Marea"),
    ];
    Page { items, more: None }
}

#[test]
fn youtube_music_suggests_when_the_typing_stops() {
    let mut s = Screen::with_songs(120, 34);
    let quiet = |s: &Screen| s.app.next_update(s.now).is_none();
    s.write("/m");
    assert!(quiet(&s), "con una letra no se pregunta nada");
    s.write("a");
    s.now += Duration::from_millis(200);
    s.app.animate(s.now, |_| 0);
    s.write("rea");
    s.now += Duration::from_millis(200);
    s.app.animate(s.now, |_| 0);
    assert!(s.app.outbox.is_empty(), "se sigue escribiendo");
    assert_eq!(s.run(5), 1, "un solo aviso, y a dormir");
    assert_eq!(s.reply(Ok(suggestions())), Request::Suggest("marea".into()));
    assert!(quiet(&s));
    // La primera frase es lo que ya se ha escrito.
    s.shows(&["Buscar →", "marea baja", "Marea viva — Marea Alta", "Pleamar", "álbum", "La Marea", "artista"]);
    assert_eq!(s.text().matches("⌕").count(), 3);
    s.press(KeyCode::Down).press(KeyCode::Enter);
    assert!(matches!(s.reply(Ok(songs())), Request::Search { query, .. } if &*query == "marea baja"));
    s.shows(&["Resultados de \"marea baja\""]);
    // Con Tab se sigue escribiendo desde ahí. Lo que llega tarde ya no le sirve a nadie.
    s.write("/marea").run(5);
    let late = s.app.outbox.pop().unwrap();
    s.write("s");
    assert!(!s.app.receive(Reply { id: late.id, result: Ok(suggestions()) }));
    s.hides("Pleamar").run(5);
    // Sin red no pasa nada: se puede buscar igual.
    s.reply(Err(Error::Timeout));
    s.shows(&["mareas", "Buscar →"]).hides("tarda demasiado").press(KeyCode::Esc);
    assert!(quiet(&s));
    // Una canción suena, con otras parecidas detrás.
    s.write("/marea").run(5);
    s.reply(Ok(suggestions()));
    s.write("").press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Enter);
    assert_eq!((s.plays(), s.queue().len()), ("Marea viva", 1));
    let similar = Page {
        items: vec![Item::Heading("Porque".into()), song("Marea viva", 9), song("Ola", 9)],
        more: Some("1".into()),
    };
    assert!(matches!(s.reply(Ok(similar)), Request::ForYou { at: 0, .. }));
    assert_eq!(s.queue(), ["Marea viva", "Ola"]);
    assert!(s.app.outbox.is_empty());
    // Y se puede apagar.
    let mut s = Screen::with(120, 34, "[search]\nonline = false\n[player]\nsimilar = false");
    s.reply(Ok(songs()));
    s.write("/marea");
    assert!(quiet(&s));
}

#[test]
fn play_reads_the_name_and_its_options() {
    use ytmusic_tui::player::Repeat;
    let mut s = Screen::with_playlist("Rock en español");
    s.write(":").write("Play rock r 2").shows(&["Rock en español", "Poner desde la 2 · en bucle →", "r en bucle"]);
    s.press(KeyCode::Enter).shows(&["Suena Rock en español (4 canciones) · desde la 2 · en bucle", "Repeat: todo"]);
    assert_eq!((s.plays(), s.app.player.queue.len(), s.app.player.repeat), ("Faro", 4, Repeat::All));
    // Un punto de la canción y el volumen.
    s.order("/play ROCK 3 1:30 v20 r1").sound().shows(&["1:30", "Repeat: una"]);
    assert_eq!((s.plays(), s.app.player.volume), ("夜の電車", 20));
    // Mezclada, suena entera una vez.
    s.order("/play rock s r0").shows(&["aleatorio", "Shuffle: sí"]);
    let mut all = s.queue();
    all.sort_unstable();
    assert_eq!(all, ["Corriente", "Faro", "Luz", "夜の電車"]);
    s.write("s");
    // A la cola, sin tocar lo que suena.
    let playing = s.plays().to_owned();
    s.order("/play rock 4 q").shows(&["Añadida a la cola: Rock en español"]);
    assert_eq!((s.plays(), s.app.player.queue.len()), (&*playing, 5));
    s.order("/agregar rock").shows(&["(4 canciones)"]);
    assert_eq!(s.app.player.queue.len(), 9);
    // Un número que no está, y lo que no hay: el cuadro sigue abierto y lo dice.
    s.order("/play rock 7").shows(&["«Rock en español» tiene 4 canciones: no hay una 7", "/play rock 7"]);
    s.order("/play cola 9").shows(&["Suena La cola (9 canciones)"]);
    assert_eq!(s.plays(), "Corriente");
    // Sin nombre, lo que se está viendo; y las listas de siempre.
    s.go(0).order("/play 2");
    s.reply(Ok(songs()));
    s.order("/play 2");
    assert_eq!(s.plays(), "Faro");
    s.write("l").order("/play me gusta");
    assert_eq!(s.queue(), ["Luz"]);
    s.order("/play recientes 2");
    assert!(s.app.player.queue.len() > 1);
}

#[test]
fn a_playlist_can_be_named_like_an_option() {
    let mut s = Screen::with_playlist("Mix 2");
    s.order("/play mix 2 r").shows(&["Suena Mix 2 (4 canciones) · en bucle"]);
    assert_eq!(s.plays(), "Luz");
    s.order("/play mix 2 3").shows(&["Suena Mix 2 (4 canciones) · desde la 3"]);
    // Al completarlo, va entre comillas.
    s.write(":").write("play mix").press(KeyCode::Tab).shows(&["/play \"Mix 2\""]).write("4").press(KeyCode::Enter);
    assert_eq!(s.plays(), "Corriente");
    // Un grupo con un número en el nombre.
    s.write(":").write("play maroon 5").shows(&["maroon — Buscar la canción", "maroon 5 — Buscar la canción"]);
    s.press(KeyCode::Esc).write(":").write("play blink 182").shows(&["blink 182 — Buscar", "Poner →"]);
}

#[test]
fn play_finds_albums_and_long_playlists_in_youtube_music() {
    let mut s = Screen::with_songs(120, 34);
    let many = |from: usize, more: Option<&str>| Page {
        items: (from..from + 30).map(|i| song(&format!("Canción {i}"), 60)).collect(),
        more: more.map(Into::into),
    };
    s.order("/play album pleamar 35 r").shows(&["Buscando «pleamar»…"]);
    let found = Page { items: vec![collection(CollectionKind::Album, "Pleamar")], more: None };
    assert_eq!(s.reply(Ok(found)), Request::Search { query: "pleamar".into(), filter: Filter::Albums });
    // Si la canción está más abajo, se sigue leyendo hasta ella; lo que falta llega con ella ya sonando.
    assert_eq!(s.reply(Ok(many(1, Some("a")))), Request::Browse("Pleamar".into()));
    assert_eq!(s.plays(), "");
    assert_eq!(s.reply(Ok(many(31, Some("b")))), Request::More { search: false, token: "a".into() });
    s.shows(&["Suena Pleamar (60 canciones) · desde la 35 · en bucle", "Home"]);
    assert_eq!((s.plays(), s.app.player.queue.len()), ("Canción 35", 60));
    s.reply(Ok(many(61, None)));
    assert_eq!((s.plays(), s.app.player.queue.len()), ("Canción 35", 90));
    assert!(s.app.outbox.is_empty());
    // Si mientras tanto se pone otra cosa, lo que falta de la anterior no se mezcla.
    s.order("/play playlist larga");
    s.reply(Ok(Page { items: vec![collection(CollectionKind::Playlist, "Larga")], more: None }));
    s.reply(Ok(many(1, Some("a"))));
    s.order("/play 1");
    s.reply(Ok(many(31, None)));
    assert_eq!(s.queue(), ["Luz", "Faro", "夜の電車", "Corriente"]);
    // Una canción: el número es el puesto en los resultados. En bucle, solo ella.
    s.order("/play faro 2 r");
    assert_eq!(s.reply(Ok(songs())), Request::Search { query: "faro".into(), filter: Filter::Songs });
    assert_eq!(s.queue(), ["Faro"]);
    assert!(s.app.outbox.is_empty());
    s.order("/play nada");
    s.reply(Ok(Page::default()));
    s.shows(&["No se ha encontrado nada con «nada»"]);
    s.order("/play nada");
    s.reply(Err(Error::Timeout));
    s.shows(&["tarda demasiado"]);
    assert_eq!(s.queue(), ["Faro"], "lo que sonaba sigue");
}

#[test]
fn every_order_does_what_its_key_does() {
    let mut s = Screen::on_disk(120, 34, "");
    s.press(KeyCode::Tab).order("/play").sound().shows(&["Suena Home (4 canciones)"]);
    s.order("/pausa").shows(&["En pausa"]).order("/PLAY").sound().shows(&["Reproduciendo"]);
    s.order("/siguiente");
    assert_eq!(s.plays(), "Faro");
    s.order("/siguiente 2");
    assert_eq!(s.plays(), "Corriente");
    s.order("/siguiente 3").shows(&["En la cola quedan 0 canciones"]).order("/anterior");
    assert_eq!(s.plays(), "夜の電車");
    s.order("/cola 2").sound();
    assert_eq!(s.plays(), "Faro");
    s.order("/cola 20").shows(&["La cola tiene 4 canciones"]).order("/cola").shows(&["Cola (4)"]).press(KeyCode::Esc);
    let at = |s: &Screen| s.app.player.position(s.now).as_secs();
    s.order("/saltar 1:30");
    assert_eq!(at(&s), 90);
    s.sound().order("/saltar +20");
    assert_eq!(at(&s), 110);
    s.sound().order("/saltar -0:30");
    assert_eq!(at(&s), 80);
    s.sound().order("/saltar 99:00");
    assert_eq!(at(&s), 187, "no pasa del final");
    s.order("/saltar ya").shows(&["Escribe un punto, como 1:30"]);
    let volume = |s: &mut Screen, line: &str| {
        s.order(line);
        s.app.player.volume
    };
    assert_eq!(volume(&mut s, "/volumen 35"), 35);
    assert_eq!(volume(&mut s, "/vol +10"), 45);
    assert_eq!(volume(&mut s, "/v -100"), 0);
    assert_eq!(volume(&mut s, "/volumen 80 %"), 80);
    s.order("/volumen mucho").shows(&["Escribe un número de 0 a 100"]);
    s.order("/repetir una").shows(&["Repeat: una"]).order("/repetir no").shows(&["Repeat: no"]);
    s.order("/r").shows(&["Repeat: todo"]).order("/aleatorio si").shows(&["Shuffle: sí"]);
    s.order("/aleatorio no").shows(&["Shuffle: no"]).order("/megusta").shows(&["♥ Luz"]);
    s.order("/nueva Viaje").shows(&["Playlist creada: Viaje"]).order("/guardar viaje").shows(&["Añadida a Viaje"]);
    s.order("/ir viaje").shows(&["Tu playlist: Viaje"]).order("/ir me gusta").shows(&["Liked Songs ─", "♥ Luz"]);
    s.order("/tema nord").shows(&["Tema: nord"]).order("/tema").shows(&["Tema: dracula"]);
    assert!(s.read("config.toml").contains("name = \"dracula\""));
    s.order("/tema nada").shows(&["Aquí no hay nada que se llame «nada»"]);
    s.order("/animaciones si").shows(&["Animaciones: sí"]).order("/animaciones no");
    s.order("/visualizador espejo").order("/ayuda").shows(&["Canción siguiente"]);
    let config = s.read("config.toml");
    assert!(config.contains("style = \"mirror\"") && config.contains("enabled = true"), "{config}");
    s.order("/dibujo estrellas").shows(&["Dibujo que se mueve: stars"]).order("/dibujo no").shows(&["ninguno"]);
    s.file("fondos/gato.txt", "hola").order("/dibujo gato").shows(&["Dibujo que se mueve: gato"]).order("/dibujo no");
    s.order("/fondo nada.png").shows(&["No está en tu carpeta fondos"]).order("/fondo").shows(&["Imagen del tema"]);
    s.order("/personalizar volumen").shows(&["Dibujo del volumen"]).order("/portada").hides("Dibujo del volumen");
    s.order("/buscar album luz");
    assert_eq!(s.app.outbox.pop().unwrap().request, Request::Search { query: "luz".into(), filter: Filter::Albums });
    s.order("/cuenta").shows(&["Conectar tu cuenta"]).order("/letra Consolas 14").order("/salir");
    assert!(s.app.quit);
}

#[test]
fn any_option_can_be_set_by_its_name() {
    let mut s = Screen::on_disk(120, 34, "");
    s.write(":").write("poner bord").shows(&["layout.borders", "animations.border", "opción"]);
    s.press(KeyCode::Esc).write(":").write("poner layout.borders ").shows(&["rounded", "double", "tus ocho"]);
    s.write("double").press(KeyCode::Enter).shows(&["╔", "layout.borders: double"]);
    s.order("/poner search.width 50").order("/poner keys.search ctrl+f /").order("/poner layout.columns title, artist");
    s.hides("Duración").shows(&["Ctrl+f  / buscar"]);
    let config = s.read("config.toml");
    for text in
        ["borders = \"double\"", "width = 50", "search = [\"ctrl+f\", \"/\"]", "columns = [\"title\", \"artist\"]"]
    {
        assert!(config.contains(text), "falta {text} en:\n{config}");
    }
    // Lo que no vale no se guarda, y se dice por qué.
    s.order("/poner search.width 9").shows(&["search.width: debe estar entre", "40-160"]);
    s.order("/poner search.width ancho")
        .shows(&["escribe un número"])
        .order("/poner nada 3")
        .shows(&["No hay ninguna opción"]);
    assert!(s.read("config.toml").contains("width = 50"));
    // Los colores van al tema, que se crea si hace falta; el fondo, también.
    s.order("/poner theme.accent #ff8800").shows(&["Se ha creado tu tema «mi-tema»"]);
    s.order("/poner scene.name stars");
    let theme = s.read("themes/mi-tema.toml");
    assert!(theme.contains("accent = \"#ff8800\"") && theme.contains("name = \"stars\""), "{theme}");
}

#[test]
fn orders_explain_themselves_and_are_completed() {
    use ytmusic_tui::command::ORDERS;
    let mut s = Screen::with_songs(120, 34);
    s.write(":").shows(&["/play nombre r 2", "/pausa", "/volumen 50"]).write("vol").shows(&["/volumen", "Seguir →"]);
    s.press(KeyCode::Tab)
        .shows(&["⌕  /volumen", "a la mitad", "+10 lo sube"])
        .press(KeyCode::Down)
        .press(KeyCode::Down);
    s.press(KeyCode::Down).press(KeyCode::Enter);
    assert_eq!(s.app.player.volume, 50);
    s.write(":").write("xyz").shows(&["No hay ninguna orden que empiece por «xyz»"]).press(KeyCode::Enter);
    s.shows(&["xyz"]).write(" 3").shows(&["No hay ninguna orden que se llame «xyz»"]);
    // Ninguna se queda sin filas ni rompe nada, se escriba lo que se escriba y quepa lo que quepa.
    for (width, height) in [(120, 34), (40, 14)] {
        for order in ORDERS {
            for rest in ["", " ", &format!(" {}", order.usage), " ¿qué?", " 0", " \"", " 99999999999999999999"] {
                let mut s = Screen::with_songs(width, height);
                s.write(":").write(order.name).write(rest).text();
                for key in [KeyCode::Down, KeyCode::PageDown, KeyCode::Up, KeyCode::Tab, KeyCode::Enter, KeyCode::Enter]
                {
                    s.press(key).text();
                }
            }
        }
    }
}

/// Baja en el taller hasta la fila que empieza así.
#[track_caller]
fn choose(s: &mut Screen, name: &str) {
    s.press(KeyCode::Home);
    for _ in 0..40 {
        let studio = s.app.studio().expect("el taller está cerrado");
        if s.app.art_name(studio.kind, studio.row()) == name {
            return;
        }
        s.press(KeyCode::Down);
    }
    panic!("no está {name:?} en:\n{}", s.text());
}

/// Lo que pide abrir en el editor, desde la carpeta de la configuración.
fn edited(s: &mut Screen) -> String {
    let file = s.app.edit.take().expect("no se ha abierto nada");
    file.strip_prefix(&s.folder.0).unwrap().to_str().unwrap().replace('\\', "/")
}

/// Con las animaciones encendidas, lo que se busca se ve al momento.
const NO_TRANSITIONS: &str = "[transitions]\nsection = \"none\"\nload = \"none\"\ndialog = \"none\"\nsong = \"none\"\n";

#[test]
fn an_animation_is_created_edited_and_seen_at_once() {
    let mut s = Screen::on_disk(120, 34, NO_TRANSITIONS);
    s.order("/taller cargas").shows(&["─ Taller ─", "Al cargar", "casete", "✓"]);
    s.press(KeyCode::Home).shows(&["Escribe un nombre y se abre un archivo"]);
    s.press(KeyCode::Enter).shows(&["Nuevo dibujo de carga"]).write("mi baile").press(KeyCode::Enter);
    assert_eq!(edited(&mut s), "cargas/mi baile.txt");
    assert!(s.read("cargas/mi baile.txt").starts_with("# Un dibujo de carga"));
    s.shows(&["mi baile", "tuya", "(^_^)", "Cargando", "Se ha abierto su archivo"]);
    // Se mueve sola, a la velocidad que dice su archivo.
    s.run(1);
    let first = s.text();
    s.run(2);
    assert_ne!(first, s.text());

    // Lo que se guarda en el editor se ve enseguida, y un error se explica.
    s.file("cargas/mi baile.txt", "fps = 4\n===\n<<hola>>");
    s.run(8);
    s.shows(&["<<hola>>"]).hides("(^_^)");
    s.file("cargas/mi baile.txt", "fps = 4\nvelocidad = 3\n===\n<<adiós>>");
    s.run(8);
    s.shows(&["Tiene un error. velocidad: no existe"]).hides("<<");
    s.press(KeyCode::Enter).shows(&["Antes hay que arreglar el error"]);
    s.file("cargas/mi baile.txt", "fps = 4\n===\n<<adiós>>");
    s.run(8);
    s.shows(&["<<adiós>>"]);

    // Al usarla se encienden las animaciones, que es donde se ve.
    s.press(KeyCode::Enter).shows(&["Mientras carga: mi baile", "Se han encendido las animaciones", "✓"]);
    let config = s.read("config.toml");
    assert!(config.contains("loader = \"cargas/mi baile.txt\"") && config.contains("enabled = true"), "{config}");
    s.press(KeyCode::Esc).shows(&["Personalizar", "Mientras carga", " mi baile "]).press(KeyCode::Esc);
    s.go(2).shows(&["<<adiós>>", "Cargando"]);
    s.reply(Ok(songs()));

    // Dos no se pueden llamar igual, ni salirse de su carpeta.
    s.order("/crear carga mi baile").shows(&["Ya hay una que se llama mi baile"]);
    s.order("/crear carga ../fuera").shows(&["El nombre solo puede tener"]);
    s.app.dialog = None;

    // Borrarla lo pregunta antes, y lo que la usaba vuelve a lo de siempre.
    s.order("/taller cargas").press(KeyCode::Delete).shows(&["¿Borrar «mi baile»?"]).press(KeyCode::Esc);
    s.shows(&["<<adiós>>"]).press(KeyCode::Delete).press(KeyCode::Enter).shows(&["Borrada: mi baile", "casete"]);
    assert!(!s.folder.0.join("cargas/mi baile.txt").exists());
    assert_eq!(s.app.config.animations.loader.key(), "cassette");
    s.press(KeyCode::Delete).shows(&["Solo se puede borrar lo que has hecho tú"]);
}

#[test]
fn the_included_ones_are_copied_to_change_them() {
    let mut s = Screen::on_disk(120, 40, "");
    s.row(Look::Passing(Moment::Song)).press(KeyCode::Enter).shows(&["← Al cambiar de canción →", "✓"]);
    choose(&mut s, "fuego");
    s.press(KeyCode::Char('e')).shows(&["Se ha hecho una copia, «mi-fuego»", "mi-fuego"]);
    assert_eq!(edited(&mut s), "transiciones/mi-fuego.txt");
    choose(&mut s, "fuego");
    s.press(KeyCode::Char('e'));
    assert_eq!(edited(&mut s), "transiciones/mi-fuego-2.txt");
    s.press(KeyCode::Char('e'));
    assert_eq!(edited(&mut s), "transiciones/mi-fuego-2.txt", "la propia se abre tal cual");
    choose(&mut s, "al azar");
    s.press(KeyCode::Char('e')).shows(&["Esta no se puede copiar"]);
    // Se usa solo en el momento elegido, o en todos.
    choose(&mut s, "mi-fuego");
    s.press(KeyCode::Enter).shows(&["Al cambiar de canción: mi-fuego"]);
    let song = "song = \"transiciones/mi-fuego.txt\"";
    assert_eq!(s.read("config.toml").matches("mi-fuego").count(), 1);
    assert!(s.read("config.toml").contains(song));
    s.press(KeyCode::Right).press(KeyCode::Right).shows(&["← En todos los cambios →"]);
    // Un ejemplo se copia al usarlo, y ya no sale dos veces.
    choose(&mut s, "cohete");
    s.shows(&["ejemplo"]).press(KeyCode::Enter).shows(&["Todas las transiciones: cohete"]);
    assert_eq!(s.read("config.toml").matches("\"transiciones/cohete.txt\"").count(), 6);
    assert!(s.read("transiciones/cohete.txt").contains("==|"));
    assert_eq!(s.text().matches(" cohete ").count(), 2, "en la lista y en el aviso");

    // Un dibujo de carga se copia cuadro a cuadro.
    s.press(KeyCode::Tab).press(KeyCode::Tab).shows(&["Al cargar"]);
    choose(&mut s, "vinilo");
    s.press(KeyCode::Char('e'));
    assert_eq!(edited(&mut s), "cargas/mi-vinilo.txt");
    assert!(s.read("cargas/mi-vinilo.txt").matches("---").count() > 20);
    s.press(KeyCode::Home).press(KeyCode::End).press(KeyCode::Up).press(KeyCode::Enter);
    assert_eq!(edited(&mut s), "guia-animaciones.txt");
    s.press(KeyCode::End).press(KeyCode::Enter);
    assert!(s.app.links.pop().unwrap().ends_with("cargas"));
}

#[test]
fn own_transitions_change_the_screen() {
    let mut s = Screen::on_disk(100, 30, "");
    s.file("transiciones/equis.txt", "when = \"0.5\"\ntrail = 1\ncharacters = \"X\"\nduration = 500");
    s.file("config.toml", "[animations]\nenabled = true\n[transitions]\nsection = \"transiciones/equis.txt\"");
    assert!(s.app.reload());
    s.run(40);
    s.hides("XXXX").go(2).shows(&["XXXXXXXXXX"]);
    s.reply(Ok(songs()));
    s.app.config.transitions.load = "none".to_owned().try_into().unwrap();
    s.wait(1).hides("XXXX");
    // Con un error, el cambio se ve sin más y se dice por qué.
    s.file("transiciones/equis.txt", "when = \"0.5 +\"");
    assert!(s.app.reload());
    s.shows(&["No se puede usar transiciones/equis.txt: when:"]).go(0).hides("XXXX");
    // Al azar también salen las propias.
    s.file("transiciones/equis.txt", "trail = 1\ncharacters = \"X\"");
    s.file("config.toml", "[animations]\nenabled = true\n[transitions]\nsection = \"random\"");
    s.app.reload();
    let mut seen = false;
    for row in (0..200).map(|i| [5, 6][i % 2]) {
        s.wait(5).text();
        seen |= s.go(row).text().contains("XXXXXXXXXX");
    }
    assert!(seen);
}

#[test]
fn a_forgotten_studio_goes_to_sleep() {
    let mut s = Screen::on_disk(120, 34, "");
    s.order("/taller fondos");
    choose(&mut s, "plasma");
    s.run(1);
    assert!(s.app.is_moving());
    let start = s.now;
    // Se mueve un minuto; una tecla la despierta.
    assert!(s.run(5000) < 5000);
    assert!((59..=60).contains(&(s.now - start).as_secs()));
    assert!(!s.app.is_moving());
    s.press(KeyCode::Down).text();
    assert!(s.app.is_moving());
    // De una propia se sigue mirando el archivo un rato, una vez por segundo.
    s.press(KeyCode::Char('e'));
    s.run(1);
    s.wait(100);
    s.app.animate(s.now, noise);
    s.text();
    assert!(!s.app.is_moving());
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
    s.wait(1000).run(2);
    assert_eq!(s.app.next_update(s.now), None);
    s.press(KeyCode::Esc).press(KeyCode::Esc);
    assert_eq!(s.app.next_update(s.now), None);
}

#[test]
fn animations_can_follow_the_music_without_the_bars() {
    let mut s = Screen::on_disk(120, 34, "");
    s.file("fondos/graves.txt", "level = \"if(music > 0.01, 1, 0)\"\ncharacters = \"G\"");
    s.order("/taller fondos").text();
    assert!(s.app.spectrum.is_none(), "sin nada que la siga, la música no se analiza");
    choose(&mut s, "graves");
    s.shows(&["ritmo inventado"]).press(KeyCode::Enter);
    s.press(KeyCode::Esc).press(KeyCode::Esc).hides("GGGG");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
    for _ in 0..30 {
        s.app.animate(s.now, noise);
        s.text();
        s.now += s.app.next_update(s.now).unwrap();
    }
    s.shows(&["GGGG"]).hides("▁▁ ▁▁");
    s.press(KeyCode::Char(' ')).run(300);
    assert_eq!(s.app.next_update(s.now), None, "en pausa no gasta nada");
    s.order("/dibujo no").text();
    assert!(s.app.spectrum.is_none());
    // Unas barras propias ocupan el sitio de las de siempre.
    s.file("barras/mias.txt", "level = \"bar * h > h - 1 - y\"\ncharacters = \"B\"");
    s.order("/visualizador mias").press(KeyCode::Char(' ')).sound().text();
    for _ in 0..30 {
        s.app.animate(s.now, noise);
        s.text();
        s.now += s.app.next_update(s.now).unwrap();
    }
    s.shows(&["BB"]).hides("▁▁ ▁▁").order("/visualizador nada").shows(&["Aquí no hay nada que se llame «nada»"]);
}

#[test]
fn the_border_and_the_symbols_can_be_written() {
    let border = "[theme]\nborder_active = [\"#ff0000\", \"#0000ff\"]";
    let mut s = Screen::on_disk(120, 40, &format!("{NO_TRANSITIONS}{border}"));
    s.row(Look::Animations).press(KeyCode::Right).row(Look::Border).press(KeyCode::Enter);
    s.shows(&["Una fórmula: p es la vuelta al panel"]).write("p +").press(KeyCode::Enter);
    s.shows(&["animations.border_color: "]);
    (0..5).for_each(|_| {
        s.press(KeyCode::Backspace);
    });
    s.write("bass").press(KeyCode::Enter).shows(&["con tu fórmula"]).press(KeyCode::Esc);
    assert!(s.read("config.toml").contains("border_color = \"bass\""));
    assert!(s.app.spectrum.is_some());
    s.run(40);
    // En silencio, todo el borde es del primer color.
    assert_eq!(s.terminal.backend().buffer()[(0, 0)].fg, Color::Rgb(255, 0, 0));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
    s.row(Look::Playing).press(KeyCode::Enter);
    (0..30).for_each(|_| {
        s.press(KeyCode::Backspace);
    });
    s.write("@1 @2").press(KeyCode::Enter).press(KeyCode::Esc);
    assert!(s.read("config.toml").contains("playing = [\"@1\", \"@2\"]"));
    s.run(40);
    let text = s.text();
    assert!(text.contains("@1 Luz") || text.contains("@2 Luz"), "{text}");
}

/// Cada celda, con sus colores. Las que tapa una letra de dos celdas no se ven, y quedan como estaban.
fn cells(s: &mut Screen) -> Vec<Cell> {
    s.text();
    let mut cells = s.terminal.backend().buffer().content.clone();
    for i in 1..cells.len() {
        if cells[i - 1].symbol().width() > 1 {
            cells[i].reset();
        }
    }
    cells
}

#[test]
fn colors_change_little_by_little() {
    let screen = |on: bool| {
        let options = format!("[theme]\nname = \"tokyo-night\"\n[animations]\nenabled = {on}\nplaying = []\n");
        let mut s = Screen::with(110, 32, &format!("{options}{NO_TRANSITIONS}tab = \"none\"\ntheme = \"none\"\n"));
        s.reply(Ok(songs()));
        s.press(KeyCode::Tab).text();
        s.run(60);
        s
    };
    let (mut s, mut still) = (screen(true), screen(false));
    // La fila que se deja se apaga poco a poco, y la nueva se enciende antes.
    let row = |cells: &[Cell], text: &str| {
        let has = |line: &[Cell]| line.iter().map(Cell::symbol).collect::<String>().contains(text);
        let cell = &cells[cells.chunks(110).position(has).unwrap() * 110 + 40];
        if cell.modifier.contains(Modifier::REVERSED) { cell.fg } else { cell.bg }
    };
    let (chosen, ground) = (row(&cells(&mut s), "Luz"), s.app.config.theme.background);
    assert_ne!(chosen, ground);
    s.press(KeyCode::Down);
    let now = cells(&mut s);
    let (old, new) = (row(&now, "Luz"), row(&now, "Faro"));
    assert!(old != chosen && old != ground && new != chosen && new != ground, "{old:?} {new:?}");
    let frames = s.run(200);
    assert!((5..30).contains(&frames), "{frames}");
    assert_eq!(row(&cells(&mut s), "Luz"), ground);
    // Al acabar queda igual que sin ellas, y no despierta más.
    still.press(KeyCode::Down);
    assert!(cells(&mut s) == cells(&mut still));
    for key in "jjGg?|o|lh|/|/luz|v|:p|k|k|tt".chars() {
        for s in [&mut s, &mut still] {
            match key {
                '|' => s.press(KeyCode::Esc),
                key => s.press(KeyCode::Char(key)),
            };
            s.app.outbox.clear();
        }
        s.text();
        assert!(s.run(200) < 60, "{key}");
        assert_eq!(s.app.next_update(s.now), None, "{key}");
        still.now = s.now;
        let (seen, wanted) = (cells(&mut s), cells(&mut still));
        let other = seen.iter().zip(&wanted).position(|(seen, wanted)| seen != wanted);
        assert!(other.is_none(), "{key}: {other:?} {:?}", other.map(|at| (&seen[at], &wanted[at])));
    }
}

#[test]
fn the_bar_goes_instead_of_jumping() {
    let options = "[theme]\nname = \"tokyo-night\"\n[animations]\nenabled = true\nplaying = []\ntitles = false\n";
    let mut s = Screen::with(110, 32, &format!("{options}{NO_TRANSITIONS}"));
    s.reply(Ok(Page { items: vec![song("Luz", 100)], more: None }));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
    let lit = |s: &mut Screen| s.text().matches('━').count();
    s.wait(20).run(2);
    let before = lit(&mut s);
    // Diez segundos son una décima parte: pasa por las de en medio.
    s.press(KeyCode::Right);
    let mut seen = vec![lit(&mut s)];
    for _ in 0..12 {
        s.run(1);
        seen.push(lit(&mut s));
    }
    assert!(seen.is_sorted() && seen[0] < before + 4 && seen[12] > before + 7, "{before} {seen:?}");
    assert!(seen.windows(2).all(|pair| pair[1] - pair[0] < 7), "{seen:?}");
    // Mientras suena, cada celda se enciende en varios pasos, sin dibujar todos los fotogramas.
    s.run(30);
    let start = s.now;
    s.run(20);
    let time = (s.now - start).as_secs_f32();
    assert!((1.0..3.0).contains(&time) && !s.app.is_moving(), "{time}");
}

#[test]
fn what_fades_always_arrives() {
    // Con el fondo pintado y con el de la terminal, que puede ser una imagen.
    for ground in ["#f0e4cc", "reset"] {
        for fps in [30, 60, 90, 120, 144, 240] {
            let config = |smooth: bool| {
                format!(
                    "[ui]\nfps = {fps}\n[theme]\nname = \"tokyo-night\"\nbackground = \"{ground}\"\ntext = \"#20303c\"\naccent = \"#183060\"\n\
                     [animations]\nenabled = true\nsmooth = {smooth}\n[transitions]\nsection = \"none\"\ntab = \"none\"\nload = \"none\"\n"
                )
            };
            let [mut soft, mut plain] = [true, false].map(|smooth| {
                let mut s = Screen::with(110, 30, &config(smooth));
                s.app.shades = Shades::new("\x1b]10;rgb:18/30/60\x07\x1b]11;rgb:f0/e4/cc\x07");
                let items = (0..8).map(|n| song(&format!("Canción {n}"), 200)).collect();
                s.reply(Ok(Page { items, more: None }));
                s.press(KeyCode::Tab);
                s.run(400);
                for code in [KeyCode::Down, KeyCode::Down, KeyCode::Up, KeyCode::Up, KeyCode::Down] {
                    s.press(code);
                    for _ in 0..3 {
                        // A medio camino se sigue leyendo.
                        for cell in cells(&mut s).iter().filter(|cell| cell.symbol() == "ó") {
                            let shades = &s.app.shades;
                            let (mut ink, mut back) = (shades.ink(cell.fg).unwrap(), shades.ground(cell.bg).unwrap());
                            if cell.modifier.contains(Modifier::REVERSED) {
                                (ink, back) = (back, ink);
                            }
                            let away: u32 = (0..3).map(|i| u32::from(ink[i].abs_diff(back[i]))).sum();
                            assert!(away > 120, "{ground} a {fps}: {ink:?} sobre {back:?}");
                        }
                        s.now += Duration::from_millis(7);
                    }
                }
                s
            });
            let left = soft.run(400);
            plain.run(400);
            assert!(left < 120, "{ground} a {fps}: no acaba");
            assert_eq!(cells(&mut soft), cells(&mut plain), "{ground} a {fps}");
        }
    }
}
