//! La cuenta de YouTube, con la API oficial de Google (YouTube Data API v3).
//!
//! Google pide que cada persona use su propio proyecto, que es gratis. La aplicación nunca ve la
//! contraseña: el permiso se da en el navegador, solo sirve para YouTube y se puede retirar.
//! Quien no conecta una cuenta no gasta nada: el hilo se crea con el primer encargo.

pub mod browser;
mod data;
mod oauth;
mod secret;

use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU16, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use std::{fmt, fs, io};

use serde::{Deserialize, Serialize};
use ureq::Agent;

use crate::model::{Collection, Track};
use crate::youtube::{self, Error, agent};

/// La página donde Google crea, en un paso, un proyecto para uso personal.
pub const NEW_PROJECT: &str = "https://console.cloud.google.com/auth/overview/personal?clientType=desktop";

/// Lo que se espera a los cambios sin terminar al cerrar la aplicación.
const LAST_WAIT: Duration = Duration::from_secs(3);

/// La lista de los vídeos que gustan, que tiene todo el mundo.
pub const LIKES: &str = "LL";

/// Las direcciones de Google. Las pruebas usan otras.
pub struct Google {
    pub consent: String,
    pub oauth: String,
    pub api: String,
    /// Con qué nombre se guarda la sesión en el sistema.
    pub name: String,
    pub open: fn(&str) -> io::Result<()>,
}

impl Default for Google {
    fn default() -> Self {
        Self {
            consent: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            oauth: "https://oauth2.googleapis.com/".into(),
            api: "https://www.googleapis.com/youtube/v3/".into(),
            name: "ytmusic-tui".into(),
            open: browser::open,
        }
    }
}

/// El proyecto de Google de la persona, del archivo que se descarga al crearlo.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Client {
    #[serde(rename = "client_id")]
    id: Box<str>,
    #[serde(rename = "client_secret")]
    secret: Box<str>,
    #[serde(rename = "project_id", default)]
    project: Box<str>,
}

/// Sin sus datos: no pueden acabar en un mensaje.
impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Client")
    }
}

impl Client {
    pub fn read(path: &Path) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct File {
            installed: Option<Client>,
        }
        const WRONG: &str = "Ese archivo no es el de un cliente «Desktop app» de Google";
        // Un archivo elegido por error puede ser enorme.
        let size = fs::metadata(path).map_err(|e| format!("No se puede leer el archivo: {e}"))?.len();
        if size > 64 * 1024 {
            return Err(WRONG.into());
        }
        let text = fs::read(path).map_err(|e| format!("No se puede leer el archivo: {e}"))?;
        serde_json::from_slice::<File>(&text).ok().and_then(|f| f.installed).ok_or_else(|| WRONG.into())
    }

    /// El último archivo que Google haya descargado en esta carpeta.
    pub fn find(downloads: &Path) -> Option<PathBuf> {
        let ours = |name: &str| name.starts_with("client_secret") && name.ends_with(".json");
        let files = fs::read_dir(downloads).ok()?.flatten().filter(|f| f.file_name().to_str().is_some_and(ours));
        files.max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok()).map(|f| f.path())
    }

    /// La página donde se activa la API de YouTube en este proyecto.
    pub fn enable_page(&self) -> String {
        let page = "https://console.cloud.google.com/apis/library/youtube.googleapis.com";
        format!("{page}?{}", query(&[("project", &self.project)]))
    }
}

/// Un cambio en la cuenta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Like {
        track: Arc<Track>,
        on: bool,
    },
    /// Puede empezar con una canción.
    Create {
        name: Box<str>,
        track: Option<Arc<Track>>,
    },
    Rename {
        playlist: Arc<Collection>,
        name: Box<str>,
    },
    Delete(Arc<Collection>),
    Add {
        playlist: Arc<Collection>,
        track: Arc<Track>,
    },
    Remove {
        playlist: Box<str>,
        track: Arc<Track>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Job {
    /// Pide permiso en el navegador y espera a que se dé.
    Login(Client),
    /// Deja de esperarlo.
    Cancel,
    Logout,
    /// Una página de una petición `Request::Mine`.
    Page(youtube::Job),
    Change(Change),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    Changed,
    /// La canción ya estaba en la playlist.
    Already,
    /// Creada, con este identificador.
    Created(Box<str>),
}

#[derive(Debug)]
pub enum Reply {
    /// Conectada; con un texto, si la sesión no se ha podido guardar y por qué.
    Login(Result<Option<String>, Error>),
    /// Google ya no acepta la sesión.
    Expired,
    Page(youtube::Reply),
    Changed(Change, Result<Done, Error>),
}

/// Lo que se guarda en el sistema.
#[derive(Serialize, Deserialize)]
struct Session {
    #[serde(flatten)]
    client: Client,
    refresh: String,
}

/// Si hay una sesión guardada.
pub fn is_connected(google: &Google) -> bool {
    session(google).is_some()
}

fn session(google: &Google) -> Option<Session> {
    serde_json::from_str(&secret::load(&google.name)?).ok()
}

/// El hilo que habla con Google. Hace los encargos en el orden en que llegan.
pub struct Service {
    jobs: Sender<Job>,
    /// Donde se espera la vuelta del navegador; 0, si no se espera.
    port: Arc<AtomicU16>,
    /// Se cierra cuando el hilo ha terminado.
    end: Receiver<()>,
}

impl Service {
    pub fn new(google: Google, reply: impl Fn(Reply) -> bool + Send + 'static) -> io::Result<Self> {
        let (jobs, inbox) = mpsc::channel();
        let (working, end) = mpsc::channel();
        let port = Arc::new(AtomicU16::new(0));
        let waiting = port.clone();
        thread::Builder::new().name("cuenta".into()).stack_size(512 * 1024).spawn(move || {
            let _working: Sender<()> = working;
            let agent = agent(google.api.starts_with("https:"));
            let session = session(&google);
            let mut account = Account { google, agent, port: waiting, session, access: None };
            for job in inbox {
                // Al desconectarla no hay respuesta: si la hay y ya no hay sesión, ha caducado.
                let connected = account.session.is_some();
                let Some(result) = account.attend(job) else { continue };
                let expired = connected && account.session.is_none();
                if !reply(result) || expired && !reply(Reply::Expired) {
                    break;
                }
            }
        })?;
        Ok(Self { jobs, port, end })
    }

    pub fn run(&self, job: Job) {
        if job == Job::Cancel {
            // Una visita sin nada que decir despierta a quien espera.
            let port = self.port.swap(0, SeqCst);
            if port != 0 {
                let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
            }
            return;
        }
        let _ = self.jobs.send(job);
    }

    /// Al cerrar la aplicación: deja que acabe los cambios pedidos, sin esperar demasiado.
    pub fn finish(self) {
        self.run(Job::Cancel);
        drop(self.jobs);
        let _ = self.end.recv_timeout(LAST_WAIT);
    }
}

struct Account {
    google: Google,
    agent: Agent,
    port: Arc<AtomicU16>,
    session: Option<Session>,
    /// El permiso para una hora y hasta cuándo vale. Solo está en memoria.
    access: Option<(String, Instant)>,
}

impl Account {
    fn attend(&mut self, job: Job) -> Option<Reply> {
        match job {
            Job::Login(client) => self.login(client).transpose().map(Reply::Login),
            Job::Logout => {
                self.logout();
                None
            }
            Job::Page(youtube::Job { id, request }) => {
                Some(Reply::Page(youtube::Reply { id, result: self.page(&request) }))
            }
            Job::Change(change) => {
                let result = self.change(&change);
                Some(Reply::Changed(change, result))
            }
            Job::Cancel => None,
        }
    }
}

/// `a=1&b=dos%20cosas`, para una dirección o un formulario.
fn query(fields: &[(&str, &str)]) -> String {
    let mut out = String::new();
    for (name, value) in fields {
        if !out.is_empty() {
            out.push('&');
        }
        out.push_str(name);
        out.push('=');
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte.into()),
                _ => out.push_str(&format!("%{byte:02X}")),
            }
        }
    }
    out
}
