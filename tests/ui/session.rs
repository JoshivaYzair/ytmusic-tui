//! Seguir donde se dejó, y las teclas multimedia.

use super::*;
use ytmusic_tui::media::Press;

/// Suena Faro, la segunda de cuatro.
fn playing() -> Screen {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::Down).press(KeyCode::Enter).sound();
    s
}

fn asked(s: &mut Screen) -> Option<(String, Duration)> {
    std::mem::take(&mut s.app.player.outbox).into_iter().find_map(|command| match command {
        Command::Play { video, at, .. } => Some((video.into(), at)),
        _ => None,
    })
}

#[test]
fn everything_goes_on_where_it_was_closed() {
    let mut s = playing();
    s.write("--r").wait(65).shows(&["Faro", "1:05"]);
    s.app.keep_now(s.now);
    s.restart().shows(&[
        "Faro",
        "1:05",
        "3:07",
        "En pausa",
        "60%",
        "Repeat: todo",
        "Sigues donde lo dejaste, en «Faro»",
    ]);
    // No suena ni se pide nada hasta que se quiere.
    assert!(s.app.player.outbox.is_empty() && s.app.player.next_update(s.now).is_none());
    s.write(" ");
    assert_eq!(asked(&mut s), Some(("Faro".into(), Duration::from_secs(65))));
    // La cola también está.
    s.write("nc").shows(&["Cola (4)", "Luz", "夜の電車", "Corriente"]);
    assert_eq!(s.app.player.track().unwrap().title.as_ref(), "夜の電車");
    // Y Faro no se ha apuntado dos veces en el historial.
    assert_eq!(s.read("history.jsonl").matches("Faro").count() / 2, 1);
}

#[test]
fn a_program_that_is_killed_goes_on_with_its_song() {
    let mut s = playing();
    s.wait(40).restart().shows(&["Faro", "0:00", "En pausa"]);
    // En pausa sí se sabía el segundo.
    s.write(" ").sound().wait(30).write(" ").wait(10).restart().shows(&["Faro", "0:30", "En pausa"]);
    // Lo que se añade a la cola también se guarda, y en aleatorio, el orden.
    s.write("s");
    let order = |s: &Screen| -> Vec<_> { (0..4).map(|i| s.app.player.queue.get(i).unwrap().id.clone()).collect() };
    let before = order(&s);
    s.app.keep_now(s.now);
    s.restart().shows(&["Shuffle: sí"]);
    assert_eq!(order(&s), before);
}

#[test]
fn a_queue_that_ended_does_not_play_again_by_itself() {
    let mut s = Screen::with_songs(120, 34);
    s.press(KeyCode::End).press(KeyCode::Enter).sound().tell(Event::Ended).shows(&["Detenido"]);
    s.app.keep_now(s.now);
    s.restart().shows(&["Detenido", "Nada en reproducción"]).hides("Sigues");
    s.write("c").shows(&["Cola (4)"]);
}

#[test]
fn nothing_is_kept_without_wanting_to() {
    let mut s = playing();
    assert!(s.folder.0.join("session.json").exists());
    s.app = App::new(Config::parse("[player]\nresume = false").unwrap(), Library::open(Some(s.folder.0.clone())));
    s.shows(&["Nada en reproducción", "70%"]).reply(Ok(songs()));
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    s.app.keep_now(s.now);
    assert!(!s.folder.0.join("session.json").exists() && !s.folder.0.join("queue.jsonl").exists());

    // Al apagarlo en el menú se borra ya, y al encenderlo se vuelve a guardar todo.
    let mut s = Screen::on_disk(120, 40, "");
    s.press(KeyCode::Tab).press(KeyCode::Enter).sound();
    assert!(s.read("queue.jsonl").contains("Luz"));
    s.row(Look::Resume).press(KeyCode::Right);
    s.app.keep_now(s.now);
    assert!(!s.folder.0.join("session.json").exists() && !s.folder.0.join("queue.jsonl").exists());
    s.press(KeyCode::Right).press(KeyCode::Esc).write(" ");
    assert!(s.read("queue.jsonl").contains("Luz") && s.read("session.json").contains("played"));
}

#[test]
fn media_keys_do_what_they_say() {
    let mut s = Screen::with_songs(120, 34);
    assert_eq!(s.app.on_air(), None);
    // Sin nada que suene, ninguna hace nada raro.
    s.app.media(Press::Play, s.now);
    s.shows(&["No hay nada que reproducir"]);
    s.press(KeyCode::Enter);
    let on_air = |s: &Screen| s.app.on_air().map(|on_air| (on_air.track.title.to_string(), on_air.playing));
    assert_eq!(on_air(&s), Some(("Luz".into(), true)));
    s.sound();
    // Reproducir lo que ya suena no lo pausa.
    assert!(!s.app.media(Press::Play, s.now) && s.app.player.is_playing());
    assert!(s.app.media(Press::Pause, s.now) && s.app.player.is_paused());
    assert!(!s.app.media(Press::Pause, s.now));
    assert_eq!(on_air(&s), Some(("Luz".into(), false)));
    s.app.media(Press::Play, s.now);
    s.app.media(Press::Next, s.now);
    assert_eq!(on_air(&s), Some(("Faro".into(), true)));
    // También con un cuadro abierto, que sigue abierto.
    s.write("?");
    s.app.media(Press::Previous, s.now);
    assert!(s.app.dialog.is_some());
    assert_eq!(on_air(&s), Some(("Luz".into(), true)));
    s.app.dialog = None;
    s.app.media(Press::Failed("no está".into()), s.now);
    s.shows(&["Windows no deja usar las teclas multimedia: no está"]);
    s.app.config = Config::parse("[player]\nmedia_keys = false").unwrap();
    assert_eq!(on_air(&s), None);
}
