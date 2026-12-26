use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::{Hit, animated, cards, cover_at, fill, keys, loader, loading, put, row_style, scroll_by};
use crate::app::{App, Content, Focus, List, Load, Section, TABS};
use crate::design::{Align, Skin};
use crate::keys::Action;
use crate::layout::{Column, Shape};
use crate::model::{Item, Track, clock};
use crate::theme::Theme;

/// Ancho desde el que cabe la columna de álbum.
const WITH_ALBUM: u16 = 62;
const GAP: u16 = 2;
/// Ancho desde el que caben las portadas de las canciones.
const WITH_COVERS: u16 = 50;

/// Dónde empieza cada columna y lo que mide.
struct Columns(Vec<(Column, u16, u16)>);

impl Columns {
    fn new(area: Rect, wanted: &[Column]) -> Self {
        let has = |column| wanted.contains(&column);
        // Donde no caben las tres de texto, sobra el álbum.
        let album = area.width >= WITH_ALBUM || !has(Column::Artist);
        let shown = || wanted.iter().copied().filter(|c| *c != Column::Album || album);
        // El ancho de las fijas, y la parte de lo que queda que se lleva cada una de las demás.
        let fixed = |column| match column {
            Column::Number => 4,
            Column::Duration => 9,
            _ => 0,
        };
        let share = |column| match column {
            Column::Title => 9,
            Column::Artist if album && has(Column::Album) => 5,
            Column::Artist | Column::Album => 6,
            _ => 0,
        };
        let is_text = |column: Option<Column>| u16::from(column.is_some_and(|c| fixed(c) == 0));
        // Un texto no se pega al borde.
        let (first, last) = (is_text(shown().next()), is_text(shown().next_back()));
        let gaps = GAP * (shown().count() as u16 - 1);
        let used = shown().map(fixed).sum::<u16>() + gaps + first + last;
        let free = area.width.saturating_sub(used);
        let shares: u16 = shown().map(share).sum();
        let texts = shown().filter(|c| fixed(*c) == 0).count();
        let (mut x, mut left, mut seen) = (area.x + first, free, 0);
        let place = |column| {
            let mut width = fixed(column);
            if width == 0 {
                seen += 1;
                // La última se queda con lo que ha sobrado al redondear.
                width = if seen == texts { left } else { free * share(column) / shares };
                left -= width;
            }
            let at = x;
            x += width + GAP;
            (column, at, width)
        };
        Self(shown().map(place).collect())
    }
}

/// La lista que se está viendo. Con `hints` se recuerdan en su borde las teclas para empezar.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin, hints: bool) {
    let theme = skin.theme(&app.config.theme);
    let view = app.view();
    let active = app.focus == Focus::Content;
    app.across.set(0);
    let title = match &view.content {
        Content::Search { query, .. } if !query.is_empty() => format!("Resultados de \"{query}\""),
        Content::Queue => format!("{} ({})", app.title(), app.player.queue.len()),
        _ => app.title().to_owned(),
    };
    let mut inner = skin.panel(area, buf, app, &title, active);
    app.touch(area, Hit::Panel(Focus::Content));
    let title = skin.title(&title).width() as u16;
    // Sin marco ni título no hay dónde.
    if hints && inner.y > area.y && skin.title_align == Align::Left {
        keys(area, buf, app, theme, title);
    }
    if let Content::Search { query, tab, lists } = &view.content
        && !query.is_empty()
    {
        tabs(inner, buf, app, theme, *tab, lists);
        inner.y += 1;
        inner.height -= 1;
    }
    // Con filas ya en pantalla, el estado de la carga va en el borde.
    let status = view.list().and_then(|l| status(app, l));
    if app.is_empty() {
        app.page.set(1);
        if let Some(Load::Loading(_)) = view.list().map(|list| &list.load)
            && loader::draw(inner, buf, app, "Cargando").is_some()
        {
            return;
        }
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
        // Sin marco, se lleva una fila.
        inner.height -= u16::from(skin.is_bare());
        put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {status} "), theme.notice);
    }

    match skin.shape() {
        Some(Shape::Cards) => cards::draw(inner, buf, app, skin, active),
        Some(Shape::Two) => table(inner, buf, app, skin, active, true),
        _ => table(inner, buf, app, skin, active, false),
    }
}

/// La lista por columnas o, si `two`, con el artista debajo del título.
fn table(inner: Rect, buf: &mut Buffer, app: &App, skin: &Skin, active: bool, two: bool) {
    let (theme, view) = (skin.theme(&app.config.theme), app.view());
    let items = view.items();
    let is_song = |i: usize| items.is_none_or(|items| matches!(items[i], Item::Track(_)));
    // Con portadas, cada canción ocupa varias filas.
    let covers = app.config.ui.list_covers;
    let has_covers = covers > 0 && inner.width >= WITH_COVERS && (0..app.len()).any(is_song);
    app.pictures.song_size.set((2 * covers, covers));
    let is_heading = |i: usize| matches!(items.and_then(|items| items.get(i)), Some(Item::Heading(_)));
    let is_menu = |i: usize| matches!(items.and_then(|items| items.get(i)), Some(Item::Menu(_)));
    let tall = |i: usize| match (has_covers && is_song(i), two && !is_heading(i) && !is_menu(i)) {
        (true, true) => covers.max(2),
        (true, false) => covers,
        (false, true) => 2,
        (false, false) => 1,
    };
    let mut columns = app.config.layout.columns.clone();
    let mut texts = inner;
    if has_covers {
        // La portada va donde estaría el número.
        columns.retain(|c| *c != Column::Number);
        texts.x += 2 * covers + 1;
        texts.width -= 2 * covers + 1;
    }
    let cols = Columns::new(texts, &columns);
    let head = match items {
        Some(items) if !items.iter().any(|i| matches!(i, Item::Track(_))) => ["Nombre", "Detalle", "", "Tipo"],
        _ => ["Título", "Artista", "Álbum", "Duración"],
    };
    let style = theme.title(true);
    let mut list = inner;
    if !two {
        // En dos líneas no hay columnas que nombrar.
        row(buf, inner.y, &cols, "#", head, style);
        list = Rect { y: inner.y + 1, height: inner.height - 1, ..inner };
    }
    let height = list.height as usize;
    let mut first = scroll_by(&view.offset, view.selected, height, app.len(), |i| tall(i).into());
    // Al subir hasta la primera fila de un grupo se ve también su título.
    let titled = first > 0 && is_heading(first - 1);
    if titled && first == view.selected && height > tall(first).into() {
        first -= 1;
        view.offset.set(first);
    }
    let mut next = list.y;
    let mut whole = 0;
    for i in first..app.len() {
        let place = Rect { y: next, height: tall(i), ..list }.intersection(list);
        if place.is_empty() {
            break;
        }
        next += tall(i);
        whole += usize::from(next <= list.bottom());
        // Los textos, a media altura de la portada.
        let lines = if two && tall(i) > 1 { 2 } else { 1 };
        let y = (place.y + (tall(i) - lines) / 2).min(place.bottom() - 1);
        let selected = i == view.selected;
        if !is_heading(i) {
            app.touch(place, Hit::Row(i));
        }
        let mut line = |number: usize, playing: bool, cells: [&str; 4]| {
            let style = row_style(theme, selected, active, playing);
            if selected && active {
                fill(place, buf, style);
            }
            let mut number = if number > 0 { number.to_string() } else { String::new() };
            let marked;
            // Copia que puede apuntar a `marked`.
            let mut cells = cells;
            if playing {
                let still = &app.config.symbols.playing;
                let sounds = app.player.is_playing();
                number = if sounds { animated(app, &app.config.animations.playing, still) } else { still }.into();
                // Sin la columna de los números, la marca va con el título.
                if two || !columns.contains(&Column::Number) {
                    marked = format!("{number} {}", cells[0]);
                    cells[0] = &marked;
                }
            }
            if two {
                let [title, artist, album, end] = cells;
                let time = end.width() as u16;
                let (x, width) = (texts.x + 1, texts.width.saturating_sub(2));
                put(buf, x, y, width.saturating_sub(time + 2), title, style);
                put(buf, (x + width).saturating_sub(time), y, time.min(width), end, style);
                if y + 1 < place.bottom() {
                    let by = if album.is_empty() { artist.into() } else { format!("{artist} · {album}") };
                    let style = if selected && active { style } else { theme.dim() };
                    put(buf, x, y + 1, width, &by, style);
                }
                return;
            }
            row(buf, y, &cols, &number, cells, style);
        };
        let cover = |t: &Track, buf: &mut Buffer| {
            if has_covers && let Some(picture) = app.song_cover(&t.id) {
                cover_at(Rect { x: place.x + 1, width: 2 * covers, ..place }, buf, app, picture, skin.ground(app));
            }
        };
        let Some(items) = items else {
            let Some(t) = app.player.queue.get(i) else { break };
            let current = app.player.track().is_some() && i == app.player.queue.position();
            track(app, t, |cells| line(i + 1, current, cells));
            cover(t, buf);
            continue;
        };
        // Cada grupo empieza a contar en 1.
        let number = items[..=i].iter().rev().take_while(|i| !matches!(i, Item::Heading(_)));
        let number = number.filter(|i| !matches!(i, Item::Menu(_))).count();
        match &items[i] {
            Item::Heading(title) => put(buf, inner.x + 1, y, inner.width - 1, title, style),
            Item::Collection(c) => line(number, false, [&c.title, &c.detail, "", c.kind.label()]),
            Item::Menu(menu) => line(0, false, [menu.label(), "", "", ""]),
            Item::Track(t) => {
                let playing = app.player.track().is_some_and(|p| p.id == t.id);
                track(app, t, |cells| line(number, playing, cells));
                cover(t, buf);
            }
        }
    }
    app.page.set(whole.max(1));
}

/// Qué pasa con la carga de una lista, si hay algo que decir.
fn status(app: &App, list: &List) -> Option<String> {
    match &list.load {
        Load::Loading(_) => Some(format!("{} Cargando", loading(app))),
        Load::Failed(e) => Some(format!("{e}. Pulsa {} para reintentar.", app.config.keys.label(Action::Select))),
        Load::Waiting | Load::Ready => None,
    }
}

/// Parte un texto por espacios en líneas de `width` celdas.
pub fn wrap(text: &str, width: usize) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        // Al menos una letra, aunque no quepa: si no, no acabaría nunca.
        let least = rest.chars().next()?.len_utf8();
        let mut used = 0;
        let mut too_much = |c: char| {
            used += c.width().unwrap_or(0);
            used > width
        };
        let end = rest.char_indices().find(|(_, c)| too_much(*c)).map_or(rest.len(), |(i, _)| i.max(least));
        let next_is_space = rest[end..].starts_with(' ');
        let cut =
            if end == rest.len() || next_is_space { end } else { rest[..end].rfind(' ').unwrap_or(end).max(least) };
        let line = &rest[..cut];
        rest = rest[cut..].trim_start();
        Some(line)
    })
}

pub fn track(app: &App, t: &Track, line: impl FnOnce([&str; 4])) {
    let time = t.duration.map_or(String::new(), clock);
    let like = &app.config.symbols.like;
    if !like.is_empty() && app.library.is_liked(&t.id) {
        line([&format!("{like} {}", t.title), &t.artist, &t.album, &time]);
    } else {
        line([&t.title, &t.artist, &t.album, &time]);
    }
}

fn row(buf: &mut Buffer, y: u16, cols: &Columns, number: &str, cells: [&str; 4], style: Style) {
    let mut columns = cols.0.iter().peekable();
    while let Some((column, x, mut width)) = columns.next().copied() {
        let (text, right) = match column {
            Column::Number => (number, true),
            Column::Title => (cells[0], false),
            Column::Artist => (cells[1], false),
            Column::Album => (cells[2], false),
            Column::Duration => (cells[3], true),
        };
        // Sin nada en la columna del álbum, la del artista ocupa su hueco: los detalles son largos.
        if let Some((_, next, more)) = columns.next_if(|(c, ..)| *c == Column::Album && cells[2].is_empty()) {
            width = next + more - x;
        }
        let pad = if right { width.saturating_sub(text.width() as u16) } else { 0 };
        put(buf, x + pad, y, width - pad, text, style);
    }
}

fn tabs(area: Rect, buf: &mut Buffer, app: &App, theme: &Theme, current: usize, lists: &[List; 4]) {
    let mut x = area.x + 1;
    for (i, (name, list)) in TABS.iter().zip(lists).enumerate() {
        let style = if i == current { theme.title(true).add_modifier(Modifier::UNDERLINED) } else { theme.dim() };
        // El total no se sabe: con «+» hay más de las cargadas.
        let text = match list.load {
            Load::Waiting => (*name).to_owned(),
            _ if list.items.is_empty() && matches!(list.load, Load::Loading(_)) => format!("{name} (…)"),
            _ => format!("{name} ({}{})", list.items.len(), if list.has_more() { "+" } else { "" }),
        };
        let left = area.right().saturating_sub(x) as usize;
        let end = buf.set_stringn(x, area.y, text, left, style).0;
        app.touch(Rect { x, y: area.y, width: end - x, height: 1 }, Hit::Tab(i));
        x = end + 2;
    }
}

fn empty_text(app: &App) -> String {
    let keys = &app.config.keys;
    match &app.view().content {
        Content::Queue => format!("La cola está vacía. Añade canciones con {}.", keys.label(Action::QueueAdd)),
        Content::Search { query, .. } if query.is_empty() => {
            format!("Pulsa {} y escribe lo que buscas.", keys.label(Action::Search))
        }
        Content::Search { .. } => "Sin resultados en esta categoría.".into(),
        Content::Own(..) => {
            let (save, links) = (keys.label(Action::Save), keys.label(Action::Links));
            format!(
                "Esta playlist está vacía. Elige una canción y guárdala aquí con {save}, o pega enlaces con {links}."
            )
        }
        Content::Library(section, _) => {
            let what = if *section == Section::Artists { "artistas" } else { "álbumes" };
            format!("Todavía no has guardado {what}. Elige uno en la búsqueda y pulsa {}.", keys.label(Action::Save))
        }
        Content::Local(_) if app.is_liked_view() => {
            format!("Todavía no has marcado canciones. Se marcan con {}.", keys.label(Action::Like))
        }
        Content::Local(_) => "Todavía no has reproducido nada.".into(),
        Content::List(_) => "No hay nada aquí.".into(),
    }
}
