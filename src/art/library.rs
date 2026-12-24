//! Las animaciones escritas que vienen incluidas: ejemplos, y las que ya estaban contadas con fórmulas, para
//! hacer otra a partir de ellas. Son los archivos de la carpeta `animaciones`.

use super::Kind;

/// La explicación de todo lo que se puede poner.
pub const GUIDE: &str = include_str!("../../animaciones/guia.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Included {
    pub kind: Kind,
    /// El nombre de su archivo.
    pub name: &'static str,
    /// Cómo se llama en la configuración la misma animación, si ya la trae la aplicación.
    pub like: Option<&'static str>,
    pub text: &'static str,
}

macro_rules! files {
    ($($kind:ident $folder:literal { $($name:literal $(= $like:literal)?,)* })*) => {
        const ALL: &[Included] = &[$($(Included {
            kind: Kind::$kind,
            name: $name,
            like: files!(@ $($like)?),
            text: include_str!(concat!("../../animaciones/", $folder, "/", $name, ".txt")),
        },)*)*];
    };
    (@) => { None };
    (@ $like:literal) => { Some($like) };
}

files! {
    Transition "transiciones" {
        "barrido" = "wipe",
        "cortina" = "curtain",
        "persiana" = "blinds",
        "deslizar" = "slide",
        "subir" = "rise",
        "disolver" = "dissolve",
        "descifrar" = "decode",
        "lluvia-de-codigo" = "rain",
        "interferencia" = "glitch",
        "circulo" = "iris",
        "fuego" = "fire",
        "maquina-de-escribir" = "type",
        "cohete",
        "cuadros",
        "espiral",
    }
    Scene "fondos" {
        "lluvia-de-codigo" = "matrix",
        "lluvia" = "rain",
        "nieve" = "snow",
        "estrellas" = "stars",
        "viaje-espacial" = "warp",
        "olas" = "waves",
        "fuego" = "fire",
        "plasma" = "plasma",
        "burbujas" = "bubbles",
        "notas" = "notes",
        "ritmo",
        "gato",
    }
    Loader "cargas" {
        "gato",
        "pelota",
    }
    Bars "barras" {
        "barras" = "bars",
        "espejo" = "mirror",
        "segmentos" = "leds",
        "linea" = "line",
        "llamas",
    }
}

pub fn included(kind: Kind) -> impl Iterator<Item = &'static Included> {
    ALL.iter().filter(move |art| art.kind == kind)
}

/// Por donde se empieza una nueva: hace algo, y cuenta lo que se puede cambiar.
pub fn blank(kind: Kind) -> &'static str {
    match kind {
        Kind::Transition => include_str!("../../animaciones/nuevas/transiciones.txt"),
        Kind::Scene => include_str!("../../animaciones/nuevas/fondos.txt"),
        Kind::Loader => include_str!("../../animaciones/nuevas/cargas.txt"),
        Kind::Bars => include_str!("../../animaciones/nuevas/barras.txt"),
    }
}
