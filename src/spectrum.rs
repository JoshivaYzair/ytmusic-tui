//! El visualizador: convierte lo que está sonando en barras de frecuencias, de graves a agudos.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use symphonia::core::dsp::complex::Complex;
use symphonia::core::dsp::fft::Fft;

/// Muestras de cada análisis: 93 ms a 44,1 kHz. Con menos no se distinguen los graves.
const SIZE: usize = 4096;
/// Frecuencias de la primera y la última barra, en hercios.
const LOW: f32 = 50.0;
const HIGH: f32 = 10_000.0;
/// La música tiene menos fuerza cuanto más agudo: se compensa para que se muevan todas.
const TILT: f32 = 0.65;
/// Por debajo de esto no se amplía: el ruido de un silencio no debe llenar la pantalla.
const QUIET: f32 = 0.005;
/// Segundos que tarda en olvidar el momento más fuerte, que es la altura completa.
const MEMORY: f32 = 3.0;
/// Segundos que tarda una barra en subir, más o menos.
const RISE: f32 = 0.03;
/// Aceleración al caer, en alturas por segundo al cuadrado: de arriba abajo en medio segundo.
const GRAVITY: f32 = 8.0;

#[derive(Debug, Clone, Copy, Default)]
struct Bar {
    height: f32,
    speed: f32,
}

pub struct Spectrum {
    fft: Fft,
    samples: Box<[f32]>,
    window: Box<[f32]>,
    work: Box<[Complex<f32>]>,
    /// Dónde empieza cada barra en el resultado de la FFT, y dónde acaba la última.
    cuts: Vec<usize>,
    rate: u32,
    bars: Vec<Bar>,
    loudest: f32,
    last: Option<Instant>,
    /// Cuándo toca el próximo fotograma.
    due: Option<Instant>,
    /// Los segundos que lleva moviéndose, sin las pausas.
    time: f32,
    /// Los fotogramas dibujados desde un momento, y los que salieron en el último segundo.
    drawn: Option<(Instant, u32)>,
    rate_seen: u32,
}

impl Default for Spectrum {
    fn default() -> Self {
        let hann = |i: usize| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos();
        Self {
            fft: Fft::new(SIZE),
            samples: vec![0.0; SIZE].into(),
            window: (0..SIZE).map(hann).collect(),
            work: vec![Complex::default(); SIZE].into(),
            cuts: Vec::new(),
            rate: 0,
            bars: Vec::new(),
            loudest: QUIET,
            last: None,
            due: None,
            time: 0.0,
            drawn: None,
            rate_seen: 0,
        }
    }
}

impl Spectrum {
    /// Altura de cada barra, de 0 a 1.
    pub fn heights(&self) -> impl Iterator<Item = f32> {
        self.bars.iter().map(|b| b.height)
    }

    pub fn time(&self) -> f32 {
        self.time
    }

    /// Todas las barras están abajo.
    pub fn is_flat(&self) -> bool {
        self.bars.iter().all(|b| b.height == 0.0)
    }

    /// Cuánto falta para el próximo fotograma.
    pub fn next_frame(&self, now: Instant) -> Duration {
        self.due.map_or(Duration::ZERO, |due| due.saturating_duration_since(now))
    }

    /// Fotogramas por segundo que salen de verdad; 0, si todavía no se sabe.
    pub fn frames_per_second(&self) -> u32 {
        self.rate_seen
    }

    /// Elige cuándo toca el siguiente. Se cuenta desde que tocaba este, no desde que se dibujó: así
    /// los retrasos no se suman. Si el retraso es de más de un fotograma, los perdidos no se recuperan.
    fn schedule(&mut self, period: Duration, now: Instant) {
        let next = self.due.map_or(now, |due| due + period);
        self.due = Some(if next > now { next } else { now + period });
        // Una pausa no cuenta como fotogramas lentos.
        let paused = self.last.is_none_or(|last| now - last > Duration::from_millis(500));
        let (since, count) = self.drawn.filter(|_| !paused).unwrap_or((now, 0));
        self.drawn = Some((since, count + 1));
        let time = (now - since).as_secs_f32();
        if time >= 1.0 {
            self.rate_seen = (count as f32 / time).round() as u32;
            self.drawn = Some((now, 1));
        }
    }

    /// Calcula un fotograma de `count` barras; el siguiente toca dentro de `period`. `listen` da el
    /// sonido y sus muestras por segundo.
    pub fn update(&mut self, count: usize, period: Duration, now: Instant, listen: impl FnOnce(&mut [f32]) -> u32) {
        self.schedule(period, now);
        let rate = listen(&mut self.samples);
        if (count, rate) != (self.bars.len(), self.rate) {
            self.rate = rate;
            self.bars.resize(count, Bar::default());
            self.cuts = cuts(count, rate);
        }
        for ((to, sample), window) in self.work.iter_mut().zip(&self.samples).zip(&self.window) {
            *to = Complex::new(sample * window, 0.0);
        }
        self.fft.fft_inplace(&mut self.work);

        // Tras una pausa larga, el primer fotograma no da un salto.
        let time = self.last.map_or(0.0, |last| (now - last).as_secs_f32()).min(0.1);
        self.last = Some(now);
        self.time += time;
        self.loudest = (self.loudest * (-time / MEMORY).exp()).max(QUIET);
        let hertz = rate as f32 / SIZE as f32;
        let level = |band: &[usize]| {
            let strongest = self.work[band[0]..band[1]].iter().map(Complex::norm_sqr).fold(0.0, f32::max);
            // Un tono a todo volumen da 1.
            strongest.sqrt() * 4.0 / SIZE as f32 * (band[0] as f32 * hertz / 1000.0).powf(TILT)
        };
        let levels: Vec<f32> = self.cuts.windows(2).map(level).collect();
        self.loudest = levels.iter().copied().fold(self.loudest, f32::max);
        let rise = 1.0 - (-time / RISE).exp();
        for (bar, level) in self.bars.iter_mut().zip(levels) {
            let target = (level / self.loudest).sqrt();
            if target >= bar.height {
                bar.height += (target - bar.height) * rise;
                bar.speed = 0.0;
            } else {
                bar.speed += GRAVITY * time;
                bar.height = (bar.height - bar.speed * time).max(target);
            }
            if bar.height < 0.01 {
                *bar = Bar::default();
            }
        }
    }
}

/// Reparte las frecuencias como las oye el oído: cada barra abarca la misma proporción. En los
/// graves no hay tanto detalle, y a cada barra le toca al menos un valor de la FFT.
fn cuts(count: usize, rate: u32) -> Vec<usize> {
    let hertz = (rate.max(1) as f32) / SIZE as f32;
    let mut last = 0;
    let cut = |i| {
        let frequency = LOW * (HIGH / LOW).powf(i as f32 / count.max(1) as f32);
        last = ((frequency / hertz).round() as usize).max(last + 1).min(SIZE / 2);
        last
    };
    (0..=count).map(cut).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 44_100;
    const FRAME: Duration = Duration::from_millis(33);

    fn tone(hertz: f32, volume: f32) -> impl Fn(&mut [f32]) -> u32 {
        move |out| {
            for (i, x) in out.iter_mut().enumerate() {
                *x = volume * (TAU * hertz * i as f32 / RATE as f32).sin();
            }
            RATE
        }
    }

    fn silence(out: &mut [f32]) -> u32 {
        out.fill(0.0);
        RATE
    }

    fn after(s: &mut Spectrum, frames: u32, start: Instant, listen: impl Fn(&mut [f32]) -> u32) -> Instant {
        (0..frames).for_each(|i| s.update(40, FRAME, start + FRAME * i, &listen));
        start + FRAME * frames
    }

    #[test]
    fn a_tone_raises_its_bar_whatever_its_volume() {
        for (hertz, volume) in [(60.0, 1.0), (440.0, 0.05), (1000.0, 1.0), (8000.0, 0.3)] {
            let mut s = Spectrum::default();
            after(&mut s, 20, Instant::now(), tone(hertz, volume));
            let highest = s.bars.iter().enumerate().max_by(|a, b| a.1.height.total_cmp(&b.1.height)).unwrap();
            let bin = |cut: usize| s.cuts[cut] as f32 * RATE as f32 / SIZE as f32;
            assert!(highest.1.height > 0.95, "{hertz} Hz: {highest:?}");
            assert!(bin(highest.0) <= hertz + 11.0 && hertz - 11.0 <= bin(highest.0 + 1), "{hertz} Hz: {highest:?}");
        }
    }

    #[test]
    fn bars_fall_in_silence_and_then_rest() {
        let mut s = Spectrum::default();
        let now = after(&mut s, 20, Instant::now(), tone(440.0, 1.0));
        let now = after(&mut s, 5, now, silence);
        assert!(!s.is_flat() && s.heights().all(|h| h < 0.95));
        after(&mut s, 25, now, silence);
        assert!(s.is_flat());
    }

    #[test]
    fn late_frames_do_not_slow_it_down() {
        let mut s = Spectrum::default();
        let period = Duration::from_secs(1) / 60;
        let (start, mut now, mut frames) = (Instant::now(), Instant::now(), 0);
        while now < start + Duration::from_secs(3) {
            s.update(40, period, now, silence);
            frames += 1;
            // Cada vez se despierta tarde, como hace el sistema.
            now += s.next_frame(now) + Duration::from_micros(1500);
        }
        assert!((179..=181).contains(&frames) && s.frames_per_second() == 60, "{frames} {}", s.frames_per_second());
        // Tras una pausa no intenta dibujar los que faltan.
        now += Duration::from_secs(10);
        s.update(40, period, now, silence);
        assert_eq!((s.next_frame(now), s.frames_per_second()), (period, 60));
    }

    #[test]
    fn faint_noise_is_not_blown_up() {
        let mut s = Spectrum::default();
        after(&mut s, 20, Instant::now(), tone(1000.0, 0.0001));
        assert!(s.heights().all(|h| h < 0.2));
    }

    #[test]
    fn every_bar_has_its_own_frequencies() {
        for (count, rate) in [(0, 0), (1, 44_100), (40, 44_100), (300, 48_000), (300, 22_050), (3000, 8000)] {
            let cuts = cuts(count, rate);
            assert_eq!(cuts.len(), count + 1);
            assert!(cuts.is_sorted() && cuts.iter().all(|c| *c <= SIZE / 2), "{count} {rate}");
            assert!(count > 1000 || cuts.windows(2).all(|c| c[0] < c[1]), "{count} {rate}");
        }
    }
}
