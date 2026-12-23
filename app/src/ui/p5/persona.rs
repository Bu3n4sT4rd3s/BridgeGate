//! P-33 · Excepciones de una persona (desde Accesos o su perfil): a la izquierda quién es, su nivel
//! y lo último que ha jugado aquí; a la derecha lo que cambia respecto a su nivel.

use super::form::{Ev, Form, Row};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Data {
    pub user: String,
    pub level: String,
    pub blocked: bool,
    pub changes: usize,
    /// (cuándo, cuánto, juegos)
    pub history: Vec<(String, String, String)>,
    pub avatar: Option<egui::TextureId>,
    /// Banner de su perfil (imagen, GIF o degradado): banda inclinada detrás de la foto y el nombre.
    pub banner: Option<egui::TextureHandle>,
    pub notices: usize,
}

pub struct Persona {
    enter: Anim,
    pub form: Form,
    pub user: String,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Persona {
    pub fn new(ctx: &egui::Context, user: &str) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), form: Form::new("persona"), user: user.to_string(), logo }
    }

    /// (volver, evento de una fila)
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, rows: &mut [Row], input: bool) -> (bool, Option<(usize, Ev)>) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        sfx::keys(&ctx);
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx(&format!("accesos :: {}", d.user), &format!("access :: {}", d.user)), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let mut back = false;
        // ---- izquierda
        let lx = 108.0 - 200.0 * (1.0 - t);
        text(&app, &l, lx, 145.0, Align2::LEFT_CENTER, &tx("EXCEPCIONES DE", "EXCEPTIONS FOR"), mono(), 14.0, 5.0, G4);
        // con banner (zz10 ?v=A): banda inclinada detrás de la foto y el nombre, el círculo más pequeño
        // y el historial más arriba; sin banner, como siempre
        let ban = d.banner.as_ref();
        let (c, ro, ri, rimg, ini_px) = if ban.is_some() { (l.p(lx + 85.0, 263.0), 85.0, 77.0, 75.0, 76.0) } else { (l.p(lx + 110.0, 300.0), 112.0, 102.0, 98.0, 100.0) };
        if let Some(tex) = ban {
            let dx = lx - 108.0;
            let (x0, y0, y1) = (60.0, 168.0, 358.0);
            let (xt, xb) = (900.0 + dx, 810.0 + dx);
            let band = [l.p(x0, y0), l.p(xt, y0), l.p(xb, y1), l.p(x0, y1)];
            let area = Rect::from_min_max(l.p(x0, y0), l.p(xt, y1));
            banner_poly(&app, tex, area, &band);
            // legibilidad: horizontal 67 % → 20 % (al 60 %) → 53 %; vertical desde el 55 % hasta 87 %
            grad_poly(&app, &band, l.p(x0, y0), l.p(xt, y0), N, &[(0.0, 0.667), (0.6, 0.2), (1.0, 0.533)]);
            grad_poly(&app, &band, l.p(x0, y0), l.p(x0, y1), N, &[(0.0, 0.0), (0.55, 0.0), (1.0, 0.867)]);
            // filo blanco de 8 px paralelo al corte, a 88 px
            let edge = [l.p(xt - 96.0, y0), l.p(xt - 88.0, y0), l.p(xb - 88.0, y1), l.p(xb - 96.0, y1)];
            app.add(Shape::convex_polygon(edge.to_vec(), B, Stroke::NONE));
        }
        app.circle_filled(c + l.v(10.0, 10.0), l.s(ro), G3);
        app.circle_filled(c, l.s(ro), B);
        app.circle_filled(c, l.s(ri), N);
        match d.avatar {
            Some(tex) => super::circle_image(&app, c, l.s(rimg), tex),
            None => {
                let letter: String = d.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                app.text(c, Align2::CENTER_CENTER, letter, l.font(inter(), ini_px), B);
            }
        }
        let state = if d.blocked { tx("SIN ACCESO A ESTE PC", "NO ACCESS TO THIS PC") } else if d.changes == 0 { tx("COMO SU NIVEL", "AS THEIR LEVEL") } else { tx(&format!("{} CAMBIOS SOBRE SU NIVEL", d.changes), &format!("{} CHANGES OVER THEIR LEVEL", d.changes)) };
        let hist_y = if ban.is_some() {
            let tclip = app.with_clip_rect(l.r(lx + 190.0, 180.0, 600.0, 100.0).intersect(app.clip_rect()));
            text(&tclip, &l, lx + 196.0, 233.0, Align2::LEFT_CENTER, &d.user.to_uppercase(), bc(), 72.0, 0.0, Color32::from_black_alpha(136));
            text(&tclip, &l, lx + 196.0, 230.0, Align2::LEFT_CENTER, &d.user.to_uppercase(), bc(), 72.0, 0.0, B);
            let sclip = app.with_clip_rect(l.r(lx + 190.0, 280.0, 600.0, 26.0).intersect(app.clip_rect()));
            text(&sclip, &l, lx + 202.0, 292.0, Align2::LEFT_CENTER, &format!("{} · {}", d.level.to_uppercase(), state), mono(), 14.0, 3.0, G5);
            428.0
        } else {
            let tclip = app.with_clip_rect(l.r(lx + 250.0, 220.0, 600.0, 100.0).intersect(app.clip_rect()));
            text(&tclip, &l, lx + 250.0, 262.0, Align2::LEFT_CENTER, &d.user.to_uppercase(), bc(), 72.0, 0.0, B);
            let gs = galley(&app, &l, &d.level.to_uppercase(), bc(), 20.0, 0.0, N);
            let sr = l.r(lx + 254.0, 312.0, gs.size().x / l.scale + 26.0, 28.0);
            app.add(Shape::convex_polygon(skew_quad(sr, -12.0).to_vec(), B, Stroke::NONE));
            app.galley(sr.center() - gs.size() / 2.0, gs, N);
            text(&app, &l, lx + 254.0, 368.0, Align2::LEFT_CENTER, &state, mono(), 14.0, 3.0, G5);
            478.0
        };
        // historial
        text(&app, &l, lx, hist_y, Align2::LEFT_CENTER, &tx("ÚLTIMAS PARTIDAS AQUÍ", "LATEST SESSIONS HERE"), mono(), 14.0, 5.0, G4);
        app.line_segment([l.p(lx, hist_y + 18.0), l.p(lx + 720.0, hist_y + 18.0)], l.stroke(1.5, G3));
        if d.history.is_empty() {
            text(&app, &l, lx, hist_y + 52.0, Align2::LEFT_CENTER, &tx("Todavía no ha jugado aquí.", "Hasn't played here yet."), inter(), 19.0, 0.0, G4);
        }
        for (i, (when, dur, games)) in d.history.iter().take(8).enumerate() {
            let y = hist_y + 52.0 + i as f32 * 48.0;
            text(&app, &l, lx, y, Align2::LEFT_CENTER, &when.to_uppercase(), mono(), 13.0, 2.0, G4);
            text(&app, &l, lx + 170.0, y, Align2::LEFT_CENTER, &dur.to_uppercase(), bcb(), 20.0, 0.0, B);
            let clip = app.with_clip_rect(l.r(lx + 290.0, y - 20.0, 430.0, 40.0).intersect(app.clip_rect()));
            text(&clip, &l, lx + 290.0, y, Align2::LEFT_CENTER, games, inter(), 17.0, 0.0, G5);
        }
        if back_button(ui, &app, &l, lx, 978.0, &tx("[<] VOLVER [ESC]", "[<] BACK [ESC]")) {
            back = true;
        }
        // ---- derecha
        let rx = 944.0 + 200.0 * (1.0 - t);
        let typing = ctx.text_edit_focused();
        let ev = self.form.ui(ui, &l, rx, 136.0, 880.0, 840.0, rows, input);
        if input && !typing && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Backspace)) {
            back = true;
        }
        keys_help(&app, &l, &[("↑↓", &tx("elegir", "pick")), ("← →", &tx("cambiar", "change")), ("ENTER", &tx("activar", "toggle")), ("ESC", &tx("volver", "back"))]);
        if !self.enter.done() {
            ctx.request_repaint();
        }
        (back && input, ev)
    }
}

// ---- banner del perfil (zz10 ?v=A): imagen recortada a un polígono y degradados encima

/// Recorta un polígono convexo con otro convexo (Sutherland–Hodgman).
pub fn clip_poly(subject: &[Pos2], clip: &[Pos2]) -> Vec<Pos2> {
    let n = clip.len();
    if n < 3 {
        return Vec::new();
    }
    // (sentido del recorte: el interior queda a un lado de cada arista)
    let area: f32 = (0..n).map(|i| clip[i].x * clip[(i + 1) % n].y - clip[(i + 1) % n].x * clip[i].y).sum();
    let s = area.signum();
    let mut out = subject.to_vec();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let side = |p: Pos2| s * ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x));
        out = clip_half(&out, side);
        if out.len() < 3 {
            return Vec::new();
        }
    }
    out
}

/// Se queda con la parte del polígono donde `f(p) >= 0`.
fn clip_half(poly: &[Pos2], f: impl Fn(Pos2) -> f32) -> Vec<Pos2> {
    let mut out = Vec::new();
    let n = poly.len();
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (fp, fq) = (f(p), f(q));
        if fp >= 0.0 {
            out.push(p);
        }
        if (fp >= 0.0) != (fq >= 0.0) {
            let t = fp / (fp - fq);
            out.push(p + (q - p) * t);
        }
    }
    out
}

/// Rellena un polígono convexo con la imagen como `background-size: cover` sobre `area` (lo que
/// sobra se recorta; la imagen no se deforma).
pub fn banner_poly(p: &Painter, tex: &egui::TextureHandle, area: Rect, poly: &[Pos2]) {
    banner_poly_tint(p, tex, area, poly, Color32::WHITE);
}

/// Como `banner_poly`, teñido con `tint` (p. ej. gris para un jugador que se está reconectando).
pub fn banner_poly_tint(p: &Painter, tex: &egui::TextureHandle, area: Rect, poly: &[Pos2], tint: Color32) {
    if poly.len() < 3 {
        return;
    }
    let [tw, th] = tex.size();
    let (ia, ra) = (tw as f32 / th.max(1) as f32, area.width() / area.height().max(1.0));
    let (u0, u1, v0, v1) = if ia > ra {
        let w = ra / ia;
        (0.5 - w / 2.0, 0.5 + w / 2.0, 0.0, 1.0)
    } else {
        let h = ia / ra;
        (0.0, 1.0, 0.5 - h / 2.0, 0.5 + h / 2.0)
    };
    let mut m = egui::Mesh::with_texture(tex.id());
    for q in poly {
        let (fx, fy) = ((q.x - area.left()) / area.width(), (q.y - area.top()) / area.height());
        m.vertices.push(egui::epaint::Vertex { pos: *q, uv: pos2(u0 + fx * (u1 - u0), v0 + fy * (v1 - v0)), color: tint });
    }
    for i in 1..poly.len() as u32 - 1 {
        m.add_triangle(0, i, i + 1);
    }
    p.add(Shape::mesh(m));
}

/// Degradado sobre un polígono convexo: `stops` = (posición 0..1, alfa 0..1) de `col` a lo largo
/// de `from → to` (en px de pantalla). Se corta en franjas en cada parada para que salga exacto.
pub fn grad_poly(p: &Painter, poly: &[Pos2], from: Pos2, to: Pos2, col: Color32, stops: &[(f32, f32)]) {
    if poly.len() < 3 || stops.is_empty() {
        return;
    }
    let d = to - from;
    let len2 = d.length_sq().max(1e-3);
    let t_of = |q: Pos2| (q - from).dot(d) / len2;
    let alpha = |t: f32| {
        if t <= stops[0].0 {
            return stops[0].1;
        }
        for w in stops.windows(2) {
            if t <= w[1].0 {
                let k = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
                return w[0].1 + (w[1].1 - w[0].1) * k;
            }
        }
        stops[stops.len() - 1].1
    };
    // franjas entre paradas
    let mut cuts: Vec<f32> = stops.iter().map(|s| s.0).filter(|t| *t > 0.0 && *t < 1.0).collect();
    cuts.dedup();
    let mut pieces = vec![poly.to_vec()];
    for c in cuts {
        let mut next = Vec::new();
        for pc in pieces {
            for part in [clip_half(&pc, |q| t_of(q) - c), clip_half(&pc, |q| c - t_of(q))] {
                if part.len() >= 3 {
                    next.push(part);
                }
            }
        }
        pieces = next;
    }
    let [r, g, b, _] = col.to_srgba_unmultiplied();
    let mut m = egui::Mesh::default();
    for pc in pieces {
        let base = m.vertices.len() as u32;
        for q in &pc {
            let a = (alpha(t_of(*q)).clamp(0.0, 1.0) * 255.0) as u8;
            m.vertices.push(egui::epaint::Vertex { pos: *q, uv: egui::epaint::WHITE_UV, color: Color32::from_rgba_unmultiplied(r, g, b, a) });
        }
        for i in 1..pc.len() as u32 - 1 {
            m.add_triangle(base, base + i, base + i + 1);
        }
    }
    p.add(Shape::mesh(m));
}
