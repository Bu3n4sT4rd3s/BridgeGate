//! Captura de UNA ventana (la del juego) con Windows.Graphics.Capture: el PC1 ve solo el juego,
//! nunca el resto del escritorio (aunque haya otras ventanas encima o al lado).

use super::capture::CursorState;
use anyhow::{Context, Result};
use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Direct3D11::*,
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::{IsIconic, IsWindow},
    },
    core::Interface,
};

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

pub struct WindowCapture {
    pub hwnd: HWND,
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    d3d: IDirect3DDevice,
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    pub texture: Option<ID3D11Texture2D>,
    pub size: (u32, u32),
    /// El cursor lo dibuja la propia captura de Windows: este queda siempre invisible.
    pub cursor: CursorState,
    got_first: bool,
}

unsafe impl Send for WindowCapture {}

impl WindowCapture {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, hwnd: HWND, draw_cursor: bool) -> Result<Self> {
        unsafe {
            // WinRT necesita el apartamento multihilo en este hilo (si no, no llegan frames).
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().context("captura de ventanas no disponible")?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd).context("no se puede capturar la ventana del juego")?;
            let dxgi: IDXGIDevice = device.cast()?;
            let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, FORMAT, 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(draw_cursor);
            let _ = session.SetIsBorderRequired(false); // sin el marco amarillo (Windows 11)
            session.StartCapture()?;
            Ok(Self {
                hwnd,
                device: device.clone(),
                ctx: ctx.clone(),
                d3d,
                _item: item,
                pool,
                session,
                pool_size: size,
                texture: None,
                size: (0, 0),
                cursor: CursorState::default(),
                got_first: false,
            })
        }
    }

    pub fn set_cursor(&self, on: bool) {
        let _ = self.session.SetIsCursorCaptureEnabled(on);
    }

    /// ¿Sigue existiendo la ventana?
    pub fn available(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }

    /// Zona de la pantalla que ocupa la ventana capturada (para colocar el ratón).
    pub fn desktop(&self) -> RECT {
        window_rect(self.hwnd)
    }

    /// Espera un frame nuevo (como mucho `timeout_ms`).
    pub fn acquire(&mut self, timeout_ms: u32) -> Result<bool> {
        let t = std::time::Instant::now();
        loop {
            if let Ok(frame) = self.pool.TryGetNextFrame() {
                let cs = frame.ContentSize()?;
                if cs.Width <= 0 || cs.Height <= 0 || unsafe { IsIconic(self.hwnd).as_bool() } {
                    return Ok(false);
                }
                if cs != self.pool_size {
                    // la ventana cambió de tamaño: el siguiente frame ya vendrá bien
                    self.pool.Recreate(&self.d3d, FORMAT, 2, cs)?;
                    self.pool_size = cs;
                }
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let src: ID3D11Texture2D = unsafe { access.GetInterface()? };
                let mut sd = D3D11_TEXTURE2D_DESC::default();
                unsafe { src.GetDesc(&mut sd) };
                let (w, h) = ((cs.Width as u32).min(sd.Width), (cs.Height as u32).min(sd.Height));
                if self.texture.is_none() || self.size != (w, h) {
                    let desc = D3D11_TEXTURE2D_DESC {
                        Width: w,
                        Height: h,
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
                    unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex))? };
                    self.texture = tex;
                    self.size = (w, h);
                }
                if let Some(dst) = &self.texture {
                    let bx = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
                    unsafe { self.ctx.CopySubresourceRegion(dst, 0, 0, 0, 0, &src, 0, Some(&bx)) };
                }
                let _ = frame.Close();
                if !self.got_first {
                    self.got_first = true;
                    tracing::info!("captura de la ventana: primer frame {}x{}", w, h);
                }
                return Ok(true);
            }
            if t.elapsed().as_millis() as u32 >= timeout_ms {
                return Ok(false);
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
}

/// Rectángulo visible de una ventana en el escritorio.
pub fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32);
    }
    r
}

impl Drop for WindowCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
