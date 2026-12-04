//! Ventana propia (spec-egui.md §13): recorta la ventana principal a un rectángulo redondeado
//! para que fuera del marco se vea el escritorio.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn, HRGN};

static LAST: std::sync::Mutex<Option<(i32, i32, i32)>> = std::sync::Mutex::new(None);

/// `radius` y `size` en píxeles físicos; radio 0 = sin recorte (maximizada).
pub fn round_corners(radius: f32, size: eframe::egui::Vec2) {
    let key = (size.x.round() as i32, size.y.round() as i32, radius.round() as i32);
    let mut last = LAST.lock().unwrap();
    if *last == Some(key) {
        return;
    }
    let Some(h) = super::overlay_fx::find_window(super::overlay_fx::ui_thread(), "Bridge;Gate") else { return };
    *last = Some(key);
    let hwnd = HWND(h as *mut _);
    unsafe {
        if key.2 <= 0 {
            SetWindowRgn(hwnd, Some(HRGN::default()), true);
        } else {
            let d = key.2 * 2;
            let rgn = CreateRoundRectRgn(0, 0, key.0 + 1, key.1 + 1, d, d);
            // (la ventana se queda la región: no hay que borrarla)
            SetWindowRgn(hwnd, Some(rgn), true);
        }
    }
}
