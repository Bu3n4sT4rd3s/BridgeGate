//! Autodiagnóstico del vídeo de punta a punta en este PC: se codifican imágenes de prueba con el
//! codificador que usaría el PC2 y se decodifican como lo haría el PC1, comprobando que salen bien.
//! Con NVENC directo también se prueba la recuperación sin keyframe (RFI): se «pierden» dos
//! frames y el siguiente tiene que decodificarse bien igualmente.

use super::{HwDevice, decode::Decoder, encode::Encoder, vproc::VideoProc};
use anyhow::{Context, Result, bail};
use ffmpeg_sys_next as ff;
use windows::Win32::{
    Foundation::RECT,
    Graphics::{
        Direct3D11::*,
        Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
    },
};

const SIZE: (u32, u32) = (1280, 720);

/// Gris de la imagen de prueba `i` (cambia en cada frame: así cada uno depende del anterior).
fn gray(i: u32) -> u32 {
    40 + (i * 13) % 180
}

/// Brillo (Y) que debería salir para un gris (RGB completo → YUV de estudio).
fn expected_y(g: u32) -> i32 {
    16 + (g as i32 * 219 + 127) / 255
}

/// Brillo del centro de un frame decodificado.
unsafe fn center_y(frame: &ff::AVFrame) -> Result<i32> {
    unsafe {
        let mut sw = ff::av_frame_alloc();
        let src: *const ff::AVFrame = frame;
        let f = if Decoder::is_hardware(frame) {
            let r = ff::av_hwframe_transfer_data(sw, src, 0);
            if r < 0 {
                ff::av_frame_free(&mut sw);
                bail!("leer el frame: {}", super::av_err(r));
            }
            sw as *const ff::AVFrame
        } else {
            src
        };
        let (w, h) = ((*f).width.max(1), (*f).height.max(1));
        let y = *(*f).data[0].offset(((h / 2) * (*f).linesize[0] + w / 2) as isize) as i32;
        ff::av_frame_free(&mut sw);
        Ok(y)
    }
}

/// Devuelve (nombre del codificador, texto del resultado) o error. `rfi`: resultado de la prueba
/// de recuperación (None si el codificador no la tiene).
pub fn roundtrip(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, hw: &HwDevice, codec: &str) -> Result<(String, String, Option<Result<String>>)> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: SIZE.0,
            Height: SIZE.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut src = None;
        dev.CreateTexture2D(&desc, None, Some(&mut src))?;
        let src = src.context("textura de prueba")?;

        let mut enc = Encoder::open(hw, codec, SIZE, 60, 8000)?;
        let vp = VideoProc::new(dev, ctx, SIZE, SIZE, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709)?;
        let in_view = vp.input_view(&src, 0)?;
        let full = RECT { left: 0, top: 0, right: SIZE.0 as i32, bottom: SIZE.1 as i32 };
        let mut dec = Decoder::new(Some(hw), codec)?;

        // Codifica el frame `i` y devuelve sus datos.
        let encode = |enc: &mut Encoder, i: u32| -> Result<Vec<u8>> {
            // (subida, no con ClearRenderTargetView: en Intel el conversor no ve el segundo borrado
            // y la prueba fallaba con el vídeo bien)
            let g = gray(i);
            let px = vec![0xFF00_0000 | g << 16 | g << 8 | g; (SIZE.0 * SIZE.1) as usize];
            ctx.UpdateSubresource(&src, 0, None, px.as_ptr().cast(), SIZE.0 * 4, 0);
            let s = enc.surface()?;
            let ov = vp.output_view(&s.texture, s.slice)?;
            vp.blt(&in_view, &ov, full, full)?;
            let p = enc.encode(s, i == 1)?;
            Ok(p.into_iter().flat_map(|p| p.data).collect())
        };
        let check = |dec: &mut Decoder, data: &[u8], i: u32| -> Result<i32> {
            let f = dec.decode(data)?.context("el decodificador no devuelve imagen")?;
            let y = center_y(f)?;
            let want = expected_y(gray(i));
            if (y - want).abs() > 12 {
                bail!("frame {i}: brillo {y}, debería ser ~{want} (colores mal)");
            }
            Ok(y)
        };

        let mut worst = 0;
        for i in 1..=8 {
            let d = encode(&mut enc, i)?;
            let y = check(&mut dec, &d, i)?;
            worst = worst.max((y - expected_y(gray(i))).abs());
        }
        let basic = format!("8 imágenes bien (error máx. {worst})");

        let rfi = enc.rfi().then(|| -> Result<String> {
            // Se «pierden» el 9 y el 10 (no llegan al decodificador): sin RFI, el 11 saldría mal.
            let ts_ok = enc.last_ts();
            let _ = encode(&mut enc, 9)?;
            let ts9 = enc.last_ts();
            let _ = encode(&mut enc, 10)?;
            let ts10 = enc.last_ts();
            if ts9 != ts_ok + 1 || !enc.invalidate(&[ts9, ts10]) {
                bail!("NVENC no acepta invalidar frames");
            }
            let d = encode(&mut enc, 11)?;
            let y = check(&mut dec, &d, 11)?;
            // y sigue bien después
            let d = encode(&mut enc, 12)?;
            check(&mut dec, &d, 12)?;
            Ok(format!("perdidos 2 frames, el siguiente sale bien (brillo {y}) sin keyframe"))
        });
        Ok((enc.name.clone(), basic, rfi))
    }
}

/// Prueba de la tasa (`puente --prueba-video SALIDA.txt`).
pub fn rate_test(out: &str) {
    let mut o = String::new();
    if let Some(m) = super::capture::monitors().unwrap_or_default().first()
        && let Ok((dev, ctx)) = super::create_device(Some(&m.adapter))
        && let Ok(hw) = HwDevice::new(&dev)
    {
        o += &format!("{}\n", m.gpu);
        for codec in ["hevc", "h264"] {
            for kbps in [8000, 2000] {
                for (pct, ld) in [(100, true), (95, true), (95, false), (80, true), (80, false)] {
                    unsafe {
                        if pct == 100 { std::env::remove_var("PRUEBA_TASA") } else { std::env::set_var("PRUEBA_TASA", pct.to_string()) }
                        if ld { std::env::remove_var("PRUEBA_SIN_LD") } else { std::env::set_var("PRUEBA_SIN_LD", "1") }
                    }
                    o += &format!("== {codec} {kbps} kbps · media {pct} % · low_delay_brc {ld}\n");
                    if let Err(e) = rate_one(&dev, &ctx, &hw, codec, kbps, &mut o) {
                        o += &format!("  error: {e:#}\n");
                    }
                    let _ = std::fs::write(out, &o);
                }
            }
        }
    }
    let _ = std::fs::write(out, o);
}

/// Imagen con detalle (bordes, textura y algo de grano), desplazada `dx` y con otra forma según `seed`.
fn picture(px: &mut [u32], dx: u32, seed: u32) {
    let w = SIZE.0;
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w + dx, i as u32 / w);
        let block = ((x / (24 + seed * 7)) ^ (y / (20 + seed * 5))).wrapping_mul(2_654_435_761) >> 25;
        let h = (x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ seed.wrapping_mul(974_711)).wrapping_mul(1_274_126_177) >> 28;
        let wave = (((x + seed * 90) as f32 * 0.03).sin() * 30.0 + (y as f32 * 0.05).cos() * 25.0) as i32;
        let v = (60 + block as i32 + wave + h as i32).clamp(0, 255) as u32;
        *p = 0xFF00_0000 | v << 16 | (v * 7 / 8) << 8 | (255 - v) / 2;
    }
}

unsafe fn luma(frame: &ff::AVFrame) -> Result<Vec<u8>> {
    unsafe {
        let mut sw = ff::av_frame_alloc();
        let src: *const ff::AVFrame = frame;
        let f = if Decoder::is_hardware(frame) {
            let r = ff::av_hwframe_transfer_data(sw, src, 0);
            if r < 0 {
                ff::av_frame_free(&mut sw);
                bail!("leer: {}", super::av_err(r));
            }
            sw as *const ff::AVFrame
        } else {
            src
        };
        let mut v = Vec::with_capacity((SIZE.0 * SIZE.1) as usize);
        for y in 0..SIZE.1 as isize {
            v.extend_from_slice(std::slice::from_raw_parts((*f).data[0].offset(y * (*f).linesize[0] as isize), SIZE.0 as usize));
        }
        ff::av_frame_free(&mut sw);
        Ok(v)
    }
}

fn rate_one(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, hw: &HwDevice, codec: &str, kbps: u32, o: &mut String) -> Result<()> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: SIZE.0,
            Height: SIZE.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut src = None;
        dev.CreateTexture2D(&desc, None, Some(&mut src))?;
        let src = src.context("textura")?;
        let mut enc = Encoder::open(hw, codec, SIZE, 60, kbps)?;
        let vp = VideoProc::new(dev, ctx, SIZE, SIZE, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709)?;
        let in_view = vp.input_view(&src, 0)?;
        let full = RECT { left: 0, top: 0, right: SIZE.0 as i32, bottom: SIZE.1 as i32 };
        let mut dec = Decoder::new(None, codec)?;
        let mut px = vec![0u32; (SIZE.0 * SIZE.1) as usize];
        let mut first = true;
        for (name, scene) in [("quieta", 0u32), ("movimiento", 1), ("cortes", 2), ("quieta otra vez", 3)] {
            let (mut bytes, mut peak, mut sum, mut worst, mut last, mut ms, mut frames) = (0usize, 0usize, 0f64, 99f64, 0f64, 0f64, 0u32);
            let mut tail = 0usize;
            for i in 0..120u32 {
                match scene {
                    0 => picture(&mut px, 0, 1),
                    1 => picture(&mut px, i * 5, 1),
                    2 => picture(&mut px, i * 2, 2 + (i / 20) % 3),
                    _ => picture(&mut px, 0, 3),
                }
                ctx.UpdateSubresource(&src, 0, None, px.as_ptr().cast(), SIZE.0 * 4, 0);
                let s = enc.surface()?;
                let ov = vp.output_view(&s.texture, s.slice)?;
                vp.blt(&in_view, &ov, full, full)?;
                let want = luma(&*s.frame)?;
                let t = std::time::Instant::now();
                let p = enc.encode(s, first)?;
                ms += t.elapsed().as_secs_f64() * 1000.0;
                first = false;
                let data: Vec<u8> = p.into_iter().flat_map(|p| p.data).collect();
                bytes += data.len();
                peak = peak.max(data.len());
                if i >= 90 {
                    tail += data.len();
                }
                if let Some(f) = dec.decode(&data)? {
                    let got = luma(f)?;
                    let e: f64 = want.iter().zip(&got).map(|(a, b)| { let d = *a as f64 - *b as f64; d * d }).sum::<f64>() / want.len() as f64;
                    let q = if e < 0.0001 { 88.0 } else { 10.0 * (65025.0 / e).log10() };
                    sum += q;
                    worst = worst.min(q);
                    last = q;
                    frames += 1;
                }
            }
            *o += &format!("  {name}: {:.0} kbps (último medio segundo {:.0}) · mayor {} B · calidad {:.1} dB (peor {worst:.1}, final {last:.1}) · {:.1} ms · {frames} imágenes\n", bytes as f64 * 8.0 * 60.0 / 120.0 / 1000.0, tail as f64 * 8.0 * 2.0 / 1000.0, peak, sum / frames.max(1) as f64, ms / 120.0);
        }
        Ok(())
    }
}
