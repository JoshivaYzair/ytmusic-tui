//! El reproductor dibujado por la persona, o uno de los que vienen incluidos: pinta un `Deck`.

use std::borrow::Cow;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use unicode_width::UnicodeWidthStr;

use super::{Hit, cover_in, fill, framed, lyrics, player, put, scene, volume};
use crate::app::App;
use crate::design::deck::{Field, Own, Piece, Shape, share};
use crate::design::{Align, Deck, Skin};
use crate::model::clock;
use crate::player::Repeat;
use crate::theme::Theme;

/// Lo que ocupan las barras si no se dice.
const BARS: u16 = 16;
const LEVELS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

/// Lo que cuenta el reproductor en un momento.
struct Song<'a> {
    title: Cow<'a, str>,
    artist: Cow<'a, str>,
    album: Cow<'a, str>,
    state: &'static str,
    icon: &'a str,
    at: Duration,
    length: Option<Duration>,
    /// Hay algo que contar.
    is_there: bool,
    plays: bool,
}

impl<'a> Song<'a> {
    fn of(app: &'a App, now: Instant, deck: &Deck) -> Self {
        let player = &app.player;
        let (icon, state) = player::state(app);
        let Some(track) = player.track() else {
            return Self {
                title: "Nada en reproducción".into(),
                artist: "".into(),
                album: "".into(),
                state,
                icon,
                at: Duration::ZERO,
                length: None,
                is_there: false,
                plays: false,
            };
        };
        // Con su botón, el corazón no hace falta en el título.
        let heart = if deck.has(Field::Like) { String::new() } else { player::heart(app) };
        let mut song = Self {
            title: format!("{heart}{}", track.title).into(),
            artist: (&*track.artist).into(),
            album: (&*track.album).into(),
            state,
            icon,
            at: player.position(now),
            length: player.length(),
            is_there: true,
            plays: player.is_playing(),
        };
        if let Some(why) = &player.error {
            // Tiene que verse en algún sitio.
            if deck.has(Field::Artist) || deck.has(Field::About) {
                (song.artist, song.album) = (why.as_str().into(), "".into());
            } else {
                song.title = format!("{}: {why}", track.title).into();
            }
        }
        song
    }

    /// Una inventada, para verlo en el taller sin música.
    fn sample(app: &'a App) -> Self {
        Self {
            title: "El título de la canción".into(),
            artist: "El artista".into(),
            album: "El álbum".into(),
            state: "Reproduciendo",
            icon: &app.config.symbols.playing,
            at: Duration::from_secs(83),
            length: Some(Duration::from_secs(214)),
            is_there: true,
            plays: true,
        }
    }

    fn done(&self) -> f32 {
        self.length.map_or(0.0, |length| self.at.as_secs_f32() / length.as_secs_f32().max(f32::MIN_POSITIVE)).min(1.0)
    }
}

/// Lo pinta en `area`. En una muestra no se puede pulsar nada ni se pide la portada.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, now: Instant, (deck, skin): (&Deck, &Skin), sample: bool) {
    let theme = skin.theme(&app.config.theme);
    let song = if sample && app.player.track().is_none() { Song::sample(app) } else { Song::of(app, now, deck) };
    // El que se ha pedido para el reproductor manda sobre el del diseño.
    let own = deck.background.filter(|_| !skin.has_background).map(|ink| ink.color(theme));
    let back = own.or(skin.has_background.then_some(theme.background));
    if let Some(back) = back {
        fill(area, buf, Style::new().fg(theme.text).bg(back));
    }
    let frame = deck.frame(skin);
    let inner = match frame {
        None => area,
        Some(own) => {
            let borders = own.unwrap_or(&app.config.layout.borders).set();
            framed(area, buf, app, theme, borders, song.plays && !sample)
        }
    };
    let desk = Desk { app, theme, deck, back, song: &song, sample, inner };
    let mut later = Vec::new();
    if frame.is_some() && area.width > 4 {
        let edge = |y| Rect { x: area.x + 1, y, width: area.width - 2, height: 1 };
        desk.line(&deck.title, edge(area.y), buf, true, &mut later, &mut None);
        desk.line(&deck.foot, edge(area.bottom() - 1), buf, true, &mut later, &mut None);
    }
    // En un sitio más alto, va en medio.
    let tall = deck.lines.len() as u16;
    let top = inner.y + inner.height.saturating_sub(tall) / 2;
    let mut cover = None;
    for (y, line) in (top..inner.bottom()).zip(&deck.lines) {
        desk.line(line, Rect { y, height: 1, ..inner }, buf, false, &mut later, &mut cover);
    }
    // Los botones de tres filas van encima de lo que tengan arriba y abajo.
    for (field, place) in later {
        desk.button(field, place, buf);
    }
    if let Some(place) = cover {
        if sample {
            fill(place, buf, theme.dim());
            for at in place.positions() {
                buf[at].set_symbol("░");
            }
        } else if song.is_there {
            cover_in(place, buf, app, back.unwrap_or(scene::ground(app)));
        }
    }
}

struct Desk<'a> {
    app: &'a App,
    theme: &'a Theme,
    deck: &'a Deck,
    /// El color de detrás, si es otro que el de la pantalla.
    back: Option<Color>,
    song: &'a Song<'a>,
    sample: bool,
    inner: Rect,
}

impl Desk<'_> {
    /// Una línea. Sobre el marco, los huecos lo dejan ver.
    fn line(
        &self,
        pieces: &[Piece],
        area: Rect,
        buf: &mut Buffer,
        on_edge: bool,
        later: &mut Vec<(Field, Rect)>,
        cover: &mut Option<Rect>,
    ) {
        let sizes = share(pieces, area.width, |field| self.own(field));
        let mut x = area.x;
        for (piece, size) in pieces.iter().zip(sizes) {
            let width = size.min(area.right().saturating_sub(x));
            let place = Rect { x, width, ..area };
            x += width;
            if width == 0 {
                continue;
            }
            match piece {
                Piece::Gap(_) => {}
                Piece::Text(text) => {
                    let theme = self.theme;
                    let style = self.deck.text.map_or(theme.dim(), |ink| ink.style(theme));
                    if on_edge || !text.trim().is_empty() {
                        put(buf, place.x, place.y, width, text, style);
                    }
                }
                Piece::Cover(_) => {
                    // Todas las líneas empiezan donde la primera.
                    let cover = cover.get_or_insert(place);
                    cover.height = place.y + 1 - cover.y;
                }
                Piece::Field(field, _, align) => {
                    if field.action().is_some() {
                        // Un botón a medias no se entiende.
                        if width == size {
                            later.push((*field, Rect { x: place.x + self.pad(*field, *align, width), ..place }));
                        }
                    } else {
                        self.field(*field, *align, place, buf);
                    }
                }
            }
        }
    }

    /// Lo que mide un campo de por sí.
    fn own(&self, field: Field) -> Own {
        let extra = if self.deck.is_tag(field) { 2 } else { 0 };
        match field {
            Field::Progress => Own::Rest,
            Field::Volume => Own::Cells(volume::width(self.app)),
            Field::Bars => Own::Cells(BARS),
            Field::Title
            | Field::Artist
            | Field::Album
            | Field::About
            | Field::After
            | Field::Lyric
            | Field::NextLyric => Own::Soft(self.text(field).width() as u16 + extra),
            field if field.action().is_some() => Own::Cells(self.width(field)),
            field => Own::Cells(self.text(field).width() as u16 + extra),
        }
    }

    /// Lo que mide un botón. Los que cambian de símbolo miden siempre lo mismo.
    fn width(&self, field: Field) -> u16 {
        let all = &self.app.config.symbols;
        let widest = |all: &[&str]| all.iter().map(|symbol| symbol.width() as u16).max().unwrap_or(0);
        let symbol = match field {
            Field::Play => widest(&[&all.play, &all.pause]),
            Field::Repeat => widest(&[&all.repeat, &all.repeat_one]),
            Field::Like => widest(&[&all.like, &all.unlike]).max(1),
            field => widest(&[self.symbol(field)]),
        };
        match self.deck.shape {
            Shape::Plain => symbol,
            Shape::Brackets => symbol + 2,
            Shape::Filled => symbol + 4,
            // Casi un círculo: una celda es el doble de alta que de ancha. Con uno más si hace falta para que el
            // símbolo quede en medio.
            Shape::Round | Shape::Box => (6 + symbol % 2).max(symbol + 4),
        }
    }

    /// Lo que queda libre delante de un botón en el sitio que se le ha dado.
    fn pad(&self, field: Field, align: Align, width: u16) -> u16 {
        align.before(width.saturating_sub(self.width(field)))
    }

    fn symbol(&self, field: Field) -> &str {
        let all = &self.app.config.symbols;
        let player = &self.app.player;
        match field {
            Field::Previous => &all.previous,
            Field::Play if player.is_playing() || player.is_loading() || self.song.plays => &all.pause,
            Field::Play => &all.play,
            Field::Next => &all.next,
            Field::Back => &all.back,
            Field::Forward => &all.forward,
            Field::Shuffle => &all.shuffle,
            Field::Repeat if player.repeat == Repeat::One => &all.repeat_one,
            Field::Repeat => &all.repeat,
            Field::Like if self.is_on(field) => &all.like,
            Field::Like => &all.unlike,
            Field::Quieter => &all.quieter,
            Field::Louder => &all.louder,
            Field::Queue => &all.queue,
            Field::Save => &all.save,
            Field::Search => &all.search,
            Field::Menu => &all.menu,
            _ => "",
        }
    }

    /// Los que se encienden y se apagan, apagados se ven menos.
    fn is_on(&self, field: Field) -> bool {
        let player = &self.app.player;
        match field {
            Field::Shuffle => player.queue.is_shuffled(),
            Field::Repeat => player.repeat != Repeat::Off,
            Field::Like => player.track().is_some_and(|track| self.app.library.is_liked(&track.id)),
            _ => true,
        }
    }

    fn style(&self, field: Field) -> Style {
        let theme = self.theme;
        match self.deck.color(field) {
            Some(ink) => ink.style(theme),
            None => match field {
                Field::Title => theme.title(true),
                Field::Total | Field::Left | Field::Place | Field::After | Field::NextLyric => theme.dim(),
                Field::Lyric => theme.lyrics(0.0),
                Field::Icon | Field::Bars => theme.accent(),
                field if field.action().is_some() => {
                    if self.is_on(field) {
                        theme.accent()
                    } else {
                        theme.dim()
                    }
                }
                _ => theme.text(),
            },
        }
    }

    /// Lo que pone un campo de texto.
    fn text(&self, field: Field) -> Cow<'_, str> {
        let (song, player) = (self.song, &self.app.player);
        let total = || song.length.map_or(if song.is_there { "?:??".into() } else { "0:00".into() }, clock);
        match field {
            Field::Title => (&*song.title).into(),
            Field::Artist => (&*song.artist).into(),
            Field::Album => (&*song.album).into(),
            Field::About if song.album.is_empty() => (&*song.artist).into(),
            Field::About => format!("{} · {}", song.artist, song.album).into(),
            Field::State => song.state.into(),
            Field::Icon => song.icon.into(),
            Field::Elapsed => {
                // Con el ancho del total, lo que sigue no se mueve cuando gana una cifra.
                let width = total().len();
                format!("{:>width$}", clock(song.at)).into()
            }
            Field::Total => total().into(),
            Field::Left => match song.length {
                Some(length) => format!("-{}", clock(length.saturating_sub(song.at))).into(),
                None => total().into(),
            },
            Field::Percent => format!("{}%", player.volume).into(),
            Field::Place if player.queue.is_empty() => "0/0".into(),
            Field::Place => format!("{}/{}", player.queue.position() + 1, player.queue.len()).into(),
            Field::After => {
                let next = player.queue.get(player.queue.position() + 1);
                next.map_or("".into(), |track| format!("{} · {}", track.title, track.artist).into())
            }
            Field::Lyric if self.sample => "La línea de la letra que suena".into(),
            Field::NextLyric if self.sample => "y la que viene después".into(),
            Field::Lyric | Field::NextLyric => {
                let now = self.app.clock.get().unwrap_or_else(Instant::now);
                lyrics::one(self.app, now, field == Field::NextLyric).into()
            }
            Field::ShuffleMode => if player.queue.is_shuffled() { "sí" } else { "no" }.into(),
            Field::RepeatMode => player.repeat.label().into(),
            _ => "".into(),
        }
    }

    /// Algo que no es un botón.
    fn field(&self, field: Field, align: Align, place: Rect, buf: &mut Buffer) {
        let app = self.app;
        match field {
            Field::Progress => {
                let done = if self.sample { self.song.done() } else { app.bar.go(self.song.done(), 0.01, app) };
                player::bar(place, buf, (app, self.theme), done, self.deck.color(field));
                if !self.sample {
                    app.touch(place, Hit::Progress);
                }
            }
            Field::Volume => {
                let own = volume::width(app);
                if place.width >= own {
                    let x = place.x + align.before(place.width - own);
                    let line = volume::draw(buf, (app, self.theme), (x, place.y));
                    if !self.sample {
                        app.touch(line, Hit::Volume);
                    }
                }
            }
            Field::Bars => self.bars(place, buf),
            field => {
                let tag = self.deck.is_tag(field);
                if field == Field::Lyric && !tag && !self.sample {
                    let now = app.clock.get().unwrap_or_else(Instant::now);
                    let ink = self.deck.color(field).map(|ink| ink.style(self.theme));
                    if lyrics::follow(place, buf, app, now, (align, self.theme), ink) {
                        return;
                    }
                }
                let text = self.text(field);
                if text.is_empty() {
                    return;
                }
                let style = self.style(field);
                let (style, edge) = if tag { (self.solid(style), 1) } else { (style, 0) };
                let room = place.width.saturating_sub(2 * edge);
                let text = player::sliding(app, &text, room);
                let width = (text.width() as u16).min(room);
                let x = place.x + align.before(room - width);
                if tag {
                    fill(Rect { x, width: width + 2, ..place }, buf, style);
                }
                put(buf, x + edge, place.y, width, &text, style);
            }
        }
    }

    /// Unas letras sobre un color: al revés, para que sirva también el fondo de la terminal.
    fn solid(&self, style: Style) -> Style {
        let theme = self.theme;
        let back = self.back.unwrap_or(theme.background);
        style.bg(back).add_modifier(Modifier::REVERSED)
    }

    /// Un botón, centrado en la fila de `place`.
    fn button(&self, field: Field, place: Rect, buf: &mut Buffer) {
        let (symbol, style) = (self.symbol(field), self.style(field));
        let width = self.width(field).min(self.inner.right().saturating_sub(place.x));
        let place = Rect { width, ..place };
        let (y, right) = (place.y, place.right());
        let middle = |buf: &mut Buffer, style: Style| {
            let wide = (symbol.width() as u16).min(width);
            put(buf, place.x + (width - wide).div_ceil(2), y, wide, symbol, style);
        };
        // Sin sitio encima y debajo, uno de una fila.
        let has_room = y > self.inner.y && y + 1 < self.inner.bottom();
        let mut touched = place;
        match self.deck.shape {
            Shape::Plain => middle(buf, style),
            Shape::Brackets => {
                put(buf, place.x, y, width, &format!("[{}]", " ".repeat(usize::from(width) - 2)), style);
                middle(buf, style);
            }
            Shape::Round if has_room => {
                fill(place, buf, self.solid(style));
                middle(buf, self.solid(style));
                for (y, [first, second, before, last]) in [(y - 1, ["▗", "▟", "▙", "▖"]), (y + 1, ["▝", "▜", "▛", "▘"])]
                {
                    for x in place.x..right {
                        let symbol = match (x - place.x, right - 1 - x) {
                            (0, _) => first,
                            (1, _) => second,
                            (_, 0) => last,
                            (_, 1) => before,
                            _ => "█",
                        };
                        self.ink(buf, (x, y), symbol, style);
                    }
                }
                touched = Rect { y: y - 1, height: 3, ..place };
            }
            Shape::Box if has_room => {
                let set = self.app.config.layout.borders.set();
                for (y, left, line, end) in [
                    (y - 1, set.top_left, set.horizontal_top, set.top_right),
                    (y, set.vertical_left, " ", set.vertical_right),
                    (y + 1, set.bottom_left, set.horizontal_bottom, set.bottom_right),
                ] {
                    for x in place.x..right {
                        let symbol = if x == place.x {
                            left
                        } else if x + 1 == right {
                            end
                        } else {
                            line
                        };
                        self.ink(buf, (x, y), symbol, style);
                    }
                }
                middle(buf, style);
                touched = Rect { y: y - 1, height: 3, ..place };
            }
            Shape::Filled | Shape::Round | Shape::Box => {
                fill(place, buf, self.solid(style));
                middle(buf, self.solid(style));
                self.ink(buf, (place.x, y), "▐", style);
                self.ink(buf, (right - 1, y), "▌", style);
            }
        }
        if let (Some(action), false) = (field.action(), self.sample) {
            self.app.touch(touched, Hit::Do(action));
        }
    }

    /// Una celda con el fondo que tiene el reproductor.
    fn ink(&self, buf: &mut Buffer, at: (u16, u16), symbol: &str, style: Style) {
        let theme = self.theme;
        let back = self.back.unwrap_or(scene::ground(self.app));
        buf[at].set_symbol(symbol).set_style(Style::reset().fg(theme.text).bg(back).patch(style));
    }

    /// Unas barras de una fila. En silencio, una línea.
    fn bars(&self, place: Rect, buf: &mut Buffer) {
        let app = self.app;
        let bars = if self.sample && !app.player.is_playing() {
            super::studio::heard(app, place.width.into(), self.now_seconds())
        } else {
            app.bars()
        };
        if app.player.is_playing() && !self.sample {
            app.flows(Duration::ZERO);
        }
        for i in 0..place.width {
            let at = usize::from(i) * bars.len() / usize::from(place.width);
            let height = bars.get(at).copied().unwrap_or(0.0).clamp(0.0, 1.0);
            let level = ((height * 8.0).round() as usize).clamp(1, 8);
            let style = self.deck.color(Field::Bars).map_or_else(
                || self.theme.visualizer.at(f32::from(i) / f32::from(place.width.max(2) - 1)),
                |ink| ink.style(self.theme),
            );
            buf[(place.x + i, place.y)].set_symbol(LEVELS[level]).set_style(style);
        }
    }

    fn now_seconds(&self) -> f32 {
        self.app.studio().map_or(0.0, |studio| studio.time.as_secs_f32())
    }
}
