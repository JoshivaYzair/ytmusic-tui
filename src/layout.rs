//! El aspecto que no es color: dónde va cada panel, los símbolos y las animaciones. Todo sale de la
//! configuración o de un tema.

use ratatui::symbols::border;
use serde::Deserialize;
use unicode_width::UnicodeWidthStr;

/// Las piezas de la pantalla, de arriba abajo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Row {
    Search,
    Panels,
    Visualizer,
    Player,
}

impl Row {
    pub fn name(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Panels => "panels",
            Self::Visualizer => "visualizer",
            Self::Player => "player",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Panel {
    Sidebar,
    Content,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerSize {
    /// Un cuadro con el título, el artista y la barra.
    Full,
    /// Todo en una línea.
    Compact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    Number,
    Title,
    Artist,
    Album,
    Duration,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub rows: Vec<Row>,
    pub panels: Vec<Panel>,
    /// En celdas; con 0 depende del ancho de la ventana.
    pub sidebar_width: u16,
    pub player: PlayerSize,
    pub borders: Borders,
    pub columns: Vec<Column>,
}

impl Layout {
    pub fn check(&self) -> Result<(), String> {
        once("layout.rows", &self.rows, Row::Panels, "panels")?;
        once("layout.panels", &self.panels, Panel::Content, "content")?;
        once("layout.columns", &self.columns, Column::Title, "title")
    }
}

/// Comprueba que `list` no repite nada y que tiene lo imprescindible.
fn once<T: PartialEq>(name: &str, list: &[T], needed: T, text: &str) -> Result<(), String> {
    if !list.contains(&needed) {
        return Err(format!("{name}: tiene que estar \"{text}\""));
    }
    let repeated = list.iter().enumerate().any(|(i, item)| list[..i].contains(item));
    if repeated { Err(format!("{name}: hay algo repetido")) } else { Ok(()) }
}

/// Las líneas de los cuadros: un estilo por su nombre o los ocho caracteres que se quieran usar.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Borders {
    pub name: String,
    /// Empiezan arriba a la izquierda y siguen las agujas del reloj.
    symbols: [String; 8],
}

impl Borders {
    /// Nombre en la configuración, nombre en el menú y caracteres.
    pub const ALL: [(&str, &str, &str); 6] = [
        ("rounded", "redondeados", "╭─╮│╯─╰│"),
        ("plain", "finos", "┌─┐│┘─└│"),
        ("thick", "gruesos", "┏━┓┃┛━┗┃"),
        ("double", "dobles", "╔═╗║╝═╚║"),
        ("ascii", "de texto", "+-+|+-+|"),
        ("none", "ninguno", "        "),
    ];

    pub fn set(&self) -> border::Set<'_> {
        let [
            top_left,
            horizontal_top,
            top_right,
            vertical_right,
            bottom_right,
            horizontal_bottom,
            bottom_left,
            vertical_left,
        ] = self.symbols.each_ref().map(String::as_str);
        border::Set {
            top_left,
            top_right,
            bottom_left,
            bottom_right,
            vertical_left,
            vertical_right,
            horizontal_top,
            horizontal_bottom,
        }
    }
}

impl TryFrom<String> for Borders {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        let symbols = Self::ALL.iter().find(|(n, ..)| *n == name).map_or(&*name, |(.., symbols)| symbols);
        let symbols: Vec<String> = symbols.chars().map(String::from).collect();
        let names = || Self::ALL.map(|(n, ..)| n).join(", ");
        match <[String; 8]>::try_from(symbols) {
            Ok(symbols) if symbols.iter().all(|s| s.width() == 1) => Ok(Self { name, symbols }),
            _ => Err(format!("borde desconocido: \"{name}\". Hay: {}, u ocho caracteres como \"╭─╮│╯─╰│\"", names())),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Symbols {
    /// La sección elegida en la barra lateral.
    pub selected: String,
    /// Lo que se pone delante de una canción que gusta.
    pub like: String,
    pub playing: String,
    pub paused: String,
    pub stopped: String,
    pub loading: String,
    pub failed: String,
    pub progress: String,
    pub progress_rest: String,
    /// El punto por el que va la canción; vacío, ninguno.
    pub progress_head: String,
}

impl Symbols {
    pub fn check(&self) -> Result<(), String> {
        let any = [
            ("selected", &self.selected),
            ("like", &self.like),
            ("playing", &self.playing),
            ("paused", &self.paused),
            ("stopped", &self.stopped),
            ("loading", &self.loading),
            ("failed", &self.failed),
        ];
        if let Some((name, _)) = any.into_iter().find(|(_, s)| s.width() > 2 || s.contains(char::is_control)) {
            return Err(format!("symbols.{name}: puede ocupar dos celdas como mucho"));
        }
        let cells = [
            ("progress", &self.progress, 1..=1),
            ("progress_rest", &self.progress_rest, 1..=1),
            ("progress_head", &self.progress_head, 0..=1),
        ];
        match cells.into_iter().find(|(_, s, widths)| !widths.contains(&s.width()) || s.contains(char::is_control)) {
            Some((name, ..)) => Err(format!("symbols.{name}: tiene que ocupar una celda")),
            None => Ok(()),
        }
    }
}

/// Lo que se mueve. Apagado, o sin nada que suene ni cargue, no despierta a la aplicación.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animations {
    pub enabled: bool,
    pub fps: u32,
    /// Fotogramas de la canción que suena y de lo que está cargando; vacío, el símbolo de siempre.
    pub playing: Vec<String>,
    pub loading: Vec<String>,
    /// El degradado del borde activo da vueltas.
    pub border: bool,
    /// Los títulos que no caben en el reproductor se desplazan.
    pub titles: bool,
    /// Las listas aparecen fila a fila.
    pub lists: bool,
}

impl Animations {
    pub fn check(&self) -> Result<(), String> {
        for (name, frames) in [("playing", &self.playing), ("loading", &self.loading)] {
            if frames.len() > 60 || frames.iter().any(|f| f.width() > 2 || f.contains(char::is_control)) {
                return Err(format!("animations.{name}: hasta 60 fotogramas de dos celdas como mucho"));
            }
        }
        Ok(())
    }
}

/// La forma de las barras del visualizador.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bars {
    Bars,
    /// Crecen hacia arriba y hacia abajo desde el centro.
    Mirror,
    /// Partidas en segmentos, como las de un equipo de música.
    Leds,
    /// Solo la punta.
    Line,
}

impl Bars {
    pub const ALL: [(Self, &str, &str); 4] = [
        (Self::Bars, "bars", "barras"),
        (Self::Mirror, "mirror", "espejo"),
        (Self::Leds, "leds", "segmentos"),
        (Self::Line, "line", "línea"),
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn borders_have_a_name_or_eight_characters() {
        let own = Borders::try_from("abcdefgh".to_owned()).unwrap();
        let set = own.set();
        assert_eq!([set.top_left, set.horizontal_top, set.top_right, set.vertical_right], ["a", "b", "c", "d"]);
        assert_eq!([set.bottom_right, set.horizontal_bottom, set.bottom_left, set.vertical_left], ["e", "f", "g", "h"]);
        for (name, ..) in Borders::ALL {
            Borders::try_from(name.to_owned()).unwrap();
        }
        for bad in ["redondo", "╭─╮│╯─╰", "夜夜夜夜夜夜夜夜", ""] {
            assert!(Borders::try_from(bad.to_owned()).unwrap_err().contains("rounded"), "{bad}");
        }
    }

    #[test]
    fn what_cannot_be_drawn_is_named() {
        for (toml, expected) in [
            ("[layout]\nrows = [\"player\"]", "layout.rows: tiene que estar \"panels\""),
            ("[layout]\nrows = [\"panels\", \"panels\"]", "layout.rows: hay algo repetido"),
            ("[layout]\nrows = [\"panels\", \"letras\"]", "visualizer"),
            ("[layout]\npanels = [\"sidebar\"]", "\"content\""),
            ("[layout]\ncolumns = []", "\"title\""),
            ("[layout]\nsidebar_width = 5", "layout.sidebar_width"),
            ("[symbols]\nprogress = \"夜\"", "symbols.progress"),
            ("[symbols]\nprogress = \"\"", "symbols.progress"),
            ("[symbols]\nlike = \"me gusta\"", "symbols.like"),
            ("[animations]\nplaying = [\"larguísimo\"]", "animations.playing"),
            ("[animations]\nfps = 0", "animations.fps"),
            ("[visualizer]\nbar_width = 0", "visualizer.bar_width"),
        ] {
            let error = Config::parse(toml).unwrap_err();
            assert!(error.contains(expected), "{toml:?} -> {error}");
        }
    }
}
