//! El archivo de audio de una canción, leído de la red por bloques.
//!
//! Solo hay un bloque en memoria. El archivo es un MP4 en fragmentos de unos 10 segundos con
//! un índice al principio, así que para saltar a otro punto basta con la cabecera y el
//! fragmento que toca.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use symphonia::core::io::MediaSource;

use super::state::Shared;
use crate::youtube::{Client, Error, Stream};

/// Pequeño, para que empiece a sonar cuanto antes: son unos 4 segundos.
const FIRST_BLOCK: usize = 64 * 1024;
/// Unos 16 segundos de audio.
const BLOCK: usize = 256 * 1024;
/// Esperas antes de volver a pedir un bloque que falló.
const RETRIES: [Duration; 3] = [Duration::from_millis(500), Duration::from_secs(2), Duration::from_secs(4)];
/// Más de lo que ocupa la cabecera de cualquier canción normal.
const MAX_INDEX: u64 = 1024 * 1024;

pub struct Remote {
    client: Arc<Client>,
    shared: Arc<Shared>,
    video: Box<str>,
    pub stream: Stream,
    /// Cabecera e índice del MP4.
    head: Vec<u8>,
    block: Vec<u8>,
    block_at: u64,
    /// Lo que mide el próximo bloque.
    next_len: usize,
    /// Por qué falló la última lectura; symphonia solo sabe de errores de entrada y salida.
    pub error: Option<Error>,
}

impl Remote {
    pub fn open(client: Arc<Client>, shared: Arc<Shared>, video: Box<str>) -> Result<Self, Error> {
        let stream = client.stream(&video)?;
        if stream.index > MAX_INDEX {
            return Err(Error::Unexpected);
        }
        let mut remote = Self {
            client,
            shared,
            video,
            stream,
            head: Vec::new(),
            block: Vec::new(),
            block_at: 0,
            next_len: FIRST_BLOCK,
            error: None,
        };
        while (remote.head.len() as u64) < remote.stream.index {
            let at = remote.head.len() as u64;
            let index = remote.stream.index;
            let part = remote.at(at)?;
            let len = part.len().min((index - at) as usize);
            let part = part[..len].to_vec();
            remote.head.extend(part);
        }
        Ok(remote)
    }

    /// Los bytes que hay desde `at` hasta el final de su bloque, que se pide si hace falta.
    fn at(&mut self, at: u64) -> Result<&[u8], Error> {
        let held = |r: &Self| r.block_at <= at && at < r.block_at + r.block.len() as u64;
        if !held(self) {
            self.fetch(at)?;
        }
        Ok(&self.block[(at - self.block_at) as usize..])
    }

    fn fetch(&mut self, at: u64) -> Result<(), Error> {
        let len = (self.next_len as u64).min(self.stream.size - at) as usize;
        let mut retries = RETRIES.iter();
        loop {
            if Instant::now() >= self.stream.expires {
                self.renew()?;
            }
            let error = match self.client.read_audio(&self.stream.url, at, len, &mut self.block) {
                Ok(()) => break,
                Err(e) => e,
            };
            self.block.clear();
            let wait = match error {
                Error::Connection(_) | Error::Timeout | Error::Status(_) => retries.next(),
                _ => None,
            };
            // Si mientras tanto se ha pedido otra cosa, esta ya no interesa.
            if wait.is_none_or(|w| self.shared.wait_for_orders(*w)) {
                return Err(error);
            }
        }
        self.block_at = at;
        self.next_len = BLOCK;
        Ok(())
    }

    /// Pide otra dirección para el mismo archivo cuando la que había ha caducado.
    fn renew(&mut self) -> Result<(), Error> {
        let new = self.client.stream(&self.video)?;
        let same = |s: &Stream| (s.size, s.header, s.index);
        if same(&new) != same(&self.stream) {
            return Err(Error::Unexpected);
        }
        self.stream = new;
        Ok(())
    }

    /// En qué byte y en qué momento empieza el fragmento que suena en `at`.
    fn fragment(&self, at: Duration) -> Option<(u64, Duration)> {
        let index = self.head.get(self.stream.header as usize..)?;
        fragment(index, self.stream.index, at).filter(|(start, _)| *start < self.stream.size)
    }
}

/// Busca `at` en un índice `sidx` (ISO/IEC 14496-12, 8.16.3) que termina en `end`. Después
/// del final, da el último fragmento.
fn fragment(index: &[u8], end: u64, at: Duration) -> Option<(u64, Duration)> {
    let u32_at = |i: usize| Some(u32::from_be_bytes(index.get(i..i + 4)?.try_into().ok()?));
    if index.get(4..8)? != b"sidx" {
        return None;
    }
    let scale = u128::from(u32_at(16)?);
    // La versión 1 usa números de 64 bits para el tiempo inicial y el desplazamiento.
    let (offset, mut i) = match index[8] {
        0 => (u64::from(u32_at(24)?), 28),
        _ => ((u64::from(u32_at(28)?) << 32) | u64::from(u32_at(32)?), 36),
    };
    let count = u32_at(i)? & 0xffff;
    i += 4;
    let target = at.as_nanos() * scale / 1_000_000_000;
    let (mut start, mut time) = (end.checked_add(offset)?, 0);
    for _ in 1..count {
        let next = time + u128::from(u32_at(i + 4)?);
        if target < next {
            break;
        }
        time = next;
        start = start.checked_add(u64::from(u32_at(i)? & 0x7fff_ffff))?;
        i += 12;
    }
    let nanos = (time * 1_000_000_000).checked_div(scale)?;
    Some((start, Duration::from_nanos(nanos as u64)))
}

/// Lo que lee el decodificador: la cabecera y, detrás, el archivo desde el fragmento elegido.
pub struct Body {
    remote: Arc<Mutex<Remote>>,
    /// Lo que falta por leer de la cabecera.
    header: Range<usize>,
    at: u64,
    /// Momento de la canción en el que empieza el fragmento.
    pub time: Duration,
}

impl Body {
    pub fn new(remote: &Arc<Mutex<Remote>>, at: Duration) -> Result<Self, Error> {
        let mut r = remote.lock().expect("sin pánicos");
        r.error = None;
        let (start, time) = r.fragment(at).ok_or(Error::Unexpected)?;
        let held = (r.block_at..r.block_at + r.block.len() as u64).contains(&start);
        if !held {
            r.next_len = FIRST_BLOCK;
        }
        let header = 0..r.stream.header as usize;
        drop(r);
        Ok(Self { remote: remote.clone(), header, at: start, time })
    }
}

impl Read for Body {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut remote = self.remote.lock().expect("sin pánicos");
        if !self.header.is_empty() {
            let n = (&remote.head[self.header.clone()]).read(out)?;
            self.header.start += n;
            return Ok(n);
        }
        if self.at >= remote.stream.size {
            return Ok(0);
        }
        match remote.at(self.at) {
            Ok(mut bytes) => {
                let n = bytes.read(out)?;
                self.at += n as u64;
                Ok(n)
            }
            Err(e) => {
                remote.error = Some(e);
                Err(io::Error::other("red"))
            }
        }
    }
}

impl Seek for Body {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Body {
    // Si se declara que se puede, symphonia recorre el archivo entero antes de empezar.
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_index_leads_to_each_fragment() {
        // Generado con ffmpeg: seis fragmentos de unos 5 segundos.
        let file = include_bytes!("../../tests/data/tono.m4a");
        let find = |secs| fragment(&file[713..825], 825, Duration::from_secs_f64(secs)).unwrap();
        let starts = [(0.0, 825), (4.9, 825), (5.1, 31_932), (12.0, 63_195), (29.0, 156_996), (99.0, 156_996)];
        for (secs, start) in starts {
            let (found, time) = find(secs);
            assert_eq!(found, start, "{secs} s");
            // Cada fragmento empieza cerca de un múltiplo de 5 segundos.
            let expected = (secs.min(29.0) / 5.0).floor() * 5.0;
            assert!((time.as_secs_f64() - expected).abs() < 0.1, "{secs} s: {time:?}");
        }
        assert_eq!(fragment(&file[713..800], 825, Duration::from_secs(29)), None);
        assert_eq!(fragment(&file[32..200], 825, Duration::ZERO), None);
    }
}
