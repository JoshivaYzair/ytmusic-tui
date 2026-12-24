//! Las secciones de la pantalla tal como las dice la configuración: cómo se viste cada una, y los nombres, los
//! iconos y el orden de las entradas de Library.

use toml::{Table, Value};
use unicode_width::UnicodeWidthStr;

use crate::design::Dress;
use crate::design::map::What;
use crate::layout::{Icons, repeated};

/// Las entradas de Library, en el orden de `app::Section::ALL`, y cada una de tus playlists: su nombre en la
/// configuración, el que se ve y sus iconos, en el orden de `Icons`.
pub const ENTRIES: [(&str, &str, [&str; 3]); 10] = [
    ("home", "Home", ["⌂", "🏠", "\u{f015}"]),
    ("search", "Search", ["⌕", "🔍", "\u{f002}"]),
    ("explore", "Explore", ["◊", "🧭", "\u{f14e}"]),
    ("library", "Your Library", ["▤", "📚", "\u{f02d}"]),
    ("liked", "Liked Songs", ["♥", "💜", "\u{f004}"]),
    ("recent", "Recently Played", ["◔", "🕘", "\u{f1da}"]),
    ("playlists", "Playlists", ["♫", "🎶", "\u{f03a}"]),
    ("albums", "Albums", ["◉", "💿", "\u{f192}"]),
    ("artists", "Artists", ["☻", "🎤", "\u{f130}"]),
    ("playlist", "", ["♪", "🎵", "\u{f001}"]),
];
/// Las de Library; la última es la de las playlists.
pub const OWN: usize = ENTRIES.len() - 1;
/// Lo que puede medir un icono, y un nombre.
const MOST_ICON: usize = 4;
const MOST_NAME: usize = 40;

#[derive(Debug, Clone)]
pub struct Sections {
    dress: Vec<Dress>,
    /// Las entradas que se ven, por su posición en `ENTRIES`.
    pub items: Vec<usize>,
    names: Vec<String>,
    icons: Vec<String>,
}

impl Sections {
    /// Lee `[sections]`, `[names]` e `[icons]`.
    pub fn new(sections: &Table, names: &Table, icons: &Table) -> Result<Self, String> {
        let known = |key: &str| What::SECTIONS.iter().any(|(_, own, ..)| *own == key);
        if let Some(key) = sections.keys().find(|key| !known(key)) {
            let all = What::SECTIONS.map(|(_, key, ..)| key).join(", ");
            return Err(format!("sections.{key}: no existe. Hay: {all}"));
        }
        let mut items = Vec::new();
        let mut dress = Vec::new();
        for (what, key, table, _) in What::SECTIONS {
            let mut own = match sections.get(key) {
                None => Table::new(),
                Some(Value::Table(own)) => own.clone(),
                Some(_) => return Err(format!("{table}: se esperaba una tabla: [{table}]")),
            };
            if what == What::Sections {
                items = read_items(own.remove("items")).map_err(|e| format!("{table}.items: {e}"))?;
            }
            dress.push(Dress::read(&own, what).map_err(|e| format!("{table}.{e}"))?);
        }
        Ok(Self {
            dress,
            items,
            names: read_texts(names, OWN, MOST_NAME).map_err(|e| format!("names.{e}"))?,
            icons: read_texts(icons, ENTRIES.len(), MOST_ICON).map_err(|e| format!("icons.{e}"))?,
        })
    }

    pub fn of(&self, what: What) -> &Dress {
        &self.dress[What::SECTIONS.iter().position(|(own, ..)| *own == what).unwrap_or(0)]
    }

    /// Cómo se llama una entrada.
    pub fn name(&self, entry: usize) -> &str {
        if self.names[entry].is_empty() { ENTRIES[entry].1 } else { &self.names[entry] }
    }

    /// El que ha puesto la persona, o vacío.
    pub fn own_icon(&self, entry: usize) -> &str {
        &self.icons[entry]
    }

    /// El icono de una entrada, o de una playlist con `OWN`; puede no tener.
    pub fn icon(&self, entry: usize, icons: Icons) -> &str {
        match (&*self.icons[entry], icons) {
            ("", Icons::None) => "",
            ("", icons) => ENTRIES[entry].2[icons as usize - 1],
            (own, _) => own,
        }
    }
}

fn read_items(value: Option<Value>) -> Result<Vec<usize>, String> {
    let all = || ENTRIES[..OWN].iter().map(|(key, ..)| *key).collect::<Vec<_>>().join(", ");
    let Some(Value::Array(list)) = value else { return Err(format!("se esperaba una lista de: {}", all())) };
    let one = |value: &Value| {
        let name = value.as_str().ok_or("cada una va entre comillas")?;
        let at = ENTRIES[..OWN].iter().position(|(key, ..)| *key == name);
        at.ok_or_else(|| format!("no existe \"{name}\". Hay: {}", all()))
    };
    let items = list.iter().map(one).collect::<Result<Vec<_>, _>>()?;
    match repeated(&items) {
        Some(twice) => Err(format!("\"{}\" está dos veces", ENTRIES[*twice].0)),
        None if items.is_empty() => {
            Err("tiene que haber una al menos; para quitarla entera, quítala de su lado".into())
        }
        None => Ok(items),
    }
}

/// Un texto por entrada, de las `len` primeras.
fn read_texts(table: &Table, len: usize, most: usize) -> Result<Vec<String>, String> {
    if let Some(key) = table.keys().find(|key| !ENTRIES[..len].iter().any(|(own, ..)| own == key)) {
        let all: Vec<&str> = ENTRIES[..len].iter().map(|(key, ..)| *key).collect();
        return Err(format!("{key}: no existe. Hay: {}", all.join(", ")));
    }
    let one = |(key, ..): &(&str, _, _)| match table.get(*key) {
        None => Ok(String::new()),
        Some(Value::String(text)) if text.width() <= most && !text.contains(char::is_control) => Ok(text.clone()),
        Some(_) => Err(format!("{key}: se esperaba un texto de {most} celdas como mucho")),
    };
    ENTRIES[..len].iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn every_entry_has_its_icons() {
        for (name, _, [simple, emoji, nerd]) in ENTRIES {
            assert_eq!([simple.width(), emoji.width(), nerd.width()], [1, 2, 1], "{name}");
        }
        let c = Config::parse("[icons]\nhome = \"H\"\n[names]\nhome = \"Inicio\"").unwrap().sections;
        assert_eq!((c.name(0), c.icon(0, Icons::Emoji), c.icon(0, Icons::None)), ("Inicio", "H", "H"));
        assert_eq!((c.name(1), c.icon(1, Icons::Emoji), c.icon(1, Icons::None)), ("Search", "🔍", ""));
        assert_eq!(c.items, (0..OWN).collect::<Vec<_>>());
    }

    #[test]
    fn mistakes_are_named() {
        for (toml, expected) in [
            ("[sections.libreria]\nshape = \"nav\"", "sections.libreria: no existe. Hay: library, playlists"),
            ("[sections.library]\nforma = \"nav\"", "sections.library.forma: no existe"),
            ("[sections.library]\nitems = [\"casa\"]", "sections.library.items: no existe \"casa\". Hay: home"),
            ("[sections.library]\nitems = [\"home\", \"home\"]", "\"home\" está dos veces"),
            ("[sections.library]\nitems = []", "tiene que haber una al menos"),
            ("[sections.queue]\nitems = [\"home\"]", "sections.queue.items: no existe"),
            ("[icons]\nhome = \"demasiado\"", "icons.home: se esperaba"),
            ("[names]\nplaylist = \"x\"", "names.playlist: no existe"),
        ] {
            let error = Config::parse(toml).unwrap_err();
            assert!(error.contains(expected), "{toml} -> {error}");
        }
    }
}
