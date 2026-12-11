//! Botones (SceCtrl) y pantalla táctil delantera (SceTouch) → eventos de egui.
//! Cruceta/stick izquierdo = flechas (con repetición), ✕ = Intro, ◯ = Escape, L/R = Tab.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use vitasdk_sys as sce;

const TOUCH_W: f32 = 1920.0;
const TOUCH_H: f32 = 1088.0;

#[derive(Default)]
pub struct Input {
    /// Último estado leído (sticks y botones tal cual): de aquí sale el mando para el otro PC.
    pub raw: (u32, u8, u8, u8, u8),
    /// Táctil trasera: mitad izquierda / derecha pulsada (= LT / RT).
    pub trasera: (bool, bool),
    prev: u32,
    touching: bool,
    last: Pos2,
    next_repeat: [f64; 4],
    /// SELECT pulsado sin START (al soltarlo = N, «nuevo/añadir» en el PC).
    select_solo: bool,
}

pub fn init() {
    unsafe {
        sce::sceCtrlSetSamplingMode(sce::SCE_CTRL_MODE_ANALOG as _);
        sce::sceTouchSetSamplingState(sce::SCE_TOUCH_PORT_FRONT as _, sce::SCE_TOUCH_SAMPLING_STATE_START as _);
        sce::sceTouchSetSamplingState(sce::SCE_TOUCH_PORT_BACK as _, sce::SCE_TOUCH_SAMPLING_STATE_START as _);
    }
}

const STICK_UP: u32 = 1 << 28;
const STICK_DOWN: u32 = 1 << 29;
const STICK_LEFT: u32 = 1 << 30;
const STICK_RIGHT: u32 = 1 << 31;

impl Input {
    pub fn poll(&mut self, t: f64, ev: &mut Vec<Event>, sim: &crate::prueba::Simulado) {
        let mut d: sce::SceCtrlData = unsafe { std::mem::zeroed() };
        unsafe { sce::sceCtrlPeekBufferPositive(0, &mut d, 1) };
        d.buttons |= sim.botones;
        if let Some((x, y)) = sim.stick {
            d.lx = x;
            d.ly = y;
        }
        self.raw = (d.buttons as u32, d.lx, d.ly, d.rx, d.ry);
        let mut tb: sce::SceTouchData = unsafe { std::mem::zeroed() };
        unsafe { sce::sceTouchPeek(sce::SCE_TOUCH_PORT_BACK as _, &mut tb, 1) };
        self.trasera = (false, false);
        for r in &tb.report[..(tb.reportNum as usize).min(tb.report.len())] {
            if (r.x as f32) < TOUCH_W / 2.0 {
                self.trasera.0 = true;
            } else {
                self.trasera.1 = true;
            }
        }
        match sim.trasero {
            Some(true) => self.trasera.0 = true,
            Some(false) => self.trasera.1 = true,
            None => {}
        }
        let mut b = d.buttons as u32;
        // stick izquierdo como cruceta (zona muerta amplia)
        if d.ly < 50 {
            b |= STICK_UP;
        }
        if d.ly > 205 {
            b |= STICK_DOWN;
        }
        if d.lx < 50 {
            b |= STICK_LEFT;
        }
        if d.lx > 205 {
            b |= STICK_RIGHT;
        }
        let dirs = [
            (sce::SCE_CTRL_UP as u32 | STICK_UP, Key::ArrowUp),
            (sce::SCE_CTRL_DOWN as u32 | STICK_DOWN, Key::ArrowDown),
            (sce::SCE_CTRL_LEFT as u32 | STICK_LEFT, Key::ArrowLeft),
            (sce::SCE_CTRL_RIGHT as u32 | STICK_RIGHT, Key::ArrowRight),
        ];
        for (i, (mask, key)) in dirs.into_iter().enumerate() {
            let now = b & mask != 0;
            let was = self.prev & mask != 0;
            if now && !was {
                ev.push(key_ev(key, true, false, Modifiers::NONE));
                self.next_repeat[i] = t + 0.40;
            } else if now && t >= self.next_repeat[i] {
                ev.push(key_ev(key, true, true, Modifiers::NONE));
                self.next_repeat[i] = t + 0.09;
            } else if !now && was {
                ev.push(key_ev(key, false, false, Modifiers::NONE));
            }
        }
        let btns = [
            (sce::SCE_CTRL_CROSS as u32, Key::Enter, Modifiers::NONE),
            (sce::SCE_CTRL_CIRCLE as u32, Key::Escape, Modifiers::NONE),
            // (como el mando en el PC: LB/RB = Q/E, las pestañas de todas las pantallas P5)
            (sce::SCE_CTRL_RTRIGGER as u32, Key::E, Modifiers::NONE),
            (sce::SCE_CTRL_LTRIGGER as u32, Key::Q, Modifiers::NONE),
            // △ = avisos (V en el PC) · □ = siguiente botón
            (sce::SCE_CTRL_TRIANGLE as u32, Key::V, Modifiers::NONE),
            (sce::SCE_CTRL_SQUARE as u32, Key::Tab, Modifiers::NONE),
        ];
        for (mask, key, m) in btns {
            let now = b & mask != 0;
            let was = self.prev & mask != 0;
            if now != was {
                ev.push(key_ev(key, now, false, m));
            }
        }
        // SELECT solo = N (añadir/nuevo en las pantallas P5); con START es la sala, no N
        let (sel, start) = (sce::SCE_CTRL_SELECT as u32, sce::SCE_CTRL_START as u32);
        if b & sel != 0 && self.prev & sel == 0 {
            self.select_solo = b & start == 0;
        } else if b & sel != 0 && b & start != 0 {
            self.select_solo = false;
        } else if b & sel == 0 && self.prev & sel != 0 {
            if self.select_solo {
                ev.push(key_ev(Key::N, true, false, Modifiers::NONE));
                ev.push(key_ev(Key::N, false, false, Modifiers::NONE));
            }
            self.select_solo = false;
        }
        self.prev = b;

        let mut td: sce::SceTouchData = unsafe { std::mem::zeroed() };
        unsafe { sce::sceTouchPeek(sce::SCE_TOUCH_PORT_FRONT as _, &mut td, 1) };
        let toque = if let Some((x, y)) = sim.toque {
            Some(pos2(x, y))
        } else if td.reportNum > 0 {
            let r = td.report[0];
            Some(pos2(r.x as f32 * super::sdl::W as f32 / TOUCH_W, r.y as f32 * super::sdl::H as f32 / TOUCH_H))
        } else {
            None
        };
        if let Some(p) = toque {
            ev.push(Event::PointerMoved(p));
            if !self.touching {
                ev.push(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            }
            self.touching = true;
            self.last = p;
        } else if self.touching {
            ev.push(Event::PointerButton { pos: self.last, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
            ev.push(Event::PointerGone);
            self.touching = false;
        }
    }
}

fn key_ev(key: Key, pressed: bool, repeat: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat, modifiers }
}

/// El mando de la Vita como un mando de Xbox (XInput) para el otro PC. L2/R2 = táctil trasera
/// (mitad izquierda / derecha). Sin L3/R3 de momento.
pub fn pad(inp: &Input, rear: bool) -> crate::net::PadState {
    let (b, lx, ly, rx, ry) = inp.raw;
    let m = |mask: u32, x: u16| if b & mask != 0 { x } else { 0 };
    let buttons = m(sce::SCE_CTRL_UP as u32, 0x0001)
        | m(sce::SCE_CTRL_DOWN as u32, 0x0002)
        | m(sce::SCE_CTRL_LEFT as u32, 0x0004)
        | m(sce::SCE_CTRL_RIGHT as u32, 0x0008)
        | m(sce::SCE_CTRL_START as u32, 0x0010)
        | m(sce::SCE_CTRL_SELECT as u32, 0x0020)
        | m(sce::SCE_CTRL_LTRIGGER as u32, 0x0100)
        | m(sce::SCE_CTRL_RTRIGGER as u32, 0x0200)
        | m(sce::SCE_CTRL_CROSS as u32, 0x1000)
        | m(sce::SCE_CTRL_CIRCLE as u32, 0x2000)
        | m(sce::SCE_CTRL_SQUARE as u32, 0x4000)
        | m(sce::SCE_CTRL_TRIANGLE as u32, 0x8000);
    // (START + SELECT juntos abren la sala: no llegan al juego)
    let buttons = if buttons & 0x0030 == 0x0030 { buttons & !0x0030 } else { buttons };
    // 0..255 (centro 128) → -32768..32767, con zona muerta pequeña; el eje Y de XInput va hacia arriba
    let ax = |v: u8, inv: bool| -> i16 {
        let c = v as i32 - 128;
        let c = if c.abs() < 10 { 0 } else { c };
        let c = if inv { -c } else { c };
        (c * 256).clamp(-32768, 32767) as i16
    };
    crate::net::PadState {
        slot: 0,
        connected: true,
        buttons,
        lt: if rear && inp.trasera.0 { 255 } else { 0 },
        rt: if rear && inp.trasera.1 { 255 } else { 0 },
        lx: ax(lx, false),
        ly: ax(ly, true),
        rx: ax(rx, false),
        ry: ax(ry, true),
    }
}
