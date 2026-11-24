//! Modo host (PC2): espera a un cliente, captura, codifica y envía; recibe e inyecta entradas.
//! F1: solo red local, con código de sesión. En F2 llega la conexión por internet y el emparejamiento.

use crate::net::{self, Config, Crypto, Dir, Hello, InputReceiver, kind};
use crate::win::{
    self, HwDevice,
    capture::{self, Capture},
    cursor::CursorPainter,
    encode::Encoder,
    inject,
    vproc::{VideoProc, letterbox},
};
use anyhow::{Context, Result};
use std::{
    collections::HashMap,
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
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
    pub port: u16,
    pub monitor: usize,
}

const SESSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Estado compartido entre el hilo de red y el de captura/codificación.
struct Shared {
    stop: AtomicBool,
    idr: AtomicBool,
    /// Dibujar el cursor del host en el vídeo (modo juego) o no (modo escritorio: el cliente usa el suyo).
    draw_cursor: AtomicBool,
    config: Mutex<Option<Config>>,
}

struct Session {
    random: [u8; 32],
    peer: SocketAddr,
    rx: Crypto,
    tx: Arc<Mutex<Crypto>>,
    shared: Arc<Shared>,
    inputs: InputReceiver,
    last_rx: Instant,
    worker: Option<JoinHandle<Result<()>>>,
    /// Error que paró el streaming: se le repite al cliente en cada HELLO (sin reintentar en bucle).
    failed: Option<String>,
}

impl Session {
    fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

pub fn run(args: HostArgs) -> Result<()> {
    win::high_res_timer();
    let monitors = capture::monitors()?;
    anyhow::ensure!(!monitors.is_empty(), "no hay ningún monitor activo que capturar");
    for (i, m) in monitors.iter().enumerate() {
        info!("monitor {i}: {} {}x{} (conectado a {})", m.name, m.width, m.height, m.gpu);
    }
    anyhow::ensure!(args.monitor < monitors.len(), "el monitor {} no existe", args.monitor);
    drop(monitors);

    let code = net::new_session_code();
    let code_key = net::key_from_code(&code);
    let sock = make_socket(args.port)?;
    let ip = local_ip().map(|i| i.to_string()).unwrap_or_else(|| "<IP de este PC>".into());
    println!();
    println!("  ┌───────────────────────────────────────────────┐");
    println!("  │  PUENTE · modo host (red local, fase F1)       │");
    println!("  │  En el otro PC ejecuta:                        │");
    println!("  │    puente --cliente {:<27}│", format!("{ip}:{}", args.port));
    println!("  │  Código: {:<38}│", code);
    println!("  └───────────────────────────────────────────────┘");
    println!();

    let mut session: Option<Session> = None;
    let mut buf = vec![0u8; 2048];
    sock.set_read_timeout(Some(Duration::from_millis(100)))?;
    loop {
        if let Some(s) = &mut session {
            if s.last_rx.elapsed() > SESSION_TIMEOUT {
                warn!("cliente {} sin responder: fin de la sesión", s.peer);
                s.stop();
                session = None;
            } else if s.worker.as_ref().is_some_and(|w| w.is_finished()) {
                let msg = match s.worker.take().unwrap().join() {
                    Ok(Err(e)) => format!("{e:#}"),
                    Ok(Ok(())) => "el streaming terminó".into(),
                    Err(_) => "fallo interno del hilo de captura".into(),
                };
                error!("streaming: {msg}");
                send(&sock, s.peer, &s.tx, kind::ERROR, truncate(&msg).as_bytes());
                s.failed = Some(msg);
            }
        }
        let (n, from) = match sock.recv_from(&mut buf) {
            Ok(x) => x,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => continue, // ICMP de Windows
            Err(e) => return Err(e.into()),
        };
        let pkt = &mut buf[..n];

        // ¿Un HELLO de una sesión nueva? (otro valor aleatorio = el cliente se ha reiniciado)
        if let Some(random) = net::peek_hello_random(pkt) {
            if session.as_ref().is_none_or(|s| s.random != random) {
                let keys = net::session_keys(&code_key, &random);
                let mut rx = Crypto::new(&keys.c2h, Dir::HostToClient);
                let hello: Option<Hello> = match rx.open(pkt) {
                    Some((kind::HELLO, p)) => serde_json::from_slice(p).ok(),
                    _ => None,
                };
                let Some(hello) = hello else {
                    warn!("HELLO inválido desde {from} (¿código incorrecto?)");
                    continue;
                };
                if let Some(mut old) = session.take() {
                    info!("nueva sesión desde {from}: cierro la anterior");
                    old.stop();
                }
                info!("cliente {from}: {}x{} {} fps {} kbps {:?}", hello.width, hello.height, hello.fps, hello.bitrate_kbps, hello.codecs);
                let tx = Arc::new(Mutex::new(Crypto::new(&keys.h2c, Dir::HostToClient)));
                let shared = Arc::new(Shared {
                    stop: AtomicBool::new(false),
                    idr: AtomicBool::new(false),
                    draw_cursor: AtomicBool::new(true),
                    config: Mutex::new(None),
                });
                let worker = {
                    let (sock, tx, shared, monitor) = (sock.try_clone()?, tx.clone(), shared.clone(), args.monitor);
                    std::thread::Builder::new()
                        .name("captura".into())
                        .spawn(move || stream(sock, from, tx, shared, monitor, hello))?
                };
                session = Some(Session {
                    random,
                    peer: from,
                    rx,
                    tx,
                    shared,
                    inputs: InputReceiver::default(),
                    last_rx: Instant::now(),
                    worker: Some(worker),
                    failed: None,
                });
                continue;
            }
        }

        let Some(s) = &mut session else { continue };
        if from != s.peer {
            continue;
        }
        let Some((k, payload)) = s.rx.open(pkt) else { continue };
        s.last_rx = Instant::now();
        match k {
            kind::INPUT => s.inputs.receive(payload, inject::apply),
            kind::IDR_REQ => s.shared.idr.store(true, Ordering::SeqCst),
            kind::CURSOR if !payload.is_empty() => {
                let on = payload[0] != 0;
                if s.shared.draw_cursor.swap(on, Ordering::SeqCst) != on {
                    info!("modo {}", if on { "juego (cursor en el vídeo)" } else { "escritorio (ratón absoluto)" });
                }
            }
            kind::PING if payload.len() >= 8 => {
                let mut p = payload[..8].to_vec();
                p.extend_from_slice(&win::now_us().to_le_bytes());
                send(&sock, s.peer, &s.tx, kind::PONG, &p);
            }
            kind::HELLO => {
                // Reenvío del cliente: aún no le llegó la configuración (o hubo un error).
                if let Some(msg) = &s.failed {
                    send(&sock, s.peer, &s.tx, kind::ERROR, truncate(msg).as_bytes());
                } else if let Some(cfg) = s.shared.config.lock().unwrap().clone() {
                    send(&sock, s.peer, &s.tx, kind::CONFIG, &serde_json::to_vec(&cfg)?);
                }
            }
            kind::BYE => {
                info!("el cliente cerró la sesión");
                s.stop();
                session = None;
            }
            _ => {}
        }
    }
}

fn send(sock: &UdpSocket, to: SocketAddr, tx: &Mutex<Crypto>, k: u8, payload: &[u8]) {
    let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
    tx.lock().unwrap().seal(k, payload, &mut out);
    let _ = sock.send_to(&out, to);
}

/// Cabe en un datagrama.
fn truncate(msg: &str) -> String {
    let mut m = msg.to_string();
    while m.len() > 900 {
        m.pop();
    }
    m
}

fn make_socket(port: u16) -> Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    let _ = s.set_send_buffer_size(4 << 20);
    let _ = s.set_recv_buffer_size(1 << 20);
    s.bind(&SocketAddr::from(([0, 0, 0, 0], port)).into())
        .with_context(|| format!("no se pudo abrir el puerto UDP {port} (¿otro Puente abierto?)"))?;
    Ok(s.into())
}

/// IP local con la que se sale a la red (no envía nada; solo consulta la tabla de rutas).
pub fn local_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

/// Hilo de captura → conversión → codificación → envío.
fn stream(
    sock: UdpSocket,
    peer: SocketAddr,
    tx: Arc<Mutex<Crypto>>,
    shared: Arc<Shared>,
    monitor: usize,
    hello: Hello,
) -> Result<()> {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    let mon = capture::monitors()?.into_iter().nth(monitor).context("monitor desaparecido")?;
    let (device, ctx) = win::create_device(Some(&mon.adapter))?;
    win::raise_gpu_priority(&device);
    let hw = HwDevice::new(&device)?;
    let mut cap = Capture::new(&device, &ctx, &mon.output)?;
    let mut painter = match CursorPainter::new(&device, &ctx) {
        Ok(p) => Some(p),
        Err(e) => {
            warn!("no se podrá dibujar el cursor: {e:#}");
            None
        }
    };

    let fps = hello.fps.clamp(10, 240);
    let kbps = hello.bitrate_kbps.clamp(500, 150_000);
    let out = (hello.width.clamp(320, 7680) & !1, hello.height.clamp(240, 4320) & !1);
    let mut enc = None;
    for codec in hello.codecs.iter().map(String::as_str).chain(["h264"]) {
        match Encoder::open(&hw, codec, out, fps, kbps) {
            Ok(e) => {
                enc = Some(e);
                break;
            }
            Err(e) => warn!("{e:#}"),
        }
    }
    let mut enc = enc.context("no se pudo abrir ningún codificador")?;
    let cfg = Config {
        codec: enc.codec.clone(),
        encoder: enc.name.clone(),
        width: out.0,
        height: out.1,
        fps,
        bitrate_kbps: kbps,
    };
    *shared.config.lock().unwrap() = Some(cfg.clone());
    send(&sock, peer, &tx, kind::CONFIG, &serde_json::to_vec(&cfg)?);

    let mut vp: Option<VideoProc> = None;
    let mut in_views = HashMap::new();
    let mut out_views = HashMap::new();
    // Cada frame nuevo se codifica EN CUANTO llega (sin esperar a un "tick"), con un único límite:
    // no superar los FPS pedidos. Margen del 10 % para no descartar frames por variaciones mínimas.
    let min_gap = 1_000_000 / fps as u64 * 9 / 10;
    let mut last_encode = 0u64;
    let mut captured_at = win::now_us(); // momento real de captura (para medir la latencia total)
    let mut dirty = true;
    let mut first = true;
    let mut frame_id: u32 = 0;
    let mut pkt = Vec::with_capacity(net::MAX_DATAGRAM);
    let mut stats_t = Instant::now();
    let (mut n_frames, mut n_bytes, mut enc_us_sum) = (0u64, 0u64, 0u64);

    while !shared.stop.load(Ordering::Relaxed) {
        let since = win::now_us().saturating_sub(last_encode);
        let idr_pending = shared.idr.load(Ordering::Relaxed) || first;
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
        let idr = shared.idr.swap(false, Ordering::SeqCst) || first;
        let Some(src_tex) = cap.texture.clone() else { continue };

        // (Re)crear el conversor si cambió la resolución capturada.
        if vp.as_ref().is_none_or(|v| v.in_size != cap.size) {
            vp = Some(VideoProc::new(
                &device,
                &ctx,
                cap.size,
                out,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
            )?);
            in_views.clear();
            out_views.clear();
            *inject::ABS_MAP.lock().unwrap() =
                Some(inject::AbsMap { desktop: mon.desktop, out, picture: letterbox(cap.size, out) });
        }
        let v = vp.as_ref().unwrap();

        // Cursor del host encima de la imagen (solo en modo juego).
        let src_tex = match painter.as_mut() {
            Some(p) if shared.draw_cursor.load(Ordering::Relaxed) => p.compose(&src_tex, cap.size, &cap.cursor)?,
            _ => src_tex,
        };
        let in_key = windows::core::Interface::as_raw(&src_tex) as usize;
        if !in_views.contains_key(&in_key) {
            in_views.insert(in_key, v.input_view(&src_tex, 0)?);
        }

        let t0 = win::now_us();
        last_encode = t0;
        let surface = enc.surface()?;
        let key = (windows::core::Interface::as_raw(&surface.texture) as usize, surface.slice);
        let ov = match out_views.get(&key) {
            Some(o) => o,
            None => {
                let o = v.output_view(&surface.texture, surface.slice)?;
                out_views.entry(key).or_insert(o)
            }
        };
        let src = RECT { left: 0, top: 0, right: cap.size.0 as i32, bottom: cap.size.1 as i32 };
        v.blt(&in_views[&in_key], ov, src, letterbox(cap.size, out))?;
        let packets = enc.encode(surface, idr)?;
        let enc_us = (win::now_us() - t0) as u32;
        let capture_us = if dirty { captured_at } else { t0 };
        dirty = false;
        first = false;

        let mut txg = tx.lock().unwrap();
        for p in packets {
            frame_id = frame_id.wrapping_add(1);
            for frag in net::fragment(frame_id, p.key, capture_us, enc_us, &p.data) {
                txg.seal(kind::VIDEO, &frag, &mut pkt);
                let _ = sock.send_to(&pkt, peer);
            }
            n_bytes += p.data.len() as u64;
        }
        drop(txg);
        n_frames += 1;
        enc_us_sum += enc_us as u64;
        if stats_t.elapsed() >= Duration::from_secs(5) {
            let secs = stats_t.elapsed().as_secs_f64();
            info!(
                "{:.0} fps · {:.1} Mbps · codificación {:.1} ms",
                n_frames as f64 / secs,
                n_bytes as f64 * 8.0 / secs / 1e6,
                enc_us_sum as f64 / n_frames.max(1) as f64 / 1000.0
            );
            stats_t = Instant::now();
            (n_frames, n_bytes, enc_us_sum) = (0, 0, 0);
        }
    }
    Ok(())
}
