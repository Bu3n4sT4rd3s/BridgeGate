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
    /// Cambio de forma: de cuál venía y cuándo (los paneles se ensanchan/estrechan, 550 ms).
    side_at: (usize, std::time::Instant),
    /// Código tapado con rayas (para que no salga en directos) hasta pulsar el ojo.
    hidden: bool,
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
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), side: 0, req: 0, logo, code_at: None, req_in: Default::default(), req_last: Vec::new(), req_out: Vec::new(), side_at: (0, std::time::Instant::now() - std::time::Duration::from_secs(5)), hidden: true }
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
                self.side_at = (1, std::time::Instant::now());
                self.side = 0;
                trans::tab(&ctx);
            }
            if k(Key::ArrowRight) && self.side == 0 {
                self.side_at = (0, std::time::Instant::now());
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
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("conectar :: añadir un pc", "connect :: add a pc"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // cabecera
        let gt = galley(&app, &l, &tx("AÑADIR UN PC", "ADD A PC"), bc(), 84.0, 0.0, B);
        app.galley(l.p(108.0 - 40.0 * (1.0 - t), 132.0), gt, B);
        text(&app, &l, 110.0, 232.0, Align2::LEFT_CENTER, &tx("Instala Bridge;Gate en el otro PC y elige una de estas dos formas.", "Install Bridge;Gate on the other PC and choose one of these two ways."), inter(), 18.0, 0.0, G5);

        // dos paneles en acordeón: el elegido ancho, el otro estrecho con el título girado
        let (from, t0) = self.side_at;
        if from != self.side && t0.elapsed().as_secs_f32() > 0.6 {
            self.side_at = (self.side, t0);
        }
        let ks = if reduce_motion() { 1.0 } else { ease((self.side_at.1.elapsed().as_secs_f32() / 0.55).clamp(0.0, 1.0)) };
        if ks < 1.0 {
            ctx.request_repaint();
        }
        let wide_of = |s: usize| if s == 0 { 1.0 } else { 0.0 };
        let f0 = wide_of(self.side_at.0) + (wide_of(self.side) - wide_of(self.side_at.0)) * ks; // 1 = el panel 1 ancho
        let (x0, x1, gap, narrow) = (108.0, 1812.0, 26.0, 230.0);
        let wide = x1 - x0 - gap - narrow;
        let w1 = narrow + (wide - narrow) * f0;
        let (py, ph) = (276.0 + 40.0 * (1.0 - t), 640.0);
        let panels = [(x0, w1), (x0 + w1 + gap, x1 - x0 - gap - w1)];
        let now = std::time::Instant::now();
        for (k, (px, pw)) in panels.iter().enumerate() {
            let sel = k == self.side;
            let r = l.r(*px, py, *pw, ph);
            let q = skew_quad(r, -6.0).to_vec();
            if sel {
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(14.0, 14.0)).collect(), G3, Stroke::NONE));
            }
            app.add(Shape::convex_polygon(q.clone(), Color32::from_rgb(0x14, 0x14, 0x16), l.stroke(4.0, if sel { B } else { G3 })));
            let resp = ui.interact(r, ui.id().with(("an_panel", k)), egui::Sense::click());
            if !sel {
                hover_own(&resp);
                if resp.clicked() {
                    self.side_at = (self.side, now);
                    self.side = k;
                    trans::tab(&ctx);
                }
            }
            let clip = app.with_clip_rect(r.shrink(l.s(4.0)).intersect(app.clip_rect()));
            // estrecho: número gigante tenue y título girado
            let narrow_k = 1.0 - ((pw - narrow) / (wide - narrow)).clamp(0.0, 1.0);
            if narrow_k > 0.05 {
                let title = if k == 0 { tx("01 · CON UN CÓDIGO", "01 · WITH A CODE") } else { tx("02 · PIDIENDO VINCULAR", "02 · REQUESTING A LINK") };
                let g = galley(&clip, &l, &title, bc(), 50.0, 0.0, G4);
                text_rot(&clip, r.center(), g, -90.0, G4.gamma_multiply(narrow_k));
            }
            let ck = ((pw - narrow) / (wide - narrow)).clamp(0.0, 1.0);
            if ck < 0.6 {
                continue;
            }
            let a = ((ck - 0.6) / 0.4).clamp(0.0, 1.0);
            let cx = px + 54.0;
            let fade = |c: Color32| c.gamma_multiply(a);
            text(&clip, &l, px + pw - 40.0, py + 120.0, Align2::RIGHT_CENTER, if k == 0 { "01" } else { "02" }, bc(), 200.0, 0.0, fade(Color32::from_white_alpha(14)));
            text(&clip, &l, cx, py + 46.0, Align2::LEFT_CENTER, &if k == 0 { tx("FORMA 1 · ← →", "WAY 1 · ← →") } else { tx("FORMA 2 · ← →", "WAY 2 · ← →") }, mono(), 14.0, 5.0, fade(G5));
            text(&clip, &l, cx, py + 92.0, Align2::LEFT_CENTER, &if k == 0 { tx("CON UN CÓDIGO", "WITH A CODE") } else { tx("PIDIENDO VINCULAR", "REQUESTING A LINK") }, bc(), 54.0, 0.0, fade(B));
            if k == 0 {
                para(&clip, &l, cx, py + 130.0, 640.0, &[(&tx("En el otro PC, al abrir Bridge;Gate, pulsa ", "On the other PC, when opening Bridge;Gate, press "), false), (&tx("Vincular este PC a una cuenta que ya tienes", "Link this PC to an account you already have"), true), (&tx(" y escribe este código.", " and type this code."), false)], fade(G5), Color32::TRANSPARENT, fade(B));
                if let Some(code) = &d.code {
                    if self.code_at.as_ref().map(|c| c.0.as_str()) != Some(code.as_str()) {
                        self.code_at = Some((code.clone(), now));
                    }
                    let ce = if reduce_motion() { 99.0 } else { self.code_at.as_ref().map(|c| c.1.elapsed().as_secs_f32()).unwrap_or(99.0) };
                    // casillas: cada letra en su caja, que entra volteándose (escalonadas 60 ms)
                    let mut bx = cx;
                    let by = py + 230.0;
                    for (i, ch) in code.chars().enumerate() {
                        if ch == '-' {
                            text(&clip, &l, bx + 13.0, by + 48.0, Align2::CENTER_CENTER, "-", bc(), 40.0, 0.0, fade(G4));
                            bx += 26.0;
                            continue;
                        }
                        let kk = ease(((ce - i as f32 * 0.06) / 0.45).clamp(0.0, 1.0));
                        let cr = l.r(bx, by - 20.0 * (1.0 - kk), 76.0, 96.0);
                        let cq = skew_quad(Rect::from_center_size(cr.center(), egui::vec2(cr.width(), cr.height() * kk.max(0.02))), -8.0).to_vec();
                        if self.hidden {
                            clip.add(Shape::convex_polygon(cq.clone(), fade(N), Stroke::NONE));
                            let sc = clip.with_clip_rect(cr.intersect(clip.clip_rect()));
                            for s2 in 0..14 {
                                let xx = bx - 40.0 + s2 as f32 * 12.0;
                                sc.line_segment([l.p(xx, by + 96.0), l.p(xx + 70.0, by)], l.stroke(5.0, fade(G3)));
                            }
                            clip.add(Shape::closed_line(cq, l.stroke(3.0, fade(B))));
                        } else {
                            clip.add(Shape::convex_polygon(cq, fade(N), l.stroke(3.0, fade(B))));
                            if kk > 0.6 {
                                text(&clip, &l, bx + 38.0, by + 48.0, Align2::CENTER_CENTER, &ch.to_string(), bc(), 64.0, 0.0, fade(B));
                            }
                        }
                        bx += 86.0;
                    }
                    if ce < 2.0 {
                        ctx.request_repaint();
                    }
                    // ojo: tapar / enseñar
                    let er = l.r(bx + 14.0, by + 28.0, 150.0, 40.0);
                    let eresp = ui.interact(er, ui.id().with("an_ojo"), egui::Sense::click());
                    hover_own(&eresp);
                    clip.add(Shape::convex_polygon(grow(skew_quad(er, -8.0).to_vec(), eresp.hovered()), fade(B), Stroke::NONE));
                    let gl = galley(&clip, &l, &if self.hidden { tx("ENSEÑAR", "SHOW") } else { tx("OCULTAR", "HIDE") }, bc(), 20.0, 0.0, fade(N));
                    clip.galley(er.center() - gl.size() / 2.0, gl, fade(N));
                    if eresp.clicked() || (input && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(Key::V))) {
                        self.hidden = !self.hidden;
                        sfx::play("interruptor");
                    }
                    // caducidad (5 min)
                    let left = (300.0 - self.code_at.as_ref().map(|c| c.1.elapsed().as_secs_f32()).unwrap_or(0.0)).max(0.0);
                    clip.rect_filled(l.r(cx, by + 124.0, 600.0, 6.0), 0.0, fade(G3));
                    clip.rect_filled(l.r(cx, by + 124.0, 600.0 * left / 300.0, 6.0), 0.0, fade(B));
                    text(&clip, &l, cx, by + 148.0, Align2::LEFT_CENTER, &tx(&format!("CADUCA EN {}:{:02} · UN SOLO USO", left as u32 / 60, left as u32 % 60), &format!("EXPIRES IN {}:{:02} · SINGLE USE", left as u32 / 60, left as u32 % 60)), mono(), 13.0, 3.0, fade(G4));
                    if self.hidden {
                        text(&clip, &l, cx + 600.0, by + 148.0, Align2::RIGHT_CENTER, &tx("OCULTO PARA QUE NO SALGA EN DIRECTOS", "HIDDEN SO IT DOESN'T SHOW ON STREAM"), mono(), 13.0, 3.0, fade(G4));
                    }
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    let (rc, wc) = button(ui, &clip, &l, cx, by + 186.0, &tx("COPIAR", "COPY"), true, 22.0, "an_copiar");
                    if rc.clicked() {
                        ctx.copy_text(code.clone());
                        sfx::play("confirmar");
                    }
                    let (ro, _) = button(ui, &clip, &l, cx + wc + 18.0, by + 186.0, &tx("CREAR OTRO", "CREATE ANOTHER"), false, 22.0, "an_otro");
                    if ro.clicked() {
                        act = Some(Action::CreateCode);
                    }
                    // esperando (rombo que late)
                    let tt = ctx.input(|i| i.time) as f32;
                    let pulse = 0.5 + 0.5 * (tt * 4.0).sin();
                    let dc = l.p(cx + 6.0, by + 270.0);
                    let dd = l.s(6.0);
                    clip.add(Shape::convex_polygon(vec![dc + egui::vec2(0.0, -dd), dc + egui::vec2(dd, 0.0), dc + egui::vec2(0.0, dd), dc + egui::vec2(-dd, 0.0)], fade(B.gamma_multiply(0.4 + 0.6 * pulse)), Stroke::NONE));
                    text(&clip, &l, cx + 24.0, by + 270.0, Align2::LEFT_CENTER, &tx("ESPERANDO A QUE LO ESCRIBAN…", "WAITING FOR IT TO BE TYPED…"), mono(), 14.0, 3.0, fade(G5));
                } else {
                    let (r, _) = button(ui, &clip, &l, cx, py + 250.0, &tx("+ CREAR CÓDIGO", "+ CREATE CODE"), true, 30.0, "anadir_codigo");
                    if r.clicked() {
                        act = Some(Action::CreateCode);
                    }
                }
            } else {
                para(&clip, &l, cx, py + 130.0, 640.0, &[(&tx("En el otro PC escribe tu usuario y pulsa ", "On the other PC type your username and press "), false), (&tx("Pedir vincular", "Request link"), true), (&tx(". La petición aparece aquí abajo y en tus avisos.", ". The request shows up below and in your notices."), false)], fade(G5), Color32::TRANSPARENT, fade(B));
                let gu = galley(&clip, &l, &d.user.to_uppercase(), bc(), 40.0, 0.0, fade(N));
                let gl = galley(&clip, &l, &tx("TU USUARIO", "YOUR USERNAME"), mono(), 13.0, 3.0, fade(G3));
                let ur = l.r(cx, py + 226.0, gu.size().x / l.scale + gl.size().x / l.scale + 70.0, 64.0);
                let uq = skew_quad(ur, -8.0).to_vec();
                clip.add(Shape::convex_polygon(uq.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), fade(G3), Stroke::NONE));
                clip.add(Shape::convex_polygon(uq, fade(B), Stroke::NONE));
                clip.galley(pos2(ur.left() + l.s(24.0), ur.center().y - gl.size().y / 2.0), gl, fade(G3));
                clip.galley(pos2(ur.left() + l.s(24.0) + l.s(16.0) + galley(&clip, &l, &tx("TU USUARIO", "YOUR USERNAME"), mono(), 13.0, 3.0, G3).size().x, ur.center().y - gu.size().y / 2.0), gu, fade(N));
                let ly = py + 330.0;
                text(&clip, &l, cx, ly, Align2::LEFT_CENTER, &tx(&format!("PETICIONES · {}", d.requests.len()), &format!("REQUESTS · {}", d.requests.len())), mono(), 14.0, 5.0, fade(G4));
                clip.line_segment([l.p(cx, ly + 16.0), l.p(px + pw - 54.0, ly + 16.0)], l.stroke(2.0, fade(G3)));
                if d.requests.is_empty() {
                    text(&clip, &l, cx, ly + 50.0, Align2::LEFT_CENTER, &tx("Sin peticiones ahora mismo.", "No requests right now."), inter(), 18.0, 0.0, fade(G4));
                }
                let first = self.req_in.is_empty() && self.req_last.is_empty();
                let mut drawn = Vec::new();
                for (i, (id, name)) in d.requests.iter().enumerate().take(3) {
                    let y = ly + 34.0 + i as f32 * 74.0;
                    let on = self.side == 1 && i == self.req;
                    let t0 = *self.req_in.entry(id.clone()).or_insert(if first { now - std::time::Duration::from_secs(1) } else { now });
                    let kl = if reduce_motion() { 1.0 } else { ease((now.duration_since(t0).as_secs_f32() / 0.6).clamp(0.0, 1.0)) };
                    if kl < 1.0 {
                        ctx.request_repaint();
                    }
                    drawn.push((id.clone(), name.clone(), y));
                    let rx = cx + 120.0 * (1.0 - kl);
                    let rr = l.r(rx, y, pw - 108.0, 62.0);
                    clip.add(Shape::convex_polygon(skew_quad(rr, -6.0).to_vec(), fade(if on { B } else { Color32::from_rgb(0x1C, 0x1C, 0x20) }), Stroke::NONE));
                    let fg = if on { N } else { B };
                    clip.circle_filled(l.p(rx + 34.0, y + 31.0), l.s(20.0), fade(if on { N } else { B }));
                    let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    text(&clip, &l, rx + 34.0, y + 32.0, Align2::CENTER_CENTER, &letter, bc(), 22.0, 0.0, fade(if on { B } else { N }));
                    text(&clip, &l, rx + 68.0, y + 31.0, Align2::LEFT_CENTER, &name.to_uppercase(), bc(), 26.0, 0.0, fade(fg));
                    let bx = rx + pw - 108.0 - 300.0;
                    let (ry, wy) = button_light(ui, &clip, &l, bx, y + 14.0, &tx("VINCULAR", "LINK"), !on, 20.0, &format!("an_si{i}"));
                    let (rn, _) = button_light(ui, &clip, &l, bx + 16.0 + wy, y + 14.0, &tx("NO", "NO"), false, 20.0, &format!("an_no{i}"));
                    if ry.clicked() {
                        act = Some(Action::Answer(id.clone(), true));
                    }
                    if rn.clicked() {
                        act = Some(Action::Answer(id.clone(), false));
                    }
                }
                for old in std::mem::take(&mut self.req_last) {
                    if !drawn.iter().any(|d| d.0 == old.0) {
                        self.req_out.push((old, now));
                    }
                }
                self.req_last = drawn;
                self.req_out.retain(|(_, t0)| t0.elapsed().as_secs_f32() < 0.6);
            }
        }
        if let Some((m, err)) = &d.server_msg {
            text(&app, &l, 108.0, 948.0, Align2::LEFT_CENTER, m, inter(), 17.0, 0.0, if *err { B } else { G5 });
        }
        text(&app, &l, 1812.0, 990.0, Align2::RIGHT_CENTER, &tx("← → CAMBIAR DE FORMA · CLIC EN LA OTRA PARA ABRIRLA", "← → SWITCH WAY · CLICK THE OTHER ONE TO OPEN IT"), mono(), 13.0, 3.0, G4);
        if back_button(ui, &app, &l, 108.0, 978.0, &tx("[<] VOLVER A CONECTAR [ESC]", "[<] BACK TO CONNECT [ESC]")) {
            act = Some(Action::Back);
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
