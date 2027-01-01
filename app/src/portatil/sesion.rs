//! Bucle de red del cliente portátil: vídeo, sonido, teclado y ratón, mandos y micrófono. Todo lo
//! demás (biblioteca, sala, chat, perfil, archivos, calidad…) es común con el de Windows y está en
//! `net_cliente.rs`.

use super::{INPUT_Q, STATE, video};
use crate::library::{Cmd, GameStatus, Shared};
use crate::net_cliente::{Cuenta, Local, Salida, Sesion, Voz};
use crate::net::{self, Config, Crypto, Hello, InputSender, Reassembled, Reassembler, kind};
use anyhow::Result;
use std::{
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

/// Lo que el portátil pone en la sesión común.
struct Portatil {
    rumble_tx: mpsc::Sender<[u8; 3]>,
    clip: super::portapapeles::Clip,
    clip_at: Instant,
    /// Último paquete del PC2 (al empezar, 10 s más: la primera respuesta puede tardar 20).
    last_rx: Instant,
    host_error: Option<String>,
    quit: bool,
}

impl Local for Portatil {
    fn voice_player(&mut self) -> Voz {
        let p = super::audio::Player::spawn();
        Box::new(move |v| p.push(v))
    }
    fn rumble(&mut self, r: [u8; 3]) {
        let _ = self.rumble_tx.send(r);
    }
    fn clip_poll(&mut self, now: Instant) -> Option<String> {
        if now - self.clip_at < Duration::from_millis(500) {
            return None;
        }
        self.clip_at = now;
        self.clip.changed()
    }
    fn clip_set(&mut self, text: String) {
        self.clip.set(&text);
    }
    fn host_error(&self) -> Option<String> {
        self.host_error.clone()
    }
    fn set_host_error(&mut self, msg: String) {
        STATE.lock().unwrap().error = Some(msg.clone());
        self.host_error = Some(msg);
    }
    fn silence(&self) -> Duration {
        Instant::now().saturating_duration_since(self.last_rx)
    }
    fn quit(&mut self) {
        self.quit = true;
    }
    fn show_video(&mut self, want: bool) {
        super::VIDEO_WANTED.store(want, Ordering::SeqCst);
    }
    fn take_fix_image(&mut self) -> bool {
        super::FIX_IMAGE.swap(false, Ordering::SeqCst)
    }
    fn on_battery(&self) -> bool {
        super::on_battery()
    }
    fn on_room(&mut self, v: &crate::room::RoomView) {
        super::ROOM.lock().unwrap().replace(v.clone());
    }
    fn on_status(&mut self, st: &GameStatus) {
        *super::CURRENT_GAME.lock().unwrap() = if st.state == "jugando" { st.name.clone() } else { String::new() };
    }
}

pub fn run(c: Ctx) -> Result<()> {
    let Ctx { sock, tx, mut rx, random, hello, peer_key, cmds, shared, running } = c;
    let tx = Arc::new(Mutex::new(tx));
    let mut out = Salida::new(sock.clone(), tx.clone());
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
    let player = super::audio::Player::spawn();
    // Decodificación en su propio hilo: la red nunca espera al vídeo.
    let (vtx, vrx) = mpsc::sync_channel::<VideoMsg>(64);
    let vrun = running.clone();
    std::thread::Builder::new().name("video".into()).spawn(move || video_loop(vrx, vrun))?;

    let covers = crate::store::Store::open().ok().map(|s| s.dir().to_path_buf());
    let mut session = Sesion::new(&hello, peer_key, shared, cmds, covers);
    let mut me = Portatil { rumble_tx, clip: super::portapapeles::Clip::new(), clip_at: Instant::now(), last_rx: Instant::now() + Duration::from_secs(10), host_error: None, quit: false };
    let mut sender = InputSender::default();
    let mut last_input = Instant::now();
    let hello_json = serde_json::to_vec(&hello)?;
    let mut buf = vec![0u8; 2048];
    let mut configured: Option<Config> = None;
    let mut reasm = Reassembler::default();
    let mut last_hello = Instant::now() - Duration::from_secs(1);
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    // Pérdidas de vídeo: recuperar sin imagen completa si el PC2 sabe; si no, pedir una.
    let mut recovery = net::Recovery::default();
    let mut last_mode = Instant::now() - Duration::from_secs(2);
    let mut sent_mode: Option<(bool, bool)> = None;
    let mut count = Cuenta::default();
    let mut max_seq = 0u64;

    while running.load(Ordering::Relaxed) {
        let now = Instant::now();
        if configured.is_none() && now - last_hello > Duration::from_millis(300) {
            out.hello(&random, &hello_json);
            last_hello = now;
        }
        if now - last_ping > Duration::from_millis(500) {
            out.send(kind::PING, &net::mono_us().to_le_bytes());
            last_ping = now;
        }
        if configured.is_some() {
            out.ask_recovery(&mut recovery, &mut reasm);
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
        if configured.is_some()
            && let Some(fb) = count.report(reasm.frames_lost)
        {
            out.send(kind::FEEDBACK, &fb.encode());
        }
        if let Some(loss) = count.second() {
            STATE.lock().unwrap().loss_permille = loss;
        }
        // Modo del ratón (juego = cursor dibujado en el vídeo) y qué ver (solo el juego / escritorio).
        let show_video = session.shared.as_ref().is_some_and(|s| s.lock().unwrap().show_video);
        let desktop = super::DESKTOP.load(Ordering::Relaxed);
        if configured.is_some() && (sent_mode != Some((desktop, show_video)) || now - last_mode > Duration::from_secs(1)) {
            out.send(kind::CURSOR, &[!desktop as u8]);
            out.send(kind::VIEW, &[net::VIEW_DEFAULT, 0, 1, show_video as u8]);
            sent_mode = Some((desktop, show_video));
            last_mode = now;
        }
        session.chores(&mut out, &mut me);
        if me.quit {
            break;
        }

        let n = match sock.recv(&mut buf, Duration::from_millis(2))? {
            Some((n, _)) => n,
            None => continue,
        };
        let Some((k, payload)) = rx.open(&mut buf[..n]) else { continue };
        // Pérdidas: huecos en la secuencia del PC2 (cada paquete lleva la suya).
        count.seq(&mut max_seq, rx.last_seq);
        count.got(n);
        me.last_rx = Instant::now();
        match k {
            kind::CONFIG => {
                let cfg: Config = serde_json::from_slice(payload)?;
                if cfg.version != net::PROTO_VERSION {
                    if me.host_error.is_none() {
                        error!("{} (PC2 v{}, este PC v{})", net::VERSION_MISMATCH, cfg.version, net::PROTO_VERSION);
                        me.set_host_error(net::VERSION_MISMATCH.into());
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
                    reasm.rfi = cfg.rfi;
                    crate::clip::configure(&cfg.codec, (cfg.width, cfg.height));
                    configured = Some(cfg);
                }
            }
            kind::VIDEO if configured.is_some() => match {
                count.delay.on_video(net::mono_us(), payload);
                reasm.push(payload)
            } {
                Reassembled::Frame => {
                    while let Some(f) = reasm.ready.pop_front() {
                        if crate::clip::push_video(f.key, &f.data) {
                            out.send(kind::IDR_REQ, &[]);
                        }
                        // (el decodificador va muy atrasado y se salta una: lo siguiente se apoyaría en
                        // ella y el PC2 cree que la tengo; se empieza de cero con una imagen completa)
                        if let Err(mpsc::TrySendError::Full(_)) = vtx.try_send(VideoMsg::Frame(f.data)) {
                            reasm.restart();
                        }
                    }
                }
                Reassembled::Loss => {
                    STATE.lock().unwrap().frames_lost = reasm.frames_lost;
                    out.ask_recovery(&mut recovery, &mut reasm);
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
            _ => {
                session.on_packet(k, payload, &mut me);
                if k == kind::BYE {
                    configured = None;
                    if session.shared.is_none() {
                        break;
                    }
                }
            }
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
