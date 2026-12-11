//! Sesión de juego de la Vita: el mismo protocolo que `app/src/portatil/sesion.rs` (HELLO,
//! CONFIG, vídeo con FEC, ping, informes de red, mando), reducido a lo de la V1: vídeo H.264 por
//! hardware y el mando de la Vita como un mando de Xbox en el otro PC. Sonido, biblioteca y el
//! resto llegan en las siguientes fases.

use crate::connect::Connected;
use crate::net::{self, Config, Crypto, Hello, PadState, Reassembled, Reassembler, kind};
use crate::video;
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
    pub frames: u64,
    pub config: Option<Config>,
    pub error: Option<String>,
    pub rtt_us: u64,
    pub loss_permille: u64,
    pub frames_lost: u64,
    pub decoder: &'static str,
    pub kbps: u32,
    pub terminada: bool,
}

pub struct Sesion {
    pub estado: Arc<Mutex<Estado>>,
    pub pad: Arc<Mutex<PadState>>,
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
pub const ANCHO: u32 = 960;
pub const ALTO: u32 = 544;
pub const FPS: u32 = 30;
pub const KBPS: u32 = 8000;

pub fn empezar(conn: Connected) -> Sesion {
    let estado = Arc::new(Mutex::new(Estado::default()));
    let pad = Arc::new(Mutex::new(PadState { slot: 0, connected: true, ..Default::default() }));
    let running = Arc::new(AtomicBool::new(true));
    let s = Sesion { estado: estado.clone(), pad: pad.clone(), running: running.clone(), peer_name: conn.peer_name.clone() };
    std::thread::Builder::new()
        .name("sesion".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            if let Err(e) = bucle(conn, estado.clone(), pad, running.clone()) {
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

fn bucle(conn: Connected, estado: Arc<Mutex<Estado>>, pad: Arc<Mutex<PadState>>, running: Arc<AtomicBool>) -> Result<()> {
    let hello = Hello {
        version: net::PROTO_VERSION,
        width: ANCHO,
        height: ALTO,
        fps: FPS,
        bitrate_kbps: KBPS,
        codecs: vec!["h264".into()],
        build: crate::update::BUILD,
        kbd: String::new(),
    };
    info!("vita: conectado con «{}»; pidiendo {}x{} {} fps {} kbps h264", conn.peer_name, ANCHO, ALTO, FPS, KBPS);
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
    {
        let (estado, running) = (estado.clone(), running.clone());
        std::thread::Builder::new().name("video".into()).stack_size(256 * 1024).spawn(move || video_loop(vrx, estado, running))?;
    }

    let hello_json = serde_json::to_vec(&hello)?;
    let mut buf = vec![0u8; 2048];
    let mut configured: Option<Config> = None;
    let mut reasm = Reassembler::default();
    let t0 = Instant::now() - Duration::from_secs(2);
    let (mut last_hello, mut last_ping, mut last_idr, mut last_mode, mut last_pad) = (t0, t0, t0, t0, t0);
    let mut sent_pad: Option<PadState> = None;
    let mut fb_t = Instant::now();
    let (mut fb_recv, mut fb_lost, mut fb_bytes) = (0u32, 0u32, 0u32);
    let mut max_seq = 0u64;
    let mut frames_lost_sent = 0u64;
    let (mut sec_recv, mut sec_lost, mut sec_bytes, mut sec_t) = (0u64, 0u64, 0u64, Instant::now());
    let mut last_rx = Instant::now();
    let mut host_error: Option<String> = None;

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
        if configured.is_some() && reasm.waiting_key() && now - last_idr > Duration::from_millis(250) {
            send(&mut tx, kind::IDR_REQ, &[], &mut out);
            last_idr = now;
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
                queue_delay_us: 0,
                frames_lost: (reasm.frames_lost - frames_lost_sent).min(u16::MAX as u64) as u16,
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
            (sec_recv, sec_lost, sec_bytes, sec_t) = (0, 0, 0, now);
        }
        // juego (cursor dibujado) y que se vea siempre el vídeo
        if configured.is_some() && now - last_mode > Duration::from_secs(1) {
            send(&mut tx, kind::CURSOR, &[1], &mut out);
            send(&mut tx, kind::VIEW, &[net::VIEW_DEFAULT, 0, 1, 1], &mut out);
            last_mode = now;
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
                        reasm = Reassembler::default();
                        let _ = vtx.send(VideoMsg::Codec(cfg.codec.clone()));
                    }
                    estado.lock().unwrap().config = Some(cfg.clone());
                    configured = Some(cfg);
                }
            }
            kind::VIDEO if configured.is_some() => match reasm.push(payload) {
                Reassembled::Frame => {
                    while let Some(f) = reasm.ready.pop_front() {
                        let _ = vtx.try_send(VideoMsg::Frame(f.data));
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
            },
            kind::PONG if payload.len() >= 16 => {
                let t_cli = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                estado.lock().unwrap().rtt_us = net::mono_us().saturating_sub(t_cli);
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

fn video_loop(rx: mpsc::Receiver<VideoMsg>, estado: Arc<Mutex<Estado>>, running: Arc<AtomicBool>) {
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
                let Some(d) = dec.as_mut() else { continue };
                match d.decode_yuv(&data) {
                    Ok(Some(img)) => {
                        let mut e = estado.lock().unwrap();
                        e.frame = Some(img);
                        e.frames += 1;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        errors += 1;
                        if errors < 5 {
                            warn!("decodificar: {e:#}");
                        }
                    }
                }
            }
        }
    }
}
