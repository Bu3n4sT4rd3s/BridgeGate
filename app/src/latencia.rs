//! Ping a mis PCs para Conectar: eco UDP en la red local y, por internet, una estimación con lo
//! que tarda cada PC en llegar al servidor. También la IP local (para saber si un PC está en mi
//! misma red).

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Puerto del eco (UDP). El cortafuegos ya deja pasar UDP al programa.
pub const ECHO_PORT: u16 = 47992;
const MAGIC: &[u8] = b"PUENTE-PING";

/// Responde a los pings de mis otros PCs (si ya hay otro proceso respondiendo, no hace nada).
pub fn start_echo() {
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", ECHO_PORT)) else { return };
    let _ = std::thread::Builder::new().name("eco-ping".into()).spawn(move || {
        let mut buf = [0u8; 64];
        while let Ok((n, from)) = sock.recv_from(&mut buf) {
            // (nunca a otro eco: se contestarían el uno al otro sin parar)
            if from.port() != ECHO_PORT && n >= MAGIC.len() && buf.starts_with(MAGIC) {
                let _ = sock.send_to(&buf[..n], from);
            }
        }
    });
}

/// IP local de este PC en la red (sin mandar nada: solo elige la interfaz de salida).
pub fn local_ip() -> Option<String> {
    static C: Mutex<Option<(Option<String>, Instant)>> = Mutex::new(None);
    let mut g = C.lock().unwrap();
    if let Some((v, t)) = g.as_ref().filter(|(_, t)| t.elapsed() < Duration::from_secs(10)) {
        let _ = t;
        return v.clone();
    }
    let v = local_ip_now();
    *g = Some((v.clone(), Instant::now()));
    v
}

fn local_ip_now() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:53").ok()?;
    match s.local_addr().ok()? {
        SocketAddr::V4(a) if !a.ip().is_unspecified() && !a.ip().is_loopback() => Some(a.ip().to_string()),
        _ => None,
    }
}

/// ¿Dos IPs en la misma red local? (/24, lo normal en casa)
pub fn same_lan(a: &str, b: &str) -> bool {
    let pre = |s: &str| s.rsplit_once('.').map(|(p, _)| p.to_string());
    !a.is_empty() && pre(a).is_some() && pre(a) == pre(b)
}

static SRV: Mutex<Option<(Option<u32>, Instant)>> = Mutex::new(None);

/// Lo que tarda este PC en llegar al servidor (ms, redondeado a 5; se mide cada minuto).
pub fn server_rtt() -> Option<u32> {
    let mut g = SRV.lock().unwrap();
    let stale = g.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(60));
    if stale {
        let prev = g.as_ref().and_then(|x| x.0);
        *g = Some((prev, Instant::now()));
        std::thread::spawn(|| {
            let ms = crate::signal_client::SIGNAL_ADDR.parse::<SocketAddr>().ok().and_then(|a| {
                let t = Instant::now();
                TcpStream::connect_timeout(&a, Duration::from_secs(2)).ok().map(|_| t.elapsed().as_millis() as u32)
            });
            let ms = ms.map(|m| (m + 2) / 5 * 5);
            let mut g = SRV.lock().unwrap();
            let keep = g.as_ref().and_then(|x| x.0);
            *g = Some((ms.or(keep), Instant::now()));
        });
    }
    g.as_ref().and_then(|x| x.0)
}

static LAN: Mutex<Option<HashMap<String, (Option<u32>, Instant)>>> = Mutex::new(None);

/// Ping por la red local a uno de mis PCs (la medida llega en segundo plano; cada 5 s).
pub fn lan_ping(id: &str, ip: &str) -> Option<u32> {
    let mut g = LAN.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    let cur = m.get(id).cloned();
    if cur.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(5)) {
        m.insert(id.to_string(), (cur.as_ref().and_then(|c| c.0), Instant::now()));
        let (id, ip) = (id.to_string(), ip.to_string());
        std::thread::spawn(move || {
            let r = (|| {
                let s = UdpSocket::bind("0.0.0.0:0").ok()?;
                s.set_read_timeout(Some(Duration::from_millis(800))).ok()?;
                let mut best: Option<u32> = None;
                for k in 0..3u8 {
                    let mut msg = MAGIC.to_vec();
                    msg.push(k);
                    let t = Instant::now();
                    s.send_to(&msg, (ip.as_str(), ECHO_PORT)).ok()?;
                    let mut buf = [0u8; 64];
                    while let Ok((n, _)) = s.recv_from(&mut buf) {
                        if buf[..n] == msg[..] {
                            let ms = (t.elapsed().as_micros() as u32).div_ceil(1000).max(1);
                            best = Some(best.map_or(ms, |b| b.min(ms)));
                            break;
                        }
                    }
                }
                best
            })();
            let mut g = LAN.lock().unwrap();
            if let Some(m) = g.as_mut() {
                m.insert(id, (r, Instant::now()));
            }
        });
    }
    cur.and_then(|c| c.0)
}

/// «4 h 12 min» desde un instante (segundos Unix).
pub fn since(ts: u64) -> String {
    let s = crate::store::now_secs().saturating_sub(ts);
    match s {
        0..=59 => "<1 min".into(),
        60..=3599 => format!("{} min", s / 60),
        _ => format!("{} h {:02} min", s / 3600, s % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn echo_and_lan() {
        assert!(super::same_lan("192.168.1.20", "192.168.1.7"));
        assert!(!super::same_lan("192.168.1.20", "192.168.2.7"));
        assert!(!super::same_lan("", ""));
        super::start_echo();
        let mut ms = None;
        for _ in 0..40 {
            ms = super::lan_ping("yo", "127.0.0.1");
            if ms.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(ms.is_some_and(|m| m < 100), "eco local: {ms:?}");
    }
}
