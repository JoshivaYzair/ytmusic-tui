//! La precisión con la que el sistema despierta a la aplicación.
//!
//! Windows lo hace, si no se le pide otra cosa, 64 veces por segundo: una espera de 16 ms puede durar
//! 31, y pidiendo 60 fotogramas por segundo salen la mitad.
//! <https://learn.microsoft.com/windows/win32/api/timeapi/nf-timeapi-timebeginperiod>

/// Pide esperas de 1 ms de precisión solo mientras hacen falta, porque gastan algo más.
#[derive(Debug, Default)]
pub struct Timer {
    precise: bool,
}

impl Timer {
    pub fn set(&mut self, precise: bool) {
        if self.precise == precise {
            return;
        }
        self.precise = precise;
        #[cfg(windows)]
        // SAFETY: no reciben punteros, y cada petición se retira una vez.
        unsafe {
            use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
            if precise {
                timeBeginPeriod(1)
            } else {
                timeEndPeriod(1)
            };
        }
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.set(false);
    }
}
