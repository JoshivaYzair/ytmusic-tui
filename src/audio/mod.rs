//! El motor de audio: descarga, decodifica y hace sonar una canción cada vez.
//!
//! Un único hilo prepara el audio y duerme mientras hay suficiente guardado. El sistema de
//! sonido pide las muestras desde otro. En pausa, la salida se detiene y ninguno despierta.

mod decode;
mod device;
mod remote;
mod state;

use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::{io, thread};

use crate::youtube::{Client, Error};
use decode::Decoder;
use remote::Remote;
pub use state::Format;
use state::{Order, Shared, Wake};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `id` acompaña a los avisos que resulten de la orden.
    Play {
        id: u32,
        video: Box<str>,
        at: Duration,
    },
    Seek {
        id: u32,
        at: Duration,
    },
    Pause,
    Resume,
    Stop,
    /// De 0 a 100.
    Volume(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Empieza a sonar desde `at`.
    Playing {
        at: Duration,
        length: Option<Duration>,
    },
    /// Se quedó sin audio y espera a la red.
    Buffering,
    Ended,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub id: u32,
    pub event: Event,
}

/// Una salida de sonido abierta. Al soltarla se cierra.
pub trait Output: Send {
    fn play(&self) -> Result<(), String>;
    fn pause(&self);
}

/// Rellena un trozo de audio; la salida la llama cuando lo necesita.
pub type Fill = Box<dyn FnMut(&mut [f32]) + Send>;
/// Avisa de que la salida ya no funciona, por ejemplo porque se desconectaron los auriculares.
pub type Broken = Box<dyn Fn() + Send>;
type Open = Box<dyn Fn(Format, Fill, Broken) -> Result<Box<dyn Output>, String> + Send>;
type Tell = Arc<dyn Fn(Reply) -> bool + Send + Sync>;

type Opened = Mutex<Option<(Format, Box<dyn Output>)>>;

pub struct Engine {
    shared: Arc<Shared>,
    output: Arc<Opened>,
}

impl Engine {
    /// `send` entrega un aviso sin esperar y dice si pudo.
    pub fn new(
        client: Arc<Client>,
        volume: u8,
        send: impl Fn(Reply) -> bool + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Self::with_output(client, volume, send, device::open)
    }

    pub fn with_output(
        client: Arc<Client>,
        volume: u8,
        send: impl Fn(Reply) -> bool + Send + Sync + 'static,
        open: impl Fn(Format, Fill, Broken) -> Result<Box<dyn Output>, String> + Send + 'static,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared::new(gain(volume)));
        let output = Arc::new(Opened::default());
        let worker = Worker {
            client,
            shared: shared.clone(),
            output: output.clone(),
            send: Arc::new(send),
            open: Box::new(open),
        };
        // El mismo hilo para todas las canciones: en Windows, la salida depende del que la abrió.
        thread::Builder::new().name("audio".into()).stack_size(512 * 1024).spawn(move || worker.run())?;
        Ok(Self { shared, output })
    }

    /// Cumple una orden sin esperar a que tenga efecto.
    pub fn run(&self, command: Command) {
        match command {
            Command::Play { id, video, at } => {
                self.shared.update(|s| {
                    s.id = id;
                    s.paused = false;
                    s.clear(at);
                    s.order = Some(Order::Song { video, at });
                });
                self.resume();
            }
            Command::Seek { id, at } => self.shared.update(|s| {
                s.id = id;
                s.clear(at);
                match &mut s.order {
                    // Todavía no ha empezado con la canción: que empiece ahí.
                    Some(Order::Song { at: start, .. }) => *start = at,
                    order => *order = Some(Order::Seek(at)),
                }
            }),
            Command::Pause => {
                self.shared.update(|s| s.paused = true);
                self.pause();
            }
            Command::Resume => {
                self.shared.update(|s| {
                    s.paused = false;
                    s.announce();
                });
                self.resume();
            }
            Command::Stop => {
                self.shared.update(|s| {
                    s.clear(Duration::ZERO);
                    s.order = Some(Order::Stop);
                });
                self.pause();
            }
            Command::Volume(volume) => self.shared.update(|s| s.volume = gain(volume)),
        }
    }

    /// Copia en `out` lo que está a punto de sonar y devuelve sus muestras por segundo.
    pub fn listen(&self, out: &mut [f32]) -> u32 {
        let state = self.shared.lock();
        state.peek(out);
        state.format.rate
    }

    fn resume(&self) {
        let output = self.output.lock().expect("sin pánicos");
        if let Some((_, output)) = output.as_ref()
            && output.play().is_err()
        {
            self.shared.update(|s| s.broken = true);
        }
    }

    fn pause(&self) {
        if let Some((_, output)) = self.output.lock().expect("sin pánicos").as_ref() {
            output.pause();
        }
    }
}

/// El oído no es lineal: con el cuadrado, la mitad de la escala suena a la mitad.
fn gain(volume: u8) -> f32 {
    (f32::from(volume.min(100)) / 100.0).powi(2)
}

struct Worker {
    client: Arc<Client>,
    shared: Arc<Shared>,
    output: Arc<Opened>,
    send: Tell,
    open: Open,
}

impl Worker {
    fn run(self) {
        let mut last = Box::default();
        loop {
            let (video, at) = match self.shared.next_order() {
                Order::Song { video, at } => (video, at),
                // La canción falló justo antes de este salto: se vuelve a intentar desde ahí.
                Order::Seek(at) => (last, at),
                Order::Stop => (Box::default(), Duration::ZERO),
            };
            if !video.is_empty()
                && let Err(why) = self.song(&video, at)
            {
                self.fail(&why);
            }
            last = video;
        }
    }

    /// Hace sonar una canción hasta que llega la orden de otra cosa.
    fn song(&self, video: &str, mut at: Duration) -> Result<(), String> {
        let text = |e: Error| e.to_string();
        let remote = Remote::open(self.client.clone(), self.shared.clone(), video.into()).map_err(text)?;
        let length = remote.stream.duration;
        let remote = Arc::new(Mutex::new(remote));
        // Cada vuelta empieza en un punto distinto de la canción.
        loop {
            let mut decoder = Decoder::open(&remote, at).map_err(text)?;
            self.shared.update(|s| {
                if s.order.is_none() {
                    s.begin(decoder.format, length, decoder.at);
                    // Un salto al final no deja nada que sonar.
                    s.finished = decoder.samples.is_empty();
                }
            });
            self.ensure_output(decoder.format)?;
            match self.feed(&mut decoder)? {
                Some(to) => at = to,
                None => return Ok(()),
            }
        }
    }

    /// Entrega audio hasta que llega una orden. Devuelve a dónde saltar, si es un salto.
    fn feed(&self, decoder: &mut Decoder) -> Result<Option<Duration>, String> {
        let mut more = !decoder.samples.is_empty();
        loop {
            let wake = if more { self.shared.push(&decoder.samples) } else { self.shared.idle() };
            match wake {
                Wake::Space => {}
                // Con una pausa, para que el sistema elija otro dispositivo y para no insistir
                // sin parar si vuelve a fallar.
                Wake::Broken => {
                    if !self.shared.wait_for_orders(Duration::from_millis(300)) {
                        self.ensure_output(decoder.format)?;
                    }
                }
                Wake::Order => {
                    let mut s = self.shared.lock();
                    return Ok(match s.order {
                        Some(Order::Seek(at)) => {
                            s.order = None;
                            Some(at)
                        }
                        // La atiende `run`.
                        _ => None,
                    });
                }
            }
            if more {
                more = match decoder.next() {
                    Ok(more) => more,
                    // Lo que ya había llegado se oye antes de dar la canción por perdida.
                    Err(e) if self.shared.drain() => return Err(e.to_string()),
                    // La orden que ha llegado se atiende en la próxima vuelta.
                    Err(_) => false,
                };
                if !more {
                    self.shared.update(|s| s.finished = s.order.is_none());
                }
            }
        }
    }

    /// Abre la salida si no lo está, si se rompió o si la canción usa otro formato.
    fn ensure_output(&self, format: Format) -> Result<(), String> {
        let fail = |e| format!("No se puede usar la salida de sonido: {e}");
        let broken = std::mem::take(&mut self.shared.lock().broken);
        let mut output = self.output.lock().expect("sin pánicos");
        if broken || output.as_ref().is_none_or(|(f, _)| *f != format) {
            // Abrirla puede tardar: el hilo principal no debe encontrarse el cerrojo echado.
            let old = output.take();
            drop(output);
            drop(old);
            let (shared, send) = (self.shared.clone(), self.send.clone());
            let fill = Box::new(move |out: &mut [f32]| shared.output(out, &*send));
            let shared = self.shared.clone();
            let broken = Box::new(move || shared.update(|s| s.broken = true));
            let new = (self.open)(format, fill, broken).map_err(fail)?;
            output = self.output.lock().expect("sin pánicos");
            *output = Some((format, new));
        }
        // La orden de pausa pudo llegar mientras se abría.
        let silent = {
            let s = self.shared.lock();
            s.paused || s.order == Some(Order::Stop)
        };
        match output.as_ref() {
            Some((_, output)) if !silent => output.play().map_err(fail),
            _ => Ok(()),
        }
    }

    fn fail(&self, why: &str) {
        loop {
            let id = {
                let s = self.shared.lock();
                // Si ya se ha pedido otra cosa, este fallo no le importa a nadie.
                if s.order.is_some() {
                    return;
                }
                s.id
            };
            let sent = (self.send)(Reply { id, event: Event::Failed(why.into()) });
            if sent || self.shared.wait_for_orders(Duration::from_millis(50)) {
                return;
            }
        }
    }
}
