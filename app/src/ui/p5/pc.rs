//! P-21 · Ficha de un PC (prototipo `u_pc.html`): a la izquierda el PC en línea fina con sus
//! datos, «JUGAR» y volver; a la derecha sus ajustes (calidad, ratón, pantalla, encendido, nombre).

use super::form::{Ev, Form, Row};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Data {
    pub label: String,
    pub online: bool,
    pub state: String,
    pub game: String,
    pub monitor: String,
    pub can_play: bool,
    pub notices: usize,
    pub server_msg: Option<(String, bool)>,
    /// Lo que publica su equipo (vacío = no se sabe).
    pub gpu: String,
    pub cpu: String,
    pub screens: String,
    /// «DESDE HACE 4 H 12 MIN» o «APAGADO».
    pub on_since: String,
    /// Monitores 1 y 2 rellenos (pantalla preferida).
    pub mon_fill: [bool; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Play,
    /// Confirmado «Quitar de mi cuenta».
    Unlink,
}

pub struct PcScreen {
    enter: Anim,
    pub form: Form,
    pub id: String,
    confirm: Option<Anim>,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl PcScreen {
    pub fn new(ctx: &egui::Context, id: &str) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { enter: Anim::new(0.45), form: Form::new("pc"), id: id.to_string(), confirm: None, logo }
    }

    /// Pide confirmar «Quitar de mi cuenta».
    pub fn ask_unlink(&mut self) {
        self.confirm = Some(Anim::new(0.25));
        sfx::play("abrir");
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
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("conectar :: ajustes de este pc", "connect :: this pc's settings"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let dialog = self.confirm.is_some();
        let input2 = input && !dialog;

        // ---- izquierda
        let lx = 108.0 - 200.0 * (1.0 - t);
        text(&app, &l, lx, 145.0, Align2::LEFT_CENTER, &tx("TU PC", "YOUR PC"), mono(), 14.0, 5.0, G4);
        let gt = galley(&app, &l, &d.label.to_uppercase(), inter(), 76.0, -3.0, B);
        let tclip = app.with_clip_rect(l.r(lx - 4.0, 158.0, 800.0, 90.0).intersect(app.clip_rect()));
        for k in 0..=5 {
            tclip.galley(l.p(lx + 0.6 * k as f32, 160.0), gt.clone(), B);
        }
        app.circle_filled(l.p(lx + 11.0, 261.0), l.s(7.0), if d.online { B } else { G3 });
        let st = d.state.to_uppercase();
        let gs = galley(&app, &l, &st, bc(), 20.0, 0.0, N);
        let sr = l.r(lx + 30.0, 247.0, gs.size().x / l.scale + 26.0, 28.0);
        app.add(Shape::convex_polygon(skew_quad(sr, -12.0).to_vec(), B, Stroke::NONE));
        app.galley(sr.center() - gs.size() / 2.0, gs, N);
        // PC en línea fina: torre + pantalla
        let w = l.stroke(3.0, B);
        let (tx0, ty0) = (lx + 80.0, 372.0);
        app.line_segment([l.p(tx0, ty0), l.p(tx0 + 176.0, ty0)], w);
        app.line_segment([l.p(tx0 + 176.0, ty0), l.p(tx0 + 176.0, ty0 + 380.0)], w);
        app.line_segment([l.p(tx0 - 4.0, ty0 + 70.0), l.p(tx0 + 176.0, ty0 + 70.0)], w);
        app.circle_stroke(l.p(tx0 + 86.0, ty0 + 36.0), l.s(17.0), w);
        for k in 0..7 {
            let y = ty0 + 130.0 + k as f32 * 22.0;
            app.line_segment([l.p(tx0 + 16.0, y), l.p(tx0 + 156.0, y)], l.stroke(1.5, G4));
        }
        app.rect_stroke(l.r(tx0 - 24.0, ty0 + 380.0, 220.0, 14.0), 0.0, w, egui::StrokeKind::Inside);
        // u_pc dibujo(): dos monitores (el preferido relleno) y los datos del equipo con línea guía
        // (coordenadas del SVG del prototipo + (lx, 302))
        let o = |x: f32, y: f32| l.p(lx + x, 302.0 + y);
        for (k, (x, y, w2, h2, px)) in [(330.0, 120.0, 190.0, 120.0, 40.0), (540.0, 140.0, 160.0, 100.0, 36.0)].iter().enumerate() {
            let r = egui::Rect::from_min_max(o(*x, *y), o(x + w2, y + h2));
            let f = ctx.animate_bool_with_time(ui.id().with(("pc_mon", k)), d.mon_fill[k], 0.3);
            app.rect_filled(r, 0.0, B.gamma_multiply(f));
            app.rect_stroke(r, 0.0, w, egui::StrokeKind::Inside);
            let cx = x + w2 / 2.0;
            app.line_segment([o(cx, y + h2), o(cx, 280.0)], w);
            app.line_segment([o(cx - 38.0, 282.0), o(cx + 38.0, 282.0)], w);
            let col = if d.mon_fill[k] { N } else { Color32::from_rgb(0x3A, 0x3A, 0x40) };
            text(&app, &l, lx + cx, 302.0 + y + h2 / 2.0, Align2::CENTER_CENTER, &(k + 1).to_string(), bc(), *px, 0.0, col);
        }
        let dash = |s: &str| if s.is_empty() { "—".to_string() } else { s.to_uppercase() };
        let labels = [
            (tx("GRÁFICA", "GRAPHICS"), dash(&d.gpu), 170.0, 250.0, 330.0, 340.0),
            (tx("PROCESADOR", "PROCESSOR"), dash(&d.cpu), 170.0, 170.0, 330.0, 400.0),
            (tx("PANTALLAS", "SCREENS"), dash(&d.screens), 520.0, 120.0, 560.0, 40.0),
            (tx("ENCENDIDO", "POWERED ON"), d.on_since.to_uppercase(), 170.0, 450.0, 330.0, 470.0),
        ];
        for (k, (a, v, x1, y1, x2, y2)) in labels.iter().enumerate() {
            let tk = if reduce_motion() { 1.0 } else { ((el - 0.6 - k as f32 * 0.12) / 0.3).clamp(0.0, 1.0) };
            if tk < 1.0 {
                ctx.request_repaint();
            }
            let g4 = G4.gamma_multiply(tk);
            app.line_segment([o(*x1, *y1), o(x2 - 30.0, *y2)], l.stroke(1.5, g4));
            app.line_segment([o(x2 - 30.0, *y2), o(x2 - 6.0, *y2)], l.stroke(1.5, g4));
            app.circle_filled(o(*x1, *y1), l.s(5.0), B.gamma_multiply(tk));
            text(&app, &l, lx + x2, 302.0 + y2 - 8.0, Align2::LEFT_CENTER, a, mono(), 13.0, 2.0, g4);
            text(&app, &l, lx + x2, 302.0 + y2 + 16.0, Align2::LEFT_CENTER, v, bc(), 24.0, 0.0, B.gamma_multiply(tk));
        }
        text(&app, &l, lx + 330.0, 302.0 + 304.0, Align2::LEFT_CENTER, &format!("{}: {}", tx("PANTALLA PREFERIDA", "PREFERRED SCREEN"), d.monitor.to_uppercase()), mono(), 13.0, 1.0, G4);
        if !d.game.is_empty() {
            text(&app, &l, lx + 330.0, 302.0 + 530.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("JUGANDO", "PLAYING"), d.game.to_uppercase()), mono(), 14.0, 2.0, G5);
        }
        // JUGAR
        {
            // (si no se puede jugar ahora, la placa sale apagada: hueca y gris)
            let pr = l.r(lx, 894.0, 196.0, 56.0);
            let pq = skew_quad(pr, -8.0).to_vec();
            let fg = if d.can_play {
                app.add(Shape::convex_polygon(pq.iter().map(|v| *v + l.v(7.0, 7.0)).collect(), G3, Stroke::NONE));
                app.add(Shape::convex_polygon(pq, B, Stroke::NONE));
                N
            } else {
                app.add(Shape::closed_line(pq, l.stroke(2.0, G3)));
                G3
            };
            text(&app, &l, lx + 34.0, 922.0, Align2::LEFT_CENTER, "▶", bc(), 34.0, 0.0, fg);
            text(&app, &l, lx + 72.0, 924.0, Align2::LEFT_CENTER, &tx("JUGAR", "PLAY"), bc(), 40.0, 0.0, fg);
            let rp = ui.interact(pr, ui.id().with("pc_jugar"), egui::Sense::click());
            if rp.hovered() && d.can_play {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if rp.clicked() && d.can_play {
                act = Some(Action::Play);
            }
        }
        if back_button(ui, &app, &l, lx, 978.0, &tx("[<] VOLVER A CONECTAR [ESC]", "[<] BACK TO CONNECT [ESC]")) {
            act = Some(Action::Back);
        }

        // ---- derecha
        let rx = 944.0 + 200.0 * (1.0 - t);
        let typing = ctx.text_edit_focused();
        let ev = self.form.ui(ui, &l, rx, 136.0, 880.0, 840.0, rows, input2);
        if let Some((m, err)) = &d.server_msg {
            text(&app, &l, rx, 990.0, Align2::LEFT_CENTER, m, inter(), 16.0, 0.0, if *err { B } else { G5 });
        }
        if input2 && !typing && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Backspace)) {
            act = Some(Action::Back);
        }
        if input2 && !typing && d.can_play && ctx.input(|i| i.key_pressed(Key::P)) {
            act = Some(Action::Play);
        }
        keys_help(&app, &l, &[("↑↓", &tx("elegir", "pick")), ("← →", &tx("cambiar", "change")), ("P", &tx("jugar", "play")), ("ESC", &tx("volver", "back"))]);

        // ---- confirmar quitar
        if let Some(a) = self.confirm {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(560.0, 360.0, 800.0, 320.0);
            let mut res = None;
            egui::Area::new(egui::Id::new("pc_quitar_capa")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("¿QUITAR ESTE PC DE TU CUENTA?", "REMOVE THIS PC FROM YOUR ACCOUNT?"), bc(), 36.0, 0.0, N);
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = l.s(720.0);
                job.append(&tx("Dejará de estar en tu cuenta; para volver a usarlo tendrás que vincularlo otra vez.", "It will leave your account; to use it again you'll have to link it again."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 19.0), color: G3, ..Default::default() });
                fg.galley(l.p(o.x + 40.0, o.y + 90.0), fg.layout_job(job), G3);
                let (r1, w1) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 220.0, &tx("SÍ, QUITARLO", "YES, REMOVE IT"), true, 26.0, "pc_q_si");
                let (r2, _) = button_light(ui, &fg, &l, o.x + 60.0 + w1, o.y + 220.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 26.0, "pc_q_no");
                if r1.clicked() {
                    res = Some(true);
                }
                if r2.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape))) {
                    res = Some(false);
                }
            });
            match res {
                Some(true) => {
                    self.confirm = None;
                    act = Some(Action::Unlink);
                }
                Some(false) => {
                    self.confirm = None;
                    sfx::play("cerrar");
                }
                None => {}
            }
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return (None, ev);
        }
        (act, ev)
    }
}
