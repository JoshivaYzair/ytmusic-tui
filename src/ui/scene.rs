//! El dibujo que se mueve detrás: ocupa las celdas que ha dejado libres lo demás.

use std::time::Duration;

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use crate::app::{App, Moving};
use crate::art::Live;
use crate::image::Picture;
use crate::scene::{Ink, Moment};
use crate::shades::mix;

/// Los pasos que hay entre el color del fondo y el del dibujo: tantos que no se distinguen. Con más, cambiarían
/// más celdas de un fotograma a otro para nada.
const STEPS: f32 = 32.0;

/// Lo que menos se ve si no se sabe qué hay detrás.
const FAINT: f32 = 0.3;

/// Un dibujo en un momento.
pub enum View<'a> {
    Known(Moment<'a>),
    Own(Box<Live<'a>>),
}

impl<'a> View<'a> {
    /// `now` es lo que pueden usar las fórmulas.
    pub fn new(scene: &'a Moving, size: (u16, u16), app: &App, now: crate::art::Now<'a>) -> Self {
        match scene {
            Moving::Known(scene) => Self::Known(scene.at(size, now.time)),
            Moving::Own(art) => Self::Own(Box::new(art.at(size, app.speed_of(art), now))),
        }
    }

    fn ink(&mut self, x: u16, y: u16) -> Option<Ink> {
        match self {
            Self::Known(scene) => scene.at(x, y),
            Self::Own(live) => live.ink(x, y),
        }
    }
}

/// `back` es la imagen que hay detrás, si está hecha con caracteres.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, back: Option<&Picture>) {
    let Some(scene) = app.scene() else { return };
    if app.scene_moves() {
        match scene {
            Moving::Known(_) => app.flows(Duration::ZERO),
            Moving::Own(art) => app.flow_art(art, app.scene_time()),
        }
    }
    let bars = app.bars();
    let now = app.moment(app.scene_time(), &bars);
    let view = View::new(scene, (area.width, area.height), app, now);
    paint(area, buf, app, (back, ground(app)), view);
}

/// Pinta un dibujo en las celdas libres de una zona: las que dejan ver la imagen o, sin ella, el fondo.
pub fn paint(area: Rect, buf: &mut Buffer, app: &App, (back, ground): (Option<&Picture>, Color), mut view: View) {
    let (theme, strength) = (&app.config.theme, f32::from(app.config.scene.strength) / 100.0);
    let base = back.map(Picture::edge).or_else(|| app.shades.ground(theme.background));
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
            let Some(ink) = view.ink(x - area.x, y - area.y) else { continue };
            let (style, light) = (ink.color.unwrap_or_else(|| theme.scene.at(ink.tint)), ink.light * strength);
            // Detrás puede haber una imagen de la terminal, y ahí lo que casi no se ve es una mancha.
            if ground == Color::Reset && ink.light < FAINT {
                continue;
            }
            let ground = base.zip(style.fg.and_then(|color| app.shades.ink(color)));
            let style = match ground {
                Some((ground, color)) => {
                    // Atenuado ya está: si no, lo estaría dos veces.
                    let style = style.remove_modifier(Modifier::DIM);
                    style.fg(mix(ground, color, (light * STEPS).ceil() / STEPS))
                }
                // De la paleta de la terminal, que no se sabe cuáles son: solo se puede atenuar.
                None if light < 0.5 => style.add_modifier(Modifier::DIM),
                None => style,
            };
            buf[(x, y)].set_char(ink.symbol).set_style(style);
        }
    }
}

/// El color con el que se borra la pantalla antes de dibujar.
pub fn ground(app: &App) -> Color {
    if app.paints_ground() { app.config.theme.background } else { Color::Reset }
}
