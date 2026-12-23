//! Ayudas de la sesión local (el dueño juega en su PC2 con gente conectada):
//! - Atajos globales: Ctrl+Mayús+O abre o cierra el overlay; Ctrl+Mayús+B bloquea o desbloquea
//!   los mandos de los demás.
//! - Controles personalizados del dueño: si para el juego en marcha ha elegido «personalizados»,
//!   un gancho de teclado cambia sus teclas (solo con el juego en primer plano).
//! Todo vive en un hilo propio con su bucle de mensajes, desde `start` hasta `stop`.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};
use tracing::{info, warn};
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey},
        WindowsAndMessaging::{
            CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, PostThreadMessageW, SetTimer, SetWindowsHookExW, TranslateMessage,
            UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYUP, WM_QUIT, WM_SYSKEYUP, WM_TIMER,
        },
    },
};

static THREAD: AtomicU32 = AtomicU32::new(0);
static OVERLAY_REQ: AtomicBool = AtomicBool::new(false);
static LOCK_REQ: AtomicBool = AtomicBool::new(false);
/// Remapeo activo del dueño (vacío = nada) y si el juego está delante.
static MAP: Mutex<Vec<(u16, u16)>> = Mutex::new(Vec::new());
static GAME_FG: AtomicBool = AtomicBool::new(false);
/// La O se ha soltado desde el último Ctrl+Mayús+O (si no, es la misma pulsación: no cuenta).
static O_UP: AtomicBool = AtomicBool::new(true);
/// Atajos que otro programa ya tenía registrados (RegisterHotKey falla): los detecta el gancho.
static HOOK_O: AtomicBool = AtomicBool::new(false);
static HOOK_B: AtomicBool = AtomicBool::new(false);
/// La B se ha soltado desde el último Ctrl+Mayús+B (solo para el gancho).
static B_UP: AtomicBool = AtomicBool::new(true);

/// ¿Ha pedido el dueño abrir o cerrar el overlay (Ctrl+Mayús+O)?
pub fn take_overlay_request() -> bool {
    OVERLAY_REQ.swap(false, Ordering::SeqCst)
}

/// ¿Ha pedido el dueño bloquear o desbloquear los mandos (Ctrl+Mayús+B)?
pub fn take_lock_request() -> bool {
    LOCK_REQ.swap(false, Ordering::SeqCst)
}

/// Los atajos están puestos (o poniéndose).
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn running() -> bool {
    RUNNING.load(Ordering::SeqCst)
}

pub fn start() {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new().name("sesion-local".into()).spawn(run);
}

pub fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    let t = THREAD.swap(0, Ordering::SeqCst);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let up = wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP;
            if k.vkCode == 'O' as u32 && up {
                O_UP.store(true, Ordering::SeqCst);
            }
            if k.vkCode == 'B' as u32 && up {
                B_UP.store(true, Ordering::SeqCst);
            }
            // (sin RegisterHotKey porque otro programa ya usa el atajo: lo vemos aquí, antes que él)
            if !up && k.dwExtraInfo != crate::win::inject::MARK && (HOOK_O.load(Ordering::Relaxed) || HOOK_B.load(Ordering::Relaxed)) {
                use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
                let ctrl_shift = GetAsyncKeyState(0x11) as u16 & 0x8000 != 0 && GetAsyncKeyState(0x10) as u16 & 0x8000 != 0;
                if ctrl_shift && k.vkCode == 'O' as u32 && HOOK_O.load(Ordering::Relaxed) && O_UP.swap(false, Ordering::SeqCst) {
                    OVERLAY_REQ.store(true, Ordering::SeqCst);
                    crate::client::signal_event(windows::core::w!("Local\\PuenteOverlay"));
                }
                if ctrl_shift && k.vkCode == 'B' as u32 && HOOK_B.load(Ordering::Relaxed) && B_UP.swap(false, Ordering::SeqCst) {
                    LOCK_REQ.store(true, Ordering::SeqCst);
                    crate::client::signal_event(windows::core::w!("Local\\PuenteOverlay"));
                }
            }
        }
        // Overlay abierto encima del juego a pantalla completa sin quitarle el foco: las teclas son
        // del overlay (no del juego). Ctrl, Mayús y Alt pasan también, para los atajos.
        if code >= 0 && crate::win::overlay_fx::NOFOCUS.load(Ordering::Relaxed) {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != crate::win::inject::MARK {
                let down = !(wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP);
                let vk = k.vkCode;
                let modifier = matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C);
                let ctrl_shift = windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x11) as u16 & 0x8000 != 0
                    && windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x10) as u16 & 0x8000 != 0;
                let text = if down && !modifier { crate::win::overlay_fx::key_text(vk, k.scanCode) } else { None };
                if let Ok(mut q) = crate::win::overlay_fx::KEYS.lock() {
                    q.push((vk, down, text));
                }
                // (los atajos Ctrl+Mayús+O/B siguen funcionando; Win y Alt+Tab, también)
                let alt_tab = vk == 0x09 && windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x12) as u16 & 0x8000 != 0;
                if !modifier && !alt_tab && !(ctrl_shift && (vk == 'O' as u32 || vk == 'B' as u32)) {
                    return LRESULT(1);
                }
            }
        }
        if code >= 0 && GAME_FG.load(Ordering::Relaxed) {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            // (lo que inyecta Puente lleva su marca: ni las teclas de los PC1 ni sus propios remapeos)
            if k.dwExtraInfo != crate::win::inject::MARK {
                let sc = (k.scanCode as u16 & 0xff) | if k.flags.0 & LLKHF_EXTENDED.0 != 0 { 0x100 } else { 0 };
                let to = MAP.lock().ok().and_then(|m| m.iter().find(|(f, _)| *f == sc).map(|(_, t)| *t));
                if let Some(to) = to {
                    let down = !(wp.0 as u32 == WM_KEYUP || wp.0 as u32 == WM_SYSKEYUP);
                    crate::win::inject::apply(crate::net::InputEvent::Key { scancode: to, down });
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

fn run() {
    unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
        // (si se pidió parar antes de llegar aquí)
        if !RUNNING.load(Ordering::SeqCst) {
            THREAD.store(0, Ordering::SeqCst);
            return;
        }
        let o = RegisterHotKey(None, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 'O' as u32).is_ok();
        let b = RegisterHotKey(None, 2, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, 'B' as u32).is_ok();
        HOOK_O.store(!o, Ordering::SeqCst);
        HOOK_B.store(!b, Ordering::SeqCst);
        if !(o && b) {
            warn!("sesión local: otro programa ya usa algún atajo (overlay {o}, mandos {b}): se detecta con el gancho de teclado");
        }
        let hk: Option<HHOOK> = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).ok();
        if hk.is_none() {
            warn!("sesión local: sin gancho de teclado (los controles personalizados del dueño no se aplicarán)");
        }
        let slow = SetTimer(None, 0, 500, None);
        // (cada 40 ms: ¿se ha soltado la O? el gancho no siempre ve el «soltar»)
        let fast = SetTimer(None, 0, 40, None);
        info!("sesión local: atajos Ctrl+Mayús+O o SELECT+START (overlay) y Ctrl+Mayús+B (mandos) activos");
        let mut last = String::new();
        let mut pad_combo = false;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                // (solo si la O se soltó desde la vez anterior: el Alt que pone el overlay delante
                // hacía que Windows volviera a disparar el atajo con las teclas aún pulsadas)
                WM_HOTKEY if msg.wParam.0 == 1 && O_UP.swap(false, Ordering::SeqCst) => {
                    OVERLAY_REQ.store(true, Ordering::SeqCst);
                    crate::client::signal_event(windows::core::w!("Local\\PuenteOverlay"));
                }
                WM_HOTKEY if msg.wParam.0 == 1 => {
                    info!("sesión local: Ctrl+Mayús+O repetido sin soltar la O: no cuenta");
                }
                WM_HOTKEY if msg.wParam.0 == 2 => {
                    LOCK_REQ.store(true, Ordering::SeqCst);
                    crate::client::signal_event(windows::core::w!("Local\\PuenteOverlay"));
                }
                WM_TIMER if msg.wParam.0 == fast => {
                    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
                    if (GetAsyncKeyState('O' as i32) as u16 & 0x8000) == 0 {
                        O_UP.store(true, Ordering::SeqCst);
                    }
                    // SELECT+START en un mando de este PC (no los virtuales de los jugadores remotos): overlay
                    let combo = crate::win::pads_host::local_combo();
                    if combo && !pad_combo {
                        info!("sesión local: SELECT+START en un mando de este PC → overlay");
                        OVERLAY_REQ.store(true, Ordering::SeqCst);
                    }
                    pad_combo = combo;
                }
                WM_TIMER if msg.wParam.0 == slow => {
                    // controles del dueño para el juego en marcha
                    let st = crate::win::library::status();
                    let game = if matches!(st.state.as_str(), "abriendo" | "jugando") { st.name.clone() } else { String::new() };
                    let map = if game.is_empty() {
                        Vec::new()
                    } else {
                        let c = crate::profile::controls_choice(&game);
                        if c.custom { c.layout.keys } else { Vec::new() }
                    };
                    let desc = format!("{game}:{}", map.len());
                    if desc != last {
                        if !game.is_empty() {
                            info!("controles del dueño para «{game}»: {}", if map.is_empty() { "por defecto".to_string() } else { format!("personalizados ({} teclas cambiadas)", map.len()) });
                        }
                        last = desc;
                    }
                    let has = !map.is_empty();
                    *MAP.lock().unwrap() = map;
                    GAME_FG.store(has && crate::win::library::game_is_foreground(), Ordering::Relaxed);
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        GAME_FG.store(false, Ordering::Relaxed);
        HOOK_O.store(false, Ordering::SeqCst);
        HOOK_B.store(false, Ordering::SeqCst);
        if let Some(h) = hk {
            let _ = UnhookWindowsHookEx(h);
        }
        let _ = UnregisterHotKey(None, 1);
        let _ = UnregisterHotKey(None, 2);
        info!("sesión local: atajos y gancho de teclado quitados");
    }
}
