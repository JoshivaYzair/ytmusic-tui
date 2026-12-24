use std::io::{self, Read};
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use ureq::http::Response;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::{Error, Filter, Page, Parts, Request, Stream, parse, playlist, stream};
use crate::model::Item;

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
        let (endpoint, body) = body(request, like, &version(SystemTime::now()));
        let limit = if matches!(request, Request::Suggest(_)) { HURRY } else { TIMEOUT };
        let value = self.post(endpoint, &body, &[("Origin", "https://music.youtube.com")], limit)?;
        if let Some(visitor) = value["responseContext"]["visitorData"].as_str() {
            let _ = self.visitor.set(visitor.into());
        }
        parse::page(&value)
    }

    /// Pregunta de dónde se puede leer el audio de una canción.
    pub fn stream(&self, video: &str) -> Result<Stream, Error> {
        let visitor = self.visitor.get().map_or("", String::as_str);
        let headers = [
            ("User-Agent", stream::USER_AGENT),
            ("X-Youtube-Client-Name", stream::CLIENT_ID),
            ("X-Youtube-Client-Version", stream::CLIENT_VERSION),
            ("X-Goog-Visitor-Id", visitor),
        ];
        let asked = Instant::now();
        let value = self.post("player", &stream::body(video, visitor), &headers, TIMEOUT)?;
        stream::parse(&value, asked)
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

fn body(request: &Request, like: Option<&str>, version: &str) -> (&'static str, Value) {
    let (endpoint, mut body) = match request {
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
        Request::Mine { .. } => unreachable!("lo atiende `account`"),
    };
    // `hl` decide el idioma de los textos que lee `parse`, y con qué palabras.
    body["context"] = json!({ "client": { "clientName": "WEB_REMIX", "clientVersion": version, "hl": "es" } });
    (endpoint, body)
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
        assert_eq!(body(&search.more("t".into()), None, "1").0, "search");
        assert_eq!(body(&search.more("t".into()).more("u".into()), None, "1").0, "search");
        assert_eq!(body(&Request::home().more("t".into()), None, "1").0, "browse");
    }

    /// Contra el servicio real: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita Internet"]
    fn live() {
        use crate::model::{CollectionKind, Item};
        use std::sync::Arc;
        use std::time::Instant;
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
        get(Request::Suggest("rosal".into()));
        get(Request::home());
        get(Request::explore());
        assert_eq!(client.fetch(&Request::Browse("MPREb_noexiste".into())), Err(Error::NotFound));
    }
}
