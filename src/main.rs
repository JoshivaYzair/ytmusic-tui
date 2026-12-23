use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Instant;
use std::{env, io, mem, thread};

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ytmusic_tui::account::{self, Google, Service, browser};
use ytmusic_tui::app::App;
use ytmusic_tui::audio::{self, Engine};
use ytmusic_tui::config::{self, Config};
use ytmusic_tui::library::Library;
use ytmusic_tui::ui::{self, margin};
use ytmusic_tui::youtube::{self, Client, Reply};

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
    let config = match &path {
        Some(path) => Config::load(path)?,
        None => Config::parse("")?,
    };
    // Todo lo que guarda la aplicación está en la misma carpeta.
    let library = Library::open(path.as_ref().map(|p| p.with_file_name("library")));
    // Restaura la terminal al salir y también si hay un pánico.
    ratatui::try_init()
        .and_then(|terminal| {
            let result = margin::set(config.theme.background)
                .and_then(|()| run(terminal, App::new(config, library), path.as_deref()));
            let _ = margin::reset();
            ratatui::restore();
            result
        })
        .map_err(|e| format!("terminal: {e}"))
}

enum Message {
    Terminal(io::Result<Event>),
    Network(Reply),
    Audio(audio::Reply),
    Account(account::Reply),
}

/// Duerme hasta que llega un evento o, si algo suena, hasta que cambia el tiempo mostrado o toca
/// otro fotograma del visualizador. Parado o en pausa no despierta nunca por su cuenta.
fn run(mut terminal: DefaultTerminal, mut app: App, config: Option<&Path>) -> io::Result<()> {
    // Capacidad 32: mantener una tecla pulsada no acumula memoria.
    let (tx, rx) = mpsc::sync_channel(32);
    let (jobs, inbox) = mpsc::channel();
    let client = Arc::new(Client::default());
    // La salida de sonido no puede esperar: si el canal está lleno, lo intenta más tarde.
    let news = tx.clone();
    let engine = Engine::new(client.clone(), app.player.volume, move |r| news.try_send(Message::Audio(r)).is_ok())?;
    // El hilo de la cuenta se crea la primera vez que hace falta.
    let mut service: Option<Service> = None;
    let news = tx.clone();
    app.account = account::is_connected(&Google::default());
    let (pages, replies) = (app.config.cache.pages, tx.clone());
    thread::Builder::new()
        .name("red".into())
        .stack_size(512 * 1024)
        .spawn(move || youtube::serve(&client, &inbox, pages, |r| replies.send(Message::Network(r)).is_ok()))?;
    thread::Builder::new().name("teclado".into()).stack_size(128 * 1024).spawn(move || {
        // El bucle acaba con el proceso o cuando nadie escucha.
        loop {
            let ev = event::read();
            let failed = ev.is_err();
            if tx.send(Message::Terminal(ev)).is_err() || failed {
                break;
            }
        }
    })?;

    let mut background = app.config.theme.background;
    let mut redraw = true;
    loop {
        for setting in mem::take(&mut app.unsaved) {
            if let Some(Err(e)) = config.map(|path| config::save(path, &setting)) {
                app.notice = Some(format!("El cambio no se ha podido guardar: {e}"));
            }
        }
        for link in mem::take(&mut app.links) {
            if let Err(e) = browser::open(&link) {
                app.notice = Some(format!("No se ha podido abrir el navegador: {e}"));
            }
        }
        for job in app.accounts.drain(..) {
            let service = match &mut service {
                Some(service) => service,
                none => {
                    let news = news.clone();
                    none.insert(Service::new(Google::default(), move |r| news.send(Message::Account(r)).is_ok())?)
                }
            };
            service.run(job);
        }
        if app.quit {
            break;
        }
        if background != app.config.theme.background {
            background = app.config.theme.background;
            margin::set(background)?;
        }
        let now = Instant::now();
        redraw |= app.animate(now, |out| engine.listen(out));
        if redraw {
            terminal.draw(|frame| ui::draw(frame, &app, now))?;
        }
        redraw = false;
        for job in app.outbox.drain(..) {
            jobs.send(job).map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        app.player.outbox.drain(..).for_each(|command| engine.run(command));
        let wait = app.next_update(now);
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
            redraw |= match ev {
                Message::Network(reply) => app.receive(reply),
                Message::Audio(reply) => app.hear(reply, Instant::now()),
                Message::Account(reply) => app.hear_account(reply),
                // Windows también avisa al soltar la tecla.
                Message::Terminal(ev) => match ev? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => app.key(&key, Instant::now()),
                    Event::Resize(..) => true,
                    _ => false,
                },
            };
            if app.quit {
                break;
            }
        }
        // Una tecla sin efecto no puede tapar un cambio de tiempo que ya tocaba.
        redraw |= wait.is_some_and(|w| now.elapsed() >= w);
    }
    // Un cambio en la cuenta pedido justo antes de salir también llega.
    if let Some(service) = service {
        service.finish();
    }
    Ok(())
}
