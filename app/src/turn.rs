//! Cliente TURN (RFC 5766) sobre un UdpSocket compartido: reserva un relay en coturn, abre
//! permisos para los peers, enlaza canales y mantiene todo vivo. El contenido que pasa por aquí ya
//! va cifrado de extremo a extremo: coturn solo ve bytes opacos.

use crate::stun::{self, Msg, Parsed};
use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
use tracing::{debug, warn};

const ALLOC_REFRESH: Duration = Duration::from_secs(300); // la reserva dura 600 s
/// Con la ruta directa en uso, al servidor solo se le habla cada varios minutos, y muchos routers olvidan antes
/// el puerto: el siguiente paquete sale por otro y la reserva (la ruta de repuesto) deja de valer.
const KEEP: Duration = Duration::from_secs(20);
const PERM_REFRESH: Duration = Duration::from_secs(240); // los permisos duran 300 s
const CHANNEL_REFRESH: Duration = Duration::from_secs(480); // los canales duran 600 s

#[derive(Clone)]
enum Pending {
    Refresh(u32),
    Permission(Vec<SocketAddr>),
    Channel(u16, SocketAddr),
}

struct Waiting {
    what: Pending,
    msg: Vec<u8>,
    at: Instant,
    tries: u32,
}

/// Sin respuesta en este tiempo, la petición se repite (es UDP: con una sola perdida, el servidor
/// dejaba de pasar los paquetes y la partida se cortaba).
const RETRY: Duration = Duration::from_secs(1);
const MAX_TRIES: u32 = 8;

pub struct TurnClient {
    pub server: SocketAddr,
    pub relayed: SocketAddr,
    pub mapped: SocketAddr,
    user: String,
    realm: String,
    nonce: String,
    key: [u8; 16],
    channels: HashMap<SocketAddr, (u16, bool, Instant)>, // peer → (canal, confirmado, último refresco)
    by_channel: HashMap<u16, SocketAddr>,
    next_channel: u16,
    permissions: HashMap<IpAddr, Instant>,
    /// Peticiones sin respuesta: qué se pidió, el mensaje tal cual, cuándo salió y cuántas veces.
    pending: HashMap<[u8; 12], Waiting>,
    last_alloc_refresh: Instant,
    last_keep: Instant,
    /// El servidor ya no conoce la reserva (437): no se sigue pidiendo nada.
    gone: bool,
}

fn txid() -> [u8; 12] {
    rand::random()
}

/// Convierte una dirección al formato del socket (doble pila: IPv4 → IPv4 mapeada en IPv6).
pub fn to_sock_addr(sock: &UdpSocket, a: SocketAddr) -> SocketAddr {
    match (sock.local_addr().map(|l| l.is_ipv6()).unwrap_or(false), a) {
        (true, SocketAddr::V4(v4)) => SocketAddr::new(IpAddr::V6(v4.ip().to_ipv6_mapped()), v4.port()),
        _ => a,
    }
}

/// Normaliza una dirección recibida (IPv4 mapeada → IPv4) para compararla.
pub fn canonical(a: SocketAddr) -> SocketAddr {
    match a {
        SocketAddr::V6(v6) => match v6.ip().to_ipv4_mapped() {
            Some(v4) => SocketAddr::new(IpAddr::V4(v4), v6.port()),
            None => a,
        },
        _ => a,
    }
}

impl TurnClient {
    /// Reserva un relay. Bloquea hasta `timeout` y descarta lo que no venga del servidor.
    pub fn allocate(sock: &UdpSocket, server: SocketAddr, user: &str, pass: &str, timeout: Duration) -> Result<Self> {
        let deadline = Instant::now() + timeout;
        let mut realm = String::new();
        let mut nonce = String::new();
        let mut key = [0u8; 16];
        let mut buf = [0u8; 2048];
        let old_timeout = sock.read_timeout()?;
        sock.set_read_timeout(Some(Duration::from_millis(200)))?;
        // (el mismo identificador mientras no cambien las credenciales: si solo se perdió la
        // respuesta, el servidor la repite en vez de contestar que ya hay una reserva)
        let mut id = txid();
        let result = (|| {
            loop {
                if Instant::now() > deadline {
                    bail!("el servidor TURN no responde");
                }
                let mut m = Msg::new(stun::ALLOCATE, stun::CLASS_REQUEST, id);
                m.attr(stun::ATTR_REQUESTED_TRANSPORT, &[17, 0, 0, 0]);
                if !nonce.is_empty() {
                    m.attr(stun::ATTR_USERNAME, user.as_bytes())
                        .attr(stun::ATTR_REALM, realm.as_bytes())
                        .attr(stun::ATTR_NONCE, nonce.as_bytes())
                        .integrity(&key);
                }
                sock.send_to(m.bytes(), to_sock_addr(sock, server))?;
                let wait_until = Instant::now() + Duration::from_millis(400);
                while Instant::now() < wait_until {
                    let (n, from) = match sock.recv_from(&mut buf) {
                        Ok(x) => x,
                        Err(_) => continue,
                    };
                    if canonical(from) != server {
                        continue;
                    }
                    let Some(p) = Parsed::parse(&buf[..n]) else { continue };
                    if p.txid != id || p.method != stun::ALLOCATE {
                        continue;
                    }
                    if p.class == stun::CLASS_SUCCESS {
                        let relayed = p.xor_addr(stun::ATTR_XOR_RELAYED_ADDRESS).context("sin dirección de relay")?;
                        let mapped = p.xor_addr(stun::ATTR_XOR_MAPPED_ADDRESS).context("sin dirección pública")?;
                        return Ok(Self {
                            server,
                            relayed,
                            mapped,
                            user: user.to_string(),
                            realm: realm.clone(),
                            nonce: nonce.clone(),
                            key,
                            channels: HashMap::new(),
                            by_channel: HashMap::new(),
                            next_channel: 0x4000,
                            permissions: HashMap::new(),
                            pending: HashMap::new(),
                            last_alloc_refresh: Instant::now(),
                            last_keep: Instant::now(),
                            gone: false,
                        });
                    }
                    match p.error_code() {
                        Some(401) | Some(438) => {
                            realm = p.string(stun::ATTR_REALM).unwrap_or(realm.clone());
                            nonce = p.string(stun::ATTR_NONCE).context("sin nonce")?;
                            key = stun::long_term_key(user, &realm, pass);
                            id = txid();
                            break; // reintentar ya con credenciales
                        }
                        Some(c) => bail!("el servidor TURN rechazó la reserva (error {c})"),
                        None => bail!("respuesta TURN inválida"),
                    }
                }
            }
        })();
        sock.set_read_timeout(old_timeout)?;
        result
    }

    fn authed(&self, method: u16) -> ([u8; 12], Msg) {
        let id = txid();
        let mut m = Msg::new(method, stun::CLASS_REQUEST, id);
        m.attr(stun::ATTR_USERNAME, self.user.as_bytes())
            .attr(stun::ATTR_REALM, self.realm.as_bytes())
            .attr(stun::ATTR_NONCE, self.nonce.as_bytes());
        (id, m)
    }

    fn send_request(&mut self, sock: &UdpSocket, what: Pending) {
        let (id, mut m) = match &what {
            Pending::Refresh(lifetime) => {
                let (id, mut m) = self.authed(stun::REFRESH);
                m.attr(stun::ATTR_LIFETIME, &lifetime.to_be_bytes());
                (id, m)
            }
            Pending::Permission(peers) => {
                let (id, mut m) = self.authed(stun::CREATE_PERMISSION);
                for p in peers {
                    m.xor_addr(stun::ATTR_XOR_PEER_ADDRESS, *p);
                }
                (id, m)
            }
            Pending::Channel(ch, peer) => {
                let (id, mut m) = self.authed(stun::CHANNEL_BIND);
                m.attr(stun::ATTR_CHANNEL_NUMBER, &[(ch >> 8) as u8, *ch as u8, 0, 0]);
                m.xor_addr(stun::ATTR_XOR_PEER_ADDRESS, *peer);
                (id, m)
            }
        };
        m.integrity(&self.key);
        let _ = sock.send_to(m.bytes(), to_sock_addr(sock, self.server));
        if self.pending.len() >= 64 {
            self.pending.clear(); // respuestas que nunca llegaron
        }
        self.pending.insert(id, Waiting { what, msg: m.bytes().to_vec(), at: Instant::now(), tries: 1 });
    }

    /// Permite que estos peers nos envíen datos por el relay (y que nosotros les enviemos).
    pub fn permit(&mut self, sock: &UdpSocket, peers: &[SocketAddr]) {
        let peers: Vec<SocketAddr> = peers.iter().map(|p| canonical(*p)).filter(|p| p.is_ipv4() == self.relayed.is_ipv4()).collect();
        if peers.is_empty() {
            return;
        }
        for p in &peers {
            self.permissions.insert(p.ip(), Instant::now());
        }
        self.send_request(sock, Pending::Permission(peers));
    }

    /// Enlaza un canal con el peer (4 bytes de cabecera en vez de ~36 por paquete).
    pub fn bind_channel(&mut self, sock: &UdpSocket, peer: SocketAddr) {
        let peer = canonical(peer);
        if self.channels.contains_key(&peer) {
            return;
        }
        let ch = self.next_channel;
        self.next_channel += 1;
        self.channels.insert(peer, (ch, false, Instant::now()));
        self.by_channel.insert(ch, peer);
        self.send_request(sock, Pending::Channel(ch, peer));
    }

    /// Envía `data` al peer a través del relay.
    pub fn send(&self, sock: &UdpSocket, peer: SocketAddr, data: &[u8], out: &mut Vec<u8>) {
        let peer = canonical(peer);
        match self.channels.get(&peer) {
            Some((ch, true, _)) => stun::channel_data(*ch, data, out),
            _ => {
                let mut m = Msg::new(stun::SEND, stun::CLASS_INDICATION, txid());
                m.xor_addr(stun::ATTR_XOR_PEER_ADDRESS, peer).attr(stun::ATTR_DATA, data);
                out.clear();
                out.extend_from_slice(m.bytes());
            }
        }
        let _ = sock.send_to(out, to_sock_addr(sock, self.server));
    }

    /// Procesa un paquete llegado del servidor TURN. Devuelve los datos de un peer, si los hay.
    pub fn handle<'a>(&mut self, sock: &UdpSocket, pkt: &'a [u8]) -> Option<(SocketAddr, &'a [u8])> {
        if let Some((ch, data)) = stun::parse_channel_data(pkt) {
            return self.by_channel.get(&ch).map(|p| (*p, data));
        }
        let p = Parsed::parse(pkt)?;
        if p.method == stun::DATA && p.class == stun::CLASS_INDICATION {
            let peer = p.xor_addr(stun::ATTR_XOR_PEER_ADDRESS)?;
            return Some((peer, p.get(stun::ATTR_DATA)?));
        }
        let what = self.pending.remove(&p.txid)?.what;
        match p.class {
            stun::CLASS_SUCCESS => {
                if let Pending::Channel(_, peer) = what {
                    if let Some(c) = self.channels.get_mut(&peer) {
                        c.1 = true;
                        debug!("canal TURN {:#x} listo para {peer}", c.0);
                    }
                }
            }
            stun::CLASS_ERROR => match p.error_code() {
                Some(438) => {
                    // Nonce caducado: actualizar y repetir.
                    if let Some(n) = p.string(stun::ATTR_NONCE) {
                        self.nonce = n;
                        self.send_request(sock, what);
                    }
                }
                Some(437) => {
                    if !std::mem::replace(&mut self.gone, true) {
                        warn!("la ruta de repuesto por el servidor ya no vale (reserva perdida)");
                    }
                }
                code => warn!("petición TURN rechazada (error {code:?})"),
            },
            _ => {}
        }
        None
    }

    /// Mantener vivos reserva, permisos y canales. Llamar a menudo (es barato).
    pub fn maintain(&mut self, sock: &UdpSocket) {
        if self.gone {
            return;
        }
        let to = to_sock_addr(sock, self.server);
        self.pending.retain(|_, w| {
            if w.at.elapsed() < RETRY {
                return true;
            }
            (w.at, w.tries) = (Instant::now(), w.tries + 1);
            if w.tries > MAX_TRIES {
                return false;
            }
            let _ = sock.send_to(&w.msg, to);
            true
        });
        if self.last_keep.elapsed() > KEEP {
            self.last_keep = Instant::now();
            let m = Msg::new(stun::BINDING, stun::CLASS_REQUEST, txid());
            let _ = sock.send_to(m.bytes(), to_sock_addr(sock, self.server));
        }
        if self.last_alloc_refresh.elapsed() > ALLOC_REFRESH {
            self.last_alloc_refresh = Instant::now();
            self.send_request(sock, Pending::Refresh(600));
        }
        let stale: Vec<IpAddr> = self.permissions.iter().filter(|(_, t)| t.elapsed() > PERM_REFRESH).map(|(ip, _)| *ip).collect();
        if !stale.is_empty() {
            let peers: Vec<SocketAddr> = stale.iter().map(|ip| SocketAddr::new(*ip, 0)).collect();
            for ip in &stale {
                self.permissions.insert(*ip, Instant::now());
            }
            self.send_request(sock, Pending::Permission(peers));
        }
        let renew: Vec<(SocketAddr, u16)> =
            self.channels.iter().filter(|(_, c)| c.2.elapsed() > CHANNEL_REFRESH).map(|(p, c)| (*p, c.0)).collect();
        for (peer, ch) in renew {
            if let Some(c) = self.channels.get_mut(&peer) {
                c.2 = Instant::now();
            }
            self.send_request(sock, Pending::Channel(ch, peer));
        }
    }

    /// Libera la reserva (mejor esfuerzo).
    pub fn release(&mut self, sock: &UdpSocket) {
        self.send_request(sock, Pending::Refresh(0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una petición perdida se repite con el mismo identificador, y al contestarla se olvida.
    #[test]
    fn peticion_perdida_se_repite() {
        let srv = UdpSocket::bind("127.0.0.1:0").unwrap();
        srv.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let a = UdpSocket::bind("127.0.0.1:0").unwrap();
        let server = srv.local_addr().unwrap();
        let mut t = TurnClient {
            server,
            relayed: "203.0.113.1:5000".parse().unwrap(),
            mapped: a.local_addr().unwrap(),
            user: "u".into(),
            realm: "r".into(),
            nonce: "n".into(),
            key: [0; 16],
            channels: HashMap::new(),
            by_channel: HashMap::new(),
            next_channel: 0x4000,
            permissions: HashMap::new(),
            pending: HashMap::new(),
            last_alloc_refresh: Instant::now(),
            last_keep: Instant::now(),
            gone: false,
        };
        t.permit(&a, &["198.51.100.7:1000".parse().unwrap()]);
        let (mut b1, mut b2) = ([0u8; 512], [0u8; 512]);
        let (n1, _) = srv.recv_from(&mut b1).unwrap();
        t.maintain(&a); // (aún es pronto)
        std::thread::sleep(RETRY + Duration::from_millis(50));
        t.maintain(&a);
        let (n2, from) = srv.recv_from(&mut b2).unwrap();
        assert_eq!(b1[..n1], b2[..n2]);
        let id = Parsed::parse(&b2[..n2]).unwrap().txid;
        let ok = Msg::new(stun::CREATE_PERMISSION, stun::CLASS_SUCCESS, id);
        srv.send_to(ok.bytes(), from).unwrap();
        let mut b = [0u8; 512];
        let (n, _) = a.recv_from(&mut b).unwrap();
        assert!(t.handle(&a, &b[..n]).is_none() && t.pending.is_empty());
    }
    use base64::{Engine, engine::general_purpose::STANDARD as B64};
    use hmac::{KeyInit, Mac};

    /// Prueba contra el coturn real. Requiere PUENTE_TEST_TURN_SECRET (el TURN_SECRET del servidor)
    /// y, para la parte de datos, `allowed-peer-ip` con la IP del propio servidor (solo durante la prueba).
    #[test]
    #[ignore]
    fn coturn_real() {
        let secret = std::env::var("PUENTE_TEST_TURN_SECRET").expect("falta PUENTE_TEST_TURN_SECRET");
        let server: SocketAddr = "195.201.27.175:3478".parse().unwrap();
        let user = format!("{}:test", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 600);
        let mut mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(user.as_bytes());
        let pass = B64.encode(mac.finalize().into_bytes());

        let a = UdpSocket::bind("0.0.0.0:0").unwrap();
        let mut turn = TurnClient::allocate(&a, server, &user, &pass, Duration::from_secs(5)).unwrap();
        println!("relay {} público {}", turn.relayed, turn.mapped);
        assert_eq!(turn.relayed.ip(), server.ip());

        // credenciales malas → rechazo
        let bad = UdpSocket::bind("0.0.0.0:0").unwrap();
        assert!(TurnClient::allocate(&bad, server, &user, "mala", Duration::from_secs(3)).is_err());

        // peer B: socket normal; recibe por el relay de A
        let b = UdpSocket::bind("0.0.0.0:0").unwrap();
        b.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let b_addr = SocketAddr::new(server.ip(), b.local_addr().unwrap().port());
        turn.permit(&a, &[b_addr]);
        turn.bind_channel(&a, b_addr);
        a.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let mut buf = [0u8; 2048];
        let mut out = Vec::new();
        let mut got_b = false;
        let mut got_a = false;
        for _ in 0..30 {
            turn.send(&a, b_addr, b"hola-desde-A", &mut out);
            if let Ok((n, from)) = b.recv_from(&mut buf) {
                if &buf[..n] == b"hola-desde-A" {
                    assert_eq!(canonical(from), turn.relayed);
                    got_b = true;
                    b.send_to(b"hola-desde-B", turn.relayed).unwrap();
                }
            }
            if let Ok((n, from)) = a.recv_from(&mut buf) {
                if canonical(from) == server {
                    let pkt = buf[..n].to_vec();
                    if let Some((peer, data)) = turn.handle(&a, &pkt) {
                        assert_eq!(peer, b_addr);
                        if data == b"hola-desde-B" {
                            got_a = true;
                        }
                    }
                }
            }
            if got_a && got_b {
                break;
            }
        }
        assert!(got_b, "B no recibió nada por el relay");
        assert!(got_a, "A no recibió la respuesta de B");
        assert!(turn.channels.get(&b_addr).unwrap().1, "el canal no se confirmó");
        turn.release(&a);
    }
}
