//! El motor de audio contra un servidor local que imita a YouTube y una salida de sonido de
//! mentira, que guarda lo que sonaría y va más deprisa que el tiempo real.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use ytmusic_tui::audio::{Broken, Command, Engine, Event, Fill, Format, Next, Output, Reply};
use ytmusic_tui::youtube::Client;

/// 30 segundos: 440 Hz los diez primeros, luego 880 y luego 1320.
const SONG: &[u8] = include_bytes!("data/tono.m4a");
const RATE: usize = 44100;
const S: Duration = Duration::from_secs(1);
const LONG: Duration = Duration::from_secs(20);

/// Cómo se comporta el servidor.
#[derive(Default)]
struct Server {
    refuse: AtomicBool,
    /// Lo que tarda en decir dónde está una canción, en milisegundos.
    slow: AtomicUsize,
    /// Los próximos trozos de audio responden con estos errores.
    errors: Mutex<Vec<u16>>,
    /// A partir de este byte responde 403.
    cut: Mutex<Option<usize>>,
    /// Las direcciones anteriores a esta ya no valen: responden 403.
    valid: AtomicUsize,
    /// La conexión se corta después de enviar estos bytes de cada trozo.
    breaks: Mutex<Option<usize>>,
    /// La canción por trozos, si también la ofrece así.
    parts: Mutex<Vec<Vec<u8>>>,
    /// Lo que añade al principio de la lista de trozos.
    note: Mutex<&'static str>,
    lasts: Mutex<Option<u32>>,
    players: Mutex<Vec<Value>>,
    ranges: Mutex<Vec<(usize, usize)>>,
}

impl Server {
    fn start(self: &Arc<Self>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let (server, base) = (self.clone(), address.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let (server, base) = (server.clone(), base.clone());
                thread::spawn(move || server.serve(&stream.unwrap(), &base));
            }
        });
        address
    }

    fn serve(&self, stream: &TcpStream, base: &str) -> Option<()> {
        let mut input = BufReader::new(stream);
        loop {
            let mut line = String::new();
            input.read_line(&mut line).ok().filter(|n| *n > 0)?;
            let (mut len, mut range) = (0, None);
            loop {
                let mut header = String::new();
                input.read_line(&mut header).ok()?;
                let header = header.trim().to_lowercase();
                if header.is_empty() {
                    break;
                }
                if let Some(n) = header.strip_prefix("content-length: ") {
                    len = n.parse().unwrap();
                }
                if let Some((from, to)) = header.strip_prefix("range: bytes=").and_then(|r| r.split_once('-')) {
                    range = Some((from.parse::<usize>().unwrap(), to.parse::<usize>().unwrap()));
                }
            }
            let mut body = vec![0; len];
            input.read_exact(&mut body).ok()?;
            let (code, answer) = if line.starts_with("POST /player") {
                self.players.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
                thread::sleep(Duration::from_millis(self.slow.load(Relaxed) as u64));
                (200, self.player(base).to_string().into_bytes())
            } else if let Some(page) = line.strip_prefix("GET /parts/") {
                (200, self.part(page.split(' ').next().unwrap(), base))
            } else {
                let address = line.split(['?', ' ']).nth(2).and_then(|n| n.parse().ok()).unwrap();
                self.audio(address, range.expect("el audio se pide por partes"))
            };
            let mut out = stream;
            write!(out, "HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", answer.len()).ok()?;
            match *self.breaks.lock().unwrap() {
                Some(sent) if code == 206 && sent < answer.len() => {
                    out.write_all(&answer[..sent]).ok()?;
                    return None;
                }
                _ => out.write_all(&answer).ok()?,
            }
        }
    }

    fn player(&self, base: &str) -> Value {
        if self.refuse.load(Relaxed) {
            return json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Confirma que no eres un bot" } });
        }
        let address = self.players.lock().unwrap().len();
        json!({
            "playabilityStatus": { "status": "OK" },
            "streamingData": {
                "hlsManifestUrl": (!self.parts.lock().unwrap().is_empty()).then(|| format!("{base}parts/main")),
                "expiresInSeconds": self.lasts.lock().unwrap().unwrap_or(21540).to_string(),
                "adaptiveFormats": [{
                    "itag": 140, "url": format!("{base}audio?{address}"), "contentLength": SONG.len().to_string(),
                    "approxDurationMs": "30000",
                    "initRange": { "start": "0", "end": "712" }, "indexRange": { "start": "713", "end": "824" },
                }],
            },
        })
    }

    fn part(&self, page: &str, base: &str) -> Vec<u8> {
        let parts = self.parts.lock().unwrap();
        let list = || {
            let lines = |i| format!("#EXTINF:{PART},\n{base}parts/{i}\n");
            format!(
                "#EXTM3U\n{}\n{}#EXT-X-ENDLIST\n",
                self.note.lock().unwrap(),
                (0..parts.len()).map(lines).collect::<String>()
            )
        };
        match page {
            "main" => format!("#EXTM3U\n#EXT-X-MEDIA:URI=\"{base}parts/list\",TYPE=AUDIO,GROUP-ID=\"234\"\n").into(),
            "list" => list().into(),
            part => parts[part.parse::<usize>().unwrap()].clone(),
        }
    }

    fn audio(&self, address: usize, (from, to): (usize, usize)) -> (u16, Vec<u8>) {
        if address < self.valid.load(Relaxed) {
            return (403, Vec::new());
        }
        if let Some(code) = self.errors.lock().unwrap().pop() {
            return (code, Vec::new());
        }
        if self.cut.lock().unwrap().is_some_and(|cut| to >= cut) {
            return (403, Vec::new());
        }
        self.ranges.lock().unwrap().push((from, to));
        (206, SONG[from..=to].to_vec())
    }
}

/// Paquetes de cada trozo, y lo que duran.
const PACKETS: usize = 215;
const PART: f64 = PACKETS as f64 * 1024.0 / RATE as f64;

/// La misma canción como la da YouTube por trozos: una etiqueta y el AAC con cabeceras ADTS.
fn parts() -> Vec<Vec<u8>> {
    use symphonia::core::io::MediaSourceStream;
    let source = MediaSourceStream::new(Box::new(std::io::Cursor::new(SONG)), Default::default());
    let mut song = symphonia::default::get_probe()
        .probe(&Default::default(), source, Default::default(), Default::default())
        .unwrap();
    let mut frames = Vec::new();
    while let Some(packet) = song.next_packet().unwrap() {
        let len = packet.data.len() + 7;
        // AAC-LC, 44,1 kHz, estéreo, sin CRC.
        let header = [0xff, 0xf1, 0x50, 0x80 | (len >> 11) as u8, (len >> 3) as u8, (len << 5) as u8 | 0x1f, 0xfc];
        frames.push([&header, &packet.data[..]].concat());
    }
    frames.chunks(PACKETS).map(|part| [b"ID3\x04\0\0\0\0\0\x03abc", &part.concat()[..]].concat()).collect()
}

#[derive(Default)]
struct Speaker {
    playing: AtomicBool,
    closed: AtomicBool,
}

struct Open(Arc<Speaker>);

impl Output for Open {
    fn play(&self) -> Result<(), String> {
        self.0.playing.store(true, Relaxed);
        Ok(())
    }

    fn pause(&self) {
        self.0.playing.store(false, Relaxed);
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.closed.store(true, Relaxed);
    }
}

struct Bench {
    server: Arc<Server>,
    engine: Engine,
    events: Receiver<Reply>,
    /// Canal izquierdo de todo lo que ha sonado.
    heard: Arc<Mutex<Vec<f32>>>,
    breaks: Arc<Mutex<Vec<Broken>>>,
}

impl Bench {
    /// `speed`: cuántas veces más rápido que la realidad suena.
    fn new(speed: u32) -> Self {
        Self::with(speed, Arc::default())
    }

    fn with(speed: u32, server: Arc<Server>) -> Self {
        let client = Arc::new(Client::at(&server.start()));
        let (tx, events) = channel();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let breaks = Arc::new(Mutex::new(Vec::new()));
        let (sound, broken) = (heard.clone(), breaks.clone());
        let open = move |format: Format, mut fill: Fill, on_break: Broken| {
            assert_eq!(format, Format { rate: RATE as u32, channels: 2 });
            let speaker = Arc::new(Speaker::default());
            broken.lock().unwrap().push(on_break);
            let (s, sound) = (speaker.clone(), sound.clone());
            thread::spawn(move || {
                let mut chunk = [0.0; RATE / 100 * 2];
                while !s.closed.load(Relaxed) {
                    if s.playing.load(Relaxed) {
                        fill(&mut chunk);
                        sound.lock().unwrap().extend(chunk.iter().step_by(2));
                    }
                    thread::sleep(Duration::from_millis(10) / speed);
                }
            });
            Ok(Box::new(Open(speaker)) as Box<dyn Output>)
        };
        let engine = Engine::with_output(client, 100, move |r| tx.send(r).is_ok(), open).unwrap();
        Self { server, engine, events, heard, breaks }
    }

    fn play(&self, id: u32, at: Duration) {
        self.engine.run(Command::Play { id, video: "abc".into(), at });
    }

    /// Dice qué canción va detrás.
    fn follow(&self, id: u32, video: &str) {
        self.engine.run(Command::Follow(Some(Next { id, video: video.into() })));
    }

    /// Las canciones que se han pedido.
    fn asked(&self) -> Vec<String> {
        self.server.players.lock().unwrap().iter().map(|v| v["videoId"].as_str().unwrap().into()).collect()
    }

    /// Espera a que se haya pedido la canción número `n` y a que pueda estar preparada.
    #[track_caller]
    fn prepared(&self, n: usize) {
        let limit = Instant::now() + LONG;
        while self.asked().len() < n {
            assert!(Instant::now() < limit, "no se prepara");
            thread::sleep(Duration::from_millis(1));
        }
        thread::sleep(Duration::from_millis(100));
    }

    #[track_caller]
    fn event(&self, id: u32) -> Event {
        let reply = self.events.recv_timeout(LONG).expect("falta un aviso");
        assert_eq!(reply.id, id, "{reply:?}");
        reply.event
    }

    /// Espera a que empiece a sonar y dice desde dónde.
    #[track_caller]
    fn starts(&self, id: u32) -> Duration {
        match self.event(id) {
            Event::Playing { at, length } => {
                assert_eq!(length, Some(30 * S));
                at
            }
            other => panic!("{other:?}"),
        }
    }

    /// Olvida lo que ha sonado y espera a tener `secs` segundos nuevos.
    fn listen(&self, secs: f64) -> Vec<f32> {
        self.heard.lock().unwrap().clear();
        let (limit, wanted) = (Instant::now() + LONG, (secs * RATE as f64) as usize);
        while self.heard.lock().unwrap().len() < wanted {
            assert!(Instant::now() < limit, "no suena nada");
            thread::sleep(Duration::from_millis(1));
        }
        self.heard.lock().unwrap()[..wanted].to_vec()
    }
}

/// Frecuencia de un tono, contando las veces que cruza el cero hacia arriba.
#[track_caller]
fn assert_tone(sound: &[f32], hertz: f64) {
    let crossings = sound.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
    let found = crossings as f64 * RATE as f64 / sound.len() as f64;
    assert!((found - hertz).abs() < 15.0, "suena a {found:.0} Hz y no a {hertz} Hz");
}

fn loud(sound: &[f32]) -> usize {
    sound.iter().filter(|x| x.abs() > 0.001).count()
}

#[test]
fn a_whole_song_plays_once_and_in_order() {
    let b = Bench::new(20);
    b.play(1, Duration::ZERO);
    assert!(b.starts(1) < S / 10);
    assert_eq!(b.event(1), Event::Ended);
    let sound = b.heard.lock().unwrap().clone();
    let first = sound.iter().position(|x| x.abs() > 0.001).unwrap();
    let sound = &sound[first..];
    let secs = loud(sound) as f64 / RATE as f64;
    assert!((29.5..30.1).contains(&secs), "sonaron {secs} s");
    for (at, hertz) in [(1, 440.0), (8, 440.0), (11, 880.0), (18, 880.0), (21, 1320.0), (28, 1320.0)] {
        assert_tone(&sound[at * RATE..(at + 1) * RATE], hertz);
    }
    // Cada byte se pidió una vez y en trozos pequeños.
    let ranges = b.server.ranges.lock().unwrap();
    assert!(ranges.iter().all(|(from, to)| to - from < 256 * 1024));
    assert_eq!(ranges.iter().map(|(from, to)| to - from + 1).sum::<usize>(), SONG.len());
    let asked = b.server.players.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (&asked[0]["videoId"], &asked[0]["context"]["client"]["clientName"]),
        (&json!("abc"), &json!("VISIONOS"))
    );
}

#[test]
fn seeking_lands_on_the_right_second() {
    let b = Bench::new(5);
    b.play(1, Duration::ZERO);
    b.starts(1);
    for (id, to, hertz) in [(2, 25, 1320.0), (3, 3, 440.0), (4, 17, 880.0)] {
        b.engine.run(Command::Seek { id, video: "abc".into(), at: to * S });
        let at = b.starts(id);
        assert!(at >= to * S && at < to * S + S / 10, "{at:?}");
        assert_tone(&b.listen(0.5), hertz);
    }
    // El cambio de tono está en el segundo 20: se mide cuánto tarda en llegar.
    b.engine.run(Command::Seek { id: 5, video: "abc".into(), at: 19 * S });
    b.starts(5);
    let sound = b.listen(2.0);
    assert_tone(&sound[..RATE * 8 / 10], 880.0);
    assert_tone(&sound[RATE * 11 / 10..], 1320.0);
    b.engine.run(Command::Seek { id: 6, video: "abc".into(), at: 30 * S });
    while b.event(6) != Event::Ended {}
    // Y desde el final se puede volver.
    b.engine.run(Command::Seek { id: 7, video: "abc".into(), at: Duration::ZERO });
    assert!(b.starts(7) < S / 10);
    assert_eq!(b.server.players.lock().unwrap().len(), 1);
}

#[test]
fn a_song_can_start_in_the_middle() {
    let b = Bench::new(5);
    b.play(1, 12 * S);
    assert!((12 * S..12 * S + S / 10).contains(&b.starts(1)));
    assert_tone(&b.listen(0.5), 880.0);
}

#[test]
fn pausing_is_silent_and_resumes_where_it_was() {
    let b = Bench::new(5);
    b.play(1, Duration::ZERO);
    b.starts(1);
    b.listen(2.0);
    // Lo que se puede dibujar es lo que suena, y en pausa es silencio.
    let mut seen = vec![9.0; RATE / 10];
    assert_eq!(b.engine.listen(&mut seen), RATE as u32);
    assert_tone(&seen, 440.0);
    b.engine.run(Command::Pause);
    thread::sleep(Duration::from_millis(20));
    let before = b.heard.lock().unwrap().len();
    b.engine.listen(&mut seen);
    assert_eq!(loud(&seen), 0);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(b.heard.lock().unwrap().len(), before);
    b.engine.run(Command::Resume);
    let at = b.starts(1);
    assert!((2 * S..4 * S).contains(&at), "{at:?}");
    b.engine.run(Command::Volume(0));
    b.listen(0.1);
    assert_eq!(loud(&b.listen(0.5)), 0);
}

#[test]
fn a_refusal_is_told_and_not_insisted_on() {
    let b = Bench::new(5);
    b.server.refuse.store(true, Relaxed);
    b.play(1, Duration::ZERO);
    let Event::Failed(why) = b.event(1) else { panic!() };
    assert_eq!(why, "YouTube no permite reproducirla: Confirma que no eres un bot");
    thread::sleep(Duration::from_millis(100));
    assert_eq!(b.server.players.lock().unwrap().len(), 1);
    b.server.refuse.store(false, Relaxed);
    b.play(2, Duration::ZERO);
    b.starts(2);
}

#[test]
fn a_short_failure_is_not_heard() {
    let server = Arc::new(Server::default());
    server.errors.lock().unwrap().extend([503, 500]);
    let b = Bench::with(20, server);
    b.play(1, Duration::ZERO);
    b.starts(1);
    assert_eq!(b.event(1), Event::Ended);

    // La red se cae una y otra vez a mitad de cada trozo.
    let server = Arc::new(Server::default());
    *server.breaks.lock().unwrap() = Some(20_000);
    let b = Bench::with(20, server);
    b.play(1, Duration::ZERO);
    b.starts(1);
    assert_eq!(b.event(1), Event::Ended);
    let secs = loud(&b.heard.lock().unwrap()) as f64 / RATE as f64;
    assert!((secs - 30.0).abs() < 0.2, "{secs} s");
}

#[test]
fn an_address_from_another_network_is_replaced() {
    let b = Bench::new(20);
    b.server.valid.store(2, Relaxed);
    b.play(1, Duration::ZERO);
    b.starts(1);
    assert_eq!(b.event(1), Event::Ended);
    assert_eq!(b.server.players.lock().unwrap().len(), 2);
}

#[test]
fn a_cut_is_explained_after_playing_what_arrived() {
    let server = Arc::new(Server::default());
    *server.cut.lock().unwrap() = Some(100_000);
    let b = Bench::with(20, server);
    b.play(1, Duration::ZERO);
    b.starts(1);
    let mut last = b.event(1);
    // Si el último trozo que pide la salida no se llena del todo, antes avisa de la espera.
    if last == Event::Buffering {
        last = b.event(1);
    }
    assert_eq!(last, Event::Failed(ONLY_START.into()));
    // Solo se prueba otra dirección una vez: si YouTube no quiere, no se insiste.
    assert_eq!(b.server.players.lock().unwrap().len(), 2);
    // Los primeros 64 KB, a unos 6 KB por segundo.
    let secs = loud(&b.heard.lock().unwrap()) as f64 / RATE as f64;
    assert!((9.0..11.0).contains(&secs), "{secs} s");
}

const ONLY_START: &str = "YouTube la corta aquí: en tu red solo deja oír el principio (error 403)";

#[test]
fn a_cut_song_goes_on_by_parts() {
    let server = Arc::new(Server::default());
    *server.cut.lock().unwrap() = Some(100_000);
    *server.parts.lock().unwrap() = parts();
    let b = Bench::with(20, server);
    b.play(1, Duration::ZERO);
    b.starts(1);
    assert_eq!(b.event(1), Event::Ended);
    let sound = b.heard.lock().unwrap().clone();
    let first = sound.iter().position(|x| x.abs() > 0.001).unwrap();
    let sound = &sound[first..];
    let secs = loud(sound) as f64 / RATE as f64;
    assert!((secs - 30.0).abs() < 0.1, "{secs} s");
    for (at, hertz) in [(5, 440.0), (15, 880.0), (25, 1320.0)] {
        assert_tone(&sound[at * RATE..(at + 1) * RATE], hertz);
    }
    // El cambio, cerca del segundo 10, no se oye: ni un salto en la onda.
    let steps = |from: f64, to: f64| {
        let sound = &sound[(from * RATE as f64) as usize..(to * RATE as f64) as usize];
        sound.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
    };
    assert!(steps(10.2, 19.8) < steps(15.0, 16.0) * 1.1, "{} {}", steps(10.2, 19.8), steps(15.0, 16.0));
    assert_eq!(b.server.players.lock().unwrap().len(), 2);

    // La siguiente ya no pierde tiempo en pedir otra dirección, y se puede saltar a cualquier punto.
    b.engine.run(Command::Play { id: 2, video: "def".into(), at: 22 * S });
    assert!(b.starts(2).abs_diff(22 * S) < S / 10);
    assert_tone(&b.listen(0.5), 1320.0);
    b.engine.run(Command::Seek { id: 3, video: "def".into(), at: 12 * S });
    assert!(b.starts(3).abs_diff(12 * S) < S / 10);
    assert_tone(&b.listen(0.5), 880.0);
    assert_eq!(b.server.players.lock().unwrap().len(), 3);
}

/// El silencio más largo que hay entre lo primero y lo último que suena, en segundos.
fn longest_gap(sound: &[f32]) -> f64 {
    let quiet = |x: &f32| x.abs() < 0.001;
    let first = sound.iter().position(|x| !quiet(x)).unwrap();
    let last = sound.iter().rposition(|x| !quiet(x)).unwrap();
    let (mut longest, mut run) = (0, 0);
    for x in &sound[first..last] {
        run = if quiet(x) { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest as f64 / RATE as f64
}

#[test]
fn a_song_follows_another_without_a_silence() {
    let b = Bench::new(5);
    b.play(1, 20 * S);
    b.follow(2, "def");
    b.starts(1);
    // Con la siguiente ya preparada, la actual sigue siendo la de antes.
    assert!(b.starts(2) < S / 10);
    b.follow(3, "ghi");
    assert_tone(&b.listen(0.5), 440.0);
    assert_eq!(b.asked(), ["abc", "def"]);
    // La misma otra vez no se vuelve a pedir.
    b.engine.run(Command::Seek { id: 4, video: "def".into(), at: 25 * S });
    b.follow(5, "def");
    assert!(b.starts(4) >= 25 * S);
    b.heard.lock().unwrap().clear();
    assert!(b.starts(5) < S / 10);
    b.engine.run(Command::Follow(None));
    b.listen(1.0);
    assert_eq!(b.asked(), ["abc", "def"]);
}

#[test]
fn the_silence_between_two_songs_is_short() {
    let b = Bench::new(5);
    b.play(1, 24 * S);
    b.follow(2, "def");
    b.starts(1);
    b.starts(2);
    let limit = Instant::now() + LONG;
    while b.heard.lock().unwrap().len() < 8 * RATE {
        assert!(Instant::now() < limit);
        thread::sleep(Duration::from_millis(5));
    }
    let sound = b.heard.lock().unwrap().clone();
    let gap = longest_gap(&sound);
    println!("silencio: {:.1} ms", gap * 1000.0);
    assert!(gap < 0.07, "{gap} s");
    let first = sound.iter().position(|x| x.abs() > 0.001).unwrap();
    assert_tone(&sound[first + RATE..first + 5 * RATE], 1320.0);
    assert_tone(&sound[first + 13 * RATE / 2..first + 7 * RATE], 440.0);
}

#[test]
fn what_follows_can_change_when_it_is_already_prepared() {
    let b = Bench::new(2);
    b.play(1, 26 * S);
    b.follow(2, "def");
    b.starts(1);
    b.prepared(2);
    // Otra en su lugar: la primera no llega a sonar.
    b.follow(3, "ghi");
    b.starts(3);
    assert_eq!(b.asked(), ["abc", "def", "ghi"]);

    // Ninguna: acaba y ya está.
    let b = Bench::new(2);
    b.play(1, 27 * S);
    b.follow(2, "def");
    b.starts(1);
    b.prepared(2);
    b.engine.run(Command::Follow(None));
    assert_eq!(b.event(1), Event::Ended);

    // Volver atrás en la que suena, aunque ya esté la otra: no hay que pedirla.
    let b = Bench::new(2);
    b.play(1, 26 * S);
    b.follow(2, "def");
    b.starts(1);
    b.prepared(2);
    b.engine.run(Command::Seek { id: 3, video: "abc".into(), at: 12 * S });
    assert!(b.starts(3).abs_diff(12 * S) < S / 10);
    assert_tone(&b.listen(0.5), 880.0);
    // Y pasar a ella tampoco.
    b.engine.run(Command::Play { id: 4, video: "def".into(), at: Duration::ZERO });
    b.starts(4);
    assert_eq!(b.asked(), ["abc", "def"]);
}

#[test]
fn a_song_that_cannot_be_prepared_is_explained_in_its_turn() {
    let b = Bench::new(5);
    b.play(1, 24 * S);
    b.starts(1);
    b.server.refuse.store(true, Relaxed);
    b.follow(2, "def");
    // La que suena llega a su final.
    assert_eq!(b.event(1), Event::Ended);
    b.engine.run(Command::Play { id: 3, video: "def".into(), at: Duration::ZERO });
    assert!(matches!(b.event(3), Event::Failed(why) if why.contains("no eres un bot")));
    // Lo que YouTube ha contestado no se pregunta dos veces, salvo que se vuelva a pulsar.
    assert_eq!(b.asked(), ["abc", "def"]);
    b.server.refuse.store(false, Relaxed);
    b.engine.run(Command::Play { id: 4, video: "def".into(), at: Duration::ZERO });
    b.starts(4);
}

#[test]
fn a_slow_answer_is_used_when_it_arrives() {
    let b = Bench::new(20);
    b.play(1, 24 * S);
    b.starts(1);
    b.server.slow.store(1500, Relaxed);
    b.follow(2, "def");
    assert_eq!(b.event(1), Event::Ended);
    b.engine.run(Command::Play { id: 3, video: "def".into(), at: Duration::ZERO });
    b.starts(3);
    // Se pide una sola vez: la que se estaba preparando es la que suena.
    assert_eq!(b.asked(), ["abc", "def"]);
}

#[test]
fn encrypted_or_strange_parts_are_not_played() {
    let video = vec![vec![0x47; 188]];
    for (note, parts) in [("#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"https://a\"", parts()), ("", video)] {
        let server = Arc::new(Server::default());
        *server.cut.lock().unwrap() = Some(100_000);
        (*server.parts.lock().unwrap(), *server.note.lock().unwrap()) = (parts, note);
        let b = Bench::with(20, server);
        b.play(1, 20 * S);
        let no = "YouTube no ofrece esta canción en un formato compatible";
        assert_eq!(b.event(1), Event::Failed(no.into()));
    }
}

#[test]
fn an_expired_address_is_asked_for_again() {
    let b = Bench::new(20);
    *b.server.lasts.lock().unwrap() = Some(60);
    b.play(1, Duration::ZERO);
    b.starts(1);
    assert_eq!(b.event(1), Event::Ended);
    let (players, ranges) = (b.server.players.lock().unwrap().len(), b.server.ranges.lock().unwrap().len());
    assert_eq!(players, 1 + ranges);
}

#[test]
fn a_lost_device_is_replaced_without_losing_the_place() {
    let b = Bench::new(5);
    b.play(1, 11 * S);
    b.starts(1);
    b.listen(0.5);
    b.breaks.lock().unwrap()[0]();
    let limit = Instant::now() + LONG;
    while b.breaks.lock().unwrap().len() < 2 {
        assert!(Instant::now() < limit);
        thread::sleep(Duration::from_millis(5));
    }
    assert_tone(&b.listen(0.5), 880.0);
    assert!(b.events.try_recv().is_err());
}

#[test]
fn skipping_fast_only_asks_for_what_is_needed() {
    let b = Bench::new(5);
    (1..=30).for_each(|id| b.play(id, Duration::ZERO));
    b.starts(30);
    let asked = b.server.players.lock().unwrap().len();
    assert!(asked <= 3, "{asked} peticiones");
    b.engine.run(Command::Stop);
    thread::sleep(Duration::from_millis(20));
    b.heard.lock().unwrap().clear();
    thread::sleep(Duration::from_millis(50));
    assert!(b.heard.lock().unwrap().is_empty());
}

/// Por la salida de verdad del sistema: `cargo test --test audio -- --ignored`.
#[test]
#[ignore = "necesita una salida de sonido y suena"]
fn the_real_device() {
    let client = Arc::new(Client::at(&Arc::new(Server::default()).start()));
    let (tx, events) = channel();
    let engine = Engine::new(client, 50, move |r| tx.send(r).is_ok()).unwrap();
    engine.run(Command::Play { id: 1, video: "abc".into(), at: 9 * S });
    let next = |id| {
        let reply = events.recv_timeout(LONG).expect("falta un aviso");
        assert!(reply.id == id && matches!(reply.event, Event::Playing { .. }), "{reply:?}");
    };
    next(1);
    thread::sleep(2 * S);
    engine.run(Command::Pause);
    thread::sleep(S);
    engine.run(Command::Resume);
    next(1);
    engine.run(Command::Seek { id: 2, video: "abc".into(), at: 25 * S });
    next(2);
    thread::sleep(S);
    assert!(events.try_recv().is_err());
}
