//! Los diseños del reproductor y de la pantalla, la barra de búsqueda de antes y el ratón.

use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use unicode_width::UnicodeWidthStr;
use ytmusic_tui::app::Dialog;
use ytmusic_tui::layout::{Decks, Listed, Screens};

use super::*;

impl Screen {
    /// Un gesto del ratón en una celda.
    pub fn at(&mut self, kind: MouseEventKind, (column, row): (u16, u16)) -> bool {
        self.text();
        self.app.mouse(&MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE }, self.now)
    }

    pub fn click(&mut self, at: (u16, u16)) -> &mut Self {
        self.at(MouseEventKind::Down(MouseButton::Left), at);
        self.at(MouseEventKind::Up(MouseButton::Left), at);
        self
    }

    /// Pulsa donde empieza ese texto; el último que haya.
    #[track_caller]
    pub fn click_on(&mut self, text: &str) -> &mut Self {
        let at = self.find(text);
        self.click(at)
    }

    #[track_caller]
    pub fn find(&mut self, text: &str) -> (u16, u16) {
        let screen = self.text();
        // Cada línea va entre comillas.
        let mut lines = screen.lines().enumerate().collect::<Vec<_>>().into_iter().rev();
        let found = lines.find_map(|(y, line)| Some((line[1..].rfind(text).map(|at| line[1..][..at].width())?, y)));
        let (x, y) = found.unwrap_or_else(|| panic!("falta {text:?} en:\n{screen}"));
        (x as u16, y as u16)
    }

    /// Escribe una orden y la da.
    pub fn say(&mut self, order: &str) -> &mut Self {
        self.app.dialog = None;
        self.write(":").write(&order[1..]).press(KeyCode::Enter)
    }
}

fn is_playing(s: &Screen, title: &str) -> bool {
    s.app.player.track().is_some_and(|track| &*track.title == title)
}

#[test]
fn the_player_has_buttons_to_press() {
    let mut s = Screen::with(100, 30, "[layout]\nplayer = \"buttons\"");
    s.reply(Ok(songs()));
    s.shows(&["Nada en reproducción", "⇄", "│◀", "▶│", "↻", "0/0"]);
    // Sin nada que sonar, lo dicen igual que las teclas.
    s.click_on("▶│").shows(&["No hay nada que reproducir"]);
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().wait(5).shows(&["▮▮", "Luz", "0:05", "1/4", "♡"]);
    s.click_on("▮▮").shows(&["▶"]).hides("▮▮");
    assert!(s.app.player.is_paused());
    s.click_on("▶│").shows(&["2/4"]);
    assert!(is_playing(&s, "Faro"));
    s.click_on("│◀");
    assert!(is_playing(&s, "Luz"));
    s.click_on("⇄").shows(&["Aleatorio: sí"]);
    s.click_on("↻").click_on("↻").shows(&["↻1", "Repetir: una"]);
    s.click_on("♡").shows(&["♥ Luz"]).hides("♡");

    // La barra lleva a ese punto, y el volumen se arrastra.
    // Al saltar de una a otra sigue en pausa.
    s.press(KeyCode::Char(' ')).sound();
    let ((left, y), (right, _)) = (s.find("0:00"), s.find("3:34"));
    s.click(((left + 4 + right) / 2, y));
    let at = s.app.player.position(s.now).as_secs();
    assert!((104..110).contains(&at), "{at}");
    let (x, y) = s.find("▁▁");
    s.at(MouseEventKind::Down(MouseButton::Left), (x, y));
    assert_eq!(s.app.player.volume, 0);
    assert!(s.at(MouseEventKind::Drag(MouseButton::Left), (x + 200, 0)));
    assert_eq!(s.app.player.volume, 100);
    s.at(MouseEventKind::Up(MouseButton::Left), (x, y));
    assert!(!s.at(MouseEventKind::Drag(MouseButton::Left), (x, y)));
    assert!(s.at(MouseEventKind::ScrollDown, (x, y)));
    assert_eq!(s.app.player.volume, 95);

    // Sin ratón no pasa nada.
    let mut s = Screen::with(100, 30, "[layout]\nplayer = \"buttons\"\n[ui]\nmouse = false");
    s.reply(Ok(songs()));
    let before = s.text();
    assert_eq!(s.click_on("▶│").text(), before);
}

#[test]
fn lists_and_menus_can_be_pressed() {
    let mut s = Screen::on_disk(120, 34, "[layout]\nplayer = \"compact\"");
    // Un clic elige y otro abre; en el menú de la izquierda basta uno.
    s.click_on("Faro");
    assert!(s.app.focus == Focus::Content && s.app.view().selected == 1 && s.app.player.track().is_none());
    s.click_on("Faro");
    assert!(is_playing(&s, "Faro"));
    s.click_on("Recently Played").shows(&["╭ Recently Played ─", "▶ Faro"]);
    s.click_on("? ayuda").shows(&["Reproducir / pausar"]).click((0, 0)).hides("Reproducir / pausar");
    s.click_on("/ buscar").write("luz").press(KeyCode::Enter);
    s.reply(Ok(songs()));
    s.click_on("Álbumes ").shows(&["Álbumes (…)"]);
    s.reply(Ok(Page { items: vec![collection(CollectionKind::Album, "Costa")], more: None }));
    s.shows(&["Costa"]);

    // La rueda mueve la lista que tiene debajo.
    s.click_on("Home").text();
    s.app.outbox.clear();
    s.app.focus = Focus::Content;
    s.at(MouseEventKind::ScrollDown, (5, 5));
    assert_eq!((s.app.focus, s.app.side), (Focus::Sidebar, 3));
    s.at(MouseEventKind::ScrollUp, (5, 5));
    assert_eq!(s.app.side, 0);

    // El menú de personalizar: el grupo, la fila, el valor y fuera.
    s.write("o").click_on("Volumen").shows(&["Dibujo del volumen"]);
    s.click_on("Con número").click_on("Con número").shows(&["Con número"]);
    assert!(!s.app.config.volume.percent);
    // Un sitio vacío del cuadro no lo cierra.
    let area = s.app.dialog_area.get();
    s.click((area.x + 1, area.bottom() - 2));
    assert!(s.app.dialog.is_some());
    s.click((area.x - 1, area.y)).hides("Personalizar");
    // Lo que se está escribiendo no se pierde.
    s.write("o").click_on("Animación").click_on("Fotogramas").click_on("Fotogramas").write("7").click((0, 0));
    assert!(matches!(s.app.dialog, Some(Dialog::Name { .. })));
    // En el buscador basta con un clic en lo que se propone.
    s.app.dialog = None;
    s.write("/fa").click_on("Faro");
    assert!(s.app.dialog.is_none() && is_playing(&s, "Faro"));
}

#[test]
fn the_old_bar_can_be_used_to_search() {
    let mut s = Screen::with(100, 30, "[search]\ncenter = false");
    s.reply(Ok(songs()));
    s.shows(&["Search ─", "Pulsa / para buscar"]).hides(": órdenes");
    // Se escribe en ella, sin nada en medio ni sugerencias.
    s.write("/").shows(&["Escribe y pulsa Enter", "Esc: cerrar"]).write("faro").shows(&["│ faro "]);
    assert_eq!(s.app.next_update(s.now), None);
    assert!(s.app.outbox.is_empty());
    s.press(KeyCode::Down).press(KeyCode::Enter);
    assert_eq!(s.reply(Ok(songs())), Request::Search { query: "faro".into(), filter: Filter::Songs });
    s.shows(&["Resultados de \"faro\"", "│ faro "]);
    // Vacía, Enter la cierra.
    s.write("/").press(KeyCode::Enter);
    assert!(s.app.dialog.is_none() && s.app.outbox.is_empty());
    // Las órdenes se despliegan debajo.
    s.write(":volu").shows(&["│ /volu", "/volumen"]).press(KeyCode::Esc);
    s.write(":volumen 30").press(KeyCode::Enter);
    assert_eq!(s.app.player.volume, 30);
    s.write(":volumen mucho").press(KeyCode::Enter).shows(&["│ /volumen mucho"]);
    assert!(s.app.dialog.is_some());
    s.press(KeyCode::Esc).click_on("Ayuda: ").shows(&["Reproducir / pausar"]).press(KeyCode::Esc);
    s.click_on("Search ─").shows(&["Esc: cerrar"]).click_on("Esc: cerrar").shows(&["Ayuda: "]);

    // Abajo, se despliegan hacia arriba.
    let mut s =
        Screen::with(100, 30, "[search]\ncenter = false\n[layout]\nrows = [\"panels\", \"player\", \"search\"]");
    s.reply(Ok(songs()));
    s.write(":volu").shows(&["/volumen"]);
    let (bar, list) = (s.find("│ /volu ").1, s.app.dialog_area.get());
    assert!(bar == 28 && list.bottom() == 27, "{bar} {list:?}");

    // Una pantalla sin barra la enseña solo mientras se escribe.
    let mut s = Screen::with(100, 30, "[search]\ncenter = false\n[layout]\nscreen = \"minimal\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).hides("Search ─").write("/").write("luz").shows(&["Search ─", "│ luz"]);
    s.press(KeyCode::Esc).hides("Search ─");

    // En el menú se pasa de una a otra.
    let mut s = Screen::on_disk(120, 34, "");
    s.hides("Search ─").row(Look::Center).press(KeyCode::Right).press(KeyCode::Esc).shows(&["Search ─"]);
    s.row(Look::Search);
    assert_eq!(s.app.look(Look::Search), "arriba");
    s.press(KeyCode::Right);
    assert_eq!(s.app.look(Look::Search), "abajo");
    // Sin sitio, solo sale mientras se escribe.
    s.press(KeyCode::Right).hides("Search ─");
    assert_eq!(s.app.look(Look::Search), "no");
    s.press(KeyCode::Right).press(KeyCode::Right);
    assert_eq!(s.app.look(Look::Search), "abajo");
    s.row(Look::Center).press(KeyCode::Right).press(KeyCode::Esc).hides("Search ─");
}

#[test]
fn every_design_draws_at_any_size() {
    // Son muchas: cada pantalla, en su hilo.
    std::thread::scope(|all| {
        for (i, (_, screen, _)) in Screens::ALL.iter().enumerate() {
            all.spawn(move || {
                for (j, (_, player, _)) in Decks::ALL.iter().enumerate() {
                    let config = format!(
                        "[layout]\nscreen = \"{screen}\"\nplayer = \"{player}\"\n[search]\ncenter = {}\n\
                         [visualizer]\nenabled = {}\n[animations]\nenabled = true",
                        (i + j) % 2 == 0,
                        (i + j) % 3 != 0
                    );
                    for width in [1, 39, 40, 47, 60, 71, 72, 100, 200] {
                        for height in [1, 13, 14, 20, 28, 40] {
                            draw_everything(Screen::with(width, height, &config));
                        }
                    }
                }
            });
        }
    });
}

fn draw_everything(mut s: Screen) {
    s.reply(Ok(home()));
    s.text();
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.app.animate(s.now, noise);
    s.text();
    s.write("f").text();
    s.press(KeyCode::Esc).write("/faro").text();
    s.press(KeyCode::Esc).write(":play fa").text();
    s.press(KeyCode::Esc).tell(Event::Failed("YouTube dice que no".into())).text();
    s.press(KeyCode::Tab).text();
}

#[test]
fn screens_put_each_piece_where_they_say() {
    // Como la imagen que mandó: la lista a un lado, y al otro lo que suena y lo que viene.
    let mut s = Screen::with(120, 34, "[layout]\nscreen = \"columns\"\nplayer = \"slim\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().wait(5).shows(&[
        "♪ YouTube Music",
        "Home",
        "Después",
        "Faro  Marea Alta",
        "Espacio pausa",
        "/ buscar",
        "o personalizar",
        "▶ Luz  Marea Alta · Costa Norte",
        "0:05",
    ]);
    s.hides("╭").hides("Library");
    // Un clic en la cola salta, y otro en las teclas hace lo suyo.
    s.click_on("Corriente  Marea Alta");
    assert!(is_playing(&s, "Corriente"));
    s.sound().click_on("Espacio pausa");
    assert!(s.app.player.is_paused());
    // El menú no tiene sitio: con Tab se abre donde la lista.
    s.press(KeyCode::Tab).shows(&["Library", "Recently Played", "Corriente  Marea Alta"]).hides("Título");
    s.press(KeyCode::Tab).shows(&["Título"]).hides("Library");
    // Los avisos no tapan una canción.
    s.write("s").shows(&["Aleatorio: sí"]);

    // La portada se pide en los tamaños en los que se ve.
    let mut s = Screen::with(120, 40, "[layout]\nscreen = \"wide\"\nplayer = \"card\"\n[ui]\nlist_covers = 0");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).text();
    let mut asked = s.app.ask_pictures();
    let sizes: Vec<_> = asked.iter().map(|wanted| (wanted.width, wanted.height)).collect();
    assert_eq!(sizes, [(26, 13), (10, 5)]);
    let wanted = asked.pop().unwrap();
    let film = Ok(Arc::new(picture(10, 5)));
    s.hides("▌");
    assert!(s.app.picture(pictures::Reply { wanted, film }));
    s.shows(&["▌"]);
    // La otra sigue esperando, y ninguna se vuelve a pedir.
    assert!(s.app.ask_pictures().is_empty());
    s.write("f").text();
    let large = s.app.ask_pictures();
    assert!(matches!(&*large, [one] if one.height > 20), "{large:?}");
    s.press(KeyCode::Esc).click_on("▌").text();

    // Con una portada basta: si está en el reproductor, no se repite bajo la barra lateral.
    let mut s = Screen::with(120, 40, "[ui]\nlist_covers = 0");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).text();
    let before = s.app.ask_pictures();
    s.app.dialog = None;
    s.say(":poner layout.player card").text();
    let after = s.app.ask_pictures();
    assert!(matches!((&*before, &*after), ([a], [b]) if a.height > 6 && b.height == 5), "{before:?} {after:?}");

    // Donde no cabe, la de siempre; y un reproductor alto cede el sitio a la lista.
    let mut s = Screen::with(60, 16, "[layout]\nscreen = \"wide\"\nplayer = \"center\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).shows(&["╭ Home", "Detenido", "Luz"]).hides("Library");
}

#[test]
fn a_player_is_drawn_by_the_person_and_seen_at_once() {
    let mut s = Screen::on_disk(110, 34, "");
    s.say("/taller reproductores").shows(&["─ Taller", "completo", "✓", "tarjeta", "El título de la canción"]);
    choose(&mut s, "Crear uno nuevo…");
    s.press(KeyCode::Enter).shows(&["Nuevo reproductor"]).write("mío").press(KeyCode::Enter);
    assert_eq!(edited(&mut s), "reproductores/mío.txt");
    s.shows(&["Se ha abierto su archivo", "tuyo", "El título de la canción", "▟██▙"]);
    // Cada vez que se guarda, se ve.
    let file = "reproductores/mío.txt";
    s.file(file, "buttons = \"brackets\"\ntitle = \" MI RADIO \"\n===\n {play} {titulo} <{>}> {tiempo}/{total} \n");
    s.wait(2);
    s.app.animate(s.now, noise);
    s.shows(&[" MI RADIO ─", "[▮▮] El título de la canción <", "> 1:23/3:34"]);
    s.file(file, "===\n{titlo}\n").wait(2);
    s.app.animate(s.now, noise);
    s.shows(&["Tiene un error. línea 1 del dibujo: no existe {titlo}"]);
    s.press(KeyCode::Enter).shows(&["Antes hay que arreglar el error"]);
    s.file(file, "colors = { titulo = \"#010203\" }\nborders = \"none\"\n===\n{titulo} ~ {estado}\n").wait(2);
    s.app.animate(s.now, noise);
    s.press(KeyCode::Enter).shows(&["Reproductor: mío"]).press(KeyCode::Esc).press(KeyCode::Esc);
    assert!(s.read("config.toml").contains("player = \"reproductores/mío.txt\""));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().shows(&["Luz ~ Reproduciendo"]);
    let (x, y) = s.find("Luz ~");
    let cell = s.terminal.backend().buffer()[(x, y)].clone();
    assert_eq!(cell.fg, Color::Rgb(1, 2, 3));
    // Si se estropea, se dice y se ve el de siempre; al arreglarlo, vuelve.
    s.file(file, "hola");
    assert!(s.app.reload());
    s.shows(&["No se puede usar reproductores/mío.txt: falta una línea con ===", "▶ Reproduciendo │ Shuffle"]);
    s.file(file, "===\n<<{titulo}>>\n");
    s.app.reload();
    s.shows(&["<<Luz>>"]);
    // El menú los recorre, con el de la persona al final.
    s.row(Look::Deck).shows(&["Diseño del reproductor", "mío"]).press(KeyCode::Right).shows(&["completo"]);
    s.press(KeyCode::Left).press(KeyCode::Enter).shows(&["─ Taller", "mío"]);
    s.press(KeyCode::Delete).shows(&["Borrar el diseño", "¿Borrar «mío»?"]).press(KeyCode::Enter).shows(&["Borrada"]);
    assert_eq!(s.app.config.layout.player.key(), "full");
}

#[test]
fn a_screen_is_drawn_by_the_person() {
    let mut s = Screen::on_disk(120, 36, "");
    s.say("/crear pantalla mi casa");
    assert_eq!(edited(&mut s), "pantallas/mi casa.txt");
    s.shows(&[" mi casa ─", "lista de canciones", "reproductor", "cola"]);
    // Al usarla se pone también el reproductor que propone.
    s.press(KeyCode::Enter).shows(&["Pantalla: mi casa"]).press(KeyCode::Esc).press(KeyCode::Esc);
    assert_eq!(s.app.config.layout.player.key(), "card");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.shows(&["╭ Library", "╭ Playlists", "╭ Cola", "Espacio pausa", "Reproduciendo"]);
    let text = "borders = \"double\"\nx = { text = \"RADIO\\nCASA\", color = \"#0a0b0c\", align = \"right\" }\n\
                l = { title = \"Mis cosas\", background = \"#102030\" }\n\nplayer = \"reproductores/no-está.txt\"\n\
                ===\nxxxxxxxx\nllllllll\nrrrrrrrr\n";
    s.file("pantallas/mi casa.txt", text);
    s.app.reload();
    s.shows(&["╔ Mis cosas ═", "RADIO", "CASA"]).hides("Library");
    let (x, y) = s.find("RADIO");
    assert_eq!((x, s.terminal.backend().buffer()[(x, y)].fg), (114, Color::Rgb(0x0a, 0x0b, 0x0c)));
    let (x, y) = s.find("Título");
    assert_eq!(s.terminal.backend().buffer()[(x, y)].bg, Color::Rgb(0x10, 0x20, 0x30));
    // Uno que no está no se pone, y lo que ya no manda lo dice.
    s.row(Look::Screen).press(KeyCode::Left).press(KeyCode::Right).shows(&["mi casa"]);
    assert_eq!(s.app.config.layout.player.key(), "slim");
    assert_eq!(s.app.look(Look::Sidebar), "lo dice el diseño");
    s.row(Look::Sidebar).press(KeyCode::Right).shows(&["su sitio lo dice el propio diseño"]);
    s.press(KeyCode::Esc);
    s.file("pantallas/mi casa.txt", "===\nssss\n");
    s.app.reload();
    s.shows(&["falta la lista de canciones", "╭ Home"]);

    // De las incluidas se hace una copia, y la guía cuenta todo.
    s.say("/taller pantallas");
    choose(&mut s, "dos columnas");
    s.write("e").shows(&["Se ha hecho una copia, «mi-dos-columnas»"]);
    assert_eq!(edited(&mut s), "pantallas/mi-dos-columnas.txt");
    choose(&mut s, "Leer cómo se hacen…");
    s.press(KeyCode::Enter);
    assert_eq!(edited(&mut s), "guia-disenos.txt");
    assert!(s.read("guia-disenos.txt").contains("CÓMO HACER TU PANTALLA"));
}

#[test]
fn designs_do_not_wake_the_app() {
    // Quieto o en pausa, nada; las barras del reproductor solo se mueven con la música.
    let mut s = Screen::with(120, 40, "[layout]\nscreen = \"cover\"\nplayer = \"center\"");
    s.reply(Ok(songs()));
    assert_eq!(s.run(5), 0);
    assert!(s.app.spectrum.is_some());
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
    assert!(s.app.next_update(s.now).unwrap() < Duration::from_millis(500));
    s.press(KeyCode::Char(' '));
    assert!(s.run(200) < 200);
    assert_eq!(s.app.next_update(s.now), None);
    let mut s = Screen::with(120, 40, "[layout]\nscreen = \"wide\"\nplayer = \"card\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
    assert_eq!(s.app.next_update(s.now), Some(Duration::from_secs(1)));
    assert!(s.app.spectrum.is_none());
    // Lo mismo que una tecla: el ratón no deja nada en marcha.
    s.click_on("▮▮").run(3);
    assert_eq!(s.app.next_update(s.now), None);
}
