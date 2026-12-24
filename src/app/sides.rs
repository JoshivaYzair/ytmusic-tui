//! Las secciones de la pantalla: cuáles se ven, cómo se visten y cómo se pasa de una entrada a otra cuando no van
//! una debajo de otra.

use std::ops::Range;

use super::*;
use crate::config::quoted;
use crate::design::{Dress, Skin};
use crate::layout::Side;

impl App {
    /// Cómo se viste una sección en la pantalla de siempre.
    pub fn skin(&self, what: What) -> &Skin {
        let own = if what == What::Sidebar { What::Sections } else { what };
        self.arts.skins.iter().find(|skin| skin.what == own).expect("están todas")
    }

    /// Lo mismo para cada pieza de la pantalla dibujada. El menú lateral entero son tres.
    pub fn map_skins(&self) -> &[Vec<Skin>] {
        &self.arts.map_skins
    }

    /// Junta lo que dicen la pantalla, la configuración y el tema.
    pub(super) fn set_skins(&mut self) {
        let (theme, sections) = (&self.config.theme, &self.config.sections);
        let skin = |what, below: &Dress| Skin::new(what, &below.under(sections.of(what)), theme);
        self.arts.skins = What::SECTIONS.map(|(what, ..)| skin(what, &Dress::default())).into();
        let slots = self.map().map_or(&[][..], |map| &map.slots);
        let skins = slots.iter().map(|slot| match slot.what {
            // Un texto de un plano es solo suyo.
            What::Words => vec![Skin::new(What::Words, &slot.dress, theme)],
            What::Sidebar => {
                // El título y la forma son de la primera.
                let mut rest = slot.dress.clone();
                (rest.title, rest.shape) = (None, None);
                let mut cover = rest.clone();
                cover.title = Some(String::new());
                vec![skin(What::Sections, &slot.dress), skin(What::Playlists, &rest), skin(What::Cover, &cover)]
            }
            what => vec![skin(what, &slot.dress)],
        });
        self.arts.map_skins = skins.collect();
    }

    /// Si la barra para buscar se ve siempre: porque se quiere o porque es donde se escribe.
    pub fn has_bar(&self) -> bool {
        self.config.search.bar || !self.config.search.center
    }

    /// Si una sección tiene ahora algo que enseñar en su lado de la lista.
    pub fn shows(&self, what: What) -> bool {
        match what {
            What::Search => self.has_bar(),
            What::Visualizer => self.config.visualizer.enabled,
            What::Words => !self.skin(What::Words).text.is_empty(),
            What::Cover => self.config.ui.show_covers && self.player.track().is_some() && !self.has_two_covers(),
            _ => true,
        }
    }

    /// Si el reproductor ya enseña la portada y la otra está donde viene puesta: con una basta.
    pub(super) fn has_two_covers(&self) -> bool {
        const USUAL: [What; 3] = [What::Sections, What::Playlists, What::Cover];
        let layout = &self.config.layout;
        self.deck().is_some_and(|deck| deck.has_cover())
            && [&layout.left, &layout.right].iter().any(|side| **side == USUAL)
    }

    /// Si se está viendo la lista de me gusta de este PC.
    pub fn is_liked_view(&self) -> bool {
        self.view().section == Some(Section::Liked)
    }

    /// Las filas del menú que se pueden elegir, por orden.
    pub(super) fn sides(&self) -> Vec<usize> {
        let (library, playlists) = self.menus.get();
        let own = sections::OWN..sections::OWN + self.library.playlists().len();
        let items = self.config.sections.items.iter().copied().filter(|_| library.is_some());
        items.chain(own.filter(|_| playlists.is_some())).collect()
    }

    /// La primera que hay, si la elegida no está a la vista.
    pub(super) fn settle_side(&mut self) {
        let sides = self.sides();
        if !sides.contains(&self.side) {
            self.side = sides.first().copied().unwrap_or(0);
        }
    }

    /// Las filas de tarjetas: las que caben a lo ancho en cada una. Un título o un menú va solo, y cada grupo
    /// empieza en una nueva.
    pub fn grid(&self) -> Vec<Range<usize>> {
        let items = self.view().items();
        let across = self.across.get().max(1);
        let alone =
            |i: usize| items.is_some_and(|items| matches!(items.get(i), Some(Item::Heading(_) | Item::Menu(_))));
        let mut rows: Vec<Range<usize>> = Vec::new();
        for i in 0..self.len() {
            match rows.last_mut() {
                Some(row) if row.len() < across && !alone(i) && !alone(row.start) => row.end = i + 1,
                _ => rows.push(i..i + 1),
            }
        }
        rows
    }

    /// Una flecha donde las cosas no van una debajo de otra. `None`, si ahí hace lo de siempre.
    pub(super) fn glide(&mut self, action: Action) -> Option<bool> {
        if !matches!(action, Action::Up | Action::Down | Action::SeekBack | Action::SeekForward) {
            return None;
        }
        if self.focus == Focus::Content {
            return (self.across.get() > 0).then(|| self.glide_cards(action));
        }
        let (library, playlists) = self.menus.get();
        let flows = if self.side < sections::OWN { library } else { playlists };
        if flows != Some(true) {
            return None;
        }
        match action {
            Action::SeekBack => return Some(self.step(|at, _, _| at.saturating_sub(1))),
            Action::SeekForward => return Some(self.step(|at, _, _| at + 1)),
            _ => {}
        }
        // Arriba y abajo se pasa a lo que haya más cerca: otra línea, otra sección o la lista.
        let hits = self.hits.borrow();
        let place = |row| hits.iter().find(|(_, hit)| *hit == Hit::Side(row)).map(|(area, _)| *area);
        let here = place(self.side)?;
        let sides = self.sides();
        let middle = |area: &Rect| 2 * i32::from(area.x) + i32::from(area.width);
        let distance = |area: &Rect| {
            let down = if action == Action::Down {
                area.y.checked_sub(here.bottom())
            } else {
                here.y.checked_sub(area.bottom())
            }?;
            let (from, to) = (2 * i32::from(area.x), 2 * i32::from(area.right()));
            let aside = (from - middle(&here)).max(middle(&here) - to).max(0);
            Some((i32::from(down) * 4 + aside, (middle(area) - middle(&here)).abs()))
        };
        let others = sides.iter().filter_map(|row| Some((distance(&place(*row)?)?, Some(*row))));
        let list = hits.iter().find(|(_, hit)| *hit == Hit::Panel(Focus::Content));
        let list = list.and_then(|(area, _)| Some((distance(area)?, None)));
        let to = others.chain(list).min_by_key(|(distance, _)| *distance).map(|(_, to)| to);
        drop(hits);
        Some(match to {
            Some(Some(row)) => std::mem::replace(&mut self.side, row) != row,
            Some(None) => {
                self.focus = Focus::Content;
                true
            }
            None => false,
        })
    }

    fn glide_cards(&mut self, action: Action) -> bool {
        let rows = self.grid();
        let at = self.view().selected;
        let Some(row) = rows.iter().position(|row| row.contains(&at)) else { return false };
        let column = at - rows[row].start;
        let heading = |row: &Range<usize>| {
            self.view().items().is_some_and(|items| matches!(items.get(row.start), Some(Item::Heading(_))))
        };
        let to = match action {
            Action::SeekBack => return self.step(|at, _, _| at.saturating_sub(1)),
            Action::SeekForward => return self.step(|at, _, _| at + 1),
            Action::Up => rows[..row].iter().rev().find(|row| !heading(row)),
            _ => rows[row + 1..].iter().find(|row| !heading(row)),
        };
        let to = to.map(|row| (row.start + column).min(row.end - 1));
        to.is_some_and(|to| self.step(|_, _, _| to))
    }

    /// El lado en el que se ve una sección. `None`, si no se quiere ver.
    pub(super) fn side_of(&self, what: What) -> Option<Side> {
        let wanted = match what {
            What::Search => self.has_bar(),
            What::Visualizer => self.config.visualizer.enabled,
            What::Cover => self.config.ui.show_covers,
            _ => true,
        };
        self.config.layout.find(what).filter(|_| wanted).map(|(side, _)| side)
    }

    /// Lo que hay que cambiar para ver una sección en un lado, o para no verla.
    pub(super) fn settle(&self, what: What, to: Option<Side>) -> Vec<Setting> {
        let on = to.is_some();
        let config = &self.config;
        let mut all = match what {
            // Con el buscador en la barra se ve siempre, diga lo que diga.
            What::Search if config.search.center && config.search.bar != on => {
                vec![Setting::new("search", "bar", on.to_string())]
            }
            What::Visualizer if config.visualizer.enabled != on => {
                vec![Setting::new("visualizer", "enabled", on.to_string())]
            }
            // Vacía no se vería.
            What::Words if on && config.sections.of(what).text.is_none() => {
                vec![Setting::new(what.table(), "text", quoted(tailor::TEXTS[0]))]
            }
            What::Cover if on && !config.ui.show_covers => vec![Setting::new("ui", "show_covers", "true".into())],
            _ => Vec::new(),
        };
        // Apagadas, estas dos se quedan con su sitio.
        let keeps = what == What::Visualizer || what == What::Search && config.search.center;
        if on || !keeps {
            all.extend(self.moved(&[what], to));
        }
        all
    }

    /// Los lados de la lista con unas secciones en otro, o en ninguno.
    pub(super) fn moved(&self, group: &[What], to: Option<Side>) -> Vec<Setting> {
        let mut sides = Side::ALL.map(|side| self.config.layout.side(side).to_vec());
        for all in &mut sides {
            all.retain(|own| !group.contains(own));
        }
        for what in group {
            let Some(side) = to else { break };
            let all = &mut sides[side as usize];
            all.insert(best_place(*what, side, all), *what);
        }
        self.arrange(&sides)
    }

    /// Lo que hay que cambiar para que las secciones vayan así en los lados de la lista.
    pub(super) fn arrange(&self, sides: &[Vec<What>; 4]) -> Vec<Setting> {
        let all = Side::ALL.into_iter().zip(sides);
        if all.clone().all(|(side, new)| self.config.layout.side(side) == new) {
            return Vec::new();
        }
        let write = |all: &Vec<What>| {
            let names: Vec<String> = all.iter().map(|what| quoted(what.key())).collect();
            format!("[{}]", names.join(", "))
        };
        // Todos: lo que falta en un archivo se queda donde lo ponga el de debajo.
        all.map(|(side, new)| Setting::new("layout", side.key(), write(new))).collect()
    }
}

/// En qué puesto queda mejor una sección entre las de un lado.
fn best_place(what: What, side: Side, all: &[What]) -> usize {
    use What::*;
    // De fuera hacia la lista, encima y debajo de ella; y de arriba abajo, a los lados.
    const ROWS: [What; 11] = [Search, Player, Keys, Words, Sections, Playlists, Now, Cover, Queue, Lyrics, Visualizer];
    const COLUMNS: [What; 11] =
        [Search, Words, Sections, Playlists, Queue, Lyrics, Now, Cover, Visualizer, Player, Keys];
    let order = if side.is_column() { COLUMNS } else { ROWS };
    let rank = |what: What| order.iter().position(|own| *own == what).unwrap_or(0);
    match side {
        // Debajo, al revés: lo primero es lo que está pegado a la lista.
        Side::Bottom => all.iter().position(|own| rank(*own) < rank(what)),
        _ => all.iter().position(|own| rank(*own) > rank(what)),
    }
    .unwrap_or(all.len())
}
