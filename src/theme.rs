//! Temas de color: de qué color es cada parte de la pantalla.
//!
//! Los que vienen incluidos son cuatro colores, y las demás partes los usan. Un tema propio es un
//! archivo que puede cambiar cualquiera de ellas; `config` lo lee y aquí llega ya mezclado.

use ratatui::style::{Color, Modifier, Style};
use toml::{Table, Value};

/// Lo que se puede colorear: su nombre en `[theme]`, su nombre en el menú y si admite un degradado.
/// Las cuatro primeras son colores; las demás pueden usarlas por su nombre.
pub const PARTS: [(&str, &str, bool); 19] = [
    ("background", "Fondo", false),
    ("text", "Texto", false),
    ("dim", "Texto secundario", false),
    ("accent", "Color principal", false),
    ("border", "Bordes", false),
    ("border_active", "Borde del panel activo", true),
    ("title", "Títulos", false),
    ("playing", "Canción que suena", false),
    ("selected", "Selección", false),
    ("selected_text", "Texto de la selección", false),
    ("progress", "Barra de progreso", true),
    ("progress_rest", "Resto de la barra", false),
    ("visualizer", "Visualizador", true),
    ("volume", "Volumen", true),
    ("lyrics", "Letra: la línea que suena", true),
    ("lyrics_next", "Letra: lo que falta", false),
    ("lyrics_past", "Letra: lo que ya ha sonado", false),
    ("scene", "Dibujo que se mueve detrás", true),
    ("notice", "Avisos", false),
];

/// Los colores básicos, por su posición en `PARTS`.
pub const BASIC: usize = 4;

/// Los temas incluidos: fondo, texto, texto secundario y color principal. El primero es el tema por
/// defecto; la tecla de cambiar los recorre en este orden.
pub const BUILT_IN: [(&str, [&str; BASIC]); 11] = [
    // La paleta no se conoce: el cian se lee en casi todas; el azul, mejor sobre fondo claro.
    ("terminal", ["reset", "reset", "reset", "cyan"]),
    ("terminal-azul", ["reset", "reset", "reset", "blue"]),
    ("terminal-magenta", ["reset", "reset", "reset", "magenta"]),
    ("rojo", ["#0f0f0f", "#e5e5e5", "#7f7f7f", "#ff5a50"]),
    ("nord", ["#2e3440", "#d8dee9", "#8892a6", "#88c0d0"]),
    ("dracula", ["#282a36", "#f8f8f2", "#6272a4", "#ff79c6"]),
    ("gruvbox", ["#282828", "#ebdbb2", "#928374", "#fabd2f"]),
    ("catppuccin", ["#1e1e2e", "#cdd6f4", "#7f849c", "#cba6f7"]),
    ("tokyo-night", ["#1a1b26", "#c0caf5", "#737aa2", "#7aa2f7"]),
    ("claro", ["#faf6ee", "#3b3a36", "#857f73", "#a8480f"]),
    ("verde", ["#0a0a0a", "#d0d0d0", "#6c6c6c", "#1db954"]),
];

/// Los colores de un tema incluido, como si estuvieran en `[theme]`.
pub fn built_in(name: &str) -> Option<Table> {
    let (_, colors) = BUILT_IN.iter().find(|(n, _)| *n == name)?;
    Some(PARTS.iter().zip(colors).map(|((key, ..), color)| ((*key).into(), Value::from(*color))).collect())
}

/// Uno o varios colores que se reparten a lo largo de algo.
#[derive(Debug, Clone)]
pub struct Gradient(Vec<Style>);

impl Gradient {
    /// Al menos uno.
    pub fn new(colors: Vec<Style>) -> Self {
        Self(colors)
    }

    /// Con un solo color no hay nada que repartir.
    pub fn is_flat(&self) -> bool {
        self.0.len() == 1
    }

    /// El color en un punto, de 0 a 1.
    pub fn at(&self, place: f32) -> Style {
        self.mix(place.clamp(0.0, 1.0) * (self.0.len() - 1) as f32)
    }

    /// El color en un punto de un camino cerrado: después del último vuelve el primero.
    pub fn around(&self, place: f32) -> Style {
        self.mix(place.rem_euclid(1.0) * self.0.len() as f32)
    }

    /// Los colores exactos se mezclan; de los de la paleta de la terminal se toma el más cercano.
    fn mix(&self, place: f32) -> Style {
        let color = |i: usize| self.0[i % self.0.len()];
        let (a, b) = (color(place as usize), color(place as usize + 1));
        let share = place.fract();
        if let (Some(Color::Rgb(r, g, b)), Some(Color::Rgb(r2, g2, b2))) = (a.fg, b.fg) {
            let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
            return a.fg(Color::Rgb(part(r, r2), part(g, g2), part(b, b2)));
        }
        if share < 0.5 { a } else { b }
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub name: String,
    pub background: Color,
    pub text: Color,
    dim: Style,
    accent: Style,
    pub border: Style,
    pub border_active: Gradient,
    title: Style,
    /// La canción que suena, en las listas.
    pub playing: Style,
    /// La fila seleccionada del panel activo.
    pub selected: Style,
    pub progress: Gradient,
    pub progress_rest: Style,
    pub visualizer: Gradient,
    pub volume: Gradient,
    lyrics: Gradient,
    pub lyrics_next: Style,
    pub lyrics_past: Style,
    pub scene: Gradient,
    /// Avisos y pistas, encima de los bordes.
    pub notice: Style,
    /// Cada color de `PARTS` tal como está escrito, y para enseñarlo.
    pub values: [String; PARTS.len()],
    samples: [Gradient; PARTS.len()],
}

impl Theme {
    /// Lee `[theme]` con todos sus colores puestos.
    pub fn new(table: &Table) -> Result<Self, String> {
        let known = |key: &str| key == "name" || PARTS.iter().any(|(part, ..)| *part == key);
        if let Some(key) = table.keys().find(|key| !known(key)) {
            let parts = PARTS.map(|(key, ..)| key).join(", ");
            return Err(format!("theme.{key}: no existe. Hay: {parts}"));
        }
        let lists = parts(|i| {
            let (key, _, gradient) = PARTS[i];
            let list = match table.get(key) {
                Some(Value::Array(list)) if gradient && !list.is_empty() => list.as_slice(),
                Some(one @ Value::String(_)) => std::slice::from_ref(one),
                _ if gradient => return Err(format!("theme.{key}: se esperaba un color o una lista de colores")),
                _ => return Err(format!("theme.{key}: se esperaba un color, como \"cyan\" o \"#ff8800\"")),
            };
            let texts = list.iter().map(|v| v.as_str().ok_or(format!("theme.{key}: se esperaban textos")));
            texts.collect::<Result<Vec<&str>, String>>()
        })?;
        let color = |i: usize, text: &str| {
            text.parse::<Color>().map_err(|_| format!("theme.{}: color desconocido: \"{text}\"", PARTS[i].0))
        };
        let [background, text, dim, accent] = [0, 1, 2, 3].map(|i| color(i, lists[i][0]));
        let (background, text, dim, accent) = (background?, text?, dim?, accent?);
        // Encima de un borde atenuado, lo demás no se atenúa.
        let ink = |color| Style::new().fg(color).remove_modifier(Modifier::DIM);
        // El color de la terminal se atenúa: el gris de su paleta no sirve, porque en algunas es
        // igual que el fondo.
        let dim = if dim == Color::Reset { Style::new().fg(text).add_modifier(Modifier::DIM) } else { ink(dim) };
        let style = |i: usize, name: &str| match name {
            "background" => Ok(ink(background)),
            "text" => Ok(ink(text)),
            "dim" => Ok(dim),
            "accent" => Ok(ink(accent)),
            other => color(i, other).map(ink),
        };
        let at = |key: &str| PARTS.iter().position(|(part, ..)| *part == key).expect("está en PARTS");
        let one = |key: &str| style(at(key), lists[at(key)][0]);
        let many = |key: &str| {
            let colors = lists[at(key)].iter().map(|name| style(at(key), name));
            colors.collect::<Result<_, _>>().map(Gradient)
        };
        let bar = one("selected")?;
        let selected = if lists[at("selected_text")][0] == "background" {
            // Con los colores al revés sirve también el fondo de la terminal, que no se puede usar
            // como color de texto.
            strong(bar).bg(background).add_modifier(Modifier::REVERSED)
        } else {
            one("selected_text")?.bg(bar.fg.unwrap_or(Color::Reset))
        };
        Ok(Self {
            name: table.get("name").and_then(Value::as_str).unwrap_or_default().into(),
            background,
            text,
            dim,
            accent: ink(accent),
            border: one("border")?,
            border_active: many("border_active")?,
            title: one("title")?,
            playing: one("playing")?,
            selected,
            progress: many("progress")?,
            progress_rest: one("progress_rest")?,
            visualizer: many("visualizer")?,
            volume: many("volume")?,
            lyrics: many("lyrics")?,
            lyrics_next: one("lyrics_next")?,
            lyrics_past: one("lyrics_past")?,
            scene: many("scene")?,
            notice: one("notice")?,
            samples: parts(|i| many(PARTS[i].0))?,
            values: lists.map(|list| list.join(", ")),
        })
    }

    /// El mismo con otros colores en algunas partes, tal como se escriben en `[theme]`.
    pub fn with(&self, colors: &[(usize, String)]) -> Self {
        let mut table = Table::new();
        for (i, ((key, ..), now)) in PARTS.iter().zip(&self.values).enumerate() {
            let text = colors.iter().rfind(|(part, _)| *part == i).map_or(now, |(_, color)| color);
            let mut all: Vec<Value> = text.split(", ").map(Value::from).collect();
            table.insert((*key).into(), if all.len() == 1 { all.remove(0) } else { Value::Array(all) });
        }
        Self::new(&table).map_or_else(|_| self.clone(), |theme| Self { name: self.name.clone(), ..theme })
    }

    /// Una muestra de un color de `PARTS`, por su posición; de un degradado, el punto `place`.
    pub fn sample(&self, part: usize, place: f32) -> Style {
        self.samples[part].at(place)
    }

    /// Texto normal.
    pub fn text(&self) -> Style {
        Style::new().fg(self.text)
    }

    /// Texto secundario.
    pub fn dim(&self) -> Style {
        self.dim
    }

    pub fn accent(&self) -> Style {
        self.accent
    }

    /// El color principal, para lo que está elegido en un panel que no es el activo.
    pub fn strong(&self) -> Style {
        strong(self.accent)
    }

    /// La línea de la letra que suena, en un punto de su ancho.
    pub fn lyrics(&self, place: f32) -> Style {
        strong(self.lyrics.at(place))
    }

    /// Lo que queda por cantar de la línea que suena.
    pub fn lyrics_waiting(&self) -> Style {
        strong(self.lyrics_next)
    }

    /// El título de un panel; el del activo se marca más.
    pub fn title(&self, active: bool) -> Style {
        if active { strong(self.title) } else { self.title }
    }
}

/// Sin negrita con los colores de la paleta: algunas terminales la muestran cambiando el color por
/// su versión clara.
fn strong(style: Style) -> Style {
    if matches!(style.fg, Some(Color::Rgb(..))) { style.add_modifier(Modifier::BOLD) } else { style }
}

/// Contraste entre dos colores según WCAG 2, de 1 a 21. `None` con los de la paleta de la terminal: no se sabe cuáles
/// son.
pub fn contrast(a: Color, b: Color) -> Option<f64> {
    let light = |color| {
        let Color::Rgb(r, g, b) = color else { return None };
        let part = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        Some(0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b) + 0.05)
    };
    let (a, b) = (light(a)?, light(b)?);
    Some(a.max(b) / a.min(b))
}

/// Blanco o negro: el que mejor se lee encima de un color exacto.
pub fn over(ground: Color) -> Color {
    const INKS: [Color; 2] = [Color::Rgb(0x10, 0x10, 0x10), Color::Rgb(0xff, 0xff, 0xff)];
    if contrast(INKS[0], ground) > contrast(INKS[1], ground) { INKS[0] } else { INKS[1] }
}

/// Ese color o, si encima de `ground` no llega al contraste `least`, uno más cerca del blanco o del negro.
pub fn readable(color: Color, ground: Color, least: f64) -> Color {
    let way = Gradient(vec![Style::new().fg(color), Style::new().fg(over(ground))]);
    let steps = (0..4_u8).filter_map(|step| way.at(f32::from(step) / 4.0).fg);
    steps.into_iter().find(|color| contrast(*color, ground) >= Some(least)).unwrap_or(over(ground))
}

/// Un valor por cada parte, o el primer error.
fn parts<T>(of: impl FnMut(usize) -> Result<T, String>) -> Result<[T; PARTS.len()], String> {
    let all: Vec<T> = (0..PARTS.len()).map(of).collect::<Result<_, _>>()?;
    Ok(all.try_into().unwrap_or_else(|_| unreachable!("hay uno por parte")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn theme(toml: &str) -> Theme {
        Config::parse(&format!("[theme]\n{toml}")).unwrap().theme
    }

    #[test]
    fn every_theme_can_be_read() {
        for (name, _) in BUILT_IN {
            let t = theme(&format!("name = \"{name}\""));
            if t.background == Color::Reset {
                continue;
            }
            let colors =
                [("text", t.text, 7.0), ("dim", t.dim.fg.unwrap(), 3.0), ("accent", t.accent.fg.unwrap(), 4.5)];
            for (part, color, least) in colors {
                let got = contrast(color, t.background).expect("son exactos");
                assert!(got >= least, "{name}: {part} tiene {got:.2} y hace falta {least}");
            }
        }
    }

    #[test]
    fn the_terminal_theme_never_sets_a_background_or_a_text_color() {
        let t = theme("");
        assert_eq!((t.background, t.text, t.dim().fg), (Color::Reset, Color::Reset, Some(Color::Reset)));
        assert_eq!(t.selected.bg, Some(Color::Reset));
        assert!(!t.strong().add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn a_part_can_use_another_color_by_its_name() {
        let t =
            theme("accent = \"#ff8800\"\nborder = \"accent\"\ntitle = \"red\"\nselected = \"dim\"\ndim = \"#888888\"");
        let orange = Some(Color::Rgb(0xff, 0x88, 0));
        assert_eq!((t.border.fg, t.playing.fg, t.title(true).fg), (orange, orange, Some(Color::Red)));
        assert_eq!(t.selected.fg, Some(Color::Rgb(0x88, 0x88, 0x88)));
        // Con su propio color de texto, la selección no va al revés.
        let t = theme("selected = \"#333333\"\nselected_text = \"white\"");
        assert_eq!((t.selected.fg, t.selected.bg), (Some(Color::White), Some(Color::Rgb(0x33, 0x33, 0x33))));
        assert!(!t.selected.add_modifier.contains(Modifier::REVERSED));
    }

    #[test]
    fn gradients_mix_exact_colors_and_not_the_ones_of_the_palette() {
        let t = theme("progress = [\"#000000\", \"#ffffff\"]\nvisualizer = [\"red\", \"blue\"]");
        let grey = |v| Some(Color::Rgb(v, v, v));
        assert_eq!([0.0, 0.5, 1.0, 2.0].map(|x| t.progress.at(x).fg), [0, 128, 255, 255].map(grey));
        // En un camino cerrado vuelve al principio sin saltos.
        assert_eq!([0.0, 0.25, 0.5, 0.75, 1.0].map(|x| t.progress.around(x).fg), [0, 128, 255, 128, 0].map(grey));
        assert_eq!([0.0, 0.4, 0.6].map(|x| t.visualizer.at(x).fg.unwrap()), [Color::Red, Color::Red, Color::Blue]);
        assert!(t.border_active.is_flat() && !t.progress.is_flat());
    }
}
