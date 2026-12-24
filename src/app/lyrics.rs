//! La letra de lo que suena: cuándo se pide, por qué línea va y cómo se elige otra.

use std::collections::VecDeque;
use std::ops::Range;

use super::*;
use crate::layout::Highlight;
use crate::lyrics::{Line, Lyrics, Reply, Wanted, together};

/// Letras que se guardan en memoria: cada una ocupa unos pocos KB.
const MAX_KNOWN: usize = 8;
/// Lo que espera a que se elija una línea antes de volver a la que suena.
const CHOOSING: Duration = Duration::from_secs(4);
/// Lo que mueven la letra sus teclas, y lo más que se puede mover, en milisegundos.
const STEP: i32 = 250;
pub const MOST_AHEAD: i32 = 30_000;

#[derive(Debug)]
struct Known {
    id: Box<str>,
    lyrics: Result<Lyrics, String>,
    /// Lo que se ha adelantado a mano, en milisegundos.
    ahead: i32,
}

#[derive(Debug, Default)]
pub struct Karaoke {
    /// Se ve en alguna parte de la pantalla; lo dice el dibujo. Si no, ni se pide ni despierta a nadie.
    pub seen: Cell<bool>,
    /// Las de las últimas canciones, lo más nuevo al final.
    known: VecDeque<Known>,
    /// La canción por la que se ha preguntado.
    asked: Option<Box<str>>,
    /// La línea que se está eligiendo, y hasta cuándo.
    chosen: Option<(usize, Instant)>,
    /// La primera fila que se ve de una sin tiempos; el dibujo la recorta.
    pub offset: Cell<usize>,
    /// Por qué fila va la que sigue a la canción.
    pub scroll: Slide,
}

/// En qué punto está la letra.
#[derive(Debug)]
pub enum Verses<'a> {
    /// No suena nada.
    Silence,
    Searching,
    Failed(&'a str),
    Here(&'a Lyrics),
}

impl App {
    fn known_lyrics(&self) -> Option<&Known> {
        let id = &self.player.track()?.id;
        self.karaoke.known.iter().find(|known| known.id == *id)
    }

    /// La letra de lo que suena.
    pub fn verses(&self) -> Verses<'_> {
        match (self.player.track(), self.known_lyrics()) {
            (None, _) => Verses::Silence,
            (_, None) => Verses::Searching,
            (_, Some(Known { lyrics: Err(why), .. })) => Verses::Failed(why),
            (_, Some(Known { lyrics: Ok(lyrics), .. })) => Verses::Here(lyrics),
        }
    }

    fn lyrics(&self) -> Option<&Lyrics> {
        self.known_lyrics()?.lyrics.as_ref().ok()
    }

    /// Lo que va por delante de la música, en milisegundos: lo de la configuración y lo de esta canción.
    fn ahead(&self) -> i32 {
        self.config.lyrics.offset + self.own_ahead()
    }

    /// Lo que se ha adelantado a mano la de esta canción.
    pub fn own_ahead(&self) -> i32 {
        self.known_lyrics().map_or(0, |known| known.ahead)
    }

    /// El milisegundo de la letra que toca ahora.
    fn verse_time(&self, now: Instant) -> i64 {
        self.player.position(now).as_millis() as i64 + i64::from(self.ahead())
    }

    /// La línea que suena.
    pub fn verse(&self, now: Instant) -> Option<usize> {
        self.lyrics()?.line_at(self.verse_time(now))
    }

    /// Si la letra de lo que suena se resalta por palabras, y si sus tiempos son de verdad.
    pub fn by_word(&self) -> Option<bool> {
        let options = &self.config.lyrics;
        let Lyrics::Timed { exact, .. } = self.lyrics()? else { return None };
        (options.highlight != Highlight::Line && (*exact || options.guess)).then_some(*exact)
    }

    /// Los bytes que hay que resaltar de una línea mientras se canta.
    pub fn sung(&self, line: &Line, now: Instant) -> Range<usize> {
        if self.by_word().is_none() || line.words.is_empty() {
            return 0..usize::MAX;
        }
        let word = line.word_at(self.verse_time(now));
        if self.config.lyrics.highlight == Highlight::Fill { 0..word.end } else { word }
    }

    /// La que se está eligiendo.
    pub fn chosen_verse(&self, now: Instant) -> Option<usize> {
        self.karaoke.chosen.filter(|(_, until)| now < *until).map(|(at, _)| at)
    }

    /// La letra que hay que pedir desde la última vez: solo la de lo que suena, y solo si se está viendo.
    pub fn ask_lyrics(&mut self) -> Option<Wanted> {
        if !self.karaoke.seen.get() || self.known_lyrics().is_some() {
            return None;
        }
        let track = self.player.track()?;
        // Con lo que dura se encuentra mejor: si la lista no lo dice, se espera a que suene.
        let length = track.duration.or(self.player.length());
        if self.karaoke.asked.as_ref() == Some(&track.id) || length.is_none() && self.player.is_loading() {
            return None;
        }
        let wanted = Wanted { track: track.clone(), length };
        self.karaoke.asked = Some(wanted.track.id.clone());
        self.karaoke.chosen = None;
        self.karaoke.offset.set(0);
        Some(wanted)
    }

    /// Guarda una letra que ha llegado. Devuelve si se ve.
    pub fn sing(&mut self, reply: Reply) -> bool {
        let karaoke = &mut self.karaoke;
        karaoke.asked.take_if(|id| *id == reply.id);
        karaoke.known.retain(|known| known.id != reply.id);
        if karaoke.known.len() == MAX_KNOWN {
            karaoke.known.pop_front();
        }
        karaoke.known.push_back(Known { id: reply.id, lyrics: reply.lyrics, ahead: 0 });
        karaoke.seen.get()
    }

    /// Cuánto falta para que cambie algo en la letra.
    pub(super) fn next_verse(&self, now: Instant) -> Option<Duration> {
        if !self.karaoke.seen.get() {
            return None;
        }
        let chosen = self.karaoke.chosen.and_then(|(_, until)| until.checked_duration_since(now));
        let next = || {
            let Lyrics::Timed { lines, .. } = self.lyrics().filter(|_| self.player.is_playing())? else { return None };
            let at = self.verse_time(now);
            let line = self.verse(now);
            let next = lines.get(line.map_or(0, |line| line + 1)).map(|line| line.at);
            let sung = line.filter(|_| self.by_word().is_some()).map_or(0..0, |line| together(lines, line));
            let words = lines[sung].iter().flat_map(|line| &line.words).map(|word| word.at);
            let next = words.filter(|word| i64::from(*word) > at).chain(next).min()?;
            // Un poco de más: la posición se cuenta en milisegundos enteros.
            Some(Duration::from_millis((i64::from(next) - at).max(0) as u64 + 1))
        };
        [chosen.filter(|wait| !wait.is_zero()), next()].into_iter().flatten().min()
    }

    /// Abre la letra en grande.
    pub(super) fn open_lyrics(&mut self) {
        self.forget_failed();
        self.karaoke.chosen = None;
        self.dialog = Some(Dialog::Lyrics);
    }

    /// Olvida un error, para volver a preguntar.
    fn forget_failed(&mut self) -> bool {
        let before = self.karaoke.known.len();
        self.karaoke.known.retain(|known| known.lyrics.is_ok());
        self.karaoke.known.len() != before
    }

    /// Pasa a otra línea, `by` más abajo. La que se elige no salta hasta que se confirma.
    pub(super) fn move_verse(&mut self, by: isize, now: Instant) -> bool {
        let to = match self.lyrics() {
            Some(Lyrics::Timed { lines, .. }) => {
                let mut to = self.chosen_verse(now).or(self.verse(now)).unwrap_or(0);
                // Las que se cantan a la vez cuentan como una. Inicio y Fin piden pasar muchas más de las que hay.
                for _ in 0..by.unsigned_abs().min(lines.len()) {
                    let same = together(lines, to);
                    to = if by < 0 { same.start.saturating_sub(1) } else { same.end.min(lines.len() - 1) };
                }
                to
            }
            Some(Lyrics::Plain(_)) => {
                let offset = &self.karaoke.offset;
                offset.set(offset.get().saturating_add_signed(by));
                return true;
            }
            _ => return false,
        };
        self.karaoke.chosen = Some((to, now + CHOOSING));
        true
    }

    /// Va al momento de la línea elegida o, si no se pudo pedir la letra, la vuelve a pedir.
    pub(super) fn choose_verse(&mut self, now: Instant) -> bool {
        match self.chosen_verse(now) {
            Some(line) => self.sing_from(line),
            None => self.forget_failed(),
        }
    }

    /// Va al momento de una línea.
    pub(super) fn sing_from(&mut self, line: usize) -> bool {
        let Some(Lyrics::Timed { lines, .. }) = self.lyrics() else { return false };
        let Some(line) = lines.get(line) else { return false };
        let at = (i64::from(line.at) - i64::from(self.ahead())).max(0) as u64;
        self.karaoke.chosen = None;
        self.player.go_to(Duration::from_millis(at));
        true
    }

    /// Adelanta, o atrasa, la letra de esta canción.
    pub(super) fn shift_lyrics(&mut self, sooner: bool) {
        let step = if sooner { STEP } else { -STEP };
        self.set_ahead(self.own_ahead() + step);
    }

    /// Deja la letra de esta canción a tantos milisegundos por delante de como vino.
    pub(super) fn set_ahead(&mut self, ahead: i32) {
        self.notice = Some(match self.verses() {
            Verses::Here(Lyrics::Timed { .. }) => {
                let ahead = ahead.clamp(-MOST_AHEAD, MOST_AHEAD);
                let id = self.player.track().map(|track| track.id.clone());
                if let Some(known) = self.karaoke.known.iter_mut().find(|known| Some(&known.id) == id.as_ref()) {
                    known.ahead = ahead;
                }
                format!("La letra va {}", shift(ahead))
            }
            Verses::Here(Lyrics::Plain(_)) => "Esta letra no tiene tiempos: no se puede adelantar".into(),
            _ => format!("No hay ninguna letra a la vista: se abre con {}", self.config.keys.label(Action::Lyrics)),
        });
    }
}

/// `0,5 s antes`, `1 s después`.
pub fn shift(ahead: i32) -> String {
    let secs = format!("{}", f64::from(ahead.abs()) / 1000.0).replace('.', ",");
    match ahead {
        0 => "a su tiempo".into(),
        1.. => format!("{secs} s antes"),
        _ => format!("{secs} s después"),
    }
}
