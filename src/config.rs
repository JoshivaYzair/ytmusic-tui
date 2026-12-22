//! Configuración en TOML. Los valores por defecto son `config/default.toml`, incluido en
//! el ejecutable; el archivo del usuario se superpone a ellos.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use ratatui::style::Color;
use serde::Deserialize;
use toml::{Table, Value};

use crate::keys::{Action, Key, KeyMap};
use crate::player::Repeat;

pub const DEFAULT: &str = include_str!("../config/default.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    theme: RawTheme,
    ui: Ui,
    player: Player,
    audio: Audio,
    cache: Cache,
    keys: Table,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTheme {
    background: String,
    text: String,
    dim: String,
    accent: String,
}

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub background: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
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
pub struct Cache {
    pub pages: usize,
}

#[derive(Debug)]
pub struct Config {
    pub theme: Theme,
    pub ui: Ui,
    pub player: Player,
    pub audio: Audio,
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

        let color = |name: &str, text: &str| {
            text.parse::<Color>().map_err(|_| format!("theme.{name}: color desconocido: \"{text}\""))
        };
        let theme = Theme {
            background: color("background", &raw.theme.background)?,
            text: color("text", &raw.theme.text)?,
            dim: color("dim", &raw.theme.dim)?,
            accent: color("accent", &raw.theme.accent)?,
        };
        let p = &raw.player;
        for (name, ok, range) in [
            ("initial_volume", p.initial_volume <= 100, "0-100"),
            ("volume_step", (1..=100).contains(&p.volume_step), "1-100"),
            ("seek_seconds", (1..=600).contains(&p.seek_seconds), "1-600"),
            ("refresh_ms", (250..=5000).contains(&p.refresh_ms), "250-5000"),
        ] {
            if !ok {
                return Err(format!("player.{name}: debe estar entre {range}"));
            }
        }
        if raw.cache.pages > 200 {
            return Err("cache.pages: debe estar entre 0-200".into());
        }
        Ok(Self {
            theme,
            keys: key_map(&raw.keys)?,
            ui: raw.ui,
            player: raw.player,
            audio: raw.audio,
            cache: raw.cache,
        })
    }

    /// Lee el archivo; si no existe, lo crea con los valores por defecto. No poder
    /// crearlo (carpeta de solo lectura) no impide arrancar.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(dir) = path.parent() {
                    let _ = fs::create_dir_all(dir).and_then(|()| fs::write(path, template()));
                }
                String::new()
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        // El Bloc de notas de Windows puede guardar con BOM.
        Self::parse(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{}: {e}", path.display()))
    }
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
        assert_eq!(c.theme.accent, Color::Red);
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('j'))), Some(Action::Next));
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('n'))), None);
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('p'))), Some(Action::Previous));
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
            ("[theme]\naccent = \"verde\"", "theme.accent"),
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
