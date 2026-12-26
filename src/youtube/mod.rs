//! Acceso a YouTube Music.
//!
//! Usa la API interna de music.youtube.com, que no es oficial ni está documentada: puede
//! cambiar sin aviso. Sin iniciar sesión, solo lectura.

mod client;
mod parse;
mod playlist;
mod stream;

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crate::link::Link;
use crate::model::{Item, Track};
pub use client::Client;
pub(crate) use client::{agent, error};
pub use playlist::Parts;
pub use stream::Stream;

/// Lo que se busca, en el orden de las pestañas de resultados.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    Songs,
    Artists,
    Albums,
    Playlists,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::Songs, Filter::Artists, Filter::Albums, Filter::Playlists];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Search {
        query: Box<str>,
        filter: Filter,
    },
    Browse(Box<str>),
    /// Un grupo de canciones parecidas a cada una de `seeds`, desde la posición `at`, y al final el
    /// inicio de YouTube Music.
    ForYou {
        seeds: Arc<[Arc<Track>]>,
        at: usize,
    },
    /// Lo que se podría estar buscando con lo que se lleva escrito: primero frases, como títulos, y
    /// después canciones, artistas y álbumes.
    Suggest(Box<str>),
    /// Las canciones de unos enlaces, desde la posición `at`. Las de cada playlist llegan detrás de su
    /// nombre, y lo que no se puede usar es un título que dice por qué.
    Links {
        links: Arc<[Link]>,
        at: usize,
        /// Lo que sigue de una playlist a medias.
        token: Option<Box<str>>,
    },
    /// Las filas que siguen; `token` lo da la página anterior.
    More {
        search: bool,
        token: Box<str>,
    },
    /// Algo de la cuenta conectada: lo atiende `account`, no este cliente.
    Mine {
        what: Mine,
        token: Option<Box<str>>,
    },
}

/// Lo que se puede ver de la cuenta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mine {
    Playlists,
    Subscriptions,
    /// Las canciones de una playlist suya, por su identificador.
    Songs(Box<str>),
}

/// Si lo que sigue a una página de `ForYou` dice que era un grupo de recomendaciones.
pub fn is_group(more: &str) -> bool {
    more.bytes().all(|c| c.is_ascii_digit())
}

impl Request {
    pub fn home() -> Self {
        Self::Browse("FEmusic_home".into())
    }

    pub fn mine(what: Mine) -> Self {
        Self::Mine { what, token: None }
    }

    pub fn explore() -> Self {
        Self::Browse("FEmusic_explore".into())
    }

    /// La continuación de la página que devolvió esta petición.
    pub fn more(&self, token: Box<str>) -> Self {
        match self {
            Self::Mine { what, .. } => Self::Mine { what: what.clone(), token: Some(token) },
            // Con un número siguen las recomendaciones; con otra cosa, el inicio de YouTube Music.
            Self::ForYou { seeds, .. } if is_group(&token) => {
                Self::ForYou { seeds: seeds.clone(), at: token.parse().unwrap_or(seeds.len()) }
            }
            // El puesto del enlace y, si queda algo de su playlist, por dónde sigue.
            Self::Links { links, .. } => {
                let (at, token) = token.split_once(' ').map_or((&*token, None), |(at, token)| (at, Some(token)));
                Self::Links {
                    links: links.clone(),
                    at: at.parse().unwrap_or(links.len()),
                    token: token.map(Into::into),
                }
            }
            _ => Self::More { search: matches!(self, Self::Search { .. } | Self::More { search: true, .. }), token },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    pub items: Vec<Item>,
    pub more: Option<Box<str>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No se pudo hablar con el servidor.
    Connection(String),
    Timeout,
    Status(u16),
    NotFound,
    /// Respondió algo que no se entiende: seguramente ha cambiado la API.
    Unexpected,
    /// YouTube no deja reproducir la canción, con el motivo que da.
    Refused(String),
    /// La canción no tiene un formato que se pueda reproducir.
    NoAudio,
    /// El servidor de audio rechazó una parte de la canción.
    Cut(u16),
    /// Lo rechazó a mitad de la canción, también con una dirección nueva.
    OnlyStart,
    /// Lo que ha fallado con la cuenta, ya explicado.
    Account(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Connection(why) => write!(f, "Sin conexión con YouTube Music ({why})"),
            Self::Timeout => f.write_str("YouTube Music tarda demasiado en responder"),
            Self::Status(429) => f.write_str("YouTube Music pide esperar: demasiadas peticiones"),
            Self::Status(code) => write!(f, "YouTube Music respondió con el error {code}"),
            Self::NotFound => f.write_str("YouTube Music no encuentra esta página"),
            Self::Unexpected => f.write_str("Respuesta desconocida: puede que YouTube Music haya cambiado"),
            Self::Refused(why) => write!(f, "YouTube no permite reproducirla: {why}"),
            Self::NoAudio => f.write_str("YouTube no ofrece esta canción en un formato compatible"),
            Self::Account(why) => f.write_str(why),
            Self::OnlyStart => f.write_str("YouTube la corta aquí: en tu red solo deja oír el principio (error 403)"),
            Self::Cut(code) => write!(f, "YouTube dejó de enviar el audio (error {code})"),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Job {
    pub id: u32,
    pub request: Request,
}

#[derive(Debug)]
pub struct Reply {
    pub id: u32,
    pub result: Result<Page, Error>,
}

/// Atiende peticiones de una en una hasta que se cierra el canal. Las más recientes van
/// primero: son las que el usuario está mirando.
pub fn serve(client: &Client, jobs: &Receiver<Job>, cache_size: usize, reply: impl Fn(Reply) -> bool) {
    let mut cache = Cache { pages: VecDeque::new(), size: cache_size };
    let mut pending = Vec::new();
    while let Some(job) = pending.pop().or_else(|| jobs.recv().ok()) {
        pending.push(job);
        pending.extend(jobs.try_iter());
        let Some(Job { id, request }) = pending.pop() else { continue };
        let writing = |request: &Request| matches!(request, Request::Suggest(_));
        let once = |request: &Request| matches!(request, Request::Suggest(_) | Request::Links { .. });
        if writing(&request) {
            // Ya se ha escrito algo más: las sugerencias de antes no le sirven a nadie.
            pending.retain(|job| !writing(&job.request));
        }
        let result = match cache.get(&request) {
            Some(page) => Ok(page),
            // Lo que solo se pide una vez echaría a las páginas que se han visto.
            None if once(&request) => client.fetch(&request),
            None => client.fetch(&request).inspect(|page| cache.put(request, page)),
        };
        if !reply(Reply { id, result }) {
            break;
        }
    }
}

/// Las últimas páginas pedidas. Las filas son `Arc`, así que copiar una página es barato.
struct Cache {
    pages: VecDeque<(Request, Page)>,
    size: usize,
}

impl Cache {
    fn get(&mut self, request: &Request) -> Option<Page> {
        let at = self.pages.iter().position(|(r, _)| r == request)?;
        let entry = self.pages.remove(at)?;
        let page = entry.1.clone();
        self.pages.push_front(entry);
        Some(page)
    }

    fn put(&mut self, request: Request, page: &Page) {
        self.pages.push_front((request, page.clone()));
        self.pages.truncate(self.size);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    /// Un servidor que no contesta nunca a las sugerencias y a lo demás responde al momento.
    #[test]
    fn suggestions_that_do_not_arrive_let_the_search_go_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::at(&format!("http://{}/", listener.local_addr().unwrap()));
        thread::spawn(move || {
            let mut open = Vec::new();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap());
                let (mut first, mut len) = (String::new(), 0);
                lines.read_line(&mut first).unwrap();
                loop {
                    let mut header = String::new();
                    lines.read_line(&mut header).unwrap();
                    if let Some(n) = header.to_lowercase().strip_prefix("content-length: ") {
                        len = n.trim().parse().unwrap();
                    }
                    if header.trim().is_empty() {
                        break;
                    }
                }
                lines.read_exact(&mut vec![0; len]).unwrap();
                if !first.contains("get_search_suggestions") {
                    stream.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n").unwrap();
                }
                open.push(stream);
            }
        });
        let (jobs, inbox) = mpsc::channel();
        let (out, replies) = mpsc::channel();
        thread::spawn(move || serve(&client, &inbox, 2, |reply| out.send(reply).is_ok()));
        let start = Instant::now();
        jobs.send(Job { id: 1, request: Request::Suggest("ro".into()) }).unwrap();
        thread::sleep(Duration::from_millis(100));
        jobs.send(Job { id: 2, request: Request::Browse("x".into()) }).unwrap();
        let next = || replies.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(next(), Reply { id: 1, result: Err(Error::Timeout) }));
        assert!(matches!(next(), Reply { id: 2, result: Err(Error::NotFound) }));
        assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
    }

    #[test]
    fn the_cache_forgets_the_least_used_page() {
        let mut cache = Cache { pages: VecDeque::new(), size: 2 };
        let page = |id: &str| Request::Browse(id.into());
        cache.put(page("a"), &Page::default());
        cache.put(page("b"), &Page::default());
        assert!(cache.get(&page("a")).is_some());
        cache.put(page("c"), &Page::default());
        assert!(cache.get(&page("b")).is_none());
        assert!(cache.get(&page("a")).is_some() && cache.get(&page("c")).is_some());
    }
}
