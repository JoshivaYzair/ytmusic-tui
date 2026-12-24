//! Cambiar una sección de la pantalla sin salir de la aplicación: su sitio, su forma y cómo se viste. Y las entradas
//! de Library: cuáles se ven, en qué orden, cómo se llaman y su icono.

use super::look::{BACKGROUNDS, INKS, next, turn};
use super::*;
use crate::art::Kind;
use crate::config::quoted;
use crate::design::dress::OPTIONS;
use crate::design::{Ink, Size, Skin};
use crate::layout::{Borders, Listed, Pick, Shape, Side};
use crate::theme::{BASIC, PARTS};

/// Lo que se cambia de una sección.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trait {
    Place,
    Order,
    Shape,
    Icons,
    Entries,
    Text,
    Background,
    Borders,
    BorderColor,
    Title,
    TitleAlign,
    TitleColor,
    Color,
    Accent,
    Selected,
    Align,
    Padding,
    Width,
    Height,
    Reset,
}

/// Los textos que se ofrecen para la sección de texto; escribiéndolo vale cualquiera.
pub(super) const TEXTS: [&str; 4] =
    ["♪ ♫ ♪", "Mi música", "·:*¨ ♪ ¨*:·  Mi música  ·:*¨ ♫ ¨*:·", "╭───────────╮\n│ Mi música │\n╰───────────╯"];
/// Lo que recorren las flechas en el ancho y en el alto; el primero es el de siempre.
const WIDTHS: [&str; 12] = ["", "16", "20", "24", "28", "32", "36", "40", "50", "30%", "40%", "50%"];
const HEIGHTS: [&str; 12] = ["", "1", "2", "3", "4", "5", "6", "8", "10", "14", "30%", "50%"];
/// Lo más que se separa con las flechas.
const PADDING: usize = 4;

impl Trait {
    /// Lo que se puede cambiar de una, en el orden en que se enseña.
    pub fn of(what: What) -> Vec<Self> {
        use Trait::*;
        const ALL: [Trait; 20] = [
            Place,
            Order,
            Shape,
            Icons,
            Entries,
            Text,
            Background,
            Borders,
            BorderColor,
            Title,
            TitleAlign,
            TitleColor,
            Color,
            Accent,
            Selected,
            Align,
            Padding,
            Width,
            Height,
            Reset,
        ];
        ALL.into_iter().filter(|own| own.fits(what)).collect()
    }

    fn fits(self, what: What) -> bool {
        let is_menu = matches!(what, What::Sections | What::Playlists);
        match self {
            Self::Place | Self::Order | Self::Width | Self::Height => what != What::List,
            Self::Shape => !matches!(what, What::Search | What::Words),
            Self::Icons => is_menu || what.has_icon(),
            Self::Entries => what == What::Sections,
            Self::Text => what == What::Words,
            Self::Accent => is_menu || what == What::Player,
            Self::Selected => is_menu || what == What::List,
            Self::Align => is_menu || matches!(what, What::Cover | What::Lyrics | What::Now | What::Keys | What::Words),
            _ => true,
        }
    }

    pub fn name(self, what: What) -> &'static str {
        match self {
            Self::Place => "Dónde va",
            Self::Order => "Puesto en ese lado",
            Self::Shape => "Forma",
            Self::Icons => "Iconos",
            Self::Entries => "Entradas: cuáles, orden, nombre e icono…",
            Self::Text => "Texto",
            Self::Background => "Fondo",
            Self::Borders => "Borde",
            Self::BorderColor => "Color del borde",
            Self::Title => "Título",
            Self::TitleAlign => "Sitio del título",
            Self::TitleColor => "Color del título",
            Self::Color => match what {
                What::Visualizer => "Color de las barras",
                What::Lyrics => "Color de lo que se canta",
                What::Keys => "Color de las teclas",
                _ => "Color de las letras",
            },
            Self::Accent => "Color principal",
            Self::Selected => "Color de la fila elegida",
            Self::Align => "Hacia dónde va el contenido",
            Self::Padding => "Margen",
            Self::Width => "Ancho, a un lado",
            Self::Height => "Alto",
            Self::Reset => "Dejarla como venía",
        }
    }

    /// Qué se puede escribir.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Text => "Con \\n empieza otra línea",
            Self::Title => "{} es el de siempre; vacío, ninguno",
            Self::Width | Self::Height => "Celdas, o una parte, como 30%; vacío, automático",
            _ => "\"#rrggbb\", cyan, accent…; vacío, el del tema",
        }
    }

    /// Su nombre en la configuración.
    fn key(self) -> &'static str {
        match self {
            Self::Shape => "shape",
            Self::Icons => "icons",
            Self::Text => "text",
            Self::Background => "background",
            Self::Borders => "borders",
            Self::BorderColor => "border_color",
            Self::Title => "title",
            Self::TitleAlign => "title_align",
            Self::TitleColor => "title_color",
            Self::Color => "color",
            Self::Accent => "accent",
            Self::Selected => "selected_color",
            Self::Align => "align",
            Self::Padding => "padding",
            Self::Width => "width",
            Self::Height => "height",
            Self::Place | Self::Order | Self::Entries | Self::Reset => "",
        }
    }

    fn is_color(self) -> bool {
        self == Self::Background || self.key().ends_with("color") || self == Self::Accent
    }

    /// Si con Enter se escribe.
    fn is_written(self) -> bool {
        self.is_color() || matches!(self, Self::Text | Self::Title | Self::Width | Self::Height)
    }
}

/// Un color, como se escribe.
fn ink(ink: Ink) -> String {
    match ink {
        Ink::Part(part) => PARTS[part].0.into(),
        Ink::Color(color) => color.to_string().to_lowercase(),
    }
}

fn size(size: Size) -> String {
    match size {
        Size::Cells(cells) => cells.to_string(),
        Size::Percent(part) => format!("{part}%"),
    }
}

impl App {
    /// La sección tal como se está viendo: con lo que diga también la pantalla dibujada.
    pub(super) fn seen(&self, what: What) -> &Skin {
        let own = self.arts.map_skins.iter().flatten().find(|skin| skin.what == what);
        own.unwrap_or_else(|| self.skin(what))
    }

    /// Lo que dice el menú de una sección: dónde va y qué forma tiene.
    pub(super) fn section_text(&self, what: What) -> String {
        let place = self.trait_text(what, Trait::Place);
        let hidden = self.map().is_none() && what != What::List && self.side_of(what).is_none();
        if hidden || !Trait::Shape.fits(what) {
            place
        } else {
            format!("{place} · {}", self.trait_text(what, Trait::Shape))
        }
    }

    /// Lo que vale ahora una fila del cuadro de una sección.
    pub fn trait_text(&self, what: What, part: Trait) -> String {
        let (config, skin) = (&self.config, self.seen(what));
        let dress = config.sections.of(what);
        match part {
            Trait::Place if what == What::List => "en el centro".into(),
            Trait::Place => match self.map() {
                Some(map) if map.has(what) => "donde dice el diseño".into(),
                Some(_) => "no está en el diseño".into(),
                None => {
                    let place = self.side_of(what).map_or("no se ve", Side::text);
                    // Lo que no cabe en la ventana se queda sin dibujar.
                    let there = self.spots.borrow().iter().any(|(own, _)| *own == what);
                    let lost = self.side_of(what).is_some() && self.shows(what) && !there;
                    format!("{place}{}", if lost { ", pero no cabe" } else { "" })
                }
            },
            Trait::Order => match self.rank(what) {
                Some((_, at, all)) => format!("{} de {}", at + 1, all.len()),
                None => "-".into(),
            },
            Trait::Shape => match what {
                What::Player => config.layout.player.text().into(),
                What::Visualizer => config.visualizer.style.text().into(),
                _ => skin.shape().map_or("", Shape::text).into(),
            },
            Trait::Icons => skin.icons.text().into(),
            Trait::Entries => format!("{} de {}", config.sections.items.len(), sections::OWN),
            Trait::Text => match &*skin.text {
                [] => "ninguno".into(),
                [one] => one.clone(),
                [one, ..] => format!("{one} …"),
            },
            Trait::Borders => match &skin.borders {
                None => "los de todas".into(),
                Some(own) => {
                    let named = Borders::ALL.iter().find(|(name, ..)| *name == own.name);
                    named.map_or("los tuyos", |(_, text, _)| text).into()
                }
            },
            Trait::Title => match skin.title.as_deref() {
                None | Some("{}") => "el de siempre".into(),
                Some("") => "ninguno".into(),
                Some(own) => own.into(),
            },
            Trait::TitleAlign => skin.title_align.text().into(),
            Trait::Align => skin.align.map_or("como siempre", |align| align.text()).into(),
            Trait::Padding if skin.padding == 0 => "ninguno".into(),
            Trait::Padding => format!("{} celdas", skin.padding),
            Trait::Width => skin.width.map_or("automático".into(), size),
            Trait::Height => skin.height.map_or("automático".into(), size),
            Trait::Reset => String::new(),
            color => dress.color(color.key()).map_or("el del tema".into(), |own| match own {
                Ink::Part(part) => format!("del tema: {}", PARTS[part].1.to_lowercase()),
                own => ink(own),
            }),
        }
    }

    /// En qué puesto está entre las que se ven en su lado.
    fn rank(&self, what: What) -> Option<(Side, usize, Vec<What>)> {
        let side = self.side_of(what).filter(|_| self.map().is_none())?;
        let seen: Vec<What> =
            self.config.layout.side(side).iter().copied().filter(|own| self.side_of(*own).is_some()).collect();
        Some((side, seen.iter().position(|own| *own == what)?, seen))
    }

    /// Una muestra del color de una fila, si es de un color y lo ha puesto la persona.
    pub fn trait_color(&self, what: What, part: Trait) -> Option<ratatui::style::Color> {
        let own = self.config.sections.of(what).color(part.key()).filter(|_| part.is_color())?;
        Some(own.color(&self.config.theme))
    }

    pub(super) fn open_section_look(&mut self, what: What, part: Trait) {
        let selected = Trait::of(what).iter().position(|own| *own == part).unwrap_or(0);
        self.dialog = Some(Dialog::Section { what, selected, offset: Cell::new(0) });
    }

    /// Una tecla en el cuadro de una sección. Devuelve si sigue abierto.
    pub(super) fn section_key(
        &mut self,
        what: &mut What,
        selected: &mut usize,
        ev: &KeyEvent,
        action: Option<Action>,
    ) -> bool {
        let all = Trait::of(*what);
        let part = all[(*selected).min(all.len() - 1)];
        let mut go = |forward| {
            // En la misma fila, si la siguiente también la tiene.
            let at = What::SECTIONS.iter().position(|(own, ..)| own == what);
            *what = What::SECTIONS[turn(at, What::SECTIONS.len(), forward)].0;
            *selected = Trait::of(*what).iter().position(|own| *own == part).unwrap_or(0);
        };
        match (ev.code, action) {
            (KeyCode::BackTab, _) => go(false),
            (KeyCode::Tab, _) | (_, Some(Action::SwitchPanel)) => go(true),
            (KeyCode::Left, _) | (_, Some(Action::SeekBack)) => self.change_trait(*what, part, false),
            (KeyCode::Right, _) | (_, Some(Action::SeekForward)) => self.change_trait(*what, part, true),
            (KeyCode::Delete | KeyCode::Backspace, _) | (_, Some(Action::QueueRemove)) => match part {
                Trait::Place if self.map().is_none() => self.configure_all(&self.settle(*what, None)),
                part if part.key().is_empty() => {}
                part => self.configure_all(&[self.unset(*what, part.key())]),
            },
            (_, Some(Action::Back)) => self.open_look(Look::Section(*what)),
            (_, Some(Action::Select)) => match part {
                Trait::Shape if *what == What::Player => self.open_studio(Kind::Player, None, None),
                Trait::Shape if *what == What::Visualizer => self.open_studio(Kind::Bars, None, None),
                Trait::Entries => self.open_entries(0),
                Trait::Reset => self.undress(*what),
                part if part.is_written() => self.ask_name(Naming::Trait(*what, part), None),
                part => self.change_trait(*what, part, true),
            },
            _ => move_in(selected, all.len(), action),
        }
        self.dialog.is_none()
    }

    /// Pasa al valor siguiente, o al anterior, de una fila.
    pub(super) fn change_trait(&mut self, what: What, part: Trait, forward: bool) {
        let dress = self.config.sections.of(what);
        let skin = self.seen(what);
        let layout = &self.config.layout;
        // El primero es quitarla del archivo.
        let choose = |now: Option<String>, all: &[&str]| {
            let at = now.map_or(Some(0), |now| all.iter().position(|one| one.eq_ignore_ascii_case(&now)));
            match all[turn(at, all.len(), forward)] {
                "" => self.unset(what, part.key()),
                one if one.bytes().all(|b| b.is_ascii_digit()) => Setting::new(what.table(), part.key(), one.into()),
                one => Setting::new(what.table(), part.key(), quoted(one)),
            }
        };
        let settings = match part {
            Trait::Place | Trait::Order if self.map().is_some() => {
                self.notice = Some(
                    "Su sitio lo dice el diseño de la pantalla. Para elegirlo aquí, usa la pantalla clásica".into(),
                );
                return;
            }
            Trait::Place => {
                let all = [None, Some(Side::Top), Some(Side::Left), Some(Side::Right), Some(Side::Bottom)];
                let at = all.iter().position(|side| *side == self.side_of(what));
                self.settle(what, all[turn(at, all.len(), forward)])
            }
            Trait::Order => {
                let Some((side, at, seen)) = self.rank(what) else { return };
                let mut sides = Side::ALL.map(|side| layout.side(side).to_vec());
                let all = &mut sides[side as usize];
                let other = seen[turn(Some(at), seen.len(), forward)];
                let to = all.iter().position(|own| *own == other).unwrap_or(0);
                all.retain(|own| *own != what);
                all.insert(to, what);
                self.arrange(&sides)
            }
            Trait::Shape if what == What::Player => return self.change(Look::Deck, forward),
            Trait::Shape if what == What::Visualizer => return self.change(Look::Bars, forward),
            Trait::Shape => {
                let all = what.shapes();
                let at = all.iter().position(|shape| Some(*shape) == skin.shape());
                self.reshape(what, all[turn(at, all.len(), forward)])
            }
            Trait::Icons => {
                let icons = next(&Pick::Known(skin.icons), Vec::new(), forward);
                vec![Setting::new(what.table(), part.key(), icons)]
            }
            Trait::TitleAlign => {
                let align = next(&Pick::Known(skin.title_align), Vec::new(), forward);
                vec![Setting::new(what.table(), part.key(), align)]
            }
            Trait::Text => {
                let at = TEXTS.iter().position(|text| *text == skin.text.join("\n"));
                vec![Setting::new(what.table(), part.key(), quoted(TEXTS[turn(at, TEXTS.len(), forward)]))]
            }
            Trait::Title => {
                let hidden = skin.title.as_deref() == Some("");
                let hide = || Setting::new(what.table(), part.key(), quoted(""));
                vec![if hidden { self.unset(what, part.key()) } else { hide() }]
            }
            Trait::Padding => {
                let padding = turn(Some(usize::from(skin.padding).min(PADDING)), PADDING + 1, forward);
                vec![Setting::new(what.table(), part.key(), padding.to_string())]
            }
            Trait::Align => {
                let now = dress.align.map(|align| align.key().to_owned());
                vec![choose(now, &["", "left", "center", "right"])]
            }
            Trait::Borders => {
                let all: Vec<&str> = [""].into_iter().chain(Borders::ALL.iter().map(|(name, ..)| *name)).collect();
                vec![choose(dress.borders.as_ref().map(|borders| borders.name.clone()), &all)]
            }
            Trait::Width => vec![choose(dress.width.map(size), &WIDTHS)],
            Trait::Height => vec![choose(dress.height.map(size), &HEIGHTS)],
            Trait::Entries | Trait::Reset => return,
            color => {
                // Los del tema cambian con él. Su fondo no: es lo mismo que nada, o no se leería.
                let parts = PARTS[1..BASIC].iter().map(|(key, ..)| *key);
                let all: Vec<&str> = if color == Trait::Background {
                    [""].into_iter().chain(BACKGROUNDS).chain(parts).collect()
                } else {
                    [""].into_iter().chain(parts).chain(INKS).collect()
                };
                vec![choose(dress.color(color.key()).map(ink), &all)]
            }
        };
        let unwritten = dress.text.is_none();
        self.configure_all(&settings);
        // Ha cambiado, pero todavía no se nota.
        let why = match what {
            What::Words if part == Trait::Place && unwritten => "Escribe el tuyo en la fila Texto",
            What::Cover | What::Now | What::Lyrics if part == Trait::Place && self.player.track().is_none() => {
                "Se verá cuando suene algo"
            }
            _ => return,
        };
        self.notice.get_or_insert(why.into());
    }

    /// Otra forma. Library y las playlists van arriba en una línea, y a un lado en una lista.
    fn reshape(&self, what: What, shape: Shape) -> Vec<Setting> {
        let mut all = vec![Setting::new(what.table(), Trait::Shape.key(), quoted(shape.key()))];
        let is_menu = matches!(what, What::Sections | What::Playlists);
        if let Some(side) = self.side_of(what).filter(|_| is_menu && self.map().is_none()) {
            match shape {
                Shape::Nav | Shape::Buttons if side.is_column() => all.extend(self.moved(&[what], Some(Side::Top))),
                Shape::List if !side.is_column() => all.extend(self.moved(&[what], Some(Side::Left))),
                _ => {}
            }
        }
        all
    }

    fn unset(&self, what: What, key: &'static str) -> Setting {
        Setting { section: what.table(), key, value: None }
    }

    /// Quita todo lo que se ha cambiado de una sección, también su sitio.
    fn undress(&mut self, what: What) {
        let has = |section: &str, key: &str| self.config.has(section, key);
        let unset = |section, key| Setting { section, key, value: None };
        let options = OPTIONS.into_iter().chain(["items"]).filter(|key| has(what.table(), key));
        let mut all: Vec<Setting> = options.map(|key| unset(what.table(), key)).collect();
        for (table, first) in [("names", What::Sections), ("icons", What::Sections), ("icons", What::Playlists)] {
            let (own, playlist) = sections::ENTRIES.split_at(sections::OWN);
            let entries = if first == What::Sections { own } else { playlist };
            let keys = entries.iter().map(|(key, ..)| *key).filter(|key| first == what && has(table, key));
            all.extend(keys.map(|key| unset(table, key)));
        }
        if self.map().is_none() && what != What::List {
            let usual = Config::parse("").expect("la que viene siempre vale");
            let before = usual.layout.find(what).map(|(side, _)| side);
            if self.config.layout.find(what).map(|(side, _)| side) != before {
                all.extend(self.moved(&[what], before));
            }
        }
        self.configure_all(&all);
        self.notice.get_or_insert(format!("{}: como venía", what.name()));
    }

    /// Cambia varias opciones de una vez y las guarda.
    pub(super) fn configure_all(&mut self, settings: &[Setting]) {
        if let Err(e) = self.config.set_all(settings) {
            self.notice = Some(format!("El cambio no se ha podido guardar: {e}"));
        }
        self.configured();
    }

    /// Lo que vale una fila, tal como se escribe.
    pub(super) fn written_trait(&self, what: What, part: Trait) -> String {
        let dress = self.config.sections.of(what);
        match part {
            Trait::Text => dress.text.as_ref().map_or(String::new(), |text| text.join("\\n")),
            Trait::Title => dress.title.clone().unwrap_or("{}".into()),
            Trait::Width => dress.width.map_or(String::new(), size),
            Trait::Height => dress.height.map_or(String::new(), size),
            color => dress.color(color.key()).map_or(String::new(), ink),
        }
    }

    /// Cambia una fila por lo que se ha escrito.
    pub(super) fn write_trait(&mut self, what: What, part: Trait, text: &str) -> Result<(), String> {
        let is_usual = if part == Trait::Title { text == "{}" } else { text.is_empty() };
        let value = match part {
            _ if is_usual => None,
            Trait::Text => Some(quoted(&text.replace("\\n", "\n"))),
            Trait::Width | Trait::Height if text.bytes().all(|b| b.is_ascii_digit()) => Some(text.into()),
            _ => Some(quoted(text)),
        };
        self.config.set(&Setting { section: what.table(), key: part.key(), value })?;
        self.configured();
        Ok(())
    }

    /// Las entradas de Library, y si se ven: primero, en su orden, las que sí. La última es la de tus playlists,
    /// que solo tiene icono.
    pub fn entries(&self) -> Vec<(usize, bool)> {
        let shown = &self.config.sections.items;
        let hidden = (0..sections::OWN).filter(|entry| !shown.contains(entry));
        let own = [(sections::OWN, true)];
        shown.iter().map(|entry| (*entry, true)).chain(hidden.map(|entry| (entry, false))).chain(own).collect()
    }

    pub(super) fn open_entries(&mut self, entry: usize) {
        let selected = self.entries().iter().position(|(own, _)| *own == entry).unwrap_or(0);
        self.dialog = Some(Dialog::Entries { selected, offset: Cell::new(0) });
    }

    /// Una tecla en las entradas de Library. Devuelve si sigue abierto.
    pub(super) fn entries_key(&mut self, selected: &mut usize, ev: &KeyEvent, action: Option<Action>) -> bool {
        let all = self.entries();
        *selected = (*selected).min(all.len() - 1);
        let (entry, shown) = all[*selected];
        let is_own = entry == sections::OWN;
        let mut items = self.config.sections.items.clone();
        let at = items.iter().position(|item| *item == entry);
        match (ev.code, action) {
            (KeyCode::Char('i' | 'I'), _) => self.ask_name(Naming::Icon(entry), None),
            (_, Some(Action::Rename)) if !is_own => self.ask_name(Naming::Entry(entry), None),
            (_, Some(Action::Rename)) => {
                self.notice = Some("Cada playlist se llama como la hayas llamado".into());
            }
            (_, Some(Action::Back)) => self.open_section_look(What::Sections, Trait::Entries),
            (_, Some(Action::Select)) if is_own => self.ask_name(Naming::Icon(entry), None),
            (_, Some(Action::Select)) => {
                if shown && items.len() == 1 {
                    self.notice = Some("Tiene que quedar una. Para no ver Library, cambia dónde va".into());
                    return true;
                }
                match at {
                    Some(at) => _ = items.remove(at),
                    None => items.push(entry),
                }
                self.set_items(&items);
                *selected = self.entries().iter().position(|(own, _)| *own == entry).unwrap_or(0);
            }
            (KeyCode::Left | KeyCode::Right, _) | (_, Some(Action::SeekBack | Action::SeekForward)) => {
                let Some(at) = at else { return true };
                let forward = ev.code == KeyCode::Right || action == Some(Action::SeekForward);
                let to = if forward { (at + 1).min(items.len() - 1) } else { at.saturating_sub(1) };
                let own = items.remove(at);
                items.insert(to, own);
                self.set_items(&items);
                *selected = to;
            }
            _ => move_in(selected, all.len(), action),
        }
        self.dialog.is_none()
    }

    fn set_items(&mut self, items: &[usize]) {
        let names: Vec<String> = items.iter().map(|entry| quoted(sections::ENTRIES[*entry].0)).collect();
        self.configure_all(&[Setting::new(What::Sections.table(), "items", format!("[{}]", names.join(", ")))]);
        self.settle_side();
    }

    /// Cambia el nombre de una entrada o, si `icon`, su icono. Vacío, el de siempre.
    pub(super) fn write_entry(&mut self, entry: usize, icon: bool, text: &str) -> Result<(), String> {
        let table = if icon { "icons" } else { "names" };
        let value = (!text.is_empty()).then(|| quoted(text));
        self.config.set(&Setting { section: table, key: sections::ENTRIES[entry].0, value })?;
        self.configured();
        Ok(())
    }
}
