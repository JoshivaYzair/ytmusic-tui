//! Cada sección de la pantalla por separado: dónde va, qué forma tiene y cómo se viste.

use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEventKind};
use ytmusic_tui::app::{Dialog, Trait};
use ytmusic_tui::design::map::What;
use ytmusic_tui::layout::{Listed, Side};
use ytmusic_tui::sections::ENTRIES;
use ytmusic_tui::theme::contrast;

use super::*;

impl Screen {
    /// Con Library en una línea encima de la lista, y lo que diga `config`.
    fn with_nav(config: &str) -> Self {
        let config = format!("[layout]\ntop = [\"library\"]\n[sections.library]\nshape = \"nav\"\n{config}");
        let mut s = Self::with(120, 30, &config);
        s.reply(Ok(songs()));
        s
    }

    /// Abre el cuadro de una sección en una de sus filas.
    fn part(&mut self, what: What, part: Trait) -> &mut Self {
        self.row(Look::Section(what)).press(KeyCode::Enter);
        let at = Trait::of(what).iter().position(|own| *own == part).unwrap();
        (0..at).for_each(|_| {
            self.press(KeyCode::Down);
        });
        self.shows(&[part.name(what)])
    }

    fn times(&mut self, count: usize, code: KeyCode) -> &mut Self {
        (0..count).for_each(|_| {
            self.press(code);
        });
        self
    }

    /// El color de detrás de la primera celda de ese texto.
    #[track_caller]
    fn behind(&mut self, text: &str) -> Color {
        let (x, y) = self.find(text);
        self.terminal.backend().buffer()[(x, y)].bg
    }

    fn side_of(&self, what: What) -> Option<Side> {
        self.app.config.layout.find(what).map(|(side, _)| side)
    }
}

#[test]
fn library_can_go_in_a_line() {
    let mut s = Screen::with_nav("");
    let line = s.find("Home   ").1;
    for (_, name, _) in &ENTRIES[1..9] {
        let text = s.text();
        let row = text.lines().nth(usize::from(line)).unwrap();
        assert!(row.contains(name), "falta {name} en {row}");
    }
    // Las playlists se quedan a un lado, y las canciones debajo.
    assert!(s.find("Ninguna todavía").1 > line && s.find("Luz").1 > line);

    // Las flechas van de una a otra, y hacia abajo se llega a la lista.
    assert_eq!((s.app.focus, s.app.side), (Focus::Sidebar, 0));
    s.press(KeyCode::Right).press(KeyCode::Right);
    assert_eq!(s.app.side, 2);
    s.press(KeyCode::Left);
    assert_eq!(s.app.side, 1);
    s.press(KeyCode::End);
    assert_eq!(s.app.side, 8);
    s.press(KeyCode::Right);
    assert_eq!(s.app.side, 8);
    s.press(KeyCode::Down);
    assert_eq!(s.app.focus, Focus::Content);
    s.press(KeyCode::Tab);
    assert_eq!((s.app.focus, s.app.side), (Focus::Sidebar, 8));

    // Se abren con Enter y con un clic.
    s.press(KeyCode::Home).times(4, KeyCode::Right).press(KeyCode::Enter).shows(&["Todavía no has marcado canciones"]);
    s.click_on("Recently Played").shows(&["Recently Played ─"]);

    // Con mayúsculas, las flechas siguen siendo de la canción.
    let mut s = Screen::with_nav("");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().wait(30).press(KeyCode::Tab);
    assert_eq!(s.app.focus, Focus::Sidebar);
    s.app.key(&KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT), s.now);
    assert_eq!((s.app.side, s.app.player.position(s.now).as_secs()), (0, 20));
}

#[test]
fn buttons_icons_and_names_are_chosen_one_by_one() {
    let mut s = Screen::with(
        120,
        34,
        "[layout]\ntop = [\"library\"]\n[sections.library]\nshape = \"buttons\"\nicons = \"simple\"\n\
         items = [\"liked\", \"home\", \"recent\"]\n[names]\nhome = \"Inicio\"\n[icons]\nrecent = \"⏲\"",
    );
    s.reply(Ok(songs()));
    s.shows(&["│ ♥ Liked Songs │  │ ⌂ Inicio │  │ ⏲ Recently Played │", "╭ Inicio ─"]).hides("Explore");
    // El orden es el que se ha dicho.
    assert_eq!(s.app.side, 0);
    s.press(KeyCode::Left);
    assert_eq!(s.app.side, 4);
    s.press(KeyCode::Right).press(KeyCode::Right);
    assert_eq!(s.app.side, 5);
    // Una que no está en el menú se puede abrir igual, y las flechas empiezan por la primera.
    s.say("/ir explore").shows(&["╭ Explore ─"]);
    s.app.outbox.clear();
    s.press(KeyCode::Tab).press(KeyCode::Right);
    assert_eq!(s.app.side, 4);

    // Solo con iconos, a un lado, casi no ocupa.
    let mut s = Screen::with(80, 30, "[layout]\nleft = [\"library\"]\n[sections.library]\nshape = \"icons\"");
    s.reply(Ok(songs()));
    assert!(s.find("╭ Home ─").0 < 8);
    let (first, second) = (s.find("⌂"), s.find("◊"));
    assert_eq!((first.0, first.1 + 2), second);
    s.press(KeyCode::Down).press(KeyCode::Down);
    assert_eq!(s.app.side, 2);
}

#[test]
fn songs_can_go_in_cards_and_in_two_lines() {
    let mut s = Screen::with(100, 40, "[sections.list]\nshape = \"cards\"");
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab);
    let (first, second, fourth) = (s.find("Luz"), s.find("Faro"), s.find("Corriente"));
    assert!(first.1 == second.1 && first.0 < second.0 && fourth.1 > first.1, "{first:?} {second:?} {fourth:?}");
    s.shows(&["Marea Alta", "3:34"]);
    let across = s.app.across.get();
    assert!((2..4).contains(&across), "{across}");
    // De una a otra, y de una fila a la siguiente.
    s.press(KeyCode::Right);
    assert_eq!(s.app.view().selected, 1);
    s.press(KeyCode::Down);
    assert_eq!(s.app.view().selected, (1 + across).min(3));
    s.press(KeyCode::Up).press(KeyCode::Enter).sound().shows(&["▶ "]);
    assert!(s.app.player.track().is_some());
    // Su miniatura se pide del tamaño de la tarjeta.
    s.text();
    let wanted = s.app.ask_pictures();
    let list = wanted.iter().find(|wanted| matches!(wanted.source, Source::List(_))).unwrap();
    assert!(list.width > 20 && list.height == (list.width * 9 + 16) / 32, "{}x{}", list.width, list.height);
    // Un clic elige, y el segundo abre.
    s.click_on("Corriente");
    assert_eq!(s.app.view().selected, 3);

    // Los títulos de cada grupo van solos, y no se eligen.
    let mut s = Screen::with(100, 40, "[ui]\nlist_covers = 0\n[sections.list]\nshape = \"cards\"");
    s.reply(Ok(home()));
    s.press(KeyCode::Tab).shows(&["Selección rápida", "Álbumes nuevos", "Última estación"]);
    assert_eq!(s.app.view().selected, 1);
    s.press(KeyCode::Down);
    assert_eq!(s.app.view().selected, 4);
    s.press(KeyCode::Up);
    assert_eq!(s.app.view().selected, 1);

    let mut s = Screen::with(100, 30, "[sections.list]\nshape = \"two\"");
    s.reply(Ok(songs()));
    let (title, artist) = (s.find("Luz"), s.find("Marea Alta · Costa Norte"));
    s.hides("Artista");
    assert!(artist.1 > title.1);
}

#[test]
fn each_section_has_its_own_look() {
    let (blue, cream) = (Color::Rgb(16, 32, 64), Color::Rgb(255, 243, 214));
    let config = "[theme]\nname = \"nord\"\n[layout]\nright = [\"queue\"]\n\
                  [sections.queue]\nbackground = \"#fff3d6\"\nborder_color = \"#c08030\"\nborders = \"double\"\n\
                  title = \"» {} «\"\ntitle_align = \"right\"\ncolor = \"#202020\"\n\
                  [sections.library]\nbackground = \"#102040\"\nborders = \"none\"\ntitle = \"\"\npadding = 2\n\
                  [sections.player]\nbackground = \"accent\"";
    let mut s = Screen::with(120, 30, config);
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.shows(&["» Cola «", "╔══", "╚══"]).hides("╭ Library");
    assert_eq!((s.behind("» Cola «"), s.behind("Recently Played")), (cream, blue));
    assert_eq!(s.color("╔"), Color::Rgb(192, 128, 48));
    let (accent, back) = (s.app.config.theme.accent().fg.unwrap(), s.app.config.theme.background);
    assert_eq!((s.behind("Reproduciendo"), s.behind("Título")), (accent, back));
    // Lo que no se ha tocado sigue como estaba.
    s.shows(&["╭ Playlists ─", "╭ Home ─"]);
    // Con margen, sin marco: dos celdas y la marca.
    assert_eq!(s.find("Recently Played").0, 4);
    // El título de la derecha llega hasta el borde.
    assert_eq!(s.find("» Cola «").0 + 8, 118);
}

#[test]
fn a_dark_section_can_be_read_in_a_light_theme() {
    let dark = Color::Rgb(0x1d, 0x3d, 0x60);
    let config = "[theme]\nname = \"claro\"\n[sections.library]\nbackground = \"#1d3d60\"\n\
                  [sections.list]\nbackground = \"#1d3d60\"";
    let mut s = Screen::with(120, 30, config);
    s.reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Char('s')).shows(&["Aleatorio: "]);
    // También el aviso que sale en su borde.
    for text in ["Explore", "Título", "Aleatorio: "] {
        let (x, y) = s.find(text);
        let ink = s.terminal.backend().buffer()[(x, y)].fg;
        assert_eq!(s.behind(text), dark, "{text}");
        assert!(contrast(ink, dark) >= Some(3.0), "{text}: {ink}");
    }
}

#[test]
fn a_section_goes_to_any_side_or_to_none() {
    let mut s = Screen::on_disk(130, 44, "");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    let look = |s: &mut Screen, what| {
        s.text();
        s.app.look(Look::Section(what))
    };
    assert_eq!(look(&mut s, What::Queue), "no se ve");
    s.hides("╭ Cola").row(Look::Section(What::Queue));
    let list = |s: &mut Screen| s.find("╭ Home").1;
    let mut seen = Vec::new();
    for side in Side::ALL {
        s.press(KeyCode::Right);
        assert_eq!(look(&mut s, What::Queue), format!("{} · lista", side.text()));
        assert_eq!(s.side_of(What::Queue), Some(side));
        let dialog = s.app.dialog.take();
        let (queue, top) = (s.find("╭ Cola"), list(&mut s));
        seen.push((queue.0, queue.1.cmp(&top)));
        s.app.dialog = dialog;
    }
    use std::cmp::Ordering::*;
    assert_eq!(seen, [(0, Less), (0, Greater), (seen[2].0, Equal), (0, Greater)]);
    assert!(seen[2].0 > 80);
    // En el archivo queda escrito en qué lado va cada una.
    assert!(
        s.read("config.toml").contains("\nbottom = [\"visualizer\", \"queue\", \"player\"]"),
        "{}",
        s.read("config.toml")
    );
    s.press(KeyCode::Right).press(KeyCode::Esc).hides("╭ Cola");
    assert_eq!(s.side_of(What::Queue), None);

    // Todas se pueden quitar, y la lista se queda con su sitio.
    for (what, ..) in What::SECTIONS.into_iter().filter(|(what, ..)| *what != What::List) {
        s.part(what, Trait::Place).press(KeyCode::Delete);
        assert_eq!(look(&mut s, what), "no se ve", "{what:?}");
    }
    s.press(KeyCode::Esc).press(KeyCode::Esc);
    assert_eq!(s.find("╭ Home"), (0, 0));
    // Sin sitio propio, el menú se abre en el de la lista.
    s.press(KeyCode::Tab).shows(&["Liked Songs", "Artists"]);
    s.press(KeyCode::Tab).hides("Liked Songs");
}

#[test]
fn a_section_is_changed_from_the_menu_and_seen_at_once() {
    let mut s = Screen::on_disk(130, 44, "");
    // En una línea pasa arriba ella sola, y en una lista vuelve a su lado.
    s.part(What::Sections, Trait::Shape).press(KeyCode::Right);
    assert_eq!(s.side_of(What::Sections), Some(Side::Top));
    s.shows(&["Forma", "en una línea", "Home    Search", "Sección: Library"]);
    // El cuadro se aparta de lo que se está cambiando.
    let (dialog, line) = (s.app.dialog_area.get(), s.find("Home    Search").1);
    assert!(dialog.y > line, "{dialog:?}");
    assert!(s.read("config.toml").contains("[sections.library]"));
    assert!(s.read("config.toml").contains("\nshape = \"nav\""));
    s.press(KeyCode::Left);
    assert_eq!(s.side_of(What::Sections), Some(Side::Left));
    s.press(KeyCode::Right);

    // Iconos, borde y colores.
    s.press(KeyCode::Down).press(KeyCode::Right).shows(&["⌂ Home"]).press(KeyCode::Right).shows(&["🏠"]);
    s.part(What::Sections, Trait::Borders).press(KeyCode::Right).press(KeyCode::Right).shows(&["finos"]);
    s.part(What::Sections, Trait::Background).press(KeyCode::Enter).write("#102030").press(KeyCode::Enter);
    s.shows(&["#102030", "Sección: Library"]);
    assert_eq!(s.behind("🏠"), Color::Rgb(16, 32, 48));
    // Lo que no se entiende se explica, y lo escrito no se pierde.
    s.press(KeyCode::Enter).write("x").press(KeyCode::Enter).shows(&["color desconocido", "#102030x"]);
    s.press(KeyCode::Esc).shows(&["Sección: Library"]);
    // Suprimir quita un cambio.
    s.press(KeyCode::Delete).shows(&["Sección: Library"]);
    assert_eq!(s.app.trait_text(What::Sections, Trait::Background), "el del tema");

    // El título se escribe, o se quita.
    s.part(What::List, Trait::Title).press(KeyCode::Enter).write(" ♫").press(KeyCode::Enter).shows(&["╭ Home ♫ ─"]);
    s.press(KeyCode::Right).hides("Home ♫").press(KeyCode::Right).shows(&["╭ Home ─"]);

    // Tab pasa a la siguiente sin salir.
    s.part(What::Sections, Trait::Borders).press(KeyCode::Tab).shows(&["Sección: Playlists"]);
    s.press(KeyCode::BackTab).press(KeyCode::BackTab).shows(&["Sección: Un texto tuyo"]);
    // Y al volver, el menú está en ella.
    s.press(KeyCode::Esc);
    assert!(matches!(s.app.dialog, Some(Dialog::Look { look: Look::Section(What::Words), .. })));

    // Todo vuelve a ser como venía, y no queda nada en el archivo.
    s.part(What::Sections, Trait::Reset).press(KeyCode::Enter);
    assert_eq!(s.side_of(What::Sections), Some(Side::Left));
    s.press(KeyCode::Esc).press(KeyCode::Esc).hides("🏠").shows(&["╭ Library ─"]);
    let file = s.read("config.toml");
    assert!(!file.lines().any(|line| line.starts_with("shape") || line.starts_with("icons")), "{file}");
}

#[test]
fn the_entries_of_library_are_arranged() {
    let mut s = Screen::on_disk(130, 44, "");
    s.part(What::Sections, Trait::Entries).press(KeyCode::Enter).shows(&["Entradas de Library", "✓ ⌂  Home"]);
    // Quitar Explore, y Liked Songs la primera.
    s.press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Enter);
    assert!(!s.app.config.sections.items.contains(&2));
    s.press(KeyCode::Home).times(3, KeyCode::Down).times(5, KeyCode::Left);
    assert_eq!(s.app.config.sections.items, [4, 0, 1, 3, 5, 6, 7, 8]);
    // Su nombre y su icono.
    s.press(KeyCode::Char('e')).times(20, KeyCode::Backspace).write("Favoritas").press(KeyCode::Enter);
    s.press(KeyCode::Char('i')).write("💜").press(KeyCode::Enter).shows(&["💜 Favoritas (Liked Songs)"]);
    s.press(KeyCode::Char('i')).write("demasiado").press(KeyCode::Enter).shows(&["icons.liked"]).press(KeyCode::Esc);
    s.times(3, KeyCode::Esc).shows(&["💜 Favoritas"]).hides("Explore");
    let file = s.read("config.toml");
    assert!(file.contains("\nitems = [\"liked\", \"home\", \"search\", \"library\""), "{file}");
    // La sección se llama igual por dentro, y en el buscador.
    s.go(0).shows(&["╭ Favoritas ─"]).write("/").write("favori").shows(&["Favoritas"]).press(KeyCode::Esc);
    // La última no se puede quitar: para eso está su sitio.
    s.part(What::Sections, Trait::Entries).press(KeyCode::Enter);
    for _ in 0..8 {
        s.press(KeyCode::Home).press(KeyCode::Enter);
    }
    s.shows(&["Tiene que quedar una"]);
    assert_eq!(s.app.config.sections.items.len(), 1);
}

#[test]
fn a_right_click_changes_what_is_under_it() {
    let mut s = Screen::on_disk(120, 34, "");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    for (text, name) in
        [("Recently Played", "Library"), ("Faro", "Lista de canciones"), ("Reproduciendo", "Reproductor")]
    {
        let at = s.find(text);
        s.at(MouseEventKind::Down(MouseButton::Right), at);
        s.shows(&[&format!("Sección: {name}")]).press(KeyCode::Esc).press(KeyCode::Esc);
        assert!(s.app.dialog.is_none());
    }
    s.say("/seccion cola").shows(&["Sección: Cola"]).press(KeyCode::Esc).press(KeyCode::Esc);
    s.say("/seccion library").shows(&["Sección: Library"]).press(KeyCode::Esc).press(KeyCode::Esc);
    s.say("/poner sections.queue.borders double");
    assert_eq!(s.app.trait_text(What::Queue, Trait::Borders), "dobles");
}

#[test]
fn a_drawn_screen_keeps_its_places() {
    let mut s = Screen::on_disk(130, 40, "[layout]\nscreen = \"columns\"");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.part(What::Keys, Trait::Place).shows(&["donde dice el diseño"]);
    s.part(What::Words, Trait::Place);
    s.part(What::Player, Trait::Place).shows(&["donde dice el diseño"]).press(KeyCode::Right);
    s.shows(&["Su sitio lo dice el diseño"]);
    // Pero cada una se viste igual, también con la pantalla dibujada.
    s.part(What::List, Trait::Background).press(KeyCode::Enter).write("#203040").press(KeyCode::Enter);
    s.times(2, KeyCode::Esc);
    assert_eq!(s.behind("Título"), Color::Rgb(32, 48, 64));
}

/// Cada forma de cada sección, en cada lado, en cualquier tamaño.
#[test]
fn every_shape_draws_anywhere() {
    let draw = |config: &str, (width, height): (u16, u16)| {
        let mut s = Screen::with(width, height, config);
        s.text();
        s.reply(Ok(home()));
        s.text();
        s.app.library.create("Una").unwrap();
        s.press(KeyCode::Tab).press(KeyCode::Enter).sound().text();
        for code in [KeyCode::Tab, KeyCode::Right, KeyCode::Down, KeyCode::Left, KeyCode::Up, KeyCode::End] {
            s.press(code).text();
        }
        s.write("/").write("luz").text();
        assert!(s.app.dialog.is_some(), "{config}");
    };
    for (what, key, ..) in What::SECTIONS {
        let shapes: Vec<_> = what.shapes().iter().map(|shape| format!("shape = \"{}\"\n", shape.key())).collect();
        let shapes = if shapes.is_empty() { vec![String::new()] } else { shapes };
        for (n, shape) in shapes.iter().enumerate() {
            for side in Side::ALL {
                let place = if what == What::List { String::new() } else { format!("{} = [\"{key}\"]", side.key()) };
                for (m, dress) in ["", "borders = \"none\"\npadding = 8", "icons = \"emoji\"\nwidth = 9\nheight = 1"]
                    .into_iter()
                    .enumerate()
                {
                    let config = format!(
                        "[layout]\n{place}\n[visualizer]\nenabled = true\n[search]\ncenter = {}\n\
                         [sections.{key}]\n{shape}{dress}\n{}",
                        n % 2 == 0,
                        if what == What::Words { "text = \"uno\\ndos\"" } else { "" },
                    );
                    let sizes = [(40, 10), (71, 14), (72, 20), (100, 30), (160, 50)];
                    draw(&config, sizes[(n + m + side as usize) % sizes.len()]);
                    draw(&config, sizes[(n + m + side as usize + 2) % sizes.len()]);
                }
            }
        }
    }
}

#[test]
fn sections_do_not_wake_the_app() {
    let config = "[layout]\ntop = [\"library\", \"text\"]\nright = [\"queue\", \"now\"]\nbottom = [\"player\", \"keys\"]\n\
                  [sections.library]\nshape = \"nav\"\n[sections.list]\nshape = \"cards\"\n\
                  [sections.text]\ntext = \"hola\"";
    let mut s = Screen::with(130, 40, config);
    s.reply(Ok(songs()));
    assert_eq!(s.run(50), 0);
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound().press(KeyCode::Char(' '));
    assert_eq!(s.run(50), 0);
}
