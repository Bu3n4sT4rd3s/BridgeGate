//! Lo que tienen en común los dos clientes de red: el de Windows (`client.rs`) y el portátil de Mac y
//! Linux (`portatil/sesion.rs`). Aquí está todo lo de la conexión que no es vídeo: biblioteca y juego,
//! sala, chat, voz, invitaciones, perfil, archivos, portapapeles, controles, calidad y carátulas; y la
//! cuenta de pérdidas que se manda al PC2. Cada cliente pone lo suyo con [`Local`].

use crate::ice::Transport;
use crate::library::{Blob, BlobAssembler, ClipSync, Cmd, GameStatus, LibClient, Shared};
use crate::net::{self, Crypto, kind};
use crate::room::{RoomCmd, RoomView};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tracing::{error, info, warn};

/// El PC al que se está conectado tiene su propia calidad: la general «a mano» no la pisa.
pub static PC_QUALITY_OWN: AtomicBool = AtomicBool::new(false);
/// Vibración elegida en los controles del juego (0 = no … 3 = alta, la de siempre).
static VIBRA: AtomicU8 = AtomicU8::new(3);
/// Se han editado los controles: se mandan al PC2 en cuanto se pueda.
static CONTROLS_DIRTY: AtomicBool = AtomicBool::new(false);

pub fn controls_changed() {
    CONTROLS_DIRTY.store(true, Ordering::SeqCst);
}

/// Envía cifrado al PC2.
pub struct Salida {
    pub sock: Arc<Transport>,
    pub tx: Arc<Mutex<Crypto>>,
    buf: Vec<u8>,
}

impl Salida {
    pub fn new(sock: Arc<Transport>, tx: Arc<Mutex<Crypto>>) -> Self {
        Self { sock, tx, buf: Vec::with_capacity(net::MAX_DATAGRAM) }
    }

    pub fn send(&mut self, k: u8, payload: &[u8]) {
        self.tx.lock().unwrap().seal(k, payload, &mut self.buf);
        self.sock.send(&self.buf);
    }

    /// HELLO: lleva delante, sin cifrar, el valor con el que se sacan las claves.
    pub fn hello(&mut self, random: &[u8; 32], json: &[u8]) {
        self.tx.lock().unwrap().seal_prefixed(kind::HELLO, random, json, &mut self.buf);
        self.sock.send(&self.buf);
    }

    /// Orden que tiene que llegar (chat, sala): numerada si el PC2 sabe; si no, suelta.
    fn order(&mut self, orders: &mut crate::ordenes::Sender, k: u8, payload: &[u8]) {
        if !orders.push(k, payload) {
            self.send(k, payload);
        }
    }

    /// Tras perder vídeo: pide al PC2 recuperar sin keyframe (RFI) o un keyframe, sin saturar.
    /// Devuelve lo que ha pedido.
    pub fn ask_recovery(&mut self, rec: &mut net::Recovery, reasm: &mut net::Reassembler) -> net::Ask {
        let ask = rec.poll(reasm, net::mono_us() / 1000);
        match ask {
            net::Ask::Rfi(first, attempt) => {
                let mut p = first.to_le_bytes().to_vec();
                p.push(attempt);
                self.send(kind::RFI_REQ, &p);
            }
            net::Ask::Idr => self.send(kind::IDR_REQ, &[]),
            net::Ask::Nothing => {}
        }
        ask
    }
}

// ---------------------------------------------------------------- pérdidas e informes de red

/// Lo que llega y lo que falta: el informe para el control de caudal del PC2 (cada 100 ms) y la
/// pérdida de cada segundo.
pub struct Cuenta {
    recv: u32,
    lost: u32,
    bytes: u32,
    burst: u16,
    frames_lost_sent: u64,
    at: Instant,
    sec: (u64, u64, Instant),
    /// Retraso en las colas de la red.
    pub delay: net::QueueDelay,
}

impl Default for Cuenta {
    fn default() -> Self {
        Self { recv: 0, lost: 0, bytes: 0, burst: 0, frames_lost_sent: 0, at: Instant::now(), sec: (0, 0, Instant::now()), delay: Default::default() }
    }
}

impl Cuenta {
    /// Ha llegado el número `seq` (`max`: el mayor visto de esa serie): los huecos son pérdidas.
    pub fn seq(&mut self, max: &mut u64, seq: u64) {
        if seq > *max {
            if *max > 0 {
                let gap = (seq - *max - 1).min(10_000) as u32;
                self.lost += gap;
                self.burst = self.burst.max(gap.min(u16::MAX as u32) as u16);
                self.sec.1 += gap as u64;
            }
            *max = seq;
        } else {
            // (llega tarde, no se había perdido)
            self.lost = self.lost.saturating_sub(1);
            self.sec.1 = self.sec.1.saturating_sub(1);
        }
    }

    /// Un paquete bueno de `n` bytes.
    pub fn got(&mut self, n: usize) {
        self.recv += 1;
        self.sec.0 += 1;
        self.bytes = self.bytes.saturating_add(n as u32);
    }

    /// El informe, si toca (`frames_lost`: imágenes perdidas desde el principio).
    pub fn report(&mut self, frames_lost: u64) -> Option<net::Feedback> {
        if self.at.elapsed() < Duration::from_millis(100) {
            return None;
        }
        let fb = net::Feedback {
            interval_ms: self.at.elapsed().as_millis().min(u16::MAX as u128) as u16,
            received: std::mem::take(&mut self.recv),
            lost: std::mem::take(&mut self.lost),
            bytes: std::mem::take(&mut self.bytes),
            queue_delay_us: self.delay.take_queue_delay_us(),
            frames_lost: (frames_lost - self.frames_lost_sent).min(u16::MAX as u64) as u16,
            burst: std::mem::take(&mut self.burst),
        };
        self.frames_lost_sent = frames_lost;
        self.at = Instant::now();
        Some(fb)
    }

    /// Cada segundo: lo perdido en él (‰).
    pub fn second(&mut self) -> Option<u64> {
        let (recv, lost, t) = self.sec;
        if t.elapsed() < Duration::from_secs(1) {
            return None;
        }
        self.sec = (0, 0, Instant::now());
        let total = recv + lost;
        Some(if total > 0 { lost * 1000 / total } else { 0 })
    }
}

// ---------------------------------------------------------------- carátulas

/// Carátulas de los juegos del PC2: de una en una (cada una son ~100 paquetes), con caché de un día.
pub struct Covers {
    asm: BlobAssembler,
    /// Carpeta de la caché.
    dir: Option<PathBuf>,
    /// (id, desde cuándo, intentos)
    current: Option<(String, Instant, u32)>,
    failed: HashSet<String>,
    /// Pedidas alguna vez: las demás no se guardan.
    asked: HashSet<String>,
}

impl Covers {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self { asm: Default::default(), dir, current: None, failed: Default::default(), asked: Default::default() }
    }

    fn cached(&self, id: &str) -> Option<PathBuf> {
        use sha2::{Digest, Sha256};
        let h = data_encoding::HEXLOWER.encode(&Sha256::digest(id.as_bytes())[..8]);
        // (caratulas3: con el catálogo nuevo se vuelven a pedir)
        Some(self.dir.as_ref()?.join("caratulas3").join(format!("{h}.img")))
    }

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
            // ¿En caché?
            // (caché de un día: si en el PC2 cambian la carátula, se acaba viendo)
            let fresh = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(86_400));
            if let Some(data) = self.cached(&game.id).filter(fresh).and_then(|p| std::fs::read(p).ok()) {
                g.covers.insert(game.id.clone(), Some(data));
                continue;
            }
            self.current = Some((game.id.clone(), now, 1));
            self.asked.insert(game.id.clone());
            return Some(game.id.clone());
        }
        None
    }

    fn done(&mut self, b: Blob, sh: &Shared) {
        let (id, data) = match b {
            Blob::Done(id, d) => (id, Some(d)),
            Blob::Missing(id) => (id, None),
        };
        if !self.asked.contains(&id) {
            return;
        }
        if let (Some(d), Some(p)) = (&data, self.cached(&id)) {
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

// ---------------------------------------------------------------- invitaciones

/// Lo que tarda como mucho el PC2 en contestar con la invitación pedida.
const INVITE_WAIT: Duration = Duration::from_secs(30);

/// A quién he pedido invitar hace poco: solo esas invitaciones se mandan en mi nombre.
#[derive(Default)]
struct Inviting(Vec<(String, Instant)>);

impl Inviting {
    fn note(&mut self, rc: &RoomCmd) {
        if let RoomCmd::Invite { to, .. } = rc {
            self.0.retain(|(_, t)| t.elapsed() < INVITE_WAIT);
            self.0.push((to.to_lowercase(), Instant::now()));
        }
    }

    /// ¿Se manda esta invitación a mi amigo? Solo si la acabo de pedir y es para entrar en el PC al que
    /// estoy conectado.
    fn ok(&self, to: &str, join: &str, peer_key: &str) -> bool {
        let asked = self.0.iter().any(|(n, t)| *n == to.to_lowercase() && t.elapsed() < INVITE_WAIT);
        asked && serde_json::from_str::<crate::account::JoinInfo>(join).is_ok_and(|j| j.noise == peer_key)
    }
}

// ---------------------------------------------------------------- lo propio de cada sistema

/// Reproduce la voz de un jugador.
pub type Voz = Box<dyn FnMut(&[u8])>;

/// Lo que cada cliente pone de su parte. Lo que solo tiene Windows lleva aquí su «no hay».
pub trait Local {
    fn voice_player(&mut self) -> Voz;
    /// Vibración para el mando (ya con la fuerza elegida).
    fn rumble(&mut self, r: [u8; 3]);
    /// Texto copiado en este PC (si hay algo nuevo) y texto que llega del otro.
    fn clip_poll(&mut self, now: Instant) -> Option<String>;
    fn clip_set(&mut self, text: String);
    /// Error que ha contado el PC2.
    fn host_error(&self) -> Option<String>;
    fn set_host_error(&mut self, msg: String);
    /// Cuánto hace que no llega nada del PC2.
    fn silence(&self) -> Duration;
    /// Hay que terminar la sesión (se llama hasta que termina).
    fn quit(&mut self);
    /// ¿Toca enseñar el vídeo? (juego abierto o escritorio pedido)
    fn show_video(&mut self, want: bool);
    /// ¿Hay que pedir una imagen completa?
    fn take_fix_image(&mut self) -> bool;
    fn on_battery(&self) -> bool;
    /// Estado de la sala, mensaje de chat nuevo y estado del juego, recién llegados.
    fn on_room(&mut self, _v: &RoomView) {}
    fn on_chat(&mut self, _from: &str, _text: &str) {}
    fn on_status(&mut self, _st: &GameStatus) {}

    /// Órdenes de sala y mensajes escritos sin pasar por la ventana de Puente (atajos).
    fn take_room_cmds(&mut self) -> Vec<RoomCmd> {
        Vec::new()
    }
    fn take_chat(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn take_desktop_toggle(&mut self) -> bool {
        false
    }
    fn take_close_game(&mut self) -> bool {
        false
    }
    fn take_reconnect(&mut self) -> bool {
        false
    }
    /// Bloquear (o no) los mandos de los demás.
    fn take_lock_pads(&mut self) -> Option<bool> {
        None
    }
    /// Refresco de la pantalla, si se sabe.
    fn screen_hz(&self) -> Option<u32> {
        None
    }
    /// «Bajar la calidad» pedida en esta partida.
    fn low_quality(&self) -> bool {
        false
    }
    /// Calidad automática en uso, para enseñarla (vacío = normal).
    fn quality_line(&mut self, _line: &str) {}
    /// (prueba) ¿Se tira a propósito esta orden?
    fn lose_order(&mut self) -> bool {
        false
    }
}

// ---------------------------------------------------------------- la sesión

/// Lo común de una sesión: su estado y qué hacer con cada mensaje.
pub struct Sesion {
    pub shared: Option<Shared>,
    cmds: Option<mpsc::Receiver<Cmd>>,
    peer_key: String,
    /// Calidad con la que se empezó (fps, kbps).
    start: (u32, u32),
    lib: LibClient,
    orders: crate::ordenes::Sender,
    /// Voz de los demás jugadores: un reproductor por cada uno.
    voices: HashMap<u32, Voz>,
    /// Perfil (nombre + foto): se envía al empezar y otra vez a los 3 s por si se pierde algo.
    profile_sent: (u8, Instant),
    controls_sent: (String, Instant),
    /// Calidad automática (juego y batería): última pedida al PC2 y cuándo.
    quality_sent: (crate::calidad::Want, Instant),
    quality_check: Instant,
    profile_asm: BlobAssembler,
    /// Estado de la sala troceado cuando no cabe en un paquete (4+ jugadores).
    room_asm: BlobAssembler,
    clip: ClipSync,
    files: crate::archivos::Envios,
    covers: Covers,
    inviting: Inviting,
    error_lines: u32,
    at: Instant,
}

/// Voces a la vez, como mucho.
const MAX_VOICES: usize = 16;

impl Sesion {
    pub fn new(hello: &net::Hello, peer_key: String, shared: Option<Shared>, cmds: Option<mpsc::Receiver<Cmd>>, covers: Option<PathBuf>) -> Self {
        let now = Instant::now();
        let start = (hello.fps, hello.bitrate_kbps);
        Self {
            shared,
            cmds,
            peer_key,
            start,
            lib: Default::default(),
            orders: Default::default(),
            voices: HashMap::new(),
            profile_sent: (0, now),
            controls_sent: (String::new(), now),
            quality_sent: (crate::calidad::Want { fps: start.0, kbps: start.1, height: 0 }, now),
            quality_check: now,
            profile_asm: Default::default(),
            room_asm: Default::default(),
            clip: Default::default(),
            files: Default::default(),
            covers: Covers::new(covers),
            inviting: Default::default(),
            error_lines: 0,
            at: now,
        }
    }

    fn clipboard_on(&self) -> bool {
        self.shared.as_ref().is_some_and(|sh| sh.lock().unwrap().clipboard)
    }

    /// El juego abierto (o abriéndose) en el PC2; vacío si no hay.
    fn game(&self) -> String {
        if matches!(self.lib.status.state.as_str(), "abriendo" | "jugando") { self.lib.status.name.clone() } else { String::new() }
    }

    fn room_cmd(&mut self, out: &mut Salida, rc: &RoomCmd) {
        self.inviting.note(rc);
        out.order(&mut self.orders, kind::ROOM_CMD, &serde_json::to_vec(rc).unwrap_or_default());
    }

    /// Biblioteca, órdenes de juego, perfil y «desconectar»: aunque el vídeo no haya arrancado (p. ej. si
    /// el PC2 no puede capturar), para poder elegir juego o salir.
    /// Llamar en cada vuelta: se hace cada 2 ms, como cuando no llega nada (no con cada paquete).
    pub fn chores(&mut self, out: &mut Salida, me: &mut impl Local) {
        if self.at.elapsed() < Duration::from_millis(2) {
            return;
        }
        let now = Instant::now();
        self.at = now;
        if self.profile_sent.0 < 2 && now - self.profile_sent.1 > Duration::from_secs(if self.profile_sent.0 == 0 { 1 } else { 3 }) {
            for p in crate::profile::my_profile_packets() {
                out.send(kind::PROFILE, &p);
            }
            self.profile_sent = (self.profile_sent.0 + 1, now);
        }
        if self.lib.wants_library(now) {
            out.send(kind::LIBRARY_REQ, &[]);
        }
        for rc in me.take_room_cmds() {
            self.room_cmd(out, &rc);
        }
        if me.take_fix_image() {
            out.send(kind::IDR_REQ, &[]);
        }
        if me.take_desktop_toggle()
            && let Some(sh) = &self.shared
        {
            let mut g = sh.lock().unwrap();
            g.show_video = !g.show_video;
        }
        for t in me.take_chat() {
            out.order(&mut self.orders, kind::CHAT, t.as_bytes());
        }
        while let Some(c) = self.cmds.as_ref().and_then(|c| c.try_recv().ok()) {
            match c {
                Cmd::Chat(t) => out.order(&mut self.orders, kind::CHAT, t.as_bytes()),
                Cmd::Room(rc) => self.room_cmd(out, &rc),
                Cmd::SendFile(path) => self.files.add(path),
                c => self.lib.command(c, now),
            }
        }
        if let Some(sh) = &self.shared {
            self.files.tick(&out.sock, &out.tx, sh);
        }
        // Portapapeles: lo copiado aquí va al PC2.
        if self.clipboard_on()
            && let Some(t) = me.clip_poll(now)
        {
            crate::xp::funcion("portapapeles");
            self.clip.send(&t, now);
        }
        for p in self.clip.due(now) {
            out.send(kind::CLIPBOARD, p);
        }
        if me.take_close_game() {
            self.lib.command(Cmd::Close, now);
        }
        self.controls(out, now);
        // Se pide al cambiar y, por si se pierde el paquete, cada 5 s mientras no sea la de inicio.
        if now - self.quality_check > Duration::from_secs(2) {
            self.quality_check = now;
            self.quality(out, me, now);
        }
        if let Some(on) = me.take_lock_pads() {
            self.room_cmd(out, &RoomCmd::LockPads { on });
        }
        if let Some(p) = self.orders.poll(now)
            && !me.lose_order()
        {
            out.send(kind::ORDER, &p);
        }
        if let Some(p) = self.lib.pending_packet(now) {
            out.send(kind::GAME, &p);
        }
        if let Some((a, n)) = self.lib.power {
            // (3 veces por si se pierde alguna; el PC2 solo hace caso a la primera)
            out.send(kind::POWER, &[a]);
            self.lib.power = if n >= 2 { None } else { Some((a, n + 1)) };
        }
        let Some(sh) = &self.shared else { return };
        // Atajo «Reconectar»: como si se hubiera perdido (la ventana de Puente reconecta).
        if me.take_reconnect() {
            let mut g = sh.lock().unwrap();
            info!("reconexión pedida con el atajo");
            g.lost = true;
            g.error = Some("reconectando".into());
            g.quit = true;
        }
        // Sin noticias del otro PC en 10 s: conexión perdida (la ventana de Puente reconecta).
        if me.silence() > Duration::from_secs(10) {
            let mut g = sh.lock().unwrap();
            if !g.quit {
                warn!("sin noticias del otro PC en 10 s: conexión perdida");
                g.lost = true;
                g.error = Some("se perdió la conexión".into());
                g.quit = true;
            }
        }
        if sh.lock().unwrap().quit {
            me.quit();
        }
        // Vídeo a la vista solo con un juego abierto (o si la ventana de Puente lo pide).
        let want = sh.lock().unwrap().show_video || matches!(self.lib.status.state.as_str(), "abriendo" | "jugando");
        me.show_video(want);
        if let Some(id) = self.covers.next_request(&self.lib.games, sh, now) {
            out.send(kind::COVER_REQ, id.as_bytes());
        }
    }

    /// Controles del jugador para el juego del PC2 (al cambiar de juego, al editarlos y, por si se
    /// pierde el paquete, cada 4 s).
    fn controls(&mut self, out: &mut Salida, now: Instant) {
        let game = self.game();
        let changed = CONTROLS_DIRTY.swap(false, Ordering::SeqCst) || game != self.controls_sent.0;
        if game.is_empty() || !(changed || now - self.controls_sent.1 > Duration::from_secs(4)) {
            return;
        }
        let m = crate::profile::controls_msg(&game);
        VIBRA.store(m.layout.as_ref().map_or(3, |l| l.vibra.min(3)), Ordering::Relaxed);
        if changed {
            info!("controles para «{game}»: {}", if m.layout.is_some() { "personalizados" } else { "por defecto" });
        }
        out.send(kind::CONTROLS, &m.encode());
        self.controls_sent = (game, now);
    }

    /// Calidad automática: según el juego (competitivo / tranquilo) y la batería del portátil.
    fn quality(&mut self, out: &mut Salida, me: &mut impl Local, now: Instant) {
        use crate::calidad::{Kind, Want};
        let prof = crate::profile::profile_cached();
        let game = self.game();
        let qkind = if prof.auto_quality && !game.is_empty() { crate::profile::quality_kind(&prof, &game) } else { Kind::Normal };
        let saver = prof.battery_saver && me.on_battery();
        let hz = me.screen_hz();
        let mut want = crate::calidad::decide(self.start, hz.unwrap_or(60), qkind, saver.then_some(prof.saver));
        if me.low_quality() {
            want.kbps = (want.kbps / 2).max(1500);
            want.height = if want.height == 0 { 720 } else { want.height.min(720) };
        }
        // (si el PC tiene su propia calidad, la general «a mano» no la pisa)
        let manual = prof.manual_quality.filter(|_| !PC_QUALITY_OWN.load(Ordering::SeqCst));
        if let Some(m) = manual {
            want = Want { fps: m.fps.clamp(10, 240), kbps: m.mbps.clamp(1, 150) * 1000, height: m.height };
        }
        // (más fps que los Hz de la pantalla no se ven y dan tirones: 90 fps en una de 60 Hz)
        if let Some(hz) = hz {
            want.fps = want.fps.min(hz.max(30));
        }
        me.quality_line(match (saver, qkind) {
            _ if manual.is_some() => "a mano",
            (true, _) => "ahorro de batería",
            (_, Kind::Competitive) => "competitivo",
            (_, Kind::Calm) => "tranquilo",
            _ => "",
        });
        let base = Want { fps: self.start.0, kbps: self.start.1, height: 0 };
        if want != self.quality_sent.0 || (want != base && now - self.quality_sent.1 > Duration::from_secs(5)) {
            if want != self.quality_sent.0 {
                info!("calidad automática: {} fps · {} kbps · {} ({}{})", want.fps, want.kbps, if want.height > 0 { format!("{}p", want.height) } else { "resolución normal".into() }, if game.is_empty() { "sin juego".into() } else { format!("«{game}» {qkind:?}") }, if saver { ", con batería" } else { "" });
            }
            out.send(kind::QUALITY, &want.encode());
            self.quality_sent = (want, now);
        }
    }

    /// Un mensaje del PC2 que no es vídeo ni sonido.
    pub fn on_packet(&mut self, k: u8, payload: &[u8], me: &mut impl Local) {
        let json = || serde_json::from_slice::<serde_json::Value>(payload).ok();
        match k {
            kind::LIBRARY => {
                self.lib.on_library(payload);
                if let Some(sh) = &self.shared {
                    sh.lock().unwrap().games = self.lib.games.clone();
                }
            }
            kind::ROOM | kind::ROOM_PART => {
                let whole = if k == kind::ROOM_PART {
                    match self.room_asm.push(payload) {
                        Some(Blob::Done(_, d)) => d,
                        _ => return,
                    }
                } else {
                    payload.to_vec()
                };
                let Ok(v) = serde_json::from_slice::<RoomView>(&whole) else { return };
                self.orders.acks = v.orders;
                me.on_room(&v);
                if let Some(sh) = &self.shared {
                    sh.lock().unwrap().room = Some(v);
                }
            }
            kind::ROOM_ASK => {
                let (Some(sh), Some(v)) = (&self.shared, json()) else { return };
                let id = v["id"].as_u64().unwrap_or(0) as u32;
                let (user, device) = (v["user"].as_str().unwrap_or(""), v["device"].as_str().unwrap_or(""));
                let label = if user.is_empty() || user == device { device.to_string() } else { format!("{user} · {device}") };
                let mut g = sh.lock().unwrap();
                if !g.join_asks.iter().any(|(i, _, _)| *i == id) {
                    info!("«{label}» pide unirse a la partida");
                    // (el aviso del sistema con botones lo pone la ventana de Puente)
                    g.join_asks.push((id, label, Instant::now()));
                }
            }
            kind::CHAT => {
                let (Some(sh), Some(v)) = (&self.shared, json()) else { return };
                let seq = v["seq"].as_u64().unwrap_or(0);
                let (from, text) = (v["from"].as_str().unwrap_or(""), v["text"].as_str().unwrap_or(""));
                let mut g = sh.lock().unwrap();
                if !g.chat.iter().any(|(n, _, _)| *n == seq) {
                    g.chat.push((seq, from.to_string(), text.to_string()));
                    me.on_chat(from, text);
                    g.chat.sort_by_key(|c| c.0);
                    if g.chat.len() > 100 {
                        g.chat.remove(0);
                    }
                    g.chat_unread += 1;
                }
            }
            kind::VOICE if payload.len() > 4 => {
                let from = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                let muted = self.shared.as_ref().is_some_and(|sh| {
                    let mut g = sh.lock().unwrap();
                    g.speaking.insert(from, Instant::now());
                    *g.voice_rx.entry(from).or_default() += 1;
                    g.muted_local.contains(&from)
                });
                if !muted && (self.voices.len() < MAX_VOICES || self.voices.contains_key(&from)) {
                    self.voices.entry(from).or_insert_with(|| me.voice_player())(&payload[4..]);
                }
            }
            kind::INVITE => {
                let Some(v) = json() else { return };
                let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
                match v["kind"].as_str() {
                    // el PC2 dio la invitación: se la mando a mi amigo por mi usuario
                    Some("invite") if !self.inviting.ok(&s("to"), &s("join"), &self.peer_key) => {
                        warn!("el otro PC manda una invitación que no he pedido: no se envía");
                    }
                    Some("invite") => crate::account::send(puente_proto::AccReq::Invite { to: s("to"), token: s("token"), json: s("join") }),
                    Some("code") => {
                        if let Some(sh) = &self.shared {
                            let pw = if v["password"].as_bool() == Some(true) { " · con contraseña" } else { "" };
                            sh.lock().unwrap().room_code = Some(format!("{} ({} min · {} personas{pw})", s("code"), v["minutes"], v["uses"]));
                        }
                    }
                    _ => {}
                }
            }
            kind::NOTICE => {
                if let Some(sh) = &self.shared {
                    sh.lock().unwrap().notice = Some((String::from_utf8_lossy(payload).into_owned(), Instant::now()));
                }
            }
            kind::HOSTINFO => {
                // El otro PC está bloqueado / sin sesión: se ve la biblioteca (al abrir un juego se
                // desbloquea solo) y su pantalla de inicio con «Ver el escritorio».
                let (Some(sh), Some(v)) = (&self.shared, json()) else { return };
                let mut g = sh.lock().unwrap();
                g.locked = v["login"].as_bool() == Some(true);
                g.vigia = v["vigia"].as_bool() == Some(true);
                g.monitors = v["monitors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            }
            kind::CLIPBOARD if self.clipboard_on() => {
                if let Some(t) = self.clip.recv(payload) {
                    me.clip_set(t);
                }
            }
            kind::ORDER_ACK => self.orders.ack(payload),
            kind::FILE_ACK if payload.len() >= 8 => self.files.ack(payload),
            kind::PROFILE => match self.profile_asm.push(payload) {
                Some(Blob::Done(_, png)) => crate::profile::store_peer_profile(&self.peer_key, Some(&png)),
                Some(Blob::Missing(_)) => crate::profile::store_peer_profile(&self.peer_key, None),
                None => {}
            },
            kind::COVER => {
                if let (Some(sh), Some(b)) = (&self.shared, self.covers.asm.push(payload)) {
                    self.covers.done(b, sh);
                }
            }
            kind::GAME_STATUS => {
                self.lib.on_status(payload);
                if let Some(sh) = &self.shared {
                    sh.lock().unwrap().status = self.lib.status.clone();
                }
                me.on_status(&self.lib.status);
            }
            kind::RUMBLE if payload.len() >= 3 => {
                let k = VIBRA.load(Ordering::Relaxed) as u32;
                let sc = |v: u8| (v as u32 * k / 3) as u8;
                me.rumble([payload[0], sc(payload[1]), sc(payload[2])]);
            }
            kind::ERROR => {
                let msg: String = String::from_utf8_lossy(payload).chars().filter(|c| !c.is_control()).take(600).collect();
                if self.error_lines < 100 && me.host_error().as_deref() != Some(msg.as_str()) {
                    self.error_lines += 1;
                    error!("error en el host: {msg}");
                    me.set_host_error(msg);
                }
            }
            kind::BYE => {
                warn!("el host cerró la sesión");
                // Con la ventana de Puente: terminar y contar por qué (horario, límite…).
                let Some(sh) = &self.shared else { return };
                let mut g = sh.lock().unwrap();
                if matches!(payload.first(), Some(&1 | &2)) && !g.lost {
                    info!("el otro PC pide volver a conectar (relevo)");
                }
                if payload.first() == Some(&2) {
                    // su vigía da paso al Puente del usuario, que se está abriendo
                    g.lost = true;
                    g.handover = true;
                    g.error = Some("abriendo Bridge;Gate en el otro PC".into());
                } else if payload.first() == Some(&1) {
                    // el otro PC pide volver a conectar (p. ej. se ha bloqueado: atiende su servicio)
                    g.lost = true;
                    g.error = Some("el otro PC ha cambiado de pantalla; reconectando".into());
                } else {
                    g.error = Some(me.host_error().unwrap_or_else(|| "el otro PC cerró la conexión".into()));
                    g.host_ended = true;
                }
                g.quit = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Game, LibShared};

    #[derive(Default)]
    struct Prueba {
        voices: u32,
        chats: Vec<String>,
        rumble: Vec<[u8; 3]>,
        error: Option<String>,
        errors: u32,
        silence: Duration,
        quit: bool,
    }

    impl Local for Prueba {
        fn voice_player(&mut self) -> Voz {
            self.voices += 1;
            Box::new(|_| {})
        }
        fn rumble(&mut self, r: [u8; 3]) {
            self.rumble.push(r);
        }
        fn clip_poll(&mut self, _now: Instant) -> Option<String> {
            None
        }
        fn clip_set(&mut self, _text: String) {}
        fn host_error(&self) -> Option<String> {
            self.error.clone()
        }
        fn set_host_error(&mut self, msg: String) {
            self.errors += 1;
            self.error = Some(msg);
        }
        fn silence(&self) -> Duration {
            self.silence
        }
        fn quit(&mut self) {
            self.quit = true;
        }
        fn show_video(&mut self, _want: bool) {}
        fn take_fix_image(&mut self) -> bool {
            false
        }
        fn on_battery(&self) -> bool {
            false
        }
        fn on_chat(&mut self, from: &str, text: &str) {
            self.chats.push(format!("{from}: {text}"));
        }
    }

    fn sesion() -> (Sesion, Shared) {
        let sh: Shared = Arc::new(Mutex::new(LibShared::default()));
        let hello = net::Hello { version: 2, width: 1280, height: 720, fps: 60, bitrate_kbps: 20_000, codecs: vec![], build: 0, kbd: String::new(), relay: false, skel: false, sharp: false, tiles: false };
        (Sesion::new(&hello, "clave-pc2".into(), Some(sh.clone()), None, None), sh)
    }

    #[test]
    fn perdidas_y_paquetes_que_llegan_tarde() {
        let mut c = Cuenta::default();
        let mut max = 0;
        for s in [5, 6, 9, 7, 10] {
            c.seq(&mut max, s);
            c.got(100);
        }
        assert_eq!((max, c.lost, c.burst, c.recv, c.bytes), (10, 1, 2, 5, 500), "el 7 llegó tarde: solo falta el 8");
        // otra serie (el vídeo del grupo) lleva su propio máximo
        let mut g = 0;
        c.seq(&mut g, 100);
        assert_eq!(c.lost, 1);
        assert!(c.report(0).is_none(), "cada 100 ms");
        c.at -= Duration::from_millis(150);
        let fb = c.report(3).unwrap();
        assert_eq!((fb.received, fb.lost, fb.burst, fb.frames_lost), (5, 1, 2, 3));
        c.at -= Duration::from_millis(150);
        let fb = c.report(4).unwrap();
        assert_eq!((fb.received, fb.lost, fb.frames_lost), (0, 0, 1), "se empieza de cero");
        c.sec.2 -= Duration::from_secs(2);
        assert_eq!(c.second(), Some(1000 / 6));
        assert_eq!(c.second(), None);
    }

    #[test]
    fn solo_las_invitaciones_pedidas() {
        let id = crate::store::Identity::generate().unwrap();
        let join = serde_json::to_string(&crate::account::JoinInfo::new(&id, "PC", "Juego").unwrap()).unwrap();
        let mut i = Inviting::default();
        assert!(!i.ok("ana", &join, &id.noise_public), "sin pedirla, no");
        i.note(&RoomCmd::Invite { to: "Ana".into(), spectator: false });
        assert!(i.ok("ana", &join, &id.noise_public));
        assert!(!i.ok("luis", &join, &id.noise_public), "a otro, no");
        assert!(!i.ok("ana", &join, "otra-clave"), "para entrar en otro PC, tampoco");
        i.0[0].1 -= INVITE_WAIT;
        assert!(!i.ok("ana", &join, &id.noise_public), "caducada");
    }

    #[test]
    fn caratulas_solo_las_pedidas() {
        let dir = std::env::temp_dir().join(format!("puente-caratulas-{}", std::process::id()));
        let (_, sh) = sesion();
        let games = vec![Game { id: "steam:1".into(), name: "Uno".into(), ..Default::default() }];
        let mut c = Covers::new(Some(dir.clone()));
        c.done(Blob::Done("steam:9".into(), vec![1; 10]), &sh);
        assert!(!dir.exists() && sh.lock().unwrap().covers.is_empty(), "nadie la ha pedido");
        let now = Instant::now();
        assert_eq!(c.next_request(&games, &sh, now).as_deref(), Some("steam:1"));
        assert_eq!(c.next_request(&games, &sh, now), None, "de una en una");
        c.done(Blob::Done("steam:1".into(), vec![1; 10]), &sh);
        assert!(sh.lock().unwrap().covers["steam:1"].is_some());
        // otra sesión: sale de la caché, sin pedirla
        let (_, sh2) = sesion();
        assert_eq!(Covers::new(Some(dir.clone())).next_request(&games, &sh2, now), None);
        assert!(sh2.lock().unwrap().covers["steam:1"].is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mensajes_con_tope() {
        let (mut s, sh) = sesion();
        let mut me = Prueba::default();
        for from in 0..40u32 {
            let mut p = from.to_le_bytes().to_vec();
            p.push(1);
            s.on_packet(kind::VOICE, &p, &mut me);
            s.on_packet(kind::VOICE, &p, &mut me);
        }
        assert_eq!(me.voices as usize, MAX_VOICES);
        // el chat llega por duplicado (es UDP)
        let m = br#"{"seq":3,"from":"ana","text":"hola"}"#;
        s.on_packet(kind::CHAT, m, &mut me);
        s.on_packet(kind::CHAT, m, &mut me);
        assert_eq!((me.chats.len(), sh.lock().unwrap().chat_unread), (1, 1));
        for i in 0..300 {
            s.on_packet(kind::ERROR, format!("error {i}\n").as_bytes(), &mut me);
        }
        assert_eq!(me.errors, 100);
        assert!(!me.error.as_ref().unwrap().contains('\n'));
        s.on_packet(kind::RUMBLE, &[0, 90, 30], &mut me);
        assert_eq!(me.rumble, vec![[0, 90, 30]], "sin controles propios, toda la fuerza");
    }

    #[test]
    fn despedida_y_conexion_perdida() {
        let (mut s, sh) = sesion();
        let mut me = Prueba { error: Some("fuera de horario".into()), ..Default::default() };
        s.on_packet(kind::BYE, &[], &mut me);
        {
            let g = sh.lock().unwrap();
            assert!(g.quit && g.host_ended && !g.lost);
            assert_eq!(g.error.as_deref(), Some("fuera de horario"));
        }
        let (mut s, sh) = sesion();
        s.on_packet(kind::BYE, &[2], &mut me);
        assert!(sh.lock().unwrap().handover && sh.lock().unwrap().lost);
        // callado más de 10 s
        let (mut s, sh) = sesion();
        let sock = Arc::new(Transport::new_p2p(None, &[1; 32]).unwrap());
        let mut out = Salida::new(sock, Arc::new(Mutex::new(Crypto::new(&[2; 32], net::Dir::ClientToHost))));
        let mut me = Prueba { silence: Duration::from_secs(9), ..Default::default() };
        s.at -= Duration::from_millis(5);
        s.chores(&mut out, &mut me);
        assert!(!me.quit);
        me.silence = Duration::from_secs(11);
        s.chores(&mut out, &mut me);
        assert!(!me.quit, "cada 2 ms, no en cada vuelta");
        s.at -= Duration::from_millis(5);
        s.chores(&mut out, &mut me);
        assert!(me.quit && sh.lock().unwrap().lost);
    }
}
