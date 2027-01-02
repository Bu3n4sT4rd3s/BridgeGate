//! Codificación por hardware con FFmpeg (NVENC / AMF / QuickSync / Media Foundation) a partir de
//! texturas D3D11, sin pasar por la CPU. Si ninguna GPU sirve, codificación por software.

use super::{AVERROR_EAGAIN, HwDevice, av_err};
use anyhow::{Result, bail};
use ffmpeg_sys_next as ff;
use std::ffi::CString;
use tracing::{info, warn};
use windows::{Win32::Graphics::Direct3D11::*, core::Interface};

pub struct EncodedPacket {
    pub data: Vec<u8>,
    pub key: bool,
}

pub struct Encoder {
    ctx: *mut ff::AVCodecContext,
    frames: *mut ff::AVBufferRef,
    pkt: *mut ff::AVPacket,
    pts: i64,
    /// Cuánto avanza el reloj del codificador por frame (2 si se envían la mitad de FPS: así el
    /// control de tasa reparte el mismo bitrate entre menos frames).
    pub pts_step: i64,
    /// El codificador no acepta texturas D3D11: hay que bajar el frame a memoria (software).
    download: bool,
    pub name: String,
    pub codec: String,
    /// NVENC directo (sin FFmpeg): ver nvenc.rs.
    nv: Option<Box<super::nvenc::NvEnc>>,
}

unsafe impl Send for Encoder {}

/// Superficie NV12 de la GPU donde se escribe el siguiente frame a codificar.
pub struct Surface {
    pub frame: *mut ff::AVFrame,
    pub texture: ID3D11Texture2D,
    pub slice: u32,
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.frame) }
    }
}

fn candidates(codec: &str) -> &'static [&'static str] {
    match codec {
        "hevc" => &["hevc_nvenc", "hevc_amf", "hevc_qsv", "hevc_mf"],
        "av1" => &["av1_nvenc", "av1_amf", "av1_qsv", "av1_mf"],
        _ => &["h264_nvenc", "h264_amf", "h264_qsv", "h264_mf", "libx264"],
    }
}

fn is_software(name: &str) -> bool {
    name.starts_with("lib")
}

/// Ajustes de mínima latencia por familia de codificador (se ignoran los que no existan).
fn low_latency_opts(name: &str) -> &'static [(&'static str, &'static str)] {
    if name.ends_with("_nvenc") {
        &[("preset", "p1"), ("tune", "ull"), ("zerolatency", "1"), ("rc", "cbr"), ("delay", "0"), ("forced-idr", "1"), ("b_ref_mode", "disabled"),
          // AQ espacial: reparte mejor los bits → menos bloques en zonas oscuras y detalles pequeños.
          ("spatial-aq", "1"), ("aq-strength", "8")]
    } else if name.ends_with("_amf") {
        &[("usage", "ultralowlatency"), ("quality", "speed"), ("rc", "cbr"), ("latency", "1"), ("enforce_hrd", "1"), ("header_insertion_mode", "idr"), ("forced_idr", "1"), ("vbaq", "1")]
    } else if name.ends_with("_qsv") {
        &[("preset", "veryfast"), ("async_depth", "1"), ("low_delay_brc", "1"), ("look_ahead", "0"), ("forced_idr", "1")]
    } else if name.ends_with("_mf") {
        &[("rate_control", "cbr"), ("scenario", "display_remoting"), ("hw_encoding", "1")]
    } else {
        &[("preset", "ultrafast"), ("tune", "zerolatency")]
    }
}

impl Encoder {
    /// Con GPU (`hw`) o, si no hay, por CPU.
    pub fn open_any(hw: Option<&HwDevice>, codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        match hw {
            Some(hw) => Self::open(hw, codec, size, fps, kbps),
            None => Self::open_cpu(codec, size, fps, kbps),
        }
    }

    /// Sin GPU de vídeo: codificador por software con frames NV12 en memoria.
    pub fn open_cpu(codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        let names: &[&str] = match codec {
            "h264" => &["libx264", "h264_mf"],
            _ => bail!("sin GPU solo hay H.264"),
        };
        let mut errors = Vec::new();
        for name in names {
            let fake = HwDevice { buf: std::ptr::null_mut() };
            let r = unsafe { Self::try_open(&fake, std::ptr::null_mut(), name, codec, size, fps, kbps, true) };
            std::mem::forget(fake); // (no es un dispositivo de verdad: no se libera)
            match r {
                Ok(e) => {
                    info!("codificador: {name} (CPU) {}x{} {fps} fps {kbps} kbps", size.0, size.1);
                    return Ok(e);
                }
                Err(e) => errors.push(format!("{name}: {e:#}")),
            }
        }
        bail!("ningún codificador por CPU:\n  {}", errors.join("\n  "))
    }

    /// Codifica un frame NV12 en memoria (ruta CPU). El frame sigue siendo de quien llama.
    pub fn encode_frame(&mut self, frame: *mut ff::AVFrame, force_key: bool) -> Result<Vec<EncodedPacket>> {
        unsafe {
            (*frame).pts = self.pts;
            self.pts += self.pts_step;
            (*frame).pict_type = if force_key { ff::AVPictureType::AV_PICTURE_TYPE_I } else { ff::AVPictureType::AV_PICTURE_TYPE_NONE };
            if force_key {
                (*frame).flags |= ff::AV_FRAME_FLAG_KEY as i32;
            } else {
                (*frame).flags &= !(ff::AV_FRAME_FLAG_KEY as i32);
            }
            let r = ff::avcodec_send_frame(self.ctx, frame);
            if r < 0 && r != AVERROR_EAGAIN {
                bail!("avcodec_send_frame: {}", av_err(r));
            }
            self.receive()
        }
    }

    unsafe fn receive(&mut self) -> Result<Vec<EncodedPacket>> {
        let mut out = Vec::new();
        unsafe {
            loop {
                let r = ff::avcodec_receive_packet(self.ctx, self.pkt);
                if r == AVERROR_EAGAIN || r == ff::AVERROR_EOF {
                    break;
                }
                if r < 0 {
                    warn!("avcodec_receive_packet: {}", av_err(r));
                    break;
                }
                let p = &*self.pkt;
                out.push(EncodedPacket { data: std::slice::from_raw_parts(p.data, p.size as usize).to_vec(), key: p.flags & ff::AV_PKT_FLAG_KEY as i32 != 0 });
                ff::av_packet_unref(self.pkt);
            }
        }
        Ok(out)
    }

    /// Prueba los codificadores en orden y se queda con el primero que abra.
    pub fn open(hw: &HwDevice, codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        let frames = unsafe { make_frames(hw, size)? };
        let r = Self::open_with(hw, frames, codec, size, fps, kbps);
        let mut f = frames;
        unsafe { ff::av_buffer_unref(&mut f) }; // cada codificador abierto guarda su propia referencia
        r
    }

    /// Como `open`, pero sin NVENC directo (para el esqueleto: si fallara, no debe dejar marcado
    /// NVENC directo como roto para el vídeo principal).
    pub fn open_ffmpeg(hw: &HwDevice, codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        let frames = unsafe { make_frames(hw, size)? };
        let r = Self::open_with_opts(hw, frames, codec, size, fps, kbps, false);
        let mut f = frames;
        unsafe { ff::av_buffer_unref(&mut f) };
        r
    }

    fn open_with(hw: &HwDevice, frames: *mut ff::AVBufferRef, codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        Self::open_with_opts(hw, frames, codec, size, fps, kbps, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn open_with_opts(hw: &HwDevice, frames: *mut ff::AVBufferRef, codec: &str, size: (u32, u32), fps: u32, kbps: u32, direct: bool) -> Result<Self> {
        let mut errors = Vec::new();
        // Primero NVENC directo (recupera pérdidas sin keyframe y no exige el driver más nuevo);
        // en cualquier otra gráfica falla al momento (no hay nvEncodeAPI64.dll) y se sigue con FFmpeg.
        let dev = hw.d3d_device_raw();
        if direct && !dev.is_null() && !frames.is_null() {
            match super::nvenc::NvEnc::open(dev, codec, size, fps, kbps) {
                Ok(nv) => {
                    info!("codificador: NVENC directo ({codec}) {}x{} {fps} fps {kbps} kbps", size.0, size.1);
                    return Ok(Self {
                        ctx: std::ptr::null_mut(),
                        frames: unsafe { ff::av_buffer_ref(frames) },
                        pkt: unsafe { ff::av_packet_alloc() },
                        pts: 0,
                        pts_step: 1,
                        download: false,
                        name: format!("{codec}_nvenc_directo"),
                        codec: codec.to_string(),
                        nv: Some(Box::new(nv)),
                    });
                }
                Err(e) => errors.push(format!("NVENC directo: {e:#}")),
            }
        }
        for name in candidates(codec) {
            // Primero con texturas de GPU; si el codificador no las acepta, con memoria de sistema.
            let modes: &[bool] = if is_software(name) { &[true] } else { &[false, true] };
            for &download in modes {
                match unsafe { Self::try_open(hw, frames, name, codec, size, fps, kbps, download) } {
                    Ok(e) => {
                        info!("codificador: {name} ({}) {}x{} {fps} fps {kbps} kbps", if download { "memoria" } else { "GPU" }, size.0, size.1);
                        return Ok(e);
                    }
                    Err(e) => errors.push(format!("{name}{}: {e:#}", if download { " (memoria)" } else { "" })),
                }
            }
        }
        bail!("ningún codificador {codec} disponible:\n  {}", errors.join("\n  "))
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn try_open(
        hw: &HwDevice,
        frames: *mut ff::AVBufferRef,
        name: &str,
        codec: &str,
        size: (u32, u32),
        fps: u32,
        kbps: u32,
        download: bool,
    ) -> Result<Self> {
        unsafe {
            let cname = CString::new(name)?;
            let enc = ff::avcodec_find_encoder_by_name(cname.as_ptr());
            if enc.is_null() {
                bail!("no incluido en esta build de FFmpeg");
            }
            let frames = if frames.is_null() { frames } else { ff::av_buffer_ref(frames) };
            let ctx = ff::avcodec_alloc_context3(enc);
            let c = &mut *ctx;
            c.width = size.0 as i32;
            c.height = size.1 as i32;
            c.time_base = ff::AVRational { num: 1, den: fps as i32 };
            c.framerate = ff::AVRational { num: fps as i32, den: 1 };
            c.bit_rate = kbps as i64 * 1000;
            c.rc_max_rate = c.bit_rate;
            // VBV de ~1 frame: ningún frame puede "atascar" la red con un pico de tamaño.
            c.rc_buffer_size = (c.bit_rate / fps as i64) as i32;
            if name.ends_with("_qsv") {
                c.rc_buffer_size *= qsv_vbv(codec, size, fps, kbps);
            }
            c.gop_size = (fps * 10) as i32;
            c.max_b_frames = 0;
            c.flags |= ff::AV_CODEC_FLAG_LOW_DELAY as i32;
            c.color_range = ff::AVColorRange::AVCOL_RANGE_MPEG;
            c.colorspace = ff::AVColorSpace::AVCOL_SPC_BT709;
            c.color_primaries = ff::AVColorPrimaries::AVCOL_PRI_BT709;
            c.color_trc = ff::AVColorTransferCharacteristic::AVCOL_TRC_BT709;
            if download {
                c.pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_NV12;
                if is_software(name) {
                    c.thread_count = 4;
                }
            } else {
                c.pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_D3D11;
                c.sw_pix_fmt = ff::AVPixelFormat::AV_PIX_FMT_NV12;
                if frames.is_null() || hw.buf.is_null() {
                    bail!("sin superficies de GPU");
                }
                c.hw_frames_ctx = ff::av_buffer_ref(frames);
                c.hw_device_ctx = ff::av_buffer_ref(hw.buf);
            }
            for (k, v) in low_latency_opts(name) {
                let (k, v) = (CString::new(*k)?, CString::new(*v)?);
                ff::av_opt_set(c.priv_data, k.as_ptr(), v.as_ptr(), 0);
            }
            let r = ff::avcodec_open2(ctx, enc, std::ptr::null_mut());
            if r < 0 {
                let mut cx = ctx;
                ff::avcodec_free_context(&mut cx);
                let mut f = frames;
                if !f.is_null() {
                    ff::av_buffer_unref(&mut f);
                }
                bail!("avcodec_open2: {}", av_err(r));
            }
            Ok(Self {
                ctx,
                frames,
                pkt: ff::av_packet_alloc(),
                pts: 0,
                pts_step: 1,
                download,
                name: name.to_string(),
                codec: codec.to_string(),
                nv: None,
            })
        }
    }

    /// Cambia el bitrate en caliente. Devuelve `false` si este codificador no lo admite (hay que
    /// reabrirlo). NVENC y libx264 lo aplican en el siguiente frame sin keyframe. QSV no: al subirlo
    /// fallaba «Error during resetting: incompatible video parameters» y se cortaba la sesión.
    pub fn set_bitrate(&mut self, kbps: u32, fps: u32) -> bool {
        if let Some(nv) = &mut self.nv {
            return nv.set_bitrate(kbps);
        }
        let dynamic = self.name.ends_with("_nvenc") || self.name.starts_with("libx26");
        if !dynamic {
            return false;
        }
        unsafe {
            let c = &mut *self.ctx;
            c.bit_rate = kbps as i64 * 1000;
            c.rc_max_rate = c.bit_rate;
            c.rc_buffer_size = (c.bit_rate / fps.max(1) as i64) as i32;
        }
        true
    }

    /// Cuánto puede pesar una imagen, en veces la media (solo NVENC directo).
    pub fn set_vbv(&mut self, frames: f32) {
        if let Some(nv) = &mut self.nv {
            nv.set_vbv(frames);
        }
    }

    /// Pide una superficie libre del pool para escribir el siguiente frame.
    pub fn surface(&mut self) -> Result<Surface> {
        unsafe {
            let mut frame = ff::av_frame_alloc();
            let r = ff::av_hwframe_get_buffer(self.frames, frame, 0);
            if r < 0 {
                ff::av_frame_free(&mut frame);
                bail!("av_hwframe_get_buffer: {}", av_err(r));
            }
            let raw = (*frame).data[0] as *mut std::ffi::c_void;
            let texture = ID3D11Texture2D::from_raw_borrowed(&raw).unwrap().clone();
            let slice = (*frame).data[1] as usize as u32;
            Ok(Surface { frame, texture, slice })
        }
    }

    /// Codifica la superficie (ya rellenada) y devuelve los paquetes listos.
    pub fn encode(&mut self, surface: Surface, force_key: bool) -> Result<Vec<EncodedPacket>> {
        if let Some(nv) = &mut self.nv {
            nv.set_rate_div(self.pts_step.max(1) as u32);
            let (data, key) = nv.encode(&surface.texture, surface.slice, force_key).inspect_err(|e| {
                warn!("NVENC directo: {e:#} → se vuelve a FFmpeg");
                super::nvenc::FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
            })?;
            drop(surface); // (después de codificar: la textura vuelve al pool)
            return Ok(vec![EncodedPacket { data, key }]);
        }
        unsafe {
            let mut sw: *mut ff::AVFrame = std::ptr::null_mut();
            let input = if self.download {
                sw = ff::av_frame_alloc();
                let r = ff::av_hwframe_transfer_data(sw, surface.frame, 0);
                if r < 0 {
                    ff::av_frame_free(&mut sw);
                    bail!("av_hwframe_transfer_data: {}", av_err(r));
                }
                sw
            } else {
                surface.frame
            };
            (*input).pts = self.pts;
            self.pts += self.pts_step;
            if force_key {
                (*input).pict_type = ff::AVPictureType::AV_PICTURE_TYPE_I;
                (*input).flags |= ff::AV_FRAME_FLAG_KEY as i32;
            } else {
                (*input).pict_type = ff::AVPictureType::AV_PICTURE_TYPE_NONE;
            }
            let r = ff::avcodec_send_frame(self.ctx, input);
            if !sw.is_null() {
                ff::av_frame_free(&mut sw);
            }
            drop(surface);
            if r < 0 && r != AVERROR_EAGAIN {
                bail!("avcodec_send_frame: {}", av_err(r));
            }
            let mut out = Vec::new();
            loop {
                let r = ff::avcodec_receive_packet(self.ctx, self.pkt);
                if r == AVERROR_EAGAIN || r == ff::AVERROR_EOF {
                    break;
                }
                if r < 0 {
                    warn!("avcodec_receive_packet: {}", av_err(r));
                    break;
                }
                let p = &*self.pkt;
                let data = std::slice::from_raw_parts(p.data, p.size as usize);
                out.push(EncodedPacket {
                    data: if self.name.ends_with("_qsv") { strip_filler(data, self.codec == "hevc") } else { data.to_vec() },
                    key: p.flags & ff::AV_PKT_FLAG_KEY as i32 != 0,
                });
                ff::av_packet_unref(self.pkt);
            }
            Ok(out)
        }
    }
}

/// Reserva de tamaño de Intel, en imágenes. Con una sola (como las demás gráficas) y poca velocidad,
/// H.264 se salta todos los cambios (la imagen se congela) y HEVC da error en los cambios bruscos.
/// Medido en una UHD 620: con 6 no pasa, salvo H.264 con muy pocos bits por punto, que pide 10.
fn qsv_vbv(codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> i32 {
    let per_pixel = kbps as f32 * 1000.0 / (size.0 * size.1 * fps.max(1)) as f32;
    if codec == "h264" && per_pixel < 0.045 { 10 } else { 6 }
}

/// Quita el relleno de un flujo Annex B (H.264 o HEVC). Intel rellena cada imagen hasta llegar a la
/// tasa pedida, aunque la imagen esté quieta: unidades de relleno y ceros al final de la última. Los
/// decodificadores lo ignoran, así que no hace falta mandarlo.
fn strip_filler(data: &[u8], hevc: bool) -> Vec<u8> {
    // principio de cada unidad: (código de inicio, primer byte)
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i + 2] > 1 {
            i += 3;
        } else if data[i..i + 3] == [0, 0, 1] {
            starts.push((if i > 0 && data[i - 1] == 0 { i - 1 } else { i }, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    if starts.first().is_none_or(|s| s.0 != 0) {
        return data.to_vec(); // no es Annex B: se deja como está
    }
    let mut out = Vec::with_capacity(data.len());
    for (k, &(start, body)) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).map_or(data.len(), |n| n.0);
        let Some(&head) = data.get(body) else { continue };
        let filler = if hevc { (head >> 1) & 0x3f == 38 } else { head & 0x1f == 12 };
        if filler {
            continue;
        }
        // (una unidad acaba siempre en un byte que no es cero; `00 00 03` al final es relleno)
        loop {
            if end > body + 2 && data[end - 1] == 0 {
                end -= 1;
            } else if end > body + 5 && data[end - 3..end] == [0, 0, 3] {
                end -= 3;
            } else {
                break;
            }
        }
        out.extend_from_slice(&data[start..end]);
    }
    if out.is_empty() { data.to_vec() } else { out }
}

/// Pool de superficies NV12 en la GPU (destino del conversor de color, entrada del codificador).
/// Se prueban varias configuraciones: no todos los drivers aceptan todas las combinaciones.
unsafe fn make_frames(hw: &HwDevice, size: (u32, u32)) -> Result<*mut ff::AVBufferRef> {
    let rt = D3D11_BIND_RENDER_TARGET.0 as u32;
    let srv = D3D11_BIND_SHADER_RESOURCE.0 as u32;
    // (BindFlags, tamaño inicial del pool: >0 = array de texturas, 0 = texturas sueltas bajo demanda)
    // (el array de 8 falla con E_INVALIDARG en la RTX 5070 Ti; las sueltas funcionan → primero)
    let configs = [(rt, 0, "RT, sueltas"), (rt, 8, "RT, array de 8"), (rt | srv, 0, "RT+SRV, sueltas"), (0, 0, "sin flags, sueltas")];
    let mut errors = Vec::new();
    for (bind, pool, label) in configs {
        unsafe {
            let frames = ff::av_hwframe_ctx_alloc(hw.buf);
            if frames.is_null() {
                bail!("av_hwframe_ctx_alloc");
            }
            let fc = (*frames).data as *mut ff::AVHWFramesContext;
            (*fc).format = ff::AVPixelFormat::AV_PIX_FMT_D3D11;
            (*fc).sw_format = ff::AVPixelFormat::AV_PIX_FMT_NV12;
            (*fc).width = size.0 as i32;
            (*fc).height = size.1 as i32;
            (*fc).initial_pool_size = pool;
            let d3d = (*fc).hwctx as *mut ff::AVD3D11VAFramesContext;
            (*d3d).BindFlags = bind;
            let r = ff::av_hwframe_ctx_init(frames);
            if r >= 0 {
                info!("superficies de codificación: NV12 {}x{} ({label})", size.0, size.1);
                return Ok(frames);
            }
            let mut f = frames;
            ff::av_buffer_unref(&mut f);
            errors.push(format!("{label}: {}", av_err(r)));
        }
    }
    bail!("no se pudieron crear superficies NV12 en la GPU:\n  {}", errors.join("\n  "))
}

impl Encoder {
    /// ¿Puede recuperar una pérdida sin keyframe? (NVENC directo con HEVC: en H.264 el
    /// decodificador rellena el hueco de frames y puede tirar la referencia buena)
    pub fn rfi(&self) -> bool {
        self.nv.as_ref().is_some_and(|n| n.hevc)
    }

    /// Cuántos frames atrás se puede recuperar sin keyframe.
    pub fn dpb(&self) -> u32 {
        self.nv.as_ref().map_or(0, |n| n.dpb)
    }

    /// Número interno del último frame codificado (para `invalidate`).
    pub fn last_ts(&self) -> u64 {
        self.nv.as_ref().map_or(0, |n| n.last_ts())
    }

    /// Ver `NvEnc::invalidate`.
    pub fn invalidate(&mut self, ts: &[u64]) -> bool {
        self.nv.as_mut().is_some_and(|n| n.invalidate(ts))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // (NVENC suelta sus texturas registradas antes de que se libere el pool)
        drop(self.nv.take());
        unsafe {
            ff::avcodec_free_context(&mut self.ctx);
            ff::av_buffer_unref(&mut self.frames);
            ff::av_packet_free(&mut self.pkt);
        }
    }
}

/// Ruta CPU: textura BGRA capturada → memoria → NV12 del tamaño del vídeo (swscale).
pub struct CpuConv {
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
    sws: *mut ff::SwsContext,
    frame: *mut ff::AVFrame,
    frame_size: (u32, u32),
}

unsafe impl Send for CpuConv {}

impl Default for CpuConv {
    fn default() -> Self {
        Self { staging: None, sws: std::ptr::null_mut(), frame: std::ptr::null_mut(), frame_size: (0, 0) }
    }
}

impl CpuConv {
    pub fn convert(&mut self, device: &ID3D11Device, ctx: &ID3D11DeviceContext, src: &ID3D11Texture2D, src_size: (u32, u32), out: (u32, u32)) -> Result<*mut ff::AVFrame> {
        use windows::Win32::Graphics::Dxgi::Common::*;
        unsafe {
            if self.staging.as_ref().is_none_or(|(_, s)| *s != src_size) {
                let mut sd = D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut sd);
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: src_size.0,
                    Height: src_size.1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: sd.Format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut t = None;
                device.CreateTexture2D(&desc, None, Some(&mut t))?;
                self.staging = Some((t.ok_or_else(|| anyhow::anyhow!("textura de lectura"))?, src_size));
            }
            if self.frame.is_null() || self.frame_size != out {
                if !self.frame.is_null() {
                    ff::av_frame_free(&mut self.frame);
                }
                self.frame = ff::av_frame_alloc();
                (*self.frame).format = ff::AVPixelFormat::AV_PIX_FMT_NV12 as i32;
                (*self.frame).width = out.0 as i32;
                (*self.frame).height = out.1 as i32;
                if ff::av_frame_get_buffer(self.frame, 32) < 0 {
                    bail!("av_frame_get_buffer");
                }
                self.frame_size = out;
            }
            let st = &self.staging.as_ref().unwrap().0;
            let bx = D3D11_BOX { left: 0, top: 0, front: 0, right: src_size.0, bottom: src_size.1, back: 1 };
            ctx.CopySubresourceRegion(st, 0, 0, 0, 0, src, 0, Some(&bx));
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            self.sws = ff::sws_getCachedContext(
                self.sws,
                src_size.0 as i32,
                src_size.1 as i32,
                ff::AVPixelFormat::AV_PIX_FMT_BGRA,
                out.0 as i32,
                out.1 as i32,
                ff::AVPixelFormat::AV_PIX_FMT_NV12,
                ff::SwsFlags::SWS_FAST_BILINEAR as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if self.sws.is_null() {
                ctx.Unmap(st, 0);
                bail!("sws_getCachedContext");
            }
            let _ = ff::av_frame_make_writable(self.frame);
            let src_data = [m.pData as *const u8, std::ptr::null(), std::ptr::null(), std::ptr::null()];
            let src_stride = [m.RowPitch as i32, 0, 0, 0];
            ff::sws_scale(self.sws, src_data.as_ptr(), src_stride.as_ptr(), 0, src_size.1 as i32, (*self.frame).data.as_ptr(), (*self.frame).linesize.as_ptr());
            ctx.Unmap(st, 0);
            Ok(self.frame)
        }
    }
}

impl Drop for CpuConv {
    fn drop(&mut self) {
        unsafe {
            ff::sws_freeContext(self.sws);
            if !self.frame.is_null() {
                ff::av_frame_free(&mut self.frame);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{qsv_vbv, strip_filler};

    #[test]
    fn margin() {
        assert_eq!(qsv_vbv("h264", (1280, 720), 60, 1500), 10);
        assert_eq!(qsv_vbv("h264", (1280, 720), 60, 8000), 6);
        assert_eq!(qsv_vbv("hevc", (1280, 720), 60, 1500), 6);
    }

    #[test]
    fn filler() {
        let slice = [0, 0, 0, 1, 0x65, 9, 8, 0, 0, 3, 1, 7, 0x80];
        // H.264: unidad 12 fuera, lo demás intacto (también los 00 00 03 de dentro)
        let mut d = slice.to_vec();
        d.extend([0, 0, 1, 12, 0xff, 0xff, 0xff, 0x80]);
        assert_eq!(strip_filler(&d, false), slice);
        // ceros del final
        let mut d = slice.to_vec();
        d.extend([0, 0, 3, 0, 0, 3]);
        assert_eq!(strip_filler(&d, false), slice);
        // HEVC: tipo 38
        let h = [0, 0, 0, 1, 0x02, 1, 5, 0x80];
        let mut d = h.to_vec();
        d.extend([0, 0, 0, 1, 38 << 1, 1, 0xff, 0x80]);
        d.extend([0, 0, 1, 0x02, 1, 6, 0x80]);
        let mut want = h.to_vec();
        want.extend([0, 0, 1, 0x02, 1, 6, 0x80]);
        assert_eq!(strip_filler(&d, true), want);
        // otra cosa: como está
        assert_eq!(strip_filler(&[1, 2, 3, 0, 0], false), [1, 2, 3, 0, 0]);
        assert_eq!(strip_filler(&slice, false), slice);
    }
}
