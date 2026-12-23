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
    /// PCs donde está el juego (si son 2 o más sale el selector): (nombre, detalle, apagado).
    pub pcs: Vec<(String, String, bool)>,
    pub pc_sel: usize,
    /// Dónde está instalado (t_juego #ruta); vacío si no se sabe.
    pub path: String,
    /// Juego de emulador que encuentran varios: con cuál se abre (zz23 «SE ABRE CON …»).
    pub opens_with: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Play,
    Pc(usize),
}

pub struct Juego {
    enter: Anim,
    pub form: Form,
    logo: Option<egui::TextureHandle>,
    pub id: String,
    /// PC elegido en el selector (0 = este).
    pub pc_sel: usize,
    /// Ruta del juego (se busca una vez).
    pub path: Option<String>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Juego {
    pub fn new(ctx: &egui::Context, id: &str) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), form: Form::new("juego"), logo, id: id.to_string(), pc_sel: 0, path: None }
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
        let src = if d.path.is_empty() { format!("{}{}", d.source.to_uppercase(), hours) } else { format!("{} · {}{}", d.path.to_uppercase(), d.source.to_uppercase(), hours) };
        let sc = app.with_clip_rect(l.r(150.0, 860.0, 640.0, 32.0).intersect(app.clip_rect()));
        text(&sc, &l, 214.0, 876.0, Align2::LEFT_CENTER, &src, mono(), 13.0, 1.0, G4);
        // JUGAR
        let pr = l.r(214.0, 898.0, 430.0, 62.0);
        let pq = skew_quad(pr, -6.0).to_vec();
        app.add(Shape::convex_polygon(pq.iter().map(|v| *v + l.v(7.0, 7.0)).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(pq, B, Stroke::NONE));
        text(&app, &l, 245.0, 929.0, Align2::LEFT_CENTER, "▶", bc(), 34.0, 0.0, N);
        let gj = text(&app, &l, 288.0, 931.0, Align2::LEFT_CENTER, &tx("JUGAR", "PLAY"), bc(), 44.0, 0.0, N);
        let hx = l.inv(gj.right_center()).x + 18.0;
        text_fit(&app, &l, hx, 942.0, Align2::LEFT_CENTER, &match &d.opens_with {
                Some(e) => format!("{} {}", tx("SE ABRE CON", "OPENS WITH"), e.to_uppercase()),
                None => tx("ENTER EN LA CARÁTULA", "ENTER ON THE COVER").to_string(),
            }, mono(), 13.0, 3.0, G3, 214.0 + 430.0 - 14.0 - hx);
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
        let multi = d.pcs.len() >= 2;
        let typing = ctx.text_edit_focused();
        let form_y = if multi {
            // ZZ2 ?p=1 · el juego está en varios PCs: título más pequeño y el selector de PC
            text(&app, &l, rx, 127.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("AJUSTES DEL JUEGO", "GAME SETTINGS"), d.source.to_uppercase()), mono(), 13.0, 3.0, G4);
            text(&app, &l, rx + 880.0, 127.0, Align2::RIGHT_CENTER, &tx(&format!("ESTÁ EN {} PCS · Q/E CAMBIA", d.pcs.len()), &format!("ON {} PCS · Q/E SWITCHES", d.pcs.len())), mono(), 13.0, 3.0, G4);
            let gt = galley(&app, &l, &d.name.to_uppercase(), inter(), 44.0, -1.0, B);
            for k in 0..=3 {
                app.galley(l.p(rx + 0.5 * k as f32, 136.0), gt.clone(), B);
            }
            let n = d.pcs.len();
            let gap = 10.0;
            let w = (880.0 - gap * (n as f32 - 1.0)) / n as f32;
            for (i, (name, sub, off)) in d.pcs.iter().enumerate() {
                let x = rx + i as f32 * (w + gap);
                let r = l.r(x, 196.0, w, 48.0);
                let q = skew_quad(r, -10.0).to_vec();
                let on = i == d.pc_sel;
                let resp = ui.interact(r, ui.id().with(("juego_pc", i)), egui::Sense::click());
                hover_own(&resp);
                let dim = if *off { 0.6 } else { 1.0 };
                if on {
                    app.add(Shape::convex_polygon(q.clone(), B, Stroke::NONE));
                } else if *off {
                    let mut pts = q.clone();
                    pts.push(q[0]);
                    app.add(Shape::dashed_line(&pts, l.stroke(2.0, G3.gamma_multiply(dim)), l.s(6.0), l.s(4.0)));
                } else {
                    app.add(Shape::closed_line(q.clone(), l.stroke(2.0, if resp.hovered() { G5 } else { G3 })));
                }
                text(&app, &l, x + 14.0, 214.0, Align2::LEFT_CENTER, &name.to_uppercase(), bc(), 20.0, 0.0, if on { N } else { G5.gamma_multiply(dim) });
                text(&app, &l, x + 12.0, 234.0, Align2::LEFT_CENTER, &sub.to_uppercase(), mono(), 11.0, 2.0, if on { G3 } else { G4.gamma_multiply(dim) });
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && !on {
                    act = Some(Action::Pc(i));
                    sfx::play("mover");
                }
            }
            if input && !typing {
                let n = d.pcs.len();
                if ctx.input(|i| i.key_pressed(Key::E)) {
                    act = Some(Action::Pc((d.pc_sel + 1) % n));
                    sfx::nav("mover");
                }
                if ctx.input(|i| i.key_pressed(Key::Q)) {
                    act = Some(Action::Pc((d.pc_sel + n - 1) % n));
                    sfx::nav("mover");
                }
            }
            262.0
        } else {
            text(&app, &l, rx, 147.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("AJUSTES DEL JUEGO", "GAME SETTINGS"), d.source.to_uppercase()), mono(), 14.0, 4.0, G4);
            let gt = galley(&app, &l, &d.name.to_uppercase(), inter(), 56.0, -2.0, B);
            let tclip = app.with_clip_rect(l.r(rx - 4.0, 160.0, 880.0, 70.0).intersect(app.clip_rect()));
            for k in 0..=4 {
                tclip.galley(l.p(rx + 0.5 * k as f32, 162.0), gt.clone(), B);
            }
            236.0
        };
        let ev = self.form.ui(ui, &l, rx, form_y, 880.0, 735.0 - (form_y - 236.0), rows, input);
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
