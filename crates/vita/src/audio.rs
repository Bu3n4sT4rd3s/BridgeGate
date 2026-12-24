//! Sonido de la Vita: el audio del otro PC (Opus → altavoz con SceAudio) y el micrófono
//! (SceAudioIn → Opus), con los mismos paquetes que el cliente de PC (`app/src/portatil/audio.rs`):
//! `[secuencia u32][largo u16][paquete][paquete anterior]`, Opus 48 kHz estéreo de 10 ms.
//! Mismo colchón que en el PC: empezar con ~20 ms y no dejar pasar de ~80 ms (recorta a 30).
//! Fuera de la Vita (prueba sin pantalla, PC de pruebas) no suena nada.

pub const RATE: usize = 48_000;
pub const MS: usize = RATE / 1000;

/// Lleva la cuenta de secuencias para usar la copia del paquete anterior si se perdió uno.
#[derive(Default)]
pub struct Depacketizer {
    last: Option<u32>,
}

impl Depacketizer {
    pub fn take<'a>(&mut self, p: &'a [u8]) -> Vec<&'a [u8]> {
        if p.len() < 6 {
            return vec![];
        }
        let seq = u32::from_le_bytes(p[0..4].try_into().unwrap());
        let n = u16::from_le_bytes([p[4], p[5]]) as usize;
        let Some(cur) = p.get(6..6 + n) else { return vec![] };
        let prev = &p[6 + n..];
        let r = match self.last {
            Some(l) if seq.wrapping_sub(l) == 0 || seq.wrapping_sub(l) > u32::MAX / 2 => vec![],
            Some(l) if seq.wrapping_sub(l) == 2 && !prev.is_empty() => vec![prev, cur],
            _ => vec![cur],
        };
        if !r.is_empty() {
            self.last = Some(seq);
        }
        r
    }
}

/// `[secuencia u32][largo u16][paquete][paquete anterior]`
pub fn packetize(seq: u32, p: &[u8], prev: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(&(p.len() as u16).to_le_bytes());
    out.extend_from_slice(p);
    out.extend_from_slice(prev);
}

/// Dónde suena: el juego va al puerto principal y las voces a puertos de voz.
#[derive(Clone, Copy, PartialEq)]
pub enum Port {
    Main,
    Voice,
}

pub use imp::{Player, mic_loop};

#[cfg(not(any(target_os = "vita", target_os = "android", target_os = "ios")))]
mod imp {
    use super::Port;
    pub struct Player;
    impl Player {
        pub fn spawn(_: Port) -> Self {
            Player
        }
        pub fn push(&self, _: &[u8]) {}
    }
    pub fn mic_loop(stop: impl Fn() -> bool, _send: impl FnMut(&[u8])) {
        while !stop() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

// Android (crates/movil): AAudio + libopus.
#[cfg(target_os = "android")]
#[path = "../../movil/src/audio_android.rs"]
mod imp;

// iOS (crates/movil): AudioUnit + libopus.
#[cfg(target_os = "ios")]
#[path = "../../movil/src/audio_ios.rs"]
mod imp;

#[cfg(target_os = "vita")]
mod imp {
    use super::{Depacketizer, MS, Port, RATE, packetize};
    use std::collections::VecDeque;
    use std::ffi::c_void;
    use std::sync::mpsc;
    use tracing::{info, warn};
    use vitasdk_sys as sce;

    // libopus de VitaSDK ($VITASDK/arm-vita-eabi/lib/libopus.a)
    #[link(name = "opus", kind = "static")]
    unsafe extern "C" {
        fn opus_decoder_create(fs: i32, channels: i32, error: *mut i32) -> *mut c_void;
        fn opus_decode(st: *mut c_void, data: *const u8, len: i32, pcm: *mut i16, frame_size: i32, decode_fec: i32) -> i32;
        fn opus_decoder_destroy(st: *mut c_void);
        fn opus_encoder_create(fs: i32, channels: i32, application: i32, error: *mut i32) -> *mut c_void;
        fn opus_encode(st: *mut c_void, pcm: *const i16, frame_size: i32, data: *mut u8, max_data_bytes: i32) -> i32;
        fn opus_encoder_ctl(st: *mut c_void, request: i32, ...) -> i32;
        fn opus_encoder_destroy(st: *mut c_void);
    }
    const OPUS_APPLICATION_RESTRICTED_LOWDELAY: i32 = 2051;
    const OPUS_SET_BITRATE_REQUEST: i32 = 4002;
    const OPUS_SET_COMPLEXITY_REQUEST: i32 = 4010;

    /// Muestras por bloque del altavoz (múltiplo de 64): 256 = 5,3 ms.
    const GRAIN: usize = 256;

    struct Dec(*mut c_void);
    impl Dec {
        fn new() -> Option<Self> {
            let mut err = 0;
            // SAFETY: crea un decodificador de libopus (48 kHz estéreo).
            let d = unsafe { opus_decoder_create(RATE as i32, 2, &mut err) };
            (!d.is_null() && err == 0).then_some(Self(d))
        }
        fn decode(&mut self, pkt: &[u8], out: &mut VecDeque<i16>) {
            let mut pcm = [0i16; 120 * MS * 2];
            // SAFETY: `pcm` cabe 120 ms (el máximo de un paquete Opus).
            let n = unsafe { opus_decode(self.0, pkt.as_ptr(), pkt.len() as i32, pcm.as_mut_ptr(), (120 * MS) as i32, 0) };
            if n > 0 {
                out.extend(&pcm[..n as usize * 2]);
            }
        }
    }
    impl Drop for Dec {
        fn drop(&mut self) {
            unsafe { opus_decoder_destroy(self.0) }
        }
    }

    pub struct Player {
        tx: mpsc::SyncSender<Vec<u8>>,
    }

    impl Player {
        pub fn spawn(port: Port) -> Self {
            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(256);
            std::thread::Builder::new()
                .name("audio".into())
                .stack_size(128 * 1024)
                .spawn(move || play(port, rx))
                .expect("hilo audio");
            Self { tx }
        }
        pub fn push(&self, packet: &[u8]) {
            let _ = self.tx.try_send(packet.to_vec());
        }
    }

    fn play(port: Port, rx: mpsc::Receiver<Vec<u8>>) {
        let ty = if port == Port::Main { sce::SCE_AUDIO_OUT_PORT_TYPE_MAIN } else { sce::SCE_AUDIO_OUT_PORT_TYPE_VOICE };
        // SAFETY: SceAudio con búferes que viven todo el hilo.
        let mut p = unsafe { sce::sceAudioOutOpenPort(ty, GRAIN as i32, RATE as i32, sce::SCE_AUDIO_OUT_MODE_STEREO) };
        if p < 0 && port == Port::Main {
            // (si el principal está ocupado, uno de voz)
            p = unsafe { sce::sceAudioOutOpenPort(sce::SCE_AUDIO_OUT_PORT_TYPE_VOICE, GRAIN as i32, RATE as i32, sce::SCE_AUDIO_OUT_MODE_STEREO) };
        }
        let Some(mut dec) = Dec::new() else {
            warn!("audio: no se pudo crear el decodificador Opus (sin sonido)");
            while rx.recv().is_ok() {}
            return;
        };
        if p < 0 {
            warn!("audio: no se pudo abrir el altavoz ({p:#x}); sin sonido en esta sesión");
            while rx.recv().is_ok() {}
            return;
        }
        unsafe {
            let mut vol = [32768i32, 32768];
            sce::sceAudioOutSetVolume(p, sce::SCE_AUDIO_VOLUME_FLAG_L_CH | sce::SCE_AUDIO_VOLUME_FLAG_R_CH, vol.as_mut_ptr());
        }
        info!("audio: altavoz abierto (puerto {p:#x})");
        let mut depack = Depacketizer::default();
        let mut q: VecDeque<i16> = VecDeque::with_capacity(RATE);
        let mut buffering = true;
        let mut out = vec![0i16; GRAIN * 2];
        let mut quiet = 0u32;
        loop {
            loop {
                match rx.try_recv() {
                    Ok(pkt) => {
                        for f in depack.take(&pkt) {
                            dec.decode(f, &mut q);
                        }
                        quiet = 0;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        unsafe { sce::sceAudioOutReleasePort(p) };
                        return;
                    }
                }
            }
            // colchón: empezar con 20 ms; si pasa de 80 ms, recortar a 30
            if q.len() > 80 * MS * 2 {
                let drop = q.len() - 30 * MS * 2;
                q.drain(..drop);
            }
            if buffering && q.len() >= 20 * MS * 2 {
                buffering = false;
            }
            if !buffering && q.len() >= out.len() {
                for (o, s) in out.iter_mut().zip(q.drain(..GRAIN * 2)) {
                    *o = s;
                }
            } else {
                if !buffering && q.len() < out.len() {
                    buffering = true;
                }
                out.fill(0);
                quiet += 1;
                // (tras ~2 s sin paquetes, esperar al siguiente sin gastar CPU)
                if quiet > 400 {
                    match rx.recv() {
                        Ok(pkt) => {
                            for f in depack.take(&pkt) {
                                dec.decode(f, &mut q);
                            }
                            quiet = 0;
                        }
                        Err(_) => {
                            unsafe { sce::sceAudioOutReleasePort(p) };
                            return;
                        }
                    }
                    continue;
                }
            }
            // (bloquea hasta que hay sitio: marca el ritmo)
            unsafe { sce::sceAudioOutOutput(p, out.as_ptr() as *const c_void) };
        }
    }

    /// Micrófono de la Vita (16 kHz mono) → 48 kHz estéreo → Opus 64 kbps de 10 ms, hasta `stop()`.
    pub fn mic_loop(stop: impl Fn() -> bool, mut send: impl FnMut(&[u8])) {
        const IN_GRAIN: usize = 256;
        // SAFETY: SceAudioIn/libopus con búferes que viven toda la función.
        let port = unsafe { sce::sceAudioInOpenPort(sce::SCE_AUDIO_IN_PORT_TYPE_VOICE, IN_GRAIN as i32, 16000, sce::SCE_AUDIO_IN_PARAM_FORMAT_S16_MONO) };
        if port < 0 {
            // (se reintenta cada segundo: avisar solo la primera vez)
            static AVISADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !AVISADO.swap(true, std::sync::atomic::Ordering::Relaxed) {
                warn!("micrófono: no se pudo abrir ({port:#x})");
            }
            return;
        }
        let mut err = 0;
        let enc = unsafe { opus_encoder_create(RATE as i32, 2, OPUS_APPLICATION_RESTRICTED_LOWDELAY, &mut err) };
        if enc.is_null() || err != 0 {
            warn!("micrófono: Opus ({err})");
            unsafe { sce::sceAudioInReleasePort(port) };
            return;
        }
        unsafe {
            opus_encoder_ctl(enc, OPUS_SET_BITRATE_REQUEST, 64_000i32);
            // (la CPU de la Vita es justa: complejidad media)
            opus_encoder_ctl(enc, OPUS_SET_COMPLEXITY_REQUEST, 4i32);
        }
        info!("micrófono activado (Vita, 16 kHz → Opus 48 kHz)");
        let frame = 10 * MS * 2;
        let mut inb = [0i16; IN_GRAIN];
        let mut acc: Vec<i16> = Vec::with_capacity(frame * 4);
        let (mut seq, mut prev, mut payload, mut pkt) = (0u32, Vec::new(), Vec::with_capacity(1500), [0u8; 1000]);
        let mut last = 0i16;
        while !stop() {
            // (bloquea ~16 ms por bloque)
            if unsafe { sce::sceAudioInInput(port, inb.as_mut_ptr() as *mut c_void) } < 0 {
                break;
            }
            // ×3 con interpolación lineal y a los dos canales
            for &s in &inb {
                for k in 1..=3 {
                    let v = (last as i32 + (s as i32 - last as i32) * k / 3) as i16;
                    acc.push(v);
                    acc.push(v);
                }
                last = s;
            }
            while acc.len() >= frame {
                let n = unsafe { opus_encode(enc, acc.as_ptr(), (10 * MS) as i32, pkt.as_mut_ptr(), pkt.len() as i32) };
                acc.drain(..frame);
                if n > 0 {
                    let p = &pkt[..n as usize];
                    packetize(seq, p, &prev, &mut payload);
                    send(&payload);
                    prev = p.to_vec();
                    seq = seq.wrapping_add(1);
                }
            }
        }
        unsafe {
            opus_encoder_destroy(enc);
            sce::sceAudioInReleasePort(port);
        }
        info!("micrófono desactivado");
    }
}
