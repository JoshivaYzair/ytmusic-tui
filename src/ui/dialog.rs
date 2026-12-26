//! Los cuadros que se abren encima de lo demás.

use std::borrow::Cow;
use std::cell::Cell;

use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::symbols::border;
use ratatui::widgets::{Clear, Widget};
use unicode_width::UnicodeWidthStr;

use super::content::wrap;
use super::{
    Hit, cover_at, field, fill, framed, keyboard, links, palette, put, row_style, scene, scroll, studio, tailor,
};
use crate::app::{App, Choice, Choose, Dialog, Look, Naming, Playlist, Step};
use crate::art::Kind;
use crate::keys::Action;
use crate::model::Menu;
use crate::theme::PARTS;

/// Dibuja el cuadro abierto y devuelve dónde va el cursor, si se escribe en él.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, dialog: &Dialog) -> Option<Position> {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    match dialog {
        Dialog::Help(offset) => help(area, buf, app, offset),
        Dialog::Palette(open) => return Some(palette::draw(area, buf, app, open)),
        Dialog::Name { input, what, .. } => {
            let own;
            let title = match what {
                Naming::New | Naming::Links => "Nueva playlist",
                Naming::NewInAccount => "Nueva playlist en tu cuenta",
                Naming::Rename(_) => "Cambiar el nombre",
                Naming::Theme => "Nombre del tema",
                Naming::Color(part) => PARTS[*part].1,
                Naming::Value(look) => look.name(),
                Naming::Trait(what, part) => part.name(*what),
                Naming::Entry(_) => "Cómo se llama",
                Naming::Icon(_) => "Icono",
                Naming::Shortcut(key) => {
                    own = format!("La orden que da {}", key.label());
                    &own
                }
                Naming::Art(Kind::Transition, _) => "Nueva transición",
                Naming::Art(Kind::Scene, _) => "Nuevo fondo",
                Naming::Art(Kind::Loader, _) => "Nuevo dibujo de carga",
                Naming::Art(Kind::Bars, _) => "Nuevas barras",
                Naming::Art(Kind::Screen, _) => "Nueva pantalla",
                Naming::Art(Kind::Player, _) => "Nuevo reproductor",
            };
            let hint = match what {
                Naming::Color(part) if PARTS[*part].2 => "\"#rrggbb\" o un nombre; con comas, un degradado",
                Naming::Color(_) => "\"#rrggbb\", un nombre como cyan, o reset",
                Naming::Value(Look::Frames) => "Un número entre 10 y 240",
                Naming::Value(Look::Font) => "El nombre, como Cascadia Code; vacío, la suya",
                Naming::Value(Look::Background) => "La ruta de un JPG, PNG o GIF; vacío, ninguna",
                Naming::Value(Look::Strength | Look::SceneStrength) => "Un número entre 5 y 100",
                Naming::Value(Look::SceneDensity) => "Un número entre 1 y 100",
                Naming::Value(Look::VolumeWidth) => "Un número entre 4 y 40",
                Naming::Value(Look::Duration) => "Milisegundos, entre 50 y 3000",
                Naming::Value(Look::Playing | Look::Loading) => "Cada cuadro, separado por un espacio: ♪ ♫",
                Naming::Value(Look::Border) => "Una fórmula: p es la vuelta al panel; t, los segundos",
                Naming::Value(Look::Titles) => "Un número entre 1 y 40",
                Naming::Value(Look::LyricsOffset) => "Milisegundos por delante; -200, por detrás",
                Naming::Value(Look::Opacity) => "Un número entre 20 y 100",
                Naming::Value(Look::Padding) => "Un número entre 0 y 60",
                Naming::Trait(_, part) => part.hint(),
                Naming::Entry(_) => "Vacío, como venía",
                Naming::Shortcut(_) => "Por ejemplo, /play rock r · Vacío, ninguna",
                Naming::Icon(_) => "Un símbolo o un emoji (Win + .); vacío, el de siempre",
                Naming::Value(_) => "Puntos, entre 6 y 72; 0, el de la terminal",
                Naming::Links => "Enter: guardar · Esc: volver a los enlaces",
                _ => "Enter: guardar · Esc: cancelar",
            };
            let inner = popup(area, buf, app, (50, 1), title, hint);
            return Some(field(Rect { x: inner.x + 1, width: inner.width - 2, ..inner }, buf, theme, input));
        }
        Dialog::Links(open) => return Some(links::draw(area, buf, app, open)),
        Dialog::Pick { track, selected, offset } => {
            let choices = app.choices();
            let rows = choices.len();
            let hint = format!("{}: elegir · {}: cancelar", key(Action::Select), key(Action::Back));
            let title = format!("Guardar «{}» en", track.title);
            let inner = popup(area, buf, app, (50, rows.min(12) as u16), &title, &hint);
            list(inner, buf, app, (*selected, offset, rows), |i| match &choices[i] {
                Choice::New => (Menu::NewPlaylist.label().into(), "".into()),
                Choice::NewInAccount => (Menu::NewPlaylist.label().into(), ACCOUNT.into()),
                Choice::In(Playlist::Pc(id)) => (app.library.playlist(*id).map_or("", |p| &p.name).into(), "".into()),
                Choice::In(Playlist::Account(c)) => ((&*c.title).into(), ACCOUNT.into()),
            });
        }
        Dialog::Look { look, offset } => {
            let (group, row) = look.place();
            let rows = Look::GROUPS[group].1;
            let next = key(Action::SwitchPanel);
            let hint = format!("←→: cambiar · {}: elegir · {next}: siguiente grupo", key(Action::Select));
            // Todos miden lo mismo: al pasar de uno a otro no cambia de tamaño.
            let most = Look::GROUPS.iter().map(|(_, rows)| rows.len()).max().unwrap_or(0) as u16;
            let inner = popup(area, buf, app, (88, most + 2), "Personalizar", &hint);
            tabs(inner, buf, app, group, Look::GROUPS.iter().map(|(name, _)| *name));
            let under = 2.min(inner.height);
            let inner = Rect { y: inner.y + under, height: inner.height - under, ..inner };
            list(inner, buf, app, (row, offset, rows.len()), |i| {
                let (look, name) = rows[i];
                (name.into(), app.look(look).into())
            });
        }
        Dialog::Section { what, selected, offset } => tailor::section(area, buf, app, *what, *selected, offset),
        Dialog::Entries { selected, offset } => tailor::entries(area, buf, app, *selected, offset),
        Dialog::Studio(open) => studio::draw(area, buf, app, open),
        Dialog::Keys(open) => keyboard::draw(area, buf, app, open),
        Dialog::Gallery { selected, offset } => gallery(area, buf, app, *selected, offset),
        // Van en otro sitio de la pantalla.
        Dialog::Cover | Dialog::Lyrics => {}
        Dialog::Colors { selected, offset } => {
            let rows = PARTS.len();
            let hint = format!("←→: otro · {}: escribirlo · Supr: quitarlo", key(Action::Select));
            let title = format!("Colores de {}", theme.name);
            let inner = popup(area, buf, app, (54, rows as u16), &title, &hint);
            // Una muestra de cada color, a la derecha.
            const SAMPLE: u16 = 4;
            let names = Rect { width: inner.width.saturating_sub(SAMPLE + 1), ..inner };
            list(names, buf, app, (*selected, offset, rows), |i| (PARTS[i].1.into(), (&*theme.values[i]).into()));
            for (y, i) in (inner.y..inner.bottom()).zip(offset.get()..rows) {
                for n in 0..SAMPLE.min(inner.width) {
                    // El fondo de la terminal solo se puede enseñar dejándolo ver.
                    let (symbol, style) = if i == 0 || theme.values[i] == PARTS[0].0 {
                        (" ", Style::new().bg(theme.background))
                    } else {
                        ("█", theme.sample(i, f32::from(n) / f32::from(SAMPLE - 1)))
                    };
                    buf[(names.right() + n, y)].set_symbol(symbol).set_style(style);
                }
            }
        }
        Dialog::Message { title, text: why } => {
            let hint = format!("{}: cerrar", key(Action::Back));
            text(area, buf, app, 72, title, why, &hint, false);
        }
        Dialog::Confirm { title, question, accept, .. } => {
            let hint = format!("{}: {accept} · {}: cancelar", key(Action::Select), key(Action::Back));
            text(area, buf, app, 50, title, question, &hint, false);
        }
        Dialog::Connect(connect) => {
            let step = connect.step;
            let writes = step == Step::File;
            let line = text(area, buf, app, 72, "Conectar tu cuenta de YouTube", step.text(), step.hint(), writes);
            return writes.then(|| field(line, buf, theme, &connect.input));
        }
    }
    None
}

const ACCOUNT: &str = "En tu cuenta";

/// Las imágenes de fondo que hay y, al lado, una muestra de la elegida.
fn gallery(area: Rect, buf: &mut Buffer, app: &App, selected: usize, offset: &Cell<usize>) {
    /// Lo que ocupa la lista, y desde qué ancho cabe la muestra.
    const LIST: u16 = 34;
    const WITH_SAMPLE: u16 = 74;
    let theme = &app.config.theme;
    let choices = app.choices_of_image();
    let now = app.chosen_image();
    let key = |action| app.config.keys.label(action);
    let strength = app.config.background.strength;
    let hint = format!("{}: elegir · ←→: se nota al {strength} % · {}: volver", key(Action::Select), key(Action::Back));
    let title = format!("Imagen del tema {}", theme.name);
    let wide = area.width >= WITH_SAMPLE;
    let width = if wide { (area.width - 6).min(100) } else { 50 };
    let height = if wide { (area.height - 4).min(22) } else { (choices.len() as u16).min(16) };
    let inner = popup(area, buf, app, (width, height), &title, &hint);
    let names = Rect { width: if wide { LIST } else { inner.width }, ..inner };
    list(names, buf, app, (selected, offset, choices.len()), |i| {
        let mark = if choices[i] == now { "✓" } else { "" };
        (choices[i].text().into(), mark.into())
    });
    if !wide {
        return;
    }
    let room = Rect { x: names.right() + 1, width: inner.width - LIST - 1, ..inner };
    app.pictures.sample_room.set((room.width, room.height));
    let say = |buf: &mut Buffer, text: &str| {
        let lines = wrap(text, usize::from(room.width) - 2);
        for (y, line) in (room.y + 1..room.bottom()).zip(lines) {
            put(buf, room.x + 1, y, room.width - 2, line, theme.dim());
        }
    };
    match (app.sample_picture(), &app.pictures.no_sample) {
        (Some(picture), _) => cover_at(room, buf, app, picture, scene::ground(app)),
        (None, Some(why)) => say(buf, &format!("No se puede usar: {why}")),
        _ => match &choices[selected.min(choices.len() - 1)] {
            Choose::Image(_) => say(buf, "Abriendo la imagen…"),
            Choose::None => say(buf, "Se ve solo el color del tema, o el fondo de tu terminal."),
            Choose::Browse => say(buf, "Elige cualquier JPG, PNG o GIF. Se guarda una copia, por si luego lo mueves."),
            Choose::Write => say(buf, "Escribe dónde está el archivo. Puedes pegar la ruta con Ctrl+V."),
            Choose::Folder => say(buf, "Los JPG, PNG y GIF que pongas en esa carpeta salen en esta lista."),
        },
    }
}

/// Los nombres de los grupos, en una línea.
pub fn tabs(area: Rect, buf: &mut Buffer, app: &App, now: usize, names: impl Iterator<Item = &'static str> + Clone) {
    let theme = &app.config.theme;
    let mut x = area.x + 1;
    // Donde no caben todos, sobran los primeros que hagan falta para leer el del elegido.
    let long = |first| names.clone().take(now + 1).skip(first).map(|name| name.width() + 2).sum::<usize>();
    let first = (0..now).find(|first| long(*first) <= usize::from(area.width)).unwrap_or(now);
    for (i, name) in names.enumerate().skip(first) {
        let room = area.right().saturating_sub(x);
        let style = if i == now { theme.title(true).add_modifier(Modifier::UNDERLINED) } else { theme.dim() };
        put(buf, x, area.y, room, name, style);
        app.touch(Rect { x, y: area.y, width: (name.width() as u16).min(room), height: 1 }, Hit::Group(i));
        x += (name.width() as u16 + 2).min(room);
    }
}

/// Una lista en la que se elige: cada fila, con un texto a la izquierda y otro a la derecha.
pub fn list<'a>(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    (selected, offset, rows): (usize, &Cell<usize>, usize),
    row: impl Fn(usize) -> (Cow<'a, str>, Cow<'a, str>),
) {
    let first = scroll(offset, selected, area.height as usize, rows);
    for (y, i) in (area.y..area.bottom()).zip(first..rows) {
        let style = row_style(&app.config.theme, i == selected, true, false);
        let line = Rect { y, height: 1, ..area };
        fill(line, buf, style);
        app.touch(line, Hit::Item(i));
        let (left, right) = row(i);
        // El de la derecha cede el sitio: puede ser un degradado largo.
        let room = area.width.saturating_sub(3);
        let width = (right.width() as u16).min(room.saturating_sub(left.width() as u16 + 1).max(room / 3));
        put(buf, area.x + 1, y, room - width, &left, style);
        put(buf, area.right().saturating_sub(1 + width), y, width, &right, style);
    }
}

/// Un cuadro con un texto y, si `writes`, sitio para escribir debajo. Devuelve ese sitio.
#[expect(clippy::too_many_arguments)]
fn text(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    width: u16,
    title: &str,
    text: &str,
    hint: &str,
    writes: bool,
) -> Rect {
    let width = width.min(area.width.saturating_sub(2));
    let inside = width.saturating_sub(2) as usize;
    let lines = wrap(text, inside).count() as u16;
    let inner = popup(area, buf, app, (width, lines + if writes { 2 } else { 0 }), title, hint);
    for (y, line) in (inner.y..inner.bottom()).zip(wrap(text, inside)) {
        put(buf, inner.x + 1, y, inner.width - 2, line, app.config.theme.text());
    }
    Rect { x: inner.x + 1, y: inner.bottom() - 1, width: inner.width - 2, height: 1 }
}

/// El sitio de un cuadro con `width`×`height` celdas dentro.
fn centered(area: Rect, (width, height): (u16, u16)) -> Rect {
    let (width, height) = (area.width.min(width + 2), area.height.min(height + 2));
    Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height) / 2, width, height }
}

/// Con un cuadro abierto, solo se puede pulsar lo suyo; fuera, se cierra.
pub fn modal(app: &App, screen: Rect, dialog: Rect) {
    app.hits.borrow_mut().clear();
    app.touch(screen, Hit::Close);
    app.touch(dialog, Hit::Nothing);
}

/// Lo que dice el borde de un cuadro, como `Esc: cerrar`, también se puede pulsar.
pub fn touch_hint(app: &App, area: Rect, hint: &str) {
    let action = |key: &str| {
        let own = Action::ALL.iter().map(|(action, ..)| *action).find(|action| app.config.keys.label(*action) == key);
        own.or(match key {
            "Enter" => Some(Action::Select),
            "Esc" => Some(Action::Back),
            "Tab" => Some(Action::SwitchPanel),
            _ => None,
        })
    };
    let mut x = area.x;
    for part in hint.split(" · ") {
        let width = part.width() as u16;
        if let Some(action) = part.split_once(": ").and_then(|(key, _)| action(key)) {
            app.touch(Rect { x, width, ..area }.intersection(area), Hit::Do(action));
        }
        x += width + 3;
    }
}

/// Un cuadro centrado para `width`×`height` celdas de contenido, si caben, que no deja pulsar lo de detrás.
/// Devuelve el interior.
pub fn popup(area: Rect, buf: &mut Buffer, app: &App, size: (u16, u16), title: &str, hint: &str) -> Rect {
    modal(app, buf.area, centered(area, size));
    boxed(area, buf, app, size, title, hint)
}

/// El mismo cuadro, que deja pulsar lo demás.
pub fn boxed(area: Rect, buf: &mut Buffer, app: &App, size: (u16, u16), title: &str, hint: &str) -> Rect {
    let theme = &app.config.theme;
    let right = area.right();
    let area = centered(area, size);
    app.dialog_area.set(area);
    Clear.render(area, buf);
    buf.set_style(area, Style::new().bg(theme.background));
    // Sin bordes se confundiría con lo que tiene detrás.
    let borders = &app.config.layout.borders;
    let borders = if borders.name == "none" { border::ROUNDED } else { borders.set() };
    let inner = framed(area, buf, app, &app.config.theme, borders, true);
    put(buf, area.x + 2, area.y, area.width - 4, &format!(" {title} "), theme.title(true));
    // Un aviso puede ser más largo que el cuadro.
    let (hint, width) = match &app.notice {
        Some(notice) => (notice.as_str(), right - area.x - 4),
        None => (hint, area.width - 4),
    };
    if !hint.is_empty() {
        let y = area.bottom() - 1;
        put(buf, area.x + 2, y, width, &format!(" {hint} "), theme.notice);
        if app.notice.is_none() {
            touch_hint(app, Rect { x: area.x + 3, y, width: width.saturating_sub(2), height: 1 }, hint);
        }
    }
    inner
}

/// La lista sale de las teclas configuradas, no de un texto fijo.
fn help(area: Rect, buf: &mut Buffer, app: &App, offset: &Cell<usize>) {
    let theme = &app.config.theme;
    let keys = &app.config.keys;
    let rows = Action::ALL.len() + keys.orders().len();
    let close = format!("{}: cambiar las teclas · {}: cerrar", keys.label(Action::Select), keys.label(Action::Back));
    let hint = if area.height < rows as u16 + 2 { format!("↑↓: ver más · {close}") } else { close };
    let inner = popup(area, buf, app, (62, rows as u16), "Ayuda", &hint);
    offset.set(offset.get().min(rows.saturating_sub(inner.height as usize)));
    let orders = keys.orders().iter().map(|(key, order)| (key.label(), &**order));
    let all = Action::ALL.iter().map(|(action, _, text)| (keys.label(*action), *text)).chain(orders);
    for (y, (key, text)) in (inner.y..inner.bottom()).zip(all.skip(offset.get())) {
        put(buf, inner.x + 1, y, 14, &key, theme.accent());
        put(buf, inner.x + 16, y, inner.width.saturating_sub(16), text, theme.text());
    }
}
