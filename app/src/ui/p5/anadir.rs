//! P-22 · Añadir un PC (prototipo `v_anadir.html`): dos mitades en diagonal, forma 1 (código) a
//! la izquierda en negro y forma 2 (pedir vincular) a la derecha en blanco. ←→ cambian de forma.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Data {
    pub user: String,
    pub code: Option<String>,
    /// (id, nombre) de los PCs que piden pasar a tu cuenta.
    pub requests: Vec<(String, String)>,
    pub notices: usize,
    pub server_msg: Option<(String, bool)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    CreateCode,
    Answer(String, bool),
}

pub struct Anadir {
    enter: Anim,
    side: usize,
    req: usize,
    logo: Option<egui::TextureHandle>,
    /// Código que se enseña y desde cuándo (sus letras caen, v_anadir «cae»).
    code_at: Option<(String, std::time::Instant)>,
    /// Peticiones: cuándo llegó cada una y las que se acaban de ir («llega» / «sale», 600 ms).
    req_in: std::collections::HashMap<String, std::time::Instant>,
    req_last: Vec<(String, String, f32)>,
    req_out: Vec<((String, String, f32), std::time::Instant)>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn para(p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, parts: &[(&str, bool)], fg: Color32, hl_bg: Color32, hl_fg: Color32) {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = l.s(w);
    for (s, hl) in parts {
        job.append(s, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 19.0), color: if *hl { hl_fg } else { fg }, background: if *hl { hl_bg } else { Color32::TRANSPARENT }, line_height: Some(l.s(26.0)), ..Default::default() });
    }
    p.galley(l.p(x, y), p.layout_job(job), fg);
}

impl Anadir {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { enter: Anim::new(0.5), side: 0, req: 0, logo, code_at: None, req_in: Default::default(), req_last: Vec::new(), req_out: Vec::new() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        if !d.requests.is_empty() && self.side == 1 && self.req >= d.requests.len() {
            self.req = d.requests.len() - 1;
        }
        if input {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::ArrowLeft) && self.side == 1 {
                self.side = 0;
                trans::tab(&ctx);
            }
            if k(Key::ArrowRight) && self.side == 0 {
                self.side = 1;
                trans::tab(&ctx);
            }
            let st = scroll_steps(&ctx, "p5_anadir");
            if self.side == 1 && !d.requests.is_empty() {
                if k(Key::ArrowDown) || st > 0 {
                    self.req = (self.req + 1).min(d.requests.len() - 1);
                }
                if k(Key::ArrowUp) || st < 0 {
                    self.req = self.req.saturating_sub(1);
                }
            }
            if k(Key::Enter) {
                if self.side == 0 {
                    act = Some(Action::CreateCode);
                } else if let Some((id, _)) = d.requests.get(self.req) {
                    act = Some(Action::Answer(id.clone(), true));
                }
            }
            if self.side == 1 && k(Key::Delete) {
                if let Some((id, _)) = d.requests.get(self.req) {
                    act = Some(Action::Answer(id.clone(), false));
                }
            }
            if k(Key::Escape) || k(Key::Backspace) {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        // mitad blanca en diagonal (entra desde la derecha)
        let off = 900.0 * (1.0 - t);
        let white = [l.p(1108.0 + off, 50.0), l.p(1900.0, 50.0), l.p(1900.0, 1040.0), l.p(892.0 + off, 1040.0)];
        geom::fill(&app, &white, B);
        // estrella grande tenue en la parte blanca
        let c = l.p(1650.0 + off, 760.0);
        let star: Vec<Pos2> = (0..10).map(|i| {
            let a = (i as f32 * 36.0 - 90.0 + 8.0).to_radians();
            let r = if i % 2 == 0 { 300.0 } else { 125.0 };
            c + egui::vec2(a.cos(), a.sin()) * l.s(r)
        }).collect();
        geom::fill(&app, &star, Color32::from_rgb(0xE2, 0xE2, 0xDE));
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("conectar :: añadir un pc", "connect :: add a pc"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // cabecera
        text(&app, &l, 108.0, 141.0, Align2::LEFT_CENTER, &tx("CONECTAR · TU CUENTA", "CONNECT · YOUR ACCOUNT"), mono(), 14.0, 5.0, G4);
        let gt = galley(&app, &l, &tx("AÑADIR UN PC", "ADD A PC"), inter(), 58.0, -3.0, B);
        for k in 0..=5 {
            app.galley(l.p(108.0 + 0.6 * k as f32, 154.0), gt.clone(), B);
        }
        text(&app, &l, 108.0, 231.0, Align2::LEFT_CENTER, &tx("Instala Bridge;Gate en el otro PC y elige una de estas dos formas:", "Install Bridge;Gate on the other PC and choose one of these two ways:"), inter(), 17.0, 0.0, G5);

        // forma 1
        let a1 = if self.side == 0 { 1.0 } else { 0.45 };
        let c1 = |c: Color32| c.gamma_multiply(a1);
        text(&app, &l, 108.0, 315.0, Align2::LEFT_CENTER, &tx("FORMA 1", "WAY 1"), mono(), 18.0, 5.0, c1(G4));
        text(&app, &l, 108.0, 362.0, Align2::LEFT_CENTER, &tx("CON UN CÓDIGO", "WITH A CODE"), bc(), 46.0, 0.0, c1(B));
        let (link, rest) = (tx("«Vincular este PC a una cuenta que ya tienes»", "«Link this PC to an account you already have»"), tx(" → escribe el código. Caduca en 5 minutos.", " → type the code. Expires in 5 minutes."));
        para(&app, &l, 108.0, 393.0, 700.0, &[(&tx("En el otro PC, al abrir Bridge;Gate: ", "On the other PC, when opening Bridge;Gate: "), false), (&link, true), (&rest, false)], c1(G5), c1(B), N);
        if let Some(code) = &d.code {
            if self.code_at.as_ref().map(|c| c.0.as_str()) != Some(code.as_str()) {
                self.code_at = Some((code.clone(), std::time::Instant::now()));
            }
            let ce = if reduce_motion() { 99.0 } else { self.code_at.as_ref().map(|c| c.1.elapsed().as_secs_f32()).unwrap_or(99.0) };
            let g = galley(&app, &l, code, bc(), 96.0, 8.0, B);
            let r = l.r(108.0, 470.0, g.size().x / l.scale + 50.0, 120.0);
            app.add(Shape::convex_polygon(skew_quad(r, -8.0).iter().map(|v| *v + l.v(8.0, 8.0)).collect(), G3, Stroke::NONE));
            app.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), N, l.stroke(4.0, B)));
            // cada letra cae girando (500 ms, escalonadas 60 ms)
            let mut cx = r.center().x - g.size().x / 2.0;
            let top = r.center().y - g.size().y / 2.0;
            for (k, ch) in code.chars().enumerate() {
                let gc = galley(&app, &l, &ch.to_string(), bc(), 96.0, 0.0, B);
                let kk = ease(((ce - k as f32 * 0.06) / 0.5).clamp(0.0, 1.0));
                let w = gc.size().x + l.s(8.0);
                if kk > 0.0 {
                    let c = pos2(cx + gc.size().x / 2.0, top + gc.size().y / 2.0 - l.s(50.0) * (1.0 - kk));
                    text_rot(&app, c, gc, -10.0 * (1.0 - kk), B.gamma_multiply(kk));
                }
                cx += w;
            }
            if ce < 2.0 {
                ctx.request_repaint();
            }
            text(&app, &l, 108.0, 620.0, Align2::LEFT_CENTER, &tx("ENTER = CREAR OTRO", "ENTER = CREATE ANOTHER"), mono(), 14.0, 3.0, G4);
        } else {
            let (r, _) = button(ui, &app, &l, 108.0, 465.0, &tx("+ CREAR CÓDIGO [ENTER]", "+ CREATE CODE [ENTER]"), self.side == 0, 30.0, "anadir_codigo");
            if r.clicked() {
                act = Some(Action::CreateCode);
            }
        }

        // forma 2
        let x2 = 1174.0 + off;
        let a2 = if self.side == 1 { 1.0 } else { 0.5 };
        let c2 = |c: Color32| c.gamma_multiply(a2);
        let ink = Color32::from_rgb(0x8A, 0x8A, 0x90);
        text(&app, &l, x2, 315.0, Align2::LEFT_CENTER, &tx("FORMA 2", "WAY 2"), mono(), 18.0, 5.0, c2(ink));
        text(&app, &l, x2, 362.0, Align2::LEFT_CENTER, &tx("PIDIENDO VINCULAR", "REQUESTING A LINK"), bc(), 46.0, 0.0, c2(N));
        para(&app, &l, x2, 393.0, 640.0, &[(&tx("En el otro PC escribe tu usuario y pulsa ", "On the other PC type your username and press "), false), (&tx("«Pedir vincular»", "«Request link»"), true), (&tx(". La petición aparecerá aquí abajo y en tus avisos.", ". The request shows up below and in your notices."), false)], c2(G3), c2(N), B);
        let gu = galley(&app, &l, &d.user.to_uppercase(), bc(), 36.0, 0.0, B);
        let gl = galley(&app, &l, &tx("TU USUARIO", "YOUR USERNAME"), mono(), 13.0, 3.0, B);
        let ur = l.r(x2, 464.0, gu.size().x / l.scale + gl.size().x / l.scale + 70.0, 56.0);
        let uq = skew_quad(ur, -8.0).to_vec();
        app.add(Shape::convex_polygon(uq.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), c2(G4), Stroke::NONE));
        app.add(Shape::convex_polygon(uq, c2(N), Stroke::NONE));
        app.galley(pos2(ur.left() + l.s(24.0), ur.center().y - gl.size().y / 2.0), gl.clone(), B);
        app.galley(pos2(ur.left() + l.s(24.0) + gl.size().x + l.s(16.0), ur.center().y - gu.size().y / 2.0), gu, B);
        let pr = text(&app, &l, x2, 550.0, Align2::LEFT_CENTER, &tx("PETICIONES", "REQUESTS"), mono(), 14.0, 5.0, c2(ink));
        app.line_segment([l.p(l.inv(pr.right_center()).x + 14.0, 550.0), l.p(1814.0, 550.0)], l.stroke(1.5, c2(Color32::from_gray(200))));
        if d.requests.is_empty() {
            app.rect_filled(l.r(x2, 586.0, 10.0, 10.0), 0.0, c2(Color32::from_gray(190)));
            text(&app, &l, x2 + 20.0, 591.0, Align2::LEFT_CENTER, &tx("SIN PETICIONES AHORA MISMO.", "NO REQUESTS RIGHT NOW."), mono(), 15.0, 3.0, c2(Color32::from_gray(170)));
        }
        let now = std::time::Instant::now();
        // las que se van (aceptadas o rechazadas): a la izquierda girando (600 ms), debajo de las que quedan
        self.req_out.retain(|(_, t0)| t0.elapsed().as_secs_f32() < 0.6);
        for ((_, name, y), t0) in &self.req_out {
            let k = ease(t0.elapsed().as_secs_f32() / 0.6);
            let r = l.r(x2 - 160.0 * k, *y, 640.0, 58.0);
            let rot = egui::emath::Rot2::from_angle((-8.0 * k).to_radians());
            let q: Vec<Pos2> = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].iter().map(|v| r.center() + rot * (*v - r.center())).collect();
            app.add(Shape::convex_polygon(q, N.gamma_multiply(1.0 - k), Stroke::NONE));
            text_rot(&app, r.center(), galley(&app, &l, &tx(&format!("«{name}» pide pasar a tu cuenta"), &format!("«{name}» asks to join your account")), inter(), 19.0, 0.0, B), -8.0 * k, B.gamma_multiply(1.0 - k));
            ctx.request_repaint();
        }
        let first = self.req_in.is_empty() && self.req_last.is_empty();
        let mut drawn = Vec::new();
        for (i, (id, name)) in d.requests.iter().enumerate().take(5) {
            let y = 580.0 + i as f32 * 70.0;
            let on = self.side == 1 && i == self.req;
            // llega desde la derecha girando (600 ms)
            let t0 = *self.req_in.entry(id.clone()).or_insert(if first { now - std::time::Duration::from_secs(1) } else { now });
            let kl = if reduce_motion() { 1.0 } else { ease((now.duration_since(t0).as_secs_f32() / 0.6).clamp(0.0, 1.0)) };
            if kl < 1.0 {
                ctx.request_repaint();
            }
            drawn.push((id.clone(), name.clone(), y));
            let x2 = x2 + 120.0 * (1.0 - kl);
            let r = l.r(x2, y, 640.0, 58.0);
            if on {
                app.rect_filled(r, 0.0, N);
            } else {
                app.rect_stroke(r, 0.0, l.stroke(2.0, N), egui::StrokeKind::Inside);
            }
            let fg = if on { B } else { N };
            text(&app, &l, x2 + 20.0, y + 29.0, Align2::LEFT_CENTER, &tx(&format!("«{name}» pide pasar a tu cuenta"), &format!("«{name}» asks to join your account")), inter(), 19.0, 0.0, fg);
            let (ry, wy) = button_light(ui, &app, &l, x2 + 380.0, y + 11.0, &tx("ACEPTAR", "ACCEPT"), !on, 20.0, &format!("an_si{i}"));
            let (rn, _) = button_light(ui, &app, &l, x2 + 396.0 + wy, y + 11.0, &tx("RECHAZAR", "REJECT"), false, 20.0, &format!("an_no{i}"));
            if ry.clicked() {
                act = Some(Action::Answer(id.clone(), true));
            }
            if rn.clicked() {
                act = Some(Action::Answer(id.clone(), false));
            }
        }
        // las que se van (aceptadas o rechazadas): a la izquierda girando (600 ms)
        for old in std::mem::take(&mut self.req_last) {
            if !drawn.iter().any(|d| d.0 == old.0) {
                self.req_out.push((old, now));
            }
        }
        self.req_last = drawn;
        if let Some((m, err)) = &d.server_msg {
            text(&app, &l, 108.0, 880.0, Align2::LEFT_CENTER, m, inter(), 17.0, 0.0, if *err { B } else { G5 });
        }
        text(&app, &l, 108.0, 941.0, Align2::LEFT_CENTER, &tx("← → · CAMBIAR DE FORMA", "← → · SWITCH WAY"), mono(), 14.0, 5.0, G4);
        if back_button(ui, &app, &l, 108.0, 978.0, &tx("[<] VOLVER A CONECTAR [ESC]", "[<] BACK TO CONNECT [ESC]")) {
            act = Some(Action::Back);
        }
        // clic en una mitad = elegirla
        if ctx.input(|i| i.pointer.any_click()) {
            if let Some(pp) = ctx.pointer_interact_pos() {
                let pc = l.inv(pp);
                let edge = 1108.0 - (pc.y - 50.0) / 990.0 * 216.0;
                let s = if pc.x > edge { 1 } else { 0 };
                if s != self.side {
                    self.side = s;
                    trans::tab(&ctx);
                }
            }
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        act
    }
}
