use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::{panel, put, row_style, scroll};
use crate::app::{App, Content, Focus, Section, TABS};
use crate::config::Theme;
use crate::keys::Action;
use crate::model::{Collection, Rows, Track, clock};

/// Ancho desde el que cabe la columna de álbum.
const WITH_ALBUM: u16 = 62;
const GAP: u16 = 2;

/// Posición y ancho de cada columna.
struct Columns {
    number: u16,
    title: (u16, u16),
    artist: (u16, u16),
    album: Option<(u16, u16)>,
    last: (u16, u16),
}

impl Columns {
    fn new(area: Rect) -> Self {
        let (number, last) = (4, 9);
        let text = area.width.saturating_sub(number + last + 3 * GAP);
        let (title, artist, album) = if area.width >= WITH_ALBUM {
            let title = text * 9 / 20;
            let artist = text * 5 / 20;
            (title, artist, Some(text.saturating_sub(title + artist + GAP)))
        } else {
            let title = text * 3 / 5;
            (title, text - title, None)
        };
        let title_x = area.x + number + GAP;
        let artist_x = title_x + title + GAP;
        Self {
            number,
            title: (title_x, title),
            artist: (artist_x, artist),
            album: album.map(|w| (artist_x + artist + GAP, w)),
            last: (area.right().saturating_sub(last), last),
        }
    }
}

pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let theme = &app.config.theme;
    let view = app.view();
    let active = app.focus == Focus::Content;
    let title = match &view.content {
        Content::Search { query, .. } if !query.is_empty() => format!("Resultados de \"{query}\""),
        Content::Queue => format!("{} ({})", view.title, app.player.queue.len()),
        _ => view.title.to_string(),
    };
    let mut inner = panel(area, buf, theme, &title, active);
    if let Some(notice) = &app.notice {
        put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {notice} "), Style::new().fg(theme.accent));
    }
    if let Content::Search { query, tab, results } = &view.content
        && !query.is_empty()
    {
        tabs(inner, buf, theme, *tab, results);
        inner.y += 1;
        inner.height -= 1;
    }
    if app.is_empty() {
        app.page.set(1);
        put(buf, inner.x + 1, inner.y, inner.width.saturating_sub(1), &empty_text(app), Style::new().fg(theme.dim));
        return;
    }

    let cols = Columns::new(inner);
    let head = match view.rows() {
        Some(Rows::Collections(_)) => ["Nombre", "Detalle", "Tipo", "Canciones"],
        _ => ["Título", "Artista", "Álbum", "Duración"],
    };
    let style = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
    row(buf, inner.y, inner.x, &cols, "#", head, style);

    let list = Rect { y: inner.y + 1, height: inner.height - 1, ..inner };
    let height = list.height as usize;
    app.page.set(height);
    let first = scroll(&view.offset, view.selected, height, app.len());
    for (y, i) in (list.y..list.bottom()).zip(first..app.len()) {
        let selected = i == view.selected;
        let mut line = |playing: bool, cells: [&str; 4]| {
            let style = row_style(theme, selected, active, playing);
            if selected && active {
                buf.set_style(Rect { y, height: 1, ..list }, style);
            }
            let number = if playing { "▶".to_owned() } else { (i + 1).to_string() };
            row(buf, y, inner.x, &cols, &number, cells, style);
        };
        match view.rows() {
            Some(Rows::Collections(list)) => {
                let Collection { title, detail, kind, tracks, .. } = &*list[i];
                line(false, [title, detail, kind.label(), &tracks.to_string()]);
            }
            Some(Rows::Tracks(list)) => {
                let t = &list[i];
                track(app, t, app.player.track().is_some_and(|p| p.id == t.id), &mut line);
            }
            None => {
                let Some(t) = app.player.queue.get(i) else { break };
                let current = app.player.track().is_some() && i == app.player.queue.position();
                track(app, t, current, &mut line);
            }
        }
    }
}

fn track(app: &App, t: &Track, playing: bool, line: &mut impl FnMut(bool, [&str; 4])) {
    let time = clock(t.duration);
    if app.is_liked(t) {
        line(playing, [&format!("♥ {}", t.title), &t.artist, &t.album, &time]);
    } else {
        line(playing, [&t.title, &t.artist, &t.album, &time]);
    }
}

fn row(buf: &mut Buffer, y: u16, x: u16, cols: &Columns, number: &str, cells: [&str; 4], style: Style) {
    let mut right = |x: u16, width: u16, text: &str| {
        let pad = width.saturating_sub(text.chars().count() as u16);
        put(buf, x + pad, y, width - pad, text, style);
    };
    right(x, cols.number, number);
    right(cols.last.0, cols.last.1, cells[3]);
    put(buf, cols.title.0, y, cols.title.1, cells[0], style);
    put(buf, cols.artist.0, y, cols.artist.1, cells[1], style);
    if let Some((x, width)) = cols.album {
        put(buf, x, y, width, cells[2], style);
    }
}

fn tabs(area: Rect, buf: &mut Buffer, theme: &Theme, current: usize, results: &[Rows; 4]) {
    let mut x = area.x + 1;
    for (i, (name, rows)) in TABS.iter().zip(results).enumerate() {
        let style = if i == current {
            Style::new().fg(theme.accent).add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::new().fg(theme.dim)
        };
        let left = area.right().saturating_sub(x) as usize;
        x = buf.set_stringn(x, area.y, format!("{name} ({})", rows.len()), left, style).0 + 2;
    }
}

fn empty_text(app: &App) -> String {
    let keys = &app.config.keys;
    match &app.view().content {
        Content::Queue => format!("La cola está vacía. Añade canciones con {}.", keys.label(Action::QueueAdd)),
        Content::Search { query, .. } if query.is_empty() => "Escribe lo que buscas y pulsa Enter.".into(),
        Content::Search { .. } => "Sin resultados en esta categoría.".into(),
        Content::List(_) if Section::ALL.get(app.side).is_some_and(|(s, _)| *s == Section::Recent) => {
            "Todavía no has reproducido nada.".into()
        }
        Content::List(_) => "No hay nada aquí.".into(),
    }
}
