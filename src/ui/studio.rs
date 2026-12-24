//! El taller: la lista de diseños o de animaciones y, al lado, el elegido en marcha.

use std::time::{Duration, Instant};

use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

use super::content::wrap;
use super::dialog::{list, popup, tabs};
use super::stage::{self, Effect};
use super::{deck, fill, framed, loader, put, scene, spectrum, split_x, split_y};
use crate::app::{App, ArtRow, Look, Sample, Studio};
use crate::art::Kind;
use crate::design::map::{Room, What};
use crate::design::{Dress, Map, Skin};
use crate::keys::Action;
use crate::layout::{Bars, Listed, Loader, Transition};
use crate::scene::{Scene, hash};

/// Lo que ocupa la lista, y desde qué ancho cabe la muestra a su lado.
const LIST: u16 = 32;
const BESIDE: u16 = 76;
/// En una transición, lo que se ve quieto antes y después, en segundos.
const STILL: [f32; 2] = [0.5, 0.7];

pub fn draw(area: Rect, buf: &mut Buffer, app: &App, studio: &Studio) {
    let theme = &app.config.theme;
    let key = |action| app.config.keys.label(action);
    let hint = format!(
        "{}: usar · {}: editar · {}: otra clase · {}: volver",
        key(Action::Select),
        key(Action::Rename),
        key(Action::SwitchPanel),
        key(Action::Back)
    );
    let size = (area.width.saturating_sub(6).min(112), area.height.saturating_sub(4).min(28));
    let inner = popup(area, buf, app, size, "Taller", &hint);
    let at = Kind::ALL.iter().position(|kind| *kind == studio.kind).unwrap_or(0);
    let (top, rest) = split_y(inner, 2.min(inner.height));
    tabs(top, buf, app, at, Kind::ALL.iter().map(|kind| kind.title()));
    let (names, sample) = if inner.width >= BESIDE {
        split_x(rest, LIST)
    } else {
        split_y(rest, if rest.height < 12 { rest.height } else { rest.height / 2 })
    };
    let count = studio.rows.len();
    list(names, buf, app, (studio.selected, &studio.offset, count), |i| {
        let row = &studio.rows[i];
        let mark = match (app.uses_art(studio.kind, studio.moment, row), row) {
            (true, _) => "✓",
            (_, ArtRow::Own(_)) if studio.kind == Kind::Player => "tuyo",
            (_, ArtRow::Own(_)) => "tuya",
            (_, ArtRow::Example(_)) => "ejemplo",
            _ => "",
        };
        (app.art_name(studio.kind, row).to_owned().into(), mark.into())
    });
    if sample.height < 4 || sample.width < 12 {
        return;
    }
    let (sample, below) = split_y(sample, sample.height - 2);
    let room = framed(sample, buf, app, theme, app.config.layout.borders.set(), false);
    let title = if studio.kind == Kind::Transition {
        format!(" ← {} → ", studio.moment.map_or("En todos los cambios", |moment| Look::Passing(moment).name()))
    } else {
        format!(" {} ", app.art_name(studio.kind, studio.row()).trim_end_matches('…'))
    };
    put(buf, sample.x + 1, sample.y, sample.width - 2, &title, theme.title(false));
    // La muestra va sobre el mismo fondo que tendrá.
    fill(room, buf, Style::new().fg(theme.text).bg(theme.background));
    match &studio.sample {
        Sample::Words => say(room, buf, app, words(studio.kind, studio.row())),
        Sample::Bad(why) => {
            let why = format!("Tiene un error. {why}. Arréglalo en su archivo y guárdalo: se vuelve a probar solo.");
            say(room, buf, app, &why);
        }
        _ => show(room, buf, app, studio),
    }
    for (y, line) in (below.y..below.bottom()).zip(wrap(&about(app, studio), usize::from(below.width) - 2)) {
        put(buf, below.x + 1, y, below.width - 2, line, theme.dim());
    }
}

fn say(area: Rect, buf: &mut Buffer, app: &App, text: &str) {
    let width = area.width.saturating_sub(2);
    for (y, line) in (area.y + 1..area.bottom()).zip(wrap(text, width.into())) {
        put(buf, area.x + 1, y, width, line, app.config.theme.text());
    }
}

/// Lo que hacen las filas que no son un diseño ni una animación.
fn words(kind: Kind, row: &ArtRow) -> &'static str {
    match row {
        ArtRow::New if kind == Kind::Screen => {
            "Escribe un nombre y se abre un archivo de texto con un plano de la pantalla: cada letra es una pieza, \
             como l la lista o r el reproductor, y ocupa lo que ocupe en tu dibujo. Muévelas, quítalas o hazlas más \
             grandes y guárdalo: el resultado se ve aquí al momento."
        }
        ArtRow::New if kind == Kind::Player => {
            "Escribe un nombre y se abre un archivo de texto con un reproductor dibujado: lo que va entre llaves, \
             como {titulo} o {play}, cambia con la música o es un botón. Cambia el dibujo, los colores o la forma de \
             los botones y guárdalo: el resultado se ve aquí al momento."
        }
        ArtRow::Guide if kind.is_design() => {
            "Abre una guía con todo lo que se puede poner: las piezas de la pantalla, los datos y los botones del \
             reproductor, los marcos, los colores y las medidas, con ejemplos para copiar."
        }
        ArtRow::Folder if kind.is_design() => {
            "Tus diseños son los archivos de esa carpeta. Puedes pasárselos a quien quieras, o poner ahí los que te \
             pasen."
        }
        ArtRow::New => {
            "Escribe un nombre y se abre un archivo de texto con una animación sencilla que ya funciona. Cambia el \
             dibujo, los colores o la velocidad y guárdalo: el resultado se ve aquí al momento."
        }
        ArtRow::Guide => {
            "Abre una guía con todo lo que se puede poner en los archivos: dibujos cuadro a cuadro, colores, \
             velocidad, fórmulas y música, con ejemplos para copiar."
        }
        ArtRow::Folder => {
            "Tus animaciones de esta clase son los archivos de esa carpeta. Puedes pasárselos a quien quieras, o \
             poner ahí los que te pasen."
        }
        _ => "Sin nada.",
    }
}

/// Lo que se puede hacer con la elegida.
fn about(app: &App, studio: &Studio) -> String {
    let key = |action| app.config.keys.label(action);
    let edit = key(Action::Rename);
    let text = match studio.row() {
        ArtRow::Own(file) => format!("{file} · {edit}: editar · {}: borrar", key(Action::QueueRemove)),
        ArtRow::Known("classic") => {
            return format!("La del menú: dónde va cada panel se elige en Pantalla. {edit}: hacer la tuya");
        }
        ArtRow::Known("" | "none" | "random" | "skeleton") => return String::new(),
        ArtRow::Known(_) if studio.kind == Kind::Player => {
            format!("Viene incluido. {edit}: hacer el tuyo a partir de él")
        }
        ArtRow::Known(_) => format!("Viene incluida. {edit}: hacer la tuya a partir de ella"),
        ArtRow::Example(_) => format!("Un ejemplo. {edit}: hacer la tuya a partir de él"),
        _ => return String::new(),
    };
    let listens = matches!(&studio.sample, Sample::Own(art) if art.listens()) || studio.listens();
    match listens && !app.player.is_playing() {
        true => format!("{text}. Sin música, aquí se mueve con un ritmo inventado"),
        false => text,
    }
}

fn show(area: Rect, buf: &mut Buffer, app: &App, studio: &Studio) {
    app.busy.set(area);
    let time = studio.time.as_secs_f32();
    let count = spectrum::room(area.width, &app.config.visualizer);
    let bars = heard(app, count, time);
    let key = if let Sample::Known(key) = studio.sample { key } else { "" };
    let own = if let Sample::Own(art) = &studio.sample { Some(art) } else { None };
    if studio.moves(app.clock.get().unwrap_or_else(Instant::now)) {
        match own.filter(|_| matches!(studio.kind, Kind::Scene | Kind::Loader)) {
            Some(art) => app.flow_art(art, time),
            None => app.flows(Duration::ZERO),
        }
    }
    match studio.kind {
        Kind::Player => {
            let Sample::Deck(deck) = &studio.sample else { return };
            let height = deck.height().min(area.height);
            let plain = Skin::new(What::Player, &Dress::default(), &app.config.theme);
            let now = app.clock.get().unwrap_or_else(Instant::now);
            let area = Rect { y: area.y + (area.height - height) / 2, height, ..area };
            deck::draw(area, buf, app, now, (deck, &plain), true);
        }
        Kind::Screen => {
            let Sample::Map(map) = &studio.sample else { return };
            draw_map(area, buf, app, map);
        }
        Kind::Transition => {
            let turn = |effect: &Option<Effect>| {
                effect.as_ref().map_or(0.0, |effect| effect.duration(app).as_secs_f32()) + STILL[0] + STILL[1]
            };
            let known = find::<Transition>(key).filter(|effect| *effect != Transition::Random);
            let mut effect = own.cloned().map(Effect::Own).or(known.map(Effect::Known));
            // Todas duran lo mismo salvo que digan otra cosa: vale para saber por cuál va.
            let length = turn(&effect.clone().or(Some(Effect::Known(Transition::Wipe))));
            let round = (time / length) as u32;
            if effect.is_none() {
                let known = &Transition::ALL[2..];
                effect = Some(Effect::Known(known[hash(round, 7) as usize % known.len()].0));
            }
            let Some(effect) = effect else { return };
            let spent = time - round as f32 * length - STILL[0];
            let done = spent / effect.duration(app).as_secs_f32();
            let first = round % 2 == 1;
            page(area, buf, app, first);
            let old: Vec<Cell> = area.positions().map(|at| buf[at].clone()).collect();
            if done < 0.0 {
                return;
            }
            fill(area, buf, Style::new().fg(app.config.theme.text).bg(app.config.theme.background));
            page(area, buf, app, !first);
            if done < 1.0 {
                stage::mix(&effect, done, (area, old), buf, app, &bars);
            }
        }
        Kind::Scene => {
            let options = &app.config.scene;
            let size = (area.width, area.height);
            let scene = Scene::new(key, options.density, &options.characters, options.dots);
            let view = match own {
                Some(art) => {
                    let live = art.at(size, app.speed_of(art), app.moment(time, &bars));
                    scene::View::Own(Box::new(live))
                }
                None => scene::View::Known(scene.at(size, time)),
            };
            scene::paint(area, buf, app, (None, app.config.theme.background), view);
        }
        Kind::Loader => {
            const TEXT: &str = "Cargando";
            let shown = match own {
                Some(art) => loader::own(art, area, buf, app, (time, &bars), TEXT),
                None => find(key).and_then(|loader: Loader| loader::known(loader, area, buf, app, time, TEXT)),
            };
            if shown.is_none() {
                say(area, buf, app, "Es más grande que esta muestra. Se verá si cabe en la lista.");
            }
        }
        Kind::Bars => {
            // Con la altura que tienen en la pantalla.
            let height = app.config.visualizer.height.min(area.height);
            let area = Rect { y: area.y + (area.height - height) / 2, height, ..area };
            match own {
                Some(art) => spectrum::own_bars(art, area, buf, app, &app.config.theme, &bars, time),
                None => spectrum::bars(find(key).unwrap_or(Bars::Bars), area, buf, app, &app.config.theme, &bars),
            }
        }
    }
}

/// El plano de una pantalla, en pequeño: cada pieza, un cuadro con su nombre.
fn draw_map(area: Rect, buf: &mut Buffer, app: &App, map: &Map) {
    let theme = &app.config.theme;
    // Como se vería en la pantalla que hay, encogido.
    let screen = Rect { x: 0, y: 0, width: buf.area.width, height: buf.area.height };
    let skins: Vec<Skin> = map.slots.iter().map(|slot| Skin::new(slot.what, &slot.dress, theme)).collect();
    let rooms: Vec<Room> =
        skins.iter().map(|skin| Room { width: skin.width, height: skin.height, least: Some((1, 1)) }).collect();
    let places = map.place(screen, &rooms, |at, _| match skins[at].what {
        // A escala, una fila no se vería.
        What::Player => Some(6),
        What::Visualizer | What::Search | What::Keys | What::Words | What::Now => Some(4),
        _ => None,
    });
    let Some(places) = places else {
        return say(area, buf, app, "No cabe en una ventana de este tamaño: aquí se verá la de siempre.");
    };
    let scale = |at: u16, from: u16, to: u16| (u32::from(at) * u32::from(to) / u32::from(from.max(1))) as u16;
    for (skin, place) in skins.iter().zip(places) {
        let (x, right) = (scale(place.x, screen.width, area.width), scale(place.right(), screen.width, area.width));
        let (y, end) = (scale(place.y, screen.height, area.height), scale(place.bottom(), screen.height, area.height));
        let place = Rect { x: area.x + x, y: area.y + y, width: right - x, height: end - y };
        if place.width < 2 || place.height == 0 {
            continue;
        }
        let (theme, is_list) = (skin.theme(theme), skin.what == What::List);
        if skin.has_background {
            fill(place, buf, Style::new().fg(theme.text).bg(theme.background));
        }
        let inner = if place.height < 3 {
            place
        } else {
            // Las que van sin marco también se distinguen aquí.
            let own = skin.borders.as_ref().unwrap_or(&app.config.layout.borders);
            let set = if own.name == "none" { ratatui::symbols::border::PLAIN } else { own.set() };
            framed(place, buf, app, theme, set, is_list)
        };
        let name = skin.what.about();
        let (width, style) =
            ((name.width() as u16).min(inner.width), if is_list { theme.accent() } else { theme.dim() });
        let at = (inner.x + (inner.width - width) / 2, inner.y + inner.height.saturating_sub(1) / 2);
        put(buf, at.0, at.1, width, name, style);
    }
}

fn find<T: Listed>(key: &str) -> Option<T> {
    T::ALL.iter().find(|(_, name, _)| *name == key).map(|(option, ..)| *option)
}

/// Las barras de lo que suena o, si no suena nada, unas inventadas.
pub fn heard(app: &App, count: usize, time: f32) -> Vec<f32> {
    let real = app.bars();
    if app.player.is_playing() && !real.is_empty() {
        return (0..count).map(|i| real[i * real.len() / count]).collect();
    }
    // Un golpe de graves dos veces por segundo, y lo demás a su aire.
    let beat = (1.0 - (time * 2.0).fract()).powi(2);
    let one = |i: usize| {
        let place = i as f32 / count.max(1) as f32;
        let wave = (time * 2.3 + place * 9.0).sin() * (time * 1.7 - place * 23.0).cos();
        let low = beat * (1.0 - place * 3.0).max(0.0);
        ((0.35 + 0.4 * wave) * (1.0 - 0.4 * place) + 0.6 * low).clamp(0.02, 1.0)
    };
    (0..count).map(one).collect()
}

/// Una pantalla de mentira, para pasar de una a otra.
fn page(area: Rect, buf: &mut Buffer, app: &App, first: bool) {
    const FIRST: [&str; 5] = ["Una canción cualquiera", "La de siempre", "Otra más", "Esa que te gusta", "La última"];
    const SECOND: [&str; 5] = ["Algo distinto", "Canción nueva", "La que suena ahora", "Una muy larga", "El final"];
    let theme = &app.config.theme;
    let (title, songs) = if first { ("DESPUÉS", SECOND) } else { ("ANTES", FIRST) };
    let width = area.width.saturating_sub(4);
    let left = area.x + 2;
    put(buf, left + (width.saturating_sub(title.width() as u16)) / 2, area.y, width, title, theme.title(true));
    for (i, y) in (area.y + 2..area.bottom()).enumerate() {
        let name = songs[i % songs.len()];
        let time = format!("{}:{:02}", 2 + i % 3, (i * 17 + if first { 8 } else { 21 }) % 60);
        let style = if i == 1 { theme.accent() } else { theme.text() };
        put(buf, left, y, width, &format!("{:>2}  {name}", i + 1), style);
        put(buf, area.right().saturating_sub(6), y, 4, &time, theme.dim());
    }
}
