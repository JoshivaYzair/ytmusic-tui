//! El ratón. El dibujo apunta lo que se puede pulsar y dónde; aquí se hace lo mismo que harían las teclas.

use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::*;

/// Lo que pasa al pulsar en un sitio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// Nada: tapa lo que tiene detrás.
    Nothing,
    Do(Action),
    /// Va a ese punto de la canción.
    Progress,
    Volume,
    /// Un panel, donde no hay ninguna fila.
    Panel(Focus),
    /// Una fila del menú lateral.
    Side(usize),
    /// Una fila de la lista.
    Row(usize),
    /// Una categoría de los resultados.
    Tab(usize),
    /// Una canción de la cola, por su puesto.
    Queue(usize),
    /// Una línea de la letra, y el resto de su sitio.
    Verse(usize),
    Lyrics,
    /// Una fila del cuadro abierto, y uno de sus grupos.
    Item(usize),
    Group(usize),
    /// Fuera del cuadro abierto.
    Close,
}

/// Filas que se pasan con cada muesca de la rueda.
const WHEEL: usize = 3;

impl App {
    /// Apunta lo que se puede pulsar en un sitio; lo último tapa a lo anterior.
    pub fn touch(&self, area: Rect, hit: Hit) {
        if !area.is_empty() {
            self.hits.borrow_mut().push((area, hit));
        }
    }

    fn hit(&self, at: Position) -> Option<(Rect, Hit)> {
        if !self.config.ui.mouse {
            return None;
        }
        self.hits.borrow().iter().rev().find(|(area, _)| area.contains(at)).copied()
    }

    /// Atiende el ratón. Devuelve si hay algo que volver a dibujar.
    pub fn mouse(&mut self, ev: &MouseEvent, now: Instant) -> bool {
        let at = Position::new(ev.column, ev.row);
        let changed = match ev.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let had_notice = self.notice.take().is_some();
                let Some((area, hit)) = self.hit(at) else { return had_notice };
                self.held = (hit == Hit::Volume).then_some(area);
                self.click(hit, area, at, now) || had_notice
            }
            // Con el derecho se cambia la sección que haya debajo.
            MouseEventKind::Down(MouseButton::Right) if self.config.ui.mouse => {
                let spots = self.spots.borrow();
                let own = spots.iter().rev().find(|(_, area)| area.contains(at)).map(|(what, _)| *what);
                drop(spots);
                let is_free = matches!(self.dialog, None | Some(Dialog::Section { .. }));
                let Some(what) = own.filter(|_| is_free) else { return false };
                self.open_section_look(what, Trait::Place);
                true
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let Some(area) = self.held else { return false };
                self.volume_at(area, at)
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.held = None;
                false
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                self.wheel(at, ev.kind == MouseEventKind::ScrollDown, now)
            }
            _ => return false,
        };
        self.set_ears();
        changed
    }

    fn click(&mut self, hit: Hit, area: Rect, at: Position, now: Instant) -> bool {
        match hit {
            Hit::Nothing => false,
            Hit::Do(action) => self.press(action, now),
            Hit::Progress => {
                let part = (f32::from(at.x - area.x) + 0.5) / f32::from(area.width);
                if let Some(length) = self.player.length() {
                    self.player.go_to(length.mul_f32(part));
                }
                true
            }
            Hit::Volume => self.volume_at(area, at),
            Hit::Panel(focus) => std::mem::replace(&mut self.focus, focus) != focus,
            Hit::Side(row) => {
                (self.focus, self.side) = (Focus::Sidebar, row);
                self.act(Action::Select, now)
            }
            Hit::Row(row) => {
                // El segundo clic la abre.
                if self.focus == Focus::Content && self.view().selected == row {
                    return self.act(Action::Select, now);
                }
                self.focus = Focus::Content;
                self.view_mut().selected = row;
                self.load_more();
                true
            }
            Hit::Tab(tab) => {
                self.focus = Focus::Content;
                self.open_tab(tab);
                true
            }
            Hit::Queue(at) => {
                self.player.jump(at);
                self.remember();
                true
            }
            Hit::Verse(line) => self.sing_from(line),
            // Por si no se pudo pedir.
            Hit::Lyrics => self.choose_verse(now),
            Hit::Item(row) => self.choose_item(row, now),
            Hit::Group(group) => {
                let (at, len) = match &self.dialog {
                    Some(Dialog::Look { look, .. }) => (look.place().0, Look::GROUPS.len()),
                    Some(Dialog::Keys(keyboard)) => (keyboard.group, KEY_GROUPS.len()),
                    Some(Dialog::Studio(studio)) => {
                        let all = art::Kind::ALL;
                        (all.iter().position(|kind| *kind == studio.kind).unwrap_or(0), all.len())
                    }
                    _ => return false,
                };
                (0..(group + len - at) % len).for_each(|_| {
                    self.press(Action::SwitchPanel, now);
                });
                true
            }
            // Lo que se está escribiendo no se pierde por pulsar fuera.
            Hit::Close if matches!(self.dialog, Some(Dialog::Name { .. } | Dialog::Links(_) | Dialog::Connect(_))) => {
                false
            }
            Hit::Close => self.press(Action::Back, now),
        }
    }

    /// Lo mismo que pulsar la tecla de una acción.
    fn press(&mut self, action: Action, now: Instant) -> bool {
        let Some(dialog) = self.dialog.take() else { return self.act(action, now) };
        let code = match action {
            Action::Select => KeyCode::Enter,
            Action::Back => KeyCode::Esc,
            Action::SwitchPanel => KeyCode::Tab,
            _ => KeyCode::Null,
        };
        self.dialog_key(dialog, &KeyEvent::new(code, KeyModifiers::NONE), Some(action), now)
    }

    /// Un clic en una fila de un cuadro: la elige y, si ya lo estaba, hace lo suyo.
    fn choose_item(&mut self, row: usize, now: Instant) -> bool {
        let at = match &mut self.dialog {
            // Aquí las filas son sugerencias: con un clic basta.
            Some(Dialog::Palette(palette)) => {
                palette.selected = row;
                row
            }
            // Elegir una no hace nada: Enter es para todas.
            Some(Dialog::Links(links)) => {
                links.selected = row;
                return true;
            }
            Some(Dialog::Look { look, .. }) => look.place().1,
            Some(Dialog::Studio(studio)) => studio.selected,
            // Mientras se espera una tecla no se elige otra fila.
            Some(Dialog::Keys(keyboard)) if keyboard.wait.is_none() => keyboard.selected,
            Some(
                Dialog::Pick { selected, .. }
                | Dialog::Gallery { selected, .. }
                | Dialog::Section { selected, .. }
                | Dialog::Entries { selected, .. }
                | Dialog::Colors { selected, .. },
            ) => *selected,
            _ => return false,
        };
        if at == row {
            return self.press(Action::Select, now);
        }
        let action = if row > at { Action::Down } else { Action::Up };
        (0..row.abs_diff(at)).for_each(|_| {
            self.press(action, now);
        });
        true
    }

    /// Pone el volumen que toca en un punto de su dibujo.
    fn volume_at(&mut self, area: Rect, at: Position) -> bool {
        let part = f32::from(at.x.saturating_sub(area.x)) / f32::from(area.width.max(2) - 1);
        let volume = (part.min(1.0) * 100.0).round() as u8;
        let changed = volume != self.player.volume;
        if changed {
            self.player.set_volume(volume);
        }
        changed
    }

    fn wheel(&mut self, at: Position, down: bool, now: Instant) -> bool {
        let hit = self.hit(at).map(|(_, hit)| hit);
        let action = match hit {
            Some(Hit::Volume) => {
                self.player.change_volume(!down);
                return true;
            }
            Some(Hit::Progress) if down => Action::SeekForward,
            Some(Hit::Progress) => Action::SeekBack,
            _ if down => Action::Down,
            _ => Action::Up,
        };
        if matches!(hit, Some(Hit::Progress)) {
            return self.player.track().is_some() && self.act(action, now);
        }
        if matches!(hit, Some(Hit::Verse(_) | Hit::Lyrics)) {
            return self.move_verse(if down { WHEEL as isize } else { -(WHEEL as isize) }, now);
        }
        if self.dialog.is_none() {
            // Se mueve lo que hay debajo, sea o no el panel activo.
            match hit {
                Some(Hit::Side(_) | Hit::Panel(Focus::Sidebar)) => self.focus = Focus::Sidebar,
                Some(Hit::Row(_) | Hit::Tab(_) | Hit::Panel(Focus::Content)) => self.focus = Focus::Content,
                _ => return false,
            }
        }
        let had_notice = self.notice.take().is_some();
        (0..WHEEL).fold(had_notice, |changed, _| self.press(action, now) | changed)
    }
}
