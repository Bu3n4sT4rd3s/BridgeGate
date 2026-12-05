//! Ventana propia (spec-egui.md §13): recorta la ventana principal a un rectángulo redondeado
//! para que fuera del marco se vea el escritorio.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn, HRGN};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsZoomed, SetWindowPos, SWP_NOMOVE, SWP_NOZORDER, SWP_NOACTIVATE, SWP_NOSIZE, WINDOWPOS, WM_SIZE, WM_SIZING, WM_WINDOWPOSCHANGING};

/// Proporción del marco (1800×980 del lienzo): la ventana la mantiene al redimensionarla, para que
/// no queden franjas vacías arriba y abajo (ni a los lados).
const ASPECT: f32 = 1800.0 / 980.0;

unsafe extern "system" fn sizing(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_SIZING && lp.0 != 0 {
        let r = unsafe { &mut *(lp.0 as *mut RECT) };
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        match wp.0 as u32 {
            // izquierda / derecha: manda el ancho
            1 | 2 => r.bottom = r.top + (w / ASPECT).round() as i32,
            // arriba / abajo: manda el alto
            3 | 6 => r.right = r.left + (h * ASPECT).round() as i32,
            // esquinas de arriba: manda el ancho y se mueve el borde de arriba
            4 | 5 => r.top = r.bottom - (w / ASPECT).round() as i32,
            // esquinas de abajo
            _ => r.bottom = r.top + (w / ASPECT).round() as i32,
        }
        return LRESULT(1);
    }
    if msg == WM_WINDOWPOSCHANGING && lp.0 != 0 && !unsafe { IsZoomed(hwnd) }.as_bool() {
        // (también al encajarla Windows contra un borde de la pantalla: sigue con su forma)
        let wp_ = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
        if (wp_.flags & SWP_NOSIZE).0 == 0 && wp_.cx > 0 {
            let h = (wp_.cx as f32 / ASPECT).round() as i32;
            if (h - wp_.cy).abs() > 2 {
                wp_.cy = h;
            }
        }
    }
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_GETMINMAXINFO && lp.0 != 0 {
        // Maximizada sin bordes de Windows ocupaba todo el monitor y la barra de tareas tapaba la
        // parte de abajo (p. ej. «VOLVER AL INICIO» cortado): solo el área de trabajo.
        use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
        let r = unsafe { DefSubclassProc(hwnd, msg, wp, lp) };
        unsafe {
            let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(mon, &mut mi).as_bool() {
                let mmi = &mut *(lp.0 as *mut windows::Win32::UI::WindowsAndMessaging::MINMAXINFO);
                let (w, m) = (mi.rcWork, mi.rcMonitor);
                mmi.ptMaxPosition.x = w.left - m.left;
                mmi.ptMaxPosition.y = w.top - m.top;
                mmi.ptMaxSize.x = w.right - w.left;
                mmi.ptMaxSize.y = w.bottom - w.top;
            }
        }
        return r;
    }
    if msg == WM_SIZE && !unsafe { IsZoomed(hwnd) }.as_bool() {
        // (la región redondeada se pone ya con el tamaño nuevo, sin esperar al siguiente fotograma
        // de la app: si no, mientras se arrastra el borde la ventana se ve cortada y parpadea)
        let (w, h) = ((lp.0 & 0xFFFF) as i32, ((lp.0 >> 16) & 0xFFFF) as i32);
        let k = RADIUS_PER_W.load(std::sync::atomic::Ordering::Relaxed) as f32 / 1_000_000.0;
        if w > 0 && h > 0 && k > 0.0 {
            let d = ((w as f32 * k).round() as i32 * 2).max(2);
            unsafe {
                let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
                SetWindowRgn(hwnd, Some(rgn), false);
            }
            if let Ok(mut g) = LAST.try_lock() {
                *g = Some((w, h, (w as f32 * k).round() as i32));
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}

/// Radio de las esquinas por píxel de ancho (×10⁶), para poner la región al redimensionar.
static RADIUS_PER_W: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Instala (una vez) el ajuste de proporción y corrige el tamaño actual si no la tiene.
fn keep_aspect(hwnd: HWND) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(sizing), 0x5052, 0);
        let mut r = RECT::default();
        if !IsZoomed(hwnd).as_bool() && GetWindowRect(hwnd, &mut r).is_ok() {
            let w = r.right - r.left;
            let h = (w as f32 / ASPECT).round() as i32;
            if (h - (r.bottom - r.top)).abs() > 2 {
                let _ = SetWindowPos(hwnd, None, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
    }
}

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
    if key.0 > 0 && key.2 > 0 {
        RADIUS_PER_W.store((key.2 as f32 / key.0 as f32 * 1_000_000.0) as u32, std::sync::atomic::Ordering::Relaxed);
    }
    let hwnd = HWND(h as *mut _);
    keep_aspect(hwnd);
    unsafe {
        if key.2 <= 0 {
            SetWindowRgn(hwnd, Some(HRGN::default()), false);
        } else {
            let d = key.2 * 2;
            let rgn = CreateRoundRectRgn(0, 0, key.0 + 1, key.1 + 1, d, d);
            // (la ventana se queda la región: no hay que borrarla)
            SetWindowRgn(hwnd, Some(rgn), false);
        }
    }
}
