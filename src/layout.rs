//! El aspecto que no es color: dónde va cada panel, los símbolos y las animaciones. Todo sale de la
//! configuración o de un tema.

use ratatui::symbols::border;
use serde::Deserialize;
use unicode_width::UnicodeWidthStr;

use crate::art::{self, Border};
use crate::design::Align;
use crate::design::map::What;
use crate::scene;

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
    /// Las secciones de cada lado de la lista, de arriba abajo.
    pub top: Vec<What>,
    pub left: Vec<What>,
    pub right: Vec<What>,
    pub bottom: Vec<What>,
    /// Lo que miden las de los lados, en celdas; con 0 depende del ancho de la ventana.
    pub sidebar_width: u16,
    /// El plano de la pantalla. Con el de siempre mandan los cuatro lados.
    pub screen: Pick<Screens>,
    pub player: Pick<Decks>,
    pub borders: Borders,
    pub columns: Vec<Column>,
}

impl Layout {
    pub fn check(&self) -> Result<(), String> {
        let all: Vec<What> = Side::ALL.iter().flat_map(|side| self.side(*side)).copied().collect();
        if let Some(twice) = repeated(&all) {
            return Err(format!("layout: \"{}\" está en dos sitios", twice.key()));
        }
        if !self.columns.contains(&Column::Title) {
            return Err("layout.columns: tiene que estar \"title\"".into());
        }
        repeated(&self.columns).map_or(Ok(()), |_| Err("layout.columns: hay algo repetido".into()))
    }

    pub fn side(&self, side: Side) -> &[What] {
        match side {
            Side::Top => &self.top,
            Side::Left => &self.left,
            Side::Right => &self.right,
            Side::Bottom => &self.bottom,
        }
    }

    /// En qué lado está una sección, y en qué puesto.
    pub fn find(&self, what: What) -> Option<(Side, usize)> {
        Side::ALL.into_iter().find_map(|side| Some((side, self.side(side).iter().position(|own| *own == what)?)))
    }
}

/// Los lados de la lista de canciones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Left,
    Right,
    Bottom,
}

impl Side {
    pub const ALL: [Self; 4] = [Self::Top, Self::Left, Self::Right, Self::Bottom];

    /// Su nombre en `[layout]`.
    pub fn key(self) -> &'static str {
        ["top", "left", "right", "bottom"][self as usize]
    }

    pub fn text(self) -> &'static str {
        ["arriba", "a la izquierda", "a la derecha", "abajo"][self as usize]
    }

    /// Si las secciones van ahí una debajo de otra en una columna.
    pub fn is_column(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Lo primero que sale dos veces.
pub fn repeated<T: PartialEq>(list: &[T]) -> Option<&T> {
    list.iter().enumerate().find(|(i, item)| list[..*i].contains(item)).map(|(_, item)| item)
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
    /// Los del buscador, según lo que sea cada fila.
    pub search: String,
    pub song: String,
    pub list: String,
    pub section: String,
    pub order: String,
    pub progress: String,
    pub progress_rest: String,
    /// El punto por el que va la canción; vacío, ninguno.
    pub progress_head: String,
    /// Los de los botones del reproductor.
    pub play: String,
    pub pause: String,
    pub previous: String,
    pub next: String,
    pub back: String,
    pub forward: String,
    pub shuffle: String,
    pub repeat: String,
    pub repeat_one: String,
    pub unlike: String,
    pub quieter: String,
    pub louder: String,
    pub queue: String,
    pub save: String,
    pub menu: String,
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
            ("search", &self.search),
            ("song", &self.song),
            ("list", &self.list),
            ("section", &self.section),
            ("order", &self.order),
        ];
        if let Some((name, _)) = any.into_iter().find(|(_, s)| s.width() > 2 || s.contains(char::is_control)) {
            return Err(format!("symbols.{name}: puede ocupar dos celdas como mucho"));
        }
        let buttons = [
            ("play", &self.play),
            ("pause", &self.pause),
            ("previous", &self.previous),
            ("next", &self.next),
            ("back", &self.back),
            ("forward", &self.forward),
            ("shuffle", &self.shuffle),
            ("repeat", &self.repeat),
            ("repeat_one", &self.repeat_one),
            ("unlike", &self.unlike),
            ("quieter", &self.quieter),
            ("louder", &self.louder),
            ("queue", &self.queue),
            ("save", &self.save),
            ("menu", &self.menu),
        ];
        let bad = |s: &str| !(1..=5).contains(&s.width()) || s.contains(char::is_control);
        if let Some((name, _)) = buttons.into_iter().find(|(_, s)| bad(s)) {
            return Err(format!("symbols.{name}: tiene que ocupar de una a cinco celdas"));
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

/// Lo que se mueve. Apagado, o sin nada que suene, cargue ni cambie, no despierta a la aplicación.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animations {
    pub enabled: bool,
    /// Los colores cambian poco a poco, y las barras no van a saltos.
    pub smooth: bool,
    /// Los cuadros por segundo de los símbolos y de los dibujos hechos por cuadros.
    pub symbols_speed: u32,
    /// Los de la canción que suena y de lo que está cargando; vacío, el símbolo de siempre.
    pub playing: Vec<String>,
    pub loading: Vec<String>,
    /// El degradado del borde activo da vueltas.
    pub border: bool,
    /// Una fórmula que dice qué parte del degradado le toca a cada punto del borde; vacía, da vueltas.
    pub border_color: String,
    /// Los títulos que no caben en el reproductor se desplazan.
    pub titles: bool,
    /// Letras por segundo.
    pub titles_speed: u32,
    /// El dibujo que se ve mientras carga una sección.
    pub loader: Pick<Loader>,
    /// Los fotogramas de uno propio, cada uno con sus líneas.
    pub loader_frames: Vec<String>,
}

impl Animations {
    pub fn check(&self) -> Result<(), String> {
        for (name, frames) in [("playing", &self.playing), ("loading", &self.loading)] {
            if frames.len() > 60 || frames.iter().any(|f| f.width() > 2 || f.contains(char::is_control)) {
                return Err(format!("animations.{name}: hasta 60 fotogramas de dos celdas como mucho"));
            }
        }
        if !self.border_color.is_empty() {
            Border::new(&self.border_color).map_err(|e| format!("animations.border_color: {e}"))?;
        }
        let bad = |frame: &String| frame.lines().count() > 20 || frame.lines().any(|l| l.contains(char::is_control));
        if self.loader_frames.len() > 120 || self.loader_frames.iter().any(bad) {
            return Err("animations.loader_frames: hasta 120 fotogramas de 20 líneas como mucho".into());
        }
        Ok(())
    }
}

/// Lo que se elige de una lista.
pub trait Listed: Copy + PartialEq + 'static {
    /// Cada opción, con su nombre en la configuración y en el menú.
    const ALL: &'static [(Self, &'static str, &'static str)];

    /// Cómo se escribe en la configuración.
    fn key(self) -> &'static str {
        Self::ALL.iter().find(|(option, ..)| *option == self).map_or("", |(_, key, _)| key)
    }

    /// Su nombre en el menú.
    fn text(self) -> &'static str {
        Self::ALL.iter().find(|(option, ..)| *option == self).map_or("", |(.., text)| text)
    }
}

/// Una de las animaciones que vienen incluidas o el archivo de una de la persona.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub enum Pick<T: Listed> {
    Known(T),
    /// Tal como se escribe en la configuración.
    File(String),
}

impl<T: Listed> TryFrom<String> for Pick<T> {
    type Error = String;

    fn try_from(name: String) -> Result<Self, String> {
        if scene::is_file(&name) {
            return Ok(Self::File(name));
        }
        let known = T::ALL.iter().find(|(_, key, _)| *key == name);
        known.map(|(option, ..)| Self::Known(*option)).ok_or_else(|| {
            let all: Vec<&str> = T::ALL.iter().map(|(_, key, _)| *key).collect();
            format!("no existe \"{name}\". Hay: {}, o un archivo .{}", all.join(", "), art::FILE)
        })
    }
}

impl<T: Listed> Pick<T> {
    pub fn known(&self) -> Option<T> {
        if let Self::Known(option) = self { Some(*option) } else { None }
    }

    pub fn file(&self) -> Option<&str> {
        if let Self::File(name) = self { Some(name) } else { None }
    }

    /// Cómo se escribe en la configuración.
    pub fn key(&self) -> &str {
        match self {
            Self::File(name) => name,
            Self::Known(now) => now.key(),
        }
    }

    /// Su nombre en el menú.
    pub fn text(&self) -> &str {
        match self {
            Self::File(name) => file_name(name),
            Self::Known(now) => now.text(),
        }
    }
}

/// El nombre de un archivo sin su carpeta ni su terminación.
pub fn file_name(file: &str) -> &str {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    name.rsplit_once('.').map_or(name, |(name, _)| name)
}

/// Una lista de opciones con su nombre en la configuración y en el menú.
macro_rules! options {
    ($(#[$doc:meta])* $name:ident { $($(#[$about:meta])* $option:ident: $key:literal, $text:literal;)+ }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
        pub enum $name {
            $($(#[$about])* #[serde(rename = $key)] $option,)+
        }

        impl Listed for $name {
            const ALL: &'static [(Self, &'static str, &'static str)] = &[$((Self::$option, $key, $text)),+];
        }
    };
}

options! {
    /// Los planos de la pantalla.
    Screens {
        /// La de los cuatro lados de `[layout]`.
        Classic: "classic", "clásica";
        Columns: "columns", "dos columnas";
        Wide: "wide", "tres columnas";
        Cover: "cover", "portada grande";
        Minimal: "minimal", "mínima";
        /// La lista y, a la derecha, la letra de lo que suena.
        Lyrics: "lyrics", "con la letra";
        /// Library en una línea y las canciones en tarjetas.
        Nav: "nav", "con el menú arriba";
    }
}

options! {
    /// Las formas de las secciones. Cada una tiene las suyas: las de `What::shapes`.
    Shape {
        List: "list", "lista";
        /// Todo seguido, como en la cabecera de una página.
        Nav: "nav", "en una línea";
        /// Cada cosa en su botón.
        Buttons: "buttons", "botones";
        Icons: "icons", "solo iconos";
        Table: "table", "tabla";
        /// El título y, debajo, el artista.
        Two: "two", "dos líneas";
        /// Cada canción con su miniatura encima.
        Cards: "cards", "tarjetas";
        Line: "line", "una línea";
        Image: "image", "solo la imagen";
        Below: "below", "con el título debajo";
        Beside: "beside", "con el título al lado";
        /// Todas las líneas que caben.
        All: "all", "entera";
        /// La que suena y la siguiente.
        Pair: "pair", "la línea y la siguiente";
    }
}

options! {
    /// Los iconos de las entradas de una sección. Los de `[icons]` mandan sobre todos.
    Icons {
        None: "none", "no";
        /// Con las letras que tiene cualquier tipo de letra.
        Simple: "simple", "símbolos";
        Emoji: "emoji", "emojis";
        /// Los de un tipo de letra con iconos: Nerd Fonts.
        Nerd: "nerd", "Nerd Font";
    }
}

options! {
    /// Los diseños del reproductor.
    Decks {
        /// Un cuadro con el título, el artista y la barra.
        Full: "full", "completo";
        /// Todo en una línea.
        Compact: "compact", "una línea";
        Card: "card", "tarjeta";
        Buttons: "buttons", "con botones";
        Center: "center", "centrado";
        Slim: "slim", "fino";
        Cassette: "cassette", "casete";
        /// La línea que suena y la que viene después.
        Lyrics: "lyrics", "con la letra";
    }
}

options! {
    /// La forma de las barras del visualizador.
    Bars {
        Bars: "bars", "barras";
        /// Crecen hacia arriba y hacia abajo desde el centro.
        Mirror: "mirror", "espejo";
        /// Partidas en segmentos, como las de un equipo de música.
        Leds: "leds", "segmentos";
        /// Solo la punta.
        Line: "line", "línea";
    }
}

options! {
    /// Lo que se ve al pasar de una cosa a otra.
    Transition {
        None: "none", "no";
        /// Uno de los demás cada vez.
        Random: "random", "al azar";
        /// De izquierda a derecha, con un borde de puntos.
        Wipe: "wipe", "barrido";
        /// Se abre desde el centro.
        Curtain: "curtain", "cortina";
        Blinds: "blinds", "persiana";
        /// Lo nuevo empuja a lo de antes hacia un lado.
        Slide: "slide", "deslizar";
        /// Lo mismo, hacia arriba.
        Rise: "rise", "subir";
        /// Celda a celda, sin orden.
        Dissolve: "dissolve", "disolver";
        /// Las letras cambian sin parar hasta dar con la suya.
        Decode: "decode", "descifrar";
        /// Caen columnas de letras.
        Rain: "rain", "lluvia de código";
        Glitch: "glitch", "interferencia";
        /// Un círculo que crece.
        Iris: "iris", "círculo";
        /// Unas llamas que suben.
        Fire: "fire", "fuego";
        /// Como si se escribiera.
        Type: "type", "máquina de escribir";
    }
}

options! {
    /// El dibujo que se ve mientras carga una sección.
    Loader {
        /// Solo el símbolo de siempre.
        None: "none", "no";
        Cassette: "cassette", "casete";
        Vinyl: "vinyl", "vinilo";
        Equalizer: "equalizer", "ecualizador";
        Wave: "wave", "onda";
        Radar: "radar", "radar";
        /// Las filas que van a aparecer, en gris.
        Skeleton: "skeleton", "lista en gris";
        /// Los fotogramas de `loader_frames`.
        Own: "own", "el tuyo";
    }
}

options! {
    /// Cómo se dibuja el volumen.
    Meter {
        /// Cada línea, más alta que la anterior.
        Stairs: "stairs", "escalera";
        Bars: "bars", "líneas";
        Blocks: "blocks", "bloques";
        /// Una línea con un mando.
        Slider: "slider", "mando";
        Dots: "dots", "puntos";
        Ascii: "ascii", "de texto";
        /// Solo el número.
        Text: "text", "solo el número";
    }
}

/// Qué se ve al pasar de una cosa a otra. Hace falta que las animaciones estén encendidas.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transitions {
    /// Al abrir una sección, un álbum, un artista o una playlist, y al volver.
    pub section: Pick<Transition>,
    /// Al cambiar de pestaña en los resultados.
    pub tab: Pick<Transition>,
    /// Cuando llega lo que se estaba cargando.
    pub load: Pick<Transition>,
    /// Al abrir, cambiar y cerrar un cuadro.
    pub dialog: Pick<Transition>,
    /// Al cambiar de canción, en el reproductor.
    pub song: Pick<Transition>,
    /// Al cambiar de tema, en toda la pantalla.
    pub theme: Pick<Transition>,
    /// En milisegundos.
    pub duration: u32,
    /// Los que usan los que dibujan con letras; vacío, los de cada uno.
    pub characters: String,
}

/// El volumen, en el reproductor y en grande al cambiarlo.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Volume {
    pub style: Meter,
    /// En celdas.
    pub width: u16,
    pub percent: bool,
    /// Sus caracteres, para lo que suena y para lo que falta; vacíos, los de cada estilo.
    pub filled: String,
    pub empty: String,
    pub popup: bool,
}

options! {
    /// Qué se resalta de la línea que suena.
    Highlight {
        Word: "word", "cada palabra";
        /// La línea se va llenando con lo que ya se ha cantado.
        Fill: "fill", "se va llenando";
        Line: "line", "la línea entera";
    }
}

options! {
    /// Cómo se marca la palabra que se canta, además de con su color.
    Mark {
        /// Las letras sobre su color.
        Block: "block", "en un bloque";
        Underline: "underline", "subrayada";
        None: "none", "solo con su color";
    }
}

/// La letra de la canción.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lyrics {
    pub highlight: Highlight,
    pub mark: Mark,
    /// Si no se sabe cuándo empieza cada palabra, se calcula.
    pub guess: bool,
    pub align: Align,
    /// Filas en blanco entre una línea y la siguiente.
    pub gap: u16,
    /// En grande, con la portada al lado.
    pub cover: bool,
    /// Los milisegundos que va por delante de la música; negativo, por detrás.
    pub offset: i32,
    /// Lo que se ve donde no se canta.
    pub silence: String,
}

/// Un dibujo hecho con letras que se mueve detrás de todo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    /// Uno de `scene::ALL`, un archivo de texto o vacío, ninguno.
    pub name: String,
    pub strength: u8,
    pub density: u8,
    /// Vacío, los de cada uno.
    pub characters: String,
    /// Con puntos en vez de letras los que pueden: `scene::DOTTED`.
    pub dots: bool,
    /// También sin música.
    pub always: bool,
}

/// Comprueba los caracteres que se pueden elegir: cada uno ocupa una celda.
pub fn check_characters(name: &str, text: &str, most: usize) -> Result<(), String> {
    use unicode_width::UnicodeWidthChar;
    let bad = text.chars().any(|c| c.width() != Some(1));
    if bad || text.chars().count() > most {
        return Err(format!("{name}: hasta {most} caracteres de una celda"));
    }
    Ok(())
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
            ("[layout]\ntop = [\"player\"]\nbottom = [\"player\"]", "layout: \"player\" está en dos sitios"),
            ("[layout]\ntop = [\"cola\"]", "no hay ninguna sección \"cola\". Hay: library, playlists"),
            ("[layout]\ntop = [\"list\"]", "no hay ninguna sección \"list\""),
            ("[layout]\ncolumns = [\"title\", \"title\"]", "layout.columns: hay algo repetido"),
            ("[layout]\ncolumns = []", "\"title\""),
            ("[layout]\nsidebar_width = 5", "layout.sidebar_width"),
            ("[symbols]\nprogress = \"夜\"", "symbols.progress"),
            ("[symbols]\nprogress = \"\"", "symbols.progress"),
            ("[symbols]\nlike = \"me gusta\"", "symbols.like"),
            ("[animations]\nplaying = [\"larguísimo\"]", "animations.playing"),
            ("[animations]\nsymbols_speed = 0", "animations.symbols_speed"),
            ("[visualizer]\nbar_width = 0", "visualizer.bar_width"),
        ] {
            let error = Config::parse(toml).unwrap_err();
            assert!(error.contains(expected), "{toml:?} -> {error}");
        }
    }
}
