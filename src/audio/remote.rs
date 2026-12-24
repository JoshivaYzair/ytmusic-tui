//! El audio de una canción, leído de la red por bloques.
//!
//! Solo hay un bloque en memoria. El archivo es un MP4 en fragmentos de unos 10 segundos con
//! un índice al principio, así que para saltar a otro punto basta con la cabecera y el
//! fragmento que toca.
//!
//! En algunas redes, YouTube deja de dar el archivo cerca del primer minuto. El resto se lee por
//! trozos sueltos, que son el mismo audio sin MP4.

use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use symphonia::core::io::MediaSource;

use super::state::Shared;
use crate::youtube::{Client, Error, Parts, Stream};

/// Pequeño, para que empiece a sonar cuanto antes: son unos 4 segundos.
const FIRST_BLOCK: usize = 64 * 1024;
/// Unos 16 segundos de audio.
const BLOCK: usize = 256 * 1024;
/// Milisegundos que se espera cada vez antes de volver a pedir un bloque que falló: algo más de un
/// minuto en total, lo que puede tardar en volver una conexión.
const RETRIES: [u64; 8] = [250, 1000, 2000, 4000, 8000, 15_000, 15_000, 15_000];
/// Más de lo que ocupa la cabecera de cualquier canción normal.
const MAX_INDEX: u64 = 1024 * 1024;

pub struct Remote {
    client: Arc<Client>,
    shared: Arc<Shared>,
    video: Box<str>,
    pub stream: Stream,
    /// Los trozos, si YouTube ya no da más del archivo.
    parts: Option<Parts>,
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
            parts: None,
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
        // El principio de la canción siempre lo da.
        let limited = at > 0 && self.client.limited.load(Relaxed);
        let read = |r: &mut Self| r.client.read_audio(&r.stream.url, at, len, &mut r.block);
        match self.insist(!limited, read) {
            Err(Error::Cut(403)) if at > 0 => return Err(self.split().err().unwrap_or(Error::OnlyStart)),
            done => done?,
        }
        self.block_at = at;
        self.next_len = BLOCK;
        Ok(())
    }

    /// Pasa a leer la canción por trozos.
    fn split(&mut self) -> Result<(), Error> {
        self.client.limited.store(true, Relaxed);
        self.block = Vec::new();
        self.insist(false, |r| {
            r.parts = Some(r.list()?);
            Ok(())
        })
    }

    fn list(&self) -> Result<Parts, Error> {
        self.client.parts(self.stream.parts.as_deref().ok_or(Error::OnlyStart)?)
    }

    pub fn is(&self, video: &str) -> bool {
        *self.video == *video
    }

    /// Suelta lo que ocupa. Si se vuelve a leer, se pide.
    pub fn rest(&mut self) {
        self.block = Vec::new();
    }

    /// Si la canción se está leyendo por trozos.
    pub fn is_split(&self) -> bool {
        self.parts.is_some()
    }

    /// Repite una lectura mientras falle por la red. Con `renew`, si el servidor la rechaza, prueba
    /// una vez con otra dirección.
    fn insist(&mut self, mut renew: bool, read: impl Fn(&mut Self) -> Result<(), Error>) -> Result<(), Error> {
        let mut retries = RETRIES.iter();
        loop {
            let ready = if Instant::now() >= self.stream.expires { self.renew() } else { Ok(()) };
            let Err(error) = ready.and_then(|()| read(self)) else { return Ok(()) };
            self.block.clear();
            let wait = match error {
                Error::Connection(_) | Error::Timeout | Error::Status(_) => retries.next().copied(),
                // Una dirección solo vale para la conexión con la que se pidió: si ha cambiado, por
                // ejemplo al pasar de una red a otra, hace falta una nueva.
                Error::Cut(_) if renew => {
                    renew = false;
                    self.stream.expires = Instant::now();
                    Some(0)
                }
                _ => None,
            };
            // Si mientras tanto se ha pedido otra cosa, esta ya no interesa.
            if wait.is_none_or(|ms| self.shared.wait_for_orders(Duration::from_millis(ms))) {
                return Err(error);
            }
        }
    }

    /// Pide otra dirección para el mismo audio.
    fn renew(&mut self) -> Result<(), Error> {
        let new = self.client.stream(&self.video)?;
        let same = |s: &Stream| (s.size, s.header, s.index);
        if same(&new) != same(&self.stream) {
            return Err(Error::Unexpected);
        }
        self.stream = new;
        if let Some(old) = &self.parts {
            let new = self.list()?;
            if new.len() != old.len() {
                return Err(Error::Unexpected);
            }
            self.parts = Some(new);
        }
        Ok(())
    }

    /// Lee un trozo entero en `block`. Devuelve `false` si no hay más.
    fn part(&mut self, part: usize) -> Result<bool, Error> {
        if self.parts.as_ref().is_none_or(|parts| part >= parts.len()) {
            return Ok(false);
        }
        self.insist(true, |r| {
            let url = r.parts.as_ref().and_then(|parts| parts.url(part)).ok_or(Error::Unexpected)?;
            r.client.read_part(url, &mut r.block)
        })?;
        Ok(true)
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

/// Lo que lee el decodificador cuando la canción va por trozos: su AAC, uno detrás de otro.
pub struct Joined {
    remote: Arc<Mutex<Remote>>,
    /// El próximo trozo, y por dónde va el que está en `block`.
    next: usize,
    at: usize,
    /// Momento de la canción en el que empieza el primero.
    pub time: Duration,
}

impl Joined {
    pub fn new(remote: &Arc<Mutex<Remote>>, at: Duration) -> Self {
        let mut r = remote.lock().expect("sin pánicos");
        r.error = None;
        r.block.clear();
        let (next, time) = r.parts.as_ref().map_or((0, Duration::ZERO), |parts| parts.find(at));
        Self { remote: remote.clone(), next, at: 0, time }
    }
}

impl Read for Joined {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut remote = self.remote.lock().expect("sin pánicos");
        while self.at >= remote.block.len() {
            let start = match remote.part(self.next) {
                Ok(false) => return Ok(0),
                Ok(true) => frames(&remote.block).ok_or(Error::NoAudio),
                Err(e) => Err(e),
            };
            self.at = start.map_err(|e| {
                remote.block.clear();
                remote.error = Some(e);
                io::Error::other("red")
            })?;
            self.next += 1;
        }
        let n = (&remote.block[self.at..]).read(out)?;
        self.at += n;
        Ok(n)
    }
}

/// Dónde empieza el AAC de un trozo: detrás de unas etiquetas ID3 que dicen la hora. Si el trozo es
/// de otro tipo, `None`.
fn frames(part: &[u8]) -> Option<usize> {
    let mut at = 0;
    while part.get(at..at + 3)? == b"ID3" {
        let tag = part.get(at..at + 10)?;
        // El tamaño usa siete bits de cada byte; puede haber otros 10 bytes al final.
        let size = tag[6..].iter().fold(0, |size, byte| (size << 7) | usize::from(byte & 0x7f));
        at += 10 + size + if tag[5] & 0x10 != 0 { 10 } else { 0 };
    }
    matches!(part.get(at..at + 2)?, [0xff, b] if b & 0xf6 == 0xf0).then_some(at)
}

impl Seek for Joined {
    fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Joined {
    fn is_seekable(&self) -> bool {
        false
    }

    fn byte_len(&self) -> Option<u64> {
        None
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
    fn the_audio_of_a_part_is_behind_its_tags() {
        let tag = |flags, size: u8| [b"ID3\x04\0".as_slice(), &[flags, 0, 0, 1, size]].concat();
        let audio = [0xff, 0xf1, 0x50];
        assert_eq!(frames(&audio), Some(0));
        assert_eq!(frames(&[tag(0, 2), vec![0; 130], audio.into()].concat()), Some(140));
        assert_eq!(frames(&[tag(0x10, 2), vec![0; 140], tag(0, 0), vec![0; 128], audio.into()].concat()), Some(288));
        // Vídeo, un trozo vacío y otro a medias.
        for part in [&[0x47, 0x40, 0, 0x10][..], &[], &tag(0, 2)] {
            assert_eq!(frames(part), None);
        }
    }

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
