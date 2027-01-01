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
    under: crate::caidas::Under,
    /// La próxima imagen es la primera tras reabrir.
    fresh: bool,
    /// La última del escritorio de debajo, apartada (ver caidas.rs).
    held: Option<ID3D11Texture2D>,
    /// Imagen recién llegada, sin decidir, y sus trocitos (para leerlos con la CPU).
    cand: Option<(ID3D11Texture2D, ID3D11Texture2D)>,
    count: Count,
    /// Agranda la ventana del juego para que dejen de cortar (ver ensanche.rs).
    taller: super::ensanche::Taller,
    /// Con poca memoria libre no se reabre hasta aquí (cada reapertura gasta más).
    wait: Option<std::time::Instant>,
    slow: bool,
    low: Option<std::time::Instant>,
}

/// Para el registro: del juego, primeras apartadas, otras apartadas y apartadas que se han enseñado.
#[derive(Default)]
struct Count {
    good: u32,
    first: u32,
    later: u32,
    shown: u32,
}

/// La huella se saca de GRID x GRID cuadraditos de PATCH píxeles repartidos por la imagen.
const GRID: u32 = 12;
const PATCH: u32 = 16;
/// Menos de esto libre (bytes): los cortes seguidos ya no se pagan.
const LOW_MEMORY: u64 = 2_000_000_000;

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
            under: Default::default(),
            fresh: true,
            held: None,
            cand: None,
            count: Default::default(),
            taller: Default::default(),
            wait: None,
            slow: false,
            low: None,
        };
        c.reopen()?;
        Ok(c)
    }

    /// Dónde está ahora este monitor en el escritorio (cambia con la resolución).
    pub fn place(&self) -> Option<windows::Win32::Foundation::RECT> {
        unsafe { self.output.GetDesc() }.ok().map(|d| d.DesktopCoordinates)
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
        let blank = size != self.size || self.texture.is_none();
        if blank {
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
            self.held = None;
            self.cand = None;
            self.under = Default::default();
        }
        let now = std::time::Instant::now();
        if !self.losses.often(now) {
            info!("captura {}x{}", size.0, size.1);
        }
        // (con la textura vacía vale cualquier imagen)
        self.fresh = !blank;
        self.dup = Some(dup);
        Ok(())
    }

    /// ¿Está capturando? (false mientras Windows no deja: monitor apagado, cambio de modo, UAC…)
    pub fn available(&self) -> bool {
        self.dup.is_some()
    }

    /// Espera hasta `timeout_ms` un frame nuevo y lo copia a `self.texture`.
    /// Devuelve `true` si hay imagen nueva o si el cursor se ha movido o cambiado.
    pub fn acquire(&mut self, timeout_ms: u32) -> Result<bool> {
        let t0 = std::time::Instant::now();
        let (mut new, mut held) = self.acquire_one(timeout_ms)?;
        // (la del juego llega 2-5 ms después: se espera ya, antes del siguiente corte)
        while held && t0.elapsed().as_millis() < timeout_ms.min(12) as u128 {
            let (n, h) = self.acquire_one(4)?;
            (new, held) = (new | n, h);
        }
        if self.under.release(self.losses.last(), std::time::Instant::now())
            && let (Some(dst), Some(src)) = (&self.texture, &self.held)
        {
            unsafe { self.ctx.CopyResource(dst, src) };
            self.count.shown += 1;
            new = true;
        }
        Ok(new)
    }

    /// Copia la imagen a `cand` con sus trocitos: así se devuelve enseguida a Windows (retenerla
    /// mientras se mira empeora la mezcla). `false` si no se puede.
    fn copy_candidate(&mut self, src: &ID3D11Texture2D) -> bool {
        if self.size.0 < GRID * PATCH || self.size.1 < GRID * PATCH {
            return false;
        }
        if self.cand.is_none()
            && let Some(t) = &self.texture
        {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            let (mut a, mut b, mut c) = (None, None, None);
            unsafe {
                t.GetDesc(&mut d);
                let small = D3D11_TEXTURE2D_DESC {
                    Width: GRID * PATCH,
                    Height: GRID * PATCH,
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..d
                };
                let _ = self.device.CreateTexture2D(&d, None, Some(&mut a));
                let _ = self.device.CreateTexture2D(&d, None, Some(&mut b));
                let _ = self.device.CreateTexture2D(&small, None, Some(&mut c));
            }
            if let (Some(a), Some(b), Some(c)) = (a, b, c) {
                self.cand = Some((a, c));
                self.held = Some(b);
            }
        }
        let Some((full, small)) = &self.cand else { return false };
        unsafe {
            self.ctx.CopyResource(full, src);
            for gy in 0..GRID {
                for gx in 0..GRID {
                    let (x, y) = ((self.size.0 - PATCH) * gx / (GRID - 1), (self.size.1 - PATCH) * gy / (GRID - 1));
                    let b = D3D11_BOX { left: x, top: y, front: 0, right: x + PATCH, bottom: y + PATCH, back: 1 };
                    self.ctx.CopySubresourceRegion(small, 0, gx * PATCH, gy * PATCH, 0, src, 0, Some(&b));
                }
            }
        }
        true
    }

    /// Decide qué se hace con `cand`. Devuelve si se ha apartado.
    fn judge(&mut self, first: bool) -> bool {
        let now = std::time::Instant::now();
        let Some((full, small)) = &self.cand else { return false };
        let mut prints = Vec::with_capacity((GRID * GRID) as usize);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        let p = PATCH as usize;
        if unsafe { self.ctx.Map(small, 0, D3D11_MAP_READ, 0, Some(&mut m)) }.is_ok() {
            for i in 0..(GRID * GRID) as usize {
                let (gx, gy) = (i % GRID as usize, i / GRID as usize);
                let mut h = std::collections::hash_map::DefaultHasher::new();
                for y in 0..p {
                    let row = unsafe { std::slice::from_raw_parts((m.pData as *const u8).add((gy * p + y) * m.RowPitch as usize + gx * p * 4), p * 4) };
                    std::hash::Hasher::write(&mut h, row);
                }
                prints.push(std::hash::Hasher::finish(&h));
            }
            unsafe { self.ctx.Unmap(small, 0) };
        }
        // (sin poder leerla, solo cuenta si es la primera)
        let hold = if prints.is_empty() { first } else { self.under.hold(prints, first, now) };
        match (hold, first) {
            (false, _) => self.count.good += 1,
            (true, true) => self.count.first += 1,
            (true, false) => self.count.later += 1,
        }
        if let Some(dst) = if hold { &self.held } else { &self.texture } {
            unsafe { self.ctx.CopyResource(dst, full) };
        }
        hold
    }

    /// (hay algo nuevo, la imagen se ha apartado)
    fn acquire_one(&mut self, timeout_ms: u32) -> Result<(bool, bool)> {
        if self.dup.is_none() {
            if let Some(t) = self.wait {
                let left = t.saturating_duration_since(std::time::Instant::now());
                if !left.is_zero() {
                    std::thread::sleep(left.min(std::time::Duration::from_millis(timeout_ms as u64)));
                    return Ok((false, false));
                }
                self.wait = None;
            }
            // Tras perder el acceso (cambio de modo, UAC, bloqueo…) se reintenta sin tumbar la sesión.
            if let Err(e) = self.reopen() {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if self.last_warn.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
                    warn!("captura no disponible: {e:#}");
                    self.last_warn = Some(std::time::Instant::now());
                }
                return Ok((false, false));
            }
            self.last_warn = None;
        }
        let dup = self.dup.clone().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(timeout_ms, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok((false, false)),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST || e.code() == DXGI_ERROR_INVALID_CALL => {
                let now = std::time::Instant::now();
                match self.losses.lost(now) {
                    crate::caidas::Tell::One => warn!("acceso a la captura perdido ({e}); reabriendo"),
                    crate::caidas::Tell::Many(n) => {
                        let c = std::mem::take(&mut self.count);
                        warn!("acceso a la captura perdido una y otra vez ({n} desde el último aviso) · imágenes: {} del juego · apartadas {} primeras y {} más · enseñadas de las apartadas {}", c.good, c.first, c.later, c.shown);
                    }
                    crate::caidas::Tell::Nothing => {}
                }
                self.dup = None;
                if self.losses.often(now)
                    && let Ok(d) = unsafe { self.output.GetDesc() }
                {
                    self.taller.apply(d.DesktopCoordinates, now);
                }
                // (una vez frenada ya no llega a ser «seguidas»: se sigue así hasta que haya memoria)
                self.slow = (self.slow || self.losses.again(now)) && crate::registro::free_memory().is_some_and(|m| m < LOW_MEMORY);
                if self.slow {
                    if self.low.is_none_or(|t| now.duration_since(t).as_secs() >= 10) {
                        self.low = Some(now);
                        warn!("queda poca memoria en el PC: la captura se reabre como mucho 2 veces por segundo");
                    }
                    self.wait = Some(now + std::time::Duration::from_millis(500));
                }
                return Ok((false, false));
            }
            Err(e) => bail!("AcquireNextFrame: {e}"),
        }
        let (mut new, mut held, mut judge) = (false, false, None);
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
                let now = std::time::Instant::now();
                if self.losses.again(now) && self.copy_candidate(&src) {
                    judge = Some(first);
                } else {
                    self.under.good(now);
                    unsafe { self.ctx.CopyResource(self.texture.as_ref().unwrap(), &src) };
                    new = true;
                }
            }
        }
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        if let Some(first) = judge {
            held = self.judge(first);
            new |= !held;
        }
        Ok((new, held))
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
