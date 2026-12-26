//! El cuadro en el que se pegan los enlaces de YouTube.

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

use super::content::wrap;
use super::dialog::{list, popup};
use super::{field, put};
use crate::app::{App, Links};
use crate::model::{Item, clock};

const SIZE: (u16, u16) = (76, 14);
const EMPTY: &str = "Pega aquí un enlace de YouTube, o muchos";
const HELP: &str = "Valen los enlaces de canciones, vídeos, álbumes y playlists, de YouTube y de YouTube Music. Enter añade \
                    lo que has pegado; cuando estén todos, Enter otra vez.";

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, links: &Links) -> Position {
    let theme = &app.config.theme;
    let name = links.into.and_then(|id| app.library.playlist(id)).map(|p| &p.name);
    let title = name.map_or("Nueva playlist con enlaces".into(), |name| format!("Añadir enlaces a «{name}»"));
    let enter = match (links.input.text.trim().is_empty(), links.error(), links.rows.is_empty()) {
        (false, ..) => "añadir",
        (_, Some(_), _) => "reintentar",
        (.., true) => "seguir",
        _ if name.is_some() => "guardarlas",
        _ => "crearla",
    };
    let whole = if links.within.is_empty() { "" } else { "Tab: playlist entera · " };
    let delete = if links.rows.is_empty() || !links.input.text.is_empty() { "" } else { "Supr: quitar · " };
    let hint = format!("Enter: {enter} · {whole}{delete}Esc: cancelar");
    let inner = popup(area, buf, app, SIZE, &title, &hint);
    let line = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), height: 1, ..inner };
    if links.input.text.is_empty() {
        put(buf, line.x, line.y, line.width, EMPTY, theme.dim());
    }
    let cursor = field(line, buf, theme, &links.input);
    if inner.height < 3 {
        return cursor;
    }
    let songs = match links.songs() {
        1 => "1 canción".into(),
        n => format!("{n} canciones"),
    };
    let lost = links.rows.len() - links.songs();
    let mut state = match (links.error(), links.is_loading()) {
        (Some(e), _) => e.to_string(),
        (_, true) => format!("{songs} · buscando…"),
        _ if links.rows.is_empty() => String::new(),
        _ => songs,
    };
    if lost > 0 {
        state += &format!(" · {lost} no se {} añadir", if lost == 1 { "puede" } else { "pueden" });
    }
    put(buf, line.x, line.y + 1, line.width, &state, if links.error().is_some() { theme.notice } else { theme.dim() });
    let below = Rect { y: inner.y + 2, height: inner.height - 2, ..inner };
    app.page.set(below.height as usize);
    if links.rows.is_empty() && !links.is_loading() && links.error().is_none() {
        for (y, text) in (below.y..below.bottom()).zip(wrap(HELP, line.width as usize)) {
            put(buf, line.x, y, line.width, text, theme.dim());
        }
    }
    list(below, buf, app, (links.selected, &links.offset, links.rows.len()), |i| match &links.rows[i] {
        Item::Track(t) if t.artist.is_empty() => ((&*t.title).into(), t.duration.map(clock).unwrap_or_default().into()),
        Item::Track(t) => {
            (format!("{} · {}", t.title, t.artist).into(), t.duration.map(clock).unwrap_or_default().into())
        }
        Item::Heading(why) => (format!("✗ {why}").into(), "".into()),
        _ => Default::default(),
    });
    cursor
}
