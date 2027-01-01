//! El bucle de captura y codificación de un grupo de invitados, y quien vigila que no se pare.

use super::*;
use crate::encuadre::{self, Action};

/// Vigía del bucle de vídeo: si deja de dar vueltas, anota en qué paso se ha quedado. (Una vez, tras
/// reconectar, se quedó esperando algo en la primera imagen, sin ningún error en el registro.) Si lleva
/// 5 s dentro de una llamada a la gráfica, no va a volver: se arranca otra captura.
pub(super) struct Vigia {
    pub(super) last: Arc<std::sync::atomic::AtomicU64>,
    pub(super) stop: Arc<AtomicBool>,
}

impl Vigia {
    pub(super) fn new(group: Arc<Group>) -> Self {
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

    pub(super) fn beat(&self) {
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
pub(super) fn test_stuck() -> bool {
    static DONE: AtomicBool = AtomicBool::new(false);
    std::env::var("PUENTE_PRUEBA_CLAVADO").is_ok_and(|v| v == "1") && !DONE.swap(true, Ordering::SeqCst)
}

/// ¿Tiene el teclado alguno de los que ven esta captura?
fn keyboard_here(sinks: &[Sink]) -> bool {
    sinks.iter().any(|s| s.shared.has_keyboard.load(Ordering::Relaxed))
}

/// Se enseña otra cosa: se recalculan el conversor, la zona de imagen y el mapa del ratón, y la
/// siguiente imagen es completa.
fn view_changed(vp: &mut Option<VideoProc>, first: &mut bool, dirty: &mut bool) {
    (*vp, *first, *dirty) = (None, true, true);
}

/// Cierra el codificador y abre otro del mismo códec. Empieza de cero: lo mandado antes ya no vale como
/// referencia. (El conversor, la configuración y avisar a los invitados, a cargo de quien llama.)
fn reopen_encoder(old: Encoder, hw: Option<&HwDevice>, size: (u32, u32), fps: u32, kbps: u32, sinks: &mut [Sink]) -> Result<Encoder> {
    let codec = old.codec.clone();
    drop(old);
    let enc = Encoder::open_any(hw, &codec, size, fps, kbps)?;
    clear_sent(sinks);
    Ok(enc)
}

fn open_skel(hw: &HwDevice, size: (u32, u32), fps: u32, kbps: u32) -> Option<win::esqueleto::SkelEnc> {
    win::esqueleto::SkelEnc::open(hw, size, fps, win::esqueleto::kbps_for(kbps, 0)).inspect_err(|e| warn!("esqueleto: no se pudo abrir el codificador ({e:#}): sin esqueleto")).ok()
}

/// Captura → conversión → codificación → envío a sus invitados.
pub(super) fn produce(group: &Arc<Group>, sinks: &mut Vec<Sink>, monitor: usize) -> Result<()> {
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
    let mut cap = if game_only { game_view(&device, &ctx, base_out, cursor_on, keyboard_here(sinks))? } else { open_view(&device, &ctx, &mons, Some(monitor), dev_luid)? };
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
        skel = open_skel(h, base_out, fps, decision.kbps);
        skel_k = skel.as_ref().map_or(0, |e| e.kbps);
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
                if let Some(e) = open_skel(h, base_out, fps, decision.kbps) {
                    skel_k = e.kbps;
                    cfg.skel_kbps = skel_k;
                    skel = Some(e);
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
                out = cc::level_size(enc_base, decision.level);
                enc = reopen_encoder(enc, hw.as_ref(), out, fps, det_kbps(&decision, skel_k), sinks)?;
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
                    enc = reopen_encoder(enc, hw.as_ref(), size, fps, det_kbps(&d, skel_k), sinks)?;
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
                        enc = reopen_encoder(enc, hw.as_ref(), out, fps, det_kbps(&d, skel_k), sinks)?;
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
                    view_changed(&mut vp, &mut first, &mut dirty);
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
            let next = if game_only { game_view(&device, &ctx, base_out, cursor_on, keyboard_here(sinks)) } else { clip_cursor(None); open_view(&device, &ctx, &mons, Some(monitor.min(mons.len().saturating_sub(1))), dev_luid) };
            if let Ok(s) = next {
                cap = s;
                view_changed(&mut vp, &mut first, &mut dirty);
            }
        }
        if game_only {
            if last_game_check.elapsed() > Duration::from_millis(500) {
                last_game_check = Instant::now();
                let (target, game_min) = win::library::game_window_cached();
                let target = target.or_else(|| if keyboard_here(sinks) { win::library::launcher_window() } else { None });
                let action = encuadre::decide(&encuadre::State {
                    target: target.map(|h| h.0 as isize),
                    game_min,
                    window: cap.is_window().map(|h| h.0 as isize),
                    crop: cap.is_crop(),
                    blank: cap.is_blank(),
                    available: cap.available(),
                    stalled: cap.window_stalled(),
                    safe: target.is_some_and(crop_safe),
                    crop_forced,
                    border_removable: border_removable(),
                    several: several_groups(),
                    crop_failed: CROP_FAILED.lock().unwrap().is_some_and(|t| t.elapsed() <= Duration::from_secs(60)),
                    plan_b_tried: plan_b_at.is_some_and(|t: Instant| t.elapsed() <= Duration::from_secs(10)),
                });
                match action {
                    Action::Keep | Action::Reopen => {}
                    Action::NotInFront => info!("el juego no está delante: se deja de recortar el monitor"),
                    Action::OtherCapture => info!("hay otra captura en marcha: se pasa del recorte del monitor a la ventana del juego"),
                    Action::CropFailed => {
                        warn!("el recorte del monitor no da imagen: se vuelve a capturar la ventana");
                        *CROP_FAILED.lock().unwrap() = Some(Instant::now());
                    }
                    Action::PlanB => {
                        plan_b_at = Some(Instant::now());
                        if let (Some(h), Ok(m)) = (target, capture::monitors()) {
                            warn!("la captura de la ventana del juego no da imagen: se recorta del monitor");
                            match Screens::window_crop(&device, &ctx, &m, h) {
                                Ok(s) => {
                                    cap = s;
                                    crop_forced = true;
                                    view_changed(&mut vp, &mut first, &mut dirty);
                                }
                                Err(e) => warn!("no se pudo recortar el monitor (se reintenta en 10 s): {e:#}"),
                            }
                        }
                    }
                }
                if !matches!(action, Action::Keep | Action::PlanB) {
                    crop_forced = false;
                    match game_view(&device, &ctx, base_out, cursor_on, keyboard_here(sinks)) {
                        Ok(s) => {
                            cap = s;
                            view_changed(&mut vp, &mut first, &mut dirty);
                        }
                        Err(e) => warn!("solo el juego: {e:#}"),
                    }
                }
                // (solo quien tiene el teclado encierra el ratón; si deja de tenerlo, lo suelta)
                if let (Some(h), true) = (cap.is_window(), keyboard_here(sinks)) {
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
            view_changed(&mut vp, &mut first, &mut dirty);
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
                        view_changed(&mut vp, &mut first, &mut dirty);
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
                        view_changed(&mut vp, &mut first, &mut dirty);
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
        let kb_here = keyboard_here(sinks);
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

/// El id de frame `a` es posterior a `b` (con vuelta de contador).
pub(super) fn newer_id(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < u32::MAX / 2
}
