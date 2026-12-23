//! Imágenes dibujadas con caracteres, que se ven en cualquier terminal con color de 24 bits.
//!
//! Cada celda enseña cuatro puntos con dos colores: el del carácter y el del fondo. Se elige el
//! carácter que menos se aparta de la imagen. Encima se puede escribir: queda el color del fondo.

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::sixel::{CellSize, Placed, Sharp, UNDER};

pub type Rgb = [u8; 3];

/// El carácter que rellena esos cuartos de la celda: 1, arriba a la izquierda; 2, arriba a la
/// derecha; 4 y 8, abajo.
const QUARTERS: [&str; 16] = [" ", "▘", "▝", "▀", "▖", "▌", "▞", "▛", "▗", "▚", "▐", "▜", "▄", "▙", "▟", "█"];
/// Puntos de la imagen más grande que se abre: una foto de 40 megapíxeles.
const MAX_PIXELS: usize = 40_000_000;

/// Cómo se adapta una imagen a la pantalla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tone {
    /// El color hacia el que se apaga, que también se ve a través de lo transparente.
    pub base: Rgb,
    /// Cuánto queda de la imagen, de 0 a 100.
    pub strength: u8,
}

impl Tone {
    pub const FULL: Self = Self { base: [0; 3], strength: 100 };

    pub fn apply(self, color: Rgb) -> Rgb {
        let (strength, rest) = (u32::from(self.strength), 100 - u32::from(self.strength));
        let mix = |i: usize| ((u32::from(color[i]) * strength + u32::from(self.base[i]) * rest) / 100) as u8;
        [mix(0), mix(1), mix(2)]
    }
}

/// Una imagen ya abierta, con todos sus puntos.
#[derive(Debug)]
pub struct Pixels {
    width: usize,
    height: usize,
    rgb: Vec<u8>,
}

impl Pixels {
    #[cfg(test)]
    pub fn from_rgb(width: usize, height: usize, rgb: Vec<u8>) -> Self {
        Self { width, height, rgb }
    }

    /// Los colores de la imagen reducida a `columns`×`rows` puntos, por su sitio. `shown` son las
    /// proporciones con las que se ve; lo que sobra se recorta por los lados.
    pub fn scaled(&self, columns: usize, rows: usize, shown: (usize, usize)) -> impl Fn(usize, usize) -> Rgb {
        let (shown_w, shown_h) = (shown.0.max(1), shown.1.max(1));
        let (w, h) = (self.width, self.height);
        let (crop_w, crop_h) = if w * shown_h > h * shown_w {
            ((h * shown_w / shown_h).max(1), h)
        } else {
            (w, (w * shown_h / shown_w).max(1))
        };
        let (left, top) = ((w - crop_w) / 2, (h - crop_h) / 2);
        // Qué puntos de la imagen caen en cada uno, y cuánto de cada uno, en 256 partes.
        let spans = |n: usize, len: usize, start: usize| -> Vec<(usize, Vec<u64>)> {
            let span = |i: usize| {
                let from = i * len * 256 / n;
                let to = ((i + 1) * len * 256 / n).max(from + 1);
                let part = |at: usize| (to.min((at + 1) * 256) - from.max(at * 256)) as u64;
                (start + from / 256, (from / 256..to.div_ceil(256)).map(part).collect())
            };
            (0..n).map(span).collect()
        };
        let (across, down) = (spans(columns, crop_w, left), spans(rows, crop_h, top));
        move |x, y| {
            let ((x, across), (y, down)) = (&across[x], &down[y]);
            let (mut sum, mut all) = ([0u64; 3], 0);
            for (y, tall) in (*y..).zip(down) {
                for (color, wide) in self.rgb[(y * w + x) * 3..].chunks_exact(3).zip(across) {
                    let part = tall * wide;
                    all += part;
                    for (total, value) in sum.iter_mut().zip(color) {
                        *total += u64::from(*value) * part;
                    }
                }
            }
            sum.map(|total| ((total + all / 2) / all) as u8)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    quarters: u8,
    front: Rgb,
    back: Rgb,
}

/// Una imagen convertida en celdas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u16,
    cells: Box<[Cell]>,
    /// La de verdad, si la terminal sabe pintarla.
    pub sharp: Option<Arc<Sharp>>,
}

impl Picture {
    /// Lo que ocupa en memoria una imagen de `cells` celdas.
    pub fn size(cells: usize) -> usize {
        cells * size_of::<Cell>()
    }

    /// Encaja la imagen en `width`×`height` celdas, recortando lo que sobra por los lados. `coarse`
    /// redondea los colores: en un GIF, así cambian menos celdas de un fotograma a otro.
    pub fn new(image: &Pixels, width: u16, height: u16, tone: Tone, coarse: bool) -> Self {
        let (columns, rows) = (usize::from(width) * 2, usize::from(height) * 2);
        // Un cuarto de celda es el doble de alto que de ancho.
        let scaled = image.scaled(columns, rows, (columns, rows * 2));
        let point = |x: usize, y: usize| {
            let color = tone.apply(scaled(x, y));
            if coarse { color.map(|value| value & 0xfc | value >> 6) } else { color }
        };
        let cell = |i: usize| {
            let (x, y) = (i % usize::from(width) * 2, i / usize::from(width) * 2);
            Cell::new([point(x, y), point(x + 1, y), point(x, y + 1), point(x + 1, y + 1)])
        };
        Self { width, cells: (0..usize::from(width) * usize::from(height)).map(cell).collect(), sharp: None }
    }

    /// Lo mismo, y también con sus puntos si se sabe lo que mide una celda, dejando `margin` libres
    /// alrededor.
    pub fn sharp(image: &Pixels, width: u16, height: u16, cell: Option<CellSize>, margin: u16) -> Self {
        let sharp = cell.map(|cell| Arc::new(Sharp::new(image, width, height, cell, margin, Tone::FULL)));
        Self { sharp, ..Self::new(image, width, height, Tone::FULL, false) }
    }

    pub fn height(&self) -> u16 {
        (self.cells.len() / usize::from(self.width.max(1))) as u16
    }

    /// La dibuja desde la esquina de `area`; lo que no cabe no se ve.
    pub fn draw(&self, area: Rect, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        let rows = self.cells.chunks_exact(usize::from(self.width.max(1)));
        for (y, row) in (area.y..area.bottom()).zip(rows) {
            for (x, cell) in (area.x..area.right()).zip(row) {
                let color = |[r, g, b]: Rgb| Color::Rgb(r, g, b);
                buf[(x, y)]
                    // Sin lo que tuviera la celda: la fila seleccionada cambia los colores de sitio.
                    .set_style(Style::reset())
                    .set_symbol(QUARTERS[usize::from(cell.quarters)])
                    .set_fg(color(cell.front))
                    .set_bg(color(cell.back));
            }
        }
    }

    /// Si en esa celda de la pantalla se ve la imagen, sin nada escrito encima.
    pub fn is_at(&self, x: u16, y: u16, cell: &ratatui::buffer::Cell) -> bool {
        let at = usize::from(y) * usize::from(self.width) + usize::from(x);
        self.cells.get(at).filter(|_| x < self.width).is_some_and(|here| {
            let color = |[r, g, b]: Rgb| Color::Rgb(r, g, b);
            cell.symbol() == QUARTERS[usize::from(here.quarters)]
                && (cell.fg, cell.bg) == (color(here.front), color(here.back))
        })
    }

    /// Le deja el sitio en `area`, donde se pintará después del texto, o la dibuja con caracteres si
    /// la terminal no puede.
    pub fn place(&self, area: Rect, under: Color, buf: &mut Buffer, placed: &mut Vec<Placed>) {
        let Some(sharp) = &self.sharp else { return self.draw(area, buf) };
        let area = area.intersection(buf.area);
        for at in area.positions() {
            buf[at].set_style(Style::reset()).set_symbol(UNDER).set_bg(under);
        }
        placed.push(Placed { area, image: sharp.clone() });
    }

    /// El color medio del borde.
    pub fn edge(&self) -> Rgb {
        let (width, height) = (usize::from(self.width), usize::from(self.height()));
        let outside = |i: &usize| {
            let (x, y) = (i % width, i / width);
            x == 0 || y == 0 || x == width - 1 || y == height - 1
        };
        let edge: Vec<Rgb> = (0..self.cells.len()).filter(outside).map(|i| self.cells[i].back).collect();
        average(&edge)
    }
}

impl Cell {
    /// Los cuatro puntos, de izquierda a derecha y de arriba abajo, con los dos colores que menos
    /// se apartan de ellos.
    fn new(points: [Rgb; 4]) -> Self {
        let split = |quarters: u8| {
            let mut sides = [[0u32; 4]; 2];
            for (i, point) in points.iter().enumerate() {
                let side = &mut sides[usize::from(quarters >> i & 1)];
                side[3] += 1;
                (0..3).for_each(|c| side[c] += u32::from(point[c]));
            }
            let [back, front] = sides.map(|[r, g, b, n]| [r, g, b].map(|total| (total / n.max(1)) as u8));
            let error: u32 = points
                .iter()
                .enumerate()
                .map(|(i, point)| distance(*point, if quarters >> i & 1 == 1 { front } else { back }))
                .sum();
            (error, Self { quarters, front, back })
        };
        // La otra mitad de las combinaciones son estas con los colores al revés.
        let best = (0..8).map(split).min_by_key(|(error, _)| *error).map(|(_, cell)| cell);
        let best = best.expect("hay ocho combinaciones");
        // El fondo es el color que más ocupa: es el que se ve detrás de un texto.
        match best.quarters.count_ones() {
            3.. => Self { quarters: 15 - best.quarters, front: best.back, back: best.front },
            _ => best,
        }
    }
}

fn distance(a: Rgb, b: Rgb) -> u32 {
    a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
}

fn average(colors: &[Rgb]) -> Rgb {
    let total = |i: usize| colors.iter().map(|color| u32::from(color[i])).sum::<u32>();
    [0, 1, 2].map(|i| (total(i) / colors.len().max(1) as u32) as u8)
}

/// Abre una imagen y da sus fotogramas de uno en uno, con lo que dura cada uno, hasta que `each`
/// devuelve `false`. Una imagen fija da uno solo. En memoria solo hay uno a la vez.
pub fn open(file: &[u8], base: Rgb, mut each: impl FnMut(&Pixels, Duration) -> bool) -> Result<(), String> {
    match file {
        [0xff, 0xd8, ..] => {
            each(&jpeg(file)?, Duration::ZERO);
            Ok(())
        }
        [0x89, b'P', b'N', b'G', ..] => {
            each(&png(file, base)?, Duration::ZERO);
            Ok(())
        }
        [b'G', b'I', b'F', ..] => gif(file, base, each),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] | [0x1a, 0x45, 0xdf, 0xa3, ..] => {
            Err("es un vídeo, y solo se admiten JPG, PNG y GIF".into())
        }
        _ => Err("solo se admiten JPG, PNG y GIF".into()),
    }
}

fn check(width: usize, height: usize) -> Result<(), String> {
    match width.checked_mul(height) {
        Some(1..=MAX_PIXELS) => Ok(()),
        _ => Err("la imagen es demasiado grande".into()),
    }
}

const BROKEN: &str = "la imagen está dañada";

fn jpeg(file: &[u8]) -> Result<Pixels, String> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(file), options);
    decoder.decode_headers().map_err(|_| BROKEN)?;
    let (width, height) = decoder.dimensions().ok_or(BROKEN)?;
    check(width, height)?;
    let rgb = decoder.decode().map_err(|_| BROKEN)?;
    if rgb.len() < width * height * 3 { Err(BROKEN.into()) } else { Ok(Pixels { width, height, rgb }) }
}

fn png(file: &[u8], base: Rgb) -> Result<Pixels, String> {
    let mut decoder = png::Decoder::new(Cursor::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| BROKEN)?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    check(width, height)?;
    let mut data = vec![0; reader.output_buffer_size().ok_or(BROKEN)?];
    let info = reader.next_frame(&mut data).map_err(|_| BROKEN)?;
    data.truncate(info.buffer_size());
    let over = |color: Rgb, alpha: u8| Tone { base, strength: (u32::from(alpha) * 100 / 255) as u8 }.apply(color);
    let rgb = match info.color_type {
        png::ColorType::Rgb => data,
        png::ColorType::Rgba => data.chunks_exact(4).flat_map(|p| over([p[0], p[1], p[2]], p[3])).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|g| [*g; 3]).collect(),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).flat_map(|p| over([p[0]; 3], p[1])).collect(),
        png::ColorType::Indexed => return Err(BROKEN.into()),
    };
    if rgb.len() == width * height * 3 { Ok(Pixels { width, height, rgb }) } else { Err(BROKEN.into()) }
}

/// Los fotogramas de un GIF se dibujan unos encima de otros, y cada uno dice cómo dejar el lienzo.
fn gif(file: &[u8], base: Rgb, mut each: impl FnMut(&Pixels, Duration) -> bool) -> Result<(), String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(Cursor::new(file)).map_err(|_| BROKEN)?;
    let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
    check(width, height)?;
    let mut canvas = Pixels { width, height, rgb: base.repeat(width * height) };
    let mut some = false;
    // Un archivo a medias enseña los fotogramas que tenga.
    while let Ok(Some(frame)) = decoder.read_next_frame() {
        let (left, top) = (usize::from(frame.left), usize::from(frame.top));
        let (w, h) = (usize::from(frame.width), usize::from(frame.height));
        if left + w > width || top + h > height || w == 0 {
            break;
        }
        let rows = move || (top..top + h).map(move |y| (y * width + left) * 3..(y * width + left + w) * 3);
        let restore = frame.dispose == gif::DisposalMethod::Previous;
        let before: Vec<u8> = if restore { rows().flat_map(|row| canvas.rgb[row].to_vec()).collect() } else { vec![] };
        for (row, new) in rows().zip(frame.buffer.chunks_exact(w * 4)) {
            for (old, new) in canvas.rgb[row].chunks_exact_mut(3).zip(new.chunks_exact(4)) {
                if new[3] != 0 {
                    old.copy_from_slice(&new[..3]);
                }
            }
        }
        // Como los navegadores: los que no dicen cuánto duran van a 10 por segundo.
        let delay = if frame.delay < 2 { 10 } else { u64::from(frame.delay) };
        let clear = frame.dispose == gif::DisposalMethod::Background;
        some = true;
        if !each(&canvas, Duration::from_millis(delay * 10)) {
            break;
        }
        if restore {
            rows().zip(before.chunks_exact(w * 3)).for_each(|(row, old)| canvas.rgb[row].copy_from_slice(old));
        } else if clear {
            rows().for_each(|row| canvas.rgb[row].chunks_exact_mut(3).for_each(|p| p.copy_from_slice(&base)));
        }
    }
    if some { Ok(()) } else { Err(BROKEN.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [255, 0, 0];
    const BLUE: Rgb = [0, 0, 255];

    fn pixels(width: usize, height: usize, color: impl Fn(usize, usize) -> Rgb) -> Pixels {
        let rgb = (0..width * height).flat_map(|i| color(i % width, i / width)).collect();
        Pixels { width, height, rgb }
    }

    #[test]
    fn each_cell_takes_the_closest_shape() {
        let cell = |points| {
            let Cell { quarters, front, back } = Cell::new(points);
            (QUARTERS[usize::from(quarters)], front, back)
        };
        assert_eq!(cell([RED; 4]).0, " ");
        assert_eq!(cell([RED; 4]).2, RED);
        assert_eq!(cell([BLUE, RED, RED, RED]), ("▘", BLUE, RED));
        assert_eq!(cell([RED, RED, RED, BLUE]), ("▗", BLUE, RED));
        assert_eq!(cell([BLUE, BLUE, BLUE, RED]), ("▗", RED, BLUE));
        let (shape, front, back) = cell([RED, BLUE, RED, BLUE]);
        assert!([("▌", RED, BLUE), ("▐", BLUE, RED)].contains(&(shape, front, back)), "{shape}");
    }

    #[test]
    fn it_is_cropped_to_the_center_without_stretching() {
        // Un cuadrado azul entre dos bandas rojas: en un hueco cuadrado solo se ve el azul.
        let image = pixels(320, 180, |x, _| if (70..250).contains(&x) { BLUE } else { RED });
        let picture = Picture::new(&image, 20, 10, Tone::FULL, false);
        assert_eq!((picture.width, picture.height()), (20, 10));
        assert!(picture.cells.iter().all(|cell| cell.back == BLUE && cell.quarters == 0));
        assert_eq!(picture.edge(), BLUE);
        // En uno panorámico, todo.
        let picture = Picture::new(&image, 32, 9, Tone::FULL, false);
        assert_eq!((picture.cells[0].back, picture.cells[16].back), (RED, BLUE));
        // Más pequeña que el hueco, y a medio gas.
        let tone = Tone { base: [100; 3], strength: 50 };
        let picture = Picture::new(&pixels(1, 1, |_, _| RED), 30, 7, tone, false);
        assert!(picture.cells.iter().all(|cell| cell.back == [177, 50, 50]));
    }

    #[test]
    fn it_never_draws_outside() {
        let picture = Picture::new(&pixels(9, 9, |_, _| RED), 6, 4, Tone::FULL, false);
        let mut buf = Buffer::empty(Rect::new(0, 0, 5, 3));
        picture.draw(Rect::new(2, 1, 9, 9), &mut buf);
        let red = |x, y| buf[(x, y)].bg == Color::Rgb(255, 0, 0);
        assert!(red(2, 1) && red(4, 2) && !red(1, 1) && !red(2, 0));
    }

    fn all(file: &[u8]) -> Result<Vec<(Rgb, Rgb, u128)>, String> {
        let mut seen = Vec::new();
        let corner = |p: &Pixels, i: usize| [p.rgb[i * 3], p.rgb[i * 3 + 1], p.rgb[i * 3 + 2]];
        open(file, [9; 3], |p, time| {
            seen.push((corner(p, 0), corner(p, p.width * p.height - 1), time.as_millis()));
            true
        })?;
        Ok(seen)
    }

    #[test]
    fn a_gif_keeps_what_its_frames_do_not_cover() {
        let mut file = Vec::new();
        let mut encoder = gif::Encoder::new(&mut file, 2, 1, &[255, 0, 0, 0, 0, 255]).unwrap();
        let mut add = |left, width, color: u8, delay, dispose| {
            let buffer = vec![color; usize::from(width)].into();
            let frame = gif::Frame { left, width, height: 1, delay, dispose, buffer, ..Default::default() };
            encoder.write_frame(&frame).unwrap();
        };
        use gif::DisposalMethod::{Background, Keep, Previous};
        add(0, 2, 0, 5, Keep);
        add(1, 1, 1, 0, Previous);
        add(0, 1, 1, 20, Background);
        add(1, 1, 0, 20, Keep);
        drop(encoder);
        let expected = [(RED, RED, 50), (RED, BLUE, 100), (BLUE, RED, 200), ([9; 3], RED, 200)];
        assert_eq!(all(&file).unwrap(), expected);
        // Cortado, lo que haya; sin ninguno, un error.
        assert!(!all(&file[..file.len() - 8]).unwrap().is_empty());
        assert_eq!(all(&file[..20]), Err(BROKEN.into()));
    }

    #[test]
    fn a_png_shows_the_base_through_it() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        assert_eq!(all(&file).unwrap(), [(RED, [9; 3], 0)]);
        assert_eq!(all(&file[..40]), Err(BROKEN.into()));
    }

    #[test]
    fn other_files_say_why_not() {
        assert!(all(b"\0\0\0\x20ftypisom").unwrap_err().contains("vídeo"));
        assert!(all(b"RIFF....WEBP").unwrap_err().contains("JPG, PNG y GIF"));
        assert_eq!(all(&[0xff, 0xd8, 0xff]), Err(BROKEN.into()));
        assert!(all(b"").is_err());
    }
}
