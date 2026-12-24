use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Instant;
use std::{env, io, mem, thread};

use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{self, Event, KeyEventKind, MouseEventKind};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::SetTitle;
use ytmusic_tui::account::{self, Google, Service, browser};
use ytmusic_tui::app::{App, Dialog};
use ytmusic_tui::audio::{self, Engine};
use ytmusic_tui::closing;
use ytmusic_tui::config::{self, Config};
use ytmusic_tui::ground::Ground;
use ytmusic_tui::library::Library;
use ytmusic_tui::lyrics;
use ytmusic_tui::media;
use ytmusic_tui::output::Output;
use ytmusic_tui::picker;
use ytmusic_tui::pictures;
use ytmusic_tui::shades::Shades;
use ytmusic_tui::sixel;
use ytmusic_tui::timer::Timer;
use ytmusic_tui::ui::{self, margin};
use ytmusic_tui::window::{self, Place};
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
            // Las usa la propia aplicación.
            Some(window::FLAG) => window::opened(),
            Some(picker::FLAG) => {
                print!("{}", picker::show().unwrap_or_default());
                return Ok(());
            }
            _ => return Err(format!("argumento desconocido: {}\n\n{USAGE}", arg.display())),
        }
    }
    let mut problem = None;
    let config = match &path {
        // Con un error se abre igual y se explica: en Windows, la ventana de un programa que termina
        // se cierra antes de poder leer nada.
        Some(path) => match Config::load(path) {
            Err(e) => {
                problem = Some(e);
                Config::without(path)?
            }
            config => config?,
        },
        None => Config::parse("")?,
    };
    // Todo lo que guarda la aplicación está en la misma carpeta.
    let library = Library::open(path.as_ref().map(|p| p.with_file_name("library")));
    let mut app = App::new(config, library);
    app.place = window::place();
    if app.config.window.own && app.place != Place::Own {
        match window::open(&app.style()) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => app.notice = Some(format!("No se ha podido abrir la ventana propia: {e}")),
        }
    }
    if let (Some(e), Some(folder)) = (problem, path.as_ref().and_then(|p| p.parent())) {
        let text = format!(
            "{e} · Mientras tanto se usan los valores por defecto. El archivo está en {}; al arreglarlo, los cambios \
             se aplican solos.",
            folder.display()
        );
        app.dialog = Some(Dialog::Message { title: "Tu configuración tiene un error", text });
    }
    // Restaura la terminal al salir y también si hay un pánico.
    ratatui::try_init()
        .and_then(|_| {
            // También si hay un pánico: si no, cada clic escribiría letras en la terminal.
            let hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                let _ = watch_mouse(false);
                hook(info);
            }));
            let result = watch_focus(true).and_then(|()| run(&mut app));
            if result.is_err() {
                // La terminal puede haberse ido sin avisar.
                app.keep_now(Instant::now());
            }
            let _ = watch_mouse(false);
            let _ = watch_focus(false);
            let _ = margin::reset();
            window::restore();
            ratatui::restore();
            result
        })
        .map_err(|e| format!("terminal: {e}"))
}

/// Pide a la terminal que avise al volver a ella, para aplicar los cambios de la configuración.
/// En Windows avisa siempre.
#[cfg(windows)]
fn watch_focus(_: bool) -> io::Result<()> {
    Ok(())
}

#[cfg(not(windows))]
fn watch_focus(on: bool) -> io::Result<()> {
    use ratatui::crossterm::event::{DisableFocusChange, EnableFocusChange};
    if !on {
        return execute!(io::stdout(), DisableFocusChange);
    }
    // Si no se retira, los avisos se escribirían en la terminal como texto.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableFocusChange);
        hook(info);
    }));
    execute!(io::stdout(), EnableFocusChange)
}

/// Pide a la terminal los clics, la rueda y lo que se arrastra. Los movimientos sueltos no: despertarían a la
/// aplicación para nada.
fn watch_mouse(on: bool) -> io::Result<()> {
    use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
    if cfg!(windows) {
        // La consola los manda todos, y no hay otra forma.
        return if on {
            execute!(io::stdout(), EnableMouseCapture)
        } else {
            execute!(io::stdout(), DisableMouseCapture)
        };
    }
    let mode = if on { 'h' } else { 'l' };
    write!(io::stdout(), "\x1b[?1000{mode}\x1b[?1002{mode}\x1b[?1006{mode}")?;
    io::stdout().flush()
}

enum Message {
    Terminal(io::Result<Event>),
    Network(Reply),
    Audio(audio::Reply),
    Account(account::Reply),
    Picture(pictures::Reply),
    Lyrics(lyrics::Reply),
    /// Un botón multimedia, del teclado o de los auriculares.
    Media(media::Press),
    /// Se va a cerrar la ventana de la terminal.
    Closing,
    /// La imagen que se ha elegido en el equipo, si se ha elegido alguna.
    Browsed(io::Result<Option<PathBuf>>),
}

/// Duerme hasta que llega un evento o, si algo suena, hasta que cambia el tiempo mostrado o toca
/// otro fotograma del visualizador. Parado o en pausa no despierta nunca por su cuenta.
fn run(app: &mut App) -> io::Result<()> {
    let mut out = Output::default();
    let mut terminal = Terminal::new(CrosstermBackend::new(out.clone()))?;
    let mut background = app.config.theme.background;
    // Antes de cambiarle el fondo, que diga cuál es el suyo.
    sixel::ask(&format!("{}{}", sixel::QUESTION, Shades::question()))?;
    margin::set(background)?;
    // Lo primero, que se vea algo; la respuesta puede tardar.
    out.frame(|_| terminal.draw(|frame| ui::draw(frame, app, Instant::now())).map(drop))?;
    if let Some(answer) = sixel::answer() {
        app.pictures.cell = sixel::understand(&answer);
        app.shades = Shades::new(&answer);
    }
    let mut images_shown = sixel::Screen::default();
    let mut ground = Ground::default();
    // Capacidad 32: mantener una tecla pulsada no acumula memoria.
    let (tx, rx) = mpsc::sync_channel(32);
    let (jobs, inbox) = mpsc::channel();
    let client = Arc::new(Client::default());
    // La salida de sonido no puede esperar: si el canal está lleno, lo intenta más tarde.
    let news = tx.clone();
    let engine = Engine::new(client.clone(), app.player.volume, move |r| news.try_send(Message::Audio(r)).is_ok())?;
    // El hilo de la cuenta se crea la primera vez que hace falta.
    let mut service: Option<Service> = None;
    // El de las imágenes, también.
    let mut pictures = None;
    // El de las teclas multimedia, con la primera canción. Lo último es lo que se le ha dicho.
    let (mut controls, mut on_air) = (None, None);
    // Y el de las letras.
    let mut singer = None;
    let images = client.clone();
    let last = tx.clone();
    closing::watch(move || drop(last.send(Message::Closing)))?;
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

    if app.place != Place::Terminal {
        execute!(io::stdout(), SetTitle("YouTube Music"))?;
    }
    // Antes ha tenido que contestar la terminal: las respuestas y los clics llegan por el mismo sitio.
    let mut mouse = false;
    let mut timer = Timer::default();
    let mut redraw = true;
    // La música sigue en otra ventana.
    let mut moved = false;
    loop {
        if mem::take(&mut app.restyle)
            && let Err(e) = window::apply(app.place, &app.style())
        {
            app.notice = Some(format!("No se ha podido cambiar la ventana: {e}"));
        }
        if mem::take(&mut app.reopen) {
            app.notice = Some("Abriendo la ventana…".into());
            out.frame(|_| terminal.draw(|frame| ui::draw(frame, app, Instant::now())).map(drop))?;
            app.notice = None;
            // La que se abre sigue por donde va esta.
            app.keep_now(Instant::now());
            match window::open(&app.style()) {
                Ok(opened) => (app.quit, moved) = (app.quit || opened, opened),
                Err(e) => app.notice = Some(format!("No se ha podido abrir la ventana propia: {e}")),
            }
            redraw = true;
        }
        if mem::take(&mut app.forget)
            && let Err(e) = window::forget()
        {
            app.notice = Some(format!("No se ha podido quitar el perfil: {e}"));
        }
        if mem::take(&mut app.browse) {
            let news = news.clone();
            // Puede estar abierto mucho rato: la música y la pantalla siguen.
            thread::Builder::new().name("elegir".into()).stack_size(128 * 1024).spawn(move || {
                let _ = news.send(Message::Browsed(picker::ask()));
            })?;
        }
        for link in mem::take(&mut app.links) {
            if let Err(e) = browser::open(&link) {
                app.notice = Some(format!("No se ha podido abrir el navegador: {e}"));
            }
        }
        if let Some(Err(e)) = app.edit.take().map(|file| browser::edit(&file)) {
            app.notice = Some(format!("No se ha podido abrir el editor: {e}"));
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
        if background != app.margin() {
            background = app.margin();
            margin::set(background)?;
        }
        if mouse != app.config.ui.mouse {
            mouse = app.config.ui.mouse;
            watch_mouse(mouse)?;
        }
        let now = Instant::now();
        redraw |= app.animate(now, |out| engine.listen(out));
        if redraw {
            out.frame(|out| {
                let drawn = terminal.draw(|frame| ui::draw(frame, app, now))?;
                images_shown.update(drawn.buffer, app.pictures.placed.take(), out)?;
                ground.update(drawn.buffer, app.still_background(), app.is_changing(), now, out)
            })?;
        }
        redraw = false;
        for wanted in app.ask_pictures() {
            let jobs = match &mut pictures {
                Some(jobs) => jobs,
                none => {
                    let (jobs, inbox) = mpsc::channel();
                    let (client, news) = (images.clone(), news.clone());
                    let work = move || pictures::serve(&client, &inbox, |r| news.send(Message::Picture(r)).is_ok());
                    thread::Builder::new().name("imágenes".into()).stack_size(512 * 1024).spawn(work)?;
                    none.insert(jobs)
                }
            };
            jobs.send(wanted).map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        if let Some(wanted) = app.ask_lyrics() {
            let jobs = match &mut singer {
                Some(jobs) => jobs,
                none => {
                    let (jobs, inbox) = mpsc::channel();
                    let news = news.clone();
                    let work = move || {
                        lyrics::serve(&lyrics::Client::default(), &inbox, |r| news.send(Message::Lyrics(r)).is_ok());
                    };
                    thread::Builder::new().name("letras".into()).stack_size(512 * 1024).spawn(work)?;
                    none.insert(jobs)
                }
            };
            jobs.send(wanted).map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        for job in app.outbox.drain(..) {
            jobs.send(job).map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        let now_on_air = app.on_air().filter(|_| media::SUPPORTED);
        if now_on_air != on_air {
            on_air.clone_from(&now_on_air);
            let controls = match &mut controls {
                Some(controls) => controls,
                none => {
                    let news = news.clone();
                    none.insert(media::Controls::new(move |press| drop(news.send(Message::Media(press))))?)
                }
            };
            controls.show(now_on_air);
        }
        app.player.look_ahead();
        app.player.outbox.drain(..).for_each(|command| engine.run(command));
        timer.set(app.is_moving());
        let wait = [app.next_update(now), ground.next(now)].into_iter().flatten().min();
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
                Message::Picture(reply) => app.picture(reply),
                Message::Lyrics(reply) => app.sing(reply),
                Message::Media(press) => app.media(press, Instant::now()),
                Message::Closing => {
                    app.quit = true;
                    false
                }
                Message::Browsed(image) => {
                    match image {
                        Ok(Some(image)) => app.browsed(&image),
                        Ok(None) => {}
                        Err(e) => app.notice = Some(format!("No se ha podido elegir la imagen: {e}")),
                    }
                    true
                }
                // Windows también avisa al soltar la tecla.
                Message::Terminal(ev) => match ev? {
                    Event::Key(key) if key.kind != KeyEventKind::Release => app.key(&key, Instant::now()),
                    Event::Mouse(ev) if ev.kind != MouseEventKind::Moved => app.mouse(&ev, Instant::now()),
                    Event::Resize(..) => true,
                    // Quizá se vuelve de cambiar la configuración en otra ventana.
                    Event::FocusGained => app.reload(),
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
    if !moved {
        app.keep_now(Instant::now());
    }
    // Un cambio en la cuenta pedido justo antes de salir también llega.
    if let Some(service) = service {
        service.finish();
    }
    Ok(())
}
