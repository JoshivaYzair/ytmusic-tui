//! La letra de lo que suena. Viene de LRCLIB (<https://lrclib.net>), un servicio abierto y gratis que no pide
//! cuenta. La de YouTube Music es de Premium, así que no se usa.
//!
//! LRCLIB da las letras en formato LRC: cada línea, con el momento en el que empieza.

use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde::Deserialize;
use ureq::Agent;

use crate::command::fold;
use crate::model::Track;
use crate::youtube::{Error, agent, error};

const SERVER: &str = "https://lrclib.net/api/";
/// LRCLIB pide saber qué programa pregunta.
const USER_AGENT: &str = concat!("ytmusic-tui/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(10);
/// Una letra ocupa unos 5 KB, y una búsqueda trae veinte.
const MAX_BODY: u64 = 4 * 1024 * 1024;
const MAX_LINES: usize = 2000;
const MAX_LINE: usize = 300;
/// Lo que puede variar la duración de una misma grabación, y la de otra versión cuyos tiempos se pueden ajustar.
const SAME: Duration = Duration::from_secs(3);
const CLOSE: Duration = Duration::from_secs(30);
/// Si la primera línea tarda más en llegar, antes hay una vacía.
const INTRO: u32 = 3000;

/// Una línea y el milisegundo en el que empieza. Vacía, no se canta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub at: u32,
    pub text: Box<str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lyrics {
    Timed {
        /// Por orden, y al menos una.
        lines: Vec<Line>,
        /// Lo que dura la versión de la que son los tiempos, si no es la que suena.
        other: Option<Duration>,
    },
    /// Sin tiempos: no se sabe por dónde va.
    Plain(Vec<Box<str>>),
    Instrumental,
    /// LRCLIB no la tiene.
    Missing,
}

impl Lyrics {
    /// La línea que se canta en un momento; `None`, antes de la primera.
    pub fn line_at(&self, at: i64) -> Option<usize> {
        let Self::Timed { lines, .. } = self else { return None };
        lines.partition_point(|line| i64::from(line.at) <= at).checked_sub(1)
    }
}

/// Las líneas que se cantan a la vez que `line`: algunas letras traen debajo de cada una cómo se lee o qué significa.
pub fn together(lines: &[Line], line: usize) -> Range<usize> {
    let at = lines[line].at;
    let start = lines[..line].iter().rposition(|other| other.at != at).map_or(0, |other| other + 1);
    let end = lines[line..].iter().position(|other| other.at != at).map_or(lines.len(), |len| line + len);
    start..end
}

/// La canción de la que se quiere la letra, y lo que dura.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub track: Arc<Track>,
    pub length: Option<Duration>,
}

#[derive(Debug)]
pub struct Reply {
    /// La de la canción.
    pub id: Box<str>,
    pub lyrics: Result<Lyrics, String>,
}

/// Busca lo que se le pide hasta que se cierra el canal. Solo importa lo último: lo demás ya no suena.
pub fn serve(client: &Client, jobs: &Receiver<Wanted>, reply: impl Fn(Reply) -> bool) {
    while let Ok(first) = jobs.recv() {
        let wanted = jobs.try_iter().last().unwrap_or(first);
        let lyrics = client.find(&wanted).map_err(|e| why(&e));
        if !reply(Reply { id: wanted.track.id.clone(), lyrics }) {
            return;
        }
    }
}

fn why(e: &Error) -> String {
    match e {
        Error::Connection(why) => format!("sin conexión con LRCLIB ({why})"),
        Error::Timeout => "LRCLIB tarda demasiado en responder".into(),
        Error::Status(429 | 503) => "LRCLIB está ocupado y pide esperar un poco".into(),
        Error::Status(code) => format!("LRCLIB respondió con el error {code}"),
        _ => "no se entiende la respuesta de LRCLIB".into(),
    }
}

pub struct Client {
    agent: Agent,
    server: String,
}

impl Default for Client {
    fn default() -> Self {
        Self::at(SERVER)
    }
}

/// Lo que se usa de cada resultado.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Found {
    track_name: Option<String>,
    artist_name: Option<String>,
    duration: Option<f64>,
    instrumental: bool,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

impl Client {
    /// Usa otra dirección en vez de la de LRCLIB. Es para las pruebas.
    pub fn at(server: &str) -> Self {
        Self { agent: agent(server.starts_with("https:")), server: server.into() }
    }

    /// Pregunta primero por la canción exacta y, si no hay letra con tiempos, por las que se llaman igual.
    pub fn find(&self, wanted: &Wanted) -> Result<Lyrics, Error> {
        let song = Song::of(&wanted.track);
        let mut all: Vec<Found> = Vec::new();
        if let Some(length) = wanted.length.filter(|length| (1..=3600).contains(&length.as_secs())) {
            let length = format!("{:.0}", length.as_secs_f64());
            let query = [("track_name", &*song.title), ("artist_name", &song.artist), ("duration", &length)];
            all.extend(self.get::<Found>("get", &query)?);
            if let Some(lyrics @ Lyrics::Timed { other: None, .. }) = choose(&all, &song, wanted.length) {
                return Ok(lyrics);
            }
        }
        let words = format!("{} {}", song.bare, song.first);
        let by_name = [("track_name", &*song.bare), ("artist_name", &song.first)];
        let mut tries = vec![&by_name[..]];
        // El nombre de un vídeo no siempre dice qué es el título y qué es el artista.
        let anywhere = [("q", &*words)];
        if song.is_video {
            tries.push(&anywhere);
        }
        for query in tries {
            match self.get::<Vec<Found>>("search", query) {
                Ok(found) => all.extend(found.into_iter().flatten()),
                // Con lo que ya se tiene basta.
                Err(_) if !all.is_empty() => {}
                Err(e) => return Err(e),
            }
            if let Some(lyrics) = choose(&all, &song, wanted.length) {
                return Ok(lyrics);
            }
        }
        Ok(Lyrics::Missing)
    }

    /// `None`: no lo tiene.
    fn get<T: for<'a> Deserialize<'a>>(&self, what: &str, query: &[(&str, &str)]) -> Result<Option<T>, Error> {
        let mut request = self
            .agent
            .get(format!("{}{what}", self.server))
            .config()
            .timeout_global(Some(TIMEOUT))
            .build()
            .header("User-Agent", USER_AGENT);
        for (name, value) in query {
            request = request.query(*name, *value);
        }
        let mut response = request.call().map_err(error)?;
        match response.status().as_u16() {
            200 => {}
            // También si no le vale lo que se pregunta, como un título que no tiene letras.
            400 | 404 => return Ok(None),
            code => return Err(Error::Status(code)),
        }
        let bytes = response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(error)?;
        serde_json::from_slice(&bytes).map(Some).map_err(|_| Error::Unexpected)
    }
}

/// Lo que se busca de una canción.
#[derive(Debug, PartialEq, Eq)]
struct Song {
    /// Sin lo que no es su nombre: quién colabora, «Official Video»…
    title: String,
    /// Tampoco lo que va entre paréntesis.
    bare: String,
    artist: String,
    /// Solo el primero.
    first: String,
    is_video: bool,
}

impl Song {
    fn of(track: &Track) -> Self {
        // Solo las canciones de verdad tienen álbum.
        let is_video = track.album.is_empty();
        let (mut title, mut artist) = (clean(&track.title), track.artist.to_string());
        if is_video {
            artist = channel(&artist);
            // «Artista - Canción».
            let dash = [" - ", " – ", " — "].iter().filter_map(|dash| title.split_once(dash)).next();
            if let Some((by, name)) = dash.filter(|(by, name)| !words(by).is_empty() && !words(name).is_empty()) {
                (artist, title) = (by.trim().into(), clean(name));
            }
        }
        let bare = without_brackets(&title, |_| true);
        let bare = if words(&bare).is_empty() { title.clone() } else { bare };
        Self { first: first(&artist).into(), title, bare, artist, is_video }
    }

    /// Si un resultado es esta canción, y si se llama igual entera.
    fn is(&self, found: &Found) -> Option<bool> {
        let (title, artist) = (found.track_name.as_deref()?, found.artist_name.as_deref()?);
        let title = clean(title);
        let same = words(&title) == words(&self.title);
        if !same && words(&without_brackets(&title, |_| true)) != words(&self.bare) {
            return None;
        }
        // Basta con que coincida uno de los artistas, entero.
        let (ours, theirs) = (words(&self.artist), words(artist));
        let has = |all: &[String], some: &str| {
            let some = words(some);
            !some.is_empty() && some.iter().all(|word| all.contains(word))
        };
        (has(&theirs, &self.first) || has(&ours, first(artist))).then_some(same)
    }
}

/// Elige la mejor de las que son esa canción. `None`: ninguna sirve.
fn choose(all: &[Found], song: &Song, length: Option<Duration>) -> Option<Lyrics> {
    let mut best: Option<((u8, bool, Duration), Lyrics)> = None;
    for found in all {
        let Some(same) = song.is(found) else { continue };
        let own = found.duration.and_then(|secs| Duration::try_from_secs_f64(secs).ok());
        let gap = length.zip(own).map_or(Duration::ZERO, |(a, b)| a.abs_diff(b));
        let lines = found.synced_lyrics.as_deref().map_or(Vec::new(), parse);
        let timed = !lines.is_empty() && gap <= CLOSE;
        let (rank, lyrics) = if timed {
            let other = own.filter(|_| gap > SAME);
            (if other.is_some() { 2 } else { 0 }, Lyrics::Timed { lines, other })
        } else if found.instrumental {
            (if gap <= SAME { 1 } else { 4 }, Lyrics::Instrumental)
        } else {
            let text = match &found.plain_lyrics {
                Some(text) => plain(text.lines()),
                None => plain(lines.iter().map(|line| &*line.text)),
            };
            if text.is_empty() {
                continue;
            }
            (3, Lyrics::Plain(text))
        };
        let rank = (rank, !same, gap);
        if best.as_ref().is_none_or(|(old, _)| rank < *old) {
            best = Some((rank, lyrics));
        }
    }
    best.map(|(_, lyrics)| lyrics)
}

/// Las palabras de un texto, sin acentos ni signos.
fn words(text: &str) -> Vec<String> {
    let text = fold(text).replace('\'', "");
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(String::from).collect()
}

/// El primero de los artistas de «A, B y C».
fn first(artists: &str) -> &str {
    const BETWEEN: [&str; 12] = [", ", " y ", " & ", " e ", " x ", " X ", " feat", " ft", " Feat", " Ft", ";", " and "];
    let end = BETWEEN.iter().filter_map(|between| artists.find(between)).filter(|at| *at > 0).min();
    artists[..end.unwrap_or(artists.len())].trim()
}

/// El artista de un canal: «QueenVEVO», «Queen Official», «Queen - Topic».
fn channel(name: &str) -> String {
    let mut name = name.trim();
    for end in ["VEVO", "- Topic", "Official", "Oficial", "Channel", "Music", "TV"] {
        let cut = name.strip_suffix(end).map(str::trim_end).filter(|rest| !rest.is_empty());
        name = cut.unwrap_or(name);
    }
    name.into()
}

/// Un título sin lo que no es su nombre.
fn clean(title: &str) -> String {
    let mut title = without_brackets(title, is_extra);
    for dash in [" - ", " | "] {
        if let Some((name, _)) = title.rsplit_once(dash).filter(|(_, extra)| is_extra(extra)) {
            title.truncate(name.len());
        }
    }
    // Mide lo mismo que el título: se puede cortar uno por donde diga el otro.
    let lower = title.to_ascii_lowercase();
    let with = [" feat. ", " feat ", " ft. ", " ft ", " featuring "];
    if let Some(at) = with.iter().filter_map(|with| lower.find(with)).min() {
        title.truncate(at);
    }
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Quita los paréntesis y los corchetes de los que `out` diga que sobran.
fn without_brackets(text: &str, out: impl Fn(&str) -> bool) -> String {
    let (mut all, mut rest) = (String::new(), text);
    while let Some(start) = rest.find(['(', '[']) {
        let close = if rest[start..].starts_with('(') { ')' } else { ']' };
        let Some(len) = rest[start..].find(close) else { break };
        let end = start + len + 1;
        all.push_str(if out(&rest[start + 1..end - 1]) { &rest[..start] } else { &rest[..end] });
        rest = &rest[end..];
    }
    all.push_str(rest);
    all.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Si lo que va entre paréntesis, o detrás de un guion, no cambia qué grabación es.
fn is_extra(text: &str) -> bool {
    const ANYWHERE: [&str; 27] = [
        "feat",
        "ft",
        "featuring",
        "official",
        "oficial",
        "video",
        "videoclip",
        "audio",
        "lyric",
        "lyrics",
        "letra",
        "letras",
        "visualizer",
        "visualiser",
        "remaster",
        "remastered",
        "remasterizado",
        "remasterizada",
        "hd",
        "hq",
        "4k",
        "mv",
        "explicit",
        "clip",
        "prod",
        "subtitulado",
        "subtitulada",
    ];
    const FIRST: [&str; 3] = ["with", "con", "from"];
    let words = words(text);
    words.first().is_some_and(|word| FIRST.contains(&&**word)) || words.iter().any(|word| ANYWHERE.contains(&&**word))
}

/// Un texto sin tiempos, sin huecos de más.
fn plain<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<Box<str>> {
    let mut all: Vec<Box<str>> = Vec::new();
    for line in lines.take(MAX_LINES) {
        let line = tidy(line);
        if !line.is_empty() || all.last().is_some_and(|last| !last.is_empty()) {
            all.push(line);
        }
    }
    while all.last().is_some_and(|last| last.is_empty()) {
        all.pop();
    }
    all
}

/// Lee una letra en formato LRC. Vacía: no tiene tiempos que sirvan.
fn parse(text: &str) -> Vec<Line> {
    let mut all: Vec<Line> = Vec::new();
    // Positivo, la letra va antes.
    let mut offset = 0;
    for line in text.lines().take(MAX_LINES) {
        let mut rest = line.trim();
        let start = all.len();
        // Una línea que se repite puede llevar varios tiempos.
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            if let Some(at) = time(tag) {
                all.push(Line { at, text: "".into() });
            } else if all.len() > start {
                // Detrás del tiempo es parte de la letra: «[Coro]».
                break;
            } else if let Some(ms) = tag.strip_prefix("offset:") {
                offset = ms.trim().parse().unwrap_or(0);
            }
            rest = after.trim_start();
        }
        if all.len() > start {
            let text = tidy(&without_marks(rest));
            all[start..].iter_mut().for_each(|line| line.text.clone_from(&text));
        }
    }
    all.iter_mut().for_each(|line| line.at = line.at.saturating_add_signed(-i32::clamp(offset, -60_000, 60_000)));
    all.sort_by_key(|line| line.at);
    // De varias vacías seguidas basta la primera.
    all.dedup_by(|line, before| line.text.is_empty() && before.text.is_empty());
    let moves = all.first().zip(all.last()).is_some_and(|(first, last)| first.at < last.at);
    if !moves || all.iter().all(|line| line.text.is_empty()) {
        return Vec::new();
    }
    if all[0].at > INTRO && !all[0].text.is_empty() {
        all.insert(0, Line { at: 0, text: "".into() });
    }
    all.shrink_to_fit();
    all
}

/// `01:23.45`, en milisegundos.
fn time(tag: &str) -> Option<u32> {
    let (minutes, rest) = tag.trim().split_once(':')?;
    let (seconds, part) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    let number = |text: &str| text.parse::<u32>().ok().filter(|_| text.len() < 4 && !text.starts_with('+'));
    let part = match part.len() {
        0 => 0,
        len @ 1..=3 => number(part)? * 10_u32.pow(3 - len as u32),
        _ => number(part.get(..3)?)?,
    };
    Some((number(minutes)? * 60 + number(seconds).filter(|n| *n < 60)?) * 1000 + part)
}

/// Quita los tiempos de cada palabra: `<01:23.45>`.
fn without_marks(text: &str) -> String {
    let (mut all, mut rest) = (String::new(), text);
    while let Some(start) = rest.find('<') {
        let end = rest[start..].find('>').map(|len| start + len);
        match end.filter(|end| time(&rest[start + 1..*end]).is_some()) {
            Some(end) => {
                all.push_str(&rest[..start]);
                rest = &rest[end + 1..];
            }
            None => {
                all.push_str(&rest[..=start]);
                rest = &rest[start + 1..];
            }
        }
    }
    all.push_str(rest);
    all
}

/// Una línea que se puede escribir en la terminal.
fn tidy(line: &str) -> Box<str> {
    let line: String = line.chars().take(MAX_LINE).map(|c| if c.is_control() { ' ' } else { c }).collect();
    line.split_whitespace().collect::<Vec<_>>().join(" ").into()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::channel;
    use std::thread;

    use super::*;

    fn track(title: &str, artist: &str, album: &str) -> Track {
        Track { id: "x".into(), title: title.into(), artist: artist.into(), album: album.into(), duration: None }
    }

    fn lines(all: &[(u32, &str)]) -> Vec<Line> {
        all.iter().map(|(at, text)| Line { at: *at, text: (*text).into() }).collect()
    }

    #[test]
    fn a_lyric_with_times_is_read_in_order() {
        let text = "[ar:Nadie]\n[00:12.00]Sube la marea\n[00:15.5] <00:15.50>Baja <00:16.10>la luna\n\n\
                    [00:20.125][00:40.00]Otra vez\n[00:25.00]\n[00:26.00]\nsin tiempo\n[01:02:50][Coro] a < b";
        let expected = lines(&[
            (0, ""),
            (12_000, "Sube la marea"),
            (15_500, "Baja la luna"),
            (20_125, "Otra vez"),
            (25_000, ""),
            (40_000, "Otra vez"),
            (62_500, "[Coro] a < b"),
        ]);
        assert_eq!(parse(text), expected);
        let lyrics = Lyrics::Timed { lines: expected, other: None };
        let at = |ms| lyrics.line_at(ms);
        assert_eq!([at(-5), at(0), at(11_999), at(12_000), at(90_000)], [None, Some(0), Some(0), Some(1), Some(6)]);
    }

    #[test]
    fn the_offset_moves_every_line() {
        assert_eq!(parse("[offset:+500]\n[00:01.00]a\n[00:02.00]b"), lines(&[(500, "a"), (1500, "b")]));
        assert_eq!(parse("[00:01.00]a\n[00:02.00]b\n[offset:-250]"), lines(&[(1250, "a"), (2250, "b")]));
        assert_eq!(parse("[offset:5000]\n[00:01.00]a\n[00:07.00]b"), lines(&[(0, "a"), (2000, "b")]));
    }

    #[test]
    fn times_that_say_nothing_are_not_times() {
        for text in
            ["", "sin tiempos", "[00:00.00]a\n[00:00.00]b", "[00:01.00]\n[00:02.00]", "[1:2:3:4]x", "[99:99.1]x"]
        {
            assert_eq!(parse(text), [], "{text:?}");
        }
        assert_eq!(
            ["1:02", "01:02.3", "01:02.34", "01:02.345", "01:02.34567"].map(time),
            [Some(62_000), Some(62_300), Some(62_340), Some(62_345), Some(62_345)]
        );
        assert_eq!(["", ":", "ar:x", "-1:02", "01:+2", "1:60", "01:02.x"].map(time), [None; 7]);
    }

    #[test]
    fn a_title_is_searched_without_what_is_not_its_name() {
        for (title, clean, bare) in [
            ("Luz (feat. Ana)", "Luz", "Luz"),
            ("Luz [Official Video] (HD)", "Luz", "Luz"),
            ("Luz - Remastered 2011", "Luz", "Luz"),
            ("Luz | Video Oficial", "Luz", "Luz"),
            ("Luz ft. Ana", "Luz", "Luz"),
            ("Luz (En vivo)", "Luz (En vivo)", "Luz"),
            ("(Casi) Luz", "(Casi) Luz", "Luz"),
            ("(Luz)", "(Luz)", "(Luz)"),
            ("Año (con Ana) nuevo", "Año nuevo", "Año nuevo"),
            ("Luz (sin cerrar", "Luz (sin cerrar", "Luz (sin cerrar"),
            ("Ñandú Ft. Ana", "Ñandú", "Ñandú"),
        ] {
            let song = Song::of(&track(title, "Nadie", "Un álbum"));
            assert_eq!((&*song.title, &*song.bare), (clean, bare), "{title}");
        }
        let video = |title, artist| {
            let song = Song::of(&track(title, artist, ""));
            (song.artist, song.title)
        };
        let expected = |artist: &str, title: &str| (artist.to_owned(), title.to_owned());
        assert_eq!(video("Nadie - Luz (Official Video)", "NadieVEVO"), expected("Nadie", "Luz"));
        assert_eq!(video("Luz (Letra)", "Nadie Official"), expected("Nadie", "Luz"));
        assert_eq!(video("Luz", "VEVO"), expected("VEVO", "Luz"));
        assert_eq!(["Ana, Luis y Eva", "Ana y Luis", "Ana feat. Eva", "Ana"].map(first), ["Ana"; 4]);
    }

    /// Un servidor que contesta a cada petición lo que diga `answer`, y la apunta.
    fn server(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> (Client, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::at(&format!("http://{}/api/", listener.local_addr().unwrap()));
        let (log, asked) = channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let head = BufReader::new(&stream).lines().map(Result::unwrap).take_while(|line| !line.is_empty());
                let head: Vec<String> = head.collect();
                let path = head[0].split(' ').nth(1).unwrap().to_owned();
                let agent = head.iter().find(|line| line.to_lowercase().starts_with("user-agent:")).unwrap();
                assert!(agent.ends_with(concat!("ytmusic-tui/", env!("CARGO_PKG_VERSION"))), "{agent}");
                let (code, body) = answer(&path);
                let head = format!("HTTP/1.1 {code} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                stream.write_all((head + &body).as_bytes()).unwrap();
                if log.send(path).is_err() {
                    return;
                }
            }
        });
        (client, asked)
    }

    const TIMED: &str = r#"{ "id": 7, "trackName": "Luz", "artistName": "Ana", "albumName": null, "duration": 214.0,
        "instrumental": false, "plainLyrics": "a", "syncedLyrics": "[00:01.00]a\n[00:02.00]b", "lyricsfile": "x" }"#;

    #[test]
    fn lrclib_is_asked_for_the_song_and_then_for_its_name() {
        let wanted = |title, album| {
            let track = Arc::new(track(title, "Ana y Luis", album));
            Wanted { track, length: Some(Duration::from_secs(214)) }
        };
        let timed = Ok(Lyrics::Timed { lines: lines(&[(1000, "a"), (2000, "b")]), other: None });
        // La exacta basta.
        let (client, asked) = server(|_| (200, TIMED.into()));
        assert_eq!(client.find(&wanted("Luz (feat. Eva)", "Un álbum")), timed);
        let exact = "/api/get?track_name=Luz&artist_name=Ana%20y%20Luis&duration=214";
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [exact]);
        // Si no, las que se llaman igual; en un vídeo, además, en cualquier orden.
        let (client, asked) = server(|path| match path {
            path if path.contains("q=") => (200, format!("[{TIMED}]")),
            path if path.contains("search") => (200, "[]".into()),
            _ => (404, "{}".into()),
        });
        assert_eq!(client.find(&wanted("Luz", "Un álbum")), Ok(Lyrics::Missing));
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [exact, "/api/search?track_name=Luz&artist_name=Ana"]);
        assert_eq!(client.find(&wanted("Luz (Video Oficial)", "")), timed);
        assert_eq!(asked.try_iter().last().unwrap(), "/api/search?q=Luz%20Ana");
        // Lo que falla se explica.
        for (code, body, expected) in
            [(503, "", "pide esperar"), (500, "", "error 500"), (200, "<html>", "no se entiende")]
        {
            let (client, _asked) = server(move |_| (code, body.into()));
            let error = client.find(&wanted("Luz", "")).unwrap_err();
            assert!(why(&error).contains(expected), "{error:?}");
        }
        let nobody = Client::at("http://127.0.0.1:1/api/");
        assert!(why(&nobody.find(&wanted("Luz", "")).unwrap_err()).contains("sin conexión con LRCLIB"));
    }

    #[test]
    fn only_the_last_song_asked_for_matters() {
        let (client, asked) = server(|_| (200, TIMED.into()));
        let (jobs, inbox) = channel();
        for id in ["a", "b", "c"] {
            let track = Track { id: id.into(), ..track("Luz", "Ana", "Un álbum") };
            jobs.send(Wanted { track: track.into(), length: Some(Duration::from_secs(214)) }).unwrap();
        }
        drop(jobs);
        let (news, replies) = channel();
        serve(&client, &inbox, |reply| news.send((reply.id, reply.lyrics.is_ok())).is_ok());
        assert_eq!(replies.try_iter().collect::<Vec<_>>(), [("c".into(), true)]);
        assert_eq!(asked.try_iter().count(), 1);
    }

    fn found(title: &str, artist: &str, secs: f64, synced: Option<&str>, plain: Option<&str>) -> Found {
        Found {
            track_name: Some(title.into()),
            artist_name: Some(artist.into()),
            duration: Some(secs),
            instrumental: synced.is_none() && plain.is_none(),
            synced_lyrics: synced.map(Into::into),
            plain_lyrics: plain.map(Into::into),
        }
    }

    #[test]
    fn the_best_result_is_the_one_that_can_follow_this_recording() {
        let song = Song::of(&track("Luz (En vivo)", "Ana y Luis", "Un álbum"));
        let pick = |all: &[Found]| choose(all, &song, Some(Duration::from_secs(200)));
        let timed = Some("[00:01.00]a\n[00:02.00]b");
        let a_b = lines(&[(1000, "a"), (2000, "b")]);
        // Ni otra canción ni otro artista.
        assert_eq!(pick(&[found("Luz de gas", "Ana", 200.0, timed, None)]), None);
        assert_eq!(pick(&[found("Luz", "Eva", 200.0, timed, None)]), None);
        let mut all = vec![found("Luz", "Ana", 260.0, timed, Some("a\n\n\nb\n"))];
        // Muy distinta: vale el texto, pero no los tiempos.
        assert_eq!(pick(&all), Some(Lyrics::Plain(vec!["a".into(), "".into(), "b".into()])));
        all.push(found("Luz", "Ana & Luis", 210.0, timed, None));
        let other = Some(Duration::from_secs(210));
        assert_eq!(pick(&all), Some(Lyrics::Timed { lines: a_b.clone(), other }));
        all.push(found("LUZ [en vivo]", "Luis, Ana", 202.0, None, None));
        assert_eq!(pick(&all), Some(Lyrics::Instrumental));
        all.push(found("Luz", "ana", 201.5, timed, None));
        assert_eq!(pick(&all), Some(Lyrics::Timed { lines: a_b, other: None }));
    }

    /// Contra los servicios reales, con lo que YouTube Music da: `cargo test -- --ignored --nocapture`.
    #[test]
    #[ignore = "necesita Internet"]
    fn live() {
        use crate::model::Item;
        use crate::youtube::{self, Filter, Request};
        let (youtube, client) = (youtube::Client::default(), Client::default());
        let tracks = |request| {
            let items = youtube.fetch(&request).unwrap().items.into_iter();
            items.filter_map(|item| if let Item::Track(track) = item { Some(track) } else { None }).collect::<Vec<_>>()
        };
        let mut all = Vec::new();
        for query in [
            "rosalia despecha",
            "bohemian rhapsody queen",
            "de musica ligera soda stereo",
            "idol yoasobi",
            "ella baila sola peso pluma",
            "eres cafe tacvba",
        ] {
            all.extend(tracks(Request::Search { query: query.into(), filter: Filter::Songs }).into_iter().take(1));
        }
        // Entre las recomendadas hay vídeos: su título y su artista no vienen tan limpios.
        let videos = Request::ForYou { seeds: all.clone().into(), at: 0 };
        all.extend(tracks(videos).into_iter().filter(|track| track.album.is_empty()).take(10));
        let mut following = 0;
        for track in &all {
            let lyrics = client.find(&Wanted { length: track.duration, track: track.clone() }).unwrap();
            let what = match &lyrics {
                Lyrics::Timed { lines, other } => {
                    following += 1;
                    format!("{} líneas, la primera a los {} ms, de otra: {other:?}", lines.len(), lines[0].at)
                }
                Lyrics::Plain(lines) => format!("{} líneas sin tiempos", lines.len()),
                other => format!("{other:?}"),
            };
            println!("{} | {} | {} | {:?}: {what}", track.title, track.artist, track.album, track.duration);
        }
        assert!(following * 2 > all.len(), "{following} de {}", all.len());
    }
}
