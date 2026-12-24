//! El dibujo que se mueve detrás de todo: cuál es y qué fotograma toca.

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
    last: Option<Instant>,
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

    /// Los fotogramas por segundo del que hay: uno de la persona puede decir los suyos.
    pub fn scene_fps(&self) -> u32 {
        let own = if let Some(Moving::Own(art)) = &self.backdrop.scene { art.fps } else { None };
        own.unwrap_or(self.config.scene.fps)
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
            None => Ok(Some(Moving::Known(Scene::new(&wanted.name, wanted.density, &wanted.characters)))),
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

    /// Cuánto falta para el fotograma siguiente. Sin música, parado, salvo que se pida lo contrario.
    pub(super) fn next_scene(&self, now: Instant) -> Option<Duration> {
        let moves = self.backdrop.scene.is_some() && (self.player.is_playing() || self.config.scene.always);
        let period = Duration::from_secs(1) / self.scene_fps();
        let next = |last: Instant| (last + period).saturating_duration_since(now);
        moves.then(|| self.backdrop.last.map_or(Duration::ZERO, next))
    }

    /// Pasa al fotograma siguiente si ya toca. Devuelve si hay que volver a dibujar.
    pub(super) fn move_scene(&mut self, now: Instant) -> bool {
        let Some(wait) = self.next_scene(now) else {
            // Después de una pausa sigue por donde iba.
            self.backdrop.last = None;
            return false;
        };
        if !wait.is_zero() {
            return false;
        }
        let period = Duration::from_secs(1) / self.scene_fps();
        let gone = self.backdrop.last.map_or(period, |last| now.saturating_duration_since(last));
        self.backdrop.time += gone.min(period * 3);
        self.backdrop.last = Some(now);
        true
    }
}
