//! Decodificación del vídeo del PC2 con FFmpeg para el cliente portátil: por hardware si se puede
//! (VideoToolbox en Mac, D3D11VA en Windows) y si no por CPU. El frame se pasa a RGBA para pintarlo
//! como textura en la ventana de Puente (egui).

use anyhow::{Result, bail};
use ffmpeg_sys_next as ff;
use tracing::{info, warn};

const EAGAIN: i32 = -11;

fn av_err(code: i32) -> String {
    let mut buf = [0 as std::ffi::c_char; 128];
    unsafe {
        ff::av_strerror(code, buf.as_mut_ptr(), buf.len());
        std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

fn hw_type() -> ff::AVHWDeviceType {
    if cfg!(target_os = "macos") {
        ff::AVHWDeviceType::AV_HWDEVICE_TYPE_VIDEOTOOLBOX
    } else if cfg!(windows) {
        ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA
    } else {
        ff::AVHWDeviceType::AV_HWDEVICE_TYPE_NONE
    }
}

/// ¿Este equipo decodifica HEVC por hardware? (En Mac sí desde 2017; si no, H.264.)
pub fn hevc_ok() -> bool {
    cfg!(target_os = "macos")
}

/// Imagen lista para pintar.
pub struct Rgba {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

pub struct Decoder {
    ctx: *mut ff::AVCodecContext,
    pkt: *mut ff::AVPacket,
    frame: *mut ff::AVFrame,
    sw: *mut ff::AVFrame,
    sws: *mut ff::SwsContext,
    pub hardware: bool,
}

unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(codec: &str) -> Result<Self> {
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
            let mut hardware = false;
            let t = hw_type();
            if t != ff::AVHWDeviceType::AV_HWDEVICE_TYPE_NONE {
                let mut dev: *mut ff::AVBufferRef = std::ptr::null_mut();
                let r = ff::av_hwdevice_ctx_create(&mut dev, t, std::ptr::null(), std::ptr::null_mut(), 0);
                if r >= 0 {
                    // (get_format por defecto elige el formato de hardware de hw_device_ctx)
                    c.hw_device_ctx = dev;
                    hardware = true;
                } else {
                    warn!("sin decodificación por hardware ({}): por CPU", av_err(r));
                }
            }
            c.flags |= ff::AV_CODEC_FLAG_LOW_DELAY as i32;
            c.flags2 |= ff::AV_CODEC_FLAG2_FAST as i32;
            if hardware {
                c.thread_count = 1;
            } else {
                // por CPU: hilos por trozos (no por frames, que añaden retraso)
                c.thread_count = 0;
                c.thread_type = ff::FF_THREAD_SLICE as i32;
            }
            let r = ff::avcodec_open2(ctx, dec, std::ptr::null_mut());
            if r < 0 {
                let mut cx = ctx;
                ff::avcodec_free_context(&mut cx);
                bail!("avcodec_open2 ({codec}): {}", av_err(r));
            }
            info!("decodificador {codec} abierto ({})", if hardware { "hardware" } else { "CPU" });
            Ok(Self { ctx, pkt: ff::av_packet_alloc(), frame: ff::av_frame_alloc(), sw: ff::av_frame_alloc(), sws: std::ptr::null_mut(), hardware })
        }
    }

    /// Decodifica un frame comprimido y lo devuelve en RGBA (None si aún no hay salida).
    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Rgba>> {
        unsafe {
            if ff::av_new_packet(self.pkt, data.len() as i32) < 0 {
                bail!("av_new_packet");
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), (*self.pkt).data, data.len());
            let r = ff::avcodec_send_packet(self.ctx, self.pkt);
            ff::av_packet_unref(self.pkt);
            if r < 0 && r != EAGAIN {
                warn!("avcodec_send_packet: {}", av_err(r));
            }
            ff::av_frame_unref(self.frame);
            let r = ff::avcodec_receive_frame(self.ctx, self.frame);
            if r == EAGAIN || r == ff::AVERROR_EOF {
                return Ok(None);
            }
            if r < 0 {
                bail!("avcodec_receive_frame: {}", av_err(r));
            }
            let mut f = self.frame;
            if !(*f).hw_frames_ctx.is_null() {
                ff::av_frame_unref(self.sw);
                let r = ff::av_hwframe_transfer_data(self.sw, f, 0);
                if r < 0 {
                    bail!("av_hwframe_transfer_data: {}", av_err(r));
                }
                f = self.sw;
            }
            Ok(Some(self.to_rgba(&*f)?))
        }
    }

    fn to_rgba(&mut self, f: &ff::AVFrame) -> Result<Rgba> {
        let (w, h) = (f.width as usize, f.height as usize);
        unsafe {
            self.sws = ff::sws_getCachedContext(
                self.sws,
                f.width,
                f.height,
                std::mem::transmute::<i32, ff::AVPixelFormat>(f.format),
                f.width,
                f.height,
                ff::AVPixelFormat::AV_PIX_FMT_RGBA,
                ff::SwsFlags::SWS_FAST_BILINEAR as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            anyhow::ensure!(!self.sws.is_null(), "sws_getCachedContext");
            let mut px = vec![0u8; w * h * 4];
            let dst = [px.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()];
            let stride = [(w * 4) as i32, 0, 0, 0];
            ff::sws_scale(self.sws, f.data.as_ptr() as *const *const u8, f.linesize.as_ptr(), 0, f.height, dst.as_ptr(), stride.as_ptr());
            Ok(Rgba { w, h, px })
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe {
            ff::sws_freeContext(self.sws);
            ff::avcodec_free_context(&mut self.ctx);
            ff::av_packet_free(&mut self.pkt);
            ff::av_frame_free(&mut self.frame);
            ff::av_frame_free(&mut self.sw);
        }
    }
}
