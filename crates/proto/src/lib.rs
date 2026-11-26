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
pub const MAX_MSG_BYTES: usize = 64 * 1024;

/// Contexto de dominio que firma el host para registrarse (evita reutilizar firmas en otro sitio).
pub const HOST_AUTH_CONTEXT: &[u8] = b"puente-signal-host-auth-v1";

/// Subida de logs de diagnóstico (solo PCs autorizados en el servidor): se firma
/// `LOG_UPLOAD_CONTEXT || ts (texto) || "|" || nombre || "|" || cuerpo`.
pub const LOG_UPLOAD_CONTEXT: &[u8] = b"puente-log-upload-v1|";
/// Logs que se pueden subir.
pub const LOG_NAMES: &[&str] = &["puente.log", "puente-agente.log", "puente-servicio.log", "puente-servicio-instalar.log", "puente-diagnostico.log"];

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
