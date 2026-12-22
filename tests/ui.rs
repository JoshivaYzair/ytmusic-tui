//! La interfaz completa contra una terminal en memoria, manejada solo con teclas. Las
//! respuestas de YouTube Music y del motor de audio son de mentira y llegan cuando la prueba lo
//! dice.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::Color;
use ytmusic_tui::app::{App, Focus};
use ytmusic_tui::audio::{self, Command, Event};
use ytmusic_tui::config::Config;
use ytmusic_tui::library::Library;
use ytmusic_tui::model::{Collection, CollectionKind, Item, Track};
use ytmusic_tui::ui;
use ytmusic_tui::youtube::{Error, Filter, Page, Reply, Request};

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

    fn wait(&mut self, secs: u64) -> &mut Self {
        self.now += Duration::from_secs(secs);
        self
    }

    /// El motor cumple lo que se le ha pedido y empieza a sonar.
    fn sound(&mut self) -> &mut Self {
        let mut at = None;
        for command in std::mem::take(&mut self.app.player.outbox) {
            match command {
                Command::Play { id, at: start, .. } | Command::Seek { id, at: start } => {
                    (self.audio, at) = (id, Some(start));
                }
                Command::Resume => at = Some(self.app.player.position(self.now)),
                Command::Pause | Command::Stop => at = None,
                Command::Volume(_) => {}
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
    s.shows(&["Cargando…"]);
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
        "Vol: 70%",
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
    s.press(KeyCode::Enter).sound().hides("▁");
    // Apagado, solo se despierta para el reloj.
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
    assert!(!s.app.animate(s.now, noise));
    s.write("v").shows(&["Visualizador: sí", "▁▁ ▁▁"]).hides("██ ██");
    for _ in 0..20 {
        assert!(s.app.animate(s.now, noise));
        assert!(!s.app.animate(s.now, noise));
        assert!(s.app.next_update(s.now).unwrap() < frame);
        s.now += frame;
    }
    s.shows(&["██ ██"]);
    // En pausa las barras bajan y después no despierta.
    s.press(KeyCode::Char(' '));
    let mut frames = 0;
    while s.app.next_update(s.now).is_some() {
        assert!(s.app.animate(s.now, silence));
        s.now += frame;
        frames += 1;
    }
    assert!((5..40).contains(&frames), "{frames} fotogramas");
    s.shows(&["En pausa", "▁▁ ▁▁"]).hides("██");
    s.write("v").shows(&["Visualizador: no"]).hides("▁");
    let saved: Vec<_> = s.app.unsaved.iter().map(|s| (s.section, s.key, s.value.as_str())).collect();
    assert_eq!(saved, [("visualizer", "enabled", "true"), ("visualizer", "enabled", "false")]);
    // Donde no cabe, lo dice y tampoco despierta.
    let mut s = Screen::with(100, 17, "[visualizer]\nenabled = true");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().hides("▁");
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
    s.press(KeyCode::End).press(KeyCode::Enter).shows(&["Álbum: Última estación", "Cargando…"]);
    assert_eq!(s.reply(Ok(songs())), Request::Browse("Última estación".into()));
    s.shows(&["Corriente"]).press(KeyCode::Esc).shows(&["Selección rápida"]);
    assert!(s.app.outbox.is_empty());
}

#[test]
fn modes_volume_and_likes() {
    let mut s = Screen::with_songs(120, 34);
    s.write("srr+-").shows(&["Shuffle: sí", "Repeat: una", "Vol: 70%"]);
    s.write("---").shows(&["Vol: 55%"]);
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
        ("+", "Volumen: 75%"),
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
    for leave in [KeyCode::Esc, KeyCode::Tab, KeyCode::Down] {
        s.write("/r").shows(&["Esc: salir y usar los atajos"]);
        let repeat = s.app.player.repeat;
        s.press(leave).hides("usar los atajos").write("r");
        assert_ne!(s.app.player.repeat, repeat);
    }
    assert_eq!(s.app.input.text, "rrr");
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
    assert_eq!(s.app.unsaved.last().unwrap().value, "\"rojo\"");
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
    s.shows(&["Resultados de \"marea\"", "Canciones (…)", "Cargando…"]);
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
    s.press(KeyCode::End).shows(&["Cargando…", "Canción 39"]);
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
    s.press(KeyCode::Tab).press(KeyCode::Enter).shows(&["Cargando…"]);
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
    s.restart().go(LIKED).hides("Faro");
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
    s.press(KeyCode::Down).write("d").shows(&["¿Borrar «quédate noche»?", "Tiene 1 canción."]);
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
