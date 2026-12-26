//! Los enlaces de YouTube y de YouTube Music que hay en un texto.

/// Lo que mide el identificador de un vídeo.
const VIDEO: usize = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// Una canción o un vídeo, por su identificador.
    Song(Box<str>),
    /// Una playlist o un álbum, por el suyo.
    List(Box<str>),
}

/// Un enlace y, si es el de una canción copiado mientras sonaba dentro de una playlist, también esta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub link: Link,
    pub within: Option<Link>,
}

/// Los enlaces de un texto, en su orden, y lo demás que hay escrito. Pueden venir pegados unos a otros.
pub fn find(text: &str) -> (Vec<Found>, String) {
    let (mut found, mut rest) = (Vec::new(), Vec::new());
    let is_edge = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '(' | ')' | '[' | ']' | ',' | ';' | '|');
    for word in text.split(is_edge).filter(|word| !word.is_empty()) {
        for part in split(word) {
            match read(part) {
                Some(link) => found.push(link),
                None => rest.push(part),
            }
        }
    }
    (found, rest.join(" "))
}

/// Parte una palabra por donde empieza cada dirección.
fn split(word: &str) -> impl Iterator<Item = &str> {
    let starts = word.match_indices("http").map(|(at, _)| at);
    let starts = starts.filter(|at| ["http://", "https://"].iter().any(|scheme| word[*at..].starts_with(scheme)));
    let mut edges: Vec<usize> = std::iter::once(0).chain(starts).chain([word.len()]).collect();
    edges.dedup();
    (1..edges.len()).map(move |i| &word[edges[i - 1]..edges[i]])
}

fn read(word: &str) -> Option<Found> {
    let address = word.strip_prefix("https://").or(word.strip_prefix("http://")).unwrap_or(word);
    let (host, path) = address.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let query = query.split('#').next().unwrap_or_default();
    let value = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
    let mut steps = path.split(['/', '#']);
    let (first, second) = (steps.next().unwrap_or_default(), steps.next().unwrap_or_default());
    let video = match (&*host, first) {
        ("youtu.be" | "www.youtu.be", id) => Some(id),
        ("youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com", what) => match what {
            "watch" => value("v"),
            "shorts" | "live" | "embed" | "v" => Some(second),
            "playlist" => None,
            // La página de un álbum o de una playlist en YouTube Music.
            "browse" if second.starts_with("MPREb_") || second.starts_with("VL") => {
                return list(second.strip_prefix("VL").unwrap_or(second)).map(|link| Found { link, within: None });
            }
            _ => return None,
        },
        _ => return None,
    };
    let within = value("list").and_then(list);
    match video {
        Some(id) if id.len() == VIDEO && is_id(id) => Some(Found { link: Link::Song(id.into()), within }),
        Some(_) => None,
        None => within.map(|link| Found { link, within: None }),
    }
}

fn list(id: &str) -> Option<Link> {
    (id.len() > 1 && is_id(id)).then(|| Link::List(id.into()))
}

fn is_id(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Found {
        Found { link: Link::Song(id.into()), within: None }
    }

    fn list(id: &str) -> Found {
        Found { link: Link::List(id.into()), within: None }
    }

    #[test]
    fn every_way_of_writing_a_link() {
        for text in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "http://youtube.com/watch?app=desktop&v=dQw4w9WgXcQ&t=43s",
            "https://youtu.be/dQw4w9WgXcQ?si=AbCdEf",
            "youtu.be/dQw4w9WgXcQ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=x#t=3",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ?feature=share",
            "https://WWW.YouTube.com/embed/dQw4w9WgXcQ/",
        ] {
            assert_eq!(find(text), (vec![song("dQw4w9WgXcQ")], String::new()), "{text}");
        }
        for (text, id) in [
            ("https://www.youtube.com/playlist?list=PLabc-_1", "PLabc-_1"),
            ("https://music.youtube.com/playlist?list=OLAK5uy_x&si=1", "OLAK5uy_x"),
            ("https://music.youtube.com/browse/VLPLabc", "PLabc"),
            ("https://music.youtube.com/browse/MPREb_abc", "MPREb_abc"),
        ] {
            assert_eq!(find(text).0, [list(id)], "{text}");
        }
    }

    #[test]
    fn a_song_can_be_inside_a_playlist() {
        let found = find("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PLabc&index=2").0;
        assert_eq!(found, [Found { within: Some(Link::List("PLabc".into())), ..song("dQw4w9WgXcQ") }]);
    }

    #[test]
    fn many_links_and_other_words() {
        let text = "Viaje al sur\nhttps://youtu.be/aaaaaaaaaaahttps://youtu.be/bbbbbbbbbbb, <youtu.be/ccccccccccc>";
        let all = ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc"].map(song);
        assert_eq!(find(text), (all.into(), "Viaje al sur".into()));
        // Un título pegado al enlace que lo sigue.
        assert_eq!(find("Títulohttps://youtu.be/aaaaaaaaaaa"), (vec![song("aaaaaaaaaaa")], "Título".into()));
    }

    #[test]
    fn what_is_not_a_song_or_a_list_is_text() {
        for text in [
            "",
            "luz",
            "https://",
            "https://youtu.be/",
            "https://youtu.be/corto",
            "https://youtu.be/dQw4w9Wg%20Q",
            "https://www.youtube.com/@canal",
            "https://www.youtube.com/watch?v=",
            "https://www.youtube.com/playlist?list=",
            "https://ejemplo.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.ejemplo.com/watch?v=dQw4w9WgXcQ",
        ] {
            assert_eq!(find(text), (Vec::new(), text.into()), "{text}");
        }
    }
}
