//! Seguridad de la conexión (todo viaja por la señalización como datos opacos):
//!
//! **Emparejamiento** (primera vez): PC2 genera un código de un solo uso (8 caracteres, 5 min).
//! SPAKE2(código) da a ambos una clave fuerte sin revelar el código: ni el servidor ni nadie que
//! escuche puede probar códigos sin conexión. Esa clave se usa como PSK de un handshake Noise XXpsk3
//! que intercambia y autentica las claves estáticas de ambos PCs. PC2 pide aprobación manual y PC1
//! elige su contraseña (PC2 guarda solo el hash Argon2id).
//!
//! **Conexión** (siguientes veces): Noise IK con la clave de PC2 fijada al emparejar (si el servidor
//! intentara hacerse pasar por PC2, el handshake fallaría). PC2 comprueba que la clave de PC1 está
//! autorizada y, ya dentro del canal cifrado, su contraseña (con bloqueo tras varios fallos).

use anyhow::{Context, Result, bail};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

pub const NOISE_IK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
pub const NOISE_XXPSK3: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
const SPAKE_ID: &[u8] = b"puente-emparejamiento-v1";

/// Tipo de cada trama (primer byte) dentro de `Signal.data`.
pub mod frame {
    pub const IK1: u8 = 0x01; // C→H: Noise IK mensaje 1
    pub const IK2: u8 = 0x81; // H→C: Noise IK mensaje 2
    pub const SPAKE_C: u8 = 0x10; // C→H
    pub const SPAKE_H: u8 = 0x90; // H→C
    pub const XX1: u8 = 0x11;
    pub const XX2: u8 = 0x91;
    pub const XX3: u8 = 0x12;
    pub const SECURE: u8 = 0x02; // cualquier sentido: mensaje de control cifrado con Noise
    pub const ERROR: u8 = 0xEE; // H→C: error en claro (antes de tener canal cifrado)
}

/// Mensajes de control que viajan ya cifrados (trama SECURE).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Ctrl {
    /// C→H (conexión): contraseña de este PC1.
    Password { password: String },
    /// H→C: autenticado; secreto para derivar las claves del streaming.
    AuthOk { host_name: String, stream_secret: String },
    AuthFail { reason: String },
    /// H→C (emparejamiento): el usuario de PC2 aprobó.
    Approved { host_name: String },
    /// C→H (emparejamiento): contraseña elegida.
    SetPassword { password: String },
    Paired,
    Rejected { reason: String },
    /// Ambos: candidatos de red para el NAT traversal.
    Candidates { list: Vec<String> },
    /// C→H (invitado, sin emparejar): quién es (su clave Ed25519 firma su clave Noise) y con qué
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
    /// C→H: un PC de la misma cuenta (lo controla su dueño, sin emparejar ni contraseña).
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

    pub fn remote_static(&self) -> Option<Vec<u8>> {
        self.t.get_remote_static().map(|k| k.to_vec())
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

// ---------------------------------------------------------------- emparejamiento (SPAKE2 + XXpsk3)

pub fn new_pairing_code() -> String {
    let b: [u8; 5] = rand::random();
    let s = data_encoding::BASE32_NOPAD.encode(&b);
    format!("{}-{}", &s[..4], &s[4..8])
}

fn spake(code: &str) -> (spake2::Spake2<spake2::Ed25519Group>, Vec<u8>) {
    let norm: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect();
    spake2::Spake2::<spake2::Ed25519Group>::start_symmetric(&spake2::Password::new(norm.as_bytes()), &spake2::Identity::new(SPAKE_ID))
}

fn psk(key: &[u8]) -> Result<[u8; 32]> {
    key.get(..32).context("clave SPAKE2 corta")?.try_into().map_err(|_| anyhow::anyhow!("clave SPAKE2"))
}

/// PC1: estados del emparejamiento.
pub struct PairInitiator {
    spake: Option<spake2::Spake2<spake2::Ed25519Group>>,
    local_private: Vec<u8>,
    hs: Option<snow::HandshakeState>,
}

impl PairInitiator {
    pub fn start(code: &str, local_private: &[u8]) -> (Self, Vec<u8>) {
        let (s, msg) = spake(code);
        (Self { spake: Some(s), local_private: local_private.to_vec(), hs: None }, with_type(frame::SPAKE_C, &msg))
    }

    /// Recibe el SPAKE2 de PC2 y devuelve el XX1.
    pub fn on_spake(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let body = expect(data, frame::SPAKE_H)?;
        let key = self.spake.take().context("estado")?.finish(body).map_err(|_| anyhow::anyhow!("SPAKE2 inválido"))?;
        let mut hs = snow::Builder::new(NOISE_XXPSK3.parse()?)
            .local_private_key(&self.local_private)?
            .psk(3, &psk(&key)?)?
            .build_initiator()?;
        let mut buf = vec![0u8; 1024];
        let n = hs.write_message(&[], &mut buf)?;
        self.hs = Some(hs);
        Ok(with_type(frame::XX1, &buf[..n]))
    }

    /// Recibe XX2, devuelve XX3 (con nuestro saludo) y el canal cifrado.
    pub fn on_xx2(&mut self, data: &[u8], hello: &Hello) -> Result<(Vec<u8>, Secure)> {
        let body = expect(data, frame::XX2)?;
        let mut hs = self.hs.take().context("estado")?;
        let mut buf = vec![0u8; 1024];
        hs.read_message(body, &mut buf).context("código incorrecto")?;
        let n = hs.write_message(&serde_json::to_vec(hello)?, &mut buf)?;
        Ok((with_type(frame::XX3, &buf[..n]), Secure { t: hs.into_transport_mode()? }))
    }
}

pub struct PairResponder {
    hs: snow::HandshakeState,
}

impl PairResponder {
    /// PC2: recibe SPAKE_C + prepara el responder. Devuelve el SPAKE_H.
    pub fn start(code: &str, local_private: &[u8], data: &[u8]) -> Result<(Self, Vec<u8>)> {
        let body = expect(data, frame::SPAKE_C)?;
        let (s, msg) = spake(code);
        let key = s.finish(body).map_err(|_| anyhow::anyhow!("SPAKE2 inválido"))?;
        let hs = snow::Builder::new(NOISE_XXPSK3.parse()?).local_private_key(local_private)?.psk(3, &psk(&key)?)?.build_responder()?;
        Ok((Self { hs }, with_type(frame::SPAKE_H, &msg)))
    }

    pub fn on_xx1(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        let body = expect(data, frame::XX1)?;
        let mut buf = vec![0u8; 1024];
        self.hs.read_message(body, &mut buf)?;
        let n = self.hs.write_message(&[], &mut buf)?;
        Ok(with_type(frame::XX2, &buf[..n]))
    }

    /// Si el código no coincidía, aquí falla (la PSK no cuadra).
    pub fn on_xx3(mut self, data: &[u8]) -> Result<(Secure, Hello)> {
        let body = expect(data, frame::XX3)?;
        let mut buf = vec![0u8; 1024];
        let n = self.hs.read_message(body, &mut buf).context("código de emparejamiento incorrecto")?;
        let hello: Hello = serde_json::from_slice(&buf[..n])?;
        Ok((Secure { t: self.hs.into_transport_mode()? }, hello))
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

pub const MIN_PASSWORD: usize = 8;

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
    fn emparejamiento_codigo_bueno_y_malo() {
        let (host, cli) = (keys(), keys());
        let hello = Hello { name: "PC1".into(), version: 1 };
        // bueno (con formato distinto al escribirlo)
        let (mut ini, s1) = PairInitiator::start("abcd-efgh", &cli.private);
        let (mut resp, s2) = PairResponder::start("ABCDEFGH", &host.private, &s1).unwrap();
        let x1 = ini.on_spake(&s2).unwrap();
        let x2 = resp.on_xx1(&x1).unwrap();
        let (x3, mut cs) = ini.on_xx2(&x2, &hello).unwrap();
        let (mut hs, h) = resp.on_xx3(&x3).unwrap();
        assert_eq!(h.name, "PC1");
        assert_eq!(hs.remote_static().unwrap(), cli.public);
        assert_eq!(cs.remote_static().unwrap(), host.public);
        let m = Ctrl::Paired;
        assert_eq!(cs.open(&hs.seal(&m).unwrap()).unwrap(), m);
        // malo
        let (mut ini, s1) = PairInitiator::start("AAAA-AAAA", &cli.private);
        let (mut resp, s2) = PairResponder::start("BBBB-BBBB", &host.private, &s1).unwrap();
        let x1 = ini.on_spake(&s2).unwrap();
        let x2 = resp.on_xx1(&x1).unwrap();
        let r = ini.on_xx2(&x2, &hello);
        // con código distinto falla en un lado u otro, nunca se completa
        if let Ok((x3, _)) = r {
            assert!(resp.on_xx3(&x3).is_err());
        }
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

    #[test]
    fn codigo_emparejamiento() {
        let c = new_pairing_code();
        assert_eq!(c.len(), 9);
        assert_eq!(&c[4..5], "-");
    }
}
