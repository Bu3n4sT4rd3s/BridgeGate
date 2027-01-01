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
//! La clave base es un secreto aleatorio que el host envía por el canal Noise ya autenticado
//! (ver auth.rs / connect.rs); de ahí salen claves nuevas por cada sesión de vídeo.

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
    pub const FEEDBACK: u8 = 11; // cliente → host: informe de red cada ~100 ms
    pub const AUDIO: u8 = 13; // host → cliente: [seq u32][len u16][opus][opus anterior]
    pub const PAD: u8 = 14; // cliente → host: estado de un mando (PadState)
    pub const RFI_REQ: u8 = 42; // cliente → host: [primer frame perdido u32][intento u8] → seguir sin él (sin keyframe)
    pub const RUMBLE: u8 = 15; // host → cliente: [mando, motor grande, motor pequeño]
    pub const MIC: u8 = 16; // cliente → host: micrófono (mismo formato que AUDIO)
    pub const LIBRARY_REQ: u8 = 17; // cliente → host: pide la biblioteca
    pub const LIBRARY: u8 = 18; // host → cliente: trozo de la biblioteca (library::split)
    pub const GAME: u8 = 19; // cliente → host: [petición u32][acción][id del juego]
    pub const GAME_STATUS: u8 = 20; // host → cliente: [última petición atendida u32][GameStatus JSON]
    pub const COVER_REQ: u8 = 21; // cliente → host: id del juego
    pub const COVER: u8 = 22; // host → cliente: trozo de carátula (library::split_blob)
    pub const POWER: u8 = 24; // cliente → host: [1 apagar · 2 reiniciar · 3 suspender] (con permiso)
    pub const HOSTINFO: u8 = 25; // host → cliente: JSON {macs} (para encenderlo a distancia)
    pub const CLIPBOARD: u8 = 26; // los dos sentidos: texto del portapapeles (split_blob)
    pub const FILE_META: u8 = 27; // cliente → host: JSON {id, name, size, chunks}
    pub const FILE: u8 = 28; // cliente → host: [id u32][índice u32][datos]
    pub const ROOM: u8 = 31; // host → cliente: estado de la partida compartida (room::RoomView JSON)
    pub const ROOM_CMD: u8 = 32; // cliente → host: orden sobre la partida (room::RoomCmd JSON)
    pub const ROOM_ASK: u8 = 33; // host → admin: alguien pide unirse (JSON {id, user, device})
    pub const NOTICE: u8 = 34;
    pub const CHAT: u8 = 36; // los dos sentidos: texto del chat de la partida (C→H texto; H→C JSON {seq, from, text})
    pub const ROOM_PART: u8 = 41; // host → cliente: estado de la sala troceado (split_blob, id "sala") cuando no cabe en un paquete
    pub const CLIENT_STATS: u8 = 40; // cliente → host: texto de lo que ve el PC1 cada ~10 s (va al registro del PC2)
    pub const QUALITY: u8 = 39; // cliente → host: calidad pedida a mitad de partida (calidad::Want::encode)
    pub const CONTROLS: u8 = 38; // cliente → host: controles del jugador para el juego (controls::Msg::encode)
    pub const VOICE: u8 = 37; // los dos sentidos: voz de la partida (C→H paquete Opus; H→C [id u32][paquete])
    pub const INVITE: u8 = 35; // host → cliente: invitación o código creado (JSON {kind, to, token, join}) // host → cliente: aviso de texto para enseñar (no corta la sesión)
    pub const MOUSECFG: u8 = 30; // cliente → host: [velocidad 1-20, umbral1, umbral2, aceleración] del ratón del PC1
    pub const FILE_ACK: u8 = 29; // host → cliente: [id u32][base u32][n u16][mapa de bits] o [id][u32::MAX] = completo
    pub const PROFILE: u8 = 23; // los dos sentidos: perfil (split_blob: id = nombre, datos = foto PNG)
    pub const VIEW: u8 = 12; // cliente → host: [monitor (VIEW_DEFAULT / VIEW_ALL / índice), estirar (0 auto, 1 sí, 2 no)]
    pub const RELAY: u8 = 43; // los dos sentidos: reenvío de vídeo entre invitados (JSON net::RelayMsg)
    pub const VIDEO_G: u8 = 44; // host → reenviador → seguidores: vídeo cifrado con la clave del grupo
    pub const SKEL: u8 = 45; // host → cliente: esqueleto (imagen pequeña) de una captura + copia del anterior (net::Skel)
    pub const SKEL_KEY: u8 = 46; // cliente → host: se rompió la cadena del esqueleto: mandar una imagen clave
    pub const ORDER: u8 = 47; // cliente → host: [número u32][tipo u8][datos]: ROOM_CMD o CHAT que se repite hasta confirmarse (ordenes.rs)
    pub const ORDER_ACK: u8 = 48; // host → cliente: [número u32]
    pub const TILE: u8 = 49; // host → cliente: losetas (losetas.rs)
    pub const TILE_STATE: u8 = 50; // host → cliente: qué losetas siguen valiendo
    pub const TILE_ACK: u8 = 51; // cliente → host: losetas recibidas
    pub const CURSOR: u8 = 10; // cliente → host: [1] dibujar el cursor en el vídeo (modo juego) / [0] no (modo escritorio)
}

/// Sentido del tráfico: forma parte del nonce para que host y cliente nunca lo repitan.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    HostToClient = 0,
    ClientToHost = 1,
}

// ---------------------------------------------------------------- claves de sesión

/// Claves de sesión (una por sentido) derivadas del secreto de la conexión autenticada (lo envía el
/// host por el canal Noise) y del valor aleatorio que el cliente genera en cada arranque del vídeo. Así cada sesión usa claves nuevas y las secuencias pueden
/// empezar en 1 sin reutilizar jamás un nonce con la misma clave.
pub fn session_keys(base_key: &[u8; 32], client_random: &[u8; 32]) -> SessionKeys {
    let derive = |label: &[u8]| -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"puente-f1-session-v1");
        h.update(base_key);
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
    /// Secuencia del último paquete aceptado (el cliente cuenta pérdidas con los huecos).
    pub last_seq: u64,
}

impl Crypto {
    pub fn new(key: &[u8; 32], tx_dir: Dir) -> Self {
        Self {
            aead: ChaCha20Poly1305::new(key.into()),
            tx_dir,
            tx_seq: 0,
            replay: ReplayWindow::default(),
            last_seq: 0,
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
        // Nunca cerrar el programa por un paquete demasiado grande: se descarta (datagrama vacío,
        // que `Transport::send` no envía) y queda en el registro.
        if prefix.len() + payload.len() > MAX_PAYLOAD {
            tracing::error!("paquete de tipo {kind} demasiado grande ({} > {MAX_PAYLOAD} bytes): no se envía", prefix.len() + payload.len());
            out.clear();
            return 0;
        }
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
        self.last_seq = seq;
        Some((kind, body))
    }
}

/// Ventana anti-repetición de 1024 posiciones (tolera el desorden de una Wi-Fi).
#[derive(Default)]
struct ReplayWindow {
    max: u64,
    bits: [u64; 16],
}

impl ReplayWindow {
    const SIZE: u64 = 1024;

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
                self.bits = [0; 16];
            } else {
                // desplazar el bitset `shift` posiciones (bit 0 = max)
                // (palabra a palabra: se hace con cada paquete que llega)
                let mut new = [0u64; 16];
                let (w, b) = ((shift / 64) as usize, (shift % 64) as u32);
                for j in w..16 {
                    new[j] = self.bits[j - w] << b;
                    if b > 0 && j > w {
                        new[j] |= self.bits[j - w - 1] >> (64 - b);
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
    /// Compilación de Puente del PC1 (si es más nueva, el PC2 se actualiza en cuanto pueda).
    #[serde(default)]
    pub build: u32,
    /// Distribución de teclado del PC1 (KLID de Windows, «0000040A»): el PC2 la usa mientras tanto.
    #[serde(default)]
    pub kbd: String,
    /// Sabe reenviar el vídeo a otros invitados (y recibirlo de ellos).
    #[serde(default)]
    pub relay: bool,
    /// Sabe recibir el esqueleto (prototipo «Esqueleto y Detalle», opción oculta).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skel: bool,
    /// Prototipo «nitidez» (opción oculta): menos encogido con mala red e imágenes de tamaño más libre.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sharp: bool,
    /// Sabe poner losetas (losetas.rs; va con la nitidez).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tiles: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub codec: String,
    pub encoder: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    /// Versión del protocolo del host (las versiones antiguas no la mandan → 0).
    #[serde(default)]
    pub version: u32,
    /// El host sabe recuperar pérdidas sin keyframe (RFI_REQ).
    #[serde(default)]
    pub rfi: bool,
    /// Caudal del esqueleto que se manda a este cliente (0 = sin esqueleto).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skel_kbps: u32,
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}

// ---------------------------------------------------------------- esqueleto

/// Una imagen del esqueleto: la versión pequeña (≈480×270) de una captura, codificada aparte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkelFrame {
    /// Momento de captura (reloj del host): es el mismo que lleva el detalle de esa captura, y así
    /// se emparejan.
    pub capture_us: u64,
    /// Numeración propia del esqueleto (para ver si falta alguno).
    pub id: u32,
    pub key: bool,
    pub data: Vec<u8>,
}

const SKEL_HEAD: usize = 8 + 4 + 1 + 2;

impl SkelFrame {
    fn put(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.capture_us.to_le_bytes());
        out.extend_from_slice(&self.id.to_le_bytes());
        out.push(self.key as u8);
        out.extend_from_slice(&(self.data.len() as u16).to_le_bytes());
        out.extend_from_slice(&self.data);
    }

    fn get(b: &[u8]) -> Option<(Self, usize)> {
        let h = b.get(..SKEL_HEAD)?;
        let len = u16::from_le_bytes([h[13], h[14]]) as usize;
        let data = b.get(SKEL_HEAD..SKEL_HEAD + len)?.to_vec();
        let f = SkelFrame {
            capture_us: u64::from_le_bytes(h[..8].try_into().ok()?),
            id: u32::from_le_bytes(h[8..12].try_into().ok()?),
            key: h[12] != 0,
            data,
        };
        Some((f, SKEL_HEAD + len))
    }
}

/// Paquetes `kind::SKEL` de una imagen del esqueleto: `[0][SkelFrame][copia]`, con la copia de la
/// anterior detrás si cabe (así perder un paquete suelto no deja hueco). Si la imagen no cabe en un
/// paquete (imágenes clave), va troceada: `[1][id u32][trozo u8][de u8][trozo del SkelFrame]`.
///
/// Si la copia de la anterior no cabe, va aparte y ANTES (entera o troceada): cada imagen viaja dos
/// veces, separadas una imagen en el tiempo (una racha corta de pérdidas no se lleva las dos). Va
/// antes para no mezclar sus trozos con los de la actual en el receptor.
pub fn skel_packets(cur: &SkelFrame, prev: Option<&SkelFrame>) -> Vec<Vec<u8>> {
    let mut one = Vec::with_capacity(MAX_PAYLOAD);
    one.push(0);
    cur.put(&mut one);
    if one.len() <= MAX_PAYLOAD
        && let Some(p) = prev
        && one.len() + SKEL_HEAD + p.data.len() <= MAX_PAYLOAD
    {
        p.put(&mut one);
        return vec![one];
    }
    let mut out = prev.map(|p| skel_alone(p)).unwrap_or_default();
    out.extend(skel_alone(cur));
    out
}

/// Caudal que hay que pedirle al codificador del esqueleto para que salgan `kbps` de verdad: él
/// reparte como si llegaran siempre `fps` imágenes, y un juego a 30 (o la red a media velocidad)
/// dejaba el esqueleto a la mitad. Tope: que cada imagen quepa en un paquete (su copia, en otro).
pub fn skel_enc_kbps(kbps: u32, fps: u32, real_fps: f64) -> u32 {
    let fps = fps.max(1) as f64;
    let top = (MAX_PAYLOAD - 100) as f64 * 8.0 * fps / 1000.0;
    (kbps as f64 * fps / real_fps.clamp(5.0, 240.0)).min(top).round() as u32
}

/// Una imagen sola: en un paquete si cabe; si no, troceada.
fn skel_alone(cur: &SkelFrame) -> Vec<Vec<u8>> {
    let mut one = Vec::with_capacity(MAX_PAYLOAD);
    one.push(0);
    cur.put(&mut one);
    if one.len() <= MAX_PAYLOAD {
        return vec![one];
    }
    let body = &one[1..];
    let chunk = MAX_PAYLOAD - 7;
    let n = body.len().div_ceil(chunk);
    body.chunks(chunk)
        .enumerate()
        .map(|(i, c)| {
            let mut p = vec![1];
            p.extend_from_slice(&cur.id.to_le_bytes());
            p.extend_from_slice(&[i as u8, n as u8]);
            p.extend_from_slice(c);
            p
        })
        .collect()
}

/// Junta los paquetes del esqueleto (el anfitrión manda las imágenes clave troceadas).
#[derive(Default)]
pub struct SkelReceiver {
    parts: Vec<Option<Vec<u8>>>,
    parts_id: u32,
    last_id: Option<u32>,
}

impl SkelReceiver {
    /// Imágenes nuevas que trae el paquete, de la más vieja a la más nueva (sin repetidas).
    pub fn push(&mut self, payload: &[u8]) -> Vec<SkelFrame> {
        let mut found = Vec::new();
        if payload.first() == Some(&1) && payload.len() > 7 {
            let id = u32::from_le_bytes(payload[1..5].try_into().unwrap());
            let (i, n) = (payload[5] as usize, payload[6] as usize);
            if self.parts.len() != n || self.parts_id != id {
                self.parts = vec![None; n];
                self.parts_id = id;
            }
            if i < n {
                self.parts[i] = Some(payload[7..].to_vec());
            }
            if !self.parts.is_empty() && self.parts.iter().all(|p| p.is_some()) {
                let all: Vec<u8> = self.parts.drain(..).flatten().flatten().collect();
                if let Some((f, _)) = SkelFrame::get(&all) {
                    found.push(f);
                }
            }
        } else if payload.first() == Some(&0) {
            let mut at = 1;
            while let Some((f, used)) = payload.get(at..).and_then(SkelFrame::get) {
                found.push(f);
                at += used;
            }
            found.reverse(); // (la copia del anterior va detrás)
        }
        found.retain(|f| self.last_id.is_none_or(|l| f.id.wrapping_sub(l) as i32 > 0));
        if let Some(f) = found.last() {
            self.last_id = Some(f.id);
        }
        found
    }

    /// Última imagen recibida (para saber si falta alguna).
    pub fn last_id(&self) -> Option<u32> {
        self.last_id
    }
}

/// Estado completo de un mando (formato Xbox/XInput). Se manda entero en cada cambio y cada
/// 100 ms aunque no cambie: si se pierde un paquete, el siguiente lo corrige.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PadState {
    /// 0..3
    pub slot: u8,
    pub connected: bool,
    /// Botones XInput (A=0x1000, B=0x2000, X=0x4000, Y=0x8000, cruceta, etc.).
    pub buttons: u16,
    pub lt: u8,
    pub rt: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

pub const MAX_PADS: usize = 4;

impl PadState {
    pub fn encode(&self) -> [u8; 14] {
        let mut b = [0u8; 14];
        b[0] = self.slot;
        b[1] = self.connected as u8;
        b[2..4].copy_from_slice(&self.buttons.to_le_bytes());
        b[4] = self.lt;
        b[5] = self.rt;
        b[6..8].copy_from_slice(&self.lx.to_le_bytes());
        b[8..10].copy_from_slice(&self.ly.to_le_bytes());
        b[10..12].copy_from_slice(&self.rx.to_le_bytes());
        b[12..14].copy_from_slice(&self.ry.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < 14 || b[0] as usize >= MAX_PADS {
            return None;
        }
        let i = |o: usize| i16::from_le_bytes([b[o], b[o + 1]]);
        Some(Self {
            slot: b[0],
            connected: b[1] & 1 != 0,
            buttons: u16::from_le_bytes([b[2], b[3]]),
            lt: b[4],
            rt: b[5],
            lx: i(6),
            ly: i(8),
            rx: i(10),
            ry: i(12),
        })
    }
}

/// Valores especiales del monitor en VIEW.
pub const VIEW_DEFAULT: u8 = 254; // el que se eligió al arrancar el host
pub const VIEW_ALL: u8 = 255; // todos juntos

/// Súbela cada vez que cambie el formato de los paquetes: PC1 y PC2 deben tener la misma.
pub const PROTO_VERSION: u32 = 2;

pub const VERSION_MISMATCH: &str = "PC1 y PC2 tienen versiones distintas de Bridge;Gate: se actualizan solas (el PC2 en unos minutos si nadie juega); si no, cierra y abre Bridge;Gate en los dos PCs";

// ---------------------------------------------------------------- vídeo: fragmentación + FEC

/// Cabecera de fragmento de vídeo (dentro de la parte cifrada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FragHeader {
    pub frame_id: u32,
    /// 0..data_shards = datos; data_shards.. = paridad Reed-Solomon.
    pub index: u16,
    pub data_shards: u16,
    pub parity_shards: u16,
    pub flags: u8,
    /// Longitud real del frame (el último trozo de datos va relleno con ceros).
    pub frame_len: u32,
    /// Momento de captura en el reloj del host (µs).
    pub capture_us: u64,
    /// Lo que tardó la conversión + codificación (µs).
    pub encode_us: u32,
    /// Momento en que este paquete salió de verdad (reloj del host, µs). Lo pone el pacer al enviar:
    /// así el receptor mide solo el retraso de la RED, sin la espera en el host.
    pub send_us: u64,
}

/// Posición de `send_us` dentro de la cabecera (el pacer la rellena justo antes de enviar).
pub const SEND_US_OFFSET: usize = 27;
pub const FRAG_HEADER: usize = 4 + 2 + 2 + 2 + 1 + 4 + 8 + 4 + 8;

/// Reloj monótono en µs (cada PC el suyo; solo se comparan diferencias).
pub fn mono_us() -> u64 {
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64
}
/// Retraso de cola visto por el cliente: cuánto más tardan ahora los paquetes que el mínimo
/// de los últimos ~10-20 s. No hace falta sincronizar relojes: el desfase entre PCs es
/// constante y se cancela. Lo usan todos los clientes (y el simulador) para el control de ritmo.
#[derive(Default)]
pub struct QueueDelay {
    min_cur: Option<i64>,
    min_prev: Option<i64>,
    window_start_us: Option<u64>,
    sum: i64,
    n: i64,
    /// Último paquete: llegada y salida.
    last: Option<(u64, u64)>,
    /// Hasta cuándo lo que llega es lo retenido por una pausa, y el menor retraso de eso.
    held_until_us: u64,
    held_low: Option<i64>,
}

impl QueueDelay {
    const WINDOW_US: u64 = 10_000_000;
    /// Silencio (de más, sobre lo que tardó el PC2 en mandar) que es una pausa de la radio.
    const PAUSE_US: i64 = 30_000;
    /// Lo que se le da para soltar lo retenido.
    const DRAIN_US: u64 = 60_000;

    /// Cada paquete de vídeo: llegada (reloj del cliente) y salida real (reloj del host, `send_us`).
    pub fn on_packet(&mut self, now_client_us: u64, sent_host_us: u64) {
        if sent_host_us == 0 {
            return; // trozo sin hora de salida (no pasó por el pacer)
        }
        let rel = now_client_us as i64 - sent_host_us as i64;
        if self.window_start_us.is_none_or(|t| now_client_us.saturating_sub(t) > Self::WINDOW_US) {
            self.min_prev = self.min_cur;
            self.min_cur = None;
            self.window_start_us = Some(now_client_us);
        }
        self.min_cur = Some(self.min_cur.map_or(rel, |m| m.min(rel)));
        // Pausa de la radio (el punto de acceso de un móvil se va ~150 ms a mirar otros canales, varias
        // veces seguidas, y luego lo suelta todo de golpe): ni un paquete en un rato aunque el PC2
        // seguía mandando. No es falta de ancho de banda (con la red saturada siguen llegando, tarde):
        // de lo retenido solo cuenta el menor retraso, que dice si la cola se ha vaciado. Sin esto se
        // bajaba de 6 Mbps y 720p a 0,5 y 360p con la red casi vacía.
        if let Some((arr, sent)) = self.last
            && (now_client_us as i64 - arr as i64) - (sent_host_us as i64 - sent as i64).max(0) > Self::PAUSE_US
        {
            self.held_until_us = now_client_us + Self::DRAIN_US;
        }
        self.last = Some((now_client_us, sent_host_us));
        if now_client_us < self.held_until_us {
            self.held_low = Some(self.held_low.map_or(rel, |m| m.min(rel)));
            return;
        }
        self.sum += rel;
        self.n += 1;
    }

    /// Atajo: lee `send_us` de un paquete de vídeo y lo apunta.
    pub fn on_video(&mut self, now_client_us: u64, payload: &[u8]) {
        if let Some((h, _)) = FragHeader::read(payload) {
            self.on_packet(now_client_us, h.send_us);
        }
    }

    /// Media del intervalo menos el mínimo reciente, en µs (y reinicia la media).
    pub fn take_queue_delay_us(&mut self) -> u32 {
        let base = match (self.min_cur, self.min_prev) {
            (Some(a), Some(b)) => a.min(b),
            (Some(a), None) => a,
            _ => return 0,
        };
        let held = self.held_low.take();
        if self.n == 0 {
            return held.map_or(0, |h| (h - base).clamp(0, u32::MAX as i64) as u32);
        }
        let avg = self.sum / self.n;
        self.sum = 0;
        self.n = 0;
        (avg - base).clamp(0, u32::MAX as i64) as u32
    }
}

/// Medida del vídeo que se ve de verdad (autoprueba / prueba cruzada): latencia captura→pantalla
/// por percentiles y tirones (huecos > 100 ms entre imágenes, como en el banco de simred).
#[derive(Default)]
pub struct VideoMeter {
    lat_us: Vec<u32>,
    first_us: Option<u64>,
    last_us: Option<u64>,
    frames: u64,
    stalls: u32,
    frozen_us: u64,
    max_gap_us: u64,
}

impl VideoMeter {
    /// Una imagen presentada: ahora (reloj local) y su latencia captura→pantalla si se sabe.
    pub fn frame(&mut self, now_us: u64, e2e_us: Option<i64>) {
        if let Some(prev) = self.last_us {
            let gap = now_us.saturating_sub(prev);
            self.max_gap_us = self.max_gap_us.max(gap);
            if gap > 100_000 {
                self.stalls += 1;
                self.frozen_us += gap;
            }
        }
        self.first_us.get_or_insert(now_us);
        self.last_us = Some(now_us);
        self.frames += 1;
        if let Some(l) = e2e_us.filter(|l| (0..2_000_000).contains(l)) {
            self.lat_us.push(l as u32);
        }
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Percentil (0..1) de la latencia en ms.
    pub fn lat_ms(&self, q: f64) -> Option<f64> {
        if self.lat_us.is_empty() {
            return None;
        }
        let mut v = self.lat_us.clone();
        v.sort_unstable();
        let i = ((v.len() - 1) as f64 * q).round() as usize;
        Some(v[i] as f64 / 1000.0)
    }

    pub fn report(&self) -> String {
        let secs = match (self.first_us, self.last_us) {
            (Some(a), Some(b)) if b > a => (b - a) as f64 / 1e6,
            _ => 0.0,
        };
        let fps = if secs > 0.0 { (self.frames.saturating_sub(1)) as f64 / secs } else { 0.0 };
        let lat = match (self.lat_ms(0.5), self.lat_ms(0.95), self.lat_ms(0.99)) {
            (Some(a), Some(b), Some(c)) => format!("latencia p50 {a:.0} · p95 {b:.0} · p99 {c:.0} ms"),
            _ => "latencia sin medir".into(),
        };
        format!(
            "{secs:.0} s · {fps:.1} fps · {lat} · {} tirones (>100 ms), congelado {:.1} s · hueco máx {:.0} ms",
            self.stalls,
            self.frozen_us as f64 / 1e6,
            self.max_gap_us as f64 / 1000.0
        )
    }
}

/// Tamaño de cada trozo (Reed-Solomon exige un tamaño par e igual para todos).
pub const SHARD: usize = (MAX_PAYLOAD - FRAG_HEADER) & !1;
pub const FLAG_KEY: u8 = 1;
/// Frame que ya no usa los perdidos que pidió el cliente con RFI_REQ: se puede decodificar.
pub const FLAG_RECOVERY: u8 = 2;

impl FragHeader {
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.frame_id.to_le_bytes());
        out.extend_from_slice(&self.index.to_le_bytes());
        out.extend_from_slice(&self.data_shards.to_le_bytes());
        out.extend_from_slice(&self.parity_shards.to_le_bytes());
        out.push(self.flags);
        out.extend_from_slice(&self.frame_len.to_le_bytes());
        out.extend_from_slice(&self.capture_us.to_le_bytes());
        out.extend_from_slice(&self.encode_us.to_le_bytes());
        out.extend_from_slice(&self.send_us.to_le_bytes());
    }

    pub fn read(b: &[u8]) -> Option<(Self, &[u8])> {
        if b.len() < FRAG_HEADER {
            return None;
        }
        let u16_at = |o: usize| u16::from_le_bytes(b[o..o + 2].try_into().unwrap());
        let h = Self {
            frame_id: u32::from_le_bytes(b[0..4].try_into().unwrap()),
            index: u16_at(4),
            data_shards: u16_at(6),
            parity_shards: u16_at(8),
            flags: b[10],
            frame_len: u32::from_le_bytes(b[11..15].try_into().unwrap()),
            capture_us: u64::from_le_bytes(b[15..23].try_into().unwrap()),
            encode_us: u32::from_le_bytes(b[23..27].try_into().unwrap()),
            send_us: u64::from_le_bytes(b[27..35].try_into().unwrap()),
        };
        let total = h.data_shards as usize + h.parity_shards as usize;
        if h.data_shards == 0 || h.index as usize >= total || h.frame_len as usize > h.data_shards as usize * SHARD {
            return None;
        }
        let shard = &b[FRAG_HEADER..];
        if shard.len() != SHARD {
            return None;
        }
        Some((h, shard))
    }
}

/// Parte un frame codificado en trozos de datos + `fec_pct` % de trozos de paridad (mínimo 1 si
/// `fec_pct` > 0). Con que lleguen tantos trozos cualesquiera como trozos de datos haya, el frame
/// se reconstruye entero.
pub fn fragment(frame_id: u32, key: bool, capture_us: u64, encode_us: u32, data: &[u8], fec_pct: u32) -> Vec<Vec<u8>> {
    fragment_min(frame_id, if key { FLAG_KEY } else { 0 }, capture_us, encode_us, data, fec_pct, 0)
}

/// Como `fragment`, pero con al menos `min_parity` trozos de paridad (sin pasar de los de datos):
/// una ráfaga de N pérdidas seguidas se come N trozos del mismo frame, da igual su tamaño.
pub fn fragment_min(frame_id: u32, flags: u8, capture_us: u64, encode_us: u32, data: &[u8], fec_pct: u32, min_parity: usize) -> Vec<Vec<u8>> {
    let k = data.len().div_ceil(SHARD).max(1);
    let m = if fec_pct == 0 { 0 } else { (k * fec_pct as usize).div_ceil(100).max(1).max(min_parity.min(k)) };
    assert!(k + m <= u16::MAX as usize, "frame demasiado grande");
    let mut shards: Vec<Vec<u8>> = (0..k)
        .map(|i| {
            let mut s = data[(i * SHARD).min(data.len())..((i + 1) * SHARD).min(data.len())].to_vec();
            s.resize(SHARD, 0);
            s
        })
        .collect();
    if m > 0 {
        match reed_solomon_simd::encode(k, m, &shards) {
            Ok(parity) => shards.extend(parity),
            Err(_) => {} // combinación no soportada (no debería pasar): sin paridad
        }
    }
    let m = shards.len() - k;
    shards
        .into_iter()
        .enumerate()
        .map(|(i, shard)| {
            let mut p = Vec::with_capacity(FRAG_HEADER + SHARD);
            FragHeader {
                frame_id,
                index: i as u16,
                data_shards: k as u16,
                parity_shards: m as u16,
                flags,
                frame_len: data.len() as u32,
                capture_us,
                encode_us,
                send_us: 0,
            }
            .write(&mut p);
            p.extend_from_slice(&shard);
            p
        })
        .collect()
}

/// Frame completo listo para decodificar.
#[derive(Debug)]
#[allow(dead_code)] // id/key: diagnóstico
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
    /// Se ha perdido algún frame (ni con FEC): hay que descartar hasta el próximo keyframe y pedir uno.
    Loss,
}

struct Partial {
    k: usize,
    m: usize,
    got: usize,
    key: bool,
    recovery: bool,
    frame_len: usize,
    capture_us: u64,
    encode_us: u32,
    shards: Vec<Option<Vec<u8>>>,
}

impl Partial {
    /// Intenta reconstruir el frame (con FEC si faltan trozos de datos). Devuelve (datos, recuperados).
    fn rebuild(&mut self) -> Option<(Vec<u8>, usize)> {
        if self.got < self.k {
            return None;
        }
        let missing: Vec<usize> = (0..self.k).filter(|&i| self.shards[i].is_none()).collect();
        if !missing.is_empty() {
            let originals = (0..self.k).filter_map(|i| self.shards[i].as_ref().map(|s| (i, s)));
            let recovery = (0..self.m).filter_map(|j| self.shards[self.k + j].as_ref().map(|s| (j, s)));
            let restored = reed_solomon_simd::decode(self.k, self.m, originals, recovery).ok()?;
            for (i, s) in restored {
                self.shards[i] = Some(s);
            }
        }
        let mut data = Vec::with_capacity(self.k * SHARD);
        for i in 0..self.k {
            data.extend_from_slice(self.shards[i].as_ref()?);
        }
        data.truncate(self.frame_len);
        Some((data, missing.len()))
    }
}

/// Reensambla fragmentos y recupera pérdidas con la paridad Reed-Solomon.
pub struct Reassembler {
    partial: BTreeMap<u32, Partial>,
    last_done: Option<u32>,
    waiting_key: bool,
    /// El host sabe recuperar sin keyframe (Config.rfi).
    pub rfi: bool,
    /// Primer frame perdido desde que se espera (para RFI_REQ).
    first_lost: Option<u32>,
    /// Vale un frame de recuperación posterior a este (el último visto al pedirla).
    recovery_after: Option<u32>,
    pub ready: VecDeque<Frame>,
    pub frames_lost: u64,
    /// Frames que se salvaron gracias al FEC.
    pub fec_recovered: u64,
}

impl Reassembler {
    /// Otra vez desde cero (cambia de dónde llega el vídeo): espera un keyframe.
    pub fn restart(&mut self) {
        let rfi = self.rfi;
        let (lost, fec) = (self.frames_lost, self.fec_recovered);
        *self = Self { rfi, frames_lost: lost, fec_recovered: fec, ..Default::default() };
    }
}

impl Default for Reassembler {
    fn default() -> Self {
        Self {
            partial: BTreeMap::new(),
            last_done: None,
            waiting_key: true, // hasta el primer keyframe no se puede decodificar nada
            rfi: false,
            first_lost: None,
            recovery_after: None,
            ready: VecDeque::new(),
            frames_lost: 0,
            fec_recovered: 0,
        }
    }
}

impl Reassembler {
    pub fn push(&mut self, payload: &[u8]) -> Reassembled {
        let Some((h, shard)) = FragHeader::read(payload) else {
            return Reassembled::Nothing;
        };
        if self.last_done.is_some_and(|d| !newer(h.frame_id, d)) {
            return Reassembled::Nothing; // frame ya entregado (o antiguo): sobran trozos de paridad
        }
        let (k, m) = (h.data_shards as usize, h.parity_shards as usize);
        let p = self.partial.entry(h.frame_id).or_insert_with(|| Partial {
            k,
            m,
            got: 0,
            key: h.flags & FLAG_KEY != 0,
            recovery: h.flags & FLAG_RECOVERY != 0,
            frame_len: h.frame_len as usize,
            capture_us: h.capture_us,
            encode_us: h.encode_us,
            shards: vec![None; k + m],
        });
        if p.k != k || p.m != m || p.shards[h.index as usize].is_some() {
            return Reassembled::Nothing;
        }
        p.shards[h.index as usize] = Some(shard.to_vec());
        p.got += 1;
        let Some((data, recovered)) = p.rebuild() else {
            // Si se acumulan demasiados frames incompletos, el más viejo ya no llegará.
            if self.partial.len() > 6 {
                let oldest = *self.partial.keys().next().unwrap();
                self.partial.remove(&oldest);
                self.frames_lost += 1;
                self.mark_lost(oldest);
                return Reassembled::Loss;
            }
            return Reassembled::Nothing;
        };
        let p = self.partial.remove(&h.frame_id).unwrap();
        if recovered > 0 {
            self.fec_recovered += 1;
        }
        // ¿Quedan frames anteriores sin completar, o hay un hueco de IDs? → pérdida.
        let older: Vec<u32> = self.partial.keys().copied().filter(|&id| newer(h.frame_id, id)).collect();
        let gap = self.last_done.is_some_and(|d| h.frame_id != d.wrapping_add(1));
        let lost = !older.is_empty() || gap;
        for id in &older {
            self.partial.remove(id);
        }
        if lost {
            self.frames_lost += older.len().max(1) as u64;
            let first = older.iter().copied().chain(self.last_done.filter(|_| gap).map(|d| d.wrapping_add(1))).min_by(|a, b| if newer(*a, *b) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less });
            self.mark_lost(first.unwrap_or(h.frame_id));
        }
        self.last_done = Some(h.frame_id);

        // Recuperación sin keyframe: el host ha dejado de usar los frames perdidos.
        // (lo perdido justo antes da igual: el de recuperación solo usa frames anteriores al primer perdido)
        let recovered = self.waiting_key && p.recovery && self.rfi && self.recovery_after.is_some_and(|a| newer(h.frame_id, a));
        if self.waiting_key && !p.key && !recovered {
            return if lost { Reassembled::Loss } else { Reassembled::Nothing };
        }
        if p.key || recovered {
            self.waiting_key = false;
            self.first_lost = None;
            self.recovery_after = None;
        }
        self.ready.push_back(Frame { id: h.frame_id, key: p.key, capture_us: p.capture_us, encode_us: p.encode_us, data });
        Reassembled::Frame
    }

    pub fn waiting_key(&self) -> bool {
        self.waiting_key
    }

    fn mark_lost(&mut self, id: u32) {
        // (si ya se esperaba —p. ej. el keyframe inicial—, se mantiene lo que hubiera)
        if !self.waiting_key {
            self.first_lost = Some(id);
        }
        self.waiting_key = true;
    }

    /// Primer frame perdido de esta espera (None si se espera el keyframe inicial).
    pub fn first_lost(&self) -> Option<u32> {
        self.first_lost
    }

    /// Al pedir la recuperación: solo valdrá un frame posterior a lo ya visto.
    pub fn arm_recovery(&mut self) {
        self.recovery_after = self.last_done;
    }
}

/// Qué pedirle al host cuando se ha perdido vídeo.
#[derive(Debug, PartialEq, Eq)]
pub enum Ask {
    Nothing,
    /// RFI_REQ: [primer perdido][intento]
    Rfi(u32, u8),
    Idr,
}

/// Decide entre recuperar sin keyframe (rápido y sin pico) o pedir un keyframe (si el host no
/// sabe, o si la recuperación no llega en 1 s).
#[derive(Default)]
pub struct Recovery {
    /// (primer perdido, intentos, inicio ms, último envío ms)
    ep: Option<(u32, u8, u64, u64)>,
    last_idr_ms: Option<u64>,
}

impl Recovery {
    pub fn poll(&mut self, r: &mut Reassembler, now_ms: u64) -> Ask {
        if !r.waiting_key() {
            self.ep = None;
            return Ask::Nothing;
        }
        if r.rfi
            && let Some(f) = r.first_lost()
        {
            if self.ep.is_none_or(|e| e.0 != f) {
                self.ep = Some((f, 0, now_ms, 0));
                r.arm_recovery();
            }
            let e = self.ep.as_mut().unwrap();
            if now_ms - e.2 < 1000 {
                if e.1 == 0 || now_ms - e.3 >= 120 {
                    e.1 = e.1.saturating_add(1);
                    e.3 = now_ms;
                    return Ask::Rfi(f, e.1 - 1);
                }
                return Ask::Nothing;
            }
        }
        if self.last_idr_ms.is_none_or(|t| now_ms.saturating_sub(t) >= 100) {
            self.last_idr_ms = Some(now_ms);
            return Ask::Idr;
        }
        Ask::Nothing
    }
}

/// Lo que el codificador debe dejar de usar para que quien perdió `lost` pueda seguir sin keyframe.
/// `sent`: (número, marca del codificador) de lo enviado; `dpb`: cuántas referencias guarda. None: demasiado
/// viejo. `deep` (varios que reciben los mismos paquetes, con la misma marca de recuperación): todo lo que
/// se pueda hacia atrás, por si otro de ellos perdió algo anterior y su petición aún no ha llegado.
pub fn rfi_invalid(sent: &std::collections::VecDeque<(u32, u64)>, lost: u32, last_ts: u64, dpb: u64, deep: bool) -> Option<Vec<u64>> {
    // (tiene que quedar una anterior que el que la pide aún guarde)
    let ok = |i: usize| i > 0 && last_ts.saturating_sub(sent[i - 1].1) + 1 < dpb;
    let mut i = sent.iter().position(|&(id, _)| id == lost).filter(|&i| ok(i))?;
    while deep && ok(i - 1) {
        i -= 1;
    }
    Some(sent.iter().skip(i).map(|&(_, t)| t).collect())
}

/// `a` es posterior a `b` (con vuelta de contador).
fn newer(a: u32, b: u32) -> bool {
    a != b && a.wrapping_sub(b) < u32::MAX / 2
}

// ---------------------------------------------------------------- informe de red (cliente → host)

/// Lo que ve el cliente en los últimos ~100 ms: con esto el host ajusta bitrate, resolución y FEC.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Feedback {
    pub interval_ms: u16,
    pub received: u32,
    pub lost: u32,
    pub bytes: u32,
    /// Retraso de cola estimado (µs): cuánto más tardan ahora los frames que el mínimo reciente.
    pub queue_delay_us: u32,
    pub frames_lost: u16,
    /// Racha más larga de paquetes seguidos perdidos (Wi-Fi: pérdidas en ráfaga). 0 en versiones viejas.
    pub burst: u16,
}

impl Feedback {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(20);
        v.extend_from_slice(&self.interval_ms.to_le_bytes());
        v.extend_from_slice(&self.received.to_le_bytes());
        v.extend_from_slice(&self.lost.to_le_bytes());
        v.extend_from_slice(&self.bytes.to_le_bytes());
        v.extend_from_slice(&self.queue_delay_us.to_le_bytes());
        v.extend_from_slice(&self.frames_lost.to_le_bytes());
        v.extend_from_slice(&self.burst.to_le_bytes());
        v
    }

    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < 20 {
            return None;
        }
        let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        Some(Self {
            interval_ms: u16::from_le_bytes(b[0..2].try_into().unwrap()),
            received: u32_at(2),
            lost: u32_at(6),
            bytes: u32_at(10),
            queue_delay_us: u32_at(14),
            frames_lost: u16::from_le_bytes(b[18..20].try_into().unwrap()),
            burst: if b.len() >= 22 { u16::from_le_bytes(b[20..22].try_into().unwrap()) } else { 0 },
        })
    }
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
    #[test]
    fn caudal_del_esqueleto_segun_los_fps() {
        assert_eq!(skel_enc_kbps(200, 60, 60.0), 200);
        assert_eq!(skel_enc_kbps(100, 60, 30.0), 200);
        assert_eq!(skel_enc_kbps(200, 120, 60.0), 400);
        // (el PC1 pidió más fps a mitad: el codificador sigue contando 30)
        assert_eq!(skel_enc_kbps(200, 30, 60.0), 100);
        // cada imagen cabe siempre en un paquete, por pocos fps que haya
        for (k, fps, real) in [(200, 60, 30.0), (200, 60, 1.0), (100, 30, 10.0), (200, 144, 20.0), (200, 10, 10.0)] {
            let per_frame = skel_enc_kbps(k, fps, real) as usize * 1000 / 8 / fps as usize;
            assert!(1 + SKEL_HEAD + per_frame <= MAX_PAYLOAD, "{k} {fps} {real}: {per_frame}");
        }
    }

    #[test]
    fn esqueleto_paquetes() {
        use super::*;
        let f = |id: u32, n: usize| SkelFrame { capture_us: 1000 + id as u64, id, key: false, data: vec![id as u8; n] };
        // normal: uno solo con la copia del anterior; la copia rellena un hueco y no se repite
        let mut r = SkelReceiver::default();
        assert_eq!(r.push(&skel_packets(&f(1, 400), None)[0]), vec![f(1, 400)]);
        let p3 = skel_packets(&f(3, 400), Some(&f(2, 400)));
        assert_eq!(p3.len(), 1);
        assert_eq!(r.push(&p3[0]), vec![f(2, 400), f(3, 400)]);
        assert_eq!(r.push(&p3[0]), vec![]); // repetido
        assert_eq!(r.last_id(), Some(3));
        // la copia no cabe: va aparte y antes (repetida: no sale otra vez)
        let p = skel_packets(&f(4, 900), Some(&f(3, 400)));
        assert_eq!(p.len(), 2);
        assert_eq!(r.push(&p[0]), vec![]);
        assert_eq!(r.push(&p[1]), vec![f(4, 900)]);
        // si se pierde el de la 5, la copia que va con la 6 la trae
        let p5 = skel_packets(&f(5, 900), Some(&f(4, 900)));
        let p6 = skel_packets(&f(6, 900), Some(&f(5, 900)));
        let _ = p5;
        assert_eq!(r.push(&p6[0]), vec![f(5, 900)]);
        assert_eq!(r.push(&p6[1]), vec![f(6, 900)]);
        // imagen clave grande: troceada; un trozo de otra imagen no se mezcla
        let mut k = f(7, 3000);
        k.key = true;
        let ps = skel_packets(&k, None);
        assert_eq!(ps.len(), 3);
        assert!(ps.iter().all(|p| p.len() <= MAX_PAYLOAD));
        let otra = skel_packets(&SkelFrame { id: 9, ..k.clone() }, None);
        // (la clave también viaja dos veces: con la siguiente, troceada otra vez y delante)
        assert_eq!(skel_packets(&f(8, 400), Some(&k)).len(), 4);
        assert_eq!(r.push(&ps[0]), vec![]);
        assert_eq!(r.push(&otra[1]), vec![]);
        assert_eq!(r.push(&ps[0]), vec![]);
        assert_eq!(r.push(&ps[2]), vec![]);
        assert_eq!(r.push(&ps[1]), vec![k.clone()]);
        // basura: nada
        assert_eq!(r.push(&[7, 1, 2]), vec![]);
        assert_eq!(r.push(&[0, 1, 2]), vec![]);
    }

    #[test]
    fn video_meter_percentiles_y_tirones() {
        let mut m = super::VideoMeter::default();
        assert!(m.report().contains("sin medir"));
        let mut t = 0u64;
        for i in 0..100u64 {
            t += if i == 50 { 300_000 } else { 16_000 };
            m.frame(t, Some((20_000 + i * 100) as i64));
        }
        m.frame(t + 16_000, Some(-5)); // fuera de rango: no cuenta como latencia
        assert_eq!(m.stalls, 1);
        assert_eq!(m.frozen_us, 300_000);
        assert_eq!(m.lat_ms(0.0), Some(20.0));
        assert_eq!(m.lat_ms(1.0), Some(29.9));
        assert!(m.report().contains("1 tirones"));
    }

    #[test]
    fn queue_delay_mide_sobre_el_minimo() {
        let mut q = super::QueueDelay::default();
        assert_eq!(q.take_queue_delay_us(), 0);
        // desfase de relojes enorme (+5 s): debe cancelarse
        for i in 0..10u64 {
            q.on_packet(5_000_000 + i * 1000 + 20_000, i * 1000 + 1);
        }
        assert_eq!(q.take_queue_delay_us(), 0);
        for i in 10..20u64 {
            q.on_packet(5_000_000 + i * 1000 + 20_000 + 30_000, i * 1000 + 1);
        }
        assert_eq!(q.take_queue_delay_us(), 30_000);
        q.on_packet(9_000_000, 0); // sin hora de salida: se ignora
        assert_eq!(q.take_queue_delay_us(), 0);
    }

    /// Un informe cada 100 ms de un vídeo a 30 fps y 4 paquetes por imagen; `arrive` dice cuándo
    /// llega lo que sale en cada momento. Devuelve el mayor retraso de cola informado (ms).
    fn worst_queue(arrive: impl Fn(u64) -> u64) -> u32 {
        let mut q = super::QueueDelay::default();
        let (mut worst, mut t) = (0, 100_000u64);
        for i in 0..240u64 {
            let sent = 1_000 + (i / 4) * 33_000 + (i % 4) * 1_000;
            let at = arrive(sent) + i % 4;
            while at >= t {
                worst = worst.max(q.take_queue_delay_us());
                t += 100_000;
            }
            q.on_packet(at, sent);
        }
        worst / 1000
    }

    #[test]
    fn una_pausa_de_la_radio_no_es_saturacion() {
        // 150 ms sin nada de cada 180 y luego todo de golpe (desde 0,5 s)
        let paused = |s: u64| {
            let part = s % 180_000;
            10_000 + if s > 500_000 && part < 150_000 { s - part + 150_000 } else { s }
        };
        assert!(worst_queue(paused) < 10, "{}", worst_queue(paused));
        // una red que se va quedando atrás poco a poco sí se nota
        assert!(worst_queue(|s| 10_000 + s + s.saturating_sub(500_000) / 10) > 60);
        // y una pausa tras la que lo retenido sigue llegando tarde, también
        assert!(worst_queue(|s| if s > 1_000_000 { s + 200_000 } else { s + 10_000 }) > 100);
    }

    use super::*;

    #[test]
    fn mando_ida_vuelta() {
        let p = PadState { slot: 3, connected: true, buttons: 0x1001, lt: 255, rt: 7, lx: -32768, ly: 32767, rx: -1, ry: 12 };
        assert_eq!(PadState::decode(&p.encode()), Some(p));
        let mut bad = p.encode();
        bad[0] = 4;
        assert_eq!(PadState::decode(&bad), None, "solo 4 mandos");
    }

    #[test]
    fn cifrado_ida_y_vuelta_y_repeticion() {
        let k = [7u8; 32];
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
        let mut otro = Crypto::new(&[8u8; 32], Dir::ClientToHost);
        host.seal(kind::VIDEO, b"x", &mut buf);
        assert!(otro.open(&mut buf).is_none());
        // un paquete propio reflejado (mismo sentido) → rechazado
        cli.seal(kind::INPUT, b"x", &mut buf);
        assert!(cli.open(&mut buf).is_none());
    }

    #[test]
    fn hello_con_claves_de_sesion() {
        let ck = [7u8; 32];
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

    /// Comparada con apuntar uno a uno los números vistos.
    #[test]
    fn ventana_como_una_lista() {
        let mut w = ReplayWindow::default();
        let mut seen = std::collections::HashSet::new();
        let (mut max, mut r) = (0u64, 0x1234_5678_9abc_def0u64);
        for k in 0..40_000u64 {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            let step = [1, 1, 1, 2, 63, 64, 65, 127, 128, 1023, 1024, 1025][(r % 12) as usize];
            let seq = if k % 3 == 0 { max.saturating_sub(r >> 8 & 1100).max(1) } else { max + step };
            let want = seq > max || (max - seq < ReplayWindow::SIZE && !seen.contains(&seq));
            assert_eq!(w.check(seq), want, "{seq} con máximo {max}");
            if want {
                w.mark(seq);
                seen.insert(seq);
                max = max.max(seq);
            }
        }
    }

    #[test]
    fn ventana_desorden() {
        let mut w = ReplayWindow::default();
        for s in [5, 3, 4, 1, 300, 100] {
            assert!(w.check(s), "{s}");
            w.mark(s);
        }
        assert!(!w.check(3));
        assert!(w.check(299));
        w.mark(2000);
        assert!(!w.check(300)); // fuera de la ventana (2000-300 >= 1024)
        assert!(w.check(1999));
    }

    #[test]
    fn fragmentar_y_reensamblar() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
        let frags = fragment(1, true, 99, 7, &data, 20);
        let k = 5000usize.div_ceil(SHARD);
        assert_eq!(frags.len(), k + (k * 20).div_ceil(100));
        assert!(frags.iter().all(|f| f.len() <= MAX_PAYLOAD));
        let mut r = Reassembler::default();
        // en desorden
        let mut fr = frags.clone();
        fr.reverse();
        let res: Vec<_> = fr.iter().map(|f| r.push(f)).collect();
        assert!(res.contains(&Reassembled::Frame));
        let f = r.ready.pop_front().unwrap();
        assert_eq!(f.data, data);
        assert!(f.key);
        assert_eq!((f.capture_us, f.encode_us), (99, 7));
        // duplicado tardío → ignorado
        assert_eq!(r.push(&frags[0]), Reassembled::Nothing);
    }

    #[test]
    fn fec_recupera_perdidas() {
        let data: Vec<u8> = (0..20_000u32).map(|i| (i ^ (i >> 3)) as u8).collect();
        let frags = fragment(7, false, 0, 0, &data, 30);
        let k = data.len().div_ceil(SHARD);
        let m = frags.len() - k;
        assert!(m >= 1);
        // se pierden exactamente m trozos (incluidos de datos): se recupera
        let mut r = Reassembler::default();
        r.waiting_key = false;
        for (i, f) in frags.iter().enumerate() {
            if i % 3 == 0 && i / 3 < m {
                continue;
            }
            r.push(f);
        }
        assert_eq!(r.ready.pop_front().map(|f| f.data), Some(data.clone()));
        assert_eq!(r.fec_recovered, 1);
        // se pierde uno más de la cuenta: no se puede; el siguiente frame lo delata como pérdida
        let frags = fragment(8, false, 0, 0, &data, 30);
        for f in frags.iter().skip(m + 1) {
            r.push(f);
        }
        assert!(r.ready.is_empty());
        let next = fragment(9, false, 0, 0, b"p", 30);
        let res: Vec<_> = next.iter().map(|f| r.push(f)).collect();
        assert!(res.contains(&Reassembled::Loss));
        assert!(r.waiting_key());
    }

    #[test]
    fn perdida_espera_keyframe() {
        let mut r = Reassembler::default();
        // un P-frame sin keyframe previo no sale
        assert_eq!(r.push(&fragment(1, false, 0, 0, b"p", 0)[0]), Reassembled::Nothing);
        assert_eq!(r.push(&fragment(2, true, 0, 0, b"k", 0)[0]), Reassembled::Frame);
        r.ready.clear();
        // frame 3 pierde un trozo (sin FEC); llega el 4 completo → pérdida
        let f3 = fragment(3, false, 0, 0, &[0u8; 3000], 0);
        r.push(&f3[0]);
        assert_eq!(r.push(&fragment(4, false, 0, 0, b"p", 0)[0]), Reassembled::Loss);
        assert!(r.waiting_key());
        assert_eq!(r.push(&fragment(5, false, 0, 0, b"p", 0)[0]), Reassembled::Nothing);
        assert_eq!(r.push(&fragment(6, true, 0, 0, b"k", 0)[0]), Reassembled::Frame);
        assert!(!r.waiting_key());
        assert_eq!(r.frames_lost, 1);
    }

    #[test]
    fn hueco_de_ids_es_perdida() {
        let mut r = Reassembler::default();
        r.push(&fragment(10, true, 0, 0, b"k", 10)[0]);
        // el frame 11 no llegó nunca (ni un trozo)
        assert_eq!(r.push(&fragment(12, false, 0, 0, b"p", 10)[0]), Reassembled::Loss);
    }

    #[test]
    fn feedback_ida_vuelta() {
        let f = Feedback { interval_ms: 100, received: 900, lost: 12, bytes: 1_000_000, queue_delay_us: 15_000, frames_lost: 1, burst: 3 };
        assert_eq!(Feedback::decode(&f.encode()), Some(f));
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

    #[test]
    fn recupera_sin_keyframe() {
        let mut r = Reassembler::default();
        r.rfi = true;
        let mut rec = Recovery::default();
        assert_eq!(r.push(&fragment(1, true, 0, 0, b"k", 0)[0]), Reassembled::Frame);
        assert_eq!(r.push(&fragment(2, false, 0, 0, b"p", 0)[0]), Reassembled::Frame);
        // se pierde el 3
        assert_eq!(r.push(&fragment(4, false, 0, 0, b"p", 0)[0]), Reassembled::Loss);
        assert_eq!(rec.poll(&mut r, 1000), Ask::Rfi(3, 0));
        assert_eq!(rec.poll(&mut r, 1050), Ask::Nothing);
        assert_eq!(rec.poll(&mut r, 1130), Ask::Rfi(3, 1));
        // los que salieron antes de la petición no valen (usan el 3)
        assert_eq!(r.push(&fragment(5, false, 0, 0, b"p", 0)[0]), Reassembled::Nothing);
        // un «recuperación» anterior a la petición tampoco
        assert_eq!(r.push(&fragment_min(4, FLAG_RECOVERY, 0, 0, b"p", 0, 0)[0]), Reassembled::Nothing);
        assert_eq!(r.push(&fragment_min(6, FLAG_RECOVERY, 0, 0, b"r", 0, 0)[0]), Reassembled::Frame);
        assert!(!r.waiting_key());
        assert_eq!(rec.poll(&mut r, 1200), Ask::Nothing);
        assert_eq!(r.push(&fragment(7, false, 0, 0, b"p", 0)[0]), Reassembled::Frame);
    }

    /// Dos invitados con el mismo vídeo pierden casi a la vez: el B el 4 y el A el 6, y la petición del A
    /// llega antes. Devuelve si el B ha acabado decodificando algo que se apoya en lo que no tiene.
    fn dos_pierden_a_la_vez(only_who_asked: bool, deep: bool) -> bool {
        let mut b = Reassembler { rfi: true, ..Default::default() };
        let mut rec = Recovery::default();
        let mut sent = VecDeque::new();
        let mut has = std::collections::HashSet::new(); // (lo que el B ha podido decodificar bien)
        let mut broken = false;
        let mut push = |b: &mut Reassembler, sent: &mut VecDeque<(u32, u64)>, id: u32, reference: u32, flags: u8| {
            sent.push_back((id, id as u64));
            if id == 4 {
                return; // (perdido)
            }
            if b.push(&fragment_min(id, flags, 0, 0, b"p", 0, 0)[0]) == Reassembled::Frame {
                if id == 1 || has.contains(&reference) {
                    has.insert(id);
                } else {
                    broken = true;
                }
            }
        };
        push(&mut b, &mut sent, 1, 0, FLAG_KEY);
        for id in 2..=5 {
            push(&mut b, &mut sent, id, id - 1, 0);
        }
        assert_eq!(rec.poll(&mut b, 1000), Ask::Rfi(4, 0));
        push(&mut b, &mut sent, 6, 5, 0);
        push(&mut b, &mut sent, 7, 6, 0);
        // la petición del A (perdió el 6): el 8 se apoya en la última que no se ha invalidado
        let inv = rfi_invalid(&sent, 6, 7, 16, deep).unwrap();
        let reference = inv[0] as u32 - 1;
        push(&mut b, &mut sent, 8, reference, if only_who_asked { 0 } else { FLAG_RECOVERY });
        push(&mut b, &mut sent, 9, 8, 0);
        // la del B
        let inv = rfi_invalid(&sent, 4, 9, 16, false).unwrap();
        push(&mut b, &mut sent, 10, inv[0] as u32 - 1, FLAG_RECOVERY);
        assert!(!b.waiting_key(), "al final se recupera");
        broken
    }

    #[test]
    fn la_recuperacion_de_otro_no_vale() {
        assert!(dos_pierden_a_la_vez(false, false), "como era: el B pinta sobre una imagen que no tiene");
        assert!(!dos_pierden_a_la_vez(true, false), "solo se marca a quien la pidió");
        assert!(!dos_pierden_a_la_vez(false, true), "cadena de reenvío: misma marca para todos, pero más atrás");
    }

    #[test]
    fn invalidar_deja_una_referencia_que_se_guarda() {
        let sent: VecDeque<(u32, u64)> = (1..=20).map(|i| (i + 100, i as u64)).collect();
        assert_eq!(rfi_invalid(&sent, 118, 20, 5, false), Some(vec![18, 19, 20]));
        assert_eq!(rfi_invalid(&sent, 118, 20, 6, true), Some(vec![17, 18, 19, 20]));
        assert_eq!(rfi_invalid(&sent, 110, 20, 5, false), None, "demasiado vieja");
        assert_eq!(rfi_invalid(&sent, 101, 20, 64, true), None, "no queda ninguna anterior");
    }

    #[test]
    fn sin_recuperacion_en_1s_pide_keyframe() {
        let mut r = Reassembler::default();
        r.rfi = true;
        let mut rec = Recovery::default();
        r.push(&fragment(1, true, 0, 0, b"k", 0)[0]);
        r.push(&fragment(3, false, 0, 0, b"p", 0)[0]);
        assert_eq!(rec.poll(&mut r, 0), Ask::Rfi(2, 0));
        assert_eq!(rec.poll(&mut r, 1001), Ask::Idr);
        // y sin RFI (otro codificador), keyframe directamente
        let mut r = Reassembler::default();
        let mut rec = Recovery::default();
        r.push(&fragment(1, true, 0, 0, b"k", 0)[0]);
        r.push(&fragment(3, false, 0, 0, b"p", 0)[0]);
        assert_eq!(rec.poll(&mut r, 0), Ask::Idr);
    }
}

// ---------------------------------------------------------------- reenvío entre invitados

/// Mensajes para que un invitado reenvíe el vídeo a otros (cuando la subida del host no da).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "t")]
pub enum RelayMsg {
    /// H→C: clave del vídeo del grupo (base64).
    Key { key: String },
    /// H→C: preparar el enlace `id` con otro invitado (`serve`: este reenvía; si no, recibe).
    Peer { id: u32, secret: String, serve: bool },
    /// Los dos sentidos: candidatos de red del enlace (del invitado al host y del host al otro).
    Cands { id: u32, list: Vec<String> },
    /// C→H: el enlace funciona (o no).
    Up { id: u32, ok: bool },
    /// H→C: se deja el enlace.
    Stop { id: u32 },
}
