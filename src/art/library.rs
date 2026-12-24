//! Los archivos que vienen incluidos, para hacer otro a partir de ellos: las animaciones, de la carpeta
//! `animaciones`, y los diseños de la pantalla y del reproductor, de `disenos`.

use super::Kind;

/// La explicación de todo lo que se puede poner, y cómo se llama su archivo.
pub fn guide(kind: Kind) -> (&'static str, &'static str) {
    if kind.is_design() {
        ("guia-disenos.txt", include_str!("../../disenos/guia.txt"))
    } else {
        ("guia-animaciones.txt", include_str!("../../animaciones/guia.txt"))
    }
}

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
    ($($kind:ident $root:literal $folder:literal { $($name:literal $(= $like:literal)?,)* })*) => {
        const ALL: &[Included] = &[$($(Included {
            kind: Kind::$kind,
            name: $name,
            like: files!(@ $($like)?),
            text: include_str!(concat!("../../", $root, "/", $folder, "/", $name, ".txt")),
        },)*)*];
    };
    (@) => { None };
    (@ $like:literal) => { Some($like) };
}

files! {
    Screen "disenos" "pantallas" {
        "clasica" = "classic",
        "dos-columnas" = "columns",
        "tres-columnas" = "wide",
        "portada-grande" = "cover",
        "minima" = "minimal",
        "con-la-letra" = "lyrics",
        "con-menu-arriba" = "nav",
    }
    Player "disenos" "reproductores" {
        "completo" = "full",
        "una-linea" = "compact",
        "tarjeta" = "card",
        "con-botones" = "buttons",
        "centrado" = "center",
        "fino" = "slim",
        "casete" = "cassette",
        "con-la-letra" = "lyrics",
    }
    Transition "animaciones" "transiciones" {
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
    Scene "animaciones" "fondos" {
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
    Loader "animaciones" "cargas" {
        "gato",
        "pelota",
    }
    Bars "animaciones" "barras" {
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
        Kind::Screen => include_str!("../../disenos/nuevas/pantallas.txt"),
        Kind::Player => include_str!("../../disenos/nuevas/reproductores.txt"),
    }
}

/// El texto de uno de los que trae la aplicación, por su nombre en la configuración.
pub fn known(kind: Kind, key: &str) -> Option<&'static str> {
    included(kind).find(|art| art.like == Some(key)).map(|art| art.text)
}
