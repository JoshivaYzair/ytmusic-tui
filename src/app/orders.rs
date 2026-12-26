//! Lo que hace cada orden, y poner a sonar lo que se nombra en ellas.

use std::path::Path;

use super::look::ELSEWHERE;
use super::*;
use crate::command::{self, Kind, Options, fold, likeness};
use crate::config::{entries, quoted};
use crate::layout::{Bars, Highlight, Listed, file_name};
use crate::link;
use crate::player::{Repeat, any};
use crate::theme::PARTS;
use crate::{art, scene, window};

/// Algo que se ha pedido con una orden y que suena, o va a la cola, cuando llega.
#[derive(Debug)]
pub(super) struct Asked {
    pub list: List,
    name: Box<str>,
    then: Then,
}

#[derive(Debug, Clone, Copy)]
enum Then {
    /// Las canciones de una lista.
    Play(Options),
    /// El primer resultado de una búsqueda, o el que digan las opciones.
    Pick(Options),
    /// Lo que falta de la lista que ya suena, mientras la cola siga siendo la suya.
    Rest(u32),
}

impl Then {
    /// Si va a la cola sin tocar lo que suena.
    fn queues(self) -> bool {
        matches!(self, Self::Play(options) | Self::Pick(options) if options.queue)
    }
}

impl App {
    /// Hace una orden con lo que lleva detrás. Las que hacen sonar, buscan o abren algo dependen de la
    /// fila que se elija: no pasan por aquí.
    pub(super) fn order(&mut self, kind: Kind, rest: &str, now: Instant) -> Result<(), String> {
        let action = |app: &mut Self, action| {
            app.act(action, now);
            Ok(())
        };
        match kind {
            Kind::Do(what) => return action(self, what),
            Kind::Help => return action(self, Action::Help),
            Kind::Pause => return action(self, Action::PlayPause),
            Kind::Next if rest.is_empty() => return action(self, Action::Next),
            Kind::Repeat if rest.is_empty() => return action(self, Action::Repeat),
            Kind::Shuffle if rest.is_empty() => return action(self, Action::Shuffle),
            Kind::Queue if rest.is_empty() => return action(self, Action::QueueShow),
            Kind::Save if rest.is_empty() => return action(self, Action::Save),
            Kind::Theme if rest.is_empty() => return action(self, Action::Theme),
            Kind::Visualizer if rest.is_empty() => return action(self, Action::Visualizer),
            Kind::Customize if rest.is_empty() => return action(self, Action::Customize),
            Kind::Lyrics if rest.is_empty() => return action(self, Action::Lyrics),
            Kind::Keys => self.open_keyboard(None),
            Kind::Next => {
                let queue = &self.player.queue;
                let left = queue.len().saturating_sub(queue.position() + 1);
                match rest.parse::<usize>() {
                    Ok(n) if (1..=left).contains(&n) => self.player.jump(self.player.queue.position() + n),
                    Ok(_) => return Err(format!("En la cola quedan {}", songs(left))),
                    Err(_) => return Err("Escribe cuántas canciones saltar, como /siguiente 2".into()),
                }
            }
            Kind::Queue => match rest.parse::<usize>() {
                Ok(n) if (1..=self.player.queue.len()).contains(&n) => self.player.jump(n - 1),
                Ok(_) => return Err(format!("La cola tiene {}", songs(self.player.queue.len()))),
                Err(_) => return Err("Escribe el número de una canción de la cola, como /cola 5".into()),
            },
            Kind::Seek => self.seek(rest, now)?,
            Kind::Volume => {
                self.player
                    .set_volume(amount(rest, self.player.volume).ok_or("Escribe un número de 0 a 100, +10 o -10")?);
                self.show_volume(now);
            }
            Kind::Repeat => {
                self.player.repeat = match &*fold(rest) {
                    "todo" | "all" | "lista" => Repeat::All,
                    "una" | "one" | "1" => Repeat::One,
                    other => match command::yes(other) {
                        Some(true) => Repeat::All,
                        Some(false) => Repeat::Off,
                        None => return Err("Escribe todo, una o no".into()),
                    },
                };
                self.notice = Some(format!("Repetir: {}", self.player.repeat.label()));
            }
            Kind::Shuffle => {
                if yes_or_no(rest)? != self.player.queue.is_shuffled() {
                    self.act(Action::Shuffle, now);
                }
            }
            Kind::Animations => {
                let on = if rest.is_empty() { !self.config.animations.enabled } else { yes_or_no(rest)? };
                self.set("animations", "enabled", on.to_string());
                self.notice.get_or_insert(format!("Animaciones: {}", if on { "sí" } else { "no" }));
            }
            Kind::Visualizer => {
                let style = Bars::ALL.iter().find(|(_, key, text)| [fold(key), fold(text)].contains(&fold(rest)));
                let own = || closest(self.config.arts(art::Kind::Bars), rest);
                let style = match (style, command::yes(rest)) {
                    (Some((_, key, _)), _) => Some((*key).to_owned()),
                    (_, Some(_)) => None,
                    _ => Some(own().ok_or("Escribe sí, no o el nombre de unas barras")?),
                };
                let on = style.is_some() || yes_or_no(rest)?;
                if let Some(key) = style {
                    self.set("visualizer", "style", quoted(&key));
                }
                if on != self.config.visualizer.enabled {
                    self.toggle_spectrum();
                }
            }
            Kind::Save => self.save_in(rest)?,
            Kind::Links => self.links_from(rest),
            Kind::New if !link::find(rest).0.is_empty() => self.links_from(rest),
            Kind::New => self.name(rest, &Naming::New, None)?,
            Kind::Theme => {
                let name = closest(self.config.themes(), rest).ok_or("No hay ningún tema que se llame así")?;
                self.config.set(&Setting::new("theme", "name", quoted(&name)))?;
                self.configured();
                self.notice = Some(format!("Tema: {name}"));
            }
            Kind::Background => self.background_from(rest)?,
            Kind::Scene => {
                let known = scene::ALL.iter().find(|(name, text)| [fold(name), fold(text)].contains(&fold(rest)));
                let name = match (known, command::yes(rest)) {
                    (Some((name, _)), _) => (*name).to_owned(),
                    (_, Some(false)) => String::new(),
                    _ => closest(self.config.arts(art::Kind::Scene), rest)
                        .ok_or("No hay ningún dibujo que se llame así")?,
                };
                self.decorate(&[Setting::new("scene", "name", quoted(&name))]);
                let name = if name.is_empty() { "ninguno" } else { file_name(&name) };
                self.notice.get_or_insert(format!("Dibujo que se mueve: {name}"));
            }
            Kind::Studio => {
                let (kind, name) = command::creating(rest);
                if !rest.is_empty() && (kind.is_none() || !name.is_empty()) {
                    return Err("Escribe pantallas, reproductores, transiciones, fondos, cargas o barras".into());
                }
                self.open_studio(kind.unwrap_or(art::Kind::Screen), None, None);
            }
            Kind::Create => match command::creating(rest) {
                (Some(kind), "") => self.ask_name(Naming::Art(kind, None), None),
                (Some(kind), name) => self.create_art(name, kind, None)?,
                (None, name) if !link::find(name).0.is_empty() => self.links_from(name),
                (None, name) => self.name(name, &Naming::New, None)?,
            },
            Kind::Font => self.font(rest)?,
            Kind::Lyrics if rest.starts_with(char::is_alphabetic) => {
                let what = fold(rest);
                let names = ["palabra", "llenando", "linea"].into_iter().zip(Highlight::ALL);
                let found = names.into_iter().find(|(name, (_, key, _))| name.starts_with(&what) || *key == what);
                let (_, (_, key, text)) =
                    found.ok_or("Escribe palabra, llenando o linea. El tipo de letra se cambia con /fuente")?;
                self.set("lyrics", "highlight", format!("\"{key}\""));
                self.notice = Some(format!("En la letra se resalta: {text}"));
            }
            Kind::Lyrics => {
                let secs = rest.replace(',', ".").parse::<f64>().ok().filter(|secs| secs.is_finite());
                let why = "Escribe +0,5, -0,5 o 0. El tipo de letra se cambia con /fuente";
                let ms = secs.ok_or(why)? * 1000.0;
                // Con signo, a partir de donde esté.
                let from = if rest.starts_with(['+', '-']) { self.own_ahead() } else { 0 };
                self.set_ahead(from.saturating_add(ms.round() as i32));
            }
            Kind::Customize => {
                let group = Look::GROUPS.iter().find(|(name, _)| likeness(&fold(name), &fold(rest)).is_some());
                let (_, rows) = group.ok_or("No hay ningún grupo que se llame así")?;
                self.customize();
                self.open_look(rows[0].0);
            }
            Kind::Section => {
                let like = |(_, key, _, name): &&(What, &str, &str, &str)| {
                    [key, name].into_iter().any(|own| likeness(&fold(own), &fold(rest)).is_some())
                };
                // Escrita entera manda sobre las que se parecen.
                let exact = What::SECTIONS.iter().find(|(_, key, ..)| *key == fold(rest));
                let (what, ..) = exact.or(What::SECTIONS.iter().find(like)).ok_or("No hay ninguna sección así")?;
                self.open_section_look(*what, Trait::Place);
            }
            Kind::Set => self.set_option(rest)?,
            Kind::Account if self.account => self.open_section(Section::Library, now),
            Kind::Account => self.menu(Menu::Connect),
            Kind::Play | Kind::Add | Kind::Search | Kind::Go => unreachable!("dependen de la fila elegida"),
        }
        Ok(())
    }

    fn set(&mut self, section: &'static str, key: &'static str, value: String) {
        self.configure(&Setting::new(section, key, value));
    }

    fn seek(&mut self, rest: &str, now: Instant) -> Result<(), String> {
        if self.player.track().is_none() {
            return Err("No suena nada".into());
        }
        let secs = |text: &str| command::clock(text).or_else(|| text.parse().ok().map(Duration::from_secs));
        let at = self.player.position(now);
        let to = match (rest.strip_prefix('+'), rest.strip_prefix('-')) {
            (Some(more), _) => secs(more).map(|more| at.saturating_add(more)),
            (_, Some(less)) => secs(less).map(|less| at.saturating_sub(less)),
            _ => secs(rest),
        };
        self.player.go_to(to.ok_or("Escribe un punto, como 1:30, o cuánto, como +20 o -20")?);
        Ok(())
    }

    /// Guarda la canción elegida, o la que suena, en una playlist; si no la hay, la crea.
    fn save_in(&mut self, name: &str) -> Result<(), String> {
        let track = self.selected_track().or(self.player.track()).cloned().ok_or("Elige antes una canción")?;
        let own = self.library.playlists().iter().find(|p| fold(&p.name) == fold(name)).map(|p| p.id);
        match own {
            Some(id) => self.add_to(&Playlist::Pc(id), &track),
            None => self.name(name, &Naming::New, Some(&track))?,
        }
        Ok(())
    }

    fn background_from(&mut self, rest: &str) -> Result<(), String> {
        if rest.is_empty() {
            self.open_gallery();
        } else if command::yes(rest) == Some(false) {
            self.use_image("");
        } else if let Some(image) = closest(self.config.backgrounds(), rest) {
            self.use_image(&image);
        } else {
            let path = Path::new(rest.trim_matches(['"', '\'']));
            if !path.is_file() {
                return Err("No está en tu carpeta fondos ni es un archivo de este PC".into());
            }
            let image = self.config.import_background(path)?;
            self.use_image(&image);
        }
        Ok(())
    }

    /// `Consolas 14`, solo el nombre o solo el tamaño.
    fn font(&mut self, rest: &str) -> Result<(), String> {
        if !self.has_window(Look::Font) {
            if !window::SUPPORTED {
                return Err(ELSEWHERE.into());
            }
            self.ask_window();
            return Ok(());
        }
        let (name, last) = rest.rsplit_once(' ').unwrap_or(("", rest));
        let (name, size) = if last.parse::<u16>().is_ok() { (name.trim(), Some(last)) } else { (rest, None) };
        if !name.is_empty() {
            let name = closest(window::installed(), name).ok_or("Ese tipo de letra no está instalado en este PC")?;
            self.write(Look::Font, &name)?;
        }
        if let Some(size) = size {
            self.write(Look::FontSize, size)?;
        }
        self.notice = Some(format!("Tipo de letra: {}, {}", self.look(Look::Font), self.look(Look::FontSize)));
        Ok(())
    }

    /// `layout.borders double`: cualquier opción de la configuración, donde se vaya a notar.
    fn set_option(&mut self, rest: &str) -> Result<(), String> {
        let (name, value) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let (name, value) = (fold(name), value.trim());
        let option = entries().into_iter().find(|option| option.name() == name);
        let option = option.ok_or_else(|| format!("No hay ninguna opción que se llame «{name}»"))?;
        let setting = option.setting(value)?;
        match (option.section, PARTS.iter().position(|(key, ..)| *key == option.key)) {
            ("theme", Some(part)) => return self.paint(part, value),
            ("background" | "scene", _) => self.config.set_in_theme(&[setting])?,
            _ => self.config.set(&setting)?,
        }
        self.configured();
        self.notice.get_or_insert(format!("{name}: {}", self.config.value(&option)));
        Ok(())
    }

    /// Hace sonar algo, o lo añade a la cola, con sus opciones. Lo que no está en este PC se pide, y suena
    /// al llegar.
    pub(super) fn put_on(&mut self, target: Target, options: Options) -> Result<(), String> {
        let read = |songs: io::Result<Vec<Arc<Track>>>| songs.map_err(|e| format!("No se han podido leer: {e}"));
        let list = match target {
            Target::Here => {
                let view = self.view();
                let songs = match view.items() {
                    None => self.queued(),
                    Some(items) => items
                        .iter()
                        .filter_map(|item| match item {
                            Item::Track(track) => Some(track.clone()),
                            _ => None,
                        })
                        .collect(),
                };
                let name = self.title().to_owned();
                return self.start(songs, options, &name).map(|_| ());
            }
            Target::Queue => return self.start(self.queued(), options, "La cola").map(|_| ()),
            Target::Liked => return self.start(read(self.library.liked())?, options, "Me gusta").map(|_| ()),
            Target::Recent => return self.start(self.library.history(), options, "Recientes").map(|_| ()),
            Target::Song(track) => return self.start_song(track, options),
            Target::Find(query, filter) => {
                let request = Request::Search { query: query.clone(), filter };
                self.ask_for(request, query, Then::Pick(options));
                return Ok(());
            }
            Target::List(list) => list,
        };
        if let Some(id) = own_id(&list) {
            return self.start(read(self.library.songs(id))?, options, &list.title).map(|_| ());
        }
        self.ask_for(contents(&list), list.title.clone(), Then::Play(options));
        Ok(())
    }

    fn queued(&self) -> Vec<Arc<Track>> {
        (0..self.player.queue.len()).filter_map(|i| self.player.queue.get(i)).cloned().collect()
    }

    fn ask_for(&mut self, request: Request, name: Box<str>, then: Then) {
        self.notice = Some(format!("Buscando «{name}»…"));
        if !then.queues() {
            // Solo puede sonar lo último que se pide.
            self.asked.retain(|asked| asked.then.queues());
        }
        self.ask_more(Asked { list: List::new(request), name, then });
    }

    fn ask_more(&mut self, mut asked: Asked) {
        if let Some(job) = asked.list.next(&mut self.last_id) {
            self.asked.push(asked);
            self.send(job);
        }
    }

    /// Ha llegado lo que se pidió con una orden.
    pub(super) fn arrived(&mut self, mut asked: Asked, result: Result<Page, Error>) {
        let before = asked.list.items.len();
        asked.list.receive(result);
        if let Load::Failed(e) = &asked.list.load {
            // Lo que falta de una lista que ya suena puede faltar.
            if !matches!(asked.then, Then::Rest(_)) {
                self.notice = Some(e.to_string());
            }
            return;
        }
        let done = match asked.then {
            Then::Pick(options) => self.pick(asked, options),
            Then::Play(options) => self.play_list(asked, options),
            Then::Rest(stamp) => {
                let mut new = tracks(&asked.list.items[before..]);
                let mut more = true;
                if let Request::ForYou { seeds, .. } = &asked.list.request {
                    // Un solo grupo. Si no había canciones parecidas, lo que llega es otra cosa.
                    if !asked.list.more.as_deref().is_some_and(is_group) {
                        new.clear();
                    }
                    new.retain(|track| track.id != seeds[0].id);
                    more = false;
                }
                if self.player.queue.stamp == stamp {
                    self.player.queue.extend(new);
                    if more {
                        self.keep_asking(asked, stamp);
                    }
                }
                Ok(())
            }
        };
        if let Err(why) = done {
            self.notice = Some(why);
        }
        self.remember();
    }

    /// Elige un resultado de una búsqueda.
    fn pick(&mut self, asked: Asked, options: Options) -> Result<(), String> {
        let is_song = matches!(asked.list.request, Request::Search { filter: Filter::Songs, .. });
        // En una canción, el número es el puesto del resultado; en lo demás, su canción.
        let at = if is_song { options.start.unwrap_or(1) - 1 } else { 0 };
        let none = || format!("No se ha encontrado nada con «{}»", asked.name);
        let mut found = asked.list.items.iter().filter(|item| matches!(item, Item::Track(_) | Item::Collection(_)));
        match found.nth(at).ok_or_else(none)? {
            Item::Track(track) => self.start_song(track.clone(), options),
            Item::Collection(list) => {
                self.ask_for(contents(list), list.title.clone(), Then::Play(options));
                Ok(())
            }
            _ => Err(none()),
        }
    }

    fn play_list(&mut self, asked: Asked, options: Options) -> Result<(), String> {
        let songs = first_songs(&asked.list.items);
        // La canción por la que se quiere empezar puede estar más abajo.
        if options.start.is_some_and(|n| n > songs.len()) && asked.list.has_more() {
            self.ask_more(asked);
            return Ok(());
        }
        if self.start(songs, options, &asked.name)? {
            self.keep_asking(asked, self.player.queue.stamp);
        }
        Ok(())
    }

    /// Sigue pidiendo lo que falta de una lista que ya suena.
    fn keep_asking(&mut self, mut asked: Asked, stamp: u32) {
        if asked.list.has_more() {
            asked.then = Then::Rest(stamp);
            self.ask_more(asked);
        }
    }

    /// Una canción suelta: detrás van otras parecidas, salvo que se quiera en bucle.
    fn start_song(&mut self, track: Arc<Track>, options: Options) -> Result<(), String> {
        let alone = options.repeat.is_some() || !self.config.player.similar;
        let options = Options { start: None, shuffle: false, ..options };
        let title = track.title.clone();
        if self.start(vec![track.clone()], options, &title)? && !alone {
            let request = Request::ForYou { seeds: Arc::new([track]), at: 0 };
            let list = List::new(request);
            self.ask_more(Asked { list, name: title, then: Then::Rest(self.player.queue.stamp) });
        }
        Ok(())
    }

    /// Hace sonar unas canciones, o las añade a la cola. Devuelve si ahora son la cola.
    fn start(&mut self, songs: Vec<Arc<Track>>, options: Options, name: &str) -> Result<bool, String> {
        let len = songs.len();
        let first = match options.start {
            _ if len == 0 => return Err(format!("En «{name}» no hay ninguna canción")),
            Some(n) if n > len => return Err(format!("«{name}» tiene {}: no hay una {n}", self::songs(len))),
            Some(n) => n - 1,
            None if options.shuffle && !options.queue => any(len),
            None => 0,
        };
        if options.shuffle && !self.player.queue.is_shuffled() {
            self.player.queue.set_shuffled(true);
        }
        if let Some(repeat) = options.repeat {
            self.player.repeat = repeat;
        }
        if let Some(volume) = options.volume {
            self.player.set_volume(volume);
        }
        if options.queue {
            songs.into_iter().skip(first).for_each(|track| self.player.queue.push(track));
            let what = if len - first == 1 { String::new() } else { format!(" ({})", self::songs(len - first)) };
            self.notice = Some(format!("Añadida a la cola: {name}{what}"));
            return Ok(false);
        }
        self.player.play_at(songs, first, options.at.unwrap_or_default());
        let what = if len == 1 { String::new() } else { format!(" ({})", self::songs(len)) };
        let options = options.text();
        let options = if options.is_empty() { options } else { format!(" · {options}") };
        self.notice = Some(format!("Suena {name}{what}{options}"));
        Ok(true)
    }
}

/// Lo que hay que pedir para ver lo que tiene una lista.
fn contents(list: &Collection) -> Request {
    match list.kind {
        CollectionKind::Mine => Request::mine(Mine::Songs(list.id.clone())),
        _ => Request::Browse(list.id.clone()),
    }
}

/// Las canciones del primer grupo que las tenga. En un artista, las más oídas; en un álbum, todas.
fn first_songs(items: &[Item]) -> Vec<Arc<Track>> {
    let is_song = |item: &&Item| matches!(item, Item::Track(_));
    let start = items.iter().position(|item| is_song(&item)).unwrap_or(items.len());
    let group: Vec<_> = items[start..].iter().take_while(is_song).cloned().collect();
    tracks(&group)
}

fn tracks(items: &[Item]) -> Vec<Arc<Track>> {
    let track = |item: &Item| if let Item::Track(track) = item { Some(track.clone()) } else { None };
    items.iter().filter_map(track).collect()
}

fn songs(n: usize) -> String {
    if n == 1 { "1 canción".into() } else { format!("{n} canciones") }
}

fn yes_or_no(text: &str) -> Result<bool, String> {
    command::yes(text).ok_or_else(|| "Escribe sí o no".into())
}

/// `50`, `50%`, `+10` o `-10`, sin salirse de 0 a 100.
fn amount(text: &str, now: u8) -> Option<u8> {
    let text = text.trim_end_matches('%').trim_end();
    let relative = text.starts_with(['+', '-']);
    let n: i32 = text.parse().ok()?;
    let to = if relative { i32::from(now).saturating_add(n) } else { n };
    Some(to.clamp(0, 100) as u8)
}

/// El que se llama así o, si no, el que más se parece. De un archivo cuenta solo su nombre.
fn closest(all: Vec<String>, wanted: &str) -> Option<String> {
    let wanted = fold(wanted);
    let rank = |name: &String| likeness(&fold(name.rsplit(['/', '\\']).next().unwrap_or(name)), &wanted);
    all.into_iter().filter_map(|name| Some((rank(&name)?, name))).min_by_key(|(rank, _)| *rank).map(|(_, name)| name)
}
