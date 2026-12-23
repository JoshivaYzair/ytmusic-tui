use std::borrow::Cow;
use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::{fill, loading, panel, put, volume};
use crate::app::App;
use crate::layout::PlayerSize;
use crate::model::clock;

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, now: Instant) {
    let theme = &app.config.theme;
    let player = &app.player;
    let symbols = &app.config.symbols;
    let (icon, state) = if player.track().is_none() {
        (&*symbols.stopped, "Detenido")
    } else if player.error.is_some() {
        (&*symbols.failed, "No suena")
    } else if player.is_paused() {
        (&*symbols.paused, "En pausa")
    } else if player.is_playing() {
        (&*symbols.playing, "Reproduciendo")
    } else {
        (loading(app), "Cargando")
    };
    if app.config.layout.player == PlayerSize::Compact {
        return line(Rect { x: area.x + 1, width: area.width - 2, ..area }, buf, app, now, icon);
    }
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
    let inner = panel(area, buf, app, &title, player.is_playing());
    if drawn {
        let at = Rect { x: area.right() - meter - 1, width: meter, height: 1, ..area };
        fill(at, buf, theme.text());
        volume::draw(buf, app, (at.x + 1, at.y));
    }
    let (x, width) = (inner.x + 1, inner.width - 2);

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
    progress(buf, app, now, (x, inner.y + 2, width));
}

/// El reproductor en una línea: la canción a la izquierda y la barra a la derecha.
fn line(area: Rect, buf: &mut Buffer, app: &App, now: Instant, icon: &str) {
    let theme = &app.config.theme;
    let Rect { x, y, width, .. } = area;
    put(buf, x, y, 2, icon, theme.accent());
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
    progress(buf, app, now, (x + text + 2, y, bar));
}

fn heart(app: &App) -> String {
    let like = &app.config.symbols.like;
    let liked = app.player.track().is_some_and(|track| app.library.is_liked(&track.id));
    if liked && !like.is_empty() { format!("{like} ") } else { String::new() }
}

/// Un título que no cabe se desplaza mientras suena, con un descanso al principio.
fn sliding<'a>(app: &App, text: &'a str, width: u16) -> Cow<'a, str> {
    const GAP: &str = "   ·   ";
    const REST: usize = 8;
    let animations = &app.config.animations;
    let moves = animations.enabled && animations.titles && app.player.is_playing();
    if !moves || text.width() <= width as usize {
        return text.into();
    }
    app.lively.set(true);
    let letters = text.chars().count() + GAP.chars().count();
    // Cuatro letras por segundo se leen bien.
    let steps = app.song_frame() * 4 / app.config.animations.fps as usize;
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
fn progress(buf: &mut Buffer, app: &App, now: Instant, (x, y, width): (u16, u16, u16)) {
    let theme = &app.config.theme;
    let symbols = &app.config.symbols;
    let at = app.player.position(now);
    let length = app.player.length();
    let (elapsed, total) = (clock(at), length.map_or("?:??".into(), clock));
    // Con el ancho del total, la barra no se mueve cuando el tiempo gana una cifra.
    let side = total.len().max(elapsed.len()) as u16;
    put(buf, x + side - elapsed.len() as u16, y, side, &elapsed, theme.text());
    put(buf, x + width - total.len() as u16, y, side, &total, theme.dim());
    let bar = width.saturating_sub(2 * side + 2);
    let done = length.map_or(0.0, |d| at.as_secs_f64() / d.as_secs_f64().max(f64::MIN_POSITIVE));
    let done = (done * f64::from(bar)) as u16;
    let head = done.min(bar.saturating_sub(1));
    for i in 0..bar {
        let color = || theme.progress.at(f32::from(i) / f32::from(bar.max(2) - 1));
        let (symbol, style) = if i == head && !symbols.progress_head.is_empty() {
            (&symbols.progress_head, color())
        } else if i < done {
            (&symbols.progress, color())
        } else {
            (&symbols.progress_rest, theme.progress_rest)
        };
        buf[(x + side + 1 + i, y)].set_symbol(symbol).set_style(style);
    }
}
