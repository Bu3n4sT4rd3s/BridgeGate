//! Sonido de iOS: el audio del otro PC (Opus → RemoteIO) y el micrófono (RemoteIO → Opus), con los
//! mismos paquetes y el mismo colchón que Android. La parte del sistema está en `ios/audio.m`.
use super::{Depacketizer, MS, Port, RATE, packetize};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{Mutex, mpsc};
use tracing::{info, warn};

unsafe extern "C" {
    /// Altavoz: i16 estéreo a 48 kHz; `cb(ctx, muestras, fotogramas)` desde el hilo de audio.
    fn pa_altavoz(cb: extern "C" fn(*mut c_void, *mut i16, usize), ctx: *mut c_void) -> *mut c_void;
    /// Micrófono: i16 mono a 48 kHz.
    fn pa_micro(cb: extern "C" fn(*mut c_void, *const i16, usize), ctx: *mut c_void) -> *mut c_void;
    /// Para y suelta: al volver, ya no hay más llamadas a `cb`.
    fn pa_cerrar(h: *mut c_void);
    /// ¿Hay permiso de micrófono? La primera vez lo pide y devuelve false.
    fn pa_permiso_micro() -> bool;
}

#[derive(Default)]
struct Cola {
    q: VecDeque<i16>,
    buffering: bool,
}

pub struct Player {
    tx: mpsc::SyncSender<Vec<u8>>,
}

impl Player {
    pub fn spawn(port: Port) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(256);
        std::thread::Builder::new().name("audio".into()).spawn(move || play(port, rx)).expect("hilo audio");
        Self { tx }
    }
    pub fn push(&self, packet: &[u8]) {
        let _ = self.tx.try_send(packet.to_vec());
    }
}

extern "C" fn sacar(ctx: *mut c_void, out: *mut i16, fotogramas: usize) {
    // SAFETY: `ctx` es la cola de `play`, viva hasta después de pa_cerrar; `out` tiene 2 canales.
    let (cola, out) = unsafe { (&*(ctx as *const Mutex<Cola>), std::slice::from_raw_parts_mut(out, fotogramas * 2)) };
    let mut c = cola.lock().unwrap();
    let n = out.len();
    // colchón: empezar con 20 ms; si pasa de 80 ms, recortar a 30
    if c.q.len() > 80 * MS * 2 {
        let sobra = c.q.len() - 30 * MS * 2;
        c.q.drain(..sobra);
    }
    if c.buffering && c.q.len() >= (20 * MS * 2).max(n) {
        c.buffering = false;
    }
    if !c.buffering && c.q.len() >= n {
        for (o, s) in out.iter_mut().zip(c.q.drain(..n)) {
            *o = s;
        }
    } else {
        c.buffering = true;
        out.fill(0);
    }
}

fn play(port: Port, rx: mpsc::Receiver<Vec<u8>>) {
    let mut dec = match opus::Decoder::new(RATE as u32, opus::Channels::Stereo) {
        Ok(d) => d,
        Err(e) => {
            warn!("audio: Opus ({e}); sin sonido");
            while rx.recv().is_ok() {}
            return;
        }
    };
    let cola = Box::new(Mutex::new(Cola { buffering: true, ..Default::default() }));
    // SAFETY: `cola` no se mueve (Box) y vive hasta después de pa_cerrar.
    let h = unsafe { pa_altavoz(sacar, &*cola as *const Mutex<Cola> as *mut c_void) };
    if h.is_null() {
        warn!("audio: no se pudo abrir el altavoz; sin sonido");
        while rx.recv().is_ok() {}
        return;
    }
    info!("audio: altavoz abierto ({})", if port == Port::Main { "juego" } else { "voz" });
    let mut depack = Depacketizer::default();
    let mut pcm = vec![0i16; 120 * MS * 2];
    while let Ok(pkt) = rx.recv() {
        for f in depack.take(&pkt) {
            if let Ok(n) = dec.decode(f, &mut pcm, false) {
                cola.lock().unwrap().q.extend(&pcm[..n * 2]);
            }
        }
    }
    // SAFETY: abierto arriba; se cierra una vez.
    unsafe { pa_cerrar(h) };
}

type Tx = mpsc::SyncSender<Vec<i16>>;

extern "C" fn meter(ctx: *mut c_void, m: *const i16, n: usize) {
    // SAFETY: `ctx` es el emisor de `mic_loop`, vivo hasta después de pa_cerrar; `m` tiene `n` muestras.
    let (tx, m) = unsafe { (&*(ctx as *const Tx), std::slice::from_raw_parts(m, n)) };
    // (mono → estéreo, como lo manda el PC)
    let _ = tx.try_send(m.iter().flat_map(|s| [*s, *s]).collect());
}

/// Micrófono → Opus 64 kbps de 10 ms, hasta `stop()`. El permiso se pide al activar la voz.
pub fn mic_loop(stop: impl Fn() -> bool, mut send: impl FnMut(&[u8])) {
    // SAFETY: sin parámetros.
    if !unsafe { pa_permiso_micro() } {
        static AVISADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !AVISADO.swap(true, std::sync::atomic::Ordering::Relaxed) {
            warn!("micrófono: sin permiso");
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        return;
    }
    let mut enc = match opus::Encoder::new(RATE as u32, opus::Channels::Stereo, opus::Application::LowDelay) {
        Ok(e) => e,
        Err(e) => {
            warn!("micrófono: Opus ({e})");
            return;
        }
    };
    let _ = enc.set_bitrate(opus::Bitrate::Bits(64_000));
    let (tx, rx) = mpsc::sync_channel::<Vec<i16>>(64);
    let tx = Box::new(tx);
    // SAFETY: `tx` no se mueve (Box) y vive hasta después de pa_cerrar.
    let h = unsafe { pa_micro(meter, &*tx as *const Tx as *mut c_void) };
    if h.is_null() {
        warn!("micrófono: no se pudo abrir");
        std::thread::sleep(std::time::Duration::from_secs(1));
        return;
    }
    info!("micrófono activado (iOS)");
    let frame = 10 * MS * 2;
    let mut acc: Vec<i16> = Vec::with_capacity(frame * 4);
    let (mut seq, mut prev, mut payload, mut pkt) = (0u32, Vec::new(), Vec::with_capacity(1500), [0u8; 1000]);
    while !stop() {
        let Ok(b) = rx.recv_timeout(std::time::Duration::from_millis(100)) else { continue };
        acc.extend(b);
        while acc.len() >= frame {
            if let Ok(n) = enc.encode(&acc[..frame], &mut pkt) {
                let p = &pkt[..n];
                packetize(seq, p, &prev, &mut payload);
                send(&payload);
                prev = p.to_vec();
                seq = seq.wrapping_add(1);
            }
            acc.drain(..frame);
        }
    }
    // SAFETY: abierto arriba; se cierra una vez.
    unsafe { pa_cerrar(h) };
    info!("micrófono desactivado");
}
