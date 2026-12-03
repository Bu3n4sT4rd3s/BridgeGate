//! P-11 · Ajustes de un juego (prototipo `t_juego.html`): carátula grande a la izquierda sobre una
//! franja oscura en diagonal, «JUGAR» y la lista de ajustes a la derecha.

use super::form::{Ev, Form, Row};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Data<'a> {
    pub name: String,
    pub source: String,
    pub fav: bool,
    pub played: u64,
    pub tex: Option<&'a egui::TextureHandle>,
    pub notices: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Play,
}

pub struct Juego {
    enter: Anim,
    pub form: Form,
    logo: Option<egui::TextureHandle>,
    pub id: String,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Juego {
    pub fn new(ctx: &egui::Context, id: &str) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { enter: Anim::new(0.45), form: Form::new("juego"), logo, id: id.to_string() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, rows: &mut [Row], input: bool) -> (Option<Action>, Option<(usize, Ev)>) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };

        // franja oscura en diagonal con rayas finas
        let band = [l.p(60.0, 50.0), l.p(960.0, 50.0), l.p(770.0, 1030.0), l.p(60.0, 1030.0)];
        geom::fill(&app, &band, Color32::from_rgb(0x16, 0x16, 0x19));
        let st = l.stroke(1.0, Color32::from_rgb(0x1F, 0x1F, 0x23));
        let mut k = -1000.0;
        while k < 1000.0 {
            let a = l.p(60.0 + k, 1030.0);
            let b = l.p(60.0 + k + 980.0 * 0.36, 50.0);
            app.with_clip_rect(egui::Rect::from_min_max(band[0], band[2]).union(egui::Rect::from_min_max(band[3], band[1])).intersect(app.clip_rect())).line_segment([a, b], st);
            k += 26.0;
        }
        // (la franja tapa las rayas que se salen por la diagonal)
        geom::fill(&app, &[l.p(960.0, 50.0), l.p(1100.0, 50.0), l.p(910.0, 1030.0), l.p(770.0, 1030.0)], N);

        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("biblioteca :: ajustes del juego", "library :: game settings"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }

        // carátula
        let cx = 450.0 - 300.0 * (1.0 - t);
        cover(&app, &l, pos2(cx, 480.0), 470.0, 595.0, -4.0 + 8.0 * (1.0 - t), 9.0, true, d.tex, &d.name, 1.0);
        if d.fav {
            // estrella de la esquina (polígono de 5 puntas con borde)
            let c = l.p(cx + 185.0, 182.0);
            let star = |r1: f32, r2: f32| -> Vec<Pos2> {
                (0..10).map(|i| {
                    let a = (i as f32 * 36.0 - 90.0).to_radians();
                    let r = if i % 2 == 0 { r1 } else { r2 };
                    c + egui::vec2(a.cos(), a.sin()) * l.s(r)
                }).collect()
            };
            geom::fill(&app, &star(62.0, 27.0), B);
            geom::fill(&app, &star(13.0, 5.5), N);
        }
        let hours = if d.played > 0 { format!(" · {} H", d.played / 3600) } else { String::new() };
        text(&app, &l, 214.0, 876.0, Align2::LEFT_CENTER, &format!("{}{}", d.source.to_uppercase(), hours), mono(), 14.0, 2.0, G4);
        // JUGAR
        let pr = l.r(214.0, 898.0, 430.0, 62.0);
        let pq = skew_quad(pr, -6.0).to_vec();
        app.add(Shape::convex_polygon(pq.iter().map(|v| *v + l.v(7.0, 7.0)).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(pq, B, Stroke::NONE));
        text(&app, &l, 245.0, 929.0, Align2::LEFT_CENTER, "▶", bc(), 34.0, 0.0, N);
        let gj = text(&app, &l, 288.0, 931.0, Align2::LEFT_CENTER, &tx("JUGAR", "PLAY"), bc(), 44.0, 0.0, N);
        text(&app, &l, l.inv(gj.right_center()).x + 18.0, 942.0, Align2::LEFT_CENTER, &tx("ENTER EN LA CARÁTULA", "ENTER ON THE COVER"), mono(), 13.0, 3.0, G3);
        let rp = ui.interact(pr, ui.id().with("juego_jugar"), egui::Sense::click());
        if rp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if rp.clicked() {
            act = Some(Action::Play);
        }
        if back_button(ui, &app, &l, 214.0, 982.0, &tx("[<] VOLVER A LA BIBLIOTECA [ESC]", "[<] BACK TO THE LIBRARY [ESC]")) {
            act = Some(Action::Back);
        }

        // derecha: título y ajustes
        let rx = 944.0 + 200.0 * (1.0 - t);
        text(&app, &l, rx, 147.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("AJUSTES DEL JUEGO", "GAME SETTINGS"), d.source.to_uppercase()), mono(), 14.0, 4.0, G4);
        let gt = galley(&app, &l, &d.name.to_uppercase(), inter(), 56.0, -2.0, B);
        let tclip = app.with_clip_rect(l.r(rx - 4.0, 160.0, 880.0, 70.0).intersect(app.clip_rect()));
        for k in 0..=4 {
            tclip.galley(l.p(rx + 0.5 * k as f32, 162.0), gt.clone(), B);
        }
        let typing = ctx.text_edit_focused();
        let ev = self.form.ui(ui, &l, rx, 236.0, 880.0, 735.0, rows, input);
        if input && !typing && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Backspace)) {
            act = Some(Action::Back);
        }
        keys_help(&app, &l, &[("↑↓", &tx("elegir", "pick")), ("← →", &tx("cambiar", "change")), ("ENTER", &tx("activar", "toggle")), ("ESC", &tx("volver", "back"))]);
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return (None, ev);
        }
        (act, ev)
    }
}
