//! Datos de música que comparten las listas, la cola y el reproductor.
//!
//! Las canciones se pasan como `Arc`: una lista y la cola apuntan a la misma, sin copiarla.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Track {
    pub id: Box<str>,
    pub title: Box<str>,
    pub artist: Box<str>,
    pub album: Box<str>,
    /// Algunas páginas (inicio, artistas) no la dan.
    #[serde(rename = "seconds", serialize_with = "to_seconds", deserialize_with = "from_seconds")]
    pub duration: Option<Duration>,
}

fn to_seconds<S: Serializer>(duration: &Option<Duration>, s: S) -> Result<S::Ok, S::Error> {
    duration.map(|d| d.as_secs()).serialize(s)
}

fn from_seconds<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Duration>, D::Error> {
    Ok(Option::deserialize(d)?.map(Duration::from_secs))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CollectionKind {
    Album,
    Artist,
    Playlist,
    /// Una playlist creada en la aplicación; su identificador es un número.
    Own,
    /// Una playlist de la cuenta conectada, que se puede cambiar.
    Mine,
}

impl CollectionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Album => "Álbum",
            Self::Artist => "Artista",
            Self::Playlist | Self::Own | Self::Mine => "Playlist",
        }
    }
}

/// Un álbum, un artista o una playlist, sin su contenido: se pide al abrirlo.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collection {
    pub kind: CollectionKind,
    pub id: Box<str>,
    pub title: Box<str>,
    pub detail: Box<str>,
}

/// Una fila de una lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// Título de un grupo: se ve, pero no se selecciona.
    Heading(Box<str>),
    Track(Arc<Track>),
    Collection(Arc<Collection>),
    /// Una fila que hace algo en vez de mostrar música.
    Menu(Menu),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// Donde está la lista en la que aparece: en este PC o en la cuenta.
    NewPlaylist,
    /// Una playlist con lo que haya en unos enlaces.
    Links,
    Connect,
    Disconnect,
    MyPlaylists,
    MySubscriptions,
}

impl Menu {
    pub fn label(self) -> &'static str {
        match self {
            Self::NewPlaylist => "+ Nueva playlist",
            Self::Links => "+ Playlist con enlaces",
            Self::Connect => "+ Conectar tu cuenta de YouTube",
            Self::Disconnect => "Desconectar la cuenta",
            Self::MyPlaylists => "Playlists de tu cuenta",
            Self::MySubscriptions => "Suscripciones",
        }
    }
}

/// `3:07`, `1:02:45`.
pub fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}
