//! y_primera · primera vez (bienvenida: crear una cuenta o vincular este PC a la mía) y la
//! contraseña al abrir. Fondo con el suelo en perspectiva y el logo encima.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Suelo en perspectiva (líneas que se van al horizonte).
pub fn floor(p: &Painter, l: &Lienzo, t: f32) {
    let hz = 648.0;
    // foco de luz suave sobre el suelo
    let mut m = egui::Mesh::default();
    let c = l.p(960.0, hz - 20.0);
    m.colored_vertex(c, Color32::from_rgba_unmultiplied(0x24, 0x24, 0x28, 110));
    let n = 48;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        m.colored_vertex(c + vec2(a.cos() * l.s(760.0), a.sin() * l.s(330.0)), Color32::TRANSPARENT);
    }
    for i in 0..n as u32 {
        m.add_triangle(0, 1 + i, 2 + i);
    }
    p.add(Shape::mesh(m));
    // fuga: las líneas se apagan hacia el horizonte y hacia abajo
    let fade = |f: f32| -> u8 { (38.0 * (f / 0.25).min(1.0) * ((1.0 - f) / 0.4).min(1.0)) as u8 };
    for i in -12..=12 {
        let x0 = 960.0 + i as f32 * 26.0;
        let x1 = 960.0 + i as f32 * 260.0;
        let steps = 8;
        for k in 0..steps {
            let (f0, f1) = (k as f32 / steps as f32, (k + 1) as f32 / steps as f32);
            let a = fade((f0 + f1) / 2.0);
            p.line_segment([l.p(x0 + (x1 - x0) * f0, hz + (1040.0 - hz) * f0), l.p(x0 + (x1 - x0) * f1, hz + (1040.0 - hz) * f1)], l.stroke(2.0, Color32::from_white_alpha(a)));
        }
    }
    let off = (t / 9.0).fract();
    for k in 0..9 {
        let f = (k as f32 + off) / 9.0;
        let y = hz + (1040.0 - hz) * f * f;
        p.line_segment([l.p(60.0, y), l.p(1860.0, y)], l.stroke(2.0, Color32::from_white_alpha(fade(f * f))));
    }
    // horizonte: brillo en el centro
    let mut m = egui::Mesh::default();
    for (x, a) in [(60.0, 0u8), (960.0, 56), (1860.0, 0)] {
        m.colored_vertex(l.p(x, hz - 1.0), Color32::from_white_alpha(a));
        m.colored_vertex(l.p(x, hz + 1.0), Color32::from_white_alpha(a));
    }
    for i in 0..2u32 {
        m.add_triangle(i * 2, i * 2 + 1, i * 2 + 2);
        m.add_triangle(i * 2 + 1, i * 2 + 2, i * 2 + 3);
    }
    p.add(Shape::mesh(m));
}

pub struct Data<'a> {
    pub msg: Option<(String, bool)>,
    pub pending: Option<String>,
    /// La cuenta ya existe (recién creada o aceptada): «CUENTA X CREADA · LISTO».
    pub done: Option<String>,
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

const PAPER2: Color32 = Color32::from_rgb(0xE2, 0xE1, 0xDC);
const LINE: Color32 = Color32::from_rgb(0x9A, 0x9A, 0xA0);
const MUTE: Color32 = Color32::from_rgb(0x55, 0x55, 0x5C);
const MUTE2: Color32 = Color32::from_rgb(0x76, 0x76, 0x7E);

/// Logo de la primera vez (gris, como en el HUD: el diseño es monocromo).
pub fn logo_color(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
        let i = i.to_rgba8();
        ctx.load_texture("p5_logo_primera", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
    })
}

/// Reflejo tenue bajo una forma (degradado de arriba abajo).
fn reflection(p: &Painter, l: &Lienzo, x0: f32, x1: f32, y: f32, h: f32, alpha: u8) {
    let mut m = egui::Mesh::default();
    let top = Color32::from_white_alpha(alpha);
    m.colored_vertex(l.p(x0, y), top);
    m.colored_vertex(l.p(x1, y), top);
    m.colored_vertex(l.p(x1, y + h), Color32::TRANSPARENT);
    m.colored_vertex(l.p(x0, y + h), Color32::TRANSPARENT);
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(Shape::mesh(m));
}

/// Rombos de una contraseña.
fn diamonds(p: &Painter, l: &Lienzo, x: f32, y: f32, n: usize, c: Color32) -> f32 {
    for i in 0..n.min(24) {
        let cx = x + 10.0 + i as f32 * 22.0;
        let q = [l.p(cx, y - 8.0), l.p(cx + 8.0, y), l.p(cx, y + 8.0), l.p(cx - 8.0, y)];
        p.add(Shape::convex_polygon(q.to_vec(), c, Stroke::NONE));
    }
    n.min(24) as f32 * 22.0
}

pub struct Primera {
    /// Cuenta cuya espera se ha dejado (Esc) para elegir otra cosa.
    skip_wait: Option<String>,
    start: std::time::Instant,
    /// 0 elegir · 1 crear · 2 vincular
    step: u8,
    choice: usize,
    /// campo elegido en la hoja
    field: usize,
    /// vincular: 0 pidiéndolo · 1 con código
    mode: usize,
    err: String,
    opened: std::time::Instant,
    pub done_at: Option<std::time::Instant>,
    logo: Option<egui::TextureHandle>,
    /// Temblor de la hoja tras un error (y_primera «sh», 400 ms).
    shake_at: Option<Instant>,
    /// Ver la contraseña que se escribe (botón del ojo).
    show_pw: bool,
}

/// Ojo para ver u ocultar la contraseña (tachado = oculta).
fn eye(p: &Painter, l: &Lienzo, cx: f32, cy: f32, open: bool, c: Color32) {
    let pts: Vec<Pos2> = (0..=16)
        .map(|i| {
            let a = i as f32 / 16.0 * std::f32::consts::TAU;
            l.p(cx + 13.0 * a.cos(), cy + 7.5 * a.sin() * (1.0 - 0.35 * a.cos().abs()))
        })
        .collect();
    p.add(Shape::closed_line(pts, l.stroke(2.0, c)));
    p.circle_filled(l.p(cx, cy), l.s(3.6), c);
    if !open {
        p.line_segment([l.p(cx - 13.0, cy + 9.0), l.p(cx + 13.0, cy - 9.0)], l.stroke(2.4, c));
    }
}

impl Primera {
    pub fn new(ctx: &egui::Context) -> Self {
        let now = std::time::Instant::now();
        Self { start: now, step: 0, choice: 0, field: 0, mode: 0, err: String::new(), opened: now, done_at: None, logo: logo_color(ctx), shake_at: None, show_pw: false, skip_wait: None }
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
        // sala: foco de luz, suelo, horizonte
        floor(&app, &l, if reduce_motion() { 0.0 } else { el });
        let mut act = None;
        // pantallas de espera / listo
        // (Esc en la espera: volver a elegir. Si te equivocaste de cuenta, no había salida; y si entre
        // tanto la aceptan, entra igual)
        if d.done.is_none() && d.pending.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.skip_wait = d.pending.clone();
        }
        if d.done.is_some() || (d.pending.is_some() && d.pending != self.skip_wait) {
            let (h, body, ok) = match &d.done {
                Some(n) => (tx(&format!("CUENTA «{n}» CREADA"), &format!("ACCOUNT «{n}» CREATED")), tx("Este PC queda a su cargo. Ya puedes añadir tus otros PCs y a tus amigos.", "This PC now belongs to it. You can add your other PCs and your friends."), true),
                None => {
                    let acc = d.pending.clone().unwrap_or_default();
                    (tx("ESPERANDO A QUE LO ACEPTES", "WAITING FOR YOU TO ACCEPT IT"), tx(&format!("Has pedido que este PC pase a la cuenta «{acc}». Acéptalo desde uno de sus PCs (Conectar › Añadir un PC). ESC: volver."), &format!("You asked for this PC to join the account «{acc}». Accept it from one of its PCs (Connect › Add a PC). ESC: back.")), false)
                }
            };
            if let Some(lg) = &self.logo {
                app.image(lg.id(), l.r(890.0, 255.0, 140.0, 140.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            text(&app, &l, 960.0, 466.0, Align2::CENTER_CENTER, &h, bcb(), 60.0, 0.0, B);
            let mut job = egui::text::LayoutJob::simple(body, l.font(inter(), 20.0), G5, l.s(1000.0));
            job.halign = egui::Align::Center;
            app.galley(l.p(960.0, 505.0), app.layout_job(job), G5);
            if ok {
                let r = l.r(860.0, 580.0, 200.0, 90.0);
                let c = r.center();
                let rot = |v: Pos2, a: f32| c + egui::emath::Rot2::from_angle(a) * (v - c);
                let q: Vec<Pos2> = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].iter().map(|v| rot(*v, -0.1)).collect();
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(12.0, 12.0)).collect(), G3, Stroke::NONE));
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
                text(&app, &l, 960.0, 625.0, Align2::CENTER_CENTER, &tx("LISTO", "DONE"), bcb(), 64.0, 0.0, N);
            } else {
                for i in 0..3 {
                    let ph = ((el * 1.0 / 1.2 - i as f32 * 0.2 / 1.2).fract() * std::f32::consts::TAU).cos() * 0.5 + 0.5;
                    let s = 13.0 * (0.4 + 0.6 * ph);
                    let cx = 920.0 + i as f32 * 40.0;
                    let q = [l.p(cx, 600.0 - s), l.p(cx + s, 600.0), l.p(cx, 600.0 + s), l.p(cx - s, 600.0)];
                    app.add(Shape::convex_polygon(q.to_vec(), Color32::from_white_alpha((80.0 + 175.0 * ph) as u8), Stroke::NONE));
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
            self.crumbs(&app, &l);
            return None;
        }
        // logo
        if let Some(lg) = &self.logo {
            // «slam»: cae de 2,4× girando −20° (600 ms)
            let ks = if reduce_motion() { 1.0 } else { ease((el / 0.6).clamp(0.0, 1.0)) };
            let s = 140.0 * (2.4 - 1.4 * ks);
            let rot = egui::emath::Rot2::from_angle((-20.0 * (1.0 - ks)).to_radians());
            let r = l.r(960.0 - s / 2.0, 325.0 - s / 2.0, s, s);
            let mut m = egui::Mesh::with_texture(lg.id());
            m.add_rect_with_uv(r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(ks));
            let c = r.center();
            for v in &mut m.vertices {
                v.pos = c + rot * (v.pos - c);
            }
            app.add(Shape::mesh(m));
        }
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
        if self.step == 0 {
            text(&app, &l, 960.0, 447.0, Align2::CENTER_CENTER, &tx("BIENVENIDO", "WELCOME"), bcb(), 58.0, 3.0, B);
            text(&app, &l, 960.0, 492.0, Align2::CENTER_CENTER, &tx("A BRIDGE;GATE · ESTE PC AÚN NO TIENE CUENTA", "TO BRIDGE;GATE · THIS PC HAS NO ACCOUNT YET"), bcb(), 13.0, 5.0, G5);
            if k(Key::ArrowLeft) + k(Key::ArrowRight) > 0 {
                self.choice = 1 - self.choice;
                sfx::nav("mover");
            }
            let opts = [(tx("CREAR UNA CUENTA", "CREATE AN ACCOUNT"), tx("ESTE PC QUEDARÁ A SU CARGO", "THIS PC WILL BELONG TO IT")), (tx("VINCULAR A MI CUENTA", "LINK TO MY ACCOUNT"), tx("SI YA USAS BRIDGE;GATE EN OTRO PC", "IF YOU USE BRIDGE;GATE ON ANOTHER PC"))];
            for (i, (a, b)) in opts.iter().enumerate() {
                let on = i == self.choice;
                let x = 560.0 + i as f32 * 420.0 + if on { 0.0 } else { 10.0 };
                let y = 545.0 + if on { 0.0 } else { 10.0 };
                let r = l.r(x, y, 380.0, 110.0);
                let q = skew_quad(r, -4.0).to_vec();
                reflection(&app, &l, x, x + 380.0, y + 124.0, 44.0, if on { 26 } else { 10 });
                if on {
                    app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(8.0, 8.0)).collect(), G3, Stroke::NONE));
                    app.add(Shape::convex_polygon(q, B, Stroke::NONE));
                } else {
                    app.add(Shape::convex_polygon(q, Color32::from_rgb(0x14, 0x14, 0x16), l.stroke(3.0, Color32::from_rgb(0x66, 0x66, 0x6C))));
                }
                let fg = if on { N } else { Color32::from_rgb(0x88, 0x88, 0x8E) };
                text(&app, &l, x + 34.0, y + 25.0, Align2::LEFT_CENTER, &format!("{} {}", tx("OPCIÓN", "OPTION"), i + 1), mono(), 11.0, 2.0, MUTE2);
                text(&app, &l, x + 33.0, y + 53.0, Align2::LEFT_CENTER, a, bcb(), 27.0, 0.5, fg);
                let g = galley(&app, &l, b, bcb(), 12.0, 0.0, if on { B } else { N });
                let tr = l.r(x + 36.0, y + 75.0, g.size().x / l.scale + 28.0, 18.0);
                app.add(Shape::convex_polygon(skew_quad(tr, -12.0).to_vec(), if on { N } else { Color32::from_rgb(0x88, 0x88, 0x8E) }, Stroke::NONE));
                app.galley(tr.center() - g.size() / 2.0, g, B);
                let resp = ui.interact(r, ui.id().with(("prim_op", i)), egui::Sense::click());
                if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                    self.choice = i;
                }
                if resp.clicked() {
                    self.choice = i;
                    self.open(1 + i as u8);
                }
            }
            if k(Key::Enter) > 0 {
                self.open(1 + self.choice as u8);
            }
            text(&app, &l, 960.0, 750.0, Align2::CENTER_CENTER, &tx("←  →  ELIGE  ·  ENTER", "←  →  CHOOSE  ·  ENTER"), mono(), 12.0, 5.0, G4);
        } else {
            act = self.sheet(ui, &app, &l, d);
        }
        self.crumbs(&app, &l);
        if !reduce_motion() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        act
    }

    fn open(&mut self, step: u8) {
        self.step = step;
        self.field = 0;
        self.err.clear();
        self.opened = std::time::Instant::now();
        sfx::play("confirmar");
    }

    fn crumbs(&self, app: &Painter, l: &Lienzo) {
        let crumbs = [tx("BIENVENIDA", "WELCOME"), tx("CONTRASEÑA AL ABRIR", "PASSWORD ON OPEN")];
        let mut x = 1820.0;
        for (i, c) in crumbs.iter().enumerate().rev() {
            let on = i == 0;
            let g = galley(app, l, c, bcb(), 15.0, 0.0, if on { N } else { G4 });
            let w = g.size().x / l.scale + 30.0;
            x -= w + 6.0;
            let r = l.r(x, 981.0, w, 24.0);
            let q = skew_quad(r, -12.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q, Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, 90), Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q, l.stroke(2.0, Color32::from_rgba_unmultiplied(0x3A, 0x3A, 0x40, 90))));
            }
            app.galley(r.center() - g.size() / 2.0, g, N);
        }
    }

    /// La hoja abierta (crear: blanca · vincular: oscura), inclinada sobre el suelo.
    fn sheet(&mut self, ui: &mut egui::Ui, app: &Painter, l: &Lienzo, d: Data) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let mut l2 = *l;
        if let Some(t0) = self.shake_at {
            let e = t0.elapsed().as_secs_f32() / 0.4;
            if e < 1.0 {
                // 20 % −12 · 40 % 10 · 60 % −6 · 80 % 3
                let keys = [(0.0, 0.0), (0.2, -12.0), (0.4, 10.0), (0.6, -6.0), (0.8, 3.0), (1.0, 0.0)];
                let i = keys.iter().rposition(|k| k.0 <= e).unwrap_or(0).min(4);
                let (a, b) = (keys[i], keys[i + 1]);
                l2.origin.x += l.s(a.1 + (b.1 - a.1) * (e - a.0) / (b.0 - a.0));
                ctx.request_repaint();
            }
        }
        let l = &l2;
        let create = self.step == 1;
        let (paper, ink, label_c, line_c, act_bg, act_line) = if create { (B, N, MUTE, LINE, PAPER2, N) } else { (Color32::from_rgb(0x14, 0x14, 0x16), B, G4, G3, Color32::from_rgb(0x1C, 0x1C, 0x1F), B) };
        // campos: (etiqueta, ayuda, valor, contraseña) + botón
        let mut vals: Vec<(String, String, &mut String, bool)> = if create {
            vec![
                (tx("NOMBRE DE USUARIO", "USERNAME"), tx("Con él te añaden tus amigos y vinculas tus otros PCs.", "Friends add you with it and you link your other PCs."), d.name, false),
                (tx("CONTRASEÑA", "PASSWORD"), String::new(), d.pw, true),
                (tx("REPÍTELA", "REPEAT IT"), String::new(), d.pw2, true),
            ]
        } else if self.mode == 0 {
            vec![(tx("TU USUARIO", "YOUR USERNAME"), tx("Lo aceptas desde otro de tus PCs.", "You accept it from another of your PCs."), d.link, false)]
        } else {
            vec![(tx("CÓDIGO DE VINCULACIÓN", "LINK CODE"), tx("El código se crea en otro de tus PCs: Conectar › Añadir un PC.", "The code is created on another of your PCs: Connect › Add a PC."), d.code, false)]
        };
        let btn = if create { tx("CREAR CUENTA", "CREATE ACCOUNT") } else if self.mode == 0 { tx("PEDIR VINCULAR", "REQUEST LINK") } else { tx("VINCULAR CON CÓDIGO", "LINK WITH CODE") };
        let n = vals.len() + 1;
        // teclas
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
        let mv = k(Key::ArrowDown) as isize - k(Key::ArrowUp) as isize + scroll_steps(&ctx, "prim_hoja").signum() as isize;
        if mv != 0 {
            self.field = (self.field as isize + mv).clamp(0, n as isize - 1) as usize;
            sfx::nav("mover");
        }
        let tab = k(Key::Tab) > 0;
        if tab && !create {
            self.mode = 1 - self.mode;
            self.field = 0;
            sfx::play("pestana");
        } else if tab {
            self.field = (self.field + 1) % n;
        }
        let enter = k(Key::Enter) > 0;
        let mut submit = false;
        if enter {
            if self.field + 1 < n {
                self.field += 1;
            } else {
                submit = true;
            }
        }
        if k(Key::Escape) > 0 {
            self.step = 0;
            sfx::play("cerrar");
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(("p5tf", "prim_campo"))));
            return None;
        }
        // hoja
        let a = if reduce_motion() { 1.0 } else { ease((self.opened.elapsed().as_secs_f32() / 0.45).clamp(0.0, 1.0)) };
        let y0 = 435.0 + 30.0 * (1.0 - a);
        let h = if create { 317.0 } else { 300.0 };
        let q = [l.p(625.0, y0), l.p(1345.0, y0), l.p(1305.0, y0 + h), l.p(583.0, y0 + h)];
        reflection(app, l, 603.0, 1313.0, y0 + h + 14.0, 90.0, (24.0 * a) as u8);
        geom::fill(app, &q.map(|v| v + l.v(8.0, 8.0)), Color32::from_rgba_unmultiplied(0x3A, 0x3A, 0x40, (255.0 * a) as u8));
        geom::fill(app, &q, paper);
        if !create {
            app.line_segment([q[0], q[1]], l.stroke(4.0, B));
        }
        let x = 668.0;
        let mut y = y0 + 33.0;
        text(app, l, x, y, Align2::LEFT_CENTER, &if create { tx("OPCIÓN 1", "OPTION 1") } else { tx("OPCIÓN 2", "OPTION 2") }, mono(), 11.0, 2.0, if create { MUTE2 } else { G4 });
        text(app, l, x, y + 27.0, Align2::LEFT_CENTER, &if create { tx("CREAR UNA CUENTA", "CREATE AN ACCOUNT") } else { tx("VINCULAR A MI CUENTA", "LINK TO MY ACCOUNT") }, bcb(), 27.0, 0.5, ink);
        text(app, l, 1243.0, y + 28.0, Align2::RIGHT_CENTER, &tx("ESC · VOLVER", "ESC · BACK"), mono(), 11.0, 2.0, if create { MUTE2 } else { G4 });
        y += 74.0;
        if !create {
            // pestañas de modo
            let mut mx = x;
            for (i, m) in [tx("PEDIR VINCULAR", "REQUEST LINK"), tx("CON CÓDIGO", "WITH A CODE")].iter().enumerate() {
                let on = i == self.mode;
                let g = galley(app, l, m, bcb(), 17.0, 0.0, if on { N } else { G4 });
                let r = l.r(mx, y - 4.0, g.size().x / l.scale + 30.0, 26.0);
                let qq = skew_quad(r, -12.0).to_vec();
                if on {
                    app.add(Shape::convex_polygon(qq, B, Stroke::NONE));
                } else {
                    app.add(Shape::closed_line(qq, l.stroke(2.0, G3)));
                }
                app.galley(r.center() - g.size() / 2.0, g, N);
                if ui.interact(r, ui.id().with(("prim_modo", i)), egui::Sense::click()).clicked() {
                    self.mode = i;
                    self.field = 0;
                }
                mx += r.width() / l.scale + 8.0;
            }
            text(app, l, mx + 10.0, y + 9.0, Align2::LEFT_CENTER, &tx("TAB · CAMBIAR", "TAB · SWITCH"), mono(), 10.0, 2.0, MUTE2);
            y += 50.0;
        }
        let fid = egui::Id::new(("p5tf", "prim_campo"));
        for (i, (label, help, value, pw)) in vals.iter_mut().enumerate() {
            let on = i == self.field;
            let cy = y + i as f32 * 48.0;
            let long = label.chars().count() > 16;
            text(app, l, x, cy, Align2::LEFT_CENTER, label, mono(), if long { 10.0 } else { 11.0 }, if long { 0.5 } else { 2.0 }, label_c);
            let fr = l.r(830.0, cy - 18.0, 320.0, 34.0);
            if on {
                app.add(Shape::convex_polygon(skew_quad(fr, -6.0).to_vec(), act_bg, Stroke::NONE));
            }
            app.line_segment([l.p(830.0, cy + 17.0), l.p(1150.0, cy + 17.0)], l.stroke(4.0, if on { act_line } else { line_c }));
            let shown = if value.is_empty() {
                text(app, l, 844.0, cy, Align2::LEFT_CENTER, &label.to_lowercase(), bcb(), 22.0, 0.5, if create { Color32::from_rgb(0xB0, 0xB0, 0xB0) } else { G3 });
                0.0
            } else if *pw && !self.show_pw {
                diamonds(app, l, 840.0, cy, value.chars().count(), ink)
            } else {
                let g = galley(app, l, value, bcb(), 22.0, 0.5, ink);
                let w = g.size().x / l.scale;
                app.galley(l.p(844.0, cy) - vec2(0.0, g.size().y / 2.0), g, ink);
                w + 4.0
            };
            if on {
                if (ctx.input(|i| i.time) * 2.0).fract() < 0.6 {
                    app.rect_filled(l.r(846.0 + shown, cy - 13.0, 3.0, 26.0), 0.0, ink);
                }
                if !help.is_empty() {
                    let job = egui::text::LayoutJob::simple(help.clone(), l.font(mono(), 10.0), label_c, l.s(130.0));
                    app.galley(l.p(1166.0, cy - 14.0), app.layout_job(job), label_c);
                }
                // campo real, invisible: recibe el teclado
                let resp = ui.scope(|ui| {
                    let v = &mut ui.style_mut().visuals;
                    v.text_cursor.stroke = Stroke::NONE;
                    v.selection.bg_fill = Color32::TRANSPARENT;
                    ui.put(fr, egui::TextEdit::singleline(*value).id(fid).frame(egui::Frame::NONE).text_color(Color32::TRANSPARENT).font(l.font(bcb(), 22.0)).password(*pw && !self.show_pw).desired_width(fr.width()))
                }).inner;
                if !resp.has_focus() {
                    resp.request_focus();
                }
            }
            // (el campo va antes que el ojo: lo que se registra después queda encima y se lleva el clic;
            // antes era al revés y el ojo no hacía nada)
            let field_click = ui.interact(fr, ui.id().with(("prim_f", i)), egui::Sense::click()).clicked();
            // ojo: ver la contraseña
            let eye_r = l.r(1116.0, cy - 16.0, 32.0, 30.0);
            let eye_click = *pw && {
                let er = ui.interact(eye_r, ui.id().with(("prim_ojo", i)), egui::Sense::click());
                eye(app, l, 1132.0, cy, self.show_pw, if er.hovered() { ink } else { ink.gamma_multiply(0.6) });
                er.on_hover_text(if self.show_pw { tx("Ocultar la contraseña", "Hide the password") } else { tx("Ver la contraseña", "Show the password") }).clicked()
            };
            if eye_click {
                self.show_pw = !self.show_pw;
                self.field = i;
            } else if field_click {
                self.field = i;
            }
            if create && i == 2 && !self.err.is_empty() {
                text(app, l, 1166.0, cy, Align2::LEFT_CENTER, &self.err, mono(), 10.0, 1.0, N);
            }
        }
        // botón
        let by = y + vals.len() as f32 * 48.0 + 8.0;
        let on = self.field == n - 1;
        if on {
            ctx.memory_mut(|m| m.surrender_focus(fid));
        }
        let g = galley(app, l, &btn, bcb(), 22.0, 0.0, if create { B } else { N });
        let br = l.r(834.0, by - 16.0, g.size().x / l.scale + 44.0, 32.0);
        let bq = skew_quad(br, -12.0).to_vec();
        app.add(Shape::convex_polygon(bq.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), if create { LINE } else { G3 }, Stroke::NONE));
        app.add(Shape::convex_polygon(bq.clone(), ink, Stroke::NONE));
        if on {
            app.add(Shape::closed_line(skew_quad(br.expand(l.s(7.0)), -12.0).to_vec(), l.stroke(3.0, ink)));
        }
        app.galley(br.center() - g.size() / 2.0, g, N);
        if ui.interact(br, ui.id().with("prim_btn"), egui::Sense::click()).clicked() {
            submit = true;
        }
        if let Some((m, err)) = &d.msg {
            text(app, l, x, by + 46.0, Align2::LEFT_CENTER, m, inter(), 15.0, 0.0, if *err { ink } else { label_c });
        }
        if !submit {
            return None;
        }
        // (las contraseñas, tal como se van a guardar: con sus espacios)
        let vals: Vec<String> = vals.iter().enumerate().map(|(i, v)| if create && i > 0 { v.2.to_string() } else { v.2.trim().to_string() }).collect();
        if create {
            if vals[0].is_empty() {
                self.field = 0;
                sfx::play("error");
                self.shake_at = Some(Instant::now());
                return None;
            }
            if vals[1].is_empty() || vals[1] != vals[2] {
                self.err = tx("LAS CONTRASEÑAS NO COINCIDEN", "THE PASSWORDS DON'T MATCH");
                self.field = 2;
                sfx::play("error");
                self.shake_at = Some(Instant::now());
                return None;
            }
            if vals[1].chars().count() < 4 {
                self.err = tx("MÍNIMO 4 CARACTERES", "AT LEAST 4 CHARACTERS");
                self.field = 1;
                sfx::play("error");
                self.shake_at = Some(Instant::now());
                return None;
            }
            self.err.clear();
            return Some(Action::Register);
        }
        if vals[0].is_empty() {
            self.field = 0;
            return None;
        }
        Some(if self.mode == 0 { Action::LinkRequest } else { Action::LinkCode })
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
    let band = [l.p(60.0, 472.0), l.p(1860.0, 315.0), l.p(1860.0, 615.0), l.p(60.0, 772.0)];
    geom::fill(&app, &band, B);
    let c = l.p(455.0, 515.0);
    app.circle_filled(c + l.v(10.0, 10.0), l.s(132.0), G3);
    app.circle_filled(c, l.s(132.0), N);
    app.circle_filled(c, l.s(120.0), B);
    app.circle_filled(c, l.s(110.0), N);
    let letter: String = user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    app.text(c, Align2::CENTER_CENTER, letter, l.font(inter(), 110.0), B);
    text(&app, &l, 645.0, 443.0, Align2::LEFT_CENTER, &tx("BRIDGE;GATE ESTÁ BLOQUEADO EN ESTE PC", "BRIDGE;GATE IS LOCKED ON THIS PC"), mono(), 13.0, 5.0, G4_PAPEL);
    text(&app, &l, 643.0, 488.0, Align2::LEFT_CENTER, &tx(&format!("CONTRASEÑA DE LA CUENTA «{}»", user.to_uppercase()), &format!("PASSWORD OF THE ACCOUNT «{}»", user.to_uppercase())), bcb(), 64.0, 0.0, N);
    let fr = l.r(645.0, 540.0, 555.0, 57.0);
    app.add(Shape::convex_polygon(skew_quad(fr, -10.0).to_vec(), N, Stroke::NONE));
    let id = egui::Id::new(("p5tf", "lock_pw"));
    let show_id = egui::Id::new("lock_pw_ver");
    let mut show = ctx.data(|d| d.get_temp::<bool>(show_id)).unwrap_or(false);
    let r = ui.scope(|ui| {
        let v = &mut ui.style_mut().visuals;
        v.text_cursor.stroke = Stroke::NONE;
        v.selection.bg_fill = Color32::TRANSPARENT;
        ui.put(fr, egui::TextEdit::singleline(pw).id(id).password(!show).frame(egui::Frame::NONE).font(l.font(mono(), 22.0)).text_color(Color32::TRANSPARENT).desired_width(fr.width()))
    }).inner;
    if !ctx.memory(|m| m.has_focus(id)) && !waiting {
        r.request_focus();
    }
    // ojo: ver la contraseña (a la derecha del campo)
    {
        let er = ui.interact(l.r(1150.0, 548.0, 40.0, 40.0), ui.id().with("lock_ojo"), egui::Sense::click());
        if er.clicked() {
            show = !show;
            ctx.data_mut(|d| d.insert_temp(show_id, show));
        }
        eye(&app, &l, 1168.0, 568.5, show, if er.hovered() { B } else { G4 });
    }

    let w = if show {
        let g = galley(&app, &l, pw, mono(), 22.0, 0.0, B);
        let w = g.size().x / l.scale;
        app.galley(l.p(662.0, 568.5) - vec2(0.0, g.size().y / 2.0), g, B);
        w + 4.0
    } else {
        diamonds(&app, &l, 662.0, 568.5, pw.chars().count(), B)
    };
    if (ctx.input(|i| i.time) * 2.0).fract() < 0.6 && !waiting {
        app.rect_filled(l.r(668.0 + w, 553.0, 3.0, 31.0), 0.0, B);
    }
    let enter = ctx.input(|i| i.key_pressed(Key::Enter));
    let lb = if waiting { tx("COMPROBANDO…", "CHECKING…") } else { tx("ENTRAR", "ENTER") };
    let g = galley(&app, &l, &lb, bcb(), 22.0, 0.0, B);
    let br = l.r(1218.0, 555.0, g.size().x / l.scale + 44.0, 30.0);
    let bq = skew_quad(br, -12.0).to_vec();
    app.add(Shape::convex_polygon(bq.iter().map(|v| *v + l.v(7.0, 7.0)).collect(), Color32::from_rgb(0x9A, 0x9A, 0xA0), Stroke::NONE));
    app.add(Shape::convex_polygon(bq, N, Stroke::NONE));
    app.galley(br.center() - g.size() / 2.0, g, B);
    let clicked = ui.interact(br, ui.id().with("lock_ok"), egui::Sense::click()).clicked();
    if let Some((m, err)) = msg {
        text(&app, &l, 645.0, 625.0, Align2::LEFT_CENTER, &m, inter(), 19.0, 0.0, if err { N } else { G4 });
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(200));
    (enter || clicked) && !pw.is_empty() && !waiting
}
