//! Los cuadros que se abren encima de lo demás.

use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Clear, Widget};

use super::content::wrap;
use super::{field, panel, put, row_style, scroll};
use crate::app::{App, Choice, Dialog, Naming, Playlist, Step};
use crate::keys::Action;
use crate::model::Menu;

/// Dibuja el cuadro abierto y devuelve dónde va el cursor, si se escribe en él.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, dialog: &Dialog) -> Option<Position> {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    match dialog {
        Dialog::Help(offset) => help(area, buf, app, offset),
        Dialog::Name { input, what, .. } => {
            let title = match what {
                Naming::New => "Nueva playlist",
                Naming::NewInAccount => "Nueva playlist en tu cuenta",
                Naming::Rename(_) => "Cambiar el nombre",
            };
            let inner = popup(area, buf, app, (50, 1), title, "Enter: guardar · Esc: cancelar");
            return Some(field(Rect { x: inner.x + 1, width: inner.width - 2, ..inner }, buf, theme, input));
        }
        Dialog::Pick { track, selected, offset } => {
            let choices = app.choices();
            let rows = choices.len();
            let hint = format!("{}: elegir · {}: cancelar", key(Action::Select), key(Action::Back));
            let title = format!("Guardar «{}» en", track.title);
            let inner = popup(area, buf, app, (50, rows.min(12) as u16), &title, &hint);
            let first = scroll(offset, *selected, inner.height as usize, rows);
            for (y, i) in (inner.y..inner.bottom()).zip(first..rows) {
                let style = row_style(theme, i == *selected, true, false);
                buf.set_style(Rect { y, height: 1, ..inner }, style);
                let (name, place) = match &choices[i] {
                    Choice::New => (Menu::NewPlaylist.label(), ""),
                    Choice::NewInAccount => (Menu::NewPlaylist.label(), ACCOUNT),
                    Choice::In(Playlist::Pc(id)) => (app.library.playlist(*id).map_or("", |p| &p.name), ""),
                    Choice::In(Playlist::Account(c)) => (&*c.title, ACCOUNT),
                };
                let place_width = place.len() as u16;
                put(buf, inner.x + 1, y, inner.width.saturating_sub(3 + place_width), name, style);
                put(buf, inner.right().saturating_sub(1 + place_width), y, place_width, place, style);
            }
        }
        Dialog::Confirm { title, question, accept, .. } => {
            let hint = format!("{}: {accept} · {}: cancelar", key(Action::Select), key(Action::Back));
            text(area, buf, app, 50, title, question, &hint, false);
        }
        Dialog::Connect(connect) => {
            let step = connect.step;
            let writes = step == Step::File;
            let line = text(area, buf, app, 72, "Conectar tu cuenta de YouTube", step.text(), step.hint(), writes);
            return writes.then(|| field(line, buf, theme, &connect.input));
        }
    }
    None
}

const ACCOUNT: &str = "En tu cuenta";

/// Un cuadro con un texto y, si `writes`, sitio para escribir debajo. Devuelve ese sitio.
#[expect(clippy::too_many_arguments)]
fn text(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    width: u16,
    title: &str,
    text: &str,
    hint: &str,
    writes: bool,
) -> Rect {
    let width = width.min(area.width.saturating_sub(2));
    let inside = width.saturating_sub(2) as usize;
    let lines = wrap(text, inside).count() as u16;
    let inner = popup(area, buf, app, (width, lines + if writes { 2 } else { 0 }), title, hint);
    for (y, line) in (inner.y..inner.bottom()).zip(wrap(text, inside)) {
        put(buf, inner.x + 1, y, inner.width - 2, line, Style::new().fg(app.config.theme.text));
    }
    Rect { x: inner.x + 1, y: inner.bottom() - 1, width: inner.width - 2, height: 1 }
}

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
