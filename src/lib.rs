//! Cliente de YouTube Music para la terminal.
//!
//! `App` guarda el estado y solo cambia con acciones; `ui` lo dibuja sin modificarlo
//! (salvo el desplazamiento de las listas); `main` espera eventos y decide cuándo dibujar.

pub mod account;
pub mod app;
pub mod art;
pub mod audio;
pub mod closing;
pub mod command;
pub mod config;
pub mod design;
pub mod formula;
pub mod ground;
pub mod image;
pub mod keys;
pub mod layout;
pub mod library;
pub mod link;
pub mod lyrics;
pub mod media;
pub mod model;
pub mod output;
pub mod picker;
pub mod pictures;
pub mod player;
pub mod scene;
pub mod sections;
pub mod shades;
pub mod sixel;
pub mod spectrum;
pub mod theme;
pub mod timer;
pub mod ui;
pub mod window;
pub mod youtube;
