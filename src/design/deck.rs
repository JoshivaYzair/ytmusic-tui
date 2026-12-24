//! El reproductor de la persona: cada línea del dibujo es una fila, y lo que va entre llaves cambia con la
//! música. `{titulo}`, `{progreso}` o `{play}`, que es un botón.

use std::path::Path;

use toml::Value;
use unicode_width::UnicodeWidthStr;

use super::{Align, Ink, Size, Skin, ink, known, parts, text};
use crate::command::fold;
use crate::keys::Action;
use crate::layout::Borders;

/// Lo que se puede poner entre llaves: su nombre, el mismo en inglés y lo que es.
macro_rules! fields {
    ($($field:ident $name:literal $other:literal $about:literal;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Field { $($field),* }

        impl Field {
            pub const ALL: &'static [(Field, &'static str, &'static str, &'static str)] =
                &[$((Field::$field, $name, $other, $about)),*];
        }
    };
}

fields! {
    Title "titulo" "title" "el título";
    Artist "artista" "artist" "el artista";
    Album "album" "album" "el álbum";
    About "detalle" "about" "el artista y el álbum";
    State "estado" "state" "Reproduciendo, En pausa, Cargando…";
    Icon "simbolo" "icon" "lo mismo, con un símbolo";
    Elapsed "tiempo" "elapsed" "por dónde va";
    Total "total" "total" "lo que dura";
    Left "falta" "left" "lo que queda";
    Progress "progreso" "progress" "la barra de progreso; con clic va a ese punto";
    Volume "volumen" "volume" "el dibujo del volumen; con clic lo cambia";
    Percent "porcentaje" "percent" "el volumen, en número";
    Bars "barras" "bars" "unas barras pequeñas que siguen a la música";
    Place "puesto" "place" "qué canción de la cola es: 3/25";
    After "despues" "after" "la canción que viene después";
    Lyric "letra" "lyric" "la línea de la letra que suena";
    NextLyric "letra-despues" "next-lyric" "la línea que viene después";
    ShuffleMode "modo-aleatorio" "shuffle-mode" "sí o no";
    RepeatMode "modo-repetir" "repeat-mode" "no, todo o una";
    Previous "anterior" "previous" "botón: la canción anterior";
    Play "play" "pausa" "botón: reproducir o pausar";
    Next "siguiente" "next" "botón: la canción siguiente";
    Back "atras" "back" "botón: retroceder unos segundos";
    Forward "adelante" "forward" "botón: avanzar unos segundos";
    Shuffle "aleatorio" "shuffle" "botón: aleatorio";
    Repeat "repetir" "repeat" "botón: repetir todo, una o nada";
    Like "gusta" "like" "botón: me gusta";
    Quieter "menos" "quieter" "botón: bajar el volumen";
    Louder "mas" "louder" "botón: subir el volumen";
    Queue "cola" "queue" "botón: ver la cola";
    Save "guardar" "save" "botón: guardar en una playlist";
    Search "buscar" "search" "botón: buscar";
    Menu "menu" "customize" "botón: personalizar";
}

impl Field {
    fn read(name: &str) -> Option<Self> {
        let name = fold(name);
        Self::ALL.iter().find(|(_, own, other, _)| *own == name || *other == name).map(|(field, ..)| *field)
    }

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(field, ..)| *field == self).map_or("", |(_, name, ..)| name)
    }

    /// Lo que hace al pulsarlo, si es un botón.
    pub fn action(self) -> Option<Action> {
        Some(match self {
            Self::Previous => Action::Previous,
            Self::Play => Action::PlayPause,
            Self::Next => Action::Next,
            Self::Back => Action::SeekBack,
            Self::Forward => Action::SeekForward,
            Self::Shuffle => Action::Shuffle,
            Self::Repeat => Action::Repeat,
            Self::Like => Action::Like,
            Self::Quieter => Action::VolumeDown,
            Self::Louder => Action::VolumeUp,
            Self::Queue => Action::QueueShow,
            Self::Save => Action::Save,
            Self::Search => Action::Search,
            Self::Menu => Action::Customize,
            _ => return None,
        })
    }
}

/// La forma de los botones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shape {
    /// Solo el símbolo.
    Plain,
    Brackets,
    #[default]
    Filled,
    /// Estos dos ocupan también la fila de encima y la de debajo.
    Round,
    Box,
}

impl Shape {
    pub const ALL: [(Self, &str); 5] = [
        (Self::Plain, "plain"),
        (Self::Brackets, "brackets"),
        (Self::Filled, "filled"),
        (Self::Round, "round"),
        (Self::Box, "box"),
    ];

    pub fn is_tall(self) -> bool {
        matches!(self, Self::Round | Self::Box)
    }
}

/// Un trozo de una línea.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    /// El sitio de la portada en esta línea.
    Cover(u16),
    /// Un hueco: sin tamaño, todo lo que sobra.
    Gap(Option<Size>),
    Field(Field, Option<Size>, Align),
}

#[derive(Debug, Clone)]
pub struct Deck {
    source: Box<str>,
    pub lines: Vec<Vec<Piece>>,
    /// Sin marco, `None`; con el de siempre, vacío.
    pub borders: Option<Option<Borders>>,
    /// Lo que va sobre el marco, arriba y abajo.
    pub title: Vec<Piece>,
    pub foot: Vec<Piece>,
    pub shape: Shape,
    /// El de lo que no tiene uno suyo, el de las letras del dibujo, y el del fondo.
    pub text: Option<Ink>,
    pub background: Option<Ink>,
    colors: Vec<(Field, Ink)>,
    /// Lo que se escribe dentro de una etiqueta.
    tags: Vec<Field>,
}

/// Dos son iguales si se escriben igual.
impl PartialEq for Deck {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

pub(super) const OPTIONS: [&str; 8] = ["borders", "title", "foot", "buttons", "colors", "text", "background", "tags"];
/// Con menos seguidas, son letras del dibujo.
const LEAST_COVER: usize = 4;

impl Deck {
    pub fn open(file: &Path) -> Result<Self, String> {
        Self::parse(&super::open(file)?)
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        let (table, drawing) = parts(source)?;
        known(&table, &OPTIONS)?;
        if drawing.len() > 30 {
            return Err("el reproductor no puede tener más de 30 líneas".into());
        }
        let line = |(i, text): (usize, &&str)| pieces(text).map_err(|e| format!("línea {} del dibujo: {e}", i + 1));
        let edge = |key: &str| match text(&table, key)? {
            Some(text) => pieces(text).map_err(|e| format!("{key}: {e}")),
            None => Ok(Vec::new()),
        };
        let shape = match text(&table, "buttons")? {
            None => Shape::default(),
            Some(name) => {
                Shape::ALL.iter().find(|(_, own)| *own == name).map(|(shape, _)| *shape).ok_or_else(|| {
                    let all = Shape::ALL.map(|(_, name)| name).join(", ");
                    format!("buttons: no existe \"{name}\". Hay: {all}")
                })?
            }
        };
        let field = |key: &str, name: &str| {
            Field::read(name).ok_or_else(|| format!("{key}: no existe {{{name}}}. Hay: {}", names()))
        };
        let colors = match table.get("colors") {
            None => Vec::new(),
            Some(Value::Table(all)) => {
                let one = |(name, color): (&String, &Value)| {
                    let color = Ink::read(color.as_str().unwrap_or_default()).map_err(|e| format!("colors: {e}"))?;
                    Ok((field("colors", name)?, color))
                };
                all.iter().map(one).collect::<Result<_, String>>()?
            }
            Some(_) => return Err("colors: se esperaba { titulo = \"yellow\", play = \"#ff5a50\" }".into()),
        };
        let tags = match table.get("tags") {
            None => Vec::new(),
            Some(Value::Array(all)) => {
                all.iter().map(|name| field("tags", name.as_str().unwrap_or_default())).collect::<Result<_, _>>()?
            }
            Some(_) => return Err("tags: se esperaba una lista, como [\"estado\"]".into()),
        };
        let borders = match text(&table, "borders")? {
            None => Some(None),
            Some("none") => None,
            Some(name) => Some(Some(Borders::try_from(name.to_owned())?)),
        };
        Ok(Self {
            source: source.into(),
            lines: drawing.iter().enumerate().map(line).collect::<Result<_, _>>()?,
            borders,
            title: edge("title")?,
            foot: edge("foot")?,
            shape,
            text: ink(&table, "text")?,
            background: ink(&table, "background")?,
            colors,
            tags,
        })
    }

    /// Las filas que ocupa.
    pub fn height(&self) -> u16 {
        self.lines.len() as u16 + if self.borders.is_some() { 2 } else { 0 }
    }

    /// El marco que lleva: el que se haya pedido para el reproductor o el suyo. El de siempre es `Some(None)`.
    pub fn frame<'a>(&'a self, skin: &'a Skin) -> Option<Option<&'a Borders>> {
        match &skin.borders {
            Some(borders) if borders.name == "none" => None,
            Some(borders) => Some(Some(borders)),
            None => self.borders.as_ref().map(Option::as_ref),
        }
    }

    /// Si enseña la portada.
    pub fn has_cover(&self) -> bool {
        self.lines.iter().flatten().any(|piece| matches!(piece, Piece::Cover(_)))
    }

    pub fn color(&self, field: Field) -> Option<Ink> {
        self.colors.iter().find(|(own, _)| *own == field).map(|(_, color)| *color)
    }

    pub fn is_tag(&self, field: Field) -> bool {
        self.tags.contains(&field)
    }

    /// Si enseña algo, en el dibujo o en el marco.
    pub fn has(&self, field: Field) -> bool {
        let mut all = self.lines.iter().flatten().chain(&self.title).chain(&self.foot);
        all.any(|piece| matches!(piece, Piece::Field(own, ..) if *own == field))
    }
}

fn names() -> String {
    Field::ALL.iter().map(|(_, name, ..)| *name).collect::<Vec<_>>().join(", ")
}

/// Los trozos de una línea.
fn pieces(line: &str) -> Result<Vec<Piece>, String> {
    let mut all = Vec::new();
    let mut rest = line;
    while !rest.is_empty() {
        let covers = rest.bytes().take_while(|b| *b == b'#').count();
        if covers >= LEAST_COVER {
            all.push(Piece::Cover(covers as u16));
            rest = &rest[covers..];
            continue;
        }
        if let Some((name, after)) = rest.strip_prefix('{').and_then(|rest| rest.split_once('}')) {
            all.push(piece(name)?);
            rest = after;
            continue;
        }
        // Hasta donde empiece otra cosa. Lo primero ya se sabe que es una letra.
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let end = [rest[first..].find('{'), rest[first..].find(&"#".repeat(LEAST_COVER))];
        let end = end.into_iter().flatten().min().map_or(rest.len(), |at| at + first);
        let (text, after) = rest.split_at(end);
        if text.contains(char::is_control) {
            return Err("no puede haber tabuladores: usa espacios".into());
        }
        match all.last_mut() {
            Some(Piece::Text(before)) => before.push_str(text),
            _ => all.push(Piece::Text(text.into())),
        }
        rest = after;
    }
    Ok(all)
}

/// Lo que va entre llaves: `titulo`, `titulo:20`, `volumen:30%>`, `>` o `:4`.
fn piece(inside: &str) -> Result<Piece, String> {
    let inside = inside.trim();
    if inside == ">" {
        return Ok(Piece::Gap(None));
    }
    let (name, size) = inside.split_once(':').map_or((inside, None), |(name, size)| (name.trim(), Some(size.trim())));
    let (size, align) = match size {
        None => (None, Align::Left),
        Some(size) => {
            let (number, align) = match size.as_bytes().last() {
                Some(b'>') => (&size[..size.len() - 1], Align::Right),
                Some(b'^') => (&size[..size.len() - 1], Align::Center),
                Some(b'<') => (&size[..size.len() - 1], Align::Left),
                _ => (size, Align::Left),
            };
            let size = Size::read(number)
                .ok_or_else(|| format!("{{{inside}}}: detrás de los dos puntos va un número, como 20 o 30%"))?;
            (Some(size), align)
        }
    };
    if name.is_empty() && size.is_some() {
        return Ok(Piece::Gap(size));
    }
    let field = Field::read(name).ok_or_else(|| format!("no existe {{{inside}}}. Hay: >, {}", names()))?;
    Ok(Piece::Field(field, size, align))
}

/// Lo que mide cada trozo de una línea de `width` celdas. `own` es lo que mide de por sí cada uno; los que no
/// dicen nada se reparten lo que sobra, y los textos, `soft`, ceden si no caben todos.
pub fn share(pieces: &[Piece], width: u16, own: impl Fn(Field) -> Own) -> Vec<u16> {
    let mut sizes: Vec<u16> = Vec::with_capacity(pieces.len());
    let (mut bars, mut gaps, mut soft) = (Vec::new(), Vec::new(), Vec::new());
    for (i, piece) in pieces.iter().enumerate() {
        sizes.push(match piece {
            Piece::Text(text) => text.width() as u16,
            Piece::Cover(cells) => *cells,
            Piece::Gap(Some(size)) | Piece::Field(_, Some(size), _) => size.of(width),
            Piece::Gap(None) => {
                gaps.push(i);
                0
            }
            Piece::Field(field, None, _) => match own(*field) {
                Own::Cells(cells) => cells,
                Own::Soft(cells) => {
                    soft.push(i);
                    cells
                }
                Own::Rest => {
                    bars.push(i);
                    0
                }
            },
        });
    }
    // Una barra de menos no dice nada.
    let least = 4 * bars.len() as u16;
    let used = |sizes: &[u16]| sizes.iter().map(|size| u32::from(*size)).sum::<u32>();
    let mut over = (used(&sizes) + u32::from(least)).saturating_sub(width.into());
    while over > 0 {
        // Se le quita al más largo, para que se lea algo de todos.
        let Some(longest) = soft.iter().copied().max_by_key(|i| sizes[*i]).filter(|i| sizes[*i] > 1) else { break };
        sizes[longest] -= 1;
        over -= 1;
    }
    let free = u32::from(width).saturating_sub(used(&sizes)) as u16;
    let takers = if bars.is_empty() { gaps } else { bars };
    for (n, i) in takers.iter().enumerate() {
        let count = takers.len() as u16;
        // Lo que no se puede repartir va a los primeros.
        sizes[*i] = free / count + u16::from((n as u16) < free % count);
    }
    sizes
}

/// Lo que mide un campo que no dice su tamaño.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    Cells(u16),
    /// Un texto, que se puede cortar.
    Soft(u16),
    /// Lo que quede en la línea.
    Rest,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(text: &str) -> Deck {
        Deck::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
    }

    #[test]
    fn a_line_has_words_fields_gaps_and_the_cover() {
        let deck = deck("===\n ##### {Título} · {artist:20^}{>}{volumen:30%>}\n{:3}# {play}\n\n");
        let text = |text: &str| Piece::Text(text.into());
        assert_eq!(
            deck.lines[0],
            [
                text(" "),
                Piece::Cover(5),
                text(" "),
                Piece::Field(Field::Title, None, Align::Left),
                text(" · "),
                Piece::Field(Field::Artist, Some(Size::Cells(20)), Align::Center),
                Piece::Gap(None),
                Piece::Field(Field::Volume, Some(Size::Percent(30)), Align::Right),
            ]
        );
        let play = Piece::Field(Field::Play, None, Align::Left);
        assert_eq!(deck.lines[1], [Piece::Gap(Some(Size::Cells(3))), text("# "), play]);
        assert_eq!((deck.lines.len(), deck.height()), (2, 4));
        assert!(deck.has(Field::Play) && !deck.has(Field::Next));
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, expected) in [
            ("{titulo}", "falta una línea con ==="),
            ("===\n", "falta el dibujo"),
            ("===\nhola\n{titlo}", "línea 2 del dibujo: no existe {titlo}. Hay: >, titulo"),
            ("===\n{titulo:x}", "como 20 o 30%"),
            ("===\n{titulo:101%}", "como 20 o 30%"),
            ("title = \"{nada}\"\n===\nx", "title: no existe {nada}"),
            ("buttons = \"cuadrados\"\n===\nx", "Hay: plain, brackets, filled, round, box"),
            ("colors = { titulo = \"azulón\" }\n===\nx", "color desconocido: \"azulón\""),
            ("colors = { cosa = \"red\" }\n===\nx", "colors: no existe {cosa}"),
            ("tags = [\"cosa\"]\n===\nx", "tags: no existe {cosa}"),
            ("borders = \"raro\"\n===\nx", "borde desconocido"),
            ("ancho = 3\n===\nx", "ancho: no existe. Hay: borders"),
            ("title = hola\n===\nx", "línea 1, «title = hola»: no se entiende"),
        ] {
            let error = Deck::parse(text).unwrap_err();
            assert!(error.contains(expected), "{text:?} -> {error}");
        }
    }

    #[test]
    fn the_room_of_a_line_is_shared() {
        let own = |field| match field {
            Field::Title => Own::Soft(30),
            Field::Artist => Own::Soft(10),
            Field::Progress => Own::Rest,
            _ => Own::Cells(5),
        };
        let sizes = |line: &str, width| share(&pieces(line).unwrap(), width, own);
        assert_eq!(sizes("{>}{play}{>}", 20), [8, 5, 7]);
        // Con una barra, los huecos no se llevan nada.
        assert_eq!(sizes("{tiempo} {progreso} {total}{>}", 40), [5, 1, 28, 1, 5, 0]);
        assert_eq!(sizes("{progreso:50%}{>}", 40), [20, 20]);
        // Los textos ceden, primero el más largo.
        assert_eq!(sizes("{titulo} {artista}", 41), [30, 1, 10]);
        assert_eq!(sizes("{titulo} {artista}", 31), [20, 1, 10]);
        assert_eq!(sizes("{titulo} {artista}", 11), [5, 1, 5]);
        assert_eq!(sizes("{titulo}{progreso}", 20), [16, 4]);
        // Donde no cabe nada, tampoco falla.
        assert_eq!(sizes("{play}{next}", 3), [5, 5]);
    }
}
