//! Sesión de juego de la Vita: el mismo protocolo que `app/src/portatil/sesion.rs` (HELLO,
//! CONFIG, vídeo con FEC, ping, informes de red, mando), reducido a lo de la V1: vídeo H.264 por
//! hardware y el mando de la Vita como un mando de Xbox en el otro PC. Sonido, biblioteca y el
//! resto llegan en las siguientes fases.

use crate::connect::Connected;
use crate::net::{self, Config, Crypto, Hello, PadState, Reassembled, Reassembler, kind};
use crate::{audio, video};
use anyhow::Result;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Lo que la interfaz enseña de la sesión.
#[derive(Default)]
pub struct Estado {
    pub frame: Option<video::Yuv>,
    /// Búfer de un fotograma ya enseñado, para reutilizarlo (sin reservar 1 MB por fotograma).
    pub libre: Option<Vec<u8>>,
    pub frames: u64,
    pub config: Option<Config>,
    pub error: Option<String>,
    pub rtt_us: u64,
    pub loss_permille: u64,
    pub frames_lost: u64,
    pub decoder: &'static str,
    pub kbps: u32,
    pub terminada: bool,
    /// Quién habla por la voz de la partida (id → último paquete).
    pub hablando: std::collections::HashMap<u32, Instant>,
    /// La sala (jugadores, votaciones…), el chat, la biblioteca del otro PC y su juego.
    pub room: Option<crate::room::RoomView>,
    pub chat: Vec<(u64, String, String)>,
    pub games: Vec<crate::library::Game>,
    pub status: crate::library::GameStatus,
    pub notice: Option<(String, Instant)>,
}

/// Lo que la interfaz pide a la sesión.
pub enum Orden {
    /// Abrir un juego de la biblioteca del otro PC (por su id).
    Abrir(String),
    CerrarJuego,
    Sala(crate::room::RoomCmd),
    Chat(String),
}

pub struct Sesion {
    pub estado: Arc<Mutex<Estado>>,
    pub pad: Arc<Mutex<PadState>>,
    /// Micrófono de la Vita → al juego del otro PC (MIC) y → a la voz de la partida (VOICE).
    pub mic: Arc<AtomicBool>,
    pub voz: Arc<AtomicBool>,
    pub ordenes: mpsc::Sender<Orden>,
    running: Arc<AtomicBool>,
    pub peer_name: String,
}

impl Sesion {
    pub fn parar(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
    pub fn viva(&self) -> bool {
        self.running.load(Ordering::SeqCst) && !self.estado.lock().unwrap().terminada
    }
}

/// Lo que se pide al otro PC: la pantalla de la Vita, H.264 y un caudal que aguanta su Wi-Fi.
/// (en Android, 1280×720: los móviles decodifican más y su Wi-Fi suele ser de 5 GHz)
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub const ANCHO: u32 = 960;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub const ALTO: u32 = 544;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub const ANCHO: u32 = 1280;
#[cfg(any(target_os = "android", target_os = "ios"))]
pub const ALTO: u32 = 720;

/// Los códecs que se piden, del mejor al peor: la Vita solo H.264; Android, HEVC si el móvil lo decodifica.
fn codecs() -> Vec<String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    if video::soporta("hevc") {
        return vec!["hevc".into(), "h264".into()];
    }
    vec!["h264".into()]
}

pub fn empezar(conn: Connected, pc_id: String) -> Sesion {
    let estado = Arc::new(Mutex::new(Estado::default()));
    let pad = Arc::new(Mutex::new(PadState { slot: 0, connected: true, ..Default::default() }));
    let running = Arc::new(AtomicBool::new(true));
    let (mic, voz) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (otx, orx) = mpsc::channel();
    let s = Sesion { estado: estado.clone(), pad: pad.clone(), mic: mic.clone(), voz: voz.clone(), ordenes: otx, running: running.clone(), peer_name: conn.peer_name.clone() };
    std::thread::Builder::new()
        .name("sesion".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            if let Err(e) = bucle(conn, pc_id, estado.clone(), pad, (mic, voz), orx, running.clone()) {
                error!("sesión: {e:#}");
                estado.lock().unwrap().error = Some(format!("{e:#}"));
            }
            estado.lock().unwrap().terminada = true;
        })
        .expect("hilo de la sesión");
    s
}

enum VideoMsg {
    Codec(String),
    Frame(Vec<u8>),
}

fn bucle(conn: Connected, pc_id: String, estado: Arc<Mutex<Estado>>, pad: Arc<Mutex<PadState>>, (mic, voz): (Arc<AtomicBool>, Arc<AtomicBool>), ordenes: mpsc::Receiver<Orden>, running: Arc<AtomicBool>) -> Result<()> {
    let hello = Hello {
        version: net::PROTO_VERSION,
        width: ANCHO,
        height: ALTO,
        fps: crate::cfg::get().fps,
        bitrate_kbps: crate::cfg::get().mbps * 1000,
        codecs: codecs(),
        build: crate::update::BUILD,
        kbd: String::new(),
        relay: false,
        skel: false,
    };
    info!("conectado con «{}»; pidiendo {}x{} {} fps {} kbps {:?}", conn.peer_name, ANCHO, ALTO, hello.fps, hello.bitrate_kbps, hello.codecs);
    let random: [u8; 32] = rand::random();
    let keys = net::session_keys(&conn.stream_secret, &random);
    let sock = conn.transport.clone();
    let mut tx = Crypto::new(&keys.c2h, net::Dir::ClientToHost);
    let mut rx = Crypto::new(&keys.h2c, net::Dir::ClientToHost);
    let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
    let mut send = |tx: &mut Crypto, k: u8, p: &[u8], out: &mut Vec<u8>| {
        tx.seal(k, p, out);
        sock.send(out);
    };

    // decodificar en su hilo: la red nunca espera al vídeo
    let (vtx, vrx) = mpsc::sync_channel::<VideoMsg>(32);
    // fotogramas esperando a decodificarse (si hay más de uno, solo se copia el último)
    let en_cola = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    // el hilo de vídeo pide un fotograma clave si el decodificador falla; y cuenta lo que saca
    let pide_idr = Arc::new(AtomicBool::new(false));
    let decodificados = Arc::new(std::sync::atomic::AtomicU32::new(0));
    {
        let (estado, running, en_cola, pide_idr, decodificados) = (estado.clone(), running.clone(), en_cola.clone(), pide_idr.clone(), decodificados.clone());
        std::thread::Builder::new().name("video".into()).stack_size(256 * 1024).spawn(move || video_loop(vrx, estado, running, en_cola, pide_idr, decodificados))?;
    }

    // sonido del otro PC y voces de la partida
    let player = audio::Player::spawn(audio::Port::Main);
    let mut voices: std::collections::HashMap<u32, audio::Player> = std::collections::HashMap::new();
    // micrófono → (tipo, paquete) → este hilo lo cifra y lo envía
    let (mtx, mrx) = mpsc::sync_channel::<(u8, Vec<u8>)>(64);
    {
        let running = running.clone();
        std::thread::Builder::new()
            .name("micro".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                let any = || mic.load(Ordering::Relaxed) || voz.load(Ordering::Relaxed);
                while running.load(Ordering::Relaxed) {
                    if !any() {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    audio::mic_loop(
                        || !any() || !running.load(Ordering::Relaxed),
                        |p| {
                            for (on, k) in [(&mic, kind::MIC), (&voz, kind::VOICE)] {
                                if on.load(Ordering::Relaxed) {
                                    let _ = mtx.try_send((k, p.to_vec()));
                                }
                            }
                        },
                    );
                    // (si el micrófono falla, no reintentar en bucle)
                    std::thread::sleep(Duration::from_secs(1));
                }
            })?;
    }

    let mut lib = crate::library::LibClient::default();
    // órdenes de la sala y chat: se repiten hasta que el otro PC las confirma
    let mut orders = crate::ordenes::Sender::default();
    let mut caratulas = crate::caratulas::Pedidor::default();
    let peer_name = conn.peer_name.clone();
    let hello_json = serde_json::to_vec(&hello)?;
    let mut buf = vec![0u8; 2048];
    let mut configured: Option<Config> = None;
    let mut reasm = Reassembler::default();
    // (retraso de cola: el otro PC baja la calidad antes de que la red se sature)
    let mut delay = net::QueueDelay::default();
    // (estado de la sala troceado cuando no cabe en un paquete: 4+ jugadores)
    let mut room_asm = crate::library::BlobAssembler::default();
    let t0 = Instant::now() - Duration::from_secs(2);
    let (mut last_hello, mut last_ping, mut last_idr, mut last_mode, mut last_pad) = (t0, t0, t0, t0, t0);
    let mut sent_pad: Option<PadState> = None;
    let mut fb_t = Instant::now();
    let (mut fb_recv, mut fb_lost, mut fb_bytes) = (0u32, 0u32, 0u32);
    let mut max_seq = 0u64;
    let mut fb_burst = 0u16;
    let mut frames_lost_sent = 0u64;
    let (mut sec_recv, mut sec_lost, mut sec_bytes, mut sec_t) = (0u64, 0u64, 0u64, Instant::now());
    let mut last_rx = Instant::now();
    let mut host_error: Option<String> = None;
    // diagnóstico de los primeros 30 s: cuánto vídeo llega y cuánto sale del decodificador
    let (mut dg_t, mut dg_rx, mut dg_key, mut dg_idr) = (Instant::now(), 0u32, 0u32, 0u32);
    let mut dg_inicio: Option<Instant> = None;
    let (mut red_ms, mut red_pierde, mut red_perdidos) = (0u64, 0u64, 0u64);

    while running.load(Ordering::Relaxed) {
        let now = Instant::now();
        if configured.is_none() && now - last_hello > Duration::from_millis(300) {
            tx.seal_prefixed(kind::HELLO, &random, &hello_json, &mut out);
            sock.send(&out);
            last_hello = now;
        }
        if now - last_ping > Duration::from_millis(500) {
            send(&mut tx, kind::PING, &net::mono_us().to_le_bytes(), &mut out);
            last_ping = now;
        }
        // carátulas de la biblioteca de ese PC (de una en una: cada una son ~100 paquetes)
        if configured.is_some()
            && let Some(id) = caratulas.siguiente(&lib.games, now)
        {
            send(&mut tx, kind::COVER_REQ, id.as_bytes(), &mut out);
        }
        let falla = pide_idr.swap(false, Ordering::Relaxed);
        if configured.is_some() && (reasm.waiting_key() || falla) && now - last_idr > Duration::from_millis(250) {
            send(&mut tx, kind::IDR_REQ, &[], &mut out);
            last_idr = now;
            dg_idr += 1;
        }
        if let Some(t) = dg_inicio
            && t.elapsed() < Duration::from_secs(30)
            && dg_t.elapsed() >= Duration::from_secs(1)
        {
            info!(
                "vídeo +{} s: llegan {dg_rx} (clave {dg_key}), decodificados {}, claves pedidas {dg_idr}, esperando clave: {}",
                t.elapsed().as_secs(),
                decodificados.swap(0, Ordering::Relaxed),
                reasm.waiting_key()
            );
            (dg_t, dg_rx, dg_key, dg_idr) = (Instant::now(), 0, 0, 0);
        }
        // (después, un resumen cada 10 s durante toda la partida: para buscar tirones de red)
        if dg_inicio.is_some_and(|t| t.elapsed() >= Duration::from_secs(30)) && dg_t.elapsed() >= Duration::from_secs(10) {
            let (kbps, dec) = (estado.lock().unwrap().kbps, decodificados.swap(0, Ordering::Relaxed));
            info!(
                "red ({} s): {dg_rx} fotogramas, {dec} decodificados, {} perdidos, claves pedidas {dg_idr}, {kbps} kbps, peor segundo: {} ms y {:.1} % de pérdida",
                dg_t.elapsed().as_secs(),
                reasm.frames_lost - red_perdidos,
                red_ms / 1000,
                red_pierde as f32 / 10.0
            );
            (dg_t, dg_rx, dg_key, dg_idr) = (Instant::now(), 0, 0, 0);
            (red_ms, red_pierde, red_perdidos) = (0, 0, reasm.frames_lost);
        }
        // mando de la Vita: en cada cambio y cada 100 ms (si se pierde uno, el siguiente lo arregla)
        if configured.is_some() {
            let p = *pad.lock().unwrap();
            if sent_pad != Some(p) || now - last_pad > Duration::from_millis(100) {
                send(&mut tx, kind::PAD, &p.encode(), &mut out);
                sent_pad = Some(p);
                last_pad = now;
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
            send(&mut tx, kind::FEEDBACK, &fb.encode(), &mut out);
            (fb_recv, fb_lost, fb_bytes) = (0, 0, 0);
            fb_t = now;
        }
        if now - sec_t >= Duration::from_secs(1) {
            let total = sec_recv + sec_lost;
            let mut e = estado.lock().unwrap();
            e.loss_permille = if total > 0 { sec_lost * 1000 / total } else { 0 };
            e.kbps = (sec_bytes * 8 / 1000) as u32;
            (red_ms, red_pierde) = (red_ms.max(e.rtt_us), red_pierde.max(e.loss_permille));
            (sec_recv, sec_lost, sec_bytes, sec_t) = (0, 0, 0, now);
        }
        // juego (cursor dibujado) y que se vea siempre el vídeo
        if configured.is_some() && now - last_mode > Duration::from_secs(1) {
            send(&mut tx, kind::CURSOR, &[1], &mut out);
            // (sin pantalla virtual, como el PC por defecto: con ella el otro PC enseñaba una
            // pantalla nueva vacía, en negro hasta abrir un juego)
            send(&mut tx, kind::VIEW, &[net::VIEW_DEFAULT, 0, 0, 1], &mut out);
            last_mode = now;
        }
        while let Ok((k, p)) = mrx.try_recv() {
            send(&mut tx, k, &p, &mut out);
        }
        // biblioteca del otro PC (hasta tenerla) y órdenes de la interfaz
        if configured.is_some() && lib.wants_library(now) {
            send(&mut tx, kind::LIBRARY_REQ, &[], &mut out);
        }
        if let Some(p) = orders.poll(now) {
            send(&mut tx, kind::ORDER, &p, &mut out);
        }
        while configured.is_some() && let Ok(o) = ordenes.try_recv() {
            match o {
                Orden::Abrir(id) => lib.command(crate::library::Cmd::LaunchId(id), now),
                Orden::CerrarJuego => lib.command(crate::library::Cmd::Close, now),
                Orden::Sala(rc) => {
                    let p = serde_json::to_vec(&rc).unwrap_or_default();
                    if !orders.push(kind::ROOM_CMD, &p) {
                        send(&mut tx, kind::ROOM_CMD, &p, &mut out);
                    }
                }
                Orden::Chat(t) => {
                    if !orders.push(kind::CHAT, t.as_bytes()) {
                        send(&mut tx, kind::CHAT, t.as_bytes(), &mut out);
                    }
                }
            }
        }
        if configured.is_some() && let Some(p) = lib.pending_packet(now) {
            send(&mut tx, kind::GAME, &p, &mut out);
        }
        if now - last_rx > Duration::from_secs(10) {
            warn!("sin noticias del otro PC en 10 s: conexión perdida");
            estado.lock().unwrap().error = Some("se perdió la conexión".into());
            break;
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
        sec_bytes += n as u64;
        fb_bytes = fb_bytes.saturating_add(n as u32);
        last_rx = Instant::now();
        match k {
            kind::CONFIG => {
                let cfg: Config = serde_json::from_slice(payload)?;
                if cfg.version != net::PROTO_VERSION {
                    if host_error.is_none() {
                        error!("{} (otro PC v{}, Vita v{})", net::VERSION_MISMATCH, cfg.version, net::PROTO_VERSION);
                        host_error = Some(net::VERSION_MISMATCH.into());
                        estado.lock().unwrap().error = host_error.clone();
                    }
                    continue;
                }
                if configured.as_ref() != Some(&cfg) {
                    info!("configuración: {} ({}) {}x{} {} fps {} kbps", cfg.codec, cfg.encoder, cfg.width, cfg.height, cfg.fps, cfg.bitrate_kbps);
                    let same = configured.as_ref().is_some_and(|c| c.codec == cfg.codec && c.encoder == cfg.encoder);
                    if !same {
                        // (`reasm.rfi` se queda en false: la Vita guarda solo `sps::MAX_REFS` fotogramas y
                        // el de recuperación puede apoyarse en uno más antiguo; se piden fotogramas clave)
                        reasm = Reassembler::default();
                        let _ = vtx.send(VideoMsg::Codec(cfg.codec.clone()));
                    }
                    estado.lock().unwrap().config = Some(cfg.clone());
                    configured = Some(cfg);
                    // pedir ya el fotograma clave (el primero pudo llegar antes que la configuración)
                    send(&mut tx, kind::IDR_REQ, &[], &mut out);
                    last_idr = Instant::now();
                    dg_inicio.get_or_insert_with(Instant::now);
                }
            }
            kind::VIDEO if configured.is_some() => {
                // recuperación que pidió otro invitado: puede usar un fotograma que aquí ya no está
                if net::FragHeader::read(payload).is_some_and(|(h, _)| h.flags & net::FLAG_RECOVERY != 0) {
                    pide_idr.store(true, Ordering::Relaxed);
                }
                delay.on_video(net::mono_us(), payload);
                match reasm.push(payload) {
                Reassembled::Frame => {
                    while let Some(f) = reasm.ready.pop_front() {
                        dg_rx += 1;
                        dg_key += f.key as u32;
                        if vtx.try_send(VideoMsg::Frame(f.data)).is_ok() {
                            en_cola.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
                Reassembled::Loss => {
                    estado.lock().unwrap().frames_lost = reasm.frames_lost;
                    if last_idr.elapsed() > Duration::from_millis(100) {
                        send(&mut tx, kind::IDR_REQ, &[], &mut out);
                        last_idr = Instant::now();
                    }
                }
                Reassembled::Nothing => {}
                }
            }
            kind::PONG if payload.len() >= 16 => {
                let t_cli = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                estado.lock().unwrap().rtt_us = net::mono_us().saturating_sub(t_cli);
            }
            kind::ORDER_ACK => orders.ack(payload),
            kind::AUDIO => player.push(payload),
            kind::LIBRARY => {
                lib.on_library(payload);
                let mut e = estado.lock().unwrap();
                if e.games != lib.games {
                    e.games = lib.games.clone();
                    crate::biblio::guardar(&pc_id, &peer_name, &lib.games);
                }
            }
            kind::COVER => {
                if let Some(b) = caratulas.asm.push(payload) {
                    caratulas.recibido(b, &lib.games);
                }
            }
            kind::GAME_STATUS => {
                lib.on_status(payload);
                estado.lock().unwrap().status = lib.status.clone();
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
                if let Ok(v) = serde_json::from_slice::<crate::room::RoomView>(&whole) {
                    orders.acks = v.orders;
                    estado.lock().unwrap().room = Some(v);
                }
            }
            kind::CHAT => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(payload) {
                    let seq = v["seq"].as_u64().unwrap_or(0);
                    let mut e = estado.lock().unwrap();
                    if !e.chat.iter().any(|(n, _, _)| *n == seq) {
                        e.chat.push((seq, v["from"].as_str().unwrap_or("").to_string(), v["text"].as_str().unwrap_or("").to_string()));
                        e.chat.sort_by_key(|c| c.0);
                        if e.chat.len() > 100 {
                            e.chat.remove(0);
                        }
                    }
                }
            }
            kind::NOTICE => estado.lock().unwrap().notice = Some((String::from_utf8_lossy(payload).into_owned(), Instant::now())),
            kind::VOICE if payload.len() > 4 => {
                let from = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                estado.lock().unwrap().hablando.insert(from, Instant::now());
                voices.entry(from).or_insert_with(|| audio::Player::spawn(audio::Port::Voice)).push(&payload[4..]);
            }
            kind::ERROR => {
                let msg = String::from_utf8_lossy(payload).into_owned();
                if host_error.as_deref() != Some(msg.as_str()) {
                    error!("error en el otro PC: {msg}");
                    host_error = Some(msg);
                    estado.lock().unwrap().error = host_error.clone();
                }
            }
            kind::BYE => {
                warn!("el otro PC cerró la sesión");
                let mut e = estado.lock().unwrap();
                if e.error.is_none() {
                    e.error = Some(host_error.clone().unwrap_or_else(|| "el otro PC cerró la conexión".into()));
                }
                break;
            }
            _ => {}
        }
    }
    // despedirse (el otro PC suelta lo que siguiera pulsado)
    let p = PadState { slot: 0, connected: false, ..Default::default() };
    send(&mut tx, kind::PAD, &p.encode(), &mut out);
    send(&mut tx, kind::BYE, &[], &mut out);
    running.store(false, Ordering::SeqCst);
    Ok(())
}

fn video_loop(
    rx: mpsc::Receiver<VideoMsg>,
    estado: Arc<Mutex<Estado>>,
    running: Arc<AtomicBool>,
    en_cola: Arc<std::sync::atomic::AtomicUsize>,
    pide_idr: Arc<AtomicBool>,
    decodificados: Arc<std::sync::atomic::AtomicU32>,
) {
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
                dec = None;
                dec = match video::Decoder::new(&c) {
                    Ok(d) => {
                        estado.lock().unwrap().decoder = if d.hardware { "hardware" } else { "CPU" };
                        Some(d)
                    }
                    Err(e) => {
                        error!("decodificador: {e:#}");
                        estado.lock().unwrap().error = Some(format!("no se puede decodificar el vídeo: {e:#}"));
                        None
                    }
                }
            }
            VideoMsg::Frame(data) => {
                let quedan = en_cola.fetch_sub(1, Ordering::Relaxed).saturating_sub(1);
                let Some(d) = dec.as_mut() else { continue };
                let buf = estado.lock().unwrap().libre.take().unwrap_or_default();
                match d.decode_yuv_en(&data, buf, quedan == 0) {
                    Ok(Some(img)) => {
                        decodificados.fetch_add(1, Ordering::Relaxed);
                        let mut e = estado.lock().unwrap();
                        // (el que no llegó a enseñarse se reutiliza)
                        if let Some(old) = e.frame.replace(img) {
                            e.libre = Some(old.data);
                        }
                        e.frames += 1;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        errors += 1;
                        pide_idr.store(true, Ordering::Relaxed);
                        if errors < 5 {
                            warn!("decodificar: {e:#}");
                        }
                    }
                }
            }
        }
    }
}
