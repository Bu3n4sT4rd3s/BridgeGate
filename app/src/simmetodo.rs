//! Simulación del método «Esqueleto y Detalle» (investigacion/metodo-red-2026-12-20.md), sobre las
//! mismas redes (`simred::links`) y el mismo control de ritmo (`cc`) que el banco de hoy, para
//! compararlos con justicia. Solo tests:
//!   cargo test -p puente banco_metodo -- --ignored --nocapture
//! Con SALIDA=carpeta deja además, por red, qué pasó con cada fotograma (para la prueba de imagen).
//!
//! Qué se modela (y qué no):
//! - Esqueleto: imagen pequeña a `skel_kbps`, cada fotograma en un paquete con una copia del
//!   anterior pegada (si cabe). Prioridad en el pacer.
//! - Detalle: el resto del caudal que decide `cc`, troceado con FEC como hoy.
//! - Referencias (pieza 3): normalmente cada fotograma se apoya en el anterior enviado; si el PC2
//!   detecta una pérdida (falta una confirmación), durante `hold_s` se apoya en el último confirmado.
//!   El coste en bits de apoyarse más lejos NO se modela aquí (se mide aparte, prueba 3): aquí solo
//!   se anota la distancia.
//! - Caducidad (pieza 4): un paquete de detalle que sale más de `deadline_ms` después de capturarse
//!   no se envía (y el resto de su fotograma tampoco).
//! - Pantalla (pieza 5): se enseña siempre lo más nuevo que haya: detalle (D), si no esqueleto (R).
//!   X = de ese fotograma no se enseñó nada (se repite o adelanta el anterior).

use crate::cc::RateController;
use crate::net::{Feedback, QueueDelay, SHARD};
use crate::simred::{Link, Rng};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

/// Cabeceras por paquete (como en simred: HEADER + TAG + IP/UDP).
const OVERHEAD: usize = crate::net::HEADER + crate::net::TAG + 28;
const MAX_PKT: usize = 1200 + 28;
const STEP_US: u64 = 250;
const FPS: u64 = 60;
const FRAME_US: u64 = 1_000_000 / FPS;

#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub name: &'static str,
    pub skel_kbps: f64,
    /// Copia del esqueleto anterior pegada al paquete del siguiente.
    pub piggyback: bool,
    pub deadline_ms: f64,
    /// Tras detectar una pérdida, cuánto rato se usan solo referencias confirmadas.
    pub hold_s: f64,
    /// El PC1 enseña el esqueleto de un fotograma solo si su detalle no ha llegado tras el retraso
    /// normal entre carriles (mediana reciente + 4 ms, como mucho 80 ms). Sin esto, con cola, el
    /// esqueleto del siguiente fotograma llega siempre antes que el detalle de este y lo tapa.
    pub wait: bool,
}

/// Con `hold_s == 0`: tras una pérdida, una sola imagen (de cada carril) se apoya en la última
/// confirmada y luego se sigue con la cadena normal (como la recuperación de hoy).
pub const UNA_VEZ: f64 = 0.0;

pub const METODO: Params = Params { name: "esqueleto y detalle", skel_kbps: 200.0, piggyback: true, deadline_ms: 50.0, hold_s: 2.0, wait: true };

#[derive(Debug, Default)]
pub struct Report {
    pub mbps: f64,
    /// % de fotogramas enseñados con detalle / solo con esqueleto / sin nada nuevo.
    pub d_pct: f64,
    pub r_pct: f64,
    pub x_pct: f64,
    pub stalls: u32,
    pub frozen_s: f64,
    pub lat_p50: f64,
    pub lat_p95: f64,
    /// Latencia hasta tener el fotograma con detalle (solo los D).
    pub lat_det_p50: f64,
    pub lat_det_p95: f64,
    /// Distancia media a la referencia de los fotogramas con detalle (1 = el anterior).
    pub ref_avg: f64,
    pub ref_p95: u64,
    /// % del tiempo con referencias confirmadas.
    pub acked_pct: f64,
    /// Fotogramas de detalle que el PC2 no envió por caducados.
    pub dropped: u64,
    /// Por fotograma: estado (b'D', b'R', b'X') y distancia a la referencia del detalle (0 = sin detalle).
    pub frames: Vec<(u8, u64)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Skel,
    Detail,
}

struct QPkt {
    lane: Lane,
    frame: usize,
    bytes: usize,
    /// Esqueleto: también lleva la copia de este fotograma anterior.
    copy_of: Option<usize>,
}

#[derive(Clone, Default)]
struct FrameSt {
    // PC2
    skel_ref: Option<usize>,
    det_sent: bool,
    det_k: usize,
    det_total: usize,
    det_ref: Option<usize>,
    det_key: bool,
    det_dropped: bool,
    det_done_us: Option<u64>,
    loss_checked: bool,
    skel_sent_us: Option<u64>,
    skel_acked: bool,
    skel_checked: bool,
    // PC1
    skel_arrive: Option<u64>,
    skel_dec: Option<u64>,
    det_got: usize,
    det_kth: Option<u64>,
    det_dec: Option<u64>,
    acked: bool,
}

pub fn run(link: &Link, p: Params, secs: f64, max_kbps: u32, seed: u64) -> Report {
    let t0 = Instant::now();
    let at = |us: u64| t0 + Duration::from_micros(us);
    let mut rng = Rng::new(seed);
    let mut rc = RateController::new(max_kbps, (1920, 1080), FPS as u32, t0);
    let mut d = rc.decision();
    let end_us = (secs * 1e6) as u64;
    let n_frames = (end_us / FRAME_US) as usize + 1;
    let mut fr: Vec<FrameSt> = vec![FrameSt::default(); n_frames + 2];

    // enlace
    let mut link_free = 0u64;
    let mut in_burst = false;
    let mut pkt_seq = 0u64;
    // en vuelo hacia el PC1: (llegada, seq) → paquete
    let mut flight: BTreeMap<(u64, u64), (u64, QPkt)> = BTreeMap::new();
    // confirmaciones hacia el PC2: (llegada, fotograma, carril)
    let mut acks: Vec<(u64, usize, Lane)> = Vec::new();
    // informes hacia el PC2
    let mut back: Vec<(u64, Feedback)> = Vec::new();

    // PC2
    let mut q_skel: VecDeque<QPkt> = VecDeque::new();
    let mut q_det: VecDeque<QPkt> = VecDeque::new();
    let mut pacer_credit = 0.0f64; // bytes que puede enviar ya
    let mut want_key = true;
    let mut last_sent_det: Option<usize> = None;
    let mut last_acked_det: Option<usize> = None;
    let mut last_acked_skel: Option<usize> = None;
    let mut acked_until = 0u64;
    // (una vez) recuperación pendiente por carril y primer fotograma ya recuperado
    let (mut rec_det, mut rec_skel) = (false, false);
    let (mut rec_det_from, mut rec_skel_from) = (0usize, 0usize);
    let mut acked_steps = 0u64;
    let mut steps = 0u64;
    let mut srtt_us = (link.delay_ms * 2000.0) as u64;
    let mut sent_bytes_iv = 0u64;
    let mut sent_t = 0u64;
    let mut bytes_total = 0u64;
    let mut dropped = 0u64;
    let mut prev_skel_bytes = 0usize;
    let mut prev_level = d.level;

    // PC1
    let mut delay = QueueDelay::default();
    let (mut fb_recv, mut fb_bytes) = (0u32, 0u32);
    let mut fb_t = 0u64;
    let mut max_seq_seen = 0u64;
    let mut seen = 0u64;
    let mut fb_burst = 0u16;
    let mut det_lost_total = 0u64;
    let mut det_lost_sent = 0u64;

    let mut now = 0u64;
    let mut next_frame = 0u64;
    let mut frame_n = 0usize;
    while now < end_us {
        steps += 1;
        if now < acked_until {
            acked_steps += 1;
        }
        // ---- PC2: fotograma nuevo
        if now >= next_frame && frame_n < n_frames {
            let n = frame_n;
            // esqueleto (siempre, a todos los fps; con 0 kbps no hay esqueleto: así se mide sin él)
            let s_bytes = (p.skel_kbps * 1000.0 / 8.0 / FPS as f64 * (0.7 + 0.6 * rng.f())) as usize;
            fr[n].skel_ref = if n == 0 {
                None
            } else if now < acked_until {
                last_acked_skel
            } else if std::mem::take(&mut rec_skel) {
                rec_skel_from = n;
                last_acked_skel
            } else {
                Some(n - 1)
            };
            fr[n].skel_sent_us = Some(now);
            let copy = (p.piggyback && n > 0).then(|| n - 1);
            if p.skel_kbps <= 0.0 {
                // nada
            } else if copy.is_some() && s_bytes + prev_skel_bytes + OVERHEAD <= MAX_PKT {
                q_skel.push_back(QPkt { lane: Lane::Skel, frame: n, bytes: s_bytes + prev_skel_bytes + OVERHEAD, copy_of: copy });
            } else {
                q_skel.push_back(QPkt { lane: Lane::Skel, frame: n, bytes: s_bytes + OVERHEAD, copy_of: None });
                if let Some(c) = copy {
                    q_skel.push_back(QPkt { lane: Lane::Skel, frame: c, bytes: prev_skel_bytes + OVERHEAD, copy_of: None });
                }
            }
            prev_skel_bytes = s_bytes;
            // detalle (con los fps que deje cc)
            let div = d.fps_div.max(1) as usize;
            if n % div == 0 {
                if d.level != prev_level {
                    want_key = true;
                    prev_level = d.level;
                }
                let det_kbps = (d.video_kbps() as f64 - p.skel_kbps).max(150.0);
                let mut size = det_kbps * 1000.0 / 8.0 / (FPS as f64 / div as f64) * (0.7 + 0.6 * rng.f());
                let key = std::mem::take(&mut want_key);
                if key {
                    size *= 2.0;
                }
                let k = (size as usize).div_ceil(SHARD).max(1);
                let m = if d.fec_pct == 0 { 0 } else { (k * d.fec_pct as usize).div_ceil(100).max(1).max((d.fec_min as usize).min(k)) };
                fr[n].det_k = k;
                fr[n].det_total = k + m;
                fr[n].det_key = key;
                fr[n].det_ref = if key {
                    None
                } else if now < acked_until {
                    last_acked_det
                } else if std::mem::take(&mut rec_det) {
                    rec_det_from = n;
                    last_acked_det
                } else {
                    last_sent_det
                };
                fr[n].det_sent = true;
                for _ in 0..k + m {
                    q_det.push_back(QPkt { lane: Lane::Detail, frame: n, bytes: SHARD + 35 + OVERHEAD, copy_of: None });
                }
            }
            frame_n += 1;
            next_frame += FRAME_US;
        }

        // ---- PC2: pacer (esqueleto primero; el detalle caducado no sale)
        let pace_kbps = d.kbps as f64 * 2.5 + p.skel_kbps;
        pacer_credit = (pacer_credit + pace_kbps * 1000.0 / 8.0 * STEP_US as f64 / 1e6).min(MAX_PKT as f64 * 4.0);
        loop {
            // caducados: se tira el resto del fotograma
            while let Some(f) = q_det.front().map(|q| q.frame) {
                let cap = f as u64 * FRAME_US;
                if (now.saturating_sub(cap)) as f64 / 1000.0 > p.deadline_ms {
                    if !fr[f].det_dropped {
                        fr[f].det_dropped = true;
                        dropped += 1;
                    }
                    q_det.pop_front();
                } else {
                    break;
                }
            }
            let Some(pk) = (if !q_skel.is_empty() { q_skel.front() } else { q_det.front() }) else { break };
            if pacer_credit < pk.bytes as f64 {
                break;
            }
            let pk = if !q_skel.is_empty() { q_skel.pop_front().unwrap() } else { q_det.pop_front().unwrap() };
            pacer_credit -= pk.bytes as f64;
            sent_bytes_iv += pk.bytes as u64;
            bytes_total += pk.bytes as u64;
            // ¿fotograma de detalle enviado entero? (para la cadena de referencias)
            if pk.lane == Lane::Detail && !q_det.iter().any(|q| q.frame == pk.frame) && !fr[pk.frame].det_dropped {
                last_sent_det = Some(pk.frame);
                fr[pk.frame].det_done_us = Some(now);
            }
            // enlace: cola del router, pérdidas
            let cap = (link.kbps)(now as f64 / 1e6).max(50.0);
            let start = link_free.max(now);
            pkt_seq += 1;
            if (start - now) as f64 / 1000.0 > link.queue_ms {
                continue; // cola llena: se tira
            }
            link_free = start + (pk.bytes as f64 * 8.0 / cap * 1000.0) as u64;
            if in_burst {
                in_burst = rng.f() > 1.0 / link.burst_len.max(1.0);
            } else {
                in_burst = rng.f() < link.burst_p;
            }
            let lost = (in_burst && rng.f() < 0.7) || rng.f() < link.loss;
            if !lost {
                let arrive = link_free + ((link.delay_ms + link.jitter_ms * rng.f()) * 1000.0) as u64;
                flight.insert((arrive, pkt_seq), (now, pk));
            }
        }

        // ---- PC1: llegadas
        while let Some((&key, _)) = flight.iter().next() {
            if key.0 > now {
                break;
            }
            let (send_us, pk) = flight.remove(&key).unwrap();
            let (arr, seq) = key;
            seen += 1;
            if seq > max_seq_seen {
                fb_burst = fb_burst.max((seq - max_seq_seen - 1).min(u16::MAX as u64) as u16);
                max_seq_seen = seq;
            }
            fb_recv += 1;
            fb_bytes += pk.bytes as u32;
            delay.on_packet(arr, send_us);
            match pk.lane {
                Lane::Skel => {
                    for f in std::iter::once(pk.frame).chain(pk.copy_of) {
                        if fr[f].skel_arrive.is_none() {
                            fr[f].skel_arrive = Some(arr);
                        }
                    }
                }
                Lane::Detail => {
                    let f = &mut fr[pk.frame];
                    f.det_got += 1;
                    if f.det_got == f.det_k && f.det_kth.is_none() {
                        f.det_kth = Some(arr);
                    }
                }
            }
        }
        // ---- PC1: decodificar lo que ya se pueda (en orden)
        for n in frame_n.saturating_sub(120)..frame_n {
            // esqueleto
            if fr[n].skel_dec.is_none() {
                if let Some(a) = fr[n].skel_arrive {
                    let ok = match fr[n].skel_ref {
                        None => Some(a),
                        Some(r) => fr[r].skel_dec.map(|t| t.max(a)),
                    };
                    if let Some(t) = ok {
                        fr[n].skel_dec = Some(t);
                        acks.push((t + ((link.delay_ms + link.jitter_ms * rng.f()) * 1000.0) as u64, n, Lane::Skel));
                    }
                }
            }
            // detalle
            if fr[n].det_dec.is_none() && fr[n].det_sent && !fr[n].det_dropped {
                if let Some(a) = fr[n].det_kth {
                    let ok = match fr[n].det_ref {
                        None => Some(a),
                        Some(r) => fr[r].det_dec.map(|t| t.max(a)),
                    };
                    if let Some(t) = ok {
                        fr[n].det_dec = Some(t);
                        acks.push((t + ((link.delay_ms + link.jitter_ms * rng.f()) * 1000.0) as u64, n, Lane::Detail));
                    }
                }
            }
        }

        // ---- PC1 → PC2: informe cada 100 ms
        if now >= fb_t + 100_000 {
            let fb_lost = (max_seq_seen.saturating_sub(seen)) as u32;
            seen = max_seq_seen;
            // (fotogramas de detalle que ya no se van a poder enseñar)
            let lost_now = (0..frame_n).filter(|&n| fr[n].det_sent && !fr[n].det_dropped && fr[n].det_dec.is_none() && now > n as u64 * FRAME_US + 300_000).count() as u64;
            det_lost_total = det_lost_total.max(lost_now);
            let fb = Feedback {
                interval_ms: 100,
                received: fb_recv,
                lost: fb_lost,
                bytes: fb_bytes,
                queue_delay_us: delay.take_queue_delay_us(),
                frames_lost: (det_lost_total - det_lost_sent).min(u16::MAX as u64) as u16,
                burst: std::mem::take(&mut fb_burst),
            };
            det_lost_sent = det_lost_total;
            back.push((now + (link.delay_ms * 1000.0) as u64, fb));
            (fb_recv, fb_bytes) = (0, 0);
            fb_t = now;
        }

        // ---- PC2: confirmaciones e informes que llegan
        let mut i = 0;
        while i < acks.len() {
            if acks[i].0 <= now {
                let (t, n, lane) = acks.swap_remove(i);
                match lane {
                    Lane::Skel => {
                        last_acked_skel = last_acked_skel.max(Some(n));
                        fr[n].skel_acked = true;
                    }
                    Lane::Detail => {
                        last_acked_det = last_acked_det.max(Some(n));
                        fr[n].acked = true;
                        if let Some(s) = fr[n].det_done_us {
                            srtt_us = (srtt_us * 7 + t.saturating_sub(s)) / 8;
                        }
                    }
                }
            } else {
                i += 1;
            }
        }
        // pérdida detectada: un fotograma enviado entero sin confirmar a tiempo
        let late = srtt_us + 30_000;
        for n in frame_n.saturating_sub(120)..frame_n {
            if !fr[n].loss_checked && fr[n].det_done_us.is_some_and(|s| now > s + late) {
                fr[n].loss_checked = true;
                if !fr[n].acked {
                    if p.hold_s > 0.0 {
                        acked_until = now + (p.hold_s * 1e6) as u64;
                    } else if n >= rec_det_from {
                        // (lo enviado antes de la última recuperación ya queda cubierto por ella)
                        rec_det = true;
                        rec_det_from = frame_n;
                    }
                }
            }
            if p.hold_s <= 0.0 && p.skel_kbps > 0.0 && !fr[n].skel_checked && fr[n].skel_sent_us.is_some_and(|s| now > s + late) {
                fr[n].skel_checked = true;
                if !fr[n].skel_acked && n >= rec_skel_from {
                    rec_skel = true;
                    rec_skel_from = frame_n;
                }
            }
        }
        let (ready, rest): (Vec<_>, Vec<_>) = back.drain(..).partition(|b| b.0 <= now);
        back = rest;
        for (_, fb) in ready {
            let kbps = if now > sent_t { sent_bytes_iv as f64 * 8.0 / ((now - sent_t) as f64 / 1000.0) } else { 0.0 };
            sent_bytes_iv = 0;
            sent_t = now;
            d = rc.on_feedback(&fb, kbps, at(now));
        }
        now += STEP_US;
    }

    if let Ok(r) = std::env::var("TRAZA_FOTOS") {
        let mut it = r.split('-').map(|x| x.parse::<usize>().unwrap_or(0));
        let (a, b) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
        for n in a..b.min(frame_n) {
            let f = &fr[n];
            println!(
                "f{n} t={}ms ref={:?} key={} env={} tira={} hecho={:?} kth={:?} dec={:?} conf={} | esq ref={:?} lleg={:?} dec={:?}",
                n as u64 * FRAME_US / 1000, f.det_ref, f.det_key, f.det_sent, f.det_dropped, f.det_done_us.map(|t| t / 1000), f.det_kth.map(|t| t / 1000),
                f.det_dec.map(|t| t / 1000), f.acked, f.skel_ref, f.skel_arrive.map(|t| t / 1000), f.skel_dec.map(|t| t / 1000)
            );
        }
    }
    // ---- qué se enseñó de cada fotograma
    let n_done = frame_n.saturating_sub(30); // (los últimos aún pueden llegar)
    // cuándo se podría enseñar el esqueleto de cada fotograma (con la espera al detalle)
    let mut lags: VecDeque<u64> = VecDeque::new();
    let mut skel_eff: Vec<Option<u64>> = vec![None; frame_n];
    for n in 0..frame_n {
        let w = if p.wait && !lags.is_empty() {
            let mut v: Vec<u64> = lags.iter().copied().collect();
            v.sort_unstable();
            (v[v.len() / 2] + 4_000).min(80_000)
        } else {
            0
        };
        skel_eff[n] = fr[n].skel_dec.map(|t| t + w);
        if let (Some(a), Some(b)) = (fr[n].det_dec, fr[n].skel_dec) {
            if a >= b && a - b < 500_000 {
                lags.push_back(a - b);
                if lags.len() > 60 {
                    lags.pop_front();
                }
            }
        }
    }
    let avail = |n: usize| match (fr[n].det_dec, skel_eff[n]) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    // lo más nuevo disponible antes que cada fotograma: si uno más nuevo llegó antes, este no se vio
    let mut next_newer = vec![u64::MAX; n_done + 1];
    for n in (0..n_done).rev() {
        next_newer[n] = next_newer[n + 1].min(avail(n + 1).unwrap_or(u64::MAX));
    }
    let mut frames = Vec::with_capacity(n_done);
    let (mut dn, mut rn, mut xn) = (0u64, 0u64, 0u64);
    let mut lats: Vec<f64> = Vec::new();
    let mut lats_det: Vec<f64> = Vec::new();
    let mut refs: Vec<u64> = Vec::new();
    let mut shows: Vec<u64> = Vec::new();
    for n in 0..n_done {
        let cap = n as u64 * FRAME_US;
        let lim = next_newer[n];
        let st = if fr[n].det_dec.is_some_and(|t| t < lim) {
            dn += 1;
            lats_det.push((fr[n].det_dec.unwrap() - cap) as f64 / 1000.0);
            let dist = fr[n].det_ref.map_or(0, |r| (n - r) as u64);
            refs.push(dist);
            b'D'
        } else if skel_eff[n].is_some_and(|t| t < lim) {
            rn += 1;
            b'R'
        } else {
            xn += 1;
            b'X'
        };
        if st != b'X' {
            let t = if st == b'D' { fr[n].det_dec.unwrap() } else { skel_eff[n].unwrap() };
            lats.push((t - cap) as f64 / 1000.0);
            shows.push(t);
        }
        let dist = if st == b'D' { fr[n].det_ref.map_or(0, |r| (n - r) as u64) } else { 0 };
        frames.push((st, dist));
    }
    // tirones: huecos de más de 100 ms entre imágenes nuevas
    shows.sort_unstable();
    let (mut stalls, mut frozen) = (0u32, 0u64);
    for w in shows.windows(2) {
        let g = w[1] - w[0];
        if g > 100_000 {
            stalls += 1;
            frozen += g;
        }
    }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
    lats_det.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |v: &[f64], q: f64| v.get(((v.len() as f64 * q) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.0);
    let mut refs_sorted = refs.clone();
    refs_sorted.sort_unstable();
    let tot = n_done.max(1) as f64;
    Report {
        mbps: bytes_total as f64 * 8.0 / secs / 1e6,
        d_pct: dn as f64 * 100.0 / tot,
        r_pct: rn as f64 * 100.0 / tot,
        x_pct: xn as f64 * 100.0 / tot,
        stalls,
        frozen_s: frozen as f64 / 1e6,
        lat_p50: pct(&lats, 0.5),
        lat_p95: pct(&lats, 0.95),
        lat_det_p50: pct(&lats_det, 0.5),
        lat_det_p95: pct(&lats_det, 0.95),
        ref_avg: if refs.is_empty() { 0.0 } else { refs.iter().filter(|&&r| r > 0).sum::<u64>() as f64 / refs.iter().filter(|&&r| r > 0).count().max(1) as f64 },
        ref_p95: refs_sorted.get((refs_sorted.len() as f64 * 0.95) as usize).copied().unwrap_or(0),
        acked_pct: acked_steps as f64 * 100.0 / steps.max(1) as f64,
        dropped,
        frames,
    }
}

/// Lo de hoy (simred) en el mismo formato por fotograma: D si se enseñó, X si no.
pub fn hoy_frames(r: &crate::simred::Report, n: usize) -> Vec<u8> {
    let mut v = vec![b'X'; n];
    let mut by: Vec<(u64, u64)> = r.frames.clone();
    by.sort_by_key(|f| f.1);
    // (como en el método: si uno más nuevo llegó antes, este no se vio)
    let mut newest = 0u64;
    for (cap, _) in by {
        let i = (cap / FRAME_US) as usize;
        if i < n && (cap >= newest) {
            v[i] = b'D';
            newest = cap;
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simred::{self, Strategy};

    const SECS: f64 = 60.0;
    const HOY: Strategy = Strategy { name: "hoy (472+)", fec_on_top: false, rfi: true, sharp_pace: 0.0 };

    fn print_row(name: &str, r: &Report) {
        println!(
            "{:<18} {:>5.1} {:>6.1} {:>6.1} {:>6.1} {:>7} {:>6.1}s {:>5.0} {:>5.0} {:>6.0} {:>6.0} {:>6.1} {:>4} {:>6.1} {:>5}",
            name, r.mbps, r.d_pct, r.r_pct, r.x_pct, r.stalls, r.frozen_s, r.lat_p50, r.lat_p95, r.lat_det_p50, r.lat_det_p95, r.ref_avg, r.ref_p95, r.acked_pct, r.dropped
        );
    }

    #[test]
    #[ignore]
    fn traza_metodo() {
        let red: usize = std::env::var("RED").ok().and_then(|v| v.parse().ok()).unwrap_or(6);
        let skel: f64 = std::env::var("ESQ").ok().and_then(|v| v.parse().ok()).unwrap_or(200.0);
        let r = run(&simred::links()[red], Params { hold_s: UNA_VEZ, skel_kbps: skel, ..METODO }, SECS, 15_000, 7);
        print_row("traza", &r);
    }

    #[test]
    #[ignore]
    fn banco_metodo() {
        let out = std::env::var("SALIDA").ok();
        let variants: Vec<Params> = match std::env::var("VARIANTES").as_deref() {
            Ok("nuevo") => vec![
                METODO,
                Params { name: "una vez, esqueleto 200", hold_s: UNA_VEZ, ..METODO },
                Params { name: "una vez, esqueleto 100", hold_s: UNA_VEZ, skel_kbps: 100.0, ..METODO },
                Params { name: "una vez, esqueleto 100, sin espera", hold_s: UNA_VEZ, skel_kbps: 100.0, wait: false, ..METODO },
            ],
            Ok("todas") => vec![
                METODO,
                Params { name: "sin copia pegada", piggyback: false, ..METODO },
                Params { name: "esqueleto 100", skel_kbps: 100.0, ..METODO },
                Params { name: "esqueleto 300", skel_kbps: 300.0, ..METODO },
                Params { name: "caduca 33 ms", deadline_ms: 33.0, ..METODO },
                Params { name: "caduca 100 ms", deadline_ms: 100.0, ..METODO },
            ],
            _ => vec![METODO],
        };
        println!("\n== hoy (simred, NVENC directo + RFI) ==");
        println!("{:<18} {:>5} {:>6} {:>8} {:>7} {:>7} {:>6} {:>5}", "red", "Mbps", "visto%", "visto60%", "tirones", "congel", "lat50", "lat95");
        let mut hoy = Vec::new();
        for l in simred::links() {
            let r = simred::run(&l, HOY, SECS, 15_000, 7);
            // visto60%: sobre los 60 fotogramas por segundo capturados (como D% del método)
            let n = ((SECS * 1e6) as u64 / FRAME_US) as usize - 30;
            let v60 = hoy_frames(&r, n).iter().filter(|&&c| c == b'D').count() as f64 * 100.0 / n as f64;
            println!("{:<18} {:>5.1} {:>6.1} {:>8.1} {:>7} {:>6.1}s {:>5.0} {:>5.0}", l.name, r.mbps, r.shown_pct, v60, r.stalls, r.frozen_s, r.lat_p50, r.lat_p95);
            hoy.push(r);
        }
        for (vi, p) in variants.into_iter().enumerate() {
            println!("\n== {} (esqueleto {} kbps, copia {}, caduca {} ms) ==", p.name, p.skel_kbps, p.piggyback, p.deadline_ms);
            println!("{:<18} {:>5} {:>6} {:>6} {:>6} {:>7} {:>7} {:>5} {:>5} {:>6} {:>6} {:>6} {:>4} {:>6} {:>5}", "red", "Mbps", "D%", "R%", "X%", "tirones", "congel", "lat50", "lat95", "detl50", "detl95", "ref", "r95", "conf%", "tira");
            for (i, l) in simred::links().iter().enumerate() {
                let r = run(l, p, SECS, 15_000, 7);
                print_row(l.name, &r);
                if let Some(dir) = &out {
                    let _ = std::fs::create_dir_all(dir);
                    let h = hoy_frames(&hoy[i], r.frames.len());
                    let mut csv = String::from("fotograma,hoy,metodo,ref\n");
                    for (n, (st, dist)) in r.frames.iter().enumerate() {
                        csv.push_str(&format!("{n},{},{},{dist}\n", h[n] as char, *st as char));
                    }
                    let _ = std::fs::write(if vi == 0 { format!("{dir}/red{i}.csv") } else { format!("{dir}/red{i}_v{vi}.csv") }, csv);
                }
            }
        }
    }

    /// Comprobaciones del propio simulador (que mide lo que dice medir).
    #[test]
    fn simulador_metodo_cuadra() {
        let links = simred::links();
        // red buena: todo con detalle, sin tirones, referencias al anterior
        let r = run(&links[0], METODO, 15.0, 15_000, 3);
        assert!(r.d_pct > 99.0, "{r:?}");
        assert_eq!(r.stalls, 0, "{r:?}");
        assert!(r.ref_avg <= 1.05, "{r:?}");
        // con pérdidas: sigue habiendo imagen en cada fotograma (D o R) casi siempre
        let r = run(&links[4], METODO, 15.0, 15_000, 3);
        assert!(r.d_pct + r.r_pct > 99.0, "{r:?}");
        // una vez: tras las pérdidas se vuelve enseguida a apoyarse en el anterior
        let u = run(&links[4], Params { hold_s: UNA_VEZ, ..METODO }, 15.0, 15_000, 3);
        assert!(u.ref_avg < r.ref_avg && u.d_pct + u.r_pct > 99.0, "{u:?} / {r:?}");
        // sin esqueleto (0 kbps) el método no puede tapar nada: R ≈ 0
        let r = run(&links[4], Params { skel_kbps: 0.0, piggyback: false, ..METODO }, 15.0, 15_000, 3);
        assert!(r.r_pct < 1.0, "{r:?}");
    }
}
