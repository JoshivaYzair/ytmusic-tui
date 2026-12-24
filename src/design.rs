//! Los diseños que hace la persona: el reproductor y la pantalla entera, dibujados en un archivo de texto.
//!
//! Son como los de las animaciones: arriba van las opciones y, después de una línea con `===`, el dibujo. Aquí
//! solo se leen; los pinta `ui`. `disenos/guia.txt` lo explica.

pub mod deck;
pub mod dress;
pub mod map;

use std::fs;
use std::path::Path;

use ratatui::style::{Color, Style};
use serde::Deserialize;
use toml::{Table, Value};

use crate::layout::Listed;
use crate::theme::{PARTS, Theme};
pub use deck::Deck;
pub use dress::{Dress, Skin};
pub use map::Map;

/// Un color por su nombre en el tema, para que cambie con él, o uno cualquiera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Part(usize),
    Color(Color),
}

impl Ink {
    fn read(name: &str) -> Result<Self, String> {
        let part = PARTS.iter().position(|(part, ..)| *part == name).map(Self::Part);
        part.or_else(|| name.parse().ok().map(Self::Color)).ok_or_else(|| {
            let all = PARTS.map(|(part, ..)| part).join(", ");
            format!("color desconocido: \"{name}\". Puede ser \"#rrggbb\", un nombre como cyan, o uno del tema: {all}")
        })
    }

    pub fn style(self, theme: &Theme) -> Style {
        match self {
            // Con los colores de la terminal, estos dos se distinguen por ser más flojos.
            Self::Part(part) => match PARTS[part].0 {
                "dim" => theme.dim(),
                "progress_rest" => theme.progress_rest,
                _ => theme.sample(part, 0.0),
            },
            Self::Color(color) => Style::new().fg(color),
        }
    }

    pub fn color(self, theme: &Theme) -> Color {
        self.style(theme).fg.unwrap_or(Color::Reset)
    }
}

/// Hacia dónde va lo que no llena su sitio.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Listed for Align {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[
        (Self::Left, "left", "a la izquierda"),
        (Self::Center, "center", "en el centro"),
        (Self::Right, "right", "a la derecha"),
    ];
}

impl Align {
    /// Lo que se deja libre delante, si sobran `free` celdas.
    pub fn before(self, free: u16) -> u16 {
        match self {
            Self::Left => 0,
            Self::Center => free / 2,
            Self::Right => free,
        }
    }
}

/// Un tamaño fijo o una parte del total.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Cells(u16),
    Percent(u16),
}

impl Size {
    fn read(text: &str) -> Option<Self> {
        let (number, percent) = text.strip_suffix('%').map_or((text, false), |number| (number, true));
        let number = number.trim().parse().ok().filter(|n| (1..=500).contains(n))?;
        if percent { (number <= 100).then_some(Self::Percent(number)) } else { Some(Self::Cells(number)) }
    }

    pub fn of(self, total: u16) -> u16 {
        match self {
            Self::Cells(cells) => cells.min(total),
            Self::Percent(part) => (u32::from(total) * u32::from(part) / 100) as u16,
        }
    }
}

/// Lee el archivo de un diseño.
fn open(file: &Path) -> Result<String, String> {
    const MOST: u64 = 256 * 1024;
    let size = fs::metadata(file).map_err(|_| "no se encuentra el archivo")?.len();
    if size > MOST {
        return Err("el archivo es demasiado grande".into());
    }
    let bytes = fs::read(file).map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|_| "guárdalo como UTF-8 en tu editor".into())
}

/// Las opciones y las líneas del dibujo, sin las vacías del final.
fn parts(text: &str) -> Result<(Table, Vec<&str>), String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut at = 0;
    let mut cut = None;
    for line in text.split_inclusive('\n') {
        if line.trim_end() == "===" {
            cut = Some((&text[..at], &text[at + line.len()..]));
            break;
        }
        at += line.len();
    }
    let (options, drawing) = cut.ok_or("falta una línea con === y, debajo, el dibujo")?;
    let table = crate::config::read_toml(options).map_err(|(place, _)| {
        format!(
            "{place}: no se entiende. Las opciones se escriben así: nombre = valor, con los textos entre comillas; \
             y el dibujo va después de una línea con ==="
        )
    })?;
    let mut lines: Vec<&str> = drawing.lines().collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        return Err("falta el dibujo, después de una línea con ===".into());
    }
    Ok((table, lines))
}

/// Comprueba que no hay opciones que no existen.
fn known(table: &Table, names: &[&str]) -> Result<(), String> {
    match table.keys().find(|key| !names.contains(&key.as_str())) {
        Some(key) => Err(format!("{key}: no existe. Hay: {}", names.join(", "))),
        None => Ok(()),
    }
}

fn text<'a>(table: &'a Table, key: &str) -> Result<Option<&'a str>, String> {
    match table.get(key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("{key}: se esperaba un texto entre comillas")),
    }
}

fn ink(table: &Table, key: &str) -> Result<Option<Ink>, String> {
    text(table, key)?.map(|name| Ink::read(name).map_err(|e| format!("{key}: {e}"))).transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{Kind, blank, guide, included};
    use crate::layout::{Decks, Listed, Pick, Screens};

    #[test]
    fn everything_included_can_be_used_and_copied() {
        for art in included(Kind::Player) {
            let deck = Deck::parse(art.text).unwrap_or_else(|e| panic!("{}: {e}", art.name));
            assert!(deck.height() < 14 && art.text.starts_with('#'), "{}", art.name);
        }
        for art in included(Kind::Screen) {
            let map = Map::parse(art.text).unwrap_or_else(|e| panic!("{}: {e}", art.name));
            let player = map.player.unwrap_or_default();
            assert!(Decks::ALL.iter().any(|(_, key, _)| *key == player), "{}: {player}", art.name);
            assert!(art.text.starts_with('#'), "{}", art.name);
        }
        Deck::parse(blank(Kind::Player)).unwrap();
        Map::parse(blank(Kind::Screen)).unwrap();
        // Lo que se puede elegir en la configuración tiene su archivo.
        let has = |kind, key: &str| included(kind).any(|art| art.like == Some(key));
        assert!(Decks::ALL.iter().all(|(_, key, _)| has(Kind::Player, key)));
        assert!(Screens::ALL.iter().all(|(_, key, _)| has(Kind::Screen, key)));
        assert!(Pick::<Decks>::try_from(String::from("reproductores/x.txt")).is_ok());
    }

    #[test]
    fn the_guide_tells_every_piece_and_field() {
        let (_, guide) = guide(Kind::Screen);
        for (_, name, ..) in deck::Field::ALL {
            assert!(guide.contains(&format!("{{{name}}}")), "falta {{{name}}}");
        }
        for (letter, ..) in map::What::ALL.iter().filter(|(letter, ..)| !"yz".contains(*letter)) {
            assert!(guide.contains(&format!("\n    {letter}   ")), "falta {letter}");
        }
        for name in deck::OPTIONS.iter().chain(&dress::OPTIONS) {
            assert!(guide.contains(name), "falta {name}");
        }
        for (_, name) in deck::Shape::ALL {
            assert!(guide.contains(&format!("\"{name}\"")), "falta {name}");
        }
    }

    #[test]
    fn the_examples_of_the_readme_work() {
        let readme = include_str!("../README.md");
        let examples: Vec<&str> =
            readme.split("```").skip(1).step_by(2).filter(|text| text.contains("\n===")).collect();
        let map = examples.iter().find(|text| text.contains("\nrrr")).unwrap();
        Map::parse(map).unwrap();
        let deck = examples.iter().find(|text| text.contains("{play}")).unwrap();
        assert_eq!(Deck::parse(deck).unwrap().height(), 8);
    }
}
