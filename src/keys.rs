//! Acciones de la aplicación y las teclas que las disparan.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

macro_rules! actions {
    ($($variant:ident $name:literal $help:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Action { $($variant),* }

        impl Action {
            /// Acción, nombre en `[keys]` y descripción para la ayuda, en el orden de la ayuda.
            pub const ALL: &'static [(Action, &'static str, &'static str)] =
                &[$((Action::$variant, $name, $help)),*];
        }
    };
}

actions! {
    Up "up" "Subir en la lista"
    Down "down" "Bajar en la lista"
    PageUp "page_up" "Subir una página"
    PageDown "page_down" "Bajar una página"
    First "first" "Ir al principio"
    Last "last" "Ir al final"
    Select "select" "Abrir / reproducir"
    Back "back" "Volver"
    SwitchPanel "switch_panel" "Cambiar de panel / categoría de búsqueda"
    Search "search" "Buscar, o dar una orden que empiece por /"
    Command "command" "Dar una orden: /play, /volumen, /tema…"
    PlayPause "play_pause" "Reproducir / pausar"
    Next "next" "Canción siguiente"
    Previous "previous" "Canción anterior"
    SeekBack "seek_back" "Retroceder"
    SeekForward "seek_forward" "Avanzar"
    VolumeUp "volume_up" "Subir volumen"
    VolumeDown "volume_down" "Bajar volumen"
    Shuffle "shuffle" "Aleatorio"
    Repeat "repeat" "Repetir: no / todo / una"
    Like "like" "Me gusta / quitar"
    QueueAdd "queue_add" "Añadir a la cola"
    QueueShow "queue_show" "Ver la cola"
    Save "save" "Guardar en una playlist o en la biblioteca"
    QueueRemove "queue_remove" "Quitar de la cola, la playlist o la biblioteca"
    Rename "rename" "Cambiar el nombre de tu playlist"
    FullCover "full_cover" "Ver la portada en grande"
    Lyrics "lyrics" "Ver la letra, que sigue a la canción"
    LyricsSooner "lyrics_sooner" "Adelantar la letra, si no va a la par"
    LyricsLater "lyrics_later" "Atrasar la letra"
    Visualizer "visualizer" "Mostrar / ocultar el visualizador"
    Theme "theme" "Cambiar de tema"
    Customize "customize" "Personalizar: colores, disposición, animaciones"
    Help "help" "Mostrar esta ayuda"
    Quit "quit" "Salir"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    code: KeyCode,
    mods: KeyModifiers,
}

impl Key {
    /// En un carácter, Mayús ya está en el propio carácter (`?`, `N`), y cada terminal
    /// informa de ella a su manera: se ignora.
    fn new(code: KeyCode, mods: KeyModifiers) -> Self {
        let mut mods = mods & (KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT);
        if matches!(code, KeyCode::Char(_)) {
            mods -= KeyModifiers::SHIFT;
            // AltGr llega en Windows como Ctrl+Alt.
            if mods == KeyModifiers::CONTROL | KeyModifiers::ALT {
                mods = KeyModifiers::NONE;
            }
        }
        Self { code, mods }
    }

    /// La misma letra en mayúscula si está en minúscula, y al revés.
    fn other_case(self) -> Option<Self> {
        let KeyCode::Char(c) = self.code else { return None };
        let other = if c.is_uppercase() { c.to_lowercase().next() } else { c.to_uppercase().next() };
        other.map(|c| Self { code: KeyCode::Char(c), ..self })
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || format!("tecla desconocida: \"{text}\"");
        let mut mods = KeyModifiers::NONE;
        let mut rest = text;
        // `+` sola es una tecla, no un separador.
        while let Some((m, r)) = rest.split_once('+').filter(|(m, r)| !m.is_empty() && !r.is_empty()) {
            mods |= match m.to_ascii_lowercase().as_str() {
                "ctrl" => KeyModifiers::CONTROL,
                "alt" => KeyModifiers::ALT,
                "shift" => KeyModifiers::SHIFT,
                _ => return Err(bad()),
            };
            rest = r;
        }
        let mut chars = rest.chars();
        let code = match (chars.next(), chars.next()) {
            (Some(c), None) => KeyCode::Char(c),
            _ => match rest.to_ascii_lowercase().as_str() {
                "space" => KeyCode::Char(' '),
                "enter" => KeyCode::Enter,
                "esc" => KeyCode::Esc,
                "tab" => KeyCode::Tab,
                "backspace" => KeyCode::Backspace,
                "delete" => KeyCode::Delete,
                "insert" => KeyCode::Insert,
                "up" => KeyCode::Up,
                "down" => KeyCode::Down,
                "left" => KeyCode::Left,
                "right" => KeyCode::Right,
                "home" => KeyCode::Home,
                "end" => KeyCode::End,
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                f => match f.strip_prefix('f').and_then(|n| n.parse().ok()) {
                    Some(n @ 1..=24) => KeyCode::F(n),
                    _ => return Err(bad()),
                },
            },
        };
        Ok(Self::new(code, mods))
    }

    fn label(self) -> String {
        let mut out = String::new();
        for (m, name) in
            [(KeyModifiers::CONTROL, "Ctrl+"), (KeyModifiers::ALT, "Alt+"), (KeyModifiers::SHIFT, "Mayús+")]
        {
            if self.mods.contains(m) {
                out.push_str(name);
            }
        }
        match self.code {
            KeyCode::Char(' ') => out.push_str("Espacio"),
            KeyCode::Char(c) => out.push(c),
            KeyCode::Up => out.push('↑'),
            KeyCode::Down => out.push('↓'),
            KeyCode::Left => out.push('←'),
            KeyCode::Right => out.push('→'),
            KeyCode::PageUp => out.push_str("RePág"),
            KeyCode::PageDown => out.push_str("AvPág"),
            KeyCode::Home => out.push_str("Inicio"),
            KeyCode::End => out.push_str("Fin"),
            KeyCode::F(n) => out.push_str(&format!("F{n}")),
            other => out.push_str(&format!("{other:?}")),
        }
        out
    }
}

/// El texto que escribe una pulsación en la búsqueda, si escribe alguno.
pub fn typed(ev: &KeyEvent) -> Option<char> {
    let key = Key::new(ev.code, ev.modifiers);
    match key.code {
        KeyCode::Char(c) if key.mods.is_empty() => Some(c),
        _ => None,
    }
}

/// Unas treinta entradas: recorrerlas es más barato que una tabla hash.
#[derive(Debug, Default)]
pub struct KeyMap(Vec<(Key, Action)>);

impl KeyMap {
    pub fn bind(&mut self, key: Key, action: Action) -> Result<(), String> {
        match self.action(key) {
            Some(other) if other != action => {
                Err(format!("la tecla {} está asignada a \"{}\" y a \"{}\"", key.label(), name(other), name(action)))
            }
            Some(_) => Ok(()),
            None => {
                self.0.push((key, action));
                Ok(())
            }
        }
    }

    fn action(&self, key: Key) -> Option<Action> {
        self.0.iter().find(|(k, _)| *k == key).map(|(_, a)| *a)
    }

    /// Con Bloq Mayús activado, `r` llega como `R`: una letra sin acción propia vale por la otra.
    pub fn get(&self, ev: &KeyEvent) -> Option<Action> {
        let key = Key::new(ev.code, ev.modifiers);
        self.action(key).or_else(|| self.action(key.other_case()?))
    }

    /// Las teclas de una acción, para mostrarlas: `q  Ctrl+c`.
    pub fn label(&self, action: Action) -> String {
        let keys: Vec<_> = self.0.iter().filter(|(_, a)| *a == action).map(|(k, _)| k.label()).collect();
        keys.join("  ")
    }
}

fn name(action: Action) -> &'static str {
    Action::ALL.iter().find(|(a, ..)| *a == action).map_or("", |(_, n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_modifiers_and_plus() {
        assert_eq!(Key::parse("+").unwrap(), Key::new(KeyCode::Char('+'), KeyModifiers::NONE));
        assert_eq!(Key::parse("ctrl++").unwrap(), Key::new(KeyCode::Char('+'), KeyModifiers::CONTROL));
        assert_eq!(Key::parse("Ctrl+Left").unwrap(), Key::new(KeyCode::Left, KeyModifiers::CONTROL));
        assert_eq!(Key::parse("f12").unwrap(), Key::new(KeyCode::F(12), KeyModifiers::NONE));
        for bad in ["", "f0", "f99", "hyper+x", "nope"] {
            assert!(Key::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn shift_and_altgr_do_not_hide_a_character() {
        let mut map = KeyMap::default();
        map.bind(Key::parse("?").unwrap(), Action::Help).unwrap();
        assert_eq!(map.get(&KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT)), Some(Action::Help));
        let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
        assert_eq!(typed(&KeyEvent::new(KeyCode::Char('@'), altgr)), Some('@'));
        assert_eq!(typed(&KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)), None);
    }

    #[test]
    fn caps_lock_does_not_disable_the_letters() {
        let mut map = KeyMap::default();
        for (key, action) in
            [("n", Action::Next), ("N", Action::Previous), ("r", Action::Repeat), ("ctrl+c", Action::Quit)]
        {
            map.bind(Key::parse(key).unwrap(), action).unwrap();
        }
        let get = |c, mods| map.get(&KeyEvent::new(KeyCode::Char(c), mods));
        assert_eq!(get('R', KeyModifiers::NONE), Some(Action::Repeat));
        assert_eq!(get('C', KeyModifiers::CONTROL), Some(Action::Quit));
        // Quien asigna las dos por separado las sigue distinguiendo.
        assert_eq!(
            (get('n', KeyModifiers::NONE), get('N', KeyModifiers::SHIFT)),
            (Some(Action::Next), Some(Action::Previous))
        );
    }

    #[test]
    fn a_key_cannot_do_two_things() {
        let mut map = KeyMap::default();
        map.bind(Key::parse("n").unwrap(), Action::Next).unwrap();
        assert!(map.bind(Key::parse("n").unwrap(), Action::Next).is_ok());
        let err = map.bind(Key::parse("n").unwrap(), Action::Previous).unwrap_err();
        assert!(err.contains("next") && err.contains("previous"), "{err}");
    }
}
