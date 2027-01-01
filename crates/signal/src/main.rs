//! puente-signal: servidor de señalización de Puente.
//!
//! Qué hace: registra hosts (autenticados por firma Ed25519), une clientes con hosts, reenvía
//! mensajes OPACOS entre ellos y, cuando el host acepta, entrega credenciales TURN efímeras.
//! Qué NO hace: guardar cuentas, contraseñas o permisos; leer el contenido (va cifrado E2E).
//! No persiste nada en disco: todo el estado vive en memoria.

use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    extract::{
        ConnectInfo, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    response::IntoResponse,
    routing::get,
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use dashmap::DashMap;
use futures_util::{SinkExt, StreamExt};
use hmac::{KeyInit, Mac};
mod accounts;
mod cruzada;
mod tickets;
mod categorias;
mod plataformas;
mod xp;
use puente_proto::*;
use tokio::sync::mpsc;
use tracing::{info, warn};

type ConnId = u64;

// Límites anti-abuso.
const MAX_CONNS_PER_IP: u32 = 8;
const CONNECT_PER_MIN_PER_IP: usize = 10;
const AUTH_FAILS_PER_10MIN_PER_IP: usize = 5;
const MAX_PENDING_PER_HOST: usize = 4;
/// (de una misma red, menos: si no, una sola persona podía tener un PC siempre «ocupado»)
const MAX_PENDING_PER_IP: usize = 3;
/// Negociación de la conexión entre dos PCs. Va cifrada con Noise, que no admite mensajes de más de
/// 65 535 bytes: en base64, 87 380.
const MAX_SIGNAL_BYTES: usize = 88 * 1024;
/// Lo que puede haber esperando a salir, entre todas las conexiones (el servidor tiene 128 MB).
const MAX_QUEUED: usize = 24_000_000;
/// Lo que se espera a que un cliente lea lo que se le manda, o mande lo que dice que va a mandar.
const SLOW_CLIENT: Duration = Duration::from_secs(45);
const MAX_SIGNALS_PER_SESSION: u32 = 500;
const PENDING_TIMEOUT: Duration = Duration::from_secs(60);
const ACCEPTED_LIFETIME: Duration = Duration::from_secs(15 * 60);
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
const TURN_TTL: Duration = Duration::from_secs(6 * 3600);

struct Config {
    turn_secret: String,
    turn_urls: Vec<String>,
}

struct Conn {
    tx: mpsc::Sender<Out>,
}

/// Un mensaje en la cola de una conexión y lo que pesa (se descuenta al salir o al tirarlo).
type Out = (ServerMsg, Weight);

struct Weight(usize);

static QUEUED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for Weight {
    fn drop(&mut self) {
        QUEUED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// Listo para la cola, o nada si no cabe entre lo que ya espera (solo cuentan los mensajes grandes).
fn weigh(m: ServerMsg) -> Option<Out> {
    let n = match &m {
        ServerMsg::Signal { data, .. } => data.len(),
        ServerMsg::Acc { resp: AccResp::ProfileImage { b64, .. } } => b64.len(),
        ServerMsg::Acc { resp: AccResp::Xp { json, .. } | AccResp::Tickets { json } | AccResp::TicketsAdmin { json } } => json.len(),
        _ => 0,
    };
    let w = Weight(n);
    (QUEUED.fetch_add(n, Ordering::Relaxed) + n <= MAX_QUEUED || n == 0).then_some((m, w))
}

struct Session {
    /// Red desde la que se pidió.
    ip: IpAddr,
    host: ConnId,
    client: ConnId,
    host_id: String,
    accepted: bool,
    signals: u32,
}

#[derive(Default)]
struct IpStat {
    conns: u32,
    connects: VecDeque<Instant>,
    auth_fails: VecDeque<Instant>,
}

struct AppState {
    cfg: Config,
    next_conn: AtomicU64,
    conns: DashMap<ConnId, Conn>,
    hosts: DashMap<String, ConnId>,
    sessions: DashMap<u64, Session>,
    ips: DashMap<IpAddr, IpStat>,
    /// Última IP pública de cada host (solo en memoria, para encenderlo con Wake-on-LAN).
    host_ips: DashMap<String, IpAddr>,
    /// Peticiones de encendido por IP (anti-abuso).
    wakes: DashMap<IpAddr, VecDeque<Instant>>,
    /// PCs a los que se ha mandado encender (para decirles «te han encendido» al conectarse).
    woken: DashMap<String, Instant>,
    /// Usuarios y amigos (se guardan en PUENTE_DATA/cuentas.json).
    acc: std::sync::Mutex<accounts::Accounts>,
    /// Peticiones de cuentas por PC (anti-abuso).
    acc_rate: DashMap<String, VecDeque<Instant>>,
}

type Shared = Arc<AppState>;

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("falta la variable de entorno {name}"))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    rustls::crypto::ring::default_provider()
        .install_default()
        .expect("proveedor criptográfico");

    let public_ip = env("PUENTE_PUBLIC_IP");
    let bind: SocketAddr = std::env::var("PUENTE_BIND")
        .unwrap_or_else(|_| "0.0.0.0:8443".into())
        .parse()
        .expect("PUENTE_BIND inválido");
    let state: Shared = Arc::new(AppState {
        cfg: Config {
            turn_secret: env("TURN_SECRET"),
            turn_urls: vec![
                format!("stun:{public_ip}:3478"),
                format!("turn:{public_ip}:3478?transport=udp"),
                format!("turn:{public_ip}:3478?transport=tcp"),
            ],
        },
        next_conn: AtomicU64::new(1),
        conns: DashMap::new(),
        hosts: DashMap::new(),
        sessions: DashMap::new(),
        ips: DashMap::new(),
        host_ips: DashMap::new(),
        wakes: DashMap::new(),
        woken: DashMap::new(),
        acc: std::sync::Mutex::new(accounts::Accounts::load(std::env::var("PUENTE_DATA").ok().map(|d| std::path::PathBuf::from(d).join("cuentas.json")))),
        acc_rate: DashMap::new(),
    });
    // Guardar los usuarios (si cambiaron) y borrar los de la autoprueba antiguos.
    state.acc.lock().unwrap().cleanup_tests();
    {
        let st = state.clone();
        tokio::spawn(async move {
            let mut n = 0u64;
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                n += 1;
                let mut a = st.acc.lock().unwrap();
                if n % 360 == 0 {
                    a.cleanup_tests();
                    st.acc_rate.retain(|_, q| q.back().is_some_and(|t| t.elapsed() < Duration::from_secs(86_400)));
                }
                a.save();
            }
        });
    }

    // XP: sincronizar Steam/RetroAchievements cada 6 h (se mira cada 10 min, en otro hilo).
    {
        let st = state.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(600)).await;
                let st2 = st.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    let users: Vec<String> = st2.acc.lock().unwrap().store.accounts.keys().cloned().collect();
                    for u in users.iter().filter(|u| plataformas::due(u)) {
                        xp_sync(&st2, u);
                    }
                })
                .await;
            }
        });
    }

    // Limpieza periódica de contadores por IP sin actividad.
    {
        let st = state.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(300)).await;
                cruzada::sweep();
                st.wakes.retain(|_, q| q.back().is_some_and(|t| t.elapsed() < Duration::from_secs(60)));
                st.woken.retain(|_, t| t.elapsed() < Duration::from_secs(900));
                st.ips.retain(|_, s| {
                    prune(&mut s.connects, Duration::from_secs(60));
                    prune(&mut s.auth_fails, Duration::from_secs(600));
                    s.conns > 0 || !s.connects.is_empty() || !s.auth_fails.is_empty()
                });
            }
        });
    }

    let app = Router::new()
        .route("/v1/ws", get(ws_handler))
        .route("/v1/registro/{name}", axum::routing::post(log_upload))
        .route("/v1/cruzada", axum::routing::post(cruzada_req))
        .route("/health", get(|| async { "ok" }))
        .with_state(state);
    // Actualizaciones de Puente (paquetes firmados por GitHub; el servidor solo los sirve).
    let app = match std::env::var("PUENTE_UPDATES") {
        Ok(dir) => app.nest_service("/v1/actualizacion", tower_http::services::ServeDir::new(dir)),
        Err(_) => app,
    };

    let svc = app.into_make_service_with_connect_info::<SocketAddr>();
    info!("puente-signal v{} escuchando en {bind}", env!("CARGO_PKG_VERSION"));
    match (std::env::var("PUENTE_CERT"), std::env::var("PUENTE_KEY")) {
        (Ok(cert), Ok(key)) => {
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key)
                .await
                .expect("no se pudo cargar el certificado TLS");
            axum_server::bind_rustls(bind, tls).serve(svc).await.expect("servidor");
        }
        // Sin TLS solo se permite en loopback (tests locales).
        _ if bind.ip().is_loopback() => {
            warn!("SIN TLS: solo para pruebas locales");
            axum_server::bind(bind).serve(svc).await.expect("servidor");
        }
        _ => panic!("faltan PUENTE_CERT/PUENTE_KEY (sin TLS solo se permite en 127.0.0.1)"),
    }
}

/// Paquete mágico de Wake-on-LAN para una MAC ("AA-BB-CC-DD-EE-FF" o con ":").
fn magic_packet(mac: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = mac.split(['-', ':']).filter_map(|h| u8::from_str_radix(h, 16).ok()).collect();
    if bytes.len() != 6 {
        return None;
    }
    let mut p = vec![0xFF; 6];
    for _ in 0..16 {
        p.extend_from_slice(&bytes);
    }
    Some(p)
}

fn prune(q: &mut VecDeque<Instant>, window: Duration) {
    while q.front().is_some_and(|t| t.elapsed() > window) {
        q.pop_front();
    }
}

/// Una plaza de las que tiene cada red. Se devuelve al soltarla, también si la conexión se corta
/// antes de empezar (si no, esa red se quedaba sin plazas hasta reiniciar el servidor).
struct Seat(Shared, IpAddr);

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some(mut s) = self.0.ips.get_mut(&self.1) {
            s.conns = s.conns.saturating_sub(1);
        }
    }
}

/// Para los límites: en IPv6 cuenta la red (/64), que cada casa tiene millones de direcciones.
fn limit_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !(u64::MAX as u128)).into()),
        v4 => v4,
    }
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(st): State<Shared>,
) -> impl IntoResponse {
    let ip = canonical_ip(addr.ip());
    {
        let mut s = st.ips.entry(limit_ip(ip)).or_default();
        if s.conns >= MAX_CONNS_PER_IP {
            return axum::http::StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        s.conns += 1;
    }
    let seat = Seat(st.clone(), limit_ip(ip));
    ws.max_message_size(MAX_MSG_BYTES)
        .max_frame_size(MAX_MSG_BYTES)
        .on_upgrade(move |socket| async move {
            let _seat = seat;
            handle_socket(socket, ip, st).await
        })
}

fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map(IpAddr::V4).unwrap_or(ip),
        v4 => v4,
    }
}

async fn handle_socket(socket: WebSocket, ip: IpAddr, st: Shared) {
    let id = st.next_conn.fetch_add(1, Ordering::Relaxed);
    let (tx, mut rx) = mpsc::channel::<Out>(64);
    st.conns.insert(id, Conn { tx: tx.clone() });
    let (mut sink, mut stream) = socket.split();

    // Escritor: todo lo que va a este peer pasa por su canal.
    let mut writer = tokio::spawn(async move {
        while let Some((msg, _weight)) = rx.recv().await {
            let txt = serde_json::to_string(&msg).expect("serializar");
            // (quien no lee no se queda con la memoria del servidor)
            if !matches!(tokio::time::timeout(SLOW_CLIENT, sink.send(Message::Text(txt.into()))).await, Ok(Ok(()))) {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let nonce: [u8; 32] = rand::random();
    let _ = tx
        .send((ServerMsg::Challenge { nonce: B64.encode(nonce), version: SIGNAL_VERSION }, Weight(0)))
        .await;

    let mut my_host_id: Option<String> = None;
    loop {
        let msg = match tokio::time::timeout(IDLE_TIMEOUT, stream.next()).await {
            Ok(Some(Ok(m))) => m,
            _ => break, // timeout, error o cierre
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Close(_) => break,
            _ => continue, // ping/pong los gestiona axum; binarios no se usan
        };
        let Ok(pm) = serde_json::from_str::<PeerMsg>(&text) else {
            let _ = tx.send((ServerMsg::Error { code: ErrorCode::BadMessage }, Weight(0))).await;
            continue;
        };
        if !handle_msg(&st, id, ip, &nonce, &mut my_host_id, pm, &tx).await {
            break;
        }
    }

    disconnect(&st, id, my_host_id.as_deref());
    drop(tx); // con la conn fuera del mapa, este era el último emisor → el escritor vacía y cierra
    if tokio::time::timeout(Duration::from_secs(2), &mut writer).await.is_err() {
        writer.abort();
        warn!("conn {id}: el escritor no terminó a tiempo");
    }
}

/// Devuelve `false` si hay que cerrar la conexión.
async fn handle_msg(
    st: &Shared,
    id: ConnId,
    ip: IpAddr,
    nonce: &[u8; 32],
    my_host_id: &mut Option<String>,
    msg: PeerMsg,
    tx: &mpsc::Sender<Out>,
) -> bool {
    let reply = |m: ServerMsg| {
        let tx = tx.clone();
        async move {
            if let Some(m) = weigh(m) {
                let _ = tx.send(m).await;
            }
        }
    };
    // (para los límites; `ip` es la dirección exacta)
    let net = limit_ip(ip);
    match msg {
        PeerMsg::Ping => reply(ServerMsg::Pong).await,

        PeerMsg::Wake { host_id, macs } => {
            // como mucho 6 por minuto desde una IP, y solo para hosts que se han registrado
            let allowed = {
                let mut q = st.wakes.entry(net).or_default();
                prune(&mut q, Duration::from_secs(60));
                q.push_back(Instant::now());
                q.len() <= 6
            };
            let target = st.host_ips.get(&host_id).map(|x| *x);
            match (allowed, target) {
                (true, Some(dst)) => {
                    let packets: Vec<Vec<u8>> = macs.iter().take(4).filter_map(|m| magic_packet(m)).collect();
                    if !packets.is_empty() {
                        if let Ok(sock) = tokio::net::UdpSocket::bind(if dst.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).await {
                            for p in &packets {
                                for port in [9u16, 7] {
                                    let _ = sock.send_to(p, (dst, port)).await;
                                }
                            }
                        }
                        info!("encendido (WoL) pedido para {host_id}");
                    }
                    reply(ServerMsg::Pong).await;
                }
                (false, _) => reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await,
                (true, None) => reply(ServerMsg::Error { code: ErrorCode::HostOffline }).await,
            }
        }

        PeerMsg::HostAuth { pubkey, sig } => {
            if my_host_id.is_some() {
                reply(ServerMsg::Error { code: ErrorCode::NotAllowed }).await;
                return true;
            }
            {
                let mut s = st.ips.entry(net).or_default();
                prune(&mut s.auth_fails, Duration::from_secs(600));
                if s.auth_fails.len() >= AUTH_FAILS_PER_10MIN_PER_IP {
                    drop(s);
                    reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await;
                    return false;
                }
            }
            match verify_host(&pubkey, &sig, nonce) {
                Some(host_id) => {
                    st.host_ips.insert(host_id.clone(), ip);
                    // Si el mismo host se reconecta, la conexión nueva sustituye a la vieja.
                    if let Some(old) = st.hosts.insert(host_id.clone(), id) {
                        if old != id {
                            if let Some(c) = st.conns.get(&old) {
                                let _ = c.tx.try_send((ServerMsg::Error { code: ErrorCode::NotAllowed }, Weight(0)));
                            }
                        }
                    }
                    info!("host {host_id} registrado (conn {id})");
                    *my_host_id = Some(host_id.clone());
                    reply(ServerMsg::Registered { host_id: host_id.clone() }).await;
                    // ¿le hemos encendido a distancia hace poco? (apagará al acabar si nadie lo usa)
                    if st.woken.remove(&host_id).is_some_and(|(_, t)| t.elapsed() < Duration::from_secs(900)) {
                        info!("host {host_id}: encendido a distancia, ya conectado");
                        reply(ServerMsg::Acc { resp: AccResp::Woken }).await;
                    }
                    // ajustes pendientes de otro PC de su usuario; y sus amigos ven que está encendido
                    let (cfg, audience) = {
                        let a = st.acc.lock().unwrap();
                        (a.pending_config(&host_id), a.account_of(&host_id).map(|n| a.audience(n)).unwrap_or_default())
                    };
                    if let Some(item) = cfg {
                        reply(ServerMsg::Acc { resp: AccResp::Config { item } }).await;
                    }
                    notify(st, &audience, &host_id);
                }
                None => {
                    st.ips.entry(net).or_default().auth_fails.push_back(Instant::now());
                    warn!("firma de host inválida (conn {id})");
                    reply(ServerMsg::Error { code: ErrorCode::BadAuth }).await;
                    return false;
                }
            }
        }

        PeerMsg::Acc { req } => {
            let Some(me) = my_host_id.clone() else {
                reply(ServerMsg::Error { code: ErrorCode::NotAllowed }).await;
                return true;
            };
            // como mucho 120 peticiones por minuto y PC
            let ok = {
                let mut q = st.acc_rate.entry(me.clone()).or_default();
                prune(&mut q, Duration::from_secs(60));
                q.push_back(Instant::now());
                q.len() <= 120
            };
            if !ok {
                reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await;
                return true;
            }
            // cuentas nuevas: como mucho 5 al día por IP (cada clave de PC nueva podía crear una)
            // (los intentos que fallan —nombre cogido…— tienen su propio tope, mucho más alto)
            let mut reg_key = None;
            if let AccReq::Register { name, .. } = &req {
                let test = name.trim().to_ascii_lowercase().starts_with(accounts::TEST_PREFIX);
                let (key, max) = if test { (format!("regz:{net}"), 60) } else { (format!("reg:{net}"), 5) };
                if over(st, &key, Duration::from_secs(86_400), max) || over(st, &format!("regx:{net}"), Duration::from_secs(3600), 30) {
                    reply(ServerMsg::Acc { resp: AccResp::Err { what: "register".into(), msg: "se han creado demasiadas cuentas desde esta red hoy; prueba mañana".into() } }).await;
                    return true;
                }
                reg_key = Some(key);
            }
            let code = matches!(&req, AccReq::ResolveCode { .. });
            if code && over(st, &format!("code:{net}"), Duration::from_secs(600), 30) {
                reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await;
                return true;
            }
            if matches!(&req, AccReq::TicketNew { .. }) && over(st, &format!("tk:{net}"), Duration::from_secs(86_400), 10) {
                reply(ServerMsg::Acc { resp: AccResp::Err { what: "ticket".into(), msg: "se han abierto demasiados tickets desde esta red hoy".into() } }).await;
                return true;
            }
            for (to, resp) in handle_acc(st, &me, req) {
                match &resp {
                    AccResp::Ok { what } if what == "register" => {
                        if let Some(k) = &reg_key {
                            hit(st, k);
                        }
                    }
                    AccResp::Err { what, .. } if what == "register" => hit(st, &format!("regx:{net}")),
                    AccResp::Code { host_id: None, .. } if code => hit(st, &format!("code:{net}")),
                    AccResp::Ok { what } if what.starts_with("ticket:") => hit(st, &format!("tk:{net}")),
                    _ => {}
                }
                // (imágenes de perfil, hasta 1,4 MB cada una: de una en una, cuando ha salido lo anterior)
                if to.is_none() && matches!(resp, AccResp::ProfileImage { .. }) {
                    let t0 = Instant::now();
                    while tx.max_capacity() > tx.capacity() {
                        if t0.elapsed() > SLOW_CLIENT {
                            return false;
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
                match to {
                    None => reply(ServerMsg::Acc { resp }).await,
                    Some(dev) => send_to_device(st, &dev, ServerMsg::Acc { resp }),
                }
            }
        }

        PeerMsg::Connect { host_id } => {
            {
                let mut s = st.ips.entry(net).or_default();
                prune(&mut s.connects, Duration::from_secs(60));
                if s.connects.len() >= CONNECT_PER_MIN_PER_IP {
                    drop(s);
                    reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await;
                    return true;
                }
                s.connects.push_back(Instant::now());
            }
            let Some(host_id) = normalize_host_id(&host_id) else {
                reply(ServerMsg::Error { code: ErrorCode::BadMessage }).await;
                return true;
            };
            let Some(host_conn) = st.hosts.get(&host_id).map(|h| *h) else {
                reply(ServerMsg::Error { code: ErrorCode::HostOffline }).await;
                return true;
            };
            let pending = st
                .sessions
                .iter()
                .filter(|s| s.host_id == host_id && !s.accepted)
                .count();
            let from_here = st.sessions.iter().filter(|s| s.host_id == host_id && !s.accepted && limit_ip(s.ip) == net).count();
            if pending >= MAX_PENDING_PER_HOST || from_here >= MAX_PENDING_PER_IP {
                reply(ServerMsg::Error { code: ErrorCode::HostBusy }).await;
                return true;
            }
            let session: u64 = rand::random::<u64>() >> 11; // cabe exacto en un f64 de JSON
            st.sessions.insert(
                session,
                Session { ip, host: host_conn, client: id, host_id: host_id.clone(), accepted: false, signals: 0 },
            );
            send_to(st, host_conn, ServerMsg::Incoming { session });
            reply(ServerMsg::Waiting { session }).await;
            info!("sesión {session:x} pedida para host {host_id}");

            // Caducidad: pendiente → 60 s; aceptada → 15 min de señalización.
            let st2 = st.clone();
            tokio::spawn(async move {
                tokio::time::sleep(PENDING_TIMEOUT).await;
                let expired = st2.sessions.get(&session).is_some_and(|s| !s.accepted);
                if expired {
                    end_session(&st2, session, CloseReason::Timeout, None);
                    return;
                }
                tokio::time::sleep(ACCEPTED_LIFETIME - PENDING_TIMEOUT).await;
                end_session(&st2, session, CloseReason::Timeout, None);
            });
        }

        PeerMsg::Signal { session, data } => {
            if data.len() > MAX_SIGNAL_BYTES {
                reply(ServerMsg::Error { code: ErrorCode::BadMessage }).await;
                return true;
            }
            let target = {
                let Some(mut s) = st.sessions.get_mut(&session) else {
                    reply(ServerMsg::Error { code: ErrorCode::UnknownSession }).await;
                    return true;
                };
                if s.host != id && s.client != id {
                    drop(s);
                    reply(ServerMsg::Error { code: ErrorCode::UnknownSession }).await;
                    return true;
                }
                s.signals += 1;
                if s.signals > MAX_SIGNALS_PER_SESSION {
                    drop(s);
                    end_session(st, session, CloseReason::Closed, None);
                    reply(ServerMsg::Error { code: ErrorCode::RateLimited }).await;
                    return true;
                }
                if s.host == id { s.client } else { s.host }
            };
            send_to(st, target, ServerMsg::Signal { session, data });
        }

        PeerMsg::Accept { session } => {
            // (el cerrojo del mapa se suelta antes de contestar: esperar con él puesto a un cliente que
            // no lee paraba el servidor entero)
            let client = st.sessions.get_mut(&session).and_then(|mut s| {
                (s.host == id && !s.accepted).then(|| {
                    s.accepted = true;
                    s.client
                })
            });
            let Some(client) = client else {
                reply(ServerMsg::Error { code: ErrorCode::UnknownSession }).await;
                return true;
            };
            let turn = turn_creds(&st.cfg, session);
            send_to(st, client, ServerMsg::Accepted { session, turn: turn.clone() });
            reply(ServerMsg::Accepted { session, turn }).await;
            info!("sesión {session:x} aceptada");
        }

        PeerMsg::Reject { session } => {
            if st.sessions.get(&session).is_some_and(|s| s.host == id) {
                end_session(st, session, CloseReason::Rejected, Some(id));
            }
        }

        PeerMsg::Close { session } => {
            if st.sessions.get(&session).is_some_and(|s| s.host == id || s.client == id) {
                end_session(st, session, CloseReason::Closed, Some(id));
            }
        }
    }
    true
}

/// ¿Ya hay `max` apuntes de `key` en la ventana? (el apunte lo pone [`hit`])
fn over(st: &Shared, key: &str, window: Duration, max: usize) -> bool {
    st.acc_rate.get_mut(key).is_some_and(|mut q| {
        prune(&mut q, window);
        q.len() >= max
    })
}

fn hit(st: &Shared, key: &str) {
    st.acc_rate.entry(key.to_string()).or_default().push_back(Instant::now());
}

/// El cuerpo de una petición, con tope de tamaño y de tiempo. Se lee después de saber quién
/// pregunta: si no, cualquiera llenaba la memoria con peticiones a medias.
async fn read_body(body: axum::body::Body, max: usize) -> Option<axum::body::Bytes> {
    // (y pocos a la vez)
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
    let _slot = tokio::time::timeout(Duration::from_secs(30), SLOTS.acquire()).await.ok()?.ok()?;
    tokio::time::timeout(Duration::from_secs(120), axum::body::to_bytes(body, max)).await.ok()?.ok()
}

/// Buzón de la prueba cruzada por internet (ver cruzada.rs).
async fn cruzada_req(headers: axum::http::HeaderMap, body: axum::body::Body) -> (axum::http::StatusCode, Vec<u8>) {
    let secret = std::env::var("PUENTE_CRUZADA").ok();
    if let Err(code) = cruzada::check(secret.as_deref(), &headers) {
        return (code, vec![]);
    }
    let Some(body) = read_body(body, 6_100_000).await else { return (axum::http::StatusCode::PAYLOAD_TOO_LARGE, vec![]) };
    cruzada::handle(secret.as_deref(), &headers, &body)
}

/// Logs de diagnóstico: solo de los PCs listados en `PUENTE_LOGS/permitidos.txt` (un ID por
/// línea); se guardan en `PUENTE_LOGS/<ID>/<nombre>`.
async fn log_upload(axum::extract::Path(name): axum::extract::Path<String>, headers: axum::http::HeaderMap, body: axum::body::Body) -> axum::http::StatusCode {
    use axum::http::StatusCode;
    let Ok(dir) = std::env::var("PUENTE_LOGS") else { return StatusCode::NOT_FOUND };
    if !LOG_NAMES.contains(&name.as_str()) {
        return StatusCode::BAD_REQUEST;
    }
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
    let (Some(pk), Some(sig), Some(ts)) = (h("x-puente-clave"), h("x-puente-firma"), h("x-puente-hora")) else { return StatusCode::BAD_REQUEST };
    let Ok(ts) = ts.parse::<u64>() else { return StatusCode::BAD_REQUEST };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    if now.abs_diff(ts) > 600 {
        return StatusCode::UNAUTHORIZED;
    }
    let Some(pk) = B64.decode(&pk).ok().and_then(|p| <[u8; 32]>::try_from(p).ok()) else { return StatusCode::UNAUTHORIZED };
    let dir = std::path::PathBuf::from(dir);
    let claimed = host_id_from_pubkey(&pk);
    let allowed = std::fs::read_to_string(dir.join("permitidos.txt")).unwrap_or_default();
    if !allowed.lines().any(|l| l.split('#').next().unwrap_or("").trim() == claimed) {
        return StatusCode::FORBIDDEN;
    }
    let Some(body) = read_body(body, 1_100_000).await else { return StatusCode::PAYLOAD_TOO_LARGE };
    let id = (|| {
        let sig: [u8; 64] = B64.decode(&sig).ok()?.try_into().ok()?;
        let vk = ed25519_dalek::VerifyingKey::from_bytes(&pk).ok()?;
        vk.verify_strict(&log_upload_message(ts, &name, &body), &ed25519_dalek::Signature::from_bytes(&sig)).ok()?;
        Some(host_id_from_pubkey(&pk))
    })();
    let Some(id) = id else { return StatusCode::UNAUTHORIZED };
    // (cuerpo vacío = solo preguntar si este PC puede subir: el cliente no manda nada sin permiso)
    if body.is_empty() {
        return StatusCode::NO_CONTENT;
    }
    let d = dir.join(&id);
    if std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join(&name), &body)).is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    StatusCode::NO_CONTENT
}

fn verify_host(pubkey_b64: &str, sig_b64: &str, nonce: &[u8; 32]) -> Option<String> {
    let pk: [u8; 32] = B64.decode(pubkey_b64).ok()?.try_into().ok()?;
    let sig: [u8; 64] = B64.decode(sig_b64).ok()?.try_into().ok()?;
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&pk).ok()?;
    let sig = ed25519_dalek::Signature::from_bytes(&sig);
    let mut msg = HOST_AUTH_CONTEXT.to_vec();
    msg.extend_from_slice(nonce);
    vk.verify_strict(&msg, &sig).ok()?;
    Some(host_id_from_pubkey(&pk))
}

/// Credenciales TURN REST (las valida coturn con `use-auth-secret`), válidas TURN_TTL.
fn turn_creds(cfg: &Config, session: u64) -> TurnCreds {
    let expiry = SystemTime::now().duration_since(UNIX_EPOCH).unwrap() + TURN_TTL;
    let username = format!("{}:s{session:x}", expiry.as_secs());
    let mut mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(cfg.turn_secret.as_bytes()).unwrap();
    mac.update(username.as_bytes());
    TurnCreds {
        urls: cfg.turn_urls.clone(),
        password: B64.encode(mac.finalize().into_bytes()),
        username,
        ttl_secs: TURN_TTL.as_secs(),
    }
}

/// Respuestas a una petición de cuentas: (None = a quien pregunta, Some(PC) = a otro PC).
fn handle_acc(st: &Shared, me: &str, req: AccReq) -> Vec<(Option<String>, AccResp)> {
    let online = |d: &str| st.hosts.contains_key(d);
    let mut a = st.acc.lock().unwrap();
    let err = |what: &str, msg: String| vec![(None, AccResp::Err { what: what.into(), msg })];
    // tras un cambio: Refresh a todos los afectados (también a mí)
    let refresh = |a: &accounts::Accounts, names: &[&str]| -> Vec<(Option<String>, AccResp)> {
        let mut devs: Vec<String> = names.iter().flat_map(|n| a.audience(n)).collect();
        devs.sort();
        devs.dedup();
        devs.into_iter().filter(|d| online(d)).map(|d| (Some(d), AccResp::Refresh)).collect()
    };
    match req {
        AccReq::Get => vec![(None, AccResp::Info { info: a.info(me, &online) })],
        AccReq::Register { name, label, password } => match a.register(me, &name, &label, &password) {
            Ok(n) => {
                info!("usuario «{n}» creado");
                let mut v = vec![(None, AccResp::Ok { what: "register".into() })];
                v.extend(refresh(&a, &[&n]));
                v
            }
            Err(e) => err("register", e),
        },
        AccReq::LinkCode => match a.link_code(me) {
            Ok(code) => vec![(None, AccResp::LinkCode { code })],
            Err(e) => err("link_code", e),
        },
        AccReq::Link { code, label } => match a.link(me, &code, &label) {
            Ok(n) => {
                let mut v = vec![(None, AccResp::Ok { what: "link".into() })];
                v.extend(refresh(&a, &[&n]));
                v
            }
            Err(e) => err("link", e),
        },
        AccReq::Unlink { device } => {
            let n = a.account_of(me).cloned().unwrap_or_default();
            let audience = a.audience(&n);
            match a.unlink(me, &device) {
                Ok(()) => {
                    let mut v: Vec<_> = audience.into_iter().filter(|d| online(d)).map(|d| (Some(d), AccResp::Refresh)).collect();
                    v.push((None, AccResp::Ok { what: "unlink".into() }));
                    v
                }
                Err(e) => err("unlink", e),
            }
        }
        AccReq::LinkRequest { name, label } => match a.link_request(me, &name, &label) {
            Ok(acc) => {
                let mut v = vec![(None, AccResp::Ok { what: "link_request".into() })];
                v.extend(refresh(&a, &[&acc]));
                v
            }
            Err(e) => err("link_request", e),
        },
        AccReq::LinkAnswer { device, ok } => match a.link_answer(me, &device, ok) {
            Ok(acc) => {
                let mut v = refresh(&a, &[&acc]);
                if online(&device) {
                    v.push((Some(device), AccResp::Refresh));
                }
                v.push((None, AccResp::Ok { what: if ok { "link_accept".into() } else { "link_reject".into() } }));
                v
            }
            Err(e) => err("link_answer", e),
        },
        AccReq::ChangePassword { password } => {
            // (calcularla cuesta: como mucho 5 cada 10 min por PC)
            let key = format!("cp:{me}");
            if over(st, &key, Duration::from_secs(600), 5) {
                return err("change_password", "demasiados cambios seguidos; espera unos minutos".into());
            }
            hit(st, &key);
            match a.change_password(me, &password) {
                Ok(()) => vec![(None, AccResp::Ok { what: "change_password".into() })],
                Err(e) => err("change_password", e),
            }
        }
        AccReq::CheckPassword { password } => {
            // (como mucho 5 fallos cada 10 min por PC)
            let fails = st.acc_rate.entry(format!("pw:{me}")).or_default().iter().filter(|t| t.elapsed() < Duration::from_secs(600)).count();
            // (y 30 comprobaciones en total: cada una cuesta calcularla)
            let key = format!("pwn:{me}");
            let many = over(st, &key, Duration::from_secs(600), 30);
            hit(st, &key);
            if fails >= 5 || many {
                return err("check_password", "demasiados intentos; espera unos minutos".into());
            }
            match a.check_password(me, &password) {
                Ok(()) => vec![(None, AccResp::Ok { what: "check_password".into() })],
                Err(e) => {
                    st.acc_rate.entry(format!("pw:{me}")).or_default().push_back(Instant::now());
                    err("check_password", e)
                }
            }
        }
        AccReq::SetProfile { json } => match a.set_profile(me, &json) {
            Ok(()) => vec![],
            Err(e) => err("set_profile", e),
        },
        AccReq::SetProfileImage { kind, b64 } => match a.set_profile_image(me, &kind, &b64) {
            Ok(()) => vec![],
            Err(e) => err("set_profile", e),
        },
        AccReq::TicketNew { category, text, diag } => {
            let user = a.account_of(me).cloned().unwrap_or_else(|| me.to_string());
            // (como mucho 3 tickets nuevos cada hora por PC)
            let recent = st.acc_rate.entry(format!("ticket:{me}")).or_default().iter().filter(|t| t.elapsed() < Duration::from_secs(3600)).count();
            if recent >= 3 {
                return err("ticket", "espera un poco antes de abrir otro ticket".into());
            }
            match tickets::create(&user, me, &category, &text, &diag) {
                Ok(id) => {
                    st.acc_rate.entry(format!("ticket:{me}")).or_default().push_back(Instant::now());
                    info!("ticket {id} de «{user}» ({category})");
                    vec![(None, AccResp::Ok { what: format!("ticket:{id}") }), (None, AccResp::Tickets { json: serde_json::to_string(&tickets::list(&user)).unwrap_or_default() })]
                }
                Err(e) => err("ticket", e),
            }
        }
        AccReq::TicketReply { id, text } => {
            let user = a.account_of(me).cloned().unwrap_or_else(|| me.to_string());
            match tickets::reply(&user, &id, &text) {
                Ok(()) => vec![(None, AccResp::Tickets { json: serde_json::to_string(&tickets::list(&user)).unwrap_or_default() })],
                Err(e) => err("ticket", e),
            }
        }
        AccReq::TicketClose { id } => {
            let user = a.account_of(me).cloned().unwrap_or_else(|| me.to_string());
            match tickets::close(&user, &id) {
                Ok(()) => vec![(None, AccResp::Tickets { json: serde_json::to_string(&tickets::list(&user)).unwrap_or_default() })],
                Err(e) => err("ticket", e),
            }
        }
        AccReq::TicketList => {
            let user = a.account_of(me).cloned().unwrap_or_else(|| me.to_string());
            vec![(None, AccResp::Tickets { json: serde_json::to_string(&tickets::list(&user)).unwrap_or_default() })]
        }
        AccReq::TicketAdmin { action: op, id, text } => {
            let user = a.account_of(me).cloned().unwrap_or_default();
            let admin = std::env::var("PUENTE_ADMIN").unwrap_or_default().trim().to_ascii_lowercase();
            if admin.is_empty() || user != admin {
                return vec![];
            }
            if op != "list" {
                if let Err(e) = tickets::admin(&op, &id, &text) {
                    return err("ticket", e);
                }
                info!("ticket {id}: {op} (admin)");
            }
            vec![(None, AccResp::TicketsAdmin { json: serde_json::to_string(&tickets::admin_list()).unwrap_or_default() })]
        }
        AccReq::Xp { json } => {
            let Some(user) = a.account_of(me).cloned() else { return vec![] };
            let Ok(ev) = serde_json::from_str::<xp::Event>(&json) else { return err("xp", "hecho no válido".into()) };
            let data = a.xp_data(&user);
            if ev.kind == "steam_link" {
                // (comprobarlo con Steam tarda: en otro hilo, sin el cerrojo de las cuentas)
                let st = st.clone();
                std::thread::spawn(move || {
                    let (_, after) = xp::apply(&user, ev, &data, &|_| None, &plataformas::steam_check);
                    xp_after(&st, &user, after);
                });
                return vec![];
            }
            let (_, after) = xp::apply(&user, ev, &data, &|n| a.resolve_user(n), &|_| Err(String::new()));
            drop(a);
            xp_after(st, &user, after);
            vec![]
        }
        AccReq::GetXp { user } => {
            let mine = a.account_of(me).cloned().unwrap_or_default();
            if let Some(kind) = user.strip_prefix('@') {
                let friends = a.store.accounts.get(&mine).map(|x| x.friends.clone()).unwrap_or_default();
                let json = xp::ranking(kind, &mine, &friends).to_string();
                return vec![(None, AccResp::Xp { user, json, news: vec![] })];
            }
            let user = if user.is_empty() { mine.clone() } else { user.to_ascii_lowercase() };
            if user.is_empty() || !a.store.accounts.contains_key(&user) {
                return err("xp", "no existe ese usuario".into());
            }
            let data = a.xp_data(&user);
            let mut p = xp::load(&user);
            let json = xp::view(&user, &mut p, &data, user == mine).to_string();
            vec![(None, AccResp::Xp { user, json, news: vec![] })]
        }
        AccReq::GetProfile { user } => {
            let p = a.profile(&user).cloned().unwrap_or_default();
            let mut v = vec![(None, AccResp::Profile { user: user.clone(), json: p.json })];
            for (kind, b64) in [("avatar", p.avatar), ("banner", p.banner), ("frame", p.frame)] {
                if !b64.is_empty() {
                    v.push((None, AccResp::ProfileImage { user: user.clone(), kind: kind.into(), b64 }));
                }
            }
            v
        }
        AccReq::SetGroup { name, members } => match a.set_group(me, &name, &members) {
            Ok(()) => {
                let acc = a.account_of(me).cloned().unwrap_or_default();
                let devs: Vec<String> = a.devices_of(&acc);
                devs.into_iter().filter(|d| online(d)).map(|d| (Some(d), AccResp::Refresh)).collect()
            }
            Err(e) => err("set_group", e),
        },
        AccReq::Rename { device, label } => match a.rename(me, &device, &label) {
            Ok(acc) => refresh(&a, &[&acc]),
            Err(e) => err("rename", e),
        },
        AccReq::Label { label } => match a.set_label(me, &label) {
            Ok(()) => {
                let n = a.account_of(me).cloned().unwrap_or_default();
                refresh(&a, &[&n])
            }
            Err(e) => err("label", e),
        },
        AccReq::FriendAdd { name } => match a.friend_add(me, &name) {
            Ok(other) => {
                let mine = a.account_of(me).cloned().unwrap_or_default();
                let mut v = vec![(None, AccResp::Ok { what: "friend_add".into() })];
                v.extend(refresh(&a, &[&mine, &other]));
                v
            }
            Err(e) => err("friend_add", e),
        },
        req @ (AccReq::FriendRemove { .. } | AccReq::Block { .. } | AccReq::Unblock { .. }) => {
            let mine = a.account_of(me).cloned().unwrap_or_default();
            let (what, r) = match &req {
                AccReq::FriendRemove { name } => ("friend_remove", a.friend_remove(me, name)),
                AccReq::Block { name } => ("block", a.block(me, name, true)),
                AccReq::Unblock { name } => ("unblock", a.block(me, name, false)),
                _ => unreachable!(),
            };
            match r {
                Ok(other) => {
                    let mut v = vec![(None, AccResp::Ok { what: what.into() })];
                    v.extend(refresh(&a, &[&mine, &other]));
                    v
                }
                Err(e) => err(what, e),
            }
        }
        AccReq::Status { json } => {
            if json.len() > 4096 {
                return err("status", "estado demasiado grande".into());
            }
            if a.status.get(me) == Some(&json) {
                return vec![];
            }
            a.status.insert(me.to_string(), json);
            let n = a.account_of(me).cloned().unwrap_or_default();
            refresh(&a, &[&n]).into_iter().filter(|(d, _)| d.as_deref() != Some(me)).collect()
        }
        AccReq::Invite { to, token, json } => match a.invite_targets(me, &to) {
            Ok((from, devices)) => {
                let mut v: Vec<_> = devices
                    .into_iter()
                    .filter(|d| online(d))
                    .map(|d| (Some(d), AccResp::Invite { from: from.clone(), host_id: me.to_string(), token: token.clone(), json: json.clone() }))
                    .collect();
                let sent = !v.is_empty();
                v.push((None, if sent { AccResp::Ok { what: "invite".into() } } else { AccResp::Err { what: "invite".into(), msg: "ese amigo no tiene ningún PC encendido".into() } }));
                v
            }
            Err(e) => err("invite", e),
        },
        AccReq::PushConfig { device, json } => match a.push_config(me, &device, &json) {
            Ok(item) => {
                let mut v = vec![(None, AccResp::Ok { what: "push_config".into() })];
                if online(&device) {
                    v.push((Some(device), AccResp::Config { item }));
                }
                v
            }
            Err(e) => err("push_config", e),
        },
        AccReq::AckConfig { ts } => {
            a.ack_config(me, ts);
            vec![]
        }
        AccReq::RegisterCode { code, ttl_secs, json } => match a.register_code(me, &code, ttl_secs, &json) {
            Ok(()) => vec![(None, AccResp::Ok { what: "register_code".into() })],
            Err(e) => err("register_code", e),
        },
        AccReq::DropCode { code } => {
            a.drop_code(me, &code);
            vec![]
        }
        AccReq::WakeInfo { json } => {
            let ip = st.host_ips.get(me).map(|x| x.to_string()).unwrap_or_default();
            match a.set_wake(me, &json, &ip) {
                Ok(true) => {
                    let n = a.account_of(me).cloned().unwrap_or_default();
                    refresh(&a, &[&n]).into_iter().filter(|(d, _)| d.as_deref() != Some(me)).collect()
                }
                Ok(false) => vec![],
                Err(e) => err("wake_info", e),
            }
        }
        AccReq::Wake { device, delay_secs } => {
            let (w, owner) = match a.wake_target(me, &device) {
                Ok(x) => x,
                Err(e) => return err("wake", e),
            };
            // (con espera es la prueba de encendido: el PC aún está encendido y se va a apagar)
            if online(&device) && delay_secs == 0 {
                return err("wake", "ese PC ya está encendido".into());
            }
            // (como mucho 10 por minuto y PC: cada una manda paquetes fuera)
            let key = format!("wake:{me}");
            if over(st, &key, Duration::from_secs(60), 10) {
                return err("wake", "demasiadas peticiones seguidas; espera un minuto".into());
            }
            hit(st, &key);
            // relevos: PCs encendidos en la misma red (misma IP pública), del dueño o de sus amigos
            let accs = a.relay_accounts(&owner);
            let relays: Vec<String> = st
                .host_ips
                .iter()
                .filter(|e| e.value().to_string() == w.ip && e.key() != &device && online(e.key()) && a.account_of(e.key()).is_some_and(|n| accs.contains(n)))
                .map(|e| e.key().clone())
                .collect();
            drop(a);
            let n = relays.len();
            tokio::spawn(wake_now(st.clone(), device.clone(), w, relays, delay_secs.min(180)));
            info!("encendido pedido por {me} para {device} ({n} relevos en su red)");
            vec![(None, AccResp::Ok { what: format!("wake:{n}") })]
        }
        AccReq::ResolveCode { code } => {
            let (host_id, json) = a.resolve_code(&code).map(|(h, j)| (Some(h), j)).unwrap_or_default();
            vec![(None, AccResp::Code { code, host_id, json })]
        }
    }
}

/// IPv6 pública (2000::/3): ni de redes internas, ni una IPv4 disfrazada (mapeada, 6to4 o Teredo).
fn global_v6(ip: &IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v) if v.segments()[0] & 0xe000 == 0x2000 && v.segments()[0] != 0x2002 && v.segments()[..2] != [0x2001, 0])
}

/// Manda encender un PC por todas las vías: paquete mágico a su IP pública (puertos 9, 7 y el que
/// abrió en su router), a sus IPv6 y por los relevos de su red. Repite 3 veces (cada 15 s).
async fn wake_now(st: Shared, device: String, w: accounts::WakeEntry, relays: Vec<String>, delay: u32) {
    if delay > 0 {
        tokio::time::sleep(Duration::from_secs(delay as u64)).await;
    }
    let v: serde_json::Value = serde_json::from_str(&w.json).unwrap_or_default();
    let macs: Vec<String> = v["macs"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).take(4).collect()).unwrap_or_default();
    let packets: Vec<Vec<u8>> = macs.iter().filter_map(|m| magic_packet(m)).collect();
    let mut ports = vec![9u16, 7];
    if let Some(p) = v["port"].as_u64().filter(|p| *p > 0 && *p < 65536) {
        ports.push(p as u16);
    }
    let mut dsts: Vec<IpAddr> = w.ip.parse().ok().into_iter().collect();
    if let Some(a) = v["ipv6"].as_array() {
        dsts.extend(a.iter().filter_map(|x| x.as_str()?.parse::<IpAddr>().ok()).filter(global_v6).take(4));
    }
    let s4 = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok();
    let s6 = tokio::net::UdpSocket::bind("[::]:0").await.ok();
    for round in 0..3 {
        st.woken.insert(device.clone(), Instant::now());
        for d in &dsts {
            let sock = if d.is_ipv4() { s4.as_ref() } else { s6.as_ref() };
            if let Some(sock) = sock {
                for p in &packets {
                    for port in &ports {
                        let _ = sock.send_to(p, (*d, *port)).await;
                    }
                }
            }
        }
        for r in &relays {
            send_to_device(&st, r, ServerMsg::Acc { resp: AccResp::WakeRelay { macs: macs.clone() } });
        }
        if round < 2 {
            tokio::time::sleep(Duration::from_secs(15)).await;
            if st.hosts.contains_key(&device) {
                break;
            }
        }
    }
}

/// Avisa (Refresh) a los PCs en `devices` que estén encendidos, salvo a `except`.
fn notify(st: &Shared, devices: &[String], except: &str) {
    for d in devices.iter().filter(|d| d.as_str() != except) {
        send_to_device(st, d, ServerMsg::Acc { resp: AccResp::Refresh });
    }
}

/// Tras un hecho de XP: avisar a todos los PCs del usuario (novedades, mensajes) y, si hace
/// falta, sincronizar Steam/RetroAchievements en otro hilo.
fn xp_after(st: &Shared, user: &str, after: xp::After) {
    if let Some((is_err, msg)) = &after.msg {
        let resp = if *is_err { AccResp::Err { what: "xp".into(), msg: msg.clone() } } else { AccResp::Ok { what: format!("xp:{msg}") } };
        push_user(st, user, resp);
    }
    if !after.news.is_empty() || after.msg.is_some() || after.changed {
        push_xp(st, user, after.news);
    }
    if after.sync {
        let (st, user) = (st.clone(), user.to_string());
        std::thread::spawn(move || xp_sync(&st, &user));
    }
}

fn push_user(st: &Shared, user: &str, resp: AccResp) {
    let devs = st.acc.lock().unwrap().devices_of(user);
    for d in devs {
        send_to_device(st, &d, ServerMsg::Acc { resp: resp.clone() });
    }
}

/// Mi XP actualizada a todos mis PCs conectados.
fn push_xp(st: &Shared, user: &str, news: Vec<String>) {
    let data = st.acc.lock().unwrap().xp_data(user);
    let mut p = xp::load(user);
    let json = xp::view(user, &mut p, &data, true).to_string();
    push_user(st, user, AccResp::Xp { user: user.to_string(), json, news });
}

static XP_SYNCING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Sincroniza Steam/RetroAchievements de un usuario (bloqueante; uno a la vez por usuario).
fn xp_sync(st: &Shared, user: &str) {
    {
        let mut g = XP_SYNCING.lock().unwrap();
        if g.iter().any(|u| u == user) {
            return;
        }
        g.push(user.to_string());
    }
    let data = st.acc.lock().unwrap().xp_data(user);
    let news = plataformas::sync(user, &data);
    XP_SYNCING.lock().unwrap().retain(|u| u != user);
    info!("xp: sincronizadas las plataformas de «{user}»");
    push_xp(st, user, news);
}

fn send_to_device(st: &Shared, device: &str, msg: ServerMsg) {
    if let Some(c) = st.hosts.get(device).map(|c| *c) {
        send_to(st, c, msg);
    }
}

fn send_to(st: &Shared, conn: ConnId, msg: ServerMsg) {
    if let Some(c) = st.conns.get(&conn) {
        if let Some(m) = weigh(msg) {
            let _ = c.tx.try_send(m);
        }
    }
}

/// Cierra una sesión y avisa a quien no la haya cerrado.
fn end_session(st: &Shared, session: u64, reason: CloseReason, by: Option<ConnId>) {
    if let Some((_, s)) = st.sessions.remove(&session) {
        for peer in [s.host, s.client] {
            if Some(peer) != by {
                send_to(st, peer, ServerMsg::Closed { session, reason });
            }
        }
    }
}

fn disconnect(st: &Shared, id: ConnId, host_id: Option<&str>) {
    st.conns.remove(&id);
    if let Some(h) = host_id {
        if st.hosts.remove_if(h, |_, c| *c == id).is_some() {
            info!("host {h} desconectado");
            // sus amigos ven que se ha apagado
            let audience = {
                let mut a = st.acc.lock().unwrap();
                a.status.remove(h);
                a.account_of(h).map(|n| a.audience(n)).unwrap_or_default()
            };
            notify(st, &audience, h);
        }
    }
    let mine: Vec<u64> = st
        .sessions
        .iter()
        .filter(|s| s.host == id || s.client == id)
        .map(|s| *s.key())
        .collect();
    for s in mine {
        end_session(st, s, CloseReason::PeerGone, Some(id));
    }
}
