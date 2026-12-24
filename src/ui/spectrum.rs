use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;

use crate::app::App;
use crate::art::Art;
use crate::config::Visualizer;
use crate::design::Skin;
use crate::layout::Bars;
use crate::spectrum::Spectrum;
use crate::theme::Theme;

/// De una celda vacía a una llena, por octavos.
const LEVELS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// Barras que caben en `width` celdas.
pub fn room(width: u16, bars: &Visualizer) -> usize {
    usize::from((width + bars.bar_gap) / (bars.bar_width + bars.bar_gap))
}

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, skin: &Skin) {
    let theme = skin.theme(&app.config.theme);
    let mut area = skin.panel(area, buf, app, "", false);
    if skin.is_bare() && skin.padding == 0 {
        // No se pegan al borde.
        area = Rect { x: area.x + 1, width: area.width.saturating_sub(2), ..area };
    }
    if area.is_empty() {
        return;
    }
    // En silencio, y antes del primer fotograma, queda una línea.
    let count = room(area.width, &app.config.visualizer);
    let mut heights = app.bars();
    heights.resize(count, 0.0);
    let own = app.config.visualizer.style.file().map(|file| app.art(file));
    match (own, app.config.visualizer.style.known()) {
        (Some(Some(art)), _) => {
            own_bars(art, area, buf, app, theme, &heights, app.spectrum.as_ref().map_or(0.0, Spectrum::time))
        }
        // Si el suyo no se puede usar, las de siempre.
        (_, known) => bars(known.unwrap_or(Bars::Bars), area, buf, app, theme, &heights),
    }
}

/// La columna en la que empieza cada barra.
fn columns(area: Rect, bars: &Visualizer) -> impl Iterator<Item = u16> {
    let step = bars.bar_width + bars.bar_gap;
    let count = room(area.width, bars) as u16;
    let left = area.x + (area.width - (count * step).saturating_sub(bars.bar_gap)) / 2;
    (0..count).map(move |i| left + i * step)
}

/// Las de la persona. `time` son los segundos que lleva sonando.
pub fn own_bars(art: &Art, area: Rect, buf: &mut Buffer, app: &App, theme: &Theme, heights: &[f32], time: f32) {
    let fps = art.fps.unwrap_or(app.config.animations.fps);
    let mut live = art.at((area.width, area.height), fps, app.moment(time, heights));
    for (i, left) in columns(area, &app.config.visualizer).enumerate() {
        live.go_to_bar(i);
        for x in left..left + app.config.visualizer.bar_width {
            for y in area.y..area.bottom() {
                if let Some(ink) = live.ink(x - area.x, y - area.y) {
                    let style = ink.color.unwrap_or_else(|| theme.visualizer.at(ink.tint));
                    buf[(x, y)].set_char(ink.symbol).set_style(style);
                }
            }
        }
    }
}

/// Unas de las que vienen incluidas.
pub fn bars(kind: Bars, area: Rect, buf: &mut Buffer, app: &App, theme: &Theme, heights: &[f32]) {
    // En espejo, cada mitad mide la mitad.
    let mirror = kind == Bars::Mirror;
    let rows = if mirror { area.height / 2 } else { area.height };
    let base = area.y + if mirror { rows } else { area.height };
    let width = app.config.visualizer.bar_width;
    for (x, height) in columns(area, &app.config.visualizer).zip(heights) {
        let eighths = ((height * f32::from(rows * 8)).round() as usize).max(1);
        for row in 0..rows {
            let level = eighths.saturating_sub(usize::from(row) * 8).min(8);
            if level == 0 {
                break;
            }
            let last = eighths <= usize::from(row + 1) * 8;
            let symbol = match kind {
                Bars::Leds => "▄",
                Bars::Line if !last => continue,
                _ => LEVELS[level],
            };
            let style = theme.visualizer.at(f32::from(row) / f32::from(rows.max(2) - 1));
            for x in x..x + width {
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
