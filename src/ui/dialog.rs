//! Los cuadros que se abren encima de lo demás.

use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Clear, Widget};

use super::content::wrap;
use super::{field, panel, put, row_style, scroll};
use crate::app::{App, Dialog};
use crate::keys::Action;

/// Dibuja el cuadro abierto y devuelve dónde va el cursor, si se escribe en él.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, dialog: &Dialog) -> Option<Position> {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    match dialog {
        Dialog::Help(offset) => help(area, buf, app, offset),
        Dialog::Name { input, rename, .. } => {
            let title = if rename.is_some() { "Cambiar el nombre" } else { "Nueva playlist" };
            let inner = popup(area, buf, app, (50, 1), title, "Enter: guardar · Esc: cancelar");
            return Some(field(Rect { x: inner.x + 1, width: inner.width - 2, ..inner }, buf, theme, input));
        }
        Dialog::Pick { track, selected, offset } => {
            let playlists = app.library.playlists();
            let rows = playlists.len() + 1;
            let hint = format!("{}: elegir · {}: cancelar", key(Action::Select), key(Action::Back));
            let title = format!("Guardar «{}» en", track.title);
            let inner = popup(area, buf, app, (50, rows.min(12) as u16), &title, &hint);
            let first = scroll(offset, *selected, inner.height as usize, rows);
            for (y, i) in (inner.y..inner.bottom()).zip(first..rows) {
                let style = row_style(theme, i == *selected, true, false);
                buf.set_style(Rect { y, height: 1, ..inner }, style);
                let name = i.checked_sub(1).map_or(NEW, |i| &playlists[i].name);
                put(buf, inner.x + 1, y, inner.width - 2, name, style);
            }
        }
        Dialog::Delete { id, songs } => {
            let hint = format!("{}: borrar · {}: cancelar", key(Action::Select), key(Action::Back));
            let name = app.library.playlist(*id).map_or("", |p| &p.name);
            let what = match songs {
                0 => "Está vacía.".to_owned(),
                1 => "Tiene 1 canción.".to_owned(),
                n => format!("Tiene {n} canciones."),
            };
            let inner = popup(area, buf, app, (50, 3), "Borrar playlist", &hint);
            let text = format!("¿Borrar «{name}»? {what} No se puede deshacer.");
            for (y, line) in (inner.y..inner.bottom()).zip(wrap(&text, inner.width as usize - 2)) {
                put(buf, inner.x + 1, y, inner.width - 2, line, Style::new().fg(theme.text));
            }
        }
    }
    None
}

/// La fila que crea una playlist.
pub const NEW: &str = "+ Nueva playlist";

/// Un cuadro centrado para `width`×`height` celdas de contenido, si caben. Devuelve el interior.
fn popup(area: Rect, buf: &mut Buffer, app: &App, (width, height): (u16, u16), title: &str, hint: &str) -> Rect {
    let theme = &app.config.theme;
    let (width, height) = (area.width.min(width + 2), area.height.min(height + 2));
    let area = Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height };
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(theme.background));
    let inner = panel(area, buf, theme, "", true);
    put(buf, area.x + 2, area.y, area.width - 4, &format!(" {title} "), theme.strong());
    put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {hint} "), theme.accent());
    inner
}

/// La lista sale de las teclas configuradas, no de un texto fijo.
fn help(area: Rect, buf: &mut Buffer, app: &App, offset: &Cell<usize>) {
    let theme = &app.config.theme;
    let keys = &app.config.keys;
    let rows = Action::ALL.len();
    let close = format!("{}: cerrar", keys.label(Action::Back));
    let hint = if area.height < rows as u16 + 2 { format!("↑↓: ver más · {close}") } else { close };
    let inner = popup(area, buf, app, (62, rows as u16), "Ayuda", &hint);
    offset.set(offset.get().min(rows.saturating_sub(inner.height as usize)));
    for (y, (action, _, text)) in (inner.y..inner.bottom()).zip(&Action::ALL[offset.get()..]) {
        put(buf, inner.x + 1, y, 14, &keys.label(*action), theme.accent());
        put(buf, inner.x + 16, y, inner.width.saturating_sub(16), text, Style::new().fg(theme.text));
    }
}
