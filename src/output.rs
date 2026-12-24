//! La salida a la terminal, un fotograma cada vez.
//!
//! Un fotograma son muchos trozos pequeños. Si llegaran sueltos, la terminal podría enseñarlo a medio dibujar, y eso
//! se ve como un parpadeo. Aquí se juntan, se mandan de una vez y se avisa de dónde empieza y dónde acaba, para que
//! lo enseñe entero. La terminal que no conoce el aviso no le hace caso.
//! <https://github.com/contour-terminal/vt-extensions/blob/master/synchronized-output.md>

use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

const START: &[u8] = b"\x1b[?2026h";
const END: &[u8] = b"\x1b[?2026l";
/// Lo que se guarda para el siguiente fotograma. Uno con imágenes ocupa mucho más, y es raro.
const KEEP: usize = 64 * 1024;
/// Lo que ocupa como mucho un fotograma en el que solo se coloca el cursor.
const CURSOR: usize = 24;

/// Lo que se escribe en ella fuera de un fotograma sale al vaciarla, como en cualquier otra.
#[derive(Debug, Clone, Default)]
pub struct Output(Rc<RefCell<Frame>>);

#[derive(Debug, Default)]
struct Frame {
    text: Vec<u8>,
    open: bool,
    /// Cómo acabó el anterior.
    tail: Vec<u8>,
}

impl Output {
    /// Lo que se escriba mientras dura `draw` sale junto.
    pub fn frame<T>(&mut self, draw: impl FnOnce(&mut Self) -> io::Result<T>) -> io::Result<T> {
        self.flush()?;
        {
            let mut frame = self.0.borrow_mut();
            frame.open = true;
            frame.text.extend(START);
        }
        let done = draw(self);
        let mut frame = self.0.borrow_mut();
        frame.open = false;
        if frame.is_new() {
            frame.text.extend(END);
            send(&frame.text)?;
        }
        frame.text.clear();
        frame.text.shrink_to(KEEP);
        done
    }
}

impl Frame {
    /// Si cambia algo: aunque no haya nada distinto que dibujar, el cursor se vuelve a colocar siempre.
    fn is_new(&mut self) -> bool {
        let text = &self.text[START.len()..];
        if text.len() <= CURSOR && self.tail.ends_with(text) {
            return false;
        }
        self.tail.clear();
        self.tail.extend(&text[text.len().saturating_sub(CURSOR)..]);
        true
    }
}

impl Write for Output {
    fn write(&mut self, text: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().text.extend(text);
        Ok(text.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut frame = self.0.borrow_mut();
        if !frame.open && !frame.text.is_empty() {
            send(&frame.text)?;
            frame.text.clear();
        }
        Ok(())
    }
}

#[cfg(not(windows))]
fn send(text: &[u8]) -> io::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(text)?;
    out.flush()
}

/// La biblioteca estándar lo partiría en trozos de 4 KB, y la terminal podría dibujar entre uno y otro.
#[cfg(windows)]
fn send(text: &[u8]) -> io::Result<()> {
    use std::ptr;

    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE, WriteConsoleW};

    let mut out = io::stdout().lock();
    out.flush()?;
    // SAFETY: la salida del programa sigue abierta mientras dura, y `mode` puede recibir el modo.
    let (console, is_console) = unsafe {
        let (console, mut mode) = (GetStdHandle(STD_OUTPUT_HANDLE), 0);
        (console, GetConsoleMode(console, &mut mode) != 0)
    };
    let Some(text) = str::from_utf8(text).ok().filter(|_| is_console) else {
        out.write_all(text)?;
        return out.flush();
    };
    let text: Vec<u16> = text.encode_utf16().collect();
    let mut left = &text[..];
    while !left.is_empty() {
        let mut written = 0;
        // SAFETY: `left` tiene las letras que se dicen, y `written` puede recibir cuántas se han escrito.
        let done = unsafe { WriteConsoleW(console, left.as_ptr(), left.len() as u32, &mut written, ptr::null()) };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        left = &left[(written as usize).min(left.len())..];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_changes_nothing_is_not_sent() {
        let mut frame = Frame::default();
        let mut is_new = |text: &str| {
            frame.text = [START, text.as_bytes()].concat();
            frame.is_new()
        };
        assert!(is_new("\x1b[?25l"));
        assert!(!is_new("\x1b[?25l"));
        assert!(is_new("\x1b[1;1HLuz\x1b[?25l"));
        assert!(!is_new("\x1b[?25l"));
        assert!(is_new("\x1b[?25h\x1b[3;4H"));
        assert!(!is_new("\x1b[?25h\x1b[3;4H"));
        assert!(is_new("\x1b[?25l"));
    }
}
