//! El motor de audio: descarga, decodifica y hace sonar una canción cada vez.
//!
//! Un único hilo prepara el audio y duerme mientras hay suficiente guardado. El sistema de
//! sonido pide las muestras desde otro. En pausa, la salida se detiene y ninguno despierta.

mod decode;
mod device;
mod remote;
mod state;

use std::sync::{Arc, Mutex, MutexGuard};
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
    /// Va a otro punto de `video`, que es la que suena.
    Seek {
        id: u32,
        video: Box<str>,
        at: Duration,
    },
    /// La canción que va detrás de la que suena: se prepara cuando ya está decodificada la actual, para que
    /// no haya un silencio entre las dos. Se olvida con `Play`, `Seek` y `Stop`.
    Follow(Option<Next>),
    Pause,
    Resume,
    Stop,
    /// De 0 a 100.
    Volume(u8),
}

/// Una canción que va detrás de otra. Cuando empieza a sonar, los avisos llevan su `id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    pub id: u32,
    pub video: Box<str>,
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
                    s.follow(None);
                    s.order = Some(Order::Song { video, at });
                });
                self.resume();
            }
            Command::Seek { id, video, at } => self.shared.update(|s| {
                s.id = id;
                s.clear(at);
                s.follow(None);
                s.order = Some(Order::Song { video, at });
            }),
            Command::Follow(next) => self.shared.update(|s| s.follow(next)),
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
                    s.follow(None);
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

/// Lo que se guarda de las canciones abiertas.
#[derive(Default)]
struct Songs {
    /// Las dos últimas: volver a una no hace esperar a que YouTube diga otra vez dónde está.
    open: Vec<Arc<Mutex<Remote>>>,
    /// La que YouTube no quiso dar al prepararla, y por qué: no se le pregunta otra vez para decirlo.
    refused: Option<(Box<str>, Error)>,
}

impl Worker {
    fn run(self) {
        let mut songs = Songs::default();
        loop {
            let Order::Song { video, at } = self.shared.next_order() else {
                songs = Songs::default();
                continue;
            };
            if let Err(why) = self.song(&mut songs, &video, at) {
                songs = Songs::default();
                self.fail(&why);
            }
        }
    }

    /// Hace sonar una canción, y las que se diga que van detrás, hasta que llega una orden.
    fn song(&self, songs: &mut Songs, video: &str, at: Duration) -> Result<(), String> {
        let text = |e: Error| e.to_string();
        if let Some((_, why)) = songs.refused.take().filter(|(refused, _)| **refused == *video) {
            return Err(text(why));
        }
        let (mut decoder, length) = self.open(songs, video, at).map_err(text)?;
        let Some(mut tail) = self.shared.begin(decoder.format, length, decoder.at) else { return Ok(()) };
        self.ensure_output(decoder.format)?;
        let mut more = !decoder.samples.is_empty();
        if !more {
            // Un salto al final no deja nada que sonar.
            self.shared.finish(tail);
        }
        loop {
            match if more { self.shared.push(tail, &decoder.samples) } else { self.shared.idle() } {
                Wake::Space => {}
                // Con una pausa, para que el sistema elija otro dispositivo y para no insistir
                // sin parar si vuelve a fallar.
                Wake::Broken => {
                    if !self.shared.wait_for_orders(Duration::from_millis(300)) {
                        self.ensure_output(decoder.format)?;
                    }
                }
                Wake::Next(next) => {
                    if let Some(new) = self.prepare(songs, next) {
                        (decoder, tail) = new;
                        more = true;
                        continue;
                    }
                }
                Wake::Changed => more = false,
                // La atiende `run`.
                Wake::Order => return Ok(()),
            }
            if more {
                more = match decoder.next() {
                    Ok(more) => more,
                    // Lo que ya había llegado se oye antes de dar la canción por perdida.
                    Err(e) if self.shared.drain(tail) => return Err(text(e)),
                    // La orden que ha llegado se atiende en la próxima vuelta.
                    Err(_) => false,
                };
                if !more {
                    self.shared.finish(tail);
                }
            }
        }
    }

    /// Abre la canción que va detrás y la pone a continuación. Si no puede, no dice nada: se pide cuando
    /// acaba la actual, como cualquier otra, y es entonces cuando se explica.
    fn prepare(&self, songs: &mut Songs, next: Next) -> Option<(Decoder, u32)> {
        match self.open(songs, &next.video, Duration::ZERO) {
            Ok((decoder, _)) if decoder.samples.is_empty() => None,
            Ok((decoder, length)) => {
                let tail = self.shared.join(next.id, decoder.format, length, decoder.at)?;
                Some((decoder, tail))
            }
            Err(why) => {
                songs.open.retain(|song| !lock(song).is(&next.video));
                if matches!(why, Error::Refused(_)) {
                    songs.refused = Some((next.video, why));
                }
                None
            }
        }
    }

    /// Una canción desde `at`, y lo que dura.
    fn open(&self, songs: &mut Songs, video: &str, at: Duration) -> Result<(Decoder, Option<Duration>), Error> {
        let song = match songs.open.iter().position(|song| lock(song).is(video)) {
            Some(i) => songs.open.remove(i),
            None => {
                // De la otra solo se guarda dónde está: su audio ya no hace falta.
                songs.open.iter().for_each(|song| lock(song).rest());
                songs.open.truncate(1);
                Arc::new(Mutex::new(Remote::open(self.client.clone(), self.shared.clone(), video.into())?))
            }
        };
        songs.open.insert(0, song.clone());
        let length = lock(&song).stream.duration;
        Ok((Decoder::open(&song, at)?, length))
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

fn lock(song: &Mutex<Remote>) -> MutexGuard<'_, Remote> {
    song.lock().expect("sin pánicos")
}
