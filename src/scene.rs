//! Los dibujos hechos con letras que se mueven detrás de todo.
//!
//! No guardan nada de un fotograma a otro: qué hay en cada celda sale solo de su sitio y del tiempo. Así no
//! ocupan memoria y se pueden parar y seguir cuando haga falta.

use std::f32::consts::TAU;
use std::fs;
use std::path::Path;

/// La terminación de los que hace la persona.
pub const KIND: &str = "txt";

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
const RAMP: &str = ".:-=+*#%@";

pub fn is_file(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, kind)| kind.eq_ignore_ascii_case(KIND))
}

pub fn check(name: &str) -> Result<(), String> {
    if name.is_empty() || is_file(name) || ALL.iter().any(|(known, _)| *known == name) {
        return Ok(());
    }
    let names = ALL.map(|(name, _)| name).join(", ");
    Err(format!("scene.name: no existe \"{name}\". Hay: {names}, o un archivo .{KIND}"))
}

/// Lo que se ve en una celda.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    pub symbol: char,
    /// Cuánto se nota, de 0 a 1.
    pub light: f32,
    /// Qué parte del degradado le toca, de 0 a 1.
    pub tint: f32,
}

/// Un dibujo listo para enseñarse.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    name: Box<str>,
    /// De 0 a 1.
    density: f32,
    characters: Vec<char>,
    /// Los fotogramas de uno de la persona, cada uno con sus líneas.
    frames: Vec<Vec<Vec<char>>>,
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
        Self { name: name.into(), density, characters, frames: Vec::new() }
    }

    /// Uno de la persona: los fotogramas van separados por una línea con `---`.
    pub fn open(file: &Path) -> Result<Self, String> {
        const MOST: u64 = 1024 * 1024;
        let size = fs::metadata(file).map_err(|_| "no se encuentra el archivo")?.len();
        if size > MOST {
            return Err("el archivo es demasiado grande".into());
        }
        let text = fs::read_to_string(file).map_err(|e| e.to_string())?;
        let mut frames = vec![Vec::new()];
        for line in text.trim_start_matches('\u{feff}').lines() {
            if line.trim_end() == "---" {
                frames.push(Vec::new());
            } else if let Some(frame) = frames.last_mut() {
                // Lo que no ocupa una celda descolocaría lo demás.
                let one = |c: char| if unicode_width::UnicodeWidthChar::width(c) == Some(1) { c } else { ' ' };
                frame.push(line.trim_end().chars().map(one).collect::<Vec<_>>());
            }
        }
        frames.retain(|frame| frame.iter().any(|line| !line.is_empty()));
        if frames.is_empty() {
            return Err("el archivo está vacío".into());
        }
        Ok(Self { frames, ..Self::new("", 100, "") })
    }

    /// Lo que hay en la celda (`x`, `y`) de una pantalla de `size` cuando han pasado `time` segundos.
    /// `fps` es la velocidad de los que tienen fotogramas.
    pub fn at(&self, (x, y): (u16, u16), size: (u16, u16), time: f32, fps: u32) -> Option<Ink> {
        if !self.frames.is_empty() {
            return self.own((x, y), size, (time * fps as f32) as usize);
        }
        let (w, h) = (f32::from(size.0), f32::from(size.1));
        let (column, row) = (f32::from(x), f32::from(y));
        let (cx, cy) = (u32::from(x), u32::from(y));
        let letter = |n: u32| self.characters[n as usize % self.characters.len()];
        // De menos a más, según `level`, de 0 a 1.
        let shade = |level: f32| {
            let last = self.characters.len() - 1;
            self.characters[((level.clamp(0.0, 1.0) * last as f32).round() as usize).min(last)]
        };
        match &*self.name {
            "matrix" => {
                if unit(cx, 1) > 0.15 + self.density * 0.85 {
                    return None;
                }
                let long = 4.0 + unit(cx, 3) * h * 0.6;
                let around = h + long + unit(cx, 5) * h * 0.5;
                let head = (time * (5.0 + 13.0 * unit(cx, 2)) + unit(cx, 4) * around) % around;
                let behind = head.floor() - row;
                // Cada letra cambia de vez en cuando, y no todas a la vez.
                let change = (time * 2.0 + unit(cx, cy) * 7.0) as u32;
                (0.0..long).contains(&behind).then(|| {
                    let light = 1.0 - behind / long;
                    Ink { symbol: letter(hash(cx * 31 + change, cy)), light, tint: light }
                })
            }
            "rain" => {
                // Cae un poco de lado.
                let lane = cx + cy / 3;
                if unit(lane, 11) > self.density {
                    return None;
                }
                let (long, around) = (2.0 + 3.0 * unit(lane, 12), h * (1.0 + unit(lane, 13)));
                let head = (time * (18.0 + 14.0 * unit(lane, 14)) + unit(lane, 15) * around) % around;
                let behind = head.floor() - row;
                (0.0..long).contains(&behind).then(|| {
                    let part = behind / long;
                    let last = self.characters.len() as f32;
                    Ink { symbol: letter((part * last) as u32), light: 1.0 - part * 0.7, tint: 1.0 - row / h }
                })
            }
            "snow" => self.float((column, row), h, time, (1.2, 3.0), false),
            "bubbles" => self.float((column, row), h, time, (2.0, 5.0), true),
            "notes" => self.float((column, row), h, time, (1.5, 3.5), true),
            "stars" => {
                if unit(cx + 7, cy + 13) > self.density * 0.08 {
                    return None;
                }
                let own = unit(cy, cx);
                let light = 0.5 + 0.5 * (time * (0.6 + 2.0 * own) + own * TAU).sin();
                (light > 0.1).then(|| Ink { symbol: shade(light), light, tint: own })
            }
            "warp" => {
                // Una celda es el doble de alta que de ancha.
                let (dx, dy) = (column - w / 2.0, (row - h / 2.0) * 2.0);
                let (far, most) = (dx.hypot(dy), w.hypot(h * 2.0) / 2.0);
                let ray = ((dy.atan2(dx) / TAU + 0.5) * 180.0) as u32;
                if unit(ray, 23) > self.density {
                    return None;
                }
                let part = (time * (0.15 + 0.25 * unit(ray, 21)) + unit(ray, 22)) % 1.0;
                let at = part * part * most;
                let long = 0.8 + 6.0 * part * part;
                (far > 1.0 && (at - long..=at).contains(&far)).then(|| Ink {
                    symbol: shade(part),
                    light: 0.25 + 0.75 * part,
                    tint: part,
                })
            }
            "waves" => {
                let sea = h * (1.0 - 0.75 * self.density);
                let mut seen = None;
                // La de delante tapa a las de detrás.
                for (i, layer) in [0.0f32, 1.0, 2.0].into_iter().enumerate() {
                    let long = 0.05 + 0.03 * layer;
                    let top = sea + layer * h * 0.12 + (column * long + time * (0.6 + 0.5 * layer)).sin() * h * 0.05;
                    let deep = row - top;
                    if deep >= 0.0 {
                        let crest = deep < 1.0;
                        let symbol = if crest { letter(0) } else { letter(1 + i as u32 % 2) };
                        let light = if crest { 1.0 } else { (0.55 - deep / h).max(0.12) };
                        // El agua no se llena entera: se mueven los huecos.
                        let shown = crest || unit(cx + (time * (2.0 + layer)) as u32, cy) < 0.35;
                        seen = shown.then_some(Ink { symbol, light, tint: layer / 2.0 });
                    }
                }
                seen
            }
            "fire" => {
                let up = (h - row) / (h * (0.25 + 0.75 * self.density));
                let turbulence = noise(column * 0.18, row * 0.35 + time * 5.0) * 0.7
                    + noise(column * 0.4 + 50.0, row * 0.6 + time * 9.0) * 0.3;
                let heat = 1.05 - up + (turbulence - 0.55) * 0.9;
                (heat > 0.12).then(|| Ink { symbol: shade(heat), light: heat.clamp(0.15, 1.0), tint: heat.min(1.0) })
            }
            _ => {
                let (dx, dy) = (column - w / 2.0, (row - h / 2.0) * 2.0);
                let sum = (column * 0.11 + time).sin()
                    + (row * 0.23 - time * 0.7).sin()
                    + ((column + row * 2.0) * 0.07 + time * 0.5).sin()
                    + (dx.hypot(dy) * 0.16 - time * 1.3).sin();
                let level = sum / 8.0 + 0.5;
                let least = 0.75 - 0.7 * self.density;
                (level > least).then(|| {
                    let light = (level - least) / (1.0 - least);
                    Ink { symbol: shade(light), light: 0.2 + 0.8 * light, tint: level }
                })
            }
        }
    }

    /// Cosas sueltas que suben o caen meciéndose, a tantas filas por segundo.
    fn float(&self, (x, y): (f32, f32), h: f32, time: f32, (slow, fast): (f32, f32), up: bool) -> Option<Ink> {
        const SWAY: i32 = 2;
        (-SWAY..=SWAY).find_map(|away| {
            // La que está aquí puede haber salido de una columna de al lado.
            let from = x as i32 + away;
            let id = u32::try_from(from).ok()?;
            if unit(id, 31) > self.density * 0.7 {
                return None;
            }
            let around = h * (1.0 + 0.6 * unit(id, 32));
            let gone = (time * (slow + (fast - slow) * unit(id, 33)) + unit(id, 34) * around) % around;
            let at = if up { h - 1.0 - gone } else { gone };
            let sway = (time * 0.9 + unit(id, 35) * TAU).sin() * SWAY as f32;
            let here = at.floor() == y && (from as f32 + sway).round() == x;
            here.then(|| {
                let kind = hash(id, 36);
                let symbol = self.characters[kind as usize % self.characters.len()];
                Ink { symbol, light: 0.45 + 0.55 * unit(id, 37), tint: unit(id, 38) }
            })
        })
    }

    /// Uno de la persona, centrado.
    fn own(&self, (x, y): (u16, u16), (w, h): (u16, u16), frame: usize) -> Option<Ink> {
        let lines = &self.frames[frame % self.frames.len()];
        // Todos los fotogramas en el mismo sitio, aunque no midan lo mismo.
        let tall = self.frames.iter().map(Vec::len).max()? as i32;
        let wide = self.frames.iter().flatten().map(Vec::len).max()? as i32;
        let place = |at: u16, room: u16, size: i32| usize::try_from(i32::from(at) - (i32::from(room) - size) / 2).ok();
        let (x, y) = (place(x, w, wide)?, place(y, h, tall)?);
        let symbol = *lines.get(y)?.get(x)?;
        (symbol != ' ').then(|| Ink { symbol, light: 1.0, tint: x as f32 / wide.max(2) as f32 })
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
fn noise(x: f32, y: f32) -> f32 {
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
        (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y))).map(|at| scene.at(at, SIZE, time, 10)).collect()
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
    fn your_own_drawings_are_text_files() {
        let file = std::env::temp_dir().join(format!("ytmusic-tui-dibujo-{}.txt", std::process::id()));
        fs::write(&file, "\u{feff}/\\\n\\/ x\n---\n--\n夜a\n---\n\n").unwrap();
        let scene = Scene::open(&file).unwrap();
        let text = |time| {
            let seen = screen(&scene, time);
            let lines = seen.chunks(usize::from(SIZE.0)).map(|line| {
                line.iter().map(|ink| ink.map_or(' ', |ink| ink.symbol)).collect::<String>().trim().to_owned()
            });
            lines.filter(|line| !line.is_empty()).collect::<Vec<_>>()
        };
        assert_eq!(
            (text(0.0), text(0.1), text(0.2)),
            (vec!["/\\".into(), "\\/ x".to_owned()], vec!["--".into(), "a".to_owned()], text(0.0))
        );
        fs::write(&file, "\n---\n").unwrap();
        assert!(Scene::open(&file).unwrap_err().contains("vacío"));
        fs::remove_file(&file).unwrap();
        assert!(Scene::open(&file).unwrap_err().contains("no se encuentra"));
        assert!(check("fondos/gato.TXT").is_ok() && check("").is_ok() && check("gato").unwrap_err().contains("matrix"));
    }
}
