//! Los colores que cambian poco a poco: la fila elegida que se va apagando al pasar a otra, el borde del panel
//! activo, la palabra que se canta…
//!
//! Nadie avisa de los cambios. En cada dibujo se compara el color de cada celda con el que tenía y, si es otro, se
//! acerca un poco en cada fotograma. Cuando llegan todos, no gasta nada.

use std::cell::Cell as Kept;
use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::app::App;
use crate::image::Rgb;
use crate::shades::Shades;
use crate::sixel::UNDER;

/// Los segundos en los que hace dos tercios del camino. Lo que se enciende tiene que verse ya; lo que se apaga
/// puede tardar algo más.
const ON: f32 = 0.025;
const OFF: f32 = 0.045;
/// Con menos diferencia que esta no se nota el salto, y lo que ya va despacio no se retrasa.
const SMALL: i32 = 40;
/// Más cerca que esto, ya ha llegado.
const THERE: i32 = 8;

#[derive(Debug, Default)]
pub struct Glow {
    area: Rect,
    spots: Vec<Spot>,
    last: Option<Instant>,
    /// Si algo está cambiando, y si ya cambiaba en el dibujo anterior.
    moving: bool,
    was_moving: bool,
    /// Lo que hay encima de lo demás, que lleva sus propios cambios.
    pub over: Rect,
}

/// Una celda.
#[derive(Debug, Clone, Copy, Default)]
struct Spot {
    look: Look,
    /// Los colores por los que va: el de la letra y el de detrás.
    now: [Rgb; 2],
    moving: bool,
    /// No tenía nada escrito: lo que se escriba se ve ya, sin aparecer poco a poco.
    blank: bool,
}

/// Lo que se quiere ver.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Look {
    ink: Color,
    back: Color,
    modifier: Modifier,
}

impl Look {
    /// Unas letras sobre un fondo.
    pub fn new(ink: Style, back: Color) -> Self {
        Self { ink: ink.fg.unwrap_or_default(), back, modifier: ink.add_modifier & Modifier::DIM }
    }

    pub fn of(cell: &Cell) -> Self {
        Self { ink: cell.fg, back: cell.bg, modifier: cell.modifier & (Modifier::REVERSED | Modifier::DIM) }
    }

    /// Si deja ver lo que haya detrás, que en la ventana propia y en muchas terminales es una imagen.
    fn is_clear(self) -> bool {
        self.back == Color::Reset && !self.modifier.contains(Modifier::REVERSED)
    }

    /// Los colores que se ven, si se saben.
    pub fn colors(self, shades: &Shades) -> Option<[Rgb; 2]> {
        let (mut ink, mut back) = (shades.ink(self.ink)?, shades.ground(self.back)?);
        if self.modifier.contains(Modifier::REVERSED) {
            (ink, back) = (back, ink);
        }
        if self.modifier.contains(Modifier::DIM) {
            ink = halfway(back, ink);
        }
        Some([ink, back])
    }
}

fn halfway(a: Rgb, b: Rgb) -> Rgb {
    [0, 1, 2].map(|i| a[i].midpoint(b[i]))
}

fn distance(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).sum()
}

/// Un paso hacia `to`. Siempre se avanza algo: con muchos fotogramas por segundo, lo que toca cuando falta poco es
/// menos de una unidad y, al redondear, no se llegaría nunca.
fn toward(from: Rgb, to: Rgb, share: f32) -> Rgb {
    [0, 1, 2].map(|i| {
        let away = f32::from(to[i]) - f32::from(from[i]);
        let step = (away.abs() * share).round().max(1.0).min(away.abs());
        (f32::from(from[i]) + step.copysign(away)) as u8
    })
}

impl Glow {
    /// Empieza un dibujo. Si la ventana cambia de tamaño, se empieza de cero.
    pub fn begin(&mut self, area: Rect) {
        if self.area != area {
            *self = Self { area, spots: vec![Spot::default(); area.area() as usize], ..Self::default() };
        }
    }

    /// Acerca los colores de `area` a los que se quieren, menos los de `except`. En las zonas de `moving` ya hay
    /// otra cosa en marcha.
    pub fn apply(&mut self, area: Rect, except: Rect, moving: &[Rect], buf: &mut Buffer, app: &App, now: Instant) {
        let first = self.last.is_none();
        // Lo que empieza ahora no llevaba parado desde el dibujo anterior.
        let gone = self.last.filter(|_| self.was_moving).map_or(app.period(), |last| now - last);
        let gone = gone.min(Duration::from_millis(100)).as_secs_f32();
        let shares = [ON, OFF].map(|time| 1.0 - (-gone / time).exp());
        let ground = super::scene::ground(app);
        let mut any = false;
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                let cell = &mut buf[(x, y)];
                let at = usize::from(y - self.area.y) * usize::from(self.area.width) + usize::from(x - self.area.x);
                let Some(spot) = self.spots.get_mut(at) else { return };
                let look = Look::of(cell);
                let blank = cell.symbol() == " ";
                if !spot.moving && spot.look == look {
                    spot.blank = blank;
                    continue;
                }
                if except.contains((x, y).into()) {
                    continue;
                }
                let was = if spot.moving { Some(spot.now) } else { spot.look.colors(&app.shades) };
                // Entre un color y una imagen no hay nada en medio: por el camino la taparía.
                let was = was.filter(|_| spot.look.is_clear() == look.is_clear());
                // Tocar las celdas de una imagen nítida la borraría.
                let busy = first || cell.symbol() == UNDER || moving.iter().any(|area| area.contains((x, y).into()));
                let ways = was.filter(|_| !busy).zip(look.colors(&app.shades));
                let new = std::mem::replace(&mut spot.look, look) != look;
                let was_blank = std::mem::replace(&mut spot.blank, blank);
                let Some((mut was, to)) = ways else {
                    spot.moving = false;
                    continue;
                };
                if was_blank || blank {
                    was[0] = to[0];
                }
                if new && !spot.moving && distance(was[0], to[0]).max(distance(was[1], to[1])) < SMALL {
                    continue;
                }
                let share = shares[usize::from(look.back == ground && look.modifier.is_empty())];
                let back = toward(was[1], to[1], share);
                let ink = match was[1] == to[1] {
                    true => toward(was[0], to[0], share),
                    // A medio camino las letras y su fondo serían casi del mismo color: cambian de golpe, cuando las
                    // nuevas ya se leen mejor.
                    false if distance(to[0], back) >= distance(was[0], back) => to[0],
                    false => was[0],
                };
                spot.now = [ink, back];
                spot.moving = distance(spot.now[0], to[0]).max(distance(spot.now[1], to[1])) > THERE;
                if !spot.moving {
                    continue;
                }
                any = true;
                let [ink, back] = spot.now.map(|[r, g, b]| Color::Rgb(r, g, b));
                cell.modifier.remove(Modifier::REVERSED | Modifier::DIM);
                cell.set_fg(ink);
                // El fondo que no cambia se deja como está: puede ser el de la terminal.
                if spot.now[1] != to[1] || look.modifier.contains(Modifier::REVERSED) {
                    cell.set_bg(back);
                }
            }
        }
        self.moving |= any;
        if any {
            app.flows(Duration::ZERO);
        }
    }

    /// Acaba un dibujo. `over` es lo que ha quedado encima de lo demás.
    pub fn end(&mut self, over: Rect, buf: &Buffer, now: Instant) {
        // Lo que estaba tapado y ahora se ve no viene de ningún color.
        for at in self.over.intersection(self.area).positions().filter(|at| !over.contains(*at)) {
            let cell = &buf[at];
            let spot = &mut self.spots[usize::from(at.y) * usize::from(self.area.width) + usize::from(at.x)];
            (spot.look, spot.blank, spot.moving) = (Look::of(cell), cell.symbol() == " ", false);
        }
        (self.over, self.last) = (over, Some(now));
        self.was_moving = std::mem::take(&mut self.moving);
    }
}

/// Un número que, cuando salta, va hasta el sitio nuevo en vez de aparecer en él.
#[derive(Debug, Default)]
pub struct Slide(Kept<Option<Step>>);

#[derive(Debug, Clone, Copy)]
struct Step {
    target: f32,
    /// Lo que falta para llegar.
    left: f32,
    /// El dibujo en el que se usó, y cuándo fue.
    draw: u32,
    at: Instant,
}

impl Slide {
    /// Por dónde va si tiene que llegar a `target`. Lo que cambie menos de `jump` ya va seguido.
    pub fn go(&self, target: f32, jump: f32, app: &App) -> f32 {
        const TIME: f32 = 0.06;
        let (Some(at), true) = (app.clock.get(), app.is_smooth()) else {
            self.0.set(None);
            return target;
        };
        let draw = app.draws.get();
        // Si en el dibujo anterior no estaba a la vista, no viene de ningún sitio.
        let before = self.0.get().filter(|step| draw.wrapping_sub(step.draw) <= 1);
        let mut left = 0.0;
        if let Some(step) = before {
            left = step.left;
            if (target - step.target).abs() > jump {
                left += step.target - target;
            }
            let gone = if step.left == 0.0 { app.period() } else { at - step.at };
            left *= (-gone.as_secs_f32() / TIME).exp();
        }
        if left.abs() < jump.max(0.01) / 4.0 {
            left = 0.0;
        } else {
            app.flows(Duration::ZERO);
        }
        self.0.set(Some(Step { target, left, draw, at }));
        target + left
    }
}
