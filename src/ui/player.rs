use std::borrow::Cow;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthStr;

use super::glow::Look;
use super::{Hit, fill, loading, put, volume};
use crate::app::App;
use crate::design::{Align, Ink, Skin};
use crate::keys::Action;
use crate::model::clock;
use crate::shades::mix;
use crate::theme::Theme;

/// El símbolo y el nombre de lo que está haciendo el reproductor.
pub fn state(app: &App) -> (&str, &'static str) {
    let player = &app.player;
    let symbols = &app.config.symbols;
    if player.track().is_none() {
        (&*symbols.stopped, "Detenido")
    } else if player.error.is_some() {
        (&*symbols.failed, "No suena")
    } else if player.is_paused() {
        (&*symbols.paused, "En pausa")
    } else if player.is_playing() {
        (&*symbols.playing, "Reproduciendo")
    } else {
        (loading(app), "Cargando")
    }
}

/// El reproductor en un cuadro.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, now: Instant, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    let player = &app.player;
    let (icon, state) = state(app);
    let shuffle = if player.queue.is_shuffled() { "sí" } else { "no" };
    let repeat = player.repeat.label();
    let mut title = format!("{icon} {state} │ Shuffle: {shuffle} │ Repeat: {repeat}");
    // El volumen va en el mismo borde, a la derecha, si cabe.
    let meter = volume::width(app) + 2;
    let fits = |title: &str| title.width() as u16 + 5 + meter <= area.width;
    if !fits(&title) {
        title = format!("{icon} {state} │ S:{shuffle} R:{repeat}");
    }
    let drawn = fits(&title);
    if !drawn {
        title.push_str(&format!(" V:{}%", player.volume));
    }
    let inner = skin.panel(area, buf, app, &title, player.is_playing());
    // Lo que dice el borde también se puede pulsar, si es lo de siempre y está donde siempre.
    let as_usual = skin.title(&title) == title && skin.title_align == Align::Left;
    let mut x = area.x + if skin.is_bare() { 1 } else { 2 };
    let actions = [Action::PlayPause, Action::Shuffle, Action::Repeat].into_iter().filter(|_| as_usual);
    for (part, action) in title.split(['│']).zip(actions) {
        let width = part.width() as u16;
        app.touch(Rect { x, y: area.y, width, height: 1 }.intersection(area), Hit::Do(action));
        x += width + 1;
    }
    // A la derecha va el volumen, salvo que ahí esté el título.
    if drawn && skin.title_align == Align::Left && !skin.title(&title).is_empty() {
        let at = Rect { x: area.right() - meter - 1, width: meter, height: 1, ..area };
        fill(at, buf, theme.text().bg(skin.ground(app)));
        let line = volume::draw(buf, (app, theme), (at.x + 1, at.y));
        app.touch(line, Hit::Volume);
    }
    let (x, width) = (inner.x + 1, inner.width.saturating_sub(2));
    // En un sitio más alto, en medio.
    let inner = Rect { y: inner.y + inner.height.saturating_sub(3) / 2, ..inner };

    let Some(track) = player.track() else {
        put(buf, x, inner.y, width, "Nada en reproducción", theme.dim());
        return;
    };
    let title = format!("{}{}", heart(app), track.title);
    put(buf, x, inner.y, width, &sliding(app, &title, width), theme.title(true));
    let by = match &player.error {
        Some(why) => why.clone(),
        None if track.album.is_empty() => track.artist.to_string(),
        None => format!("{} · {}", track.artist, track.album),
    };
    put(buf, x, inner.y + 1, width, &by, theme.text());
    if inner.height > 2 {
        progress(buf, (app, theme), now, (x, inner.y + 2, width));
    }
}

/// El reproductor en una línea: la canción a la izquierda y la barra a la derecha.
pub fn line(area: Rect, buf: &mut Buffer, app: &App, now: Instant, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    // Sin pedirlo, no lleva marco.
    let area = skin.or_bare().panel(area, buf, app, "", app.player.is_playing());
    if area.is_empty() {
        return;
    }
    let (x, y, width) = (area.x + 1, area.y + (area.height - 1) / 2, area.width.saturating_sub(2));
    let (icon, _) = state(app);
    put(buf, x, y, 2, icon, theme.accent());
    app.touch(Rect { x, y, width: 2, height: 1 }, Hit::Do(Action::PlayPause));
    let used = icon.width() as u16 + 1;
    let (x, width) = (x + used, width - used);
    let Some(track) = app.player.track() else {
        put(buf, x, y, width, "Nada en reproducción", theme.dim());
        return;
    };
    let bar = (width / 2).min(60);
    let text = width - bar - 2;
    if let Some(why) = &app.player.error {
        put(buf, x, y, width, &format!("{}: {why}", track.title), theme.text());
        return;
    }
    let title = format!("{}{}", heart(app), track.title);
    let shown = sliding(app, &title, text);
    let used = (shown.width() as u16).min(text);
    put(buf, x, y, text, &shown, theme.title(true));
    // Un trozo de artista de menos de unas letras no dice nada.
    if text - used > 6 {
        put(buf, x + used, y, text - used, &format!(" · {}", track.artist), theme.dim());
    }
    progress(buf, (app, theme), now, (x + text + 2, y, bar));
}

pub fn heart(app: &App) -> String {
    let like = &app.config.symbols.like;
    let liked = app.player.track().is_some_and(|track| app.library.is_liked(&track.id));
    if liked && !like.is_empty() { format!("{like} ") } else { String::new() }
}

/// Un título que no cabe se desplaza mientras suena, con un descanso al principio.
pub fn sliding<'a>(app: &App, text: &'a str, width: u16) -> Cow<'a, str> {
    const GAP: &str = "   ·   ";
    const REST: usize = 8;
    let animations = &app.config.animations;
    let moves = animations.enabled && animations.titles && app.player.is_playing();
    if !moves || text.width() <= width as usize {
        return text.into();
    }
    let letters = text.chars().count() + GAP.chars().count();
    let steps = app.step_of(app.song_time(), animations.titles_speed as f32);
    let skip = (steps % (letters + REST)).saturating_sub(REST);
    let mut left = width as usize;
    let around = text.chars().chain(GAP.chars()).cycle().skip(skip);
    let fits = |c: &char| {
        let size = unicode_width::UnicodeWidthChar::width(*c).unwrap_or(0);
        let fits = size <= left;
        left -= if fits { size } else { 0 };
        fits
    };
    around.take_while(fits).collect::<String>().into()
}

/// El tiempo, la barra y la duración.
fn progress(buf: &mut Buffer, (app, theme): (&App, &Theme), now: Instant, (x, y, width): (u16, u16, u16)) {
    let at = app.player.position(now);
    let length = app.player.length();
    let (elapsed, total) = (clock(at), length.map_or("?:??".into(), clock));
    // Con el ancho del total, la barra no se mueve cuando el tiempo gana una cifra.
    let side = total.len().max(elapsed.len()) as u16;
    put(buf, x + side - elapsed.len() as u16, y, side, &elapsed, theme.text());
    put(buf, x + width - total.len() as u16, y, side, &total, theme.dim());
    let done = length.map_or(0.0, |d| at.as_secs_f32() / d.as_secs_f32().max(f32::MIN_POSITIVE));
    let place = Rect { x: x + side + 1, y, width: width.saturating_sub(2 * side + 2), height: 1 };
    bar(place, buf, (app, theme), app.bar.go(done, 0.01, app), None);
    app.touch(place, Hit::Progress);
}

/// La barra, con `done` de 0 a 1, en el color del tema o en otro.
pub fn bar(area: Rect, buf: &mut Buffer, (app, theme): (&App, &Theme), done: f32, ink: Option<Ink>) {
    /// Los pasos con los que se enciende cada celda.
    const STEPS: f32 = 12.0;
    let symbols = &app.config.symbols;
    let exact = done.clamp(0.0, 1.0) * f32::from(area.width);
    let done = exact as u16;
    let head = done.min(area.width.saturating_sub(1));
    let soft = app.is_smooth() && symbols.progress_head.is_empty();
    if soft
        && app.player.is_playing()
        && let Some(length) = app.player.length()
    {
        let steps = f32::from(area.width) * STEPS;
        app.flows(length.div_f32(steps.max(1.0)).mul_f32(1.0 - (exact * STEPS).fract()));
    }
    for i in 0..area.width {
        let color = || match ink {
            Some(ink) => ink.style(theme),
            None => theme.progress.at(f32::from(i) / f32::from(area.width.max(2) - 1)),
        };
        // La celda por la que va se enciende poco a poco.
        let part = (exact.fract() * STEPS).floor() / STEPS;
        let between = || {
            let ink = |style| Look::new(style, theme.background).colors(&app.shades).map(|[ink, _]| ink);
            Some(mix(ink(theme.progress_rest)?, ink(color())?, part))
        };
        let (symbol, style) = if i == done
            && part > 0.0
            && soft
            && let Some(ink) = between()
        {
            (&symbols.progress, color().remove_modifier(Modifier::DIM).fg(ink))
        } else if i == head && !symbols.progress_head.is_empty() {
            (&symbols.progress_head, color())
        } else if i < done {
            (&symbols.progress, color())
        } else {
            (&symbols.progress_rest, theme.progress_rest)
        };
        buf[(area.x + i, area.y)].set_symbol(symbol).set_style(style);
    }
}
