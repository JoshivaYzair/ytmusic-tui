//! Las piezas que solo salen en una pantalla dibujada por la persona: la cola, la portada, el nombre de lo que
//! suena, las teclas y sus textos.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::skin::Skin;
use super::{Hit, cover_in, player, put};
use crate::app::App;
use crate::design::Align;
use crate::design::map::Slot;
use crate::keys::Action;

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

/// Lo que suena y lo que viene después. Un clic salta a esa canción.
pub fn queue(area: Rect, buf: &mut Buffer, app: &App, slot: &Slot) {
    let theme = &app.config.theme;
    let inner = Skin::of(Some(slot)).panel(area, buf, app, "Cola", false);
    let width = inner.width.saturating_sub(2);
    let queue = &app.player.queue;
    if queue.is_empty() {
        put(buf, inner.x + 1, inner.y, width, "La cola está vacía", theme.dim());
        return;
    }
    // La que suena arriba; cerca del final, las últimas llenan el sitio.
    let first = queue.position().min(queue.len().saturating_sub(inner.height.into()));
    for (y, at) in (inner.y..inner.bottom()).zip(first..queue.len()) {
        let Some(track) = queue.get(at) else { break };
        let (mark, title, artist) = if at == queue.position() {
            (&*app.config.symbols.playing, theme.playing, theme.playing)
        } else {
            (" ", theme.text(), theme.dim())
        };
        put(buf, inner.x + 1, y, 2.min(width), mark, title);
        let room = width.saturating_sub(2);
        put(buf, inner.x + 3, y, room, &track.title, title);
        let used = track.title.width() as u16;
        // Un trozo de artista de menos de unas letras no dice nada.
        if used + 6 < room {
            put(buf, inner.x + 3 + used, y, room - used, &format!("  {}", track.artist), artist);
        }
        app.touch(Rect { y, height: 1, ..inner }, Hit::Queue(at));
    }
}

pub fn cover(area: Rect, buf: &mut Buffer, app: &App, slot: &Slot) {
    let inner = Skin::of(Some(slot)).panel(area, buf, app, "", false);
    if app.player.track().is_some() {
        cover_in(inner, buf, app);
        app.touch(inner, Hit::Do(Action::FullCover));
    }
}

/// El título y el artista de lo que suena.
pub fn now(area: Rect, buf: &mut Buffer, app: &App, slot: &Slot) {
    let theme = &app.config.theme;
    let inner = Skin::of(Some(slot)).panel(area, buf, app, "", false);
    let title = slot.color.map_or(theme.title(true), |ink| ink.style(theme));
    let lines = match app.player.track() {
        None => vec![("Nada en reproducción".to_owned(), theme.dim())],
        Some(track) => {
            let by = app.player.error.clone().unwrap_or_else(|| track.artist.to_string());
            vec![(format!("{}{}", player::heart(app), track.title), title), (by, theme.dim())]
        }
    };
    let width = inner.width.saturating_sub(2);
    let top = inner.y + inner.height.saturating_sub(lines.len() as u16) / 2;
    for (y, (text, style)) in (top..inner.bottom()).zip(&lines) {
        let text = player::sliding(app, text, width);
        let used = (text.width() as u16).min(width);
        put(buf, inner.x + 1 + slot.align.unwrap_or(Align::Center).before(width - used), y, used, &text, *style);
    }
}

/// Las teclas más usadas, que también se pueden pulsar con el ratón.
pub fn keys(area: Rect, buf: &mut Buffer, app: &App, slot: &Slot) {
    const GAP: u16 = 3;
    let theme = &app.config.theme;
    let inner = Skin::of(Some(slot)).panel(area, buf, app, "", false);
    let key = slot.color.map_or(theme.accent(), |ink| ink.style(theme));
    let room = inner.width.saturating_sub(2);
    let all = KEYS.iter().filter_map(|(action, text)| {
        // Con la primera basta.
        let label = app.config.keys.label(*action).split("  ").next()?.to_owned();
        (!label.is_empty()).then_some((*action, label, *text))
    });
    let mut all = all.peekable();
    for y in inner.y..inner.bottom() {
        let mut row = Vec::new();
        let mut used = 0;
        while let Some(one) = all.next_if(|(_, label, text)| {
            let width = (label.width() + 1 + text.width()) as u16;
            used + width + if used > 0 { GAP } else { 0 } <= room
        }) {
            used += (one.1.width() + 1 + one.2.width()) as u16 + if used > 0 { GAP } else { 0 };
            row.push(one);
        }
        let mut x = inner.x + 1 + slot.align.unwrap_or(Align::Center).before(room - used);
        for (action, label, text) in row {
            let (wide, word) = (label.width() as u16, text.width() as u16);
            put(buf, x, y, wide, &label, key);
            put(buf, x + wide + 1, y, word, text, theme.dim());
            app.touch(Rect { x, y, width: wide + 1 + word, height: 1 }, Hit::Do(action));
            x += wide + 1 + word + GAP;
        }
    }
}

/// Un texto de la persona, o un dibujo.
pub fn words(area: Rect, buf: &mut Buffer, app: &App, slot: &Slot) {
    let theme = &app.config.theme;
    let inner = Skin::of(Some(slot)).panel(area, buf, app, "", false);
    let style = slot.color.map_or(theme.text(), |ink| ink.style(theme));
    let width = inner.width.saturating_sub(2);
    // Todas las líneas empiezan en la misma columna: puede ser un dibujo.
    let left = inner.x + 1 + slot.align.unwrap_or_default().before(width.saturating_sub(slot.widest()));
    let top = inner.y + inner.height.saturating_sub(slot.text.len() as u16) / 2;
    for (y, text) in (top..inner.bottom()).zip(&slot.text) {
        put(buf, left, y, width, text, style);
    }
}
