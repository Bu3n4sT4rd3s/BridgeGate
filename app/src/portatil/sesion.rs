//! Bucle de red del cliente portátil. Es una versión reducida del de `client.rs` (Windows), con el
//! mismo protocolo: vídeo, sonido, teclado/ratón, ping y feedback, biblioteca y estado del juego,
//! partida compartida, chat y perfil; y (M2) mandos, micrófono y voz, portapapeles, archivos,
//! capturas y clips, y calidad automática.

use super::{INPUT_Q, STATE, video};
use crate::library::{Cmd, LibClient, Shared};
use crate::net::{self, Config, Crypto, Hello, InputSender, Reassembled, Reassembler, kind};
use anyhow::Result;
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tracing::{error, info, warn};

pub struct Ctx {
    pub sock: Arc<crate::ice::Transport>,
    pub tx: Crypto,
    pub rx: Crypto,
    pub random: [u8; 32],
    pub hello: Hello,
    pub peer_key: String,
    pub cmds: Option<mpsc::Receiver<Cmd>>,
    pub shared: Option<Shared>,
    pub running: Arc<AtomicBool>,
}

/// Envía cifrado.
struct Out<'a> {
    sock: &'a crate::ice::Transport,
    tx: Arc<Mutex<Crypto>>,
    buf: Vec<u8>,
}

impl Out<'_> {
    fn send(&mut self, k: u8, payload: &[u8]) {
        self.tx.lock().unwrap().seal(k, payload, &mut self.buf);
        self.sock.send(&self.buf);
    }
}

pub fn run(c: Ctx) -> Result<()> {
    let Ctx { sock, tx, mut rx, random, hello, peer_key, cmds, shared, running } = c;
    let tx = Arc::new(Mutex::new(tx));
    let mut out = Out { sock: &sock, tx: tx.clone(), buf: Vec::with_capacity(net::MAX_DATAGRAM) };
    // Micrófono → PC2: para el juego (MIC) y para hablar con los demás (VOICE).
    {
        let (sock, tx, running) = (sock.clone(), tx.clone(), running.clone());
        std::thread::Builder::new().name("micro".into()).spawn(move || {
            let any = || super::MIC_ON.load(Ordering::Relaxed) || super::VOICE_ON.load(Ordering::Relaxed);
            while running.load(Ordering::Relaxed) {
                if !any() {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                super::audio::mic_loop(
                    || !any() || !running.load(Ordering::Relaxed),
                    |p| {
                        let mut b = Vec::with_capacity(net::MAX_DATAGRAM);
                        for (on, k) in [(&super::MIC_ON, kind::MIC), (&super::VOICE_ON, kind::VOICE)] {
                            if on.load(Ordering::Relaxed) {
                                tx.lock().unwrap().seal(k, p, &mut b);
                                sock.send(&b);
                            }
                        }
                    },
                );
                // (si el micrófono falla, no reintentar en bucle)
                std::thread::sleep(Duration::from_secs(1));
            }
        })?;
    }
    // Mandos (SDL3): estado al PC2; la vibración vuelve por `rumble_tx`.
    let (rumble_tx, rumble_rx) = mpsc::channel::<[u8; 3]>();
    if std::env::var_os("PUENTE_PRUEBA").is_none() {
        let (sock, tx) = (sock.clone(), tx.clone());
        crate::pads::spawn(
            move |st| {
                let mut b = Vec::with_capacity(64);
                tx.lock().unwrap().seal(kind::PAD, &st.encode(), &mut b);
                crate::xp::funcion("mando");
                sock.send(&b);
            },
            rumble_rx,
            running.clone(),
        );
    }
    // Portapapeles compartido (si está activado para este PC).
    let mut clip_board = super::portapapeles::Clip::new();
    let mut clip = crate::library::ClipSync::default();
    // (estado de la sala troceado cuando no cabe en un paquete: 4+ jugadores)
    let mut room_asm = crate::library::BlobAssembler::default();
    let mut clip_at = Instant::now();
    let mut files = crate::archivos::Envios::default();
    // Calidad automática (según el juego; con batería, la del ahorro).
    let mut quality_sent = crate::calidad::Want { fps: hello.fps, kbps: hello.bitrate_kbps, height: 0 };
    let mut quality_at = Instant::now();
    let mut quality_check = Instant::now();
    let player = super::audio::Player::spawn();
    // voz de los demás jugadores: un reproductor por jugador
    let mut voices: std::collections::HashMap<u32, super::audio::Player> = std::collections::HashMap::new();
    // Decodificación en su propio hilo: la red nunca espera al vídeo.
    let (vtx, vrx) = mpsc::sync_channel::<VideoMsg>(64);
    let vrun = running.clone();
    std::thread::Builder::new().name("video".into()).spawn(move || video_loop(vrx, vrun))?;

    let mut lib = LibClient::default();
    let mut orders = crate::ordenes::Sender::default();
    let mut covers = Covers::default();
    let mut profile_asm = crate::library::BlobAssembler::default();
    let mut profile_sent: (u8, Instant) = (0, Instant::now());
    let mut controls_sent: (String, Instant) = (String::new(), Instant::now());
    let mut sender = InputSender::default();
    let mut last_input = Instant::now();
    let hello_json = serde_json::to_vec(&hello)?;
    let mut buf = vec![0u8; 2048];
    let mut configured: Option<Config> = None;
    let mut reasm = Reassembler::default();
    let mut last_hello = Instant::now() - Duration::from_secs(1);
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    let mut last_idr = Instant::now() - Duration::from_secs(1);
    let mut last_mode = Instant::now() - Duration::from_secs(2);
    let mut sent_mode: Option<(bool, bool)> = None;
    let mut fb_t = Instant::now();
    let (mut fb_recv, mut fb_lost, mut fb_bytes) = (0u32, 0u32, 0u32);
    let mut max_seq = 0u64;
    let mut fb_burst = 0u16;
    let mut frames_lost_sent = 0u64;
    let (mut sec_recv, mut sec_lost, mut sec_t) = (0u64, 0u64, Instant::now());
    let mut last_rx = Instant::now();
    let mut got_any = false;
    let mut host_error: Option<String> = None;
    let mut delay = net::QueueDelay::default();

    while running.load(Ordering::Relaxed) {
        let now = Instant::now();
        if configured.is_none() && now - last_hello > Duration::from_millis(300) {
            out.tx.lock().unwrap().seal_prefixed(kind::HELLO, &random, &hello_json, &mut out.buf);
            sock.send(&out.buf);
            last_hello = now;
        }
        if now - last_ping > Duration::from_millis(500) {
            out.send(kind::PING, &net::mono_us().to_le_bytes());
            last_ping = now;
        }
        if configured.is_some() && reasm.waiting_key() && now - last_idr > Duration::from_millis(250) {
            out.send(kind::IDR_REQ, &[]);
            last_idr = now;
        }
        // Teclado y ratón que ha recogido la ventana (hilo de la UI).
        {
            let evs = std::mem::take(&mut *INPUT_Q.lock().unwrap());
            let any = !evs.is_empty();
            for e in evs {
                sender.push(e);
            }
            // (y se repiten de vez en cuando: si se pierde un paquete, el siguiente lo arregla)
            if any || (now - last_input > Duration::from_millis(100) && sender.payload().is_some()) {
                if let Some(p) = sender.payload() {
                    out.send(kind::INPUT, &p);
                }
                last_input = now;
            }
        }
        if configured.is_some() && now - fb_t >= Duration::from_millis(100) {
            let fb = net::Feedback {
                interval_ms: (now - fb_t).as_millis().min(u16::MAX as u128) as u16,
                received: fb_recv,
                lost: fb_lost,
                bytes: fb_bytes,
                queue_delay_us: delay.take_queue_delay_us(),
                frames_lost: (reasm.frames_lost - frames_lost_sent).min(u16::MAX as u64) as u16,
                burst: std::mem::take(&mut fb_burst),
            };
            frames_lost_sent = reasm.frames_lost;
            out.send(kind::FEEDBACK, &fb.encode());
            (fb_recv, fb_lost, fb_bytes) = (0, 0, 0);
            fb_t = now;
        }
        if now - sec_t >= Duration::from_secs(1) {
            let total = sec_recv + sec_lost;
            STATE.lock().unwrap().loss_permille = if total > 0 { sec_lost * 1000 / total } else { 0 };
            (sec_recv, sec_lost, sec_t) = (0, 0, now);
        }
        // Modo del ratón (juego = cursor dibujado en el vídeo) y qué ver (solo el juego / escritorio).
        let show_video = shared.as_ref().is_some_and(|s| s.lock().unwrap().show_video);
        let desktop = super::DESKTOP.load(Ordering::Relaxed);
        if configured.is_some() && (sent_mode != Some((desktop, show_video)) || now - last_mode > Duration::from_secs(1)) {
            out.send(kind::CURSOR, &[!desktop as u8]);
            out.send(kind::VIEW, &[net::VIEW_DEFAULT, 0, 1, show_video as u8]);
            sent_mode = Some((desktop, show_video));
            last_mode = now;
        }
        if profile_sent.0 < 2 && now - profile_sent.1 > Duration::from_secs(if profile_sent.0 == 0 { 1 } else { 3 }) {
            for p in crate::profile::my_profile_packets() {
                out.send(kind::PROFILE, &p);
            }
            profile_sent = (profile_sent.0 + 1, now);
        }
        if lib.wants_library(now) {
            out.send(kind::LIBRARY_REQ, &[]);
        }
        if super::FIX_IMAGE.swap(false, Ordering::SeqCst) {
            out.send(kind::IDR_REQ, &[]);
        }
        if let Some(p) = orders.poll(now) {
            out.send(kind::ORDER, &p);
        }
        if let Some(cmds) = &cmds {
            while let Ok(c) = cmds.try_recv() {
                match c {
                    Cmd::Chat(t) => {
                        if !orders.push(kind::CHAT, t.as_bytes()) {
                            out.send(kind::CHAT, t.as_bytes());
                        }
                    }
                    Cmd::Room(rc) => {
                        let p = serde_json::to_vec(&rc).unwrap_or_default();
                        if !orders.push(kind::ROOM_CMD, &p) {
                            out.send(kind::ROOM_CMD, &p);
                        }
                    }
                    Cmd::SendFile(path) => files.add(path),
                    c => lib.command(c, now),
                }
            }
        }
        {
            let game = if matches!(lib.status.state.as_str(), "abriendo" | "jugando") { lib.status.name.clone() } else { String::new() };
            if !game.is_empty() && (game != controls_sent.0 || now - controls_sent.1 > Duration::from_secs(4)) {
                out.send(kind::CONTROLS, &crate::profile::controls_msg(&game).encode());
                controls_sent = (game, now);
            }
        }
        if let Some(sh) = &shared {
            files.tick(&sock, &tx, sh);
        }
        // Portapapeles: lo copiado aquí va al PC2.
        if shared.as_ref().is_some_and(|sh| sh.lock().unwrap().clipboard) && now - clip_at > Duration::from_millis(500) {
            clip_at = now;
            if let Some(t) = clip_board.changed() {
                crate::xp::funcion("portapapeles");
                clip.send(&t, now);
            }
        }
        for p in clip.due(now) {
            out.send(kind::CLIPBOARD, p);
        }
        // Calidad automática: según el juego (competitivo / tranquilo) y la batería.
        if now - quality_check > Duration::from_secs(2) {
            quality_check = now;
            let prof = crate::profile::profile_cached();
            let game = if matches!(lib.status.state.as_str(), "abriendo" | "jugando") { lib.status.name.clone() } else { String::new() };
            let qkind = if prof.auto_quality && !game.is_empty() { crate::profile::quality_kind(&prof, &game) } else { crate::calidad::Kind::Normal };
            let saver = prof.battery_saver && super::on_battery();
            let mut want = crate::calidad::decide((hello.fps, hello.bitrate_kbps), 60, qkind, saver.then_some(prof.saver));
            if let Some(m) = prof.manual_quality {
                want = crate::calidad::Want { fps: m.fps.clamp(10, 240), kbps: m.mbps.clamp(1, 150) * 1000, height: m.height };
            }
            let base = crate::calidad::Want { fps: hello.fps, kbps: hello.bitrate_kbps, height: 0 };
            if want != quality_sent || (want != base && now - quality_at > Duration::from_secs(5)) {
                if want != quality_sent {
                    info!("calidad automática: {} fps · {} kbps ({}{})", want.fps, want.kbps, if game.is_empty() { "sin juego".into() } else { format!("«{game}» {qkind:?}") }, if saver { ", con batería" } else { "" });
                }
                out.send(kind::QUALITY, &want.encode());
                quality_sent = want;
                quality_at = now;
            }
        }
        if let Some(p) = lib.pending_packet(now) {
            out.send(kind::GAME, &p);
        }
        if let Some((a, n)) = lib.power {
            out.send(kind::POWER, &[a]);
            lib.power = if n >= 2 { None } else { Some((a, n + 1)) };
        }
        if let Some(sh) = &shared {
            if got_any && now - last_rx > Duration::from_secs(10) {
                let mut g = sh.lock().unwrap();
                if !g.quit {
                    warn!("sin noticias del otro PC en 10 s: conexión perdida");
                    g.lost = true;
                    g.error = Some("se perdió la conexión".into());
                    g.quit = true;
                }
            }
            if sh.lock().unwrap().quit {
                break;
            }
            let want = {
                let g = sh.lock().unwrap();
                g.show_video || matches!(lib.status.state.as_str(), "abriendo" | "jugando")
            };
            super::VIDEO_WANTED.store(want, Ordering::SeqCst);
            if let Some(id) = covers.next_request(&lib.games, sh, now) {
                out.send(kind::COVER_REQ, id.as_bytes());
            }
        } else {
            super::VIDEO_WANTED.store(true, Ordering::SeqCst);
        }

        let n = match sock.recv(&mut buf, Duration::from_millis(2))? {
            Some((n, _)) => n,
            None => continue,
        };
        let Some((k, payload)) = rx.open(&mut buf[..n]) else { continue };
        let seq = rx.last_seq;
        if seq > max_seq {
            if max_seq > 0 {
                let gap = (seq - max_seq - 1).min(10_000) as u32;
                fb_lost += gap;
                fb_burst = fb_burst.max(gap.min(u16::MAX as u32) as u16);
                sec_lost += gap as u64;
            }
            max_seq = seq;
        }
        fb_recv += 1;
        sec_recv += 1;
        fb_bytes = fb_bytes.saturating_add(n as u32);
        last_rx = Instant::now();
        got_any = true;
        match k {
            kind::CONFIG => {
                let cfg: Config = serde_json::from_slice(payload)?;
                if cfg.version != net::PROTO_VERSION {
                    if host_error.is_none() {
                        error!("{} (PC2 v{}, este PC v{})", net::VERSION_MISMATCH, cfg.version, net::PROTO_VERSION);
                        host_error = Some(net::VERSION_MISMATCH.into());
                        STATE.lock().unwrap().error = host_error.clone();
                    }
                    continue;
                }
                let same_stream = configured.as_ref().is_some_and(|c| c.codec == cfg.codec && c.encoder == cfg.encoder);
                if configured.as_ref() != Some(&cfg) {
                    info!("configuración: {} ({}) {}x{} {} fps {} kbps", cfg.codec, cfg.encoder, cfg.width, cfg.height, cfg.fps, cfg.bitrate_kbps);
                    STATE.lock().unwrap().config = Some(cfg.clone());
                    if !same_stream {
                        reasm = Reassembler::default();
                        let _ = vtx.send(VideoMsg::Codec(cfg.codec.clone()));
                    }
                    crate::clip::configure(&cfg.codec, (cfg.width, cfg.height));
                    configured = Some(cfg);
                }
            }
            kind::VIDEO if configured.is_some() => match {
                delay.on_video(net::mono_us(), payload);
                reasm.push(payload)
            } {
                Reassembled::Frame => {
                    while let Some(f) = reasm.ready.pop_front() {
                        if crate::clip::push_video(f.key, &f.data) {
                            out.send(kind::IDR_REQ, &[]);
                        }
                        let _ = vtx.try_send(VideoMsg::Frame(f.data));
                    }
                }
                Reassembled::Loss => {
                    STATE.lock().unwrap().frames_lost = reasm.frames_lost;
                    if last_idr.elapsed() > Duration::from_millis(100) {
                        out.send(kind::IDR_REQ, &[]);
                        last_idr = Instant::now();
                    }
                }
                Reassembled::Nothing => {}
            },
            kind::PONG if payload.len() >= 16 => {
                let t_cli = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                STATE.lock().unwrap().rtt_us = net::mono_us().saturating_sub(t_cli);
            }
            kind::AUDIO => {
                player.push(payload);
                crate::clip::push_audio(payload);
            }
            kind::RUMBLE if payload.len() >= 3 => {
                let _ = rumble_tx.send([payload[0], payload[1], payload[2]]);
            }
            kind::CLIPBOARD if shared.as_ref().is_some_and(|sh| sh.lock().unwrap().clipboard) => {
                if let Some(t) = clip.recv(payload) {
                    clip_board.set(&t);
                }
            }
            kind::ORDER_ACK => orders.ack(payload),
            kind::FILE_ACK if payload.len() >= 8 => {
                files.ack(payload);
            }
            kind::VOICE if payload.len() > 4 => {
                let from = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                let muted = shared.as_ref().is_some_and(|sh| {
                    let mut g = sh.lock().unwrap();
                    g.speaking.insert(from, Instant::now());
                    *g.voice_rx.entry(from).or_default() += 1;
                    g.muted_local.contains(&from)
                });
                if !muted {
                    voices.entry(from).or_insert_with(super::audio::Player::spawn).push(&payload[4..]);
                }
            }
            kind::LIBRARY => {
                lib.on_library(payload);
                if let Some(sh) = &shared {
                    sh.lock().unwrap().games = lib.games.clone();
                }
            }
            kind::ROOM | kind::ROOM_PART => {
                let whole = if k == kind::ROOM_PART {
                    match room_asm.push(payload) {
                        Some(crate::library::Blob::Done(_, d)) => d,
                        _ => continue,
                    }
                } else {
                    payload.to_vec()
                };
                if let (Some(sh), Ok(v)) = (&shared, serde_json::from_slice::<crate::room::RoomView>(&whole)) {
                    orders.acks = v.orders;
                    super::ROOM.lock().unwrap().replace(v.clone());
                    sh.lock().unwrap().room = Some(v);
                }
            }
            kind::ROOM_ASK => {
                if let (Some(sh), Ok(v)) = (&shared, serde_json::from_slice::<serde_json::Value>(payload)) {
                    let id = v["id"].as_u64().unwrap_or(0) as u32;
                    let (user, device) = (v["user"].as_str().unwrap_or(""), v["device"].as_str().unwrap_or(""));
                    let label = if user.is_empty() || user == device { device.to_string() } else { format!("{user} · {device}") };
                    let mut g = sh.lock().unwrap();
                    if !g.join_asks.iter().any(|(i, _, _)| *i == id) {
                        g.join_asks.push((id, label, Instant::now()));
                    }
                }
            }
            kind::CHAT => {
                if let (Some(sh), Ok(v)) = (&shared, serde_json::from_slice::<serde_json::Value>(payload)) {
                    let seq = v["seq"].as_u64().unwrap_or(0);
                    let mut g = sh.lock().unwrap();
                    if !g.chat.iter().any(|(n, _, _)| *n == seq) {
                        g.chat.push((seq, v["from"].as_str().unwrap_or("").to_string(), v["text"].as_str().unwrap_or("").to_string()));
                        g.chat.sort_by_key(|c| c.0);
                        if g.chat.len() > 100 {
                            g.chat.remove(0);
                        }
                        g.chat_unread += 1;
                    }
                }
            }
            kind::INVITE => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(payload) {
                    match v["kind"].as_str() {
                        Some("invite") => {
                            let to = v["to"].as_str().unwrap_or("").to_string();
                            crate::account::send(puente_proto::AccReq::Invite { to, token: v["token"].as_str().unwrap_or("").into(), json: v["join"].as_str().unwrap_or("").into() });
                        }
                        Some("code") => {
                            if let Some(sh) = &shared {
                                let pw = if v["password"].as_bool() == Some(true) { " · con contraseña" } else { "" };
                                sh.lock().unwrap().room_code = Some(format!("{} ({} min · {} personas{pw})", v["code"].as_str().unwrap_or(""), v["minutes"], v["uses"]));
                            }
                        }
                        _ => {}
                    }
                }
            }
            kind::NOTICE => {
                if let Some(sh) = &shared {
                    sh.lock().unwrap().notice = Some((String::from_utf8_lossy(payload).into_owned(), Instant::now()));
                }
            }
            kind::HOSTINFO => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(payload) {
                    if let Some(sh) = &shared {
                        let mut g = sh.lock().unwrap();
                        g.locked = v["login"].as_bool() == Some(true);
                        g.vigia = v["vigia"].as_bool() == Some(true);
                        g.monitors = v["monitors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                    }
                    let macs: Vec<String> = v["macs"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
                    if let Ok(st) = crate::store::Store::open() {
                        let mut hs = st.hosts().unwrap_or_default();
                        if let Some(h) = hs.iter_mut().find(|h| h.noise_public == peer_key && h.macs != macs) {
                            h.macs = macs;
                            let _ = st.save_hosts(&hs);
                        }
                    }
                }
            }
            kind::PROFILE => match profile_asm.push(payload) {
                Some(crate::library::Blob::Done(name, png)) => crate::profile::store_peer_profile(&peer_key, &name, Some(&png), true),
                Some(crate::library::Blob::Missing(name)) => crate::profile::store_peer_profile(&peer_key, &name, None, true),
                None => {}
            },
            kind::COVER => {
                if let (Some(sh), Some(b)) = (&shared, covers.asm.push(payload)) {
                    covers.done(b, sh);
                }
            }
            kind::GAME_STATUS => {
                lib.on_status(payload);
                *super::CURRENT_GAME.lock().unwrap() = if lib.status.state == "jugando" { lib.status.name.clone() } else { String::new() };
                if let Some(sh) = &shared {
                    sh.lock().unwrap().status = lib.status.clone();
                }
            }
            kind::ERROR => {
                let msg = String::from_utf8_lossy(payload).into_owned();
                if host_error.as_deref() != Some(msg.as_str()) {
                    error!("error en el host: {msg}");
                    host_error = Some(msg);
                    STATE.lock().unwrap().error = host_error.clone();
                }
            }
            kind::BYE => {
                warn!("el host cerró la sesión");
                configured = None;
                if let Some(sh) = &shared {
                    let mut g = sh.lock().unwrap();
                    if payload.first() == Some(&2) {
                        g.lost = true;
                        g.handover = true;
                        g.error = Some("abriendo Bridge;Gate en el otro PC".into());
                    } else if payload.first() == Some(&1) {
                        g.lost = true;
                        g.error = Some("el otro PC ha cambiado de pantalla; reconectando".into());
                    } else {
                        g.error = Some(host_error.clone().unwrap_or_else(|| "el otro PC cerró la conexión".into()));
                    }
                    g.quit = true;
                } else {
                    break;
                }
            }
            _ => {}
        }
    }
    // Despedirse (el PC2 suelta lo que siguiera pulsado al cerrar la sesión).
    out.send(kind::BYE, &[]);
    Ok(())
}

enum VideoMsg {
    Codec(String),
    Frame(Vec<u8>),
}

fn video_loop(rx: mpsc::Receiver<VideoMsg>, running: Arc<AtomicBool>) {
    let mut dec: Option<video::Decoder> = None;
    let mut errors = 0u32;
    while running.load(Ordering::Relaxed) {
        let m = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(m) => m,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        match m {
            VideoMsg::Codec(c) => {
                dec = match video::Decoder::new(&c) {
                    Ok(d) => {
                        STATE.lock().unwrap().decoder = if d.hardware { "hardware" } else { "CPU" };
                        Some(d)
                    }
                    Err(e) => {
                        error!("decodificador: {e:#}");
                        STATE.lock().unwrap().error = Some(format!("no se puede decodificar el vídeo: {e:#}"));
                        None
                    }
                }
            }
            VideoMsg::Frame(data) => {
                let Some(d) = dec.as_mut() else { continue };
                match d.decode(&data) {
                    Ok(Some(img)) => {
                        // captura pedida: este fotograma, en PNG
                        if let Some(path) = crate::clip::take_shot() {
                            let (w, h, px) = (img.w as u32, img.h as u32, img.px.clone());
                            std::thread::spawn(move || match image::RgbaImage::from_raw(w, h, px).map(|i| i.save(&path)) {
                                Some(Ok(())) => {
                                    info!("captura guardada: {}", path.display());
                                    crate::clip::set_result(path.display().to_string(), true);
                                    crate::xp::funcion("captura");
                                }
                                other => crate::clip::set_result(format!("no se pudo guardar la captura: {other:?}"), false),
                            });
                        }
                        let mut f = super::FRAME.lock().unwrap();
                        *f = Some(img);
                        STATE.lock().unwrap().frames += 1;
                        super::repaint();
                    }
                    Ok(None) => {}
                    Err(e) => {
                        errors += 1;
                        if errors < 5 {
                            warn!("decodificar: {e:#}");
                        }
                        super::FIX_IMAGE.store(true, Ordering::SeqCst);
                    }
                }
            }
        }
    }
}

/// Carátulas de los juegos del PC2: de una en una, con caché de un día.
#[derive(Default)]
struct Covers {
    asm: crate::library::BlobAssembler,
    current: Option<(String, Instant, u32)>,
    failed: HashSet<String>,
}

fn cover_cache(id: &str) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let h = data_encoding::HEXLOWER.encode(&Sha256::digest(id.as_bytes())[..8]);
    Some(crate::store::Store::open().ok()?.dir().join("caratulas3").join(format!("{h}.img")))
}

impl Covers {
    fn next_request(&mut self, games: &[crate::library::Game], sh: &Shared, now: Instant) -> Option<String> {
        if let Some((id, t, tries)) = &mut self.current {
            if now - *t < Duration::from_secs(2) {
                return None;
            }
            if *tries >= 3 {
                self.failed.insert(id.clone());
                sh.lock().unwrap().covers.insert(id.clone(), None);
                self.current = None;
            } else {
                *t = now;
                *tries += 1;
                return Some(id.clone());
            }
        }
        let mut g = sh.lock().unwrap();
        for game in games {
            if g.covers.contains_key(&game.id) || self.failed.contains(&game.id) {
                continue;
            }
            let fresh = |p: &std::path::PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(86_400));
            if let Some(data) = cover_cache(&game.id).filter(fresh).and_then(|p| std::fs::read(p).ok()) {
                g.covers.insert(game.id.clone(), Some(data));
                continue;
            }
            self.current = Some((game.id.clone(), now, 1));
            return Some(game.id.clone());
        }
        None
    }

    fn done(&mut self, b: crate::library::Blob, sh: &Shared) {
        let (id, data) = match b {
            crate::library::Blob::Done(id, d) => (id, Some(d)),
            crate::library::Blob::Missing(id) => (id, None),
        };
        if let (Some(d), Some(p)) = (&data, cover_cache(&id)) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, d);
        }
        if self.current.as_ref().is_some_and(|c| c.0 == id) {
            self.current = None;
        }
        sh.lock().unwrap().covers.insert(id, data);
    }
}
