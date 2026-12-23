//! Personalizar la aplicación sin salir de ella: el menú, los colores y lo que se mueve. Cada cambio
//! se guarda en su archivo y se ve al momento.

use ratatui::style::Color;

use super::*;
use crate::config::{colors, quoted};
use crate::layout::{Bars, Borders, Panel, PlayerSize, Row};
use crate::theme::{BASIC, PARTS};
use crate::window;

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
    Cover,
    ListCovers,
    Sharp,
    Borders,
    Sidebar,
    SidebarWidth,
    Search,
    Player,
    PlayerSize,
    Visualizer,
    Bars,
    BarsHeight,
    Frames,
    Animations,
    Window,
    Font,
    FontSize,
}

impl Look {
    pub const ALL: [(Self, &str); 24] = [
        (Self::Theme, "Tema"),
        (Self::Colors, "Cambiar los colores…"),
        (Self::NewTheme, "Crear un tema a partir de este…"),
        (Self::File, "Abrir el archivo para editarlo"),
        (Self::Ground, "Fondo"),
        (Self::Background, "Imagen de fondo"),
        (Self::Strength, "Fuerza de la imagen"),
        (Self::Cover, "Portada de lo que suena"),
        (Self::ListCovers, "Portadas en las listas"),
        (Self::Sharp, "Portadas nítidas"),
        (Self::Borders, "Bordes"),
        (Self::Sidebar, "Barra lateral"),
        (Self::SidebarWidth, "Ancho de la barra lateral"),
        (Self::Search, "Buscador"),
        (Self::Player, "Reproductor"),
        (Self::PlayerSize, "Tamaño del reproductor"),
        (Self::Visualizer, "Visualizador"),
        (Self::Bars, "Forma de las barras"),
        (Self::BarsHeight, "Altura de las barras"),
        (Self::Frames, "Fotogramas por segundo"),
        (Self::Animations, "Animaciones"),
        (Self::Window, "Ventana propia"),
        (Self::Font, "Tipo de letra"),
        (Self::FontSize, "Tamaño de la letra"),
    ];

    fn row(self) -> usize {
        Self::ALL.iter().position(|(look, _)| *look == self).unwrap_or(0)
    }

    pub fn name(self) -> &'static str {
        Self::ALL[self.row()].1
    }
}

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

/// Los fotogramas por segundo que recorren las flechas; escribiéndolos vale cualquiera hasta 240.
const FRAMES: [u32; 9] = [15, 24, 30, 45, 60, 90, 120, 144, 240];
/// Los tamaños de letra que recorren las flechas; el 0 es el que traiga la ventana.
const SIZES: [u16; 14] = [0, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 24, 28];
/// Lo que ocupa una canción en una lista con portadas; en el archivo puede ser más.
const COVERS: [(u16, &str); 4] = [(0, "no"), (2, "pequeñas"), (3, "medianas"), (4, "grandes")];
/// Lo que se puede notar la imagen de fondo.
const STRENGTHS: [u8; 7] = [10, 20, 35, 50, 65, 80, 100];
const ELSEWHERE: &str = "En este sistema, la letra se cambia en los ajustes de la terminal";
/// La letra se puede elegir, pero no en la terminal en la que está.
const NOT_HERE: &str = "La letra se verá en la ventana propia: ábrela con Enter en su fila";
/// Los colores que se cambian para usar el fondo de la terminal: los que se leen sobre él.
const GROUND: [&str; 3] = ["background", "text", "dim"];

/// Fotogramas que tarda en aparecer una lista.
const APPEAR: usize = 4;

impl App {
    /// Lo que vale ahora una fila del menú.
    pub fn look(&self, look: Look) -> String {
        let (layout, bars) = (&self.config.layout, &self.config.visualizer);
        match look {
            Look::Theme => self.config.theme.name.clone(),
            Look::Colors | Look::NewTheme => String::new(),
            Look::File => self.file().and_then(|path| path.file_name()?.to_str()).unwrap_or("no hay").into(),
            Look::Background => match &*self.config.background.image {
                "" => "ninguna".into(),
                image => image.rsplit(['/', '\\']).next().unwrap_or(image).into(),
            },
            Look::Strength => format!("{} %", self.config.background.strength),
            Look::Cover => if self.config.ui.show_covers { "sí" } else { "no" }.into(),
            Look::ListCovers => {
                let rows = self.config.ui.list_covers;
                COVERS.iter().find(|(n, _)| *n == rows).map_or(format!("{rows} filas"), |(_, name)| (*name).into())
            }
            Look::Sharp if self.pictures.cell.is_none() => "tu terminal no puede".into(),
            Look::Sharp => if self.config.ui.sharp_images { "sí" } else { "no" }.into(),
            Look::Borders => {
                let named = Borders::ALL.iter().find(|(name, ..)| *name == layout.borders.name);
                named.map_or("los tuyos", |(_, text, _)| text).into()
            }
            Look::Sidebar => SIDES[self.side_place()].into(),
            Look::SidebarWidth if layout.sidebar_width == 0 => "automático".into(),
            Look::SidebarWidth => format!("{} celdas", layout.sidebar_width),
            Look::Search => PLACES[self.place(Row::Search)].into(),
            Look::Player => PLACES[self.place(Row::Player)].into(),
            Look::PlayerSize if layout.player == PlayerSize::Compact => "una línea".into(),
            Look::PlayerSize => "completo".into(),
            Look::Visualizer if !bars.enabled => "no".into(),
            Look::Visualizer => PLACES[self.place(Row::Visualizer)].into(),
            Look::Bars => {
                Bars::ALL.iter().find(|(style, ..)| *style == bars.style).map_or("", |(.., text)| text).into()
            }
            Look::BarsHeight => format!("{} filas", bars.height),
            // Los que se ven de verdad pueden ser menos: depende del equipo.
            Look::Frames => match self.spectrum.as_ref().map(Spectrum::frames_per_second) {
                Some(seen) if seen > 0 && self.player.is_playing() => format!("{} (salen {seen})", bars.fps),
                _ => bars.fps.to_string(),
            },
            Look::Ground if self.config.theme.background == Color::Reset => "el de la terminal".into(),
            Look::Ground => "el del tema".into(),
            Look::Window => if self.config.window.own { "sí" } else { "no" }.into(),
            Look::Font if self.config.font.name.is_empty() || !window::SUPPORTED => {
                if self.own_window { "automático" } else { "la de la terminal" }.into()
            }
            Look::Font => self.config.font.name.clone(),
            Look::FontSize if self.config.font.size == 0 || !window::SUPPORTED => {
                if self.own_window { "automático" } else { "el de la terminal" }.into()
            }
            Look::FontSize => format!("{} puntos", self.config.font.size),
            Look::Animations => if self.config.animations.enabled { "sí" } else { "no" }.into(),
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
        self.dialog = Some(Dialog::Look { selected: look.row(), offset: Cell::new(0) });
    }

    pub(super) fn open_colors(&mut self, selected: usize) {
        self.dialog = Some(Dialog::Colors { selected, offset: Cell::new(0) });
    }

    /// Una tecla en el menú. Devuelve si sigue abierto.
    pub(super) fn look_key(&mut self, selected: &mut usize, ev: &KeyEvent, action: Option<Action>) -> bool {
        let look = Look::ALL[*selected].0;
        match (ev.code, action) {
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
                Look::Window if window::SUPPORTED && !self.own_window => {
                    self.configure(&Setting::new("window", "own", "true".into()));
                    self.reopen = true;
                }
                Look::Font | Look::FontSize if !window::SUPPORTED => self.change(look, true),
                Look::Background | Look::Strength | Look::Frames | Look::Font | Look::FontSize => {
                    self.ask_name(Naming::Value(look), None)
                }
                _ => self.change(look, true),
            },
            _ => {
                move_in(selected, Look::ALL.len(), action);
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
    fn change(&mut self, look: Look, forward: bool) {
        let turn = |at: usize, len: usize| turn(Some(at), len, forward);
        let layout = &self.config.layout;
        let set = |section, key, value| vec![Setting::new(section, key, value)];
        let settings = match look {
            Look::Theme => return self.change_theme(forward),
            Look::Colors | Look::NewTheme | Look::File => return,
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
                    self.notice = Some(match self.config.create_backgrounds() {
                        Ok(folder) => format!("Pon imágenes en {}, o pulsa Enter y escribe la ruta", folder.display()),
                        Err(e) => e,
                    });
                    return;
                }
                let at = all.iter().position(|image| image == now);
                set("background", "image", quoted(&all[self::turn(at, all.len(), forward)]))
            }
            Look::Strength => {
                set("background", "strength", near(&STRENGTHS, self.config.background.strength, forward).to_string())
            }
            Look::Cover => set("ui", "show_covers", (!self.config.ui.show_covers).to_string()),
            Look::ListCovers => {
                let rows = near(&COVERS.map(|(n, _)| n), self.config.ui.list_covers, forward);
                set("ui", "list_covers", rows.to_string())
            }
            Look::Sharp if self.pictures.cell.is_none() => {
                self.notice = Some("Hace falta una terminal que pinte imágenes, como Windows Terminal 1.22".into());
                return;
            }
            Look::Sharp => set("ui", "sharp_images", (!self.config.ui.sharp_images).to_string()),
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
            Look::Search => set("layout", "rows", self.moved(Row::Search, turn(self.place(Row::Search), 3))),
            Look::Player => set("layout", "rows", self.moved(Row::Player, turn(self.place(Row::Player), 3))),
            Look::PlayerSize => {
                let size = if layout.player == PlayerSize::Full { "compact" } else { "full" };
                set("layout", "player", quoted(size))
            }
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
                let at = Bars::ALL.iter().position(|(style, ..)| *style == self.config.visualizer.style);
                set("visualizer", "style", quoted(Bars::ALL[self::turn(at, Bars::ALL.len(), forward)].1))
            }
            Look::BarsHeight => {
                let height = self.config.visualizer.height;
                let height = if forward { (height + 1).min(20) } else { (height - 1).max(2) };
                set("visualizer", "height", height.to_string())
            }
            Look::Frames => set("visualizer", "fps", near(&FRAMES, self.config.visualizer.fps, forward).to_string()),
            Look::Animations => set("animations", "enabled", (!self.config.animations.enabled).to_string()),
            Look::Window if window::SUPPORTED => {
                let own = !self.config.window.own;
                if own != self.own_window {
                    self.notice = Some(
                        if own {
                            "Será así al volver a abrirla; con Enter, ahora"
                        } else {
                            "Será así al volver a abrirla"
                        }
                        .into(),
                    );
                }
                set("window", "own", own.to_string())
            }
            Look::Window => {
                self.notice = Some("La ventana propia solo está en Windows".into());
                return;
            }
            Look::Font | Look::FontSize if !window::SUPPORTED => {
                self.notice = Some(ELSEWHERE.into());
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
        };
        settings.iter().for_each(|setting| self.configure(setting));
    }

    /// Lo que vale una fila que se puede escribir, tal como se escribe.
    pub(super) fn written(&self, look: Look) -> String {
        match look {
            Look::Frames => self.config.visualizer.fps.to_string(),
            Look::FontSize => self.config.font.size.to_string(),
            Look::Strength => self.config.background.strength.to_string(),
            Look::Background => self.config.background.image.clone(),
            _ => self.config.font.name.clone(),
        }
    }

    /// Cambia una fila del menú por lo que se ha escrito.
    pub(super) fn write(&mut self, look: Look, text: &str) -> Result<(), String> {
        let number = || text.parse::<u32>().map(|n| n.to_string()).map_err(|_| "Escribe un número".to_owned());
        self.config.set(&match look {
            Look::Frames => Setting::new("visualizer", "fps", number()?),
            Look::FontSize => Setting::new("font", "size", number()?),
            Look::Strength => Setting::new("background", "strength", number()?),
            // El Explorador de Windows copia las rutas entre comillas.
            Look::Background => Setting::new("background", "image", quoted(text.trim_matches('"'))),
            _ => Setting::new("font", "name", quoted(text)),
        })?;
        self.configured();
        Ok(())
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
    fn configured(&mut self) {
        self.player.configure(&self.config.player);
        let on = self.config.visualizer.enabled;
        if on != self.spectrum.is_some() {
            self.spectrum = on.then(Spectrum::default);
        }
        if self.config.font != self.asked_font {
            self.asked_font.clone_from(&self.config.font);
            self.font = Some(self.asked_font.clone());
            if window::SUPPORTED && !self.own_window {
                self.notice = Some(NOT_HERE.into());
            }
        }
    }

    /// Aplica los cambios hechos en los archivos con otro programa. Devuelve si había alguno.
    pub fn reload(&mut self) -> bool {
        let Some(done) = self.config.reload() else { return false };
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

    /// Las filas visibles de una lista de `height` que acaba de abrirse.
    pub fn appeared(&self, height: usize) -> usize {
        let frames = self.frame - self.born + 1;
        if !self.config.animations.enabled || !self.config.animations.lists || frames >= APPEAR {
            return height;
        }
        self.lively.set(true);
        (height * frames).div_ceil(APPEAR)
    }

    /// Fotogramas desde que empezó la canción que suena.
    pub fn song_frame(&self) -> usize {
        self.frame - self.song_frame
    }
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
