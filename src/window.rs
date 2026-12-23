//! La ventana propia, en Windows, y su tipo de letra.
//!
//! Dentro de una terminal, la letra, el margen y la imagen de fondo son cosa de la terminal: un programa
//! no puede cambiarlos. En la consola clásica de Windows sí se puede elegir la letra, no hay margen y el
//! cambio se ve al momento. Así que la ventana propia es una consola clásica, `conhost.exe`: abrir un
//! programa con él lo deja ahí aunque la terminal por defecto sea otra.
//! En los demás sistemas no hay nada parecido.

use std::io;

use crate::config::Font;

/// Se puede abrir una ventana propia.
pub const SUPPORTED: bool = cfg!(windows);

#[cfg(not(windows))]
mod other {
    use super::*;

    pub fn is_own() -> bool {
        false
    }

    pub fn open() -> io::Result<bool> {
        Ok(false)
    }

    pub fn apply(_: &Font) -> io::Result<()> {
        Ok(())
    }

    pub fn restore() {}

    pub fn installed() -> Vec<String> {
        Vec::new()
    }
}

#[cfg(not(windows))]
pub use other::{apply, installed, is_own, open, restore};

#[cfg(windows)]
pub use windows::{apply, installed, is_own, open, restore};

#[cfg(windows)]
mod windows {
    use std::path::PathBuf;
    use std::process::Command;
    use std::ptr::null_mut;
    use std::sync::OnceLock;
    use std::time::Duration;
    use std::{env, fs, thread};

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

    /// Marca el programa que ya se ha abierto en su ventana, para no abrir otra sin fin.
    const OPENED: &str = "YTMUSIC_TUI_WINDOW";
    /// La letra de la ventana propia mientras no se elige otra: tiene todos los dibujos que se usan.
    const LETTER: &str = "Cascadia Mono";

    /// Está en una ventana en la que se puede elegir la letra.
    pub fn is_own() -> bool {
        env::var_os(OPENED).is_some() || is_classic()
    }

    /// Abre la aplicación en su propia ventana. Devuelve `false` si ya está en ella.
    pub fn open() -> io::Result<bool> {
        if is_own() {
            return Ok(false);
        }
        let system = env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
        let mut window = Command::new(PathBuf::from(system).join(r"System32\conhost.exe"))
            .arg(env::current_exe()?)
            .args(env::args_os().skip(1))
            .env(OPENED, "1")
            .spawn()?;
        // Si se cierra nada más abrirse, la aplicación sigue donde está: no puede quedarse sin abrir.
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(100));
            if let Some(status) = window.try_wait()? {
                return Err(io::Error::other(format!("se ha cerrado al abrirse ({status})")));
            }
        }
        Ok(true)
    }

    /// Pone la letra si la ventana lo permite.
    pub fn apply(font: &Font) -> io::Result<()> {
        forget_profile();
        if !is_classic() {
            return Ok(());
        }
        let opened = env::var_os(OPENED).is_some();
        if opened && font.name.is_empty() && installed().iter().any(|name| name == LETTER) {
            return set(&Font { name: LETTER.into(), ..*font });
        }
        set(font)
    }

    /// La versión 0.7.0 dejaba aquí un perfil para Windows Terminal, que no siempre se notaba.
    fn forget_profile() {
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

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn the_installed_ones_are_listed_once() {
        let all = installed();
        assert!(all.is_sorted() && all.iter().all(|name| !name.is_empty() && !name.starts_with('@')), "{all:?}");
    }
}
