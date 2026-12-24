//! H.264/HEVC en Annex B (como llega del otro PC) → lo que pide VideoToolbox: los conjuntos de
//! parámetros (VPS/SPS/PPS) aparte y cada unidad con su largo (4 bytes) en vez del código de inicio.

/// Las unidades (sin código de inicio ni ceros de relleno al final).
pub fn unidades(au: &[u8]) -> Vec<&[u8]> {
    let mut ini: Vec<(usize, usize)> = Vec::new(); // (dónde empieza el código, dónde empieza la unidad)
    let mut i = 0;
    while i + 3 <= au.len() {
        // (de tres en tres mientras el tercer byte no pueda ser parte de un código de inicio)
        if au[i + 2] > 1 {
            i += 3;
        } else if au[i] == 0 && au[i + 1] == 0 && au[i + 2] == 1 {
            ini.push((i, i + 3));
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(ini.len());
    for (n, &(_, s)) in ini.iter().enumerate() {
        let mut e = ini.get(n + 1).map_or(au.len(), |x| x.0);
        while e > s && au[e - 1] == 0 {
            e -= 1;
        }
        if e > s {
            out.push(&au[s..e]);
        }
    }
    out
}

#[derive(Default)]
pub struct Partido {
    /// VPS (solo HEVC), SPS y PPS, en ese orden; vacío si el fotograma no los trae todos.
    pub params: Vec<Vec<u8>>,
    /// El fotograma con largos de 4 bytes (sin parámetros ni delimitadores).
    pub avcc: Vec<u8>,
    pub clave: bool,
}

pub fn partir(au: &[u8], hevc: bool) -> Partido {
    let mut p = Partido { avcc: Vec::with_capacity(au.len() + 16), ..Default::default() };
    let (mut vps, mut sps, mut pps) = (None, None, Vec::new());
    for u in unidades(au) {
        let t = if hevc { (u[0] >> 1) & 0x3F } else { u[0] & 0x1F };
        match (hevc, t) {
            (true, 32) => vps = Some(u.to_vec()),
            (true, 33) | (false, 7) => sps = Some(u.to_vec()),
            (true, 34) | (false, 8) => pps.push(u.to_vec()),
            (true, 35) | (false, 9) => {} // delimitador
            _ => {
                p.clave |= if hevc { (16..=21).contains(&t) } else { t == 5 };
                p.avcc.extend_from_slice(&(u.len() as u32).to_be_bytes());
                p.avcc.extend_from_slice(u);
            }
        }
    }
    if let Some(s) = sps
        && !pps.is_empty()
        && (!hevc || vps.is_some())
    {
        p.params.extend(vps);
        p.params.push(s);
        p.params.append(&mut pps);
    }
    p
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn nal_h264() {
        let au = [0, 0, 0, 1, 9, 0xF0, 0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9, 0, 0, 3, 1, 8, 0, 0];
        let p = partir(&au, false);
        assert_eq!(p.params, vec![vec![0x67, 1, 2], vec![0x68, 3]]);
        assert_eq!(p.avcc, vec![0, 0, 0, 7, 0x65, 9, 0, 0, 3, 1, 8]);
        assert!(p.clave);
    }

    #[test]
    fn nal_p_sin_parametros() {
        let p = partir(&[0, 0, 1, 0x41, 5, 6], false);
        assert!(p.params.is_empty() && !p.clave);
        assert_eq!(p.avcc, vec![0, 0, 0, 3, 0x41, 5, 6]);
    }

    #[test]
    fn nal_hevc() {
        let au = [0, 0, 0, 1, 0x40, 1, 7, 0, 0, 0, 1, 0x42, 1, 8, 0, 0, 0, 1, 0x44, 1, 9, 0, 0, 1, 0x26, 1, 4];
        let p = partir(&au, true);
        assert_eq!(p.params.len(), 3);
        assert_eq!(p.params[0][0], 0x40);
        assert!(p.clave);
        assert_eq!(p.avcc, vec![0, 0, 0, 3, 0x26, 1, 4]);
        // sin VPS no vale
        assert!(partir(&au[7..], true).params.is_empty());
    }
}
