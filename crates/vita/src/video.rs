//! Decodificador H.264 por hardware de la Vita (sceAvcdec), con la misma interfaz que
//! `app/src/portatil/video.rs` (la usan también los módulos P5 incluidos, p. ej. la intro).
//! Saca RGBA8888 directamente (el propio decodificador convierte el color).

use anyhow::{Result, bail};

pub struct Rgba {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// Imagen YUV 4:2:0 planar (Y, luego U y V a la mitad), como la saca el decodificador: se sube
/// tal cual a una textura IYUV (la GPU convierte el color). Así funciona también en Vita3K, que
/// no implementa la salida RGBA del decodificador.
pub struct Yuv {
    pub w: usize,
    pub h: usize,
    /// Ancho de fila de Y (U y V: la mitad).
    pub pitch: usize,
    /// Alto reservado de cada plano (Y: `hp`; U y V: `hp / 2`).
    pub hp: usize,
    pub data: Vec<u8>,
}

impl Yuv {
    pub fn planes(&self) -> (&[u8], &[u8], &[u8]) {
        let ys = self.pitch * self.hp;
        let cs = (self.pitch / 2) * (self.hp / 2);
        (&self.data[..ys], &self.data[ys..ys + cs], &self.data[ys + cs..ys + 2 * cs])
    }

    /// A RGBA (en CPU: solo para usos puntuales, como el vídeo de la intro).
    #[allow(dead_code)]
    pub fn to_rgba(&self) -> Rgba {
        let (y, u, v) = self.planes();
        let mut px = Vec::with_capacity(self.w * self.h * 4);
        for j in 0..self.h {
            for i in 0..self.w {
                let yy = y[j * self.pitch + i] as f32 - 16.0;
                let ci = (j / 2) * (self.pitch / 2) + i / 2;
                let (uu, vv) = (u[ci] as f32 - 128.0, v[ci] as f32 - 128.0);
                let c = |x: f32| x.clamp(0.0, 255.0) as u8;
                px.extend_from_slice(&[c(1.164 * yy + 1.596 * vv), c(1.164 * yy - 0.392 * uu - 0.813 * vv), c(1.164 * yy + 2.017 * uu), 255]);
            }
        }
        Rgba { w: self.w, h: self.h, px }
    }
}

#[cfg(not(any(target_os = "vita", target_os = "android", target_os = "ios")))]
pub struct Decoder {
    pub hardware: bool,
}

#[cfg(not(any(target_os = "vita", target_os = "android", target_os = "ios")))]
impl Decoder {
    pub fn new(_codec: &str) -> Result<Self> {
        bail!("sin decodificador fuera de la Vita")
    }
    pub fn decode(&mut self, _data: &[u8]) -> Result<Option<Rgba>> {
        Ok(None)
    }
    pub fn decode_yuv(&mut self, _data: &[u8]) -> Result<Option<Yuv>> {
        Ok(None)
    }
    pub fn decode_yuv_en(&mut self, _data: &[u8], _buf: Vec<u8>, _want: bool) -> Result<Option<Yuv>> {
        Ok(None)
    }
}

#[cfg(target_os = "vita")]
pub use vita::Decoder;

// Android (crates/movil): MediaCodec del sistema.
#[cfg(target_os = "android")]
#[path = "../../movil/src/video_android.rs"]
mod android;
#[cfg(target_os = "android")]
pub use android::{Decoder, soporta};

// iOS (crates/movil): VideoToolbox.
#[cfg(target_os = "ios")]
#[path = "../../movil/src/video_ios.rs"]
mod ios;
#[cfg(target_os = "ios")]
pub use ios::{Decoder, soporta};

#[cfg(target_os = "vita")]
mod vita {
    use super::*;
    use std::sync::Mutex;
    use vitasdk_sys as sce;

    /// Tamaño máximo que se prepara: las apps pueden pedir como mucho 1280×720 de superficie
    /// (más da SCE_AVCDEC_ERROR_INVALID_PARAM, también en Vita3K).
    const MAX_W: u32 = 1280;
    const MAX_H: u32 = 720;

    /// La biblioteca se inicia una vez para todo el proceso (con el tamaño máximo).
    static LIB: Mutex<bool> = Mutex::new(false);

    pub struct Decoder {
        pub hardware: bool,
        ctrl: Box<sce::SceAvcdecCtrl>,
        dec_block: i32,
        /// Salida RGBA (memoria física contigua: la escribe el decodificador).
        out_block: i32,
        out: *mut u8,
        out_size: usize,
        es: Vec<u8>,
        w: u32,
        h: u32,
        created: bool,
        sps_avisado: bool,
    }

    unsafe impl Send for Decoder {}

    fn align(x: u32, a: u32) -> u32 {
        (x + a - 1) & !(a - 1)
    }

    fn alloc(name: &str, size: usize) -> Result<(i32, *mut u8)> {
        let size = (size + 0xFFFFF) & !0xFFFFF;
        let cname = std::ffi::CString::new(name).unwrap();
        let blk = unsafe { sce::sceKernelAllocMemBlock(cname.as_ptr(), sce::SCE_KERNEL_MEMBLOCK_TYPE_USER_MAIN_PHYCONT_NC_RW, size as _, std::ptr::null_mut()) };
        if blk < 0 {
            bail!("sceKernelAllocMemBlock({name}, {size}): 0x{:08x}", blk as u32);
        }
        let mut base: *mut std::ffi::c_void = std::ptr::null_mut();
        let r = unsafe { sce::sceKernelGetMemBlockBase(blk, &mut base) };
        if r < 0 {
            unsafe { sce::sceKernelFreeMemBlock(blk) };
            bail!("sceKernelGetMemBlockBase: 0x{:08x}", r as u32);
        }
        Ok((blk, base as *mut u8))
    }

    impl Decoder {
        pub fn new(codec: &str) -> Result<Self> {
            if codec != "h264" {
                bail!("la Vita solo decodifica H.264 (pedido: {codec})");
            }
            {
                let mut lib = LIB.lock().unwrap();
                if !*lib {
                    unsafe { sce::sceSysmoduleLoadModule(sce::SCE_SYSMODULE_AVCDEC as _) };
                    let init = sce::SceVideodecQueryInitInfoHwAvcdec {
                        size: std::mem::size_of::<sce::SceVideodecQueryInitInfoHwAvcdec>() as u32,
                        horizontal: MAX_W,
                        vertical: MAX_H,
                        numOfRefFrames: crate::sps::MAX_REFS,
                        numOfStreams: 1,
                    };
                    let r = unsafe { sce::sceVideodecInitLibrary(sce::SCE_VIDEODEC_TYPE_HW_AVCDEC as _, &init) };
                    if r < 0 {
                        bail!("sceVideodecInitLibrary: 0x{:08x}", r as u32);
                    }
                    *lib = true;
                }
            }
            let query = sce::SceAvcdecQueryDecoderInfo { horizontal: MAX_W, vertical: MAX_H, numOfRefFrames: crate::sps::MAX_REFS };
            let mut info = sce::SceAvcdecDecoderInfo { frameMemSize: 0 };
            let r = unsafe { sce::sceAvcdecQueryDecoderMemSize(sce::SCE_VIDEODEC_TYPE_HW_AVCDEC as _, &query, &mut info) };
            if r < 0 {
                bail!("sceAvcdecQueryDecoderMemSize: 0x{:08x}", r as u32);
            }
            let (dec_block, base) = alloc("puente-avcdec", info.frameMemSize as usize)?;
            let mut ctrl: Box<sce::SceAvcdecCtrl> = Box::new(unsafe { std::mem::zeroed() });
            ctrl.frameBuf.pBuf = base as _;
            ctrl.frameBuf.size = ((info.frameMemSize as usize + 0xFFFFF) & !0xFFFFF) as u32;
            let r = unsafe { sce::sceAvcdecCreateDecoder(sce::SCE_VIDEODEC_TYPE_HW_AVCDEC as _, &mut *ctrl, &query) };
            if r < 0 {
                unsafe { sce::sceKernelFreeMemBlock(dec_block) };
                bail!("sceAvcdecCreateDecoder: 0x{:08x}", r as u32);
            }
            let out_size = (MAX_W * MAX_H * 4) as usize;
            let (out_block, out) = match alloc("puente-avc-rgba", out_size) {
                Ok(x) => x,
                Err(e) => {
                    unsafe {
                        sce::sceAvcdecDeleteDecoder(&mut *ctrl);
                        sce::sceKernelFreeMemBlock(dec_block);
                    }
                    return Err(e);
                }
            };
            Ok(Self { hardware: true, ctrl, dec_block, out_block, out, out_size, es: Vec::with_capacity(256 * 1024), w: 0, h: 0, created: true, sps_avisado: false })
        }

        /// Una unidad de acceso (fotograma completo en Annex B), en RGBA (convertida en CPU).
        pub fn decode(&mut self, data: &[u8]) -> Result<Option<Rgba>> {
            Ok(self.decode_yuv(data)?.map(|y| y.to_rgba()))
        }

        /// Una unidad de acceso (fotograma completo en Annex B). Devuelve la imagen si sale una.
        pub fn decode_yuv(&mut self, data: &[u8]) -> Result<Option<Yuv>> {
            self.decode_yuv_en(data, Vec::new(), true)
        }

        /// Como `decode_yuv`, reutilizando `buf` (sin reservar 1 MB por fotograma). Con `want`
        /// = false solo decodifica (hay fotogramas más nuevos esperando: no se copia este).
        pub fn decode_yuv_en(&mut self, data: &[u8], buf: Vec<u8>, want: bool) -> Result<Option<Yuv>> {
            if self.w == 0 {
                // tamaño: del SPS del primer fotograma clave (si no se sabe, 960×544)
                let (w, h) = sps_size(data).unwrap_or((960, 544));
                if w > MAX_W || h > MAX_H {
                    bail!("vídeo de {w}x{h}: la Vita prepara como mucho {MAX_W}x{MAX_H}");
                }
                (self.w, self.h) = (w, h);
            }
            // SPS sin `bitstream_restriction` (h264_mf): si no, el decodificador retiene fotogramas
            // y el vídeo sale en negro varios segundos (ver sps.rs)
            let arreglado = crate::sps::arreglar(data);
            if arreglado.is_some() && !self.sps_avisado {
                self.sps_avisado = true;
                tracing::info!("vídeo: SPS sin restricción de reordenación; arreglado para no retener fotogramas");
            }
            let data = arreglado.as_deref().unwrap_or(data);
            // (el decodificador lee unos bytes de más: relleno a cero)
            self.es.clear();
            self.es.extend_from_slice(data);
            self.es.extend_from_slice(&[0u8; 64]);
            let pitch = align(self.w, 16);
            let fh = align(self.h, 16);
            let mut pic: sce::SceAvcdecPicture = unsafe { std::mem::zeroed() };
            pic.size = std::mem::size_of::<sce::SceAvcdecPicture>() as u32;
            pic.frame.pixelType = sce::SCE_AVCDEC_PIXELFORMAT_YUV420_RASTER as u32;
            pic.frame.framePitch = pitch;
            pic.frame.frameWidth = pitch;
            pic.frame.frameHeight = fh;
            pic.frame.pPicture[0] = self.out as _;
            let mut pics: [*mut sce::SceAvcdecPicture; 1] = [&mut pic];
            let mut arr = sce::SceAvcdecArrayPicture { numOfOutput: 0, numOfElm: 1, pPicture: pics.as_mut_ptr() };
            let mut au: sce::SceAvcdecAu = unsafe { std::mem::zeroed() };
            au.es.pBuf = self.es.as_mut_ptr() as _;
            au.es.size = data.len() as u32;
            au.dts = sce::SceVideodecTimeStamp { upper: 0xFFFF_FFFF, lower: 0xFFFF_FFFF };
            au.pts = sce::SceVideodecTimeStamp { upper: 0xFFFF_FFFF, lower: 0xFFFF_FFFF };
            let r = unsafe { sce::sceAvcdecDecode(&*self.ctrl, &au, &mut arr) };
            if r < 0 {
                bail!("sceAvcdecDecode ({} bytes): 0x{:08x}", data.len(), r as u32);
            }
            if arr.numOfOutput != 1 || !want {
                return Ok(None);
            }
            let size = pitch as usize * fh as usize * 3 / 2;
            if size > self.out_size {
                bail!("salida demasiado grande");
            }
            let src = unsafe { std::slice::from_raw_parts(self.out, size) };
            // (diagnóstico: brillo medio de la imagen cada ~10 s, para ver si llega imagen o negro)
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 300 == 0 {
                let y = &src[..pitch as usize * self.h as usize];
                let media = y.iter().step_by(97).map(|&b| b as u64).sum::<u64>() / (y.len() / 97).max(1) as u64;
                tracing::info!("vídeo: {}x{} brillo medio {media}", self.w, self.h);
            }
            let mut v = buf;
            v.clear();
            v.extend_from_slice(src);
            Ok(Some(Yuv { w: self.w as usize, h: self.h as usize, pitch: pitch as usize, hp: fh as usize, data: v }))
        }
    }

    impl Drop for Decoder {
        fn drop(&mut self) {
            unsafe {
                if self.created {
                    sce::sceAvcdecDeleteDecoder(&mut *self.ctrl);
                }
                sce::sceKernelFreeMemBlock(self.dec_block);
                sce::sceKernelFreeMemBlock(self.out_block);
            }
        }
    }

    /// Ancho y alto del SPS (Annex B), lo justo para los perfiles que usan los PCs.
    fn sps_size(data: &[u8]) -> Option<(u32, u32)> {
        super::sps_size(data)
    }
}

/// Ancho y alto (recortados) del primer SPS de una unidad Annex B.
#[allow(dead_code)]
pub fn sps_size(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 0;
    while i + 4 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            let nal = data[i + 3] & 0x1F;
            if nal == 7 {
                // quitar bytes de prevención (00 00 03)
                let mut rbsp = Vec::with_capacity(64);
                let mut z = 0;
                for &b in &data[i + 4..data.len().min(i + 4 + 256)] {
                    if z >= 2 && b == 3 {
                        z = 0;
                        continue;
                    }
                    z = if b == 0 { z + 1 } else { 0 };
                    rbsp.push(b);
                }
                return parse_sps(&rbsp);
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    None
}

struct Bits<'a> {
    d: &'a [u8],
    p: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let b = (*self.d.get(self.p / 8)? >> (7 - self.p % 8)) & 1;
        self.p += 1;
        Some(b as u32)
    }
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut z = 0;
        while self.bit()? == 0 {
            z += 1;
            if z > 31 {
                return None;
            }
        }
        Some((1u32 << z) - 1 + self.bits(z)?)
    }
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()?;
        Some(if k % 2 == 1 { k.div_ceil(2) as i32 } else { -((k / 2) as i32) })
    }
}

fn parse_sps(d: &[u8]) -> Option<(u32, u32)> {
    let mut b = Bits { d, p: 0 };
    let profile = b.bits(8)?;
    b.bits(16)?; // restricciones + nivel
    b.ue()?; // id
    let mut chroma = 1;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        chroma = b.ue()?;
        if chroma == 3 {
            b.bit()?;
        }
        b.ue()?;
        b.ue()?;
        b.bit()?;
        if b.bit()? == 1 {
            for i in 0..if chroma != 3 { 8 } else { 12 } {
                if b.bit()? == 1 {
                    let n = if i < 6 { 16 } else { 64 };
                    let (mut last, mut next) = (8i32, 8i32);
                    for _ in 0..n {
                        if next != 0 {
                            next = (last + b.se()? + 256) % 256;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    b.ue()?; // log2_max_frame_num
    let poc = b.ue()?;
    if poc == 0 {
        b.ue()?;
    } else if poc == 1 {
        b.bit()?;
        b.se()?;
        b.se()?;
        for _ in 0..b.ue()? {
            b.se()?;
        }
    }
    b.ue()?; // max_num_ref_frames
    b.bit()?;
    let wmb = b.ue()? + 1;
    let hmu = b.ue()? + 1;
    let frame_mbs_only = b.bit()?;
    if frame_mbs_only == 0 {
        b.bit()?;
    }
    b.bit()?;
    let (mut w, mut h) = (wmb * 16, hmu * 16 * (2 - frame_mbs_only));
    if b.bit()? == 1 {
        let (l, r, t, bo) = (b.ue()?, b.ue()?, b.ue()?, b.ue()?);
        let (cx, cy) = if chroma == 0 { (1, 2 - frame_mbs_only) } else { (2, 2 * (2 - frame_mbs_only)) };
        w -= (l + r) * cx;
        h -= (t + bo) * cy;
    }
    Some((w, h))
}

#[cfg(test)]
mod tests {
    #[test]
    fn sps_960x544() {
        // SPS de x264 (main) 960×544, sacado de `ffmpeg -f lavfi -i testsrc2=size=960x544 -c:v libx264`
        let sps = [0, 0, 0, 1, 103, 77, 64, 31, 218, 3, 192, 69, 176, 17, 0, 0, 3, 0, 1, 0, 0, 3, 0, 60, 143, 24, 50, 160];
        assert_eq!(super::sps_size(&sps), Some((960, 544)));
    }
}
