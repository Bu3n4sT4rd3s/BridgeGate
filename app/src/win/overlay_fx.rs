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
    let (ow, oh) = (w, h);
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

/// Foto de la zona de dentro de una ventana (a la mitad de tamaño), pedida a la propia ventana
/// (PrintWindow): sale lo que dibuja el juego aunque tenga encima el overlay, sin fotografiar la
/// pantalla (antes, para no salir en su propia foto, el overlay se excluía de las capturas, y cuando
/// eso fallaba se fotografiaba a sí mismo y la imagen de fondo iba «subiendo»).
pub fn window_snapshot(hwnd: HWND) -> Option<(usize, usize, Vec<u8>)> {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        UI::WindowsAndMessaging::{GetClientRect, GetWindowRect},
    };
    unsafe {
        let (mut wr, mut cr) = (RECT::default(), RECT::default());
        let mut tl = POINT { x: 0, y: 0 };
        GetWindowRect(hwnd, &mut wr).ok()?;
        GetClientRect(hwnd, &mut cr).ok()?;
        if !ClientToScreen(hwnd, &mut tl).as_bool() {
            return None;
        }
        let (ww, wh) = (wr.right - wr.left, wr.bottom - wr.top);
        let (cw, ch) = (cr.right, cr.bottom);
        if cw < 16 || ch < 16 || ww < cw || wh < ch {
            return None;
        }
        // (a tamaño completo: a la mitad, el juego se veía peor dentro del overlay)
        let (ow, oh) = (cw, ch);
        // Juegos no preparados para la escala de la pantalla (p. ej. al 150 %): Windows los amplía,
        // pero PrintWindow da su imagen sin ampliar (salía en 2/3 de la zona y el resto negro).
        let (mut sw, mut sh) = (cw, ch);
        {
            use windows::Win32::{
                Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
                UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            };
            let wdpi = GetDpiForWindow(hwnd);
            let (mut mx, mut my) = (0u32, 0u32);
            if wdpi > 0 && GetDpiForMonitor(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut mx, &mut my).is_ok() && mx > 0 && mx != wdpi {
                let k = wdpi as f32 / mx as f32;
                sw = (cw as f32 * k).round() as i32;
                sh = (ch as f32 * k).round() as i32;
            }
        }
        let screen = GetDC(None);
        let full_dc = CreateCompatibleDC(Some(screen));
        let full = CreateCompatibleBitmap(screen, ww, wh);
        let old_full = SelectObject(full_dc, full.into());
        // 3 = PW_CLIENTONLY | PW_RENDERFULLCONTENT: solo la zona de dentro, también lo que dibuja
        // DirectX. (Con la ventana entera, los juegos DirectX/Unity daban igualmente solo la zona de
        // dentro y, al recortar la barra de título, el fondo salía ~30 px más arriba.)
        let printed = PrintWindow(hwnd, full_dc, PRINT_WINDOW_FLAGS(3)).as_bool();
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, ow, oh);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = printed && StretchBlt(mem, 0, 0, ow, oh, Some(full_dc), 0, 0, sw, sh, SRCCOPY).as_bool();
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: ow, biHeight: -oh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (ow * oh * 4) as usize];
        SelectObject(mem, old);
        SelectObject(full_dc, old_full);
        let lines = if ok { GetDIBits(mem, bmp, 0, oh as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteObject(full.into());
        let _ = DeleteDC(mem);
        let _ = DeleteDC(full_dc);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        if px.chunks_exact(4).all(|p| p[0] < 4 && p[1] < 4 && p[2] < 4) {
            return None;
        }
        Some((ow as usize, oh as usize, px))
    }
}

/// Si la zona es justo un monitor entero, 1 px más alta: una ventana OpenGL que tapa el monitor
/// entero pasa a «pantalla completa exclusiva» (gráficas Intel) y, al ocultarla, la pantalla se
/// quedaba en negro.
pub fn not_whole_monitor(r: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint},
    };
    unsafe {
        let m = MonitorFromPoint(POINT { x: r.0 + r.2 / 2, y: r.1 + r.3 / 2 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            let mr = mi.rcMonitor;
            if (r.0, r.1, r.0 + r.2, r.1 + r.3) == (mr.left, mr.top, mr.right, mr.bottom) {
                return (r.0, r.1, r.2, r.3 + 1);
            }
        }
    }
    r
}

/// La ventana de Puente (la da la interfaz en cuanto arranca).
static OUR_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn set_our_hwnd(h: isize) {
    OUR_HWND.store(h, std::sync::atomic::Ordering::SeqCst);
}

/// Coloca la ventana de Puente en píxeles reales, encima de todo (sin pasar por los «puntos» de la
/// interfaz: con monitores de distinta escala, Windows la redimensionaba y salía más pequeña).
pub fn place(x: i32, y: i32, w: i32, h: i32) {
    use windows::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SetWindowPos},
    };
    let raw = OUR_HWND.load(std::sync::atomic::Ordering::SeqCst);
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as *mut _);
    // (lo que tiene que quedar en (x, y, w, h) es el área de dentro, la que dibuja egui: si la ventana
    // aún tiene bordes o barra de título —se quitan un poco después—, se agranda lo que ocupen; si no,
    // lo dibujado quedaba desplazado respecto al ratón: había que hacer clic más abajo)
    let (mut l, mut t, mut r, mut b) = (x, y, x + w, y + h);
    unsafe {
        let mut wr = RECT::default();
        if let (Ok(()), Some((cx, cy, cw, ch))) = (GetWindowRect(hwnd, &mut wr), our_rect()) {
            l -= cx - wr.left;
            t -= cy - wr.top;
            r += wr.right - (cx + cw);
            b += wr.bottom - (cy + ch);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), l, t, r - l, b - t, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// Zona de dentro (sin bordes ni barra) de la ventana de Puente, en píxeles reales de la pantalla.
pub fn our_rect() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::{
        Foundation::{POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::GetClientRect,
    };
    let raw = OUR_HWND.load(std::sync::atomic::Ordering::SeqCst);
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as *mut _);
    let mut r = RECT::default();
    let mut tl = POINT { x: 0, y: 0 };
    unsafe {
        GetClientRect(hwnd, &mut r).ok()?;
        if !ClientToScreen(hwnd, &mut tl).as_bool() {
            return None;
        }
    }
    Some((tl.x, tl.y, r.right - r.left, r.bottom - r.top))
}

/// La ventana del overlay (ya localizada; si no, ninguna: nunca la ventana normal de Puente).
fn our_window(_thread: u32) -> Option<HWND> {
    let raw = OUR_HWND.load(std::sync::atomic::Ordering::SeqCst);
    (raw != 0).then(|| HWND(raw as *mut _))
}

/// Busca una ventana de este hilo por su título (también si está oculta).
pub fn find_window(thread: u32, title: &str) -> Option<isize> {
    struct Ctx<'a> {
        title: &'a str,
        out: Option<isize>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        unsafe {
            let c = &mut *(l.0 as *mut Ctx);
            let mut t = [0u16; 64];
            let n = GetWindowTextW(h, &mut t);
            if String::from_utf16_lossy(&t[..n.max(0) as usize]) == c.title {
                c.out = Some(h.0 as isize);
                return false.into();
            }
            true.into()
        }
    }
    let mut c = Ctx { title, out: None };
    unsafe {
        let _ = EnumThreadWindows(thread, Some(cb), LPARAM(&mut c as *mut _ as isize));
    }
    c.out
}

/// Enseña (sin activarla) u oculta la ventana del overlay.
pub fn show(on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNA, ShowWindow};
    if let Some(h) = our_window(0) {
        unsafe {
            let _ = ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
            if !on && IsWindowVisible(h).as_bool() {
                tracing::warn!("overlay: la ventana sigue visible tras ocultarla: se aparta fuera de la pantalla");
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(h, None, -32000, -32000, 0, 0, windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE | windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE | windows::Win32::UI::WindowsAndMessaging::SWP_HIDEWINDOW);
            }
        }
    }
}

/// ¿Se ve la ventana del overlay (para la prueba automática)?
pub fn is_visible() -> bool {
    our_window(0).is_some_and(|h| unsafe { IsWindowVisible(h) }.as_bool())
}

/// ¿Está el overlay delante (con el foco)?
pub fn is_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    our_window(0).is_some_and(|h| unsafe { GetForegroundWindow() } == h)
}

/// El overlay se pone delante de verdad (el juego suelta el foco y el ratón) y con el ratón visible.
/// `thread`: hilo de la interfaz (GetCurrentThreadId desde ella).
pub fn take_focus(thread: u32) {
    let Some(h) = our_window(thread) else { return };
    unsafe {
        let fg = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if fg != h {
            // (Windows solo deja pasar al frente a quien ha recibido la última tecla: un Alt suelto lo
            // permite; solo si hace falta, porque con Ctrl+Mayús+O aún pulsado el atajo se repetía)
            keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
            keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
            let _ = SetForegroundWindow(h);
        }
        let _ = ClipCursor(None);
        if let Ok(c) = LoadCursorW(None, IDC_ARROW) {
            SetCursor(Some(c));
        }
    }
}

pub fn ui_thread() -> u32 {
    unsafe { windows::Win32::System::Threading::GetCurrentThreadId() }
}

/// ¿Está oculto el cursor ahora mismo? El juego lo esconde (ShowCursor) o pone uno vacío/propio
/// mientras tiene el ratón: cualquier cursor que no sea de los de Windows cuenta como oculto.
pub fn cursor_hidden() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        if GetCursorInfo(&mut ci).is_err() {
            return false;
        }
        if (ci.flags.0 & CURSOR_SHOWING.0) == 0 || ci.hCursor.is_invalid() {
            return true;
        }
        // (Brawlhalla y otros cambian la flecha de Windows por una transparente: el cursor «se ve»
        // y es la flecha, pero no tiene dibujo)
        if cursor_blank(ci.hCursor) {
            return true;
        }
        let std_ids = [IDC_ARROW, IDC_IBEAM, IDC_HAND, IDC_SIZEWE, IDC_SIZENS, IDC_SIZEALL, IDC_SIZENWSE, IDC_SIZENESW, IDC_WAIT, IDC_APPSTARTING, IDC_NO, IDC_CROSS, IDC_HELP];
        !std_ids.iter().any(|id| LoadCursorW(None, *id).is_ok_and(|c| c.0 == ci.hCursor.0))
    }
}

/// ¿La ventana de delante es la del juego? (entonces el overlay le quita el foco otra vez)
pub fn foreground_is_game() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let Some(g) = crate::win::library::game_window() else { return false };
    unsafe {
        let fg = GetForegroundWindow();
        let (mut p1, mut p2) = (0u32, 0u32);
        GetWindowThreadProcessId(fg, Some(&mut p1));
        GetWindowThreadProcessId(g, Some(&mut p2));
        fg == g || (p1 != 0 && p1 == p2)
    }
}

static LIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LIVE_FRAME: std::sync::Mutex<Option<(usize, usize, Vec<u8>)>> = std::sync::Mutex::new(None);

/// Fondo en vivo del overlay de la sesión local: la imagen de la ventana del juego ~15 veces por
/// segundo (pedida a la ventana, ver `window_snapshot`). Si el juego no la da (sale negra), se queda
/// la foto fija del principio.
pub fn live_start(_thread: u32, _rect: (i32, i32, i32, i32)) {
    if LIVE.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        let mut fails = 0u32;
        while LIVE.load(std::sync::atomic::Ordering::SeqCst) {
            match crate::win::library::game_window().and_then(window_snapshot) {
                Some(f) => {
                    fails = 0;
                    *LIVE_FRAME.lock().unwrap() = Some(f);
                }
                None => {
                    fails += 1;
                    if fails == 15 {
                        tracing::info!("overlay: el juego no da su imagen a PrintWindow: fondo fijo");
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(66));
        }
    });
}

pub fn live_stop(_thread: u32) {
    LIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    *LIVE_FRAME.lock().unwrap() = None;
}

pub fn live_take() -> Option<(usize, usize, Vec<u8>)> {
    LIVE_FRAME.lock().unwrap().take()
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p).ok()? };
    Some((p.x, p.y))
}

/// Suelta el ratón si el juego lo tiene encerrado en su ventana.
pub fn unclip() {
    unsafe {
        let _ = ClipCursor(None);
    }
}

/// Para el registro: cómo está el ratón con el overlay abierto.
pub fn cursor_diag(thread: u32) -> String {
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        let ok = GetCursorInfo(&mut ci).is_ok();
        let arrow = LoadCursorW(None, IDC_ARROW).map(|c| c.0 == ci.hCursor.0).unwrap_or(false);
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let mut t = [0u16; 64];
        let n = GetWindowTextW(fg, &mut t);
        format!(
            "cursor: {} (flags {:#x}, flecha de Windows: {arrow}, dibujo transparente: {}, oculto para Puente: {}) · ventana de delante: «{}» ({}) · ventana de Puente encontrada: {} · juego delante: {}",
            if ok { "leído" } else { "no se pudo leer" },
            ci.flags.0,
            ok && cursor_blank(ci.hCursor),
            cursor_hidden(),
            String::from_utf16_lossy(&t[..n.max(0) as usize]),
            if fg_thread == thread { "es Puente" } else { "otra" },
            our_window(thread).is_some(),
            foreground_is_game()
        )
    }
}

/// ¿El dibujo de este cursor es transparente del todo? Se pinta sobre blanco y sobre negro: si no
/// cambia nada en ninguno de los dos, no se ve. (Con caché por cursor durante medio segundo.)
fn cursor_blank(c: windows::Win32::UI::WindowsAndMessaging::HCURSOR) -> bool {
    use windows::Win32::Graphics::Gdi::{CreateDIBSection, DIB_RGB_COLORS};
    use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DrawIconEx, HICON};
    static CACHE: std::sync::Mutex<Option<(isize, bool, std::time::Instant)>> = std::sync::Mutex::new(None);
    if let Some((h, b, t)) = *CACHE.lock().unwrap() {
        if h == c.0 as isize && t.elapsed() < std::time::Duration::from_millis(500) {
            return b;
        }
    }
    const N: i32 = 48;
    let blank = unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: N, biHeight: -N, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut blank = false;
        if let Ok(bmp) = CreateDIBSection(Some(mem), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mem, bmp.into());
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, (N * N) as usize);
            blank = true;
            for bg in [0x00FF_FFFFu32, 0] {
                px.fill(bg);
                let _ = DrawIconEx(mem, 0, 0, HICON(c.0), N, N, 0, None, DI_NORMAL);
                let _ = windows::Win32::Graphics::Gdi::GdiFlush();
                if px.iter().any(|p| (p & 0x00FF_FFFF) != bg) {
                    blank = false;
                    break;
                }
            }
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        blank
    };
    *CACHE.lock().unwrap() = Some((c.0 as isize, blank, std::time::Instant::now()));
    blank
}

/// Capa del overlay: la ventana se queda puesta (sin ocultarla nunca: al volver a enseñar una ventana
/// OpenGL salía un fotograma vacío, el «destello») y solo cambia su opacidad. `alpha` 0 = invisible
/// y `through` = el ratón la atraviesa (llega al juego / al vídeo de debajo).
pub fn layer_set(thread: u32, alpha: u8, through: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED, WS_EX_TRANSPARENT};
    use windows::Win32::Foundation::COLORREF;
    let Some(h) = our_window(thread) else { return false };
    unsafe {
        let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 | WS_EX_LAYERED.0;
        if through {
            ex |= WS_EX_TRANSPARENT.0;
        } else {
            ex &= !WS_EX_TRANSPARENT.0;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
        SetLayeredWindowAttributes(h, COLORREF(0), alpha, LWA_ALPHA).is_ok()
    }
}

/// Modo diagnóstico: graba lo que se ve en pantalla (overlay incluido) al abrir o cerrar el overlay,
/// 24 fotogramas en ~1 s, y los deja en una hoja (6×4) junto a los registros, que se suben al
/// servidor (solo en los PCs autorizados). Así el soporte ve el destello / salto tal cual.
pub fn diag_record(rect: (i32, i32, i32, i32), what: &'static str) {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        // (24 fotogramas cada ~40 ms ≈ 1 s, en una hoja de 6×4)
        let (fw, fh, cols, n) = (400u32, 225u32, 6u32, 24usize);
        let t0 = std::time::Instant::now();
        // (DXGI ve lo mismo que la pantalla; GDI no ve bien las ventanas OpenGL en capas con NVIDIA)
        let mut frames = match grab_dxgi(rect, fw, fh, n) {
            Ok(f) if !f.is_empty() => f,
            r => {
                if let Err(e) = r {
                    tracing::info!("diagnóstico: sin captura DXGI ({e:#}): uso GDI");
                }
                Vec::new()
            }
        };
        let method = if frames.is_empty() { "GDI" } else { "DXGI" };
        if frames.is_empty() {
            for _ in 0..n {
                let t = t0.elapsed().as_millis();
                if let Some(f) = grab(rect, fw as i32, fh as i32) {
                    frames.push((t, f));
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
        }
        let rows = (n as u32).div_ceil(cols);
        let mut sheet = image::RgbImage::new(fw * cols, fh * rows);
        for (i, (_, f)) in frames.iter().enumerate() {
            let (cx, cy) = ((i as u32 % cols) * fw, (i as u32 / cols) * fh);
            for y in 0..fh {
                for x in 0..fw {
                    let o = ((y * fw + x) * 4) as usize;
                    sheet.put_pixel(cx + x, cy + y, image::Rgb([f[o], f[o + 1], f[o + 2]]));
                }
            }
        }
        let times: Vec<String> = frames.iter().map(|(t, _)| t.to_string()).collect();
        if let Some(dir) = crate::update::exe_dir() {
            let mut out = std::io::Cursor::new(Vec::new());
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 70).encode_image(&sheet).is_ok() {
                let _ = std::fs::write(dir.join(format!("puente-capturas-{what}.jpg")), out.into_inner());
            }
        }
        tracing::info!("diagnóstico: capturas al {what} el overlay ({method}, {} fotogramas, ms: {})", frames.len(), times.join(" "));
        BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// Una captura de la pantalla tal como se ve (con CAPTUREBLT: incluye las ventanas en capas, como
/// el overlay), reducida a ow×oh, en RGBA.
fn grab(r: (i32, i32, i32, i32), ow: i32, oh: i32) -> Option<Vec<u8>> {
    use windows::Win32::Graphics::Gdi::CAPTUREBLT;
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, ow, oh);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, HALFTONE);
        let ok = StretchBlt(mem, 0, 0, ow, oh, Some(screen), r.0, r.1, r.2, r.3, SRCCOPY | CAPTUREBLT).as_bool();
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
        }
        Some(px)
    }
}

/// Capturas con Desktop Duplication (lo que sale de verdad por el monitor): `n` fotogramas en ~0,6 s
/// de la zona `r`, reducidos a ow×oh (RGBA).
fn grab_dxgi(r: (i32, i32, i32, i32), ow: u32, oh: u32, n: usize) -> anyhow::Result<Vec<(u128, Vec<u8>)>> {
    use anyhow::Context;
    use windows::Win32::Graphics::{Direct3D11::*, Dxgi::Common::DXGI_SAMPLE_DESC};
    let mons = super::capture::monitors()?;
    let (cx, cy) = (r.0 + r.2 / 2, r.1 + r.3 / 2);
    let mon = mons.iter().find(|m| cx >= m.desktop.left && cx < m.desktop.right && cy >= m.desktop.top && cy < m.desktop.bottom).or(mons.first()).context("sin monitores")?;
    let (dev, ctx) = super::create_device(Some(&mon.adapter))?;
    let mut cap = super::capture::Capture::new(&dev, &ctx, &mon.output)?;
    let t0 = std::time::Instant::now();
    let mut out = Vec::new();
    let mut stage: Option<ID3D11Texture2D> = None;
    let mut last: Option<Vec<u8>> = None;
    while out.len() < n && t0.elapsed() < std::time::Duration::from_millis(2000) {
        let new = cap.acquire(35).unwrap_or(false);
        let t = t0.elapsed().as_millis();
        if new || last.is_none() {
            let Some(tex) = cap.texture.clone() else { continue };
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe { tex.GetDesc(&mut d) };
            if stage.is_none() {
                let desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ArraySize: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..d };
                let mut st = None;
                unsafe { dev.CreateTexture2D(&desc, None, Some(&mut st))? };
                stage = st;
            }
            let st = stage.as_ref().unwrap();
            let mut px = vec![0u8; (ow * oh * 4) as usize];
            unsafe {
                ctx.CopyResource(st, &tex);
                let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                let pitch = m.RowPitch as usize;
                let src = std::slice::from_raw_parts(m.pData as *const u8, pitch * d.Height as usize);
                // zona pedida dentro del monitor
                let (ox, oy) = ((r.0 - mon.desktop.left).max(0) as u32, (r.1 - mon.desktop.top).max(0) as u32);
                let (rw, rh) = ((r.2 as u32).min(d.Width - ox.min(d.Width)), (r.3 as u32).min(d.Height - oy.min(d.Height)));
                for y in 0..oh {
                    let sy = (oy + y * rh / oh).min(d.Height - 1) as usize;
                    for x in 0..ow {
                        let sx = (ox + x * rw / ow).min(d.Width - 1) as usize;
                        let i = sy * pitch + sx * 4;
                        let o = ((y * ow + x) * 4) as usize;
                        px[o] = src[i + 2];
                        px[o + 1] = src[i + 1];
                        px[o + 2] = src[i];
                        px[o + 3] = 255;
                    }
                }
                ctx.Unmap(st, 0);
            }
            last = Some(px);
        }
        if let Some(l) = &last {
            out.push((t, l.clone()));
        }
        // (un fotograma cada ~40 ms: 24 cubren ~1 s, el fundido y lo que viene después)
        let next = (out.len() as u64) * 40;
        let now = t0.elapsed().as_millis() as u64;
        if next > now {
            std::thread::sleep(std::time::Duration::from_millis(next - now));
        }
    }
    Ok(out)
}


// ---------------------------------------------------------------- sin quitarle el foco al juego

/// El overlay de la sesión local está abierto encima de un juego a pantalla completa SIN quitarle
/// el foco (si no, el juego se minimiza): el ratón llega al overlay sin activarlo y las teclas las
/// recoge el gancho de teclado (`hotkeys`) y las mete aquí.
pub static NOFOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Teclas recogidas por el gancho: (tecla virtual, pulsada, texto que escribe).
pub static KEYS: std::sync::Mutex<Vec<(u32, bool, Option<String>)>> = std::sync::Mutex::new(Vec::new());

/// ¿El juego en primer plano ocupa su monitor entero (pantalla completa)?
pub fn game_fullscreen() -> bool {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect},
    };
    let Some(g) = crate::win::library::game_window() else { return false };
    unsafe {
        if GetForegroundWindow() != g {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(g, &mut r).is_err() {
            return false;
        }
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(g, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// La ventana del overlay no se activa al pulsarla (WS_EX_NOACTIVATE).
pub fn set_noactivate(thread: u32, on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE};
    let Some(h) = our_window(thread) else { return };
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let ex = if on { ex | WS_EX_NOACTIVATE.0 } else { ex & !WS_EX_NOACTIVATE.0 };
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
    }
}

/// Texto que escribe una tecla con la distribución y las mayúsculas de ahora.
pub fn key_text(vk: u32, scan: u32) -> Option<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let mut st = [0u8; 256];
        for k in [0x10u32, 0xA0, 0xA1, 0x11, 0xA2, 0xA3, 0x12, 0xA4, 0xA5] {
            if GetAsyncKeyState(k as i32) as u16 & 0x8000 != 0 {
                st[k as usize] = 0x80;
            }
        }
        if GetKeyState(0x14) & 1 != 0 {
            st[0x14] = 1;
        }
        let tid = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let mut buf = [0u16; 8];
        let n = ToUnicodeEx(vk, scan, &st, &mut buf, 4, Some(GetKeyboardLayout(tid)));
        (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize])).filter(|t| t.chars().all(|c| !c.is_control()))
    }
}
