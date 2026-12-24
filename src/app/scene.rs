//! El dibujo que se mueve detrás de todo: cuál es y por dónde va.

use super::*;
use crate::art::{Art, Kind};
use crate::layout;
use crate::scene::Scene;

/// Uno de los que vienen incluidos o uno de la persona.
#[derive(Debug, Clone, PartialEq)]
pub enum Moving {
    Known(Scene),
    Own(Box<Art>),
}

#[derive(Debug, Default)]
pub struct Backdrop {
    scene: Option<Moving>,
    /// La configuración con la que se ha preparado.
    from: Option<layout::Scene>,
    /// Lo que lleva moviéndose, sin las pausas.
    time: Duration,
}

impl Backdrop {
    pub(super) fn listens(&self) -> bool {
        matches!(&self.scene, Some(Moving::Own(art)) if art.listens())
    }
}

impl App {
    pub fn scene(&self) -> Option<&Moving> {
        self.backdrop.scene.as_ref()
    }

    pub fn scene_time(&self) -> f32 {
        self.backdrop.time.as_secs_f32()
    }

    /// Prepara el que dice la configuración, si ha cambiado. Uno de la persona se lee otra vez siempre que
    /// `again`. Devuelve si ahora se ve otro.
    pub(super) fn set_scene(&mut self, again: bool) -> bool {
        let wanted = &self.config.scene;
        let file = self.config.scene_file();
        if self.backdrop.from.as_ref() == Some(wanted) && !(again && file.is_some()) {
            return false;
        }
        let new = match file {
            Some(file) => Art::open(Kind::Scene, &file).map(|art| Some(Moving::Own(Box::new(art)))),
            None if wanted.name.is_empty() => Ok(None),
            None => {
                let scene = Scene::new(&wanted.name, wanted.density, &wanted.characters, wanted.dots);
                Ok(Some(Moving::Known(scene)))
            }
        };
        let new = new.unwrap_or_else(|why| {
            self.notice = Some(format!("No se puede usar {}: {why}", self.config.scene.name));
            None
        });
        self.backdrop.from = Some(self.config.scene.clone());
        let changed = new != self.backdrop.scene;
        self.backdrop.scene = new;
        changed
    }

    /// Si se está moviendo. Sin música se para, salvo que se pida lo contrario.
    pub fn scene_moves(&self) -> bool {
        self.backdrop.scene.is_some() && (self.player.is_playing() || self.config.scene.always)
    }

    pub(super) fn move_scene(&mut self, gone: Duration) {
        if self.scene_moves() {
            self.backdrop.time += gone;
        }
    }
}
