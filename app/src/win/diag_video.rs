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
