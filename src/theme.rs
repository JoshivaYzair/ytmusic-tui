//! Temas de color. Cada uno son cuatro colores; de ellos salen todos los estilos.

use ratatui::style::{Color, Modifier, Style};

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub background: Color,
    pub text: Color,
    dim: Color,
    accent: Color,
}

/// Colores sueltos del archivo de configuración: sustituyen a los del tema, sea cual sea.
#[derive(Debug, Default)]
pub struct Colors {
    pub background: Option<Color>,
    pub text: Option<Color>,
    pub dim: Option<Color>,
    pub accent: Option<Color>,
}

impl Colors {
    pub fn is_empty(&self) -> bool {
        [self.background, self.text, self.dim, self.accent].iter().all(Option::is_none)
    }
}

/// El fondo y el texto de la terminal, y un color de su paleta.
const fn terminal(name: &'static str, accent: Color) -> Theme {
    Theme { name, background: Color::Reset, text: Color::Reset, dim: Color::Reset, accent }
}

const fn rgb(name: &'static str, [background, text, dim, accent]: [u32; 4]) -> Theme {
    Theme {
        name,
        background: Color::from_u32(background),
        text: Color::from_u32(text),
        dim: Color::from_u32(dim),
        accent: Color::from_u32(accent),
    }
}

impl Theme {
    /// El primero es el tema por defecto; la tecla de cambiar los recorre en este orden.
    pub const ALL: [Self; 11] = [
        // La paleta no se conoce: el cian se lee en casi todas; el azul, mejor sobre fondo claro.
        terminal("terminal", Color::Cyan),
        terminal("terminal-azul", Color::Blue),
        terminal("terminal-magenta", Color::Magenta),
        rgb("rojo", [0x0f0f0f, 0xe5e5e5, 0x7f7f7f, 0xff5a50]),
        rgb("nord", [0x2e3440, 0xd8dee9, 0x8892a6, 0x88c0d0]),
        rgb("dracula", [0x282a36, 0xf8f8f2, 0x6272a4, 0xff79c6]),
        rgb("gruvbox", [0x282828, 0xebdbb2, 0x928374, 0xfabd2f]),
        rgb("catppuccin", [0x1e1e2e, 0xcdd6f4, 0x7f849c, 0xcba6f7]),
        rgb("tokyo-night", [0x1a1b26, 0xc0caf5, 0x737aa2, 0x7aa2f7]),
        rgb("claro", [0xfaf6ee, 0x3b3a36, 0x857f73, 0xa8480f]),
        rgb("verde", [0x0a0a0a, 0xd0d0d0, 0x6c6c6c, 0x1db954]),
    ];

    pub fn find(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.name == name)
    }

    pub fn next(&self) -> Self {
        let at = Self::ALL.iter().position(|t| t.name == self.name).map_or(0, |i| i + 1);
        Self::ALL[at % Self::ALL.len()]
    }

    pub fn with(self, colors: &Colors) -> Self {
        Self {
            name: self.name,
            background: colors.background.unwrap_or(self.background),
            text: colors.text.unwrap_or(self.text),
            dim: colors.dim.unwrap_or(self.dim),
            accent: colors.accent.unwrap_or(self.accent),
        }
    }

    /// Texto secundario y bordes inactivos. El color de la terminal se atenúa: el gris de su
    /// paleta no sirve, porque en algunas es igual que el fondo.
    pub fn dim(&self) -> Style {
        match self.dim {
            Color::Reset => Style::new().add_modifier(Modifier::DIM),
            color => Style::new().fg(color),
        }
    }

    /// Encima de un borde atenuado, el texto no se atenúa.
    pub fn accent(&self) -> Style {
        Style::new().fg(self.accent).remove_modifier(Modifier::DIM)
    }

    /// Títulos y lo que suena. Sin negrita con los colores de la paleta: algunas terminales la
    /// muestran cambiando el color por su versión clara.
    pub fn strong(&self) -> Style {
        let style = self.accent();
        if matches!(self.accent, Color::Rgb(..)) { style.add_modifier(Modifier::BOLD) } else { style }
    }

    /// La fila seleccionada, con los colores al revés: así sirve también el fondo de la terminal,
    /// que no se puede usar como color de texto.
    pub fn selected(&self) -> Style {
        self.strong().bg(self.background).add_modifier(Modifier::REVERSED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contraste entre dos colores según WCAG 2: de 1 a 21.
    fn contrast(a: Color, b: Color) -> f64 {
        let light = |color| {
            let Color::Rgb(r, g, b) = color else { panic!("{color:?} no es exacto") };
            let part = |c: u8| {
                let c = f64::from(c) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_theme_can_be_read() {
        for t in Theme::ALL.iter().filter(|t| t.background != Color::Reset) {
            for (part, color, least) in [("text", t.text, 7.0), ("dim", t.dim, 3.0), ("accent", t.accent, 4.5)] {
                let got = contrast(color, t.background);
                assert!(got >= least, "{}: {part} tiene {got:.2} y hace falta {least}", t.name);
            }
        }
    }

    #[test]
    fn switching_goes_through_all_of_them_and_back() {
        let mut theme = Theme::ALL[0];
        for expected in Theme::ALL[1..].iter().chain(&Theme::ALL[..1]) {
            theme = theme.next();
            assert_eq!(theme.name, expected.name);
        }
    }

    #[test]
    fn the_terminal_theme_never_sets_a_background_or_a_text_color() {
        let t = Theme::ALL[0];
        assert_eq!((t.background, t.text, t.dim().fg), (Color::Reset, Color::Reset, None));
        assert_eq!(t.selected().bg, Some(Color::Reset));
        assert!(!t.strong().add_modifier.contains(Modifier::BOLD));
    }
}
