//! La biblioteca de este PC: me gusta, historial, playlists y lo guardado de YouTube Music.
//!
//! Cada lista es un archivo con una línea JSON por elemento: añadir es escribir una línea al
//! final, sin rehacer el archivo, y una línea dañada no estropea las demás. En memoria solo está
//! lo que se dibuja en cualquier pantalla: qué canciones tienen me gusta y los nombres de las
//! playlists. Lo demás se lee al abrirlo.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::model::{Collection, CollectionKind, Track};
use crate::player::Repeat;

/// Canciones que admite una lista.
pub const MAX_SONGS: usize = 5000;
/// Canciones que muestra el historial.
const MAX_HISTORY: usize = 200;
/// El historial solo crece: al arrancar se recorta si pasa de este tamaño, unas 2500 líneas.
const BIG_HISTORY: u64 = 512 * 1024;

/// Lo que se lee del final del historial para saber qué se escucha ahora: unas 300 canciones.
const RECENT: u64 = 64 * 1024;
/// Lo que cuenta cada canción del historial respecto a la siguiente: hace 23, la mitad.
const FADE: f32 = 0.97;

const LIKED: &str = "liked.jsonl";
const HISTORY: &str = "history.jsonl";
const SAVED: &str = "saved.jsonl";
const QUEUE: &str = "queue.jsonl";
const SESSION: &str = "session.json";

/// Una playlist creada en la aplicación. Sus canciones están en el archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playlist {
    /// El número de su archivo: no cambia aunque cambie el nombre.
    pub id: u32,
    pub name: Box<str>,
}

/// De una canción, solo su identificador.
#[derive(Deserialize)]
struct Id {
    id: Box<str>,
}

/// La primera línea del archivo de una playlist.
#[derive(Serialize, Deserialize)]
struct Header {
    name: Box<str>,
}

/// Por dónde se iba, para seguir ahí al volver a abrir. Las canciones de la cola están en su archivo, que
/// solo se escribe cuando cambian.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// El puesto en la cola de la canción que sonaba.
    pub at: usize,
    /// Los milisegundos que llevaba; `None` si no sonaba ninguna.
    pub played: Option<u64>,
    pub volume: u8,
    pub shuffled: bool,
    pub repeat: Repeat,
}

/// La primera línea del archivo de la cola: en qué orden suenan sus canciones, si no es el suyo.
#[derive(Serialize, Deserialize)]
struct Order {
    order: Vec<u32>,
}

#[derive(Default)]
pub struct Library {
    /// `None`: no hay dónde guardar.
    dir: Option<PathBuf>,
    liked: HashSet<Box<str>>,
    playlists: Vec<Playlist>,
    /// La última canción apuntada en el historial.
    last: Box<str>,
}

impl Library {
    /// Lo que no se pueda leer se queda vacío: los errores se muestran al guardar.
    pub fn open(dir: Option<PathBuf>) -> Self {
        let mut library = Self { dir, ..Self::default() };
        let Some(dir) = &library.dir else { return library };
        library.liked = lines(&dir.join(LIKED)).unwrap_or_default().into_iter().map(|t: Id| t.id).collect();
        let files = fs::read_dir(dir.join("playlists")).into_iter().flatten().flatten();
        let playlist = |path: PathBuf| {
            let id = path.file_name()?.to_str()?.strip_suffix(".jsonl")?.parse().ok()?;
            let mut line = String::new();
            BufReader::with_capacity(512, File::open(path).ok()?).read_line(&mut line).ok()?;
            Some(Playlist { id, name: serde_json::from_str::<Header>(&line).ok()?.name })
        };
        library.playlists = files.filter_map(|f| playlist(f.path())).collect();
        library.playlists.sort_unstable_by_key(|p| p.id);
        let history = dir.join(HISTORY);
        if fs::metadata(&history).is_ok_and(|m| m.len() > BIG_HISTORY) {
            let mut songs = library.history();
            songs.reverse();
            let _ = write(&history, &songs);
        }
        library
    }

    fn dir(&self) -> io::Result<&Path> {
        self.dir.as_deref().ok_or_else(|| io::Error::other("no se encuentra la carpeta de configuración"))
    }

    fn file(&self, playlist: u32) -> io::Result<PathBuf> {
        Ok(self.dir()?.join("playlists").join(format!("{playlist}.jsonl")))
    }

    pub fn is_liked(&self, id: &str) -> bool {
        self.liked.contains(id)
    }

    /// La última marcada, la primera.
    pub fn liked(&self) -> io::Result<Vec<Arc<Track>>> {
        let mut songs = read(&self.dir()?.join(LIKED))?;
        songs.reverse();
        Ok(songs)
    }

    /// Marca una canción o le quita la marca. En memoria cambia aunque no se pueda guardar.
    pub fn like(&mut self, track: &Track, on: bool) -> io::Result<()> {
        if on {
            if self.liked.len() >= MAX_SONGS {
                return Err(full());
            }
            self.liked.insert(track.id.clone());
            append(&self.dir()?.join(LIKED), track)
        } else {
            self.liked.remove(&track.id);
            let path = self.dir()?.join(LIKED);
            let mut songs: Vec<Arc<Track>> = read(&path)?;
            songs.retain(|t| t.id != track.id);
            write(&path, &songs)
        }
    }

    /// Apunta en el historial una canción que empieza.
    pub fn played(&mut self, track: &Track) -> io::Result<()> {
        if self.last == track.id {
            return Ok(());
        }
        self.last = track.id.clone();
        append(&self.dir()?.join(HISTORY), track)
    }

    /// La canción que ya se apuntó la última vez y sigue siendo la actual.
    pub fn resumed(&mut self, track: &Track) {
        self.last = track.id.clone();
    }

    /// Si hay dónde guardar.
    pub fn is_saved(&self) -> bool {
        self.dir.is_some()
    }

    pub fn keep_queue(&self, songs: &[Arc<Track>], order: &[u32]) -> io::Result<()> {
        let order = json(&Order { order: order.into() })?;
        replace(&self.dir()?.join(QUEUE), std::iter::once(Ok(order)).chain(songs.iter().map(|t| json(&**t))))
    }

    pub fn keep_session(&self, session: &Session) -> io::Result<()> {
        replace(&self.dir()?.join(SESSION), std::iter::once(json(session)))
    }

    /// La cola que había, en qué orden sonaba y por dónde iba.
    pub fn session(&self) -> Option<(Vec<Arc<Track>>, Vec<u32>, Session)> {
        let dir = self.dir().ok()?;
        let session = serde_json::from_slice(&fs::read(dir.join(SESSION)).ok()?).ok()?;
        let path = dir.join(QUEUE);
        let mut first = String::new();
        // Puede no haber habido ninguna cola.
        let _ = File::open(&path).and_then(|file| BufReader::new(file).read_line(&mut first));
        let order = serde_json::from_str(&first).map_or(Vec::new(), |header: Order| header.order);
        Some((read(&path).unwrap_or_default(), order, session))
    }

    /// Borra lo que se guardó de la última vez, si se había guardado.
    pub fn forget_session(&self) {
        if let Ok(dir) = self.dir() {
            let _ = fs::remove_file(dir.join(SESSION));
            let _ = fs::remove_file(dir.join(QUEUE));
        }
    }

    /// Lo último que ha sonado, sin repetir canciones.
    pub fn history(&self) -> Vec<Arc<Track>> {
        let songs: Vec<Arc<Track>> = self.dir().and_then(|d| read(&d.join(HISTORY))).unwrap_or_default();
        let mut seen = HashSet::new();
        songs.iter().rev().filter(|t| seen.insert(&*t.id)).take(MAX_HISTORY).cloned().collect()
    }

    /// Las canciones que más dicen de lo que se escucha ahora, `max` como mucho y de artistas
    /// distintos: las que más suenan, contando más las últimas y las que tienen me gusta.
    pub fn favorites(&self, max: usize) -> Vec<Arc<Track>> {
        let songs: Vec<Track> = self.dir().and_then(|d| tail(&d.join(HISTORY), RECENT)).unwrap_or_default();
        let mut all: Vec<(f32, Track)> = Vec::new();
        let mut weight = 1.0;
        for song in songs.into_iter().rev() {
            let points = if self.is_liked(&song.id) { 1.5 * weight } else { weight };
            match all.iter_mut().find(|(_, other)| other.id == song.id) {
                Some((sum, _)) => *sum += points,
                None => all.push((points, song)),
            }
            weight *= FADE;
        }
        // Con los mismos puntos, la última que ha sonado.
        all.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        let mut artists = HashSet::new();
        all.retain(|(_, song)| artists.insert(song.artist.clone()));
        all.into_iter().take(max).map(|(_, song)| Arc::new(song)).collect()
    }

    pub fn playlists(&self) -> &[Playlist] {
        &self.playlists
    }

    pub fn playlist(&self, id: u32) -> Option<&Playlist> {
        self.playlists.iter().find(|p| p.id == id)
    }

    pub fn songs(&self, playlist: u32) -> io::Result<Vec<Arc<Track>>> {
        read(&self.file(playlist)?)
    }

    pub fn create(&mut self, name: &str) -> io::Result<u32> {
        let mut id = self.playlists.last().map_or(1, |p| p.id + 1);
        // Un archivo que no se entiende puede ser una playlist dañada: no se pisa.
        while self.file(id)?.exists() {
            id += 1;
        }
        self.write_playlist(id, name, &[])?;
        self.playlists.push(Playlist { id, name: name.into() });
        Ok(id)
    }

    pub fn rename(&mut self, id: u32, name: &str) -> io::Result<()> {
        self.write_playlist(id, name, &self.songs(id)?)?;
        if let Some(playlist) = self.playlists.iter_mut().find(|p| p.id == id) {
            playlist.name = name.into();
        }
        Ok(())
    }

    pub fn delete(&mut self, id: u32) -> io::Result<()> {
        fs::remove_file(self.file(id)?)?;
        self.playlists.retain(|p| p.id != id);
        Ok(())
    }

    /// Añade una canción al final. Devuelve `false` si ya estaba.
    pub fn add(&self, id: u32, track: &Track) -> io::Result<bool> {
        let songs = self.songs(id)?;
        if songs.iter().any(|t| t.id == track.id) {
            return Ok(false);
        }
        if songs.len() >= MAX_SONGS {
            return Err(full());
        }
        append(&self.file(id)?, track).map(|()| true)
    }

    /// Añade varias al final, sin repetir las que ya estén ni pasar de las que caben. Devuelve cuántas.
    pub fn add_all(&self, id: u32, tracks: &[Arc<Track>]) -> io::Result<usize> {
        let mut songs = self.songs(id)?;
        let before = songs.len();
        let mut seen: HashSet<Box<str>> = songs.iter().map(|t| t.id.clone()).collect();
        let new = tracks.iter().filter(|t| seen.insert(t.id.clone()));
        songs.extend(new.take(MAX_SONGS.saturating_sub(before)).cloned());
        let added = songs.len() - before;
        if added > 0 {
            let name = self.playlist(id).map_or("", |p| &p.name);
            self.write_playlist(id, name, &songs)?;
        }
        Ok(added)
    }

    pub fn remove(&self, id: u32, track: &Track) -> io::Result<()> {
        let mut songs = self.songs(id)?;
        songs.retain(|t| t.id != track.id);
        let name = self.playlist(id).map_or("", |p| &p.name);
        self.write_playlist(id, name, &songs)
    }

    fn write_playlist(&self, id: u32, name: &str, songs: &[Arc<Track>]) -> io::Result<()> {
        let path = self.file(id)?;
        let header = json(&Header { name: name.into() })?;
        replace(&path, std::iter::once(Ok(header)).chain(songs.iter().map(|t| json(&**t))))
    }

    /// Álbumes, artistas y playlists guardados, el último primero.
    pub fn saved(&self) -> Vec<Arc<Collection>> {
        let mut all: Vec<_> = self.dir().and_then(|d| read(&d.join(SAVED))).unwrap_or_default();
        all.reverse();
        all
    }

    pub fn saved_of(&self, kind: CollectionKind) -> Vec<Arc<Collection>> {
        let mut all = self.saved();
        all.retain(|c| c.kind == kind);
        all
    }

    /// Guarda algo o, si ya lo estaba, lo quita. Devuelve si queda guardado.
    pub fn toggle_saved(&self, collection: &Collection) -> io::Result<bool> {
        let path = self.dir()?.join(SAVED);
        let mut all = self.saved();
        let before = all.len();
        all.retain(|c| c.id != collection.id);
        if all.len() == before {
            return append(&path, collection).map(|()| true);
        }
        all.reverse();
        write(&path, &all).map(|()| false)
    }
}

fn full() -> io::Error {
    io::Error::other(format!("la lista está llena ({MAX_SONGS} canciones)"))
}

fn json(value: &impl Serialize) -> io::Result<String> {
    Ok(serde_json::to_string(value)?)
}

fn read<T: DeserializeOwned>(path: &Path) -> io::Result<Vec<Arc<T>>> {
    Ok(lines(path)?.into_iter().map(Arc::new).collect())
}

/// Las líneas que se entienden; la cabecera de una playlist no es una canción y se salta. Si el
/// archivo no existe, ninguna.
fn lines<T: DeserializeOwned>(path: &Path) -> io::Result<Vec<T>> {
    tail(path, u64::MAX)
}

/// Las líneas que hay en los últimos `max` bytes; la primera, si está a medias, no se entiende.
fn tail<T: DeserializeOwned>(path: &Path, max: u64) -> io::Result<Vec<T>> {
    let mut file = match File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        file => file?,
    };
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(max)))?;
    let mut text = Vec::with_capacity(size.min(max) as usize);
    file.read_to_end(&mut text)?;
    Ok(text.split(|b| *b == b'\n').filter_map(|line| serde_json::from_slice(line).ok()).collect())
}

/// El salto de línea va delante: si la última línea quedó a medias, no estropea la nueva.
fn append(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let line = format!("\n{}", json(value)?);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    OpenOptions::new().create(true).append(true).open(path)?.write_all(line.as_bytes())
}

fn write<T: Serialize>(path: &Path, values: &[Arc<T>]) -> io::Result<()> {
    replace(path, values.iter().map(|v| json(&**v)))
}

/// Escribe el archivo entero aparte y lo cambia de golpe: un corte no deja uno a medias.
fn replace(path: &Path, lines: impl Iterator<Item = io::Result<String>>) -> io::Result<()> {
    let text = lines.collect::<io::Result<Vec<_>>>()?.join("\n");
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = path.with_extension("tmp");
    fs::write(&new, text)?;
    fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Una carpeta que se borra al acabar la prueba.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("ytmusic-tui-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir)
        }

        fn open(&self) -> Library {
            Library::open(Some(self.0.clone()))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn song(id: &str) -> Arc<Track> {
        let duration = Some(Duration::from_secs(61));
        Arc::new(Track {
            id: id.into(),
            title: format!("«{id}»\n\"").into(),
            artist: "夜".into(),
            album: "".into(),
            duration,
        })
    }

    fn ids<'a>(songs: impl IntoIterator<Item = &'a Arc<Track>>) -> String {
        songs.into_iter().map(|t| &*t.id).collect()
    }

    #[test]
    fn many_songs_at_once_do_not_repeat_or_overflow() {
        let dir = Dir::new("many");
        let mut l = dir.open();
        let id = l.create("a \"b\"").unwrap();
        l.add(id, &song("b")).unwrap();
        assert_eq!(l.add_all(id, &["a", "b", "c", "a"].map(song)).unwrap(), 2);
        assert_eq!(l.add_all(id, &["a", "b"].map(song)).unwrap(), 0);
        let l = dir.open();
        assert_eq!((ids(&l.songs(id).unwrap()), &*l.playlists()[0].name), ("bac".into(), "a \"b\""));
        let many: Vec<_> = (0..MAX_SONGS + 5).map(|n| song(&n.to_string())).collect();
        assert_eq!(l.add_all(id, &many).unwrap(), MAX_SONGS - 3);
        assert_eq!(l.songs(id).unwrap().len(), MAX_SONGS);
    }

    #[test]
    fn likes_survive_a_restart() {
        let dir = Dir::new("likes");
        let mut l = dir.open();
        for id in ["a", "b", "c"] {
            l.like(&song(id), true).unwrap();
        }
        l.like(&song("b"), false).unwrap();
        l.like(&song("d"), true).unwrap();
        let l = dir.open();
        assert_eq!(ids(&l.liked().unwrap()), "dca");
        assert!(l.is_liked("a") && !l.is_liked("b"));
        assert_eq!(l.liked().unwrap()[0], song("d"));
    }

    #[test]
    fn favorites_are_what_sounds_the_most_lately() {
        let dir = Dir::new("favorites");
        let mut l = dir.open();
        assert!(l.favorites(3).is_empty());
        let play = |l: &mut Library, id: &str, artist: &str| {
            let song = Track { artist: artist.into(), ..Arc::into_inner(song(id)).unwrap() };
            l.played(&song).unwrap();
            song
        };
        // Hace mucho sonó dos veces; ahora, una de cada, salvo «c».
        for id in ["v", "a", "v"] {
            play(&mut l, id, "Viejo");
        }
        for n in 0..80 {
            play(&mut l, &format!("relleno {n}"), "Relleno");
        }
        for (id, artist) in [("c", "C"), ("d", "D"), ("c", "C"), ("otra de C", "C"), ("e", "E")] {
            play(&mut l, id, artist);
        }
        assert_eq!(ids(&l.favorites(3)), "ced");
        let liked = play(&mut l, "f", "F");
        l.like(&liked, true).unwrap();
        assert_eq!(ids(&l.favorites(3)), "cfe");
        assert_eq!(l.favorites(100).len(), 6);
    }

    #[test]
    fn playlists_can_be_created_changed_and_deleted() {
        let dir = Dir::new("playlists");
        let mut l = dir.open();
        let (one, two) = (l.create("Uno").unwrap(), l.create("Dos \"2\"").unwrap());
        for id in ["a", "b", "c"] {
            assert!(l.add(two, &song(id)).unwrap());
        }
        assert!(!l.add(two, &song("b")).unwrap());
        l.remove(two, &song("b")).unwrap();
        l.rename(two, "Tres").unwrap();
        let mut l = dir.open();
        assert_eq!(l.playlists().iter().map(|p| (p.id, &*p.name)).collect::<Vec<_>>(), [(one, "Uno"), (two, "Tres")]);
        assert_eq!((ids(&l.songs(one).unwrap()), ids(&l.songs(two).unwrap())), ("".into(), "ac".into()));
        l.delete(one).unwrap();
        assert_eq!(dir.open().playlists(), l.playlists());
        assert_eq!(l.playlists().len(), 1);
        // El número de una borrada no se da a otra mientras quede una posterior.
        assert!(l.create("Cuatro").unwrap() > two);
    }

    #[test]
    fn the_history_keeps_the_last_time_of_each_song() {
        let dir = Dir::new("history");
        let mut l = dir.open();
        for id in ["a", "b", "b", "c", "a"] {
            l.played(&song(id)).unwrap();
        }
        assert_eq!(ids(&dir.open().history()), "acb");
        // Al crecer demasiado se recorta en el arranque siguiente.
        let path = dir.0.join(HISTORY);
        let songs: Vec<_> = (0..9000).map(|i| song(&i.to_string())).collect();
        write(&path, &songs).unwrap();
        let before = dir.open().history();
        assert!(fs::metadata(&path).unwrap().len() < BIG_HISTORY / 10);
        assert_eq!((before.len(), &*before[0].id), (MAX_HISTORY, "8999"));
        assert_eq!(dir.open().history(), before);
    }

    #[test]
    fn the_queue_and_its_place_survive_a_restart() {
        let dir = Dir::new("session");
        let l = dir.open();
        assert_eq!(l.session(), None);
        let songs: Vec<_> = ["a", "b", "c"].map(song).into();
        let session = Session { at: 2, played: Some(61_250), volume: 40, shuffled: true, repeat: Repeat::All };
        l.keep_queue(&songs, &[2, 0, 1]).unwrap();
        assert_eq!(l.session(), None);
        l.keep_session(&session).unwrap();
        assert_eq!(dir.open().session(), Some((songs.clone(), vec![2, 0, 1], session.clone())));
        // Con un archivo dañado se pierde lo que falta, no el resto.
        let whole = fs::read_to_string(dir.0.join(QUEUE)).unwrap();
        fs::write(dir.0.join(QUEUE), whole.replacen("order", "orden", 1)).unwrap();
        assert_eq!(l.session(), Some((songs, vec![], session)));
        fs::write(dir.0.join(SESSION), "{\"at\":").unwrap();
        assert_eq!(l.session(), None);
        l.forget_session();
        assert!(!dir.0.join(QUEUE).exists() && !dir.0.join(SESSION).exists());
        assert!(Library::open(None).session().is_none());
    }

    #[test]
    fn saving_twice_takes_it_out() {
        let dir = Dir::new("saved");
        let l = dir.open();
        let item = |kind, id: &str| Collection { kind, id: id.into(), title: "T".into(), detail: "D".into() };
        assert!(l.toggle_saved(&item(CollectionKind::Album, "1")).unwrap());
        assert!(l.toggle_saved(&item(CollectionKind::Artist, "2")).unwrap());
        assert!(l.toggle_saved(&item(CollectionKind::Album, "3")).unwrap());
        assert!(!l.toggle_saved(&item(CollectionKind::Album, "1")).unwrap());
        assert_eq!(dir.open().saved_of(CollectionKind::Album), [Arc::new(item(CollectionKind::Album, "3"))]);
        assert_eq!(l.saved().len(), 2);
    }

    #[test]
    fn a_damaged_line_only_loses_itself() {
        let dir = Dir::new("damaged");
        let mut l = dir.open();
        l.like(&song("a"), true).unwrap();
        let path = dir.0.join(LIKED);
        let whole = fs::read(&path).unwrap();
        fs::write(&path, [&whole[..], b"\n{\"id\":\"b\",\"ti\xff"].concat()).unwrap();
        l.like(&song("c"), true).unwrap();
        assert_eq!(ids(&dir.open().liked().unwrap()), "ca");
        // Una playlist que no se entiende no se muestra, pero tampoco se pierde.
        l.create("Uno").unwrap();
        let path = l.file(2).unwrap();
        fs::write(&path, "{\"na").unwrap();
        let mut l = dir.open();
        assert_eq!((l.playlists().len(), l.create("Dos").unwrap()), (1, 3));
        assert_eq!(fs::read(path).unwrap(), b"{\"na");
    }

    #[test]
    fn without_a_folder_likes_still_work_and_say_so() {
        let mut l = Library::open(None);
        assert!(l.like(&song("a"), true).is_err() && l.is_liked("a"));
        assert!(l.create("x").is_err() && l.playlists().is_empty());
        assert!(l.liked().is_err() && l.history().is_empty() && l.saved().is_empty());
    }
}
