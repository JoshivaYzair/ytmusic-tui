//! El dibujo que se mueve detrás: ocupa las celdas que ha dejado libres lo demás.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::app::App;
use crate::image::{Picture, Rgb};

/// Los pasos de luz que se distinguen. Con menos, cambian menos celdas de un fotograma a otro.
const STEPS: f32 = 6.0;

/// `back` es la imagen que hay detrás, si está hecha con caracteres.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, back: Option<&Picture>) {
    let Some(scene) = app.scene() else { return };
    let options = &app.config.scene;
    let (theme, strength) = (&app.config.theme, f32::from(options.strength) / 100.0);
    let time = app.scene_time();
    let ground = ground(app);
    let base = match (back, theme.background) {
        (Some(back), _) => Some(back.edge()),
        (None, Color::Rgb(r, g, b)) => Some([r, g, b]),
        _ => None,
    };
    let is_free = |x: u16, y: u16, cell: &Cell| match back {
        Some(back) => back.is_at(x - area.x, y - area.y, cell),
        None => cell.symbol() == " " && cell.bg == ground && !cell.modifier.contains(Modifier::REVERSED),
    };
    for y in area.y..area.bottom() {
        // Junto a un texto queda un hueco, para que se lea bien.
        let mut before = true;
        for x in area.x..area.right() {
            let free = is_free(x, y, &buf[(x, y)]);
            let after = x + 1 == area.right() || is_free(x + 1, y, &buf[(x + 1, y)]);
            let shown = before && free && after;
            before = free;
            if !shown {
                continue;
            }
            let Some(ink) = scene.at((x - area.x, y - area.y), (area.width, area.height), time, options.fps) else {
                continue;
            };
            let light = (ink.light * STEPS).ceil() / STEPS;
            let style = faded(theme.scene.at(ink.tint), light * strength, base);
            buf[(x, y)].set_char(ink.symbol).set_style(style);
        }
    }
}

/// El color con el que se borra la pantalla antes de dibujar.
pub fn ground(app: &App) -> Color {
    if app.paints_ground() { app.config.theme.background } else { Color::Reset }
}

/// Un color más cerca del fondo. Si alguno es de la paleta de la terminal, que no se sabe cuál es, solo se
/// puede atenuar.
fn faded(style: Style, light: f32, base: Option<Rgb>) -> Style {
    match (style.fg, base) {
        (Some(Color::Rgb(r, g, b)), Some(base)) => {
            let mix = |ink: u8, base: u8| (f32::from(base) + (f32::from(ink) - f32::from(base)) * light).round() as u8;
            style.fg(Color::Rgb(mix(r, base[0]), mix(g, base[1]), mix(b, base[2])))
        }
        _ if light < 0.5 => style.add_modifier(Modifier::DIM),
        _ => style,
    }
}
