//! Pantalla de privacidad: mientras alguien juega a distancia, los monitores de este PC se ven en
//! negro con un aviso. La ventana se excluye de toda captura (WDA_EXCLUDEFROMCAPTURE), así que el
//! PC1 sigue viendo el juego, y deja pasar los clics.

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BeginPaint, CreateSolidBrush, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DrawTextW, EndPaint, FillRect, PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

const WDA_EXCLUDEFROMCAPTURE: WINDOW_DISPLAY_AFFINITY = WINDOW_DISPLAY_AFFINITY(0x11);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                let brush = CreateSolidBrush(COLORREF(0));
                FillRect(hdc, &r, brush);
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush.into());
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(0x00808080));
                let mut text: Vec<u16> = "Bridge;Gate: este PC se está usando a distancia".encode_utf16().collect();
                DrawTextW(hdc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Mientras exista, se ve la pantalla de privacidad.
pub struct PrivacyScreen {
    thread: u32,
}

impl Drop for PrivacyScreen {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn show() -> Option<PrivacyScreen> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("privacidad".into())
        .spawn(move || unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let Ok(inst) = GetModuleHandleW(None) else { return };
            let class = w!("PuentePrivacidad");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc);
            // todo el escritorio virtual (todos los monitores)
            let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (cx, cy) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                class,
                w!("Bridge;Gate"),
                WS_POPUP,
                x,
                y,
                cx,
                cy,
                None,
                None,
                Some(inst.into()),
                None,
            ) else {
                return;
            };
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            if SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_err() {
                // (Windows antiguo: si no se puede excluir de la captura, mejor no taparla)
                let _ = DestroyWindow(hwnd);
                return;
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = tx.send(tid);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = DestroyWindow(hwnd);
        })
        .ok()?;
    let thread = rx.recv_timeout(std::time::Duration::from_secs(2)).ok()?;
    tracing::info!("pantalla de privacidad activada");
    Some(PrivacyScreen { thread })
}
