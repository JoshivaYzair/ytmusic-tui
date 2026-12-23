//! Abre una dirección en el navegador que use la persona.

use std::io;

#[cfg(windows)]
pub fn open(url: &str) -> io::Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // SAFETY: `url` acaba en cero y los demás punteros pueden ser nulos.
    let code = unsafe { ShellExecuteW(std::ptr::null_mut(), null(), url.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    // Según su documentación, hasta 32 son errores.
    if code as usize > 32 { Ok(()) } else { Err(io::Error::other(format!("error {}", code as usize))) }
}

#[cfg(not(windows))]
pub fn open(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};
    let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut command = Command::new(program);
    // Lo que escriba no puede ensuciar la pantalla.
    command.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Con algunos navegadores no termina hasta que se cierran: no se espera aquí.
    let mut child = command.spawn()?;
    std::thread::Builder::new().stack_size(64 * 1024).spawn(move || child.wait())?;
    Ok(())
}
