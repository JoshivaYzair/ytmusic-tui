//! Imágenes de verdad, no hechas con caracteres, en las terminales que las saben pintar.
//!
//! Se mandan en Sixel, que entienden Windows Terminal desde la versión 1.22, WezTerm, foot, Konsole,
//! iTerm2 y xterm. Al abrir se le pregunta a la terminal; si no lo conoce, se dibuja con caracteres.
//! <https://github.com/microsoft/terminal/releases/tag/v1.22.2362.0>
//! <https://vt100.net/docs/vt3xx-gp/chapter14.html>

use std::fmt::Write as _;
use std::io::{self, Write};
use std::mem;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::image::{Pixels, Rgb};

/// Lo que se escribe en las celdas que tapa una imagen: un espacio que no se confunde con los demás.
/// Al quitarla, la terminal recibe otra cosa para esas celdas y borra lo que quedaba.
pub const UNDER: &str = "\u{a0}";
/// Lo que se espera a que la terminal conteste. Casi todas lo hacen en pocos milisegundos.
const PATIENCE: Duration = Duration::from_millis(200);

/// Los puntos que mide una celda, según la terminal.
pub type CellSize = (u16, u16);

/// Una imagen con sus puntos, cada uno de un color de su paleta.
#[derive(Debug, PartialEq, Eq)]
pub struct Sharp {
    cell: CellSize,
    width: usize,
    /// Los puntos que deja libres alrededor, para que no se pegue a la de al lado.
    margin: usize,
    palette: Box<[Rgb]>,
    points: Box<[u8]>,
}

impl Sharp {
    /// Encaja la imagen en `width`×`height` celdas, recortando lo que sobra por los lados.
    pub fn new(image: &Pixels, width: u16, height: u16, cell: CellSize, margin: u16) -> Self {
        let side = |cells: u16, cell: u16| usize::from((cells * cell).saturating_sub(2 * margin).max(1));
        let (width, height) = (side(width, cell.0), side(height, cell.1));
        let point = image.scaled(width, height, (width, height));
        let mut points: Vec<(Rgb, u32)> =
            (0..width * height).map(|i| (point(i % width, i / width), i as u32)).collect();
        // Con más colores casi no se nota la diferencia, y ocupa y tarda más.
        let groups = split(&mut points, (width * height / 96).clamp(24, 128));
        let mut palette = Vec::with_capacity(groups.len());
        let mut indexes = vec![0; points.len()];
        let mut rest = &points[..];
        for len in groups {
            let (group, after) = rest.split_at(len);
            let total = |c: usize| group.iter().map(|(color, _)| u32::from(color[c])).sum::<u32>();
            group.iter().for_each(|(_, i)| indexes[*i as usize] = palette.len() as u8);
            palette.push([0, 1, 2].map(|c| (total(c) / len as u32) as u8));
            rest = after;
        }
        Self { cell, width, margin: margin.into(), palette: palette.into(), points: indexes.into() }
    }

    /// Escribe lo que cabe en `area`, desde donde está el cursor.
    fn encode(&self, area: Rect, out: &mut String) {
        let height = (self.points.len() / self.width + self.margin).min(usize::from(area.height * self.cell.1));
        let room = usize::from(area.width * self.cell.0);
        let (left, top, right) = (self.margin, self.margin, (self.margin + self.width).min(room));
        // El segundo parámetro, 1: donde no hay color se queda lo que hubiera.
        let _ = write!(out, "\x1bP0;1q\"1;1;{right};{height}");
        // La paleta, entera y al principio, como hacen los demás: xterm se equivoca si va por partes.
        for (color, value) in self.palette.iter().enumerate() {
            let [r, g, b] = value.map(|c| (u32::from(c) * 100 + 127) / 255);
            let _ = write!(out, "#{color};2;{r};{g};{b}");
        }
        for band in (0..height).step_by(6) {
            if band > 0 {
                out.push('-');
            }
            // En cada franja de seis puntos de alto se pasa una vez por cada color que tiene.
            let lines = band.max(top)..(band + 6).min(height);
            let line = |y: usize| &self.points[(y - top) * self.width..][..self.width];
            let mut used = [false; 256];
            lines.clone().flat_map(line).for_each(|color| used[usize::from(*color)] = true);
            let mut first = true;
            for color in (0..self.palette.len()).filter(|color| used[*color]) {
                if !mem::replace(&mut first, false) {
                    out.push('$');
                }
                let _ = write!(out, "#{color}");
                let bits = |x: usize| {
                    let set = lines.clone().filter(|y| usize::from(line(*y)[x - left]) == color);
                    set.fold(0u8, |bits, y| bits | 1 << (y - band))
                };
                let mut run = (0, left);
                for x in left..right {
                    let bits = bits(x);
                    if bits != run.0 {
                        repeat(out, run);
                        run = (bits, 0);
                    }
                    run.1 += 1;
                }
                // Lo que queda vacío al final no hace falta decirlo.
                if run.0 != 0 {
                    repeat(out, run);
                }
            }
        }
        out.push_str("\x1b\\");
    }
}

/// Seis puntos en vertical, `len` veces seguidas.
fn repeat(out: &mut String, (bits, len): (u8, usize)) {
    let sixel = char::from(b'?' + bits);
    if len > 3 {
        let _ = write!(out, "!{len}{sixel}");
    } else {
        out.extend(std::iter::repeat_n(sixel, len));
    }
}

/// Ordena los puntos en grupos de colores parecidos, `most` como mucho, y dice cuántos tiene cada
/// uno: parte una y otra vez por la mitad el que más varía.
fn split(points: &mut [(Rgb, u32)], most: usize) -> Vec<usize> {
    // Cuánto varía un grupo, en qué color y cuántos puntos tiene.
    let measure = |group: &[(Rgb, u32)]| {
        let spread = |c: usize| {
            let (low, high) = group.iter().fold((255, 0), |(low, high), (p, _)| (p[c].min(low), p[c].max(high)));
            u32::from(high - low)
        };
        let (widest, c) = [0, 1, 2].map(|c| (spread(c), c)).into_iter().max().unwrap_or_default();
        // Pesa más lo que cambia que lo que ocupa: un detalle pequeño también tiene su color.
        (u64::from(widest).pow(2) * u64::from(group.len().isqrt() as u32), c, group.len())
    };
    let mut groups = vec![measure(points)];
    while groups.len() < most {
        let Some(at) = (0..groups.len()).max_by_key(|i| groups[*i].0) else { break };
        let (weight, c, len) = groups[at];
        if weight == 0 {
            break;
        }
        let start = groups[..at].iter().map(|(.., len)| len).sum::<usize>();
        let group = &mut points[start..start + len];
        group.sort_unstable_by_key(|(color, _)| color[c]);
        // Dos puntos del mismo color van al mismo grupo.
        let middle = group[len / 2].0[c];
        let below = group.partition_point(|(color, _)| color[c] < middle);
        let cut = if below > 0 { below } else { group.partition_point(|(color, _)| color[c] <= middle) };
        let (one, other) = group.split_at(cut);
        groups.splice(at..=at, [measure(one), measure(other)]);
    }
    groups.into_iter().map(|(.., len)| len).collect()
}

/// Una imagen en un sitio de la pantalla.
#[derive(Debug, Clone)]
pub struct Placed {
    pub area: Rect,
    pub image: Arc<Sharp>,
}

/// Las imágenes que tiene ahora la terminal, para mandar solo las que cambian.
#[derive(Debug, Default)]
pub struct Screen {
    size: Rect,
    /// Con el color que tienen debajo: si cambia, la terminal las ha borrado.
    shown: Vec<(Placed, Color)>,
}

impl Screen {
    /// Manda las que faltan. `buf` es lo que se acaba de dibujar, que puede tapar alguna.
    pub fn update(&mut self, buf: &Buffer, wanted: Vec<Placed>, out: &mut impl Write) -> io::Result<()> {
        if self.size != buf.area {
            // Al cambiar de tamaño se borra todo.
            self.shown.clear();
            self.size = buf.area;
        }
        if wanted.is_empty() && self.shown.is_empty() {
            return Ok(());
        }
        let is_whole = |placed: &Placed| placed.area.positions().all(|at| buf[at].symbol() == UNDER);
        let wanted: Vec<_> = wanted
            .into_iter()
            .filter(|placed| !placed.area.is_empty() && is_whole(placed))
            .map(|placed| {
                let under = buf[placed.area.as_position()].bg;
                (placed, under)
            })
            .collect();
        let mut text = String::new();
        for (placed, under) in &wanted {
            let same = |(old, color): &(Placed, Color)| {
                old.area == placed.area && Arc::ptr_eq(&old.image, &placed.image) && color == under
            };
            if !self.shown.iter().any(same) {
                let _ = write!(text, "\x1b[{};{}H", placed.area.y + 1, placed.area.x + 1);
                placed.image.encode(placed.area, &mut text);
            }
        }
        self.shown = wanted;
        if text.is_empty() {
            return Ok(());
        }
        // El cursor vuelve a donde estaba: puede verse en un cuadro de texto.
        write!(out, "\x1b7{text}\x1b8")?;
        out.flush()
    }
}

/// Pregunta a la terminal si sabe pintar imágenes y cuánto mide una celda. Hay que hacerlo antes de
/// empezar a leer el teclado, porque contesta por ahí.
pub fn ask() -> Option<CellSize> {
    let mut out = io::stdout();
    // Primero el tamaño: a lo segundo contestan todas, y ya no hay que esperar más.
    out.write_all(b"\x1b[16t\x1b[c").and_then(|()| out.flush()).ok()?;
    let (start, mut answer) = (Instant::now(), Vec::new());
    while !is_complete(&answer) {
        let left = PATIENCE.checked_sub(start.elapsed())?;
        listen(left, &mut answer)?;
    }
    understand(&answer)
}

/// La respuesta sobre lo que sabe hacer: `ESC [ ? 61 ; 4 ; … c`.
fn abilities(answer: &str) -> Option<&str> {
    let (_, after) = answer.split_once("\x1b[?")?;
    after.split_once('c').map(|(list, _)| list)
}

fn is_complete(answer: &[u8]) -> bool {
    abilities(&String::from_utf8_lossy(answer)).is_some()
}

fn understand(answer: &[u8]) -> Option<CellSize> {
    let answer = String::from_utf8_lossy(answer);
    // El primero es el modelo; de los demás, el 4 son las imágenes.
    let sixel = abilities(&answer)?.split(';').skip(1).any(|n| n == "4");
    // Sin saber lo que mide una celda no se puede acertar con el tamaño: `ESC [ 6 ; alto ; ancho t`.
    let (_, after) = answer.split_once("\x1b[6;")?;
    let (height, width) = after.split_once('t')?.0.split_once(';')?;
    let cell: CellSize = (width.parse().ok()?, height.parse().ok()?);
    (sixel && (4..=64).contains(&cell.0) && (8..=128).contains(&cell.1)).then_some(cell)
}

/// Espera a que la terminal conteste y apunta lo siguiente que diga. Va de uno en uno para no tragarse
/// las teclas que vengan detrás.
#[cfg(unix)]
fn listen(limit: Duration, answer: &mut Vec<u8>) -> Option<()> {
    use std::io::IsTerminal;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    let input = io::stdin();
    if !input.is_terminal() {
        return None;
    }
    let mut ready = [PollFd::new(&input, PollFlags::IN)];
    if poll(&mut ready, Some(&Timespec::try_from(limit).ok()?)).ok()? == 0 {
        return None;
    }
    // Sin el búfer de `Stdin`, por lo mismo.
    let mut byte = [0; 1];
    rustix::io::read(&input, &mut byte).ok().filter(|read| *read > 0)?;
    answer.extend(byte);
    Some(())
}

/// En Windows contesta como si se pulsaran teclas.
#[cfg(windows)]
fn listen(limit: Duration, answer: &mut Vec<u8>) -> Option<()> {
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Console::{
        GetStdHandle, INPUT_RECORD, KEY_EVENT, ReadConsoleInputW, STD_INPUT_HANDLE,
    };
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    // SAFETY: la consola es la del programa, y en `record` cabe el aviso que se pide. Solo se lee la
    // tecla si el aviso es de una tecla.
    let unit = unsafe {
        let input = GetStdHandle(STD_INPUT_HANDLE);
        if WaitForSingleObject(input, limit.as_millis() as u32) != WAIT_OBJECT_0 {
            return None;
        }
        let mut record: INPUT_RECORD = mem::zeroed();
        let mut read = 0;
        if ReadConsoleInputW(input, &mut record, 1, &mut read) == 0 || read == 0 {
            return None;
        }
        let key = u32::from(record.EventType) == KEY_EVENT && record.Event.KeyEvent.bKeyDown != 0;
        if key { record.Event.KeyEvent.uChar.UnicodeChar } else { 0 }
    };
    answer.extend(u8::try_from(unit).ok().filter(|byte| *byte != 0));
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una imagen de 4×2 cuadros de colores, de 10 puntos de lado.
    fn squares() -> Pixels {
        let colors = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
        let point = |i: usize| colors[(i % 40 / 10 + i / 400) % 4];
        Pixels::from_rgb(40, 20, (0..800).flat_map(point).collect())
    }

    /// Pinta como una terminal: el color de cada punto, o nada donde no se ha dicho ninguno.
    fn paint(text: &str) -> Vec<Vec<Option<Rgb>>> {
        let body = text.strip_prefix("\x1bP0;1q\"1;1;").and_then(|t| t.strip_suffix("\x1b\\")).unwrap();
        let (size, body) = body.split_at(body.find('#').unwrap());
        let (width, height) = size.split_once(';').unwrap();
        let mut points = vec![vec![None; width.parse().unwrap()]; height.parse().unwrap()];
        let (mut palette, mut color, mut x, mut y) = ([[0; 3]; 256], 0, 0, 0);
        let mut rest = body;
        while let Some(first) = rest.chars().next() {
            let end = rest[1..].find(|c: char| !c.is_ascii_digit() && c != ';').map_or(rest.len(), |i| i + 1);
            let numbers: Vec<usize> = rest[1..end].split(';').filter_map(|n| n.parse().ok()).collect();
            let mut draw = |bits: char, times: usize| {
                for y in (0..6).filter(|bit| (bits as u8 - b'?') >> bit & 1 == 1).map(|bit| y + bit) {
                    points[y][x..x + times].fill(Some(palette[color]));
                }
                x += times;
            };
            match first {
                '#' => {
                    color = numbers[0];
                    if let [2, rgb @ ..] = &numbers[1..] {
                        palette[color] = [0, 1, 2].map(|c| (rgb[c] * 255 / 100) as u8);
                    }
                }
                '!' => {
                    draw(rest[end..].chars().next().unwrap(), numbers[0]);
                    rest = &rest[end + 1..];
                    continue;
                }
                '$' => x = 0,
                '-' => (x, y) = (0, y + 6),
                bits => draw(bits, 1),
            }
            rest = &rest[if "#!".contains(first) { end } else { 1 }..];
        }
        points
    }

    #[test]
    fn what_the_terminal_paints() {
        // Dos celdas de 10×20 con una fila más, y dos puntos libres alrededor.
        let image = Sharp::new(&squares(), 4, 1, (10, 20), 2);
        let encoded = |area| {
            let mut text = String::new();
            image.encode(area, &mut text);
            paint(&text)
        };
        let points = encoded(Rect::new(0, 0, 4, 1));
        assert_eq!((points[0].len(), points.len()), (38, 18));
        assert!(points[0].iter().chain(&points[1]).all(Option::is_none));
        assert!(points.iter().all(|line| line[0].is_none() && line[1].is_none()));
        assert_eq!((points[2][2], points[2][11]), (Some([255, 0, 0]), Some([0, 255, 0])));
        assert_eq!((points[17][2], points[17][37]), (Some([0, 255, 0]), Some([255, 0, 0])));
        // Si no cabe entera, lo que se ve es lo mismo.
        let part = encoded(Rect::new(0, 0, 2, 1));
        assert_eq!(part[0].len(), 20);
        assert!(part.iter().zip(&points).all(|(part, line)| part[..] == line[..20]));
    }

    #[test]
    fn colors_are_shared_out() {
        // Más colores que sitios: ningún grupo se queda vacío y no se pierde ningún punto.
        let mut points: Vec<(Rgb, u32)> = (0..1000).map(|i| ([(i % 256) as u8, (i / 4) as u8, 7], i)).collect();
        let groups = split(&mut points, 32);
        assert_eq!((groups.len(), groups.iter().sum::<usize>()), (32, 1000));
        assert!(!groups.contains(&0));
        // Con pocos colores, uno para cada uno.
        let mut points: Vec<(Rgb, u32)> = (0..90).map(|i| ([(i % 3 * 9) as u8; 3], i)).collect();
        assert_eq!(split(&mut points, 32), [30; 3]);
    }

    #[test]
    fn only_what_changes_is_sent() {
        let sharp = || Arc::new(Sharp::new(&squares(), 4, 2, (10, 20), 0));
        let (one, other) = (sharp(), sharp());
        let area = Rect::new(3, 1, 4, 2);
        let screen = |under: Color, covered: bool| {
            let mut buf = Buffer::empty(Rect::new(0, 0, 10, 5));
            area.positions().for_each(|at| {
                buf[at].set_symbol(UNDER).set_bg(under);
            });
            if covered {
                buf[(4, 2)].set_symbol(" ");
            }
            buf
        };
        let mut shown = Screen::default();
        let mut sent = |buf: &Buffer, image: Option<&Arc<Sharp>>| {
            let mut out = Vec::new();
            let wanted = image.map(|image| Placed { area, image: image.clone() });
            shown.update(buf, wanted.into_iter().collect(), &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        let plain = screen(Color::Reset, false);
        let first = sent(&plain, Some(&one));
        assert!(first.starts_with("\x1b7\x1b[2;4H\x1bP") && first.ends_with("\x1b\\\x1b8"), "{first:?}");
        assert_eq!(sent(&plain, Some(&one)), "");
        // Otra en el mismo sitio, otro color debajo, algo encima que se quita, y una que vuelve.
        assert_ne!(sent(&plain, Some(&other)), "");
        assert_ne!(sent(&screen(Color::Black, false), Some(&other)), "");
        assert_eq!(sent(&screen(Color::Black, true), Some(&other)), "");
        assert_ne!(sent(&screen(Color::Black, false), Some(&other)), "");
        assert_eq!(sent(&plain, None), "");
        assert_ne!(sent(&plain, Some(&other)), "");
        // Al cambiar de tamaño, la terminal lo borra todo.
        let mut wider = plain.clone();
        wider.resize(Rect::new(0, 0, 10, 6));
        assert_ne!(sent(&wider, Some(&other)), "");
    }

    #[test]
    fn answers_of_the_terminals() {
        // Windows Terminal, xterm sin permiso para decir el tamaño y la consola de Windows 10.
        let terminal = b"\x1b[6;20;10t\x1b[?61;4;6;7;14;21;22;23;24;28;32;42;52c";
        assert_eq!(understand(terminal), Some((10, 20)));
        assert_eq!(understand(b"\x1b[?63;1;2;4;6;9;15;16;22;28c"), None);
        assert_eq!(understand(b"\x1b[?1;0c"), None);
        // El 4 de delante es el modelo, y un 64 no es un 4.
        assert_eq!(understand(b"\x1b[6;20;10t\x1b[?4;6;64c"), None);
        assert_eq!(understand(b"\x1b[6;0;0t\x1b[?61;4c"), None);
        assert!(!is_complete(&terminal[..30]) && is_complete(terminal));
    }

    /// La consola entrega la respuesta como teclas, y no se come las de después.
    #[cfg(windows)]
    #[test]
    #[ignore = "necesita una consola"]
    fn windows_answers_with_keys() {
        use windows_sys::Win32::System::Console::*;
        let keys: Vec<INPUT_RECORD> = "\x1b[6;20;10t\x1b[?61;4;6cq"
            .bytes()
            .flat_map(|byte| [1, 0].map(|down| (byte, down)))
            .map(|(byte, down)| INPUT_RECORD {
                EventType: KEY_EVENT as u16,
                Event: INPUT_RECORD_0 {
                    KeyEvent: KEY_EVENT_RECORD {
                        bKeyDown: down,
                        wRepeatCount: 1,
                        wVirtualKeyCode: 0,
                        wVirtualScanCode: 0,
                        uChar: KEY_EVENT_RECORD_0 { UnicodeChar: byte.into() },
                        dwControlKeyState: 0,
                    },
                },
            })
            .collect();
        let mut written = 0;
        // SAFETY: `keys` tiene los avisos que se dice.
        let ok = unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE);
            FlushConsoleInputBuffer(input);
            WriteConsoleInputW(input, keys.as_ptr(), keys.len() as u32, &mut written)
        };
        assert!(ok != 0 && written as usize == keys.len());
        assert_eq!(ask(), Some((10, 20)));
        let mut next = Vec::new();
        while next.is_empty() {
            listen(PATIENCE, &mut next).unwrap();
        }
        assert_eq!(next, b"q");
    }
}
