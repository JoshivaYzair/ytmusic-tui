//! Las portadas y la imagen de fondo: qué hace falta, qué ha llegado y qué fotograma toca.

use std::cell::RefCell;
use std::collections::VecDeque;

use ratatui::style::Color;

use super::*;
use crate::image::{Picture, Tone};
use crate::pictures::{Film, Reply, Source, Wanted};
use crate::sixel::{CellSize, Placed};
use crate::window::Style;

/// Lo que se ha pedido y lo que se ve.
#[derive(Debug, Default)]
struct Asked {
    wanted: Option<Wanted>,
    film: Option<Arc<Film>>,
}

#[derive(Debug, Default)]
pub struct Pictures {
    /// Los tamaños en los que se ve la portada, en celdas, y las que hay para el fondo; los fija el dibujo.
    pub cover_sizes: RefCell<Vec<(u16, u16)>>,
    pub screen: Cell<(u16, u16)>,
    /// Las que hay para la muestra de la galería.
    pub sample_room: Cell<(u16, u16)>,
    /// Los puntos que mide una celda, si la terminal sabe pintar imágenes.
    pub cell: Option<CellSize>,
    /// Las que hay que pintar encima del último dibujo.
    pub placed: RefCell<Vec<Placed>>,
    /// Una por tamaño.
    covers: Vec<Asked>,
    /// Por qué no hay portada.
    pub no_cover: Option<String>,
    background: Asked,
    sample: Asked,
    /// Por qué no hay muestra.
    pub no_sample: Option<String>,
    frame: usize,
    due: Option<Instant>,
    /// Lo que mide la portada de cada canción en la lista, en celdas; lo dice el dibujo.
    pub song_size: Cell<(u16, u16)>,
    /// Las canciones que se ven en una lista y no tienen portada todavía; las apunta el dibujo.
    pub missing: RefCell<Vec<Box<str>>>,
    /// Las que ya está buscando el hilo.
    coming: Vec<Box<str>>,
    /// Las portadas de las últimas canciones vistas; `None`, la que no se ha podido leer.
    songs: VecDeque<(Box<str>, Option<Picture>)>,
}

/// Portadas de canciones que se guardan. Con sus puntos, cada una ocupa unos 4 KB si mide como mucho `SMALL`
/// celdas; de las que son más grandes se guardan menos, pero siempre las que caben en una pantalla.
const MAX_SONGS: usize = 120;
const SMALL: usize = 32;
const LEAST_SONGS: usize = 48;

/// Los colores con los que se lee encima de una imagen si el tema usa los de la terminal, que no se
/// saben: fondo y texto.
const DARK: ([u8; 3], [u8; 3]) = ([0x10; 3], [0xe6; 3]);
const LIGHT: ([u8; 3], [u8; 3]) = ([0xf4; 3], [0x20; 3]);

impl App {
    /// Las imágenes que hay que pedir desde la última vez.
    pub fn ask_pictures(&mut self) -> Vec<Wanted> {
        let (covers, background, sample) = (self.wanted_covers(), self.wanted_background(), self.wanted_sample());
        let mut new = Vec::new();
        if !covers.iter().eq(self.pictures.covers.iter().filter_map(|asked| asked.wanted.as_ref())) {
            let mut old = std::mem::take(&mut self.pictures.covers);
            for cover in covers {
                // Las de otra canción o de otro tamaño ya no valen.
                let kept = old.iter_mut().find(|asked| asked.wanted.as_ref() == Some(&cover)).map(std::mem::take);
                if kept.is_none() {
                    self.pictures.no_cover = None;
                    new.push(cover.clone());
                }
                self.pictures.covers.push(kept.unwrap_or(Asked { wanted: Some(cover), film: None }));
            }
        }
        if background != self.pictures.background.wanted {
            if background.is_none() {
                self.pictures.background.film = None;
            }
            // La de antes se queda hasta que llega la nueva: al cambiar de tamaño no parpadea.
            self.pictures.background.wanted.clone_from(&background);
            new.extend(background);
        }
        if sample != self.pictures.sample.wanted {
            self.pictures.no_sample = None;
            self.pictures.sample = Asked { wanted: sample.clone(), film: None };
            new.extend(sample);
        }
        let missing = self.pictures.missing.take();
        if missing.iter().any(|id| !self.pictures.coming.contains(id)) {
            self.pictures.coming.clone_from(&missing);
            let (width, height) = self.pictures.song_size.get();
            new.push(Wanted { source: Source::List(missing), width, height, cell: self.sharp() });
        }
        new
    }

    /// Lo que mide una celda, si las portadas se pintan con sus puntos.
    fn sharp(&self) -> Option<CellSize> {
        self.pictures.cell.filter(|_| self.config.ui.sharp_images)
    }

    /// La portada de una canción de una lista. Si no se ha pedido, la apunta.
    pub fn song_cover(&self, id: &str) -> Option<&Picture> {
        let size = self.pictures.song_size.get();
        // Al cambiar el tamaño o la forma de pintarlas, las de antes no valen.
        let sharp = self.sharp().is_some();
        let same = |picture: &Picture| (picture.width, picture.height()) == size && picture.sharp.is_some() == sharp;
        let fits = |picture: &Option<Picture>| picture.as_ref().is_none_or(same);
        let found = self.pictures.songs.iter().rev().find(|(song, picture)| **song == *id && fits(picture));
        if found.is_none() {
            self.pictures.missing.borrow_mut().push(id.into());
        }
        found?.1.as_ref()
    }

    /// Guarda la portada de una canción de una lista. Devuelve si sirve.
    fn keep_song(&mut self, id: &str, film: Result<Arc<Film>, String>) -> bool {
        self.pictures.coming.retain(|song| **song != *id);
        let picture = film.ok().and_then(|film| film.0.first().map(|(picture, _)| picture.clone()));
        let songs = &mut self.pictures.songs;
        songs.retain(|(song, _)| **song != *id);
        songs.push_back((id.into(), picture));
        let (width, height) = self.pictures.song_size.get();
        let most = MAX_SONGS * SMALL / usize::from(width * height).max(SMALL);
        while songs.len() > most.max(LEAST_SONGS) {
            songs.pop_front();
        }
        true
    }

    /// Lo que ocupa la portada de una canción en un sitio de ese tamaño. Las de un álbum son cuadradas,
    /// y las miniaturas de los vídeos, de 16:9. Una celda es el doble de alta que de ancha.
    pub fn cover_size(&self, track: &Track, (width, height): (u16, u16)) -> (u16, u16) {
        if track.album.is_empty() {
            let width = width.min((height * 32).div_ceil(9));
            (width, ((width * 9 + 16) / 32).min(height))
        } else {
            let height = height.min(width / 2);
            (height * 2, height)
        }
    }

    fn wanted_covers(&self) -> Vec<Wanted> {
        let Some(track) = self.player.track() else { return Vec::new() };
        let one = |(width, height)| {
            let source = Source::Cover(track.id.clone());
            Wanted { source, width, height, cell: self.sharp() }
        };
        self.pictures.cover_sizes.borrow().iter().copied().map(one).collect()
    }

    fn wanted_sample(&self) -> Option<Wanted> {
        let (width, height) = self.pictures.sample_room.get();
        let source = Source::Sample(self.sample()?);
        (width > 0 && height > 0).then(|| Wanted { source, width, height, cell: self.sharp() })
    }

    /// La muestra de la imagen elegida en la galería, si ya está.
    pub fn sample_picture(&self) -> Option<&Picture> {
        let Asked { wanted: Some(Wanted { source: Source::Sample(file), .. }), film: Some(film) } =
            &self.pictures.sample
        else {
            return None;
        };
        // La de otra fila ya no vale, aunque la suya no haya llegado.
        film.0.first().filter(|_| self.sample().is_some_and(|wanted| wanted == *file)).map(|(picture, _)| picture)
    }

    /// Si la imagen de fondo la pinta la ventana, con todos sus puntos.
    pub fn has_native_image(&self) -> bool {
        self.place == Place::Own && self.config.background.native
    }

    /// Si hay que pintar el fondo del tema. En la ventana propia ya lo pone ella, y taparía su imagen.
    pub fn paints_ground(&self) -> bool {
        self.place != Place::Own
    }

    /// Cómo tiene que ser la ventana propia.
    pub fn style(&self) -> Style {
        let exact = |color| if let Color::Rgb(r, g, b) = color { Some([r, g, b]) } else { None };
        Style {
            font: self.config.font.clone(),
            window: self.config.window.clone(),
            background: exact(self.config.theme.background),
            image: self.config.background_file().filter(|file| self.config.background.native && file.exists()),
            strength: self.config.background.strength,
        }
    }

    fn wanted_background(&self) -> Option<Wanted> {
        if self.has_native_image() {
            return None;
        }
        let background = &self.config.background;
        let (width, height) = self.pictures.screen.get();
        let path = self.config.background_file()?;
        let tone = Tone { base: self.picture_colors().0, strength: background.strength };
        let source = Source::File { path, tone, fps: background.fps };
        (width > 0 && height > 0).then(|| Wanted { source, width, height, cell: self.sharp() })
    }

    /// Los colores del fondo y del texto encima de una imagen.
    fn picture_colors(&self) -> ([u8; 3], [u8; 3]) {
        let theme = &self.config.theme;
        let exact = |color| if let Color::Rgb(r, g, b) = color { Some([r, g, b]) } else { None };
        let light = |color: [u8; 3]| color.iter().map(|c| u32::from(*c)).sum::<u32>() > 3 * 128;
        match (exact(theme.background), exact(theme.text)) {
            (Some(back), Some(text)) => (back, text),
            (Some(back), None) => (back, if light(back) { LIGHT.1 } else { DARK.1 }),
            (None, Some(text)) => (if light(text) { DARK.0 } else { LIGHT.0 }, text),
            (None, None) => DARK,
        }
    }

    /// Guarda una imagen. Devuelve si hay algo que volver a dibujar.
    pub fn picture(&mut self, reply: Reply) -> bool {
        if let Source::List(songs) = &reply.wanted.source {
            let (width, height) = (reply.wanted.width, reply.wanted.height);
            let fits = (width, height) == self.pictures.song_size.get() && reply.wanted.cell == self.sharp();
            return fits && self.keep_song(&songs[0], reply.film);
        }
        if let Source::Sample(_) = reply.wanted.source {
            let asked = &mut self.pictures.sample;
            if asked.wanted.as_ref() != Some(&reply.wanted) {
                return false;
            }
            match reply.film {
                Ok(film) => asked.film = Some(film),
                Err(why) => self.pictures.no_sample = Some(why),
            }
            return true;
        }
        let cover = matches!(reply.wanted.source, Source::Cover(_));
        let Pictures { covers, background, .. } = &mut self.pictures;
        let mut all = if cover { covers.iter_mut() } else { std::slice::from_mut(background).iter_mut() };
        // Puede llegar tarde: la canción ya es otra, o la ventana ha cambiado de tamaño.
        let Some(asked) = all.find(|asked| asked.wanted.as_ref() == Some(&reply.wanted)) else { return false };
        match reply.film {
            Ok(film) => asked.film = Some(film),
            Err(why) if cover => self.pictures.no_cover = Some(why),
            Err(why) => {
                asked.film = None;
                self.notice = Some(format!("No se puede usar la imagen de fondo: {why}"));
            }
        }
        if !cover {
            (self.pictures.frame, self.pictures.due) = (0, None);
        }
        true
    }

    /// La portada de lo que suena con ese tamaño, si ha llegado; si no, la apunta.
    pub fn cover(&self, size: (u16, u16)) -> Option<&Picture> {
        let track = self.player.track().filter(|_| size.0 > 0 && size.1 > 0)?;
        let mut sizes = self.pictures.cover_sizes.borrow_mut();
        if !sizes.contains(&size) {
            sizes.push(size);
        }
        self.pictures.covers.iter().find_map(|asked| {
            let wanted = asked.wanted.as_ref().filter(|wanted| (wanted.width, wanted.height) == size)?;
            // No la de la canción anterior.
            let same = matches!(&wanted.source, Source::Cover(id) if *id == track.id);
            asked.film.as_ref().filter(|_| same)?.0.first().map(|(picture, _)| picture)
        })
    }

    /// El fotograma del fondo que toca, y los colores con los que se lee encima.
    pub fn background(&self) -> Option<(&Picture, Color, Color)> {
        let film = self.pictures.background.film.as_ref()?;
        let (picture, _) = film.0.get(self.pictures.frame)?;
        let ([r, g, b], text) = self.picture_colors();
        Some((picture, Color::Rgb(r, g, b), Color::Rgb(text[0], text[1], text[2])))
    }

    /// La imagen de fondo, si se puede ver con sus puntos. Con un dibujo que se mueve delante no da tiempo.
    pub fn still_background(&self) -> Option<&Picture> {
        self.background().filter(|_| self.scene().is_none()).map(|(picture, ..)| picture)
    }

    /// El color para el margen de la terminal: el del borde de la imagen o el del tema.
    pub fn margin(&self) -> Color {
        let first = self.pictures.background.film.as_ref().and_then(|film| film.0.first());
        first.map_or(self.config.theme.background, |(picture, _)| {
            let [r, g, b] = picture.edge();
            Color::Rgb(r, g, b)
        })
    }

    /// Cuánto falta para el próximo fotograma de un fondo animado, que solo se mueve con la música.
    pub(super) fn next_background(&self, now: Instant) -> Option<Duration> {
        let film = self.pictures.background.film.as_ref()?;
        let moves = film.0.len() > 1 && self.player.is_playing();
        moves.then(|| self.pictures.due.map_or(Duration::ZERO, |due| due.saturating_duration_since(now)))
    }

    /// Pasa al fotograma siguiente del fondo si ya toca. Devuelve si hay que volver a dibujar.
    pub(super) fn move_background(&mut self, now: Instant) -> bool {
        if self.next_background(now).is_none_or(|wait| !wait.is_zero()) {
            return false;
        }
        let pictures = &mut self.pictures;
        let Some(film) = &pictures.background.film else { return false };
        if pictures.due.is_some() {
            pictures.frame = (pictures.frame + 1) % film.0.len();
        }
        let shown = film.0[pictures.frame].1;
        let next = pictures.due.map_or(now, |due| due) + shown;
        // Tras una pausa no corre para ponerse al día.
        pictures.due = Some(if next > now { next } else { now + shown });
        true
    }
}
