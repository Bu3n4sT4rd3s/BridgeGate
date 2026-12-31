//! Captura de pantalla con DXGI Desktop Duplication: la imagen se queda en la GPU (sin copias a
//! la CPU). En F5 se capturará la pantalla virtual dedicada al juego; en F1, un monitor real.

use anyhow::{Context, Result, bail};
use tracing::{info, warn};
use windows::{
    Win32::Graphics::{
        Direct3D11::*,
        Dxgi::{Common::*, *},
    },
    core::Interface,
};

/// Monitor elegido para capturar, con el adaptador (GPU) al que está conectado.
pub struct Monitor {
    pub adapter: IDXGIAdapter1,
    pub output: IDXGIOutput1,
    pub name: String,
    pub gpu: String,
    /// Posición en el escritorio virtual (para el ratón absoluto del modo escritorio).
    pub desktop: windows::Win32::Foundation::RECT,
    pub width: u32,
    pub height: u32,
}

/// Lista los monitores conectados al escritorio, en el orden de DXGI.
pub fn monitors() -> Result<Vec<Monitor>> {
    let mut out = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().context("CreateDXGIFactory1")?;
        let mut ai = 0;
        while let Ok(adapter) = factory.EnumAdapters1(ai) {
            ai += 1;
            let gpu = adapter
                .GetDesc1()
                .map(|d| String::from_utf16_lossy(&d.Description).trim_end_matches('\0').to_string())
                .unwrap_or_default();
            tracing::debug!("GPU {}: {gpu}", ai - 1);
            let mut oi = 0;
            while let Ok(output) = adapter.EnumOutputs(oi) {
                oi += 1;
                let desc = output.GetDesc()?;
                if !desc.AttachedToDesktop.as_bool() {
                    continue;
                }
                let r = desc.DesktopCoordinates;
                let name = String::from_utf16_lossy(&desc.DeviceName)
                    .trim_end_matches('\0')
                    .to_string();
                out.push(Monitor {
                    adapter: adapter.clone(),
                    output: output.cast()?,
                    name,
                    gpu: gpu.clone(),
                    desktop: r,
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                });
            }
        }
    }
    Ok(out)
}

/// Forma del cursor convertida a BGRA con alfa normal.
#[derive(Clone)]
pub struct CursorShape {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Estado del cursor del host (Desktop Duplication no lo incluye en la imagen).
#[derive(Clone, Default)]
pub struct CursorState {
    pub visible: bool,
    /// Esquina superior izquierda de la forma (ya descontado el "hotspot"), en píxeles del monitor.
    pub x: i32,
    pub y: i32,
    pub shape: Option<CursorShape>,
    /// Sube cada vez que cambia la forma (para recrear la textura).
    pub shape_version: u64,
}

/// Por qué no deja capturar el monitor: el código primero (los avisos largos se cortan al leerlos)
/// y lo que había en pantalla.
fn why(e: &windows::core::Error) -> String {
    use windows::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    let screen = match unsafe { SHQueryUserNotificationState() } {
        Ok(QUNS_RUNNING_D3D_FULL_SCREEN) => "juego en pantalla completa exclusiva",
        Ok(QUNS_BUSY) => "programa a pantalla completa",
        Ok(QUNS_PRESENTATION_MODE) => "modo presentación",
        _ => "normal",
    };
    let secure = if super::desktop::secure_desktop_active() { "sí" } else { "no" };
    format!("{:#010x} · aviso de administrador o bloqueo: {secure} · pantalla: {screen} · {} Causas típicas: portátil con dos GPU (el monitor va por la integrada), otra app capturando o un aviso de Windows abierto", e.code().0, e.message())
}

pub struct Capture {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dup: Option<IDXGIOutputDuplication>,
    /// Copia propia del último frame (la de DXGI hay que devolverla cuanto antes).
    pub texture: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
    pub cursor: CursorState,
    shape_buf: Vec<u8>,
    last_warn: Option<std::time::Instant>,
    losses: crate::caidas::Losses,
    /// Solo mientras Windows corta la captura una y otra vez (`flapping`).
    old: Option<Old>,
    /// Cuándo se abrió la captura actual, y si aún no ha dado ninguna imagen.
    opened: std::time::Instant,
    fresh: bool,
}

/// Descarte de las imágenes viejas que llegan al reabrir, y lo que se cuenta en el registro.
#[derive(Default)]
struct Old {
    stale: crate::caidas::Stale,
    /// Trocitos de la imagen, legibles por la CPU.
    patches: Option<ID3D11Texture2D>,
    good: u32,
    older: u32,
    returning: u32,
    told: Option<std::time::Instant>,
    sample: Vec<String>,
}

/// La huella se saca de GRID x GRID cuadraditos de PATCH píxeles repartidos por la imagen.
const GRID: u32 = 12;
const PATCH: u32 = 16;

impl Old {
    fn print(&mut self, device: &ID3D11Device, ctx: &ID3D11DeviceContext, src: &ID3D11Texture2D) -> Result<u64> {
        use std::hash::Hasher;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { src.GetDesc(&mut d) };
        if d.Width < GRID * PATCH || d.Height < GRID * PATCH {
            bail!("imagen demasiado pequeña");
        }
        let side = GRID * PATCH;
        if self.patches.is_none() {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: side,
                Height: side,
                MipLevels: 1,
                ArraySize: 1,
                Format: d.Format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut self.patches)) }.context("CreateTexture2D (huella)")?;
        }
        let dst = self.patches.as_ref().context("huella")?;
        for gy in 0..GRID {
            for gx in 0..GRID {
                let x = (d.Width - PATCH) * gx / (GRID - 1);
                let y = (d.Height - PATCH) * gy / (GRID - 1);
                let b = D3D11_BOX { left: x, top: y, front: 0, right: x + PATCH, bottom: y + PATCH, back: 1 };
                unsafe { ctx.CopySubresourceRegion(dst, 0, gx * PATCH, gy * PATCH, 0, src, 0, Some(&b)) };
            }
        }
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { ctx.Map(dst, 0, D3D11_MAP_READ, 0, Some(&mut m)) }.context("leer la huella")?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for y in 0..side as usize {
            h.write(unsafe { std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), side as usize * 4) });
        }
        unsafe { ctx.Unmap(dst, 0) };
        Ok(h.finish())
    }

    /// ¿Se usa esta imagen?
    fn keep(&mut self, print: u64, info: &DXGI_OUTDUPL_FRAME_INFO, opened: std::time::Instant, first: bool) -> bool {
        use crate::caidas::Verdict;
        let now = std::time::Instant::now();
        let v = self.stale.check(print, info.LastPresentTime, now);
        match v {
            Verdict::Good => self.good += 1,
            Verdict::Older => self.older += 1,
            Verdict::Returning => self.returning += 1,
        }
        if self.sample.len() < 40 {
            let (mut q, mut f) = (0i64, 1i64);
            unsafe {
                let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut q);
                let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
            }
            let age = (q - info.LastPresentTime) as f64 * 1000.0 / f.max(1) as f64;
            let what = match v {
                Verdict::Good => "",
                Verdict::Older => " vieja",
                Verdict::Returning => " vuelve",
            };
            self.sample.push(format!("{:04x}{} hace {age:.0} ms, a {} ms de abrir, {} acum{what}", print & 0xffff, if first { " 1ª" } else { "" }, opened.elapsed().as_millis(), info.AccumulatedFrames));
            if self.sample.len() == 40 {
                info!("captura cortada, muestra de imágenes: {}", self.sample.join(" · "));
            }
        }
        let told = *self.told.get_or_insert(now);
        if now.saturating_duration_since(told) >= std::time::Duration::from_secs(10) {
            info!("captura cortada una y otra vez: {} imágenes buenas · descartadas {} por hora vieja y {} por repetirse", self.good, self.older, self.returning);
            (self.good, self.older, self.returning, self.told) = (0, 0, 0, Some(now));
        }
        v == Verdict::Good
    }
}

impl Capture {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, output: &IDXGIOutput1) -> Result<Self> {
        let mut c = Self {
            device: device.clone(),
            ctx: ctx.clone(),
            output: output.clone(),
            dup: None,
            texture: None,
            size: (0, 0),
            cursor: CursorState::default(),
            shape_buf: Vec::new(),
            last_warn: None,
            losses: Default::default(),
            old: None,
            opened: std::time::Instant::now(),
            fresh: true,
        };
        c.reopen()?;
        Ok(c)
    }

    fn reopen(&mut self) -> Result<()> {
        self.dup = None;
        // DuplicateOutput1 pide BGRA explícitamente (evita sorpresas con HDR / 10 bits), pero exige
        // que el proceso sea "per-monitor DPI aware v2" y no existe en todos los sistemas: si falla,
        // se usa el DuplicateOutput clásico.
        let modern = unsafe {
            self.output
                .cast::<IDXGIOutput5>()
                .and_then(|o5| o5.DuplicateOutput1(&self.device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]))
        };
        let dup = match modern {
            Ok(d) => d,
            Err(e) => {
                if self.last_warn.is_none() {
                    warn!("DuplicateOutput1 no disponible ({e}); uso DuplicateOutput");
                }
                unsafe { self.output.DuplicateOutput(&self.device) }.map_err(|e| anyhow::anyhow!("Windows no deja capturar la pantalla: {}", why(&e)))?
            }
        };
        let desc = unsafe { dup.GetDesc() };
        let size = (desc.ModeDesc.Width, desc.ModeDesc.Height);
        if size != self.size || self.texture.is_none() {
            let tdesc = D3D11_TEXTURE2D_DESC {
                Width: size.0,
                Height: size.1,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            unsafe { self.device.CreateTexture2D(&tdesc, None, Some(&mut tex)) }.context("CreateTexture2D")?;
            self.texture = tex;
            self.size = size;
            self.old = None; // (textura vacía: la próxima imagen vale siempre)
        }
        if !self.flapping() {
            info!("captura {}x{}", size.0, size.1);
        }
        self.dup = Some(dup);
        (self.opened, self.fresh) = (std::time::Instant::now(), true);
        Ok(())
    }

    /// ¿Windows corta la captura una y otra vez? (algunos juegos en pantalla completa: ver caidas.rs)
    fn flapping(&self) -> bool {
        self.losses.often(std::time::Instant::now())
    }

    /// ¿Está capturando? (false mientras Windows no deja: monitor apagado, cambio de modo, UAC…)
    pub fn available(&self) -> bool {
        self.dup.is_some()
    }

    /// Espera hasta `timeout_ms` un frame nuevo y lo copia a `self.texture`.
    /// Devuelve `true` si hay imagen nueva o si el cursor se ha movido o cambiado.
    pub fn acquire(&mut self, timeout_ms: u32) -> Result<bool> {
        if self.dup.is_none() {
            // Tras perder el acceso (cambio de modo, UAC, bloqueo…) se reintenta sin tumbar la sesión.
            if let Err(e) = self.reopen() {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if self.last_warn.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
                    warn!("captura no disponible: {e:#}");
                    self.last_warn = Some(std::time::Instant::now());
                }
                return Ok(false);
            }
            self.last_warn = None;
        }
        let dup = self.dup.as_ref().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(timeout_ms, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST || e.code() == DXGI_ERROR_INVALID_CALL => {
                match self.losses.lost(std::time::Instant::now()) {
                    crate::caidas::Tell::One => warn!("acceso a la captura perdido ({e}); reabriendo"),
                    crate::caidas::Tell::Many(n) => warn!("acceso a la captura perdido una y otra vez ({n} desde el último aviso)"),
                    crate::caidas::Tell::Nothing => {}
                }
                self.dup = None;
                return Ok(false);
            }
            Err(e) => bail!("AcquireNextFrame: {e}"),
        }
        let mut new = false;
        if info.LastMouseUpdateTime != 0 {
            let p = info.PointerPosition;
            let (vis, x, y) = (p.Visible.as_bool(), p.Position.x, p.Position.y);
            if vis != self.cursor.visible || (vis && (x, y) != (self.cursor.x, self.cursor.y)) {
                new = true;
            }
            self.cursor.visible = vis;
            self.cursor.x = x;
            self.cursor.y = y;
        }
        if info.PointerShapeBufferSize > 0 {
            self.shape_buf.resize(info.PointerShapeBufferSize as usize, 0);
            let mut needed = 0;
            let mut si = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            let ok = unsafe {
                dup.GetFramePointerShape(
                    self.shape_buf.len() as u32,
                    self.shape_buf.as_mut_ptr() as *mut _,
                    &mut needed,
                    &mut si,
                )
            };
            if ok.is_ok() {
                self.cursor.shape = convert_shape(&si, &self.shape_buf);
                self.cursor.shape_version += 1;
                new = true;
            }
        }
        // LastPresentTime == 0 → la imagen del escritorio es la misma.
        if info.LastPresentTime != 0 {
            if let Some(res) = res {
                let src: ID3D11Texture2D = res.cast()?;
                let first = std::mem::replace(&mut self.fresh, false);
                let keep = if self.losses.often(std::time::Instant::now()) {
                    let old = self.old.get_or_insert_with(Default::default);
                    // (si no se puede leer, se usa como siempre)
                    match old.print(&self.device, &self.ctx, &src) {
                        Ok(p) => old.keep(p, &info, self.opened, first),
                        Err(_) => true,
                    }
                } else {
                    true
                };
                if keep {
                    unsafe { self.ctx.CopyResource(self.texture.as_ref().unwrap(), &src) };
                    new = true;
                }
            }
        }
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        Ok(new)
    }
}

/// Convierte los tres formatos de cursor de Windows a BGRA con alfa normal.
/// Los píxeles "inversores" (XOR, p. ej. el cursor de texto) se aproximan con negro con borde blanco
/// implícito: no se puede invertir el fondo sin leerlo, y así se ve sobre fondos claros y oscuros.
fn convert_shape(si: &DXGI_OUTDUPL_POINTER_SHAPE_INFO, buf: &[u8]) -> Option<CursorShape> {
    let (w, pitch) = (si.Width as usize, si.Pitch as usize);
    let kind = si.Type;
    let h = if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 { si.Height as usize / 2 } else { si.Height as usize };
    if w == 0 || h == 0 || w > 256 || h > 256 {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    let px = |out: &mut Vec<u8>, x: usize, y: usize, bgra: [u8; 4]| {
        let o = (y * w + x) * 4;
        out[o..o + 4].copy_from_slice(&bgra);
    };
    if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_COLOR.0 as u32 {
        for y in 0..h {
            let row = buf.get(y * pitch..y * pitch + w * 4)?;
            out[y * w * 4..(y + 1) * w * 4].copy_from_slice(row);
        }
    } else if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MASKED_COLOR.0 as u32 {
        for y in 0..h {
            for x in 0..w {
                let p = buf.get(y * pitch + x * 4..y * pitch + x * 4 + 4)?;
                let c = if p[3] == 0 {
                    [p[0], p[1], p[2], 255] // color opaco
                } else if p[0] | p[1] | p[2] == 0 {
                    [0, 0, 0, 0] // XOR con 0 = transparente
                } else {
                    [0, 0, 0, 255] // inversor → negro
                };
                px(&mut out, x, y, c);
            }
        }
    } else if kind == DXGI_OUTDUPL_POINTER_SHAPE_TYPE_MONOCHROME.0 as u32 {
        let bit = |row: usize, x: usize| -> Option<bool> { Some(buf.get(row * pitch + x / 8)? & (0x80 >> (x % 8)) != 0) };
        for y in 0..h {
            for x in 0..w {
                let and = bit(y, x)?;
                let xor = bit(y + h, x)?;
                let c = match (and, xor) {
                    (false, false) => [0, 0, 0, 255],
                    (false, true) => [255, 255, 255, 255],
                    (true, false) => [0, 0, 0, 0],
                    (true, true) => [0, 0, 0, 255], // inversor → negro
                };
                px(&mut out, x, y, c);
            }
        }
    } else {
        return None;
    }
    Some(CursorShape { width: w as u32, height: h as u32, bgra: out })
}
