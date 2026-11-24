//! Dibuja el cursor del host encima del frame capturado (en la GPU, con un quad y mezcla alfa).
//! Desktop Duplication entrega la imagen SIN cursor; sin esto no se vería en los menús de los juegos.

use super::capture::CursorState;
use anyhow::{Context, Result};
use windows::{
    Win32::Graphics::{
        Direct3D::{Fxc::D3DCompile, ID3DBlob, D3D11_SRV_DIMENSION_TEXTURE2D, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP},
        Direct3D11::*,
        Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    },
    core::{PCSTR, s},
};

const HLSL: &str = r#"
cbuffer C : register(b0) { float4 rect; };   // x0, y0, x1, y1 en coordenadas NDC
Texture2D tex : register(t0);
SamplerState smp : register(s0);
struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
V vs(uint id : SV_VertexID) {
    float2 t = float2(id & 1, id >> 1);
    V o;
    o.pos = float4(lerp(rect.x, rect.z, t.x), lerp(rect.y, rect.w, t.y), 0, 1);
    o.uv = t;
    return o;
}
float4 ps(V i) : SV_Target { return tex.Sample(smp, i.uv); }
"#;

pub struct CursorPainter {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cb: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    shape: Option<(u64, ID3D11ShaderResourceView, (u32, u32))>,
    /// Copia de la captura con el cursor encima (la captura limpia no se toca: si el cursor se
    /// mueve sin que cambie la pantalla, se vuelve a componer desde ella).
    pub composite: Option<ID3D11Texture2D>,
    rtv: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut blob = None;
    let mut err = None;
    let r = unsafe {
        D3DCompile(HLSL.as_ptr() as *const _, HLSL.len(), None, None, None, entry, target, 0, 0, &mut blob, Some(&mut err))
    };
    if let Err(e) = r {
        let msg = err
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).into_owned() })
            .unwrap_or_default();
        anyhow::bail!("D3DCompile: {e} {msg}");
    }
    blob.context("shader vacío")
}

fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

impl CursorPainter {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        let vsb = compile(s!("vs"), s!("vs_4_0"))?;
        let psb = compile(s!("ps"), s!("ps_4_0"))?;
        unsafe {
            let mut vs = None;
            device.CreateVertexShader(bytes(&vsb), None, Some(&mut vs))?;
            let mut ps = None;
            device.CreatePixelShader(bytes(&psb), None, Some(&mut ps))?;
            let mut cb = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: 16,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut cb),
            )?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut bd = D3D11_BLEND_DESC::default();
            bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_SRC_ALPHA,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_ZERO,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            device.CreateBlendState(&bd, Some(&mut blend))?;
            Ok(Self {
                device: device.clone(),
                ctx: ctx.clone(),
                vs: vs.context("vs")?,
                ps: ps.context("ps")?,
                cb: cb.context("cb")?,
                sampler: sampler.context("sampler")?,
                blend: blend.context("blend")?,
                shape: None,
                composite: None,
                rtv: None,
                size: (0, 0),
            })
        }
    }

    fn ensure_composite(&mut self, size: (u32, u32)) -> Result<()> {
        if self.composite.is_some() && self.size == size {
            return Ok(());
        }
        let desc = D3D11_TEXTURE2D_DESC {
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
        unsafe {
            let mut tex = None;
            self.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.context("textura compuesta")?;
            let mut rtv = None;
            self.device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            self.rtv = rtv;
            self.composite = Some(tex);
        }
        self.size = size;
        Ok(())
    }

    fn ensure_shape(&mut self, cur: &CursorState) -> Result<bool> {
        let Some(shape) = &cur.shape else { return Ok(false) };
        if self.shape.as_ref().is_some_and(|(v, ..)| *v == cur.shape_version) {
            return Ok(true);
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: shape.width,
            Height: shape.height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let init = D3D11_SUBRESOURCE_DATA {
            pSysMem: shape.bgra.as_ptr() as *const _,
            SysMemPitch: shape.width * 4,
            SysMemSlicePitch: 0,
        };
        unsafe {
            let mut tex = None;
            self.device.CreateTexture2D(&desc, Some(&init), Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.context("textura del cursor")?;
            let srv_desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D11_SRV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 } },
            };
            let mut srv = None;
            self.device.CreateShaderResourceView(&tex, Some(&srv_desc), Some(&mut srv))?;
            self.shape = Some((cur.shape_version, srv.context("srv del cursor")?, (shape.width, shape.height)));
        }
        Ok(true)
    }

    /// Devuelve la textura a codificar: la captura tal cual, o una copia con el cursor encima.
    pub fn compose(&mut self, src: &ID3D11Texture2D, size: (u32, u32), cur: &CursorState) -> Result<ID3D11Texture2D> {
        if !cur.visible || !self.ensure_shape(cur)? {
            return Ok(src.clone());
        }
        self.ensure_composite(size)?;
        let (_, srv, (cw, ch)) = self.shape.clone().unwrap();
        let comp = self.composite.clone().unwrap();
        let (w, h) = (size.0 as f32, size.1 as f32);
        let rect: [f32; 4] = [
            cur.x as f32 / w * 2.0 - 1.0,
            1.0 - cur.y as f32 / h * 2.0,
            (cur.x + cw as i32) as f32 / w * 2.0 - 1.0,
            1.0 - (cur.y + ch as i32) as f32 / h * 2.0,
        ];
        unsafe {
            let c = &self.ctx;
            c.CopyResource(&comp, src);
            c.UpdateSubresource(&self.cb, 0, None, rect.as_ptr() as *const _, 0, 0);
            c.OMSetRenderTargets(Some(&[self.rtv.clone()]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w, Height: h, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.IASetInputLayout(None);
            c.VSSetShader(&self.vs, None);
            c.VSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetShader(&self.ps, None);
            c.PSSetShaderResources(0, Some(&[Some(srv)]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.OMSetBlendState(&self.blend, Some(&[0.0; 4]), 0xffff_ffff);
            c.Draw(4, 0);
            // Desatar todo para que el procesador de vídeo pueda leer la textura sin conflictos.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(comp)
    }
}
