//! El dibujo que se mueve detrás: ocupa las celdas que ha dejado libres lo demás.

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::app::{App, Moving};
use crate::art::Live;
use crate::image::{Picture, Rgb};
use crate::scene::{Ink, Scene};

/// Los pasos de luz que se distinguen. Con menos, cambian menos celdas de un fotograma a otro.
const STEPS: f32 = 6.0;

/// Un dibujo en un momento.
pub enum View<'a> {
    Known(&'a Scene, f32),
    Own(Box<Live<'a>>),
}

impl<'a> View<'a> {
    /// `fps` son los cuadros por segundo de los que los tienen, y `now` lo que pueden usar las fórmulas.
    pub fn new(scene: &'a Moving, size: (u16, u16), fps: u32, now: crate::art::Now<'a>) -> Self {
        match scene {
            Moving::Known(scene) => Self::Known(scene, now.time),
            Moving::Own(art) => Self::Own(Box::new(art.at(size, art.fps.unwrap_or(fps), now))),
        }
    }

    fn ink(&mut self, x: u16, y: u16, size: (u16, u16)) -> Option<Ink> {
        match self {
            Self::Known(scene, time) => scene.at((x, y), size, *time),
            Self::Own(live) => live.ink(x, y),
        }
    }
}

/// `back` es la imagen que hay detrás, si está hecha con caracteres.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, back: Option<&Picture>) {
    let Some(scene) = app.scene() else { return };
    let bars = app.bars();
    let now = app.moment(app.scene_time(), &bars);
    let view = View::new(scene, (area.width, area.height), app.config.scene.fps, now);
    paint(area, buf, app, (back, ground(app)), view);
}

/// Pinta un dibujo en las celdas libres de una zona: las que dejan ver la imagen o, sin ella, el fondo.
pub fn paint(area: Rect, buf: &mut Buffer, app: &App, (back, ground): (Option<&Picture>, Color), mut view: View) {
    let (theme, strength) = (&app.config.theme, f32::from(app.config.scene.strength) / 100.0);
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
            let Some(ink) = view.ink(x - area.x, y - area.y, (area.width, area.height)) else { continue };
            let light = (ink.light * STEPS).ceil() / STEPS;
            let style = faded(ink.color.unwrap_or_else(|| theme.scene.at(ink.tint)), light * strength, base);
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
