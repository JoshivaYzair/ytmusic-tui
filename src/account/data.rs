//! Lo que se lee y se cambia en la cuenta: <https://developers.google.com/youtube/v3/docs>.
//!
//! Google da a cada proyecto 10 000 puntos al día. Leer una página cuesta 1; cambiar algo, 50.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use ureq::http::Request as Http;

use super::{Account, Change, Done, LIKES, query};
use crate::model::{Collection, CollectionKind, Item, Menu, Track};
use crate::youtube::{Error, Mine, Page, Request, error};

const MAX_BODY: u64 = 4 * 1024 * 1024;
/// Entre los «me gusta» hay vídeos que no son música: se sigue leyendo hasta tener estas filas…
const ENOUGH: usize = 20;
/// …o hasta haber leído estas páginas.
const MAX_PAGES: usize = 5;

type Fields<'a> = &'a [(&'a str, &'a str)];

impl Account {
    /// Hace una llamada. Si el permiso ya no vale, pide otro y la repite una vez.
    fn call(&mut self, method: &str, path: &str, fields: Fields, body: Option<String>) -> Result<Value, Error> {
        let url = format!("{}{path}?{}", self.google.api, query(fields));
        let mut again = true;
        loop {
            let request = Http::builder()
                .method(method)
                .uri(&url)
                .header("Authorization", format!("Bearer {}", self.access()?))
                .header("Content-Type", "application/json");
            let response = match &body {
                Some(body) => request.body(body.as_str()).map(|r| self.agent.run(r)),
                None => request.body(()).map(|r| self.agent.run(r)),
            };
            let mut response = response.map_err(|_| Error::Unexpected)?.map_err(error)?;
            let status = response.status().as_u16();
            if status == 401 && again {
                self.access = None;
                again = false;
                continue;
            }
            let bytes = response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(error)?;
            return match status {
                204 => Ok(Value::Null),
                200..=299 => serde_json::from_slice(&bytes).map_err(|_| Error::Unexpected),
                _ => Err(refusal(status, &serde_json::from_slice(&bytes).unwrap_or_default())),
            };
        }
    }

    fn get(&mut self, path: &str, fields: Fields) -> Result<Value, Error> {
        self.call("GET", path, fields, None)
    }

    pub(super) fn page(&mut self, request: &Request) -> Result<Page, Error> {
        let Request::Mine { what, token } = request else { return Err(Error::Unexpected) };
        let first = token.is_none();
        let token = token.as_deref();
        match what {
            Mine::Playlists => {
                let fields = [("part", "snippet,contentDetails"), ("mine", "true")];
                let mut page = self.list("playlists", &fields, token, playlist)?;
                if first {
                    page.items.insert(0, Item::Menu(Menu::NewPlaylist));
                }
                Ok(page)
            }
            Mine::Subscriptions => {
                let fields = [("part", "snippet"), ("mine", "true"), ("order", "alphabetical")];
                self.list("subscriptions", &fields, token, subscription)
            }
            Mine::Songs(id) => self.songs(id, token),
        }
    }

    fn list(
        &mut self,
        path: &str,
        fields: Fields,
        token: Option<&str>,
        row: fn(&Value) -> Option<Item>,
    ) -> Result<Page, Error> {
        let fields = [fields, &[("maxResults", "50")], token.map(|t| ("pageToken", t)).as_slice()].concat();
        let value = self.get(path, &fields)?;
        let items = value["items"].as_array().ok_or(Error::Unexpected)?.iter().filter_map(row).collect();
        Ok(Page { items, more: value["nextPageToken"].as_str().map(Into::into) })
    }

    /// Las canciones de una playlist. Lo que se ha borrado o es privado no aparece.
    fn songs(&mut self, playlist: &str, token: Option<&str>) -> Result<Page, Error> {
        let only_music = playlist == LIKES;
        let mut page = Page { items: Vec::new(), more: token.map(Into::into) };
        for _ in 0..MAX_PAGES {
            let fields = [("part", "contentDetails"), ("playlistId", playlist)];
            // Aquí las filas son solo los identificadores: la duración está en otra llamada.
            let ids = [&fields[..], &[("maxResults", "50")], page.more.as_deref().map(|t| ("pageToken", t)).as_slice()]
                .concat();
            let value = self.get("playlistItems", &ids)?;
            let ids: Vec<&str> = value["items"]
                .as_array()
                .ok_or(Error::Unexpected)?
                .iter()
                .filter_map(|i| i["contentDetails"]["videoId"].as_str())
                .collect();
            if !ids.is_empty() {
                let videos = self.get("videos", &[("part", "snippet,contentDetails"), ("id", &ids.join(","))])?;
                let videos = videos["items"].as_array().ok_or(Error::Unexpected)?;
                let found = ids.iter().filter_map(|id| videos.iter().find(|v| v["id"].as_str() == Some(id)));
                let music = found.filter(|v| !only_music || v["snippet"]["categoryId"] == "10");
                page.items.extend(music.filter_map(track).map(|t| Item::Track(Arc::new(t))));
            }
            page.more = value["nextPageToken"].as_str().map(Into::into);
            if page.items.len() >= ENOUGH || page.more.is_none() {
                break;
            }
        }
        Ok(page)
    }

    pub(super) fn change(&mut self, change: &Change) -> Result<Done, Error> {
        match change {
            Change::Like { track, on } => {
                let rating = if *on { "like" } else { "none" };
                // Con el cuerpo vacío, pero no sin él: Google pide su tamaño.
                self.call("POST", "videos/rate", &[("id", &track.id), ("rating", rating)], Some(String::new()))?;
            }
            Change::Create { name, track } => {
                let body = json!({ "snippet": { "title": name }, "status": { "privacyStatus": "private" } });
                let made = self.call("POST", "playlists", &[("part", "snippet,status")], Some(body.to_string()))?;
                let id = made["id"].as_str().ok_or(Error::Unexpected)?;
                if let Some(track) = track {
                    self.insert(id, track)?;
                }
                return Ok(Done::Created(id.into()));
            }
            Change::Rename { playlist, name } => {
                // Lo que no se manda se borra: se devuelve lo que había, con otro título.
                let old = self.get("playlists", &[("part", "snippet"), ("id", &playlist.id)])?;
                let old = &old["items"][0]["snippet"];
                let mut snippet = json!({ "title": name });
                for field in ["description", "defaultLanguage"] {
                    if !old[field].is_null() {
                        snippet[field] = old[field].clone();
                    }
                }
                let body = json!({ "id": playlist.id, "snippet": snippet });
                self.call("PUT", "playlists", &[("part", "snippet")], Some(body.to_string()))?;
            }
            Change::Delete(playlist) => {
                self.call("DELETE", "playlists", &[("id", &playlist.id)], None)?;
            }
            Change::Add { playlist, track } => {
                if !self.entries(&playlist.id, track)?.is_empty() {
                    return Ok(Done::Already);
                }
                self.insert(&playlist.id, track)?;
            }
            Change::Remove { playlist, track } => {
                for entry in self.entries(playlist, track)? {
                    self.call("DELETE", "playlistItems", &[("id", &entry)], None)?;
                }
            }
        }
        Ok(Done::Changed)
    }

    fn insert(&mut self, playlist: &str, track: &Track) -> Result<(), Error> {
        let video = json!({ "kind": "youtube#video", "videoId": track.id });
        let body = json!({ "snippet": { "playlistId": playlist, "resourceId": video } });
        self.call("POST", "playlistItems", &[("part", "snippet")], Some(body.to_string())).map(|_| ())
    }

    /// Las veces que una canción está en una playlist: cada una tiene su identificador.
    fn entries(&mut self, playlist: &str, track: &Track) -> Result<Vec<String>, Error> {
        let fields = [("part", "id"), ("playlistId", playlist), ("videoId", &track.id), ("maxResults", "50")];
        let value = self.get("playlistItems", &fields)?;
        let items = value["items"].as_array().ok_or(Error::Unexpected)?;
        Ok(items.iter().filter_map(|i| i["id"].as_str()).map(Into::into).collect())
    }
}

/// Lo que ha pasado, en palabras de la aplicación si es algo que la persona puede arreglar.
fn refusal(status: u16, value: &Value) -> Error {
    let error = &value["error"];
    Error::Account(match error["errors"][0]["reason"].as_str().unwrap_or_default() {
        "quotaExceeded" | "dailyLimitExceeded" => {
            "Se ha gastado el cupo diario de tu proyecto de Google; se renueva a medianoche en California".into()
        }
        "accessNotConfigured" | "SERVICE_DISABLED" => {
            "Falta activar YouTube Data API v3 en tu proyecto de Google. Si acabas de hacerlo, espera unos minutos"
                .into()
        }
        "youtubeSignupRequired" => "Tu cuenta todavía no tiene un canal de YouTube: créalo en youtube.com".into(),
        _ => match error["message"].as_str() {
            Some(why) => format!("Google respondió: {why}"),
            None => format!("Google respondió con el error {status}"),
        },
    })
}

fn playlist(value: &Value) -> Option<Item> {
    let detail = match value["contentDetails"]["itemCount"].as_u64()? {
        1 => "1 vídeo".into(),
        n => format!("{n} vídeos").into(),
    };
    let (id, title) = (value["id"].as_str()?.into(), value["snippet"]["title"].as_str()?.into());
    Some(Item::Collection(Arc::new(Collection { kind: CollectionKind::Mine, id, title, detail })))
}

fn subscription(value: &Value) -> Option<Item> {
    let snippet = &value["snippet"];
    let (id, title) = (snippet["resourceId"]["channelId"].as_str()?.into(), snippet["title"].as_str()?.into());
    let detail = "Suscripción".into();
    Some(Item::Collection(Arc::new(Collection { kind: CollectionKind::Artist, id, title, detail })))
}

fn track(video: &Value) -> Option<Track> {
    let snippet = &video["snippet"];
    let channel = snippet["channelTitle"].as_str().unwrap_or_default();
    let mut artist = channel.strip_suffix(" - Topic").unwrap_or(channel).to_owned();
    let mut album = "";
    // La API no da el álbum. En las canciones que suben las discográficas está en la descripción:
    // «Provided to YouTube by …», «Título · Artista · Artista» y «Álbum», entre líneas vacías.
    let mut lines = snippet["description"].as_str().unwrap_or_default().lines().filter(|l| !l.trim().is_empty());
    if lines.next().is_some_and(|l| l.starts_with("Provided to YouTube by "))
        && let Some((_, artists)) = lines.next().and_then(|l| l.split_once(" · "))
    {
        artist = artists.replace(" · ", ", ");
        album = lines.next().unwrap_or_default();
    }
    Some(Track {
        id: video["id"].as_str()?.into(),
        title: snippet["title"].as_str()?.into(),
        artist: artist.into(),
        album: album.into(),
        duration: video["contentDetails"]["duration"].as_str().and_then(duration),
    })
}

/// `PT1H2M3S`. Un directo dura `P0D`: sin duración.
fn duration(text: &str) -> Option<Duration> {
    let mut seconds = 0;
    let mut number = 0;
    for c in text.chars() {
        let unit = match c {
            '0'..='9' => {
                number = number * 10 + u64::from(c.to_digit(10)?);
                continue;
            }
            'P' | 'T' => 0,
            'D' => 86400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        seconds += number * unit;
        number = 0;
    }
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        for (text, secs) in [("PT4M13S", 253), ("PT1H2M3S", 3723), ("PT59S", 59), ("P1DT1H", 90000), ("PT5M", 300)] {
            assert_eq!(duration(text), Some(Duration::from_secs(secs)), "{text}");
        }
        assert!(duration("P0D").is_none() && duration("").is_none() && duration("hola").is_none());
    }

    #[test]
    fn a_song_from_a_label_and_a_video() {
        let video = |channel: &str, description: &str| {
            json!({ "id": "x", "snippet": { "title": "Luz", "channelTitle": channel, "description": description },
                    "contentDetails": { "duration": "PT3M" } })
        };
        let label = "Provided to YouTube by Sello\n\nLuz · Marea Alta · Faro\n\nCosta Norte\n\n℗ 2024 Sello\n";
        let song = track(&video("Marea Alta - Topic", label)).unwrap();
        assert_eq!((&*song.artist, &*song.album), ("Marea Alta, Faro", "Costa Norte"));
        for description in ["", "Letra: a · b", "Provided to YouTube by Sello"] {
            let song = track(&video("Marea Alta - Topic", description)).unwrap();
            assert_eq!((&*song.artist, &*song.album), ("Marea Alta", ""), "{description}");
        }
    }

    #[test]
    fn refusals_say_what_to_do() {
        let says = |reason: &str| {
            let error = json!({ "error": { "message": "nope", "errors": [{ "reason": reason }] } });
            refusal(403, &error).to_string()
        };
        assert!(says("quotaExceeded").contains("cupo diario"));
        assert!(says("accessNotConfigured").contains("Falta activar"));
        assert_eq!(says("otra"), "Google respondió: nope");
        assert_eq!(refusal(500, &Value::Null).to_string(), "Google respondió con el error 500");
    }
}
