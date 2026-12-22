# ytmusic-tui

Cliente de YouTube Music para la terminal, en Rust, ligero y sin navegador.

![Pantalla principal](docs/captura.png)

**Estado: Fase 3.** Busca, muestra y reproduce canciones de YouTube Music sin iniciar sesión.
La biblioteca personal llega en la Fase 4; hasta entonces, los «me gusta» y el historial se
olvidan al cerrar.

## Antes de usarlo

Este proyecto no tiene relación con Google ni con YouTube. YouTube Music no ofrece una API
pública para clientes como este, así que usa la interna de su web:

- Puede dejar de funcionar en cualquier momento, sin aviso.
- Los [términos de YouTube](https://www.youtube.com/static?template=terms) no permiten el
  acceso automatizado sin autorización. Es para uso personal y bajo tu responsabilidad.
- Para pedir el audio se identifica como la aplicación de YouTube para visionOS, como hacen
  [ytm-rs](https://github.com/grapedjuice/ytm-rs) y [yt-dlp](https://github.com/yt-dlp/yt-dlp):
  la web no da direcciones que se puedan leer sin su propio reproductor. Es la parte más frágil.
- Si YouTube rechaza una canción, muestra su motivo y no prueba con otra identidad. No intenta
  saltarse DRM, Premium ni restricciones de edad o región, y no guarda canciones en el disco.

## Uso

En Windows 11, abre `ytmusic-tui.exe` desde Windows Terminal. Opciones: `--config ARCHIVO`,
`--config-path`, `--version` y `--help`.

| Tecla | Acción |
|---|---|
| ↑ ↓, RePág AvPág, Inicio Fin | Moverse por la lista |
| Tab | Cambiar de panel; en una búsqueda, de categoría |
| Enter / Esc | Abrir o reproducir / volver |
| / | Buscar |
| Espacio, n, p | Pausa, siguiente, anterior |
| ← → | Retroceder, avanzar |
| + - | Volumen |
| s, r, l | Aleatorio, repetir, me gusta |
| a, d, c | Añadir a la cola, quitar de ella, verla |
| v | Mostrar u ocultar el visualizador |
| t | Cambiar de tema de color |
| ? / q | Ayuda / salir |

Mientras se escribe en la búsqueda, las letras son texto: Esc sale de ella y los atajos vuelven a
funcionar. Cada atajo dice lo que ha hecho en el borde inferior del panel central, y con la ayuda
abierta también se pueden usar.

`l` marca la canción seleccionada en el panel central o, desde la barra lateral, la que suena.

## Configuración

Se crea la primera vez que se abre la aplicación, en `%APPDATA%\ytmusic-tui\config.toml`
(Linux: `~/.config/ytmusic-tui/`, macOS: `~/Library/Application Support/ytmusic-tui/`).
[config/default.toml](config/default.toml) explica cada opción y señala las que todavía no
tienen efecto.

### Visualizador

Con `v` aparecen encima del reproductor las barras de frecuencias de lo que suena, de graves a
agudos, como en [cava](https://github.com/karlstav/cava). La elección se guarda. En `[visualizer]`
se cambian las filas que ocupa (`height`) y los fotogramas por segundo (`fps`): con menos, gasta
menos CPU. Apagado o en pausa no gasta nada, y las barras no dependen del volumen.

### Temas

Por defecto usa los colores de la terminal: su fondo, su texto y el cian de su paleta. Con `t` se
recorren los temas, y el elegido se guarda en la configuración:

![Temas con colores propios](docs/temas.png)

- `terminal`, `terminal-azul`, `terminal-magenta`: los colores de la terminal.
- `rojo`, `nord`, `dracula`, `gruvbox`, `catppuccin`, `tokyo-night`, `claro`, `verde`.

En `[theme]` se puede cambiar además cualquier color suelto, por ejemplo `accent = "#ff8800"`.

Los temas con fondo propio piden a la terminal que pinte también su margen (OSC 11) y se lo devuelven
al salir (OSC 111). Si tu terminal no recupera su color, usa uno de los suyos.

## Compilar

Hace falta Rust 1.88 o posterior y, en Linux, las cabeceras de OpenSSL y ALSA (`libssl-dev` y
`libasound2-dev`).

```sh
cargo test                    # sin Internet
cargo test --lib -- --ignored # contra YouTube Music
cargo build --release
```

Desde Linux, para Windows (con `gcc-mingw-w64-x86-64` instalado):

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

El resultado es un único ejecutable, sin instalador ni bibliotecas que acompañarlo.

## Cómo está hecho

- `main.rs`: el bucle. Un hilo espera teclas; el principal duerme hasta que llega un evento
  o, si algo suena, hasta que cambia el tiempo mostrado. En pausa no despierta.
- `app.rs`: el estado y lo que hace cada acción.
- `ui/`: dibuja el estado. ratatui envía a la terminal solo las celdas que cambian.
- `player/`: cola, posición, volumen y modos. Da órdenes al motor de audio y atiende sus avisos.
- `audio/`: el motor, en su propio hilo. Descarga la canción en bloques de 256 KB, la decodifica
  (Symphonia, AAC) y guarda 8 segundos de sonido como mucho, que la salida del sistema (cpal) va
  gastando. Para saltar a otro punto usa el índice del archivo y pide solo ese fragmento.
- `spectrum.rs`: el visualizador. Analiza el audio que está a punto de sonar, que ya está en
  memoria, con la FFT de Symphonia.
- `keys.rs`, `theme.rs`, `config.rs`: teclas, temas y archivo TOML.
- `youtube/`: el cliente, en su propio hilo. Atiende una petición cada vez y guarda en memoria las
  últimas páginas. `parse.rs` convierte las respuestas en filas.

## Medidas

Linux x86-64, terminal de 120×34, 22-12-2026, con `scripts/medir.py`:

| | Fase 1 | Fase 2 | Fase 3 | Objetivo |
|---|---:|---:|---:|---:|
| RAM en reposo (RSS) | 3,3 MB | 15,9 MB | 16,9 MB | 20-40 MB |
| RAM durante la reproducción | | | 23,7 MB | menos de 70 MB |
| CPU en reposo o en pausa | 0,00 % | 0,00 % | 0,00 % | cerca de 0 % |
| CPU durante la reproducción | | | 1,8 % de un núcleo | |
| CPU con el visualizador (30 fotogramas/s) | | | 3,2 % de un núcleo | |
| Hasta la primera pantalla | 3,4 ms | 4,3 ms | 4,8 ms | lo mínimo |
| Búsqueda, de Enter a los resultados | | 413 ms | 413 ms | |
| Ejecutable de Linux / Windows | 995 / 861 KB | 1551 / 1378 KB | 2039 / 1864 KB | |

La reproducción se midió con un servidor local que imita a YouTube y PulseAudio, no con canciones
reales: YouTube rechaza las peticiones de audio desde el servidor donde se desarrolla. En Windows
faltan por medir: con la aplicación abierta, ejecuta `scripts\medir.ps1` en otra ventana.

## Licencia

MIT.
