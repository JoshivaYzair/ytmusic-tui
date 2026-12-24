//! Los dibujos hechos con letras que se mueven detrás de todo.
//!
//! No guardan nada de un fotograma a otro: qué hay en cada celda sale solo de su sitio y del tiempo. Así no
//! ocupan memoria y se pueden parar y seguir cuando haga falta.

use std::f32::consts::TAU;

use ratatui::style::Style;

use crate::art;

/// Los que vienen incluidos: su nombre en la configuración y en el menú.
pub const ALL: [(&str, &str); 10] = [
    ("matrix", "lluvia de código"),
    ("rain", "lluvia"),
    ("snow", "nieve"),
    ("stars", "estrellas"),
    ("warp", "viaje espacial"),
    ("waves", "olas"),
    ("fire", "fuego"),
    ("plasma", "plasma"),
    ("bubbles", "burbujas"),
    ("notes", "notas musicales"),
];

/// De menos a más tinta.
pub const RAMP: &str = ".:-=+*#%@";

pub fn is_file(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, kind)| kind.eq_ignore_ascii_case(art::FILE))
}

pub fn check(name: &str) -> Result<(), String> {
    if name.is_empty() || is_file(name) || ALL.iter().any(|(known, _)| *known == name) {
        return Ok(());
    }
    let names = ALL.map(|(name, _)| name).join(", ");
    Err(format!("scene.name: no existe \"{name}\". Hay: {names}, o un archivo .{}", art::FILE))
}

/// Lo que se ve en una celda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub symbol: char,
    /// Cuánto se nota, de 0 a 1.
    pub light: f32,
    /// Qué parte del degradado le toca, de 0 a 1.
    pub tint: f32,
    /// El suyo, si no es el del tema.
    pub color: Option<Style>,
}

impl Ink {
    fn new(symbol: char, light: f32, tint: f32) -> Option<Self> {
        (light > LEAST).then_some(Self { symbol, light, tint, color: None })
    }
}

/// Con menos luz no se distingue del fondo.
const LEAST: f32 = 0.02;

/// Los que se pueden hacer con puntos: en una celda caben dos de ancho y cuatro de alto, así que van cuatro veces más
/// seguidos que las letras, que solo pueden ir de fila en fila.
pub const DOTTED: [&str; 6] = ["rain", "snow", "warp", "waves", "bubbles", "notes"];

/// Copos, burbujas y notas, punto a punto.
const FLAKES: [&str; 3] = ["#", "## ##", ".#. ### .#."];
const BUBBLES: [&str; 3] = ["## ##", ".#. #.# .#.", ".##. #..# #..# .##."];
const NOTES: [&str; 2] = [".#.. .##. .#.# .#.. ##.. ##..", ".##### .#...# .#...# .#...# ##..## ##..##"];

/// Un dibujo listo para enseñarse.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    name: Box<str>,
    /// De 0 a 1.
    density: f32,
    characters: Vec<char>,
    dots: bool,
}

impl Scene {
    /// Con `dots`, los que se pueden hacer con puntos van con puntos, salvo que se hayan elegido sus letras.
    pub fn new(name: &str, density: u8, characters: &str, dots: bool) -> Self {
        let own = match name {
            _ if !characters.is_empty() => characters,
            "matrix" => "01<>[]{}/\\|*+-=:;$%&#",
            "rain" => "|:.",
            "snow" => "*+.",
            "stars" => ".+*",
            "bubbles" => ".oO",
            "notes" => "♪♫",
            "waves" => "~-.",
            _ => RAMP,
        };
        let dots = dots && characters.is_empty() && DOTTED.contains(&name);
        Self { name: name.into(), density: f32::from(density) / 100.0, characters: own.chars().collect(), dots }
    }

    /// El dibujo en una pantalla de `size` cuando han pasado `time` segundos.
    pub fn at(&self, size: (u16, u16), time: f32) -> Moment<'_> {
        let (w, h) = (f32::from(size.0), f32::from(size.1));
        let lanes = match &*self.name {
            "matrix" => (0..size.0.into())
                .map(|x| {
                    let long = 4.0 + unit(x, 3) * h * 0.6;
                    let around = h + long + 1.0 + unit(x, 5) * h * 0.5;
                    let at = (time * (5.0 + 13.0 * unit(x, 2)) + unit(x, 4) * around) % around - 1.0;
                    Lane { shown: unit(x, 1) <= 0.15 + self.density * 0.85, at, long, x: 0.0 }
                })
                .collect(),
            "rain" => (0..u32::from(size.0) + u32::from(size.1) / LEAN)
                .map(|x| {
                    let long = 2.0 + 3.0 * unit(x, 12);
                    let around = h * (1.0 + unit(x, 13)) + long + 1.0;
                    let at = (time * (18.0 + 14.0 * unit(x, 14)) + unit(x, 15) * around) % around - 1.0;
                    Lane { shown: unit(x, 11) <= self.density, at, long, x: 0.0 }
                })
                .collect(),
            "snow" => self.floating(size, time, (1.2, 3.0), false),
            "bubbles" => self.floating(size, time, (2.0, 5.0), true),
            "notes" => self.floating(size, time, (1.5, 3.5), true),
            "waves" if !self.dots => {
                let top =
                    |layer, x| Lane { shown: true, at: self.wave(h, time, layer, f32::from(x)), long: 0.0, x: 0.0 };
                (0..size.0).flat_map(|x| [0, 1, 2].map(|layer| top(layer, x))).collect()
            }
            _ => Vec::new(),
        };
        let dots = if self.dots { self.dots(size, time, &lanes) } else { Vec::new() };
        Moment { scene: self, w, h, time, lanes, dots }
    }

    /// El dibujo hecho con puntos: lo que hay en cada celda, fila a fila.
    fn dots(&self, size: (u16, u16), time: f32, lanes: &[Lane]) -> Vec<Spot> {
        let (w, h) = (i32::from(size.0), i32::from(size.1));
        let mut spots = vec![Spot::default(); size.0 as usize * size.1 as usize];
        // El punto de una columna y una fila, contando puntos.
        let mut dot = |x: i32, y: i32, light: f32, tint: f32| {
            if (0..w * 2).contains(&x) && (0..h * 4).contains(&y) {
                let spot = &mut spots[(y / 4 * w + x / 2) as usize];
                spot.dots |= BRAILLE[(y % 4) as usize][(x % 2) as usize];
                if light > spot.light {
                    (spot.light, spot.tint) = (light, tint);
                }
            }
        };
        let shown = (0..).zip(lanes).filter(|(_, lane)| lane.shown);
        match &*self.name {
            "rain" => shown.for_each(|(id, lane)| {
                let (head, long) = ((lane.at * 4.0) as i32, (lane.long * 4.0) as i32);
                for behind in 0..long {
                    let y = head - behind;
                    let light = 1.0 - 0.7 * behind as f32 / long as f32;
                    dot(id * 2 - y.div_euclid(4 * LEAN as i32 / 2), y, light, 1.0 - y as f32 / (h * 4) as f32);
                }
            }),
            "warp" => {
                let most = (w as f32).hypot(h as f32 * 2.0) / 2.0;
                for ray in (0..RAYS).filter(|ray| unit(*ray, 23) <= self.density) {
                    let part = (time * (0.15 + 0.25 * unit(ray, 21)) + unit(ray, 22)) % 1.0;
                    let (sin, cos) = ((ray as f32 + unit(ray, 24)) / RAYS as f32 * TAU).sin_cos();
                    // Aquí se cuenta en puntos, que son igual de altos que de anchos.
                    let (head, long) = (part * part * most * 2.0, (1.6 + 12.0 * part * part) as i32);
                    for behind in 0..=long {
                        let far = head - behind as f32;
                        if far > 2.0 {
                            let light = (0.25 + 0.75 * part) * (1.0 - 0.7 * behind as f32 / long as f32);
                            let (x, y) = (w as f32 + far * cos, h as f32 * 2.0 + far * sin);
                            dot(x.floor() as i32, y.floor() as i32, light, part);
                        }
                    }
                }
            }
            "waves" => {
                for x in 0..w * 2 {
                    let tops = [0, 1, 2].map(|layer| (self.wave(h as f32, time, layer, x as f32 / 2.0) * 4.0) as i32);
                    for y in tops[0].min(tops[1]).min(tops[2]).max(0)..h * 4 {
                        // La de delante tapa a las de detrás.
                        let Some(layer) = (0..3).rev().find(|layer| y >= tops[*layer]) else { continue };
                        let (deep, tint) = (y - tops[layer], layer as f32 / 2.0);
                        // El agua no se llena entera: se mueven los huecos.
                        let flow = (time * (4 + 2 * layer) as f32) as i32;
                        if deep < 2 {
                            dot(x, y, 1.0, tint);
                        } else if unit((x + flow) as u32, y as u32) < 0.1 {
                            dot(x, y, (0.55 - deep as f32 / (h * 4) as f32).max(0.12), tint);
                        }
                    }
                }
            }
            kind => {
                let shapes: &[&str] = match kind {
                    "snow" => &FLAKES,
                    "bubbles" => &BUBBLES,
                    _ => &NOTES,
                };
                for (id, lane) in shown {
                    let id = id as u32;
                    let shape = shapes[hash(id, 36) as usize % shapes.len()];
                    let (wide, tall) = (shape.find(' ').unwrap_or(shape.len()), shape.split(' ').count());
                    let left = (lane.x * 2.0 + 1.0 - wide as f32 / 2.0).round() as i32;
                    let top = (lane.at * 4.0 + 2.0 - tall as f32 / 2.0).round() as i32;
                    for (y, row) in (top..).zip(shape.split(' ')) {
                        for (x, _) in (left..).zip(row.bytes()).filter(|(_, own)| *own == b'#') {
                            dot(x, y, 0.45 + 0.55 * unit(id, 37), unit(id, 38));
                        }
                    }
                }
            }
        }
        spots
    }

    /// La fila por la que va una de las tres olas en una columna.
    fn wave(&self, h: f32, time: f32, layer: u16, x: f32) -> f32 {
        let layer = f32::from(layer);
        let up = (x * (0.05 + 0.03 * layer) + time * (0.6 + 0.5 * layer)).sin() * h * 0.05;
        h * (1.0 - 0.75 * self.density) + layer * h * 0.12 + up
    }

    /// Cosas sueltas que suben o caen meciéndose, a tantas filas por segundo.
    fn floating(&self, size: (u16, u16), time: f32, (slow, fast): (f32, f32), up: bool) -> Vec<Lane> {
        let h = f32::from(size.1);
        let lane = |id: u32| {
            // Entra y sale por fuera de la pantalla.
            let around = h * (1.0 + 0.6 * unit(id, 32)) + 2.0;
            let gone = (time * (slow + (fast - slow) * unit(id, 33)) + unit(id, 34) * around) % around - 1.0;
            let sway = (time * 0.9 + unit(id, 35) * TAU).sin() * SWAY as f32;
            let at = if up { h - 1.0 - gone } else { gone };
            Lane { shown: unit(id, 31) <= self.density * 0.7, at, long: 0.0, x: id as f32 + sway }
        };
        (0..u32::from(size.0) + SWAY).map(lane).collect()
    }
}

/// Las filas que cae la lluvia por cada columna que se va hacia un lado.
const LEAN: u32 = 3;
/// Las columnas que se aparta algo que se mece.
const SWAY: u32 = 2;
/// Las rayas del viaje espacial.
const RAYS: u32 = 180;

/// Los puntos de una letra en braille, por fila y columna.
const BRAILLE: [[u8; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];

/// Una celda hecha con puntos.
#[derive(Debug, Clone, Copy, Default)]
struct Spot {
    dots: u8,
    light: f32,
    tint: f32,
}

/// Un dibujo en un momento. Lo que es igual para toda una columna ya está calculado.
#[derive(Debug)]
pub struct Moment<'a> {
    scene: &'a Scene,
    w: f32,
    h: f32,
    time: f32,
    lanes: Vec<Lane>,
    dots: Vec<Spot>,
}

/// Lo que baja, o sube, por una columna.
#[derive(Debug, Clone, Copy)]
struct Lane {
    shown: bool,
    /// En qué fila va, y cuántas ocupa detrás.
    at: f32,
    long: f32,
    /// En qué columna, si no se queda en la suya.
    x: f32,
}

impl Moment<'_> {
    /// Lo que hay en una celda, si hay algo.
    pub fn at(&self, x: u16, y: u16) -> Option<Ink> {
        if self.scene.dots {
            let Spot { dots, light, tint } = *self.dots.get(usize::from(y) * self.w as usize + usize::from(x))?;
            let symbol = char::from_u32(0x2800 + u32::from(dots)).filter(|_| dots > 0)?;
            return Ink::new(symbol, light, tint);
        }
        let Self { scene: Scene { name, density, characters, .. }, w, h, time, lanes, .. } = self;
        let (density, w, h, time) = (*density, *w, *h, *time);
        let (column, row) = (f32::from(x), f32::from(y));
        let (cx, cy) = (u32::from(x), u32::from(y));
        let letter = |n: u32| characters[n as usize % characters.len()];
        // De menos a más, según `level`, de 0 a 1.
        let shade = |level: f32| {
            let last = characters.len() - 1;
            characters[((level.clamp(0.0, 1.0) * last as f32).round() as usize).min(last)]
        };
        match &**name {
            "matrix" => {
                let lane = lanes.get(usize::from(x)).filter(|lane| lane.shown)?;
                let behind = lane.at.floor() - row;
                if behind < 0.0 || behind >= lane.long {
                    return None;
                }
                // Cada letra cambia de vez en cuando, y no todas a la vez.
                let change = (time * 2.0 + unit(cx, cy) * 7.0) as u32;
                let tint = 1.0 - behind / lane.long;
                Ink::new(letter(hash(cx * 31 + change, cy)), tint, tint)
            }
            "rain" => {
                // Cae un poco de lado.
                let lane = lanes.get((cx + cy / LEAN) as usize).filter(|lane| lane.shown)?;
                let behind = lane.at.floor() - row;
                if behind < 0.0 || behind >= lane.long {
                    return None;
                }
                let part = behind / lane.long;
                Ink::new(letter((part * characters.len() as f32) as u32), 1.0 - part * 0.7, 1.0 - row / h)
            }
            "snow" | "bubbles" | "notes" => {
                // La que está aquí puede haber salido de una columna de al lado.
                let ids = usize::from(x).saturating_sub(SWAY as usize + 1)..=usize::from(x) + SWAY as usize + 1;
                let near = ids.filter_map(|id| Some((id as u32, lanes.get(id).filter(|lane| lane.shown)?)));
                let mut here = near.filter(|(_, lane)| lane.at.round() == row && lane.x.round() == column);
                let (id, _) = here.next()?;
                Ink::new(letter(hash(id, 36)), 0.45 + 0.55 * unit(id, 37), unit(id, 38))
            }
            "stars" => {
                if unit(cx + 7, cy + 13) > density * 0.08 {
                    return None;
                }
                let own = unit(cy, cx);
                let light = 0.5 + 0.5 * (time * (0.6 + 2.0 * own) + own * TAU).sin();
                Ink::new(shade(light), light, own)
            }
            "warp" => {
                // Una celda es el doble de alta que de ancha.
                let (dx, dy) = (column - w / 2.0, (row - h / 2.0) * 2.0);
                let (far, most) = (dx.hypot(dy), w.hypot(h * 2.0) / 2.0);
                let ray = ((dy.atan2(dx) / TAU + 0.5) * 180.0) as u32;
                if unit(ray, 23) > density || far <= 1.0 {
                    return None;
                }
                let part = (time * (0.15 + 0.25 * unit(ray, 21)) + unit(ray, 22)) % 1.0;
                let behind = part * part * most - far;
                let here = (0.0..0.8 + 6.0 * part * part).contains(&behind);
                Ink::new(shade(part), 0.25 + 0.75 * part, part).filter(|_| here)
            }
            "waves" => {
                // La de delante tapa a las de detrás.
                let layers = (0..3).zip(lanes.get(usize::from(x) * 3..)?).rev();
                let (layer, deep) = layers.map(|(i, lane)| (i, row - lane.at)).find(|(_, deep)| *deep >= 0.0)?;
                let tint = layer as f32 / 2.0;
                if deep < 1.0 {
                    return Ink::new(letter(0), 1.0, tint);
                }
                // El agua no se llena entera: se mueven los huecos.
                let flow = (time * (2 + layer) as f32) as u32;
                let water = unit(cx + flow, cy) < 0.35;
                Ink::new(letter(1 + layer % 2), (0.55 - deep / h).max(0.12), tint).filter(|_| water)
            }
            "fire" => {
                let up = (h - row) / (h * (0.25 + 0.75 * density));
                // Tan arriba no llega ninguna llama.
                if up > 1.45 {
                    return None;
                }
                let turbulence = noise(column * 0.18, row * 0.35 + time * 5.0) * 0.7
                    + noise(column * 0.4 + 50.0, row * 0.6 + time * 9.0) * 0.3;
                let heat = 1.05 - up + (turbulence - 0.55) * 0.9;
                Ink::new(shade(heat), heat.min(1.0), heat.clamp(0.0, 1.0))
            }
            _ => {
                let (dx, dy) = (column - w / 2.0, (row - h / 2.0) * 2.0);
                let sum = (column * 0.11 + time).sin()
                    + (row * 0.23 - time * 0.7).sin()
                    + ((column + row * 2.0) * 0.07 + time * 0.5).sin()
                    + (dx.hypot(dy) * 0.16 - time * 1.3).sin();
                let level = sum / 8.0 + 0.5;
                let least = 0.75 - 0.7 * density;
                let light = (level - least) / (1.0 - least);
                Ink::new(shade(light), light, level)
            }
        }
    }
}

/// Un número cualquiera que siempre es el mismo para los mismos dos.
pub fn hash(a: u32, b: u32) -> u32 {
    let mut n = a.wrapping_mul(0x9e37_79b1) ^ b.wrapping_mul(0x85eb_ca77).rotate_left(13);
    n = (n ^ n >> 15).wrapping_mul(0xc2b2_ae3d);
    n = (n ^ n >> 13).wrapping_mul(0x27d4_eb2f);
    n ^ n >> 16
}

/// Lo mismo, de 0 a 1.
pub fn unit(a: u32, b: u32) -> f32 {
    (hash(a, b) >> 8) as f32 / (1 << 24) as f32
}

/// Un número de 0 a 1 que cambia poco a poco de un punto a otro.
pub fn noise(x: f32, y: f32) -> f32 {
    let smooth = |part: f32| part * part * (3.0 - 2.0 * part);
    let (left, top) = (x.floor(), y.floor());
    let (dx, dy) = (smooth(x - left), smooth(y - top));
    let corner = |i: f32, j: f32| unit((left + i) as i32 as u32, (top + j) as i32 as u32);
    let line = |j: f32| corner(0.0, j) * (1.0 - dx) + corner(1.0, j) * dx;
    line(0.0) * (1.0 - dy) + line(1.0) * dy
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u16, u16) = (100, 30);

    /// Lo que se ve en toda la pantalla.
    fn screen(scene: &Scene, time: f32) -> Vec<Option<Ink>> {
        let now = scene.at(SIZE, time);
        (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y))).map(|(x, y)| now.at(x, y)).collect()
    }

    /// Con puntos, lo que cae despacio cambia mucho más a menudo que con letras, y en cada celda sigue habiendo algo
    /// entero: nada se reparte entre dos.
    #[test]
    fn dots_move_more_often_than_letters() {
        for name in DOTTED {
            let changes = |dots| {
                let scene = Scene::new(name, 50, "", dots);
                let frames: Vec<_> = (0..120).map(|frame| screen(&scene, 41.0 + frame as f32 / 120.0)).collect();
                let count =
                    |from: &[Option<Ink>], to: &[Option<Ink>]| from.iter().zip(to).filter(|(a, b)| a != b).count();
                let seen = frames[0].iter().flatten().count();
                (frames.windows(2).map(|two| count(&two[0], &two[1])).sum::<usize>() / seen.max(1), seen)
            };
            let ((dots, seen), (letters, _)) = (changes(true), changes(false));
            // El agua de las olas ya cambiaba de letra a cada momento.
            assert!((dots > letters || name == "waves") && seen > 20, "{name}: {dots} frente a {letters}, con {seen}");
            let ink = screen(&Scene::new(name, 50, "", true), 41.0).into_iter().flatten();
            assert!(ink.into_iter().all(|ink| ('⠁'..='⣿').contains(&ink.symbol)), "{name}");
            // Con letras elegidas no hay puntos.
            assert!(!Scene::new(name, 50, "ab", true).dots);
        }
        assert!(!Scene::new("matrix", 50, "", true).dots);
    }

    #[test]
    fn every_one_moves_and_leaves_room_for_the_rest() {
        let dotted = DOTTED.map(|name| (name, true));
        for (name, dots) in ALL.map(|(name, _)| (name, false)).into_iter().chain(dotted) {
            let share = |density| {
                let scene = Scene::new(name, density, "", dots);
                // En cualquier momento, no solo al principio.
                let shares = [0.0, 3.3, 700.7].map(|time| {
                    let now = screen(&scene, time);
                    assert!(now != screen(&scene, time + 0.5), "{name} no se mueve");
                    for ink in now.iter().flatten() {
                        assert!((0.0..=1.0).contains(&ink.light) && (0.0..=1.0).contains(&ink.tint), "{name}: {ink:?}");
                    }
                    now.iter().flatten().count() * 100 / now.len()
                });
                shares.iter().sum::<usize>() / shares.len()
            };
            let (few, normal, most) = (share(10), share(50), share(100));
            assert!(few <= normal && normal <= most && most > 0, "{name}: {few} {normal} {most}");
            assert!(normal < 75, "{name}: llena el {normal} %");
        }
    }

    #[test]
    fn the_letters_can_be_chosen() {
        for (name, _) in ALL {
            let seen = screen(&Scene::new(name, 80, "ab", true), 5.0);
            assert!(seen.iter().flatten().all(|ink| "ab".contains(ink.symbol)), "{name}");
        }
    }

    #[test]
    fn names_are_checked() {
        assert!(check("fondos/gato.TXT").is_ok() && check("").is_ok() && check("gato").unwrap_err().contains("matrix"));
    }
}
