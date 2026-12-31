//! Con algunos juegos a pantalla completa Windows cambia sin parar entre pintarlos directamente y
//! componerlos: cada captura del monitor dura unas 3 imágenes y, al reabrirla, el juego se queda con
//! memoria que no suelta (10-20 MB cada vez; medido el 31-12, ver caidas.rs). Si su ventana no cubre
//! justo el monitor, Windows siempre compone y no hay cortes: se agranda un píxel mientras se comparte.

use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindow, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPos,
    },
};

/// Tras agrandarla, los cortes aún tardan un poco en parar.
const SETTLE: Duration = Duration::from_secs(2);
/// Si vuelven antes de esto, no ha servido.
const SOON: Duration = Duration::from_secs(10);
const TRIES: u32 = 3;

#[derive(Default)]
pub struct Taller {
    /// La ventana y cómo estaba.
    changed: Option<(isize, RECT)>,
    last: Option<Instant>,
    /// Veces seguidas que no ha servido con esta ventana.
    fails: u32,
    /// Esta no se toca (antitrampas).
    skip: Option<isize>,
}

fn rect(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(r)
}

fn resize(h: HWND, r: &RECT, more: i32) -> windows::core::Result<()> {
    // (sin esperar al juego: si está ocupado, la captura no se para)
    unsafe { SetWindowPos(h, None, 0, 0, r.right - r.left, r.bottom - r.top + more, SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS) }
}

impl Taller {
    /// Hay cortes seguidos en el monitor `screen`: agranda la ventana que lo cubre.
    pub fn apply(&mut self, screen: RECT, now: Instant) {
        if self.last.is_some_and(|t| now.saturating_duration_since(t) < SETTLE) {
            return;
        }
        let h = unsafe { GetForegroundWindow() };
        let (false, Some(r)) = (h.is_invalid(), rect(h)) else { return };
        if r != screen {
            return;
        }
        let id = h.0 as isize;
        if self.skip == Some(id) {
            return;
        }
        if self.changed.is_none_or(|(o, _)| o != id) {
            self.restore();
            self.fails = 0;
        } else if self.last.is_some_and(|t| now.saturating_duration_since(t) < SOON) {
            self.fails += 1;
            info!("cortes de captura: el juego ha vuelto a cubrir justo el monitor ({} seguidas{})", self.fails, if self.fails >= TRIES { ": se deja así" } else { "" });
        } else {
            self.fails = 0;
        }
        self.last = Some(now);
        if self.fails >= TRIES {
            return;
        }
        if protected(h) {
            info!("cortes de captura: la ventana del juego no se toca (antitrampas o sin permiso para mirarla)");
            self.skip = Some(id);
            return;
        }
        self.changed = Some((id, r));
        match resize(h, &r, 1) {
            Ok(()) => info!("cortes de captura: ventana del juego un píxel más alta mientras se comparte ({}x{}, estilo ext. {:#x}, intento {})", r.right - r.left, r.bottom - r.top, unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) }, self.fails + 1),
            Err(e) => warn!("cortes de captura: no se puede cambiar la ventana del juego: {e}"),
        }
    }

    /// La deja como estaba, si sigue como se dejó.
    pub fn restore(&mut self) {
        let Some((id, r)) = self.changed.take() else { return };
        let h = HWND(id as *mut _);
        let size = |h| rect(h).map_or("?".to_string(), |r| format!("{}x{}", r.right - r.left, r.bottom - r.top));
        if !unsafe { IsWindow(Some(h)) }.as_bool() {
            info!("cortes de captura: el juego ya no estaba: nada que devolver");
        } else if rect(h) != Some(RECT { bottom: r.bottom + 1, ..r }) {
            info!("cortes de captura: el juego ha cambiado su ventana ({}): se deja", size(h));
        } else {
            let before = size(h);
            match resize(h, &r, 0) {
                Ok(()) => {
                    std::thread::sleep(Duration::from_millis(150));
                    info!("cortes de captura: ventana del juego devuelta ({before} → {})", size(h));
                }
                Err(e) => warn!("cortes de captura: la ventana del juego se queda un píxel más alta: {e}"),
            }
        }
    }
}

impl Drop for Taller {
    fn drop(&mut self) {
        self.restore();
    }
}

/// ¿Lleva antitrampas (o no se deja mirar)? Tocarle la ventana desde fuera podría no gustarle.
fn protected(h: HWND) -> bool {
    let Some(exe) = super::library::window_exe(h) else { return true };
    let marks = ["easyanticheat", "easyanticheat_eos", "battleye", "anticheatexpert", "start_protected_game.exe", "gameguard"];
    // (el juego suele estar unas carpetas por debajo: Juego\Binaries\Win64)
    exe.ancestors().skip(1).take(4).any(|d| {
        d.parent().is_some() && std::fs::read_dir(d).is_ok_and(|l| l.flatten().any(|f| marks.contains(&f.file_name().to_string_lossy().to_lowercase().as_str())))
    })
}
