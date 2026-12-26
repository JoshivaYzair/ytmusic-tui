//! Cambiar las teclas desde la aplicación: se elige lo que se quiere, se pulsa la tecla nueva y ya está.

use super::*;
use crate::command;
use crate::config::{quoted, shortcut};
use crate::keys::{Key, Taken};

/// Las acciones, en grupos: el último es el de los atajos de la persona.
pub const GROUPS: [(&str, &[Action]); 5] = [
    (
        "Moverse",
        &[
            Action::Up,
            Action::Down,
            Action::PageUp,
            Action::PageDown,
            Action::First,
            Action::Last,
            Action::Select,
            Action::Back,
            Action::SwitchPanel,
        ],
    ),
    (
        "Música",
        &[
            Action::PlayPause,
            Action::Next,
            Action::Previous,
            Action::SeekBack,
            Action::SeekForward,
            Action::VolumeUp,
            Action::VolumeDown,
            Action::Shuffle,
            Action::Repeat,
        ],
    ),
    (
        "Canciones",
        &[
            Action::Search,
            Action::Command,
            Action::Like,
            Action::QueueAdd,
            Action::QueueShow,
            Action::QueueRemove,
            Action::Save,
            Action::Links,
            Action::Rename,
        ],
    ),
    (
        "Pantalla",
        &[
            Action::FullCover,
            Action::Lyrics,
            Action::LyricsSooner,
            Action::LyricsLater,
            Action::Visualizer,
            Action::Theme,
            Action::Customize,
            Action::Help,
            Action::Quit,
        ],
    ),
    ("Tuyas", &[]),
];

/// El grupo de los atajos de la persona.
pub const OWN: usize = GROUPS.len() - 1;

/// Lo que se tarda en soltar la tecla con la que se ha pedido cambiar otra.
const RELEASE: Duration = Duration::from_millis(120);

/// El cuadro para cambiar las teclas.
#[derive(Debug, Default)]
pub struct Keyboard {
    pub group: usize,
    pub selected: usize,
    pub offset: Cell<usize>,
    pub wait: Option<Wait>,
}

/// La tecla que se está esperando.
#[derive(Debug)]
pub struct Wait {
    pub what: Wanted,
    /// Desde cuándo.
    since: Instant,
    /// La que se ha pulsado, si ya hace otra cosa: hay que decir si se le quita.
    pub taken: Option<(Key, Taken)>,
}

/// Para qué se quiere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// En lugar de las que tuviera, o además.
    Action { action: Action, also: bool },
    /// Para dar una orden, que se escribe después.
    Order,
}

/// Lo que hay en una fila.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRow {
    Action(Action),
    /// Un atajo, por su posición.
    Order(usize),
    NewOrder,
    Reset,
}

impl App {
    /// Abre el cuadro en una acción o, sin ella, al principio.
    pub(super) fn open_keyboard(&mut self, at: Option<Action>) {
        let place = |action| {
            let row = |(_, all): &(&str, &[Action])| all.iter().position(|own| *own == action);
            GROUPS.iter().enumerate().find_map(|(group, all)| Some((group, row(all)?)))
        };
        let (group, selected) = at.and_then(place).unwrap_or_default();
        self.dialog = Some(Dialog::Keys(Keyboard { group, selected, ..Keyboard::default() }));
    }

    pub fn key_rows(&self, group: usize) -> Vec<KeyRow> {
        let mut rows: Vec<KeyRow> = GROUPS[group].1.iter().map(|action| KeyRow::Action(*action)).collect();
        if group == OWN {
            rows.extend((0..self.config.keys.orders().len()).map(KeyRow::Order));
            rows.extend([KeyRow::NewOrder, KeyRow::Reset]);
        }
        rows
    }

    /// Una tecla en el cuadro. Devuelve si sigue abierto.
    pub(super) fn keyboard_key(
        &mut self,
        keyboard: &mut Keyboard,
        ev: &KeyEvent,
        action: Option<Action>,
        now: Instant,
    ) -> bool {
        if let Some(wait) = keyboard.wait.take() {
            // La rueda del ratón no es una tecla.
            if ev.code != KeyCode::Null {
                keyboard.wait = self.catch(wait, ev, now);
            }
            return self.dialog.is_none();
        }
        let rows = self.key_rows(keyboard.group);
        keyboard.selected = keyboard.selected.min(rows.len() - 1);
        let row = rows[keyboard.selected];
        let wait = |what| Some(Wait { what, since: now, taken: None });
        let mut go = |step: usize| {
            *keyboard = Keyboard { group: (keyboard.group + step) % GROUPS.len(), ..Keyboard::default() };
        };
        match (ev.code, action) {
            (KeyCode::BackTab, _) | (KeyCode::Left, _) => go(GROUPS.len() - 1),
            (KeyCode::Tab, _) | (KeyCode::Right, _) | (_, Some(Action::SwitchPanel)) => go(1),
            (_, Some(Action::Back)) => return false,
            (_, Some(Action::Select)) => match row {
                KeyRow::Action(action) => keyboard.wait = wait(Wanted::Action { action, also: false }),
                KeyRow::Order(at) => {
                    let key = self.config.keys.orders()[at].0;
                    self.ask_name(Naming::Shortcut(key), None);
                }
                KeyRow::NewOrder => keyboard.wait = wait(Wanted::Order),
                KeyRow::Reset => {
                    self.dialog = Some(Dialog::Confirm {
                        title: "Teclas como venían",
                        question: "Todas las teclas vuelven a ser las de siempre. Tus atajos se quedan.".into(),
                        accept: "cambiarlas",
                        what: Confirmed::Keys,
                    });
                }
            },
            (KeyCode::Char('+') | KeyCode::Insert, _) => {
                if let KeyRow::Action(action) = row {
                    keyboard.wait = wait(Wanted::Action { action, also: true });
                }
            }
            (KeyCode::Delete | KeyCode::Backspace, _) => match row {
                KeyRow::Action(action) if self.config.keys.is_own(action) => {
                    self.configure_all(&[Setting { section: "keys", key: action.name(), value: None }]);
                    self.notice.get_or_insert_with(|| "Vuelve a tener la de siempre".into());
                }
                KeyRow::Action(_) => self.notice = Some("Ya tiene la de siempre".into()),
                KeyRow::Order(at) => {
                    let setting = self.shortcuts(|own| _ = own.remove(at));
                    self.configure_all(&[setting]);
                }
                _ => {}
            },
            _ => move_in(&mut keyboard.selected, rows.len(), action),
        }
        self.dialog.is_none()
    }

    /// Atiende la tecla que se esperaba. Devuelve lo que se sigue esperando.
    fn catch(&mut self, wait: Wait, ev: &KeyEvent, now: Instant) -> Option<Wait> {
        if let Some((key, _)) = wait.taken {
            // Ya se ha dicho para qué está cogida.
            return match ev.code {
                KeyCode::Enter => {
                    self.assign(wait.what, key);
                    None
                }
                KeyCode::Esc => Some(Wait { taken: None, since: now, ..wait }),
                _ => Some(wait),
            };
        }
        if ev.code == KeyCode::Esc {
            return None;
        }
        // Si se deja pulsado Enter, llega varias veces.
        if ev.code == KeyCode::Enter && now.saturating_duration_since(wait.since) < RELEASE {
            return Some(Wait { since: now, ..wait });
        }
        let Some(key) = Key::pressed(ev) else {
            self.notice = Some("Esa tecla no se puede usar: prueba con otra".into());
            return Some(wait);
        };
        let taken = self.config.keys.taken(key).filter(|taken| match (taken, wait.what) {
            (Taken::Action(own), Wanted::Action { action, .. }) => *own != action,
            _ => true,
        });
        if taken.is_some() {
            return Some(Wait { taken: taken.map(|taken| (key, taken)), ..wait });
        }
        self.assign(wait.what, key);
        None
    }

    /// Le da una tecla a lo que se quería, y se la quita a lo que la tuviera.
    fn assign(&mut self, what: Wanted, key: Key) {
        let keys = &self.config.keys;
        let list = |keys: &mut dyn Iterator<Item = Key>| {
            let all: Vec<String> = keys.map(|key| quoted(&key.text())).collect();
            format!("[{}]", all.join(", "))
        };
        let mut settings = Vec::new();
        match keys.taken(key) {
            // Las que no ha tocado la persona ceden el sitio solas, salvo a un atajo que todavía no existe.
            Some(Taken::Action(own)) if what != (Wanted::Action { action: own, also: true }) => {
                let left = list(&mut keys.of(own).filter(|other| *other != key));
                settings.push(Setting::new("keys", own.name(), left));
            }
            Some(Taken::Order(at)) => settings.push(self.shortcuts(|own| _ = own.remove(at))),
            _ => {}
        }
        if let Wanted::Action { action, also } = what {
            let had = keys.of(action).filter(|own| also && *own != key);
            settings.retain(|setting| setting.key != action.name());
            settings.push(Setting::new("keys", action.name(), list(&mut had.chain([key]))));
        }
        self.configure_all(&settings);
        if self.notice.is_some() {
            return;
        }
        match what {
            Wanted::Action { action, .. } => {
                self.notice = Some(format!("{}: {}", action.help(), self.config.keys.label(action)));
            }
            Wanted::Order => self.ask_name(Naming::Shortcut(key), None),
        }
    }

    /// Los atajos de la persona después de cambiarlos, listos para guardarlos.
    fn shortcuts(&self, change: impl FnOnce(&mut Vec<String>)) -> Setting {
        let mut all: Vec<String> = self.config.keys.orders().iter().map(|(key, order)| shortcut(*key, order)).collect();
        change(&mut all);
        let all: Vec<String> = all.iter().map(|own| quoted(own)).collect();
        Setting::new("shortcuts", "list", format!("[{}]", all.join(", ")))
    }

    /// Guarda la orden que da una tecla; vacía, la quita.
    pub(super) fn write_shortcut(&mut self, key: Key, order: &str) -> Result<(), String> {
        let order = if order.is_empty() || order.starts_with(['/', ':']) { order.into() } else { format!("/{order}") };
        command::check(&order)?;
        let at = self.config.keys.orders().iter().position(|(own, _)| *own == key);
        let setting = self.shortcuts(|own| match at {
            _ if order.is_empty() => _ = at.map(|at| own.remove(at)),
            Some(at) => own[at] = shortcut(key, &order),
            None => own.push(shortcut(key, &order)),
        });
        self.config.set_all(&[setting])?;
        self.open_keyboard(None);
        if let Some(Dialog::Keys(keyboard)) = &mut self.dialog {
            keyboard.group = OWN;
            keyboard.selected = at.unwrap_or(self.config.keys.orders().len().saturating_sub(1));
        }
        Ok(())
    }

    /// Todas las teclas como venían. Los atajos se quedan.
    pub(super) fn reset_keys(&mut self) {
        let own = Action::ALL.iter().filter(|(action, ..)| self.config.keys.is_own(*action));
        let all: Vec<Setting> = own.map(|(_, key, _)| Setting { section: "keys", key, value: None }).collect();
        self.configure_all(&all);
        self.notice.get_or_insert_with(|| "Las teclas vuelven a ser las de siempre".into());
        self.open_keyboard(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_is_in_a_group() {
        let all: Vec<Action> = GROUPS.iter().flat_map(|(_, all)| *all).copied().collect();
        for (action, name, _) in Action::ALL {
            assert_eq!(all.iter().filter(|own| *own == action).count(), 1, "{name}");
        }
    }
}
