use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::{cover_at, fill, panel, put, row_style, scroll, split_y};
use crate::app::{App, Dialog, Focus, Section};

/// Filas de la portada más pequeña que se enseña.
const MIN_COVER: u16 = 4;

/// Las secciones y, debajo, las playlists propias y la portada de lo que suena. Si no caben los dos
/// cuadros de listas, van en uno.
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
                fill(Rect { y, height: 1, ..inner }, buf, style);
            }
            put(buf, inner.x, y, 2, if selected { &app.config.symbols.selected } else { " " }, style);
            put(buf, inner.x + 2, y, inner.width.saturating_sub(2), name(i), style);
        }
        inner
    };
    let split = sections as u16 + 2;
    let all = sections + playlists.len();
    let mut area = area;
    if let Some(track) = app.player.track().filter(|_| app.config.ui.show_covers) {
        let width = area.width.saturating_sub(2);
        let whole = if track.album.is_empty() { (width * 9 + 16) / 32 } else { width / 2 };
        let height = whole.min(area.height.saturating_sub(split + 2));
        if height >= MIN_COVER {
            let below;
            (area, below) = split_y(area, area.height - height - 2);
            cover(below, buf, app);
        }
    }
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

/// La portada, centrada en su cuadro.
fn cover(area: Rect, buf: &mut Buffer, app: &App) {
    let inner = panel(area, buf, app, "", false);
    if let Some(Dialog::Cover) = app.dialog {
        // Ya se ve en grande, encima de esta.
        return;
    }
    app.pictures.cover_room.set((inner.width, inner.height));
    if let Some(picture) = app.cover() {
        let (width, height) = (picture.width.min(inner.width), picture.height().min(inner.height));
        let (x, y) = (inner.x + (inner.width - width) / 2, inner.y + (inner.height - height) / 2);
        cover_at(Rect { x, y, width, height }, buf, app, picture);
    } else if app.pictures.no_cover.is_some() {
        put(buf, inner.x + 1, inner.y, inner.width - 2, "Sin portada", app.config.theme.dim());
    }
}
