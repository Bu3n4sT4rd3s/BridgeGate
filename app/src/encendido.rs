//! Encendido a distancia (lo que no depende de Windows):
//! - relevo: un PC encendido despierta a otro de su misma red (paquete mágico por difusión);
//! - lo que el PC2 publica para que el servidor pueda encenderlo;
//! - «me han encendido a distancia» y el apagado automático al acabar (solo si estaba apagado).

use std::time::{Duration, Instant};

/// Despierta PCs de esta red: difusión general y la de cada red de este PC, puertos 9 y 7.
pub fn relay(macs: &[String]) -> usize {
    let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else { return 0 };
    let _ = sock.set_broadcast(true);
    let mut dsts: Vec<std::net::Ipv4Addr> = vec![std::net::Ipv4Addr::BROADCAST];
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let if_addrs::IfAddr::V4(v) = i.addr {
                if let Some(b) = v.broadcast.filter(|_| !v.ip.is_loopback()) {
                    if !dsts.contains(&b) {
                        dsts.push(b);
                    }
                }
            }
        }
    }
    let mut sent = 0;
    for m in macs.iter().take(4) {
        let Some(p) = crate::library::magic_packet(m) else { continue };
        for d in &dsts {
            for port in [9u16, 7] {
                if sock.send_to(&p, (*d, port)).is_ok() {
                    sent += 1;
                }
            }
        }
    }
    tracing::info!("encendido: relevo para {} PC(s) de esta red ({sent} paquetes)", macs.len());
    sent
}

/// IPv6 públicas de este PC (el servidor también prueba por ahí: sin NAT de por medio).
pub fn public_ipv6() -> Vec<String> {
    let mut v = Vec::new();
    if let Ok(ifs) = if_addrs::get_if_addrs() {
        for i in ifs {
            if let std::net::IpAddr::V6(a) = i.ip() {
                // global unicast 2000::/3
                if a.segments()[0] & 0xE000 == 0x2000 {
                    v.push(a.to_string());
                }
            }
        }
    }
    v.truncate(4);
    v
}

/// Lo que el PC2 manda al servidor (AccReq::WakeInfo).
pub fn info_json(macs: &[String], port: u16, friends: bool) -> String {
    serde_json::json!({ "macs": macs, "port": port, "ipv6": public_ipv6(), "friends": friends }).to_string()
}

// ---- «me han encendido a distancia» (sirve entre el agente de la pantalla de bloqueo y el
// Puente del usuario: archivo en la carpeta común si existe)

fn flag_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("PUENTE_DIR") {
        return d.into();
    }
    #[cfg(windows)]
    {
        let common = std::env::var_os("ProgramData").map(std::path::PathBuf::from).unwrap_or_default().join("Puente").join("servicio");
        if common.join("activo").exists() {
            return common;
        }
    }
    crate::store::Store::open().map(|s| s.dir().to_path_buf()).unwrap_or_else(|_| ".".into())
}

/// El servidor dice que me ha encendido a distancia.
pub fn mark_woken() {
    let _ = std::fs::write(flag_dir().join("encendido-remoto"), crate::store::now_secs().to_string());
    tracing::info!("encendido: este PC se ha encendido a distancia (se apagará al acabar si nadie lo usa)");
}

/// ¿Se encendió a distancia? (en las últimas 12 h; si no, se borra la marca vieja)
pub fn woken() -> bool {
    let p = flag_dir().join("encendido-remoto");
    let t: u64 = std::fs::read_to_string(&p).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    let ok = t > 0 && crate::store::now_secs().saturating_sub(t) < 12 * 3600;
    if !ok && t > 0 {
        let _ = std::fs::remove_file(&p);
    }
    ok
}

pub fn clear_woken() {
    let _ = std::fs::remove_file(flag_dir().join("encendido-remoto"));
}

/// Prueba de encendido: el PC se apaga a propósito; al volver, sabremos si funcionó.
pub fn mark_test() {
    let _ = std::fs::write(flag_dir().join("prueba-encendido"), crate::store::now_secs().to_string());
}

/// Resultado de la prueba (si había una pendiente): Some(true) si se encendió a distancia.
pub fn take_test() -> Option<bool> {
    let p = flag_dir().join("prueba-encendido");
    let t: u64 = std::fs::read_to_string(&p).ok()?.trim().parse().ok()?;
    let _ = std::fs::remove_file(&p);
    if crate::store::now_secs().saturating_sub(t) > 3600 {
        return None;
    }
    Some(woken())
}

// ---- Apagado automático: solo si se encendió a distancia, al acabar (nadie conectado un rato).

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Off {
    Nothing,
    /// Avisar y apagar dentro de 60 s.
    ShutdownSoon,
    /// Alguien ha vuelto: cancelar el apagado avisado.
    Cancel,
}

pub struct AutoOff {
    pub since_boot: Instant,
    had_session: bool,
    empty_since: Option<Instant>,
    pending: bool,
}

/// Sin nadie tras la última sesión: 3 min. Si nunca llega nadie tras encenderlo: 15 min.
pub const EMPTY_AFTER_SESSION: Duration = Duration::from_secs(180);
pub const NOBODY_CAME: Duration = Duration::from_secs(900);

impl AutoOff {
    pub fn new(now: Instant) -> Self {
        Self { since_boot: now, had_session: false, empty_since: None, pending: false }
    }

    /// `remote` = hay alguien conectado desde otro PC; `local` = el dueño usa el PC (sesión local).
    pub fn tick(&mut self, now: Instant, remote: bool, local: bool) -> Off {
        if remote || local {
            self.had_session |= remote;
            self.empty_since = None;
            if self.pending {
                self.pending = false;
                return Off::Cancel;
            }
            return Off::Nothing;
        }
        let since = *self.empty_since.get_or_insert(now);
        let due = if self.had_session { now.duration_since(since) >= EMPTY_AFTER_SESSION } else { now.duration_since(self.since_boot) >= NOBODY_CAME };
        if due && !self.pending {
            self.pending = true;
            return Off::ShutdownSoon;
        }
        Off::Nothing
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apagado_automatico() {
        let t0 = Instant::now();
        let s = |x: u64| t0 + Duration::from_secs(x);
        let mut a = AutoOff::new(t0);
        // nadie llega en 15 min → se apaga
        assert_eq!(a.tick(s(60), false, false), Off::Nothing);
        assert_eq!(a.tick(s(901), false, false), Off::ShutdownSoon);
        assert_eq!(a.tick(s(905), false, false), Off::Nothing, "una sola vez");
        // alguien entra durante el aviso → se cancela
        assert_eq!(a.tick(s(910), true, false), Off::Cancel);
        // juega y se va: a los 3 min sin nadie
        assert_eq!(a.tick(s(1000), false, false), Off::Nothing);
        assert_eq!(a.tick(s(1179), false, false), Off::Nothing);
        assert_eq!(a.tick(s(1181), false, false), Off::ShutdownSoon);
        // el dueño se pone a usarlo (sesión local) → no se apaga
        let mut b = AutoOff::new(t0);
        assert_eq!(b.tick(s(10), false, true), Off::Nothing);
        assert_eq!(b.tick(s(2000), false, true), Off::Nothing);
        let j = info_json(&["AA-BB-CC-DD-EE-FF".into()], 40123, true);
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!((v["port"].as_u64(), v["friends"].as_bool()), (Some(40123), Some(true)));
    }
}
