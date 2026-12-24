//! La pantalla de la persona: un plano en el que cada letra es una pieza, y ocupa lo que ocupa en el dibujo.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use ratatui::layout::Rect;
use toml::{Table, Value};
use unicode_width::UnicodeWidthStr;

use super::{Align, Ink, Size, ink, known, parts, text};
use crate::layout::{Borders, Listed};

/// Una pieza de la pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// La lista: resultados, canciones, álbumes…
    List,
    /// Las secciones, las playlists y la portada, juntas.
    Sidebar,
    Sections,
    Playlists,
    Search,
    Player,
    Visualizer,
    Queue,
    Cover,
    /// El título y el artista de lo que suena.
    Now,
    /// Su letra, que la sigue.
    Lyrics,
    /// Las teclas más usadas.
    Keys,
    /// Un texto de la persona.
    Words,
}

impl What {
    /// La letra de cada pieza, y lo que es.
    pub const ALL: [(char, Self, &str); 15] = [
        ('l', Self::List, "lista de canciones"),
        ('m', Self::Sidebar, "menú lateral"),
        ('s', Self::Sections, "secciones"),
        ('p', Self::Playlists, "tus playlists"),
        ('b', Self::Search, "buscador"),
        ('r', Self::Player, "reproductor"),
        ('v', Self::Visualizer, "barras de sonido"),
        ('c', Self::Queue, "cola"),
        ('i', Self::Cover, "imagen de la portada"),
        ('n', Self::Now, "nombre de lo que suena"),
        ('k', Self::Lyrics, "karaoke: la letra de lo que suena"),
        ('a', Self::Keys, "ayuda: las teclas"),
        ('x', Self::Words, "un texto tuyo"),
        ('y', Self::Words, "otro texto"),
        ('z', Self::Words, "otro texto"),
    ];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(_, what, _)| *what == self).map_or("", |(.., name)| name)
    }

    /// Lo menos que necesita para servir de algo.
    fn least(self) -> (u16, u16) {
        match self {
            Self::List => (30, 6),
            Self::Sidebar | Self::Sections | Self::Playlists => (12, 3),
            Self::Player => (24, 1),
            Self::Queue | Self::Search | Self::Cover => (8, 3),
            Self::Lyrics => (16, 3),
            Self::Visualizer | Self::Now | Self::Keys | Self::Words => (1, 1),
        }
    }
}

/// Una pieza en el plano.
#[derive(Debug, Clone)]
pub struct Slot {
    pub what: What,
    cols: Range<usize>,
    rows: Range<usize>,
    width: Option<Size>,
    height: Option<Size>,
    /// Los suyos o, sin decir nada, los de siempre.
    pub borders: Option<Borders>,
    pub title: Option<String>,
    pub text: Vec<String>,
    pub color: Option<Ink>,
    pub background: Option<Ink>,
    /// Sin decir nada, donde vaya cada una.
    pub align: Option<Align>,
}

#[derive(Debug, Clone)]
pub struct Map {
    source: Box<str>,
    /// Lo que mide en el dibujo cada columna y cada fila, juntas las que son iguales.
    cols: Vec<u16>,
    rows: Vec<u16>,
    pub slots: Vec<Slot>,
    /// El reproductor que se pone al elegirla.
    pub player: Option<String>,
}

/// Dos son iguales si se escriben igual.
impl PartialEq for Map {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

pub(super) const OPTIONS: [&str; 8] = ["width", "height", "borders", "title", "text", "color", "background", "align"];

impl Map {
    pub fn open(file: &Path) -> Result<Self, String> {
        Self::parse(&super::open(file)?)
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        let (table, drawing) = parts(source)?;
        let letters = What::ALL.map(|(letter, ..)| letter);
        for key in table.keys() {
            let is_letter = key.chars().count() == 1 && key.starts_with(letters);
            if !is_letter && !["borders", "player"].contains(&key.as_str()) {
                let all = letters.map(String::from).join(", ");
                return Err(format!("{key}: no existe. Hay: borders, player y la letra de cada pieza: {all}"));
            }
            if is_letter && !table[key].is_table() {
                return Err(format!("{key}: se esperaba {{ width = 24, title = \"Mi música\" }}"));
            }
        }
        // Una línea vacía solo separa: un hueco se hace con puntos.
        let rows: Vec<Vec<char>> = drawing
            .iter()
            .map(|line| line.trim_end())
            .filter(|line| !line.is_empty())
            .map(|line| line.chars().collect())
            .collect();
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        if wide > 200 || rows.len() > 100 {
            return Err("el plano no puede pasar de 200 columnas y 100 filas".into());
        }
        let at = |x: usize, y: usize| rows[y].get(x).copied().unwrap_or(' ');

        // Lo que ocupa cada letra.
        let mut found: BTreeMap<char, (Range<usize>, Range<usize>)> = BTreeMap::new();
        for y in 0..rows.len() {
            for x in 0..wide {
                let letter = at(x, y);
                if matches!(letter, ' ' | '.') {
                    continue;
                }
                if !letters.contains(&letter) {
                    let all: Vec<String> =
                        What::ALL.iter().map(|(letter, _, about)| format!("{letter} {about}")).collect();
                    return Err(format!("no hay ninguna pieza con la letra «{letter}». Hay: {}", all.join(", ")));
                }
                let (cols, rows) = found.entry(letter).or_insert((x..x + 1, y..y + 1));
                *cols = cols.start.min(x)..cols.end.max(x + 1);
                *rows = rows.start.min(y)..rows.end.max(y + 1);
            }
        }
        for (letter, (cols, rows)) in &found {
            if rows.clone().any(|y| cols.clone().any(|x| at(x, y) != *letter)) {
                return Err(format!("las letras «{letter}» tienen que formar un solo rectángulo, sin huecos"));
            }
        }
        let has = |what| What::ALL.iter().any(|(letter, own, _)| *own == what && found.contains_key(letter));
        if !has(What::List) {
            return Err("falta la lista de canciones: dibuja con la letra l dónde va".into());
        }
        if has(What::Sidebar) && (has(What::Sections) || has(What::Playlists)) {
            return Err("m ya tiene las secciones y las playlists: quita s y p, o quita m".into());
        }

        // Las columnas iguales y seguidas van juntas: solo cuentan los sitios donde empieza o acaba algo.
        let (cuts_x, cols) = tracks(wide, found.values().map(|(cols, _)| cols));
        let (cuts_y, rows) = tracks(rows.len(), found.values().map(|(_, rows)| rows));
        let borders = text(&table, "borders")?.map(|name| Borders::try_from(name.to_owned())).transpose()?;
        let slot = |(letter, (x, y)): (char, (Range<usize>, Range<usize>))| {
            let what = What::ALL.iter().find(|(own, ..)| *own == letter).map_or(What::Words, |(_, what, _)| *what);
            let none = Table::new();
            let own = table.get(&letter.to_string()).and_then(Value::as_table).unwrap_or(&none);
            let track = |cuts: &[usize], range: Range<usize>| {
                let find = |at| cuts.iter().position(|cut| *cut == at).unwrap_or(0);
                find(range.start)..find(range.end)
            };
            let read = || {
                known(own, &OPTIONS)?;
                let side = |key: &str| match own.get(key) {
                    None => Ok(None),
                    Some(Value::Integer(n)) if (1..=500).contains(n) => Ok(Some(Size::Cells(*n as u16))),
                    Some(Value::String(text)) if Size::read(text).is_some() => Ok(Size::read(text)),
                    Some(_) => {
                        Err(format!("{key}: se esperaba un número de celdas, como 24, o una parte, como \"30%\""))
                    }
                };
                let own_borders = text(own, "borders")?.map(|name| Borders::try_from(name.to_owned())).transpose()?;
                // Unas pocas letras no necesitan un marco, salvo que se pida.
                let bare = matches!(what, What::Now | What::Keys | What::Words);
                let others = if bare { Borders::try_from(String::from("none")).ok() } else { borders.clone() };
                Ok::<Slot, String>(Slot {
                    what,
                    cols: track(&cuts_x, x),
                    rows: track(&cuts_y, y),
                    width: side("width")?,
                    height: side("height")?,
                    borders: own_borders.or(others),
                    title: text(own, "title")?.map(String::from),
                    text: text(own, "text")?.map_or(Vec::new(), |text| text.lines().map(String::from).collect()),
                    color: ink(own, "color")?,
                    background: ink(own, "background")?,
                    align: text(own, "align")?
                        .map(|name| {
                            let known = Align::ALL.iter().find(|(_, key, _)| *key == name);
                            known.map(|(align, ..)| *align).ok_or("align: puede ser left, center o right")
                        })
                        .transpose()?,
                })
            };
            read().map_err(|e| format!("{letter}: {e}"))
        };
        Ok(Self {
            source: source.into(),
            slots: found.into_iter().map(slot).collect::<Result<_, _>>()?,
            cols,
            rows,
            player: text(&table, "player")?.map(String::from),
        })
    }

    pub fn has(&self, what: What) -> bool {
        self.slots.iter().any(|slot| slot.what == what)
    }

    /// Dónde va cada pieza en una pantalla. `tall` es la altura de las que la saben; las demás se reparten lo
    /// que queda. `None`: no cabe.
    pub fn place(&self, area: Rect, tall: impl Fn(&Slot) -> Option<u16>) -> Option<Vec<Rect>> {
        let sizes = |tracks: &[u16], total: u16, spans: Vec<(&Range<usize>, Option<u16>, bool)>| {
            // Lo que se pide para una pieza no vale si aplastaría a otra que no pide nada.
            let free: Vec<&Range<usize>> =
                spans.iter().filter(|(_, size, _)| size.is_none()).map(|(range, ..)| *range).collect();
            let squeezes = |range: &Range<usize>| free.iter().any(|f| range.start <= f.start && f.end <= range.end);
            let wanted: Vec<(&Range<usize>, u16)> = spans
                .iter()
                .filter(|(range, _, asked)| *asked || !squeezes(range))
                .filter_map(|(range, size, _)| Some((*range, (*size)?)))
                .collect();
            solve(tracks, total, &wanted)
        };
        let columns = self.slots.iter().map(|slot| (&slot.cols, slot.width.map(|size| size.of(area.width)), true));
        let rows = self.slots.iter().map(|slot| match (tall(slot), slot.height) {
            // Lo que está apagado no ocupa nada, diga lo que diga.
            (Some(0), _) => (&slot.rows, Some(0), false),
            (_, Some(size)) => (&slot.rows, Some(size.of(area.height)), true),
            (tall, None) => (&slot.rows, tall, false),
        });
        let columns = sizes(&self.cols, area.width, columns.collect())?;
        let rows = sizes(&self.rows, area.height, rows.collect())?;
        let sum = |sizes: &[u16], range: Range<usize>| sizes[range].iter().sum::<u16>();
        let places = self.slots.iter().map(|slot| Rect {
            x: area.x + sum(&columns, 0..slot.cols.start),
            y: area.y + sum(&rows, 0..slot.rows.start),
            width: sum(&columns, slot.cols.clone()),
            height: sum(&rows, slot.rows.clone()),
        });
        let places: Vec<Rect> = places.collect();
        let fits = |(slot, place): (&Slot, &Rect)| {
            let (width, height) = slot.what.least();
            // Las barras de sonido apagadas no ocupan nada.
            place.height == 0 && slot.what == What::Visualizer || place.width >= width && place.height >= height
        };
        self.slots.iter().zip(&places).all(fits).then_some(places)
    }
}

/// Los sitios donde empieza o acaba algo, y lo que hay de uno a otro.
fn tracks<'a>(len: usize, ranges: impl Iterator<Item = &'a Range<usize>>) -> (Vec<usize>, Vec<u16>) {
    let mut cuts = vec![0, len];
    cuts.extend(ranges.flat_map(|range| [range.start, range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let sizes = cuts.windows(2).map(|pair| (pair[1] - pair[0]) as u16).collect();
    (cuts, sizes)
}

/// Reparte `total` entre las filas, o las columnas, según lo que miden en el dibujo. `wanted` son las que tienen
/// que medir algo exacto. `None`: no caben.
fn solve(tracks: &[u16], total: u16, wanted: &[(&Range<usize>, u16)]) -> Option<Vec<u16>> {
    let mut sizes: Vec<Option<u16>> = vec![None; tracks.len()];
    for (range, size) in wanted.iter().filter(|(range, _)| range.len() == 1) {
        let old = sizes[range.start].unwrap_or(0);
        sizes[range.start] = Some(old.max(*size));
    }
    for (range, size) in wanted.iter().filter(|(range, _)| range.len() > 1) {
        let there: u16 = sizes[(*range).clone()].iter().flatten().sum();
        let open: Vec<usize> = (*range).clone().filter(|i| sizes[*i].is_none()).collect();
        let parts = split(size.saturating_sub(there), &open.iter().map(|i| tracks[*i]).collect::<Vec<_>>());
        for (i, part) in open.into_iter().zip(parts) {
            sizes[i] = Some(part);
        }
    }
    let used: u16 = sizes.iter().flatten().sum();
    let free = total.checked_sub(used)?;
    let mut open: Vec<usize> = (0..tracks.len()).filter(|i| sizes[*i].is_none()).collect();
    if open.is_empty() {
        // Todo mide algo exacto: lo que sobra va a la mayor.
        open.extend((0..tracks.len()).max_by_key(|i| sizes[*i]));
    }
    let parts = split(free, &open.iter().map(|i| tracks[*i]).collect::<Vec<_>>());
    for (i, part) in open.into_iter().zip(parts) {
        sizes[i] = Some(sizes[i].unwrap_or(0) + part);
    }
    Some(sizes.into_iter().flatten().collect())
}

/// Reparte `total` en proporción a `shares`, sin que falte ni sobre ninguna.
fn split(total: u16, shares: &[u16]) -> Vec<u16> {
    let all: u32 = shares.iter().map(|share| u32::from(*share)).sum::<u32>().max(1);
    let mut before = 0;
    let mut seen = 0;
    let mut one = |share: &u16| {
        seen += u32::from(*share);
        let upto = (u32::from(total) * seen / all) as u16;
        let size = upto - before;
        before = upto;
        size
    };
    shares.iter().map(&mut one).collect()
}

impl Slot {
    /// Si va sin marco porque así lo dice el plano.
    pub fn is_bare(&self) -> bool {
        self.borders.as_ref().is_some_and(|borders| borders.name == "none")
    }

    /// Las filas que se lleva el marco o, sin él, el título.
    pub fn edge(&self) -> u16 {
        match (self.is_bare(), &self.title) {
            (false, _) => 2,
            (true, Some(title)) if !title.is_empty() => 1,
            (true, _) => 0,
        }
    }

    /// Lo que mide el texto más largo.
    pub fn widest(&self) -> u16 {
        self.text.iter().map(|line| line.width() as u16).max().unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, width: 100, height: 40 };

    fn places(text: &str, area: Rect) -> Option<Vec<(What, [u16; 4])>> {
        let map = Map::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        let tall = |slot: &Slot| match slot.what {
            What::Player => Some(5),
            What::Keys => Some(1),
            What::Visualizer => Some(0),
            _ => None,
        };
        let all = map.place(area, tall)?;
        Some(map.slots.iter().zip(all).map(|(slot, r)| (slot.what, [r.x, r.y, r.width, r.height])).collect())
    }

    #[test]
    fn each_letter_takes_its_part_of_the_screen() {
        let text = "===\nssllllllcc\nppllllllii\nvvvvvvvvvv\nrrrrrrrrrr\naaaaaaaaaa\n";
        let all = places(text, SCREEN).unwrap();
        assert_eq!(
            all,
            [
                (What::Keys, [0, 39, 100, 1]),
                (What::Queue, [80, 0, 20, 17]),
                (What::Cover, [80, 17, 20, 17]),
                (What::List, [20, 0, 60, 34]),
                (What::Playlists, [0, 17, 20, 17]),
                (What::Player, [0, 34, 100, 5]),
                (What::Sections, [0, 0, 20, 17]),
                (What::Visualizer, [0, 34, 100, 0]),
            ]
        );
        // Con medidas exactas, lo demás se queda con el resto.
        let all = places(&format!("s = {{ width = 24, height = 11 }}\nc = {{ width = \"30%\" }}\n{text}"), SCREEN);
        let all = all.unwrap();
        assert!(all.contains(&(What::Sections, [0, 0, 24, 11])) && all.contains(&(What::Playlists, [0, 11, 24, 23])));
        assert!(all.contains(&(What::List, [24, 0, 46, 34])) && all.contains(&(What::Queue, [70, 0, 30, 11])));
        // Al lado de la lista, el reproductor no la aplasta.
        let all = places("===\nlllrrr\n", SCREEN).unwrap();
        assert_eq!(all, [(What::List, [0, 0, 50, 40]), (What::Player, [50, 0, 50, 40])]);
        // Un hueco es un hueco, y las líneas pueden medir distinto.
        let all = places("===\n..llll\n..llll..\n", SCREEN).unwrap();
        assert_eq!(all, [(What::List, [25, 0, 50, 40])]);
    }

    #[test]
    fn a_small_window_says_no() {
        let text = "s = { width = 24 }\n===\nslll\nrrrr\n";
        assert!(places(text, Rect { width: 54, height: 11, ..SCREEN }).is_some());
        assert!(places(text, Rect { width: 53, height: 11, ..SCREEN }).is_none());
        assert!(places(text, Rect { width: 54, height: 10, ..SCREEN }).is_none());
        assert!(places("s = { width = 60 }\nl = { width = 60 }\n===\nsl\n", SCREEN).is_none());
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, expected) in [
            ("===\nssss", "falta la lista"),
            ("===\nllww", "ninguna pieza con la letra «w». Hay: l lista de canciones, m menú"),
            ("===\nllss\nslls", "las letras «l» tienen que formar un solo rectángulo"),
            ("===\nllmmss", "m ya tiene las secciones"),
            ("s = 3\n===\nl", "s: se esperaba { width"),
            ("s = { ancho = 3 }\n===\nls", "s: ancho: no existe. Hay: width"),
            ("s = { width = \"mucho\" }\n===\nls", "s: width: se esperaba un número de celdas"),
            ("l = { borders = \"raro\" }\n===\nl", "l: borde desconocido"),
            ("l = { align = \"arriba\" }\n===\nl", "l: align: puede ser"),
            ("w = { width = 3 }\n===\nl", "w: no existe. Hay: borders, player"),
        ] {
            let error = Map::parse(text).unwrap_err();
            assert!(error.contains(expected), "{text:?} -> {error}");
        }
    }

    #[test]
    fn nothing_is_lost_when_sharing() {
        for total in 0..60 {
            let parts = split(total, &[3, 1, 7, 2]);
            assert_eq!(parts.iter().sum::<u16>(), total);
        }
        assert_eq!(split(10, &[]), [0; 0]);
        assert_eq!(solve(&[1, 1], 10, &[(&(0..1), 4), (&(1..2), 4)]), Some(vec![4, 6]));
    }
}
