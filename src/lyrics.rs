//! La letra de lo que suena. Viene de LRCLIB (<https://lrclib.net>), un servicio abierto y gratis que no pide
//! cuenta. La de YouTube Music es de Premium, así que no se usa.
//!
//! LRCLIB da las letras en formato LRC: cada línea, con el momento en el que empieza. Muchas las tiene también en
//! Lyricsfile (<https://github.com/tranxuanthang/lyricsfile>), con el momento de cada palabra.

use std::ops::Range;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use serde::Deserialize;
use unicode_width::UnicodeWidthChar;
use ureq::Agent;

use crate::command::fold;
use crate::model::Track;
use crate::youtube::{Error, agent, error};

const SERVER: &str = "https://lrclib.net/api/";
/// LRCLIB pide saber qué programa pregunta.
const USER_AGENT: &str = concat!("ytmusic-tui/", env!("CARGO_PKG_VERSION"));
const TIMEOUT: Duration = Duration::from_secs(10);
/// Una letra con el tiempo de cada palabra ocupa unos 40 KB, y una búsqueda trae veinte.
const MAX_BODY: u64 = 4 * 1024 * 1024;
const MAX_LINES: usize = 2000;
const MAX_LINE: usize = 300;
/// Lo que puede variar la duración de una misma grabación, y la de otra versión cuyos tiempos se pueden ajustar.
const SAME: Duration = Duration::from_secs(3);
const CLOSE: Duration = Duration::from_secs(30);
/// Para cada palabra hace falta más precisión: con más diferencia puede no ser la misma.
const EXACT: Duration = Duration::from_secs(2);
/// Si la primera línea tarda más en llegar, antes hay una vacía.
const INTRO: u32 = 3000;

/// Una palabra, o una sílaba: el milisegundo en el que empieza y el byte de la línea en el que acaba.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub at: u32,
    pub end: u16,
}

/// Una línea y el milisegundo en el que empieza. Vacía, no se canta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub at: u32,
    pub text: Box<str>,
    /// Por orden. Sin ninguna, solo se sabe cuándo empieza la línea.
    pub words: Box<[Word]>,
}

impl Line {
    pub fn new(at: u32, text: &str) -> Self {
        Self { at, text: text.into(), words: Box::default() }
    }

    /// Los bytes de la palabra que se canta en un momento; ninguno, antes de la primera.
    pub fn word_at(&self, at: i64) -> Range<usize> {
        let sung = self.words.partition_point(|word| i64::from(word.at) <= at);
        let Some(end) = sung.checked_sub(1).map(|last| usize::from(self.words[last].end)) else { return 0..0 };
        let before = sung.checked_sub(2).map_or(0, |before| usize::from(self.words[before].end));
        let space = self.text[before..end].len() - self.text[before..end].trim_start().len();
        before + space..end
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lyrics {
    Timed {
        /// Por orden, y al menos una.
        lines: Vec<Line>,
        /// Lo que dura la versión de la que son los tiempos, si no es la que suena.
        other: Option<Duration>,
        /// Los tiempos de las palabras son de verdad, y no calculados a partir de los de las líneas.
        exact: bool,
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
    has_word_sync: bool,
    lyricsfile: Option<String>,
}

impl Client {
    /// Usa otra dirección en vez de la de LRCLIB. Es para las pruebas.
    pub fn at(server: &str) -> Self {
        Self { agent: agent(server.starts_with("https:")), server: server.into() }
    }

    /// Pregunta primero por la canción exacta y, si no trae el tiempo de cada palabra, por las que se llaman igual.
    pub fn find(&self, wanted: &Wanted) -> Result<Lyrics, Error> {
        let song = Song::of(&wanted.track);
        let mut all: Vec<Found> = Vec::new();
        if let Some(length) = wanted.length.filter(|length| (1..=3600).contains(&length.as_secs())) {
            let length = format!("{:.0}", length.as_secs_f64());
            let query = [("track_name", &*song.title), ("artist_name", &song.artist), ("duration", &length)];
            all.extend(self.get::<Found>("get", &query)?);
            if let Some(lyrics @ Lyrics::Timed { exact: true, .. }) = choose(&all, &song, wanted.length) {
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
        let by_word = || found.lyricsfile.as_deref().filter(|_| found.has_word_sync && gap <= EXACT).and_then(words_of);
        let (rank, lyrics) = if let Some(lines) = by_word() {
            (0, Lyrics::Timed { lines, other: None, exact: true })
        } else {
            let mut lines = found.synced_lyrics.as_deref().map_or(Vec::new(), parse);
            if !lines.is_empty() && gap <= CLOSE {
                guess(&mut lines);
                let other = own.filter(|_| gap > SAME);
                (if other.is_some() { 3 } else { 1 }, Lyrics::Timed { lines, other, exact: false })
            } else if found.instrumental {
                (if gap <= SAME { 2 } else { 5 }, Lyrics::Instrumental)
            } else {
                let text = match &found.plain_lyrics {
                    Some(text) => plain(text.lines()),
                    None => plain(lines.iter().map(|line| &*line.text)),
                };
                if text.is_empty() {
                    continue;
                }
                (4, Lyrics::Plain(text))
            }
        };
        // Una que se llama distinto puede ser otra grabación: que traiga las palabras no basta.
        let rank = (if rank == 0 && !same { 1 } else { rank }, !same, gap);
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
                all.push(Line::new(at, ""));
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
        all.insert(0, Line::new(0, ""));
    }
    all.shrink_to_fit();
    all
}

/// Calcula cuándo empieza cada palabra repartiendo el tiempo de su línea según las letras que tiene. Con quince
/// canciones de las que se sabía, la mitad de las palabras quedó a menos de un cuarto de segundo de su sitio.
fn guess(lines: &mut [Line]) {
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).count().max(1) as u64;
    // Lo que queda hasta la línea siguiente, que no es siempre lo que se tarda en cantarla.
    let rooms: Vec<Option<u64>> = (0..lines.len())
        .map(|i| lines.get(together(lines, i).end).map(|next| u64::from(next.at - lines[i].at)))
        .collect();
    // A lo que se canta cuando se canta seguido, en microsegundos por letra.
    let known = lines.iter().zip(&rooms).filter(|(line, _)| !line.text.is_empty());
    let mut paces: Vec<u64> = known.filter_map(|(line, room)| Some((*room)? * 1000 / letters(&line.text))).collect();
    paces.sort_unstable();
    let Some(&pace) = paces.get(paces.len() / 4) else { return };
    for (line, room) in lines.iter_mut().zip(rooms) {
        let all = letters(&line.text);
        let long = all * pace / 1000;
        let long = room.map_or(long, |room| long.min(room * 85 / 100));
        let (mut words, mut sung, mut start) = (Vec::new(), 0, 0);
        for word in wordings(&line.text) {
            let end = start + word.len();
            words.push(Word { at: line.at + (long * sung / all) as u32, end: end as u16 });
            sung += word.chars().filter(|c| c.is_alphanumeric()).count() as u64;
            start = end;
        }
        line.words = words.into();
    }
}

/// Parte una línea en palabras, cada una con el espacio que lleva delante. Donde no se separan, como en japonés,
/// cada letra cuenta como una.
fn wordings(line: &str) -> impl Iterator<Item = &str> {
    let mut rest = line;
    std::iter::from_fn(move || {
        let start = rest.len() - rest.trim_start().len();
        let first = rest[start..].chars().next()?;
        let wide = |c: char| c.is_alphanumeric() && c.width() == Some(2);
        let ends =
            |(i, c): &(usize, char)| c.is_whitespace() || *i > 0 && (wide(*c) || wide(first) && c.is_alphanumeric());
        let len = rest[start..].char_indices().find(ends).map_or(rest.len() - start, |(i, _)| i);
        let (word, after) = rest.split_at(start + len);
        rest = after;
        Some(word)
    })
}

/// Lee las líneas de un Lyricsfile, con sus palabras. Es YAML, pero LRCLIB lo escribe siempre de la misma forma, y no
/// se entiende ninguna otra: el formato es un borrador que puede cambiar. `None`: se usa el LRC.
fn words_of(file: &str) -> Option<Vec<Line>> {
    #[derive(Default)]
    struct Part {
        text: String,
        start: Option<u32>,
        end: Option<u32>,
    }
    let mut rows = file.lines().map(str::trim_end).filter(|row| !row.is_empty());
    if !matches!(rows.next()?, "version: '1.0'" | "version: \"1.0\"") {
        return None;
    }
    let mut all: Vec<(Part, Vec<Part>)> = Vec::new();
    // La columna de las claves de una línea; las de sus palabras van más adentro.
    let mut edge = None;
    for row in rows.skip_while(|row| *row != "lines:").skip(1) {
        let field = row.trim_start();
        let (is_new, field) = field.strip_prefix("- ").map_or((false, field), |field| (true, field));
        let column = row.len() - field.len();
        if column == 0 {
            break;
        }
        let is_line = column == *edge.get_or_insert(column);
        if is_new && is_line {
            if all.len() == MAX_LINES {
                break;
            }
            all.push(Default::default());
        } else if is_new {
            all.last_mut()?.1.push(Part::default());
        }
        let (line, words) = all.last_mut()?;
        let part = if is_line { line } else { words.last_mut()? };
        let (key, value) = field.split_once(':')?;
        match key {
            "text" => part.text = scalar(value.trim())?,
            "start_ms" => part.start = Some(value.trim().parse().ok()?),
            "end_ms" => part.end = value.trim().parse().ok(),
            "words" if is_line && matches!(value.trim(), "" | "[]") => {}
            _ => return None,
        }
    }
    let mut lines = Vec::with_capacity(all.len() + 1);
    all.sort_by_key(|(line, _)| line.start);
    let mut ended = Some(0);
    for (line, parts) in all {
        let at = line.start?;
        // Donde se deja de cantar un rato va una vacía.
        if let Some(end) = ended.filter(|end| at.saturating_sub(*end) > INTRO) {
            lines.push(Line::new(end, ""));
        }
        let (mut text, mut words, mut last) = (String::new(), Vec::new(), at);
        for part in &parts {
            for c in part.text.chars() {
                if !c.is_whitespace() && !c.is_control() {
                    text.push(c);
                } else if !text.is_empty() && !text.ends_with(' ') {
                    text.push(' ');
                }
            }
            last = last.max(part.start?);
            let end = text.trim_end().len();
            if words.last().map_or(0, |word: &Word| usize::from(word.end)) < end {
                words.push(Word { at: last, end: u16::try_from(end).ok()? });
            }
        }
        text.truncate(text.trim_end().len());
        let whole = tidy(&line.text);
        // Si no dicen lo mismo, manda la línea.
        let agree = text.split_whitespace().eq(whole.split_whitespace());
        let words = if agree { words.into() } else { Box::default() };
        ended = line.end.map(|end| end.max(last));
        lines.push(Line { at, text: whole, words });
    }
    let sings = lines.iter().any(|line| !line.words.is_empty());
    if let Some(end) = ended.filter(|_| sings) {
        lines.push(Line::new(end, ""));
    }
    lines.shrink_to_fit();
    sings.then_some(lines)
}

/// Un texto de YAML, de los que caben en una fila.
fn scalar(text: &str) -> Option<String> {
    match text.chars().next() {
        None => Some(String::new()),
        Some('\'') => Some(text.strip_prefix('\'')?.strip_suffix('\'')?.replace("''", "'")),
        Some('"') => serde_json::from_str(text).ok(),
        Some('|' | '>' | '&' | '*' | '!' | '{' | '[' | '%' | '@' | '`' | '#') => None,
        Some(_) => Some(text.into()),
    }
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
        all.iter().map(|(at, text)| Line::new(*at, text)).collect()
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
        let lyrics = Lyrics::Timed { lines: expected, other: None, exact: true };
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

    /// Lo que se espera de unas líneas sin el tiempo de cada palabra.
    fn guessed(all: &[(u32, &str)], other: Option<Duration>) -> Lyrics {
        let mut lines = lines(all);
        guess(&mut lines);
        Lyrics::Timed { lines, other, exact: false }
    }

    const TIMED: &str = r#"{ "id": 7, "trackName": "Luz", "artistName": "Ana", "albumName": null, "duration": 214.0,
        "instrumental": false, "plainLyrics": "a", "syncedLyrics": "[00:01.00]a\n[00:02.00]b", "lyricsfile": "x" }"#;

    #[test]
    fn lrclib_is_asked_for_the_song_and_then_for_its_name() {
        let wanted = |title, album| {
            let track = Arc::new(track(title, "Ana y Luis", album));
            Wanted { track, length: Some(Duration::from_secs(214)) }
        };
        let timed = Ok(guessed(&[(1000, "a"), (2000, "b")], None));
        // Con el tiempo de cada palabra, la exacta basta.
        let by_word = TIMED.replace("\"x\"", &format!("{}, \"hasWordSync\": true", serde_json::json!(WORDS)));
        let (client, asked) = server(move |_| (200, by_word.clone()));
        let found = client.find(&wanted("Luz (feat. Eva)", "Un álbum")).unwrap();
        assert!(matches!(found, Lyrics::Timed { exact: true, other: None, .. }), "{found:?}");
        let exact = "/api/get?track_name=Luz&artist_name=Ana%20y%20Luis&duration=214";
        let by_name = "/api/search?track_name=Luz&artist_name=Ana";
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [exact]);
        // Sin él, se mira si otra lo trae, y si no se puede vale la que hay.
        let (client, asked) =
            server(|path| if path.contains("search") { (500, "".into()) } else { (200, TIMED.into()) });
        assert_eq!(client.find(&wanted("Luz", "Un álbum")), timed);
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [exact, by_name]);
        // Si no, las que se llaman igual; en un vídeo, además, en cualquier orden.
        let (client, asked) = server(|path| match path {
            path if path.contains("q=") => (200, format!("[{TIMED}]")),
            path if path.contains("search") => (200, "[]".into()),
            _ => (404, "{}".into()),
        });
        assert_eq!(client.find(&wanted("Luz", "Un álbum")), Ok(Lyrics::Missing));
        assert_eq!(asked.try_iter().collect::<Vec<_>>(), [exact, by_name]);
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
        // La exacta y, como no trae las palabras, las que se llaman igual.
        assert_eq!(asked.try_iter().count(), 2);
    }

    fn found(title: &str, artist: &str, secs: f64, synced: Option<&str>, plain: Option<&str>) -> Found {
        Found {
            track_name: Some(title.into()),
            artist_name: Some(artist.into()),
            duration: Some(secs),
            instrumental: synced.is_none() && plain.is_none(),
            synced_lyrics: synced.map(Into::into),
            plain_lyrics: plain.map(Into::into),
            has_word_sync: false,
            lyricsfile: None,
        }
    }

    #[test]
    fn the_best_result_is_the_one_that_can_follow_this_recording() {
        let song = Song::of(&track("Luz (En vivo)", "Ana y Luis", "Un álbum"));
        let pick = |all: &[Found]| choose(all, &song, Some(Duration::from_secs(200)));
        let timed = Some("[00:01.00]a\n[00:02.00]b");
        let a_b = [(1000, "a"), (2000, "b")];
        // Ni otra canción ni otro artista.
        assert_eq!(pick(&[found("Luz de gas", "Ana", 200.0, timed, None)]), None);
        assert_eq!(pick(&[found("Luz", "Eva", 200.0, timed, None)]), None);
        let mut all = vec![found("Luz", "Ana", 260.0, timed, Some("a\n\n\nb\n"))];
        // Muy distinta: vale el texto, pero no los tiempos.
        assert_eq!(pick(&all), Some(Lyrics::Plain(vec!["a".into(), "".into(), "b".into()])));
        all.push(found("Luz", "Ana & Luis", 210.0, timed, None));
        let other = Some(Duration::from_secs(210));
        assert_eq!(pick(&all), Some(guessed(&a_b, other)));
        all.push(found("LUZ [en vivo]", "Luis, Ana", 202.0, None, None));
        assert_eq!(pick(&all), Some(Lyrics::Instrumental));
        all.push(found("Luz", "ana", 201.5, timed, None));
        assert_eq!(pick(&all), Some(guessed(&a_b, None)));
        // Las palabras solo valen si es la misma grabación.
        let by_word = |title, secs| {
            let file = Some(WORDS.to_string());
            Found { has_word_sync: true, lyricsfile: file, ..found(title, "Ana", secs, timed, None) }
        };
        all.extend([by_word("Luz (En vivo)", 203.0), by_word("Luz", 200.0)]);
        assert!(matches!(pick(&all), Some(Lyrics::Timed { exact: false, .. })));
        all.push(by_word("Luz (En vivo)", 201.0));
        assert!(matches!(pick(&all), Some(Lyrics::Timed { exact: true, .. })));
    }

    const WORDS: &str = "version: '1.0'
metadata:
  title: Luz
  text: no
lines:
- text: '¡Ay! la noche: ''negra'''
  start_ms: 5000
  end_ms: 7000
  words:
  - text: '¡Ay! '
    start_ms: 5000
  - text: 'la '
    start_ms: 5400
    end_ms: 5500
  - text: 'no'
    start_ms: 5600
  - text: 'che: '
    start_ms: 5900
  - text: '''negra'''
    start_ms: 6300
- text: \"sin palabras\"
  start_ms: 7000
  end_ms: 8000
- text: otra cosa
  start_ms: 12000
  words:
  - text: no es lo mismo
    start_ms: 12000
plain: |-
  - text: esto no
";

    #[test]
    fn the_time_of_each_word_is_read_from_a_lyricsfile() {
        let all = words_of(WORDS).unwrap();
        let expected = [
            (0, "", 0),
            (5000, "¡Ay! la noche: 'negra'", 5),
            (7000, "sin palabras", 0),
            (8000, "", 0),
            (12_000, "otra cosa", 0),
        ];
        assert_eq!(all.iter().map(|line| (line.at, &*line.text, line.words.len())).collect::<Vec<_>>(), expected);
        let sung = |at| &all[1].text[all[1].word_at(at)];
        let times = [4999, 5000, 5399, 5400, 5600, 5900, 9000];
        assert_eq!(times.map(sung), ["", "¡Ay!", "¡Ay!", "la", "no", "che:", "'negra'"]);
        // Los espacios de más dan igual, y también cuánto se mete hacia dentro.
        let deeper = WORDS.replace("\n  ", "\n    ").replace("\n- ", "\n  - ").replace("'la '", "'la   '");
        assert_eq!(words_of(&deeper).as_deref(), Some(&*all));
        // Lo que no se conoce no se adivina: ya están los tiempos de las líneas.
        for (from, to) in [
            ("'1.0'", "'2.0'"),
            ("text: otra cosa", "text: |"),
            ("end_ms: 5500", "voces: Ana"),
            ("start_ms: 5600", "start_ms: pronto"),
            ("    start_ms: 5600\n", ""),
            ("text: otra cosa", "text: otra\n    cosa"),
            ("lines:", "líneas:"),
        ] {
            assert!(WORDS.contains(from));
            assert_eq!(words_of(&WORDS.replace(from, to)), None, "{from}");
        }
        for text in ["", "version: '1.0'", "version: '1.0'\nlines: []\nplain: a", "version: '1.0'\nlines:\n  words:"] {
            assert_eq!(words_of(text), None, "{text}");
        }
    }

    #[test]
    fn the_time_of_a_word_can_be_worked_out() {
        let mut all = lines(&[
            (0, ""),
            (1000, "uno dos"),
            (1000, "one two"),
            (2200, "¿tres?"),
            (3000, "夜の, abc"),
            (60_000, "a b"),
        ]);
        guess(&mut all);
        let words = |line: &Line| line.words.iter().map(|word| (word.at, usize::from(word.end))).collect::<Vec<_>>();
        // A 200 ms por letra, que es a lo que se canta: la línea de antes de un hueco no se estira.
        assert_eq!(words(&all[1]), [(1000, 3), (1510, 7)]);
        assert_eq!(words(&all[2]), words(&all[1]));
        assert_eq!((words(&all[0]), words(&all[3])), (vec![], vec![(2200, 7)]));
        assert_eq!(words(&all[4]), [(3000, 3), (3200, 7), (3400, 11)]);
        assert_eq!(&all[4].text[all[4].word_at(3400)], "abc");
        // Sin saber cuánto dura ninguna, nada.
        let mut one = lines(&[(5, "a b")]);
        guess(&mut one);
        assert!(one[0].words.is_empty());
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
                Lyrics::Timed { lines, other, exact } => {
                    following += 1;
                    let words: usize = lines.iter().map(|line| line.words.len()).sum();
                    format!("{} líneas, {words} palabras, de verdad: {exact}, de otra: {other:?}", lines.len())
                }
                Lyrics::Plain(lines) => format!("{} líneas sin tiempos", lines.len()),
                other => format!("{other:?}"),
            };
            println!("{} | {} | {} | {:?}: {what}", track.title, track.artist, track.album, track.duration);
        }
        assert!(following * 2 > all.len(), "{following} de {}", all.len());
    }
}
