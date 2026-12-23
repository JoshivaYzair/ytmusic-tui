//! El permiso: OAuth 2.0 para aplicaciones de escritorio, con PKCE.
//! <https://developers.google.com/identity/protocols/oauth2/native-app>

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{Account, Client, Session, query, secret};
use crate::youtube::{Error, error};

/// Ver y cambiar lo que hay en YouTube. No da acceso a nada más de la cuenta.
const SCOPE: &str = "https://www.googleapis.com/auth/youtube";
/// Un navegador puede abrir conexiones que no usa: no se espera más por ninguna.
const PATIENCE: Duration = Duration::from_secs(2);

impl Account {
    /// `None`, si se ha cancelado. Lo que devuelve es por qué no se ha guardado la sesión.
    pub(super) fn login(&mut self, client: Client) -> Result<Option<Option<String>>, Error> {
        // El puerto lo elige el sistema, y solo se puede entrar desde este PC.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| local(&e))?;
        let port = listener.local_addr().map_err(|e| local(&e))?.port();
        self.port.store(port, SeqCst);
        let redirect = format!("http://127.0.0.1:{port}");
        let (state, verifier) = (random()?, random()?);
        let page = query(&[
            ("client_id", &client.id),
            ("redirect_uri", &redirect),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier))),
            ("code_challenge_method", "S256"),
            ("state", &state),
        ]);
        (self.google.open)(&format!("{}?{page}", self.google.consent))
            .map_err(|e| Error::Account(format!("No se ha podido abrir el navegador: {e}")))?;
        let Some(code) = self.wait(&listener, &state) else { return Ok(None) };
        self.port.store(0, SeqCst);
        let asked = Instant::now();
        let value = self.token(&[
            ("client_id", &client.id),
            ("client_secret", &client.secret),
            ("code", &code?),
            ("code_verifier", &verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &redirect),
        ])?;
        // La persona puede quitar la marca de la casilla.
        if !value["scope"].as_str().unwrap_or_default().split(' ').any(|s| s == SCOPE) {
            return Err(Error::Account("Falta el permiso para YouTube: marca su casilla al entrar".into()));
        }
        let refresh = value["refresh_token"].as_str().ok_or(Error::Unexpected)?.to_owned();
        self.access = access(&value, asked);
        let session = Session { client, refresh };
        let text = serde_json::to_string(&session).map_err(|_| Error::Unexpected)?;
        self.session = Some(session);
        Ok(Some(secret::save(&self.google.name, &text).err().map(|e| e.to_string())))
    }

    /// Espera a que el navegador vuelva con el código o con un error; `None`, si se cancela.
    fn wait(&self, listener: &TcpListener, state: &str) -> Option<Result<String, Error>> {
        loop {
            let visit = listener.accept();
            if self.port.load(SeqCst) == 0 {
                return None;
            }
            let mut stream = match visit {
                Ok((stream, _)) => stream,
                Err(e) => return Some(Err(local(&e))),
            };
            let Some(target) = target(&mut stream) else { continue };
            let field = |name| field(&target, name);
            // Otra página del navegador podría llamar aquí: sin la contraseña, no se escucha.
            if field("state").as_deref() != Some(state) {
                let _ = answer(&mut stream, "404 Not Found", "Nada por aquí.");
                continue;
            }
            let result = match (field("code"), field("error").as_deref()) {
                (Some(code), _) => Ok(code),
                (None, Some("access_denied")) => Err(Error::Account("No has dado permiso en el navegador".into())),
                (None, why) => {
                    Err(Error::Account(format!("Google no ha dado permiso: {}", why.unwrap_or("sin motivo"))))
                }
            };
            let text = if result.is_ok() {
                "Listo. Ya puedes cerrar esta pestaña y volver a ytmusic-tui."
            } else {
                "No se ha conectado la cuenta. Vuelve a ytmusic-tui para intentarlo otra vez."
            };
            let _ = answer(&mut stream, "200 OK", text);
            return Some(result);
        }
    }

    /// Un permiso que todavía valga.
    pub(super) fn access(&mut self) -> Result<String, Error> {
        if let Some((token, until)) = &self.access
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let expired = || Error::Account("La sesión ha caducado: conecta tu cuenta otra vez en Your Library".into());
        let session = self.session.as_ref().ok_or_else(expired)?;
        let asked = Instant::now();
        let fields = [
            ("client_id", &*session.client.id),
            ("client_secret", &session.client.secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &session.refresh),
        ];
        let value = match self.token(&fields) {
            Err(Error::Refused(why)) if why == "invalid_grant" => {
                self.session = None;
                let _ = secret::delete(&self.google.name);
                return Err(expired());
            }
            value => value?,
        };
        self.access = access(&value, asked);
        self.access.as_ref().map(|(token, _)| token.clone()).ok_or(Error::Unexpected)
    }

    /// Retira el permiso en Google y olvida la sesión.
    pub(super) fn logout(&mut self) {
        let _ = secret::delete(&self.google.name);
        self.access = None;
        if let Some(session) = self.session.take() {
            // Sin conexión, el permiso sigue en la cuenta, pero aquí ya no queda nada de él.
            let _ = self.form("revoke", &[("token", &session.refresh)]);
        }
    }

    fn token(&self, fields: &[(&str, &str)]) -> Result<Value, Error> {
        let (status, value) = self.form("token", fields)?;
        match (status, value["error"].as_str()) {
            (200, _) => Ok(value),
            (_, Some("invalid_grant")) => Err(Error::Refused("invalid_grant".into())),
            (_, Some(why)) => {
                let detail = value["error_description"].as_str().unwrap_or(why);
                Err(Error::Account(format!("Google no ha dado permiso: {detail}")))
            }
            (code, None) => Err(Error::Account(format!("Google respondió con el error {code}"))),
        }
    }

    fn form(&self, path: &str, fields: &[(&str, &str)]) -> Result<(u16, Value), Error> {
        let mut response = self
            .agent
            .post(format!("{}{path}", self.google.oauth))
            .header("Content-Type", "application/x-www-form-urlencoded")
            .send(query(fields))
            .map_err(error)?;
        let bytes = response.body_mut().with_config().limit(64 * 1024).read_to_vec().map_err(error)?;
        Ok((response.status().as_u16(), serde_json::from_slice(&bytes).unwrap_or_default()))
    }
}

fn local(e: &io::Error) -> Error {
    Error::Account(format!("No se ha podido esperar al navegador: {e}"))
}

/// 256 bits al azar, en 43 letras que valen en una dirección.
fn random() -> Result<String, Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::Account(format!("El sistema no da números al azar: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// El permiso y hasta cuándo vale, con un minuto de margen.
fn access(value: &Value, asked: Instant) -> Option<(String, Instant)> {
    let seconds = value["expires_in"].as_u64()?.saturating_sub(60);
    Some((value["access_token"].as_str()?.into(), asked + Duration::from_secs(seconds)))
}

/// Lee una petición y devuelve la dirección que pide: `/?code=…&state=…`.
fn target(stream: &mut TcpStream) -> Option<String> {
    let until = Instant::now() + PATIENCE;
    let mut request = Vec::new();
    let mut chunk = [0; 1024];
    // Hasta el final de las cabeceras: cerrar antes de leerlas cortaría la respuesta.
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        stream.set_read_timeout(Some(left)).ok()?;
        let read = stream.read(&mut chunk).ok().filter(|n| *n > 0)?;
        request.extend(&chunk[..read]);
        if request.len() > 32 * 1024 {
            return None;
        }
    }
    let text = String::from_utf8_lossy(&request);
    let mut line = text.lines().next()?.split(' ');
    (line.next()? == "GET").then(|| line.next().map(str::to_owned))?
}

fn answer(stream: &mut TcpStream, status: &str, text: &str) -> io::Result<()> {
    let page = format!(
        "<!doctype html><html lang=es><meta charset=utf-8><title>ytmusic-tui</title><p style=\"font:1.2em sans-serif;margin:3em\">{text}"
    );
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        page.len()
    );
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all((head + &page).as_bytes())
}

/// Un campo de una dirección, sin sus `%XX`.
fn field(target: &str, name: &str) -> Option<String> {
    let (_, fields) = target.split_once('?')?;
    let value = fields.split('&').find_map(|f| f.strip_prefix(name)?.strip_prefix('='))?;
    let mut out = Vec::new();
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        out.push(match byte {
            b'%' => {
                let digit = |b: Option<u8>| (b? as char).to_digit(16);
                (digit(bytes.next())? * 16 + digit(bytes.next())?) as u8
            }
            b'+' => b' ',
            byte => byte,
        });
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_of_the_browser_is_decoded() {
        let target = "/?state=a-b&code=4%2F0A%c3%b1+x&scope=";
        assert_eq!(field(target, "code").as_deref(), Some("4/0Añ x"));
        assert_eq!(field(target, "state").as_deref(), Some("a-b"));
        assert_eq!(field(target, "scope").as_deref(), Some(""));
        for (target, name) in [("/", "code"), ("/?codex=1", "code"), ("/?code=%4", "code"), ("/?code=%zz", "code")] {
            assert_eq!(field(target, name), None);
        }
        assert_eq!(field(&format!("/?{}", query(&[("a", "ñ &=%+")])), "a").as_deref(), Some("ñ &=%+"));
    }

    #[test]
    fn the_challenge_is_the_one_in_the_standard() {
        // RFC 7636, apéndice B.
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (one, two) = (random().unwrap(), random().unwrap());
        assert!(one != two && one.len() == 43);
    }
}
