//! Pérdidas seguidas del acceso a la captura del monitor. Con algunos juegos en pantalla completa
//! Windows lo corta decenas de veces por segundo y, cada vez que se reabre, la primera imagen no es la
//! del juego sino la del escritorio de debajo (parada en lo primero que pintó el juego): parpadea.
//! Medido el 31-12: la primera, 443 de 443 veces; las siguientes, solo a ratos (ver `Under`).

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Tantas en `WINDOW` ya no es un cambio de pantalla (modo, UAC, bloqueo…: una o dos sueltas).
const MANY: usize = 8;
const WINDOW: Duration = Duration::from_secs(1);
/// Cada cuánto se cuenta en el registro cuando son muchas (antes, una línea por cada una).
const REPORT: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Losses {
    recent: VecDeque<Instant>,
    untold: u32,
    told: Option<Instant>,
}

/// Qué anotar en el registro.
#[derive(Debug, PartialEq)]
pub enum Tell {
    /// Esta pérdida.
    One,
    /// Cuántas van desde la última vez que se dijo.
    Many(u32),
    Nothing,
}

impl Losses {
    pub fn lost(&mut self, now: Instant) -> Tell {
        self.recent.push_back(now);
        while self.recent.len() > MANY {
            self.recent.pop_front();
        }
        self.untold += 1;
        if !self.often(now) {
            self.untold = 0;
            return Tell::One;
        }
        if self.told.is_none_or(|t| now.saturating_duration_since(t) >= REPORT) {
            self.told = Some(now);
            return Tell::Many(std::mem::take(&mut self.untold));
        }
        Tell::Nothing
    }

    pub fn last(&self) -> Option<Instant> {
        self.recent.back().copied()
    }

    /// ¿Varias en el último segundo? (empieza una racha)
    pub fn again(&self, now: Instant) -> bool {
        self.recent.iter().filter(|&&t| now.saturating_duration_since(t) <= WINDOW).count() >= 3
    }

    /// ¿Se está perdiendo el acceso una y otra vez?
    pub fn often(&self, now: Instant) -> bool {
        self.recent.len() >= MANY && now.saturating_duration_since(self.recent[0]) <= WINDOW
    }
}

/// Reconoce, durante una racha de cortes, la imagen del escritorio de debajo: la primera tras cada
/// reapertura lo es siempre, y con avisos de Windows encima (que se redibujan) también llega después.
/// Se aparta, y solo se enseña si no llega ninguna del juego.
#[derive(Default)]
pub struct Under {
    /// Trocitos de la última que se sabe que es la de debajo.
    known: Option<Vec<u64>>,
    /// Primeras seguidas que no se le parecen (ha cambiado lo de debajo).
    unlike: u32,
    held: bool,
    shown: Option<Instant>,
}

/// Con la captura ya sin cortes, lo apartado espera esto por si llega algo del juego (pantalla
/// quieta: esa imagen es la buena y no habrá otra).
const HOLD: Duration = Duration::from_millis(150);
/// Con cortes en marcha el juego sigue ahí debajo: mejor una imagen parada un momento que la mala.
const HOLD_LOSING: Duration = Duration::from_millis(1500);
/// Sin cortes en este rato, la racha ha acabado.
const LOSING: Duration = Duration::from_millis(300);

impl Under {
    /// ¿Se aparta esta imagen? `first`: es la primera tras reabrir. `prints`: huella de cada trocito.
    pub fn hold(&mut self, prints: Vec<u64>, first: bool, now: Instant) -> bool {
        // (no hace falta que sea idéntica: los avisos y el reloj cambian algún trocito)
        let like = self.known.as_ref().is_some_and(|k| k.iter().zip(&prints).filter(|(a, b)| a == b).count() * 10 >= prints.len() * 7);
        if first {
            self.unlike = if like { 0 } else { self.unlike + 1 };
            if like || self.known.is_none() || self.unlike >= 10 {
                self.known = Some(prints);
                self.unlike = 0;
            }
        }
        if first || like {
            self.held = true;
            self.shown.get_or_insert(now);
            return true;
        }
        self.good(now);
        false
    }

    /// Se ha enseñado una imagen sin mirarla.
    pub fn good(&mut self, now: Instant) {
        self.held = false;
        self.shown = Some(now);
    }

    /// ¿Hay que enseñar ya la apartada? `lost`: último corte.
    pub fn release(&mut self, lost: Option<Instant>, now: Instant) -> bool {
        let wait = if lost.is_some_and(|t| now.saturating_duration_since(t) <= LOSING) { HOLD_LOSING } else { HOLD };
        let yes = self.held && self.shown.is_none_or(|t| now.saturating_duration_since(t) >= wait);
        if yes {
            self.good(now);
        }
        yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: u64 = 7;
    /// La de debajo, con `n` trocitos cambiados (un aviso).
    fn desk(n: usize, k: u64) -> Vec<u64> {
        (0..144).map(|i| if i < n { 5000 + k } else { DESK + i as u64 }).collect()
    }
    /// Una del juego: el fondo se mueve, pero parte de la imagen no.
    fn game(k: u64) -> Vec<u64> {
        (0..144).map(|i| if i % 2 == 0 { 100_000 + k * 200 + i } else { 900 + i }).collect()
    }

    #[test]
    fn aparta_la_de_debajo_llegue_cuando_llegue() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut u = Under::default();
        for i in 0..500u64 {
            let t = i * 20;
            assert!(u.hold(desk(6, i), true, at(t + 1)));
            assert!(!u.hold(game(i), false, at(t + 4)));
            assert!(u.hold(desk(6, i + 1), false, at(t + 6)));
            assert!(!u.release(Some(at(t)), at(t + 7)));
        }
        // un rato largo sin nada del juego, con cortes: no se cuela la mala
        for i in 0..50u64 {
            let t = 10_000 + i * 20;
            assert!(u.hold(desk(6, i), i % 2 == 0, at(t)));
            assert!(!u.release(Some(at(t)), at(t)));
        }
    }

    #[test]
    fn una_primera_del_juego_no_cambia_lo_conocido() {
        let t0 = Instant::now();
        let mut u = Under::default();
        u.hold(desk(0, 0), true, t0);
        u.hold(game(1), true, t0);
        assert!(!u.hold(game(1), false, t0));
        assert!(u.hold(desk(0, 0), false, t0));
        // si cambia de verdad lo de debajo, se aprende
        let other: Vec<u64> = (0..144).map(|i| 3_000_000 + i).collect();
        for _ in 0..10 {
            u.hold(other.clone(), true, t0);
        }
        assert!(u.hold(other, false, t0));
    }

    #[test]
    fn si_no_llega_otra_se_ve_la_apartada() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // el juego se cierra: último corte en 0 y solo queda el escritorio
        let mut u = Under::default();
        assert!(u.hold(desk(0, 0), true, at(0)));
        assert!(!u.release(Some(at(0)), at(200)));
        assert!(u.release(Some(at(0)), at(320)));
        assert!(!u.release(Some(at(0)), at(5000))); // una sola vez
        // con cortes pero sin nada más durante mucho rato: se ve algo
        u.hold(desk(0, 0), true, at(5000));
        assert!(!u.release(Some(at(1000)), at(1200)));
        let mut u = Under::default();
        u.hold(desk(0, 0), true, at(0));
        assert!(!u.release(Some(at(1400)), at(1400)));
        assert!(u.release(Some(at(1500)), at(1500)));
    }

    #[test]
    fn solo_muchas_seguidas() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // cambios de modo o avisos de Windows: sueltas, cada una al registro
        let mut l = Losses::default();
        for i in 0..20 {
            assert_eq!(l.lost(at(i * 400)), Tell::One);
            assert!(!l.often(at(i * 400)));
        }
        // como en la partida del 30-12: unas 60 por segundo durante 8 minutos
        let mut l = Losses::default();
        let mut lines = 0;
        for i in 0..28_800u64 {
            lines += (l.lost(at(i * 1000 / 60)) != Tell::Nothing) as u32;
        }
        let end = at(28_799 * 1000 / 60);
        assert!(l.often(end));
        assert!(lines < 70, "{lines}");
        // y al parar se olvida
        assert!(!l.often(end + Duration::from_secs(2)));
    }
}
