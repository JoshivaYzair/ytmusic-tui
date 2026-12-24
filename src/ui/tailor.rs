//! El cuadro para cambiar una sección, que se aparta de ella para que se vea cómo va quedando, y el de las entradas de
//! Library.

use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

use super::dialog::{boxed, list, modal};
use super::put;
use crate::app::{App, Trait};
use crate::design::map::What;
use crate::keys::Action;
use crate::layout::Icons;
use crate::sections;

/// Lo que miden por dentro.
const WIDTH: u16 = 58;
/// Una muestra de un color.
const SAMPLE: u16 = 3;

pub fn section(area: Rect, buf: &mut Buffer, app: &App, what: What, selected: usize, offset: &Cell<usize>) {
    let rows = Trait::of(what);
    let key = |action| app.config.keys.label(action);
    let hint = format!("←→: cambiar · Supr: como venía · {}: siguiente", key(Action::SwitchPanel));
    let title = format!("Sección: {}", what.name());
    let inner = aside(area, buf, app, what, (WIDTH, rows.len() as u16), &title, &hint);
    // Los colores se ven también a la derecha.
    let names = Rect { width: inner.width.saturating_sub(SAMPLE + 1), ..inner };
    list(names, buf, app, (selected, offset, rows.len()), |i| {
        (rows[i].name(what).into(), app.trait_text(what, rows[i]).into())
    });
    for (y, part) in (inner.y..inner.bottom()).zip(&rows[offset.get().min(rows.len())..]) {
        if let Some(color) = app.trait_color(what, *part) {
            put(buf, names.right(), y, SAMPLE, "███", Style::new().fg(color));
        }
    }
}

pub fn entries(area: Rect, buf: &mut Buffer, app: &App, selected: usize, offset: &Cell<usize>) {
    let rows = app.entries();
    let key = |action| app.config.keys.label(action);
    let hint =
        format!("{}: verla o no · ←→: moverla · i: icono · {}: nombre", key(Action::Select), key(Action::Rename));
    let inner = aside(area, buf, app, What::Sections, (WIDTH, rows.len() as u16), "Entradas de Library", &hint);
    let config = &app.config.sections;
    let icons = match app.skin(What::Sections).icons {
        // Los que se verían.
        Icons::None => Icons::Simple,
        icons => icons,
    };
    list(inner, buf, app, (selected, offset, rows.len()), |i| {
        let (entry, shown) = rows[i];
        // Todos con el mismo ancho: los emojis ocupan dos celdas.
        let icon = config.icon(entry, icons);
        let icon = format!("{icon}{}", " ".repeat(2_usize.saturating_sub(icon.width())));
        if entry == sections::OWN {
            return (format!("  {icon} Tus playlists").into(), "solo su icono".into());
        }
        let name = config.name(entry);
        let usual = sections::ENTRIES[entry].1;
        let also = if name == usual { String::new() } else { format!(" ({usual})") };
        let mark = if shown { "✓" } else { " " };
        (format!("{mark} {icon} {name}{also}").into(), if shown { "se ve" } else { "no se ve" }.into())
    });
}

/// Un cuadro donde menos tape a una sección.
fn aside(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    what: What,
    (width, height): (u16, u16),
    title: &str,
    hint: &str,
) -> Rect {
    let size = (area.width.min(width + 2), area.height.min(height + 2));
    let spot = app.spots.borrow().iter().find(|(own, _)| *own == what).map(|(_, spot)| *spot);
    let place = place(area, size, spot.unwrap_or_default());
    modal(app, buf.area, place);
    boxed(place, buf, app, (width, height), title, hint)
}

/// Dónde poner un cuadro para que tape lo menos posible de `spot`; si da igual, lo más cerca del centro.
fn place(area: Rect, (width, height): (u16, u16), spot: Rect) -> Rect {
    let (free_x, free_y) = (area.width - width, area.height - height);
    let mut best = Rect { x: area.x + free_x / 2, y: area.y + free_y / 2, width, height };
    let covered = |place: Rect| if place.intersects(spot) { place.intersection(spot).area() } else { 0 };
    for (x, y) in [
        (free_x / 2, 0),
        (free_x / 2, free_y),
        (0, free_y / 2),
        (free_x, free_y / 2),
        (0, 0),
        (free_x, 0),
        (0, free_y),
        (free_x, free_y),
    ] {
        let place = Rect { x: area.x + x, y: area.y + y, width, height };
        if covered(place) < covered(best) {
            best = place;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_moves_away_from_what_is_being_changed() {
        let area = Rect::new(0, 0, 120, 40);
        let at = |spot| {
            let place = place(area, (54, 20), spot);
            (place.x, place.y, place.intersects(spot))
        };
        assert_eq!(at(Rect::default()), (33, 10, false));
        // Arriba, abajo, a un lado y al otro.
        assert_eq!(at(Rect::new(0, 0, 120, 15)), (33, 20, false));
        assert_eq!(at(Rect::new(0, 30, 120, 10)), (33, 10, false));
        assert_eq!(at(Rect::new(0, 0, 40, 40)), (66, 10, false));
        assert_eq!(at(Rect::new(80, 0, 40, 40)), (0, 10, false));
    }
}
