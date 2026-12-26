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
| / | Buscar o escribir una orden |
| : | Escribir una orden: ver [Buscar y dar órdenes](#buscar-y-dar-órdenes) |
| Espacio, n, p | Pausa, siguiente, anterior |
| ← → | Retroceder, avanzar; en un menú en una línea o en tarjetas, pasar de una a otra |
| Mayús ← → | Retroceder, avanzar, en cualquier sitio |
| + - | Volumen |
| s, r, l | Aleatorio, repetir, me gusta |
| a, c | Añadir a la cola, verla |
| g | Guardar una canción en una playlist, o un álbum, artista o playlist en la biblioteca |
| i | Crear una playlist [con enlaces de YouTube](#playlists-con-enlaces-de-youtube), o añadirlos a la tuya |
| d | Quitar lo seleccionado de la cola, de tu playlist o de la biblioteca; borrar una playlist |
| e | Cambiar el nombre de una playlist |
| f | Ver la portada de lo que suena en grande |
| k | Ver la [letra](#la-letra), que sigue a la canción |
| , . | Atrasar y adelantar la letra, si no va a la par |
| v | Mostrar u ocultar el visualizador |
| t | Cambiar de tema |
| o | Personalizar: colores, fondo, pantalla, secciones, reproductor, volumen, animaciones y ventana |
| ? / q | Ayuda / salir |

Son las que vienen puestas: cualquiera se puede [cambiar](#cambiar-las-teclas).

Mientras el buscador está abierto, las letras son texto: Esc lo cierra y los atajos vuelven a funcionar. Cada atajo dice lo que ha hecho en el borde inferior del panel central, y con la ayuda
abierta también se pueden usar.

`l` y `g` se refieren a la canción seleccionada en el panel central o, desde la barra lateral, a la
que suena.

También se puede usar el ratón: un clic abre una sección, elige una canción (y otro la pone), pulsa los botones
del reproductor o va a un punto de la barra de progreso; el volumen se arrastra, la rueda baja por la lista que
tiene debajo, y con el botón derecho se [cambia](#cada-sección) lo que hay debajo. Nada lo necesita. Mientras está encendido, la terminal no selecciona texto si no mantienes
`Mayús`, y se pega con `Ctrl+V`. Se apaga en el menú, en «Ratón».

### Buscar y dar órdenes

![Buscar, poner una playlist desde la segunda canción y en bucle, bajar el volumen y cambiar de tema](docs/ordenes.gif)

Con `/` se abre el buscador en el centro. Enseña lo que tienes (secciones, playlists, «me gusta», lo que has
escuchado) y, cuando dejas de escribir un momento, lo que sugiere YouTube Music: la canción que elijas suena, y
un artista, un álbum o una playlist se abren. La primera fila siempre es buscar lo que has escrito.

Si empieza por `/` es una orden, y la tecla `:` abre el buscador con esa barra ya puesta. Debajo salen las
órdenes que hay, y al escribir una, sus opciones. `Tab` completa la fila elegida, y con la caja vacía
salen lo último que has escrito y lo último que has escuchado.

Detrás del nombre, `/play` admite estas opciones, en cualquier orden:

| Opción | Lo que hace |
|---|---|
| `r` | En bucle; `r1` repite una sola canción y `r0` quita el bucle |
| `2` | Empieza por la segunda canción |
| `s` | Aleatorio |
| `1:30` | Empieza en ese minuto |
| `v40` | Pone el volumen al 40 % |
| `q` | Al final de la cola, sin cortar lo que suena |

Busca primero entre lo tuyo y después en YouTube Music. `album`, `artista`, `playlist` o `cancion` delante del
nombre buscan solo eso, y un nombre entre comillas no se confunde con las opciones:

    /play rock r 2                        tu playlist «rock», en bucle y desde la segunda
    /play album un verano sin ti s        el álbum, en aleatorio
    /play artista rosalía v40             sus canciones más oídas, con el volumen al 40 %
    /play "blink 182" r                   el nombre lleva un número

Detrás de una canción suelta siguen otras parecidas; con `similar = false` en `[player]`, no.

| Orden | Lo que hace |
|---|---|
| `/play nombre r 2` | Pon una playlist, álbum, artista o canción |
| `/pausa` | Para la música, o la sigue |
| `/siguiente 2` | Pasa a la canción siguiente |
| `/anterior` | Vuelve a la canción anterior |
| `/saltar 1:30` | Va a un punto de la canción |
| `/volumen 50` | Cambia el volumen |
| `/repetir todo` | En bucle: la lista, una canción o nada |
| `/aleatorio sí` | Mezcla las canciones de la cola |
| `/cola 5` | Abre la cola |
| `/agregar nombre` | Pon algo al final de la cola |
| `/megusta` | Marca con ♥ la canción elegida, o la que suena |
| `/guardar playlist` | Guarda la canción en una playlist tuya |
| `/nueva nombre` | Crea una playlist en este PC |
| `/enlaces nombre https://…` | Crea una playlist con enlaces de YouTube, o los añade a la que se llama así |
| `/buscar texto` | Busca en YouTube Music |
| `/ir sección` | Abre una sección, una playlist o lo que tengas guardado |
| `/tema nord` | Cambia de tema |
| `/fondo gato.gif` | Cambia la imagen de fondo |
| `/dibujo matrix` | Cambia el dibujo que se mueve detrás |
| `/visualizador espejo` | Enseña u oculta las barras de sonido |
| `/animaciones sí` | Enciende o apaga las animaciones |
| `/taller fondos` | Mira, copia, edita y prueba pantallas, reproductores y animaciones |
| `/crear fondo mi lluvia` | Crea una pantalla, un reproductor o una animación tuya, o una playlist |
| `/letra` | Enseña la letra de lo que suena; `/letra +0,5` la adelanta medio segundo y `/letra linea` resalta la línea entera |
| `/fuente Consolas 14` | Cambia el tipo de letra y su tamaño, en la ventana propia |
| `/portada` | Enseña en grande la portada de lo que suena |
| `/personalizar volumen` | Abre el menú de colores, disposición y animaciones |
| `/seccion library` | Cambia una sección: dónde va, su forma, su fondo, su borde… |
| `/poner layout.borders double` | Cambia cualquier opción de la configuración |
| `/quitar` | Quita lo que está elegido en la lista |
| `/renombrar` | Cambia el nombre de tu playlist |
| `/cuenta` | Conecta tu cuenta de YouTube, o abre lo que tiene |
| `/teclas` | Cambia las teclas |
| `/ayuda` | Enseña los atajos de teclado |
| `/salir` | Cierra YouTube Music |

Todas tienen también su nombre en inglés y casi todas uno corto: `/p`, `/vol`, `/t`… `/poner` cambia cualquier
opción de `config.toml`, y las va enseñando con lo que admite cada una.

En `[search]` se cambian el tamaño del cuadro y si se apaga lo de detrás. Con `online = false` lo que escribes
no sale del PC hasta que pulsas `Enter`: las sugerencias de YouTube Music también son de su API interna, y para
darlas recibe el texto cada vez que paras.

Si prefieres la barra de antes, apaga «Buscador en el centro» en el menú: `/` y `:` escriben entonces en la
barra, sin nada en medio y sin sugerencias, y las órdenes se despliegan pegadas a ella. «Barra fija para buscar»
elige si se ve siempre, arriba o abajo, o solo mientras escribes.

### Cambiar las teclas

![Cambiar una tecla y darle una orden a otra](docs/teclas.png)

Con `?` y `Enter`, con `/teclas` o en el menú, en «Cambiar las teclas…», sale todo lo que hace la aplicación, en
grupos (`Tab` pasa al siguiente). `Enter` sobre lo que quieras y pulsas la tecla nueva: ya está cambiada y guardada.
Puede llevar `Ctrl`, `Alt` o `Mayús`.

- `+` le añade otra tecla sin quitarle la que tenía, y `Supr` le devuelve la de siempre.
- Si la tecla ya hacía otra cosa, dice cuál y pregunta antes de quitársela.
- En «Tuyas», una tecla puede dar cualquier [orden](#buscar-y-dar-órdenes): `F5` para `/play rock r`, `Ctrl+N` para
  `/tema nord`…
- «Dejar todas las teclas como venían…», al final de «Tuyas», lo deshace todo menos esas órdenes.

Un `•` marca las que has cambiado. En la configuración están en `[keys]` y `[shortcuts]`. Pongas lo que pongas, dentro
de un cuadro las flechas, `Enter`, `Esc` y `Tab` sirven para moverse, y `Ctrl+C` cierra la aplicación si no le das otra
cosa que hacer. Algunas teclas se las queda la terminal y no llegan nunca: en Windows Terminal, por ejemplo,
`Ctrl+Mayús+T`, que abre una pestaña. Si pulsas una y no pasa nada, es eso.

### La letra

![La letra sigue a la canción](docs/letra.gif)

Con `k` se ve la letra de lo que suena, y sigue a la canción palabra por palabra; la línea por la que va está
siempre a la vista. Con `↑` y `↓` se elige otra línea y con `Enter` se salta a ese punto de la canción; con el ratón
basta un clic. Los controles de la música siguen valiendo.

Viene de [LRCLIB](https://lrclib.net), un servicio abierto y gratis que mantienen sus usuarios y que no pide
cuenta. YouTube Music [solo da las letras completas con Premium](https://9to5google.com/2026/02/07/youtube-music-lyrics-premium/),
así que no se usan. Por eso:

- Muchas canciones traen el momento de cada palabra. De las que solo traen el de cada línea se calcula, y arriba lo
  dice: «palabras aproximadas». Con quince canciones de las que se sabían los tiempos de verdad, la mitad de las
  palabras calculadas quedó a menos de un cuarto de segundo de su sitio, y una de cada diez, a más de uno.
- Hay canciones sin letra, y otras que la tienen sin tiempos: se puede leer, pero no sigue a la canción. En cada
  caso lo dice.
- Algunas traen cada línea dos veces, como el japonés y debajo cómo se lee: las dos se resaltan a la vez.
- Si los tiempos son de otra versión, avisa. Con `.` y `,` la letra se adelanta o se atrasa un cuarto de segundo;
  vale para esa canción, hasta cerrar la aplicación.
- Solo se pide mientras se está viendo. A LRCLIB le llega el título, el artista y lo que dura la canción, y
  nada más. No se guarda en el disco: en memoria quedan las ocho últimas.

En el menú, en «Karaoke», se elige qué se resalta: cada palabra, la línea según se va llenando o la línea entera. La
palabra puede ir en un bloque, subrayada o solo con su color, y donde los tiempos son calculados se puede volver a la
línea entera. También se cambian el sitio de las líneas, el hueco entre ellas, la portada y cuánto se adelantan
todas: con unos altavoces Bluetooth, que suenan un poco más tarde, viene bien atrasarlas. Los colores están con los
demás, y el de la línea que suena puede ser un degradado. Para tenerla siempre a la vista hay una pantalla y un
reproductor «con la letra», y en los [tuyos](#la-pantalla-y-el-reproductor) es la pieza `k` y los campos `{letra}` y
`{letra-despues}`.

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

### Playlists con enlaces de YouTube

En Playlists, elige «+ Playlist con enlaces», o pulsa `i` en cualquier sitio. Se abre un cuadro: pega ahí los
enlaces, uno o muchos, en la misma línea o cada uno en la suya, y pulsa `Enter`. Van saliendo las canciones con su
artista y su duración; con `Supr` quitas la que no quieras. Cuando estén todas, `Enter` otra vez y el nombre.

Con una playlist tuya abierta o elegida, `i` las añade a esa, sin repetir las que ya tiene. También se puede pegar
un enlace en el buscador, o escribirlo todo de una vez: `/enlaces Viaje https://youtu.be/…`.

- Valen los enlaces de canciones, vídeos, Shorts, álbumes, playlists y mixes, de youtube.com, youtu.be y
  music.youtube.com.
- Un enlace a una canción que se copió desde una playlist añade solo esa canción. `Tab` añade la playlist entera.
- De un mix, que YouTube cambia cada vez, se guardan las canciones que da en ese momento.
- Las playlists privadas no se pueden leer: ponlas como «No listada» o «Pública» en YouTube. Lo que no se puede
  añadir sale marcado con ✗ y el motivo.
- La playlist se queda en este PC, no en tu cuenta de YouTube. Se guarda qué canciones son, no el audio.

### Seguir donde lo dejaste

Al abrir la aplicación están la cola, la canción, su segundo, el volumen y los modos de la última vez. Empieza en
pausa: `Espacio` sigue. Se guarda al cambiar de canción, al pausar y al cerrar, también con la X de la ventana; si
el programa se corta de golpe o se apaga el equipo, sigue por el principio de esa canción o por la última pausa. Con `resume = false`
en `[player]`, o en el menú (`o`, «Música»), no se guarda nada y se borra lo que hubiera.

### Teclas multimedia

En Windows, las teclas de reproducir, pausar, siguiente y anterior funcionan también con otra ventana delante, igual
que los botones de unos auriculares, y la canción sale en el panel multimedia del sistema. Las reparte Windows, que
las manda al último programa que haya sonado: la aplicación no lee el teclado. Si las prefieres para otro programa,
se apagan en el mismo sitio o con `media_keys = false`. En Linux y macOS todavía no están.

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

Con `o` se abre el menú, que está en grupos: `Tab` pasa al siguiente, `←` y `→` cambian lo elegido, se ve al
momento y se guarda. Lo que es un número o un nombre también se puede escribir, con `Enter`. Con `t` se
pasa al tema siguiente sin abrir el menú.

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
top = ["player", "visualizer"]
borders = "thick"

[sections.library]
shape = "nav"                                # en una línea, como un menú de navegación

[animations]
enabled = true
```

Para compartirlo basta con pasar el archivo. En [ejemplos](ejemplos) hay cuatro para copiar a la carpeta
`themes`: `atardecer`, con animaciones y otra disposición; `minimo`, sin bordes ni barra lateral;
`nocturno`, con un cielo que se mueve, y `cabina`, con cada [sección](#cada-sección) a su manera.

![El tema atardecer](docs/atardecer.png)

Se aplican por capas: los valores por defecto, los del tema y, encima, los de `config.toml`. Por eso un
tema puede llevar todas las secciones que cambian lo que se ve, y lo que se elige en el menú gana siempre. La
imagen y el dibujo de fondo son la excepción: el menú los guarda con el tema que esté puesto, y al volver a él
vuelven los suyos. Los de un tema incluido van a un archivo con su nombre en `themes`; si se borra, vuelve a
ser el de siempre.

Los temas con fondo propio piden a la terminal que pinte también su margen (OSC 11) y se lo devuelven
al salir (OSC 111). Si tu terminal no recupera su color, usa uno de los suyos. Si tiene una imagen de
fondo, el margen se queda con ella: elige el color de fondo de la terminal en el menú, o la ventana propia.

### Cada sección

![Library en una línea con iconos, las canciones en tarjetas y cada cuadro con su fondo](docs/secciones.gif)

Library, tus playlists, la lista de canciones, el reproductor, el visualizador, la portada, la letra, la cola, el
nombre de lo que suena, la barra para buscar, las teclas y un texto tuyo se cambian por separado. En el menú, en
«Secciones», `←` y `→` mueven la elegida: arriba, a la izquierda, a la derecha, abajo o que no se vea. Con `Enter`, o
con un clic derecho encima de ella, se abre su cuadro, que se aparta para que se vea cómo va quedando:

- **Forma.** Library puede ser una lista, ir en una línea como un menú de navegación, en botones o solo con iconos.
  Las canciones, en una tabla, en dos líneas o en tarjetas con su miniatura. La cola, en una lista o en una fila; la
  letra, entera o solo la línea que suena; la portada, sola o con el título. El reproductor y el visualizador tienen
  sus propios [diseños](#la-pantalla-y-el-reproductor).
- **Iconos.** Símbolos que tiene cualquier tipo de letra, emojis o los de [Nerd Fonts](https://www.nerdfonts.com).
- **Fondo, borde, título y colores**, también el del borde, el del título y el de la fila elegida, el sitio del título,
  el margen y el tamaño. Si solo eliges el fondo, las letras se aclaran u oscurecen lo justo para que se lean encima.
- **Entradas de Library.** Cuáles se ven, en qué orden, cómo se llama cada una y su icono, que puede ser cualquier
  símbolo o emoji.

`Supr` deja una fila como venía, y «Dejarla como venía», la sección entera. Todo queda en `config.toml`, con una tabla
para cada una, y también puede ir en un tema:

```toml
[layout]                       # los cuatro lados de la lista; lo que no esté en ninguno no se ve
top = ["library"]
left = ["playlists", "cover"]
right = ["queue"]
bottom = ["player"]

[sections.library]
shape = "nav"
icons = "simple"
background = "#1a1b26"

[sections.list]
shape = "cards"

[sections.queue]
title = "♫ {}"                 # {} es el título de siempre
borders = "double"
border_color = "accent"

[names]
liked = "Favoritas"

[icons]
liked = "💜"
```

En una línea o en tarjetas, las cuatro flechas van de una cosa a otra; para avanzar en la canción sin salir de ahí,
`Mayús` y la flecha. En una pantalla dibujada, el sitio lo dice su plano, y lo demás se cambia igual. Donde una sección
no cabe se queda sin dibujar, y el menú lo dice.

### La pantalla y el reproductor

![Elegir un reproductor y una pantalla, usar los botones y dibujar un reproductor propio](docs/disenos.gif)

En el menú, en «Pantalla», se eligen por separado y se ven al momento. Además de los de siempre, vienen incluidos
estos reproductores: tarjeta, con botones, centrado, casete, fino y con la letra.

![Los reproductores que vienen incluidos](docs/reproductores.png)

Y estas pantallas: dos columnas, tres columnas, portada grande, mínima, con la letra y con el menú arriba. Cada una
propone un reproductor, que luego se puede cambiar por otro.

![Las pantallas que vienen incluidas](docs/pantallas.png)

Las dos cosas se pueden hacer enteras. `Enter` sobre ellas, o `/taller`, abre el taller, que las enseña a la
derecha: «Crear uno nuevo…» abre un archivo de texto que ya funciona, `e` hace una copia de uno incluido, y cada
vez que se guarda el archivo se ve el cambio. Una pantalla es un plano, donde cada letra es una pieza:

```
borders = "none"
s = { width = 24, title = "Mi música" }
===
sslllcc
pplllcc
iilllcc
rrrrrrr
```

`l` es la lista, `s` las secciones, `p` tus playlists, `i` la portada, `c` la cola, `k` la letra y `r` el reproductor; hay
también barras de sonido, barra para buscar, ayuda, el nombre de lo que suena y textos tuyos. Las letras de cada
pieza forman un rectángulo, y cada una admite su tamaño, su marco, su título y su color de fondo.

Un reproductor se escribe tal como se ve, con lo que cambia entre llaves:

```
buttons = "round"
colors = { titulo = "#ffcc00", play = "accent" }
===
 ##########  {titulo}{>}
 ##########  {artista}{>}
 ##########
 ##########  {anterior} {play} {siguiente}{>}{volumen}
 ##########
 {tiempo} {progreso} {total}
```

La [guía](disenos/guia.txt) cuenta todo lo que se puede poner, y se abre desde el taller. Los archivos están
junto a `config.toml`, en `pantallas` y `reproductores`: se pueden pasar a otra persona sin más. Si uno tiene un
error, dice en qué línea y se ve el de siempre hasta que se arregla; donde un plano no cabe, también.

### Disposición y símbolos

En `[layout]` están también el ancho de las columnas de los lados, las columnas de las listas y su orden, y los
bordes de todo lo que no tenga los suyos, que admiten ocho caracteres cualesquiera. `rows` y `panels`, de versiones
anteriores, siguen valiendo. En `[symbols]`, los de los botones, la barra de progreso y el corazón.

### Volumen y visualizador

El volumen se dibuja en el borde del reproductor, según el nivel. En `[volume]` se elige la forma (`stairs`,
una escalera; `bars`, líneas; `blocks`, `slider`, `dots`, `ascii` o solo el número), el ancho y, si se quiere,
los caracteres. Al cambiarlo se ve un momento en grande. El color, que puede ser un degradado, es `volume` en
`[theme]`.

Con `v` aparecen las barras de frecuencias de lo que suena, de graves a agudos, como en
[cava](https://github.com/karlstav/cava). En `[visualizer]` se cambian su forma (`bars`, `mirror`,
`leds`, `line`), su altura, el ancho y la separación de las barras.

### Animaciones

![Volumen, portada en grande y cambios de sección, de cuadro y de tema](docs/animaciones.gif)

![Un fondo que se desliza y la fila elegida pasando de una canción a otra](docs/fluidez.gif)

Están apagadas por defecto: se encienden en el menú o con `enabled = true` en `[animations]`. Entonces hay:

- Un paso al abrir una sección, cambiar de pestaña, terminar de cargar, abrir un cuadro, cambiar de canción y
  cambiar de tema. Para cada uno se elige entre doce (cortina, persiana, descifrar, lluvia de código,
  interferencia, fuego…), uno tuyo, al azar o ninguno, en `[transitions]`, con lo que dura y sus letras.
- Un dibujo mientras carga una sección: un casete, un vinilo, un ecualizador, una onda, un radar, la lista en
  gris o uno tuyo.
- Los símbolos de la canción que suena y de lo que carga, el degradado del borde, que da vueltas o hace lo que
  diga tu fórmula, y los títulos largos que se desplazan. Lo que más escribe en la terminal es el borde (unos
  100 KB por segundo); `border = false` lo deja quieto.

Detrás de todo puede moverse un dibujo hecho con letras: lluvia de código, lluvia, nieve, estrellas, un viaje
espacial, olas, fuego, plasma, burbujas o notas. Se elige en «Dibujo que se mueve», y en `[scene]` se cambian
cuánto se nota, cuánto hay y sus letras. La nieve, la lluvia, las burbujas, las notas, las olas y el viaje van con puntos
finos (`⠂⠶`), ocho por casilla, así que se mueven más seguido que las letras; con `dots = false` van con letras. También vale uno tuyo.

Todo va a los mismos fotogramas por segundo, 60 si no dices otra cosa: es `fps` en `[ui]`, de 10 a 240, o «Fotogramas
por segundo de todo» en el menú, que dice además cuántos salen de verdad. Si tu pantalla es de 120 o de 144, ponlo
igual; con más de los que da la pantalla no se nota nada y se gasta más. La fila elegida, los colores, la barra de progreso al
saltar a otro punto y la letra de la canción cambian poco a poco; se apaga con `smooth = false`. Si detrás se ve el fondo
de la terminal, que puede ser una imagen, la fila cambia de golpe: cualquier color intermedio la taparía. Cada dibujo se manda a la terminal entero y de una vez, para que
no se vea a medio pintar.

Todo se mueve solo mientras algo suena, carga o cambia: en pausa no gasta nada. La excepción es «Se mueve
también sin música», que hay que pedir.

### Crear animaciones

![El taller: hacer una animación, cambiarla en el editor y verla al momento](docs/taller.gif)

Transiciones, fondos que se mueven, dibujos de carga y barras de sonido se pueden hacer enteros. En el menú,
«Crear y probar animaciones…» abre el taller, y también lo hace `Enter` sobre cualquiera de ellas o `/taller`.
A la izquierda está la lista y a la derecha, la elegida en marcha:

- «Crear una nueva…» pide un nombre y abre un archivo de texto con una animación sencilla que ya funciona. Lo
  mismo hace `/crear fondo mi lluvia`; con `transicion`, `carga` o `barras`, las demás.
- `e` abre el archivo de la elegida. De las que vienen incluidas hace antes una copia tuya.
- Con el taller abierto, cada vez que se guarda el archivo se ve el cambio, sin cerrar nada. Si hay un error,
  dice cuál.
- `Enter` la usa: `←` y `→` eligen en qué momento va una transición. `d` borra una tuya, y lo pregunta antes.

Un archivo tiene las opciones arriba y, después de una línea con `===`, el dibujo, con los cuadros separados por
`---`. Esto es una transición entera:

```
duration = 900
paint = { ">" = "#ff5a50", "=" = "#ff8700" }
===
      ___
  ~==|   \__
~~===| o  __>
  ~==|___/
```

En vez de un dibujo, o además, valen fórmulas cortas. Este fondo late con los graves:

```
level = "bass * (1 - d)"
colors = ["#7aa2f7", "#ff79c6"]
```

La [guía](animaciones/guia.txt) cuenta todo lo que se puede poner, y se abre desde el taller. Los archivos están
junto a `config.toml`, en `transiciones`, `fondos`, `cargas` y `barras`: se pueden pasar a otra persona sin más.
Una fórmula solo hace cuentas: no puede leer archivos, ni usar Internet, ni quedarse dando vueltas.

El taller se duerme al minuto de no tocar nada. Lo que se mueve con la música la analiza mientras suena, como el
visualizador, aunque las barras no se vean.

### Portadas

![La portada en grande](docs/grande.png)

En las listas, cada canción lleva su portada a la izquierda, donde estaría el número. En la fila «Portadas en
las listas» del menú se elige el tamaño, o ninguna para que quepan más canciones; en `config.toml` es
`list_covers`. Solo se piden las de las canciones que se ven.

Debajo de la barra lateral se ve la de lo que suena, si hay sitio: en las canciones, el centro cuadrado de la
miniatura que da YouTube, y en los vídeos, la miniatura entera. Se quita en el menú o con
`show_covers = false` en `[ui]`. Con `f` se ve en grande, con lo que viene después.

Son imágenes de verdad en las terminales que saben pintarlas (Sixel): Windows Terminal desde la versión 1.22,
WezTerm, foot, Konsole y otras. La aplicación se lo pregunta a la terminal al abrirse; si no puede, las hace
con caracteres, cuatro puntos por celda, y con la letra más pequeña salen más nítidas. La fila «Imágenes
nítidas» del menú dice qué puede la tuya. La de lo que suena se baja a 1280×720 si YouTube la tiene, y se
enseña con 256 colores mezclados punto a punto, que es lo más que admite Windows Terminal.

### Imagen de fondo

![Una imagen de fondo](docs/fondo.png)

Detrás de todo puede haber una imagen JPG o PNG, o un GIF. En la fila «Imagen de fondo» del menú se abre la
lista de las que hay, con una muestra de cada una. En Windows, «Buscar en el equipo…» abre el selector de
archivos de siempre. La que se elige se copia a la carpeta `fondos`, junto a `config.toml`, y se queda con el
tema que esté puesto. En `[background]` se cambia también cuánto se nota y a cuántos fotogramas va un GIF, que
solo se mueve mientras suena algo.

![Elegir la imagen](docs/galeria.png)

En las terminales que saben pintar imágenes se ve con todos sus puntos en cuanto la pantalla se queda quieta;
mientras se mueve algo, y en las demás terminales, se hace con caracteres. Con un GIF o con un dibujo que se
mueve delante también son caracteres.

Los vídeos no valen: habría que decodificarlos todo el rato, y eso gasta mucho más que la música. Un trozo
corto convertido a GIF hace lo mismo.

### Ventana propia y tipo de letra

Dentro de una terminal, la letra, su tamaño y el margen son cosa de la terminal, y un programa no los puede
cambiar. En Windows, la fila «Ventana propia» del menú abre la aplicación en una ventana de Windows Terminal
con un perfil suyo, «YouTube Music». Ahí la letra y su tamaño se cambian al momento desde el menú, y también la
opacidad, el efecto de cristal, el de monitor antiguo y el margen; la imagen de fondo la pinta la propia
ventana, con toda su calidad, aunque sea un GIF.

Para eso añade ese perfil al archivo de ajustes de Windows Terminal. Lo demás del archivo no se toca, y la
primera vez se guarda una copia al lado (`settings.json.antes-de-ytmusic-tui`). Al volver a la ventana de
siempre, el perfil se quita. Si no hay Windows Terminal, se usa la consola clásica de Windows, donde solo se
pueden cambiar la letra y su tamaño.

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
  red, insiste durante algo más de un minuto antes de dar la canción por perdida. Cuando ya ha decodificado
  entera la que suena, entre 4 y 8 segundos antes de que acabe, pide la que va detrás y la pone a continuación
  en el mismo sitio: no hay silencio entre las dos ni gasta más memoria.
- `library.rs`: la biblioteca del PC. Lee cada lista al abrirla; en memoria solo quedan los nombres
  de las playlists y qué canciones tienen «me gusta».
- `app/session.rs`: guarda por dónde se iba y lo recupera. `closing.rs` avisa de que se cierra la ventana.
- `media.rs`: los controles multimedia de Windows, en un hilo que duerme hasta que se pulsa un botón o cambia lo
  que suena.
- `account/`: la cuenta de YouTube, en un hilo que solo existe si se usa. `oauth.rs` pide el permiso
  (OAuth 2.0 con PKCE), `data.rs` habla con la API y `secret.rs` guarda la sesión en el sistema.
- `spectrum.rs`: el visualizador. Analiza el audio que está a punto de sonar, que ya está en
  memoria, con la FFT de Symphonia. `timer.rs` pide a Windows esperas de 1 ms mientras se mueve: sin eso
  no pasaría de unos 30 fotogramas por segundo.
- `pictures.rs`: el hilo que prepara las portadas y el fondo, que solo existe si hacen falta; de cada imagen
  queda en memoria lo que ocupa en pantalla (16 MB como mucho en un GIF). `image.rs` las lee y las convierte
  en caracteres; `sixel.rs` pregunta a la terminal si las sabe pintar, elige sus colores y le manda solo las
  que cambian, y `ground.rs` hace lo mismo con el fondo cuando la pantalla se queda quieta.
- `ui/stage.rs`: los pasos de una cosa a otra. Compara cada dibujo con el anterior y los mezcla celda a celda.
  `ui/loader.rs`: lo que se ve al cargar. `scene.rs`: los dibujos que se mueven detrás.
- `art.rs`: las animaciones de la persona, leídas de sus archivos. `formula.rs` convierte cada fórmula en una
  lista corta de pasos una sola vez, sin saltos ni repeticiones: siempre termina. `app/studio.rs` y
  `ui/studio.rs`: el taller. Las incluidas están en `animaciones/`.
- `design/`: las pantallas (`map.rs`) y los reproductores (`deck.rs`), leídos una sola vez de sus archivos.
  `ui/deck.rs` y `ui/pieces.rs` los dibujan. Los incluidos están en `disenos/`.
- `app/beat.rs`: el reloj. Todo lo que se mueve va al mismo paso, y solo hay un siguiente paso si el último dibujo tenía
  algo en marcha: por eso en pausa no despierta. `ui/glow.rs` lleva los colores de uno a otro, y `shades.rs` los mezcla
  con los de la terminal, que se le preguntan al empezar.
- `output.rs`: junta cada dibujo y lo manda de una vez, entre dos marcas que le dicen a la terminal que lo enseñe entero
  (Windows Terminal, desde la 1.24).
- `app/keyboard.rs` y `ui/keyboard.rs`: el cuadro para cambiar las teclas.
- `app/mouse.rs`: el ratón. Cada dibujo apunta qué se puede pulsar y dónde; un clic hace lo mismo que la tecla.
- `command.rs`: las órdenes, sus nombres y sus opciones. `app/palette.rs` elige las filas del buscador y
  `app/orders.rs` hace lo que dice cada orden.
- `link.rs`: encuentra los enlaces de YouTube que hay en un texto. `app/links.rs` y `ui/links.rs`: el cuadro en el que
  se pegan. Las canciones se preguntan de 50 en 50, y las playlists, por páginas.
- `lyrics.rs`: las letras. Pregunta a LRCLIB en un hilo que solo existe si se ve alguna, elige la que es de esa
  grabación y lee sus tiempos. `app/lyrics.rs` sabe por qué línea va, y solo despierta cuando cambia;
  `ui/lyrics.rs` la dibuja.
- `window.rs`: la ventana propia, en Windows. `window/settings.rs` añade y quita su perfil en los ajustes de
  Windows Terminal sin tocar nada más, y `picker.rs` abre el selector de archivos.
- `config.rs`: mezcla los valores por defecto, los del tema y los de la persona, y guarda cada cambio
  sin tocar las demás líneas del archivo. `theme.rs`, `layout.rs` y `keys.rs`: colores, disposición y
  teclas.
- `youtube/`: el cliente, en su propio hilo. Atiende una petición cada vez y guarda en memoria las
  últimas páginas. `parse.rs` convierte las respuestas en filas.

## Medidas

Linux x86-64, terminal de 120×34, 24-12-2026, con `scripts/medir.py`:

| | Fase 1 | Fase 2 | Fase 3 | 0.5.0 | 0.6.0 | 0.7.0 | 0.8.0 | 0.9.0 | 0.10.0 | 0.11.0 | 0.12.0 | 0.13.0 | 0.14.0 | 0.15.0 | 0.16.0 | 0.17.0 | Objetivo |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| RAM en reposo (RSS) | 3,3 MB | 15,9 MB | 16,9 MB | 17,0 MB | 17,4 MB | 17,3 MB | 17,9 MB | 19,0 MB | 17,5 MB | 18,8 MB | 18,9 MB | 21,1 MB | 21,3 MB | 21,3 MB | 21,6 MB | 20,1 MB | 20-40 MB |
| RAM durante la reproducción | | | 23,7 MB | | 24,2 MB | 24,2 MB | 25,2 MB | 24,5 MB | 25,1 MB | 25,3 MB | 24,4 MB | 25,7 MB | 25,7 MB | 25,6 MB | 26,0 MB | 25,8 MB | menos de 70 MB |
| CPU en reposo o en pausa | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | 0,00 % | cerca de 0 % |
| CPU durante la reproducción | | | 1,8 % de un núcleo | | 1,0 % | | 2,2 % | 1,8 % | 1,2 % | 1,5 % | 1,5 % | 1,5 % | 1,4 % | 1,5 % | 1,4 % | 1,6 % | |
| … con todas las animaciones | | | | | 2,1 % | | | | 1,7 % | | | | | | | | |
| … y el visualizador (30 fotogramas/s) | | | 3,2 % (sin animaciones) | | 2,4 % | 2,5 % (sin animaciones) | | | | | | | | | | | |
| Hasta la primera pantalla | 3,4 ms | 4,3 ms | 4,8 ms | 4,5 ms | 3,0 ms | 4,5 ms | 5,8 ms | 4,8 ms | 4,6 ms | 3,1 ms | 3,7 ms | 3,4 ms | 3,5 ms | 4,1 ms | 3,6 ms | 3,8 ms | lo mínimo |
| Búsqueda, de Enter a los resultados | | 413 ms | 413 ms | 454 ms | 419 ms | 416 ms | 426 ms | 406 ms | 385 ms | 468 ms | 445 ms | 426 ms | 420 ms | 453 ms | 443 ms | 484 ms | |
| Ejecutable de Linux / Windows | 995 / 861 KB | 1551 / 1378 KB | 2039 / 1864 KB | 2309 / 2138 KB | 2491 / 2306 KB | 2524 / 2349 KB | 3084 / 2957 KB | 3163 / 3038 KB | 3351 / 3291 KB | 3557 / 3486 KB | 3738 / 3655 KB | 3926 / 3844 KB | 4059 / 3970 KB | 4103 / 4011 KB | 4315 / 4216 KB | 4404 / 4300 KB | |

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

Con la 0.10.0, con portadas nítidas en la lista:

| | Quieta | Bajando sin parar, 30 veces por segundo | Sonando |
|---|---:|---:|---:|
| Sin animaciones | 0,00 %, 18,1 MB | 12,5 %, 1048 KB/s | 1,2 %, 25,1 MB |
| Con una imagen de fondo nítida | 0,00 %, 19,3 MB | 13,8 %, 873 KB/s | 1,2 %, 28,9 MB |
| Con todas las animaciones | 0,00 %, 18,5 MB | 13,1 %, 1064 KB/s | 1,7 %, 25,4 MB |
| … y la lluvia de código detrás | 0,00 %, 18,6 MB | 14,4 %, 810 KB/s | 2,7 %, 15 KB/s, 25,4 MB |

Las portadas tienen ahora el doble de colores: por eso bajar sin parar cuesta algo más que antes. Eso es lo
que gasta la aplicación; dibujar imágenes, un GIF o muchas portadas también le da trabajo a la terminal. Leer
JPG, PNG y GIF añade unos 600 KB al ejecutable.

Con la 0.11.0, el buscador abierto y quieto gasta un 0,00 % y no despierta a la aplicación; escribir ocho letras
por segundo, con sugerencias, un 0,5 % de un núcleo. La RAM pasa de 18,8 a 21,1 MB la primera vez que se abre.

Con la 0.12.0, lo que gasta una animación hecha por ti frente a las que vienen incluidas, sonando algo:

| | CPU de un núcleo |
|---|---:|
| Sin animaciones | 1,5 % |
| Fondo «plasma» incluido / hecho con una fórmula | 2,0 % / 2,0 % |
| Fondo «lluvia de código» incluido / hecho con una fórmula | 2,0 % / 2,3 % |
| Fondo con un dibujo (el gato) | 1,8 % |
| Fondo que sigue a la música, sin las barras | 4,3 % |
| Barras incluidas / «llamas», hechas con una fórmula, a 60 | 4,5 % / 4,8 % |
| En pausa, con cualquiera de ellas | 0,00 % |

En todos los casos la aplicación ocupa entre 24,4 y 25,0 MB.

El taller abierto gasta entre un 0,6 % (un fondo) y un 3 % (unas barras a 60) mientras enseña una muestra, y un
0,00 % cuando pasa un minuto sin tocar nada.

Con la 0.13.0, lo que gasta cada diseño mientras suena algo, con portadas nítidas:

| | CPU de un núcleo | RAM |
|---|---:|---:|
| Pantalla clásica, reproductor completo | 1,5 % | 25,7 MB |
| … con botones | 1,5 % | 25,9 MB |
| … tarjeta, con su portada | 1,5 % | 28,6 MB |
| … centrado, con sus barras a 60 fotogramas/s | 2,5 % | 25,9 MB |
| Dos columnas y fino | 1,5 % | 25,7 MB |
| Portada grande y tarjeta | 1,8 % | 29,1 MB |
| En pausa, con cualquiera de ellos | 0,00 % | |

La RAM en reposo depende de lo que YouTube ponga en Home: el mismo día, la 0.12.0 ocupaba 22,2 MB, y la 0.14.0, entre
15,7 y 21,3 MB.

Con la 0.14.0, lo que gasta tener la letra a la vista mientras suena algo:

| | CPU de un núcleo | RAM |
|---|---:|---:|
| Sin letra | 1,4 % | 25,7 MB |
| La letra en grande, con la portada | 1,3 % | 29,1 MB |
| La pantalla «con la letra» | 1,4 % | 25,5 MB |
| El reproductor «con la letra» | 1,3 % | 26,0 MB |
| La letra en grande y las barras a 30 | 2,6 % | 29,4 MB |
| En pausa, con cualquiera de ellas | 0,00 % | |

Las diferencias de una décima son del propio medidor: seguir la letra no se nota.

Con la 0.15.0, resaltar cada palabra gasta un 1,5 % de un núcleo en vez del 1,4 % de la línea entera, y en pausa, un
0,00 %. Si para encontrar los tiempos de las palabras hay que mirar veinte letras, la RAM sube unos 2 MB, a 30,9 MB
con la letra en grande y su portada.

Con la 0.16.0, lo que gastan las secciones a tu manera mientras suena algo, con portadas nítidas:

| | CPU de un núcleo | RAM |
|---|---:|---:|
| Como viene | 1,4 % | 26,0 MB |
| Library en una línea y las canciones en tarjetas | 1,4 % | 26,8 MB |
| La pantalla «con el menú arriba» | 1,5 % | 27,6 MB |
| El tema de ejemplo «cabina» | 1,3 % | 27,7 MB |
| Seis secciones con su fondo y su borde | 1,5 % | 26,0 MB |
| En pausa, con cualquiera de ellas | 0,00 % | |

Con la 0.17.1, los fotogramas que salen de verdad mientras suena algo, contados en la terminal:

| | Fotogramas por segundo | El hueco más largo de cada 20 | CPU de un núcleo | A la terminal |
|---|---:|---:|---:|---:|
| Sin animaciones | 1 | | 1,6 % | 0,1 KB/s |
| Con animaciones, sin dibujo detrás | 16 | | 2,2 % | 1,5 KB/s |
| Nieve | 60,0 | 16,9 ms | 4,8 % | 13 KB/s |
| Lluvia de código | 60,0 | 16,9 ms | 5,4 % | 138 KB/s |
| Plasma, el que más calcula | 60,0 | 17,0 ms | 6,4 % | 165 KB/s |
| Fuego, el que más escribe | 60,0 | 17,1 ms | 6,8 % | 659 KB/s |
| Barras de sonido | 60,0 | 16,9 ms | 5,0 % | 9 KB/s |
| Lluvia de código y barras | 60,0 | 17,0 ms | 6,0 % | 140 KB/s |
| Lluvia de código a 144 | 144,0 | 7,2 ms | 9,6 % | 145 KB/s |
| Lluvia de código y barras a 240 | 239,6 | 4,4 ms | 15,6 % | 162 KB/s |
| En pausa, con todo encendido | 0 | | 0,00 % | 0 |

En la 0.16.0, la lluvia de código iba a 22 por segundo con un 2,6 % de un núcleo, y con las barras a 60 salían 105
dibujos por segundo, a destiempo, con un 8,0 %. Bajar sin parar por una lista gasta un 3,4 % sin animaciones y un 7,4 %
con los colores poco a poco. La RAM no pasa de 26,5 MB en ningún caso.

Con la 0.18.0, preparar la canción siguiente mientras acaba la actual gasta un 1,3 % de un núcleo durante esos doce
segundos, en vez del 1,2 % de siempre, y 0,4 MB más de RAM. El silencio entre las dos es de 1,6 ms. En pausa, o recién
abierta con la canción de la última vez, 0,00 % y ningún despertar. La primera pantalla tarda 6,6 ms sin nada guardado,
6,5 ms con 50 canciones en la cola y 9,9 ms con 5000; cerrar, de 3 a 4 ms. El ejecutable ocupa 4442 KB en Linux y
4346 KB en Windows.

Con la 0.19.0, el cuadro de los enlaces abierto gasta un 0,00 % y ningún despertar. Una playlist real de 1079 canciones
tarda 3,9 segundos en llegar, con 0,1 segundos de CPU, y deja la aplicación en 30,7 MB. El ejecutable ocupa 4493 KB en
Linux y 4395 KB en Windows.

Con 5000 «me gusta» y 50 playlists, la primera pantalla tarda 7,4 ms y la aplicación ocupa 17,7 MB;
abrir una lista de 5000 canciones, unos 4 ms (con la versión 0.4.0).

La reproducción se midió con un servidor local que imita a YouTube y PulseAudio, no con canciones
reales: YouTube rechaza las peticiones de audio desde el servidor donde se desarrolla. En Windows
faltan por medir: con la aplicación abierta, ejecuta `scripts\medir.ps1` en otra ventana.

## Licencia

MIT.
