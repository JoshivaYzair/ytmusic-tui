//! La letra de lo que suena: la línea por la que va, resaltada y siempre a la vista.

use std::ops::Range;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::content::wrap;
use super::dialog::boxed;
use super::{Hit, cover_in, loading, put, scene};
use crate::app::{App, Verses, shift};
use crate::design::{Align, Skin};
use crate::keys::Action;
use crate::layout::{Highlight, Mark, Shape};
use crate::lyrics::{Lyrics, together};
use crate::model::clock;
use crate::theme::Theme;

/// Lo que se reserva para la portada, en partes del ancho, y desde qué ancho cabe.
const COVER: u16 = 3;
const WITH_COVER: u16 = 72;
/// Con menos líneas a la vista, no se dejan huecos entre ellas.
const FEW: u16 = 5;

/// En grande, con la portada al lado si cabe.
pub fn large(area: Rect, buf: &mut Buffer, app: &App, now: Instant) {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    let what = match app.verses() {
        Verses::Here(Lyrics::Timed { .. }) => format!("↑↓ y {}: ir a una línea · ", key(Action::Select)),
        Verses::Here(Lyrics::Plain(_)) => "↑↓: moverla · ".into(),
        _ => String::new(),
    };
    let hint = format!("{what}{}: cerrar", key(Action::Lyrics));
    // El reproductor sigue a la vista, y se puede pulsar.
    app.touch(area, Hit::Close);
    let size = (area.width.saturating_sub(2), area.height.saturating_sub(2));
    let title =
        if app.by_word() == Some(false) { "Letra · LRCLIB · palabras aproximadas" } else { "Letra · LRCLIB" };
    let inner = boxed(area, buf, app, size, title, &hint);
    // Un poco de aire arriba y a los lados.
    let air = u16::from(inner.height > 8);
    let mut room =
        Rect { x: inner.x + 1, y: inner.y + air, width: inner.width.saturating_sub(2), height: inner.height - air };
    let track = app.player.track().filter(|_| app.config.lyrics.cover && inner.width >= WITH_COVER);
    if let Some(track) = track {
        // Debajo de la portada, el título y el artista.
        let left = Rect { width: inner.width / COVER, height: inner.height.saturating_sub(4), ..room };
        let (width, height) = app.cover_size(track, (left.width, left.height));
        let y = inner.y + (inner.height - height).saturating_sub(4) / 2;
        let place = cover_in(Rect { y, width: left.width, height, ..left }, buf, app, scene::ground(app));
        let mut y = place.bottom() + 1;
        for (text, most, style) in [(&track.title, 2, theme.title(true)), (&track.artist, 1, theme.dim())] {
            for line in wrap(text, left.width.into()).take(most).filter(|_| width > 0) {
                if y < inner.bottom() {
                    let before = Align::Center.before(left.width.saturating_sub(line.width() as u16));
                    put(buf, left.x + before, y, left.width - before, line, style);
                    y += 1;
                }
            }
        }
        room.x += left.width + 2;
        room.width -= left.width + 2;
    }
    verses(room, buf, app, now, (app.config.lyrics.align, theme), true);
}

/// Las filas que ocupa como sección, si no se ve entera.
pub fn rows(skin: &Skin) -> u16 {
    if skin.shape() == Some(Shape::Pair) { 2 } else { 1 }
}

/// Como una sección más de la pantalla: entera, o solo la línea que suena y, si se quiere, la siguiente.
pub fn piece(area: Rect, buf: &mut Buffer, app: &App, now: Instant, skin: &Skin) {
    let inner = skin.panel(area, buf, app, "Letra", false);
    let theme = skin.theme(&app.config.theme);
    let room = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
    if room.is_empty() {
        return;
    }
    let whole = skin.shape() == Some(Shape::All);
    let align = skin.align.unwrap_or(if whole { app.config.lyrics.align } else { Align::Center });
    if whole {
        return verses(room, buf, app, now, (align, theme), false);
    }
    app.touch(area, Hit::Do(Action::Lyrics));
    let rows = rows(skin);
    let top = room.y + room.height.saturating_sub(rows) / 2;
    for (y, after) in (top..room.bottom().min(top + rows)).zip([false, true]) {
        let line = Rect { y, height: 1, ..room };
        if after {
            write(line, buf, one(app, now, true), align, |_, _| theme.lyrics_next);
        } else if !follow(line, buf, app, now, (align, theme), None) {
            write(line, buf, one(app, now, false), align, |part, _| theme.lyrics(part));
        }
    }
}

/// La línea que suena, o por qué no hay ninguna, para el reproductor. `after`, la que viene detrás.
pub fn one(app: &App, now: Instant, after: bool) -> &str {
    app.karaoke.seen.set(true);
    let silence = &*app.config.lyrics.silence;
    match app.verses() {
        Verses::Here(Lyrics::Timed { lines, .. }) => {
            let same = app.verse(now).map(|at| together(lines, at));
            let at = same.map(|same| if after { same.end } else { same.start }).or(after.then_some(0));
            at.and_then(|at| lines.get(at)).map_or("", |line| if line.text.is_empty() { silence } else { &line.text })
        }
        _ if after => "",
        Verses::Silence => "",
        Verses::Searching => loading(app),
        Verses::Failed(_) => "No se ha podido pedir la letra",
        Verses::Here(Lyrics::Instrumental) => "Instrumental",
        Verses::Here(Lyrics::Missing) => "Sin letra",
        Verses::Here(Lyrics::Plain(_)) => "Letra sin tiempos",
    }
}

/// Escribe en una fila la línea que suena, con su palabra resaltada en `ink` o con el color del tema. De una que no
/// cabe, el trozo por el que va. Devuelve si lo ha hecho: si no se sigue por palabras, no.
pub fn follow(
    area: Rect,
    buf: &mut Buffer,
    app: &App,
    now: Instant,
    (align, theme): (Align, &Theme),
    ink: Option<Style>,
) -> bool {
    let (Verses::Here(Lyrics::Timed { lines, .. }), true) = (app.verses(), app.by_word().is_some()) else {
        return false;
    };
    let Some(line) = app.verse(now).map(|at| &lines[together(lines, at).start]) else { return false };
    if line.words.is_empty() || area.is_empty() {
        return false;
    }
    app.karaoke.seen.set(true);
    let sung = app.sung(line, now);
    // En la palabra que se canta, no al principio de lo que ya se ha cantado.
    let word = sung.end.saturating_sub(1);
    let mut pieces = wrap(&line.text, area.width.into()).map(|piece| (start_of(piece, &line.text), piece));
    let Some((from, piece)) = pieces.find(|(from, piece)| word < from + piece.len()) else { return false };
    write(area, buf, piece, align, |part, byte| {
        if sung.contains(&(from + byte)) {
            marked(app, &sung, ink.unwrap_or(theme.lyrics(part)))
        } else {
            theme.lyrics_waiting()
        }
    });
    true
}

/// Lo que se canta, con la marca de una palabra si no es la línea entera.
fn marked(app: &App, sung: &Range<usize>, style: Style) -> Style {
    let options = &app.config.lyrics;
    let is_word = options.highlight == Highlight::Word && sung.end < usize::MAX;
    match options.mark {
        Mark::Underline if is_word => style.add_modifier(Modifier::UNDERLINED),
        Mark::Block if is_word => style.add_modifier(Modifier::REVERSED),
        _ => style,
    }
}

/// El byte de `text` en el que empieza uno de sus trozos.
fn start_of(piece: &str, text: &str) -> usize {
    piece.as_ptr() as usize - text.as_ptr() as usize
}

/// Todas las líneas que caben. `large`, en el cuadro grande.
fn verses(area: Rect, buf: &mut Buffer, app: &App, now: Instant, (align, theme): (Align, &Theme), large: bool) {
    if area.is_empty() {
        return;
    }
    app.karaoke.seen.set(true);
    app.touch(area, Hit::Lyrics);
    let say = |buf: &mut Buffer, all: &[String]| {
        let lines: Vec<&str> = all.iter().flat_map(|text| wrap(text, area.width.into())).collect();
        let top = area.y + area.height.saturating_sub(lines.len() as u16) / 2;
        for (y, line) in (top..area.bottom()).zip(lines) {
            write(Rect { y, height: 1, ..area }, buf, line, align, |_, _| theme.dim());
        }
    };
    let key = |action| app.config.keys.label(action);
    match app.verses() {
        Verses::Silence => say(buf, &["Nada en reproducción".into()]),
        Verses::Searching => say(buf, &[format!("{} Buscando la letra…", loading(app))]),
        Verses::Failed(why) => {
            let again = if large { key(Action::Select) } else { "Con un clic".into() };
            say(buf, &[format!("No se ha podido pedir: {why}."), format!("{again}: volver a probar")]);
        }
        Verses::Here(Lyrics::Instrumental) => say(buf, &["Es instrumental".into()]),
        Verses::Here(Lyrics::Missing) => say(buf, &["LRCLIB no tiene la letra de esta canción".into()]),
        Verses::Here(Lyrics::Plain(lines)) => {
            // Que no siga a la canción no es un fallo: se dice.
            let (note, area) = split(area);
            write(note, buf, "Sin tiempos: esta no puede seguir a la canción", align, |_, _| theme.notice);
            let width = usize::from(area.width);
            let rows = lines.iter().flat_map(|line| wrap(line, width).chain(line.is_empty().then_some("")));
            let rows: Vec<&str> = rows.collect();
            let offset = &app.karaoke.offset;
            offset.set(offset.get().min(rows.len().saturating_sub(area.height.into())));
            for (y, row) in (area.y..area.bottom()).zip(&rows[offset.get()..]) {
                write(Rect { y, height: 1, ..area }, buf, row, align, |_, _| theme.text());
            }
        }
        Verses::Here(Lyrics::Timed { lines, other, .. }) => {
            let mut area = area;
            let moved = app.own_ahead();
            if other.is_some() || moved != 0 {
                let (note, rest) = split(area);
                let keys = format!("«{}» y «{}»", key(Action::LyricsLater), key(Action::LyricsSooner));
                let text = match other {
                    _ if moved != 0 => format!("La letra va {} ({keys})", shift(moved)),
                    Some(length) => format!("Tiempos de otra versión, de {}: se ajusta con {keys}", clock(*length)),
                    None => String::new(),
                };
                write(note, buf, &text, align, |_, _| theme.notice);
                area = rest;
            }
            let same = |line| together(lines, line);
            let (time, now, chosen) = (now, app.verse(now).map(same), app.chosen_verse(now).map(same));
            let silence = &*app.config.lyrics.silence;
            let text = |i: usize| if lines[i].text.is_empty() { silence } else { &lines[i].text };
            let width = usize::from(area.width);
            let gap = app.config.lyrics.gap;
            let gap = if area.height < FEW * (gap + 1) { 0 } else { usize::from(gap) };
            // Casi todas ocupan una fila, y se sabe sin partirlas. Entre las que van a la vez no hay hueco.
            let rows = |i: usize| if text(i).len() <= width { 1 } else { wrap(text(i), width).count() };
            let last = |i: usize| lines.get(i + 1).is_none_or(|next| next.at != lines[i].at);
            let tall = |i: usize| rows(i) + if last(i) { gap } else { 0 };
            // La que suena, o la que se está eligiendo, en medio; al principio y al final no sobra sitio.
            let at = chosen.clone().or(now.clone()).unwrap_or(0..1);
            let above: usize = (0..at.start).map(tall).sum();
            let here: usize = at.clone().map(rows).sum();
            let total = above + (at.start..lines.len()).map(tall).sum::<usize>() - gap;
            let height = usize::from(area.height);
            let middle = (above + here / 2).saturating_sub((height - 1) / 2);
            // Pasa por las filas de en medio, no salta de una línea a la siguiente.
            let first = middle.min(total.saturating_sub(height));
            let first = app.karaoke.scroll.go(first as f32, 0.5, app).round() as usize;
            let mut row = 0;
            for (i, verse) in lines.iter().enumerate() {
                let start = row;
                row += tall(i);
                if row <= first {
                    continue;
                }
                if start >= first + height {
                    break;
                }
                let is_now = now.as_ref().is_some_and(|now| now.contains(&i));
                let sung = if is_now { app.sung(verse, time) } else { 0..0 };
                let pieces =
                    wrap(text(i), width).enumerate().filter(|(n, _)| (first..first + height).contains(&(start + n)));
                for (n, line) in pieces {
                    let place = Rect { y: area.y + (start + n - first) as u16, height: 1, ..area };
                    let from = start_of(line, text(i));
                    write(place, buf, line, align, |part, byte| match i {
                        _ if chosen.as_ref().is_some_and(|chosen| chosen.contains(&i)) => theme.selected,
                        _ if sung.contains(&(from + byte)) => marked(app, &sung, theme.lyrics(part)),
                        _ if is_now => theme.lyrics_waiting(),
                        _ if now.as_ref().is_some_and(|now| i < now.start) => theme.lyrics_past,
                        _ => theme.lyrics_next,
                    });
                    app.touch(place, Hit::Verse(i));
                }
            }
        }
    }
}

/// La última fila, para una nota, y lo que queda encima. Entre las dos, un hueco.
fn split(area: Rect) -> (Rect, Rect) {
    let note = Rect { y: area.bottom() - 1, height: 1, ..area };
    (note, Rect { height: area.height.saturating_sub(2).max(1), ..area })
}

/// Una fila. El estilo de cada letra depende de por qué parte del ancho va, de 0 a 1, y de su byte.
fn write(area: Rect, buf: &mut Buffer, text: &str, align: Align, style: impl Fn(f32, usize) -> Style) {
    let used = (text.width() as u16).min(area.width);
    let x = area.x + align.before(area.width - used);
    put(buf, x, area.y, used, text, style(0.0, 0));
    let cells = text.char_indices().flat_map(|(byte, c)| std::iter::repeat_n(byte, c.width().unwrap_or(0)));
    for (i, byte) in (0..used).zip(cells) {
        buf[(x + i, area.y)].set_style(style(f32::from(i) / f32::from(used.max(2) - 1), byte));
    }
}
