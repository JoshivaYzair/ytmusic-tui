//! Estado de la aplicación y cómo lo cambia cada acción.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::audio;
use crate::config::{Config, Setting};
use crate::keys::{Action, typed};
use crate::model::{Collection, Item, Track};
use crate::player::Player;
use crate::spectrum::Spectrum;
use crate::youtube::{Error, Filter, Job, Page, Reply, Request};

const MAX_HISTORY: usize = 50;
const MAX_DEPTH: usize = 16;
const MAX_QUERY: usize = 100;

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
    pub const ALL: [(Section, &'static str); 9] = [
        (Section::Home, "Home"),
        (Section::Search, "Search"),
        (Section::Explore, "Explore"),
        (Section::Library, "Your Library"),
        (Section::Liked, "Liked Songs"),
        (Section::Recent, "Recently Played"),
        (Section::Playlists, "Playlists"),
        (Section::Albums, "Albums"),
        (Section::Artists, "Artists"),
    ];
}

/// Categorías de resultados, en el orden de `Filter::ALL`.
pub const TABS: [&str; 4] = ["Canciones", "Artistas", "Álbumes", "Playlists"];

/// Filas que se cargan como mucho en una lista.
const MAX_ROWS: usize = 1000;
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
    /// Se lee de la cola al dibujar, sin copiarla.
    Queue,
    /// Una sección que todavía no puede mostrar nada, y por qué.
    Note(&'static str),
}

/// Lo que muestra el panel central. Abrir algo apila una vista; volver la quita.
#[derive(Debug)]
pub struct View {
    pub title: Box<str>,
    pub content: Content,
    pub selected: usize,
    /// Primera fila visible. La ajusta el dibujo, que es quien sabe cuántas caben.
    pub offset: Cell<usize>,
}

impl View {
    fn new(title: &str, content: Content) -> Self {
        Self { title: title.into(), content, selected: 0, offset: Cell::new(0) }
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
            Content::Local(items) => Some(items),
            Content::Note(_) => Some(&[]),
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Content,
    /// Escribiendo una búsqueda.
    Input,
}

/// Texto de la búsqueda; el cursor cuenta caracteres, no bytes.
#[derive(Debug, Default)]
pub struct Input {
    pub text: String,
    pub cursor: usize,
}

impl Input {
    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |(i, _)| i)
    }

    pub fn before_cursor(&self) -> &str {
        &self.text[..self.byte(self.cursor)]
    }

    fn key(&mut self, ev: &KeyEvent) -> bool {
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
                Some(c) if len < MAX_QUERY => {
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
    /// Sección seleccionada en la barra lateral.
    pub side: usize,
    pub side_offset: Cell<usize>,
    pub input: Input,
    /// Nunca está vacía: la primera es la sección abierta.
    views: Vec<View>,
    /// Solo dura lo que la aplicación: guardarla en la cuenta es de la Fase 4.
    liked: Vec<Arc<Track>>,
    history: VecDeque<Arc<Track>>,
    /// Primera línea visible de la ayuda, si está abierta.
    pub help: Option<Cell<usize>>,
    /// Aviso que se borra con la siguiente tecla.
    pub notice: Option<String>,
    /// Filas que caben en la lista; la fija el dibujo y la usa el avance por páginas.
    pub page: Cell<usize>,
    pub quit: bool,
    /// Opciones cambiadas con el teclado que el bucle principal guarda en el archivo.
    pub unsaved: Vec<Setting>,
    /// El visualizador. Apagado no existe: ni memoria ni cálculos.
    pub spectrum: Option<Spectrum>,
    /// Barras del visualizador que caben en pantalla; las fija el dibujo.
    pub room: Cell<usize>,
    /// Peticiones que el bucle principal manda al hilo de red.
    pub outbox: Vec<Job>,
    last_id: u32,
}

impl App {
    pub fn new(config: Config) -> Self {
        let mut app = Self {
            player: Player::new(&config.player),
            spectrum: config.visualizer.enabled.then(Spectrum::default),
            config,
            focus: Focus::Sidebar,
            side: 0,
            side_offset: Cell::new(0),
            input: Input::default(),
            views: Vec::new(),
            liked: Vec::new(),
            history: VecDeque::new(),
            help: None,
            notice: None,
            page: Cell::new(1),
            quit: false,
            unsaved: Vec::new(),
            room: Cell::new(0),
            outbox: Vec::new(),
            last_id: 0,
        };
        app.open_section(Section::Home);
        app
    }

    pub fn view(&self) -> &View {
        self.views.last().expect("siempre hay una vista")
    }

    fn view_mut(&mut self) -> &mut View {
        self.views.last_mut().expect("siempre hay una vista")
    }

    pub fn is_liked(&self, track: &Track) -> bool {
        self.liked.iter().any(|t| t.id == track.id)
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
        let changed = if self.focus == Focus::Input {
            self.input_key(ev, action)
        } else if self.help.is_some() {
            action.is_some_and(|a| self.help_key(a, now))
        } else {
            action.is_some_and(|a| self.act(a, now))
        };
        changed || had_notice
    }

    /// Al escribir, las letras son texto; solo mandan las teclas que no escriben nada.
    fn input_key(&mut self, ev: &KeyEvent, action: Option<Action>) -> bool {
        match (ev.code, action) {
            (KeyCode::Esc | KeyCode::Tab | KeyCode::Down, _) => self.focus = Focus::Content,
            (KeyCode::Enter, _) => self.search(),
            (_, Some(Action::Quit)) if typed(ev).is_none() => self.quit = true,
            _ => return self.input.key(ev),
        }
        true
    }

    /// La ayuda se recorre con las flechas; cualquier otro atajo la cierra y hace lo suyo.
    fn help_key(&mut self, action: Action, now: Instant) -> bool {
        let Some(offset) = &self.help else { return false };
        match action {
            // El dibujo recorta el límite inferior.
            Action::Down => offset.set(offset.get() + 1),
            Action::Up => offset.set(offset.get().saturating_sub(1)),
            Action::Help | Action::Back | Action::Select => self.help = None,
            _ => {
                self.help = None;
                self.act(action, now);
            }
        }
        true
    }

    pub fn act(&mut self, action: Action, now: Instant) -> bool {
        match action {
            Action::Up => return self.step(|at, _, _| at.saturating_sub(1)),
            Action::Down => return self.step(|at, _, _| at + 1),
            Action::PageUp => return self.step(|at, page, _| at.saturating_sub(page)),
            Action::PageDown => return self.step(|at, page, _| at + page),
            Action::First => return self.step(|_, _, _| 0),
            Action::Last => return self.step(|_, _, len| len),
            Action::Select => self.select(),
            Action::Back => self.back(),
            Action::SwitchPanel => self.switch_panel(),
            Action::Search => self.open_section(Section::Search),
            // Sin esto, el atajo parecería no funcionar.
            Action::PlayPause | Action::Next | Action::Previous if self.player.queue.is_empty() => self.nothing_plays(),
            Action::SeekBack | Action::SeekForward if self.player.track().is_none() => self.nothing_plays(),
            Action::PlayPause => self.player.toggle(now),
            Action::Next => self.player.next(),
            Action::Previous => self.player.previous(now),
            Action::SeekBack => self.player.seek(false, now),
            Action::SeekForward => self.player.seek(true, now),
            Action::VolumeUp | Action::VolumeDown => {
                self.player.change_volume(action == Action::VolumeUp);
                self.notice = Some(format!("Volumen: {}%", self.player.volume));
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
            Action::QueueRemove => self.queue_remove(),
            Action::QueueShow => self.show_queue(),
            Action::Visualizer => self.toggle_spectrum(),
            Action::Theme => self.next_theme(),
            Action::Help => self.help = Some(Cell::new(0)),
            Action::Quit => self.quit = true,
        }
        self.remember();
        true
    }

    fn nothing_plays(&mut self) {
        let select = self.config.keys.label(Action::Select);
        self.notice = Some(format!("No hay nada que reproducir: elige una canción y pulsa {select}"));
    }

    fn next_theme(&mut self) {
        self.config.next_theme();
        let name = self.config.theme.name;
        let own = if self.config.colors.is_empty() { "" } else { " (con los colores de tu configuración)" };
        self.notice = Some(format!("Tema: {name}{own}"));
        self.unsaved.push(Setting { section: "theme", key: "name", value: format!("\"{name}\"") });
    }

    fn toggle_spectrum(&mut self) {
        let on = self.spectrum.is_none();
        self.spectrum = on.then(Spectrum::default);
        let state = match (on, self.room.get()) {
            (false, _) => "no",
            (true, 0) => "sí, pero hace falta una ventana más alta para verlo",
            (true, _) => "sí",
        };
        self.notice = Some(format!("Visualizador: {state}"));
        self.unsaved.push(Setting { section: "visualizer", key: "enabled", value: on.to_string() });
    }

    /// Cuánto falta para que cambie algo en pantalla sin que nadie pulse nada; `None`, nunca.
    pub fn next_update(&self, now: Instant) -> Option<Duration> {
        [self.player.next_update(now), self.next_frame(now)].into_iter().flatten().min()
    }

    /// Las barras se mueven mientras suena algo y, después, hasta que han bajado.
    fn next_frame(&self, now: Instant) -> Option<Duration> {
        let spectrum = self.spectrum.as_ref().filter(|_| self.room.get() > 0)?;
        let moving = self.player.is_playing() || !spectrum.is_flat();
        moving.then(|| spectrum.next_frame(Duration::from_secs(1) / self.config.visualizer.fps, now))
    }

    /// Calcula el fotograma del visualizador si ya toca. `listen` da el sonido y sus muestras
    /// por segundo. Devuelve si hay algo que volver a dibujar.
    pub fn animate(&mut self, now: Instant, listen: impl FnOnce(&mut [f32]) -> u32) -> bool {
        let due = self.next_frame(now).is_some_and(|wait| wait.is_zero());
        if let Some(spectrum) = self.spectrum.as_mut().filter(|_| due) {
            spectrum.update(self.room.get(), now, listen);
        }
        due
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
            let len = Section::ALL.len();
            let new = to(self.side, page, len).min(len - 1);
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
        let id = self.last_id.wrapping_add(1);
        let Some(list) = self.view_mut().list_mut() else { return };
        if matches!(list.load, Load::Loading(_)) {
            return;
        }
        let request = match &list.more {
            Some(token) => list.request.more(token.clone()),
            None if list.items.is_empty() => list.request.clone(),
            None => return,
        };
        list.load = Load::Loading(id);
        self.last_id = id;
        self.outbox.push(Job { id, request });
    }

    fn load_more(&mut self) -> bool {
        let view = self.view();
        let near_end = view.selected + LOAD_AHEAD >= self.len();
        let ready = view.list().is_some_and(|l| matches!(l.load, Load::Ready) && l.more.is_some());
        if near_end && ready {
            self.load();
        }
        near_end && ready
    }

    /// Entrega una respuesta a la lista que la pidió, si sigue abierta. Devuelve si se ve.
    pub fn receive(&mut self, reply: Reply) -> bool {
        let wanted = |l: &&mut List| matches!(l.load, Load::Loading(id) if id == reply.id);
        for (depth, view) in self.views.iter_mut().rev().enumerate() {
            let list = match &mut view.content {
                Content::List(list) => Some(list).filter(wanted),
                Content::Search { lists, .. } => lists.iter_mut().find(wanted),
                _ => None,
            };
            if let Some(list) = list {
                list.receive(reply.result);
                view.skip_headings(true);
                return depth == 0;
            }
        }
        false
    }

    fn select(&mut self) {
        if self.focus == Focus::Sidebar {
            self.open_section(Section::ALL[self.side].0);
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
            Some(Item::Heading(_)) | None => {}
        }
    }

    fn open(&mut self, c: &Collection) {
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

    fn open_section(&mut self, section: Section) {
        const ACCOUNT: &str = "Tu biblioteca necesita iniciar sesión, que llega en la Fase 4.";
        let tracks = |list: &mut dyn Iterator<Item = &Arc<Track>>| {
            Content::Local(list.map(|t| Item::Track(t.clone())).collect())
        };
        let content = match section {
            Section::Home => Content::List(List::new(Request::home())),
            Section::Explore => Content::List(List::new(Request::explore())),
            Section::Liked => tracks(&mut self.liked.iter().rev()),
            Section::Recent => tracks(&mut self.history.iter()),
            Section::Library | Section::Playlists | Section::Albums | Section::Artists => Content::Note(ACCOUNT),
            Section::Search => {
                // La búsqueda anterior sigue ahí al volver a ella.
                if !matches!(self.views.first(), Some(View { content: Content::Search { .. }, .. })) {
                    self.show_search("");
                }
                self.views.truncate(1);
                self.side = 1;
                self.focus = Focus::Input;
                self.input.cursor = self.input.text.chars().count();
                return;
            }
        };
        let (index, title) = Section::ALL
            .iter()
            .enumerate()
            .find_map(|(i, (s, name))| (*s == section).then_some((i, *name)))
            .expect("todas las secciones están en ALL");
        // La primera vez, al arrancar, el foco se queda en la barra lateral.
        let focus = if self.views.is_empty() { Focus::Sidebar } else { Focus::Content };
        self.views.clear();
        self.views.push(View::new(title, content));
        self.side = index;
        self.focus = focus;
        self.load();
    }

    fn show_search(&mut self, query: &str) {
        let lists = Filter::ALL.map(|filter| List::new(Request::Search { query: query.into(), filter }));
        self.views.clear();
        self.views.push(View::new("Search", Content::Search { query: query.into(), tab: 0, lists: Box::new(lists) }));
    }

    fn search(&mut self) {
        let query = self.input.text.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.show_search(&query);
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
            *tab = (*tab + 1) % TABS.len();
            let more = *tab != 0;
            view.selected = 0;
            view.offset.set(0);
            if more {
                if matches!(self.view().list(), Some(List { load: Load::Waiting, .. })) {
                    self.load();
                }
                return;
            }
        }
        self.focus = Focus::Sidebar;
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
        if self.is_liked(&track) {
            self.liked.retain(|t| t.id != track.id);
            self.notice = Some(format!("Ya no te gusta: {}", track.title));
        } else {
            self.notice = Some(format!("♥ {} (hasta cerrar la aplicación)", track.title));
            self.liked.push(track);
        }
    }

    fn queue_add(&mut self) {
        let Some(track) = self.selected_track().cloned() else {
            self.notice = Some("Elige una canción en el panel central para añadirla a la cola".into());
            return;
        };
        self.notice = Some(format!("Añadida a la cola: {}", track.title));
        self.player.queue.push(track);
    }

    fn queue_remove(&mut self) {
        if self.focus != Focus::Content || !matches!(self.view().content, Content::Queue) {
            self.notice = Some("Abre la cola para quitar canciones".into());
            return;
        }
        let at = self.view().selected;
        self.player.remove(at);
        let last = self.player.queue.len().saturating_sub(1);
        self.view_mut().selected = at.min(last);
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

    /// Apunta en el historial la canción que acaba de empezar.
    fn remember(&mut self) {
        let Some(track) = self.player.track() else { return };
        if self.history.front().is_some_and(|t| t.id == track.id) {
            return;
        }
        let track = track.clone();
        self.history.retain(|t| t.id != track.id);
        self.history.push_front(track);
        self.history.truncate(MAX_HISTORY);
    }
}
