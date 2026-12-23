//! El cuadro de Windows para elegir una imagen.
//!
//! Lo abre otro proceso de la misma aplicación, que termina al elegir. El cuadro carga medio Explorador, con lo
//! que tenga instalado la persona: así esa memoria se devuelve, y un fallo ahí no para la música.

use std::io;
use std::path::PathBuf;

/// Con esta opción, la aplicación solo enseña el cuadro y escribe lo que se elija.
pub const FLAG: &str = "--pick-image";

/// Pregunta por una imagen y espera a que se elija. `None`: la persona lo ha cerrado.
#[cfg(windows)]
pub fn ask() -> io::Result<Option<PathBuf>> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let mut command = Command::new(std::env::current_exe()?);
    command.arg(FLAG).stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    let out = command.output()?;
    if !out.status.success() {
        return Err(io::Error::other("no se ha podido abrir el cuadro para elegir"));
    }
    let path = String::from_utf8(out.stdout).map_err(io::Error::other)?;
    Ok((!path.is_empty()).then(|| path.into()))
}

#[cfg(not(windows))]
pub fn ask() -> io::Result<Option<PathBuf>> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Lo que hace el otro proceso: enseña el cuadro y devuelve la ruta elegida.
#[cfg(windows)]
pub fn show() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    // Cada filtro es un nombre y sus archivos; otro cero marca el final.
    let filter = wide("Imágenes (JPG, PNG, GIF)\0*.jpg;*.jpeg;*.png;*.gif\0");
    let title = wide("Elige la imagen de fondo");
    let mut file = vec![0u16; 4096];
    let mut options = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        // La de la terminal, que es donde se acaba de pulsar la tecla: así sale delante.
        // SAFETY: no recibe nada.
        hwndOwner: unsafe { GetForegroundWindow() },
        lpstrFilter: filter.as_ptr(),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: los textos acaban en cero y viven más que la llamada, y se dice lo que cabe en `file`.
    let chosen = unsafe { GetOpenFileNameW(&mut options) } != 0;
    let end = file.iter().position(|c| *c == 0).unwrap_or(0);
    chosen.then(|| String::from_utf16_lossy(&file[..end]))
}

#[cfg(not(windows))]
pub fn show() -> Option<String> {
    None
}
