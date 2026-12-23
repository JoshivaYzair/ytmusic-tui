use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::app::App;
use crate::config::Visualizer;
use crate::layout::Bars;

/// De una celda vacía a una llena, por octavos.
const LEVELS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// Barras que caben en `width` celdas.
pub fn room(width: u16, bars: &Visualizer) -> usize {
    usize::from((width + bars.bar_gap) / (bars.bar_width + bars.bar_gap))
}

pub fn draw(area: Rect, buf: &mut Buffer, app: &App) {
    let bars = &app.config.visualizer;
    let step = bars.bar_width + bars.bar_gap;
    let count = room(area.width, bars);
    let left = area.x + (area.width - (count as u16 * step).saturating_sub(bars.bar_gap)) / 2;
    // En espejo, cada mitad mide la mitad.
    let mirror = bars.style == Bars::Mirror;
    let rows = if mirror { area.height / 2 } else { area.height };
    let base = area.y + if mirror { rows } else { area.height };
    // En silencio, y antes del primer fotograma, queda una línea.
    let heights = app.spectrum.iter().flat_map(|s| s.heights()).chain(std::iter::repeat(0.0));
    for (i, height) in heights.take(count).enumerate() {
        let eighths = ((height * f32::from(rows * 8)).round() as usize).max(1);
        let x = left + i as u16 * step;
        for row in 0..rows {
            let level = eighths.saturating_sub(usize::from(row) * 8).min(8);
            if level == 0 {
                break;
            }
            let last = eighths <= usize::from(row + 1) * 8;
            let symbol = match bars.style {
                Bars::Leds => "▄",
                Bars::Line if !last => continue,
                _ => LEVELS[level],
            };
            let style = app.config.theme.visualizer.at(f32::from(row) / f32::from(rows.max(2) - 1));
            for x in x..x + bars.bar_width {
                buf[(x, base - 1 - row)].set_symbol(symbol).set_style(style);
                if mirror {
                    // No hay símbolos que se llenen desde arriba: se dibuja lo que falta, al revés.
                    let cell = &mut buf[(x, base + row)];
                    let style = style.bg(cell.bg).add_modifier(Modifier::REVERSED);
                    cell.set_symbol(LEVELS[8 - level]).set_style(style);
                }
            }
        }
    }
}
