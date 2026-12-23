# ytmusic-tui

Cliente de YouTube Music para la terminal, en Rust, ligero y sin navegador.

![Pantalla principal](docs/captura.png)

**Estado: Fase 4.** Busca, muestra y reproduce canciones de YouTube Music sin iniciar sesión, y
guarda en tu PC tus playlists, tus «me gusta», el historial y los álbumes, artistas y playlists que
elijas. Si conectas tu cuenta, también ve y cambia tus «me gusta» y tus playlists de YouTube.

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
- En algunas redes, desde octubre de 2026, YouTube deja de dar el archivo de una canción después del
  primer MiB, cerca de un minuto. Entonces sigue por los trozos (HLS) que YouTube ofrece en la misma
  respuesta, como hace ytm-rs. Es una forma de rodear ese límite y también puede dejar de servir.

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
| a, c | Añadir a la cola, verla |
| g | Guardar una canción en una playlist, o un álbum, artista o playlist en la biblioteca |
| d | Quitar lo seleccionado de la cola, de tu playlist o de la biblioteca; borrar una playlist |
| e | Cambiar el nombre de una playlist |
| v | Mostrar u ocultar el visualizador |
| t | Cambiar de tema |
| o | Personalizar: colores, disposición, visualizador y animaciones |
| ? / q | Ayuda / salir |

Mientras se escribe en la búsqueda, las letras son texto: Esc sale de ella y los atajos vuelven a
funcionar. Cada atajo dice lo que ha hecho en el borde inferior del panel central, y con la ayuda
abierta también se pueden usar.

`l` y `g` se refieren a la canción seleccionada en el panel central o, desde la barra lateral, a la
que suena.

### Lo que recomienda

«Home» empieza con canciones parecidas a las que escuchas, agrupadas por la que las trae: «Porque
escuchaste…». Elige hasta seis canciones de tu historial, de artistas distintos: cuentan más las que más
se repiten, las últimas y las que tienen «me gusta». De cada una pide a YouTube Music la lista que él pondría
a continuación y quita lo que ya has escuchado. Detrás va el inicio de YouTube Music.

No hace falta la cuenta: el historial es el de la carpeta `library` y a YouTube solo le llega el
identificador de esas canciones. Con `for_you = false` en `[ui]`, Home es solo el inicio de YouTube Music.

### Tu biblioteca

![Your Library](docs/biblioteca.png)

Para crear una playlist, pulsa `g` sobre una canción y elige «+ Nueva playlist», o hazlo desde la
sección Playlists. Las tuyas aparecen en la barra lateral. No se guarda el audio, solo qué canciones
son: para escucharlas hace falta Internet.

Todo está en la carpeta `library`, junto al archivo de configuración: un archivo de texto por
lista, con una línea JSON por elemento. Para hacer una copia de seguridad, copia la carpeta. Cada
lista admite 5000 canciones, y el historial muestra las 200 últimas.

### Tu cuenta de YouTube

Es opcional y usa la [API oficial de Google](https://developers.google.com/youtube/v3). Google pide
que cada persona use su propio proyecto, que es gratis; solo hay que crearlo una vez. En «Your
Library», elige «+ Conectar tu cuenta de YouTube» y sigue los cuatro pasos:

1. Se abre la [página de Google para uso personal](https://console.cloud.google.com/auth/overview/personal?clientType=desktop):
   acepta las condiciones, continúa y descarga el archivo JSON. Google no lo vuelve a mostrar.
2. Vuelve a la aplicación y pulsa Enter: lo encuentra en Descargas. Si está en otro sitio,
   arrástralo hasta la ventana.
3. Se abre la página de YouTube Data API v3 de tu proyecto: pulsa «Habilitar».
4. Se abre la página para entrar con tu cuenta y dar permiso. Después puedes borrar el archivo.

![Guardar una canción en la cuenta](docs/cuenta.png)

Con la cuenta conectada:

- «Your Library» muestra tus «me gusta» (solo la música), tus playlists y tus suscripciones.
- `l` marca también en tu cuenta. `g`, `d` y `e` funcionan con tus playlists de YouTube como con las
  del PC; las que se crean son privadas.

Qué conviene saber:

- La API no da los álbumes guardados ni el historial de YouTube Music.
- Google da 10 000 puntos al día a cada proyecto. Ver una lista cuesta de 1 a 10; cada cambio, unos
  50: unos 200 cambios al día.
- La aplicación no ve tu contraseña. El permiso solo sirve para YouTube, y se retira con
  «Desconectar la cuenta» o en [tu cuenta de Google](https://myaccount.google.com/connections).
- La sesión la guarda el Administrador de credenciales de Windows, cifrada con tu usuario, y nunca
  se escribe en un archivo. En Linux y macOS todavía no se guarda: dura hasta cerrar la aplicación.

## Personalizar

![Menú de personalizar](docs/personalizar.png)

Con `o` se abre el menú: `←` y `→` cambian lo elegido, se ve al momento y se guarda. Desde ahí se
cambian el tema y cada color, el fondo, la portada, los bordes, dónde va cada pieza de la pantalla y su
tamaño, la forma del visualizador y su velocidad, las animaciones y, en Windows, la ventana y el tipo de
letra. Lo que es un número o un nombre también se puede escribir, con `Enter`. Con `t` se pasa al tema
siguiente sin abrir el menú.

Lo mismo y algo más se puede escribir en `config.toml`, que se crea la primera vez que se abre la
aplicación en `%APPDATA%\ytmusic-tui\` (Linux: `~/.config/ytmusic-tui/`, macOS:
`~/Library/Application Support/ytmusic-tui/`). [config/default.toml](config/default.toml) explica cada
opción. Los cambios se aplican al volver a la terminal, sin cerrar la aplicación; si la tuya no avisa de
que ha vuelto a primer plano, al pulsar `o`. Solo `[cache]` y lo inicial de `[player]` esperan a la
próxima vez. Si algo está mal escrito, dice en qué archivo y línea, y sigue con lo que tenía.

### Temas

Por defecto usa los colores de la terminal: su fondo, su texto y el cian de su paleta. Hay otros diez:

![Temas con colores propios](docs/temas.png)

- `terminal`, `terminal-azul`, `terminal-magenta`: los colores de la terminal.
- `rojo`, `nord`, `dracula`, `gruvbox`, `catppuccin`, `tokyo-night`, `claro`, `verde`.

Un tema tuyo es un archivo de la carpeta `themes`, junto a `config.toml`, y se llama como el archivo. Lo
más rápido es crearlo desde el menú: cambiar un color de un tema incluido crea `mi-tema`, y «Crear un
tema a partir de este» lo hace con el nombre que elijas. Solo lleva lo que cambia:

```toml
[theme]
base = "nord"                                # el tema del que parte
accent = "#ff9e64"
border_active = ["#ff5a50", "#fabd2f"]       # un degradado

[layout]
rows = ["player", "visualizer", "panels", "search"]
borders = "thick"

[animations]
enabled = true
```

Para compartirlo basta con pasar el archivo. En [ejemplos](ejemplos) hay dos para copiar a la carpeta
`themes`: `atardecer`, con animaciones y otra disposición, y `minimo`, sin bordes ni barra lateral.

![El tema atardecer](docs/atardecer.png)

Se aplican por capas: los valores por defecto, los del tema y, encima, los de `config.toml`. Por eso un
tema puede llevar `[theme]`, `[layout]`, `[symbols]`, `[animations]`, `[visualizer]` y `[background]`, y lo
que se elige en el menú gana siempre.

Los temas con fondo propio piden a la terminal que pinte también su margen (OSC 11) y se lo devuelven
al salir (OSC 111). Si tu terminal no recupera su color, usa uno de los suyos. Si tiene una imagen de
fondo, el margen se queda con ella: elige el fondo de la terminal en el menú, o la ventana propia.

### Disposición y símbolos

En `[layout]`: `rows` es lo que hay de arriba abajo y `panels`, de izquierda a derecha; lo que se quita
no se ve. También el ancho de la barra lateral, el reproductor en una línea, las columnas de las listas
y su orden, y los bordes, que admiten ocho caracteres cualesquiera. En `[symbols]`, los de la barra de
progreso, el corazón y los del reproductor.

### Visualizador y animaciones

Con `v` aparecen las barras de frecuencias de lo que suena, de graves a agudos, como en
[cava](https://github.com/karlstav/cava). En `[visualizer]` se cambian su forma (`bars`, `mirror`,
`leds`, `line`), su altura, el ancho y la separación de las barras y los fotogramas por segundo, de 5 a
240. Mientras suena algo, el menú dice cuántos salen de verdad. La terminal no enseña más de los que da
la pantalla, y cada uno gasta: con 30 fotogramas, un 2,5 % de un núcleo; con 60, un 4,2 %; con 144, un
5,7 %, y con 240, un 8,7 %.

En `[animations]` se activan la marca de la canción que suena y la de carga, con los fotogramas que
quieras; el giro del degradado del borde; el desplazamiento de los títulos largos, y la aparición de las
listas. Están apagadas por defecto y solo se mueven mientras algo suena o carga: en pausa no gastan
nada. Lo que más escribe en la terminal es el borde (unos 100 KB por segundo); `border = false` lo deja
quieto.

### Portadas y fondo

En las listas, cada canción lleva su portada a la izquierda, donde estaría el número. En la fila «Portadas en
las listas» del menú se elige el tamaño, o ninguna para que quepan más canciones; en `config.toml` es
`list_covers`. Solo se piden las de las canciones que se ven.

Debajo de la barra lateral se ve la portada de lo que suena, si hay sitio: en las canciones, el centro
cuadrado de la miniatura que da YouTube, y en los vídeos, la miniatura entera. Se quita en el menú o con
`show_covers = false` en `[ui]`.

Las portadas son imágenes de verdad en las terminales que saben pintarlas (Sixel): Windows Terminal desde
la versión 1.22, WezTerm, foot, Konsole y otras. La aplicación se lo pregunta a la terminal al abrirse; si no
puede, las hace con caracteres, cuatro puntos por celda, y con la letra más pequeña salen más nítidas. La
fila «Portadas nítidas» del menú dice qué puede la tuya.

![Una imagen de fondo y la portada, con caracteres](docs/fondo.png)

Detrás de todo puede haber una imagen JPG o PNG, o un GIF. Pon los archivos en la carpeta `fondos`, junto a
`config.toml`, y elige uno en la fila «Imagen de fondo» del menú; con `Enter` se puede escribir la ruta de
otro sitio. En `[background]` se cambia también cuánto se nota y a cuántos fotogramas va un GIF, que solo
se mueve mientras suena algo.

El fondo se hace siempre con caracteres, para poder escribir encima. Los vídeos no valen: habría que decodificarlos todo el rato, y eso
gasta mucho más que la música. Un trozo corto convertido a GIF hace lo mismo.

En la fila «Fondo» se elige entre el del tema y el de la terminal, que deja los demás colores del tema.

### Ventana propia y tipo de letra

Dentro de una terminal, la letra, el margen y la imagen de fondo que tenga son cosa de la terminal, y un
programa no los puede cambiar. En Windows, la fila «Ventana propia» del menú abre la aplicación en una
ventana suya: ahí todo el fondo es de la aplicación, y el tipo de letra y su tamaño se cambian al momento,
en sus filas del menú. Con `Enter` se abre ya, y la música se para; las flechas lo dejan para la próxima
vez. En `config.toml` son `[window]` y `[font]`.

Esa ventana es la consola clásica de Windows (`conhost.exe`), que viene con el sistema. Sus letras se
dibujan de una forma más sencilla que en Windows Terminal. Si no se puede abrir, la aplicación sigue en la
terminal y dice por qué.

En las demás terminales, en Linux y en macOS, la letra se cambia en los ajustes de cada terminal.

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
  gastando. Para saltar a otro punto usa el índice del archivo y pide solo ese fragmento. Si falla la
  red, insiste durante algo más de un minuto antes de dar la canción por perdida.
- `library.rs`: la biblioteca del PC. Lee cada lista al abrirla; en memoria solo quedan los nombres
  de las playlists y qué canciones tienen «me gusta».
- `account/`: la cuenta de YouTube, en un hilo que solo existe si se usa. `oauth.rs` pide el permiso
  (OAuth 2.0 con PKCE), `data.rs` habla con la API y `secret.rs` guarda la sesión en el sistema.
- `spectrum.rs`: el visualizador. Analiza el audio que está a punto de sonar, que ya está en
  memoria, con la FFT de Symphonia. `timer.rs` pide a Windows esperas de 1 ms mientras se mueve: sin eso
  no pasaría de unos 30 fotogramas por segundo.
- `pictures.rs`: el hilo que prepara las portadas y el fondo, que solo existe si hacen falta; de cada imagen
  queda en memoria lo que ocupa en pantalla (16 MB como mucho en un GIF). `image.rs` las lee y las convierte
  en caracteres, y `sixel.rs` pregunta a la terminal si las sabe pintar y le manda solo las que cambian.
- `window.rs`: la ventana propia y el tipo de letra, en Windows.
- `config.rs`: mezcla los valores por defecto, los del tema y los de la persona, y guarda cada cambio
  sin tocar las demás líneas del archivo. `theme.rs`, `layout.rs` y `keys.rs`: colores, disposición y
  teclas.
- `youtube/`: el cliente, en su propio hilo. Atiende una petición cada vez y guarda en memoria las
  últimas páginas. `parse.rs` convierte las respuestas en filas.

## Medidas

Linux x86-64, terminal de 120×34, 23-12-2026, con `scripts/medir.py`:

| | Fase 1 | Fase 2 | Fase 3 | 0.5.0 | 0.6.0 | 0.7.0 | 0.8.0 | 0.9.0 | Objetivo |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| RAM en reposo (RSS) | 3,3 MB | 15,9 MB | 16,9 MB | 17,0 MB | 17,4 MB | 17,3 MB | 17,9 MB | 19,0 MB | 20-40 MB |
| RAM durante la reproducción | | | 23,7 MB | | 24,2 MB | 24,2 MB | 25,2 MB | 24,5 MB | menos de 70 MB |
| CPU en reposo o en pausa | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | cerca de 0 % |
| CPU durante la reproducción | | | 1,8 % de un núcleo | | 1,0 % | | 2,2 % | 1,8 % | |
| … con todas las animaciones | | | | | 2,1 % | | | | |
| … y el visualizador (30 fotogramas/s) | | | 3,2 % (sin animaciones) | | 2,4 % | 2,5 % (sin animaciones) | | | |
| Hasta la primera pantalla | 3,4 ms | 4,3 ms | 4,8 ms | 4,5 ms | 3,0 ms | 4,5 ms | 5,8 ms | 4,8 ms | lo mínimo |
| Búsqueda, de Enter a los resultados | | 413 ms | 413 ms | 454 ms | 419 ms | 416 ms | 426 ms | 406 ms | |
| Ejecutable de Linux / Windows | 995 / 861 KB | 1551 / 1378 KB | 2039 / 1864 KB | 2309 / 2138 KB | 2491 / 2306 KB | 2524 / 2349 KB | 3084 / 2957 KB | 3163 / 3038 KB | |

La CPU de la reproducción se mide en unos nueve segundos, con canciones distintas en cada fase: sirve
para ver el orden de magnitud, no para comparar décimas.

Con la 0.8.0, lo que añaden las imágenes mientras suena algo:

| | CPU de un núcleo | RAM | Bytes por segundo a la terminal |
|---|---:|---:|---:|
| Sin portada ni fondo | 2,0 % | 24,8 MB | 38 |
| Con portada | 2,2 % | 25,2 MB | 38 |
| Con portada e imagen de fondo | 2,2 % | 25,0 MB | 73 |
| … y un GIF a 10 fotogramas/s | 2,8 % | 26,2 MB | 54 000 |
| Imagen de fondo y visualizador a 60 | 5,4 % | 30,4 MB | 6 700 |
| En pausa, con cualquiera de ellos | 0,00 % | 30,4 MB | 0 |

Con la 0.9.0, las portadas de las listas (tres filas por canción, 50 canciones):

| | Quieta | Bajando sin parar, 30 veces por segundo | Sonando |
|---|---:|---:|---:|
| Sin portadas | 0,00 %, 18,1 MB | 1,9 %, 56 KB/s | 2,0 %, 24,9 MB |
| Hechas con caracteres | 0,00 %, 17,2 MB | 5,6 %, 102 KB/s | 2,0 %, 23,9 MB |
| Nítidas | 0,00 %, 17,4 MB | 9,4 %, 653 KB/s | 1,8 %, 24,5 MB |

Eso es lo que gasta la aplicación; dibujar un GIF o muchas portadas también le da trabajo a la terminal.
Leer JPG, PNG y GIF
añade unos 600 KB al ejecutable.

Con 5000 «me gusta» y 50 playlists, la primera pantalla tarda 7,4 ms y la aplicación ocupa 17,7 MB;
abrir una lista de 5000 canciones, unos 4 ms (con la versión 0.4.0).

La reproducción se midió con un servidor local que imita a YouTube y PulseAudio, no con canciones
reales: YouTube rechaza las peticiones de audio desde el servidor donde se desarrolla. En Windows
faltan por medir: con la aplicación abierta, ejecuta `scripts\medir.ps1` en otra ventana.

## Licencia

MIT.
