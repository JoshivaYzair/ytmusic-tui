//! El archivo de ajustes de Windows Terminal, `settings.json`: poner, cambiar y quitar un perfil sin
//! tocar nada más.
//!
//! Lo escribe la persona, con sus comentarios y a su manera. Por eso no se vuelve a escribir entero: se
//! cambia solo el trozo del perfil y, antes de darlo por bueno, se comprueba que lo demás sigue igual.
//! <https://learn.microsoft.com/windows/terminal/customize-settings/profile-general>

use std::ops::Range;

use serde::Serialize;
use serde_json::ser::PrettyFormatter;
use serde_json::{Map, Serializer, Value};

/// Lo que se pone en el perfil. `None`: lo que tenga el perfil por defecto o, si no tiene nada, nada.
pub type Key = (&'static str, Option<Value>);

/// Pone `keys` en el perfil `guid`, y lo crea si no está. `None`: ya estaba así.
pub fn with_profile(text: &str, guid: &str, keys: &[Key]) -> Result<Option<String>, String> {
    let json = plain(text);
    let old = parse(&json)?;
    let list = List::find(&json)?;
    let mine = list.items.iter().position(|item| is_profile(&json[item.clone()], guid));
    let now = mine.map(|at| json[list.items[at].clone()].to_owned());
    let mut profile = Map::from_iter([("guid".into(), guid.into())]);
    if let Some(Ok(Value::Object(now))) = now.as_deref().map(serde_json::from_str) {
        profile = now;
    }
    let before = profile.clone();
    let default = default_profile(&old, guid);
    for (key, value) in keys {
        let value = value.as_ref().or_else(|| default?.get(*key));
        match (value, profile.get_mut(*key)) {
            // De un grupo, como la letra, se cambia solo lo que se dice; con `null`, se quita.
            (Some(Value::Object(new)), old) => {
                let mut group = old.and_then(|old| old.as_object().cloned()).unwrap_or_default();
                let default = default.and_then(|default| default.get(*key));
                for (part, value) in new {
                    let value = if value.is_null() { default.and_then(|d| d.get(part)) } else { Some(value) };
                    match value {
                        Some(value) => group.insert(part.clone(), value.clone()),
                        None => group.remove(part),
                    };
                }
                if group.is_empty() {
                    profile.remove(*key)
                } else {
                    profile.insert((*key).into(), group.into())
                };
            }
            (Some(value), _) => {
                profile.insert((*key).into(), value.clone());
            }
            (None, _) => {
                profile.remove(*key);
            }
        }
    }
    if mine.is_some() && profile == before {
        return Ok(None);
    }
    let profile = Value::Object(profile);
    let end_of_line = if text.contains("\r\n") { "\r\n" } else { "\n" };
    // Con el mismo margen que los demás.
    let model = list.items.first().map_or(list.inside, |item| item.start);
    let line = text[..model].rfind('\n').map_or(0, |at| at + 1);
    let indent: String = text[line..].chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
    let written = pretty(&profile).replace('\n', &format!("{end_of_line}{indent}"));
    let new = match (mine, list.items.last()) {
        (Some(at), _) => replaced(text, list.items[at].clone(), &written),
        (None, Some(last)) => {
            // En su propia línea, para que el comentario que lleve detrás el último siga siendo suyo.
            let rest = &json[last.end..];
            let line = rest.find('\n').unwrap_or(rest.len());
            let alone = rest[..line].trim().is_empty();
            let at = last.end + if alone { rest[..line].trim_end_matches('\r').len() } else { 0 };
            let new = replaced(text, at..at, &format!("{end_of_line}{indent}{written}"));
            let has_comma = alone && text[last.end..].trim_start().starts_with(',');
            if has_comma { new } else { replaced(&new, last.end..last.end, ",") }
        }
        (None, None) => {
            let (before, after) = list.around;
            replaced(text, list.inside..list.inside, &format!("{before}{written}{after}"))
        }
    };
    // Lo demás tiene que seguir como estaba.
    let now = parse(&plain(&new))?;
    if find(&now, guid) != Some(&profile) || others(now, guid) != others(old, guid) {
        return Err("está escrito de una forma que no se puede cambiar con seguridad".into());
    }
    Ok(Some(new))
}

/// Quita el perfil `guid`. `None`: no estaba.
pub fn without_profile(text: &str, guid: &str) -> Result<Option<String>, String> {
    let json = plain(text);
    let old = parse(&json)?;
    let items = List::find(&json)?.items;
    let Some(at) = items.iter().position(|item| is_profile(&json[item.clone()], guid)) else { return Ok(None) };
    let mut new = text.to_owned();
    let item = items[at].clone();
    // La coma que lo separa del siguiente o, si es el último, la que lo separa del anterior.
    let comma = |from: usize| json[from..].find(',').map(|n| from + n);
    let (start, end) = (text[..item.start].trim_end().len(), item.end);
    if let Some(comma) = comma(end).filter(|_| at + 1 < items.len()) {
        new.replace_range(start..comma + 1, "");
    } else {
        new.replace_range(start..end, "");
        if let Some(comma) = at.checked_sub(1).and_then(|before| comma(items[before].end)) {
            new.replace_range(comma..comma + 1, "");
        }
    }
    let now = parse(&plain(&new))?;
    if find(&now, guid).is_some() || others(now, guid) != others(old, guid) {
        return Err("está escrito de una forma que no se puede cambiar con seguridad".into());
    }
    Ok(Some(new))
}

/// Dónde está la lista de perfiles.
struct List {
    items: Vec<Range<usize>>,
    /// Donde va el primero si no hay ninguno, y lo que hay que escribir alrededor si tampoco hay lista.
    inside: usize,
    around: (&'static str, &'static str),
}

impl List {
    fn find(json: &str) -> Result<Self, String> {
        let root = json.find('{').ok_or("no es el archivo de ajustes de Windows Terminal")?;
        let child = |start: usize, name: &str| {
            let found = children(json, start).into_iter().rfind(|(key, _)| key == name);
            found.map(|(_, at)| at.start)
        };
        let none = |start: usize, around| Self { items: Vec::new(), inside: start + 1, around };
        let Some(profiles) = child(root, "profiles") else {
            return Ok(none(root, ("\"profiles\": {\"list\": [", "]},")));
        };
        // Las versiones antiguas ponían la lista directamente.
        let list = if json[profiles..].starts_with('[') { Some(profiles) } else { child(profiles, "list") };
        let Some(list) = list else { return Ok(none(profiles, ("\"list\": [", "],"))) };
        let items = children(json, list).into_iter().map(|(_, at)| at).collect();
        Ok(Self { items, inside: list + 1, around: ("", "") })
    }
}

/// Lo que hay dentro del objeto o de la lista que empieza en `start`, con su nombre si lo tiene.
fn children(json: &str, start: usize) -> Vec<(String, Range<usize>)> {
    let mut all = Vec::new();
    let (mut depth, mut in_text, mut escaped) = (0, false, false);
    let (mut key, mut from) = (String::new(), start + 1);
    for (i, byte) in json.bytes().enumerate().skip(start) {
        if in_text {
            in_text = escaped || byte != b'"';
            escaped = !escaped && byte == b'\\';
            continue;
        }
        match byte {
            b'"' => in_text = true,
            b'{' | b'[' => depth += 1,
            b':' if depth == 1 => {
                key = serde_json::from_str(json[from..i].trim()).unwrap_or_default();
                from = i + 1;
            }
            b',' | b'}' | b']' if depth == 1 => {
                let value = &json[from..i];
                let start = from + value.len() - value.trim_start().len();
                if !value.trim().is_empty() {
                    all.push((std::mem::take(&mut key), start..start + value.trim().len()));
                }
                from = i + 1;
                if byte != b',' {
                    break;
                }
            }
            b'}' | b']' => depth -= 1,
            _ => {}
        }
    }
    all
}

/// El mismo texto, con espacios en lugar de los comentarios y de las comas que sobran: así lo entiende
/// cualquiera y cada cosa sigue en su sitio.
fn plain(text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let blank = |bytes: &mut [u8]| bytes.iter_mut().filter(|b| !b.is_ascii_whitespace()).for_each(|b| *b = b' ');
    if bytes.starts_with("\u{feff}".as_bytes()) {
        blank(&mut bytes[..3]);
    }
    let mut comma = None;
    let mut i = 0;
    while i < bytes.len() {
        let rest = &bytes[i..];
        let end = |len: Option<usize>| len.map_or(bytes.len(), |len| i + len);
        match rest {
            [b'"', ..] => {
                let mut escaped = false;
                let close = rest[1..].iter().position(|b| {
                    let found = !escaped && *b == b'"';
                    escaped = !escaped && *b == b'\\';
                    found
                });
                i = end(close.map(|n| n + 2));
                comma = None;
            }
            [b'/', b'/', ..] => {
                let end = end(rest.iter().position(|b| *b == b'\n'));
                blank(&mut bytes[i..end]);
                i = end;
            }
            [b'/', b'*', ..] => {
                let end = end(rest[2..].windows(2).position(|b| b == b"*/").map(|n| n + 4));
                blank(&mut bytes[i..end]);
                i = end;
            }
            [byte, ..] => {
                match byte {
                    b',' => comma = Some(i),
                    b'}' | b']' => {
                        if let Some(comma) = comma.take() {
                            bytes[comma] = b' ';
                        }
                    }
                    byte if byte.is_ascii_whitespace() => {}
                    _ => comma = None,
                }
                i += 1;
            }
            [] => break,
        }
    }
    String::from_utf8(bytes).unwrap_or_default()
}

fn parse(json: &str) -> Result<Value, String> {
    serde_json::from_str(json).map_err(|e| format!("tiene un error: {e}"))
}

fn is_profile(json: &str, guid: &str) -> bool {
    serde_json::from_str(json).is_ok_and(|profile| has_guid(&profile, guid))
}

fn has_guid(profile: &Value, guid: &str) -> bool {
    profile.get("guid").and_then(Value::as_str).is_some_and(|id| id.eq_ignore_ascii_case(guid))
}

fn profiles(settings: &Value) -> Option<&Vec<Value>> {
    let profiles = settings.get("profiles")?;
    profiles.as_array().or_else(|| profiles.get("list")?.as_array())
}

fn find<'a>(settings: &'a Value, guid: &str) -> Option<&'a Value> {
    profiles(settings)?.iter().find(|profile| has_guid(profile, guid))
}

/// El perfil que se abre si no se dice otro, por su número o por su nombre.
fn default_profile<'a>(settings: &'a Value, mine: &str) -> Option<&'a Value> {
    let default = settings.get("defaultProfile")?.as_str()?;
    let named = |profile: &&Value| profile.get("name").and_then(Value::as_str) == Some(default);
    let found = find(settings, default).or_else(|| profiles(settings)?.iter().find(named))?;
    (!has_guid(found, mine)).then_some(found)
}

/// Los ajustes sin el perfil `guid`, para compararlos.
fn others(mut settings: Value, guid: &str) -> Value {
    let Some(profiles) = settings.get_mut("profiles") else { return settings };
    let list = if profiles.is_array() { Some(&mut *profiles) } else { profiles.get_mut("list") };
    if let Some(list) = list.and_then(Value::as_array_mut) {
        list.retain(|profile| !has_guid(profile, guid));
        // Una lista vacía es lo mismo que ninguna.
        if list.is_empty()
            && let Some(profiles) = profiles.as_object_mut()
        {
            profiles.remove("list");
        }
    }
    if settings["profiles"].as_object().is_some_and(Map::is_empty) {
        settings.as_object_mut().and_then(|all| all.remove("profiles"));
    }
    settings
}

fn replaced(text: &str, at: Range<usize>, new: &str) -> String {
    let mut text = text.to_owned();
    text.replace_range(at, new);
    text
}

/// Con cuatro espacios de margen, como lo escribe Windows Terminal.
fn pretty(value: &Value) -> String {
    let mut out = Vec::new();
    let done = value.serialize(&mut Serializer::with_formatter(&mut out, PrettyFormatter::with_indent(b"    ")));
    done.ok().and_then(|()| String::from_utf8(out).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const GUID: &str = "{0c5cb1f6-0000-4000-8000-000000000001}";

    /// Como lo deja Windows Terminal, con lo que añade la gente.
    const SETTINGS: &str = r#"{
    "$help": "https://aka.ms/terminal-documentation", // no es un comentario: "//"
    "defaultProfile": "{61C54BBD-c2c6-5271-96e7-009a87ff44bf}",
    /* dos
       líneas, con "comillas" y una llave } */
    "profiles":
    {
        "defaults": { "opacity": 90, },
        "list":
        [
            {
                "guid": "{61c54bbd-c2c6-5271-96e7-009a87ff44bf}",
                "name": "Windows PowerShell \" [,]", // el mío
                "colorScheme": "Papel",
                "font": { "face": "Fira Code" }
            },
            { "guid": "{0caa0dad-35be-5f56-a8ff-afceeeaa6101}", "name": "CMD", "hidden": false }, // coma
        ]
    },
    "schemes": []
}
"#;

    fn keys(size: u8) -> [Key; 4] {
        [
            ("name", Some("Música".into())),
            ("font", Some(json!({ "size": size, "face": null }))),
            ("colorScheme", None),
            ("backgroundImage", None),
        ]
    }

    fn profile(text: &str) -> Value {
        find(&parse(&plain(text)).unwrap(), GUID).cloned().unwrap()
    }

    #[test]
    fn a_profile_is_added_and_the_rest_stays_as_it_was() {
        for text in [SETTINGS.to_owned(), format!("\u{feff}{}", SETTINGS.replace('\n', "\r\n"))] {
            let new = with_profile(&text, GUID, &keys(12)).unwrap().unwrap();
            // Todas las líneas de antes siguen, en su orden.
            let mut lines = new.lines();
            assert!(text.lines().all(|line| lines.any(|new| new == line)), "{new}");
            assert_eq!(text.contains("\r\n"), new.lines().count() == new.matches("\r\n").count());
            // La letra y los colores son los del perfil por defecto si no se dice otra cosa.
            let font = json!({ "face": "Fira Code", "size": 12 });
            let expected = json!({ "guid": GUID, "name": "Música", "font": font, "colorScheme": "Papel" });
            assert_eq!(profile(&new), expected);
            assert!(new.contains("\n            {\n                \"colorScheme\"") || new.contains("\r\n"), "{new}");
            // Quitarlo lo deja como al principio.
            let back = without_profile(&new, GUID).unwrap().unwrap();
            assert_eq!(parse(&plain(&back)).unwrap(), parse(&plain(&text)).unwrap());
            assert_eq!(back.matches("//").count(), text.matches("//").count());
            assert_eq!(without_profile(&back, GUID), Ok(None));
        }
    }

    #[test]
    fn changing_it_keeps_what_others_put_in_it() {
        let text = with_profile(SETTINGS, GUID, &keys(12)).unwrap().unwrap();
        assert_eq!(with_profile(&text, GUID, &keys(12)), Ok(None));
        // La persona añade algo desde los ajustes de la terminal.
        let text = text.replace("\"size\": 12", "\"size\": 12, \"weight\": \"bold\"");
        let new = with_profile(&text, &GUID.to_uppercase(), &keys(20)).unwrap().unwrap();
        assert_eq!(profile(&new)["font"], json!({ "face": "Fira Code", "size": 20, "weight": "bold" }));
        assert_eq!(new.matches(GUID).count(), 1);
        // Lo que se deja de pedir se va.
        let image = [("backgroundImage", Some(Value::from("C:\\a \"b\".png")))];
        let with = with_profile(&new, GUID, &image).unwrap().unwrap();
        assert_eq!(profile(&with)["backgroundImage"], "C:\\a \"b\".png");
        let new = with_profile(&with, GUID, &keys(20)).unwrap().unwrap();
        assert_eq!(profile(&new).get("backgroundImage"), None);
    }

    #[test]
    fn every_way_of_writing_the_list_works() {
        for text in [
            "{}",
            "{ \"theme\": \"dark\" }",
            "{ \"profiles\": {} }",
            "{ \"profiles\": { \"defaults\": {} } }",
            "{ \"profiles\": { \"list\": [] }, }",
            "{ \"profiles\": [] }",
            "// solo\n{ \"profiles\": [ { \"guid\": \"{a}\" } ] }",
            "{ \"profiles\": { \"list\": [ { \"guid\": \"{a}\" }, /* , */ ] } }",
        ] {
            let new = with_profile(text, GUID, &keys(9)).unwrap().unwrap();
            assert_eq!(profile(&new)["font"], json!({ "size": 9 }), "{new}");
            let back = without_profile(&new, GUID).unwrap().unwrap();
            let same = |text: &str| others(parse(&plain(text)).unwrap(), GUID);
            assert_eq!(same(&back), same(text), "{back}");
        }
        // El primero de varios.
        let text = format!("{{ \"profiles\": [ {{ \"guid\": \"{GUID}\" }}, {{ \"guid\": \"{{b}}\" }} ] }}");
        assert_eq!(without_profile(&text, GUID).unwrap().unwrap(), "{ \"profiles\": [ { \"guid\": \"{b}\" } ] }");
    }

    #[test]
    fn a_broken_file_is_left_alone() {
        for text in ["", "hola", "{ \"profiles\": ", "[1]", "{ \"profiles\": { \"list\": 3 } }", "{ \"profiles\": 3 }"]
        {
            assert!(with_profile(text, GUID, &keys(9)).is_err(), "{text}");
        }
    }
}
