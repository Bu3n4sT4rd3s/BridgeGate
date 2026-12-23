//! Losetas (prototipo «nitidez»): con mala red el vídeo va encogido y muy comprimido, y lo que peor
//! queda es el texto y los marcadores. Pero eso casi siempre está QUIETO: cada zona de 32×32 que no
//! cambia se manda UNA vez a su tamaño, y el PC1 la deja puesta encima del vídeo mientras el PC2
//! diga que sigue igual. En cuanto cambia un punto, se quita y vuelve a verse el vídeo.
//!
//! Aquí, lo que no depende de Windows: qué zonas se mandan y cuándo, los paquetes y sus repeticiones.
//! La gráfica, en win/losetas.rs. Medido en investigacion/sim-metodo/nitidez/texto.py.
//!
//! - `TILE` (host → cliente): [época u8][ancho u16][alto u16] y, por loseta, [zona u16][vuelta u8][calidad u8][largo u16][JPEG sin cabecera].
//! - `TILE_STATE` (host → cliente): [número u32][época u8][ancho u16][alto u16][2 bits por zona, ceros juntos]: 0 =
//!   nada, 1-3 = se ve la loseta de esa vuelta. Entero cada vez: si se pierde uno, vale el siguiente.
//!   (La época cambia al empezar otra captura: las losetas de antes ya no valen.)
//! - `TILE_ACK` (cliente → host): [último número u32] y [zona u16][vuelta u8] de las que han llegado.

pub const CELL: u32 = 32;
/// Imágenes seguidas sin cambiar para mandarla; se dobla cada vez que falla (hasta `NEED_MAX`).
const NEED: u16 = 20;
const NEED_MAX: u16 = 1200;
/// Bordes (0-255) desde los que merece la pena: lo liso ya se ve bien.
const EDGE_MIN: u8 = 6;
/// Losetas que se leen de la gráfica cada vez.
pub const BATCH: usize = 8;
const MAX: usize = crate::net::MAX_PAYLOAD;

pub fn grid(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(CELL), size.1.div_ceil(CELL))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum St {
    Idle,
    /// Leyéndola de la gráfica.
    Reading,
    Sent { at: u64, tries: u8 },
    Acked,
}

#[derive(Clone)]
struct Cell {
    st: St,
    run: u16,
    need: u16,
    edge: u8,
    turn: u8,
    /// Ya comprimida, por si hay que repetirla: (calidad, datos).
    data: (u8, Vec<u8>),
}

/// Lado del PC2.
pub struct Sender {
    epoch: u8,
    size: (u32, u32),
    cells: Vec<Cell>,
    seq: u32,
    acked: u32,
    changed: bool,
    state_at: u64,
    bucket: f64,
    last: u64,
    reading: bool,
    shifted: bool,
    pub bytes: u64,
    pub sent: u32,
}

impl Sender {
    pub fn new(size: (u32, u32), epoch: u8) -> Self {
        let g = grid(size);
        let c = Cell { st: St::Idle, run: 0, need: NEED, edge: 0, turn: 0, data: (0, Vec::new()) };
        Self { epoch, size, cells: vec![c; (g.0 * g.1) as usize], seq: 0, acked: 0, changed: true, state_at: 0, bucket: 0.0, last: 0, reading: false, shifted: false, bytes: 0, sent: 0 }
    }

    /// La imagen se ha recolocado (otra resolución, otra ventana): lo que cambie ahora no es que parpadee.
    pub fn shifted(&mut self) {
        self.shifted = true;
    }

    /// Lo medido en la captura de ahora: por zona, (ha cambiado, bordes).
    pub fn on_grid(&mut self, g: impl Iterator<Item = (bool, u8)>) {
        let shifted = std::mem::take(&mut self.shifted);
        for (c, (moved, edge)) in self.cells.iter_mut().zip(g) {
            c.edge = edge;
            if !moved {
                c.run = c.run.saturating_add(1);
                if c.run >= NEED_MAX {
                    c.need = NEED;
                }
                continue;
            }
            c.run = 0;
            if c.st != St::Idle {
                self.changed |= c.st != St::Reading;
                c.st = St::Idle;
                c.need = (c.need * 2).min(NEED_MAX);
            }
            if shifted {
                c.need = NEED;
            }
        }
    }

    /// Zonas que toca leer de la gráfica (hasta `BATCH`; vacío si no toca). `kbps`: caudal para losetas.
    pub fn pick(&mut self, now: u64, kbps: u32) -> Vec<u16> {
        let dt = now.saturating_sub(std::mem::replace(&mut self.last, now)).min(100_000);
        let cap = (kbps as f64 * 1000.0 / 8.0 / 4.0).max(2.0 * MAX as f64);
        self.bucket = (self.bucket + kbps as f64 * dt as f64 / 8000.0).min(cap);
        if self.reading || self.bucket < MAX as f64 {
            return Vec::new();
        }
        let mut v: Vec<u16> = (0..self.cells.len()).filter(|&i| {
            let c = &self.cells[i];
            c.st == St::Idle && c.run >= c.need && c.edge >= EDGE_MIN
        }).map(|i| i as u16).collect();
        v.sort_by_key(|&i| std::cmp::Reverse(self.cells[i as usize].edge));
        v.truncate(BATCH);
        for &i in &v {
            self.cells[i as usize].st = St::Reading;
        }
        self.reading = !v.is_empty();
        v
    }

    /// Los puntos (RGB, 32×32) de las que se pidieron con `pick`.
    pub fn on_pixels(&mut self, got: &[(u16, Vec<u8>)]) {
        self.reading = false;
        for (i, px) in got {
            let c = &mut self.cells[*i as usize];
            if c.st != St::Reading {
                continue; // (cambió mientras tanto)
            }
            let mut z = (0, Vec::new());
            for q in [75u8, 45] {
                z = (q, squeeze(px, q));
                if !z.1.is_empty() && z.1.len() <= 700 {
                    break;
                }
            }
            if z.1.is_empty() || z.1.len() + 10 > MAX {
                (c.st, c.run, c.need) = (St::Idle, 0, NEED_MAX);
                continue;
            }
            c.data = z;
            c.turn = c.turn % 3 + 1;
            c.st = St::Sent { at: 0, tries: 0 };
            self.changed = true;
        }
    }

    pub fn on_ack(&mut self, p: &[u8]) {
        let Some(h) = p.first_chunk::<4>() else { return };
        self.acked = self.acked.max(u32::from_le_bytes(*h));
        for a in p[4..].chunks_exact(3) {
            if let Some(c) = self.cells.get_mut(u16::from_le_bytes([a[0], a[1]]) as usize)
                && c.turn == a[2]
                && matches!(c.st, St::Sent { .. })
            {
                c.st = St::Acked;
                c.data.1 = Vec::new();
            }
        }
    }

    /// Lo que hay que mandar ahora: (tipo, paquete).
    pub fn packets(&mut self, now: u64) -> Vec<(u8, Vec<u8>)> {
        use crate::net::kind;
        let mut out = Vec::new();
        let [w0, w1] = (self.size.0 as u16).to_le_bytes();
        let [h0, h1] = (self.size.1 as u16).to_le_bytes();
        let head = vec![self.epoch, w0, w1, h0, h1];
        let mut cur = head.clone();
        for (i, c) in self.cells.iter_mut().enumerate() {
            let St::Sent { at, tries } = c.st else { continue };
            if (at > 0 && now < at + 400_000) || self.bucket < -(MAX as f64) {
                continue;
            }
            if tries >= 6 {
                (c.st, c.run, c.need) = (St::Idle, 0, NEED_MAX); // (no llega: fuera)
                self.changed = true;
                continue;
            }
            c.st = St::Sent { at: now, tries: tries + 1 };
            if cur.len() + 6 + c.data.1.len() > MAX {
                out.push((kind::TILE, std::mem::replace(&mut cur, head.clone())));
            }
            cur.extend((i as u16).to_le_bytes());
            cur.extend([c.turn, c.data.0]);
            cur.extend((c.data.1.len() as u16).to_le_bytes());
            cur.extend(&c.data.1);
            self.bucket -= 6.0 + c.data.1.len() as f64;
            self.sent += 1;
        }
        if cur.len() > head.len() {
            out.push((kind::TILE, cur));
        }
        if self.changed {
            self.seq += 1;
            self.changed = false;
            self.state_at = 0;
        }
        // (hasta que lo confirme, cada 60 ms; y cada segundo, para que el PC1 sepa que sigue vivo)
        if now >= self.state_at + if self.acked < self.seq { 60_000 } else { 1_000_000 } {
            self.state_at = now;
            let mut p = self.seq.to_le_bytes().to_vec();
            p.extend(&head);
            let turns = self.cells.iter().map(|c| if matches!(c.st, St::Sent { .. } | St::Acked) { c.turn } else { 0 });
            p.extend(pack(turns));
            if p.len() <= MAX {
                out.insert(0, (kind::TILE_STATE, p)); // (delante: quitar lo viejo es lo que más corre)
            }
        }
        self.bytes += out.iter().map(|p| p.1.len() as u64).sum::<u64>();
        out
    }

    /// Se deja de usar: quitar todas (se repite: después ya no hay quien lo diga).
    pub fn clear(&mut self, now: u64) -> Vec<(u8, Vec<u8>)> {
        self.cells.iter_mut().for_each(|c| c.st = St::Idle);
        self.changed = true;
        let p = self.packets(now);
        [p.clone(), p.clone(), p].concat()
    }

    pub fn shown(&self) -> usize {
        self.cells.iter().filter(|c| c.st == St::Acked).count()
    }
}

/// Lo que cambia en la pantalla del PC1.
#[derive(Default, Debug, PartialEq)]
pub struct Update {
    pub size: (u32, u32),
    /// Losetas nuevas: (zona, BGRA de 32×32).
    pub tiles: Vec<(u16, Vec<u8>)>,
    /// Por zona: ¿se ve la loseta?
    pub mask: Vec<bool>,
}

/// Lado del PC1.
#[derive(Default)]
pub struct Receiver {
    epoch: u8,
    size: (u32, u32),
    seq: u32,
    want: Vec<u8>,
    have: Vec<u8>,
    seen: u64,
    heads: Vec<(u8, Vec<u8>)>,
}

impl Receiver {
    fn fit(&mut self, p: &[u8]) -> Option<()> {
        let [epoch, w0, w1, h0, h1] = *p.first_chunk::<5>()?;
        let size = (u16::from_le_bytes([w0, w1]) as u32, u16::from_le_bytes([h0, h1]) as u32);
        if size.0 == 0 || size.1 == 0 || size.0 > 4096 || size.1 > 4096 {
            return None;
        }
        if size != self.size || epoch != self.epoch {
            let g = grid(size);
            let n = (g.0 * g.1) as usize;
            (self.epoch, self.size, self.want, self.have) = (epoch, size, vec![0; n], vec![0; n]);
            self.seq = 0;
        }
        Some(())
    }

    fn update(&self, tiles: Vec<(u16, Vec<u8>)>) -> Update {
        Update { size: self.size, tiles, mask: self.want.iter().zip(&self.have).map(|(w, h)| *w != 0 && w == h).collect() }
    }

    /// Un paquete del PC2 → (qué cambia, confirmación).
    pub fn push(&mut self, kind: u8, p: &[u8], now: u64) -> Option<(Update, Vec<u8>)> {
        self.seen = now;
        if kind == crate::net::kind::TILE_STATE {
            let seq = u32::from_le_bytes(*p.first_chunk::<4>()?);
            self.fit(&p[4..])?; // (otra época: el número empieza de cero)
            if seq >= self.seq {
                self.seq = seq;
                self.want = unpack(p.get(9..)?, self.want.len());
            }
            return Some((self.update(Vec::new()), self.seq.to_le_bytes().to_vec()));
        }
        self.fit(p)?;
        let (mut p, mut tiles, mut ack) = (&p[5..], Vec::new(), self.seq.to_le_bytes().to_vec());
        while p.len() > 6 {
            let (i, turn, q, n) = (u16::from_le_bytes([p[0], p[1]]), p[2], p[3], u16::from_le_bytes([p[4], p[5]]) as usize);
            let data = p.get(6..6 + n)?;
            p = &p[6 + n..];
            let Some(h) = self.have.get(i as usize).copied() else { continue };
            if h != turn {
                let Some(px) = self.swell(data, q) else { continue };
                self.have[i as usize] = turn;
                tiles.push((i, px));
            }
            ack.extend(i.to_le_bytes());
            ack.push(turn);
        }
        Some((self.update(tiles), ack))
    }

    /// Sin noticias del PC2 en 3 s: fuera todas (una vez).
    pub fn tick(&mut self, now: u64) -> Option<Update> {
        (self.seen > 0 && now > self.seen + 3_000_000).then(|| {
            let n = self.want.len();
            (self.seen, self.want) = (0, vec![0; n]);
            self.update(Vec::new())
        })
    }

    fn swell(&mut self, data: &[u8], q: u8) -> Option<Vec<u8>> {
        if !self.heads.iter().any(|h| h.0 == q) {
            if self.heads.len() > 8 || !(1..=100).contains(&q) {
                return None;
            }
            self.heads.push((q, jpeg_head(q)?));
        }
        let mut j = self.heads.iter().find(|h| h.0 == q)?.1.clone();
        j.extend(data);
        let im = image::load_from_memory_with_format(&j, image::ImageFormat::Jpeg).ok()?.into_rgb8();
        (im.dimensions() == (CELL, CELL)).then(|| im.pixels().flat_map(|p| [p[2], p[1], p[0], 255]).collect())
    }
}

fn jpeg(rgb: &[u8], q: u8) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut v, q).encode(rgb, CELL, CELL, image::ExtendedColorType::Rgb8).ok()?;
    Some(v)
}

/// Dónde empiezan los datos de la imagen (lo de antes es igual para todas las de la misma calidad).
fn scan_start(j: &[u8]) -> Option<usize> {
    let mut i = 2;
    loop {
        let (m, n) = (*j.get(i + 1)?, u16::from_be_bytes([*j.get(i + 2)?, *j.get(i + 3)?]) as usize);
        i += 2 + n;
        if m == 0xDA {
            return (i < j.len()).then_some(i);
        }
    }
}

fn jpeg_head(q: u8) -> Option<Vec<u8>> {
    let mut j = jpeg(&[0; (CELL * CELL * 3) as usize], q)?;
    j.truncate(scan_start(&j)?);
    Some(j)
}

fn squeeze(rgb: &[u8], q: u8) -> Vec<u8> {
    jpeg(rgb, q).and_then(|j| Some(j[scan_start(&j)?..].to_vec())).unwrap_or_default()
}

/// 2 bits por zona; los bytes a cero seguidos, como [0][cuántos].
fn pack(turns: impl Iterator<Item = u8>) -> Vec<u8> {
    let t: Vec<u8> = turns.collect();
    let (mut out, mut z) = (Vec::new(), 0u8);
    for c in t.chunks(4) {
        let b = c.iter().enumerate().fold(0u8, |b, (i, v)| b | (v & 3) << (i * 2));
        if b == 0 && z < 255 {
            z += 1;
            continue;
        }
        if z > 0 {
            out.extend([0, z]);
            z = 0;
        }
        if b == 0 { z = 1 } else { out.push(b) }
    }
    if z > 0 {
        out.extend([0, z]);
    }
    out
}

fn unpack(p: &[u8], n: usize) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(n + 4), 0);
    while i < p.len() && out.len() < n {
        if p[i] == 0 {
            let k = p.get(i + 1).copied().unwrap_or(0) as usize;
            out.resize(out.len() + k * 4, 0);
            i += 2;
        } else {
            out.extend((0..4).map(|k| p[i] >> (k * 2) & 3));
            i += 1;
        }
    }
    out.resize(n, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::kind;

    const S: (u32, u32) = (1280, 720);
    fn px(k: u8) -> Vec<u8> {
        // (letras: rayas de 3 puntos)
        (0..32 * 32).flat_map(|i| if (i % 32 + i / 32 * k as u32 as usize) / 3 % 2 == 0 { [230, 230, 220] } else { [20, 30, 40 + k] }).collect()
    }
    /// Una imagen: `moved` = zonas que cambian; las 5 primeras tienen bordes. Devuelve lo que se manda.
    fn frame(s: &mut Sender, now: u64, moved: &[usize]) -> Vec<(u8, Vec<u8>)> {
        s.on_grid((0..920).map(|i| (moved.contains(&i), if i < 5 { 40 } else { 0 })));
        let v = s.pick(now, 100);
        if !v.is_empty() {
            s.on_pixels(&v.iter().map(|&i| (i, px(i as u8))).collect::<Vec<_>>());
        }
        s.packets(now)
    }

    #[test]
    fn ceros() {
        for t in [vec![0u8; 920], (0..920).map(|i| (i % 7 == 0) as u8 * 3).collect(), (0..2041).map(|i| (i > 2000) as u8).collect::<Vec<_>>()] {
            assert_eq!(unpack(&pack(t.iter().copied()), t.len()), t);
        }
        assert!(pack([0u8; 920].into_iter()).len() <= 4);
    }

    #[test]
    fn ida_y_vuelta_con_perdidas() {
        let (mut s, mut r) = (Sender::new(S, 1), Receiver::default());
        let (mut n, mut mask, mut got) = (0u32, vec![], 0);
        for f in 1..400u64 {
            for (k, p) in frame(&mut s, f * 16_667, &[]) {
                assert!(p.len() <= MAX);
                n += 1;
                if n % 3 == 0 {
                    continue; // se pierde uno de cada tres
                }
                let (u, a) = r.push(k, &p, f).unwrap();
                got += u.tiles.len();
                for (i, t) in &u.tiles {
                    let e: u32 = t.chunks(4).zip(px(*i as u8).chunks(3)).map(|(a, b)| a[2].abs_diff(b[0]) as u32).sum();
                    assert!(e / 1024 < 12, "loseta {i}: error {}", e / 1024);
                }
                mask = u.mask;
                if n % 4 != 0 {
                    s.on_ack(&a);
                }
            }
        }
        assert_eq!((got, s.shown()), (5, 5));
        assert_eq!(mask.iter().filter(|m| **m).count(), 5);
        // cambia una: se quita aunque se pierda el primer aviso, y vuelve con otra vuelta
        assert!(frame(&mut s, 400 * 16_667, &[2])[0].0 == kind::TILE_STATE);
        let mut seen_off = false;
        for f in 401..600u64 {
            for (k, p) in frame(&mut s, f * 16_667, &[]) {
                let (u, a) = r.push(k, &p, f).unwrap();
                seen_off |= !u.mask[2];
                mask = u.mask;
                s.on_ack(&a);
            }
        }
        assert!(seen_off && mask[2] && s.shown() == 5);
    }

    #[test]
    fn lo_que_parpadea_se_espacia() {
        let (mut s, mut r) = (Sender::new(S, 1), Receiver::default());
        for f in 1..6000u64 {
            for (k, p) in frame(&mut s, f * 16_667, if f % 45 == 0 { &[1] } else { &[] }) {
                let (_, a) = r.push(k, &p, f).unwrap();
                s.on_ack(&a);
            }
        }
        // (cada 45 imágenes cambia: se manda dos veces y se deja en paz)
        assert!(s.sent < 10, "{} envíos", s.sent);
        assert_eq!(s.cells[1].st, St::Idle);
    }

    #[test]
    fn al_recolocar_vuelven_pronto() {
        let (mut s, mut r) = (Sender::new(S, 1), Receiver::default());
        let mut mask = vec![];
        for f in 1..150u64 {
            let all: Vec<usize> = if f % 50 == 0 { (0..920).collect() } else { vec![] };
            if f % 50 == 0 {
                s.shifted();
            }
            for (k, p) in frame(&mut s, f * 16_667, &all) {
                let (u, a) = r.push(k, &p, f).unwrap();
                mask = u.mask;
                s.on_ack(&a);
            }
        }
        assert!(mask[..5].iter().all(|m| *m)); // (tres cambios de tamaño y a las 50 imágenes ya están)
    }

    #[test]
    fn sin_noticias_se_quitan() {
        let mut r = Receiver::default();
        let mut s = Sender::new(S, 1);
        for f in 1..60u64 {
            for (k, p) in frame(&mut s, f * 16_667, &[]) {
                let (_, a) = r.push(k, &p, f * 16_667).unwrap();
                s.on_ack(&a);
            }
        }
        assert!(r.tick(2_000_000).is_none());
        assert!(r.tick(9_000_000).unwrap().mask.iter().all(|m| !m));
        assert!(r.tick(9_000_001).is_none());
        assert!(r.push(kind::TILE, &[1, 2], 1).is_none());
        assert!(r.push(kind::TILE, &[1, 0, 5, 208, 2, 0, 0, 1, 75, 200, 0, 1], 1).is_none());
    }
}
