//! La portada de lo que suena y la imagen de fondo: qué hace falta, qué ha llegado y qué
//! fotograma toca.

use ratatui::style::Color;

use super::*;
use crate::image::{Picture, Tone};
use crate::pictures::{Film, Reply, Source, Wanted};

/// Lo que se ha pedido y lo que se ve.
#[derive(Debug, Default)]
struct Asked {
    wanted: Option<Wanted>,
    film: Option<Arc<Film>>,
}

#[derive(Debug, Default)]
pub struct Pictures {
    /// Celdas que hay para la portada y para el fondo; las fija el dibujo.
    pub cover_room: Cell<(u16, u16)>,
    pub screen: Cell<(u16, u16)>,
    cover: Asked,
    /// Por qué no hay portada.
    pub no_cover: Option<String>,
    background: Asked,
    frame: usize,
    due: Option<Instant>,
}

/// Los colores con los que se lee encima de una imagen si el tema usa los de la terminal, que no se
/// saben: fondo y texto.
const DARK: ([u8; 3], [u8; 3]) = ([0x10; 3], [0xe6; 3]);
const LIGHT: ([u8; 3], [u8; 3]) = ([0xf4; 3], [0x20; 3]);

impl App {
    /// Las imágenes que hay que pedir desde la última vez.
    pub fn ask_pictures(&mut self) -> Vec<Wanted> {
        let (cover, background) = (self.wanted_cover(), self.wanted_background());
        let mut new = Vec::new();
        if cover != self.pictures.cover.wanted {
            self.pictures.no_cover = None;
            // La anterior no es de esta canción.
            self.pictures.cover = Asked { wanted: cover.clone(), film: None };
            new.extend(cover);
        }
        if background != self.pictures.background.wanted {
            if background.is_none() {
                self.pictures.background.film = None;
            }
            // La de antes se queda hasta que llega la nueva: al cambiar de tamaño no parpadea.
            self.pictures.background.wanted.clone_from(&background);
            new.extend(background);
        }
        new
    }

    fn wanted_cover(&self) -> Option<Wanted> {
        let track = self.player.track()?;
        let (width, height) = self.pictures.cover_room.get();
        // Las canciones de un álbum tienen una portada cuadrada, y los vídeos, una miniatura de 16:9.
        // Una celda es el doble de alta que de ancha.
        let (width, height) = if track.album.is_empty() {
            let width = width.min((height * 32).div_ceil(9));
            (width, (width * 9 + 16) / 32)
        } else {
            let height = height.min(width / 2);
            (height * 2, height)
        };
        (width > 0 && height > 0).then(|| Wanted { source: Source::Cover(track.id.clone()), width, height })
    }

    fn wanted_background(&self) -> Option<Wanted> {
        let background = &self.config.background;
        let (width, height) = self.pictures.screen.get();
        let path = self.config.background_file()?;
        let tone = Tone { base: self.picture_colors().0, strength: background.strength };
        let source = Source::File { path, tone, fps: background.fps };
        (width > 0 && height > 0).then_some(Wanted { source, width, height })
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
        let cover = matches!(reply.wanted.source, Source::Cover(_));
        let asked = if cover { &mut self.pictures.cover } else { &mut self.pictures.background };
        // Puede llegar tarde: la canción ya es otra, o la ventana ha cambiado de tamaño.
        if asked.wanted.as_ref() != Some(&reply.wanted) {
            return false;
        }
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

    /// La portada de lo que suena, no la de la canción anterior.
    pub fn cover(&self) -> Option<&Picture> {
        let Asked { wanted: Some(Wanted { source: Source::Cover(id), .. }), film: Some(film) } = &self.pictures.cover
        else {
            return None;
        };
        let (picture, _) = film.0.first().filter(|_| self.player.track().is_some_and(|t| t.id == *id))?;
        Some(picture)
    }

    /// El fotograma del fondo que toca, y los colores con los que se lee encima.
    pub fn background(&self) -> Option<(&Picture, Color, Color)> {
        let film = self.pictures.background.film.as_ref()?;
        let (picture, _) = film.0.get(self.pictures.frame)?;
        let ([r, g, b], text) = self.picture_colors();
        Some((picture, Color::Rgb(r, g, b), Color::Rgb(text[0], text[1], text[2])))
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
