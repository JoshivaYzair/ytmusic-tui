use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::{panel, put, row_style, scroll};
use crate::app::{App, Focus, Section};

/// Secciones arriba y playlists debajo, cada bloque con su marco. Si no hay altura para
/// los dos, una sola lista que se desplaza.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let sections = Section::ALL.len();
    let split = sections as u16 + 2;
    let total = sections + app.playlists().len();
    let on_playlist = app.side >= sections;
    if area.height >= split + 3 {
        let top = Rect { height: split, ..area };
        let bottom = Rect { y: area.y + split, height: area.height - split, ..area };
        list(top, buf, app, "Library", 0..sections, !on_playlist);
        list(bottom, buf, app, "Playlists", sections..total, on_playlist);
    } else {
        list(area, buf, app, "Library", 0..total, true);
    }
}

fn list(area: Rect, buf: &mut Buffer, app: &App, title: &str, range: std::ops::Range<usize>, has_selection: bool) {
    let theme = &app.config.theme;
    let active = has_selection && app.focus == Focus::Sidebar;
    let inner = panel(area, buf, theme, title, active);
    let height = inner.height as usize;
    let first = if has_selection { scroll(&app.side_offset, app.side - range.start, height, range.len()) } else { 0 };
    for (y, i) in (inner.y..inner.bottom()).zip(range.skip(first)) {
        let selected = i == app.side;
        let style = row_style(theme, selected, active, false);
        if selected && active {
            buf.set_style(Rect { y, height: 1, ..inner }, style);
        }
        let name = match Section::ALL.get(i) {
            Some((_, name)) => name,
            None => &*app.playlists()[i - Section::ALL.len()].title,
        };
        put(buf, inner.x, y, 1, if selected { "▸" } else { " " }, style);
        put(buf, inner.x + 2, y, inner.width.saturating_sub(2), name, style);
    }
}
