//! Lo que se ve mientras carga una sección: un dibujo hecho con letras en el centro del panel.

use std::f32::consts::TAU;
use std::time::Duration;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use super::{fill, put};
use crate::app::App;
use crate::art::Art;
use crate::layout::{Loader, Pick};

/// Lo que se ha dibujado, o nada si no cabe o no hay que dibujarlo.
pub fn draw(area: Rect, buf: &mut Buffer, app: &App, text: &str) -> Option<()> {
    let animations = &app.config.animations;
    if !animations.enabled {
        return None;
    }
    let time = app.time();
    match &animations.loader {
        Pick::Known(loader) => {
            known(*loader, area, buf, app, time, text)?;
            app.flows(Duration::ZERO);
        }
        Pick::File(file) => {
            let art = app.art(file)?;
            own(art, area, buf, app, (time, &app.bars()), text)?;
            app.flow_art(art, time);
        }
    }
    Some(())
}

/// Uno de los que vienen incluidos, cuando lleva `time` segundos.
pub fn known(loader: Loader, area: Rect, buf: &mut Buffer, app: &App, time: f32, text: &str) -> Option<()> {
    if loader == Loader::Skeleton {
        skeleton(area, buf, app, time);
        return Some(());
    }
    let lines = lines(loader, app, time)?;
    let width = lines.iter().map(|line| line.width()).max()? as u16;
    let at = room(area, buf, app, (width, lines.len() as u16), text)?;
    for (y, line) in (at.y..).zip(&lines) {
        put(buf, at.x, y, width, line, app.config.theme.accent());
    }
    Some(())
}

/// Uno de la persona.
pub fn own(art: &Art, area: Rect, buf: &mut Buffer, app: &App, (time, bars): (f32, &[f32]), text: &str) -> Option<()> {
    let at = room(area, buf, app, art.size, text)?;
    let mut live = art.at(art.size, app.speed_of(art), app.moment(time, bars));
    for cell in at.positions() {
        if let Some(ink) = live.ink(cell.x - at.x, cell.y - at.y) {
            buf[cell].set_char(ink.symbol).set_style(ink.color.unwrap_or(app.config.theme.accent()));
        }
    }
    Some(())
}

/// El sitio de un dibujo de este tamaño, si cabe, con el texto debajo.
fn room(area: Rect, buf: &mut Buffer, app: &App, (width, height): (u16, u16), text: &str) -> Option<Rect> {
    if width > area.width || height + 2 > area.height {
        return None;
    }
    let at = Rect { x: area.x + (area.width - width) / 2, y: area.y + (area.height - height - 2) / 2, width, height };
    let long = (text.width() as u16).min(area.width);
    put(buf, area.x + (area.width - long) / 2, at.bottom() + 1, long, text, app.config.theme.dim());
    Some(at)
}

fn lines(loader: Loader, app: &App, time: f32) -> Option<Vec<String>> {
    Some(match loader {
        Loader::None | Loader::Skeleton => return None,
        Loader::Own => {
            let animations = &app.config.animations;
            let frames = &animations.loader_frames;
            let frame = frames.get((time * animations.symbols_speed as f32).round() as usize % frames.len().max(1))?;
            frame.lines().map(String::from).collect()
        }
        Loader::Cassette => cassette(time),
        Loader::Vinyl => vinyl(time),
        Loader::Equalizer => equalizer(time),
        Loader::Wave => wave(time),
        Loader::Radar => radar(time),
    })
}

/// Unos segundos de uno de los que vienen incluidos, escritos como los de la persona para hacer otro a partir
/// de él.
pub fn written(loader: Loader, app: &App) -> Option<String> {
    const FPS: u32 = 8;
    const SECONDS: u32 = 4;
    let (fps, frames) = if loader == Loader::Own {
        (app.config.animations.symbols_speed, app.config.animations.loader_frames.clone())
    } else {
        let one = |i| Some(lines(loader, app, i as f32 / FPS as f32)?.join("\n"));
        (FPS, (0..FPS * SECONDS).map(one).collect::<Option<Vec<String>>>()?)
    };
    let text = "# Cada dibujo es un cuadro, y cada --- empieza otro.";
    Some(format!("{text}\nfps = {fps}\n===\n{}\n", frames.join("\n---\n")))
}

/// Las dos ruedas giran, y la cinta pasa de una a otra.
fn cassette(time: f32) -> Vec<String> {
    let reel = ["|", "/", "-", "\\"][(time * 6.0) as usize % 4];
    let done = (time * 1.5) as usize % 13;
    let tape = format!("{}{}", "=".repeat(done), "-".repeat(12 - done));
    vec![
        " .------------------------. ".into(),
        " |  ____________________  | ".into(),
        " | |                    | | ".into(),
        format!(" | |  ({reel})  ______  ({reel})  | | "),
        " | |____________________| | ".into(),
        format!(" |  A   {tape}    | "),
        " |     __________________ | ".into(),
        " |    / o   ____   o  \\   | ".into(),
        " '---/______|__|_______\\--' ".into(),
    ]
}

/// Un disco que gira: se ve por el brillo, que da vueltas.
fn vinyl(time: f32) -> Vec<String> {
    const RADIUS: i32 = 5;
    let turn = time * 0.55 * TAU;
    let cell = |x: i32, y: i32| {
        let (dx, dy) = (x as f32 / 2.0, y as f32);
        let far = dx.hypot(dy);
        // Dos brillos, uno enfrente del otro.
        let shine = (dy.atan2(dx) * 2.0 - turn * 2.0).cos() > 0.75;
        match far {
            ..0.6 => 'o',
            ..1.9 => {
                if (dy.atan2(dx) - turn).cos() > 0.6 {
                    '*'
                } else {
                    ' '
                }
            }
            ..2.4 => '#',
            ..4.9 => {
                if shine {
                    '/'
                } else if far as i32 % 2 == 0 {
                    ':'
                } else {
                    '.'
                }
            }
            ..5.5 => '@',
            _ => ' ',
        }
    };
    (-RADIUS..=RADIUS).map(|y| (-2 * RADIUS - 1..=2 * RADIUS + 1).map(|x| cell(x, y)).collect()).collect()
}

fn equalizer(time: f32) -> Vec<String> {
    const ROWS: usize = 6;
    let height = |bar: usize| {
        let bar = bar as f32;
        let level = (time * 4.1 + bar * 0.9).sin() + (time * 6.7 + bar * 2.3).sin() + 2.0;
        (level / 4.0 * ROWS as f32).round().max(1.0) as usize
    };
    let row = |row: usize| (0..12).map(|bar| if height(bar) >= ROWS - row { "## " } else { "   " }).collect::<String>();
    (0..ROWS).map(row).chain([" -".repeat(18)]).collect()
}

fn wave(time: f32) -> Vec<String> {
    const SIZE: (usize, usize) = (40, 7);
    let line = |x: usize, speed: f32, long: f32| {
        // Más alta en el centro.
        let tall = (x as f32 / (SIZE.0 - 1) as f32 * TAU / 2.0).sin() * 3.0;
        (3.0 + (x as f32 * long + time * speed).sin() * tall).round() as usize
    };
    let symbol = |x: usize, y: usize| match y {
        _ if y == line(x, 3.0, 0.17) => '*',
        _ if y == line(x, 2.0, 0.25) => '.',
        _ => ' ',
    };
    (0..SIZE.1).map(|y| (0..SIZE.0).map(|x| symbol(x, y)).collect()).collect()
}

fn radar(time: f32) -> Vec<String> {
    const RADIUS: i32 = 5;
    let turn = time * 0.4 * TAU;
    let cell = |x: i32, y: i32| {
        let (dx, dy) = (x as f32 / 2.0, y as f32);
        let far = dx.hypot(dy);
        // Lo que hace que ha pasado la aguja, en vueltas.
        let ago = (turn - dy.atan2(dx)).rem_euclid(TAU) / TAU;
        match (far, ago) {
            (..0.6, _) => '+',
            (5.6.., _) => ' ',
            (4.8.., _) => 'o',
            (_, ..0.04) => '#',
            (_, ..0.10) => '+',
            (_, ..0.2) => '-',
            (_, ..0.32) => '.',
            _ => ' ',
        }
    };
    (-RADIUS..=RADIUS).map(|y| (-2 * RADIUS - 1..=2 * RADIUS + 1).map(|x| cell(x, y)).collect()).collect()
}

/// Las filas que van a aparecer, en gris, con un brillo que las recorre.
fn skeleton(area: Rect, buf: &mut Buffer, app: &App, time: f32) {
    let theme = &app.config.theme;
    let covers = app.config.ui.list_covers.max(1);
    let shine = (time * 40.0) % (f32::from(area.width) * 1.6);
    for (i, y) in (area.y + 1..area.bottom()).step_by(usize::from(covers)).enumerate() {
        // Cada una con su largo, siempre el mismo.
        let long = |part: u32, most: u16| (f32::from(most) * (0.45 + 0.5 * crate::scene::unit(i as u32, part))) as u16;
        let half = area.width / 2;
        let cover = if covers > 1 { 2 * covers + 1 } else { 0 };
        let line = y + (covers - 1) / 2;
        if line >= area.bottom() {
            break;
        }
        let texts = [(area.x + 1 + cover, long(1, half.saturating_sub(cover + 2))), (area.x + half, long(2, half / 2))];
        for (x, width) in texts {
            for x in x..(x + width).min(area.right()) {
                let near = (f32::from(x - area.x) + f32::from(line - area.y) - shine).abs() < 5.0;
                buf[(x, line)].set_symbol(if near { "▒" } else { "░" }).set_style(theme.dim());
            }
        }
        if covers > 1 {
            let place = Rect { x: area.x + 1, y, width: 2 * covers, height: covers - 1 }.intersection(area);
            fill(place, buf, theme.dim());
            place.positions().for_each(|at| {
                buf[at].set_symbol("░");
            });
        }
    }
}
