//! Capas encima del vídeo: ventanitas semitransparentes en las esquinas de la ventana del vídeo
//! (0 estadísticas arriba a la izquierda, 1 mi papel arriba a la derecha, 2 chat abajo a la
//! izquierda). No reciben clics ni foco (no estorban al juego).

use std::sync::Mutex;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, ClientToScreen, CreateFontW, CreateSolidBrush, DT_LEFT, DT_NOPREFIX, DeleteObject, DrawTextW, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT,
            SelectObject, SetBkMode, SetTextColor, TRANSPARENT, CLEARTYPE_QUALITY, FW_SEMIBOLD, HGDIOBJ,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

struct Hud {
    hwnd: usize,
    text: String,
    color: u32,
}

const EMPTY: Hud = Hud { hwnd: 0, text: String::new(), color: 0x00FFFFFF };
static HUD: Mutex<[Hud; 3]> = Mutex::new([EMPTY, EMPTY, EMPTY]);

/// Esquina de cada capa.
#[derive(Clone, Copy)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
}

/// Color del texto según cómo va: verde, amarillo o rojo (COLORREF = 0x00BBGGRR).
pub fn color_for(latency_ms: f64, loss_pct: f64) -> u32 {
    if latency_ms > 80.0 || loss_pct > 3.0 {
        0x006060F0
    } else if latency_ms > 40.0 || loss_pct > 1.0 {
        0x0040D0F0
    } else {
        0x0078DC5A
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let (text, color) = {
                    let h = HUD.lock().unwrap();
                    h.iter().find(|x| x.hwnd == hwnd.0 as usize).map(|x| (x.text.clone(), x.color)).unwrap_or_default()
                };
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let brush = CreateSolidBrush(COLORREF(0x00141210));
                FillRect(hdc, &r, brush);
                let _ = DeleteObject(brush.into());
                let font = CreateFontW(17, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, Default::default(), Default::default(), Default::default(), CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
                let old = SelectObject(hdc, HGDIOBJ(font.0));
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(color));
                let mut tr = RECT { left: r.left + 10, top: r.top + 6, right: r.right - 8, bottom: r.bottom - 4 };
                let mut wide: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_NOPREFIX);
                SelectObject(hdc, old);
                let _ = DeleteObject(font.into());
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(-1), // HTTRANSPARENT: los clics pasan al vídeo
            WM_MOUSEACTIVATE => LRESULT(3), // MA_NOACTIVATE
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn create(owner: HWND) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let class = w!("PuenteHud");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc); // (la segunda vez falla porque ya existe: da igual)
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            Some(owner), // ventana dueña: siempre encima del vídeo, y se minimiza con él
            None,
            Some(inst.into()),
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 205, LWA_ALPHA);
        Some(hwnd)
    }
}

/// Estadísticas (capa 0, arriba a la izquierda). `None` = ocultar.
pub fn update(owner: HWND, text: Option<(String, u32)>) {
    update_at(0, Corner::TopLeft, owner, text);
}

/// Pone o quita una capa. `None` = ocultar.
pub fn update_at(slot: usize, corner: Corner, owner: HWND, text: Option<(String, u32)>) {
    let mut all = HUD.lock().unwrap();
    let h = &mut all[slot.min(2)];
    let mut hwnd = HWND(h.hwnd as *mut _);
    let visible_owner = unsafe { IsWindowVisible(owner).as_bool() && !IsIconic(owner).as_bool() };
    let Some((text, color)) = text.filter(|(t, _)| visible_owner && !t.is_empty()) else {
        if h.hwnd != 0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        return;
    };
    if h.hwnd == 0 || unsafe { !IsWindow(Some(hwnd)).as_bool() } {
        let Some(n) = create(owner) else { return };
        hwnd = n;
        h.hwnd = n.0 as usize;
    }
    let lines = text.lines().count().max(1) as i32;
    let width = (14 + 8 * text.lines().map(|l| l.chars().count()).max().unwrap_or(10) as i32).min(900);
    let height = 12 + 20 * lines;
    let changed = h.text != text || h.color != color;
    h.text = text;
    h.color = color;
    drop(all);
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(owner, &mut rc);
        let (x, y) = match corner {
            Corner::TopLeft => (12, 12),
            Corner::TopRight => (rc.right - width - 12, 12),
            Corner::BottomLeft => (12, rc.bottom - height - 48),
        };
        let mut p = POINT { x, y };
        let _ = ClientToScreen(owner, &mut p);
        let _ = SetWindowPos(hwnd, None, p.x, p.y, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        if changed {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }
}
