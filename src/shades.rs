//! Los colores que tiene de verdad la terminal.
//!
//! Con el tema «terminal» los colores van por su nombre, y cuál es cada uno lo decide ella. Para pasar poco a poco
//! de uno a otro hay que saberlo, así que se le pregunta al abrir (OSC 4, 10 y 11). Windows Terminal contesta desde
//! la 1.22; con la que no contesta, no hay pasos intermedios.
//! <https://devblogs.microsoft.com/commandline/windows-terminal-preview-1-22-release/>

use std::fmt::Write;

use ratatui::style::Color;

use crate::image::Rgb;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shades {
    text: Option<Rgb>,
    ground: Option<Rgb>,
    named: [Option<Rgb>; 16],
}

impl Shades {
    /// Lo que hay que escribir para preguntarlo.
    pub fn question() -> String {
        let mut text = String::from("\x1b]10;?\x1b\\\x1b]11;?\x1b\\");
        for n in 0..16 {
            let _ = write!(text, "\x1b]4;{n};?\x1b\\");
        }
        text
    }

    /// Entiende la respuesta: `ESC ] 4 ; n ; rgb:RRRR/GGGG/BBBB` y el final, que puede ser de dos formas.
    pub fn new(answer: &str) -> Self {
        let mut shades = Self::default();
        for piece in answer.split("\x1b]").skip(1) {
            let piece = piece.split(['\x1b', '\x07']).next().unwrap_or_default();
            let Some((what, color)) = piece.rsplit_once(';') else { continue };
            let place = match what.split_once(';') {
                None if what == "10" => Some(&mut shades.text),
                None if what == "11" => Some(&mut shades.ground),
                Some(("4", n)) => n.parse().ok().and_then(|n: usize| shades.named.get_mut(n)),
                _ => None,
            };
            if let Some(place) = place {
                *place = understand(color);
            }
        }
        shades
    }

    /// El color exacto con el que se pinta el fondo.
    pub fn ground(&self, color: Color) -> Option<Rgb> {
        self.exact(color, self.ground)
    }

    /// Y el de las letras.
    pub fn ink(&self, color: Color) -> Option<Rgb> {
        self.exact(color, self.text)
    }

    fn exact(&self, color: Color, own: Option<Rgb>) -> Option<Rgb> {
        let at = match color {
            Color::Reset => return own,
            Color::Rgb(r, g, b) => return Some([r, g, b]),
            Color::Black => 0,
            Color::Red => 1,
            Color::Green => 2,
            Color::Yellow => 3,
            Color::Blue => 4,
            Color::Magenta => 5,
            Color::Cyan => 6,
            Color::Gray => 7,
            Color::DarkGray => 8,
            Color::LightRed => 9,
            Color::LightGreen => 10,
            Color::LightYellow => 11,
            Color::LightBlue => 12,
            Color::LightMagenta => 13,
            Color::LightCyan => 14,
            Color::White => 15,
            Color::Indexed(n) => n,
        };
        match at {
            0..16 => self.named[usize::from(at)],
            // Los demás son iguales en todas: un cubo de seis por lado y una escala de grises.
            16..232 => {
                let at = at - 16;
                Some([at / 36, at / 6 % 6, at % 6].map(|n| if n == 0 { 0 } else { 55 + 40 * n }))
            }
            _ => Some([8 + 10 * (at - 232); 3]),
        }
    }
}

/// `rgb:` y tres números en hexadecimal, de una a cuatro cifras cada uno.
fn understand(color: &str) -> Option<Rgb> {
    let mut parts = color.strip_prefix("rgb:")?.split('/').map(|part| {
        let n = u32::from_str_radix(part, 16).ok().filter(|_| (1..=4).contains(&part.len()))?;
        let most = (1 << (4 * part.len())) - 1;
        Some(((n * 255 + most / 2) / most) as u8)
    });
    let color = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(color)
}

/// Un color a la parte `share` del camino de uno a otro.
pub fn mix(from: Rgb, to: Rgb, share: f32) -> Color {
    let part = |i: usize| {
        let (from, to) = (f32::from(from[i]), f32::from(to[i]));
        (from + (to - from) * share.clamp(0.0, 1.0)).round() as u8
    };
    Color::Rgb(part(0), part(1), part(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_understood() {
        let answer = "\x1b[6;20;10t\x1b]10;rgb:3b3b/3333/2828\x1b\\\x1b]11;rgb:fa/f6/ee\x07\x1b]4;6;rgb:0/8/f\x1b\\\
                      \x1b]4;1;rgb:zz/00/00\x1b\\\x1b]4;99;rgb:00/00/00\x07\x1b[?61;4c";
        let shades = Shades::new(answer);
        assert_eq!(shades.ink(Color::Reset), Some([0x3b, 0x33, 0x28]));
        assert_eq!(shades.ground(Color::Reset), Some([0xfa, 0xf6, 0xee]));
        assert_eq!((shades.ink(Color::Cyan), shades.ink(Color::Red)), (Some([0, 136, 255]), None));
        assert_eq!(Shades::new("\x1b[?61c"), Shades::default());
        assert_eq!(Shades::new("\x1b]10;"), Shades::default());
        assert_eq!(understand("rgb:/1/2").or(understand("rgb:12345/1/2")).or(understand("rgb:1/2/3/4")), None);
    }

    #[test]
    fn colors_that_are_the_same_everywhere() {
        let shades = Shades::default();
        let of = |n| shades.ink(Color::Indexed(n));
        assert_eq!((of(16), of(231), of(208)), (Some([0; 3]), Some([255; 3]), Some([255, 135, 0])));
        assert_eq!((of(232), of(255), of(7)), (Some([8; 3]), Some([238; 3]), None));
        assert_eq!(mix([0, 100, 200], [100, 0, 200], 0.5), Color::Rgb(50, 50, 200));
    }
}
