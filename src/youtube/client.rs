use std::io::{self, Read};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::{Error, Filter, Page, Parts, Request, Stream, parse, playlist, stream};
use crate::link::Link;
use crate::model::{Collection, CollectionKind, Item, Track};

/// El servidor de Google para la misma API que usa music.youtube.com.
const API: &str = "https://youtubei.googleapis.com/youtubei/v1/";
/// Donde están las miniaturas de los vídeos.
const COVERS: &str = "https://i.ytimg.com/vi/";
const TIMEOUT: Duration = Duration::from_secs(15);
/// Las sugerencias que tardan más ya no sirven, y harían esperar a la página que se pida después.
const HURRY: Duration = Duration::from_millis(1500);
/// Lo que puede tardar el servidor de audio en empezar a responder.
const ANSWER: Duration = Duration::from_secs(5);
/// Una página normal ocupa unos 500 KB sin comprimir.
const MAX_BODY: u64 = 8 * 1024 * 1024;
/// Un trozo de audio son unos 100 KB.
const MAX_PART: u64 = 2 * 1024 * 1024;
/// Canciones que se piden de una vez por su identificador.
const MANY: usize = 50;

pub struct Client {
    agent: Agent,
    api: String,
    covers: String,
    /// Identificador anónimo que YouTube da con la primera respuesta y espera en las siguientes.
    visitor: OnceLock<String>,
    /// En esta red, YouTube deja de dar los archivos de audio cerca del primer minuto.
    pub limited: AtomicBool,
}

impl Default for Client {
    fn default() -> Self {
        Self::at(API)
    }
}

impl Client {
    /// Usa otra dirección en vez de la de YouTube. Es para las pruebas.
    pub fn at(api: &str) -> Self {
        Self {
            agent: agent(api.starts_with("https:")),
            api: api.into(),
            covers: if api == API { COVERS.into() } else { format!("{api}vi/") },
            visitor: OnceLock::new(),
            limited: AtomicBool::new(false),
        }
    }

    pub fn fetch(&self, request: &Request) -> Result<Page, Error> {
        if let Request::Links { links, at, token } = request {
            return self.linked(links, *at, token.as_deref());
        }
        let Request::ForYou { seeds, at } = request else { return self.ask(request, None) };
        for (i, seed) in seeds.iter().enumerate().skip(*at) {
            let mut items = match self.ask(request, Some(&seed.id)) {
                Ok(page) => page.items,
                // Una canción sin parecidas no corta la lista.
                Err(Error::NotFound | Error::Unexpected) => continue,
                Err(e) => return Err(e),
            };
            items.insert(0, Item::Heading(format!("Porque escuchaste {}", seed.title).into()));
            return Ok(Page { items, more: Some((i + 1).to_string().into()) });
        }
        self.ask(&Request::home(), None)
    }

    /// Una petición a la API; con `like`, las canciones parecidas a esa.
    fn ask(&self, request: &Request, like: Option<&str>) -> Result<Page, Error> {
        let (endpoint, body) = body(request, like);
        let limit = if matches!(request, Request::Suggest(_)) { HURRY } else { TIMEOUT };
        parse::page(&self.web(endpoint, body, limit)?)
    }

    /// Una petición como las de la web de YouTube Music.
    fn web(&self, endpoint: &str, mut body: Value, limit: Duration) -> Result<Value, Error> {
        // `hl` decide el idioma de los textos que lee `parse`, y con qué palabras.
        let version = version(SystemTime::now());
        body["context"] = json!({ "client": { "clientName": "WEB_REMIX", "clientVersion": version, "hl": "es" } });
        let value = self.post(endpoint, &body, &[("Origin", "https://music.youtube.com")], limit)?;
        if let Some(visitor) = value["responseContext"]["visitorData"].as_str() {
            let _ = self.visitor.set(visitor.into());
        }
        Ok(value)
    }

    /// Lo que hay en unos enlaces: las canciones seguidas, de una vez; una playlist, por páginas.
    fn linked(&self, links: &[Link], at: usize, token: Option<&str>) -> Result<Page, Error> {
        let next = |at: usize| (at < links.len()).then(|| Box::from(at.to_string()));
        let id = match links.get(at) {
            Some(Link::List(id)) => id,
            Some(Link::Song(_)) => {
                let song = |link: &Link| if let Link::Song(id) = link { Some(id.clone()) } else { None };
                let ids: Vec<Box<str>> = links[at..].iter().map_while(song).take(MANY).collect();
                let mut known = Vec::new();
                self.known(&ids, &mut known)?;
                let items = ids.iter().map(|id| match known.iter().find(|track| track.id == *id) {
                    Some(track) => Ok(Item::Track(track.clone())),
                    // Un vídeo que no es de música, o que ya no está.
                    None => match self.described(id) {
                        Ok(track) => Ok(Item::Track(track.into())),
                        Err(e @ (Error::Connection(_) | Error::Timeout | Error::Status(_))) => Err(e),
                        Err(e) => {
                            let why = match e {
                                Error::Refused(why) => why,
                                Error::NotFound => "YouTube no lo encuentra".into(),
                                e => e.to_string(),
                            };
                            Ok(Item::Heading(format!("youtu.be/{id}: {why}").into()))
                        }
                    },
                });
                return Ok(Page { items: items.collect::<Result<_, _>>()?, more: next(at + ids.len()) });
            }
            None => return Ok(Page::default()),
        };
        // Una mezcla, que hace YouTube al momento, no tiene página.
        let mix = id.starts_with("RD") && !id.starts_with("RDCLAK");
        let answer = match token {
            Some(token) => self.web("browse", json!({ "continuation": token }), TIMEOUT),
            None if mix => self.web("music/get_queue", json!({ "playlistId": id }), TIMEOUT),
            None if id.starts_with("MPREb_") => self.web("browse", json!({ "browseId": id }), TIMEOUT),
            None => self.web("browse", json!({ "browseId": format!("VL{id}") }), TIMEOUT),
        };
        let found = answer.and_then(|v| {
            if mix {
                let items = parse::tracks(&v).into_iter().map(Item::Track).collect();
                return Ok((Page { items, more: None }, String::new()));
            }
            Ok((parse::page(&v)?, parse::title(&v)))
        });
        let (mut page, title) = match found {
            Err(Error::NotFound | Error::Unexpected) => Default::default(),
            found => found?,
        };
        // En la página de un álbum hay también otros.
        page.items.retain(|item| matches!(item, Item::Track(_)));
        if page.items.is_empty() && token.is_none() {
            let why = "La playlist está vacía, es privada o no existe:";
            page.items.push(Item::Heading(format!("{why} {id}").into()));
        } else if !title.is_empty() {
            let (id, title) = (id.clone(), title.into());
            let list = Collection { kind: CollectionKind::Playlist, id, title, detail: "".into() };
            page.items.insert(0, Item::Collection(list.into()));
        }
        page.more = page.more.map(|token| format!("{at} {token}").into()).or_else(|| next(at + 1));
        Ok(page)
    }

    /// Las canciones que YouTube Music conoce de entre `ids`. Una que no existe hace que rechace todas: entonces
    /// se piden por mitades.
    fn known(&self, ids: &[Box<str>], out: &mut Vec<Arc<Track>>) -> Result<(), Error> {
        match self.web("music/get_queue", json!({ "videoIds": ids }), TIMEOUT) {
            Ok(value) => out.extend(parse::tracks(&value)),
            Err(Error::NotFound) if ids.len() > 1 => {
                let (first, second) = ids.split_at(ids.len() / 2);
                self.known(first, out)?;
                self.known(second, out)?;
            }
            // Si se pide sola, a una que no existe responde con el error 500.
            Err(Error::NotFound | Error::Status(500)) if ids.len() == 1 => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// Lo que dice de un vídeo la misma respuesta que lo haría sonar.
    fn described(&self, video: &str) -> Result<Track, Error> {
        stream::track(&self.player(video)?, video)
    }

    /// Pregunta de dónde se puede leer el audio de una canción.
    pub fn stream(&self, video: &str) -> Result<Stream, Error> {
        let asked = Instant::now();
        stream::parse(&self.player(video)?, asked)
    }

    fn player(&self, video: &str) -> Result<Value, Error> {
        let visitor = self.visitor.get().map_or("", String::as_str);
        let headers = [
            ("User-Agent", stream::USER_AGENT),
            ("X-Youtube-Client-Name", stream::CLIENT_ID),
            ("X-Youtube-Client-Version", stream::CLIENT_VERSION),
            ("X-Goog-Visitor-Id", visitor),
        ];
        self.post("player", &stream::body(video, visitor), &headers, TIMEOUT)
    }

    fn post(&self, endpoint: &str, body: &Value, headers: &[(&str, &str)], limit: Duration) -> Result<Value, Error> {
        let mut request = self
            .agent
            .post(format!("{}{endpoint}?prettyPrint=false&alt=json", self.api))
            .config()
            .timeout_global(Some(limit))
            .build()
            .header("Content-Type", "application/json");
        for (name, value) in headers.iter().filter(|(_, value)| !value.is_empty()) {
            request = request.header(*name, *value);
        }
        let mut response = request.send(body.to_string()).map_err(error)?;
        match response.status().as_u16() {
            200 => {}
            400 | 404 => return Err(Error::NotFound),
            code => return Err(Error::Status(code)),
        }
        let bytes = response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(error)?;
        serde_json::from_slice(&bytes).map_err(|_| Error::Unexpected)
    }

    /// Lee los bytes `from..from + len` del audio en `out`, que reutiliza su memoria. Si la conexión
    /// se corta después de llegar algo, se queda con eso: puede leer menos.
    pub fn read_audio(&self, url: &str, from: u64, len: usize, out: &mut Vec<u8>) -> Result<(), Error> {
        out.clear();
        let mut response = self.get(url, Some(format!("bytes={from}-{}", from + len as u64 - 1)))?;
        let body = response.body_mut().as_reader();
        match body.take(len as u64).read_to_end(out) {
            _ if !out.is_empty() => Ok(()),
            Ok(_) => Err(Error::Connection("respuesta vacía".into())),
            Err(e) => Err(error(ureq::Error::Io(e))),
        }
    }

    /// La miniatura de un vídeo, en JPEG de 320×180 o, si `large`, de 1280×720 cuando la hay. En las
    /// canciones de un álbum, la portada está en el centro.
    pub fn cover(&self, video: &str, large: bool) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut read = |name: &str| self.read_part(&format!("{}{video}/{name}.jpg", self.covers), &mut out);
        // Los vídeos antiguos no tienen la grande.
        let found = match large.then(|| read("maxresdefault")) {
            None | Some(Err(Error::Cut(_))) => read("mqdefault"),
            Some(answer) => answer,
        };
        found.map(|()| out)
    }

    /// Los trozos de una canción, desde la dirección que da `stream`.
    pub fn parts(&self, main: &str) -> Result<Parts, Error> {
        let text = |url: &str| {
            let bytes = self.get(url, None)?.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(error)?;
            String::from_utf8(bytes).map_err(|_| Error::Unexpected)
        };
        let main = text(main)?;
        Parts::parse(text(playlist::audio(&main).ok_or(Error::NoAudio)?)?)
    }

    /// Lee un trozo entero en `out`, que reutiliza su memoria.
    pub fn read_part(&self, url: &str, out: &mut Vec<u8>) -> Result<(), Error> {
        out.clear();
        let mut response = self.get(url, None)?;
        let size = response.body().content_length();
        let body = response.body_mut().as_reader();
        body.take(MAX_PART).read_to_end(out).map_err(|e| error(ureq::Error::Io(e)))?;
        let whole = size.map_or(!out.is_empty(), |size| size == out.len() as u64);
        if whole { Ok(()) } else { Err(Error::Connection("respuesta incompleta".into())) }
    }

    /// Pide algo al servidor de audio, entero o solo unos bytes.
    fn get(&self, url: &str, range: Option<String>) -> Result<Response<Body>, Error> {
        let wanted = if range.is_some() { 206 } else { 200 };
        let mut request = self
            .agent
            .get(url)
            .config()
            // Una conexión que se quedó muerta se cambia por otra antes de que se note.
            .timeout_recv_response(Some(ANSWER))
            .build()
            .header("User-Agent", stream::USER_AGENT);
        if let Some(range) = range {
            // Las posiciones cuentan bytes sin comprimir.
            request = request.header("Accept-Encoding", "identity").header("Range", range);
        }
        let response = request.call().map_err(error)?;
        match response.status().as_u16() {
            code if code == wanted => Ok(response),
            code @ (429 | 500..) => Err(Error::Status(code)),
            code => Err(Error::Cut(code)),
        }
    }
}

/// Con el TLS del sistema. `https_only` solo es falso en las pruebas.
pub fn agent(https_only: bool) -> Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let config = Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .https_only(https_only)
        // Una con la API y otra con el servidor de audio.
        .max_idle_connections(2)
        .max_idle_connections_per_host(1)
        .build();
    config.into()
}

pub fn error(e: ureq::Error) -> Error {
    match e {
        ureq::Error::Timeout(_) => Error::Timeout,
        ureq::Error::Io(e) if e.kind() == io::ErrorKind::TimedOut => Error::Timeout,
        ureq::Error::HostNotFound => Error::Connection("no se encuentra el servidor".into()),
        e => Error::Connection(e.to_string()),
    }
}

fn body(request: &Request, like: Option<&str>) -> (&'static str, Value) {
    match request {
        // Lo que la web pone a continuación de una canción: la lista «RDAMVM» y su identificador.
        Request::ForYou { .. } => {
            let list = format!("RDAMVM{}", like.unwrap_or_default());
            ("next", json!({ "playlistId": list, "isAudioOnly": true }))
        }
        Request::Search { query, filter } => ("search", json!({ "query": query, "params": params(*filter) })),
        Request::Browse(id) => ("browse", json!({ "browseId": id })),
        Request::Suggest(text) => ("music/get_search_suggestions", json!({ "input": text })),
        Request::More { search, token } => {
            (if *search { "search" } else { "browse" }, json!({ "continuation": token }))
        }
        Request::Links { .. } => unreachable!("lo atiende `linked`"),
        Request::Mine { .. } => unreachable!("lo atiende `account`"),
    }
}

/// Filtros de búsqueda de la web, según los documenta ytmusicapi.
fn params(filter: Filter) -> &'static str {
    match filter {
        Filter::Songs => "EgWKAQIIAWoMEA4QChADEAQQCRAF",
        Filter::Artists => "EgWKAQIgAWoMEA4QChADEAQQCRAF",
        Filter::Albums => "EgWKAQIYAWoMEA4QChADEAQQCRAF",
        Filter::Playlists => "Eg-KAQwIABAAGAAgACgBMABqChAEEAMQCRAFEAo%3D",
    }
}

/// La web publica versiones con la fecha en el nombre y acepta cualquiera reciente, así que
/// se usa la de hoy: una fija dejaría de valer con el tiempo.
fn version(now: SystemTime) -> String {
    let days = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400);
    // Calendario gregoriano a partir de días, contando los años desde marzo.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("1.{year}{month:02}{day:02}.01.00")
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;
    use std::thread;

    use super::*;

    #[test]
    fn the_version_is_todays_date() {
        for (secs, expected) in [(0, "19700101"), (951_782_400, "20000229"), (1_798_675_199, "20261230")] {
            assert_eq!(version(UNIX_EPOCH + Duration::from_secs(secs)), format!("1.{expected}.01.00"));
        }
    }

    #[test]
    fn a_continuation_goes_to_the_endpoint_it_came_from() {
        let search = Request::Search { query: "a".into(), filter: Filter::Songs };
        assert_eq!(body(&search.more("t".into()), None).0, "search");
        assert_eq!(body(&search.more("t".into()).more("u".into()), None).0, "search");
        assert_eq!(body(&Request::home().more("t".into()), None).0, "browse");
    }

    /// Responde a cada petición con lo que diga `answer`, y lleva la cuenta de lo que se le pide.
    fn server(answer: fn(&str, &Value) -> Option<Value>) -> (Client, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::at(&format!("http://{}/", listener.local_addr().unwrap()));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        thread::spawn(move || {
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
                let mut body = vec![0; len];
                lines.read_exact(&mut body).unwrap();
                let body: Value = serde_json::from_slice(&body).unwrap();
                let endpoint =
                    first.split(['/', '?']).skip(1).take_while(|part| *part != "prettyPrint=false&alt=json HTTP");
                let endpoint = endpoint.collect::<Vec<_>>().join("/");
                let alone = body["videoIds"].as_array().is_some_and(|ids| ids.len() == 1);
                let (status, text) = match answer(&endpoint, &body) {
                    Some(value) => ("200 OK", value.to_string()),
                    None if alone => ("500 Internal Server Error", String::new()),
                    None => ("404 Not Found", String::new()),
                };
                log.lock().unwrap().push(endpoint);
                let head = format!("HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n", text.len());
                stream.write_all((head + &text).as_bytes()).unwrap();
            }
        });
        (client, asked)
    }

    fn runs(text: &str) -> Value {
        json!({ "runs": [{ "text": text }] })
    }

    /// Conoce las canciones que empiezan por «c»; las que empiezan por «n» no existen y las demás son vídeos
    /// que no son de música. De estos no deja reproducir los que empiezan por «x».
    fn youtube(endpoint: &str, body: &Value) -> Option<Value> {
        let row = |id: &str| {
            let song =
                json!({ "videoId": id, "title": runs(id), "longBylineText": runs("Ella"), "lengthText": runs("1:01") });
            let video = json!({ "videoId": id, "unplayableText": runs("[Vídeo bloqueado en el país]") });
            json!({ "content": { "playlistPanelVideoRenderer": if id.starts_with('c') { song } else { video } } })
        };
        let line = |id: &str| {
            json!({ "musicResponsiveListItemRenderer": {
                "playlistItemData": { "videoId": id },
                "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": runs(id) } }],
            }})
        };
        let end = json!({ "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "a b" } } } });
        match endpoint {
            "music/get_queue" if body["playlistId"] == "RDmezcla" => {
                Some(json!({ "queueDatas": [row("cm1"), row("cm2")] }))
            }
            "music/get_queue" => {
                let ids: Vec<&str> = body["videoIds"].as_array()?.iter().filter_map(Value::as_str).collect();
                let all = !ids.iter().any(|id| id.starts_with('n'));
                all.then(|| json!({ "queueDatas": ids.into_iter().map(row).collect::<Vec<_>>() }))
            }
            "browse" if body["browseId"] == "VLPLviaje" => {
                let head = json!({ "musicResponsiveHeaderRenderer": { "title": runs("Viaje") } });
                let head = json!({ "sectionListRenderer": { "contents": [head] } });
                let shelf = json!({ "musicPlaylistShelfRenderer": { "contents": [line("p1"), line("p2"), end] } });
                Some(json!({ "contents": { "twoColumnBrowseResultsRenderer": {
                    "tabs": [{ "tabRenderer": { "content": head } }],
                    "secondaryContents": { "sectionListRenderer": { "contents": [shelf] } },
                }}}))
            }
            "browse" if body["continuation"] == "a b" => Some(
                json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [line("p3")] } }] }),
            ),
            // Una playlist privada.
            "browse" => Some(json!({ "responseContext": {} })),
            "player" => {
                let id = body["videoId"].as_str()?;
                if id.starts_with(['x', 'n']) {
                    return Some(json!({ "playabilityStatus": { "status": "ERROR", "reason": "Vídeo privado" } }));
                }
                let format = json!({
                    "itag": 140, "url": "https://a/aac", "contentLength": "3456789",
                    "initRange": { "start": "0", "end": "721" }, "indexRange": { "start": "722", "end": "1021" },
                });
                Some(json!({
                    "playabilityStatus": { "status": "OK" },
                    "videoDetails": { "title": "Charla", "author": "Alguien", "lengthSeconds": "600" },
                    "streamingData": { "adaptiveFormats": [format] },
                }))
            }
            _ => None,
        }
    }

    /// Todo lo que hay en unos enlaces, una fila por línea.
    fn all_of(client: &Client, links: &[Link]) -> Vec<String> {
        let mut request = Request::Links { links: links.into(), at: 0, token: None };
        let mut out = Vec::new();
        loop {
            let page = client.fetch(&request).unwrap();
            out.extend(page.items.iter().map(|item| match item {
                Item::Track(t) => format!("{} {} {:?}", t.title, t.artist, t.duration.map(|d| d.as_secs())),
                Item::Collection(c) => format!("# {}", c.title),
                Item::Heading(why) => format!("✗ {why}"),
                Item::Menu(_) => unreachable!(),
            }));
            let Some(more) = page.more else { return out };
            request = request.more(more);
        }
    }

    #[test]
    fn links_become_songs_in_their_order() {
        let (client, asked) = server(youtube);
        let song = |id: &str| Link::Song(id.into());
        let list = |id: &str| Link::List(id.into());
        let links = [
            song("c1"),
            song("video"),
            song("n1"),
            song("c2"),
            list("PLviaje"),
            song("x1"),
            list("LL"),
            list("RDmezcla"),
        ];
        assert_eq!(
            all_of(&client, &links),
            [
                "c1 Ella Some(61)",
                "Charla Alguien Some(600)",
                "✗ youtu.be/n1: Vídeo privado",
                "c2 Ella Some(61)",
                "# Viaje",
                "p1  None",
                "p2  None",
                "p3  None",
                "✗ youtu.be/x1: Vídeo privado",
                "✗ La playlist está vacía, es privada o no existe: LL",
                "cm1 Ella Some(61)",
                "cm2 Ella Some(61)",
            ]
        );
        // Solo se pregunta una a una por lo que YouTube Music no conoce.
        assert_eq!(asked.lock().unwrap().iter().filter(|endpoint| *endpoint == "player").count(), 3);
    }

    #[test]
    fn many_links_are_asked_together() {
        let (client, asked) = server(youtube);
        let links: Vec<Link> = (0..120).map(|n| Link::Song(format!("c{n}").into())).collect();
        assert_eq!(all_of(&client, &links).len(), 120);
        assert_eq!(asked.lock().unwrap().len(), 3);
        // Con una que no existe entre cincuenta, unas pocas más.
        let links: Vec<Link> =
            (0..50).map(|n| Link::Song(format!("{}{n}", if n == 17 { "n" } else { "c" }).into())).collect();
        assert_eq!(all_of(&client, &links).iter().filter(|row| row.starts_with('✗')).count(), 1);
        assert!(asked.lock().unwrap().len() < 20, "{:?}", asked.lock().unwrap());
    }

    /// Contra el servicio real: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita Internet"]
    fn live() {
        use crate::model::{CollectionKind, Item};
        let client = Client::default();
        let get = |r: Request| {
            let t = Instant::now();
            let page = client.fetch(&r).unwrap_or_else(|e| panic!("{r:?}: {e}"));
            println!("{:4} ms, {} filas: {r:?}", t.elapsed().as_millis(), page.items.len());
            assert!(!page.items.is_empty(), "{r:?}");
            page
        };
        let search = |filter| Request::Search { query: "rosalía".into(), filter };
        let songs = get(search(Filter::Songs));
        assert!(songs.items.iter().all(|i| matches!(i, Item::Track(t) if t.duration.is_some())));
        let next = get(search(Filter::Songs).more(songs.more.expect("hay más canciones")));
        assert_ne!(next.items[0], songs.items[0]);
        // Las parecidas a una canción, y después el inicio.
        let Item::Track(song) = &songs.items[0] else { panic!() };
        let like = Request::ForYou { seeds: Arc::new([song.clone()]), at: 0 };
        let group = get(like.clone());
        assert!(group.items.len() > 10 && group.items[1..].iter().all(|i| matches!(i, Item::Track(_))));
        group.items[..4].iter().for_each(|item| println!("{item:?}"));
        let home = get(like.more(group.more.expect("después va el inicio")));
        assert!(matches!(home.items[0], Item::Heading(_)));
        for (filter, kind) in [
            (Filter::Artists, CollectionKind::Artist),
            (Filter::Albums, CollectionKind::Album),
            (Filter::Playlists, CollectionKind::Playlist),
        ] {
            let page = get(search(filter));
            let Item::Collection(first) = &page.items[0] else { panic!("{:?}", page.items[0]) };
            assert_eq!(first.kind, kind);
            get(Request::Browse(first.id.clone()));
        }
        // Dos canciones y una playlist larga, por sus enlaces.
        let links = "https://youtu.be/fJ9rUzIMcZQ https://music.youtube.com/watch?v=dQw4w9WgXcQ \
                     https://www.youtube.com/playlist?list=PLcb1ZAWRDY7XtwMJ-Dw82WC0VgTDsRtBH";
        let links = crate::link::find(links).0.into_iter().map(|found| found.link).collect();
        let request = Request::Links { links, at: 0, token: None };
        let two = get(request.clone());
        assert!(two.items.len() == 2 && two.items.iter().all(|i| matches!(i, Item::Track(_))), "{two:?}");
        let list = get(request.more(two.more.expect("falta la playlist")));
        assert!(matches!(&list.items[0], Item::Collection(c) if !c.title.is_empty()));
        let rest = get(request.more(list.more.expect("es larga")));
        assert!(rest.items.len() > 50 && rest.items[0] != list.items[1]);
        get(Request::Suggest("rosal".into()));
        get(Request::home());
        get(Request::explore());
        assert_eq!(client.fetch(&Request::Browse("MPREb_noexiste".into())), Err(Error::NotFound));
    }
}
