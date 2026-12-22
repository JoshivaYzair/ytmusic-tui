//! Datos de música que comparten las listas, la cola y el reproductor.
//!
//! Las canciones se pasan como `Arc`: una lista y la cola apuntan a la misma, sin copiarla.

use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub struct Track {
    pub id: Box<str>,
    pub title: Box<str>,
    pub artist: Box<str>,
    pub album: Box<str>,
    pub duration: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionKind {
    Album,
    Artist,
    Playlist,
}

impl CollectionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Album => "Álbum",
            Self::Artist => "Artista",
            Self::Playlist => "Playlist",
        }
    }
}

/// Un álbum, un artista o una playlist, sin sus canciones: se piden al abrirlo.
#[derive(Debug, PartialEq, Eq)]
pub struct Collection {
    pub kind: CollectionKind,
    pub id: Box<str>,
    pub title: Box<str>,
    pub detail: Box<str>,
    pub tracks: u32,
}

#[derive(Debug, Clone)]
pub enum Rows {
    Tracks(Vec<Arc<Track>>),
    Collections(Vec<Arc<Collection>>),
}

impl Rows {
    pub fn len(&self) -> usize {
        match self {
            Self::Tracks(v) => v.len(),
            Self::Collections(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `3:07`, `1:02:45`.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
