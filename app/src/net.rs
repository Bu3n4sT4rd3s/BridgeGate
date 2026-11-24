//! Protocolo UDP de streaming (independiente de la plataforma, con tests en Linux).
//!
//! Formato de cada datagrama:
//! ```text
//! [0]    = MAGIC 'P'
//! [1]    = tipo de paquete
//! [2..10]= secuencia u64 LE del emisor (nonce; también protege contra repeticiones)
//! [10..] = carga cifrada con ChaCha20-Poly1305 + etiqueta de 16 bytes
//! ```
//! Los 10 bytes de cabecera van como datos asociados (AAD): no se pueden manipular.
//!
//! F1 (LAN): la clave sale de un código que muestra el host. En F2 se sustituye por un
//! handshake Noise IK con claves de dispositivo fijadas en el emparejamiento.

use chacha20poly1305::{AeadInOut, ChaCha20Poly1305, KeyInit};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};

pub const MAGIC: u8 = b'P';
pub const HEADER: usize = 10;
pub const TAG: usize = 16;
/// Tamaño máximo de datagrama: cabe en cualquier MTU razonable (Wi-Fi, PPPoE, VPN) sin fragmentar en IP.
pub const MAX_DATAGRAM: usize = 1200;
pub const MAX_PAYLOAD: usize = MAX_DATAGRAM - HEADER - TAG;
pub const DEFAULT_PORT: u16 = 47800;

/// Tipos de paquete.
pub mod kind {
    pub const HELLO: u8 = 1; // cliente → host (JSON)
    pub const CONFIG: u8 = 2; // host → cliente (JSON)
    pub const VIDEO: u8 = 3; // host → cliente (fragmento)
    pub const INPUT: u8 = 4; // cliente → host
    pub const IDR_REQ: u8 = 5; // cliente → host
    pub const PING: u8 = 6; // cliente → host: t_cliente_us
    pub const PONG: u8 = 7; // host → cliente: t_cliente_us + t_host_us
    pub const BYE: u8 = 8; // cualquiera
    pub const ERROR: u8 = 9; // host → cliente: texto del error que impide el streaming
    pub const CURSOR: u8 = 10; // cliente → host: [1] dibujar el cursor en el vídeo (modo juego) / [0] no (modo escritorio)
}

/// Sentido del tráfico: forma parte del nonce para que host y cliente nunca lo repitan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    HostToClient = 0,
    ClientToHost = 1,
}

// ---------------------------------------------------------------- código y clave (F1)

/// Genera un código de sesión de 10 caracteres base32 (50 bits), como `K7Q2-9XMA-3B`.
pub fn new_session_code() -> String {
    let bytes: [u8; 7] = rand::random();
    let s = data_encoding::BASE32_NOPAD.encode(&bytes);
    let s = &s[..10];
    format!("{}-{}-{}", &s[..4], &s[4..8], &s[8..])
}

pub fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub fn key_from_code(code: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"puente-f1-lan-v1");
    h.update(normalize_code(code).as_bytes());
    h.finalize().into()
}

/// Claves de sesión (una por sentido) derivadas de la clave del código y del valor aleatorio que
/// el cliente genera en cada arranque. Así cada sesión usa claves nuevas y las secuencias pueden
/// empezar en 1 sin reutilizar jamás un nonce con la misma clave.
pub fn session_keys(code_key: &[u8; 32], client_random: &[u8; 32]) -> SessionKeys {
    let derive = |label: &[u8]| -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"puente-f1-session-v1");
        h.update(code_key);
        h.update(client_random);
        h.update(label);
        h.finalize().into()
    };
    SessionKeys { c2h: derive(b"c2h"), h2c: derive(b"h2c") }
}

pub struct SessionKeys {
    pub c2h: [u8; 32],
    pub h2c: [u8; 32],
}

/// Tamaño del valor aleatorio del cliente, que viaja en claro (autenticado) al principio de HELLO.
pub const HELLO_RANDOM: usize = 32;

/// Lee el valor aleatorio de un HELLO sin descifrarlo (para derivar las claves y luego verificarlo).
pub fn peek_hello_random(pkt: &[u8]) -> Option<[u8; HELLO_RANDOM]> {
    if pkt.len() < HEADER + HELLO_RANDOM + TAG || pkt[0] != MAGIC || pkt[1] != kind::HELLO {
        return None;
    }
    pkt[HEADER..HEADER + HELLO_RANDOM].try_into().ok()
}

// ---------------------------------------------------------------- cifrado de datagramas

pub struct Crypto {
    aead: ChaCha20Poly1305,
    tx_dir: Dir,
    tx_seq: u64,
    replay: ReplayWindow,
}

impl Crypto {
    pub fn new(key: &[u8; 32], tx_dir: Dir) -> Self {
        Self {
            aead: ChaCha20Poly1305::new(key.into()),
            tx_dir,
            tx_seq: 0,
            replay: ReplayWindow::default(),
        }
    }

    fn nonce(dir: Dir, seq: u64) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[0] = dir as u8;
        n[4..].copy_from_slice(&seq.to_le_bytes());
        n
    }

    /// Cifra `payload` en `out` (que se vacía antes). Devuelve la longitud del datagrama.
    pub fn seal(&mut self, kind: u8, payload: &[u8], out: &mut Vec<u8>) -> usize {
        self.seal_prefixed(kind, &[], payload, out)
    }

    /// Como `seal`, pero con `prefix` en claro tras la cabecera (autenticado como AAD).
    pub fn seal_prefixed(&mut self, kind: u8, prefix: &[u8], payload: &[u8], out: &mut Vec<u8>) -> usize {
        assert!(prefix.len() + payload.len() <= MAX_PAYLOAD, "carga demasiado grande");
        self.tx_seq += 1;
        out.clear();
        out.push(MAGIC);
        out.push(kind);
        out.extend_from_slice(&self.tx_seq.to_le_bytes());
        out.extend_from_slice(prefix);
        out.extend_from_slice(payload);
        let (hdr, body) = out.split_at_mut(HEADER + prefix.len());
        let nonce = Self::nonce(self.tx_dir, self.tx_seq);
        let tag = self
            .aead
            .encrypt_inout_detached(&nonce.into(), hdr, body.into())
            .expect("cifrado");
        out.extend_from_slice(&tag);
        out.len()
    }

    /// Descifra en el sitio. Devuelve (tipo, carga) o `None` si es falso, está dañado o repetido.
    pub fn open<'a>(&mut self, pkt: &'a mut [u8]) -> Option<(u8, &'a [u8])> {
        let prefix = if pkt.get(1) == Some(&kind::HELLO) { HELLO_RANDOM } else { 0 };
        self.open_prefixed(pkt, prefix)
    }

    fn open_prefixed<'a>(&mut self, pkt: &'a mut [u8], prefix: usize) -> Option<(u8, &'a [u8])> {
        if pkt.len() < HEADER + prefix + TAG || pkt[0] != MAGIC {
            return None;
        }
        let kind = pkt[1];
        let seq = u64::from_le_bytes(pkt[2..10].try_into().unwrap());
        if !self.replay.check(seq) {
            return None;
        }
        let rx_dir = match self.tx_dir {
            Dir::HostToClient => Dir::ClientToHost,
            Dir::ClientToHost => Dir::HostToClient,
        };
        let len = pkt.len();
        let (hdr, rest) = pkt.split_at_mut(HEADER + prefix);
        let (body, tag) = rest.split_at_mut(len - HEADER - prefix - TAG);
        let tag: [u8; TAG] = (&*tag).try_into().unwrap();
        self.aead
            .decrypt_inout_detached(&Self::nonce(rx_dir, seq).into(), hdr, body.into(), &tag.into())
            .ok()?;
        self.replay.mark(seq);
        Some((kind, body))
    }
}

/// Ventana anti-repetición de 256 posiciones (tolera desorden moderado).
#[derive(Default)]
struct ReplayWindow {
    max: u64,
    bits: [u64; 4],
}

impl ReplayWindow {
    const SIZE: u64 = 256;

    fn check(&self, seq: u64) -> bool {
        if seq == 0 {
            return false;
        }
        if seq > self.max {
            return true;
        }
        let diff = self.max - seq;
        if diff >= Self::SIZE {
            return false;
        }
        self.bits[(diff / 64) as usize] & (1 << (diff % 64)) == 0
    }

    fn mark(&mut self, seq: u64) {
        if seq > self.max {
            let shift = seq - self.max;
            if shift >= Self::SIZE {
                self.bits = [0; 4];
            } else {
                // desplazar el bitset `shift` posiciones (bit 0 = max)
                let mut new = [0u64; 4];
                for i in 0..Self::SIZE {
                    let j = i + shift;
                    if j < Self::SIZE && self.bits[(i / 64) as usize] & (1 << (i % 64)) != 0 {
                        new[(j / 64) as usize] |= 1 << (j % 64);
                    }
                }
                self.bits = new;
            }
            self.max = seq;
            self.bits[0] |= 1;
        } else {
            let diff = self.max - seq;
            self.bits[(diff / 64) as usize] |= 1 << (diff % 64);
        }
    }
}

// ---------------------------------------------------------------- control (JSON)

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hello {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    /// Códecs que el cliente decodifica por hardware, por preferencia: "hevc", "h264".
    pub codecs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub codec: String,
    pub encoder: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
}

pub const PROTO_VERSION: u32 = 1;

// ---------------------------------------------------------------- vídeo: fragmentación

/// Cabecera de fragmento de vídeo (dentro de la parte cifrada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FragHeader {
    pub frame_id: u32,
    pub index: u16,
    pub count: u16,
    pub flags: u8,
    /// Momento de captura en el reloj del host (µs).
    pub capture_us: u64,
    /// Lo que tardó la conversión + codificación (µs).
    pub encode_us: u32,
}

pub const FRAG_HEADER: usize = 4 + 2 + 2 + 1 + 8 + 4;
pub const FRAG_DATA: usize = MAX_PAYLOAD - FRAG_HEADER;
pub const FLAG_KEY: u8 = 1;

impl FragHeader {
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.frame_id.to_le_bytes());
        out.extend_from_slice(&self.index.to_le_bytes());
        out.extend_from_slice(&self.count.to_le_bytes());
        out.push(self.flags);
        out.extend_from_slice(&self.capture_us.to_le_bytes());
        out.extend_from_slice(&self.encode_us.to_le_bytes());
    }

    pub fn read(b: &[u8]) -> Option<(Self, &[u8])> {
        if b.len() < FRAG_HEADER {
            return None;
        }
        let h = Self {
            frame_id: u32::from_le_bytes(b[0..4].try_into().unwrap()),
            index: u16::from_le_bytes(b[4..6].try_into().unwrap()),
            count: u16::from_le_bytes(b[6..8].try_into().unwrap()),
            flags: b[8],
            capture_us: u64::from_le_bytes(b[9..17].try_into().unwrap()),
            encode_us: u32::from_le_bytes(b[17..21].try_into().unwrap()),
        };
        if h.count == 0 || h.index >= h.count {
            return None;
        }
        Some((h, &b[FRAG_HEADER..]))
    }
}

/// Parte un frame codificado en cargas de fragmento (sin cifrar todavía).
pub fn fragment(
    frame_id: u32,
    key: bool,
    capture_us: u64,
    encode_us: u32,
    data: &[u8],
) -> impl Iterator<Item = Vec<u8>> + '_ {
    let count = data.len().div_ceil(FRAG_DATA).max(1);
    assert!(count <= u16::MAX as usize, "frame demasiado grande");
    (0..count).map(move |i| {
        let chunk = &data[i * FRAG_DATA..((i + 1) * FRAG_DATA).min(data.len())];
        let mut p = Vec::with_capacity(FRAG_HEADER + chunk.len());
        FragHeader {
            frame_id,
            index: i as u16,
            count: count as u16,
            flags: if key { FLAG_KEY } else { 0 },
            capture_us,
            encode_us,
        }
        .write(&mut p);
        p.extend_from_slice(chunk);
        p
    })
}

/// Frame completo listo para decodificar.
#[derive(Debug)]
#[allow(dead_code)] // id/key se usarán en F3 (estadísticas y recuperación)
pub struct Frame {
    pub id: u32,
    pub key: bool,
    pub capture_us: u64,
    pub encode_us: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reassembled {
    Nothing,
    /// Frame completo.
    Frame,
    /// Se ha perdido algún frame: hay que descartar hasta el próximo keyframe y pedir uno.
    Loss,
}

struct Partial {
    count: u16,
    got: u16,
    key: bool,
    capture_us: u64,
    encode_us: u32,
    parts: Vec<Option<Vec<u8>>>,
}

/// Reensambla fragmentos. Sin FEC todavía (llega en F3): una pérdida obliga a esperar un keyframe.
pub struct Reassembler {
    partial: BTreeMap<u32, Partial>,
    last_done: Option<u32>,
    waiting_key: bool,
    pub ready: VecDeque<Frame>,
    pub frames_lost: u64,
}

impl Default for Reassembler {
    fn default() -> Self {
        Self {
            partial: BTreeMap::new(),
            last_done: None,
            waiting_key: true, // hasta el primer keyframe no se puede decodificar nada
            ready: VecDeque::new(),
            frames_lost: 0,
        }
    }
}

impl Reassembler {
    pub fn push(&mut self, payload: &[u8]) -> Reassembled {
        let Some((h, data)) = FragHeader::read(payload) else {
            return Reassembled::Nothing;
        };
        if self.last_done.is_some_and(|d| !newer(h.frame_id, d)) {
            return Reassembled::Nothing; // frame antiguo o duplicado
        }
        let p = self.partial.entry(h.frame_id).or_insert_with(|| Partial {
            count: h.count,
            got: 0,
            key: h.flags & FLAG_KEY != 0,
            capture_us: h.capture_us,
            encode_us: h.encode_us,
            parts: vec![None; h.count as usize],
        });
        if p.count != h.count || p.parts[h.index as usize].is_some() {
            return Reassembled::Nothing;
        }
        p.parts[h.index as usize] = Some(data.to_vec());
        p.got += 1;
        if p.got < p.count {
            // Si se acumulan demasiados frames incompletos, el más viejo ya no llegará.
            if self.partial.len() > 4 {
                let oldest = *self.partial.keys().next().unwrap();
                self.partial.remove(&oldest);
                self.frames_lost += 1;
                self.waiting_key = true;
                return Reassembled::Loss;
            }
            return Reassembled::Nothing;
        }

        let p = self.partial.remove(&h.frame_id).unwrap();
        // ¿Quedan frames anteriores sin completar, o hay un hueco de IDs? → pérdida.
        let older: Vec<u32> = self.partial.keys().copied().filter(|&id| newer(h.frame_id, id)).collect();
        let gap = self.last_done.is_some_and(|d| h.frame_id != d.wrapping_add(1));
        let lost = !older.is_empty() || gap;
        for id in &older {
            self.partial.remove(id);
        }
        if lost {
            self.frames_lost += older.len().max(1) as u64;
            self.waiting_key = true;
        }
        self.last_done = Some(h.frame_id);

        if self.waiting_key && !p.key {
            return if lost { Reassembled::Loss } else { Reassembled::Nothing };
        }
        if p.key {
            self.waiting_key = false;
        }
        let data = p.parts.into_iter().flat_map(|x| x.unwrap()).collect();
        self.ready.push_back(Frame {
            id: h.frame_id,
            key: p.key,
            capture_us: p.capture_us,
            encode_us: p.encode_us,
            data,
        });
        Reassembled::Frame
    }

    pub fn waiting_key(&self) -> bool {
        self.waiting_key
    }
}

/// `a` es posterior a `b` (con vuelta de contador).
fn newer(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < u32::MAX / 2
}

// ---------------------------------------------------------------- entradas

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// Código de escaneo; bit 0x100 = tecla extendida (E0).
    Key { scancode: u16, down: bool },
    MouseMove { dx: i16, dy: i16 },
    /// 0=izq 1=der 2=centro 3=X1 4=X2
    MouseButton { button: u8, down: bool },
    Wheel { delta: i16 },
    HWheel { delta: i16 },
    /// Posición absoluta (modo escritorio), normalizada 0..=65535 sobre la imagen del vídeo.
    MouseAbs { x: u16, y: u16 },
}

impl InputEvent {
    fn write(&self, out: &mut Vec<u8>) {
        match *self {
            InputEvent::Key { scancode, down } => {
                out.push(1 + !down as u8);
                out.extend_from_slice(&scancode.to_le_bytes());
            }
            InputEvent::MouseMove { dx, dy } => {
                out.push(3);
                out.extend_from_slice(&dx.to_le_bytes());
                out.extend_from_slice(&dy.to_le_bytes());
            }
            InputEvent::MouseButton { button, down } => {
                out.push(4);
                out.push(button);
                out.push(down as u8);
            }
            InputEvent::Wheel { delta } => {
                out.push(5);
                out.extend_from_slice(&delta.to_le_bytes());
            }
            InputEvent::HWheel { delta } => {
                out.push(6);
                out.extend_from_slice(&delta.to_le_bytes());
            }
            InputEvent::MouseAbs { x, y } => {
                out.push(7);
                out.extend_from_slice(&x.to_le_bytes());
                out.extend_from_slice(&y.to_le_bytes());
            }
        }
    }

    fn read(b: &[u8]) -> Option<(Self, usize)> {
        let i16_at = |o: usize| b.get(o..o + 2).map(|s| i16::from_le_bytes(s.try_into().unwrap()));
        Some(match *b.first()? {
            k @ (1 | 2) => (
                InputEvent::Key { scancode: i16_at(1)? as u16, down: k == 1 },
                3,
            ),
            3 => (InputEvent::MouseMove { dx: i16_at(1)?, dy: i16_at(3)? }, 5),
            4 => (
                InputEvent::MouseButton { button: *b.get(1)?, down: *b.get(2)? != 0 },
                3,
            ),
            5 => (InputEvent::Wheel { delta: i16_at(1)? }, 3),
            6 => (InputEvent::HWheel { delta: i16_at(1)? }, 3),
            7 => (InputEvent::MouseAbs { x: i16_at(1)? as u16, y: i16_at(3)? as u16 }, 5),
            _ => return None,
        })
    }
}

/// Lado cliente: numera los eventos y repite los recientes en cada envío, para que la pérdida
/// de un paquete no deje una tecla "pegada" ni obligue a retransmitir (la latencia manda).
pub struct InputSender {
    next_id: u32,
    recent: VecDeque<(u32, InputEvent)>,
}

/// Cuántos eventos recientes viajan en cada paquete de entrada.
pub const INPUT_REDUNDANCY: usize = 24;

impl Default for InputSender {
    fn default() -> Self {
        Self { next_id: 1, recent: VecDeque::new() }
    }
}

impl InputSender {
    pub fn push(&mut self, ev: InputEvent) {
        self.recent.push_back((self.next_id, ev));
        self.next_id = self.next_id.wrapping_add(1);
        while self.recent.len() > INPUT_REDUNDANCY {
            self.recent.pop_front();
        }
    }

    /// Carga del paquete: [primer_id u32][n u8][eventos…]
    pub fn payload(&self) -> Option<Vec<u8>> {
        let (first, _) = *self.recent.front()?;
        let mut out = Vec::with_capacity(5 + self.recent.len() * 5);
        out.extend_from_slice(&first.to_le_bytes());
        out.push(self.recent.len() as u8);
        for (_, ev) in &self.recent {
            ev.write(&mut out);
        }
        Some(out)
    }
}

/// Lado host: aplica cada evento una sola vez, en orden.
#[derive(Default)]
pub struct InputReceiver {
    last_applied: Option<u32>,
}

impl InputReceiver {
    pub fn receive(&mut self, payload: &[u8], mut apply: impl FnMut(InputEvent)) {
        if payload.len() < 5 {
            return;
        }
        let first = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        let n = payload[4] as usize;
        let mut off = 5;
        for i in 0..n {
            let Some((ev, used)) = InputEvent::read(&payload[off..]) else { return };
            off += used;
            let id = first.wrapping_add(i as u32);
            if self.last_applied.is_none_or(|last| newer(id, last)) {
                apply(ev);
                self.last_applied = Some(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cifrado_ida_y_vuelta_y_repeticion() {
        let k = key_from_code("abcd-efgh-ij");
        let mut host = Crypto::new(&k, Dir::HostToClient);
        let mut cli = Crypto::new(&k, Dir::ClientToHost);
        let mut buf = Vec::new();
        host.seal(kind::VIDEO, b"hola", &mut buf);
        let copia = buf.clone();
        let (t, p) = cli.open(&mut buf).unwrap();
        assert_eq!((t, p), (kind::VIDEO, &b"hola"[..]));
        // repetición del mismo datagrama → rechazado
        assert!(cli.open(&mut copia.clone()).is_none());
        // manipulado → rechazado
        host.seal(kind::VIDEO, b"hola", &mut buf);
        let n = buf.len();
        buf[n - 1] ^= 1;
        assert!(cli.open(&mut buf).is_none());
        // tipo cambiado (cabecera autenticada) → rechazado
        host.seal(kind::VIDEO, b"x", &mut buf);
        buf[1] = kind::CONFIG;
        assert!(cli.open(&mut buf).is_none());
        // clave distinta → rechazado
        let mut otro = Crypto::new(&key_from_code("zzzz-zzzz-zz"), Dir::ClientToHost);
        host.seal(kind::VIDEO, b"x", &mut buf);
        assert!(otro.open(&mut buf).is_none());
        // un paquete propio reflejado (mismo sentido) → rechazado
        cli.seal(kind::INPUT, b"x", &mut buf);
        assert!(cli.open(&mut buf).is_none());
    }

    #[test]
    fn hello_con_claves_de_sesion() {
        let ck = key_from_code("abcd-efgh-ij");
        let cr = [9u8; 32];
        let k = session_keys(&ck, &cr);
        assert_ne!(k.c2h, k.h2c);
        let mut cli = Crypto::new(&k.c2h, Dir::ClientToHost);
        let mut buf = Vec::new();
        cli.seal_prefixed(kind::HELLO, &cr, b"{}", &mut buf);
        let got = peek_hello_random(&buf).unwrap();
        let k2 = session_keys(&ck, &got);
        let mut host_rx = Crypto::new(&k2.c2h, Dir::ClientToHost);
        // el receptor usa la dirección contraria a la de su propio envío: el host recibe c2h
        host_rx.tx_dir = Dir::HostToClient;
        assert_eq!(host_rx.open(&mut buf.clone()).map(|(t, p)| (t, p.to_vec())), Some((kind::HELLO, b"{}".to_vec())));
        // si alguien cambia el valor aleatorio en claro, la autenticación falla
        let mut bad = buf.clone();
        bad[HEADER] ^= 1;
        let mut host_rx2 = Crypto::new(&k2.c2h, Dir::HostToClient);
        assert!(host_rx2.open(&mut bad).is_none());
        // otra sesión (otro valor aleatorio) da claves distintas
        assert_ne!(session_keys(&ck, &[1u8; 32]).c2h, k.c2h);
    }

    #[test]
    fn ventana_desorden() {
        let mut w = ReplayWindow::default();
        for s in [5, 3, 4, 1, 300, 100] {
            assert!(w.check(s), "{s}");
            w.mark(s);
        }
        assert!(!w.check(3));
        assert!(!w.check(40)); // fuera de la ventana (300-40 >= 256)
        assert!(w.check(299));
    }

    #[test]
    fn codigo() {
        let c = new_session_code();
        assert_eq!(c.len(), 12);
        assert_eq!(key_from_code(&c.to_lowercase().replace('-', " ")), key_from_code(&c));
    }

    fn reasm_frames(r: &mut Reassembler, frags: Vec<Vec<u8>>) -> Vec<Reassembled> {
        frags.iter().map(|f| r.push(f)).collect()
    }

    #[test]
    fn fragmentar_y_reensamblar() {
        let data: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        let frags: Vec<_> = fragment(1, true, 99, 7, &data).collect();
        assert_eq!(frags.len(), 5000usize.div_ceil(FRAG_DATA));
        assert!(frags.iter().all(|f| f.len() <= MAX_PAYLOAD));
        let mut r = Reassembler::default();
        // en desorden
        let mut fr = frags.clone();
        fr.reverse();
        let res = reasm_frames(&mut r, fr);
        assert_eq!(res.last(), Some(&Reassembled::Frame));
        let f = r.ready.pop_front().unwrap();
        assert_eq!(f.data, data);
        assert!(f.key);
        assert_eq!((f.capture_us, f.encode_us), (99, 7));
        // duplicado tardío → ignorado
        assert_eq!(r.push(&frags[0]), Reassembled::Nothing);
    }

    #[test]
    fn perdida_espera_keyframe() {
        let mut r = Reassembler::default();
        // un P-frame sin keyframe previo no sale
        assert_eq!(r.push(&fragment(1, false, 0, 0, b"p").next().unwrap()), Reassembled::Nothing);
        assert_eq!(r.push(&fragment(2, true, 0, 0, b"k").next().unwrap()), Reassembled::Frame);
        r.ready.clear();
        // frame 3 pierde un fragmento; llega el 4 completo → pérdida
        let f3: Vec<_> = fragment(3, false, 0, 0, &[0u8; 3000]).collect();
        r.push(&f3[0]);
        assert_eq!(r.push(&fragment(4, false, 0, 0, b"p").next().unwrap()), Reassembled::Loss);
        assert!(r.waiting_key());
        assert_eq!(r.push(&fragment(5, false, 0, 0, b"p").next().unwrap()), Reassembled::Nothing);
        assert_eq!(r.push(&fragment(6, true, 0, 0, b"k").next().unwrap()), Reassembled::Frame);
        assert!(!r.waiting_key());
        assert_eq!(r.frames_lost, 1);
    }

    #[test]
    fn hueco_de_ids_es_perdida() {
        let mut r = Reassembler::default();
        r.push(&fragment(10, true, 0, 0, b"k").next().unwrap());
        // el frame 11 no llegó nunca (ni un fragmento)
        assert_eq!(r.push(&fragment(12, false, 0, 0, b"p").next().unwrap()), Reassembled::Loss);
    }

    #[test]
    fn entradas_redundantes_sin_duplicar() {
        let mut tx = InputSender::default();
        let mut rx = InputReceiver::default();
        let mut aplicados = Vec::new();
        tx.push(InputEvent::Key { scancode: 0x11e, down: true });
        let p1 = tx.payload().unwrap();
        tx.push(InputEvent::MouseMove { dx: -5, dy: 300 });
        tx.push(InputEvent::Key { scancode: 0x11e, down: false });
        let p2 = tx.payload().unwrap();
        // p1 se pierde; p2 contiene los tres eventos
        rx.receive(&p2, |e| aplicados.push(e));
        rx.receive(&p2, |e| aplicados.push(e)); // repetido → nada nuevo
        rx.receive(&p1, |e| aplicados.push(e)); // tardío → nada nuevo
        assert_eq!(
            aplicados,
            vec![
                InputEvent::Key { scancode: 0x11e, down: true },
                InputEvent::MouseMove { dx: -5, dy: 300 },
                InputEvent::Key { scancode: 0x11e, down: false },
            ]
        );
        tx.push(InputEvent::Wheel { delta: -120 });
        tx.push(InputEvent::MouseButton { button: 3, down: true });
        tx.push(InputEvent::HWheel { delta: 120 });
        tx.push(InputEvent::MouseAbs { x: 65535, y: 40000 });
        rx.receive(&tx.payload().unwrap(), |e| aplicados.push(e));
        assert_eq!(aplicados.len(), 7);
        assert_eq!(aplicados[6], InputEvent::MouseAbs { x: 65535, y: 40000 });
    }
}
