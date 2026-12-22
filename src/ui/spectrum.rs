use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::app::App;

/// Cada barra ocupa dos celdas y deja una libre.
const BAR: u16 = 2;
const STEP: u16 = BAR + 1;
/// De una celda vacía a una llena.
const LEVELS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// Barras que caben en `width` celdas.
pub fn room(width: u16) -> usize {
    usize::from((width + STEP - BAR) / STEP)
}

pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let style = app.config.theme.accent();
    let count = room(area.width);
    let left = area.x + (area.width - (count as u16 * STEP).saturating_sub(STEP - BAR)) / 2;
    // En silencio, y antes del primer fotograma, queda una línea.
    let heights = app.spectrum.iter().flat_map(|s| s.heights()).chain(std::iter::repeat(0.0));
    for (i, height) in heights.take(count).enumerate() {
        let eighths = ((height * f32::from(area.height * 8)).round() as usize).max(1);
        let x = left + i as u16 * STEP;
        for (row, y) in area.rows().rev().map(|r| r.y).enumerate() {
            let level = eighths.saturating_sub(row * 8).min(8);
            if level == 0 {
                break;
            }
            for x in x..x + BAR {
                buf[(x, y)].set_symbol(LEVELS[level]).set_style(style);
            }
        }
    }
}
