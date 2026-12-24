//! Decodificador de vídeo de iOS (VideoToolbox, por hardware) con la misma interfaz que el de la
//! Vita: entra un fotograma H.264/HEVC (Annex B) y sale YUV 4:2:0 planar. La parte del sistema
//! está en `ios/video.m`.
use super::{Rgba, Yuv};
use crate::nal;
use anyhow::{Result, anyhow, bail};
use std::ffi::c_void;

/// Los tres planos de la imagen; solo valen durante la llamada.
#[repr(C)]
struct Imagen {
    w: usize,
    h: usize,
    plano: [*const u8; 3],
    fila: [usize; 3],
}

unsafe extern "C" {
    fn pv_soporta_hevc() -> bool;
    fn pv_nuevo(hevc: bool, params: *const *const u8, largos: *const usize, n: usize, estado: *mut i32) -> *mut c_void;
    fn pv_decodificar(d: *mut c_void, avcc: *const u8, n: usize, quiero: bool, saca: extern "C" fn(*mut c_void, *const Imagen), ctx: *mut c_void) -> i32;
    fn pv_soltar(d: *mut c_void);
}

pub fn soporta(codec: &str) -> bool {
    match codec {
        "h264" => true,
        // SAFETY: pregunta al sistema, sin parámetros.
        "hevc" | "h265" => unsafe { pv_soporta_hevc() },
        _ => false,
    }
}

pub struct Decoder {
    pub hardware: bool,
    hevc: bool,
    params: Vec<Vec<u8>>,
    d: *mut c_void,
    avisado: bool,
}

// SAFETY: se usa siempre desde un solo hilo (el del vídeo) y VideoToolbox no depende del hilo.
unsafe impl Send for Decoder {}

struct Destino {
    buf: Vec<u8>,
    img: Option<Yuv>,
}

extern "C" fn recoger(ctx: *mut c_void, i: *const Imagen) {
    // SAFETY: `ctx` es el `Destino` de la llamada en curso e `i` vale mientras dura.
    let (d, i) = unsafe { (&mut *(ctx as *mut Destino), &*i) };
    let (w, h) = (i.w & !1, i.h & !1);
    let mut buf = std::mem::take(&mut d.buf);
    buf.clear();
    buf.reserve(w * h * 3 / 2);
    for (k, (pw, ph)) in [(w, h), (w / 2, h / 2), (w / 2, h / 2)].into_iter().enumerate() {
        for j in 0..ph {
            // SAFETY: cada plano tiene `ph` filas de `fila` bytes (≥ `pw`).
            buf.extend_from_slice(unsafe { std::slice::from_raw_parts(i.plano[k].add(j * i.fila[k]), pw) });
        }
    }
    d.img = Some(Yuv { w, h, pitch: w, hp: h, data: buf });
}

impl Decoder {
    pub fn new(codec: &str) -> Result<Self> {
        if !soporta(codec) {
            bail!("este aparato no decodifica {codec}");
        }
        // (la sesión de VideoToolbox se crea con los parámetros del primer fotograma clave)
        Ok(Self { hardware: cfg!(not(target_abi = "sim")), hevc: codec != "h264", params: Vec::new(), d: std::ptr::null_mut(), avisado: false })
    }

    pub fn decode(&mut self, data: &[u8]) -> Result<Option<Rgba>> {
        Ok(self.decode_yuv(data)?.map(|y| y.to_rgba()))
    }

    pub fn decode_yuv(&mut self, data: &[u8]) -> Result<Option<Yuv>> {
        self.decode_yuv_en(data, Vec::new(), true)
    }

    fn soltar(&mut self) {
        if !self.d.is_null() {
            // SAFETY: creado por pv_nuevo y se suelta una vez.
            unsafe { pv_soltar(self.d) };
            self.d = std::ptr::null_mut();
        }
    }

    /// Un fotograma; la imagen va en `buf` (reutilizado). `want = false`: hay más detrás, no se copia.
    pub fn decode_yuv_en(&mut self, data: &[u8], buf: Vec<u8>, want: bool) -> Result<Option<Yuv>> {
        let p = nal::partir(data, self.hevc);
        if !p.params.is_empty() && (self.d.is_null() || p.params != self.params) {
            self.soltar();
            self.params = p.params;
            let punteros: Vec<*const u8> = self.params.iter().map(|x| x.as_ptr()).collect();
            let largos: Vec<usize> = self.params.iter().map(|x| x.len()).collect();
            let mut estado = 0;
            // SAFETY: punteros y largos vivos durante la llamada (el sistema copia los parámetros).
            self.d = unsafe { pv_nuevo(self.hevc, punteros.as_ptr(), largos.as_ptr(), punteros.len(), &mut estado) };
            if self.d.is_null() {
                bail!("VideoToolbox no acepta el vídeo ({estado})");
            }
            tracing::info!("decodificador VideoToolbox ({})", if self.hevc { "HEVC" } else { "H.264" });
        }
        if p.avcc.is_empty() {
            return Ok(None);
        }
        if self.d.is_null() {
            bail!("sin fotograma clave todavía");
        }
        let mut dst = Destino { buf, img: None };
        // SAFETY: la decodificación es síncrona: `dst` y los datos viven hasta que vuelve.
        let r = unsafe { pv_decodificar(self.d, p.avcc.as_ptr(), p.avcc.len(), want, recoger, &mut dst as *mut Destino as *mut c_void) };
        if r != 0 {
            // (al volver del segundo plano la sesión ya no vale: se rehace con el próximo fotograma clave)
            self.soltar();
            return Err(anyhow!("VideoToolbox: {r}"));
        }
        if let (Some(i), false) = (&dst.img, self.avisado) {
            self.avisado = true;
            tracing::info!("primer fotograma: {}×{}", i.w, i.h);
        }
        Ok(dst.img)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.soltar();
    }
}
