//! La parte de la gráfica de las losetas (losetas.rs): en el PC2, medir qué zonas llevan rato quietas y
//! leer sus puntos; en el PC1, ponerlas encima del vídeo.

use super::vproc::VideoProc;
use super::zonas::{Tex, bytes, compile, pass, texture};
use crate::losetas::{BATCH, CELL, Sender, Update, grid};
use anyhow::{Context, Result};
use std::collections::HashMap;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::{Interface, s};

const HLSL: &str = r#"
cbuffer C : register(b0) { float4 rect; float4 dim; };
Texture2D a : register(t0);
Texture2D b : register(t1);
SamplerState smp : register(s0);
float4 vs(uint i : SV_VertexID) : SV_Position { return float4(float2(i & 1, i >> 1) * float2(4, -4) + float2(-1, 1), 0, 1); }
// medir (un punto por zona): r = lo que más ha cambiado respecto a lo que se dio por quieto; g = bordes
float4 pm(float4 pos : SV_Position) : SV_Target {
    int2 o = int2(pos.xy) * 32;
    float m = 0, e = 0;
    [loop] for (int y = 0; y < 32; y++) {
        float3 l = a.Load(int3(o + int2(0, y), 0)).rgb;
        [loop] for (int x = 0; x < 32; x++) {
            float3 c = a.Load(int3(o + int2(x, y), 0)).rgb, d = abs(c - b.Load(int3(o + int2(x, y), 0)).rgb), h = abs(c - l);
            m = max(m, max(d.r, max(d.g, d.b)));
            e += h.g;
            l = c;
        }
    }
    return float4(m, saturate(e / 256), 0, 1);
}
// apuntar lo de ahora en las zonas que han cambiado (b = lo medido)
float4 pu(float4 pos : SV_Position) : SV_Target {
    if (b.Load(int3(int2(pos.xy) / 32, 0)).r < 0.022) discard;
    return a.Load(int3(pos.xy, 0));
}
// poner las losetas (a = losetas, b = cuáles): bicúbico sin salirse de cada una
float4 pp(float4 pos : SV_Position) : SV_Target {
    if (pos.x < rect.x || pos.y < rect.y || pos.x >= rect.z || pos.y >= rect.w) discard;
    float2 q = (pos.xy - rect.xy) / (rect.zw - rect.xy) * dim.xy;
    int2 k = int2(q) / 32;
    if (b.Load(int3(k, 0)).r < 0.5) discard;
    float2 lo = k * 32 + 0.5, hi = lo + 31;
    float2 c = floor(q - 0.5) + 0.5, f = q - c, g = 1 - f;
    float2 w0 = -0.75 * f * g * g, w3 = -0.75 * f * f * g, w2 = 1.25 * g * g * g - 2.25 * g * g + 1, w12 = 1 - w0 - w3;
    float2 p0 = clamp(c - 1, lo, hi) / dim.zw, p1 = clamp(c + w2 / w12, lo, hi) / dim.zw, p3 = clamp(c + 2, lo, hi) / dim.zw;
    float4 w = float4(w12.x * w0.y, w0.x * w12.y, w3.x * w12.y, w12.x * w3.y);
    float m = w12.x * w12.y;
    float3 r = a.SampleLevel(smp, p1, 0).rgb * m
        + a.SampleLevel(smp, float2(p1.x, p0.y), 0).rgb * w.x + a.SampleLevel(smp, float2(p0.x, p1.y), 0).rgb * w.y
        + a.SampleLevel(smp, float2(p3.x, p1.y), 0).rgb * w.z + a.SampleLevel(smp, float2(p1.x, p3.y), 0).rgb * w.w;
    return float4(saturate(r / (m + dot(w, 1))), 1);
}
"#;

fn rtv(device: &ID3D11Device, t: &ID3D11Texture2D) -> Result<ID3D11RenderTargetView> {
    let mut r = None;
    unsafe { device.CreateRenderTargetView(t, None, Some(&mut r))? };
    r.context("destino")
}

fn shaders(device: &ID3D11Device, names: &[windows::core::PCSTR]) -> Result<(ID3D11VertexShader, Vec<ID3D11PixelShader>)> {
    unsafe {
        let mut vs = None;
        device.CreateVertexShader(bytes(&compile(HLSL, s!("vs"), s!("vs_4_0"))?), None, Some(&mut vs))?;
        let ps = names
            .iter()
            .map(|e| {
                let mut p = None;
                device.CreatePixelShader(bytes(&compile(HLSL, *e, s!("ps_4_0"))?), None, Some(&mut p))?;
                p.context("sombreador")
            })
            .collect::<Result<_>>()?;
        Ok((vs.context("sombreador")?, ps))
    }
}

fn ready(c: &ID3D11DeviceContext, vs: &ID3D11VertexShader) {
    unsafe {
        c.IASetInputLayout(None);
        c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        c.VSSetShader(vs, None);
        c.OMSetBlendState(None, None, 0xffff_ffff);
    }
}

fn staging(device: &ID3D11Device, size: (u32, u32)) -> Result<ID3D11Texture2D> {
    let d = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { device.CreateTexture2D(&d, None, Some(&mut t))? };
    t.context("textura de lectura")
}

/// Lee una textura de lectura: `f(datos, bytes por fila)`.
fn mapped<R>(c: &ID3D11DeviceContext, t: &ID3D11Texture2D, h: u32, f: impl FnOnce(&[u8], usize) -> R) -> Result<R> {
    unsafe {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        c.Map(t, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let r = f(std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * h as usize), m.RowPitch as usize);
        c.Unmap(t, 0);
        Ok(r)
    }
}

type Out = (Tex, ID3D11RenderTargetView);

/// PC2: mide cada captura y saca las losetas.
pub struct Watch {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    pub size: (u32, u32),
    grid: (u32, u32),
    vs: ID3D11VertexShader,
    ps: Vec<ID3D11PixelShader>,
    now: (Tex, ID3D11VideoProcessorOutputView),
    vp: VideoProc,
    in_views: HashMap<usize, ID3D11VideoProcessorInputView>,
    keep: Out,
    marks: Out,
    marks_cpu: ID3D11Texture2D,
    strip: ID3D11Texture2D,
    asked: Vec<u16>,
    place: (RECT, (u32, u32), (u32, u32)),
    pub tx: Sender,
    /// Tiempo de CPU (µs) e imágenes, para el registro.
    pub us: u64,
    pub n: u64,
}

impl Watch {
    /// `size`: tamaño al que se hacen (el que pidió el PC1, sin encoger); `cap`: el de la captura.
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, size: (u32, u32), cap: (u32, u32)) -> Result<Self> {
        let g = grid(size);
        let full = (g.0 * CELL, g.1 * CELL);
        let (vs, ps) = shaders(device, &[s!("pm"), s!("pu")])?;
        let out = |z| -> Result<Out> {
            let t = texture(device, z)?;
            let r = rtv(device, &t.tex)?;
            Ok((t, r))
        };
        let vp = VideoProc::new(device, ctx, cap, full, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
        let now = texture(device, full)?;
        let ov = vp.output_view(&now.tex, 0)?;
        let keep = out(full)?;
        unsafe { ctx.ClearRenderTargetView(&keep.1, &[0.0; 4]) };
        Ok(Self {
            device: device.clone(),
            ctx: ctx.clone(),
            size,
            grid: g,
            vs,
            ps,
            now: (now, ov),
            vp,
            in_views: HashMap::new(),
            keep,
            marks: out(g)?,
            marks_cpu: staging(device, g)?,
            strip: staging(device, (CELL * BATCH as u32, CELL))?,
            asked: Vec::new(),
            place: Default::default(),
            tx: Sender::new(size, (super::now_us() / 500_000) as u8),
            us: 0,
            n: 0,
        })
    }

    /// Mandar a la gráfica el trabajo de esta captura (`picture`, dentro del vídeo de tamaño `out`).
    pub fn submit(&mut self, src: &ID3D11Texture2D, cap: (u32, u32), picture: RECT, out: (u32, u32)) -> Result<()> {
        if self.vp.in_size != cap {
            let full = (self.grid.0 * CELL, self.grid.1 * CELL);
            self.vp = VideoProc::new(&self.device, &self.ctx, cap, full, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
            self.now.1 = self.vp.output_view(&self.now.0.tex, 0)?;
            self.in_views.clear();
        }
        if self.place != (picture, out, cap) {
            self.place = (picture, out, cap);
            self.tx.shifted();
        }
        let k = src.as_raw() as usize;
        if !self.in_views.contains_key(&k) {
            if self.in_views.len() > 16 {
                self.in_views.clear();
            }
            self.in_views.insert(k, self.vp.input_view(src, 0)?);
        }
        let sx = |x: i32| (x as f64 * self.size.0 as f64 / out.0.max(1) as f64).round() as i32;
        let sy = |y: i32| (y as f64 * self.size.1 as f64 / out.1.max(1) as f64).round() as i32;
        let dst = RECT { left: sx(picture.left), top: sy(picture.top), right: sx(picture.right), bottom: sy(picture.bottom) };
        self.vp.blt(&self.in_views[&k], &self.now.1, RECT { left: 0, top: 0, right: cap.0 as i32, bottom: cap.1 as i32 }, dst)?;
        let c = &self.ctx;
        ready(c, &self.vs);
        let full = (self.grid.0 * CELL, self.grid.1 * CELL);
        pass(c, &self.ps[0], &self.marks.1, self.grid, [Some(&self.now.0.srv), Some(&self.keep.0.srv), None, None]);
        pass(c, &self.ps[1], &self.keep.1, full, [Some(&self.now.0.srv), Some(&self.marks.0.srv), None, None]);
        unsafe {
            c.CopyResource(&self.marks_cpu, &self.marks.0.tex);
            c.Flush();
        }
        Ok(())
    }

    /// Después de codificar (la gráfica ya ha terminado): leer lo medido y sacar los paquetes.
    pub fn collect(&mut self, now: u64, kbps: u32) -> Result<Vec<(u8, Vec<u8>)>> {
        let t0 = super::now_us();
        let (gw, gh) = (self.grid.0 as usize, self.grid.1);
        let cells: Vec<(bool, u8)> = mapped(&self.ctx, &self.marks_cpu, gh, |d, pitch| {
            // (BGRA: r = cambio, g = bordes)
            d.chunks(pitch).flat_map(|r| r[..gw * 4].chunks_exact(4).map(|p| (p[2] > 5, p[1]))).collect()
        })?;
        self.tx.on_grid(cells.into_iter());
        if !self.asked.is_empty() {
            let asked = std::mem::take(&mut self.asked);
            let got: Vec<(u16, Vec<u8>)> = mapped(&self.ctx, &self.strip, CELL, |d, pitch| {
                let w = CELL as usize * 4;
                asked.iter().enumerate().map(|(i, &c)| (c, d.chunks(pitch).flat_map(|r| r[i * w..(i + 1) * w].chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]])).collect())).collect()
            })?;
            self.tx.on_pixels(&got);
        }
        self.asked = self.tx.pick(now, kbps);
        for (i, &c) in self.asked.iter().enumerate() {
            let (x, y) = (c as u32 % self.grid.0 * CELL, c as u32 / self.grid.0 * CELL);
            unsafe { self.ctx.CopySubresourceRegion(&self.strip, 0, i as u32 * CELL, 0, 0, &self.keep.0.tex, 0, Some(&D3D11_BOX { left: x, top: y, front: 0, right: x + CELL, bottom: y + CELL, back: 1 })) };
        }
        let p = self.tx.packets(now);
        self.us += (super::now_us() - t0).max(0) as u64;
        self.n += 1;
        Ok(p)
    }
}

/// PC1: las losetas encima del vídeo.
pub struct Show {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: Vec<ID3D11PixelShader>,
    cb: ID3D11Buffer,
    smp: ID3D11SamplerState,
    size: (u32, u32),
    sheet: Option<Tex>,
    mask: Option<Tex>,
    pub shown: usize,
}

impl Show {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        let (vs, ps) = shaders(device, &[s!("pp")])?;
        let (mut cb, mut smp) = (None, None);
        unsafe {
            device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() },
                Some(&mut smp),
            )?;
        }
        Ok(Self { device: device.clone(), ctx: ctx.clone(), vs, ps, cb: cb.context("constantes")?, smp: smp.context("muestreo")?, size: (0, 0), sheet: None, mask: None, shown: 0 })
    }

    pub fn update(&mut self, u: &Update) -> Result<()> {
        let g = grid(u.size);
        if u.mask.len() != (g.0 * g.1) as usize || u.mask.is_empty() {
            return Ok(());
        }
        if self.size != u.size || self.sheet.is_none() {
            self.sheet = Some(texture(&self.device, (g.0 * CELL, g.1 * CELL))?);
            self.mask = Some(texture(&self.device, g)?);
            self.size = u.size;
        }
        let (sheet, mask) = (self.sheet.as_ref().unwrap(), self.mask.as_ref().unwrap());
        for (c, px) in &u.tiles {
            let (x, y) = (*c as u32 % g.0 * CELL, *c as u32 / g.0 * CELL);
            let b = D3D11_BOX { left: x, top: y, front: 0, right: x + CELL, bottom: y + CELL, back: 1 };
            unsafe { self.ctx.UpdateSubresource(&sheet.tex, 0, Some(&b), px.as_ptr() as *const _, CELL * 4, 0) };
        }
        let m: Vec<u8> = u.mask.iter().flat_map(|&v| [v as u8 * 255; 4]).collect();
        unsafe { self.ctx.UpdateSubresource(&mask.tex, 0, None, m.as_ptr() as *const _, g.0 * 4, 0) };
        self.shown = u.mask.iter().filter(|m| **m).count();
        Ok(())
    }

    /// Encima de `back` (la ventana, `win`), con la imagen en `rect`.
    pub fn paint(&self, back: &ID3D11Texture2D, win: (u32, u32), rect: RECT) -> Result<()> {
        let (Some(sheet), Some(mask), true) = (&self.sheet, &self.mask, self.shown > 0) else { return Ok(()) };
        let g = grid(self.size);
        let cb = [rect.left as f32, rect.top as f32, rect.right as f32, rect.bottom as f32, self.size.0 as f32, self.size.1 as f32, (g.0 * CELL) as f32, (g.1 * CELL) as f32];
        let r = rtv(&self.device, back)?;
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.cb, 0, None, cb.as_ptr() as *const _, 0, 0);
            ready(c, &self.vs);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            pass(c, &self.ps[0], &r, win, [Some(&sheet.srv), Some(&mask.srv), None, None]);
        }
        Ok(())
    }
}
