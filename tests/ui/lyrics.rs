//! La letra de lo que suena. Las respuestas de LRCLIB también son de mentira.

use ratatui::crossterm::event::MouseEventKind;
use ytmusic_tui::lyrics::{Line, Lyrics, Reply, Word};

use super::*;

/// Una línea cada cuatro segundos, a partir del diez.
fn verses(count: u32) -> Lyrics {
    let line = |n| Line::new(10_000 + 4_000 * n, &format!("verso {}", n + 1));
    let mut lines = vec![Line::new(0, "")];
    lines.extend((0..count).map(line));
    Lyrics::Timed { lines, other: None, exact: true }
}

impl Screen {
    /// Con «Luz» sonando.
    fn playing(width: u16, height: u16, config: &str) -> Self {
        let mut s = Self::with(width, height, config);
        s.reply(Ok(songs()));
        s.app.focus = Focus::Content;
        s.press(KeyCode::Enter).sound();
        s
    }

    /// Responde a la única letra que se ha pedido, y dice de qué canción es.
    #[track_caller]
    fn lyrics(&mut self, lyrics: Result<Lyrics, &str>) -> String {
        self.text();
        let wanted = self.app.ask_lyrics().expect("no se ha pedido ninguna letra");
        assert_eq!(self.app.ask_lyrics(), None, "se pide una sola vez");
        let track = &wanted.track;
        self.app.sing(Reply { id: track.id.clone(), lyrics: lyrics.map_err(Into::into) });
        format!("{} · {} · {:?}", track.title, track.artist, wanted.length.map(|length| length.as_secs()))
    }

    fn asks(&mut self) -> bool {
        self.text();
        self.app.ask_lyrics().is_some()
    }

    /// El color de un texto; el último que haya.
    #[track_caller]
    fn ink(&mut self, text: &str) -> Color {
        let at = self.find(text);
        self.terminal.backend().buffer()[at].fg
    }

    fn secs(&self) -> f64 {
        self.app.player.position(self.now).as_secs_f64()
    }

    fn after(&mut self, ms: u64) -> &mut Self {
        self.now += Duration::from_millis(ms);
        self
    }
}

const COLORS: &str = "[theme]\nlyrics = \"red\"\nlyrics_next = \"blue\"\nlyrics_past = \"gray\"\n";

#[test]
fn the_lyrics_follow_the_song() {
    let mut s = Screen::with_songs(100, 24);
    s.write("k").shows(&["No hay nada que reproducir"]);
    let mut s = Screen::playing(100, 24, COLORS);
    // Si no se ve, ni se pide.
    assert!(!s.asks());
    s.write("k").shows(&["Letra · LRCLIB", "Buscando la letra…", "Luz", "Marea Alta"]);
    assert_eq!(s.lyrics(Ok(verses(30))), "Luz · Marea Alta · Some(214)");
    assert!(!s.asks());
    s.shows(&["♪", "verso 1", "verso 2"]).hides("verso 20");
    assert_eq!((s.ink("♪"), s.ink("verso 2")), (Color::Red, Color::Blue));
    s.wait(10).text();
    assert_eq!((s.ink("♪"), s.ink("verso 1"), s.ink("verso 2")), (Color::Gray, Color::Red, Color::Blue));
    // Despierta justo cuando cambia la línea.
    s.after(3_400);
    let wait = s.app.next_update(s.now).unwrap();
    assert!((595..=605).contains(&wait.as_millis()), "{wait:?}");
    s.now += wait;
    assert_eq!((s.ink("verso 1"), s.ink("verso 2")), (Color::Gray, Color::Red));

    // La que suena se queda en medio.
    s.wait(60);
    assert_eq!(s.ink("verso 17"), Color::Red);
    let (_, y) = s.find("verso 17");
    let (_, bottom) = s.find("↑↓ y Enter");
    assert!((bottom / 2 - 1..=bottom / 2 + 1).contains(&y), "{y} de {bottom}");
    s.wait(100);
    assert_eq!(s.ink("verso 30"), Color::Red);

    // En pausa no despierta nunca, y las teclas de la música siguen valiendo.
    s.write(" ").shows(&["En pausa", "verso 30"]);
    assert_eq!(s.app.next_update(s.now), None);
    s.write("k").hides("verso 30");
    assert!(s.app.dialog.is_none());
    // Con la letra cerrada, solo despierta para el tiempo.
    s.write(" ").sound().text();
    assert!(s.app.next_update(s.now).unwrap() > Duration::from_millis(900));

    // La de la canción siguiente se pide al llegar a ella, y la de antes no se vuelve a pedir.
    s.write("k").write("n");
    assert_eq!(s.lyrics(Ok(Lyrics::Missing)), "Faro · Marea Alta · Some(187)");
    s.shows(&["LRCLIB no tiene la letra de esta canción"]).write("p").shows(&["verso 1"]);
    assert!(!s.asks());
}

#[test]
fn a_line_can_be_chosen_to_go_there() {
    let mut s = Screen::playing(100, 24, "");
    s.write("k").lyrics(Ok(verses(30)));
    s.wait(12).press(KeyCode::Down).press(KeyCode::Down);
    let selected = |s: &mut Screen, text: &str| {
        let at = s.find(text);
        s.terminal.backend().buffer()[at].modifier.contains(Modifier::REVERSED)
    };
    assert!(selected(&mut s, "verso 3") && !selected(&mut s, "verso 1 "));
    // Sin confirmar, no se va a ningún sitio, y al rato vuelve a la que suena.
    s.write(" ");
    let wait = s.app.next_update(s.now).unwrap();
    assert_eq!(wait, Duration::from_secs(4));
    s.now += wait;
    assert!(!selected(&mut s, "verso 3"));
    assert_eq!(s.app.next_update(s.now), None);
    s.write(" ").sound().press(KeyCode::Down).press(KeyCode::Enter).sound();
    assert_eq!(s.secs(), 14.0);
    s.press(KeyCode::End).press(KeyCode::Enter).sound();
    assert_eq!(s.secs(), 126.0);
    s.press(KeyCode::Home).press(KeyCode::PageDown).press(KeyCode::Enter).sound();
    assert_eq!(s.secs(), 38.0);

    // Con el ratón basta un clic, y la rueda la mueve.
    s.click_on("verso 9").sound();
    assert_eq!(s.secs(), 42.0);
    let at = s.find("verso 9");
    assert!(s.at(MouseEventKind::ScrollDown, at));
    assert!(selected(&mut s, "verso 12"));
    // Fuera de la letra, un clic la cierra.
    s.click((3, 3));
    assert!(s.app.dialog.is_none());
}

#[test]
fn a_lyric_that_is_not_in_time_can_be_moved() {
    let mut s = Screen::playing(100, 24, &format!("{COLORS}[lyrics]\noffset = -200"));
    s.write(".").shows(&["No hay ninguna letra a la vista: se abre con k"]);
    let Lyrics::Timed { lines, .. } = verses(30) else { unreachable!() };
    s.write("k").lyrics(Ok(Lyrics::Timed { lines, other: Some(Duration::from_secs(190)), exact: true }));
    s.shows(&["Tiempos de otra versión, de 3:10: se ajusta con «,» y «.»"]);
    // La de la configuración ya la atrasa un poco.
    s.after(10_100);
    assert_eq!(s.ink("♪"), Color::Red);
    s.write(".").shows(&["La letra va 0,25 s antes («,» y «.»)"]);
    assert_eq!(s.ink("verso 1"), Color::Red);
    s.write(",,,").shows(&["La letra va 0,5 s después"]);
    assert_eq!(s.ink("♪"), Color::Red);
    // El salto también lo cuenta.
    s.press(KeyCode::Down).press(KeyCode::Enter).sound();
    assert_eq!((s.secs(), s.ink("verso 1")), (10.7, Color::Red));
    for (order, expected) in [
        ("/letra +1,5", "1 s antes"),
        ("/letra -0.25", "0,75 s antes"),
        ("/letra 2", "2 s antes"),
        ("/letra 900", "30 s antes"),
        ("/letra 0", "a su tiempo"),
    ] {
        s.say(order).shows(&[&format!("La letra va {expected}")]);
    }
    s.say("/letra Consolas").shows(&["se cambia con /fuente"]);
    s.say("/letra").shows(&["Letra · LRCLIB", "Tiempos de otra versión"]);
}

#[test]
fn what_cannot_follow_the_song_says_so() {
    let mut s = Screen::playing(100, 24, "");
    s.write("k").lyrics(Err("LRCLIB tarda demasiado en responder"));
    s.shows(&["No se ha podido pedir: LRCLIB tarda demasiado en responder", "Enter: volver a probar"]);
    assert!(!s.asks());
    s.press(KeyCode::Enter).lyrics(Ok(Lyrics::Instrumental));
    s.shows(&["Es instrumental"]).write("n");
    let lines = (1..=39).map(|n| if n % 5 == 0 { "".into() } else { format!("estrofa {n}").into() });
    s.lyrics(Ok(Lyrics::Plain(lines.collect())));
    s.shows(&["Sin tiempos: esta no puede seguir a la canción", "↑↓: moverla", "estrofa 1 "]).hides("estrofa 38");
    // No se finge que la sigue: no se mueve sola.
    s.sound().wait(100).shows(&["estrofa 1 "]).press(KeyCode::Down).hides("estrofa 1 ");
    s.press(KeyCode::End).shows(&["estrofa 39"]).press(KeyCode::Up).hides("estrofa 39");
    s.press(KeyCode::Home).shows(&["estrofa 1 "]);
    s.write(".").shows(&["Esta letra no tiene tiempos"]);
    // Lo que abre otra cosa la cierra.
    s.write("f").shows(&["Suena ahora"]).write("k").shows(&["Letra · LRCLIB"]).write("c").shows(&["╭ Cola"]);
    assert!(s.app.dialog.is_none());
}

#[test]
fn a_screen_and_a_player_can_have_the_lyrics() {
    let mut s = Screen::playing(120, 30, &format!("{COLORS}[layout]\nscreen = \"lyrics\"\nplayer = \"lyrics\""));
    s.lyrics(Ok(verses(30)));
    s.wait(15).shows(&["verso 1", "verso 2", "verso 3", "verso 9", "♪ YouTube Music", "Título"]);
    // En el reproductor, la que suena y la siguiente.
    let (_, y) = s.find("verso 2");
    assert!(y > 24, "{y}");
    assert_eq!((s.ink("verso 2"), s.find("verso 3").1), (Color::Red, y + 1));
    // Aquí también se pulsa y se mueve con la rueda, sin abrir nada.
    s.click_on("verso 5").sound();
    assert_eq!(s.secs(), 26.0);
    let at = s.find("verso 9");
    assert!(s.at(MouseEventKind::ScrollDown, at) && s.app.dialog.is_none());

    // Con su color y a la izquierda.
    let mut s = Screen::on_disk(120, 30, "[layout]\nscreen = \"pantallas/mia.txt\"");
    s.file(
        "pantallas/mia.txt",
        "k = { align = \"left\", color = \"green\", title = \"Karaoke\", width = \"50%\" }\n===\nlk\nlk\nrr",
    );
    s.app.reload();
    s.app.focus = Focus::Content;
    s.press(KeyCode::Enter).sound();
    s.lyrics(Ok(verses(3)));
    s.wait(11).shows(&["Karaoke"]);
    let (x, _) = s.find("verso 1");
    assert_eq!((x, s.ink("verso 1")), (62, Color::Green));
    // Una que falla se vuelve a pedir con un clic.
    s.write("n").lyrics(Err("sin conexión"));
    s.shows(&["Con un clic: volver a probar"]).click_on("volver a probar");
    assert_eq!(s.lyrics(Ok(Lyrics::Missing)), "Faro · Marea Alta · Some(187)");
}

#[test]
fn the_lyrics_have_their_own_options() {
    let mut s = Screen::playing(100, 24, "[lyrics]\ngap = 0\ncover = false\nalign = \"right\"\nsilence = \"~\"");
    s.write("k").lyrics(Ok(verses(30)));
    s.shows(&["~", "verso 1", "verso 14"]).hides("Marea Alta │");
    let edge = |s: &mut Screen| s.find("verso 1").0;
    assert_eq!(edge(&mut s), 90);
    s.row(Look::LyricsAlign).press(KeyCode::Right).shows(&["a la izquierda"]);
    s.row(Look::LyricsGap).press(KeyCode::Right).shows(&["1 fila"]);
    s.row(Look::LyricsCover).press(KeyCode::Right).press(KeyCode::Right);
    s.row(Look::LyricsOffset).press(KeyCode::Left).shows(&["0,05 s después"]);
    s.press(KeyCode::Enter).press(KeyCode::Backspace).press(KeyCode::Backspace).press(KeyCode::Backspace);
    s.write("300").press(KeyCode::Enter).shows(&["0,3 s antes"]);
    s.row(Look::Lyrics).press(KeyCode::Enter).shows(&["Letra · LRCLIB"]);
    assert_eq!(edge(&mut s), 2);
    // Una línea más larga que su sitio ocupa varias filas, y ninguna se corta.
    let long = "夜の電車が走る街で君を待つ".repeat(5);
    let lines = vec![Line::new(0, &long), Line::new(5_000, "fin")];
    s.write("n").lyrics(Ok(Lyrics::Timed { lines, other: None, exact: true }));
    let shown: String = s.text().lines().take(8).collect();
    let shown: String = shown.chars().filter(|c| long.contains(*c)).collect();
    assert_eq!(shown, long);
}

#[test]
fn every_size_has_room_for_the_lyrics() {
    let long = "Una línea bastante más larga que las demás, que en casi ningún sitio cabe en una sola fila";
    for config in
        ["", "[layout]\nscreen = \"lyrics\"\nplayer = \"lyrics\"", "[layout]\nplayer = \"compact\"\n[lyrics]\ngap = 3"]
    {
        for width in [40, 41, 60, 71, 72, 73, 80, 100, 200] {
            for height in [14, 15, 16, 20, 24, 60] {
                let mut s = Screen::playing(width, height, config);
                s.write("k").text();
                let Lyrics::Timed { mut lines, .. } = verses(20) else { unreachable!() };
                lines[7].text = long.into();
                lines[19].text = long.into();
                let other = Some(Duration::from_secs(200));
                s.lyrics(Ok(Lyrics::Timed { lines, other, exact: true }));
                (0..22).for_each(|_| {
                    s.wait(4).text();
                });
                s.write("n").lyrics(Ok(Lyrics::Plain(vec![long.into(), "".into(), long.into()])));
                s.press(KeyCode::Down).text();
                s.write("n").lyrics(Err(long)).to_string();
                s.text();
                s.write("n").text();
            }
        }
    }
}

#[test]
fn lines_sung_at_the_same_time_go_together() {
    // Con el alfabeto de cada idioma y, debajo, cómo se lee.
    let line = |at, text: &str| Line::new(at, text);
    let lines = vec![
        line(0, "光"),
        line(0, "hikari"),
        line(10_000, "海"),
        line(10_000, "umi"),
        line(20_000, "空"),
        line(20_000, "sora"),
    ];
    let config = format!("{COLORS}[layout]\nplayer = \"lyrics\"\n");
    let mut s = Screen::playing(100, 24, &config);
    s.write("k").lyrics(Ok(Lyrics::Timed { lines, other: None, exact: true }));
    s.wait(12).text();
    assert_eq!((s.ink("hikari"), s.ink("umi"), s.ink("sora")), (Color::Gray, Color::Red, Color::Blue));
    // Sin hueco entre las dos, y con hueco hasta las siguientes.
    let (hikari, umi, sora) = (s.find("hikari").1, s.find("umi").1, s.find("sora").1);
    assert_eq!((umi, sora), (hikari + 3, umi + 3));
    assert_eq!(s.app.next_update(s.now).map(|wait| wait.as_secs() < 8), Some(true));
    // Las flechas pasan a las siguientes, no a la de al lado.
    s.press(KeyCode::Down).press(KeyCode::Enter);
    assert_eq!(s.secs(), 20.0);
    s.press(KeyCode::Up).press(KeyCode::Up).press(KeyCode::Enter);
    assert_eq!(s.secs(), 0.0);
    // En el reproductor va la primera, y después la siguiente.
    s.write("k").wait(1).shows(&["光", "海"]).hides("hikari");
}

/// Dos versos con el tiempo de cada palabra: a partir del diez, una cada segundo.
fn by_word(exact: bool) -> Lyrics {
    let line = |at, text: &str| {
        let ends = text.match_indices(' ').map(|(end, _)| end).chain([text.len()]);
        let words = ends.zip(0..).map(|(end, n)| Word { at: at + 1_000 * n, end: end as u16 }).collect();
        Line { words, ..Line::new(at, text) }
    };
    let lines = vec![Line::new(0, ""), line(10_000, "uno dos tres"), line(20_000, "cuatro")];
    Lyrics::Timed { lines, other: None, exact }
}

#[test]
fn each_word_stands_out_when_it_is_sung() {
    let (red, blue, gray) = (Color::Red, Color::Blue, Color::Gray);
    let mut s = Screen::playing(100, 24, COLORS);
    s.write("k").lyrics(Ok(by_word(true)));
    s.wait(10).hides("aproximadas");
    let inks = |s: &mut Screen| ["uno", "dos", "tres", "cuatro"].map(|word| s.ink(word));
    assert_eq!(inks(&mut s), [red, blue, blue, blue]);
    // Despierta con cada palabra, y después con la línea siguiente.
    s.after(600);
    for expected in [[blue, red, blue, blue], [blue, blue, red, blue]] {
        let wait = s.app.next_update(s.now).unwrap();
        assert!((395..=405).contains(&wait.as_millis()), "{wait:?}");
        s.now += wait;
        assert_eq!(inks(&mut s), expected);
        s.after(599);
    }
    s.wait(8);
    assert_eq!(inks(&mut s), [gray, gray, gray, red]);
    // En pausa, nunca.
    s.write(" ").text();
    assert_eq!(s.app.next_update(s.now), None);

    // Se puede ir llenando la línea, o resaltarse entera.
    let ways = [("fill", [red, red, blue, blue]), ("line", [red, red, red, blue]), ("word", [blue, red, blue, blue])];
    for (value, expected) in ways {
        let mut s = Screen::playing(100, 24, &format!("{COLORS}[lyrics]\nhighlight = \"{value}\"\n"));
        s.write("k").lyrics(Ok(by_word(true)));
        s.wait(11);
        assert_eq!(inks(&mut s), expected, "{value}");
    }
}

#[test]
fn what_stands_out_can_be_chosen() {
    let (red, blue) = (Color::Red, Color::Blue);
    let mut s = Screen::playing(100, 24, COLORS);
    s.write("k").lyrics(Ok(by_word(false)));
    s.wait(11).shows(&["Letra · LRCLIB · palabras aproximadas"]);
    let inks = |s: &mut Screen| ["uno", "dos", "tres", "cuatro"].map(|word| s.ink(word));
    assert_eq!(inks(&mut s), [blue, red, blue, blue]);
    // Con una orden, sin cerrar la letra, y en el menú.
    s.press(KeyCode::Esc).say("/letra llenando");
    s.shows(&["se resalta: se va llenando"]).write("k");
    assert_eq!(inks(&mut s), [red, red, blue, blue]);
    s.press(KeyCode::Esc).say("/letra pal");
    assert_eq!(s.app.config.lyrics.highlight, ytmusic_tui::layout::Highlight::Word);
    // La palabra va en un bloque o subrayada; con la línea entera, no.
    let has = |s: &mut Screen, mark| {
        let at = s.find("dos");
        s.terminal.backend().buffer()[at].modifier.contains(mark)
    };
    assert!(has(s.write("k"), Modifier::REVERSED));
    s.press(KeyCode::Esc).row(Look::LyricsMark).press(KeyCode::Right).shows(&["subrayada"]);
    s.press(KeyCode::Esc).write("k");
    assert!(has(&mut s, Modifier::UNDERLINED) && !has(&mut s, Modifier::REVERSED));
    s.press(KeyCode::Esc);
    s.row(Look::LyricsGuess).shows(&["calcularlo"]).press(KeyCode::Right).shows(&["la línea entera"]);
    s.press(KeyCode::Esc).write("k").hides("aproximadas");
    assert_eq!(inks(&mut s), [red, red, red, blue]);
    assert!(!has(&mut s, Modifier::UNDERLINED));
}

#[test]
fn the_player_follows_each_word() {
    let mut s = Screen::playing(100, 24, &format!("{COLORS}[layout]\nplayer = \"lyrics\"\n"));
    s.lyrics(Ok(by_word(true)));
    s.wait(11);
    assert_eq!(["uno", "dos", "tres"].map(|word| s.ink(word)), [Color::Blue, Color::Red, Color::Blue]);
    // De una que no cabe se ve el trozo por el que va.
    let text = "palabra ".repeat(20) + "final";
    let words = (0..21).map(|n| Word { at: 1_000 * n, end: (8 * n + 7).min(165) as u16 }).collect();
    let lines = vec![Line { words, ..Line::new(0, &text) }, Line::new(60_000, "otra")];
    s.write("n").sound().lyrics(Ok(Lyrics::Timed { lines, other: None, exact: true }));
    s.wait(3).shows(&["palabra"]).hides("final");
    s.wait(20).shows(&["final"]);
    assert_eq!(s.ink("final"), Color::Red);
}
