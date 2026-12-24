use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use super::skin::Skin;
use super::{Hit, cover_in, fill, put, row_style, scroll, split_y};
use crate::app::{App, Dialog, Focus, Section};
use crate::keys::Action;

/// Filas de la portada más pequeña que se enseña.
const MIN_COVER: u16 = 4;

/// Lo que va en un cuadro del menú.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lists {
    All,
    Sections,
    Playlists,
}

/// Las secciones y, debajo, las playlists propias y, si `cover`, la portada de lo que suena. Si no caben los
/// dos cuadros de listas, van en uno.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, skin: Skin, cover: bool) {
    let split = Section::ALL.len() as u16 + 2;
    let mut area = area;
    if let Some(track) = app.player.track().filter(|_| cover && app.config.ui.show_covers) {
        let width = area.width.saturating_sub(2);
        let whole = if track.album.is_empty() { (width * 9 + 16) / 32 } else { width / 2 };
        let height = whole.min(area.height.saturating_sub(split + 2));
        if height >= MIN_COVER {
            let below;
            (area, below) = split_y(area, area.height - height - 2);
            let inner = skin.untitled().panel(below, buf, app, "", false);
            app.touch(inner, Hit::Do(Action::FullCover));
            // Si ya se ve en grande, está encima de esta.
            if !matches!(app.dialog, Some(Dialog::Cover)) {
                cover_in(inner, buf, app);
            }
        }
    }
    if area.height < split + 3 {
        return list(area, buf, app, skin, Lists::All);
    }
    let (top, bottom) = split_y(area, split);
    list(top, buf, app, skin, Lists::Sections);
    list(bottom, buf, app, skin.untitled(), Lists::Playlists);
}

/// Un cuadro con las secciones, las playlists o todo.
pub fn list(area: Rect, buf: &mut Buffer, app: &App, skin: Skin, lists: Lists) {
    let theme = &app.config.theme;
    let active = app.focus == Focus::Sidebar;
    let sections = Section::ALL.len();
    let playlists = app.library.playlists();
    let all = sections + playlists.len();
    let name = |i: usize| i.checked_sub(sections).map_or_else(|| Section::ALL[i].1, |i| &playlists[i].name);
    let (title, rows, offset) = match lists {
        Lists::All => ("Library", 0..all, &app.side_offset),
        Lists::Sections => ("Library", 0..sections, &app.side_offset),
        Lists::Playlists => ("Playlists", sections..all, &app.lists_offset),
    };
    let here = rows.contains(&app.side);
    let inner = skin.panel(area, buf, app, title, active && here);
    app.touch(area, Hit::Panel(Focus::Sidebar));
    let selected = if here { app.side - rows.start } else { 0 };
    let first = rows.start + scroll(offset, selected, inner.height as usize, rows.len());
    for (y, i) in (inner.y..inner.bottom()).zip(first..rows.end) {
        let selected = i == app.side;
        let style = row_style(theme, selected, active, false);
        let line = Rect { y, height: 1, ..inner };
        if selected && active {
            fill(line, buf, style);
        }
        put(buf, inner.x, y, 2, if selected { &app.config.symbols.selected } else { " " }, style);
        put(buf, inner.x + 2, y, inner.width.saturating_sub(2), name(i), style);
        app.touch(line, Hit::Side(i));
    }
    if lists == Lists::Playlists && playlists.is_empty() {
        put(buf, inner.x + 2, inner.y, inner.width.saturating_sub(2), "Ninguna todavía", theme.dim());
    }
}
