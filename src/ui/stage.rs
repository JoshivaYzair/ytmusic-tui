//! Lo que se ve al pasar de una cosa a otra: de una sección a la siguiente, al abrir un cuadro, al cambiar
//! de canción o de tema.
//!
//! Se guarda lo último que se vio y, mientras dura el paso, se mezcla con lo nuevo celda a celda. Nadie avisa
//! de los cambios: en cada dibujo se compara lo que hay con lo que había. Parado no gasta nada, y con las
//! animaciones apagadas ni siquiera guarda la pantalla.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Style;

use crate::app::{App, Shown};
use crate::art::{Art, Change, Live, Now};
use crate::layout::{Listed, Pick, Transition};
use crate::scene::{hash, unit};
use crate::sixel::UNDER;

/// Las zonas que cambian por su cuenta, y lo que las hace cambiar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Content,
    Player,
    Dialog,
    Screen,
}

/// Un paso concreto: uno de los que vienen incluidos o uno de la persona.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Known(Transition),
    Own(Arc<Art>),
}

impl Effect {
    /// El que dice la configuración. Al azar, uno distinto según `seed`. `None`: ninguno, o no se puede usar.
    pub fn of(pick: &Pick<Transition>, app: &App, seed: u32) -> Option<Self> {
        match pick {
            Pick::Known(Transition::None) => None,
            Pick::Known(Transition::Random) => {
                // Los dos primeros son no tener ninguno y este.
                let known = &Transition::ALL[2..];
                let own = app.arts.random.as_deref().unwrap_or_default();
                let at = seed as usize % (known.len() + own.len());
                let known = known.get(at).map(|(effect, ..)| Self::Known(*effect));
                known.or_else(|| Some(Self::Own(own[at - Transition::ALL[2..].len()].clone())))
            }
            Pick::Known(effect) => Some(Self::Known(*effect)),
            Pick::File(file) => app.art(file).cloned().map(Self::Own),
        }
    }

    /// Lo que dura.
    pub fn duration(&self, app: &App) -> Duration {
        let own = if let Self::Own(art) = self { art.duration } else { None };
        Duration::from_millis(own.unwrap_or(app.config.transitions.duration).into())
    }
}

#[derive(Debug)]
struct Running {
    part: Part,
    effect: Effect,
    start: Instant,
    seed: u32,
    /// Dónde, y lo que había. Vacío hasta que se dibuja por primera vez.
    area: Rect,
    old: Vec<Cell>,
}

#[derive(Debug, Default)]
pub struct Stage {
    /// Lo que había en el dibujo anterior.
    shown: Option<Shown>,
    screen: Buffer,
    running: Vec<Running>,
    /// Dónde estaba el último cuadro.
    dialog: Rect,
    seed: u32,
    drawn: Option<Instant>,
    /// El que se quiere ver ya.
    asked: Option<Pick<Transition>>,
}

impl Stage {
    /// Mira qué ha cambiado desde el dibujo anterior.
    pub fn begin(&mut self, app: &App, area: Rect, now: Instant) {
        let options = &app.config.transitions;
        if !app.config.animations.enabled {
            *self = Self::default();
            return;
        }
        let new = app.shown();
        let old = self.shown.replace(new);
        let (Some(old), true) = (old, self.screen.area == area) else {
            // Al abrir, o al cambiar el tamaño de la ventana, no hay nada con lo que comparar.
            self.running.clear();
            return;
        };
        let new = self.shown.expect("se acaba de guardar");
        let content = if new.view != old.view {
            Some(&options.section)
        } else if new.tab != old.tab {
            Some(&options.tab)
        } else {
            (old.loading && !new.loading).then_some(&options.load)
        };
        let asked = self.asked.take();
        let dialog = asked.as_ref().or((new.dialog != old.dialog).then_some(&options.dialog));
        let changed = [
            (Part::Content, content),
            (Part::Player, (new.song != old.song).then_some(&options.song)),
            (Part::Dialog, dialog),
            (Part::Screen, (new.theme != old.theme).then_some(&options.theme)),
        ];
        for (part, pick) in changed {
            let Some(pick) = pick else { continue };
            self.seed = self.seed.wrapping_add(1);
            let seed = hash(self.seed, now.elapsed().subsec_nanos() ^ new.view as u32);
            let Some(effect) = Effect::of(pick, app, seed) else { continue };
            self.running.retain(|running| running.part != part);
            let (area, old) = Default::default();
            self.running.push(Running { part, effect, start: now, seed: self.seed, area, old });
        }
    }

    /// Enseña un paso en el cuadro que está abierto, como si acabara de cambiar.
    pub fn play(&mut self, effect: Pick<Transition>) {
        self.asked = Some(effect);
    }

    /// Mezcla lo que había en `area` con lo que se acaba de dibujar, si esa parte está cambiando.
    pub fn apply(&mut self, part: Part, area: Rect, buf: &mut Buffer, app: &App, now: Instant) {
        let area = if part == Part::Dialog {
            // Entra también lo que ocupaba el anterior, para que se cierre igual que se abre.
            let before = std::mem::replace(&mut self.dialog, area);
            match (before.is_empty(), area.is_empty()) {
                (true, _) => area,
                (_, true) => before,
                _ => area.union(before),
            }
        } else {
            area
        };
        let Some(at) = self.running.iter().position(|running| running.part == part) else { return };
        let running = &mut self.running[at];
        if running.old.is_empty() {
            running.area = area.intersection(buf.area);
            running.old = running.area.positions().map(|at| self.screen[at].clone()).collect();
        }
        let (spent, whole) = (now.saturating_duration_since(running.start), running.effect.duration(app));
        // El primer dibujo ya se mueve.
        let done = (spent + period(app.config.transitions.fps)).as_secs_f32() / whole.as_secs_f32();
        if done >= 1.0 || running.area.is_empty() || running.area != running.area.intersection(buf.area) {
            self.running.remove(at);
            return;
        }
        let bars = app.bars();
        Mix::new(running, done, app, &bars).draw(buf);
    }

    /// Guarda lo que se ha dibujado para el próximo cambio.
    pub fn end(&mut self, buf: &Buffer, app: &App, now: Instant) {
        if !app.config.animations.enabled {
            return;
        }
        self.drawn = Some(now);
        // Lo que no se ha llegado a dibujar no puede quedarse esperando.
        self.running.retain(|running| !running.old.is_empty());
        if self.screen.area != buf.area {
            self.screen = buf.clone();
            return;
        }
        // Casi todas siguen igual, y comparar cuesta menos que copiar.
        for (old, new) in self.screen.content.iter_mut().zip(&buf.content) {
            if old != new {
                old.clone_from(new);
            }
        }
    }

    /// Las zonas en las que se está moviendo algo.
    pub fn moving(&self) -> impl Iterator<Item = Rect> {
        self.running.iter().map(|running| running.area)
    }

    /// Cuánto falta para el siguiente fotograma, si hay algo cambiando.
    pub fn next(&self, fps: u32, now: Instant) -> Option<Duration> {
        let drawn = self.drawn.filter(|_| !self.running.is_empty())?;
        Some((drawn + period(fps)).saturating_duration_since(now))
    }
}

fn period(fps: u32) -> Duration {
    Duration::from_secs(1) / fps.max(1)
}

/// Lo que se ve en una celda a medio camino.
enum Seen {
    Old,
    New,
    /// Lo que había, o lo que hay, en otro sitio de la zona.
    OldAt(u16, u16),
    NewAt(u16, u16),
    /// Una letra, del color principal o de otro.
    Ink(char),
    Painted(char, Style),
    /// Una letra con los colores de lo nuevo.
    Letter(char),
}

/// Los cuadros por segundo de un dibujo que no dice los suyos.
const FRAMES: u32 = 12;

/// Quién decide lo que se ve en cada celda.
enum By<'a> {
    Known(Transition),
    Own(Box<Live<'a>>),
}

/// Mezcla `old` con lo que hay en `area`, a la parte `done` del camino.
pub fn mix(effect: &Effect, done: f32, (area, old): (Rect, Vec<Cell>), buf: &mut Buffer, app: &App, bars: &[f32]) {
    let running = Running { part: Part::Dialog, effect: effect.clone(), start: Instant::now(), seed: 1, area, old };
    Mix::new(&running, done, app, bars).draw(buf);
}

struct Mix<'a> {
    /// De 0 a 1.
    done: f32,
    ink: Style,
    characters: &'a str,
    running: &'a Running,
    now: Now<'a>,
}

impl<'a> Mix<'a> {
    fn new(running: &'a Running, done: f32, app: &'a App, bars: &'a [f32]) -> Self {
        let mut moment = app.moment(done, bars);
        moment.seconds = done * running.effect.duration(app).as_secs_f32();
        let ink = app.config.theme.accent();
        Self { done, ink, characters: &app.config.transitions.characters, running, now: moment }
    }

    fn draw(&self, buf: &mut Buffer) {
        let Running { area, old, .. } = self.running;
        // Las imágenes nuevas esperan al final, y con un espacio en su sitio se borran las que había.
        for at in area.positions() {
            if buf[at].symbol() == UNDER {
                buf[at].set_symbol(" ");
            }
        }
        let new: Vec<Cell> = area.positions().map(|at| buf[at].clone()).collect();
        let index = |x: u16, y: u16| usize::from(y) * usize::from(area.width) + usize::from(x);
        let mut by = match &self.running.effect {
            Effect::Known(effect) => By::Known(*effect),
            Effect::Own(art) => {
                By::Own(Box::new(art.at((area.width, area.height), art.fps.unwrap_or(FRAMES), self.now)))
            }
        };
        let paint = |cell: &mut Cell, symbol: char, style: Style| {
            // Sin lo que tuviera: puede ser una fila con los colores al revés.
            let bg = cell.bg;
            cell.set_style(Style::reset()).set_char(symbol).set_style(style).set_bg(bg);
        };
        for (i, at) in area.positions().enumerate() {
            let (x, y) = (at.x - area.x, at.y - area.y);
            let cell = &mut buf[at];
            let seen = match &mut by {
                By::Known(effect) => self.seen(*effect, x, y, &new[i]),
                By::Own(own) => match own.change(x, y, new[i].symbol().trim().is_empty()) {
                    Change::Old(from_x, from_y) if (from_x, from_y) == (x, y) => Seen::Old,
                    Change::Old(x, y) => Seen::OldAt(x, y),
                    Change::New(x, y) => Seen::NewAt(x, y),
                    Change::Ink(symbol, None) => Seen::Ink(symbol),
                    Change::Ink(symbol, Some(style)) => Seen::Painted(symbol, style),
                    Change::Letter(symbol) => Seen::Letter(symbol),
                },
            };
            match seen {
                Seen::New => {}
                Seen::Old => cell.clone_from(&old[i]),
                Seen::OldAt(x, y) => {
                    cell.clone_from(&old[index(x, y)]);
                    if cell.symbol() == UNDER {
                        cell.set_symbol(" ");
                    }
                }
                Seen::NewAt(x, y) => cell.clone_from(&new[index(x, y)]),
                Seen::Ink(symbol) => paint(cell, symbol, self.ink),
                Seen::Painted(symbol, style) => paint(cell, symbol, style),
                Seen::Letter(symbol) => {
                    cell.set_char(symbol);
                }
            }
        }
    }

    fn seen(&self, effect: Transition, x: u16, y: u16, new: &Cell) -> Seen {
        let Running { area, seed, .. } = self.running;
        let (t, seed) = (self.done, *seed);
        let (w, h) = (f32::from(area.width), f32::from(area.height));
        let (column, row) = (f32::from(x), f32::from(y));
        let (cx, cy) = (u32::from(x), u32::from(y));
        let chance = |salt: u32| unit(cx ^ salt.wrapping_mul(977), cy.wrapping_mul(131) ^ seed);
        // Una letra que cambia unas cuantas veces mientras dura.
        let letter = |own: &str| {
            let all = if self.characters.is_empty() { own } else { self.characters };
            let n = hash(cx.wrapping_mul(53) ^ (t * 12.0) as u32, cy ^ seed) as usize;
            all.chars().nth(n % all.chars().count().max(1)).unwrap_or(' ')
        };
        // El borde de lo que avanza: `behind` son las celdas que hace que ha pasado por aquí.
        let edge = |behind: f32, own: &str| {
            let all = if self.characters.is_empty() { own } else { self.characters };
            let long = all.chars().count();
            match behind {
                ..0.0 => Seen::Old,
                n if n < long as f32 => all.chars().nth(n as usize).map_or(Seen::New, Seen::Ink),
                _ => Seen::New,
            }
        };
        const DOTS: &str = "░▒▓█▓▒░";
        const CODE: &str = "01<>[]{}/\\|*+-=:;$%&#";
        match effect {
            Transition::None | Transition::Random => Seen::New,
            Transition::Wipe => edge(t * (w + 8.0) - column, DOTS),
            Transition::Curtain => edge(t * (w / 2.0 + 5.0) - (column + 0.5 - w / 2.0).abs(), "▓▒░"),
            Transition::Blinds => edge(t * 10.0 - f32::from(x % 8), "▌"),
            Transition::Slide => {
                let gone = (ease(t) * w) as u16;
                if x + gone < area.width { Seen::OldAt(x + gone, y) } else { Seen::NewAt(x + gone - area.width, y) }
            }
            Transition::Rise => {
                let gone = (ease(t) * h) as u16;
                if y + gone < area.height { Seen::OldAt(x, y + gone) } else { Seen::NewAt(x, y + gone - area.height) }
            }
            Transition::Dissolve => {
                let when = chance(1) * 0.85;
                match t {
                    t if t > when + 0.15 => Seen::New,
                    t if t > when => Seen::Ink(letter("·░▒")),
                    _ => Seen::Old,
                }
            }
            Transition::Decode => {
                // Se va resolviendo de izquierda a derecha, no todo a la vez.
                let when = 0.25 + 0.35 * column / w + 0.35 * chance(2);
                match t {
                    t if t > when => Seen::New,
                    t if t < when * 0.35 => Seen::Old,
                    _ if new.symbol().trim().is_empty() => Seen::New,
                    _ => Seen::Letter(letter("abcdefghijkmnopqrstuvxyz0123456789#%&*+=?")),
                }
            }
            Transition::Rain => {
                let late = unit(cx, seed) * 0.45;
                let long = 3.0 + 5.0 * unit(cx + 99, seed);
                let behind = (t - late) / (1.0 - late) * (h + long) - row;
                match behind {
                    ..0.0 => Seen::Old,
                    n if n < long => Seen::Ink(letter(CODE)),
                    _ => Seen::New,
                }
            }
            Transition::Glitch => {
                let step = (t * 7.0) as u32;
                let line = unit(cy + step * 71, seed);
                if line < 0.45 * (1.0 - t) {
                    let away = (hash(cy, step ^ seed) % 9) as i32 - 4;
                    let from = (i32::from(x) + away).clamp(0, i32::from(area.width) - 1) as u16;
                    if t < 0.5 { Seen::OldAt(from, y) } else { Seen::NewAt(from, y) }
                } else if chance(step + 5) < 0.06 * (1.0 - t) {
                    Seen::Ink(letter("▚▞▘▝#%/\\"))
                } else if unit(cy / 2 + 31, seed) < t * 1.3 {
                    Seen::New
                } else {
                    Seen::Old
                }
            }
            Transition::Iris => {
                // Una celda es el doble de alta que de ancha.
                let (dx, dy) = ((column + 0.5 - w / 2.0) / 2.0, row + 0.5 - h / 2.0);
                let whole = (w / 4.0).hypot(h / 2.0) + 3.0;
                edge(t * whole - dx.hypot(dy), "·:")
            }
            Transition::Fire => {
                let tongue = 4.0 * unit(cx / 2, seed ^ (t * 9.0) as u32);
                let behind = t * (h + 14.0) - (h - row) - tongue;
                edge(behind, ".:*#%@#*:.")
            }
            Transition::Type => {
                let at = row * w + column;
                let head = t * w * h;
                if at + 1.0 < head {
                    Seen::New
                } else if at <= head {
                    Seen::Ink('█')
                } else {
                    Seen::Old
                }
            }
        }
    }
}

/// Empieza deprisa y acaba despacio.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{Kind, included};

    #[test]
    fn every_effect_goes_from_the_old_to_the_new() {
        let area = Rect::new(2, 1, 40, 12);
        let screen = |symbol: &str| {
            let mut buf = Buffer::empty(Rect::new(0, 0, 50, 15));
            buf.content.iter_mut().for_each(|cell| {
                cell.set_symbol(symbol);
            });
            buf
        };
        let known = Transition::ALL[2..].iter().map(|(effect, name, _)| (Effect::Known(*effect), *name));
        let own = included(Kind::Transition).map(|art| {
            let own = Art::parse(Kind::Transition, art.text).unwrap_or_else(|e| panic!("{}: {e}", art.name));
            (Effect::Own(Arc::new(own)), art.name)
        });
        for (effect, name) in known.chain(own) {
            let count = |done: f32| {
                let old = area.positions().map(|_| screen("a")[(0, 0)].clone()).collect();
                let running =
                    Running { part: Part::Content, effect: effect.clone(), start: Instant::now(), seed: 7, area, old };
                let mut buf = screen("b");
                let now = Now { time: done, seconds: done, ..Now::default() };
                Mix { done, ink: Style::new(), characters: "", running: &running, now }.draw(&mut buf);
                // Fuera de su zona no toca nada.
                let outside = buf.area.positions().filter(|at| !area.contains(*at));
                assert!(outside.into_iter().all(|at| buf[at].symbol() == "b"), "{name}");
                let all = area.positions().filter(|at| buf[*at].symbol() == "b").count();
                all * 100 / area.area() as usize
            };
            let shares = [0.02, 0.5, 0.98].map(count);
            assert!(shares[0] < 25 && shares[2] > 75, "{name}: {shares:?}");
            assert!((shares[0]..=shares[2]).contains(&shares[1]), "{name}: {shares:?}");
        }
    }
}
