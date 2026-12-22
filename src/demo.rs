//! Datos simulados de la Fase 1, solo para ver y probar la interfaz. Nada de esto viene de
//! YouTube Music: canciones y artistas son inventados. La Fase 2 elimina este módulo.

use std::sync::Arc;
use std::time::Duration;

use crate::model::{Collection, CollectionKind, Track};

const TRACKS: &[(&str, &str, &str, u64)] = &[
    ("Luz de medianoche", "Marea Alta", "Costa Norte", 214),
    ("Faro", "Marea Alta", "Costa Norte", 187),
    ("Sal en la ventana", "Marea Alta", "Costa Norte", 246),
    ("Corriente", "Marea Alta", "Costa Norte", 201),
    ("Static Garden", "Paper Satellites", "Low Orbit", 233),
    ("Low Orbit", "Paper Satellites", "Low Orbit", 305),
    ("Signal / Noise", "Paper Satellites", "Low Orbit", 178),
    ("Telemetry", "Paper Satellites", "Low Orbit", 262),
    ("Ciudad sin nombre", "Los Andenes", "Última estación", 195),
    ("Última estación", "Los Andenes", "Última estación", 341),
    ("Vagón 9", "Los Andenes", "Última estación", 167),
    ("夜の電車", "青いノート", "雨の街", 254),
    ("雨の街", "青いノート", "雨の街", 298),
    ("Copper Wire", "Nora Vale", "Workshop Tapes", 142),
    ("Workshop, Take 4", "Nora Vale", "Workshop Tapes", 389),
    (
        "A Very Long Song Title That Keeps Going Well Past the Edge of Any Reasonable Column",
        "Nora Vale",
        "Workshop Tapes",
        226,
    ),
    ("Polvo de tiza", "Trío Cardinal", "Sala 2", 273),
    ("Cuatro vientos", "Trío Cardinal", "Sala 2", 412),
    ("Sesión completa en directo", "Trío Cardinal", "Sala 2", 3765),
    ("Lima y neón", "DJ Obrador", "Lima y neón", 208),
    ("Persianas", "DJ Obrador", "Lima y neón", 219),
    ("Terraza", "DJ Obrador", "Lima y neón", 236),
];

const PLAYLISTS: &[(&str, &[usize])] = &[
    ("Para concentrarse", &[4, 5, 7, 11, 12, 14]),
    ("Viaje en tren", &[8, 9, 10, 11, 0, 3]),
    ("Domingo", &[13, 16, 17, 1, 2]),
    ("Fiesta en la azotea", &[19, 20, 21, 6, 0]),
];

pub struct Catalog {
    pub tracks: Vec<Arc<Track>>,
    pub albums: Vec<Arc<Collection>>,
    pub artists: Vec<Arc<Collection>>,
    pub playlists: Vec<Arc<Collection>>,
}

#[derive(Default)]
pub struct Found {
    pub tracks: Vec<Arc<Track>>,
    pub albums: Vec<Arc<Collection>>,
    pub artists: Vec<Arc<Collection>>,
    pub playlists: Vec<Arc<Collection>>,
}

impl Default for Catalog {
    fn default() -> Self {
        let mut albums: Vec<(&str, &str, u32)> = Vec::new();
        let mut artists: Vec<(&str, u32)> = Vec::new();
        for (_, artist, album, _) in TRACKS {
            match albums.iter_mut().find(|a| a.0 == *album) {
                Some(a) => a.2 += 1,
                None => albums.push((album, artist, 1)),
            }
            match artists.iter_mut().find(|a| a.0 == *artist) {
                Some(a) => a.1 += 1,
                None => artists.push((artist, 1)),
            }
        }
        let collection = |kind, title: &str, detail: &str, tracks| {
            Arc::new(Collection { kind, id: title.into(), title: title.into(), detail: detail.into(), tracks })
        };
        Self {
            tracks: TRACKS
                .iter()
                .enumerate()
                .map(|(i, (title, artist, album, secs))| {
                    Arc::new(Track {
                        id: format!("demo-{i}").into(),
                        title: (*title).into(),
                        artist: (*artist).into(),
                        album: (*album).into(),
                        duration: Duration::from_secs(*secs),
                    })
                })
                .collect(),
            albums: albums.iter().map(|(t, a, n)| collection(CollectionKind::Album, t, a, *n)).collect(),
            artists: artists.iter().map(|(t, n)| collection(CollectionKind::Artist, t, "", *n)).collect(),
            playlists: PLAYLISTS
                .iter()
                .map(|(t, l)| collection(CollectionKind::Playlist, t, "Datos simulados", l.len() as u32))
                .collect(),
        }
    }
}

impl Catalog {
    pub fn open(&self, c: &Collection) -> Vec<Arc<Track>> {
        let by = |f: fn(&Track) -> &str| self.tracks.iter().filter(|t| *f(t) == *c.title).cloned().collect();
        match c.kind {
            CollectionKind::Album => by(|t| &t.album),
            CollectionKind::Artist => by(|t| &t.artist),
            CollectionKind::Playlist => PLAYLISTS
                .iter()
                .find(|(t, _)| *t == &*c.title)
                .map(|(_, l)| l.iter().map(|&i| self.tracks[i].clone()).collect())
                .unwrap_or_default(),
        }
    }

    pub fn search(&self, query: &str) -> Found {
        let query = query.to_lowercase();
        let has = |text: &str| text.to_lowercase().contains(&query);
        let named =
            |list: &[Arc<Collection>]| list.iter().filter(|c| has(&c.title) || has(&c.detail)).cloned().collect();
        Found {
            tracks: self.tracks.iter().filter(|t| has(&t.title) || has(&t.artist) || has(&t.album)).cloned().collect(),
            albums: named(&self.albums),
            artists: named(&self.artists),
            playlists: self.playlists.iter().filter(|c| has(&c.title)).cloned().collect(),
        }
    }
}
