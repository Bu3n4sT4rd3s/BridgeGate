//! Establecimiento de la conexión por internet (multiplataforma, con test contra el servidor real):
//! host registrado en la señalización ⇄ cliente; emparejamiento, autenticación y NAT traversal.

use crate::auth::Secure;
use crate::{
    auth::{self, Ctrl, Guard, Hello, IkInitiator, IkResponder, PairInitiator, PairResponder, frame},
    ice::{self, Transport},
    signal_client::SignalConn,
    store::{self, Identity, PairedClient, PairedHost, Store},
};
use anyhow::{Context, Result, bail};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use ed25519_dalek::Signer;
use puente_proto::{ErrorCode, PeerMsg, ServerMsg, TurnCreds};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use tracing::{error, info, warn};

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

pub struct PairingCode {
    pub code: String,
    pub expires: Instant,
    pub fails: u32,
}

pub const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);

pub struct HostCtx {
    pub store: Store,
    pub identity: Identity,
    pub server: ServerInfo,
    pub guard: Mutex<Guard>,
    pub pairing: Mutex<Option<PairingCode>>,
    /// Pregunta al usuario de PC2 si acepta el emparejamiento (nombre, huella). Bloqueante.
    pub approver: Box<dyn Fn(&str, &str) -> bool + Send + Sync>,
    /// Se llama con cada PC1 ya conectado y autenticado.
    pub on_connected: Box<dyn Fn(Connected) + Send + Sync>,
    /// ¿Se puede conectar este PC1 ahora? (una sola sesión a la vez). Devuelve el motivo si no.
    pub can_connect: Box<dyn Fn(&str) -> Option<String> + Send + Sync>,
    /// ¿Debe este proceso atender ahora? (el Puente del usuario cede al agente del servicio
    /// mientras el PC está bloqueado)
    pub should_serve: Box<dyn Fn() -> bool + Send + Sync>,
    pub force_relay: bool,
}

impl HostCtx {
    pub fn new_pairing_code(&self) -> String {
        let code = auth::new_pairing_code();
        *self.pairing.lock().unwrap() = Some(PairingCode { code: code.clone(), expires: Instant::now() + PAIRING_TTL, fails: 0 });
        code
    }
}

enum Event {
    Data(Vec<u8>),
    Turn(TurnCreds),
    Closed,
}

/// Mantiene el host registrado en la señalización (reconecta solo) y atiende a los clientes.
/// No vuelve nunca.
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
        Some(&frame::SPAKE_C) => host_pair(ctx, &mut s, &private, &first),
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
    let Some(client) = ctx.store.clients()?.into_iter().find(|c| c.noise_public == key) else {
        return host_guest(ctx, s, resp, key);
    };
    if let Err(secs) = ctx.guard.lock().unwrap().check(&key) {
        s.reject(&format!("demasiados intentos fallidos; espera {secs} s"));
        return Ok(());
    }
    let (mut sec, m2) = resp.accept()?;
    s.send(&m2);
    s.accept();

    let pw = match sec.open(&s.next(Duration::from_secs(60))?)? {
        Ctrl::Password { password } => password,
        // un PC emparejado del sistema antiguo que ahora entra por la cuenta (o como invitado)
        other => return account_ctrl(ctx, s, sec, key, other),
    };
    // Argon2id tarda unos 50 ms: es intencionado (encarece la fuerza bruta).
    if !auth::verify_password(&pw, &client.password_hash) {
        ctx.guard.lock().unwrap().fail(&key);
        warn!("contraseña incorrecta de «{}»", client.name);
        s.send(&sec.seal(&Ctrl::AuthFail { reason: "contraseña incorrecta".into() })?);
        std::thread::sleep(Duration::from_millis(300));
        return Ok(());
    }
    ctx.guard.lock().unwrap().success(&key);
    if let Some(why) = (ctx.can_connect)(&key) {
        s.send(&sec.seal(&Ctrl::AuthFail { reason: why })?);
        std::thread::sleep(Duration::from_millis(300));
        return Ok(());
    }
    info!("«{}» autenticado", client.name);
    finish_connect(ctx, s, sec, key, client.name.clone())
}

/// Un invitado (sin emparejar) quiere unirse a la partida en curso con una invitación o un código.
fn host_guest(ctx: &HostCtx, s: &mut HostSession, resp: IkResponder, key: String) -> Result<()> {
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

/// Tras autenticar (emparejado o invitado): secreto del streaming, candidatos y primera ruta.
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
    info!("candidatos del PC1: {}", ice::encode_all(&remote).join(", "));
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

fn host_pair(ctx: &HostCtx, s: &mut HostSession, private: &[u8], first: &[u8]) -> Result<()> {
    let code = {
        let p = ctx.pairing.lock().unwrap();
        match &*p {
            Some(pc) if pc.expires > Instant::now() => pc.code.clone(),
            _ => {
                drop(p);
                s.reject("no hay ningún código de emparejamiento activo en el PC2 (genera uno nuevo)");
                return Ok(());
            }
        }
    };
    let (mut resp, spake_h) = PairResponder::start(&code, private, first)?;
    s.send(&spake_h);
    let xx2 = resp.on_xx1(&s.next(Duration::from_secs(20))?)?;
    s.send(&xx2);
    let (mut sec, hello) = match resp.on_xx3(&s.next(Duration::from_secs(20))?) {
        Ok(x) => x,
        Err(_) => {
            let mut p = ctx.pairing.lock().unwrap();
            if let Some(pc) = p.as_mut() {
                pc.fails += 1;
                if pc.fails >= 3 {
                    *p = None;
                    warn!("código de emparejamiento anulado tras 3 intentos fallidos");
                }
            }
            drop(p);
            s.reject("código de emparejamiento incorrecto");
            return Ok(());
        }
    };
    // Código correcto: queda gastado (un solo uso).
    *ctx.pairing.lock().unwrap() = None;
    s.accept(); // alarga la vida de la sesión en el servidor mientras se aprueba
    let key = B64.encode(sec.remote_static().context("sin clave del cliente")?);
    let huella = store::huella(&key);
    info!("solicitud de emparejamiento de «{}» (huella {huella})", hello.name);
    if !(ctx.approver)(&hello.name, &huella) {
        s.send(&sec.seal(&Ctrl::Rejected { reason: "el PC2 rechazó el emparejamiento".into() })?);
        return Ok(());
    }
    s.send(&sec.seal(&Ctrl::Approved { host_name: ctx.identity.name.clone() })?);
    let pw = match sec.open(&s.next(Duration::from_secs(120))?)? {
        Ctrl::SetPassword { password } => password,
        _ => bail!("se esperaba la contraseña"),
    };
    if pw.chars().count() < auth::MIN_PASSWORD {
        s.send(&sec.seal(&Ctrl::Rejected { reason: format!("la contraseña debe tener al menos {} caracteres", auth::MIN_PASSWORD) })?);
        return Ok(());
    }
    let mut clients = ctx.store.clients()?;
    clients.retain(|c| c.noise_public != key);
    clients.push(PairedClient {
        name: hello.name.clone(),
        noise_public: key,
        password_hash: auth::hash_password(&pw)?,
        paired_at: store::now_secs(),
        alias: None,
        profile_name: None,
        denied_games: Vec::new(),
        desktop: false,
        locked: false,
        multi: true,
        multi_max: 8,
        schedule: None,
        days: Vec::new(),
        daily_limit_min: None,
        expires_at: store::NEXT_PAIR_EXPIRES.lock().unwrap().take(),
        ask_each_time: false,
        power: false,
        clipboard: false,
        files: false,
        week: None,
    });
    ctx.store.save_clients(&clients)?;
    s.send(&sec.seal(&Ctrl::Paired)?);
    info!("«{}» emparejado", hello.name);
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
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

/// PC1: empareja con un PC2 usando el código que muestra. Devuelve el PC2 ya guardado.
pub fn pair(store: &Store, server: &ServerInfo, host_id: &str, code: &str, password: &str) -> Result<PairedHost> {
    let host_id = puente_proto::normalize_host_id(host_id).context("ID del PC2 inválido (son 16 caracteres, p. ej. ABCD-EFGH-IJKL-MNOP)")?;
    let id = store.identity()?;
    let mut cs = ClientSig::open(server, &host_id)?;
    let (mut ini, spake_c) = PairInitiator::start(code, &id.noise_private()?);
    cs.send(&spake_c)?;
    let xx1 = ini.on_spake(&cs.next(Duration::from_secs(15))?)?;
    cs.send(&xx1)?;
    let (xx3, mut sec) = ini.on_xx2(&cs.next(Duration::from_secs(15))?, &Hello { name: id.name.clone(), version: PROTO_VERSION })?;
    cs.send(&xx3)?;
    info!("esperando a que se acepte en el PC2…");
    let host_name = match cs.next(Duration::from_secs(150)).and_then(|d| sec.open(&d)) {
        Ok(Ctrl::Approved { host_name }) => host_name,
        Ok(Ctrl::Rejected { reason }) => bail!("{reason}"),
        Ok(_) => bail!("respuesta inesperada"),
        Err(e) => {
            // Si el código era incorrecto, el PC2 contesta con un error en claro.
            bail!("{e:#}")
        }
    };
    cs.send(&sec.seal(&Ctrl::SetPassword { password: password.to_string() })?)?;
    match sec.open(&cs.next(Duration::from_secs(15))?)? {
        Ctrl::Paired => {}
        Ctrl::Rejected { reason } => bail!("{reason}"),
        _ => bail!("respuesta inesperada"),
    }
    cs.close();
    let host_key = B64.encode(sec.remote_static().context("sin clave del PC2")?);
    let ph = PairedHost { name: host_name, host_id: host_id.clone(), noise_public: host_key, paired_at: store::now_secs(), alias: None, profile_name: None, fps: None, mbps: None, codec: None, res: None, macs: Vec::new(), sens: None };
    let mut hosts = store.hosts()?;
    hosts.retain(|h| h.host_id != host_id);
    hosts.push(ph.clone());
    store.save_hosts(&hosts)?;
    Ok(ph)
}

/// PC1: conecta con un PC2 emparejado.
pub fn connect(store: &Store, server: &ServerInfo, host: &PairedHost, password: &str, force_relay: bool) -> Result<Connected> {
    connect_with(store, server, &host.host_id, &host.noise_public, &host.name, Ctrl::Password { password: password.to_string() }, force_relay)
}

/// PC1 invitado: entra a la partida de un PC2 no emparejado (invitación o código).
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

/// Conecta con otro PC de mi cuenta (sin emparejar ni contraseña: lo prueba la cuenta).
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
    info!("candidatos de este PC: {}", ice::encode_all(&transport.candidates()).join(", "));
    info!("candidatos del PC2: {}", ice::encode_all(&remote).join(", "));
    let path = transport.connect(&remote, Duration::from_secs(10))?;
    info!("conectado con «{host_name}»: ruta {path}");
    cs.close();
    Ok(Connected { transport: Arc::new(transport), stream_secret: secret, first_packet: None, peer_name: host_name.to_string(), peer_key: host_noise.to_string() })
}

#[allow(dead_code)]
fn log_err<T>(r: Result<T>) -> Option<T> {
    r.map_err(|e| error!("{e:#}")).ok()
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

    /// Prueba completa contra el servidor real (señalización + TURN): emparejar, contraseña mala,
    /// conectar, mandar datos por la ruta elegida. `PUENTE_TEST_RELAY=1` fuerza el relay.
    #[test]
    #[ignore]
    fn extremo_a_extremo_servidor_real() {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let force_relay = std::env::var("PUENTE_TEST_RELAY").is_ok();
        let host_store = Store::open_at(tmp("host")).unwrap();
        let identity = host_store.identity().unwrap();
        let host_id = identity.host_id().unwrap();
        let (got_tx, got_rx) = mpsc::channel::<(Vec<u8>, Arc<Transport>, String)>();
        let busy = Arc::new(AtomicBool::new(false));
        let busy2 = busy.clone();
        let ctx = Arc::new(HostCtx {
            store: host_store,
            identity,
            server: ServerInfo::default(),
            guard: Mutex::new(Guard::default()),
            pairing: Mutex::new(None),
            approver: Box::new(|name, huella| {
                println!("aprobación automática de {name} ({huella})");
                true
            }),
            on_connected: Box::new(move |c| {
                let (pkt, _) = c.first_packet.clone().unwrap();
                let _ = got_tx.send((pkt, c.transport.clone(), c.peer_name.clone()));
            }),
            can_connect: Box::new(move |_| if busy2.load(Ordering::SeqCst) { Some("ocupado".into()) } else { None }),
            should_serve: Box::new(|| true),
            force_relay,
        });
        let code = ctx.new_pairing_code();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || run_host(ctx2));
        std::thread::sleep(Duration::from_secs(2));

        let cli_store = Store::open_at(tmp("cli")).unwrap();
        let server = ServerInfo::default();
        // código incorrecto
        let e = pair(&cli_store, &server, &host_id, "ZZZZ-ZZZZ", "contraseña-buena").unwrap_err();
        println!("código malo → {e:#}");
        // código correcto
        let ph = pair(&cli_store, &server, &host_id, &code, "contraseña-buena").unwrap();
        assert_eq!(ph.host_id, host_id);
        // el código ya está gastado
        assert!(pair(&cli_store, &server, &host_id, &code, "contraseña-buena").is_err());
        // contraseña mala
        let e = connect(&cli_store, &server, &ph, "mala-mala-mala", force_relay).err().expect("debía fallar");
        println!("contraseña mala → {e:#}");
        // buena
        let c = connect(&cli_store, &server, &ph, "contraseña-buena", force_relay).unwrap();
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
        // un PC no emparejado es rechazado
        let otro = Store::open_at(tmp("otro")).unwrap();
        assert!(connect(&otro, &server, &ph, "contraseña-buena", false).is_err());
    }
}
