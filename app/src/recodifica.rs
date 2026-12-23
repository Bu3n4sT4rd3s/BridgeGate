//! Junta trozos de vídeo de distinto tamaño (o códec) en uno solo: se descomprimen, se llevan al
//! tamaño del mayor y se vuelven a comprimir en H.264. Por CPU y con pocos hilos: se hace mientras
//! se juega, y tarda unos segundos.

use crate::clip::{Format, Frame, Part};
use anyhow::{Result, bail, ensure};
use ffmpeg_sys_next as ff;
use std::ffi::CString;

const TB: ff::AVRational = ff::AVRational { num: 1, den: 1_000_000 };
const YUV: ff::AVPixelFormat = ff::AVPixelFormat::AV_PIX_FMT_YUV420P;

fn threads() -> i32 {
    std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4) as i32
}

/// El mayor de los tamaños (par, que lo exige 4:2:0).
fn target(parts: &[Part]) -> (u32, u32) {
    let (w, h) = parts.iter().map(|p| p.0.size).max_by_key(|s| s.0 as u64 * s.1 as u64).unwrap_or_default();
    (w & !1, h & !1)
}

/// Dónde va una imagen `src` dentro de `dst`: (x, y, ancho, alto), sin deformarla. Una diferencia
/// de proporción de menos del 2 % (856x480 frente a 1280x720) se estira: no se nota y evita bandas.
fn fit(src: (u32, u32), dst: (u32, u32)) -> (u32, u32, u32, u32) {
    let (a, b) = (src.0 as f64 / src.1 as f64, dst.0 as f64 / dst.1 as f64);
    if (a / b - 1.0).abs() < 0.02 {
        return (0, 0, dst.0, dst.1);
    }
    let k = (dst.0 as f64 / src.0 as f64).min(dst.1 as f64 / src.1 as f64);
    let even = |v: f64, max: u32| ((v.round() as u32) & !1).clamp(2, max);
    let (w, h) = (even(src.0 as f64 * k, dst.0), even(src.1 as f64 * k, dst.1));
    (((dst.0 - w) / 2) & !1, ((dst.1 - h) / 2) & !1, w, h)
}

pub fn unify(parts: &[Part]) -> Result<(Format, Vec<Frame>)> {
    let size = target(parts);
    ensure!(size.0 >= 16 && size.1 >= 16, "tamaño {}x{}", size.0, size.1);
    let mut scaler = Scaler { sws: std::ptr::null_mut(), out: Pic::new(size)?, size };
    let mut enc: Option<Enc> = None;
    let mut out = Vec::new();
    let mut last = i64::MIN;
    for (fmt, frames) in parts {
        let mut dec = Dec::open(&fmt.codec)?;
        let mut each = |f: *mut ff::AVFrame| -> Result<()> {
            unsafe {
                let t = (*f).pts;
                if t <= last {
                    return Ok(());
                }
                last = t;
                let p = scaler.run(f)?;
                if enc.is_none() {
                    enc = Some(Enc::open(None, size, Some(f))?);
                }
                (*p).pts = t;
                (*p).pict_type = ff::AVPictureType::AV_PICTURE_TYPE_NONE;
                (*p).flags &= !(ff::AV_FRAME_FLAG_KEY as i32);
                enc.as_mut().unwrap().send(p, &mut out)
            }
        };
        for f in frames {
            dec.send(Some(f), &mut each)?;
        }
        dec.send(None, &mut each)?;
    }
    let Some(mut enc) = enc else { bail!("ninguna imagen se pudo descomprimir") };
    enc.send(std::ptr::null_mut(), &mut out)?;
    ensure!(out.first().is_some_and(|f| f.1), "el vídeo no empieza en un fotograma completo");
    Ok((Format { codec: "h264".into(), size }, out))
}

/// Imagen YUV 4:2:0 propia.
struct Pic(*mut ff::AVFrame);

impl Pic {
    fn new(size: (u32, u32)) -> Result<Self> {
        unsafe {
            let p = Pic(ff::av_frame_alloc());
            ensure!(!p.0.is_null(), "sin memoria");
            (*p.0).format = YUV as i32;
            (*p.0).width = size.0 as i32;
            (*p.0).height = size.1 as i32;
            ensure!(ff::av_frame_get_buffer(p.0, 0) >= 0, "sin memoria");
            Ok(p)
        }
    }

    /// Todo negro (rango limitado, el que usa el PC2).
    unsafe fn black(&self) {
        unsafe {
            let f = &*self.0;
            for (i, v) in [(0usize, 16u8), (1, 128), (2, 128)] {
                let h = if i == 0 { f.height } else { (f.height + 1) / 2 } as usize;
                std::ptr::write_bytes(f.data[i], v, f.linesize[i] as usize * h);
            }
        }
    }
}

impl Drop for Pic {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.0) }
    }
}

struct Scaler {
    sws: *mut ff::SwsContext,
    out: Pic,
    size: (u32, u32),
}

impl Scaler {
    /// La imagen al tamaño final (la misma, si ya lo tiene).
    unsafe fn run(&mut self, f: *mut ff::AVFrame) -> Result<*mut ff::AVFrame> {
        unsafe {
            let src = ((*f).width as u32, (*f).height as u32);
            if src == self.size && (*f).format == YUV as i32 {
                return Ok(f);
            }
            let o = self.out.0;
            // (el codificador puede seguir leyendo la anterior)
            ensure!(ff::av_frame_make_writable(o) >= 0, "sin memoria");
            let (x, y, w, h) = fit(src, self.size);
            if (w, h) != self.size {
                self.out.black();
            }
            let sfmt: ff::AVPixelFormat = std::mem::transmute((*f).format);
            self.sws = ff::sws_getCachedContext(self.sws, src.0 as i32, src.1 as i32, sfmt, w as i32, h as i32, YUV, ff::SwsFlags::SWS_BICUBIC as i32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            ensure!(!self.sws.is_null(), "sws_getCachedContext");
            let mut dst = (*o).data;
            for (i, d) in dst.iter_mut().enumerate().take(3) {
                let s = if i == 0 { 1 } else { 2 };
                *d = d.add((y / s) as usize * (*o).linesize[i] as usize + (x / s) as usize);
            }
            ff::sws_scale(self.sws, (*f).data.as_ptr() as *const *const u8, (*f).linesize.as_ptr(), 0, src.1 as i32, dst.as_ptr(), (*o).linesize.as_ptr());
            Ok(o)
        }
    }
}

impl Drop for Scaler {
    fn drop(&mut self) {
        unsafe { ff::sws_freeContext(self.sws) }
    }
}

/// Un paquete y un contexto de FFmpeg (se sueltan solos).
struct Ctx {
    c: *mut ff::AVCodecContext,
    pkt: *mut ff::AVPacket,
}

impl Ctx {
    unsafe fn new(codec: *const ff::AVCodec) -> Result<Self> {
        unsafe {
            let c = Ctx { c: ff::avcodec_alloc_context3(codec), pkt: ff::av_packet_alloc() };
            ensure!(!c.c.is_null() && !c.pkt.is_null(), "sin memoria");
            Ok(c)
        }
    }
}

impl Drop for Ctx {
    fn drop(&mut self) {
        unsafe {
            ff::avcodec_free_context(&mut self.c);
            ff::av_packet_free(&mut self.pkt);
        }
    }
}

struct Dec {
    x: Ctx,
    frame: *mut ff::AVFrame,
}

impl Dec {
    fn open(codec: &str) -> Result<Self> {
        let id = match codec {
            "hevc" => ff::AVCodecID::AV_CODEC_ID_HEVC,
            "h264" => ff::AVCodecID::AV_CODEC_ID_H264,
            _ => bail!("códec {codec}"),
        };
        unsafe {
            let d = ff::avcodec_find_decoder(id);
            ensure!(!d.is_null(), "sin decodificador {codec}");
            let x = Ctx::new(d)?;
            (*x.c).pkt_timebase = TB;
            (*x.c).thread_count = threads();
            ensure!(ff::avcodec_open2(x.c, d, std::ptr::null_mut()) >= 0, "no se pudo abrir el decodificador {codec}");
            Ok(Dec { x, frame: ff::av_frame_alloc() })
        }
    }

    /// Mete un fotograma (None = no hay más) y pasa a `each` las imágenes que salgan.
    fn send(&mut self, f: Option<&Frame>, each: &mut dyn FnMut(*mut ff::AVFrame) -> Result<()>) -> Result<()> {
        unsafe {
            let pkt = self.x.pkt;
            match f {
                Some((t, key, d)) => {
                    ensure!(ff::av_new_packet(pkt, d.len() as i32) >= 0, "sin memoria");
                    std::ptr::copy_nonoverlapping(d.as_ptr(), (*pkt).data, d.len());
                    (*pkt).pts = *t;
                    (*pkt).dts = *t;
                    if *key {
                        (*pkt).flags |= ff::AV_PKT_FLAG_KEY as i32;
                    }
                    // (uno estropeado no para el clip)
                    ff::avcodec_send_packet(self.x.c, pkt);
                    ff::av_packet_unref(pkt);
                }
                None => {
                    ff::avcodec_send_packet(self.x.c, std::ptr::null());
                }
            }
            while ff::avcodec_receive_frame(self.x.c, self.frame) >= 0 {
                let r = each(self.frame);
                ff::av_frame_unref(self.frame);
                r?;
            }
            Ok(())
        }
    }
}

impl Drop for Dec {
    fn drop(&mut self) {
        unsafe { ff::av_frame_free(&mut self.frame) }
    }
}

struct Enc(Ctx);

impl Enc {
    /// `like`: de dónde copiar el rango y los colores.
    fn open(only: Option<&str>, size: (u32, u32), like: Option<*mut ff::AVFrame>) -> Result<Self> {
        for name in only.map_or(vec!["libx264", "h264_videotoolbox", "h264_mf"], |n| vec![n]) {
            unsafe {
                let e = ff::avcodec_find_encoder_by_name(CString::new(name)?.as_ptr());
                if e.is_null() {
                    continue;
                }
                let x = Ctx::new(e)?;
                let c = &mut *x.c;
                c.width = size.0 as i32;
                c.height = size.1 as i32;
                c.pix_fmt = YUV;
                c.time_base = TB;
                c.framerate = ff::AVRational { num: 60, den: 1 };
                c.gop_size = 120;
                c.max_b_frames = 0;
                c.thread_count = threads();
                if let Some(f) = like {
                    c.color_range = (*f).color_range;
                    c.colorspace = (*f).colorspace;
                    c.color_primaries = (*f).color_primaries;
                    c.color_trc = (*f).color_trc;
                }
                let mut opts = std::ptr::null_mut();
                if name.starts_with("lib") {
                    for (k, v) in [("preset", "veryfast"), ("crf", "20")] {
                        ff::av_dict_set(&mut opts, CString::new(k)?.as_ptr(), CString::new(v)?.as_ptr(), 0);
                    }
                } else {
                    c.bit_rate = (size.0 as i64 * size.1 as i64 * 8).max(2_000_000);
                }
                let r = ff::avcodec_open2(x.c, e, &mut opts);
                ff::av_dict_free(&mut opts);
                if r >= 0 {
                    return Ok(Enc(x));
                }
            }
        }
        bail!("ningún codificador H.264 disponible")
    }

    /// Mete una imagen (nula = no hay más) y guarda los fotogramas que salgan.
    fn send(&mut self, f: *mut ff::AVFrame, out: &mut Vec<Frame>) -> Result<()> {
        unsafe {
            ensure!(ff::avcodec_send_frame(self.0.c, f) >= 0, "avcodec_send_frame");
            let p = self.0.pkt;
            while ff::avcodec_receive_packet(self.0.c, p) >= 0 {
                out.push(((*p).pts, (*p).flags & ff::AV_PKT_FLAG_KEY as i32 != 0, std::slice::from_raw_parts((*p).data, (*p).size as usize).to_vec()));
                ff::av_packet_unref(p);
            }
            Ok(())
        }
    }
}

/// (pruebas) `n` imágenes a 30 fps comprimidas con `enc`, desde el instante `t0`.
#[cfg(test)]
pub fn sample(enc: &str, size: (u32, u32), n: i64, t0: i64) -> Result<Vec<Frame>> {
    let (mut e, mut out) = (Enc::open(Some(enc), size, None)?, Vec::new());
    for i in 0..n {
        let p = Pic::new(size)?;
        unsafe {
            p.black();
            let f = &*p.0;
            for y in 0..size.1 as usize {
                for x in 0..size.0 as usize {
                    *f.data[0].add(y * f.linesize[0] as usize + x) = (16 + (x * 200 / size.0 as usize + y / 8 + i as usize * 3) % 220) as u8;
                }
            }
            (*p.0).pts = t0 + i * 1_000_000 / 30;
        }
        e.send(p.0, &mut out)?;
    }
    e.send(std::ptr::null_mut(), &mut out)?;
    Ok(out)
}

/// (pruebas) Tamaño e imágenes que salen de verdad al descomprimir un MP4.
#[cfg(test)]
pub fn probe(path: &std::path::Path) -> Result<((u32, u32), usize)> {
    unsafe {
        let mut fc = std::ptr::null_mut();
        ensure!(ff::avformat_open_input(&mut fc, CString::new(path.to_string_lossy().as_bytes())?.as_ptr(), std::ptr::null(), std::ptr::null_mut()) >= 0, "no se abre");
        ensure!(ff::avformat_find_stream_info(fc, std::ptr::null_mut()) >= 0, "sin información");
        let st = *(*fc).streams;
        let d = ff::avcodec_find_decoder((*(*st).codecpar).codec_id);
        let x = Ctx::new(d)?;
        ff::avcodec_parameters_to_context(x.c, (*st).codecpar);
        ensure!(ff::avcodec_open2(x.c, d, std::ptr::null_mut()) >= 0, "no se decodifica");
        let (mut size, mut n) = ((0, 0), 0);
        let mut f = ff::av_frame_alloc();
        let mut more = true;
        while more {
            more = ff::av_read_frame(fc, x.pkt) >= 0;
            if more && (*x.pkt).stream_index != 0 {
                ff::av_packet_unref(x.pkt);
                continue;
            }
            ff::avcodec_send_packet(x.c, if more { x.pkt } else { std::ptr::null() });
            ff::av_packet_unref(x.pkt);
            while ff::avcodec_receive_frame(x.c, f) >= 0 {
                size = ((*f).width as u32, (*f).height as u32);
                n += 1;
            }
        }
        ff::av_frame_free(&mut f);
        ff::avformat_close_input(&mut fc);
        Ok((size, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encaje() {
        assert_eq!(fit((856, 480), (1280, 720)), (0, 0, 1280, 720)); // casi 16:9: se estira
        assert_eq!(fit((320, 240), (640, 360)), (80, 0, 480, 360)); // 4:3: bandas a los lados
        assert_eq!(fit((1280, 548), (1280, 720)), (0, 86, 1280, 548)); // 21:9: arriba y abajo
    }

    /// Con vídeo de verdad: PUENTE_TROZOS=a.h265,b.h265… (HEVC Annex B) y PUENTE_JUNTO=salida.h264.
    #[test]
    #[ignore = "necesita archivos"]
    fn de_verdad() {
        let mut parts = Vec::new();
        let mut t = 0;
        for f in std::env::var("PUENTE_TROZOS").unwrap().split(',') {
            unsafe {
                let mut fc = std::ptr::null_mut();
                assert!(ff::avformat_open_input(&mut fc, CString::new(f).unwrap().as_ptr(), std::ptr::null(), std::ptr::null_mut()) >= 0);
                ff::avformat_find_stream_info(fc, std::ptr::null_mut());
                let par = (**(*fc).streams).codecpar;
                let size = ((*par).width as u32, (*par).height as u32);
                let mut pkt = ff::av_packet_alloc();
                let mut v = Vec::new();
                while ff::av_read_frame(fc, pkt) >= 0 {
                    v.push((t, (*pkt).flags & ff::AV_PKT_FLAG_KEY as i32 != 0, std::slice::from_raw_parts((*pkt).data, (*pkt).size as usize).to_vec()));
                    t += 1_000_000 / 30;
                    ff::av_packet_unref(pkt);
                }
                ff::av_packet_free(&mut pkt);
                ff::avformat_close_input(&mut fc);
                println!("{f}: {size:?}, {} fotogramas", v.len());
                parts.push((Format { codec: "hevc".into(), size }, v));
            }
        }
        let n: usize = parts.iter().map(|p| p.1.len()).sum();
        let t0 = std::time::Instant::now();
        let (fmt, out) = unify(&parts).unwrap();
        println!("{n} → {} fotogramas, {:?}, {} KB, {:.1} s", out.len(), fmt.size, out.iter().map(|f| f.2.len()).sum::<usize>() / 1024, t0.elapsed().as_secs_f32());
        std::fs::write(std::env::var("PUENTE_JUNTO").unwrap(), out.iter().flat_map(|f| f.2.clone()).collect::<Vec<u8>>()).unwrap();
    }
}
