//! Inyección de teclado y ratón en el host con SendInput (códigos de escaneo: funciona con
//! cualquier distribución de teclado y con juegos que leen DirectInput / Raw Input).
//! Nota: para controlar juegos que corren como administrador, Puente también debe estarlo (UIPI).

use crate::net::InputEvent;
use std::sync::Mutex;
use windows::Win32::{
    Foundation::RECT,
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN},
    },
};

/// Cómo pasar de coordenadas del vídeo a coordenadas del escritorio del host (modo escritorio).
#[derive(Clone, Copy)]
pub struct AbsMap {
    /// Monitor capturado, en coordenadas del escritorio virtual.
    pub desktop: RECT,
    /// Tamaño del vídeo enviado.
    pub out: (u32, u32),
    /// Zona del vídeo que ocupa la captura (sin bandas negras).
    pub picture: RECT,
}

pub static ABS_MAP: Mutex<Option<AbsMap>> = Mutex::new(None);

/// Escala del movimiento relativo del ratón (bits de f32; 1.0 = tal cual). Con «solo el juego» y una
/// ventana pequeña ampliada en el vídeo (p. ej. un launcher), el puntero iría más rápido en el PC1
/// que su propio ratón: se reduce en la misma proporción. (Juego a pantalla completa: 1.0.)
pub static MOVE_SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);
/// Decimales pendientes del movimiento escalado (para no perder movimientos lentos).
static MOVE_REM: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));

pub fn set_move_scale(k: f32) {
    let k = if k.is_finite() { k.clamp(0.1, 1.0) } else { 1.0 };
    let old = f32::from_bits(MOVE_SCALE.swap(k.to_bits(), std::sync::atomic::Ordering::Relaxed));
    if (old - k).abs() > 0.01 {
        tracing::info!("ratón: movimiento × {k:.2} (ventana del juego ampliada en el vídeo)");
    }
}

fn scaled_move(dx: i16, dy: i16) -> (i32, i32) {
    let k = f32::from_bits(MOVE_SCALE.load(std::sync::atomic::Ordering::Relaxed));
    if (k - 1.0).abs() < 0.001 {
        return (dx as i32, dy as i32);
    }
    let mut r = MOVE_REM.lock().unwrap();
    let (fx, fy) = (dx as f32 * k + r.0, dy as f32 * k + r.1);
    let (ix, iy) = (fx.trunc(), fy.trunc());
    *r = (fx - ix, fy - iy);
    (ix as i32, iy as i32)
}

fn absolute(x: u16, y: u16) -> Option<INPUT> {
    let m = (*ABS_MAP.lock().unwrap())?;
    // vídeo → captura
    let fx = x as f64 / 65535.0 * m.out.0 as f64;
    let fy = y as f64 / 65535.0 * m.out.1 as f64;
    let pw = (m.picture.right - m.picture.left).max(1) as f64;
    let ph = (m.picture.bottom - m.picture.top).max(1) as f64;
    let cx = ((fx - m.picture.left as f64) / pw).clamp(0.0, 1.0);
    let cy = ((fy - m.picture.top as f64) / ph).clamp(0.0, 1.0);
    // captura → escritorio → coordenadas normalizadas del escritorio virtual (0..65535)
    let px = m.desktop.left as f64 + cx * (m.desktop.right - m.desktop.left - 1) as f64;
    let py = m.desktop.top as f64 + cy * (m.desktop.bottom - m.desktop.top - 1) as f64;
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN) as f64,
            GetSystemMetrics(SM_YVIRTUALSCREEN) as f64,
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2) as f64,
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2) as f64,
        )
    };
    let nx = ((px - vx) * 65535.0 / (vw - 1.0)).round() as i32;
    let ny = ((py - vy) * 65535.0 / (vh - 1.0)).round() as i32;
    Some(mouse(nx, ny, 0, MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK))
}

/// Marca de lo que inyecta Puente (las teclas de los PC1, los remapeos): el gancho de los
/// controles del dueño no lo vuelve a tocar.
pub const MARK: usize = 0x5055_454E; // "PUEN"

/// Tecla «física» simulada, sin la marca de Puente (solo la autoprueba: hace de teclado del dueño).
pub fn physical_key(scancode: u16, down: bool) {
    let mut flags = KEYEVENTF_SCANCODE;
    if scancode & 0x100 != 0 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if !down {
        flags |= KEYEVENTF_KEYUP;
    }
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: scancode & 0xff, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
    unsafe {
        SendInput(&[i], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn apply(ev: InputEvent) {
    let input = match ev {
        InputEvent::Key { scancode, down } => {
            if down {
                crate::win::kbd::ensure();
            }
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
                        dwExtraInfo: MARK,
                    },
                },
            }
        }
        InputEvent::MouseMove { dx, dy } => {
            let (x, y) = scaled_move(dx, dy);
            if x == 0 && y == 0 {
                return;
            }
            mouse(x, y, 0, MOUSEEVENTF_MOVE)
        }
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
        InputEvent::MouseAbs { x, y } => match absolute(x, y) {
            Some(i) => i,
            None => return,
        },
    };
    unsafe {
        SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: MARK },
        },
    }
}

/// Un movimiento de ratón nulo: Windows deja que el último proceso con entrada traiga una ventana al
/// frente (SetForegroundWindow), sin que el juego note nada.
pub fn nudge_foreground() {
    unsafe {
        SendInput(&[mouse(0, 0, 0, MOUSEEVENTF_MOVE)], std::mem::size_of::<INPUT>() as i32);
    }
}
