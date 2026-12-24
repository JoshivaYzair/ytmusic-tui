//! Las imágenes que se ven, la portada y el fondo, se preparan en un hilo que solo existe si hacen
//! falta. De cada una solo queda en memoria lo que ocupa en pantalla.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Duration;
use std::{fs, mem};

use crate::image::{Picture, Tone, open};
use crate::sixel::{CellSize, Sharp};
use crate::youtube::Client;

/// Lo que puede ocupar un fondo animado. Si no cabe entero, se salta fotogramas.
const MAX_FILM: usize = if cfg!(test) { 64 * 1024 } else { 16 * 1024 * 1024 };
/// Archivo más grande que se abre.
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// Una imagen, y para qué hueco de la pantalla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wanted {
    pub source: Source,
    pub width: u16,
    pub height: u16,
    /// Lo que mide una celda, si la imagen se quiere con sus puntos y no con caracteres.
    pub cell: Option<CellSize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// La portada de una canción.
    Cover(Box<str>),
    /// Las de las canciones de una lista, por orden. Cada una llega por su lado.
    List(Vec<Box<str>>),
    /// Un archivo, apagado para que se lea lo que lleva encima, con tantos fotogramas por segundo
    /// como mucho.
    File { path: PathBuf, tone: Tone, fps: u32 },
    /// Una muestra de un archivo: solo su primera imagen, como es.
    Sample(PathBuf),
}

/// Los fotogramas y lo que dura cada uno; una imagen fija tiene uno.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Film(pub Vec<(Picture, Duration)>);

#[derive(Debug)]
pub struct Reply {
    pub wanted: Wanted,
    pub film: Result<Arc<Film>, String>,
}

/// Tamaños en los que se puede ver a la vez una portada.
const MAX_SIZES: usize = 4;

/// Prepara lo que se le pide hasta que se cierra el canal. De cada clase solo importa lo último.
pub fn serve(client: &Client, jobs: &Receiver<Wanted>, reply: impl Fn(Reply) -> bool) {
    let (mut covers, mut list, mut file, mut sample) = (VecDeque::<Wanted>::new(), VecDeque::new(), None, None);
    let mut last = Cover::default();
    loop {
        let idle = covers.is_empty() && list.is_empty() && file.is_none() && sample.is_none();
        let new = if idle { jobs.recv().ok() } else { None };
        let mut any = new.is_some();
        for job in new.into_iter().chain(jobs.try_iter()) {
            any = true;
            let (width, height, cell) = (job.width, job.height, job.cell);
            match job.source {
                Source::Cover(_) => {
                    covers.retain(|old| old.source == job.source);
                    covers.push_back(job);
                    if covers.len() > MAX_SIZES {
                        covers.pop_front();
                    }
                }
                Source::List(songs) => {
                    let one = |song| Wanted { source: Source::List(vec![song]), width, height, cell };
                    list = songs.into_iter().map(one).collect();
                }
                Source::File { .. } => file = Some(job),
                Source::Sample(_) => sample = Some(job),
            }
        }
        let next = sample.take().or_else(|| covers.pop_front()).or_else(|| list.pop_front()).or_else(|| file.take());
        let Some(wanted) = next else { if any { continue } else { return } };
        let film = match &wanted.source {
            Source::Cover(video) => cover_of(client, video, &wanted, &mut last),
            // Aquí ya es una lista de una.
            Source::List(songs) => cover_of(client, &songs[0], &wanted, &mut last),
            Source::Sample(path) => {
                let mut film = Film::default();
                let opened = read(path).and_then(|file| {
                    open(&file, [0; 3], |image, _| {
                        film.0
                            .push((Picture::sharp(image, wanted.width, wanted.height, wanted.cell, 0), Duration::ZERO));
                        false
                    })
                });
                opened.map(|()| film)
            }
            Source::File { path, tone, fps } => {
                let period = Duration::from_secs(1) / (*fps).max(1);
                // Una animación larga tarda en prepararse: mientras, se ve su primera imagen.
                let first = |picture| {
                    let film = Ok(Arc::new(Film(vec![(picture, Duration::ZERO)])));
                    reply(Reply { wanted: wanted.clone(), film });
                };
                film(path, *tone, period, &wanted, first)
            }
        };
        if !reply(Reply { wanted, film: film.map(Arc::new) }) {
            return;
        }
    }
}

/// La última portada que se ha bajado, por si solo cambia de tamaño.
#[derive(Default)]
struct Cover {
    video: Box<str>,
    large: bool,
    file: Vec<u8>,
}

fn cover_of(client: &Client, video: &str, wanted: &Wanted, last: &mut Cover) -> Result<Film, String> {
    let Wanted { source, width, height, cell } = wanted;
    // La pequeña tiene 180 puntos de alto. Con caracteres, cada celda enseña dos.
    let large = height * cell.map_or(2, |(_, tall)| tall) > 180;
    if *last.video != *video || large && !last.large {
        let file = client.cover(video, large).map_err(|e| e.to_string())?;
        *last = Cover { video: video.into(), large, file };
    }
    let mut film = Film::default();
    // En una lista van una debajo de otra.
    let margin = if let (Source::List(_), Some((_, tall))) = (source, cell) { tall / 10 } else { 0 };
    open(&last.file, [0; 3], |image, _| {
        film.0.push((Picture::sharp(image, *width, *height, *cell, margin), Duration::ZERO));
        false
    })?;
    Ok(film)
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    let size = fs::metadata(path).map_err(|_| "no se encuentra el archivo")?.len();
    if size > MAX_FILE {
        return Err("el archivo es demasiado grande".into());
    }
    fs::read(path).map_err(|e| e.to_string())
}

fn film(path: &Path, tone: Tone, period: Duration, wanted: &Wanted, first: impl Fn(Picture)) -> Result<Film, String> {
    let file = read(path)?;
    let (width, height) = (wanted.width, wanted.height);
    let room = MAX_FILM / Picture::size(usize::from(width) * usize::from(height)).max(1);
    let mut all: Vec<(Picture, Duration)> = Vec::new();
    let mut period = period;
    // Lo que falta para que toque guardar otro fotograma.
    let mut skip = Duration::ZERO;
    open(&file, tone.base, |image, time| {
        if skip.is_zero() || all.is_empty() {
            if all.len() >= room.max(2) {
                // No caben: se queda con uno de cada dos y sigue a la mitad de velocidad.
                period *= 2;
                let mut old = mem::take(&mut all).into_iter();
                while let Some((picture, time)) = old.next() {
                    let next = old.next().map_or(Duration::ZERO, |(_, time)| time);
                    all.push((picture, time + next));
                }
            }
            if all.len() == 1 {
                first(all[0].0.clone());
            }
            // Las que se mueven duran algo. Con sus puntos serían demasiado para la terminal.
            let still = time.is_zero();
            let mut picture = Picture::new(image, width, height, tone, !still);
            picture.sharp =
                wanted.cell.filter(|_| still).map(|cell| Arc::new(Sharp::new(image, width, height, cell, 0, tone)));
            all.push((picture, time));
            skip = period.saturating_sub(time);
        } else if let Some((_, shown)) = all.last_mut() {
            *shown += time;
            skip = skip.saturating_sub(time);
        }
        true
    })?;
    Ok(Film(all))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    use super::*;

    /// Un GIF de `frames` fotogramas de 20 ms, cada uno de un gris distinto.
    fn animation(frames: u8) -> Vec<u8> {
        let mut out = Vec::new();
        let grays: Vec<u8> = (0..64).flat_map(|n| [n * 4; 3]).collect();
        let mut encoder = gif::Encoder::new(&mut out, 4, 4, &grays).unwrap();
        for n in 0..frames {
            let frame = gif::Frame { width: 4, height: 4, delay: 2, buffer: vec![n; 16].into(), ..Default::default() };
            encoder.write_frame(&frame).unwrap();
        }
        drop(encoder);
        out
    }

    #[test]
    fn only_the_last_of_each_kind_is_prepared() {
        let folder = std::env::temp_dir().join(format!("ytmusic-tui-pictures-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("a.gif"), animation(50)).unwrap();
        let wanted = |name: &str, fps| Wanted {
            source: Source::File { path: folder.join(name), tone: Tone::FULL, fps },
            width: 10,
            height: 5,
            cell: None,
        };
        let (tx, rx) = mpsc::channel();
        for job in [wanted("no.gif", 10), wanted("a.gif", 50), wanted("a.gif", 10)] {
            tx.send(job).unwrap();
        }
        drop(tx);
        let seen = RefCell::new(Vec::new());
        serve(&Client::default(), &rx, |reply| {
            seen.borrow_mut().push(reply);
            true
        });
        let seen = seen.into_inner();
        // Primero la imagen sola, y luego la animación con los fotogramas que se piden.
        let films: Vec<&Film> = seen.iter().map(|reply| &**reply.film.as_ref().unwrap()).collect();
        assert!(seen.iter().all(|reply| reply.wanted == wanted("a.gif", 10)));
        assert_eq!(films.iter().map(|film| film.0.len()).collect::<Vec<_>>(), [1, 10]);
        assert_eq!(films[0].0[0].0, films[1].0[0].0);
        assert!(films[1].0.iter().all(|(_, time)| *time == Duration::from_millis(100)));

        // La más grande que cabe no pasa del límite, y dura lo mismo.
        let (path, big) = (folder.join("a.gif"), Wanted { width: 40, height: 20, ..wanted("a.gif", 50) });
        let all = film(&path, Tone::FULL, Duration::from_millis(20), &big, |_| {}).unwrap().0;
        let size: usize = all.iter().map(|_| Picture::size(800)).sum();
        assert!(all.len() > 1 && size <= MAX_FILM, "{} fotogramas, {size} bytes", all.len());
        assert_eq!(all.iter().map(|(_, time)| *time).sum::<Duration>(), Duration::from_secs(1));
        let no = film(&folder.join("no.gif"), Tone::FULL, Duration::ZERO, &big, |_| {});
        assert_eq!(no, Err("no se encuentra el archivo".into()));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_cover_is_asked_for_once() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::at(&format!("http://{}/", listener.local_addr().unwrap()));
        let server = std::thread::spawn(move || {
            let answer = |status: &str, body: &[u8]| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut head = [0; 1024];
                let len = stream.read(&mut head).unwrap();
                let size = body.len();
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n").unwrap();
                stream.write_all(body).unwrap();
                String::from_utf8_lossy(&head[..len]).split(' ').nth(1).unwrap().to_owned()
            };
            let (yes, no) = ("200 OK", "404 Not Found");
            [(yes, 3), (no, 0), (no, 0), (yes, 3), (yes, 3)].map(|(status, frames)| answer(status, &animation(frames)))
        });
        let mut last = Default::default();
        let mut ask = |video: &str, width, cell| {
            let wanted = Wanted { source: Source::Cover(video.into()), width, height: 10, cell };
            cover_of(&client, video, &wanted, &mut last)
        };
        for width in [4, 6] {
            let cover = ask("abc", width, None).unwrap();
            assert_eq!((cover.0.len(), cover.0[0].0.width), (1, width));
        }
        assert!(ask("def", 4, None).is_err());
        // Donde se ven más puntos, la grande; si no la hay, la otra. Luego sirve para todos los tamaños.
        for cell in [Some((10, 20)), None, Some((10, 20))] {
            assert_eq!(ask("ghi", 20, cell).unwrap().0[0].0.sharp.is_some(), cell.is_some());
        }
        assert!(ask("jkl", 20, Some((10, 20))).is_ok());
        let asked = ["abc/mq", "def/mq", "ghi/maxres", "ghi/mq", "jkl/maxres"];
        assert_eq!(server.join().unwrap(), asked.map(|name| format!("/vi/{name}default.jpg")));
    }
}
