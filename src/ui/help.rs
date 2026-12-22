use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Clear, Widget};

use super::{panel, put};
use crate::app::App;
use crate::keys::Action;

/// La lista sale de las teclas configuradas, no de un texto fijo.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, offset: &Cell<usize>) {
    let theme = &app.config.theme;
    let width = area.width.min(64);
    let height = area.height.min(Action::ALL.len() as u16 + 2);
    let area = Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height };
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(theme.background));
    let inner = panel(area, buf, theme, "Ayuda", true);
    let hidden = Action::ALL.len().saturating_sub(inner.height as usize);
    offset.set(offset.get().min(hidden));
    let close = format!("{}: cerrar", app.config.keys.label(Action::Back));
    let hint = if hidden > 0 { format!(" ↑↓: ver más · {close} ") } else { format!(" {close} ") };
    put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &hint, theme.accent());
    for (y, (action, _, text)) in (inner.y..inner.bottom()).zip(&Action::ALL[offset.get()..]) {
        put(buf, inner.x + 1, y, 14, &app.config.keys.label(*action), theme.accent());
        put(buf, inner.x + 16, y, inner.width.saturating_sub(16), text, Style::new().fg(theme.text));
    }
}
