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
                    let json = serde_json::json!({ "pc": crate::account::my_label(), "game": "", "players": 0, "join": serde_json::to_string(&join)?, "hw": { "gpu": "Microsoft Basic Render Driver", "cpu": "Xeon de prueba 8370C", "res": format!("{w}×{h}") } }).to_string();
                    crate::account::publish_status(&json);
                    let pcs: Vec<String> = info.devices.iter().map(|d| format!("{}{}", d.label, if d.online { "" } else { " (apagado)" })).collect();
                    println!("cuenta «{cuenta}»: equipos {pcs:?}");
                    publicado = Instant::now();
                }
            }
        }
    }
}

/// Juegos de la biblioteca de prueba.
fn biblioteca_prueba() -> Vec<crate::library::Game> {
    ["Juego de prueba A", "Juego de prueba B", "Juego de prueba C", "Carreras de prueba"]
        .iter()
        .enumerate()
        .map(|(i, n)| crate::library::Game { id: format!("prueba{i}"), name: n.to_string(), source: if i % 2 == 0 { "Steam".into() } else { "Epic".into() }, played: 3600 * (10 - i as u64), ..Default::default() })
        .collect()
}

/// Paquetes de un Ogg (Opus): las páginas juntan segmentos; un segmento < 255 cierra el paquete.
fn ogg_packets(d: &[u8]) -> Vec<Vec<u8>> {
    let (mut out, mut cur, mut i) = (Vec::new(), Vec::new(), 0usize);
    while i + 27 <= d.len() && &d[i..i + 4] == b"OggS" {
        let n = d[i + 26] as usize;
        let segs = &d[i + 27..i + 27 + n];
        let mut p = i + 27 + n;
        for &s in segs {
            cur.extend_from_slice(&d[p..p + s as usize]);
            p += s as usize;
            if s < 255 {
                out.push(std::mem::take(&mut cur));
            }
        }
        i = p;
    }
    out
}

/// La sala de PUENTE_SALA: tú (admin, J2), Ana (J1) y un espectador.
fn sala_prueba() -> crate::room::RoomView {
    use crate::room::{MemberView, RoomView};
    let m = |id, user: &str, slot, admin, spectator| MemberView { id, user: user.into(), admin, spectator, slot, pcs: 1, ..Default::default() };
    RoomView { you: 2, members: vec![m(1, "ANA", 1, false, false), m(2, "JUGADOR", 2, true, false), m(4, "KAI", 0, false, true)], max: 4, max_spectators: 4, status: "menu".into(), orders: true, ..Default::default() }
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
    let cfg = Config { codec: "h264".into(), encoder: "prueba".into(), width: w, height: h, fps, bitrate_kbps: hello.bitrate_kbps, version: net::PROTO_VERSION, rfi: false, skel_kbps: 0 };
    let cfg_json = serde_json::to_vec(&cfg)?;
    // sonido de prueba (PUENTE_AUDIO = Ogg Opus de 10 ms por paquete), en bucle
    let audio: Vec<Vec<u8>> = std::env::var("PUENTE_AUDIO").ok().and_then(|p| std::fs::read(p).ok()).map(|d| ogg_packets(&d).into_iter().skip(2).collect()).unwrap_or_default();
    if !audio.is_empty() {
        println!("sonido: {} paquetes Opus", audio.len());
    }
    let (mut a_i, mut a_seq, mut a_prev, mut a_next, mut a_buf) = (0usize, 0u32, Vec::new(), Instant::now(), Vec::new());
    let (mut mic_n, mut voz_n) = (0u32, 0u32);
    let mut lib_sent = Instant::now() - Duration::from_secs(5);
    let mut status_json = serde_json::to_vec(&crate::library::GameStatus::default())?;
    let mut last_req = 0u32;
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
    // PUENTE_SALA=1: una sala de prueba que confirma las órdenes (kind::ORDER). PUENTE_PIERDE_ORDENES=N:
    // se pierde el N % de las órdenes y de sus confirmaciones, para ver que se repiten hasta llegar.
    let mut sala = std::env::var_os("PUENTE_SALA").is_some().then(sala_prueba);
    let pierde: u64 = std::env::var("PUENTE_PIERDE_ORDENES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut azar = 0x9E37_79B9_7F4A_7C15u64;
    let mut perdido = move || {
        azar ^= azar << 13;
        azar ^= azar >> 7;
        azar ^= azar << 17;
        azar % 100 < pierde
    };
    let mut ordenes = crate::ordenes::Receiver::default();
    let mut chat: Vec<Vec<u8>> = Vec::new();
    let mut last_room = Instant::now() - Duration::from_secs(5);
    loop {
        if let Some(r) = &sala
            && last_room.elapsed() > Duration::from_millis(500)
        {
            send(&mut tx, kind::ROOM, &serde_json::to_vec(r)?, &mut out);
            for m in chat.iter().rev().take(10) {
                send(&mut tx, kind::CHAT, m, &mut out);
            }
            last_room = Instant::now();
        }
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
        while !audio.is_empty() && Instant::now() >= a_next {
            let p = &audio[a_i];
            crate::audio::packetize(a_seq, p, &a_prev, &mut a_buf);
            send(&mut tx, kind::AUDIO, &a_buf, &mut out);
            a_prev = p.clone();
            a_seq = a_seq.wrapping_add(1);
            a_i = (a_i + 1) % audio.len();
            a_next += Duration::from_millis(10);
            if Instant::now() > a_next + Duration::from_millis(100) {
                a_next = Instant::now();
            }
        }
        if t_stats.elapsed() > Duration::from_secs(5) {
            if mic_n + voz_n > 0 {
                println!("micrófono: {mic_n} paquetes al juego, {voz_n} a la voz (5 s)");
                (mic_n, voz_n) = (0, 0);
            }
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
        // órdenes de la sala y chat: repetidas hasta confirmarse (ORDER) o sueltas (como siempre)
        let mut orden: Option<(u8, Vec<u8>)> = None;
        if k == kind::ORDER {
            if perdido() {
                println!("orden: perdida a propósito");
                continue;
            }
            if let Some((ack, nueva)) = ordenes.take(payload) {
                if perdido() {
                    println!("orden: confirmación perdida a propósito");
                } else {
                    send(&mut tx, kind::ORDER_ACK, &ack, &mut out);
                }
                match nueva {
                    Some((k, d)) => orden = Some((k, d.to_vec())),
                    None => println!("orden {}: repetida, no se hace otra vez", u32::from_le_bytes(ack)),
                }
            }
        } else if matches!(k, kind::ROOM_CMD | kind::CHAT) {
            println!("orden SIN confirmar (tipo {k})");
            orden = Some((k, payload.to_vec()));
        }
        if let (Some((k, d)), Some(r)) = (orden, sala.as_mut()) {
            println!("orden hecha: {} {}", if k == kind::CHAT { "chat" } else { "sala" }, String::from_utf8_lossy(&d));
            if k == kind::CHAT {
                chat.push(serde_json::to_vec(&serde_json::json!({ "seq": chat.len() + 1, "from": "JUGADOR", "text": String::from_utf8_lossy(&d) }))?);
            } else {
                match serde_json::from_slice(&d) {
                    Ok(crate::room::RoomCmd::Close { closed }) => r.closed = closed,
                    Ok(crate::room::RoomCmd::LockPads { on }) => r.pads_locked = on,
                    _ => {}
                }
            }
            last_room = Instant::now() - Duration::from_secs(5);
        }
        match k {
            kind::PING if payload.len() >= 8 => {
                let mut p = payload[..8].to_vec();
                p.extend_from_slice(&net::mono_us().to_le_bytes());
                send(&mut tx, kind::PONG, &p, &mut out);
            }
            kind::IDR_REQ => want_idr = true,
            kind::MIC => mic_n += 1,
            kind::VOICE => voz_n += 1,
            // biblioteca de prueba (para la pantalla Biblioteca de la Vita)
            kind::LIBRARY_REQ if lib_sent.elapsed() > Duration::from_millis(500) => {
                for p in crate::library::split(&biblioteca_prueba(), 1) {
                    send(&mut tx, kind::LIBRARY, &p, &mut out);
                }
                lib_sent = Instant::now();
            }
            kind::GAME if payload.len() >= 5 => {
                let req = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                let id = String::from_utf8_lossy(&payload[5..]).into_owned();
                if req != last_req {
                    println!("orden de juego: acción {} «{id}»", payload[4]);
                    last_req = req;
                }
                let name = biblioteca_prueba().into_iter().find(|g| g.id == id).map(|g| g.name).unwrap_or_default();
                let st = crate::library::GameStatus { state: if payload[4] == crate::library::action::LAUNCH { "jugando".into() } else { "cerrado".into() }, name, ..Default::default() };
                status_json = serde_json::to_vec(&st)?;
                let mut p = req.to_le_bytes().to_vec();
                p.extend_from_slice(&status_json);
                send(&mut tx, kind::GAME_STATUS, &p, &mut out);
            }
            kind::PAD => {
                if let Some(p) = PadState::decode(payload) {
                    if pad_prev.is_none_or(|q| q.buttons != p.buttons || q.lt != p.lt || q.rt != p.rt || [q.lx, q.ly, q.rx, q.ry].map(|v| v / 8192) != [p.lx, p.ly, p.rx, p.ry].map(|v| v / 8192)) {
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
