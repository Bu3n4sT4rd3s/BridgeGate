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

const A: u16 = 0x1000;
const B: u16 = 0x2000;
const X: u16 = 0x4000;
const Y: u16 = 0x8000;
const LB: u16 = 0x0100;
const RB: u16 = 0x0200;
const START: u16 = 0x0010;
const BACK: u16 = 0x0020;
const UP: u16 = 0x0001;
const DOWN: u16 = 0x0002;
const LEFT: u16 = 0x0004;
const RIGHT: u16 = 0x0008;

#[derive(Default)]
pub struct KeyPad {
    keys: std::collections::HashSet<u16>,
    mouse: [bool; 5],
    /// Stick derecho por el ratón (vuelve al centro si deja de moverse).
    look: (f32, f32),
    last_move: Option<Instant>,
    sent: Option<PadState>,
    active: bool,
}

impl KeyPad {
    pub fn event(&mut self, e: &InputEvent) {
        match *e {
            InputEvent::Key { scancode, down } => {
                if down {
                    self.keys.insert(scancode);
                } else {
                    self.keys.remove(&scancode);
                }
            }
            InputEvent::MouseButton { button, down } if (button as usize) < 5 => self.mouse[button as usize] = down,
            InputEvent::MouseMove { dx, dy } => {
                self.look.0 = (self.look.0 * 0.5 + dx as f32 * 0.08).clamp(-1.0, 1.0);
                self.look.1 = (self.look.1 * 0.5 + dy as f32 * 0.08).clamp(-1.0, 1.0);
                self.last_move = Some(Instant::now());
            }
            _ => {}
        }
        self.active = true;
    }

    fn state(&self) -> PadState {
        let k = |c: u16| self.keys.contains(&c);
        let mut b = 0u16;
        for (code, bit) in [(0x39, A), (0x24, X), (0x25, B), (0x26, Y), (0x10, LB), (0x12, RB), (0x1C, START), (0x01, START), (0x0F, BACK), (0x02, UP), (0x03, DOWN), (0x04, LEFT), (0x05, RIGHT)] {
            if k(code) {
                b |= bit;
            }
        }
        if self.mouse[0] {
            b |= X;
        }
        if self.mouse[1] {
            b |= B;
        }
        // stick izquierdo: WASD o flechas (0x100 = tecla extendida)
        let up = k(0x11) || k(0x148);
        let down = k(0x1F) || k(0x150);
        let left = k(0x1E) || k(0x14B);
        let right = k(0x20) || k(0x14D);
        let axis = |neg: bool, pos: bool| -> i16 {
            match (neg, pos) {
                (false, true) => i16::MAX,
                (true, false) => -i16::MAX,
                _ => 0,
            }
        };
        let trig = |on: bool| if on { 255 } else { 0 };
        PadState {
            slot: SLOT,
            connected: true,
            buttons: b,
            lt: trig(k(0x1D) || k(0x11D)),
            rt: trig(k(0x2A) || k(0x36)),
            lx: axis(left, right),
            ly: axis(down, up),
            rx: (self.look.0 * i16::MAX as f32) as i16,
            ry: (-self.look.1 * i16::MAX as f32) as i16,
        }
    }

    /// El estado del mando si ha cambiado desde lo último enviado (llamar a menudo: el stick del
    /// ratón vuelve al centro solo).
    pub fn take_change(&mut self) -> Option<PadState> {
        if !self.active {
            return None;
        }
        if self.last_move.is_some_and(|t| t.elapsed() > Duration::from_millis(50)) {
            self.look = (0.0, 0.0);
            self.last_move = None;
        }
        let st = self.state();
        if self.sent.as_ref() == Some(&st) {
            return None;
        }
        self.sent = Some(st);
        Some(st)
    }

    /// Quita el mando (al recibir el teclado de verdad, o al salir).
    pub fn release(&mut self) -> Option<PadState> {
        if !self.active {
            return None;
        }
        *self = Self::default();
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
        p.event(&InputEvent::Key { scancode: 0x20, down: true }); // D
        p.event(&InputEvent::Key { scancode: 0x39, down: true }); // espacio
        let st = p.take_change().unwrap();
        assert_eq!((st.slot, st.lx, st.ly, st.buttons & A), (SLOT, i16::MAX, 0, A));
        assert!(p.take_change().is_none(), "sin cambios no se repite");
        p.event(&InputEvent::Key { scancode: 0x148, down: true }); // flecha arriba
        p.event(&InputEvent::MouseButton { button: 1, down: true });
        let st = p.take_change().unwrap();
        assert_eq!((st.ly, st.buttons & B), (i16::MAX, B));
        assert!(!p.release().unwrap().connected);
    }
}
