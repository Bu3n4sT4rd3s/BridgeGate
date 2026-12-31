//! Con algunos juegos a pantalla completa Windows cambia sin parar entre pintarlos directamente y
//! componerlos: cada captura del monitor dura unas 3 imágenes y, al reabrirla, el juego se queda con
//! memoria que no suelta (10-20 MB cada vez; medido el 31-12, ver caidas.rs). Si su ventana no cubre
//! justo el monitor, Windows siempre compone y no hay cortes: se agranda un píxel mientras se comparte.

//! Hay juegos que deshacen el píxel al momento: entonces se prueban las otras formas de `Way`.

use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::Win32::{
    Foundation::{HWND, RECT},
    UI::WindowsAndMessaging::{
        GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindow, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowLongPtrW,
        SetWindowPos, WS_DLGFRAME,
    },
};

/// Tras cambiarla, los cortes aún tardan un poco en parar.
const SETTLE: Duration = Duration::from_secs(2);
/// Si vuelven antes de esto, no ha servido.
const SOON: Duration = Duration::from_secs(10);

/// Formas de que no cubra justo el monitor, en el orden en que se prueban.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    /// Un píxel más alta, por abajo.
    Taller,
    /// Con borde fino, sin cambiar de tamaño.
    Frame,
    /// Un píxel más alta, por arriba.
    Up,
}
const WAYS: [Way; 3] = [Way::Taller, Way::Frame, Way::Up];

/// Cómo es una ventana.
#[derive(Clone, Copy, PartialEq)]
struct Shape {
    r: RECT,
    style: isize,
}

impl Shape {
    fn of(h: HWND) -> Option<Self> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(h, &mut r) }.ok()?;
        Some(Self { r, style: unsafe { GetWindowLongPtrW(h, GWL_STYLE) } })
    }

    fn with(mut self, way: Way) -> Self {
        match way {
            Way::Taller => self.r.bottom += 1,
            Way::Frame => self.style |= WS_DLGFRAME.0 as isize,
            Way::Up => self.r.top -= 1,
        }
        self
    }

    fn set(&self, h: HWND) -> windows::core::Result<()> {
        let r = self.r;
        unsafe {
            if GetWindowLongPtrW(h, GWL_STYLE) != self.style {
                SetWindowLongPtrW(h, GWL_STYLE, self.style);
            }
            // (sin esperar al juego: si está ocupado, la captura no se para)
            SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_ASYNCWINDOWPOS)
        }
    }

    fn text(&self) -> String {
        let r = self.r;
        format!("{}x{} en {},{} estilo {:#x}", r.right - r.left, r.bottom - r.top, r.left, r.top, self.style)
    }
}

struct Change {
    hwnd: isize,
    was: Shape,
    /// Cuál de `WAYS` toca (pasadas todas, se deja estar).
    nth: usize,
}

impl Change {
    fn wanted(&self) -> Option<Shape> {
        WAYS.get(self.nth).map(|w| self.was.with(*w))
    }
}

#[derive(Default)]
pub struct Taller {
    changed: Option<Change>,
    last: Option<Instant>,
    /// Esta no se toca (antitrampas).
    skip: Option<isize>,
}

impl Taller {
    /// Hay cortes seguidos en el monitor `screen`: cambia la ventana que lo cubre.
    pub fn apply(&mut self, screen: RECT, now: Instant) {
        if self.last.is_some_and(|t| now.saturating_duration_since(t) < SETTLE) {
            return;
        }
        let h = unsafe { GetForegroundWindow() };
        let (false, Some(is)) = (h.is_invalid(), Shape::of(h)) else { return };
        let id = h.0 as isize;
        if self.skip == Some(id) {
            return;
        }
        let soon = self.last.is_some_and(|t| now.saturating_duration_since(t) < SOON);
        match &mut self.changed {
            Some(c) if c.hwnd == id => {
                self.last = Some(now);
                if c.nth >= WAYS.len() {
                    if soon {
                        return;
                    }
                    c.nth = 0;
                } else if soon {
                    info!("cortes de captura: siguen con la ventana del juego en la forma {:?} (ahora, {})", WAYS[c.nth], is.text());
                    c.nth += 1;
                }
            }
            _ => {
                if is.r != screen {
                    return;
                }
                self.restore();
                self.last = Some(now);
                if protected(h) {
                    info!("cortes de captura: la ventana del juego no se toca (antitrampas o sin permiso para mirarla)");
                    self.skip = Some(id);
                    return;
                }
                self.changed = Some(Change { hwnd: id, was: is, nth: 0 });
            }
        }
        let Some(c) = &self.changed else { return };
        let (to, name) = match c.wanted() {
            Some(s) => (s, format!("forma {:?}", WAYS[c.nth])),
            None => (c.was, "ninguna forma sirve, se deja como estaba".into()),
        };
        match to.set(h) {
            Ok(()) => info!("cortes de captura: ventana del juego, {name} (era {})", c.was.text()),
            Err(e) => warn!("cortes de captura: no se puede cambiar la ventana del juego: {e}"),
        }
    }

    /// La deja como estaba, si sigue como se dejó.
    pub fn restore(&mut self) {
        let Some(c) = self.changed.take() else { return };
        let h = HWND(c.hwnd as *mut _);
        let Some(wanted) = c.wanted() else { return };
        if !unsafe { IsWindow(Some(h)) }.as_bool() {
            info!("cortes de captura: el juego ya no estaba: nada que devolver");
            return;
        }
        let text = || Shape::of(h).map_or("?".to_string(), |s| s.text());
        // (el juego puede cambiar otras cosas del estilo por su cuenta: solo cuenta el borde)
        let edge = WS_DLGFRAME.0 as isize;
        let Some(is) = Shape::of(h).filter(|s| s.r == wanted.r && s.style & edge == wanted.style & edge) else {
            info!("cortes de captura: el juego ha cambiado su ventana ({}): se deja", text());
            return;
        };
        let before = text();
        match (Shape { r: c.was.r, style: is.style & !edge | c.was.style & edge }).set(h) {
            Ok(()) => {
                std::thread::sleep(Duration::from_millis(150));
                info!("cortes de captura: ventana del juego devuelta ({before} → {})", text());
            }
            Err(e) => warn!("cortes de captura: la ventana del juego se queda cambiada: {e}"),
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
