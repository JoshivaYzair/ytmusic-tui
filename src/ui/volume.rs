//! El volumen dibujado: cuántas líneas se encienden dice cuánto hay.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::dialog::boxed;
use super::put;
use crate::app::App;
use crate::layout::Meter;
use crate::theme::Theme;

/// Una celda, cada vez más llena: hacia arriba y hacia la derecha.
const UP: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
const ACROSS: [&str; 8] = ["░", "▏", "▎", "▍", "▌", "▋", "▊", "▉"];
/// Lo que mide en grande.
const LARGE: (u16, u16) = (30, 4);

/// Lo que ocupa en una línea, con su número.
pub fn width(app: &App) -> u16 {
    let options = &app.config.volume;
    match options.style {
        Meter::Text => 9,
        style => options.width + if style == Meter::Ascii { 2 } else { 0 } + if options.percent { 5 } else { 0 },
    }
}

/// Lo dibuja en una línea desde (`x`, `y`). Devuelve dónde se puede pulsar: las celdas que se encienden.
pub fn draw(buf: &mut Buffer, (app, theme): (&App, &Theme), (x, y): (u16, u16)) -> Rect {
    let (options, volume) = (&app.config.volume, app.player.volume);
    let color = theme.volume.at(f32::from(volume) / 100.0);
    if options.style == Meter::Text {
        put(buf, x, y, 9, &format!("Vol: {volume}%"), color);
        return Rect::ZERO;
    }
    let mut at = x;
    let ascii = options.style == Meter::Ascii;
    if ascii {
        put(buf, x, y, 1, "[", theme.dim());
        put(buf, x + 1 + options.width, y, 1, "]", theme.dim());
        at += 1;
    }
    line(buf, app, (at, y), options.width);
    if options.percent {
        put(buf, at + options.width + u16::from(ascii), y, 5, &format!("{:>5}", format!("{volume}%")), color);
    }
    Rect { x: at, y, width: options.width, height: 1 }
}

/// Las celdas encendidas y las que faltan.
fn line(buf: &mut Buffer, app: &App, (x, y): (u16, u16), width: u16) {
    let (theme, options) = (&app.config.theme, &app.config.volume);
    let full = f32::from(app.player.volume) / 100.0 * f32::from(width);
    // Con algo de volumen, algo se ve.
    let on = if app.player.volume == 0 { 0 } else { (full.round() as u16).max(1) };
    let own = |text: &str, i: u16| {
        let count = text.chars().count();
        text.chars().nth(usize::from(i) * count / usize::from(width)).map(String::from)
    };
    for i in 0..width {
        let lit = i < on;
        let (mut filled, mut empty) = match options.style {
            Meter::Stairs | Meter::Text => {
                let step = UP[1 + usize::from(i) * 8 / usize::from(width)];
                (step, step)
            }
            Meter::Bars => ("┃", "╎"),
            Meter::Blocks => ("█", "░"),
            Meter::Slider => (if i + 1 == on { "●" } else { "━" }, "─"),
            Meter::Dots => ("●", "○"),
            Meter::Ascii => ("#", "-"),
        };
        let mut lit = lit;
        if options.style == Meter::Blocks {
            // La última se llena por partes.
            let part = ((full - f32::from(i)).clamp(0.0, 1.0) * 8.0) as usize;
            lit = part > 0;
            filled = ACROSS.get(part).unwrap_or(&"█");
        }
        let (mine, other) = (own(&options.filled, i), own(&options.empty, i));
        filled = mine.as_deref().unwrap_or(filled);
        empty = other.as_deref().unwrap_or(empty);
        let style = if lit { tint(app, i, width) } else { theme.progress_rest };
        buf[(x + i, y)].set_symbol(if lit { filled } else { empty }).set_style(style);
    }
}

fn tint(app: &App, i: u16, width: u16) -> Style {
    app.config.theme.volume.at(f32::from(i) / f32::from(width.max(2) - 1))
}

/// En grande, un momento después de cambiarlo, encima de `area`.
pub fn large(area: Rect, buf: &mut Buffer, app: &App) {
    let volume = app.player.volume;
    let (width, height) = LARGE;
    if area.width < width + 6 || area.height < height + 3 {
        return;
    }
    let stairs = app.config.volume.style == Meter::Stairs && app.config.volume.filled.is_empty();
    let rows = if stairs { height } else { 1 };
    // Pegado abajo, para no tapar lo que se está leyendo.
    let place = Rect { y: area.bottom() - rows - 3, height: rows + 2, ..area };
    let title = if volume == 0 { "Silencio".into() } else { format!("Volumen {volume}%") };
    let inner = boxed(place, buf, app, (width + 2, rows), &title, "");
    // No es un cuadro de los que se abren y se cierran.
    app.dialog_area.set(Rect::ZERO);
    let x = inner.x + 1;
    if !stairs {
        line(buf, app, (x, inner.y), width);
        return;
    }
    let on = (u32::from(volume) * u32::from(width)).div_ceil(100) as u16;
    // Cada barra ocupa una celda y deja libre la siguiente.
    for i in (0..width).step_by(2) {
        let tall = (usize::from(i) + 2) * usize::from(rows) * 8 / usize::from(width);
        let style = if i < on { tint(app, i, width) } else { app.config.theme.progress_rest };
        for row in 0..rows {
            let level = tall.saturating_sub(usize::from(row) * 8).min(8);
            if level > 0 {
                buf[(x + i, inner.bottom() - 1 - row)].set_symbol(UP[level]).set_style(style);
            }
        }
    }
}
