//! Teclado y ratón de un jugador sin el teclado (J2, J3…) → un mando virtual propio en el PC2.
//! Así el juego lo ve como otro jugador y no toca el teclado ni el ratón del que manda.
//!
//! Teclas: WASD o flechas = stick izquierdo · Espacio = A · J/clic izq. = X · K/clic der. = B ·
//! L = Y · Q = LB · E = RB · Ctrl = LT · Mayús = RT · Enter/Esc = Start · Tab = Back ·
//! 1 2 3 4 = cruceta (arriba, abajo, izquierda, derecha) · ratón = stick derecho.

use crate::net::{InputEvent, PadState};
use std::time::{Duration, Instant};

/// Hueco del mando virtual del teclado (los mandos de verdad del PC1 usan los primeros).
pub const SLOT: u8 = 3;

#[cfg(test)]
const A: u16 = 0x1000;
#[cfg(test)]
const B: u16 = 0x2000;

/// Ventana de tiempo para la velocidad del ratón (stick derecho).
const LOOK_WINDOW: Duration = Duration::from_millis(40);

#[derive(Default)]
pub struct KeyPad {
    keys: std::collections::HashSet<u16>,
    mouse: [bool; 5],
    /// Movimientos del ratón de los últimos `LOOK_WINDOW` (el stick derecho va según la velocidad
    /// media en ese rato: suave aunque los paquetes lleguen a golpes por la Wi-Fi, y vuelve al
    /// centro poco a poco al parar).
    moves: std::collections::VecDeque<(Instant, i32, i32)>,
    sent: Option<PadState>,
    active: bool,
    /// Controles de este jugador para el juego actual (por defecto o personalizados).
    pub layout: crate::controls::Layout,
    /// Para el registro: eventos recibidos desde el último resumen.
    pub stats: [u32; 3],
}

impl KeyPad {
    /// Procesa un evento. Devuelve true si es el que ha creado el mando (para el registro).
    /// El mando solo se crea al pulsar algo (mover el ratón no basta: no queremos un jugador
    /// de más porque alguien mueva el ratón por el menú de Puente).
    pub fn event(&mut self, e: &InputEvent) -> bool {
        let press = matches!(*e, InputEvent::Key { down: true, .. } | InputEvent::MouseButton { down: true, .. });
        match *e {
            InputEvent::Key { scancode, down } => {
                self.stats[0] += 1;
                if down {
                    self.keys.insert(scancode);
                } else {
                    self.keys.remove(&scancode);
                }
            }
            InputEvent::MouseButton { button, down } if (button as usize) < 5 => {
                self.stats[1] += 1;
                self.mouse[button as usize] = down
            }
            InputEvent::MouseMove { dx, dy } => {
                self.stats[2] += 1;
                self.moves.push_back((Instant::now(), dx as i32, dy as i32));
                if self.moves.len() > 256 {
                    self.moves.pop_front();
                }
            }
            _ => {}
        }
        let started = press && !self.active;
        self.active |= press;
        started
    }

    /// Teclas pulsadas ahora (para el registro).
    pub fn held(&self) -> String {
        let mut k: Vec<String> = self.keys.iter().map(|c| format!("{c:#x}")).collect();
        k.sort();
        for (i, b) in self.mouse.iter().enumerate() {
            if *b {
                k.push(format!("clic{i}"));
            }
        }
        k.join(" ")
    }

    /// Suelta todo pero deja el mando enchufado (al recibir el teclado de verdad): si se quitara
    /// y volviera a crear, el juego lo vería como un jugador nuevo y los emuladores perderían
    /// la asignación.
    pub fn neutral(&mut self) -> Option<PadState> {
        if !self.active {
            return None;
        }
        self.keys.clear();
        self.mouse = [false; 5];
        self.moves.clear();
        self.take_change()
    }

    fn state(&self) -> PadState {
        let held = |c: u16| {
            if c >= crate::controls::MOUSE {
                self.mouse.get((c - crate::controls::MOUSE) as usize).copied().unwrap_or(false)
            } else {
                self.keys.contains(&c)
            }
        };
        let s = self.layout.sens.clamp(0.1, 5.0);
        let look = self.look();
        self.layout.pad_state(SLOT, held, ((look.0 * s).clamp(-1.0, 1.0), (look.1 * s).clamp(-1.0, 1.0)))
    }

    /// Stick derecho (-1..1) según la velocidad del ratón: a fondo a ~1,5 píxeles por ms.
    fn look(&self) -> (f32, f32) {
        let (sx, sy) = self.moves.iter().fold((0i32, 0i32), |a, m| (a.0 + m.1, a.1 + m.2));
        let k = 0.64 / LOOK_WINDOW.as_millis() as f32;
        ((sx as f32 * k).clamp(-1.0, 1.0), (sy as f32 * k).clamp(-1.0, 1.0))
    }

    /// ¿Se está moviendo el ratón? (entonces conviene llamar a `take_change` a menudo)
    pub fn moving(&self) -> bool {
        !self.moves.is_empty()
    }

    /// El estado del mando si ha cambiado desde lo último enviado (llamar a menudo: el stick del
    /// ratón vuelve al centro solo).
    pub fn take_change(&mut self) -> Option<PadState> {
        if !self.active {
            return None;
        }
        while self.moves.front().is_some_and(|m| m.0.elapsed() > LOOK_WINDOW) {
            self.moves.pop_front();
        }
        let st = self.state();
        if self.sent.as_ref() == Some(&st) {
            return None;
        }
        self.sent = Some(st);
        Some(st)
    }

    /// Quita el mando (al pasar a espectador, o si el jugador usa un mando de verdad).
    pub fn release(&mut self) -> Option<PadState> {
        if !self.active {
            return None;
        }
        let layout = std::mem::take(&mut self.layout);
        *self = Self { layout, ..Self::default() };
        Some(PadState { slot: SLOT, connected: false, buttons: 0, lt: 0, rt: 0, lx: 0, ly: 0, rx: 0, ry: 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teclas_a_mando() {
        let mut p = KeyPad::default();
        assert!(p.take_change().is_none(), "sin usarlo no hay mando");
        p.event(&InputEvent::MouseMove { dx: 5, dy: 0 });
        assert!(p.take_change().is_none(), "mover el ratón no crea el mando");
        assert!(p.event(&InputEvent::Key { scancode: 0x20, down: true }), "la primera tecla lo crea"); // D
        p.event(&InputEvent::Key { scancode: 0x39, down: true }); // espacio
        let st = p.take_change().unwrap();
        assert_eq!((st.slot, st.lx, st.ly, st.buttons & A), (SLOT, i16::MAX, 0, A));
        assert!(p.take_change().is_none(), "sin cambios no se repite");
        p.event(&InputEvent::Key { scancode: 0x148, down: true }); // flecha arriba
        p.event(&InputEvent::MouseButton { button: 1, down: true });
        let st = p.take_change().unwrap();
        assert_eq!((st.ly, st.buttons & B), (i16::MAX, B));
        let st = p.neutral().unwrap();
        assert!(st.connected && st.buttons == 0 && st.ly == 0, "con el teclado de verdad queda enchufado y quieto");
        assert!(p.neutral().is_none());
        assert!(!p.release().unwrap().connected);
    }
}

#[cfg(test)]
mod tests_layout {
    use super::*;
    #[test]
    fn mando_con_controles_personalizados() {
        let mut l = crate::controls::Layout::default();
        l.assign(0x21, crate::controls::Out::Button(crate::controls::A));
        let m = crate::controls::Msg { game: "x".into(), layout: Some(l) }.encode();
        let m = crate::controls::Msg::decode(&m).unwrap();
        let mut p = KeyPad::default();
        p.layout = m.layout.unwrap();
        p.event(&InputEvent::Key { scancode: 0x21, down: true });
        let st = p.take_change().unwrap();
        assert_eq!(st.buttons & 0x1000, 0x1000, "{st:?}");
    }
}
