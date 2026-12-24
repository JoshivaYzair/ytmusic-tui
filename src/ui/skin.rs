//! Cómo se viste un panel: con el marco de siempre o como diga la pantalla de la persona.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;

use super::{fill, framed, put, split_y};
use crate::app::App;
use crate::design::Ink;
use crate::design::map::Slot;
use crate::layout::Borders;

#[derive(Debug, Clone, Copy, Default)]
pub struct Skin<'a> {
    borders: Option<&'a Borders>,
    title: Option<&'a str>,
    background: Option<Ink>,
}

impl<'a> Skin<'a> {
    pub fn of(slot: Option<&'a Slot>) -> Self {
        let Some(slot) = slot else { return Self::default() };
        Self { borders: slot.borders.as_ref(), title: slot.title.as_deref(), background: slot.background }
    }

    /// El mismo para un segundo cuadro, que lleva su propio título.
    pub fn untitled(self) -> Self {
        Self { title: None, ..self }
    }

    pub fn is_bare(self) -> bool {
        self.borders.is_some_and(|borders| borders.name == "none")
    }

    /// El título que se verá, si el panel propone `title`.
    pub fn title<'b>(self, title: &'b str) -> &'b str
    where
        'a: 'b,
    {
        self.title.unwrap_or(title)
    }

    /// Dibuja el panel, resaltado si está activo, y devuelve el interior.
    pub fn panel(self, area: Rect, buf: &mut Buffer, app: &App, title: &str, active: bool) -> Rect {
        let theme = &app.config.theme;
        if let Some(back) = self.background {
            fill(area, buf, Style::new().fg(theme.text).bg(back.color(theme)));
        }
        let title = self.title(title);
        if !self.is_bare() {
            let borders = self.borders.unwrap_or(&app.config.layout.borders).set();
            return framed(area, buf, app, borders, title, active);
        }
        if title.is_empty() || area.height < 2 {
            return area;
        }
        put(buf, area.x + 1, area.y, area.width.saturating_sub(2), title, theme.title(active));
        split_y(area, 1).1
    }
}
