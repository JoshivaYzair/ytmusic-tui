use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use super::{panel, put};
use crate::app::App;
use crate::model::clock;
use crate::player::Repeat;

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, now: Instant) {
    let theme = &app.config.theme;
    let player = &app.player;
    let state = if player.track().is_none() {
        "■ Detenido"
    } else if player.error.is_some() {
        "✖ No suena"
    } else if player.is_paused() {
        "‖ En pausa"
    } else if player.is_playing() {
        "▶ Reproduciendo"
    } else {
        "… Cargando"
    };
    let shuffle = if player.queue.is_shuffled() { "sí" } else { "no" };
    let repeat = match player.repeat {
        Repeat::Off => "no",
        Repeat::All => "todo",
        Repeat::One => "una",
    };
    let mut title = format!("{state} │ Shuffle: {shuffle} │ Repeat: {repeat} │ Vol: {}%", player.volume);
    if area.width < 66 {
        title = format!("{state} │ S:{shuffle} R:{repeat} V:{}%", player.volume);
    }
    let inner = panel(area, buf, theme, &title, player.is_playing());
    let (x, width) = (inner.x + 1, inner.width - 2);

    let dim = Style::new().fg(theme.dim);
    let Some(track) = player.track() else {
        put(buf, x, inner.y, width, "Nada en reproducción", dim);
        return;
    };
    let heart = if app.is_liked(track) { "♥ " } else { "" };
    let bold = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
    put(buf, x, inner.y, width, &format!("{heart}{}", track.title), bold);
    let by = match &player.error {
        Some(why) => why.clone(),
        None if track.album.is_empty() => track.artist.to_string(),
        None => format!("{} · {}", track.artist, track.album),
    };
    put(buf, x, inner.y + 1, width, &by, Style::new().fg(theme.text));

    let at = player.position(now);
    let length = player.length();
    let (elapsed, total) = (clock(at), length.map_or("?:??".into(), clock));
    // Con el ancho del total, la barra no se mueve cuando el tiempo gana una cifra.
    let side = total.len().max(elapsed.len()) as u16;
    let y = inner.y + 2;
    put(buf, x + side - elapsed.len() as u16, y, side, &elapsed, Style::new().fg(theme.text));
    put(buf, x + width - total.len() as u16, y, side, &total, dim);
    let bar = width.saturating_sub(2 * side + 2);
    let done = length.map_or(0.0, |d| at.as_secs_f64() / d.as_secs_f64().max(f64::MIN_POSITIVE));
    let done = (done * f64::from(bar)) as u16;
    for i in 0..bar {
        let (symbol, color) = if i < done { ("━", theme.accent) } else { ("─", theme.dim) };
        buf[(x + side + 1 + i, y)].set_symbol(symbol).set_fg(color);
    }
}
