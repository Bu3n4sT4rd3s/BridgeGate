//! Inyección de teclado y ratón en el host con SendInput (códigos de escaneo: funciona con
//! cualquier distribución de teclado y con juegos que leen DirectInput / Raw Input).
//! Nota: para controlar juegos que corren como administrador, Puente también debe estarlo (UIPI).

use crate::net::InputEvent;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub fn apply(ev: InputEvent) {
    let input = match ev {
        InputEvent::Key { scancode, down } => {
            let mut flags = KEYEVENTF_SCANCODE;
            if scancode & 0x100 != 0 {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if !down {
                flags |= KEYEVENTF_KEYUP;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: scancode & 0xff,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        }
        InputEvent::MouseMove { dx, dy } => mouse(dx as i32, dy as i32, 0, MOUSEEVENTF_MOVE),
        InputEvent::MouseButton { button, down } => {
            let (flags, data) = match (button, down) {
                (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (0, false) => (MOUSEEVENTF_LEFTUP, 0),
                (1, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (1, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (2, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (2, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (3, true) => (MOUSEEVENTF_XDOWN, 1),
                (3, false) => (MOUSEEVENTF_XUP, 1),
                (4, true) => (MOUSEEVENTF_XDOWN, 2),
                (4, false) => (MOUSEEVENTF_XUP, 2),
                _ => return,
            };
            mouse(0, 0, data, flags)
        }
        InputEvent::Wheel { delta } => mouse(0, 0, delta as i32, MOUSEEVENTF_WHEEL),
        InputEvent::HWheel { delta } => mouse(0, 0, delta as i32, MOUSEEVENTF_HWHEEL),
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
        },
    }
}
