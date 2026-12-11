//! PC de pruebas para la Vita (Linux, sin pantalla): entra en una cuenta de pruebas del
//! servidor real, acepta solo las peticiones de vincular de esa cuenta y, cuando un equipo de la
//! cuenta se conecta, le emite en bucle un vídeo H.264 de un archivo (con el protocolo de
//! siempre: CONFIG, VIDEO con FEC, PONG). Registra los botones del mando que llegan.
//!
//! `puente-vita anfitrion <carpeta> <cuenta> <contraseña> <video.h264> [fps]`
//! El vídeo: Annex B con AUD (p. ej. `ffmpeg -f lavfi -i testsrc2=size=960x544:rate=30 -c:v
//! libx264 -profile:v main -tune zerolatency -g 30 -bf 0 -x264-params aud=1:repeat-headers=1`).

use crate::connect::Connected;
use crate::net::{self, Config, Crypto, Dir, Hello, PadState, kind};
use anyhow::{Context, Result, bail};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn run(args: &[String]) -> Result<()> {
    let [dir, cuenta, pw, video, rest @ ..] = args else { bail!("uso: anfitrion <carpeta> <cuenta> <contraseña> <video.h264> [fps]") };
    let fps: u32 = rest.first().and_then(|s| s.parse().ok()).unwrap_or(30);
    let data = std::fs::read(video).with_context(|| format!("leer {video}"))?;
    // unidades de acceso: cada una empieza con su AUD (00 00 00 01 09)
    let mut cuts: Vec<usize> = data.windows(5).enumerate().filter(|(_, w)| *w == [0, 0, 0, 1, 9]).map(|(i, _)| i).collect();
    cuts.push(data.len());
    let aus: Vec<(bool, Vec<u8>)> = cuts.windows(2).map(|w| {
        let au = data[w[0]..w[1]].to_vec();
        let key = au.windows(4).any(|x| x[..3] == [0, 0, 1] && x[3] & 0x1F == 5);
        (key, au)
    }).collect();
    if aus.is_empty() || !aus.iter().any(|a| a.0) {
        bail!("el vídeo no tiene AUD (00 00 00 01 09) o no tiene imágenes clave");
    }
    let (w, h) = crate::video::sps_size(&data).unwrap_or((960, 544));
    println!("vídeo: {} fotogramas ({} clave), {w}x{h}, {fps} fps", aus.len(), aus.iter().filter(|a| a.0).count());
    let aus = Arc::new(aus);
    // SAFETY: al arrancar, antes de abrir ningún hilo.
    unsafe {
        std::env::set_var("PUENTE_DIR", dir);
        std::env::set_var("HOSTNAME", "PC-PRUEBA-VITA");
    }
    let store = crate::store::Store::open()?;
    let identity = store.identity()?;
    let ident2 = crate::store::Store::open()?.identity()?;
    println!("este PC: {}", identity.host_id()?);
    let ctx = Arc::new(crate::connect::HostCtx {
        store,
        identity,
        server: crate::connect::ServerInfo::default(),
        guard: Mutex::new(Default::default()),
        pairing: Mutex::new(None),
        approver: Box::new(|_: &str, _: &str| false),
        on_connected: Box::new(move |c: Connected| {
            let aus = aus.clone();
            std::thread::spawn(move || {
                let peer = c.peer_name.clone();
                println!("conectado: «{peer}»");
                if let Err(e) = servir(c, &aus, fps, (w, h)) {
                    println!("sesión con «{peer}»: {e:#}");
                }
                println!("sesión con «{peer}» terminada");
            });
        }),
        can_connect: Box::new(|_: &str| None),
        should_serve: Box::new(|| true),
        force_relay: false,
    });
    std::thread::spawn(move || crate::connect::run_host(ctx));

    let mut registrado = false;
    let mut publicado = Instant::now() - Duration::from_secs(60);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some(info) = crate::account::info() else { continue };
        match &info.name {
            None if !registrado => {
                println!("creando la cuenta de pruebas «{cuenta}»…");
                crate::account::send(puente_proto::AccReq::Register { name: cuenta.clone(), label: "PC-PRUEBA-VITA".into(), password: pw.clone() });
                registrado = true;
            }
            None => {
                if let Some((m, _)) = crate::account::message() {
                    println!("servidor: {m}");
                }
            }
            Some(n) if n != cuenta => bail!("este PC ya es de la cuenta «{n}», no de «{cuenta}»"),
            Some(_) => {
                // aceptar los equipos que piden vincularse a la cuenta de pruebas (la Vita)
                for d in &info.link_requests {
                    println!("aceptando la petición de vincular de «{}» ({})", d.label, d.id);
                    crate::account::send(puente_proto::AccReq::LinkAnswer { device: d.id.clone(), ok: true });
                }
                if publicado.elapsed() > Duration::from_secs(20) {
                    let join = crate::account::JoinInfo::new(&ident2, &crate::account::my_label(), "")?;
                    let json = serde_json::json!({ "pc": crate::account::my_label(), "game": "", "players": 0, "join": serde_json::to_string(&join)?, "hw": { "gpu": "PRUEBA", "cpu": "LINUX", "res": format!("{w}×{h}") } }).to_string();
                    crate::account::publish_status(&json);
                    let pcs: Vec<String> = info.devices.iter().map(|d| format!("{}{}", d.label, if d.online { "" } else { " (apagado)" })).collect();
                    println!("cuenta «{cuenta}»: equipos {pcs:?}");
                    publicado = Instant::now();
                }
            }
        }
    }
}

fn servir(c: Connected, aus: &[(bool, Vec<u8>)], fps: u32, (w, h): (u32, u32)) -> Result<()> {
    let t = c.transport.clone();
    let mut buf = vec![0u8; 2048];
    let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
    // esperar el HELLO (con él se sacan las claves de la sesión)
    let mut pending = c.first_packet.clone().map(|(p, _)| p);
    let deadline = Instant::now() + Duration::from_secs(15);
    let (hello, mut rx, mut tx) = loop {
        if Instant::now() > deadline {
            bail!("no llegó el HELLO");
        }
        let pkt: Vec<u8> = match pending.take() {
            Some(p) => p,
            None => match t.recv(&mut buf, Duration::from_millis(100))? {
                Some((n, path)) => {
                    t.set_path(path);
                    buf[..n].to_vec()
                }
                None => continue,
            },
        };
        let Some(random) = net::peek_hello_random(&pkt) else { continue };
        let keys = net::session_keys(&c.stream_secret, &random);
        let mut rx = Crypto::new(&keys.c2h, Dir::HostToClient);
        let mut p = pkt.clone();
        if let Some((kind::HELLO, payload)) = rx.open(&mut p) {
            let hello: Hello = serde_json::from_slice(payload)?;
            break (hello, rx, Crypto::new(&keys.h2c, Dir::HostToClient));
        }
    };
    println!("HELLO: pide {}x{} {} fps {} kbps {:?} (compilación {})", hello.width, hello.height, hello.fps, hello.bitrate_kbps, hello.codecs, hello.build);
    if !hello.codecs.iter().any(|c| c == "h264") {
        bail!("el cliente no acepta H.264");
    }
    let cfg = Config { codec: "h264".into(), encoder: "prueba".into(), width: w, height: h, fps, bitrate_kbps: hello.bitrate_kbps, version: net::PROTO_VERSION };
    let cfg_json = serde_json::to_vec(&cfg)?;
    let mut send = |tx: &mut Crypto, k: u8, p: &[u8], out: &mut Vec<u8>| {
        tx.seal(k, p, out);
        t.send(out);
    };
    let frame_dt = Duration::from_secs_f64(1.0 / fps as f64);
    let mut next = Instant::now();
    let mut i = 0usize;
    let mut frame_id = 0u32;
    let mut last_cfg = Instant::now() - Duration::from_secs(1);
    let mut last_rx = Instant::now();
    let mut pad_prev: Option<PadState> = None;
    let mut want_idr = true;
    let (mut n_frames, mut t_stats) = (0u32, Instant::now());
    loop {
        if last_cfg.elapsed() > Duration::from_millis(500) {
            send(&mut tx, kind::CONFIG, &cfg_json, &mut out);
            last_cfg = Instant::now();
        }
        if Instant::now() >= next {
            // tras pedir imagen clave, saltar a la siguiente del archivo
            if want_idr {
                while !aus[i].0 {
                    i = (i + 1) % aus.len();
                }
                want_idr = false;
            }
            let (key, au) = &aus[i];
            frame_id = frame_id.wrapping_add(1);
            for f in net::fragment(frame_id, *key, net::mono_us(), 1000, au, 10) {
                send(&mut tx, kind::VIDEO, &f, &mut out);
            }
            i = (i + 1) % aus.len();
            n_frames += 1;
            next += frame_dt;
            if Instant::now() > next + frame_dt * 4 {
                next = Instant::now();
            }
        }
        if t_stats.elapsed() > Duration::from_secs(5) {
            println!("enviados {n_frames} fotogramas en 5 s");
            n_frames = 0;
            t_stats = Instant::now();
        }
        if last_rx.elapsed() > Duration::from_secs(10) {
            bail!("sin noticias del cliente en 10 s");
        }
        let wait = next.saturating_duration_since(Instant::now()).min(Duration::from_millis(5));
        let Some((n, _)) = t.recv(&mut buf, wait)? else { continue };
        let Some((k, payload)) = rx.open(&mut buf[..n]) else { continue };
        last_rx = Instant::now();
        match k {
            kind::PING if payload.len() >= 8 => {
                let mut p = payload[..8].to_vec();
                p.extend_from_slice(&net::mono_us().to_le_bytes());
                send(&mut tx, kind::PONG, &p, &mut out);
            }
            kind::IDR_REQ => want_idr = true,
            kind::PAD => {
                if let Some(p) = PadState::decode(payload) {
                    if pad_prev.is_none_or(|q| q.buttons != p.buttons || q.lt != p.lt || q.rt != p.rt || (q.lx / 8192, q.ly / 8192) != (p.lx / 8192, p.ly / 8192)) {
                        println!("mando: botones {:04x} LT {} RT {} izq ({}, {}) der ({}, {})", p.buttons, p.lt, p.rt, p.lx, p.ly, p.rx, p.ry);
                        pad_prev = Some(p);
                    }
                }
            }
            kind::BYE => {
                println!("el cliente se despide");
                return Ok(());
            }
            _ => {}
        }
    }
}
