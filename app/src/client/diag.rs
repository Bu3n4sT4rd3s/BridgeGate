//! Contadores para el registro y las funciones con las que la autoprueba mira y maneja el cliente.

use super::*;

/// Para el registro (cada ~10 s): hueco máximo entre imágenes presentadas y huecos de más de 100 ms.
pub(super) static LAST_PRESENT_US: AtomicU64 = AtomicU64::new(0);

pub(super) static ARR_LAST_US: AtomicU64 = AtomicU64::new(0);

pub(super) static ARR_GAP_US: AtomicU64 = AtomicU64::new(0);

pub(super) static SKIPPED: AtomicU64 = AtomicU64::new(0);

pub(super) static RENDER_MAX_US: AtomicU64 = AtomicU64::new(0);

pub(super) static MAX_GAP_US: AtomicU64 = AtomicU64::new(0);

pub(super) static FREEZES: AtomicU64 = AtomicU64::new(0);

/// Diagnóstico del esqueleto (cada 10 s al registro): recibidas, saltadas por la cadena,
/// decodificadas, sin salida del decodificador, puestas en espera, vencidas, pintadas.
pub(super) static SKEL_DIAG: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Recuperaciones del vídeo tras una pérdida: cuántas, la más larga (ms), RFI e IDR pedidos.
pub(super) static RECOV: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

pub(super) fn diag(a: &AtomicU64) {
    a.fetch_add(1, Ordering::Relaxed);
}

/// Imágenes del esqueleto pintadas (prototipo).
pub(super) static SKEL_SHOWN: AtomicU64 = AtomicU64::new(0);

/// Prueba: no pintar el esqueleto aunque llegue (para comparar con y sin en la misma conexión).
pub(super) static SKEL_OFF: AtomicBool = AtomicBool::new(false);

/// Colchón adaptable (prueba): encendido con `PUENTE_COLCHON=1` o desde la autoprueba.
pub(super) static COLCHON: std::sync::LazyLock<AtomicBool> = std::sync::LazyLock::new(|| AtomicBool::new(std::env::var("PUENTE_COLCHON").is_ok_and(|v| v == "1")));

/// Colchón actual (µs), para el registro y la medida.
pub(super) static COLCHON_US: AtomicU64 = AtomicU64::new(0);

/// Esqueletos pintados durante la medida de la prueba.
pub(super) static SKEL_MEASURED: AtomicU64 = AtomicU64::new(0);

/// Imágenes adivinadas (C): `PUENTE_ESQUELETO_ADIVINAR=0` lo apaga.
pub(super) static GUESS: std::sync::LazyLock<AtomicBool> = std::sync::LazyLock::new(|| AtomicBool::new(!std::env::var("PUENTE_ESQUELETO_ADIVINAR").is_ok_and(|v| v == "0")));

pub(super) static GUESS_SHOWN: AtomicU64 = AtomicU64::new(0);

pub(super) static GUESS_MEASURED: AtomicU64 = AtomicU64::new(0);

/// Lo que más ha tardado en pintarse una adivinada (en la CPU).
pub static GUESS_MAX_US: AtomicU64 = AtomicU64::new(0);

pub fn test_mode() -> bool {
    std::env::var_os("PUENTE_PRUEBA").is_some()
}

/// Autoprueba: lo que manda ahora el PC2 (ancho, alto, fps).
pub fn test_config() -> Option<(u32, u32, u32)> {
    let st = STATS.lock().unwrap().clone()?;
    let c = st.config.lock().unwrap().clone()?;
    Some((c.width, c.height, c.fps))
}

/// Autoprueba: manda una entrada como si viniera del teclado/ratón de este PC.
pub fn test_input(ev: InputEvent) {
    if let Some(i) = INPUT.get() {
        i.lock().unwrap().push(ev);
    }
}

/// Autoprueba: medida del vídeo presentado (latencia por percentiles y tirones).
pub(super) static MEASURING: AtomicBool = AtomicBool::new(false);

pub(super) static MEASURE: Mutex<Option<net::VideoMeter>> = Mutex::new(None);

pub fn test_measure_start() {
    *MEASURE.lock().unwrap() = Some(net::VideoMeter::default());
    SKEL_MEASURED.store(0, Ordering::SeqCst);
    GUESS_MEASURED.store(0, Ordering::SeqCst);
    MEASURING.store(true, Ordering::SeqCst);
}

/// Prueba: pintar o no el esqueleto (se sigue recibiendo igual).
pub fn test_colchon(on: bool) {
    COLCHON.store(on, Ordering::SeqCst);
}

pub fn colchon_ms() -> u64 {
    COLCHON_US.load(Ordering::Relaxed) / 1000
}

pub fn test_skel_paint(on: bool) {
    SKEL_OFF.store(!on, Ordering::SeqCst);
}

/// «Latido» (en estudio): un PING cada tantos ms, para que la radio del móvil no se duerma entre
/// imágenes. 0 = lo normal (cada 500 ms). `PUENTE_LATIDO=10`.
pub(super) static LATIDO_MS: std::sync::LazyLock<AtomicU64> = std::sync::LazyLock::new(|| AtomicU64::new(std::env::var("PUENTE_LATIDO").ok().and_then(|v| v.parse().ok()).filter(|&v| (2..=500).contains(&v)).unwrap_or(0)));

pub fn test_latido(ms: u64) {
    LATIDO_MS.store(ms, Ordering::SeqCst);
}

/// (prueba) Llegada de cada paquete: hora, clase, tamaño y las horas que lleva dentro.
pub(super) static NET_LOG: Mutex<Option<Vec<(u64, u8, u16, u64, u64)>>> = Mutex::new(None);

pub(super) static NET_LOG_ON: AtomicBool = AtomicBool::new(false);

pub(super) fn net_log(k: u8, n: usize, p: &[u8]) {
    if !NET_LOG_ON.load(Ordering::Relaxed) {
        return;
    }
    let at = |i: usize| p.get(i..i + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    // (vídeo: su captura y cuándo salió; esqueleto: la suya; PONG: cuándo salió el PING de aquí y cuándo pasó por allí)
    let (a, b) = match k {
        kind::VIDEO => (at(15), at(27)),
        kind::SKEL => (at(0), 0),
        kind::PONG => (at(0), at(8)),
        _ => (0, 0),
    };
    if let Some(l) = NET_LOG.lock().unwrap().as_mut().filter(|l| l.len() < 150_000) {
        l.push((win::now_us(), k, n as u16, a, b));
    }
}

pub fn test_net_log(on: bool) {
    if on {
        NET_LOG.lock().unwrap().get_or_insert_with(Vec::new);
    }
    NET_LOG_ON.store(on, Ordering::SeqCst);
}

/// Un aviso del Wi-Fi de Windows (clase 255), entre los paquetes.
pub fn test_net_event(source: u64, code: u64) {
    if let Some(l) = NET_LOG.lock().unwrap().as_mut() {
        l.push((win::now_us(), 255, 0, source, code));
    }
}

/// Una marca en el registro de paquetes (clase 0): qué tramo empieza.
pub fn test_net_mark(what: u64) {
    if let Some(l) = NET_LOG.lock().unwrap().as_mut() {
        l.push((win::now_us(), 0, 0, what, 0));
    }
}

pub fn test_net_save(path: &std::path::Path) {
    use std::fmt::Write;
    let Some(l) = NET_LOG.lock().unwrap().take() else { return };
    let mut s = String::new();
    for (t, k, n, a, b) in l {
        let _ = writeln!(s, "{t},{k},{n},{a},{b}");
    }
    let _ = std::fs::write(path, s);
}

/// Esqueletos pintados en la medida en curso.
pub fn test_guess_measured() -> u64 {
    GUESS_MEASURED.load(Ordering::SeqCst)
}

pub fn test_skel_measured() -> u64 {
    SKEL_MEASURED.load(Ordering::SeqCst)
}

pub fn test_measure_stop() -> Option<net::VideoMeter> {
    MEASURING.store(false, Ordering::SeqCst);
    MEASURE.lock().unwrap().take()
}

/// Autoprueba: guarda en PNG lo que se ve en la ventana de vídeo y devuelve la fracción de píxeles
/// «magenta» (el color del juego de prueba).
pub fn test_screenshot(path: &std::path::Path) -> Option<f32> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return None;
    }
    let hwnd = HWND(h as *mut _);
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let (w, hh) = (r.right.max(1), r.bottom.max(1));
        let wdc = GetDC(Some(hwnd));
        let dc = CreateCompatibleDC(Some(wdc));
        let bmp = CreateCompatibleBitmap(wdc, w, hh);
        let old = SelectObject(dc, bmp.into());
        // 1 = solo el área cliente, 2 = contenido completo (también DirectX)
        let _ = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3));
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -hh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * hh * 4) as usize];
        let lines = GetDIBits(dc, bmp, 0, hh as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(Some(hwnd), wdc);
        if lines == 0 {
            return None;
        }
        let mut magenta = 0usize;
        for p in px.chunks_exact_mut(4) {
            let (b, g, r) = (p[0], p[1], p[2]);
            if r > 180 && b > 180 && g < 90 {
                magenta += 1;
            }
            p.swap(0, 2);
            p[3] = 255;
        }
        if let Some(img) = image::RgbaImage::from_raw(w as u32, hh as u32, px) {
            let _ = img.save(path);
        }
        Some(magenta as f32 / (w * hh) as f32)
    }
}

/// Manda al PC2 un resumen de lo que ve este PC (para su registro).
pub(super) fn send_stats(text: &str) {
    if let Some(i) = INPUT.get() {
        let st = i.lock().unwrap();
        let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
        st.tx.lock().unwrap().seal(kind::CLIENT_STATS, text.as_bytes(), &mut out);
        let _ = st.sock.send(&out);
    }
}

/// Autoprueba: manda un paquete de voz como si viniera del micrófono.
pub fn test_send_voice(p: &[u8]) {
    if let Some(i) = INPUT.get() {
        let st = i.lock().unwrap();
        let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
        st.tx.lock().unwrap().seal(kind::VOICE, p, &mut out);
        let _ = st.sock.send(&out);
    }
}
