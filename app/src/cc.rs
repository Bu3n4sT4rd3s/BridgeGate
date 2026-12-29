//! Control de congestión y adaptación (lógica pura, con tests): a partir de los informes del
//! cliente decide bitrate, % de FEC, resolución y FPS. Prioridad del proyecto: **antes se pierde
//! calidad de imagen que latencia**.
//!
//! - Bitrate: AIMD por retardo y pérdidas. Si crece la cola (retardo) o hay pérdidas fuertes, se baja
//!   rápido; si la red va limpia, se sube poco a poco hasta el máximo elegido por el usuario.
//! - FEC: proporcional a la pérdida reciente (5 % mínimo como seguro; hasta 50 %).
//! - Resolución: si el bitrate disponible da muy pocos bits por píxel, se baja un escalón
//!   (1080 → 900 → 720 → 540 → 405); se sube cuando sobra, con histéresis.
//! - FPS: solo como último recurso (en el escalón más bajo), a la mitad.

use crate::net::Feedback;
use std::time::{Duration, Instant};

/// Decisión del controlador.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decision {
    pub kbps: u32,
    pub fec_pct: u32,
    /// Escalón de resolución (0 = la pedida).
    pub level: usize,
    /// 1 = FPS completos, 2 = la mitad.
    pub fps_div: u32,
    /// Mínimo de trozos de paridad por frame (para aguantar las ráfagas de pérdidas medidas).
    pub fec_min: u32,
}

pub const SCALES: [f64; 5] = [1.0, 0.8333, 0.6667, 0.5, 0.375];

/// Tamaño de un escalón (múltiplo de 8, que les gusta a los codificadores).
pub fn level_size(base: (u32, u32), level: usize) -> (u32, u32) {
    let s = SCALES[level.min(SCALES.len() - 1)];
    let r8 = |v: u32| (((v as f64 * s) / 8.0).round() as u32 * 8).max(64);
    (r8(base.0), r8(base.1))
}

pub struct RateController {
    max_kbps: u32,
    min_kbps: u32,
    base: (u32, u32),
    fps: u32,
    kbps: f64,
    loss_ewma: f64,
    /// Racha de pérdidas seguidas reciente (decae poco a poco).
    burst: f64,
    /// Paquetes acumulados para medir la pérdida con una muestra suficiente.
    acc: (u32, u32),
    /// Lo enviado y lo entregado en los últimos informes (kbps): uno suelto de 100 ms puede caer en
    /// una pausa de la radio y parecer que no llega casi nada.
    recent: std::collections::VecDeque<(f64, f64)>,
    /// Máximo entregado recientemente (decae): lo que la red ha DEMOSTRADO aguantar.
    proven_kbps: f64,
    level: usize,
    fps_div: u32,
    last_decrease: Option<Instant>,
    last_congestion: Option<Instant>,
    last_level_change: Instant,
    /// Por debajo de cuántos bits por punto se encoge desde cada escalón.
    down: [f64; SCALES.len()],
    /// Bajada por un pico de retraso suelto: cuándo y a cuánto se iba. Si la cola se vacía enseguida
    /// (la Wi-Fi buscando redes, una pausa de la radio), se vuelve a lo de antes.
    spike: Option<(Instant, f64)>,
    last_restore: Option<Instant>,
    /// Desde cuándo llega bastante menos de lo que se envía.
    short_since: Option<Instant>,
    /// Lo que entrega la red de media cuando va bien (lenta).
    usual_kbps: f64,
    cut: Option<Cut>,
    /// Última vuelta rápida, y hasta cuándo no se intenta otra (la última salió mal).
    came_back: Option<Instant>,
    no_fast_until: Option<Instant>,
}

/// Corte de la red en curso: cuándo empezó, a cuánto se iba antes, desde cuándo vuelve a ir limpia y si
/// ya se ha probado con parte de lo de antes.
struct Cut {
    since: Instant,
    before: f64,
    calm: Option<Instant>,
    tried: bool,
}

/// Lo que puede durar un corte para volver deprisa a lo de antes: una Wi-Fi que se corta 2-4 s y sigue
/// igual de bien no ha perdido ancho de banda, y subir poco a poco eran unos 25 s viéndose borroso.
const CUT: Duration = Duration::from_secs(12);
/// Cuánto tiene que ir limpia antes de cada paso (primero a un 40 % de lo de antes, luego al 75 %).
const CUT_CALM: Duration = Duration::from_millis(800);
/// Si al volver deprisa la red se llena otra vez, era ancho de banda de verdad: no se repite en un rato.
const CUT_RETRY: Duration = Duration::from_secs(90);

/// Lo que puede durar un pico suelto antes de tomarlo por falta de ancho de banda.
const SPIKE: Duration = Duration::from_millis(1200);

/// Con la pantalla casi quieta (menos de `FEW_KBPS` y del 30 % de lo permitido) van unos pocos paquetes
/// por informe: que falten algunos no dice cuánto aguanta la red, salvo que dure al menos `FEW_TIME`.
const FEW_KBPS: f64 = 1_000.0;
const FEW_TIME: Duration = Duration::from_millis(500);

/// Bits por píxel y frame por debajo de los cuales la imagen se emborrona (H.264/HEVC aprox.).
const BPP_DOWN: f64 = 0.045;
/// Por encima de esto en el escalón superior, merece la pena subir resolución. Debe quedar poco por
/// encima de BPP_DOWN (histéresis justa): con 0,09 un máximo de 8 Mbps nunca volvía a 1080p60.
const BPP_UP: f64 = 0.056;

impl Decision {
    /// Bitrate para el codificador: el total menos lo que ocupa la paridad del FEC (así lo que sale
    /// por la red es `kbps`, no `kbps` + FEC).
    pub fn video_kbps(&self) -> u32 {
        (self.kbps as u64 * 100 / (100 + self.fec_pct as u64)).max(300) as u32
    }
}

impl RateController {
    pub fn new(max_kbps: u32, base: (u32, u32), fps: u32, now: Instant) -> Self {
        Self {
            max_kbps,
            min_kbps: 500.min(max_kbps),
            base,
            fps: fps.max(1),
            // Arranque prudente: 70 % del máximo; sube solo si la red lo permite.
            kbps: max_kbps as f64 * 0.7,
            loss_ewma: 0.0,
            burst: 0.0,
            acc: (0, 0),
            recent: Default::default(),
            proven_kbps: 0.0,
            level: 0,
            fps_div: 1,
            last_decrease: None,
            last_congestion: None,
            last_level_change: now,
            down: [BPP_DOWN; SCALES.len()],
            spike: None,
            last_restore: None,
            short_since: None,
            usual_kbps: 0.0,
            cut: None,
            came_back: None,
            no_fast_until: None,
        }
    }

    /// Prototipo de nitidez: se encoge menos. Con HEVC y el realce del PC1, a la misma velocidad se ve
    /// mejor uno o dos escalones más grande (investigacion/plan-nitidez.md).
    pub fn sharp(mut self) -> Self {
        self.down = [0.043, 0.021, 0.016, 0.018, BPP_DOWN];
        self
    }

    /// Entra en un vídeo que ya va a `kbps` para otros: empieza por ahí (o por su máximo) y no por el
    /// arranque prudente, que les bajaba la calidad a todos durante varios segundos. Si su red no lo
    /// aguanta, baja a los 300 ms como siempre.
    pub fn join(&mut self, kbps: u32) {
        self.kbps = self.kbps.max(kbps as f64).min(self.max_kbps as f64);
    }

    pub fn decision(&self) -> Decision {
        Decision { kbps: self.kbps.round() as u32, fec_pct: self.fec_pct(), level: self.level, fps_div: self.fps_div, fec_min: self.fec_min() }
    }

    fn fec_pct(&self) -> u32 {
        (5.0 + self.loss_ewma * 400.0).clamp(5.0, 50.0).round() as u32
    }

    /// Ráfagas de 2 o más: tantos trozos de paridad como la racha (+1), hasta 12.
    fn fec_min(&self) -> u32 {
        if self.burst < 1.5 { 0 } else { (self.burst.ceil() as u32 + 1).min(12) }
    }

    fn bpp(&self, level: usize, fps_div: u32) -> f64 {
        let (w, h) = level_size(self.base, level);
        // con FEC, parte del bitrate no es imagen
        let video_kbps = self.kbps / (1.0 + self.fec_pct() as f64 / 100.0);
        video_kbps * 1000.0 / (w as f64 * h as f64 * (self.fps / fps_div) as f64)
    }

    /// `sent_kbps`: lo que el host envió de verdad en ese intervalo. Si es poco (escritorio quieto,
    /// menú estático…), lo entregado también es poco y NO indica falta de ancho de banda.
    pub fn on_feedback(&mut self, fb: &Feedback, sent_kbps: f64, now: Instant) -> Decision {
        // Pérdida sobre al menos 40 paquetes: con la pantalla casi quieta llegan muy pocos por
        // informe y 1 perdido de 8 parecería un 12 % (falsas congestiones → resolución por los suelos).
        let qd_ms = fb.queue_delay_us as f64 / 1000.0;
        self.acc.0 += fb.received;
        self.acc.1 += fb.lost;
        let total = self.acc.0 + self.acc.1;
        let loss = if total >= 40 {
            let l = self.acc.1 as f64 / total as f64;
            self.acc = (0, 0);
            // (con la cola llena, lo que se pierde lo tira el router por exceso: más paridad sería
            // más exceso; eso lo arregla bajar el bitrate)
            let w = if qd_ms > 40.0 { 0.05 } else { 0.2 };
            self.loss_ewma = self.loss_ewma * (1.0 - w) + l * w;
            l
        } else {
            0.0
        };
        // Rachas de pérdidas con la cola vacía = la Wi-Fi (se arreglan con paridad); con la cola
        // llena son el router tirando lo que no cabe (eso se arregla bajando el bitrate, no con más).
        self.burst *= 0.995;
        if qd_ms < 15.0 {
            self.burst = self.burst.max(fb.burst as f64);
        }
        let since_dec = self.last_decrease.map_or(Duration::MAX, |t| now - t);

        // Lo que llega de verdad (para no pedir más de lo que la red está entregando).
        let delivered_kbps = if fb.interval_ms > 0 { fb.bytes as f64 * 8.0 / fb.interval_ms as f64 } else { 0.0 };

        self.proven_kbps = (self.proven_kbps * 0.998).max(delivered_kbps);
        self.recent.push_back((sent_kbps, delivered_kbps));
        if self.recent.len() > 2 {
            self.recent.pop_front();
        }
        let n = self.recent.len() as f64;
        let (sent_avg, delivered_avg) = self.recent.iter().fold((0.0, 0.0), |a, r| (a.0 + r.0 / n, a.1 + r.1 / n));
        let short = delivered_avg > 0.0 && delivered_avg < sent_avg * 0.8;
        self.short_since = if short { self.short_since.or(Some(now)) } else { None };
        let few = sent_avg < FEW_KBPS && sent_avg < self.kbps * 0.3;
        let short = short && (!few || self.short_since.is_some_and(|t| now - t >= FEW_TIME));

        // Pérdidas sueltas (típicas de la Wi-Fi) las arregla el FEC: solo cuentan si son muchas.
        // Pérdidas con la cola vacía (Wi-Fi, ráfagas): cuenta la media, no una muestra suelta (una
        // ráfaga de 10 en 40 paquetes no es falta de ancho de banda y el FEC ya la cubre). Si se
        // mantienen (p. ej. un limitador del operador que tira sin encolar), sí se baja.
        let loss_q = if qd_ms > 8.0 { loss } else { self.loss_ewma };
        let severe = qd_ms > 40.0 || loss_q > 0.15;
        // (pérdidas sin cola: la Wi-Fi; bajar el bitrate no las arregla, el FEC sí)
        let mild = qd_ms > 20.0 || loss_q > 0.06;
        let clean = qd_ms < 15.0 && !short && fb.received > 0 && fb.lost * 50 <= fb.received + fb.lost;
        if severe && (self.cut.as_ref().is_some_and(|c| c.tried) || self.came_back.is_some_and(|t| now - t < Duration::from_secs(8))) {
            self.no_fast_until = Some(now + CUT_RETRY);
            self.came_back = None;
            self.cut = None;
        } else if severe && self.cut.is_none() && self.no_fast_until.is_none_or(|t| now >= t) {
            // (sin pasar de lo que se estaba entregando; con la pantalla quieta, como mucho la mitad del máximo)
            let before = self.kbps.min((self.usual_kbps * 1.2).max(self.max_kbps as f64 * 0.5));
            self.cut = Some(Cut { since: now, before, calm: None, tried: false });
        } else if clean && self.cut.is_none() {
            self.usual_kbps += (delivered_kbps - self.usual_kbps) * 0.02;
        }
        if self.spike.is_some_and(|(t, _)| now - t > SPIKE) || (loss > 0.05 && self.spike.is_some()) {
            self.spike = None; // (no era un pico: es la red de verdad)
        }
        if let Some((_, before)) = self.spike.filter(|_| qd_ms < 15.0 && !short) {
            self.kbps = self.kbps.max(before * 0.95);
            self.spike = None;
            self.last_restore = Some(now);
        } else if severe && since_dec > Duration::from_millis(300) {
            // Bajada fuerte, sin pasar de lo que realmente está llegando.
            let mut next = self.kbps * 0.7;
            // Solo si la red se "come" parte de lo enviado, lo entregado marca su capacidad real.
            if short {
                next = next.min(delivered_avg * 0.9);
            }
            // Solo retraso, sin pérdidas: casi siempre es el PC2 atascado (p. ej. cargando un juego),
            // no la red → no bajar del 60 % de lo que la red ya ha demostrado aguantar.
            // (si lo entregado se queda corto, el ancho de banda ha bajado de verdad: sin suelo)
            // Solo vale para un pico suelto o si el PC2 casi no manda nada (atascado): si se repite
            // en pocos segundos mandando lo pedido, la cola es de verdad y hay que seguir bajando.
            let isolated = self.last_congestion.is_none_or(|t| now - t > Duration::from_secs(5));
            let host_stuck = sent_kbps < self.kbps * 0.5;
            if loss < 0.05 && (isolated || host_stuck) && !short {
                next = next.max(self.proven_kbps * 0.6);
                // (mandando mucho menos de lo permitido, el retraso no lo causa el vídeo: bajar el
                // máximo no lo arregla y solo estropeaba la resolución)
                if sent_kbps < self.kbps * 0.3 {
                    next = next.max(self.kbps * 0.9);
                }
            }
            // (uno cada 20 s como mucho: si se repite más, es la red)
            if isolated && loss < 0.05 && self.last_restore.is_none_or(|t| now - t > Duration::from_secs(20)) {
                self.spike = Some((now, self.kbps));
            }
            self.kbps = next;
            self.last_decrease = Some(now);
            self.last_congestion = Some(now);
        } else if mild && since_dec > Duration::from_millis(500) {
            self.kbps *= 0.9;
            self.last_decrease = Some(now);
            self.last_congestion = Some(now);
        } else if !mild && since_dec > Duration::from_secs(1) {
            // Subida suave (~+6 % por segundo con informes cada 100 ms), pero sin alejarse mucho de lo
            // demostrado: con la pantalla quieta no se sube "a ciegas" (si no, al empezar el movimiento
            // se mandaría de golpe más de lo que aguanta la red → picos de latencia).
            let limit = (self.proven_kbps * 2.0).max(self.max_kbps as f64 * 0.5);
            if self.kbps < limit {
                self.kbps = (self.kbps * 1.006 + 20.0).min(limit.max(self.kbps));
            } else if sent_kbps < self.kbps * 0.5 {
                self.kbps = (self.kbps * 0.995).max(limit); // poco a poco hacia lo demostrado
            }
        }
        self.after_cut(clean, now);
        self.kbps = self.kbps.clamp(self.min_kbps as f64, self.max_kbps as f64);

        self.adapt_level(now);
        self.decision()
    }

    /// Tras un corte corto, vuelve deprisa a lo de antes: en dos pasos, por si la red ya no da para tanto.
    fn after_cut(&mut self, clean: bool, now: Instant) {
        let Some(c) = self.cut.as_mut() else { return };
        if now - c.since > CUT {
            self.cut = None;
            return;
        }
        c.calm = if clean { c.calm.or(Some(now)) } else { None };
        if c.calm.is_none_or(|t| now - t < CUT_CALM) {
            return;
        }
        let before = c.before;
        if !c.tried {
            c.tried = true;
            c.calm = Some(now);
            self.kbps = self.kbps.max(before * 0.4);
            // (lo perdido fue el corte: no hace falta seguir gastando la mitad en paridad)
            self.loss_ewma = self.loss_ewma.min(0.02);
            return;
        }
        self.cut = None;
        self.came_back = Some(now);
        self.kbps = self.kbps.max(before * 0.75);
        // La resolución, de una vez a la que corresponde (cada cambio es un codificador y una imagen
        // completa nuevos: subiendo de escalón en escalón eran cuatro).
        let fits = |l: usize| self.bpp(l, 1) > self.down[l] * BPP_UP / BPP_DOWN;
        if let Some(l) = (0..self.level).find(|&l| fits(l)) {
            self.level = l;
            self.fps_div = 1;
            self.last_level_change = now;
        }
    }

    fn adapt_level(&mut self, now: Instant) {
        let since_change = now - self.last_level_change;
        let calm = self.last_congestion.is_none_or(|t| now - t > Duration::from_secs(4));
        let last = SCALES.len() - 1;
        // Solo se baja resolución si el bitrate está limitado DE VERDAD: por congestión reciente o por
        // el máximo elegido por el usuario (no porque la pantalla esté quieta y se envíe poco).
        let congested = self.last_congestion.is_some_and(|t| now - t < Duration::from_secs(10));
        let at_max = self.kbps >= self.max_kbps as f64 * 0.95;
        if (congested || at_max) && self.spike.is_none() && self.bpp(self.level, self.fps_div) < self.down[self.level] && since_change > Duration::from_secs(3) {
            if self.level < last {
                self.level += 1;
                self.last_level_change = now;
            } else if self.fps_div == 1 && self.bpp(self.level, 1) < BPP_DOWN * 0.66 {
                self.fps_div = 2; // último recurso
                self.last_level_change = now;
            }
        } else if calm && since_change > Duration::from_secs(6) {
            if self.fps_div == 2 && self.bpp(self.level, 1) > BPP_DOWN * 1.3 {
                self.fps_div = 1;
                self.last_level_change = now;
            } else if self.fps_div == 1 && self.level > 0 && self.bpp(self.level - 1, 1) > self.down[self.level - 1] * BPP_UP / BPP_DOWN {
                self.level -= 1;
                self.last_level_change = now;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fb(received: u32, lost: u32, kbps: f64, qd_ms: u32) -> Feedback {
        Feedback { interval_ms: 100, received, lost, bytes: (kbps * 100.0 / 8.0) as u32, queue_delay_us: qd_ms * 1000, frames_lost: 0, burst: 0 }
    }

    #[test]
    fn escalones() {
        assert_eq!(level_size((1920, 1080), 0), (1920, 1080));
        assert_eq!(level_size((1920, 1080), 2), (1280, 720));
        assert_eq!(level_size((1920, 1080), 3), (960, 544));
    }

    #[test]
    fn red_limpia_sube_hasta_el_maximo() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let mut d = c.decision();
        for i in 1..=600 {
            d = c.on_feedback(&fb(500, 0, d.kbps as f64, 2), d.kbps as f64, t0 + Duration::from_millis(100 * i));
        }
        assert_eq!(d.kbps, 15_000);
        assert_eq!(d.fec_pct, 5);
        assert_eq!(d.level, 0);
    }

    #[test]
    fn el_segundo_invitado_no_baja_la_calidad() {
        let t0 = Instant::now();
        let ms = |i: u64| t0 + Duration::from_millis(100 * i);
        // el vídeo va a 15 Mbps; entra otro con la misma red: ni un momento por debajo
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        c.join(15_000);
        let mut d = c.decision();
        assert_eq!(d.kbps, 15_000);
        for i in 1..=100 {
            d = c.on_feedback(&fb(500, 0, 15_000.0, 2), 15_000.0, ms(i));
            assert!(d.kbps >= 14_900 && d.level == 0, "{d:?}");
        }
        // el vídeo va peor que el arranque prudente, o por encima de su máximo
        let mut c = RateController::new(10_000, (1920, 1080), 60, t0);
        c.join(2_000);
        assert_eq!(c.decision().kbps, 7_000);
        c.join(40_000);
        assert_eq!(c.decision().kbps, 10_000);
        // su red solo da 4 Mbps: baja a lo que da en menos de un segundo
        for i in 1..=8 {
            d = c.on_feedback(&fb(340, 60, 4_000.0, 60), d.kbps as f64, ms(i));
        }
        assert!(d.kbps <= 4_000, "{d:?}");
    }

    #[test]
    fn con_nitidez_se_encoge_menos() {
        // máximo de 1 Mbps a 720p60 en red limpia: hoy acaba en 640×360; con nitidez, en 1064×600
        let run = |mut c: RateController, t0: Instant| {
            let mut d = c.decision();
            for i in 1..=600 {
                d = c.on_feedback(&fb(100, 0, d.kbps as f64, 2), d.kbps as f64, t0 + Duration::from_millis(100 * i));
            }
            d
        };
        let t0 = Instant::now();
        for (kbps, hoy, nuevo) in [(500, 4, 2), (1_000, 3, 1), (2_000, 1, 1), (4_000, 0, 0)] {
            let c = || RateController::new(kbps, (1280, 720), 60, t0);
            assert_eq!((run(c(), t0).level, run(c().sharp(), t0).level), (hoy, nuevo), "{kbps}");
        }
    }

    #[test]
    fn congestion_baja_rapido_y_sube_fec() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let start = c.decision().kbps;
        // la red solo entrega 4 Mbps, con cola creciente y 15 % de pérdidas
        let mut d = c.decision();
        for i in 1..=20 {
            d = c.on_feedback(&fb(340, 60, 4_000.0, 60), d.kbps as f64, t0 + Duration::from_millis(100 * i));
        }
        assert!(d.kbps < start / 2, "{d:?}");
        assert!(d.kbps <= 4_000, "no debe pedir más de lo que llega: {d:?}");
        assert!(d.fec_pct >= 25, "{d:?}");
    }

    #[test]
    fn poco_ancho_de_banda_baja_resolucion_antes_que_fps() {
        let t0 = Instant::now();
        let mut c = RateController::new(2_000, (1920, 1080), 60, t0);
        let mut d = c.decision();
        let mut t = t0;
        for _ in 0..200 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(200, 0, d.kbps as f64, 2), d.kbps as f64, t);
        }
        // 2 Mbps a 1080p60 es muy poco → baja de resolución, y los FPS siguen enteros
        assert!(d.level >= 2, "{d:?}");
        assert_eq!(d.fps_div, 1, "{d:?}");
    }

    #[test]
    fn red_muy_mala_llega_a_bajar_fps() {
        let t0 = Instant::now();
        let mut c = RateController::new(500, (1920, 1080), 60, t0);
        let mut d = c.decision();
        let mut t = t0;
        for _ in 0..400 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(100, 0, d.kbps as f64, 2), d.kbps as f64, t);
        }
        assert_eq!(d.level, SCALES.len() - 1);
        assert_eq!(d.fps_div, 2);
    }

    #[test]
    fn escritorio_quieto_no_hunde_el_bitrate() {
        // Llega poco porque se envía poco (nada se mueve) y hay un pico de retardo puntual:
        // la bajada debe ser la normal (×0,7), no hasta lo "entregado".
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let start = c.decision().kbps as f64;
        let d = c.on_feedback(&fb(20, 0, 300.0, 60), 300.0, t0 + Duration::from_millis(100));
        assert!(d.kbps as f64 >= start * 0.69, "{d:?}");
        assert_eq!(d.level, 0);
    }

    #[test]
    fn pantalla_quieta_no_sube_a_ciegas() {
        // Se envían solo 1,5 Mbps (escritorio quieto) en red limpia: no debe subir al máximo,
        // sino quedarse cerca de lo demostrado (×2, mínimo la mitad del máximo).
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let mut d = c.decision();
        for i in 1..=600 {
            d = c.on_feedback(&fb(100, 0, 1_500.0, 1), 1_500.0, t0 + Duration::from_millis(100 * i));
        }
        assert!(d.kbps <= 7_600, "{d:?}");
        assert_eq!((d.level, d.fps_div), (0, 1), "sin congestión no se baja resolución: {d:?}");
    }

    #[test]
    fn con_8_mbps_vuelve_a_1080p() {
        // Caso real: máximo 8 Mbps, una congestión al cargar un juego baja a 720p; con la red limpia
        // después debe volver a 1080p (antes se quedaba en 720p toda la sesión).
        let t0 = Instant::now();
        let mut c = RateController::new(8_000, (1920, 1080), 60, t0);
        let mut t = t0;
        let mut d = c.decision();
        for _ in 0..80 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(300, 60, 2_000.0, 80), d.kbps as f64, t);
        }
        assert!(d.level >= 2, "{d:?}");
        for _ in 0..1200 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(700, 2, d.kbps as f64, 2), d.kbps as f64, t);
        }
        assert_eq!(d.level, 0, "{d:?}");
    }

    #[test]
    fn se_recupera_la_resolucion_cuando_mejora() {
        let t0 = Instant::now();
        let mut c = RateController::new(20_000, (1920, 1080), 60, t0);
        let mut t = t0;
        let mut d = c.decision();
        // mala racha
        for _ in 0..60 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(300, 80, 1_500.0, 80), d.kbps as f64, t);
        }
        assert!(d.level > 0, "{d:?}");
        // red limpia durante un buen rato
        for _ in 0..1500 {
            t += Duration::from_millis(100);
            d = c.on_feedback(&fb(1000, 0, d.kbps as f64, 1), d.kbps as f64, t);
        }
        assert_eq!(d.level, 0, "{d:?}");
        assert!(d.kbps > 15_000, "{d:?}");
    }

    #[test]
    fn pocas_perdidas_con_pocos_paquetes_no_bajan_la_resolucion() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let mut d = c.decision();
        // Escritorio casi quieto: 8 paquetes por informe y de vez en cuando se pierde 1 (~1-2 %).
        for i in 1..=600u64 {
            let lost = if i % 7 == 0 { 1 } else { 0 };
            d = c.on_feedback(&fb(8, lost, 800.0, 3), 800.0, t0 + Duration::from_millis(100 * i));
        }
        assert_eq!(d.level, 0, "no debe bajar de 1080p");
    }

    #[test]
    fn atasco_del_host_sin_perdidas_no_hunde_la_calidad() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let mut d = c.decision();
        // 20 s de red buena a ~12 Mbps
        for i in 1..=200u64 {
            d = c.on_feedback(&fb(300, 0, 12_000.0, 3), 12_000.0, t0 + Duration::from_millis(100 * i));
        }
        // 5 s con el PC2 atascado: pocos paquetes y mucho retraso, sin pérdidas
        for i in 201..=250u64 {
            d = c.on_feedback(&fb(20, 0, 600.0, 90), 600.0, t0 + Duration::from_millis(100 * i));
        }
        assert!(d.kbps >= 5_000, "bajó a {}", d.kbps);
        assert_eq!(d.level, 0);
    }

    /// Partida del 23-12: cada minuto, un pico de retraso de un invitado bajaba a los dos de 1080p a
    /// 900p o 720p durante 6-15 s.
    #[test]
    fn un_pico_de_retraso_cada_minuto_no_baja_la_calidad() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let mut low = 0;
        for i in 1..=3000u64 {
            // (300 ms casi sin llegar nada y luego todo junto)
            let f = match i % 600 {
                300..=302 => fb(60, 0, 1_500.0, 150),
                303 => fb(1_200, 0, 40_000.0, 60),
                _ => fb(500, 0, 11_000.0, 4),
            };
            let d = c.on_feedback(&f, 11_000.0, t0 + Duration::from_millis(100 * i));
            assert_eq!(d.level, 0, "informe {i}: {d:?}");
            low += (i > 200 && d.kbps < 11_000) as u32;
        }
        assert!(low <= 40, "{low} informes por debajo de lo que necesita");
    }

    #[test]
    fn si_el_retraso_no_se_va_baja_igual() {
        let t0 = Instant::now();
        let mut c = RateController::new(15_000, (1920, 1080), 60, t0);
        let ms = |i: u64| t0 + Duration::from_millis(100 * i);
        for i in 1..=200 {
            c.on_feedback(&fb(500, 0, 11_000.0, 3), 11_000.0, ms(i));
        }
        // la red pasa a dar 3 Mbps, sin pérdidas, con la cola llena
        let mut d = c.decision();
        for i in 201..=240 {
            d = c.on_feedback(&fb(130, 0, 3_000.0, 120), d.kbps as f64, ms(i));
        }
        assert!(d.kbps <= 3_000 && d.level > 0, "{d:?}");
    }

    /// Pruebas del 24-12: 720p30 casi sin movimiento (0,5 Mbps de 8). El retraso sube a
    /// 25 ms y luego a 68 ms, justo cuando llega menos de lo enviado, y se pasa solo.
    #[test]
    fn con_poco_movimiento_un_bache_no_hunde_la_calidad() {
        let t0 = Instant::now();
        let mut c = RateController::new(8_000, (1280, 720), 30, t0);
        for i in 1..=3000u64 {
            let f = match i % 300 {
                100 => fb(5, 0, 500.0, 25),
                101..=103 => fb(5, 0, 480.0, 18),
                104 => fb(3, 0, 200.0, 68),
                105 => fb(9, 0, 950.0, 30),
                _ => fb(5, 0, 500.0, 5),
            };
            let d = c.on_feedback(&f, 500.0, t0 + Duration::from_millis(100 * i));
            assert!(d.level == 0 && d.kbps >= 2_500, "informe {i}: {d:?}");
        }
    }

    /// Lo mismo, pero la red se queda de verdad en 250 kbps: tiene que bajar igual, y pronto.
    #[test]
    fn con_poco_movimiento_una_red_hundida_si_baja() {
        let t0 = Instant::now();
        let mut c = RateController::new(8_000, (1280, 720), 30, t0);
        let ms = |i: u64| t0 + Duration::from_millis(100 * i);
        for i in 1..=100 {
            c.on_feedback(&fb(5, 0, 500.0, 5), 500.0, ms(i));
        }
        let mut d = c.decision();
        for i in 101..=112 {
            d = c.on_feedback(&fb(3, 0, 250.0, ((i - 100) * 50) as u32), 500.0, ms(i));
        }
        assert_eq!(d.kbps, 500, "{d:?}");
    }

    /// Una red simulada: `cap` kbps y una cola de hasta 500 ms. Devuelve por informe (100 ms) la decisión
    /// y el retraso.
    fn simulate(secs: u64, mbps_max: u32, cap: impl Fn(u64) -> f64) -> Vec<(Decision, f64)> {
        let t0 = Instant::now();
        let mut c = RateController::new(mbps_max * 1000, (1920, 1080), 60, t0);
        let (mut queue, mut out) = (0.0f64, Vec::new()); // (kbit en cola)
        for i in 1..=secs * 10 {
            let sent = c.decision().kbps as f64 * 0.8;
            let cap = cap(i);
            queue += sent * 0.1;
            let got = queue.min(cap * 0.1);
            queue -= got;
            let lost = (queue - 12_000.0 * 0.5).max(0.0); // (lo que no cabe en el router)
            queue -= lost;
            let qd = if cap > 0.0 { (queue / cap * 1000.0).min(600.0) } else { 600.0 };
            if got > 0.0 {
                let pk = |kbit: f64| (kbit / 10.0).round() as u32;
                let d = c.on_feedback(&fb(pk(got).max(1), pk(lost), got * 10.0, qd as u32), sent, t0 + Duration::from_millis(100 * i));
                out.push((d, qd));
            } else {
                out.push((c.decision(), qd));
            }
        }
        out
    }

    /// Partida del 27-12: una Wi-Fi que va a 13 Mbps y se corta 3 s cada 100. Antes, ~25 s de imagen
    /// borrosa tras cada corte.
    #[test]
    fn tras_un_corte_corto_vuelve_pronto() {
        let r = simulate(420, 15, |i| match i % 1000 {
            600..=604 | 610..=615 | 622..=629 => 300.0,
            600..=629 => 2_000.0,
            _ => 25_000.0,
        });
        for start in [630, 1630, 2630, 3630] {
            let back = (start..r.len()).find(|&i| r[i].0.level == 0 && r[i].0.kbps >= 9_000).unwrap() - start;
            assert!(back <= 60, "corte en {start}: {back} informes en volver a 1080p");
        }
        let low = r.iter().skip(100).filter(|(d, _)| d.level >= 2).count();
        assert!(low < 4 * 70, "{low} informes por debajo de 900p");
    }

    /// Si lo que ha pasado es que la red da menos, no se insiste: como mucho un intento cada 90 s.
    #[test]
    fn si_la_red_da_menos_no_insiste() {
        let r = simulate(240, 15, |i| if i < 600 { 25_000.0 } else { 4_000.0 });
        let bad = r.iter().skip(700).filter(|(_, q)| *q > 100.0).count();
        assert!(bad < 60, "{bad} informes con más de 100 ms de cola de {}", r.len() - 700);
    }
}
