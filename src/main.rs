use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Instant;
use std::{env, io, thread};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ytmusic_tui::app::App;
use ytmusic_tui::config::{self, Config};
use ytmusic_tui::ui;

const USAGE: &str = "\
Uso: ytmusic-tui [--config ARCHIVO]

  --config ARCHIVO   usa este archivo de configuración
  --config-path      muestra dónde está la configuración
  -V, --version      muestra la versión
  -h, --help         muestra esta ayuda";

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ytmusic-tui: {e}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), String> {
    let mut path = config::default_path();
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--config") => path = Some(args.next().map(PathBuf::from).ok_or("--config necesita un archivo")?),
            Some("--config-path") => {
                println!("{}", path.ok_or("no se encuentra la carpeta de configuración")?.display());
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("ytmusic-tui {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => return Err(format!("argumento desconocido: {}\n\n{USAGE}", arg.display())),
        }
    }
    let config = match path {
        Some(path) => Config::load(&path)?,
        None => Config::parse("")?,
    };
    // Restaura la terminal al salir y también si hay un pánico.
    ratatui::try_init()
        .and_then(|terminal| {
            let result = run(terminal, App::new(config));
            ratatui::restore();
            result
        })
        .map_err(|e| format!("terminal: {e}"))
}

/// Duerme hasta que llega un evento o, si algo suena, hasta que cambia el tiempo mostrado.
/// Parado o en pausa no despierta nunca por su cuenta.
fn run(mut terminal: DefaultTerminal, mut app: App) -> io::Result<()> {
    // Capacidad 32: mantener una tecla pulsada no acumula memoria.
    let (tx, rx) = mpsc::sync_channel(32);
    thread::Builder::new().name("teclado".into()).stack_size(128 * 1024).spawn(move || {
        // El bucle acaba con el proceso o cuando nadie escucha.
        loop {
            let ev = event::read();
            let failed = ev.is_err();
            if tx.send(ev).is_err() || failed {
                break;
            }
        }
    })?;

    let mut redraw = true;
    while !app.quit {
        let now = Instant::now();
        app.tick(now);
        if redraw {
            terminal.draw(|frame| ui::draw(frame, &app, now))?;
        }
        redraw = false;
        let wait = app.player.next_update(now);
        let first = match wait {
            None => rx.recv().map_err(|_| io::ErrorKind::BrokenPipe)?,
            Some(wait) => match rx.recv_timeout(wait) {
                Ok(ev) => ev,
                Err(RecvTimeoutError::Timeout) => {
                    redraw = true;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(io::ErrorKind::BrokenPipe.into()),
            },
        };
        // Todo lo que ya esté esperando se atiende con un solo dibujo.
        for ev in std::iter::once(first).chain(rx.try_iter()) {
            redraw |= match ev? {
                // Windows también avisa al soltar la tecla.
                Event::Key(key) if key.kind != KeyEventKind::Release => app.key(&key, Instant::now()),
                Event::Resize(..) => true,
                _ => false,
            };
            if app.quit {
                break;
            }
        }
        // Una tecla sin efecto no puede tapar un cambio de tiempo que ya tocaba.
        redraw |= wait.is_some_and(|w| now.elapsed() >= w);
    }
    Ok(())
}
