//! Establecimiento de la conexión por internet (multiplataforma, con test contra el servidor real):
//! host registrado en la señalización ⇄ cliente; autenticación y NAT traversal.

use crate::auth::Secure;
use crate::{
    auth::{self, Ctrl, Guard, Hello, IkInitiator, IkResponder, frame},
    ice::{self, Transport},
    signal_client::SignalConn,
    store::{Identity, Store},
};
use anyhow::{Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::Signer;
use puente_proto::{ErrorCode, PeerMsg, ServerMsg, TurnCreds};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use tracing::{info, warn};

pub const PROTO_VERSION: u32 = 1;

/// Resultado: una ruta UDP hacia el otro PC y el secreto para las claves del streaming.
pub struct Connected {
    pub transport: Arc<Transport>,
    pub stream_secret: [u8; 32],
    /// (host) primer paquete del streaming ya recibido mientras se buscaba la ruta.
    pub first_packet: Option<(Vec<u8>, ice::Path)>,
    pub peer_name: String,
    /// Clave Noise del otro PC (b64): identifica al PC1 en el host (revocaciones).
    pub peer_key: String,
}

/// Dónde está el servidor (señalización + huella del certificado).
#[derive(Clone)]
pub struct ServerInfo {
    pub addr: String,
    pub cert_sha256: String,
}

impl Default for ServerInfo {
    fn default() -> Self {
        Self {
            addr: crate::signal_client::SIGNAL_ADDR.into(),
            cert_sha256: crate::signal_client::SIGNAL_CERT_SHA256.into(),
        }
    }
}

// =================================================================== host

/// Respuesta a los PCs que aún intentan el emparejamiento antiguo.
const NO_PAIRING: &str = "el emparejamiento con contraseña ya no se usa: entra con tu cuenta, con una invitación o con un código";

pub struct HostCtx {
    pub identity: Identity,
    pub server: ServerInfo,
    pub guard: Mutex<Guard>,
    /// Se llama con cada PC1 ya conectado y autenticado.
    pub on_connected: Box<dyn Fn(Connected) + Send + Sync>,
    /// ¿Se puede conectar este PC1 ahora? (una sola sesión a la vez). Devuelve el motivo si no.
    pub can_connect: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    /// ¿Debe este proceso atender ahora? (el Puente del usuario cede al agente del servicio
    /// mientras el PC está bloqueado)
    pub should_serve: Box<dyn Fn() -> bool + Send + Sync>,
    pub force_relay: bool,
}

enum Event {
    Data(Vec<u8>),
    Turn(TurnCreds),
    Closed,
}

/// Pide al servidor que encienda un PC2 desde fuera de su red (Wake-on-LAN por su IP pública).
pub fn wake_remote(server: &ServerInfo, host_id: &str, macs: &[String]) -> Result<()> {
    let mut sig = SignalConn::connect(&server.addr, &server.cert_sha256)?;
    sig.send(&PeerMsg::Wake { host_id: host_id.to_string(), macs: macs.to_vec() })?;
    match sig.recv(Duration::from_secs(5))? {
        Some(ServerMsg::Pong) => Ok(()),
        Some(ServerMsg::Error { code: puente_proto::ErrorCode::HostOffline }) => bail!("el servidor aún no conoce la dirección de ese PC (debe haberse conectado alguna vez)"),
        Some(ServerMsg::Error { code: puente_proto::ErrorCode::RateLimited }) => bail!("demasiados intentos; espera un minuto"),
        other => bail!("respuesta inesperada: {other:?}"),
    }
}

/// Mantiene el host registrado en la señalización (reconecta solo) y atiende a los clientes.
/// No vuelve nunca.
pub fn run_host(ctx: Arc<HostCtx>) -> ! {
    let mut backoff = Duration::from_secs(2);
    loop {
        if !(ctx.should_serve)() {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        match host_signal_session(&ctx) {
            Ok(()) => backoff = Duration::from_secs(2),
            Err(e) => warn!("señalización: {e:#}; reintento en {} s", backoff.as_secs()),
        }
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

fn host_signal_session(ctx: &Arc<HostCtx>) -> Result<()> {
    let mut sig = SignalConn::connect(&ctx.server.addr, &ctx.server.cert_sha256)?;
    let key = ctx.identity.signing_key()?;
    let mut msg = puente_proto::HOST_AUTH_CONTEXT.to_vec();
    msg.extend_from_slice(&sig.nonce);
    sig.send(&PeerMsg::HostAuth { pubkey: B64.encode(key.verifying_key().to_bytes()), sig: B64.encode(key.sign(&msg).to_bytes()) })?;
    match sig.recv(Duration::from_secs(5))? {
        Some(ServerMsg::Registered { host_id }) => info!("registrado en el servidor como {host_id}"),
        other => bail!("registro rechazado: {other:?}"),
    }
    // (usuario y amigos: van por esta misma conexión)
    struct Offline;
    impl Drop for Offline {
        fn drop(&mut self) {
            crate::account::set_online(false);
        }
    }
    let _offline = Offline;
    // (el agente también: así publica los datos para conectar, p. ej. de vigía con Puente cerrado)
    crate::account::set_online(true);
    let (out_tx, out_rx) = mpsc::channel::<PeerMsg>();
    let mut sessions: HashMap<u64, mpsc::Sender<Event>> = HashMap::new();
    let mut last_ping = Instant::now();
    let mut last_cleanup = Instant::now();
    loop {
        if !(ctx.should_serve)() {
            info!("cedo el sitio al agente del servicio (PC bloqueado)");
            return Ok(());
        }
        while let Ok(m) = out_rx.try_recv() {
            sig.send(&m)?;
        }
        for req in crate::account::take_queue() {
            sig.send(&PeerMsg::Acc { req })?;
        }
        if last_ping.elapsed() > Duration::from_secs(25) {
            sig.send(&PeerMsg::Ping)?;
            last_ping = Instant::now();
        }
        let Some(m) = sig.recv(Duration::from_millis(30))? else { continue };
        match m {
            ServerMsg::Incoming { session } => {
                let (tx, rx) = mpsc::channel();
                sessions.insert(session, tx);
                let (ctx, out) = (ctx.clone(), out_tx.clone());
                std::thread::Builder::new().name(format!("sesion-{session:x}")).spawn(move || {
                    if let Err(e) = host_handle(&ctx, session, rx, &out) {
                        warn!("sesión {session:x}: {e:#}");
                    }
                    let _ = out.send(PeerMsg::Close { session });
                })?;
            }
            ServerMsg::Signal { session, data } => {
                if let (Some(tx), Ok(d)) = (sessions.get(&session), B64.decode(&data)) {
                    let _ = tx.send(Event::Data(d));
                }
            }
            ServerMsg::Accepted { session, turn } => {
                if let Some(tx) = sessions.get(&session) {
                    let _ = tx.send(Event::Turn(turn));
                }
            }
            ServerMsg::Closed { session, .. } => {
                if let Some(tx) = sessions.remove(&session) {
                    let _ = tx.send(Event::Closed);
                }
            }
            ServerMsg::Acc { resp } => crate::account::on_resp(resp),
            ServerMsg::Error { code: ErrorCode::NotAllowed } => {
                bail!("otro Bridge;Gate se ha registrado con esta misma identidad (¿dos hosts abiertos?)")
            }
            ServerMsg::Error { code } => warn!("señalización: error {code:?}"),
            _ => {}
        }
        // Olvidar las sesiones cuyo hilo ya terminó (un envío vacío falla si el receptor no existe).
        if last_cleanup.elapsed() > Duration::from_secs(5) {
            sessions.retain(|_, tx| tx.send(Event::Data(Vec::new())).is_ok());
            last_cleanup = Instant::now();
        }
    }
}

struct HostSession<'a> {
    session: u64,
    rx: mpsc::Receiver<Event>,
    out: &'a mpsc::Sender<PeerMsg>,
    turn: Option<TurnCreds>,
}

impl HostSession<'_> {
    fn send(&self, data: &[u8]) {
        let _ = self.out.send(PeerMsg::Signal { session: self.session, data: B64.encode(data) });
    }

    fn next(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left) {
                Ok(Event::Data(d)) if d.is_empty() => continue,
                Ok(Event::Data(d)) => return Ok(d),
                Ok(Event::Turn(t)) => self.turn = Some(t),
                Ok(Event::Closed) => bail!("el otro PC cerró la conexión"),
                Err(_) => bail!("tiempo de espera agotado"),
            }
        }
    }

    fn reject(&self, msg: &str) {
        self.send(&auth::error_frame(msg));
        let _ = self.out.send(PeerMsg::Reject { session: self.session });
    }

    fn accept(&self) {
        let _ = self.out.send(PeerMsg::Accept { session: self.session });
    }

    fn wait_turn(&mut self, timeout: Duration) -> Option<TurnCreds> {
        let deadline = Instant::now() + timeout;
        while self.turn.is_none() && Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Event::Turn(t)) => self.turn = Some(t),
                Ok(Event::Closed) => return None,
                _ => {}
            }
        }
        self.turn.clone()
    }
}

fn host_handle(ctx: &HostCtx, session: u64, rx: mpsc::Receiver<Event>, out: &mpsc::Sender<PeerMsg>) -> Result<()> {
    let mut s = HostSession { session, rx, out, turn: None };
    let first = s.next(Duration::from_secs(20))?;
    let private = ctx.identity.noise_private()?;
    match first.first() {
        Some(&frame::IK1) => host_connect(ctx, &mut s, &private, &first),
        // (un PC muy antiguo que intenta emparejarse: enseña este texto tal cual)
        Some(&frame::SPAKE_C) => {
            info!("conexión rechazada: emparejamiento antiguo por contraseña");
            s.reject(NO_PAIRING);
            Ok(())
        }
        _ => {
            s.reject("mensaje inicial desconocido");
            Ok(())
        }
    }
}

fn host_connect(ctx: &HostCtx, s: &mut HostSession, private: &[u8], first: &[u8]) -> Result<()> {
    let resp = IkResponder::read(private, first)?;
    let key = B64.encode(&resp.client_public);
    info!("conexión de «{}» (v{})", resp.hello.name, resp.hello.version);
    if let Err(secs) = ctx.guard.lock().unwrap().check(&key) {
        s.reject(&format!("demasiados intentos fallidos; espera {secs} s"));
        return Ok(());
    }
    let (mut sec, m2) = resp.accept()?;
    s.send(&m2);
    s.accept();
    let ctrl = sec.open(&s.next(Duration::from_secs(60))?)?;
    account_ctrl(ctx, s, sec, key, ctrl)
}

/// PC de mi cuenta (`Ctrl::Owner`) o invitado (`Ctrl::Guest`), ya con el canal cifrado abierto.
fn account_ctrl(ctx: &HostCtx, s: &mut HostSession, mut sec: Secure, key: String, ctrl: Ctrl) -> Result<()> {
    let fail = |s: &mut HostSession, sec: &mut Secure, why: &str| -> Result<()> {
        warn!("invitado rechazado: {why}");
        s.send(&sec.seal(&Ctrl::AuthFail { reason: why.to_string() })?);
        std::thread::sleep(Duration::from_millis(300));
        Ok(())
    };
    let (ed, sig, user, device, invite, code, password, pcs) = match ctrl {
        Ctrl::Guest { ed, sig, user, device, invite, code, password, pcs } => (ed, sig, user, device, invite, code, password, pcs),
        // un PC de mi misma cuenta
        Ctrl::Owner { ed, sig, device } => {
            let Ok(id) = crate::account::verify_guest_proof(&key, &ed, &sig) else {
                ctx.guard.lock().unwrap().fail(&key);
                return fail(s, &mut sec, "identidad no válida");
            };
            let (user, label, _) = match crate::account::admit_owner(&key, &id, &device) {
                Ok(o) => o,
                Err(why) => return fail(s, &mut sec, &why),
            };
            if let Some(why) = (ctx.can_connect)(&key) {
                return fail(s, &mut sec, &why);
            }
            ctx.guard.lock().unwrap().success(&key);
            info!("«{user}-{label}» (mi cuenta) conectado");
            return finish_connect(ctx, s, sec, key, label);
        }
        Ctrl::Password { .. } => return fail(s, &mut sec, NO_PAIRING),
        _ => return fail(s, &mut sec, "este PC no es de tu cuenta ni tiene invitación"),
    };
    let Ok(id) = crate::account::verify_guest_proof(&key, &ed, &sig) else {
        ctx.guard.lock().unwrap().fail(&key);
        return fail(s, &mut sec, "identidad del invitado no válida");
    };
    if invite.is_none() {
        let wait = ctx.guard.lock().unwrap().check_codes();
        if let Err(secs) = wait {
            return fail(s, &mut sec, &format!("demasiados intentos fallidos; espera {secs} s"));
        }
    }
    let guest = match crate::account::admit(&key, &id, &user, &device, pcs, invite.as_deref(), code.as_deref(), password.as_deref()) {
        Ok(g) => g,
        Err(why) => {
            let mut g = ctx.guard.lock().unwrap();
            if invite.is_none() { g.fail_code(&key) } else { g.fail(&key) }
            drop(g);
            return fail(s, &mut sec, &why);
        }
    };
    if let Some(why) = (ctx.can_connect)(&key) {
        crate::account::forget_guest(&key);
        return fail(s, &mut sec, &why);
    }
    ctx.guard.lock().unwrap().success(&key);
    info!("invitado «{} · {}» admitido ({})", guest.shown_user(), guest.device, if guest.invited { "invitación" } else { "código" });
    finish_connect(ctx, s, sec, key, guest.device.clone())
}

/// Tras autenticar (mi cuenta o invitado): secreto del streaming, candidatos y primera ruta.
fn finish_connect(ctx: &HostCtx, s: &mut HostSession, mut sec: Secure, key: String, peer_name: String) -> Result<()> {
    let secret: [u8; 32] = rand::random();
    s.send(&sec.seal(&Ctrl::AuthOk { host_name: ctx.identity.name.clone(), stream_secret: B64.encode(secret) })?);

    let turn = s.wait_turn(Duration::from_secs(5));
    let turn_srv = turn.as_ref().and_then(|t| ice::turn_server(&t.urls));
    let transport = Transport::new(
        turn.as_ref().zip(turn_srv).map(|(t, srv)| (srv, t.username.as_str(), t.password.as_str())),
        &secret,
        ctx.force_relay,
    )?;
    s.send(&sec.seal(&Ctrl::Candidates { list: ice::encode_all(&transport.candidates()) })?);
    let remote = loop {
        match sec.open(&s.next(Duration::from_secs(20))?)? {
            Ctrl::Candidates { list } => break ice::decode_all(&list),
            _ => continue,
        }
    };
    info!("candidatos del PC1: {}", ice::shown_all(&remote));
    transport.permit_remote(&remote);
    // Sondear hacia el cliente (abre nuestro NAT) hasta que llegue su primer paquete del streaming.
    let start = Instant::now();
    let mut buf = vec![0u8; 2048];
    let mut last = Instant::now() - Duration::from_secs(1);
    while start.elapsed() < Duration::from_secs(20) {
        if last.elapsed() > Duration::from_millis(100) {
            transport.punch(&remote);
            last = Instant::now();
        }
        if let Some((n, path)) = transport.recv(&mut buf, Duration::from_millis(20))? {
            transport.set_path(path);
            (ctx.on_connected)(Connected {
                transport: Arc::new(transport),
                stream_secret: secret,
                first_packet: Some((buf[..n].to_vec(), path)),
                peer_name: peer_name.clone(),
                peer_key: key,
            });
            return Ok(());
        }
    }
    bail!("no se pudo establecer la ruta con «{peer_name}»")
}

// =================================================================== cliente

struct ClientSig {
    sig: SignalConn,
    session: u64,
    turn: Option<TurnCreds>,
}

impl ClientSig {
    fn open(server: &ServerInfo, host_id: &str) -> Result<Self> {
        let mut sig = SignalConn::connect(&server.addr, &server.cert_sha256)?;
        sig.send(&PeerMsg::Connect { host_id: host_id.to_string() })?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            match sig.recv(Duration::from_millis(500))? {
                Some(ServerMsg::Waiting { session }) => return Ok(Self { sig, session, turn: None }),
                Some(ServerMsg::Error { code: ErrorCode::HostOffline }) => bail!("el PC2 no está conectado (¿Bridge;Gate abierto en modo host y con internet?)"),
                Some(ServerMsg::Error { code }) => bail!("el servidor rechazó la conexión ({code:?})"),
                _ => {}
            }
        }
        bail!("el servidor no responde")
    }

    fn send(&mut self, data: &[u8]) -> Result<()> {
        self.sig.send(&PeerMsg::Signal { session: self.session, data: B64.encode(data) })
    }

    fn next(&mut self, timeout: Duration) -> Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.sig.recv(Duration::from_millis(200))? {
                Some(ServerMsg::Signal { session, data }) if session == self.session => return Ok(B64.decode(data)?),
                Some(ServerMsg::Accepted { session, turn }) if session == self.session => self.turn = Some(turn),
                Some(ServerMsg::Closed { session, reason }) if session == self.session => bail!("el PC2 cerró la conexión ({reason:?})"),
                _ => {}
            }
        }
        bail!("el PC2 no responde")
    }

    fn close(&mut self) {
        let _ = self.sig.send(&PeerMsg::Close { session: self.session });
    }
}

/// PC1 invitado: entra a la partida de un PC2 (invitación o código).
pub fn connect_guest(store: &Store, server: &ServerInfo, join: &crate::account::JoinInfo, via: &crate::account::GuestVia) -> Result<Connected> {
    join.verify()?;
    let id = store.identity()?;
    let (ed, sig) = crate::account::guest_proof(&id)?;
    let user = crate::account::my_name().unwrap_or_else(|| crate::profile::profile().name);
    let pcs = crate::account::my_pc_count();
    let (invite, code, password) = match via {
        crate::account::GuestVia::Invite(t) => (Some(t.clone()), None, None),
        crate::account::GuestVia::Code { code, password } => (None, Some(code.clone()), Some(password.clone())),
    };
    let label = if join.pc.is_empty() { join.host.clone() } else { join.pc.clone() };
    connect_with(store, server, &join.host, &join.noise, &label, Ctrl::Guest { ed, sig, user, device: crate::account::my_label(), invite, code, password, pcs }, false)
}

/// Conecta con otro PC de mi cuenta (sin contraseña: lo prueba la cuenta).
pub fn connect_owner(store: &Store, server: &ServerInfo, join: &crate::account::JoinInfo) -> Result<Connected> {
    join.verify()?;
    let id = store.identity()?;
    let (ed, sig) = crate::account::guest_proof(&id)?;
    let label = if join.pc.is_empty() { join.host.clone() } else { join.pc.clone() };
    connect_with(store, server, &join.host, &join.noise, &label, Ctrl::Owner { ed, sig, device: crate::account::my_label() }, false)
}

fn connect_with(store: &Store, server: &ServerInfo, host_id: &str, host_noise: &str, host_name: &str, auth: Ctrl, force_relay: bool) -> Result<Connected> {
    // (prueba cruzada «por el servidor»: ver `autoprueba::turn_only`)
    #[cfg(windows)]
    let force_relay = force_relay || crate::autoprueba::turn_only();
    let id = store.identity()?;
    let mut cs = ClientSig::open(server, host_id)?;
    let (ini, ik1) = IkInitiator::start(&id.noise_private()?, &B64.decode(host_noise)?, &Hello { name: id.name.clone(), version: PROTO_VERSION })?;
    cs.send(&ik1)?;
    let mut sec = ini.finish(&cs.next(Duration::from_secs(15))?)?;
    cs.send(&sec.seal(&auth)?)?;
    // (el otro PC puede estar esperando a que alguien acepte la petición: hasta ~2 min)
    let secret: [u8; 32] = match sec.open(&cs.next(Duration::from_secs(135))?)? {
        Ctrl::AuthOk { stream_secret, .. } => B64.decode(stream_secret)?.try_into().map_err(|_| anyhow::anyhow!("secreto inválido"))?,
        Ctrl::AuthFail { reason } => bail!("{reason}"),
        _ => bail!("respuesta inesperada"),
    };
    // Las credenciales TURN llegan con el Accept del host (normalmente ya están).
    let deadline = Instant::now() + Duration::from_secs(5);
    while cs.turn.is_none() && Instant::now() < deadline {
        if let Some(ServerMsg::Accepted { session, turn }) = cs.sig.recv(Duration::from_millis(100))? {
            if session == cs.session {
                cs.turn = Some(turn);
            }
        }
    }
    let turn_srv = cs.turn.as_ref().and_then(|t| ice::turn_server(&t.urls));
    let transport = Transport::new(
        cs.turn.as_ref().zip(turn_srv).map(|(t, srv)| (srv, t.username.as_str(), t.password.as_str())),
        &secret,
        force_relay,
    )?;
    cs.send(&sec.seal(&Ctrl::Candidates { list: ice::encode_all(&transport.candidates()) })?)?;
    let remote = loop {
        match sec.open(&cs.next(Duration::from_secs(15))?)? {
            Ctrl::Candidates { list } => break ice::decode_all(&list),
            _ => continue,
        }
    };
    info!("candidatos de este PC: {}", ice::shown_all(&transport.candidates()));
    info!("candidatos del PC2: {}", ice::shown_all(&remote));
    let path = transport.connect(&remote, Duration::from_secs(10))?;
    info!("conectado con «{host_name}»: ruta {path}");
    cs.close();
    Ok(Connected { transport: Arc::new(transport), stream_secret: secret, first_packet: None, peer_name: host_name.to_string(), peer_key: host_noise.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("puente-test-{name}-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Entra como invitado, igual que `connect_guest` pero pudiendo forzar el relay.
    fn guest(store: &Store, join: &crate::account::JoinInfo, invite: Option<&str>, code: Option<&str>, relay: bool) -> Result<Connected> {
        join.verify()?;
        let (ed, sig) = crate::account::guest_proof(&store.identity()?)?;
        let auth = Ctrl::Guest { ed, sig, user: "prueba".into(), device: "PC-PRUEBA".into(), invite: invite.map(Into::into), code: code.map(Into::into), password: None, pcs: 1 };
        connect_with(store, &ServerInfo::default(), &join.host, &join.noise, &join.pc, auth, relay)
    }

    /// Prueba completa contra el servidor real (señalización + TURN): código malo, código bueno,
    /// datos por la ruta elegida, código gastado, invitación y el emparejamiento antiguo, que se
    /// rechaza. `PUENTE_TEST_RELAY=1` fuerza el relay.
    #[test]
    #[ignore]
    fn extremo_a_extremo_servidor_real() {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let force_relay = std::env::var("PUENTE_TEST_RELAY").is_ok();
        let identity = Store::open_at(tmp("host")).unwrap().identity().unwrap();
        let join = crate::account::JoinInfo::new(&identity, "PC-HOST", "").unwrap();
        let (got_tx, got_rx) = mpsc::channel::<(Vec<u8>, Arc<Transport>, String)>();
        let busy = Arc::new(AtomicBool::new(false));
        let busy2 = busy.clone();
        let ctx = Arc::new(HostCtx {
            identity,
            server: ServerInfo::default(),
            guard: Mutex::new(Guard::default()),
            on_connected: Box::new(move |c| {
                let (pkt, _) = c.first_packet.clone().unwrap();
                let _ = got_tx.send((pkt, c.transport.clone(), c.peer_name.clone()));
            }),
            can_connect: Box::new(move |_| if busy2.load(Ordering::SeqCst) { Some("ocupado".into()) } else { None }),
            should_serve: Box::new(|| true),
            force_relay,
        });
        std::thread::spawn(move || run_host(ctx));
        std::thread::sleep(Duration::from_secs(2));

        let cli = Store::open_at(tmp("cli")).unwrap();
        let fails = |r: Result<Connected>, why: &str| {
            let e = format!("{:#}", r.err().expect("debía fallar"));
            assert!(e.contains(why), "«{e}» no dice «{why}»");
        };
        let code = crate::account::new_code(5, 1, None, &join, false).unwrap();
        // código incorrecto
        fails(guest(&cli, &join, None, Some("ZZZZZZ"), force_relay), "código incorrecto");
        // código correcto
        let c = guest(&cli, &join, None, Some(&code), force_relay).unwrap();
        println!("ruta del cliente: {:?}", c.transport.path());
        if force_relay {
            assert!(matches!(c.transport.path(), Some(ice::Path::Relay(_))));
        }
        // el cliente envía el "HELLO" del streaming por la ruta elegida; el host lo recibe
        let deadline = Instant::now() + Duration::from_secs(10);
        let (pkt, host_t, name) = loop {
            c.transport.send(b"P-hello-de-prueba");
            if let Ok(x) = got_rx.recv_timeout(Duration::from_millis(200)) {
                break x;
            }
            assert!(Instant::now() < deadline, "el host no recibió el paquete");
        };
        assert_eq!(pkt, b"P-hello-de-prueba");
        assert!(!name.is_empty());
        // y de vuelta, host → cliente
        let mut buf = [0u8; 2048];
        let mut ok = false;
        for _ in 0..50 {
            host_t.send(b"P-respuesta");
            if let Some((n, _)) = c.transport.recv(&mut buf, Duration::from_millis(100)).unwrap() {
                if &buf[..n] == b"P-respuesta" {
                    ok = true;
                    break;
                }
            }
        }
        assert!(ok, "el cliente no recibió la respuesta del host");
        // otro PC: el código ya está gastado y sin invitación no entra
        let otro = Store::open_at(tmp("otro")).unwrap();
        fails(guest(&otro, &join, None, Some(&code), false), "código incorrecto");
        fails(guest(&otro, &join, Some("inventada"), None, false), "invitación");
        // con una invitación de verdad llega hasta el final (aquí el host dice que está ocupado)
        busy.store(true, Ordering::SeqCst);
        let invite = crate::account::new_invite("prueba", false);
        fails(guest(&otro, &join, Some(&invite), None, false), "ocupado");
        // un PC muy antiguo que intenta emparejarse o entrar con contraseña recibe una respuesta clara
        let old = Ctrl::Password { password: "contraseña-buena".into() };
        fails(connect_with(&otro, &ServerInfo::default(), &join.host, &join.noise, "", old, false), "ya no se usa");
        let mut cs = ClientSig::open(&ServerInfo::default(), &join.host).unwrap();
        cs.send(&[frame::SPAKE_C, 1, 2, 3]).unwrap();
        let r = cs.next(Duration::from_secs(15)).unwrap();
        assert_eq!(r[0], frame::ERROR);
        assert!(String::from_utf8_lossy(&r[1..]).contains("ya no se usa"));
    }
}
