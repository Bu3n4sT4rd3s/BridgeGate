//! y_primera · primera vez (bienvenida: crear una cuenta o vincular este PC a la mía) y la
//! contraseña al abrir. Fondo con el suelo en perspectiva y el logo encima.

use super::form::{Ev, Form, Row};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Suelo en perspectiva (líneas que se van al horizonte).
pub fn floor(p: &Painter, l: &Lienzo, t: f32) {
    let hz = 600.0;
    let c = Color32::from_rgb(0x2A, 0x2A, 0x30);
    for i in -12..=12 {
        let xb = 960.0 + i as f32 * 260.0;
        p.line_segment([l.p(960.0 + i as f32 * 26.0, hz), l.p(xb, 1040.0)], l.stroke(1.5, c));
    }
    let off = (t * 0.25).fract();
    for k in 0..12 {
        let f = (k as f32 + off) / 12.0;
        let y = hz + (1040.0 - hz) * f * f;
        p.line_segment([l.p(60.0, y), l.p(1860.0, y)], l.stroke(1.0 + 1.5 * f, c));
    }
    // brillo del horizonte
    p.rect_filled(l.r(60.0, hz - 2.0, 1800.0, 3.0), 0.0, Color32::from_rgb(0x3A, 0x3A, 0x42));
}

pub struct Data<'a> {
    pub msg: Option<(String, bool)>,
    pub pending: Option<String>,
    pub name: &'a mut String,
    pub pw: &'a mut String,
    pub pw2: &'a mut String,
    pub link: &'a mut String,
    pub code: &'a mut String,
}

pub enum Action {
    Register,
    LinkRequest,
    LinkCode,
}

pub struct Primera {
    start: std::time::Instant,
    /// 0 elegir · 1 crear · 2 vincular
    step: u8,
    choice: usize,
    form: Form,
    logo: Option<egui::TextureHandle>,
}

impl Primera {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { start: std::time::Instant::now(), step: 0, choice: 0, form: Form::new("primera"), logo }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: Data) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        sfx::keys(&ctx);
        let el = self.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.6).clamp(0.0, 1.0)) };
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        floor(&app, &l, if reduce_motion() { 0.0 } else { el });
        let typing = ctx.text_edit_focused();
        let k = |key: Key| if typing { 0 } else { ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) };
        let mut act = None;
        // logo
        if let Some(lg) = &self.logo {
            let s = 120.0 * (0.8 + 0.2 * t);
            app.image(lg.id(), l.r(960.0 - s / 2.0, 150.0 + 20.0 * (1.0 - t), s, s), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let title = match self.step {
            1 => tx("CREAR UNA CUENTA", "CREATE AN ACCOUNT"),
            2 => tx("VINCULAR A MI CUENTA", "LINK TO MY ACCOUNT"),
            _ => tx("BIENVENIDO", "WELCOME"),
        };
        text(&app, &l, 960.0, 330.0, Align2::CENTER_CENTER, &title, bcb(), 64.0, 2.0, B);
        let sub = match self.step {
            1 => tx("ESTE PC QUEDARÁ A SU CARGO", "THIS PC WILL BELONG TO IT"),
            2 => tx("SI YA USAS BRIDGE;GATE EN OTRO PC", "IF YOU ALREADY USE BRIDGE;GATE ON ANOTHER PC"),
            _ => tx("A BRIDGE;GATE · ESTE PC AÚN NO TIENE CUENTA", "TO BRIDGE;GATE · THIS PC HAS NO ACCOUNT YET"),
        };
        text(&app, &l, 960.0, 378.0, Align2::CENTER_CENTER, &sub, mono(), 14.0, 6.0, G5);
        if let Some(acc) = &d.pending {
            let m = tx(&format!("Has pedido que este PC pase a la cuenta «{acc}». Acéptalo desde uno de sus PCs (Conectar › Añadir un PC)."), &format!("You asked for this PC to join the account «{acc}». Accept it from one of its PCs (Connect › Add a PC)."));
            let r = text(&app, &l, 960.0, 420.0, Align2::CENTER_CENTER, &m, inter(), 18.0, 0.0, N);
            app.rect_filled(r.expand2(l.v(16.0, 8.0)), 0.0, B);
            text(&app, &l, 960.0, 420.0, Align2::CENTER_CENTER, &m, inter(), 18.0, 0.0, N);
        }
        match self.step {
            0 => {
                if k(Key::ArrowLeft) + k(Key::ArrowRight) > 0 {
                    self.choice = 1 - self.choice;
                    sfx::nav("mover");
                }
                let opts = [(tx("CREAR UNA CUENTA", "CREATE AN ACCOUNT"), tx("ESTE PC QUEDARÁ A SU CARGO", "THIS PC WILL BELONG TO IT")), (tx("VINCULAR A MI CUENTA", "LINK TO MY ACCOUNT"), tx("SI YA USAS BRIDGE;GATE EN OTRO PC", "IF YOU USE BRIDGE;GATE ON ANOTHER PC"))];
                for (i, (a, b)) in opts.iter().enumerate() {
                    let on = i == self.choice;
                    let x = 560.0 + i as f32 * 420.0 + if on { 0.0 } else { 10.0 };
                    let y = 470.0 + if on { 0.0 } else { 10.0 };
                    let r = l.r(x, y, 380.0, 104.0);
                    let q = skew_quad(r, -4.0).to_vec();
                    if on {
                        app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), G3, Stroke::NONE));
                        app.add(Shape::convex_polygon(q, B, Stroke::NONE));
                    } else {
                        app.add(Shape::convex_polygon(q, Color32::from_rgb(0x12, 0x12, 0x15), l.stroke(2.0, G3)));
                    }
                    let fg = if on { N } else { G5 };
                    text(&app, &l, x + 30.0, y + 26.0, Align2::LEFT_CENTER, &format!("{} {}", tx("OPCIÓN", "OPTION"), i + 1), mono(), 11.0, 4.0, if on { G4 } else { G4 });
                    text(&app, &l, x + 28.0, y + 56.0, Align2::LEFT_CENTER, a, bcb(), 30.0, 0.0, fg);
                    let g = galley(&app, &l, b, bc(), 13.0, 0.0, if on { B } else { G5 });
                    let tr = l.r(x + 28.0, y + 74.0, g.size().x / l.scale + 16.0, 20.0);
                    app.rect_filled(tr, 0.0, if on { N } else { G3 });
                    app.galley(tr.center() - g.size() / 2.0, g, B);
                    let resp = ui.interact(r, ui.id().with(("prim_op", i)), egui::Sense::click());
                    if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.choice = i;
                    }
                    if resp.clicked() {
                        self.choice = i;
                        self.step = 1 + i as u8;
                        sfx::play("confirmar");
                    }
                }
                if k(Key::Enter) > 0 {
                    self.step = 1 + self.choice as u8;
                    self.form = Form::new("primera");
                    sfx::play("confirmar");
                }
                text(&app, &l, 960.0, 640.0, Align2::CENTER_CENTER, &tx("← → ELIGE · ENTER", "← → CHOOSE · ENTER"), mono(), 12.0, 5.0, G4);
            }
            _ => {
                let mut rows: Vec<Row> = if self.step == 1 {
                    vec![
                        Row::Text { title: tx("Nombre de usuario", "Username"), help: tx("Con él te añaden tus amigos.", "Friends add you with it."), value: d.name.clone(), hint: String::new() },
                        Row::Password { title: tx("Contraseña", "Password"), help: tx("Mínimo 4 caracteres.", "At least 4 characters."), value: d.pw.clone() },
                        Row::Password { title: tx("Repítela", "Repeat it"), help: if !d.pw2.is_empty() && d.pw != d.pw2 { tx("No coinciden.", "They don't match.") } else { String::new() }, value: d.pw2.clone() },
                        Row::Button { title: tx("Crear la cuenta", "Create the account"), help: String::new(), label: tx("CREAR", "CREATE") },
                    ]
                } else {
                    vec![
                        Row::Group(tx("PIDIÉNDOLO", "BY REQUEST")),
                        Row::Text { title: tx("Tu usuario", "Your username"), help: tx("Lo aceptas desde otro de tus PCs.", "You accept it from another of your PCs."), value: d.link.clone(), hint: String::new() },
                        Row::Button { title: tx("Pedir vincular", "Request link"), help: String::new(), label: tx("PEDIR", "REQUEST") },
                        Row::Group(tx("CON CÓDIGO", "WITH A CODE")),
                        Row::Text { title: tx("Código de vinculación", "Link code"), help: tx("Se crea en otro de tus PCs: Conectar › Añadir un PC.", "Created on another of your PCs: Connect › Add a PC."), value: d.code.clone(), hint: String::new() },
                        Row::Button { title: tx("Vincular con código", "Link with code"), help: String::new(), label: tx("VINCULAR", "LINK") },
                    ]
                };
                let h: f32 = if self.step == 1 { 290.0 } else { 380.0 };
                let bg = l.r(540.0, 440.0, 840.0, h + 40.0);
                app.rect_filled(bg, 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, 235));
                app.rect_stroke(bg, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
                let ev = self.form.ui(ui, &l, 560.0, 460.0, 800.0, h, &mut rows, true);
                let val = |r: &Row| match r { Row::Text { value, .. } | Row::Password { value, .. } => value.clone(), _ => String::new() };
                if self.step == 1 {
                    *d.name = val(&rows[0]);
                    *d.pw = val(&rows[1]);
                    *d.pw2 = val(&rows[2]);
                } else {
                    *d.link = val(&rows[1]);
                    *d.code = val(&rows[4]);
                }
                if let Some((i, e)) = ev {
                    if self.step == 1 && (i == 3 || (i == 2 && e == Ev::Pressed)) {
                        if !d.name.trim().is_empty() && d.pw.chars().count() >= 4 && d.pw == d.pw2 {
                            act = Some(Action::Register);
                        } else {
                            sfx::play("error");
                        }
                    }
                    if self.step == 2 && (i == 2 || (i == 1 && e == Ev::Pressed)) && !d.link.trim().is_empty() {
                        act = Some(Action::LinkRequest);
                    }
                    if self.step == 2 && (i == 5 || (i == 4 && e == Ev::Pressed)) && !d.code.trim().is_empty() {
                        act = Some(Action::LinkCode);
                    }
                }
                if back_button(ui, &app, &l, 540.0, 440.0 + h + 70.0, &tx("[<] VOLVER", "[<] BACK")) || k(Key::Escape) > 0 {
                    self.step = 0;
                    sfx::play("cerrar");
                }
            }
        }
        if let Some((m, err)) = &d.msg {
            let r = text(&app, &l, 960.0, 900.0, Align2::CENTER_CENTER, m, inter(), 19.0, 0.0, if *err { N } else { B });
            if *err {
                app.rect_filled(r.expand2(l.v(14.0, 6.0)), 0.0, B);
                text(&app, &l, 960.0, 900.0, Align2::CENTER_CENTER, m, inter(), 19.0, 0.0, N);
            }
        }
        // migas
        let crumbs = [tx("BIENVENIDA", "WELCOME"), tx("CUENTA", "ACCOUNT")];
        let mut x = 1830.0;
        for (i, c) in crumbs.iter().enumerate().rev() {
            let on = (i == 0 && self.step == 0) || (i == 1 && self.step > 0);
            let g = galley(&app, &l, c, bcb(), 13.0, 0.0, if on { N } else { G4 });
            let w = g.size().x / l.scale + 20.0;
            x -= w + 6.0;
            let r = l.r(x, 990.0, w, 22.0);
            let q = skew_quad(r, -10.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q, l.stroke(1.0, G3)));
            }
            app.galley(r.center() - g.size() / 2.0, g, N);
        }
        let _ = self.logo.is_some();
        if !reduce_motion() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        act
    }
}

/// Contraseña al abrir: banda blanca inclinada con la foto (inicial) y el campo.
pub fn lock(ui: &mut egui::Ui, user: &str, pw: &mut String, msg: Option<(String, bool)>, waiting: bool) -> bool {
    let ctx = ui.ctx().clone();
    let screen = ui.max_rect();
    let l = Lienzo::fit(screen);
    let p = ui.painter_at(screen);
    frame(&p, &l, screen);
    let app = p.with_clip_rect(app_rect(&l));
    let band = [l.p(60.0, 470.0), l.p(1860.0, 300.0), l.p(1860.0, 610.0), l.p(60.0, 790.0)];
    geom::fill(&app, &band, B);
    let c = l.p(380.0, 520.0);
    app.circle_filled(c + l.v(10.0, 10.0), l.s(132.0), G3);
    app.circle_filled(c, l.s(132.0), N);
    app.circle_filled(c, l.s(120.0), B);
    app.circle_filled(c, l.s(110.0), N);
    let letter: String = user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    app.text(c, Align2::CENTER_CENTER, letter, l.font(inter(), 110.0), B);
    text(&app, &l, 560.0, 430.0, Align2::LEFT_CENTER, &tx("BRIDGE;GATE ESTÁ BLOQUEADO EN ESTE PC", "BRIDGE;GATE IS LOCKED ON THIS PC"), mono(), 13.0, 5.0, G4);
    text(&app, &l, 556.0, 482.0, Align2::LEFT_CENTER, &tx(&format!("Contraseña de la cuenta «{user}»"), &format!("Password of the account «{user}»")), inter(), 56.0, -2.0, N);
    let fr = l.r(560.0, 528.0, 560.0, 50.0);
    app.add(Shape::convex_polygon(skew_quad(fr, -3.0).to_vec(), N, Stroke::NONE));
    let id = egui::Id::new(("p5tf", "lock_pw"));
    let te = egui::TextEdit::singleline(pw).id(id).password(true).frame(egui::Frame::NONE).font(l.font(mono(), 22.0)).text_color(B).desired_width(fr.width() - l.s(30.0));
    let r = ui.put(fr.shrink2(l.v(16.0, 10.0)), te);
    if !ctx.memory(|m| m.has_focus(id)) && !waiting {
        r.request_focus();
    }
    let enter = r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
    let (rb, _) = button(ui, &app, &l, 1140.0, 536.0, &if waiting { tx("COMPROBANDO…", "CHECKING…") } else { tx("ENTRAR", "ENTER") }, true, 22.0, "lock_ok");
    if let Some((m, err)) = msg {
        text(&app, &l, 560.0, 640.0, Align2::LEFT_CENTER, &m, inter(), 19.0, 0.0, if err { N } else { G4 });
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
    (enter || rb.clicked()) && !pw.is_empty() && !waiting
}
