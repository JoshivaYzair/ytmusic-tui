# ytmusic-tui

Cliente de YouTube Music para la terminal, en Rust, ligero y sin navegador.

![Pantalla principal](docs/captura.png)

**Estado: Fase 1.** La interfaz funciona completa, pero todo lo que muestra es simulado:
no se conecta a YouTube Music ni reproduce audio. La etiqueta `DEMO` lo recuerda en pantalla.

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

## Compilar

Hace falta Rust 1.88 o posterior.

```sh
cargo test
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
- `demo.rs`: los datos simulados. Desaparece en la Fase 2.

## Medidas

Linux x86-64, terminal de 120×34, 22-12-2026, con `scripts/medir.py`:

| | Medido | Objetivo |
|---|---:|---:|
| RAM en reposo (RSS) | 3,3 MB | 20-40 MB |
| CPU en reposo | 0,00 % | cerca de 0 % |
| CPU con el reloj en marcha | 0,05 % | |
| Hasta la primera pantalla | 3,7 ms | lo mínimo |
| Ejecutable de Linux / Windows | 995 KB / 882 KB | |

Aún no incluyen red ni audio, así que subirán. En Windows faltan por medir: con la aplicación
abierta, ejecuta `scripts\medir.ps1` en otra ventana.

## Licencia

MIT.
