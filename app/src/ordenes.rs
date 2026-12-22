//! Órdenes de la partida y chat que no se pueden perder (van por UDP): el PC1 las numera y las
//! repite hasta que el PC2 confirma; el PC2 hace cada una una sola vez.
//! Van de una en una: así llegan en orden (dar el teclado a uno y luego a otro).
//! Con un PC2 antiguo (su sala no trae `orders`) se mandan una vez, como siempre.

use crate::net::kind;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const REPEAT: Duration = Duration::from_millis(200);
/// Sin respuesta en este tiempo, se deja: hacerla mucho después sorprendería más que perderla.
const GIVE_UP: Duration = Duration::from_secs(6);
const MAX_WAITING: usize = 64;

/// Lado del PC1.
#[derive(Default)]
pub struct Sender {
    /// El PC2 sabe confirmarlas.
    pub acks: bool,
    last_id: u32,
    /// (número, tipo, datos)
    queue: VecDeque<(u32, u8, Vec<u8>)>,
    /// La primera de la cola: cuándo se mandó por primera y por última vez.
    first: Option<(Instant, Instant)>,
}

impl Sender {
    /// Añade una orden. `false`: el PC2 no las confirma, hay que mandarla tal cual.
    pub fn push(&mut self, k: u8, payload: &[u8]) -> bool {
        if !self.acks || self.queue.len() >= MAX_WAITING {
            return false;
        }
        self.last_id += 1;
        self.queue.push_back((self.last_id, k, payload.to_vec()));
        true
    }

    /// Lo que toca mandar ahora (tipo ORDER).
    pub fn poll(&mut self, now: Instant) -> Option<Vec<u8>> {
        if self.first.is_some_and(|(t, _)| now.duration_since(t) >= GIVE_UP) {
            tracing::warn!("orden de la partida sin confirmar en {} s: se deja", GIVE_UP.as_secs());
            self.queue.pop_front();
            self.first = None;
        }
        let (id, k, data) = self.queue.front()?;
        let start = match self.first {
            Some((_, last)) if now.duration_since(last) < REPEAT => return None,
            Some((t, _)) => t,
            None => now,
        };
        self.first = Some((start, now));
        let mut p = Vec::with_capacity(5 + data.len());
        p.extend_from_slice(&id.to_le_bytes());
        p.push(*k);
        p.extend_from_slice(data);
        Some(p)
    }

    /// Ha llegado ORDER_ACK.
    pub fn ack(&mut self, payload: &[u8]) {
        let Some(id) = payload.first_chunk::<4>().map(|b| u32::from_le_bytes(*b)) else { return };
        if self.queue.front().is_some_and(|q| q.0 == id) {
            self.queue.pop_front();
            self.first = None;
        }
    }
}

/// Lado del PC2 (uno por sesión).
#[derive(Default)]
pub struct Receiver {
    last: u32,
}

impl Receiver {
    /// Un paquete ORDER: (confirmación que hay que mandar, la orden si es nueva).
    pub fn take<'a>(&mut self, p: &'a [u8]) -> Option<([u8; 4], Option<(u8, &'a [u8])>)> {
        let (head, rest) = p.split_first_chunk::<4>()?;
        let (&k, data) = rest.split_first()?;
        // (solo esto se puede mandar así: lo demás tiene su propio camino y sus permisos)
        if !matches!(k, kind::ROOM_CMD | kind::CHAT) {
            return None;
        }
        let id = u32::from_le_bytes(*head);
        let new = id > self.last;
        if new {
            self.last = id;
        }
        Some((*head, new.then_some((k, data))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_perder_ni_repetir_ni_desordenar() {
        // se pierde 1 de cada 3 paquetes en cada sentido, y llegan copias viejas
        let (mut tx, mut rx) = (Sender { acks: true, ..Default::default() }, Receiver::default());
        for i in 0..20u8 {
            assert!(tx.push(kind::CHAT, &[i]));
        }
        let (t0, mut n, mut got, mut old) = (Instant::now(), 0u32, vec![], None::<Vec<u8>>);
        for ms in (0..60_000).step_by(10) {
            let Some(p) = tx.poll(t0 + Duration::from_millis(ms)) else { continue };
            n += 1;
            if n % 3 == 0 {
                continue;
            }
            for q in [Some(p.clone()), old.replace(p)].into_iter().flatten() {
                let (ack, cmd) = rx.take(&q).unwrap();
                got.extend(cmd.map(|(_, d)| d[0]));
                if n % 4 != 0 {
                    tx.ack(&ack);
                }
            }
        }
        assert_eq!(got, (0..20).collect::<Vec<u8>>());
        assert!(tx.queue.is_empty());
    }

    #[test]
    fn repite_y_se_rinde() {
        let mut tx = Sender { acks: true, ..Default::default() };
        tx.push(kind::ROOM_CMD, b"a");
        tx.push(kind::ROOM_CMD, b"b");
        let t0 = Instant::now();
        let at = |ms| t0 + Duration::from_millis(ms);
        assert_eq!(tx.poll(at(0)).unwrap()[5..], *b"a");
        assert!(tx.poll(at(100)).is_none());
        assert_eq!(tx.poll(at(200)).unwrap()[5..], *b"a");
        assert_eq!(tx.poll(at(6000)).unwrap()[5..], *b"b"); // la primera se deja y sigue la otra
    }

    #[test]
    fn pc2_antiguo_y_paquetes_raros() {
        assert!(!Sender::default().push(kind::CHAT, b"x")); // se manda como siempre
        let mut rx = Receiver::default();
        assert!(rx.take(&[]).is_none());
        assert!(rx.take(&[1, 0, 0, 0]).is_none());
        assert!(rx.take(&[1, 0, 0, 0, kind::POWER, 1]).is_none());
        assert!(rx.take(&[1, 0, 0, 0, kind::CHAT, b'x']).unwrap().1.is_some());
        assert!(rx.take(&[1, 0, 0, 0, kind::CHAT, b'x']).unwrap().1.is_none());
    }
}
