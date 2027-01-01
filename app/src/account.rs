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
    /// Resultado de la última comprobación de contraseña (abrir Puente).
    pw_check: Option<bool>,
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
        *MY_PCS.lock().unwrap() = None;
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
    // (si el usuario no quiere que se vea a qué juega, sin el juego)
    let owned;
    let json = if crate::profile::profile_cached().card.show_game {
        json
    } else {
        let mut v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        if v.get("game").is_some() {
            v["game"] = serde_json::Value::String(String::new());
        }
        owned = v.to_string();
        owned.as_str()
    };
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
        AccResp::Info { info } => {
            save_my_devices(&info);
            with(|s| s.info = Some(info));
            *MY_PCS.lock().unwrap() = None;
        }
        AccResp::Refresh => send(AccReq::Get),
        AccResp::LinkCode { code } => with(|s| s.link_code = Some((code, Instant::now()))),
        AccResp::Ok { what } if what.starts_with("wake:") => {
            let n: usize = what[5..].parse().unwrap_or(0);
            crate::xp::funcion("encendido");
            set_message(&if n > 0 { format!("Encendiendo… (además, {n} PC(s) de su red ayudan a despertarlo)") } else { "Encendiendo… (tarda 1-2 min)".to_string() }, false);
        }
        AccResp::Ok { what } if what.starts_with("xp:") => set_message(&what[3..], false),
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
                "link_request" => "Petición enviada: acéptala desde un PC de esa cuenta",
                "link_accept" => "PC aceptado en tu cuenta",
                "link_reject" => "Petición rechazada",
                "change_password" => "Contraseña cambiada",
                "push_config" => "Ajustes enviados (se aplican cuando ese PC esté encendido)",
                _ => "",
            };
            if what == "check_password" {
                with(|s| s.pw_check = Some(true));
                return;
            }
            if !m.is_empty() {
                set_message(m, false);
            }
            send(AccReq::Get);
        }
        AccResp::Err { what, msg } => {
            if what == "check_password" {
                with(|s| s.pw_check = Some(false));
            }
            set_message(&msg, true)
        }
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
        // (otro PC de mi red está apagado y alguien quiere encenderlo: lo despierto desde dentro)
        AccResp::WakeRelay { macs } => {
            std::thread::spawn(move || crate::encendido::relay(&macs));
        }
        // (si ya llevaba rato encendido no fue el encendido a distancia: alguien lo pidió creyéndolo
        // apagado; si no, al acabar la partida se apagaba solo)
        AccResp::Woken => {
            #[cfg(windows)]
            {
                let up = crate::win::wake::secs_since_power_on();
                if up > 20 * 60 {
                    tracing::info!("encendido: el servidor dice que me encendieron a distancia, pero llevo {} min encendido: no cuenta", up / 60);
                    return;
                }
            }
            crate::encendido::mark_woken()
        }
        AccResp::Profile { user, json } => {
            let mut g = PROFILES.lock().unwrap();
            let m = g.get_or_insert_with(HashMap::new);
            let e = m.entry(user.to_lowercase()).or_insert_with(|| PublicProfile { json: serde_json::Value::Null, avatar: None, banner: None, frame: None, at: Instant::now(), version: 0 });
            let v: serde_json::Value = serde_json::from_str(&json).unwrap_or(serde_json::Value::Null);
            e.at = Instant::now();
            // (la versión solo sube si cambia algo: con ella se rehacen la foto y el fondo —un GIF de
            // 60 imágenes— y antes subía cada minuto aunque fuera igual, se decodificaba de nuevo y se
            // quedaban las texturas viejas en la gráfica)
            if e.json != v {
                e.json = v;
                e.version += 1;
            }
        }
        AccResp::ProfileImage { user, kind, b64 } => {
            let mut g = PROFILES.lock().unwrap();
            let m = g.get_or_insert_with(HashMap::new);
            if let Some(e) = m.get_mut(&user.to_lowercase()) {
                let img = B64.decode(b64).ok().map(std::sync::Arc::new);
                let slot = match kind.as_str() {
                    "avatar" => &mut e.avatar,
                    "frame" => &mut e.frame,
                    _ => &mut e.banner,
                };
                if slot.as_deref() != img.as_deref() {
                    *slot = img;
                    e.version += 1;
                }
            }
        }
        AccResp::Tickets { json } => {
            *TICKETS.lock().unwrap() = Some((serde_json::from_str(&json).unwrap_or_default(), Instant::now()));
        }
        AccResp::Xp { user, json, news } => crate::xp::on_xp(user, json, news),
        AccResp::TicketsAdmin { json } => {
            *ADMIN_TICKETS.lock().unwrap() = Some((serde_json::from_str(&json).unwrap_or_default(), Instant::now()));
        }
    }
}

// ---------------------------------------------------------------- panel de soporte (admin)

static ADMIN_TICKETS: Mutex<Option<(Vec<serde_json::Value>, Instant)>> = Mutex::new(None);
static ADMIN_ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Todos los tickets (solo si el servidor dice que soy el admin; si no, None siempre).
pub fn admin_tickets(max_age: Duration) -> Option<Vec<serde_json::Value>> {
    let cur = ADMIN_TICKETS.lock().unwrap().clone();
    if cur.as_ref().is_none_or(|(_, t)| t.elapsed() > max_age) && online() {
        let mut a = ADMIN_ASKED.lock().unwrap();
        if a.is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
            *a = Some(Instant::now());
            send(AccReq::TicketAdmin { action: "list".into(), id: String::new(), text: String::new() });
        }
    }
    cur.map(|c| c.0)
}

/// ¿Soy el admin de soporte? (el servidor me ha mandado el panel alguna vez)
pub fn is_admin() -> bool {
    let _ = admin_tickets(Duration::from_secs(120));
    ADMIN_TICKETS.lock().unwrap().is_some()
}

pub fn ticket_admin(op: &str, id: &str, text: &str) {
    send(AccReq::TicketAdmin { action: op.into(), id: id.into(), text: text.into() });
}

// ---------------------------------------------------------------- tickets de soporte

static TICKETS: Mutex<Option<(Vec<serde_json::Value>, Instant)>> = Mutex::new(None);
static TICKETS_ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Mis tickets (los pide al servidor si no hay o tienen más de `max_age`).
pub fn tickets(max_age: Duration) -> Option<Vec<serde_json::Value>> {
    let cur = TICKETS.lock().unwrap().clone();
    if cur.as_ref().is_none_or(|(_, t)| t.elapsed() > max_age) && online() {
        let mut a = TICKETS_ASKED.lock().unwrap();
        if a.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            *a = Some(Instant::now());
            send(AccReq::TicketList);
        }
    }
    cur.map(|c| c.0)
}

// ---------------------------------------------------------------- perfiles públicos

/// Perfil público de un usuario (lo que guarda el servidor).
#[derive(Clone)]
pub struct PublicProfile {
    pub json: serde_json::Value,
    // (compartidas: el perfil se pide en cada fotograma y copiar un GIF de 1 MB cada vez pesa)
    pub avatar: Option<std::sync::Arc<Vec<u8>>>,
    pub banner: Option<std::sync::Arc<Vec<u8>>>,
    /// Marco propio (PNG con transparencia).
    pub frame: Option<std::sync::Arc<Vec<u8>>>,
    pub at: Instant,
    /// Sube con cada cambio (para refrescar las imágenes).
    pub version: u64,
}

static PROFILES: Mutex<Option<HashMap<String, PublicProfile>>> = Mutex::new(None);
static PROFILE_ASKED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// Perfil de un usuario: el que hay en caché, y lo pide al servidor si no está o tiene más de 1 min.
/// Nombre que se ha puesto `user` en su perfil (si es distinto de vacío).
pub fn display_name(user: &str) -> Option<String> {
    public_profile(user).and_then(|p| p.json["name"].as_str().map(|s| s.trim().to_string())).filter(|n| !n.is_empty())
}

pub fn public_profile(user: &str) -> Option<PublicProfile> {
    let key = user.to_lowercase();
    let cur = PROFILES.lock().unwrap().get_or_insert_with(HashMap::new).get(&key).cloned();
    if cur.as_ref().is_none_or(|p| p.at.elapsed() > Duration::from_secs(60)) {
        let mut asked = PROFILE_ASKED.lock().unwrap();
        let m = asked.get_or_insert_with(HashMap::new);
        if m.get(&key).is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
            m.insert(key, Instant::now());
            send(AccReq::GetProfile { user: user.to_string() });
        }
    }
    cur
}

/// Pide ya el perfil de alguien (al abrirlo: si ha cambiado la foto o el fondo, que se vea al momento).
pub fn refresh_profile(user: &str) {
    let key = user.to_lowercase();
    if let Some(m) = PROFILE_ASKED.lock().unwrap().as_mut() {
        m.remove(&key);
    }
    if let Some(e) = PROFILES.lock().unwrap().as_mut().and_then(|m| m.get_mut(&key)) {
        if let Some(t) = Instant::now().checked_sub(Duration::from_secs(120)) {
            e.at = t;
        }
    }
    let _ = public_profile(user);
}

/// Publica mi perfil (texto e imágenes; None = no tocar esa imagen, Some(vacío) = quitarla).
pub fn publish_profile(json: String, avatar: Option<Vec<u8>>, banner: Option<Vec<u8>>, frame: Option<Vec<u8>>) {
    send(AccReq::SetProfile { json });
    if let Some(a) = avatar {
        send(AccReq::SetProfileImage { kind: "avatar".into(), b64: B64.encode(a) });
    }
    if let Some(b) = banner {
        send(AccReq::SetProfileImage { kind: "banner".into(), b64: B64.encode(b) });
    }
    if let Some(f) = frame {
        send(AccReq::SetProfileImage { kind: "frame".into(), b64: B64.encode(f) });
    }
    if let Some(me) = my_name() {
        if let Some(m) = PROFILES.lock().unwrap().as_mut() {
            m.remove(&me.to_lowercase());
        }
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
    spectator: bool,
    /// Hash Argon2id de la contraseña (None = sin contraseña).
    password: Option<String>,
}

/// Un invitado admitido (mientras dure la partida).
#[derive(Clone, Debug)]
pub struct Guest {
    /// Número de esta admisión: al acabar una conexión solo se olvida la suya, no la de otra
    /// posterior del mismo PC.
    pub admission: u64,
    /// ID de su PC, demostrado con su firma (lo único de lo que fiarse).
    pub device_id: String,
    /// El nombre que dice tener (ver `friend_name`).
    pub user: String,
    pub device: String,
    /// Cuántos PCs tiene su cuenta (para enseñar «usuario» o «usuario-PC»).
    pub pcs: usize,
    /// Entró por invitación (ya aprobado por quien invitó).
    pub invited: bool,
    /// Entra como espectador (solo ve).
    pub spectator: bool,
}

static INVITES: Mutex<Option<HashMap<String, (String, Instant, bool)>>> = Mutex::new(None);
static CODES: Mutex<Option<HashMap<String, CodeRule>>> = Mutex::new(None);
static GUESTS: Mutex<Option<HashMap<String, Guest>>> = Mutex::new(None);

fn random_code(n: usize) -> String {
    (0..n).map(|_| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[rand::random_range(0..32)] as char).collect()
}

/// (PC2) Invitación de un uso (10 min) para `to`.
pub fn new_invite(to: &str, spectator: bool) -> String {
    let token = B64.encode(rand::random::<[u8; 18]>());
    let mut g = INVITES.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    m.retain(|_, (_, t, _)| t.elapsed() < Duration::from_secs(600));
    m.insert(token.clone(), (to.to_ascii_lowercase(), Instant::now(), spectator));
    token
}

/// (PC2) Código de partida: `ttl` minutos, `uses` personas, contraseña opcional. Se registra en el
/// servidor para que otros encuentren este PC con él.
pub fn new_code(ttl_min: u32, uses: u32, password: Option<&str>, join: &JoinInfo, spectator: bool) -> Result<String> {
    let code = random_code(6);
    let password = match password.filter(|p| !p.is_empty()) {
        Some(p) => Some(crate::auth::hash_password(p)?),
        None => None,
    };
    let ttl = Duration::from_secs(ttl_min.clamp(1, 24 * 60) as u64 * 60);
    CODES.lock().unwrap().get_or_insert_with(HashMap::new).insert(code.clone(), CodeRule { expires: Instant::now() + ttl, uses: uses.max(1), password, spectator });
    send(AccReq::RegisterCode { code: code.clone(), ttl_secs: ttl.as_secs() as u32, json: serde_json::to_string(join)? });
    Ok(code)
}

/// (PC2) Estado de un código: (segundos que le quedan, usos que le quedan). None = ya no vale.
pub fn code_state(code: &str) -> Option<(u64, u32)> {
    let g = CODES.lock().unwrap();
    let r = g.as_ref()?.get(code)?;
    let left = r.expires.saturating_duration_since(Instant::now()).as_secs();
    (left > 0 && r.uses > 0).then_some((left, r.uses))
}

/// (PC2) Anula todos los códigos (p. ej. al acabar la partida).
pub fn drop_codes() {
    let codes: Vec<String> = CODES.lock().unwrap().take().map(|m| m.into_keys().collect()).unwrap_or_default();
    for c in codes {
        send(AccReq::DropCode { code: c });
    }
}

/// (PC2) ¿Puede entrar este invitado? Gasta la invitación o un uso del código.
pub fn admit(noise_key: &str, device_id: &str, user: &str, device_label: &str, pcs: usize, invite: Option<&str>, code: Option<&str>, password: Option<&str>) -> Result<Guest, String> {
    let user: String = user.chars().filter(|c| !c.is_control()).take(40).collect();
    let device: String = device_label.chars().filter(|c| !c.is_control()).take(40).collect();
    let (invited, spectator) = if let Some(t) = invite {
        let mut g = INVITES.lock().unwrap();
        let m = g.get_or_insert_with(HashMap::new);
        match m.remove(t) {
            Some((to, at, spec)) if at.elapsed() < Duration::from_secs(600) => {
                if !to.is_empty() && to != user.to_ascii_lowercase() {
                    return Err("esa invitación es para otra persona".into());
                }
                (true, spec)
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
        (false, rule.spectator)
    } else {
        return Err("hace falta una invitación o un código".into());
    };
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let guest = Guest { admission: N.fetch_add(1, std::sync::atomic::Ordering::Relaxed), device_id: device_id.to_string(), user, device, pcs: pcs.clamp(1, 8), invited, spectator };
    GUESTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(noise_key.to_string(), guest.clone());
    Ok(guest)
}

impl Guest {
    /// El amigo al que pertenece este PC (por su ID firmado, no por el nombre que diga).
    pub fn friend_name(&self) -> Option<String> {
        friend_of(&info()?, &self.device_id)
    }

    /// Nombre para enseñar: el de su cuenta si es un amigo; si no, el que dice, con una marca
    /// cuando es el de un amigo o el mío.
    pub fn shown_user(&self) -> String {
        match info() {
            Some(i) => shown_guest(&i, &self.device_id, &self.user),
            None => self.user.clone(),
        }
    }
}

fn friend_of(i: &puente_proto::AccountInfo, device_id: &str) -> Option<String> {
    i.friends.iter().find(|f| f.devices.iter().any(|d| d.id == device_id)).map(|f| f.name.clone())
}

fn shown_guest(i: &puente_proto::AccountInfo, device_id: &str, says: &str) -> String {
    if let Some(n) = friend_of(i, device_id) {
        return n;
    }
    let says = says.trim();
    let l = says.to_lowercase();
    if i.friends.iter().any(|f| f.name.to_lowercase() == l) || i.name.as_ref().is_some_and(|n| n.to_lowercase() == l) {
        return format!("{says} (sin verificar)");
    }
    says.to_string()
}

#[cfg(test)]
mod tests_invitados {
    use super::*;

    #[test]
    fn el_nombre_sale_de_la_identidad() {
        let dev = |id: &str| puente_proto::DeviceInfo { id: id.into(), ..Default::default() };
        let i = puente_proto::AccountInfo {
            name: Some("yo".into()),
            friends: vec![puente_proto::FriendInfo { name: "ana".into(), devices: vec![dev("A1"), dev("A2")] }],
            ..Default::default()
        };
        assert_eq!(friend_of(&i, "A2").as_deref(), Some("ana"));
        assert_eq!(shown_guest(&i, "A2", "otra cosa"), "ana", "manda su identidad, no lo que diga");
        assert_eq!(friend_of(&i, "X9"), None, "decir «ana» no basta");
        assert_eq!(shown_guest(&i, "X9", "Ana "), "Ana (sin verificar)");
        assert_eq!(shown_guest(&i, "X9", "YO"), "YO (sin verificar)");
        assert_eq!(shown_guest(&i, "X9", "pepe"), "pepe");
    }
}

/// (PC2) Datos del invitado con esta clave (si lo es).
pub fn guest(noise_key: &str) -> Option<Guest> {
    GUESTS.lock().unwrap().as_ref()?.get(noise_key).cloned()
}

/// Ha terminado la conexión que entró con la admisión `admission`.
pub fn end_guest(noise_key: &str, admission: u64) {
    if let Some(m) = GUESTS.lock().unwrap().as_mut()
        && m.get(noise_key).is_some_and(|g| g.admission == admission)
    {
        m.remove(noise_key);
    }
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
        let t = new_invite("Marc", false);
        assert!(admit("k1", "ID", "ana", "PC", 1, Some(&t), None, None).is_err(), "para otra persona");
        let t = new_invite("marc", false);
        assert!(admit("k1", "ID", "Marc", "PC-MARC", 1, Some(&t), None, None).unwrap().invited);
        assert!(admit("k1", "ID", "Marc", "PC-MARC", 1, Some(&t), None, None).is_err(), "un solo uso");
        assert_eq!(guest("k1").unwrap().device, "PC-MARC");
        let id = crate::store::Identity::generate().unwrap();
        let j = JoinInfo::new(&id, "PC", "").unwrap();
        let c = new_code(10, 2, Some("secreta1"), &j, false).unwrap();
        assert!(admit("k2", "ID", "x", "y", 1, None, Some(&c), Some("mala")).is_err());
        assert!(admit("k2", "ID", "x", "y", 1, None, Some(&c.to_lowercase()), Some("secreta1")).is_ok());
        assert!(admit("k3", "ID", "x", "y", 1, None, Some(&c), Some("secreta1")).is_ok());
        assert!(admit("k4", "ID", "x", "y", 1, None, Some(&c), Some("secreta1")).is_err(), "sin usos");
        let c2 = new_code(10, 1, None, &j, true).unwrap();
        assert!(admit("k5", "ID", "x", "y", 1, None, Some(&c2), None).is_ok());
    }
}

// ---------------------------------------------------------------- cuenta: mis PCs

/// Uno de los PCs de mi cuenta, como lo ve este PC.
#[derive(Clone, Debug, Default)]
pub struct MyPc {
    pub id: String,
    pub label: String,
    pub online: bool,
    /// Datos para conectar (si está encendido y los publicó).
    pub join: Option<JoinInfo>,
    pub game: String,
    pub players: u64,
    pub macs: Vec<String>,
    /// Está en una sesión propia (su dueño juega delante): se entra como un jugador más.
    pub local: bool,
    /// Está conectado a otra sesión (jugando en otro PC): no se puede entrar.
    pub away: bool,
    /// Está preparado para encenderlo a distancia.
    pub wake: bool,
    /// Encendido pero con Puente cerrado: lo atiende el servicio y Puente se abre al conectar.
    pub closed: bool,
    /// Lo que publica de su equipo: GPU, CPU, pantalla y encendido desde (Unix).
    pub gpu: String,
    pub cpu: String,
    pub res: String,
    pub boot: Option<u64>,
    /// Su IP local (para saber si está en mi red) y lo que tarda en llegar al servidor.
    pub lan: String,
    pub srv: Option<u32>,
}

/// ¿Hay cuenta cargada, con su nombre? (se pregunta muchas veces por fotograma)
pub fn has_name() -> bool {
    with(|s| s.info.as_ref().is_some_and(|i| i.name.is_some()))
}

static MY_PCS: Mutex<Option<(Instant, Vec<MyPc>)>> = Mutex::new(None);

/// Mis PCs (menos este). Las pantallas lo piden en cada fotograma, y calcularlo lee el disco y
/// comprueba firmas: se guarda hasta que el servidor mande algo nuevo (1 s como mucho).
pub fn my_pcs() -> Vec<MyPc> {
    if let Some((t, v)) = MY_PCS.lock().unwrap().as_ref()
        && t.elapsed() < Duration::from_secs(1)
    {
        return v.clone();
    }
    let v = my_pcs_now();
    *MY_PCS.lock().unwrap() = Some((Instant::now(), v.clone()));
    v
}

fn my_pcs_now() -> Vec<MyPc> {
    let me = my_device_id();
    let Some(info) = info() else { return Vec::new() };
    let macs = known_macs();
    info.devices
        .iter()
        .filter(|d| Some(&d.id) != me.as_ref())
        .map(|d| {
            let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
            let join = v["join"].as_str().and_then(|j| serde_json::from_str::<JoinInfo>(j).ok()).filter(|j| j.host == d.id && j.verify().is_ok());
            MyPc {
                id: d.id.clone(),
                label: d.label.clone(),
                online: d.online,
                join,
                game: v["game"].as_str().unwrap_or("").to_string(),
                players: v["players"].as_u64().unwrap_or(0),
                macs: macs.get(&d.id).cloned().unwrap_or_default(),
                local: v["local"].as_bool().unwrap_or(false),
                away: v["away"].as_bool().unwrap_or(false),
                wake: d.wake,
                closed: v["cerrado"].as_bool().unwrap_or(false),
                gpu: v["hw"]["gpu"].as_str().unwrap_or("").to_string(),
                cpu: v["hw"]["cpu"].as_str().unwrap_or("").to_string(),
                res: v["hw"]["res"].as_str().unwrap_or("").to_string(),
                boot: v["hw"]["boot"].as_u64().filter(|b| *b > 0),
                lan: v["lan"].as_str().unwrap_or("").to_string(),
                srv: v["srv"].as_u64().map(|x| x as u32),
            }
        })
        .collect()
}

/// Nombre con el que se ve a alguien: «usuario» si tiene un solo PC, «usuario-PC» si tiene varios.
pub fn display(user: &str, device: &str, pcs: usize) -> String {
    if user.is_empty() {
        device.to_string()
    } else if pcs > 1 && !device.is_empty() {
        format!("{user}-{device}")
    } else {
        user.to_string()
    }
}

/// Cómo se llama este PC dentro de mi cuenta (o su nombre de Windows).
pub fn my_label() -> String {
    let me = my_device_id();
    info().and_then(|i| i.devices.iter().find(|d| Some(&d.id) == me.as_ref()).map(|d| d.label.clone())).unwrap_or_else(|| crate::profile::profile().name)
}

/// Número de PCs de mi cuenta.
pub fn my_pc_count() -> usize {
    info().map(|i| i.devices.len()).unwrap_or(1).max(1)
}

pub fn my_device_id() -> Option<String> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| crate::store::Store::open().ok().and_then(|s| s.identity().ok()).and_then(|i| i.host_id().ok())).clone()
}

/// ¿Es este PC (ID) uno de mi cuenta? (también sin conexión: copia guardada)
pub fn is_my_device(id: &str) -> bool {
    if let Some(i) = info() {
        if i.name.is_some() {
            return i.devices.iter().any(|d| d.id == id);
        }
    }
    saved_devices().0.iter().any(|d| d == id)
}

/// Nombre de mi cuenta y número de PCs (también sin conexión).
pub fn my_account() -> Option<(String, usize)> {
    if let Some(i) = info() {
        return i.name.clone().map(|n| (n, i.devices.len().max(1)));
    }
    let (devs, name) = saved_devices();
    name.map(|n| (n, devs.len().max(1)))
}

fn devices_file() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Ok(s) = crate::store::Store::open() {
        v.push(s.dir().join("cuenta.json"));
    }
    // copia para el agente del servicio (PC bloqueado), si existe la carpeta
    let sd = crate::store::service_dir();
    if sd.exists() && std::env::var_os("PUENTE_PRUEBA").is_none() {
        v.push(sd.join("cuenta.json"));
    }
    v
}

fn save_my_devices(info: &AccountInfo) {
    let ids: Vec<String> = info.devices.iter().map(|d| d.id.clone()).collect();
    let j = serde_json::json!({ "name": info.name, "devices": ids }).to_string();
    for p in devices_file() {
        let _ = std::fs::write(p, &j);
    }
}

fn saved_devices() -> (Vec<String>, Option<String>) {
    for p in devices_file() {
        if let Ok(d) = std::fs::read(&p) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&d) {
                let devs = v["devices"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                return (devs, v["name"].as_str().map(String::from));
            }
        }
    }
    (Vec::new(), None)
}

/// MACs conocidas de mis PCs (para encenderlos): las publica cada PC con su estado.
fn known_macs() -> HashMap<String, Vec<String>> {
    let path = crate::store::Store::open().map(|s| s.dir().join("macs.json")).ok();
    let mut m: HashMap<String, Vec<String>> = path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let mut changed = false;
    if let Some(i) = info() {
        for d in &i.devices {
            let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
            if let Some(a) = v["macs"].as_array() {
                let macs: Vec<String> = a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
                if !macs.is_empty() && m.get(&d.id) != Some(&macs) {
                    m.insert(d.id.clone(), macs);
                    changed = true;
                }
            }
        }
    }
    if changed {
        if let Some(p) = path {
            let _ = std::fs::write(p, serde_json::to_vec(&m).unwrap_or_default());
        }
    }
    m
}

/// Comprobar la contraseña de la cuenta (para abrir Puente): None = aún sin respuesta.
pub fn check_password(pw: &str) {
    with(|s| s.pw_check = None);
    send(AccReq::CheckPassword { password: pw.to_string() });
}

pub fn password_result() -> Option<bool> {
    with(|s| s.pw_check)
}

/// (PC2) Mis propios PCs que se conectan (por la cuenta, sin emparejar): clave Noise → (usuario, PC, nº de PCs) y su ID.
static OWNERS: Mutex<Option<HashMap<String, ((String, String, usize), String)>>> = Mutex::new(None);

pub fn admit_owner(noise_key: &str, device_id: &str, device_label: &str) -> Result<(String, String, usize), String> {
    if !is_my_device(device_id) {
        return Err("ese PC no es de la cuenta de este PC".into());
    }
    let (user, n) = my_account().ok_or("este PC no tiene cuenta")?;
    let label = info().and_then(|i| i.devices.iter().find(|d| d.id == device_id).map(|d| d.label.clone())).unwrap_or_else(|| device_label.to_string());
    let v = (user, label, n);
    OWNERS.lock().unwrap().get_or_insert_with(HashMap::new).insert(noise_key.to_string(), (v.clone(), device_id.to_string()));
    Ok(v)
}

pub fn owner(noise_key: &str) -> Option<(String, String, usize)> {
    let (v, id) = OWNERS.lock().unwrap().as_ref()?.get(noise_key).cloned()?;
    // (se mira cada vez: el PC puede haber salido de la cuenta)
    is_my_device(&id).then_some(v)
}

/// Vídeos de demostración en Linux (PUENTE_VIDEO_CUENTA): un servidor de cuentas simulado en
/// memoria (crear la cuenta, contraseña, consultas) para grabar la primera vez sin tocar el de verdad.
pub fn simulated_server() {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let mut info = AccountInfo::default();
        set_online(true);
        on_resp(AccResp::Info { info: info.clone() });
        loop {
            for req in take_queue() {
                match req {
                    AccReq::Register { name, label, password } => {
                        std::thread::sleep(Duration::from_millis(700));
                        info.name = Some(name.to_lowercase());
                        info.has_password = !password.is_empty();
                        info.devices = vec![puente_proto::DeviceInfo { id: "pc-video".into(), label, online: true, status: String::new(), wake: false }];
                        on_resp(AccResp::Ok { what: "register".into() });
                    }
                    AccReq::Get => on_resp(AccResp::Info { info: info.clone() }),
                    AccReq::GetXp { user } => {
                        let json = serde_json::json!({ "user": user, "xp": 0, "level": 1, "from": 0, "to": 36, "badges": [], "hours": 0, "week_xp": 0, "rank": 1, "rank_name": "Cojo", "rank_from": 1, "rank_next": 5, "ranks": 9, "platforms": {} }).to_string();
                        on_resp(AccResp::Xp { user, json, news: vec![] });
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}
