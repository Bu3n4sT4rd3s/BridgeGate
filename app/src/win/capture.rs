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
            info!("GPU {}: {gpu}", ai - 1);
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
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                });
            }
        }
    }
    Ok(out)
}

pub struct Capture {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dup: Option<IDXGIOutputDuplication>,
    /// Copia propia del último frame (la de DXGI hay que devolverla cuanto antes).
    pub texture: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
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
                warn!("DuplicateOutput1 no disponible ({e}); uso DuplicateOutput");
                unsafe { self.output.DuplicateOutput(&self.device) }.context(
                    "no se puede capturar la pantalla (DuplicateOutput). Causas típicas: portátil con dos GPU \
                     (el monitor va por la integrada), otra app capturando en exclusiva o pantalla segura (UAC/bloqueo)",
                )?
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
        }
        info!("captura {}x{}", size.0, size.1);
        self.dup = Some(dup);
        Ok(())
    }

    /// Espera hasta `timeout_ms` un frame nuevo y lo copia a `self.texture`.
    /// Devuelve `true` si hay imagen nueva.
    pub fn acquire(&mut self, timeout_ms: u32) -> Result<bool> {
        if self.dup.is_none() {
            // Tras perder el acceso (cambio de modo, UAC, bloqueo…) se reintenta sin tumbar la sesión.
            if let Err(e) = self.reopen() {
                std::thread::sleep(std::time::Duration::from_millis(100));
                warn!("captura no disponible: {e:#}");
                return Ok(false);
            }
        }
        let dup = self.dup.as_ref().unwrap();
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(timeout_ms, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST || e.code() == DXGI_ERROR_INVALID_CALL => {
                warn!("acceso a la captura perdido ({e}); reabriendo");
                self.dup = None;
                return Ok(false);
            }
            Err(e) => bail!("AcquireNextFrame: {e}"),
        }
        let mut new = false;
        // LastPresentTime == 0 → solo cambió el cursor; la imagen es la misma.
        if info.LastPresentTime != 0 {
            if let Some(res) = res {
                let src: ID3D11Texture2D = res.cast()?;
                unsafe { self.ctx.CopyResource(self.texture.as_ref().unwrap(), &src) };
                new = true;
            }
        }
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        Ok(new)
    }
}
