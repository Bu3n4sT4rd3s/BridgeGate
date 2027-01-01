//! Modo host (PC2): espera a un cliente, captura, codifica y envía; recibe e inyecta entradas.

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

mod agente;
mod archivos;
mod captura;
mod encendido;
mod grupo;
mod permisos;
mod reenvio;
mod sala;
mod sesion;
mod vista;
use self::{archivos::Incoming, captura::*, grupo::*, permisos::*, reenvio::*, vista::*};
pub use self::archivos::downloads_dir;
pub use self::{agente::*, encendido::*, sala::*, sesion::*};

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

/// Lo que necesita quien maneja el host (la ventana de Puente o el agente del servicio).
pub struct HostHandle {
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

/// Arranca el host (compartir este PC): registro en el servidor y sesiones.
/// `approver(nombre, qué)` pregunta al dueño: «#entrar» (jugar en este PC) o «#unirse» (a la sala).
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
    vdisplay::watch();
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
        identity: identity.clone(),
        server: ServerInfo::default(),
        guard: Mutex::new(Guard::default()),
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
                // Invitado de la partida con el PC bloqueado: el agente enseñaría la pantalla
                // entera (bloqueo/escritorio), no un juego. No se admite; que lo desbloquee antes.
                if win::desktop::is_agent() && crate::account::guest(key).is_some_and(|g| g.invited) {
                    info!("invitado rechazado: el PC está bloqueado (el servicio no admite invitados)");
                    return Some(agent_no_guests().into());
                }
                // sin permisos (bloqueado, nivel sin «entrar» o desconocido): fuera. (Ojo con `?`:
                // None aquí significa «aceptar».)
                let Some(c) = peer_cfg(key) else {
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
    std::thread::Builder::new().name("señalización".into()).spawn(move || connect::run_host(ctx))?;

    spawn_wake_thread(active.clone(), host_id.clone());
    Ok(HostHandle { active, name: identity.name.clone(), host_id, _instance: instance })
}

thread_local! {
    /// La sesión de este hilo terminó porque el PC1 se desconectó (no por perderse la conexión).
    static SESSION_BYE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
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
