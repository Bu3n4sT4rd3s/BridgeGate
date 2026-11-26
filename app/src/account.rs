//! J2: usuario de este PC, amigos, invitaciones y códigos de partida.
//!
//! - El servidor guarda usuarios y amistades; este módulo mantiene una copia (`info`) que se
//!   refresca cuando el servidor avisa, y una cola de peticiones que manda la sesión de
//!   señalización del host (connect.rs) en cuanto puede.
//! - Invitados (no emparejados) entran a una partida en curso con una invitación (token de un uso
//!   que el PC2 da y el servidor entrega solo al amigo) o con un código (caduca, usos limitados y
//!   contraseña opcional). Se identifican con su clave Ed25519 firmando su clave Noise.

use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::{Signer, Verifier};
use puente_proto::{AccReq, AccResp, AccountInfo, ConfigItem};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

const NOISE_SIG_CONTEXT: &[u8] = b"puente-noise-v1|";
const GUEST_SIG_CONTEXT: &[u8] = b"puente-guest-v1|";

// ---------------------------------------------------------------- estado del usuario

/// Invitación recibida de un amigo.
#[derive(Clone, Debug)]
pub struct Invite {
    pub from: String,
    pub join: JoinInfo,
    pub token: String,
    pub at: Instant,
}

#[derive(Default)]
struct State {
    info: Option<AccountInfo>,
    invites: Vec<Invite>,
    /// Último resultado que enseñar (texto, ¿error?, cuándo).
    msg: Option<(String, bool, Instant)>,
    link_code: Option<(String, Instant)>,
    queue: VecDeque<AccReq>,
    code_waiters: HashMap<String, mpsc::Sender<Option<JoinInfo>>>,
    online: bool,
    last_status: String,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap();
    f(g.get_or_insert_with(State::default))
}

/// Pide algo al servidor (se manda en cuanto haya conexión).
pub fn send(req: AccReq) {
    with(|s| {
        if s.queue.len() < 200 {
            s.queue.push_back(req)
        }
    });
}

/// (la sesión de señalización) lo que hay que mandar
pub fn take_queue() -> Vec<AccReq> {
    with(|s| s.queue.drain(..).collect())
}

/// (la sesión de señalización) registrada / caída
pub fn set_online(on: bool) {
    let was = with(|s| std::mem::replace(&mut s.online, on));
    if on && !was {
        send(AccReq::Get);
        // el estado publicado se vuelve a mandar (el servidor lo olvida al desconectar)
        let st = with(|s| std::mem::take(&mut s.last_status));
        if !st.is_empty() {
            publish_status(&st);
        }
    }
}

pub fn online() -> bool {
    with(|s| s.online)
}

/// Copia de lo que sabe este PC de su usuario (None = aún no ha hablado con el servidor).
pub fn info() -> Option<AccountInfo> {
    with(|s| s.info.clone())
}

pub fn my_name() -> Option<String> {
    with(|s| s.info.as_ref().and_then(|i| i.name.clone()))
}

/// (capturas de la autoprueba) datos de ejemplo
pub fn set_example(info: AccountInfo, invites: Vec<Invite>) {
    with(|s| {
        s.info = Some(info);
        s.invites = invites;
        s.online = true;
    });
}

pub fn invites() -> Vec<Invite> {
    with(|s| {
        s.invites.retain(|i| i.at.elapsed() < Duration::from_secs(10 * 60));
        s.invites.clone()
    })
}

pub fn dismiss_invite(token: &str) {
    with(|s| s.invites.retain(|i| i.token != token));
}

pub fn message() -> Option<(String, bool)> {
    with(|s| {
        if s.msg.as_ref().is_some_and(|(_, _, t)| t.elapsed() > Duration::from_secs(10)) {
            s.msg = None;
        }
        s.msg.as_ref().map(|(m, e, _)| (m.clone(), *e))
    })
}

pub fn set_message(m: &str, error: bool) {
    with(|s| s.msg = Some((m.to_string(), error, Instant::now())));
}

pub fn link_code() -> Option<String> {
    with(|s| {
        if s.link_code.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(300)) {
            s.link_code = None;
        }
        s.link_code.as_ref().map(|(c, _)| c.clone())
    })
}

/// Estado que ven los amigos (solo se manda si cambia).
pub fn publish_status(json: &str) {
    let changed = with(|s| {
        if s.last_status == json {
            false
        } else {
            s.last_status = json.to_string();
            true
        }
    });
    if changed && online() {
        send(AccReq::Status { json: json.to_string() });
    }
}

/// ¿De qué PC es este código de partida? (espera la respuesta del servidor; datos comprobados)
pub fn resolve_code(code: &str, timeout: Duration) -> Option<JoinInfo> {
    let code = code.trim().to_ascii_uppercase();
    let (tx, rx) = mpsc::channel();
    with(|s| s.code_waiters.insert(code.clone(), tx));
    send(AccReq::ResolveCode { code });
    rx.recv_timeout(timeout).ok().flatten()
}

/// Ajustes que llegan de otro PC de mi usuario: se aplican y se confirma.
static CONFIG_HOOK: Mutex<Option<Box<dyn Fn(&str) + Send>>> = Mutex::new(None);

pub fn set_config_hook(f: impl Fn(&str) + Send + 'static) {
    *CONFIG_HOOK.lock().unwrap() = Some(Box::new(f));
}

/// (la sesión de señalización) respuesta o aviso del servidor
pub fn on_resp(resp: AccResp) {
    match resp {
        AccResp::Info { info } => with(|s| s.info = Some(info)),
        AccResp::Refresh => send(AccReq::Get),
        AccResp::LinkCode { code } => with(|s| s.link_code = Some((code, Instant::now()))),
        AccResp::Ok { what } => {
            let m = match what.as_str() {
                "register" => "Usuario creado",
                "link" => "Este PC ya está vinculado a tu usuario",
                "unlink" => "PC quitado de tu usuario",
                "friend_add" => "Hecho: petición de amistad enviada (o aceptada)",
                "friend_remove" => "Amistad quitada",
                "block" => "Usuario bloqueado",
                "unblock" => "Usuario desbloqueado",
                "invite" => "Invitación enviada",
                "push_config" => "Ajustes enviados (se aplican cuando ese PC esté encendido)",
                _ => "",
            };
            if !m.is_empty() {
                set_message(m, false);
            }
            send(AccReq::Get);
        }
        AccResp::Err { msg, .. } => set_message(&msg, true),
        AccResp::Invite { from, token, json, .. } => match serde_json::from_str::<JoinInfo>(&json) {
            Ok(join) if join.verify().is_ok() => {
                tracing::info!("invitación de «{from}» a una partida en «{}»", join.pc);
                with(|s| {
                    s.invites.retain(|i| i.token != token);
                    s.invites.push(Invite { from, join, token, at: Instant::now() })
                });
            }
            _ => tracing::warn!("invitación de «{from}» con datos no válidos: se ignora"),
        },
        AccResp::Code { code, host_id, json } => {
            if let Some(tx) = with(|s| s.code_waiters.remove(&code)) {
                let join = serde_json::from_str::<JoinInfo>(&json).ok().filter(|j| Some(&j.host) == host_id.as_ref() && j.verify().is_ok());
                let _ = tx.send(join);
            }
        }
        AccResp::Config { item } => apply_config(item),
    }
}

fn apply_config(item: ConfigItem) {
    tracing::info!("ajustes recibidos de otro PC de mi usuario ({})", item.from_device);
    if let Some(h) = CONFIG_HOOK.lock().unwrap().as_ref() {
        h(&item.json);
    }
    send(AccReq::AckConfig { ts: item.ts });
    set_message("Se han aplicado ajustes enviados desde otro de tus PCs", false);
}

// ---------------------------------------------------------------- datos para entrar a una partida

/// Lo que necesita un invitado para conectar con un PC2 que no conoce: su ID, su clave Noise y
/// la prueba (firma Ed25519) de que esa clave es de ese PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct JoinInfo {
    pub host: String,
    pub noise: String,
    pub ed: String,
    pub sig: String,
    #[serde(default)]
    pub pc: String,
    #[serde(default)]
    pub game: String,
}

impl JoinInfo {
    pub fn new(identity: &crate::store::Identity, pc: &str, game: &str) -> Result<Self> {
        let key = identity.signing_key()?;
        let mut m = NOISE_SIG_CONTEXT.to_vec();
        m.extend_from_slice(identity.noise_public.as_bytes());
        Ok(Self {
            host: identity.host_id()?,
            noise: identity.noise_public.clone(),
            ed: B64.encode(key.verifying_key().to_bytes()),
            sig: B64.encode(key.sign(&m).to_bytes()),
            pc: pc.into(),
            game: game.into(),
        })
    }

    /// La clave Noise es de verdad del PC `host` (no se la ha inventado nadie por el camino).
    pub fn verify(&self) -> Result<()> {
        let ed: [u8; 32] = B64.decode(&self.ed)?.try_into().map_err(|_| anyhow::anyhow!("clave inválida"))?;
        if puente_proto::host_id_from_pubkey(&ed) != self.host {
            bail!("la clave no corresponde a ese PC");
        }
        let sig: [u8; 64] = B64.decode(&self.sig)?.try_into().map_err(|_| anyhow::anyhow!("firma inválida"))?;
        let mut m = NOISE_SIG_CONTEXT.to_vec();
        m.extend_from_slice(self.noise.as_bytes());
        ed25519_dalek::VerifyingKey::from_bytes(&ed)?.verify(&m, &ed25519_dalek::Signature::from_bytes(&sig))?;
        Ok(())
    }
}

/// Cómo entra un invitado.
#[derive(Clone, Debug)]
pub enum GuestVia {
    Invite(String),
    Code { code: String, password: String },
}

/// Prueba de identidad del invitado: su clave Ed25519 firma su clave Noise.
pub fn guest_proof(identity: &crate::store::Identity) -> Result<(String, String)> {
    let key = identity.signing_key()?;
    let mut m = GUEST_SIG_CONTEXT.to_vec();
    m.extend_from_slice(identity.noise_public.as_bytes());
    Ok((B64.encode(key.verifying_key().to_bytes()), B64.encode(key.sign(&m).to_bytes())))
}

/// (PC2) Comprueba la prueba; devuelve el ID del PC del invitado.
pub fn verify_guest_proof(noise_public_b64: &str, ed: &str, sig: &str) -> Result<String> {
    let ed: [u8; 32] = B64.decode(ed)?.try_into().map_err(|_| anyhow::anyhow!("clave inválida"))?;
    let sig: [u8; 64] = B64.decode(sig)?.try_into().map_err(|_| anyhow::anyhow!("firma inválida"))?;
    let mut m = GUEST_SIG_CONTEXT.to_vec();
    m.extend_from_slice(noise_public_b64.as_bytes());
    ed25519_dalek::VerifyingKey::from_bytes(&ed)?.verify(&m, &ed25519_dalek::Signature::from_bytes(&sig))?;
    Ok(puente_proto::host_id_from_pubkey(&ed))
}

// ---------------------------------------------------------------- PC2: invitaciones y códigos

struct CodeRule {
    expires: Instant,
    uses: u32,
    /// Hash Argon2id de la contraseña (None = sin contraseña).
    password: Option<String>,
}

/// Un invitado admitido (mientras dure la partida).
#[derive(Clone, Debug)]
pub struct Guest {
    pub user: String,
    pub device: String,
    /// Entró por invitación (ya aprobado por quien invitó).
    pub invited: bool,
}

static INVITES: Mutex<Option<HashMap<String, (String, Instant)>>> = Mutex::new(None);
static CODES: Mutex<Option<HashMap<String, CodeRule>>> = Mutex::new(None);
static GUESTS: Mutex<Option<HashMap<String, Guest>>> = Mutex::new(None);

fn random_code(n: usize) -> String {
    (0..n).map(|_| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[rand::random_range(0..32)] as char).collect()
}

/// (PC2) Invitación de un uso (10 min) para `to`.
pub fn new_invite(to: &str) -> String {
    let token = B64.encode(rand::random::<[u8; 18]>());
    let mut g = INVITES.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    m.retain(|_, (_, t)| t.elapsed() < Duration::from_secs(600));
    m.insert(token.clone(), (to.to_ascii_lowercase(), Instant::now()));
    token
}

/// (PC2) Código de partida: `ttl` minutos, `uses` personas, contraseña opcional. Se registra en el
/// servidor para que otros encuentren este PC con él.
pub fn new_code(ttl_min: u32, uses: u32, password: Option<&str>, join: &JoinInfo) -> Result<String> {
    let code = random_code(6);
    let password = match password.filter(|p| !p.is_empty()) {
        Some(p) => Some(crate::auth::hash_password(p)?),
        None => None,
    };
    let ttl = Duration::from_secs(ttl_min.clamp(1, 24 * 60) as u64 * 60);
    CODES.lock().unwrap().get_or_insert_with(HashMap::new).insert(code.clone(), CodeRule { expires: Instant::now() + ttl, uses: uses.max(1), password });
    send(AccReq::RegisterCode { code: code.clone(), ttl_secs: ttl.as_secs() as u32, json: serde_json::to_string(join)? });
    Ok(code)
}

/// (PC2) Anula todos los códigos (p. ej. al acabar la partida).
pub fn drop_codes() {
    let codes: Vec<String> = CODES.lock().unwrap().take().map(|m| m.into_keys().collect()).unwrap_or_default();
    for c in codes {
        send(AccReq::DropCode { code: c });
    }
}

/// (PC2) ¿Puede entrar este invitado? Gasta la invitación o un uso del código.
pub fn admit(noise_key: &str, user: &str, device_label: &str, invite: Option<&str>, code: Option<&str>, password: Option<&str>) -> Result<Guest, String> {
    let user: String = user.chars().filter(|c| !c.is_control()).take(40).collect();
    let device: String = device_label.chars().filter(|c| !c.is_control()).take(40).collect();
    let invited = if let Some(t) = invite {
        let mut g = INVITES.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        match m.remove(t) {
            Some((to, at)) if at.elapsed() < Duration::from_secs(600) => {
                if !to.is_empty() && to != user.to_ascii_lowercase() {
                    return Err("esa invitación es para otra persona".into());
                }
                true
            }
            _ => return Err("la invitación ha caducado o ya se usó".into()),
        }
    } else if let Some(c) = code {
        let c = c.trim().to_ascii_uppercase();
        let mut g = CODES.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        m.retain(|_, r| r.expires > Instant::now() && r.uses > 0);
        let Some(rule) = m.get_mut(&c) else { return Err("código incorrecto o caducado".into()) };
        if let Some(h) = &rule.password {
            if !crate::auth::verify_password(password.unwrap_or(""), h) {
                return Err("contraseña de la partida incorrecta".into());
            }
        }
        rule.uses -= 1;
        false
    } else {
        return Err("hace falta una invitación o un código".into());
    };
    let guest = Guest { user, device, invited };
    GUESTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(noise_key.to_string(), guest.clone());
    Ok(guest)
}

/// (PC2) Datos del invitado con esta clave (si lo es).
pub fn guest(noise_key: &str) -> Option<Guest> {
    GUESTS.lock().unwrap().as_ref()?.get(noise_key).cloned()
}

pub fn forget_guest(noise_key: &str) {
    if let Some(m) = GUESTS.lock().unwrap().as_mut() {
        m.remove(noise_key);
    }
}

/// ¿Esta contraseña es la del código? (para la autoprueba)
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_info_and_proofs() {
        let id = crate::store::Identity::generate().unwrap();
        let j = JoinInfo::new(&id, "PC-SALON", "Hades").unwrap();
        assert!(j.verify().is_ok());
        let mut bad = j.clone();
        bad.noise = crate::store::Identity::generate().unwrap().noise_public;
        assert!(bad.verify().is_err(), "una clave Noise cambiada por el camino se detecta");
        let g = crate::store::Identity::generate().unwrap();
        let (ed, sig) = guest_proof(&g).unwrap();
        assert_eq!(verify_guest_proof(&g.noise_public, &ed, &sig).unwrap(), g.host_id().unwrap());
        assert!(verify_guest_proof(&id.noise_public, &ed, &sig).is_err());
    }

    #[test]
    fn invites_and_codes() {
        let t = new_invite("Marc");
        assert!(admit("k1", "ana", "PC", Some(&t), None, None).is_err(), "para otra persona");
        let t = new_invite("marc");
        assert!(admit("k1", "Marc", "PC-MARC", Some(&t), None, None).unwrap().invited);
        assert!(admit("k1", "Marc", "PC-MARC", Some(&t), None, None).is_err(), "un solo uso");
        assert_eq!(guest("k1").unwrap().device, "PC-MARC");
        let id = crate::store::Identity::generate().unwrap();
        let j = JoinInfo::new(&id, "PC", "").unwrap();
        let c = new_code(10, 2, Some("secreta1"), &j).unwrap();
        assert!(admit("k2", "x", "y", None, Some(&c), Some("mala")).is_err());
        assert!(admit("k2", "x", "y", None, Some(&c.to_lowercase()), Some("secreta1")).is_ok());
        assert!(admit("k3", "x", "y", None, Some(&c), Some("secreta1")).is_ok());
        assert!(admit("k4", "x", "y", None, Some(&c), Some("secreta1")).is_err(), "sin usos");
        let c2 = new_code(10, 1, None, &j).unwrap();
        assert!(admit("k5", "x", "y", None, Some(&c2), None).is_ok());
    }
}
