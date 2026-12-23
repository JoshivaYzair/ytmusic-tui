//! Las listas de trozos (HLS, RFC 8216) en las que YouTube ofrece también cada canción.

use std::ops::Range;
use std::time::Duration;

use super::Error;

/// El grupo del mismo AAC de 128 kbps que se lee del archivo.
const GROUP: &str = "234";

/// Los trozos de una canción, en orden.
#[derive(Debug, PartialEq, Eq)]
pub struct Parts {
    /// La lista tal como llega: las direcciones son largas y así ocupan una sola reserva.
    text: Box<str>,
    /// Cuándo empieza cada uno y dónde está su dirección.
    all: Vec<(Duration, Range<usize>)>,
}

impl Parts {
    pub fn parse(text: String) -> Result<Self, Error> {
        let text = text.into_boxed_str();
        let (mut all, mut time, mut next) = (Vec::new(), Duration::ZERO, None);
        for line in text.lines().map(str::trim) {
            if let Some(length) = line.strip_prefix("#EXTINF:") {
                let secs = length.split(',').next().and_then(|n| n.trim().parse().ok());
                next = Some(secs.and_then(|n| Duration::try_from_secs_f64(n).ok()).ok_or(Error::Unexpected)?);
            } else if line.starts_with("#EXT-X-KEY:") && !line.contains("METHOD=NONE") {
                // Cifrada: no se toca.
                return Err(Error::NoAudio);
            } else if !line.is_empty() && !line.starts_with('#') {
                let start = line.as_ptr() as usize - text.as_ptr() as usize;
                all.push((time, start..start + line.len()));
                time += next.take().ok_or(Error::Unexpected)?;
            }
        }
        if all.is_empty() { Err(Error::NoAudio) } else { Ok(Self { text, all }) }
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    pub fn url(&self, part: usize) -> Option<&str> {
        self.all.get(part).map(|(_, place)| &self.text[place.clone()])
    }

    /// El trozo que suena en `at`, o el último, y cuándo empieza.
    pub fn find(&self, at: Duration) -> (usize, Duration) {
        let part = self.all.partition_point(|(start, _)| *start <= at).saturating_sub(1);
        (part, self.all.get(part).map_or(Duration::ZERO, |(start, _)| *start))
    }
}

/// La dirección de la lista del audio, en la lista principal. Con pistas dobladas, la que YouTube
/// marca por defecto.
pub fn audio(main: &str) -> Option<&str> {
    let group = format!("GROUP-ID=\"{GROUP}\"");
    let mine = |line: &&str| line.starts_with("#EXT-X-MEDIA:") && line.contains("TYPE=AUDIO") && line.contains(&group);
    let lines = || main.lines().filter(mine);
    let line = lines().find(|line| line.contains("DEFAULT=YES")).or_else(|| lines().next())?;
    line.split_once("URI=\"")?.1.split('"').next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audio_list_is_the_default_one() {
        let main = "#EXTM3U\n\
            #EXT-X-MEDIA:URI=\"https://a/baja\",TYPE=AUDIO,GROUP-ID=\"233\",NAME=\"Default\",DEFAULT=YES\n\
            #EXT-X-MEDIA:URI=\"https://a/doblada\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"English\",DEFAULT=NO\n\
            #EXT-X-MEDIA:URI=\"https://a/buena\",TYPE=AUDIO,GROUP-ID=\"234\",NAME=\"Default\",DEFAULT=YES\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,AUDIO=\"234\"\nhttps://a/video\n";
        assert_eq!(audio(main), Some("https://a/buena"));
        assert_eq!(audio(&main.replace("DEFAULT=YES", "")), Some("https://a/doblada"));
        assert_eq!(audio("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nhttps://a/video\n"), None);
    }

    #[test]
    fn each_moment_has_its_part() {
        let text = "#EXTM3U\r\n#EXT-X-TARGETDURATION:6\r\n#EXTINF:5.5,\r\nhttps://a/0\r\n#EXTINF:5,título\r\n\
                    https://a/1\r\n\r\n#EXTINF:2.25\r\nhttps://a/2\r\n#EXT-X-ENDLIST\r\n";
        let parts = Parts::parse(text.into()).unwrap();
        let urls: Vec<_> = (0..4).map(|i| parts.url(i)).collect();
        assert_eq!(urls, [Some("https://a/0"), Some("https://a/1"), Some("https://a/2"), None]);
        let find = |secs| parts.find(Duration::from_secs_f64(secs));
        let second = Duration::from_millis(5500);
        assert_eq!([find(0.0), find(5.4), find(5.5), find(99.0)].map(|(i, _)| i), [0, 0, 1, 2]);
        assert_eq!((find(5.4).1, find(6.0).1, find(99.0).1), (Duration::ZERO, second, second + Duration::from_secs(5)));
    }

    #[test]
    fn encrypted_or_strange_lists_are_not_played() {
        let parse = |text: &str| Parts::parse(text.into());
        let key = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://a/clave\"\n#EXTINF:5,\nhttps://a/0\n";
        assert_eq!(parse(key), Err(Error::NoAudio));
        assert_eq!(parse("#EXTM3U\n#EXT-X-ENDLIST\n"), Err(Error::NoAudio));
        assert_eq!(parse("#EXTM3U\nhttps://a/0\n"), Err(Error::Unexpected));
        for length in ["-1", "nada", "NaN", "1e99"] {
            assert_eq!(parse(&format!("#EXTINF:{length},\nhttps://a/0\n")), Err(Error::Unexpected), "{length}");
        }
    }
}
