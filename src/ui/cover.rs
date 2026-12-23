//! La portada de lo que suena, en grande.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::content::wrap;
use super::{cover_at, popup, put};
use crate::app::App;
use crate::keys::Action;

/// Lo que se reserva para los textos, y desde qué ancho caben al lado.
const TEXTS: u16 = 28;
const WITH_TEXTS: u16 = 60;

pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    let next = format!("{}/{}: otra canción", key(Action::Previous), key(Action::Next));
    let hint = format!("{next} · {}: cerrar", key(Action::FullCover));
    let size = (area.width.saturating_sub(2), area.height.saturating_sub(2));
    let inner = popup(area, buf, app, size, "Suena ahora", &hint);
    let Some(track) = app.player.track() else {
        put(buf, inner.x + 1, inner.y, inner.width - 2, "Nada en reproducción", theme.dim());
        return;
    };
    let beside = inner.width >= WITH_TEXTS;
    let room = (inner.width - if beside { TEXTS } else { 0 }, inner.height);
    app.pictures.cover_room.set(room);
    // Mientras llega, los textos ya están en su sitio.
    let (width, height) = app.cover_size(track, room);
    let x = inner.x + if beside { 0 } else { (inner.width - width) / 2 };
    let place = Rect { x, y: inner.y + (inner.height - height) / 2, width, height };
    match (app.cover(), &app.pictures.no_cover) {
        // La que había en la barra lateral mide otra cosa.
        (Some(picture), _) if (picture.width, picture.height()) == (width, height) => {
            cover_at(place, buf, app, picture)
        }
        (None, Some(_)) => put(buf, place.x + 1, place.y, width.saturating_sub(2), "Sin portada", theme.dim()),
        _ => {}
    }
    if !beside {
        return;
    }
    let texts = Rect { x: place.right() + 2, width: (inner.right() - place.right()).saturating_sub(3), ..inner };
    let mut y = texts.y + 1;
    let mut say = |text: &str, most: u16, style| {
        let end = texts.bottom().min(y + most);
        for (at, line) in (y..end).zip(wrap(text, texts.width.into())) {
            put(buf, texts.x, at, texts.width, line, style);
            y = at + 1;
        }
    };
    say(&track.title, 3, theme.title(true));
    say(&track.artist, 2, theme.text());
    say(&track.album, 2, theme.dim());
    let queue = &app.player.queue;
    let coming = queue.position() + 1..queue.len();
    if !coming.is_empty() && y + 1 < texts.bottom() {
        put(buf, texts.x, y + 1, texts.width, "Después", theme.accent());
    }
    for (y, track) in (y + 2..texts.bottom()).zip(coming.filter_map(|at| queue.get(at))) {
        put(buf, texts.x, y, texts.width, &format!("{} · {}", track.title, track.artist), theme.dim());
    }
}
