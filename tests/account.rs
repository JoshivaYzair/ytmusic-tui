//! La cuenta, de punta a punta: la interfaz, el hilo que habla con Google y un servidor local que
//! imita sus respuestas, con su «navegador». Google no se toca.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{env, fs, process, thread};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use ytmusic_tui::account::{self, Google, Reply, Service};
use ytmusic_tui::app::{App, Focus};
use ytmusic_tui::config::Config;
use ytmusic_tui::library::Library;
use ytmusic_tui::ui;

type Fields = HashMap<String, String>;

struct List {
    id: String,
    title: String,
    /// Cada vez que una canción está en la lista tiene su identificador.
    entries: Vec<(u32, String)>,
}

struct World {
    lists: Vec<List>,
    /// Lo que pide el permiso y con qué se comprueba.
    challenge: String,
    /// Los permisos dados; solo vale el último.
    access: u32,
    expires_in: u32,
    refresh_works: bool,
    /// La persona dice que no.
    deny: bool,
    /// La persona quita la marca de YouTube.
    scope: &'static str,
    /// Responde esto a la próxima llamada a la API.
    refuse: Option<&'static str>,
    next: u32,
    log: Vec<String>,
}

const SCOPE: &str = "https://www.googleapis.com/auth/youtube";
/// 60 «me gusta»: uno de cada tres es música.
const LIKES: u32 = 60;

impl Default for World {
    fn default() -> Self {
        let likes = List {
            id: "LL".into(),
            title: "Liked videos".into(),
            entries: (0..LIKES).map(|i| (i, format!("v{i}"))).collect(),
        };
        let trip = List {
            id: "PLviaje".into(),
            title: "Viaje".into(),
            entries: vec![(100, "v0".into()), (101, "borrado".into()), (102, "v3".into())],
        };
        Self {
            lists: vec![likes, trip],
            challenge: String::new(),
            access: 0,
            expires_in: 3600,
            refresh_works: true,
            deny: false,
            scope: SCOPE,
            refuse: None,
            next: 1000,
            log: Vec::new(),
        }
    }
}

impl World {
    fn list(&mut self, id: &str) -> &mut List {
        self.lists.iter_mut().find(|l| l.id == id).unwrap()
    }

    fn answer(&mut self, method: &str, path: &str, q: &Fields, auth: &str, body: &str) -> (u16, String, Value) {
        let ok = |v: Value| (200, String::new(), v);
        let form = || fields(body);
        match path {
            "/consent" => {
                assert_eq!((&*q["response_type"], &*q["scope"], &*q["code_challenge_method"]), ("code", SCOPE, "S256"));
                self.challenge = q["code_challenge"].clone();
                let answer = if self.deny { "error=access_denied" } else { "code=4%2Fcodigo" };
                return (302, format!("{}/?state={}&{answer}", q["redirect_uri"], q["state"]), Value::Null);
            }
            "/oauth/token" => {
                let form = form();
                assert_eq!((&*form["client_id"], &*form["client_secret"]), ("yo.apps", "GOCSPX-secreto"));
                self.log.push(format!("token {}", form["grant_type"]));
                if form["grant_type"] == "refresh_token" {
                    assert_eq!(form["refresh_token"], "1//refresco");
                    if !self.refresh_works {
                        return (400, String::new(), json!({ "error": "invalid_grant" }));
                    }
                } else {
                    assert_eq!(form["code"], "4/codigo");
                    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&form["code_verifier"]));
                    assert_eq!(challenge, self.challenge);
                }
                self.access += 1;
                return ok(json!({
                    "access_token": format!("acceso{}", self.access), "expires_in": self.expires_in,
                    "refresh_token": "1//refresco", "scope": self.scope, "token_type": "Bearer",
                }));
            }
            "/oauth/revoke" => {
                assert_eq!(form()["token"], "1//refresco");
                self.log.push("revoke".into());
                return ok(json!({}));
            }
            _ => {}
        }
        if auth != format!("Bearer acceso{}", self.access) {
            return (401, String::new(), json!({ "error": { "message": "Invalid Credentials" } }));
        }
        self.log.push(format!("{method} {path}"));
        if let Some(reason) = self.refuse.take() {
            return (403, String::new(), json!({ "error": { "message": "no", "errors": [{ "reason": reason }] } }));
        }
        let sent = || serde_json::from_str::<Value>(body).unwrap();
        let answer = match (method, path) {
            ("GET", "/api/playlists") => {
                let wanted = |l: &&List| q.get("id").map_or(l.id != "LL", |id| *id == l.id);
                let items = self.lists.iter().filter(wanted).map(|l| {
                    let snippet = json!({ "title": l.title, "description": "No me borres" });
                    json!({ "id": l.id, "snippet": snippet, "contentDetails": { "itemCount": l.entries.len() } })
                });
                json!({ "items": items.collect::<Vec<_>>() })
            }
            ("POST", "/api/playlists") => {
                let sent = sent();
                assert_eq!(sent["status"]["privacyStatus"], "private");
                self.next += 1;
                let id = format!("PL{}", self.next);
                let title = sent["snippet"]["title"].as_str().unwrap().into();
                self.lists.push(List { id: id.clone(), title, entries: Vec::new() });
                json!({ "id": id })
            }
            ("PUT", "/api/playlists") => {
                let sent = sent();
                assert_eq!(sent["snippet"]["description"], "No me borres");
                self.list(sent["id"].as_str().unwrap()).title = sent["snippet"]["title"].as_str().unwrap().into();
                json!({})
            }
            ("DELETE", "/api/playlists") => {
                self.lists.retain(|l| l.id != q["id"]);
                return (204, String::new(), Value::Null);
            }
            ("GET", "/api/playlistItems") => {
                let entries = &self.list(&q["playlistId"]).entries;
                let entries: Vec<_> = entries.iter().filter(|e| q.get("videoId").is_none_or(|v| *v == e.1)).collect();
                let from = q.get("pageToken").map_or(0, |t| t.parse::<usize>().unwrap());
                let page = entries.iter().skip(from).take(q["maxResults"].parse().unwrap());
                let items =
                    page.map(|(id, video)| json!({ "id": id.to_string(), "contentDetails": { "videoId": video } }));
                let mut value = json!({ "items": items.collect::<Vec<_>>() });
                if from + 50 < entries.len() {
                    value["nextPageToken"] = (from + 50).to_string().into();
                }
                value
            }
            ("POST", "/api/playlistItems") => {
                let sent = sent();
                assert_eq!(sent["snippet"]["resourceId"]["kind"], "youtube#video");
                self.next += 1;
                let entry = (self.next, sent["snippet"]["resourceId"]["videoId"].as_str().unwrap().into());
                self.list(sent["snippet"]["playlistId"].as_str().unwrap()).entries.push(entry);
                json!({})
            }
            ("DELETE", "/api/playlistItems") => {
                self.lists.iter_mut().for_each(|l| l.entries.retain(|e| e.0.to_string() != q["id"]));
                return (204, String::new(), Value::Null);
            }
            ("GET", "/api/videos") => {
                assert!(q["id"].split(',').count() <= 50);
                let items = q["id"].split(',').filter_map(|id| {
                    let n: u32 = id.strip_prefix('v')?.parse().ok()?;
                    let category = if n.is_multiple_of(3) { "10" } else { "22" };
                    Some(json!({
                        "id": id, "contentDetails": { "duration": "PT3M7S" },
                        "snippet": { "title": format!("Canción {n}"), "channelTitle": "Marea Alta - Topic",
                                     "categoryId": category, "description": "" },
                    }))
                });
                json!({ "items": items.collect::<Vec<_>>() })
            }
            ("GET", "/api/subscriptions") => {
                let snippet = json!({ "title": "Marea Alta", "resourceId": { "channelId": "UCmarea" } });
                json!({ "items": [{ "snippet": snippet }] })
            }
            ("POST", "/api/videos/rate") => {
                let likes = &mut self.list("LL").entries;
                likes.retain(|e| e.1 != q["id"]);
                if q["rating"] == "like" {
                    likes.insert(0, (0, q["id"].clone()));
                }
                return (204, String::new(), Value::Null);
            }
            other => panic!("{other:?}"),
        };
        ok(answer)
    }
}

fn fields(text: &str) -> Fields {
    let decode = |text: &str| {
        let mut parts = text.split('%');
        let mut out = parts.next().unwrap().as_bytes().to_vec();
        for part in parts {
            out.push(u8::from_str_radix(&part[..2], 16).unwrap());
            out.extend(&part.as_bytes()[2..]);
        }
        String::from_utf8(out).unwrap()
    };
    text.split('&').filter_map(|f| f.split_once('=')).map(|(k, v)| (k.into(), decode(v))).collect()
}

/// Lee una petición o una respuesta: primera línea, cabeceras en minúsculas y cuerpo.
fn read(input: &mut impl BufRead) -> Option<(String, Fields, String)> {
    let mut first = String::new();
    input.read_line(&mut first).ok().filter(|n| *n > 0)?;
    let mut headers = Fields::new();
    loop {
        let mut line = String::new();
        input.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(": ") else { break };
        headers.insert(name.to_lowercase(), value.into());
    }
    let mut body = vec![0; headers.get("content-length").map_or(0, |n| n.parse().unwrap())];
    input.read_exact(&mut body).ok()?;
    Some((first, headers, String::from_utf8(body).unwrap()))
}

fn serve(world: &Mutex<World>, stream: &TcpStream) -> Option<()> {
    let mut input = BufReader::new(stream);
    loop {
        let (first, headers, body) = read(&mut input)?;
        let mut words = first.split(' ');
        let (method, target) = (words.next()?, words.next()?);
        // Google responde 411 a un POST que no dice su tamaño.
        assert!(!matches!(method, "POST" | "PUT") || headers.contains_key("content-length"), "{first}");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let auth = headers.get("authorization").map_or("", String::as_str);
        let (code, location, value) = world.lock().unwrap().answer(method, path, &fields(query), auth, &body);
        let body = if value.is_null() { String::new() } else { value.to_string() };
        let mut out = stream;
        write!(out, "HTTP/1.1 {code} X\r\nLocation: {location}\r\n").ok()?;
        if code != 204 {
            write!(out, "Content-Length: {}\r\n", body.len()).ok()?;
        }
        write!(out, "\r\n{body}").ok()?;
    }
}

/// Un navegador: abre la página, hace caso a su redirección y devuelve lo que ve al final.
fn visit(url: &str) -> io::Result<String> {
    let (host, target) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
    let mut stream = TcpStream::connect(host)?;
    write!(stream, "GET /{target} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
    let (_, headers, body) = read(&mut BufReader::new(stream)).ok_or(io::ErrorKind::UnexpectedEof)?;
    match headers.get("location").filter(|l| !l.is_empty()) {
        Some(next) => visit(next),
        None => Ok(body),
    }
}

/// Antes de volver con la respuesta, molesta como puede hacerlo un navegador de verdad.
fn browse(url: &str) -> io::Result<()> {
    let url = url.to_owned();
    thread::spawn(move || {
        let back = fields(url.split_once('?').unwrap().1)["redirect_uri"].clone();
        let idle = TcpStream::connect(back.strip_prefix("http://").unwrap()).unwrap();
        drop(idle);
        assert!(visit(&format!("{back}/favicon.ico")).unwrap().contains("Nada por aquí"));
        assert!(visit(&format!("{back}/?state=otra&code=robado")).unwrap().contains("Nada por aquí"));
        assert!(visit(&url).unwrap().contains("ytmusic-tui"));
    });
    Ok(())
}

/// Una carpeta que se borra al acabar la prueba, y la sesión de Windows con ella.
struct Folder {
    path: PathBuf,
    name: String,
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct Bench {
    app: App,
    service: Service,
    replies: Receiver<Reply>,
    world: Arc<Mutex<World>>,
    terminal: Terminal<TestBackend>,
    base: String,
    open: fn(&str) -> io::Result<()>,
    folder: Folder,
}

impl Bench {
    fn new(world: World) -> Self {
        Self::with(world, browse)
    }

    fn with(world: World, open: fn(&str) -> io::Result<()>) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("ytmusic-tui-cuenta-{}-{}", process::id(), COUNT.fetch_add(1, Relaxed));
        let folder = Folder { path: env::temp_dir().join(&name), name };
        fs::create_dir_all(folder.path.join("Downloads")).unwrap();
        let world = Arc::new(Mutex::new(world));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let shared = world.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let world = shared.clone();
                thread::spawn(move || serve(&world, &stream.unwrap()));
            }
        });
        let (service, replies) = start(google(&base, &folder.name, open));
        let mut app = App::new(Config::parse("").unwrap(), Library::open(Some(folder.path.join("library"))));
        app.downloads = Some(folder.path.join("Downloads"));
        let terminal = Terminal::new(TestBackend::new(120, 34)).unwrap();
        Self { app, service, replies, world, terminal, base, open, folder }
    }

    /// Con la cuenta ya conectada y Your Library abierta.
    fn connected(world: World) -> Self {
        let mut b = Self::new(world);
        b.connect().shows(&["Cuenta conectada", "Me gusta en YouTube", "Desconectar la cuenta"]);
        b
    }

    fn download(&self) {
        let file = json!({ "installed": {
            "client_id": "yo.apps", "project_id": "mi-proyecto", "client_secret": "GOCSPX-secreto",
            "auth_uri": "https://no.es/esta", "token_uri": "https://no.es/esta",
        }});
        fs::write(self.folder.path.join("Downloads/client_secret_yo.json"), file.to_string()).unwrap();
    }

    fn connect(&mut self) -> &mut Self {
        self.download();
        self.go(3).shows(&["Tu cuenta de YouTube", "+ Conectar tu cuenta"]).press(KeyCode::Enter);
        self.press(KeyCode::Tab).press(KeyCode::Enter).press(KeyCode::Tab).shows(&["4 de 4"]);
        self.press(KeyCode::Enter).answer()
    }

    fn press(&mut self, code: KeyCode) -> &mut Self {
        self.app.key(&KeyEvent::from(code), Instant::now());
        self
    }

    fn write(&mut self, text: &str) -> &mut Self {
        text.chars().for_each(|c| {
            self.press(KeyCode::Char(c));
        });
        self
    }

    /// Abre la fila `row` de la barra lateral.
    fn go(&mut self, row: usize) -> &mut Self {
        self.app.focus = Focus::Sidebar;
        self.press(KeyCode::Home);
        (0..row).for_each(|_| {
            self.press(KeyCode::Down);
        });
        self.press(KeyCode::Enter)
    }

    fn send(&mut self) {
        self.app.accounts.drain(..).for_each(|job| self.service.run(job));
    }

    /// Manda los encargos y espera la respuesta a todos.
    fn answer(&mut self) -> &mut Self {
        while !self.app.accounts.is_empty() {
            let jobs = self.app.accounts.len();
            self.send();
            for _ in 0..jobs {
                let reply = self.replies.recv_timeout(Duration::from_secs(10)).expect("sin respuesta");
                self.app.hear_account(reply);
            }
        }
        while let Ok(reply) = self.replies.recv_timeout(Duration::from_millis(50)) {
            self.app.hear_account(reply);
        }
        self
    }

    fn text(&mut self) -> String {
        self.terminal.draw(|f| ui::draw(f, &self.app, Instant::now())).unwrap();
        let buffer = self.terminal.backend().buffer();
        let row = |y| (0..buffer.area.width).map(move |x| buffer[(x, y)].symbol()).collect::<String>();
        (0..buffer.area.height).map(row).collect::<Vec<_>>().join("\n")
    }

    #[track_caller]
    fn shows(&mut self, wanted: &[&str]) -> &mut Self {
        let text = self.text();
        wanted.iter().for_each(|w| assert!(text.contains(w), "falta «{w}»:\n{text}"));
        self
    }

    #[track_caller]
    fn hides(&mut self, unwanted: &str) -> &mut Self {
        let text = self.text();
        assert!(!text.contains(unwanted), "sobra «{unwanted}»:\n{text}");
        self
    }

    fn list(&self, title: &str) -> Vec<String> {
        let world = self.world.lock().unwrap();
        let list = world.lists.iter().find(|l| l.title == title).unwrap_or_else(|| panic!("no está {title}"));
        list.entries.iter().map(|e| e.1.clone()).collect()
    }
}

fn google(base: &str, name: &str, open: fn(&str) -> io::Result<()>) -> Google {
    let at = |path: &str| format!("{base}{path}");
    Google { consent: at("consent"), oauth: at("oauth/"), api: at("api/"), name: name.into(), open }
}

fn start(google: Google) -> (Service, Receiver<Reply>) {
    let (tx, replies) = channel();
    (Service::new(google, move |r| tx.send(r).is_ok()).unwrap(), replies)
}

/// Todo lo que hay escrito en una carpeta.
fn written(dir: &Path) -> String {
    let files = fs::read_dir(dir).unwrap().flatten().map(|f| f.path());
    files.map(|f| if f.is_dir() { written(&f) } else { fs::read_to_string(f).unwrap() }).collect()
}

#[test]
fn connecting_step_by_step() {
    let mut b = Bench::new(World::default());
    b.go(3).press(KeyCode::Enter).shows(&["1 de 4", "Enter: abrir la página"]).press(KeyCode::Enter);
    b.shows(&["2 de 4"]).press(KeyCode::Enter).shows(&["No hay ningún client_secret"]);
    // Aquí las letras son texto, también las de los atajos.
    b.write("q.json").press(KeyCode::Enter).shows(&["No se puede leer el archivo"]);
    assert!(!b.app.quit);
    (0..6).for_each(|_| {
        b.press(KeyCode::Backspace);
    });
    let other = b.folder.path.join("Downloads/client_secret_otro.json");
    fs::write(&other, r#"{"web":{"client_id":"a","client_secret":"b"}}"#).unwrap();
    b.press(KeyCode::Enter).shows(&["no es el de un cliente «Desktop app»"]);
    fs::remove_file(other).unwrap();
    b.press(KeyCode::Esc).download();
    b.press(KeyCode::Enter).press(KeyCode::Tab).shows(&["client_secret_yo.json"]);
    b.press(KeyCode::Enter).shows(&["3 de 4", "Habilitar"]).press(KeyCode::Enter).shows(&["4 de 4"]);
    let links = std::mem::take(&mut b.app.links);
    assert!(links.len() == 2 && links.iter().all(|l| l.starts_with("https://console.cloud.google.com/")));
    assert!(links[1].ends_with("youtube.googleapis.com?project=mi-proyecto"));
    b.press(KeyCode::Enter).shows(&["Esperando a que des permiso"]).answer();
    b.shows(&["Cuenta conectada", "Me gusta en YouTube"]).hides("Conectar tu cuenta");

    // Nada de la sesión acaba en un archivo: donde se puede guardar, la guarda el sistema.
    fs::remove_dir_all(b.folder.path.join("Downloads")).unwrap();
    b.press(KeyCode::Enter).answer().shows(&["Canción 0"]).press(KeyCode::Enter).write("g").answer();
    let text = written(&b.folder.path);
    assert!(text.contains("Canción 0"));
    for secret in ["GOCSPX", "refresco", "acceso", "yo.apps"] {
        assert!(!text.contains(secret), "{secret}");
    }
    b.press(KeyCode::Esc);
    let google = google(&b.base, &b.folder.name, b.open);
    assert_eq!(account::is_connected(&google), cfg!(windows));
    if cfg!(windows) {
        // Al abrirla otra vez sigue conectada.
        (b.service, b.replies) = start(self::google(&b.base, &b.folder.name, b.open));
        b.go(3).press(KeyCode::Down).press(KeyCode::Enter).answer().shows(&["Viaje"]);
    }
    b.go(3).press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Enter);
    b.shows(&["Se retira el permiso"]).press(KeyCode::Enter).send();
    b.shows(&["Cuenta desconectada", "+ Conectar tu cuenta"]);
    // Cerrar justo después espera a que Google retire el permiso.
    b.service.finish();
    assert_eq!(b.world.lock().unwrap().log.last().map(String::as_str), Some("revoke"));
    assert!(!account::is_connected(&google));
}

#[test]
fn the_library_of_the_account() {
    let mut b = Bench::connected(World::default());
    // De los me gusta, solo la música, aunque haya que leer más de una página.
    b.press(KeyCode::Enter).shows(&["Cargando"]).answer().shows(&["Canción 0", "Canción 3", "Marea Alta", "3:07"]);
    b.hides("Canción 1 ").press(KeyCode::End).shows(&["Canción 57"]);
    assert_eq!(b.app.len(), 20);
    // Quitarlo aquí lo quita en los dos sitios.
    b.write("d").answer().shows(&["Ya no te gusta: Canción 57"]);
    assert!(!b.list("Liked videos").contains(&"v57".into()) && b.app.len() == 19);
    b.press(KeyCode::Home).press(KeyCode::Down).write("l").answer().hides("Canción 3  ");
    assert!(!b.list("Liked videos").contains(&"v3".into()));
    // Suscripciones: se abren como cualquier artista.
    b.go(3).press(KeyCode::Down).press(KeyCode::Down).press(KeyCode::Enter).answer();
    b.shows(&["Suscripciones", "Marea Alta", "Artista"]).press(KeyCode::Enter).shows(&["Artista: Marea Alta"]);
    // Una playlist suya: lo que ya no existe no sale, y suena como las demás.
    b.go(6).press(KeyCode::End).press(KeyCode::Enter).answer().shows(&["Playlists de tu cuenta", "Viaje", "3 vídeos"]);
    b.press(KeyCode::End).press(KeyCode::Enter).answer().shows(&["Tu playlist: Viaje", "Canción 0", "Canción 3"]);
    b.press(KeyCode::Enter);
    assert_eq!(b.app.player.queue.len(), 2);
}

#[test]
fn changing_the_playlists_of_the_account() {
    let mut b = Bench::connected(World::default());
    b.press(KeyCode::Enter).answer();
    // Una canción, a una playlist nueva de la cuenta, a una que ya está y otra vez a la misma.
    b.write("g")
        .answer()
        .shows(&["+ Nueva playlist", "En tu cuenta", "Viaje"])
        .press(KeyCode::Down)
        .press(KeyCode::Enter);
    b.shows(&["Nueva playlist en tu cuenta"]).write("Ñandú & cía").press(KeyCode::Enter);
    b.shows(&["Guardando en tu cuenta"]).answer().shows(&["Playlist creada en tu cuenta: Ñandú & cía"]);
    assert_eq!(b.list("Ñandú & cía"), ["v0"]);
    b.press(KeyCode::Down).press(KeyCode::Down).write("g").shows(&["Viaje", "Ñandú & cía"]).press(KeyCode::End);
    b.press(KeyCode::Enter).answer().shows(&["Añadida a Viaje: Canción 6"]);
    b.write("g").press(KeyCode::End).press(KeyCode::Enter).answer().shows(&["Ya estaba en Viaje: Canción 6"]);
    assert_eq!(b.list("Viaje"), ["v0", "borrado", "v3", "v6"]);
    // Quitar una canción, cambiar el nombre desde dentro y volver a la lista.
    b.go(3).press(KeyCode::Down).press(KeyCode::Enter).answer().press(KeyCode::Down);
    b.shows(&["Viaje"]).press(KeyCode::Enter).answer().shows(&["Tu playlist: Viaje", "Canción 6"]);
    b.write("d").answer().shows(&["Quitada de la playlist: Canción 0"]);
    assert_eq!(b.list("Viaje"), ["borrado", "v3", "v6"]);
    b.write("e").shows(&["Cambiar el nombre"]).write(" 2").press(KeyCode::Enter).answer();
    b.shows(&["Tu playlist: Viaje 2", "se llama ahora"]).press(KeyCode::Esc).shows(&["Viaje 2"]);
    assert_eq!(b.list("Viaje 2").len(), 3);
    // Crear desde la lista, y borrar solo después de preguntar.
    b.press(KeyCode::Home).press(KeyCode::Enter).write("Otra").press(KeyCode::Enter).answer();
    assert!(b.list("Otra").is_empty());
    b.press(KeyCode::End)
        .shows(&["Otra", "0 vídeos"])
        .write("d")
        .shows(&["¿Borrar «Ñandú & cía»?", "Está en tu cuenta"]);
    b.press(KeyCode::Esc).press(KeyCode::Home).press(KeyCode::Down).write("d").shows(&["¿Borrar «Otra»?"]);
    b.press(KeyCode::Enter).answer().shows(&["Playlist borrada de tu cuenta: Otra"]).hides("0 vídeos");
    assert_eq!(b.world.lock().unwrap().lists.len(), 3);
    // La lista de me gusta no se puede borrar ni cambiar de nombre.
    b.go(3).write("d").shows(&["Aquí no hay nada que quitar"]).write("e").shows(&["Elige una de tus playlists"]);
}

#[test]
fn a_permission_that_ends() {
    // Cada permiso vale ya solo para una llamada: se pide otro sin que se note.
    let mut b = Bench::connected(World { expires_in: 0, ..World::default() });
    b.press(KeyCode::Enter).answer().shows(&["Canción 0"]);
    assert!(b.world.lock().unwrap().log.iter().filter(|l| *l == "token refresh_token").count() >= 2);
    // Google lo retira antes de tiempo: se pide otro y se repite la llamada.
    let mut b = Bench::connected(World::default());
    b.world.lock().unwrap().access += 1;
    b.press(KeyCode::Enter).answer().shows(&["Canción 0"]);
    // La persona lo retira en su cuenta: hay que conectarla otra vez.
    b.world.lock().unwrap().access += 1;
    b.world.lock().unwrap().refresh_works = false;
    b.go(3).press(KeyCode::Down).press(KeyCode::Enter).answer();
    b.shows(&["La sesión ha caducado"]).go(3).shows(&["+ Conectar tu cuenta"]);
    assert!(!account::is_connected(&google(&b.base, &b.folder.name, b.open)));
}

#[test]
fn when_google_or_the_person_say_no() {
    let mut b = Bench::new(World { deny: true, ..World::default() });
    b.connect().shows(&["No has dado permiso en el navegador", "4 de 4"]);
    b.world.lock().unwrap().deny = false;
    b.world.lock().unwrap().scope = "openid";
    b.press(KeyCode::Enter).answer().shows(&["marca su casilla", "4 de 4"]);
    b.world.lock().unwrap().scope = SCOPE;
    b.press(KeyCode::Enter).answer().shows(&["Cuenta conectada"]);
    b.world.lock().unwrap().refuse = Some("accessNotConfigured");
    b.press(KeyCode::Enter).answer().shows(&["Falta activar YouTube Data API v3"]);
    b.press(KeyCode::Enter).answer().shows(&["Canción 0"]);
    // Un cambio que falla no se da por hecho.
    b.world.lock().unwrap().refuse = Some("quotaExceeded");
    b.write("l").answer().shows(&["no ha llegado a tu cuenta", "Canción 0"]);
    b.world.lock().unwrap().refuse = Some("quotaExceeded");
    b.write("g").answer().shows(&["Se ha gastado el cupo diario"]);
}

#[test]
fn waiting_for_the_browser_can_be_cancelled() {
    let mut b = Bench::with(World::default(), |_| Ok(()));
    b.download();
    for _ in 0..3 {
        b.go(3).press(KeyCode::Enter).press(KeyCode::Tab).press(KeyCode::Enter).press(KeyCode::Tab);
        b.press(KeyCode::Enter).send();
        assert!(b.replies.recv_timeout(Duration::from_millis(100)).is_err());
        b.shows(&["Esperando"]).press(KeyCode::Esc).send();
        assert!(b.replies.recv_timeout(Duration::from_millis(100)).is_err());
        b.shows(&["+ Conectar tu cuenta"]).hides("Esperando");
    }
}
