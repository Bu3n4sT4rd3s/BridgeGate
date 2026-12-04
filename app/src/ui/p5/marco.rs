//! ZZ2 ?p=2 · Marco del perfil (prototipo `zz2_selector_color.html?p=2`): sin marco, de un color
//! (muestras, HEX, tono y brillo), degradado con los colores de la foto o el del rango.

use super::geom::{self, Af};
use super::*;
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const X0: f32 = 1010.0;
const Y0: f32 = 150.0;
const W: f32 = 820.0;
const H: f32 = 760.0;
const ROT: f32 = -1.2;

/// Las muestras del prototipo.
pub const SWATCHES: [[u8; 3]; 16] = [
    [0xF1, 0xF0, 0xEC], [0xB4, 0xB4, 0xBA], [0xE8, 0xC5, 0x47], [0xF0, 0x8A, 0x3C], [0xE5, 0x48, 0x4D], [0xD6, 0x40, 0x9F], [0x8E, 0x4E, 0xC6], [0x3E, 0x63, 0xDD],
    [0x00, 0x90, 0xFF], [0x12, 0xA5, 0x94], [0x30, 0xA4, 0x6C], [0x86, 0xEA, 0x4E], [0xC9, 0xA2, 0x7E], [0x8D, 0x6E, 0x63], [0x5B, 0x5B, 0xD6], [0x0B, 0x0B, 0x0C],
];

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn to_hsv(c: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = mx - mn;
    let h = if d == 0.0 {
        0.0
    } else if mx == r {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if mx == g {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    (h, if mx == 0.0 { 0.0 } else { d / mx }, mx)
}

fn from_hsv(h: f32, s: f32, v: f32) -> [u8; 3] {
    let c = egui::ecolor::Hsva::new(h, s, v, 1.0).to_srgb();
    [c[0], c[1], c[2]]
}

pub struct Marco {
    /// 0 sin marco, 1 de un color, 2 degradado, 3 del rango.
    pub tab: usize,
    pub color: [u8; 3],
    hue: f32,
    sat: f32,
    val: f32,
    hex: Option<String>,
    drag: u8,
    at: Instant,
}

pub enum Out {
    /// (marco como en `Card::frame`, color)
    Save(u8, [u8; 3]),
    Close,
}

/// `Card::frame` → pestaña y al revés (0 = colores de la foto, 1 = de un color, 2 = sin marco, 3 = rango).
pub fn tab_of(frame: u8) -> usize {
    match frame {
        1 => 1,
        2 => 0,
        3 => 3,
        _ => 2,
    }
}

fn frame_of(tab: usize) -> u8 {
    [2, 1, 0, 3][tab.min(3)]
}

impl Marco {
    pub fn new(frame: u8, color: [u8; 3]) -> Self {
        let (h, s, v) = to_hsv(color);
        Self { tab: tab_of(frame), color, hue: h, sat: s, val: v, hex: None, drag: 0, at: Instant::now() }
    }

    fn set(&mut self, c: [u8; 3]) {
        self.color = c;
        let (h, s, v) = to_hsv(c);
        if s > 0.0 {
            self.hue = h;
        }
        self.sat = s;
        self.val = v;
    }

    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, rank_color: [u8; 3]) -> Option<Out> {
        let l = Lienzo::fit(screen);
        let mut out = None;
        let el = self.at.elapsed().as_secs_f32();
        let a = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        if el < 0.5 || self.drag != 0 || self.hex.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // ---- teclado (escribiendo el HEX se lo come el campo)
        if let Some(h) = self.hex.as_mut() {
            let evs = ctx.input(|i| i.events.clone());
            for e in evs {
                match e {
                    egui::Event::Text(t) => {
                        for ch in t.chars().filter(|c| c.is_ascii_hexdigit()) {
                            if h.len() < 6 {
                                h.push(ch.to_ascii_uppercase());
                            }
                        }
                    }
                    egui::Event::Key { key: Key::Backspace, pressed: true, .. } => {
                        h.pop();
                    }
                    _ => {}
                }
            }
            let done = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter) || i.consume_key(egui::Modifiers::NONE, Key::Escape));
            if h.len() == 6 {
                if let Ok(v) = u32::from_str_radix(h, 16) {
                    let c = [(v >> 16) as u8, (v >> 8) as u8, v as u8];
                    if c != self.color {
                        self.set(c);
                    }
                }
            }
            if done {
                self.hex = None;
            }
        } else {
            let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if k(Key::Enter) {
                out = Some(Out::Save(frame_of(self.tab), self.color));
            }
            if k(Key::Escape) {
                out = Some(Out::Close);
            }
            if k(Key::ArrowRight) && self.tab < 3 {
                self.tab += 1;
                sfx::nav("mover");
            }
            if k(Key::ArrowLeft) && self.tab > 0 {
                self.tab -= 1;
                sfx::nav("mover");
            }
        }
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y };
        let m = base.then(Af::translate(X0 + W / 2.0, Y0 + H / 2.0 + 30.0 * (1.0 - a))).then(Af::rotate(ROT)).then(Af::translate(-W / 2.0, -H / 2.0));
        let inv = |p: Pos2| -> Pos2 {
            let det = m.a * m.d - m.b * m.c;
            let (x, y) = (p.x - m.e, p.y - m.f);
            pos2((m.d * x - m.c * y) / det, (-m.b * x + m.a * y) / det)
        };
        let ang = ROT.to_radians();
        egui::Area::new(egui::Id::new("zz2_marco")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((200.0 * a) as u8));
            let resp = ui.interact(screen, ui.id().with("zz2_all"), egui::Sense::click_and_drag());
            let lp = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).map(inv);
            let press = ctx.input(|i| i.pointer.press_origin()).map(inv);
            let clicked = resp.clicked();
            let quad = |x: f32, y: f32, w: f32, h: f32| vec![m.t(x, y), m.t(x + w, y), m.t(x + w, y + h), m.t(x, y + h)];
            let skq = |x: f32, y: f32, w: f32, h: f32, deg: f32| {
                let k = deg.to_radians().tan() * h / 2.0;
                vec![m.t(x - k, y), m.t(x + w - k, y), m.t(x + w + k, y + h), m.t(x + k, y + h)]
            };
            let put = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| -> f32 {
                let g = galley(&p, &l, s, fam, px, sp, c);
                let (w, h) = (g.size().x / l.scale, g.size().y / l.scale);
                p.add(egui::epaint::TextShape::new(m.t(x - w * an.x().to_factor(), y - h * an.y().to_factor()), g, c).with_angle(ang));
                w
            };
            let inside = |x: f32, y: f32, w: f32, h: f32| lp.is_some_and(|q| q.x >= x && q.x <= x + w && q.y >= y && q.y <= y + h);
            let mut cursor = None;
            geom::fill(&p, &quad(14.0, 14.0, W, H), Color32::BLACK.gamma_multiply(0.7 * a));
            geom::fill(&p, &quad(0.0, 0.0, W, H), Color32::from_rgb(0x14, 0x14, 0x16).gamma_multiply(a));
            geom::line(&p, &quad(2.0, 2.0, W - 4.0, H - 4.0), true, l.stroke(4.0, B.gamma_multiply(a)));
            if a < 0.3 {
                return;
            }
            let tabs = [tx("SIN MARCO", "NO FRAME"), tx("DE UN COLOR", "ONE COLOR"), tx("DEGRADADO", "GRADIENT"), tx("DEL RANGO", "RANK")];
            put(&tx("// PERFIL · EDITAR · MARCO", "// PROFILE · EDIT · FRAME"), mono(), 14.0, 4.0, G4, 34.0, 22.0, Align2::LEFT_TOP);
            put(&tabs[self.tab], bc(), 56.0, 0.0, B, 34.0, 40.0, Align2::LEFT_TOP);
            let mut x = 34.0;
            for (i, t) in tabs.iter().enumerate() {
                let g = galley(&p, &l, t, bc(), 19.0, 0.0, N);
                let w = g.size().x / l.scale + 28.0;
                let on = i == self.tab;
                let hov = inside(x, 118.0, w, 28.0);
                if on {
                    geom::fill(&p, &skq(x, 118.0, w, 28.0, -12.0), B);
                } else {
                    geom::line(&p, &skq(x, 118.0, w, 28.0, -12.0), true, l.stroke(2.0, if hov { B } else { G3 }));
                }
                put(t, bc(), 19.0, 0.0, if on { N } else if hov { B } else { G4 }, x + w / 2.0, 132.0, Align2::CENTER_CENTER);
                if hov {
                    cursor = Some(egui::CursorIcon::PointingHand);
                }
                if hov && clicked && !on {
                    self.tab = i;
                    sfx::play("mover");
                }
                x += w + 8.0;
            }
            // color del marco según la pestaña
            let fc: Option<Color32> = match self.tab {
                0 => None,
                1 => Some(rgb(self.color)),
                3 => Some(rgb(rank_color)),
                _ => Some(rgb(self.color)),
            };
            if self.tab == 1 {
                // muestras
                for (i, c) in SWATCHES.iter().enumerate() {
                    let (sx, sy) = (34.0 + (i % 8) as f32 * 84.0, 180.0 + (i / 8) as f32 * 84.0);
                    let q = skq(sx, sy, 72.0, 72.0, -10.0);
                    geom::fill(&p, &q, rgb(*c));
                    if *c == [0x0B, 0x0B, 0x0C] || *c == [0xF1, 0xF0, 0xEC] {
                        geom::line(&p, &q, true, l.stroke(2.0, G3));
                    }
                    if *c == self.color {
                        geom::line(&p, &skq(sx - 4.5, sy - 4.5, 81.0, 81.0, -10.0), true, l.stroke(3.0, B));
                    }
                    if inside(sx, sy, 72.0, 72.0) {
                        cursor = Some(egui::CursorIcon::PointingHand);
                        if clicked {
                            self.set(*c);
                            self.hex = None;
                            sfx::play("mover");
                        }
                    }
                }
                // HEX
                let hy = 370.0;
                let w1 = put("HEX", mono(), 13.0, 3.0, G4, 34.0, hy + 22.0, Align2::LEFT_CENTER);
                let ix = 34.0 + w1 + 14.0;
                let editing = self.hex.is_some();
                let shown = match &self.hex {
                    Some(h) => format!("#{h}{}", if (el * 2.0) as i32 % 2 == 0 { "_" } else { " " }),
                    None => format!("#{:02X}{:02X}{:02X}", self.color[0], self.color[1], self.color[2]),
                };
                geom::fill(&p, &quad(ix, hy, 198.0, 44.0), Color32::from_rgb(0x0B, 0x0B, 0x0C));
                geom::line(&p, &quad(ix, hy, 198.0, 44.0), true, l.stroke(2.0, if editing { B } else { G3 }));
                put(&shown, mono(), 26.0, 0.0, B, ix + 14.0, hy + 22.0, Align2::LEFT_CENTER);
                if inside(ix, hy, 198.0, 44.0) {
                    cursor = Some(egui::CursorIcon::Text);
                    if clicked && !editing {
                        self.hex = Some(String::new());
                    }
                } else if clicked && editing {
                    self.hex = None;
                }
                let mx = ix + 198.0 + 14.0;
                geom::fill(&p, &quad(mx, hy, 60.0, 44.0), rgb(self.color));
                geom::line(&p, &quad(mx, hy, 60.0, 44.0), true, l.stroke(2.0, G3));
                put(&tx("O ELIGE ABAJO", "OR PICK BELOW"), mono(), 13.0, 3.0, G4, mx + 74.0, hy + 22.0, Align2::LEFT_CENTER);
                // tono y brillo
                let (tx0, tw) = (34.0 + 124.0, 740.0 - 124.0);
                for (k, ty) in [(1u8, 440.0f32), (2, 482.0)] {
                    put(if k == 1 { "TONO" } else { "BRILLO" }, mono(), 14.0, 2.0, G4, 34.0, ty + 6.0, Align2::LEFT_CENTER);
                    let n = 48;
                    for j in 0..n {
                        let t0 = j as f32 / n as f32;
                        let c = if k == 1 { from_hsv(t0, 1.0, 1.0) } else { from_hsv(self.hue, self.sat.max(0.0), t0) };
                        geom::fill(&p, &quad(tx0 + t0 * tw, ty, tw / n as f32 + 0.6, 12.0), rgb(c));
                    }
                    let v = if k == 1 { self.hue } else { self.val };
                    let kx = tx0 + v * tw;
                    let q = skq(kx - 7.0, ty - 8.0, 14.0, 28.0, -12.0);
                    geom::fill(&p, &q, B);
                    geom::line(&p, &q, true, l.stroke(2.0, N));
                    if inside(tx0 - 8.0, ty - 10.0, tw + 16.0, 32.0) {
                        cursor = Some(egui::CursorIcon::ResizeHorizontal);
                    }
                    if resp.drag_started() && press.is_some_and(|q| q.x >= tx0 - 8.0 && q.x <= tx0 + tw + 8.0 && q.y >= ty - 10.0 && q.y <= ty + 22.0) {
                        self.drag = k;
                    }
                    let active = self.drag == k || (clicked && inside(tx0 - 8.0, ty - 10.0, tw + 16.0, 32.0));
                    if active {
                        if let Some(q) = lp {
                            let t = ((q.x - tx0) / tw).clamp(0.0, 1.0);
                            if k == 1 {
                                self.hue = t;
                                if self.sat < 0.05 {
                                    self.sat = 0.75;
                                }
                                if self.val < 0.05 {
                                    self.val = 0.9;
                                }
                            } else {
                                self.val = t;
                            }
                            self.color = from_hsv(self.hue, self.sat, self.val);
                            self.hex = None;
                        }
                    }
                }
                if !ctx.input(|i| i.pointer.primary_down()) {
                    self.drag = 0;
                }
            } else {
                let msg = match self.tab {
                    0 => tx("Tu tarjeta se ve sin marco.", "Your card shows no frame."),
                    2 => tx("El marco usa los colores de tu foto, en degradado. Si no tienes foto, tu color.", "The frame uses your photo's colors as a gradient. Without a photo, your color."),
                    _ => tx("El marco toma el color de tu rango y cambia solo cuando subes.", "The frame takes your rank's color and changes by itself when you rank up."),
                };
                let mut job = egui::text::LayoutJob::simple(msg, l.font(inter(), 20.0), B, l.s(740.0));
                job.wrap.max_width = l.s(740.0);
                let g = p.layout_job(job);
                p.add(egui::epaint::TextShape::new(m.t(34.0, 200.0), g, B).with_angle(ang));
            }
            // vista previa
            let (px, py, pw, ph) = (34.0, 540.0, 740.0, 150.0);
            geom::fill(&p, &quad(px, py, pw, ph), Color32::from_rgb(0x0B, 0x0B, 0x0C));
            geom::line(&p, &quad(px, py, pw, ph), true, l.stroke(1.0, G3));
            let c = fc.unwrap_or(G3);
            let stripe = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 0x33);
            let pv = p.with_clip_rect(Rect::from_points(&quad(px, py, pw, 60.0)).intersect(screen));
            if self.tab == 2 {
                let n = 40;
                for j in 0..n {
                    let t0 = j as f32 / n as f32;
                    let c2 = from_hsv((self.hue + t0 * 0.35).fract(), 0.6, 0.55);
                    geom::fill(&pv, &quad(px + t0 * pw, py, pw / n as f32 + 0.6, 60.0), rgb(c2));
                }
            } else {
                let mut k = -60.0;
                while k < pw {
                    let q = vec![m.t(px + k + 42.0, py), m.t(px + k + 56.0, py), m.t(px + k + 14.0, py + 60.0), m.t(px + k, py + 60.0)];
                    pv.add(Shape::convex_polygon(q, stripe, Stroke::NONE));
                    k += 28.0;
                }
            }
            if let Some(c) = fc {
                geom::line(&p, &quad(px + 4.0, py + 4.0, pw - 8.0, ph - 8.0), true, l.stroke(8.0, c));
            }
            let avc = m.t(px + 30.0 + 54.0, py + 30.0 + 54.0);
            p.circle_filled(avc, l.s(54.0), fc.unwrap_or(N));
            p.circle_filled(avc, l.s(48.0), B);
            let g = galley(&p, &l, "J", bc(), 56.0, 0.0, N);
            p.galley(avc - g.size() / 2.0, g, N);
            put(&tx("JUGADOR", "PLAYER"), bc(), 44.0, 0.0, B, px + 150.0, py + 70.0, Align2::LEFT_TOP);
            // pie
            let fy = H - 22.0 - 34.0;
            put(&tx("SOLO CAMBIA TU TARJETA", "ONLY CHANGES YOUR CARD"), mono(), 13.0, 3.0, G4, 34.0, fy + 17.0, Align2::LEFT_CENTER);
            let lab = tx("GUARDAR [ENTER]", "SAVE [ENTER]");
            let g = galley(&p, &l, &lab, bc(), 24.0, 0.0, N);
            let bw = g.size().x / l.scale + 36.0;
            let bx = W - 34.0 - bw;
            let hov = inside(bx, fy, bw, 34.0);
            geom::fill(&p, &skq(bx + 5.0, fy + 5.0, bw, 34.0, -12.0), G4);
            geom::fill(&p, &skq(bx, fy, bw, 34.0, -12.0), if hov { Color32::WHITE } else { B });
            put(&lab, bc(), 24.0, 0.0, N, bx + bw / 2.0, fy + 17.0, Align2::CENTER_CENTER);
            if hov {
                cursor = Some(egui::CursorIcon::PointingHand);
            }
            if hov && clicked {
                out = Some(Out::Save(frame_of(self.tab), self.color));
            }
            if clicked && lp.is_some_and(|q| q.x < 0.0 || q.y < 0.0 || q.x > W || q.y > H) {
                out = Some(Out::Close);
            }
            if let Some(c) = cursor {
                ctx.set_cursor_icon(c);
            }
        });
        match out {
            Some(Out::Save(..)) => sfx::play("confirmar"),
            Some(Out::Close) => sfx::play("volver"),
            None => {}
        }
        out
    }
}
