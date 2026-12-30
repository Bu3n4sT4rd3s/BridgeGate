//! Pérdidas seguidas del acceso a la captura del monitor. Con algunos juegos en pantalla completa
//! Windows lo corta con cada imagen (decenas de veces por segundo) y, al reabrir, puede entregar una
//! imagen vieja del escritorio: el juego parpadea con lo que había hace un rato.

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

    /// ¿Se está perdiendo el acceso una y otra vez?
    pub fn often(&self, now: Instant) -> bool {
        self.recent.len() >= MANY && now.saturating_duration_since(self.recent[0]) <= WINDOW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
