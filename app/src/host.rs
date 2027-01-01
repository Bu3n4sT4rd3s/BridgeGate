//! Modo host (PC2): espera a un cliente, captura, codifica y envía; recibe e inyecta entradas.
//! F1: solo red local, con código de sesión. En F2 llega la conexión por internet y el emparejamiento.

use crate::auth::Guard;
use crate::cc::{self, RateController};
use crate::pacer::Pacer;
use crate::connect::{self, Connected, HostCtx, ServerInfo};
use crate::ice::Transport;
use crate::net::{self, Config, Crypto, Dir, Hello, InputReceiver, kind};
use crate::store::{self, Store};
use crate::win::{
    self, HwDevice,
    capture,
    cursor::CursorPainter,
    screens::{self, Screens},
    vdisplay::{self, VirtualDisplay},
    encode::Encoder,
    inject,
    vproc::{VideoProc, letterbox},
};
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use tracing::{error, info, warn};
use windows::Win32::{
    Foundation::RECT,
    Graphics::Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709},
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST},
};

pub struct HostArgs {
    pub monitor: usize,
    /// Sin consola: icono en la bandeja y avisos en ventanitas (arranque con Windows).
    pub background: bool,
}

/// Solo un host a la vez en este PC (si no, los dos se pelearían por el mismo ID en el servidor).
/// Espera un poco por si es el relevo de una actualización.
fn single_instance() -> Result<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::{Foundation::{ERROR_ALREADY_EXISTS, GetLastError, CloseHandle}, System::Threading::CreateMutexW};
    // (el agente del servicio vive en la misma sesión que el Puente del usuario: otro nombre;
    // entre los dos se turnan con should_serve)
    // (y la autoprueba, aparte: se abre en la sesión del usuario, donde puede estar su Puente)
    let name = if win::desktop::is_agent() {
        windows::core::w!("Local\\PuenteHostAgente")
    } else if std::env::var_os("PUENTE_PRUEBA").is_some() {
        windows::core::w!("Local\\PuenteHostPrueba")
    } else {
        windows::core::w!("Local\\PuenteHost")
    };
    for _ in 0..30 {
        let h = unsafe { CreateMutexW(None, true, name)? };
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            return Ok(h);
        }
        unsafe {
            let _ = CloseHandle(h);
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    anyhow::bail!("el modo host ya está abierto en este PC (mira el icono junto al reloj)")
}

const SESSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Estado compartido entre el hilo de red y el de captura/codificación.
struct Shared {
    stop: AtomicBool,
    idr: AtomicBool,
    /// Dibujar el cursor del host en el vídeo (modo juego) o no (modo escritorio: el cliente usa el suyo).
    draw_cursor: AtomicBool,
    /// Lo que pide el cliente: monitor (net::VIEW_*) y estirar (0 auto, 1 sí, 2 no).
    view_monitor: AtomicU8,
    view_stretch: AtomicU8,
    /// 1 = jugar en la pantalla virtual (por defecto), 0 = en los monitores físicos.
    view_virtual: AtomicU8,
    /// Solo se ve y se controla el juego (el PC1 no tiene permiso de escritorio completo).
    game_only: AtomicBool,
    /// Se aceptan teclado y ratón del PC1 (en «solo el juego», solo si hay un juego en pantalla).
    input_ok: AtomicBool,
    /// Este PC1 tiene el teclado y el ratón (solo entonces se encierra el ratón en el juego: con
    /// el dueño jugando delante, o con otro jugador al mando, no).
    has_keyboard: AtomicBool,
    /// Petición de recuperación sin keyframe del PC1: (primer frame perdido, intento).
    rfi: Mutex<Option<(u32, u8)>>,
    /// El PC1 perdió la cadena del esqueleto: la siguiente imagen del esqueleto, clave.
    skel_key: AtomicBool,
    /// Confirmaciones de losetas que ha mandado (para la captura).
    tile_acks: Mutex<Vec<Vec<u8>>>,
    /// Número del último frame enviado a este invitado (sigue aunque cambie de captura).
    frame_id: AtomicU32,
    /// Mensajes del reenvío entre invitados que manda este cliente (para la captura).
    relay_in: Mutex<Vec<net::RelayMsg>>,
    config: Mutex<Option<Config>>,
    /// Informes de red del cliente pendientes de procesar (control de congestión).
    feedback: Mutex<Vec<net::Feedback>>,
    /// Calidad pedida por el PC1 a mitad de partida (juego, batería), pendiente de aplicar.
    quality: Mutex<Option<crate::calidad::Want>>,
}

/// La sala: quién está jugando en este PC (varios a la vez con «jugar juntos»).
pub use crate::room::{Member, Room};

/// Sesión local: el dueño juega en su propio PC y los demás se unen a su partida.
struct LocalSession {
    id: u32,
    stop: Arc<AtomicBool>,
    asks: mpsc::Receiver<crate::room::JoinAsk>,
    pending: Vec<crate::room::JoinAsk>,
    relay: mpsc::Receiver<crate::room::Relay>,
}

static LOCAL: Mutex<Option<LocalSession>> = Mutex::new(None);

/// Petición de aprobación pendiente de respuesta en la consola.
type Approval = (String, String, mpsc::Sender<bool>);

/// Lo que necesita quien maneja el host (consola, bandeja o la ventana de Puente).
pub struct HostHandle {
    pub ctx: Arc<HostCtx>,
    pub active: Arc<Mutex<Room>>,
    pub name: String,
    pub host_id: String,
    _instance: windows::Win32::Foundation::HANDLE,
}

unsafe impl Send for HostHandle {}
unsafe impl Sync for HostHandle {}

impl HostHandle {
    /// Corta la sesión de juego en curso (si la hay).
    pub fn disconnect(&self) {
        self.active.lock().unwrap().stop_all();
    }

    /// Nombre del PC1 que está jugando ahora (el admin si hay varios).
    pub fn playing(&self) -> Option<String> {
        self.active.lock().unwrap().first().map(|a| a.label())
    }

    /// El dueño del PC2 invita a un amigo suyo a la partida de este PC.
    pub fn invite_friend(&self, to: &str, spectator: bool) -> Result<()> {
        let v: serde_json::Value = serde_json::from_str(&make_invite(to, spectator)?)?;
        crate::account::send(puente_proto::AccReq::Invite { to: to.into(), token: v["token"].as_str().unwrap_or("").into(), json: v["join"].as_str().unwrap_or("").into() });
        Ok(())
    }

    /// El dueño del PC2 crea un código para entrar a la partida.
    pub fn new_code(&self, minutes: u32, uses: u32, password: &str, spectator: bool) -> Result<String> {
        let v: serde_json::Value = serde_json::from_str(&make_code(minutes, uses, password, spectator)?)?;
        Ok(v["code"].as_str().unwrap_or("").to_string())
    }

    /// Empieza una sesión en este PC: el dueño entra en la partida (admin y con el teclado) y sigue
    /// usando el PC; amigos e invitados pueden unirse con los permisos de siempre.
    pub fn local_start(&self) {
        let mut l = LOCAL.lock().unwrap();
        if l.is_some() {
            return;
        }
        let (ask_tx, asks) = mpsc::channel();
        let (relay_tx, relay) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let mut room = self.active.lock().unwrap();
        room.max = crate::profile::profile_cached().room_max;
        let id = room.next_id();
        let user = crate::account::my_account().map(|a| a.0).unwrap_or_else(|| self.name.clone());
        room.add(Member {
            id,
            peer_key: crate::room::LOCAL_KEY.into(),
            user,
            device: crate::account::my_label(),
            admin: false,
            keyboard: false,
            wants_keyboard: false,
            joined: store::now_secs(),
            guest: false,
            friend: false,
            ident: String::new(),
            pcs: crate::account::my_pc_count().max(1),
            spectator: false,
            muted: false,
            relay: relay_tx,
            stop: stop.clone(),
            kick: Default::default(),
            ask: ask_tx,
        });
        win::hotkeys::start();
        // (si ya había alguien conectado, el dueño manda en su PC)
        let _ = room.apply(None, &crate::room::RoomCmd::Admin { id });
        let _ = room.apply(None, &crate::room::RoomCmd::Keyboard { id });
        crate::update::BUSY_HOST.store(true, Ordering::SeqCst);
crate::registro::begin(crate::registro::Side::Host);
        info!("sesión local empezada");
        *l = Some(LocalSession { id, stop, asks, pending: Vec::new(), relay });
    }

    /// Termina la sesión local: los que se habían unido salen también.
    pub fn local_stop(&self) {
        let Some(l) = LOCAL.lock().unwrap().take() else { return };
        win::hotkeys::stop();
        for a in l.pending {
            let _ = a.reply.send(false);
        }
        let rec = {
            let mut room = self.active.lock().unwrap();
            for m in room.members.iter().filter(|m| m.id != l.id) {
                *m.kick.lock().unwrap() = Some("el dueño del PC ha terminado la sala".into());
                m.stop.store(true, Ordering::SeqCst);
            }
            room.remove(l.id);
            win::pads_host::keep_only(&room.occupied());
            room.is_empty().then(|| crate::profile::RoomRec { start: room.started, end: store::now_secs(), players: room.players_seen.clone(), games: room.games_seen.clone(), played: Some(room.clock.secs()) })
        };
        if let Some(r) = rec {
            if r.players.len() > 1 {
                crate::profile::add_room_history(r);
            }
            crate::account::drop_codes();
            crate::update::BUSY_HOST.store(false, Ordering::SeqCst);
crate::registro::end(crate::registro::Side::Host);
        }
        info!("sesión local terminada");
        crate::ui::wake_ui();
    }

    /// Id del dueño en la partida (None = no hay sesión local).
    pub fn local_id(&self) -> Option<u32> {
        let stopped = LOCAL.lock().unwrap().as_ref().map(|l| (l.id, l.stop.load(Ordering::SeqCst)));
        match stopped {
            // (cortada desde fuera: PC bloqueado, etc.)
            Some((_, true)) => {
                self.local_stop();
                None
            }
            Some((id, false)) => Some(id),
            None => None,
        }
    }

    /// El dueño escribe en el chat de la partida.
    pub fn local_chat(&self, text: &str) -> Result<(), String> {
        let id = self.local_id().ok_or("no hay sesión")?;
        self.active.lock().unwrap().post_chat(id, text)
    }

    /// Chat de la partida: (de quién, texto).
    pub fn chat_lines(&self) -> Vec<(String, String)> {
        if let Some(l) = LOCAL.lock().unwrap().as_ref() {
            while l.relay.try_recv().is_ok() {} // (lo que le llega al dueño ya está en `chat`)
        }
        self.active
            .lock()
            .unwrap()
            .chat
            .iter()
            .filter_map(|j| serde_json::from_str::<serde_json::Value>(j).ok())
            .map(|v| (v["from"].as_str().unwrap_or("").to_string(), v["text"].as_str().unwrap_or("").to_string()))
            .collect()
    }

    /// Quien pide unirse (el dueño es el admin): (id, «usuario · PC»).
    pub fn join_asks(&self) -> Vec<(u32, String)> {
        let mut l = LOCAL.lock().unwrap();
        let Some(l) = l.as_mut() else { return Vec::new() };
        while let Ok(a) = l.asks.try_recv() {
            l.pending.push(a);
        }
        // (las que ya caducaron al otro lado no molestan: su respuesta no llega a nadie)
        l.pending.retain(|a| a.at.elapsed() < Duration::from_secs(120));
        l.pending.iter().map(|a| (a.id, if a.user.is_empty() || a.user == a.device { a.device.clone() } else { format!("{} · {}", a.user, a.device) })).collect()
    }

    pub fn answer_ask(&self, id: u32, ok: bool) {
        if let Some(l) = LOCAL.lock().unwrap().as_mut() {
            if let Some(i) = l.pending.iter().position(|a| a.id == id) {
                let _ = l.pending.remove(i).reply.send(ok);
            }
        }
    }

    /// ¿Están bloqueados los mandos de los demás?
    pub fn pads_locked(&self) -> bool {
        self.active.lock().unwrap().pads_locked
    }

    /// Orden del dueño del PC2 sobre la sala (puede todo).
    pub fn room_cmd(&self, cmd: &crate::room::RoomCmd) -> Result<(), String> {
        let applied = self.active.lock().unwrap().apply(None, cmd)?;
        apply_room_effect(applied);
        Ok(())
    }
}

/// Arranca el host (compartir este PC): registro en el servidor, emparejamientos y sesiones.
/// `approver(nombre, huella)` decide los emparejamientos.
pub fn start(monitor: usize, approver: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> Result<HostHandle> {
    migrate_legacy_clients();
    let instance = single_instance()?;
    // El apartamento MTA de COM vive mientras viva Puente: si no, al acabar todas las sesiones
    // Windows descarga la captura de ventanas y la siguiente sesión usaría una fábrica ya
    // descargada (acceso inválido en el hilo de captura).
    unsafe {
        let _ = windows::Win32::System::Com::CoIncrementMTAUsage();
    }
    let approver: Arc<dyn Fn(&str, &str) -> bool + Send + Sync> = Arc::from(approver);
    win::high_res_timer();
    win::firewall::ensure_in_background();
    if !win::desktop::is_agent() {
        win::autostart::check_in_background();
    }
    // Pantallas: si Puente se cerró de golpe con la pantalla virtual puesta, se restauran; y si se
    // cierra esta ventana, también.
    vdisplay::restore_pending();
    win::library::warm_up();
    if !win::desktop::is_agent() {
        crate::xp::start_tracker();
    }
    // Vigila el juego abierto (también los abiertos aquí mismo, sin nadie conectado): tiempo jugado.
    std::thread::Builder::new().name("juegos".into()).spawn(|| loop {
        // (aquí y no en el bucle de la sesión: recorrer los procesos tarda 40-500 ms y mientras
        // tanto los mandos de los jugadores esperaban: delay)
        let _ = win::library::tick();
        std::thread::sleep(Duration::from_secs(1));
    })?;
    // Prioridad alta en la CPU: el juego no debe frenar el envío del vídeo.
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, HIGH_PRIORITY_CLASS, SetPriorityClass};
        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
    }
    unsafe {
        unsafe extern "system" fn on_close(_: u32) -> windows::core::BOOL {
            vdisplay::restore_pending();
            windows::core::BOOL(0)
        }
        let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(Some(on_close), true);
    }
    // (con el monitor apagado o suspendido Windows no da ninguna pantalla: antes aquí se cerraba y el
    // PC salía como apagado; ahora se sigue en línea y la pantalla se despierta al conectarse alguien)
    let monitors = capture::monitors().unwrap_or_default();
    if monitors.is_empty() {
        warn!("ahora no hay ningún monitor activo (¿apagado o suspendido?): sigo en línea y lo despierto al conectarse alguien");
    }
    for (i, m) in monitors.iter().enumerate() {
        info!("monitor {}: {} {}x{} (conectado a {})", i + 1, m.name, m.width, m.height, m.gpu);
    }
    anyhow::ensure!(monitors.is_empty() || monitor < monitors.len(), "el monitor {} no existe", monitor);
    drop(monitors);

    let store = Store::open()?;
    let identity = store.identity()?;
    let host_id = identity.host_id()?;
    let active: Arc<Mutex<Room>> = Arc::new(Mutex::new(Room::default()));

    let ctx = Arc::new(HostCtx {
        store: Store::open()?,
        identity: identity.clone(),
        server: ServerInfo::default(),
        guard: Mutex::new(Guard::default()),
        pairing: Mutex::new(None),
        approver: {
            let a = approver.clone();
            Box::new(move |n: &str, h: &str| a(n, h))
        },
        on_connected: {
            let (active, monitor) = (active.clone(), monitor);
            Box::new(move |c: Connected| {
                let stop = Arc::new(AtomicBool::new(false));
                let kick: Arc<Mutex<Option<String>>> = Default::default();
                let (ask_tx, ask_rx) = mpsc::channel();
                let (relay_tx, relay_rx) = mpsc::channel();
                let cfg = peer_cfg(&c.peer_key);
                // (la cuenta, no el nombre que enseña en su perfil: con ella se buscan su foto, su marco
                // y se numeran los PCs del mismo usuario)
                let user = crate::account::owner(&c.peer_key).map(|o| o.0)
                    .or_else(|| crate::account::guest(&c.peer_key).map(|g| g.shown_user()).filter(|u| !u.is_empty()))
                    .or_else(|| cfg.as_ref().and_then(|p| p.profile_name.clone()))
                    .unwrap_or_default();
                let device = cfg.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| c.peer_name.clone());
                // (un PC de mi cuenta nunca entra como invitado, aunque quede una invitación vieja)
                if crate::account::owner(&c.peer_key).is_some() {
                    crate::account::forget_guest(&c.peer_key);
                }
                let guest = crate::account::guest(&c.peer_key);
                let admission = guest.as_ref().map(|g| g.admission);
                if cfg.is_none() {
                    warn!("conexión descartada: mientras entraba se ha quedado sin permiso");
                    return;
                }
                let (my_id, first_in_room) = {
                    let mut room = active.lock().unwrap();
                    // (desde que se le aceptó han podido pasar dos minutos: se mira otra vez)
                    let back = room.by_key(&c.peer_key).is_some();
                    let why = match &guest {
                        Some(_) if room.is_empty() => Some("la sala ya ha terminado"),
                        Some(g) if room.banned.contains(&g.device_id) || room.banned.contains(&c.peer_key) => Some("está bloqueado en esta sala"),
                        _ if room.closed && !back && !room.is_empty() => Some("la sala está cerrada"),
                        _ => None,
                    };
                    if let Some(why) = why {
                        info!("«{}» no llega a entrar: {why}", c.peer_name);
                        return;
                    }
                    SALA_GEN.fetch_add(1, Ordering::SeqCst);
                    let first = room.members.iter().all(|m| m.peer_key == c.peer_key);
                    room.max = crate::profile::profile_cached().room_max;
                    let id = room.next_id();
                    room.add(Member {
                        id,
                        peer_key: c.peer_key.clone(),
                        user,
                        device,
                        admin: false,
                        keyboard: false,
                        wants_keyboard: false,
                        joined: store::now_secs(),
                        guest: guest.is_some(),
                        friend: guest.as_ref().is_some_and(|g| g.friend_name().is_some()),
                        ident: guest.as_ref().map(|g| g.device_id.clone()).unwrap_or_default(),
                        pcs: guest.as_ref().map(|g| g.pcs).or(crate::account::owner(&c.peer_key).map(|o| o.2)).unwrap_or(1),
                        spectator: guest.as_ref().is_some_and(|g| g.spectator),
                        muted: false,
                        relay: relay_tx,
                        stop: stop.clone(),
                        kick: kick.clone(),
                        ask: ask_tx,
                    });
                    (id, first)
                };
                println!("  Conectado: «{}».", c.peer_name);
                let active = active.clone();
                let key = c.peer_key.clone();
                let shown = cfg.as_ref().map(|p| p.shown_name().to_string()).unwrap_or_else(|| c.peer_name.clone());
                if !crate::profile::profile_cached().notif_off.iter().any(|k| k == "conexion") {
                    win::toast::show(&format!("conexion:{shown}"), "Bridge;Gate", &if first_in_room { format!("«{shown}» se ha conectado a este PC") } else { format!("«{shown}» se ha unido a la sala") }, &[]);
                }
                // Relevo del agente: el PC se acaba de desbloquear para este PC1.
                if !win::desktop::is_agent() && store::service_enabled() {
                    if store::take_marker("rebloquear.json", &key, 120).is_some() {
                        RELOCK.store(true, Ordering::SeqCst);
                    }
                    if let Some(id) = store::take_marker("pendiente.json", &key, 120) {
                        info!("abro el juego que se pidió con el PC bloqueado");
                        std::thread::spawn(move || win::library::launch_from(&id, true));
                    }
                }
                let _ = std::thread::Builder::new().name("sesion".into()).spawn(move || {
                    crate::update::BUSY_HOST.store(true, Ordering::SeqCst);
crate::registro::begin(crate::registro::Side::Host);
                    let start = store::now_secs();
                    let _ = win::library::take_session_games();
                    let prof = crate::profile::profile();
                    // (con el dueño jugando aquí mismo, ni pantalla de privacidad ni silencio)
                    let local = active.lock().unwrap().by_key(crate::room::LOCAL_KEY).is_some();
                    let _privacy = if prof.privacy_screen && !local { win::privacy::show() } else { None };
                    let _mute = if prof.mute_remote && !local { win::audio::MuteGuard::new() } else { None };
                    let link = RoomLink { room: active.clone(), id: my_id, kick, asks: ask_rx, relay: relay_rx, first: first_in_room };
                    if let Err(e) = serve(c, monitor, stop, link) {
                        error!("sesión: {e:#}");
                    }
                    // ¿Quedan más jugadores? Entonces el juego y el PC siguen como están.
                    let (empty, rec) = {
                        let mut room = active.lock().unwrap();
                        room.remove(my_id);
                        // (fuera los mandos guardasitio de huecos que ya no tienen jugador)
                        win::pads_host::keep_only(&room.occupied());
                        let rec = room.is_empty().then(|| crate::profile::RoomRec { start: room.started, end: store::now_secs(), players: room.players_seen.clone(), games: room.games_seen.clone(), played: Some(room.clock.secs()) });
                        (room.is_empty(), rec)
                    };
                    // historial de partidas de este PC (al salir el último)
                    if let Some(r) = rec.filter(|r| !win::desktop::is_agent() && r.end > r.start) {
                        crate::profile::add_room_history(r);
                    }
                    if let Some(n) = admission {
                        crate::account::end_guest(&key, n);
                    }
                    if empty {
                        crate::account::drop_codes(); // (los códigos de la partida dejan de valer)
                    }
                    // Al desconectarse el PC1, su juego se cierra. Si solo se perdió la conexión, se
                    // espera un minuto por si vuelve (el PC1 reconecta solo).
                    let bye = SESSION_BYE.with(|b| b.replace(false));
                    if empty {
                        win::kbd::restore();
                        if bye {
                            win::library::close_remote();
                        }
                        if RELOCK.swap(false, Ordering::SeqCst) && !BYE_RECONNECT.load(Ordering::SeqCst) {
                            lock_pc();
                        }
                        if !bye {
                            let active2 = active.clone();
                            let gen0 = SALA_GEN.load(Ordering::SeqCst);
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_secs(60));
                                // (si entretanto volvió alguien, este aviso ya no cuenta: el suyo será otro)
                                if SALA_GEN.load(Ordering::SeqCst) == gen0 && active2.lock().unwrap().is_empty() {
                                    win::library::close_remote();
                                }
                            });
                        }
                        crate::update::BUSY_HOST.store(false, Ordering::SeqCst);
crate::registro::end(crate::registro::Side::Host);
                    }
                    crate::profile::add_history(crate::profile::SessionRec {
                        key: key.clone(),
                        name: shown.clone(),
                        start,
                        end: store::now_secs(),
                        games: win::library::take_session_games(),
                    });
                    println!("  Sesión terminada: «{shown}».");
                });
            })
        },
        can_connect: {
            let active = active.clone();
            let approver = approver.clone();
            Box::new(move |key: &str| {
                // sin permisos (bloqueado, nivel sin «entrar» o desconocido): fuera. Antes `?`
                // devolvía None, que aquí significa «aceptar».
                let legacy = || Store::open().ok()?.clients().ok()?.into_iter().find(|c| c.noise_public == key);
                // Invitado de la partida con el PC bloqueado: el agente enseñaría la pantalla
                // entera (bloqueo/escritorio), no un juego. No se admite; que lo desbloquee antes.
                if win::desktop::is_agent() && crate::account::guest(key).is_some_and(|g| g.invited) {
                    info!("invitado rechazado: el PC está bloqueado (el servicio no admite invitados)");
                    return Some(agent_no_guests().into());
                }
                let Some(c) = peer_cfg(key) else {
                    if legacy().is_some() {
                        info!("conexión rechazada: emparejamiento antiguo por contraseña");
                        return Some("el emparejamiento con contraseña ya no se usa: entra con tu cuenta, con una invitación o con un código".into());
                    }
                    info!("conexión rechazada: sin permiso para entrar");
                    return Some("no tienes permiso para entrar en este PC".into());
                };
                // (este PC está jugando en otro: no se le puede usar a la vez)
                if crate::update::BUSY_CLIENT.load(Ordering::SeqCst) {
                    info!("conexión de «{}» rechazada: este PC está en otra sesión", c.shown_name());
                    return Some("ese PC está ahora jugando en otro PC: no se puede entrar".into());
                }
                if win::desktop::is_agent() && !c.locked {
                    info!("conexión de «{}» rechazada: sin permiso con el PC bloqueado", c.shown_name());
                    return Some("el PC2 está bloqueado y no tienes permiso para entrar así (pídeselo a su dueño)".into());
                }
                // Vigía (PC desbloqueado pero sin el Puente del usuario): el agente enseñaría el
                // escritorio entero. Sin permiso de escritorio, no se entra: se abre el Puente del
                // usuario (que solo enseña el juego) y se vuelve a conectar en unos segundos.
                if win::desktop::is_agent() && win::service::watch_mode() && !c.desktop {
                    VIGIA_PIDE.store(true, Ordering::SeqCst);
                    info!("conexión de «{}» en vigía sin permiso de escritorio: abro el Puente del usuario", c.shown_name());
                    return Some("Bridge;Gate se está abriendo en ese PC: vuelve a conectar en unos segundos".into());
                }
                if let Some(why) = locked_without_agent() {
                    info!("conexión de «{}» rechazada: {why}", c.shown_name());
                    return Some(why);
                }
                if let Some(why) = access_denied(&c, 0) {
                    info!("conexión de «{}» rechazada: {why}", c.shown_name());
                    return Some(why);
                }
                // «#entrar»: no es un emparejamiento, es permiso para esta conexión
                let own_direct = crate::account::owner(key).is_some() && crate::profile::profile_cached().own_pcs_direct;
                if c.ask_each_time && !own_direct && !approver(c.shown_name(), "#entrar") {
                    return Some("el dueño de este PC no ha aceptado la conexión".into());
                }
                // Ya hay alguien jugando: ¿puede unirse a la partida?
                let prof = crate::profile::profile();
                let guest = crate::account::guest(key);
                let (mode, admin_ask) = {
                    let room = active.lock().unwrap();
                    if room.is_empty() && guest.is_some() {
                        return Some("ahora no hay ninguna sala abierta en ese PC".into());
                    }
                    if guest.as_ref().is_some_and(|g| room.banned.contains(&g.device_id)) || room.banned.contains(key) {
                        return Some("te han bloqueado en esta sala".into());
                    }
                    if room.is_empty() || room.by_key(key).is_some() {
                        return None;
                    }
                    if win::desktop::is_agent() || !c.multi {
                        return Some(format!("el PC2 ya está en uso por «{}»", room.labels()));
                    }
                    if let Err(why) = room.can_join_as(key, prof.room_max, guest.as_ref().is_some_and(|g| g.spectator), prof.room_spectators) {
                        info!("«{}» no puede unirse: {why}", c.shown_name());
                        return Some(why);
                    }
                    // (Accesos: «Hasta N jugadores» para esta persona)
                    if !guest.as_ref().is_some_and(|g| g.spectator) && room.player_count() + 1 > c.multi_max as usize {
                        info!("«{}» no puede unirse: su máximo es de {} jugadores", c.shown_name(), c.multi_max);
                        return Some(format!("en este PC solo puedes jugar en salas de hasta {} jugadores", c.multi_max));
                    }
                    // quién puede entrar en las salas (Compartir): con código / amigos (mis PCs siempre)
                    // (la invitación de la partida no es un código: vale aunque los códigos estén cerrados)
                    if guest.as_ref().is_some_and(|g| !g.invited) && !prof.room_codes {
                        return Some("en este PC no se entra con código ahora".into());
                    }
                    if guest.is_none() && crate::account::owner(key).is_none() && !prof.room_friends {
                        return Some("en este PC ahora solo se entra con código".into());
                    }
                    // (por invitación ya está aprobado por quien invitó)
                    // (por invitación, o si es uno de mis PCs, sin aprobación)
                    let direct = guest.as_ref().is_some_and(|g| g.invited) || (crate::account::owner(key).is_some() && prof.own_pcs_direct);
                    (if direct { 0 } else { prof.room_approval }, room.admin().map(|a| a.ask.clone()))
                };
                let label = match c.profile_name.as_deref() {
                    Some(u) if u != c.name => format!("{u} · {}", c.name),
                    _ => c.shown_name().to_string(),
                };
                let ok = match mode {
                    0 => true,
                    2 => approver(&label, "#unirse"),
                    _ => match admin_ask {
                        Some(tx) => {
                            let (rtx, rrx) = mpsc::channel();
                            let id = active.lock().unwrap().next_id();
                            let ask = crate::room::JoinAsk { id, user: c.profile_name.clone().unwrap_or_default(), device: c.name.clone(), reply: rtx, at: Instant::now() };
                            tx.send(ask).is_ok() && rrx.recv_timeout(Duration::from_secs(120)).unwrap_or(false)
                        }
                        None => false,
                    },
                };
                if !ok {
                    info!("«{label}» no ha sido aceptado en la partida");
                    return Some(if mode == 2 { "el dueño del PC no te ha dejado entrar en la sala".into() } else { "el admin de la sala no te ha dejado entrar".into() });
                }
                info!("«{label}» se une a la partida");
                None
            })
        },
        force_relay: false,
        should_serve: Box::new(should_serve),
    });
    // Si este proceso deja de atender (PC bloqueado → agente), las sesiones en curso se cierran
    // pidiendo al PC1 que vuelva a conectar (lo atenderá el agente, y al revés).
    if !win::desktop::is_agent() {
        crate::account::set_config_hook(apply_remote_config);
    }
    // (también el agente: con Puente cerrado, el vigía publica los datos para conectar)
    {
        // lo que ven mis amigos: a qué se juega aquí y cuántos hay
        let active = active.clone();
        let identity_for_status = identity.clone();
        // (eco para que mis otros PCs midan el ping por la red local)
        crate::latencia::start_echo();
        std::thread::Builder::new().name("estado".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_secs(3));
            let st = win::library::status();
            let (n, labels, local) = {
                let mut r = active.lock().unwrap();
                // (para el historial: a qué se juega en esta partida)
                if !r.is_empty() && matches!(st.state.as_str(), "abriendo" | "jugando") && !st.name.is_empty() && !r.games_seen.contains(&st.name) {
                    r.games_seen.push(st.name.clone());
                }
                let playing = !r.is_empty() && st.state == "jugando";
                r.clock.tick(playing);
                (r.members.len(), r.labels(), r.by_key(crate::room::LOCAL_KEY).is_some())
            };
            let away = crate::update::BUSY_CLIENT.load(Ordering::SeqCst);
            let prof = crate::profile::profile_cached();
            let game = if matches!(st.state.as_str(), "abriendo" | "jugando") { st.name } else { String::new() };
            // (datos para que mis otros PCs se conecten, y las MACs para encenderlo)
            let join = crate::account::JoinInfo::new(&identity_for_status, &crate::account::my_label(), &game).ok().and_then(|j| serde_json::to_string(&j).ok()).unwrap_or_default();
            let json = serde_json::json!({ "pc": crate::account::my_label(), "game": game, "players": n, "max": prof.room_max, "who": labels, "join": join, "macs": my_macs(), "local": local, "away": away, "cerrado": win::desktop::is_agent() && win::service::watch_mode(), "hw": win::hw::status(), "lan": crate::latencia::local_ip(), "srv": crate::latencia::server_rtt() }).to_string();
            crate::account::publish_status(&json);
        })?;
    }
    {
        let active = active.clone();
        std::thread::Builder::new().name("relevo".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(250));
            // Recién desbloqueado para abrir un juego: abrirlo ya, sin esperar a que el PC1 reconecte.
            if !win::desktop::is_agent() && store::marker_age("pendiente.json").is_some() && !win::desktop::session_locked() {
                if let Some(id) = store::take_any_marker("pendiente.json", 120) {
                    info!("abro el juego que se pidió con el PC bloqueado");
                    win::library::launch_from(&id, true);
                }
            }
            if !should_serve() {
                let room = active.lock().unwrap();
                if !room.is_empty() {
                    BYE_RECONNECT.store(true, Ordering::SeqCst);
                    room.stop_all();
                }
            } else if !win::desktop::is_agent() {
                // (en el agente no: su aviso de «reconecta» al cerrarse se borraría aquí)
                BYE_RECONNECT.store(false, Ordering::SeqCst);
            }
            // Puente desbloqueó el PC para un PC1 que luego no ha vuelto: bloquearlo otra vez.
            if !win::desktop::is_agent() && active.lock().unwrap().is_empty() && store::marker_age("rebloquear.json").is_some_and(|a| a > 30) {
                store::clear_marker("rebloquear.json");
                store::clear_marker("pendiente.json");
                if !win::desktop::session_locked() {
                    lock_pc();
                }
            }
        })?;
    }
    store.export_for_service();
    if store::service_enabled() && !win::desktop::is_agent() {
        // copia de la biblioteca para el agente (la ve el PC1 con el PC bloqueado)
        std::thread::spawn(|| {
            let (v, all) = win::library::list_for(&[]);
            store::export_library(v, &all);
        });
    }
    {
        let active = active.clone();
        crate::update::host_background(move || active.lock().unwrap().is_empty() && crate::update::idle(), vdisplay::restore_pending);
    }
    {
        let ctx = ctx.clone();
        std::thread::Builder::new().name("señalización".into()).spawn(move || connect::run_host(ctx))?;
    }

    spawn_wake_thread(active.clone(), host_id.clone());
    Ok(HostHandle { ctx, active, name: identity.name.clone(), host_id, _instance: instance })
}

pub fn run(args: HostArgs) -> Result<()> {
    if args.background {
        unsafe {
            let _ = windows::Win32::System::Console::FreeConsole();
        }
    }
    let approval: Arc<Mutex<Option<Approval>>> = Arc::new(Mutex::new(None));
    let approver: Box<dyn Fn(&str, &str) -> bool + Send + Sync> = {
            let approval = approval.clone();
            let background = args.background;
            Box::new(move |name: &str, huella: &str| {
                if background {
                    let ok = if huella == "#entrar" {
                        win::tray::ask("Bridge;Gate", &format!("«{name}» quiere jugar en este PC ahora.\n\n¿Dejarle entrar?"))
                    } else if huella == "#unirse" {
                        win::tray::ask("Bridge;Gate", &format!("«{name}» quiere unirse a la sala.\n\n¿Dejarle entrar?"))
                    } else {
                        win::tray::ask(
                            "Bridge;Gate — emparejar",
                            &format!("El PC «{name}» quiere emparejarse con este PC.\n\nHuella: {huella}\nComprueba que coincide con la que muestra ese PC.\n\n¿Aceptar?"),
                        )
                    };
                    info!("emparejamiento con «{name}» {}", if ok { "aceptado" } else { "rechazado" });
                    return ok;
                }
                let (tx, rx) = mpsc::channel();
                *approval.lock().unwrap() = Some((name.to_string(), huella.to_string(), tx));
                println!();
                println!("  >>> El PC «{name}» quiere emparejarse (huella {huella}).");
                println!("  >>> Comprueba que la huella coincide con la que muestra ese PC.");
                println!("  >>> ¿Aceptar? escribe s (sí) o n (no) y pulsa Enter:");
                let ok = rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false);
                *approval.lock().unwrap() = None;
                println!("  {}", if ok { "Emparejamiento aceptado." } else { "Emparejamiento rechazado." });
                ok
            })
        };
    let h = start(args.monitor, approver)?;
    let (ctx, active, store) = (h.ctx.clone(), h.active.clone(), Store::open()?);
    let identity = store.identity()?;
    let host_id = h.host_id.clone();
    println!();
    println!("  ┌──────────────────────────────────────────────────┐");
    println!("  │  BRIDGE;GATE · modo host (PC2)                    │");
    println!("  │  Nombre: {:<40}│", identity.name);
    println!("  │  ID de este PC: {:<33}│", host_id);
    println!("  └──────────────────────────────────────────────────┘");
    if args.background {
        return tray_loop(ctx, active, &identity.name, &host_id);
    }
    print_help();

    // Consola de órdenes.
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        line.clear();
        if stdin.read_line(&mut line)? == 0 {
            // Sin consola (p. ej. lanzado en segundo plano): seguir sirviendo.
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
        let cmd = line.trim().to_lowercase();
        if let Some((_, _, tx)) = &*approval.lock().unwrap() {
            let _ = tx.send(matches!(cmd.as_str(), "s" | "si" | "sí" | "y"));
            continue;
        }
        match cmd.as_str() {
            "" => {}
            "e" => {
                let code = ctx.new_pairing_code();
                println!("  Código de emparejamiento: {code}  (un solo uso, caduca en 5 minutos)");
                println!("  En el otro PC: Bridge;Gate → 3) Emparejar, con el ID {host_id} y este código.");
            }
            "l" => {
                let clients = ctx.store.clients()?;
                if clients.is_empty() {
                    println!("  No hay ningún PC emparejado.");
                }
                for (i, c) in clients.iter().enumerate() {
                    println!("  {}) {}  (huella {})", i + 1, c.name, store::huella(&c.noise_public));
                }
            }
            c if c.starts_with('r') => {
                let n: usize = c[1..].trim().parse().unwrap_or(0);
                let mut clients = ctx.store.clients()?;
                if n == 0 || n > clients.len() {
                    println!("  Uso: r <número> (mira la lista con l)");
                    continue;
                }
                let removed = clients.remove(n - 1);
                ctx.store.save_clients(&clients)?;
                active.lock().unwrap().stop_key(&removed.noise_public);
                println!("  Permiso retirado a «{}». Tendrá que volver a emparejarse.", removed.name);
            }
            "j" => {
                let (_, games) = win::library::list();
                if games.is_empty() {
                    println!("  No se ha encontrado ningún juego (Steam, Epic, GOG, Ubisoft). Añade uno con: a <ruta del .exe> [nombre]");
                }
                for (i, g) in games.iter().enumerate() {
                    println!("  {:>3}) {}  ({})", i + 1, g.name, g.source);
                }
                let c = win::library::customs();
                if !c.is_empty() {
                    println!("  Personalizados (borrar con «b N»):");
                    for (i, g) in c.iter().enumerate() {
                        println!("    {}) {}  {}", i + 1, g.name, g.exe);
                    }
                }
            }
            c if c.starts_with("a ") => {
                // a <ruta del exe> [nombre]   (la ruta puede ir entre comillas)
                let rest = line.trim()[2..].trim();
                let (exe, name) = if let Some(r) = rest.strip_prefix('"') {
                    match r.split_once('"') {
                        Some((e, n)) => (e.to_string(), n.trim().to_string()),
                        None => (r.to_string(), String::new()),
                    }
                } else {
                    match rest.to_lowercase().find(".exe") {
                        Some(i) => (rest[..i + 4].to_string(), rest[i + 4..].trim().to_string()),
                        None => (rest.to_string(), String::new()),
                    }
                };
                let path = std::path::Path::new(&exe);
                if !path.is_file() {
                    println!("  No existe el archivo «{exe}».");
                    continue;
                }
                let name = if name.is_empty() { path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { name };
                let mut list = win::library::customs();
                list.push(win::library::Custom { name: name.clone(), exe, args: String::new() });
                win::library::save_customs(&list)?;
                println!("  Añadido «{name}» a la biblioteca.");
            }
            c if c.starts_with("o ") => {
                let n: usize = c[2..].trim().parse().unwrap_or(0);
                let (_, games) = win::library::list();
                match games.get(n.wrapping_sub(1)) {
                    Some(g) => {
                        win::library::hide(&g.id);
                        println!("  Ocultado «{}» (v = ver los ocultos).", g.name);
                    }
                    None => println!("  Uso: o <número> (mira la lista con j)"),
                }
            }
            "v" => {
                let h = win::library::hidden();
                if h.is_empty() {
                    println!("  No hay juegos ocultos.");
                }
                for (i, (_, n)) in h.iter().enumerate() {
                    println!("  {}) {}", i + 1, n);
                }
                if !h.is_empty() {
                    println!("  «v N» vuelve a mostrar el N.");
                }
            }
            c if c.starts_with("v ") => match win::library::unhide(c[2..].trim().parse().unwrap_or(0)) {
                Some(n) => println!("  «{n}» vuelve a la biblioteca."),
                None => println!("  Uso: v <número> (mira los ocultos con v)"),
            },
            c if c.starts_with("b ") => {
                let n: usize = c[2..].trim().parse().unwrap_or(0);
                let mut list = win::library::customs();
                if n == 0 || n > list.len() {
                    println!("  Uso: b <número> (mira la lista con j)");
                    continue;
                }
                let g = list.remove(n - 1);
                win::library::save_customs(&list)?;
                println!("  Quitado «{}».", g.name);
            }
            "x" => {
                let room = active.lock().unwrap();
                if !room.is_empty() {
                    println!("  Desconectando a «{}»…", room.labels());
                    room.stop_all();
                }
            }
            _ => print_help(),
        }
    }
}

/// Modo segundo plano: icono en la bandeja con lo esencial.
fn tray_loop(ctx: Arc<HostCtx>, active: Arc<Mutex<Room>>, name: &str, host_id: &str) -> Result<()> {
    const PAIR: u32 = 1;
    const DISCONNECT: u32 = 2;
    const OPEN: u32 = 3;
    const EXIT: u32 = 4;
    let (name, host_id) = (name.to_string(), host_id.to_string());
    let tip = format!("Bridge;Gate · PC2 «{name}»");
    let menu = {
        let active = active.clone();
        let (name, host_id) = (name.clone(), host_id.clone());
        move || {
            let playing = Some(active.lock().unwrap().labels()).filter(|l| !l.is_empty());
            vec![
                (100, format!("Bridge;Gate · «{name}» · {host_id}"), false),
                (101, match &playing { Some(p) => format!("Jugando: «{p}»"), None => "Esperando conexiones".into() }, false),
                (0, String::new(), false),
                (PAIR, "Emparejar un PC nuevo…".into(), true),
                (DISCONNECT, "Desconectar la sesión".into(), playing.is_some()),
                (OPEN, "Abrir Bridge;Gate".into(), true),
                (0, String::new(), false),
                (EXIT, "Salir (dejar de compartir)".into(), true),
            ]
        }
    };
    let click = move |id: u32| -> bool {
        match id {
            PAIR => {
                let code = ctx.new_pairing_code();
                win::tray::notify(
                    "Bridge;Gate — emparejar",
                    &format!("En el otro PC: Bridge;Gate → Emparejar.\n\nID de este PC:  {host_id}\nCódigo:  {code}\n\n(un solo uso, caduca en 5 minutos)"),
                );
            }
            DISCONNECT => active.lock().unwrap().stop_all(),
            OPEN => {
                if let Ok(exe) = std::env::current_exe() {
                    let _ = std::process::Command::new(exe).spawn();
                }
            }
            EXIT => {
                active.lock().unwrap().stop_all();
                std::thread::sleep(Duration::from_millis(500));
                vdisplay::restore_pending();
                return false;
            }
            _ => {}
        }
        true
    };
    win::tray::run(&tip, menu, click)?;
    std::process::exit(0);
}

fn print_help() {
    println!("  Órdenes: e = emparejar un PC nuevo · l = PCs emparejados · r N = retirar permiso al N");
    println!("           j = biblioteca de juegos · a <ruta .exe> [nombre] = añadir juego · b N = quitar el añadido N");
    println!("           o N = ocultar el juego N (no es un juego) · v = ver ocultos · v N = volver a mostrarlo");
    println!("           x = desconectar la sesión actual · cualquier otra cosa = esta ayuda");
}

/// Sirve el streaming a un PC1 ya autenticado, por la ruta encontrada.
/// Desfase de la hora local respecto a UTC (segundos).
fn local_offset_secs() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let mut d = (l.wHour as i64 * 60 + l.wMinute as i64) - (u.wHour as i64 * 60 + u.wMinute as i64);
    if l.wDay != u.wDay {
        // un día de diferencia (local por delante o por detrás)
        let ahead = (l.wDay > u.wDay && !(l.wDay > 27 && u.wDay == 1)) || (l.wDay == 1 && u.wDay > 27);
        d += if ahead { 1440 } else { -1440 };
    }
    d * 60
}

/// ¿Puede entrar (o seguir) ahora este PC1? Some(motivo) si no. `session_secs`: lo que lleva
/// la sesión actual.
fn access_denied(c: &store::PairedClient, session_secs: u64) -> Option<String> {
    if !crate::profile::profile_cached().sharing {
        return Some("el dueño ha dejado de compartir este PC".into());
    }
    let now = store::now_secs();
    if c.expires_at.is_some_and(|t| now >= t) {
        return Some("tu acceso de invitado ha caducado".into());
    }
    let off = local_offset_secs();
    let local = now as i64 + off;
    if let Some(w) = c.week.as_ref().filter(|w| w.len() == 7) {
        let day = &w[store::weekday(local) as usize];
        let minute = (local.rem_euclid(86_400) / 60) as u16;
        if !day.open_at(minute) {
            let today = if day.slots.is_empty() { "hoy no".to_string() } else { day.slots.iter().map(|(a, b)| format!("{}–{}", store::hhmm(*a), store::hhmm(*b))).collect::<Vec<_>>().join(", ") };
            return Some(format!("este PC no admite visitas ahora (hoy: {today})"));
        }
        if let Some(limit) = day.limit {
            let day_start = (local - local.rem_euclid(86_400) - off).max(0) as u64;
            let used: u64 = crate::profile::history().iter().filter(|r| r.key == c.noise_public && r.end > day_start).map(|r| r.end - r.start.max(day_start)).sum::<u64>() + session_secs.min(now.saturating_sub(day_start));
            if used >= limit as u64 * 60 {
                return Some(format!("ya has jugado tus {limit} min de hoy"));
            }
        }
        return None;
    }
    if !c.days.is_empty() && !c.days.contains(&store::weekday(local)) {
        const N: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
        let list: Vec<&str> = c.days.iter().filter_map(|d| N.get(*d as usize).copied()).collect();
        return Some(format!("hoy no se puede jugar (solo: {})", list.join(", ")));
    }
    if let Some(sch) = c.schedule {
        let hour = (local.rem_euclid(86_400) / 3600) as u8;
        if !store::in_schedule(hour, sch) {
            return Some(format!("solo se puede jugar de {} a {} h", sch.0, sch.1));
        }
    }
    if let Some(limit) = c.daily_limit_min {
        let day_start = (local - local.rem_euclid(86_400) - off).max(0) as u64;
        let used: u64 = crate::profile::history()
            .iter()
            .filter(|r| r.key == c.noise_public && r.end > day_start)
            .map(|r| r.end - r.start.max(day_start))
            .sum::<u64>()
            + session_secs.min(now.saturating_sub(day_start));
        if used >= limit as u64 * 60 {
            return Some(format!("ya has jugado tus {limit} min de hoy"));
        }
    }
    None
}

/// Apagar (1), reiniciar (2) o suspender (3) este PC dentro de unos segundos.
fn power_action(a: u8) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        vdisplay::restore_pending();
        match a {
            1 => {
                let _ = std::process::Command::new("shutdown").args(["/s", "/t", "0"]).spawn();
            }
            2 => {
                let _ = std::process::Command::new("shutdown").args(["/r", "/t", "0"]).spawn();
            }
            3 => unsafe {
                use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
                if let Ok(lib) = LoadLibraryW(windows::core::w!("powrprof.dll")) {
                    if let Some(f) = GetProcAddress(lib, windows::core::s!("SetSuspendState")) {
                        let f: unsafe extern "system" fn(u8, u8, u8) -> u8 = std::mem::transmute(f);
                        f(0, 0, 0);
                    }
                }
            },
            _ => {}
        }
    });
}

/// Al cerrar las sesiones, pedir al PC1 que vuelva a conectar.
static BYE_RECONNECT: AtomicBool = AtomicBool::new(false);
/// Agente de vigía (PC desbloqueado con Puente cerrado): al cerrarse, el PC1 sabe que se está
/// abriendo el Puente del usuario y espera más (BYE [2]).
static VIGIA: AtomicBool = AtomicBool::new(false);
/// (vigía) alguien sin permiso de escritorio quiso entrar: abrir el Puente del usuario.
static VIGIA_PIDE: AtomicBool = AtomicBool::new(false);
/// (agente) Por qué no entra un invitado de la partida: con el PC bloqueado solo se vería la
/// pantalla de bloqueo; de vigía (Puente cerrado) se está abriendo el del usuario.
fn agent_no_guests() -> &'static str {
    if win::service::watch_mode() {
        "Bridge;Gate se está abriendo en ese PC: pide que te vuelvan a invitar en unos segundos"
    } else {
        "ese PC está bloqueado y ahora solo se ve su pantalla de bloqueo: podrás entrar cuando quien te invitó lo desbloquee y te vuelva a invitar"
    }
}

/// (agente) Aviso a quien intenta invitar.
fn agent_no_invite() -> &'static str {
    if win::service::watch_mode() {
        "Bridge;Gate se está abriendo en este PC: vuelve a invitar en unos segundos, cuando se reconecte"
    } else {
        "este PC está bloqueado: desbloquéalo (escribe la contraseña de Windows) y vuelve a invitar. Con el PC bloqueado no pueden entrar invitados"
    }
}

/// ¿Atiende este proceso? El agente, siempre (el servicio decide cuándo existe); el Puente del
/// usuario cede mientras el PC está bloqueado si el servicio está instalado.
/// El agente se está cerrando: deja de atender ya.
static AGENT_QUITTING: AtomicBool = AtomicBool::new(false);

fn should_serve() -> bool {
    // (el PC2 de la autoprueba es otra identidad: atiende aunque el PC esté bloqueado con el agente del usuario)
    if std::env::var_os("PUENTE_AUTOPRUEBA_HOST").is_some() {
        return true;
    }
    if win::desktop::is_agent() {
        return !AGENT_QUITTING.load(Ordering::SeqCst);
    }
    !(win::desktop::session_locked() && win::desktop::agent_running())
}

/// Con el PC bloqueado y sin agente, el Puente normal no puede enseñar ni manejar la pantalla de
/// bloqueo (se vería negra y el ratón no respondería): mejor explicárselo al PC1.
fn locked_without_agent() -> Option<String> {
    if win::desktop::is_agent() || !win::desktop::session_locked() || win::desktop::agent_running() {
        return None;
    }
    Some(if store::service_enabled() {
        "el PC2 está bloqueado y el servicio de Bridge;Gate no responde (en el PC2, desmarca y vuelve a marcar «Poder entrar con este PC bloqueado» en Mis conexiones)".into()
    } else {
        "el PC2 está bloqueado: desbloquéalo, o activa en el PC2 «Poder entrar con este PC bloqueado o recién encendido» (Mis conexiones)".into()
    })
}

/// `puente --agente`: el host como SYSTEM para la pantalla de bloqueo / inicio de sesión.
pub fn run_agent() -> Result<()> {
    // (sin la copia de los datos del usuario no hay identidad: se crearía otra y otro ID)
    anyhow::ensure!(store::service_dir().join("identidad.bin").exists(), "falta la copia de los datos para el servicio (abre Bridge;Gate con tu usuario una vez)");
    let h = start(0, Box::new(|_: &str, _: &str| false))?;
    win::desktop::announce_agent();
    info!("agente listo: atiende mientras el PC esté bloqueado{}", if win::service::watch_mode() { " (ahora de vigía: Puente cerrado)" } else { "" });
    // Vigía (Puente del usuario cerrado): en cuanto alguien entra, se abre su Puente, que toma el
    // relevo (el servicio cierra este agente y el PC1 se reconecta solo).
    {
        let active = h.active.clone();
        std::thread::spawn(move || {
            let mut last: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let someone = !active.lock().unwrap().members.is_empty();
                let watch = win::service::watch_mode();
                // (si deja de serlo es porque ya está el Puente del usuario, y el valor de antes vale para
                // el BYE; o porque se ha bloqueado el PC y el agente atiende la pantalla de bloqueo)
                if watch {
                    VIGIA.store(true, Ordering::SeqCst);
                } else if win::desktop::session_locked() {
                    VIGIA.store(false, Ordering::SeqCst);
                }
                let asked = VIGIA_PIDE.swap(false, Ordering::SeqCst);
                if (someone || asked) && watch && last.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                    last = Some(Instant::now());
                    win::service::open_user_puente();
                }
            }
        });
    }
    let active = h.active.clone();
    win::service::wait_quit_signal(move || {
        info!("agente: el servicio pide cerrar (PC desbloqueado)");
        AGENT_QUITTING.store(true, Ordering::SeqCst); // deja el servidor libre para el Puente del usuario
        // el PC1 estaba aquí: al salir de sus juegos, el PC vuelve a bloquearse
        // (de vigía no: el PC no estaba bloqueado, solo Puente cerrado)
        if VIGIA.load(Ordering::SeqCst) {
            info!("agente: relevo de vigía, el Puente del usuario toma el sitio");
        } else if let Some(a) = active.lock().unwrap().first() {
            store::set_marker("rebloquear.json", &a.peer_key, "");
        }
        BYE_RECONNECT.store(true, Ordering::SeqCst);
        active.lock().unwrap().stop_all();
        std::thread::sleep(Duration::from_millis(300));
        std::process::exit(0);
    });
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

thread_local! {
    /// La sesión de este hilo terminó porque el PC1 se desconectó (no por perderse la conexión).
    static SESSION_BYE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Lo que une una sesión con la sala.
pub struct RoomLink {
    room: Arc<Mutex<Room>>,
    id: u32,
    kick: Arc<Mutex<Option<String>>>,
    asks: mpsc::Receiver<crate::room::JoinAsk>,
    /// Chat y voz de los demás para este jugador.
    relay: mpsc::Receiver<crate::room::Relay>,
    /// Fue el primero en entrar (solo él usa la pantalla virtual).
    first: bool,
}

/// Efectos de una orden sobre la sala que van más allá de la sala (ajustes del PC2).
fn apply_room_effect(a: crate::room::Applied) {
    use crate::room::Applied;
    match a {
        Applied::Max(m) => crate::profile::change(move |p| p.room_max = m),
        Applied::GuestsLaunch(on) => crate::profile::change(move |p| p.room_guests_launch = on),
        Applied::OthersInvite(on) => crate::profile::change(move |p| p.room_others_invite = on),
        Applied::MaxSpectators(m) => crate::profile::change(move |p| p.room_spectators = m),
        _ => {}
    }
}

/// Datos para entrar a la partida de este PC (los ve el invitado).
fn join_info() -> Result<crate::account::JoinInfo> {
    let id = Store::open()?.identity()?;
    let pc = crate::account::my_label();
    crate::account::JoinInfo::new(&id, &pc, &win::library::status().name)
}

/// Invitación para `to` → JSON para el PC1 que la pidió (la manda él a su amigo).
pub fn make_invite(to: &str, spectator: bool) -> Result<String> {
    let join = join_info()?;
    let token = crate::account::new_invite(to, spectator);
    info!("invitación creada para «{to}»");
    Ok(serde_json::json!({ "kind": "invite", "to": to, "token": token, "join": serde_json::to_string(&join)? }).to_string())
}

/// Código de partida → JSON con el código (para enseñarlo).
pub fn make_code(minutes: u32, uses: u32, password: &str, spectator: bool) -> Result<String> {
    let code = crate::account::new_code(minutes, uses, Some(password), &join_info()?, spectator)?;
    info!("código de partida creado ({minutes} min, {uses} personas, {})", if password.is_empty() { "sin contraseña" } else { "con contraseña" });
    Ok(serde_json::json!({ "kind": "code", "code": code, "minutes": minutes, "uses": uses, "password": !password.is_empty(), "spectator": spectator }).to_string())
}

/// Ajustes enviados desde otro PC de mi usuario (solo los que vengan).
fn apply_remote_config(json: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return };
    crate::profile::change(move |p| remote_config(p, &v));
}

fn remote_config(p: &mut crate::profile::Profile, v: &serde_json::Value) {
    if let Some(x) = v["room_max"].as_u64() {
        p.room_max = (x as u8).clamp(1, 8);
    }
    if let Some(x) = v["room_approval"].as_u64() {
        p.room_approval = (x as u8).min(2);
    }
    if let Some(x) = v["room_guests_launch"].as_bool() {
        p.room_guests_launch = x;
    }
    if let Some(x) = v["room_others_invite"].as_bool() {
        p.room_others_invite = x;
    }
    if let Some(x) = v["privacy_screen"].as_bool() {
        p.privacy_screen = x;
    }
    if let Some(x) = v["mute_remote"].as_bool() {
        p.mute_remote = x;
    }
    if let Some(x) = v["room_spectators"].as_u64() {
        p.room_spectators = (x as u8).min(16);
    }
    if let Some(x) = v["own_pcs_direct"].as_bool() {
        p.own_pcs_direct = x;
    }
}

/// Los emparejamientos del sistema antiguo (permisos por conexión) pasan a excepciones de esa
/// persona en el sistema de niveles (Compartir › Quién puede entrar) y se borran. Una sola vez.
pub fn migrate_legacy_clients() {
    let Ok(st) = Store::open() else { return };
    let Ok(old) = st.clients() else { return };
    if old.is_empty() {
        return;
    }
    let me = crate::account::my_name().unwrap_or_default();
    let mut p = crate::profile::profile();
    let mut moved = 0;
    for c in &old {
        let Some(user) = c.profile_name.clone().filter(|u| !u.is_empty() && !u.eq_ignore_ascii_case(&me)) else { continue };
        if p.access_ex.contains_key(&user) {
            continue;
        }
        p.access_ex.insert(
            user,
            crate::profile::PermsOver {
                blocked: false,
                desktop: Some(c.desktop),
                locked: Some(c.locked),
                multi: Some(c.multi),
                multi_max: None,
                power: Some(c.power),
                clipboard: Some(c.clipboard),
                files: Some(c.files),
                ask: Some(c.ask_each_time),
                schedule: Some(c.schedule),
                days: (!c.days.is_empty()).then(|| c.days.clone()),
                daily_min: Some(c.daily_limit_min),
                denied: (!c.denied_games.is_empty()).then(|| c.denied_games.clone()),
                week: c.week.clone(),
            },
        );
        moved += 1;
    }
    let _ = crate::profile::save_profile(&p);
    if st.save_clients(&[]).is_ok() {
        st.export_for_service();
        info!("permisos antiguos: {} conexiones pasadas a excepciones por persona ({} de ellas)", old.len(), moved);
    }
}

/// Ajustes de un PC1 emparejado (nombre, juegos permitidos, escritorio).
/// Registro: qué parte del bucle de la sesión tarda más (si se para, los mandos esperan).
struct Lento {
    last: Instant,
    worst: (&'static str, Duration),
}

impl Lento {
    fn mark(&mut self, what: &'static str) {
        let d = self.last.elapsed();
        if d > self.worst.1 {
            self.worst = (what, d);
        }
        self.last = Instant::now();
    }
}

fn peer_cfg(key: &str) -> Option<store::PairedClient> {
    use crate::profile::Level;
    // Permisos por niveles (Compartir este PC › Accesos): mis PCs, amigos, invitados con código;
    // con las excepciones de cada persona.
    let prof = crate::profile::profile_cached();
    let from = |device: String, user: String, p: crate::profile::Perms| store::PairedClient {
        name: device,
        noise_public: key.to_string(),
        password_hash: String::new(),
        paired_at: 0,
        alias: None,
        profile_name: Some(user),
        denied_games: p.denied,
        desktop: p.desktop,
        locked: p.locked,
        multi: p.multi,
        multi_max: p.multi_max,
        schedule: p.schedule,
        days: p.days,
        daily_limit_min: p.daily_min,
        expires_at: None,
        ask_each_time: p.ask,
        power: p.power,
        clipboard: p.clipboard,
        files: p.files,
        week: p.week,
    };
    // uno de mis PCs (misma cuenta), antes que un emparejamiento antiguo del mismo PC
    if let Some((user, device, _)) = crate::account::owner(key) {
        return crate::profile::effective(&prof, Level::Mine, &user).map(|p| from(device, user, p));
    }
    // invitado (jugar juntos): amigo o con código
    let g = crate::account::guest(key)?;
    // (quién es lo dice la identidad firmada de su PC, no el nombre que manda)
    let p = match g.friend_name() {
        // con invitación de la partida basta (solo para jugar en ella), aunque su nivel no entre
        Some(n) if g.invited => crate::profile::invited(&prof, Level::Friend, &n),
        Some(n) => crate::profile::effective(&prof, Level::Friend, &n),
        None => crate::profile::unverified(&prof, &g.user, g.invited),
    }?;
    Some(from(g.device.clone(), g.shown_user(), p))
}

fn serve(c: Connected, monitor: usize, stop_all: Arc<AtomicBool>, link: RoomLink) -> Result<()> {
    let c_key = c.peer_key.clone();
    let transport = c.transport.clone();
    let base_key = c.stream_secret;
    let mut session: Option<Session> = None;
    let mut version_warned = false;
    // (diagnóstico de tirones y mandos: ¿se para este bucle o no llegan los paquetes?)
    let (mut dg_at, mut dg_work, mut dg_pad_last, mut dg_pad_gap, mut dg_pad_gaps) = (Instant::now(), Duration::ZERO, None::<Instant>, Duration::ZERO, 0u32);
    let mut lento = Lento { last: Instant::now(), worst: ("", Duration::ZERO) };
    let mut dg_start = Instant::now();
    let mut mismatch_tx: Option<([u8; 32], Mutex<Crypto>)> = None;
    let mut buf = vec![0u8; 2048];
    let mut pending = c.first_packet.clone();
    let mut last_any = Instant::now();
    loop {
        if stop_all.load(Ordering::SeqCst) {
            if let Some(mut s) = session.take() {
                // Expulsado de la partida: se le dice por qué
                let kicked = link.kick.lock().unwrap().clone();
                if let Some(why) = &kicked {
                    info!("«{}»: {why}", c.peer_name);
                    for _ in 0..3 {
                        send(&transport, &s.tx, kind::ERROR, truncate(why).as_bytes());
                    }
                }
                // [1] = «vuelve a conectar» (p. ej. el PC se ha bloqueado y atiende el agente)
                // [2] = lo mismo, pero se está abriendo el Puente del usuario (vigía): tarda más
                let bye: &[u8] = match (BYE_RECONNECT.load(Ordering::SeqCst) && kicked.is_none(), VIGIA.load(Ordering::SeqCst)) {
                    (true, true) => &[2],
                    (true, false) => &[1],
                    _ => &[],
                };
                for _ in 0..3 {
                    send(&transport, &s.tx, kind::BYE, bye);
                }
                s.stop();
            }
            return Ok(());
        }
        if let Some(s) = &mut session {
            if s.last_rx.elapsed() > SESSION_TIMEOUT {
                warn!("el PC1 no responde: fin de la sesión");
                s.stop();
                return Ok(());
            } else if s.worker.as_ref().is_some_and(|w| w.is_finished()) {
                let msg = match s.worker.take().unwrap().join() {
                    Ok(Err(e)) => format!("{e:#}"),
                    Ok(Ok(())) => "el streaming terminó".into(),
                    Err(_) => "fallo interno del hilo de captura".into(),
                };
                error!("streaming: {msg}");
                // Se vuelve a arrancar (hasta 5 veces por minuto); si no, se avisa del error.
                s.restarts.retain(|t| t.elapsed() < Duration::from_secs(60));
                let again = (s.restarts.len() < 5 && !s.shared.stop.load(Ordering::SeqCst)).then(|| (s.restart)()).and_then(|r| r.ok());
                if let Some(w) = again {
                    warn!("la captura se vuelve a arrancar ({}.ª vez en el último minuto)", s.restarts.len() + 1);
                    s.restarts.push(Instant::now());
                    s.worker = Some(w);
                    s.shared.idr.store(true, Ordering::SeqCst);
                } else {
                    send(&transport, &s.tx, kind::ERROR, truncate(&msg).as_bytes());
                    s.failed = Some(msg);
                }
            }
            // (plaza propia y plazas ocupadas, para que los mandos se enchufen en orden J1, J2…)
            if s.pads_room_at.elapsed() > Duration::from_secs(1) {
                s.pads_room_at = Instant::now();
                let (me, occupied) = {
                    let room = link.room.lock().unwrap();
                    let n = room.slot(link.id) as usize;
                    ((n > 0).then(|| n - 1), room.occupied_remote())
                };
                s.pads.set_room(me, occupied);
            }
            // (el stick del ratón del mando del teclado vuelve al centro al dejar de moverlo)
            if let Some(st) = s.keypad.take_change() {
                s.pads.update(&st);
            }
            s.pads.retry();
            // (registro: qué le llega al mando del teclado, cada 10 s mientras se usa)
            if s.kp_log.elapsed() > Duration::from_secs(10) {
                s.kp_log = Instant::now();
                let st = std::mem::take(&mut s.keypad.stats);
                if st != [0; 3] {
                    info!("mando del teclado de «{}»: {} teclas, {} clics, {} movimientos de ratón en 10 s; pulsado ahora: [{}]; mandos virtuales de esta sesión: {}", s.who, st[0], st[1], st[2], s.keypad.held(), s.pads.count());
                }
            }
            // (lo de antes: atender el último paquete recibido —mandos, teclado…—)
            lento.last = dg_start;
            lento.mark("atender un paquete (mando, teclado…)");
            // La partida compartida: quién está, quién tiene el teclado, peticiones para unirse.
            if s.room_at.elapsed() > Duration::from_millis(250) {
                s.room_at = Instant::now();
                let prof = crate::profile::profile_cached();
                // (por UDP: se reenvía cada 2 s aunque no cambie, por si se perdió algún paquete)
                let resend = s.room_resent.elapsed() > Duration::from_secs(2);
                let (version, view) = {
                    let mut room = link.room.lock().unwrap();
                    // estado de la partida para el lobby (juego en curso y plazas)
                    let st = win::library::status();
                    let game = if matches!(st.state.as_str(), "abriendo" | "jugando") { st.name } else { String::new() };
                    if room.game != game || room.max != prof.room_max {
                        room.game = game;
                        room.max = prof.room_max;
                        room.version += 1;
                    }
                    let kb = room.has_keyboard(link.id);
                    let spec = room.is_spectator(link.id);
                    if let Some(m) = room.get(link.id) {
                        s.who = m.label();
                    }
                    if kb != s.kb_ok {
                        info!("«{}» {} (el teclado lo tiene: {})", s.who, if kb { "tiene ahora el teclado y el ratón de verdad" } else { "ya no tiene el teclado: lo suyo va a un mando virtual" }, room.keyboard_label());
                    }
                    if kb && !s.kb_ok && !win::desktop::is_agent() {
                        win::kbd::set_wanted(&s.kbd); // (la distribución de quien escribe, no la del último en entrar)
                    }
                    s.kb_ok = kb;
                    let locked = room.pads_locked_for(link.id);
                    if locked != s.pads_locked {
                        s.pads_locked = locked;
                        info!("mandos de «{}» {}", s.who, if locked { "bloqueados por el admin (quietos)" } else { "desbloqueados" });
                        if locked {
                            let _ = s.keypad.neutral();
                            s.pads.neutral_all();
                        }
                    }
                    // (con el teclado de verdad, el mando del teclado se queda quieto pero
                    // enchufado: quitarlo y volverlo a crear sería un jugador nuevo en el juego)
                    if spec {
                        // (y los de verdad: si no, se quedaban enchufados y con lo último pulsado)
                        if !s.spectator {
                            for slot in 0..4u8 {
                                s.pads.update(&net::PadState { slot, connected: false, ..Default::default() });
                            }
                            (s.pad_live, s.real_pad) = ([false; 4], false);
                        }
                        if let Some(st) = s.keypad.release() {
                            info!("«{}» es espectador: fuera su mando del teclado", s.who);
                            s.pads.update(&st);
                        }
                    } else if s.kb_ok {
                        if let Some(st) = s.keypad.neutral() {
                            s.pads.update(&st);
                        }
                    }
                    s.shared.has_keyboard.store(s.kb_ok, Ordering::Relaxed);
                    s.admin = room.is_admin(link.id);
                    // (mandos PS4 virtuales: la sala avisa si el juego puede no verlos)
                    let ds4 = ds4_live();
                    let changed = ds4 != s.ds4_sent;
                    s.ds4_sent = ds4;
                    (room.version, (room.version != s.room_sent || resend || changed).then(|| {
                        let mut v = room.view(link.id, prof.room_max, prof.room_guests_launch, prof.room_others_invite, prof.room_spectators);
                        v.ps4_extra = ds4;
                        v
                    }))
                };
                if let Some(v) = view {
                    s.room_sent = version;
                    send_room(&transport, &s.tx, &serde_json::to_vec(&v).unwrap_or_default());
                }
                while let Ok(ask) = link.asks.try_recv() {
                    let j = serde_json::json!({ "id": ask.id, "user": ask.user, "device": ask.device }).to_string();
                    send(&transport, &s.tx, kind::ROOM_ASK, j.as_bytes());
                    s.asks.insert(ask.id, (j, ask.reply, Instant::now()));
                }
                let voted;
                {
                    let mut room = link.room.lock().unwrap();
                    voted = room.tick(); // (votaciones caducadas)
                    s.spectator = room.is_spectator(link.id);
                }
                if let crate::room::Applied::VotePassed(crate::room::VoteKind::Game { id, name }) = voted {
                    launch_voted(&c_key, id, &name);
                }
                if resend {
                    s.room_resent = Instant::now();
                    s.asks.retain(|_, (_, _, t)| t.elapsed() < Duration::from_secs(45));
                    for (j, _, _) in s.asks.values() {
                        send(&transport, &s.tx, kind::ROOM_ASK, j.as_bytes());
                    }
                }
            }
            // (sin el teclado, o sin juego al que mandárselas: fuera lo que tuviera pulsado)
            if !s.held.is_empty() && (!s.kb_ok || s.spectator || !s.shared.input_ok.load(Ordering::Relaxed)) {
                s.release_held();
            }
            lento.mark("partida");
            // Chat y voz de los demás jugadores
            while let Ok(r) = link.relay.try_recv() {
                match r {
                    crate::room::Relay::Voice(from, p) => {
                        let mut d = from.to_le_bytes().to_vec();
                        d.extend_from_slice(&p);
                        send(&transport, &s.tx, kind::VOICE, &d);
                    }
                    // (por duplicado: es UDP; el PC1 descarta repetidos por su número)
                    crate::room::Relay::Chat(j) => {
                        send(&transport, &s.tx, kind::CHAT, j.as_bytes());
                        send(&transport, &s.tx, kind::CHAT, j.as_bytes());
                    }
                }
            }
            lento.mark("chat y voz");
            // Permisos: se aplican al momento si el dueño los cambia (escritorio, horario, límite…).
            if s.perm_at.elapsed() > Duration::from_secs(2) {
                s.perm_at = Instant::now();
                let cfg = peer_cfg(&c_key);
                // solo el juego, salvo que tenga permiso de escritorio y lo pida («Ver el escritorio»)
                // (en la sesión propia del dueño, los demás solo ven el juego mientras no tengan el teclado)
                let local_guest = !s.kb_ok && link.room.lock().unwrap().by_key(crate::room::LOCAL_KEY).is_some();
                s.shared.game_only.store(!win::desktop::is_agent() && (local_guest || !(cfg.as_ref().is_some_and(|p| p.desktop) && s.want_desktop)), Ordering::SeqCst);
                // (si pide el escritorio y no se le enseña, que sepa por qué en vez de verlo en negro)
                s.desk_why = if !s.want_desktop || win::desktop::is_agent() {
                    String::new()
                } else if local_guest {
                    "el dueño está usando ese PC en su propia partida y no tienes el teclado: solo se ve el juego".into()
                } else if !cfg.as_ref().is_some_and(|p| p.desktop) {
                    "ese PC no te ha dado permiso de escritorio (en ese PC: Este PC → este portátil → «Puede ver y controlar el escritorio completo»)".into()
                } else {
                    String::new()
                };
                s.clip_ok = cfg.as_ref().is_some_and(|p| p.clipboard);
                s.files_ok = cfg.as_ref().is_some_and(|p| p.files);
                let why = match &cfg {
                    None => Some("este PC ya no tiene acceso".to_string()),
                    Some(c) => access_denied(c, s.started.elapsed().as_secs()),
                };
                if let Some(why) = why {
                    warn!("fin de la sesión: {why}");
                    for _ in 0..3 {
                        send(&transport, &s.tx, kind::ERROR, truncate(&why).as_bytes());
                    }
                    send(&transport, &s.tx, kind::BYE, &[]);
                    s.stop();
                    return Ok(());
                }
            }
            lento.mark("permisos");
            // Portapapeles: lo que se copie aquí va al PC1 (con permiso).
            if s.clip_ok {
                if let Some(t) = s.clip_state.poll(Instant::now(), win::clipboard::seq, win::clipboard::read, win::clipboard::set_text) {
                    s.clip.send(&t, Instant::now());
                }
            }
            if s.clip_ok {
                for p in s.clip.due(Instant::now()) {
                    send(&transport, &s.tx, kind::CLIPBOARD, p);
                }
            }
            lento.mark("portapapeles");
            // Mi perfil al PC1 (al empezar y a los 3 s).
            if s.profile_sent.0 < 2 && (s.profile_sent.0 == 0 || s.profile_sent.1.elapsed() > Duration::from_secs(3)) {
                for p in crate::profile::my_profile_packets() {
                    send(&transport, &s.tx, kind::PROFILE, &p);
                }
                // login = es el agente (pantalla de bloqueo/inicio de sesión): el PC1 enseña el vídeo
                // (las MACs, para encenderlo a distancia, solo a quien puede entrar con el PC apagado)
                let macs = if peer_cfg(&c_key).is_some_and(|p| p.locked) { my_macs() } else { Vec::new() };
                // (y sus monitores: el PC1 deja elegir cuál ver con el escritorio)
                let monitors: Vec<String> = capture::monitors().map(|ms| ms.iter().map(|m| format!("{}x{}", m.width, m.height)).collect()).unwrap_or_default();
                // vigía = Puente cerrado en el PC2 y abriéndose: no está bloqueado, solo de paso
                let vigia = win::desktop::is_agent() && win::service::watch_mode();
                let info = serde_json::json!({ "macs": macs, "login": win::desktop::is_agent() && !vigia, "vigia": vigia, "monitors": monitors }).to_string();
                send(&transport, &s.tx, kind::HOSTINFO, info.as_bytes());
                s.profile_sent = (s.profile_sent.0 + 1, Instant::now());
            }
            lento.mark("perfil");
            // Estado del juego: al cambiar y cada 2 s (por si se pierde algún paquete).
            if s.game_sent.0.elapsed() > Duration::from_secs(1) {
                send_game_status(&transport, s, false);
            }
            lento.mark("estado del juego");
        } else if last_any.elapsed() > Duration::from_secs(15) {
            anyhow::bail!("el PC1 no inició el streaming");
        }
        let (n, path) = match pending.take() {
            Some((p, path)) => {
                buf[..p.len()].copy_from_slice(&p);
                (p.len(), path)
            }
            // (con el ratón de un J2 moviendo su stick, despertar a menudo para que vuelva al centro a tiempo)
            None => {
                dg_work = dg_work.max(dg_start.elapsed());
                if dg_at.elapsed() > Duration::from_secs(5) {
                    if session.is_some() && dg_pad_last.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                        let stale = session.as_mut().map(|s| std::mem::take(&mut s.pad_stale)).unwrap_or(0);
                        let lw = std::mem::replace(&mut lento.worst, ("", Duration::ZERO));
                        info!("PC2 recibiendo: vuelta más larga del bucle {} ms (lo más lento: {} {} ms) · paquetes del mando: hueco máx {} ms, {} huecos >250 ms, {} llegados tarde y descartados en 5 s", dg_work.as_millis(), if lw.0.is_empty() { "—" } else { lw.0 }, lw.1.as_millis(), dg_pad_gap.as_millis(), dg_pad_gaps, stale);
                    }
                    (dg_at, dg_work, dg_pad_gap, dg_pad_gaps) = (Instant::now(), Duration::ZERO, Duration::ZERO, 0);
                }
                let r = transport.recv(&mut buf, Duration::from_millis(if session.as_ref().is_some_and(|s| s.keypad.moving() || s.pads.busy()) { 5 } else { 100 }))?;
                dg_start = Instant::now();
                match r {
                    Some(x) => x,
                    None => continue,
                }
            }
        };
        let pkt = &mut buf[..n];

        // ¿Un HELLO de una sesión de streaming nueva (el cliente reinició el vídeo)?
        if let Some(random) = net::peek_hello_random(pkt) {
            // (una sesión de vídeo nueva por segundo como mucho, y con los permisos y el tiempo jugado
            // de la anterior: si no, repitiéndolo se saltaban el horario y el límite)
            if session.as_ref().is_some_and(|s| s.random != random && s.made_at.elapsed() < Duration::from_secs(1)) {
                continue;
            }
            if session.as_ref().is_none_or(|s| s.random != random) {
                let keys = net::session_keys(&base_key, &random);
                let mut rx = Crypto::new(&keys.c2h, Dir::HostToClient);
                let hello: Option<Hello> = match rx.open(pkt) {
                    Some((kind::HELLO, p)) => serde_json::from_slice(p).ok(),
                    _ => None,
                };
                let Some(hello) = hello else { continue };
                if hello.version != net::PROTO_VERSION {
                    if !version_warned {
                        warn!("{} (PC1 v{}, este PC v{})", net::VERSION_MISMATCH, hello.version, net::PROTO_VERSION);
                        if hello.version > net::PROTO_VERSION {
                            crate::update::CHECK_NOW.store(true, Ordering::Relaxed); // el PC1 es más nuevo
                        }
                        version_warned = true;
                    }
                    transport.set_path(path);
                    // Un único cifrador por sesión (nunca repetir nonce con la misma clave).
                    if mismatch_tx.as_ref().is_none_or(|(r, _)| *r != random) {
                        mismatch_tx = Some((random, Mutex::new(Crypto::new(&keys.h2c, Dir::HostToClient))));
                    }
                    send(&transport, &mismatch_tx.as_ref().unwrap().1, kind::ERROR, net::VERSION_MISMATCH.as_bytes());
                    continue;
                }
                transport.set_path(path);
                last_any = Instant::now();
                let (perm_at, started) = session.as_ref().map_or((Instant::now(), Instant::now()), |s| (s.perm_at, s.started));
                if let Some(mut old) = session.take() {
                    old.stop();
                }
                info!("PC1 (compilación {}) pide {}x{} {} fps {} kbps {:?}; este PC: {}", hello.build, hello.width, hello.height, hello.fps, hello.bitrate_kbps, hello.codecs, crate::update::version_text());
                if hello.build > crate::update::BUILD && crate::update::BUILD > 0 {
                    warn!("el PC1 tiene una versión más nueva: este PC se actualizará al terminar la sesión");
                    crate::update::CHECK_NOW.store(true, Ordering::Relaxed);
                }
                let (has_kb, first) = {
                    let room = link.room.lock().unwrap();
                    (room.has_keyboard(link.id), room.members.len() <= 1)
                };
                // (la pantalla del que entra a una partida ya empezada no cambia la del siguiente juego)
                if first || has_kb {
                    win::library::set_display_hint(hello.width, hello.height, hello.fps);
                }
                let kbd = hello.kbd.clone();
                let tx = Arc::new(Mutex::new(Crypto::new(&keys.h2c, Dir::HostToClient)));
                let shared = Arc::new(Shared {
                    stop: AtomicBool::new(false),
                    idr: AtomicBool::new(false),
                    rfi: Mutex::new(None),
                    skel_key: AtomicBool::new(false),
                    tile_acks: Mutex::new(Vec::new()),
                    frame_id: AtomicU32::new(0),
                    relay_in: Mutex::new(Vec::new()),
                    draw_cursor: AtomicBool::new(true),
                    view_monitor: AtomicU8::new(net::VIEW_DEFAULT),
                    view_stretch: AtomicU8::new(0),
                    view_virtual: AtomicU8::new(0),
                    game_only: AtomicBool::new(!win::desktop::is_agent()),
                    // (hasta que la captura vea el juego, o que puede ver el escritorio, nada: sus teclas
                    // irían a cualquier ventana)
                    input_ok: AtomicBool::new(win::desktop::is_agent()),
                    has_keyboard: AtomicBool::new(has_kb),
                    config: Mutex::new(None),
                    feedback: Mutex::new(Vec::new()),
                    quality: Mutex::new(None),
                });
                // (se guarda cómo arrancarla: si la captura falla —p. ej. el juego cambia a pantalla
                // completa con otra resolución—, se vuelve a arrancar sola en vez de dejar negro)
                let restart: Box<dyn Fn() -> std::io::Result<JoinHandle<Result<()>>> + Send> = {
                    let (t, tx, shared) = (transport.clone(), tx.clone(), shared.clone());
                    Box::new(move || {
                        let (t, tx, shared, hello) = (t.clone(), tx.clone(), shared.clone(), hello.clone());
                        std::thread::Builder::new().name("captura".into()).spawn(move || stream(t, tx, shared, monitor, hello))
                    })
                };
                let worker = restart()?;
                // Sonido del PC2 → PC1, en su propio hilo (termina con la sesión).
                let audio = {
                    let (t, tx, shared) = (transport.clone(), tx.clone(), shared.clone());
                    std::thread::Builder::new().name("audio".into()).spawn(move || {
                        // (compartiendo un juego, solo su sonido: no la música ni los avisos del resto del PC)
                        let game = || if shared.game_only.load(Ordering::Relaxed) { win::audio::Share::Game(win::library::game_pid()) } else { win::audio::Share::All };
                        win::audio::capture_loop_game(win::audio::Source::Loopback, || shared.stop.load(Ordering::Relaxed), game, |p| send(&t, &tx, kind::AUDIO, p));
                    })?
                };
                let pads = {
                    let (t, tx) = (transport.clone(), tx.clone());
                    win::pads_host::Pads::new(move |r| send(&t, &tx, kind::RUMBLE, &r))
                };
                // lo último del chat, para quien entra tarde
                for j in link.room.lock().unwrap().chat.iter() {
                    send(&transport, &tx, kind::CHAT, j.as_bytes());
                }
                let covers_shared = shared.clone();
                session = Some(Session {
                    mouse: None,
                    room_at: Instant::now() - Duration::from_secs(1),
                    room_sent: 0,
                    ds4_sent: 0,
                    room_resent: Instant::now(),
                    kb_ok: false,
                    want_desktop: false,
                    desk_why: String::new(),
                    spectator: false,
                    focus_at: Instant::now() - Duration::from_secs(1),
                    admin: false,
                    asks: Default::default(),
                    random,
                    rx,
                    tx: tx.clone(),
                    pads,
                    keypad: Default::default(),
                    real_pad: false,
                    pad_live: [false; 4],
                    pads_locked: false,
                    layout: None,
                    kp_log: Instant::now(),
                    pads_room_at: Instant::now() - Duration::from_secs(5),
                    pad_seq: 0,
                    pad_stale: 0,
                    orders: Default::default(),
                    who: String::new(),
                    mic: None,
                    shared,
                    inputs: InputReceiver::default(),
                    last_rx: Instant::now(),
                    worker: Some(worker),
                    restart,
                    restarts: Vec::new(),
                    audio: Some(audio),
                    failed: None,
                    game_req: 0,
                    game_sent: (Instant::now() - Duration::from_secs(10), Default::default()),
                    keys: Default::default(),
                    held: Default::default(),
                    lib_busy: Default::default(),
                    profile_asm: crate::library::BlobAssembler::limited(2),
                    profile_sent: (0, Instant::now()),
                    perm_at,
                    started,
                    made_at: Instant::now(),
                    kbd,
                    notes: (Instant::now(), 0),
                    power_done: false,
                    clip_ok: false,
                    files_ok: false,
                    clip: Default::default(),
                    clip_state: crate::library::ClipState::new(win::clipboard::seq()),
                    file: None,
                    desk_at: Instant::now() - Duration::from_secs(1),
                    covers: {
                        let (ctx, crx) = mpsc::sync_channel::<String>(64);
                        let (t, tx, sh) = (transport.clone(), tx.clone(), covers_shared);
                        std::thread::Builder::new().name("caratulas".into()).spawn(move || {
                            while let Ok(id) = crx.recv() {
                                if sh.stop.load(Ordering::Relaxed) {
                                    break;
                                }
                                let data = win::library::cover(&id).unwrap_or_default();
                                for part in crate::library::split_blob(&id, &data) {
                                    send(&t, &tx, kind::COVER, &part);
                                    std::thread::sleep(Duration::from_micros(300)); // sin ráfagas
                                }
                            }
                        })?;
                        ctx
                    },
                });
                continue;
            }
        }

        let Some(s) = &mut session else { continue };
        let Some((k, payload)) = s.rx.open(pkt) else { continue };
        // Paquete auténtico: si el PC1 cambió de ruta (p. ej. de relay a directa), le seguimos.
        transport.set_path(path);
        s.last_rx = Instant::now();
        // (órdenes numeradas: se confirma siempre y se hace solo la primera vez)
        let (k, payload) = if k == kind::ORDER {
            let Some((ack, cmd)) = s.orders.take(payload) else { continue };
            send(&transport, &s.tx, kind::ORDER_ACK, &ack);
            let Some(cmd) = cmd else { continue };
            cmd
        } else {
            (k, payload)
        };
        match k {
            kind::INPUT if !s.shared.input_ok.load(Ordering::Relaxed) => {} // sin juego en pantalla: nada
            kind::INPUT if s.spectator => {} // un espectador solo mira
            // (juega con un mando de verdad: su teclado no crea otro jugador)
            kind::INPUT if !s.kb_ok && (s.real_pad || s.pads_locked) => s.inputs.receive(payload, |_| {}),
            kind::INPUT if !s.kb_ok => {
                // el teclado y el ratón del PC los tiene otro: los suyos van a un mando virtual
                // propio (el juego lo ve como otro jugador)
                let kp = &mut s.keypad;
                let mut started = false;
                s.inputs.receive(payload, |e| started |= kp.event(&e));
                if started {
                    info!("«{}» juega con teclado y ratón sin tener el teclado: van a su mando virtual {}", s.who, crate::keypad::SLOT + 1);
                    // (el dueño verá «un mando nuevo» en Windows o en el juego: que sepa de quién es)
                    link.room.lock().unwrap().post_system(&format!("🎮 «{}» juega con teclado y ratón: el juego lo ve como un mando nuevo", s.who));
                }
                if let Some(st) = kp.take_change() {
                    s.pads.update(&st);
                }
            }
            kind::PAD | kind::MIC if s.spectator => {} // un espectador solo mira
            kind::CHAT if !payload.is_empty() => {
                let text = String::from_utf8_lossy(&payload[..payload.len().min(1200)]).into_owned();
                if let Err(e) = link.room.lock().unwrap().post_chat(link.id, &text) {
                    send(&transport, &s.tx, kind::NOTICE, e.as_bytes());
                }
            }
            kind::VOICE if !payload.is_empty() && payload.len() < 1400 => link.room.lock().unwrap().relay_voice(link.id, payload),
            kind::INPUT => {
                if win::desktop::is_agent() && s.desk_at.elapsed() > Duration::from_millis(300) {
                    s.desk_at = Instant::now();
                    win::desktop::attach_input_desktop();
                }
                let game_only = s.shared.game_only.load(Ordering::Relaxed);
                // (solo el juego: que esté al frente, o las teclas irían a otra ventana)
                if game_only && s.focus_at.elapsed() > Duration::from_millis(700) {
                    s.focus_at = Instant::now();
                    win::library::ensure_game_focus();
                }
                let keys = &mut s.keys;
                let layout = s.layout.as_ref();
                let held = &mut s.held;
                s.inputs.receive(payload, |e| {
                    // (sus controles personalizados: su tecla → la del juego)
                    let e = match (layout, e) {
                        (Some(l), net::InputEvent::Key { scancode, down }) => net::InputEvent::Key { scancode: l.map_key(scancode), down },
                        (_, e) => e,
                    };
                    if let net::InputEvent::Key { scancode, .. } = &e
                        && scancode & !crate::library::SCANCODE_MASK != 0
                    {
                        return;
                    }
                    if let (true, net::InputEvent::Key { scancode, down }) = (game_only, &e) {
                        // (soltar una que ya estaba pulsada, siempre)
                        if !keys.allow_key(*scancode, *down) && (*down || !held.has_key(*scancode)) {
                            return;
                        }
                    }
                    // (un clic justo al abrirse el juego: que caiga dentro, aunque el ratón aún no
                    // se haya encerrado o la ventana se haya movido)
                    if let (true, net::InputEvent::MouseButton { down: true, .. }) = (game_only, &e) {
                        if let Some(r) = *GAME_CLIENT.lock().unwrap() {
                            center_cursor_in(&r);
                        }
                    }
                    held.seen(&e);
                    inject::apply(e)
                })
            }
            kind::CONTROLS => {
                if let Some(m) = crate::controls::Msg::decode(payload) {
                    if m.layout != s.layout {
                        info!("controles de «{}» para «{}»: {}", s.who, m.game, match &m.layout {
                            Some(l) => format!("personalizados ({} teclas al mando, {} teclas cambiadas, {} botones cambiados)", l.to_pad.len(), l.keys.len(), l.pad.len()),
                            None => "por defecto".into(),
                        });
                        s.release_held(); // (con otras teclas, la de soltar ya no sería la misma)
                        s.keypad.layout = m.layout.clone().unwrap_or_default();
                        s.layout = m.layout;
                    }
                }
            }
            kind::IDR_REQ => s.shared.idr.store(true, Ordering::SeqCst),
            kind::SKEL_KEY => s.shared.skel_key.store(true, Ordering::SeqCst),
            kind::TILE_ACK => {
                let mut q = s.shared.tile_acks.lock().unwrap();
                if q.len() < 256 {
                    q.push(payload.to_vec());
                }
            }
            kind::RFI_REQ if payload.len() >= 5 => {
                let first = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                *s.shared.rfi.lock().unwrap() = Some((first, payload[4]));
            }
            kind::RELAY => {
                if let Ok(m) = serde_json::from_slice::<net::RelayMsg>(payload) {
                    let mut q = s.shared.relay_in.lock().unwrap();
                    if q.len() < 64 {
                        q.push(m);
                    }
                }
            }
            kind::CLIENT_STATS if payload.len() < 600 => {
                if s.notes.0.elapsed() > Duration::from_secs(10) {
                    s.notes = (Instant::now(), 0);
                }
                s.notes.1 += 1;
                if s.notes.1 > 30 {
                    continue;
                }
                let who = link.room.lock().unwrap().get(link.id).map(|m| m.label()).unwrap_or_else(|| format!("jugador {}", link.id));
                info!("lo que ve «{who}»: {}", String::from_utf8_lossy(payload).replace(|c: char| c.is_control(), " "));
            }
            kind::FEEDBACK => {
                if let Some(fb) = net::Feedback::decode(payload) {
                    let mut q = s.shared.feedback.lock().unwrap();
                    if q.len() < 256 {
                        q.push(fb);
                    }
                }
            }
            kind::CURSOR if !payload.is_empty() => {
                let on = payload[0] != 0;
                if s.shared.draw_cursor.swap(on, Ordering::SeqCst) != on {
                    info!("modo {}", if on { "juego (cursor en el vídeo)" } else { "escritorio (ratón absoluto)" });
                }
            }
            kind::MIC => s.mic.get_or_insert_with(|| win::audio::Player::spawn(win::audio::Target::VirtualMic)).push(payload),
            kind::PAD if s.rx.last_seq < s.pad_seq => {
                s.pad_stale += 1;
            }
            kind::PAD => {
                s.pad_seq = s.rx.last_seq;
                if let Some(t) = dg_pad_last.replace(Instant::now()) {
                    let g = t.elapsed();
                    dg_pad_gap = dg_pad_gap.max(g);
                    if g > Duration::from_millis(250) && g < Duration::from_secs(3) {
                        dg_pad_gaps += 1;
                    }
                }
                if let Some(st) = net::PadState::decode(payload) {
                    // El mando virtual se crea con la primera pulsación, no al entrar (si no, Windows
                    // avisaba de «mandos nuevos» y el juego contaba jugadores que aún no juegan).
                    let i = (st.slot as usize).min(3);
                    if !st.connected {
                        s.pad_live[i] = false;
                    } else if !s.pad_live[i] {
                        let neutral = st.buttons == 0 && st.lt < 64 && st.rt < 64 && [st.lx, st.ly, st.rx, st.ry].iter().all(|v| v.unsigned_abs() < 12000);
                        if !neutral {
                            s.pad_live[i] = true;
                            info!("«{}» ha pulsado el mando {}: se enchufa", s.who, st.slot + 1);
                        }
                    }
                    let st = if st.connected && !s.pad_live[i] { None } else { Some(st) };
                    if let Some(st) = st {
                    if st.connected && !s.real_pad && st.slot != crate::keypad::SLOT {
                        s.real_pad = true;
                        info!("«{}» usa un mando de verdad (hueco {}): su teclado ya no hace de mando", s.who, st.slot + 1);
                        if let Some(off) = s.keypad.release() {
                            s.pads.update(&off);
                        }
                    }
                    if st.slot != crate::keypad::SLOT {
                        // (bloqueados: el mando sigue enchufado, pero quieto)
                        let st = if s.pads_locked && st.connected {
                            net::PadState { slot: st.slot, connected: true, ..Default::default() }
                        } else if let Some(l) = &s.layout {
                            l.map_pad(&st)
                        } else {
                            st
                        };
                        s.pads.update(&st);
                    }
                    }
                }
            }
            kind::QUALITY => {
                if let Some(w) = crate::calidad::Want::decode(payload) {
                    *s.shared.quality.lock().unwrap() = Some(w);
                }
            }
            kind::VIEW if payload.len() >= 2 => {
                s.shared.view_monitor.store(payload[0], Ordering::SeqCst);
                s.shared.view_stretch.store(payload[1].min(2), Ordering::SeqCst);
                // (la pantalla virtual solo la maneja el primero de la partida)
                if payload.len() >= 3 && link.first {
                    s.shared.view_virtual.store(payload[2].min(1), Ordering::SeqCst);
                }
                if payload.len() >= 4 && (payload[3] == 1) != s.want_desktop {
                    s.want_desktop = payload[3] == 1;
                    s.perm_at = Instant::now() - Duration::from_secs(5); // aplicarlo ya
                }
            }
            kind::PING if payload.len() >= 8 => {
                let mut p = payload[..8].to_vec();
                p.extend_from_slice(&win::now_us().to_le_bytes());
                send(&transport, &s.tx, kind::PONG, &p);
            }
            kind::HELLO => {
                if let Some(msg) = &s.failed {
                    send(&transport, &s.tx, kind::ERROR, truncate(msg).as_bytes());
                } else if let Some(cfg) = s.shared.config.lock().unwrap().clone() {
                    send(&transport, &s.tx, kind::CONFIG, &serde_json::to_vec(&cfg)?);
                }
            }
            kind::LIBRARY_REQ if !s.lib_busy.swap(true, Ordering::SeqCst) => {
                // (buscar los juegos puede tardar la primera vez: en otro hilo, sin parar la sesión)
                let denied = peer_cfg(&c_key).map(|p| p.denied_games).unwrap_or_default();
                let (t, tx, busy) = (transport.clone(), s.tx.clone(), s.lib_busy.clone());
                std::thread::spawn(move || {
                    let (version, games) = if win::desktop::is_agent() {
                        // (SYSTEM no ve los juegos del usuario: la copia que deja su Puente)
                        let (v, all) = store::exported_library();
                        (v, all.into_iter().filter(|g| !denied.contains(&g.id)).collect())
                    } else {
                        if store::service_enabled() {
                            let (v, all) = win::library::list_for(&[]);
                            store::export_library(v, &all);
                        }
                        win::library::list_for(&denied)
                    };
                    for part in crate::library::split(&games, version) {
                        send(&t, &tx, kind::LIBRARY, &part);
                    }
                    busy.store(false, Ordering::SeqCst);
                });
            }
            kind::POWER if !payload.is_empty() && !s.power_done => {
                if peer_cfg(&c_key).is_some_and(|p| p.power) && (1..=3).contains(&payload[0]) {
                    s.power_done = true;
                    info!("el PC1 pide {} este PC", ["", "apagar", "reiniciar", "suspender"][payload[0] as usize]);
                    win::library::notice(["", "Apagando el PC…", "Reiniciando el PC…", "Suspendiendo el PC…"][payload[0] as usize]);
                    power_action(payload[0]);
                } else {
                    win::library::notice("No tienes permiso para apagar este PC");
                }
            }
            kind::MOUSECFG if payload.len() >= 4 && s.mouse.is_none() && s.kb_ok && !win::desktop::is_agent() => {
                s.mouse = win::mouse::Adopted::new([payload[0], payload[1], payload[2], payload[3]]);
            }
            kind::CLIPBOARD if s.clip_ok => {
                if let Some(t) = s.clip.recv(payload) {
                    s.clip_state.receive(t, win::clipboard::seq, win::clipboard::set_text);
                }
            }
            kind::FILE_META => {
                if !s.files_ok {
                    win::library::notice("Este PC no acepta archivos tuyos (pídele permiso)");
                } else if let Ok(meta) = serde_json::from_slice::<crate::library::FileMeta>(payload) {
                    let fresh = !s.file.as_ref().is_some_and(|f| f.recv.meta.id == meta.id);
                    // (los trozos tienen que cuadrar con el tamaño: si no, un número enorme de trozos
                    // agotaba la memoria)
                    let chunks_ok = meta.chunks as u64 == meta.size.div_ceil(crate::library::FILE_CHUNK as u64).max(1);
                    if fresh && chunks_ok && meta.size <= 2_000_000_000 {
                        let name: String = std::path::Path::new(&meta.name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
                        // (Windows quita los puntos y espacios del final al crear el archivo, y la marca de
                        // «descargado de internet» iba a otro nombre; «:» abriría un flujo aparte)
                        let name: String = name.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '"' | '<' | '>' | '|' | '?' | '*' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(180).collect();
                        let name = match name.trim().trim_end_matches(['.', ' ']) {
                            "" => "archivo".to_string(),
                            n => n.to_string(),
                        };
                        let dir = downloads_dir();
                        let _ = std::fs::create_dir_all(&dir);
                        // (con su número: dos PCs pueden mandar a la vez archivos con el mismo nombre)
                        let part = dir.join(format!("{name}.{:08x}.part", meta.id));
                        if let Ok(out) = std::fs::File::create(&part) {
                            let _ = out.set_len(meta.size);
                            info!("recibiendo «{name}» ({} MB) del PC1", meta.size / 1_000_000);
                            s.file = Some(IncomingFile { recv: crate::library::FileRecv::new(crate::library::FileMeta { name, ..meta }), out, part, last_ack: Instant::now(), done: false });
                        }
                    }
                    if let Some(f) = &s.file {
                        send(&transport, &s.tx, kind::FILE_ACK, &f.recv.ack());
                    }
                }
            }
            kind::FILE if payload.len() >= 8 => {
                let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                let idx = u32::from_le_bytes(payload[4..8].try_into().unwrap());
                let mut done = None;
                if let Some(f) = s.file.as_mut().filter(|f| f.recv.meta.id == id) {
                    if f.recv.mark(idx) {
                        use std::io::{Seek, SeekFrom, Write};
                        let _ = f.out.seek(SeekFrom::Start(idx as u64 * crate::library::FILE_CHUNK as u64));
                        let _ = f.out.write_all(&payload[8..]);
                    }
                    if idx % 64 == 63 || f.recv.missing == 0 || f.last_ack.elapsed() > Duration::from_millis(150) {
                        f.last_ack = Instant::now();
                        send(&transport, &s.tx, kind::FILE_ACK, &f.recv.ack());
                    }
                    if f.recv.missing == 0 {
                        f.done = true;
                        done = Some((f.part.clone(), f.recv.meta.name.clone()));
                    }
                }
                if let Some((part, name)) = done {
                    // (la confirmación final, repetida por si se pierde)
                    let mut fin_ack = id.to_le_bytes().to_vec();
                    fin_ack.extend_from_slice(&u32::MAX.to_le_bytes());
                    for _ in 0..3 {
                        send(&transport, &s.tx, kind::FILE_ACK, &fin_ack);
                    }
                    s.file = None;
                    // (sin pisar uno que ya exista: «nombre (2).ext»…)
                    let mut fin = part.with_file_name(&name);
                    let (stem, ext) = { let p = std::path::Path::new(&name); (p.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(), p.extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default()) };
                    let mut n = 2;
                    while fin.exists() && n < 1000 {
                        fin = part.with_file_name(format!("{stem} ({n}){ext}"));
                        n += 1;
                    }
                    let _ = std::fs::rename(&part, &fin);
                    // marca «descargado de internet»: Windows avisa (SmartScreen) antes de abrir un .exe
                    #[cfg(windows)]
                    {
                        let mut ads = fin.clone().into_os_string();
                        ads.push(":Zone.Identifier");
                        if let Err(e) = std::fs::write(&ads, "[ZoneTransfer]\r\nZoneId=3\r\n") {
                            warn!("no se pudo marcar «{}» como descargado de internet: {e}", fin.display()); // (p. ej. un disco FAT)
                        }
                    }
                    info!("archivo recibido: {}", fin.display());
                    if !crate::profile::profile_cached().notif_off.iter().any(|k| k == "archivo") {
                        let dir = fin.parent().map(|p| p.display().to_string()).unwrap_or_default();
                        let open = format!("open|{dir}");
                        win::toast::show(&format!("archivo:{name}"), "Archivo recibido", &format!("{name} (en Descargas\\Bridge;Gate)"), &[(open.as_str(), "Abrir la carpeta")]);
                    }
                }
            }
            kind::PROFILE => match s.profile_asm.push(payload) {
                Some(crate::library::Blob::Done(name, png)) => {
                    crate::profile::store_peer_profile(&c_key, &name, Some(&png), false);
                    link.room.lock().unwrap().set_user(link.id, &name);
                }
                Some(crate::library::Blob::Missing(name)) => {
                    crate::profile::store_peer_profile(&c_key, &name, None, false);
                    link.room.lock().unwrap().set_user(link.id, &name);
                }
                None => {}
            },
            kind::COVER_REQ if !payload.is_empty() => {
                // (buscarla puede tardar: lo hace el hilo de carátulas)
                let id = String::from_utf8_lossy(payload).into_owned();
                if !peer_cfg(&c_key).is_some_and(|p| p.denied_games.contains(&id)) {
                    let _ = s.covers.try_send(id);
                }
            }
            kind::GAME if payload.len() >= 5 => {
                let req = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                if req > s.game_req {
                    s.game_req = req;
                    let id = String::from_utf8_lossy(&payload[5..]).into_owned();
                    let denied = peer_cfg(&c_key).map(|p| p.denied_games).unwrap_or_default();
                    let agent = win::desktop::is_agent();
                    let may = s.admin || crate::profile::profile_cached().room_guests_launch;
                    match payload[4] {
                        crate::library::action::LAUNCH | crate::library::action::CLOSE if !may => {
                            send(&transport, &s.tx, kind::NOTICE, "solo el admin de la sala puede abrir o cerrar juegos (puedes proponer una votación)".as_bytes());
                        }
                        crate::library::action::LAUNCH if agent => agent_launch(&c_key, &id, &denied),
                        crate::library::action::CLOSE if agent => {
                            store::clear_marker("pendiente.json");
                            *UNLOCK_STATUS.lock().unwrap() = None;
                        }
                        _ if agent => {}
                        crate::library::action::LAUNCH if !win::library::list_for(&denied).1.iter().any(|g| g.id == id) => {
                            warn!("el PC1 pidió un juego al que no tiene acceso: {id}");
                        }
                        crate::library::action::LAUNCH => launch_apart(id),
                        crate::library::action::CLOSE => win::library::close(),
                        // (ocultarlo se queda guardado: solo desde un PC de la cuenta)
                        crate::library::action::HIDE if may && crate::account::owner(&c_key).is_some() => win::library::hide(&id),
                        _ => {}
                    }
                }
                send_game_status(&transport, s, true);
            }
            kind::ROOM_CMD => {
                let cmd: crate::room::RoomCmd = match serde_json::from_slice(payload) {
                    Ok(c) => c,
                    Err(_) => continue,
                };
                let r = link.room.lock().unwrap().apply(Some(link.id), &cmd);
                match r {
                    Ok(crate::room::Applied::Approve(id, ok)) => {
                        if let Some((_, reply, _)) = s.asks.remove(&id) {
                            let _ = reply.send(ok);
                        }
                    }
                    // (con el PC bloqueado no se admiten invitados: avisar en vez de mandar una invitación inútil)
                    Ok(crate::room::Applied::Invite(..) | crate::room::Applied::Code(..)) if win::desktop::is_agent() => {
                        send(&transport, &s.tx, kind::NOTICE, agent_no_invite().as_bytes());
                    }
                    Ok(crate::room::Applied::Invite(to, admin, spectator)) => {
                        if admin || crate::profile::profile_cached().room_others_invite {
                            match make_invite(&to, spectator) {
                                Ok(j) => {
                                    for _ in 0..3 {
                                        send(&transport, &s.tx, kind::INVITE, j.as_bytes());
                                    }
                                }
                                Err(e) => send(&transport, &s.tx, kind::NOTICE, format!("{e:#}").as_bytes()),
                            }
                        } else {
                            send(&transport, &s.tx, kind::NOTICE, "solo el admin de la sala puede invitar".as_bytes());
                        }
                    }
                    Ok(crate::room::Applied::Code(min, uses, pw, spectator)) => match make_code(min, uses, &pw, spectator) {
                        Ok(j) => {
                            for _ in 0..3 {
                                send(&transport, &s.tx, kind::INVITE, j.as_bytes());
                            }
                        }
                        Err(e) => send(&transport, &s.tx, kind::NOTICE, format!("{e:#}").as_bytes()),
                    },
                    Ok(crate::room::Applied::VotePassed(crate::room::VoteKind::Game { id, name })) => {
                        launch_voted(&c_key, id, &name);
                    }
                    Ok(a) => apply_room_effect(a),
                    Err(e) => send(&transport, &s.tx, kind::NOTICE, e.as_bytes()),
                }
                s.room_at = Instant::now() - Duration::from_secs(1); // reenviar ya
            }
            kind::BYE => {
                info!("el PC1 cerró la sesión");
                SESSION_BYE.with(|b| b.set(true));
                s.stop();
                return Ok(());
            }
            _ => {}
        }
    }
}

/// Sube cada vez que entra alguien en la sala.
static SALA_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Abre un juego en su propio hilo: con permiso de administrador o pantalla virtual puede tardar
/// más que lo que se espera a un PC callado, y la sesión se cortaba. De uno en uno.
fn launch_apart(id: String) {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::SeqCst) {
        info!("ya se está abriendo un juego: se ignora la otra orden");
        return;
    }
    let run = move || {
        win::library::launch_from(&id, true);
        BUSY.store(false, Ordering::SeqCst);
    };
    if std::thread::Builder::new().name("abrir-juego".into()).spawn(run).is_err() {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// La partida ha votado cambiar de juego: con los mismos filtros que abrirlo a mano (juegos
/// denegados y, con el PC bloqueado, por el agente; nunca como SYSTEM).
fn launch_voted(key: &str, id: String, name: &str) {
    let denied = peer_cfg(key).map(|p| p.denied_games).unwrap_or_default();
    if win::desktop::is_agent() {
        agent_launch(key, &id, &denied);
    } else if win::library::list_for(&denied).1.iter().any(|g| g.id == id) {
        info!("la partida ha votado cambiar a «{name}»");
        launch_apart(id);
    } else {
        warn!("votación para un juego al que no hay acceso: {id}");
    }
}

struct Session {
    /// Cuándo empezó este vídeo (`started` es cuándo entró la persona).
    made_at: Instant,
    /// Distribución de teclado de este PC1 (se usa mientras tenga el teclado).
    kbd: String,
    /// Líneas del registro que ha mandado en estos 10 s (con tope).
    notes: (Instant, u32),
    /// Número del último paquete del mando aplicado: uno más viejo que llega tarde (la Wi-Fi los
    /// reordena) traería un estado pasado y pulsaría botones a destiempo. Y cuántos se han tirado.
    pad_seq: u64,
    pad_stale: u32,
    /// Órdenes de la partida y chat numerados (ya hechos).
    orders: crate::ordenes::Receiver,
    /// Ajustes del ratón del PC1 aplicados en este PC mientras dure la sesión.
    mouse: Option<win::mouse::Adopted>,
    /// Partida compartida: última comprobación, versión enviada, permisos de este jugador.
    room_at: Instant,
    room_sent: u64,
    /// Mandos PS4 virtuales que se dijeron en la última sala enviada.
    ds4_sent: u8,
    kb_ok: bool,
    /// El PC1 quiere ver el escritorio («Ver el escritorio»).
    want_desktop: bool,
    /// Por qué no se le enseña el escritorio aunque lo pida.
    desk_why: String,
    /// Es espectador (solo mira).
    spectator: bool,
    /// Última vez que se puso el juego al frente.
    focus_at: Instant,
    admin: bool,
    /// Peticiones para unirse pendientes de que este jugador (admin) responda (JSON, respuesta).
    asks: HashMap<u32, (String, mpsc::Sender<bool>, Instant)>,
    room_resent: Instant,
    random: [u8; 32],
    rx: Crypto,
    tx: Arc<Mutex<Crypto>>,
    shared: Arc<Shared>,
    inputs: InputReceiver,
    pads: win::pads_host::Pads,
    /// Teclado y ratón de este PC1 cuando no tiene el teclado de verdad → mando virtual.
    keypad: crate::keypad::KeyPad,
    /// Este PC1 usa un mando de verdad: su teclado no crea otro mando (sería un jugador de más).
    real_pad: bool,
    /// Mandos de verdad de este PC1 ya pulsados alguna vez (hasta entonces no se enchufan).
    pad_live: [bool; 4],
    /// Controles personalizados del jugador para el juego actual (None = por defecto).
    layout: Option<crate::controls::Layout>,
    /// El admin ha bloqueado los mandos de los demás (menús): llegan, pero quietos.
    pads_locked: bool,
    /// Último resumen del mando del teclado en el registro.
    kp_log: Instant,
    /// Última vez que se pasó la plaza a los mandos.
    pads_room_at: Instant,
    /// Nombre del jugador para el registro.
    who: String,
    /// Micrófono del PC1 → micrófono virtual del PC2 (se crea con el primer paquete).
    mic: Option<win::audio::Player>,
    last_rx: Instant,
    worker: Option<JoinHandle<Result<()>>>,
    /// Vuelve a arrancar la captura (y cuándo se ha hecho, para no hacerlo en bucle).
    restart: Box<dyn Fn() -> std::io::Result<JoinHandle<Result<()>>> + Send>,
    restarts: Vec<Instant>,
    audio: Option<JoinHandle<()>>,
    /// Error que paró el streaming: se le repite al cliente en cada HELLO.
    failed: Option<String>,
    /// Biblioteca: última orden de juego atendida y último estado enviado.
    game_req: u32,
    game_sent: (Instant, crate::library::GameStatus),
    /// Peticiones de carátula para su hilo.
    covers: mpsc::SyncSender<String>,
    keys: crate::library::GameOnlyFilter,
    /// Teclas y botones que tiene pulsados en este PC (se sueltan si se va).
    held: crate::library::Held,
    /// Ya se le está mandando la lista de juegos.
    lib_busy: Arc<AtomicBool>,
    profile_asm: crate::library::BlobAssembler,
    profile_sent: (u8, Instant),
    perm_at: Instant,
    started: Instant,
    power_done: bool,
    clip_ok: bool,
    files_ok: bool,
    clip: crate::library::ClipSync,
    clip_state: crate::library::ClipState,
    file: Option<IncomingFile>,
    desk_at: Instant,
}

/// Archivo que está llegando del PC1.
struct IncomingFile {
    recv: crate::library::FileRecv,
    out: std::fs::File,
    part: std::path::PathBuf,
    last_ack: Instant,
    done: bool,
}

impl Drop for IncomingFile {
    /// Se cortó a medias: fuera el «.part» (solo el de este envío).
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// Carpeta de los archivos recibidos.
pub fn downloads_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into()).join("Downloads").join("Bridge;Gate")
}

/// MACs de este PC (se calculan una vez).
fn my_macs() -> Vec<String> {
    static M: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    M.get_or_init(win::clipboard::macs).clone()
}

impl Drop for Session {
    /// Se salga como se salga de `serve` (también por un error), ni la captura sigue en marcha ni
    /// quedan teclas pulsadas.
    fn drop(&mut self) {
        self.stop();
    }
}

impl Session {
    fn release_held(&mut self) {
        for e in self.held.release() {
            inject::apply(e);
        }
        self.keys = Default::default();
    }

    fn stop(&mut self) {
        self.release_held();
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        if let Some(a) = self.audio.take() {
            let _ = a.join();
        }
    }
}

/// Agente: estado que se enseña al PC1 mientras se desbloquea el PC para abrir un juego.
static UNLOCK_STATUS: Mutex<Option<crate::library::GameStatus>> = Mutex::new(None);
/// La sesión empezó con el PC bloqueado: al salir de un juego (o desconectarse) se vuelve a bloquear.
static RELOCK: AtomicBool = AtomicBool::new(false);

fn lock_pc() {
    info!("vuelvo a bloquear el PC (la sesión empezó en la pantalla de bloqueo)");
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

/// Agente: el PC1 pide un juego con el PC bloqueado → se desbloquea (con el PIN guardado, o lo
/// escribe él viendo la pantalla) y el Puente del usuario lo abre al tomar el relevo.
fn agent_launch(peer: &str, id: &str, denied: &[String]) {
    let Some(g) = store::exported_library().1.into_iter().find(|g| g.id == id && !denied.contains(&g.id)) else {
        warn!("el PC1 pidió un juego al que no tiene acceso: {id}");
        return;
    };
    // (un desbloqueo a la vez: dos a la vez mezclarían las teclas del PIN)
    static UNLOCKING: AtomicBool = AtomicBool::new(false);
    static ATTEMPTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if UNLOCKING.load(Ordering::SeqCst) {
        return;
    }
    store::set_marker("pendiente.json", peer, id);
    // Vigía (PC desbloqueado, Puente cerrado): no hay que desbloquear; el Puente del usuario se
    // está abriendo y abrirá el juego al tomar el relevo.
    if win::service::watch_mode() {
        info!("juego pedido con Puente cerrado: {} (se abre al tomar el relevo)", g.name);
        *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus { state: "abriendo".into(), name: g.name, msg: "Abriendo Bridge;Gate en el otro PC…".into(), desk: String::new() });
        win::service::open_user_puente();
        return;
    }
    // Nunca se enseña la pantalla de bloqueo sin que el PC1 lo pida («Ver el escritorio»).
    let Some(pin) = store::unlock_pin() else {
        info!("juego pedido con el PC bloqueado: {} (sin PIN guardado)", g.name);
        *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus {
            state: "error".into(),
            name: g.name,
            msg: "el PC está bloqueado y no tiene PIN guardado: desbloquéalo con «Ver el escritorio» y se abrirá el juego".into(),
            desk: String::new(),
        });
        return;
    };
    let retry = ATTEMPTS.fetch_add(1, Ordering::SeqCst) > 0;
    info!("juego pedido con el PC bloqueado: {} (desbloqueo automático{})", g.name, if retry { ", reintento" } else { "" });
    *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus { state: "desbloqueando".into(), name: g.name, msg: "Desbloqueando el PC…".into(), desk: String::new() });
    UNLOCKING.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        win::desktop::type_unlock(&pin, retry);
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(500));
            if !win::desktop::session_locked() {
                break;
            }
        }
        if win::desktop::session_locked() {
            warn!("el PIN guardado no ha desbloqueado el PC");
            if let Some(st) = &mut *UNLOCK_STATUS.lock().unwrap() {
                st.msg = "no se pudo desbloquear con el PIN guardado: pulsa el juego para reintentar (o desbloquéalo con «Ver el escritorio»)".into();
                st.state = "error".into();
            }
        }
        UNLOCKING.store(false, Ordering::SeqCst);
    });
}

/// Envía el estado del juego al PC1 si cambió, cada 2 s, o si `now`.
fn send_game_status(transport: &Transport, s: &mut Session, now: bool) {
    let mut st = if win::desktop::is_agent() { UNLOCK_STATUS.lock().unwrap().clone().unwrap_or_default() } else { win::library::status() };
    st.desk = s.desk_why.clone();
    // al salir del juego, de vuelta a la pantalla de bloqueo si la sesión empezó ahí
    if RELOCK.load(Ordering::SeqCst)
        && matches!(s.game_sent.1.state.as_str(), "abriendo" | "jugando" | "cerrando")
        && matches!(st.state.as_str(), "cerrado" | "ninguno" | "error" | "")
    {
        RELOCK.store(false, Ordering::SeqCst);
        lock_pc();
    }
    if now || st != s.game_sent.1 || s.game_sent.0.elapsed() > Duration::from_secs(2) {
        let mut p = s.game_req.to_le_bytes().to_vec();
        p.extend_from_slice(&serde_json::to_vec(&st).unwrap_or_default());
        send(transport, &s.tx, kind::GAME_STATUS, &p);
        s.game_sent = (Instant::now(), st);
    }
}

/// El estado de la sala: en un paquete si cabe; si no (4+ jugadores), troceado en ROOM_PART.
/// (Un PC1 de la 448 o anterior no entiende ROOM_PART: con la sala grande no ve los cambios,
/// pero antes este paquete cerraba el programa del PC2.)
fn send_room(t: &Transport, tx: &Mutex<Crypto>, json: &[u8]) {
    if json.len() <= net::MAX_PAYLOAD {
        send(t, tx, kind::ROOM, json);
    } else {
        for p in crate::library::split_blob("sala", json) {
            send(t, tx, kind::ROOM_PART, &p);
        }
    }
}

fn send(t: &Transport, tx: &Mutex<Crypto>, k: u8, payload: &[u8]) {
    let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
    tx.lock().unwrap().seal(k, payload, &mut out);
    t.send(&out);
}

/// Cabe en un datagrama.
fn truncate(msg: &str) -> String {
    let mut m = msg.to_string();
    while m.len() > 900 {
        m.pop();
    }
    m
}

/// Identificador estable de una GPU (los objetos COM cambian al volver a enumerar).
fn luid(a: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> (u32, i32) {
    unsafe { a.GetDesc1() }.map(|d| (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart)).unwrap_or_default()
}

/// Monitor a seguir en modo automático: el del juego abierto desde Puente o, si no hay, el de la
/// ventana activa.
fn follow_target(mons: &[capture::Monitor]) -> Option<usize> {
    follow_window(mons, win::library::game_window())
}

fn follow_window(mons: &[capture::Monitor], game: Option<windows::Win32::Foundation::HWND>) -> Option<usize> {
    let fg = game.and_then(screens::monitor_of).or_else(screens::foreground_monitor)?;
    mons.iter().position(|m| m.name.eq_ignore_ascii_case(&fg))
}

/// Monitor por defecto: la pantalla virtual si está activa; si no, el del juego.
fn default_target(mons: &[capture::Monitor], vdisp: &Option<VirtualDisplay>) -> Option<usize> {
    match vdisp {
        Some(v) => mons.iter().position(|m| m.name.eq_ignore_ascii_case(&v.name)),
        None => follow_target(mons),
    }
}

fn cap_index(cap: &Screens, mons: &[capture::Monitor]) -> Option<usize> {
    cap.name().and_then(|n| mons.iter().position(|m| m.name.eq_ignore_ascii_case(n)))
}

/// Enciende la pantalla virtual y espera a que la captura la vea (actualiza `mons`).
fn start_virtual(size: (u32, u32), fps: u32, gpu: &str, mons: &mut Vec<capture::Monitor>) -> Option<VirtualDisplay> {
    if !vdisplay::present() {
        // Solo se instala si el PC1 la pide (Ctrl+Alt+Mayús+V): pide permiso en el PC2.
        vdisplay::ensure_in_background();
        warn!("la pantalla virtual no está instalada: se pide permiso en el PC2 para instalarla");
        return None;
    }
    let v = match VirtualDisplay::start(size.0, size.1, fps, gpu) {
        Ok(v) => v,
        Err(e) => {
            warn!("pantalla virtual no disponible: {e:#}; se usan los monitores físicos");
            return None;
        }
    };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(4) {
        if let Ok(m) = capture::monitors() {
            // (esperar también a que Windows la haya colocado: si no, el ratón iría a otro sitio)
            if m.iter().any(|x| x.name.eq_ignore_ascii_case(&v.name) && x.desktop.left == 0 && x.desktop.top == 0) {
                *mons = m;
                return Some(v);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    warn!("la captura no ve la pantalla virtual {}: se usan los monitores físicos", v.name);
    None // al soltarla se restauran las pantallas
}

/// "Solo el juego": la ventana del juego abierto desde Puente o, si no hay, imagen negra.
fn game_view(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device, ctx: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext, size: (u32, u32), cursor: bool, keyboard: bool) -> Result<Screens> {
    // (quien tiene el teclado ve el lanzador mientras el juego se abre: puede tener que iniciar sesión)
    if let Some(h) = win::library::game_window().or_else(|| if keyboard { win::library::launcher_window() } else { None }) {
        // Windows 10: su captura de ventanas pinta un recuadro amarillo alrededor del juego (solo
        // Windows 11 deja quitarlo). Ahí, primero el recorte del monitor, que no lo pinta.
        if !border_removable() && !several_groups() && crop_safe(h) && CROP_FAILED.lock().unwrap().is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            if let Ok(m) = capture::monitors() {
                match Screens::window_crop(device, ctx, &m, h) {
                    Ok(s) => return Ok(s),
                    Err(e) => {
                        // (sin esto se reintentaba cada medio segundo y el vídeo caía a 4 fps)
                        *CROP_FAILED.lock().unwrap() = Some(Instant::now());
                        warn!("no se pudo recortar el monitor (se reintenta en 1 min): {e:#}");
                    }
                }
            }
        }
        match Screens::window(device, ctx, h, cursor) {
            Ok(s) => return Ok(s),
            Err(e) => warn!("no se pudo capturar la ventana del juego: {e:#}"),
        }
    }
    Screens::blank(device, ctx, size)
}

/// ¿Se puede recortar la zona del juego del monitor sin enseñar nada más? Solo si el juego ya
/// está abierto del todo y su ventana está delante: mientras carga (ventana vacía o negra) o con
/// otra cosa encima, el recorte enseñaba lo de detrás (escritorio, otras ventanas).
fn crop_safe(h: windows::Win32::Foundation::HWND) -> bool {
    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    fg == h && win::library::status().state == "jugando"
}

/// ¿Hay más de una captura en marcha? Windows solo deja capturar el monitor a una por programa: con
/// otra más, todas usan la ventana del juego (el recuadro amarillo ya sale por la otra, y así nadie
/// intenta cada minuto un recorte que no puede funcionar).
fn several_groups() -> bool {
    GROUPS.lock().unwrap().iter().filter(|g| !g.dead.load(Ordering::Relaxed)).count() > 1
}

/// El recorte del monitor dejó de dar imagen hace poco (en Windows 10 se usa la captura de ventana).
static CROP_FAILED: Mutex<Option<Instant>> = Mutex::new(None);

/// ¿Deja Windows capturar una ventana sin el recuadro amarillo? (Windows 11 / Server 2022: 20348+)
fn border_removable() -> bool {
    static B: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *B.get_or_init(|| win::diag::reg_string(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild").and_then(|b| b.trim().parse::<u32>().ok()).is_some_and(|b| b >= 20348))
}

/// Encierra el ratón del PC2 en un rectángulo (None = libre).
fn clip_cursor(r: Option<windows::Win32::Foundation::RECT>) {
    use windows::Win32::UI::WindowsAndMessaging::ClipCursor;
    unsafe {
        let _ = ClipCursor(r.as_ref().map(|r| r as *const _));
    }
}

/// Zona de dentro de una ventana, en coordenadas de pantalla (sin barra de título ni bordes).
fn client_rect_screen(h: windows::Win32::Foundation::HWND) -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::{Foundation::{POINT, RECT}, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::GetClientRect};
    unsafe {
        let mut r = RECT::default();
        let mut tl = POINT::default();
        (GetClientRect(h, &mut r).is_ok() && ClientToScreen(h, &mut tl).as_bool() && r.right > 50 && r.bottom > 50).then(|| RECT { left: tl.x, top: tl.y, right: tl.x + r.right, bottom: tl.y + r.bottom })
    }
}

/// Si el ratón está fuera de `r`, lo pone en el centro (al empezar a encerrarlo).
/// Zona de dentro del juego donde está encerrado el ratón (pantalla), si lo está.
static GAME_CLIENT: Mutex<Option<windows::Win32::Foundation::RECT>> = Mutex::new(None);

fn center_cursor_in(r: &windows::Win32::Foundation::RECT) {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos}};
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() && (p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom) {
            let _ = SetCursorPos((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        }
    }
}

/// Al terminar el streaming, el ratón vuelve a quedar libre.
struct Unclip;

impl Drop for Unclip {
    fn drop(&mut self) {
        clip_cursor(None);
    }
}

/// Abre la captura pedida, solo con monitores de la GPU donde trabaja el codificador.
fn open_view(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device, ctx: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext, mons: &[capture::Monitor], sel: Option<usize>, dev_luid: (u32, i32)) -> Result<Screens> {
    let adapter_of = mons.iter().position(|m| luid(&m.adapter) == dev_luid).context("no queda ningún monitor en la GPU de captura")?;
    let sel = match sel {
        Some(i) if i < mons.len() && luid(&mons[i].adapter) != dev_luid => {
            warn!("{} va en otra GPU: se usa {}", mons[i].name, mons[adapter_of].name);
            Some(adapter_of)
        }
        s => s,
    };
    Screens::open(device, ctx, mons, sel, adapter_of)
}

// ---------------------------------------------------------------- captura compartida
//
// Los invitados que ven lo mismo (solo el juego, misma resolución y fps) comparten una sola
// captura y codificación: menos trabajo para la GPU y sin chocar con el límite de sesiones de
// NVENC. Cada uno sigue recibiendo su copia cifrada, con su numeración, su FEC y su ritmo.

/// Por qué deja un invitado su captura.
enum Exit {
    /// Sigue, pero con su propia captura (pide otra cosa o va muy por debajo del resto).
    Alone,
    /// La captura falló: se vuelve a arrancar.
    Failed(String),
    /// Se ha ido.
    Gone,
}

#[derive(Default)]
struct SinkExit {
    why: Mutex<Option<Exit>>,
    cv: std::sync::Condvar,
}

impl SinkExit {
    fn set(&self, e: Exit) {
        let mut w = self.why.lock().unwrap();
        if w.is_none() {
            *w = Some(e);
        }
        self.cv.notify_all();
    }
}

/// Un invitado que recibe el vídeo de una captura (propia o compartida).
struct Sink {
    shared: Arc<Shared>,
    hello: Hello,
    exit: Arc<SinkExit>,
    transport: Arc<Transport>,
    tx: Arc<Mutex<Crypto>>,
    pacer: Pacer,
    rc: RateController,
    decision: cc::Decision,
    /// Últimos frames enviados con su número en NVENC (para recuperar sin keyframe).
    sent_ts: std::collections::VecDeque<(u32, u64)>,
    last_rfi: Option<(u32, u8)>,
    /// El próximo frame ya no usa lo que este invitado perdió: se le marca como de recuperación.
    recovering: bool,
    /// Última clave que se le envió (número y cuándo).
    last_key: Option<(u32, Instant)>,
    /// Bytes realmente enviados desde el último informe (para distinguir "red llena" de "nada que enviar").
    sent_bytes: u64,
    sent_t: Instant,
    /// Cuándo entró.
    since: Instant,
    /// Desde cuándo va muy por debajo del resto.
    behind: Option<Instant>,
    /// Para el reenvío entre invitados.
    id: u64,
    /// Lo que informa en el segundo en curso: retraso máx (µs), recibidos, perdidos.
    sec: (u32, u64, u64),
    /// El segundo anterior: retraso (ms), pérdida (%), recibidos.
    last: (f64, f64, u64),
    /// Cómo le va recibiendo directo (media): retraso (ms) y pérdida (%).
    base: Option<(f64, f64)>,
    /// Le llega el vídeo a través de otro invitado / lo reenvía a otros.
    relayed: bool,
    serving: bool,
}

impl Sink {
    /// Se le acaba de enviar una clave y aún no ha podido llegarle: otra no arregla nada y, con la red
    /// llena, la llena más (en un corte se mandaban hasta 10 en 5 s).
    fn key_on_the_way(&self) -> bool {
        let delay = self.last.0.max(self.sec.0 as f64 / 1000.0).clamp(0.0, 550.0);
        self.last_key.is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(150 + delay as u64))
    }

    fn new(transport: Arc<Transport>, tx: Arc<Mutex<Crypto>>, shared: Arc<Shared>, hello: Hello, exit: Arc<SinkExit>) -> Self {
        let (w, h, fps) = share_key(&hello);
        let mut rc = RateController::new(hello.bitrate_kbps.clamp(500, 150_000), (w, h), fps, Instant::now());
        if sharp(&hello) {
            rc = rc.sharp();
        }
        Self {
            decision: rc.decision(),
            rc,
            pacer: Pacer::spawn(transport.clone(), tx.clone()),
            transport,
            tx,
            shared,
            hello,
            exit,
            sent_ts: Default::default(),
            last_rfi: None,
            recovering: false,
            last_key: None,
            sent_bytes: 0,
            sent_t: Instant::now(),
            since: Instant::now(),
            behind: None,
            id: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, Ordering::Relaxed)
            },
            sec: (0, 0, 0),
            last: (0.0, 0.0, 0),
            base: None,
            relayed: false,
            serving: false,
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        // (si nadie ha dicho nada —p. ej. el hilo de captura se ha caído—, que se vuelva a arrancar)
        self.exit.set(Exit::Failed("fallo interno del hilo de captura".into()));
    }
}

/// Resolución y fps que pide el PC1 (lo que tiene que coincidir para compartir).
fn share_key(h: &Hello) -> (u32, u32, u32) {
    (h.width.clamp(320, 7680) & !1, h.height.clamp(240, 4320) & !1, h.fps.clamp(10, 240))
}

/// Una captura en marcha y quién está esperando para entrar.
struct Group {
    /// (ancho, alto, fps, códec) si se le puede unir alguien; None si no (escritorio, agente, aparte).
    key: Mutex<Option<(u32, u32, u32, String)>>,
    joining: Mutex<Vec<Sink>>,
    /// Captura aparte de alguien que salió de una compartida: no se le une nadie.
    private: bool,
    /// Cómo avisar a cada invitado aunque el hilo de la captura no responda.
    exits: Mutex<Vec<std::sync::Weak<SinkExit>>>,
    /// El vigía la dio por perdida: si el hilo vuelve, que acabe sin enviar nada.
    dead: AtomicBool,
}

static GROUPS: Mutex<Vec<Arc<Group>>> = Mutex::new(Vec::new());

impl Group {
    fn set_key(&self, k: Option<(u32, u32, u32, String)>) {
        *self.key.lock().unwrap() = k;
    }

    /// El hilo se ha quedado clavado en la gráfica: se le deja y cada invitado arranca otra captura.
    fn abandon(&self) {
        self.dead.store(true, Ordering::SeqCst);
        // (primero fuera de la lista: así no entra nadie más)
        GROUPS.lock().unwrap().retain(|g| !std::ptr::eq(Arc::as_ptr(g), self));
        for e in self.exits.lock().unwrap().drain(..).filter_map(|e| e.upgrade()) {
            e.set(Exit::Failed("la gráfica no responde: se arranca otra captura".into()));
        }
        drop(std::mem::take(&mut *self.joining.lock().unwrap()));
    }

    /// Sin invitados: se cierra (y deja de aceptar a nadie) si tampoco hay nadie esperando para entrar.
    fn finish(&self) -> bool {
        let mut groups = GROUPS.lock().unwrap();
        let empty = self.joining.lock().unwrap().is_empty();
        if empty {
            groups.retain(|g| !std::ptr::eq(Arc::as_ptr(g), self));
        }
        empty
    }
}

/// Quita la captura de la lista al acabar (bien o mal); quien esperaba para entrar vuelve a empezar.
struct GroupGuard(Arc<Group>);

impl Drop for GroupGuard {
    fn drop(&mut self) {
        GROUPS.lock().unwrap().retain(|g| !Arc::ptr_eq(g, &self.0));
        drop(std::mem::take(&mut *self.0.joining.lock().unwrap()));
    }
}

/// Prototipo de nitidez: si lo pide y puede con HEVC (con H.264 no compensa encoger menos).
fn sharp(h: &Hello) -> bool {
    h.sharp && h.codecs.iter().any(|c| c == "hevc")
}

/// Cuánto puede pesar una imagen: 3 veces la media si todos usan la nitidez y tienen el esqueleto para
/// tapar la espera. Solo con poca red: con más de 3 Mbps apenas se gana nitidez. (El envío, al ritmo de
/// siempre: más repartido, la espera se dispara; simred::banco_red_nitidez.)
fn vbv_frames(sinks: &[Sink], skel: bool, kbps: u32) -> f32 {
    if skel && kbps <= 3000 && sinks.iter().all(|s| sharp(&s.hello) && s.hello.skel && !s.relayed) { 3.0 } else { 1.0 }
}

/// Caudal para el codificador del detalle: lo del control de congestión sin la paridad del FEC
/// ni el esqueleto.
fn det_kbps(d: &cc::Decision, skel_kbps: u32) -> u32 {
    d.video_kbps().saturating_sub(skel_kbps).max(300)
}

fn announce(sinks: &[Sink], cfg: &Config) -> Result<()> {
    for s in sinks {
        // (el esqueleto, solo a quien lo pidió y le llega directo)
        let mut c = cfg.clone();
        if !s.hello.skel || s.relayed {
            c.skel_kbps = 0;
        }
        let json = serde_json::to_vec(&c)?;
        *s.shared.config.lock().unwrap() = Some(c);
        send(&s.transport, &s.tx, kind::CONFIG, &json);
    }
    Ok(())
}

fn clear_sent(sinks: &mut [Sink]) {
    for s in sinks {
        s.sent_ts.clear();
    }
}

/// Saca a un invitado de la captura compartida (seguirá con la suya).
fn detach(sinks: &mut Vec<Sink>, i: usize) {
    let s = sinks.remove(i);
    if s.relayed || s.serving {
        relay_send(&s, &net::RelayMsg::Stop { id: u32::MAX }); // (con su captura, todo directo)
    }
    s.exit.set(Exit::Alone);
}

fn relay_send(s: &Sink, m: &net::RelayMsg) {
    if let Ok(j) = serde_json::to_vec(m) {
        send(&s.transport, &s.tx, kind::RELAY, &j);
    }
}

// ---------------------------------------------------------------- reenvío entre invitados
//
// Si la subida de este PC no da para mandar el vídeo a todos, uno de los invitados (el que mejor
// lo recibe) lo reenvía a los demás tal cual, cifrado con una clave del grupo. Red de seguridad:
// a quien le vaya peor así, vuelve a recibirlo directo.

/// Enlace reenviador → seguidor.
struct RelayLink {
    id: u32,
    follower: u64,
    since: Instant,
    /// Confirmado por el reenviador (bit 0) y por el seguidor (bit 1).
    ups: u8,
    live: bool,
    /// Segundos seguidos yéndole peor que directo.
    bad: u8,
}

struct Chain {
    relay: u64,
    crypto: Arc<Mutex<Crypto>>,
    links: Vec<RelayLink>,
}

#[derive(Default)]
struct Relaying {
    chain: Option<Chain>,
    /// No se vuelve a intentar antes de esto (tras un fallo o una vuelta a directo).
    cool: Option<Instant>,
    /// Segundos seguidos con varios invitados congestionados a la vez.
    congested: u32,
}

impl Relaying {
    /// Reenviador y su cifrado, si hay algún seguidor recibiendo ya a través de él.
    fn active(&self) -> Option<(u64, Arc<Mutex<Crypto>>)> {
        self.chain.as_ref().filter(|c| c.links.iter().any(|l| l.live)).map(|c| (c.relay, c.crypto.clone()))
    }

    fn stop_link(sinks: &mut [Sink], relay: u64, l: &RelayLink) {
        for s in sinks.iter_mut() {
            if s.id == relay || s.id == l.follower {
                relay_send(s, &net::RelayMsg::Stop { id: l.id });
            }
            if s.id == l.follower && s.relayed {
                s.relayed = false;
                s.last_rfi = None;
                s.last_key = None;
                s.shared.idr.store(true, Ordering::SeqCst); // (otra vez directo: empieza con keyframe)
            }
        }
    }

    fn give_up(&mut self, secs: u64) {
        self.cool = Some(Instant::now() + Duration::from_secs(secs));
        self.congested = 0;
    }

    /// Mensajes de los clientes (cada vuelta) y quién se ha ido.
    fn poll(&mut self, sinks: &mut [Sink]) {
        let msgs: Vec<(u64, net::RelayMsg)> = sinks.iter().flat_map(|s| std::mem::take(&mut *s.shared.relay_in.lock().unwrap()).into_iter().map(move |m| (s.id, m))).collect();
        let Some(c) = self.chain.as_mut() else { return };
        let mut failed = false;
        for (from, m) in msgs {
            match m {
                net::RelayMsg::Cands { id, list } => {
                    if let Some(l) = c.links.iter().find(|l| l.id == id) {
                        let to = if from == c.relay { l.follower } else { c.relay };
                        if let Some(s) = sinks.iter().find(|s| s.id == to) {
                            relay_send(s, &net::RelayMsg::Cands { id, list });
                        }
                    }
                }
                net::RelayMsg::Up { id, ok } => {
                    let Some(i) = c.links.iter().position(|l| l.id == id) else { continue };
                    if !ok {
                        info!("reenvío: no se pudo conectar a los dos invitados entre sí");
                        let l = c.links.remove(i);
                        Self::stop_link(sinks, c.relay, &l);
                        failed = true;
                        continue;
                    }
                    let l = &mut c.links[i];
                    l.ups |= if from == c.relay { 1 } else { 2 };
                    if l.ups == 3 && !l.live {
                        l.live = true;
                        l.since = Instant::now();
                        let follower = l.follower;
                        for s in sinks.iter_mut() {
                            if s.id == follower {
                                s.relayed = true;
                                s.last_rfi = None;
                            }
                            if s.id == c.relay {
                                s.serving = true;
                            }
                        }
                        // (desde ya, el seguidor lo recibe del otro: empieza con keyframe)
                        sinks[0].last_key = None;
                        sinks[0].shared.idr.store(true, Ordering::SeqCst);
                        info!("reenvío: un invitado recibe ahora el vídeo a través de otro (menos subida para este PC)");
                    }
                }
                _ => {}
            }
        }
        // ¿Se ha ido alguien?
        if !sinks.iter().any(|s| s.id == c.relay) {
            info!("reenvío: el invitado que reenviaba se ha ido: todos otra vez directo");
            for l in std::mem::take(&mut c.links) {
                Self::stop_link(sinks, c.relay, &l);
            }
        }
        let relay = c.relay;
        c.links.retain(|l| {
            let here = sinks.iter().any(|s| s.id == l.follower);
            if !here {
                if let Some(s) = sinks.iter().find(|s| s.id == relay) {
                    relay_send(s, &net::RelayMsg::Stop { id: l.id });
                }
            }
            here
        });
        if c.links.is_empty() {
            for s in sinks.iter_mut() {
                s.serving = false;
            }
            self.chain = None;
            self.give_up(if failed { 120 } else { 60 });
        }
    }

    /// Cada segundo: ¿empezar?, ¿le va peor a alguien?
    fn tick(&mut self, sinks: &mut [Sink]) {
        if let Some(c) = self.chain.as_mut() {
            let relay = c.relay;
            let mut gone = Vec::new();
            for (i, l) in c.links.iter_mut().enumerate() {
                if !l.live {
                    if l.since.elapsed() > Duration::from_secs(8) {
                        info!("reenvío: los invitados no llegan a conectarse entre sí");
                        gone.push(i);
                    }
                    continue;
                }
                let Some(f) = sinks.iter().find(|s| s.id == l.follower) else { continue };
                let (qd, loss, recv) = f.last;
                let (bqd, bloss) = f.base.unwrap_or((qd, loss));
                // (los primeros 2 s, el keyframe del cambio)
                if l.since.elapsed() < Duration::from_secs(2) {
                    continue;
                }
                let worse = recv == 0 || qd > bqd + 25.0 || loss > bloss + 1.0;
                l.bad = if worse { l.bad + if recv == 0 { 3 } else { 1 } } else { 0 };
                if l.bad >= 3 {
                    info!("reenvío: a un invitado le va peor así ({} recibidos, retraso {:.0} ms frente a {:.0}, pérdida {:.1} % frente a {:.1}): vuelve a directo", recv, qd, bqd, loss, bloss);
                    gone.push(i);
                }
            }
            for i in gone.into_iter().rev() {
                let l = c.links.remove(i);
                Self::stop_link(sinks, relay, &l);
            }
            if c.links.is_empty() {
                for s in sinks.iter_mut() {
                    s.serving = false;
                }
                self.chain = None;
                self.give_up(60);
            }
            return;
        }
        let force = std::env::var("PUENTE_RELE").is_ok_and(|v| v == "forzar");
        if sinks.iter().filter(|s| s.hello.relay).count() < 2 || self.cool.is_some_and(|t| Instant::now() < t) || std::env::var("PUENTE_RELE").is_ok_and(|v| v == "no") {
            self.congested = 0;
            return;
        }
        // Varios congestionados a la vez → el cuello de botella es la subida de este PC.
        let n = sinks.iter().filter(|s| s.hello.relay && s.last.2 > 0 && (s.last.0 > 30.0 || s.last.1 > 2.0)).count();
        self.congested = if n >= 2 && n * 2 >= sinks.len() { self.congested + 1 } else { 0 };
        if !(force || self.congested >= 3) {
            return;
        }
        // El que mejor lo recibe reenvía a los demás.
        let Some(r) = sinks.iter().filter(|s| s.hello.relay).max_by_key(|s| s.decision.kbps).map(|s| s.id) else { return };
        let others: Vec<u64> = sinks.iter().filter(|s| s.hello.relay && s.id != r).map(|s| s.id).collect();
        info!("reenvío: {} — un invitado reenviará el vídeo a los otros {}", if force { "forzado" } else { "la subida de este PC no da para todos" }, others.len());
        let key: [u8; 32] = rand::random();
        let km = net::RelayMsg::Key { key: B64.encode(key) };
        let mut links = Vec::new();
        for s in sinks.iter().filter(|s| s.id == r || others.contains(&s.id)) {
            relay_send(s, &km);
        }
        for f in others {
            let id: u32 = rand::random::<u32>() & 0x7fff_ffff;
            let secret = B64.encode(rand::random::<[u8; 32]>());
            for s in sinks.iter() {
                if s.id == r || s.id == f {
                    relay_send(s, &net::RelayMsg::Peer { id, secret: secret.clone(), serve: s.id == r });
                }
            }
            links.push(RelayLink { id, follower: f, since: Instant::now(), ups: 0, live: false, bad: 0 });
        }
        self.chain = Some(Chain { relay: r, crypto: Arc::new(Mutex::new(Crypto::new(&key, net::Dir::HostToClient))), links });
        self.congested = 0;
        self.give_up(0);
    }
}

/// Cierra el segundo de estadísticas de cada invitado (y su referencia cuando recibe directo).
fn close_second(sinks: &mut [Sink]) {
    for s in sinks.iter_mut() {
        let (qd, recv, lost) = std::mem::take(&mut s.sec);
        let loss = lost as f64 * 100.0 / (recv + lost).max(1) as f64;
        s.last = (qd as f64 / 1000.0, loss, recv);
        if !s.relayed && recv > 0 {
            s.base = Some(match s.base {
                Some((q, l)) => (q * 0.8 + s.last.0 * 0.2, l * 0.8 + loss * 0.2),
                None => (s.last.0, loss),
            });
        }
    }
}

/// Lo que se codifica para todo el grupo: lo que aguanta el peor (bitrate, resolución y fps).
fn group_decision(sinks: &[Sink]) -> cc::Decision {
    let mut d = sinks.iter().map(|s| s.decision).min_by_key(|d| d.video_kbps()).expect("sin invitados");
    for s in sinks {
        d.level = d.level.max(s.decision.level);
        d.fps_div = d.fps_div.max(s.decision.fps_div);
    }
    d
}

/// Hilo de la captura: corre mientras le quede algún invitado.
fn run_group(group: Arc<Group>, first: Sink, monitor: usize) {
    let guard = GroupGuard(group);
    let mut sinks = vec![first];
    if let Err(e) = produce(&guard.0, &mut sinks, monitor) {
        let msg = format!("{e:#}");
        for s in &sinks {
            s.exit.set(Exit::Failed(msg.clone()));
        }
    }
    drop(guard);
}

/// Hilo de cada invitado: entra en la captura de otro que ve lo mismo o arranca la suya, y espera.
fn stream(transport: Arc<Transport>, tx: Arc<Mutex<Crypto>>, shared: Arc<Shared>, monitor: usize, hello: Hello) -> Result<()> {
    let mut alone = false;
    loop {
        let exit = Arc::new(SinkExit::default());
        let mut sink = Some(Sink::new(transport.clone(), tx.clone(), shared.clone(), hello.clone(), exit.clone()));
        let share = !alone && !win::desktop::is_agent() && shared.game_only.load(Ordering::SeqCst) && shared.quality.lock().unwrap().is_none() && std::env::var_os("PUENTE_SIN_COMPARTIR").is_none();
        if share {
            let want = share_key(&hello);
            let groups = GROUPS.lock().unwrap();
            let fits = |k: &(u32, u32, u32, String)| (k.0, k.1, k.2) == want && hello.codecs.iter().map(String::as_str).chain(["h264"]).any(|c| c == k.3);
            if let Some(g) = groups.iter().find(|g| g.key.lock().unwrap().as_ref().is_some_and(fits)) {
                info!("captura compartida: este invitado ve lo mismo que otro y usa su codificación");
                g.exits.lock().unwrap().push(Arc::downgrade(&exit));
                g.joining.lock().unwrap().push(sink.take().unwrap());
            }
        }
        if let Some(sink) = sink {
            let g = Arc::new(Group { key: Mutex::new(None), joining: Mutex::new(Vec::new()), private: !share, exits: Mutex::new(vec![Arc::downgrade(&exit)]), dead: AtomicBool::new(false) });
            GROUPS.lock().unwrap().push(g.clone());
            std::thread::Builder::new().name("captura".into()).spawn(move || run_group(g, sink, monitor))?;
        }
        let mut why = exit.why.lock().unwrap();
        loop {
            match why.take() {
                Some(Exit::Alone) => {
                    alone = true;
                    break;
                }
                Some(Exit::Failed(e)) => anyhow::bail!(e),
                Some(Exit::Gone) => return Ok(()),
                None => {}
            }
            if shared.stop.load(Ordering::SeqCst) {
                // (la captura lo quita en su siguiente vuelta; se le da un momento para que lo haga)
                let _ = exit.cv.wait_timeout_while(why, Duration::from_secs(1), |w| w.is_none());
                return Ok(());
            }
            why = exit.cv.wait_timeout(why, Duration::from_millis(100)).unwrap().0;
        }
    }
}

/// Vigía del bucle de vídeo: si deja de dar vueltas, anota en qué paso se ha quedado. (Una vez, tras
/// reconectar, se quedó esperando algo en la primera imagen, sin ningún error en el registro.) Si lleva
/// 5 s dentro de una llamada a la gráfica, no va a volver: se arranca otra captura.
struct Vigia {
    last: Arc<std::sync::atomic::AtomicU64>,
    stop: Arc<AtomicBool>,
}

impl Vigia {
    fn new(group: Arc<Group>) -> Self {
        /// Capturas abandonadas (cada una deja un hilo y su codificador colgados: con tope).
        static LOST: AtomicU32 = AtomicU32::new(0);
        let last = Arc::new(std::sync::atomic::AtomicU64::new(win::now_us()));
        let stop = Arc::new(AtomicBool::new(false));
        let (l, s, step) = (last.clone(), stop.clone(), win::step_of_thread());
        let _ = std::thread::Builder::new().name("vigia-video".into()).spawn(move || {
            let mut told = false;
            while !s.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                let ms = win::now_us().saturating_sub(l.load(Ordering::Relaxed)) / 1000;
                let at = step.load(Ordering::Relaxed);
                if ms > 2000 && !told {
                    warn!("vídeo: el bucle lleva {ms} ms parado (paso: {})", win::step_name(at));
                    told = true;
                } else if ms <= 2000 && told {
                    info!("vídeo: el bucle vuelve a andar");
                    told = false;
                }
                // (2-9: conversión, NVENC y esqueleto; preparar o cambiar de captura sí puede tardar)
                if ms > 5000 && (2..=9).contains(&at) && !s.load(Ordering::Relaxed) {
                    let n = LOST.fetch_add(1, Ordering::Relaxed) + 1;
                    if n > 3 {
                        warn!("vídeo: la gráfica se ha quedado clavada {n} veces: no se insiste más");
                    } else {
                        warn!("vídeo: clavado en «{}»: se deja esa captura y se arranca otra ({n})", win::step_name(at));
                        group.abandon();
                    }
                    return;
                }
            }
        });
        Self { last, stop }
    }

    fn beat(&self) {
        self.last.store(win::now_us(), Ordering::Relaxed);
        win::step(0);
    }
}

impl Drop for Vigia {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// (prueba) `PUENTE_PRUEBA_CLAVADO`: true una sola vez.
fn test_stuck() -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    std::env::var("PUENTE_PRUEBA_CLAVADO").is_ok_and(|v| v == "1") && !DONE.swap(true, Ordering::SeqCst)
}

/// Captura → conversión → codificación → envío a sus invitados.
fn produce(group: &Arc<Group>, sinks: &mut Vec<Sink>, monitor: usize) -> Result<()> {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    win::step(1);
    let vigia = Vigia::new(group.clone());
    let hello = sinks[0].hello.clone();
    let shared = sinks[0].shared.clone(); // (solo para arrancar: luego cada invitado tiene lo suyo)
    let mut fps = hello.fps.clamp(10, 240);
    let max_kbps = hello.bitrate_kbps.clamp(500, 150_000);
    let base_out = (hello.width.clamp(320, 7680) & !1, hello.height.clamp(240, 4320) & !1);

    let mut mons = monitors_awake();
    // Pantalla virtual (por defecto): resolución y Hz exactos del PC1, como pantalla principal.
    let gpu_name = mons.get(monitor).or(mons.first()).map(|m| m.gpu.clone()).unwrap_or_default();
    let mut vdisp: Option<VirtualDisplay> = None;
    let mut game_only = shared.game_only.load(Ordering::SeqCst);
    // (sin ninguna pantalla aunque se haya intentado despertar: la virtual, para no fallar)
    if (!game_only && shared.view_virtual.load(Ordering::SeqCst) == 1) || (mons.is_empty() && vdisplay::present()) {
        vdisp = start_virtual(base_out, fps, &gpu_name, &mut mons);
    }
    // Si no: se sigue al juego (monitor de la ventana activa; si no, el elegido al arrancar).
    let monitor = default_target(&mons, &vdisp).unwrap_or(monitor).min(mons.len().saturating_sub(1));
    let adapter = mons.get(monitor).context("no hay monitores")?.adapter.clone();
    let dev_luid = luid(&adapter);
    let (device, ctx) = win::create_device(Some(&adapter))?;
    // Prioridad alta en la GPU: si el juego la satura (p. ej. cargando), la captura y la
    // codificación no se quedan esperando.
    if let Ok(d) = windows::core::Interface::cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice>(&device) {
        let _ = unsafe { d.SetGPUThreadPriority(7) };
    }
    win::raise_gpu_priority(&device);
    // Sin vídeo por GPU (PC sin GPU o el Windows de la autoprueba): conversión y códec por CPU.
    let hw = match HwDevice::new(&device) {
        Ok(h) => Some(h),
        Err(e) => {
            warn!("sin codificación por GPU ({e:#}): uso la CPU (más lento)");
            None
        }
    };
    let mut cpu_conv = win::encode::CpuConv::default();
    let agent = win::desktop::is_agent();
    if agent {
        win::desktop::attach_input_desktop();
    }
    let mut desk_check = Instant::now();
    let mut cursor_on = shared.draw_cursor.load(Ordering::Relaxed);
    let mut cap = if game_only { game_view(&device, &ctx, base_out, cursor_on, sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed)))? } else { open_view(&device, &ctx, &mons, Some(monitor), dev_luid)? };
    let mut clipped = false;
    let _unclip = Unclip;
    let mut last_game_check = Instant::now();
    // (recorte del monitor porque la ventana del juego no daba imagen, y último intento)
    let (mut crop_forced, mut plan_b_at) = (false, None);
    let mut last_follow = Instant::now();
    // Seguimiento con calma: el otro monitor debe tener la ventana activa 1,5 s seguidos y no se
    // cambia más de una vez cada 5 s (si no, con ventanas en los dos monitores salta sin parar).
    let mut follow_cand: Option<(usize, Instant)> = None;
    let mut last_switch = Instant::now();
    let mut lost_since: Option<Instant> = None;
    let mut last_rescan = Instant::now();
    // última petición atendida (monitor, estirar, pantalla virtual)
    let mut view = (net::VIEW_DEFAULT, 0u8, vdisp.is_some() as u8);
    let mut picture = RECT::default(); // dónde va la imagen dentro del vídeo
    // Adónde apunta el ratón del PC1 con esta captura, y si es la que está puesta.
    let (mut mouse_map, mut map_set): (Option<(inject::AbsMap, f32)>, bool) = (None, false);
    let mut painter = match CursorPainter::new(&device, &ctx) {
        Ok(p) => Some(p),
        Err(e) => {
            warn!("no se podrá dibujar el cursor: {e:#}");
            None
        }
    };

    // Tamaño máximo del vídeo codificado (el PC1 puede pedir menos: modo batería).
    let mut enc_base = base_out;
    let mut cur_max_kbps = max_kbps;
    let mut decision = sinks[0].decision;
    // Esqueleto (prototipo): solo si algún invitado directo lo pide y hay vídeo por GPU. Su caudal
    // sale del del detalle.
    let mut skel: Option<win::esqueleto::SkelEnc> = None;
    let mut skel_k = 0u32;
    let mut src_probe = std::env::var_os("PUENTE_PRUEBA").map(|_| win::vproc::Probe::default());
    let mut skel_tried = false;
    // Losetas (prototipo «nitidez»): solo con un invitado directo que las pida.
    let mut tiles: Option<win::losetas::Watch> = None;
    let mut tiles_off = false;
    if let Some(h) = hw.as_ref().filter(|_| sinks.iter().any(|s| s.hello.skel && !s.relayed)) {
        skel_tried = true;
        match win::esqueleto::SkelEnc::open(h, base_out, fps, win::esqueleto::kbps_for(decision.kbps, 0)) {
            Ok(e) => {
                skel_k = e.kbps;
                skel = Some(e);
            }
            Err(e) => warn!("esqueleto: no se pudo abrir el codificador ({e:#}): sin esqueleto"),
        }
    }
    let kbps = det_kbps(&decision, skel_k);
    let mut out = base_out;
    let mut enc = None;
    for codec in hello.codecs.iter().map(String::as_str).chain(["h264"]) {
        match Encoder::open_any(hw.as_ref(), codec, out, fps, kbps) {
            Ok(e) => {
                enc = Some(e);
                break;
            }
            Err(e) => warn!("{e:#}"),
        }
    }
    let mut enc = enc.context("no se pudo abrir ningún codificador")?;
    let config = |enc: &Encoder, out: (u32, u32), kbps: u32, fps: u32| Config { codec: enc.codec.clone(), encoder: enc.name.clone(), width: out.0, height: out.1, fps, bitrate_kbps: kbps, version: net::PROTO_VERSION, rfi: enc.rfi(), skel_kbps: 0 };
    let mut cfg = config(&enc, out, kbps, fps);
    cfg.skel_kbps = skel_k;
    announce(sinks, &cfg)?;
    let mut was_shared = false;
    let mut relaying = Relaying::default();
    let mut sec_t = Instant::now();
    let mut cfg_tick = false;

    let mut vp: Option<VideoProc> = None;
    let mut in_views = HashMap::new();
    let mut out_views = HashMap::new();
    // Cada frame nuevo se codifica EN CUANTO llega (sin esperar a un "tick"), con un único límite:
    // no superar los FPS pedidos. Margen del 10 % para no descartar frames por variaciones mínimas.
    let mut base_gap = 1_000_000 / fps as u64 * 9 / 10;
    let mut min_gap = base_gap;
    let mut last_encode = 0u64;
    let mut captured_at = win::now_us(); // momento real de captura (para medir la latencia total)
    let mut dirty = true;
    let mut first = true;
    let mut stats_t = Instant::now();
    let (mut n_frames, mut n_bytes, mut enc_us_sum) = (0u64, 0u64, 0u64);
    // (diagnóstico: imágenes de recuperación sin clave y claves en los últimos 5 s)
    let (mut n_rec, mut n_idr) = (0u64, 0u64);
    // (por qué: arranque, pedida por un invitado, pérdida demasiado vieja, invalidar falló; RFI recibidas y descartadas)
    let mut why = [0u64; 6];
    let (mut send_last_us, mut send_gap_max, mut send_freezes) = (0u64, 0u64, 0u32);
    let mut gaps = crate::registro::Gaps::new();
    let mut out_kbps = 0.0f64; // salida real del codificador (media móvil)
    let (mut net_qd_max, mut net_recv, mut net_lost) = (0u32, 0u64, 0u64); // lo que informa el cliente

    let loop_t = Instant::now();
    loop {
        if group.dead.load(Ordering::SeqCst) {
            return Ok(()); // (el vigía ya arrancó otra)
        }
        vigia.beat();
        // ---- Invitados que entran en esta captura (ven lo mismo) y los que se van.
        for mut s in std::mem::take(&mut *group.joining.lock().unwrap()) {
            // (empieza a la calidad que ya llevan los demás: si no, se la bajaba a todos)
            if !sinks.is_empty() {
                s.rc.join(decision.kbps);
                s.decision = s.rc.decision();
            }
            info!("captura compartida: entra otro invitado ({} en total) · el vídeo va a {} kbps y este empieza a {}", sinks.len() + 1, decision.kbps, s.decision.kbps);
            if let Some(h) = hw.as_ref().filter(|_| !skel_tried && s.hello.skel) {
                skel_tried = true;
                match win::esqueleto::SkelEnc::open(h, base_out, fps, win::esqueleto::kbps_for(decision.kbps, 0)) {
                    Ok(e) => {
                        skel_k = e.kbps;
                        cfg.skel_kbps = skel_k;
                        skel = Some(e);
                    }
                    Err(e) => warn!("esqueleto: no se pudo abrir el codificador ({e:#}): sin esqueleto"),
                }
            }
            announce(std::slice::from_ref(&s), &cfg)?;
            s.shared.idr.store(true, Ordering::SeqCst); // (empieza con keyframe; lo ven todos)
            sinks.push(s);
        }
        sinks.retain(|s| {
            let gone = s.shared.stop.load(Ordering::Relaxed);
            if gone {
                s.exit.set(Exit::Gone);
            }
            !gone
        });
        if sinks.is_empty() {
            if group.finish() {
                break;
            }
            continue;
        }
        // Con varios: quien pide otra calidad o deja el modo «solo el juego» pasa a tener su propia captura.
        if sinks.len() > 1 {
            let mut i = 0;
            while i < sinks.len() {
                let s = &sinks[i];
                if s.shared.quality.lock().unwrap().is_some() || s.shared.game_only.load(Ordering::Relaxed) != game_only {
                    info!("captura compartida: un invitado pide otra cosa y pasa a tener su propia captura");
                    detach(sinks, i);
                } else {
                    i += 1;
                }
            }
        }
        if sinks.len() > 1 || was_shared {
            if !was_shared {
                info!("captura compartida: {} invitados con una sola codificación", sinks.len());
            }
            was_shared = sinks.len() > 1;
        }
        // ---- Reenvío entre invitados (si la subida de este PC no da para todos).
        relaying.poll(sinks);
        if sec_t.elapsed() >= Duration::from_secs(1) {
            sec_t = Instant::now();
            close_second(sinks);
            relaying.tick(sinks);
            // La configuración va en un solo paquete sin acuse: si se pierde (al cambiar de fps o de
            // resolución), el otro PC se quedaba con la vieja. Se repite cada 2 s; sin cambios, la ignora.
            cfg_tick = !cfg_tick;
            if cfg_tick {
                for s in sinks.iter() {
                    if let Some(j) = s.shared.config.lock().unwrap().as_ref().and_then(|c| serde_json::to_vec(c).ok()) {
                        send(&s.transport, &s.tx, kind::CONFIG, &j);
                    }
                }
            }
        }
        let shared = sinks[0].shared.clone();
        // (solo cuando es de uno: se le pueden unir otros que vean lo mismo)
        group.set_key((!group.private && game_only && !agent).then(|| (enc_base.0, enc_base.1, fps, enc.codec.clone())));
        // ---- Calidad pedida por el PC1 a mitad de partida (perfil del juego, batería).
        let qreq = if sinks.len() == 1 { shared.quality.lock().unwrap().take() } else { None };
        if let Some(q) = qreq {
            let hello = &sinks[0].hello;
            let nf = if q.fps == 0 { hello.fps } else { q.fps }.clamp(10, 240);
            let nk = if q.kbps == 0 { hello.bitrate_kbps } else { q.kbps }.clamp(500, 150_000);
            let nb = if q.height >= 240 && q.height < base_out.1 { (((base_out.0 as u64 * q.height as u64 / base_out.1 as u64) as u32) & !1, q.height & !1) } else { base_out };
            if (nf, nk, nb) != (fps, cur_max_kbps, enc_base) {
                info!("calidad pedida por el PC1: {}x{} · {} fps · máx. {} kbps", nb.0, nb.1, nf, nk);
                (fps, cur_max_kbps, enc_base) = (nf, nk, nb);
                sinks[0].rc = RateController::new(nk, nb, nf, Instant::now());
                if sharp(&sinks[0].hello) {
                    sinks[0].rc = std::mem::replace(&mut sinks[0].rc, RateController::new(nk, nb, nf, Instant::now())).sharp();
                }
                sinks[0].decision = sinks[0].rc.decision();
                decision = sinks[0].decision;
                base_gap = 1_000_000 / fps as u64 * 9 / 10;
                min_gap = base_gap;
                let codec = enc.codec.clone();
                drop(enc);
                out = cc::level_size(enc_base, decision.level);
                enc = Encoder::open_any(hw.as_ref(), &codec, out, fps, det_kbps(&decision, skel_k))?;
                clear_sent(sinks); // (el codificador nuevo empieza de cero)
                vp = None;
                cfg = config(&enc, out, decision.kbps, fps);
                cfg.skel_kbps = skel_k;
                announce(sinks, &cfg)?;
                first = true;
                dirty = true;
            }
        }
        // ---- Control de congestión con los informes del cliente.
        // (cada invitado con su controlador; la codificación, a lo que aguante el peor del grupo)
        let mut got_fb = false;
        for sk in sinks.iter_mut() {
            let fbs: Vec<net::Feedback> = std::mem::take(&mut *sk.shared.feedback.lock().unwrap());
            if fbs.is_empty() {
                continue;
            }
            got_fb = true;
            let ms = sk.sent_t.elapsed().as_secs_f64() * 1000.0;
            let sent_kbps = if ms > 0.0 { sk.sent_bytes as f64 * 8.0 / ms } else { 0.0 };
            (sk.sent_bytes, sk.sent_t) = (0, Instant::now());
            for fb in &fbs {
                net_qd_max = net_qd_max.max(fb.queue_delay_us);
                (net_recv, net_lost) = (net_recv + fb.received as u64, net_lost + fb.lost as u64);
                sk.sec = (sk.sec.0.max(fb.queue_delay_us), sk.sec.1 + fb.received as u64, sk.sec.2 + fb.lost as u64);
                sk.decision = sk.rc.on_feedback(fb, sent_kbps, Instant::now());
            }
        }
        // Uno que va muy por debajo del resto (menos de la mitad, 5 s seguidos; 2 s si acaba de
        // entrar) no los arrastra:
        // pasa a tener su propia captura, con su calidad (dos niveles, como el «simulcast»).
        if got_fb && sinks.len() > 1 {
            let best = sinks.iter().map(|s| s.decision.video_kbps()).max().unwrap_or(0);
            let now = Instant::now();
            for sk in sinks.iter_mut() {
                // (solo si lo frena su red: por debajo del 60 % de lo que pidió y con retraso o
                // pérdidas; si pidió menos, o la imagen casi no cambia y el controlador baja solo, no)
                let congested = sk.base.is_some_and(|(q, l)| q > 30.0 || l > 2.0);
                let limited = congested && (sk.decision.kbps as u64) * 10 < sk.hello.bitrate_kbps.clamp(500, 150_000) as u64 * 6;
                if limited && sk.decision.video_kbps() * 2 < best {
                    sk.behind.get_or_insert(now);
                } else {
                    sk.behind = None;
                }
            }
            if let Some(i) = sinks.iter().position(|s| s.behind.is_some_and(|t| t.elapsed() > Duration::from_secs(if s.since.elapsed() < Duration::from_secs(15) { 2 } else { 5 }))) {
                info!("captura compartida: un invitado va muy por debajo del resto ({} de {} kbps): pasa a tener su propia captura", sinks[i].decision.video_kbps(), best);
                detach(sinks, i);
            }
        }
        if got_fb {
            let d = group_decision(sinks);
            'apply: {
                if d.level != decision.level {
                    // Cambio de resolución: nuevo codificador (empieza con keyframe) y aviso al cliente.
                    let size = cc::level_size(enc_base, d.level);
                    info!("red: resolución {}x{} → {}x{} ({} kbps)", out.0, out.1, size.0, size.1, d.kbps);
                    let codec = enc.codec.clone();
                    drop(enc);
                    enc = Encoder::open_any(hw.as_ref(), &codec, size, fps, det_kbps(&d, skel_k))?;
                    clear_sent(sinks); // (el codificador nuevo empieza de cero)
                    out = size;
                    vp = None;
                    cfg = config(&enc, out, d.kbps, fps);
                    cfg.skel_kbps = skel_k;
                    announce(sinks, &cfg)?;
                    first = true;
                } else if d.video_kbps().abs_diff(decision.video_kbps()) * 100 > decision.video_kbps() * 3 && !enc.set_bitrate(det_kbps(&d, skel_k), fps) {
                    // (al codificador, el bitrate sin la paridad del FEC: lo que sale por la red es d.kbps)
                    // Este codificador no cambia el bitrate en caliente: se reabre (solo si el cambio es notable).
                    if d.video_kbps().abs_diff(decision.video_kbps()) * 100 > decision.video_kbps() * 15 {
                        let codec = enc.codec.clone();
                        drop(enc);
                        enc = Encoder::open_any(hw.as_ref(), &codec, out, fps, det_kbps(&d, skel_k))?;
                        clear_sent(sinks); // (el codificador nuevo empieza de cero)
                        vp = None;
                        first = true;
                    } else {
                        break 'apply; // cambio pequeño: se ignora y se mantiene la decisión anterior
                    }
                }
                if d.fps_div != decision.fps_div {
                    info!("red: {} fps", fps / d.fps_div);
                    min_gap = base_gap * d.fps_div as u64;
                }
                enc.pts_step = d.fps_div as i64;
                decision = d;
                if let Some(sk) = skel.as_mut() {
                    sk.set_kbps(win::esqueleto::kbps_for(d.kbps, sk.kbps));
                    skel_k = sk.kbps;
                }
            }
        }

        // ---- Modo "solo el juego": se captura la ventana del juego (o negro si no hay) y el ratón
        // no puede salir de ella. Sin cambios de monitor ni escritorio.
        // Agente: si cambia el escritorio (bloqueo ↔ inicio de sesión ↔ escritorio), seguirlo.
        if agent && desk_check.elapsed() > Duration::from_millis(500) {
            desk_check = Instant::now();
            if win::desktop::attach_input_desktop() {
                if let Ok(m) = capture::monitors() {
                    mons = m;
                }
                if let Ok(s) = open_view(&device, &ctx, &mons, Some(monitor.min(mons.len().saturating_sub(1))), dev_luid) {
                    cap = s;
                    (vp, first, dirty) = (None, true, true);
                }
            }
        }
        // (el permiso puede cambiar durante la sesión)
        let now_game_only = shared.game_only.load(Ordering::Relaxed);
        if !now_game_only {
            for s in sinks.iter() {
                s.shared.input_ok.store(true, Ordering::Relaxed);
            }
        }
        if now_game_only != game_only {
            game_only = now_game_only;
            info!("permiso de escritorio cambiado: {}", if game_only { "solo el juego" } else { "escritorio completo" });
            let next = if game_only { game_view(&device, &ctx, base_out, cursor_on, sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed))) } else { clip_cursor(None); open_view(&device, &ctx, &mons, Some(monitor.min(mons.len().saturating_sub(1))), dev_luid) };
            if let Ok(s) = next {
                cap = s;
                (vp, first, dirty) = (None, true, true);
            }
        }
        if game_only {
            if last_game_check.elapsed() > Duration::from_millis(500) {
                last_game_check = Instant::now();
                let (target, game_min) = win::library::game_window_cached();
                let target = target.or_else(|| if sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed)) { win::library::launcher_window() } else { None });
                let mut switch = match (target, cap.is_window()) {
                    (Some(h), Some(cur)) => h != cur || !cap.available(),
                    (Some(_), None) => true,
                    // (minimizado —pantalla completa exclusiva que ha perdido el foco, p. ej. por el overlay—:
                    // se queda la última imagen en vez de negro)
                    (None, _) => !cap.is_blank() && !game_min,
                };
                // La captura de la ventana no da imagen (algunos juegos): plan B, recortar el monitor.
                // (recortando y el juego ya no está delante —u otra vez cargando—: se vería lo de encima)
                if !switch && cap.is_crop() && !target.is_some_and(crop_safe) {
                    info!("el juego no está delante: se deja de recortar el monitor");
                    switch = true;
                }
                // (entra otra captura: las dos con la ventana. Si el recorte es el plan B porque la
                // ventana no da imagen, se queda)
                if !switch && cap.is_crop() && !crop_forced && !border_removable() && several_groups() {
                    info!("hay otra captura en marcha: se pasa del recorte del monitor a la ventana del juego");
                    switch = true;
                }
                // (Windows 10: el juego vuelve a estar delante y jugando → otra vez el recorte, sin recuadro amarillo)
                if !switch && !cap.is_crop() && cap.is_window().is_some() && !border_removable() && !several_groups() && target.is_some_and(crop_safe) && CROP_FAILED.lock().unwrap().is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                    switch = true;
                }
                if !switch && cap.window_stalled() && cap.is_crop() {
                    // (el recorte tampoco da imagen —p. ej. ha cambiado la resolución del monitor—: se empieza de nuevo)
                    warn!("el recorte del monitor no da imagen: se vuelve a capturar la ventana");
                    *CROP_FAILED.lock().unwrap() = Some(Instant::now());
                    switch = true;
                } else if !switch && cap.window_stalled() && target.is_some_and(crop_safe) && plan_b_at.is_none_or(|t: Instant| t.elapsed() > Duration::from_secs(10)) {
                    plan_b_at = Some(Instant::now());
                    if let (Some(h), Ok(m)) = (target, capture::monitors()) {
                        warn!("la captura de la ventana del juego no da imagen: se recorta del monitor");
                        match Screens::window_crop(&device, &ctx, &m, h) {
                            Ok(s) => {
                                cap = s;
                                crop_forced = true;
                                (vp, first, dirty) = (None, true, true);
                            }
                            Err(e) => warn!("no se pudo recortar el monitor (se reintenta en 10 s): {e:#}"),
                        }
                    }
                }
                if switch {
                    crop_forced = false;
                    match game_view(&device, &ctx, base_out, cursor_on, sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed))) {
                        Ok(s) => {
                            cap = s;
                            (vp, first, dirty) = (None, true, true);
                        }
                        Err(e) => warn!("solo el juego: {e:#}"),
                    }
                }
                // (solo quien tiene el teclado encierra el ratón; si deja de tenerlo, lo suelta)
                if let (Some(h), true) = (cap.is_window(), sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed))) {
                    // (la zona de dentro del juego: con la ventana entera, el ratón quedaba en la
                    // barra de título y el primer clic movía la ventana en vez de llegar al juego)
                    let r = client_rect_screen(h).unwrap_or(cap.desktop);
                    if !clipped {
                        center_cursor_in(&r);
                    }
                    clip_cursor(Some(r));
                    *GAME_CLIENT.lock().unwrap() = Some(r);
                    clipped = true;
                } else if clipped {
                    clip_cursor(None);
                    *GAME_CLIENT.lock().unwrap() = None;
                    clipped = false;
                }
                // sin juego en pantalla, el PC1 no controla nada (ni el escritorio un instante)
                for s in sinks.iter() {
                    s.shared.input_ok.store(cap.is_window().is_some(), Ordering::Relaxed);
                }
                let want_cursor = sinks.iter().any(|s| s.shared.draw_cursor.load(Ordering::Relaxed));
                if want_cursor != cursor_on {
                    cursor_on = want_cursor;
                    cap.set_window_cursor(cursor_on);
                }
            }
        } else {
        // ---- ¿El cliente pide otro monitor / otro modo de estirado?
        let want = (
            shared.view_monitor.load(Ordering::Relaxed),
            shared.view_stretch.load(Ordering::Relaxed),
            shared.view_virtual.load(Ordering::Relaxed),
        );
        if want != view {
            if want.2 != view.2 {
                if want.2 == 1 {
                    vdisp = start_virtual(base_out, fps, &gpu_name, &mut mons);
                } else if vdisp.take().is_some() {
                    std::thread::sleep(Duration::from_millis(800)); // que Windows recoloque las pantallas
                    if let Ok(m) = capture::monitors() {
                        mons = m;
                    }
                }
                if want.0 == view.0 {
                    let sel = if want.0 == net::VIEW_DEFAULT { default_target(&mons, &vdisp) } else { cap_index(&cap, &mons) };
                    match open_view(&device, &ctx, &mons, sel, dev_luid) {
                        Ok(s) => cap = s,
                        Err(e) => warn!("no se pudo cambiar de pantalla: {e:#}"),
                    }
                }
            }
            if want.0 != view.0 {
                let sel = match want.0 {
                    net::VIEW_ALL => None,
                    net::VIEW_DEFAULT => default_target(&mons, &vdisp),
                    i if (i as usize) < mons.len() => Some(i as usize),
                    i => {
                        warn!("el PC2 no tiene monitor {}", i as usize + 1);
                        cap.name().and_then(|n| mons.iter().position(|m| m.name == n))
                    }
                };
                match open_view(&device, &ctx, &mons, sel, dev_luid) {
                    Ok(s) => cap = s,
                    Err(e) => warn!("no se pudo cambiar de monitor: {e:#}"),
                }
            }
            view = want;
            vp = None; // recalcula conversor, zona de imagen y mapa del ratón
            first = true;
            dirty = true;
        }

        // ---- Modo automático: si el juego (ventana activa) pasa a otro monitor, se le sigue.
        if view.0 == net::VIEW_DEFAULT && vdisp.is_none() && last_follow.elapsed() > Duration::from_millis(500) {
            last_follow = Instant::now();
            // (la ventana, buscada en otro hilo: hacerlo aquí paraba el vídeo 50-150 ms cada medio segundo)
            let game = win::library::game_window_cached().0;
            let want = match (follow_window(&mons, game), cap.name()) {
                (Some(i), Some(cur)) if !mons[i].name.eq_ignore_ascii_case(cur) && luid(&mons[i].adapter) == dev_luid => Some(i),
                _ => None,
            };
            let stable = match (want, follow_cand) {
                (Some(i), Some((c, since))) if c == i => since.elapsed() >= Duration::from_millis(1500),
                (Some(i), _) => {
                    follow_cand = Some((i, Instant::now()));
                    false
                }
                (None, _) => {
                    follow_cand = None;
                    false
                }
            };
            if let Some(i) = want.filter(|_| stable && last_switch.elapsed() > Duration::from_secs(5)) {
                {
                    follow_cand = None;
                    last_switch = Instant::now();
                    info!("el juego está en {}: se cambia de monitor", mons[i].name);
                    if let Ok(s) = open_view(&device, &ctx, &mons, Some(i), dev_luid) {
                        cap = s;
                        (vp, first, dirty) = (None, true, true);
                    }
                }
            }
        }
        // ---- Captura caída más de 2 s (monitor apagado/desconectado, cambio de pantallas): se vuelven
        // a enumerar los monitores y se elige de nuevo, en vez de insistir con uno que ya no existe.
        if cap.available() {
            lost_since = None;
        } else if lost_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(2)
            && last_rescan.elapsed() > Duration::from_secs(3)
        {
            last_rescan = Instant::now();
            if let Ok(m) = capture::monitors() {
                mons = m;
                let sel = match view.0 {
                    net::VIEW_ALL => None,
                    net::VIEW_DEFAULT => default_target(&mons, &vdisp),
                    i => Some((i as usize).min(mons.len().saturating_sub(1))),
                };
                match open_view(&device, &ctx, &mons, sel, dev_luid) {
                    Ok(s) => {
                        info!("pantallas del PC2 cambiadas: {} monitor(es)", mons.len());
                        cap = s;
                        (vp, first, dirty) = (None, true, true);
                    }
                    Err(e) => warn!("sin captura: {e:#}"),
                }
            }
        }

        }
        // Sin imagen todavía (recién abierta la captura de la ventana o el recorte): primero hay que
        // recibir un frame. (Antes el keyframe pendiente saltaba la espera y nunca se pedía.)
        if cap.texture().is_none() {
            if cap.acquire(20)? {
                dirty = true;
                captured_at = win::now_us();
            }
            continue;
        }
        let since = win::now_us().saturating_sub(last_encode);
        let idr_pending = sinks.iter().any(|s| s.shared.idr.load(Ordering::Relaxed)) || first;
        let ready = since >= min_gap;
        if !(ready && (dirty || idr_pending)) {
            // Esperar un frame nuevo: si ya hay uno pendiente, solo hasta que toque codificarlo
            // (por si llega otro más reciente); si no, como mucho 20 ms para atender peticiones.
            let timeout_ms = if dirty { (min_gap - since.min(min_gap)).div_ceil(1000) as u32 } else { 20 };
            if cap.acquire(timeout_ms)? {
                dirty = true;
                captured_at = win::now_us();
            }
            continue;
        }
        let mut idr = first;
        why[0] += first as u64;
        for sk in sinks.iter() {
            let mut asked = sk.shared.idr.swap(false, Ordering::SeqCst);
            if asked && !first && sk.key_on_the_way() {
                sk.shared.idr.store(true, Ordering::SeqCst); // (en un momento, si la sigue pidiendo)
                asked = false;
            }
            why[1] += (asked && !idr) as u64;
            idr |= asked;
        }
        // Recuperación sin keyframe: que NVENC deje de usar el frame perdido (y lo que salió de él)
        // y el siguiente se apoye en uno que el PC1 sí tiene. Si es demasiado viejo, keyframe.
        // (con varios invitados, una sola vez para todos; pero solo se marca como de recuperación a
        // quien ya la pidió: otro puede haber perdido algo anterior que aquí aún no se sabe, y si diera
        // por buena esta imagen pintaría sobre una que no tiene —todo gris— hasta la siguiente clave)
        let mut invalid: Vec<u64> = Vec::new();
        let mut asked_by: Vec<usize> = Vec::new();
        let dpb = enc.dpb() as u64;
        let relay = relaying.active();
        // (a quien recibe a través de otro le llega la numeración de ese otro)
        let relay_i = relay.as_ref().and_then(|(r, _)| sinks.iter().position(|s| s.id == *r));
        for k in 0..sinks.len() {
            let rfi_req = sinks[k].shared.rfi.lock().unwrap().take();
            why[4] += rfi_req.is_some() as u64;
            if rfi_req.is_some() && idr {
                why[5] += 1;
            }
            if let Some((lost, attempt)) = rfi_req
                && !idr
                // (repetida, o de una pérdida anterior ya resuelta: nada)
                && sinks[k].last_rfi.is_none_or(|(l, a)| (lost, attempt) != (l, a) && !newer_id(l, lost))
            {
                sinks[k].last_rfi = Some((lost, attempt));
                let sent_ts = &sinks[if sinks[k].relayed { relay_i.unwrap_or(k) } else { k }].sent_ts;
                // (los de la cadena de reenvío reciben los mismos paquetes, con la misma marca)
                let chain = relay_i.is_some_and(|r| sinks[k].relayed || r == k);
                match net::rfi_invalid(sent_ts, lost, enc.last_ts(), dpb, chain).filter(|_| enc.rfi()) {
                    Some(v) => {
                        invalid.extend(v);
                        asked_by.push(if sinks[k].relayed { relay_i.unwrap_or(k) } else { k });
                    }
                    // (la clave que lo arregla ya va de camino)
                    None if sinks[k].key_on_the_way() && sinks[k].last_key.is_some_and(|(id, _)| newer_id(id, lost)) => {}
                    None => {
                        why[2] += !idr as u64;
                        idr = true;
                        info!("red: pérdida demasiado vieja para recuperarla sin keyframe (frame {lost})");
                    }
                }
            }
        }
        if !idr && !invalid.is_empty() {
            invalid.sort_unstable();
            invalid.dedup();
            if enc.invalidate(&invalid) {
                for k in asked_by {
                    sinks[k].recovering = true;
                }
            } else {
                why[3] += 1;
                idr = true;
            }
        }
        // (sin imagen todavía —p. ej. recién abierta la captura de la ventana—: esperar a que llegue
        // un frame; si no, se quedaría reintentando sin pedirlo nunca)
        let Some(src_tex) = cap.texture() else {
            dirty = false;
            continue;
        };
        let cap_size = cap.size();

        // (Re)crear el conversor si cambió la resolución capturada (p. ej. el juego pasa a 1440x1080).
        let mut cpu_packets = None;
        let mut skel_frame: Option<net::SkelFrame> = None;
        if hw.is_none() {
            // ruta CPU: estirado a todo el vídeo, sin procesador de vídeo de la GPU
            if picture.right == 0 {
                picture = RECT { left: 0, top: 0, right: out.0 as i32, bottom: out.1 as i32 };
                mouse_map = Some((inject::AbsMap { desktop: cap.desktop, out, picture }, if cap.is_window().is_some() { cap_size.0 as f32 / out.0.max(1) as f32 } else { 1.0 }));
                map_set = false;
            }
            let t0 = win::now_us();
            last_encode = t0;
            let frame = cpu_conv.convert(&device, &ctx, &src_tex, cap_size, out)?;
            let packets = enc.encode_frame(frame, idr)?;
            let enc_us = (win::now_us() - t0) as u32;
            let capture_us = if dirty { captured_at } else { t0 };
            dirty = false;
            first = false;
            cpu_packets = Some((packets, enc_us, capture_us));
        } else if vp.as_ref().is_none_or(|v| v.in_size != cap_size) {
            cap.follow_resolution();
            let stretch = match view.1 {
                1 => true,
                2 => false,
                _ => cap.host_stretches(),
            };
            picture = if stretch { RECT { left: 0, top: 0, right: out.0 as i32, bottom: out.1 as i32 } } else { letterbox(cap_size, out) };
            // (la conversión a NV12 lleva los bordes a pares por su cuenta: con losetas hay que saber
            // dónde cae exactamente la imagen, o el texto queda partido entre una y otra)
            if sinks.iter().any(|s| s.hello.tiles) {
                picture = RECT { left: picture.left & !1, top: picture.top & !1, right: ((picture.right + 1) & !1).min(out.0 as i32), bottom: ((picture.bottom + 1) & !1).min(out.1 as i32) };
            }
            // ventana pequeña ampliada (solo el juego): el ratón, en la misma proporción
            let pw = (picture.right - picture.left).max(1) as f32;
            mouse_map = Some((inject::AbsMap { desktop: cap.desktop, out, picture }, if cap.is_window().is_some() { cap_size.0 as f32 / pw } else { 1.0 }));
            map_set = false;
            if cap_size.0 * out.1 != cap_size.1 * out.0 {
                info!("imagen {}x{} en vídeo {}x{}: {}", cap_size.0, cap_size.1, out.0, out.1, if stretch { "estirada" } else { "con bandas" });
            }
            vp = Some(VideoProc::new(
                &device,
                &ctx,
                cap_size,
                out,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            )?);
            in_views.clear();
            out_views.clear();
        }
        // (con varias capturas a la vez, el ratón va con la de quien tiene el teclado)
        let kb_here = sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed));
        // (un monitor que se ha movido de sitio sin cambiar de tamaño)
        if let Some((m, _)) = &mut mouse_map
            && m.desktop != cap.desktop
        {
            m.desktop = cap.desktop;
            map_set = false;
        }
        if kb_here && !map_set && let Some((m, k)) = mouse_map {
            *inject::ABS_MAP.lock().unwrap() = Some(m);
            inject::set_move_scale(k);
        }
        map_set = kb_here;
        let enc_vbv = vbv_frames(sinks, skel.is_some(), decision.kbps);
        let (packets, enc_us, capture_us) = if let Some(x) = cpu_packets.take() {
            x
        } else {
            let v = vp.as_ref().unwrap();

            win::step(11);
            // Cursor del host encima de la imagen (solo en modo juego).
            let src_tex = match painter.as_mut() {
                Some(p) if sinks.iter().any(|s| s.shared.draw_cursor.load(Ordering::Relaxed)) => p.compose(&src_tex, cap_size, cap.cursor())?,
                _ => src_tex,
            };
            let in_key = windows::core::Interface::as_raw(&src_tex) as usize;
            if !in_views.contains_key(&in_key) {
                in_views.insert(in_key, v.input_view(&src_tex, 0)?);
            }

            let t0 = win::now_us();
            last_encode = t0;
            win::step(2);
            let surface = enc.surface()?;
            let key = (windows::core::Interface::as_raw(&surface.texture) as usize, surface.slice);
            let ov = match out_views.get(&key) {
                Some(o) => o,
                None => {
                    let o = v.output_view(&surface.texture, surface.slice)?;
                    out_views.entry(key).or_insert(o)
                }
            };
            let src = RECT { left: 0, top: 0, right: cap_size.0 as i32, bottom: cap_size.1 as i32 };
            win::step(3);
            v.blt(&in_views[&in_key], ov, src, picture)?;
            win::step(4);
            // (prueba: a los 8 s, una vez, la gráfica «se clava» 20 s)
            if loop_t.elapsed() > Duration::from_secs(8) && test_stuck() {
                info!("prueba: clavo el bucle de vídeo 20 s");
                std::thread::sleep(Duration::from_secs(20));
            }
            // (losetas: con poca red; con mucha, el vídeo ya se ve bien)
            let want = !tiles_off && sinks.len() == 1 && sinks[0].hello.tiles && !sinks[0].relayed
                && if tiles.is_some() { decision.kbps <= 4500 || out.1 < enc_base.1 } else { decision.kbps <= 3000 || out.1 < enc_base.1 };
            if tiles.as_ref().is_some_and(|w| !want || w.size != enc_base) {
                let mut w = tiles.take().unwrap();
                for (k, p) in w.tx.clear(win::now_us()) {
                    sinks.iter().filter(|s| s.hello.tiles && !s.relayed).for_each(|s| send(&s.transport, &s.tx, k, &p));
                }
                info!("losetas: se dejan ({} kbps, {}x{})", decision.kbps, out.0, out.1);
            }
            if want {
                win::step(12);
                let r = (|| -> Result<()> {
                    if tiles.is_none() {
                        tiles = Some(win::losetas::Watch::new(&device, &ctx, enc_base, cap_size)?);
                        info!("losetas: activas ({}x{})", enc_base.0, enc_base.1);
                    }
                    tiles.as_mut().unwrap().submit(&src_tex, cap_size, picture, out)
                })();
                if let Err(e) = r {
                    warn!("losetas: {e:#}: se dejan de usar");
                    (tiles, tiles_off) = (None, true);
                }
            }
            enc.set_vbv(enc_vbv);
            let packets = enc.encode(surface, idr)?;
            let enc_us = (win::now_us() - t0) as u32;
            let capture_us = if dirty { captured_at } else { t0 };
            // (la gráfica ya ha terminado: lo que ha cambiado sale antes que la imagen)
            if let Some(w) = tiles.as_mut() {
                win::step(12);
                for a in std::mem::take(&mut *sinks[0].shared.tile_acks.lock().unwrap()) {
                    w.tx.on_ack(&a);
                }
                match w.collect(win::now_us(), (decision.kbps / 10).clamp(40, 250)) {
                    Ok(v) => {
                        for (k, p) in v {
                            send(&sinks[0].transport, &sinks[0].tx, k, &p);
                            sinks[0].sent_bytes += p.len() as u64;
                        }
                    }
                    Err(e) => {
                        warn!("losetas: {e:#}: se dejan de usar");
                        (tiles, tiles_off) = (None, true);
                    }
                }
            }
            // esqueleto de la misma captura (mismo capture_us: así el PC1 los empareja)
            if let Some(sk) = skel.as_mut() {
                // (prueba: ¿se captura negro?)
                win::step(8);
                if let Some(p) = src_probe.as_mut()
                    && let Ok(c) = p.center(&device, &ctx, &src_tex, 0, cap_size)
                    && p.changed(c.iter().all(|&v| v <= 16))
                {
                    info!("sonda captura: bgr {c:?} · {}x{} · captura {capture_us}", cap_size.0, cap_size.1);
                }
                let mut key = false;
                for s in sinks.iter() {
                    key |= s.shared.skel_key.swap(false, Ordering::SeqCst);
                }
                win::step(9);
                match sk.encode(&device, &ctx, &src_tex, cap_size, picture, out, capture_us, key) {
                    Ok(f) => skel_frame = f,
                    Err(e) => {
                        warn!("esqueleto: {e:#}: se deja de enviar");
                        skel = None;
                        skel_k = 0;
                    }
                }
            }
            dirty = false;
            first = false;
            (packets, enc_us, capture_us)
        };

        if group.dead.load(Ordering::SeqCst) {
            return Ok(()); // (volvió tarde: esa imagen ya no es de esta sesión)
        }
        win::step(10);
        // Envío repartido a ~2,5× el bitrate (cada frame tarda ~40 % de su intervalo en salir).
        // Ritmo de envío: 2,5× lo que de verdad sale del codificador (que a veces se pasa del objetivo)
        // para que el pacer nunca sea el cuello de botella. Keyframes al doble.
        let frame_bits: u64 = packets.iter().map(|p| p.data.len() as u64 * 8).sum();
        out_kbps = out_kbps * 0.9 + 0.1 * (frame_bits as f64 * (fps / decision.fps_div) as f64 / 1000.0);
        for p in packets {
            n_bytes += p.data.len() as u64;
            n_rec += (!p.key && sinks.iter().any(|s| s.recovering)) as u64;
            // (FEC de la cadena de reenvío: lo que necesite el peor de ella)
            let chain_fec = relay.as_ref().map(|(r, _)| {
                sinks.iter().filter(|s| s.id == *r || s.relayed).fold((0, 0), |a, s| (a.0.max(s.decision.fec_pct), a.1.max(s.decision.fec_min)))
            });
            let mut relay_bytes = 0u64;
            // (cada invitado, su copia cifrada con su numeración y su FEC; a quien le llega a
            // través de otro, nada: se lo reenvía ese otro)
            for sk in sinks.iter_mut().filter(|s| !s.relayed) {
                let id = sk.shared.frame_id.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                if enc.rfi() {
                    sk.sent_ts.push_back((id, enc.last_ts()));
                    if sk.sent_ts.len() > 64 {
                        sk.sent_ts.pop_front();
                    }
                }
                let group = relay.as_ref().filter(|(r, _)| *r == sk.id);
                let (fec_pct, fec_min) = match (group, chain_fec) {
                    (Some(_), Some(f)) => f,
                    _ => (sk.decision.fec_pct, sk.decision.fec_min),
                };
                let rec = std::mem::take(&mut sk.recovering);
                if p.key {
                    sk.last_key = Some((id, Instant::now()));
                    sk.shared.idr.store(false, Ordering::SeqCst); // (lo que pidió antes ya va aquí)
                }
                let flags = if p.key {
                    net::FLAG_KEY
                } else if rec {
                    net::FLAG_RECOVERY
                } else {
                    0
                };
                let frags = net::fragment_min(id, flags, capture_us, enc_us, &p.data, fec_pct, fec_min as usize);
                let bytes = frags.iter().map(|f| f.len() as u64).sum::<u64>();
                sk.sent_bytes += bytes;
                let rate = (sk.decision.kbps as f64).max(out_kbps) * 1000.0 * 2.5;
                let rate = if p.key { rate * 2.0 } else { rate };
                match group {
                    Some((_, g)) => {
                        relay_bytes = bytes;
                        sk.pacer.send_group(frags, rate, g.clone());
                    }
                    None => sk.pacer.send(frags, rate),
                }
            }
            for sk in sinks.iter_mut().filter(|s| s.relayed) {
                sk.sent_bytes += relay_bytes;
            }
        }
        // El esqueleto, directo (fuera del pacer: es un paquete por imagen y tiene prioridad).
        if let (Some(f), Some(se)) = (skel_frame.take(), skel.as_mut()) {
            let pkts = se.packets(f);
            for sk in sinks.iter_mut().filter(|s| s.hello.skel && !s.relayed) {
                for p in &pkts {
                    send(&sk.transport, &sk.tx, kind::SKEL, p);
                    sk.sent_bytes += p.len() as u64;
                }
            }
        }
        n_frames += 1;
        n_idr += idr as u64;
        enc_us_sum += enc_us as u64;
        // (huecos entre imágenes enviadas: si hay tirones aquí, no son de la red)
        {
            let now = win::now_us() as u64;
            if send_last_us > 0 {
                let g = now.saturating_sub(send_last_us);
                if gaps.real(g) {
                    send_gap_max = send_gap_max.max(g);
                    send_freezes += (g > 100_000) as u32;
                }
            }
            send_last_us = now;
        }
        if stats_t.elapsed() >= Duration::from_secs(5) {
            let secs = stats_t.elapsed().as_secs_f64();
            info!(
                "{:.0} fps · {:.1} Mbps · codificación {:.1} ms · objetivo {} kbps · FEC {} % · {}x{} · red: retraso máx {} ms, pérdida {:.1} %{}",
                n_frames as f64 / secs,
                n_bytes as f64 * 8.0 / secs / 1e6,
                enc_us_sum as f64 / n_frames.max(1) as f64 / 1000.0,
                decision.kbps,
                decision.fec_pct,
                out.0,
                out.1,
                net_qd_max / 1000,
                net_lost as f64 * 100.0 / (net_recv + net_lost).max(1) as f64,
                if sinks.len() > 1 { format!(" · {} invitados con la misma codificación", sinks.len()) } else { String::new() }
            );
            if let Some(sk) = skel.as_mut() {
                info!(
                    "esqueleto: {:.0} kbps reales (objetivo {}) · codificación {:.1} ms",
                    sk.bytes as f64 * 8.0 / secs / 1000.0,
                    sk.kbps,
                    sk.enc_us as f64 / sk.frames.max(1) as f64 / 1000.0
                );
                (sk.bytes, sk.enc_us, sk.frames) = (0, 0, 0);
            }
            if let Some(w) = tiles.as_mut() {
                info!("losetas: {} puestas · {} enviadas · {:.0} kbps · leer y comprimir {:.2} ms", w.tx.shown(), w.tx.sent, w.tx.bytes as f64 * 8.0 / secs / 1000.0, w.us as f64 / w.n.max(1) as f64 / 1000.0);
                (w.tx.bytes, w.tx.sent, w.us, w.n) = (0, 0, 0, 0);
            }
            // (¿el juego está delante? muchos bajan los fps o se paran si no tienen el foco)
            let front = {
                let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
                match win::library::game_window_cached().0 {
                    Some(g) if g == fg => "el juego está delante".to_string(),
                    Some(_) => {
                        let mut b = [0u16; 128];
                        let n = unsafe { windows::Win32::UI::WindowsAndMessaging::InternalGetWindowText(fg, &mut b) };
                        format!("el juego NO está delante (delante: «{}»)", String::from_utf16_lossy(&b[..n.max(0) as usize]))
                    }
                    None => "sin ventana del juego".to_string(),
                }
            };
            crate::registro::tick(
                crate::registro::Side::Host,
                crate::registro::Tick {
                    fps: n_frames as f64 / secs,
                    mbps: n_bytes as f64 * 8.0 / secs / 1e6,
                    ms: enc_us_sum as f64 / n_frames.max(1) as f64 / 1000.0,
                    loss: net_lost as f64 * 100.0 / (net_recv + net_lost).max(1) as f64,
                    gap_ms: send_gap_max as f64 / 1000.0,
                    freezes: send_freezes as u64,
                    size: out,
                },
            );
            info!("envío: hueco máx entre imágenes {} ms · {} huecos >100 ms en 5 s (si los hay, el tirón es de la captura o del juego en el PC2) · {front} · {}", send_gap_max / 1000, send_freezes, if cap.is_crop() { "recorte del monitor" } else if cap.is_window().is_some() { "captura de la ventana" } else { "sin capturar un juego" });
            send_gap_max = 0;
            send_freezes = 0;
            stats_t = Instant::now();
            if n_rec + n_idr + why[4] > 0 {
                info!(
                    "recuperación (5 s): {n_rec} imágenes sin clave · {n_idr} claves (arranque {} · pedidas {} · pérdida vieja {} · invalidar falló {}) · RFI recibidas {} (ya con clave {})",
                    why[0], why[1], why[2], why[3], why[4], why[5]
                );
            }
            why = [0; 6];
            (n_frames, n_bytes, enc_us_sum) = (0, 0, 0);
            (n_rec, n_idr) = (0, 0);
            (net_qd_max, net_recv, net_lost) = (0, 0, 0);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- encendido a distancia

/// Estado del encendido a distancia de este PC (para la ventana de Puente).
#[derive(Default, Clone)]
pub struct WakeState {
    pub report: Option<win::wake::Report>,
    pub analyzing: bool,
    /// Resultado de la última prueba de encendido (Some(true) = funcionó).
    pub test: Option<bool>,
    /// Apagado automático avisado (se puede cancelar).
    pub shutdown_pending: bool,
}

pub static WAKE: Mutex<Option<WakeState>> = Mutex::new(None);
static WAKE_REFRESH: AtomicBool = AtomicBool::new(true);
static WAKE_CANCEL: AtomicBool = AtomicBool::new(false);

/// Volver a analizar y publicar (al cambiar los ajustes o tras prepararlo).
pub fn wake_refresh() {
    WAKE_REFRESH.store(true, Ordering::SeqCst);
}

/// El usuario cancela el apagado automático avisado.
pub fn wake_cancel_shutdown() {
    WAKE_CANCEL.store(true, Ordering::SeqCst);
}

pub fn wake_state() -> WakeState {
    WAKE.lock().unwrap().clone().unwrap_or_default()
}

fn set_wake_state(f: impl FnOnce(&mut WakeState)) {
    let mut g = WAKE.lock().unwrap();
    f(g.get_or_insert_with(Default::default));
}

/// Hilo del encendido a distancia: analiza el PC, abre el puerto en el router y publica cómo
/// encenderlo (cada 30 min o al cambiar algo); y si se encendió a distancia, lo apaga al acabar.
fn spawn_wake_thread(active: Arc<Mutex<Room>>, host_id: String) {
    use std::os::windows::process::CommandExt;
    let _ = std::thread::Builder::new().name("encendido".into()).spawn(move || {
        // ¿había una prueba de encendido pendiente?
        if let Some(ok) = crate::encendido::take_test() {
            info!("prueba de encendido a distancia: {}", if ok { "FUNCIONÓ (se encendió solo)" } else { "no se encendió a distancia" });
            if ok {
                crate::encendido::clear_woken(); // (era una prueba: no apagar)
            }
            set_wake_state(|w| w.test = Some(ok));
        }
        std::thread::sleep(Duration::from_secs(15));
        // (None = aún no; a un Instant no se le puede restar más de lo que lleva encendido el PC)
        let mut last_pub: Option<Instant> = None;
        let mut auto = crate::encendido::AutoOff::new(Instant::now());
        let mut wake_said = Vec::new();
        loop {
            let prof = crate::profile::profile();
            // (sin cuenta todavía no hay dónde publicarlo: se espera)
            let due = WAKE_REFRESH.load(Ordering::SeqCst) || last_pub.is_none_or(|t| t.elapsed() > Duration::from_secs(1800));
            if due && prof.wake_on && !win::desktop::is_agent() && crate::account::my_account().is_some() {
                WAKE_REFRESH.store(false, Ordering::SeqCst);
                last_pub = Some(Instant::now());
                set_wake_state(|w| w.analyzing = true);
                let mut r = win::wake::analyze();
                let (port, text, ok, cgnat) = win::wake::open_router(&host_id);
                r.router = text;
                r.router_ok = ok;
                r.cgnat = cgnat;
                // MACs: primero las de cable (desde apagado solo despierta por cable)
                let mut macs: Vec<String> = r.adapters.iter().filter(|a| !a.wifi).chain(r.adapters.iter().filter(|a| a.wifi)).map(|a| a.mac.replace(':', "-")).filter(|m| crate::library::magic_packet(m).is_some()).collect();
                macs.dedup();
                // (al registro, solo si ha cambiado algo: se mira cada media hora)
                let lines = win::wake::verdict(&r);
                let news = lines != wake_said;
                for (ok, line) in lines.iter().filter(|_| news) {
                    info!("encendido: {} {line}", match ok { Some(true) => "✓", Some(false) => "✗", None => "·" });
                }
                wake_said = lines;
                if !macs.is_empty() {
                    crate::account::send(puente_proto::AccReq::WakeInfo { json: crate::encendido::info_json(&macs, port, prof.wake_friends) });
                }
                set_wake_state(|w| {
                    w.report = Some(r);
                    w.analyzing = false;
                });
            }
            // apagado automático: solo si se encendió a distancia
            if WAKE_CANCEL.swap(false, Ordering::SeqCst) {
                crate::encendido::clear_woken();
                shutdown_cancel();
                set_wake_state(|w| w.shutdown_pending = false);
                info!("encendido: apagado automático cancelado por el usuario");
            }
            if crate::encendido::woken() {
                let remote = active.lock().unwrap().members.iter().any(|m| m.peer_key != crate::room::LOCAL_KEY);
                let local = LOCAL.lock().unwrap().is_some();
                match auto.tick(Instant::now(), remote, local) {
                    crate::encendido::Off::ShutdownSoon => {
                        info!("encendido: se encendió a distancia y ya no hay nadie: se apaga en 60 s");
                        crate::encendido::clear_woken();
                        set_wake_state(|w| w.shutdown_pending = true);
                        let _ = std::process::Command::new("shutdown")
                            .args(["/s", "/t", "60", "/c", "Bridge;Gate: este PC se encendió a distancia y ya no lo usa nadie. Se apagará en 1 minuto (para evitarlo: abre Bridge;Gate → Cancelar apagado)."])
                            .creation_flags(0x0800_0000)
                            .spawn();
                    }
                    crate::encendido::Off::Cancel => shutdown_cancel(),
                    crate::encendido::Off::Nothing => {}
                }
            } else if wake_state().shutdown_pending {
                // (marca ya borrada al avisar: si alguien vuelve en ese minuto, se cancela)
                let remote = active.lock().unwrap().members.iter().any(|m| m.peer_key != crate::room::LOCAL_KEY);
                if remote || LOCAL.lock().unwrap().is_some() {
                    shutdown_cancel();
                    set_wake_state(|w| w.shutdown_pending = false);
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

fn shutdown_cancel() {
    use std::os::windows::process::CommandExt;
    info!("encendido: apagado automático cancelado");
    let _ = std::process::Command::new("shutdown").arg("/a").creation_flags(0x0800_0000).status();
}

/// Prueba de encendido: pide al servidor que lo encienda dentro de 90 s y apaga el PC.
pub fn wake_test() {
    use std::os::windows::process::CommandExt;
    let Some(me) = crate::account::my_device_id() else { return };
    crate::encendido::mark_test();
    crate::account::send(puente_proto::AccReq::Wake { device: me, delay_secs: 90 });
    info!("prueba de encendido: el servidor lo encenderá en 90 s; apagando…");
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        let _ = std::process::Command::new("shutdown").args(["/s", "/t", "0"]).creation_flags(0x0800_0000).status();
    });
}


/// Mandos PS4 virtuales enchufados en este PC (del 5.º jugador en adelante).
fn ds4_live() -> u8 {
    #[cfg(windows)]
    return win::pads_host::DS4_LIVE.load(Ordering::SeqCst).min(255) as u8;
    #[cfg(not(windows))]
    0
}

/// Pantallas para capturar; si no hay ninguna (monitor apagado o suspendido), lo despierta y
/// espera hasta 8 s a que Windows lo vuelva a dar.
fn monitors_awake() -> Vec<capture::Monitor> {
    let m = capture::monitors().unwrap_or_default();
    if !m.is_empty() {
        return m;
    }
    info!("no hay ningún monitor activo: despierto la pantalla");
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) {
        win::desktop::wake_display();
        std::thread::sleep(Duration::from_millis(400));
        let m = capture::monitors().unwrap_or_default();
        if !m.is_empty() {
            info!("pantalla despierta en {} ms", t.elapsed().as_millis());
            return m;
        }
    }
    warn!("la pantalla no se despierta en 8 s");
    Vec::new()
}

/// El id de frame `a` es posterior a `b` (con vuelta de contador).
fn newer_id(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < u32::MAX / 2
}
