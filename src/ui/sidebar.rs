use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::{panel, put, row_style, scroll};
use crate::app::{App, Focus, Section};

/// Las secciones y, debajo, las playlists propias. Si no caben los dos cuadros, van en uno.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let theme = &app.config.theme;
    let active = app.focus == Focus::Sidebar;
    let sections = Section::ALL.len();
    let playlists = app.library.playlists();
    let name = |i: usize| i.checked_sub(sections).map_or_else(|| Section::ALL[i].1, |i| &playlists[i].name);
    let list = |area: Rect, buf: &mut Buffer, title, rows: std::ops::Range<usize>, offset: &Cell<usize>| {
        let here = rows.contains(&app.side);
        let inner = panel(area, buf, app, title, active && here);
        let selected = if here { app.side - rows.start } else { 0 };
        let first = rows.start + scroll(offset, selected, inner.height as usize, rows.len());
        for (y, i) in (inner.y..inner.bottom()).zip(first..rows.end) {
            let selected = i == app.side;
            let style = row_style(theme, selected, active, false);
            if selected && active {
                buf.set_style(Rect { y, height: 1, ..inner }, style);
            }
            put(buf, inner.x, y, 2, if selected { &app.config.symbols.selected } else { " " }, style);
            put(buf, inner.x + 2, y, inner.width.saturating_sub(2), name(i), style);
        }
        inner
    };
    let split = sections as u16 + 2;
    let all = sections + playlists.len();
    if area.height < split + 3 {
        list(area, buf, "Library", 0..all, &app.side_offset);
        return;
    }
    list(Rect { height: split, ..area }, buf, "Library", 0..sections, &app.side_offset);
    let bottom = Rect { y: area.y + split, height: area.height - split, ..area };
    let inner = list(bottom, buf, "Playlists", sections..all, &app.lists_offset);
    if playlists.is_empty() {
        put(buf, inner.x + 2, inner.y, inner.width - 2, "Ninguna todavía", theme.dim());
    }
}
