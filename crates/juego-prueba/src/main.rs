//! Juego de prueba de la autoprueba: ventana 800x600 con un patrón de colores distinto en cada zona
//! (para medir desplazamientos en las capturas) y una barra blanca que se mueve arriba (para ver
//! que el vídeo está vivo). Con JUEGO_MODO=borde: sin bordes y tapando el monitor entero.
//! Con un «juego-video.mjpeg» en su carpeta o en una de encima: pone ese vídeo (ida y vuelta sin fin),
//! para probar con movimiento como el de un juego de verdad.
//! Anota en el archivo del primer argumento:
//!   K <vk>  tecla pulsada · C <botón>  clic · M <dx> <dy>  movimiento (raw input) · F  primer frame

#![windows_subsystem = "windows"] // (con consola, su ventana negra tapaba la del juego)

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use std::{io::Write, sync::Mutex};
    use windows::{
        Win32::{
            Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::Gdi::{
                ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLIP_DEFAULT_PRECIS, COLORONCOLOR, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DeleteDC, HDC, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt, TRANSPARENT, TextOutW, DIB_RGB_COLORS, DeleteObject, EndPaint, FillRect, InvalidateRect, PAINTSTRUCT, SRCCOPY, StretchDIBits},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Input::{GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RIDEV_INPUTSINK, RIM_TYPEMOUSE, RegisterRawInputDevices},
                WindowsAndMessaging::*,
            },
        },
        core::w,
    };

    /// Las imágenes del vídeo (JPEG sueltos) y cuándo empezó.
    static VIDEO: std::sync::OnceLock<Option<(Vec<Vec<u8>>, std::time::Instant)>> = std::sync::OnceLock::new();

    fn video() -> Option<&'static (Vec<Vec<u8>>, std::time::Instant)> {
        VIDEO
            .get_or_init(|| {
                let exe = std::env::current_exe().ok()?;
                let data = exe.ancestors().skip(1).find_map(|d| std::fs::read(d.join("juego-video.mjpeg")).ok())?;
                // (cada JPEG: de FF D8 FF a FF D9)
                let mut out = Vec::new();
                let mut start = None;
                for i in 0..data.len().saturating_sub(1) {
                    match (data[i], data[i + 1]) {
                        (0xFF, 0xD8) if start.is_none() => start = Some(i),
                        (0xFF, 0xD9) => {
                            if let Some(s) = start.take() {
                                out.push(data[s..i + 2].to_vec());
                            }
                        }
                        _ => {}
                    }
                }
                (!out.is_empty()).then(|| (out, std::time::Instant::now()))
            })
            .as_ref()
    }

    /// JPEG → píxeles BGRX.
    fn decode(jpg: &[u8]) -> windows::core::Result<(i32, i32, Vec<u8>)> {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, IWICImagingFactory, WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand},
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        };
        thread_local!(static F: std::cell::OnceCell<IWICImagingFactory> = const { std::cell::OnceCell::new() });
        unsafe {
            let f = F.with(|c| -> windows::core::Result<IWICImagingFactory> {
                if let Some(f) = c.get() {
                    return Ok(f.clone());
                }
                let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let _ = c.set(f.clone());
                Ok(f)
            })?;
            let st = f.CreateStream()?;
            st.InitializeFromMemory(jpg)?;
            let dec = f.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
            let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGR, &dec.GetFrame(0)?)?;
            let (mut w, mut h) = (0u32, 0u32);
            src.GetSize(&mut w, &mut h)?;
            let mut px = vec![0u8; (w * h * 4) as usize];
            src.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
            Ok((w as i32, h as i32, px))
        }
    }

    /// El vídeo con un marcador encima, como el de un juego: paneles y textos quietos, y un contador que
    /// cambia cada segundo. (Se compone aparte y se pinta de una vez: sin parpadeo.)
    unsafe fn hud(hdc: HDC, r: &RECT, (w, h): (i32, i32), px: &[u8], bi: &BITMAPINFO, secs: u64) -> bool {
        unsafe {
            let dc = CreateCompatibleDC(Some(hdc));
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return false;
            };
            std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len().min((w * h * 4) as usize));
            let old = SelectObject(dc, bmp.into());
            let panel = CreateSolidBrush(COLORREF(0x0030201A));
            for p in [RECT { left: 16, top: h - 104, right: 420, bottom: h - 16 }, RECT { left: w - 300, top: 16, right: w - 16, bottom: 150 }, RECT { left: w / 2 - 80, top: 8, right: w / 2 + 80, bottom: 48 }] {
                FillRect(dc, &p, panel);
            }
            let _ = DeleteObject(panel.into());
            SetBkMode(dc, TRANSPARENT);
            let text = |x: i32, y: i32, size: i32, color: u32, t: &str| {
                let f = CreateFontW(-size, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
                let o = SelectObject(dc, f.into());
                SetTextColor(dc, COLORREF(color));
                let t: Vec<u16> = t.encode_utf16().collect();
                let _ = TextOutW(dc, x, y, &t);
                SelectObject(dc, o);
                let _ = DeleteObject(f.into());
            };
            text(28, h - 98, 22, 0x00FFFFFF, "SALUD  266 / 1480");
            text(28, h - 66, 14, 0x0080E0FF, "Escudo 75   Munición 24/90   Botiquines 3");
            text(28, h - 42, 11, 0x00C0C0C0, "[E] Abrir puerta   [R] Recargar   [Q] Cambiar arma");
            text(w - 288, 22, 16, 0x0060D0FF, "MISIONES");
            text(w - 288, 48, 13, 0x00FFFFFF, "Encuentra la llave del almacén");
            text(w - 288, 70, 13, 0x00FFFFFF, "Habla con el guardia (0/1)");
            text(w - 288, 92, 11, 0x00B0B0B0, "Distancia: 350 m · Nivel recomendado 12");
            text(w - 288, 114, 11, 0x00B0B0B0, "Recompensa: 1200 monedas");
            text(w / 2 - 32, 10, 24, 0x00FFFFFF, &format!("{:02}:{:02}", secs / 60 % 60, secs % 60));
            SetStretchBltMode(hdc, COLORONCOLOR);
            let ok = StretchBlt(hdc, 0, 0, r.right, r.bottom, Some(dc), 0, 0, w, h, SRCCOPY).as_bool();
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ok
        }
    }

    static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
    static TICK: Mutex<i32> = Mutex::new(0);

    fn log(s: &str) {
        if let Some(f) = LOG.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{s}");
            let _ = f.flush();
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut r = RECT::default();
                    let _ = GetClientRect(hwnd, &mut r);
                    if let Some((frames, t0)) = video() {
                        // (a 30 por segundo)
                        let n = (t0.elapsed().as_millis() as usize * 30 / 1000) % frames.len();
                        if let Ok((w, h, px)) = decode(&frames[n]) {
                            let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                            if !hud(hdc, &r, (w, h), &px, &bi, t0.elapsed().as_secs()) {
                                StretchDIBits(hdc, 0, 0, r.right, r.bottom, 0, 0, w, h, Some(px.as_ptr() as *const _), &bi, DIB_RGB_COLORS, SRCCOPY);
                            }
                        }
                        let _ = EndPaint(hwnd, &ps);
                        return LRESULT(0);
                    }
                    // magenta (la autoprueba mide cuánto del vídeo es magenta) o, en la prueba del overlay
                    // (JUEGO_MODO puesto), un patrón: un color distinto en cada píxel (claros: con el
                    // overlay encima, oscurecidos, se distinguen de sus paneles)
                    if std::env::var_os("JUEGO_MODO").is_none() {
                        let bg = CreateSolidBrush(COLORREF(0x00FF00FF));
                        FillRect(hdc, &r, bg);
                        let _ = DeleteObject(bg.into());
                    }
                    let (w, h) = (r.right.max(1), r.bottom.max(1));
                    let px: Vec<u32> = (0..h * w)
                        .map(|i| {
                            let (x, y) = (i % w, i / w);
                            let c = |v: i32| (120 + v.rem_euclid(136)) as u32;
                            // (varía en cada píxel: un desplazamiento de 1-2 px ya se nota)
                            (c(x * 5 + y * 2) << 16) | (c(y * 5 + x) << 8) | c((x / 32 + y / 32) * 13)
                        })
                        .collect();
                    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                    if std::env::var_os("JUEGO_MODO").is_some() {
                        StretchDIBits(hdc, 0, 0, w, h, 0, 0, w, h, Some(px.as_ptr() as *const _), &bi, DIB_RGB_COLORS, SRCCOPY);
                    }
                    let t = *TICK.lock().unwrap();
                    let x = (t * 8) % (r.right.max(1));
                    let bar = RECT { left: x, top: 0, right: x + 40, bottom: 60 };
                    let white = CreateSolidBrush(COLORREF(0x00FFFFFF));
                    FillRect(hdc, &bar, white);
                    let _ = DeleteObject(white.into());
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_TIMER => {
                    *TICK.lock().unwrap() += 1;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    LRESULT(0)
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    log(&format!("K {}", wp.0));
                    LRESULT(0)
                }
                WM_LBUTTONDOWN => {
                    log("C 0");
                    LRESULT(0)
                }
                WM_RBUTTONDOWN => {
                    log("C 1");
                    LRESULT(0)
                }
                WM_INPUT => {
                    let mut raw = RAWINPUT::default();
                    let mut size = std::mem::size_of::<RAWINPUT>() as u32;
                    if GetRawInputData(HRAWINPUT(lp.0 as *mut _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size, std::mem::size_of::<RAWINPUTHEADER>() as u32) != u32::MAX
                        && raw.header.dwType == RIM_TYPEMOUSE.0
                    {
                        let m = raw.data.mouse;
                        if m.lLastX != 0 || m.lLastY != 0 {
                            log(&format!("M {} {}", m.lLastX, m.lLastY));
                        }
                    }
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
                WM_CLOSE => {
                    log("Q");
                    let _ = DestroyWindow(hwnd);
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

    pub fn run() {
        let path = std::env::args().nth(1).unwrap_or_else(|| "juego-prueba.log".into());
        *LOG.lock().unwrap() = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
        log("S");
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let inst = GetModuleHandleW(None).unwrap();
            let class = w!("PuenteJuegoPrueba");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc);
            let borde = std::env::var("JUEGO_MODO").is_ok_and(|m| m == "borde");
            let hwnd = if borde {
                let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
                CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Juego de prueba"), WS_POPUP | WS_VISIBLE, 0, 0, sw, sh, None, None, Some(inst.into()), None).unwrap()
            } else {
                CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("Juego de prueba"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 150, if video().is_some() { 1296 } else { 800 }, if video().is_some() { 759 } else { 600 }, None, None, Some(inst.into()), None).unwrap()
            };
            let rid = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd };
            let _ = RegisterRawInputDevices(&[rid], std::mem::size_of::<RAWINPUTDEVICE>() as u32);
            SetTimer(Some(hwnd), 1, if video().is_some() { 15 } else { 33 }, None);
            let _ = SetForegroundWindow(hwnd);
            log("F");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
