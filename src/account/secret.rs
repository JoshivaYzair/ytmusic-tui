//! Dónde se guarda la sesión: el Administrador de credenciales de Windows, que la cifra con la
//! cuenta de quien usa el PC. Nunca se escribe en un archivo: en los demás sistemas, por ahora,
//! la sesión dura lo que la aplicación abierta.

use std::io;

#[cfg(windows)]
mod system {
    use std::{io, ptr, slice};

    use windows_sys::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub fn load(name: &str) -> io::Result<String> {
        let name = wide(name);
        let mut found: *mut CREDENTIALW = ptr::null_mut();
        // SAFETY: `name` acaba en cero y `found` recibe un puntero que se libera con `CredFree`.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
                return Err(io::Error::last_os_error());
            }
            let blob = match (*found).CredentialBlobSize as usize {
                0 => Vec::new(),
                size => slice::from_raw_parts((*found).CredentialBlob, size).to_vec(),
            };
            CredFree(found.cast());
            String::from_utf8(blob).map_err(io::Error::other)
        }
    }

    pub fn save(name: &str, secret: &str) -> io::Result<()> {
        let (mut name, mut user) = (wide(name), wide("YouTube"));
        let mut blob = secret.as_bytes().to_vec();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: user.as_mut_ptr(),
            ..Default::default()
        };
        // SAFETY: los punteros apuntan a memoria viva durante la llamada, que la copia.
        match unsafe { CredWriteW(&credential, 0) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }

    pub fn delete(name: &str) -> io::Result<()> {
        // SAFETY: el nombre acaba en cero.
        match unsafe { CredDeleteW(wide(name).as_ptr(), CRED_TYPE_GENERIC, 0) } {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::io;

    pub fn load(_: &str) -> io::Result<String> {
        Err(io::ErrorKind::NotFound.into())
    }

    pub fn save(_: &str, _: &str) -> io::Result<()> {
        Err(io::Error::other("en este sistema todavía no se guarda la sesión"))
    }

    pub fn delete(_: &str) -> io::Result<()> {
        Ok(())
    }
}

pub fn load(name: &str) -> Option<String> {
    system::load(name).ok()
}

pub fn save(name: &str, secret: &str) -> io::Result<()> {
    system::save(name, secret)
}

pub fn delete(name: &str) -> io::Result<()> {
    system::delete(name)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn windows_keeps_it_until_it_is_deleted() {
        let name = format!("ytmusic-tui-prueba-{}", std::process::id());
        assert_eq!(load(&name), None);
        for secret in ["{\"clave\":\"ñ\"}", "otra"] {
            save(&name, secret).unwrap();
            assert_eq!(load(&name).as_deref(), Some(secret));
        }
        delete(&name).unwrap();
        assert_eq!(load(&name), None);
        assert!(delete(&name).is_err());
    }
}
