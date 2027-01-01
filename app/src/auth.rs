//! Seguridad de la conexión (todo viaja por la señalización como datos opacos):
//!
//! Noise IK con la clave del PC2 fijada de antemano (va firmada en lo que publica la cuenta, en la
//! invitación o en el código): si el servidor intentara hacerse pasar por el PC2, el handshake
//! fallaría. Ya dentro del canal cifrado, el PC1 prueba quién es: un PC de la misma cuenta o un
//! invitado, con su invitación o su código (con bloqueo tras varios fallos).

use anyhow::{Context, Result, bail};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

pub const NOISE_IK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
/// Tipo de cada trama (primer byte) dentro de `Signal.data`.
pub mod frame {
    pub const IK1: u8 = 0x01; // C→H: Noise IK mensaje 1
    pub const IK2: u8 = 0x81; // H→C: Noise IK mensaje 2
    pub const SPAKE_C: u8 = 0x10; // C→H: emparejamiento con contraseña (versiones muy antiguas): se rechaza
    pub const SECURE: u8 = 0x02; // cualquier sentido: mensaje de control cifrado con Noise
    pub const ERROR: u8 = 0xEE; // H→C: error en claro (antes de tener canal cifrado)
}

/// Mensajes de control que viajan ya cifrados (trama SECURE).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Ctrl {
    /// C→H: contraseña del emparejamiento antiguo (ya no vale: solo para contestar con claridad).
    Password { password: String },
    /// H→C: autenticado; secreto para derivar las claves del streaming.
    AuthOk { host_name: String, stream_secret: String },
    AuthFail { reason: String },
    /// Ambos: candidatos de red para el NAT traversal.
    Candidates { list: Vec<String> },
    /// C→H (invitado): quién es (su clave Ed25519 firma su clave Noise) y con qué
    /// entra (invitación o código + contraseña).
    Guest {
        ed: String,
        sig: String,
        user: String,
        device: String,
        #[serde(default)]
        invite: Option<String>,
        #[serde(default)]
        code: Option<String>,
        #[serde(default)]
        password: Option<String>,
        /// Cuántos PCs tiene su cuenta.
        #[serde(default)]
        pcs: usize,
    },
    /// C→H: un PC de la misma cuenta (lo controla su dueño: sin contraseña).
    Owner { ed: String, sig: String, device: String },
}

/// Payload del primer mensaje del cliente (va cifrado dentro del handshake).
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Hello {
    pub name: String,
    pub version: u32,
}

/// Canal cifrado tras el handshake.
pub struct Secure {
    t: snow::TransportState,
}

impl Secure {
    pub fn seal(&mut self, c: &Ctrl) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(c)?;
        let mut out = vec![0u8; plain.len() + 64];
        out[0] = frame::SECURE;
        let n = self.t.write_message(&plain, &mut out[1..])?;
        out.truncate(n + 1);
        Ok(out)
    }

    pub fn open(&mut self, data: &[u8]) -> Result<Ctrl> {
        match data.first() {
            Some(&frame::SECURE) => {}
            // El otro PC contesta con un error en claro (p. ej. código incorrecto).
            Some(&frame::ERROR) => bail!("{}", String::from_utf8_lossy(&data[1..])),
            _ => bail!("respuesta inesperada del otro PC"),
        }
        let mut out = vec![0u8; data.len()];
        let n = self.t.read_message(&data[1..], &mut out).context("mensaje cifrado inválido")?;
        Ok(serde_json::from_slice(&out[..n])?)
    }
}

fn with_type(t: u8, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 1);
    v.push(t);
    v.extend_from_slice(body);
    v
}

fn expect<'a>(data: &'a [u8], t: u8) -> Result<&'a [u8]> {
    match data.first() {
        Some(&x) if x == t => Ok(&data[1..]),
        Some(&frame::ERROR) => bail!("{}", String::from_utf8_lossy(&data[1..])),
        _ => bail!("respuesta inesperada del otro PC"),
    }
}

pub fn error_frame(msg: &str) -> Vec<u8> {
    with_type(frame::ERROR, msg.as_bytes())
}

// ---------------------------------------------------------------- conexión (Noise IK)

pub struct IkInitiator {
    hs: snow::HandshakeState,
}

impl IkInitiator {
    /// PC1: primer mensaje hacia el PC2 cuya clave pública conocemos.
    pub fn start(local_private: &[u8], host_public: &[u8], hello: &Hello) -> Result<(Self, Vec<u8>)> {
        let mut hs = snow::Builder::new(NOISE_IK.parse()?)
            .local_private_key(local_private)?
            .remote_public_key(host_public)?
            .build_initiator()?;
        let payload = serde_json::to_vec(hello)?;
        let mut buf = vec![0u8; 1024];
        let n = hs.write_message(&payload, &mut buf)?;
        Ok((Self { hs }, with_type(frame::IK1, &buf[..n])))
    }

    pub fn finish(mut self, data: &[u8]) -> Result<Secure> {
        let body = expect(data, frame::IK2)?;
        let mut buf = vec![0u8; 1024];
        self.hs.read_message(body, &mut buf).context("el PC2 no es quien dice ser (clave distinta)")?;
        Ok(Secure { t: self.hs.into_transport_mode()? })
    }
}

/// PC2: procesa el mensaje IK1. Devuelve la clave estática de PC1 y su saludo, y una función para
/// responder (solo se responde si PC1 está autorizado).
pub struct IkResponder {
    hs: snow::HandshakeState,
    pub client_public: Vec<u8>,
    pub hello: Hello,
}

impl IkResponder {
    pub fn read(local_private: &[u8], data: &[u8]) -> Result<Self> {
        let body = expect(data, frame::IK1)?;
        let mut hs = snow::Builder::new(NOISE_IK.parse()?).local_private_key(local_private)?.build_responder()?;
        let mut buf = vec![0u8; 1024];
        let n = hs.read_message(body, &mut buf).context("handshake inválido")?;
        let hello: Hello = serde_json::from_slice(&buf[..n])?;
        let client_public = hs.get_remote_static().context("sin clave del cliente")?.to_vec();
        Ok(Self { hs, client_public, hello })
    }

    pub fn accept(mut self) -> Result<(Secure, Vec<u8>)> {
        let mut buf = vec![0u8; 1024];
        let n = self.hs.write_message(&[], &mut buf)?;
        Ok((Secure { t: self.hs.into_transport_mode()? }, with_type(frame::IK2, &buf[..n])))
    }
}

// ---------------------------------------------------------------- contraseñas y fuerza bruta

pub fn hash_password(pw: &str) -> Result<String> {
    // argon2 0.6 genera la sal aleatoria internamente.
    Ok(Argon2::default().hash_password(pw.as_bytes()).map_err(|e| anyhow::anyhow!("argon2: {e}"))?.to_string())
}

pub fn verify_password(pw: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
}

/// Límite de intentos: 5 fallos seguidos de un mismo PC1 → bloqueado 15 min; más de 20 códigos
/// fallados en 10 min en total → espera 1 min quien entra con código (los demás no).
#[derive(Default)]
pub struct Guard {
    per: HashMap<String, (u32, Option<Instant>)>,
    global: VecDeque<Instant>,
    global_until: Option<Instant>,
}

const MAX_FAILS: u32 = 5;
const LOCK: Duration = Duration::from_secs(15 * 60);

impl Guard {
    /// `Err(segundos)` si hay que esperar.
    pub fn check(&mut self, who: &str) -> Result<(), u64> {
        let now = Instant::now();
        if let Some((_, Some(until))) = self.per.get(who) {
            if *until > now {
                return Err((*until - now).as_secs() + 1);
            }
        }
        Ok(())
    }

    /// Como `check`, para quien entra con un código (además, el límite de todos juntos).
    pub fn check_codes(&self) -> Result<(), u64> {
        let now = Instant::now();
        match self.global_until {
            Some(t) if t > now => Err((t - now).as_secs() + 1),
            _ => Ok(()),
        }
    }

    pub fn fail(&mut self, who: &str) {
        let now = Instant::now();
        // (que la lista no crezca sin fin)
        if self.per.len() > 1000 {
            self.per.retain(|_, (_, until)| until.is_some_and(|t| t > now));
        }
        let e = self.per.entry(who.to_string()).or_default();
        e.0 += 1;
        if e.0 >= MAX_FAILS {
            e.0 = 0;
            e.1 = Some(now + LOCK);
        }
    }

    /// Un código (o su contraseña) que no vale: cuenta también para el límite de todos juntos.
    pub fn fail_code(&mut self, who: &str) {
        self.fail(who);
        let now = Instant::now();
        self.global.push_back(now);
        while self.global.front().is_some_and(|t| now - *t > Duration::from_secs(600)) {
            self.global.pop_front();
        }
        if self.global.len() > 20 {
            self.global_until = Some(now + Duration::from_secs(60));
        }
    }

    pub fn success(&mut self, who: &str) {
        self.per.remove(who);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> snow::Keypair {
        snow::Builder::new(NOISE_IK.parse().unwrap()).generate_keypair().unwrap()
    }

    #[test]
    fn ik_conexion_y_suplantacion() {
        let (host, cli, falso) = (keys(), keys(), keys());
        let hello = Hello { name: "PC1".into(), version: 1 };
        let (ini, m1) = IkInitiator::start(&cli.private, &host.public, &hello).unwrap();
        let resp = IkResponder::read(&host.private, &m1).unwrap();
        assert_eq!(resp.client_public, cli.public);
        assert_eq!(resp.hello.name, "PC1");
        let (mut hs, m2) = resp.accept().unwrap();
        let mut cs = ini.finish(&m2).unwrap();
        let c = Ctrl::Password { password: "secreta123".into() };
        assert_eq!(hs.open(&cs.seal(&c).unwrap()).unwrap(), c);
        // Alguien sin la clave privada de PC2 no puede leer el IK1 ni responder.
        let (_ini2, m1b) = IkInitiator::start(&cli.private, &host.public, &hello).unwrap();
        assert!(IkResponder::read(&falso.private, &m1b).is_err());
    }

    #[test]
    fn contrasenas_y_bloqueo() {
        let h = hash_password("contraseña-larga").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("contraseña-larga", &h));
        assert!(!verify_password("otra", &h));
        let mut g = Guard::default();
        for _ in 0..4 {
            assert!(g.check("pc").is_ok());
            g.fail("pc");
        }
        g.fail("pc");
        assert!(g.check("pc").is_err());
        assert!(g.check("otro").is_ok());
        // muchos códigos fallados: espera quien entra con código, no mis PCs ni los invitados
        for i in 0..21 {
            assert!(g.check_codes().is_ok());
            g.fail_code(&format!("pc{i}"));
        }
        assert!(g.check_codes().is_err());
        assert!(g.check("otro").is_ok());
    }

    /// Los mensajes que se cruzan con las versiones publicadas, letra a letra.
    #[test]
    fn mensajes_de_control_iguales() {
        let j = |c: &Ctrl| serde_json::to_string(c).unwrap();
        let guest = Ctrl::Guest { ed: "e".into(), sig: "s".into(), user: "u".into(), device: "d".into(), invite: Some("i".into()), code: None, password: None, pcs: 2 };
        assert_eq!(j(&guest), r#"{"t":"guest","ed":"e","sig":"s","user":"u","device":"d","invite":"i","code":null,"password":null,"pcs":2}"#);
        assert_eq!(j(&Ctrl::Owner { ed: "e".into(), sig: "s".into(), device: "d".into() }), r#"{"t":"owner","ed":"e","sig":"s","device":"d"}"#);
        assert_eq!(j(&Ctrl::AuthOk { host_name: "h".into(), stream_secret: "x".into() }), r#"{"t":"auth_ok","host_name":"h","stream_secret":"x"}"#);
        assert_eq!(j(&Ctrl::AuthFail { reason: "r".into() }), r#"{"t":"auth_fail","reason":"r"}"#);
        assert_eq!(j(&Ctrl::Candidates { list: vec!["c".into()] }), r#"{"t":"candidates","list":["c"]}"#);
        assert!(matches!(serde_json::from_str(r#"{"t":"password","password":"p"}"#), Ok(Ctrl::Password { .. })));
    }
}
