//! Cómo se viste cada sección de la pantalla: su forma, su fondo, su marco, su título, sus iconos… Se dice en
//! `[sections]` y, en una pantalla dibujada, también en su archivo. Manda lo primero.

use ratatui::style::Color;
use toml::{Table, Value};
use unicode_width::UnicodeWidthStr;

use super::map::What;
use super::{Align, Ink, Size, ink, known, text};
use crate::layout::{Borders, Icons, Listed, Shape};
use crate::theme::{BASIC, PARTS, Theme, over, readable};

/// Lo que se puede decir de una sección. `items`, las entradas de Library, va solo en la configuración.
pub const OPTIONS: [&str; 16] = [
    "shape",
    "icons",
    "background",
    "color",
    "accent",
    "borders",
    "border_color",
    "title",
    "title_align",
    "title_color",
    "selected_color",
    "align",
    "padding",
    "width",
    "height",
    "text",
];
/// Celdas que se pueden dejar libres a cada lado.
pub const MOST_PADDING: u16 = 8;

/// Lo que se ha dicho; lo demás es como siempre.
#[derive(Debug, Clone, Default)]
pub struct Dress {
    pub shape: Option<Shape>,
    pub icons: Option<Icons>,
    pub borders: Option<Borders>,
    pub title: Option<String>,
    pub title_align: Option<Align>,
    pub align: Option<Align>,
    pub padding: Option<u16>,
    pub width: Option<Size>,
    pub height: Option<Size>,
    pub text: Option<Vec<String>>,
    /// Por su nombre en `OPTIONS`.
    colors: Vec<(&'static str, Ink)>,
}

impl Dress {
    pub fn read(table: &Table, what: What) -> Result<Self, String> {
        known(table, &OPTIONS)?;
        fn one<T: Listed>(table: &Table, key: &str, allowed: impl Fn(T) -> bool) -> Result<Option<T>, String> {
            let Some(name) = text(table, key)? else { return Ok(None) };
            let known = || T::ALL.iter().filter(|(option, ..)| allowed(*option));
            let found = known().find(|(_, key, _)| *key == name).map(|(option, ..)| *option);
            found.map(Some).ok_or_else(|| {
                let all: Vec<&str> = known().map(|(_, key, _)| *key).collect();
                if all.is_empty() {
                    format!("{key}: aquí no se puede elegir")
                } else {
                    format!("{key}: no existe \"{name}\". Hay: {}", all.join(", "))
                }
            })
        }
        let side = |key: &str| match table.get(key) {
            None => Ok(None),
            Some(Value::Integer(n)) if (1..=500).contains(n) => Ok(Some(Size::Cells(*n as u16))),
            Some(Value::String(text)) if Size::read(text).is_some() => Ok(Size::read(text)),
            Some(_) => Err(format!("{key}: se esperaba un número de celdas, como 24, o una parte, como \"30%\"")),
        };
        let mut colors = Vec::new();
        for (key, _) in COLORS {
            colors.extend(ink(table, key)?.map(|ink| (key, ink)));
        }
        Ok(Self {
            shape: one(table, "shape", |shape| what.shapes().contains(&shape))?,
            icons: one(table, "icons", |_| true)?,
            borders: text(table, "borders")?.map(|name| Borders::try_from(name.to_owned())).transpose()?,
            title: text(table, "title")?.map(String::from),
            title_align: one(table, "title_align", |_| true)?,
            align: one(table, "align", |_| true)?,
            padding: match table.get("padding") {
                None => None,
                Some(Value::Integer(n)) if (0..=i64::from(MOST_PADDING)).contains(n) => Some(*n as u16),
                Some(_) => return Err(format!("padding: debe estar entre 0-{MOST_PADDING}")),
            },
            width: side("width")?,
            height: side("height")?,
            text: text(table, "text")?.map(|text| text.lines().map(String::from).collect()),
            colors,
        })
    }

    /// El mismo, con lo que diga `over` encima.
    pub fn under(&self, over: &Self) -> Self {
        let mut colors = self.colors.clone();
        colors.retain(|(key, _)| !over.colors.iter().any(|(other, _)| other == key));
        colors.extend(&over.colors);
        Self {
            shape: over.shape.or(self.shape),
            icons: over.icons.or(self.icons),
            borders: over.borders.clone().or(self.borders.clone()),
            title: over.title.clone().or(self.title.clone()),
            title_align: over.title_align.or(self.title_align),
            align: over.align.or(self.align),
            padding: over.padding.or(self.padding),
            width: over.width.or(self.width),
            height: over.height.or(self.height),
            text: over.text.clone().or(self.text.clone()),
            colors,
        }
    }

    /// Uno de sus colores.
    pub fn color(&self, key: &str) -> Option<Ink> {
        self.colors.iter().find(|(own, _)| *own == key).map(|(_, ink)| *ink)
    }

    /// Los del marco, si no dice cuáles.
    pub fn or_borders(mut self, borders: Option<Borders>) -> Self {
        self.borders = self.borders.or(borders);
        self
    }
}

/// Los colores de una sección, y las partes del tema que cambia cada uno. `color` depende de la sección.
const COLORS: [(&str, &[&str]); 6] = [
    ("background", &["background"]),
    ("accent", &["accent"]),
    ("color", &[]),
    ("border_color", &["border", "border_active"]),
    ("title_color", &["title"]),
    ("selected_color", &["selected"]),
];

/// Una sección, lista para dibujarla.
#[derive(Debug, Clone)]
pub struct Skin {
    pub what: What,
    /// El del programa con sus colores, si tiene alguno.
    theme: Option<Box<Theme>>,
    pub has_background: bool,
    /// Sin decir cuáles, los de siempre.
    pub borders: Option<Borders>,
    pub title: Option<String>,
    pub title_align: Align,
    /// Sin decir nada, donde vaya cada una.
    pub align: Option<Align>,
    pub padding: u16,
    shape: Option<Shape>,
    pub icons: Icons,
    pub width: Option<Size>,
    pub height: Option<Size>,
    pub text: Vec<String>,
}

impl Skin {
    pub fn new(what: What, dress: &Dress, theme: &Theme) -> Self {
        let mut colors: Vec<(usize, String)> = Vec::new();
        for (key, ink) in &dress.colors {
            let (_, parts) = COLORS.iter().find(|(own, _)| own == key).expect("salen de COLORS");
            let own = [what.color_part()];
            for part in if parts.is_empty() { &own } else { *parts } {
                let part = self::part(part);
                colors.push((part, written(*ink, part, theme)));
            }
        }
        let exact = |key| dress.color(key).map(|ink| ink.color(theme)).filter(|ink| matches!(ink, Color::Rgb(..)));
        // Encima de la fila elegida, blanco o negro: el del tema puede no leerse.
        if let Some(bar) = exact("selected_color") {
            colors.push((part("selected_text"), over(bar).to_string()));
        }
        // Y encima de un fondo propio, lo mismo con los que no se han elegido. De los de la terminal no se sabe si se
        // leen: solo se cambia el de las letras.
        if let Some(ground) = exact("background") {
            let own = theme.with(&colors);
            let basic = [("text", Some(own.text), 4.5), ("dim", own.dim().fg, 3.0), ("accent", own.accent().fg, 3.0)];
            for (name, color, least) in basic {
                let is_chosen = colors.iter().any(|(own, _)| *own == part(name));
                if let Some(color) = color.filter(|c| !is_chosen && (name == "text" || matches!(c, Color::Rgb(..)))) {
                    colors.push((part(name), readable(color, ground, least).to_string()));
                }
            }
        }
        let none = || Borders::try_from(String::from("none")).ok();
        Self {
            what,
            theme: (!colors.is_empty()).then(|| Box::new(theme.with(&colors))),
            has_background: dress.colors.iter().any(|(key, _)| *key == "background"),
            // Unas pocas letras no necesitan un marco, salvo que se pida.
            borders: dress.borders.clone().or_else(|| if what.is_plain() { none() } else { None }),
            title: dress.title.clone(),
            title_align: dress.title_align.unwrap_or_default(),
            align: dress.align,
            padding: dress.padding.unwrap_or(0),
            shape: dress.shape,
            icons: dress.icons.unwrap_or(Icons::None),
            width: dress.width,
            height: dress.height,
            text: dress.text.clone().unwrap_or_default(),
        }
    }

    pub fn theme<'a>(&'a self, theme: &'a Theme) -> &'a Theme {
        self.theme.as_deref().unwrap_or(theme)
    }

    /// El mismo, sin marco si no se ha pedido.
    pub fn or_bare(&self) -> Self {
        let bare = || Borders::try_from(String::from("none")).ok();
        Self { borders: self.borders.clone().or_else(bare), ..self.clone() }
    }

    /// El mismo para un segundo cuadro, sin título.
    pub fn untitled(&self) -> Self {
        Self { title: Some(String::new()), ..self.clone() }
    }

    pub fn shape(&self) -> Option<Shape> {
        self.shape.or(self.what.shapes().first().copied())
    }

    /// Si va sin marco. Con botones, el marco es el de cada uno.
    pub fn is_bare(&self) -> bool {
        self.shape() == Some(Shape::Buttons) || self.borders.as_ref().is_some_and(|borders| borders.name == "none")
    }

    /// El título que se verá, si lo de siempre es `title`.
    pub fn title(&self, title: &str) -> String {
        let usual = match self.what.icon(self.icons) {
            icon if icon.is_empty() || title.is_empty() => title.into(),
            icon => format!("{icon} {title}"),
        };
        self.title.as_ref().map_or_else(|| usual.clone(), |own| own.replace("{}", &usual))
    }

    /// Las filas que se lleva el marco o, sin él, el título, si lo de siempre es `title`.
    pub fn edge(&self, title: &str) -> u16 {
        if self.is_bare() { u16::from(!self.title(title).is_empty()) } else { 2 }
    }

    /// Lo que se llevan a lo ancho el marco y los huecos.
    pub fn sides(&self) -> u16 {
        2 * self.padding + if self.is_bare() { 0 } else { 2 }
    }

    /// Lo que mide el texto más largo.
    pub fn widest(&self) -> u16 {
        self.text.iter().map(|line| line.width() as u16).max().unwrap_or(0)
    }
}

/// La posición de un color en `PARTS`.
fn part(name: &str) -> usize {
    PARTS.iter().position(|(own, ..)| *own == name).expect("está en PARTS")
}

/// Un color de una sección, tal como lo entiende el tema para esa parte.
fn written(ink: Ink, part: usize, theme: &Theme) -> String {
    match ink {
        Ink::Part(named) if named < BASIC && part >= BASIC => PARTS[named].0.into(),
        ink => ink.color(theme).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::theme::{BUILT_IN, contrast};

    fn dress(toml: &str, what: What) -> Result<Dress, String> {
        Dress::read(&toml.parse().unwrap(), what)
    }

    #[test]
    fn what_a_section_says_wins_over_the_screen() {
        let theme = Config::parse("[theme]\nname = \"nord\"").unwrap().theme;
        let below = dress("title = \"Uno\"\nbackground = \"#010203\"\nborders = \"double\"", What::Queue).unwrap();
        let over = dress("title = \"♫ {}\"\nborder_color = \"#ff0000\"\nshape = \"two\"", What::Queue).unwrap();
        let skin = Skin::new(What::Queue, &below.under(&over), &theme);
        assert_eq!((&*skin.title("Cola"), skin.shape(), skin.edge("Cola")), ("♫ Cola", Some(Shape::Two), 2));
        let own = skin.theme(&theme);
        assert_eq!((own.background, own.border.fg), (Color::Rgb(1, 2, 3), Some(Color::Rgb(255, 0, 0))));
        assert_eq!(own.text, theme.text);
        assert!(skin.has_background);
        // Sin decir nada, nada cambia.
        let plain = Skin::new(What::Queue, &Dress::default(), &theme);
        assert!(plain.theme.is_none() && plain.shape() == Some(Shape::List) && !plain.is_bare());
    }

    #[test]
    fn colors_follow_the_theme_by_name() {
        for name in ["terminal", "nord", "claro"] {
            let theme = Config::parse(&format!("[theme]\nname = \"{name}\"")).unwrap().theme;
            let toml = "background = \"accent\"\ncolor = \"background\"\nborder_color = \"dim\"\naccent = \"progress\"";
            let skin = Skin::new(What::List, &dress(toml, What::List).unwrap(), &theme);
            let own = skin.theme(&theme);
            assert_eq!(Some(own.background), theme.accent().fg, "{name}");
            assert_eq!(own.text, theme.background, "{name}");
        }
    }

    #[test]
    fn the_chosen_row_can_always_be_read() {
        let theme = Config::parse("").unwrap().theme;
        let text = |color: &str| {
            let dress = dress(&format!("selected_color = \"{color}\""), What::Sections).unwrap();
            Skin::new(What::Sections, &dress, &theme).theme(&theme).selected
        };
        let (dark, light) = (text("#1d3d60"), text("#ffd27f"));
        assert_eq!((dark.bg, dark.fg), (Some(Color::Rgb(0x1d, 0x3d, 0x60)), Some(Color::Rgb(255, 255, 255))));
        assert_eq!(light.fg, Some(Color::Rgb(0x10, 0x10, 0x10)));
    }

    #[test]
    fn letters_can_be_read_on_any_ground() {
        for (name, _) in BUILT_IN {
            let theme = Config::parse(&format!("[theme]\nname = \"{name}\"")).unwrap().theme;
            for ground in ["#000000", "#0f0f0f", "#1d3d60", "#777777", "#a8480f", "#f3e3c3", "#ffffff"] {
                let toml = format!("background = \"{ground}\"");
                let skin = Skin::new(What::Sections, &dress(&toml, What::Sections).unwrap(), &theme);
                let own = skin.theme(&theme);
                assert!(contrast(own.text, own.background) >= Some(4.4), "{name} sobre {ground}: {}", own.text);
                for color in [own.dim().fg, own.accent().fg].into_iter().flatten() {
                    let got = contrast(color, own.background);
                    assert!(got.is_none_or(|got| got >= 3.0), "{name} sobre {ground}: {color}");
                }
            }
            // Los que ya se leen, y los que elige la persona, no cambian.
            let same = format!("background = \"{}\"", theme.background);
            let skin = Skin::new(What::Sections, &dress(&same, What::Sections).unwrap(), &theme);
            assert_eq!((skin.theme(&theme).text, skin.theme(&theme).accent()), (theme.text, theme.accent()), "{name}");
            let own = dress("background = \"#101010\"\ncolor = \"#202020\"", What::Sections).unwrap();
            assert_eq!(Skin::new(What::Sections, &own, &theme).theme(&theme).text, Color::Rgb(32, 32, 32), "{name}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (toml, what, expected) in [
            ("shape = \"cards\"", What::Sections, "shape: no existe \"cards\". Hay: list, nav, buttons, icons"),
            ("shape = \"list\"", What::Player, "shape: aquí no se puede elegir"),
            ("fondo = \"red\"", What::List, "fondo: no existe. Hay: shape"),
            ("background = \"rojizo\"", What::List, "background: color desconocido"),
            ("padding = 40", What::List, "padding: debe estar entre 0-8"),
            ("title_align = \"arriba\"", What::List, "Hay: left, center, right"),
        ] {
            let error = dress(toml, what).unwrap_err();
            assert!(error.contains(expected), "{toml} -> {error}");
        }
    }
}
