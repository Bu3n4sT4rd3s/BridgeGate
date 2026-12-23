//! Banco de pruebas de red mala (solo tests): simula el envío de vídeo del PC2 al PC1 por un
//! enlace con poco ancho de banda, cola, retraso, variación y pérdidas (sueltas o en ráfagas), con
//! el troceado + FEC (`net`), el control de calidad (`cc`) y la recuperación de pérdidas reales.
//! Sirve para medir cada cambio antes de publicarlo: `cargo test -p puente banco_red -- --ignored --nocapture`.

use crate::cc::RateController;
use crate::net::{self, Feedback, Reassembled, Reassembler};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Generador pseudoaleatorio fijo (mismos resultados en cada ejecución).
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    pub fn f(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Cómo es la red entre los dos PCs.
#[derive(Clone)]
pub struct Link {
    pub name: &'static str,
    /// Ancho de banda del cuello de botella (kbps) según el segundo de la prueba.
    pub kbps: fn(f64) -> f64,
    /// Retraso de ida sin cola (ms).
    pub delay_ms: f64,
    /// Variación aleatoria del retraso (ms, uniforme 0..jitter).
    pub jitter_ms: f64,
    /// Cola máxima del router (ms de datos): lo que no cabe se tira.
    pub queue_ms: f64,
    /// Pérdida aleatoria suelta (0..1).
    pub loss: f64,
    /// Ráfagas (Gilbert-Elliott): probabilidad de entrar en ráfaga por paquete y longitud media.
    pub burst_p: f64,
    pub burst_len: f64,
    /// Pausas de la radio (punto de acceso del móvil que mira otros canales): si en ese segundo no
    /// pasa nada, cuándo vuelve. Lo retenido sale de golpe después.
    pub pause: fn(f64) -> Option<f64>,
}

/// Rachas como las medidas con el móvil de verdad (pruebas 56 y 57): 3 s de cada 10, pausas de
/// 150 ms cada 180.
fn hotspot(t: f64) -> Option<f64> {
    let (cycle, inside) = ((t % 10.0) / 0.18, (5.0..8.0).contains(&(t % 10.0)));
    let part = cycle.fract() * 0.18;
    (inside && part < 0.15).then(|| t + 0.15 - part)
}

/// Qué hace el emisor/receptor (para comparar variantes).
#[derive(Clone, Copy)]
pub struct Strategy {
    pub name: &'static str,
    /// Como antes de la 472: el codificador usa todo el bitrate y el FEC va encima.
    pub fec_on_top: bool,
    /// Recuperación sin keyframe (NVENC directo con HEVC).
    pub rfi: bool,
    /// Prototipo de nitidez: imágenes de hasta 3 veces la media (1 de cada 8), repartidas a este
    /// múltiplo del objetivo (0 = como siempre).
    pub sharp_pace: f64,
}

#[derive(Debug, Default)]
pub struct Report {
    pub mbps: f64,
    pub level_avg: f64,
    pub shown_pct: f64,
    pub stalls: u32,
    pub frozen_s: f64,
    pub lat_p50: f64,
    pub lat_p95: f64,
    pub fec_avg: f64,
    pub frames_lost: u64,
    /// Cada imagen que se pudo enseñar: (captura, llegada) en µs (para simmetodo y su imagen).
    pub frames: Vec<(u64, u64)>,
}

struct Pkt {
    arrive_us: u64,
    send_us: u64,
    data: Vec<u8>,
}

pub fn run(link: &Link, st: Strategy, secs: f64, max_kbps: u32, seed: u64) -> Report {
    run_trace(link, st, secs, max_kbps, seed, false)
}

pub fn run_trace(link: &Link, st: Strategy, secs: f64, max_kbps: u32, seed: u64, trace: bool) -> Report {
    let mut last_trace = 0u64;
    let mut shown_at_trace = 0u64;
    let fps = 60u32;
    let t0 = Instant::now();
    let at = |us: u64| t0 + Duration::from_micros(us);
    let mut rng = Rng::new(seed);
    let mut rc = RateController::new(max_kbps, (1920, 1080), fps, t0);
    let mut d = rc.decision();
    let end_us = (secs * 1e6) as u64;
    let frame_us = 1_000_000 / fps as u64;

    // Enlace: cuándo queda libre, ráfaga en curso.
    let mut link_free_us = 0u64;
    let mut in_burst = false;
    // Paquetes en vuelo, por llegada.
    let mut flight: BTreeMap<(u64, u64), Pkt> = BTreeMap::new();
    let mut pkt_seq = 0u64;
    // Informes del cliente en vuelo hacia el host: (llegada, informe, IDR pedido).
    let mut back: Vec<(u64, Feedback, bool)> = Vec::new();
    // Peticiones de recuperación en vuelo hacia el host.
    let mut asks: Vec<(u64, net::Ask)> = Vec::new();
    let mut recovery = net::Recovery::default();
    let mut want_recovery = false;
    let mut last_rfi: Option<(u32, u8)> = None;

    // Host
    let mut pacer_free_us = 0u64;
    let mut want_key = true;
    let mut sent_bytes_iv = 0u64;
    let mut sent_t = 0u64;
    let mut sent_kbps = 0.0;
    let mut bytes_total = 0u64;
    let mut level_sum = 0.0;
    let mut fec_sum = 0.0;
    let mut frames_sent = 0u64;

    // Cliente
    let mut reasm = Reassembler::default();
    reasm.rfi = st.rfi;
    let (mut fb_recv, mut fb_lost, mut fb_bytes) = (0u32, 0u32, 0u32);
    let mut fb_t = 0u64;
    let mut max_seq_seen = 0u64;
    let mut fb_burst = 0u16;
    let mut seen = 0u64;
    let mut delay = crate::net::QueueDelay::default();
    let mut last_shown: Option<u64> = None;
    let mut shown = 0u64;
    let mut shown_frames: Vec<(u64, u64)> = Vec::new();
    let mut stalls = 0u32;
    let mut frozen_us = 0u64;
    let mut lats: Vec<f64> = Vec::new();
    let mut frames_lost_sent = 0u64;

    let mut next_frame = 0u64;
    let mut frame_id = 0u32;
    let mut now = 0u64;
    while now < end_us {
        // Siguiente suceso: frame nuevo, paquete que llega, informe que llega o informe que sale.
        let next_arr = flight.keys().next().map(|k| k.0).unwrap_or(u64::MAX);
        let next_back = back.iter().map(|b| b.0).chain(asks.iter().map(|a| a.0)).min().unwrap_or(u64::MAX);
        let next_fb = fb_t + 100_000;
        now = next_frame.min(next_arr).min(next_back).min(next_fb);

        if now == next_frame {
            // ---- host: codificar y enviar un frame
            let div = d.fps_div.max(1) as u64;
            if (next_frame / frame_us) % div == 0 {
                let video_kbps = if st.fec_on_top { d.kbps as f64 } else { d.video_kbps() as f64 };
                let mut size = video_kbps * 1000.0 / 8.0 / (fps as f64 / div as f64) * (0.7 + 0.6 * rng.f());
                if st.sharp_pace > 0.0 {
                    size *= if rng.f() < 0.125 { 2.0 + rng.f() } else { 0.786 };
                }
                let key = std::mem::take(&mut want_key);
                let rec = std::mem::take(&mut want_recovery) && !key;
                if key {
                    size *= 2.0;
                }
                let data = vec![0x5Au8; size.max(200.0) as usize];
                let frags = net::fragment_min(frame_id, if key { net::FLAG_KEY } else if rec { net::FLAG_RECOVERY } else { 0 }, now, 3000, &data, d.fec_pct, d.fec_min as usize);
                frame_id = frame_id.wrapping_add(1);
                frames_sent += 1;
                level_sum += d.level as f64;
                fec_sum += d.fec_pct as f64;
                // pacer a 2,5× el objetivo (el doble con keyframe)
                let pace_kbps = d.kbps as f64 * if key { 5.0 } else if st.sharp_pace > 0.0 { st.sharp_pace } else { 2.5 };
                let mut t = pacer_free_us.max(now);
                for mut f in frags {
                    let bytes = f.len() + net::HEADER + net::TAG + 28;
                    t += (bytes as f64 * 8.0 / pace_kbps * 1000.0) as u64;
                    f[net::SEND_US_OFFSET..net::SEND_US_OFFSET + 8].copy_from_slice(&t.to_le_bytes());
                    sent_bytes_iv += bytes as u64;
                    bytes_total += bytes as u64;
                    // enlace: cola del router
                    let cap = (link.kbps)(t as f64 / 1e6).max(50.0);
                    let mut start = link_free_us.max(t);
                    if let Some(end) = (link.pause)(start as f64 / 1e6) {
                        start = (end * 1e6) as u64 + 1;
                    }
                    if (start - t) as f64 / 1000.0 > link.queue_ms {
                        pkt_seq += 1; // no cabe: se tira
                        continue;
                    }
                    link_free_us = start + (bytes as f64 * 8.0 / cap * 1000.0) as u64;
                    // pérdidas sueltas y en ráfagas
                    if in_burst {
                        in_burst = rng.f() > 1.0 / link.burst_len.max(1.0);
                    } else {
                        in_burst = rng.f() < link.burst_p;
                    }
                    let lost = (in_burst && rng.f() < 0.7) || rng.f() < link.loss;
                    pkt_seq += 1;
                    if !lost {
                        let arrive = link_free_us + ((link.delay_ms + link.jitter_ms * rng.f()) * 1000.0) as u64;
                        flight.insert((arrive, pkt_seq), Pkt { arrive_us: arrive, send_us: t, data: f });
                    }
                }
                pacer_free_us = t;
            }
            next_frame += frame_us;
        }

        // ---- cliente: paquetes que llegan
        while let Some((&k, _)) = flight.iter().next() {
            if k.0 > now {
                break;
            }
            let p = flight.remove(&k).unwrap();
            let seq = k.1;
            seen += 1;
            if seq > max_seq_seen {
                fb_burst = fb_burst.max((seq - max_seq_seen - 1).min(u16::MAX as u64) as u16);
                max_seq_seen = seq;
            }
            fb_recv += 1;
            fb_bytes += p.data.len() as u32;
            delay.on_packet(p.arrive_us, p.send_us);
            match reasm.push(&p.data) {
                Reassembled::Frame => {
                    while let Some(f) = reasm.ready.pop_front() {
                        shown += 1;
                        shown_frames.push((f.capture_us, p.arrive_us));
                        lats.push((p.arrive_us - f.capture_us) as f64 / 1000.0);
                        if let Some(prev) = last_shown {
                            let gap = p.arrive_us - prev;
                            if gap > 100_000 {
                                stalls += 1;
                                frozen_us += gap;
                            }
                        }
                        last_shown = Some(p.arrive_us);
                    }
                }
                Reassembled::Loss | Reassembled::Nothing => {}
            }
            // (como el cliente de verdad: pide keyframe en cuanto ve la pérdida, como mucho cada 250 ms)
            match recovery.poll(&mut reasm, now / 1000) {
                net::Ask::Nothing => {}
                a => asks.push((now + (link.delay_ms * 1000.0) as u64, a)),
            }
        }

        // ---- cliente → host: informe cada 100 ms (y petición de keyframe si hace falta)
        if now >= next_fb {
            fb_lost = (max_seq_seen.saturating_sub(seen)) as u32;
            seen = max_seq_seen;
            let qd = delay.take_queue_delay_us();
            let fb = Feedback { interval_ms: 100, received: fb_recv, lost: fb_lost, bytes: fb_bytes, queue_delay_us: qd, frames_lost: (reasm.frames_lost - frames_lost_sent) as u16, burst: fb_burst };
            fb_burst = 0;
            frames_lost_sent = reasm.frames_lost;
            let idr = false;
            if trace && now - last_trace >= 1_000_000 {
                println!("t={:>4.1}s objetivo {:>6} kbps nivel {} fec {:>2}%+{} · cola {:>4} ms · perd {:>3}/{:>3} racha {} · vistos {:>3} · espera_key {}", now as f64 / 1e6, d.kbps, d.level, d.fec_pct, d.fec_min, qd / 1000, fb.lost, fb.received + fb.lost, fb.burst, shown - shown_at_trace, reasm.waiting_key());
                last_trace = now;
                shown_at_trace = shown;
            }
            back.push((now + (link.delay_ms * 1000.0) as u64, fb, idr));
            (fb_recv, fb_bytes) = (0, 0);
            fb_t = now;
        }

        // ---- host: informes que llegan
        let (ready_asks, rest): (Vec<_>, Vec<_>) = asks.drain(..).partition(|a| a.0 <= now);
        asks = rest;
        for (_, a) in ready_asks {
            match a {
                net::Ask::Idr => want_key = true,
                net::Ask::Rfi(lost, att) => {
                    if last_rfi.is_some_and(|(l, x)| (l, x) == (lost, att) || l > lost) {
                        continue;
                    }
                    last_rfi = Some((lost, att));
                    // (el frame de antes del perdido sigue entre las referencias de NVENC)
                    if st.rfi && frame_id.wrapping_sub(lost) + 1 < 16 {
                        want_recovery = true;
                    } else {
                        want_key = true;
                    }
                }
                net::Ask::Nothing => {}
            }
        }
        let (ready, rest): (Vec<_>, Vec<_>) = back.drain(..).partition(|b| b.0 <= now);
        back = rest;
        for (_, fb, idr) in ready {
            if idr && fb.interval_ms == 0 {
                want_key = true; // petición de keyframe sola, no es un informe
                continue;
            }
            if now > sent_t {
                sent_kbps = sent_bytes_iv as f64 * 8.0 / ((now - sent_t) as f64 / 1000.0);
            }
            sent_bytes_iv = 0;
            sent_t = now;
            let prev_level = d.level;
            d = rc.on_feedback(&fb, sent_kbps, at(now));
            if idr || d.level != prev_level {
                want_key = true;
            }
        }
    }
    lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let pct = |p: f64| lats.get(((lats.len() as f64 * p) as usize).min(lats.len().saturating_sub(1))).copied().unwrap_or(0.0);
    Report {
        mbps: bytes_total as f64 * 8.0 / secs / 1e6,
        level_avg: level_sum / frames_sent.max(1) as f64,
        shown_pct: shown as f64 * 100.0 / frames_sent.max(1) as f64,
        stalls,
        frozen_s: frozen_us as f64 / 1e6,
        lat_p50: pct(0.5),
        lat_p95: pct(0.95),
        fec_avg: fec_sum / frames_sent.max(1) as f64,
        frames_lost: reasm.frames_lost,
        frames: shown_frames,
    }
}

/// Las redes de la prueba.
pub fn links() -> Vec<Link> {
    let base = Link { name: "", kbps: |_| 50_000.0, delay_ms: 15.0, jitter_ms: 2.0, queue_ms: 120.0, loss: 0.0, burst_p: 0.0, burst_len: 1.0, pause: |_| None };
    vec![
        Link { name: "buena (50 Mbps)", ..base.clone() },
        Link { name: "6 Mbps", kbps: |_| 6_000.0, ..base.clone() },
        Link { name: "3 Mbps", kbps: |_| 3_000.0, ..base.clone() },
        Link { name: "wifi 2% suelta", loss: 0.02, jitter_ms: 8.0, ..base.clone() },
        Link { name: "wifi ráfagas", burst_p: 0.004, burst_len: 6.0, jitter_ms: 8.0, ..base.clone() },
        Link { name: "cae 20→4 Mbps", kbps: |t| if (20.0..40.0).contains(&t) { 4_000.0 } else { 20_000.0 }, ..base.clone() },
        Link { name: "móvil 4G", kbps: |t| 5_000.0 + 3_000.0 * (t * 0.7).sin(), delay_ms: 35.0, jitter_ms: 25.0, loss: 0.005, burst_p: 0.002, burst_len: 4.0, ..base.clone() },
        Link { name: "lejos + ráfagas", delay_ms: 60.0, burst_p: 0.003, burst_len: 8.0, jitter_ms: 10.0, ..base.clone() },
        Link { name: "móvil con pausas", kbps: |_| 40_000.0, delay_ms: 35.0, jitter_ms: 0.5, queue_ms: 400.0, pause: hotspot, ..base.clone() },
        Link { name: "pausas y 6 Mbps", kbps: |_| 6_000.0, delay_ms: 35.0, jitter_ms: 0.5, queue_ms: 400.0, pause: hotspot, ..base },
    ]
}

pub fn table(st: Strategy) -> Vec<(String, Report)> {
    // (cada red en su hilo: seguidas tardaban más de 10 min)
    let hs: Vec<_> = links().into_iter().map(|l| std::thread::spawn(move || (l.name.to_string(), run(&l, st, 60.0, 15_000, 7)))).collect();
    hs.into_iter().map(|h| h.join().unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn banco_red() {
        let todo = std::env::var_os("BANCO_TODO").is_some();
        for st in [Strategy { name: "antes", fec_on_top: true, rfi: false, sharp_pace: 0.0 }, Strategy { name: "nuevo", fec_on_top: false, rfi: false, sharp_pace: 0.0 }, Strategy { name: "nuevo + NVENC directo (RFI)", fec_on_top: false, rfi: true, sharp_pace: 0.0 }] {
        if !todo && !st.rfi {
            continue;
        }
        println!("\n== {} ==", st.name);
        println!("{:<18} {:>6} {:>5} {:>6} {:>7} {:>7} {:>6} {:>6} {:>5} {:>6}", "red", "Mbps", "nivel", "visto%", "tirones", "congel", "lat50", "lat95", "FEC%", "perd.");
        for (n, r) in table(st) {
            println!(
                "{:<18} {:>6.1} {:>5.2} {:>6.1} {:>7} {:>6.1}s {:>6.0} {:>6.0} {:>5.1} {:>6}",
                n, r.mbps, r.level_avg, r.shown_pct, r.stalls, r.frozen_s, r.lat_p50, r.lat_p95, r.fec_avg, r.frames_lost
            );
        }
        }
    }

    /// Media de 8 semillas por red (una sola engaña): `RED=5,6,8` elige las redes.
    #[test]
    #[ignore]
    fn banco_red_semillas() {
        let which = std::env::var("RED").unwrap_or("5,6,8".into());
        for n in which.split(',').filter_map(|v| v.parse::<usize>().ok()) {
            let hs: Vec<_> = (1..=8u64)
                .map(|seed| std::thread::spawn(move || run(&links()[n], Strategy { name: "", fec_on_top: false, rfi: true, sharp_pace: 0.0 }, 60.0, 15_000, seed * 7)))
                .collect();
            let r: Vec<Report> = hs.into_iter().map(|h| h.join().unwrap()).collect();
            let m = |f: fn(&Report) -> f64| r.iter().map(f).sum::<f64>() / r.len() as f64;
            println!("{:<18} {:.1} Mbps · nivel {:.2} · visto {:.1} % · {:.1} tirones · {:.1} s · lat {:.0}/{:.0} ms", links()[n].name, m(|r| r.mbps), m(|r| r.level_avg), m(|r| r.shown_pct), m(|r| r.stalls as f64), m(|r| r.frozen_s), m(|r| r.lat_p50), m(|r| r.lat_p95));
        }
    }

    #[test]
    #[ignore]
    fn banco_red_nitidez() {
        println!("{:<22} {:>5} {:>6} {:>7} {:>8} {:>9} {:>8} {:>8}", "red", "ritmo", "Mbps", "nivel", "tirones", "parado s", "lat p50", "lat p95");
        let lento = Link { name: "1 Mbps", kbps: |_| 1_000.0, ..links()[2].clone() };
        let hs: Vec<_> = links().into_iter().chain([lento]).map(|l| std::thread::spawn(move || {
            let mut out = String::new();
            for pace in [0.0, 2.5, 1.8, 1.4, 1.2] {
                let rs: Vec<Report> = (1..=4).map(|s| run(&l, Strategy { name: "", fec_on_top: false, rfi: true, sharp_pace: pace }, 40.0, 15_000, s)).collect();
                let m = |f: fn(&Report) -> f64| rs.iter().map(f).sum::<f64>() / rs.len() as f64;
                out += &format!("{:<22} {:>5} {:>6.2} {:>7.2} {:>8.1} {:>9.2} {:>8.0} {:>8.0}\n", l.name, pace, m(|r| r.mbps), m(|r| r.level_avg), m(|r| r.stalls as f64), m(|r| r.frozen_s), m(|r| r.lat_p50), m(|r| r.lat_p95));
            }
            out
        })).collect();
        for h in hs {
            print!("{}", h.join().unwrap());
        }
    }

    #[test]
    #[ignore]
    fn banco_red_traza() {
        let n: usize = std::env::var("RED").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
        let l = &links()[n];
        println!("\n== traza: {} ==", l.name);
        run_trace(l, Strategy { name: "nuevo", fec_on_top: false, rfi: false, sharp_pace: 0.0 }, 45.0, 15_000, 7, true);
    }

    #[test]
    fn red_buena_va_fluida() {
        let r = run(&links()[0], Strategy { name: "nuevo", fec_on_top: false, rfi: false, sharp_pace: 0.0 }, 20.0, 15_000, 3);
        assert!(r.shown_pct > 98.0, "{r:?}");
        assert_eq!(r.stalls, 0, "{r:?}");
    }

    /// Lo que se consiguió en la 472 (antes: 70 tirones con ráfagas, 14 s congelado al caer el
    /// ancho de banda, 17 s en 4G): que no vuelva atrás sin darnos cuenta.
    #[test]
    fn redes_malas_no_empeoran() {
        let st = Strategy { name: "nuevo", fec_on_top: false, rfi: false, sharp_pace: 0.0 };
        let l = links();
        let r = run(&l[4], st, 30.0, 15_000, 7);
        assert!(r.stalls <= 15 && r.level_avg < 0.5, "ráfagas: {r:?}");
        let r = run(&l[5], st, 45.0, 15_000, 7);
        assert!(r.frozen_s < 3.0 && r.lat_p95 < 120.0, "caída de ancho de banda: {r:?}");
        let r = run(&l[6], st, 30.0, 15_000, 7);
        assert!(r.shown_pct > 80.0, "4G: {r:?}");
    }
}
