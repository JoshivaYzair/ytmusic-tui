use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::dialog::NEW;
use super::{panel, put, row_style, scroll};
use crate::app::{App, Content, Focus, List, Load, Section, TABS};
use crate::keys::Action;
use crate::model::{Item, Track, clock};
use crate::theme::Theme;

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
    if let Content::Search { query, tab, lists } = &view.content
        && !query.is_empty()
    {
        tabs(inner, buf, theme, *tab, lists);
        inner.y += 1;
        inner.height -= 1;
    }
    // Con filas ya en pantalla, el estado de la carga va en el borde.
    let status = view.list().and_then(|l| status(app, l));
    if app.is_empty() {
        app.page.set(1);
        let text = status.unwrap_or_else(|| empty_text(app));
        let width = inner.width.saturating_sub(2);
        for (y, line) in (inner.y..inner.bottom()).zip(wrap(&text, width as usize)) {
            put(buf, inner.x + 1, y, width, line, theme.dim());
        }
        return;
    }
    if app.notice.is_none()
        && let Some(status) = status
    {
        let style = theme.accent();
        put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {status} "), style);
    }

    let cols = Columns::new(inner);
    let items = view.items();
    let head = match items {
        Some(items) if !items.iter().any(|i| matches!(i, Item::Track(_))) => ["Nombre", "Detalle", "", "Tipo"],
        _ => ["Título", "Artista", "Álbum", "Duración"],
    };
    let style = theme.strong();
    row(buf, inner.y, inner.x, &cols, "#", head, style);

    let list = Rect { y: inner.y + 1, height: inner.height - 1, ..inner };
    let height = list.height as usize;
    app.page.set(height);
    let mut first = scroll(&view.offset, view.selected, height, app.len());
    // Al subir hasta la primera fila de un grupo se ve también su título.
    let titled = first > 0 && matches!(items.and_then(|i| i.get(first - 1)), Some(Item::Heading(_)));
    if titled && first == view.selected && height > 1 {
        first -= 1;
        view.offset.set(first);
    }
    for (y, i) in (list.y..list.bottom()).zip(first..app.len()) {
        let selected = i == view.selected;
        let mut line = |number: usize, playing: bool, cells: [&str; 4]| {
            let style = row_style(theme, selected, active, playing);
            if selected && active {
                buf.set_style(Rect { y, height: 1, ..list }, style);
            }
            let number = if playing {
                "▶".to_owned()
            } else if number > 0 {
                number.to_string()
            } else {
                String::new()
            };
            row(buf, y, inner.x, &cols, &number, cells, style);
        };
        let Some(items) = items else {
            let Some(t) = app.player.queue.get(i) else { break };
            let current = app.player.track().is_some() && i == app.player.queue.position();
            track(app, t, |cells| line(i + 1, current, cells));
            continue;
        };
        // Cada grupo empieza a contar en 1.
        let number = items[..=i].iter().rev().take_while(|i| !matches!(i, Item::Heading(_)));
        let number = number.filter(|i| !matches!(i, Item::NewPlaylist)).count();
        match &items[i] {
            Item::Heading(title) => put(buf, inner.x + 1, y, inner.width - 1, title, style),
            Item::Collection(c) => line(number, false, [&c.title, &c.detail, "", c.kind.label()]),
            Item::NewPlaylist => line(0, false, [NEW, "", "", ""]),
            Item::Track(t) => {
                let playing = app.player.track().is_some_and(|p| p.id == t.id);
                track(app, t, |cells| line(number, playing, cells));
            }
        }
    }
}

/// Qué pasa con la carga de una lista, si hay algo que decir.
fn status(app: &App, list: &List) -> Option<String> {
    match &list.load {
        Load::Loading(_) => Some("Cargando…".into()),
        Load::Failed(e) => Some(format!("{e}. Pulsa {} para reintentar.", app.config.keys.label(Action::Select))),
        Load::Waiting | Load::Ready => None,
    }
}

/// Parte un texto por espacios en líneas de `width` caracteres.
pub fn wrap(text: &str, width: usize) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.char_indices().nth(width).map_or(rest.len(), |(i, _)| i);
        let cut = if end == rest.len() { end } else { rest[..end].rfind(' ').unwrap_or(end).max(1) };
        let line = &rest[..cut];
        rest = rest[cut..].trim_start();
        Some(line)
    })
}

fn track(app: &App, t: &Track, line: impl FnOnce([&str; 4])) {
    let time = t.duration.map_or(String::new(), clock);
    if app.library.is_liked(&t.id) {
        line([&format!("♥ {}", t.title), &t.artist, &t.album, &time]);
    } else {
        line([&t.title, &t.artist, &t.album, &time]);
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
    let (artist_x, artist_width) = cols.artist;
    match cols.album {
        // Sin tercera columna, la segunda ocupa su hueco: los detalles son largos.
        Some((x, width)) if cells[2].is_empty() => put(buf, artist_x, y, x + width - artist_x, cells[1], style),
        Some((x, width)) => {
            put(buf, artist_x, y, artist_width, cells[1], style);
            put(buf, x, y, width, cells[2], style);
        }
        None => put(buf, artist_x, y, artist_width, cells[1], style),
    }
}

fn tabs(area: Rect, buf: &mut Buffer, theme: &Theme, current: usize, lists: &[List; 4]) {
    let mut x = area.x + 1;
    for (i, (name, list)) in TABS.iter().zip(lists).enumerate() {
        let style = if i == current { theme.strong().add_modifier(Modifier::UNDERLINED) } else { theme.dim() };
        // El total no se sabe: con «+» hay más de las cargadas.
        let text = match list.load {
            Load::Waiting => (*name).to_owned(),
            _ if list.items.is_empty() && matches!(list.load, Load::Loading(_)) => format!("{name} (…)"),
            _ => format!("{name} ({}{})", list.items.len(), if list.has_more() { "+" } else { "" }),
        };
        let left = area.right().saturating_sub(x) as usize;
        x = buf.set_stringn(x, area.y, text, left, style).0 + 2;
    }
}

fn empty_text(app: &App) -> String {
    let keys = &app.config.keys;
    match &app.view().content {
        Content::Queue => format!("La cola está vacía. Añade canciones con {}.", keys.label(Action::QueueAdd)),
        Content::Search { query, .. } if query.is_empty() => "Escribe lo que buscas y pulsa Enter.".into(),
        Content::Search { .. } => "Sin resultados en esta categoría.".into(),
        Content::Own(..) => {
            format!("Esta playlist está vacía. Elige una canción y guárdala aquí con {}.", keys.label(Action::Save))
        }
        Content::Library(section, _) => {
            let what = if *section == Section::Artists { "artistas" } else { "álbumes" };
            format!("Todavía no has guardado {what}. Elige uno en la búsqueda y pulsa {}.", keys.label(Action::Save))
        }
        Content::Local(_) if app.view().title.as_ref() == "Liked Songs" => {
            format!("Todavía no has marcado canciones. Se marcan con {}.", keys.label(Action::Like))
        }
        Content::Local(_) => "Todavía no has reproducido nada.".into(),
        Content::List(_) => "No hay nada aquí.".into(),
    }
}
