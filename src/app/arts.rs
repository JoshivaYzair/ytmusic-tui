//! Las animaciones de la persona que se están usando, y lo que suena, para las que se mueven con la música.

use super::*;
use crate::art::{Art, Border, Kind, Now, known};
use crate::design::deck::Field;
use crate::design::{Deck, Map, Skin};
use crate::layout::{Decks, Listed, Pick, Screens, Transition};
use crate::spectrum::Spectrum;

/// Las barras que se escuchan cuando no hay ningún visualizador a la vista.
pub const HEARD: usize = 32;

#[derive(Debug, Default)]
pub struct Arts {
    /// Cada archivo que dice la configuración, si se puede usar.
    files: Vec<(Kind, String, Option<Arc<Art>>)>,
    /// Las transiciones de la persona entre las que se puede elegir al azar, si hace falta.
    pub random: Option<Vec<Arc<Art>>>,
    pub border: Option<Border>,
    border_from: String,
    /// El reproductor y la pantalla que se están usando, con su nombre en la configuración. Los de siempre no
    /// se leen de ningún archivo.
    deck: (String, Option<Arc<Deck>>),
    map: (String, Option<Arc<Map>>),
    /// Cómo se viste cada sección, y cada pieza de la pantalla dibujada.
    pub(super) skins: Vec<Skin>,
    pub(super) map_skins: Vec<Vec<Skin>>,
}

impl App {
    /// La animación de un archivo que nombra la configuración.
    pub fn art(&self, file: &str) -> Option<&Arc<Art>> {
        self.arts.files.iter().find(|(_, name, _)| name == file)?.2.as_ref()
    }

    /// El reproductor dibujado que se está usando; `None`, uno de los de siempre.
    pub fn deck(&self) -> Option<&Deck> {
        self.arts.deck.1.as_deref()
    }

    /// La pantalla dibujada que se está usando; `None`, la de siempre.
    pub fn map(&self) -> Option<&Map> {
        self.arts.map.1.as_deref()
    }

    /// Si la pantalla tiene sitio para una sección.
    pub(super) fn has_piece(&self, what: What) -> bool {
        self.map().map_or_else(|| self.config.layout.find(what).is_some(), |map| map.has(what))
    }

    /// Lee el reproductor y la pantalla que dice la configuración, si han cambiado, o siempre si `again`.
    /// Devuelve si alguno es distinto.
    pub(super) fn set_designs(&mut self, again: bool) -> bool {
        let layout = &self.config.layout;
        let (player, screen) = (&layout.player, &layout.screen);
        let mut problem = None;
        let mut changed = false;
        if again || self.arts.deck.0 != player.key() {
            let built_in = matches!(player.known(), Some(Decks::Full | Decks::Compact));
            let deck = (!built_in).then(|| self.read_deck(player));
            let deck = deck.and_then(|deck| deck.map_err(|e| problem = Some(e)).ok()).map(Arc::new);
            let new = (player.key().to_owned(), deck);
            changed |= new != self.arts.deck;
            self.arts.deck = new;
        }
        if again || self.arts.map.0 != screen.key() {
            let built_in = screen.known() == Some(Screens::Classic);
            let map = (!built_in).then(|| self.read_map(screen));
            let map = map.and_then(|map| map.map_err(|e| problem = Some(e)).ok()).map(Arc::new);
            let new = (screen.key().to_owned(), map);
            changed |= new != self.arts.map;
            self.arts.map = new;
        }
        if problem.is_some() {
            self.notice = problem;
        }
        self.set_skins();
        changed
    }

    pub(super) fn read_deck(&self, pick: &Pick<Decks>) -> Result<Deck, String> {
        self.read_design(Kind::Player, pick, Deck::parse, Deck::open)
    }

    pub(super) fn read_map(&self, pick: &Pick<Screens>) -> Result<Map, String> {
        self.read_design(Kind::Screen, pick, Map::parse, Map::open)
    }

    /// Lee un diseño incluido o de un archivo.
    fn read_design<T, K: Listed>(
        &self,
        kind: Kind,
        pick: &Pick<K>,
        parse: impl Fn(&str) -> Result<T, String>,
        open: impl Fn(&Path) -> Result<T, String>,
    ) -> Result<T, String> {
        let key = pick.key();
        let read = match pick.file() {
            Some(file) => open(&self.config.file_of(file)),
            None => parse(known(kind, key).unwrap_or_default()),
        };
        read.map_err(|why| format!("No se puede usar {key}: {why}"))
    }

    /// Prepara las que dice la configuración, si ha cambiado, o siempre si `again`. Devuelve si alguna es
    /// distinta.
    pub(super) fn set_arts(&mut self, again: bool) -> bool {
        let transitions = &self.config.transitions;
        let passing =
            [&transitions.section, &transitions.tab, &transitions.load, &transitions.dialog, &transitions.song]
                .into_iter()
                .chain([&transitions.theme]);
        let random = passing.clone().any(|pick| pick.known() == Some(Transition::Random));
        let mut wanted: Vec<(Kind, String)> =
            passing.filter_map(Pick::file).map(|file| (Kind::Transition, file.into())).collect();
        wanted.extend(self.config.animations.loader.file().map(|file| (Kind::Loader, file.into())));
        wanted.extend(self.config.visualizer.style.file().map(|file| (Kind::Bars, file.into())));
        wanted.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        wanted.dedup();

        let formula = &self.config.animations.border_color;
        if self.arts.border_from != *formula {
            self.arts.border_from.clone_from(formula);
            // La configuración ya ha comprobado que está bien escrita.
            self.arts.border = Border::new(formula).ok();
        }
        let same = |(kind, file): &(Kind, String), old: &(Kind, String, _)| (kind, file) == (&old.0, &old.1);
        let as_before = wanted.len() == self.arts.files.len()
            && wanted.iter().zip(&self.arts.files).all(|(new, old)| same(new, old))
            && random == self.arts.random.is_some();
        if as_before && !again {
            return false;
        }
        let mut problem = None;
        let mut open = |kind: Kind, file: &str| {
            let art = Art::open(kind, &self.config.file_of(file)).map(Arc::new);
            art.map_err(|why| problem = Some(format!("No se puede usar {file}: {why}"))).ok()
        };
        let files: Vec<_> = wanted.into_iter().map(|(kind, file)| (kind, file.clone(), open(kind, &file))).collect();
        let random = random.then(|| {
            let all = self.config.arts(Kind::Transition);
            all.iter().filter_map(|file| open(Kind::Transition, file)).collect()
        });
        if problem.is_some() {
            self.notice = problem;
        }
        let changed = files != self.arts.files || random != self.arts.random;
        (self.arts.files, self.arts.random) = (files, random);
        changed
    }

    /// Si algo de lo que se ve necesita saber cómo suena la música.
    pub fn listens(&self) -> bool {
        let animations = &self.config.animations;
        let border = self.arts.border.as_ref().filter(|_| animations.enabled && animations.border);
        border.is_some_and(Border::listens)
            || self.backdrop.listens()
            || self.arts.files.iter().any(|(kind, _, art)| {
                // Las barras ya escuchan cuando se ven.
                let used = match kind {
                    Kind::Bars => false,
                    _ => animations.enabled,
                };
                used && art.as_ref().is_some_and(|art| art.listens())
            })
            || self.deck().is_some_and(|deck| deck.has(Field::Bars))
            || self.studio().is_some_and(Studio::listens)
    }

    /// Enciende o apaga el análisis de lo que suena, según haga falta.
    pub(super) fn set_ears(&mut self) {
        let on = self.config.visualizer.enabled || self.listens();
        if on != self.spectrum.is_some() {
            self.spectrum = on.then(Spectrum::default);
        }
    }

    /// Lo que pueden usar las fórmulas en el momento que se está dibujando. `bars` son las de lo que suena, de
    /// `App::bars`.
    pub fn moment<'a>(&self, time: f32, bars: &'a [f32]) -> Now<'a> {
        let length = self.player.length().map_or(0.0, |length| length.as_secs_f32());
        let at = self.clock.get().map_or(0.0, |now| self.player.position(now).as_secs_f32());
        Now {
            time,
            seconds: time,
            density: f32::from(self.config.scene.density) / 100.0,
            song: if length > 0.0 { (at / length).min(1.0) } else { 0.0 },
            volume: f32::from(self.player.volume) / 100.0,
            bars,
        }
    }

    /// Las barras de lo que suena.
    pub fn bars(&self) -> Vec<f32> {
        self.spectrum.iter().flat_map(|spectrum| spectrum.heights()).collect()
    }

    /// Los fotogramas por segundo con los que se escucha: los de las barras o, si no se ven, los de lo que se
    /// mueve con la música.
    pub(super) fn ears_fps(&self) -> u32 {
        if self.config.visualizer.enabled {
            self.config.visualizer.fps
        } else {
            self.scene_fps().max(self.config.animations.fps)
        }
    }
}
