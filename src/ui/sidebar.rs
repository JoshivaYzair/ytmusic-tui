use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::{panel, put, row_style, scroll};
use crate::app::{App, Focus, Section};

pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let theme = &app.config.theme;
    let split = Section::ALL.len() as u16 + 2;
    let mut top = area;
    if area.height >= split + 3 {
        top.height = split;
        let bottom = Rect { y: area.y + split, height: area.height - split, ..area };
        let inner = panel(bottom, buf, theme, "Playlists", false);
        put(buf, inner.x + 2, inner.y, inner.width - 2, "Sin sesión", Style::new().fg(theme.dim));
    }
    let active = app.focus == Focus::Sidebar;
    let inner = panel(top, buf, theme, "Library", active);
    let first = scroll(&app.side_offset, app.side, inner.height as usize, Section::ALL.len());
    for (y, (i, (_, name))) in (inner.y..inner.bottom()).zip(Section::ALL.iter().enumerate().skip(first)) {
        let selected = i == app.side;
        let style = row_style(theme, selected, active, false);
        if selected && active {
            buf.set_style(Rect { y, height: 1, ..inner }, style);
        }
        put(buf, inner.x, y, 1, if selected { "▸" } else { " " }, style);
        put(buf, inner.x + 2, y, inner.width.saturating_sub(2), name, style);
    }
}
