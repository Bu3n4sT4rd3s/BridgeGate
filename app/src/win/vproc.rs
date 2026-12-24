//! Procesador de vídeo D3D11 (hardware de la GPU, cualquier fabricante): conversión de color
//! y escalado en una sola pasada, sin pasar por la CPU.
//! - Host: BGRA (captura) → NV12 (entrada del codificador), con reescalado a la resolución pedida.
//! - Cliente: NV12 (salida del decodificador) → BGRA (back buffer), con escalado a la ventana.

use anyhow::{Context, Result};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{DXGI_COLOR_SPACE_TYPE, DXGI_RATIONAL},
        },
    },
    core::Interface,
};

pub struct VideoProc {
    vdev: ID3D11VideoDevice,
    vctx: ID3D11VideoContext,
    en: ID3D11VideoProcessorEnumerator,
    proc_: ID3D11VideoProcessor,
    pub in_size: (u32, u32),
    pub out_size: (u32, u32),
}

impl VideoProc {
    pub fn new(
        device: &ID3D11Device,
        ctx: &ID3D11DeviceContext,
        in_size: (u32, u32),
        out_size: (u32, u32),
        in_cs: DXGI_COLOR_SPACE_TYPE,
        out_cs: DXGI_COLOR_SPACE_TYPE,
    ) -> Result<Self> {
        let vdev: ID3D11VideoDevice = device.cast().context("ID3D11VideoDevice")?;
        let vctx: ID3D11VideoContext = ctx.cast().context("ID3D11VideoContext")?;
        let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            InputWidth: in_size.0,
            InputHeight: in_size.1,
            OutputFrameRate: DXGI_RATIONAL { Numerator: 60, Denominator: 1 },
            OutputWidth: out_size.0,
            OutputHeight: out_size.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        unsafe {
            let en = vdev.CreateVideoProcessorEnumerator(&desc).context("CreateVideoProcessorEnumerator")?;
            let proc_ = vdev.CreateVideoProcessor(&en, 0).context("CreateVideoProcessor")?;
            // Sin "mejoras" automáticas del driver: añaden latencia y cambian colores.
            vctx.VideoProcessorSetStreamAutoProcessingMode(&proc_, 0, false);
            vctx.VideoProcessorSetStreamFrameFormat(&proc_, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            if let Ok(v1) = vctx.cast::<ID3D11VideoContext1>() {
                v1.VideoProcessorSetStreamColorSpace1(&proc_, 0, in_cs);
                v1.VideoProcessorSetOutputColorSpace1(&proc_, out_cs);
            }
            Ok(Self { vdev, vctx, en, proc_, in_size, out_size })
        }
    }

    pub fn input_view(&self, tex: &ID3D11Texture2D, slice: u32) -> Result<ID3D11VideoProcessorInputView> {
        let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice },
            },
        };
        let mut view = None;
        unsafe {
            self.vdev
                .CreateVideoProcessorInputView(tex, &self.en, &desc, Some(&mut view))
                .context("CreateVideoProcessorInputView")?;
        }
        view.context("vista de entrada nula")
    }

    pub fn output_view(&self, tex: &ID3D11Texture2D, slice: u32) -> Result<ID3D11VideoProcessorOutputView> {
        let mut tdesc = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut tdesc) };
        let desc = if tdesc.ArraySize > 1 {
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 },
                },
            }
        } else {
            D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            }
        };
        let mut view = None;
        unsafe {
            self.vdev
                .CreateVideoProcessorOutputView(tex, &self.en, &desc, Some(&mut view))
                .context("CreateVideoProcessorOutputView")?;
        }
        view.context("vista de salida nula")
    }

    /// Reescalado inteligente de la gráfica al agrandar la imagen (NVIDIA RTX Video Super
    /// Resolution, Intel Video Super Resolution): con poca red se manda menos resolución y aquí se
    /// recupera nitidez. Si la gráfica o el driver no lo tienen, no pasa nada (los dos se piden; el
    /// que no es del fabricante simplemente falla). Devuelve qué fabricante lo ha aceptado.
    pub fn super_resolution(&self) -> Option<&'static str> {
        use windows::core::GUID;
        unsafe {
            // NVIDIA (como Chrome/Edge): versión 1, método 2 = super resolución, activar.
            const NV: GUID = GUID::from_values(0xd43ce1b3, 0x1f4b, 0x48ac, [0xba, 0xee, 0xc3, 0xc2, 0x53, 0x95, 0x93, 0x0b]);
            let nv: [u32; 3] = [1, 2, 1];
            if self.vctx.VideoProcessorSetStreamExtension(&self.proc_, 0, &NV, 12, nv.as_ptr().cast()) >= 0 {
                return Some("NVIDIA");
            }
            // Intel: versión 3 → modo preproceso → escalado «super resolución».
            const INTEL: GUID = GUID::from_values(0xedd1d4b9, 0x8659, 0x4cbc, [0xa4, 0xd6, 0x98, 0x59, 0xa2, 0x0a, 0x40, 0x4d]);
            #[repr(C)]
            struct Ext {
                function: u32,
                param: *const core::ffi::c_void,
            }
            let (version, mode, scaling) = (3u32, 1u32, 2u32);
            let size = std::mem::size_of::<Ext>() as u32;
            let e = Ext { function: 0x01, param: (&version as *const u32).cast() };
            if self.vctx.VideoProcessorSetOutputExtension(&self.proc_, &INTEL, size, (&e as *const Ext).cast()) < 0 {
                return None;
            }
            let e = Ext { function: 0x20, param: (&mode as *const u32).cast() };
            if self.vctx.VideoProcessorSetOutputExtension(&self.proc_, &INTEL, size, (&e as *const Ext).cast()) < 0 {
                return None;
            }
            let e = Ext { function: 0x37, param: (&scaling as *const u32).cast() };
            if self.vctx.VideoProcessorSetStreamExtension(&self.proc_, 0, &INTEL, size, (&e as *const Ext).cast()) < 0 {
                return None;
            }
            Some("Intel")
        }
    }

    /// Copia `src` (rectángulo de la entrada) a `dst` (rectángulo de la salida), convirtiendo y
    /// escalando. Lo que queda fuera de `dst` se pinta de negro.
    pub fn blt(
        &self,
        input: &ID3D11VideoProcessorInputView,
        output: &ID3D11VideoProcessorOutputView,
        src: RECT,
        dst: RECT,
    ) -> Result<()> {
        unsafe {
            self.vctx.VideoProcessorSetStreamSourceRect(&self.proc_, 0, true, Some(&src));
            self.vctx.VideoProcessorSetStreamDestRect(&self.proc_, 0, true, Some(&dst));
            let full = RECT { left: 0, top: 0, right: self.out_size.0 as i32, bottom: self.out_size.1 as i32 };
            self.vctx.VideoProcessorSetOutputTargetRect(&self.proc_, true, Some(&full));
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                OutputIndex: 0,
                InputFrameOrField: 0,
                PastFrames: 0,
                FutureFrames: 0,
                ppPastSurfaces: std::ptr::null_mut(),
                pInputSurface: ManuallyDrop::new(Some(input.clone())),
                ppFutureSurfaces: std::ptr::null_mut(),
                ppPastSurfacesRight: std::ptr::null_mut(),
                pInputSurfaceRight: ManuallyDrop::new(None),
                ppFutureSurfacesRight: std::ptr::null_mut(),
            };
            let r = self.vctx.VideoProcessorBlt(&self.proc_, output, 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            r.context("VideoProcessorBlt")
        }
    }
}

/// Rectángulo destino que encaja `src` dentro de `dst` sin deformar (bandas negras si hace falta).
/// Zoom del vídeo en el PC que mira (100 = sin zoom) y su centro (0..65535 en cada eje).
pub static ZOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
pub static ZOOM_CENTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x8000_8000);

/// Parte de la imagen que se ve con el zoom actual.
pub fn zoom_src(f: (u32, u32)) -> RECT {
    use std::sync::atomic::Ordering;
    let z = ZOOM.load(Ordering::Relaxed).clamp(100, 400) as f64 / 100.0;
    if z <= 1.0 {
        return RECT { left: 0, top: 0, right: f.0 as i32, bottom: f.1 as i32 };
    }
    let c = ZOOM_CENTER.load(Ordering::Relaxed);
    let (cx, cy) = ((c >> 16) as f64 / 65535.0 * f.0 as f64, (c & 0xFFFF) as f64 / 65535.0 * f.1 as f64);
    let (w, h) = (f.0 as f64 / z, f.1 as f64 / z);
    let l = (cx - w / 2.0).clamp(0.0, f.0 as f64 - w);
    let t = (cy - h / 2.0).clamp(0.0, f.1 as f64 - h);
    RECT { left: l as i32, top: t as i32, right: (l + w) as i32, bottom: (t + h) as i32 }
}

pub fn letterbox(src: (u32, u32), dst: (u32, u32)) -> RECT {
    let (sw, sh) = (src.0 as f64, src.1 as f64);
    let (dw, dh) = (dst.0 as f64, dst.1 as f64);
    let scale = (dw / sw).min(dh / sh);
    let (w, h) = ((sw * scale).round() as i32, (sh * scale).round() as i32);
    let x = (dst.0 as i32 - w) / 2;
    let y = (dst.1 as i32 - h) / 2;
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Sonda de las pruebas: color del centro de una textura (BGRA o NV12), para saber dónde se pone
/// negra una imagen. Espera a la GPU: solo en la autoprueba.
#[derive(Default)]
pub struct Probe {
    stage: Option<(ID3D11Texture2D, D3D11_TEXTURE2D_DESC)>,
    was_black: Option<bool>,
    logged: u32,
}

impl Probe {
    /// (b, g, r) si es BGRA; (y, u, v) si es NV12. `size`: tamaño útil de la imagen.
    pub fn center(&mut self, device: &ID3D11Device, ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, slice: u32, size: (u32, u32)) -> Result<[u8; 3]> {
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC};
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut d) };
        if self.stage.as_ref().is_none_or(|(_, s)| (s.Width, s.Height, s.Format) != (d.Width, d.Height, d.Format)) {
            let desc = D3D11_TEXTURE2D_DESC { Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0, MipLevels: 1, ArraySize: 1, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, ..d };
            let mut t = None;
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
            self.stage = Some((t.context("textura de la sonda")?, desc));
        }
        let st = &self.stage.as_ref().unwrap().0;
        let (x, y) = ((size.0.min(d.Width) / 2) as usize & !1, (size.1.min(d.Height) / 2) as usize & !1);
        unsafe {
            ctx.CopySubresourceRegion(st, 0, 0, 0, 0, tex, slice * d.MipLevels.max(1), None);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let (p, pitch) = (m.pData as *const u8, m.RowPitch as usize);
            let c = if d.Format == DXGI_FORMAT_NV12 {
                let uv = p.add(pitch * d.Height as usize + pitch * (y / 2) + x);
                [*p.add(pitch * y + x), *uv, *uv.add(1)]
            } else {
                let q = p.add(pitch * y + x * 4);
                [*q, *q.add(1), *q.add(2)]
            };
            ctx.Unmap(st, 0);
            Ok(c)
        }
    }

    /// ¿Hay que anotarlo? Cuando pasa de negro a no negro (o al revés), con tope.
    pub fn changed(&mut self, black: bool) -> bool {
        let ch = self.was_black.replace(black) != Some(black);
        self.logged += ch as u32;
        ch && self.logged <= 200
    }
}
