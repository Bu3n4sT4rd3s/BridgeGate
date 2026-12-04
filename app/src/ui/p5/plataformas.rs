//! Perfil › Plataformas (prototipo `zs_plataformas.html`): lista de cuentas y tiendas a la
//! izquierda, la ficha de la elegida en una hoja blanca; O = ocultar mis plataformas.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Connected,
    Syncing,
    Problem,
    Found,
    NotConnected,
    NotFound,
}

pub struct Plat {
    pub key: String,
    pub name: String,
    pub user: String,
    pub state: State,
    /// Línea de arriba de la ficha («comprobada con el inicio de sesión de Steam»).
    pub source: String,
    /// Cifras grandes (valor, etiqueta).
    pub big: Vec<(String, String)>,
    /// Filas (etiqueta, valor).
    pub rows: Vec<(String, String)>,
    pub note: String,
    /// Botones: (etiqueta, id de acción)
    pub buttons: Vec<(String, String)>,
}

pub struct Data {
    pub items: Vec<Plat>,
    pub hide: bool,
    pub notices: usize,
}

pub enum Action {
    Back,
    /// (plataforma, botón)
    Button(String, String),
    Hide(bool),
    /// RetroAchievements: usuario y clave
    RaLink(String, String),
}

pub struct Plataformas {
    enter: Anim,
    sel: usize,
    sel_at: Anim,
    ra: Option<(Anim, String, String)>,
    logo: Option<egui::TextureHandle>,
    /// Conectada o no cada plataforma el fotograma anterior; sello al cambiar (zs_plataformas «sl»).
    prev: std::collections::HashMap<String, bool>,
    sello: Option<(String, String, Anim)>,
    prev_hide: Option<bool>,
    quiet_until: Option<std::time::Instant>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Plataformas {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), sel: 0, sel_at: Anim::new(0.3), ra: None, logo, prev: Default::default(), sello: None, prev_hide: None, quiet_until: None }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let n = d.items.len();
        if self.sel >= n {
            self.sel = 0;
        }
        let free = input && self.ra.is_none() && !ctx.text_edit_focused();
        let mut pressed_btn: Option<usize> = None;
        if free {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp) + scroll_steps(&ctx, "p5_plat") as isize;
            if mv != 0 && n > 0 {
                let s = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
                if s != self.sel {
                    self.sel = s;
                    self.sel_at = Anim::new(0.3);
                    sfx::nav("mover");
                }
            }
            if k(Key::Enter) > 0 {
                pressed_btn = Some(0);
            }
            if k(Key::X) > 0 {
                pressed_btn = Some(1);
            }
            if k(Key::O) > 0 {
                act = Some(Action::Hide(!d.hide));
                sfx::play("interruptor");
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("perfil :: plataformas", "profile :: platforms"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        text(&app, &l, 124.0, 172.0, Align2::LEFT_CENTER, &tx("PLATAFORMAS", "PLATFORMS"), bc(), 72.0, 0.0, B);
        text(&app, &l, 124.0, 216.0, Align2::LEFT_CENTER, &tx("LAS CUENTAS QUE SUMAN A TU NIVEL · ↑ ↓ ELEGIR", "THE ACCOUNTS THAT ADD TO YOUR LEVEL · ↑ ↓ PICK"), mono(), 14.0, 5.0, G4);
        text(&app, &l, 1804.0, 174.0, Align2::RIGHT_CENTER, &tx("ESC · VOLVER AL PERFIL", "ESC · BACK TO PROFILE"), bcb(), 16.0, 0.0, G4);

        for (i, it) in d.items.iter().enumerate().take(9) {
            let on = i == self.sel;
            let y = 254.0 + i as f32 * 72.0;
            let x = if on { 144.0 } else { 120.0 } - 500.0 * (1.0 - t) * (1.0 + i as f32 * 0.1);
            let r = l.r(x, y, 806.0, 64.0);
            let q = skew_quad(r, -3.0).to_vec();
            app.add(Shape::convex_polygon(q, if on { B } else { Color32::from_rgb(0x15, 0x15, 0x18) }, Stroke::NONE));
            if on {
                let a = l.p(x + 820.0, y + 32.0);
                app.add(Shape::convex_polygon(vec![a + l.v(0.0, -12.0), a + l.v(16.0, 0.0), a + l.v(0.0, 12.0)], B, Stroke::NONE));
            }
            let fg = if on { N } else { B };
            // «logo»: placa con las iniciales
            let ir = l.r(x + 28.0, y + 10.0, 46.0, 46.0);
            app.rect_filled(ir, 0.0, if on { N } else { B });
            plat_logo(&ctx, &app, ir.shrink(l.s(4.0)), &it.name, on);
            text(&app, &l, x + 94.0, y + 25.0, Align2::LEFT_CENTER, &it.name.to_uppercase(), bc(), 28.0, 0.0, fg);
            text(&app, &l, x + 95.0, y + 48.0, Align2::LEFT_CENTER, if it.user.is_empty() { "—" } else { &it.user }, mono(), 12.0, 2.0, if on { G3 } else { G4 });
            let (lab, filled, dashed) = match it.state {
                State::Connected => (tx("CONECTADA", "CONNECTED"), true, false),
                State::Syncing => (tx("LEYENDO…", "READING…"), true, false),
                State::Problem => (tx("REVISAR", "CHECK"), false, false),
                State::Found => (tx("ENCONTRADA", "FOUND"), false, false),
                State::NotConnected => (tx("SIN CONECTAR", "NOT CONNECTED"), false, false),
                State::NotFound => (tx("NO ENCONTRADA", "NOT FOUND"), false, true),
            };
            let g = galley(&app, &l, &lab, bc(), 16.0, 0.0, N);
            let w = g.size().x / l.scale + 30.0;
            let tr = l.r(x + 780.0 - w, y + 20.0, w, 26.0);
            let tq = skew_quad(tr, -12.0).to_vec();
            let (bg, ink) = if on { (N, B) } else { (B, N) };
            if filled {
                app.add(Shape::convex_polygon(tq, bg, Stroke::NONE));
                let g = galley(&app, &l, &lab, bc(), 16.0, 0.0, ink);
                app.galley(tr.center() - g.size() / 2.0, g, ink);
            } else if dashed {
                let n = tq.len();
                for k in 0..n {
                    let (a, b) = (tq[k], tq[(k + 1) % n]);
                    let steps = ((b - a).length() / l.s(8.0)) as usize;
                    for s in (0..steps).step_by(2) {
                        app.line_segment([a + (b - a) * (s as f32 / steps as f32), a + (b - a) * ((s + 1) as f32 / steps as f32)], l.stroke(1.5, G4));
                    }
                }
                let g2 = galley(&app, &l, &lab, bc(), 16.0, 0.0, G4);
                app.galley(tr.center() - g2.size() / 2.0, g2, G4);
            } else {
                app.add(Shape::closed_line(tq, l.stroke(2.0, if on { N } else { B })));
                let g2 = galley(&app, &l, &lab, bc(), 16.0, 0.0, fg);
                app.galley(tr.center() - g2.size() / 2.0, g2, fg);
            }
            if ui.interact(r, ui.id().with(("plat", i)), egui::Sense::click()).clicked() && free {
                self.sel = i;
                self.sel_at = Anim::new(0.3);
                sfx::nav("mover");
            }
        }
        // privacidad
        // (al lado de VOLVER, no encima: antes se solapaban)
        text(&app, &l, 360.0, 958.0, Align2::LEFT_CENTER, &tx("// PRIVACIDAD", "// PRIVACY"), mono(), 13.0, 5.0, G4);
        if switch(ui, &app, &l, 360.0, 974.0, d.hide, "plat_hide") && free {
            act = Some(Action::Hide(!d.hide));
        }
        let g = text(&app, &l, 442.0, 989.0, Align2::LEFT_CENTER, &tx("OCULTAR MIS JUEGOS Y HORAS DE PLATAFORMAS", "HIDE MY PLATFORM GAMES AND HOURS"), bcb(), 19.0, 0.0, B);
        let _ = g;

        // (al cambiar Ocultar, el servidor reenvía las plataformas: no es una desconexión)
        if self.prev_hide.replace(d.hide).is_some_and(|h| h != d.hide) {
            self.prev.clear();
            self.quiet_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(4));
        }
        let quiet = self.quiet_until.is_some_and(|q| std::time::Instant::now() < q);
        for it in &d.items {
            let c = it.state == State::Connected;
            if quiet {
                self.prev.insert(it.name.clone(), c);
                continue;
            }
            if let Some(was) = self.prev.insert(it.name.clone(), c) {
                if was != c {
                    self.sello = Some((it.name.clone(), if c { tx("CONECTADA", "CONNECTED") } else { tx("DESCONECTADA", "DISCONNECTED") }, Anim::new(0.45)));
                    sfx::play("sello");
                }
            }
        }
        // ficha
        if let Some(it) = d.items.get(self.sel) {
            let a = self.sel_at.t();
            let sx = 1090.0 + 300.0 * (1.0 - t) + 20.0 * (1.0 - a);
            let sheet = [l.p(sx, 228.0), l.p(sx + 720.0, 242.0), l.p(sx + 706.0, 962.0), l.p(sx - 14.0, 948.0)];
            geom::fill(&app, &sheet.map(|v| v + l.v(-16.0, 16.0)), G3);
            geom::fill(&app, &sheet, B);
            text(&app, &l, sx + 40.0, 276.0, Align2::LEFT_CENTER, &it.source.to_uppercase(), mono(), 13.0, 4.0, G3);
            text(&app, &l, sx + 38.0, 318.0, Align2::LEFT_CENTER, &it.name.to_uppercase(), bc(), 66.0, 0.0, N);
            if !it.user.is_empty() {
                let g = text(&app, &l, sx + 40.0, 378.0, Align2::LEFT_CENTER, &it.user, bc(), 30.0, 0.0, N);
                if it.state == State::Connected {
                    text(&app, &l, l.inv(g.right_center()).x + 10.0, 384.0, Align2::LEFT_CENTER, &tx("CONECTADA", "CONNECTED"), mono(), 12.0, 3.0, G3);
                }
            }
            for (j, (v, lab)) in it.big.iter().take(3).enumerate() {
                let x = sx + 40.0 + j as f32 * 150.0;
                text(&app, &l, x, 450.0, Align2::LEFT_CENTER, v, bc(), 52.0, 0.0, N);
                text(&app, &l, x + 2.0, 482.0, Align2::LEFT_CENTER, &lab.to_uppercase(), mono(), 12.0, 3.0, G3);
            }
            let mut y = if it.big.is_empty() { 440.0 } else { 520.0 };
            let ymax = 820.0 - if it.note.is_empty() { 0.0 } else { 100.0 };
            for (lab, v) in &it.rows {
                if y >= ymax {
                    break;
                }
                app.line_segment([l.p(sx + 36.0, y), l.p(sx + 676.0, y + 4.0)], l.stroke(1.0, G5));
                text(&app, &l, sx + 38.0, y + 22.0, Align2::LEFT_CENTER, lab, mono(), 14.0, 0.0, G3);
                text(&app, &l, sx + 674.0, y + 30.0, Align2::RIGHT_CENTER, v, bcb(), 20.0, 0.0, N);
                y += 46.0;
            }
            if !it.note.is_empty() {
                let ny = y + 16.0;
                let box_ = [l.p(sx + 30.0, ny), l.p(sx + 680.0, ny + 10.0), l.p(sx + 672.0, ny + 84.0), l.p(sx + 24.0, ny + 74.0)];
                geom::fill(&app, &box_, N);
                let job = egui::text::LayoutJob::simple(it.note.clone(), l.font(mono(), 13.0), B, l.s(600.0));
                app.galley(l.p(sx + 50.0, ny + 18.0), app.layout_job(job), B);
            }
            let mut bx = sx + 30.0;
            for (j, (lab, _id)) in it.buttons.iter().enumerate() {
                let (r, w) = button_light(ui, &app, &l, bx, 880.0, lab, j == 0, 24.0, &format!("plat_b{j}"));
                if r.clicked() && free {
                    pressed_btn = Some(j);
                }
                bx += w + 18.0;
            }
            if let Some((name, lab, a)) = &self.sello {
                if *name == it.name {
                    stamp(&app, &l, l.p(sx + 560.0, 300.0), lab, a);
                    a.tick(&ctx);
                }
            }
            if let Some(j) = pressed_btn {
                if let Some((_, id)) = it.buttons.get(j) {
                    sfx::play("confirmar");
                    if id == "ra_link" {
                        self.ra = Some((Anim::new(0.25), String::new(), String::new()));
                    } else {
                        act = Some(Action::Button(it.key.clone(), id.clone()));
                    }
                }
            }
        }
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) && free {
            act = Some(Action::Back);
        }

        // diálogo de RetroAchievements
        if let Some((a, mut u, mut kk)) = self.ra.take() {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(560.0, 300.0, 800.0, 470.0);
            let mut keep = true;
            egui::Area::new(egui::Id::new("plat_ra")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, "RETROACHIEVEMENTS", bc(), 40.0, 0.0, N);
                text(&fg, &l, o.x + 40.0, o.y + 96.0, Align2::LEFT_CENTER, &tx("Tu usuario y la clave de la web (en la web: Ajustes › Keys).", "Your username and the web API key (on the site: Settings › Keys)."), inter(), 18.0, 0.0, G3);
                if a.start.elapsed().as_secs_f32() < 0.3 && !ctx.text_edit_focused() && !fresh {
                    focus_field(&ctx, "ra_u");
                }
                text_field(ui, &l, o.x + 40.0, o.y + 140.0, 720.0, &tx("USUARIO", "USERNAME"), &mut u, "", "ra_u");
                text_field(ui, &l, o.x + 40.0, o.y + 220.0, 720.0, &tx("CLAVE", "KEY"), &mut kk, "", "ra_k");
                let (rb, w) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 380.0, &tx("CONECTAR", "CONNECT"), true, 24.0, "ra_ok");
                let (rc, _) = button_light(ui, &fg, &l, o.x + 60.0 + w, o.y + 380.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 24.0, "ra_no");
                let enter = !fresh && ctx.input(|i| i.key_pressed(Key::Enter));
                if (rb.clicked() || enter) && !u.trim().is_empty() && !kk.trim().is_empty() {
                    act = Some(Action::RaLink(u.trim().to_string(), kk.trim().to_string()));
                    keep = false;
                }
                if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape))) {
                    keep = false;
                }
            });
            if keep {
                self.ra = Some((a, u, kk));
            }
        }
        if !self.enter.done() || !self.sel_at.done() {
            ctx.request_repaint();
        }
        if input { act } else { None }
    }
}
