//! El buscador del centro: la línea en la que se escribe y, debajo, lo que se propone.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Clear, Widget};
use unicode_width::UnicodeWidthStr;

use super::content::wrap;
use super::{field, fill, framed, put, scene, scroll};
use crate::app::{App, Palette};
use crate::sixel::UNDER;

/// Filas de la explicación de una orden, como mucho.
const MAX_HELP: usize = 4;

/// Dibuja el buscador y devuelve dónde va el cursor.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, palette: &Palette) -> Position {
    let (theme, options) = (&app.config.theme, &app.config.search);
    if options.dim {
        dim(area, buf, app);
    }
    let width = (options.width + 2).min(area.width.saturating_sub(4));
    let inside = width - 4;
    // Lo que ha salido mal ocupa el sitio de la explicación.
    let (help, ink) = match &app.notice {
        Some(notice) => (notice, theme.notice),
        None => (&palette.help, theme.dim()),
    };
    let help: Vec<&str> = wrap(help, inside.into()).take(MAX_HELP).collect();
    // El sitio se calcula con todas las filas que caben: la línea en la que se escribe no salta.
    let most = options.rows.min(area.height.saturating_sub(6));
    let y = area.y + (area.height - most - 4) / 2;
    let below = area.bottom() - y;
    // Lo que se explica no le quita el sitio a todas las filas.
    let helped = if help.is_empty() { 0 } else { help.len() as u16 + u16::from(!palette.rows.is_empty()) };
    let helped = helped.min((below - 4).saturating_sub(3));
    let rows = (palette.rows.len() as u16).min(most).min(below - 4 - helped);
    let has_more = rows + helped > 0;
    let height = 3 + u16::from(has_more) + rows + helped;
    let area = Rect { x: area.x + (area.width - width) / 2, y, width, height };
    app.dialog_area.set(area);
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(theme.background));
    let borders = &app.config.layout.borders;
    let borders = if borders.name == "none" { border::ROUNDED } else { borders.set() };
    let inner = framed(area, buf, app, borders, "", true);

    let icon = &app.config.symbols.search;
    put(buf, inner.x + 1, inner.y, 2, icon, theme.accent());
    let line = Rect { x: inner.x + 4, y: inner.y, width: inner.width.saturating_sub(5), height: 1 };
    let cursor = field(line, buf, theme, &palette.input);
    if palette.input.text.is_empty() {
        put(buf, line.x, line.y, line.width, "Busca música, o escribe / para dar una orden", theme.dim());
    }
    if has_more {
        rule(inner, inner.y + 1, buf, app, borders);
    }

    let list = Rect { y: inner.y + 2, height: rows, ..inner };
    let first = scroll(&palette.offset, palette.selected, rows.into(), palette.rows.len());
    for (y, i) in (list.y..list.bottom()).zip(first..palette.rows.len()) {
        let (row, selected) = (&palette.rows[i], i == palette.selected);
        let (style, dim) = if selected { (theme.selected, theme.selected) } else { (theme.text(), theme.dim()) };
        fill(Rect { y, height: 1, ..list }, buf, style);
        let icon = row.icon.symbol(&app.config.symbols);
        put(buf, list.x + 1, y, 2, icon, if selected { style } else { theme.accent() });
        let right = if selected { format!("{} →", row.verb) } else { row.what.clone() };
        let room = list.width.saturating_sub(5);
        // Lo de la derecha cede el sitio, pero no todo.
        let need = (row.text.width() + 1) as u16;
        let width = (right.width() as u16).min(room.saturating_sub(need).max(room / 3));
        put(buf, list.right() - 1 - width, y, width, &right, dim);
        let room = room.saturating_sub(width + u16::from(width > 0));
        put(buf, list.x + 4, y, room, &row.text, style);
        let used = row.text.width() as u16;
        if !row.detail.is_empty() && used + 4 < room {
            put(buf, list.x + 4 + used, y, room - used, &format!(" — {}", row.detail), dim);
        }
    }

    let mut y = list.bottom();
    if helped > 0 && rows > 0 {
        rule(inner, y, buf, app, borders);
        y += 1;
    }
    for (y, line) in (y..inner.bottom()).zip(help) {
        put(buf, inner.x + 1, y, inner.width - 2, line, ink);
    }

    let mut hint = String::from("Enter: elegir · Tab: completar · Esc: cerrar");
    if rows < palette.rows.len() as u16 {
        hint = format!("↑↓: {} · {hint}", palette.rows.len());
    }
    put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {hint} "), theme.notice);
    cursor
}

/// Una línea de lado a lado del cuadro.
fn rule(inner: Rect, y: u16, buf: &mut Buffer, app: &App, borders: border::Set) {
    for x in inner.x..inner.right() {
        buf[(x, y)].set_symbol(borders.horizontal_top).set_style(app.config.theme.border);
    }
}

/// Apaga lo que queda detrás, para que el cuadro destaque. Las imágenes se quedan como están.
fn dim(area: Rect, buf: &mut Buffer, app: &App) {
    let (ground, dim) = (scene::ground(app), app.config.theme.dim());
    let behind = app.background().is_some();
    for at in area.positions() {
        let cell = &mut buf[at];
        let marked = cell.modifier.contains(Modifier::REVERSED) || cell.bg != ground;
        // Tocar las celdas de una imagen nítida la borraría.
        if cell.symbol() == UNDER || is_picture(cell, ground) {
            continue;
        }
        if behind {
            // Debajo de las letras está la imagen: solo cambian ellas, y no donde está la fila elegida.
            if cell.symbol() == " " || cell.modifier.contains(Modifier::REVERSED) {
                continue;
            }
        } else if marked {
            cell.modifier.remove(Modifier::REVERSED);
            cell.set_bg(ground);
        }
        cell.modifier.remove(Modifier::BOLD);
        cell.set_style(dim);
    }
}

/// Si es parte de una imagen hecha con caracteres: sus colores son puntos.
fn is_picture(cell: &Cell, ground: Color) -> bool {
    let quarters = cell.symbol().chars().all(|c| ('▀'..='▟').contains(&c));
    quarters && cell.bg != ground && matches!((cell.fg, cell.bg), (Color::Rgb(..), Color::Rgb(..)))
}
