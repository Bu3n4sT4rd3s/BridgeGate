//! Protocolo de señalización de Puente (peer ↔ servidor).
//!
//! El servidor solo enruta: los campos `data` de [`PeerMsg::Signal`] son opacos (candidatos ICE,
//! handshake Noise, emparejamiento SPAKE2…) y van cifrados extremo a extremo por los propios peers.
//! El servidor nunca ve contraseñas ni claves de sesión.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Versión del protocolo de señalización. Se sube al romper compatibilidad.
pub const SIGNAL_VERSION: u32 = 1;

/// Tamaño máximo de un mensaje WebSocket aceptado por el servidor.
pub const MAX_MSG_BYTES: usize = 2 * 1024 * 1024;

/// Contexto de dominio que firma el host para registrarse (evita reutilizar firmas en otro sitio).
pub const HOST_AUTH_CONTEXT: &[u8] = b"puente-signal-host-auth-v1";

/// Subida de logs de diagnóstico (solo PCs autorizados en el servidor): se firma
/// `LOG_UPLOAD_CONTEXT || ts (texto) || "|" || nombre || "|" || cuerpo`.
pub const LOG_UPLOAD_CONTEXT: &[u8] = b"puente-log-upload-v1|";
/// Logs que se pueden subir.
pub const LOG_NAMES: &[&str] = &["puente.log", "puente-agente.log", "puente-servicio.log", "puente-servicio-instalar.log", "puente-diagnostico.log", "puente-capturas-abrir.jpg", "puente-capturas-cerrar.jpg"];

pub fn log_upload_message(ts: u64, name: &str, body: &[u8]) -> Vec<u8> {
    let mut m = LOG_UPLOAD_CONTEXT.to_vec();
    m.extend_from_slice(format!("{ts}|{name}|").as_bytes());
    m.extend_from_slice(body);
    m
}

/// Mensajes que envía un peer (host o cliente) al servidor.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum PeerMsg {
    /// El host demuestra que posee su clave Ed25519: firma `HOST_AUTH_CONTEXT || nonce`.
    HostAuth { pubkey: String, sig: String },
    /// Un cliente pide hablar con un host por su ID.
    Connect { host_id: String },
    /// Datos opacos para el otro extremo de la sesión.
    Signal { session: u64, data: String },
    /// El host acepta la sesión → el servidor da credenciales TURN efímeras a ambos.
    Accept { session: u64 },
    /// El host rechaza la sesión.
    Reject { session: u64 },
    /// Cualquiera de los dos cierra la sesión de señalización.
    Close { session: u64 },
    Ping,
    /// Encender un host apagado (Wake-on-LAN): el servidor manda el paquete mágico a la última
    /// IP pública desde la que se registró ese host (el router debe reenviar el puerto UDP 9).
    Wake { host_id: String, macs: Vec<String> },
    /// Cuentas y amigos (solo tras HostAuth: el servidor sabe qué PC lo pide).
    Acc { req: AccReq },
}

/// Peticiones de cuentas, amigos, invitaciones y códigos.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AccReq {
    /// Crea una cuenta nueva (nombre y contraseña) con este PC a su cargo.
    Register {
        name: String,
        label: String,
        #[serde(default)]
        password: String,
    },
    /// Este PC (sin cuenta) pide pasar a estar a cargo de la cuenta `name` (la cuenta lo acepta
    /// desde uno de sus PCs).
    LinkRequest { name: String, label: String },
    /// (PC de la cuenta) acepta o rechaza la petición de un PC.
    LinkAnswer { device: String, ok: bool },
    /// Cambia la contraseña de la cuenta (desde un PC de la cuenta).
    ChangePassword { password: String },
    /// Comprueba la contraseña (para abrir Puente si el PC la pide).
    CheckPassword { password: String },
    /// Mi perfil público (JSON: frase, color, marco, juego favorito, estadísticas…). Lo ve cualquiera.
    SetProfile { json: String },
    /// Imagen del perfil público: `kind` = "avatar" o "banner"; base64 (vacío = quitarla).
    SetProfileImage { kind: String, b64: String },
    /// Perfil público de un usuario.
    GetProfile { user: String },
    /// Abrir un ticket de soporte (con el diagnóstico y el final del registro).
    TicketNew { category: String, text: String, #[serde(default)] diag: String },
    /// Responder en uno de mis tickets.
    TicketReply { id: String, text: String },
    TicketClose { id: String },
    /// Mis tickets.
    TicketList,
    /// Panel de soporte (solo la cuenta PUENTE_ADMIN del servidor): `action` = "list", "reply",
    /// "close", "reopen" o "claude" (marcarlo para que lo revise Claude; `text` = nota).
    TicketAdmin { action: String, #[serde(default)] id: String, #[serde(default)] text: String },
    /// Cambia el nombre de uno de mis PCs (None = este).
    Rename { device: String, label: String },
    /// Crea o cambia un grupo de amigos (nombre → miembros). Sin miembros, se borra.
    SetGroup { name: String, members: Vec<String> },
    /// Código de un solo uso para vincular otro PC a mi usuario.
    LinkCode,
    /// Vincula este PC al usuario del código.
    Link { code: String, label: String },
    /// Quita un PC de mi usuario (puede ser este).
    Unlink { device: String },
    /// Cambia el nombre con el que se ve este PC.
    Label { label: String },
    Get,
    /// Pide amistad (o acepta si el otro ya la pidió).
    FriendAdd { name: String },
    /// Quita la amistad o rechaza/cancela una petición.
    FriendRemove { name: String },
    Block { name: String },
    Unblock { name: String },
    /// Estado de este PC que ven los amigos (JSON libre: juego, partida…).
    Status { json: String },
    /// Invita a un amigo a una partida de este PC.
    Invite { to: String, token: String, json: String },
    /// Ajustes para otro PC de mi usuario (se le entregan aunque ahora esté apagado).
    PushConfig { device: String, json: String },
    /// Este PC ya aplicó los ajustes hasta `ts`.
    AckConfig { ts: u64 },
    /// Registra un código de partida de este PC (otros lo usan para encontrarlo).
    RegisterCode {
        code: String,
        ttl_secs: u32,
        /// Datos para conectar con este PC (firmados por él; el servidor solo los guarda).
        #[serde(default)]
        json: String,
    },
    DropCode { code: String },
    /// ¿De qué PC es este código?
    ResolveCode { code: String },
    /// (PC2) Lo que hace falta para encenderlo a distancia (JSON: macs, puerto del router, IPv6,
    /// si sus amigos pueden encenderlo…). El servidor lo guarda aunque luego se apague.
    WakeInfo { json: String },
    /// Encender uno de mis PCs o el de un amigo que lo permita (opcionalmente dentro de unos
    /// segundos: para la prueba de encendido, que primero apaga el PC).
    Wake {
        device: String,
        #[serde(default)]
        delay_secs: u32,
    },
    /// Un hecho que da XP (JSON de `xp::Event` en el servidor: partida, primera captura…).
    Xp { json: String },
    /// La XP, el nivel y las medallas de un usuario (vacío = yo).
    GetXp { user: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct DeviceInfo {
    pub id: String,
    pub label: String,
    pub online: bool,
    /// Estado publicado (JSON) si está encendido.
    #[serde(default)]
    pub status: String,
    /// Se puede pedir que se encienda (está preparado y, si es de un amigo, lo permite).
    #[serde(default)]
    pub wake: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct FriendInfo {
    pub name: String,
    pub devices: Vec<DeviceInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct AccountInfo {
    /// None = este PC aún no tiene usuario.
    pub name: Option<String>,
    pub devices: Vec<DeviceInfo>,
    pub friends: Vec<FriendInfo>,
    pub requests_in: Vec<String>,
    pub requests_out: Vec<String>,
    pub blocked: Vec<String>,
    /// PCs que piden pasar a estar a cargo de mi cuenta.
    #[serde(default)]
    pub link_requests: Vec<DeviceInfo>,
    /// (PC sin cuenta) a qué cuenta ha pedido vincularse.
    #[serde(default)]
    pub pending_link: Option<String>,
    /// La cuenta tiene contraseña.
    #[serde(default)]
    pub has_password: bool,
    /// Grupos de amigos: (nombre, usuarios).
    #[serde(default)]
    pub groups: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConfigItem {
    pub from_device: String,
    pub ts: u64,
    pub json: String,
}

/// Respuestas y avisos de cuentas.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AccResp {
    Ok { what: String },
    Err { what: String, msg: String },
    Info { info: AccountInfo },
    LinkCode { code: String },
    /// Ajustes pendientes para este PC (de otro PC de mi usuario).
    Config { item: ConfigItem },
    /// Invitación de un amigo: su PC (`host_id`), el token para entrar y datos de la partida.
    Invite { from: String, host_id: String, token: String, json: String },
    /// Algo cambió (amigos, peticiones, estados): conviene volver a pedir `Get`.
    Refresh,
    Code {
        code: String,
        host_id: Option<String>,
        #[serde(default)]
        json: String,
    },
    /// (a un PC encendido en la misma red que uno apagado) despiértalo desde dentro de la red.
    WakeRelay { macs: Vec<String> },
    /// (al PC que se acaba de conectar) te han encendido a distancia.
    Woken,
    /// Perfil público de un usuario (`json` vacío = no tiene).
    Profile { user: String, json: String },
    /// Una imagen de su perfil (va aparte: cabe en un mensaje).
    ProfileImage { user: String, kind: String, b64: String },
    /// Mis tickets de soporte (JSON: lista con sus mensajes).
    Tickets { json: String },
    /// (solo al admin) todos los tickets para el panel de soporte.
    TicketsAdmin { json: String },
    /// XP, nivel y medallas (`news`: «nivel:N» y «medalla:id:nivel» recién conseguidos).
    Xp { user: String, json: String, news: Vec<String> },
}

/// Mensajes que envía el servidor a un peer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum ServerMsg {
    /// Primer mensaje de toda conexión.
    Challenge { nonce: String, version: u32 },
    /// Host registrado correctamente.
    Registered { host_id: String },
    /// (al host) Un cliente quiere conectarse.
    Incoming { session: u64 },
    /// (al cliente) Petición entregada al host; esperando su respuesta.
    Waiting { session: u64 },
    /// Datos opacos del otro extremo.
    Signal { session: u64, data: String },
    /// Sesión aceptada: credenciales TURN válidas solo para esta sesión.
    Accepted { session: u64, turn: TurnCreds },
    /// Sesión cerrada (rechazo, timeout, desconexión…).
    Closed { session: u64, reason: CloseReason },
    Error { code: ErrorCode },
    Pong,
    Acc { resp: AccResp },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TurnCreds {
    pub urls: Vec<String>,
    pub username: String,
    pub password: String,
    pub ttl_secs: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    Rejected,
    Timeout,
    PeerGone,
    Closed,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadMessage,
    BadAuth,
    HostOffline,
    HostBusy,
    RateLimited,
    UnknownSession,
    NotAllowed,
}

/// ID público del host: 16 caracteres base32 de SHA-256(clave pública Ed25519),
/// agrupados como `XXXX-XXXX-XXXX-XXXX`. 80 bits: imposible de adivinar o de colisionar a propósito.
pub fn host_id_from_pubkey(pubkey: &[u8; 32]) -> String {
    let digest = Sha256::digest(pubkey);
    let b32 = data_encoding::BASE32_NOPAD.encode(&digest[..10]);
    b32.as_bytes()
        .chunks(4)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("-")
}

/// Normaliza un ID escrito por el usuario (minúsculas, espacios, sin guiones…).
pub fn normalize_host_id(input: &str) -> Option<String> {
    let clean: String = input
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if clean.len() != 16 || data_encoding::BASE32_NOPAD.decode(clean.as_bytes()).is_err() {
        return None;
    }
    Some(
        clean
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("-"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_id_format() {
        let id = host_id_from_pubkey(&[7u8; 32]);
        assert_eq!(id.len(), 19);
        assert_eq!(normalize_host_id(&id.to_lowercase().replace('-', " ")), Some(id));
        assert_eq!(normalize_host_id("short"), None);
    }

    #[test]
    fn json_roundtrip() {
        let m = PeerMsg::Signal { session: 3, data: "abc".into() };
        let s = serde_json::to_string(&m).unwrap();
        assert_eq!(s, r#"{"t":"signal","session":3,"data":"abc"}"#);
        assert_eq!(serde_json::from_str::<PeerMsg>(&s).unwrap(), m);
    }
}
