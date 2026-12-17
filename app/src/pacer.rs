//! Envío "repartido" (pacing): en vez de soltar todos los paquetes de un frame de golpe (ráfaga que
//! desborda los búferes de la Wi-Fi y provoca pérdidas), se envían a un ritmo ~2,5 veces el bitrate:
//! cada frame sale en ~40 % de su intervalo. Si se acumula trabajo, acelera para no añadir retraso.
//!
//! Los paquetes se cifran justo al enviarlos, así las secuencias salen en orden (la ventana
//! anti-repetición del receptor no los descarta por "viejos").

use crate::{ice::Transport, net::{self, Crypto, kind}};
use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

struct Batch {
    frags: Vec<Vec<u8>>,
    rate_bps: f64,
    /// Vídeo del grupo (para reenviar): cifrado con su clave y con tipo VIDEO_G.
    group: Option<Arc<Mutex<Crypto>>>,
}

pub struct Pacer {
    tx: mpsc::Sender<Batch>,
}

/// Paquetes que se pueden enviar seguidos sin esperar (un pequeño "crédito" inicial).
const BURST: usize = 4;

impl Pacer {
    pub fn spawn(transport: Arc<Transport>, crypto: Arc<Mutex<Crypto>>) -> Self {
        let (tx, rx) = mpsc::channel::<Batch>();
        std::thread::Builder::new()
            .name("pacer".into())
            .spawn(move || {
                let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
                while let Ok(mut batch) = rx.recv() {
                    let mut next = Instant::now();
                    let mut i = 0;
                    while i < batch.frags.len() {
                        // ¿Hay más frames esperando? Entonces vamos tarde: el doble de rápido.
                        let mut rate = batch.rate_bps;
                        if let Ok(more) = rx.try_recv() {
                            // (si cambia el cifrado, lo que queda sale ya con el nuevo: en el cambio
                            // se pide un keyframe de todos modos)
                            batch.group = more.group;
                            batch.frags.extend(more.frags);
                            rate *= 2.0;
                            batch.rate_bps = rate;
                        }
                        let now = Instant::now();
                        if i >= BURST && next > now {
                            let wait = next - now;
                            if wait > Duration::from_micros(1500) {
                                std::thread::sleep(wait - Duration::from_millis(1));
                            }
                            while Instant::now() < next {
                                std::thread::yield_now();
                            }
                        }
                        let frag = &mut batch.frags[i];
                        if frag.len() >= net::FRAG_HEADER {
                            frag[net::SEND_US_OFFSET..net::SEND_US_OFFSET + 8].copy_from_slice(&net::mono_us().to_le_bytes());
                        }
                        match &batch.group {
                            Some(g) => g.lock().unwrap().seal(kind::VIDEO_G, frag, &mut out),
                            None => crypto.lock().unwrap().seal(kind::VIDEO, frag, &mut out),
                        };
                        transport.send(&out);
                        next = next.max(now) + Duration::from_secs_f64(out.len() as f64 * 8.0 / rate);
                        i += 1;
                    }
                }
            })
            .expect("hilo pacer");
        Self { tx }
    }

    /// Encola los fragmentos de un frame para enviarlos a `rate_bps`.
    pub fn send(&self, frags: Vec<Vec<u8>>, rate_bps: f64) {
        let _ = self.tx.send(Batch { frags, rate_bps: rate_bps.max(1_000_000.0), group: None });
    }

    /// Como `send`, pero cifrado con la clave del grupo (este invitado lo reenvía a otros).
    pub fn send_group(&self, frags: Vec<Vec<u8>>, rate_bps: f64, group: Arc<Mutex<Crypto>>) {
        let _ = self.tx.send(Batch { frags, rate_bps: rate_bps.max(1_000_000.0), group: Some(group) });
    }
}
