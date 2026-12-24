//! Dibujo de la interfaz.
//!
//! Se escribe directamente en el búfer de ratatui, que compara con el anterior y manda a
//! la terminal solo las celdas que cambian. De cada lista solo se recorren las filas visibles.

mod content;
mod cover;
mod dialog;
pub mod loader;
pub mod margin;
mod palette;
mod player;
mod scene;
mod sidebar;
mod spectrum;
mod stage;
mod studio;
mod volume;

use std::cell::Cell;
use std::time::Instant;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Block, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Content, Dialog, Focus, HEARD, Input};
use crate::image::Picture;
use crate::keys::Action;
use crate::layout::{Panel, PlayerSize, Row};
use crate::theme::Theme;
pub use crate::ui::stage::Stage;
use dialog::popup;
use stage::Part;

const MIN_WIDTH: u16 = 40;
const MIN_HEIGHT: u16 = 14;
const SEARCH_HEIGHT: u16 = 3;
/// Filas que el visualizador deja como mínimo a los paneles del centro.
const MIN_PANELS: u16 = 8;
/// Por debajo de este ancho solo cabe un panel: se muestra el que tiene el foco.
const TWO_PANELS: u16 = 72;

pub fn draw(frame: &mut Frame, app: &App, now: Instant) {
    let area = frame.area();
    let (theme, layout) = (&app.config.theme, &app.config.layout);
    let ground = scene::ground(app);
    frame.buffer_mut().set_style(area, Style::new().bg(ground).fg(theme.text));
    app.clock.set(Some(now));
    app.room.set(0);
    app.lively.set(false);
    app.pictures.cover_room.set((0, 0));
    app.pictures.sample_room.set((0, 0));
    app.dialog_area.set(Rect::ZERO);
    app.pictures.placed.borrow_mut().clear();
    app.pictures.missing.borrow_mut().clear();
    app.pictures.screen.set((area.width, area.height));
    let background = app.background();
    if let Some((picture, ..)) = background {
        picture.draw(area, frame.buffer_mut());
    }
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!("Terminal demasiado pequeña (mínimo {MIN_WIDTH}x{MIN_HEIGHT})");
        frame.render_widget(Paragraph::new(text), area);
        return;
    }
    let mut stage = app.stage.borrow_mut();
    stage.begin(app, area, now);
    // Las cuentas se hacen a mano: `Layout` de ratatui resuelve ecuaciones, y se llevaba más de la
    // mitad del tiempo de cada dibujo.
    let has = |row| layout.rows.contains(&row);
    let player_height = if layout.player == PlayerSize::Full { 5 } else { 1 };
    let bar = app.config.search.bar && has(Row::Search);
    let mut free = area.height;
    for (there, height) in [(bar, SEARCH_HEIGHT), (has(Row::Player), player_height)] {
        free -= if there { height } else { 0 };
    }
    let mut bars = 0;
    if has(Row::Visualizer) {
        bars = app.config.visualizer.height.min(free.saturating_sub(MIN_PANELS));
        if bars >= 2 {
            app.room.set(spectrum::room(area.width - 2, &app.config.visualizer));
        }
        if bars < 2 || !app.config.visualizer.enabled {
            bars = 0;
        }
    }
    if app.room.get() == 0 && app.listens() {
        app.room.set(HEARD);
    }
    let buf = frame.buffer_mut();
    let mut middle = area;
    let mut rest = area;
    let mut take = |height| {
        let (row, below) = split_y(rest, height);
        rest = below;
        row
    };
    for row in &layout.rows {
        match row {
            Row::Search if !bar => {}
            Row::Search => search_box(take(SEARCH_HEIGHT), buf, app),
            Row::Panels => {
                middle = take(free - bars);
                let content = panels(middle, buf, app);
                stage.apply(Part::Content, content, buf, app, now);
            }
            Row::Visualizer if bars == 0 => {}
            Row::Visualizer => {
                let row = take(bars);
                spectrum::draw(Rect { x: row.x + 1, width: row.width - 2, ..row }, buf, app);
            }
            Row::Player => {
                let row = take(player_height);
                player::draw(row, buf, app, now);
                stage.apply(Part::Player, row, buf, app, now);
            }
        }
    }
    let picture = background.map(|(picture, ..)| picture);
    scene::draw(area, buf, app, picture);
    if app.shows_volume(now) {
        volume::large(middle, buf, app);
    }
    let cursor = match &app.dialog {
        // Deja a la vista el reproductor.
        Some(Dialog::Cover) => {
            cover::draw(middle, buf, app);
            None
        }
        Some(dialog) => dialog::draw(area, buf, app, dialog),
        None => None,
    };
    stage.apply(Part::Dialog, app.dialog_area.get(), buf, app, now);
    // Los colores de la terminal pueden no leerse encima de una imagen: se cambian por otros.
    if let Some((_, back, text)) = background {
        for cell in &mut buf.content {
            if cell.fg == Color::Reset {
                cell.fg = text;
            }
            if cell.bg == Color::Reset {
                cell.bg = back;
            }
        }
    }
    stage.apply(Part::Screen, area, buf, app, now);
    stage.end(buf, app, now);
    // Las imágenes no se pueden mezclar: esperan a que lo que las rodea deje de moverse.
    let mut placed = app.pictures.placed.borrow_mut();
    placed.retain(|placed| !stage.moving().any(|area| area.intersects(placed.area)));
    if let Some(at) = cursor {
        frame.set_cursor_position(at);
    }
}

/// La barra lateral y la lista, o solo el panel activo si no caben los dos. Devuelve dónde está la lista.
fn panels(area: Rect, buf: &mut Buffer, app: &App) -> Rect {
    let layout = &app.config.layout;
    let side = layout.panels.iter().position(|p| *p == Panel::Sidebar);
    let mut main = area;
    if let Some(side) = side.filter(|_| area.width >= TWO_PANELS) {
        let width = match layout.sidebar_width {
            0 => (area.width / 5).clamp(20, 30),
            width => width.min(area.width - MIN_WIDTH),
        };
        let left;
        if side == 0 {
            (left, main) = split_x(area, width);
        } else {
            (main, left) = split_x(area, area.width - width);
        }
        sidebar::draw(left, buf, app);
        content::draw(main, buf, app);
    } else if app.focus == Focus::Sidebar {
        sidebar::draw(area, buf, app);
    } else {
        content::draw(area, buf, app);
    }
    // Sin el reproductor a la vista, por qué no suena una canción solo se puede leer aquí.
    let hidden = !layout.rows.contains(&Row::Player);
    // Con un cuadro abierto, los avisos van en él: podría taparlos.
    let notice = app.notice.as_ref().filter(|_| app.dialog.is_none());
    if let Some(notice) = notice.or(app.player.error.as_ref().filter(|_| hidden)) {
        let style = app.config.theme.notice;
        put(buf, main.x + 2, main.bottom() - 1, main.width - 4, &format!(" {notice} "), style);
    }
    main
}

/// Parte un rectángulo en dos; el primero mide `width`.
fn split_x(area: Rect, width: u16) -> (Rect, Rect) {
    (Rect { width, ..area }, Rect { x: area.x + width, width: area.width - width, ..area })
}

/// Parte un rectángulo en dos; el primero mide `height`.
fn split_y(area: Rect, height: u16) -> (Rect, Rect) {
    (Rect { height, ..area }, Rect { y: area.y + height, height: area.height - height, ..area })
}

/// La barra fija: lo último que se ha buscado, o cómo se busca. Se escribe en el cuadro del centro.
fn search_box(area: Rect, buf: &mut Buffer, app: &App) {
    let theme = &app.config.theme;
    let hint = format!("Ayuda: {}", app.config.keys.label(Action::Help));
    let help_width = (hint.width() as u16 + 4).min(area.width / 3);
    let (left, right) = split_x(area, area.width - help_width);
    let inner = panel(left, buf, app, "Search", false);
    let (text, style) = match &app.view().content {
        Content::Search { query, .. } if !query.is_empty() => (query.to_string(), theme.text()),
        _ => (format!("Pulsa {} para buscar", app.config.keys.label(Action::Search)), theme.dim()),
    };
    put(buf, inner.x + 1, inner.y, inner.width - 2, &text, style);
    let inner = panel(right, buf, app, "", false);
    put(buf, inner.x + 1, inner.y, inner.width.saturating_sub(1), &hint, theme.dim());
}

/// Las teclas para empezar, en el borde de la lista, si no lo dice la barra fija.
fn keys(area: Rect, buf: &mut Buffer, app: &App, title: u16) {
    let key = |action| app.config.keys.label(action);
    let all = [(Action::Search, "buscar"), (Action::Command, "órdenes"), (Action::Help, "ayuda")];
    let known = all.iter().filter(|(action, _)| !key(*action).is_empty());
    let text: Vec<String> = known.map(|(action, text)| format!("{} {text}", key(*action))).collect();
    let text = format!(" {} ", text.join(" · "));
    let width = text.width() as u16;
    if area.width > title + width + 6 {
        put(buf, area.right() - width - 2, area.y, width, &text, app.config.theme.dim());
    }
}

/// Escribe el texto de un cuadro y devuelve dónde va el cursor. Si no cabe, se ve la parte que
/// termina en él.
fn field(area: Rect, buf: &mut Buffer, theme: &Theme, input: &Input) -> Position {
    let mut before = input.before_cursor();
    while before.width() as u16 >= area.width {
        let first = before.chars().next().map_or(0, char::len_utf8);
        before = &before[first..];
    }
    let start = input.before_cursor().len() - before.len();
    put(buf, area.x, area.y, area.width, &input.text[start..], theme.text());
    Position::new(area.x + before.width() as u16, area.y)
}

/// Dibuja el marco de un panel, resaltado si está activo, y devuelve el interior.
fn panel(area: Rect, buf: &mut Buffer, app: &App, title: &str, active: bool) -> Rect {
    framed(area, buf, app, app.config.layout.borders.set(), title, active)
}

fn framed(area: Rect, buf: &mut Buffer, app: &App, borders: border::Set, title: &str, active: bool) -> Rect {
    let theme = &app.config.theme;
    let border = if active { theme.border_active.at(0.0) } else { theme.border };
    let block = Block::bordered().border_set(borders).border_style(border);
    let inner = block.inner(area);
    block.render(area, buf);
    if active && !theme.border_active.is_flat() {
        around(area, buf, app);
    }
    if !title.is_empty() && area.width > 2 {
        buf.set_stringn(area.x + 1, area.y, format!(" {title} "), area.width as usize - 2, theme.title(active));
    }
    inner
}

/// Reparte el degradado del borde activo por el marco; si algo suena, da una vuelta cada pocos
/// segundos.
fn around(area: Rect, buf: &mut Buffer, app: &App) {
    const SECONDS: usize = 6;
    let animations = &app.config.animations;
    let mut start = 0.0;
    let bars = app.bars();
    let mut own = None;
    if animations.enabled && animations.border {
        let turn = SECONDS * animations.fps as usize;
        start = (app.frame % turn) as f32 / turn as f32;
        let now = app.moment(app.frame as f32 / animations.fps as f32, &bars);
        own = app.arts.border.as_ref().map(|border| border.at((area.width, area.height), &now));
        if app.player.is_playing() {
            app.lively.set(true);
        }
    }
    let (width, height) = (area.width - 1, area.height - 1);
    // Una celda es el doble de alta que de ancha.
    let length = f32::from(2 * width + 4 * height);
    let mut paint = |x, y, at: u16| {
        let place = f32::from(at) / length;
        let place = own.as_mut().map_or(place - start, |own| own(place));
        let style = app.config.theme.border_active.around(place);
        buf[(x, y)].set_style(style);
    };
    for i in 0..=width {
        paint(area.x + i, area.y, i);
        paint(area.x + width - i, area.y + height, width + 2 * height + i);
    }
    for i in 1..height {
        paint(area.x + width, area.y + i, width + 2 * i);
        paint(area.x, area.y + height - i, 2 * width + 2 * height + 2 * i);
    }
}

/// El fotograma que toca de una animación o, si no se mueve, su símbolo.
fn animated<'a>(app: &'a App, frames: &'a [String], still: &'a str) -> &'a str {
    if !app.config.animations.enabled || frames.is_empty() {
        return still;
    }
    app.lively.set(true);
    &frames[app.frame % frames.len()]
}

/// El símbolo de lo que está cargando.
fn loading(app: &App) -> &str {
    animated(app, &app.config.animations.loading, &app.config.symbols.loading)
}

/// Escribe `text` en `width` celdas; si no cabe, termina en `…`.
fn put(buf: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    if width == 0 {
        return;
    }
    if text.width() <= width as usize {
        buf.set_stringn(x, y, text, width as usize, style);
    } else {
        let (end, _) = buf.set_stringn(x, y, text, width as usize - 1, style);
        buf.set_stringn(end, y, "…", 1, style);
    }
}

/// Dibuja una portada, o le deja el sitio si la terminal sabe pintarla.
fn cover_at(area: Rect, buf: &mut Buffer, app: &App, picture: &Picture) {
    picture.place(area, scene::ground(app), buf, &mut app.pictures.placed.borrow_mut());
}

/// Pinta una zona entera, sin lo que hubiera dibujado: puede haber una imagen de fondo.
fn fill(area: Rect, buf: &mut Buffer, style: Style) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            buf[(x, y)].set_symbol(" ").set_style(style);
        }
    }
}

/// Estilo de una fila de lista. La seleccionada resalta entera solo en el panel activo.
fn row_style(theme: &Theme, selected: bool, active: bool, playing: bool) -> Style {
    match (selected, active) {
        (true, true) => theme.selected,
        (true, false) => theme.strong(),
        _ if playing => theme.playing,
        _ => theme.text(),
    }
}

/// Mueve `offset` lo justo para que se vea `selected` y no sobre hueco al final.
fn scroll(offset: &Cell<usize>, selected: usize, height: usize, len: usize) -> usize {
    scroll_by(offset, selected, height, len, |_| 1)
}

/// Lo mismo con filas de distinta altura, que da `tall`.
fn scroll_by(offset: &Cell<usize>, selected: usize, height: usize, len: usize, tall: impl Fn(usize) -> usize) -> usize {
    let last = len.saturating_sub(1);
    // La primera desde la que se ve otra entera.
    let first = |to: usize| {
        let mut used = 0;
        let fits = |i: &usize| {
            used += tall(*i);
            used <= height
        };
        if len == 0 { 0 } else { (0..=to).rev().take_while(fits).last().unwrap_or(to) }
    };
    let selected = selected.min(last);
    let at = offset.get().clamp(first(selected), selected).min(first(last));
    offset.set(at);
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_follows_the_selection() {
        let offset = Cell::new(0);
        assert_eq!(scroll(&offset, 3, 5, 20), 0);
        assert_eq!(scroll(&offset, 5, 5, 20), 1);
        assert_eq!(scroll(&offset, 19, 5, 20), 15);
        assert_eq!(scroll(&offset, 16, 5, 20), 15);
        assert_eq!(scroll(&offset, 14, 5, 20), 14);
        // La ventana crece: no queda hueco debajo de la última fila.
        assert_eq!(scroll(&offset, 14, 18, 20), 2);
        assert_eq!(scroll(&offset, 0, 5, 0), 0);
        // Con filas de tres y un título de una cada cinco.
        let tall = |i: usize| if i.is_multiple_of(5) { 1 } else { 3 };
        assert_eq!(scroll_by(&offset, 3, 10, 20, tall), 0);
        assert_eq!(scroll_by(&offset, 4, 10, 20, tall), 2);
        assert_eq!(scroll_by(&offset, 19, 10, 20, tall), 17);
        assert_eq!(scroll_by(&offset, 2, 2, 20, tall), 2);
    }

    #[test]
    fn long_and_wide_text_is_cut_inside_its_cells() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 6, 1));
        put(&mut buf, 0, 0, 5, "abcdef", Style::new());
        assert_eq!(buf, Buffer::with_lines(["abcd… "]));
        let mut buf = Buffer::empty(Rect::new(0, 0, 6, 1));
        // Cada ideograma ocupa dos celdas.
        put(&mut buf, 0, 0, 4, "夜の電車", Style::new());
        assert_eq!(buf, Buffer::with_lines(["夜…   "]));
    }
}
