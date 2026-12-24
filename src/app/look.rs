//! Personalizar la aplicación sin salir de ella: el menú, los colores y lo que se mueve. Cada cambio
//! se guarda en su archivo y se ve al momento.

use ratatui::style::Color;

use super::*;
use crate::art::Kind;
use crate::config::{colors, quoted};
use crate::layout::{Borders, Decks, Listed, Loader, Panel, Pick, Row, Screens, Transition, Transitions, file_name};
use crate::lyrics::Lyrics as Found;
use crate::scene;
use crate::theme::{BASIC, PARTS};
use crate::window::{self, Place};

/// Una fila del menú de personalizar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Theme,
    Colors,
    NewTheme,
    File,
    Ground,
    Background,
    Strength,
    Scene,
    SceneStrength,
    SceneDensity,
    SceneFrames,
    SceneAlways,
    Cover,
    ListCovers,
    Sharp,
    Borders,
    Sidebar,
    SidebarWidth,
    Center,
    Search,
    Suggestions,
    Mouse,
    Screen,
    Player,
    Deck,
    Volume,
    VolumeWidth,
    VolumePercent,
    VolumePopup,
    Lyrics,
    LyricsHighlight,
    LyricsMark,
    LyricsGuess,
    LyricsAlign,
    LyricsGap,
    LyricsCover,
    LyricsOffset,
    Visualizer,
    Bars,
    BarsHeight,
    Frames,
    Animations,
    Studio,
    Loader,
    Passing(Moment),
    Duration,
    Playing,
    Loading,
    Border,
    Titles,
    Window,
    Font,
    FontSize,
    Opacity,
    Blur,
    Retro,
    Padding,
}

/// Cuándo se pasa de una cosa a otra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    Section,
    Tab,
    Load,
    Dialog,
    Song,
    Theme,
}

impl Moment {
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Section => "section",
            Self::Tab => "tab",
            Self::Load => "load",
            Self::Dialog => "dialog",
            Self::Song => "song",
            Self::Theme => "theme",
        }
    }

    pub(super) fn of(self, all: &Transitions) -> &Pick<Transition> {
        match self {
            Self::Section => &all.section,
            Self::Tab => &all.tab,
            Self::Load => &all.load,
            Self::Dialog => &all.dialog,
            Self::Song => &all.song,
            Self::Theme => &all.theme,
        }
    }
}

/// Las filas del menú que van juntas.
type Group = (&'static str, &'static [(Look, &'static str)]);

impl Look {
    pub const GROUPS: [Group; 8] = [
        (
            "Tema",
            &[
                (Self::Theme, "Tema"),
                (Self::Colors, "Cambiar los colores…"),
                (Self::NewTheme, "Crear un tema a partir de este…"),
                (Self::File, "Abrir el archivo para editarlo"),
                (Self::Ground, "Color del fondo"),
            ],
        ),
        (
            "Fondo",
            &[
                (Self::Background, "Imagen de fondo"),
                (Self::Strength, "Cuánto se nota la imagen"),
                (Self::Scene, "Dibujo que se mueve"),
                (Self::SceneStrength, "Cuánto se nota el dibujo"),
                (Self::SceneDensity, "Cuánto hay"),
                (Self::SceneFrames, "Fotogramas por segundo"),
                (Self::SceneAlways, "Se mueve también sin música"),
            ],
        ),
        (
            "Pantalla",
            &[
                (Self::Screen, "Diseño de la pantalla"),
                (Self::Deck, "Diseño del reproductor"),
                (Self::Player, "Sitio del reproductor"),
                (Self::Cover, "Portada de lo que suena"),
                (Self::ListCovers, "Portadas en las listas"),
                (Self::Sharp, "Imágenes nítidas"),
                (Self::Borders, "Bordes"),
                (Self::Sidebar, "Barra lateral"),
                (Self::SidebarWidth, "Ancho de la barra lateral"),
                (Self::Center, "Buscador en el centro"),
                (Self::Search, "Barra fija para buscar"),
                (Self::Suggestions, "Sugerencias de YouTube Music"),
                (Self::Mouse, "Ratón"),
            ],
        ),
        (
            "Volumen",
            &[
                (Self::Volume, "Dibujo del volumen"),
                (Self::VolumeWidth, "Ancho"),
                (Self::VolumePercent, "Con número"),
                (Self::VolumePopup, "En grande al cambiarlo"),
            ],
        ),
        (
            "Karaoke",
            &[
                (Self::Lyrics, "Ver la letra de lo que suena…"),
                (Self::LyricsHighlight, "Resaltar"),
                (Self::LyricsMark, "Cada palabra se marca"),
                (Self::LyricsGuess, "Si no trae el tiempo de cada palabra"),
                (Self::LyricsAlign, "Dónde van las líneas"),
                (Self::LyricsGap, "Hueco entre líneas"),
                (Self::LyricsCover, "Con la portada al lado"),
                (Self::LyricsOffset, "Todas las letras van"),
            ],
        ),
        (
            "Barras",
            &[
                (Self::Visualizer, "Visualizador"),
                (Self::Bars, "Forma de las barras"),
                (Self::BarsHeight, "Altura de las barras"),
                (Self::Frames, "Fotogramas por segundo"),
            ],
        ),
        (
            "Animación",
            &[
                (Self::Animations, "Animaciones"),
                (Self::Studio, "Crear y probar animaciones…"),
                (Self::Loader, "Mientras carga"),
                (Self::Passing(Moment::Section), "Al abrir una sección"),
                (Self::Passing(Moment::Tab), "Al cambiar de pestaña"),
                (Self::Passing(Moment::Load), "Al terminar de cargar"),
                (Self::Passing(Moment::Dialog), "Al abrir un cuadro"),
                (Self::Passing(Moment::Song), "Al cambiar de canción"),
                (Self::Passing(Moment::Theme), "Al cambiar de tema"),
                (Self::Duration, "Cuánto duran"),
                (Self::Playing, "Símbolo de lo que suena"),
                (Self::Loading, "Símbolo de lo que carga"),
                (Self::Border, "Color del borde"),
                (Self::Titles, "Títulos largos, letras por segundo"),
            ],
        ),
        (
            "Ventana",
            &[
                (Self::Window, "Ventana propia"),
                (Self::Font, "Tipo de letra"),
                (Self::FontSize, "Tamaño de la letra"),
                (Self::Opacity, "Opacidad"),
                (Self::Blur, "Cristal"),
                (Self::Retro, "Monitor antiguo"),
                (Self::Padding, "Margen"),
            ],
        ),
    ];

    /// En qué grupo está, y en qué fila de él.
    pub fn place(self) -> (usize, usize) {
        let row = |rows: &[(Self, &str)]| rows.iter().position(|(look, _)| *look == self);
        let found = Self::GROUPS.iter().enumerate().find_map(|(group, (_, rows))| Some((group, row(rows)?)));
        found.unwrap_or_default()
    }

    pub fn name(self) -> &'static str {
        let (group, row) = self.place();
        Self::GROUPS[group].1[row].1
    }

    /// Lo que solo se puede cambiar en la ventana propia.
    fn needs_window(self) -> bool {
        matches!(self, Self::Font | Self::FontSize | Self::Opacity | Self::Blur | Self::Retro | Self::Padding)
    }
}

/// Lo que vale una fila que no hace nada con una pantalla dibujada.
const MAPPED: &str = "lo dice el diseño";
/// Los sitios de una pieza de la pantalla.
const PLACES: [&str; 3] = ["arriba", "abajo", "no"];
const SIDES: [&str; 3] = ["izquierda", "derecha", "no"];
/// Lo que mide la barra lateral en el menú; en el archivo puede medir más o menos.
const WIDTHS: std::ops::RangeInclusive<u16> = 16..=40;

/// Los colores que recorren las flechas; escribiéndolos vale cualquiera.
const INKS: [&str; 20] = [
    "reset", "cyan", "blue", "magenta", "red", "yellow", "green", "white", "black", "#ff5a50", "#ff8800", "#fabd2f",
    "#a3be8c", "#1db954", "#88c0d0", "#7aa2f7", "#cba6f7", "#ff79c6", "#888888", "#d0d0d0",
];
const BACKGROUNDS: [&str; 10] =
    ["reset", "#000000", "#0f0f0f", "#1a1b26", "#1e1e2e", "#282828", "#2e3440", "#073642", "#faf6ee", "#ffffff"];
const GRADIENTS: [&str; 4] =
    ["#ff5a50, #fabd2f", "#7aa2f7, #cba6f7, #ff79c6", "#88c0d0, #5e81ac", "#1db954, #fabd2f, #ff5a50"];

/// Lo que recorren las flechas en lo demás.
const SCENE_FRAMES: [u32; 7] = [4, 8, 10, 15, 20, 30, 60];
const VOLUME_WIDTHS: [u16; 7] = [6, 8, 10, 16, 24, 32, 40];
const DURATIONS: [u32; 8] = [150, 250, 350, 500, 750, 1000, 1500, 2500];
const TITLES: [u32; 7] = [2, 4, 6, 8, 12, 20, 40];
/// Los cuadros de los símbolos pequeños, separados por espacios; vacío, quieto.
const PLAYING: [&str; 6] = ["", "▁ ▃ ▅ ▇ ▅ ▃", "♪ ♫", "· • ● •", "◐ ◓ ◑ ◒", "> >> >"];
const LOADING: [&str; 6] = ["", "⠋ ⠙ ⠹ ⠸ ⠼ ⠴ ⠦ ⠧ ⠇ ⠏", "| / - \\", "◜ ◝ ◞ ◟", "▖ ▘ ▝ ▗", ". .. ."];
/// Lo que puede hacer el degradado del borde: su fórmula y su nombre.
const BORDERS: [(&str, &str); 4] = [
    ("", "da vueltas"),
    ("abs(p * 2 - 1) + t / 3", "en espejo"),
    ("p + bass / 2", "con los graves"),
    ("noise(p * 6, t)", "a su aire"),
];
/// Lo que se adelantan o se atrasan todas las letras cada vez, en milisegundos.
const AHEAD: i32 = 50;
const OPACITIES: [u8; 7] = [40, 50, 60, 70, 80, 90, 100];
const PADDINGS: [u16; 6] = [0, 4, 8, 16, 24, 40];

/// Los fotogramas por segundo que recorren las flechas; escribiéndolos vale cualquiera hasta 240.
const FRAMES: [u32; 9] = [15, 24, 30, 45, 60, 90, 120, 144, 240];
/// Los tamaños de letra que recorren las flechas; el 0 es el que traiga la ventana.
const SIZES: [u16; 14] = [0, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 24, 28];
/// Lo que ocupa una canción en una lista con portadas; en el archivo puede ser más.
const COVERS: [(u16, &str); 4] = [(0, "no"), (2, "pequeñas"), (3, "medianas"), (4, "grandes")];
/// Lo que se puede notar la imagen de fondo.
const STRENGTHS: [u8; 7] = [10, 20, 35, 50, 65, 80, 100];
pub(super) const ELSEWHERE: &str = "En este sistema, eso se cambia en los ajustes de la terminal";
/// Qué es la ventana propia y qué va a pasar al abrirla.
const WINDOW: &str = "La letra y su tamaño los pone tu terminal: desde aquí dentro no se pueden cambiar. Si \
aceptas, YouTube Music se abre en otra ventana de Windows Terminal que es solo para ella, y ahí sí cambian al \
momento. Para eso se añade un perfil «YouTube Music» a los ajustes de Windows Terminal. Los tuyos no se tocan, y \
se guarda una copia. Para volver, pon «no» en esta fila.";
/// Los colores que se cambian para usar el fondo de la terminal: los que se leen sobre él.
const GROUND: [&str; 3] = ["background", "text", "dim"];

impl App {
    /// Lo que vale ahora una fila del menú.
    pub fn look(&self, look: Look) -> String {
        let (layout, bars) = (&self.config.layout, &self.config.visualizer);
        match look {
            Look::Search | Look::Player | Look::Sidebar | Look::SidebarWidth if self.map().is_some() => MAPPED.into(),
            Look::Theme => self.config.theme.name.clone(),
            Look::Colors | Look::NewTheme | Look::Studio => String::new(),
            Look::File => self.file().and_then(|path| path.file_name()?.to_str()).unwrap_or("no hay").into(),
            Look::Background => match &*self.config.background.image {
                "" => "ninguna".into(),
                image => image.rsplit(['/', '\\']).next().unwrap_or(image).into(),
            },
            Look::Strength => format!("{} %", self.config.background.strength),
            Look::Scene => match &*self.config.scene.name {
                "" => "ninguno".into(),
                name => {
                    let known = scene::ALL.iter().find(|(known, _)| *known == name);
                    known.map_or(file_name(name), |(_, text)| text).into()
                }
            },
            Look::SceneStrength => format!("{} %", self.config.scene.strength),
            Look::SceneDensity => format!("{} %", self.config.scene.density),
            Look::SceneFrames => self.config.scene.fps.to_string(),
            Look::SceneAlways => yes(self.config.scene.always),
            Look::Cover => yes(self.config.ui.show_covers),
            Look::ListCovers => {
                let rows = self.config.ui.list_covers;
                COVERS.iter().find(|(n, _)| *n == rows).map_or(format!("{rows} filas"), |(_, name)| (*name).into())
            }
            Look::Sharp if self.pictures.cell.is_none() => "tu terminal no puede".into(),
            Look::Sharp => yes(self.config.ui.sharp_images),
            Look::Borders => {
                let named = Borders::ALL.iter().find(|(name, ..)| *name == layout.borders.name);
                named.map_or("los tuyos", |(_, text, _)| text).into()
            }
            Look::Sidebar => SIDES[self.side_place()].into(),
            Look::SidebarWidth if layout.sidebar_width == 0 => "automático".into(),
            Look::SidebarWidth => format!("{} celdas", layout.sidebar_width),
            Look::Center => yes(self.config.search.center),
            Look::Search if !self.config.search.bar && self.config.search.center => "no".into(),
            Look::Search => PLACES[self.place(Row::Search)].into(),
            Look::Mouse => yes(self.config.ui.mouse),
            Look::Screen => layout.screen.text().into(),
            Look::Deck => layout.player.text().into(),
            Look::Suggestions => yes(self.config.search.online),
            Look::Player => PLACES[self.place(Row::Player)].into(),
            Look::Visualizer if !bars.enabled => "no".into(),
            Look::Visualizer => PLACES[self.place(Row::Visualizer)].into(),
            Look::Bars => bars.style.text().into(),
            Look::BarsHeight => format!("{} filas", bars.height),
            // Los que se ven de verdad pueden ser menos: depende del equipo.
            Look::Frames => match self.spectrum.as_ref().map(Spectrum::frames_per_second) {
                Some(seen) if seen > 0 && self.player.is_playing() => format!("{} (salen {seen})", bars.fps),
                _ => bars.fps.to_string(),
            },
            Look::Ground if self.config.theme.background == Color::Reset => "el de la terminal".into(),
            Look::Ground => "el del tema".into(),
            Look::Volume => self.config.volume.style.text().into(),
            Look::VolumeWidth => format!("{} celdas", self.config.volume.width),
            Look::VolumePercent => yes(self.config.volume.percent),
            Look::VolumePopup => yes(self.config.volume.popup),
            Look::Lyrics => match self.verses() {
                Verses::Silence => "no suena nada",
                Verses::Here(Found::Missing) => "no la hay",
                Verses::Here(Found::Instrumental) => "es instrumental",
                Verses::Here(Found::Plain(_)) => "sin tiempos",
                _ => "",
            }
            .into(),
            Look::LyricsHighlight => self.config.lyrics.highlight.text().into(),
            Look::LyricsMark => self.config.lyrics.mark.text().into(),
            Look::LyricsGuess => if self.config.lyrics.guess { "calcularlo" } else { "la línea entera" }.into(),
            Look::LyricsAlign => self.config.lyrics.align.text().into(),
            Look::LyricsGap => match self.config.lyrics.gap {
                0 => "ninguno".into(),
                1 => "1 fila".into(),
                gap => format!("{gap} filas"),
            },
            Look::LyricsCover => yes(self.config.lyrics.cover),
            Look::LyricsOffset => shift(self.config.lyrics.offset),
            Look::Window => yes(self.config.window.own),
            // Fuera de la ventana propia manda la terminal, diga lo que diga la configuración.
            Look::Font | Look::FontSize if self.place == Place::Terminal => "de la terminal".into(),
            look if look.needs_window() && !self.has_window(look) => "de la terminal".into(),
            Look::Font if self.config.font.name.is_empty() => "automático".into(),
            Look::Font => self.config.font.name.clone(),
            Look::FontSize if self.config.font.size == 0 => "automático".into(),
            Look::FontSize => format!("{} puntos", self.config.font.size),
            Look::Opacity => format!("{} %", self.config.window.opacity),
            Look::Blur => yes(self.config.window.blur),
            Look::Retro => yes(self.config.window.retro),
            Look::Padding => format!("{} puntos", self.config.window.padding),
            Look::Animations => yes(self.config.animations.enabled),
            Look::Loader => self.config.animations.loader.text().into(),
            Look::Passing(moment) => moment.of(&self.config.transitions).text().into(),
            Look::Duration => format!("{} ms", self.config.transitions.duration),
            Look::Playing => frames(&self.config.animations.playing),
            Look::Loading => frames(&self.config.animations.loading),
            Look::Border if !self.config.animations.border => "quieto".into(),
            Look::Border => {
                let now = &self.config.animations.border_color;
                BORDERS.iter().find(|(formula, _)| formula == now).map_or("con tu fórmula", |(_, name)| name).into()
            }
            Look::Titles if !self.config.animations.titles => "quietos".into(),
            Look::Titles => self.config.animations.titles_speed.to_string(),
        }
    }

    /// Dónde está una pieza respecto a los paneles, como posición en `PLACES`.
    fn place(&self, row: Row) -> usize {
        let find = |row| self.config.layout.rows.iter().position(|r| *r == row);
        match (find(row), find(Row::Panels)) {
            (None, _) => 2,
            (at, panels) => usize::from(at > panels),
        }
    }

    fn side_place(&self) -> usize {
        self.config.layout.panels.iter().position(|p| *p == Panel::Sidebar).unwrap_or(2)
    }

    /// El archivo que tiene más sentido editar: el del tema propio o el de configuración.
    fn file(&self) -> Option<&Path> {
        self.config.theme_file().or(self.config.path())
    }

    pub(super) fn customize(&mut self) {
        // Por si se ha cambiado un archivo y la terminal no avisa de que ha vuelto a primer plano.
        self.reload();
        if self.dialog.is_none() {
            self.open_look(Look::Theme);
        }
    }

    pub(super) fn open_look(&mut self, look: Look) {
        self.dialog = Some(Dialog::Look { look, offset: Cell::new(0) });
    }

    /// Si esta fila se puede cambiar donde está la aplicación. En la consola clásica, solo la letra.
    pub(super) fn has_window(&self, look: Look) -> bool {
        match self.place {
            Place::Own => true,
            Place::Classic => matches!(look, Look::Font | Look::FontSize),
            Place::Terminal => false,
        }
    }

    /// Explica qué es la ventana propia y pregunta si se abre.
    pub(super) fn ask_window(&mut self) {
        self.dialog = Some(Dialog::Confirm {
            title: "Ventana propia",
            question: WINDOW.into(),
            accept: "abrirla",
            what: Confirmed::Window,
        });
    }

    /// La persona ha dicho que sí.
    pub(super) fn open_window(&mut self) {
        self.configure(&Setting::new("window", "own", "true".into()));
        self.reopen = true;
        self.open_look(Look::Window);
    }

    pub(super) fn open_colors(&mut self, selected: usize) {
        self.dialog = Some(Dialog::Colors { selected, offset: Cell::new(0) });
    }

    /// Una tecla en el menú. Devuelve si sigue abierto.
    pub(super) fn look_key(&mut self, at: &mut Look, ev: &KeyEvent, action: Option<Action>) -> bool {
        let look = *at;
        let (group, row) = look.place();
        match (ev.code, action) {
            (KeyCode::Tab, _) | (_, Some(Action::SwitchPanel)) => {
                *at = Look::GROUPS[(group + 1) % Look::GROUPS.len()].1[0].0;
            }
            (KeyCode::BackTab, _) => {
                *at = Look::GROUPS[(group + Look::GROUPS.len() - 1) % Look::GROUPS.len()].1[0].0;
            }
            (KeyCode::Left, _) | (_, Some(Action::SeekBack)) => self.change(look, false),
            (KeyCode::Right, _) | (_, Some(Action::SeekForward)) => self.change(look, true),
            (_, Some(Action::Back | Action::Customize)) => return false,
            (_, Some(Action::Select)) => match look {
                Look::Colors => self.open_colors(0),
                Look::NewTheme => self.ask_name(Naming::Theme, None),
                Look::File => {
                    self.edit = self.file().map(Path::to_owned);
                    if self.edit.is_none() {
                        self.notice = Some("No hay ningún archivo de configuración".into());
                    }
                }
                Look::Background => self.open_gallery(),
                Look::Lyrics if self.player.track().is_none() => self.nothing_plays(),
                Look::Lyrics => self.open_lyrics(),
                Look::Studio => self.open_studio(Kind::Transition, None, None),
                Look::Passing(moment) => self.open_studio(Kind::Transition, Some(moment), None),
                Look::Scene => self.open_studio(Kind::Scene, None, None),
                Look::Loader => self.open_studio(Kind::Loader, None, None),
                Look::Bars => self.open_studio(Kind::Bars, None, None),
                Look::Screen => self.open_studio(Kind::Screen, None, None),
                Look::Deck => self.open_studio(Kind::Player, None, None),
                look if look.needs_window() && !self.has_window(look) => self.change(look, true),
                Look::Strength
                | Look::Frames
                | Look::Font
                | Look::FontSize
                | Look::SceneStrength
                | Look::SceneDensity
                | Look::SceneFrames
                | Look::VolumeWidth
                | Look::Duration
                | Look::Playing
                | Look::Loading
                | Look::Border
                | Look::Titles
                | Look::LyricsOffset
                | Look::Opacity
                | Look::Padding => self.ask_name(Naming::Value(look), None),
                _ => self.change(look, true),
            },
            _ => {
                let rows = Look::GROUPS[group].1;
                let mut row = row;
                move_in(&mut row, rows.len(), action);
                *at = rows[row].0;
            }
        }
        self.dialog.is_none()
    }

    /// Una tecla en la lista de colores. Devuelve si sigue abierta.
    pub(super) fn colors_key(&mut self, selected: &mut usize, ev: &KeyEvent, action: Option<Action>) -> bool {
        match (ev.code, action) {
            (KeyCode::Left, _) | (_, Some(Action::SeekBack)) => self.next_color(*selected, false),
            (KeyCode::Right, _) | (_, Some(Action::SeekForward)) => self.next_color(*selected, true),
            (KeyCode::Delete | KeyCode::Backspace, _) | (_, Some(Action::QueueRemove)) => {
                if let Err(e) = self.paint(*selected, "") {
                    self.notice = Some(e);
                }
            }
            (_, Some(Action::Back)) => self.open_look(Look::Colors),
            (_, Some(Action::Select)) => self.ask_name(Naming::Color(*selected), None),
            _ => {
                move_in(selected, PARTS.len(), action);
            }
        }
        self.dialog.is_none()
    }

    /// Pasa al valor siguiente, o al anterior, de una fila del menú.
    pub(super) fn change(&mut self, look: Look, forward: bool) {
        let turn = |at: usize, len: usize| turn(Some(at), len, forward);
        let layout = &self.config.layout;
        let set = |section, key, value| vec![Setting::new(section, key, value)];
        let toggle = |section, key, now: bool| vec![Setting::new(section, key, (!now).to_string())];
        // Lo que va con cada tema.
        let with_theme = matches!(
            look,
            Look::Background
                | Look::Strength
                | Look::Scene
                | Look::SceneStrength
                | Look::SceneDensity
                | Look::SceneFrames
                | Look::SceneAlways
        );
        if look.needs_window() && !self.has_window(look) {
            if window::SUPPORTED {
                self.ask_window();
            } else {
                self.notice = Some(ELSEWHERE.into());
            }
            return;
        }
        let settings = match look {
            Look::Search | Look::Player | Look::Sidebar | Look::SidebarWidth if self.map().is_some() => {
                self.notice = Some("Con este diseño de la pantalla, su sitio lo dice el propio diseño".into());
                return;
            }
            Look::Theme => return self.change_theme(forward),
            Look::Colors | Look::NewTheme | Look::File | Look::Studio | Look::Lyrics => return,
            Look::Ground => {
                let terminal = self.config.theme.background == Color::Reset;
                if terminal && !self.config.overrides(GROUND[0]) {
                    self.notice =
                        Some("Este tema ya usa el fondo de la terminal: elige otro para que tenga el suyo".into());
                    return;
                }
                let value = (!terminal).then(|| quoted("reset"));
                GROUND.map(|key| Setting { section: "theme", key, value: value.clone() }).into()
            }
            Look::Background => {
                // El primero es no tener ninguna.
                let mut all = self.config.backgrounds();
                all.insert(0, String::new());
                let now = &self.config.background.image;
                if all.len() == 1 && now.is_empty() {
                    return self.open_gallery();
                }
                let at = all.iter().position(|image| image == now);
                set("background", "image", quoted(&all[self::turn(at, all.len(), forward)]))
            }
            Look::Strength => {
                set("background", "strength", near(&STRENGTHS, self.config.background.strength, forward).to_string())
            }
            Look::Scene => {
                // El primero es no tener ninguno; al final, los de la persona.
                let mut all = vec![String::new()];
                all.extend(scene::ALL.iter().map(|(name, _)| (*name).into()));
                all.extend(self.config.arts(Kind::Scene));
                let at = all.iter().position(|name| *name == self.config.scene.name);
                set("scene", "name", quoted(&all[self::turn(at, all.len(), forward)]))
            }
            Look::SceneStrength => {
                set("scene", "strength", near(&STRENGTHS, self.config.scene.strength, forward).to_string())
            }
            Look::SceneDensity => {
                set("scene", "density", near(&STRENGTHS, self.config.scene.density, forward).to_string())
            }
            Look::SceneFrames => set("scene", "fps", near(&SCENE_FRAMES, self.config.scene.fps, forward).to_string()),
            Look::SceneAlways => toggle("scene", "always", self.config.scene.always),
            Look::Cover => toggle("ui", "show_covers", self.config.ui.show_covers),
            Look::ListCovers => {
                let rows = near(&COVERS.map(|(n, _)| n), self.config.ui.list_covers, forward);
                set("ui", "list_covers", rows.to_string())
            }
            Look::Sharp if self.pictures.cell.is_none() => {
                self.notice = Some("Hace falta una terminal que pinte imágenes, como Windows Terminal 1.22".into());
                return;
            }
            Look::Sharp => toggle("ui", "sharp_images", self.config.ui.sharp_images),
            Look::Borders => {
                let at = Borders::ALL.iter().position(|(name, ..)| *name == layout.borders.name);
                let (name, ..) = Borders::ALL[self::turn(at, Borders::ALL.len(), forward)];
                set("layout", "borders", quoted(name))
            }
            Look::Sidebar => {
                let panels = [r#"["sidebar", "content"]"#, r#"["content", "sidebar"]"#, r#"["content"]"#];
                set("layout", "panels", panels[turn(self.side_place(), 3)].into())
            }
            Look::SidebarWidth => {
                let width = match (layout.sidebar_width, forward) {
                    (0, true) => *WIDTHS.start(),
                    (0, false) => *WIDTHS.end(),
                    (width, true) => width + 2,
                    (width, false) => width - 2,
                };
                set("layout", "sidebar_width", if WIDTHS.contains(&width) { width } else { 0 }.to_string())
            }
            Look::Center => toggle("search", "center", self.config.search.center),
            Look::Mouse => toggle("ui", "mouse", self.config.ui.mouse),
            Look::Screen => self.with_player(next(&layout.screen, self.config.arts(Kind::Screen), forward)),
            Look::Deck => set("layout", "player", next(&layout.player, self.config.arts(Kind::Player), forward)),
            Look::Search if !self.config.search.center => {
                // Es donde se escribe: siempre está en algún sitio.
                set("layout", "rows", self.moved(Row::Search, usize::from(self.place(Row::Search) == 0)))
            }
            Look::Search => {
                let at = if self.config.search.bar { self.place(Row::Search) } else { 2 };
                let to = turn(at, 3);
                let mut all = set("search", "bar", (to != 2).to_string());
                // Apagada, se queda con su sitio.
                if to != 2 {
                    all.extend(set("layout", "rows", self.moved(Row::Search, to)));
                }
                all
            }
            Look::Suggestions => toggle("search", "online", self.config.search.online),
            Look::Player => set("layout", "rows", self.moved(Row::Player, turn(self.place(Row::Player), 3))),
            Look::Visualizer => {
                let at = if self.config.visualizer.enabled { self.place(Row::Visualizer) } else { 2 };
                let to = turn(at, 3);
                let mut all = set("visualizer", "enabled", (to != 2).to_string());
                // Apagado, se queda con su sitio.
                if to != 2 {
                    all.extend(set("layout", "rows", self.moved(Row::Visualizer, to)));
                }
                all
            }
            Look::Bars => {
                set("visualizer", "style", next(&self.config.visualizer.style, self.config.arts(Kind::Bars), forward))
            }
            Look::BarsHeight => {
                let height = self.config.visualizer.height;
                let height = if forward { (height + 1).min(20) } else { (height - 1).max(2) };
                set("visualizer", "height", height.to_string())
            }
            Look::Frames => set("visualizer", "fps", near(&FRAMES, self.config.visualizer.fps, forward).to_string()),
            Look::Volume => set("volume", "style", next(&Pick::Known(self.config.volume.style), Vec::new(), forward)),
            Look::VolumeWidth => {
                set("volume", "width", near(&VOLUME_WIDTHS, self.config.volume.width, forward).to_string())
            }
            Look::VolumePercent => toggle("volume", "percent", self.config.volume.percent),
            Look::VolumePopup => toggle("volume", "popup", self.config.volume.popup),
            Look::LyricsHighlight => {
                set("lyrics", "highlight", next(&Pick::Known(self.config.lyrics.highlight), Vec::new(), forward))
            }
            Look::LyricsMark => set("lyrics", "mark", next(&Pick::Known(self.config.lyrics.mark), Vec::new(), forward)),
            Look::LyricsGuess => toggle("lyrics", "guess", self.config.lyrics.guess),
            Look::LyricsAlign => {
                set("lyrics", "align", next(&Pick::Known(self.config.lyrics.align), Vec::new(), forward))
            }
            Look::LyricsGap => set("lyrics", "gap", near(&[0, 1, 2, 3], self.config.lyrics.gap, forward).to_string()),
            Look::LyricsCover => toggle("lyrics", "cover", self.config.lyrics.cover),
            Look::LyricsOffset => {
                let offset = self.config.lyrics.offset + if forward { AHEAD } else { -AHEAD };
                set("lyrics", "offset", offset.clamp(-10_000, 10_000).to_string())
            }
            Look::Animations => toggle("animations", "enabled", self.config.animations.enabled),
            Look::Loader => {
                let own = self.config.arts(Kind::Loader);
                let loader = next(&self.config.animations.loader, own.clone(), forward);
                // Sin fotogramas propios no hay nada que enseñar.
                let empty = self.config.animations.loader_frames.is_empty() && loader == quoted("own");
                let loader = if empty { next(&Pick::Known(Loader::Own), own, forward) } else { loader };
                set("animations", "loader", loader)
            }
            Look::Passing(moment) => {
                let now = moment.of(&self.config.transitions);
                let effect = next(now, self.config.arts(Kind::Transition), forward);
                set("transitions", moment.key(), effect)
            }
            Look::Duration => {
                let duration = near(&DURATIONS, self.config.transitions.duration, forward);
                set("transitions", "duration", duration.to_string())
            }
            Look::Playing | Look::Loading => {
                let animations = &self.config.animations;
                let (key, all, now) = match look {
                    Look::Playing => ("playing", &PLAYING, &animations.playing),
                    _ => ("loading", &LOADING, &animations.loading),
                };
                let now = now.join(" ");
                let at = all.iter().position(|frames| *frames == now);
                set("animations", key, array(all[self::turn(at, all.len(), forward)]))
            }
            Look::Border => {
                let animations = &self.config.animations;
                // El primero es quieto.
                let at = BORDERS.iter().position(|(formula, _)| *formula == animations.border_color).map(|at| at + 1);
                let at = if animations.border { at } else { Some(0) };
                match self::turn(at, BORDERS.len() + 1, forward).checked_sub(1) {
                    None => set("animations", "border", "false".into()),
                    Some(at) => border(BORDERS[at].0).into(),
                }
            }
            Look::Titles => {
                let animations = &self.config.animations;
                // Lo mismo.
                let at = TITLES.iter().position(|speed| *speed >= animations.titles_speed).map(|at| at + 1);
                let at = if animations.titles { at } else { Some(0) };
                match self::turn(at, TITLES.len() + 1, forward).checked_sub(1) {
                    None => set("animations", "titles", "false".into()),
                    Some(at) => titles(TITLES[at].to_string()).into(),
                }
            }
            Look::Window if window::SUPPORTED && !self.config.window.own => return self.ask_window(),
            Look::Window if window::SUPPORTED => {
                self.forget = true;
                self.notice = Some("Hecho: ya no hay perfil, y la próxima vez se abre en tu terminal".into());
                toggle("window", "own", true)
            }
            Look::Window => {
                self.notice = Some("La ventana propia solo está en Windows".into());
                return;
            }
            Look::Font => {
                // El primero es el que traiga la ventana.
                let mut all = vec![String::new()];
                all.extend(window::installed());
                let at = all.iter().position(|name| *name == self.config.font.name);
                set("font", "name", quoted(&all[self::turn(at, all.len(), forward)]))
            }
            Look::FontSize => set("font", "size", near(&SIZES, self.config.font.size, forward).to_string()),
            Look::Opacity => {
                set("window", "opacity", near(&OPACITIES, self.config.window.opacity, forward).to_string())
            }
            Look::Blur => toggle("window", "blur", self.config.window.blur),
            Look::Retro => toggle("window", "retro", self.config.window.retro),
            Look::Padding => set("window", "padding", near(&PADDINGS, self.config.window.padding, forward).to_string()),
        };
        if with_theme {
            self.decorate(&settings);
        } else {
            settings.iter().for_each(|setting| self.configure(setting));
        }
        self.preview(look);
    }

    /// Lo que hay que cambiar para usar una pantalla: con ella va el reproductor que propone, salvo que la
    /// persona ya use uno suyo. `screen` está entre comillas, como en el archivo.
    pub(super) fn with_player(&self, screen: String) -> Vec<Setting> {
        let own = self.config.layout.player.file().is_some();
        let map = Pick::<Screens>::try_from(screen.trim_matches('"').to_owned()).and_then(|pick| self.read_map(&pick));
        let player = map.ok().and_then(|map| map.player).filter(|_| !own);
        // Puede nombrar uno que ya no está.
        let there = |name: &String| match Pick::<Decks>::try_from(name.clone()) {
            Ok(pick) => pick.file().is_none_or(|file| self.config.file_of(file).exists()),
            Err(_) => false,
        };
        let player = player.filter(there).map(|name| Setting::new("layout", "player", quoted(&name)));
        [Setting::new("layout", "screen", screen)].into_iter().chain(player).collect()
    }

    /// Enseña en el propio menú lo que se acaba de elegir.
    fn preview(&mut self, look: Look) {
        match look {
            Look::Passing(moment) if self.config.animations.enabled => {
                self.stage.borrow_mut().play(moment.of(&self.config.transitions).clone());
            }
            Look::Border if self.config.theme.border_active.is_flat() => {
                self.notice = Some("El borde de este tema es de un color: ponle un degradado en Tema, colores".into());
            }
            Look::Passing(_)
            | Look::Loader
            | Look::Duration
            | Look::Playing
            | Look::Loading
            | Look::Border
            | Look::Titles
                if !self.config.animations.enabled =>
            {
                self.notice = Some("Se verá al encender las animaciones".into());
            }
            Look::Duration => self.stage.borrow_mut().play(self.config.transitions.dialog.clone()),
            _ => {}
        }
    }

    /// Cambia lo que va con cada tema, el fondo, y lo guarda en su archivo.
    pub(super) fn decorate(&mut self, settings: &[Setting]) {
        if let Err(e) = self.config.set_in_theme(settings) {
            self.notice = Some(format!("El cambio no se ha podido guardar: {e}"));
        }
        self.configured();
    }

    /// Lo que vale una fila que se puede escribir, tal como se escribe.
    pub(super) fn written(&self, look: Look) -> String {
        match look {
            Look::Frames => self.config.visualizer.fps.to_string(),
            Look::FontSize => self.config.font.size.to_string(),
            Look::Strength => self.config.background.strength.to_string(),
            Look::Background => self.config.background.image.clone(),
            Look::SceneStrength => self.config.scene.strength.to_string(),
            Look::SceneDensity => self.config.scene.density.to_string(),
            Look::SceneFrames => self.config.scene.fps.to_string(),
            Look::VolumeWidth => self.config.volume.width.to_string(),
            Look::Duration => self.config.transitions.duration.to_string(),
            Look::Playing => self.config.animations.playing.join(" "),
            Look::Loading => self.config.animations.loading.join(" "),
            Look::Border => self.config.animations.border_color.clone(),
            Look::Titles => self.config.animations.titles_speed.to_string(),
            Look::LyricsOffset => self.config.lyrics.offset.to_string(),
            Look::Opacity => self.config.window.opacity.to_string(),
            Look::Padding => self.config.window.padding.to_string(),
            _ => self.config.font.name.clone(),
        }
    }

    /// Cambia una fila del menú por lo que se ha escrito.
    pub(super) fn write(&mut self, look: Look, text: &str) -> Result<(), String> {
        let all = match look {
            Look::Border => border(text).into(),
            Look::Titles => titles(text.parse::<u32>().map_err(|_| "Escribe un número")?.to_string()).into(),
            _ => vec![self.setting(look, text)?],
        };
        if matches!(all[0].section, "background" | "scene") {
            self.config.set_in_theme(&all)?;
        } else {
            all.iter().try_for_each(|setting| self.config.set(setting))?;
        }
        self.configured();
        Ok(())
    }

    fn setting(&self, look: Look, text: &str) -> Result<Setting, String> {
        let number = || text.parse::<u32>().map(|n| n.to_string()).map_err(|_| "Escribe un número".to_owned());
        Ok(match look {
            Look::Playing => Setting::new("animations", "playing", array(text)),
            Look::Loading => Setting::new("animations", "loading", array(text)),
            Look::Frames => Setting::new("visualizer", "fps", number()?),
            Look::FontSize => Setting::new("font", "size", number()?),
            Look::Strength => Setting::new("background", "strength", number()?),
            // El Explorador de Windows copia las rutas entre comillas.
            Look::Background => Setting::new("background", "image", quoted(text.trim_matches('"'))),
            Look::SceneStrength => Setting::new("scene", "strength", number()?),
            Look::SceneDensity => Setting::new("scene", "density", number()?),
            Look::SceneFrames => Setting::new("scene", "fps", number()?),
            Look::VolumeWidth => Setting::new("volume", "width", number()?),
            Look::Duration => Setting::new("transitions", "duration", number()?),
            Look::LyricsOffset => {
                let ms = text.parse::<i32>().map_err(|_| "Escribe un número, como -200")?;
                Setting::new("lyrics", "offset", ms.to_string())
            }
            Look::Opacity => Setting::new("window", "opacity", number()?),
            Look::Padding => Setting::new("window", "padding", number()?),
            _ => Setting::new("font", "name", quoted(text)),
        })
    }

    /// Las piezas de la pantalla con una en otro sitio, tal como se escriben en el archivo.
    fn moved(&self, row: Row, place: usize) -> String {
        let mut rows: Vec<Row> = self.config.layout.rows.iter().copied().filter(|r| *r != row).collect();
        let panels = rows.iter().position(|r| *r == Row::Panels).unwrap_or(0);
        // El visualizador va pegado a los paneles; lo demás, en el borde de la pantalla.
        let (top, bottom) = if row == Row::Visualizer { (panels, panels + 1) } else { (0, rows.len()) };
        match place {
            0 => rows.insert(top, row),
            1 => rows.insert(bottom, row),
            _ => {}
        }
        let names: Vec<String> = rows.iter().map(|r| quoted(r.name())).collect();
        format!("[{}]", names.join(", "))
    }

    /// Cambia una opción y la guarda.
    pub(super) fn configure(&mut self, setting: &Setting) {
        if let Err(e) = self.config.set(setting) {
            self.notice = Some(format!("El cambio no se ha podido guardar: {e}"));
        }
        self.configured();
    }

    /// Pone al día lo que no lee la configuración en cada dibujo.
    pub(super) fn configured(&mut self) {
        self.player.configure(&self.config.player);
        self.set_scene(false);
        self.set_arts(false);
        self.set_designs(false);
        self.set_ears();
        self.restyle = true;
    }

    /// Aplica los cambios hechos en los archivos con otro programa. Devuelve si había alguno.
    pub fn reload(&mut self) -> bool {
        let done = self.config.reload();
        let arts = self.set_scene(true) | self.set_arts(true) | self.set_designs(true);
        self.refresh_studio();
        self.set_ears();
        let Some(done) = done else { return arts || self.studio().is_some() };
        self.configured();
        match done {
            Ok(()) => {
                self.notice = Some("Se han aplicado los cambios de tus archivos".into());
                // Si contaba un error, ya está arreglado.
                self.dialog.take_if(|dialog| matches!(dialog, Dialog::Message { .. }));
            }
            // Un error puede ser largo: va en su cuadro, si no tapa otro.
            Err(e) if matches!(self.dialog, None | Some(Dialog::Message { .. })) => {
                self.dialog = Some(Dialog::Message { title: "No se han aplicado tus cambios", text: e });
            }
            Err(e) => self.notice = Some(e),
        }
        true
    }

    pub(super) fn change_theme(&mut self, forward: bool) {
        let themes = self.config.themes();
        let mut at = themes.iter().position(|name| *name == self.config.theme.name);
        let mut problem = None;
        // Un tema con un error se salta y se dice.
        for _ in 0..themes.len() {
            let next = turn(at, themes.len(), forward);
            let done = self.config.set(&Setting::new("theme", "name", quoted(&themes[next])));
            if let Err(e) = done {
                problem.get_or_insert(e);
            }
            if self.config.theme.name == themes[next] {
                break;
            }
            at = Some(next);
        }
        self.configured();
        let own = PARTS.iter().any(|(color, ..)| self.config.overrides(color));
        let own = if own { " (con los colores de tu configuración)" } else { "" };
        let problem = problem.map_or(String::new(), |e| format!(" · {e}"));
        self.notice = Some(format!("Tema: {}{own}{problem}", self.config.theme.name));
    }

    pub(super) fn create_theme(&mut self, name: &str) -> Result<(), String> {
        self.config.create_theme(name)?;
        self.configured();
        self.notice = Some(format!("Tema creado: {name}. Cambia sus colores o abre su archivo"));
        self.open_look(Look::Colors);
        Ok(())
    }

    /// Cambia un color por el que se escribe; vacío, por el que tenía el tema.
    pub(super) fn paint(&mut self, part: usize, text: &str) -> Result<(), String> {
        let (key, name, _) = PARTS[part];
        let before = self.config.theme.name.clone();
        self.config.set_color(key, (!text.is_empty()).then(|| colors(text)))?;
        self.configured();
        let theme = &self.config.theme;
        self.notice = Some(if theme.name == before {
            format!("{name}: {}", theme.values[part])
        } else {
            format!("{name}: {}. Se ha creado tu tema «{}», a partir de {before}", theme.values[part], theme.name)
        });
        Ok(())
    }

    fn next_color(&mut self, part: usize, forward: bool) {
        let mut all: Vec<&str> = if part == 0 { BACKGROUNDS.into() } else { INKS.into() };
        if part >= BASIC {
            // Estos pueden usar los básicos por su nombre.
            all.splice(0..0, PARTS[1..BASIC].iter().map(|(key, ..)| *key));
        }
        if PARTS[part].0 == "selected_text" {
            all.insert(0, PARTS[0].0);
        }
        if PARTS[part].2 {
            all.extend(GRADIENTS);
        }
        let now = &self.config.theme.values[part];
        let at = all.iter().position(|color| color == now);
        if let Err(e) = self.paint(part, all[turn(at, all.len(), forward)]) {
            self.notice = Some(e);
        }
    }

    /// Cuánto falta para el próximo fotograma de las animaciones, si hay algo moviéndose en pantalla.
    pub(super) fn next_tick(&self, now: Instant) -> Option<Duration> {
        let period = Duration::from_secs(1) / self.config.animations.fps;
        let next = |last: Instant| (last + period).saturating_duration_since(now);
        self.lively.get().then(|| self.ticked.map_or(Duration::ZERO, next))
    }

    /// Pasa al fotograma siguiente si ya toca. Devuelve si hay algo que volver a dibujar.
    pub(super) fn tick(&mut self, now: Instant) -> bool {
        let due = self.next_tick(now).is_some_and(|wait| wait.is_zero());
        if due {
            self.frame += 1;
            let id = self.player.track().map(|t| &*t.id);
            if id != self.song.as_deref() {
                self.song = id.map(Box::from);
                self.song_frame = self.frame;
            }
        }
        // Lo que empiece a moverse ahora espera un fotograma entero.
        if due || !self.lively.get() {
            self.ticked = Some(now);
        }
        due
    }

    /// Fotogramas desde que empezó la canción que suena.
    pub fn song_frame(&self) -> usize {
        self.frame - self.song_frame
    }
}

fn yes(on: bool) -> String {
    if on { "sí" } else { "no" }.into()
}

fn frames(all: &[String]) -> String {
    if all.is_empty() { "quieto".into() } else { all.join(" ") }
}

/// Los cuadros que se escriben separados por espacios, como lista de TOML.
fn array(frames: &str) -> String {
    let all: Vec<String> = frames.split_whitespace().map(quoted).collect();
    format!("[{}]", all.join(", "))
}

fn border(formula: &str) -> [Setting; 2] {
    let color = Setting::new("animations", "border_color", quoted(formula));
    [color, Setting::new("animations", "border", "true".into())]
}

fn titles(speed: String) -> [Setting; 2] {
    let speed = Setting::new("animations", "titles_speed", speed);
    [speed, Setting::new("animations", "titles", "true".into())]
}

/// La opción siguiente, o la anterior, tal como se escribe en el archivo: las que hay y, después, los archivos
/// de la persona.
fn next<T: Listed>(now: &Pick<T>, own: Vec<String>, forward: bool) -> String {
    let all: Vec<String> = T::ALL.iter().map(|(_, key, _)| (*key).into()).chain(own).collect();
    let at = all.iter().position(|key| key == now.key());
    quoted(&all[turn(at, all.len(), forward)])
}

/// El valor siguiente, o el anterior, de una lista ordenada que da la vuelta. `now` puede no estar.
fn near<T: Copy + PartialOrd>(all: &[T], now: T, forward: bool) -> T {
    let next = if forward { all.iter().find(|x| **x > now) } else { all.iter().rfind(|x| **x < now) };
    *next.unwrap_or(&all[if forward { 0 } else { all.len() - 1 }])
}

/// La posición siguiente, o la anterior, en una lista que da la vuelta.
fn turn(at: Option<usize>, len: usize, forward: bool) -> usize {
    match (at, forward) {
        (Some(at), true) => (at + 1) % len,
        (None, true) => 0,
        (Some(at), false) => (at + len - 1) % len,
        (None, false) => len - 1,
    }
}
