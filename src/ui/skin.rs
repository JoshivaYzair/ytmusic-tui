//! Cómo se viste un panel: con el marco y los colores de siempre o con los suyos.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use unicode_width::UnicodeWidthStr;

use super::{fill, framed, put, scene, split_y};
use crate::app::App;
use crate::design::Skin;

impl Skin {
    /// El color que queda detrás de lo que dibuja.
    pub fn ground(&self, app: &App) -> Color {
        if self.has_background { self.theme(&app.config.theme).background } else { scene::ground(app) }
    }

    /// Dibuja el panel, resaltado si está activo, y devuelve el interior.
    pub fn panel(&self, area: Rect, buf: &mut Buffer, app: &App, title: &str, active: bool) -> Rect {
        let theme = self.theme(&app.config.theme);
        if self.has_background {
            fill(area, buf, Style::new().fg(theme.text).bg(theme.background));
        }
        let title = self.title(title);
        let mut inner = area;
        if !self.is_bare() {
            let borders = self.borders.as_ref().unwrap_or(&app.config.layout.borders).set();
            inner = framed(area, buf, app, theme, borders, active);
            if !title.is_empty() && area.width > 2 {
                let title = format!(" {title} ");
                let free = (area.width - 2).saturating_sub(title.width() as u16);
                let x = area.x + 1 + self.title_align.before(free);
                buf.set_stringn(x, area.y, title, usize::from(area.right() - 1 - x), theme.title(active));
            }
        } else if !title.is_empty() && area.height > 1 {
            let width = area.width.saturating_sub(2);
            let used = (title.width() as u16).min(width);
            put(buf, area.x + 1 + self.title_align.before(width - used), area.y, used, &title, theme.title(active));
            inner = split_y(area, 1).1;
        }
        let padding = self.padding.min(inner.width.saturating_sub(1) / 2);
        Rect { x: inner.x + padding, width: inner.width - 2 * padding, ..inner }
    }
}
