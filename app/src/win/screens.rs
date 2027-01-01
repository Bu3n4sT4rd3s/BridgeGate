//! Qué se captura: un monitor concreto o TODOS juntos (como el escritorio extendido del host).
//! Con "todos", cada monitor se captura por separado y se copia en un lienzo común según su
//! posición en el escritorio de Windows (deben ir en la misma GPU; si no, se omiten los demás).
//!
//! También dice si el host muestra una resolución de otra proporción ESTIRADA (p. ej. 1440x1080 a
//! pantalla completa en un monitor 16:9): así PC1 la estira igual en vez de poner bandas negras.

use super::capture::{Capture, CursorState, Monitor};
use anyhow::{Context, Result};
use tracing::{info, warn};
use windows::{
    Win32::{
        Devices::Display::*,
        Foundation::{ERROR_SUCCESS, RECT},
        Graphics::{Direct3D11::*, Dxgi::Common::*},
    },
    core::Interface,
};

pub struct Screens {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    caps: Vec<(Capture, (i32, i32), String)>,
    canvas: Option<ID3D11Texture2D>,
    canvas_size: (u32, u32),
    /// Zona del escritorio virtual de Windows que se ve en el vídeo.
    pub desktop: RECT,
    /// Cursor en coordenadas del lienzo (solo con varios monitores).
    multi_cursor: CursorState,
    cursor_src: Option<(usize, u64)>,
    rr: usize,
    /// Solo la ventana del juego (Windows.Graphics.Capture).
    window: Option<super::wgc::WindowCapture>,
    /// Imagen negra (modo "solo el juego" sin juego abierto: no se enseña el escritorio).
    blank: Option<(ID3D11Texture2D, std::time::Instant)>,
    /// Plan B de "solo el juego": recorte del monitor al rectángulo de la ventana.
    crop: Option<Crop>,
    /// Último frame recibido.
    pub last_frame: std::time::Instant,
    pub opened: std::time::Instant,
}

struct Crop {
    hwnd: windows::Win32::Foundation::HWND,
    monitor: RECT,
    tex: Option<ID3D11Texture2D>,
    size: (u32, u32),
}

impl Screens {
    /// `selection`: índice de monitor (se corrige si no existe) o None para todos.
    pub fn open(device: &ID3D11Device, ctx: &ID3D11DeviceContext, mons: &[Monitor], selection: Option<usize>, adapter_of: usize) -> Result<Self> {
        anyhow::ensure!(!mons.is_empty(), "no hay monitores");
        let selection = selection.map(|i| if i < mons.len() { i } else { adapter_of.min(mons.len() - 1) });
        let same_gpu = |m: &Monitor| m.adapter.as_raw() == mons[adapter_of].adapter.as_raw();
        let chosen: Vec<&Monitor> = match selection {
            Some(i) => vec![&mons[i]],
            None => {
                let v: Vec<&Monitor> = mons.iter().filter(|m| same_gpu(m)).collect();
                if v.len() < mons.len() {
                    warn!("hay monitores en otra GPU: «todos» solo incluye los de {}", mons[adapter_of].gpu);
                }
                v
            }
        };
        let left = chosen.iter().map(|m| m.desktop.left).min().unwrap();
        let top = chosen.iter().map(|m| m.desktop.top).min().unwrap();
        let right = chosen.iter().map(|m| m.desktop.right).max().unwrap();
        let bottom = chosen.iter().map(|m| m.desktop.bottom).max().unwrap();
        let mut caps = Vec::new();
        for m in &chosen {
            caps.push((Capture::new(device, ctx, &m.output)?, (m.desktop.left - left, m.desktop.top - top), m.name.clone()));
        }
        let mut s = Self {
            device: device.clone(),
            ctx: ctx.clone(),
            caps,
            canvas: None,
            canvas_size: ((right - left) as u32, (bottom - top) as u32),
            desktop: RECT { left, top, right, bottom },
            multi_cursor: CursorState::default(),
            cursor_src: None,
            rr: 0,
            window: None,
            blank: None,
            crop: None,
            last_frame: std::time::Instant::now(),
            opened: std::time::Instant::now(),
        };
        if s.caps.len() > 1 {
            s.make_canvas()?;
        }
        match selection {
            Some(i) => info!("capturando el monitor {} ({})", i + 1, mons[i].name),
            None => info!("capturando todos los monitores ({}x{})", s.canvas_size.0, s.canvas_size.1),
        }
        Ok(s)
    }

    /// El monitor ha cambiado de resolución: dónde está ahora (si no, el ratón apuntaba con la de antes).
    pub fn follow_resolution(&mut self) {
        if let [(c, _, _)] = &self.caps[..]
            && self.window.is_none()
            && self.crop.is_none()
            && let Some(r) = c.place()
        {
            self.desktop = r;
        }
    }

    /// Captura solo una ventana (la del juego).
    pub fn window(device: &ID3D11Device, ctx: &ID3D11DeviceContext, hwnd: windows::Win32::Foundation::HWND, draw_cursor: bool) -> Result<Self> {
        let w = super::wgc::WindowCapture::new(device, ctx, hwnd, draw_cursor)?;
        info!("capturando solo la ventana del juego");
        Ok(Self {
            device: device.clone(),
            ctx: ctx.clone(),
            caps: Vec::new(),
            canvas: None,
            canvas_size: (0, 0),
            desktop: w.desktop(),
            multi_cursor: CursorState::default(),
            cursor_src: None,
            rr: 0,
            window: Some(w),
            blank: None,
            crop: None,
            last_frame: std::time::Instant::now(),
            opened: std::time::Instant::now(),
        })
    }

    /// Imagen negra de `size` (nada que enseñar todavía).
    pub fn blank(device: &ID3D11Device, ctx: &ID3D11DeviceContext, size: (u32, u32)) -> Result<Self> {
        let mut s = Self {
            device: device.clone(),
            ctx: ctx.clone(),
            caps: Vec::new(),
            canvas: None,
            canvas_size: size,
            desktop: RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 },
            multi_cursor: CursorState::default(),
            cursor_src: None,
            rr: 0,
            window: None,
            blank: None,
            crop: None,
            last_frame: std::time::Instant::now(),
            opened: std::time::Instant::now(),
        };
        s.make_canvas()?;
        s.blank = Some((s.canvas.clone().context("lienzo")?, std::time::Instant::now() - std::time::Duration::from_secs(1)));
        info!("modo solo el juego: esperando a que se abra un juego");
        Ok(s)
    }

    /// Plan B: captura el monitor donde está la ventana y recorta solo su rectángulo.
    pub fn window_crop(device: &ID3D11Device, ctx: &ID3D11DeviceContext, mons: &[Monitor], hwnd: windows::Win32::Foundation::HWND) -> Result<Self> {
        let name = foreground_name(hwnd).context("monitor de la ventana")?;
        let i = mons.iter().position(|m| m.name.eq_ignore_ascii_case(&name)).context("monitor de la ventana")?;
        let mut s = Self::open(device, ctx, mons, Some(i), i)?;
        s.crop = Some(Crop { hwnd, monitor: mons[i].desktop, tex: None, size: (0, 0) });
        s.desktop = super::wgc::window_rect(hwnd);
        info!("solo el juego: recortando la ventana del monitor {}", i + 1);
        Ok(s)
    }

    /// Ventana que se está enseñando (captura de ventana o recorte).
    pub fn is_window(&self) -> Option<windows::Win32::Foundation::HWND> {
        self.window.as_ref().map(|w| w.hwnd).or(self.crop.as_ref().map(|c| c.hwnd))
    }

    /// ¿Captura de ventana (no recorte) que no está dando imagen?
    /// (o solo frames negros: pasa con la pantalla completa exclusiva a otra resolución, p. ej. 4:3)
    /// También el recorte, si deja de dar imagen.
    pub fn window_stalled(&self) -> bool {
        let long = std::time::Duration::from_secs(3);
        (self.window.is_some() || self.crop.is_some()) && self.opened.elapsed() > long && (self.last_frame.elapsed() > long || self.window.as_ref().is_some_and(|w| w.black_for() > std::time::Duration::from_secs(4)))
    }

    pub fn is_crop(&self) -> bool {
        self.crop.is_some()
    }

    pub fn is_blank(&self) -> bool {
        self.blank.is_some()
    }

    pub fn set_window_cursor(&self, on: bool) {
        if let Some(w) = &self.window {
            w.set_cursor(on);
        }
    }

    fn make_canvas(&mut self) -> Result<()> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: self.canvas_size.0,
            Height: self.canvas_size.1,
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
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut tex)) }.context("lienzo multimonitor")?;
        // Empieza en negro (huecos entre monitores de distinto tamaño).
        if let Some(t) = &tex {
            let mut rtv = None;
            unsafe {
                self.device.CreateRenderTargetView(t, None, Some(&mut rtv))?;
                if let Some(r) = rtv {
                    self.ctx.ClearRenderTargetView(&r, &[0.0, 0.0, 0.0, 1.0]);
                }
            }
        }
        self.canvas = tex;
        Ok(())
    }

    pub fn available(&self) -> bool {
        if let Some(w) = &self.window {
            return w.available();
        }
        self.blank.is_some() || self.caps.iter().all(|(c, _, _)| c.available())
    }

    /// Nombre del monitor capturado (None si son varios).
    pub fn name(&self) -> Option<&str> {
        if self.window.is_some() || self.blank.is_some() || self.crop.is_some() || self.is_multi() { None } else { Some(&self.caps[0].2) }
    }

    pub fn is_multi(&self) -> bool {
        self.caps.len() > 1
    }

    /// Espera un frame nuevo de cualquiera de los monitores (como mucho `timeout_ms`).
    pub fn acquire(&mut self, timeout_ms: u32) -> Result<bool> {
        if let Some(w) = &mut self.window {
            let got = w.acquire(timeout_ms)?;
            if got {
                self.desktop = w.desktop();
                self.last_frame = std::time::Instant::now();
            }
            return Ok(got);
        }
        if self.crop.is_some() {
            if !self.caps[0].0.acquire(timeout_ms)? {
                return Ok(false);
            }
            let c = self.crop.as_mut().unwrap();
            // (algo se ha puesto delante del juego: el recorte lo enseñaría. Se queda la última imagen;
            // el bucle de la sesión mira cada medio segundo si hay que dejar de recortar)
            if unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } != c.hwnd {
                return Ok(false);
            }
            let wr = super::wgc::window_rect(c.hwnd);
            let m = c.monitor;
            let (l, t) = (wr.left.max(m.left), wr.top.max(m.top));
            let (r, b) = (wr.right.min(m.right), wr.bottom.min(m.bottom));
            if r - l < 16 || b - t < 16 {
                return Ok(false);
            }
            let (w, h) = (((r - l) as u32) & !1, ((b - t) as u32) & !1);
            if c.tex.is_none() || c.size != (w, h) {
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
                c.tex = tex;
                c.size = (w, h);
            }
            if let (Some(dst), Some(src)) = (&c.tex, &self.caps[0].0.texture) {
                let (ox, oy) = ((l - m.left) as u32, (t - m.top) as u32);
                let bx = D3D11_BOX { left: ox, top: oy, front: 0, right: ox + w, bottom: oy + h, back: 1 };
                unsafe { self.ctx.CopySubresourceRegion(dst, 0, 0, 0, 0, src, 0, Some(&bx)) };
            }
            self.desktop = RECT { left: l, top: t, right: l + w as i32, bottom: t + h as i32 };
            // cursor relativo al recorte
            let cur = &self.caps[0].0.cursor;
            self.multi_cursor.visible = cur.visible;
            self.multi_cursor.x = cur.x - (l - m.left);
            self.multi_cursor.y = cur.y - (t - m.top);
            if self.multi_cursor.shape_version != cur.shape_version {
                self.multi_cursor.shape = cur.shape.clone();
                self.multi_cursor.shape_version = cur.shape_version;
            }
            self.last_frame = std::time::Instant::now();
            return Ok(true);
        }
        if let Some((_, last)) = &mut self.blank {
            // un frame negro cada medio segundo basta
            if last.elapsed() >= std::time::Duration::from_millis(500) {
                *last = std::time::Instant::now();
                return Ok(true);
            }
            std::thread::sleep(std::time::Duration::from_millis(timeout_ms.min(20) as u64));
            return Ok(false);
        }
        if !self.is_multi() {
            return self.caps[0].0.acquire(timeout_ms);
        }
        // Se espera en uno (por turnos) y se sondean los demás sin esperar.
        let n = self.caps.len();
        self.rr = (self.rr + 1) % n;
        let mut any = false;
        for k in 0..n {
            let i = (self.rr + k) % n;
            let (cap, off, _) = &mut self.caps[i];
            if cap.acquire(if k == 0 { timeout_ms } else { 0 })? {
                any = true;
                if let (Some(src), Some(dst)) = (&cap.texture, &self.canvas) {
                    let w = cap.size.0.min(self.canvas_size.0.saturating_sub(off.0 as u32));
                    let h = cap.size.1.min(self.canvas_size.1.saturating_sub(off.1 as u32));
                    let bx = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
                    unsafe { self.ctx.CopySubresourceRegion(dst, 0, off.0 as u32, off.1 as u32, 0, src, 0, Some(&bx)) };
                }
            }
        }
        // Cursor: el del monitor donde está visible, desplazado a su sitio en el lienzo.
        if let Some((i, (cap, off, _))) = self.caps.iter().enumerate().find(|(_, (c, _, _))| c.cursor.visible) {
            let src = (i, cap.cursor.shape_version);
            if self.cursor_src != Some(src) {
                self.multi_cursor.shape = cap.cursor.shape.clone();
                self.multi_cursor.shape_version = self.multi_cursor.shape_version.wrapping_add(1);
                self.cursor_src = Some(src);
            }
            self.multi_cursor.visible = true;
            self.multi_cursor.x = cap.cursor.x + off.0;
            self.multi_cursor.y = cap.cursor.y + off.1;
        } else {
            self.multi_cursor.visible = false;
        }
        Ok(any)
    }

    pub fn texture(&self) -> Option<ID3D11Texture2D> {
        if let Some(w) = &self.window {
            return w.texture.clone();
        }
        if let Some(c) = &self.crop {
            return c.tex.clone();
        }
        if let Some((t, _)) = &self.blank {
            return Some(t.clone());
        }
        if self.is_multi() { self.canvas.clone() } else { self.caps[0].0.texture.clone() }
    }

    pub fn size(&self) -> (u32, u32) {
        if let Some(w) = &self.window {
            return w.size;
        }
        if let Some(c) = &self.crop {
            return c.size;
        }
        if self.blank.is_some() {
            return self.canvas_size;
        }
        if self.is_multi() { self.canvas_size } else { self.caps[0].0.size }
    }

    pub fn cursor(&self) -> &CursorState {
        if let Some(w) = &self.window {
            return &w.cursor;
        }
        if self.crop.is_some() {
            return &self.multi_cursor;
        }
        if self.blank.is_some() {
            return &self.multi_cursor;
        }
        if self.is_multi() { &self.multi_cursor } else { &self.caps[0].0.cursor }
    }

    /// ¿Windows muestra este monitor estirado? (solo un monitor; con varios, nunca).
    pub fn host_stretches(&self) -> bool {
        if self.window.is_some() || self.blank.is_some() || self.crop.is_some() || self.is_multi() {
            return false;
        }
        match display_scaling(&self.caps[0].2) {
            // Centrado o "mantener proporción" → bandas negras; todo lo demás (estirar, o que lo
            // escale el propio monitor, que casi siempre estira) → estirar.
            Some(s) => s != DISPLAYCONFIG_SCALING_CENTERED && s != DISPLAYCONFIG_SCALING_ASPECTRATIOCENTEREDMAX,
            None => false,
        }
    }
}

/// Escalado activo de un monitor según Windows (lo que se elige en el panel de NVIDIA/AMD/Intel).
fn display_scaling(gdi_name: &str) -> Option<DISPLAYCONFIG_SCALING> {
    unsafe {
        let (mut np, mut nm) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm) != ERROR_SUCCESS {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None) != ERROR_SUCCESS {
            return None;
        }
        for p in &paths[..np as usize] {
            let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            src.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            src.header.adapterId = p.sourceInfo.adapterId;
            src.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut src.header) != 0 {
                continue;
            }
            let name = String::from_utf16_lossy(&src.viewGdiDeviceName);
            if name.trim_end_matches('\0').eq_ignore_ascii_case(gdi_name) {
                return Some(p.targetInfo.scaling);
            }
        }
        None
    }
}

/// Monitor donde está la ventana activa, por nombre de Windows (\\.\DISPLAYn).
pub fn foreground_monitor() -> Option<String> {
    let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    monitor_of(hwnd)
}

fn foreground_name(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    monitor_of(hwnd)
}

/// Monitor donde está una ventana.
pub fn monitor_of(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::{
        Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MONITORINFOEXW, MonitorFromWindow},
    };
    unsafe {
        if hwnd.0.is_null() {
            return None;
        }
        let hm = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if hm.0.is_null() {
            return None;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hm, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
            return None;
        }
        Some(String::from_utf16_lossy(&info.szDevice).trim_end_matches('\0').to_string())
    }
}
