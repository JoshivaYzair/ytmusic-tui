//! Estado de la aplicación y cómo lo cambia cada acción.

mod account;
mod arts;
mod beat;
mod gallery;
mod keyboard;
mod links;
mod look;
mod lyrics;
mod mouse;
mod orders;
mod palette;
mod pictures;
mod scene;
mod session;
mod sides;
mod studio;
mod tailor;

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Rect;

use crate::account::{Change, Job as AccountJob, LIKES};
use crate::config::{Config, Setting};
use crate::design::map::What;
use crate::keys::{Action, Key, physical, typed};
use crate::library::Library;
use crate::model::{Collection, CollectionKind, Item, Menu, Track};
use crate::player::Player;
use crate::sections;
use crate::shades::Shades;
use crate::spectrum::Spectrum;
use crate::ui::{Glow, Slide, Stage};
use crate::window::Place;
use crate::youtube::{Error, Filter, Job, Mine, Page, Reply, Request, is_group};
use crate::{art, audio};
pub use account::{Choice, Connect, Step};
use arts::Arts;
pub use arts::HEARD;
use beat::Beat;
pub use gallery::Choose;
pub use keyboard::{GROUPS as KEY_GROUPS, KeyRow, Keyboard, Wait, Wanted};
pub use links::Links;
pub use look::{Look, Moment};
pub use lyrics::{Karaoke, Verses, shift};
pub use mouse::Hit;
use orders::Asked;
pub use palette::{Icon, Offer, Palette, Target};
pub use pictures::Pictures;
use scene::Backdrop;
pub use scene::Moving;
use session::Kept;
pub use studio::{Row as ArtRow, Sample, Studio};
pub use tailor::Trait;

const MAX_DEPTH: usize = 16;
/// Letras que admite un cuadro de texto, y el que pide un archivo.
const MAX_TEXT: usize = 100;
const MAX_PATH: usize = 260;
/// Líneas de la letra que se pasan de una vez.
const VERSES: isize = 8;
/// Lo que se ve el volumen en grande después de cambiarlo.
const VOLUME_SHOWN: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Home,
    Search,
    Explore,
    Library,
    Liked,
    Recent,
    Playlists,
    Albums,
    Artists,
}

impl Section {
    /// En el orden de `sections::ENTRIES`, que tiene sus nombres.
    pub const ALL: [Section; sections::OWN] = [
        Section::Home,
        Section::Search,
        Section::Explore,
        Section::Library,
        Section::Liked,
        Section::Recent,
        Section::Playlists,
        Section::Albums,
        Section::Artists,
    ];
}

/// Categorías de resultados, en el orden de `Filter::ALL`.
pub const TABS: [&str; 4] = ["Canciones", "Artistas", "Álbumes", "Playlists"];

/// Filas que se cargan como mucho en una lista.
const MAX_ROWS: usize = 1000;
/// Canciones que se usan para recomendar otras, y las que se enseñan de cada una.
const SEEDS: usize = 6;
const PER_SEED: usize = 10;
/// Con la selección a esta distancia del final se piden las filas siguientes.
const LOAD_AHEAD: usize = 10;

#[derive(Debug)]
pub enum Load {
    /// Todavía no se ha pedido.
    Waiting,
    Loading(u32),
    Ready,
    Failed(Error),
}

/// Una lista de YouTube Music y en qué punto está su carga.
#[derive(Debug)]
pub struct List {
    request: Request,
    pub items: Vec<Item>,
    more: Option<Box<str>>,
    pub load: Load,
}

impl List {
    fn new(request: Request) -> Self {
        Self { request, items: Vec::new(), more: None, load: Load::Waiting }
    }

    pub fn has_more(&self) -> bool {
        self.more.is_some()
    }

    fn receive(&mut self, result: Result<Page, Error>) {
        match result {
            Ok(page) => {
                self.items.extend(page.items);
                self.more = page.more.filter(|_| self.items.len() < MAX_ROWS);
                self.load = Load::Ready;
            }
            Err(e) => self.load = Load::Failed(e),
        }
    }

    /// La petición de lo que falta por cargar, si falta algo y no está ya pedido.
    fn next(&mut self, last_id: &mut u32) -> Option<Job> {
        if matches!(self.load, Load::Loading(_)) {
            return None;
        }
        let request = match &self.more {
            Some(token) => self.request.more(token.clone()),
            None if self.items.is_empty() => self.request.clone(),
            None => return None,
        };
        *last_id = last_id.wrapping_add(1);
        self.load = Load::Loading(*last_id);
        Some(Job { id: *last_id, request })
    }
}

#[derive(Debug)]
pub enum Content {
    List(List),
    Search {
        query: Box<str>,
        tab: usize,
        lists: Box<[List; 4]>,
    },
    /// Filas que no vienen de la red y no cambian mientras se ven.
    Local(Vec<Item>),
    /// Una sección de la biblioteca de este PC, que se rehace cuando cambia.
    Library(Section, Vec<Item>),
    /// Las canciones de una playlist creada en la aplicación.
    Own(u32, Vec<Item>),
    /// Se lee de la cola al dibujar, sin copiarla.
    Queue,
}

/// Lo que muestra el panel central. Abrir algo apila una vista; volver la quita.
#[derive(Debug)]
pub struct View {
    title: Box<str>,
    /// La sección que es, que se llama como diga la configuración.
    pub section: Option<Section>,
    pub content: Content,
    pub selected: usize,
    /// Primera fila visible. La ajusta el dibujo, que es quien sabe cuántas caben.
    pub offset: Cell<usize>,
}

impl View {
    fn new(title: &str, content: Content) -> Self {
        Self { title: title.into(), section: None, content, selected: 0, offset: Cell::new(0) }
    }

    fn of(section: Section, content: Content) -> Self {
        Self { section: Some(section), ..Self::new("", content) }
    }

    /// La lista de red que se está viendo, si es de red.
    pub fn list(&self) -> Option<&List> {
        match &self.content {
            Content::List(list) => Some(list),
            Content::Search { tab, lists, .. } => Some(&lists[*tab]),
            _ => None,
        }
    }

    fn list_mut(&mut self) -> Option<&mut List> {
        match &mut self.content {
            Content::List(list) => Some(list),
            Content::Search { tab, lists, .. } => Some(&mut lists[*tab]),
            _ => None,
        }
    }

    /// Las filas de la vista; `None` en la cola.
    pub fn items(&self) -> Option<&[Item]> {
        match &self.content {
            Content::Queue => None,
            Content::Local(items) | Content::Library(_, items) | Content::Own(_, items) => Some(items),
            _ => self.list().map(|l| l.items.as_slice()),
        }
    }

    /// Los títulos de grupo no se seleccionan: pasa a la fila siguiente o, si no hay, a la
    /// anterior.
    fn skip_headings(&mut self, down: bool) {
        let Some(items) = self.items() else { return };
        let is_row = |i: &usize| !matches!(items.get(*i), Some(Item::Heading(_)));
        let at = self.selected;
        let (after, before) = ((at..items.len()).find(is_row), (0..=at).rev().find(is_row));
        self.selected = if down { after.or(before) } else { before.or(after) }.unwrap_or(0);
    }

    /// Deja la selección en una fila que exista cuando han cambiado.
    fn clamp(&mut self) {
        self.selected = self.selected.min(self.items().map_or(0, <[Item]>::len).saturating_sub(1));
        self.skip_headings(true);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Content,
}

/// Un cuadro encima de todo lo demás: mientras está abierto, las teclas son suyas.
#[derive(Debug)]
pub enum Dialog {
    /// Con la primera línea visible.
    Help(Cell<usize>),
    /// Buscar o dar una orden.
    Palette(Box<Palette>),
    /// Pide el nombre de una playlist. Una nueva puede empezar con una canción.
    Name { input: Input, what: Naming, track: Option<Arc<Track>> },
    /// Pegar enlaces de YouTube para una playlist.
    Links(Box<Links>),
    /// En qué playlist guardar una canción: las filas son las de `App::choices`.
    Pick { track: Arc<Track>, selected: usize, offset: Cell<usize> },
    /// Pregunta antes de algo que no se puede deshacer.
    Confirm { title: &'static str, question: String, accept: &'static str, what: Confirmed },
    /// Los pasos para conectar la cuenta.
    Connect(Connect),
    /// El menú de personalizar, con la fila elegida.
    Look { look: Look, offset: Cell<usize> },
    /// Una sección de la pantalla.
    Section { what: What, selected: usize, offset: Cell<usize> },
    /// Las entradas de Library.
    Entries { selected: usize, offset: Cell<usize> },
    /// Elegir la imagen de fondo.
    Gallery { selected: usize, offset: Cell<usize> },
    /// El taller de las animaciones.
    Studio(Box<Studio>),
    /// Las teclas, para cambiarlas.
    Keys(Keyboard),
    /// La portada de lo que suena, en grande.
    Cover,
    /// La letra de lo que suena, en grande.
    Lyrics,
    /// Los colores del tema.
    Colors { selected: usize, offset: Cell<usize> },
    /// Algo que no cabe en un aviso.
    Message { title: &'static str, text: String },
}

/// Una playlist que se puede cambiar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Playlist {
    /// En este PC, con su número.
    Pc(u32),
    Account(Arc<Collection>),
}

/// Para qué se pide un nombre.
#[derive(Debug, Clone)]
pub enum Naming {
    New,
    /// Una playlist nueva con las canciones de `App::linked`.
    Links,
    NewInAccount,
    Rename(Playlist),
    /// Un tema propio.
    Theme,
    /// Un color, por su posición en `theme::PARTS`.
    Color(usize),
    /// Lo que vale una fila del menú de personalizar.
    Value(Look),
    /// Lo mismo de una sección.
    Trait(What, Trait),
    /// El nombre de una entrada de Library, y su icono.
    Entry(usize),
    Icon(usize),
    /// Una animación, y el momento que se tenía elegido.
    Art(art::Kind, Option<Moment>),
    /// La orden que da una tecla.
    Shortcut(Key),
}

#[derive(Debug)]
pub enum Confirmed {
    Delete(Playlist),
    Disconnect,
    /// Abrir la aplicación en su propia ventana.
    Window,
    /// Dejar las teclas como venían.
    Keys,
    /// Borrar una animación de la persona.
    Art {
        kind: art::Kind,
        moment: Option<Moment>,
        file: String,
    },
}

/// Lo que identifica lo que hay en pantalla, para saber cuándo cambia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub view: u64,
    pub tab: usize,
    /// Está cargando y todavía no hay nada que enseñar.
    pub loading: bool,
    pub dialog: u64,
    pub song: u64,
    pub theme: u64,
}

/// Texto de un cuadro; el cursor cuenta caracteres, no bytes.
#[derive(Debug, Default)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
}

impl Input {
    fn new(text: &str) -> Self {
        Self { text: text.into(), cursor: text.chars().count() }
    }

    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |(i, _)| i)
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte(self.cursor)]
    }

    /// Atiende una tecla sin pasar de `max` letras.
    fn key(&mut self, ev: &KeyEvent, max: usize) -> bool {
        let len = self.text.chars().count();
        match ev.code {
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(len),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = len,
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.byte(self.cursor));
            }
            KeyCode::Delete if self.cursor < len => {
                self.text.remove(self.byte(self.cursor));
            }
            _ => match typed(ev) {
                Some(c) if len < max => {
                    self.text.insert(self.byte(self.cursor), c);
                    self.cursor += 1;
                }
                _ => return false,
            },
        }
        true
    }
}

pub struct App {
    pub config: Config,
    pub player: Player,
    pub focus: Focus,
    /// Entrada seleccionada del menú: las secciones y, después, las playlists propias.
    pub side: usize,
    /// Si se ven las secciones y las playlists, y si van una al lado de otra; lo dice el dibujo.
    pub menus: Cell<(Option<bool>, Option<bool>)>,
    /// Dónde está cada sección de la pantalla; lo dice el dibujo.
    pub spots: RefCell<Vec<(What, Rect)>>,
    /// Las tarjetas que caben a lo ancho, o 0 si la lista no va en tarjetas; lo mismo.
    pub across: Cell<usize>,
    pub side_offset: Cell<usize>,
    /// Lo mismo para el cuadro de las playlists.
    pub lists_offset: Cell<usize>,
    /// Lo último que se ha escrito en el buscador, lo más nuevo primero.
    typed: Vec<String>,
    /// Lo que se ha pedido con una orden y va a sonar cuando llegue.
    asked: Vec<Asked>,
    /// Nunca está vacía: la primera es la sección abierta.
    views: Vec<View>,
    pub library: Library,
    pub dialog: Option<Dialog>,
    /// Aviso que se borra con la siguiente tecla.
    pub notice: Option<String>,
    /// Filas que caben en la lista; la fija el dibujo y la usa el avance por páginas.
    pub page: Cell<usize>,
    pub quit: bool,
    /// El archivo que el bucle principal abre en un editor.
    pub edit: Option<PathBuf>,
    /// En qué ventana está; lo dice `main`.
    pub place: Place,
    /// El bucle principal tiene que poner al día la ventana propia.
    pub restyle: bool,
    /// Hay que cerrar y abrir la aplicación en su propia ventana.
    pub reopen: bool,
    /// Hay que quitar el perfil de la ventana propia.
    pub forget: bool,
    /// Hay que preguntar por una imagen del equipo.
    pub browse: bool,
    /// Las imágenes que se ofrecen en la galería.
    gallery: Vec<String>,
    /// Lo que se mueve al pasar de una cosa a otra.
    pub stage: RefCell<Stage>,
    /// Los colores que están cambiando, lo que está apagado lo de detrás del buscador y por dónde va la barra.
    pub glow: RefCell<Glow>,
    pub veil: Slide,
    pub bar: Slide,
    /// Una zona en la que ya se mueve algo por su cuenta.
    pub busy: Cell<Rect>,
    /// Los dibujos hechos hasta ahora.
    pub draws: Cell<u32>,
    /// El cuadro abierto; lo dice el dibujo.
    pub dialog_area: Cell<Rect>,
    backdrop: Backdrop,
    pub arts: Arts,
    /// Lo que se puede pulsar con el ratón; lo apunta el dibujo.
    pub hits: RefCell<Vec<(Rect, Hit)>>,
    /// El volumen, mientras se arrastra.
    held: Option<Rect>,
    /// El momento que se está dibujando; lo dice el dibujo.
    pub clock: Cell<Option<Instant>>,
    /// Hasta cuándo se ve el volumen en grande.
    volume_until: Option<Instant>,
    /// El visualizador. Apagado no existe: ni memoria ni cálculos.
    pub spectrum: Option<Spectrum>,
    pub pictures: Pictures,
    pub karaoke: Karaoke,
    /// Barras del visualizador que caben en pantalla; las fija el dibujo.
    pub room: Cell<usize>,
    /// Los colores de la terminal, si los ha dicho.
    pub shades: Shades,
    /// El reloj de lo que se mueve.
    beat: Beat,
    /// Cuándo empezó en él la canción que suena, y cuál es.
    song_start: Duration,
    song: Option<Box<str>>,
    /// Peticiones que el bucle principal manda al hilo de red.
    pub outbox: Vec<Job>,
    /// Si hay una cuenta conectada.
    pub account: bool,
    /// Encargos que el bucle principal manda al hilo de la cuenta.
    pub accounts: Vec<AccountJob>,
    /// Páginas que el bucle principal abre en el navegador.
    pub links: Vec<String>,
    /// Donde el navegador deja lo que descarga.
    pub downloads: Option<PathBuf>,
    /// Las playlists de la cuenta entre las que se elige al guardar una canción.
    mine: Option<List>,
    /// Los enlaces, mientras se pregunta cómo se llama su playlist.
    linked: Option<Box<Links>>,
    last_id: u32,
    /// Lo que se guardó por última vez para seguir ahí; `None` si no hay nada guardado.
    kept: Option<Kept>,
}

impl App {
    pub fn new(config: Config, library: Library) -> Self {
        let mut app = Self {
            player: Player::new(&config.player),
            spectrum: None,
            place: Place::default(),
            // Aunque sea la de siempre: el ejecutable puede haber cambiado de carpeta.
            restyle: true,
            reopen: false,
            forget: false,
            browse: false,
            gallery: Vec::new(),
            stage: RefCell::default(),
            glow: RefCell::default(),
            veil: Slide::default(),
            bar: Slide::default(),
            busy: Cell::default(),
            draws: Cell::new(0),
            dialog_area: Cell::default(),
            backdrop: Backdrop::default(),
            arts: Arts::default(),
            hits: RefCell::default(),
            held: None,
            clock: Cell::default(),
            volume_until: None,
            config,
            focus: Focus::Sidebar,
            side: 0,
            menus: Cell::new((Some(false), Some(false))),
            spots: RefCell::default(),
            across: Cell::new(0),
            side_offset: Cell::new(0),
            lists_offset: Cell::new(0),
            typed: Vec::new(),
            asked: Vec::new(),
            views: Vec::new(),
            library,
            dialog: None,
            notice: None,
            page: Cell::new(1),
            quit: false,
            edit: None,
            pictures: Pictures::default(),
            karaoke: Karaoke::default(),
            room: Cell::new(0),
            shades: Shades::default(),
            beat: Beat::default(),
            song_start: Duration::ZERO,
            song: None,
            outbox: Vec::new(),
            account: false,
            accounts: Vec::new(),
            links: Vec::new(),
            downloads: std::env::home_dir().map(|home| home.join("Downloads")),
            mine: None,
            linked: None,
            last_id: 0,
            kept: Some(Kept::default()),
        };
        app.set_scene(false);
        app.set_arts(false);
        app.set_designs(false);
        app.set_ears();
        app.open_section(Section::Home, Instant::now());
        app.settle_side();
        app.resume();
        app
    }

    pub fn view(&self) -> &View {
        self.views.last().expect("siempre hay una vista")
    }

    fn view_mut(&mut self) -> &mut View {
        self.views.last_mut().expect("siempre hay una vista")
    }

    /// Cómo se llama lo que se está viendo.
    pub fn title(&self) -> &str {
        let view = self.view();
        view.section.map_or(&view.title, |section| self.config.sections.name(section as usize))
    }

    pub fn len(&self) -> usize {
        self.view().items().map_or(self.player.queue.len(), <[Item]>::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Atiende una tecla. Devuelve si hay algo que volver a dibujar.
    pub fn key(&mut self, ev: &KeyEvent, now: Instant) -> bool {
        let had_notice = self.notice.take().is_some();
        let action = self.config.keys.get(ev);
        let changed = if let Some(dialog) = self.dialog.take() {
            // En un cuadro, las de moverse siempre valen para moverse.
            self.dialog_key(dialog, ev, physical(ev).or(action), now)
        } else if let Some(order) = self.config.keys.order(ev).map(String::from) {
            if let Err(why) = self.line(&order, now) {
                self.notice = Some(why);
            }
            true
        } else {
            // Con mayúsculas, las flechas siempre son para avanzar y retroceder en la canción.
            let glides = !ev.modifiers.contains(KeyModifiers::SHIFT);
            action.is_some_and(|a| self.glide(a).filter(|_| glides).unwrap_or_else(|| self.act(a, now)))
        };
        // Lo que se enseña en el taller también puede querer oír la música.
        self.set_ears();
        changed || had_notice
    }

    /// Atiende una tecla con un cuadro abierto, que llega cerrado: aquí se decide si sigue.
    fn dialog_key(&mut self, mut dialog: Dialog, ev: &KeyEvent, action: Option<Action>, now: Instant) -> bool {
        // Mientras se espera una tecla, ninguna hace lo suyo.
        if let Dialog::Keys(keyboard) = &mut dialog
            && keyboard.wait.is_some()
        {
            if self.keyboard_key(keyboard, ev, action, now) {
                self.dialog = Some(dialog);
            }
            return true;
        }
        // Si las letras son texto, solo mandan las teclas que no escriben nada.
        let writing = match &dialog {
            Dialog::Name { .. } | Dialog::Palette(_) | Dialog::Links(_) => true,
            Dialog::Connect(connect) => connect.step == Step::File,
            _ => false,
        };
        let action = action.filter(|_| !writing || typed(ev).is_none());
        if action == Some(Action::Quit) {
            self.quit = true;
            return true;
        }
        match &mut dialog {
            // La ayuda se recorre con las flechas; cualquier otro atajo la cierra y hace lo suyo.
            Dialog::Help(offset) => match action {
                // El dibujo recorta el límite inferior.
                Some(Action::Down) => offset.set(offset.get() + 1),
                Some(Action::Last) => offset.set(usize::MAX >> 1),
                Some(Action::Up) => offset.set(offset.get().saturating_sub(1)),
                Some(Action::First) => offset.set(0),
                Some(Action::Help | Action::Back) => return true,
                Some(Action::Select) => {
                    self.open_keyboard(None);
                    return true;
                }
                Some(action) => return self.act(action, now),
                None => {}
            },
            Dialog::Name { input, what, track } => match ev.code {
                KeyCode::Esc => {
                    match what {
                        Naming::Theme => self.open_look(Look::NewTheme),
                        Naming::Color(part) => self.open_colors(*part),
                        Naming::Value(Look::Background) => self.open_gallery(),
                        Naming::Value(look) => self.open_look(*look),
                        Naming::Trait(what, part) => self.open_section_look(*what, *part),
                        Naming::Entry(entry) | Naming::Icon(entry) => self.open_entries(*entry),
                        Naming::Shortcut(_) => self.open_keyboard(None),
                        Naming::Links => self.back_to_links(),
                        Naming::Art(kind, moment) => self.open_studio(*kind, *moment, None),
                        _ => {}
                    }
                    return true;
                }
                KeyCode::Enter => {
                    let name = input.text.trim().to_owned();
                    if let Err(why) = self.name(&name, what, track.as_ref()) {
                        self.notice = Some(why);
                        // Lo escrito no se pierde.
                        self.dialog = Some(dialog);
                    }
                    return true;
                }
                _ => {
                    let path = matches!(what, Naming::Value(Look::Background));
                    input.key(ev, if path { MAX_PATH } else { MAX_TEXT });
                }
            },
            Dialog::Pick { track, selected, .. } => {
                let choices = self.choices();
                let last = choices.len() - 1;
                match action {
                    Some(Action::Back) => return true,
                    Some(Action::Select) => {
                        let track = track.clone();
                        match &choices[(*selected).min(last)] {
                            Choice::New => self.ask_name(Naming::New, Some(track)),
                            Choice::NewInAccount => self.ask_name(Naming::NewInAccount, Some(track)),
                            Choice::In(playlist) => self.add_to(playlist, &track),
                        }
                        return true;
                    }
                    _ => move_in(selected, choices.len(), action),
                }
            }
            Dialog::Look { look, .. } => {
                let before = look.place().0;
                if !self.look_key(look, ev, action) {
                    return true;
                }
                // Otro grupo empieza por arriba.
                if look.place().0 != before {
                    dialog = Dialog::Look { look: *look, offset: Cell::new(0) };
                }
            }
            Dialog::Section { what, selected, .. } => {
                if !self.section_key(what, selected, ev, action) {
                    return true;
                }
            }
            Dialog::Entries { selected, .. } => {
                if !self.entries_key(selected, ev, action) {
                    return true;
                }
            }
            Dialog::Keys(keyboard) => {
                if !self.keyboard_key(keyboard, ev, action, now) {
                    return true;
                }
            }
            Dialog::Gallery { selected, .. } => {
                if !self.gallery_key(selected, ev, action) {
                    return true;
                }
            }
            Dialog::Studio(studio) => {
                if !self.studio_key(studio, ev, action) {
                    return true;
                }
            }
            Dialog::Colors { selected, .. } => {
                if !self.colors_key(selected, ev, action) {
                    return true;
                }
            }
            Dialog::Cover => match action {
                Some(Action::Back | Action::Select | Action::FullCover) => return true,
                // Aquí no hay ninguna lista.
                Some(Action::Up | Action::Down | Action::PageUp | Action::PageDown) => {}
                Some(Action::First | Action::Last | Action::SwitchPanel) => {}
                Some(action) => {
                    let closes = self.act_behind(action, now);
                    if closes {
                        return true;
                    }
                }
                None => {}
            },
            Dialog::Lyrics => match action {
                Some(Action::Back | Action::Lyrics) => return true,
                Some(Action::Select) => {
                    self.choose_verse(now);
                }
                Some(Action::Up) => _ = self.move_verse(-1, now),
                Some(Action::Down) => _ = self.move_verse(1, now),
                Some(Action::PageUp) => _ = self.move_verse(-VERSES, now),
                Some(Action::PageDown) => _ = self.move_verse(VERSES, now),
                Some(Action::First) => _ = self.move_verse(isize::MIN, now),
                Some(Action::Last) => _ = self.move_verse(isize::MAX, now),
                Some(Action::SwitchPanel) => {}
                Some(action) => {
                    let closes = self.act_behind(action, now);
                    if closes {
                        return true;
                    }
                }
                None => {}
            },
            Dialog::Message { .. } => {
                if matches!(action, Some(Action::Back | Action::Select)) {
                    return true;
                }
            }
            Dialog::Confirm { what, .. } => match action {
                Some(Action::Back) => {
                    if let Confirmed::Art { kind, moment, file } = what {
                        self.open_studio(*kind, *moment, Some(file));
                    }
                    return true;
                }
                Some(Action::Select) => {
                    match what {
                        Confirmed::Delete(playlist) => self.delete(playlist),
                        Confirmed::Disconnect => self.disconnect(),
                        Confirmed::Window => self.open_window(),
                        Confirmed::Keys => self.reset_keys(),
                        Confirmed::Art { kind, moment, file } => self.delete_art(*kind, *moment, file),
                    }
                    return true;
                }
                _ => {}
            },
            Dialog::Palette(_) => {
                let Dialog::Palette(palette) = dialog else { return true };
                self.palette_key(palette, ev, now);
                return true;
            }
            Dialog::Links(_) => {
                let Dialog::Links(links) = dialog else { return true };
                self.links_key(links, ev, now);
                return true;
            }
            Dialog::Connect(_) => {
                let Dialog::Connect(connect) = dialog else { return true };
                self.connect_key(connect, ev);
                return true;
            }
        }
        self.dialog = Some(dialog);
        true
    }

    /// Hace algo con la portada o la letra en grande, que llega cerrada. Devuelve si se queda así: lo que abre
    /// otra cosa la cierra; con lo que cambia la música o el aspecto se sigue viendo.
    fn act_behind(&mut self, action: Action, now: Instant) -> bool {
        const STAYS: [Action; 14] = [
            Action::PlayPause,
            Action::Next,
            Action::Previous,
            Action::SeekBack,
            Action::SeekForward,
            Action::VolumeUp,
            Action::VolumeDown,
            Action::Shuffle,
            Action::Repeat,
            Action::Like,
            Action::LyricsSooner,
            Action::LyricsLater,
            Action::Visualizer,
            Action::Theme,
        ];
        self.act(action, now);
        self.dialog.is_some() || !STAYS.contains(&action)
    }

    pub fn act(&mut self, action: Action, now: Instant) -> bool {
        match action {
            Action::Up => return self.step(|at, _, _| at.saturating_sub(1)),
            Action::Down => return self.step(|at, _, _| at + 1),
            Action::PageUp => return self.step(|at, page, _| at.saturating_sub(page)),
            Action::PageDown => return self.step(|at, page, _| at + page),
            Action::First => return self.step(|_, _, _| 0),
            Action::Last => return self.step(|_, _, len| len),
            Action::Select => self.select(now),
            Action::Back => self.back(),
            Action::SwitchPanel => self.switch_panel(),
            Action::Search => self.open_palette("", now),
            Action::Command => self.open_palette("/", now),
            // Sin esto, el atajo parecería no funcionar.
            Action::PlayPause | Action::Next | Action::Previous if self.player.queue.is_empty() => self.nothing_plays(),
            Action::SeekBack | Action::SeekForward | Action::FullCover | Action::Lyrics
                if self.player.track().is_none() =>
            {
                self.nothing_plays();
            }
            Action::PlayPause => self.player.toggle(now),
            Action::Next => self.player.next(),
            Action::Previous => self.player.previous(now),
            Action::SeekBack => self.player.seek(false, now),
            Action::SeekForward => self.player.seek(true, now),
            Action::VolumeUp | Action::VolumeDown => {
                self.player.change_volume(action == Action::VolumeUp);
                self.show_volume(now);
            }
            Action::Shuffle => {
                let on = !self.player.queue.is_shuffled();
                self.player.queue.set_shuffled(on);
                self.notice = Some(format!("Aleatorio: {}", if on { "sí" } else { "no" }));
            }
            Action::Repeat => {
                self.player.cycle_repeat();
                self.notice = Some(format!("Repetir: {}", self.player.repeat.label()));
            }
            Action::Like => self.like(),
            Action::QueueAdd => self.queue_add(),
            Action::QueueRemove => self.remove(),
            Action::QueueShow => self.show_queue(),
            Action::Save => self.save(),
            Action::Links => self.add_links(),
            Action::Rename => self.rename(),
            Action::FullCover => self.dialog = Some(Dialog::Cover),
            Action::Lyrics => self.open_lyrics(),
            Action::LyricsSooner => self.shift_lyrics(true),
            Action::LyricsLater => self.shift_lyrics(false),
            Action::Visualizer => self.toggle_spectrum(),
            Action::Theme => self.change_theme(true),
            Action::Customize => self.customize(),
            Action::Help => self.dialog = Some(Dialog::Help(Cell::new(0))),
            Action::Quit => self.quit = true,
        }
        self.remember();
        true
    }

    fn show_volume(&mut self, now: Instant) {
        if self.config.volume.popup {
            self.volume_until = Some(now + VOLUME_SHOWN);
        } else {
            self.notice = Some(format!("Volumen: {}%", self.player.volume));
        }
    }

    fn nothing_plays(&mut self) {
        let select = self.config.keys.label(Action::Select);
        self.notice = Some(format!("No hay nada que reproducir: elige una canción y pulsa {select}"));
    }

    fn toggle_spectrum(&mut self) {
        let on = !self.config.visualizer.enabled;
        self.configure(&Setting::new("visualizer", "enabled", on.to_string()));
        let state = match (on, self.room.get()) {
            (false, _) => "no",
            (true, 0) if !self.has_piece(What::Visualizer) => "sí, pero tu disposición de la pantalla no lo incluye",
            (true, 0) => "sí, pero hace falta una ventana más alta para verlo",
            (true, _) => "sí",
        };
        self.notice.get_or_insert(format!("Visualizador: {state}"));
    }

    /// Cuánto falta para que cambie algo en pantalla sin que nadie pulse nada; `None`, nunca.
    pub fn next_update(&self, now: Instant) -> Option<Duration> {
        let volume = self.volume_until.and_then(|until| until.checked_duration_since(now)).filter(|w| !w.is_zero());
        let beat = self.next_beat(now);
        if self.is_moving() {
            // Lo demás sale en el fotograma siguiente: así no hay dibujos entre medias, que se ven como tirones.
            return beat;
        }
        let all = [
            beat,
            self.player.next_update(now),
            self.next_background(now),
            self.next_studio(now),
            self.next_question(now),
            self.next_verse(now),
            volume,
        ];
        all.into_iter().flatten().min()
    }

    /// Si se ve el volumen en grande.
    pub fn shows_volume(&self, now: Instant) -> bool {
        self.volume_until.is_some_and(|until| now < until)
    }

    /// Si se está pasando de una cosa a otra.
    pub fn is_changing(&self) -> bool {
        self.stage.borrow().moving().next().is_some()
    }

    /// Lo que hay en pantalla.
    pub fn shown(&self) -> Shown {
        let hash = |write: &dyn Fn(&mut DefaultHasher)| {
            let mut hasher = DefaultHasher::new();
            write(&mut hasher);
            hasher.finish()
        };
        let view = self.view();
        let (query, tab) = match &view.content {
            Content::Search { query, tab, .. } => (&**query, *tab),
            _ => ("", 0),
        };
        Shown {
            view: hash(&|h| (self.views.len(), self.title(), query).hash(h)),
            tab,
            loading: self.is_empty() && view.list().is_some_and(|l| matches!(l.load, Load::Loading(_))),
            dialog: hash(&|h| {
                self.dialog.as_ref().map(std::mem::discriminant).hash(h);
                match &self.dialog {
                    Some(Dialog::Look { look, .. }) => look.place().0.hash(h),
                    Some(Dialog::Section { what, .. }) => what.key().hash(h),
                    Some(Dialog::Keys(keyboard)) => keyboard.group.hash(h),
                    Some(Dialog::Studio(studio)) => studio.kind.folder().hash(h),
                    _ => {}
                }
            }),
            song: hash(&|h| self.player.track().map(|track| &track.id).hash(h)),
            theme: hash(&|h| self.config.theme.name.hash(h)),
        }
    }

    /// Si hay que oír la música: las barras se mueven mientras suena algo y, después, hasta que han bajado.
    fn hears(&self) -> bool {
        let spectrum = self.spectrum.as_ref().filter(|_| self.room.get() > 0);
        spectrum.is_some_and(|spectrum| self.player.is_playing() || !spectrum.is_flat())
    }

    /// Calcula el fotograma siguiente, si ya toca. `listen` da el sonido y sus muestras por segundo, para
    /// el visualizador. Devuelve si hay algo que volver a dibujar.
    pub fn animate(&mut self, now: Instant, listen: impl FnOnce(&mut [f32]) -> u32) -> bool {
        self.ask_words(now);
        // Todos, aunque ya se sepa que hay que dibujar.
        self.beat(now, listen) | self.move_background(now) | self.watch_studio(now)
    }

    /// Atiende un aviso del motor de audio. Devuelve si hay algo que volver a dibujar.
    pub fn hear(&mut self, reply: audio::Reply, now: Instant) -> bool {
        let changed = self.player.receive(reply, now);
        self.remember();
        changed
    }

    /// Mueve la selección del panel activo con `to(actual, filas por página, total)`.
    fn step(&mut self, to: impl Fn(usize, usize, usize) -> usize) -> bool {
        let page = self.page.get().max(1);
        if self.focus == Focus::Sidebar {
            let sides = self.sides();
            let Some(last) = sides.len().checked_sub(1) else { return false };
            // La que se está viendo puede no tener sitio en el menú.
            let at = sides.iter().position(|side| *side == self.side);
            let new = sides[at.map_or(0, |at| to(at, page, sides.len()).min(last))];
            return std::mem::replace(&mut self.side, new) != new;
        }
        let len = self.len();
        let view = self.view_mut();
        let old = view.selected;
        view.selected = to(old, page, len).min(len.saturating_sub(1));
        view.skip_headings(view.selected >= old);
        let moved = view.selected != old;
        self.load_more() || moved
    }

    /// Pide lo que falta por cargar de la lista que se está viendo.
    fn load(&mut self) {
        let view = self.views.last_mut().expect("siempre hay una vista");
        if let Some(job) = view.list_mut().and_then(|l| l.next(&mut self.last_id)) {
            self.send(job);
        }
    }

    /// Manda una petición a quien la atiende.
    fn send(&mut self, job: Job) {
        if matches!(job.request, Request::Mine { .. }) {
            self.accounts.push(AccountJob::Page(job));
        } else {
            self.outbox.push(job);
        }
    }

    fn load_more(&mut self) -> bool {
        let view = self.view();
        let near_end = view.selected + LOAD_AHEAD.max(self.page.get()) >= self.len();
        let ready = view.list().is_some_and(|l| matches!(l.load, Load::Ready) && l.more.is_some());
        if near_end && ready {
            self.load();
        }
        near_end && ready
    }

    /// Entrega una respuesta a la lista que la pidió, si sigue abierta. Devuelve si se ve.
    pub fn receive(&mut self, mut reply: Reply) -> bool {
        if self.answered(&mut reply) || self.links_arrived(&mut reply) {
            return true;
        }
        let wanted = |l: &&mut List| matches!(l.load, Load::Loading(id) if id == reply.id);
        if let Some(at) = self.asked.iter_mut().position(|asked| wanted(&&mut asked.list)) {
            let asked = self.asked.remove(at);
            self.arrived(asked, reply.result);
            return true;
        }
        if let Some(list) = self.mine.as_mut().filter(wanted) {
            list.receive(reply.result);
            if let Load::Failed(e) = &list.load {
                self.notice = Some(e.to_string());
                self.mine = None;
            } else if list.more.is_some() {
                self.load_choices();
            }
            return true;
        }
        for (depth, view) in self.views.iter_mut().rev().enumerate() {
            let list = match &mut view.content {
                Content::List(list) => Some(list).filter(wanted),
                Content::Search { lists, .. } => lists.iter_mut().find(wanted),
                _ => None,
            };
            if let Some(list) = list {
                let for_you = matches!(list.request, Request::ForYou { .. });
                if let Ok(page) = &mut reply.result
                    && for_you
                {
                    only_new(page, &list.items, &self.library.history());
                }
                list.receive(reply.result);
                view.skip_headings(true);
                if for_you && depth == 0 {
                    // Un grupo puede no llenar la pantalla, o haberse quedado sin nada.
                    self.load_more();
                }
                return depth == 0;
            }
        }
        false
    }

    fn select(&mut self, now: Instant) {
        if self.focus == Focus::Sidebar {
            match self.side_playlist() {
                Some(id) => {
                    self.views.clear();
                    self.open_own(id);
                }
                None => self.open_section(Section::ALL[self.side.min(sections::OWN - 1)], now),
            }
            return;
        }
        let view = self.view();
        let at = view.selected;
        if let Some(Load::Failed(_)) = view.list().map(|l| &l.load) {
            // Reintenta, salvo que haya una fila seleccionada que abrir.
            if view.items().is_some_and(|i| at + 1 >= i.len()) {
                self.load();
                return;
            }
        }
        let Some(items) = view.items() else {
            self.player.jump(at);
            return;
        };
        match items.get(at) {
            Some(Item::Track(_)) => {
                // Suenan las canciones del mismo grupo, no las de toda la página.
                let is_track = |i: &&Item| matches!(i, Item::Track(_));
                let start = at - items[..at].iter().rev().take_while(is_track).count();
                let tracks = items[start..].iter().map_while(|i| match i {
                    Item::Track(t) => Some(t.clone()),
                    _ => None,
                });
                let tracks = tracks.collect();
                self.player.play(tracks, at - start);
            }
            Some(Item::Collection(c)) => {
                let c = c.clone();
                self.open(&c);
            }
            Some(Item::Menu(menu)) => {
                let menu = *menu;
                self.menu(menu);
            }
            Some(Item::Heading(_)) | None => {}
        }
    }

    fn open(&mut self, c: &Collection) {
        if let Some(id) = own_id(c) {
            self.open_own(id);
            return;
        }
        if c.kind == CollectionKind::Mine {
            let title = if &*c.id == LIKES { c.title.clone() } else { own_title(&c.title) };
            self.open_mine(&title, Mine::Songs(c.id.clone()));
            return;
        }
        let title = format!("{}: {}", c.kind.label(), c.title);
        self.push(View::new(&title, Content::List(List::new(Request::Browse(c.id.clone())))));
        self.load();
    }

    fn push(&mut self, view: View) {
        if self.views.len() == MAX_DEPTH {
            self.views.remove(1);
        }
        self.views.push(view);
        self.focus = Focus::Content;
    }

    fn open_section(&mut self, section: Section, now: Instant) {
        let content = match section {
            Section::Home => Content::List(List::new(self.home())),
            Section::Explore => Content::List(List::new(Request::explore())),
            Section::Liked => {
                let songs = self.library.liked();
                Content::Local(self.song_rows(songs))
            }
            Section::Recent => Content::Local(self.library.history().into_iter().map(Item::Track).collect()),
            Section::Library | Section::Playlists | Section::Albums | Section::Artists => {
                Content::Library(section, self.library_rows(section))
            }
            Section::Search => {
                // La búsqueda anterior sigue ahí al volver a ella.
                if !matches!(self.views.first(), Some(View { content: Content::Search { .. }, .. })) {
                    self.show_search("", 0);
                }
                self.views.truncate(1);
                self.side = Section::Search as usize;
                self.focus = Focus::Content;
                self.open_palette("", now);
                return;
            }
        };
        // La primera vez, al arrancar, el foco se queda en la barra lateral.
        let focus = if self.views.is_empty() { Focus::Sidebar } else { Focus::Content };
        self.views.clear();
        self.views.push(View::of(section, content));
        self.view_mut().skip_headings(true);
        self.side = section as usize;
        self.focus = focus;
        self.load();
    }

    /// El inicio: primero, canciones parecidas a las que se escuchan.
    fn home(&self) -> Request {
        let seeds = if self.config.ui.for_you { self.library.favorites(SEEDS) } else { Vec::new() };
        if seeds.is_empty() { Request::home() } else { Request::ForYou { seeds: seeds.into(), at: 0 } }
    }

    /// Lo que hay en una sección de la biblioteca de este PC.
    fn library_rows(&self, section: Section) -> Vec<Item> {
        let saved = |kind| self.library.saved_of(kind).into_iter().map(Item::Collection);
        let playlists = || {
            let own = self.own_playlists().into_iter().map(Item::Collection);
            [Menu::NewPlaylist, Menu::Links]
                .map(Item::Menu)
                .into_iter()
                .chain(own)
                .chain(saved(CollectionKind::Playlist))
        };
        let group = |title: &str, rows: Vec<Item>| {
            let title = (!rows.is_empty()).then(|| Item::Heading(title.into()));
            title.into_iter().chain(rows)
        };
        match section {
            Section::Playlists => playlists().chain(self.account.then_some(Item::Menu(Menu::MyPlaylists))).collect(),
            Section::Albums => saved(CollectionKind::Album).collect(),
            Section::Artists => saved(CollectionKind::Artist).collect(),
            _ => group("Tu cuenta de YouTube", self.account_rows())
                .chain(group("Playlists", playlists().collect()))
                .chain(group("Álbumes", saved(CollectionKind::Album).collect()))
                .chain(group("Artistas", saved(CollectionKind::Artist).collect()))
                .collect(),
        }
    }

    fn own_playlists(&self) -> Vec<Arc<Collection>> {
        let own = self.library.playlists().iter().map(|p| {
            let (id, title) = (p.id.to_string().into(), p.name.clone());
            Arc::new(Collection { kind: CollectionKind::Own, id, title, detail: "En este PC".into() })
        });
        own.collect()
    }

    /// Pone al día las vistas abiertas de la biblioteca cuando cambia lo que muestran.
    fn refresh(&mut self) {
        let mut views = std::mem::take(&mut self.views);
        views.retain(|v| match v.content {
            Content::Own(id, _) => self.library.playlist(id).is_some(),
            _ => self.account || v.mine().is_none(),
        });
        for view in &mut views {
            match &mut view.content {
                Content::Library(section, items) => *items = self.library_rows(*section),
                Content::Own(id, items) => {
                    if let Some(playlist) = self.library.playlist(*id) {
                        view.title = own_title(&playlist.name);
                    }
                    *items = self.own_rows(*id);
                }
                _ => continue,
            }
            view.clamp();
        }
        self.views = views;
        self.side = self.side.min(sections::OWN + self.library.playlists().len() - 1);
        if self.views.is_empty() {
            self.open_section(Section::Playlists, Instant::now());
        }
    }

    fn own_rows(&mut self, id: u32) -> Vec<Item> {
        let songs = self.library.songs(id);
        self.song_rows(songs)
    }

    fn song_rows(&mut self, songs: io::Result<Vec<Arc<Track>>>) -> Vec<Item> {
        let songs = songs.unwrap_or_else(|e| {
            self.notice = Some(format!("No se han podido leer las canciones: {e}"));
            Vec::new()
        });
        songs.into_iter().map(Item::Track).collect()
    }

    fn open_own(&mut self, id: u32) {
        let Some(playlist) = self.library.playlist(id) else { return };
        let title = own_title(&playlist.name);
        let items = self.own_rows(id);
        self.push(View::new(&title, Content::Own(id, items)));
    }

    fn show_search(&mut self, query: &str, tab: usize) {
        let lists = Filter::ALL.map(|filter| List::new(Request::Search { query: query.into(), filter }));
        self.views.clear();
        self.views
            .push(View::of(Section::Search, Content::Search { query: query.into(), tab, lists: Box::new(lists) }));
    }

    fn search(&mut self, query: &str, tab: usize) {
        self.show_search(query, tab);
        self.side = Section::Search as usize;
        self.focus = Focus::Content;
        // Cada categoría es una petición: las demás se piden al abrir su pestaña.
        self.load();
    }

    /// En los resultados recorre las categorías y, tras la última, va a la barra lateral.
    fn switch_panel(&mut self) {
        if self.focus == Focus::Sidebar {
            self.focus = Focus::Content;
            return;
        }
        let view = self.view_mut();
        if let Content::Search { tab, query, .. } = &mut view.content
            && !query.is_empty()
        {
            let next = (*tab + 1) % TABS.len();
            self.open_tab(next);
            if next != 0 {
                return;
            }
        }
        self.focus = Focus::Sidebar;
    }

    /// Enseña una categoría de los resultados, y la pide si todavía no se había visto.
    fn open_tab(&mut self, to: usize) {
        let view = self.view_mut();
        let Content::Search { tab, .. } = &mut view.content else { return };
        *tab = to;
        view.selected = 0;
        view.offset.set(0);
        if matches!(self.view().list(), Some(List { load: Load::Waiting, .. })) {
            self.load();
        }
    }

    fn back(&mut self) {
        if self.focus == Focus::Content && self.views.len() > 1 {
            self.views.pop();
        } else {
            self.focus = Focus::Sidebar;
        }
    }

    /// La canción seleccionada en el panel central, si lo seleccionado es una canción.
    fn selected_track(&self) -> Option<&Arc<Track>> {
        if self.focus != Focus::Content {
            return None;
        }
        let view = self.view();
        match view.items() {
            None => self.player.queue.get(view.selected),
            Some(items) => match items.get(view.selected) {
                Some(Item::Track(track)) => Some(track),
                _ => None,
            },
        }
    }

    /// Marca la canción seleccionada o, si no hay ninguna, la que suena.
    fn like(&mut self) {
        let Some(track) = self.selected_track().or(self.player.track()).cloned() else {
            self.notice = Some("Elige una canción en el panel central para marcarla".into());
            return;
        };
        // Las de la cuenta pueden no estar marcadas en este PC.
        let liked = self.library.is_liked(&track.id) || self.in_likes();
        self.set_like(&track, !liked);
    }

    /// Si se está viendo la lista de me gusta de la cuenta.
    fn in_likes(&self) -> bool {
        matches!(self.view().mine(), Some(Mine::Songs(id)) if &**id == LIKES)
    }

    /// Marca una canción, o le quita la marca, en este PC y en la cuenta.
    fn set_like(&mut self, track: &Arc<Track>, on: bool) {
        let done = if self.library.is_liked(&track.id) == on { Ok(()) } else { self.library.like(track, on) };
        let text = if on { "♥" } else { "Ya no te gusta:" };
        self.report(done, format!("{text} {}", track.title));
        if self.account {
            self.accounts.push(AccountJob::Change(Change::Like { track: track.clone(), on }));
        }
    }

    /// Muestra `text` o, si no se ha podido guardar, por qué.
    fn report(&mut self, done: io::Result<()>, text: String) {
        self.notice = Some(match done {
            Ok(()) => text,
            Err(e) => format!("No se ha podido guardar: {e}"),
        });
    }

    fn queue_add(&mut self) {
        let Some(track) = self.selected_track().cloned() else {
            self.notice = Some("Elige una canción en el panel central para añadirla a la cola".into());
            return;
        };
        self.notice = Some(format!("Añadida a la cola: {}", track.title));
        self.player.queue.push(track);
    }

    /// La playlist propia seleccionada en la barra lateral.
    pub fn side_playlist(&self) -> Option<u32> {
        let at = self.side.checked_sub(sections::OWN)?;
        self.library.playlists().get(at).map(|p| p.id)
    }

    /// El álbum, artista o playlist seleccionado en el panel central.
    fn selected_collection(&self) -> Option<&Arc<Collection>> {
        let view = self.view();
        match view.items()?.get(view.selected) {
            Some(Item::Collection(c)) if self.focus == Focus::Content => Some(c),
            _ => None,
        }
    }

    /// La playlist que se puede cambiar a la que se refiere un atajo: la seleccionada o la que
    /// está abierta.
    fn playlist(&self) -> Option<Playlist> {
        if self.focus == Focus::Sidebar {
            return self.side_playlist().map(Playlist::Pc);
        }
        if let Content::Own(id, _) = self.view().content {
            return Some(Playlist::Pc(id));
        }
        let collection = self.selected_collection().or(self.open_playlist())?;
        match collection.kind {
            CollectionKind::Own => own_id(collection).map(Playlist::Pc),
            CollectionKind::Mine if &*collection.id != LIKES => Some(Playlist::Account(collection.clone())),
            _ => None,
        }
    }

    fn playlist_name(&self, playlist: &Playlist) -> Box<str> {
        match playlist {
            Playlist::Pc(id) => self.library.playlist(*id).map(|p| p.name.clone()).unwrap_or_default(),
            Playlist::Account(c) => c.title.clone(),
        }
    }

    /// Quita lo seleccionado de donde está: la cola, una playlist propia o lo guardado.
    fn remove(&mut self) {
        let at = self.view().selected;
        match self.view().content {
            Content::Queue if self.focus == Focus::Content => {
                self.player.remove(at);
                let last = self.player.queue.len().saturating_sub(1);
                self.view_mut().selected = at.min(last);
            }
            // Si ya no quedan canciones, lo que se quita es la playlist.
            Content::Own(id, _) if self.selected_track().is_some() => {
                let Some(track) = self.selected_track().cloned() else { return };
                let done = self.library.remove(id, &track);
                self.report(done, format!("Quitada de la playlist: {}", track.title));
                self.refresh();
            }
            Content::List(_) if self.view().mine().is_some() && self.selected_track().is_some() => {
                let Some(track) = self.selected_track().cloned() else { return };
                if self.in_likes() {
                    self.set_like(&track, false);
                } else if let Some(playlist) = self.open_playlist().map(|c| c.id.clone()) {
                    self.ask(Change::Remove { playlist, track });
                }
            }
            _ if self.playlist().is_some() => {
                let Some(playlist) = self.playlist() else { return };
                self.ask_delete(playlist);
            }
            // Los me gusta de la cuenta no se pueden quitar enteros.
            Content::Library(..) if self.selected_collection().is_some_and(|c| c.kind != CollectionKind::Mine) => {
                self.save();
            }
            _ => {
                self.notice =
                    Some("Aquí no hay nada que quitar: abre la cola, una playlist tuya o la biblioteca".into())
            }
        }
    }

    fn ask_delete(&mut self, playlist: Playlist) {
        let name = self.playlist_name(&playlist);
        let has = match &playlist {
            Playlist::Account(c) => format!("Está en tu cuenta y tiene {}.", c.detail),
            Playlist::Pc(id) => match self.library.songs(*id).map_or(0, |s| s.len()) {
                0 => "Está vacía.".into(),
                1 => "Tiene 1 canción.".into(),
                n => format!("Tiene {n} canciones."),
            },
        };
        self.dialog = Some(Dialog::Confirm {
            title: "Borrar playlist",
            question: format!("¿Borrar «{name}»? {has} No se puede deshacer."),
            accept: "borrar",
            what: Confirmed::Delete(playlist),
        });
    }

    fn delete(&mut self, playlist: &Playlist) {
        let id = match playlist {
            Playlist::Pc(id) => *id,
            Playlist::Account(c) => return self.ask(Change::Delete(c.clone())),
        };
        let name = self.playlist_name(playlist);
        let done = self.library.delete(id);
        self.report(done, format!("Playlist borrada: {name}"));
        self.refresh();
    }

    /// Guarda la canción seleccionada, o la que suena, en una playlist; un álbum, artista o
    /// playlist, en la biblioteca.
    fn save(&mut self) {
        if let Some(collection) = self.selected_collection().cloned() {
            if matches!(collection.kind, CollectionKind::Own | CollectionKind::Mine) {
                self.notice = Some("Esta playlist ya es tuya".into());
                return;
            }
            let done = self.library.toggle_saved(&collection);
            let text =
                if matches!(done, Ok(true)) { "Guardado en tu biblioteca:" } else { "Quitado de tu biblioteca:" };
            self.report(done.map(|_| ()), format!("{text} {}", collection.title));
            self.refresh();
            return;
        }
        let Some(track) = self.selected_track().or(self.player.track()).cloned() else {
            self.notice = Some("Elige una canción, un álbum, un artista o una playlist para guardarlo".into());
            return;
        };
        self.dialog = Some(Dialog::Pick { track, selected: 0, offset: Cell::new(0) });
        self.load_choices();
    }

    fn add_to(&mut self, playlist: &Playlist, track: &Arc<Track>) {
        let id = match playlist {
            Playlist::Pc(id) => *id,
            Playlist::Account(c) => return self.ask(Change::Add { playlist: c.clone(), track: track.clone() }),
        };
        let name = self.playlist_name(playlist);
        let done = self.library.add(id, track);
        let text = if matches!(done, Ok(false)) { "Ya estaba en" } else { "Añadida a" };
        self.report(done.map(|_| ()), format!("{text} {name}: {}", track.title));
        self.refresh();
    }

    fn rename(&mut self) {
        match self.playlist() {
            Some(playlist) => self.ask_name(Naming::Rename(playlist), None),
            None => self.notice = Some("Elige una de tus playlists para cambiarle el nombre".into()),
        }
    }

    fn ask_name(&mut self, what: Naming, track: Option<Arc<Track>>) {
        let input = match &what {
            Naming::Rename(playlist) => Input::new(&self.playlist_name(playlist)),
            Naming::Color(part) => Input::new(&self.config.theme.values[*part]),
            Naming::Value(look) => Input::new(&self.written(*look)),
            Naming::Trait(what, part) => Input::new(&self.written_trait(*what, *part)),
            Naming::Entry(entry) => Input::new(self.config.sections.name(*entry)),
            Naming::Icon(entry) => Input::new(self.config.sections.own_icon(*entry)),
            Naming::Shortcut(key) => {
                let own = self.config.keys.orders().iter().find(|(own, _)| own == key);
                Input::new(own.map_or("/", |(_, order)| order))
            }
            _ => Input::default(),
        };
        self.dialog = Some(Dialog::Name { input, what, track });
    }

    /// Hace lo que necesitaba el texto: crear una playlist, con una canción si se da, cambiar el
    /// nombre de otra, crear un tema o cambiar un color.
    fn name(&mut self, name: &str, what: &Naming, track: Option<&Arc<Track>>) -> Result<(), String> {
        match what {
            Naming::Theme => return self.create_theme(name),
            Naming::Art(kind, moment) => return self.create_art(name, *kind, *moment),
            Naming::Color(part) => {
                self.paint(*part, name)?;
                self.open_colors(*part);
                return Ok(());
            }
            Naming::Trait(what, part) => {
                self.write_trait(*what, *part, name)?;
                self.open_section_look(*what, *part);
                return Ok(());
            }
            Naming::Entry(entry) | Naming::Icon(entry) => {
                self.write_entry(*entry, matches!(what, Naming::Icon(_)), name)?;
                self.open_entries(*entry);
                return Ok(());
            }
            Naming::Shortcut(key) => return self.write_shortcut(*key, name),
            Naming::Value(look) => {
                self.write(*look, name)?;
                if *look == Look::Background {
                    self.open_gallery()
                } else {
                    self.open_look(*look)
                }
                return Ok(());
            }
            _ => {}
        }
        if name.is_empty() {
            return Err("Escribe un nombre para la playlist".into());
        }
        let rename = match what {
            Naming::Rename(Playlist::Pc(id)) => Some(*id),
            Naming::NewInAccount => {
                self.ask(Change::Create { name: name.into(), track: track.cloned() });
                return Ok(());
            }
            Naming::Rename(Playlist::Account(c)) => {
                self.ask(Change::Rename { playlist: c.clone(), name: name.into() });
                return Ok(());
            }
            _ => None,
        };
        if self.library.playlists().iter().any(|p| &*p.name == name && Some(p.id) != rename) {
            return Err(format!("Ya tienes una playlist que se llama {name}"));
        }
        let fail = |e: io::Error| format!("No se ha podido guardar: {e}");
        let Some(id) = rename else {
            let id = self.library.create(name).map_err(fail)?;
            if let Some(links) = self.linked.take_if(|_| matches!(what, Naming::Links)) {
                self.fill(id, &links, true);
                return Ok(());
            }
            match track {
                Some(track) => self.add_to(&Playlist::Pc(id), track),
                None => {
                    self.notice = Some(format!("Playlist creada: {name}"));
                    self.refresh();
                }
            }
            return Ok(());
        };
        self.library.rename(id, name).map_err(fail)?;
        self.notice = Some(format!("La playlist se llama ahora {name}"));
        self.refresh();
        Ok(())
    }

    fn show_queue(&mut self) {
        if matches!(self.view().content, Content::Queue) {
            self.focus = Focus::Content;
            return;
        }
        let mut view = View::new("Cola", Content::Queue);
        view.selected = self.player.queue.position();
        self.push(view);
    }

    /// Guarda por dónde se va y apunta en el historial la canción que acaba de empezar.
    fn remember(&mut self) {
        self.keep();
        let Some(track) = self.player.track().cloned() else { return };
        if let Err(e) = self.library.played(&track) {
            self.notice = Some(format!("No se ha podido guardar el historial: {e}"));
        }
    }
}

/// Deja en un grupo de recomendaciones las primeras que no se han escuchado ni están ya en la lista.
/// Lo que no son recomendaciones, el inicio de YouTube Music, se queda como está.
fn only_new(page: &mut Page, shown: &[Item], heard: &[Arc<Track>]) {
    if !page.more.as_deref().is_some_and(is_group) {
        return;
    }
    let mut seen: HashSet<&str> = heard.iter().map(|t| &*t.id).collect();
    seen.extend(shown.iter().filter_map(|item| if let Item::Track(t) = item { Some(&*t.id) } else { None }));
    let mut left = PER_SEED;
    page.items.retain(|item| match item {
        Item::Track(t) if left > 0 && !seen.contains(&*t.id) => {
            left -= 1;
            true
        }
        Item::Track(_) => false,
        _ => true,
    });
    if left == PER_SEED {
        page.items.clear();
    }
}

/// Mueve la selección de un cuadro con `len` filas.
fn move_in(selected: &mut usize, len: usize, action: Option<Action>) {
    match action {
        Some(Action::Up) => *selected = selected.saturating_sub(1),
        Some(Action::Down) => *selected = (*selected + 1).min(len - 1),
        Some(Action::First | Action::PageUp) => *selected = 0,
        Some(Action::Last | Action::PageDown) => *selected = len - 1,
        _ => {}
    }
}

fn own_title(name: &str) -> Box<str> {
    format!("Tu playlist: {name}").into()
}

/// El número de una playlist propia, si lo es.
fn own_id(c: &Collection) -> Option<u32> {
    (c.kind == CollectionKind::Own).then(|| c.id.parse().ok())?
}
