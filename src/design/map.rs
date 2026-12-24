//! La pantalla de la persona: un plano en el que cada letra es una pieza, y ocupa lo que ocupa en el dibujo.

use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

use ratatui::layout::Rect;
use serde::Deserialize;
use toml::{Table, Value};

use super::dress::Dress;
use super::{Size, parts, text};
use crate::layout::{Borders, Icons, Shape};

/// Una pieza de la pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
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

    /// Las secciones que se visten por separado: su nombre en la configuración, el de su tabla y el del menú.
    pub const SECTIONS: [(Self, &str, &str, &str); 12] = [
        (Self::Sections, "library", "sections.library", "Library"),
        (Self::Playlists, "playlists", "sections.playlists", "Playlists"),
        (Self::List, "list", "sections.list", "Lista de canciones"),
        (Self::Player, "player", "sections.player", "Reproductor"),
        (Self::Visualizer, "visualizer", "sections.visualizer", "Visualizador"),
        (Self::Cover, "cover", "sections.cover", "Imagen de la portada"),
        (Self::Lyrics, "lyrics", "sections.lyrics", "Letra de la canción"),
        (Self::Queue, "queue", "sections.queue", "Cola"),
        (Self::Now, "now", "sections.now", "Nombre de lo que suena"),
        (Self::Search, "search", "sections.search", "Barra para buscar"),
        (Self::Keys, "keys", "sections.keys", "Ayuda: las teclas"),
        (Self::Words, "text", "sections.text", "Un texto tuyo"),
    ];

    /// Lo que es, con la letra de un plano.
    pub fn about(self) -> &'static str {
        Self::ALL.iter().find(|(_, what, _)| *what == self).map_or("", |(.., name)| name)
    }

    fn section(self) -> &'static (Self, &'static str, &'static str, &'static str) {
        // El menú lateral entero empieza por ellas.
        let own = if self == Self::Sidebar { Self::Sections } else { self };
        Self::SECTIONS.iter().find(|(what, ..)| *what == own).expect("están todas")
    }

    /// Su nombre en la configuración.
    pub fn key(self) -> &'static str {
        self.section().1
    }

    /// Su tabla en la configuración.
    pub fn table(self) -> &'static str {
        self.section().2
    }

    pub const fn name(self) -> &'static str {
        let mut at = 0;
        while at < Self::SECTIONS.len() - 1 && Self::SECTIONS[at].0 as u8 != self as u8 {
            at += 1;
        }
        Self::SECTIONS[at].3
    }

    /// Las formas que puede tener; la primera es la de siempre. El reproductor y las barras tienen sus diseños.
    pub fn shapes(self) -> &'static [Shape] {
        match self {
            Self::Sections | Self::Sidebar => &[Shape::List, Shape::Nav, Shape::Buttons, Shape::Icons],
            Self::Playlists => &[Shape::List, Shape::Nav, Shape::Buttons],
            Self::List => &[Shape::Table, Shape::Two, Shape::Cards],
            Self::Queue => &[Shape::List, Shape::Two, Shape::Line],
            Self::Cover => &[Shape::Image, Shape::Below, Shape::Beside],
            Self::Lyrics => &[Shape::All, Shape::Pair, Shape::Line],
            Self::Now => &[Shape::Two, Shape::Line],
            Self::Keys => &[Shape::Line, Shape::List],
            Self::Player | Self::Visualizer | Self::Search | Self::Words => &[],
        }
    }

    /// El icono de su título, en el orden de `Icons`; las que no lo llevan, ninguno.
    fn icons(self) -> [&'static str; 3] {
        match self {
            Self::List => ["♪", "🎵", "\u{f001}"],
            Self::Player => ["◉", "🎧", "\u{f025}"],
            Self::Queue => ["≡", "📜", "\u{f0ca}"],
            Self::Lyrics => ["¶", "🎤", "\u{f130}"],
            Self::Search => ["⌕", "🔍", "\u{f002}"],
            _ => [""; 3],
        }
    }

    pub fn icon(self, icons: Icons) -> &'static str {
        if icons == Icons::None { "" } else { self.icons()[icons as usize - 1] }
    }

    pub fn has_icon(self) -> bool {
        !self.icons()[0].is_empty()
    }

    /// La parte del tema que se cambia con `color`.
    pub(super) fn color_part(self) -> &'static str {
        match self {
            Self::Now => "title",
            Self::Keys => "accent",
            Self::Lyrics => "lyrics",
            Self::Visualizer => "visualizer",
            _ => "text",
        }
    }

    /// Si va sin marco mientras no se pida uno.
    pub(super) fn is_plain(self) -> bool {
        matches!(self, Self::Now | Self::Keys | Self::Words | Self::Visualizer)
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

/// Las secciones que se pueden poner a un lado de la lista.
impl TryFrom<String> for What {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        let all = || Self::SECTIONS.iter().filter(|(what, ..)| *what != Self::List);
        all().find(|(_, key, ..)| *key == name).map(|(what, ..)| *what).ok_or_else(|| {
            let names: Vec<&str> = all().map(|(_, key, ..)| *key).collect();
            format!("no hay ninguna sección \"{name}\". Hay: {}", names.join(", "))
        })
    }
}

/// Una pieza en el plano.
#[derive(Debug, Clone)]
pub struct Slot {
    pub what: What,
    cols: Range<usize>,
    rows: Range<usize>,
    pub dress: Dress,
}

/// Lo que se ha pedido para una pieza y, si no es lo de siempre, lo menos que necesita.
#[derive(Debug, Clone, Copy, Default)]
pub struct Room {
    pub width: Option<Size>,
    pub height: Option<Size>,
    pub least: Option<(u16, u16)>,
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
            let dress = Dress::read(own, what).map_err(|e| format!("{letter}: {e}"))?;
            Ok::<Slot, String>(Slot {
                what,
                cols: track(&cuts_x, x),
                rows: track(&cuts_y, y),
                dress: if what.is_plain() { dress } else { dress.or_borders(borders.clone()) },
            })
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

    /// Dónde va cada pieza en una pantalla. `tall` es la altura de las que la saben, por su puesto y su ancho; las
    /// demás se reparten lo que queda. `None`: no cabe.
    pub fn place(&self, area: Rect, rooms: &[Room], tall: impl Fn(usize, u16) -> Option<u16>) -> Option<Vec<Rect>> {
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
        let slots = || self.slots.iter().zip(rooms);
        let columns = slots().map(|(slot, room)| (&slot.cols, room.width.map(|size| size.of(area.width)), true));
        let columns = sizes(&self.cols, area.width, columns.collect())?;
        let sum = |sizes: &[u16], range: Range<usize>| sizes[range].iter().sum::<u16>();
        let talls: Vec<Option<u16>> =
            self.slots.iter().enumerate().map(|(at, slot)| tall(at, sum(&columns, slot.cols.clone()))).collect();
        let rows = slots().zip(&talls).map(|((slot, room), tall)| match (*tall, room.height) {
            // Lo que está apagado no ocupa nada, diga lo que diga.
            (Some(0), _) => (&slot.rows, Some(0), false),
            (_, Some(size)) => (&slot.rows, Some(size.of(area.height)), true),
            (tall, None) => (&slot.rows, tall, false),
        });
        let rows = sizes(&self.rows, area.height, rows.collect())?;
        let places = self.slots.iter().map(|slot| Rect {
            x: area.x + sum(&columns, 0..slot.cols.start),
            y: area.y + sum(&rows, 0..slot.rows.start),
            width: sum(&columns, slot.cols.clone()),
            height: sum(&rows, slot.rows.clone()),
        });
        let places: Vec<Rect> = places.collect();
        let fits = |(((slot, room), tall), place): (((&Slot, &Room), &Option<u16>), &Rect)| {
            let (width, height) = room.least.unwrap_or(slot.what.least());
            let height = tall.map_or(height, |tall| tall.min(height));
            // Las barras de sonido apagadas no ocupan nada.
            place.height == 0 && slot.what == What::Visualizer || place.width >= width && place.height >= height
        };
        slots().zip(&talls).zip(&places).all(fits).then_some(places)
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

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { x: 0, y: 0, width: 100, height: 40 };

    fn places(text: &str, area: Rect) -> Option<Vec<(What, [u16; 4])>> {
        let map = Map::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
        let tall = |what| match what {
            What::Player => Some(5),
            What::Keys => Some(1),
            What::Visualizer => Some(0),
            _ => None,
        };
        let room = |slot: &Slot| Room { width: slot.dress.width, height: slot.dress.height, least: None };
        let rooms: Vec<Room> = map.slots.iter().map(room).collect();
        let all = map.place(area, &rooms, |at, _| tall(map.slots[at].what))?;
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
            ("s = { ancho = 3 }\n===\nls", "s: ancho: no existe. Hay: shape"),
            ("s = { width = \"mucho\" }\n===\nls", "s: width: se esperaba un número de celdas"),
            ("l = { borders = \"raro\" }\n===\nl", "l: borde desconocido"),
            ("l = { align = \"arriba\" }\n===\nl", "l: align: no existe \"arriba\". Hay: left"),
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
