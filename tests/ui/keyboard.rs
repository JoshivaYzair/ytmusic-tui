//! Cambiar las teclas desde la aplicación.

use ratatui::crossterm::event::KeyModifiers;
use ytmusic_tui::config::Config;

use super::*;

/// Pulsa algo con Ctrl.
fn ctrl(s: &mut Screen, c: char) {
    s.app.key(&KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL), s.now);
}

#[test]
fn a_key_is_changed_by_pressing_the_new_one() {
    let mut s = Screen::on_disk(110, 34, "");
    s.press(KeyCode::Tab).write("?").shows(&["Ayuda", "Enter: cambiar las teclas"]).press(KeyCode::Enter);
    s.shows(&["Teclas", "Moverse", "Subir en la lista", "↑"]).press(KeyCode::Tab).shows(&["Canción siguiente"]);
    s.press(KeyCode::Down).press(KeyCode::Enter);
    s.shows(&["Pulsa la tecla nueva para:", "Canción siguiente", "Esc: dejarlo como está"]);
    // Ni Q cierra la aplicación mientras se espera.
    s.press(KeyCode::Char('x')).shows(&["• x", "Canción siguiente: x"]).hides("Pulsa la tecla");
    assert!(s.read("config.toml").contains("\nnext = [\"x\"]\n"));
    // Otra más, con Ctrl; y Esc lo deja como está.
    s.write("+").shows(&["Pulsa otra tecla más para:"]);
    ctrl(&mut s, 'n');
    s.shows(&["• x  Ctrl+n"]).press(KeyCode::Enter).press(KeyCode::Esc).shows(&["• x  Ctrl+n"]);
    // Una que ya hace algo se le puede quitar.
    s.press(KeyCode::Enter).write("p").shows(&["p ya es para: Canción anterior", "¿Se la quitas?"]);
    s.press(KeyCode::Esc).shows(&["Pulsa la tecla nueva para:"]).write("p").press(KeyCode::Enter);
    s.shows(&["• p ", "sin tecla"]);
    // Y volver a la de siempre: la recupera también la otra.
    s.press(KeyCode::Delete).shows(&["Vuelve a tener la de siempre"]).press(KeyCode::Down).press(KeyCode::Delete);
    s.hides("sin tecla").hides("•");
    s.press(KeyCode::Esc);
    assert!(s.app.dialog.is_none() && !s.app.quit);
    // Un cambio se nota ya, y al volver a abrirla sigue.
    s.order("/teclas").press(KeyCode::Tab).press(KeyCode::Down).press(KeyCode::Enter).write("q");
    s.shows(&["q ya es para: Salir"]).press(KeyCode::Enter).press(KeyCode::Esc);
    s.app.config = Config::load(&s.folder.0.join("config.toml")).unwrap();
    s.press(KeyCode::Down).press(KeyCode::Enter).sound();
    let first = s.app.player.track().unwrap().title.clone();
    s.write("q");
    assert!(!s.app.quit && s.app.player.track().unwrap().title != first);
    ctrl(&mut s, 'c');
    assert!(s.app.quit);
}

#[test]
fn whatever_is_changed_there_is_a_way_back() {
    let mut s = Screen::on_disk(
        110,
        34,
        "[keys]\nselect = \"x\"\nback = []\nup = \"w\"\ndown = \"s\"\nplay_pause = \"enter\"\n",
    );
    s.press(KeyCode::Tab).order("/teclas");
    // Dentro de los cuadros, las de moverse siempre valen.
    s.press(KeyCode::Down).press(KeyCode::Up).press(KeyCode::Enter).shows(&["Pulsa la tecla nueva para:"]);
    s.press(KeyCode::Esc).write("s").press(KeyCode::Esc);
    assert!(s.app.dialog.is_none());
    // Fuera, las que no hacen otra cosa.
    s.press(KeyCode::Down);
    assert_eq!(s.app.view().selected, 1);
    s.write("s");
    assert_eq!(s.app.view().selected, 2);
    s.press(KeyCode::Enter);
    assert!(s.app.player.track().is_none(), "Enter es para pausar");
    s.write("x");
    assert!(s.app.player.track().is_some());
    // Todas de una vez.
    s.order("/teclas").press(KeyCode::Left).press(KeyCode::Down).shows(&["Dejar todas"]).press(KeyCode::Enter);
    s.shows(&["Todas las teclas vuelven a ser las de siempre"]).press(KeyCode::Enter).shows(&["Subir en la lista"]);
    s.hides("•");
    assert!(s.read("config.toml").lines().all(|line| line.starts_with(['#', '[']) || line.is_empty()));
}

#[test]
fn a_key_can_give_an_order() {
    let mut s = Screen::on_disk(110, 34, "");
    s.press(KeyCode::Tab).order("/teclas").press(KeyCode::Left).shows(&["Una tecla para dar una orden…"]);
    s.press(KeyCode::Enter).shows(&["Pulsa la tecla que va a dar la orden"]).press(KeyCode::F(5));
    s.shows(&["La orden que da F5"]).write("volumne 20").press(KeyCode::Enter);
    s.shows(&["No hay ninguna orden que se llame /volumne"]);
    (0..20).for_each(|_| _ = s.press(KeyCode::Backspace));
    s.write("volumen 20").press(KeyCode::Enter).shows(&["Tuyas", "/volumen 20", "F5"]);
    assert!(s.read("config.toml").contains("\nlist = [\"f5 = /volumen 20\"]\n"));
    s.press(KeyCode::Esc).press(KeyCode::F(5));
    assert_eq!(s.app.player.volume, 20);
    s.write("?").press(KeyCode::End).shows(&["F5             /volumen 20"]).press(KeyCode::Esc);
    // Una tecla de siempre se le puede dar a un atajo, y al revés.
    s.order("/teclas").press(KeyCode::Left).press(KeyCode::Down).press(KeyCode::Enter).write("v");
    s.shows(&["v ya es para: Mostrar / ocultar el visualizador"]).press(KeyCode::Enter);
    s.write("volumen 60").press(KeyCode::Enter).shows(&["/volumen 60"]).press(KeyCode::Esc).write("v");
    assert_eq!((s.app.player.volume, s.app.config.visualizer.enabled), (60, false));
    s.order("/teclas").press(KeyCode::Tab).press(KeyCode::Enter).press(KeyCode::F(5));
    s.shows(&["F5 ya es para: /volumen 20"]).press(KeyCode::Enter).shows(&["• F5"]);
    // Se cambia lo que hace, y se quita.
    s.press(KeyCode::Left).press(KeyCode::Left).hides("/volumen 20").press(KeyCode::Enter);
    s.shows(&["La orden que da v", "/volumen 60"]).press(KeyCode::Backspace).write("5").press(KeyCode::Enter);
    s.shows(&["/volumen 65"]).press(KeyCode::Esc).write("v");
    assert_eq!(s.app.player.volume, 65);
    s.order("/teclas").press(KeyCode::Left).press(KeyCode::Delete).hides("/volumen 65").press(KeyCode::Esc).write("v");
    assert!(s.read("config.toml").contains("\nlist = []\n"));
    assert_eq!((s.app.player.volume, s.app.config.visualizer.enabled), (65, false));
}

#[test]
fn the_mouse_changes_keys_too() {
    let mut s = Screen::on_disk(110, 34, "");
    s.press(KeyCode::Tab).order("/atajos").click_on("Canciones").shows(&["Añadir a la cola"]);
    s.click_on("Añadir a la cola").hides("Pulsa la").click_on("Añadir a la cola");
    s.shows(&["Pulsa la tecla nueva para:"]).click((1, 1)).hides("Pulsa la").shows(&["Añadir a la cola"]);
    s.click_on("Añadir a la cola").press(KeyCode::Insert);
    s.shows(&["• Ins"]).press(KeyCode::Esc);
    s.row(Look::Keys).press(KeyCode::Enter).shows(&["Subir en la lista"]);
}
