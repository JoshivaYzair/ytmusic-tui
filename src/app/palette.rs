//! El buscador que se abre en el centro, que es también donde se escriben las órdenes.
//!
//! Lo que se propone sale de este PC al momento; lo de YouTube Music se pide cuando se deja de escribir y
//! se añade debajo, para que lo que ya se ve no cambie de sitio.

use super::*;
use crate::command::{Kind, Line, Options, Order, Takes, find, fold, likeness, starting, ways};
use crate::config::entries;
use crate::layout::{Bars, Highlight, Listed, Symbols, file_name};
use crate::{art, link, scene, window};

/// Lo que se espera sin escribir antes de preguntar a YouTube Music.
const PAUSE: Duration = Duration::from_millis(250);
/// Filas de cada cosa: caben varias clases sin tener que bajar.
const FEW: usize = 4;
/// Con un número mayor, no es el puesto de un resultado: es parte del nombre, como en «blink 182».
const MAX_RESULT: usize = 20;
/// Lo que se recuerda de lo que se ha escrito.
const MAX_TYPED: usize = 20;

/// Cómo se puede llamar también a cada sección, en el orden de `Section::ALL`.
const SECTIONS: [&str; 9] =
    ["inicio", "buscar", "explorar", "tu biblioteca", "me gusta", "recientes", "listas", "albumes", "artistas"];
const LIKED: &str = "Me gusta";
const RECENT: &str = "Recientes";
const QUEUE: &str = "Cola";

/// Lo que suena, o se añade a la cola.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Las canciones que se están viendo.
    Here,
    Queue,
    Liked,
    Recent,
    List(Arc<Collection>),
    Song(Arc<Track>),
    /// El primer resultado de una búsqueda.
    Find(Box<str>, Filter),
}

/// Lo que hace una fila.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Run {
    /// Lo escribe en la línea y sigue.
    Fill(String),
    /// Una orden entera, o una búsqueda.
    Line(String),
    Search(Box<str>, usize),
    Section(Section),
    Open(Arc<Collection>),
    /// Una playlist con los enlaces de un texto.
    Links(Box<str>),
    Play(Target, Options),
    Do(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Search,
    Song,
    List,
    Section,
    Order,
}

impl Icon {
    pub fn symbol(self, all: &Symbols) -> &str {
        match self {
            Self::Search => &all.search,
            Self::Song => &all.song,
            Self::List => &all.list,
            Self::Section => &all.section,
            Self::Order => &all.order,
        }
    }
}

/// Una fila del buscador.
#[derive(Debug, Clone)]
pub struct Offer {
    pub icon: Icon,
    pub text: String,
    pub detail: String,
    /// A la derecha: lo que es y, cuando está elegida, lo que hará Enter.
    pub what: String,
    pub verb: String,
    run: Run,
    /// Lo que escribe Tab.
    fill: Option<String>,
}

impl Offer {
    fn new(icon: Icon, text: impl Into<String>, what: &str, verb: &str, run: Run) -> Self {
        let detail = String::new();
        Self { icon, text: text.into(), detail, what: what.into(), verb: verb.into(), run, fill: None }
    }

    fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    fn fill(mut self, fill: String) -> Self {
        self.fill = Some(fill);
        self
    }

    fn song(track: Arc<Track>, options: Options) -> Self {
        let verb = verb(&options);
        Self::new(Icon::Song, &*track.title, "canción", &verb, Run::Play(Target::Song(track.clone()), options))
            .detail(&*track.artist)
    }

    fn list(list: Arc<Collection>, run: Run, verb: &str) -> Self {
        let what = list.kind.label().to_lowercase();
        Self::new(Icon::List, &*list.title, &what, verb, run).detail(&*list.detail)
    }

    fn search(text: &str, tab: usize) -> Self {
        let what = if tab == 0 { "YouTube Music" } else { TABS[tab] };
        Self::new(Icon::Search, text, what, "Buscar", Run::Search(text.into(), tab))
    }
}

/// Lo que hará una fila que hace sonar algo.
fn verb(options: &Options) -> String {
    let text = options.text();
    let verb = if options.queue { "Añadir" } else { "Poner" };
    if text.is_empty() { verb.into() } else { format!("{verb} {text}") }
}

#[derive(Debug, Default)]
pub struct Palette {
    pub input: Input,
    pub rows: Vec<Offer>,
    pub selected: usize,
    pub offset: Cell<usize>,
    /// Qué se puede escribir en la orden que se está escribiendo.
    pub help: String,
    /// Las canciones de este PC entre las que se busca. Se leen al empezar a escribir y se sueltan al
    /// cerrar.
    songs: Option<Vec<Arc<Track>>>,
    /// Lo que se va a preguntar a YouTube Music, y cuándo.
    ask: Option<(Instant, Box<str>)>,
    asked: Option<u32>,
}

impl App {
    /// Abre el buscador con algo escrito.
    pub(super) fn open_palette(&mut self, text: &str, now: Instant) {
        let mut palette = Palette { input: Input::new(text), ..Palette::default() };
        self.suggest(&mut palette, now);
        self.dialog = Some(Dialog::Palette(Box::new(palette)));
        // Las playlists de la cuenta también se pueden nombrar.
        self.load_choices();
    }

    /// Una tecla en el buscador, que llega cerrado.
    pub(super) fn palette_key(&mut self, mut palette: Box<Palette>, ev: &KeyEvent, now: Instant) {
        let last = palette.rows.len().saturating_sub(1);
        let page = usize::from(self.config.search.rows);
        let at_end = palette.input.cursor == palette.input.text.chars().count();
        match ev.code {
            KeyCode::Esc => return,
            KeyCode::Up => palette.selected = palette.selected.saturating_sub(1),
            KeyCode::Down => palette.selected = (palette.selected + 1).min(last),
            KeyCode::PageUp => palette.selected = palette.selected.saturating_sub(page),
            KeyCode::PageDown => palette.selected = (palette.selected + page).min(last),
            KeyCode::Enter => return self.choose(palette, now),
            KeyCode::Tab => self.complete(&mut palette, now),
            KeyCode::Right if at_end => self.complete(&mut palette, now),
            _ => {
                let before = palette.input.text.clone();
                palette.input.key(ev, MAX_PATH);
                if palette.input.text != before {
                    self.suggest(&mut palette, now);
                }
            }
        }
        self.dialog = Some(Dialog::Palette(palette));
    }

    /// Escribe lo que propone la fila elegida.
    fn complete(&mut self, palette: &mut Palette, now: Instant) {
        if let Some(fill) = palette.rows.get(palette.selected).and_then(|row| row.fill.clone()) {
            palette.input = Input::new(&fill);
            self.suggest(palette, now);
        }
    }

    /// Enter: hace lo de la fila elegida. Si no se puede, el buscador sigue abierto y dice por qué.
    fn choose(&mut self, mut palette: Box<Palette>, now: Instant) {
        let text = palette.input.text.trim().to_owned();
        let Some(row) = palette.rows.get(palette.selected) else {
            // En la barra no se propone nada para un texto: Enter lo busca.
            if let (false, Line::Text(words)) = (self.config.search.center, Line::read(&text)) {
                if !words.is_empty() {
                    self.search(words, 0);
                    self.note(words);
                }
                return;
            }
            // Si es por lo que se ha escrito, ya lo dice la explicación.
            if palette.help.is_empty() {
                self.notice = Some("Aquí no hay nada con lo que has escrito".into());
            }
            self.dialog = Some(Dialog::Palette(palette));
            return;
        };
        let run = row.run.clone();
        if let Run::Fill(line) = &run {
            palette.input = Input::new(line);
            self.suggest(&mut palette, now);
            self.dialog = Some(Dialog::Palette(palette));
            return;
        }
        match self.run(run, now) {
            Ok(()) => self.note(&text),
            Err(why) => {
                self.notice = Some(why);
                self.dialog = Some(Dialog::Palette(palette));
            }
        }
        self.remember();
    }

    /// Recuerda lo que se ha escrito, lo último lo primero, hasta cerrar la aplicación.
    fn note(&mut self, text: &str) {
        if !text.is_empty() {
            self.typed.retain(|old| old != text);
            self.typed.insert(0, text.into());
            self.typed.truncate(MAX_TYPED);
        }
    }

    pub(super) fn run(&mut self, run: Run, now: Instant) -> Result<(), String> {
        match run {
            Run::Fill(_) => {}
            Run::Line(line) => return self.line(&line, now),
            Run::Search(query, tab) => self.search(&query, tab),
            Run::Section(section) => self.open_section(section, now),
            Run::Open(list) => self.open(&list),
            Run::Links(text) => self.links_from(&text),
            Run::Play(target, options) => return self.put_on(target, options),
            Run::Do(action) => {
                self.act(action, now);
            }
        }
        Ok(())
    }

    /// Una línea entera. En las órdenes que dependen de la fila que se elija, vale la primera.
    pub(super) fn line(&mut self, line: &str, now: Instant) -> Result<(), String> {
        let (order, rest) = match Line::read(line) {
            Line::Order(order, rest) => (order, rest),
            Line::Name(name) => (find(name).ok_or("No hay ninguna orden que se llame así")?, ""),
            _ => return Err("Eso no es una orden".into()),
        };
        if !matches!(order.kind, Kind::Play | Kind::Add | Kind::Search | Kind::Go) {
            return self.order(order.kind, rest, now);
        }
        let input = Input::new(&format!("/{} {rest}", order.name));
        let mut palette = Palette { input, ..Palette::default() };
        self.suggest(&mut palette, now);
        match palette.rows.first().map(|row| row.run.clone()) {
            // Otra línea sería esta misma.
            Some(run) if !matches!(run, Run::Line(_) | Run::Fill(_)) => self.run(run, now),
            _ => Err("Aquí no hay ninguna canción: escribe el nombre de algo".into()),
        }
    }

    /// Cuánto falta para preguntar a YouTube Music.
    pub(super) fn next_question(&self, now: Instant) -> Option<Duration> {
        let Some(Dialog::Palette(palette)) = &self.dialog else { return None };
        palette.ask.as_ref().map(|(when, _)| when.saturating_duration_since(now))
    }

    /// Pregunta, si ya toca.
    pub(super) fn ask_words(&mut self, now: Instant) {
        if self.next_question(now).is_none_or(|wait| !wait.is_zero()) {
            return;
        }
        let Some(Dialog::Palette(palette)) = &mut self.dialog else { return };
        let Some((_, words)) = palette.ask.take() else { return };
        self.last_id = self.last_id.wrapping_add(1);
        palette.asked = Some(self.last_id);
        self.outbox.push(Job { id: self.last_id, request: Request::Suggest(words) });
    }

    /// Si la respuesta es la que espera el buscador, la añade debajo de lo que hay.
    pub(super) fn answered(&mut self, reply: &mut Reply) -> bool {
        let Some(Dialog::Palette(palette)) = &mut self.dialog else { return false };
        if palette.asked != Some(reply.id) {
            return false;
        }
        palette.asked = None;
        // Sin red, lo de este PC sigue sirviendo, y buscar ya dirá qué pasa.
        if let Ok(page) = &mut reply.result {
            add_online(palette, std::mem::take(&mut page.items));
        }
        true
    }

    /// Rehace las filas con lo que hay escrito.
    fn suggest(&self, palette: &mut Palette, now: Instant) {
        (palette.rows, palette.help) = Default::default();
        (palette.selected, palette.ask, palette.asked) = (0, None, None);
        palette.offset.set(0);
        let text = palette.input.text.clone();
        let words = match Line::read(&text) {
            Line::Text(text) if !link::find(text).0.is_empty() => {
                let text = match link::find(text).0.len() {
                    1 => ("Crear una playlist con este enlace".into(), text),
                    n => (format!("Crear una playlist con estos {n} enlaces"), text),
                };
                let run = Run::Links(text.1.into());
                palette.rows = vec![Offer::new(Icon::List, text.0, "enlaces", "Seguir", run)];
                None
            }
            Line::Text(_) if !self.config.search.center => None,
            Line::Text("") => {
                self.offer_recent(palette);
                None
            }
            Line::Text(text) => {
                self.offer_text(palette, text);
                Some(text)
            }
            Line::Name(name) => {
                palette.rows = starting(name).into_iter().map(|order| offer_order(order, name)).collect();
                if palette.rows.is_empty() {
                    palette.help = format!("No hay ninguna orden que empiece por «{name}». Con / salen todas.");
                }
                None
            }
            Line::Unknown(name) => {
                palette.help = format!("No hay ninguna orden que se llame «{name}». Con / salen todas.");
                None
            }
            Line::Order(order, rest) => self.offer(palette, order, rest),
        };
        // Con una letra, lo que se propone no dice nada.
        if let Some(words) = words.filter(|words| self.config.search.online && words.chars().nth(1).is_some()) {
            palette.ask = Some((now + PAUSE, words.into()));
        }
    }

    /// Las canciones de este PC: las últimas que han sonado y las que gustan.
    fn known<'a>(&self, palette: &'a mut Palette) -> &'a [Arc<Track>] {
        palette.songs.get_or_insert_with(|| {
            let mut all = self.library.history();
            let mut seen: HashSet<Box<str>> = all.iter().map(|t| t.id.clone()).collect();
            // Si no se pueden leer, su sección ya lo dice.
            let liked = self.library.liked().unwrap_or_default();
            all.extend(liked.into_iter().filter(|t| seen.insert(t.id.clone())));
            all
        })
    }

    /// Sin nada escrito: lo último que se escribió, lo último que sonó y cómo se dan órdenes.
    fn offer_recent(&self, palette: &mut Palette) {
        let last: Vec<Offer> =
            self.known(palette).iter().take(FEW).map(|t| Offer::song(t.clone(), Options::default())).collect();
        let typed = self.typed.iter().take(FEW).map(|line| {
            let is_text = matches!(Line::read(line), Line::Text(_));
            let (icon, verb) = if is_text { (Icon::Search, "Buscar") } else { (Icon::Order, "Hacer") };
            let run = if is_text { Run::Search(line.as_str().into(), 0) } else { Run::Line(line.clone()) };
            Offer::new(icon, line, "lo último", verb, run).fill(line.clone())
        });
        palette.rows = typed.chain(last).collect();
        let all = Offer::new(Icon::Order, "/", "órdenes", "Ver", Run::Fill("/".into()));
        palette.rows.push(all.detail("Dar una orden: /play, /volumen, /tema…").fill("/".into()));
    }

    /// Lo que puede querer decir un texto que no es una orden.
    fn offer_text(&self, palette: &mut Palette, text: &str) {
        let wanted = fold(text);
        let mut rows = vec![Offer::search(text, 0)];
        // Se ha olvidado la barra.
        let (name, rest) = text.split_once(' ').unwrap_or((text, ""));
        if let Some(order) =
            find(name).filter(|order| name.len() > 1 && (order.takes != Takes::Nothing || rest.is_empty()))
        {
            let line = format!("/{} {rest}", order.name);
            let row = Offer::new(Icon::Order, line.trim_end(), "orden", "Escribir", Run::Fill(line.clone()));
            rows.push(row.detail(order.help).fill(line));
        }
        rows.extend(sections(&wanted, 2, &self.config.sections));
        let lists = self.lists_like(&wanted, None).into_iter().take(FEW);
        rows.extend(lists.map(|(_, list)| Offer::list(list.clone(), Run::Open(list), "Abrir")));
        let songs = songs_like(self.known(palette), &wanted).into_iter().take(FEW);
        rows.extend(songs.map(|(_, track)| Offer::song(track, Options::default())));
        palette.rows = rows;
    }

    /// Las listas de este PC, y las de la cuenta que ya han llegado.
    fn lists(&self) -> Vec<Arc<Collection>> {
        let account = self.mine.iter().flat_map(|list| &list.items).filter_map(|item| match item {
            Item::Collection(list) => Some(list.clone()),
            _ => None,
        });
        self.own_playlists().into_iter().chain(account).chain(self.library.saved()).collect()
    }

    /// Las que se parecen a `wanted`, las más parecidas primero.
    fn lists_like(&self, wanted: &str, only: Option<Filter>) -> Vec<(u8, Arc<Collection>)> {
        let lists = self.lists().into_iter().filter(|list| only.is_none_or(|only| is_of(list.kind, only)));
        let mut all: Vec<_> = lists.filter_map(|list| Some((likeness(&fold(&list.title), wanted)?, list))).collect();
        all.sort_by_key(|(rank, _)| *rank);
        all
    }

    /// Lo que se propone detrás del nombre de una orden. Devuelve lo que hay que preguntar a YouTube Music.
    fn offer<'a>(&self, palette: &mut Palette, order: &'static Order, rest: &'a str) -> Option<&'a str> {
        palette.help = order.more.into();
        match order.kind {
            Kind::Play | Kind::Add => return self.offer_play(palette, order, rest),
            Kind::Search => {
                let (only, words) = one_kind(rest);
                if words.is_empty() {
                    return None;
                }
                let tab = only.and_then(|only| Filter::ALL.iter().position(|filter| *filter == only)).unwrap_or(0);
                palette.rows = vec![Offer::search(words, tab)];
                return Some(words);
            }
            Kind::Go => {
                let wanted = fold(rest);
                let names = &self.config.sections;
                palette.rows = if rest.is_empty() { all_sections(names) } else { sections(&wanted, 3, names) };
                let lists: Vec<_> = if rest.is_empty() {
                    self.lists()
                } else {
                    self.lists_like(&wanted, None).into_iter().map(|(_, list)| list).collect()
                };
                let row = |list: Arc<Collection>| Offer::list(list.clone(), Run::Open(list), "Abrir");
                palette.rows.extend(lists.into_iter().map(row));
                return (!rest.is_empty()).then_some(rest);
            }
            Kind::Set => {
                self.offer_options(palette, rest);
                return None;
            }
            _ => {}
        }
        let line = |value: &str| format!("/{} {value}", order.name).trim_end().to_owned();
        let row = |value: &str, about: &str, now: bool| {
            let text = if about.is_empty() { value } else { about };
            let detail = if about.is_empty() || about == value { "" } else { value };
            let row = Offer::new(Icon::Order, text, if now { "✓" } else { "" }, "Hacer", Run::Line(line(value)));
            row.detail(detail).fill(line(value))
        };
        let wanted = fold(rest);
        let mut close = 0;
        let mut found: Vec<(u8, Offer)> = Vec::new();
        for (value, about, now) in self.values(order.kind) {
            let like = likeness(&fold(&value), &wanted).into_iter().chain(likeness(&fold(&about), &wanted)).min();
            if rest.is_empty() || like.is_some() {
                let rank = like.unwrap_or(3);
                close += usize::from(rank < 3);
                found.push((rank, row(&value, &about, now)));
            }
        }
        found.sort_by_key(|(rank, _)| *rank);
        palette.rows = found.into_iter().map(|(_, row)| row).collect();
        // Tal como está escrito: delante, si no se parece a nada o si aún no lleva nada detrás.
        let as_is = Offer::new(Icon::Order, line(rest), "", "Hacer", Run::Line(line(rest))).detail(order.help);
        let open = !matches!(
            order.kind,
            Kind::Theme
                | Kind::Scene
                | Kind::Repeat
                | Kind::Shuffle
                | Kind::Animations
                | Kind::Customize
                | Kind::Visualizer
                | Kind::Studio
        );
        match rest.is_empty() {
            true if order.takes != Takes::Something => palette.rows.insert(0, as_is),
            false if open && close == 0 => palette.rows.insert(0, as_is),
            false if open => palette.rows.push(as_is),
            false if palette.rows.is_empty() => palette.help = format!("Aquí no hay nada que se llame «{rest}»."),
            _ => {}
        }
        None
    }

    /// Los valores que se proponen para una orden: cómo se escribe, qué es y si es el que hay.
    fn values(&self, kind: Kind) -> Vec<(String, String, bool)> {
        let config = &self.config;
        let two = |on: Option<bool>| {
            vec![("sí".into(), String::new(), on == Some(true)), ("no".into(), String::new(), on == Some(false))]
        };
        let plain = |all: &[(&str, &str)]| -> Vec<(String, String, bool)> {
            all.iter().map(|(value, about)| ((*value).into(), (*about).into(), false)).collect()
        };
        match kind {
            Kind::Volume => plain(&[
                ("+10", "más alto"),
                ("-10", "más bajo"),
                ("0", "silencio"),
                ("50", "a la mitad"),
                ("100", "al máximo"),
            ]),
            Kind::Seek => {
                plain(&[("+30", "30 segundos más allá"), ("-30", "30 segundos atrás"), ("0:00", "al principio")])
            }
            Kind::Lyrics => {
                let now = config.lyrics.highlight;
                let rows = ["palabra", "llenando", "linea"].into_iter().zip(Highlight::ALL);
                let rows = rows.map(|(name, (what, _, text))| (name.into(), format!("resaltar: {text}"), now == *what));
                let times = [("+0,5", "medio segundo antes"), ("-0,5", "medio segundo después"), ("0", "como vino")];
                rows.chain(plain(&times)).collect()
            }
            Kind::Repeat => {
                use crate::player::Repeat::{All, Off, One};
                let all = [
                    ("todo", "la lista entera, en bucle", All),
                    ("una", "solo esta canción", One),
                    ("no", "sin bucle", Off),
                ];
                all.map(|(value, about, mode)| (value.into(), about.into(), self.player.repeat == mode)).into()
            }
            Kind::Shuffle => two(Some(self.player.queue.is_shuffled())),
            Kind::Animations => two(Some(config.animations.enabled)),
            Kind::Visualizer => {
                let on = config.visualizer.enabled;
                let now = config.visualizer.style.key();
                let known = Bars::ALL.iter().map(|(_, key, text)| (*text, *key));
                let own = config.arts(art::Kind::Bars);
                let own = own.iter().map(|file| (file_name(file), &**file));
                let style = |(text, key): (&str, &str)| (text.into(), String::new(), on && key == now);
                two((!on).then_some(false)).into_iter().chain(known.chain(own).map(style)).collect()
            }
            Kind::Save => self.own_playlists().iter().map(|p| ((*p.title).into(), String::new(), false)).collect(),
            Kind::Theme => {
                let is_now = |name: &String| *name == config.theme.name;
                config
                    .themes()
                    .into_iter()
                    .map(|name| {
                        let now = is_now(&name);
                        (name, String::new(), now)
                    })
                    .collect()
            }
            Kind::Background => {
                let now = &config.background.image;
                let file = |image: String| {
                    let name = image.rsplit(['/', '\\']).next().unwrap_or(&image).to_owned();
                    (name, String::new(), image == *now)
                };
                let none = ("no".into(), "ninguna".into(), now.is_empty());
                std::iter::once(none).chain(config.backgrounds().into_iter().map(file)).collect()
            }
            Kind::Scene => {
                let now = &config.scene.name;
                let known = scene::ALL.iter().map(|(name, text)| ((*name).into(), (*text).into(), name == now));
                let own = config
                    .arts(art::Kind::Scene)
                    .into_iter()
                    .map(|file| (file_name(&file).into(), String::new(), file == *now));
                let none = ("no".into(), "ninguno".into(), now.is_empty());
                known.chain(own).chain([none]).collect()
            }
            Kind::Studio => art::Kind::ALL.map(|kind| (kind.folder().into(), kind.title().into(), false)).into(),
            Kind::Create => plain(&[
                ("pantalla", "Un diseño de la pantalla entera"),
                ("reproductor", "Un diseño del reproductor"),
                ("transicion", "Una transición, para pasar de una cosa a otra"),
                ("fondo", "Un fondo que se mueve detrás de todo"),
                ("carga", "Un dibujo para mientras carga"),
                ("barras", "Unas barras de sonido"),
                ("playlist", "Una playlist en este PC"),
            ]),
            Kind::Font => {
                let now = &config.font.name;
                window::installed()
                    .into_iter()
                    .map(|name| {
                        let is = name == *now;
                        (name, String::new(), is)
                    })
                    .collect()
            }
            Kind::Section => What::SECTIONS.map(|(_, key, _, name)| (key.into(), name.into(), false)).into(),
            Kind::Customize => Look::GROUPS.map(|(name, _)| (name.to_lowercase(), String::new(), false)).into(),
            _ => Vec::new(),
        }
    }

    /// Lo que puede sonar con lo que hay detrás de `/play`, o ir a la cola con `/agregar`. La primera fila es
    /// lo que hará Enter.
    fn offer_play<'a>(&self, palette: &mut Palette, order: &'static Order, rest: &'a str) -> Option<&'a str> {
        let adding = order.kind == Kind::Add;
        let mut ways = ways(rest);
        ways.iter_mut().for_each(|(_, options)| options.queue |= adding);
        let (name, options) = *ways.last().expect("siempre hay una");
        let play = |target| Run::Play(target, options);
        let verb = verb(&options);
        let fill = |name: &str| {
            // Lo que se confundiría con una opción va entre comillas.
            let quotes = if self::ways(name).len() > 1 { "\"" } else { "" };
            format!("/{} {quotes}{name}{quotes} ", order.name)
        };
        let special =
            |target: Target, name: &str| Offer::new(Icon::List, name, "lista", &verb, play(target)).fill(fill(name));
        let own = [
            (LIKED, "liked songs", Target::Liked),
            (RECENT, "historial", Target::Recent),
            (QUEUE, "queue", Target::Queue),
        ];
        let own = own.into_iter().filter(|(.., target)| !adding || *target != Target::Queue);
        let list = |list: Arc<Collection>, options: Options| {
            let name = fill(&list.title);
            Offer::list(list.clone(), Run::Play(Target::List(list), options), &self::verb(&options)).fill(name)
        };
        if name.is_empty() {
            let view = self.view();
            if adding {
                palette.rows.extend(self.selected_track().map(|t| Offer::song(t.clone(), options)));
            } else {
                if rest.is_empty() && !self.player.queue.is_empty() && !self.player.is_playing() {
                    let title = self.player.queue.current().map_or("", |t| &t.title);
                    let row = Offer::new(Icon::Song, title, "en pausa", "Seguir", Run::Do(Action::PlayPause));
                    palette.rows.push(row.detail("Seguir donde se quedó"));
                }
                if view.items().is_none_or(|items| items.iter().any(|i| matches!(i, Item::Track(_))))
                    && !self.is_empty()
                {
                    let row = Offer::new(Icon::List, self.title(), "lo que ves", &verb, play(Target::Here));
                    palette.rows.push(row.detail("Las canciones de la pantalla"));
                }
            }
            palette.rows.extend(own.map(|(name, _, target)| special(target, name)));
            palette.rows.extend(self.lists().into_iter().map(|l| list(l, options)));
            return None;
        }

        let (only, words) = one_kind(name);
        let wanted = fold(words);
        // Una lista que se llame justo así, aunque su nombre acabe en algo que parece una opción.
        let exact = ways.iter().find_map(|(name, options)| {
            let found = self.lists_like(&fold(name), None).into_iter().find(|(rank, _)| *rank == 0)?.1;
            Some((found, *options))
        });
        let (mut first, mut last) = (Vec::new(), Vec::new());
        first.extend(exact.clone().map(|(l, options)| list(l, options)));
        if only.is_none() {
            for (name, other, target) in own {
                if likeness(&fold(name), &wanted).into_iter().chain(likeness(other, &wanted)).any(|rank| rank < 2) {
                    first.push(special(target, name));
                }
            }
        }
        let lists = self
            .lists_like(&wanted, only)
            .into_iter()
            .filter(|(_, l)| exact.as_ref().is_none_or(|(e, _)| e.id != l.id));
        for (rank, l) in lists.take(FEW) {
            if rank < 3 { &mut first } else { &mut last }.push(list(l, options));
        }
        if matches!(only, None | Some(Filter::Songs)) {
            for (rank, track) in songs_like(self.known(palette), &wanted).into_iter().take(FEW) {
                if rank < 2 { &mut first } else { &mut last }.push(Offer::song(track, options));
            }
        }
        // En YouTube Music. Un número puede ser el puesto o parte del nombre, como en «Maroon 5».
        let whole = ways.iter().rev().nth(1).filter(|(_, o)| options.start.is_some() && o.start.is_none()).copied();
        let is_place = !matches!(only, None | Some(Filter::Songs)) || options.start.is_none_or(|n| n <= MAX_RESULT);
        let as_place = (is_place || whole.is_none()).then_some((name, options));
        let mut online = None;
        for (name, options) in as_place.into_iter().chain(whole) {
            let (only, words) = one_kind(name);
            if words.is_empty() {
                continue;
            }
            online.get_or_insert(words);
            let filter = only.unwrap_or(Filter::Songs);
            let what = match filter {
                Filter::Songs => "Buscar la canción y ponerla",
                Filter::Artists => "Buscar al artista y poner sus canciones",
                Filter::Albums => "Buscar el álbum y ponerlo",
                Filter::Playlists => "Buscar la playlist y ponerla",
            };
            let run = Run::Play(Target::Find(words.into(), filter), options);
            first.push(Offer::new(Icon::Search, words, "YouTube Music", &self::verb(&options), run).detail(what));
        }
        first.append(&mut last);
        palette.rows = first;
        online
    }

    /// Las opciones de la configuración para `/poner` y, con una ya escrita, sus valores.
    fn offer_options(&self, palette: &mut Palette, rest: &str) {
        let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let (name, value) = (fold(name), value.trim());
        let all = entries();
        let Some(option) = all.iter().find(|option| option.name() == name) else {
            let like = |option: &&crate::config::Entry| name.is_empty() || option.name().contains(&name);
            let row = |option: &crate::config::Entry| {
                let line = format!("/poner {} ", option.name());
                Offer::new(Icon::Order, option.name(), "opción", "Elegir", Run::Fill(line.clone()))
                    .detail(option.about())
                    .fill(line)
            };
            palette.rows = all.iter().filter(like).map(row).collect();
            if palette.rows.is_empty() {
                palette.help = format!("No hay ninguna opción que se llame «{name}».");
            }
            return;
        };
        let now = self.config.value(option);
        palette.help = option.about();
        let line = |value: &str| format!("/poner {name} {value}");
        let row = |text: &str| {
            let what = if fold(&now) == fold(text) { "✓" } else { "" };
            Offer::new(Icon::Order, text, what, "Poner", Run::Line(line(text))).fill(line(text))
        };
        let wanted = fold(value);
        let values = option.values().into_iter().filter(|v| wanted.is_empty() || fold(v).contains(&wanted));
        palette.rows = values.map(row).collect();
        if value.is_empty() && !option.values().iter().any(|v| fold(v) == fold(&now)) {
            let text = if now.is_empty() { "vacío" } else { &now };
            palette.rows.insert(
                0,
                Offer::new(Icon::Order, text, "✓", "Escribirlo", Run::Fill(line(&now)))
                    .detail("Ahora")
                    .fill(line(&now)),
            );
        } else if !value.is_empty() && !option.values().iter().any(|v| fold(v) == wanted) {
            palette.rows.push(row(value));
        }
    }
}

/// Añade debajo lo que propone YouTube Music: primero frases para buscar y después canciones y listas.
fn add_online(palette: &mut Palette, items: Vec<Item>) {
    let text = palette.input.text.clone();
    let line = Line::read(&text);
    let (mut phrases, mut things) = (0, 0);
    for item in items {
        let row = match (item, line) {
            (Item::Heading(phrase), Line::Text(_) | Line::Order(Order { kind: Kind::Search, .. }, _))
                if phrases < FEW =>
            {
                let tab = palette.rows.first().map_or(0, |row| if let Run::Search(_, tab) = row.run { tab } else { 0 });
                let fill = if let Line::Text(_) = line { phrase.to_string() } else { format!("/buscar {phrase}") };
                Offer::search(&phrase, tab).fill(fill)
            }
            (Item::Heading(_) | Item::Menu(_), _) => continue,
            (Item::Track(track), Line::Text(_)) => Offer::song(track, Options::default()),
            (Item::Collection(list), Line::Text(_) | Line::Order(Order { kind: Kind::Go, .. }, _)) => {
                Offer::list(list.clone(), Run::Open(list), "Abrir")
            }
            (item, Line::Order(Order { kind: kind @ (Kind::Play | Kind::Add), .. }, rest)) => {
                let (name, mut options) = *ways(rest).last().expect("siempre hay una");
                options.queue |= *kind == Kind::Add;
                match (one_kind(name).0, item) {
                    (None | Some(Filter::Songs), Item::Track(track)) => Offer::song(track, options),
                    (only, Item::Collection(list)) if only.is_none_or(|only| is_of(list.kind, only)) => {
                        Offer::list(list.clone(), Run::Play(Target::List(list), options), &verb(&options))
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        let same = |old: &Offer| match (&old.run, &row.run) {
            (Run::Search(a, _), Run::Search(b, _)) => fold(a) == fold(b),
            (Run::Play(Target::Song(a), _), Run::Play(Target::Song(b), _)) => a.id == b.id,
            (Run::Open(a), Run::Open(b)) => a.id == b.id,
            (Run::Play(Target::List(a), _), Run::Play(Target::List(b), _)) => a.id == b.id,
            _ => false,
        };
        if palette.rows.iter().any(same) {
            continue;
        }
        if row.icon == Icon::Search {
            phrases += 1;
        } else if things == FEW + 1 {
            break;
        } else {
            things += 1;
        }
        palette.rows.push(row);
    }
}

/// Una orden mientras se escribe su nombre.
fn offer_order(order: &'static Order, name: &str) -> Offer {
    let exact = find(name) == Some(order);
    let line = format!("/{}", order.name);
    let fill = if order.takes == Takes::Nothing { line.clone() } else { format!("{line} ") };
    let does = order.takes == Takes::Nothing || (exact && order.takes == Takes::Maybe);
    let run = if does { Run::Line(line.clone()) } else { Run::Fill(fill.clone()) };
    let text = format!("{line} {}", order.usage);
    Offer::new(Icon::Order, text.trim_end(), "", if does { "Hacer" } else { "Seguir" }, run)
        .detail(order.help)
        .fill(fill)
}

/// Las que se ven en Library, con el nombre que tengan.
fn all_sections(names: &sections::Sections) -> Vec<Offer> {
    names.items.iter().map(|entry| offer_section(Section::ALL[*entry], names.name(*entry))).collect()
}

fn offer_section(section: Section, name: &str) -> Offer {
    Offer::new(Icon::Section, name, "sección", "Ir", Run::Section(section))
}

/// Las secciones que se parecen a `wanted`, por su nombre o en español.
fn sections(wanted: &str, max: u8, names: &sections::Sections) -> Vec<Offer> {
    let all = Section::ALL.iter().zip(SECTIONS).filter_map(|(section, other)| {
        let name = names.name(*section as usize);
        let rank = likeness(&fold(name), wanted).into_iter().chain(likeness(other, wanted)).min()?;
        (rank < max).then(|| (rank, offer_section(*section, name)))
    });
    let mut all: Vec<_> = all.collect();
    all.sort_by_key(|(rank, _)| *rank);
    all.into_iter().map(|(_, row)| row).collect()
}

/// Las canciones que se parecen a `wanted` por el título o, si no, junto con el artista.
fn songs_like(songs: &[Arc<Track>], wanted: &str) -> Vec<(u8, Arc<Track>)> {
    let rank = |track: &Track| {
        let title = fold(&track.title);
        likeness(&title, wanted).or_else(|| likeness(&format!("{title} {}", fold(&track.artist)), wanted).map(|_| 3))
    };
    let mut all: Vec<_> = songs.iter().filter_map(|track| Some((rank(track)?, track.clone()))).collect();
    all.sort_by_key(|(rank, _)| *rank);
    all
}

/// Si delante del nombre dice qué es: «album luz» busca solo álbumes.
fn one_kind(name: &str) -> (Option<Filter>, &str) {
    let Some((kind, rest)) = name.split_once(' ') else { return (None, name) };
    let only = match &*fold(kind) {
        "album" | "disco" => Filter::Albums,
        "artista" | "artist" => Filter::Artists,
        "playlist" | "lista" => Filter::Playlists,
        "cancion" | "song" => Filter::Songs,
        _ => return (None, name),
    };
    (Some(only), rest.trim_start())
}

fn is_of(kind: CollectionKind, only: Filter) -> bool {
    match kind {
        CollectionKind::Album => only == Filter::Albums,
        CollectionKind::Artist => only == Filter::Artists,
        CollectionKind::Playlist | CollectionKind::Own | CollectionKind::Mine => only == Filter::Playlists,
    }
}
