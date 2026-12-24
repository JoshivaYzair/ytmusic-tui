//! La lista en tarjetas: cada canción con su miniatura encima, como los vídeos de YouTube.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::content::track;
use super::{Hit, animated, cover_at, fill, put, row_style, scroll_by};
use crate::app::App;
use crate::design::Skin;
use crate::model::{CollectionKind, Item};

/// Lo que se quiere que mida una tarjeta, según las filas que ocupen las portadas en las listas (de 2 a 6), y lo
/// que se separan.
const WIDTHS: [u16; 5] = [20, 26, 34, 44, 56];
const GAP: u16 = 2;
/// Sin portadas.
const PLAIN: u16 = 30;
/// Las filas del título y el artista.
const TEXTS: u16 = 2;

/// Las tarjetas que caben a lo ancho, lo que mide cada una y las filas de su miniatura.
fn sizes(width: u16, covers: u16) -> (u16, u16, u16) {
    let wanted = if covers == 0 { PLAIN } else { WIDTHS[usize::from(covers.clamp(2, 6) - 2)] };
    let across = ((width + GAP) / (wanted + GAP)).max(1);
    let one = (width.saturating_sub(GAP * (across - 1)) / across).max(1);
    // Una miniatura es de 16:9, y una celda es el doble de alta que de ancha.
    (across, one, if covers == 0 { 0 } else { ((one * 9 + 16) / 32).max(1) })
}

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin, active: bool) {
    let theme = skin.theme(&app.config.theme);
    // Un poco de aire a los lados.
    let area = Rect { x: area.x + 1, width: area.width.saturating_sub(2), ..area };
    let view = app.view();
    let items = view.items();
    let (across, width, picture) = sizes(area.width, app.config.ui.list_covers);
    app.across.set(across.into());
    app.pictures.song_size.set((width, picture));
    let rows = app.grid();
    let is_line = |row: usize| {
        let first = items.and_then(|items| items.get(rows[row].start));
        matches!(first, Some(Item::Heading(_) | Item::Menu(_)))
    };
    let is_song = |i: usize| items.is_none_or(|items| matches!(items[i], Item::Track(_)));
    // Las que no son canciones no tienen miniatura.
    let pictured = |row: usize| rows[row].clone().any(is_song);
    let tall = |row: usize| match (is_line(row), pictured(row)) {
        (true, _) => 1,
        (_, true) => picture + TEXTS + 1,
        (_, false) => TEXTS + 1,
    };
    let selected = rows.iter().position(|row| row.contains(&view.selected)).unwrap_or(0);
    let height = usize::from(area.height);
    // La última fila puede ir sin su hueco.
    let mut first = scroll_by(&view.offset, selected, height + 1, rows.len(), |row| tall(row).into());
    if first > 0 && first == selected && is_line(first - 1) && height > tall(first).into() {
        first -= 1;
        view.offset.set(first);
    }
    let mut next = area.y;
    let mut whole = 0;
    for (row, range) in rows.iter().enumerate().skip(first) {
        let line = Rect { y: next, height: tall(row), ..area }.intersection(area);
        if line.is_empty() {
            break;
        }
        next += tall(row);
        whole += if next <= area.bottom() + 1 { range.len() } else { 0 };
        for (x, i) in (0..).map(|n| area.x + n * (width + GAP)).zip(range.clone()) {
            let selected = i == view.selected;
            let style = |playing| row_style(theme, selected, active, playing);
            match items.map(|items| &items[i]) {
                Some(Item::Heading(title)) => put(buf, area.x, line.y, area.width, title, theme.title(true)),
                Some(Item::Menu(menu)) => {
                    if selected && active {
                        fill(line, buf, style(false));
                    }
                    put(buf, area.x, line.y, area.width, menu.label(), style(false));
                    app.touch(line, Hit::Row(i));
                }
                item => {
                    let card = Rect { x, width, ..line };
                    app.touch(card, Hit::Row(i));
                    let shown = if pictured(row) { picture } else { 0 };
                    let image = Rect { height: shown.min(card.height), ..card };
                    let texts = |playing: bool, [title, by, end]: [&str; 3], buf: &mut Buffer| {
                        let style = style(playing);
                        let place = Rect { y: card.y + shown, height: TEXTS, ..card }.intersection(card);
                        let place = if card.height <= shown { Rect::ZERO } else { place };
                        if selected && active {
                            fill(place, buf, style);
                        }
                        if place.height > 0 {
                            put(buf, x, place.y, width, title, style);
                        }
                        if place.height > 1 {
                            let used = end.width() as u16;
                            let style = if selected && active { style } else { theme.dim() };
                            put(buf, x, place.y + 1, width.saturating_sub(used + 1), by, style);
                            put(buf, x + width.saturating_sub(used), place.y + 1, used.min(width), end, style);
                        }
                    };
                    let song = match item {
                        Some(Item::Collection(c)) => {
                            let symbol = match c.kind {
                                CollectionKind::Artist => "☻",
                                _ => &*app.config.symbols.list,
                            };
                            // Entre canciones, en el sitio de la miniatura va lo que es.
                            if image.height > 0 {
                                let y = image.y + image.height / 2;
                                let label = c.kind.label();
                                let before = width.saturating_sub(label.width() as u16) / 2;
                                put(buf, x + before, y, width - before, label, theme.dim());
                            }
                            texts(false, [&format!("{symbol} {}", c.title), &c.detail, c.kind.label()], buf);
                            continue;
                        }
                        Some(Item::Track(song)) => song,
                        _ => match app.player.queue.get(i) {
                            Some(song) => song,
                            None => break,
                        },
                    };
                    let now = app.player.track();
                    let playing = match items {
                        Some(_) => now.is_some_and(|now| now.id == song.id),
                        None => now.is_some() && i == app.player.queue.position(),
                    };
                    if shown > 0
                        && let Some(picture) = app.song_cover(&song.id)
                    {
                        cover_at(image, buf, app, picture, skin.ground(app));
                    }
                    track(app, song, |[title, artist, _, time]| {
                        if !playing {
                            return texts(false, [title, artist, time], buf);
                        }
                        let still = &app.config.symbols.playing;
                        let sounds = app.player.is_playing();
                        let mark = if sounds { animated(app, &app.config.animations.playing, still) } else { still };
                        texts(true, [&format!("{mark} {title}"), artist, time], buf);
                    });
                }
            }
        }
    }
    app.page.set(whole.max(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fill_the_width() {
        assert_eq!(sizes(82, 3), (3, 26, 7));
        assert_eq!(sizes(100, 3), (3, 32, 9));
        assert_eq!(sizes(100, 0), (3, 32, 0));
        assert_eq!(sizes(10, 6), (1, 10, 3));
        assert_eq!(sizes(0, 2), (1, 1, 1));
    }
}
