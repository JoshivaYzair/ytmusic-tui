//! Crear una playlist pegando enlaces de YouTube, o añadirlos a una que ya se tiene.
//!
//! La terminal pega como si se escribiera muy deprisa, con un Enter en cada salto de línea: Enter añade lo que
//! hay escrito y, sin nada escrito, sigue.

use super::*;
use crate::command::fold;
use crate::library::MAX_SONGS;
use crate::link::{self, Found, Link};

/// Letras que caben: unos ochenta enlaces en una sola línea.
const MAX_LINKS: usize = 4000;
/// Un Enter tan pegado a lo anterior es una línea en blanco de lo que se está pegando.
const PASTE: Duration = Duration::from_millis(80);

/// Lo que se ha pegado y lo que se sabe de ello.
#[derive(Debug, Default)]
pub struct Links {
    pub input: Input,
    /// La playlist a la que van; ninguna, si es para una nueva.
    pub into: Option<u32>,
    /// Las canciones y, como títulos, lo que no se puede añadir.
    pub rows: Vec<Item>,
    pub selected: usize,
    pub offset: Cell<usize>,
    /// Playlists en las que estaban las canciones pegadas: se pueden añadir enteras.
    pub within: Vec<Link>,
    /// Lo que se está preguntando.
    list: Option<List>,
    /// Lo que falta por preguntar.
    waiting: Vec<Link>,
    name: String,
    /// Ya se ha dicho que son todos.
    done: bool,
    /// La última tecla que escribió algo.
    typed: Option<Instant>,
}

impl Links {
    pub fn songs(&self) -> usize {
        self.tracks().count()
    }

    fn tracks(&self) -> impl Iterator<Item = &Arc<Track>> {
        self.rows.iter().filter_map(|row| if let Item::Track(track) = row { Some(track) } else { None })
    }

    pub fn is_loading(&self) -> bool {
        self.list.is_some() && self.error().is_none()
    }

    pub fn error(&self) -> Option<&Error> {
        match &self.list.as_ref()?.load {
            Load::Failed(e) => Some(e),
            _ => None,
        }
    }

    /// Apunta los enlaces de un texto. Devuelve lo demás que hay escrito, o nada si no hay ninguno.
    fn add(&mut self, text: &str) -> Option<String> {
        let (found, rest) = link::find(text);
        if found.is_empty() {
            return None;
        }
        for Found { link, within } in found {
            self.waiting.push(link);
            self.within.extend(within.filter(|list| !self.within.contains(list)));
        }
        Some(rest)
    }

    /// Lo siguiente que hay que preguntar, si no se está esperando nada.
    fn next(&mut self, last_id: &mut u32) -> Option<Job> {
        if self.list.is_none() && !self.waiting.is_empty() {
            let links = std::mem::take(&mut self.waiting).into();
            self.list = Some(List::new(Request::Links { links, at: 0, token: None }));
        }
        self.list.as_mut()?.next(last_id)
    }

    fn receive(&mut self, result: Result<Page, Error>) {
        let Some(list) = &mut self.list else { return };
        list.receive(result);
        let at_end = self.selected + 1 >= self.rows.len();
        let mut seen: HashSet<Box<str>> = self.rows.iter().filter_map(id).collect();
        for item in std::mem::take(&mut list.items) {
            match &item {
                Item::Collection(from) if self.name.is_empty() => self.name = from.title.to_string(),
                Item::Track(track) if seen.insert(track.id.clone()) => self.rows.push(item),
                Item::Heading(_) => self.rows.push(item),
                _ => {}
            }
        }
        if matches!(list.load, Load::Ready) && list.more.is_none() {
            self.list = None;
        }
        if self.songs() >= MAX_SONGS {
            (self.list, self.waiting) = Default::default();
        }
        if at_end {
            self.selected = self.rows.len().saturating_sub(1);
        }
    }
}

fn id(item: &Item) -> Option<Box<str>> {
    if let Item::Track(track) = item { Some(track.id.clone()) } else { None }
}

impl App {
    /// Pide enlaces para la playlist que está elegida o abierta; si no hay ninguna, para una nueva.
    pub(super) fn add_links(&mut self) {
        match self.playlist() {
            Some(Playlist::Pc(id)) => self.open_links(Links { into: Some(id), ..Links::default() }, ""),
            Some(Playlist::Account(_)) => {
                self.notice = Some("Los enlaces solo se pueden añadir a las playlists de este PC".into());
            }
            None => self.open_links(Links::default(), ""),
        }
    }

    /// Lo mismo con una orden, que puede llevar los enlaces y el nombre de la playlist.
    pub(super) fn links_from(&mut self, text: &str) {
        let (_, name) = link::find(text);
        if name.is_empty() && link::find(text).0.is_empty() {
            return self.add_links();
        }
        let known = self.library.playlists().iter().find(|p| !name.is_empty() && fold(&p.name) == fold(&name));
        let into = known.map(|p| p.id);
        self.open_links(Links { into, name, ..Links::default() }, text);
    }

    /// Abre el cuadro con los enlaces que haya en `text`.
    pub(super) fn open_links(&mut self, mut links: Links, text: &str) {
        links.add(text);
        self.load_links(&mut links);
        self.dialog = Some(Dialog::Links(Box::new(links)));
    }

    fn load_links(&mut self, links: &mut Links) {
        self.outbox.extend(links.next(&mut self.last_id));
    }

    /// Una tecla en el cuadro, que llega cerrado.
    pub(super) fn links_key(&mut self, mut links: Box<Links>, ev: &KeyEvent, now: Instant) {
        let pasting = links.typed.is_some_and(|last| now.saturating_duration_since(last) < PASTE);
        let last = links.rows.len().saturating_sub(1);
        match ev.code {
            KeyCode::Esc => return,
            KeyCode::Enter if !links.input.text.trim().is_empty() => {
                let text = std::mem::take(&mut links.input).text;
                match links.add(&text) {
                    Some(_) => self.load_links(&mut links),
                    None => {
                        self.notice = Some("Eso no es el enlace de una canción, un vídeo o una playlist".into());
                        // Lo escrito no se pierde.
                        links.input = Input::new(&text);
                    }
                }
                links.typed = Some(now);
            }
            KeyCode::Enter if pasting => {}
            KeyCode::Enter if links.error().is_some() => self.load_links(&mut links),
            KeyCode::Enter if links.is_loading() => links.done = true,
            KeyCode::Enter => return self.finish_links(links),
            KeyCode::Tab => {
                links.waiting.append(&mut links.within);
                self.load_links(&mut links);
            }
            KeyCode::Up => links.selected = links.selected.saturating_sub(1),
            KeyCode::Down => links.selected = (links.selected + 1).min(last),
            KeyCode::PageUp => links.selected = links.selected.saturating_sub(self.page.get()),
            KeyCode::PageDown => links.selected = (links.selected + self.page.get()).min(last),
            KeyCode::Delete if links.input.text.is_empty() => {
                if links.selected < links.rows.len() {
                    links.rows.remove(links.selected);
                    links.selected = links.selected.min(links.rows.len().saturating_sub(1));
                }
            }
            _ => {
                links.input.key(ev, MAX_LINKS);
                links.typed = Some(now);
            }
        }
        self.dialog = Some(Dialog::Links(links));
    }

    /// Si la respuesta es la que espera el cuadro, la añade a lo que hay.
    pub(super) fn links_arrived(&mut self, reply: &mut Reply) -> bool {
        let Some(Dialog::Links(links)) = &mut self.dialog else { return false };
        if !matches!(&links.list, Some(List { load: Load::Loading(id), .. }) if *id == reply.id) {
            return false;
        }
        links.receive(std::mem::replace(&mut reply.result, Err(Error::Unexpected)));
        if links.error().is_some() {
            links.done = false;
            return true;
        }
        self.outbox.extend(links.next(&mut self.last_id));
        if links.done && links.list.is_none() && links.input.text.is_empty() {
            links.done = false;
            if let Some(Dialog::Links(links)) = self.dialog.take() {
                self.finish_links(links);
            }
        }
        true
    }

    /// Guarda las canciones o, si son para una playlist nueva, pregunta cómo se llama.
    fn finish_links(&mut self, links: Box<Links>) {
        if links.songs() == 0 {
            let none = links.rows.is_empty();
            let why =
                if none { "Pega primero un enlace de YouTube" } else { "Ninguno de estos enlaces se puede añadir" };
            self.notice = Some(why.into());
            self.dialog = Some(Dialog::Links(links));
            return;
        }
        match links.into {
            Some(id) => self.fill(id, &links, false),
            None => {
                let input = Input::new(&self.free_name(&links.name));
                self.linked = Some(links);
                self.dialog = Some(Dialog::Name { input, what: Naming::Links, track: None });
            }
        }
    }

    /// Un nombre que no tenga ya otra playlist.
    fn free_name(&self, name: &str) -> String {
        let name = if name.is_empty() { "Desde YouTube" } else { name };
        let name: String = name.chars().take(MAX_TEXT - 4).collect();
        let taken = |name: &str| self.library.playlists().iter().any(|p| &*p.name == name);
        let others = (2..).map(|n| format!("{name} {n}"));
        std::iter::once(name.clone()).chain(others).find(|name| !taken(name)).unwrap_or(name)
    }

    /// Vuelve de preguntar el nombre a los enlaces.
    pub(super) fn back_to_links(&mut self) {
        self.dialog = self.linked.take().map(Dialog::Links);
    }

    /// Mete las canciones en una playlist y la abre.
    pub(super) fn fill(&mut self, id: u32, links: &Links, new: bool) {
        let tracks: Vec<Arc<Track>> = links.tracks().cloned().collect();
        let name = self.playlist_name(&Playlist::Pc(id));
        let done = self.library.add_all(id, &tracks);
        let count = |n: usize| if n == 1 { "1 canción".into() } else { format!("{n} canciones") };
        let text = match done.as_ref().map_or(0, |added| *added) {
            added if new => format!("Playlist creada: {name}, con {}", count(added)),
            0 => format!("Ya estaban todas en {name}"),
            added => {
                let left = match tracks.len() - added {
                    0 => "",
                    _ if self.library.songs(id).is_ok_and(|songs| songs.len() >= MAX_SONGS) => "; no caben más",
                    _ => "; las demás ya estaban",
                };
                format!("Añadidas a {name}: {}{left}", count(added))
            }
        };
        self.report(done.map(drop), text);
        self.refresh();
        if !matches!(self.view().content, Content::Own(open, _) if open == id) {
            self.open_own(id);
        }
        self.focus = Focus::Content;
    }
}
