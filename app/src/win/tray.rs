//! Icono en la bandeja del sistema (junto al reloj) con un menú, para el modo host en segundo
//! plano. Win32 puro: ventana oculta + Shell_NotifyIconW + menú emergente.

use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_BALLOON: u32 = WM_APP + 2;

static TRAY_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static BALLOON: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

/// Aviso junto al reloj (si hay icono de Puente en la bandeja).
pub fn balloon(title: &str, text: &str) {
    let h = TRAY_HWND.load(std::sync::atomic::Ordering::SeqCst);
    if h == 0 {
        return;
    }
    *BALLOON.lock().unwrap() = Some((title.to_string(), text.to_string()));
    unsafe {
        let _ = PostMessageW(Some(HWND(h as *mut _)), WM_BALLOON, WPARAM(0), LPARAM(0));
    }
}

fn copy_w(dst: &mut [u16], s: &str) {
    for (i, c) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = c;
    }
}

/// Una entrada del menú: (id, texto, activa). id 0 = separador.
pub type Item = (u32, String, bool);

struct Handlers {
    menu: Box<dyn Fn() -> Vec<Item>>,
    /// Devuelve false para salir.
    click: Box<dyn Fn(u32) -> bool>,
}

thread_local! {
    static HANDLERS: RefCell<Option<Handlers>> = const { RefCell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_TRAY {
            let ev = (lp.0 & 0xffff) as u32;
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                show_menu(hwnd);
            }
            return LRESULT(0);
        }
        if msg == WM_BALLOON {
            if let Some((t, x)) = BALLOON.lock().unwrap().take() {
                let mut nid = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, uFlags: NIF_INFO, ..Default::default() };
                copy_w(&mut nid.szInfoTitle, &t);
                copy_w(&mut nid.szInfo, &x);
                nid.dwInfoFlags = NIIF_INFO;
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

unsafe fn show_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let items = HANDLERS.with(|h| h.borrow().as_ref().map(|h| (h.menu)()).unwrap_or_default());
        for (id, text, enabled) in &items {
            if *id == 0 {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
                let flags = if *enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                let _ = AppendMenuW(menu, flags, *id as usize, PCWSTR(t.as_ptr()));
            }
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd); // si no, el menú no se cierra al hacer clic fuera
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None);
        let _ = DestroyMenu(menu);
        if cmd.0 != 0 {
            let keep = HANDLERS.with(|h| h.borrow().as_ref().map(|h| (h.click)(cmd.0 as u32)).unwrap_or(true));
            if !keep {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

/// Muestra el icono y atiende su menú hasta que `click` devuelva false (bloquea este hilo).
pub fn run(tip: &str, menu: impl Fn() -> Vec<Item> + 'static, click: impl Fn(u32) -> bool + 'static) -> anyhow::Result<()> {
    HANDLERS.with(|h| *h.borrow_mut() = Some(Handlers { menu: Box::new(menu), click: Box::new(click) }));
    unsafe {
        let inst = GetModuleHandleW(None)?;
        let class = w!("PuenteBandeja");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Bridge;Gate"), WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(inst.into()), None)?;
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            // (el icono del .exe, recurso 1; si no está, el genérico)
            hIcon: LoadIconW(Some(inst.into()), PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION))?,
            ..Default::default()
        };
        for (i, c) in tip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
            nid.szTip[i] = c;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
        TRAY_HWND.store(hwnd.0 as usize, std::sync::atomic::Ordering::SeqCst);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        TRAY_HWND.store(0, std::sync::atomic::Ordering::SeqCst);
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
    Ok(())
}

/// Ventana de aviso (no bloquea: va en su propio hilo).
pub fn notify(title: &str, text: &str) {
    let (t, x) = (title.to_string(), text.to_string());
    std::thread::spawn(move || message_box(&t, &x, MB_OK | MB_ICONINFORMATION));
}

/// Aviso que espera a que se cierre.
pub fn tell(title: &str, text: &str) {
    message_box(title, text, MB_OK | MB_ICONINFORMATION);
}

/// Pregunta sí/no (bloquea hasta que se conteste).
pub fn ask(title: &str, text: &str) -> bool {
    message_box(title, text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

fn message_box(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let t: Vec<u16> = title.encode_utf16().chain([0]).collect();
    let x: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(None, PCWSTR(x.as_ptr()), PCWSTR(t.as_ptr()), style | MB_TOPMOST | MB_SETFOREGROUND | MB_SYSTEMMODAL) }
}
