//! El reparto de la pantalla: dónde va cada sección y lo que mide.

use ratatui::layout::Rect;

use super::{lyrics, pieces, sidebar, spectrum, split_x, split_y};
use crate::app::App;
use crate::design::map::{Room, What};
use crate::design::{Deck, Map, Skin};
use crate::layout::{Decks, Shape, Side};

pub const MIN_WIDTH: u16 = 40;
/// Filas que las demás secciones dejan como mínimo a la lista.
const MIN_PANELS: u16 = 8;
/// Por debajo de este ancho solo cabe un panel: se muestra el que tiene el foco.
const TWO_PANELS: u16 = 72;
/// Lo que mide una columna en la que solo hay iconos, sin el marco.
const RAIL: u16 = 4;
/// Filas que necesita al menos lo que se reparte lo que queda, y la portada más pequeña que se enseña.
const LEAST: u16 = 3;
const MIN_COVER: u16 = 4;

/// El reproductor que se dibuja.
#[derive(Clone, Copy)]
pub enum Player<'a> {
    Full,
    Line,
    Own(&'a Deck),
}

impl Player<'_> {
    pub fn height(self, skin: &Skin) -> u16 {
        let asked = skin.height.and_then(|size| if let crate::design::Size::Cells(n) = size { Some(n) } else { None });
        let least = match self {
            // El título siempre está: lleva el estado.
            Self::Full => 3 + skin.edge(" "),
            Self::Line => 1 + if skin.borders.is_some() { skin.edge("") } else { 0 },
            Self::Own(deck) => deck.lines.len() as u16 + if deck.frame(skin).is_some() { 2 } else { 0 },
        };
        asked.map_or(least, |asked| asked.max(least))
    }
}

/// Una sección en su sitio. `Sidebar` son aquí las dos listas del menú en un solo cuadro.
#[derive(Clone, Copy)]
pub struct Piece<'a> {
    pub what: What,
    pub area: Rect,
    pub skin: &'a Skin,
}

pub struct Plan<'a> {
    pub pieces: Vec<Piece<'a>>,
    pub player: Player<'a>,
    /// Donde se abre lo que deja a la vista el reproductor.
    pub middle: Rect,
}

impl<'a> Plan<'a> {
    /// Reparte la pantalla. Donde no cabe lo elegido, prueba con un reproductor más bajo y, después, con la
    /// pantalla de siempre.
    pub fn new(area: Rect, app: &'a App) -> Self {
        let players = match (app.deck(), app.config.layout.player.known()) {
            (Some(deck), _) => [Player::Own(deck), Player::Full, Player::Line],
            (None, Some(Decks::Compact)) => [Player::Line; 3],
            (None, _) => [Player::Full, Player::Full, Player::Line],
        };
        let own = app.map().and_then(|map| players.into_iter().find_map(|player| Self::of_map(area, app, map, player)));
        own.unwrap_or_else(|| Self::classic(area, app, players))
    }

    fn of_map(area: Rect, app: &'a App, map: &'a Map, player: Player<'a>) -> Option<Self> {
        let bars = &app.config.visualizer;
        let heights: &[u16] = if bars.enabled { &[bars.height, 2, 0] } else { &[0] };
        let skins = app.map_skins();
        let room = |skins: &Vec<Skin>| {
            let least = (skins[0].shape() == Some(Shape::Icons)).then_some((RAIL, 1));
            Room { width: skins[0].width, height: skins[0].height, least }
        };
        let rooms: Vec<Room> = skins.iter().map(room).collect();
        let places = heights.iter().find_map(|bars| {
            map.place(area, &rooms, |at, width| match &skins[at][0] {
                skin if skin.what == What::Visualizer && *bars == 0 => Some(0),
                skin if skin.what == What::Visualizer => Some(bars + skin.edge("")),
                skin if skin.what == What::Player => Some(player.height(skin)),
                // En su sitio la portada ocupa lo que le toque.
                skin if skin.what == What::Cover || map.slots[at].what == What::Sidebar => None,
                skin => natural(skin, width, app),
            })
        })?;
        let mut pieces = Vec::new();
        for ((slot, area), skins) in map.slots.iter().zip(places).zip(skins) {
            // Una portada en la pantalla basta.
            let has_cover = map.has(What::Cover) || matches!(player, Player::Own(deck) if deck.has_cover());
            let skin = &skins[0];
            let is_list = skin.shape() == Some(Shape::List);
            match slot.what {
                What::Sidebar => {
                    let cover = app.config.ui.show_covers && app.player.track().is_some() && !has_cover;
                    column(area, &skins.iter().collect::<Vec<_>>()[..if cover { 3 } else { 2 }], app, &mut pieces);
                }
                // La única lista del menú las lleva las dos.
                What::Sections if is_list && !map.has(What::Playlists) => {
                    pieces.push(Piece { what: What::Sidebar, area, skin });
                }
                What::Playlists if is_list && !map.has(What::Sections) => {
                    pieces.push(Piece { what: What::Sidebar, area, skin });
                }
                what => pieces.push(Piece { what, area, skin }),
            }
        }
        let find = |what| pieces.iter().find(|piece| piece.what == what);
        let list = find(What::List)?.area;
        let middle = match find(What::Player) {
            None => area,
            // En una línea siempre cabe algo.
            Some(at) if at.area.height < player.height(at.skin) && !matches!(player, Player::Line) => return None,
            Some(Piece { area: at, .. }) if at.width == area.width => {
                let (above, below) = (split_y(area, at.y - area.y).0, split_y(area, at.bottom() - area.y).1);
                if above.height >= below.height { above } else { below }
            }
            Some(_) => list,
        };
        Some(Self { pieces, player, middle })
    }

    /// La de los cuatro lados de la lista. Las cuentas se hacen a mano: `Layout` de ratatui resuelve
    /// ecuaciones, y se llevaba más de la mitad del tiempo de cada dibujo.
    fn classic(area: Rect, app: &'a App, players: [Player<'a>; 3]) -> Self {
        let layout = &app.config.layout;
        let rows = || layout.top.iter().chain(&layout.bottom).copied();
        let has = |what| rows().any(|own| own == what);
        // Lo primero, lo que no puede faltar: el buscador y el reproductor.
        let search = if has(What::Search) && app.has_bar() { 1 + app.skin(What::Search).edge("Search") } else { 0 };
        let mut free = area.height - search.min(area.height);
        // Uno alto deja sitio a la lista.
        let skin = app.skin(What::Player);
        let fits = |player: &Player| !matches!(player, Player::Own(_)) || player.height(skin) + MIN_PANELS <= free;
        let player = players.into_iter().find(fits).unwrap_or(Player::Full);
        let player_height = if has(What::Player) { player.height(skin).min(free) } else { 0 };
        free -= player_height;
        let mut heights = vec![(What::Search, search), (What::Player, player_height)];
        for what in rows().filter(|what| !matches!(what, What::Search | What::Player | What::Visualizer)) {
            let height = if app.shows(what) { row_height(app.skin(what), area, app) } else { 0 };
            let height = if height + MIN_PANELS <= free { height } else { 0 };
            free -= height;
            heights.push((what, height));
        }
        if has(What::Visualizer) {
            let skin = app.skin(What::Visualizer);
            let most = free.saturating_sub(MIN_PANELS + skin.edge(""));
            let bars = app.config.visualizer.height.min(most);
            if bars >= 2 {
                // También apagado: así se sabe si cabría.
                app.room.set(spectrum::room(area.width - skin.sides().max(2), &app.config.visualizer));
                if app.config.visualizer.enabled {
                    free -= bars + skin.edge("");
                    heights.push((What::Visualizer, bars + skin.edge("")));
                }
            }
        }
        let mut plan = Self { pieces: Vec::new(), player, middle: area };
        let put = |plan: &mut Self, side: &[What], mut rest: Rect| {
            for what in side {
                let height = heights.iter().find(|(own, _)| own == what).map_or(0, |(_, height)| *height);
                let (at, below) = split_y(rest, height);
                rest = below;
                if height > 0 {
                    plan.pieces.push(Piece { what: *what, area: at, skin: app.skin(*what) });
                }
            }
            rest
        };
        let rest = put(&mut plan, &layout.top, area);
        let (middle, below) = split_y(rest, free);
        plan.middle = middle;
        plan.panels(middle, app);
        put(&mut plan, &layout.bottom, below);
        plan
    }

    /// Las columnas de los lados y la lista, o solo la lista si no caben.
    fn panels(&mut self, area: Rect, app: &'a App) {
        let layout = &app.config.layout;
        let shown = |side: &[What]| -> Vec<&'a Skin> {
            // Una portada sola guarda su sitio también en silencio.
            let is_there = |what: &What| app.shows(*what) || *what == What::Cover && side.len() == 1;
            side.iter().filter(|what| is_there(what)).map(|what| app.skin(*what)).collect()
        };
        let mut main = area;
        for (side, sections) in [(Side::Left, shown(&layout.left)), (Side::Right, shown(&layout.right))] {
            if sections.is_empty() {
                continue;
            }
            let rail = sections.iter().all(|skin| skin.shape() == Some(Shape::Icons));
            let asked = sections.iter().filter_map(|skin| skin.width).map(|size| size.of(area.width)).max();
            let width = match (asked, layout.sidebar_width) {
                (Some(width), _) => width.max(RAIL),
                (None, _) if rail => sections.iter().map(|skin| RAIL + skin.sides()).max().unwrap_or(RAIL),
                (None, 0) => (area.width / 5).clamp(20, 30),
                (None, width) => width,
            };
            let narrow = if rail { MIN_WIDTH + width } else { TWO_PANELS };
            let is_second = main.width < area.width;
            if area.width < narrow || is_second && main.width < MIN_WIDTH + width {
                continue;
            }
            let width = width.min(main.width - MIN_WIDTH);
            let own;
            if side == Side::Left {
                (own, main) = split_x(main, width);
            } else {
                (main, own) = split_x(main, main.width - width);
            }
            column(own, &sections, app, &mut self.pieces);
        }
        self.pieces.push(Piece { what: What::List, area: main, skin: app.skin(What::List) });
    }

    pub fn has(&self, what: What) -> bool {
        self.pieces.iter().any(|piece| piece.what == what)
    }

    /// Si se ven las entradas de Library, y las playlists.
    pub fn menus(&self) -> (Option<bool>, Option<bool>) {
        let of = |what| {
            let piece = self.pieces.iter().find(|piece| piece.what == what || piece.what == What::Sidebar)?;
            Some(piece.what != What::Sidebar && sidebar::flows(piece.skin))
        };
        (of(What::Sections), of(What::Playlists))
    }
}

/// Las filas que se lleva el marco de una sección, o su título.
fn edge(skin: &Skin) -> u16 {
    let title = match skin.what {
        What::Sections | What::Sidebar => "Library",
        What::Playlists => "Playlists",
        What::Queue => "Cola",
        What::Lyrics => "Letra",
        What::Search => "Search",
        // El suyo lleva el estado.
        What::Player | What::List => " ",
        What::Cover | What::Now | What::Keys | What::Words | What::Visualizer => "",
    };
    skin.edge(sidebar::usual_title(skin, title))
}

/// Las filas que se han pedido para una sección, si caben su marco y algo dentro.
fn asked(skin: &Skin, total: u16) -> Option<u16> {
    Some(skin.height?.of(total).max(edge(skin) + 1))
}

/// Las filas que necesita una sección en `width` celdas; `None`, las que haya.
fn natural(skin: &Skin, width: u16, app: &App) -> Option<u16> {
    let inner = width.saturating_sub(skin.sides());
    let shape = skin.shape();
    let rows = match skin.what {
        What::Sections | What::Playlists if sidebar::flows(skin) => sidebar::flow_height(skin, inner, app),
        What::Sections => app.config.sections.items.len() as u16,
        What::Queue if shape == Some(Shape::Line) => 1,
        What::Lyrics if shape != Some(Shape::All) => lyrics::rows(skin),
        What::Cover => pieces::cover_height(skin, inner, app),
        What::Search => 1,
        What::Now => {
            if shape == Some(Shape::Line) {
                1
            } else {
                2
            }
        }
        What::Keys => pieces::keys_height(skin, app),
        What::Words => skin.text.len().max(1) as u16,
        What::Visualizer => app.config.visualizer.height,
        _ => return None,
    };
    Some(rows + edge(skin))
}

/// Lo que mide una sección encima o debajo de la lista, de un lado a otro de la pantalla.
fn row_height(skin: &Skin, area: Rect, app: &App) -> u16 {
    if let Some(height) = asked(skin, area.height) {
        return height;
    }
    let most = match (skin.what, skin.shape()) {
        // Con muchas playlists, las demás salen al recorrerlas.
        (What::Playlists, Some(Shape::Nav)) => 2 + edge(skin),
        (What::Playlists, Some(Shape::Buttons)) => 3 + edge(skin),
        (What::Cover, _) => 14,
        _ => area.height,
    };
    natural(skin, area.width, app).unwrap_or(6 + edge(skin)).min(most)
}

/// Reparte una columna. Donde no caben las dos listas del menú, van en un cuadro; después sobra la portada y,
/// si hace falta, lo último.
fn column<'a>(area: Rect, sections: &[&'a Skin], app: &'a App, pieces: &mut Vec<Piece<'a>>) {
    let height = |skin: &Skin| asked(skin, area.height).or_else(|| natural(skin, area.width, app));
    // Lo que mide cada una, y si se queda también con lo que sobre.
    let mut all: Vec<(What, &Skin, Option<u16>)> =
        sections.iter().map(|skin| (skin.what, *skin, height(skin))).collect();
    let is_list =
        |(what, skin, _): &(What, &Skin, Option<u16>), wanted| *what == wanted && skin.shape() == Some(Shape::List);
    let lists = all.windows(2).position(|two| is_list(&two[0], What::Sections) && is_list(&two[1], What::Playlists));
    let used = |all: &[(What, &Skin, Option<u16>)]| all.iter().map(|(.., own)| own.unwrap_or(LEAST)).sum::<u16>();
    if let Some(at) = all.iter().position(|(what, ..)| *what == What::Cover) {
        // La portada se queda con lo que dejan las demás, que en un cuadro necesitan menos.
        let own = all[at].2.unwrap_or(0);
        let others = used(&all) - all[at].2.unwrap_or(LEAST) - if lists.is_some() { LEAST } else { 0 };
        let least = MIN_COVER + edge(all[at].1);
        let left = area.height.saturating_sub(others).min(own);
        if left < least.min(own) && all.len() > 1 {
            all.remove(at);
        } else {
            all[at].2 = Some(left);
        }
    }
    let lists = all.windows(2).position(|two| is_list(&two[0], What::Sections) && is_list(&two[1], What::Playlists));
    if let Some(at) = lists.filter(|_| used(&all) > area.height) {
        all.remove(at + 1);
        all[at] = (What::Sidebar, all[at].1, None);
    }
    while all.len() > 1 && used(&all) > area.height {
        all.pop();
    }
    // Si todas saben lo que miden, lo que sobra es de una lista.
    if all.iter().all(|(.., own)| own.is_some())
        && let Some(own) = all.iter_mut().rfind(|(what, skin, _)| {
            matches!(what, What::Sections | What::Queue | What::Lyrics) && skin.shape() == Some(Shape::List)
        })
    {
        own.2 = None;
    }
    let mut free = area.height.saturating_sub(all.iter().filter_map(|(.., own)| *own).sum());
    let mut open = all.iter().filter(|(.., own)| own.is_none()).count() as u16;
    let mut rest = area;
    for (what, skin, own) in all {
        let height = own.unwrap_or_else(|| {
            let share = free / open.max(1);
            (free, open) = (free - share, open - 1);
            share
        });
        let (at, below) = split_y(rest, height.min(rest.height));
        rest = below;
        if at.height > 0 {
            pieces.push(Piece { what, area: at, skin });
        }
    }
}
