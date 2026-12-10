//! Pantalla de carga hasta la primera imagen del otro PC: la misma que pinta la ventana de vídeo de
//! Windows (`win::hud::paint_loading`), aquí con el pintor de egui (rayas que se desplazan, banda
//! blanca inclinada «CONECTANDO CON LA SESIÓN» con su barrido, tres rombos y la firma).

use crate::ui::p5::{B, G3, G5, N, bcb, en, mono};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Shape, Stroke};

pub fn pintar(painter: &egui::Painter, r: egui::Rect, t: f32, sub: &str) {
    let p = painter.with_clip_rect(r);
    let (w, h) = (r.width().max(1.0), r.height().max(1.0));
    let o = r.min;
    let at = |x: f32, y: f32| Pos2::new(o.x + x, o.y + y);
    let poly = |pts: [(f32, f32); 4], c: Color32| {
        p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| at(*x, *y)).collect(), c, Stroke::NONE));
    };
    let u = (h / 1080.0).max(0.3);
    let s = |v: f32| v * u;
    p.rect_filled(r, 0.0, N);
    // rayas diagonales que se desplazan despacio
    let gap = s(46.0).max(8.0);
    let sw = s(14.0).max(2.0);
    let mut x = -h + (t * 18.0 * u) % gap;
    while x < w {
        poly([(x, h), (x + sw, h), (x + h + sw, 0.0), (x + h, 0.0)], Color32::from_rgb(0x13, 0x13, 0x14));
        x += gap;
    }
    // banda blanca inclinada (entra deslizándose)
    let cy = h / 2.0 - s(40.0);
    let bh = s(150.0);
    let ent = (t / 0.35).clamp(0.0, 1.0);
    let ent = 1.0 - (1.0 - ent) * (1.0 - ent);
    let dx = (1.0 - ent) * -w;
    let sk = bh * 0.21;
    let band = |dx2: f32, dy2: f32| [(-s(40.0) + dx + dx2, cy - bh / 2.0 + dy2 + sk), (w + s(40.0) + dx + dx2, cy - bh / 2.0 + dy2 - sk), (w + s(40.0) + dx + dx2, cy + bh / 2.0 + dy2 - sk), (-s(40.0) + dx + dx2, cy + bh / 2.0 + dy2 + sk)];
    poly(band(s(14.0), s(14.0)), G3);
    poly(band(0.0, 0.0), B);
    let title = if en() { "JOINING THE SESSION" } else { "CONECTANDO CON LA SESIÓN" };
    p.text(at(w / 2.0 + dx, cy), Align2::CENTER_CENTER, title, FontId::new(s(84.0), bcb()), N);
    // barrido negro que recorre la banda
    let sx = (-0.2 + (t * 0.7).fract() * 1.4) * w + dx;
    let sy = cy + bh / 2.0 - s(18.0);
    let th = s(26.0) / 3.0;
    poly([(sx, sy), (sx + s(160.0), sy - sk / 4.0), (sx + s(160.0), sy + th - sk / 4.0), (sx, sy + th)], N);
    // tres rombos que laten en secuencia
    let by = cy + bh / 2.0 + s(90.0);
    for i in 0..3 {
        let ph = ((t * 2.2 - i as f32 * 0.33).rem_euclid(1.0) * std::f32::consts::TAU).sin().max(0.0);
        let rr = s(10.0 + 8.0 * ph);
        let cx = w / 2.0 + (i - 1) as f32 * s(54.0);
        poly([(cx, by - rr), (cx + rr, by), (cx, by + rr), (cx - rr, by)], if ph > 0.5 { B } else { G5 });
    }
    p.text(at(w / 2.0, by + s(40.0)), Align2::CENTER_TOP, sub, FontId::new(s(22.0), mono()), G5);
    // firma arriba a la izquierda
    p.rect_filled(egui::Rect::from_min_max(at(s(60.0), s(60.0)), at(s(66.0), s(96.0))), 0.0, B);
    p.text(at(s(80.0), s(78.0)), Align2::LEFT_CENTER, "BRIDGE;GATE", FontId::new(s(30.0), bcb()), B);
    // (la banda entra deslizándose y luego todo se mueve: seguir pintando)
    p.ctx().request_repaint();
}
