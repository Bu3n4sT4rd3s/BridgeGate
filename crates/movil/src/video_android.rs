//! Decodificador de vídeo de Android (MediaCodec del sistema: por hardware si el móvil lo tiene)
//! con la misma interfaz que el de la Vita: entra un fotograma H.264/HEVC (Annex B) y sale YUV
//! 4:2:0 planar (`Yuv`) que la GPU convierte al pintarlo.
use super::{Rgba, Yuv};
use anyhow::{Result, anyhow, bail};
use ndk::media::media_codec::{DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection};
use ndk::media::media_format::MediaFormat;
use std::time::Duration;

/// Formato de la salida (lo dice el decodificador al empezar y si cambia).
#[derive(Clone, Copy, Debug, Default)]
struct Salida {
    w: usize,
    h: usize,
    stride: usize,
    slice: usize,
    /// 19 = I420 (planar), 21 = NV12 (semiplanar); los demás se tratan como NV12.
    color: i32,
    crop: (usize, usize),
}

pub struct Decoder {
    pub hardware: bool,
    codec: MediaCodec,
    sal: Salida,
    pts: u64,
    avisado: bool,
    avisado_sal: bool,
    /// Disposición de la crominancia ya mirada para este formato (YUV flexible: I420 o NV12).
    mirado: bool,
}

// (MediaCodec se usa siempre desde el mismo hilo: el del vídeo)
unsafe impl Send for Decoder {}

/// ¿Hay decodificador para este códec en el móvil? (para pedirlo al otro PC)
pub fn soporta(codec: &str) -> bool {
    MediaCodec::from_decoder_type(mime(codec)).is_some()
}

fn mime(codec: &str) -> &'static str {
    match codec {
        "hevc" | "h265" => "video/hevc",
        "av1" => "video/av01",
        _ => "video/avc",
    }
}

impl Decoder {
    pub fn new(codec: &str) -> Result<Self> {
        let m = mime(codec);
        let c = MediaCodec::from_decoder_type(m).ok_or_else(|| anyhow!("el móvil no tiene decodificador {m}"))?;
        let mut f = MediaFormat::new();
        f.set_str("mime", m);
        // (el tamaño que se pide al PC; si el vídeo trae otro, el decodificador avisa con un cambio de formato)
        f.set_i32("width", crate::sesion::ANCHO as i32);
        f.set_i32("height", crate::sesion::ALTO as i32);
        // baja latencia (Android 11+) y prioridad de tiempo real
        f.set_i32("low-latency", 1);
        f.set_i32("priority", 0);
        // salida en memoria (ByteBuffer), YUV 4:2:0 flexible
        f.set_i32("color-format", 0x7F42_0888);
        c.configure(&f, None, MediaCodecDirection::Decoder).map_err(|e| anyhow!("configurar {m}: {e:?}"))?;
        c.start().map_err(|e| anyhow!("empezar {m}: {e:?}"))?;
        let name = c.name().unwrap_or_default();
        let hardware = !(name.starts_with("c2.android.") || name.starts_with("OMX.google.") || name.contains(".sw."));
        tracing::info!("decodificador {name} ({m}, {})", if hardware { "hardware" } else { "software" });
        Ok(Self { hardware, codec: c, sal: Salida::default(), pts: 0, avisado: false, avisado_sal: false, mirado: false })
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Rgba>> {
        Ok(self.decode_yuv(data)?.map(|y| y.to_rgba()))
    }

    pub fn decode_yuv(&mut self, data: &[u8]) -> Result<Option<Yuv>> {
        self.decode_yuv_en(data, Vec::new(), true)
    }

    /// Un fotograma; devuelve la última imagen que haya salido (en `buf`, reutilizado), o nada
    /// si aún no hay ninguna. `want = false`: hay más fotogramas detrás, no hace falta copiarla.
    pub fn decode_yuv_en(&mut self, data: &[u8], mut buf: Vec<u8>, want: bool) -> Result<Option<Yuv>> {
        // entrada (si no hay hueco en 20 ms, el decodificador va atascado: se descarta este)
        match self.codec.dequeue_input_buffer(Duration::from_millis(20)).map_err(|e| anyhow!("entrada: {e:?}"))? {
            DequeuedInputBufferResult::Buffer(mut ib) => {
                let dst = ib.buffer_mut();
                if dst.len() < data.len() {
                    bail!("fotograma de {} bytes no cabe en {}", data.len(), dst.len());
                }
                for (d, s) in dst.iter_mut().zip(data) {
                    d.write(*s);
                }
                self.pts += 16_666;
                self.codec.queue_input_buffer(ib, 0, data.len(), self.pts, 0).map_err(|e| anyhow!("cola: {e:?}"))?;
            }
            DequeuedInputBufferResult::TryAgainLater => {
                if !self.avisado {
                    tracing::warn!("decodificador lleno: fotograma descartado");
                    self.avisado = true;
                }
            }
        }
        // salida: todo lo que haya (se queda la última), esperando un poco la del que acaba de entrar
        let mut out: Option<Yuv> = None;
        let mut espera = Duration::from_millis(8);
        loop {
            match self.codec.dequeue_output_buffer(espera).map_err(|e| anyhow!("salida: {e:?}"))? {
                DequeuedOutputBufferInfoResult::Buffer(ob) => {
                    espera = Duration::ZERO;
                    let (off, size) = (ob.info().offset().max(0) as usize, ob.info().size().max(0) as usize);
                    if want && size > 0 && self.sal.w > 0 {
                        let src = &ob.buffer()[off..(off + size).min(ob.buffer().len())];
                        if !self.mirado {
                            self.mirado = true;
                            ajustar(&mut self.sal, src);
                            tracing::info!("primer fotograma: {} bytes → {:?}", src.len(), self.sal);
                        }
                        if let Some(prev) = out.take() {
                            buf = prev.data;
                        }
                        match copiar(&self.sal, src, std::mem::take(&mut buf)) {
                            Ok(y) => out = Some(y),
                            Err((e, b)) => {
                                buf = b;
                                if !self.avisado_sal {
                                    tracing::warn!("salida del decodificador: {e}");
                                    self.avisado_sal = true;
                                }
                            }
                        }
                    }
                    let _ = self.codec.release_output_buffer(ob, false);
                }
                DequeuedOutputBufferInfoResult::OutputFormatChanged => {
                    self.sal = leer_formato(&self.codec.output_format());
                    self.mirado = false;
                    tracing::info!("salida del decodificador: {:?}", self.sal);
                }
                DequeuedOutputBufferInfoResult::OutputBuffersChanged => {}
                DequeuedOutputBufferInfoResult::TryAgainLater => break,
            }
        }
        Ok(out)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.codec.stop();
    }
}

fn leer_formato(f: &MediaFormat) -> Salida {
    let w = f.i32("width").unwrap_or(0).max(0) as usize;
    let h = f.i32("height").unwrap_or(0).max(0) as usize;
    let stride = f.i32("stride").map(|s| s as usize).filter(|&s| s >= w).unwrap_or(w);
    let slice = f.i32("slice-height").map(|s| s as usize).filter(|&s| s >= h).unwrap_or(h);
    let color = f.i32("color-format").unwrap_or(19);
    let (cl, ct, cr, cb) = (f.i32("crop-left"), f.i32("crop-top"), f.i32("crop-right"), f.i32("crop-bottom"));
    let crop = match (cl, ct, cr, cb) {
        (Some(l), Some(t), Some(r), Some(b)) if r > l && b > t => ((r - l + 1) as usize, (b - t + 1) as usize),
        _ => (w, h),
    };
    Salida { w, h, stride, slice, color, crop }
}

/// Con el primer fotograma de un formato: si el tamaño del búfer no cuadra con el formato (hay
/// decodificadores que repiten el tamaño pedido), se busca uno que cuadre; y con YUV «flexible»
/// se mira si la crominancia va en dos planos (I420) o intercalada (NV12).
fn ajustar(s: &mut Salida, src: &[u8]) {
    let n = src.len();
    let cabe = |st: usize, sl: usize| n + st >= st * sl * 3 / 2 && n <= st * sl * 3 / 2 + st * 16;
    if !cabe(s.stride, s.slice) {
        let (aw, ah) = (crate::sesion::ANCHO as usize, crate::sesion::ALTO as usize);
        let candidatos = [(aw, ah), (aw, (ah + 15) & !15), ((aw + 15) & !15, (ah + 15) & !15), (1920, 1080), (1920, 1088)];
        if let Some(&(st, sl)) = candidatos.iter().find(|&&(st, sl)| cabe(st, sl)) {
            let (w, h) = (aw.min(st), ah.min(sl));
            s.stride = st;
            s.slice = sl;
            s.w = w;
            s.h = h;
            s.crop = (w, h);
        }
    }
    if s.color != 19 && s.color != 21 {
        // dos planos: los bytes vecinos se parecen; intercalada: se parecen los de dos en dos
        let y = s.stride * s.slice;
        let fin = (y + s.stride * (s.slice / 4)).min(n);
        if fin > y + 64 {
            let c = &src[y..fin];
            let d1: u64 = c.windows(2).map(|w| w[0].abs_diff(w[1]) as u64).sum();
            let d2: u64 = c.windows(3).map(|w| w[0].abs_diff(w[2]) as u64).sum();
            s.color = if d2 * 10 < d1 * 8 { 21 } else { 19 };
        } else {
            s.color = 19;
        }
    }
}

/// La imagen del decodificador → YUV 4:2:0 planar compacto (ancho y alto pares).
fn copiar(s: &Salida, src: &[u8], mut buf: Vec<u8>) -> std::result::Result<Yuv, (String, Vec<u8>)> {
    let (w, h) = (s.crop.0 & !1, s.crop.1 & !1);
    let need_y = s.stride * s.slice;
    let planar = s.color == 19;
    let need = need_y + if planar { 2 * (s.stride / 2) * (s.slice / 2) } else { s.stride * (s.slice / 2) };
    // (algunos decodificadores no rellenan el último trozo de crominancia)
    if src.len() + s.stride < need || w == 0 || h == 0 {
        return Err((format!("tamaño {} < {need} ({s:?})", src.len()), buf));
    }
    let (cw, ch) = (w / 2, h / 2);
    buf.clear();
    buf.reserve(w * h + 2 * cw * ch);
    for j in 0..h {
        buf.extend_from_slice(&src[j * s.stride..j * s.stride + w]);
    }
    let get = |i: usize| src.get(i).copied().unwrap_or(128);
    if planar {
        let cs = s.stride / 2;
        let u0 = need_y;
        let v0 = need_y + cs * (s.slice / 2);
        for base in [u0, v0] {
            for j in 0..ch {
                let r = base + j * cs;
                if r + cw <= src.len() {
                    buf.extend_from_slice(&src[r..r + cw]);
                } else {
                    buf.extend((0..cw).map(|i| get(r + i)));
                }
            }
        }
    } else {
        // NV12: U y V intercalados
        for k in 0..2 {
            for j in 0..ch {
                let r = need_y + j * s.stride;
                buf.extend((0..cw).map(|i| get(r + 2 * i + k)));
            }
        }
    }
    Ok(Yuv { w, h, pitch: w, hp: h, data: buf })
}
