//! El taller: ver los diseños y las animaciones en marcha, hacer uno a partir de otro, probarlo mientras se
//! edita y usarlo.

use std::fs;
use std::time::SystemTime;

use super::*;
use crate::art::{Art, Included, Kind, blank, included};
use crate::config::quoted;
use crate::design::deck::Field;
use crate::design::{Deck, Map};
use crate::layout::{Bars, Decks, Listed, Loader, Screens, Transition, file_name};
use crate::{scene, ui};

/// Lo que se mueve la muestra sin que nadie toque nada: un taller olvidado no gasta.
const AWAKE: Duration = Duration::from_secs(60);
/// Lo que se sigue mirando si ha cambiado el archivo, y cada cuánto.
const WATCHED: Duration = Duration::from_secs(15 * 60);
const LOOK: Duration = Duration::from_secs(1);

/// Una fila del taller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    New,
    /// El archivo de una de la persona, tal como se escribe en la configuración.
    Own(String),
    /// Una de las que trae la aplicación, por su nombre en la configuración.
    Known(&'static str),
    /// Un ejemplo, que se copia al usarlo.
    Example(&'static Included),
    Guide,
    Folder,
}

/// Lo que se enseña de la fila elegida.
#[derive(Debug, Default)]
pub enum Sample {
    /// Se cuenta con palabras.
    #[default]
    Words,
    Known(&'static str),
    Own(Arc<Art>),
    Deck(Box<Deck>),
    Map(Box<Map>),
    /// Por qué no se puede usar.
    Bad(String),
}

#[derive(Debug)]
pub struct Studio {
    pub kind: Kind,
    /// Para qué momento se elige una transición; `None`, para todos.
    pub moment: Option<Moment>,
    pub rows: Vec<Row>,
    pub selected: usize,
    pub offset: Cell<usize>,
    pub sample: Sample,
    /// Lo que lleva moviéndose la muestra.
    pub time: Duration,
    last: Option<Instant>,
    /// La última tecla o el último cambio en el archivo.
    touched: Option<Instant>,
    /// Cuándo se guardó el archivo de la muestra, y cuándo se ha mirado.
    saved: Option<(SystemTime, u64)>,
    checked: Option<Instant>,
}

impl Studio {
    pub fn row(&self) -> &Row {
        &self.rows[self.selected.min(self.rows.len() - 1)]
    }

    /// Si la muestra tiene que saber cómo suena la música.
    pub fn listens(&self) -> bool {
        match &self.sample {
            Sample::Own(art) => self.kind == Kind::Bars || art.listens(),
            Sample::Known(_) => self.kind == Kind::Bars,
            Sample::Deck(deck) => deck.has(Field::Bars),
            _ => false,
        }
    }

    fn since(&self, now: Instant) -> Duration {
        self.touched.map_or(Duration::ZERO, |touched| now.saturating_duration_since(touched))
    }

    fn moves(&self, now: Instant) -> bool {
        let moves = match &self.sample {
            Sample::Known(_) | Sample::Own(_) => true,
            Sample::Deck(deck) => deck.has(Field::Bars),
            _ => false,
        };
        moves && self.since(now) < AWAKE
    }

    /// Los fotogramas por segundo de la muestra.
    fn fps(&self, config: &Config) -> u32 {
        let own = if let Sample::Own(art) = &self.sample { art.fps } else { None };
        match self.kind {
            Kind::Transition => config.transitions.fps,
            Kind::Scene => own.unwrap_or(config.scene.fps),
            Kind::Loader => own.unwrap_or(config.animations.fps),
            Kind::Bars => config.visualizer.fps.min(60),
            Kind::Screen | Kind::Player => config.animations.fps,
        }
    }
}

impl Moment {
    pub const ALL: [Self; 6] = [Self::Section, Self::Tab, Self::Load, Self::Dialog, Self::Song, Self::Theme];
}

/// Todas las incluidas de una clase: su nombre en la configuración y en el menú.
fn known(kind: Kind, config: &Config) -> Vec<(&'static str, &'static str)> {
    fn names<T: Listed>() -> Vec<(&'static str, &'static str)> {
        T::ALL.iter().map(|(_, key, text)| (*key, *text)).collect()
    }
    match kind {
        Kind::Transition => names::<Transition>(),
        Kind::Scene => [("", "no")].into_iter().chain(scene::ALL).collect(),
        Kind::Loader => {
            let mut all = names::<Loader>();
            all.retain(|(key, _)| *key != "own" || !config.animations.loader_frames.is_empty());
            all
        }
        Kind::Bars => names::<Bars>(),
        Kind::Screen => names::<Screens>(),
        Kind::Player => names::<Decks>(),
    }
}

impl App {
    /// El taller, si está abierto.
    pub fn studio(&self) -> Option<&Studio> {
        if let Some(Dialog::Studio(studio)) = &self.dialog { Some(studio) } else { None }
    }

    /// Cómo se llama una fila.
    pub fn art_name<'a>(&self, kind: Kind, row: &'a Row) -> &'a str {
        match row {
            Row::New if kind == Kind::Player => "Crear uno nuevo…",
            Row::New => "Crear una nueva…",
            Row::Own(file) => file_name(file),
            Row::Known(key) => known(kind, &self.config).iter().find(|(name, _)| name == key).map_or("", |(_, t)| t),
            Row::Example(art) => art.name,
            Row::Guide => "Leer cómo se hacen…",
            Row::Folder => "Abrir la carpeta…",
        }
    }

    /// Si es la que se está usando.
    pub fn uses_art(&self, kind: Kind, moment: Option<Moment>, row: &Row) -> bool {
        let key = match row {
            Row::Own(file) => &**file,
            Row::Known(key) => key,
            _ => return false,
        };
        let transitions = &self.config.transitions;
        match kind {
            Kind::Transition => {
                let one = moment.as_ref().map_or(&Moment::ALL[..], std::slice::from_ref);
                one.iter().all(|moment| moment.of(transitions).key() == key)
            }
            Kind::Scene => self.config.scene.name == key,
            Kind::Loader => self.config.animations.loader.key() == key,
            Kind::Bars => self.config.visualizer.style.key() == key,
            Kind::Screen => self.config.layout.screen.key() == key,
            Kind::Player => self.config.layout.player.key() == key,
        }
    }

    fn art_rows(&self, kind: Kind) -> Vec<Row> {
        let own = self.config.arts(kind);
        // El que ya se ha copiado está entre los de la persona.
        let copied = |art: &Included| own.iter().any(|file| file_name(file) == art.name);
        let examples: Vec<_> = included(kind).filter(|art| art.like.is_none() && !copied(art)).collect();
        let known = known(kind, &self.config);
        let mut rows = vec![Row::New];
        rows.extend(own.into_iter().map(Row::Own));
        rows.extend(known.into_iter().map(|(key, _)| Row::Known(key)));
        rows.extend(examples.into_iter().map(Row::Example));
        rows.extend([Row::Guide, Row::Folder]);
        rows
    }

    /// Abre el taller en una animación o, sin decir cuál, en la que se está usando.
    pub(super) fn open_studio(&mut self, kind: Kind, moment: Option<Moment>, file: Option<&str>) {
        let rows = self.art_rows(kind);
        let at = |row: &Row| match file {
            Some(file) => matches!(row, Row::Own(own) if own == file),
            None => self.uses_art(kind, moment, row),
        };
        let mut studio = Studio {
            kind,
            moment,
            selected: rows.iter().position(at).unwrap_or(0),
            rows,
            offset: Cell::new(0),
            sample: Sample::Words,
            time: Duration::ZERO,
            last: None,
            touched: None,
            saved: None,
            checked: None,
        };
        self.show_sample(&mut studio);
        self.dialog = Some(Dialog::Studio(Box::new(studio)));
    }

    /// Prepara la muestra de la fila elegida, desde el principio.
    fn show_sample(&self, studio: &mut Studio) {
        studio.saved = None;
        let parse = |text: &str| match studio.kind {
            Kind::Screen => Map::parse(text).map(|map| Sample::Map(Box::new(map))),
            Kind::Player => Deck::parse(text).map(|deck| Sample::Deck(Box::new(deck))),
            kind => Art::parse(kind, text).map(|art| Sample::Own(Arc::new(art))),
        };
        studio.sample = match studio.row() {
            Row::Known(key) if studio.kind.is_design() => {
                parse(art::known(studio.kind, key).unwrap_or_default()).unwrap_or_else(Sample::Bad)
            }
            Row::Known("" | "none") | Row::New | Row::Guide | Row::Folder => Sample::Words,
            Row::Known(key) => Sample::Known(key),
            Row::Example(art) => parse(art.text).unwrap_or_else(Sample::Bad),
            Row::Own(file) => {
                let file = self.config.file_of(file);
                // Antes de leerlo: si cambia mientras tanto, se vuelve a leer.
                studio.saved = stamp(&file);
                let sample = match studio.kind {
                    Kind::Screen => Map::open(&file).map(|map| Sample::Map(Box::new(map))),
                    Kind::Player => Deck::open(&file).map(|deck| Sample::Deck(Box::new(deck))),
                    kind => Art::open(kind, &file).map(|art| Sample::Own(Arc::new(art))),
                };
                sample.unwrap_or_else(Sample::Bad)
            }
        };
        studio.time = Duration::ZERO;
        studio.last = None;
        studio.touched = None;
    }

    /// Pone al día la lista: puede haber archivos nuevos.
    pub(super) fn refresh_studio(&mut self) {
        let Some(Dialog::Studio(mut studio)) = self.dialog.take_if(|dialog| matches!(dialog, Dialog::Studio(_))) else {
            return;
        };
        let row = studio.row().clone();
        studio.rows = self.art_rows(studio.kind);
        let at = studio.rows.iter().position(|other| *other == row);
        studio.selected = at.unwrap_or(studio.selected).min(studio.rows.len() - 1);
        self.show_sample(&mut studio);
        self.dialog = Some(Dialog::Studio(studio));
    }

    /// Cuánto falta para volver a mirar la muestra: moverla o ver si ha cambiado su archivo.
    pub(super) fn next_studio(&self, now: Instant) -> Option<Duration> {
        let studio = self.studio()?;
        let period = if studio.moves(now) {
            Duration::from_secs(1) / studio.fps(&self.config)
        } else if matches!(studio.row(), Row::Own(_)) && studio.since(now) < WATCHED {
            LOOK
        } else {
            return None;
        };
        Some(studio.last.map_or(Duration::ZERO, |last| (last + period).saturating_duration_since(now)))
    }

    /// Si la muestra se está moviendo.
    pub(super) fn studio_moves(&self, now: Instant) -> bool {
        self.studio().is_some_and(|studio| studio.moves(now))
    }

    /// Mueve la muestra si ya toca, y la cambia si se ha guardado su archivo. Devuelve si hay algo que volver a
    /// dibujar.
    pub(super) fn watch_studio(&mut self, now: Instant) -> bool {
        if !self.next_studio(now).is_some_and(|wait| wait.is_zero()) {
            return false;
        }
        let Some(Dialog::Studio(mut studio)) = self.dialog.take() else { return false };
        let period = Duration::from_secs(1) / studio.fps(&self.config);
        if let (true, Some(last)) = (studio.moves(now), studio.last) {
            studio.time += now.saturating_duration_since(last).min(period * 3);
        }
        studio.last = Some(now);
        studio.touched.get_or_insert(now);
        let mut changed = false;
        if studio.checked.is_none_or(|checked| checked + LOOK <= now) {
            studio.checked = Some(now);
            if let Row::Own(file) = studio.row() {
                changed = stamp(&self.config.file_of(file)) != studio.saved;
            }
        }
        if changed {
            self.show_sample(&mut studio);
            (studio.last, studio.touched) = (Some(now), Some(now));
        }
        self.dialog = Some(Dialog::Studio(studio));
        if changed {
            // Si es la que se está usando, también cambia ahí.
            let _ = self.set_scene(true) | self.set_arts(true) | self.set_designs(true);
            self.set_ears();
        }
        true
    }

    /// Una tecla en el taller. Devuelve si sigue abierto.
    pub(super) fn studio_key(&mut self, studio: &mut Studio, ev: &KeyEvent, action: Option<Action>) -> bool {
        studio.touched = None;
        let (kind, moment) = (studio.kind, studio.moment);
        let all = Kind::ALL.len();
        let at = Kind::ALL.iter().position(|other| *other == kind).unwrap_or(0);
        let mut turn = |forward: bool| {
            // Todos los momentos y, el primero, para todos a la vez.
            let len = Moment::ALL.len() + 1;
            let now = moment.and_then(|moment| Moment::ALL.iter().position(|m| *m == moment)).map_or(0, |at| at + 1);
            let next = (now + if forward { 1 } else { len - 1 }) % len;
            studio.moment = next.checked_sub(1).map(|at| Moment::ALL[at]);
        };
        match (ev.code, action) {
            (KeyCode::Tab, _) | (_, Some(Action::SwitchPanel)) => {
                self.open_studio(Kind::ALL[(at + 1) % all], moment, None);
            }
            (KeyCode::BackTab, _) => self.open_studio(Kind::ALL[(at + all - 1) % all], moment, None),
            (KeyCode::Left, _) | (_, Some(Action::SeekBack)) if kind == Kind::Transition => turn(false),
            (KeyCode::Right, _) | (_, Some(Action::SeekForward)) if kind == Kind::Transition => turn(true),
            (_, Some(Action::Back | Action::Customize)) => self.open_look(match (kind, moment) {
                (Kind::Transition, Some(moment)) => Look::Passing(moment),
                (Kind::Transition, None) => Look::Studio,
                (Kind::Scene, _) => Look::Scene,
                (Kind::Loader, _) => Look::Loader,
                (Kind::Bars, _) => Look::Bars,
                (Kind::Screen, _) => Look::Screen,
                (Kind::Player, _) => Look::Deck,
            }),
            (_, Some(Action::Select)) => match studio.row().clone() {
                Row::New => self.ask_name(Naming::Art(kind, moment), None),
                Row::Guide => match self.config.write_guide(kind) {
                    Ok(file) => self.edit = Some(file),
                    Err(e) => self.notice = Some(e),
                },
                Row::Folder => match self.config.create_folder(kind.folder()) {
                    Ok(folder) => self.links.push(folder.display().to_string()),
                    Err(e) => self.notice = Some(e),
                },
                row => match &studio.sample {
                    Sample::Bad(_) => {
                        let edit = self.config.keys.label(Action::Rename);
                        self.notice = Some(format!("Antes hay que arreglar el error: pulsa {edit} para editarlo"));
                    }
                    _ => {
                        if let Err(e) = self.use_art(kind, moment, &row) {
                            self.notice = Some(e);
                        }
                    }
                },
            },
            (_, Some(Action::Rename)) => {
                if let Err(e) = self.edit_art(kind, moment, studio.row()) {
                    self.notice = Some(e);
                }
            }
            (KeyCode::Delete | KeyCode::Backspace, _) | (_, Some(Action::QueueRemove)) => match studio.row() {
                Row::Own(file) => {
                    self.dialog = Some(Dialog::Confirm {
                        title: if kind.is_design() { "Borrar el diseño" } else { "Borrar la animación" },
                        question: format!("¿Borrar «{}»? El archivo no se puede recuperar.", file_name(file)),
                        accept: "borrar",
                        what: Confirmed::Art { kind, moment, file: file.clone() },
                    });
                }
                _ => self.notice = Some("Solo se puede borrar lo que has hecho tú".into()),
            },
            _ => {
                let before = studio.selected;
                move_in(&mut studio.selected, studio.rows.len(), action);
                if studio.selected != before {
                    self.show_sample(studio);
                }
            }
        }
        self.dialog.is_none()
    }

    /// Usa un diseño o una animación donde toca.
    fn use_art(&mut self, kind: Kind, moment: Option<Moment>, row: &Row) -> Result<(), String> {
        let key = match row {
            Row::Own(file) => file.clone(),
            Row::Known(key) => (*key).into(),
            Row::Example(art) => self.config.create_art(kind, art.name, art.text)?,
            _ => return Ok(()),
        };
        self.notice = None;
        let value = quoted(&key);
        let place = match kind {
            Kind::Transition => {
                for moment in moment.as_ref().map_or(&Moment::ALL[..], std::slice::from_ref) {
                    self.configure(&Setting::new("transitions", moment.key(), value.clone()));
                }
                moment.map_or("Todas las transiciones", |moment| Look::Passing(moment).name())
            }
            Kind::Scene => {
                self.decorate(&[Setting::new("scene", "name", value)]);
                "Dibujo que se mueve"
            }
            Kind::Loader => {
                self.configure(&Setting::new("animations", "loader", value));
                "Mientras carga"
            }
            Kind::Bars => {
                self.configure(&Setting::new("visualizer", "style", value));
                if !self.config.visualizer.enabled {
                    self.configure(&Setting::new("visualizer", "enabled", "true".into()));
                }
                "Barras de sonido"
            }
            Kind::Screen => {
                self.with_player(value).iter().for_each(|setting| self.configure(setting));
                "Pantalla"
            }
            Kind::Player => {
                self.configure(&Setting::new("layout", "player", value));
                "Reproductor"
            }
        };
        // Lo que se acaba de elegir es para verlo.
        let animated = matches!(kind, Kind::Transition | Kind::Loader) && key != "none";
        let on = animated && !self.config.animations.enabled;
        if on {
            self.configure(&Setting::new("animations", "enabled", "true".into()));
        }
        let still = kind == Kind::Scene && !key.is_empty() && !self.config.scene.always && !self.player.is_playing();
        let also = match (on, still) {
            (true, _) => ". Se han encendido las animaciones",
            (_, true) => ". Se mueve mientras suena algo",
            _ => "",
        };
        let name = self.art_name(kind, row).to_owned();
        self.notice.get_or_insert(format!("{place}: {name}{also}"));
        if let Row::Example(_) = row {
            self.open_studio(kind, moment, Some(&key));
        }
        Ok(())
    }

    /// Abre el archivo de una para cambiarla. De las incluidas se hace antes una copia.
    fn edit_art(&mut self, kind: Kind, moment: Option<Moment>, row: &Row) -> Result<(), String> {
        let (name, text) = match row {
            Row::Own(file) => {
                self.edit = Some(self.config.file_of(file));
                self.notice = Some("Cada vez que guardes el archivo, lo verás aquí".into());
                return Ok(());
            }
            Row::New | Row::Guide | Row::Folder => return Err("Elige antes cuál".into()),
            Row::Example(art) => (art.name.to_owned(), art.text.to_owned()),
            Row::Known(key) => match included(kind).find(|art| art.like == Some(key)) {
                Some(art) => (art.name.to_owned(), art.text.to_owned()),
                None => {
                    let loader = Loader::ALL.iter().find(|(_, name, _)| kind == Kind::Loader && name == key);
                    let text = loader.and_then(|(loader, ..)| ui::loader::written(*loader, self));
                    let text = text.ok_or("Esta no se puede copiar: elige otra, o crea una nueva")?;
                    (self.art_name(kind, row).to_owned(), text)
                }
            },
        };
        let taken = self.config.arts(kind);
        let free = |name: &String| !taken.iter().any(|file| file_name(file) == name);
        let mut names = (1..).map(|n| if n == 1 { format!("mi-{name}") } else { format!("mi-{name}-{n}") });
        let copy = names.find(free).unwrap_or_default();
        let file = self.config.create_art(kind, &copy, &text)?;
        self.edit_new(kind, moment, &file);
        self.notice = Some(format!("Se ha hecho una copia, «{copy}». Cada vez que la guardes, lo verás aquí"));
        Ok(())
    }

    /// Crea un diseño o una animación que ya hace algo, para cambiarlo.
    pub(super) fn create_art(&mut self, name: &str, kind: Kind, moment: Option<Moment>) -> Result<(), String> {
        let file = self.config.create_art(kind, name, blank(kind))?;
        self.edit_new(kind, moment, &file);
        self.notice = Some("Se ha abierto su archivo. Cada vez que lo guardes, lo verás aquí".into());
        Ok(())
    }

    fn edit_new(&mut self, kind: Kind, moment: Option<Moment>, file: &str) {
        self.edit = Some(self.config.file_of(file));
        self.open_studio(kind, moment, Some(file));
    }

    /// La persona ha dicho que sí. Lo que la usaba vuelve a lo de siempre.
    pub(super) fn delete_art(&mut self, kind: Kind, moment: Option<Moment>, file: &str) {
        let row = Row::Own(file.to_owned());
        let used: Vec<(&'static str, &'static str)> = match kind {
            Kind::Transition => {
                let used = Moment::ALL.into_iter().filter(|moment| self.uses_art(kind, Some(*moment), &row));
                used.map(|moment| ("transitions", moment.key())).collect()
            }
            _ if !self.uses_art(kind, None, &row) => Vec::new(),
            Kind::Scene => vec![("scene", "name")],
            Kind::Loader => vec![("animations", "loader")],
            Kind::Bars => vec![("visualizer", "style")],
            Kind::Screen => vec![("layout", "screen")],
            Kind::Player => vec![("layout", "player")],
        };
        let done = fs::remove_file(self.config.file_of(file)).map_err(|e| format!("No se ha podido borrar: {e}"));
        if done.is_ok() {
            for (section, key) in used {
                if kind == Kind::Scene {
                    self.decorate(&[Setting::new(section, key, quoted(""))]);
                } else {
                    self.configure(&Setting { section, key, value: None });
                }
            }
        }
        self.notice = Some(done.map_or_else(|e| e, |()| format!("Borrada: {}", file_name(file))));
        self.open_studio(kind, moment, None);
    }
}

/// Lo que cambia al guardar un archivo.
fn stamp(file: &Path) -> Option<(SystemTime, u64)> {
    let about = fs::metadata(file).ok()?;
    Some((about.modified().ok()?, about.len()))
}
