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
    float4 opt;    // x: arrastrar (1) o no (0); y: cuánto se arrastra (1 = hasta ahora)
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
    float3 still = saturate(d.rgb + (n - r) * 0.5);
    float3 moving = n;
    if (opt.x > 0.5 && a > 0) {
        // la imagen buena, desde donde estaba esta zona (con la corrección suave del esqueleto)
        float4 fl = flow.Load(int3(clamp(int2(uv * win.zw), int2(0, 0), int2(win.zw) - 1), 0));
        float2 uv2 = uv + fl.xy * opt.y * texel.xy;
        float2 p2 = rect.xy + (uv2 - zsrc.xy) / (zsrc.zw - zsrc.xy) * (rect.zw - rect.xy);
        float inside = (p2.x >= rect.x && p2.y >= rect.y && p2.x < rect.z && p2.y < rect.w) ? 1 : 0;
        float3 dw = det.Sample(smp, p2 / win.xy).rgb;
        float3 rw = refs.Sample(smp, uv2).rgb;
        // (corrección de luz acotada: en los bordes, el esqueleto borroso daría una línea oscura)
        float3 w = saturate(dw + clamp(n - rw, -0.08, 0.08) * 0.5);
        moving = lerp(n, w, fl.z * inside);
    }
    return float4(lerp(still, moving, a), 1);
}
"#;

// Imágenes adivinadas: el movimiento se mide entre las dos últimas imágenes BUENAS (el esqueleto,
// comprimido, da vectores con mucho ruido) y se sigue `opt.y` veces hacia delante. Por niveles, de
// grueso a fino, para que una gráfica integrada llegue: buscarlo todo a 480×270 eran 120 millones de
// lecturas y 140 ms en un portátil; así son unos 7. Pasadas: brillo a 480×270, 240×135 y 120×68;
// búsqueda en 60×34, mediana, afinado en 120×68, mediana, afinado en 240×135 y pintado. Las
// posiciones y los vectores van siempre en puntos de 480×270. Simulación:
// investigacion/sim-metodo/adivinadas/sim4.py.
const HLSL_GUESS: &str = r#"
cbuffer C : register(b0) { float4 rect; float4 zsrc; float4 texel; float4 win; float4 opt; };
Texture2D det : register(t0);
Texture2D now : register(t1);   // brillo de la última imagen buena (al nivel de la pasada)
Texture2D refs : register(t2);  // brillo de la anterior
Texture2D vec : register(t3);   // vectores
SamplerState smp : register(s0);
static const float2 LS = float2(480, 270);
float ln(float2 q) { return now.SampleLevel(smp, q / LS, 0).r; }
float lr(float2 q) { return refs.SampleLevel(smp, q / LS, 0).r; }
float2 k3(int k) { return float2(k % 3 - 1, k / 3 - 1); }
float2 k5(int k) { return float2(k % 5 - 2, k / 5 - 2); }
float2 vdim() { uint w, h; vec.GetDimensions(w, h); return float2(w, h); }
float4 pl(float4 pos : SV_Position) : SV_Target {
    float l = 0;
    [unroll] for (int k = 0; k < 4; k++) {
        float2 q = pos.xy + float2(k % 2, k / 2) * 0.5 - 0.25;
        l += dot(det.SampleLevel(smp, (rect.xy + q / LS * (rect.zw - rect.xy)) / win.xy, 0).rgb, float3(0.299, 0.587, 0.114));
    }
    return float4(l / 4, 0, 0, 1);
}
// mitad de tamaño
float4 pd1(float4 pos : SV_Position) : SV_Target { return now.SampleLevel(smp, pos.xy / float2(240, 135), 0); }
float4 pd2(float4 pos : SV_Position) : SV_Target { return now.SampleLevel(smp, pos.xy / float2(120, 68), 0); }
float4 pg(float4 pos : SV_Position) : SV_Target {
    float2 c = pos.xy * LS / float2(60, 34);
    float a[9];
    float s0 = 0;
    [unroll] for (int k = 0; k < 9; k++) { a[k] = ln(c + k3(k) * 8); s0 += abs(a[k] - lr(c + k3(k) * 8)); }
    float best = s0 - 0.036;
    float2 bo = float2(0, 0);
    [loop] for (int oy = -5; oy <= 5; oy++) {
        [loop] for (int ox = -5; ox <= 5; ox++) {
            float2 o = float2(ox, oy) * 4;
            float sd = 0.0036 * (abs(ox) + abs(oy));
            [unroll] for (int k2 = 0; k2 < 9; k2++) sd += abs(a[k2] - lr(c + o + k3(k2) * 8));
            if (sd < best) { best = sd; bo = o; }
        }
    }
    return float4(bo, 0, 1);
}
float4 pm(float4 pos : SV_Position) : SV_Target {
    int2 top = int2(vdim()) - 1;
    float2 v[9];
    [unroll] for (int k = 0; k < 9; k++) v[k] = vec.Load(int3(clamp(int2(pos.xy) + int2(k3(k)), int2(0, 0), top), 0)).xy;
    [unroll] for (int i = 0; i < 5; i++) {
        [unroll] for (int j = i + 1; j < 9; j++) { float2 lo = min(v[i], v[j]); v[j] = max(v[i], v[j]); v[i] = lo; }
    }
    return float4(v[4], 0, 1);
}
float4 pq(float4 pos : SV_Position) : SV_Target {
    float2 c = pos.xy * LS / float2(120, 68);
    float2 e = vec.Load(int3(int2(pos.xy) / 2, 0)).xy;
    float a[25];
    [unroll] for (int k = 0; k < 25; k++) a[k] = ln(c + k5(k) * 4);
    float best = 1000;
    float2 bo = e;
    [loop] for (int n = 0; n < 9; n++) {
        float2 o = k3(n) * 2;
        float sd = 0.005 * (abs(o.x) + abs(o.y));
        [unroll] for (int k2 = 0; k2 < 25; k2++) sd += abs(a[k2] - lr(c + e + o + k5(k2) * 4));
        if (sd < best) { best = sd; bo = e + o; }
    }
    return float4(bo, 0, 1);
}
float4 pr(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy * 2;
    float2 e = vec.Load(int3(pos.xy / float2(240, 135) * vdim(), 0)).xy;
    float a[9];
    float s0 = 0;
    [unroll] for (int k = 0; k < 9; k++) { a[k] = ln(p + k3(k) * 3); s0 += abs(a[k] - lr(p + k3(k) * 3)); }
    s0 /= 9;
    float best = 9;
    float2 bo = e;
    [loop] for (int n = 0; n < 9; n++) {
        float2 o = k3(n);
        float sd = 0;
        [unroll] for (int k2 = 0; k2 < 9; k2++) sd += abs(a[k2] - lr(p + e + o + k3(k2) * 3));
        sd = sd / 9 + 0.0005 * (abs(o.x) + abs(o.y));
        if (sd < best) { best = sd; bo = e + o; }
    }
    if (s0 <= best + 0.004) return float4(0, 0, 1, 1); // quieto
    float ok = saturate((s0 * 0.8 - best) / (s0 * 0.3 + 0.0001)) * saturate((0.09 - best) / 0.04);
    return float4(bo, ok, 1);
}
// ---- Bordes de las adivinadas (sim11.py): sin esto, a la tercera seguida se rompían en bloques.
// mediana de los vectores, con la confianza de cada punto
float4 px(float4 pos : SV_Position) : SV_Target { return float4(pm(pos).xy, vec.Load(int3(pos.xy, 0)).z, 1); }
// media con los vecinos que se mueven parecido; lo quieto (el marcador, la mira) ni se toca ni cuenta
float4 pv(float4 pos : SV_Position) : SV_Target {
    int2 top = int2(vdim()) - 1;
    float3 v = vec.Load(int3(pos.xy, 0)).xyz;
    if (dot(abs(v.xy), 1) < 1) return float4(0, 0, v.z, 1);
    float3 s = 0;
    [unroll] for (int k = 0; k < 25; k++) {
        float3 n = vec.Load(int3(clamp(int2(pos.xy) + int2(k5(k)) * 2, int2(0, 0), top), 0)).xyz;
        float w = (dot(abs(n.xy - v.xy), 1) <= 4 && dot(abs(n.xy), 1) >= 1) ? n.z + 0.05 : 0;
        s += float3(n.xy, 1) * w;
    }
    return float4(s.xy / s.z, v.z, 1);
}
// confianza suavizada. Si de donde se copia no se mueve igual —el marcador, una barra negra, la
// mano—, no es lo mismo: mejor lo que había aquí (si no, se arrastraban trozos de lo quieto)
float4 pc(float4 pos : SV_Position) : SV_Target {
    int2 top = int2(vdim()) - 1;
    float q = 0;
    [unroll] for (int k = 0; k < 25; k++) {
        int2 p = clamp(int2(pos.xy) + int2(k5(k)), int2(0, 0), top);
        float3 v = vec.Load(int3(p, 0)).xyz;
        float2 v2 = vec.Load(int3(clamp(int2(p + 0.5 + v.xy * opt.y * 0.5), int2(0, 0), top), 0)).xy;
        q += dot(abs(v2 - v.xy), 1) <= max(3, dot(abs(v.xy), 1) * 0.5) ? v.z : 0;
    }
    return float4(vec.Load(int3(pos.xy, 0)).xy, q / 25, 1);
}
float4 pw(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    float4 d = det.Load(int3(p, 0));
    if (p.x < rect.x || p.y < rect.y || p.x >= rect.z || p.y >= rect.w) return d;
    float2 f = (p - rect.xy) / (rect.zw - rect.xy);
    float2 v = vec.Load(int3(f * float2(240, 135), 0)).xy;
    float2 p2 = clamp(p + v * opt.y * (rect.zw - rect.xy) / LS, rect.xy + 0.5, rect.zw - 0.5);
    return float4(lerp(d.rgb, det.SampleLevel(smp, p2 / win.xy, 0).rgb, vec.SampleLevel(smp, f, 0).z), 1);
}
// ---- Esqueleto: los vectores van del esqueleto de ahora al de la imagen buena.
// ¿encaja de verdad lo movido? (en color, en un entorno de 5×5) → confianza
float4 pe(float4 pos : SV_Position) : SV_Target {
    float2 v = vec.SampleLevel(smp, pos.xy / LS, 0).xy;
    float e = 0;
    [unroll] for (int k = 0; k < 9; k++) {
        float2 q = pos.xy + k3(k) * 1.5;
        e += dot(abs(now.SampleLevel(smp, q / LS, 0).rgb - refs.SampleLevel(smp, (q + v) / LS, 0).rgb), 1.0 / 27);
    }
    return float4(v, 1 - saturate((e - 0.03) / 0.04), 1);
}
// confianza suavizada (sin cortes entre lo nítido y lo borroso)
float4 pb(float4 pos : SV_Position) : SV_Target {
    float q = 0;
    [unroll] for (int k = 0; k < 9; k++) q += vec.SampleLevel(smp, (pos.xy + k3(k) * 2.25) / LS, 0).z;
    return float4(vec.Load(int3(pos.xy, 0)).xy, q / 9, 1);
}
// pintado: la imagen buena, movida y con la luz del esqueleto; donde no encaja, el esqueleto
float4 pz(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy;
    if (p.x < rect.x || p.y < rect.y || p.x >= rect.z || p.y >= rect.w) return det.Load(int3(p, 0));
    float2 uv = zsrc.xy + (p - rect.xy) / (rect.zw - rect.xy) * (zsrc.zw - zsrc.xy);
    float3 n = now.SampleLevel(smp, uv, 0).rgb;
    float3 v = vec.SampleLevel(smp, uv, 0).xyz;
    float2 uv2 = uv + v.xy / LS;
    float2 p2 = rect.xy + (uv2 - zsrc.xy) / (zsrc.zw - zsrc.xy) * (rect.zw - rect.xy);
    // (de fuera de la imagen no hay nada que traer)
    if (p2.x < rect.x || p2.y < rect.y || p2.x >= rect.z || p2.y >= rect.w) return float4(n, 1);
    float3 w = det.SampleLevel(smp, p2 / win.xy, 0).rgb;
    w = saturate(w + clamp(n - refs.SampleLevel(smp, uv2, 0).rgb, -0.08, 0.08) * 0.7);
    return float4(lerp(n, w, v.z), 1);
}
"#;
const L0: (u32, u32) = (480, 270);
const L1: (u32, u32) = (240, 135);
const L2: (u32, u32) = (120, 68);
const L3: (u32, u32) = (60, 34);
/// Lo que puede tardar la gráfica en medir el movimiento; si se pasa dos veces, no se adivina más.
const GUESS_MAX_MS: f64 = 14.0;

type FlowTex = (ID3D11Texture2D, ID3D11ShaderResourceView, ID3D11RenderTargetView);

/// Cuánto tarda la gráfica (sin esperarla: se lee cuando ya está).
pub(super) struct GpuTimer {
    dis: ID3D11Query,
    a: ID3D11Query,
    b: ID3D11Query,
    pub(super) pending: bool,
}

impl GpuTimer {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self> {
        let q = |k: D3D11_QUERY| -> Result<ID3D11Query> {
            let mut q = None;
            unsafe { device.CreateQuery(&D3D11_QUERY_DESC { Query: k, MiscFlags: 0 }, Some(&mut q))? };
            q.context("consulta")
        };
        Ok(Self { dis: q(D3D11_QUERY_TIMESTAMP_DISJOINT)?, a: q(D3D11_QUERY_TIMESTAMP)?, b: q(D3D11_QUERY_TIMESTAMP)?, pending: false })
    }

    pub(super) fn start(&self, c: &ID3D11DeviceContext) {
        unsafe {
            c.Begin(&self.dis);
            c.End(&self.a);
        }
    }

    pub(super) fn stop(&mut self, c: &ID3D11DeviceContext) {
        unsafe {
            c.End(&self.b);
            c.End(&self.dis);
        }
        self.pending = true;
    }

    /// Los milisegundos, si ya se saben. (Mientras no están, GetData no toca los valores: a cero.)
    pub(super) fn read(&mut self, c: &ID3D11DeviceContext) -> Option<f64> {
        if !self.pending {
            return None;
        }
        let mut d = D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default();
        let (mut a, mut b) = (0u64, 0u64);
        let fl = D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32;
        unsafe {
            let _ = c.GetData(&self.dis, Some(&mut d as *mut _ as *mut _), std::mem::size_of_val(&d) as u32, fl);
            let _ = c.GetData(&self.a, Some(&mut a as *mut _ as *mut _), 8, fl);
            let _ = c.GetData(&self.b, Some(&mut b as *mut _ as *mut _), 8, fl);
        }
        if d.Frequency == 0 || a == 0 || b == 0 {
            return None;
        }
        self.pending = false;
        (!d.Disjoint.as_bool() && b >= a).then(|| (b - a) as f64 * 1000.0 / d.Frequency as f64)
    }
}

/// Lo que hace falta para adivinar (sombreadores y texturas de las pasadas).
struct Guess {
    /// En el orden de `PASSES`.
    ps: Vec<ID3D11PixelShader>,
    now: [FlowTex; 3],
    prev: [FlowTex; 3],
    g3: [FlowTex; 2],
    g2: [FlowTex; 2],
    flow: FlowTex,
    /// Adivinar: vectores con la mediana, promediados y con la confianza suavizada.
    smooth: [FlowTex; 3],
    /// Esqueleto: vectores con su confianza, y suavizada.
    conf: [FlowTex; 2],
    /// Captura de la imagen buena de la que son los vectores (para no medirlos otra vez).
    done: u64,
    timer: GpuTimer,
    slow: u32,
    times: u32,
}

const PASSES: [PCSTR; 14] = [s!("pl"), s!("pd1"), s!("pd2"), s!("pg"), s!("pm"), s!("pq"), s!("pr"), s!("pw"), s!("pe"), s!("pb"), s!("pz"), s!("px"), s!("pv"), s!("pc")];

/// Una pasada a pantalla completa de `out`.
#[allow(clippy::too_many_arguments)]
pub(super) fn pass(c: &ID3D11DeviceContext, ps: &ID3D11PixelShader, out: &ID3D11RenderTargetView, size: (u32, u32), t: [Option<&ID3D11ShaderResourceView>; 4]) {
    unsafe {
        c.OMSetRenderTargets(Some(&[Some(out.clone())]), None);
        c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: size.0 as f32, Height: size.1 as f32, MinDepth: 0.0, MaxDepth: 1.0 }]));
        c.PSSetShader(ps, None);
        c.PSSetShaderResources(0, Some(&t.map(|v| v.cloned())));
        c.Draw(4, 0);
        c.PSSetShaderResources(0, Some(&[None, None, None, None]));
        c.OMSetRenderTargets(None, None);
    }
}

impl Guess {
    /// Mide el movimiento entre dos imágenes (de `a` a `b`) y lo deja en `flow`. La zona de cada una
    /// la dicen las constantes (`rect` y `win`).
    fn motion(&self, c: &ID3D11DeviceContext, a: &ID3D11ShaderResourceView, b: &ID3D11ShaderResourceView) {
        let ps = &self.ps;
        for (src, l) in [(a, &self.now), (b, &self.prev)] {
            pass(c, &ps[0], &l[0].2, L0, [Some(src), None, None, None]);
            pass(c, &ps[1], &l[1].2, L1, [None, Some(&l[0].1), None, None]);
            pass(c, &ps[2], &l[2].2, L2, [None, Some(&l[1].1), None, None]);
        }
        pass(c, &ps[3], &self.g3[0].2, L3, [None, Some(&self.now[2].1), Some(&self.prev[2].1), None]);
        pass(c, &ps[4], &self.g3[1].2, L3, [None, None, None, Some(&self.g3[0].1)]);
        pass(c, &ps[5], &self.g2[0].2, L2, [None, Some(&self.now[1].1), Some(&self.prev[1].1), Some(&self.g3[1].1)]);
        pass(c, &ps[4], &self.g2[1].2, L2, [None, None, None, Some(&self.g2[0].1)]);
        pass(c, &ps[6], &self.flow.2, L1, [None, Some(&self.now[0].1), Some(&self.prev[0].1), Some(&self.g2[1].1)]);
    }

    /// Compila los sombreadores en otro hilo (tarda: en el arranque retrasaba la primera imagen), y ahí
    /// mismo se los da a la gráfica: su controlador los vuelve a traducir, y hacerlo al pintar paraba la
    /// imagen 0,7 s en una gráfica integrada (prueba 135).
    fn compile_async(device: &ID3D11Device) -> std::sync::mpsc::Receiver<Result<Vec<ID3D11PixelShader>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        let device = device.clone();
        std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = PASSES
                .iter()
                .map(|&e| {
                    let b = compile(HLSL_GUESS, e, s!("ps_4_0"))?;
                    let mut p = None;
                    unsafe { device.CreatePixelShader(bytes(&b), None, Some(&mut p))? };
                    p.context("sombreador")
                })
                .collect::<Result<Vec<_>>>();
            tracing::info!("esqueleto: sombreadores de adivinar listos en {} ms (en otro hilo)", t.elapsed().as_millis());
            let _ = tx.send(r);
        });
        rx
    }

    fn new(device: &ID3D11Device, ps: Vec<ID3D11PixelShader>) -> Result<Self> {
        let t = |s| flow_texture(device, s);
        Ok(Self { ps, now: [t(L0)?, t(L1)?, t(L2)?], prev: [t(L0)?, t(L1)?, t(L2)?], g3: [t(L3)?, t(L3)?], g2: [t(L2)?, t(L2)?], flow: t(L1)?, smooth: [t(L1)?, t(L1)?, t(L1)?], conf: [t(L0)?, t(L0)?], done: 0, timer: GpuTimer::new(device)?, slow: 0, times: 0 })
    }
}

const RING: usize = 6;

pub(super) fn compile(src: &str, entry: PCSTR, target: PCSTR) -> Result<ID3DBlob> {
    let mut blob = None;
    let mut err = None;
    let r = unsafe { D3DCompile(src.as_ptr() as *const _, src.len(), None, None, None, entry, target, 0, 0, &mut blob, Some(&mut err)) };
    if let Err(e) = r {
        let msg = err
            .map(|b| unsafe { String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize())).into_owned() })
            .unwrap_or_default();
        anyhow::bail!("D3DCompile: {e} {msg}");
    }
    blob.context("sombreador vacío")
}

pub(super) fn bytes(b: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()) }
}

pub(super) struct Tex {
    pub(super) tex: ID3D11Texture2D,
    pub(super) srv: ID3D11ShaderResourceView,
}

pub(super) fn texture(device: &ID3D11Device, size: (u32, u32)) -> Result<Tex> {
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
    /// La imagen buena anterior (para medir el movimiento al adivinar) y su captura (0 = no vale).
    prev: Option<(Tex, (u32, u32))>,
    prev_cap: u64,
    guess: Option<Guess>,
    /// Los sombreadores de adivinar, compilándose.
    guess_rx: Option<std::sync::mpsc::Receiver<Result<Vec<ID3D11PixelShader>>>>,
    /// Imágenes pintadas con zonas (para el registro).
    pub painted: u64,
}

impl Zonas {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        let vsb = compile(HLSL, s!("vs"), s!("vs_4_0"))?;
        let psb = compile(HLSL, s!("ps"), s!("ps_4_0"))?;
        let pfb = compile(HLSL, s!("pf"), s!("ps_4_0"))?;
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
                prev: None,
                prev_cap: 0,
                guess: None,
                guess_rx: Some(Guess::compile_async(device)),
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
        // (la buena de antes se guarda: cambiando las texturas de sitio, sin copiar)
        std::mem::swap(&mut self.det, &mut self.prev);
        self.prev_cap = if self.det_ok && self.det_cap < capture_us && self.prev.as_ref().is_some_and(|d| d.1 == win) { self.det_cap } else { 0 };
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
        self.prev_cap = 0;
    }

    /// Pinta en `rtv` (back buffer) el esqueleto de `capture_us` por zonas. `false` si no se puede
    /// (falta la imagen buena o algún esqueleto): entonces se pinta el esqueleto tal cual.
    pub fn paint(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, capture_us: u64) -> Result<bool> {
        let Some(i) = self.find(capture_us) else { return Ok(false) };
        let Some(reference) = self.reference.as_ref().map(|r| r.srv.clone()) else { return Ok(false) };
        if !self.det_ok || !self.ref_ok || self.det.as_ref().is_none_or(|d| d.1 != win) {
            return Ok(false);
        }
        self.poll();
        if self.guess.is_some() && self.use_flow {
            self.draw_levels(rtv, win, rect, zsrc, i, &reference);
        } else {
            // (aún compilando, o la gráfica no llega: la versión sencilla)
            self.draw(rtv, win, rect, zsrc, i, reference)?;
        }
        self.painted += 1;
        Ok(true)
    }

    /// Recoge los sombreadores cuando están y vigila lo que tarda la gráfica.
    fn poll(&mut self) {
        if let Some(r) = self.guess_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.guess_rx = None;
            match r.and_then(|ps| Guess::new(&self.device, ps)) {
                Ok(g) => {
                    tracing::info!("esqueleto: movimiento por niveles listo");
                    self.guess = Some(g);
                }
                Err(e) => tracing::warn!("esqueleto: sin movimiento por niveles ({e:#})"),
            }
        }
        if let Some(g) = self.guess.as_mut()
            && let Some(ms) = g.timer.read(&self.ctx)
        {
            g.times += 1;
            g.slow += (ms > GUESS_MAX_MS) as u32;
            if g.times <= 10 || g.times % 25 == 0 {
                tracing::info!("esqueleto: medir el movimiento y pintar: {ms:.1} ms en la gráfica");
            }
            if g.slow >= 2 {
                tracing::warn!("esqueleto: la gráfica no llega a medir el movimiento ({ms:.1} ms): se deja de hacer");
                self.guess = None;
                self.use_flow = false;
            }
        }
    }

    /// No llega nada (ni detalle ni esqueleto): adivina la imagen siguiente siguiendo el movimiento
    /// que había entre las dos últimas imágenes buenas, `ahead_us` por delante de la última.
    /// `false` si no se puede.
    pub fn paint_guess(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, ahead_us: u64) -> Result<bool> {
        self.poll();
        let gap = self.det_cap.saturating_sub(self.prev_cap);
        // (dos imágenes buenas seguidas: con un hueco grande en medio, el movimiento ya no se parece)
        if !self.det_ok || self.prev_cap == 0 || !(4_000..=120_000).contains(&gap) {
            return Ok(false);
        }
        let (Some(det), Some(prev), Some(g)) = (self.det.as_ref().filter(|d| d.1 == win), self.prev.as_ref().filter(|d| d.1 == win), self.guess.as_mut()) else {
            return Ok(false);
        };
        let k = (ahead_us as f32 / gap as f32).min(3.0);
        let mut cb = [0f32; 20];
        cb[..4].copy_from_slice(&[rect.left as f32, rect.top as f32, rect.right as f32, rect.bottom as f32]);
        cb[12..14].copy_from_slice(&[win.0 as f32, win.1 as f32]);
        cb[17] = k;
        unsafe {
            let c = &self.ctx;
            c.UpdateSubresource(&self.cb, 0, None, cb.as_ptr() as *const _, 0, 0);
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.OMSetBlendState(None, None, 0xffff_ffff);
            let timed = !g.timer.pending;
            if timed {
                g.timer.start(c);
            }
            if g.done != self.det_cap {
                g.motion(c, &det.0.srv, &prev.0.srv);
                pass(c, &g.ps[11], &g.smooth[0].2, L1, [None, None, None, Some(&g.flow.1)]);
                pass(c, &g.ps[12], &g.smooth[1].2, L1, [None, None, None, Some(&g.smooth[0].1)]);
                g.done = self.det_cap;
            }
            // (la confianza depende de cuánto se adelanta: cada vez)
            pass(c, &g.ps[13], &g.smooth[2].2, L1, [None, None, None, Some(&g.smooth[1].1)]);
            pass(c, &g.ps[7], rtv, win, [Some(&det.0.srv), None, None, Some(&g.smooth[2].1)]);
            if timed {
                g.timer.stop(c);
            }
        }
        Ok(true)
    }

    /// El esqueleto `i` del anillo, por niveles: de dónde viene cada zona, cuánto encaja y pintado.
    fn draw_levels(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, i: usize, reference: &ID3D11ShaderResourceView) {
        let (Some(det), Some(g)) = (self.det.as_ref(), self.guess.as_mut()) else { return };
        let (sw, sh) = (self.skel_size.0 as f32, self.skel_size.1 as f32);
        let now = &self.ring[i].1.srv;
        let c = &self.ctx;
        let mut cb = [0f32; 20];
        let mut set = |r: [f32; 4], w: (f32, f32)| {
            cb[..4].copy_from_slice(&r);
            cb[4..8].copy_from_slice(&[zsrc.left as f32 / sw, zsrc.top as f32 / sh, zsrc.right as f32 / sw, zsrc.bottom as f32 / sh]);
            cb[12..14].copy_from_slice(&[w.0, w.1]);
            unsafe { c.UpdateSubresource(&self.cb, 0, None, cb.as_ptr() as *const _, 0, 0) };
        };
        unsafe {
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            c.VSSetShader(&self.vs, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.cb.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            c.OMSetBlendState(None, None, 0xffff_ffff);
        }
        let timed = !g.timer.pending;
        if timed {
            g.timer.start(c);
        }
        // (el movimiento, entre los dos esqueletos enteros)
        set([0.0, 0.0, sw, sh], (sw, sh));
        g.motion(c, now, reference);
        g.done = 0; // (los vectores ya no son los de adivinar)
        pass(c, &g.ps[8], &g.conf[0].2, L0, [None, Some(now), Some(reference), Some(&g.flow.1)]);
        pass(c, &g.ps[9], &g.conf[1].2, L0, [None, None, None, Some(&g.conf[0].1)]);
        set([rect.left as f32, rect.top as f32, rect.right as f32, rect.bottom as f32], (win.0 as f32, win.1 as f32));
        pass(c, &g.ps[10], rtv, win, [Some(&det.0.srv), Some(now), Some(reference), Some(&g.conf[1].1)]);
        if timed {
            g.timer.stop(c);
        }
    }

    /// Las dos pasadas: `now_i` = esqueleto de ahora (del anillo), `refs` = el de la imagen buena.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, rtv: &ID3D11RenderTargetView, win: (u32, u32), rect: RECT, zsrc: RECT, i: usize, reference: ID3D11ShaderResourceView) -> Result<()> {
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
            1.0,
            0.0,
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
