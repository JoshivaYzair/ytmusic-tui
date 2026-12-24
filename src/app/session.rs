//! Seguir donde se dejó: la cola, la canción y su segundo, el volumen y los modos.
//!
//! Se guarda al cambiar de canción, al pausar y al cerrar, no mientras suena.

use super::*;
use crate::library::Session;
use crate::media::{OnAir, Press};

/// Lo que había la última vez que se guardó.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Kept {
    queue: u32,
    at: usize,
    loaded: bool,
    paused: bool,
}

impl App {
    /// Deja la música como estaba al cerrar, en pausa.
    pub(super) fn resume(&mut self) {
        self.forget_place();
        if !self.config.player.resume {
            return;
        }
        let Some((tracks, order, session)) = self.library.session() else { return };
        self.player.queue.restore(tracks, order, session.at, session.shuffled);
        self.player.repeat = session.repeat;
        self.player.volume = session.volume.min(100);
        if let Some(played) = session.played {
            self.player.wait_at(Duration::from_millis(played));
        }
        self.kept = Some(self.keeping());
        let Some(track) = self.player.track() else { return };
        self.library.resumed(track);
        let key = self.config.keys.label(Action::PlayPause);
        self.notice = Some(format!("Sigues donde lo dejaste, en «{}»: pulsa {key} para oírla", track.title));
    }

    /// Lo que se le dice al sistema que suena, para que reparta las teclas multimedia.
    pub fn on_air(&self) -> Option<OnAir> {
        let track = self.player.track().filter(|_| self.config.player.media_keys)?;
        Some(OnAir { track: track.clone(), playing: self.plays() })
    }

    /// Si suena, o va a sonar en cuanto llegue.
    fn plays(&self) -> bool {
        self.player.is_playing() || self.player.is_loading()
    }

    /// Atiende una tecla multimedia. Devuelve si hay algo que volver a dibujar.
    pub fn media(&mut self, press: Press, now: Instant) -> bool {
        let action = match press {
            Press::Play | Press::Pause if self.plays() == (press == Press::Play) => return false,
            Press::Play | Press::Pause => Action::PlayPause,
            Press::Next => Action::Next,
            Press::Previous => Action::Previous,
            Press::Failed(why) => {
                self.notice = Some(format!("Windows no deja usar las teclas multimedia: {why}"));
                return true;
            }
        };
        self.act(action, now)
    }

    /// Borra lo guardado si ya no se quiere seguir donde se dejó.
    pub(super) fn forget_place(&mut self) {
        if !self.config.player.resume {
            self.library.forget_session();
            self.kept = None;
        }
    }

    fn keeping(&self) -> Kept {
        Kept {
            queue: self.player.queue.version,
            at: self.player.queue.position(),
            loaded: self.player.track().is_some(),
            paused: self.player.is_paused(),
        }
    }

    /// Guarda por dónde se va si ha cambiado algo más que el segundo.
    pub(super) fn keep(&mut self) {
        if self.kept.as_ref() != Some(&self.keeping()) {
            self.keep_now(Instant::now());
        }
    }

    /// Guarda por dónde se va, también el segundo. Hay que hacerlo antes de cerrar.
    pub fn keep_now(&mut self, now: Instant) {
        if !self.config.player.resume || !self.library.is_saved() {
            return;
        }
        let player = &self.player;
        let new = self.keeping();
        let mut done = Ok(());
        if self.kept.as_ref().is_none_or(|kept| kept.queue != new.queue) {
            let (songs, order) = player.queue.parts();
            done = self.library.keep_queue(songs, order);
        }
        let done = done.and_then(|()| {
            self.library.keep_session(&Session {
                at: new.at,
                played: player.track().map(|_| player.position(now).as_millis() as u64),
                volume: player.volume,
                shuffled: player.queue.is_shuffled(),
                repeat: player.repeat,
            })
        });
        self.kept = Some(new);
        if let Err(e) = done {
            self.notice.get_or_insert(format!("No se ha podido guardar por dónde ibas: {e}"));
        }
    }
}
