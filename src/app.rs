//! Estado de la aplicación y cómo lo cambia cada acción.

use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::config::Config;
use crate::demo::{Catalog, Found};
use crate::keys::{Action, typed};
use crate::model::{Collection, Rows, Track};
use crate::player::Player;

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

/// Categorías de resultados, en el orden de sus pestañas.
pub const TABS: [&str; 4] = ["Canciones", "Artistas", "Álbumes", "Playlists"];

#[derive(Debug)]
pub enum Content {
    List(Rows),
    Search {
        query: String,
        tab: usize,
        results: [Rows; 4],
    },
    /// Se lee de la cola al dibujar, sin copiarla.
    Queue,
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

    fn list(title: &str, rows: Rows) -> Self {
        Self::new(title, Content::List(rows))
    }

    /// Las filas de la vista; `None` en la cola.
    pub fn rows(&self) -> Option<&Rows> {
        match &self.content {
            Content::List(rows) => Some(rows),
            Content::Search { tab, results, .. } => Some(&results[*tab]),
            Content::Queue => None,
        }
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
    /// Fila de la barra lateral: primero las secciones y después las playlists.
    pub side: usize,
    pub side_offset: Cell<usize>,
    pub input: Input,
    /// Nunca está vacía: la primera es la sección abierta.
    views: Vec<View>,
    pub liked: HashSet<Box<str>>,
    history: VecDeque<Arc<Track>>,
    /// Primera línea visible de la ayuda, si está abierta.
    pub help: Option<Cell<usize>>,
    /// Aviso que se borra con la siguiente tecla.
    pub notice: Option<String>,
    /// Filas que caben en la lista; la fija el dibujo y la usa el avance por páginas.
    pub page: Cell<usize>,
    pub quit: bool,
    catalog: Catalog,
}

impl App {
    pub fn new(config: Config) -> Self {
        let catalog = Catalog::default();
        let mut app = Self {
            player: Player::new(&config.player),
            config,
            focus: Focus::Sidebar,
            side: 0,
            side_offset: Cell::new(0),
            input: Input::default(),
            views: Vec::new(),
            liked: [0, 5, 11, 19].iter().map(|&i: &usize| catalog.tracks[i].id.clone()).collect(),
            history: VecDeque::new(),
            help: None,
            notice: None,
            page: Cell::new(1),
            quit: false,
            catalog,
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

    pub fn playlists(&self) -> &[Arc<Collection>] {
        &self.catalog.playlists
    }

    pub fn is_liked(&self, track: &Track) -> bool {
        self.liked.contains(&track.id)
    }

    pub fn len(&self) -> usize {
        self.view().rows().map_or(self.player.queue.len(), Rows::len)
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
            self.help_key(action)
        } else {
            action.is_some_and(|a| self.act(a, now))
        };
        changed || had_notice
    }

    /// Al escribir, las letras son texto; solo mandan las teclas que no escriben nada.
    fn input_key(&mut self, ev: &KeyEvent, action: Option<Action>) -> bool {
        match (ev.code, action) {
            (KeyCode::Esc, _) => self.focus = Focus::Content,
            (KeyCode::Enter, _) => self.search(),
            (_, Some(Action::Quit)) if typed(ev).is_none() => self.quit = true,
            _ => return self.input.key(ev),
        }
        true
    }

    fn help_key(&mut self, action: Option<Action>) -> bool {
        let Some(offset) = &self.help else { return false };
        match action {
            // El dibujo recorta el límite inferior.
            Some(Action::Down) => offset.set(offset.get() + 1),
            Some(Action::Up) => offset.set(offset.get().saturating_sub(1)),
            Some(Action::Quit) => self.quit = true,
            Some(Action::Help | Action::Back | Action::Select) => self.help = None,
            _ => return false,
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
            Action::Select => self.select(now),
            Action::Back => self.back(),
            Action::SwitchPanel => self.switch_panel(),
            Action::Search => self.open_section(Section::Search),
            Action::PlayPause => self.player.toggle(now),
            Action::Next => self.player.next(now),
            Action::Previous => self.player.previous(now),
            Action::SeekBack => self.player.seek(false, now),
            Action::SeekForward => self.player.seek(true, now),
            Action::VolumeUp => self.player.change_volume(true),
            Action::VolumeDown => self.player.change_volume(false),
            Action::Shuffle => {
                let on = !self.player.queue.is_shuffled();
                self.player.queue.set_shuffled(on);
            }
            Action::Repeat => self.player.cycle_repeat(),
            Action::Like => self.like(),
            Action::QueueAdd => self.queue_add(),
            Action::QueueRemove => self.queue_remove(now),
            Action::QueueShow => self.show_queue(),
            Action::Help => self.help = Some(Cell::new(0)),
            Action::Quit => self.quit = true,
        }
        self.remember();
        true
    }

    /// Avanza el tiempo: pasa de canción si la actual ha terminado.
    pub fn tick(&mut self, now: Instant) {
        self.player.tick(now);
        self.remember();
    }

    /// Mueve la selección del panel activo con `to(actual, filas por página, total)`.
    fn step(&mut self, to: impl Fn(usize, usize, usize) -> usize) -> bool {
        let page = self.page.get().max(1);
        if self.focus == Focus::Sidebar {
            let len = Section::ALL.len() + self.playlists().len();
            let new = to(self.side, page, len).min(len - 1);
            return std::mem::replace(&mut self.side, new) != new;
        }
        let len = self.len();
        let view = self.view_mut();
        let new = to(view.selected, page, len).min(len.saturating_sub(1));
        std::mem::replace(&mut view.selected, new) != new
    }

    fn select(&mut self, now: Instant) {
        if self.focus == Focus::Sidebar {
            match Section::ALL.get(self.side) {
                Some((section, _)) => self.open_section(*section),
                None => {
                    let list = self.catalog.playlists[self.side - Section::ALL.len()].clone();
                    self.views.clear();
                    self.open(&list);
                }
            }
            return;
        }
        let view = self.view();
        let at = view.selected;
        match view.rows() {
            None => self.player.jump(at, now),
            Some(Rows::Tracks(tracks)) if at < tracks.len() => {
                let tracks = tracks.clone();
                self.player.play(tracks, at, now);
            }
            Some(Rows::Collections(list)) if at < list.len() => {
                let c = list[at].clone();
                self.open(&c);
            }
            Some(_) => {}
        }
    }

    fn open(&mut self, c: &Collection) {
        let title = format!("{}: {}", c.kind.label(), c.title);
        self.push(View::list(&title, Rows::Tracks(self.catalog.open(c))));
    }

    fn push(&mut self, view: View) {
        if self.views.len() == MAX_DEPTH {
            self.views.remove(1);
        }
        self.views.push(view);
        self.focus = Focus::Content;
    }

    fn open_section(&mut self, section: Section) {
        let c = &self.catalog;
        let some = |range: std::ops::Range<usize>| Rows::Tracks(c.tracks[range].to_vec());
        let rows = match section {
            Section::Home => some(0..c.tracks.len()),
            Section::Explore => some(13..c.tracks.len()),
            Section::Library => {
                Rows::Collections(c.playlists.iter().chain(&c.albums).chain(&c.artists).cloned().collect())
            }
            Section::Liked => Rows::Tracks(c.tracks.iter().filter(|t| self.is_liked(t)).cloned().collect()),
            Section::Recent => Rows::Tracks(self.history.iter().cloned().collect()),
            Section::Playlists => Rows::Collections(c.playlists.clone()),
            Section::Albums => Rows::Collections(c.albums.clone()),
            Section::Artists => Rows::Collections(c.artists.clone()),
            Section::Search => {
                // La búsqueda anterior sigue ahí al volver a ella.
                if !matches!(self.views.first(), Some(View { content: Content::Search { .. }, .. })) {
                    self.show_results(Found::default(), String::new());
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
        self.views.push(View::list(title, rows));
        self.side = index;
        self.focus = focus;
    }

    fn show_results(&mut self, found: Found, query: String) {
        let results = [
            Rows::Tracks(found.tracks),
            Rows::Collections(found.artists),
            Rows::Collections(found.albums),
            Rows::Collections(found.playlists),
        ];
        let tab = results.iter().position(|r| !r.is_empty()).unwrap_or(0);
        self.views.clear();
        self.views.push(View::new("Search", Content::Search { query, tab, results }));
    }

    fn search(&mut self) {
        let query = self.input.text.trim().to_owned();
        if query.is_empty() {
            return;
        }
        self.show_results(self.catalog.search(&query), query);
        self.focus = Focus::Content;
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
        match view.rows() {
            None => self.player.queue.get(view.selected),
            Some(Rows::Tracks(tracks)) => tracks.get(view.selected),
            Some(Rows::Collections(_)) => None,
        }
    }

    /// Marca la canción seleccionada o, si no hay ninguna, la que suena.
    fn like(&mut self) {
        let Some(track) = self.selected_track().or(self.player.track()).cloned() else { return };
        if self.liked.remove(&track.id) {
            self.notice = Some(format!("Ya no te gusta: {}", track.title));
        } else {
            self.liked.insert(track.id.clone());
            self.notice = Some(format!("♥ {}", track.title));
        }
    }

    fn queue_add(&mut self) {
        let Some(track) = self.selected_track().cloned() else { return };
        self.notice = Some(format!("Añadida a la cola: {}", track.title));
        self.player.queue.push(track);
    }

    fn queue_remove(&mut self, now: Instant) {
        if self.focus != Focus::Content || !matches!(self.view().content, Content::Queue) {
            self.notice = Some("Abre la cola para quitar canciones".into());
            return;
        }
        let at = self.view().selected;
        self.player.remove(at, now);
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
        if self.history.front().is_some_and(|t| Arc::ptr_eq(t, track)) {
            return;
        }
        let track = track.clone();
        self.history.retain(|t| t.id != track.id);
        self.history.push_front(track);
        self.history.truncate(MAX_HISTORY);
    }
}
