//! Reconstrucción por zonas (prototipo «Esqueleto y Detalle», F3): cuando el detalle no llega y se
//! pinta el esqueleto, lo que está quieto conserva la última imagen buena (interfaz, fondo, texto)
//! y solo lo que se mueve sale del esqueleto ampliado. «Quieto» = el esqueleto de ahora y el de la
//! captura de la última imagen buena coinciden ahí.
//!
//! Los esqueletos se guardan a su tamaño (480×270, BGRA) en un anillo por captura; la última
//! imagen buena, a tamaño de ventana (copia del back buffer). Un sombreador compone las tres.
//!
//! Lo que se mueve, además, se intenta «arrastrar»: una primera pasada busca, a tamaño de esqueleto,
//! de dónde viene cada zona que se mueve (búsqueda de bloques entre el esqueleto de ahora y el de la
//! imagen buena, ±6 puntos del esqueleto = ±24 px en 1080p) y la segunda pinta la imagen buena
//! desplazada ahí. Si no hay un parecido claro (algo nuevo que aparece), queda el esqueleto.
//! `PUENTE_ESQUELETO_FLUJO=0` lo desactiva.

use super::vproc::VideoProc;
use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, Fxc::D3DCompile, ID3DBlob},
            Direct3D11::*,
            Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC},
        },
    },
    core::{PCSTR, s},
};

const HLSL: &str = r#"
cbuffer C : register(b0) {
    float4 rect;   // zona del vídeo en la ventana (px): x0, y0, x1, y1
    float4 zsrc;   // parte del esqueleto que se ve (zoom), en 0..1: x0, y0, x1, y1
    float4 texel;  // 1/ancho, 1/alto del esqueleto, umbrales
    float4 win;    // ancho, alto de la ventana, ancho, alto del esqueleto
    float4 opt;    // x: arrastrar (1) o no (0); y: cuánto se arrastra (1 = hasta ahora); z: adivinando (1)
};
Texture2D det : register(t0);   // última imagen buena, tamaño ventana
Texture2D now : register(t1);   // esqueleto de ahora
Texture2D refs : register(t2);  // esqueleto de la captura de la imagen buena
Texture2D flow : register(t3);  // desplazamiento (en puntos del esqueleto) y confianza
SamplerState smp : register(s0);
struct V { float4 pos : SV_Position; };
V vs(uint id : SV_VertexID) {
    float2 t = float2(id & 1, id >> 1);
    V o;
    o.pos = float4(t.x * 2 - 1, 1 - t.y * 2, 0, 1);
    return o;
}
float luma(float3 c) { return dot(c, float3(0.299, 0.587, 0.114)); }
float ln(int2 q) { return luma(now.Load(int3(clamp(q, int2(0, 0), int2(win.zw) - 1), 0)).rgb); }
float lr(int2 q) { return luma(refs.Load(int3(clamp(q, int2(0, 0), int2(win.zw) - 1), 0)).rgb); }
// Pasada 1, a tamaño de esqueleto: para cada punto, el desplazamiento o tal que now(p) ≈ refs(p + o)
// (bloque de 3×3 muestras separadas 2 puntos). Salida: o.x, o.y, confianza (0..1).
float4 pf(V i) : SV_Target {
    int2 p = int2(i.pos.xy);
    float a[9];
    [unroll] for (int k = 0; k < 9; k++) a[k] = ln(p + int2(k % 3 - 1, k / 3 - 1) * 2);
    float s0 = 0;
    [unroll] for (int k2 = 0; k2 < 9; k2++) s0 += abs(a[k2] - lr(p + int2(k2 % 3 - 1, k2 / 3 - 1) * 2));
    if (s0 < 9 * 0.02) return float4(0, 0, 1, 1); // quieto
    float best = s0;
    int2 bo = int2(0, 0);
    [loop] for (int oy = -6; oy <= 6; oy++) {
        [loop] for (int ox = -6; ox <= 6; ox++) {
            int2 o = int2(ox, oy);
            // (a igualdad, el desplazamiento más corto)
            float sd = 0.002 * (abs(ox) + abs(oy));
            [unroll] for (int k3 = 0; k3 < 9; k3++) sd += abs(a[k3] - lr(p + o + int2(k3 % 3 - 1, k3 / 3 - 1) * 2));
            if (sd < best) { best = sd; bo = o; }
        }
    }
    // confianza: el bloque encontrado se parece de verdad (y bastante más que sin moverlo)
    float ok = (1 - smoothstep(0.025, 0.06, best / 9)) * step(best, s0 * 0.7);
    return float4(bo, ok, 1);
}
float4 ps(V i) : SV_Target {
    float2 p = i.pos.xy;
    float4 d = det.Load(int3(p, 0));
    if (p.x < rect.x || p.y < rect.y || p.x >= rect.z || p.y >= rect.w) return d;
    float2 f = (p - rect.xy) / (rect.zw - rect.xy);
    float2 uv = zsrc.xy + f * (zsrc.zw - zsrc.xy);
    float3 n = now.Sample(smp, uv).rgb;
    // movimiento: diferencia entre esqueletos en un entorno de 5 puntos (el de ahora y el de la
    // imagen buena), para que una zona que se mueve se vea entera y no a trozos
    float m = 0;
    [unroll] for (int k = 0; k < 5; k++) {
        float2 o = k == 0 ? float2(0, 0) : (k == 1 ? float2(2, 0) : (k == 2 ? float2(-2, 0) : (k == 3 ? float2(0, 2) : float2(0, -2))));
        float2 u = uv + o * texel.xy;
        m = max(m, abs(luma(now.Sample(smp, u).rgb) - luma(refs.Sample(smp, u).rgb)));
    }
    float a = smoothstep(texel.z, texel.w, m);
    // quieto: la imagen buena (con el cambio de luz suave que diga el esqueleto); se mueve: el esqueleto
    float3 r = refs.Sample(smp, uv).rgb;
    // (adivinando: la imagen buena ES la de ahora; el esqueleto no dice nada nuevo)
    float3 still = opt.z > 0.5 ? d.rgb : saturate(d.rgb + (n - r) * 0.5);
    float3 moving = opt.z > 0.5 ? d.rgb : n;
    if (opt.x > 0.5 && a > 0) {
        // la imagen buena, desde donde estaba esta zona (con la corrección suave del esqueleto)
        float4 fl = flow.Load(int3(clamp(int2(uv * win.zw), int2(0, 0), int2(win.zw) - 1), 0));
        float2 uv2 = uv + fl.xy * opt.y * texel.xy;
        float2 p2 = rect.xy + (uv2 - zsrc.xy) / (zsrc.zw - zsrc.xy) * (rect.zw - rect.xy);
        float inside = (p2.x >= rect.x && p2.y >= rect.y && p2.x < rect.z && p2.y < rect.w) ? 1 : 0;
        float3 dw = det.Sample(smp, p2 / win.xy).rgb;
        float3 rw = refs.Sample(smp, uv2).rgb;
        // (corrección de luz acotada: en los bordes, el esqueleto borroso daría una línea oscura)
        float3 w = opt.z > 0.5 ? dw : saturate(dw + clamp(n - rw, -0.08, 0.08) * 0.5);
        moving = lerp(opt.z > 0.5 ? d.rgb : n, w, fl.z * inside);
    }
    return float4(lerp(still, moving, a), 1);
}
"#;

const RING: usize = 6;

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut blob = None;
    let mut err = None;
    let r = unsafe { D3DCompile(HLSL.as_ptr() as *const _, HLSL.len(), None, None, None, entry, target, 0, 0, &mut blob, Some(&mut err)) };
    if let Err(e) = r {
        let msg = err
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).into_owned() })
            .unwrap_or_default();
        anyhow::bail!("D3DCompile: {e} {msg}");
    }
    blob.context("sombreador vacío")
}

fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

struct Tex {
    tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
}

fn texture(device: &ID3D11Device, size: (u32, u32)) -> Result<Tex> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    unsafe {
        let mut t = None;
        device.CreateTexture2D(&desc, None, Some(&mut t))?;
        let tex = t.context("textura")?;
        let mut v = None;
        device.CreateShaderResourceView(&tex, None, Some(&mut v))?;
        Ok(Tex { tex, srv: v.context("vista")? })
    }
}

fn flow_texture(device: &ID3D11Device, size: (u32, u32)) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11RenderTargetView)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    unsafe {
        let mut t = None;
        device.CreateTexture2D(&desc, None, Some(&mut t))?;
        let tex = t.context("textura del flujo")?;
        let mut v = None;
        device.CreateShaderResourceView(&tex, None, Some(&mut v))?;
        let mut r = None;
        device.CreateRenderTargetView(&tex, None, Some(&mut r))?;
        Ok((tex, v.context("vista")?, r.context("destino")?))
    }
}

pub struct Zonas {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    pf: ID3D11PixelShader,
    cb: ID3D11Buffer,
    /// Desplazamientos (pasada 1), a tamaño de esqueleto.
    flow: Option<(ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11RenderTargetView)>,
    use_flow: bool,
    sampler: ID3D11SamplerState,
    /// Esqueletos a su tamaño, por captura (anillo) y su conversor NV12 → BGRA.
    ring: Vec<(u64, Tex, ID3D11VideoProcessorOutputView)>,
    ring_next: usize,
    skel_size: (u32, u32),
    vproc: Option<VideoProc>,
    /// Esqueleto de la captura de la última imagen buena (copia: el anillo se reutiliza).
    reference: Option<Tex>,
    ref_ok: bool,
    /// Última imagen buena (copia del back buffer) y su tamaño.
    det: Option<(Tex, (u32, u32))>,
    det_ok: bool,
    det_cap: u64,
    /// Imágenes pintadas con zonas (para el registro).
    pub painted: u64,
}

impl Zonas {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        let vsb = compile(s!("vs"), s!("vs_4_0"))?;
        let psb = compile(s!("ps"), s!("ps_4_0"))?;
        let pfb = compile(s!("pf"), s!("ps_4_0"))?;
        unsafe {
            let mut vs = None;
            device.CreateVertexShader(bytes(&vsb), None, Some(&mut vs))?;
            let mut ps = None;
            device.CreatePixelShader(bytes(&psb), None, Some(&mut ps))?;
            let mut pf = None;
            device.CreatePixelShader(bytes(&pfb), None, Some(&mut pf))?;
            let mut cb = None;
            device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 80, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut cb))?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            Ok(Self {
                device: device.clone(),
                ctx: ctx.clone(),
                vs: vs.context("vs")?,
                ps: ps.context("ps")?,
                pf: pf.context("pf")?,
                flow: None,
                use_flow: std::env::var("PUENTE_ESQUELETO_FLUJO").map_or(true, |v| v != "0"),
                cb: cb.context("cb")?,
                sampler: sampler.context("sampler")?,
                ring: Vec::new(),
                ring_next: 0,
                skel_size: (0, 0),
                vproc: None,
                reference: None,
                ref_ok: false,
                det: None,
                det_ok: false,
                det_cap: 0,
                painted: 0,
            })
        }
    }

    /// Guarda un esqueleto recién decodificado (NV12 de la gráfica) con su captura.
    pub fn stash(&mut self, input_tex: &ID3D11Texture2D, slice: u32, size: (u32, u32), capture_us: u64) -> Result<()> {
        if self.skel_size != size || self.vproc.is_none() {
            self.vproc = Some(VideoProc::new(&self.device, &self.ctx, size, size, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709)?);
            self.ring.clear();
            self.flow = None;
            self.reference = None;
            self.ref_ok = false;
            self.skel_size = size;
        }
        let vp = self.vproc.as_ref().unwrap();
        if self.ring.len() < RING {
            let t = texture(&self.device, size)?;
            let ov = vp.output_view(&t.tex, 0)?;
            self.ring.push((0, t, ov));
        }
        let i = self.ring_next % self.ring.len();
        self.ring_next = i + 1;
        let input = vp.input_view(input_tex, slice)?;
        let full = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
        vp.blt(&input, &self.ring[i].2, full, full)?;
        self.ring[i].0 = capture_us;
        Ok(())
    }

    fn find(&self, capture_us: u64) -> Option<usize> {
        self.ring.iter().position(|r| r.0 == capture_us && capture_us != 0)
    }

    /// Se acaba de pintar una imagen buena (detalle) de la captura `capture_us` en `back`.
    pub fn on_detail(&mut self, back: &ID3D11Texture2D, win: (u32, u32), capture_us: u64) -> Result<()> {
        if self.det.as_ref().is_none_or(|d| d.1 != win) {
            self.det = Some((texture(&self.device, win)?, win));
        }
        unsafe { self.ctx.CopyResource(&self.det.as_ref().unwrap().0.tex, back) };
        self.det_ok = true;
        self.det_cap = capture_us;
        // su esqueleto, para saber luego qué se ha movido desde entonces
        self.ref_ok = false;
        if let Some(i) = self.find(capture_us) {
            if self.reference.is_none() {
                self.reference = Some(texture(&self.device, self.skel_size)?);
            }
            unsafe { self.ctx.CopyResource(&self.reference.as_ref().unwrap().tex, &self.ring[i].1.tex) };
            self.ref_ok = true;
        }
        Ok(())
    }

    /// La última imagen buena (para las fotos de comparación).
    pub fn det_texture(&self) -> Option<ID3D11Texture2D> {
        self.det.as_ref().filter(|_| self.det_ok).map(|d| d.0.tex.clone())
    }

    /// Captura de la última imagen buena.
    pub fn det_cap(&self) -> u64 {
        self.det_cap
    }

    /// Olvida la imagen buena (cambio de tamaño, de vídeo…).
    pub fn reset(&mut self) {
        self.det_ok = false;
        self.ref_ok = false;
    }

    /// Pinta en `rtv` (back buffer) el esqueleto de `capture_us` por zonas. `false` si no se puede
    /// (falta la imagen buena o algún esqueleto): entonces se pinta el esqueleto tal cual.
    pub fn paint(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, capture_us: u64) -> Result<bool> {
        let Some(i) = self.find(capture_us) else { return Ok(false) };
        let Some(reference) = self.reference.as_ref().map(|r| r.srv.clone()) else { return Ok(false) };
        if !self.det_ok || !self.ref_ok || self.det.as_ref().is_none_or(|d| d.1 != win) {
            return Ok(false);
        }
        self.draw(rtv, win, rect, zsrc, i, reference, 1.0, false)?;
        self.painted += 1;
        Ok(true)
    }

    /// No llega nada (ni detalle ni esqueleto): adivina la imagen siguiente moviendo la última
    /// imagen buena (la de `det_cap`) lo que se movía entre su esqueleto y el anterior, `k` veces
    /// (k = cuántos intervalos de imagen han pasado). `false` si no se puede.
    pub fn paint_guess(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, k: f32) -> Result<bool> {
        if !self.det_ok || self.det.as_ref().is_none_or(|d| d.1 != win) || !self.use_flow {
            return Ok(false);
        }
        let Some(i) = self.find(self.det_cap) else { return Ok(false) };
        let Some(j) = self.ring.iter().enumerate().filter(|(_, r)| r.0 < self.det_cap && r.0 != 0).max_by_key(|(_, r)| r.0).map(|(j, _)| j) else {
            return Ok(false);
        };
        let prev = self.ring[j].1.srv.clone();
        self.draw(rtv, win, rect, zsrc, i, prev, k, true)?;
        Ok(true)
    }

    /// Las dos pasadas: `now_i` = esqueleto de ahora (del anillo), `refs` = el de la imagen buena.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, i: usize, reference: ID3D11ShaderResourceView, factor: f32, guess: bool) -> Result<()> {
        let (sw, sh) = (self.skel_size.0 as f32, self.skel_size.1 as f32);
        if self.use_flow && self.flow.is_none() {
            self.flow = Some(flow_texture(&self.device, self.skel_size)?);
        }
        let cb: [f32; 20] = [
            rect.left as f32,
            rect.top as f32,
            rect.right as f32,
            rect.bottom as f32,
            zsrc.left as f32 / sw,
            zsrc.top as f32 / sh,
            zsrc.right as f32 / sw,
            zsrc.bottom as f32 / sh,
            1.0 / sw,
            1.0 / sh,
            0.025, // por debajo: quieto
            0.07,  // por encima: se mueve
            win.0 as f32,
            win.1 as f32,
            sw,
            sh,
            self.use_flow as u8 as f32,
            factor,
            guess as u8 as f32,
            0.0,
        ];
        let det = self.det.as_ref().unwrap();
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.cb, 0, None, cb.as_ptr() as *const _, 0, 0);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.OMSetBlendState(None, None, 0xffff_ffff);
            // pasada 1: de dónde viene cada zona que se mueve
            if let Some(f) = &self.flow {
                c.OMSetRenderTargets(Some(&[Some(f.2.clone())]), None);
                c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: sw, Height: sh, MinDepth: 0.0, MaxDepth: 1.0 }]));
                c.PSSetShader(&self.pf, None);
                c.PSSetShaderResources(0, Some(&[None, Some(self.ring[i].1.srv.clone()), Some(reference.clone()), None]));
                c.Draw(4, 0);
                c.PSSetShaderResources(0, Some(&[None, None, None, None]));
            }
            c.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: win.0 as f32, Height: win.1 as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.PSSetShader(&self.ps, None);
            let fsrv = self.flow.as_ref().map(|f| f.1.clone());
            c.PSSetShaderResources(0, Some(&[Some(det.0.srv.clone()), Some(self.ring[i].1.srv.clone()), Some(reference), fsrv]));
            c.Draw(4, 0);
            c.PSSetShaderResources(0, Some(&[None, None, None, None]));
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}
