//! La salida de sonido del sistema.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, Stream, StreamConfig};

use super::state::Format;
use super::{Broken, Fill, Output};

impl Output for Stream {
    fn play(&self) -> Result<(), String> {
        StreamTrait::play(self).map_err(|e| e.to_string())
    }

    fn pause(&self) {
        // Si no se puede, `Fill` seguirá dando silencio.
        let _ = StreamTrait::pause(self);
    }
}

/// Abre la salida predeterminada con el formato de la canción: adaptarlo al de la tarjeta es
/// cosa del sistema, que lo hace mejor y sin gastar memoria aquí.
pub fn open(format: Format, mut fill: Fill, broken: Broken) -> Result<Box<dyn Output>, String> {
    let device = cpal::default_host().default_output_device().ok_or("no hay ningún dispositivo")?;
    let config = StreamConfig { channels: format.channels, sample_rate: format.rate, buffer_size: BufferSize::Default };
    let failed = move |e: cpal::Error| {
        // Los demás avisos (un corte breve, un cambio que ya resolvió el sistema) no la rompen.
        if matches!(e.kind(), ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated | ErrorKind::BackendError) {
            broken();
        }
    };
    let stream = device
        .build_output_stream::<f32, _, _>(config, move |out, _| fill(out), failed, None)
        .map_err(|e| e.to_string())?;
    Ok(Box::new(stream))
}
