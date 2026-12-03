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
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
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
        let c = l.p(lx + 110.0, 300.0);
        app.circle_filled(c + l.v(10.0, 10.0), l.s(112.0), G3);
        app.circle_filled(c, l.s(112.0), B);
        app.circle_filled(c, l.s(102.0), N);
        match d.avatar {
            Some(tex) => {
                let r = Rect::from_center_size(c, vec2(l.s(196.0), l.s(196.0)));
                let mut m = egui::Mesh::with_texture(tex);
                let n = 48u32;
                m.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
                for i in 0..=n {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    let d = vec2(a.cos(), a.sin());
                    m.vertices.push(egui::epaint::Vertex { pos: c + d * r.width() / 2.0, uv: pos2(0.5 + d.x / 2.0, 0.5 + d.y / 2.0), color: Color32::WHITE });
                }
                for i in 0..n {
                    m.add_triangle(0, 1 + i, 2 + i);
                }
                app.add(Shape::mesh(m));
            }
            None => {
                let letter: String = d.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                app.text(c, Align2::CENTER_CENTER, letter, l.font(inter(), 100.0), B);
            }
        }
        let tclip = app.with_clip_rect(l.r(lx + 250.0, 220.0, 600.0, 100.0).intersect(app.clip_rect()));
        text(&tclip, &l, lx + 250.0, 262.0, Align2::LEFT_CENTER, &d.user.to_uppercase(), bc(), 72.0, 0.0, B);
        let gs = galley(&app, &l, &d.level.to_uppercase(), bc(), 20.0, 0.0, N);
        let sr = l.r(lx + 254.0, 312.0, gs.size().x / l.scale + 26.0, 28.0);
        app.add(Shape::convex_polygon(skew_quad(sr, -12.0).to_vec(), B, Stroke::NONE));
        app.galley(sr.center() - gs.size() / 2.0, gs, N);
        let state = if d.blocked { tx("SIN ACCESO A ESTE PC", "NO ACCESS TO THIS PC") } else if d.changes == 0 { tx("COMO SU NIVEL", "AS THEIR LEVEL") } else { tx(&format!("{} CAMBIOS SOBRE SU NIVEL", d.changes), &format!("{} CHANGES OVER THEIR LEVEL", d.changes)) };
        text(&app, &l, lx + 254.0, 368.0, Align2::LEFT_CENTER, &state, mono(), 14.0, 3.0, G5);
        // historial
        text(&app, &l, lx, 478.0, Align2::LEFT_CENTER, &tx("ÚLTIMAS PARTIDAS AQUÍ", "LATEST GAMES HERE"), mono(), 14.0, 5.0, G4);
        app.line_segment([l.p(lx, 496.0), l.p(lx + 720.0, 496.0)], l.stroke(1.5, G3));
        if d.history.is_empty() {
            text(&app, &l, lx, 530.0, Align2::LEFT_CENTER, &tx("Todavía no ha jugado aquí.", "Hasn't played here yet."), inter(), 19.0, 0.0, G4);
        }
        for (i, (when, dur, games)) in d.history.iter().take(8).enumerate() {
            let y = 530.0 + i as f32 * 48.0;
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
