//! Dibujo de la interfaz.
//!
//! Se escribe directamente en el búfer de ratatui, que compara con el anterior y manda a
//! la terminal solo las celdas que cambian. De cada lista solo se recorren las filas visibles.

mod content;
mod cover;
mod deck;
mod dialog;
pub mod loader;
mod lyrics;
pub mod margin;
mod palette;
mod pieces;
mod player;
mod scene;
mod sidebar;
mod skin;
mod spectrum;
mod stage;
mod studio;
mod volume;

use std::cell::Cell;
use std::time::Instant;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Block, Clear, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Content, Dialog, Focus, HEARD, Hit, Input};
use crate::design::map::{Slot, What};
use crate::design::{Deck, Map};
use crate::image::Picture;
use crate::keys::Action;
use crate::layout::{Decks, Panel, Row};
use crate::theme::Theme;
pub use crate::ui::stage::Stage;
use sidebar::Lists;
use skin::Skin;
use stage::Part;

const MIN_WIDTH: u16 = 40;
const MIN_HEIGHT: u16 = 14;
const SEARCH_HEIGHT: u16 = 3;
/// Filas que el visualizador deja como mínimo a los paneles del centro.
const MIN_PANELS: u16 = 8;
/// Por debajo de este ancho solo cabe un panel: se muestra el que tiene el foco.
const TWO_PANELS: u16 = 72;

/// El reproductor que se dibuja.
#[derive(Clone, Copy)]
enum Player<'a> {
    Full,
    Line,
    Own(&'a Deck),
}

impl Player<'_> {
    fn height(self) -> u16 {
        match self {
            Self::Full => 5,
            Self::Line => 1,
            Self::Own(deck) => deck.height(),
        }
    }
}

/// Una pieza de la pantalla en su sitio.
struct Piece<'a> {
    what: What,
    area: Rect,
    /// Cómo es, si la pantalla la ha dibujado la persona.
    slot: Option<&'a Slot>,
}

struct Plan<'a> {
    pieces: Vec<Piece<'a>>,
    player: Player<'a>,
    /// Donde se abre lo que deja a la vista el reproductor.
    middle: Rect,
}

impl<'a> Plan<'a> {
    /// Reparte la pantalla. Donde no cabe lo elegido, prueba con un reproductor más bajo y, después, con la
    /// pantalla de siempre.
    fn new(area: Rect, app: &'a App) -> Self {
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
        let places = heights.iter().find_map(|bars| {
            map.place(area, |slot| match slot.what {
                What::Player => Some(player.height()),
                What::Visualizer => Some(*bars),
                What::Search => Some(SEARCH_HEIGHT - 2 + slot.edge()),
                What::Now => Some(2 + slot.edge()),
                What::Keys => Some(1 + slot.edge()),
                What::Words => Some(slot.text.len().max(1) as u16 + slot.edge()),
                _ => None,
            })
        })?;
        let pieces: Vec<Piece> = map
            .slots
            .iter()
            .zip(places)
            .map(|(slot, area)| Piece { what: slot.what, area, slot: Some(slot) })
            .collect();
        let find = |what| pieces.iter().find(|piece| piece.what == what).map(|piece| piece.area);
        let list = find(What::List)?;
        let middle = match find(What::Player) {
            None => area,
            // En una línea siempre cabe algo.
            Some(at) if at.height < player.height() && !matches!(player, Player::Line) => return None,
            Some(at) if at.width == area.width => {
                let (above, below) = (split_y(area, at.y - area.y).0, split_y(area, at.bottom() - area.y).1);
                if above.height >= below.height { above } else { below }
            }
            Some(_) => list,
        };
        Some(Self { pieces, player, middle })
    }

    /// La de `layout.rows` y `layout.panels`. Las cuentas se hacen a mano: `Layout` de ratatui resuelve
    /// ecuaciones, y se llevaba más de la mitad del tiempo de cada dibujo.
    fn classic(area: Rect, app: &'a App, players: [Player<'a>; 3]) -> Self {
        let layout = &app.config.layout;
        let has = |row| layout.rows.contains(&row);
        let search = if has_bar(app) && has(Row::Search) { SEARCH_HEIGHT } else { 0 };
        let left = area.height - search;
        // Uno alto deja sitio a la lista.
        let fits = |player: &Player| !matches!(player, Player::Own(_)) || player.height() + MIN_PANELS <= left;
        let player = players.into_iter().find(fits).unwrap_or(Player::Full);
        let player_height = if has(Row::Player) { player.height() } else { 0 };
        let free = left - player_height;
        let mut bars = 0;
        if has(Row::Visualizer) {
            bars = app.config.visualizer.height.min(free.saturating_sub(MIN_PANELS));
            if bars >= 2 {
                app.room.set(spectrum::room(area.width - 2, &app.config.visualizer));
            }
            if bars < 2 || !app.config.visualizer.enabled {
                bars = 0;
            }
        }
        let mut plan = Self { pieces: Vec::new(), player, middle: area };
        let mut rest = area;
        for row in &layout.rows {
            let (what, height) = match row {
                Row::Search => (What::Search, search),
                Row::Panels => (What::List, free - bars),
                Row::Visualizer => (What::Visualizer, bars),
                Row::Player => (What::Player, player_height),
            };
            let (at, below) = split_y(rest, height);
            rest = below;
            if what == What::List {
                plan.middle = at;
                plan.panels(at, app);
            } else if height > 0 {
                plan.pieces.push(Piece { what, area: at, slot: None });
            }
        }
        plan
    }

    /// La barra lateral y la lista, o solo la lista si no caben los dos.
    fn panels(&mut self, area: Rect, app: &App) {
        let layout = &app.config.layout;
        let side = layout.panels.iter().position(|p| *p == Panel::Sidebar);
        let mut main = area;
        if let Some(side) = side.filter(|_| area.width >= TWO_PANELS) {
            let width = match layout.sidebar_width {
                0 => (area.width / 5).clamp(20, 30),
                width => width.min(area.width - MIN_WIDTH),
            };
            let left;
            if side == 0 {
                (left, main) = split_x(area, width);
            } else {
                (main, left) = split_x(area, area.width - width);
            }
            self.pieces.push(Piece { what: What::Sidebar, area: left, slot: None });
        }
        self.pieces.push(Piece { what: What::List, area: main, slot: None });
    }

    fn has(&self, what: What) -> bool {
        self.pieces.iter().any(|piece| piece.what == what)
    }
}

/// Si la barra para buscar se ve siempre: porque se quiere o porque es donde se escribe.
fn has_bar(app: &App) -> bool {
    app.config.search.bar || !app.config.search.center
}

pub fn draw(frame: &mut Frame, app: &App, now: Instant) {
    let area = frame.area();
    let theme = &app.config.theme;
    let ground = scene::ground(app);
    frame.buffer_mut().set_style(area, Style::new().bg(ground).fg(theme.text));
    app.clock.set(Some(now));
    app.room.set(0);
    app.lively.set(false);
    app.karaoke.seen.set(false);
    app.pictures.cover_sizes.borrow_mut().clear();
    app.pictures.sample_room.set((0, 0));
    app.dialog_area.set(Rect::ZERO);
    app.hits.borrow_mut().clear();
    app.pictures.placed.borrow_mut().clear();
    app.pictures.missing.borrow_mut().clear();
    app.pictures.screen.set((area.width, area.height));
    let background = app.background();
    if let Some((picture, ..)) = background {
        picture.draw(area, frame.buffer_mut());
    }
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text = format!("Terminal demasiado pequeña (mínimo {MIN_WIDTH}x{MIN_HEIGHT})");
        frame.render_widget(Paragraph::new(text), area);
        return;
    }
    let mut stage = app.stage.borrow_mut();
    stage.begin(app, area, now);
    let plan = Plan::new(area, app);
    let bars = plan.pieces.iter().find(|piece| piece.what == What::Visualizer && piece.area.height > 0);
    if let Some(bars) = bars {
        app.room.set(spectrum::room(bars.area.width.saturating_sub(2), &app.config.visualizer));
    }
    if app.room.get() == 0 && app.listens() {
        app.room.set(HEARD);
    }
    let buf = frame.buffer_mut();
    // En la barra se escribe si el buscador no se abre en el centro.
    let typing = match &app.dialog {
        Some(Dialog::Palette(palette)) if !app.config.search.center => Some(&**palette),
        _ => None,
    };
    let mut bar = None;
    let mut list = area;
    for Piece { what, area, slot } in &plan.pieces {
        let area = *area;
        match (what, slot) {
            (What::List, _) => {
                list = area;
                panel_of_list(area, buf, app, &plan, *slot);
                stage.apply(Part::Content, area, buf, app, now);
            }
            (What::Sidebar, _) => {
                // Con una basta.
                let cover = !plan.has(What::Cover) && !matches!(plan.player, Player::Own(deck) if deck.has_cover());
                sidebar::draw(area, buf, app, Skin::of(*slot), cover);
            }
            (What::Sections | What::Playlists, _) => {
                let lists = match what {
                    What::Sections if plan.has(What::Playlists) => Lists::Sections,
                    What::Playlists if plan.has(What::Sections) => Lists::Playlists,
                    _ => Lists::All,
                };
                sidebar::list(area, buf, app, Skin::of(*slot), lists);
            }
            (What::Search, _) => {
                bar = Some((area, search_box(area, buf, app, Skin::of(*slot), typing.map(|p| &p.input))))
            }
            (What::Visualizer, _) if area.height > 0 => {
                spectrum::draw(Rect { x: area.x + 1, width: area.width.saturating_sub(2), ..area }, buf, app);
            }
            (What::Player, _) => {
                match plan.player {
                    Player::Full => player::draw(area, buf, app, now),
                    Player::Line => player::line(area, buf, app, now),
                    Player::Own(deck) => deck::draw(area, buf, app, now, deck, false),
                }
                stage.apply(Part::Player, area, buf, app, now);
            }
            (What::Queue, Some(slot)) => pieces::queue(area, buf, app, slot),
            (What::Cover, Some(slot)) => pieces::cover(area, buf, app, slot),
            (What::Lyrics, Some(slot)) => lyrics::piece(area, buf, app, now, slot),
            (What::Now, Some(slot)) => pieces::now(area, buf, app, slot),
            (What::Keys, Some(slot)) => pieces::keys(area, buf, app, slot),
            (What::Words, Some(slot)) => pieces::words(area, buf, app, slot),
            // Las barras apagadas; lo demás siempre dice cómo es.
            _ => {}
        }
    }
    let picture = background.map(|(picture, ..)| picture);
    scene::draw(area, buf, app, picture);
    if app.shows_volume(now) {
        volume::large(plan.middle, buf, app);
    }
    let cursor = match (&app.dialog, typing) {
        (_, Some(palette)) => {
            let (area, (typed, cursor)) = bar.unwrap_or_else(|| {
                // Una pantalla sin barra: sale encima de la lista mientras se escribe.
                let top = Rect { height: SEARCH_HEIGHT, ..list };
                Clear.render(top, buf);
                buf.set_style(top, Style::new().bg(theme.background));
                (top, search_box(top, buf, app, Skin::default(), Some(&palette.input)))
            });
            palette::below(area, typed, buf, app, palette);
            cursor
        }
        // Deja a la vista el reproductor.
        (Some(Dialog::Cover), _) => {
            cover::draw(plan.middle, buf, app);
            None
        }
        (Some(Dialog::Lyrics), _) => {
            lyrics::large(plan.middle, buf, app, now);
            None
        }
        (Some(dialog), _) => dialog::draw(area, buf, app, dialog),
        (None, _) => None,
    };
    stage.apply(Part::Dialog, app.dialog_area.get(), buf, app, now);
    // Los colores de la terminal pueden no leerse encima de una imagen: se cambian por otros.
    if let Some((_, back, text)) = background {
        for cell in &mut buf.content {
            if cell.fg == Color::Reset {
                cell.fg = text;
            }
            if cell.bg == Color::Reset {
                cell.bg = back;
            }
        }
    }
    stage.apply(Part::Screen, area, buf, app, now);
    stage.end(buf, app, now);
    // Las imágenes no se pueden mezclar: esperan a que lo que las rodea deje de moverse.
    let mut placed = app.pictures.placed.borrow_mut();
    placed.retain(|placed| !stage.moving().any(|area| area.intersects(placed.area)));
    if let Some(at) = cursor {
        frame.set_cursor_position(at);
    }
}

/// La lista o, si el menú no tiene sitio propio y es lo activo, el menú. En su última línea van los avisos.
fn panel_of_list(area: Rect, buf: &mut Buffer, app: &App, plan: &Plan, slot: Option<&Slot>) {
    let has_side = [What::Sidebar, What::Sections, What::Playlists].iter().any(|what| plan.has(*what));
    // Sin el reproductor de siempre a la vista, por qué no suena una canción solo se puede leer entero aquí.
    let hidden = !plan.has(What::Player) || matches!(plan.player, Player::Own(_));
    // Con un cuadro abierto, los avisos van en él: podría taparlos.
    let notice = app.notice.as_ref().filter(|_| app.dialog.is_none());
    let notice = notice.or(app.player.error.as_ref().filter(|_| hidden));
    let skin = Skin::of(slot);
    // Sin marco, el aviso se lleva una fila de la lista.
    let room = Rect { height: area.height - u16::from(skin.is_bare() && notice.is_some()), ..area };
    if app.focus == Focus::Sidebar && !has_side {
        sidebar::draw(room, buf, app, skin.untitled(), true);
    } else {
        let hints = !plan.has(What::Search) && !plan.has(What::Keys);
        content::draw(room, buf, app, skin, hints);
    }
    if let Some(notice) = notice {
        let style = app.config.theme.notice;
        put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {notice} "), style);
    }
}

/// Parte un rectángulo en dos; el primero mide `width`.
fn split_x(area: Rect, width: u16) -> (Rect, Rect) {
    (Rect { width, ..area }, Rect { x: area.x + width, width: area.width - width, ..area })
}

/// Parte un rectángulo en dos; el primero mide `height`.
fn split_y(area: Rect, height: u16) -> (Rect, Rect) {
    (Rect { height, ..area }, Rect { y: area.y + height, height: area.height - height, ..area })
}

/// La barra para buscar: lo que se está escribiendo, y dónde va el cursor, o lo último que se ha buscado.
/// Devuelve también la parte en la que se escribe; en el resto, un clic hace lo que dice.
fn search_box(area: Rect, buf: &mut Buffer, app: &App, skin: Skin, typing: Option<&Input>) -> (Rect, Option<Position>) {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    let hint = if typing.is_some() {
        format!("{}: cerrar", key(Action::Back))
    } else {
        format!("Ayuda: {}", key(Action::Help))
    };
    let help_width = (hint.width() as u16 + 4).min(area.width / 3);
    let (left, right) = split_x(area, area.width - help_width);
    app.touch(left, Hit::Do(Action::Search));
    app.touch(right, Hit::Do(Action::Help));
    let inner = skin.panel(left, buf, app, "Search", typing.is_some());
    let line = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), height: 1, ..inner };
    let cursor = typing.map(|input| field(line, buf, theme, input));
    let (text, style) = match (&app.view().content, typing) {
        (_, Some(input)) if !input.text.is_empty() => (String::new(), theme.dim()),
        (_, Some(_)) => (format!("Escribe y pulsa {}, o / para dar una orden", key(Action::Select)), theme.dim()),
        (Content::Search { query, .. }, _) if !query.is_empty() => (query.to_string(), theme.text()),
        _ => (format!("Pulsa {} para buscar", key(Action::Search)), theme.dim()),
    };
    if !text.is_empty() {
        put(buf, line.x, line.y, line.width, &text, style);
    }
    let inner = skin.untitled().panel(right, buf, app, "", false);
    // Sin marco, a la altura de lo que se escribe.
    put(buf, inner.x + 1, line.y, inner.width.saturating_sub(1), &hint, theme.dim());
    (left, cursor)
}

/// Las teclas para empezar, en el borde de la lista, si no lo dice la barra fija.
fn keys(area: Rect, buf: &mut Buffer, app: &App, title: u16) {
    let key = |action| app.config.keys.label(action);
    let all = [(Action::Search, "buscar"), (Action::Command, "órdenes"), (Action::Help, "ayuda")];
    let known = all.iter().filter(|(action, _)| !key(*action).is_empty());
    let parts: Vec<(Action, String)> =
        known.map(|(action, text)| (*action, format!("{} {text}", key(*action)))).collect();
    let text: Vec<&str> = parts.iter().map(|(_, text)| &**text).collect();
    let text = format!(" {} ", text.join(" · "));
    let width = text.width() as u16;
    if area.width > title + width + 6 {
        let mut x = area.right() - width - 2;
        put(buf, x, area.y, width, &text, app.config.theme.dim());
        for (action, text) in parts {
            let width = text.width() as u16;
            app.touch(Rect { x: x + 1, width, height: 1, ..area }, Hit::Do(action));
            x += width + 3;
        }
    }
}

/// Escribe el texto de un cuadro y devuelve dónde va el cursor. Si no cabe, se ve la parte que
/// termina en él.
fn field(area: Rect, buf: &mut Buffer, theme: &Theme, input: &Input) -> Position {
    let mut before = input.before_cursor();
    while before.width() as u16 >= area.width {
        let first = before.chars().next().map_or(0, char::len_utf8);
        before = &before[first..];
    }
    let start = input.before_cursor().len() - before.len();
    put(buf, area.x, area.y, area.width, &input.text[start..], theme.text());
    Position::new(area.x + before.width() as u16, area.y)
}

/// Dibuja el marco de un panel, resaltado si está activo, y devuelve el interior.
fn framed(area: Rect, buf: &mut Buffer, app: &App, borders: border::Set, title: &str, active: bool) -> Rect {
    let theme = &app.config.theme;
    let border = if active { theme.border_active.at(0.0) } else { theme.border };
    let block = Block::bordered().border_set(borders).border_style(border);
    let inner = block.inner(area);
    block.render(area, buf);
    if active && !theme.border_active.is_flat() {
        around(area, buf, app);
    }
    if !title.is_empty() && area.width > 2 {
        buf.set_stringn(area.x + 1, area.y, format!(" {title} "), area.width as usize - 2, theme.title(active));
    }
    inner
}

/// Reparte el degradado del borde activo por el marco; si algo suena, da una vuelta cada pocos
/// segundos.
fn around(area: Rect, buf: &mut Buffer, app: &App) {
    const SECONDS: usize = 6;
    let animations = &app.config.animations;
    let mut start = 0.0;
    let bars = app.bars();
    let mut own = None;
    if animations.enabled && animations.border {
        let turn = SECONDS * animations.fps as usize;
        start = (app.frame % turn) as f32 / turn as f32;
        let now = app.moment(app.frame as f32 / animations.fps as f32, &bars);
        own = app.arts.border.as_ref().map(|border| border.at((area.width, area.height), &now));
        if app.player.is_playing() {
            app.lively.set(true);
        }
    }
    let (width, height) = (area.width - 1, area.height - 1);
    // Una celda es el doble de alta que de ancha.
    let length = f32::from(2 * width + 4 * height);
    let mut paint = |x, y, at: u16| {
        let place = f32::from(at) / length;
        let place = own.as_mut().map_or(place - start, |own| own(place));
        let style = app.config.theme.border_active.around(place);
        buf[(x, y)].set_style(style);
    };
    for i in 0..=width {
        paint(area.x + i, area.y, i);
        paint(area.x + width - i, area.y + height, width + 2 * height + i);
    }
    for i in 1..height {
        paint(area.x + width, area.y + i, width + 2 * i);
        paint(area.x, area.y + height - i, 2 * width + 2 * height + 2 * i);
    }
}

/// El fotograma que toca de una animación o, si no se mueve, su símbolo.
fn animated<'a>(app: &'a App, frames: &'a [String], still: &'a str) -> &'a str {
    if !app.config.animations.enabled || frames.is_empty() {
        return still;
    }
    app.lively.set(true);
    &frames[app.frame % frames.len()]
}

/// El símbolo de lo que está cargando.
fn loading(app: &App) -> &str {
    animated(app, &app.config.animations.loading, &app.config.symbols.loading)
}

/// Escribe `text` en `width` celdas; si no cabe, termina en `…`.
fn put(buf: &mut Buffer, x: u16, y: u16, width: u16, text: &str, style: Style) {
    if width == 0 {
        return;
    }
    if text.width() <= width as usize {
        buf.set_stringn(x, y, text, width as usize, style);
    } else {
        let (end, _) = buf.set_stringn(x, y, text, width as usize - 1, style);
        buf.set_stringn(end, y, "…", 1, style);
    }
}

/// Dibuja una portada, o le deja el sitio si la terminal sabe pintarla.
fn cover_at(area: Rect, buf: &mut Buffer, app: &App, picture: &Picture) {
    picture.place(area, scene::ground(app), buf, &mut app.pictures.placed.borrow_mut());
}

/// La portada de lo que suena, centrada en `room`. Devuelve dónde está.
fn cover_in(room: Rect, buf: &mut Buffer, app: &App) -> Rect {
    let Some(track) = app.player.track() else { return room };
    let (width, height) = app.cover_size(track, (room.width, room.height));
    let (x, y) = (room.x + (room.width - width) / 2, room.y + (room.height - height) / 2);
    let place = Rect { x, y, width, height };
    // Mientras llega, lo demás ya está en su sitio.
    if let Some(picture) = app.cover((width, height)) {
        cover_at(place, buf, app, picture);
    } else if app.pictures.no_cover.is_some() && height > 0 {
        put(buf, x + 1, y, width.saturating_sub(2), "Sin portada", app.config.theme.dim());
    }
    place
}

/// Pinta una zona entera, sin lo que hubiera dibujado: puede haber una imagen de fondo.
fn fill(area: Rect, buf: &mut Buffer, style: Style) {
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            buf[(x, y)].set_symbol(" ").set_style(style);
        }
    }
}

/// Estilo de una fila de lista. La seleccionada resalta entera solo en el panel activo.
fn row_style(theme: &Theme, selected: bool, active: bool, playing: bool) -> Style {
    match (selected, active) {
        (true, true) => theme.selected,
        (true, false) => theme.strong(),
        _ if playing => theme.playing,
        _ => theme.text(),
    }
}

/// Mueve `offset` lo justo para que se vea `selected` y no sobre hueco al final.
fn scroll(offset: &Cell<usize>, selected: usize, height: usize, len: usize) -> usize {
    scroll_by(offset, selected, height, len, |_| 1)
}

/// Lo mismo con filas de distinta altura, que da `tall`.
fn scroll_by(offset: &Cell<usize>, selected: usize, height: usize, len: usize, tall: impl Fn(usize) -> usize) -> usize {
    let last = len.saturating_sub(1);
    // La primera desde la que se ve otra entera.
    let first = |to: usize| {
        let mut used = 0;
        let fits = |i: &usize| {
            used += tall(*i);
            used <= height
        };
        if len == 0 { 0 } else { (0..=to).rev().take_while(fits).last().unwrap_or(to) }
    };
    let selected = selected.min(last);
    let at = offset.get().clamp(first(selected), selected).min(first(last));
    offset.set(at);
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolling_follows_the_selection() {
        let offset = Cell::new(0);
        assert_eq!(scroll(&offset, 3, 5, 20), 0);
        assert_eq!(scroll(&offset, 5, 5, 20), 1);
        assert_eq!(scroll(&offset, 19, 5, 20), 15);
        assert_eq!(scroll(&offset, 16, 5, 20), 15);
        assert_eq!(scroll(&offset, 14, 5, 20), 14);
        // La ventana crece: no queda hueco debajo de la última fila.
        assert_eq!(scroll(&offset, 14, 18, 20), 2);
        assert_eq!(scroll(&offset, 0, 5, 0), 0);
        // Con filas de tres y un título de una cada cinco.
        let tall = |i: usize| if i.is_multiple_of(5) { 1 } else { 3 };
        assert_eq!(scroll_by(&offset, 3, 10, 20, tall), 0);
        assert_eq!(scroll_by(&offset, 4, 10, 20, tall), 2);
        assert_eq!(scroll_by(&offset, 19, 10, 20, tall), 17);
        assert_eq!(scroll_by(&offset, 2, 2, 20, tall), 2);
    }

    #[test]
    fn long_and_wide_text_is_cut_inside_its_cells() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 6, 1));
        put(&mut buf, 0, 0, 5, "abcdef", Style::new());
        assert_eq!(buf, Buffer::with_lines(["abcd… "]));
        let mut buf = Buffer::empty(Rect::new(0, 0, 6, 1));
        // Cada ideograma ocupa dos celdas.
        put(&mut buf, 0, 0, 4, "夜の電車", Style::new());
        assert_eq!(buf, Buffer::with_lines(["夜…   "]));
    }
}
