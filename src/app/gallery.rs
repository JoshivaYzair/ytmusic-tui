//! Elegir la imagen de fondo: las de la carpeta `fondos`, con una muestra, o cualquiera del equipo.

use std::path::Path;

use super::*;
use crate::config::{BACKGROUNDS, quoted};

/// Una fila de la galería.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choose {
    None,
    /// Una de la carpeta, tal como se escribe en la configuración.
    Image(String),
    /// Buscarla en el equipo con el cuadro de siempre de Windows.
    Browse,
    Write,
    Folder,
}

impl Choose {
    pub fn text(&self) -> String {
        match self {
            Self::None => "Ninguna".into(),
            Self::Image(image) => image.rsplit(['/', '\\']).next().unwrap_or(image).into(),
            Self::Browse => "Buscar en el equipo…".into(),
            Self::Write => "Escribir la ruta…".into(),
            Self::Folder => "Abrir la carpeta de los fondos".into(),
        }
    }
}

impl App {
    pub(super) fn open_gallery(&mut self) {
        self.gallery = self.config.backgrounds();
        let now = &self.config.background.image;
        // Una que está en otra carpeta también sale.
        if !now.is_empty() && !self.gallery.contains(now) {
            self.gallery.push(now.clone());
        }
        let selected = self.choices_of_image().iter().position(|row| *row == self.chosen_image()).unwrap_or(0);
        self.dialog = Some(Dialog::Gallery { selected, offset: Cell::new(0) });
    }

    /// La fila de la imagen que se está usando.
    pub fn chosen_image(&self) -> Choose {
        let now = &self.config.background.image;
        if now.is_empty() { Choose::None } else { Choose::Image(now.clone()) }
    }

    pub fn choices_of_image(&self) -> Vec<Choose> {
        let images = self.gallery.iter().cloned().map(Choose::Image);
        let browse = cfg!(windows).then_some(Choose::Browse);
        [Choose::None].into_iter().chain(images).chain(browse).chain([Choose::Write, Choose::Folder]).collect()
    }

    /// Una tecla en la galería. Devuelve si sigue abierta.
    pub(super) fn gallery_key(&mut self, selected: &mut usize, ev: &KeyEvent, action: Option<Action>) -> bool {
        let choices = self.choices_of_image();
        let row = choices[(*selected).min(choices.len() - 1)].clone();
        match (ev.code, action) {
            (KeyCode::Left, _) | (_, Some(Action::SeekBack)) => self.change(Look::Strength, false),
            (KeyCode::Right, _) | (_, Some(Action::SeekForward)) => self.change(Look::Strength, true),
            (_, Some(Action::Back)) => self.open_look(Look::Background),
            (_, Some(Action::Select)) => match row {
                Choose::None => self.use_image(""),
                Choose::Image(image) => self.use_image(&image),
                Choose::Browse => self.browse = true,
                Choose::Write => self.ask_name(Naming::Value(Look::Background), None),
                Choose::Folder => match self.config.create_folder(BACKGROUNDS) {
                    Ok(folder) => self.links.push(folder.display().to_string()),
                    Err(e) => self.notice = Some(e),
                },
            },
            _ => {
                move_in(selected, choices.len(), action);
            }
        }
        self.dialog.is_none()
    }

    pub(super) fn use_image(&mut self, image: &str) {
        self.notice = None;
        self.decorate(&[Setting::new("background", "image", quoted(image))]);
        let theme = &self.config.theme.name;
        self.notice.get_or_insert(if image.is_empty() {
            format!("El tema {theme} ya no tiene imagen")
        } else {
            format!("El tema {theme} se queda con esta imagen")
        });
    }

    /// La que se ha elegido con el cuadro de Windows: se copia, para que siga ahí aunque se mueva.
    pub fn browsed(&mut self, image: &Path) {
        match self.config.import_background(image) {
            Ok(image) => {
                self.use_image(&image);
                let notice = self.notice.take();
                self.open_gallery();
                self.notice = notice;
            }
            Err(e) => self.notice = Some(e),
        }
    }

    /// El archivo que se enseña en la galería: el de la fila elegida.
    pub(super) fn sample(&self) -> Option<PathBuf> {
        let Some(Dialog::Gallery { selected, .. }) = &self.dialog else { return None };
        match self.choices_of_image().get(*selected) {
            Some(Choose::Image(image)) => Some(self.config.file_of(image)),
            _ => None,
        }
    }
}
