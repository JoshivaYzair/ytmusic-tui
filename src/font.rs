//! El tipo de letra, que en una consola no lo elige el programa: las letras las dibuja la terminal.
//!
//! - En Windows Terminal se usa lo que Microsoft ofrece a los programas para esto, un «fragmento»: un
//!   archivo aparte con un perfil llamado «YouTube Music» que tiene su propia letra. No se toca la
//!   configuración de la persona, y la terminal lo usa sola al abrir el ejecutable con doble clic.
//!   Solo lee los fragmentos al arrancar. <https://learn.microsoft.com/windows/terminal/json-fragment-extensions>
//! - En la consola clásica de Windows hay una función del sistema y el cambio se ve al momento.
//! - En los demás sistemas no hay nada parecido: se cambia en los ajustes de cada terminal.

use std::io;
#[cfg(any(windows, test))]
use std::{fs, path::Path};

#[cfg(any(windows, test))]
use serde_json::json;

use crate::config::Font;

/// Se puede cambiar desde la aplicación.
pub const SUPPORTED: bool = cfg!(windows);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// Ya se ve, o ya estaba así.
    Done,
    /// Se verá cuando la terminal vuelva a arrancar.
    Later,
}

/// Guarda en `folder` el perfil de `program` con esa letra, o lo quita si es la de la terminal.
/// Devuelve si ha cambiado algo.
#[cfg(any(windows, test))]
fn save(folder: &Path, program: &Path, font: &Font) -> io::Result<bool> {
    let file = folder.join("ytmusic-tui.json");
    if *font == Font::default() {
        return match fs::remove_file(file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
            // La carpeta es solo de la aplicación; si alguien ha puesto algo más, se queda.
            Ok(()) => {
                let _ = fs::remove_dir(folder);
                Ok(true)
            }
        };
    }
    let mut look = serde_json::Map::new();
    if !font.name.is_empty() {
        look.insert("face".into(), font.name.as_str().into());
    }
    if font.size > 0 {
        look.insert("size".into(), font.size.into());
    }
    let program = program.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    // La terminal reconoce el programa por esta orden, aunque se abra de otra manera.
    let profile = json!({ "name": "YouTube Music", "commandline": format!("\"{program}\""), "font": look });
    let text = format!("{:#}\n", json!({ "profiles": [profile] }));
    if fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Ok(false);
    }
    fs::create_dir_all(folder)?;
    fs::write(file, text)?;
    Ok(true)
}

#[cfg(not(windows))]
pub fn apply(_: &Font) -> io::Result<Applied> {
    Ok(Applied::Done)
}

#[cfg(not(windows))]
pub fn restore() {}

#[cfg(not(windows))]
pub fn installed() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
pub use windows::{apply, installed, restore};

#[cfg(windows)]
mod windows {
    use std::env;
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DEFAULT_CHARSET, DeleteDC, EnumFontFamiliesExW, FIXED_PITCH, LOGFONTW, RASTER_FONTTYPE,
        TEXTMETRICW,
    };
    use windows_sys::Win32::System::Console::{
        CONSOLE_FONT_INFOEX, GetConsoleWindow, GetCurrentConsoleFontEx, GetStdHandle, STD_OUTPUT_HANDLE,
        SetCurrentConsoleFontEx,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

    use super::*;

    /// La letra que tenía la consola clásica antes de cambiarla.
    static BEFORE: OnceLock<CONSOLE_FONT_INFOEX> = OnceLock::new();

    pub fn apply(font: &Font) -> io::Result<Applied> {
        let local = env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
        let folder = PathBuf::from(local).join(r"Microsoft\Windows Terminal\Fragments\ytmusic-tui");
        let changed = save(&folder, &env::current_exe()?, font)?;
        if is_classic() {
            set(font)?;
            return Ok(Applied::Done);
        }
        Ok(if changed { Applied::Later } else { Applied::Done })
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
            new.FaceName = [0; 32];
            // El último queda en cero: marca el final.
            new.FaceName.iter_mut().zip(font.name.encode_utf16().take(31)).for_each(|(to, from)| *to = from);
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

    /// Las letras instaladas en las que todos los caracteres miden lo mismo, por orden alfabético.
    pub fn installed() -> Vec<String> {
        unsafe extern "system" fn add(font: *const LOGFONTW, _: *const TEXTMETRICW, kind: u32, all: LPARAM) -> i32 {
            // SAFETY: el sistema da una letra válida, y `all` es la lista de `installed`, que espera.
            let (font, all) = unsafe { (&*font, &mut *(all as *mut Vec<String>)) };
            let end = font.lfFaceName.iter().position(|c| *c == 0).unwrap_or(font.lfFaceName.len());
            let name = String::from_utf16_lossy(&font.lfFaceName[..end]);
            // Las que empiezan por @ son para escribir en vertical.
            if font.lfPitchAndFamily & 3 == FIXED_PITCH as u8 && kind != RASTER_FONTTYPE && !name.starts_with('@') {
                all.push(name);
            }
            1
        }
        let mut all: Vec<String> = Vec::new();
        let any = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
        // SAFETY: `add` solo usa la lista mientras dura la llamada.
        unsafe {
            let screen = CreateCompatibleDC(null_mut());
            EnumFontFamiliesExW(screen, &any, Some(add), &raw mut all as LPARAM, 0);
            DeleteDC(screen);
        }
        all.sort_unstable();
        all.dedup();
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_is_written_once_and_removed() {
        let folder = std::env::temp_dir().join(format!("ytmusic-tui-font-{}", std::process::id())).join("app");
        let program = Path::new(r"C:\Mis programas\ytmusic-tui.exe");
        let save = |name: &str, size| super::save(&folder, program, &Font { name: name.into(), size }).unwrap();
        assert!(!save("", 0));
        assert!(save("Cascadia Code", 0) && !save("Cascadia Code", 0));
        assert!(save("Cascadia Code", 14));
        let text = fs::read_to_string(folder.join("ytmusic-tui.json")).unwrap();
        let found: serde_json::Value = serde_json::from_str(&text).unwrap();
        let profile = json!({
            "name": "YouTube Music",
            "commandline": "\"C:\\Mis programas\\ytmusic-tui.exe\"",
            "font": { "face": "Cascadia Code", "size": 14 },
        });
        assert_eq!(found, json!({ "profiles": [profile] }));
        assert!(save("", 0) && !folder.exists());
        fs::remove_dir(folder.parent().unwrap()).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn the_installed_ones_are_listed_once() {
        let all = installed();
        assert!(all.is_sorted() && all.iter().all(|name| !name.is_empty() && !name.starts_with('@')), "{all:?}");
    }
}
