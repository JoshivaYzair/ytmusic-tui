//! La ventana propia, en Windows: su tipo de letra, su fondo y lo demás que un programa no puede cambiar
//! desde dentro de una terminal.
//!
//! Es una ventana de Windows Terminal con un perfil para esta aplicación, «YouTube Music», que se pone en
//! sus ajustes cuando la persona lo pide. Windows Terminal aplica los cambios de ese archivo al momento, así
//! que la letra, el tamaño y la imagen de fondo cambian sin cerrar nada; la imagen la pinta la terminal, con
//! todos sus puntos. Los demás perfiles no se tocan.
//!
//! Sin Windows Terminal queda la consola clásica, en la que solo se puede cambiar la letra. En los demás
//! sistemas no hay nada parecido.

// En los demás sistemas solo se prueba.
#[cfg(any(windows, test))]
mod settings;

use std::io;
use std::path::PathBuf;

use crate::config::{Font, Window};
use crate::image::Rgb;

/// Se puede abrir una ventana propia.
pub const SUPPORTED: bool = cfg!(windows);
/// Con esta opción se abre la aplicación en su ventana, para que no intente abrir otra.
pub const FLAG: &str = "--own-window";
/// El número del perfil. Es siempre el mismo: así se encuentra aunque le cambien el nombre.
#[cfg(any(windows, test))]
const GUID: &str = "{5e4b2a8c-7d1f-4c36-9b0a-3f6d8e21c7a4}";
/// Lo que contesta la ventana cuando se le pregunta quién es.
#[cfg(any(windows, test))]
const ANSWER: &str = "ytmusic-tui";

/// Dónde está la aplicación.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Place {
    /// En una terminal cualquiera: la letra y el margen son suyos.
    #[default]
    Terminal,
    /// En la ventana propia.
    Own,
    /// En la consola clásica de Windows: se puede cambiar la letra.
    Classic,
}

/// Cómo tiene que ser la ventana propia.
#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub font: Font,
    pub window: Window,
    /// El del tema; `None`, el de la terminal.
    pub background: Option<Rgb>,
    pub image: Option<PathBuf>,
    /// Cuánto se nota la imagen, de 0 a 100.
    pub strength: u8,
}

#[cfg(any(windows, test))]
impl Style {
    /// Lo que se escribe en el perfil. Lo que no se dice es como en el perfil por defecto de la persona.
    fn keys(&self, program: &str) -> Vec<settings::Key> {
        use serde_json::{Value, json};
        let text = |text: &str| Some(Value::from(text));
        let Window { opacity, blur, retro, padding, .. } = self.window;
        let Font { name, size } = &self.font;
        let font = json!({ "face": (!name.is_empty()).then_some(name), "size": (*size > 0).then_some(size) });
        // Sin imagen, un tema con su propio fondo tampoco lleva la de la terminal.
        let image = self.image.as_ref().map(|path| path.to_string_lossy().into_owned());
        let image = image.or_else(|| self.background.map(|_| String::new()));
        let strength = self.image.as_ref().map(|_| (f64::from(self.strength) / 100.0).into());
        vec![
            ("name", text("YouTube Music")),
            ("commandline", Some(format!("\"{program}\"").into())),
            ("icon", text("🎵")),
            ("hidden", Some(false.into())),
            ("answerbackMessage", text(ANSWER)),
            ("bellStyle", text("none")),
            ("scrollbarState", text("hidden")),
            ("padding", Some(padding.to_string().into())),
            ("opacity", Some(opacity.into())),
            ("useAcrylic", Some(blur.into())),
            ("experimental.retroTerminalEffect", Some(retro.into())),
            ("font", Some(font)),
            ("colorScheme", None),
            ("foreground", None),
            ("background", self.background.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}").into())),
            ("backgroundImage", image.map(Value::from)),
            ("backgroundImageOpacity", strength),
            ("backgroundImageStretchMode", self.image.as_ref().and_then(|_| text("uniformToFill"))),
        ]
    }
}

#[cfg(not(windows))]
mod other {
    use super::*;

    pub fn opened() {}

    pub fn place() -> Place {
        Place::Terminal
    }

    pub fn open(_: &Style) -> io::Result<bool> {
        Ok(false)
    }

    pub fn apply(_: Place, _: &Style) -> io::Result<()> {
        Ok(())
    }

    pub fn restore() {}

    pub fn forget() -> io::Result<()> {
        Ok(())
    }

    pub fn installed() -> Vec<String> {
        Vec::new()
    }
}

#[cfg(not(windows))]
pub use other::{apply, forget, installed, open, opened, place, restore};

#[cfg(windows)]
pub use windows::{apply, forget, installed, open, opened, place, restore};

#[cfg(windows)]
mod windows {
    use std::path::Path;
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use std::{env, fs, thread};

    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Foundation::{CloseHandle, LPARAM, WAIT_OBJECT_0};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateFontIndirectW, DEFAULT_CHARSET, DeleteDC, DeleteObject, EnumFontFamiliesExW,
        FIXED_PITCH, GGI_MARK_NONEXISTING_GLYPHS, GetGlyphIndicesW, GetTextExtentPoint32W, HDC, LOGFONTW,
        RASTER_FONTTYPE, SYMBOL_CHARSET, SelectObject, TEXTMETRICW,
    };
    use windows_sys::Win32::System::Console::{
        CONSOLE_FONT_INFOEX, GetConsoleWindow, GetCurrentConsoleFontEx, GetStdHandle, STD_OUTPUT_HANDLE,
        SetCurrentConsoleFontEx,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

    use super::*;

    /// La letra que tenía la consola clásica antes de cambiarla.
    static BEFORE: OnceLock<CONSOLE_FONT_INFOEX> = OnceLock::new();
    /// Se ha abierto con `FLAG`: ya está en su ventana, o en lo más parecido que se ha podido abrir.
    static OPENED: AtomicBool = AtomicBool::new(false);

    /// Con este aviso, la ventana nueva le dice a la que la abre que ya está.
    const READY: &str = "Local\\ytmusic-tui-ventana";
    /// Lo que puede tardar en abrirse Windows Terminal la primera vez.
    const PATIENCE: u32 = 12_000;
    /// Lo que tarda en enterarse de que han cambiado sus ajustes, si está abierta.
    const NOTICED: Duration = Duration::from_millis(1200);
    /// Las que mejor se ven, de las que suele haber: se ofrecen primero.
    const BEST: [&str; 10] = [
        "Cascadia Mono",
        "Cascadia Code",
        "Cascadia Mono NF",
        "Cascadia Code NF",
        "JetBrains Mono",
        "JetBrainsMono Nerd Font",
        "Fira Code",
        "Consolas",
        "Lucida Console",
        "Courier New",
    ];

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// La aplicación se ha abierto en su ventana: avisa a la que la ha abierto, que ya se puede cerrar.
    pub fn opened() {
        OPENED.store(true, Ordering::Relaxed);
        // SAFETY: el nombre acaba en cero y el aviso solo se usa si se ha podido abrir.
        unsafe {
            let ready = OpenEventW(EVENT_MODIFY_STATE, 0, wide(READY).as_ptr());
            if !ready.is_null() {
                SetEvent(ready);
                CloseHandle(ready);
            }
        }
    }

    pub fn place() -> Place {
        // Windows Terminal dice el perfil a lo que abre ella; si es Windows quien abre el programa, con
        // doble clic, hay que preguntarle.
        let profile = env::var("WT_PROFILE_ID").ok();
        if profile.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(GUID)) {
            Place::Own
        } else if is_classic() {
            Place::Classic
        } else if profile.is_none() && files().any(|file| knows(&file)) && answers() {
            Place::Own
        } else {
            Place::Terminal
        }
    }

    /// La terminal contesta lo que dice nuestro perfil.
    fn answers() -> bool {
        ratatui::crossterm::ansi_support::supports_ansi()
            && crate::sixel::question("\x05").is_some_and(|answer| answer.contains(ANSWER))
    }

    /// Los ajustes de Windows Terminal que hay: la normal, la de prueba y la que no viene de la tienda.
    fn files() -> impl Iterator<Item = PathBuf> {
        const PLACES: [&str; 3] = [
            r"Packages\Microsoft.WindowsTerminal_8wekyb3d8bbwe\LocalState\settings.json",
            r"Packages\Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe\LocalState\settings.json",
            r"Microsoft\Windows Terminal\settings.json",
        ];
        let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
        local.into_iter().flat_map(|local| PLACES.map(|place| local.join(place))).filter(|file| file.exists())
    }

    fn knows(file: &Path) -> bool {
        fs::read_to_string(file).is_ok_and(|text| text.to_ascii_lowercase().contains(GUID))
    }

    /// Cambia un archivo de ajustes con `change`. Devuelve si ha cambiado algo.
    fn edit(file: &Path, change: impl Fn(&str) -> Result<Option<String>, String>) -> io::Result<bool> {
        let wrong = |why: String| io::Error::other(format!("los ajustes de Windows Terminal: {why}"));
        let text = fs::read_to_string(file)?;
        let Some(new) = change(&text).map_err(wrong)? else { return Ok(false) };
        // Quizá es un enlace a otro sitio: se cambia el archivo de verdad.
        let file = fs::canonicalize(file)?;
        let beside = |end: &str| {
            let mut name = file.file_name().unwrap_or_default().to_owned();
            name.push(end);
            file.with_file_name(name)
        };
        // Como estaba antes de tocarlo por primera vez.
        let copy = beside(".antes-de-ytmusic-tui");
        if !copy.exists() {
            fs::write(copy, &text)?;
        }
        // Primero en otro archivo: si algo falla a medias, el bueno sigue entero.
        let temporary = beside(".ytmusic-tui.tmp");
        fs::write(&temporary, new)?;
        let mut done = fs::rename(&temporary, &file);
        for _ in 0..5 {
            if done.is_ok() {
                break;
            }
            // Windows Terminal puede estar leyéndolo.
            thread::sleep(Duration::from_millis(50));
            done = fs::rename(&temporary, &file);
        }
        if done.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        done.map(|()| true)
    }

    /// Pone el perfil al día. Devuelve si ha cambiado algo.
    fn write(style: &Style) -> io::Result<bool> {
        forget_fragment();
        let program = env::current_exe()?;
        let mut style = style.clone();
        // Una letra sin acentos no sirve: con ella se veía fatal la ventana de la versión 0.8.0.
        if !style.font.name.is_empty() && !has_letters(&style.font.name) {
            style.font.name.clear();
        }
        let keys = style.keys(&program.to_string_lossy());
        let mut any = false;
        for file in files() {
            any |= edit(&file, |text| settings::with_profile(text, GUID, &keys))?;
        }
        Ok(any)
    }

    /// Quita el perfil de los ajustes de Windows Terminal.
    pub fn forget() -> io::Result<()> {
        for file in files().filter(|file| knows(file)) {
            edit(&file, |text| settings::without_profile(text, GUID))?;
        }
        Ok(())
    }

    /// Abre la aplicación en su propia ventana. Devuelve `false` si ya está en ella.
    pub fn open(style: &Style) -> io::Result<bool> {
        if OPENED.load(Ordering::Relaxed) || place() == Place::Own {
            return Ok(false);
        }
        let Some(terminal) = terminal().filter(|_| files().next().is_some()) else { return open_classic() };
        if write(style)? {
            thread::sleep(NOTICED);
        }
        // En la línea de Windows Terminal, un punto y coma separa dos órdenes.
        let plain = |text: std::ffi::OsString| text.to_string_lossy().replace(';', "\\;");
        // SAFETY: el nombre acaba en cero.
        let ready = unsafe { CreateEventW(null(), 1, 0, wide(READY).as_ptr()) };
        let started = Command::new(terminal)
            .args(["-w", "new", "-p", GUID, "--"])
            .arg(plain(env::current_exe()?.into()))
            .arg(FLAG)
            .args(env::args_os().skip(1).map(plain))
            .spawn();
        // SAFETY: el aviso es el que se acaba de crear, y no se usa después de cerrarlo.
        let done = unsafe {
            let done = started.is_ok() && WaitForSingleObject(ready, PATIENCE) == WAIT_OBJECT_0;
            CloseHandle(ready);
            done
        };
        started?;
        // La aplicación sigue donde está: no puede quedarse sin abrir.
        if done { Ok(true) } else { Err(io::Error::other("Windows Terminal no ha contestado")) }
    }

    /// `wt.exe`, si está Windows Terminal.
    fn terminal() -> Option<PathBuf> {
        // Es un alias: `exists` diría que no está.
        let there = |file: &PathBuf| fs::symlink_metadata(file).is_ok();
        let alias = env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join(r"Microsoft\WindowsApps\wt.exe"));
        let path = env::var_os("PATH").unwrap_or_default();
        alias.into_iter().chain(env::split_paths(&path).map(|folder| folder.join("wt.exe"))).find(there)
    }

    /// Sin Windows Terminal, la consola clásica: abrir un programa con `conhost.exe` lo deja en ella.
    fn open_classic() -> io::Result<bool> {
        let system = env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
        let mut window = Command::new(PathBuf::from(system).join(r"System32\conhost.exe"))
            .arg(env::current_exe()?)
            .arg(FLAG)
            .args(env::args_os().skip(1))
            .spawn()?;
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(100));
            if let Some(status) = window.try_wait()? {
                return Err(io::Error::other(format!("se ha cerrado al abrirse ({status})")));
            }
        }
        Ok(true)
    }

    /// Pone la letra, el fondo y lo demás, si la ventana lo permite.
    pub fn apply(place: Place, style: &Style) -> io::Result<()> {
        match place {
            Place::Terminal => Ok(()),
            Place::Own => write(style).map(|_| ()),
            Place::Classic => {
                // La de la ventana recién abierta puede no tener los dibujos que se usan.
                let opened = OPENED.load(Ordering::Relaxed);
                let bad = !style.font.name.is_empty() && !has_letters(&style.font.name);
                if bad || opened && style.font.name.is_empty() {
                    let name = installed().into_iter().next().unwrap_or_default();
                    return set(&Font { name, ..style.font });
                }
                set(&style.font)
            }
        }
    }

    /// La versión 0.7.0 dejaba aquí un perfil para Windows Terminal, que no siempre se notaba.
    fn forget_fragment() {
        let Some(local) = env::var_os("LOCALAPPDATA") else { return };
        let folder = PathBuf::from(local).join(r"Microsoft\Windows Terminal\Fragments\ytmusic-tui");
        if fs::remove_file(folder.join("ytmusic-tui.json")).is_ok() {
            // Si alguien ha puesto algo más en la carpeta, se queda.
            let _ = fs::remove_dir(folder);
        }
    }

    /// Deja la consola clásica como estaba.
    pub fn restore() {
        if BEFORE.get().is_some() {
            let _ = set(&Font::default());
        }
    }

    /// Con las terminales modernas, la ventana de la consola es una de mentira.
    fn is_classic() -> bool {
        let mut name = [0; 32];
        // SAFETY: se pasa el tamaño del texto; con una ventana nula devuelve 0.
        let len = unsafe { GetClassNameW(GetConsoleWindow(), name.as_mut_ptr(), name.len() as i32) };
        String::from_utf16_lossy(&name[..len.max(0) as usize]) == "ConsoleWindowClass"
    }

    fn set(font: &Font) -> io::Result<()> {
        // SAFETY: no recibe punteros.
        let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        let size = size_of::<CONSOLE_FONT_INFOEX>() as u32;
        if BEFORE.get().is_none() {
            let mut now = CONSOLE_FONT_INFOEX { cbSize: size, ..Default::default() };
            // SAFETY: la estructura dice su tamaño, como pide la función.
            if unsafe { GetCurrentConsoleFontEx(output, 0, &mut now) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let _ = BEFORE.set(now);
        }
        let mut new = *BEFORE.get().expect("se acaba de guardar");
        if !font.name.is_empty() {
            new.FaceName = face(&font.name);
            // La de antes puede ser de otra clase: que lo decida el sistema.
            (new.FontFamily, new.nFont) = (0, 0);
        }
        if font.size > 0 {
            // En píxeles, que a la escala normal son un tercio más que los puntos.
            new.dwFontSize.X = 0;
            new.dwFontSize.Y = (font.size * 4 / 3) as i16;
        }
        // SAFETY: la estructura dice su tamaño y solo se lee.
        if unsafe { SetCurrentConsoleFontEx(output, 0, &new) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// El nombre de una letra como lo quiere Windows: el último queda en cero, que marca el final.
    fn face(name: &str) -> [u16; 32] {
        let mut face = [0; 32];
        face.iter_mut().zip(name.encode_utf16().take(31)).for_each(|(to, from)| *to = from);
        face
    }

    /// Las letras instaladas en las que todos los caracteres miden lo mismo y que saben escribir en
    /// español. Primero, las mejores; después, por orden alfabético.
    pub fn installed() -> Vec<String> {
        unsafe extern "system" fn add(font: *const LOGFONTW, _: *const TEXTMETRICW, kind: u32, all: LPARAM) -> i32 {
            // SAFETY: el sistema da una letra válida, y `all` es la lista de `installed`, que espera.
            let (font, all) = unsafe { (&*font, &mut *(all as *mut Vec<String>)) };
            let end = font.lfFaceName.iter().position(|c| *c == 0).unwrap_or(font.lfFaceName.len());
            let name = String::from_utf16_lossy(&font.lfFaceName[..end]);
            // Las que empiezan por @ son para escribir en vertical.
            let fixed = font.lfPitchAndFamily & 3 == FIXED_PITCH;
            if fixed && kind != RASTER_FONTTYPE && font.lfCharSet != SYMBOL_CHARSET && !name.starts_with('@') {
                all.push(name);
            }
            1
        }
        let mut all: Vec<String> = Vec::new();
        let any = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        with_screen(|screen| {
            // SAFETY: `add` solo usa la lista mientras dura la llamada.
            unsafe { EnumFontFamiliesExW(screen, &any, Some(add), &raw mut all as LPARAM, 0) };
        });
        let place = |name: &String| BEST.iter().position(|best| best == name).unwrap_or(BEST.len());
        all.sort_unstable_by(|a, b| place(a).cmp(&place(b)).then_with(|| a.cmp(b)));
        all.dedup();
        all.retain(|name| has_letters(name));
        all
    }

    /// Si está instalada y tiene las letras del español, todas igual de anchas. En las que son para el
    /// chino, las que llevan acento pueden faltar o medir el doble.
    fn has_letters(name: &str) -> bool {
        let letters: Vec<u16> = "aáéíóúüñÑ¿¡".encode_utf16().collect();
        let mut found = vec![0; letters.len()];
        let mut widths = vec![0; letters.len()];
        let font = LOGFONTW { lfCharSet: DEFAULT_CHARSET, lfFaceName: face(name), ..Default::default() };
        with_screen(|screen| {
            // SAFETY: se pasa el tamaño de los textos, y la letra se suelta antes de borrarla.
            unsafe {
                let font = CreateFontIndirectW(&font);
                let before = SelectObject(screen, font);
                let (count, missing) = (letters.len() as i32, GGI_MARK_NONEXISTING_GLYPHS);
                GetGlyphIndicesW(screen, letters.as_ptr(), count, found.as_mut_ptr(), missing);
                for (letter, width) in letters.iter().zip(&mut widths) {
                    let mut size = SIZE::default();
                    GetTextExtentPoint32W(screen, letter, 1, &mut size);
                    *width = size.cx;
                }
                SelectObject(screen, before);
                DeleteObject(font);
            }
        });
        // Las que no están se marcan así.
        found.iter().all(|glyph| *glyph != 0xffff) && widths.iter().all(|width| *width == widths[0])
    }

    fn with_screen(work: impl FnOnce(HDC)) {
        // SAFETY: se borra al terminar y `work` no se queda con él.
        unsafe {
            let screen = CreateCompatibleDC(null_mut());
            work(screen);
            DeleteDC(screen);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::config::Config;

    fn style() -> Style {
        let config = Config::parse("[font]\nname = \"Consolas\"\nsize = 14\n[window]\nopacity = 80").unwrap();
        Style { font: config.font, window: config.window, background: None, image: None, strength: 35 }
    }

    /// El perfil tal como queda en un archivo de ajustes con el perfil de otra terminal por defecto.
    fn profile(style: &Style) -> Value {
        let text = r##"{ "defaultProfile": "{a}", "profiles": { "list": [
            { "guid": "{a}", "colorScheme": "Papel", "backgroundImage": "C:\\papel.png", "opacity": 50 } ] } }"##;
        let new = settings::with_profile(text, GUID, &style.keys(r"C:\Música\ytmusic-tui.exe")).unwrap().unwrap();
        let mut all: Value = serde_json::from_str(&new).unwrap();
        all["profiles"]["list"][1].take()
    }

    #[test]
    fn the_window_looks_like_the_terminal_until_something_is_chosen() {
        let seen = profile(&style());
        assert_eq!(seen["commandline"], r#""C:\Música\ytmusic-tui.exe""#);
        assert_eq!(seen["font"], json!({ "face": "Consolas", "size": 14 }));
        assert_eq!((&seen["colorScheme"], &seen["backgroundImage"]), (&json!("Papel"), &json!(r"C:\papel.png")));
        assert_eq!((&seen["opacity"], seen.get("background")), (&json!(80), None));
        // Con un tema con su propio fondo, solo se ve el suyo.
        let own = Style { background: Some([0x2e, 0x34, 0x40]), ..style() };
        assert_eq!((&profile(&own)["background"], &profile(&own)["backgroundImage"]), (&json!("#2E3440"), &json!("")));
        let image = Style { image: Some("C:\\gato.gif".into()), font: Font::default(), ..own };
        let seen = profile(&image);
        assert_eq!((&seen["backgroundImage"], &seen["backgroundImageOpacity"]), (&json!("C:\\gato.gif"), &json!(0.35)));
        assert_eq!(seen.get("font"), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_installed_ones_are_listed_once() {
        let all = installed();
        let mut once = all.clone();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), all.len());
        assert!(all.iter().all(|name| !name.is_empty() && !name.starts_with('@')), "{all:?}");
    }
}
