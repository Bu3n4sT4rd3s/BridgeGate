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
    first: crate::caidas::First,
    /// La primera imagen tras un corte, apartada (ver caidas.rs), y cuántas van sin usar.
    held: Option<ID3D11Texture2D>,
    unused: u32,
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
            first: Default::default(),
            held: None,
            unused: 0,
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
            self.first = Default::default();
        }
        let now = std::time::Instant::now();
        if !self.losses.often(now) {
            info!("captura {}x{}", size.0, size.1);
        }
        // (con la textura vacía vale cualquier imagen)
        self.first.opened(!blank && self.losses.again(now));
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
        let (mut new, held) = self.acquire_one(timeout_ms)?;
        if held {
            // (la del juego llega 2-5 ms después: se espera ya, antes del siguiente corte)
            new |= self.acquire_one(timeout_ms.min(8))?.0;
        }
        if self.first.release(std::time::Instant::now())
            && let (Some(dst), Some(src)) = (&self.texture, &self.held)
        {
            unsafe { self.ctx.CopyResource(dst, src) };
            self.unused = self.unused.saturating_sub(1);
            new = true;
        }
        Ok(new)
    }

    /// Guarda la imagen aparte. `false` si no se puede (entonces se usa como siempre).
    fn keep_aside(&mut self, src: &ID3D11Texture2D) -> bool {
        if self.held.is_none()
            && let Some(t) = &self.texture
        {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            unsafe {
                t.GetDesc(&mut d);
                let _ = self.device.CreateTexture2D(&d, None, Some(&mut self.held));
            }
        }
        let Some(dst) = &self.held else { return false };
        unsafe { self.ctx.CopyResource(dst, src) };
        self.unused += 1;
        true
    }

    /// (hay algo nuevo, la imagen se ha apartado)
    fn acquire_one(&mut self, timeout_ms: u32) -> Result<(bool, bool)> {
        if self.dup.is_none() {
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
                match self.losses.lost(std::time::Instant::now()) {
                    crate::caidas::Tell::One => warn!("acceso a la captura perdido ({e}); reabriendo"),
                    crate::caidas::Tell::Many(n) => {
                        warn!("acceso a la captura perdido una y otra vez ({n} desde el último aviso) · primeras imágenes sin usar: {}", std::mem::take(&mut self.unused));
                    }
                    crate::caidas::Tell::Nothing => {}
                }
                self.dup = None;
                return Ok((false, false));
            }
            Err(e) => bail!("AcquireNextFrame: {e}"),
        }
        let (mut new, mut held) = (false, false);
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
                held = self.first.hold(std::time::Instant::now()) && self.keep_aside(&src);
                if !held {
                    unsafe { self.ctx.CopyResource(self.texture.as_ref().unwrap(), &src) };
                    new = true;
                }
            }
        }
        unsafe {
            let _ = dup.ReleaseFrame();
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
