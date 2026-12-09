//! ZZ6 · Controles · pestaña MANDO (prototipo `zz6_mando.html`, dibujo P5): el mando dibujado con
//! cada botón y lo que le llega al juego, probar pulsando (se ilumina), reasignar (eliges un botón y
//! pulsas en el mando el que quieres que le llegue), invertir la Y, cambiar los sticks y vibración.

use super::controles::{Act, Controles, Data};
use super::*;
use crate::controls::{A, B as PB, BACK, DOWN, LB, LEFT, LS, LT, RB, RIGHT, RS, RT, START, UP, X, Y};
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
const GL: Color32 = Color32::from_rgb(0x55, 0x55, 0x5C);
/// Ventana (la grande del diseño).
const WX: f32 = 60.0;
const WY: f32 = 50.0;
const WW: f32 = 1800.0;
const WH: f32 = 980.0;
/// Zona del dibujo (relativa a la ventana).
const ZX: f32 = 44.0;
const ZY: f32 = 226.0;
const ZW: f32 = 1150.0;
const ZH: f32 = 556.0;
/// viewBox del dibujo: -300 20 1600 774.
const K: f32 = ZH / 774.0;
const ROW: f32 = 33.0;

pub const ORD: [u32; 16] = [A, PB, X, Y, LB, RB, LT, RT, BACK, START, LS, RS, UP, DOWN, LEFT, RIGHT];

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Nombre Xbox (lo que recibe el juego).
pub fn xn(b: u32) -> &'static str {
    match b {
        A => "A",
        PB => "B",
        X => "X",
        Y => "Y",
        LB => "LB",
        RB => "RB",
        LT => "LT",
        RT => "RT",
        BACK => "BACK",
        START => "START",
        LS => "LS",
        RS => "RS",
        UP => "↑",
        DOWN => "↓",
        LEFT => "←",
        _ => "→",
    }
}

/// Nombre en un mando de PlayStation (los cuatro de la cara se dibujan: aquí "").
fn psn(b: u32) -> &'static str {
    match b {
        A | PB | X | Y => "",
        LB => "L1",
        RB => "R1",
        LT => "L2",
        RT => "R2",
        BACK => "CREATE",
        START => "OPTIONS",
        LS => "L3",
        RS => "R3",
        o => xn(o),
    }
}

/// Dónde está cada botón en el dibujo (unidades del viewBox) y su lado de etiqueta (true = izq.).
fn at(b: u32) -> (f32, f32, bool) {
    match b {
        LT => (308.0, 90.0, true),
        RT => (692.0, 90.0, false),
        LB => (256.0, 146.0, true),
        RB => (744.0, 146.0, false),
        UP => (276.0, 226.0, true),
        DOWN => (276.0, 298.0, true),
        LEFT => (240.0, 262.0, true),
        RIGHT => (312.0, 262.0, true),
        Y => (722.0, 206.0, false),
        PB => (774.0, 256.0, false),
        A => (722.0, 306.0, false),
        X => (670.0, 256.0, false),
        BACK => (441.0, 244.0, true),
        START => (559.0, 244.0, false),
        LS => (420.0, 364.0, true),
        _ => (580.0, 364.0, false),
    }
}

/// Radio del botón (para dónde empieza la línea y para el clic).
fn radius(b: u32) -> f32 {
    match b {
        UP | DOWN | LEFT | RIGHT => 16.0,
        LS | RS => 50.0,
        LT | RT | LB | RB => 14.0,
        _ => 28.0,
    }
}

/// Lo que le llega al juego al pulsar `b` en tu mando.
pub fn mapped(pad: &[(u32, u32)], b: u32) -> u32 {
    pad.iter().find(|(f, _)| *f == b).map(|(_, t)| *t).unwrap_or(b)
}

impl Controles {
    pub fn ui_mando(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Act> {
        crate::pads::capture();
        let l = Lienzo::fit(screen);
        let mut act = None;
        let now = Instant::now();
        let el = self.at.elapsed().as_secs_f32();
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
        let ps = d.pad_name.as_deref().is_some_and(|n| {
            let n = n.to_lowercase();
            n.contains("dualsense") || n.contains("dualshock") || n.contains("ps5") || n.contains("ps4") || n.contains("playstation")
        });
        let map = |b: u32| if d.custom { mapped(&d.pad, b) } else { b };
        let uso = |b: u32| d.uses.iter().find(|(k, _)| *k == b).map(|(_, u)| u.to_uppercase()).unwrap_or_default();
        // ---- el mando de verdad: probar / reasignar
        let (bits, _) = crate::pads::live().unwrap_or((0, Default::default()));
        let rising = bits & !self.prev_bits;
        self.prev_bits = bits;
        if rising != 0 {
            if let Some(b) = ORD.iter().copied().find(|b| rising & b != 0) {
                if let Some(sel) = self.psel.take() {
                    act = Some(Act::PadSet(sel, b));
                    self.pulses.push((sel, now));
                    sfx::play("encaje");
                } else {
                    sfx::play("tic");
                }
                for b in ORD.iter().copied().filter(|b| rising & b != 0) {
                    self.pulses.push((b, now));
                    self.last = Some(b);
                }
            }
        }
        self.pulses.retain(|(_, t)| t.elapsed().as_secs_f32() < 0.6);
        // (mantener START 1,5 s: salir, para quien solo tiene el mando)
        if bits & START != 0 && self.psel.is_none() {
            if self.start_at.get_or_insert(now).elapsed().as_secs_f32() > 1.5 {
                self.start_at = None;
                act = Some(Act::Close);
            }
        } else {
            self.start_at = None;
        }
        // ---- teclas
        let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if k(Key::Escape) {
            if self.psel.take().is_none() {
                act = Some(Act::Close);
            }
        }
        if k(Key::Enter) {
            act = Some(Act::Close);
        }
        if k(Key::R) && d.custom {
            act = Some(Act::PadReset);
            sfx::play("volver");
        }
        let blink = (el * 2.5) as i32 % 2 == 0;
        egui::Area::new(egui::Id::new("zz_controles")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(210));
            let veil = ui.interact(screen, ui.id().with("zz_velo"), egui::Sense::click());
            let win = l.r(WX, WY, WW, WH);
            p.rect_filled(win.translate(l.v(16.0, 16.0)), 0.0, G3);
            p.rect_filled(win, 0.0, N);
            p.rect_stroke(win.expand(l.s(2.0)), 0.0, l.stroke(4.0, B), egui::StrokeKind::Middle);
            let txt = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| text(&p, &l, WX + x, WY + y, an, s, fam, px, sp, c);
            let hit = |x: f32, y: f32, w: f32, h: f32, id: &str| {
                let r = ui.interact(l.r(WX + x, WY + y, w, h), ui.id().with(("zzm", id)), egui::Sense::click());
                hover_own(&r);
                if r.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                r
            };
            let skew_box = |x: f32, y: f32, w: f32, h: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>, dashed: bool| {
                let q = skew_quad(l.r(WX + x, WY + y, w, h), -12.0).to_vec();
                if let Some(f) = fill {
                    p.add(Shape::convex_polygon(q.clone(), f, Stroke::NONE));
                }
                if let Some((sw, c)) = stroke {
                    if dashed {
                        let mut pts = q.clone();
                        pts.push(q[0]);
                        p.add(Shape::dashed_line(&pts, l.stroke(sw, c), l.s(5.0), l.s(4.0)));
                    } else {
                        p.add(Shape::closed_line(q, l.stroke(sw, c)));
                    }
                }
            };
            // ---- cabecera (como la de teclado)
            txt(&tx(&format!("// AJUSTES DEL JUEGO · {}", d.pc.to_uppercase()), &format!("// GAME SETTINGS · {}", d.pc.to_uppercase())), mono(), 14.0, 4.0, G4, 44.0, 24.0, Align2::LEFT_TOP);
            txt(&tx(&format!("CONTROLES · {}", d.game.to_uppercase()), &format!("CONTROLS · {}", d.game.to_uppercase())), bc(), 60.0, 0.0, B, 44.0, 42.0, Align2::LEFT_TOP);
            let gx = galley(&p, &l, "ESC", bc(), 20.0, 0.0, N);
            let xw = gx.size().x / l.scale + 24.0;
            let rx = hit(WW - 28.0 - xw, 28.0, xw, 28.0, "esc");
            skew_box(WW - 28.0 - xw, 28.0, xw, 28.0, Some(if rx.hovered() { Color32::WHITE } else { B }), None, false);
            txt("ESC", bc(), 20.0, 0.0, N, WW - 28.0 - xw / 2.0, 42.0, Align2::CENTER_CENTER);
            if rx.clicked() {
                act = Some(Act::Close);
            }
            let mut x = 44.0;
            for (i, t) in [tx("POR DEFECTO", "DEFAULT"), tx("PERSONALIZADOS · SOLO ESTE JUEGO", "CUSTOM · THIS GAME ONLY")].iter().enumerate() {
                let g = galley(&p, &l, t, bc(), 20.0, 0.0, B);
                let w = g.size().x / l.scale + 28.0;
                let on = d.custom == (i == 1);
                let r = hit(x, 122.0, w, 28.0, &format!("tab{i}"));
                if on {
                    skew_box(x, 122.0, w, 28.0, Some(B), None, false);
                } else {
                    skew_box(x, 122.0, w, 28.0, None, Some((2.0, if r.hovered() { G5 } else { G3 })), false);
                }
                txt(t, bc(), 20.0, 0.0, if on { N } else if r.hovered() { B } else { G5 }, x + w / 2.0, 136.0, Align2::CENTER_CENTER);
                if r.clicked() && !on {
                    act = Some(Act::Custom(i == 1));
                    sfx::play("mover");
                }
                x += w + 8.0;
            }
            if self.sections(&p, &l, ui, ctx, WX + 44.0, WY + 168.0) {
                sfx::play("pestana");
            }
            // ---- zona del dibujo
            let zone = l.r(WX + ZX, WY + ZY, ZW, ZH);
            p.rect_filled(zone, 0.0, D1);
            p.rect_stroke(zone, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Outside);
            let pz = p.with_clip_rect(zone.intersect(screen));
            let ox = (ZW - 1600.0 * K) / 2.0;
            let pt = |x: f32, y: f32| l.p(WX + ZX + ox + (x + 300.0) * K, WY + ZY + (y - 20.0) * K);
            let sk = |v: f32| l.s(v * K);
            let poly = |pts: &[(f32, f32)], fill: Color32| {
                pz.add(Shape::convex_polygon(pts.iter().map(|(x, y)| pt(*x, *y)).collect(), fill, Stroke::NONE));
            };
            let outline = |pts: &[(f32, f32)], w: f32, c: Color32| {
                pz.add(Shape::closed_line(pts.iter().map(|(x, y)| pt(*x, *y)).collect(), Stroke::new(sk(w).max(1.0), c)));
            };
            let mirror = |pts: &[(f32, f32)]| -> Vec<(f32, f32)> { pts.iter().rev().map(|(x, y)| (1000.0 - x, *y)).collect() };
            // cuerpo: (cóncavo) centro + dos asas
            let body = [(150.0, 300.0), (240.0, 150.0), (760.0, 150.0), (850.0, 300.0), (905.0, 530.0), (800.0, 610.0), (690.0, 470.0), (310.0, 470.0), (200.0, 610.0), (95.0, 530.0)];
            let center = [(150.0, 300.0), (240.0, 150.0), (760.0, 150.0), (850.0, 300.0), (690.0, 470.0), (310.0, 470.0)];
            let grip = [(150.0, 300.0), (310.0, 470.0), (200.0, 610.0), (95.0, 530.0)];
            let grip_r = mirror(&grip);
            let shadow = B.gamma_multiply(0.12);
            for part in [&center[..], &grip[..], &grip_r[..]] {
                poly(&part.iter().map(|(x, y)| (x + 16.0, y + 16.0)).collect::<Vec<_>>(), shadow);
            }
            let lt = [(236.0, 150.0), (262.0, 78.0), (372.0, 70.0), (380.0, 150.0)];
            for (pts, b) in [(lt.to_vec(), LT), (mirror(&lt), RT)] {
                poly(&pts, N);
                outline(&pts, 5.0, B);
                let _ = b;
            }
            let lb_a = [(214.0, 186.0), (244.0, 124.0), (250.0, 160.0)];
            let lb_b = [(244.0, 124.0), (400.0, 118.0), (404.0, 150.0), (250.0, 160.0)];
            let lb = [(214.0, 186.0), (244.0, 124.0), (400.0, 118.0), (404.0, 150.0), (250.0, 160.0)];
            for (a, bq, o) in [(lb_a.to_vec(), lb_b.to_vec(), lb.to_vec()), (mirror(&lb_a), mirror(&lb_b), mirror(&lb))] {
                poly(&a, B);
                poly(&bq, B);
                outline(&o, 3.0, N);
            }
            for part in [&center[..], &grip[..], &grip_r[..]] {
                poly(part, N);
            }
            outline(&body, 7.0, B);
            // semitono en los laterales
            for side in [[(120.0, 470.0), (170.0, 330.0), (210.0, 330.0), (160.0, 560.0)], [(880.0, 470.0), (830.0, 330.0), (790.0, 330.0), (840.0, 560.0)]] {
                let inside = |x: f32, y: f32| {
                    let mut s = 0i32;
                    for i in 0..4 {
                        let (a, b) = (side[i], side[(i + 1) % 4]);
                        let c = (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
                        s += if c > 0.0 { 1 } else { -1 };
                    }
                    s.abs() == 4
                };
                let mut yy = 330.0;
                while yy < 560.0 {
                    let mut xx = 114.0;
                    while xx < 890.0 {
                        if inside(xx, yy) {
                            pz.circle_filled(pt(xx, yy), sk(2.2), B.gamma_multiply(0.35));
                        }
                        xx += 12.0;
                    }
                    yy += 12.0;
                }
            }
            // placa J1 y franjas
            poly(&[(420.0, 168.0), (600.0, 160.0), (590.0, 200.0), (410.0, 206.0)], B);
            {
                let g = galley(&pz, &l, "J1 · BRIDGE;GATE", bc(), 30.0 * K, 0.0, N);
                let c = pt(505.0, 184.0);
                pz.add(egui::epaint::TextShape::new(c - g.size() / 2.0, g, N).with_angle(-2f32.to_radians()));
            }
            poly(&[(440.0, 440.0), (560.0, 424.0), (572.0, 452.0), (452.0, 466.0)], B);
            let s1 = [(96.0, 528.0), (150.0, 300.0), (178.0, 300.0), (132.0, 470.0)];
            let s2 = [(96.0, 528.0), (132.0, 470.0), (206.0, 600.0), (200.0, 610.0)];
            for pts in [s1.to_vec(), s2.to_vec(), mirror(&s1), mirror(&s2)] {
                poly(&pts, B.gamma_multiply(0.9));
            }
            // estrella
            {
                let rel = [(0.0, 0.0), (8.0, 22.0), (22.0, 2.0), (-18.0, 13.0), (7.0, 22.0), (-19.0, -13.0), (-19.0, 13.0), (7.0, -22.0), (-18.0, -13.0), (22.0, -2.0)];
                let (mut cx, mut cy) = (500.0f32, 306.0f32);
                let (sa, ca) = 12f32.to_radians().sin_cos();
                let pts: Vec<Pos2> = rel.iter().map(|(dx, dy)| {
                    cx += dx;
                    cy += dy;
                    let (rx, ry) = (cx - 500.0, cy - 330.0);
                    pt(500.0 + rx * ca - ry * sa, 330.0 + rx * sa + ry * ca)
                }).collect();
                pz.add(Shape::closed_line(pts, Stroke::new(sk(3.0).max(1.0), B)));
            }
            // cruceta
            let dpad = |b: u32| -> Vec<(f32, f32)> {
                let (cx, cy, s) = (276.0, 262.0, 36.0);
                let (a, bb, w) = (s * 0.42, s * 1.25, s * 0.5);
                match b {
                    UP => vec![(cx - w, cy - bb), (cx + w, cy - bb), (cx + w, cy - a), (cx, cy - a * 0.4), (cx - w, cy - a)],
                    DOWN => vec![(cx - w, cy + a), (cx, cy + a * 0.4), (cx + w, cy + a), (cx + w, cy + bb), (cx - w, cy + bb)],
                    LEFT => vec![(cx - bb, cy - w), (cx - a, cy - w), (cx - a * 0.4, cy), (cx - a, cy + w), (cx - bb, cy + w)],
                    _ => vec![(cx + a, cy - w), (cx + bb, cy - w), (cx + bb, cy + w), (cx + a, cy + w), (cx + a * 0.4, cy)],
                }
            };
            let flash = |b: u32| -> f32 {
                self.pulses.iter().filter(|(k, _)| *k == b).map(|(_, t)| 1.0 - (t.elapsed().as_secs_f32() / 0.5).min(1.0)).fold(0.0, f32::max)
            };
            let lit = |c: Color32, f: f32| if f > 0.0 { lerp_col(c, Color32::WHITE, f) } else { c };
            for b in [UP, DOWN, LEFT, RIGHT] {
                let pts = dpad(b);
                let f = flash(b);
                poly(&pts, lit(N, f));
                outline(&pts, 4.0, B);
            }
            // sticks
            for (b, quad, inner, lab) in [
                (LS, [(370.0, 330.0), (452.0, 318.0), (470.0, 398.0), (386.0, 410.0)], [(388.0, 340.0), (444.0, 332.0), (456.0, 388.0), (400.0, 396.0)], "L"),
                (RS, [(548.0, 318.0), (630.0, 330.0), (614.0, 410.0), (530.0, 398.0)], [(556.0, 332.0), (612.0, 340.0), (600.0, 396.0), (544.0, 388.0)], "R"),
            ] {
                let f = flash(b);
                poly(&quad, B);
                poly(&inner, lit(N, f));
                let c = if b == LS { (422.0, 364.0) } else { (578.0, 364.0) };
                let g = galley(&pz, &l, lab, bc(), 26.0 * K, 0.0, B);
                pz.galley(pt(c.0, c.1) - g.size() / 2.0, g, B);
            }
            // botones de la cara
            for (b, x0, y0) in [(Y, 704.0, 182.0), (PB, 756.0, 232.0), (A, 704.0, 282.0), (X, 652.0, 232.0)] {
                let q = [(x0, y0), (x0 + 42.0, y0 + 6.0), (x0 + 36.0, y0 + 48.0), (x0 - 6.0, y0 + 42.0)];
                let f = flash(b);
                poly(&q, lit(B, f));
                outline(&q, 3.0, N);
                let c = pt(x0 + 18.0, y0 + 24.0);
                if ps {
                    ps_glyph(&pz, c, sk(22.0), b, N, sk(3.5));
                } else {
                    let g = galley(&pz, &l, xn(b), bc(), 30.0 * K, 0.0, N);
                    pz.galley(c - g.size() / 2.0, g, N);
                }
            }
            for (b, q) in [(BACK, [(420.0, 236.0), (466.0, 232.0), (462.0, 252.0), (416.0, 256.0)]), (START, [(534.0, 232.0), (580.0, 236.0), (584.0, 256.0), (538.0, 252.0)])] {
                poly(&q, lit(N, flash(b)));
                outline(&q, 3.0, B);
            }
            poly(&[(478.0, 270.0), (500.0, 250.0), (522.0, 270.0), (500.0, 290.0)], B);
            // gatillos y bumpers iluminados
            for (b, pts) in [(LT, lt.to_vec()), (RT, mirror(&lt))] {
                let f = flash(b);
                if f > 0.0 {
                    poly(&pts, Color32::WHITE.gamma_multiply(f));
                }
            }
            for (b, a, bq) in [(LB, lb_a.to_vec(), lb_b.to_vec()), (RB, mirror(&lb_a), mirror(&lb_b))] {
                let f = flash(b);
                if f > 0.0 {
                    poly(&a, Color32::WHITE.gamma_multiply(f));
                    poly(&bq, Color32::WHITE.gamma_multiply(f));
                }
            }
            // ---- etiquetas con líneas guía
            let (pw, ph) = (250.0f32, 46.0f32);
            let skew = (8f32).to_radians().tan() * ph;
            let mut clicked: Option<u32> = None;
            for left in [true, false] {
                let mut ks: Vec<u32> = ORD.iter().copied().filter(|b| at(*b).2 == left).collect();
                ks.sort_by(|a, b| {
                    let (aa, bb) = (at(*a), at(*b));
                    aa.1.partial_cmp(&bb.1).unwrap().then(((aa.0 - bb.0) * if left { 1.0 } else { -1.0 }).partial_cmp(&0.0).unwrap())
                });
                let n = ks.len();
                let step = (736.0 - 92.0 - ph) / (n as f32 - 1.0);
                for (i, b) in ks.iter().copied().enumerate() {
                    let y = 92.0 + i as f32 * step;
                    let (ax, ay, _) = at(b);
                    let x = if left { -270.0 } else { 1020.0 };
                    let ex = if left { x + pw } else { x };
                    let bx = if left { (ax - 26.0).min(-10.0 + i as f32 * 3.0) } else { (ax + 26.0).max(1010.0 - i as f32 * 3.0) };
                    let ym = y + ph / 2.0;
                    let (dx, dy) = (bx - ax, ym - ay);
                    let dl = (dx * dx + dy * dy).sqrt().max(1.0);
                    let r = radius(b);
                    let (sx, sy) = (ax + dx / dl * r, ay + dy / dl * r);
                    let changed = map(b) != b;
                    let f = flash(b);
                    let lc = if f > 0.0 { Color32::WHITE } else if changed { B } else { GL };
                    pz.add(Shape::line(vec![pt(sx, sy), pt(bx, ym), pt(ex, ym)], Stroke::new(sk(if f > 0.0 { 3.0 } else { 2.0 }).max(1.0), lc)));
                    pz.circle_filled(pt(sx, sy), sk(4.0), B);
                    // placa
                    let q = vec![pt(x, y), pt(x + pw, y), pt(x + pw - skew, y + ph), pt(x - skew, y + ph)];
                    let sel = self.psel == Some(b);
                    let (fill, st, kc, vc) = if f > 0.0 {
                        (Color32::WHITE, Color32::WHITE, N, N)
                    } else if changed {
                        (B, B, N, G3)
                    } else {
                        (N, G3, B, G4)
                    };
                    pz.add(Shape::convex_polygon(q.clone(), fill, Stroke::NONE));
                    if sel {
                        dashed_loop(&pz, &q, Stroke::new(sk(3.0).max(1.0), B), sk(8.0), sk(5.0), el * 22.0 * K);
                    } else {
                        pz.add(Shape::closed_line(q.clone(), Stroke::new(sk(2.0).max(1.0), st)));
                    }
                    let cy = pt(0.0, ym).y;
                    let nx = pt(x + 12.0 - skew / 2.0, 0.0).x;
                    let wname = draw_name(&pz, &l, ps, b, pos2(nx, cy), 21.0 * K, kc);
                    let g = galley(&pz, &l, &format!(" → {}", xn(map(b))), bc(), 21.0 * K, 0.0, kc);
                    let gw = g.size().x;
                    pz.galley(pos2(nx + wname, cy - g.size().y / 2.0), g, kc);
                    let right = pt(x + pw - 10.0 - skew / 2.0, 0.0).x;
                    let room = right - (nx + wname + gw + l.s(8.0));
                    let u = fit_text(&pz, &l, &uso(map(b)), mono(), 13.0 * K, 1.5 * K, room);
                    if !u.is_empty() {
                        let g = galley(&pz, &l, &u, mono(), 13.0 * K, 1.5 * K, vc);
                        pz.galley(pos2(right - g.size().x, cy - g.size().y / 2.0), g, vc);
                    }
                    let pr = Rect::from_min_max(pt(x - skew, y), pt(x + pw, y + ph));
                    let rp = ui.interact(pr.intersect(zone), ui.id().with(("zzpl", b)), egui::Sense::click());
                    hover_own(&rp);
                    if rp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if rp.clicked() {
                        clicked = Some(b);
                    }
                    // clic en el botón del dibujo
                    let br = Rect::from_center_size(pt(ax, ay), egui::vec2(sk(r * 1.6), sk(r * 1.6)));
                    let rb = ui.interact(br, ui.id().with(("zzbt", b)), egui::Sense::click());
                    hover_own(&rb);
                    if rb.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if rb.clicked() {
                        clicked = Some(b);
                    }
                }
            }
            // anillos de prueba y botón elegido
            for (b, t) in &self.pulses {
                let k = (t.elapsed().as_secs_f32() / 0.6).min(1.0);
                let e = 1.0 - (1.0 - k).powi(3);
                let (ax, ay, _) = at(*b);
                pz.circle_stroke(pt(ax, ay), sk(18.0 + 46.0 * e), Stroke::new(sk(8.0 - 6.0 * e).max(1.0), Color32::WHITE.gamma_multiply(1.0 - k)));
            }
            if let Some(b) = self.psel {
                let (ax, ay, _) = at(b);
                let pts: Vec<Pos2> = (0..=48).map(|i| {
                    let a = i as f32 / 48.0 * std::f32::consts::TAU + el * 1.2;
                    pt(ax + 38.0 * a.cos(), ay + 38.0 * a.sin())
                }).collect();
                pz.add(Shape::dashed_line(&pts, Stroke::new(sk(3.0).max(1.0), B), sk(6.0), sk(5.0)));
            }
            // textos de la zona
            let det = match &d.pad_name {
                Some(n) => tx(&format!("MANDO DETECTADO · {}", n.to_uppercase()), &format!("CONTROLLER FOUND · {}", n.to_uppercase())),
                None => tx("NO HAY NINGÚN MANDO CONECTADO", "NO CONTROLLER CONNECTED"),
            };
            if d.pad_name.is_some() && blink || d.pad_name.is_none() {
                p.circle_filled(l.p(WX + ZX + 23.0, WY + ZY + 21.0), l.s(5.0), if d.pad_name.is_some() { B } else { G4 });
            }
            txt(&det, mono(), 13.0, 2.0, G5, ZX + 36.0, ZY + 21.0, Align2::LEFT_CENTER);
            let last = match self.last {
                Some(b) => {
                    let n = if ps && psn(b).is_empty() { ["✕", "○", "□", "△"][[A, PB, X, Y].iter().position(|k| *k == b).unwrap_or(0)].to_string() } else if ps { psn(b).to_string() } else { xn(b).to_string() };
                    tx(&format!("{n} → EL JUEGO RECIBE {}", xn(map(b))), &format!("{n} → THE GAME GETS {}", xn(map(b))))
                }
                None => "—".into(),
            };
            let r = txt(&tx("PULSA CUALQUIER BOTÓN DEL MANDO PARA PROBARLO · ", "PRESS ANY BUTTON TO TRY IT · "), mono(), 13.0, 2.0, G4, ZX + 18.0, ZY + ZH - 20.0, Align2::LEFT_CENTER);
            txt(&last, mono(), 13.0, 2.0, B, l.inv(r.max).x - WX, ZY + ZH - 20.0, Align2::LEFT_CENTER);
            let r2 = txt(&tx("IGUAL", "SAME"), mono(), 12.0, 2.0, G4, ZX + ZW - 16.0, ZY + ZH - 20.0, Align2::RIGHT_CENTER);
            let x2 = l.inv(r2.min).x - WX - 30.0;
            p.add(Shape::closed_line(skew_quad(l.r(WX + x2, WY + ZY + ZH - 26.0, 22.0, 12.0), -12.0).to_vec(), l.stroke(2.0, G3)));
            let r3 = txt(&tx("CAMBIADO", "CHANGED"), mono(), 12.0, 2.0, G4, x2 - 16.0, ZY + ZH - 20.0, Align2::RIGHT_CENTER);
            let x3 = l.inv(r3.min).x - WX - 30.0;
            p.add(Shape::convex_polygon(skew_quad(l.r(WX + x3, WY + ZY + ZH - 26.0, 22.0, 12.0), -12.0).to_vec(), B, Stroke::NONE));
            // ---- lista
            let (lx, lw) = (1222.0, 536.0);
            let cols = [lx + 12.0, lx + 12.0 + 176.0, lx + 12.0 + 216.0];
            txt(&tx("PULSAS", "YOU PRESS"), mono(), 12.0, 3.0, G4, cols[0], ZY, Align2::LEFT_TOP);
            txt(&tx("EL JUEGO RECIBE", "THE GAME GETS"), mono(), 12.0, 3.0, G4, cols[2], ZY, Align2::LEFT_TOP);
            p.rect_filled(l.r(WX + lx, WY + ZY + 21.0, lw, 2.0), 0.0, G3);
            for (i, b) in ORD.iter().copied().enumerate() {
                let y = ZY + 25.0 + i as f32 * ROW;
                let rr = l.r(WX + lx, WY + y, lw, ROW);
                let sel = self.psel == Some(b);
                let f = flash(b);
                let changed = map(b) != b;
                if sel {
                    p.rect_filled(rr, 0.0, D2);
                    p.rect_filled(l.r(WX + lx, WY + y, 4.0, ROW), 0.0, B);
                } else if f > 0.0 {
                    p.rect_filled(rr, 0.0, B.gamma_multiply(0.13 * f + 0.0));
                } else if i % 2 == 1 {
                    p.rect_filled(rr, 0.0, D1);
                }
                let cy = l.p(0.0, WY + y + ROW / 2.0).y;
                let dim = if d.custom { 1.0 } else { 0.6 };
                let nc = if f > 0.0 { Color32::WHITE } else { B.gamma_multiply(dim) };
                let w = draw_name(&p, &l, ps, b, pos2(l.p(WX + cols[0], 0.0).x, cy), 19.0, nc);
                if ps && !matches!(b, UP | DOWN | LEFT | RIGHT) {
                    let g = galley(&p, &l, xn(b), mono(), 12.0, 1.0, G4);
                    p.galley(pos2(l.p(WX + cols[0], 0.0).x + w + l.s(8.0), cy - g.size().y / 2.0), g, G4);
                }
                txt("→", mono(), 16.0, 0.0, G4, cols[1], y + ROW / 2.0, Align2::LEFT_CENTER);
                let lab = if sel { tx("PULSA EN EL MANDO…", "PRESS ON THE CONTROLLER…") } else {
                    let u = uso(map(b));
                    if u.is_empty() { xn(map(b)).to_string() } else { format!("{} · {}", xn(map(b)), u) }
                };
                let lab = fit_text(&p, &l, &lab, bc(), 17.0, 0.0, l.s(lw - 216.0 - 12.0 - 110.0));
                let g = galley(&p, &l, &lab, bc(), 17.0, 0.0, B);
                let kw = g.size().x / l.scale + 20.0;
                let ky = y + (ROW - 24.0) / 2.0;
                if sel {
                    let c = if blink { B } else { B.gamma_multiply(0.35) };
                    skew_box(cols[2], ky, kw, 24.0, None, Some((2.0, c)), true);
                    txt(&lab, bc(), 17.0, 0.0, c, cols[2] + kw / 2.0, ky + 12.0, Align2::CENTER_CENTER);
                } else if changed {
                    skew_box(cols[2] + 3.0, ky + 3.0, kw, 24.0, Some(G3), None, false);
                    skew_box(cols[2], ky, kw, 24.0, Some(B), None, false);
                    txt(&lab, bc(), 17.0, 0.0, N, cols[2] + kw / 2.0, ky + 12.0, Align2::CENTER_CENTER);
                    txt(&tx("CAMBIADO", "CHANGED"), mono(), 11.0, 2.0, G4, lx + lw - 12.0, y + ROW / 2.0, Align2::RIGHT_CENTER);
                } else {
                    skew_box(cols[2], ky, kw, 24.0, None, Some((2.0, G3)), false);
                    txt(&lab, bc(), 17.0, 0.0, B.gamma_multiply(dim), cols[2] + kw / 2.0, ky + 12.0, Align2::CENTER_CENTER);
                }
                let rp = ui.interact(rr, ui.id().with(("zzfl", b)), egui::Sense::click());
                hover_own(&rp);
                if rp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if rp.clicked() {
                    clicked = Some(b);
                }
            }
            if let Some(b) = clicked {
                self.psel = if self.psel == Some(b) { None } else { Some(b) };
                if self.psel.is_some() && !d.custom {
                    act = Some(Act::Custom(true));
                }
                sfx::play("tic");
            }
            // ---- opciones
            let cw = (ZW - 36.0) / 3.0;
            let oy = 806.0;
            let cards = [
                (tx("STICK DERECHO", "RIGHT STICK"), tx("Invertir la Y", "Invert Y"), tx("Arriba mira hacia abajo, como en un avión.", "Up looks down, like flying a plane.")),
                (tx("STICKS", "STICKS"), tx("Cambiar los sticks", "Swap the sticks"), tx("El izquierdo hace de derecho y al revés.", "The left one works as the right one and vice versa.")),
                (tx("VIBRACIÓN", "VIBRATION"), tx("Fuerza", "Strength"), tx("Lo que vibra el mando en este juego.", "How much the controller rumbles in this game.")),
            ];
            for (i, (h, b, s)) in cards.iter().enumerate() {
                let cx = ZX + i as f32 * (cw + 18.0);
                let r = l.r(WX + cx, WY + oy, cw, 104.0);
                p.rect_filled(r, 0.0, D1);
                p.rect_stroke(r, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Outside);
                txt(h, mono(), 12.0, 3.0, G4, cx + 18.0, oy + 14.0, Align2::LEFT_TOP);
                txt(b, bc(), 24.0, 0.0, B, cx + 18.0, oy + 32.0, Align2::LEFT_TOP);
                txt(s, inter(), 13.0, 0.0, G4, cx + 18.0, oy + 68.0, Align2::LEFT_TOP);
                if i < 2 {
                    let on = if i == 0 { d.invert_ry } else { d.swap_sticks } && d.custom;
                    let (sx, sy) = (cx + cw - 18.0 - 62.0, oy + 40.0);
                    let rs = hit(sx, sy, 62.0, 28.0, &format!("sw{i}"));
                    let q = skew_quad(l.r(WX + sx, WY + sy, 62.0, 28.0), -12.0).to_vec();
                    if on {
                        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
                        p.add(Shape::convex_polygon(skew_quad(l.r(WX + sx + 32.0, WY + sy + 7.0, 22.0, 14.0), -12.0).to_vec(), N, Stroke::NONE));
                    } else {
                        p.add(Shape::closed_line(q, l.stroke(3.0, G5)));
                        p.add(Shape::convex_polygon(skew_quad(l.r(WX + sx + 7.0, WY + sy + 7.0, 22.0, 14.0), -12.0).to_vec(), G5, Stroke::NONE));
                    }
                    if rs.clicked() {
                        act = Some(if i == 0 { Act::PadInvert(!on) } else { Act::PadSwap(!on) });
                        sfx::play("interruptor");
                    }
                } else {
                    let labs = [tx("NO", "OFF"), tx("BAJA", "LOW"), tx("MEDIA", "MED"), tx("ALTA", "HIGH")];
                    let ws: Vec<f32> = labs.iter().map(|s| galley(&p, &l, s, bc(), 15.0, 0.0, B).size().x / l.scale + 18.0).collect();
                    let mut vx = cx + cw - 18.0 - ws.iter().sum::<f32>() - 5.0 * 3.0;
                    let cur = if d.custom { d.vibra } else { 3 };
                    for (j, s) in labs.iter().enumerate() {
                        let w = ws[j];
                        let rv = hit(vx, oy + 42.0, w, 24.0, &format!("vib{j}"));
                        let on = cur as usize == j;
                        if on {
                            skew_box(vx, oy + 42.0, w, 24.0, Some(B), None, false);
                        } else {
                            skew_box(vx, oy + 42.0, w, 24.0, None, Some((2.0, if rv.hovered() { G5 } else { G3 })), false);
                        }
                        txt(s, bc(), 15.0, 0.0, if on { N } else { G5 }, vx + w / 2.0, oy + 54.0, Align2::CENTER_CENTER);
                        if rv.clicked() && !on {
                            act = Some(Act::PadVibra(j as u8));
                            sfx::play("tic");
                        }
                        vx += w + 5.0;
                    }
                }
            }
            // aviso
            let r = txt(&tx("ELIGE UN BOTÓN Y PULSA EN EL MANDO EL QUE QUIERES QUE LE LLEGUE · ", "PICK A BUTTON, THEN PRESS THE ONE THE GAME SHOULD GET · "), mono(), 14.0, 1.0, G5, 44.0, 938.0, Align2::LEFT_CENTER);
            let ax = l.inv(r.max).x - WX;
            let g = galley(&p, &l, "ESC", mono(), 14.0, 1.0, B);
            let ew = g.size().x / l.scale + 16.0;
            p.rect_filled(l.r(WX + ax, WY + 926.0, ew, 24.0), 0.0, D2);
            txt("ESC", mono(), 14.0, 1.0, B, ax + 8.0, 938.0, Align2::LEFT_CENTER);
            txt(&tx(" CANCELA · MANTÉN START PARA SALIR", " CANCELS · HOLD START TO LEAVE"), mono(), 14.0, 1.0, G5, ax + ew, 938.0, Align2::LEFT_CENTER);
            // pie
            let (fx, fy) = (lx, 870.0);
            let lab = tx("RESTABLECER", "RESET");
            let g = galley(&p, &l, &lab, bc(), 26.0, 0.0, B);
            let w = g.size().x / l.scale + 44.0 + 16.0;
            let rr = hit(fx, fy, w, 40.0, "rest");
            skew_box(fx, fy, w, 40.0, if rr.hovered() && d.custom { Some(B) } else { None }, Some((2.0, if d.custom { G4 } else { G3 })), false);
            let c = if !d.custom { G3 } else if rr.hovered() { N } else { B };
            let r = txt(&lab, bc(), 26.0, 0.0, c, fx + 22.0, fy + 20.0, Align2::LEFT_CENTER);
            txt("R", mono(), 12.0, 2.0, c.gamma_multiply(0.7), l.inv(r.max).x - WX + 8.0, fy + 21.0, Align2::LEFT_CENTER);
            if rr.clicked() && d.custom {
                act = Some(Act::PadReset);
                sfx::play("volver");
            }
            let lab = tx("LISTO", "DONE");
            let g = galley(&p, &l, &lab, bc(), 26.0, 0.0, N);
            let w = g.size().x / l.scale + 44.0 + 54.0;
            let gx = lx + lw - w;
            let rr = hit(gx, fy, w, 40.0, "listo");
            skew_box(gx + 6.0, fy + 6.0, w, 40.0, Some(G3), None, false);
            skew_box(gx, fy, w, 40.0, Some(if rr.hovered() { Color32::WHITE } else { B }), None, false);
            let r = txt(&lab, bc(), 26.0, 0.0, N, gx + 22.0, fy + 20.0, Align2::LEFT_CENTER);
            txt("ENTER", mono(), 12.0, 2.0, G3, l.inv(r.max).x - WX + 8.0, fy + 21.0, Align2::LEFT_CENTER);
            if rr.clicked() {
                act = Some(Act::Close);
            }
            let r = txt("●", mono(), 12.0, 0.0, B, lx, 950.0, Align2::LEFT_CENTER);
            txt(&tx(&format!(" SE GUARDA SOLO · SOLO PARA {}", d.game.to_uppercase()), &format!(" SAVED AUTOMATICALLY · ONLY FOR {}", d.game.to_uppercase())), mono(), 12.0, 2.0, G4, l.inv(r.max).x - WX, 950.0, Align2::LEFT_CENTER);
            if veil.clicked() && !ui.rect_contains_pointer(win) {
                act = Some(Act::Close);
            }
        });
        act
    }
}

fn lerp_col(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Recorta un texto (con «…») para que quepa en `room` píxeles de pantalla.
fn fit_text(p: &Painter, l: &Lienzo, s: &str, fam: FontFamily, px: f32, sp: f32, room: f32) -> String {
    if room <= 0.0 {
        return String::new();
    }
    if galley(p, l, s, fam.clone(), px, sp, B).size().x <= room {
        return s.to_string();
    }
    let ch: Vec<char> = s.chars().collect();
    for n in (1..ch.len()).rev() {
        let t: String = ch[..n].iter().collect::<String>().trim_end().to_string() + "…";
        if galley(p, l, &t, fam.clone(), px, sp, B).size().x <= room {
            return t;
        }
    }
    String::new()
}

/// Contorno discontinuo que «corre» (hormigas): la línea cerrada empieza `phase` más adelante.
fn dashed_loop(p: &Painter, q: &[Pos2], st: Stroke, dash: f32, gap: f32, phase: f32) {
    let mut pts: Vec<Pos2> = q.to_vec();
    pts.push(q[0]);
    let per = (pts.windows(2).map(|w| (w[1] - w[0]).length()).sum::<f32>()).max(1.0);
    let off = phase.rem_euclid(dash + gap).min(per);
    // (desplazar el principio por el perímetro)
    let mut acc = 0.0;
    let mut start = Vec::new();
    for w in pts.windows(2) {
        let len = (w[1] - w[0]).length();
        if acc + len >= off && start.is_empty() {
            let t = (off - acc) / len.max(0.001);
            start.push(w[0] + (w[1] - w[0]) * t);
        }
        if !start.is_empty() {
            start.push(w[1]);
        }
        acc += len;
    }
    let mut acc = 0.0;
    for w in pts.windows(2) {
        let len = (w[1] - w[0]).length();
        if acc + len < off {
            start.push(w[1]);
        } else {
            let t = (off - acc) / len.max(0.001);
            start.push(w[0] + (w[1] - w[0]) * t);
            break;
        }
        acc += len;
    }
    p.add(Shape::dashed_line(&start, st, dash, gap));
}

/// Símbolo de PlayStation dibujado (✕ ○ □ △): la letra no está en las fuentes.
fn ps_glyph(p: &Painter, c: Pos2, size: f32, b: u32, col: Color32, w: f32) {
    let h = size / 2.0;
    let st = Stroke::new(w.max(1.0), col);
    match b {
        A => {
            p.line_segment([c + egui::vec2(-h * 0.8, -h * 0.8), c + egui::vec2(h * 0.8, h * 0.8)], st);
            p.line_segment([c + egui::vec2(h * 0.8, -h * 0.8), c + egui::vec2(-h * 0.8, h * 0.8)], st);
        }
        PB => {
            p.circle_stroke(c, h * 0.85, st);
        }
        X => {
            p.rect_stroke(Rect::from_center_size(c, egui::vec2(size * 0.8, size * 0.8)), 0.0, st, egui::StrokeKind::Middle);
        }
        _ => {
            p.add(Shape::closed_line(vec![c + egui::vec2(0.0, -h * 0.9), c + egui::vec2(h * 0.95, h * 0.7), c + egui::vec2(-h * 0.95, h * 0.7)], st));
        }
    }
}

/// Escribe el nombre del botón en tu mando (centrado en vertical en `at.y`) y devuelve su ancho.
fn draw_name(p: &Painter, l: &Lienzo, ps: bool, b: u32, at: Pos2, px: f32, c: Color32) -> f32 {
    if ps && psn(b).is_empty() {
        let s = l.s(px * 0.8);
        ps_glyph(p, at + egui::vec2(s / 2.0, 0.0), s, b, c, l.s(px * 0.12));
        return s + l.s(2.0);
    }
    let g = galley(p, l, if ps { psn(b) } else { xn(b) }, bcb(), px, 0.0, c);
    let w = g.size().x;
    p.galley(at - egui::vec2(0.0, g.size().y / 2.0), g, c);
    w
}

impl Controles {
    /// Pestaña MANDOS DE LA SALA (zz8 ?v=re): qué mando ve el juego de cada jugador.
    /// JUGADOR | PULSA CON | EL JUEGO VE («MANDO VIRTUAL n»), J1-J8 todos iguales.
    pub fn ui_sala(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Act> {
        let l = Lienzo::fit(screen);
        let mut act = None;
        let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        if k(Key::Escape) || k(Key::Enter) {
            act = Some(Act::Close);
        }
        egui::Area::new(egui::Id::new("zz_controles")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(210));
            let win = l.r(WX, WY, WW, WH);
            p.rect_filled(win.translate(l.v(16.0, 16.0)), 0.0, G3);
            p.rect_filled(win, 0.0, N);
            p.rect_stroke(win.expand(l.s(2.0)), 0.0, l.stroke(4.0, B), egui::StrokeKind::Middle);
            let txt = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| text(&p, &l, WX + x, WY + y, an, s, fam, px, sp, c);
            // ---- cabecera (como la de las otras pestañas)
            txt(&tx(&format!("// AJUSTES DEL JUEGO · {}", d.pc.to_uppercase()), &format!("// GAME SETTINGS · {}", d.pc.to_uppercase())), mono(), 14.0, 4.0, G4, 44.0, 24.0, Align2::LEFT_TOP);
            txt(&tx(&format!("CONTROLES · {}", d.game.to_uppercase()), &format!("CONTROLS · {}", d.game.to_uppercase())), bc(), 60.0, 0.0, B, 44.0, 42.0, Align2::LEFT_TOP);
            let gx = galley(&p, &l, "ESC", bc(), 20.0, 0.0, N);
            let xw = gx.size().x / l.scale + 24.0;
            let rx = ui.interact(l.r(WX + WW - 28.0 - xw, WY + 28.0, xw, 28.0), ui.id().with(("zzs", "esc")), egui::Sense::click());
            hover_own(&rx);
            p.add(Shape::convex_polygon(skew_quad(l.r(WX + WW - 28.0 - xw, WY + 28.0, xw, 28.0), -12.0).to_vec(), if rx.hovered() { Color32::WHITE } else { B }, Stroke::NONE));
            txt("ESC", bc(), 20.0, 0.0, N, WW - 28.0 - xw / 2.0, 42.0, Align2::CENTER_CENTER);
            if rx.clicked() {
                act = Some(Act::Close);
            }
            txt(&tx("// QUÉ MANDO VE EL JUEGO DE CADA JUGADOR", "// WHICH CONTROLLER THE GAME SEES FOR EACH PLAYER"), mono(), 14.0, 4.0, G4, 44.0, 132.0, Align2::LEFT_CENTER);
            if self.sections(&p, &l, ui, ctx, WX + 44.0, WY + 168.0) {
                sfx::play("pestana");
            }
            // ---- tabla
            let (x0, w) = (44.0, 900.0);
            let (c_who, c_dev, c_arrow, c_vir) = (76.0, 300.0, 600.0, 640.0);
            for (t, cx) in [(tx("JUGADOR", "PLAYER"), c_who), (tx("PULSA CON", "PRESSES WITH"), c_dev), (tx("EL JUEGO VE", "THE GAME SEES"), c_vir)] {
                txt(&t, mono(), 12.0, 3.0, G4, x0 + cx, 248.0, Align2::LEFT_CENTER);
            }
            for (i, s) in d.seats.iter().take(8).enumerate() {
                let y = 268.0 + i as f32 * 72.0;
                let cy = y + 33.0;
                let r = l.r(WX + x0, WY + y, w, 66.0);
                let q = skew_quad(r, -8.0).to_vec();
                let free = s.device.is_empty();
                let a = if s.closed { 0.35 } else { 1.0 };
                if free {
                    let mut pts = q.clone();
                    pts.push(q[0]);
                    p.add(Shape::dashed_line(&pts, l.stroke(2.0, G3.gamma_multiply(a)), l.s(6.0), l.s(5.0)));
                } else {
                    p.add(Shape::convex_polygon(q, D2, Stroke::NONE));
                }
                // número de jugador (relleno si hay alguien; discontinuo si no)
                let jr = l.r(WX + x0 + 16.0, WY + cy - 15.0, 44.0, 30.0);
                let jq = skew_quad(jr, -12.0).to_vec();
                if free {
                    let mut pts = jq.clone();
                    pts.push(jq[0]);
                    p.add(Shape::dashed_line(&pts, l.stroke(2.0, G3.gamma_multiply(a)), l.s(4.0), l.s(3.0)));
                } else {
                    p.add(Shape::convex_polygon(jq, B, Stroke::NONE));
                }
                let g = galley(&p, &l, &format!("J{}", s.slot), bc(), 22.0, 0.0, if free { G4.gamma_multiply(a) } else { N });
                p.galley(jr.center() - g.size() / 2.0, g, N);
                let fg = if free { G4.gamma_multiply(a) } else { B };
                if free {
                    txt(&if s.closed { tx("CERRADA", "CLOSED") } else { tx("LIBRE", "FREE") }, bc(), 22.0, 0.0, fg, x0 + c_who, cy, Align2::LEFT_CENTER);
                    txt("—", mono(), 15.0, 0.0, fg, x0 + c_dev, cy, Align2::LEFT_CENTER);
                } else {
                    let clip = p.with_clip_rect(l.r(WX + x0 + c_who, WY + y, c_dev - c_who - 12.0, 66.0).intersect(p.clip_rect()));
                    text(&clip, &l, WX + x0 + c_who, WY + cy - 9.0, Align2::LEFT_CENTER, &s.name.to_uppercase(), bc(), 22.0, 0.0, B);
                    text(&clip, &l, WX + x0 + c_who, WY + cy + 13.0, Align2::LEFT_CENTER, &s.sub.to_uppercase(), mono(), 11.0, 2.0, G5);
                    let g = galley(&p, &l, &s.device.to_uppercase(), bcb(), 17.0, 0.0, B);
                    let dw = (g.size().x / l.scale + 20.0).min(c_arrow - c_dev - 16.0);
                    let dr = l.r(WX + x0 + c_dev, WY + cy - 14.0, dw, 28.0);
                    p.add(Shape::closed_line(skew_quad(dr, -12.0).to_vec(), l.stroke(2.0, G3)));
                    p.with_clip_rect(dr.intersect(p.clip_rect())).galley(dr.center() - g.size() / 2.0, g, B);
                }
                txt("→", bc(), 22.0, 0.0, G4.gamma_multiply(a), x0 + c_arrow, cy + 2.0, Align2::LEFT_CENTER);
                txt(&tx(&format!("MANDO VIRTUAL {}", s.slot), &format!("VIRTUAL PAD {}", s.slot)), bc(), 18.0, 0.0, fg, x0 + c_vir, cy - 8.0, Align2::LEFT_CENTER);
                let st = if s.closed { tx("PLAZA CERRADA", "SEAT CLOSED") } else if free { tx("SE CREA AL ENTRAR", "CREATED ON JOIN") } else { tx("LISTO", "READY") };
                txt(&st, mono(), 10.0, 2.0, G4.gamma_multiply(a), x0 + c_vir, cy + 13.0, Align2::LEFT_CENTER);
            }
            // ---- a la derecha, para qué sirve
            let hx = WX + 1010.0;
            text(&p, &l, hx, WY + 248.0, Align2::LEFT_CENTER, &tx("// CÓMO FUNCIONA", "// HOW IT WORKS"), mono(), 12.0, 3.0, G4);
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(700.0);
            job.append(&tx("Cada jugador tiene su propio mando virtual en este PC: el juego ve MANDO VIRTUAL 1, 2, 3… aunque cada uno pulse con su teclado o con el mando que tenga.", "Each player gets their own virtual controller on this PC: the game sees VIRTUAL PAD 1, 2, 3… whatever each one presses with, keyboard or controller."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 18.0), color: G5, line_height: Some(l.s(28.0)), ..Default::default() });
            p.galley(l.p(hx, WY + 268.0), p.layout_job(job), G5);
            txt(&tx("TAB · CAMBIAR DE PESTAÑA · ESC · CERRAR", "TAB · SWITCH TAB · ESC · CLOSE"), mono(), 12.0, 3.0, G4, 44.0, WH - 32.0, Align2::LEFT_CENTER);
        });
        act
    }
}
