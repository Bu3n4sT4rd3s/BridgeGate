//! Qué se enseña: monitor, ventana del juego o recorte, pantalla virtual y dónde queda encerrado el ratón.

use super::*;

/// Identificador estable de una GPU (los objetos COM cambian al volver a enumerar).
pub(super) fn luid(a: &windows::Win32::Graphics::Dxgi::IDXGIAdapter1) -> (u32, i32) {
    unsafe { a.GetDesc1() }.map(|d| (d.AdapterLuid.LowPart, d.AdapterLuid.HighPart)).unwrap_or_default()
}

/// Monitor a seguir en modo automático: el del juego abierto desde Puente o, si no hay, el de la
/// ventana activa.
pub(super) fn follow_target(mons: &[capture::Monitor]) -> Option<usize> {
    follow_window(mons, win::library::game_window())
}

pub(super) fn follow_window(mons: &[capture::Monitor], game: Option<windows::Win32::Foundation::HWND>) -> Option<usize> {
    let fg = game.and_then(screens::monitor_of).or_else(screens::foreground_monitor)?;
    mons.iter().position(|m| m.name.eq_ignore_ascii_case(&fg))
}

/// Monitor por defecto: la pantalla virtual si está activa; si no, el del juego.
pub(super) fn default_target(mons: &[capture::Monitor], vdisp: &Option<VirtualDisplay>) -> Option<usize> {
    match vdisp {
        Some(v) => mons.iter().position(|m| m.name.eq_ignore_ascii_case(&v.name)),
        None => follow_target(mons),
    }
}

pub(super) fn cap_index(cap: &Screens, mons: &[capture::Monitor]) -> Option<usize> {
    cap.name().and_then(|n| mons.iter().position(|m| m.name.eq_ignore_ascii_case(n)))
}

/// Enciende la pantalla virtual y espera a que la captura la vea (actualiza `mons`).
pub(super) fn start_virtual(size: (u32, u32), fps: u32, gpu: &str, mons: &mut Vec<capture::Monitor>) -> Option<VirtualDisplay> {
    if !vdisplay::present() {
        // Solo se instala si el PC1 la pide (Ctrl+Alt+Mayús+V): pide permiso en el PC2.
        vdisplay::ensure_in_background();
        warn!("la pantalla virtual no está instalada: se pide permiso en el PC2 para instalarla");
        return None;
    }
    let v = match VirtualDisplay::start(size.0, size.1, fps, gpu) {
        Ok(v) => v,
        Err(e) => {
            warn!("pantalla virtual no disponible: {e:#}; se usan los monitores físicos");
            return None;
        }
    };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(4) {
        if let Ok(m) = capture::monitors() {
            // (esperar también a que Windows la haya colocado: si no, el ratón iría a otro sitio)
            if m.iter().any(|x| x.name.eq_ignore_ascii_case(&v.name) && x.desktop.left == 0 && x.desktop.top == 0) {
                *mons = m;
                return Some(v);
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    warn!("la captura no ve la pantalla virtual {}: se usan los monitores físicos", v.name);
    None // al soltarla se restauran las pantallas
}

/// "Solo el juego": la ventana del juego abierto desde Puente o, si no hay, imagen negra.
pub(super) fn game_view(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device, ctx: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext, size: (u32, u32), cursor: bool, keyboard: bool) -> Result<Screens> {
    // (quien tiene el teclado ve el lanzador mientras el juego se abre: puede tener que iniciar sesión)
    if let Some(h) = win::library::game_window().or_else(|| if keyboard { win::library::launcher_window() } else { None }) {
        // Windows 10: su captura de ventanas pinta un recuadro amarillo alrededor del juego (solo
        // Windows 11 deja quitarlo). Ahí, primero el recorte del monitor, que no lo pinta.
        if !border_removable() && !several_groups() && crop_safe(h) && CROP_FAILED.lock().unwrap().is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            if let Ok(m) = capture::monitors() {
                match Screens::window_crop(device, ctx, &m, h) {
                    Ok(s) => return Ok(s),
                    Err(e) => {
                        // (sin esto se reintentaba cada medio segundo y el vídeo caía a 4 fps)
                        *CROP_FAILED.lock().unwrap() = Some(Instant::now());
                        warn!("no se pudo recortar el monitor (se reintenta en 1 min): {e:#}");
                    }
                }
            }
        }
        match Screens::window(device, ctx, h, cursor) {
            Ok(s) => return Ok(s),
            Err(e) => warn!("no se pudo capturar la ventana del juego: {e:#}"),
        }
    }
    Screens::blank(device, ctx, size)
}

/// ¿Se puede recortar la zona del juego del monitor sin enseñar nada más? Solo si el juego ya
/// está abierto del todo y su ventana está delante: mientras carga (ventana vacía o negra) o con
/// otra cosa encima, el recorte enseñaba lo de detrás (escritorio, otras ventanas).
pub(super) fn crop_safe(h: windows::Win32::Foundation::HWND) -> bool {
    let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    fg == h && win::library::status().state == "jugando"
}

/// ¿Hay más de una captura en marcha? Windows solo deja capturar el monitor a una por programa: con
/// otra más, todas usan la ventana del juego (el recuadro amarillo ya sale por la otra, y así nadie
/// intenta cada minuto un recorte que no puede funcionar).
pub(super) fn several_groups() -> bool {
    GROUPS.lock().unwrap().iter().filter(|g| !g.dead.load(Ordering::Relaxed)).count() > 1
}

/// El recorte del monitor dejó de dar imagen hace poco (en Windows 10 se usa la captura de ventana).
pub(super) static CROP_FAILED: Mutex<Option<Instant>> = Mutex::new(None);

/// ¿Deja Windows capturar una ventana sin el recuadro amarillo? (Windows 11 / Server 2022: 20348+)
pub(super) fn border_removable() -> bool {
    static B: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *B.get_or_init(|| win::diag::reg_string(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild").and_then(|b| b.trim().parse::<u32>().ok()).is_some_and(|b| b >= 20348))
}

/// Encierra el ratón del PC2 en un rectángulo (None = libre).
pub(super) fn clip_cursor(r: Option<windows::Win32::Foundation::RECT>) {
    use windows::Win32::UI::WindowsAndMessaging::ClipCursor;
    unsafe {
        let _ = ClipCursor(r.as_ref().map(|r| r as *const _));
    }
}

/// Zona de dentro de una ventana, en coordenadas de pantalla (sin barra de título ni bordes).
pub(super) fn client_rect_screen(h: windows::Win32::Foundation::HWND) -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::{Foundation::{POINT, RECT}, Graphics::Gdi::ClientToScreen, UI::WindowsAndMessaging::GetClientRect};
    unsafe {
        let mut r = RECT::default();
        let mut tl = POINT::default();
        (GetClientRect(h, &mut r).is_ok() && ClientToScreen(h, &mut tl).as_bool() && r.right > 50 && r.bottom > 50).then(|| RECT { left: tl.x, top: tl.y, right: tl.x + r.right, bottom: tl.y + r.bottom })
    }
}

/// Si el ratón está fuera de `r`, lo pone en el centro (al empezar a encerrarlo).
/// Zona de dentro del juego donde está encerrado el ratón (pantalla), si lo está.
pub(super) static GAME_CLIENT: Mutex<Option<windows::Win32::Foundation::RECT>> = Mutex::new(None);

pub(super) fn center_cursor_in(r: &windows::Win32::Foundation::RECT) {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos}};
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() && (p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom) {
            let _ = SetCursorPos((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        }
    }
}

/// Al terminar el streaming, el ratón vuelve a quedar libre.
pub(super) struct Unclip;

impl Drop for Unclip {
    fn drop(&mut self) {
        clip_cursor(None);
    }
}

/// Abre la captura pedida, solo con monitores de la GPU donde trabaja el codificador.
pub(super) fn open_view(device: &windows::Win32::Graphics::Direct3D11::ID3D11Device, ctx: &windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext, mons: &[capture::Monitor], sel: Option<usize>, dev_luid: (u32, i32)) -> Result<Screens> {
    let adapter_of = mons.iter().position(|m| luid(&m.adapter) == dev_luid).context("no queda ningún monitor en la GPU de captura")?;
    let sel = match sel {
        Some(i) if i < mons.len() && luid(&mons[i].adapter) != dev_luid => {
            warn!("{} va en otra GPU: se usa {}", mons[i].name, mons[adapter_of].name);
            Some(adapter_of)
        }
        s => s,
    };
    Screens::open(device, ctx, mons, sel, adapter_of)
}

/// Pantallas para capturar; si no hay ninguna (monitor apagado o suspendido), lo despierta y
/// espera hasta 8 s a que Windows lo vuelva a dar.
pub(super) fn monitors_awake() -> Vec<capture::Monitor> {
    let m = capture::monitors().unwrap_or_default();
    if !m.is_empty() {
        return m;
    }
    info!("no hay ningún monitor activo: despierto la pantalla");
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(8) {
        win::desktop::wake_display();
        std::thread::sleep(Duration::from_millis(400));
        let m = capture::monitors().unwrap_or_default();
        if !m.is_empty() {
            info!("pantalla despierta en {} ms", t.elapsed().as_millis());
            return m;
        }
    }
    warn!("la pantalla no se despierta en 8 s");
    Vec::new()
}
