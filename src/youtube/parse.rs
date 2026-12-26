//! De las respuestas de la web a filas.
//!
//! Las respuestas describen la página («una estantería con estas tarjetas»), no los datos.
//! Lo que no se reconoce se salta: un formato nuevo no debe vaciar toda la página.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::{Error, Page};
use crate::model::{Collection, CollectionKind, Item, Track};

pub fn page(v: &Value) -> Result<Page, Error> {
    if let Some(page) = continuation(v) {
        return Ok(page);
    }
    let contents = &v["contents"];
    if let Some(rows) = queue(contents) {
        return Ok(Page { items: rows.iter().filter_map(queued).collect(), more: None });
    }
    if let Some(groups) = contents.as_array() {
        let rows = groups.iter().filter_map(|g| g["searchSuggestionsSectionRenderer"]["contents"].as_array());
        return Ok(Page { items: rows.flatten().filter_map(suggested).collect(), more: None });
    }
    let tab = |name: &str| &contents[name]["tabs"][0]["tabRenderer"]["content"];
    let two = &contents["twoColumnBrowseResultsRenderer"];
    let sections =
        [&two["secondaryContents"], tab("singleColumnBrowseResultsRenderer"), tab("tabbedSearchResultsRenderer")]
            .into_iter()
            .find_map(|s| s["sectionListRenderer"]["contents"].as_array());
    let Some(sections) = sections else {
        // Un identificador que no existe da una respuesta correcta y sin contenido.
        return Err(if contents.is_null() { Error::NotFound } else { Error::Unexpected });
    };

    // Las canciones de un álbum no repiten de qué álbum son, y a veces tampoco de quién.
    let head =
        &tab("twoColumnBrowseResultsRenderer")["sectionListRenderer"]["contents"][0]["musicResponsiveHeaderRenderer"];
    let is_album = head["straplineTextOne"].is_object();
    let album = if is_album { text(&head["title"]) } else { String::new() };
    let artist = text(&head["straplineTextOne"]);

    let mut page = Page::default();
    for section in sections {
        let shelf = ["musicShelfRenderer", "musicPlaylistShelfRenderer", "musicCarouselShelfRenderer", "gridRenderer"]
            .into_iter()
            .map(|k| &section[k])
            .find(|s| s.is_object());
        let Some(shelf) = shelf else { continue };
        let title = match text(&shelf["title"]) {
            t if t.is_empty() => text(&shelf["header"]["musicCarouselShelfBasicHeaderRenderer"]["title"]),
            t => t,
        };
        let start = page.items.len();
        if !title.is_empty() {
            page.items.push(Item::Heading(title.into()));
        }
        let first = page.items.len();
        let rows = shelf["contents"].as_array().or(shelf["items"].as_array());
        page.items.extend(rows.into_iter().flatten().filter_map(|r| item(r, &album, &artist)));
        if page.items.len() == first {
            page.items.truncate(start);
            continue;
        }
        if let Some(all) = whole_list(shelf) {
            page.items.push(all);
        }
        if sections.len() == 1 {
            page.more = more(shelf);
        }
    }
    // Con un solo grupo, su título repite el de la pantalla.
    if page.items.iter().filter(|i| matches!(i, Item::Heading(_))).count() == 1
        && matches!(page.items.first(), Some(Item::Heading(_)))
    {
        page.items.remove(0);
    }
    Ok(page)
}

/// Una sugerencia: una frase o algo que se puede abrir.
fn suggested(row: &Value) -> Option<Item> {
    let phrase = text(&row["searchSuggestionRenderer"]["suggestion"]);
    if !phrase.is_empty() {
        return Some(Item::Heading(phrase.into()));
    }
    let list = &row["musicResponsiveListItemRenderer"];
    let mut item = list_item(list, "", "")?;
    if let Item::Track(track) = &mut item
        && let Some(track) = Arc::get_mut(track)
    {
        // Aquí lo primero que se dice es qué es: «Canción • Queen • 2754 M reproducciones».
        let by = &list["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]["text"];
        let by: String = runs(by).map(run_text).collect();
        track.artist = clean(by.split(SEPARATOR).nth(1).unwrap_or_default()).into();
        let album = &list["flexColumns"][2]["musicResponsiveListItemFlexColumnRenderer"]["text"];
        track.album = text(album).into();
    }
    Some(item)
}

/// Lo que sigue a una canción.
fn queue(contents: &Value) -> Option<&Vec<Value>> {
    let next = &contents["singleColumnMusicWatchNextResultsRenderer"]["tabbedRenderer"];
    let tab = &next["watchNextTabbedResultsRenderer"]["tabs"][0]["tabRenderer"]["content"];
    tab["musicQueueRenderer"]["content"]["playlistPanelRenderer"]["contents"].as_array()
}

fn queued(row: &Value) -> Option<Item> {
    // Si la canción también tiene vídeo, llegan los dos: el primero es el que elige la web.
    let both = &row["playlistPanelVideoWrapperRenderer"]["primaryRenderer"];
    let row = [row, both].into_iter().map(|r| &r["playlistPanelVideoRenderer"]).find(|r| r.is_object())?;
    let (id, title) = (row["videoId"].as_str()?, text(&row["title"]));
    if title.is_empty() || row["unplayableText"].is_object() {
        return None;
    }
    let by = &row["longBylineText"];
    let artist: String = runs(by).map(run_text).take_while(|t| *t != SEPARATOR).collect();
    let is_album = |run: &&Value| browse_id(&run["navigationEndpoint"]).and_then(kind) == Some(CollectionKind::Album);
    let album = runs(by).find(is_album).map(run_text).unwrap_or_default();
    Some(Item::Track(Arc::new(Track {
        id: id.into(),
        title: title.into(),
        artist: clean(&artist).into(),
        album: clean(album).into(),
        duration: duration(&text(&row["lengthText"])),
    })))
}

/// Las canciones que se piden por su identificador. Las que YouTube Music no conoce llegan sin nombre y no
/// salen aquí.
pub fn tracks(v: &Value) -> Vec<Arc<Track>> {
    let rows = v["queueDatas"].as_array().into_iter().flatten();
    let track = |row: &Value| match queued(&row["content"])? {
        Item::Track(track) => Some(track),
        _ => None,
    };
    rows.filter_map(track).collect()
}

/// Cómo se llama una playlist, si su página lo dice.
pub fn title(v: &Value) -> String {
    let head = &v["contents"]["twoColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]["content"];
    text(&head["sectionListRenderer"]["contents"][0]["musicResponsiveHeaderRenderer"]["title"])
}

/// Las dos formas en que llegan las filas siguientes.
fn continuation(v: &Value) -> Option<Page> {
    let old = &v["continuationContents"];
    let shelf =
        ["musicShelfContinuation", "musicPlaylistShelfContinuation"].iter().map(|k| &old[k]).find(|s| s.is_object());
    let (rows, more) = match shelf {
        Some(shelf) => (shelf["contents"].as_array(), more(shelf)),
        None => {
            let rows = &v["onResponseReceivedActions"][0]["appendContinuationItemsAction"]["continuationItems"];
            (Some(rows.as_array()?), last_token(rows))
        }
    };
    Some(Page { items: rows.into_iter().flatten().filter_map(|r| item(r, "", "")).collect(), more })
}

fn more(shelf: &Value) -> Option<Box<str>> {
    let old = shelf["continuations"][0]["nextContinuationData"]["continuation"].as_str();
    old.map(Into::into).or_else(|| last_token(&shelf["contents"]))
}

fn last_token(rows: &Value) -> Option<Box<str>> {
    let end = &rows.as_array()?.last()?["continuationItemRenderer"]["continuationEndpoint"];
    let direct = &end["continuationCommand"]["token"];
    let nested = || {
        let commands = end["commandExecutorCommand"]["commands"].as_array()?;
        commands.iter().find_map(|c| c["continuationCommand"]["token"].as_str())
    };
    direct.as_str().or_else(nested).map(Into::into)
}

/// El enlace a la lista completa de canciones de un artista, que solo enseña unas pocas.
fn whole_list(shelf: &Value) -> Option<Item> {
    let id = shelf["bottomEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
    let kind = kind(id)?;
    Some(collection(kind, id, "Ver todas las canciones", ""))
}

fn item(row: &Value, album: &str, artist: &str) -> Option<Item> {
    let list = &row["musicResponsiveListItemRenderer"];
    if list.is_object() {
        return list_item(list, album, artist);
    }
    let card = &row["musicTwoRowItemRenderer"];
    // Las tarjetas sin página propia son vídeos.
    let id = browse_id(&card["navigationEndpoint"])?;
    let title = text(&card["title"]);
    (!title.is_empty()).then(|| Some(collection(kind(id)?, id, &title, detail(&card["subtitle"]))))?
}

fn list_item(row: &Value, album: &str, artist: &str) -> Option<Item> {
    let columns = row["flexColumns"].as_array()?;
    let column = |i: usize| columns.get(i).map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let name = column(0)?;
    let title = text(name);
    if title.is_empty() {
        return None;
    }
    let Some(id) = row["playlistItemData"]["videoId"].as_str() else {
        // Sin vídeo es otra página, o una canción que ya no está disponible.
        let id = browse_id(&row["navigationEndpoint"])?;
        return Some(collection(kind(id)?, id, &title, column(1).map(detail).unwrap_or_default()));
    };

    let mut track =
        Track { id: id.into(), title: title.into(), artist: artist.into(), album: album.into(), duration: None };
    let fixed = &row["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"];
    track.duration = duration(&text(fixed));
    // El artista es lo que hay antes del primer separador; el álbum, lo que enlaza a uno.
    if let Some(by) = column(1) {
        let by: String = runs(by).map(run_text).take_while(|t| *t != SEPARATOR).collect();
        if !by.is_empty() {
            track.artist = clean(&by).into();
        }
    }
    for run in (1..columns.len()).filter_map(column).flat_map(runs) {
        if browse_id(&run["navigationEndpoint"]).and_then(kind) == Some(CollectionKind::Album) {
            track.album = clean(run_text(run)).into();
        } else if track.duration.is_none() {
            track.duration = duration(run_text(run));
        }
    }
    Some(Item::Track(Arc::new(track)))
}

fn collection(kind: CollectionKind, id: &str, title: &str, detail: impl Into<Box<str>>) -> Item {
    Item::Collection(Arc::new(Collection { kind, id: id.into(), title: title.into(), detail: detail.into() }))
}

const SEPARATOR: &str = " • ";

/// El subtítulo sin su primera parte cuando solo dice qué es: de eso hay una columna.
fn detail(v: &Value) -> String {
    let all = text(v);
    match all.split_once(SEPARATOR) {
        Some(("Álbum" | "Artista" | "Lista de reproducción", rest)) => rest.to_owned(),
        _ => all,
    }
}

fn kind(id: &str) -> Option<CollectionKind> {
    [("MPREb_", CollectionKind::Album), ("UC", CollectionKind::Artist), ("VL", CollectionKind::Playlist)]
        .into_iter()
        .find_map(|(prefix, kind)| id.starts_with(prefix).then_some(kind))
}

fn browse_id(endpoint: &Value) -> Option<&str> {
    endpoint["browseEndpoint"]["browseId"].as_str()
}

fn runs(v: &Value) -> impl Iterator<Item = &Value> {
    v["runs"].as_array().into_iter().flatten()
}

fn run_text(run: &Value) -> &str {
    run["text"].as_str().unwrap_or_default()
}

fn text(v: &Value) -> String {
    clean(&runs(v).map(run_text).collect::<String>())
}

/// Sin espacios duros, caracteres de control ni marcas invisibles de dirección, que
/// descolocarían la terminal.
pub fn clean(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    text.chars().filter(|c| !hidden(*c)).map(|c| if c == '\u{a0}' { ' ' } else { c }).collect()
}

/// `3:07` o `1:02:45`; cualquier otra cosa no es una duración.
fn duration(text: &str) -> Option<Duration> {
    if !text.contains(':') || text.len() > 9 {
        return None;
    }
    let mut secs = 0;
    for part in text.split(':') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        secs = secs * 60 + part.parse::<u64>().ok()?;
    }
    Some(Duration::from_secs(secs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Respuestas reales del 22-12-2026, recortadas a unas pocas filas.
    fn sample(name: &str) -> Page {
        let path = format!("{}/tests/data/{name}.json", env!("CARGO_MANIFEST_DIR"));
        page(&serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()).unwrap()
    }

    /// Cada fila en una línea, para comparar.
    fn lines(page: &Page) -> Vec<String> {
        let line = |i: &Item| match i {
            Item::Heading(t) => format!("# {t}"),
            Item::Track(t) => {
                format!("{} | {} | {} | {:?}", t.title, t.artist, t.album, t.duration.map(|d| d.as_secs()))
            }
            Item::Collection(c) => format!("{:?} {} | {}", c.kind, c.title, c.detail),
            Item::Menu(_) => unreachable!("no viene de YouTube Music"),
        };
        page.items.iter().map(line).collect()
    }

    #[test]
    fn songs_found() {
        let page = sample("search_songs");
        assert_eq!(
            lines(&page)[..2],
            [
                "Instant Crush (feat. Julian Casablancas) | Daft Punk y Julian Casablancas | Random Access Memories | Some(338)",
                "Robot Rock / Oh Yeah | Daft Punk | Alive 2007 | Some(388)",
            ]
        );
        assert!(page.more.is_some());
        assert_eq!(lines(&sample("search_more")).len(), 2);
        assert!(sample("search_more").more.is_some());
    }

    #[test]
    fn collections_found() {
        assert_eq!(lines(&sample("search_artists"))[0], "Artist Daft Punk | 75,7 M usuarios mensuales");
        assert_eq!(lines(&sample("search_albums"))[0], "Album Random Access Memories | Daft Punk • 2013");
        assert_eq!(
            lines(&sample("search_playlists"))[0],
            "Playlist Daft Punk Essentials | Ilan Maury • 9,4 K visualizaciones"
        );
    }

    #[test]
    fn suggestions_are_phrases_and_things_to_open() {
        assert_eq!(
            lines(&sample("suggest")),
            [
                "# bohemian rhapsody",
                "# bohemian rhapsody queen",
                "# bohemio de aficion",
                "Bohemian Rhapsody | Queen | A Night At The Opera | None",
                "Bohemio de Afición | Vicente Fernández | Entre El Amor Y Yo | None",
                "Artist BOHEMIA | 57,2 M usuarios mensuales",
            ]
        );
        // Sin ninguna, no es un error.
        assert_eq!(page(&json!({ "contents": [] })), Ok(Page::default()));
    }

    #[test]
    fn an_album_names_itself_in_its_songs() {
        let lines = lines(&sample("album"));
        assert_eq!(lines[0], "Give Life Back to Music | Daft Punk | Random Access Memories | Some(276)");
        assert!(lines.iter().any(|l| l.starts_with("# ")), "{lines:#?}");
    }

    #[test]
    fn an_artist_has_songs_and_albums_but_not_videos() {
        let lines = lines(&sample("artist"));
        assert!(lines[0].starts_with("# "));
        assert_eq!(
            lines[1],
            "Instant Crush (feat. Julian Casablancas) | Daft Punk y Julian Casablancas | Random Access Memories | None"
        );
        assert!(lines.contains(&"Playlist Ver todas las canciones | ".into()));
        assert!(lines.contains(&"Album Random Access Memories (Drumless Edition) | 2023".into()));
        assert!(!lines.iter().any(|l| l.contains("Vídeos")), "{lines:#?}");
    }

    #[test]
    fn a_playlist_and_the_home_page() {
        assert_eq!(
            lines(&sample("playlist"))[0],
            "Infinity Repeating (2013 Demo) [feat. Julian Casablancas+The Voidz] | Daft Punk, Julian Casablancas y The Voidz | \
             Random Access Memories (10th Anniversary Edition) | Some(240)"
        );
        let home = lines(&sample("home"));
        assert!(
            home.iter().any(|l| l == "All I Want for Christmas Is You | Mariah Carey | Merry Christmas | None"),
            "{home:#?}"
        );
    }

    #[test]
    fn the_newer_continuation_format() {
        let row = json!({ "musicResponsiveListItemRenderer": {
            "playlistItemData": { "videoId": "x" },
            "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "T" }] } } }],
        }});
        let end = json!({ "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "sigue" } } } });
        let v = json!({ "onResponseReceivedActions": [{ "appendContinuationItemsAction": { "continuationItems": [row, end] } }] });
        let page = page(&v).unwrap();
        assert_eq!((page.items.len(), page.more.as_deref()), (1, Some("sigue")));
    }

    #[test]
    fn songs_like_another_one() {
        let page = sample("next");
        assert_eq!(
            lines(&page),
            [
                "Face to Face | Daft Punk | Discovery | Some(241)",
                "lock / unlock (con benny blanco) | j-hope y Nile Rodgers | HOPE ON THE STREET VOL.1 | Some(182)",
            ]
        );
        assert_eq!(page.more, None);
    }

    #[test]
    fn a_search_without_results_is_empty() {
        let message = json!({ "itemSectionRenderer": { "contents": [{ "messageRenderer": {} }] } });
        let list = json!({ "sectionListRenderer": { "contents": [message] } });
        let v = json!({ "contents": { "tabbedSearchResultsRenderer": { "tabs": [{ "tabRenderer": { "content": list } }] } } });
        assert_eq!(page(&v), Ok(Page::default()));
    }

    #[test]
    fn strange_answers_are_errors_not_panics() {
        assert_eq!(page(&json!({ "responseContext": {} })), Err(Error::NotFound));
        assert_eq!(page(&json!({ "contents": { "otraCosa": [] } })), Err(Error::Unexpected));
        assert_eq!(page(&json!([])), Err(Error::NotFound));
    }

    #[test]
    fn text_cannot_send_codes_to_the_terminal() {
        assert_eq!(clean("a\u{a0}b\x1b[2J\n\u{202e}c\u{200b}夜"), "a b[2Jc夜");
    }

    #[test]
    fn durations() {
        assert_eq!(duration("1:02:45"), Some(Duration::from_secs(3765)));
        for bad in ["", "2013", ":", "3:", "a:10", "99999999:99"] {
            assert_eq!(duration(bad), None, "{bad}");
        }
    }
}
