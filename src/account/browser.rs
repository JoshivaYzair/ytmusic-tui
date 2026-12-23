//! Abre una dirección en el navegador que use la persona, o un archivo en un editor.

use std::io;
use std::path::Path;

pub fn open(url: &str) -> io::Result<()> {
    start(url, None)
}

/// En Windows, el Bloc de notas: los archivos .toml no suelen tener un programa asignado.
pub fn edit(file: &Path) -> io::Result<()> {
    let file = file.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    if cfg!(windows) { start("notepad.exe", Some(&format!("\"{file}\""))) } else { start(file, None) }
}

#[cfg(windows)]
fn start(what: &str, arguments: Option<&str>) -> io::Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (what, arguments) = (wide(what), arguments.map(wide));
    let arguments = arguments.as_ref().map_or(null(), |a| a.as_ptr());
    // SAFETY: los textos acaban en cero y los demás punteros pueden ser nulos.
    let code = unsafe { ShellExecuteW(std::ptr::null_mut(), null(), what.as_ptr(), arguments, null(), SW_SHOWNORMAL) };
    // Según su documentación, hasta 32 son errores.
    if code as usize > 32 { Ok(()) } else { Err(io::Error::other(format!("error {}", code as usize))) }
}

#[cfg(not(windows))]
fn start(what: &str, _: Option<&str>) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut command = Command::new(program);
    if cfg!(target_os = "macos") && what.ends_with(".toml") {
        // En el editor de texto, aunque el tipo de archivo no tenga un programa asignado.
        command.arg("-t");
    }
    // Lo que escriba no puede ensuciar la pantalla.
    command.arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Con algunos navegadores no termina hasta que se cierran: no se espera aquí.
    let mut child = command.spawn()?;
    std::thread::Builder::new().stack_size(64 * 1024).spawn(move || child.wait())?;
    Ok(())
}
