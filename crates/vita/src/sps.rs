//! Arreglo del SPS de H.264 para que el decodificador saque cada fotograma en cuanto llega.
//!
//! Si el SPS no trae `bitstream_restriction` (p. ej. el codificador de Media Foundation,
//! `h264_mf`), el decodificador tiene que suponer el peor caso del nivel y retiene hasta ~15
//! fotogramas antes de enseñar el primero. Con un escritorio quieto (pocos fotogramas por
//! segundo) eso son muchos segundos en negro. Aquí se reescribe el SPS con
//! `max_num_reorder_frames = 0` (el host nunca usa fotogramas B), como hacen otros clientes de
//! streaming con decodificadores por hardware.

/// Fotogramas de referencia que prepara el decodificador (`video.rs`). Los PCs con NVIDIA anuncian
/// hasta 16 desde la 472 (para recuperar pérdidas sin fotograma clave), pero cada fotograma solo usa
/// el anterior: en el SPS se deja este máximo.
pub const MAX_REFS: u32 = 4;

/// Devuelve la unidad (Annex B) con sus SPS arreglados, o `None` si no había nada que cambiar.
pub fn arreglar(au: &[u8]) -> Option<Vec<u8>> {
    // (el SPS va al principio de los fotogramas clave: no recorrer entero cada fotograma)
    let cab = &au[..au.len().min(256)];
    if !cab.windows(4).any(|w| w[0] == 0 && w[1] == 0 && w[2] == 1 && w[3] & 0x1F == 7) {
        return None;
    }
    let nals = partir(au);
    if !nals.iter().any(|&(s, e)| e > s && au[s] & 0x1F == 7) {
        return None;
    }
    let mut out = Vec::with_capacity(au.len() + 16);
    let mut cambiado = false;
    let mut prev = 0;
    for &(s, e) in &nals {
        if e > s && au[s] & 0x1F == 7
            && let Some(nuevo) = arreglar_sps(&au[s..e])
        {
            out.extend_from_slice(&au[prev..s]);
            out.extend_from_slice(&nuevo);
            prev = e;
            cambiado = true;
        }
    }
    if !cambiado {
        return None;
    }
    out.extend_from_slice(&au[prev..]);
    Some(out)
}

/// (inicio, fin) de cada NAL (sin el código de inicio ni los ceros de detrás).
fn partir(d: &[u8]) -> Vec<(usize, usize)> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= d.len() {
        if d[i] == 0 && d[i + 1] == 0 && d[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut v = Vec::with_capacity(starts.len());
    for (k, &s) in starts.iter().enumerate() {
        let mut e = if k + 1 < starts.len() { starts[k + 1] - 3 } else { d.len() };
        while e > s && d[e - 1] == 0 {
            e -= 1;
        }
        v.push((s, e));
    }
    v
}

fn sin_prevencion(d: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(d.len());
    let mut z = 0;
    for &b in d {
        if z >= 2 && b == 3 {
            z = 0;
            continue;
        }
        z = if b == 0 { z + 1 } else { 0 };
        v.push(b);
    }
    v
}

fn con_prevencion(d: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(d.len() + 8);
    let mut z = 0;
    for &b in d {
        if z >= 2 && b <= 3 {
            v.push(3);
            z = 0;
        }
        z = if b == 0 { z + 1 } else { 0 };
        v.push(b);
    }
    v
}

struct Lector<'a> {
    d: &'a [u8],
    p: usize,
}

impl Lector<'_> {
    fn bit(&mut self) -> Option<u32> {
        let b = (*self.d.get(self.p / 8)? >> (7 - self.p % 8)) & 1;
        self.p += 1;
        Some(b as u32)
    }
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0u32;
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
        Some(((1u64 << z) - 1 + self.bits(z)? as u64) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()?;
        Some(if k % 2 == 1 { k.div_ceil(2) as i32 } else { -((k / 2) as i32) })
    }
    fn hrd(&mut self) -> Option<()> {
        let n = self.ue()? + 1;
        self.bits(8)?;
        for _ in 0..n {
            self.ue()?;
            self.ue()?;
            self.bit()?;
        }
        self.bits(20)?;
        Some(())
    }
}

#[derive(Default)]
struct Escritor {
    d: Vec<u8>,
    n: usize,
}

impl Escritor {
    fn bit(&mut self, b: u32) {
        if self.n % 8 == 0 {
            self.d.push(0);
        }
        if b & 1 == 1 {
            *self.d.last_mut().unwrap() |= 1 << (7 - self.n % 8);
        }
        self.n += 1;
    }
    fn ue(&mut self, v: u32) {
        let x = v as u64 + 1;
        let len = 64 - x.leading_zeros();
        for _ in 0..len - 1 {
            self.bit(0);
        }
        for i in (0..len).rev() {
            self.bit(((x >> i) & 1) as u32);
        }
    }
    /// Copia los primeros `n` bits de `d`.
    fn copiar(&mut self, d: &[u8], n: usize) {
        self.copiar_tramo(d, 0, n);
    }
    /// Copia los bits de `d` desde `a` hasta `z` (sin incluirlo).
    fn copiar_tramo(&mut self, d: &[u8], a: usize, z: usize) {
        for p in a..z {
            self.bit(((d[p / 8] >> (7 - p % 8)) & 1) as u32);
        }
    }
    fn cerrar(mut self) -> Vec<u8> {
        self.bit(1); // rbsp_stop_one_bit
        while self.n % 8 != 0 {
            self.bit(0);
        }
        self.d
    }
}

/// Lee el SPS (sin prevención) hasta `vui_parameters_present_flag`: (posición de ese bit, refs,
/// tramo de bits donde están escritas las refs).
fn cabecera(rbsp: &[u8]) -> Option<(usize, u32, (usize, usize))> {
    let mut b = Lector { d: rbsp, p: 0 };
    let profile = b.bits(8)?;
    b.bits(16)?;
    b.ue()?;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135].contains(&profile) {
        let chroma = b.ue()?;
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
    b.ue()?;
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
    let ini = b.p;
    let refs = b.ue()?;
    let tramo = (ini, b.p);
    b.bit()?;
    b.ue()?;
    b.ue()?;
    if b.bit()? == 0 {
        b.bit()?;
    }
    b.bit()?;
    if b.bit()? == 1 {
        for _ in 0..4 {
            b.ue()?;
        }
    }
    Some((b.p, refs, tramo))
}

/// `nal` = cabecera (1 byte) + carga con prevención. Devuelve el NAL nuevo o `None`.
fn arreglar_sps(nal: &[u8]) -> Option<Vec<u8>> {
    let mut rbsp = sin_prevencion(&nal[1..]);
    let (mut pos_vui, mut refs, (ini, fin)) = cabecera(&rbsp)?;
    let recortado = refs > MAX_REFS;
    if recortado {
        let mut w = Escritor::default();
        w.copiar(&rbsp, ini);
        w.ue(MAX_REFS);
        let total = rbsp.len() * 8;
        w.copiar_tramo(&rbsp, fin, total);
        rbsp = w.d;
        (pos_vui, refs, _) = cabecera(&rbsp)?;
    }
    let buf = refs.max(1);
    let mut b = Lector { d: &rbsp, p: pos_vui };
    let mut w = Escritor::default();
    if b.bit()? == 0 {
        // sin VUI: una mínima que solo trae la restricción
        w.copiar(&rbsp, pos_vui);
        w.bit(1);
        // aspecto, overscan, tipo de señal, croma, tiempos, nal_hrd, vcl_hrd, pic_struct
        for _ in 0..8 {
            w.bit(0);
        }
        restriccion(&mut w, 1, [2, 1, 16, 16], buf);
    } else {
        if b.bit()? == 1 && b.bits(8)? == 255 {
            b.bits(32)?;
        }
        if b.bit()? == 1 {
            b.bit()?;
        }
        if b.bit()? == 1 {
            b.bits(4)?;
            if b.bit()? == 1 {
                b.bits(24)?;
            }
        }
        if b.bit()? == 1 {
            b.ue()?;
            b.ue()?;
        }
        if b.bit()? == 1 {
            b.bits(32)?;
            b.bits(32)?;
            b.bit()?;
        }
        let nal_hrd = b.bit()? == 1;
        if nal_hrd {
            b.hrd()?;
        }
        let vcl_hrd = b.bit()? == 1;
        if vcl_hrd {
            b.hrd()?;
        }
        if nal_hrd || vcl_hrd {
            b.bit()?;
        }
        b.bit()?;
        let pos_br = b.p;
        let (mv, vals) = if b.bit()? == 1 {
            let mv = b.bit()?;
            let v = [b.ue()?, b.ue()?, b.ue()?, b.ue()?];
            let reorder = b.ue()?;
            let dec = b.ue()?;
            if reorder == 0 && dec >= 1 && dec <= MAX_REFS && !recortado {
                return None; // ya está bien
            }
            (mv, v)
        } else {
            (1, [2, 1, 16, 16])
        };
        w.copiar(&rbsp, pos_br);
        restriccion(&mut w, mv, vals, buf);
    }
    let mut nuevo = vec![nal[0]];
    nuevo.extend_from_slice(&con_prevencion(&w.cerrar()));
    Some(nuevo)
}

fn restriccion(w: &mut Escritor, mv: u32, v: [u32; 4], buf: u32) {
    w.bit(1); // bitstream_restriction_flag
    w.bit(mv);
    for x in v {
        w.ue(x);
    }
    w.ue(0); // max_num_reorder_frames
    w.ue(buf); // max_dec_frame_buffering
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SPS de x264 (high) 960×544 con B-frames (has_b_frames = 2).
    const X264: [u8; 29] = [0, 0, 0, 1, 103, 100, 0, 31, 172, 217, 64, 240, 17, 108, 4, 64, 0, 0, 3, 0, 64, 0, 0, 15, 3, 198, 12, 101, 128];

    /// Mismo SPS sin VUI (como los de h264_mf).
    fn sin_vui(au: &[u8]) -> Vec<u8> {
        let (s, e) = partir(au)[0];
        let rbsp = sin_prevencion(&au[s + 1..e]);
        let (pos, _, _) = cabecera(&rbsp).unwrap();
        let mut w = Escritor::default();
        w.copiar(&rbsp, pos);
        w.bit(0);
        let mut v = vec![0, 0, 0, 1, au[s]];
        v.extend_from_slice(&con_prevencion(&w.cerrar()));
        v
    }

    #[test]
    fn arregla_x264() {
        let a = arreglar(&X264).expect("cambia");
        assert_eq!(crate::video::sps_size(&a), Some((960, 544)));
        assert!(arreglar(&a).is_none(), "ya arreglado: no cambia más");
    }

    #[test]
    fn arregla_sin_vui() {
        let s = sin_vui(&X264);
        assert_eq!(crate::video::sps_size(&s), Some((960, 544)));
        let a = arreglar(&s).expect("cambia");
        assert_eq!(crate::video::sps_size(&a), Some((960, 544)));
        assert!(arreglar(&a).is_none());
    }

    /// Como los de NVENC desde la 472: 16 referencias, con y sin VUI.
    #[test]
    fn recorta_referencias() {
        for base in [X264.to_vec(), sin_vui(&X264), arreglar(&X264).unwrap()] {
            let (s, e) = partir(&base)[0];
            let rbsp = sin_prevencion(&base[s + 1..e]);
            let (_, _, (ini, fin)) = cabecera(&rbsp).unwrap();
            let mut w = Escritor::default();
            w.copiar(&rbsp, ini);
            w.ue(16);
            w.copiar_tramo(&rbsp, fin, rbsp.len() * 8);
            let mut au = vec![0, 0, 0, 1, base[s]];
            au.extend_from_slice(&con_prevencion(&w.d));
            let refs = |au: &[u8]| {
                let (s, e) = partir(au)[0];
                cabecera(&sin_prevencion(&au[s + 1..e])).unwrap().1
            };
            assert_eq!(refs(&au), 16);
            let a = arreglar(&au).expect("cambia");
            assert_eq!(refs(&a), MAX_REFS);
            assert_eq!(crate::video::sps_size(&a), Some((960, 544)));
            assert!(arreglar(&a).is_none(), "ya arreglado: no cambia más");
        }
    }

    #[test]
    fn sin_sps_no_toca() {
        assert!(arreglar(&[0, 0, 0, 1, 0x65, 0x88, 0x84, 0x00]).is_none());
    }

    /// Con PRUEBA_H264=entrada.h264 escribe entrada.h264.arreglado (y .sinvui / .sinvui.arreglado)
    /// para comprobar con ffprobe que has_b_frames pasa a 0.
    #[test]
    fn archivo() {
        let Ok(p) = std::env::var("PRUEBA_H264") else { return };
        let d = std::fs::read(&p).unwrap();
        std::fs::write(format!("{p}.arreglado"), arreglar(&d).unwrap_or(d.clone())).unwrap();
        // quitar la VUI de cada SPS
        let mut sv = Vec::new();
        for (s, e) in partir(&d) {
            sv.extend_from_slice(&[0, 0, 0, 1]);
            if d[s] & 0x1F == 7 {
                let mut au = vec![0, 0, 0, 1];
                au.extend_from_slice(&d[s..e]);
                sv.extend_from_slice(&sin_vui(&au)[4..]);
            } else {
                sv.extend_from_slice(&d[s..e]);
            }
        }
        std::fs::write(format!("{p}.sinvui"), &sv).unwrap();
        std::fs::write(format!("{p}.sinvui.arreglado"), arreglar(&sv).unwrap()).unwrap();
    }
}
