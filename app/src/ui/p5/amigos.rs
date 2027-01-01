//! P-40 · Amigos (prototipo `o_amigos.html`): pestañas (en línea, todos, solicitudes, grupos,
//! bloqueados), lista de placas a la izquierda y la ficha del elegido a la derecha.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Device {
    pub id: String,
    pub label: String,
    pub online: bool,
    pub wake: bool,
    pub status: String,
}

pub enum Kind {
    /// `together` = (segundos jugando juntos en mis partidas, cuántas); `invite` = su invitación pendiente.
    Friend { online: bool, game: String, devices: Vec<Device>, together: (u64, usize), invite: Option<String> },
    Invite { token: String, game: String, pc: String },
    Request,
    Sent,
    Group { members: Vec<String> },
    Blocked,
}

pub struct Entry {
    pub name: String,
    pub sub: String,
    pub badge: String,
    pub kind: Kind,
}

pub struct Data<'a> {
    /// Una lista por pestaña (en línea, todos, solicitudes, grupos, bloqueados).
    pub tabs: [Vec<Entry>; 5],
    pub friends: Vec<String>,
    pub me: String,
    pub notices: usize,
    pub msg: Option<(String, bool)>,
    pub add_name: &'a mut String,
    pub group_name: &'a mut String,
    /// Fotos y fondos de perfil (por nombre en minúsculas).
    pub avatars: std::collections::HashMap<String, egui::TextureHandle>,
    pub banners: std::collections::HashMap<String, egui::TextureHandle>,
    /// Nombre que cada uno se ha puesto en su perfil (por id en minúsculas).
    pub names: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Profile(String),
    Exceptions(String),
    Remove(String),
    Block(String),
    Unblock(String),
    Accept(String),
    Reject(String),
    Cancel(String),
    Join(String),
    Ignore(String),
    Wake(String),
    Add,
    SetGroup(String, Vec<String>),
}

enum Dlg {
    Add,
    More(usize),
    Pick { group: String, members: Vec<String>, new: bool },
    NewGroup,
}

pub struct Amigos {
    enter: Anim,
    pub tab: usize,
    sel: usize,
    sel_at: Anim,
    dlg: Option<(Anim, Dlg)>,
    confirm: Option<String>,
    logo: Option<egui::TextureHandle>,
    /// Cuándo se copió «TU CÓDIGO» (para enseñar «COPIADO»).
    copied: Option<std::time::Instant>,
    /// Último aviso de error del servidor (p. ej. «no existe ningún usuario…»): cuándo salió.
    err: Option<(String, std::time::Instant)>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn stripes(p: &Painter, l: &Lienzo, r: Rect, col: Color32, gap: f32) {
    let clip = p.with_clip_rect(r.intersect(p.clip_rect()));
    let mut x = r.left() - r.height();
    while x < r.right() {
        clip.add(Shape::convex_polygon(vec![pos2(x, r.bottom()), pos2(x + l.s(gap * 0.5), r.bottom()), pos2(x + l.s(gap * 0.5) + r.height(), r.top()), pos2(x + r.height(), r.top())], col, Stroke::NONE));
        x += l.s(gap);
    }
}

impl Amigos {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), tab: 1, sel: 0, sel_at: Anim::new(0.3), dlg: None, confirm: None, logo, copied: None, err: None }
    }

    /// Fondo (zz3 ?p=3): banda oscura y rayada abajo a la izquierda, puntos arriba a la derecha que
    /// se desvanecen, dos rayos, una estrella que gira despacio y el nombre elegido gigante en contorno.
    fn background(&self, ctx: &egui::Context, p: &Painter, l: &Lienzo, name: &str) {
        let tt = ctx.input(|i| i.time) as f32;
        let rot = |cx: f32, cy: f32, w: f32, h: f32, deg: f32| -> Vec<Pos2> {
            let r = egui::emath::Rot2::from_angle(deg.to_radians());
            [(-w / 2.0, -h / 2.0), (w / 2.0, -h / 2.0), (w / 2.0, h / 2.0), (-w / 2.0, h / 2.0)].iter().map(|(x, y)| l.p(cx, cy) + r * l.v(*x, *y)).collect()
        };
        // banda oscura y la rayada (girada −12°)
        geom::fill(p, &rot(450.0, 700.0, 1300.0, 520.0, -12.0), Color32::from_rgb(0x14, 0x14, 0x16));
        let band = rot(450.0, 830.0, 1300.0, 420.0, -12.0);
        super::perfil::stripes_poly(p, l, &band, Color32::from_white_alpha(7), 28.0);
        // puntos arriba a la derecha (más fuertes en la esquina)
        let mut y: f32 = 54.0;
        while y < 520.0 {
            let mut x: f32 = 1020.0;
            while x < 1900.0 {
                let f = (((x - 1020.0) / 880.0 + (520.0 - y) / 470.0) / 2.0).clamp(0.0, 1.0);
                let f = ((f - 0.3) / 0.7).clamp(0.0, 1.0);
                if f > 0.02 {
                    p.circle_filled(l.p(x, y), l.s(2.0), Color32::from_white_alpha((20.0 * f) as u8));
                }
                x += 18.0;
            }
            y += 18.0;
        }
        // rayos
        geom::fill(p, &rot(643.0, 550.0, 6.0, 1500.0, 18.0), Color32::from_white_alpha(20));
        geom::fill(p, &rot(701.0, 550.0, 2.0, 1500.0, 18.0), Color32::from_white_alpha(30));
        // estrella que gira (40 s por vuelta)
        let c = l.p(620.0, 210.0);
        let a0 = tt / 40.0 * std::f32::consts::TAU;
        let star: Vec<Pos2> = (0..10).map(|i| {
            let a = a0 + (i as f32 * 36.0 - 90.0).to_radians();
            let r = if i % 2 == 0 { 96.0 } else { 38.0 };
            c + egui::vec2(a.cos(), a.sin()) * l.s(r)
        }).collect();
        geom::fill(p, &star, Color32::from_white_alpha(18));
        // nombre gigante en contorno, girado −8° y a la deriva (26 s ida y vuelta)
        if !name.is_empty() {
            let ph = (tt % 52.0) / 26.0;
            let drift = 160.0 * if ph < 1.0 { ph } else { 2.0 - ph };
            let k = 4.0;
            let g = galley(p, l, &name.to_uppercase(), bc(), 108.0, 0.0, B);
            let size = g.size() * k / l.scale;
            let cc = l.p(1980.0 - size.x / 2.0 - drift, 180.0 + size.y * 0.4);
            let o = l.s(3.0);
            for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                text_rot_scaled(p, cc + egui::vec2(dx * o, dy * o), g.clone(), -8.0, Color32::from_white_alpha(16), k);
            }
            text_rot_scaled(p, cc, g, -8.0, Color32::from_rgb(0x15, 0x15, 0x18), k);
        }
        if !reduce_motion() && ctx.input(|i| i.focused) {
            ctx.request_repaint();
        }
    }

    fn open(&mut self, d: Dlg) {
        self.dlg = Some((Anim::new(0.25), d));
        sfx::play("abrir");
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, mut d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let list = &d.tabs[self.tab];
        let n = list.len();
        if n > 0 && self.sel >= n {
            self.sel = n - 1;
        }
        let dialog = self.dlg.is_some();
        if input && !dialog && !ctx.text_edit_focused() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
            let st = scroll_steps(&ctx, "p5_amigos");
            let mv = k(Key::ArrowDown) as isize + (st > 0) as isize - k(Key::ArrowUp) as isize - (st < 0) as isize;
            if mv != 0 && n > 0 {
                let s = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
                if s != self.sel {
                    self.sel = s;
                    self.sel_at = Anim::new(0.3);
                    self.confirm = None;
                    sfx::nav("mover");
                }
            }
            if k(Key::Q) > 0 {
                self.tab = (self.tab + 4) % 5;
                self.sel = 0;
                trans::tab(&ctx);
            }
            if k(Key::E) > 0 || k(Key::Tab) > 0 {
                self.tab = (self.tab + 1) % 5;
                self.sel = 0;
                trans::tab(&ctx);
            }
            if k(Key::N) > 0 {
                self.open(if self.tab == 3 { Dlg::NewGroup } else { Dlg::Add });
            }
            if let Some(e) = list.get(self.sel) {
                if k(Key::Enter) > 0 {
                    act = self.primary(e);
                }
                if k(Key::M) > 0 && matches!(e.kind, Kind::Friend { .. }) {
                    self.open(Dlg::More(self.sel));
                }
                if k(Key::P) > 0 && matches!(e.kind, Kind::Friend { .. }) {
                    act = Some(Action::Profile(e.name.clone()));
                }
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        // mitad derecha algo más clara, en diagonal
        geom::fill(&app, &[l.p(970.0, 50.0), l.p(1900.0, 50.0), l.p(1900.0, 1040.0), l.p(884.0, 1040.0)], Color32::from_rgb(0x15, 0x15, 0x18));
        // (sin el nombre gigante del seleccionado detrás: lo pidió el usuario)
        self.background(&ctx, &app, &l, "");
        let online = d.tabs[0].len();
        let status = match list.get(self.sel) {
            Some(e) => tx(&format!("AMIGOS :: {online} en línea · {} seleccionado", e.name.to_lowercase()), &format!("FRIENDS :: {online} online · {} selected", e.name.to_lowercase())),
            None => tx(&format!("AMIGOS :: {online} en línea"), &format!("FRIENDS :: {online} online")),
        };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        cut_title(&app, &l, 132.0, 232.0, &tx("AMIGOS", "FRIENDS"), 66.0, 77);
        // pestañas con contador
        let names = [tx("EN LÍNEA", "ONLINE"), tx("TODOS", "ALL"), tx("SOLICITUDES", "REQUESTS"), tx("GRUPOS", "GROUPS"), tx("BLOQUEADOS", "BLOCKED")];
        let mut x = 130.0;
        for (i, nm) in names.iter().enumerate() {
            let on = i == self.tab;
            let g = galley(&app, &l, nm, bc(), 19.0, 0.0, if on { N } else { G5 });
            let gc = galley(&app, &l, &d.tabs[i].len().to_string(), mono(), 12.0, 0.0, if on { G3 } else { G4 });
            let w = g.size().x / l.scale + gc.size().x / l.scale + 34.0;
            let r = l.r(x, 316.0, w, 32.0);
            let q = skew_quad(r, -12.0).to_vec();
            let tresp = ui.interact(r, ui.id().with(("am_tab", i)), egui::Sense::click());
            hover_own(&tresp);
            if on {
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), Color32::from_rgb(0x5A, 0x5A, 0x60), Stroke::NONE));
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else if tresp.hovered() {
                app.add(Shape::convex_polygon(q, Color32::from_rgb(0x22, 0x22, 0x26), l.stroke(2.0, B)));
            } else {
                app.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, G3)));
            }
            app.galley(pos2(r.left() + l.s(14.0), r.center().y - g.size().y / 2.0), g.clone(), N);
            app.galley(pos2(r.left() + l.s(18.0) + g.size().x, r.center().y - gc.size().y / 2.0 + l.s(2.0)), gc, N);
            if tresp.clicked() {
                self.tab = i;
                self.sel = 0;
                trans::tab(&ctx);
            }
            x += w + 10.0;
        }
        text(&app, &l, x + 10.0, 332.0, Align2::LEFT_CENTER, "Q · E", mono(), 13.0, 2.0, G4);

        // lista: la elegida grande con rayas, las siguientes más pequeñas y apagadas
        let list = &d.tabs[self.tab];
        if list.is_empty() {
            let msg = match self.tab {
                0 => tx("Nadie en línea ahora mismo.", "Nobody online right now."),
                2 => tx("Sin solicitudes ni invitaciones.", "No requests or invites."),
                3 => tx("Sin grupos. Pulsa N para crear uno.", "No groups. Press N to create one."),
                4 => tx("No has bloqueado a nadie.", "You haven't blocked anyone."),
                _ => tx("Aún no tienes amigos. Pulsa N para añadir uno.", "No friends yet. Press N to add one."),
            };
            text(&app, &l, 170.0, 600.0, Align2::LEFT_CENTER, &msg, inter(), 24.0, 0.0, G4);
        }
        let st = self.sel_at.tick(&ctx);
        for (k, e) in list.iter().enumerate().skip(self.sel.saturating_sub(1)).take(5) {
            let rel = k as isize - self.sel as isize;
            let (x0, y0, w, h, fade) = match rel {
                -1 => (190.0, 440.0, 600.0, 90.0, 0.35),
                0 => (170.0, 560.0, 676.0, 126.0, 1.0),
                r => (152.0 + 0.0 * r as f32, 560.0 + 140.0 + (r - 1) as f32 * 110.0, 620.0 - (r - 1) as f32 * 14.0, 104.0, (0.75 - (r - 1) as f32 * 0.2).max(0.15)),
            };
            let x0 = x0 - 300.0 * (1.0 - t) - if rel == 0 { 30.0 * (1.0 - st) } else { 0.0 };
            let r = l.r(x0, y0, w, h);
            let q = skew_quad(r, -2.0).to_vec();
            let fg = B.gamma_multiply(fade);
            let banner = d.banners.get(&e.name.to_lowercase()).filter(|_| !matches!(e.kind, Kind::Group { .. }));
            let resp = ui.interact(r, ui.id().with(("am_fila", k)), egui::Sense::click());
            hover_own(&resp);
            if rel == 0 {
                // (mando: ↑↓ la lista; → a los botones de la ficha)
                if !dialog {
                    own_list(OwnList { vertical: true, horizontal: false, anchor: r, first: k == 0, last: k + 1 == n });
                }
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(12.0, 12.0)).collect(), Color32::from_rgb(0x2E, 0x2E, 0x33), Stroke::NONE));
                app.add(Shape::convex_polygon(q.clone(), N, Stroke::NONE));
                match banner {
                    // (su banner de fondo, oscurecido para que se lea el nombre)
                    Some(bt) => super::ranking::tex_quad(&app, &q, bt, Color32::from_gray(105)),
                    None => stripes(&app, &l, l.r(x0 + w * 0.45, y0, w * 0.55, h), Color32::from_rgb(0x22, 0x22, 0x26), 40.0),
                }
                app.add(Shape::closed_line(q, l.stroke(4.0, B)));
                // flecha de selección
                let a = l.p(80.0, y0 + h / 2.0);
                app.add(Shape::convex_polygon(vec![a + l.v(0.0, -20.0), a + l.v(26.0, 0.0), a + l.v(0.0, 20.0)], B, Stroke::NONE));
            } else {
                app.add(Shape::convex_polygon(q.clone(), Color32::from_rgb(0x13, 0x13, 0x16), Stroke::NONE));
                if let Some(bt) = banner {
                    super::ranking::tex_quad(&app, &q, bt, Color32::from_gray((70.0 * fade.max(0.4)) as u8));
                }
                app.add(Shape::closed_line(q, if resp.hovered() { l.stroke(3.0, B) } else { l.stroke(2.0, Color32::from_rgb(0x2A, 0x2A, 0x2E)) }));
            }
            let av = if rel == 0 { 42.0 } else { 36.0 };
            let c = l.p(x0 + 30.0 + av, y0 + h / 2.0);
            let (circle_bg, letter) = match e.kind {
                Kind::Group { .. } => (G3, "#".to_string()),
                _ => (B.gamma_multiply(fade.max(0.5)), e.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()),
            };
            match d.avatars.get(&e.name.to_lowercase()).filter(|_| !matches!(e.kind, Kind::Group { .. })) {
                Some(tex) => super::salon::avatar(&app, &l, c, av * 2.0, &e.name, Some(tex), circle_bg, N, av),
                None => {
                    app.circle_filled(c, l.s(av), circle_bg);
                    text(&app, &l, x0 + 30.0 + av, y0 + h / 2.0 + 2.0, Align2::CENTER_CENTER, &letter, inter(), av * 0.95, 0.0, N);
                }
            }
            let tx0 = x0 + 50.0 + av * 2.0;
            let shown = d.names.get(&e.name.to_lowercase()).filter(|_| !matches!(e.kind, Kind::Group { .. })).unwrap_or(&e.name);
            let gname = galley(&app, &l, &shown.to_uppercase(), inter(), if rel == 0 { 40.0 } else { 32.0 }, -1.0, fg);
            for kk in 0..=3 {
                app.galley(l.p(tx0 + 0.5 * kk as f32, y0 + h / 2.0 - (if rel == 0 { 42.0 } else { 34.0 })), gname.clone(), fg);
            }
            let dot = matches!(e.kind, Kind::Friend { online: true, .. });
            if dot {
                app.circle_filled(l.p(tx0 + 6.0, y0 + h / 2.0 + 20.0), l.s(5.0), fg);
            }
            text(&app, &l, tx0 + if dot { 22.0 } else { 0.0 }, y0 + h / 2.0 + 20.0, Align2::LEFT_CENTER, &e.sub.to_uppercase(), mono(), 14.0, 3.0, if rel == 0 { G5 } else { G4.gamma_multiply(fade) });
            if !e.badge.is_empty() && rel == 0 {
                tag(&app, &l, x0 + w - 150.0, y0 + 10.0, &e.badge, bc(), 20.0, 4.0, true, 3.0);
            }
            if resp.clicked() && !dialog {
                if rel == 0 {
                    act = self.primary(e);
                } else {
                    self.sel = k;
                    self.sel_at = Anim::new(0.3);
                    self.confirm = None;
                    sfx::nav("mover");
                }
            }
        }
        if n > 0 {
            text(&app, &l, 314.0, 986.0, Align2::LEFT_CENTER, &format!("// {} / {} · ↑ ↓", self.sel + 1, n), mono(), 14.0, 3.0, G4);
        }
        if back_button(ui, &app, &l, 108.0, 972.0, &tx("[<] VOLVER", "[<] BACK")) {
            act = Some(Action::Back);
        }

        // ---- arriba a la derecha: tu nombre y añadir
        let (ra, _) = button_light_dark(ui, &app, &l, 1636.0, 140.0, &tx("+ AÑADIR AMIGO [N]", "+ ADD FRIEND [N]"), "am_add");
        if ra {
            self.open(Dlg::Add);
        }
        // «TU CÓDIGO»: tu usuario (es lo que se pega al añadir un amigo) + COPIAR [C]
        let copied = self.copied.is_some_and(|t| t.elapsed().as_secs_f32() < 1.6);
        let lab = if copied { tx("COPIADO ✓", "COPIED ✓") } else { tx("COPIAR [C]", "COPY [C]") };
        let gl = galley(&app, &l, &lab, bc(), 18.0, 0.0, N);
        let cw = gl.size().x / l.scale + 24.0;
        let cr = l.r(1636.0 - 14.0 - cw, 142.0, cw, 30.0);
        let code = format!("{} · {}", tx("TU CÓDIGO", "YOUR CODE"), d.me);
        let gc = galley(&app, &l, &code, mono(), 15.0, 2.0, G5);
        let tx0 = l.inv(cr.left_top()).x - 18.0 - gc.size().x / l.scale;
        let tr = text(&app, &l, tx0, 157.0, Align2::LEFT_CENTER, &code, mono(), 15.0, 2.0, G5);
        app.add(Shape::closed_line(skew_quad(tr.expand2(l.v(14.0, 8.0)), -12.0).to_vec(), l.stroke(2.0, G3)));
        let cq = skew_quad(cr, -12.0).to_vec();
        let rc = ui.interact(cr, ui.id().with("am_copy"), egui::Sense::click());
        hover_own(&rc);
        let filled = copied || rc.hovered();
        app.add(Shape::convex_polygon(cq, if filled { B } else { Color32::TRANSPARENT }, l.stroke(2.0, B)));
        let gl = galley(&app, &l, &lab, bc(), 18.0, 0.0, if filled { N } else { B });
        app.galley(cr.center() - gl.size() / 2.0, gl, B);
        if rc.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let key_c = self.dlg.is_none() && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(egui::Key::C) && !i.modifiers.ctrl);
        if (rc.clicked() || key_c) && !d.me.is_empty() {
            ctx.copy_text(d.me.clone());
            self.copied = Some(std::time::Instant::now());
            sfx::play("confirmar");
        }
        if copied {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        match &d.msg {
            // (los errores —usuario que no existe, ya sois amigos…—: un aviso grande, con sonido)
            Some((m, true)) => {
                if self.err.as_ref().is_none_or(|(x, _)| x != m) {
                    self.err = Some((m.clone(), std::time::Instant::now()));
                    sfx::play("error");
                }
            }
            Some((m, false)) => {
                // (hasta la caja de «TU CÓDIGO», en dos líneas como mucho: antes se montaba encima)
                let max_w = l.inv(tr.left_top()).x - 14.0 - 24.0 - 990.0;
                let g = galley_wrap(&app, &l, m, inter(), 16.0, 0.0, G5, max_w, 2);
                app.galley(Align2::LEFT_CENTER.anchor_size(l.p(990.0, 156.0), g.size()).min, g, G5);
            }
            None => {}
        }
        if let Some((m, at)) = &self.err {
            let e = at.elapsed().as_secs_f32();
            if e > 5.0 {
                self.err = None;
            } else {
                let a = ease((e / 0.25).min(1.0)) * ((5.0 - e) / 0.4).min(1.0);
                // (los largos, en dos líneas dentro del aviso: antes se salían de la pantalla)
                let g = galley_wrap(&app, &l, &m.to_uppercase(), bc(), 30.0, 0.5, N, 1500.0, 2);
                let w = g.size().x / l.scale + 80.0;
                let hh = (g.size().y / l.scale + 32.0).max(72.0);
                let (x, y) = (960.0 - w / 2.0, 120.0 - 30.0 * (1.0 - a));
                let q = skew_quad(l.r(x, y, w, hh), -6.0).to_vec();
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(8.0, 8.0)).collect(), Color32::from_black_alpha((200.0 * a) as u8), Stroke::NONE));
                app.add(Shape::convex_polygon(q.clone(), B.gamma_multiply(a), Stroke::NONE));
                app.add(Shape::closed_line(q, l.stroke(3.0, N.gamma_multiply(a))));
                app.galley(l.p(x + 40.0, y + hh / 2.0) - egui::vec2(0.0, g.size().y / 2.0), g, N.gamma_multiply(a));
                ctx.request_repaint();
            }
        }

        // ---- ficha del elegido
        if let Some(e) = d.tabs[self.tab].get(self.sel) {
            let key = e.name.to_lowercase();
            let group = matches!(e.kind, Kind::Group { .. });
            let (av, bn) = if group { (None, None) } else { (d.avatars.get(&key), d.banners.get(&key)) };
            let shown = if group { None } else { d.names.get(&key).cloned() };
            if let Some(a) = self.detail(ui, &app, &l, e, t, av, bn, shown) {
                act = Some(a);
            }
        }
        keys_help(&app, &l, &[("Q E", &tx("pestaña", "tab")), ("↑↓", &tx("elegir", "pick")), ("ENTER", &tx("acción", "action")), ("M", &tx("más", "more")), ("ESC", &tx("volver", "back"))]);

        if let Some(a) = self.dialogs(ui, &l, screen, &mut d) {
            act = Some(a);
        }
        if !self.enter.done() || !self.sel_at.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        act
    }

    fn primary(&mut self, e: &Entry) -> Option<Action> {
        match &e.kind {
            Kind::Friend { .. } => Some(Action::Profile(e.name.clone())),
            Kind::Invite { token, .. } => Some(Action::Join(token.clone())),
            Kind::Request => Some(Action::Accept(e.name.clone())),
            Kind::Sent => Some(Action::Cancel(e.name.clone())),
            Kind::Group { members } => {
                self.open(Dlg::Pick { group: e.name.clone(), members: members.clone(), new: false });
                None
            }
            Kind::Blocked => Some(Action::Unblock(e.name.clone())),
        }
    }

    /// Ficha de la derecha.
    #[allow(clippy::too_many_arguments)]
    fn detail(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, e: &Entry, t: f32, avatar: Option<&egui::TextureHandle>, banner_tex: Option<&egui::TextureHandle>, shown: Option<String>) -> Option<Action> {
        let mut act = None;
        let x = 1004.0 + 300.0 * (1.0 - t);
        // cartel con rayas
        let banner = [l.p(x - 44.0, 188.0), l.p(x + 796.0, 172.0), l.p(x + 802.0, 408.0), l.p(x - 34.0, 436.0)];
        geom::fill(p, &banner.map(|v| v + l.v(14.0, 14.0)), Color32::from_rgb(0x2E, 0x2E, 0x33));
        geom::fill(p, &banner, Color32::from_rgb(0x1C, 0x1C, 0x20));
        match banner_tex {
            Some(bt) => super::ranking::tex_quad(p, &banner, bt, Color32::WHITE),
            None => stripes(&p.with_clip_rect(egui::Rect::from_points(&banner)), l, egui::Rect::from_points(&banner), Color32::from_rgb(0x2C, 0x2C, 0x31), 60.0),
        }
        p.add(Shape::closed_line(banner.to_vec(), l.stroke(4.0, B)));
        // avatar y nombre
        let c = l.p(x + 92.0, 436.0);
        p.circle_filled(c + l.v(8.0, 8.0), l.s(92.0), Color32::from_rgb(0x2E, 0x2E, 0x33));
        p.circle(c, l.s(88.0), B, l.stroke(8.0, Color32::from_rgb(0x15, 0x15, 0x18)));
        let letter = match e.kind {
            Kind::Group { .. } => "#".to_string(),
            _ => e.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default(),
        };
        match avatar {
            Some(tex) => super::salon::avatar(p, l, c, 168.0, &e.name, Some(tex), Color32::from_rgb(0x15, 0x15, 0x18), N, 86.0),
            None => {
                text(p, l, x + 92.0, 440.0, Align2::CENTER_CENTER, &letter, inter(), 86.0, 0.0, N);
            }
        }
        let gn = galley(p, l, &shown.as_deref().unwrap_or(&e.name).to_uppercase(), inter(), 78.0, -3.0, B);
        // (si se ha puesto otro nombre, su id debajo)
        if shown.as_deref().is_some_and(|n| !n.eq_ignore_ascii_case(&e.name)) {
            text(p, l, x + 206.0, 530.0, Align2::LEFT_CENTER, &format!("@{}", e.name), mono(), 16.0, 2.0, G4);
        }
        let clip = p.with_clip_rect(l.r(x + 196.0, 430.0, 620.0, 100.0).intersect(p.clip_rect()));
        for k in 0..=5 {
            clip.galley(l.p(x + 204.0 + 0.6 * k as f32, 436.0), gn.clone(), B);
        }
        let mut y = 586.0;
        match &e.kind {
            Kind::Friend { online, game, devices, together, invite } => {
                p.circle_filled(l.p(x + 8.0, y), l.s(7.0), if *online { B } else { G3 });
                text(p, l, x + 26.0, y, Align2::LEFT_CENTER, &e.sub.to_uppercase(), inter(), 22.0, 0.0, G5);
                y += 50.0;
                if !game.is_empty() {
                    text(p, l, x + 150.0, y, Align2::LEFT_CENTER, &tx("JUGANDO AHORA", "PLAYING NOW"), mono(), 14.0, 4.0, G4);
                    let gg = galley(p, l, &game.to_uppercase(), inter(), 46.0, -2.0, B);
                    for k in 0..=4 {
                        p.galley(l.p(x + 150.0 + 0.5 * k as f32, y + 14.0), gg.clone(), B);
                    }
                    cover(p, l, pos2(x + 64.0, y + 70.0), 120.0, 160.0, -4.0, 5.0, false, None, game, 1.0);
                    y += 160.0;
                }
                // cifras juntos (o_amigos): de mis partidas guardadas
                if together.1 > 0 {
                    // (con juego, a la derecha de su carátula; si no, en su propia franja)
                    let (sx0, sy0) = if game.is_empty() { (x, y) } else { (x + 150.0, y - 90.0) };
                    for (i, (v, k)) in [(format!("{} H", (together.0 + 1800) / 3600), tx("HORAS JUNTOS", "HOURS TOGETHER")), (together.1.to_string(), tx("PARTIDAS", "SESSIONS"))].iter().enumerate() {
                        let cx = sx0 + i as f32 * 200.0;
                        text(p, l, cx, sy0 + 6.0, Align2::LEFT_CENTER, k, mono(), 12.0, 3.0, G4);
                        heavy(p, l, cx, sy0 + 40.0, Align2::LEFT_CENTER, v, 40.0, B);
                    }
                    if game.is_empty() {
                        y += 80.0;
                    }
                }
                // sus PCs
                text(p, l, x, y + 10.0, Align2::LEFT_CENTER, &tx("SUS PCS", "THEIR PCS"), mono(), 14.0, 4.0, G4);
                y += 30.0;
                for dv in devices.iter().take(4) {
                    let st = if !dv.online { tx("APAGADO", "OFF") } else if !game.is_empty() && dv.status.to_lowercase().contains(&game.to_lowercase()) { tx("EN PARTIDA", "IN A SESSION") } else { dv.status.clone() };
                    text(p, l, x, y + 14.0, Align2::LEFT_CENTER, &format!("{}  ·  {}", dv.label.to_uppercase(), st.to_uppercase()), mono(), 15.0, 2.0, if dv.online { B } else { G4 });
                    // (encenderlo: desde Conectar)
                    y += 34.0;
                }
                let by = 920.0;
                let mut bx = x;
                if let Some(tok) = invite {
                    let (rj, wj) = button(ui, p, l, bx, by, &tx("UNIRSE A SU SALA", "JOIN THEIR ROOM"), true, 24.0, "am_unir_sala");
                    if rj.clicked() {
                        act = Some(Action::Join(tok.clone()));
                    }
                    bx += wj + 24.0;
                }
                let (r1, w1) = button(ui, p, l, bx, by, &tx("VER SU PERFIL [ENTER]", "SEE PROFILE [ENTER]"), invite.is_none(), 24.0, "am_perfil");
                let w1 = w1 + (bx - x);
                if r1.clicked() {
                    act = Some(Action::Profile(e.name.clone()));
                }
                let (r2, w2) = button(ui, p, l, x + w1 + 24.0, by, &tx("PERMISOS", "PERMISSIONS"), false, 24.0, "am_perm");
                if r2.clicked() {
                    act = Some(Action::Exceptions(e.name.clone()));
                }
                let (r3, _) = button(ui, p, l, x + w1 + w2 + 48.0, by, &tx("MÁS [M]", "MORE [M]"), false, 24.0, "am_mas");
                if r3.clicked() {
                    self.open(Dlg::More(self.sel));
                }
            }
            Kind::Invite { token, game, pc } => {
                let g = if game.is_empty() { String::new() } else { tx(&format!(" a «{game}»"), &format!(" «{game}»")) };
                text(p, l, x, y, Align2::LEFT_CENTER, &tx(&format!("Te invita a jugar{g} en «{pc}»."), &format!("Invites you to play{g} on «{pc}».")), inter(), 24.0, 0.0, G5);
                let (r1, w1) = button(ui, p, l, x, 700.0, &tx("UNIRME [ENTER]", "JOIN [ENTER]"), true, 26.0, "am_unir");
                let (r2, _) = button(ui, p, l, x + w1 + 24.0, 700.0, &tx("IGNORAR", "IGNORE"), false, 26.0, "am_ign");
                if r1.clicked() {
                    act = Some(Action::Join(token.clone()));
                }
                if r2.clicked() {
                    act = Some(Action::Ignore(token.clone()));
                }
            }
            Kind::Request => {
                text(p, l, x, y, Align2::LEFT_CENTER, &tx("Quiere ser tu amigo.", "Wants to be your friend."), inter(), 24.0, 0.0, G5);
                let (r1, w1) = button(ui, p, l, x, 700.0, &tx("ACEPTAR [ENTER]", "ACCEPT [ENTER]"), true, 26.0, "am_acep");
                let (r2, w2) = button(ui, p, l, x + w1 + 24.0, 700.0, &tx("RECHAZAR", "REJECT"), false, 26.0, "am_rech");
                let (r3, _) = button(ui, p, l, x + w1 + w2 + 48.0, 700.0, &tx("BLOQUEAR", "BLOCK"), false, 26.0, "am_bloq");
                if r1.clicked() {
                    act = Some(Action::Accept(e.name.clone()));
                }
                if r2.clicked() {
                    act = Some(Action::Reject(e.name.clone()));
                }
                if r3.clicked() {
                    act = Some(Action::Block(e.name.clone()));
                }
            }
            Kind::Sent => {
                text(p, l, x, y, Align2::LEFT_CENTER, &tx("Petición enviada. Esperando a que acepte.", "Request sent. Waiting for them to accept."), inter(), 24.0, 0.0, G5);
                let (r1, _) = button(ui, p, l, x, 700.0, &tx("CANCELAR PETICIÓN [ENTER]", "CANCEL REQUEST [ENTER]"), false, 26.0, "am_canc");
                if r1.clicked() {
                    act = Some(Action::Cancel(e.name.clone()));
                }
            }
            Kind::Group { members } => {
                text(p, l, x, y, Align2::LEFT_CENTER, &tx(&format!("{} en el grupo. Clic en uno para quitarlo.", members.len()), &format!("{} in the group. Click one to remove them.", members.len())), inter(), 22.0, 0.0, G5);
                let mut cx = x;
                let mut cy = y + 40.0;
                for m in members {
                    let g = galley(p, l, &format!("{}  ✕", m.to_uppercase()), bc(), 20.0, 0.0, N);
                    let w = g.size().x / l.scale + 24.0;
                    if cx + w > x + 800.0 {
                        cx = x;
                        cy += 44.0;
                    }
                    let r = l.r(cx, cy, w, 34.0);
                    p.add(Shape::convex_polygon(skew_quad(r, -10.0).to_vec(), B, Stroke::NONE));
                    p.galley(r.center() - g.size() / 2.0, g, N);
                    if ui.interact(r, ui.id().with(("am_miembro", m)), egui::Sense::click()).clicked() {
                        act = Some(Action::SetGroup(e.name.clone(), members.iter().filter(|x| *x != m).cloned().collect()));
                    }
                    cx += w + 10.0;
                }
                let (r1, w1) = button(ui, p, l, x, 900.0, &tx("+ AÑADIR [ENTER]", "+ ADD [ENTER]"), true, 24.0, "am_g_add");
                let (r2, _) = button(ui, p, l, x + w1 + 24.0, 900.0, &tx("BORRAR GRUPO", "DELETE GROUP"), false, 24.0, "am_g_del");
                if r1.clicked() {
                    self.open(Dlg::Pick { group: e.name.clone(), members: members.clone(), new: false });
                }
                if r2.clicked() {
                    act = Some(Action::SetGroup(e.name.clone(), Vec::new()));
                }
            }
            Kind::Blocked => {
                text(p, l, x, y, Align2::LEFT_CENTER, &tx("Bloqueado: no puede verte ni escribirte.", "Blocked: they can't see you or message you."), inter(), 24.0, 0.0, G5);
                let (r1, _) = button(ui, p, l, x, 700.0, &tx("DESBLOQUEAR [ENTER]", "UNBLOCK [ENTER]"), false, 26.0, "am_desb");
                if r1.clicked() {
                    act = Some(Action::Unblock(e.name.clone()));
                }
            }
        }
        act
    }

    fn dialogs(&mut self, ui: &mut egui::Ui, l: &Lienzo, screen: Rect, d: &mut Data) -> Option<Action> {
        let (a, _) = self.dlg.as_ref()?;
        let a = *a;
        let ctx = ui.ctx().clone();
        let fresh = a.start.elapsed().as_secs_f32() < 0.05;
        let mut out = None;
        let mut close = false;
        let mut next: Option<Dlg> = None;
        let esc = !fresh && ctx.input(|i| i.key_pressed(Key::Escape));
        let enter = !fresh && ctx.input(|i| i.key_pressed(Key::Enter));
        let r = l.r(560.0, 300.0, 800.0, 440.0);
        let dlg = &self.dlg.as_ref().unwrap().1;
        egui::Area::new(egui::Id::new("am_dlg")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
            ui.set_min_size(screen.size());
            let fg = ui.painter().clone();
            dialog_box(&fg, l, screen, r, &a);
            a.tick(&ctx);
            let o = l.inv(r.min);
            match dlg {
                Dlg::Add | Dlg::NewGroup => {
                    let add = matches!(dlg, Dlg::Add);
                    text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &if add { tx("AÑADIR UN AMIGO", "ADD A FRIEND") } else { tx("GRUPO NUEVO", "NEW GROUP") }, bc(), 40.0, 0.0, N);
                    text(&fg, l, o.x + 40.0, o.y + 96.0, Align2::LEFT_CENTER, &if add { tx("Pega su código (o escribe su usuario): le llega una petición.", "Paste their code (or type their username): they get a request.") } else { tx("Ponle un nombre; luego eliges quién está.", "Give it a name; then pick who's in it.") }, inter(), 18.0, 0.0, G3);
                    if !fresh && !ctx.text_edit_focused() && a.start.elapsed().as_secs_f32() < 0.3 {
                        focus_field(&ctx, "am_campo");
                    }
                    let field: &mut String = if add { &mut *d.add_name } else { &mut *d.group_name };
                    text_field(ui, l, o.x + 40.0, o.y + 150.0, 720.0, &if add { tx("CÓDIGO O USUARIO", "CODE OR USERNAME") } else { tx("NOMBRE", "NAME") }, field, "", "am_campo");
                    let (rb, w) = button_light(ui, &fg, l, o.x + 40.0, o.y + 340.0, &if add { tx("ENVIAR PETICIÓN", "SEND REQUEST") } else { tx("SIGUIENTE", "NEXT") }, true, 24.0, "am_ok");
                    let (rc, _) = button_light(ui, &fg, l, o.x + 60.0 + w, o.y + 340.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 24.0, "am_no");
                    if (rb.clicked() || enter) && !field.trim().is_empty() {
                        if add {
                            out = Some(Action::Add);
                            close = true;
                        } else {
                            next = Some(Dlg::Pick { group: field.trim().to_string(), members: Vec::new(), new: true });
                        }
                    }
                    if rc.clicked() || esc {
                        close = true;
                    }
                }
                Dlg::More(i) => {
                    let name = d.tabs[self.tab].get(*i).map(|e| e.name.clone()).unwrap_or_default();
                    text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &name.to_uppercase(), bc(), 40.0, 0.0, N);
                    let opts = [(tx("VER SU PERFIL", "SEE PROFILE"), "p"), (tx("PERMISOS EN ESTE PC", "PERMISSIONS ON THIS PC"), "x"), (tx("QUITAR DE AMIGOS", "REMOVE FRIEND"), "q"), (tx("BLOQUEAR", "BLOCK"), "b")];
                    for (k, (lab, key)) in opts.iter().enumerate() {
                        let armed = self.confirm.as_deref() == Some(*key);
                        let lab = if armed { tx(&format!("{lab} · PULSA OTRA VEZ"), &format!("{lab} · PRESS AGAIN")) } else { lab.clone() };
                        let (rb, _) = button_light(ui, &fg, l, o.x + 40.0 + k as f32 * 8.0, o.y + 100.0 + k as f32 * 64.0, &lab, armed, 24.0, &format!("am_m{k}"));
                        if rb.clicked() {
                            match *key {
                                "p" => {
                                    out = Some(Action::Profile(name.clone()));
                                    close = true;
                                }
                                "x" => {
                                    out = Some(Action::Exceptions(name.clone()));
                                    close = true;
                                }
                                k2 if armed => {
                                    out = Some(if k2 == "q" { Action::Remove(name.clone()) } else { Action::Block(name.clone()) });
                                    close = true;
                                }
                                k2 => self.confirm = Some(k2.to_string()),
                            }
                        }
                    }
                    if esc || (!fresh && ctx.input(|i| i.key_pressed(Key::M))) {
                        close = true;
                    }
                }
                Dlg::Pick { group, members, new } => {
                    text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("AÑADIR A", "ADD TO"), group.to_uppercase()), bc(), 36.0, 0.0, N);
                    let cand: Vec<&String> = d.friends.iter().filter(|f| !members.contains(f)).collect();
                    if cand.is_empty() {
                        text(&fg, l, o.x + 40.0, o.y + 110.0, Align2::LEFT_CENTER, &tx("Ya están todos tus amigos.", "All your friends are already in."), inter(), 19.0, 0.0, G3);
                    }
                    let mut cx = o.x + 40.0;
                    let mut cy = o.y + 100.0;
                    for f in cand.iter().take(24) {
                        let g = galley(&fg, l, &format!("+ {}", f.to_uppercase()), bc(), 20.0, 0.0, N);
                        let w = g.size().x / l.scale + 24.0;
                        if cx + w > o.x + 760.0 {
                            cx = o.x + 40.0;
                            cy += 46.0;
                        }
                        let rr = l.r(cx, cy, w, 36.0);
                        fg.add(Shape::convex_polygon(skew_quad(rr, -10.0).to_vec(), Color32::TRANSPARENT, l.stroke(2.0, N)));
                        fg.galley(rr.center() - g.size() / 2.0, g, N);
                        if ui.interact(rr, ui.id().with(("am_pick", *f)), egui::Sense::click()).clicked() {
                            let mut all = members.clone();
                            all.push((*f).clone());
                            out = Some(Action::SetGroup(group.clone(), all));
                            close = true;
                        }
                        cx += w + 10.0;
                    }
                    let _ = new;
                    let (rc, _) = button_light(ui, &fg, l, o.x + 40.0, o.y + 360.0, &tx("CERRAR [ESC]", "CLOSE [ESC]"), true, 22.0, "am_pick_x");
                    if rc.clicked() || esc {
                        close = true;
                    }
                }
            }
        });
        if let Some(nd) = next {
            self.dlg = Some((Anim::new(0.2), nd));
        } else if close {
            self.dlg = None;
            self.confirm = None;
            sfx::play("cerrar");
        }
        out
    }
}

/// «+ AÑADIR AMIGO»: placa blanca inclinada con texto negro (para fondos oscuros).
fn button_light_dark(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, id: &str) -> (bool, f32) {
    let g = galley(p, l, label, bc(), 22.0, 0.0, N);
    let w = g.size().x / l.scale + 36.0;
    let r = l.r(x, y, w, 34.0);
    let q = skew_quad(r, -12.0).to_vec();
    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
    p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    p.galley(r.center() - g.size() / 2.0, g, N);
    let resp = ui.interact(r, ui.id().with(("p5bld", id)), egui::Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp.clicked(), w)
}
