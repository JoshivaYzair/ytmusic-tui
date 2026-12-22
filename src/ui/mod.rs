//! Dibujo de la interfaz.
//!
//! Se escribe directamente en el búfer de ratatui, que compara con el anterior y manda a
//! la terminal solo las celdas que cambian. De cada lista solo se recorren las filas visibles.

mod content;
mod help;
pub mod margin;
mod player;
mod sidebar;

use std::cell::Cell;
use std::time::Instant;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{Block, BorderType, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Focus};
use crate::config::Theme;
use crate::keys::Action;

const MIN_WIDTH: u16 = 40;
const MIN_HEIGHT: u16 = 14;
/// Por debajo de este ancho solo cabe un panel: se muestra el que tiene el foco.
const TWO_PANELS: u16 = 72;

pub fn draw(frame: &mut Frame, app: &App, now: Instant) {
    let area = frame.area();
    let theme = &app.config.theme;
    frame.buffer_mut().set_style(area, Style::new().bg(theme.background).fg(theme.text));
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!("Terminal demasiado pequeña (mínimo {MIN_WIDTH}x{MIN_HEIGHT})");
        frame.render_widget(Paragraph::new(text), area);
        return;
    }
    let [top, middle, bottom] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(5), Constraint::Length(5)]).areas(area);

    let cursor = search_box(top, frame.buffer_mut(), app);
    let buf = frame.buffer_mut();
    if area.width >= TWO_PANELS {
        let side = (area.width / 5).clamp(20, 30);
        let [left, right] = Layout::horizontal([Constraint::Length(side), Constraint::Min(0)]).areas(middle);
        sidebar::draw(left, buf, app);
        content::draw(right, buf, app);
    } else if app.focus == Focus::Sidebar {
        sidebar::draw(middle, buf, app);
    } else {
        content::draw(middle, buf, app);
    }
    player::draw(bottom, buf, app, now);
    if let Some(offset) = &app.help {
        help::draw(area, buf, app, offset);
    } else if let Some(at) = cursor {
        frame.set_cursor_position(at);
    }
}

/// Devuelve dónde va el cursor mientras se escribe.
fn search_box(area: Rect, buf: &mut Buffer, app: &App) -> Option<Position> {
    let theme = &app.config.theme;
    let hint = format!("Ayuda: {}", app.config.keys.label(Action::Help));
    let help_width = (hint.width() as u16 + 4).min(area.width / 3);
    let [left, right] = Layout::horizontal([Constraint::Min(0), Constraint::Length(help_width)]).areas(area);

    let typing = app.focus == Focus::Input;
    let inner = panel(left, buf, theme, "Search", typing);
    // El reloj avanza, pero no suena nada: tiene que verse siempre.
    let badge = if left.width > 50 { " SIN AUDIO: llega en la Fase 3 " } else { " SIN AUDIO " };
    let style = Style::new().fg(theme.background).bg(theme.accent);
    put(buf, left.right() - 2 - badge.width() as u16, left.y, badge.width() as u16, badge, style);
    let inner = Rect { x: inner.x + 1, width: inner.width - 2, ..inner };
    let mut cursor = None;
    if typing {
        // Si el texto no cabe, se ve la parte que termina en el cursor.
        let mut before = app.input.before_cursor();
        while before.width() as u16 >= inner.width {
            let first = before.chars().next().map_or(0, char::len_utf8);
            before = &before[first..];
        }
        let start = app.input.before_cursor().len() - before.len();
        put(buf, inner.x, inner.y, inner.width, &app.input.text[start..], Style::new().fg(theme.text));
        cursor = Some(Position::new(inner.x + before.width() as u16, inner.y));
    } else if app.input.text.is_empty() {
        let text = format!("Pulsa {} para buscar", app.config.keys.label(Action::Search));
        put(buf, inner.x, inner.y, inner.width, &text, Style::new().fg(theme.dim));
    } else {
        put(buf, inner.x, inner.y, inner.width, &app.input.text, Style::new().fg(theme.text));
    }

    let inner = panel(right, buf, theme, "", false);
    put(buf, inner.x + 1, inner.y, inner.width.saturating_sub(1), &hint, Style::new().fg(theme.dim));
    cursor
}

/// Dibuja el marco de un panel, verde si está activo, y devuelve el interior.
fn panel(area: Rect, buf: &mut Buffer, theme: &Theme, title: &str, active: bool) -> Rect {
    let color = if active { theme.accent } else { theme.dim };
    let mut style = Style::new().fg(theme.accent);
    if active {
        style = style.add_modifier(Modifier::BOLD);
    }
    let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(color));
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
        (true, true) => Style::new().fg(theme.background).bg(theme.accent).add_modifier(Modifier::BOLD),
        (true, false) => Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
        _ if playing => Style::new().fg(theme.accent),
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
