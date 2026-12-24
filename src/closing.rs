//! Avisa cuando se va a cerrar la ventana de la terminal, para guardar antes por dónde se iba.

/// Llama a `tell` una vez cuando se cierra la ventana o la sesión.
///
/// Al cerrar la sesión o apagar, Windows no avisa por aquí a los programas que han cargado `user32.dll`, y las
/// teclas multimedia la cargan: queda entonces lo guardado en el último cambio de canción o pausa.
#[cfg(windows)]
pub fn watch(tell: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
    use std::sync::OnceLock;
    use std::time::Duration;
    use windows_sys::Win32::System::Console::{
        CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    static TELL: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

    unsafe extern "system" fn closing(event: u32) -> BOOL {
        if !matches!(event, CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT) {
            return 0;
        }
        if let Some(tell) = TELL.get() {
            tell();
        }
        // Windows termina el programa cuando esto vuelve, o a los 5 segundos. Lo normal es que antes haya
        // terminado él solo.
        std::thread::sleep(Duration::from_secs(4));
        1
    }

    if TELL.set(Box::new(tell)).is_err() {
        return Ok(());
    }
    // SAFETY: es una función de este programa, que está mientras dure.
    if unsafe { SetConsoleCtrlHandler(Some(closing), 1) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(unix)]
pub fn watch(tell: impl Fn() + Send + Sync + 'static) -> std::io::Result<()> {
    use signal_hook::consts::{SIGHUP, SIGTERM};
    let mut signals = signal_hook::iterator::Signals::new([SIGHUP, SIGTERM])?;
    // Duerme hasta que llega una.
    std::thread::Builder::new().name("cierre".into()).stack_size(128 * 1024).spawn(move || {
        if signals.forever().next().is_some() {
            tell();
        }
    })?;
    Ok(())
}
