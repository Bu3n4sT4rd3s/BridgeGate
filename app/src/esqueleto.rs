//! Lado del PC1 del prototipo «Esqueleto y Detalle» (investigacion/prototipo-esqueleto-plan.md):
//! cuándo pintar el esqueleto de una captura en vez de esperar a su detalle, y la cadena de
//! imágenes del esqueleto. Lógica pura (sin Windows) para poder probarla.

use std::collections::VecDeque;

/// Lo máximo que se espera al detalle antes de pintar el esqueleto.
pub const WAIT_MAX_US: u64 = 80_000;
/// Margen sobre el retraso normal entre carriles.
pub const WAIT_MARGIN_US: u64 = 4_000;
/// Espera hasta tener medidas.
pub const WAIT_START_US: u64 = 30_000;

/// Decide qué se pinta: el detalle en cuanto llega; el esqueleto de una captura más nueva que lo
/// último pintado solo si su detalle no ha llegado tras el retraso normal entre los dos carriles
/// (mediana de los últimos + 4 ms, como mucho 80 ms). Sin esa espera, con cola en la red, el
/// esqueleto de la imagen siguiente llega siempre antes que el detalle de esta y lo taparía.
#[derive(Default)]
pub struct Presenter {
    /// Retrasos recientes detalle − esqueleto de la misma captura (µs).
    lags: VecDeque<u64>,
    /// Llegadas recientes de esqueletos: (captura, llegada).
    arrivals: VecDeque<(u64, u64)>,
    /// Captura de lo último pintado (detalle o esqueleto).
    last_shown: u64,
    /// Esqueletos esperando a su detalle: (captura, cuándo pintarlo). Cada uno con su plazo: si el
    /// nuevo sustituyera al anterior, sin detalle no vencería nunca ninguno.
    pending: VecDeque<(u64, u64)>,
    /// Pintados: detalle y esqueleto.
    pub shown_detail: u64,
    pub shown_skel: u64,
}

impl Presenter {
    pub fn wait_us(&self) -> u64 {
        if self.lags.len() < 5 {
            return WAIT_START_US;
        }
        let mut v: Vec<u64> = self.lags.iter().copied().collect();
        v.sort_unstable();
        (v[v.len() / 2] + WAIT_MARGIN_US).min(WAIT_MAX_US)
    }

    /// Ha llegado (y se ha decodificado) el esqueleto de la captura `cap`.
    pub fn on_skel(&mut self, cap: u64, now: u64) {
        self.arrivals.push_back((cap, now));
        if self.arrivals.len() > 120 {
            self.arrivals.pop_front();
        }
        if cap > self.last_shown {
            if self.pending.len() >= 30 {
                self.pending.pop_front();
            }
            self.pending.push_back((cap, now + self.wait_us()));
        }
    }

    /// Ha llegado el detalle de la captura `cap`. Devuelve si hay que pintarlo (no si ya se pintó
    /// algo más nuevo).
    pub fn on_detail(&mut self, cap: u64, now: u64) -> bool {
        if let Some(&(_, arr)) = self.arrivals.iter().find(|a| a.0 == cap) {
            self.lags.push_back(now.saturating_sub(arr));
            if self.lags.len() > 60 {
                self.lags.pop_front();
            }
        } else if self.arrivals.back().is_some_and(|a| a.0 < cap) {
            // (el detalle llegó antes que su esqueleto: retraso 0)
            self.lags.push_back(0);
            if self.lags.len() > 60 {
                self.lags.pop_front();
            }
        }
        if cap < self.last_shown {
            return false;
        }
        self.last_shown = cap;
        self.pending.retain(|(c, _)| *c > cap);
        self.shown_detail += 1;
        true
    }

    /// Cuándo vence el esqueleto pendiente (para no dormir más).
    pub fn deadline(&self) -> Option<u64> {
        self.pending.iter().map(|p| p.1).min()
    }

    /// ¿Toca pintar ya el esqueleto pendiente? Devuelve su captura.
    pub fn due(&mut self, now: u64) -> Option<u64> {
        // (de los que ya han vencido, el más nuevo)
        let cap = self.pending.iter().filter(|(_, at)| *at <= now).map(|p| p.0).max()?;
        self.pending.retain(|(c, _)| *c > cap);
        if cap <= self.last_shown {
            return None;
        }
        self.last_shown = cap;
        self.shown_skel += 1;
        Some(cap)
    }
}

/// Cadena del esqueleto en el PC1: qué imágenes se pueden decodificar y cuándo pedir una clave.
#[derive(Default)]
pub struct Chain {
    next: Option<u32>,
    broken: bool,
    last_ask_us: Option<u64>,
}

pub enum Step {
    /// Se puede decodificar.
    Decode,
    /// No (falta una anterior); si `ask`, pedir una imagen clave ahora.
    Skip { ask: bool },
}

impl Chain {
    pub fn push(&mut self, id: u32, key: bool, now_us: u64) -> Step {
        let gap = self.next.is_some_and(|n| n != id);
        if key {
            self.broken = false;
        } else if gap || self.next.is_none() {
            self.broken = true;
        }
        if self.broken {
            let ask = self.last_ask_us.is_none_or(|t| now_us.saturating_sub(t) > 300_000);
            if ask {
                self.last_ask_us = Some(now_us);
            }
            return Step::Skip { ask };
        }
        self.next = Some(id.wrapping_add(1));
        Step::Decode
    }
}

/// Pérdidas provocadas en el detalle para probar (`PUENTE_PERDIDA_DETALLE=prob_ráfaga,longitud`,
/// p. ej. `0.004,6`): ráfagas como las de una wifi mala, solo en el vídeo principal.
pub struct LossSim {
    p: f64,
    len: f64,
    in_burst: bool,
    rng: u64,
    pub dropped: u64,
}

impl LossSim {
    pub fn from_env() -> Option<Self> {
        Self::from_var("PUENTE_PERDIDA_DETALLE", 0x9E37_79B9_7F4A_7C15)
    }

    pub fn from_var(name: &str, seed: u64) -> Option<Self> {
        let v = std::env::var(name).ok()?;
        let mut it = v.split(',').map(|x| x.trim().parse::<f64>());
        let p = it.next()?.ok()?;
        let len = it.next().and_then(|x| x.ok()).unwrap_or(6.0).max(1.0);
        Some(Self::new(p, len, seed))
    }

    pub fn new(p: f64, len: f64, seed: u64) -> Self {
        Self { p, len, in_burst: false, rng: seed.max(1), dropped: 0 }
    }

    fn f(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }

    /// ¿Se tira este paquete?
    pub fn drop_packet(&mut self) -> bool {
        if self.in_burst {
            self.in_burst = self.f() > 1.0 / self.len;
        } else {
            self.in_burst = self.f() < self.p;
        }
        let d = self.in_burst && self.f() < 0.7;
        self.dropped += d as u64;
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presenter_espera_al_detalle() {
        let mut p = Presenter::default();
        // el detalle llega siempre 10 ms después que su esqueleto: aprende a esperar ~14 ms
        for i in 0..20u64 {
            let cap = i * 16_667;
            let t = 1_000_000 + cap;
            p.on_skel(cap, t);
            assert_eq!(p.due(t + 9_000), None, "no debe adelantarse al detalle (imagen {i})");
            assert!(p.on_detail(cap, t + 10_000));
            assert_eq!(p.due(t + 50_000), None, "con el detalle pintado, el esqueleto sobra");
        }
        assert_eq!(p.wait_us(), 14_000);
        assert_eq!(p.shown_skel, 0);
        // un detalle que no llega: a los 14 ms, el esqueleto
        let cap = 20 * 16_667;
        let t = 1_000_000 + cap;
        p.on_skel(cap, t);
        assert_eq!(p.deadline(), Some(t + 14_000));
        assert_eq!(p.due(t + 13_000), None);
        assert_eq!(p.due(t + 14_000), Some(cap));
        // y si luego llega ese detalle tarde, ya no se pinta (ya se pintó esa captura) …
        assert!(p.on_detail(cap, t + 40_000));
        // … pero uno más viejo, no
        assert!(!p.on_detail(cap - 16_667, t + 41_000));
        // el esqueleto de una captura ya pintada no queda pendiente
        p.on_skel(cap, t + 42_000);
        assert_eq!(p.deadline(), None);
    }

    /// El detalle se corta del todo: los esqueletos tienen que irse pintando aunque lleguen seguidos.
    #[test]
    fn presenter_sin_detalle_pinta_esqueletos() {
        let mut p = Presenter::default();
        for i in 0..20u64 {
            let (cap, t) = (i * 16_667, 1_000_000 + i * 16_667);
            p.on_skel(cap, t);
            assert!(p.on_detail(cap, t + 25_000));
        }
        let mut painted = 0;
        for i in 20..50u64 {
            let (cap, t) = (i * 16_667, 1_000_000 + i * 16_667);
            painted += p.due(t).is_some() as u32;
            p.on_skel(cap, t);
        }
        assert!(painted >= 25, "pintados {painted} de 30");
    }

    #[test]
    fn presenter_espera_maxima() {
        let mut p = Presenter::default();
        for i in 0..10u64 {
            p.on_skel(i, i * 1000);
            p.on_detail(i, i * 1000 + 500_000 - 1); // retraso enorme
        }
        assert_eq!(p.wait_us(), WAIT_MAX_US);
    }

    #[test]
    fn cadena_del_esqueleto() {
        let mut c = Chain::default();
        assert!(matches!(c.push(1, false, 0), Step::Skip { ask: true })); // sin clave aún
        assert!(matches!(c.push(2, false, 100_000), Step::Skip { ask: false }));
        assert!(matches!(c.push(3, true, 200_000), Step::Decode));
        assert!(matches!(c.push(4, false, 216_000), Step::Decode));
        assert!(matches!(c.push(6, false, 350_000), Step::Skip { ask: true })); // falta la 5
        assert!(matches!(c.push(7, false, 360_000), Step::Skip { ask: false }));
        assert!(matches!(c.push(8, false, 700_000), Step::Skip { ask: true })); // se repite la petición
        assert!(matches!(c.push(9, true, 710_000), Step::Decode));
        assert!(matches!(c.push(10, false, 720_000), Step::Decode));
    }

    #[test]
    fn perdidas_provocadas() {
        let mut s = LossSim::new(0.004, 6.0, 7);
        let n = 200_000;
        for _ in 0..n {
            s.drop_packet();
        }
        let pct = s.dropped as f64 * 100.0 / n as f64;
        assert!((0.5..3.5).contains(&pct), "{pct} %");
    }
}

/// Colchón adaptable (prueba): cuando la red «tiembla» (las imágenes llegan con retrasos que van y
/// vienen, típico del móvil), retrasa un poco cada imagen para pintarlas a un ritmo regular en vez
/// de a trompicones. Con la red estable no retrasa nada.
///
/// Para cada imagen: d = llegada − captura (relojes distintos: solo valen las diferencias). La base
/// es el d más pequeño de los últimos 3 s (la imagen que llegó más deprisa); lo que pasa de la base
/// es el temblor. Se pinta en captura + base + colchón, con colchón = el temblor del 90 % de las
/// imágenes (si pasa de 12 ms; como mucho 60 ms). Sube enseguida y baja despacio.
#[derive(Default)]
pub struct Smoother {
    samples: VecDeque<(u64, i64)>,
    pub hold_us: u64,
}

pub const HOLD_MIN_US: u64 = 12_000;
pub const HOLD_MAX_US: u64 = 60_000;

impl Smoother {
    /// Llega (decodificada) la imagen de la captura `cap` en `now` (reloj de aquí). Devuelve cuándo
    /// pintarla (nunca antes de `now`).
    pub fn on_arrival(&mut self, cap: u64, now: u64) -> u64 {
        let d = now as i64 - cap as i64;
        self.samples.push_back((now, d));
        while self.samples.front().is_some_and(|s| now.saturating_sub(s.0) > 3_000_000) || self.samples.len() > 400 {
            self.samples.pop_front();
        }
        let base = self.samples.iter().map(|s| s.1).min().unwrap_or(d);
        let target = if self.samples.len() >= 20 {
            let mut ex: Vec<u64> = self.samples.iter().map(|s| (s.1 - base) as u64).collect();
            ex.sort_unstable();
            let p90 = ex[ex.len() * 9 / 10];
            if p90 > HOLD_MIN_US { p90.min(HOLD_MAX_US) } else { 0 }
        } else {
            0
        };
        // (sube enseguida; baja poco a poco: un rato tranquilo no quita el colchón de golpe)
        self.hold_us = if target >= self.hold_us { target } else { self.hold_us - (self.hold_us - target) / 60 };
        if self.hold_us < 2_000 {
            self.hold_us = 0;
        }
        let at = cap as i64 + base + self.hold_us as i64;
        (at.max(now as i64)) as u64
    }
}

#[cfg(test)]
mod tests_colchon {
    use super::*;

    fn gaps(times: &[u64]) -> (u64, usize) {
        let g: Vec<u64> = times.windows(2).map(|w| w[1].saturating_sub(w[0])).collect();
        (*g.iter().max().unwrap(), g.iter().filter(|&&x| x > 100_000).count())
    }

    #[test]
    fn colchon_suaviza_una_red_que_tiembla() {
        // 30 fps; llegada = captura + 70 ms + temblor (0-50 ms, a veces 90 ms)
        let mut s = Smoother::default();
        let mut rng = 0x1234_5678u64;
        let (mut arr, mut shown) = (Vec::new(), Vec::new());
        for i in 0..900u64 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let j = if rng % 25 == 0 { 90_000 } else { rng % 50_000 };
            let cap = 1_000_000 + i * 33_333;
            let now = cap + 70_000 + j;
            arr.push(now);
            shown.push(s.on_arrival(cap, now));
        }
        // (se pintan en orden de llegada; lo que importa es el ritmo)
        shown.sort_unstable();
        arr.sort_unstable();
        let (ga, sa) = gaps(&arr[100..]);
        let (gs, ss) = gaps(&shown[100..]);
        assert!(s.hold_us >= 30_000 && s.hold_us <= HOLD_MAX_US, "{}", s.hold_us);
        assert!(ss * 3 <= sa.max(1), "tirones: {sa} → {ss}");
        assert!(gs < ga, "hueco máx {ga} → {gs}");
    }

    #[test]
    fn colchon_nada_con_la_red_estable() {
        let mut s = Smoother::default();
        for i in 0..300u64 {
            let cap = i * 16_667;
            let now = cap + 20_000 + (i % 3) * 1_000;
            assert_eq!(s.on_arrival(cap, now), now);
        }
        assert_eq!(s.hold_us, 0);
    }
}
