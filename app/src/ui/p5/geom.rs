//! Geometría para dibujar como en los SVG de los prototipos: transformaciones, trazados
//! («M L H V Q C A Z»), arcos, y relleno de polígonos no convexos (egui solo rellena convexos).

use eframe::egui;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Shape, Stroke, pos2};

/// Transformación afín 2D (como `transform` de SVG): x' = a·x + c·y + e ; y' = b·x + d·y + f.
#[derive(Clone, Copy, Debug)]
pub struct Af {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Af {
    pub const ID: Af = Af { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    pub fn translate(x: f32, y: f32) -> Af {
        Af { e: x, f: y, ..Af::ID }
    }
    pub fn scale(sx: f32, sy: f32) -> Af {
        Af { a: sx, d: sy, ..Af::ID }
    }
    /// Giro en grados (sentido de las agujas en pantalla, como SVG).
    pub fn rotate(deg: f32) -> Af {
        let (s, c) = deg.to_radians().sin_cos();
        Af { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }
    }
    /// skewX(deg) de CSS.
    pub fn skew_x(deg: f32) -> Af {
        Af { c: deg.to_radians().tan(), ..Af::ID }
    }
    /// self · o (primero se aplica `o`, luego `self`), como encadenar transform="self o".
    pub fn then(&self, o: Af) -> Af {
        Af {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    pub fn t(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
    pub fn p(&self, p: Pos2) -> Pos2 {
        self.t(p.x, p.y)
    }
    /// Escala media (para grosores de línea).
    pub fn k(&self) -> f32 {
        ((self.a * self.d - self.b * self.c).abs()).sqrt()
    }
}

/// Un trazo: puntos y si está cerrado.
#[derive(Clone, Debug, Default)]
pub struct Sub {
    pub pts: Vec<Pos2>,
    pub closed: bool,
}

const SEG: usize = 14;

fn quad(out: &mut Vec<Pos2>, p0: Pos2, p1: Pos2, p2: Pos2) {
    for k in 1..=SEG {
        let t = k as f32 / SEG as f32;
        let u = 1.0 - t;
        out.push(pos2(u * u * p0.x + 2.0 * u * t * p1.x + t * t * p2.x, u * u * p0.y + 2.0 * u * t * p1.y + t * t * p2.y));
    }
}

fn cubic(out: &mut Vec<Pos2>, p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2) {
    for k in 1..=SEG {
        let t = k as f32 / SEG as f32;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        out.push(pos2(a * p0.x + b * p1.x + c * p2.x + d * p3.x, a * p0.y + b * p1.y + c * p2.y + d * p3.y));
    }
}

/// Arco elíptico de SVG (parametrización por extremos, sin giro del eje), sin el punto inicial.
pub fn arc(out: &mut Vec<Pos2>, p0: Pos2, mut rx: f32, mut ry: f32, large: bool, sweep: bool, p1: Pos2) {
    if rx.abs() < 1e-3 || ry.abs() < 1e-3 {
        out.push(p1);
        return;
    }
    rx = rx.abs();
    ry = ry.abs();
    let dx = (p0.x - p1.x) / 2.0;
    let dy = (p0.y - p1.y) / 2.0;
    let lam = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }
    let num = (rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx).max(0.0);
    let den = rx * rx * dy * dy + ry * ry * dx * dx;
    let mut co = if den > 0.0 { (num / den).sqrt() } else { 0.0 };
    if large == sweep {
        co = -co;
    }
    let cxp = co * rx * dy / ry;
    let cyp = -co * ry * dx / rx;
    let cx = cxp + (p0.x + p1.x) / 2.0;
    let cy = cyp + (p0.y + p1.y) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        a
    };
    let t1 = ang(1.0, 0.0, (dx - cxp) / rx, (dy - cyp) / ry);
    let mut dt = ang((dx - cxp) / rx, (dy - cyp) / ry, (-dx - cxp) / rx, (-dy - cyp) / ry);
    if !sweep && dt > 0.0 {
        dt -= std::f32::consts::TAU;
    } else if sweep && dt < 0.0 {
        dt += std::f32::consts::TAU;
    }
    let n = ((dt.abs() / std::f32::consts::TAU * 64.0).ceil() as usize).max(4);
    for k in 1..=n {
        let t = t1 + dt * k as f32 / n as f32;
        out.push(pos2(cx + rx * t.cos(), cy + ry * t.sin()));
    }
}

/// Lee un trazado de SVG (comandos absolutos M L H V Q C A Z; los relativos no se usan).
pub fn path(d: &str) -> Vec<Sub> {
    let mut toks: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in d.chars() {
        if ch.is_ascii_alphabetic() {
            if !cur.is_empty() {
                toks.push(std::mem::take(&mut cur));
            }
            toks.push(ch.to_string());
        } else if ch == ',' || ch.is_whitespace() {
            if !cur.is_empty() {
                toks.push(std::mem::take(&mut cur));
            }
        } else if ch == '-' && !cur.is_empty() && !cur.ends_with('e') {
            toks.push(std::mem::take(&mut cur));
            cur.push(ch);
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    let mut out: Vec<Sub> = Vec::new();
    let mut sub = Sub::default();
    let mut p = pos2(0.0, 0.0);
    let mut cmd = 'M';
    let mut i = 0;
    let num = |i: &mut usize| -> f32 {
        let v = toks.get(*i).and_then(|t| t.parse::<f32>().ok()).unwrap_or(0.0);
        *i += 1;
        v
    };
    while i < toks.len() {
        if toks[i].len() == 1 && toks[i].chars().next().unwrap().is_ascii_alphabetic() {
            cmd = toks[i].chars().next().unwrap();
            i += 1;
            if cmd == 'Z' || cmd == 'z' {
                sub.closed = true;
                if let Some(f) = sub.pts.first() {
                    p = *f;
                }
                out.push(std::mem::take(&mut sub));
                continue;
            }
        }
        match cmd {
            'M' => {
                if sub.pts.len() > 1 {
                    out.push(std::mem::take(&mut sub));
                } else {
                    sub.pts.clear();
                }
                p = pos2(num(&mut i), num(&mut i));
                sub.pts.push(p);
                cmd = 'L';
            }
            'L' => {
                p = pos2(num(&mut i), num(&mut i));
                sub.pts.push(p);
            }
            'H' => {
                p.x = num(&mut i);
                sub.pts.push(p);
            }
            'V' => {
                p.y = num(&mut i);
                sub.pts.push(p);
            }
            'Q' => {
                let c = pos2(num(&mut i), num(&mut i));
                let e = pos2(num(&mut i), num(&mut i));
                quad(&mut sub.pts, p, c, e);
                p = e;
            }
            'C' => {
                let c1 = pos2(num(&mut i), num(&mut i));
                let c2 = pos2(num(&mut i), num(&mut i));
                let e = pos2(num(&mut i), num(&mut i));
                cubic(&mut sub.pts, p, c1, c2, e);
                p = e;
            }
            'A' => {
                let rx = num(&mut i);
                let ry = num(&mut i);
                let _rot = num(&mut i);
                let large = num(&mut i) != 0.0;
                let sweep = num(&mut i) != 0.0;
                let e = pos2(num(&mut i), num(&mut i));
                arc(&mut sub.pts, p, rx, ry, large, sweep, e);
                p = e;
            }
            _ => i += 1,
        }
    }
    if sub.pts.len() > 1 {
        out.push(sub);
    }
    out
}

/// Círculo como polígono.
pub fn circle(cx: f32, cy: f32, r: f32, n: usize) -> Vec<Pos2> {
    (0..n).map(|k| {
        let a = k as f32 / n as f32 * std::f32::consts::TAU;
        pos2(cx + r * a.cos(), cy + r * a.sin())
    })
    .collect()
}

/// Rectángulo con esquinas redondeadas como polígono.
pub fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<Pos2> {
    let r = r.min(w / 2.0).min(h / 2.0);
    if r <= 0.01 {
        return vec![pos2(x, y), pos2(x + w, y), pos2(x + w, y + h), pos2(x, y + h)];
    }
    let mut out = Vec::new();
    let corners = [(x + w - r, y + r, -90.0f32), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, 90.0), (x + r, y + r, 180.0)];
    for (cx, cy, a0) in corners {
        for k in 0..=5 {
            let a = (a0 + 90.0 * k as f32 / 5.0).to_radians();
            out.push(pos2(cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    out
}

fn area(p: &[Pos2]) -> f32 {
    let mut s = 0.0;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        s += a.x * b.y - b.x * a.y;
    }
    s / 2.0
}

fn inside_tri(p: Pos2, a: Pos2, b: Pos2, c: Pos2) -> bool {
    let d = |p1: Pos2, p2: Pos2, p3: Pos2| (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y);
    let (d1, d2, d3) = (d(p, a, b), d(p, b, c), d(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

/// Triángulos (índices) de un polígono simple, por recorte de orejas.
pub fn triangulate(pts: &[Pos2]) -> Vec<u32> {
    let n = pts.len();
    if n < 3 {
        return vec![];
    }
    let mut idx: Vec<usize> = (0..n).collect();
    if area(pts) < 0.0 {
        idx.reverse();
    }
    let mut out = Vec::with_capacity((n - 2) * 3);
    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut cut = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cross = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            if cross <= 0.0 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside_tri(pts[j], a, b, c)) {
                continue;
            }
            out.extend([ia as u32, ib as u32, ic as u32]);
            idx.remove(i);
            cut = true;
            break;
        }
        if !cut {
            // (polígono raro: abanico con lo que queda)
            break;
        }
    }
    for k in 1..idx.len().saturating_sub(1) {
        out.extend([idx[0] as u32, idx[k] as u32, idx[k + 1] as u32]);
    }
    out
}

/// Rellena un polígono cualquiera (simple) con un color.
pub fn fill(p: &Painter, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 || color.a() == 0 {
        return;
    }
    // (un polígono aplastado —p. ej. la cinta del Inicio en su primer fotograma, con ancho 0— daba
    // al contorno de abajo giros de 180° entre puntos repetidos: egui los alarga sin límite y los
    // triángulos tapaban toda la ventana durante un fotograma, el «destello» del menú)
    let area2: f32 = (0..pts.len()).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        a.x * b.y - b.x * a.y
    }).sum();
    if area2.abs() < 1.0 {
        return;
    }
    let mut m = Mesh::default();
    m.vertices = pts.iter().map(|&pos| Vertex { pos, uv: WHITE_UV, color }).collect();
    m.indices = triangulate(pts);
    p.add(Shape::mesh(m));
    // (la malla no tiene antialiasing: los bordes inclinados salían en escalera; un contorno fino
    // del mismo color, que egui sí suaviza, los alisa)
    if color.a() == 255 {
        let w = 1.0 / p.pixels_per_point();
        let mut path: Vec<Pos2> = Vec::with_capacity(pts.len());
        for &q in pts {
            if path.last().is_none_or(|l: &Pos2| l.distance(q) > 0.05) {
                path.push(q);
            }
        }
        while path.len() > 1 && path[0].distance(path[path.len() - 1]) <= 0.05 {
            path.pop();
        }
        if path.len() >= 3 {
            p.add(Shape::closed_line(path, Stroke::new(w, color)));
        }
    }
}

/// Contorno (cerrado o abierto).
pub fn line(p: &Painter, pts: &[Pos2], closed: bool, stroke: Stroke) {
    if pts.len() < 2 || stroke.width <= 0.0 {
        return;
    }
    if closed {
        p.add(Shape::closed_line(pts.to_vec(), stroke));
    } else {
        p.add(Shape::line(pts.to_vec(), stroke));
    }
}

/// Dibuja un trazado ya transformado: relleno de los trazos cerrados y contorno de todos.
pub fn draw(p: &Painter, subs: &[Sub], m: &Af, fill_c: Option<Color32>, stroke: Option<(f32, Color32)>) {
    for s in subs {
        let pts: Vec<Pos2> = s.pts.iter().map(|q| m.p(*q)).collect();
        if let Some(c) = fill_c {
            fill(p, &pts, c);
        }
        if let Some((w, c)) = stroke {
            line(p, &pts, s.closed, Stroke::new(w * m.k(), c));
            if w * m.k() > 3.0 {
                // juntas redondeadas: un círculo en cada vértice (como stroke-linejoin round)
                for q in &pts {
                    p.circle_filled(*q, w * m.k() / 2.0, c);
                }
            }
        }
    }
}

/// Intersección de dos círculos como polígono convexo (vacío si no se tocan).
pub fn circle_intersection(c1: Pos2, r1: f32, c2: Pos2, r2: f32) -> Vec<Pos2> {
    let mut pts: Vec<Pos2> = circle(c1.x, c1.y, r1, 96).into_iter().filter(|p| p.distance(c2) <= r2).collect();
    pts.extend(circle(c2.x, c2.y, r2, 96).into_iter().filter(|p| p.distance(c1) <= r1));
    if pts.len() < 3 {
        return vec![];
    }
    let cx = pts.iter().map(|p| p.x).sum::<f32>() / pts.len() as f32;
    let cy = pts.iter().map(|p| p.y).sum::<f32>() / pts.len() as f32;
    pts.sort_by(|a, b| (a.y - cy).atan2(a.x - cx).partial_cmp(&(b.y - cy).atan2(b.x - cx)).unwrap_or(std::cmp::Ordering::Equal));
    pts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trazados() {
        let s = path("M-120 40 L120 40 L8 -190 Z");
        assert_eq!(s.len(), 1);
        assert!(s[0].closed && s[0].pts.len() == 3);
        let s = path("M0 132 V150 M-38 150 Q-19 176 0 150 Q19 176 38 150");
        assert_eq!(s.len(), 2);
        assert!(!s[1].closed && s[1].pts.len() == 1 + 2 * SEG);
        // arco de media vuelta: termina donde dice y pasa por el lado del barrido
        let s = path("M0 -10 A5 10 0 0 1 0 10");
        let last = *s[0].pts.last().unwrap();
        assert!((last.x).abs() < 0.01 && (last.y - 10.0).abs() < 0.01);
        assert!(s[0].pts.iter().any(|p| p.x > 4.9));
    }

    #[test]
    fn triangulos() {
        // una «L» (no convexa): 6 vértices → 4 triángulos, y el área cuadra
        let l = [pos2(0.0, 0.0), pos2(2.0, 0.0), pos2(2.0, 1.0), pos2(1.0, 1.0), pos2(1.0, 2.0), pos2(0.0, 2.0)];
        let t = triangulate(&l);
        assert_eq!(t.len(), 12);
        let a: f32 = t.chunks(3).map(|c| area(&[l[c[0] as usize], l[c[1] as usize], l[c[2] as usize]]).abs()).sum();
        assert!((a - 3.0).abs() < 1e-4);
    }

    #[test]
    fn transformaciones() {
        let m = Af::translate(10.0, 0.0).then(Af::rotate(90.0));
        let p = m.t(1.0, 0.0);
        assert!((p.x - 10.0).abs() < 1e-4 && (p.y - 1.0).abs() < 1e-4);
    }
}
