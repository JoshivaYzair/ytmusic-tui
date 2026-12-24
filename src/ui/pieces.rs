//! Las secciones que cuentan lo que suena: la cola, la portada y el nombre; y las teclas y los textos.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

use super::{Hit, cover_in, player, put, split_y};
use crate::app::App;
use crate::design::{Align, Skin};
use crate::keys::Action;
use crate::layout::Shape;
use crate::theme::Theme;

/// Las teclas que se recuerdan, por orden de importancia: donde no caben todas, sobran las últimas.
const KEYS: [(Action, &str); 11] = [
    (Action::PlayPause, "pausa"),
    (Action::Search, "buscar"),
    (Action::Next, "siguiente"),
    (Action::Previous, "anterior"),
    (Action::Command, "órdenes"),
    (Action::Help, "ayuda"),
    (Action::Customize, "personalizar"),
    (Action::QueueShow, "cola"),
    (Action::Lyrics, "letra"),
    (Action::Like, "me gusta"),
    (Action::Quit, "salir"),
];

/// Escribe en una fila, hacia donde diga `align`. Devuelve dónde.
fn aligned(area: Rect, buf: &mut Buffer, align: Align, text: &str, style: Style) -> Rect {
    let used = (text.width() as u16).min(area.width);
    let place = Rect { x: area.x + align.before(area.width - used), width: used, height: 1, ..area };
    put(buf, place.x, place.y, used, text, style);
    place
}

/// Lo que suena y lo que viene después. Un clic salta a esa canción.
pub fn queue(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    let inner = skin.panel(area, buf, app, "Cola", false);
    let queue = &app.player.queue;
    if inner.is_empty() {
        return;
    }
    if queue.is_empty() {
        put(buf, inner.x + 1, inner.y, inner.width.saturating_sub(2), "La cola está vacía", theme.dim());
        return;
    }
    if skin.shape() == Some(Shape::Line) {
        return coming(inner, buf, app, theme);
    }
    let tall = if skin.shape() == Some(Shape::Two) { 2 } else { 1 };
    let width = inner.width.saturating_sub(2);
    let room = width.saturating_sub(2);
    // La que suena arriba; cerca del final, las últimas llenan el sitio.
    let fit = usize::from(inner.height / tall).max(1);
    let first = queue.position().min(queue.len().saturating_sub(fit));
    for (n, at) in (first..queue.len()).take(fit).enumerate() {
        let Some(track) = queue.get(at) else { break };
        let place = Rect { y: inner.y + n as u16 * tall, height: tall, ..inner }.intersection(inner);
        let (mark, title, artist) = if at == queue.position() {
            (&*app.config.symbols.playing, theme.playing, theme.playing)
        } else {
            (" ", theme.text(), theme.dim())
        };
        put(buf, inner.x + 1, place.y, 2.min(width), mark, title);
        put(buf, inner.x + 3, place.y, room, &track.title, title);
        let used = track.title.width() as u16;
        if tall == 2 && place.height == 2 {
            put(buf, inner.x + 3, place.y + 1, room, &track.artist, theme.dim());
        } else if used + 6 < room {
            // Un trozo de artista de menos de unas letras no dice nada.
            put(buf, inner.x + 3 + used, place.y, room - used, &format!("  {}", track.artist), artist);
        }
        app.touch(place, Hit::Queue(at));
    }
}

/// Lo que viene después, en una fila.
fn coming(area: Rect, buf: &mut Buffer, app: &App, theme: &Theme) {
    let queue = &app.player.queue;
    let y = area.y + area.height.saturating_sub(1) / 2;
    let mut x = area.x + 1;
    let end = area.right().saturating_sub(1);
    for at in queue.position()..queue.len() {
        let Some(track) = queue.get(at) else { break };
        let now = at == queue.position();
        let text =
            if now { format!("{} {}", app.config.symbols.playing, track.title) } else { track.title.to_string() };
        let mark = if now { "" } else { "  ›  " };
        let room = end.saturating_sub(x);
        // Un trozo de menos de unas letras no dice nada.
        if room < 5 + (text.width() as u16).min(6) {
            break;
        }
        put(buf, x, y, room, mark, theme.dim());
        x += mark.width() as u16;
        let width = (text.width() as u16).min(end.saturating_sub(x));
        put(buf, x, y, width, &text, if now { theme.playing } else { theme.text() });
        app.touch(Rect { x, y, width, height: 1 }, Hit::Queue(at));
        x += width;
    }
}

/// Las filas de la sección de la portada, sin el marco, en `width` celdas.
pub fn cover_height(skin: &Skin, width: u16, app: &App) -> u16 {
    /// Con el título al lado, y sin nada que suene.
    const BESIDE: u16 = 5;
    let Some(track) = app.player.track() else { return BESIDE };
    let whole = if track.album.is_empty() { (width * 9 + 16) / 32 } else { width / 2 };
    match skin.shape() {
        Some(Shape::Beside) => BESIDE,
        Some(Shape::Below) => whole + 2,
        _ => whole,
    }
}

/// La portada de lo que suena: sola, o con el título y el artista.
pub fn cover(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    let inner = skin.panel(area, buf, app, "", false);
    let theme = skin.theme(&app.config.theme);
    if inner.is_empty() {
        return;
    }
    let Some(track) = app.player.track() else {
        let middle = Rect { y: inner.y + inner.height.saturating_sub(1) / 2, height: 1, ..inner };
        aligned(middle, buf, Align::Center, "Nada en reproducción", theme.dim());
        return;
    };
    app.touch(inner, Hit::Do(Action::FullCover));
    let mut texts = None;
    let mut room = inner;
    match skin.shape() {
        Some(Shape::Below) if inner.height > 4 => {
            let (above, below) = split_y(inner, inner.height - 2);
            room = above;
            texts = Some((below, skin.align.unwrap_or(Align::Center)));
        }
        Some(Shape::Beside) if inner.width > 16 => {
            // Al menos la mitad es para el texto.
            let (width, height) = app.cover_size(track, (inner.width / 2, inner.height));
            room = Rect { width, height, y: inner.y + (inner.height - height) / 2, ..inner };
            let left = inner.x + width + 2;
            let y = inner.y + inner.height.saturating_sub(2) / 2;
            texts = Some((
                Rect { x: left, y, width: inner.right().saturating_sub(left), height: inner.bottom() - y },
                skin.align.unwrap_or_default(),
            ));
        }
        _ => {}
    }
    // Si ya se ve en grande, está encima de esta.
    if !matches!(app.dialog, Some(crate::app::Dialog::Cover)) {
        cover_in(room, buf, app, skin.ground(app));
    }
    if let Some((area, align)) = texts {
        let title = player::sliding(app, &track.title, area.width);
        for (y, text, style) in [(area.y, &*title, theme.title(true)), (area.y + 1, &track.artist, theme.dim())] {
            if y < area.bottom() {
                aligned(Rect { y, ..area }, buf, align, text, style);
            }
        }
    }
}

/// El título y el artista de lo que suena.
pub fn now(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    let inner = skin.panel(area, buf, app, "", false);
    let room = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    let align = skin.align.unwrap_or(Align::Center);
    let one_line = skin.shape() == Some(Shape::Line);
    let lines = match app.player.track() {
        None => vec![("Nada en reproducción".to_owned(), theme.dim())],
        Some(track) => {
            let by = app.player.error.clone().unwrap_or_else(|| track.artist.to_string());
            let title = format!("{}{}", player::heart(app), track.title);
            if one_line {
                vec![(format!("{title} · {by}"), theme.title(true))]
            } else {
                vec![(title, theme.title(true)), (by, theme.dim())]
            }
        }
    };
    let top = room.y + room.height.saturating_sub(lines.len() as u16) / 2;
    for (y, (text, style)) in (top..room.bottom()).zip(&lines) {
        aligned(Rect { y, ..room }, buf, align, &player::sliding(app, text, room.width), *style);
    }
}

/// Las teclas que se pueden recordar, con su acción, su nombre y para qué son.
fn known_keys(app: &App) -> impl Iterator<Item = (Action, String, &'static str)> {
    KEYS.iter().filter_map(|(action, text)| {
        // Con la primera basta.
        let label = app.config.keys.label(*action).split("  ").next()?.to_owned();
        (!label.is_empty()).then_some((*action, label, *text))
    })
}

/// Las filas que ocupan.
pub fn keys_height(skin: &Skin, app: &App) -> u16 {
    if skin.shape() == Some(Shape::List) { known_keys(app).count().max(1) as u16 } else { 1 }
}

/// Las teclas más usadas, que también se pueden pulsar con el ratón.
pub fn keys(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    const GAP: u16 = 3;
    let theme = skin.theme(&app.config.theme);
    let inner = skin.panel(area, buf, app, "", false);
    let room = inner.width.saturating_sub(2);
    let is_list = skin.shape() == Some(Shape::List);
    let align = skin.align.unwrap_or(if is_list { Align::Left } else { Align::Center });
    let mut all = known_keys(app).peekable();
    // En una lista, lo que hace cada una empieza en la misma columna.
    let widest = known_keys(app).map(|(_, label, _)| label.width() as u16).max().filter(|_| is_list).unwrap_or(0);
    for y in inner.y..inner.bottom() {
        let mut row = Vec::new();
        let mut used = 0;
        while let Some(one) = all.next_if(|(_, label, text)| {
            let width = (label.width() as u16).max(widest) + 1 + text.width() as u16;
            used + width + if used > 0 { GAP } else { 0 } <= room && (row.is_empty() || !is_list)
        }) {
            used += (one.1.width() as u16).max(widest) + 1 + one.2.width() as u16 + if used > 0 { GAP } else { 0 };
            row.push(one);
        }
        let mut x = inner.x + 1 + align.before(room - used);
        for (action, label, text) in row {
            let (wide, word) = (label.width() as u16, text.width() as u16);
            put(buf, x, y, wide, &label, theme.accent());
            put(buf, x + wide.max(widest) + 1, y, word, text, theme.dim());
            let width = wide.max(widest) + 1 + word;
            app.touch(Rect { x, y, width, height: 1 }, Hit::Do(action));
            x += width + GAP;
        }
    }
}

/// Un texto de la persona, o un dibujo.
pub fn words(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    let inner = skin.panel(area, buf, app, "", false);
    let width = inner.width.saturating_sub(2);
    // Todas las líneas empiezan en la misma columna: puede ser un dibujo.
    let left = inner.x + 1 + skin.align.unwrap_or_default().before(width.saturating_sub(skin.widest()));
    let top = inner.y + inner.height.saturating_sub(skin.text.len() as u16) / 2;
    for (y, text) in (top..inner.bottom()).zip(&skin.text) {
        put(buf, left, y, width, text, theme.text());
    }
}
