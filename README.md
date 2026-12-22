# ytmusic-tui

Cliente de YouTube Music para la terminal, en Rust, ligero y sin navegador.

![Pantalla principal](docs/captura.png)

**Estado: Fase 2.** Busca y muestra canciones, artistas, álbumes y playlists reales de
YouTube Music sin iniciar sesión. Todavía **no reproduce audio** (Fase 3): la barra avanza,
pero no suena nada. La biblioteca personal llega en la Fase 4; hasta entonces, los «me gusta»
y el historial se olvidan al cerrar.

## Antes de usarlo

Este proyecto no tiene relación con Google ni con YouTube. YouTube Music no ofrece una API
pública para clientes como este, así que usa la interna de su web:

- Puede dejar de funcionar en cualquier momento, sin aviso.
- Los [términos de YouTube](https://www.youtube.com/static?template=terms) no permiten el
  acceso automatizado sin autorización. Es para uso personal y bajo tu responsabilidad.
- No intenta saltarse DRM, Premium ni restricciones de edad o región.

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
| ? / q | Ayuda / salir |

`l` marca la canción seleccionada en el panel central o, desde la barra lateral, la que suena.

## Configuración

Se crea la primera vez que se abre la aplicación, en `%APPDATA%\ytmusic-tui\config.toml`
(Linux: `~/.config/ytmusic-tui/`, macOS: `~/Library/Application Support/ytmusic-tui/`).
[config/default.toml](config/default.toml) explica cada opción y señala las que todavía no
tienen efecto.

Al abrirse, pide a la terminal que pinte su margen con el fondo del tema (OSC 11) y al salir se lo
devuelve (OSC 111). Si tu terminal no recupera su color, pon `background = "reset"`.

## Compilar

Hace falta Rust 1.88 o posterior y, en Linux, las cabeceras de OpenSSL (`libssl-dev`).

```sh
cargo test                    # sin Internet
cargo test -- --ignored       # contra YouTube Music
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
- `player/`: cola, reloj, volumen y modos. En la Fase 3 el reloj lo dará el audio.
- `keys.rs`, `config.rs`: teclas y archivo TOML.
- `youtube/`: el cliente, en su propio hilo. Atiende una petición cada vez y guarda en memoria las
  últimas páginas. `parse.rs` convierte las respuestas en filas.

## Medidas

Linux x86-64, terminal de 120×34, 22-12-2026, con `scripts/medir.py`:

| | Fase 1 | Fase 2 | Objetivo |
|---|---:|---:|---:|
| RAM en reposo (RSS) | 3,3 MB | 15,9 MB | 20-40 MB |
| CPU en reposo | 0,00 % | 0,00 % | cerca de 0 % |
| Hasta la primera pantalla | 3,4 ms | 4,3 ms | lo mínimo |
| Búsqueda, de Enter a los resultados | | 413 ms | |
| Ejecutable de Linux / Windows | 995 / 861 KB | 1551 / 1378 KB | |

La Fase 2 suma TLS, la conexión y la lectura de las respuestas. Falta el audio. En Windows
faltan por medir: con la aplicación abierta, ejecuta `scripts\medir.ps1` en otra ventana.

## Licencia

MIT.
