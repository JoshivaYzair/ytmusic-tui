//! El buscador: la línea en la que se escribe, en el centro o en su barra, y lo que se propone.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Clear, Widget};
use unicode_width::UnicodeWidthStr;

use super::content::wrap;
use super::dialog::{modal, touch_hint};
use super::glow::Look;
use super::{Hit, field, fill, framed, put, scene, scroll};
use crate::app::{App, Palette};
use crate::shades::mix;
use crate::sixel::UNDER;

/// Filas de la explicación de una orden, como mucho.
const MAX_HELP: usize = 4;

/// Dibuja el buscador y devuelve dónde va el cursor.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, palette: &Palette) -> Position {
    let (theme, options) = (&app.config.theme, &app.config.search);
    let width = (options.width + 2).min(area.width.saturating_sub(4));
    let inside = width - 4;
    let help = Help::new(app, palette, inside);
    // El sitio se calcula con todas las filas que caben: la línea en la que se escribe no salta.
    let most = options.rows.min(area.height.saturating_sub(6));
    let y = area.y + (area.height - most - 4) / 2;
    let below = area.bottom() - y;
    // Lo que se explica no le quita el sitio a todas las filas.
    let helped = help.height(palette).min((below - 4).saturating_sub(3));
    let rows = (palette.rows.len() as u16).min(most).min(below - 4 - helped);
    let has_more = rows + helped > 0;
    let height = 3 + u16::from(has_more) + rows + helped;
    let area = Rect { x: area.x + (area.width - width) / 2, y, width, height };
    let (inner, borders) = open(area, buf, app);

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
    offers(Rect { y: inner.y + 2, height: rows + helped, ..inner }, buf, app, palette, (rows, &help, borders));
    hint(area, buf, app, palette, rows);
    cursor
}

/// Lo que se propone cuando se escribe en `typed`, la parte de la barra `bar` que es para eso: un cuadro pegado a
/// ella, si hay algo.
pub fn below(bar: Rect, typed: Rect, buf: &mut Buffer, app: &App, palette: &Palette) {
    let screen = buf.area;
    let width = (app.config.search.width + 2).min(bar.width);
    let help = Help::new(app, palette, width.saturating_sub(4));
    // Con la barra abajo, se abre hacia arriba.
    let under = screen.bottom() - bar.bottom();
    let over = bar.y - screen.y;
    let room = under.max(over);
    let helped = help.height(palette).min(room.saturating_sub(5));
    let rows = (palette.rows.len() as u16).min(app.config.search.rows).min(room.saturating_sub(2 + helped));
    if rows + helped == 0 {
        // Fuera de la barra, un clic la cierra.
        modal(app, screen, typed);
        return;
    }
    let height = rows + helped + 2;
    let y = if under >= over { bar.bottom() } else { bar.y - height };
    let area = Rect { x: bar.x, y, width, height };
    let (inner, borders) = open(area, buf, app);
    app.touch(typed, Hit::Nothing);
    offers(inner, buf, app, palette, (rows, &help, borders));
    hint(area, buf, app, palette, rows);
}

/// La explicación de lo que se escribe. Lo que ha salido mal ocupa su sitio.
struct Help<'a> {
    lines: Vec<&'a str>,
    ink: Style,
}

impl<'a> Help<'a> {
    fn new(app: &'a App, palette: &'a Palette, width: u16) -> Self {
        let (text, ink) = match &app.notice {
            Some(notice) => (notice, app.config.theme.notice),
            None => (&palette.help, app.config.theme.dim()),
        };
        Self { lines: wrap(text, width.into()).take(MAX_HELP).collect(), ink }
    }

    /// Lo que ocupa, con la línea que lo separa de las filas.
    fn height(&self, palette: &Palette) -> u16 {
        let lines = self.lines.len() as u16;
        if lines == 0 { 0 } else { lines + u16::from(!palette.rows.is_empty()) }
    }
}

/// Un cuadro vacío, y sus bordes.
fn open<'a>(area: Rect, buf: &mut Buffer, app: &'a App) -> (Rect, border::Set<'a>) {
    app.dialog_area.set(area);
    modal(app, buf.area, area);
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(app.config.theme.background));
    let borders = &app.config.layout.borders;
    let borders = if borders.name == "none" { border::ROUNDED } else { borders.set() };
    (framed(area, buf, app, &app.config.theme, borders, true), borders)
}

/// Las filas que se proponen y, debajo, la explicación.
fn offers(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    palette: &Palette,
    (rows, help, borders): (u16, &Help, border::Set),
) {
    let theme = &app.config.theme;
    let list = Rect { height: rows, ..area };
    let first = scroll(&palette.offset, palette.selected, rows.into(), palette.rows.len());
    for (y, i) in (list.y..list.bottom()).zip(first..palette.rows.len()) {
        let (row, selected) = (&palette.rows[i], i == palette.selected);
        let (style, dim) = if selected { (theme.selected, theme.selected) } else { (theme.text(), theme.dim()) };
        let line = Rect { y, height: 1, ..list };
        fill(line, buf, style);
        app.touch(line, Hit::Item(i));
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
    if y < area.bottom() && rows > 0 {
        rule(area, y, buf, app, borders);
        y += 1;
    }
    for (y, line) in (y..area.bottom()).zip(&help.lines) {
        put(buf, area.x + 1, y, area.width - 2, line, help.ink);
    }
}

/// Las teclas, en el borde de abajo.
fn hint(area: Rect, buf: &mut Buffer, app: &App, palette: &Palette, rows: u16) {
    let mut hint = String::from("Enter: elegir · Tab: completar · Esc: cerrar");
    if rows < palette.rows.len() as u16 {
        hint = format!("↑↓: {} · {hint}", palette.rows.len());
    }
    let (y, width) = (area.bottom() - 1, area.width - 4);
    put(buf, area.x + 2, y, width, &format!(" {hint} "), app.config.theme.notice);
    touch_hint(app, Rect { x: area.x + 3, y, width, height: 1 }, &hint);
}

/// Una línea de lado a lado del cuadro.
fn rule(inner: Rect, y: u16, buf: &mut Buffer, app: &App, borders: border::Set) {
    for x in inner.x..inner.right() {
        buf[(x, y)].set_symbol(borders.horizontal_top).set_style(app.config.theme.border);
    }
}

/// Apaga lo que queda detrás, para que el cuadro destaque; a la parte `share` del camino, si se está apagando. Las
/// imágenes se quedan como están.
pub fn dim(area: Rect, buf: &mut Buffer, app: &App, share: f32) {
    let (ground, dim) = (scene::ground(app), app.config.theme.dim());
    let known = Look::new(dim, ground).colors(&app.shades).filter(|_| share < 1.0);
    let behind = app.background().is_some();
    for at in area.positions() {
        let cell = &mut buf[at];
        let was = known.and_then(|to| Some((Look::of(cell).colors(&app.shades)?, to)));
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
        if let Some(([ink, back], to)) = was {
            cell.modifier.remove(Modifier::DIM);
            cell.set_fg(mix(ink, to[0], share));
            if marked && !behind {
                cell.set_bg(mix(back, to[1], share));
            }
        }
    }
}

/// Si es parte de una imagen hecha con caracteres: sus colores son puntos.
fn is_picture(cell: &Cell, ground: Color) -> bool {
    let quarters = cell.symbol().chars().all(|c| ('▀'..='▟').contains(&c));
    quarters && cell.bg != ground && matches!((cell.fg, cell.bg), (Color::Rgb(..), Color::Rgb(..)))
}
