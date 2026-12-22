//! Dibujo de la interfaz.
//!
//! Se escribe directamente en el búfer de ratatui, que compara con el anterior y manda a
//! la terminal solo las celdas que cambian. De cada lista solo se recorren las filas visibles.

mod content;
mod dialog;
pub mod margin;
mod player;
mod sidebar;
mod spectrum;

use std::cell::Cell;
use std::time::Instant;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::text::Span;
use ratatui::widgets::{Block, BorderType, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Focus, Input};
use crate::keys::Action;
use crate::theme::Theme;

const MIN_WIDTH: u16 = 40;
const MIN_HEIGHT: u16 = 14;
/// Filas que el visualizador deja como mínimo a los paneles del centro.
const MIN_PANELS: u16 = 8;
/// Por debajo de este ancho solo cabe un panel: se muestra el que tiene el foco.
const TWO_PANELS: u16 = 72;

pub fn draw(frame: &mut Frame, app: &App, now: Instant) {
    let area = frame.area();
    let theme = &app.config.theme;
    frame.buffer_mut().set_style(area, Style::new().bg(theme.background).fg(theme.text));
    app.room.set(0);
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!("Terminal demasiado pequeña (mínimo {MIN_WIDTH}x{MIN_HEIGHT})");
        frame.render_widget(Paragraph::new(text), area);
        return;
    }
    // Las cuentas se hacen a mano: `Layout` resuelve ecuaciones, y se llevaba más de la mitad del
    // tiempo de cada dibujo.
    let (top, rest) = split_y(area, 3);
    let (middle, bottom) = split_y(rest, rest.height - 5);
    let mut height = app.config.visualizer.height.min(middle.height.saturating_sub(MIN_PANELS));
    if height >= 2 {
        app.room.set(spectrum::room(area.width - 2));
    }
    if height < 2 || app.spectrum.is_none() {
        height = 0;
    }
    let (middle, bars) = split_y(middle, middle.height - height);

    let cursor = search_box(top, frame.buffer_mut(), app);
    let buf = frame.buffer_mut();
    let mut main = middle;
    if area.width >= TWO_PANELS {
        let (left, right) = split_x(middle, (area.width / 5).clamp(20, 30));
        sidebar::draw(left, buf, app);
        content::draw(right, buf, app);
        main = right;
    } else if app.focus == Focus::Sidebar {
        sidebar::draw(middle, buf, app);
    } else {
        content::draw(middle, buf, app);
    }
    if let Some(notice) = &app.notice {
        put(buf, main.x + 2, main.bottom() - 1, main.width - 4, &format!(" {notice} "), theme.accent());
    }
    if bars.height > 0 {
        spectrum::draw(Rect { x: bars.x + 1, width: bars.width - 2, ..bars }, buf, app);
    }
    player::draw(bottom, buf, app, now);
    let cursor = app.dialog.as_ref().map_or(cursor, |d| dialog::draw(area, buf, app, d));
    if let Some(at) = cursor {
        frame.set_cursor_position(at);
    }
}

/// Parte un rectángulo en dos; el primero mide `width`.
fn split_x(area: Rect, width: u16) -> (Rect, Rect) {
    (Rect { width, ..area }, Rect { x: area.x + width, width: area.width - width, ..area })
}

/// Parte un rectángulo en dos; el primero mide `height`.
fn split_y(area: Rect, height: u16) -> (Rect, Rect) {
    (Rect { height, ..area }, Rect { y: area.y + height, height: area.height - height, ..area })
}

/// Devuelve dónde va el cursor mientras se escribe.
fn search_box(area: Rect, buf: &mut Buffer, app: &App) -> Option<Position> {
    let theme = &app.config.theme;
    let hint = format!("Ayuda: {}", app.config.keys.label(Action::Help));
    let help_width = (hint.width() as u16 + 4).min(area.width / 3);
    let (left, right) = split_x(area, area.width - help_width);

    let typing = app.focus == Focus::Input;
    let inner = panel(left, buf, theme, "Search", typing);
    if typing {
        // Aquí las letras escriben: los atajos vuelven al salir.
        let hint = " Enter: buscar · Esc: salir y usar los atajos ";
        put(buf, left.x + 2, left.bottom() - 1, left.width - 4, hint, theme.accent());
    }
    let inner = Rect { x: inner.x + 1, width: inner.width - 2, ..inner };
    let mut cursor = None;
    if typing {
        cursor = Some(field(inner, buf, theme, &app.input));
    } else if app.input.text.is_empty() {
        let text = format!("Pulsa {} para buscar", app.config.keys.label(Action::Search));
        put(buf, inner.x, inner.y, inner.width, &text, theme.dim());
    } else {
        put(buf, inner.x, inner.y, inner.width, &app.input.text, Style::new().fg(theme.text));
    }

    let inner = panel(right, buf, theme, "", false);
    put(buf, inner.x + 1, inner.y, inner.width.saturating_sub(1), &hint, theme.dim());
    cursor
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
    put(buf, area.x, area.y, area.width, &input.text[start..], Style::new().fg(theme.text));
    Position::new(area.x + before.width() as u16, area.y)
}

/// Dibuja el marco de un panel, resaltado si está activo, y devuelve el interior.
fn panel(area: Rect, buf: &mut Buffer, theme: &Theme, title: &str, active: bool) -> Rect {
    let accent = theme.accent();
    let (border, style) = if active { (accent, theme.strong()) } else { (theme.dim(), accent) };
    let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(border);
    if !title.is_empty() {
        block = block.title(Span::styled(format!(" {title} "), style));
    }
    let inner = block.inner(area);
    block.render(area, buf);
    inner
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

/// Estilo de una fila de lista. La seleccionada resalta entera solo en el panel activo.
fn row_style(theme: &Theme, selected: bool, active: bool, playing: bool) -> Style {
    match (selected, active) {
        (true, true) => theme.selected(),
        (true, false) => theme.strong(),
        _ if playing => theme.accent(),
        _ => Style::new().fg(theme.text),
    }
}

/// Mueve `offset` lo justo para que se vea `selected` y no sobre hueco al final.
fn scroll(offset: &Cell<usize>, selected: usize, height: usize, len: usize) -> usize {
    let low = (selected + 1).saturating_sub(height);
    let at = offset.get().clamp(low, selected.max(low)).min(len.saturating_sub(height));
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
