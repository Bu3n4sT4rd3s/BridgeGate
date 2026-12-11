//! Sonido de Android: el audio del otro PC (Opus → AAudio, baja latencia) y el micrófono
//! (AAudio → Opus), con los mismos paquetes y el mismo colchón que la Vita y el PC.
use super::{Depacketizer, MS, Port, RATE, packetize};
use ndk::audio::{AudioCallbackResult, AudioDirection, AudioFormat, AudioInputPreset, AudioPerformanceMode, AudioSharingMode, AudioStreamBuilder};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, mpsc};
use tracing::{info, warn};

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

fn play(port: Port, rx: mpsc::Receiver<Vec<u8>>) {
    let mut dec = match opus::Decoder::new(RATE as u32, opus::Channels::Stereo) {
        Ok(d) => d,
        Err(e) => {
            warn!("audio: Opus ({e}); sin sonido");
            while rx.recv().is_ok() {}
            return;
        }
    };
    let cola = Arc::new(Mutex::new(Cola { buffering: true, ..Default::default() }));
    let c2 = cola.clone();
    let stream = AudioStreamBuilder::new().and_then(|b| {
        b.direction(AudioDirection::Output)
            .sample_rate(RATE as i32)
            .channel_count(2)
            .format(AudioFormat::PCM_I16)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .sharing_mode(AudioSharingMode::Shared)
            .data_callback(Box::new(move |_s, data, frames| {
                let n = frames.max(0) as usize * 2;
                // SAFETY: AAudio da un búfer de `frames` × 2 canales i16.
                let out = unsafe { std::slice::from_raw_parts_mut(data as *mut i16, n) };
                let mut c = c2.lock().unwrap();
                // colchón: empezar con 20 ms; si pasa de 80 ms, recortar a 30
                if c.q.len() > 80 * MS * 2 {
                    let drop = c.q.len() - 30 * MS * 2;
                    c.q.drain(..drop);
                }
                if c.buffering && c.q.len() >= 20 * MS * 2 {
                    c.buffering = false;
                }
                if !c.buffering && c.q.len() >= n {
                    for (o, s) in out.iter_mut().zip(c.q.drain(..n)) {
                        *o = s;
                    }
                } else {
                    if !c.buffering {
                        c.buffering = true;
                    }
                    out.fill(0);
                }
                AudioCallbackResult::Continue
            }))
            .open_stream()
    });
    let stream = match stream {
        Ok(s) => s,
        Err(e) => {
            warn!("audio: no se pudo abrir el altavoz ({e:?}); sin sonido");
            while rx.recv().is_ok() {}
            return;
        }
    };
    if let Err(e) = stream.request_start() {
        warn!("audio: empezar ({e:?})");
    }
    info!("audio: altavoz abierto ({} Hz, ráfaga de {} muestras, {:?})", stream.sample_rate(), stream.frames_per_burst(), if port == Port::Main { "juego" } else { "voz" });
    let mut depack = Depacketizer::default();
    let mut pcm = vec![0i16; 120 * MS * 2];
    while let Ok(pkt) = rx.recv() {
        for f in depack.take(&pkt) {
            if let Ok(n) = dec.decode(f, &mut pcm, false) {
                cola.lock().unwrap().q.extend(&pcm[..n * 2]);
            }
        }
    }
    let _ = stream.request_stop();
}

/// Micrófono (48 kHz estéreo) → Opus 64 kbps de 10 ms, hasta `stop()`. Necesita el permiso
/// RECORD_AUDIO (se pide al activar la voz; si no está, no se abre).
pub fn mic_loop(stop: impl Fn() -> bool, mut send: impl FnMut(&[u8])) {
    if !crate::permisos::microfono() {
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
    let stream = AudioStreamBuilder::new().and_then(|b| {
        b.direction(AudioDirection::Input)
            .sample_rate(RATE as i32)
            .channel_count(2)
            .format(AudioFormat::PCM_I16)
            .input_preset(AudioInputPreset::VoiceCommunication)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .data_callback(Box::new(move |_s, data, frames| {
                // SAFETY: AAudio da `frames` × 2 canales i16 grabados.
                let inp = unsafe { std::slice::from_raw_parts(data as *const i16, frames.max(0) as usize * 2) };
                let _ = tx.try_send(inp.to_vec());
                AudioCallbackResult::Continue
            }))
            .open_stream()
    });
    let stream = match stream {
        Ok(s) => s,
        Err(e) => {
            warn!("micrófono: no se pudo abrir ({e:?})");
            std::thread::sleep(std::time::Duration::from_secs(1));
            return;
        }
    };
    let _ = stream.request_start();
    info!("micrófono activado (Android, {} Hz)", stream.sample_rate());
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
    let _ = stream.request_stop();
    info!("micrófono desactivado");
}
