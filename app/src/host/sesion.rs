//! La sesión de un PC1: lo que llega de él (teclado, mandos, archivos, órdenes) y lo que se le contesta.

use super::*;

/// Apagar (1), reiniciar (2) o suspender (3) este PC dentro de unos segundos.
pub(super) fn power_action(a: u8) {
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

/// Lo que une una sesión con la sala.
pub struct RoomLink {
    pub(super) room: Arc<Mutex<Room>>,
    pub(super) id: u32,
    pub(super) kick: Arc<Mutex<Option<String>>>,
    pub(super) asks: mpsc::Receiver<crate::room::JoinAsk>,
    /// Chat y voz de los demás para este jugador.
    pub(super) relay: mpsc::Receiver<crate::room::Relay>,
    /// Fue el primero en entrar (solo él usa la pantalla virtual).
    pub(super) first: bool,
}

/// Registro: qué parte del bucle de la sesión tarda más (si se para, los mandos esperan).
pub(super) struct Lento {
    pub(super) last: Instant,
    pub(super) worst: (&'static str, Duration),
}

impl Lento {
    pub(super) fn mark(&mut self, what: &'static str) {
        let d = self.last.elapsed();
        if d > self.worst.1 {
            self.worst = (what, d);
        }
        self.last = Instant::now();
    }
}

/// Sirve el streaming a un PC1 ya autenticado, por la ruta encontrada.
pub(super) fn serve(c: Connected, monitor: usize, stop_all: Arc<AtomicBool>, link: RoomLink) -> Result<()> {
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
                    file: Incoming::default(),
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
            kind::FILE_META => s.file.start(payload, s.files_ok, |p| send(&transport, &s.tx, kind::FILE_ACK, p)),
            kind::FILE if payload.len() >= 8 => s.file.chunk(payload, |p| send(&transport, &s.tx, kind::FILE_ACK, p)),
            kind::PROFILE => match s.profile_asm.push(payload) {
                Some(crate::library::Blob::Done(name, png)) => {
                    crate::profile::store_peer_profile(&c_key, Some(&png));
                    link.room.lock().unwrap().set_user(link.id, &name);
                }
                Some(crate::library::Blob::Missing(name)) => {
                    crate::profile::store_peer_profile(&c_key, None);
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
            kind::GAME if payload.len() >= 5 => s.on_game(&transport, &c_key, payload),
            kind::ROOM_CMD => s.on_room_cmd(&transport, &c_key, &link, payload),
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
pub(super) static SALA_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Abre un juego en su propio hilo: con permiso de administrador o pantalla virtual puede tardar
/// más que lo que se espera a un PC callado, y la sesión se cortaba. De uno en uno.
pub(super) fn launch_apart(id: String) {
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
pub(super) fn launch_voted(key: &str, id: String, name: &str) {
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

pub(super) struct Session {
    /// Cuándo empezó este vídeo (`started` es cuándo entró la persona).
    pub(super) made_at: Instant,
    /// Distribución de teclado de este PC1 (se usa mientras tenga el teclado).
    pub(super) kbd: String,
    /// Líneas del registro que ha mandado en estos 10 s (con tope).
    pub(super) notes: (Instant, u32),
    /// Número del último paquete del mando aplicado: uno más viejo que llega tarde (la Wi-Fi los
    /// reordena) traería un estado pasado y pulsaría botones a destiempo. Y cuántos se han tirado.
    pub(super) pad_seq: u64,
    pub(super) pad_stale: u32,
    /// Órdenes de la partida y chat numerados (ya hechos).
    pub(super) orders: crate::ordenes::Receiver,
    /// Ajustes del ratón del PC1 aplicados en este PC mientras dure la sesión.
    pub(super) mouse: Option<win::mouse::Adopted>,
    /// Partida compartida: última comprobación, versión enviada, permisos de este jugador.
    pub(super) room_at: Instant,
    pub(super) room_sent: u64,
    /// Mandos PS4 virtuales que se dijeron en la última sala enviada.
    pub(super) ds4_sent: u8,
    pub(super) kb_ok: bool,
    /// El PC1 quiere ver el escritorio («Ver el escritorio»).
    pub(super) want_desktop: bool,
    /// Por qué no se le enseña el escritorio aunque lo pida.
    pub(super) desk_why: String,
    /// Es espectador (solo mira).
    pub(super) spectator: bool,
    /// Última vez que se puso el juego al frente.
    pub(super) focus_at: Instant,
    pub(super) admin: bool,
    /// Peticiones para unirse pendientes de que este jugador (admin) responda (JSON, respuesta).
    pub(super) asks: HashMap<u32, (String, mpsc::Sender<bool>, Instant)>,
    pub(super) room_resent: Instant,
    pub(super) random: [u8; 32],
    pub(super) rx: Crypto,
    pub(super) tx: Arc<Mutex<Crypto>>,
    pub(super) shared: Arc<Shared>,
    pub(super) inputs: InputReceiver,
    pub(super) pads: win::pads_host::Pads,
    /// Teclado y ratón de este PC1 cuando no tiene el teclado de verdad → mando virtual.
    pub(super) keypad: crate::keypad::KeyPad,
    /// Este PC1 usa un mando de verdad: su teclado no crea otro mando (sería un jugador de más).
    pub(super) real_pad: bool,
    /// Mandos de verdad de este PC1 ya pulsados alguna vez (hasta entonces no se enchufan).
    pub(super) pad_live: [bool; 4],
    /// Controles personalizados del jugador para el juego actual (None = por defecto).
    pub(super) layout: Option<crate::controls::Layout>,
    /// El admin ha bloqueado los mandos de los demás (menús): llegan, pero quietos.
    pub(super) pads_locked: bool,
    /// Último resumen del mando del teclado en el registro.
    pub(super) kp_log: Instant,
    /// Última vez que se pasó la plaza a los mandos.
    pub(super) pads_room_at: Instant,
    /// Nombre del jugador para el registro.
    pub(super) who: String,
    /// Micrófono del PC1 → micrófono virtual del PC2 (se crea con el primer paquete).
    pub(super) mic: Option<win::audio::Player>,
    pub(super) last_rx: Instant,
    pub(super) worker: Option<JoinHandle<Result<()>>>,
    /// Vuelve a arrancar la captura (y cuándo se ha hecho, para no hacerlo en bucle).
    pub(super) restart: Box<dyn Fn() -> std::io::Result<JoinHandle<Result<()>>> + Send>,
    pub(super) restarts: Vec<Instant>,
    pub(super) audio: Option<JoinHandle<()>>,
    /// Error que paró el streaming: se le repite al cliente en cada HELLO.
    pub(super) failed: Option<String>,
    /// Biblioteca: última orden de juego atendida y último estado enviado.
    pub(super) game_req: u32,
    pub(super) game_sent: (Instant, crate::library::GameStatus),
    /// Peticiones de carátula para su hilo.
    pub(super) covers: mpsc::SyncSender<String>,
    pub(super) keys: crate::library::GameOnlyFilter,
    /// Teclas y botones que tiene pulsados en este PC (se sueltan si se va).
    pub(super) held: crate::library::Held,
    /// Ya se le está mandando la lista de juegos.
    pub(super) lib_busy: Arc<AtomicBool>,
    pub(super) profile_asm: crate::library::BlobAssembler,
    pub(super) profile_sent: (u8, Instant),
    pub(super) perm_at: Instant,
    pub(super) started: Instant,
    pub(super) power_done: bool,
    pub(super) clip_ok: bool,
    pub(super) files_ok: bool,
    pub(super) clip: crate::library::ClipSync,
    pub(super) clip_state: crate::library::ClipState,
    pub(super) file: Incoming,
    pub(super) desk_at: Instant,
}

/// MACs de este PC (se calculan una vez).
pub(super) fn my_macs() -> Vec<String> {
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
    /// Abrir, cerrar u ocultar un juego (cada orden, numerada, se hace una sola vez).
    fn on_game(&mut self, transport: &Transport, c_key: &str, payload: &[u8]) {
        let req = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        if req > self.game_req {
            self.game_req = req;
            let id = String::from_utf8_lossy(&payload[5..]).into_owned();
            let denied = peer_cfg(c_key).map(|p| p.denied_games).unwrap_or_default();
            let agent = win::desktop::is_agent();
            let may = self.admin || crate::profile::profile_cached().room_guests_launch;
            match payload[4] {
                crate::library::action::LAUNCH | crate::library::action::CLOSE if !may => {
                    send(transport, &self.tx, kind::NOTICE, "solo el admin de la sala puede abrir o cerrar juegos (puedes proponer una votación)".as_bytes());
                }
                crate::library::action::LAUNCH if agent => agent_launch(c_key, &id, &denied),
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
                crate::library::action::HIDE if may && crate::account::owner(c_key).is_some() => win::library::hide(&id),
                _ => {}
            }
        }
        send_game_status(transport, self, true);
    }

    /// Una orden sobre la sala, y lo que haya que hacer fuera de ella.
    fn on_room_cmd(&mut self, transport: &Transport, c_key: &str, link: &RoomLink, payload: &[u8]) {
        let cmd: crate::room::RoomCmd = match serde_json::from_slice(payload) {
            Ok(c) => c,
            Err(_) => return,
        };
        let r = link.room.lock().unwrap().apply(Some(link.id), &cmd);
        match r {
            Ok(crate::room::Applied::Approve(id, ok)) => {
                if let Some((_, reply, _)) = self.asks.remove(&id) {
                    let _ = reply.send(ok);
                }
            }
            // (con el PC bloqueado no se admiten invitados: avisar en vez de mandar una invitación inútil)
            Ok(crate::room::Applied::Invite(..) | crate::room::Applied::Code(..)) if win::desktop::is_agent() => {
                send(transport, &self.tx, kind::NOTICE, agent_no_invite().as_bytes());
            }
            Ok(crate::room::Applied::Invite(to, admin, spectator)) => {
                if admin || crate::profile::profile_cached().room_others_invite {
                    match make_invite(&to, spectator) {
                        Ok(j) => {
                            for _ in 0..3 {
                                send(transport, &self.tx, kind::INVITE, j.as_bytes());
                            }
                        }
                        Err(e) => send(transport, &self.tx, kind::NOTICE, format!("{e:#}").as_bytes()),
                    }
                } else {
                    send(transport, &self.tx, kind::NOTICE, "solo el admin de la sala puede invitar".as_bytes());
                }
            }
            Ok(crate::room::Applied::Code(min, uses, pw, spectator)) => match make_code(min, uses, &pw, spectator) {
                Ok(j) => {
                    for _ in 0..3 {
                        send(transport, &self.tx, kind::INVITE, j.as_bytes());
                    }
                }
                Err(e) => send(transport, &self.tx, kind::NOTICE, format!("{e:#}").as_bytes()),
            },
            Ok(crate::room::Applied::VotePassed(crate::room::VoteKind::Game { id, name })) => {
                launch_voted(c_key, id, &name);
            }
            Ok(a) => apply_room_effect(a),
            Err(e) => send(transport, &self.tx, kind::NOTICE, e.as_bytes()),
        }
        self.room_at = Instant::now() - Duration::from_secs(1); // reenviar ya
    }

    pub(super) fn release_held(&mut self) {
        for e in self.held.release() {
            inject::apply(e);
        }
        self.keys = Default::default();
    }

    pub(super) fn stop(&mut self) {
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

/// Envía el estado del juego al PC1 si cambió, cada 2 s, o si `now`.
pub(super) fn send_game_status(transport: &Transport, s: &mut Session, now: bool) {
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
pub(super) fn send_room(t: &Transport, tx: &Mutex<Crypto>, json: &[u8]) {
    if json.len() <= net::MAX_PAYLOAD {
        send(t, tx, kind::ROOM, json);
    } else {
        for p in crate::library::split_blob("sala", json) {
            send(t, tx, kind::ROOM_PART, &p);
        }
    }
}

/// Mandos PS4 virtuales enchufados en este PC (del 5.º jugador en adelante).
pub(super) fn ds4_live() -> u8 {
    #[cfg(windows)]
    return win::pads_host::DS4_LIVE.load(Ordering::SeqCst).min(255) as u8;
    #[cfg(not(windows))]
    0
}
