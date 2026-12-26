//! De dónde se lee el audio de una canción.
//!
//! La web de YouTube Music no da direcciones de audio que se puedan leer sin su propio
//! reproductor, así que la petición se identifica como la aplicación de YouTube para
//! visionOS, igual que hacen yt-dlp y ytm-rs (de yt-dlp salen los valores). No se prueba con
//! otras identidades ni con otros trucos: si YouTube la rechaza, se muestra su motivo.
//!
//! La respuesta trae la canción de dos formas: un archivo y una lista de trozos (HLS). El archivo
//! gasta menos, pero desde octubre de 2026 YouTube lo corta en algunas redes después del primer
//! MiB, cerca de un minuto. Entonces se sigue por los trozos, como hace ytm-rs.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Error;
use super::parse::clean;
use crate::model::Track;

pub const CLIENT_ID: &str = "101";
pub const CLIENT_VERSION: &str = "1.02";
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) \
                              Version/26.0 Safari/605.1.15";

/// AAC de unos 128 kbps en MP4: el mejor que hay sin Premium de los que se saben reproducir.
const ITAG: u64 = 140;
/// Se deja de usar una dirección un poco antes de que caduque.
const MARGIN: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stream {
    pub url: Box<str>,
    pub size: u64,
    pub duration: Option<Duration>,
    /// Final de la cabecera del MP4, que hace falta para empezar en cualquier punto.
    pub header: u64,
    /// Final del índice, que va detrás y dice dónde está cada fragmento.
    pub index: u64,
    /// La lista de sus trozos, si la hay.
    pub parts: Option<Box<str>>,
    pub expires: Instant,
}

pub fn body(video: &str, visitor: &str) -> Value {
    let mut client = json!({
        "clientName": "VISIONOS",
        "clientVersion": CLIENT_VERSION,
        "deviceMake": "Apple",
        "deviceModel": "RealityDevice17,1",
        "userAgent": USER_AGENT,
        "osName": "visionOS",
        "osVersion": "26.5.23O471",
        "hl": "es",
    });
    if !visitor.is_empty() {
        client["visitorData"] = visitor.into();
    }
    json!({ "context": { "client": client }, "videoId": video })
}

pub fn parse(value: &Value, asked: Instant) -> Result<Stream, Error> {
    let status = &value["playabilityStatus"];
    match status["status"].as_str() {
        Some("OK") => {}
        Some(code) => return Err(Error::Refused(clean(status["reason"].as_str().unwrap_or(code)))),
        None => return Err(Error::Unexpected),
    }
    let data = &value["streamingData"];
    let formats = data["adaptiveFormats"].as_array().ok_or(Error::NoAudio)?;
    // Con DRM no hay nada que hacer; con pistas dobladas, vale la original.
    let usable = |f: &&Value| f["itag"] == ITAG && f["url"].is_string() && f["drmFamilies"].is_null();
    let original = |f: &&Value| f["audioTrack"]["audioIsDefault"] != false;
    let format = formats.iter().filter(usable).find(original).ok_or(Error::NoAudio)?;
    // Los números grandes llegan como texto.
    let number = |v: &Value| v.as_str().and_then(|n| n.parse::<u64>().ok());
    let end = |v: &Value| number(&v["end"]).map(|n| n + 1);
    let (size, header, index) =
        (number(&format["contentLength"]), end(&format["initRange"]), end(&format["indexRange"]));
    let (Some(size), Some(header), Some(index)) = (size, header, index) else { return Err(Error::NoAudio) };
    if !(header < index && index < size) {
        return Err(Error::Unexpected);
    }
    let lasts = Duration::from_secs(number(&data["expiresInSeconds"]).unwrap_or(3600));
    Ok(Stream {
        url: format["url"].as_str().unwrap_or_default().into(),
        size,
        duration: number(&format["approxDurationMs"]).map(Duration::from_millis),
        header,
        index,
        parts: data["hlsManifestUrl"].as_str().map(Box::from),
        expires: asked + lasts.saturating_sub(MARGIN),
    })
}

/// El título, el autor y la duración de un vídeo, si YouTube lo deja reproducir.
pub fn track(value: &Value, video: &str) -> Result<Track, Error> {
    let duration = parse(value, Instant::now())?.duration;
    let details = &value["videoDetails"];
    let text = |key: &str| clean(details[key].as_str().unwrap_or_default());
    let title = Some(text("title")).filter(|title| !title.is_empty());
    let secs = details["lengthSeconds"].as_str().and_then(|n| n.parse().ok()).filter(|n| *n > 0);
    Ok(Track {
        id: video.into(),
        title: title.unwrap_or_else(|| format!("youtu.be/{video}")).into(),
        artist: text("author").into(),
        album: "".into(),
        duration: secs.map(Duration::from_secs).or(duration),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer() -> Value {
        json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": {
                "expiresInSeconds": "21540",
                "hlsManifestUrl": "https://a/lista",
                "adaptiveFormats": [
                    { "itag": 251, "url": "https://a/opus", "contentLength": "9" },
                    { "itag": 140, "url": "https://a/doblada", "audioTrack": { "audioIsDefault": false } },
                    {
                        "itag": 140, "url": "https://a/aac", "contentLength": "3456789", "approxDurationMs": "213600",
                        "initRange": { "start": "0", "end": "721" }, "indexRange": { "start": "722", "end": "1021" },
                    },
                ],
            },
        })
    }

    #[test]
    fn picks_the_original_aac() {
        let now = Instant::now();
        let s = parse(&answer(), now).unwrap();
        assert_eq!((&*s.url, s.size, s.header, s.index), ("https://a/aac", 3_456_789, 722, 1022));
        assert_eq!(s.duration, Some(Duration::from_millis(213_600)));
        assert_eq!(s.parts.as_deref(), Some("https://a/lista"));
        assert_eq!(s.expires, now + Duration::from_secs(21_480));
    }

    #[test]
    fn a_video_says_what_it_is() {
        let mut v = answer();
        let bare = track(&v, "x").unwrap();
        assert_eq!((&*bare.title, bare.duration), ("youtu.be/x", Some(Duration::from_millis(213_600))));
        v["videoDetails"] = json!({ "title": "Mi\u{202e} vídeo", "author": "Yo", "lengthSeconds": "61" });
        let video = track(&v, "x").unwrap();
        assert_eq!((&*video.title, &*video.artist, video.duration), ("Mi vídeo", "Yo", Some(Duration::from_secs(61))));
    }

    #[test]
    fn a_refusal_keeps_the_reason_youtube_gives() {
        let no = json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Inicia sesión\u{202e}" } });
        assert_eq!(parse(&no, Instant::now()), Err(Error::Refused("Inicia sesión".into())));
        let no = json!({ "playabilityStatus": { "status": "UNPLAYABLE" } });
        assert_eq!(parse(&no, Instant::now()), Err(Error::Refused("UNPLAYABLE".into())));
        assert_eq!(parse(&json!({}), Instant::now()), Err(Error::Unexpected));
    }

    #[test]
    fn protected_or_incomplete_formats_are_not_played() {
        let mut v = answer();
        v["streamingData"]["adaptiveFormats"][2]["drmFamilies"] = json!(["WIDEVINE"]);
        assert_eq!(parse(&v, Instant::now()), Err(Error::NoAudio));
        let mut v = answer();
        v["streamingData"]["adaptiveFormats"][2]["initRange"] = Value::Null;
        assert_eq!(parse(&v, Instant::now()), Err(Error::NoAudio));
        let mut v = answer();
        v["streamingData"]["adaptiveFormats"][2]["contentLength"] = json!("800");
        assert_eq!(parse(&v, Instant::now()), Err(Error::Unexpected));
    }
}
