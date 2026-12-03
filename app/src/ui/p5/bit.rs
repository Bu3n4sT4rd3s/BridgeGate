//! Bit en 2D (Inicio), portado de `diseno/menu/p5/bit2d.js`: tinta + 3 tonos, la cara sigue al
//! ratón (o a la opción elegida), respira, gira los engranajes, parpadea y mueve una oreja.

use super::Lienzo;
use super::geom::{Af, Sub, circle, circle_intersection, draw, fill, path, rrect};
use eframe::egui;
use egui::{Color32, Painter, Pos2, pos2};
use std::time::Instant;

const K: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
const B1: Color32 = Color32::from_rgb(0x22, 0x22, 0x26);
const B2: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x32);
const B0: Color32 = Color32::from_rgb(0x17, 0x17, 0x1A);
const P: Color32 = Color32::from_rgb(0x5E, 0x5E, 0x65);
const PG: Color32 = Color32::from_rgb(0x3E, 0x3E, 0x44);
const L: Color32 = Color32::from_rgb(0xA3, 0xA3, 0xA9);

const C: (f32, f32) = (1050.0, 860.0);
const R: f32 = 390.0;
const YAW: f32 = -0.5;

/// Trazados que no cambian (se leen una vez).
struct Paths {
    ear_out: Vec<Sub>,
    ear_in: Vec<Sub>,
    seams: Vec<Sub>,
    shine: Vec<Sub>,
    visor_out: Vec<Sub>,
    visor_in: Vec<Sub>,
    snout_out: Vec<Sub>,
    snout_in: Vec<Sub>,
    snout_line: Vec<Sub>,
    whiskers: Vec<Sub>,
    whiskers_far: Vec<Sub>,
    mouth: Vec<Sub>,
    nose: Vec<Sub>,
}

pub struct Bit {
    start: Instant,
    act: (f32, f32),
    /// próximo parpadeo / último parpadeo / próximo tic de oreja (s desde el inicio)
    next_blink: f32,
    blink: f32,
    tic: f32,
    last: f32,
    paths: Paths,
}

impl Default for Bit {
    fn default() -> Self {
        Self::new()
    }
}

impl Bit {
    pub fn new() -> Self {
        let (cx, cy) = C;
        let mut seams = String::new();
        for h in 0..8 {
            let th = h as f32 * std::f32::consts::PI / 4.0 + YAW + 0.2;
            let (s, c) = th.sin_cos();
            if c < -0.05 {
                continue;
            }
            let rx = s.abs() * R;
            seams += &format!("M{cx} {} A{rx} {R} 0 0 {} {cx} {} ", cy - R, if s > 0.0 { 1 } else { 0 }, cy + R);
        }
        for p in [0.62f32, 1.32, 2.05] {
            let y = cy - R * p.cos();
            let rx = R * p.sin();
            seams += &format!("M{} {y} A{rx} {} 0 0 0 {} {y} ", cx - rx, rx * 0.2, cx + rx);
        }
        let paths = Paths {
            ear_out: path("M-120 40 L120 40 L8 -190 Z"),
            ear_in: path("M-62 14 L66 14 L8 -112 Z"),
            seams: path(&seams),
            shine: path(&format!("M{} {} A{} {} 0 0 1 {} {}", cx - R + 40.0, cy - 120.0, R - 50.0, R - 50.0, cx - 60.0, cy - R + 45.0)),
            visor_out: path("M-250 -40 Q0 -78 250 -40 L236 62 Q0 26 -236 62 Z"),
            visor_in: path("M-228 -26 Q0 -60 228 -26 L216 46 Q0 14 -216 46 Z"),
            snout_out: path("M-176 62 Q0 30 176 62 Q172 150 118 196 Q60 236 0 236 Q-60 236 -118 196 Q-172 150 -176 62 Z"),
            snout_in: path("M-156 76 Q0 48 156 76 Q150 148 104 184 Q54 218 0 218 Q-54 218 -104 184 Q-150 148 -156 76 Z"),
            snout_line: path("M-132 92 Q0 70 132 92"),
            whiskers: path("M-120 132 L-210 118 M-124 156 L-220 160 M-114 178 L-196 200 M120 132 L210 118 M124 156 L220 160 M114 178 L196 200"),
            whiskers_far: path("M-210 118 L-290 106 M-220 160 L-304 164 M210 118 L290 106 M220 160 L304 164"),
            mouth: path("M0 132 V150 M-38 150 Q-19 176 0 150 Q19 176 38 150"),
            nose: path("M-30 106 Q0 98 30 106 Q16 128 0 134 Q-16 128 -30 106 Z"),
        };
        Self { start: Instant::now(), act: (0.0, 0.0), next_blink: 3.0, blink: -1.0, tic: 0.0, last: 0.0, paths }
    }

    /// Dibuja a Bit. `look` = hacia dónde mira (-1..1, -1..1).
    pub fn paint(&mut self, p: &Painter, l: &Lienzo, look: (f32, f32), motion: bool) {
        let t = if motion { self.start.elapsed().as_secs_f32() } else { 0.0 };
        // suavizado como en el prototipo (0,04 por fotograma a 60 fps), independiente de los fps
        let dt = (t - self.last).clamp(0.0, 0.2);
        self.last = t;
        let k = 1.0 - (1.0f32 - 0.04).powf(dt * 60.0);
        if motion {
            self.act.0 += (look.0 - self.act.0) * k;
            self.act.1 += (look.1 - self.act.1) * k;
        } else {
            self.act = look;
        }
        let (ax, ay) = self.act;
        if motion && t > self.next_blink {
            self.next_blink = t + 3.0 + rand::random::<f32>() * 2.5;
            self.blink = t;
        }
        let blinking = t - self.blink < 0.16 && t - self.blink > 0.05;
        if motion && t > self.tic {
            self.tic = t + 4.0 + rand::random::<f32>() * 3.0;
        }
        let tw = (1.0 - (self.tic - t) * 4.0).max(0.0) * ((self.tic - t) * 40.0).sin() * 4.0;

        let (cx, cy) = C;
        // lienzo de la app (1800×980 en (60, 50)) → pantalla
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x + 60.0 * l.scale, f: l.origin.y + 50.0 * l.scale };
        let breathe = 1.0 + (t * 1.4).sin() * 0.006;
        let bt = base.then(Af::translate(cx, cy)).then(Af::scale(breathe, breathe)).then(Af::rotate(ax * 1.6)).then(Af::translate(-cx, -cy));
        let ps = &self.paths;

        // ---- orejas (detrás de la cabeza)
        let ear = |x: f32, y: f32, a: f32, wob: f32, gear: f32| {
            let m = bt.then(Af::translate(x, y)).then(Af::rotate(a)).then(Af::rotate(wob));
            draw(p, &ps.ear_out, &m, Some(B2), Some((12.0, K)));
            draw(p, &ps.ear_in, &m, Some(B0), Some((6.0, K)));
            screw(p, &m, -82.0, 22.0, 9.0, 30.0);
            screw(p, &m, 84.0, 22.0, 9.0, -20.0);
            gear_at(p, &m.then(Af::translate(8.0, -190.0)).then(Af::rotate(gear)));
        };
        ear(cx - 215.0, cy - 285.0, -24.0, (t * 2.0).sin() * 2.0 + tw, t * 80.0);
        ear(cx + 150.0, cy - 315.0, 20.0, -(t * 2.0).sin() * 2.0, -t * 80.0);

        // ---- cabeza
        let head: Vec<Pos2> = circle(cx, cy, R, 128).iter().map(|q| bt.p(*q)).collect();
        fill(p, &head, B1);
        // aro oscuro recortado por la cabeza: (cabeza ∩ disco grande) − (cabeza ∩ disco pequeño)
        let o2 = pos2(cx + 120.0 + 110.0, cy + 70.0 + 40.0);
        let outer = circle_intersection(pos2(cx, cy), R, o2, R + 75.0);
        let inner = circle_intersection(pos2(cx, cy), R, o2, R - 75.0);
        fill(p, &outer.iter().map(|q| bt.p(*q)).collect::<Vec<_>>(), B0);
        fill(p, &inner.iter().map(|q| bt.p(*q)).collect::<Vec<_>>(), B1);
        draw(p, &ps.shine, &bt, None, Some((26.0, B2)));
        // costuras (se mueven un poco con la mirada) y tornillos
        let seam_c = Color32::from_rgba_unmultiplied(5, 5, 5, 217);
        draw(p, &ps.seams, &bt.then(Af::translate(ax * 10.0, ay * 4.0)), None, Some((7.0, seam_c)));
        for (i, (dx, dy)) in [(-250.0f32, -230.0f32), (-60.0, -330.0), (140.0, -300.0), (300.0, -150.0), (-330.0, -40.0), (250.0, 60.0), (330.0, 70.0)].iter().enumerate() {
            if dx.hypot(*dy) < R - 30.0 {
                screw(p, &bt, cx + dx, cy + dy, 10.0, i as f32 * 40.0);
            }
        }
        // contorno de la cabeza
        super::geom::line(p, &head, true, egui::Stroke::new(13.0 * bt.k(), K));

        // ---- cara (visor + hocico)
        let face = bt.then(Af::translate(cx - 175.0, cy - 215.0)).then(Af::rotate(-6.0)).then(Af::translate(ax * 34.0, ay * 16.0));
        draw(p, &ps.visor_out, &face, Some(B0), Some((10.0, K)));
        draw(p, &ps.visor_in, &face, Some(K), None);
        let lm = face.then(Af::translate(ax * 120.0, ay * 6.0)).then(Af::scale(1.0, if blinking { 0.15 } else { 1.0 }));
        fill(p, &rrect(-38.0, -14.0, 76.0, 20.0, 10.0).iter().map(|q| lm.p(*q)).collect::<Vec<_>>(), L);
        fill(p, &rrect(-60.0, -10.0, 12.0, 12.0, 6.0).iter().map(|q| lm.p(*q)).collect::<Vec<_>>(), L.gamma_multiply(0.55));
        draw(p, &ps.snout_out, &face, Some(B0), Some((11.0, K)));
        draw(p, &ps.snout_in, &face, Some(P), Some((5.0, K)));
        draw(p, &ps.snout_line, &face, None, Some((5.0, PG)));
        draw(p, &ps.whiskers, &face, None, Some((7.0, K)));
        draw(p, &ps.whiskers_far, &face, None, Some((4.0, Color32::from_rgba_unmultiplied(5, 5, 5, 178))));
        draw(p, &ps.mouth, &face, None, Some((8.0, K)));
        draw(p, &ps.nose, &face, Some(K), Some((6.0, K)));
        p.circle_filled(face.t(-10.0, 110.0), 4.0 * face.k(), L);
        screw(p, &face, -120.0, 104.0, 9.0, 30.0);
        screw(p, &face, 120.0, 104.0, 9.0, -30.0);
    }
}

/// Tornillo: círculo negro con la ranura.
fn screw(p: &Painter, m: &Af, x: f32, y: f32, r: f32, a: f32) {
    let mm = m.then(Af::translate(x, y)).then(Af::rotate(a));
    p.circle_filled(mm.t(0.0, 0.0), r * mm.k(), K);
    let slot = [pos2(-r * 0.7, -1.6), pos2(r * 0.7, -1.6), pos2(r * 0.7, 1.6), pos2(-r * 0.7, 1.6)];
    fill(p, &slot.iter().map(|q| mm.p(*q)).collect::<Vec<_>>(), PG);
}

/// Engranaje de la punta de la oreja (8 dientes).
fn gear_at(p: &Painter, m: &Af) {
    for k in 0..8 {
        let mm = m.then(Af::rotate(k as f32 * 45.0));
        let tooth: Vec<Pos2> = rrect(-9.0, -36.0, 18.0, 16.0, 3.0).iter().map(|q| mm.p(*q)).collect();
        fill(p, &tooth, PG);
        super::geom::line(p, &tooth, true, egui::Stroke::new(5.0 * mm.k(), K));
    }
    let c = m.t(0.0, 0.0);
    p.circle(c, 25.0 * m.k(), PG, egui::Stroke::new(6.0 * m.k(), K));
    p.circle_filled(c, 7.0 * m.k(), K);
}
