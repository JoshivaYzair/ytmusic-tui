//! El margen que la terminal deja alrededor de las celdas usa su propio color de fondo, y
//! ahí no se puede dibujar. Estas órdenes (OSC 11 y OSC 111) le piden que use el del tema y
//! que recupere el suyo. Las terminales que no las conocen las ignoran.

use std::fmt;
use std::io::{self, stdout};
use std::panic;
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use ratatui::crossterm::{Command, execute};
use ratatui::style::Color;

struct Set(u8, u8, u8);

impl Command for Set {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        write!(f, "\x1b]11;rgb:{:02x}/{:02x}/{:02x}\x1b\\", self.0, self.1, self.2)
    }

    // Las consolas antiguas sin secuencias ANSI no tienen equivalente.
    #[cfg(windows)]
    fn execute_winapi(&self) -> io::Result<()> {
        Ok(())
    }
}

struct Reset;

impl Command for Reset {
    fn write_ansi(&self, f: &mut impl fmt::Write) -> fmt::Result {
        f.write_str("\x1b]111\x1b\\")
    }

    #[cfg(windows)]
    fn execute_winapi(&self) -> io::Result<()> {
        Ok(())
    }
}

/// El margen tiene un color del tema y hay que devolverle el suyo.
static PAINTED: AtomicBool = AtomicBool::new(false);

/// Pinta el margen, o lo restaura si el color no es exacto ("#rrggbb"): los que llevan nombre
/// dependen de la paleta de la terminal, y "reset" ya coincide con su fondo.
pub fn set(color: Color) -> io::Result<()> {
    static HOOK: Once = Once::new();
    let Color::Rgb(r, g, b) = color else { return reset() };
    HOOK.call_once(|| {
        let hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            let _ = reset();
            hook(info);
        }));
    });
    PAINTED.store(true, Relaxed);
    execute!(stdout(), Set(r, g, b))
}

/// Devuelve a la terminal su color de fondo, si se había cambiado.
pub fn reset() -> io::Result<()> {
    if PAINTED.swap(false, Relaxed) { execute!(stdout(), Reset) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences() {
        let mut out = String::new();
        Set(0x0a, 0, 0xff).write_ansi(&mut out).unwrap();
        Reset.write_ansi(&mut out).unwrap();
        assert_eq!(out, "\x1b]11;rgb:0a/00/ff\x1b\\\x1b]111\x1b\\");
    }

    #[test]
    fn only_exact_colors() {
        for color in [Color::Reset, Color::Black] {
            set(color).unwrap();
            assert!(!PAINTED.load(Relaxed));
        }
    }
}
