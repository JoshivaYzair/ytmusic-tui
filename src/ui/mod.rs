//! Dibujo de la interfaz.
//!
//! Se escribe directamente en el búfer de ratatui, que compara con el anterior y manda a
//! la terminal solo las celdas que cambian. De cada lista solo se recorren las filas visibles.

mod cards;
mod content;
mod cover;
mod deck;
mod dialog;
mod glow;
mod keyboard;
mod links;
pub mod loader;
mod lyrics;
pub mod margin;
mod palette;
mod pieces;
mod plan;
mod player;
mod scene;
mod sidebar;
mod skin;
mod spectrum;
mod stage;
mod studio;
mod tailor;
mod volume;

use std::cell::Cell;
use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Block, Clear, Paragraph, Widget};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Content, Dialog, Focus, HEARD, Hit, Input};
use crate::design::Skin;
use crate::design::map::What;
use crate::image::Picture;
use crate::keys::Action;
use crate::layout::Shape;
use crate::theme::Theme;
pub use crate::ui::glow::{Glow, Slide};
pub use crate::ui::stage::Stage;
use plan::{MIN_WIDTH, Piece, Plan, Player};
use stage::Part;

const MIN_HEIGHT: u16 = 14;
const SEARCH_HEIGHT: u16 = 3;

pub fn draw(frame: &mut Frame, app: &App, now: Instant) {
    let area = frame.area();
    let theme = &app.config.theme;
    let ground = scene::ground(app);
    frame.buffer_mut().set_style(area, Style::new().bg(ground).fg(theme.text));
    app.room.set(0);
    app.begin(now);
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
    app.busy.set(Rect::ZERO);
    let mut glow = app.glow.borrow_mut();
    let mut glow = if app.is_smooth() {
        glow.begin(area);
        Some(glow)
    } else {
        *glow = Glow::default();
        None
    };
    let plan = Plan::new(area, app);
    let bars = plan.pieces.iter().find(|piece| piece.what == What::Visualizer && piece.area.height > 0);
    if let Some(bars) = bars {
        app.room.set(spectrum::room(bars.area.width.saturating_sub(bars.skin.sides().max(2)), &app.config.visualizer));
    }
    if app.room.get() == 0 && app.listens() {
        app.room.set(HEARD);
    }
    // Sin sitio propio, el menú se abre en el de la lista, con todo.
    let menus = plan.menus();
    app.menus.set(if menus == (None, None) { (Some(false), Some(false)) } else { menus });
    app.spots.borrow_mut().clear();
    app.spots.borrow_mut().extend(plan.pieces.iter().flat_map(|piece| {
        // Las dos listas del menú en un solo cuadro.
        let also = (piece.what == What::Sidebar).then_some((What::Playlists, piece.area));
        let own = if piece.what == What::Sidebar { What::Sections } else { piece.what };
        also.into_iter().chain([(own, piece.area)])
    }));
    let buf = frame.buffer_mut();
    // En la barra se escribe si el buscador no se abre en el centro.
    let typing = match &app.dialog {
        Some(Dialog::Palette(palette)) if !app.config.search.center => Some(&**palette),
        _ => None,
    };
    let mut bar = None;
    let mut list = area;
    for Piece { what, area, skin } in plan.pieces.iter().copied() {
        match what {
            What::List => {
                list = area;
                panel_of_list(area, buf, app, &plan, skin);
                stage.apply(Part::Content, area, buf, app, now);
            }
            What::Sidebar | What::Sections | What::Playlists => sidebar::draw(area, buf, app, skin, what),
            What::Search => bar = Some((area, search_box(area, buf, app, skin, typing.map(|p| &p.input)))),
            What::Visualizer => spectrum::draw(area, buf, app, skin),
            What::Player => {
                match plan.player {
                    Player::Full => player::draw(area, buf, app, now, skin),
                    Player::Line => player::line(area, buf, app, now, skin),
                    Player::Own(deck) => deck::draw(area, buf, app, now, (deck, skin), false),
                }
                stage.apply(Part::Player, area, buf, app, now);
            }
            What::Queue => pieces::queue(area, buf, app, skin),
            What::Cover => pieces::cover(area, buf, app, skin),
            What::Lyrics => lyrics::piece(area, buf, app, now, skin),
            What::Now => pieces::now(area, buf, app, skin),
            What::Keys => pieces::keys(area, buf, app, skin),
            What::Words => pieces::words(area, buf, app, skin),
        }
    }
    if let Some(glow) = &mut glow {
        let moving: Vec<Rect> = stage.moving().collect();
        let over = if app.dialog.is_some() { glow.over } else { Rect::ZERO };
        glow.apply(area, over, &moving, buf, app, now);
    }
    let picture = background.map(|(picture, ..)| picture);
    scene::draw(area, buf, app, picture);
    // Un cuadro en medio de la pantalla apaga lo demás.
    let dims = matches!(app.dialog, Some(Dialog::Palette(_))) && typing.is_none() && app.config.search.dim;
    let share = app.veil.go(f32::from(u8::from(dims)), 0.0, app);
    if share > 0.0 {
        palette::dim(area, buf, app, share);
    }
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
                (top, search_box(top, buf, app, app.skin(What::Search), Some(&palette.input)))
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
    if let Some(glow) = &mut glow {
        let over = match app.dialog {
            Some(Dialog::Cover | Dialog::Lyrics) => plan.middle,
            _ => app.dialog_area.get(),
        };
        let moving: Vec<Rect> = stage.moving().chain([app.busy.get()]).collect();
        glow.apply(over, Rect::ZERO, &moving, buf, app, now);
        glow.end(over, buf, now);
    }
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
    stage.end(buf, app);
    app.flow_ears();
    // Las imágenes no se pueden mezclar: esperan a que lo que las rodea deje de moverse.
    let mut placed = app.pictures.placed.borrow_mut();
    placed.retain(|placed| !stage.moving().any(|area| area.intersects(placed.area)));
    if let Some(at) = cursor {
        frame.set_cursor_position(at);
    }
}

/// La lista o, si el menú no tiene sitio propio y es lo activo, el menú. En su última línea van los avisos.
fn panel_of_list(area: Rect, buf: &mut Buffer, app: &App, plan: &Plan, skin: &Skin) {
    let menu = (app.focus == Focus::Sidebar && plan.menus() == (None, None)).then(|| {
        let menu = app.skin(What::Sections);
        if menu.shape() == Some(Shape::List) { menu } else { app.skin(What::Playlists) }
    });
    let skin = menu.unwrap_or(skin);
    // Sin el reproductor de siempre a la vista, por qué no suena una canción solo se puede leer entero aquí.
    let hidden = !plan.has(What::Player) || matches!(plan.player, Player::Own(_));
    // Con un cuadro abierto, los avisos van en él: podría taparlos.
    let notice = app.notice.as_ref().filter(|_| app.dialog.is_none());
    let notice = notice.or(app.player.error.as_ref().filter(|_| hidden));
    // Sin marco, el aviso se lleva una fila de la lista.
    let room = Rect { height: area.height - u16::from(skin.is_bare() && notice.is_some()), ..area };
    match menu {
        Some(menu) => sidebar::draw(room, buf, app, menu, What::Sidebar),
        None => {
            let hints = !plan.has(What::Search) && !plan.has(What::Keys);
            content::draw(room, buf, app, skin, hints);
        }
    }
    if let Some(notice) = notice {
        // Esa fila queda fuera del fondo de la lista.
        let theme = if skin.is_bare() { &app.config.theme } else { skin.theme(&app.config.theme) };
        put(buf, area.x + 2, area.bottom() - 1, area.width - 4, &format!(" {notice} "), theme.notice);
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
fn search_box(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    skin: &Skin,
    typing: Option<&Input>,
) -> (Rect, Option<Position>) {
    let theme = skin.theme(&app.config.theme);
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
    if inner.is_empty() {
        return (left, None);
    }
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
fn keys(area: Rect, buf: &mut Buffer, app: &App, theme: &Theme, title: u16) {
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
        put(buf, x, area.y, width, &text, theme.dim());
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
fn framed(area: Rect, buf: &mut Buffer, app: &App, theme: &Theme, borders: border::Set, active: bool) -> Rect {
    let border = if active { theme.border_active.at(0.0) } else { theme.border };
    let block = Block::bordered().border_set(borders).border_style(border);
    let inner = block.inner(area);
    block.render(area, buf);
    if active && !theme.border_active.is_flat() {
        around(area, buf, app, theme);
    }
    inner
}

/// Reparte el degradado del borde activo por el marco; si algo suena, da una vuelta cada pocos
/// segundos.
fn around(area: Rect, buf: &mut Buffer, app: &App, theme: &Theme) {
    const SECONDS: f32 = 6.0;
    let animations = &app.config.animations;
    let mut start = 0.0;
    let bars = app.bars();
    let mut own = None;
    if animations.enabled && animations.border {
        start = (app.time() / SECONDS).fract();
        let now = app.moment(app.time(), &bars);
        own = app.arts.border.as_ref().map(|border| border.at((area.width, area.height), &now));
        if app.player.is_playing() {
            app.flows(Duration::ZERO);
        }
    }
    let (width, height) = (area.width - 1, area.height - 1);
    // Una celda es el doble de alta que de ancha.
    let length = f32::from(2 * width + 4 * height);
    let mut paint = |x, y, at: u16| {
        let place = f32::from(at) / length;
        let place = own.as_mut().map_or(place - start, |own| own(place));
        let style = theme.border_active.around(place);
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
    &frames[app.step_of(app.time(), app.config.animations.symbols_speed as f32) % frames.len()]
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
fn cover_at(area: Rect, buf: &mut Buffer, app: &App, picture: &Picture, ground: Color) {
    picture.place(area, ground, buf, &mut app.pictures.placed.borrow_mut());
}

/// La portada de lo que suena, centrada en `room`. Devuelve dónde está.
fn cover_in(room: Rect, buf: &mut Buffer, app: &App, ground: Color) -> Rect {
    let Some(track) = app.player.track() else { return room };
    let (width, height) = app.cover_size(track, (room.width, room.height));
    let (x, y) = (room.x + (room.width - width) / 2, room.y + (room.height - height) / 2);
    let place = Rect { x, y, width, height };
    // Mientras llega, lo demás ya está en su sitio.
    if let Some(picture) = app.cover((width, height)) {
        cover_at(place, buf, app, picture, ground);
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
