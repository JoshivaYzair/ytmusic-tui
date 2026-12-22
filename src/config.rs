//! Configuración en TOML. Los valores por defecto son `config/default.toml`, incluido en
//! el ejecutable; el archivo del usuario se superpone a ellos.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use ratatui::style::Color;
use serde::Deserialize;
use toml::{Table, Value};

use crate::keys::{Action, Key, KeyMap};
use crate::player::Repeat;
use crate::theme::{Colors, Theme};

pub const DEFAULT: &str = include_str!("../config/default.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    theme: RawTheme,
    ui: Ui,
    player: Player,
    audio: Audio,
    visualizer: Visualizer,
    cache: Cache,
    keys: Table,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    name: String,
    background: Option<String>,
    text: Option<String>,
    dim: Option<String>,
    accent: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ui {
    pub show_covers: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    pub initial_volume: u8,
    pub volume_step: u8,
    pub seek_seconds: u32,
    pub refresh_ms: u32,
    pub shuffle: bool,
    pub repeat: Repeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Low,
    Normal,
    High,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audio {
    pub quality: Quality,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Visualizer {
    pub enabled: bool,
    pub height: u16,
    pub fps: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cache {
    pub pages: usize,
}

#[derive(Debug)]
pub struct Config {
    pub theme: Theme,
    pub colors: Colors,
    pub ui: Ui,
    pub player: Player,
    pub audio: Audio,
    pub visualizer: Visualizer,
    pub cache: Cache,
    pub keys: KeyMap,
}

impl Config {
    /// `user` son los cambios sobre los valores por defecto; vacío, solo estos.
    pub fn parse(user: &str) -> Result<Self, String> {
        let mut table: Table = DEFAULT.parse().map_err(|e| format!("default.toml: {e}"))?;
        let mut user: Table = user.parse().map_err(|e: toml::de::Error| e.to_string())?;
        // La versión 0.1 escribía esta opción, que nunca llegó a usarse.
        if let Some(Value::Table(cache)) = user.get_mut("cache") {
            cache.remove("max_mb");
        }
        merge(&mut table, user);
        let raw: Raw = table.try_into().map_err(|e: toml::de::Error| e.to_string())?;

        let color = |name: &str, text: &Option<String>| {
            let parse =
                |t: &String| t.parse::<Color>().map_err(|_| format!("theme.{name}: color desconocido: \"{t}\""));
            text.as_ref().map(parse).transpose()
        };
        let colors = Colors {
            background: color("background", &raw.theme.background)?,
            text: color("text", &raw.theme.text)?,
            dim: color("dim", &raw.theme.dim)?,
            accent: color("accent", &raw.theme.accent)?,
        };
        let theme = Theme::find(&raw.theme.name).ok_or_else(|| {
            let names = Theme::ALL.map(|t| t.name).join(", ");
            format!("theme.name: tema desconocido: \"{}\". Hay: {names}", raw.theme.name)
        })?;
        let (p, v) = (&raw.player, &raw.visualizer);
        for (name, ok, range) in [
            ("player.initial_volume", p.initial_volume <= 100, "0-100"),
            ("player.volume_step", (1..=100).contains(&p.volume_step), "1-100"),
            ("player.seek_seconds", (1..=600).contains(&p.seek_seconds), "1-600"),
            ("player.refresh_ms", (250..=5000).contains(&p.refresh_ms), "250-5000"),
            ("visualizer.height", (2..=20).contains(&v.height), "2-20"),
            ("visualizer.fps", (5..=60).contains(&v.fps), "5-60"),
            ("cache.pages", raw.cache.pages <= 200, "0-200"),
        ] {
            if !ok {
                return Err(format!("{name}: debe estar entre {range}"));
            }
        }
        Ok(Self {
            theme: theme.with(&colors),
            colors,
            keys: key_map(&raw.keys)?,
            ui: raw.ui,
            player: raw.player,
            audio: raw.audio,
            visualizer: raw.visualizer,
            cache: raw.cache,
        })
    }

    /// Lee el archivo; si no existe, lo crea con los valores por defecto. No poder
    /// crearlo (carpeta de solo lectura) no impide arrancar.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    let _ = fs::create_dir_all(dir).and_then(|()| fs::write(path, template()));
                }
                String::new()
            }
            text => text.map_err(|e| format!("{}: {e}", path.display()))?,
        };
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn next_theme(&mut self) {
        self.theme = self.theme.next().with(&self.colors);
    }
}

/// Una opción cambiada con el teclado, que se guarda en el archivo.
#[derive(Debug, PartialEq, Eq)]
pub struct Setting {
    pub section: &'static str,
    pub key: &'static str,
    /// Tal como se escribe en TOML.
    pub value: String,
}

/// Guarda una opción en el archivo sin tocar las demás líneas.
pub fn save(path: &Path, setting: &Setting) -> Result<(), String> {
    // Se lee otra vez: puede haber cambiado desde que se abrió la aplicación.
    let text = match read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => template(),
        text => text.map_err(|e| e.to_string())?,
    };
    let text = with(&text, setting);
    Config::parse(&text)?;
    // Válido no quiere decir que haya quedado donde debía.
    let table = |text: &str| text.parse::<Table>().map_err(|e| e.to_string());
    let Setting { section, key, value } = setting;
    let wanted = table(&format!("{key} = {value}"))?;
    if table(&text)?.get(*section).and_then(|s| s.get(key)) != wanted.get(*key) {
        return Err(format!("[{section}] está escrito de otra forma en el archivo"));
    }
    fs::write(path, text).map_err(|e| e.to_string())
}

fn with(text: &str, Setting { section, key, value }: &Setting) -> String {
    let mut new = format!("{key} = {value}");
    let header = format!("[{section}]");
    let end_of_line = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<&str> = text.lines().collect();
    if let Some(at) = lines.iter().position(|l| l.trim_start().starts_with(&header)) {
        let start = at + 1;
        let is_header = |l: &&str| l.trim_start().starts_with('[');
        let end = lines[start..].iter().position(is_header).map_or(lines.len(), |n| start + n);
        let find = |prefix: &[char]| {
            let is_key = |l: &&str| l.split_once('=').is_some_and(|(k, _)| k.trim_start_matches(prefix).trim() == *key);
            lines[start..end].iter().position(is_key).map(|n| start + n)
        };
        // Si la opción sigue comentada, como en el archivo recién creado, se activa.
        if let Some(at) = find(&[]).or_else(|| find(&['#', ' '])) {
            let old = lines[at].split_once('=').map_or("", |(_, old)| old);
            // El comentario que hubiera detrás se queda, con su separación.
            if let Some(comment) = old.find(" #") {
                new.push_str(&old[old[..comment].trim_end().len()..]);
            }
            lines[at] = &new;
        } else {
            lines.insert(start, &new);
        }
    } else {
        lines.extend(["", &header, &new]);
    }
    lines.iter().flat_map(|l| [*l, end_of_line]).collect()
}

/// El Bloc de notas de Windows puede guardar con una marca (BOM) al principio.
fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map(|text| text.trim_start_matches('\u{feff}').to_owned())
}

/// Los valores por defecto, comentados: así una versión nueva puede cambiarlos.
fn template() -> String {
    let comment = |line: &str| {
        let value = !line.is_empty() && !line.starts_with(['#', '[']);
        format!("{}{line}\n", if value { "# " } else { "" })
    };
    DEFAULT.lines().map(comment).collect()
}

fn merge(base: &mut Table, over: Table) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(Value::Table(b)), Value::Table(o)) => merge(b, o),
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

fn key_map(table: &Table) -> Result<KeyMap, String> {
    if let Some(name) = table.keys().find(|n| !Action::ALL.iter().any(|(_, a, _)| a == n)) {
        return Err(format!("keys.{name}: acción desconocida"));
    }
    let mut map = KeyMap::default();
    for (action, name, _) in Action::ALL {
        let value = table.get(*name).ok_or_else(|| format!("keys.{name}: falta"))?;
        let keys = match value {
            Value::Array(list) => list.as_slice(),
            one => std::slice::from_ref(one),
        };
        for key in keys {
            let text = key.as_str().ok_or_else(|| format!("keys.{name}: se esperaba texto"))?;
            let key = Key::parse(text).map_err(|e| format!("keys.{name}: {e}"))?;
            map.bind(key, *action).map_err(|e| format!("keys: {e}"))?;
        }
    }
    Ok(map)
}

/// `%APPDATA%\ytmusic-tui\config.toml`, `~/Library/Application Support/...` o
/// `$XDG_CONFIG_HOME/...`.
pub fn default_path() -> Option<PathBuf> {
    let var = |name| env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    dir.map(|d| d.join("ytmusic-tui").join("config.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::{KeyCode, KeyEvent};

    #[test]
    fn defaults_are_valid() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.player.initial_volume, 70);
        assert!(!c.ui.show_covers);
    }

    #[test]
    fn user_values_override_only_what_they_name() {
        let c = Config::parse("[theme]\naccent = \"red\"\n[keys]\nnext = [\"j\", \"f5\"]").unwrap();
        assert_eq!(c.theme.accent().fg, Some(Color::Red));
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('j'))), Some(Action::Next));
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('n'))), None);
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('p'))), Some(Action::Previous));
    }

    #[test]
    fn the_file_lists_every_theme() {
        assert!(Theme::ALL.iter().all(|t| DEFAULT.contains(&format!("\"{}\"", t.name))));
        assert_eq!(Config::parse("").unwrap().theme.name, Theme::ALL[0].name);
    }

    #[test]
    fn single_colors_survive_a_change_of_theme() {
        let mut c = Config::parse("[theme]\nname = \"nord\"\naccent = \"red\"").unwrap();
        let nord = c.theme;
        c.next_theme();
        assert_eq!((nord.accent().fg, c.theme.accent().fg), (Some(Color::Red), Some(Color::Red)));
        assert_ne!(nord.background, c.theme.background);
    }

    fn theme(name: &str) -> Setting {
        Setting { section: "theme", key: "name", value: format!("\"{name}\"") }
    }

    #[test]
    fn the_theme_is_saved_without_touching_anything_else() {
        for (before, after) in [
            ("", "\n[theme]\nname = \"nord\"\n"),
            ("[keys]\nnext = \"j\"", "[keys]\nnext = \"j\"\n\n[theme]\nname = \"nord\"\n"),
            // El archivo de la versión 0.3.0, que no tenía temas.
            ("[theme]\n# text = \"red\"\n\n[ui]\n", "[theme]\nname = \"nord\"\n# text = \"red\"\n\n[ui]\n"),
            ("[theme]\r\n# hola\r\n#name = \"x\"\r\n", "[theme]\r\n# hola\r\nname = \"nord\"\r\n"),
            ("[theme]\n# name = \"a\"\nname=\"claro\"  # mío\n", "[theme]\n# name = \"a\"\nname = \"nord\"  # mío\n"),
        ] {
            assert_eq!(with(before, &theme("nord")), after);
        }
        let saved = with(&template(), &theme("nord"));
        assert_eq!(Config::parse(&saved).unwrap().theme.name, "nord");
        assert_eq!(saved.lines().zip(template().lines()).filter(|(a, b)| a != b).count(), 1);
    }

    #[test]
    fn saving_an_option_keeps_its_comment() {
        let on = Setting { section: "visualizer", key: "enabled", value: "true".into() };
        let saved = with(&template(), &on);
        assert!(saved.contains("\nenabled = true             # barras"), "{saved}");
        assert!(Config::parse(&saved).unwrap().visualizer.enabled);
        // Un archivo anterior a la versión 0.3.2 no tiene la sección.
        let saved = with("[ui]\n", &on);
        assert!(Config::parse(&saved).unwrap().visualizer.enabled, "{saved}");
    }

    #[test]
    fn a_file_that_cannot_be_changed_safely_is_left_alone() {
        let path = env::temp_dir().join(format!("ytmusic-tui-theme-{}.toml", std::process::id()));
        for text in ["theme = { name = \"claro\" }\n", "[theme]\nname = \"nord\"\n[theme\n"] {
            fs::write(&path, text).unwrap();
            assert!(save(&path, &theme("verde")).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
        }
        fs::write(&path, "\u{feff}[theme]\nname = \"claro\"\n").unwrap();
        save(&path, &theme("verde")).unwrap();
        assert_eq!(Config::load(&path).unwrap().theme.name, "verde");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_file_written_by_version_0_1_still_works() {
        let c = Config::parse("[cache]\nmax_mb = 32\n[player]\ninitial_volume = 70").unwrap();
        assert_eq!(c.cache.pages, 20);
    }

    #[test]
    fn mistakes_are_named() {
        for (toml, expected) in [
            ("[player]\nvolumen = 3", "volumen"),
            ("[player]\ninitial_volume = 101", "initial_volume"),
            ("[player]\nrefresh_ms = 10", "refresh_ms"),
            ("[visualizer]\nfps = 0", "visualizer.fps"),
            ("[theme]\naccent = \"verde\"", "theme.accent"),
            ("[theme]\nname = \"azul\"", "tokyo-night"),
            ("[keys]\nbailar = \"b\"", "bailar"),
            ("[keys]\nnext = \"p\"", "previous"),
            ("[keys", "TOML"),
        ] {
            let err = Config::parse(toml).unwrap_err();
            assert!(err.contains(expected), "{toml:?} -> {err}");
        }
    }

    #[test]
    fn a_missing_file_is_created_and_read_back() {
        let dir = env::temp_dir().join(format!("ytmusic-tui-test-{}", std::process::id()));
        let path = dir.join("sub").join("config.toml");
        Config::load(&path).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("\n[player]\n") && written.contains("\n# initial_volume = 70"));
        assert!(written.parse::<Table>().unwrap().values().all(|t| t.as_table().unwrap().is_empty()));
        fs::write(&path, "\u{feff}[player]\ninitial_volume = 5\n").unwrap();
        assert_eq!(Config::load(&path).unwrap().player.initial_volume, 5);
        fs::remove_dir_all(&dir).unwrap();
    }
}
