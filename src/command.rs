//! Las órdenes que se escriben en el buscador: `/play rock r 2`. Aquí solo se leen; lo que hace cada
//! una está en `app::orders`.

use std::time::Duration;

use crate::art;
use crate::keys::Action;
use crate::player::Repeat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Play,
    Pause,
    Next,
    Seek,
    Volume,
    Repeat,
    Shuffle,
    Queue,
    Add,
    Save,
    New,
    /// Canciones por su enlace.
    Links,
    Search,
    Go,
    Theme,
    Background,
    Scene,
    Visualizer,
    Animations,
    /// El taller de las animaciones.
    Studio,
    /// Una animación o una playlist.
    Create,
    Font,
    /// La letra de la canción.
    Lyrics,
    Customize,
    /// Una sección de la pantalla.
    Section,
    Keys,
    Set,
    Account,
    Help,
    /// Lo mismo que su tecla.
    Do(Action),
}

/// Lo que se puede escribir detrás del nombre de una orden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    Nothing,
    /// Sin nada también hace algo.
    Maybe,
    Something,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Order {
    pub kind: Kind,
    pub name: &'static str,
    /// Otras formas de llamarla.
    pub other: &'static [&'static str],
    pub takes: Takes,
    /// Cómo se escribe lo que va detrás.
    pub usage: &'static str,
    pub help: &'static str,
    /// Lo que no cabe en una línea: cada opción y lo que hace.
    pub more: &'static str,
}

macro_rules! orders {
    ($($kind:expr, $name:literal $other:expr, $takes:ident $usage:literal, $help:literal, $more:literal;)*) => {
        /// En el orden en que se enseñan.
        pub const ORDERS: &[Order] = &[$(Order {
            kind: $kind,
            name: $name,
            other: &$other,
            takes: Takes::$takes,
            usage: $usage,
            help: $help,
            more: $more,
        }),*];
    };
}

orders! {
    Kind::Play, "play" ["p", "reproducir", "pon", "tocar"], Maybe "nombre r 2",
        "Pon una playlist, álbum, artista o canción",
        "Detrás del nombre, lo que quieras y en cualquier orden: r en bucle · r1 repite una sola canción · s aleatorio · \
         2 empieza por la segunda · 1:30 desde ese minuto · v40 volumen al 40 % · q al final de la cola. Con album, \
         artista, playlist o cancion delante, busca solo eso.";
    Kind::Pause, "pausa" ["pause", "pausar", "parar", "stop"], Nothing "",
        "Para la música, o la sigue", "";
    Kind::Next, "siguiente" ["next", "sig", "n"], Maybe "2",
        "Pasa a la canción siguiente", "Con un número, salta esas canciones.";
    Kind::Do(Action::Previous), "anterior" ["previous", "prev", "ant"], Nothing "",
        "Vuelve a la canción anterior", "";
    Kind::Seek, "saltar" ["seek", "min", "minuto"], Something "1:30",
        "Va a un punto de la canción", "1:30 va a ese minuto · +20 avanza 20 segundos · -20 los retrocede.";
    Kind::Volume, "volumen" ["volume", "vol", "v"], Something "50",
        "Cambia el volumen", "50 lo pone al 50 % · +10 lo sube · -10 lo baja.";
    Kind::Repeat, "repetir" ["repeat", "r", "bucle", "loop"], Maybe "todo",
        "En bucle: la lista, una canción o nada", "";
    Kind::Shuffle, "aleatorio" ["shuffle", "s", "azar", "mezclar"], Maybe "sí",
        "Mezcla las canciones de la cola", "";
    Kind::Queue, "cola" ["queue", "c"], Maybe "5",
        "Abre la cola", "Con un número, pasa a esa canción.";
    Kind::Add, "agregar" ["add", "a", "encolar", "añadir"], Maybe "nombre",
        "Pon algo al final de la cola", "Se escribe como en /play. Sin nombre, la canción elegida en la lista.";
    Kind::Do(Action::Like), "megusta" ["like", "l", "fav", "favorita"], Nothing "",
        "Marca con ♥ la canción elegida, o la que suena", "";
    Kind::Save, "guardar" ["save", "g"], Maybe "playlist",
        "Guarda la canción en una playlist tuya", "Si no hay ninguna que se llame así, la crea.";
    Kind::New, "nueva" ["new"], Something "nombre",
        "Crea una playlist en este PC", "";
    Kind::Links, "enlaces" ["links", "enlace", "importar"], Maybe "Viaje https://youtu.be/…",
        "Crea una playlist con enlaces de YouTube, o añádelos a una tuya",
        "Pueden ser de canciones, vídeos, álbumes o playlists, y tantos como quieras. Delante, si quieres, el nombre \
         de la playlist.";
    Kind::Search, "buscar" ["search", "b"], Something "texto",
        "Busca en YouTube Music", "Con album, artista o playlist delante, abre esa pestaña de los resultados.";
    Kind::Go, "ir" ["go", "abrir", "open"], Something "sección",
        "Abre una sección, una playlist o lo que tengas guardado", "";
    Kind::Theme, "tema" ["theme", "t"], Maybe "nord",
        "Cambia de tema", "Sin nombre, pasa al siguiente.";
    Kind::Background, "fondo" ["background", "bg", "imagen"], Maybe "gato.gif",
        "Cambia la imagen de fondo", "El nombre de una de tu carpeta fondos, una ruta, o no. Sin nada, abre la galería.";
    Kind::Scene, "dibujo" ["scene", "escena", "ascii"], Something "matrix",
        "Cambia el dibujo que se mueve detrás", "";
    Kind::Visualizer, "visualizador" ["visualizer", "cava", "barras"], Maybe "espejo",
        "Enseña u oculta las barras de sonido", "";
    Kind::Animations, "animaciones" ["animations", "anim"], Maybe "sí",
        "Enciende o apaga las animaciones", "";
    Kind::Studio, "taller" ["studio", "animacion"], Maybe "fondos",
        "Diseña la pantalla, el reproductor y las animaciones, y míralos antes", "";
    Kind::Create, "crear" ["create"], Something "fondo mi lluvia",
        "Crea un diseño o una animación, o una playlist",
        "Primero qué: pantalla, reproductor, transicion, fondo, carga o barras. Después, su nombre. Se abre un archivo que ya hace algo, y cada \
         vez que lo guardas se ve el cambio. Con playlist delante, o sin nada de eso, crea una playlist.";
    Kind::Lyrics, "letra" ["lyrics", "k", "karaoke"], Maybe "+0,5",
        "Enseña la letra de lo que suena, que sigue a la canción",
        "Si no va a la par: +0,5 la adelanta medio segundo · -0,5 la atrasa · 0 la deja como vino. Lo que se \
         resalta: palabra, llenando (la línea se va llenando) o linea.";
    Kind::Font, "fuente" ["font", "tipografia"], Something "Consolas 14",
        "Cambia el tipo de letra y su tamaño, en la ventana propia", "El nombre, el tamaño o los dos.";
    Kind::Do(Action::FullCover), "portada" ["cover", "f"], Nothing "",
        "Enseña en grande la portada de lo que suena", "";
    Kind::Customize, "personalizar" ["customize", "o", "menu"], Maybe "volumen",
        "Abre el menú de colores, disposición y animaciones", "";
    Kind::Keys, "teclas" ["keys", "atajos", "shortcuts"], Nothing "",
        "Cambia las teclas: eliges lo que quieres y pulsas la nueva", "";
    Kind::Section, "seccion" ["section", "sec"], Something "library",
        "Cambia una sección: dónde va, su forma, su fondo, su borde…", "";
    Kind::Set, "poner" ["set", "config"], Something "layout.borders double",
        "Cambia cualquier opción de la configuración", "";
    Kind::Do(Action::QueueRemove), "quitar" ["remove", "d"], Nothing "",
        "Quita lo que está elegido en la lista", "";
    Kind::Do(Action::Rename), "renombrar" ["rename", "e"], Nothing "",
        "Cambia el nombre de tu playlist", "";
    Kind::Account, "cuenta" ["account", "login"], Nothing "",
        "Conecta tu cuenta de YouTube, o abre lo que tiene", "";
    Kind::Help, "ayuda" ["help", "?"], Nothing "",
        "Enseña los atajos de teclado", "";
    Kind::Do(Action::Quit), "salir" ["quit", "q", "exit"], Nothing "",
        "Cierra YouTube Music", "";
}

/// Lo que se ha escrito.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line<'a> {
    /// No es una orden.
    Text(&'a str),
    /// Todavía se está escribiendo su nombre, que puede estar entero.
    Name(&'a str),
    /// Una orden y lo que lleva detrás.
    Order(&'static Order, &'a str),
    Unknown(&'a str),
}

impl<'a> Line<'a> {
    /// Las órdenes empiezan por `/`, y también valen con `:`.
    pub fn read(text: &'a str) -> Self {
        let text = text.trim_start();
        let Some(order) = text.strip_prefix(['/', ':']) else { return Self::Text(text.trim_end()) };
        let Some((name, rest)) = order.split_once(' ') else { return Self::Name(order) };
        find(name).map_or(Self::Unknown(name), |order| Self::Order(order, rest.trim()))
    }
}

/// Si una orden existe; vacía, también vale.
pub fn check(order: &str) -> Result<(), String> {
    match Line::read(order) {
        Line::Name(name) if find(name).is_none() => Err(format!("No hay ninguna orden que se llame /{name}")),
        Line::Unknown(name) => Err(format!("No hay ninguna orden que se llame /{name}")),
        Line::Text(text) if !text.is_empty() => Err(format!("«{text}» no es una orden: empiezan por /")),
        _ => Ok(()),
    }
}

/// La orden que se llama así, entera.
pub fn find(name: &str) -> Option<&'static Order> {
    let name = fold(name);
    ORDERS.iter().find(|order| order.name == name || order.other.iter().any(|other| fold(other) == name))
}

/// Las que empiezan por `part`. La que se llama así va la primera.
pub fn starting(part: &str) -> Vec<&'static Order> {
    let (part, exact) = (fold(part), find(part));
    let starts = |order: &&&Order| {
        order.name.starts_with(&part)
            || order.other.iter().any(|other| other.len() > 1 && fold(other).starts_with(&part))
    };
    // Las que empiezan así por su nombre, antes que las que lo hacen por otro.
    let mut all: Vec<_> = ORDERS.iter().filter(|order| starts(&order) || exact == Some(order)).collect();
    all.sort_by_key(|order| (Some(*order) != exact, !order.name.starts_with(&part)));
    all
}

/// Lo que se pide además del nombre en `/play`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Options {
    pub repeat: Option<Repeat>,
    pub shuffle: bool,
    /// Por qué canción empieza, contando desde 1.
    pub start: Option<usize>,
    pub at: Option<Duration>,
    pub volume: Option<u8>,
    /// Al final de la cola, sin tocar lo que suena.
    pub queue: bool,
}

impl Options {
    /// Añade una opción; `false` si `word` no es ninguna. Se leen desde el final: si una se repite, vale
    /// la última que se ha escrito.
    fn add(&mut self, word: &str) -> bool {
        let mut repeat = |mode| {
            self.repeat.get_or_insert(mode);
        };
        match &*fold(word) {
            "r" | "loop" | "bucle" => repeat(Repeat::All),
            "r1" => repeat(Repeat::One),
            "r0" => repeat(Repeat::Off),
            "s" | "shuffle" | "aleatorio" => self.shuffle = true,
            "q" => self.queue = true,
            word => {
                if let Some(at) = clock(word) {
                    self.at.get_or_insert(at);
                } else if let Some(volume) = word.strip_prefix('v').and_then(|n| n.parse::<u16>().ok()) {
                    self.volume.get_or_insert(volume.min(100) as u8);
                } else {
                    match word.strip_prefix('#').unwrap_or(word).parse() {
                        Ok(n) if n > 0 => self.start.get_or_insert(n),
                        _ => return false,
                    };
                }
            }
        }
        true
    }

    /// Lo que va a pasar, en palabras; vacío si no se pide nada.
    pub fn text(&self) -> String {
        let parts = [
            self.queue.then(|| "a la cola".to_owned()),
            self.start.map(|n| format!("desde la {n}")),
            self.at.map(|at| format!("en {}", crate::model::clock(at))),
            self.repeat.map(|repeat| match repeat {
                Repeat::All => "en bucle".into(),
                Repeat::One => "repitiendo una".into(),
                Repeat::Off => "sin bucle".into(),
            }),
            self.shuffle.then(|| "aleatorio".into()),
            self.volume.map(|volume| format!("volumen {volume} %")),
        ];
        parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// Las formas de entender lo que va detrás de `/play`: un nombre y sus opciones. La primera es toda
/// nombre, y en cada una de las siguientes una palabra más del final es una opción: así, «Mix 2» se
/// puede llamar así. Entre comillas, siempre es nombre.
pub fn ways(rest: &str) -> Vec<(&str, Options)> {
    let rest = rest.trim();
    if let Some((name, options)) = rest.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
        let mut all = Options::default();
        if options.split_whitespace().rev().all(|word| all.add(word)) {
            return vec![(name.trim(), all)];
        }
    }
    let mut all = vec![(rest, Options::default())];
    let mut left = rest;
    let mut options = Options::default();
    while !left.is_empty() {
        let (before, word) = left.rsplit_once(char::is_whitespace).unwrap_or(("", left));
        if !options.add(word) {
            break;
        }
        left = before.trim_end();
        all.push((left, options));
    }
    all
}

/// `1:30` o `1:02:45`.
pub fn clock(text: &str) -> Option<Duration> {
    let parts: Option<Vec<u64>> = text.split(':').map(|part| part.parse().ok().filter(|_| part.len() < 4)).collect();
    let parts = parts.filter(|parts| matches!(parts.len(), 2 | 3) && parts[1..].iter().all(|n| *n < 60))?;
    Some(Duration::from_secs(parts.iter().fold(0, |sum, part| sum * 60 + part)))
}

/// Qué se quiere crear, y cómo se va a llamar. `None`: no es un diseño ni una animación.
pub fn creating(rest: &str) -> (Option<art::Kind>, &str) {
    let (what, name) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let kind = match &*fold(what) {
        "pantalla" | "pantallas" | "screen" => art::Kind::Screen,
        "reproductor" | "reproductores" | "player" => art::Kind::Player,
        "transicion" | "transiciones" | "transition" => art::Kind::Transition,
        "fondo" | "fondos" | "dibujo" | "scene" => art::Kind::Scene,
        "carga" | "cargas" | "cargador" | "loader" => art::Kind::Loader,
        "barra" | "barras" | "visualizador" | "bars" => art::Kind::Bars,
        "playlist" | "lista" if !name.is_empty() => return (None, name.trim()),
        _ => return (None, rest),
    };
    (Some(kind), name.trim())
}

/// Sí o no, como lo escriba cada cual.
pub fn yes(text: &str) -> Option<bool> {
    match &*fold(text) {
        "si" | "on" | "yes" | "true" | "1" => Some(true),
        "no" | "off" | "false" | "0" | "ninguno" | "ninguna" | "nada" => Some(false),
        _ => None,
    }
}

/// En minúsculas y sin acentos, para comparar lo que se escribe con lo que hay.
pub fn fold(text: &str) -> String {
    let plain = |c| match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        '’' => '\'',
        c => c,
    };
    text.chars().flat_map(char::to_lowercase).map(plain).collect()
}

/// Cuánto se parece `name` a lo que se busca, los dos sin acentos: de 0, igual, a 3, que solo lo contiene.
pub fn likeness(name: &str, wanted: &str) -> Option<u8> {
    let word = |at: usize| !name[..at].chars().next_back().is_some_and(char::is_alphanumeric);
    match name.find(wanted) {
        _ if wanted.is_empty() => None,
        Some(0) if name.len() == wanted.len() => Some(0),
        Some(0) => Some(1),
        Some(_) if name.match_indices(wanted).any(|(at, _)| word(at)) => Some(2),
        Some(_) => Some(3),
        // En otro orden: «queen rhapsody».
        None => wanted.split_whitespace().all(|part| name.contains(part)).then_some(3),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_have_one_name_each_and_accept_any_case() {
        let mut names: Vec<String> = ORDERS.iter().flat_map(|o| [&[o.name], o.other].concat()).map(fold).collect();
        let all = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), all, "hay dos órdenes con el mismo nombre");
        for name in ["play", "Play", "PLAY", "p", "Reproducir"] {
            assert_eq!(find(name).unwrap().kind, Kind::Play, "{name}");
        }
        assert_eq!(find("anadir"), find("añadir"));
        assert!(find("").is_none() && find("playa").is_none());
    }

    #[test]
    fn a_line_is_text_or_an_order() {
        assert_eq!(Line::read(" luz de día "), Line::Text("luz de día"));
        assert_eq!(Line::read("/"), Line::Name(""));
        assert_eq!(Line::read(":pla"), Line::Name("pla"));
        assert_eq!(Line::read("/Play  Rock r 2 "), Line::Order(find("play").unwrap(), "Rock r 2"));
        assert_eq!(Line::read("/play "), Line::Order(find("play").unwrap(), ""));
        assert_eq!(Line::read("/nada x"), Line::Unknown("nada"));
    }

    #[test]
    fn the_wanted_order_is_the_first() {
        let names = |part| starting(part).iter().map(|o| o.name).collect::<Vec<_>>();
        assert_eq!(names("").len(), ORDERS.len());
        assert_eq!(names("vol"), ["volumen"]);
        // `s` es otro nombre de `aleatorio`, y también empiezan así otras.
        assert_eq!(names("s")[..3], ["aleatorio", "siguiente", "saltar"]);
        assert_eq!(names("the"), ["tema"]);
        assert!(names("zz").is_empty());
    }

    #[test]
    fn options_go_after_the_name_in_any_order() {
        let last = |text| *ways(text).last().unwrap();
        let two = Options { repeat: Some(Repeat::All), start: Some(2), ..Options::default() };
        assert_eq!(last("Rock en español r 2"), ("Rock en español", two));
        assert_eq!(last("Rock en español 2 R"), ("Rock en español", two));
        assert_eq!(last("2 r"), ("", two));
        let all = Options {
            repeat: Some(Repeat::One),
            shuffle: true,
            start: Some(3),
            at: Some(Duration::from_secs(90)),
            volume: Some(100),
            queue: true,
        };
        assert_eq!(last("luz r1 s #3 1:30 v400 q"), ("luz", all));
        assert_eq!(all.text(), "a la cola · desde la 3 · en 1:30 · repitiendo una · aleatorio · volumen 100 %");
        assert_eq!(last("s o s"), ("s o", Options { shuffle: true, ..Options::default() }));
        assert_eq!(last("  "), ("", Options::default()));
    }

    #[test]
    fn a_name_can_look_like_an_option() {
        let names = |text| ways(text).iter().map(|(name, _)| *name).collect::<Vec<_>>();
        assert_eq!(names("Mix 2 r"), ["Mix 2 r", "Mix 2", "Mix"]);
        assert_eq!(names("0"), ["0"]);
        assert_eq!(ways("\"Mix 2\" r"), [("Mix 2", Options { repeat: Some(Repeat::All), ..Options::default() })]);
        // Unas comillas que no cierran, o con algo detrás que no se entiende, son parte del nombre.
        assert_eq!(names("\"Mix"), ["\"Mix"]);
        assert_eq!(names("\"Héroes\" en vivo"), ["\"Héroes\" en vivo"]);
    }

    #[test]
    fn times_and_answers() {
        assert_eq!(clock("1:30"), Some(Duration::from_secs(90)));
        assert_eq!(clock("1:02:45"), Some(Duration::from_secs(3765)));
        for bad in ["90", "1:75", "1:", ":", "1:2:3:4", "a:10", "99999999:10"] {
            assert_eq!(clock(bad), None, "{bad}");
        }
        assert_eq!((yes("Sí"), yes("OFF"), yes("quizá")), (Some(true), Some(false), None));
    }

    #[test]
    fn likeness_goes_from_equal_to_contained() {
        let like = |name: &str, wanted: &str| likeness(&fold(name), &fold(wanted));
        assert_eq!(like("Rock en Español", "rock en espanol"), Some(0));
        assert_eq!(like("Rock en Español", "rock"), Some(1));
        assert_eq!(like("Rock en Español", "Esp"), Some(2));
        assert_eq!(like("Barroco y más roca", "roc"), Some(2));
        assert_eq!(like("Barroco", "roc"), Some(3));
        assert_eq!(like("Bohemian Rhapsody Queen", "queen bohemian"), Some(3));
        assert_eq!(like("Rock", "pop"), None);
        assert_eq!(like("Rock", ""), None);
    }
}
