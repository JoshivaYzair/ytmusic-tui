//! Las animaciones que hace la persona: archivos de texto con un dibujo cuadro a cuadro, con fórmulas o con
//! las dos cosas.
//!
//! Arriba van las opciones, como en la configuración, y después de una línea con `===`, los cuadros, separados
//! por líneas con `---`. Un archivo sin opciones es solo el dibujo. `animaciones/guia.txt` lo explica.

mod library;

use std::fs;
use std::path::Path;

use ratatui::style::{Color, Style};
use toml::{Table, Value};
use unicode_width::UnicodeWidthChar;

use crate::formula::{Code, Compiler, SLOTS, Slots};
use crate::layout::check_characters;
use crate::scene::{self, Ink, Moment, Scene, unit};
use crate::theme::Gradient;
pub use library::{Included, blank, guide, included, known};

/// La terminación de los archivos.
pub const FILE: &str = "txt";

/// Dónde se usa una animación.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Al pasar de una cosa a otra.
    Transition,
    /// Detrás de todo.
    Scene,
    /// Mientras carga una sección.
    Loader,
    /// Las barras de sonido.
    Bars,
    /// La pantalla entera. Este y el siguiente no son animaciones, sino diseños: los lee `design`.
    Screen,
    /// El reproductor.
    Player,
}

impl Kind {
    pub const ALL: [Self; 6] = [Self::Screen, Self::Player, Self::Transition, Self::Scene, Self::Loader, Self::Bars];
    /// Los que son animaciones.
    pub const ARTS: [Self; 4] = [Self::Transition, Self::Scene, Self::Loader, Self::Bars];

    pub fn is_design(self) -> bool {
        matches!(self, Self::Screen | Self::Player)
    }

    /// Su carpeta, junto al archivo de configuración.
    pub fn folder(self) -> &'static str {
        match self {
            Self::Transition => "transiciones",
            Self::Scene => "fondos",
            Self::Loader => "cargas",
            Self::Bars => "barras",
            Self::Screen => "pantallas",
            Self::Player => "reproductores",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Transition => "Transiciones",
            Self::Scene => "Fondos",
            Self::Loader => "Al cargar",
            Self::Bars => "Barras de sonido",
            Self::Screen => "Pantalla",
            Self::Player => "Reproductor",
        }
    }
}

/// Las opciones que hay. Las que no son de todas dicen de cuáles son.
const OPTIONS: [(&str, &[Kind]); 27] = {
    use Kind::{Loader, Scene, Transition};
    const ALL: &[Kind] = &Kind::ARTS;
    const DRAWN: &[Kind] = &[Scene, Loader, Kind::Bars];
    const PASSING: &[Kind] = &[Transition];
    [
        ("fps", ALL),
        ("characters", ALL),
        ("colors", ALL),
        ("paint", ALL),
        ("define", ALL),
        ("letter", ALL),
        ("color", ALL),
        ("frame", ALL),
        ("left", ALL),
        ("top", ALL),
        ("solid", ALL),
        ("level", DRAWN),
        ("light", DRAWN),
        ("repeat", DRAWN),
        ("behind", &[Scene]),
        ("width", &[Loader]),
        ("height", &[Loader]),
        ("when", PASSING),
        ("trail", PASSING),
        ("pace", PASSING),
        ("old_x", PASSING),
        ("old_y", PASSING),
        ("new_x", PASSING),
        ("new_y", PASSING),
        ("duration", PASSING),
        ("stretch", PASSING),
        ("text", PASSING),
    ]
};

/// Lo que se puede usar en las fórmulas, en el orden de `slot`.
pub const NAMES: [&str; 25] = [
    "x", "y", "w", "h", "u", "v", "d", "a", "r", "t", "s", "p", "dw", "dh", "density", "song", "volume", "music",
    "bass", "mid", "high", "bar", "i", "n", "f",
];

/// El sitio de cada nombre.
mod slot {
    pub const X: usize = 0;
    pub const Y: usize = 1;
    pub const W: usize = 2;
    pub const H: usize = 3;
    /// De 0 a 1: de izquierda a derecha y de arriba abajo.
    pub const U: usize = 4;
    pub const V: usize = 5;
    /// La distancia al centro: 1 en las esquinas.
    pub const D: usize = 6;
    /// El ángulo alrededor del centro, en vueltas.
    pub const A: usize = 7;
    /// Un número al azar de cada celda.
    pub const R: usize = 8;
    /// Los segundos o, en una transición, de 0 a 1.
    pub const T: usize = 9;
    pub const S: usize = 10;
    /// La vuelta por el borde de un panel, de 0 a 1.
    pub const P: usize = 11;
    /// Lo que mide el dibujo.
    pub const DW: usize = 12;
    pub const DH: usize = 13;
    pub const DENSITY: usize = 14;
    /// Por dónde va la canción, y el volumen.
    pub const SONG: usize = 15;
    pub const VOLUME: usize = 16;
    pub const MUSIC: usize = 17;
    pub const BASS: usize = 18;
    pub const MID: usize = 19;
    pub const HIGH: usize = 20;
    /// La altura de la barra de esta columna, cuál es y cuántas hay.
    pub const BAR: usize = 21;
    pub const I: usize = 22;
    pub const N: usize = 23;
    /// El cuadro del dibujo.
    pub const F: usize = 24;
}

/// Los que solo se saben escuchando la música.
const HEARD: [&str; 7] = ["music", "bass", "mid", "high", "bar", "i", "n"];

/// Los que cambian solos, sin saltos.
const FLOWING: [&str; 3] = ["t", "s", "song"];

/// Lo que cambia de un momento a otro.
#[derive(Debug, Clone, Copy, Default)]
pub struct Now<'a> {
    /// Los segundos que lleva o, en una transición, de 0 a 1.
    pub time: f32,
    pub seconds: f32,
    pub density: f32,
    pub song: f32,
    pub volume: f32,
    /// Las barras de lo que suena, de graves a agudos. Vacío, silencio.
    pub bars: &'a [f32],
}

/// Una animación lista para usarse.
#[derive(Debug, Clone)]
pub struct Art {
    source: Box<str>,
    frames: Vec<Vec<Vec<char>>>,
    /// Lo que mide el mayor de los cuadros.
    drawn: (u16, u16),
    /// Lo que ocupa un dibujo de carga.
    pub size: (u16, u16),
    pub fps: Option<u32>,
    /// En milisegundos.
    pub duration: Option<u32>,
    characters: Vec<char>,
    colors: Option<Gradient>,
    paint: Vec<(char, Style)>,
    repeat: bool,
    /// Los huecos de dentro del dibujo tapan lo que hay detrás.
    solid: bool,
    stretch: bool,
    text: bool,
    trail: f32,
    behind: Option<Box<Scene>>,
    codes: Codes,
    /// Las cuentas que cuestan y no usa casi nadie.
    needs: Needs,
}

#[derive(Debug, Clone, Default)]
struct Codes {
    define: Option<Code>,
    level: Option<Code>,
    letter: Option<Code>,
    light: Option<Code>,
    color: Option<Code>,
    frame: Option<Code>,
    left: Option<Code>,
    top: Option<Code>,
    when: Option<Code>,
    pace: Option<Code>,
    old: [Option<Code>; 2],
    new: [Option<Code>; 2],
}

#[derive(Debug, Clone, Copy, Default)]
struct Needs {
    distance: bool,
    angle: bool,
    chance: bool,
    music: bool,
    /// Cambia sin saltos: usa el tiempo o algo que se mueve con él.
    time: bool,
}

/// Dos son iguales si se escriben igual.
impl PartialEq for Art {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

/// Lo que se ve en una celda a mitad de una transición.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Change {
    /// Lo de antes, o lo nuevo, de esta celda o de otra.
    Old(u16, u16),
    New(u16, u16),
    /// Una letra; sin color, del principal.
    Ink(char, Option<Style>),
    /// Una letra con los colores de lo nuevo.
    Letter(char),
}

impl Art {
    pub fn open(kind: Kind, file: &Path) -> Result<Self, String> {
        const MOST: u64 = 1024 * 1024;
        let size = fs::metadata(file).map_err(|_| "no se encuentra el archivo")?.len();
        if size > MOST {
            return Err("el archivo es demasiado grande".into());
        }
        let bytes = fs::read(file).map_err(|e| e.to_string())?;
        let text = String::from_utf8(bytes).map_err(|_| "guárdalo como UTF-8 en tu editor")?;
        Self::parse(kind, &text)
    }

    pub fn parse(kind: Kind, text: &str) -> Result<Self, String> {
        let text = text.trim_start_matches('\u{feff}');
        let (options, drawing) = split(text);
        let frames = frames(drawing);
        if options.is_empty() && frames.is_empty() {
            return Err("el archivo está vacío".into());
        }
        let table = crate::config::read_toml(options).map_err(|(place, _)| {
            format!(
                "{place}: no se entiende. Las opciones se escriben así: nombre = valor, con los textos y las \
                 fórmulas entre comillas; y el dibujo va después de una línea con ==="
            )
        })?;
        let mut art = Self::read(kind, &table, frames)?;
        art.source = text.into();
        Ok(art)
    }

    fn read(kind: Kind, table: &Table, frames: Vec<Vec<Vec<char>>>) -> Result<Self, String> {
        for key in table.keys() {
            match OPTIONS.iter().find(|(name, _)| name == key) {
                Some((_, kinds)) if kinds.contains(&kind) => {}
                Some((_, kinds)) => {
                    let of: Vec<&str> = kinds.iter().map(|kind| kind.folder()).collect();
                    return Err(format!("{key}: solo vale en {}", of.join(" y ")));
                }
                None => {
                    let of = |(_, kinds): &&(&str, &[Kind])| kinds.contains(&kind);
                    let all: Vec<&str> = OPTIONS.iter().filter(of).map(|(name, _)| *name).collect();
                    return Err(format!("{key}: no existe. Hay: {}", all.join(", ")));
                }
            }
        }
        let text = |key: &str| match table.get(key) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(Value::Integer(n)) => Ok(Some(n.to_string())),
            Some(Value::Float(n)) => Ok(Some(n.to_string())),
            Some(_) => Err(format!("{key}: se esperaba un texto entre comillas")),
        };
        let number = |key: &str, least: f64, most: f64| match table.get(key) {
            None => Ok(None),
            Some(value) => {
                let n = value.as_float().or(value.as_integer().map(|n| n as f64));
                let n = n.filter(|n| (least..=most).contains(n));
                n.map(Some).ok_or(format!("{key}: tiene que ser un número de {least} a {most}"))
            }
        };
        let yes = |key: &str| match table.get(key) {
            None => Ok(false),
            Some(value) => value.as_bool().ok_or(format!("{key}: tiene que ser true o false")),
        };
        let color = |key: &str, name: &str| {
            let color = name.parse::<Color>().map_err(|_| format!("{key}: color desconocido: \"{name}\""));
            color.map(|color| Style::new().fg(color))
        };

        let characters = text("characters")?;
        if let Some(characters) = &characters {
            check_characters("characters", characters, 256)?;
        }
        let colors = match table.get("colors") {
            None => None,
            Some(Value::Array(all)) if !all.is_empty() => {
                let one = |value: &Value| color("colors", value.as_str().unwrap_or_default());
                Some(Gradient::new(all.iter().map(one).collect::<Result<_, _>>()?))
            }
            Some(Value::String(one)) => Some(Gradient::new(vec![color("colors", one)?])),
            Some(_) => return Err("colors: se esperaba una lista, como [\"#ff0000\", \"yellow\"]".into()),
        };
        let mut paint = Vec::new();
        match table.get("paint") {
            None => {}
            Some(Value::Table(all)) => {
                // Varias letras pueden compartir color: `"ox" = "red"`.
                for (letters, name) in all {
                    let style = color("paint", name.as_str().unwrap_or_default())?;
                    paint.extend(letters.chars().map(|letter| (letter, style)));
                }
            }
            Some(_) => return Err("paint: se esperaba { o = \"red\", \"*\" = \"#ffff00\" }".into()),
        }
        let behind = match text("behind")? {
            None => None,
            Some(name) if scene::ALL.iter().any(|(known, _)| *known == name) => {
                Some(Box::new(Scene::new(&name, 50, "")))
            }
            Some(name) => {
                let all = scene::ALL.map(|(name, _)| name).join(", ");
                return Err(format!("behind: no existe \"{name}\". Hay: {all}"));
            }
        };

        let mut names = Compiler::new(&NAMES);
        let at = |key: &str, e: String| format!("{key}: {e}");
        let define = text("define")?;
        let define = define.map(|text| names.definitions(&text).map_err(|e| at("define", e))).transpose()?;
        let mut code = |key: &str, own: Option<&str>| {
            let text = text(key)?.or(own.map(String::from));
            text.map(|text| names.formula(&text).map_err(|e| at(key, e))).transpose()
        };
        let stretch = yes("stretch")?;
        let passing = kind == Kind::Transition;
        // Un dibujo cruza de lado a lado y cambia lo que deja atrás.
        let crosses = passing && !frames.is_empty() && !stretch;
        let moves = table.contains_key("left") || table.contains_key("top");
        let codes = Codes {
            define,
            level: code("level", None)?,
            letter: code("letter", None)?,
            light: code("light", None)?,
            color: code("color", None)?,
            frame: code("frame", None)?,
            left: code("left", crosses.then_some("t * (w + dw) - dw"))?,
            top: code("top", None)?,
            when: match (crosses, moves) {
                (true, false) => code("when", Some("(x + dw / 2) / (w + dw)"))?,
                _ => code("when", passing.then_some("u"))?,
            },
            pace: code("pace", None)?,
            old: [code("old_x", None)?, code("old_y", None)?],
            new: [code("new_x", None)?, code("new_y", None)?],
        };
        if !passing && codes.level.is_none() && frames.is_empty() {
            return Err("falta el dibujo, después de una línea con ===, o la fórmula level".into());
        }
        if stretch && frames.is_empty() {
            return Err("stretch: falta el dibujo, después de una línea con ===".into());
        }

        let tall = frames.iter().map(Vec::len).max().unwrap_or(0);
        let wide = frames.iter().flatten().map(Vec::len).max().unwrap_or(0);
        if wide > 500 || tall > 300 {
            return Err("el dibujo no puede pasar de 500 columnas y 300 líneas".into());
        }
        let drawn = (wide as u16, tall as u16);
        let side = |key: &str, own: u16, other: u16| {
            Ok::<u16, String>(number(key, 1.0, 200.0)?.map_or(if own > 0 { own } else { other }, |n| n as u16))
        };
        let own = if passing && !stretch && frames.is_empty() { "░▒▓█▓▒░" } else { "" };
        let ramp = if passing { own } else { scene::RAMP };
        let characters: Vec<char> = characters.as_deref().unwrap_or(ramp).chars().collect();
        let trail = number("trail", 0.0, 1.0)?.unwrap_or(0.15) as f32;
        Ok(Self {
            source: "".into(),
            drawn,
            size: (side("width", drawn.0, 40)?, side("height", drawn.1, 8)?),
            fps: number("fps", 1.0, 120.0)?.map(|n| n as u32),
            duration: number("duration", 50.0, 10_000.0)?.map(|n| n as u32),
            trail: if characters.is_empty() { 0.0 } else { trail },
            characters,
            colors,
            paint,
            repeat: yes("repeat")?,
            solid: !table.contains_key("solid") || yes("solid")?,
            stretch,
            text: yes("text")?,
            needs: Needs {
                distance: names.uses("d"),
                angle: names.uses("a"),
                chance: names.uses("r"),
                music: HEARD.iter().any(|name| names.uses(name)),
                time: behind.is_some() || FLOWING.iter().chain(&HEARD).any(|name| names.uses(name)),
            },
            behind,
            codes,
            frames,
        })
    }

    /// Si hace falta escuchar la música.
    pub fn listens(&self) -> bool {
        self.needs.music
    }

    /// Si cambia en cada fotograma, y no solo al pasar de un cuadro a otro.
    pub fn flows(&self) -> bool {
        self.needs.time
    }

    /// Prepara un momento en una zona de `size`. `fps` son los cuadros por segundo del dibujo.
    pub fn at<'a>(&'a self, size: (u16, u16), fps: u32, now: Now<'a>) -> Live<'a> {
        let mut slots = moment(size, &now);
        (slots[slot::DW], slots[slot::DH]) = (f32::from(self.drawn.0), f32::from(self.drawn.1));
        let run = |code: &Option<Code>, slots: &mut Slots| code.as_ref().map(|code| code.run(slots));
        run(&self.codes.define, &mut slots);
        if let Some(t) = run(&self.codes.pace, &mut slots) {
            slots[slot::T] = t.clamp(0.0, 1.0);
        }
        let count = self.frames.len().max(1);
        let frame = run(&self.codes.frame, &mut slots).unwrap_or(match self.stretch {
            // De principio a fin, una sola vez.
            true => (slots[slot::T] * count as f32).min(count as f32 - 1.0),
            false => now.seconds * fps as f32,
        });
        let frame = (frame.floor() as i64).rem_euclid(count as i64) as usize;
        slots[slot::F] = frame as f32;
        // Sin decir dónde, en el centro; las copias, desde la esquina.
        let middle = |room: u16, size: u16| {
            if self.repeat { 0.0 } else { ((i32::from(room) - i32::from(size)) / 2) as f32 }
        };
        let left = run(&self.codes.left, &mut slots).unwrap_or(middle(size.0, self.drawn.0));
        let top = run(&self.codes.top, &mut slots).unwrap_or(middle(size.1, self.drawn.1));
        let behind = self.behind.as_ref().map(|scene| scene.at(size, now.time));
        Live {
            art: self,
            slots,
            now,
            behind,
            size,
            frame,
            left: left.floor() as i32,
            top: top.floor() as i32,
            bar: None,
        }
    }
}

/// Lo que valen los nombres que no dependen de la celda.
fn moment((w, h): (u16, u16), now: &Now) -> Slots {
    let mut slots = [0.0; SLOTS];
    let bars = now.bars;
    let mean = |from: usize, to: usize| {
        let part = &bars[from..to];
        part.iter().sum::<f32>() / part.len().max(1) as f32
    };
    let (len, quarter) = (bars.len(), bars.len() / 4);
    for (at, value) in [
        (slot::W, f32::from(w)),
        (slot::H, f32::from(h)),
        (slot::T, now.time),
        (slot::S, now.seconds),
        (slot::DENSITY, now.density),
        (slot::SONG, now.song),
        (slot::VOLUME, now.volume),
        (slot::MUSIC, mean(0, len)),
        (slot::BASS, mean(0, quarter)),
        (slot::MID, mean(quarter, len - quarter)),
        (slot::HIGH, mean(len - quarter, len)),
        (slot::N, len as f32),
    ] {
        slots[at] = value;
    }
    slots
}

/// El color del borde de un panel, si lo dice una fórmula.
#[derive(Debug, Clone)]
pub struct Border {
    code: Code,
    listens: bool,
}

impl Border {
    pub fn new(formula: &str) -> Result<Self, String> {
        let mut names = Compiler::new(&NAMES);
        let code = names.formula(formula)?;
        Ok(Self { code, listens: HEARD.iter().any(|name| names.uses(name)) })
    }

    pub fn listens(&self) -> bool {
        self.listens
    }

    /// Una función que da el color, dando vueltas de 0 a 1, de cada punto del borde.
    pub fn at<'a>(&'a self, size: (u16, u16), now: &Now) -> impl FnMut(f32) -> f32 + 'a {
        let mut slots = moment(size, now);
        move |place| {
            slots[slot::P] = place;
            self.code.run(&mut slots)
        }
    }
}

/// Una animación en un momento, para preguntarle por cada celda.
pub struct Live<'a> {
    art: &'a Art,
    slots: Slots,
    now: Now<'a>,
    behind: Option<Moment<'a>>,
    size: (u16, u16),
    frame: usize,
    left: i32,
    top: i32,
    /// La barra de la que son las celdas, si no la dice la columna.
    bar: Option<usize>,
}

impl Live<'_> {
    fn run(&mut self, code: &Option<Code>) -> Option<f32> {
        code.as_ref().map(|code| code.run(&mut self.slots))
    }

    /// Prepara las fórmulas para una celda.
    fn go(&mut self, x: u16, y: u16) {
        let (column, row) = (f32::from(x), f32::from(y));
        let (w, h) = (self.slots[slot::W], self.slots[slot::H]);
        self.slots[slot::X] = column;
        self.slots[slot::Y] = row;
        self.slots[slot::U] = column / (w - 1.0).max(1.0);
        self.slots[slot::V] = row / (h - 1.0).max(1.0);
        let needs = self.art.needs;
        if needs.distance || needs.angle {
            // Una celda es el doble de alta que de ancha.
            let (dx, dy) = ((column + 0.5 - w / 2.0) / 2.0, row + 0.5 - h / 2.0);
            self.slots[slot::D] = dx.hypot(dy) / (w / 4.0).hypot(h / 2.0).max(0.5);
            if needs.angle {
                self.slots[slot::A] = dy.atan2(dx) / std::f32::consts::TAU + 0.5;
            }
        }
        if needs.chance {
            self.slots[slot::R] = unit(u32::from(x), u32::from(y) ^ 0x5bd1);
        }
        let bars = self.now.bars;
        if needs.music && !bars.is_empty() {
            let across = usize::from(x) * bars.len() / usize::from(self.size.0).max(1);
            let at = self.bar.unwrap_or(across).min(bars.len() - 1);
            self.slots[slot::BAR] = bars[at];
            self.slots[slot::I] = at as f32;
        }
        self.run(&self.art.codes.define);
    }

    /// Lo que el dibujo pone en una celda: un espacio, si es un hueco de dentro.
    fn drawn(&self, x: u16, y: u16) -> Option<char> {
        let lines = self.art.frames.get(self.frame)?;
        let (wide, tall) = (i32::from(self.art.drawn.0), i32::from(self.art.drawn.1));
        let (mut x, mut y) = (i32::from(x) - self.left, i32::from(y) - self.top);
        if self.art.repeat {
            (x, y) = (x.rem_euclid(wide), y.rem_euclid(tall));
        }
        let (line, x) = (lines.get(usize::try_from(y).ok()?)?, usize::try_from(x).ok()?);
        let symbol = *line.get(x)?;
        // Las líneas no acaban en espacios: siempre hay algo después.
        let inside = || self.art.solid && line[..x].iter().any(|symbol| *symbol != ' ');
        (symbol != ' ' || inside()).then_some(symbol)
    }

    /// La letra que está a esa altura de `characters`, de 0 a 1.
    fn letter(&self, place: f32) -> Option<char> {
        let all = &self.art.characters;
        let at = (place.clamp(0.0, 1.0) * all.len() as f32) as usize;
        all.get(at.min(all.len().checked_sub(1)?)).copied()
    }

    fn color(&self, symbol: char, place: f32) -> Option<Style> {
        let own = self.art.paint.iter().find(|(letter, _)| *letter == symbol).map(|(_, style)| *style);
        own.or_else(|| self.art.colors.as_ref().map(|colors| colors.at(place)))
    }

    /// Lo que se ve en una celda, si se ve algo.
    pub fn ink(&mut self, x: u16, y: u16) -> Option<Ink> {
        let codes = &self.art.codes;
        let drawn = self.drawn(x, y);
        if codes.level.is_some() || (drawn.is_some() && (codes.color.is_some() || codes.light.is_some())) {
            self.go(x, y);
        }
        let ink = match drawn {
            Some(' ') => return None,
            Some(symbol) => {
                let wide = f32::from(self.art.drawn.0.max(2));
                Some((symbol, 1.0, (i32::from(x) - self.left) as f32 / wide))
            }
            None => self.run(&codes.level).filter(|level| *level > 0.0).and_then(|level| {
                let level = level.min(1.0);
                let place = self.run(&codes.letter).unwrap_or(level);
                Some((self.letter(place).filter(|c| *c != ' ')?, level, level))
            }),
        };
        let Some((symbol, light, tint)) = ink else {
            return self.behind.as_ref()?.at(x, y);
        };
        let light = self.run(&codes.light).unwrap_or(light).clamp(0.0, 1.0);
        let tint = self.run(&codes.color).unwrap_or(tint).clamp(0.0, 1.0);
        (light > 0.0).then(|| Ink { symbol, light, tint, color: self.color(symbol, tint), nearest: true })
    }

    /// Las celdas que vengan son de esta barra, midan lo que midan.
    pub fn go_to_bar(&mut self, at: usize) {
        self.bar = Some(at);
    }

    /// Lo que se ve en una celda en este punto de una transición. `blank`: ahí no va a haber nada escrito.
    pub fn change(&mut self, x: u16, y: u16, blank: bool) -> Change {
        /// La letra que, en un dibujo que se estira, deja ver lo nuevo.
        const NEW: char = '#';
        self.go(x, y);
        if self.art.stretch {
            let (wide, tall) = (u32::from(self.art.drawn.0), u32::from(self.art.drawn.1));
            let column = u32::from(x) * wide / u32::from(self.size.0).max(1);
            let row = u32::from(y) * tall / u32::from(self.size.1).max(1);
            let symbol = self.art.frames[self.frame].get(row as usize).and_then(|line| line.get(column as usize));
            return match symbol {
                None | Some(' ') => self.before(x, y),
                Some(&NEW) => self.after(x, y),
                Some(&symbol) => Change::Ink(symbol, self.color(symbol, self.slots[slot::T])),
            };
        }
        let codes = &self.art.codes;
        if let Some(symbol) = self.drawn(x, y) {
            let wide = f32::from(self.art.drawn.0.max(2));
            let place = self.run(&codes.color).unwrap_or((i32::from(x) - self.left) as f32 / wide);
            return Change::Ink(symbol, self.color(symbol, place));
        }
        let trail = self.art.trail;
        // Todas las celdas acaban a tiempo, también las últimas.
        let start = self.run(&codes.when).unwrap_or(0.0).clamp(0.0, 1.0) * (1.0 - trail);
        // Sin que un redondeo deje algo a medias al final.
        let gone = self.slots[slot::T] - start + 1e-4;
        if gone < 0.0 {
            return self.before(x, y);
        }
        if gone >= trail || (self.art.text && blank) {
            return self.after(x, y);
        }
        let share = gone / trail;
        let place = self.run(&codes.letter).unwrap_or(share);
        match self.letter(place) {
            None => self.after(x, y),
            // Un espacio deja ver lo nuevo antes de tiempo.
            Some(' ') => self.after(x, y),
            Some(symbol) if self.art.text => Change::Letter(symbol),
            Some(symbol) => {
                let place = self.run(&codes.color).unwrap_or(share);
                Change::Ink(symbol, self.color(symbol, place))
            }
        }
    }

    /// De dónde sale lo de antes; lo que viene de fuera ya es lo nuevo.
    fn before(&mut self, x: u16, y: u16) -> Change {
        self.moved(&self.art.codes.old, x, y).map_or(Change::New(x, y), |(x, y)| Change::Old(x, y))
    }

    fn after(&mut self, x: u16, y: u16) -> Change {
        self.moved(&self.art.codes.new, x, y).map_or(Change::Old(x, y), |(x, y)| Change::New(x, y))
    }

    fn moved(&mut self, codes: &[Option<Code>; 2], x: u16, y: u16) -> Option<(u16, u16)> {
        let column = self.run(&codes[0]).map_or(i32::from(x), |x| x.floor() as i32);
        let row = self.run(&codes[1]).map_or(i32::from(y), |y| y.floor() as i32);
        let inside = |at: i32, size: u16| u16::try_from(at).ok().filter(|at| *at < size);
        Some((inside(column, self.size.0)?, inside(row, self.size.1)?))
    }
}

/// Separa las opciones del dibujo.
fn split(text: &str) -> (&str, &str) {
    let is_option = |line: &str| {
        let name = line.split_once('=').map(|(name, _)| name.trim());
        name.is_some_and(|name| OPTIONS.iter().any(|(option, _)| *option == name))
    };
    let mut at = 0;
    let mut options = false;
    for line in text.split_inclusive('\n') {
        if line.trim_end() == "===" {
            return (&text[..at], &text[at + line.len()..]);
        }
        options |= is_option(line);
        at += line.len();
    }
    // Sin la línea, un archivo es solo un dibujo o solo opciones.
    if options { (text, "") } else { ("", text) }
}

/// Los cuadros de un dibujo.
fn frames(drawing: &str) -> Vec<Vec<Vec<char>>> {
    let mut frames = vec![Vec::new()];
    for line in drawing.lines() {
        if line.trim_end() == "---" {
            frames.push(Vec::new());
        } else if let Some(frame) = frames.last_mut() {
            // Lo que no ocupa una celda descolocaría lo demás.
            let one = |c: char| if c.width() == Some(1) { c } else { ' ' };
            frame.push(line.trim_end().chars().map(one).collect::<Vec<_>>());
        }
    }
    for frame in &mut frames {
        // Las líneas vacías del final no son del dibujo.
        while frame.last().is_some_and(Vec::is_empty) {
            frame.pop();
        }
    }
    frames.retain(|frame| !frame.is_empty());
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u16, u16) = (100, 30);
    const BARS: [f32; 4] = [1.0, 0.5, 0.25, 0.0];

    fn parse(kind: Kind, text: &str) -> Art {
        Art::parse(kind, text).unwrap_or_else(|e| panic!("{e}\n{text}"))
    }

    fn now(time: f32) -> Now<'static> {
        Now { time, seconds: time, density: 0.5, song: 0.5, volume: 0.5, bars: &BARS }
    }

    fn inks(art: &Art, size: (u16, u16), time: f32) -> Vec<Option<Ink>> {
        let mut live = art.at(size, 10, now(time));
        (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y))).map(|(x, y)| live.ink(x, y)).collect()
    }

    /// Las líneas con algo, sin lo que sobra a los lados.
    fn lines(art: &Art, size: (u16, u16), time: f32) -> Vec<String> {
        let seen = inks(art, size, time);
        let lines = seen
            .chunks(size.0.into())
            .map(|line| line.iter().map(|ink| ink.map_or(' ', |ink| ink.symbol)).collect::<String>().trim().to_owned());
        lines.filter(|line| !line.is_empty()).collect()
    }

    #[test]
    fn a_text_file_can_be_only_a_drawing() {
        let file = std::env::temp_dir().join(format!("ytmusic-tui-dibujo-{}.txt", std::process::id()));
        // Como lo guarda el Bloc de notas.
        fs::write(&file, "\u{feff}/\\\r\n\\/ x\r\n---\r\n--\r\n夜a\r\n---\r\n\r\n").unwrap();
        let art = Art::open(Kind::Scene, &file).unwrap();
        let text = |time| lines(&art, SIZE, time);
        assert_eq!(
            (text(0.0), text(0.1), text(0.2)),
            (vec!["/\\".into(), "\\/ x".to_owned()], vec!["--".into(), "a".to_owned()], text(0.0))
        );
        fs::write(&file, "\n---\n").unwrap();
        assert!(Art::open(Kind::Scene, &file).unwrap_err().contains("vacío"));
        fs::remove_file(&file).unwrap();
        assert!(Art::open(Kind::Scene, &file).unwrap_err().contains("no se encuentra"));
    }

    #[test]
    fn the_options_of_a_drawing_place_and_paint_it() {
        let text = "left = 2\ntop = \"t\"\npaint = { \"a\" = \"red\" }\ncolors = [\"blue\"]\nfps = 5\n===\nab\n---\ncd";
        let art = parse(Kind::Scene, text);
        assert_eq!((art.fps, art.size, art.listens()), (Some(5), (2, 1), false));
        let seen = inks(&art, (6, 4), 2.0);
        let ink = |x: usize, y: usize| seen[y * 6 + x];
        assert_eq!(seen.iter().flatten().count(), 2);
        assert_eq!(ink(2, 2).map(|ink| (ink.symbol, ink.color)), Some(('a', Some(Style::new().fg(Color::Red)))));
        assert_eq!(ink(3, 2).unwrap().color, Some(Style::new().fg(Color::Blue)));
        // Repetido llena la pantalla.
        let art = parse(Kind::Scene, "repeat = true\n===\nab\nc");
        assert_eq!(lines(&art, (6, 4), 0.0), ["ababab", "c c c", "ababab", "c c c"]);
        // Lo de detrás no se ve por dentro del dibujo, salvo que se pida.
        let behind = "define = \"q = 1\"\nlevel = \"q\"\ncharacters = \".\"\n";
        let art = parse(Kind::Scene, &format!("{behind}===\n( )"));
        assert_eq!(lines(&art, (7, 1), 0.0), ["..( ).."]);
        let art = parse(Kind::Scene, &format!("solid = false\n{behind}===\n( )"));
        assert_eq!(lines(&art, (7, 1), 0.0), ["..(.).."]);
        assert!(inks(&parse(Kind::Scene, "behind = \"plasma\"\n===\nab"), SIZE, 1.0).iter().flatten().count() > 100);
    }

    #[test]
    fn formulas_draw_and_hear_the_music() {
        let art = parse(Kind::Bars, "level = \"bar * h > h - 1 - y\"\ncharacters = \"#\"");
        assert!(art.listens());
        assert_eq!(lines(&art, (4, 4), 0.0), ["#", "#", "##", "###"]);
        // Cada barra puede ocupar varias columnas.
        let mut live = art.at((8, 4), 10, now(0.0));
        live.go_to_bar(1);
        assert_eq!([0, 7].map(|x| (0..4).filter(|y| live.ink(x, *y).is_some()).count()), [2, 2]);
        let art = parse(Kind::Scene, "level = \"if(x < 5 * music, 1, 0)\"\ncharacters = \".#\"");
        assert_eq!(lines(&art, (10, 1), 0.0), ["###"]);
        assert!(!parse(Kind::Scene, "level = \"0.5 + 0.5 * sin(x + t)\"").listens());
        let border = Border::new("p + bass").unwrap();
        assert!(border.listens() && !Border::new("p * 2 - t").unwrap().listens());
        assert_eq!(border.at((10, 10), &now(0.0))(0.25), 1.25);
    }

    #[test]
    fn a_transition_goes_from_the_old_to_the_new() {
        let seen = |art: &Art, time: f32| -> String {
            let mut live = art.at((8, 1), 10, now(time));
            let one = |x| match live.change(x, 0, false) {
                Change::Old(from, _) => {
                    if from == x {
                        'o'
                    } else {
                        'O'
                    }
                }
                Change::New(from, _) => {
                    if from == x {
                        'n'
                    } else {
                        'N'
                    }
                }
                Change::Ink(symbol, _) | Change::Letter(symbol) => symbol,
            };
            (0..8).map(one).collect()
        };
        let art = parse(Kind::Transition, "when = \"u\"\ntrail = 0");
        assert_eq!([0.0, 0.5, 1.0].map(|time| seen(&art, time)), ["nooooooo", "nnnnoooo", "nnnnnnnn"]);
        // Un dibujo cruza y cambia lo que deja atrás.
        let art = parse(Kind::Transition, "trail = 0\n===\n<=>");
        assert_eq!([0.0, 0.5, 0.99].map(|time| seen(&art, time)), ["oooooooo", "nn<=>ooo", "nnnnnnn<"]);
        // Estirado, cada cuadro llena la zona.
        let art = parse(Kind::Transition, "stretch = true\n===\n* \n---\n#*");
        assert_eq!([0.0, 0.9].map(|time| seen(&art, time)), ["****oooo", "nnnn****"]);
        let art = parse(Kind::Transition, "trail = 0\nwhen = 0.5\nold_x = \"x + t * w\"\nduration = 900");
        assert_eq!((seen(&art, 0.25), art.duration), ("OOOOOOnn".into(), Some(900)));
        // Todas acaban, aunque una fórmula diga que más tarde.
        assert_eq!(seen(&parse(Kind::Transition, "when = 9"), 1.0), "nnnnnnnn");
    }

    #[test]
    fn mistakes_say_what_is_wrong() {
        for (kind, text, expected) in [
            (Kind::Scene, "", "vacío"),
            (Kind::Scene, "fps = 5", "falta el dibujo"),
            (Kind::Scene, "level = \"sen(x)\"", "level: "),
            (Kind::Scene, "level = \"x +\"", "level: "),
            (Kind::Scene, "when = \"u\"", "when: solo vale en transiciones"),
            (Kind::Bars, "behind = \"snow\"\nlevel = 1", "behind: solo vale en fondos"),
            (Kind::Scene, "behind = \"mar\"\nlevel = 1", "Hay: matrix"),
            (Kind::Scene, "velocidad = 3\n===\nx", "velocidad: no existe. Hay: fps, "),
            (Kind::Scene, "fps = 0\n===\nx", "fps: tiene que ser un número de 1 a 120"),
            (Kind::Scene, "fps = = 3\n===\nx", "línea 1"),
            (Kind::Scene, "colors = [\"azul\"]\n===\nx", "colors: color desconocido: \"azul\""),
            (Kind::Scene, "paint = { o = \"rojizo\" }\n===\nx", "paint: color desconocido"),
            (Kind::Scene, "repeat = \"si\"\n===\nx", "repeat: tiene que ser true o false"),
            (Kind::Scene, "characters = \"夜\"\nlevel = 1", "characters: "),
            (Kind::Transition, "stretch = true", "stretch: falta el dibujo"),
            (Kind::Transition, "duration = 5", "duration: tiene que ser un número de 50"),
        ] {
            let error = Art::parse(kind, text).unwrap_err();
            assert!(error.contains(expected), "{text:?} -> {error}");
        }
    }

    #[test]
    fn everything_included_works_and_can_be_copied() {
        for kind in Kind::ARTS {
            let blank = Included { kind, name: "nueva", like: None, text: blank(kind) };
            for included in included(kind).copied().chain([blank]) {
                let name = format!("{}/{}", kind.folder(), included.name);
                let art = Art::parse(kind, included.text).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(included.text.starts_with('#'), "{name}: no dice qué es");
                assert!(!included.text.contains(['\r', '\t']), "{name}");
                if kind == Kind::Transition {
                    // Lo demás lo comprueba quien la usa.
                    continue;
                }
                let size = if kind == Kind::Loader { art.size } else { SIZE };
                let shares = [0.4, 3.3, 700.7].map(|time| {
                    let now = inks(&art, size, time);
                    let moves = [0.13, 0.5, 1.0].iter().any(|more| now != inks(&art, size, time + more));
                    assert!(moves || kind == Kind::Bars, "{name} no se mueve");
                    now.iter().flatten().count()
                });
                assert!(shares.iter().any(|share| *share > 0), "{name}: no se ve");
                assert!(kind != Kind::Scene || shares.iter().all(|share| *share < 2250), "{name}: {shares:?}");
            }
        }
    }

    #[test]
    fn the_copies_look_like_the_included_ones() {
        for art in included(Kind::Scene) {
            let Some(like) = art.like else { continue };
            let (copy, known) = (parse(Kind::Scene, art.text), Scene::new(like, 50, ""));
            let count = |time: f32| {
                let cells = (0..SIZE.1).flat_map(|y| (0..SIZE.0).map(move |x| (x, y)));
                let now = known.at(SIZE, time);
                let known = cells.filter(|(x, y)| now.at(*x, *y).is_some()).count() as f32;
                (inks(&copy, SIZE, time).iter().flatten().count() as f32, known)
            };
            let all = [1.0, 5.0, 20.0, 90.0, 300.0].map(count);
            let (copy, known) = all.iter().fold((0.0, 0.0), |sum, one| (sum.0 + one.0, sum.1 + one.1));
            assert!((0.6..1.7).contains(&(copy / known)), "{}: {copy} frente a {known}", art.name);
        }
    }

    #[test]
    fn the_guide_tells_every_name_and_option() {
        let words: Vec<&str> = guide(Kind::Scene).1.split(|c: char| !c.is_alphanumeric() && c != '_').collect();
        for (name, _) in OPTIONS {
            assert!(words.contains(&name), "falta {name}");
        }
        for name in NAMES {
            assert!(words.contains(&name), "falta {name}");
        }
    }

    #[test]
    fn the_ball_of_the_guide_slides() {
        let guide = guide(Kind::Scene).1;
        let (_, ball) = guide.split_once("  define = \"bola").unwrap();
        let art = parse(Kind::Scene, &format!("define = \"bola{}", ball.split("\n\n").next().unwrap()));
        let rows = |time| -> Vec<(usize, f32)> {
            let seen = inks(&art, (5, 12), time);
            (0..12).filter_map(|y| Some((y, (seen[y * 5 + 2]?.light * 10.0).round()))).collect()
        };
        assert!(art.flows() && inks(&art, (5, 12), 0.5).iter().flatten().count() == 1);
        assert_eq!((rows(0.5), rows(0.55)), (vec![(3, 10.0)], vec![(3, 7.0), (4, 3.0)]));
    }
}
