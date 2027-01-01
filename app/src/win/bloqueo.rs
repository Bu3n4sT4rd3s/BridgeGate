//! Bloqueo de las teclas del sistema durante la intro de la primera vez: tecla Windows, Alt+Tab,
//! Alt+Esc, Ctrl+Esc y Alt+F4. Un gancho de teclado de bajo nivel en su propio hilo, de `start` a
//! `stop` (Ctrl+Alt+Supr no se puede bloquear, y está bien que así sea).

use std::sync::atomic::{AtomicU32, Ordering};
use tracing::{info, warn};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_ESCAPE, VK_F4, VK_LWIN, VK_RWIN, VK_TAB},
        WindowsAndMessaging::{CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, MSG, PostThreadMessageW, SetTimer, SetWindowsHookExW, WM_TIMER, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT},
    },
};

static THREAD: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0;
            let ctrl = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            let vk = k.vkCode as u16;
            let block = vk == VK_LWIN.0 || vk == VK_RWIN.0 || (alt && (vk == VK_TAB.0 || vk == VK_ESCAPE.0 || vk == VK_F4.0)) || (ctrl && vk == VK_ESCAPE.0);
            if block {
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

pub fn start() {
    if THREAD.load(Ordering::SeqCst) != 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("bloqueo-intro".into()).spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        let Ok(hk) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else {
            warn!("intro: sin gancho de teclado (Alt+Tab y la tecla Windows seguirán funcionando)");
            THREAD.store(0, Ordering::SeqCst);
            return;
        };
        info!("intro: teclas del sistema bloqueadas");
        // (la intro dura 14 s; si su ventana deja de pintarse, nadie lo quitaría)
        SetTimer(None, 0, 20_000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER {
                THREAD.store(0, Ordering::SeqCst);
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(hk);
        info!("intro: teclas del sistema liberadas");
    });
}

pub fn stop() {
    let t = THREAD.swap(0, Ordering::SeqCst);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
