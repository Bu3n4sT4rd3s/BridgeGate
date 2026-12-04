//! ZX · Al conectar con un PC: JUGAR SOLO o CREAR UNA SESIÓN (prototipo `zx_modo.html`), encima
//! de Conectar oscurecido. «Recordar para este PC» se salta la pregunta las próximas veces.

use super::geom::{self, Af};
use super::*;
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);

pub struct Modo {
    pub pc_id: String,
    pub sel: usize,
    pub remember: bool,
    at: Instant,
    sel_at: Instant,
}

pub struct Data {
    pub pc: String,
    /// «LIBRE · IRON TIDE ABIERTO HACE 2 H»…
    pub state: String,
}

pub enum Choice {
    Solo,
    Session,
    Cancel,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Modo {
    pub fn new(pc_id: &str) -> Self {
        Self { pc_id: pc_id.into(), sel: 0, remember: false, at: Instant::now(), sel_at: Instant::now() }
    }

    fn select(&mut self, i: usize) {
        if i != self.sel {
            self.sel = i;
            self.sel_at = Instant::now();
            sfx::nav("mover");
        }
    }

    /// Se pinta en su propia capa encima de todo; devuelve la elección.
    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Choice> {
        let l = Lienzo::fit(screen);
        let mut out = None;
        let typing = ctx.text_edit_focused();
        if !typing {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::ArrowLeft) {
                self.select(0);
            }
            if k(Key::ArrowRight) {
                self.select(1);
            }
            if k(Key::Enter) {
                out = Some(if self.sel == 0 { Choice::Solo } else { Choice::Session });
            }
            if k(Key::Escape) || k(Key::Backspace) {
                out = Some(Choice::Cancel);
            }
        }
        let el = self.at.elapsed().as_secs_f32();
        if el < 1.0 || self.sel_at.elapsed().as_secs_f32() < 0.3 {
            ctx.request_repaint();
        }
        egui::Area::new(egui::Id::new("zx_modo")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            // velo: lo de detrás muy oscuro (brightness .35)
            let va = (el / 0.2).clamp(0.0, 1.0);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((222.0 * va) as u8));
            // (se come los clics de debajo)
            let _ = ui.interact(screen, ui.id().with("zx_velo"), egui::Sense::click());
            let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y };
            // título
            text(&p, &l, 960.0, 208.0, Align2::CENTER_CENTER, &tx(&format!("// CONECTAR · {}", d.pc.to_uppercase()), &format!("// CONNECT · {}", d.pc.to_uppercase())), mono(), 16.0, 5.0, G5);
            let g1 = galley(&p, &l, &tx("¿CÓMO QUIERES ", "HOW DO YOU WANT TO "), bc(), 84.0, 0.0, B);
            let g2 = galley(&p, &l, &tx("JUGAR", "PLAY"), bc(), 84.0, 0.0, N);
            let g3 = galley(&p, &l, "?", bc(), 84.0, 0.0, B);
            let pad = l.s(16.0);
            let total = g1.size().x + g2.size().x + pad * 2.0 + g3.size().x;
            let y = l.p(0.0, 228.0).y;
            let x0 = l.p(960.0, 0.0).x - total / 2.0;
            p.galley(pos2(x0, y), g1.clone(), B);
            let hr = Rect::from_min_size(pos2(x0 + g1.size().x, y + l.s(10.0)), egui::vec2(g2.size().x + pad * 2.0, g2.size().y - l.s(14.0)));
            p.add(Shape::convex_polygon(skew_quad(hr, -12.0).to_vec(), B, Stroke::NONE));
            p.galley(pos2(hr.left() + pad, y), g2, N);
            p.galley(pos2(hr.right(), y), g3, B);
            // estado del PC
            let gs = galley(&p, &l, &format!("{} · {}", d.pc.to_uppercase(), d.state.to_uppercase()), bc(), 22.0, 0.0, B);
            let sr = Rect::from_center_size(l.p(960.0, 367.0), gs.size() + l.v(28.0, 6.0));
            p.add(Shape::convex_polygon(skew_quad(sr, -12.0).to_vec(), Color32::TRANSPARENT, l.stroke(2.0, B)));
            p.galley(sr.center() - gs.size() / 2.0, gs, B);
            // las dos tarjetas
            for i in 0..2usize {
                let (x, rot) = if i == 0 { (310.0, -3.0) } else { (1010.0, 2.0) };
                let ti = if reduce_motion() { 1.0 } else { ease(((el - i as f32 * 0.1) / 0.55).clamp(0.0, 1.0)) };
                let on = self.sel == i;
                let sk = if on { 1.0 + 0.04 * ease((self.sel_at.elapsed().as_secs_f32() / 0.25).clamp(0.0, 1.0)) } else { 1.0 };
                let sc = (0.9 + 0.1 * ti) * sk;
                let dy = 60.0 * (1.0 - ti);
                let (w, h) = (600.0, 330.0);
                let m = base.then(Af::translate(x + w / 2.0, 450.0 + h / 2.0 + dy)).then(Af::rotate(rot)).then(Af::scale(sc, sc)).then(Af::translate(-w / 2.0, -h / 2.0));
                let rr = |x0: f32, y0: f32, ww: f32, hh: f32| vec![m.t(x0, y0), m.t(x0 + ww, y0), m.t(x0 + ww, y0 + hh), m.t(x0, y0 + hh)];
                let card = rr(0.0, 0.0, w, h);
                let hit = Rect::from_points(&card);
                let resp = ui.interact(hit, ui.id().with(("zxop", i)), egui::Sense::click());
                hover_own(&resp);
                if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                    self.select(i);
                }
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    self.select(i);
                    out = Some(if i == 0 { Choice::Solo } else { Choice::Session });
                }
                let a = ti;
                if on {
                    geom::fill(&p, &card.iter().map(|v| *v + l.v(14.0, 14.0)).collect::<Vec<_>>(), G3.gamma_multiply(a));
                }
                let (bg, ink, sub, k_col) = if i == 0 { (D2, B, G5, G5) } else { (B, N, Color32::from_rgb(0x2B, 0x2B, 0x30), G3) };
                geom::fill(&p, &card, bg.gamma_multiply(a));
                if i == 0 {
                    geom::line(&p, &card, true, l.stroke(4.0 * sc, if on { B } else { G4 }.gamma_multiply(a)));
                }
                if ti < 0.3 {
                    continue;
                }
                let ang = rot.to_radians();
                let put = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x0: f32, y0: f32| {
                    let g = galley(&p, &l, s, fam, snap_px(px * sc), sp, c);
                    p.add(egui::epaint::TextShape::new(m.t(x0, y0), g, c).with_angle(ang));
                };
                put(&tx(&format!("OPCIÓN {} · [{}]", i + 1, if i == 0 { "←" } else { "→" }), &format!("OPTION {} · [{}]", i + 1, if i == 0 { "←" } else { "→" })), mono(), 16.0, 4.0, k_col, 30.0, 24.0);
                let (l1, l2) = if i == 0 { (tx("JUGAR", "PLAY"), tx("SOLO", "ALONE")) } else { (tx("CREAR UNA", "CREATE A"), tx("SESIÓN", "SESSION")) };
                put(&l1, bc(), 72.0, 0.0, ink, 30.0, 50.0);
                put(&l2, bc(), 72.0, 0.0, ink, 30.0, 115.0);
                let pcu = d.pc.to_uppercase();
                let desc = if i == 0 { tx(&format!("Entras directo a los juegos de {}. Nadie más puede unirse mientras juegas.", pcu), &format!("You go straight to {}'s games. Nobody else can join while you play.", pcu)) } else { tx(&format!("Abres una sala en {}: invitas a amigos, compartís chat y mandos, y elegís el juego juntos.", pcu), &format!("You open a room on {}: invite friends, share chat and controllers, and pick the game together.", pcu)) };
                let job = egui::text::LayoutJob::simple(desc, l.font(inter(), snap_px(18.0 * sc)), sub, l.s(540.0 * sc));
                let g = p.layout_job(job);
                p.add(egui::epaint::TextShape::new(m.t(30.0, 200.0), g, sub).with_angle(ang));
                // iconos: J (y dos huecos en la sesión)
                let icons = if i == 0 { 1 } else { 3 };
                for k in 0..icons {
                    let c = m.t(w - 30.0 - 27.0 - (icons - 1 - k) as f32 * 62.0, 40.0 + 27.0);
                    if k == 0 {
                        p.circle_filled(c, l.s(27.0 * sc), ink);
                        let g = galley(&p, &l, "J", bc(), snap_px(30.0 * sc), 0.0, bg);
                        p.galley(c - g.size() / 2.0, g, bg);
                    } else {
                        let pts: Vec<Pos2> = (0..=40).map(|j| c + egui::vec2((j as f32 / 40.0 * std::f32::consts::TAU).cos(), (j as f32 / 40.0 * std::f32::consts::TAU).sin()) * l.s(25.5 * sc)).collect();
                        p.add(Shape::dashed_line(&pts, l.stroke(3.0, G4), l.s(5.0), l.s(4.0)));
                        let g = galley(&p, &l, "+", bc(), snap_px(30.0 * sc), 0.0, G4);
                        p.galley(c - g.size() / 2.0, g, G4);
                    }
                }
                // ENTER
                let ge = galley(&p, &l, "ENTER", bc(), snap_px(20.0 * sc), 0.0, if i == 0 { B } else { B });
                let (ew, eh) = (ge.size().x / l.scale + 24.0, 30.0);
                let eq = rr(w - 24.0 - ew, h - 20.0 - eh, ew, eh);
                if i == 0 {
                    geom::line(&p, &eq, true, l.stroke(2.0, B));
                } else {
                    geom::fill(&p, &eq, N);
                }
                p.add(egui::epaint::TextShape::new(m.t(w - 24.0 - ew + 12.0, h - 20.0 - eh + 2.0), ge, B).with_angle(ang));
            }
            // pie: recordar + teclas
            let gk = galley(&p, &l, &tx("← → ELEGIR · ENTER CONECTAR · ESC VOLVER", "← → CHOOSE · ENTER CONNECT · ESC BACK"), mono(), 15.0, 3.0, G5);
            let gr = galley(&p, &l, &tx("RECORDAR PARA ESTE PC", "REMEMBER FOR THIS PC"), mono(), 15.0, 3.0, G5);
            let tw = l.s(54.0) + gr.size().x + l.s(40.0) + gk.size().x;
            let x0 = l.p(960.0, 0.0).x - tw / 2.0;
            let y = l.p(0.0, 861.0).y;
            let swr = Rect::from_min_size(pos2(x0, y - l.s(10.0)), l.v(44.0, 20.0));
            let hit = Rect::from_min_max(swr.min, pos2(x0 + l.s(54.0) + gr.size().x, swr.max.y));
            let resp = ui.interact(hit, ui.id().with("zx_rec"), egui::Sense::click());
            hover_own(&resp);
            let c = if self.remember || resp.hovered() { B } else { G4 };
            p.rect_stroke(swr, 0.0, l.stroke(2.0, c), egui::StrokeKind::Inside);
            let kr = if self.remember { Rect::from_min_size(swr.min + l.v(21.0, 5.0), l.v(18.0, 10.0)) } else { Rect::from_min_size(swr.min + l.v(5.0, 5.0), l.v(18.0, 10.0)) };
            p.rect_filled(kr, 0.0, c);
            p.galley(pos2(x0 + l.s(54.0), y - gr.size().y / 2.0), gr.clone(), G5);
            p.galley(pos2(x0 + l.s(54.0) + gr.size().x + l.s(40.0), y - gk.size().y / 2.0), gk, G5);
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                self.remember = !self.remember;
                sfx::play("interruptor");
            }
        });
        if matches!(out, Some(Choice::Solo) | Some(Choice::Session)) {
            sfx::play("conectar");
        } else if matches!(out, Some(Choice::Cancel)) {
            sfx::play("volver");
        }
        out
    }
}
