//! Configuración en TOML. Los valores por defecto son `config/default.toml`, incluido en
//! el ejecutable; encima van los del tema elegido y, encima de todo, los del archivo de la persona.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::Deserialize;
use toml::{Table, Value};
use unicode_width::UnicodeWidthStr;

use crate::art::{self, Kind};
use crate::command;
use crate::design::map::What;
use crate::keys::{Action, Key, KeyMap};
use crate::layout::{Animations, Bars, Layout, Lyrics, Pick, Scene, Symbols, Transitions, Volume, check_characters};
use crate::player::Repeat;
use crate::scene;
use crate::sections::Sections;
use crate::theme::{self, BUILT_IN, Theme};

pub const DEFAULT: &str = include_str!("../config/default.toml");

/// La carpeta de las imágenes de fondo, junto a la de los temas.
pub const BACKGROUNDS: &str = "fondos";
/// Las secciones que puede llevar un tema: todo lo que es aspecto.
const LOOK: [&str; 15] = [
    "theme",
    "layout",
    "sections",
    "names",
    "icons",
    "symbols",
    "animations",
    "transitions",
    "visualizer",
    "volume",
    "lyrics",
    "background",
    "scene",
    "font",
    "search",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    theme: Table,
    layout: Layout,
    sections: Table,
    names: Table,
    icons: Table,
    symbols: Symbols,
    animations: Animations,
    transitions: Transitions,
    ui: Ui,
    search: Search,
    player: Player,
    audio: Audio,
    visualizer: Visualizer,
    volume: Volume,
    lyrics: Lyrics,
    background: Background,
    scene: Scene,
    window: Window,
    font: Font,
    cache: Cache,
    keys: Table,
    shortcuts: Shortcuts,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Shortcuts {
    /// Cada una, una tecla y su orden: `f5 = /play rock r`.
    list: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ui {
    /// Fotogramas por segundo de todo lo que se mueve.
    pub fps: u32,
    pub show_covers: bool,
    /// Filas que ocupa cada canción en una lista, con su portada al lado; 0, una y sin portada.
    pub list_covers: u16,
    pub sharp_images: bool,
    /// Se puede pulsar con el ratón.
    pub mouse: bool,
    pub for_you: bool,
}

/// El buscador, que se abre encima de lo demás o en su barra.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    /// En un cuadro en el centro; si no, en la barra.
    pub center: bool,
    pub width: u16,
    pub rows: u16,
    /// Pide sugerencias a YouTube Music mientras se escribe.
    pub online: bool,
    pub dim: bool,
    /// La barra se ve siempre, en su lado de `[layout]`. Si no se busca en el centro, también.
    pub bar: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Player {
    /// Una canción suelta va seguida de otras parecidas.
    pub similar: bool,
    /// Al abrir, todo sigue donde se dejó.
    pub resume: bool,
    /// Las teclas multimedia, también con otra ventana delante.
    pub media_keys: bool,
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
    pub style: Pick<Bars>,
    pub height: u16,
    pub bar_width: u16,
    pub bar_gap: u16,
}

/// La imagen que se ve detrás de todo.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Background {
    /// Vacío, ninguna. Sin la carpeta, se busca junto al archivo de configuración.
    pub image: String,
    pub strength: u8,
    pub fps: u32,
    /// En la ventana propia la pinta la terminal, con todos sus puntos.
    pub native: bool,
}

/// La ventana propia, en Windows.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub own: bool,
    /// De 20 a 100: con menos, se ve lo que hay detrás.
    pub opacity: u8,
    pub blur: bool,
    /// Como un monitor antiguo.
    pub retro: bool,
    /// El margen, en puntos.
    pub padding: u16,
}

/// El tipo de letra de la ventana propia: sin nombre, o con tamaño 0, el que traiga.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Font {
    pub name: String,
    pub size: u16,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cache {
    pub pages: usize,
}

#[derive(Debug)]
pub struct Config {
    pub theme: Theme,
    pub layout: Layout,
    pub sections: Sections,
    pub symbols: Symbols,
    pub animations: Animations,
    pub transitions: Transitions,
    pub ui: Ui,
    pub search: Search,
    pub player: Player,
    pub audio: Audio,
    pub visualizer: Visualizer,
    pub volume: Volume,
    pub lyrics: Lyrics,
    pub background: Background,
    pub scene: Scene,
    pub window: Window,
    pub font: Font,
    pub cache: Cache,
    pub keys: KeyMap,
    /// El archivo; sin él, los cambios duran hasta cerrar la aplicación.
    path: Option<PathBuf>,
    /// Los cambios sobre los valores por defecto que se están usando.
    text: String,
    /// Lo último que se leyó de cada archivo, para saber si han cambiado: el de configuración y
    /// después los de los temas que se usan, empezando por el elegido.
    read: Vec<(PathBuf, String)>,
}

impl Config {
    /// `user` son los cambios sobre los valores por defecto; vacío, solo estos.
    pub fn parse(user: &str) -> Result<Self, String> {
        Self::build(user.into(), None)
    }

    fn build(text: String, path: Option<&Path>) -> Result<Self, String> {
        // Cada error dice de qué archivo es.
        let here = |e: String| path.map_or(e.clone(), |path| format!("{}: {e}", short(path)));
        let mut table: Table = DEFAULT.parse().map_err(|e| format!("default.toml: {e}"))?;
        let mut user = parse_toml(&text).map_err(here)?;
        forget_old(&mut user);
        keep_frames(&mut user);
        let chosen = |table: &Table| Some(table.get("theme")?.get("name")?.as_str()?.to_owned());
        let name = chosen(&user).or_else(|| chosen(&table)).unwrap_or_default();
        let mut read: Vec<_> = path.iter().map(|path| (path.to_path_buf(), text.clone())).collect();
        add_theme(&mut table, &name, path, path, &mut read)?;
        // Las teclas de la persona mandan sobre las de las acciones que no ha tocado.
        let keys = user.get("keys").and_then(Value::as_table).cloned().unwrap_or_default();
        merge_look(&mut table, user);
        let (raw, theme, sections) = check(table).map_err(here)?;
        Ok(Self {
            theme,
            keys: key_map(&raw.keys, &keys, &raw.shortcuts.list).map_err(here)?,
            layout: raw.layout,
            sections,
            symbols: raw.symbols,
            animations: raw.animations,
            transitions: raw.transitions,
            ui: raw.ui,
            search: raw.search,
            player: raw.player,
            audio: raw.audio,
            visualizer: raw.visualizer,
            volume: raw.volume,
            lyrics: raw.lyrics,
            background: raw.background,
            scene: raw.scene,
            window: raw.window,
            font: raw.font,
            cache: raw.cache,
            path: path.map(Path::to_owned),
            text,
            read,
        })
    }

    /// Lee el archivo; si no existe, lo crea con los valores por defecto. No poder
    /// crearlo (carpeta de solo lectura) no impide arrancar.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = match read(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let create = |dir| fs::create_dir_all(dir).and_then(|()| fs::write(path, template()));
                if path.parent().is_some_and(|dir| create(dir).is_ok()) { template() } else { String::new() }
            }
            text => text.map_err(|e| format!("{}: {e}", short(path)))?,
        };
        Self::build(text, Some(path))
    }

    /// Los valores por defecto, mientras el archivo tenga un error. No se escribe en él.
    pub fn without(path: &Path) -> Result<Self, String> {
        Self::build(String::new(), Some(path))
    }

    /// Vuelve a leer los archivos si alguno ha cambiado. `None`: siguen igual.
    pub fn reload(&mut self) -> Option<Result<(), String>> {
        let path = self.path.as_ref()?;
        let same = |(path, old): &(PathBuf, String)| match read(path) {
            Ok(text) => text == *old,
            Err(_) => old.is_empty(),
        };
        if self.read.iter().all(same) {
            return None;
        }
        Some(Self::load(path).map(|new| *self = new))
    }

    /// Cambia una opción, la guarda en el archivo y la aplica. Si solo falla guardarla, vale hasta
    /// cerrar la aplicación.
    pub fn set(&mut self, setting: &Setting) -> Result<(), String> {
        self.set_all(std::slice::from_ref(setting))
    }

    /// Lo mismo con varias que solo valen juntas.
    pub fn set_all(&mut self, settings: &[Setting]) -> Result<(), String> {
        let unsaved = |config: &Self| settings.iter().fold(config.text.clone(), |text, setting| with(&text, setting));
        let path = self.path.clone();
        let Some(path) = path else {
            *self = Self::build(unsaved(self), None)?;
            return Ok(());
        };
        let save = || {
            // Se lee otra vez: puede haber cambiado desde que se abrió la aplicación.
            let text = match read(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => template(),
                text => text.map_err(|e| e.to_string())?,
            };
            let text = settings.iter().try_fold(text, |text, setting| edit(&text, setting))?;
            let new = Self::build(text, Some(&path))?;
            fs::write(&path, &new.text).map_err(|e| e.to_string())?;
            Ok(new)
        };
        let saved = save();
        let failed = saved.as_ref().err().cloned();
        let mut new = saved.or_else(|_: String| Self::build(unsaved(self), Some(&path)))?;
        if failed.is_some() {
            // El archivo sigue como estaba.
            new.read[0].1.clone_from(&self.read[0].1);
        }
        *self = new;
        failed.map_or(Ok(()), Err)
    }

    /// Los temas que hay: los incluidos y los archivos de la carpeta `themes`.
    pub fn themes(&self) -> Vec<String> {
        let mut all: Vec<String> = BUILT_IN.iter().map(|(name, _)| (*name).into()).collect();
        let files = self.path.iter().flat_map(|path| fs::read_dir(folder(path)).into_iter().flatten().flatten());
        let own = files.map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e == "toml"));
        let own = own.filter_map(|path| path.file_stem()?.to_str().map(String::from));
        let mut own: Vec<String> = own.filter(|name| !all.contains(name)).collect();
        own.sort_unstable();
        all.append(&mut own);
        all
    }

    /// El archivo de la imagen de fondo, si hay una.
    pub fn background_file(&self) -> Option<PathBuf> {
        let image = &self.background.image;
        (!image.is_empty()).then(|| self.file_of(image))
    }

    /// La ruta de un archivo escrito en la configuración.
    pub fn file_of(&self, name: &str) -> PathBuf {
        // `with_file_name` deja como está una ruta completa.
        self.path.as_ref().map_or(name.into(), |path| path.with_file_name(name))
    }

    /// El archivo del dibujo que se mueve detrás, si es uno de la persona.
    pub fn scene_file(&self) -> Option<PathBuf> {
        let name = &self.scene.name;
        scene::is_file(name).then(|| self.file_of(name))
    }

    /// Las imágenes de la carpeta `fondos`, tal como se escriben en la configuración.
    pub fn backgrounds(&self) -> Vec<String> {
        self.files_like(BACKGROUNDS, &["jpg", "jpeg", "png", "gif"])
    }

    /// Las animaciones de la persona, tal como se escriben en la configuración.
    pub fn arts(&self, kind: Kind) -> Vec<String> {
        self.files_like(kind.folder(), &[art::FILE])
    }

    /// Escribe el archivo de una animación nueva, si no hay otra que se llame así. Devuelve cómo se escribe
    /// en la configuración.
    pub fn create_art(&self, kind: Kind, name: &str, text: &str) -> Result<String, String> {
        check_name(name)?;
        let file = format!("{}/{name}.{}", kind.folder(), art::FILE);
        if self.file_of(&file).exists() {
            return Err(format!("Ya hay una que se llama {name}"));
        }
        let folder = self.create_folder(kind.folder())?;
        write_text(&folder.join(format!("{name}.{}", art::FILE)), text)?;
        Ok(file)
    }

    /// Pone la guía de una clase de archivos junto a la configuración, y dice dónde está.
    pub fn write_guide(&self, kind: Kind) -> Result<PathBuf, String> {
        let (name, text) = art::guide(kind);
        let file = self.path.as_ref().ok_or(NO_FOLDER)?.with_file_name(name);
        write_text(&file, text)?;
        Ok(file)
    }

    fn files_like(&self, folder: &str, kinds: &[&str]) -> Vec<String> {
        let files = self.path.iter().flat_map(|path| fs::read_dir(path.with_file_name(folder)));
        let names = files.flatten().flatten().filter_map(|file| file.file_name().into_string().ok());
        let wanted = |name: &String| {
            let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase());
            kind.is_some_and(|kind| kinds.contains(&&*kind))
        };
        let mut all: Vec<String> = names.filter(wanted).map(|name| format!("{folder}/{name}")).collect();
        all.sort_unstable();
        all
    }

    /// Copia una imagen en la carpeta `fondos`, para que siga ahí aunque se borre o se mueva. Devuelve
    /// cómo se escribe en la configuración.
    pub fn import_background(&self, image: &Path) -> Result<String, String> {
        let folder = self.create_folder(BACKGROUNDS)?;
        let copy = || -> io::Result<String> {
            let none = || io::Error::from(io::ErrorKind::InvalidFilename);
            let (stem, kind) = (image.file_stem().ok_or_else(none)?, image.extension().ok_or_else(none)?);
            let (stem, kind) = (stem.to_str().ok_or_else(none)?, kind.to_str().ok_or_else(none)?);
            if image.parent().is_some_and(|from| same_file(from, &folder)) {
                return Ok(format!("{stem}.{kind}"));
            }
            let bytes = fs::read(image)?;
            for n in 1.. {
                let name = if n == 1 { format!("{stem}.{kind}") } else { format!("{stem}-{n}.{kind}") };
                match fs::read(folder.join(&name)) {
                    Ok(other) if other == bytes => return Ok(name),
                    Ok(_) => {}
                    Err(_) => return fs::write(folder.join(&name), &bytes).map(|()| name),
                }
            }
            unreachable!("siempre hay un nombre libre")
        };
        copy().map(|name| format!("{BACKGROUNDS}/{name}")).map_err(|e| format!("No se ha podido copiar la imagen: {e}"))
    }

    /// Crea una carpeta junto a la configuración y dice dónde está.
    pub fn create_folder(&self, name: &str) -> Result<PathBuf, String> {
        let folder = self.path.as_ref().ok_or(NO_FOLDER)?.with_file_name(name);
        fs::create_dir_all(&folder).map_err(|e| format!("No se ha podido crear la carpeta: {e}"))?;
        Ok(folder)
    }

    /// Lo que vale ahora una opción, tal como se escribiría en el buscador.
    pub fn value(&self, option: &Entry) -> String {
        let mut table: Table = DEFAULT.parse().unwrap_or_default();
        let path = self.path.as_deref();
        let _ = add_theme(&mut table, &self.theme.name, path, path, &mut Vec::new());
        let mut own = self.text.parse().unwrap_or_default();
        forget_old(&mut own);
        keep_frames(&mut own);
        merge_look(&mut table, own);
        fn plain(value: &Value) -> String {
            match value {
                Value::String(text) => text.clone(),
                Value::Boolean(on) => if *on { "sí" } else { "no" }.into(),
                Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join(", "),
                Value::Integer(n) => n.to_string(),
                _ => String::new(),
            }
        }
        table_at(&table, option.section).and_then(|section| section.get(option.key)).map(plain).unwrap_or_default()
    }

    /// El archivo del tema elegido, si no es uno de los incluidos.
    pub fn theme_file(&self) -> Option<&Path> {
        let (path, _) = self.read.get(1)?;
        (path.file_stem()?.to_str()? == self.theme.name).then_some(path)
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Si el archivo de configuración cambia este color, sea cual sea el tema.
    pub fn overrides(&self, color: &str) -> bool {
        self.has("theme", color)
    }

    /// Si el archivo de configuración pone esta opción.
    pub fn has(&self, section: &str, key: &str) -> bool {
        let table: Option<Table> = self.text.parse().ok();
        table.is_some_and(|t| table_at(&t, section).is_some_and(|section| section.contains_key(key)))
    }

    /// Cambia opciones del tema que se está usando: así, cada uno tiene su fondo. Las de un tema
    /// incluido van en un archivo que se llama como él y parte de él; borrándolo, vuelve a ser el de
    /// siempre.
    pub fn set_in_theme(&mut self, settings: &[Setting]) -> Result<(), String> {
        let Some(path) = &self.path else { return settings.iter().try_for_each(|setting| self.set(setting)) };
        let name = &self.theme.name;
        let file = folder(path).join(format!("{name}.toml"));
        let old = match read(&file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            text => Some(text.map_err(|e| format!("{}: {e}", short(&file)))?),
        };
        let start = || {
            format!(
                "# Lo que has cambiado del tema \"{name}\". Si borras este archivo, vuelve a ser el de siempre.\n\n\
                 [theme]\nbase = {}\n",
                quoted(name)
            )
        };
        let mut new = old.clone().unwrap_or_else(start);
        for setting in settings {
            new = edit(&new, setting)?;
        }
        fs::create_dir_all(folder(path)).and_then(|()| fs::write(&file, new)).map_err(|e| e.to_string())?;
        // La configuración manda sobre el tema: lo que pusiera ahí, lo taparía.
        let hidden = settings.iter().filter(|s| self.has(s.section, s.key));
        let hidden: Vec<_> = hidden.map(|s| Setting { section: s.section, key: s.key, value: None }).collect();
        let done = Self::load(path);
        let undo = |why: String| {
            // Lo que no vale no se queda en el archivo.
            let undone = old.as_ref().map_or_else(|| fs::remove_file(&file), |old| fs::write(&file, old));
            undone.map_or_else(|e| format!("{why} ({e})"), |()| why.clone())
        };
        *self = done.map_err(undo)?;
        hidden.iter().try_for_each(|setting| self.set(setting))
    }

    /// Crea un tema a partir del que se está usando y lo elige.
    pub fn create_theme(&mut self, name: &str) -> Result<(), String> {
        let path = self.path.as_ref().ok_or("no hay una carpeta de configuración donde guardarlo")?;
        check_name(name)?;
        let file = folder(path).join(format!("{name}.toml"));
        if file.exists() || BUILT_IN.iter().any(|(n, _)| *n == name) {
            return Err(format!("Ya hay un tema que se llama {name}"));
        }
        let text = new_theme(self);
        fs::create_dir_all(folder(path)).and_then(|()| fs::write(&file, text)).map_err(|e| e.to_string())?;
        self.set(&Setting::new("theme", "name", quoted(name)))
    }

    /// Cambia un color, o lo quita con `None`, donde se vaya a notar: en el archivo de configuración
    /// si ya está ahí y, si no, en el del tema. Los temas incluidos no se cambian: se crea otro.
    pub fn set_color(&mut self, color: &'static str, value: Option<String>) -> Result<(), String> {
        let setting = Setting { section: "theme", key: color, value };
        if self.path.is_none() || self.overrides(color) {
            return self.set(&setting);
        }
        // Un color que no vale no puede dejar un tema nuevo por el camino.
        Self::build(with(&self.text, &setting), self.path.as_deref())?;
        let built_in = BUILT_IN.iter().any(|(name, _)| *name == self.theme.name);
        if built_in || self.theme_file().is_none() {
            let themes = self.themes();
            let names = (1..).map(|n| if n == 1 { "mi-tema".to_owned() } else { format!("mi-tema-{n}") });
            let name = names.into_iter().find(|name| !themes.contains(name)).unwrap_or_default();
            self.create_theme(&name)?;
        }
        let file = self.theme_file().ok_or("no se encuentra el archivo del tema")?.to_owned();
        let old = read(&file).map_err(|e| e.to_string())?;
        fs::write(&file, edit(&old, &setting)?).map_err(|e| e.to_string())?;
        let done = self.reload().unwrap_or(Ok(()));
        if done.is_err() {
            // Un color que no vale no se queda en el archivo.
            fs::write(&file, old).map_err(|e| e.to_string())?;
        }
        done
    }
}

const NO_FOLDER: &str = "No hay carpeta de configuración";

/// Si un archivo se puede llamar así.
fn check_name(name: &str) -> Result<(), String> {
    let valid = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    // Windows no admite estos nombres de archivo.
    let upper = name.to_uppercase();
    let port = |start| upper.strip_prefix(start).is_some_and(|n: &str| n.len() == 1);
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&&*upper) || port("COM") || port("LPT");
    if name.is_empty() || !name.chars().all(valid) || reserved {
        return Err("El nombre solo puede tener letras, números, espacios y guiones".into());
    }
    Ok(())
}

/// Con los finales de línea del sistema, para que se lea bien en cualquier editor.
fn write_text(file: &Path, text: &str) -> Result<(), String> {
    let text = if cfg!(windows) { text.replace('\n', "\r\n") } else { text.into() };
    fs::write(file, text).map_err(|e| format!("No se ha podido crear {}: {e}", short(file)))
}

/// El nombre de un archivo para un aviso; de un tema, también su carpeta.
fn short(file: &Path) -> String {
    let name = file.file_name().unwrap_or_default().display();
    let theme = file.parent().and_then(Path::file_name).is_some_and(|dir| dir == "themes");
    if theme { format!("themes{}{name}", std::path::MAIN_SEPARATOR) } else { name.to_string() }
}

/// Donde van los temas propios.
fn folder(config: &Path) -> PathBuf {
    config.with_file_name("themes")
}

/// Mezcla en `table` el tema `name` y, antes, el que le sirva de base. Apunta en `read` los
/// archivos que usa. `by` es el que lo nombra.
fn add_theme(
    table: &mut Table,
    name: &str,
    config: Option<&Path>,
    by: Option<&Path>,
    read: &mut Vec<(PathBuf, String)>,
) -> Result<(), String> {
    let plain = !name.is_empty() && !name.contains(['/', '\\', ':']);
    let file = config.filter(|_| plain).map(|config| folder(config).join(format!("{name}.toml")));
    let seen = file.as_ref().is_some_and(|file| read.iter().any(|(path, _)| path == file));
    // Un tema propio puede llamarse como uno incluido y partir de él.
    if let Some(file) = file.filter(|file| !seen && file.exists()) {
        let at = |e: String| format!("{}: {e}", short(&file));
        let text = self::read(&file).map_err(|e| at(e.to_string()))?;
        let (look, base) = own_theme(&text).map_err(at)?;
        read.push((file.clone(), text));
        add_theme(table, &base, config, Some(&file), read)?;
        merge_look(table, look);
        // Se comprueba aquí para que el error diga de qué archivo es.
        return check(table.clone()).map(|_| ()).map_err(at);
    }
    if let Some(colors) = theme::built_in(name) {
        merge(table, Table::from_iter([("theme".into(), Value::Table(colors))]));
        return Ok(());
    }
    let why = if seen {
        format!("el tema \"{name}\" acaba siendo la base de sí mismo")
    } else {
        let names = BUILT_IN.map(|(name, _)| name).join(", ");
        let own = config.map_or(String::new(), |config| format!(", y los archivos de {}", folder(config).display()));
        format!("tema desconocido: \"{name}\". Hay: {names}{own}")
    };
    Err(by.map_or(why.clone(), |by| format!("{}: {why}", short(by))))
}

/// Lee el archivo de un tema: lo que pone y el tema del que parte.
fn own_theme(text: &str) -> Result<(Table, String), String> {
    let mut look = parse_toml(text)?;
    forget_old(&mut look);
    if let Some(Value::Table(bars)) = look.get_mut("visualizer") {
        bars.remove("fps");
    }
    if let Some(other) = look.keys().find(|key| !LOOK.contains(&key.as_str())) {
        return Err(format!("{other}: en un tema solo puede haber [{}]", LOOK.join("], [")));
    }
    let mut base = BUILT_IN[0].0.to_owned();
    if let Some(Value::Table(theme)) = look.get_mut("theme") {
        if theme.contains_key("name") {
            return Err("theme.name: un tema se llama como su archivo; para partir de otro, usa base".into());
        }
        match theme.remove("base") {
            Some(Value::String(name)) => base = name,
            Some(_) => return Err("theme.base: se esperaba el nombre de un tema".into()),
            None => {}
        }
    }
    Ok((look, base))
}

/// Quita las opciones de otras versiones que ya no hay, para que no den error.
fn forget_old(table: &mut Table) {
    for (section, key) in [("cache", "max_mb"), ("animations", "lists"), ("transitions", "fps"), ("scene", "fps")] {
        if let Some(Value::Table(section)) = table.get_mut(section) {
            section.remove(key);
        }
    }
    if let Some(Value::Table(animations)) = table.get_mut("animations")
        && let Some(speed) = animations.remove("fps")
    {
        animations.entry("symbols_speed").or_insert(speed);
    }
    if let Some(Value::Table(layout)) = table.get_mut("layout") {
        move_old(layout);
    }
}

/// Hasta la 0.16, cada cosa tenía sus fotogramas por segundo. Ahora hay unos para todo: si se habían pedido más de
/// los de siempre para las barras, se respetan.
fn keep_frames(table: &mut Table) {
    let Some(Value::Table(bars)) = table.get_mut("visualizer") else { return };
    let Some(frames) = bars.remove("fps").filter(|frames| frames.as_integer().is_some_and(|n| n > 60)) else { return };
    if let Value::Table(ui) = table.entry("ui").or_insert(Value::Table(Table::new())) {
        ui.entry("fps").or_insert(frames);
    }
}

/// Hasta la 0.15, las secciones iban en `rows` y `panels`; ahora, cada una en su lado de la lista.
fn move_old(layout: &mut Table) {
    let mut names = |key: &str| {
        let Some(Value::Array(all)) = layout.remove(key) else { return None };
        Some(all.iter().filter_map(|name| name.as_str().map(String::from)).collect::<Vec<_>>())
    };
    let (rows, panels) = (names("rows"), names("panels"));
    let mut put = |side: &str, names: &[String]| {
        let all = names.iter().map(|name| Value::from(name.as_str())).collect();
        layout.entry(side).or_insert(Value::Array(all));
    };
    if let Some(rows) = rows {
        let at = rows.iter().position(|row| row == "panels").unwrap_or(rows.len());
        put("top", &rows[..at]);
        put("bottom", rows.get(at + 1..).unwrap_or_default());
    }
    if let Some(panels) = panels {
        let side = ["library", "playlists", "cover"].map(String::from);
        let at = |name: &str| panels.iter().position(|panel| panel == name);
        let (left, right) = match (at("sidebar"), at("content")) {
            (None, _) => (&[][..], &[][..]),
            (side_at, content) if side_at > content => (&[][..], &side[..]),
            _ => (&side[..], &[][..]),
        };
        put("left", left);
        put("right", right);
    }
}

/// La tabla que se escribe `[uno.dos]`.
fn table_at<'a>(table: &'a Table, name: &str) -> Option<&'a Table> {
    name.split('.').try_fold(table, |table, part| table.get(part)?.as_table())
}

/// Si dos rutas llevan al mismo sitio.
fn same_file(a: &Path, b: &Path) -> bool {
    fs::canonicalize(a).ok().zip(fs::canonicalize(b).ok()).is_some_and(|(a, b)| a == b)
}

/// Lee un archivo TOML; si está mal escrito, dice en qué línea y qué pone en ella.
fn parse_toml(text: &str) -> Result<Table, String> {
    read_toml(text).map_err(|(place, why)| format!("{place}: {why}"))
}

/// Lo mismo, con el sitio por un lado y por otro el motivo, que está en inglés.
pub fn read_toml(text: &str) -> Result<Table, (String, String)> {
    text.parse().map_err(|e: toml::de::Error| {
        let start = e.span().map_or(0, |span| span.start.min(text.len()));
        let number = text.as_bytes()[..start].iter().filter(|b| **b == b'\n').count();
        let line: String = text.lines().nth(number).unwrap_or_default().trim().chars().take(60).collect();
        (format!("línea {}, «{line}»", number + 1), e.message().into())
    })
}

/// Convierte la configuración ya mezclada y comprueba sus valores.
fn check(table: Table) -> Result<(Raw, Theme, Sections), String> {
    let raw: Raw = table.try_into().map_err(|e: toml::de::Error| e.to_string().trim_end().replace('\n', " "))?;
    let theme = Theme::new(&raw.theme)?;
    let sections = Sections::new(&raw.sections, &raw.names, &raw.icons)?;
    raw.layout.check()?;
    raw.symbols.check()?;
    raw.animations.check()?;
    scene::check(&raw.scene.name)?;
    check_characters("scene.characters", &raw.scene.characters, 64)?;
    check_characters("transitions.characters", &raw.transitions.characters, 64)?;
    check_characters("volume.filled", &raw.volume.filled, 40)?;
    check_characters("volume.empty", &raw.volume.empty, 40)?;
    let (p, v) = (&raw.player, &raw.visualizer);
    let sidebar = raw.layout.sidebar_width;
    for (name, ok, range) in [
        ("layout.sidebar_width", sidebar == 0 || (12..=80).contains(&sidebar), "12-80, o ser 0"),
        ("animations.titles_speed", (1..=40).contains(&raw.animations.titles_speed), "1-40"),
        ("animations.symbols_speed", (1..=60).contains(&raw.animations.symbols_speed), "1-60"),
        ("transitions.duration", (50..=3000).contains(&raw.transitions.duration), "50-3000"),
        ("scene.strength", (5..=100).contains(&raw.scene.strength), "5-100"),
        ("scene.density", (1..=100).contains(&raw.scene.density), "1-100"),
        ("volume.width", (4..=40).contains(&raw.volume.width), "4-40"),
        ("lyrics.gap", raw.lyrics.gap <= 3, "0-3"),
        ("lyrics.offset", (-10_000..=10_000).contains(&raw.lyrics.offset), "-10000 y 10000"),
        ("window.opacity", (20..=100).contains(&raw.window.opacity), "20-100"),
        ("window.padding", raw.window.padding <= 60, "0-60"),
        ("ui.fps", (10..=240).contains(&raw.ui.fps), "10-240"),
        ("ui.list_covers", raw.ui.list_covers == 0 || (2..=6).contains(&raw.ui.list_covers), "2-6, o ser 0"),
        ("search.width", (40..=160).contains(&raw.search.width), "40-160"),
        ("search.rows", (3..=20).contains(&raw.search.rows), "3-20"),
        ("player.initial_volume", p.initial_volume <= 100, "0-100"),
        ("player.volume_step", (1..=100).contains(&p.volume_step), "1-100"),
        ("player.seek_seconds", (1..=600).contains(&p.seek_seconds), "1-600"),
        ("player.refresh_ms", (250..=5000).contains(&p.refresh_ms), "250-5000"),
        ("visualizer.height", (2..=20).contains(&v.height), "2-20"),
        ("visualizer.bar_width", (1..=8).contains(&v.bar_width), "1-8"),
        ("visualizer.bar_gap", v.bar_gap <= 4, "0-4"),
        ("background.strength", (5..=100).contains(&raw.background.strength), "5-100"),
        ("background.fps", (1..=50).contains(&raw.background.fps), "1-50"),
        ("font.size", raw.font.size == 0 || (6..=72).contains(&raw.font.size), "6-72, o ser 0"),
        ("cache.pages", raw.cache.pages <= 200, "0-200"),
    ] {
        if !ok {
            return Err(format!("{name}: debe estar entre {range}"));
        }
    }
    if raw.lyrics.silence.width() > 10 || raw.lyrics.silence.contains(char::is_control) {
        return Err("lyrics.silence: puede ocupar diez celdas como mucho".into());
    }
    // Windows no admite nombres más largos.
    if raw.font.name.encode_utf16().count() > 31 || raw.font.name.contains(char::is_control) {
        return Err("font.name: debe ser el nombre de un tipo de letra".into());
    }
    Ok((raw, theme, sections))
}

/// Una opción cambiada dentro de la aplicación.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    pub section: &'static str,
    pub key: &'static str,
    /// Tal como se escribe en TOML; `None` la quita.
    pub value: Option<String>,
}

impl Setting {
    pub fn new(section: &'static str, key: &'static str, value: String) -> Self {
        Self { section, key, value: Some(value) }
    }
}

/// Una opción de la configuración, como está en `default.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub section: &'static str,
    pub key: &'static str,
    value: &'static str,
    /// Dónde están sus explicaciones: al lado o, si no, encima.
    about: &'static str,
}

/// Todas las opciones, en su orden.
pub fn entries() -> Vec<Entry> {
    let mut all: Vec<Entry> = Vec::new();
    let (mut section, mut start, mut at) = ("", 0, 0);
    for line in DEFAULT.split_inclusive('\n') {
        let here = at;
        at += line.len();
        let line = line.trim_end();
        if let Some(name) = line.strip_prefix('[') {
            section = name.trim_end_matches(']');
            start = at;
            continue;
        }
        // Los colores que cada tema pone por su cuenta van comentados, y lo que se puede decir de una sección.
        let has_comments = section == "theme" || section.starts_with("sections.");
        let option = line.strip_prefix("# ").filter(|_| has_comments).unwrap_or(line);
        let is_name = |key: &&str| !key.is_empty() && key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        let key = option.split_once(" = ").filter(|(key, _)| is_name(key));
        if let Some((key, rest)) = key {
            let (value, about) = rest.split_once("  # ").or(rest.split_once(" # ")).unwrap_or((rest, ""));
            let above = DEFAULT[start..here].trim();
            let about = if about.is_empty() { above } else { about };
            all.push(Entry { section, key, value: value.trim(), about });
            start = at;
        } else if line.starts_with("    ") {
            // Sigue la explicación de al lado.
            if let Some(last) = all.last_mut() {
                let from = last.about.as_ptr() as usize - DEFAULT.as_ptr() as usize;
                last.about = &DEFAULT[from..here + line.len()];
            }
            start = at;
        } else if line.is_empty() {
            start = at;
        }
    }
    // Lo que se explica en la primera sección vale también para las demás.
    let shared: Vec<Entry> = all.iter().filter(|entry| entry.section == What::Sections.table()).copied().collect();
    for (what, _, table, _) in What::SECTIONS {
        for entry in &shared {
            let fits = match entry.key {
                "items" => false,
                "shape" => !what.shapes().is_empty(),
                "icons" => what == What::Playlists || what.has_icon(),
                _ => true,
            };
            if fits && !all.iter().any(|own| own.section == table && own.key == entry.key) {
                all.push(Entry { section: table, ..*entry });
            }
        }
    }
    all
}

impl Entry {
    pub fn name(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }

    /// Para qué sirve, en una línea.
    pub fn about(&self) -> String {
        if self.section == "keys" {
            let help = Action::ALL.iter().find(|(_, name, _)| *name == self.key).map_or("", |(.., help)| help);
            return format!("Tecla para: {help}. Una, como ctrl+f, o varias separadas por espacios");
        }
        let words = self.about.split_whitespace().filter(|word| *word != "#");
        words.collect::<Vec<_>>().join(" ")
    }

    /// Los valores que salen en su explicación, o sí y no.
    pub fn values(&self) -> Vec<&'static str> {
        if matches!(self.value, "true" | "false") {
            return vec!["sí", "no"];
        }
        if !self.value.starts_with('"') || self.section == "keys" {
            return Vec::new();
        }
        let is_word = |word: &&str| {
            !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') && word.len() < 20
        };
        self.about.split('"').skip(1).step_by(2).filter(is_word).collect()
    }

    /// Lo que se ha escrito, como hay que ponerlo en el archivo.
    pub fn setting(&self, text: &str) -> Result<Setting, String> {
        let list = |parts: Vec<&str>| {
            let all: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).map(quoted).collect();
            format!("[{}]", all.join(", "))
        };
        let value = match self.value.as_bytes().first() {
            _ if self.section == "keys" => list(text.split_whitespace().collect()),
            _ if self.section == "theme" && self.key != "name" => colors(text),
            Some(b'"') => quoted(text.trim_matches('"')),
            Some(b'[') if text.starts_with('[') => text.into(),
            Some(b'[') => list(text.split(',').map(str::trim).collect()),
            Some(b't' | b'f') => {
                crate::command::yes(text).ok_or(format!("{}: escribe sí o no", self.name()))?.to_string()
            }
            _ => text.parse::<u32>().map_err(|_| format!("{}: escribe un número", self.name()))?.to_string(),
        };
        Ok(Setting::new(self.section, self.key, value))
    }
}

/// Un texto tal como se escribe en TOML.
pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

/// Un color, o varios separados por comas, tal como se escriben en TOML.
pub fn colors(text: &str) -> String {
    let list: Vec<String> = text.split(',').map(|color| quoted(color.trim())).collect();
    if let [one] = &*list { one.clone() } else { format!("[{}]", list.join(", ")) }
}

/// Cambia una opción en el texto de un archivo sin tocar las demás líneas.
fn edit(text: &str, setting: &Setting) -> Result<String, String> {
    let new = with(text, setting);
    // Válido no quiere decir que haya quedado donde debía.
    let table = parse_toml;
    let Setting { section, key, value } = setting;
    let wanted = table(&value.as_ref().map_or(String::new(), |value| format!("{key} = {value}")))?;
    if table_at(&table(&new)?, section).and_then(|s| s.get(*key)) != wanted.get(*key) {
        return Err(format!("[{section}] está escrito de otra forma en el archivo"));
    }
    Ok(new)
}

fn with(text: &str, Setting { section, key, value }: &Setting) -> String {
    let header = format!("[{section}]");
    let end_of_line = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut new;
    let mut lines: Vec<&str> = text.lines().collect();
    let at = lines.iter().position(|l| l.trim_start().starts_with(&header));
    let start = at.map_or(lines.len(), |at| at + 1);
    let is_header = |l: &&str| l.trim_start().starts_with('[');
    let end = lines[start..].iter().position(is_header).map_or(lines.len(), |n| start + n);
    let find = |prefix: &[char]| {
        let is_key = |l: &&str| l.split_once('=').is_some_and(|(k, _)| k.trim_start_matches(prefix).trim() == *key);
        lines[start..end].iter().position(is_key).map(|n| start + n)
    };
    let active = find(&[]);
    if let Some(value) = value {
        new = format!("{key} = {value}");
        // Si la opción sigue comentada, como en el archivo recién creado, se activa.
        if let Some(at) = active.or_else(|| find(&['#', ' '])) {
            let old = lines[at].split_once('=').map_or("", |(_, old)| old);
            // El comentario que hubiera detrás se queda, con su separación.
            if let Some(comment) = old.find(" #") {
                new.push_str(&old[old[..comment].trim_end().len()..]);
            }
            lines[at] = &new;
        } else if at.is_some() {
            lines.insert(start, &new);
        } else {
            lines.extend(["", &header, &new]);
        }
    } else if let Some(at) = active {
        new = format!("# {}", lines[at]);
        lines[at] = &new;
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

/// Un tema nuevo: parte del que se está usando y explica lo que se puede poner.
fn new_theme(config: &Config) -> String {
    let from = &config.theme;
    let mut text = format!("{}\nbase = {}\n", include_str!("../config/theme.toml").trim_end(), quoted(&from.name));
    let width = theme::PARTS.iter().zip(&from.values).map(|((key, ..), v)| key.len() + v.len()).max().unwrap_or(0);
    for ((key, name, _), value) in theme::PARTS.iter().zip(&from.values) {
        let line = format!("# {key} = {}", colors(value));
        text.push_str(&format!("{line:<w$}  # {name}\n", w = width + 7));
    }
    // El fondo se copia: si cambia el del otro tema, este se queda con el suyo.
    let (background, scene) = (&config.background, &config.scene);
    if !background.image.is_empty() {
        let (image, strength) = (quoted(&background.image), background.strength);
        text.push_str(&format!("\n[background]\nimage = {image}\nstrength = {strength}\n"));
    }
    if !scene.name.is_empty() {
        let Scene { name, strength, density, .. } = scene;
        let name = quoted(name);
        text.push_str(&format!("\n[scene]\nname = {name}\nstrength = {strength}\ndensity = {density}\n"));
    }
    text
}

/// Los lados de la pantalla en los que se ponen las secciones.
const SIDES: [&str; 4] = ["top", "left", "right", "bottom"];

/// Mezcla un tema o la configuración. La sección que se pone en un lado deja el que tenía.
fn merge_look(base: &mut Table, over: Table) {
    let taken = |table: &Table, side: &str| table.get("layout")?.get(side)?.as_array().cloned();
    let moved: Vec<Value> = SIDES.iter().filter_map(|side| taken(&over, side)).flatten().collect();
    if let Some(Value::Table(layout)) = base.get_mut("layout") {
        for side in SIDES {
            if let Some(Value::Array(all)) = layout.get_mut(side) {
                all.retain(|name| !moved.contains(name));
            }
        }
    }
    merge(base, over);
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

/// `own` son las que ha puesto la persona. Mandan sobre las demás: una versión nueva puede estrenar
/// una tecla que ya usaba.
/// `shortcuts` son las que dan una orden, y van por delante de las de siempre.
fn key_map(table: &Table, own: &Table, shortcuts: &[String]) -> Result<KeyMap, String> {
    if let Some(name) = table.keys().find(|n| !Action::ALL.iter().any(|(_, a, _)| a == n)) {
        return Err(format!("keys.{name}: acción desconocida"));
    }
    let mut map = KeyMap::default();
    let is_own = |name: &str| own.contains_key(name);
    let first = Action::ALL.iter().filter(|(_, name, _)| is_own(name));
    let last = Action::ALL.iter().filter(|(_, name, _)| !is_own(name));
    first.clone().for_each(|(action, ..)| map.owns(*action));
    let count = first.clone().count();
    for (i, (action, name, _)) in first.chain(last).enumerate() {
        if i == count {
            add_shortcuts(&mut map, shortcuts)?;
        }
        let value = table.get(*name).ok_or_else(|| format!("keys.{name}: falta"))?;
        let keys = match value {
            Value::Array(list) => list.as_slice(),
            one => std::slice::from_ref(one),
        };
        for key in keys {
            let text = key.as_str().ok_or_else(|| format!("keys.{name}: se esperaba texto"))?;
            let key = Key::parse(text).map_err(|e| format!("keys.{name}: {e}"))?;
            match map.bind(key, *action) {
                Err(e) if is_own(name) => return Err(format!("keys: {e}")),
                // La tiene un atajo o una acción que ha tocado la persona.
                _ => {}
            }
        }
    }
    if count == Action::ALL.len() {
        add_shortcuts(&mut map, shortcuts)?;
    }
    Ok(map)
}

fn add_shortcuts(map: &mut KeyMap, shortcuts: &[String]) -> Result<(), String> {
    for text in shortcuts {
        let bad = |why: &str| format!("shortcuts.list: «{text}»: {why}");
        // La tecla también puede ser un igual.
        let parts = text.split_once(" = ").or_else(|| text.split_once('='));
        let (key, order) = parts.ok_or_else(|| bad("se escribe como \"f5 = /play rock r\""))?;
        let key = Key::parse(key.trim()).map_err(|e| bad(&e))?;
        let order = order.trim();
        command::check(order).map_err(|e| bad(&e))?;
        if order.is_empty() {
            return Err(bad("falta la orden"));
        }
        map.order_with(key, order).map_err(|e| format!("shortcuts.list: {e}"))?;
    }
    Ok(())
}

/// Un atajo tal como se escribe en la lista.
pub fn shortcut(key: Key, order: &str) -> String {
    format!("{} = {order}", key.text())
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

    #[test]
    fn every_option_can_be_written_from_the_search_box() {
        let all = entries();
        let table: Table = DEFAULT.parse().unwrap();
        for (section, options) in &table {
            for (key, value) in options.as_table().unwrap() {
                let Some(own) = value.as_table() else {
                    assert!(all.iter().any(|e| e.section == section && e.key == key), "falta {section}.{key}");
                    continue;
                };
                let name = format!("{section}.{key}");
                assert!(all.iter().any(|e| e.section == name), "falta {name}");
                assert!(own.keys().all(|key| all.iter().any(|e| e.section == name && e.key == key)), "{name}");
            }
        }
        let find = |name: &str| *all.iter().find(|e| e.name() == name).unwrap_or_else(|| panic!("{name}"));
        // Los colores que en el archivo van comentados.
        assert!(find("theme.background").about().is_empty() || find("theme.accent").about() == "el color principal");
        assert_eq!(find("scene.always").about(), "con false, solo se mueve con la música y en pausa no gasta nada");
        assert!(find("ui.list_covers").about().ends_with("Va donde estaría el número"));
        assert!(find("transitions.section").about().contains("al abrir una sección"));
        assert!(find("volume.style").values().contains(&"stairs"));
        assert_eq!(find("search.dim").values(), ["sí", "no"]);
        assert!(find("keys.search").about().contains("Buscar"));
        for entry in &all {
            let about = entry.about();
            assert!(!about.contains(" # ") && !about.starts_with('#'), "{}: {about}", entry.name());
        }
        let value = |name: &str, text: &str| find(name).setting(text).map(|s| s.value.unwrap());
        assert_eq!(value("layout.borders", "double").unwrap(), "\"double\"");
        assert_eq!(value("layout.top", "search, player").unwrap(), "[\"search\", \"player\"]");
        assert_eq!(value("layout.top", "[\"search\"]").unwrap(), "[\"search\"]");
        assert_eq!(value("animations.enabled", "Sí").unwrap(), "true");
        assert_eq!(value("keys.search", "ctrl+f /").unwrap(), "[\"ctrl+f\", \"/\"]");
        assert_eq!(value("theme.volume", "#ff0000, cyan").unwrap(), "[\"#ff0000\", \"cyan\"]");
        assert_eq!(value("ui.fps", "144").unwrap(), "144");
        assert!(value("ui.fps", "mucho").unwrap_err().contains("ui.fps: escribe un número"));
        assert!(value("search.dim", "quizá").is_err());
        let config = Config::parse("[layout]\nborders = \"double\"").unwrap();
        assert_eq!(config.value(&find("layout.borders")), "double");
        assert_eq!(config.value(&find("layout.left")), "library, playlists, cover");
        assert_eq!(config.value(&find("search.dim")), "sí");
    }
    use ratatui::crossterm::event::{KeyCode, KeyEvent};
    use ratatui::style::Color;

    /// Una carpeta de configuración, que se borra al acabar la prueba.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            Self(env::temp_dir().join(format!("ytmusic-tui-config-{name}-{}", std::process::id())))
        }

        fn file(&self) -> PathBuf {
            self.0.join("config.toml")
        }

        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn load(&self, text: &str) -> Result<Config, String> {
            Config::load(&self.write("config.toml", text))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn defaults_are_valid() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.player.initial_volume, 70);
        assert!(c.ui.show_covers && c.background_file().is_none() && !c.animations.enabled && !c.visualizer.enabled);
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
    fn a_key_of_yours_wins_over_the_one_of_a_new_shortcut() {
        let c = Config::parse("[keys]\nnext = \"o\"").unwrap();
        assert_eq!(c.keys.get(&KeyEvent::from(KeyCode::Char('o'))), Some(Action::Next));
        assert_eq!(c.keys.label(Action::Customize), "");
    }

    #[test]
    fn the_file_lists_every_theme_and_every_color() {
        assert!(BUILT_IN.iter().all(|(name, _)| DEFAULT.contains(&format!("\"{name}\""))));
        assert!(theme::PARTS.iter().all(|(key, ..)| DEFAULT.contains(&format!("\n{key} = "))
            || DEFAULT.contains(&format!("\n# {key} = "))));
        assert_eq!(Config::parse("").unwrap().theme.name, BUILT_IN[0].0);
    }

    fn theme(name: &str) -> Setting {
        Setting::new("theme", "name", quoted(name))
    }

    #[test]
    fn single_colors_survive_a_change_of_theme() {
        let mut c = Config::parse("[theme]\nname = \"nord\"\naccent = \"red\"").unwrap();
        let nord = c.theme.background;
        c.set(&theme("dracula")).unwrap();
        assert_eq!((c.theme.name.as_str(), c.theme.accent().fg), ("dracula", Some(Color::Red)));
        assert!(c.theme.background != nord && c.overrides("accent") && !c.overrides("text"));
    }

    #[test]
    fn a_theme_starts_from_another_and_the_configuration_has_the_last_word() {
        let folder = Folder::new("base");
        folder.write(
            "themes/uno.toml",
            "[theme]\nbase = \"dos\"\naccent = \"#010101\"\n[layout]\nborders = \"double\"\n",
        );
        folder.write("themes/dos.toml", "[theme]\nbase = \"nord\"\naccent = \"#020202\"\ndim = \"#020202\"\n");
        let c = folder.load("[theme]\nname = \"uno\"\n[layout]\nborders = \"thick\"\n").unwrap();
        let exact = |v| Some(Color::Rgb(v, v, v));
        assert_eq!((c.theme.accent().fg, c.theme.dim().fg), (exact(1), exact(2)));
        assert_eq!((c.theme.background, &*c.layout.borders.name), (Color::Rgb(0x2e, 0x34, 0x40), "thick"));
        assert_eq!(c.theme_file(), Some(&*folder.0.join("themes").join("uno.toml")));
        assert_eq!(c.themes()[BUILT_IN.len()..], ["dos", "uno"]);
        // Uno propio puede partir del incluido que se llama igual.
        folder.write("themes/nord.toml", "[theme]\nbase = \"nord\"\ntext = \"#030303\"\n");
        let c = folder.load("[theme]\nname = \"nord\"\n").unwrap();
        assert_eq!((c.theme.text, c.theme.background), (exact(3).unwrap(), Color::Rgb(0x2e, 0x34, 0x40)));
        assert_eq!(c.themes().iter().filter(|name| *name == "nord").count(), 1);
    }

    #[test]
    fn the_examples_work() {
        let folder = Folder::new("ejemplos");
        for (name, text) in [
            ("atardecer", include_str!("../ejemplos/atardecer.toml")),
            ("minimo", include_str!("../ejemplos/minimo.toml")),
            ("nocturno", include_str!("../ejemplos/nocturno.toml")),
        ] {
            folder.write(&format!("themes/{name}.toml"), text);
            assert_eq!(folder.load(&format!("[theme]\nname = \"{name}\"\n")).unwrap().theme.name, name);
        }
    }

    #[test]
    fn mistakes_in_a_theme_say_which_file_they_are_in() {
        let folder = Folder::new("errores");
        for (text, expected) in [
            ("[theme]\naccent = \"naranja\"", "theme.accent: color desconocido: \"naranja\""),
            ("[theme]\nname = \"x\"", "base"),
            ("[theme]\nacento = \"red\"", "theme.acento: no existe"),
            ("[theme]\nbase = \"azul\"", "tema desconocido: \"azul\""),
            ("[theme]\nbase = \"otro\"", "base de sí mismo"),
            ("[theme]\nborder = [\"red\", \"blue\"]", "theme.border"),
            ("[theme]\nprogress = []", "theme.progress"),
            ("[theme]\n\nbase =", "línea 3"),
            ("[keys]\nnext = \"j\"", "keys: en un tema solo"),
            ("[layout]\nborders = \"raro\"", "raro"),
            ("[visualizer]\nstyle = \"raro\"", "raro"),
        ] {
            folder.write("themes/mio.toml", text);
            folder.write("themes/otro.toml", "[theme]\nbase = \"mio\"");
            let error = folder.load("[theme]\nname = \"mio\"").unwrap_err();
            let file = if expected.contains("sí mismo") { "otro.toml" } else { "mio.toml" };
            assert!(error.contains(expected) && error.contains(file), "{text:?} -> {error}");
        }
        let error = folder.load("[theme]\nname = \"../config\"").unwrap_err();
        assert!(error.contains("config.toml: tema desconocido") && error.contains("tokyo-night"), "{error}");
    }

    #[test]
    fn a_new_theme_looks_like_the_one_it_comes_from() {
        let folder = Folder::new("nuevo");
        let mut c = folder.load("[theme]\nname = \"dracula\"\nprogress = [\"#010203\", \"red\"]\n").unwrap();
        c.create_theme("Mi tema").unwrap();
        assert_eq!((c.theme.name.as_str(), c.theme.background), ("Mi tema", Color::Rgb(0x28, 0x2a, 0x36)));
        // Lo que explica sirve tal cual al quitarle la almohadilla.
        let text = fs::read_to_string(c.theme_file().unwrap()).unwrap();
        let (intro, values) = text.split_once("[theme]").unwrap();
        assert!(values.contains("# progress = [\"#010203\", \"red\"]"), "{text}");
        folder.write("themes/Mi tema.toml", &format!("{intro}[theme]{}", values.replace("\n# ", "\n")));
        c.reload().unwrap().unwrap();
        assert_eq!(c.theme.values, Config::load(&folder.file()).unwrap().theme.values);
        for bad in ["", "a/b", "con", "COM1", "dos: tres", "Mi tema", "nord"] {
            assert!(c.create_theme(bad).is_err(), "{bad}");
        }
    }

    fn image(name: &str) -> Setting {
        Setting::new("background", "image", quoted(name))
    }

    #[test]
    fn every_theme_keeps_its_own_background() {
        let folder = Folder::new("fondos-por-tema");
        // La imagen que se puso con la versión 0.8.0 está en la configuración.
        let mut c = folder.load("[theme]\nname = \"nord\"\n[background]\nimage = \"fondos/a.png\"\n").unwrap();
        c.set_in_theme(&[image("fondos/b.png"), Setting::new("scene", "name", quoted("rain"))]).unwrap();
        let seen = |c: &Config| (c.background.image.clone(), c.scene.name.clone());
        assert_eq!(seen(&c), ("fondos/b.png".into(), "rain".into()));
        assert!(fs::read_to_string(folder.file()).unwrap().contains("\n# image = \"fondos/a.png\""));
        // Otro tema no la tiene, y al volver sigue ahí. Los colores son los de siempre.
        c.set(&theme("dracula")).unwrap();
        assert_eq!(seen(&c), (String::new(), String::new()));
        c.set_in_theme(&[image("fondos/c.png")]).unwrap();
        c.set(&theme("nord")).unwrap();
        assert_eq!((seen(&c).0.as_str(), c.theme.background), ("fondos/b.png", Color::Rgb(0x2e, 0x34, 0x40)));
        assert_eq!(c.themes().len(), BUILT_IN.len());
        // Uno que parte de este empieza con su fondo, y luego cada uno va por su lado.
        c.set_color("accent", Some(quoted("#ff8800"))).unwrap();
        assert_eq!((c.theme.name.as_str(), seen(&c)), ("mi-tema", ("fondos/b.png".into(), "rain".into())));
        c.set(&theme("nord")).unwrap();
        c.set_in_theme(&[image("")]).unwrap();
        assert_eq!(seen(&c).0, "");
        c.set(&theme("mi-tema")).unwrap();
        assert_eq!(seen(&c).0, "fondos/b.png");
        // Lo que no vale no se queda.
        let before = fs::read_to_string(folder.0.join("themes/mi-tema.toml")).unwrap();
        assert!(c.set_in_theme(&[Setting::new("scene", "density", "0".into())]).unwrap_err().contains("scene.density"));
        assert_eq!(fs::read_to_string(folder.0.join("themes/mi-tema.toml")).unwrap(), before);
        c.set(&theme("claro")).unwrap();
        assert!(c.set_in_theme(&[Setting::new("scene", "density", "0".into())]).is_err());
        assert!(!folder.0.join("themes/claro.toml").exists());
    }

    #[test]
    fn an_image_of_anywhere_is_copied_once() {
        let folder = Folder::new("copiar");
        let c = folder.load("").unwrap();
        let from = folder.write("fotos/gato.PNG", "uno");
        assert_eq!(c.import_background(&from).unwrap(), "fondos/gato.PNG");
        assert_eq!(c.import_background(&from).unwrap(), "fondos/gato.PNG");
        // Otra que se llama igual no la pisa.
        folder.write("fotos/gato.PNG", "dos");
        assert_eq!(c.import_background(&from).unwrap(), "fondos/gato-2.PNG");
        assert_eq!(c.import_background(&folder.0.join("fondos/gato-2.PNG")).unwrap(), "fondos/gato-2.PNG");
        assert_eq!(c.backgrounds(), ["fondos/gato-2.PNG", "fondos/gato.PNG"]);
        assert!(c.import_background(&folder.0.join("no.png")).is_err());
    }

    #[test]
    fn a_color_that_is_not_valid_never_stays_in_the_file() {
        let folder = Folder::new("color");
        let mut c = folder.load("[theme]\nname = \"nord\"\n").unwrap();
        c.set_color("accent", Some(quoted("#ff8800"))).unwrap();
        let file = c.theme_file().unwrap().to_owned();
        let good = fs::read_to_string(&file).unwrap();
        assert!(c.set_color("accent", Some(quoted("naranja"))).unwrap_err().contains("naranja"));
        assert_eq!(fs::read_to_string(&file).unwrap(), good);
        assert!(c.reload().is_none());
        // Si la configuración ya lo cambia, es ahí donde se nota.
        let mut c = folder.load("[theme]\nname = \"nord\"\naccent = \"red\"\n").unwrap();
        c.set_color("accent", Some(quoted("blue"))).unwrap();
        assert_eq!(fs::read_to_string(folder.file()).unwrap(), "[theme]\nname = \"nord\"\naccent = \"blue\"\n");
        assert_eq!(c.theme.accent().fg, Some(Color::Blue));
    }

    #[test]
    fn a_change_that_cannot_be_saved_still_works() {
        let folder = Folder::new("roto");
        let mut c = folder.load("").unwrap();
        folder.write("config.toml", "[theme\n");
        assert!(c.set(&theme("nord")).unwrap_err().contains("línea 1"));
        assert_eq!(c.theme.name, "nord");
        assert_eq!(fs::read_to_string(folder.file()).unwrap(), "[theme\n");
        // El archivo sigue sin arreglar: al volver a mirarlo se dice.
        assert!(c.reload().unwrap().is_err());
        folder.write("config.toml", "[theme]\nname = \"claro\"\n");
        c.reload().unwrap().unwrap();
        assert_eq!(c.theme.name, "claro");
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
        let on = Setting::new("visualizer", "enabled", "true".into());
        let saved = with(&template(), &on);
        assert!(saved.contains("\nenabled = true             # barras"), "{saved}");
        assert!(Config::parse(&saved).unwrap().visualizer.enabled);
        // Un archivo anterior a la versión 0.3.2 no tiene la sección.
        let saved = with("[ui]\n", &on);
        assert!(Config::parse(&saved).unwrap().visualizer.enabled, "{saved}");
    }

    #[test]
    fn an_option_that_is_removed_stays_as_a_comment() {
        let off = Setting { section: "theme", key: "accent", value: None };
        assert_eq!(with("[theme]\naccent = \"red\" # mío\n", &off), "[theme]\n# accent = \"red\" # mío\n");
        assert_eq!(with("[theme]\n# accent = \"red\"\n[ui]\n", &off), "[theme]\n# accent = \"red\"\n[ui]\n");
        assert_eq!(edit("", &off).unwrap(), "");
    }

    #[test]
    fn a_file_that_cannot_be_changed_safely_is_left_alone() {
        let folder = Folder::new("intacto");
        for text in ["theme = { name = \"claro\" }\n", "[layout]\nrows = [\n  \"panels\",\n]\n"] {
            let mut c = folder.load(text).unwrap();
            assert!(c.set(&theme("verde")).is_err() || text.starts_with("[layout]"));
            assert!(
                c.set(&Setting::new("layout", "rows", "[\"panels\", \"player\"]".into())).is_err()
                    || text.starts_with("theme")
            );
            let now = fs::read_to_string(folder.file()).unwrap();
            assert!(now.starts_with(text), "{now}");
        }
        let mut c = folder.load("\u{feff}[theme]\nname = \"claro\"\n").unwrap();
        c.set(&theme("verde")).unwrap();
        assert_eq!(Config::load(&folder.file()).unwrap().theme.name, "verde");
    }

    #[test]
    fn files_of_older_versions_still_work() {
        let c = Config::parse("[cache]\nmax_mb = 32\n[animations]\nlists = false").unwrap();
        assert_eq!(c.cache.pages, 20);
        let folder = Folder::new("antes");
        folder.write("themes/uno.toml", "[animations]\nenabled = true\nlists = true\n");
        assert!(folder.load("[theme]\nname = \"uno\"\n").unwrap().animations.enabled);
    }

    #[test]
    fn mistakes_are_named() {
        for (toml, expected) in [
            ("[player]\nvolumen = 3", "volumen"),
            ("[player]\ninitial_volume = 101", "initial_volume"),
            ("[player]\nrefresh_ms = 10", "refresh_ms"),
            ("[ui]\nfps = 0", "ui.fps"),
            ("[scene]\nname = \"lluvia\"", "matrix"),
            ("[transitions]\ntab = \"nada\"", "dissolve"),
            ("[transitions]\nduration = 10", "transitions.duration"),
            ("[volume]\nfilled = \"夜\"", "volume.filled"),
            ("[window]\nopacity = 0", "window.opacity"),
            ("[theme]\naccent = \"verde\"", "theme.accent"),
            ("[theme]\nname = \"azul\"", "tokyo-night"),
            ("[theme]\nacento = \"red\"", "border_active"),
            ("[keys]\nbailar = \"b\"", "bailar"),
            ("[keys]\nnext = \"j\"\nprevious = \"j\"", "previous"),
            ("[ui]\n[keys", "línea 2, «[keys»"),
            ("[theme]\naccent = naranja", "línea 2, «accent = naranja»"),
        ] {
            let err = Config::parse(toml).unwrap_err();
            assert!(err.contains(expected), "{toml:?} -> {err}");
        }
    }

    #[test]
    fn sections_go_where_the_last_one_says() {
        use What::*;
        let sides = |text: &str| {
            let layout = Config::parse(&format!("[layout]\n{text}")).unwrap().layout;
            [layout.top, layout.left, layout.right, layout.bottom]
        };
        let bar = vec![Sections, Playlists, Cover];
        assert_eq!(sides(""), [vec![Search], bar.clone(), vec![], vec![Visualizer, Player]]);
        // Basta con decir dónde va: deja de estar donde venía.
        assert_eq!(sides("top = [\"library\"]")[..2], [vec![Sections], vec![Playlists, Cover]]);
        // Como se escribía antes.
        let old = "rows = [\"player\", \"visualizer\", \"panels\", \"search\"]\npanels = [\"content\", \"sidebar\"]";
        assert_eq!(sides(old), [vec![Player, Visualizer], vec![], bar.clone(), vec![Search]]);
        assert_eq!(
            sides("rows = [\"panels\", \"player\"]\npanels = [\"content\"]"),
            [vec![], vec![], vec![], vec![Player]]
        );
        // Y con lo de ahora encima.
        assert_eq!(sides(&format!("{old}\nright = []\nleft = [\"queue\"]"))[1..3], [vec![Queue], vec![]]);
        let twice = Config::parse("[layout]\ntop = [\"queue\"]\nleft = [\"queue\"]").unwrap_err();
        assert!(twice.contains("\"queue\" está en dos sitios"), "{twice}");
        let other = Config::parse("[layout]\ntop = [\"list\"]").unwrap_err();
        assert!(other.contains("no hay ninguna sección \"list\""), "{other}");
    }

    #[test]
    fn a_missing_file_is_created_and_read_back() {
        let dir = env::temp_dir().join(format!("ytmusic-tui-test-{}", std::process::id()));
        let path = dir.join("sub").join("config.toml");
        Config::load(&path).unwrap();
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains("\n[player]\n") && written.contains("\n# initial_volume = 70"));
        fn is_empty(value: &Value) -> bool {
            value.as_table().is_some_and(|table| table.values().all(is_empty))
        }
        assert!(written.parse::<Table>().unwrap().values().all(is_empty));
        fs::write(&path, "\u{feff}[player]\ninitial_volume = 5\n").unwrap();
        assert_eq!(Config::load(&path).unwrap().player.initial_volume, 5);
        fs::remove_dir_all(&dir).unwrap();
    }
}
