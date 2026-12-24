//! Estado de reproducción: cola, posición, volumen y modos.
//!
//! Lo que suena de verdad lo lleva `audio`. Aquí se le dan órdenes y, con sus avisos, se sabe
//! la posición: sale de un reloj que solo corre mientras hay sonido y no de un contador que
//! haya que ir sumando, así que en pausa no hay nada que actualizar.

mod queue;

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::audio::{Command, Event, Next, Reply};
use crate::config;
use crate::model::Track;
pub use queue::{Queue, any};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn label(self) -> &'static str {
        match self {
            Repeat::Off => "no",
            Repeat::All => "todo",
            Repeat::One => "una",
        }
    }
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
    /// Órdenes que el bucle principal pasa al motor de audio.
    pub outbox: Vec<Command>,
    /// Por qué no se puede reproducir la canción actual.
    pub error: Option<String>,
    /// Hay una canción cargada, sonando o no.
    loaded: bool,
    paused: bool,
    /// El motor ya tiene la canción actual. En pausa se espera a reanudar para pedirla.
    asked: bool,
    /// Última orden que tiene respuesta: los avisos de las anteriores ya no valen.
    id: u32,
    /// El último número que se ha dado, a una orden o a la canción que va detrás.
    last_id: u32,
    /// La que el motor sabe que va detrás.
    next: Option<Next>,
    /// Posición al empezar a contar desde `since`, que está vacío cuando no suena nada.
    base: Duration,
    since: Option<Instant>,
    /// Lo que dura el audio, que no siempre coincide con lo que anuncia la lista.
    length: Option<Duration>,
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
            outbox: Vec::new(),
            error: None,
            loaded: false,
            paused: false,
            asked: false,
            id: 0,
            last_id: 0,
            next: None,
            base: Duration::ZERO,
            since: None,
            length: None,
        }
    }

    /// Cambia los pasos del teclado y del reloj. El volumen y los modos son de quien los está usando.
    pub fn configure(&mut self, c: &config::Player) {
        self.volume_step = c.volume_step;
        self.seek_step = Duration::from_secs(c.seek_seconds.into());
        self.refresh = Duration::from_millis(c.refresh_ms.into());
    }

    pub fn track(&self) -> Option<&Arc<Track>> {
        self.queue.current().filter(|_| self.loaded)
    }

    /// Se está oyendo.
    pub fn is_playing(&self) -> bool {
        self.since.is_some()
    }

    /// Se ha pedido y todavía no se oye.
    pub fn is_loading(&self) -> bool {
        self.loaded && !self.paused && self.since.is_none() && self.error.is_none()
    }

    pub fn is_paused(&self) -> bool {
        self.loaded && self.paused
    }

    pub fn length(&self) -> Option<Duration> {
        self.length.or(self.track()?.duration)
    }

    pub fn position(&self, now: Instant) -> Duration {
        let played = self.since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s));
        let at = self.base + played;
        self.length().map_or(at, |d| at.min(d))
    }

    pub fn play(&mut self, tracks: Vec<Arc<Track>>, start: usize) {
        self.play_at(tracks, start, Duration::ZERO);
    }

    /// Cambia la cola y empieza la canción `start` desde el punto `at`.
    pub fn play_at(&mut self, tracks: Vec<Arc<Track>>, start: usize, at: Duration) {
        self.queue.replace(tracks, start);
        self.begin(at);
    }

    /// Deja la canción actual de la cola cargada y en pausa en `at`. No se pide hasta que se reanuda.
    pub fn wait_at(&mut self, at: Duration) {
        self.reset();
        self.base = at;
        self.loaded = !self.queue.is_empty();
        self.paused = true;
    }

    pub fn jump(&mut self, at: usize) {
        self.queue.jump(at);
        self.start();
    }

    fn reset(&mut self) {
        self.base = Duration::ZERO;
        self.since = None;
        self.length = None;
        self.error = None;
        self.asked = false;
        self.paused = false;
    }

    fn start(&mut self) {
        self.begin(Duration::ZERO);
    }

    fn begin(&mut self, at: Duration) {
        self.reset();
        self.base = at;
        self.loaded = !self.queue.is_empty();
        self.ask();
    }

    fn stop(&mut self) {
        self.reset();
        self.loaded = false;
        self.next = None;
        self.outbox.push(Command::Stop);
    }

    /// Pide al motor la canción actual desde `base`.
    fn ask(&mut self) {
        let Some(track) = self.track() else { return };
        let video = track.id.clone();
        self.id = self.new_id();
        self.next = None;
        self.asked = true;
        self.outbox.push(Command::Play { id: self.id, video, at: self.base });
    }

    fn new_id(&mut self) -> u32 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    /// La canción que suena cuando acabe esta.
    fn upcoming(&self) -> Option<&Arc<Track>> {
        match self.repeat {
            Repeat::One => self.track(),
            _ => self.queue.after(self.repeat == Repeat::All),
        }
    }

    /// Le dice al motor cuál va detrás de la que suena, si ha cambiado, para que la tenga preparada.
    pub fn look_ahead(&mut self) {
        if !self.asked {
            return;
        }
        let video = self.upcoming().map(|track| track.id.clone());
        if self.next.as_ref().map(|next| &next.video) != video.as_ref() {
            self.next = video.map(|video| Next { id: self.new_id(), video });
            self.outbox.push(Command::Follow(self.next.clone()));
        }
    }

    pub fn toggle(&mut self, now: Instant) {
        if !self.loaded {
            self.start();
        } else if self.error.take().is_some() || (self.paused && !self.asked) {
            self.paused = false;
            self.ask();
        } else if self.paused {
            self.paused = false;
            self.outbox.push(Command::Resume);
        } else {
            self.base = self.position(now);
            self.since = None;
            self.paused = true;
            self.outbox.push(Command::Pause);
        }
    }

    /// Cambia de canción sin salir de la pausa.
    fn changed(&mut self) {
        if self.is_paused() {
            self.stop();
            (self.loaded, self.paused) = (true, true);
        } else {
            self.start();
        }
    }

    pub fn next(&mut self) {
        if self.queue.advance(self.repeat != Repeat::Off) {
            self.changed();
        } else {
            self.stop();
        }
    }

    pub fn previous(&mut self, now: Instant) {
        if self.position(now) >= RESTART_AFTER {
            self.seek_to(Duration::ZERO);
        } else {
            self.queue.go_back(self.repeat != Repeat::Off);
            self.changed();
        }
    }

    pub fn seek(&mut self, forward: bool, now: Instant) {
        let (at, step) = (self.position(now), self.seek_step);
        self.go_to(if forward { at + step } else { at.saturating_sub(step) });
    }

    /// Va a un punto de la canción o, si no llega, a su final.
    pub fn go_to(&mut self, at: Duration) {
        if self.track().is_some() {
            self.seek_to(self.length().map_or(at, |end| at.min(end)));
        }
    }

    fn seek_to(&mut self, at: Duration) {
        self.base = at;
        self.since = None;
        if let Some(track) = self.track().filter(|_| self.asked) {
            let video = track.id.clone();
            self.id = self.new_id();
            self.next = None;
            self.outbox.push(Command::Seek { id: self.id, video, at });
        }
    }

    pub fn change_volume(&mut self, up: bool) {
        self.set_volume(if up { self.volume + self.volume_step } else { self.volume.saturating_sub(self.volume_step) });
    }

    pub fn set_volume(&mut self, volume: u8) {
        self.volume = volume.min(100);
        self.outbox.push(Command::Volume(self.volume));
    }

    pub fn cycle_repeat(&mut self) {
        self.repeat = match self.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        };
    }

    pub fn remove(&mut self, at: usize) {
        if self.queue.remove(at) && self.loaded {
            if self.queue.is_empty() { self.stop() } else { self.changed() }
        }
    }

    /// Atiende un aviso del motor. Devuelve si cambia algo en pantalla.
    pub fn receive(&mut self, reply: Reply, now: Instant) -> bool {
        // Los números crecen, y vuelven a empezar por 0 al acabarse.
        let newer = reply.id.wrapping_sub(self.id);
        if !self.asked || newer > u32::MAX / 2 {
            return false;
        }
        if newer > 0 {
            // El motor ya ha pasado a la siguiente.
            let next = self.next.take().filter(|next| next.id == reply.id).map(|next| next.video);
            if next.is_none() || next.as_ref() != self.upcoming().map(|track| &track.id) {
                // La que iba detrás ha cambiado mientras llegaba el aviso.
                self.ended();
                return true;
            }
            if self.repeat != Repeat::One {
                self.queue.advance(self.repeat == Repeat::All);
            }
            let paused = self.paused;
            self.reset();
            (self.id, self.asked, self.paused) = (reply.id, true, paused);
        }
        match reply.event {
            Event::Playing { at, length } => {
                self.length = length;
                // En pausa ya está puesta la posición en la que se pulsó.
                if !self.paused {
                    self.base = at;
                    self.since = Some(now);
                }
            }
            Event::Buffering => {
                self.base = self.position(now);
                self.since = None;
            }
            Event::Ended => self.ended(),
            // No se pasa a la siguiente: si falla por la red o porque YouTube no quiere,
            // fallarían todas, una petición detrás de otra.
            Event::Failed(why) => {
                self.base = self.position(now);
                self.since = None;
                self.asked = false;
                self.error = Some(why);
                self.outbox.push(Command::Stop);
            }
        }
        true
    }

    /// Lo que toca cuando se acaba la canción.
    fn ended(&mut self) {
        if self.repeat == Repeat::One {
            self.seek_to(Duration::ZERO);
        } else if self.queue.advance(self.repeat == Repeat::All) {
            self.start();
        } else {
            self.stop();
        }
    }

    /// Cuánto falta para que cambie algo en pantalla sin que nadie pulse nada. `None` si no
    /// suena nada: la aplicación duerme hasta el próximo evento.
    pub fn next_update(&self, now: Instant) -> Option<Duration> {
        let _ = self.since?;
        let at = self.position(now);
        let step = self.refresh.as_nanos() as u64;
        let to_step = Duration::from_nanos(step - at.as_nanos() as u64 % step);
        match self.length() {
            None => Some(to_step),
            // En el final solo queda esperar el aviso de que ha terminado.
            Some(end) => Some(to_step.min(end.checked_sub(at)?)).filter(|w| !w.is_zero()),
        }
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
        p.play(tracks, 0);
        (p, now)
    }

    /// Un aviso del motor sobre la última orden.
    fn tell(p: &mut Player, event: Event, now: Instant) {
        assert!(p.receive(Reply { id: p.id, event }, now));
    }

    fn sounds(p: &mut Player, at: Duration, now: Instant) {
        tell(p, Event::Playing { at, length: p.length() }, now);
        p.outbox.clear();
    }

    fn plays(id: u32, video: &str, at: Duration) -> Command {
        Command::Play { id, video: video.into(), at }
    }

    fn goes(id: u32, video: &str, at: Duration) -> Command {
        Command::Seek { id, video: video.into(), at }
    }

    /// Lo que se le dice al motor de la que va detrás.
    fn follows(p: &mut Player) -> Vec<Command> {
        p.outbox.clear();
        p.look_ahead();
        std::mem::take(&mut p.outbox)
    }

    fn next(id: u32, video: &str) -> Vec<Command> {
        vec![Command::Follow(Some(Next { id, video: video.into() }))]
    }

    #[test]
    fn the_clock_runs_only_while_there_is_sound() {
        let (mut p, t) = player(&[100]);
        assert_eq!(p.outbox, [plays(1, "0", Duration::ZERO)]);
        assert_eq!((p.position(t + 9 * S), p.next_update(t + 9 * S)), (Duration::ZERO, None));
        sounds(&mut p, Duration::ZERO, t);
        tell(&mut p, Event::Buffering, t + 5 * S);
        assert_eq!((p.position(t + 60 * S), p.next_update(t + 60 * S)), (5 * S, None));
        sounds(&mut p, 5 * S, t + 60 * S);
        assert_eq!(p.position(t + 61 * S), 6 * S);
    }

    #[test]
    fn pausing_stops_the_clock_and_the_updates() {
        let (mut p, t) = player(&[100]);
        sounds(&mut p, Duration::ZERO, t);
        p.toggle(t + 5 * S);
        // Un aviso que ya venía de camino no pone el reloj en marcha.
        tell(&mut p, Event::Playing { at: 4 * S, length: None }, t + 6 * S);
        assert_eq!((p.position(t + 60 * S), p.next_update(t + 60 * S)), (5 * S, None));
        p.toggle(t + 60 * S);
        assert_eq!(p.outbox, [Command::Pause, Command::Resume]);
        sounds(&mut p, 5 * S, t + 60 * S);
        assert_eq!(p.position(t + 61 * S), 6 * S);
    }

    #[test]
    fn updates_fall_on_whole_steps_and_end_with_the_song() {
        let (mut p, t) = player(&[2]);
        sounds(&mut p, Duration::ZERO, t);
        assert_eq!(p.next_update(t), Some(S));
        assert_eq!(p.next_update(t + S / 4), Some(S * 3 / 4));
        assert_eq!((p.next_update(t + 2 * S), p.next_update(t + 3 * S)), (None, None));
    }

    #[test]
    fn songs_follow_each_other_until_the_queue_ends() {
        let (mut p, t) = player(&[10, 10]);
        sounds(&mut p, Duration::ZERO, t);
        tell(&mut p, Event::Ended, t + 10 * S);
        assert_eq!((p.queue.position(), p.position(t + 10 * S)), (1, Duration::ZERO));
        assert_eq!(p.outbox, [plays(2, "1", Duration::ZERO)]);
        p.outbox.clear();
        tell(&mut p, Event::Ended, t + 20 * S);
        assert!(p.track().is_none() && p.next_update(t + 20 * S).is_none());
        assert_eq!(p.outbox, [Command::Stop]);
    }

    #[test]
    fn the_engine_knows_what_comes_next() {
        let (mut p, t) = player(&[10, 20, 30]);
        assert_eq!(follows(&mut p), next(2, "1"));
        assert_eq!(follows(&mut p), []);
        // Después de un salto, el motor lo ha olvidado.
        p.seek(true, t);
        assert_eq!(p.outbox, [goes(3, "0", 10 * S)]);
        assert_eq!(follows(&mut p), next(4, "1"));
        p.repeat = Repeat::One;
        assert_eq!(follows(&mut p), next(5, "0"));
        p.repeat = Repeat::Off;
        p.remove(1);
        assert_eq!(follows(&mut p), next(6, "2"));
        p.remove(1);
        assert_eq!(follows(&mut p), [Command::Follow(None)]);
        p.repeat = Repeat::All;
        assert_eq!(follows(&mut p), next(7, "0"));
        // En pausa y sin haberla pedido no hay nada que preparar.
        p.toggle(t);
        p.next();
        assert_eq!(follows(&mut p), []);
    }

    #[test]
    fn a_song_follows_another_without_asking_for_it() {
        let (mut p, t) = player(&[10, 20]);
        sounds(&mut p, Duration::ZERO, t);
        p.look_ahead();
        p.outbox.clear();
        let passes = |id| Reply { id, event: Event::Playing { at: S / 100, length: Some(21 * S) } };
        assert!(p.receive(passes(2), t + 10 * S));
        assert_eq!((p.queue.position(), p.length(), p.position(t + 11 * S)), (1, Some(21 * S), S + S / 100));
        assert!(p.outbox.is_empty() && p.is_playing());
        // Un aviso de la anterior ya no dice nada.
        assert!(!p.receive(Reply { id: 1, event: Event::Ended }, t + 11 * S));
        assert_eq!(follows(&mut p), []);
        // La misma otra vez.
        p.repeat = Repeat::One;
        assert_eq!(follows(&mut p), next(3, "1"));
        assert!(p.receive(passes(3), t + 31 * S));
        assert_eq!((p.queue.position(), p.position(t + 32 * S)), (1, S + S / 100));
        assert!(p.outbox.is_empty());
    }

    #[test]
    fn what_comes_next_can_change_at_the_last_moment() {
        let passes = |id| Reply { id, event: Event::Playing { at: Duration::ZERO, length: None } };
        // Se quita la que iba detrás justo cuando empieza a sonar.
        let (mut p, t) = player(&[10, 20, 30]);
        sounds(&mut p, Duration::ZERO, t);
        assert_eq!(follows(&mut p), next(2, "1"));
        p.remove(1);
        assert!(p.receive(passes(2), t + 10 * S));
        assert_eq!((p.queue.position(), &p.outbox[..]), (1, &[plays(3, "2", Duration::ZERO)][..]));
        // Lo mismo, después de decírselo al motor.
        let (mut p, t) = player(&[10, 20, 30]);
        sounds(&mut p, Duration::ZERO, t);
        p.look_ahead();
        p.remove(1);
        assert_eq!(follows(&mut p), next(3, "2"));
        assert!(p.receive(passes(2), t + 10 * S));
        assert_eq!((p.queue.position(), &p.outbox[..]), (1, &[plays(4, "2", Duration::ZERO)][..]));
        // Un salto gana al cambio: se sigue en la misma.
        let (mut p, t) = player(&[10, 20]);
        sounds(&mut p, Duration::ZERO, t);
        p.look_ahead();
        p.seek(false, t + 9 * S);
        assert!(!p.receive(passes(2), t + 9 * S));
        assert_eq!(p.queue.position(), 0);
        // En pausa cambia, pero no arranca el reloj.
        let (mut p, t) = player(&[10, 20]);
        sounds(&mut p, Duration::ZERO, t);
        p.look_ahead();
        p.toggle(t + 10 * S);
        assert!(p.receive(passes(2), t + 10 * S));
        assert!(p.is_paused() && !p.is_playing());
        assert_eq!((p.queue.position(), p.position(t + 60 * S)), (1, Duration::ZERO));
        p.outbox.clear();
        p.toggle(t + 60 * S);
        assert_eq!(p.outbox, [Command::Resume]);
    }

    #[test]
    fn the_real_length_wins_over_the_listed_one() {
        let (mut p, t) = player(&[0]);
        sounds(&mut p, Duration::ZERO, t);
        assert_eq!((p.length(), p.next_update(t + 500 * S)), (None, Some(S)));
        tell(&mut p, Event::Playing { at: S, length: Some(3 * S) }, t);
        p.seek(true, t);
        assert_eq!((p.length(), p.position(t)), (Some(3 * S), 3 * S));
    }

    #[test]
    fn repeat_modes() {
        let (mut p, t) = player(&[10, 10]);
        p.repeat = Repeat::One;
        p.outbox.clear();
        tell(&mut p, Event::Ended, t);
        // La canción ya está en el motor: basta con volver al principio.
        assert_eq!(p.outbox, [goes(2, "0", Duration::ZERO)]);
        p.next();
        assert_eq!(p.queue.position(), 1);
        p.repeat = Repeat::All;
        tell(&mut p, Event::Ended, t);
        assert_eq!(p.queue.position(), 0);
    }

    #[test]
    fn seek_stays_inside_the_song_and_ignores_older_news() {
        let (mut p, t) = player(&[15]);
        sounds(&mut p, Duration::ZERO, t);
        p.seek(false, t + S);
        assert_eq!(p.position(t + S), Duration::ZERO);
        p.seek(true, t + S);
        p.seek(true, t + S);
        assert_eq!(p.position(t + 9 * S), 15 * S);
        assert_eq!(p.outbox.last(), Some(&goes(4, "0", 15 * S)));
        assert!(!p.receive(Reply { id: 3, event: Event::Ended }, t + S));
        assert!(p.track().is_some());
    }

    #[test]
    fn previous_restarts_first_and_pause_survives_a_change() {
        let (mut p, t) = player(&[60, 60]);
        p.next();
        sounds(&mut p, Duration::ZERO, t);
        p.previous(t + 10 * S);
        assert_eq!((p.queue.position(), p.position(t + 10 * S)), (1, Duration::ZERO));
        p.toggle(t + 10 * S);
        p.outbox.clear();
        p.previous(t + 10 * S);
        assert_eq!(p.queue.position(), 0);
        assert!(p.is_paused() && p.track().is_some());
        // Nada se pide a la red hasta que se reanuda.
        p.seek(true, t);
        assert_eq!(p.outbox, [Command::Stop]);
        p.toggle(t);
        assert_eq!(p.outbox[1..], [plays(4, "0", 10 * S)]);
    }

    #[test]
    fn a_failure_waits_for_the_user() {
        let (mut p, t) = player(&[60, 60]);
        sounds(&mut p, Duration::ZERO, t);
        tell(&mut p, Event::Failed("no".into()), t + 7 * S);
        assert_eq!((p.queue.position(), p.error.as_deref(), p.next_update(t)), (0, Some("no"), None));
        assert_eq!(p.outbox, [Command::Stop]);
        p.toggle(t + 9 * S);
        assert!(p.error.is_none());
        assert_eq!(p.outbox[1..], [plays(2, "0", 7 * S)]);
        tell(&mut p, Event::Failed("no".into()), t);
        p.next();
        assert!(p.error.is_none() && !p.is_paused());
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
