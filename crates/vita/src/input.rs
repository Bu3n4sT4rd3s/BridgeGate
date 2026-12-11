//! Botones (SceCtrl) y pantalla táctil delantera (SceTouch) → eventos de egui.
//! Cruceta/stick izquierdo = flechas (con repetición), ✕ = Intro, ◯ = Escape, L/R = Tab.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use vitasdk_sys as sce;

const TOUCH_W: f32 = 1920.0;
const TOUCH_H: f32 = 1088.0;

#[derive(Default)]
pub struct Input {
    prev: u32,
    touching: bool,
    last: Pos2,
    next_repeat: [f64; 4],
}

pub fn init() {
    unsafe {
        sce::sceCtrlSetSamplingMode(sce::SCE_CTRL_MODE_ANALOG as _);
        sce::sceTouchSetSamplingState(sce::SCE_TOUCH_PORT_FRONT as _, sce::SCE_TOUCH_SAMPLING_STATE_START as _);
    }
}

const STICK_UP: u32 = 1 << 28;
const STICK_DOWN: u32 = 1 << 29;
const STICK_LEFT: u32 = 1 << 30;
const STICK_RIGHT: u32 = 1 << 31;

impl Input {
    pub fn poll(&mut self, t: f64, ev: &mut Vec<Event>) {
        let mut d: sce::SceCtrlData = unsafe { std::mem::zeroed() };
        unsafe { sce::sceCtrlPeekBufferPositive(0, &mut d, 1) };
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
            (sce::SCE_CTRL_RTRIGGER as u32, Key::Tab, Modifiers::NONE),
            (sce::SCE_CTRL_LTRIGGER as u32, Key::Tab, Modifiers::SHIFT),
        ];
        for (mask, key, m) in btns {
            let now = b & mask != 0;
            let was = self.prev & mask != 0;
            if now != was {
                ev.push(key_ev(key, now, false, m));
            }
        }
        self.prev = b;

        let mut td: sce::SceTouchData = unsafe { std::mem::zeroed() };
        unsafe { sce::sceTouchPeek(sce::SCE_TOUCH_PORT_FRONT as _, &mut td, 1) };
        if td.reportNum > 0 {
            let r = td.report[0];
            let p = pos2(r.x as f32 * super::sdl::W as f32 / TOUCH_W, r.y as f32 * super::sdl::H as f32 / TOUCH_H);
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
