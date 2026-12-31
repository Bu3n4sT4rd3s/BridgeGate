//! Pérdidas seguidas del acceso a la captura del monitor. Con algunos juegos en pantalla completa
//! Windows lo corta decenas de veces por segundo y, cada vez que se reabre, la primera imagen no es la
//! del juego sino la del escritorio de debajo (parada en lo primero que pintó el juego): parpadea.
//! Medido el 31-12: la primera, 443 de 443 veces; las siguientes, nunca.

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

    /// ¿Varias en el último segundo? (empieza una racha)
    pub fn again(&self, now: Instant) -> bool {
        self.recent.iter().filter(|&&t| now.saturating_duration_since(t) <= WINDOW).count() >= 3
    }

    /// ¿Se está perdiendo el acceso una y otra vez?
    pub fn often(&self, now: Instant) -> bool {
        self.recent.len() >= MANY && now.saturating_duration_since(self.recent[0]) <= WINDOW
    }
}

/// Qué hacer con la primera imagen tras reabrir: se aparta, y solo se usa si no llega ninguna más
/// (pantalla quieta: esa es la buena y no habrá otra).
#[derive(Default)]
pub struct First {
    /// La próxima imagen es la primera tras un corte de una racha.
    next: bool,
    held: bool,
    shown: Option<Instant>,
}

/// Sin otra imagen en este rato, vale la apartada (con el juego en marcha, el hueco mayor fue de 32 ms).
const HOLD: Duration = Duration::from_millis(150);

impl First {
    /// Captura reabierta; `again`: tras uno de varios cortes seguidos.
    pub fn opened(&mut self, again: bool) {
        self.next = again;
    }

    /// Imagen nueva: ¿se aparta en vez de enseñarla?
    pub fn hold(&mut self, now: Instant) -> bool {
        if std::mem::take(&mut self.next) {
            self.held = true;
            self.shown.get_or_insert(now);
            return true;
        }
        self.held = false;
        self.shown = Some(now);
        false
    }

    /// ¿Hay que enseñar ya la apartada?
    pub fn release(&mut self, now: Instant) -> bool {
        let yes = self.held && self.shown.is_none_or(|t| now.saturating_duration_since(t) >= HOLD);
        if yes {
            self.held = false;
            self.shown = Some(now);
        }
        yes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aparta_la_primera_tras_cada_corte() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut f = First::default();
        // abierta con normalidad: la primera se enseña
        f.opened(false);
        assert!(!f.hold(at(0)));
        // racha: 76 cortes por segundo, tres imágenes cada vez
        for i in 0..500u64 {
            f.opened(true);
            assert!(f.hold(at(13 * i + 1)));
            assert!(!f.release(at(13 * i + 2)));
            assert!(!f.hold(at(13 * i + 4)));
            assert!(!f.hold(at(13 * i + 8)));
            assert!(!f.release(at(13 * i + 9)));
        }
    }

    #[test]
    fn si_no_llega_otra_se_ve_la_apartada() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut f = First::default();
        f.hold(at(0));
        f.opened(true);
        assert!(f.hold(at(10)));
        assert!(!f.release(at(100)));
        assert!(f.release(at(160)));
        assert!(!f.release(at(400))); // una sola vez
        // solo llegan primeras: nunca se queda parada mucho más de HOLD
        let mut last = 160;
        for i in 0..200u64 {
            let t = 200 + i * 13;
            f.opened(true);
            f.hold(at(t));
            if f.release(at(t)) {
                assert!(t - last <= 200, "{}", t - last);
                last = t;
            }
        }
        assert!(last > 2500);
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
