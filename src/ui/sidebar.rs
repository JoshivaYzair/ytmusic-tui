//! Las entradas de Library y tus playlists: en una lista, seguidas en una línea, en botones o solo con iconos.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use unicode_width::UnicodeWidthStr;

use super::{Hit, fill, put, row_style, scroll};
use crate::app::{App, Focus};
use crate::design::map::What;
use crate::design::{Align, Skin};
use crate::layout::{Icons, Shape};
use crate::sections;

/// Lo que se separan los botones y las entradas de una línea, si cabe.
const GAPS: [u16; 3] = [2, 1, 0];

/// Si las entradas van seguidas y no una debajo de otra.
pub fn flows(skin: &Skin) -> bool {
    matches!(skin.shape(), Some(Shape::Nav | Shape::Buttons | Shape::Icons))
}

/// El título si no se pide otro: sin marco, lo que va en una línea no lleva ninguno, y los iconos no le dejan sitio.
pub fn usual_title(skin: &Skin, title: &'static str) -> &'static str {
    if flows(skin) && (skin.is_bare() || skin.shape() == Some(Shape::Icons)) { "" } else { title }
}

/// Las filas del menú que van en un cuadro. `Sidebar` son todas.
fn entries(app: &App, what: What) -> Vec<usize> {
    let own = sections::OWN..sections::OWN + app.library.playlists().len();
    let library = app.config.sections.items.iter().copied().filter(|_| what != What::Playlists);
    library.chain(own.filter(|_| what != What::Sections)).collect()
}

/// El icono y el nombre de una fila.
fn label<'a>(app: &'a App, skin: &Skin, entry: usize) -> (&'a str, &'a str) {
    let config = &app.config.sections;
    // Solo con iconos, alguno tiene que haber.
    let icons = match (skin.shape(), skin.icons) {
        (Some(Shape::Icons), Icons::None) => Icons::Simple,
        (_, icons) => icons,
    };
    match entry.checked_sub(sections::OWN) {
        None => (config.icon(entry, icons), config.name(entry)),
        Some(at) => (config.icon(sections::OWN, icons), &app.library.playlists()[at].name),
    }
}

/// Un cuadro del menú.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin, what: What) {
    let active = app.focus == Focus::Sidebar;
    let rows = entries(app, what);
    let here = rows.contains(&app.side);
    let title = if what == What::Playlists { "Playlists" } else { "Library" };
    let inner = skin.panel(area, buf, app, usual_title(skin, title), active && here);
    app.touch(area, Hit::Panel(Focus::Sidebar));
    let offset = if what == What::Playlists { &app.lists_offset } else { &app.side_offset };
    let selected = rows.iter().position(|row| *row == app.side);
    if inner.is_empty() {
        return;
    }
    if rows.is_empty() {
        let theme = skin.theme(&app.config.theme);
        put(buf, inner.x + 2, inner.y, inner.width.saturating_sub(2), "Ninguna todavía", theme.dim());
    } else if flows(skin) && what != What::Sidebar {
        flow(inner, buf, app, skin, &rows, active);
    } else {
        let first = scroll(offset, selected.unwrap_or(0), inner.height.into(), rows.len());
        list(inner, buf, app, skin, &rows[first..], active);
    }
}

/// Una debajo de otra.
fn list(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin, rows: &[usize], active: bool) {
    let theme = skin.theme(&app.config.theme);
    let all = rows.iter().take(area.height.into());
    let wide = all.clone().map(|row| label(app, skin, *row).0.width() as u16).max().unwrap_or(0);
    for (y, row) in (area.y..area.bottom()).zip(all) {
        let selected = *row == app.side;
        let style = row_style(theme, selected, active, false);
        let line = Rect { y, height: 1, ..area };
        if selected && active {
            fill(line, buf, style);
        }
        let (icon, name) = label(app, skin, *row);
        put(buf, area.x, y, 2.min(area.width), if selected { &app.config.symbols.selected } else { " " }, style);
        let mut x = area.x + 2;
        if wide > 0 {
            let style = if selected { style } else { theme.accent() };
            put(buf, x, y, wide.min(area.right().saturating_sub(x)), icon, style);
            x += wide + 1;
        }
        let room = area.right().saturating_sub(x);
        // Hacia el centro o la derecha, sin contar la marca.
        let before = skin.align.unwrap_or_default().before(room.saturating_sub(name.width() as u16));
        put(buf, x + before, y, room - before, name, style);
        app.touch(line, Hit::Side(*row));
    }
}

/// Lo que ocupa cada una en una línea: un hueco a cada lado, el icono y el nombre.
fn width_of(skin: &Skin, icon: &str, name: &str) -> u16 {
    let icon = icon.width() as u16;
    if skin.shape() == Some(Shape::Icons) {
        // Todas igual de anchas: en una columna quedan una debajo de otra.
        return icon.max(2) + 2;
    }
    let edge = if skin.shape() == Some(Shape::Buttons) && !skin.plain_buttons() { 4 } else { 2 };
    edge + name.width() as u16 + if icon > 0 { icon + 1 } else { 0 }
}

impl Skin {
    /// Si los botones van sin marco.
    fn plain_buttons(&self) -> bool {
        self.borders.as_ref().is_some_and(|borders| borders.name == "none")
    }

    /// Las filas de cada línea de entradas.
    fn tall(&self) -> u16 {
        if self.shape() == Some(Shape::Buttons) && !self.plain_buttons() { 3 } else { 1 }
    }
}

/// Dónde va cada una: su puesto a lo ancho, su línea y lo que mide. Se juntan antes de pasar a otra línea.
fn places(widths: &[u16], room: u16, align: Align) -> Vec<(u16, u16, u16)> {
    let room = room.max(1);
    let all: usize = widths.iter().copied().map(usize::from).sum();
    let fits = |gap: &u16| all + usize::from(*gap) * widths.len().saturating_sub(1) <= room.into();
    let gap = GAPS.into_iter().find(fits).unwrap_or(1);
    let mut lines: Vec<Vec<(u16, u16)>> = vec![Vec::new()];
    let mut x = 0;
    for width in widths {
        let width = (*width).min(room);
        if x + width > room {
            lines.push(Vec::new());
            x = 0;
        }
        lines.last_mut().expect("hay una").push((x, width));
        x += width + gap;
    }
    let mut all = Vec::new();
    for (line, places) in (0..).zip(lines) {
        let used = places.last().map_or(0, |(x, width)| x + width);
        let before = align.before(room - used);
        all.extend(places.into_iter().map(|(x, width)| (x + before, line, width)));
    }
    all
}

fn flow_places(app: &App, skin: &Skin, rows: &[usize], room: u16) -> Vec<(u16, u16, u16)> {
    let widths: Vec<u16> = rows
        .iter()
        .map(|row| {
            let (icon, name) = label(app, skin, *row);
            width_of(skin, icon, name)
        })
        .collect();
    places(&widths, room, skin.align.unwrap_or_default())
}

/// Las filas que hacen falta para verlas todas en `width` celdas.
pub fn flow_height(skin: &Skin, width: u16, app: &App) -> u16 {
    let rows = entries(app, skin.what);
    let lines = flow_places(app, skin, &rows, width).last().map_or(1, |(_, line, _)| line + 1);
    lines * skin.tall()
}

/// Seguidas. Si no caben todas las líneas, se ve la de la elegida.
fn flow(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin, rows: &[usize], active: bool) {
    let theme = skin.theme(&app.config.theme);
    let all = flow_places(app, skin, rows, area.width);
    let tall = skin.tall();
    let fit = (area.height / tall).max(1);
    let last = all.last().map_or(0, |(_, line, _)| *line);
    let at = rows.iter().position(|row| *row == app.side).map_or(0, |at| all[at].1);
    let first = at.saturating_sub(fit - 1).min((last + 1).saturating_sub(fit));
    for (row, (x, line, width)) in rows.iter().zip(all) {
        let Some(line) = line.checked_sub(first).filter(|line| *line < fit) else { continue };
        let place = Rect { x: area.x + x, y: area.y + line * tall, width, height: tall }.intersection(area);
        if place.is_empty() {
            continue;
        }
        let selected = *row == app.side;
        let style = row_style(theme, selected, active, false);
        let (icon, name) = label(app, skin, *row);
        let mut text = Rect { x: place.x + 1, width: place.width.saturating_sub(2), height: 1, ..place };
        if selected && active && place.height < 3 {
            fill(place, buf, style);
        }
        if place.height == 3 {
            let global = &app.config.layout.borders;
            let borders = skin.borders.as_ref().unwrap_or(global);
            let set = if borders.name == "none" { border::ROUNDED } else { borders.set() };
            let edge = if selected { theme.strong() } else { theme.border };
            outline(place, buf, set, edge);
            text = Rect { x: place.x + 1, y: place.y + 1, width: place.width.saturating_sub(2), height: 1 };
            if selected && active {
                fill(text, buf, style);
            }
            text = Rect { x: text.x + 1, width: text.width.saturating_sub(2), ..text };
        }
        // La abierta se distingue también sin el foco.
        let style = if selected && !active { style.add_modifier(Modifier::UNDERLINED) } else { style };
        let icon_style = if selected { style } else { theme.accent() };
        let wide = icon.width() as u16;
        if skin.shape() == Some(Shape::Icons) {
            put(buf, text.x, text.y, text.width, icon, icon_style);
        } else {
            let mut x = text.x;
            if wide > 0 {
                put(buf, x, text.y, wide.min(text.width), icon, icon_style.remove_modifier(Modifier::UNDERLINED));
                x += wide + 1;
            }
            put(buf, x, text.y, text.right().saturating_sub(x), name, style);
        }
        app.touch(place, Hit::Side(*row));
    }
}

/// El marco de un botón de tres filas.
fn outline(area: Rect, buf: &mut Buffer, set: border::Set, style: Style) {
    let (right, bottom) = (area.right() - 1, area.bottom() - 1);
    for (y, [left, line, end]) in [
        (area.y, [set.top_left, set.horizontal_top, set.top_right]),
        (area.y + 1, [set.vertical_left, " ", set.vertical_right]),
        (bottom, [set.bottom_left, set.horizontal_bottom, set.bottom_right]),
    ] {
        for x in area.x..=right {
            let symbol = if x == area.x {
                left
            } else if x == right {
                end
            } else {
                line
            };
            buf[(x, y)].set_symbol(symbol).set_style(style);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gets_tighter_before_becoming_two() {
        let one =
            |room| places(&[6, 6, 6], room, Align::Left).iter().map(|(x, line, _)| (*x, *line)).collect::<Vec<_>>();
        assert_eq!(one(40), [(0, 0), (8, 0), (16, 0)]);
        assert_eq!(one(20), [(0, 0), (7, 0), (14, 0)]);
        assert_eq!(one(18), [(0, 0), (6, 0), (12, 0)]);
        assert_eq!(one(17), [(0, 0), (7, 0), (0, 1)]);
        // En una columna estrecha, una debajo de otra, sin salirse.
        assert_eq!(places(&[6, 6], 4, Align::Left), [(0, 0, 4), (0, 1, 4)]);
        assert_eq!(places(&[6, 6], 9, Align::Right), [(3, 0, 6), (3, 1, 6)]);
    }
}
