//! El reloj de todo lo que se mueve. Hay uno solo: si se mueven varias cosas, se dibujan juntas.
//!
//! Cada dibujo dice cuándo va a cambiar algo de lo que ha pintado, y hasta entonces se duerme. Si no se mueve
//! nada, no despierta nunca.

use super::*;

#[derive(Debug, Default)]
pub struct Beat {
    /// Cuándo cambia algo de lo que se ve; lo dice el dibujo.
    change: Cell<Option<Instant>>,
    /// Cuándo puede salir el próximo fotograma, y cuándo salió el último.
    due: Cell<Option<Instant>>,
    last: Cell<Option<Instant>>,
    /// Lo que llevan moviéndose las animaciones, sin las pausas.
    time: Duration,
    /// Los fotogramas dibujados desde un momento, y los que salieron en el último segundo.
    drawn: Option<(Instant, u32)>,
    seen: u32,
}

impl Beat {
    /// Empieza un dibujo, que puede ser por una tecla y no por el reloj: todavía no se mueve nada.
    fn start(&self, period: Duration, now: Instant) {
        if self.change.take().is_none() {
            self.last.set(Some(now));
        }
        // Después de un descanso, este dibujo ya hace de fotograma. Entre dos fotogramas no cambia el ritmo.
        if self.due.get().is_none_or(|due| due <= now) {
            self.due.set(Some(now + period));
        }
    }

    /// Cuánto falta para el fotograma siguiente, si algo se mueve.
    fn next(&self, now: Instant) -> Option<Duration> {
        let change = self.change.get()?;
        Some(self.due.get().map_or(change, |due| due.max(change)).saturating_duration_since(now))
    }

    /// Empieza un fotograma y elige cuándo toca el siguiente. Devuelve lo que ha pasado desde el anterior.
    ///
    /// Se cuenta desde que tocaba este, no desde que salió: así los retrasos no se suman. Si el retraso es de
    /// más de un fotograma, los perdidos no se recuperan.
    fn go(&mut self, period: Duration, now: Instant) -> Duration {
        let next = self.due.get().map_or(now, |due| due + period);
        self.due.set(Some(if next > now { next } else { now + period }));
        // Después de una pausa sigue por donde iba. Entre un cambio y otro sí puede pasar más de un fotograma.
        let wanted = self.change.get().zip(self.last.get()).map_or(period, |(change, last)| change - last);
        let gone = self.last.get().map_or(period, |last| now - last).min(wanted.max(period) + 3 * period);
        self.last.set(Some(now));
        self.time += gone;
        let (since, count) = self.drawn.unwrap_or((now, 0));
        self.drawn = Some((since, count + 1));
        let time = (now - since).as_secs_f32();
        if time >= 1.0 {
            self.seen = (count as f32 / time).round() as u32;
            self.drawn = Some((now, 1));
        }
        gone
    }

    fn rest(&mut self) {
        self.drawn = None;
    }
}

impl App {
    /// Algo de lo que se está dibujando va a cambiar dentro de `after`; 0, en cada fotograma.
    pub fn flows(&self, after: Duration) {
        let at = self.clock.get().map(|now| now + after);
        let change = &self.beat.change;
        change.set(change.get().into_iter().chain(at).min());
    }

    /// Empieza un dibujo.
    pub fn begin(&self, now: Instant) {
        self.clock.set(Some(now));
        self.draws.set(self.draws.get().wrapping_add(1));
        self.beat.start(self.period(), now);
    }

    /// Si los colores y las barras cambian poco a poco.
    pub fn is_smooth(&self) -> bool {
        self.config.animations.enabled && self.config.animations.smooth
    }

    /// Los segundos que llevan moviéndose las animaciones.
    pub fn time(&self) -> f32 {
        self.beat.time.as_secs_f32()
    }

    /// Los segundos desde que empezó la canción que suena.
    pub fn song_time(&self) -> f32 {
        (self.beat.time - self.song_start).as_secs_f32()
    }

    /// En qué cuadro va algo que pasa por `speed` cuadros por segundo, y avisa de cuándo cambia.
    pub fn step_of(&self, time: f32, speed: f32) -> usize {
        let at = time * speed;
        self.flows(Duration::from_secs_f32((at.floor() + 1.0 - at) / speed));
        at as usize
    }

    /// Los cuadros por segundo de un dibujo de la persona: los suyos o los de todos.
    pub fn speed_of(&self, art: &art::Art) -> u32 {
        art.fps.unwrap_or(self.config.animations.symbols_speed)
    }

    /// Avisa de cuándo cambia un dibujo de la persona que lleva `time` segundos.
    pub fn flow_art(&self, art: &art::Art, time: f32) {
        if art.flows() {
            self.flows(Duration::ZERO);
        } else {
            self.step_of(time, self.speed_of(art) as f32);
        }
    }

    /// Avisa si hay que seguir oyendo la música.
    pub fn flow_ears(&self) {
        if self.hears() {
            self.flows(Duration::ZERO);
        }
    }

    /// Fotogramas por segundo que salen de verdad; 0, si todavía no se sabe.
    pub fn frames_per_second(&self) -> u32 {
        self.beat.seen
    }

    pub fn period(&self) -> Duration {
        Duration::from_secs(1) / self.config.ui.fps
    }

    pub(super) fn next_beat(&self, now: Instant) -> Option<Duration> {
        self.beat.next(now)
    }

    /// Si se dibujan todos los fotogramas.
    pub fn is_moving(&self) -> bool {
        self.beat.change.get().zip(self.clock.get()).is_some_and(|(change, now)| change <= now)
    }

    /// Pasa al fotograma siguiente si ya toca. `listen` da el sonido y sus muestras por segundo. Devuelve si hay
    /// que volver a dibujar.
    pub(super) fn beat(&mut self, now: Instant, listen: impl FnOnce(&mut [f32]) -> u32) -> bool {
        match self.next_beat(now) {
            Some(wait) if wait.is_zero() => {}
            Some(_) => return false,
            None => {
                self.beat.rest();
                return false;
            }
        }
        let gone = self.beat.go(self.period(), now);
        if self.hears()
            && let Some(spectrum) = &mut self.spectrum
        {
            spectrum.update(self.room.get(), now, listen);
        }
        self.move_scene(gone);
        self.move_studio(gone);
        let id = self.player.track().map(|t| &*t.id);
        if id != self.song.as_deref() {
            self.song = id.map(Box::from);
            self.song_start = self.beat.time;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 60);

    #[test]
    fn late_frames_do_not_slow_it_down() {
        // Cada espera acaba 1,5 ms tarde.
        let mut beat = Beat::default();
        let (start, mut now, mut frames) = (Instant::now(), Instant::now(), 0);
        while now < start + Duration::from_secs(3) {
            beat.change.set(Some(now));
            beat.go(PERIOD, now);
            frames += 1;
            beat.change.set(Some(now));
            now += beat.next(now).unwrap() + Duration::from_micros(1500);
        }
        assert!((179..=181).contains(&frames) && beat.seen == 60, "{frames} {}", beat.seen);
        assert!(beat.time.abs_diff(Duration::from_secs(3)) < Duration::from_millis(40), "{:?}", beat.time);
        // Después de un atasco no corre para ponerse al día.
        beat.change.set(Some(now));
        now += Duration::from_secs(1);
        assert!(beat.go(PERIOD, now) < PERIOD * 5);
        beat.change.set(Some(now));
        assert_eq!(beat.next(now), Some(PERIOD));
    }

    #[test]
    fn it_sleeps_until_something_changes() {
        let mut beat = Beat::default();
        let now = Instant::now();
        assert_eq!(beat.next(now), None);
        beat.change.set(Some(now));
        beat.go(PERIOD, now);
        let after = Duration::from_millis(250);
        beat.change.set(Some(now + after));
        assert_eq!(beat.next(now), Some(after));
        assert_eq!(beat.go(PERIOD, now + after), after);
    }
}
