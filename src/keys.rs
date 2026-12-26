//! Acciones de la aplicación y las teclas que las disparan.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

macro_rules! actions {
    ($($variant:ident $name:literal $help:literal)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Action { $($variant),* }

        impl Action {
            /// Su nombre en `[keys]`.
            pub fn name(self) -> &'static str {
                match self { $(Action::$variant => $name),* }
            }

            /// Lo que hace.
            pub fn help(self) -> &'static str {
                match self { $(Action::$variant => $help),* }
            }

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
    Links "links" "Añadir canciones con enlaces de YouTube"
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
        // Mayús+Tab llega como si fuera otra tecla.
        let (code, back) = if code == KeyCode::BackTab { (KeyCode::Tab, true) } else { (code, false) };
        if back {
            mods |= KeyModifiers::SHIFT;
        }
        if matches!(code, KeyCode::Char(_)) {
            mods -= KeyModifiers::SHIFT;
            // AltGr llega en Windows como Ctrl+Alt.
            if mods == KeyModifiers::CONTROL | KeyModifiers::ALT {
                mods = KeyModifiers::NONE;
            }
        }
        Self { code, mods }
    }

    /// La que se acaba de pulsar, si es de las que se pueden asignar.
    pub fn pressed(ev: &KeyEvent) -> Option<Self> {
        let key = Self::new(ev.code, ev.modifiers);
        (Self::parse(&key.text()) == Ok(key)).then_some(key)
    }

    /// Cómo se escribe en la configuración: `ctrl+left`.
    pub fn text(self) -> String {
        let mods = [(KeyModifiers::CONTROL, "ctrl+"), (KeyModifiers::ALT, "alt+"), (KeyModifiers::SHIFT, "shift+")];
        let mut out: String = mods.iter().filter(|(m, _)| self.mods.contains(*m)).map(|(_, name)| *name).collect();
        match self.code {
            KeyCode::Char(' ') => out.push_str("space"),
            KeyCode::Char(c) => out.push(c),
            KeyCode::F(n) => out.push_str(&format!("f{n}")),
            other => out.push_str(&format!("{other:?}").to_lowercase()),
        }
        out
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

    /// Cómo se enseña: `Ctrl+←`.
    pub fn label(self) -> String {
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

/// Las que siempre valen para moverse y, dentro de un cuadro, para nada más: con cualquier mapa de teclas se puede
/// entrar, salir y volver a cambiarlo.
const PHYSICAL: [(KeyCode, Action); 9] = [
    (KeyCode::Up, Action::Up),
    (KeyCode::Down, Action::Down),
    (KeyCode::PageUp, Action::PageUp),
    (KeyCode::PageDown, Action::PageDown),
    (KeyCode::Home, Action::First),
    (KeyCode::End, Action::Last),
    (KeyCode::Enter, Action::Select),
    (KeyCode::Esc, Action::Back),
    (KeyCode::Tab, Action::SwitchPanel),
];

/// Lo que hace una tecla de moverse, tenga lo que tenga asignado.
pub fn physical(ev: &KeyEvent) -> Option<Action> {
    let key = Key::new(ev.code, ev.modifiers);
    PHYSICAL.iter().find(|(code, _)| *code == key.code && key.mods.is_empty()).map(|(_, action)| *action)
}

/// Para qué está cogida una tecla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Action(Action),
    /// Un atajo de la persona, por su posición.
    Order(usize),
}

/// Unas treinta entradas: recorrerlas es más barato que una tabla hash.
#[derive(Debug, Default)]
pub struct KeyMap {
    all: Vec<(Key, Action)>,
    /// Las que dan una orden.
    orders: Vec<(Key, Box<str>)>,
    /// Las acciones a las que la persona ha puesto sus teclas.
    own: Vec<Action>,
}

impl KeyMap {
    /// Las teclas de esta acción las ha elegido la persona.
    pub fn owns(&mut self, action: Action) {
        self.own.push(action);
    }

    pub fn is_own(&self, action: Action) -> bool {
        self.own.contains(&action)
    }

    pub fn order_with(&mut self, key: Key, order: &str) -> Result<(), String> {
        match self.taken(key) {
            None => self.orders.push((key, order.into())),
            Some(Taken::Action(action)) => {
                return Err(format!("la tecla {} está asignada a \"{}\" y a \"{order}\"", key.label(), action.name()));
            }
            Some(Taken::Order(at)) => {
                return Err(format!("la tecla {} da dos órdenes: {} y {order}", key.label(), self.orders[at].1));
            }
        }
        Ok(())
    }

    /// Los atajos de la persona: cada tecla y su orden.
    pub fn orders(&self) -> &[(Key, Box<str>)] {
        &self.orders
    }

    /// La orden que da una tecla.
    pub fn order(&self, ev: &KeyEvent) -> Option<&str> {
        let key = Key::new(ev.code, ev.modifiers);
        let find = |key| self.orders.iter().find(|(own, _)| *own == key).map(|(_, order)| &**order);
        find(key).or_else(|| find(key.other_case()?).filter(|_| self.action(key).is_none()))
    }

    pub fn taken(&self, key: Key) -> Option<Taken> {
        let order = || self.orders.iter().position(|(own, _)| *own == key).map(Taken::Order);
        self.action(key).map(Taken::Action).or_else(order)
    }

    /// Las teclas de una acción.
    pub fn of(&self, action: Action) -> impl Iterator<Item = Key> {
        self.all.iter().filter(move |(_, a)| *a == action).map(|(key, _)| *key)
    }

    pub fn bind(&mut self, key: Key, action: Action) -> Result<(), String> {
        if let Some(Taken::Order(at)) = self.taken(key) {
            return Err(format!("la tecla {} ya da una orden: {}", key.label(), self.orders[at].1));
        }
        match self.action(key) {
            Some(other) if other != action => {
                Err(format!("la tecla {} está asignada a \"{}\" y a \"{}\"", key.label(), other.name(), action.name()))
            }
            Some(_) => Ok(()),
            None => {
                self.all.push((key, action));
                Ok(())
            }
        }
    }

    fn action(&self, key: Key) -> Option<Action> {
        self.all.iter().find(|(k, _)| *k == key).map(|(_, a)| *a)
    }

    /// Con Bloq Mayús activado, `r` llega como `R`: una letra sin acción propia vale por la otra. Las de moverse que
    /// se hayan quedado sin nada siguen haciendo lo suyo, y Ctrl+C siempre cierra.
    pub fn get(&self, ev: &KeyEvent) -> Option<Action> {
        const CLOSE: (KeyCode, KeyModifiers) = (KeyCode::Char('c'), KeyModifiers::CONTROL);
        let key = Key::new(ev.code, ev.modifiers);
        if self.order(ev).is_some() {
            return None;
        }
        let own = self.action(key).or_else(|| self.action(key.other_case()?));
        own.or_else(|| physical(ev)).or(((key.code, key.mods) == CLOSE).then_some(Action::Quit))
    }

    /// Las teclas de una acción, para mostrarlas: `q  Ctrl+c`.
    pub fn label(&self, action: Action) -> String {
        let keys: Vec<_> = self.of(action).map(Key::label).collect();
        if keys.is_empty()
            && let Some((code, _)) = PHYSICAL.iter().find(|(_, own)| *own == action)
        {
            return Key::new(*code, KeyModifiers::NONE).label();
        }
        keys.join("  ")
    }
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
    fn every_key_is_written_as_it_is_read() {
        let codes = "aÑ+?".chars().map(KeyCode::Char).chain((1..=24).map(KeyCode::F));
        let codes = codes.chain(PHYSICAL.map(|(code, _)| code));
        let codes = codes.chain([KeyCode::Char(' '), KeyCode::Left, KeyCode::Right, KeyCode::Delete, KeyCode::Insert]);
        for code in codes.chain([KeyCode::Backspace, KeyCode::BackTab]) {
            for mods in [KeyModifiers::NONE, KeyModifiers::CONTROL, KeyModifiers::ALT | KeyModifiers::SHIFT] {
                let key = Key::pressed(&KeyEvent::new(code, mods)).unwrap_or_else(|| panic!("{code:?}"));
                assert_eq!(Key::parse(&key.text()), Ok(key));
            }
        }
        assert_eq!(Key::pressed(&KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT)).unwrap().text(), "shift+tab");
        assert_eq!(Key::pressed(&KeyEvent::new(KeyCode::CapsLock, KeyModifiers::NONE)), None);
        assert_eq!(Key::pressed(&KeyEvent::new(KeyCode::Null, KeyModifiers::NONE)), None);
    }

    #[test]
    fn there_is_always_a_way_out() {
        let mut map = KeyMap::default();
        map.bind(Key::parse("enter").unwrap(), Action::PlayPause).unwrap();
        map.order_with(Key::parse("f5").unwrap(), "/play rock r").unwrap();
        let get = |code, mods| map.get(&KeyEvent::new(code, mods));
        assert_eq!(get(KeyCode::Esc, KeyModifiers::NONE), Some(Action::Back));
        assert_eq!(get(KeyCode::Enter, KeyModifiers::NONE), Some(Action::PlayPause));
        assert_eq!(physical(&KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)), Some(Action::Select));
        assert_eq!(get(KeyCode::Char('c'), KeyModifiers::CONTROL), Some(Action::Quit));
        assert_eq!((get(KeyCode::F(5), KeyModifiers::NONE), map.label(Action::Back)), (None, "Esc".into()));
        assert_eq!(map.order(&KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE)), Some("/play rock r"));
        assert!(map.order_with(Key::parse("enter").unwrap(), "/pausa").unwrap_err().contains("play_pause"));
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
