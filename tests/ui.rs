//! La interfaz completa contra una terminal en memoria, manejada solo con teclas.

use std::time::{Duration, Instant};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ytmusic_tui::app::{App, Content, Focus};
use ytmusic_tui::config::Config;
use ytmusic_tui::ui;

struct Screen {
    app: App,
    terminal: Terminal<TestBackend>,
    now: Instant,
}

impl Screen {
    fn new(width: u16, height: u16) -> Self {
        Self::with(width, height, "")
    }

    fn with(width: u16, height: u16, config: &str) -> Self {
        Self {
            app: App::new(Config::parse(config).unwrap()),
            terminal: Terminal::new(TestBackend::new(width, height)).unwrap(),
            now: Instant::now(),
        }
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
        self.app.tick(self.now);
        self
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
    Screen::new(120, 34).shows(&[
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
        "Luz de medianoche",
        "3:34",
        "Detenido",
        "Shuffle: no",
        "Repeat: no",
        "Vol: 70%",
        "Nada en reproducción",
        "DEMO",
    ]);
}

#[test]
fn every_size_draws_without_panicking() {
    // Los límites de cada distribución y sus vecinos.
    for width in [1, 2, 39, 40, 41, 50, 51, 61, 65, 66, 71, 72, 73, 100, 200] {
        for height in [1, 2, 13, 14, 15, 21, 22, 23, 40, 60] {
            let mut s = Screen::new(width, height);
            s.text();
            s.press(KeyCode::Tab).press(KeyCode::Enter).text();
            s.write("c").text();
            s.write("/faro").text();
            s.press(KeyCode::Enter).text();
            s.write("?").text();
        }
    }
}

#[test]
fn plays_from_a_list_and_time_advances() {
    let mut s = Screen::new(120, 34);
    s.press(KeyCode::Tab).press(KeyCode::Down).press(KeyCode::Enter);
    s.shows(&["Reproduciendo", "Marea Alta · Costa Norte", "0:00", "3:07"]);
    s.wait(65).shows(&["1:05"]);
    s.press(KeyCode::Right).shows(&["1:15"]).press(KeyCode::Left).press(KeyCode::Left).shows(&["0:55"]);
    s.press(KeyCode::Char(' ')).wait(30).shows(&["En pausa", "0:55"]);
    s.write("n").shows(&["En pausa", "Sal en la ventana"]);
    s.press(KeyCode::Char(' ')).wait(246).shows(&["Reproduciendo", "3:21"]);
}

#[test]
fn modes_volume_and_likes() {
    let mut s = Screen::new(120, 34);
    s.write("srr+-").shows(&["Shuffle: sí", "Repeat: una", "Vol: 70%"]);
    s.write("---").shows(&["Vol: 55%"]);
    s.press(KeyCode::Tab).press(KeyCode::Down).write("l").shows(&["♥ Faro"]);
    s.write("l").shows(&["Ya no te gusta: Faro"]).press(KeyCode::Down).hides("♥ Faro");
}

#[test]
fn search_has_categories_and_letters_are_text() {
    let mut s = Screen::new(120, 34);
    s.write("/nqs").shows(&["nqs"]);
    assert!(!s.app.quit);
    (0..3).for_each(|_| {
        s.press(KeyCode::Backspace);
    });
    s.write("mrea").press(KeyCode::Home).press(KeyCode::Right).write("a").press(KeyCode::Enter);
    s.shows(&["Resultados de \"marea\"", "Canciones (4)", "Artistas (1)", "Álbumes (1)", "Playlists (0)", "Corriente"]);
    s.press(KeyCode::Tab).press(KeyCode::Enter).shows(&["Artista: Marea Alta", "Corriente"]);
    s.press(KeyCode::Esc).shows(&["Resultados de \"marea\""]);
    s.write("/").write("zzz").press(KeyCode::Enter).shows(&["Sin resultados"]);
}

#[test]
fn queue_can_be_filled_and_emptied() {
    let mut s = Screen::new(120, 34);
    s.write("c").shows(&["Cola (0)", "La cola está vacía"]).press(KeyCode::Esc);
    assert_eq!(s.app.focus, Focus::Content);
    s.write("a").press(KeyCode::Down).write("a").shows(&["Añadida a la cola: Faro"]);
    s.write("c").shows(&["Cola (2)"]);
    s.press(KeyCode::Char(' ')).shows(&["Reproduciendo"]);
    s.write("d").shows(&["Cola (1)", "Marea Alta · Costa Norte"]);
    s.write("d").shows(&["Cola (0)", "Detenido"]);
    assert!(matches!(s.app.view().content, Content::Queue));
}

#[test]
fn sidebar_opens_sections_playlists_and_history() {
    let mut s = Screen::new(120, 34);
    let go = |s: &mut Screen, row: usize| {
        s.app.focus = Focus::Sidebar;
        s.press(KeyCode::Home);
        (0..row).for_each(|_| {
            s.press(KeyCode::Down);
        });
        s.press(KeyCode::Enter);
    };
    go(&mut s, 5);
    s.shows(&["Todavía no has reproducido nada"]);
    go(&mut s, 4);
    s.shows(&["♥ Luz de medianoche"]).press(KeyCode::Enter);
    go(&mut s, 5);
    s.shows(&["♥ Luz de medianoche"]);
    go(&mut s, 7);
    s.shows(&["Workshop Tapes", "Canciones"]).press(KeyCode::Enter).shows(&["Álbum: Costa Norte"]);
    go(&mut s, 9);
    s.shows(&["Playlist: Para concentrarse", "夜の電車"]);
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
    s.shows(&["Your Library"]).hides("Título");
    s.press(KeyCode::Tab).shows(&["Título"]).hides("Your Library");
}

#[test]
fn a_tick_only_changes_the_player_bar() {
    let mut s = Screen::new(120, 34);
    s.press(KeyCode::Tab).press(KeyCode::Enter).text();
    let before = s.terminal.backend().buffer().clone();
    s.wait(1).text();
    let changed = before.diff(s.terminal.backend().buffer());
    assert!((1..=2).contains(&changed.len()), "cambiaron {} celdas", changed.len());
}
