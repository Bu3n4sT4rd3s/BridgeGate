//! NAT traversal propio (estilo ICE simplificado) y transporte UDP del streaming.
//!
//! Candidatos de cada PC: direcciones locales (LAN e IPv6 global), dirección pública vista por el
//! servidor (srflx) y relay TURN. Ambos PCs se envían "sondas" autenticadas a todos los candidatos
//! del otro (esto también abre los NAT: hole punching). El cliente elige la mejor ruta que responde:
//! LAN > directa por internet > relay. El host contesta siempre por el mismo camino por el que le llega.
//!
//! Las sondas llevan un HMAC con una clave derivada del secreto de la sesión: nadie más puede
//! falsificarlas para desviar el tráfico.

use crate::turn::{TurnClient, canonical, to_sock_addr};
use anyhow::Result;
use hmac::{KeyInit, Mac};
use sha2::Sha256;
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr, UdpSocket},
    sync::{Mutex, RwLock},
    time::{Duration, Instant},
};
use tracing::{debug, info};

const PROBE: u8 = 0xC2; // no colisiona con STUN (00xxxxxx), ChannelData (01xxxxxx) ni 'P'
const PROBE_REQ: u8 = 1;
const PROBE_RESP: u8 = 2;
const PROBE_LEN: usize = 2 + 8 + 16;

/// Camino hacia el otro PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Path {
    Direct(SocketAddr),
    /// A través de NUESTRO relay TURN hacia esta dirección del otro PC.
    Relay(SocketAddr),
}

/// Una dirección para el registro: las públicas, sin el final (el registro se manda para pedir
/// ayuda, y lleva también las de los amigos).
pub fn shown(a: &SocketAddr) -> String {
    let p = a.port();
    match crate::turn::canonical(*a).ip() {
        IpAddr::V4(v) if v.is_private() || v.is_loopback() || v.is_link_local() => format!("{v}:{p}"),
        IpAddr::V4(v) => {
            let o = v.octets();
            format!("{}.{}.{}.x:{p}", o[0], o[1], o[2])
        }
        IpAddr::V6(v) if v.is_loopback() => format!("[{v}]:{p}"),
        IpAddr::V6(v) => {
            let s = v.segments();
            format!("[{:x}:{:x}:{:x}:…]:{p}", s[0], s[1], s[2])
        }
    }
}

/// Candidatos para el registro (ver [`shown`]).
pub fn shown_all(list: &[Candidate]) -> String {
    list.iter().map(|c| format!("{} {}", c.encode().split(' ').next().unwrap_or(""), shown(&c.addr))).collect::<Vec<_>>().join(", ")
}

/// ¿Puede el relay mandar a esta dirección? Solo a públicas: coturn prohíbe las privadas y las de
/// operador o Tailscale (100.64/10), y por una sola prohibida rechaza la petición entera.
fn relay_ok(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v) if !v.is_private() && !v.is_loopback() && !v.is_link_local() && v.octets()[0] != 0 && !(v.octets()[0] == 100 && v.octets()[1] & 0xC0 == 64))
}

impl std::fmt::Display for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Path::Direct(a) => write!(f, "directa a {}", shown(a)),
            Path::Relay(a) => write!(f, "por el relay hacia {}", shown(a)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CandKind {
    Host,
    Srflx,
    Relay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub kind: CandKind,
    pub addr: SocketAddr,
}

impl Candidate {
    pub fn encode(&self) -> String {
        let k = match self.kind {
            CandKind::Host => "host",
            CandKind::Srflx => "srflx",
            CandKind::Relay => "relay",
        };
        format!("{k} {}", self.addr)
    }

    pub fn decode(s: &str) -> Option<Self> {
        let (k, a) = s.split_once(' ')?;
        let kind = match k {
            "host" => CandKind::Host,
            "srflx" => CandKind::Srflx,
            "relay" => CandKind::Relay,
            _ => return None,
        };
        Some(Self { kind, addr: a.parse().ok()? })
    }
}

pub struct Transport {
    pub sock: UdpSocket,
    turn: Option<Mutex<TurnClient>>,
    /// Mi IP pública según el servidor (STUN), si no hubo relay: así sigue habiendo ruta directa.
    mapped: Option<SocketAddr>,
    path: RwLock<Option<Path>>,
    probe_key: [u8; 32],
    probe_ok: Mutex<HashMap<[u8; 8], (Path, Instant)>>,
    last_maint: Mutex<Instant>,
    /// De dónde llegan de verdad las sondas (firmadas) del otro PC: si está detrás de otro router,
    /// no es ninguna de las direcciones que anuncia.
    seen: Mutex<Vec<SocketAddr>>,
    /// Relay forzado (para probar el respaldo aunque haya ruta directa).
    force_relay: bool,
    stun: Option<SocketAddr>,
}

fn bind_dual_stack() -> Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let make = || -> Result<UdpSocket> {
        let s = Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_only_v6(false)?;
        let _ = s.set_send_buffer_size(4 << 20);
        let _ = s.set_recv_buffer_size(4 << 20);
        s.bind(&SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, 0)).into())?;
        Ok(s.into())
    };
    match make() {
        Ok(s) => Ok(s),
        Err(_) => {
            // Sin IPv6 en el sistema: solo IPv4.
            let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
            let _ = s.set_send_buffer_size(4 << 20);
            let _ = s.set_recv_buffer_size(4 << 20);
            s.bind(&SocketAddr::from(([0, 0, 0, 0], 0)).into())?;
            Ok(s.into())
        }
    }
}

/// STUN Binding: mi dirección pública vista por `server` (coturn la contesta sin credenciales).
fn stun_binding(sock: &UdpSocket, server: SocketAddr, timeout: Duration) -> Result<SocketAddr> {
    use crate::stun::{ATTR_XOR_MAPPED_ADDRESS, BINDING, CLASS_REQUEST, Msg};
    let txid: [u8; 12] = rand::random();
    let old = sock.read_timeout()?;
    sock.set_read_timeout(Some(Duration::from_millis(200)))?;
    let deadline = Instant::now() + timeout;
    let mut buf = [0u8; 1500];
    let mut sent_at = Instant::now() - Duration::from_secs(1);
    let res = loop {
        if Instant::now() > deadline {
            break Err(anyhow::anyhow!("el servidor no contesta"));
        }
        if sent_at.elapsed() > Duration::from_millis(400) {
            sock.send_to(Msg::new(BINDING, CLASS_REQUEST, txid).bytes(), to_sock_addr(sock, server))?;
            sent_at = Instant::now();
        }
        let n = match sock.recv_from(&mut buf) {
            Ok((n, _)) => n,
            Err(_) => continue,
        };
        if let Some(p) = crate::stun::Parsed::parse(&buf[..n]).filter(|p| p.txid == txid) {
            if let Some(a) = p.xor_addr(ATTR_XOR_MAPPED_ADDRESS) {
                break Ok(canonical(a));
            }
        }
    };
    sock.set_read_timeout(old)?;
    res
}

/// Clave de las sondas, derivada del secreto de la sesión.
pub fn probe_key(stream_secret: &[u8; 32]) -> [u8; 32] {
    use sha2::Digest;
    let mut h = Sha256::new();
    h.update(b"puente-ice-probe-v1");
    h.update(stream_secret);
    h.finalize().into()
}

impl Transport {
    /// Abre el socket y, si hay credenciales, reserva el relay TURN.
    pub fn new(turn: Option<(SocketAddr, &str, &str)>, stream_secret: &[u8; 32], force_relay: bool) -> Result<Self> {
        let sock = bind_dual_stack()?;
        let turn_cfg = turn.map(|t| t.0);
        let turn = match turn {
            Some((server, user, pass)) => match TurnClient::allocate(&sock, server, user, pass, Duration::from_secs(4)) {
                Ok(t) => {
                    info!("relay TURN reservado: {} (IP pública {})", t.relayed, shown(&t.mapped));
                    Some(Mutex::new(t))
                }
                Err(e) => {
                    tracing::warn!("sin relay TURN: {e:#}");
                    None
                }
            },
            None => None,
        };
        // (sin relay —p. ej. el servidor TURN está lleno—: al menos la IP pública, para la ruta directa)
        let mapped = match (&turn, turn_cfg) {
            (None, Some(server)) => match stun_binding(&sock, server, Duration::from_secs(2)) {
                Ok(m) => {
                    info!("sin relay, pero la IP pública es {} (STUN): se intenta la ruta directa", shown(&m));
                    Some(m)
                }
                Err(e) => {
                    tracing::warn!("tampoco se sabe la IP pública (STUN): {e:#}");
                    None
                }
            },
            _ => None,
        };
        Ok(Self {
            sock,
            turn,
            mapped,
            path: RwLock::new(None),
            probe_key: probe_key(stream_secret),
            probe_ok: Mutex::new(HashMap::new()),
            seen: Mutex::new(Vec::new()),
            last_maint: Mutex::new(Instant::now()),
            force_relay,
            stun: turn_cfg,
        })
    }

    /// Enlace directo entre dos invitados (sin TURN: si solo hubiera ruta por el relay, no merece
    /// la pena). Con `stun`, también la IP pública.
    pub fn new_p2p(stun: Option<SocketAddr>, stream_secret: &[u8; 32]) -> Result<Self> {
        let sock = bind_dual_stack()?;
        let mapped = stun.and_then(|s| stun_binding(&sock, s, Duration::from_secs(2)).ok());
        Ok(Self {
            sock,
            turn: None,
            mapped,
            path: RwLock::new(None),
            probe_key: probe_key(stream_secret),
            probe_ok: Mutex::new(HashMap::new()),
            seen: Mutex::new(Vec::new()),
            last_maint: Mutex::new(Instant::now()),
            force_relay: false,
            stun,
        })
    }

    /// Servidor STUN/TURN que usa este enlace (para abrir otros con la misma ayuda).
    pub fn stun_server(&self) -> Option<SocketAddr> {
        self.stun
    }

    pub fn candidates(&self) -> Vec<Candidate> {
        let port = self.sock.local_addr().map(|a| a.port()).unwrap_or(0);
        let v6_sock = self.sock.local_addr().map(|a| a.is_ipv6()).unwrap_or(false);
        let mut out = Vec::new();
        // (Se anuncian siempre todos: `force_relay` solo limita las rutas que elige ESTE PC.)
        {
            for iface in if_addrs::get_if_addrs().unwrap_or_default() {
                let ip = iface.ip();
                if ip.is_loopback() {
                    continue;
                }
                let ok = match ip {
                    IpAddr::V4(v4) => !v4.is_link_local(),
                    // IPv6: solo globales/ULA (las fe80:: necesitan id de ámbito) y solo con socket v6.
                    IpAddr::V6(v6) => v6_sock && (v6.segments()[0] & 0xffc0) != 0xfe80,
                };
                if ok {
                    out.push(Candidate { kind: CandKind::Host, addr: SocketAddr::new(ip, port) });
                }
            }
        }
        if let Some(t) = &self.turn {
            let t = t.lock().unwrap();
            out.push(Candidate { kind: CandKind::Srflx, addr: t.mapped });
            out.push(Candidate { kind: CandKind::Relay, addr: t.relayed });
        } else if let Some(m) = self.mapped {
            out.push(Candidate { kind: CandKind::Srflx, addr: m });
        }
        out
    }

    pub fn path(&self) -> Option<Path> {
        *self.path.read().unwrap()
    }

    pub fn set_path(&self, p: Path) {
        let mut cur = self.path.write().unwrap();
        if *cur != Some(p) {
            info!("ruta hacia el otro PC: {p}");
            if let (Path::Relay(peer), Some(t)) = (p, &self.turn) {
                t.lock().unwrap().bind_channel(&self.sock, peer);
            }
            *cur = Some(p);
        }
    }

    pub fn send_on(&self, path: Path, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        match path {
            Path::Direct(a) => {
                let _ = self.sock.send_to(data, to_sock_addr(&self.sock, a));
            }
            Path::Relay(peer) => {
                if let Some(t) = &self.turn {
                    thread_local!(static OUT: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) });
                    OUT.with(|o| t.lock().unwrap().send(&self.sock, peer, data, &mut o.borrow_mut()));
                }
            }
        }
    }

    /// Envía por la ruta actual (si aún no hay ruta, se descarta).
    pub fn send(&self, data: &[u8]) {
        if let Some(p) = self.path() {
            self.send_on(p, data);
        }
    }

    /// Recibe el siguiente paquete de la aplicación. Atiende por dentro las sondas y el TURN.
    /// `Ok(None)` = nada antes del timeout.
    pub fn recv(&self, buf: &mut [u8], timeout: Duration) -> Result<Option<(usize, Path)>> {
        let deadline = Instant::now() + timeout;
        loop {
            self.maintain();
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.sock.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            let (n, from) = match self.sock.recv_from(buf) {
                Ok(x) => x,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue, // ICMP en Windows
                // Windows: paquete más grande que el búfer (10040) o aviso de la red (10052): se ignora.
                Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(10040 | 10052)) => continue,
                Err(e) => return Err(e.into()),
            };
            let from = canonical(from);
            let (len, path) = match &self.turn {
                Some(t) if from == t.lock().unwrap().server => {
                    let mut t = t.lock().unwrap();
                    let pkt = buf[..n].to_vec();
                    match t.handle(&self.sock, &pkt) {
                        Some((peer, data)) => {
                            let l = data.len();
                            buf[..l].copy_from_slice(data);
                            (l, Path::Relay(peer))
                        }
                        None => continue, // respuesta interna del TURN
                    }
                }
                _ => (n, Path::Direct(from)),
            };
            if len >= 1 && buf[0] == PROBE {
                self.on_probe(&buf[..len], path);
                continue;
            }
            return Ok(Some((len, path)));
        }
    }

    fn maintain(&self) {
        let mut last = self.last_maint.lock().unwrap();
        if last.elapsed() < Duration::from_secs(1) {
            return;
        }
        *last = Instant::now();
        if let Some(t) = &self.turn {
            t.lock().unwrap().maintain(&self.sock);
        }
    }

    fn mac(&self, kind: u8, nonce: &[u8; 8]) -> [u8; 16] {
        let mut m = hmac::Hmac::<Sha256>::new_from_slice(&self.probe_key).unwrap();
        m.update(&[kind]);
        m.update(nonce);
        m.finalize().into_bytes()[..16].try_into().unwrap()
    }

    fn probe_packet(&self, kind: u8, nonce: &[u8; 8]) -> [u8; PROBE_LEN] {
        let mut p = [0u8; PROBE_LEN];
        p[0] = PROBE;
        p[1] = kind;
        p[2..10].copy_from_slice(nonce);
        p[10..].copy_from_slice(&self.mac(kind, nonce));
        p
    }

    fn on_probe(&self, pkt: &[u8], path: Path) {
        if pkt.len() != PROBE_LEN {
            return;
        }
        let nonce: [u8; 8] = pkt[2..10].try_into().unwrap();
        if pkt[10..] != self.mac(pkt[1], &nonce) {
            return; // sonda falsa
        }
        match pkt[1] {
            PROBE_REQ => {
                self.send_on(path, &self.probe_packet(PROBE_RESP, &nonce));
                if let Path::Direct(a) = path {
                    let mut seen = self.seen.lock().unwrap();
                    if seen.len() < 8 && !seen.contains(&a) {
                        seen.push(a);
                    }
                }
            }
            PROBE_RESP => {
                // (con tope: fuera de la conexión nadie las recoge)
                let mut ok = self.probe_ok.lock().unwrap();
                if ok.len() < 1024 {
                    ok.insert(nonce, (path, Instant::now()));
                }
            }
            _ => {}
        }
    }

    /// Caminos posibles hacia los candidatos del otro PC, con su prioridad (mayor = mejor).
    fn pairs(&self, remote: &[Candidate]) -> Vec<(Path, u32)> {
        let v6_sock = self.sock.local_addr().map(|a| a.is_ipv6()).unwrap_or(false);
        let mut out = Vec::new();
        for c in remote {
            let a = c.addr;
            if !self.force_relay && (a.is_ipv4() || v6_sock) && c.kind != CandKind::Relay {
                let prio = match (c.kind, a.ip()) {
                    (CandKind::Host, IpAddr::V4(v4)) if v4.is_private() => 100, // misma red local
                    (CandKind::Host, IpAddr::V6(_)) => 90,                       // IPv6 directo (se salta el CGNAT)
                    (CandKind::Host, _) => 85,
                    _ => 80, // srflx: directo por internet (hole punching)
                };
                out.push((Path::Direct(a), prio));
            }
            if !self.force_relay && c.kind == CandKind::Relay {
                out.push((Path::Direct(a), 50)); // al relay del otro PC
            }
            // Nuestro relay → candidatos públicos del otro (no al relay del otro: coturn no lo permite).
            if self.turn.is_some() && a.is_ipv4() && c.kind != CandKind::Relay {
                if relay_ok(a.ip()) {
                    out.push((Path::Relay(a), 40));
                }
            }
        }
        out
    }

    /// Abre permisos TURN para los candidatos del otro PC.
    pub fn permit_remote(&self, remote: &[Candidate]) {
        if let Some(t) = &self.turn {
            // Solo IPs públicas: el relay nunca enviará a redes privadas ni a sí mismo (coturn lo
            // prohíbe, y un solo destino prohibido hace que rechace TODA la petición con 403).
            let mut t = t.lock().unwrap();
            let server_ip = t.server.ip();
            let ips: Vec<SocketAddr> = remote
                .iter()
                .filter(|c| c.kind != CandKind::Relay && c.addr.ip() != server_ip)
                .filter(|c| relay_ok(c.addr.ip()))
                .map(|c| c.addr)
                .collect();
            t.permit(&self.sock, &ips);
        }
    }

    /// Envía una ronda de sondas a todos los caminos (lo hacen ambos PCs: abre los NAT).
    pub fn punch(&self, remote: &[Candidate]) -> Vec<([u8; 8], Path, u32)> {
        let mut sent = Vec::new();
        for (path, prio) in self.pairs(remote) {
            let nonce: [u8; 8] = rand::random();
            self.send_on(path, &self.probe_packet(PROBE_REQ, &nonce));
            sent.push((nonce, path, prio));
        }
        sent
    }

    /// Cliente: sondea hasta encontrar la mejor ruta que funcione y la fija.
    pub fn connect(&self, remote: &[Candidate], timeout: Duration) -> Result<Path> {
        self.permit_remote(remote);
        let start = Instant::now();
        let mut tried: HashMap<[u8; 8], (Path, u32)> = HashMap::new();
        let mut best: Option<(Path, u32, Instant)> = None;
        let mut oks: Vec<Path> = Vec::new();
        let mut buf = vec![0u8; 2048];
        let mut last_round = Instant::now() - Duration::from_secs(1);
        while start.elapsed() < timeout {
            if last_round.elapsed() > Duration::from_millis(100) {
                for (n, p, prio) in self.punch(remote) {
                    tried.insert(n, (p, prio));
                }
                // (y a las direcciones desde las que nos sondea, si no son de las anunciadas)
                let seen = self.seen.lock().unwrap().clone();
                for a in seen.into_iter().filter(|a| !self.force_relay && !remote.iter().any(|c| c.addr == *a)) {
                    let nonce: [u8; 8] = rand::random();
                    self.send_on(Path::Direct(a), &self.probe_packet(PROBE_REQ, &nonce));
                    tried.insert(nonce, (Path::Direct(a), 82));
                }
                last_round = Instant::now();
            }
            let _ = self.recv(&mut buf, Duration::from_millis(20))?;
            for (nonce, (path, _)) in self.probe_ok.lock().unwrap().drain() {
                if let Some((_, prio)) = tried.get(&nonce) {
                    debug!("sonda OK: {path} (prioridad {prio})");
                    if !oks.contains(&path) {
                        oks.push(path);
                    }
                    if best.is_none_or(|(_, bp, _)| *prio > bp) {
                        best = Some((path, *prio, Instant::now()));
                    }
                }
            }
            if let Some((p, prio, at)) = best {
                // Con la mejor posible, ya; si no, se espera un poco por si responde otra mejor.
                let wait = if prio >= 100 { 0 } else if prio >= 80 { 300 } else { 1000 };
                if at.elapsed() >= Duration::from_millis(wait) {
                    let all: Vec<String> = oks.iter().map(|p| p.to_string()).collect();
                    info!("rutas que respondieron: {} (elegida: {p}, prioridad {prio})", all.join(" · "));
                    self.set_path(p);
                    return Ok(p);
                }
            }
        }
        anyhow::bail!("no se encontró ninguna ruta hacia el otro PC (ni directa ni por el relay)")
    }
}

impl Drop for Transport {
    /// Libera el relay en coturn al terminar (si no, caducaría solo a los 10 min).
    fn drop(&mut self) {
        if let Some(t) = &self.turn {
            t.lock().unwrap().release(&self.sock);
        }
    }
}

/// Direcciones que se aceptan del otro PC (de sobra para varias tarjetas de red).
const MAX_CANDIDATES: usize = 32;

/// Pequeña ayuda para el host: candidatos remotos en texto → estructura.
pub fn decode_all(list: &[String]) -> Vec<Candidate> {
    list.iter().take(MAX_CANDIDATES).filter_map(|s| Candidate::decode(s)).collect()
}

pub fn encode_all(list: &[Candidate]) -> Vec<String> {
    list.iter().map(|c| c.encode()).collect()
}

/// Dirección del TURN a partir de las URLs que da la señalización.
pub fn turn_server(urls: &[String]) -> Option<SocketAddr> {
    urls.iter()
        .find_map(|u| u.strip_prefix("turn:").map(|r| r.split('?').next().unwrap_or(r).to_string()))
        .and_then(|a| a.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direcciones_del_registro_y_del_relay() {
        let a = |s: &str| s.parse::<SocketAddr>().unwrap();
        assert_eq!(shown(&a("203.0.113.77:5000")), "203.0.113.x:5000");
        assert_eq!(shown(&a("192.168.1.20:47990")), "192.168.1.20:47990");
        assert!(!shown(&a("[2001:db8:1:2::9]:1")).contains("::9"));
        for (ip, ok) in [("203.0.113.7:1", true), ("100.64.0.5:1", false), ("100.128.0.1:1", true), ("10.0.0.1:1", false), ("0.0.0.0:1", false)] {
            assert_eq!(relay_ok(a(ip).ip()), ok, "{ip}");
        }
    }

    #[test]
    fn candidatos_texto() {
        let c = Candidate { kind: CandKind::Srflx, addr: "203.0.113.5:4000".parse().unwrap() };
        assert_eq!(Candidate::decode(&c.encode()), Some(c));
        let c6 = Candidate { kind: CandKind::Host, addr: "[2001:db8::2]:4000".parse().unwrap() };
        assert_eq!(Candidate::decode(&c6.encode()), Some(c6));
        assert_eq!(turn_server(&["stun:1.2.3.4:3478".into(), "turn:1.2.3.4:3478?transport=udp".into()]), Some("1.2.3.4:3478".parse().unwrap()));
    }

    #[test]
    fn dos_transportes_locales_se_encuentran() {
        let secret = [5u8; 32];
        let a = Transport::new(None, &secret, false).unwrap();
        let b = Transport::new(None, &secret, false).unwrap();
        let b_port = b.sock.local_addr().unwrap().port();
        let b_thread = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            // b atiende sondas dentro de recv y espera el primer paquete de la aplicación
            let (n, path) = b.recv(&mut buf, Duration::from_secs(5)).unwrap().expect("b no recibió nada");
            b.set_path(path);
            b.send(b"pong");
            buf[..n].to_vec()
        });
        let remote = [Candidate { kind: CandKind::Host, addr: SocketAddr::new("127.0.0.1".parse().unwrap(), b_port) }];
        let path = a.connect(&remote, Duration::from_secs(3)).unwrap();
        assert!(matches!(path, Path::Direct(_)));
        a.send(b"ping");
        assert_eq!(b_thread.join().unwrap(), b"ping");
        let mut buf = [0u8; 64];
        let (n, _) = a.recv(&mut buf, Duration::from_secs(2)).unwrap().unwrap();
        assert_eq!(&buf[..n], b"pong");
    }

    /// Pruebas del 25-12: el portátil estaba detrás de otro router. Él llegaba al otro invitado, pero
    /// el otro no a él: ninguna de sus direcciones anunciadas servía.
    #[test]
    fn detras_de_otro_router_tambien_se_encuentran() {
        let secret = [6u8; 32];
        let a = Transport::new_p2p(None, &secret).unwrap();
        let b = Transport::new_p2p(None, &secret).unwrap();
        let at = |t: &Transport| SocketAddr::new("127.0.0.1".parse().unwrap(), t.sock.local_addr().unwrap().port());
        let to_b = [Candidate { kind: CandKind::Host, addr: at(&b) }];
        let bad = [Candidate { kind: CandKind::Host, addr: "127.0.0.1:9".parse().unwrap() }];
        let real_a = at(&a);
        let tb = std::thread::spawn(move || b.connect(&bad, Duration::from_secs(3)).unwrap());
        a.connect(&to_b, Duration::from_secs(3)).unwrap();
        // (a ya ha terminado, pero sigue contestando)
        let mut buf = [0u8; 64];
        let t0 = Instant::now();
        while !tb.is_finished() && t0.elapsed() < Duration::from_secs(4) {
            let _ = a.recv(&mut buf, Duration::from_millis(20));
        }
        assert_eq!(tb.join().unwrap(), Path::Direct(real_a));
    }

    #[test]
    fn sonda_falsa_no_cuenta() {
        let a = Transport::new(None, &[1u8; 32], false).unwrap();
        let otro = Transport::new(None, &[2u8; 32], false).unwrap();
        let nonce = [9u8; 8];
        let falsa = otro.probe_packet(PROBE_RESP, &nonce);
        a.on_probe(&falsa, Path::Direct("127.0.0.1:1".parse().unwrap()));
        assert!(a.probe_ok.lock().unwrap().is_empty());
        let buena = a.probe_packet(PROBE_RESP, &nonce);
        a.on_probe(&buena, Path::Direct("127.0.0.1:1".parse().unwrap()));
        assert_eq!(a.probe_ok.lock().unwrap().len(), 1);
    }
}
