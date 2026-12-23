//! La imagen de fondo, con sus puntos, en las terminales que saben pintar imágenes.
//!
//! Debajo sigue estando la que se hace con caracteres: es la que se ve mientras algo cambia y la que da el
//! color a las celdas con texto. Al escribir en una celda, la terminal borra el trozo de imagen que tenía;
//! cuando la pantalla se queda quieta un momento, se le mandan los que faltan. Así, mover una lista no
//! cuesta más que antes.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;

use crate::image::Picture;
use crate::sixel::Sharp;

/// Lo que tiene que estar quieta la pantalla.
const STILL: Duration = Duration::from_millis(150);

#[derive(Debug, Default)]
pub struct Ground {
    image: Option<Arc<Sharp>>,
    area: Rect,
    /// Lo que se dibujó la última vez, y si en esa celda falta su trozo de imagen.
    cells: Vec<(Cell, bool)>,
    /// Cuándo toca mandar los que faltan.
    due: Option<Instant>,
}

impl Ground {
    /// Mira qué celdas ha reescrito el último dibujo y, si toca, manda los trozos que faltan. Mientras algo
    /// está `moving`, espera.
    pub fn update(
        &mut self,
        buf: &Buffer,
        picture: Option<&Picture>,
        moving: bool,
        now: Instant,
        out: &mut impl Write,
    ) -> io::Result<()> {
        let Some((picture, sharp)) = picture.and_then(|p| Some((p, p.sharp.as_ref()?))) else {
            // Las celdas de antes se reescriben: el fondo ya no es el mismo.
            *self = Self::default();
            return Ok(());
        };
        let same = self.image.as_ref().is_some_and(|image| Arc::ptr_eq(image, sharp)) && self.area == buf.area;
        if !same {
            self.image = Some(sharp.clone());
            self.area = buf.area;
            self.cells = buf.content.iter().map(|cell| (cell.clone(), true)).collect();
            self.due = Some(now + STILL);
        }
        let width = usize::from(buf.area.width);
        let is_ground = |i: usize| picture.is_at((i % width) as u16, (i / width) as u16, &buf.content[i]);
        for (i, new) in buf.content.iter().enumerate() {
            let (old, missing) = &mut self.cells[i];
            if old != new {
                old.clone_from(new);
                *missing = true;
                if is_ground(i) {
                    self.due = Some(now + STILL);
                }
            }
        }
        if self.due.is_none_or(|due| now < due) {
            return Ok(());
        }
        self.due = moving.then(|| now + STILL);
        if moving {
            return Ok(());
        }
        let mut text = String::from("\x1b7");
        for part in pieces(buf.area, |i| self.cells[i].1 && is_ground(i)) {
            let _ = write!(text, "\x1b[{};{}H", part.y + 1, part.x + 1);
            sharp.encode(part.as_position(), part, &mut text);
            for at in part.positions() {
                self.cells[usize::from(at.y) * width + usize::from(at.x)].1 = false;
            }
        }
        text.push_str("\x1b8");
        out.write_all(text.as_bytes())?;
        out.flush()
    }

    /// Cuánto falta para mandar lo que falta.
    pub fn next(&self, now: Instant) -> Option<Duration> {
        self.due.map(|due| due.saturating_duration_since(now))
    }
}

/// Junta en rectángulos las celdas de `area` que dice `wanted`: los tramos de una fila que siguen igual en
/// las de debajo.
fn pieces(area: Rect, wanted: impl Fn(usize) -> bool) -> Vec<Rect> {
    let (mut done, mut open): (Vec<Rect>, Vec<Rect>) = Default::default();
    for y in 0..area.height {
        let mut row: Vec<Rect> = Vec::new();
        for x in (0..area.width).filter(|x| wanted(usize::from(y) * usize::from(area.width) + usize::from(*x))) {
            match row.last_mut() {
                Some(last) if last.right() == x => last.width += 1,
                _ => row.push(Rect::new(x, y, 1, 1)),
            }
        }
        for above in std::mem::take(&mut open) {
            match row.iter_mut().find(|part| (part.x, part.width) == (above.x, above.width)) {
                Some(part) => *part = Rect { height: above.height + 1, ..above },
                None => done.push(above),
            }
        }
        open = row;
    }
    done.extend(open);
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::{Pixels, Tone};
    use crate::sixel::UNDER;

    #[test]
    fn pieces_cover_everything_once() {
        let area = Rect::new(0, 0, 6, 4);
        let map = "##..##\
                   ##..##\
                   ##.###\
                   ......";
        let wanted = |i: usize| map.as_bytes()[i] == b'#';
        let parts = pieces(area, wanted);
        assert_eq!(parts.len(), 3, "{parts:?}");
        for (i, at) in area.positions().enumerate() {
            assert_eq!(parts.iter().filter(|part| part.contains(at)).count(), usize::from(wanted(i)), "{at}");
        }
    }

    #[test]
    fn only_what_was_erased_is_sent_and_only_when_still() {
        let image = Pixels::from_rgb(40, 40, (0..4800).map(|i| (i % 251) as u8).collect());
        let mut picture = Picture::new(&image, 8, 4, Tone::FULL, false);
        picture.sharp = Some(Arc::new(Sharp::new(&image, 8, 4, (10, 20), 0, Tone::FULL)));
        let area = Rect::new(0, 0, 8, 4);
        let screen = |text: &str| {
            let mut buf = Buffer::empty(area);
            picture.draw(area, &mut buf);
            buf.set_string(2, 1, text, ratatui::style::Style::new());
            buf
        };
        let (mut ground, start) = (Ground::default(), Instant::now());
        let mut sent = |buf: &Buffer, picture: Option<&Picture>, moving, wait: u64| {
            let mut out = Vec::new();
            ground.update(buf, picture, moving, start + Duration::from_millis(wait), &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            // Dónde va cada trozo, y si hay algo esperando.
            let places = text.split("\x1bP").filter_map(|part| part.rsplit_once("\x1b[")?.1.strip_suffix('H'));
            (places.map(str::to_owned).collect::<Vec<_>>(), ground.next(start).is_some())
        };
        // Primero hay que estar quieto; luego va todo menos el texto, y después no queda nada que hacer.
        let (with, without) = (screen("abc"), screen(""));
        assert_eq!(sent(&with, Some(&picture), false, 0), (vec![], true));
        assert_eq!(sent(&with, Some(&picture), true, 200), (vec![], true));
        let mut first = sent(&with, Some(&picture), false, 400);
        first.0.sort();
        assert_eq!(first, (["1;1", "2;1", "2;6", "3;1"].map(String::from).to_vec(), false));
        assert_eq!(sent(&with, Some(&picture), false, 900), (vec![], false));
        // Al quitar el texto, solo su sitio.
        assert_eq!(sent(&without, Some(&picture), false, 1000), (vec![], true));
        assert_eq!(sent(&without, Some(&picture), false, 1200), (vec!["2;3".into()], false));
        // Lo que tapa una portada tampoco es fondo, y sin imagen no hay nada que mandar.
        let mut covered = without.clone();
        covered[(0, 0)].set_symbol(UNDER);
        assert_eq!(sent(&covered, Some(&picture), false, 1300), (vec![], false));
        assert_eq!(sent(&without, None, false, 1400), (vec![], false));
    }
}
