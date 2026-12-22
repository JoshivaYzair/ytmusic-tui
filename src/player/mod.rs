//! Estado de reproducción: cola, reloj, volumen y modos.
//!
//! Todavía no hay audio (Fase 3). La posición sale de un reloj y no de un contador que
//! haya que ir sumando, así que en pausa no hay nada que actualizar.

mod queue;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::config;
use crate::model::Track;
pub use queue::Queue;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    Off,
    All,
    One,
}

/// Pasado este punto, "anterior" vuelve al principio de la canción.
const RESTART_AFTER: Duration = Duration::from_secs(3);

#[derive(Debug)]
pub struct Player {
    pub queue: Queue,
    pub repeat: Repeat,
    pub volume: u8,
    volume_step: u8,
    seek_step: Duration,
    refresh: Duration,
    /// Hay una canción cargada, sonando o en pausa.
    loaded: bool,
    /// Posición al empezar a contar desde `since`; con `since` vacío, en pausa.
    base: Duration,
    since: Option<Instant>,
}

impl Player {
    pub fn new(c: &config::Player) -> Self {
        Self {
            queue: Queue::new(c.shuffle),
            repeat: c.repeat,
            volume: c.initial_volume,
            volume_step: c.volume_step,
            seek_step: Duration::from_secs(c.seek_seconds.into()),
            refresh: Duration::from_millis(c.refresh_ms.into()),
            loaded: false,
            base: Duration::ZERO,
            since: None,
        }
    }

    pub fn track(&self) -> Option<&Arc<Track>> {
        self.queue.current().filter(|_| self.loaded)
    }

    pub fn is_playing(&self) -> bool {
        self.since.is_some()
    }

    pub fn position(&self, now: Instant) -> Duration {
        let played = self.since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s));
        let at = self.base + played;
        self.track().map_or(Duration::ZERO, |t| t.duration.map_or(at, |d| at.min(d)))
    }

    pub fn play(&mut self, tracks: Vec<Arc<Track>>, start: usize, now: Instant) {
        self.queue.replace(tracks, start);
        self.start(now);
    }

    pub fn jump(&mut self, at: usize, now: Instant) {
        self.queue.jump(at);
        self.start(now);
    }

    fn start(&mut self, now: Instant) {
        self.loaded = !self.queue.is_empty();
        self.base = Duration::ZERO;
        self.since = self.loaded.then_some(now);
    }

    fn stop(&mut self) {
        self.loaded = false;
        self.base = Duration::ZERO;
        self.since = None;
    }

    pub fn toggle(&mut self, now: Instant) {
        if self.is_playing() {
            self.base = self.position(now);
            self.since = None;
        } else if self.loaded {
            self.since = Some(now);
        } else {
            self.start(now);
        }
    }

    /// Cambia de canción sin salir de la pausa.
    fn changed(&mut self, now: Instant) {
        let paused = self.loaded && !self.is_playing();
        self.start(now);
        if paused {
            self.since = None;
        }
    }

    pub fn next(&mut self, now: Instant) {
        if self.queue.advance(self.repeat != Repeat::Off) {
            self.changed(now);
        } else {
            self.stop();
        }
    }

    pub fn previous(&mut self, now: Instant) {
        if self.position(now) < RESTART_AFTER {
            self.queue.go_back(self.repeat != Repeat::Off);
        }
        self.changed(now);
    }

    pub fn seek(&mut self, forward: bool, now: Instant) {
        let Some(track) = self.track() else { return };
        let (at, end) = (self.position(now), track.duration);
        self.base = if forward {
            end.map_or(at + self.seek_step, |end| end.min(at + self.seek_step))
        } else {
            at.saturating_sub(self.seek_step)
        };
        self.since = self.since.map(|_| now);
    }

    pub fn change_volume(&mut self, up: bool) {
        self.volume =
            if up { (self.volume + self.volume_step).min(100) } else { self.volume.saturating_sub(self.volume_step) };
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    pub fn remove(&mut self, at: usize, now: Instant) {
        if self.queue.remove(at) && self.loaded {
            if self.queue.is_empty() { self.stop() } else { self.changed(now) }
        }
    }

    /// Pasa de canción si la actual ha terminado.
    pub fn tick(&mut self, now: Instant) {
        let ended = self.is_playing() && self.track().and_then(|t| t.duration).is_some_and(|d| self.position(now) >= d);
        if !ended {
            return;
        }
        if self.repeat == Repeat::One || self.queue.advance(self.repeat == Repeat::All) {
            self.start(now);
        } else {
            self.stop();
        }
    }

    /// Cuánto falta para que cambie algo en pantalla sin que nadie pulse nada. `None` en
    /// pausa o parado: la aplicación duerme hasta el próximo evento.
    pub fn next_update(&self, now: Instant) -> Option<Duration> {
        let track = self.track().filter(|_| self.is_playing())?;
        let at = self.position(now);
        let step = self.refresh.as_nanos() as u64;
        let to_step = Duration::from_nanos(step - at.as_nanos() as u64 % step);
        Some(track.duration.map_or(to_step, |d| to_step.min(d - at)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    const S: Duration = Duration::from_secs(1);

    fn player(durations: &[u64]) -> (Player, Instant) {
        let mut p = Player::new(&Config::parse("").unwrap().player);
        let now = Instant::now();
        let tracks = durations
            .iter()
            .enumerate()
            .map(|(i, d)| {
                Arc::new(Track {
                    id: i.to_string().into(),
                    title: "".into(),
                    artist: "".into(),
                    album: "".into(),
                    duration: (*d > 0).then(|| S * *d as u32),
                })
            })
            .collect();
        p.play(tracks, 0, now);
        (p, now)
    }

    #[test]
    fn pausing_stops_the_clock_and_the_updates() {
        let (mut p, t) = player(&[100]);
        p.toggle(t + 5 * S);
        assert_eq!(p.position(t + 60 * S), 5 * S);
        assert_eq!(p.next_update(t + 60 * S), None);
        p.toggle(t + 60 * S);
        assert_eq!(p.position(t + 61 * S), 6 * S);
    }

    #[test]
    fn updates_fall_on_whole_steps_and_on_the_end() {
        let (p, t) = player(&[2]);
        assert_eq!(p.next_update(t), Some(S));
        assert_eq!(p.next_update(t + S / 4), Some(S * 3 / 4));
        assert_eq!(p.next_update(t + 2 * S), Some(Duration::ZERO));
    }

    #[test]
    fn songs_follow_each_other_until_the_queue_ends() {
        let (mut p, t) = player(&[10, 10]);
        p.tick(t + 9 * S);
        assert_eq!(p.queue.position(), 0);
        p.tick(t + 10 * S);
        assert_eq!((p.queue.position(), p.position(t + 10 * S)), (1, Duration::ZERO));
        p.tick(t + 20 * S);
        assert!(p.track().is_none() && p.next_update(t + 20 * S).is_none());
    }

    #[test]
    fn a_song_of_unknown_length_keeps_counting() {
        let (mut p, t) = player(&[0, 10]);
        p.tick(t + 500 * S);
        p.seek(true, t + 500 * S);
        assert_eq!((p.queue.position(), p.position(t + 500 * S)), (0, 510 * S));
        assert_eq!(p.next_update(t + 500 * S), Some(S));
    }

    #[test]
    fn repeat_modes() {
        let (mut p, t) = player(&[10, 10]);
        p.repeat = Repeat::One;
        p.tick(t + 10 * S);
        assert_eq!(p.queue.position(), 0);
        p.next(t + 11 * S);
        assert_eq!(p.queue.position(), 1);
        p.repeat = Repeat::All;
        p.tick(t + 21 * S);
        assert_eq!(p.queue.position(), 0);
        assert!(p.is_playing());
    }

    #[test]
    fn seek_stays_inside_the_song() {
        let (mut p, t) = player(&[15]);
        p.seek(false, t + S);
        assert_eq!(p.position(t + S), Duration::ZERO);
        p.seek(true, t + S);
        p.seek(true, t + S);
        assert_eq!(p.position(t + S), 15 * S);
    }

    #[test]
    fn previous_restarts_first_and_pause_survives_a_change() {
        let (mut p, t) = player(&[60, 60]);
        p.next(t);
        p.previous(t + 10 * S);
        assert_eq!((p.queue.position(), p.position(t + 10 * S)), (1, Duration::ZERO));
        p.toggle(t + 10 * S);
        p.previous(t + 10 * S);
        assert_eq!(p.queue.position(), 0);
        assert!(!p.is_playing() && p.track().is_some());
    }

    #[test]
    fn volume_is_clamped() {
        let (mut p, _) = player(&[1]);
        (0..50).for_each(|_| p.change_volume(true));
        assert_eq!(p.volume, 100);
        (0..50).for_each(|_| p.change_volume(false));
        assert_eq!(p.volume, 0);
    }
}
