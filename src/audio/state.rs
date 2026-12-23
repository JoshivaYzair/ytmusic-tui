//! Lo que comparten el hilo principal, el que prepara el audio y el que lo saca por la
//! tarjeta de sonido.

use std::collections::VecDeque;
use std::mem;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

use super::{Event, Reply};

/// Audio ya decodificado que se guarda: cubre un corte corto de la red y deja dormir varios
/// segundos seguidos al hilo que lo prepara.
const BUFFER: Duration = Duration::from_secs(8);
/// Lo que tiene que haber para empezar a sonar.
const START: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: u16,
}

impl Format {
    /// Muestras que hay en `time`, contando todos los canales.
    fn samples(self, time: Duration) -> usize {
        (time.as_micros() * u128::from(self.rate) / 1_000_000) as usize * usize::from(self.channels)
    }
}

/// Lo próximo que tiene que hacer el hilo que prepara el audio. Una orden nueva sustituye a
/// la anterior, así que saltar muchas canciones seguidas solo pide la última.
#[derive(Debug, PartialEq, Eq)]
pub enum Order {
    Song { video: Box<str>, at: Duration },
    Seek(Duration),
    Stop,
}

/// Lo que oye el usuario.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sound {
    Silent,
    Playing,
    Ended,
}

#[derive(Debug)]
pub struct State {
    /// Orden a la que pertenecen los avisos.
    pub id: u32,
    pub order: Option<Order>,
    pub paused: bool,
    /// Hay que volver a abrir la salida de sonido.
    pub broken: bool,
    pub format: Format,
    ring: VecDeque<i16>,
    /// No va a llegar más audio de esta canción.
    pub finished: bool,
    /// Principio de lo que hay en `ring` y lo que ha sonado desde entonces.
    start: Duration,
    frames: u64,
    length: Option<Duration>,
    sound: Sound,
    /// Lo último que se pudo avisar.
    told: Sound,
    pub volume: f32,
    /// Volumen que se está aplicando: se acerca a `volume` poco a poco para que no chasquee.
    gain: f32,
}

impl State {
    /// Vacía el audio pendiente. Lo que llegue después empieza en `at`.
    pub fn clear(&mut self, at: Duration) {
        self.ring.clear();
        self.finished = false;
        (self.start, self.frames) = (at, 0);
        (self.sound, self.told) = (Sound::Silent, Sound::Silent);
    }

    /// Prepara el sitio para una canción.
    pub fn begin(&mut self, format: Format, length: Option<Duration>, at: Duration) {
        self.clear(at);
        self.length = length;
        self.format = format;
        // Memoria fija: no crece mientras suena.
        let size = format.samples(BUFFER);
        if self.ring.capacity() < size {
            self.ring = VecDeque::with_capacity(size);
        }
    }

    pub fn position(&self) -> Duration {
        self.start + Duration::from_micros(self.frames * 1_000_000 / u64::from(self.format.rate.max(1)))
    }

    /// Al reanudar vuelve a avisar, para que el reloj de la pantalla se ponga en hora.
    pub fn announce(&mut self) {
        self.told = Sound::Silent;
    }

    fn is_low(&self) -> bool {
        self.ring.len() < self.format.samples(BUFFER) / 2
    }

    /// Queda algo guardado que va a sonar.
    fn is_heard(&self) -> bool {
        let enough = if self.sound == Sound::Playing { 1 } else { self.format.samples(START).max(1) };
        self.ring.len() >= enough
    }

    fn fits(&self, samples: usize) -> bool {
        self.ring.len() + samples <= self.format.samples(BUFFER)
    }

    /// Copia en `out` lo que toca que suene. La llama el sistema de sonido cada pocos
    /// milisegundos: no reserva memoria ni espera a nadie.
    fn fill(&mut self, out: &mut [f32]) {
        let ready = self.ring.len() >= self.format.samples(START) || self.finished;
        if self.sound == Sound::Silent && ready {
            self.sound = Sound::Playing;
        }
        let n = if self.sound == Sound::Playing { out.len().min(self.ring.len()) } else { 0 };
        let step = (self.volume - self.gain) / out.len().max(1) as f32;
        for (to, from) in out.iter_mut().zip(self.ring.drain(..n)) {
            self.gain += step;
            *to = f32::from(from) / 32768.0 * self.gain;
        }
        self.gain = self.volume;
        out[n..].fill(0.0);
        self.frames += (n / usize::from(self.format.channels.max(1))) as u64;
        if self.sound == Sound::Playing && n < out.len() {
            self.sound = if self.finished { Sound::Ended } else { Sound::Silent };
        }
    }

    /// Copia en `out` lo que está a punto de sonar, en mono y sin aplicar el volumen. Si no suena
    /// nada, silencio. Lo que ya ha sonado no se guarda.
    pub fn peek(&self, out: &mut [f32]) {
        out.fill(0.0);
        if self.paused || self.sound != Sound::Playing {
            return;
        }
        let channels = usize::from(self.format.channels.max(1));
        let scale = 1.0 / (32768.0 * channels as f32);
        let mut samples = self.ring.iter();
        for to in out {
            *to = samples.by_ref().take(channels).map(|s| f32::from(*s)).sum::<f32>() * scale;
        }
    }

    /// El aviso que falta por dar, si ha cambiado lo que se oye.
    fn news(&self) -> Option<Event> {
        (self.sound != self.told).then(|| match self.sound {
            Sound::Silent => Event::Buffering,
            Sound::Playing => Event::Playing { at: self.position(), length: self.length },
            Sound::Ended => Event::Ended,
        })
    }
}

pub struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    pub fn new(volume: f32) -> Self {
        let state = State {
            id: 0,
            order: None,
            paused: false,
            broken: false,
            format: Format { rate: 0, channels: 0 },
            ring: VecDeque::new(),
            finished: false,
            start: Duration::ZERO,
            frames: 0,
            length: None,
            sound: Sound::Silent,
            told: Sound::Silent,
            volume,
            gain: volume,
        };
        Self { state: Mutex::new(state), changed: Condvar::new() }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("sin pánicos")
    }

    pub fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    /// Espera la próxima orden.
    pub fn next_order(&self) -> Order {
        let waiting = |s: &mut State| s.order.is_none();
        let mut s = self.changed.wait_while(self.lock(), waiting).expect("sin pánicos");
        s.order.take().expect("hay una orden")
    }

    /// Espera como mucho `time` y dice si ha llegado una orden.
    pub fn wait_for_orders(&self, time: Duration) -> bool {
        let waiting = |s: &mut State| s.order.is_none();
        !self.changed.wait_timeout_while(self.lock(), time, waiting).expect("sin pánicos").1.timed_out()
    }

    /// Guarda audio y espera, si no cabe, a que se haya gastado la mitad.
    pub fn push(&self, samples: &[i16]) -> Wake {
        let mut s = self.lock();
        if !s.fits(samples.len()) {
            s = self.changed.wait_while(s, |s| s.order.is_none() && !s.broken && !s.is_low()).expect("sin pánicos");
        }
        // Una orden deja sin sentido lo que se iba a guardar; una salida rota, no.
        if s.order.is_some() {
            return Wake::Order;
        }
        s.ring.extend(samples);
        if s.broken { Wake::Broken } else { Wake::Space }
    }

    /// Espera a que suene lo que queda preparado. Devuelve `false` si antes hay otra cosa que hacer.
    pub fn drain(&self) -> bool {
        let waiting = |s: &mut State| s.order.is_none() && !s.broken && s.is_heard();
        let s = self.changed.wait_while(self.lock(), waiting).expect("sin pánicos");
        s.order.is_none()
    }

    /// Con la canción entera preparada, espera a que haga falta otra cosa.
    pub fn idle(&self) -> Wake {
        let waiting = |s: &mut State| s.order.is_none() && !s.broken;
        let s = self.changed.wait_while(self.lock(), waiting).expect("sin pánicos");
        if s.order.is_some() { Wake::Order } else { Wake::Broken }
    }

    /// Lo que llama la salida de sonido. Si `send` no puede dar un aviso, se intenta en la
    /// siguiente llamada.
    pub fn output(&self, out: &mut [f32], send: &dyn Fn(Reply) -> bool) {
        let mut s = self.lock();
        let (was_low, was_heard) = (s.is_low(), s.is_heard());
        s.fill(out);
        if let Some(event) = s.news()
            && send(Reply { id: s.id, event })
        {
            s.told = s.sound;
        }
        if (!was_low && s.is_low()) || (was_heard && !s.is_heard()) {
            mem::drop(s);
            self.changed.notify_all();
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Wake {
    Space,
    Order,
    Broken,
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO: Format = Format { rate: 1000, channels: 1 };

    fn state() -> State {
        let shared = Shared::new(1.0);
        shared.update(|s| s.begin(MONO, None, Duration::from_secs(5)));
        shared.state.into_inner().unwrap()
    }

    #[test]
    fn sound_starts_with_enough_audio_and_stops_without_it() {
        let mut s = state();
        let mut out = [9.0; 100];
        s.ring.extend([16384; 150]);
        s.fill(&mut out);
        assert!(out.iter().all(|x| *x == 0.0) && s.news().is_none());
        s.ring.extend([16384; 100]);
        s.fill(&mut out);
        assert!(out.iter().all(|x| *x == 0.5));
        assert_eq!(s.news(), Some(Event::Playing { at: Duration::from_millis(5100), length: None }));
        s.told = s.sound;
        s.fill(&mut out);
        assert_eq!(s.news(), None);
        s.fill(&mut out);
        assert_eq!((out[49], out[50], s.news()), (0.5, 0.0, Some(Event::Buffering)));
        assert_eq!(s.position(), Duration::from_millis(5250));
    }

    #[test]
    fn a_short_ending_still_plays() {
        let mut s = state();
        s.ring.extend([16384; 50]);
        s.finished = true;
        let mut out = [9.0; 100];
        s.fill(&mut out);
        assert_eq!((out[0], out[99], s.news()), (0.5, 0.0, Some(Event::Ended)));
    }

    #[test]
    fn volume_changes_without_jumps() {
        let mut s = state();
        s.ring.extend([16384; 400]);
        s.volume = 0.0;
        let mut out = [9.0; 100];
        s.fill(&mut out);
        assert!(out.windows(2).all(|w| w[0] > w[1] && w[0] - w[1] < 0.01), "{out:?}");
        s.fill(&mut out);
        assert!(out.iter().all(|x| *x == 0.0));
    }

    #[test]
    fn a_full_buffer_does_not_grow() {
        let shared = Shared::new(1.0);
        shared.update(|s| s.begin(MONO, None, Duration::ZERO));
        let size = shared.lock().ring.capacity();
        while shared.lock().fits(100) {
            assert_eq!(shared.push(&[0; 100]), Wake::Space);
        }
        shared.update(|s| s.order = Some(Order::Stop));
        assert_eq!(shared.push(&[0; 100]), Wake::Order);
        assert_eq!(shared.lock().ring.capacity(), size);
        assert!(shared.wait_for_orders(Duration::from_secs(9)));
        assert_eq!(shared.next_order(), Order::Stop);
    }
}
