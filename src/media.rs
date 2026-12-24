//! Las teclas multimedia, también con otra ventana delante, y los botones de los auriculares.
//!
//! En Windows las reparte el sistema: se le dice qué suena, que enseña en su panel del volumen, y él
//! avisa del botón que se ha pulsado. Aquí no se lee el teclado. Eso pide una ventana, que en este caso
//! no se ve, con un hilo que duerme hasta que hay algo que hacer.
//!
//! En Linux lo hace MPRIS, que necesita D-Bus, y en macOS otra cosa distinta: todavía no están.

use std::sync::Arc;

use crate::model::Track;

/// Si en este sistema se pueden usar.
pub const SUPPORTED: bool = cfg!(windows);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Press {
    Play,
    Pause,
    Next,
    Previous,
    /// No va a llegar ninguno, y por qué.
    Failed(String),
}

/// Lo que se le dice al sistema: la canción, y si suena o está en pausa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnAir {
    pub track: Arc<Track>,
    pub playing: bool,
}

#[cfg(not(windows))]
pub struct Controls;

#[cfg(not(windows))]
impl Controls {
    pub fn new(_: impl Fn(Press) + Send + Sync + 'static) -> std::io::Result<Self> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    pub fn show(&self, _: Option<OnAir>) {}
}

#[cfg(windows)]
pub use windows::Controls;

#[cfg(windows)]
mod windows {
    use std::sync::{Arc, Mutex};
    use std::{io, mem, ptr, thread};

    use ::windows::Foundation::TypedEventHandler;
    use ::windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls as System,
        SystemMediaTransportControlsButton as Button, SystemMediaTransportControlsButtonPressedEventArgs as Pressed,
        SystemMediaTransportControlsDisplayUpdater as Display,
    };
    use ::windows::Win32::Foundation::{E_FAIL, HWND};
    use ::windows::Win32::System::WinRT::{
        ISystemMediaTransportControlsInterop as Interop, RO_INIT_SINGLETHREADED, RoInitialize,
    };
    use ::windows::core::{Error, HSTRING, Ref, Result, factory};
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW, RegisterClassW, WM_APP, WNDCLASSW,
    };
    use windows_sys::w;

    use super::{OnAir, Press};

    /// El mensaje de que hay algo nuevo que enseñar.
    const CHANGED: u32 = WM_APP;

    /// Lo que se pasan el hilo principal y el de la ventana.
    #[derive(Default)]
    struct Shared {
        on_air: Option<OnAir>,
        /// La ventana, como número, cuando ya existe.
        window: Option<usize>,
    }

    /// Los controles multimedia del sistema. Duran lo que la aplicación.
    pub struct Controls {
        shared: Arc<Mutex<Shared>>,
    }

    impl Controls {
        /// `press` recibe los botones, desde otro hilo.
        pub fn new(press: impl Fn(Press) + Send + Sync + 'static) -> io::Result<Self> {
            let shared = Arc::new(Mutex::new(Shared::default()));
            let (with, press) = (shared.clone(), Arc::new(press));
            let work = move || {
                if let Err(e) = serve(&with, press.clone()) {
                    press(Press::Failed(e.message()));
                }
            };
            thread::Builder::new().name("multimedia".into()).stack_size(256 * 1024).spawn(work)?;
            Ok(Self { shared })
        }

        /// Cambia lo que se enseña, sin esperar. Con `None`, las teclas quedan para otro programa.
        pub fn show(&self, on_air: Option<OnAir>) {
            let mut shared = self.shared.lock().expect("sin pánicos");
            shared.on_air = on_air;
            if let Some(window) = shared.window {
                // SAFETY: solo deja un mensaje en la cola de una ventana de este programa.
                unsafe { PostMessageW(window as _, CHANGED, 0, 0) };
            }
        }
    }

    /// Una ventana que no se ve: el sistema solo da los controles a una.
    fn window() -> Result<HWND> {
        let name = w!("ytmusic-tui-multimedia");
        // SAFETY: la clase solo usa el procedimiento del sistema, y los textos son constantes.
        let window = unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), lpszClassName: name, ..mem::zeroed() };
            RegisterClassW(&class);
            let nothing = ptr::null_mut();
            CreateWindowExW(0, name, w!("YouTube Music"), 0, 0, 0, 0, 0, nothing, nothing, nothing, ptr::null())
        };
        if window.is_null() {
            // SAFETY: solo lee el último error de este hilo.
            let why = ::windows::core::HRESULT::from_win32(unsafe { GetLastError() });
            return Err(if why.is_err() { why.into() } else { Error::new(E_FAIL, "no se ha podido crear la ventana") });
        }
        Ok(HWND(window))
    }

    /// Lo que Windows enseña, y lo último que se le ha dicho.
    struct Panel {
        system: System,
        display: Display,
        shown: Option<OnAir>,
    }

    impl Panel {
        fn new(window: HWND) -> Result<Self> {
            // SAFETY: la ventana es de este programa y sigue abierta.
            let system: System = unsafe { factory::<System, Interop>()?.GetForWindow(window)? };
            let display = system.DisplayUpdater()?;
            display.SetType(MediaPlaybackType::Music)?;
            Ok(Self { system, display, shown: None })
        }

        /// Le dice al sistema lo que haya cambiado.
        fn update(&mut self, new: Option<OnAir>) -> Result<()> {
            if self.shown == new {
                return Ok(());
            }
            match &new {
                None => {
                    self.system.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                    self.system.SetIsEnabled(false)?;
                }
                Some(OnAir { track, playing }) => {
                    if self.shown.as_ref().is_none_or(|shown| shown.track != *track) {
                        let music = self.display.MusicProperties()?;
                        music.SetTitle(&HSTRING::from(&*track.title))?;
                        music.SetArtist(&HSTRING::from(&*track.artist))?;
                        self.display.Update()?;
                    }
                    let status = if *playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused };
                    self.system.SetPlaybackStatus(status)?;
                    if self.shown.is_none() {
                        self.system.SetIsEnabled(true)?;
                    }
                }
            }
            self.shown = new;
            Ok(())
        }
    }

    /// Crea los controles y atiende a la ventana. Solo vuelve si algo falla.
    fn serve(shared: &Mutex<Shared>, press: Arc<impl Fn(Press) + Send + Sync + 'static>) -> Result<()> {
        // SAFETY: es lo primero que hace este hilo, que no sirve para nada más.
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let window = window()?;
        let mut panel = Panel::new(window)?;
        let system = &panel.system;
        system.SetIsEnabled(false)?;
        system.SetIsPlayEnabled(true)?;
        system.SetIsPauseEnabled(true)?;
        system.SetIsNextEnabled(true)?;
        system.SetIsPreviousEnabled(true)?;
        // Pocos teclados la tienen: sin ella valen las demás.
        let _ = system.SetIsStopEnabled(true);
        system.ButtonPressed(&TypedEventHandler::new(move |_, pressed: Ref<Pressed>| {
            match pressed.ok()?.Button()? {
                Button::Play => press(Press::Play),
                // Parar del todo no se distingue de pausar.
                Button::Pause | Button::Stop => press(Press::Pause),
                Button::Next => press(Press::Next),
                Button::Previous => press(Press::Previous),
                _ => {}
            }
            Ok(())
        }))?;
        let on_air = {
            let mut shared = shared.lock().expect("sin pánicos");
            shared.window = Some(window.0 as usize);
            shared.on_air.clone()
        };
        panel.update(on_air)?;
        loop {
            // SAFETY: `message` es de este hilo, y la ventana usa el procedimiento del sistema.
            let message = unsafe {
                let mut message = mem::zeroed();
                if GetMessageW(&mut message, ptr::null_mut(), 0, 0) <= 0 {
                    return Ok(());
                }
                DispatchMessageW(&message);
                message.message
            };
            if message == CHANGED {
                let on_air = shared.lock().expect("sin pánicos").on_air.clone();
                panel.update(on_air)?;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc;
        use std::time::Duration;

        fn song(title: &str, playing: bool) -> Option<OnAir> {
            let text = |text: &str| text.into();
            let track = crate::model::Track {
                id: text(title),
                title: text(title),
                artist: text("Marea Alta"),
                album: text(""),
                duration: None,
            };
            Some(OnAir { track: Arc::new(track), playing })
        }

        #[test]
        fn the_system_takes_what_is_on_air() {
            // SAFETY: lo mismo que en `serve`; este hilo es solo de esta prueba.
            unsafe { RoInitialize(RO_INIT_SINGLETHREADED).unwrap() };
            let mut panel = Panel::new(window().unwrap()).unwrap();
            for (on_air, status) in [
                (song("Luz", true), MediaPlaybackStatus::Playing),
                (song("Luz", false), MediaPlaybackStatus::Paused),
                (song("夜の電車", true), MediaPlaybackStatus::Playing),
                (None, MediaPlaybackStatus::Closed),
                (song("Faro", true), MediaPlaybackStatus::Playing),
            ] {
                panel.update(on_air.clone()).unwrap();
                assert_eq!(panel.system.PlaybackStatus().unwrap(), status);
                assert_eq!(panel.system.IsEnabled().unwrap(), on_air.is_some());
            }
        }

        /// Wine no sabe avisar de los botones.
        #[test]
        #[ignore = "necesita un Windows de verdad"]
        fn the_controls_wait_for_a_button() {
            let (tx, presses) = mpsc::channel();
            let controls = Controls::new(move |press| tx.send(press).unwrap()).unwrap();
            for on_air in [song("Luz", true), None, song("Faro", false)] {
                controls.show(on_air);
                assert_eq!(presses.recv_timeout(Duration::from_millis(300)), Err(mpsc::RecvTimeoutError::Timeout));
            }
            assert!(controls.shared.lock().unwrap().window.is_some());
        }
    }
}
