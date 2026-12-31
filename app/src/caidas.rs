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

/// Imágenes viejas que Windows cuela entre las buenas al reabrir la captura: siempre la misma, suelta,
/// volviendo entre imágenes distintas (30 y 31-12: la pantalla de carga sobre el menú del juego).
#[derive(Default)]
pub struct Stale {
    /// (huella, veces que ha vuelto suelta entre otras)
    seen: VecDeque<(u64, u32)>,
    last: Option<u64>,
    run: u32,
    newest: i64,
    /// Desde cuándo se descarta todo (si no llega otra cosa, es que la imagen es la de verdad).
    dropping: Option<Instant>,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Verdict {
    Good,
    /// Presentada antes que la última buena.
    Older,
    /// La que vuelve una y otra vez.
    Returning,
}

/// Veces que tiene que volver suelta para darla por vieja.
const RETURNS: u32 = 4;
const REMEMBER: usize = 64;
/// Nunca se deja la imagen parada más que esto por descartar.
const GIVE_UP: Duration = Duration::from_millis(400);

impl Stale {
    /// `print`: huella de la imagen; `present`: cuándo dice Windows que se presentó.
    pub fn check(&mut self, print: u64, present: i64, now: Instant) -> Verdict {
        if self.last == Some(print) {
            self.run += 1;
            // (se queda en pantalla: no es una imagen suelta)
            if self.run == 3 {
                if let Some(e) = self.seen.iter_mut().find(|e| e.0 == print) {
                    e.1 = 0;
                }
            }
        } else {
            self.last = Some(print);
            self.run = 1;
            match self.seen.iter_mut().find(|e| e.0 == print) {
                Some(e) => e.1 += 1,
                None => {
                    if self.seen.len() >= REMEMBER {
                        // la que menos ha vuelto (la más antigua de ellas)
                        let i = (0..self.seen.len()).min_by_key(|&i| self.seen[i].1).unwrap_or(0);
                        self.seen.remove(i);
                    }
                    self.seen.push_back((print, 0));
                }
            }
        }
        let mine = self.seen.iter().find(|e| e.0 == print).map_or(0, |e| e.1);
        // (una animación en bucle repite todas sus imágenes por igual: no es esto)
        let others = self.seen.iter().filter(|e| e.0 != print).map(|e| e.1).max().unwrap_or(0);
        let verdict = if present < self.newest {
            Verdict::Older
        } else if mine >= RETURNS && mine >= others * 2 {
            Verdict::Returning
        } else {
            Verdict::Good
        };
        if verdict != Verdict::Good {
            let since = *self.dropping.get_or_insert(now);
            if now.saturating_duration_since(since) < GIVE_UP {
                return verdict;
            }
            *self = Self { last: Some(print), run: 1, ..Default::default() };
        }
        self.dropping = None;
        self.newest = present;
        Verdict::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(prints: impl Iterator<Item = (u64, i64)>) -> Vec<(u64, Verdict)> {
        let t0 = Instant::now();
        let mut s = Stale::default();
        prints.enumerate().map(|(i, (p, at))| (p, s.check(p, at, t0 + Duration::from_millis(i as u64 * 16)))).collect()
    }

    #[test]
    fn descarta_la_que_vuelve() {
        // una de cada cinco es la de carga (7), con hora nueva: solo la delata que vuelve
        let r = play((0..1000u64).map(|i| (if i % 5 == 0 { 7 } else { 1000 + i }, i as i64)));
        let shown = r.iter().filter(|x| x.0 == 7 && x.1 == Verdict::Good).count();
        assert!(shown <= RETURNS as usize, "{shown}");
        assert!(r.iter().all(|x| x.0 == 7 || x.1 == Verdict::Good));
    }

    #[test]
    fn descarta_la_de_hora_vieja() {
        let r = play((1..1000i64).map(|i| if i % 5 == 0 { (7, 0) } else { (1000 + i as u64, i) }));
        assert!(r.iter().all(|x| (x.0 == 7) == (x.1 == Verdict::Older)));
    }

    #[test]
    fn no_toca_lo_normal() {
        // quieta, animación en bucle, parpadeo de dos imágenes y quieta con un destello de vez en cuando
        for f in [|_: u64| 1u64, |i| i % 12, |i| i % 2, |i| if i % 10 == 0 { 100 + i } else { 1 }] {
            assert!(play((0..2000u64).map(|i| (f(i), i as i64))).iter().all(|x| x.1 == Verdict::Good));
        }
    }

    #[test]
    fn si_pasa_a_ser_la_de_verdad_se_ve() {
        let r = play((0..1000u64).map(|i| (if i % 5 == 0 || i >= 500 { 7 } else { 1000 + i }, i as i64)));
        assert!(r[530..].iter().all(|x| x.1 == Verdict::Good));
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
