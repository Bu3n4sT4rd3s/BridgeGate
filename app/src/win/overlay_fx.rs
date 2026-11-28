//! Ayudas para el overlay de la sesión en este PC (el juego está debajo, en este mismo PC):
//! una foto de lo que hay en pantalla para el fondo (si la ventana transparente sale negra, p. ej.
//! con juegos a pantalla completa) y quitarle al juego el foco y el ratón mientras está abierto.

use windows::Win32::{
    Foundation::{HWND, LPARAM},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HALFTONE, ReleaseDC, SRCCOPY,
        SelectObject, SetStretchBltMode, StretchBlt,
    },
    UI::{
        Input::KeyboardAndMouse::{KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MENU, keybd_event},
        WindowsAndMessaging::{ClipCursor, EnumThreadWindows, GW_OWNER, GetWindow, GetWindowTextW, IDC_ARROW, IsWindowVisible, LoadCursorW, SetCursor, SetForegroundWindow},
    },
};

/// Lo que se ve en esa zona de la pantalla, a la mitad de tamaño, en RGBA.
pub fn snapshot(x: i32, y: i32, w: i32, h: i32) -> Option<(usize, usize, Vec<u8>)> {
    if w < 16 || h < 16 {
        return None;
    }
    let (ow, oh) = (w / 2, h / 2);
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, ow, oh);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, ow, oh, Some(screen), x, y, w, h, SRCCOPY).as_bool();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: ow, biHeight: -oh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (ow * oh * 4) as usize];
        SelectObject(mem, old);
        let lines = if ok { GetDIBits(mem, bmp, 0, oh as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        // (todo negro = no se ha podido ver: mejor sin foto)
        if px.chunks_exact(4).all(|p| p[0] < 4 && p[1] < 4 && p[2] < 4) {
            return None;
        }
        Some((ow as usize, oh as usize, px))
    }
}

/// La ventana de Puente (la del hilo de la interfaz).
fn our_window(thread: u32) -> Option<HWND> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Option<HWND>);
            let mut t = [0u16; 16];
            let n = GetWindowTextW(h, &mut t);
            if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_err() && String::from_utf16_lossy(&t[..n.max(0) as usize]) == "Puente" {
                *out = Some(h);
                return false.into();
            }
            true.into()
        }
    }
    let mut out: Option<HWND> = None;
    unsafe {
        let _ = EnumThreadWindows(thread, Some(cb), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

/// El overlay se pone delante de verdad (el juego suelta el foco y el ratón) y con el ratón visible.
/// `thread`: hilo de la interfaz (GetCurrentThreadId desde ella).
pub fn take_focus(thread: u32) {
    let Some(h) = our_window(thread) else { return };
    unsafe {
        // (Windows solo deja pasar al frente a quien ha recibido la última tecla: un Alt suelto lo permite)
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetForegroundWindow(h);
        let _ = ClipCursor(None);
        if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(c));
        }
    }
}

pub fn ui_thread() -> u32 {
    unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
}

/// ¿Está oculto el cursor ahora mismo? (el juego lo esconde mientras tiene el ratón)
pub fn cursor_hidden() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, GetCursorInfo};
    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        GetCursorInfo(&mut ci).is_ok() && (ci.flags.0 & CURSOR_SHOWING.0) == 0
    }
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

/// ¿La ventana de delante es de este hilo (la de Puente)?
pub fn is_foreground(thread: u32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), None) == thread }
}

/// Suelta el ratón si el juego lo tiene encerrado en su ventana.
pub fn unclip() {
    unsafe {
        let _ = ClipCursor(None);
    }
}
