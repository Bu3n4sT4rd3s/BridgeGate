//! Presentación en la ventana del cliente: NV12 (GPU) → back buffer BGRA con el procesador de
//! vídeo, swap chain "flip" con tearing permitido y latencia de cola 1 (lo mínimo posible).

use super::{decode::Decoder, vproc::{VideoProc, letterbox}};
use anyhow::{Context, Result};
use ffmpeg_sys_next as ff;
use std::collections::HashMap;
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        UI::WindowsAndMessaging::GetClientRect,
    },
    core::Interface,
};

/// (prueba) Fotos ya hechas, de todas las conexiones de este proceso: la autoprueba se conecta dos
/// veces y las de la segunda, con el juego ya cerrado (negras), pisaban las buenas.
static SHOTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static GUESS_SHOTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
use std::sync::atomic::Ordering::Relaxed;

/// (prueba, `PUENTE_PRUEBA_FILM=1`) Grabando lo que se pinta: JPEG seguidos en «film-N.mjpeg» (trozos
/// de menos de 5 MB, 15 MB en total: van por el buzón de la prueba) y «film.csv» con hora, clase
/// (d = buena, s = esqueleto, g = adivinada) y trozo.
pub static FILMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
type FilmMsg = (u64, char, u32, u32, Vec<u8>);

fn film_push(us: u64, kind: char, w: u32, h: u32, bgra: Vec<u8>) {
    static TX: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<FilmMsg>>> = std::sync::OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<FilmMsg>();
        std::thread::spawn(move || film_writer(rx));
        std::sync::Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send((us, kind, w, h, bgra));
}

fn film_writer(rx: std::sync::mpsc::Receiver<FilmMsg>) {
    use std::io::Write;
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
    let Ok(mut csv) = std::fs::File::create(dir.join("film.csv")) else { return };
    let (mut part, mut used, mut total) = (0, 0usize, 0usize);
    let mut file = None;
    for (us, kind, w, h, bgra) in rx {
        if total > 15_000_000 {
            FILMING.store(false, Relaxed);
            continue;
        }
        let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        let mut jpg = Vec::new();
        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 82).encode(&rgb, w, h, image::ExtendedColorType::Rgb8).is_err() {
            continue;
        }
        if file.is_none() || used + jpg.len() > 5_000_000 {
            part += file.is_some() as u32;
            used = 0;
            file = std::fs::File::create(dir.join(format!("film-{part}.mjpeg"))).ok();
        }
        if let Some(f) = file.as_mut() {
            let _ = f.write_all(&jpg);
            let _ = writeln!(csv, "{us},{kind},{part},{}", jpg.len());
        }
        used += jpg.len();
        total += jpg.len();
    }
}

/// El overlay pide una copia de lo que se ve (su fondo, por si la transparencia de la ventana falla).
pub static BACKDROP_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// La última copia: ancho, alto y RGBA (a la mitad de tamaño).
pub static BACKDROP: std::sync::Mutex<Option<(usize, usize, Vec<u8>)>> = std::sync::Mutex::new(None);

pub struct Renderer {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    hwnd: HWND,
    swap: IDXGISwapChain1,
    tearing: bool,
    /// Se avisa cuando Windows puede coger otra imagen (así no se espera dentro de Present: en
    /// algún portátil se quedaba ~470 ms bloqueado ahí cada pocos segundos, sin poder pintar nada).
    waitable: Option<windows::Win32::Foundation::HANDLE>,
    /// Ya se ha cogido el aviso y falta presentar.
    granted: bool,
    /// Desde cuándo no está lista (si se atasca del todo, se presenta igualmente).
    not_ready_since: Option<std::time::Instant>,
    stall_logged: bool,
    /// Lo que devolvió el último Present (p. ej. «tapada»).
    last_present: i32,
    size: (u32, u32),
    vproc: Option<VideoProc>,
    in_views: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    out_views: HashMap<usize, ID3D11VideoProcessorOutputView>,
    /// Copia para el fondo del overlay (y si hay una pendiente de leer).
    bd_stage: Option<(ID3D11Texture2D, (u32, u32))>,
    bd_pending: bool,
    bd_last: Option<std::time::Instant>,
    // Ruta software (decodificación sin GPU): textura NV12 que se rellena desde la CPU.
    sw_tex: Option<(ID3D11Texture2D, (u32, u32))>,
    sws: *mut ff::SwsContext,
    sw_buf: Vec<u8>,
    /// Lo mismo para el esqueleto (otra resolución: con su propio procesador, para no recrear el
    /// del detalle cada vez que se alternan).
    skel: SkelLane,
    /// Reconstrucción por zonas del esqueleto (F3), si la gráfica puede.
    zonas: Option<super::zonas::Zonas>,
    /// Captura de la imagen de detalle que se está pintando (para guardarla como «imagen buena»).
    detail_cap: Option<u64>,
    /// Tamaño de la última imagen de detalle (su sitio en la ventana).
    det_fsize: (u32, u32),
    /// Pintar sin presentar (para las fotos de comparación de la prueba).
    no_present: bool,
    /// (prueba) foto pendiente de la imagen de verdad que llega tras la adivinada n.
    guess_real: Option<u32>,
    /// (prueba) sondas de color: carril del detalle y del esqueleto.
    probes: Option<Box<[super::vproc::Probe; 2]>>,
    guesses: u32,
    /// Prototipo de nitidez: estirado bicúbico y realce, y el alto que se pidió al conectar.
    nitidez: Option<(super::nitidez::Nitidez, u32)>,
    /// Losetas encima del vídeo; `losetas_off`: no se pudo, no se insiste.
    losetas: Option<super::losetas::Show>,
    losetas_off: bool,
    /// Imágenes por segundo del vídeo (lo que puede tardar la gráfica en cada una).
    pub fps: u32,
    /// La gráfica ya reescala con su propia red (RTX): mejor que lo nuestro.
    driver_sr: bool,
}

#[derive(Default)]
struct SkelLane {
    vproc: Option<VideoProc>,
    sw_tex: Option<(ID3D11Texture2D, (u32, u32))>,
    sws: Option<*mut ff::SwsContext>,
    sw_buf: Vec<u8>,
    // (las vistas dependen del procesador con que se crearon: cada carril, las suyas)
    in_views: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    out_views: HashMap<usize, ID3D11VideoProcessorOutputView>,
}

unsafe impl Send for Renderer {}

fn client_size(hwnd: HWND) -> (u32, u32) {
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    (((r.right - r.left).max(1)) as u32, ((r.bottom - r.top).max(1)) as u32)
}

impl Renderer {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, hwnd: HWND) -> Result<Self> {
        unsafe {
            let dxgi_dev: IDXGIDevice1 = device.cast()?;
            let _ = dxgi_dev.SetMaximumFrameLatency(1);
            let factory: IDXGIFactory2 = dxgi_dev.GetAdapter()?.GetParent()?;
            let mut tearing = false;
            if let Ok(f5) = factory.cast::<IDXGIFactory5>() {
                let mut allow = windows::core::BOOL(0);
                if f5
                    .CheckFeatureSupport(
                        DXGI_FEATURE_PRESENT_ALLOW_TEARING,
                        &mut allow as *mut _ as *mut _,
                        std::mem::size_of_val(&allow) as u32,
                    )
                    .is_ok()
                {
                    tearing = allow.as_bool();
                }
            }
            let size = client_size(hwnd);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: swap_flags(tearing),
            };
            let swap = factory
                .CreateSwapChainForHwnd(device, hwnd, &desc, None, None)
                .context("CreateSwapChainForHwnd")?;
            // Alt+Enter lo gestionamos nosotros (pantalla completa sin bordes, sin cambio de modo).
            let _ = factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let waitable = swap.cast::<IDXGISwapChain2>().ok().and_then(|s2| {
                let _ = s2.SetMaximumFrameLatency(1);
                let h = s2.GetFrameLatencyWaitableObject();
                (!h.is_invalid()).then_some(h)
            });
            Ok(Self {
                device: device.clone(),
                ctx: ctx.clone(),
                hwnd,
                swap,
                tearing,
                waitable,
                granted: false,
                not_ready_since: None,
                stall_logged: false,
                last_present: 0,
                size,
                vproc: None,
                in_views: HashMap::new(),
                out_views: HashMap::new(),
                bd_stage: None,
                bd_pending: false,
                bd_last: None,
                sw_tex: None,
                sws: std::ptr::null_mut(),
                sw_buf: Vec::new(),
                skel: SkelLane::default(),
                zonas: None,
                detail_cap: None,
                det_fsize: (0, 0),
                no_present: false,
                guess_real: None,
                probes: std::env::var("PUENTE_PRUEBA_FOTOS_ESQ").is_ok_and(|v| v == "1").then(Default::default),
                guesses: 0,
                nitidez: None,
                losetas: None,
                losetas_off: false,
                fps: 60,
                driver_sr: false,
            })
        }
    }

    /// Olvida las vistas de texturas del decodificador (al recrearlo, sus texturas cambian).
    pub fn reset_decoder_views(&mut self) {
        self.in_views.clear();
        if let Some((n, _)) = self.nitidez.as_mut() {
            n.forget_views();
        }
    }

    /// Losetas nuevas o que ya no valen.
    pub fn tiles(&mut self, u: &crate::losetas::Update) {
        if self.losetas_off {
            return;
        }
        let r = (|| -> Result<()> {
            if self.losetas.is_none() {
                self.losetas = Some(super::losetas::Show::new(&self.device, &self.ctx)?);
            }
            self.losetas.as_mut().unwrap().update(u)
        })();
        if let Err(e) = r {
            tracing::warn!("losetas: {e:#}: se dejan de usar");
            (self.losetas, self.losetas_off) = (None, true);
        }
    }

    /// Prototipo de nitidez (`asked`: el alto que se pidió al conectar).
    pub fn enable_nitidez(&mut self, asked: u32) {
        if self.nitidez.is_none() {
            match super::nitidez::Nitidez::new(&self.device, &self.ctx) {
                Ok(n) => {
                    tracing::info!("nitidez: estirado y realce activos");
                    self.nitidez = Some((n, asked));
                }
                Err(e) => tracing::warn!("nitidez: {e:#}"),
            }
        }
    }

    fn ensure_size(&mut self) -> Result<()> {
        let size = client_size(self.hwnd);
        if size != self.size {
            if let Some(z) = self.zonas.as_mut() {
                z.reset();
            }
            self.out_views.clear();
            self.skel.out_views.clear();
            let flags = swap_flags(self.tearing);
            unsafe {
                self.swap
                    .ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(flags as i32))
                    .context("ResizeBuffers")?;
            }
            self.size = size;
        }
        Ok(())
    }

    /// ¿Se puede pintar ya sin quedarse esperando en Present? Si no, mejor guardar la imagen y
    /// probar en un momento (mientras, se siguen recibiendo y decodificando las siguientes).
    pub fn ready(&mut self) -> bool {
        let Some(h) = self.waitable else { return true };
        if self.granted {
            return true;
        }
        let ok = unsafe { windows::Win32::System::Threading::WaitForSingleObjectEx(h, 0, true) } == windows::Win32::Foundation::WAIT_OBJECT_0;
        if ok {
            self.granted = true;
            if let Some(t) = self.not_ready_since.take()
                && t.elapsed().as_millis() >= 100
            {
                tracing::warn!("pantalla: Windows no aceptó imagen durante {} ms", t.elapsed().as_millis());
            }
            self.stall_logged = false;
            return true;
        }
        let since = *self.not_ready_since.get_or_insert_with(std::time::Instant::now);
        if since.elapsed() >= std::time::Duration::from_millis(100) && !self.stall_logged {
            self.stall_logged = true;
            self.stall_report(since);
        }
        if since.elapsed() >= std::time::Duration::from_secs(1) {
            // (no llega el aviso: se pinta igualmente, aunque espere)
            self.not_ready_since = None;
            return true;
        }
        false
    }

    /// Diagnóstico de un parón de la pantalla: ¿la ventana está tapada, minimizada o sin foco?
    fn stall_report(&self, since: std::time::Instant) {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};
        let (fg, icon, vis) = unsafe { (GetForegroundWindow() == self.hwnd, IsIconic(self.hwnd).as_bool(), IsWindowVisible(self.hwnd).as_bool()) };
        let mut st = DXGI_FRAME_STATISTICS::default();
        let stats = unsafe { self.swap.GetFrameStatistics(&mut st) }.map(|_| format!("presentaciones {} · refrescos {}", st.PresentCount, st.PresentRefreshCount)).unwrap_or_else(|e| format!("sin estadísticas ({:#x})", e.code().0));
        tracing::warn!(
            "pantalla: {} ms sin poder presentar · delante {fg} · minimizada {icon} · visible {vis} · último Present {:#x} · {stats}",
            since.elapsed().as_millis(),
            self.last_present
        );
    }

    /// Activa la reconstrucción por zonas (si falla, el esqueleto se pinta tal cual).
    pub fn enable_zonas(&mut self) {
        if self.zonas.is_none() {
            match super::zonas::Zonas::new(&self.device, &self.ctx) {
                Ok(z) => {
                    tracing::info!("esqueleto: reconstrucción por zonas activa");
                    self.zonas = Some(z);
                }
                Err(e) => tracing::warn!("esqueleto: sin reconstrucción por zonas ({e:#})"),
            }
        }
    }

    /// Imágenes pintadas por zonas desde la última vez.
    pub fn take_zonas_painted(&mut self) -> u64 {
        self.zonas.as_mut().map_or(0, |z| std::mem::take(&mut z.painted))
    }

    /// Guarda un esqueleto recién decodificado (solo si viene de la gráfica).
    pub fn stash_skel(&mut self, frame: &ff::AVFrame, capture_us: u64) {
        let Some(z) = self.zonas.as_mut() else { return };
        if !Decoder::is_hardware(frame) {
            return;
        }
        let raw = frame.data[0] as *mut std::ffi::c_void;
        let Some(tex) = (unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }) else { return };
        if let Err(e) = z.stash(tex, frame.data[1] as usize as u32, (frame.width as u32, frame.height as u32), capture_us) {
            tracing::warn!("esqueleto: zonas: {e:#}");
            self.zonas = None;
        }
    }

    /// Pinta una imagen de detalle de la captura `capture_us`.
    pub fn render_detail(&mut self, frame: &ff::AVFrame, capture_us: u64) -> Result<()> {
        self.detail_cap = Some(capture_us);
        self.det_fsize = (frame.width as u32, frame.height as u32);
        let r = self.render(frame);
        self.detail_cap = None;
        r
    }

    /// Pinta el esqueleto de la captura `capture_us`: por zonas si se puede; si no, ampliado tal cual.
    pub fn render_skel_at(&mut self, frame: &ff::AVFrame, capture_us: u64) -> Result<()> {
        if self.zonas.is_some() && self.det_fsize.0 > 0 {
            self.ensure_size()?;
            let back: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0)? };
            let mut rtv = None;
            unsafe { self.device.CreateRenderTargetView(&back, None, Some(&mut rtv))? };
            let rtv = rtv.context("vista del back buffer")?;
            let rect = letterbox(self.det_fsize, self.size);
            let zsrc = super::vproc::zoom_src((frame.width as u32, frame.height as u32));
            let size = self.size;
            // (prueba: fotos de comparación de las 3 primeras: imagen buena, esqueleto tal cual y por zonas)
            let shot = std::env::var("PUENTE_PRUEBA_FOTOS_ESQ").is_ok_and(|v| v == "1") && SHOTS.load(Relaxed) < 3;
            if shot {
                let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
                let n = SHOTS.load(Relaxed);
                if let Some(det) = self.zonas.as_ref().and_then(|z| z.det_texture()) {
                    let _ = self.read_back(&det, dir.join(format!("esq-{n}-a-detalle.png")));
                }
                self.no_present = true;
                let _ = self.render_skel(frame);
                self.no_present = false;
                let _ = self.read_back(&back, dir.join(format!("esq-{n}-b-esqueleto.png")));
            }
            if self.zonas.as_mut().unwrap().paint(&rtv, size, rect, zsrc, capture_us)? {
                if shot {
                    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
                    let _ = self.read_back(&back, dir.join(format!("esq-{}-c-zonas.png", SHOTS.load(Relaxed))));
                    SHOTS.fetch_add(1, Relaxed);
                }
                return self.present_now('s');
            }
        }
        self.render_skel(frame)
    }

    /// No llega nada: adivina la imagen siguiente a partir del movimiento entre las dos últimas
    /// buenas, `ahead_us` por delante de la última. `false` si no se puede.
    pub fn render_guess(&mut self, ahead_us: u64) -> Result<bool> {
        if self.zonas.is_none() || self.det_fsize.0 == 0 {
            return Ok(false);
        }
        self.ensure_size()?;
        let back: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0)? };
        let mut rtv = None;
        unsafe { self.device.CreateRenderTargetView(&back, None, Some(&mut rtv))? };
        let rtv = rtv.context("vista del back buffer")?;
        let rect = letterbox(self.det_fsize, self.size);
        let size = self.size;
        // (prueba: fotos de 6 adivinadas, con la imagen buena de la que salen; de la 10.ª en adelante:
        // las primeras salen al arrancar, con la pantalla aún en negro)
        self.guesses += 1;
        let shot = std::env::var("PUENTE_PRUEBA_FOTOS_ESQ").is_ok_and(|v| v == "1") && self.guesses >= 10 && GUESS_SHOTS.load(Relaxed) < 6 && self.guess_real.is_none();
        let n = GUESS_SHOTS.load(Relaxed);
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
        if shot && let Some(det) = self.zonas.as_ref().and_then(|z| z.det_texture()) {
            let _ = self.read_back(&det, dir.join(format!("adiv-{}-a-buena.png", n)));
        }
        let tg = std::time::Instant::now();
        if !self.zonas.as_mut().unwrap().paint_guess(&rtv, size, rect, ahead_us)? {
            return Ok(false);
        }
        if shot {
            let _ = self.read_back(&back, dir.join(format!("adiv-{}-b-adivinada.png", n)));
            GUESS_SHOTS.fetch_add(1, Relaxed);
            self.guess_real = Some(n);
            tracing::info!("prueba: adivinada {n}: {ahead_us} us por delante de la captura {} · {:.1} ms con la gráfica y la foto", self.zonas.as_ref().map_or(0, |z| z.det_cap()), tg.elapsed().as_secs_f64() * 1000.0);
        }
        self.present_now('g')?;
        Ok(true)
    }

    fn present_now(&mut self, kind: char) -> Result<()> {
        // (prueba: grabar lo que se pinta, imagen a imagen, con su hora y de qué clase es)
        if FILMING.load(Relaxed)
            && let Ok(back) = unsafe { self.swap.GetBuffer::<ID3D11Texture2D>(0) }
            && let Ok((w, h, bgra)) = self.read_pixels(&back)
        {
            film_push(super::now_us(), kind, w, h, bgra);
        }
        let flags = if self.tearing { DXGI_PRESENT_ALLOW_TEARING } else { DXGI_PRESENT(0) };
        self.granted = false;
        let hr = unsafe { self.swap.Present(0, flags) };
        self.last_present = hr.0;
        hr.ok().context("Present")
    }

    /// Pinta una imagen del esqueleto, ampliada como el detalle.
    pub fn render_skel(&mut self, frame: &ff::AVFrame) -> Result<()> {
        self.swap_lane();
        let r = self.render(frame);
        self.swap_lane();
        r
    }

    fn swap_lane(&mut self) {
        std::mem::swap(&mut self.vproc, &mut self.skel.vproc);
        std::mem::swap(&mut self.sw_tex, &mut self.skel.sw_tex);
        std::mem::swap(&mut self.sw_buf, &mut self.skel.sw_buf);
        std::mem::swap(&mut self.in_views, &mut self.skel.in_views);
        std::mem::swap(&mut self.out_views, &mut self.skel.out_views);
        let other = self.skel.sws.unwrap_or(std::ptr::null_mut());
        self.skel.sws = Some(std::mem::replace(&mut self.sws, other));
    }

    pub fn render(&mut self, frame: &ff::AVFrame) -> Result<()> {
        let t0 = std::time::Instant::now();
        self.ensure_size()?;
        let fsize = (frame.width as u32, frame.height as u32);
        let need_new = self.vproc.as_ref().is_none_or(|v| v.in_size != fsize || v.out_size != self.size);
        if need_new {
            self.in_views.clear();
            self.out_views.clear();
            self.vproc = Some(VideoProc::new(
                &self.device,
                &self.ctx,
                fsize,
                self.size,
                DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709,
                DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709,
            )?);
            // Si la imagen llega más pequeña que la ventana (poca red o resolución baja), que la
            // gráfica la agrande con su reescalado inteligente en vez de solo estirarla.
            if let Some(vp) = &self.vproc
                && (fsize.0 < self.size.0 || fsize.1 < self.size.1)
            {
                let who = vp.super_resolution();
                self.driver_sr = who == Some("NVIDIA");
                match who {
                    Some(who) => tracing::info!("reescalado inteligente de {who}: {}x{} → {}x{}", fsize.0, fsize.1, self.size.0, self.size.1),
                    None => tracing::debug!("sin reescalado inteligente en esta gráfica"),
                }
            }
        }
        let t_prep = t0.elapsed();
        let sw_tex = if Decoder::is_hardware(frame) { None } else { Some(self.upload_software(frame)?) };
        let vproc = self.vproc.as_ref().unwrap();

        let input = if let Some(tex) = sw_tex {
            vproc.input_view(&tex, 0)?
        } else {
            let ptr = frame.data[0] as usize;
            let slice = frame.data[1] as usize as u32;
            if self.in_views.len() > 64 {
                self.in_views.clear();
            }
            match self.in_views.get(&(ptr, slice)) {
                Some(v) => v.clone(),
                None => {
                    let raw = ptr as *mut std::ffi::c_void;
                    let tex = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }.context("textura nula")?;
                    let v = vproc.input_view(tex, slice)?;
                    self.in_views.insert((ptr, slice), v.clone());
                    v
                }
            }
        };

        let back: ID3D11Texture2D = unsafe { self.swap.GetBuffer(0)? };
        let key = back.as_raw() as usize;
        let output = match self.out_views.get(&key) {
            Some(v) => v.clone(),
            None => {
                let v = vproc.output_view(&back, 0)?;
                self.out_views.insert(key, v.clone());
                v
            }
        };
        let src = super::vproc::zoom_src(fsize);
        let t_views = t0.elapsed();
        let rect = letterbox(fsize, self.size);
        // (nitidez: solo el detalle, y solo si hay que agrandarlo)
        let mut done = false;
        if self.detail_cap.is_some() && !self.driver_sr && fsize.1 < (rect.bottom - rect.top) as u32 && Decoder::is_hardware(frame)
            && let Some((n, asked)) = self.nitidez.as_mut()
        {
            let raw = frame.data[0] as *mut std::ffi::c_void;
            let force = super::nitidez::strength(*asked, fsize.1);
            let r = unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) }.context("textura nula").and_then(|t| n.paint(t, frame.data[1] as usize as u32, fsize, src, &back, self.size, rect, force, self.fps));
            match r {
                Ok(()) => done = true,
                Err(e) => {
                    tracing::warn!("nitidez: {e:#}: se deja de usar");
                    self.nitidez = None;
                }
            }
        }
        if !done {
            vproc.blt(&input, &output, src, rect)?;
        }
        // (losetas: solo sin zoom)
        if self.detail_cap.is_some()
            && src.left == 0 && src.top == 0 && src.right == fsize.0 as i32
            && let Some(l) = self.losetas.as_ref()
            && let Err(e) = l.paint(&back, self.size, rect)
        {
            tracing::warn!("losetas: {e:#}: se dejan de usar");
            (self.losetas, self.losetas_off) = (None, true);
        }
        if let Some(mut pr) = self.probes.take() {
            self.probe_frame(&mut pr, frame, &back);
            self.probes = Some(pr);
        }
        let t_blt = t0.elapsed();
        // ¿se pidió una captura? lo que se va a ver, tal cual (antes de presentarlo)
        if let Some(path) = super::clip::take_shot() {
            if let Err(e) = self.read_back(&back, path) {
                super::clip::set_result(format!("no se pudo hacer la captura: {e:#}"), false);
            }
        }
        if BACKDROP_REQ.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if let Err(e) = self.read_backdrop(&back) {
                tracing::debug!("fondo del overlay: {e:#}");
            }
        }
        // (prueba: la imagen de verdad que llega tras una adivinada, para compararlas)
        if self.detail_cap.is_some()
            && let Some(n) = self.guess_real.take()
        {
            let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())).unwrap_or_default();
            let _ = self.read_back(&back, dir.join(format!("adiv-{n}-c-real.png")));
            tracing::info!("prueba: tras la adivinada {n}, la de verdad es la captura {}", self.detail_cap.unwrap_or(0));
        }
        // (imagen buena para la reconstrucción por zonas)
        if let (Some(cap), Some(z)) = (self.detail_cap, self.zonas.as_mut()) {
            if let Err(e) = z.on_detail(&back, self.size, cap) {
                tracing::warn!("esqueleto: zonas: {e:#}");
                self.zonas = None;
            }
        }
        let t_extra = t0.elapsed();
        if self.no_present {
            return Ok(());
        }
        self.present_now(if self.detail_cap.is_some() { 'd' } else { 's' })?;
        // (diagnóstico de los parones al pintar: qué paso se lleva el tiempo)
        let total = t0.elapsed();
        if total.as_millis() >= 100 {
            let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
            tracing::warn!(
                "pintar: {:.0} ms (preparar {:.0} · vistas {:.0} · blt {:.0} · captura/fondo {:.0} · Present {:.0}){}",
                ms(total),
                ms(t_prep),
                ms(t_views - t_prep),
                ms(t_blt - t_views),
                ms(t_extra - t_blt),
                ms(total - t_extra),
                if need_new { " · procesador nuevo" } else { "" }
            );
        }
        Ok(())
    }

    /// Copia del back buffer (a tamaño completo) en RGBA (fondo del overlay). Sin parar la GPU:
    /// se copia ahora y se lee la copia de la vez anterior (ya terminada).
    fn read_backdrop(&mut self, back: &ID3D11Texture2D) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { back.GetDesc(&mut d) };
        // (si hace rato que no se pedía, la copia pendiente es de la vez anterior que se abrió el
        // overlay: vieja; enseñarla hacía que la imagen «saltara» al abrirlo)
        if self.bd_last.is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(300)) {
            self.bd_pending = false;
        }
        self.bd_last = Some(std::time::Instant::now());
        // leer la copia anterior (si es del mismo tamaño)
        if let Some((st, size)) = self.bd_stage.as_ref().filter(|_| self.bd_pending) {
            if *size == (d.Width, d.Height) {
                // (a tamaño completo: a la mitad, el juego se veía peor dentro del overlay)
                let (w, h) = (d.Width as usize, d.Height as usize);
                let mut out = vec![0u8; w * h * 4];
                unsafe {
                    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
                    self.ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
                    let pitch = m.RowPitch as usize;
                    let src = std::slice::from_raw_parts(m.pData as *const u8, pitch * d.Height as usize);
                    for y in 0..h {
                        let row = &src[y * pitch..];
                        for x in 0..w {
                            let (i, o) = (x * 4, (y * w + x) * 4);
                            out[o] = row[i + 2];
                            out[o + 1] = row[i + 1];
                            out[o + 2] = row[i];
                            out[o + 3] = 255;
                        }
                    }
                    self.ctx.Unmap(st, 0);
                }
                *BACKDROP.lock().unwrap() = Some((w, h, out));
            }
        }
        if self.bd_stage.as_ref().is_none_or(|(_, s)| *s != (d.Width, d.Height)) {
            let desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ArraySize: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..d };
            let mut st = None;
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut st))? };
            self.bd_stage = Some((st.context("textura de lectura")?, (d.Width, d.Height)));
        }
        let st = &self.bd_stage.as_ref().unwrap().0;
        unsafe { self.ctx.CopyResource(st, back) };
        self.bd_pending = true;
        Ok(())
    }

    /// (prueba) ¿Se ha puesto negra la imagen? Lo pintado y lo que dio el decodificador.
    fn probe_frame(&self, pr: &mut [super::vproc::Probe; 2], frame: &ff::AVFrame, back: &ID3D11Texture2D) {
        let lane = self.detail_cap.is_none() as usize;
        let Ok(c) = pr[lane].center(&self.device, &self.ctx, back, 0, self.size) else { return };
        if !pr[lane].changed(c.iter().all(|&v| v <= 16)) {
            return;
        }
        let raw = frame.data[0] as *mut std::ffi::c_void;
        let slice = frame.data[1] as usize as u32;
        let dec = match unsafe { ID3D11Texture2D::from_raw_borrowed(&raw) } {
            Some(t) if Decoder::is_hardware(frame) => super::vproc::Probe::default().center(&self.device, &self.ctx, t, slice, (frame.width as u32, frame.height as u32)).map_err(|e| e.to_string()),
            _ => Err("no es de la gráfica".into()),
        };
        tracing::info!(
            "sonda {}: pintado bgr {c:?} · decodificado yuv {dec:?} · {}x{} en {}x{} · captura {:?} · textura {raw:p}/{slice} · marcas {:#x} · errores {:#x}",
            ["detalle", "esqueleto"][lane],
            frame.width,
            frame.height,
            self.size.0,
            self.size.1,
            self.detail_cap,
            frame.flags,
            frame.decode_error_flags
        );
    }

    /// (prueba) Los píxeles de una textura BGRA, sin relleno al final de cada fila.
    fn read_pixels(&self, tex: &ID3D11Texture2D) -> Result<(u32, u32, Vec<u8>)> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut d) };
        let desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ArraySize: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..d };
        let mut st = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut st))? };
        let st = st.context("textura de lectura")?;
        let mut out = Vec::with_capacity((d.Width * d.Height * 4) as usize);
        unsafe {
            self.ctx.CopyResource(&st, tex);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            for y in 0..d.Height as usize {
                out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), d.Width as usize * 4));
            }
            self.ctx.Unmap(&st, 0);
        }
        Ok((d.Width, d.Height, out))
    }

    /// Copia el back buffer (BGRA) a memoria y lo guarda en PNG.
    fn read_back(&self, back: &ID3D11Texture2D, path: std::path::PathBuf) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { back.GetDesc(&mut d) };
        let desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ArraySize: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..d };
        let mut st = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut st))? };
        let st = st.context("textura de lectura")?;
        unsafe {
            self.ctx.CopyResource(&st, back);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let pitch = m.RowPitch as usize;
            let data = std::slice::from_raw_parts(m.pData as *const u8, pitch * d.Height as usize).to_vec();
            self.ctx.Unmap(&st, 0);
            super::clip::save_bgra_png(path, d.Width, d.Height, pitch, data);
        }
        Ok(())
    }

    /// Ruta sin GPU: convierte a NV12 con swscale y sube a una textura.
    fn upload_software(&mut self, frame: &ff::AVFrame) -> Result<ID3D11Texture2D> {
        let (w, h) = (frame.width as u32 & !1, frame.height as u32 & !1);
        if self.sw_tex.as_ref().is_none_or(|(_, s)| *s != (w, h)) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex))? };
            self.sw_tex = Some((tex.context("textura NV12")?, (w, h)));
        }
        unsafe {
            self.sws = ff::sws_getCachedContext(
                self.sws,
                frame.width,
                frame.height,
                std::mem::transmute::<i32, ff::AVPixelFormat>(frame.format),
                w as i32,
                h as i32,
                ff::AVPixelFormat::AV_PIX_FMT_NV12,
                ff::SwsFlags::SWS_FAST_BILINEAR as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            anyhow::ensure!(!self.sws.is_null(), "sws_getCachedContext");
            let pitch = w as usize;
            self.sw_buf.resize(pitch * h as usize * 3 / 2, 0);
            let base = self.sw_buf.as_mut_ptr();
            let dst = [base, base.add(pitch * h as usize), std::ptr::null_mut(), std::ptr::null_mut()];
            let dst_stride = [pitch as i32, pitch as i32, 0, 0];
            ff::sws_scale(
                self.sws,
                frame.data.as_ptr() as *const *const u8,
                frame.linesize.as_ptr(),
                0,
                frame.height,
                dst.as_ptr(),
                dst_stride.as_ptr(),
            );
            let tex = &self.sw_tex.as_ref().unwrap().0;
            self.ctx.UpdateSubresource(tex, 0, None, self.sw_buf.as_ptr() as *const _, pitch as u32, 0);
            Ok(tex.clone())
        }
    }
}

fn swap_flags(tearing: bool) -> u32 {
    (if tearing { DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32 } else { 0 }) | DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32
}

impl Drop for Renderer {
    fn drop(&mut self) {
        unsafe {
            if let Some(h) = self.waitable {
                let _ = windows::Win32::Foundation::CloseHandle(h);
            }
            ff::sws_freeContext(self.sws);
            if let Some(s) = self.skel.sws {
                ff::sws_freeContext(s);
            }
        }
    }
}

/// Presentación sin GPU de vídeo (p. ej. el Windows de la autoprueba, o un PC sin aceleración):
/// el frame (decodificado por CPU) se convierte a BGRA con swscale y se pinta con GDI.
pub struct GdiRenderer {
    hwnd: HWND,
    sws: *mut ff::SwsContext,
    buf: Vec<u8>,
}

unsafe impl Send for GdiRenderer {}

impl GdiRenderer {
    pub fn new(hwnd: HWND) -> Self {
        tracing::warn!("vídeo sin aceleración por GPU: se decodifica y pinta con la CPU");
        Self { hwnd, sws: std::ptr::null_mut(), buf: Vec::new() }
    }

    pub fn render(&mut self, frame: &ff::AVFrame) -> Result<()> {
        use windows::Win32::Graphics::Gdi::*;
        let (w, h) = (frame.width, frame.height);
        unsafe {
            self.sws = ff::sws_getCachedContext(
                self.sws,
                w,
                h,
                std::mem::transmute::<i32, ff::AVPixelFormat>(frame.format),
                w,
                h,
                ff::AVPixelFormat::AV_PIX_FMT_BGRA,
                ff::SwsFlags::SWS_FAST_BILINEAR as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            anyhow::ensure!(!self.sws.is_null(), "sws_getCachedContext");
            self.buf.resize((w * h * 4) as usize, 0);
            let dst = [self.buf.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
            let stride = [w * 4, 0, 0, 0];
            ff::sws_scale(self.sws, frame.data.as_ptr() as *const *const u8, frame.linesize.as_ptr(), 0, h, dst.as_ptr(), stride.as_ptr());
            let (cw, ch) = client_size(self.hwnd);
            let r = letterbox((w as u32, h as u32), (cw.max(1), ch.max(1)));
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let dc = GetDC(Some(self.hwnd));
            SetStretchBltMode(dc, HALFTONE);
            StretchDIBits(dc, r.left, r.top, r.right - r.left, r.bottom - r.top, 0, 0, w, h, Some(self.buf.as_ptr() as *const _), &bi, DIB_RGB_COLORS, SRCCOPY);
            if let Some(path) = super::clip::take_shot() {
                super::clip::save_bgra_png(path, w as u32, h as u32, w as usize * 4, self.buf.clone());
            }
            ReleaseDC(Some(self.hwnd), dc);
        }
        Ok(())
    }
}

impl Drop for GdiRenderer {
    fn drop(&mut self) {
        unsafe { ff::sws_freeContext(self.sws) }
    }
}
