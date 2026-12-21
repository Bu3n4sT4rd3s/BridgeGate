//! Decodificación por hardware (D3D11VA: Intel / AMD / NVIDIA) con FFmpeg. La imagen decodificada
//! se queda en una textura de la GPU que el renderizador presenta directamente.
//! Si la GPU no soporta el códec, FFmpeg decodifica por software (más CPU, pero funciona).

use super::{AVERROR_EAGAIN, HwDevice, av_err};
use anyhow::{Result, bail};
use ffmpeg_sys_next as ff;
use tracing::{info, warn};

pub struct Decoder {
    ctx: *mut ff::AVCodecContext,
    pkt: *mut ff::AVPacket,
    frame: *mut ff::AVFrame,
}

unsafe impl Send for Decoder {}

unsafe extern "C" fn pick_d3d11(_c: *mut ff::AVCodecContext, fmts: *const ff::AVPixelFormat) -> ff::AVPixelFormat {
    unsafe {
        let mut p = fmts;
        let first = *fmts;
        while *p != ff::AVPixelFormat::AV_PIX_FMT_NONE {
            if *p == ff::AVPixelFormat::AV_PIX_FMT_D3D11 {
                return *p;
            }
            p = p.add(1);
        }
        first // sin soporte de hardware para este flujo → software
    }
}

/// ¿La GPU de este PC decodifica `codec` por hardware? (Para pedir HEVC solo si sale "gratis".)
pub fn hw_supports(codec: &str) -> bool {
    use windows::{
        Win32::Graphics::Direct3D11::{D3D11_DECODER_PROFILE_H264_VLD_NOFGT, D3D11_DECODER_PROFILE_HEVC_VLD_MAIN, ID3D11VideoDevice},
        core::Interface,
    };
    let want = match codec {
        "hevc" => D3D11_DECODER_PROFILE_HEVC_VLD_MAIN,
        "h264" => D3D11_DECODER_PROFILE_H264_VLD_NOFGT,
        _ => return false,
    };
    let Ok((device, _)) = super::create_device(None) else { return false };
    let Ok(video) = device.cast::<ID3D11VideoDevice>() else { return false };
    unsafe {
        (0..video.GetVideoDecoderProfileCount()).any(|i| video.GetVideoDecoderProfile(i).is_ok_and(|g| g == want))
    }
}

impl Decoder {
    /// `hw` = None: decodificación por CPU (sin GPU de vídeo).
    pub fn new(hw: Option<&HwDevice>, codec: &str) -> Result<Self> {
        let id = match codec {
            "hevc" => ff::AVCodecID::AV_CODEC_ID_HEVC,
            "av1" => ff::AVCodecID::AV_CODEC_ID_AV1,
            _ => ff::AVCodecID::AV_CODEC_ID_H264,
        };
        unsafe {
            let dec = ff::avcodec_find_decoder(id);
            if dec.is_null() {
                bail!("sin decodificador {codec}");
            }
            let ctx = ff::avcodec_alloc_context3(dec);
            let c = &mut *ctx;
            if let Some(hw) = hw {
                c.hw_device_ctx = ff::av_buffer_ref(hw.buf);
                c.get_format = Some(pick_d3d11);
                // (2 para presentar sin bloquear + 2 que puede retener el colchón adaptable)
                c.extra_hw_frames = 4;
            }
            c.flags |= ff::AV_CODEC_FLAG_LOW_DELAY as i32;
            c.flags2 |= ff::AV_CODEC_FLAG2_FAST as i32;
            c.thread_count = 1; // con hardware, más hilos solo añaden frames de retraso
            let r = ff::avcodec_open2(ctx, dec, std::ptr::null_mut());
            if r < 0 {
                let mut cx = ctx;
                ff::avcodec_free_context(&mut cx);
                bail!("avcodec_open2 ({codec}): {}", av_err(r));
            }
            info!("decodificador {codec} abierto");
            Ok(Self { ctx, pkt: ff::av_packet_alloc(), frame: ff::av_frame_alloc() })
        }
    }

    /// Decodifica un frame comprimido. Devuelve el frame decodificado (válido hasta la siguiente
    /// llamada) o `None` si el decodificador aún no ha producido salida.
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<&ff::AVFrame>> {
        unsafe {
            if ff::av_new_packet(self.pkt, data.len() as i32) < 0 {
                bail!("av_new_packet");
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), (*self.pkt).data, data.len());
            let r = ff::avcodec_send_packet(self.ctx, self.pkt);
            ff::av_packet_unref(self.pkt);
            if r < 0 && r != AVERROR_EAGAIN {
                warn!("avcodec_send_packet: {}", av_err(r));
            }
            ff::av_frame_unref(self.frame);
            let r = ff::avcodec_receive_frame(self.ctx, self.frame);
            if r == AVERROR_EAGAIN || r == ff::AVERROR_EOF {
                return Ok(None);
            }
            if r < 0 {
                bail!("avcodec_receive_frame: {}", av_err(r));
            }
            Ok(Some(&*self.frame))
        }
    }

    pub fn is_hardware(frame: &ff::AVFrame) -> bool {
        frame.format == ff::AVPixelFormat::AV_PIX_FMT_D3D11 as i32
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            ff::avcodec_free_context(&mut self.ctx);
            ff::av_packet_free(&mut self.pkt);
            ff::av_frame_free(&mut self.frame);
        }
    }
}
