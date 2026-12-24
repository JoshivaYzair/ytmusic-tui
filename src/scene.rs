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
    /// Lo que está entre dos celdas se ve en las dos, en cada una según lo cerca que esté. Esta es la más cercana:
    /// la única, si no se puede pintar más o menos claro.
    pub nearest: bool,
}

impl Ink {
    fn new(symbol: char, light: f32, tint: f32) -> Option<Self> {
        (light > LEAST).then_some(Self { symbol, light, tint, color: None, nearest: true })
    }

    fn near(self, nearest: bool) -> Self {
        Self { nearest, ..self }
    }
}

/// Con menos luz no se distingue del fondo.
const LEAST: f32 = 0.02;

/// Cuánto se ve en una celda algo que está a esa distancia. A mitad de camino, lo mismo en las dos.
fn share(away: f32) -> f32 {
    (1.0 - away * away).max(0.0)
}

/// Un dibujo listo para enseñarse.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    name: Box<str>,
    /// De 0 a 1.
    density: f32,
    characters: Vec<char>,
}

impl Scene {
    pub fn new(name: &str, density: u8, characters: &str) -> Self {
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
        let (density, characters) = (f32::from(density) / 100.0, own.chars().collect());
        Self { name: name.into(), density, characters }
    }

    /// El dibujo en una pantalla de `size` cuando han pasado `time` segundos.
    pub fn at(&self, size: (u16, u16), time: f32) -> Moment<'_> {
        let (w, h) = (f32::from(size.0), f32::from(size.1));
        let lanes = match &*self.name {
            "matrix" => (0..size.0.into())
                .map(|x| {
                    let long = 4.0 + unit(x, 3) * h * 0.6;
                    let around = h + long + 1.0 + unit(x, 5) * h * 0.5;
                    // Empieza una fila por encima, para asomar poco a poco.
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
            "waves" => {
                let sea = h * (1.0 - 0.75 * self.density);
                let top = |layer: f32, x: u16| {
                    let long = 0.05 + 0.03 * layer;
                    let up = (f32::from(x) * long + time * (0.6 + 0.5 * layer)).sin() * h * 0.05;
                    Lane { shown: true, at: sea + layer * h * 0.12 + up, long: 0.0, x: 0.0 }
                };
                (0..size.0).flat_map(|x| [0.0, 1.0, 2.0].map(|layer| top(layer, x))).collect()
            }
            _ => Vec::new(),
        };
        Moment { scene: self, w, h, time, lanes }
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

/// Un dibujo en un momento. Lo que es igual para toda una columna ya está calculado.
#[derive(Debug)]
pub struct Moment<'a> {
    scene: &'a Scene,
    w: f32,
    h: f32,
    time: f32,
    lanes: Vec<Lane>,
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
        let Self { scene: Scene { name, density, characters }, w, h, time, lanes } = self;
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
                let behind = lane.at - row;
                if behind <= -1.0 || behind >= lane.long {
                    return None;
                }
                // Cada letra cambia de vez en cuando, y no todas a la vez.
                let change = (time * 2.0 + unit(cx, cy) * 7.0) as u32;
                let tint = 1.0 - behind.max(0.0) / lane.long;
                let ink = Ink::new(letter(hash(cx * 31 + change, cy)), tint * share(behind.min(0.0)), tint)?;
                Some(ink.near(behind >= -0.5))
            }
            "rain" => {
                // Cae un poco de lado.
                let lane = lanes.get((cx + cy / LEAN) as usize).filter(|lane| lane.shown)?;
                let behind = lane.at - row;
                if behind <= -1.0 || behind >= lane.long {
                    return None;
                }
                let part = behind.max(0.0) / lane.long;
                let light = (1.0 - part * 0.7) * share(behind.min(0.0)) * (lane.long - behind).min(1.0);
                let ink = Ink::new(letter((part * characters.len() as f32) as u32), light, 1.0 - row / h)?;
                Some(ink.near(behind >= -0.5))
            }
            "snow" | "bubbles" | "notes" => {
                // La que está aquí puede haber salido de una columna de al lado.
                let ids = usize::from(x).saturating_sub(SWAY as usize + 1)..=usize::from(x) + SWAY as usize + 1;
                let near = ids.filter_map(|id| Some((id as u32, lanes.get(id).filter(|lane| lane.shown)?)));
                let seen = near.filter_map(|(id, lane)| {
                    let (down, aside) = (lane.at - row, lane.x - column);
                    let here = share(down) * share(aside);
                    let symbol = letter(hash(id, 36));
                    let ink = Ink::new(symbol, here * (0.45 + 0.55 * unit(id, 37)), unit(id, 38))?;
                    Some(ink.near(lane.at.round() == row && lane.x.round() == column))
                });
                seen.max_by(|a, b| a.light.total_cmp(&b.light))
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
                let long = 0.8 + 6.0 * part * part;
                // Una estela que se apaga por detrás y asoma poco a poco por delante.
                let behind = part * part * most - far;
                let here = if behind < 0.0 { share(behind) } else { share(behind / (long + 1.0)) };
                let ink = Ink::new(shade(part), (0.25 + 0.75 * part) * here, part)?;
                (behind > -1.0 && behind <= long + 1.0).then(|| ink.near((0.0..=long).contains(&behind)))
            }
            "waves" => {
                let mut seen: Option<Ink> = None;
                // La de delante tapa a las de detrás.
                for (i, lane) in (0..).zip(lanes.get(usize::from(x) * 3..)?.iter().take(3)) {
                    let (deep, layer) = (row - lane.at, i as f32);
                    if deep <= -1.0 {
                        continue;
                    }
                    let crest = share(deep);
                    if deep < 0.0 {
                        let foam = Ink::new(letter(0), crest, layer / 2.0).map(|ink| ink.near(deep >= -0.5));
                        seen = foam.filter(|foam| seen.is_none_or(|back| foam.light > back.light)).or(seen);
                        continue;
                    }
                    // El agua no se llena entera: se mueven los huecos.
                    let flow = time * (2.0 + layer);
                    let (step, gone) = (flow as u32, flow.fract());
                    let drop = |at: u32, away: f32| if unit(cx + at, cy) < 0.35 { share(away) } else { 0.0 };
                    let (this, next) = (drop(step, gone), drop(step + 1, 1.0 - gone));
                    let water = (0.55 - deep / h).max(0.12) * this.max(next);
                    seen = match crest > water {
                        true => Ink::new(letter(0), crest, layer / 2.0).map(|ink| ink.near(deep < 0.5)),
                        false => Ink::new(letter(1 + i % 2), water, layer / 2.0)
                            .map(|ink| ink.near(if gone < 0.5 { this > 0.0 } else { next > 0.0 })),
                    };
                }
                seen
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

    /// De un fotograma a otro nada aparece ni desaparece de golpe, menos lo que cambia de letra o da la vuelta.
    #[test]
    fn nothing_jumps_from_one_frame_to_the_next() {
        for (name, _) in ALL {
            let scene = Scene::new(name, 50, "");
            let light = |ink: &Option<Ink>| ink.map_or(0.0, |ink| ink.light);
            let mut jumps = [0, 0];
            for frame in 0..60 {
                let time = 41.0 + frame as f32 / 60.0;
                let (old, new) = (screen(&scene, time), screen(&scene, time + 1.0 / 60.0));
                for (old, new) in old.iter().zip(&new) {
                    let step = (light(old) - light(new)).abs();
                    jumps[0] += u32::from(step > 0.0);
                    jumps[1] += u32::from(step > 0.5);
                }
            }
            // La lluvia y el viaje van a más de media celda por fotograma: es su velocidad.
            let most = if ["rain", "warp"].contains(&name) { 5 } else { 100 };
            assert!(jumps[1] * most <= jumps[0], "{name}: {jumps:?}");
        }
    }

    #[test]
    fn what_is_between_two_cells_is_in_both() {
        for name in ["snow", "bubbles", "notes"] {
            let scene = Scene::new(name, 20, "");
            let seen: Vec<Ink> = screen(&scene, 12.34).into_iter().flatten().collect();
            let nearest = seen.iter().filter(|ink| ink.nearest).count();
            assert!(nearest > 5 && seen.len() > nearest * 2 && seen.len() <= nearest * 5, "{name}: {}", seen.len());
        }
    }

    #[test]
    fn every_one_moves_and_leaves_room_for_the_rest() {
        for (name, _) in ALL {
            let share = |density| {
                let scene = Scene::new(name, density, "");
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
            let seen = screen(&Scene::new(name, 80, "ab"), 5.0);
            assert!(seen.iter().flatten().all(|ink| "ab".contains(ink.symbol)), "{name}");
        }
    }

    #[test]
    fn names_are_checked() {
        assert!(check("fondos/gato.TXT").is_ok() && check("").is_ok() && check("gato").unwrap_err().contains("matrix"));
    }
}
