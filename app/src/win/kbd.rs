//! Distribución de teclado: las teclas viajan como códigos de escaneo (posición física) y el PC2
//! las convierte con SU distribución. Si en el PC2 hay otra puesta (p. ej. japonés) lo escrito sale
//! mal: mientras dura la sesión, el PC2 pone en la ventana de delante la distribución del PC1 y al
//! acabar devuelve la suya.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, GetKeyboardLayoutNameW, HKL, KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsWindow, PostMessageW, WM_INPUTLANGCHANGEREQUEST},
    },
};

struct Want {
    klid: String,
    hkl: isize,
    /// La cargamos nosotros (no estaba en las del usuario): se quita al acabar.
    loaded: bool,
    /// Ventanas cambiadas y la distribución que tenían.
    changed: Vec<(isize, isize)>,
    last: Option<Instant>,
}

static WANT: Mutex<Option<Want>> = Mutex::new(None);

/// Identificador de la distribución activa en este PC («0000040A» = español).
pub fn current_klid() -> String {
    let mut b = [0u16; 9];
    if unsafe { GetKeyboardLayoutNameW(&mut b) }.is_ok() {
        let n = b.iter().position(|&c| c == 0).unwrap_or(8);
        String::from_utf16_lossy(&b[..n])
    } else {
        String::new()
    }
}

fn valid(klid: &str) -> bool {
    klid.len() == 8 && klid.chars().all(|c| c.is_ascii_hexdigit())
}

fn installed() -> Vec<isize> {
    let n = unsafe { GetKeyboardLayoutList(None) }.max(0) as usize;
    let mut v = vec![HKL::default(); n];
    let got = unsafe { GetKeyboardLayoutList(Some(&mut v)) }.max(0) as usize;
    v.truncate(got);
    v.into_iter().map(|h| h.0 as isize).collect()
}

/// El PC1 escribe con esta distribución (al empezar su sesión).
pub fn set_wanted(klid: &str) {
    if !valid(klid) {
        return;
    }
    if WANT.lock().unwrap().as_ref().is_some_and(|w| w.klid.eq_ignore_ascii_case(klid)) {
        return;
    }
    restore();
    let before = installed();
    let w: Vec<u16> = klid.encode_utf16().chain([0]).collect();
    match unsafe { LoadKeyboardLayoutW(windows::core::PCWSTR(w.as_ptr()), KLF_NOTELLSHELL) } {
        Ok(h) => {
            let hkl = h.0 as isize;
            info!("teclado: el PC1 escribe con la distribución {klid}; se usa en la ventana del juego mientras dure la sesión");
            *WANT.lock().unwrap() = Some(Want { klid: klid.to_string(), hkl, loaded: !before.contains(&hkl), changed: Vec::new(), last: None });
        }
        Err(e) => warn!("teclado: no se pudo cargar la distribución {klid} del PC1: {e}"),
    }
}

/// Antes de cada tecla: la ventana de delante, con la distribución del PC1 (como mucho cada 300 ms).
pub fn ensure() {
    let mut g = WANT.lock().unwrap();
    let Some(w) = g.as_mut() else { return };
    if w.last.is_some_and(|t| t.elapsed() < Duration::from_millis(300)) {
        return;
    }
    w.last = Some(Instant::now());
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return;
        }
        let tid = GetWindowThreadProcessId(fg, None);
        let cur = GetKeyboardLayout(tid).0 as isize;
        if cur == w.hkl {
            return;
        }
        if !w.changed.iter().any(|(h, _)| *h == fg.0 as isize) {
            info!("teclado: la ventana de delante tenía otra distribución ({:08X}): se pone la del PC1", cur as usize & 0xFFFF_FFFF);
            w.changed.push((fg.0 as isize, cur));
            crate::xp::funcion("teclado");
        }
        let _ = PostMessageW(Some(fg), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(w.hkl));
    }
}

/// Fin de la sesión: cada ventana vuelve a su distribución.
pub fn restore() {
    let Some(w) = WANT.lock().unwrap().take() else { return };
    unsafe {
        for (h, old) in &w.changed {
            let hwnd = HWND(*h as *mut _);
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = PostMessageW(Some(hwnd), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(*old));
            }
        }
        if !w.changed.is_empty() {
            info!("teclado: distribución de antes devuelta ({} ventana/s)", w.changed.len());
        }
        if w.loaded {
            // (que dé tiempo a cambiar antes de quitarla)
            let hkl = w.hkl;
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                let _ = UnloadKeyboardLayout(HKL(hkl as *mut _));
            });
        }
    }
}
