//! Playlists hechas con enlaces de YouTube.

use super::*;
use ytmusic_tui::link::Link;

const LUZ: &str = "https://youtu.be/aaaaaaaaaaa";
const FARO: &str = "https://www.youtube.com/watch?v=bbbbbbbbbbb&list=PLviaje&index=2";

/// Los enlaces de la única petición pendiente, que se responde.
#[track_caller]
fn asked(s: &mut Screen, items: Vec<Item>, more: Option<&str>) -> (Vec<Link>, usize) {
    match s.reply(Ok(Page { items, more: more.map(Into::into) })) {
        Request::Links { links, at, .. } => (links.to_vec(), at),
        other => panic!("{other:?}"),
    }
}

fn songs_of(s: &Screen, id: u32) -> Vec<String> {
    s.app.library.songs(id).unwrap().iter().map(|t| t.title.to_string()).collect()
}

/// En Playlists, con el cuadro de los enlaces abierto.
fn open() -> Screen {
    let mut s = Screen::with_songs(120, 34);
    s.go(PLAYLISTS).shows(&["+ Nueva playlist", "+ Playlist con enlaces"]);
    s.press(KeyCode::Down).press(KeyCode::Enter);
    s.shows(&["Nueva playlist con enlaces", "Pega aquí un enlace", "Valen los enlaces de canciones"]);
    s
}

#[test]
fn a_playlist_from_pasted_links() {
    let mut s = open();
    // Varias líneas, con una en blanco: cada salto llega como un Enter.
    s.write(LUZ).press(KeyCode::Enter).press(KeyCode::Enter).write(FARO).press(KeyCode::Enter);
    s.shows(&["0 canciones · buscando…", "Tab: playlist entera"]);
    assert_eq!(asked(&mut s, vec![song("Luz", 214)], None), (vec![Link::Song("aaaaaaaaaaa".into())], 0));
    // Lo que se pegó mientras tanto va junto.
    let lost = Item::Heading("youtu.be/x: Vídeo privado".into());
    asked(&mut s, vec![song("Faro", 187), lost, song("Luz", 214)], None);
    s.shows(&["2 canciones · 1 no se puede añadir", "Luz · Marea Alta", "3:07", "✗ youtu.be/x: Vídeo privado"]);
    s.wait(1).shows(&["Enter: crearla"]).press(KeyCode::Enter);
    s.shows(&["Nueva playlist", "Desde YouTube", "Esc: volver a los enlaces"]);
    // Al volver no se ha perdido nada.
    s.press(KeyCode::Esc).shows(&["2 canciones"]).press(KeyCode::Enter);
    (0..13).for_each(|_| _ = s.press(KeyCode::Backspace));
    s.press(KeyCode::Enter).shows(&["Escribe un nombre"]);
    s.write("Viaje q").press(KeyCode::Enter);
    s.shows(&["Playlist creada: Viaje q, con 2 canciones", "Tu playlist: Viaje q", "Faro"]);
    assert_eq!(songs_of(&s, 1), ["Luz", "Faro"]);
    // Y suena.
    s.press(KeyCode::Enter);
    assert_eq!(s.app.player.queue.len(), 2);
}

#[test]
fn a_whole_playlist_brings_its_name() {
    let mut s = open();
    s.write(FARO).press(KeyCode::Enter);
    asked(&mut s, vec![song("Faro", 187)], None);
    s.press(KeyCode::Tab).wait(1);
    s.hides("Tab: playlist entera").press(KeyCode::Enter);
    let name = collection(CollectionKind::Playlist, "Viaje al sur");
    let (links, _) = asked(&mut s, vec![name, song("Luz", 214), song("Faro", 187)], Some("0 sigue"));
    assert_eq!(links, [Link::List("PLviaje".into())]);
    // Ya se había dicho que eran todas: pregunta el nombre cuando llega lo que faltaba.
    s.shows(&["buscando…"]);
    asked(&mut s, vec![song("Corriente", 201)], None);
    s.shows(&["Viaje al sur"]).press(KeyCode::Enter).shows(&["Playlist creada: Viaje al sur, con 3 canciones"]);
    assert_eq!(songs_of(&s, 1), ["Faro", "Luz", "Corriente"]);
    // Otra con el mismo nombre.
    s.write(":enlaces https://youtube.com/playlist?list=PLviaje").press(KeyCode::Enter);
    asked(&mut s, vec![collection(CollectionKind::Playlist, "Viaje al sur"), song("Luz", 214)], None);
    s.wait(1).press(KeyCode::Enter).shows(&["Viaje al sur 2"]);
}

#[test]
fn links_for_a_playlist_i_already_have() {
    let mut s = Screen::with_songs(120, 34);
    let id = s.app.library.create("Viaje").unwrap();
    s.go(9).shows(&["o pega enlaces con i"]).write("i").shows(&["Añadir enlaces a «Viaje»"]);
    s.write(LUZ).press(KeyCode::Enter);
    asked(&mut s, vec![song("Luz", 214)], None);
    s.wait(1).press(KeyCode::Enter).shows(&["Añadidas a Viaje: 1 canción", "Tu playlist: Viaje", "Luz"]);
    // Con una orden, por su nombre; lo que ya estaba no se repite.
    s.go(0);
    s.reply(Ok(home()));
    s.write(&format!(":enlaces viaje {LUZ} {FARO}")).press(KeyCode::Enter).shows(&["Añadir enlaces a «Viaje»"]);
    let (links, _) = asked(&mut s, vec![song("Luz", 214), song("Faro", 187)], None);
    assert_eq!(links.len(), 2);
    s.press(KeyCode::Enter).shows(&["Añadidas a Viaje: 1 canción; las demás ya estaban", "Tu playlist: Viaje"]);
    assert_eq!(songs_of(&s, id), ["Luz", "Faro"]);
    s.write("i").write(LUZ).press(KeyCode::Enter);
    asked(&mut s, vec![song("Luz", 214)], None);
    s.wait(1).press(KeyCode::Enter).shows(&["Ya estaban todas en Viaje"]);
}

#[test]
fn a_link_in_the_search_box_or_in_an_order() {
    for config in ["", "[search]\ncenter = false"] {
        let mut s = Screen::with(120, 34, config);
        s.reply(Ok(songs()));
        s.write("/").write(LUZ);
        assert!(s.app.next_update(s.now).is_none(), "no se busca un enlace");
        s.press(KeyCode::Enter).shows(&["Nueva playlist con enlaces"]);
        asked(&mut s, vec![song("Luz", 214)], None);
        s.press(KeyCode::Enter).shows(&["Desde YouTube"]);
    }
    for order in ["enlaces", "nueva", "crear", "crear playlist"] {
        let mut s = Screen::with_songs(120, 34);
        s.write(&format!(":{order} Verano {LUZ}")).press(KeyCode::Enter);
        asked(&mut s, vec![song("Luz", 214)], None);
        s.press(KeyCode::Enter).shows(&["Verano"]).press(KeyCode::Enter).shows(&["Playlist creada: Verano"]);
    }
}

#[test]
fn what_can_go_wrong_with_links() {
    let mut s = open();
    s.press(KeyCode::Enter).shows(&["Pega primero un enlace"]);
    s.write("luz de día").press(KeyCode::Enter).shows(&["Eso no es el enlace", "luz de día"]);
    assert!(s.app.outbox.is_empty());
    (0..10).for_each(|_| _ = s.press(KeyCode::Backspace));
    s.write(LUZ).press(KeyCode::Enter);
    s.reply(Err(Error::Timeout));
    s.wait(1).shows(&["tarda demasiado", "Enter: reintentar"]).press(KeyCode::Enter);
    asked(&mut s, vec![Item::Heading("youtu.be/aaaaaaaaaaa: Vídeo privado".into())], None);
    s.press(KeyCode::Enter).shows(&["Ninguno de estos enlaces se puede añadir"]);
    // Se puede quitar lo que no se quiere.
    s.write(FARO).press(KeyCode::Enter);
    asked(&mut s, vec![song("Faro", 187), song("Luz", 214)], None);
    s.press(KeyCode::Up).press(KeyCode::Delete).shows(&["1 canción ·"]).hides("Faro ·");
    // Lo que llega con el cuadro cerrado no molesta.
    s.write(LUZ).press(KeyCode::Enter).press(KeyCode::Esc).hides("Nueva playlist con enlaces");
    asked(&mut s, vec![song("Luz", 214)], None);
    assert!(s.app.library.playlists().is_empty() && s.app.dialog.is_none());
}

#[test]
fn the_links_box_fits_in_any_window() {
    for (width, height) in [(1, 1), (20, 5), (40, 8), (60, 14), (200, 50)] {
        let mut s = Screen::with_songs(width, height);
        s.write("i").text();
        s.write(LUZ).press(KeyCode::Enter).text();
        asked(&mut s, (0..40).map(|n| song(&format!("Canción {n}"), 60)).collect(), None);
        s.text();
        s.press(KeyCode::PageUp).text();
        s.wait(1).press(KeyCode::Enter).text();
    }
}
