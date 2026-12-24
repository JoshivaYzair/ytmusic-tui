//! El cuadro para cambiar las teclas.

use std::borrow::Cow;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::content::wrap;
use super::dialog::{list, popup, tabs};
use super::put;
use crate::app::{App, KEY_GROUPS, KeyRow, Keyboard, Wait, Wanted};
use crate::keys::Taken;

const WIDTH: u16 = 72;

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, keyboard: &Keyboard) {
    let keys = &app.config.keys;
    let rows = app.key_rows(keyboard.group);
    let is_own = KEY_GROUPS[keyboard.group].1.is_empty();
    let hint = match &keyboard.wait {
        Some(Wait { taken: None, .. }) => "Esc: dejarlo como está",
        Some(_) => "Enter: quitársela · Esc: probar otra",
        None if is_own => "Enter: elegir · Supr: quitar el atajo · Tab: más",
        None => "Enter: cambiarla · +: otra más · Supr: la de siempre · Tab: más",
    };
    // Todos miden lo mismo: al pasar de uno a otro no cambia de tamaño.
    let most = KEY_GROUPS.iter().map(|(_, all)| all.len()).max().unwrap_or(0) as u16;
    let inner = popup(area, buf, app, (WIDTH, most + 2), "Teclas", hint);
    tabs(inner, buf, app, keyboard.group, KEY_GROUPS.iter().map(|(name, _)| *name));
    let under = 2.min(inner.height);
    let inner = Rect { y: inner.y + under, height: inner.height - under, ..inner };
    if let Some(wait) = &keyboard.wait {
        return ask(inner, buf, app, wait);
    }
    list(inner, buf, app, (keyboard.selected, &keyboard.offset, rows.len()), |i| match rows[i] {
        KeyRow::Action(action) => {
            let all: Vec<String> = keys.of(action).map(|key| key.label()).collect();
            let all = if all.is_empty() { "sin tecla".into() } else { all.join("  ") };
            // Las que ha cambiado la persona se distinguen.
            let mark = if keys.is_own(action) { "• " } else { "" };
            (action.help().into(), format!("{mark}{all}").into())
        }
        KeyRow::Order(at) => {
            let (key, order) = &keys.orders()[at];
            (Cow::from(&**order), key.label().into())
        }
        KeyRow::NewOrder => ("Una tecla para dar una orden…".into(), "".into()),
        KeyRow::Reset => ("Dejar todas las teclas como venían…".into(), "".into()),
    });
}

/// Lo que se está esperando, en lugar de la lista.
fn ask(area: Rect, buf: &mut Buffer, app: &App, wait: &Wait) {
    let theme = &app.config.theme;
    let keys = &app.config.keys;
    let (first, second): (String, Cow<str>) = match (&wait.taken, wait.what) {
        (Some((key, taken)), _) => {
            let what = match taken {
                Taken::Action(action) => action.help(),
                Taken::Order(at) => &keys.orders()[*at].1,
            };
            (format!("{} ya es para: {what}", key.label()), "¿Se la quitas?".into())
        }
        (None, Wanted::Action { action, also }) => {
            let what = if also { "Pulsa otra tecla más para:" } else { "Pulsa la tecla nueva para:" };
            (what.into(), action.help().into())
        }
        (None, Wanted::Order) => ("Pulsa la tecla que va a dar la orden.".into(), "Después escribes la orden.".into()),
    };
    let note = "Puede llevar Ctrl, Alt o Mayús. Si al pulsarla no pasa nada, se la queda la terminal.";
    let width = usize::from(area.width.saturating_sub(4));
    let note = if wait.taken.is_some() { "" } else { note };
    let lines: Vec<(&str, _)> = wrap(&first, width)
        .map(|line| (line, theme.text()))
        .chain(wrap(&second, width).map(|line| (line, theme.title(true))))
        .chain([("", theme.text())])
        .chain(wrap(note, width).map(|line| (line, theme.dim())))
        .collect();
    let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
    for (y, (line, style)) in (top..area.bottom()).zip(lines) {
        let used = (line.width() as u16).min(area.width);
        put(buf, area.x + (area.width - used) / 2, y, used, line, style);
    }
}
