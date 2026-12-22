//! Prototipo «nitidez» (opción oculta, investigacion/plan-nitidez.md): cuando el vídeo llega más
//! pequeño que la ventana, se estira en bicúbico y se realzan los bordes con tope (sin pasarse de lo
//! que hay alrededor), en vez del estirado sencillo de la gráfica. Dos pasadas de sombreador.

use super::vproc::VideoProc;
use anyhow::{Context, Result};
use std::collections::HashMap;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709};
use windows::core::s;

const HLSL: &str = r#"
// rect: dónde va la imagen en la ventana; src: trozo de la imagen (0-1); dim: tamaño de la imagen y de
// la ventana; opt.x: fuerza del realce
cbuffer C : register(b0) { float4 rect; float4 src; float4 dim; float4 opt; };
Texture2D t : register(t0);
SamplerState smp : register(s0);
float4 vs(uint i : SV_VertexID) : SV_Position { return float4(float2(i & 1, i >> 1) * float2(4, -4) + float2(-1, 1), 0, 1); }
// bicúbico (a = -0,75) con 9 lecturas bilineales: las dos centrales de cada eje, juntas
float4 pc(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    if (p.x < rect.x || p.y < rect.y || p.x >= rect.z || p.y >= rect.w) return float4(0, 0, 0, 1);
    float2 q = (src.xy + (p - rect.xy) / (rect.zw - rect.xy) * (src.zw - src.xy)) * dim.xy;
    float2 c = floor(q - 0.5) + 0.5, f = q - c;
    float2 w0 = -0.75 * f * (1 - f) * (1 - f);
    float2 w3 = -0.75 * f * f * (1 - f);
    float2 g = 1 - f;
    float2 w1 = 1.25 * f * f * f - 2.25 * f * f + 1;
    float2 w2 = 1.25 * g * g * g - 2.25 * g * g + 1;
    float2 w12 = w1 + w2, o12 = c + w2 / w12;
    float2 lo = 0.5, hi = dim.xy - 0.5;
    float2 a = clamp(c - 1, lo, hi) / dim.xy, b = clamp(o12, lo, hi) / dim.xy, d = clamp(c + 2, lo, hi) / dim.xy;
    float3 r = 0;
    r += (t.SampleLevel(smp, float2(a.x, a.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, a.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, a.y), 0).rgb * w3.x) * w0.y;
    r += (t.SampleLevel(smp, float2(a.x, b.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, b.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, b.y), 0).rgb * w3.x) * w12.y;
    r += (t.SampleLevel(smp, float2(a.x, d.y), 0).rgb * w0.x + t.SampleLevel(smp, float2(b.x, d.y), 0).rgb * w12.x + t.SampleLevel(smp, float2(d.x, d.y), 0).rgb * w3.x) * w3.y;
    return float4(saturate(r), 1);
}
// realce: lo que se aparta del desenfoque (gaussiano de 1,2 puntos), sin salirse de lo que hay alrededor
float4 pr(float4 pos : SV_Position) : SV_Target {
    int2 p = int2(pos.xy);
    float3 c = t.Load(int3(p, 0)).rgb;
    if (pos.x < rect.x || pos.y < rect.y || pos.x >= rect.z || pos.y >= rect.w) return float4(c, 1);
    int2 lo = int2(rect.xy), hi = int2(rect.zw) - 1;
    float3 mn = c, mx = c, m = 0;
    [unroll] for (int j = -1; j <= 1; j++) {
        [unroll] for (int i = -1; i <= 1; i++) {
            float3 v = t.Load(int3(clamp(p + int2(i, j), lo, hi), 0)).rgb;
            mn = min(mn, v); mx = max(mx, v);
            float2 w = float2(i == 0 ? 0.3434 : 0.3283, j == 0 ? 0.3434 : 0.3283);
            m += t.SampleLevel(smp, clamp(pos.xy + float2(i, j) * 1.2607, rect.xy + 0.5, rect.zw - 0.5) / dim.zw, 0).rgb * w.x * w.y;
        }
    }
    float3 o = clamp(c + (c - m) * opt.x, mn - 0.0235, mx + 0.0235);
    return float4(saturate(o), 1);
}
"#;

/// Fuerza del realce según lo que se ha encogido el vídeo (`asked`: el alto pedido al conectar).
pub fn strength(asked: u32, got: u32) -> f32 {
    match asked as f32 / got.max(1) as f32 {
        r if r < 1.1 => 0.0,
        r if r < 1.35 => 0.5,
        _ => 0.8,
    }
}

type Tex = (ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11RenderTargetView);

pub struct Nitidez {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: [ID3D11PixelShader; 2],
    cb: ID3D11Buffer,
    smp: ID3D11SamplerState,
    /// La imagen decodificada en color, a su tamaño, y con qué se convierte.
    small: Option<(Tex, (u32, u32), VideoProc, ID3D11VideoProcessorOutputView)>,
    in_views: HashMap<(usize, u32), ID3D11VideoProcessorInputView>,
    /// La imagen ya estirada, sin realzar.
    big: Option<(Tex, (u32, u32))>,
    timer: super::zonas::GpuTimer,
    slow: u32,
    /// Peor tiempo de gráfica desde el último registro, y cuántas se han pintado.
    worst: f64,
    n: u32,
}

impl Nitidez {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        use super::zonas::{bytes, compile};
        unsafe {
            let mut vs = None;
            device.CreateVertexShader(bytes(&compile(HLSL, s!("vs"), s!("vs_4_0"))?), None, Some(&mut vs))?;
            let mk = |e| -> Result<ID3D11PixelShader> {
                let mut p = None;
                device.CreatePixelShader(bytes(&compile(HLSL, e, s!("ps_4_0"))?), None, Some(&mut p))?;
                p.context("sombreador")
            };
            let ps = [mk(s!("pc"))?, mk(s!("pr"))?];
            let mut cb = None;
            device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 64, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let mut smp = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ..Default::default() },
                Some(&mut smp),
            )?;
            Ok(Self {
                device: device.clone(),
                ctx: ctx.clone(),
                vs: vs.context("sombreador")?,
                ps,
                cb: cb.context("constantes")?,
                smp: smp.context("muestreo")?,
                small: None,
                in_views: HashMap::new(),
                big: None,
                timer: super::zonas::GpuTimer::new(device)?,
                slow: 0,
                worst: 0.0,
                n: 0,
            })
        }
    }

    fn tex(&self, size: (u32, u32)) -> Result<Tex> {
        let t = super::zonas::texture(&self.device, size)?;
        let mut r = None;
        unsafe { self.device.CreateRenderTargetView(&t.tex, None, Some(&mut r))? };
        Ok((t.tex, t.srv, r.context("destino")?))
    }

    /// Las texturas del decodificador han cambiado.
    pub fn forget_views(&mut self) {
        self.in_views.clear();
    }

    /// Pinta en `back` la imagen NV12 `tex` (de tamaño `size`). Err si esta gráfica no llega o no puede.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&mut self, tex: &ID3D11Texture2D, slice: u32, size: (u32, u32), zsrc: RECT, back: &ID3D11Texture2D, win: (u32, u32), rect: RECT, force: f32) -> Result<()> {
        if let Some(ms) = self.timer.read(&self.ctx) {
            self.worst = self.worst.max(ms);
            self.slow = if ms > 6.0 { self.slow + 1 } else { 0 };
            anyhow::ensure!(self.slow < 5, "la gráfica no llega ({ms:.1} ms)");
        }
        self.n += 1;
        if self.n >= 600 {
            tracing::info!("nitidez: {}x{} → {}x{} · realce {force} · peor {:.1} ms de gráfica", size.0, size.1, rect.right - rect.left, rect.bottom - rect.top, self.worst);
            (self.n, self.worst) = (0, 0.0);
        }
        if self.small.as_ref().is_none_or(|s| s.1 != size) {
            let t = self.tex(size)?;
            let vp = VideoProc::new(&self.device, &self.ctx, size, size, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?;
            let ov = vp.output_view(&t.0, 0)?;
            self.in_views.clear();
            self.small = Some((t, size, vp, ov));
        }
        if self.big.as_ref().is_none_or(|b| b.1 != win) {
            self.big = Some((self.tex(win)?, win));
        }
        let (small, _, vp, ov) = self.small.as_ref().unwrap();
        let key = (windows::core::Interface::as_raw(tex) as usize, slice);
        if !self.in_views.contains_key(&key) {
            if self.in_views.len() > 64 {
                self.in_views.clear();
            }
            self.in_views.insert(key, vp.input_view(tex, slice)?);
        }
        let full = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        let timed = !self.timer.pending;
        if timed {
            self.timer.start(&self.ctx);
        }
        vp.blt(&self.in_views[&key], ov, full, full)?;
        let mut rtv = None;
        unsafe { self.device.CreateRenderTargetView(back, None, Some(&mut rtv))? };
        let rtv = rtv.context("vista del back buffer")?;
        let (sw, sh) = (size.0 as f32, size.1 as f32);
        let cb: [f32; 16] = [
            rect.left as f32, rect.top as f32, rect.right as f32, rect.bottom as f32,
            zsrc.left as f32 / sw, zsrc.top as f32 / sh, zsrc.right as f32 / sw, zsrc.bottom as f32 / sh,
            sw, sh, win.0 as f32, win.1 as f32,
            force, 0.0, 0.0, 0.0,
        ];
        let big = &self.big.as_ref().unwrap().0;
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.cb, 0, None, cb.as_ptr() as *const _, 0, 0);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.smp.clone())]));
            c.OMSetBlendState(None, None, 0xffff_ffff);
            use super::zonas::pass;
            if force > 0.0 {
                pass(c, &self.ps[0], &big.2, win, [Some(&small.1), None, None, None]);
                pass(c, &self.ps[1], &rtv, win, [Some(&big.1), None, None, None]);
            } else {
                pass(c, &self.ps[0], &rtv, win, [Some(&small.1), None, None, None]);
            }
        }
        if timed {
            self.timer.stop(&self.ctx);
        }
        Ok(())
    }
}
