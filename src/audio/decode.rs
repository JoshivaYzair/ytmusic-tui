//! De AAC, en MP4 o suelto, a muestras de 16 bits.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as Symphonia;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::TimeBase;
use symphonia::default::{get_codecs, get_probe};

use super::remote::{Body, Joined, Remote};
use super::state::Format;
use crate::youtube::Error;

pub struct Decoder {
    remote: Arc<Mutex<Remote>>,
    reader: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    base: TimeBase,
    track: u32,
    /// Principio del primer fragmento que se lee: symphonia cuenta el tiempo desde ahí.
    start: Duration,
    pub format: Format,
    /// Lo decodificado que todavía no se ha entregado.
    pub samples: Vec<i16>,
    /// Cuándo empieza `samples`, y hasta dónde llega lo decodificado.
    pub at: Duration,
    end: Duration,
}

impl Decoder {
    /// Empieza en `at` y deja preparadas las primeras muestras, si quedan.
    pub fn open(remote: &Arc<Mutex<Remote>>, at: Duration) -> Result<Self, Error> {
        match Self::start(remote, at) {
            // Ese punto ya no está en el archivo, pero sí en los trozos.
            Err(Error::OnlyStart) if is_split(remote) => Self::start(remote, at),
            done => done,
        }
    }

    fn start(remote: &Arc<Mutex<Remote>>, at: Duration) -> Result<Self, Error> {
        let (body, start, kind): (Box<dyn MediaSource>, _, _) = if is_split(remote) {
            let body = Joined::new(remote, at);
            let time = body.time;
            (Box::new(body), time, "audio/aac")
        } else {
            let body = Body::new(remote, at)?;
            let time = body.time;
            (Box::new(body), time, "audio/mp4")
        };
        let source = MediaSourceStream::new(body, Default::default());
        let fail = |e| failure(remote, e);
        let mut hint = Hint::new();
        hint.mime_type(kind);
        let reader =
            get_probe().probe(&hint, source, FormatOptions::default(), MetadataOptions::default()).map_err(fail)?;
        let track = reader.default_track(TrackType::Audio).ok_or(Error::NoAudio)?;
        let (id, base) = (track.id, track.time_base.ok_or(Error::NoAudio)?);
        let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or(Error::NoAudio)?;
        let decoder = get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(fail)?;
        let mut new = Self {
            remote: remote.clone(),
            reader,
            decoder,
            base,
            track: id,
            start,
            format: Format { rate: 0, channels: 0 },
            samples: Vec::new(),
            at,
            end: at,
        };
        // El fragmento empieza antes: se descarta lo anterior a `at`.
        while new.decode()? {
            let rate = u64::from(new.format.rate);
            let frames = new.samples.len() / usize::from(new.format.channels);
            let skip = (at.saturating_sub(new.at).as_micros() as u64 * rate / 1_000_000) as usize;
            if skip < frames {
                new.samples.drain(..skip * usize::from(new.format.channels));
                new.at = at.max(new.at);
                break;
            }
        }
        Ok(new)
    }

    /// Decodifica el siguiente paquete en `samples`. Devuelve `false` al final.
    pub fn next(&mut self) -> Result<bool, Error> {
        match self.decode() {
            // El resto de la canción está en los trozos: se sigue justo donde iba.
            Err(Error::OnlyStart) if is_split(&self.remote) => {
                let new = Self::start(&self.remote, self.end)?;
                if new.format != self.format && new.format.rate != 0 {
                    return Err(Error::NoAudio);
                }
                *self = new;
                Ok(!self.samples.is_empty())
            }
            done => done,
        }
    }

    fn decode(&mut self) -> Result<bool, Error> {
        self.samples.clear();
        while let Some(packet) = self.reader.next_packet().map_err(|e| failure(&self.remote, e))? {
            if packet.track_id != self.track {
                continue;
            }
            let audio = match self.decoder.decode(&packet) {
                Ok(audio) => audio,
                // Un paquete dañado son 23 ms de silencio, no el final de la canción.
                Err(Symphonia::DecodeError(_)) => continue,
                Err(e) => return Err(failure(&self.remote, e)),
            };
            let spec = audio.spec();
            let format = Format { rate: spec.rate(), channels: spec.channels().count() as u16 };
            if audio.samples_interleaved() == 0 || format.rate == 0 {
                continue;
            }
            // Ninguna canción cambia de formato a mitad: la salida se abre una sola vez.
            if self.format != format && self.format.rate != 0 {
                return Err(Error::NoAudio);
            }
            self.format = format;
            audio.copy_to_vec_interleaved(&mut self.samples);
            self.at = self.base.calc_time(packet.pts).map_or(self.at, |t| {
                let (secs, nanos) = t.parts();
                self.start + Duration::new(secs.max(0) as u64, nanos)
            });
            let frames = audio.frames() as u64;
            self.end = self.at + Duration::from_micros(frames * 1_000_000 / u64::from(format.rate));
            return Ok(true);
        }
        Ok(false)
    }
}

fn is_split(remote: &Mutex<Remote>) -> bool {
    remote.lock().expect("sin pánicos").is_split()
}

/// La causa de verdad, si el fallo fue de la red.
fn failure(remote: &Mutex<Remote>, error: Symphonia) -> Error {
    let network = remote.lock().expect("sin pánicos").error.take();
    network.unwrap_or(match error {
        Symphonia::IoError(_) => Error::Unexpected,
        _ => Error::NoAudio,
    })
}
