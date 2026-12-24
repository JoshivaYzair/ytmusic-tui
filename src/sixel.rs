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

use ratatui::backend::IntoCrossterm;
use ratatui::buffer::Buffer;
use ratatui::crossterm::style::SetBackgroundColor;
use ratatui::layout::{Position, Rect};
use ratatui::style::Color;

use crate::image::{Pixels, Rgb, Tone};

/// Lo que se escribe en las celdas que tapa una imagen: un espacio que no se confunde con los demás.
/// Al quitarla, la terminal recibe otra cosa para esas celdas y borra lo que quedaba.
pub const UNDER: &str = "\u{a0}";
/// Lo que se espera a que la terminal conteste. Casi todas lo hacen en pocos milisegundos.
const PATIENCE: Duration = Duration::from_millis(200);

/// Los que admite Windows Terminal en una imagen.
const MOST_COLORS: usize = 256;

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
    pub fn new(image: &Pixels, width: u16, height: u16, cell: CellSize, margin: u16, tone: Tone) -> Self {
        let side = |cells: u16, cell: u16| usize::from((cells * cell).saturating_sub(2 * margin).max(1));
        let (width, height) = (side(width, cell.0), side(height, cell.1));
        let point = image.scaled(width, height, (width, height));
        let colors: Vec<Rgb> = (0..width * height).map(|i| tone.apply(point(i % width, i / width))).collect();
        // En una imagen pequeña no se notan más colores, y ocupan y tardan más.
        let most = (colors.len() / 48).clamp(32, MOST_COLORS);
        let mut palette = split(&mut colors.clone(), most);
        for _ in 0..2 {
            improve(&mut palette, &colors);
        }
        let points = spread(&colors, width, &palette);
        Self { cell, width, margin: margin.into(), palette: palette.into(), points }
    }

    /// Escribe donde está el cursor lo que cabe en `area`, a partir de la celda `from` de la imagen.
    pub fn encode(&self, from: Position, area: Rect, out: &mut String) {
        let (skip_x, skip_y) = (usize::from(from.x * self.cell.0), usize::from(from.y * self.cell.1));
        let height = self.points.len() / self.width + self.margin;
        let height = height.saturating_sub(skip_y).min(usize::from(area.height * self.cell.1));
        let right = (self.margin + self.width).saturating_sub(skip_x).min(usize::from(area.width * self.cell.0));
        let (left, top) = (self.margin.saturating_sub(skip_x), self.margin.saturating_sub(skip_y));
        let line = |y: usize| &self.points[(y + skip_y - self.margin) * self.width..][..self.width];
        // El color que va en la columna `x` de lo que se escribe.
        let at = |x: usize| x + skip_x - self.margin;
        // El segundo parámetro, 1: donde no hay color se queda lo que hubiera.
        let _ = write!(out, "\x1bP0;1q\"1;1;{right};{height}");
        // La paleta, al principio, como hacen los demás: xterm se equivoca si va por partes. De un trozo,
        // solo los colores que tiene.
        let mut used = [false; 256];
        for y in top..height {
            line(y)[at(left)..at(right)].iter().for_each(|color| used[usize::from(*color)] = true);
        }
        for (color, value) in self.palette.iter().enumerate().filter(|(color, _)| used[*color]) {
            let [r, g, b] = value.map(percent);
            let _ = write!(out, "#{color};2;{r};{g};{b}");
        }
        for band in (0..height).step_by(6) {
            if band > 0 {
                out.push('-');
            }
            // En cada franja de seis puntos de alto se pasa una vez por cada color que tiene.
            let lines = band.max(top)..(band + 6).min(height);
            let mut used = [false; 256];
            for y in lines.clone() {
                line(y)[at(left)..at(right)].iter().for_each(|color| used[usize::from(*color)] = true);
            }
            let mut first = true;
            for color in (0..self.palette.len()).filter(|color| used[*color]) {
                if !mem::replace(&mut first, false) {
                    out.push('$');
                }
                let _ = write!(out, "#{color}");
                let bits = |x: usize| {
                    let set = lines.clone().filter(|y| usize::from(line(*y)[at(x)]) == color);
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

/// Una paleta de `most` colores como mucho: parte una y otra vez por la mitad el grupo de puntos que
/// más varía, y se queda con el color medio de cada uno.
fn split(points: &mut [Rgb], most: usize) -> Vec<Rgb> {
    // Cuánto varía un grupo, en qué color y cuántos puntos tiene.
    let measure = |group: &[Rgb]| {
        let spread = |c: usize| {
            let (low, high) = group.iter().fold((255, 0), |(low, high), p| (p[c].min(low), p[c].max(high)));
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
        group.sort_unstable_by_key(|color| color[c]);
        // Dos puntos del mismo color van al mismo grupo.
        let middle = group[len / 2][c];
        let below = group.partition_point(|color| color[c] < middle);
        let cut = if below > 0 { below } else { group.partition_point(|color| color[c] <= middle) };
        let (one, other) = group.split_at(cut);
        groups.splice(at..=at, [measure(one), measure(other)]);
    }
    let mut rest = &*points;
    let mean = |(_, _, len): (u64, usize, usize)| {
        let (group, after) = rest.split_at(len);
        rest = after;
        let total = |c: usize| group.iter().map(|color| u32::from(color[c])).sum::<u32>();
        [0, 1, 2].map(|c| painted((total(c) / len as u32) as u8))
    };
    groups.into_iter().map(mean).collect()
}

/// Lo que de verdad enseña la terminal: en un Sixel, los colores van de 0 a 100.
fn painted(value: u8) -> u8 {
    ((percent(value) * 255 + 50) / 100) as u8
}

fn percent(value: u8) -> u32 {
    (u32::from(value) * 100 + 127) / 255
}

/// Mueve cada color de la paleta al medio de los puntos que lo usan.
fn improve(palette: &mut [Rgb], colors: &[Rgb]) {
    let mut sums = vec![[0u32; 4]; palette.len()];
    let mut nearest = Nearest::new(palette);
    for color in colors {
        let [r, g, b, count] = &mut sums[usize::from(nearest.to(*color))];
        *r += u32::from(color[0]);
        *g += u32::from(color[1]);
        *b += u32::from(color[2]);
        *count += 1;
    }
    for (color, [r, g, b, count]) in palette.iter_mut().zip(sums).filter(|(_, [.., count])| *count > 0) {
        *color = [r, g, b].map(|total| painted(((total + count / 2) / count) as u8));
    }
}

/// Busca el color más parecido de una paleta, y se acuerda.
struct Nearest<'a> {
    palette: &'a [Rgb],
    /// Uno más que su posición, o 0 si no se ha buscado, por cada color de seis bits por componente.
    known: Vec<u16>,
}

impl<'a> Nearest<'a> {
    fn new(palette: &'a [Rgb]) -> Self {
        Self { palette, known: vec![0; 1 << 18] }
    }

    fn to(&mut self, color: Rgb) -> u8 {
        let [r, g, b] = color.map(|value| usize::from(value >> 2));
        let known = &mut self.known[r << 12 | g << 6 | b];
        if *known == 0 {
            // El del medio de los que comparten sitio.
            let color = color.map(|value| i32::from(value & !3 | 2));
            let distance = |other: &Rgb| (0..3).map(|c| (color[c] - i32::from(other[c])).pow(2)).sum::<i32>();
            let at = (0..self.palette.len()).min_by_key(|i| distance(&self.palette[*i])).unwrap_or_default();
            *known = at as u16 + 1;
        }
        (*known - 1) as u8
    }
}

/// Elige el color de cada punto. Lo que se aparta del suyo lo compensan los de al lado: así no se ven
/// escalones en los degradados.
/// <https://en.wikipedia.org/wiki/Floyd%E2%80%93Steinberg_dithering>
fn spread(colors: &[Rgb], width: usize, palette: &[Rgb]) -> Box<[u8]> {
    /// Cuánto se compensa, de 16: del todo, se ve granulado.
    const PART: i32 = 12;
    let mut nearest = Nearest::new(palette);
    let mut points = vec![0; colors.len()].into_boxed_slice();
    // Lo que se le debe a cada punto de esta fila y de la siguiente, en 256 partes. Sobra uno a cada
    // lado para no preguntar si es el último.
    let mut now = vec![[0i32; 3]; width + 2];
    let mut next = now.clone();
    for (y, (row, points)) in colors.chunks_exact(width).zip(points.chunks_exact_mut(width)).enumerate() {
        // Cada fila va hacia un lado, para que no se vea la dirección.
        let forward = y % 2 == 0;
        for i in 0..width {
            let (x, ahead, behind) =
                if forward { (i, i + 2, i) } else { (width - 1 - i, width - 1 - i, width + 1 - i) };
            let wanted = [0, 1, 2].map(|c| (i32::from(row[x][c]) + ((now[x + 1][c] + 128) >> 8)).clamp(0, 255));
            points[x] = nearest.to(wanted.map(|value| value as u8));
            let color = palette[usize::from(points[x])];
            for c in 0..3 {
                let error = (wanted[c] - i32::from(color[c])) * PART;
                now[ahead][c] += error * 7;
                next[behind][c] += error * 3;
                next[x + 1][c] += error * 5;
                next[ahead][c] += error;
            }
        }
        mem::swap(&mut now, &mut next);
        next.fill([0; 3]);
    }
    points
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
        // Las que tapa algo escrito, u otra puesta después, no se ven.
        let is_whole = |i: usize, placed: &Placed| {
            !wanted[i + 1..].iter().any(|other| other.area.intersects(placed.area))
                && placed.area.positions().all(|at| buf[at].symbol() == UNDER)
        };
        let seen = wanted.iter().enumerate().filter(|(i, placed)| !placed.area.is_empty() && is_whole(*i, placed));
        let wanted: Vec<_> = seen.map(|(_, placed)| (placed.clone(), buf[placed.area.as_position()].bg)).collect();
        let mut text = String::new();
        for (placed, under) in &wanted {
            let same = |(old, color): &(Placed, Color)| {
                old.area == placed.area && Arc::ptr_eq(&old.image, &placed.image) && color == under
            };
            if !self.shown.iter().any(same) {
                // Ratatui no reescribe una celda que tapaba una imagen y ahora tapa otra: lo que asoma de
                // la de antes hay que borrarlo.
                let peeks = |(old, _): &(Placed, Color)| old.area != placed.area && old.area.intersects(placed.area);
                if self.shown.iter().any(peeks) {
                    let spaces = " ".repeat(placed.area.width.into());
                    let _ = write!(text, "{}", SetBackgroundColor((*under).into_crossterm()));
                    for y in placed.area.y..placed.area.bottom() {
                        let _ = write!(text, "\x1b[{};{}H{spaces}", y + 1, placed.area.x + 1);
                    }
                    text.push_str("\x1b[m");
                }
                let _ = write!(text, "\x1b[{};{}H", placed.area.y + 1, placed.area.x + 1);
                placed.image.encode(Position::ORIGIN, placed.area, &mut text);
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

/// Lo que hay que preguntarle para saber cuánto mide una celda.
pub const QUESTION: &str = "\x1b[16t";

/// Le pregunta algo a la terminal y espera a que conteste.
pub fn question(text: &str) -> Option<String> {
    ask(text).ok()?;
    answer()
}

/// Le pregunta algo sin esperar. A lo segundo contestan todas: después ya no dirán nada más.
pub fn ask(text: &str) -> io::Result<()> {
    let mut out = io::stdout();
    write!(out, "{text}\x1b[c")?;
    out.flush()
}

/// Lo que ha contestado. Hay que leerlo antes de empezar a leer el teclado, porque llega por ahí.
pub fn answer() -> Option<String> {
    let (start, mut answer) = (Instant::now(), Vec::new());
    loop {
        let text = String::from_utf8_lossy(&answer);
        if abilities(&text).is_some() {
            return Some(text.into_owned());
        }
        let left = PATIENCE.checked_sub(start.elapsed())?;
        listen(left, &mut answer)?;
    }
}

/// La respuesta sobre lo que sabe hacer: `ESC [ ? 61 ; 4 ; … c`.
fn abilities(answer: &str) -> Option<&str> {
    let (_, after) = answer.split_once("\x1b[?")?;
    after.split_once('c').map(|(list, _)| list)
}

/// Lo que mide una celda, si la terminal sabe pintar imágenes.
pub fn understand(answer: &str) -> Option<CellSize> {
    // El primero es el modelo; de los demás, el 4 son las imágenes.
    let sixel = abilities(answer)?.split(';').skip(1).any(|n| n == "4");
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
        let image = Sharp::new(&squares(), 4, 1, (10, 20), 2, Tone::FULL);
        let piece = |x, area| {
            let mut text = String::new();
            image.encode(Position::new(x, 0), area, &mut text);
            paint(&text)
        };
        let encoded = |area| piece(0, area);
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
        // Y un trozo del medio.
        let part = piece(1, Rect::new(0, 0, 2, 1));
        assert!(part.iter().zip(&points).all(|(part, line)| part[..] == line[10..30]));
    }

    #[test]
    fn colors_are_shared_out() {
        // Más colores que sitios: ninguno se queda sin usar.
        let mut points: Vec<Rgb> = (0..1000).map(|i| [(i % 256) as u8, (i / 4) as u8, 7]).collect();
        let colors = points.clone();
        let mut palette = split(&mut points, 32);
        assert_eq!(palette.len(), 32);
        improve(&mut palette, &colors);
        let points = spread(&colors, 50, &palette);
        assert!((0..32).all(|color| points.contains(&color)));
        // Con pocos colores, cada punto tiene el suyo.
        let colors: Vec<Rgb> = (0..90).map(|i| [painted(i % 3 * 90); 3]).collect();
        let palette = split(&mut colors.clone(), 32);
        assert_eq!(palette.len(), 3);
        let points = spread(&colors, 9, &palette);
        assert!(points.iter().zip(&colors).all(|(point, color)| palette[usize::from(*point)] == *color));
    }

    #[test]
    fn a_gradient_has_no_steps() {
        // Con pocos colores, la media de cada trozo sigue siendo la del original.
        let colors: Vec<Rgb> = (0..64 * 32).map(|i| [100 + (i % 64) as u8 / 2; 3]).collect();
        let palette = split(&mut colors.clone(), 4);
        let points = spread(&colors, 64, &palette);
        for start in (0..64).step_by(8) {
            let part = |of: &dyn Fn(usize) -> u8| {
                let all = (0..64 * 32).filter(|i| (start..start + 8).contains(&(i % 64)));
                all.map(|i| u32::from(of(i))).sum::<u32>() / 256
            };
            let (wanted, got) = (part(&|i| colors[i][0]), part(&|i| palette[usize::from(points[i])][0]));
            assert!(wanted.abs_diff(got) <= 2, "{start}: {wanted} y {got}");
        }
    }

    #[test]
    fn only_what_changes_is_sent() {
        let sharp = || Arc::new(Sharp::new(&squares(), 4, 2, (10, 20), 0, Tone::FULL));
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
        // Una grande encima la tapa entera. Al quitarla vuelve, sin lo que asomaría por los bordes.
        let large = Placed { area: Rect::new(2, 0, 8, 5), image: one.clone() };
        let mut covered = plain.clone();
        large.area.positions().for_each(|at| {
            covered[at].set_symbol(UNDER);
        });
        let small = Placed { area, image: other.clone() };
        let mut update = |buf: &Buffer, wanted: &[&Placed]| {
            let mut out = Vec::new();
            shown.update(buf, wanted.iter().map(|placed| (*placed).clone()).collect(), &mut out).unwrap();
            String::from_utf8(out).unwrap()
        };
        assert_eq!(update(&covered, &[&small, &large]).matches("\x1bP").count(), 1);
        let back = update(&plain, &[&small]);
        assert!(back.contains("\x1b[2;4H    \x1b[3;4H    \x1b[m") && back.contains("\x1bP"), "{back:?}");
        let mut sent = |buf: &Buffer, image: Option<&Arc<Sharp>>| {
            let image = image.map(|image| Placed { area, image: image.clone() });
            update(buf, &image.iter().collect::<Vec<_>>())
        };
        // Al cambiar de tamaño, la terminal lo borra todo.
        let mut wider = plain.clone();
        wider.resize(Rect::new(0, 0, 10, 6));
        assert_ne!(sent(&wider, Some(&other)), "");
    }

    #[test]
    fn answers_of_the_terminals() {
        // Windows Terminal, xterm sin permiso para decir el tamaño y la consola de Windows 10.
        let terminal = "\x1b[6;20;10t\x1b[?61;4;6;7;14;21;22;23;24;28;32;42;52c";
        assert_eq!(understand(terminal), Some((10, 20)));
        assert_eq!(understand("\x1b[?63;1;2;4;6;9;15;16;22;28c"), None);
        assert_eq!(understand("\x1b[?1;0c"), None);
        // El 4 de delante es el modelo, y un 64 no es un 4.
        assert_eq!(understand("\x1b[6;20;10t\x1b[?4;6;64c"), None);
        assert_eq!(understand("\x1b[6;0;0t\x1b[?61;4c"), None);
        assert!(abilities(&terminal[..30]).is_none() && abilities(terminal).is_some());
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
        assert_eq!(question(QUESTION).and_then(|answer| understand(&answer)), Some((10, 20)));
        let mut next = Vec::new();
        while next.is_empty() {
            listen(PATIENCE, &mut next).unwrap();
        }
        assert_eq!(next, b"q");
    }
}
