//! P-50/51 · Perfil (prototipo `p_perfil.html`): cartel con rayas, avatar con anillo de XP,
//! nombre en letras recortadas, tarjeta de rango con accesos (I medallas, K ranking, T tareas,
//! P plataformas), juegos favoritos, cifras, medallas recientes y actividad.

use super::form::{Ev, Form, Row};
use super::medalla::{self, Atlas};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Xp {
    pub level: u64,
    pub xp: u64,
    pub from: u64,
    pub to: u64,
    pub rank: usize,
    pub ranks: usize,
    pub rank_name: String,
}

pub struct Badge {
    pub id: String,
    pub name: String,
    pub tier: u8,
    pub tiers: u8,
}

pub struct Data<'a> {
    pub mine: bool,
    pub user: String,
    pub name: String,
    pub phrase: String,
    pub status: String,
    pub online: bool,
    pub avatar: Option<&'a egui::TextureHandle>,
    pub banner: Option<&'a egui::TextureHandle>,
    pub xp: Option<Xp>,
    /// Huecos de favoritos: (nombre, horas, carátula); `None` = hueco vacío («+ ELEGIR FAVORITO»).
    pub favs: Vec<Option<(String, u64, Option<egui::TextureHandle>)>>,
    pub stats: Vec<(String, String)>,
    /// Horas por día de esta semana (lunes primero); vacío = no se enseña.
    pub week: Vec<f32>,
    pub badges: Vec<Badge>,
    pub badge_count: (usize, usize),
    /// (cuándo, texto)
    pub activity: Vec<(String, String)>,
    pub partners: Vec<String>,
    pub notices: usize,
    /// De otra persona: ¿amigos?, ¿bloqueada?, PCs suyos apagados que se pueden encender.
    pub friend: bool,
    pub blocked: bool,
    pub wake: Vec<(String, String)>,
    /// Mis partidas (cuándo, dónde y a qué, cuánto, con quién).
    pub sessions: Vec<[String; 4]>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    /// 1 medallas, 2 ranking, 3 tareas, 4 plataformas
    Sub(u8),
    /// Ir a Medallas con esta medalla elegida.
    Medal(String),
    /// Nuevo orden de las medallas del expositor (arrastrándolas en tu perfil).
    Reorder(Vec<String>),
    AddFriend,
    RemoveFriend,
    Block,
    Unblock,
    Permissions,
    Wake(String),
    EditDone,
    /// Leer los avisos (de momento, en el perfil clásico).
    Notices,
}

pub struct Perfil {
    /// Medalla del expositor que se está arrastrando (índice).
    drag: Option<usize>,
    enter: Anim,
    pub editing: bool,
    edit_at: Anim,
    pub form: Form,
    /// Hueco de favorito que hay que elegir al abrir la edición.
    pub edit_focus: Option<usize>,
    sessions: Option<(Anim, usize)>,
    confirm: Option<&'static str>,
    logo: Option<egui::TextureHandle>,
    pub user: String,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Esquinas de «visor» alrededor de un rectángulo.
pub fn brackets(p: &Painter, l: &Lienzo, r: Rect, len: f32, w: f32, c: Color32) {
    let (a, b) = (r.min, r.max);
    let s = Stroke::new(l.s(w), c);
    let k = l.s(len);
    for (o, dx, dy) in [(a, 1.0, 1.0), (pos2(b.x, a.y), -1.0, 1.0), (pos2(a.x, b.y), 1.0, -1.0), (b, -1.0, -1.0)] {
        p.line_segment([o, o + vec2(k * dx, 0.0)], s);
        p.line_segment([o, o + vec2(0.0, k * dy)], s);
    }
}

/// Recorta el polígono `poly` con el polígono convexo `clip` (Sutherland-Hodgman).
fn clip_convex(poly: &[Pos2], clip: &[Pos2]) -> Vec<Pos2> {
    let mut out = poly.to_vec();
    // orientación del recorte
    let area: f32 = (0..clip.len()).map(|i| { let (a, b) = (clip[i], clip[(i + 1) % clip.len()]); a.x * b.y - b.x * a.y }).sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    for i in 0..clip.len() {
        let (a, b) = (clip[i], clip[(i + 1) % clip.len()]);
        let inside = |p: Pos2| sign * ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) >= 0.0;
        let cut = |p: Pos2, q: Pos2| {
            let (d1, d2) = ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x), (b.x - a.x) * (q.y - a.y) - (b.y - a.y) * (q.x - a.x));
            p + (q - p) * (d1 / (d1 - d2))
        };
        let input = std::mem::take(&mut out);
        for j in 0..input.len() {
            let (p, q) = (input[j], input[(j + 1) % input.len()]);
            match (inside(p), inside(q)) {
                (true, true) => out.push(q),
                (true, false) => out.push(cut(p, q)),
                (false, true) => {
                    out.push(cut(p, q));
                    out.push(q);
                }
                _ => {}
            }
        }
        if out.is_empty() {
            break;
        }
    }
    out
}

/// Rayas diagonales gruesas dentro de un polígono convexo.
pub fn stripes_poly(p: &Painter, l: &Lienzo, poly: &[Pos2], col: Color32, gap: f32) {
    let r = Rect::from_points(poly);
    let mut x = r.left() - r.height();
    while x < r.right() {
        let band = [pos2(x, r.bottom()), pos2(x + l.s(gap * 0.5), r.bottom()), pos2(x + l.s(gap * 0.5) + r.height(), r.top()), pos2(x + r.height(), r.top())];
        let v = clip_convex(&band, poly);
        if v.len() >= 3 {
            p.add(Shape::convex_polygon(v, col, Stroke::NONE));
        }
        x += l.s(gap);
    }
}

impl Perfil {
    /// Vuelve a hacer la entrada (al volver de Medallas, Ranking, Tareas o Plataformas).
    pub fn replay(&mut self) {
        self.enter = Anim::new(0.5);
    }

    pub fn new(ctx: &egui::Context, user: &str) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { drag: None, enter: Anim::new(0.5), editing: false, edit_at: Anim::new(0.3), form: Form::new("perfil_ed"), edit_focus: None, sessions: None, confirm: None, logo, user: user.to_string() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, atlas: &Atlas, rows: &mut [Row], input: bool) -> (Option<Action>, Option<(usize, Ev)>) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        let mut ev = None;
        sfx::keys(&ctx);
        let typing = ctx.text_edit_focused();
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
        let free = input && !typing && !self.editing && self.sessions.is_none();
        if free {
            if d.mine && k(Key::E) > 0 {
                self.editing = true;
                self.edit_at = Anim::new(0.3);
                sfx::play("abrir");
            }
            if d.mine && k(Key::H) > 0 {
                self.sessions = Some((Anim::new(0.25), 0));
                sfx::play("abrir");
            }
            if k(Key::I) > 0 {
                act = Some(Action::Sub(1));
            }
            if d.mine {
                for (key, s) in [(Key::K, 2), (Key::T, 3), (Key::P, 4)] {
                    if k(key) > 0 {
                        act = Some(Action::Sub(s));
                    }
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

        // ---- cartel de arriba: rayas (o el fondo del perfil, apagado) con el borde de abajo en diagonal
        let top = [l.p(60.0, 50.0), l.p(1900.0, 50.0), l.p(1900.0, 440.0), l.p(60.0, 500.0)];
        // p_perfil: el cartel entra con una cortina de izquierda a derecha (900 ms)
        let anim = |delay: f32, dur: f32| if reduce_motion() { 1.0 } else { ((el - delay) / dur).clamp(0.0, 1.0) };
        let wipe = ease(anim(0.0, 0.9));
        let full_app = app.clone();
        let app = app.with_clip_rect(Rect::from_min_max(l.p(60.0, 50.0), l.p(60.0 + 1840.0 * wipe, 520.0)).intersect(app.clip_rect()));
        geom::fill(&app, &top, Color32::from_rgb(0x15, 0x15, 0x18));
        if let Some(b) = d.banner {
            let r = Rect::from_points(&top);
            let sz = b.size_vec2();
            let (rw, rh) = (r.width(), r.height());
            let s = (rw / sz.x).max(rh / sz.y);
            let (uw, uh) = (rw / (sz.x * s), rh / (sz.y * s));
            let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(uw, uh));
            let mut mesh = egui::Mesh::with_texture(b.id());
            let tint = Color32::from_gray(90);
            for q in top.iter() {
                let u = (q.x - r.left()) / rw;
                let v = (q.y - r.top()) / rh;
                mesh.vertices.push(egui::epaint::Vertex { pos: *q, uv: pos2(uv.left() + u * uw, uv.top() + v * uh), color: tint });
            }
            mesh.indices = vec![0, 1, 2, 0, 2, 3];
            app.add(Shape::mesh(mesh));
        } else {
            stripes_poly(&app, &l, &top, Color32::from_rgb(0x22, 0x22, 0x26), 64.0);
        }
        let app = full_app;
        if el < 2.0 {
            ctx.request_repaint();
        }
        let lvl = d.xp.as_ref().map(|x| x.level).unwrap_or(1);
        let status = if d.mine { tx(&format!("perfil :: {} · nivel {lvl}", d.user.to_lowercase()), &format!("profile :: {} · level {lvl}", d.user.to_lowercase())) } else { tx(&format!("perfil :: {}", d.user.to_lowercase()), &format!("profile :: {}", d.user.to_lowercase())) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }

        // ---- tarjeta de rango
        // (pop: 0,6 → 1 girando −12°, 700 ms tras 0,5 s)
        let kr = ease(anim(0.5, 0.7));
        let rx = 1310.0;
        let cc = l.p(rx + 256.0, 258.0);
        let prot = egui::emath::Rot2::from_angle((-12.0 * (1.0 - kr)).to_radians());
        let pop = |v: Pos2| cc + prot * ((v - cc) * (0.6 + 0.4 * kr));
        let card = [l.p(rx + 20.0, 170.0), l.p(rx + 520.0, 170.0), l.p(rx + 494.0, 345.0), l.p(rx - 8.0, 345.0)].map(pop);
        if kr > 0.0 {
            geom::fill(&app, &card.map(|v| v + l.v(10.0, 10.0)), Color32::from_rgba_unmultiplied(0x2E, 0x2E, 0x33, (255.0 * kr) as u8));
            geom::fill(&app, &card, N.gamma_multiply(kr));
            app.add(Shape::closed_line(card.to_vec(), l.stroke(3.0, B.gamma_multiply(kr))));
        }
        if let Some(x) = d.xp.as_ref().filter(|_| kr >= 0.85) {
            atlas.rank_anim(&app, &l, l.p(rx + 90.0, 262.0), 175.0, x.rank, false, el - 0.9);
            text(&app, &l, rx + 178.0, 234.0, Align2::LEFT_CENTER, &x.rank_name.to_uppercase(), bc(), 40.0, 0.0, B);
            let frac = if x.to > x.from { (x.xp.saturating_sub(x.from)) as f32 / (x.to - x.from) as f32 } else { 0.0 };
            progress(&app, l.r(rx + 180.0, 260.0, 300.0, 10.0), frac * t, false);
            text(&app, &l, rx + 180.0, 285.0, Align2::LEFT_CENTER, &format!("NV {} · {} / {} XP", x.level, thousands(x.xp.saturating_sub(x.from)), thousands(x.to - x.from)), mono(), 12.0, 2.0, G5);
            text(&app, &l, rx + 480.0, 285.0, Align2::RIGHT_CENTER, &format!("NV {} →", x.level + 1), mono(), 12.0, 2.0, G4);
            let opts: Vec<(String, u8)> = if d.mine {
                vec![(tx("MEDALLAS", "BADGES"), 1), (tx("RANKING", "RANKING"), 2), (tx("TAREAS", "TASKS"), 3), (tx("CUENTAS", "ACCOUNTS"), 4)]
            } else {
                vec![(tx("MEDALLAS", "BADGES"), 1)]
            };
            // (zz4: rejilla de columnas iguales bajo la barra; borde gris y relleno blanco al pasar)
            let nb = opts.len().max(1) as f32;
            let cw = 304.0 / nb.max(4.0);
            for (j, (lab, s)) in opts.into_iter().enumerate() {
                let r = l.r(rx + 176.0 + j as f32 * cw, 302.0, cw - 4.0, 26.0);
                let resp = ui.interact(r, ui.id().with(("pf_sub", s)), egui::Sense::click());
                let hov = resp.hovered();
                let q = skew_quad(r, -10.0).to_vec();
                if hov {
                    app.add(Shape::convex_polygon(q.clone(), B, Stroke::NONE));
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                app.add(Shape::closed_line(q, l.stroke(2.0, G5)));
                let g = galley(&app, &l, &lab, bc(), 14.0, 0.0, if hov { N } else { B });
                app.galley(r.center() - g.size() / 2.0, g, if hov { N } else { B });
                if resp.clicked() && free {
                    act = Some(Action::Sub(s));
                }
            }
        } else if d.xp.is_none() {
            text(&app, &l, rx + 250.0, 258.0, Align2::CENTER_CENTER, &tx("Cargando el nivel…", "Loading the level…"), inter(), 18.0, 0.0, G4);
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
        }

        // ---- avatar con anillo de XP y etiqueta de nivel
        // (pop: 0,6 → 1, 700 ms tras 0,35 s)
        let ka = ease(anim(0.35, 0.7));
        let sa = 0.6 + 0.4 * ka;
        let ax = 265.0;
        let c = l.p(ax, 420.0);
        let avp = if ka > 0.0 { app.clone() } else { app.with_clip_rect(Rect::NOTHING) };
        let app_saved = app.clone();
        let app = avp;
        app.circle_filled(c + l.v(8.0, 8.0) * sa, l.s(112.0 * sa), Color32::from_rgb(0x2E, 0x2E, 0x33));
        app.circle_filled(c, l.s(112.0 * sa), N);
        app.circle_stroke(c, l.s(104.0 * sa), l.stroke(10.0 * sa, G3));
        if let Some(x) = d.xp.as_ref().filter(|_| ka >= 1.0) {
            let frac = if x.to > x.from { (x.xp.saturating_sub(x.from)) as f32 / (x.to - x.from) as f32 } else { 0.0 } * t;
            let n = 64;
            let pts: Vec<Pos2> = (0..=n).map(|i| {
                let a = (-90.0 + 360.0 * frac * i as f32 / n as f32).to_radians();
                c + vec2(a.cos(), a.sin()) * l.s(104.0)
            }).collect();
            if frac > 0.01 {
                app.add(Shape::line(pts, l.stroke(10.0, B)));
            }
        }
        if let Some(a) = d.avatar {
            let r = Rect::from_center_size(c, vec2(l.s(176.0 * sa), l.s(176.0 * sa)));
            let n = 64;
            let mut mesh = egui::Mesh::with_texture(a.id());
            mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
            for i in 0..=n {
                let ang = i as f32 / n as f32 * std::f32::consts::TAU;
                let (s, co) = ang.sin_cos();
                mesh.vertices.push(egui::epaint::Vertex { pos: c + vec2(co, s) * r.width() / 2.0, uv: pos2(0.5 + co * 0.5, 0.5 + s * 0.5), color: Color32::WHITE });
                if i > 0 {
                    mesh.indices.extend([0, i as u32, i as u32 + 1]);
                }
            }
            app.add(Shape::mesh(mesh));
        } else {
            app.circle_filled(c, l.s(88.0 * sa), B);
            let letter: String = if d.name.trim().is_empty() { &d.user } else { &d.name }.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            text_k(&app, &l, ax, 424.0, Align2::CENTER_CENTER, &letter, inter(), 96.0, 0.0, N, sa);
        }
        let lr = l.r(ax + 36.0, 480.0, 76.0, 34.0);
        let lq = skew_quad(lr, -10.0).map(|v| egui::emath::Rot2::from_angle(-0.08) * (v - lr.center()) + lr.center().to_vec2()).map(|v| v.to_pos2());
        app.add(Shape::convex_polygon(lq.to_vec(), N, l.stroke(2.5, B)));
        text(&app, &l, ax + 74.0, 497.0, Align2::CENTER_CENTER, &format!("NV {lvl}"), bc(), 24.0, 0.0, B);
        let app = app_saved;

        // ---- nombre, usuario, estado y frase
        let nx = 415.0;
        let shown = if d.name.trim().is_empty() { d.user.clone() } else { d.name.clone() };
        let size = if shown.chars().count() > 12 { 64.0 } else { 86.0 };
        // letras que caen una a una (500 ms cada una, 0,4 s + 50 ms por letra): se descubre en orden
        let nl = shown.chars().count().max(1) as f32;
        let kn = anim(0.4, 0.05 * nl + 0.5);
        let ny = -30.0 * (1.0 - ease((kn * (0.05 * nl + 0.5) / 0.5).min(1.0)));
        let nclip = app.with_clip_rect(Rect::from_min_max(l.p(nx - 20.0, 360.0), l.p(nx - 20.0 + (size * 0.62 * nl + 60.0) * ease(kn), 500.0)).intersect(app.clip_rect()));
        cut_title(&nclip, &l, nx, 462.0 + ny * (1.0 - kn), &shown, size, hash(shown.len() as u64 + 11));
        let ur = text(&app, &l, nx + 2.0, 506.0, Align2::LEFT_CENTER, &format!("@{}", d.user.to_uppercase()), mono(), 15.0, 4.0, G5);
        let sx = l.inv(ur.right_center()).x + 20.0;
        let gs = galley(&app, &l, &d.status.to_uppercase(), bcb(), 15.0, 2.0, B);
        let sw = gs.size().x / l.scale + 40.0;
        let sr = l.r(sx, 494.0, sw, 24.0);
        app.add(Shape::closed_line(skew_quad(sr, -12.0).to_vec(), l.stroke(1.5, G4)));
        app.circle_filled(l.p(sx + 16.0, 506.0), l.s(4.0), if d.online { B } else { G4 });
        app.galley(pos2(sr.left() + l.s(28.0), sr.center().y - gs.size().y / 2.0), gs, B);
        if let Some(x) = &d.xp {
            let pct = if x.to > x.from { (x.xp.saturating_sub(x.from)) * 100 / (x.to - x.from) } else { 0 };
            text(&app, &l, sx + sw + 18.0, 506.0, Align2::LEFT_CENTER, &format!("XP {pct}% → NV {}", x.level + 1), mono(), 15.0, 4.0, G5);
        }
        if !d.phrase.is_empty() {
            text(&app, &l, nx + 2.0, 545.0, Align2::LEFT_CENTER, &format!("«{}»", d.phrase), cormorant(), 24.0, 0.0, G5);
        }

        // ---- botones de la derecha
        // (zz4: en el mío, justo debajo de la tarjeta de rango y alineados con su borde derecho)
        let (mut bx, by) = if d.mine {
            let wof = |lab: &str, prim: bool| galley(&app, &l, lab, bc(), 24.0, 0.0, B).size().x / l.scale + 52.0 + if prim { galley(&app, &l, "[>] ", mono(), 24.0 * 0.7, 0.0, N).size().x / l.scale } else { 0.0 };
            let mut tw = wof(&tx("EDITAR PERFIL", "EDIT PROFILE"), true) + 16.0 + wof(&tx("MIS SESIONES", "MY SESSIONS"), false);
            if d.notices > 0 {
                tw += 16.0 + wof(&tx(&format!("AVISOS · {}", d.notices), &format!("NOTICES · {}", d.notices)), false);
            }
            (1804.0 - tw, 372.0)
        } else {
            (1130.0, 526.0)
        };
        let mut btn = |ui: &egui::Ui, lab: String, primary: bool, id: &str| -> bool {
            let (r, w) = button(ui, &app, &l, bx, by, &lab, primary, 24.0, ("pf_btn", id));
            bx += w + 16.0;
            r.clicked()
        };
        if d.mine {
            if btn(ui, tx("EDITAR PERFIL", "EDIT PROFILE"), true, "edit") && free {
                self.editing = true;
                self.edit_at = Anim::new(0.3);
            }
            if btn(ui, tx("MIS SESIONES", "MY SESSIONS"), false, "ses") && free {
                self.sessions = Some((Anim::new(0.25), 0));
            }
            if d.notices > 0 && btn(ui, tx(&format!("AVISOS · {}", d.notices), &format!("NOTICES · {}", d.notices)), false, "avisos") && free {
                act = Some(Action::Notices);
            }
        } else {
            let armed = |s: &Perfil, k: &str| s.confirm == Some(match k { "q" => "q", _ => "b" });
            if d.friend {
                let lab = if armed(self, "q") { tx("¿QUITAR? PULSA OTRA VEZ", "REMOVE? PRESS AGAIN") } else { tx("QUITAR AMIGO", "REMOVE FRIEND") };
                if btn(ui, lab, false, "quitar") {
                    if self.confirm == Some("q") {
                        act = Some(Action::RemoveFriend);
                        self.confirm = None;
                    } else {
                        self.confirm = Some("q");
                    }
                }
            } else if !d.blocked && btn(ui, tx("+ AÑADIR AMIGO", "+ ADD FRIEND"), true, "add") {
                act = Some(Action::AddFriend);
            }
            if btn(ui, tx("PERMISOS", "PERMISSIONS"), false, "perm") {
                act = Some(Action::Permissions);
            }
            if d.blocked {
                if btn(ui, tx("DESBLOQUEAR", "UNBLOCK"), false, "desb") {
                    act = Some(Action::Unblock);
                }
            } else {
                let lab = if armed(self, "b") { tx("¿BLOQUEAR? OTRA VEZ", "BLOCK? AGAIN") } else { tx("BLOQUEAR", "BLOCK") };
                if btn(ui, lab, false, "bloq") {
                    if self.confirm == Some("b") {
                        act = Some(Action::Block);
                        self.confirm = None;
                    } else {
                        self.confirm = Some("b");
                    }
                }
            }
        }

        // ---- juegos favoritos y con quién juegas
        let fr = l.r(104.0, 596.0, 540.0, 358.0);
        let _ = fr; // (sin esquinas: parecía que estaban siempre elegidos)
        text(&app, &l, 126.0, 614.0, Align2::LEFT_CENTER, &tx("// JUEGOS FAVORITOS", "// FAVORITE GAMES"), mono(), 14.0, 4.0, G4);
        if d.favs.is_empty() {
            text(&app, &l, 130.0, 740.0, Align2::LEFT_CENTER, &if d.mine { tx("Juega un poco y aparecerán aquí.", "Play a bit and they'll show up here.") } else { tx("Nada que enseñar.", "Nothing to show.") }, inter(), 18.0, 0.0, G4);
        }
        for (i, slot) in d.favs.iter().take(3).enumerate() {
            let cx = 198.0 + i as f32 * 168.0;
            let rot: f32 = [-3.0, 1.5, 4.0][i];
            let cy = 744.0 + 30.0 * (1.0 - t) * (i + 1) as f32;
            let Some((name, hours, tex)) = slot else {
                // hueco vacío: contorno discontinuo y «+ ELEGIR FAVORITO»
                let r = Rect::from_center_size(l.p(cx, cy), l.v(146.0, 192.0));
                let q = skew_quad(r, 0.0).map(|v| egui::emath::Rot2::from_angle(rot.to_radians()) * (v - r.center()) + r.center().to_vec2()).map(|v| v.to_pos2());
                for k in 0..4 {
                    let (a, b) = (q[k], q[(k + 1) % 4]);
                    let n = ((b - a).length() / l.s(10.0)) as usize;
                    for s2 in (0..n).step_by(2) {
                        app.line_segment([a + (b - a) * (s2 as f32 / n as f32), a + (b - a) * ((s2 + 1) as f32 / n as f32)], l.stroke(2.0, G4));
                    }
                }
                text(&app, &l, cx, cy - 14.0, Align2::CENTER_CENTER, "+", bc(), 48.0, 0.0, G4);
                text(&app, &l, cx, cy + 26.0, Align2::CENTER_CENTER, &tx("ELEGIR", "PICK A"), bc(), 18.0, 0.0, G4);
                text(&app, &l, cx, cy + 46.0, Align2::CENTER_CENTER, &tx("FAVORITO", "FAVORITE"), bc(), 18.0, 0.0, G4);
                let resp = ui.interact(r, ui.id().with(("pf_favslot", i)), egui::Sense::click());
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && free && d.mine {
                    self.editing = true;
                    self.edit_at = Anim::new(0.3);
                    self.edit_focus = Some(i);
                }
                continue;
            };
            cover(&app, &l, pos2(cx, cy), 146.0, 192.0, rot, 4.0, true, tex.as_ref(), name, 1.0);
            // nombre debajo, centrado: se encoge para caber y, si aun así no cabe, en dos líneas
            // (nunca se corta ni se pisa con el de al lado); las horas, en su propia línea
            let up = name.to_uppercase();
            let maxw = 150.0;
            let mut px = 19.0;
            while px > 14.0 && galley(&app, &l, &up, bc(), px, 0.0, B).size().x / l.scale > maxw {
                px -= 1.0;
            }
            let g = if galley(&app, &l, &up, bc(), px, 0.0, B).size().x / l.scale <= maxw {
                galley(&app, &l, &up, bc(), px, 0.0, B)
            } else {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = l.s(maxw);
                job.wrap.max_rows = 2;
                job.append(&up, 0.0, egui::text::TextFormat { font_id: l.font(bc(), 15.0), color: B, line_height: Some(l.s(16.0)), ..Default::default() });
                app.layout_job(job)
            };
            let gh = g.size().y / l.scale;
            app.galley(pos2(l.p(cx, 0.0).x - g.size().x / 2.0, l.p(0.0, 852.0).y), g, B);
            if *hours > 0 {
                text(&app, &l, cx, 852.0 + gh + 10.0, Align2::CENTER_CENTER, &format!("{hours} H"), mono(), 12.0, 2.0, G4);
            }
        }
        if false && !d.partners.is_empty() {
            // (quitado a petición del usuario: «con quién juegas más»)
            text(&app, &l, 144.0, 921.0, Align2::LEFT_CENTER, &tx("CON QUIÉN", "WHO YOU"), mono(), 11.0, 3.0, G4);
            text(&app, &l, 144.0, 937.0, Align2::LEFT_CENTER, &tx("JUEGAS MÁS", "PLAY WITH"), mono(), 11.0, 3.0, G4);
            let mut px = 252.0;
            for (i, who) in d.partners.iter().take(3).enumerate() {
                let g = galley(&app, &l, &who.to_uppercase(), bc(), 18.0, 0.0, if i == 0 { N } else { B });
                let w = g.size().x / l.scale + 58.0;
                let r = l.r(px, 906.0, w, 44.0);
                if i == 0 {
                    app.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), B, Stroke::NONE));
                }
                let cc = l.p(px + 22.0, 928.0);
                app.circle_filled(cc, l.s(13.0), if i == 0 { N } else { B });
                let letter: String = who.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                text(&app, &l, px + 22.0, 929.0, Align2::CENTER_CENTER, &letter, inter(), 14.0, 0.0, if i == 0 { B } else { N });
                app.galley(pos2(r.left() + l.s(44.0), r.center().y - g.size().y / 2.0), g, if i == 0 { N } else { B });
                px += w + 10.0;
            }
        }

        // ---- cifras y semana
        text(&app, &l, 704.0, 622.0, Align2::LEFT_CENTER, &if d.mine { tx("// TUS CIFRAS", "// YOUR NUMBERS") } else { tx("// SUS CIFRAS", "// THEIR NUMBERS") }, mono(), 14.0, 4.0, G4);
        for (i, (lab, val)) in d.stats.iter().take(4).enumerate() {
            let x = 704.0 + (i % 2) as f32 * 236.0;
            let y = 652.0 + (i / 2) as f32 * 90.0;
            text(&app, &l, x, y, Align2::LEFT_CENTER, &lab.to_uppercase(), mono(), 12.0, 4.0, G4);
            text(&app, &l, x - 2.0, y + 42.0, Align2::LEFT_CENTER, val, bc(), 58.0, 0.0, B);
        }
        if d.week.len() == 7 {
            let mx = d.week.iter().cloned().fold(0.5, f32::max);
            let days = if en() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["L", "M", "X", "J", "V", "S", "D"] };
            let today = chrono_now_weekday();
            for (i, h) in d.week.iter().enumerate() {
                let x = 708.0 + i as f32 * 68.0;
                let bh = 4.0 + 62.0 * (h / mx) * ease(anim(0.6 + i as f32 * 0.05, 0.8));
                let r = l.r(x, 896.0 - bh, 58.0, bh);
                app.add(Shape::convex_polygon(skew_quad(r, -10.0).to_vec(), if i == today { B } else { G3 }, Stroke::NONE));
                text(&app, &l, x + 26.0, 910.0, Align2::CENTER_CENTER, days[i], mono(), 11.0, 0.0, G4);
            }
        }

        // ---- medallas recientes y actividad
        text(&app, &l, 1254.0, 622.0, Align2::LEFT_CENTER, &tx(&format!("// MEDALLAS · {} / {}", d.badge_count.0, d.badge_count.1), &format!("// BADGES · {} / {}", d.badge_count.0, d.badge_count.1)), mono(), 15.0, 3.0, G4);
        text(&app, &l, 1254.0, 752.0, Align2::LEFT_CENTER, &tx("// ACTIVIDAD", "// ACTIVITY"), mono(), 15.0, 3.0, G4);
        let mut top_badge: Option<(egui::Pos2, f32, &Badge)> = None;
        // (en tu perfil se reordenan arrastrándolas: el resto se aparta para hacerle hueco)
        let nb = d.badges.len().min(6);
        let slot_x = |s: usize| 1292.0 + s as f32 * 88.0;
        let ptr = ctx.input(|i| i.pointer.interact_pos());
        let target = self.drag.zip(ptr).map(|(_, p)| (((l.inv(p).x - 1292.0) / 88.0).round().clamp(0.0, nb.saturating_sub(1) as f32)) as usize);
        let mut ord: Vec<usize> = (0..nb).collect();
        if let (Some(g), Some(t)) = (self.drag, target) {
            if g < nb {
                ord.retain(|i| *i != g);
                ord.insert(t.min(ord.len()), g);
            }
        }
        let mut dragged: Option<(&Badge, egui::Pos2)> = None;
        let mut drop: Option<Vec<String>> = None;
        for i in 0..6 {
            let c = l.p(slot_x(i), 684.0);
            // (dónde se dibuja: su hueco en el orden provisional)
            let cd = ord.iter().position(|k| *k == i).map(|s| l.p(slot_x(s), 684.0)).unwrap_or(c);
            match d.badges.get(i) {
                Some(b) => {
                    // al pasar el ratón o el mando: la animación de la ficha de Medallas (entrada con
                    // rebote, levitación y halo dorado en las de oro o únicas)
                    let sense = if d.mine && free && nb > 1 { egui::Sense::click_and_drag() } else { egui::Sense::click() };
                    let resp = ui.interact(egui::Rect::from_center_size(c, egui::vec2(l.s(76.0), l.s(76.0))), ui.id().with(("pf_medalla", i)), sense);
                    if resp.drag_started() {
                        self.drag = Some(i);
                        sfx::play("tic");
                    }
                    if resp.drag_stopped() && self.drag == Some(i) {
                        self.drag = None;
                        if ord != (0..nb).collect::<Vec<_>>() {
                            drop = Some(ord.iter().map(|k| d.badges[*k].id.clone()).collect());
                            sfx::play("encaje");
                        }
                    }
                    if self.drag == Some(i) {
                        if let Some(p) = ptr {
                            dragged = Some((b, egui::pos2(p.x, c.y)));
                        }
                        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                        continue;
                    }
                    let c = cd;
                    let on = hov(&resp);
                    let key = ui.id().with(("pf_medalla_t", i));
                    let since: Option<f64> = ctx.data(|m| m.get_temp(key));
                    let now = ctx.input(|i| i.time);
                    let since = match (on, since) {
                        (true, None) => {
                            ctx.data_mut(|m| m.insert_temp(key, now));
                            sfx::play_ex("revelar", 0.05, 1.2);
                            Some(now)
                        }
                        (false, Some(_)) => {
                            ctx.data_mut(|m| m.remove::<f64>(key));
                            None
                        }
                        (_, s) => s,
                    };
                    match since.filter(|_| !reduce_motion()) {
                        // (la animada se dibuja al final, por encima de las de al lado)
                        Some(t0) => top_badge = Some((c, (now - t0) as f32, b)),
                        None => medalla::draw(&app, &l, atlas, c, 62.0, &b.id, &b.name, b.tier, b.tiers),
                    }
                    super::no_frame(resp.id);
                    if resp.clicked() && free {
                        act = Some(Action::Medal(b.id.clone()));
                    }
                    if on {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                None => medalla::draw(&app, &l, atlas, c, 62.0, "kilometros", "", 0, 3),
            }
        }
        if let Some(v) = drop {
            act = Some(Action::Reorder(v));
        }
        if let Some((b, p)) = dragged {
            medalla::draw(&app, &l, atlas, p + egui::vec2(0.0, l.s(-8.0)), 70.0, &b.id, &b.name, b.tier, b.tiers);
            ctx.request_repaint();
        }
        if let Some((c, e, b)) = top_badge {
            // animación de la ficha de Medallas: entrada con rebote, levitación, aro que gira y
            // rombos en las de oro o únicas
            let k = e / 0.6;
            let size = 62.0 * if k >= 1.0 { 1.25 } else if k < 0.7 { 0.8 + 0.6 * ease(k / 0.7) } else { 1.4 - 0.15 * ease((k - 0.7) / 0.3) };
            let cc = c + egui::vec2(0.0, l.s(-6.0 - 5.0 * (e * std::f32::consts::TAU / 2.8).sin()));
            let n = if b.id == "dos_puntos_tres" { 0 } else { 28 };
            for j in 0..n {
                if j % 2 == 0 {
                    let a0 = -e * 0.6 + j as f32 / n as f32 * std::f32::consts::TAU;
                    let a1 = a0 + std::f32::consts::TAU / n as f32;
                    app.line_segment([cc + egui::vec2(a0.cos(), a0.sin()) * l.s(46.0), cc + egui::vec2(a1.cos(), a1.sin()) * l.s(46.0)], l.stroke(2.0, G4));
                }
            }
            if b.tier > 0 && (b.tiers <= 1 || b.tier >= 3) && b.id != "dos_puntos_tres" {
                for j in 0..6 {
                    let ang = e * 0.6 + j as f32 * std::f32::consts::TAU / 6.0;
                    let q = cc + egui::vec2(ang.cos(), ang.sin()) * l.s(52.0);
                    let dd = l.s(4.0);
                    app.add(Shape::convex_polygon(vec![q + egui::vec2(0.0, -dd), q + egui::vec2(dd, 0.0), q + egui::vec2(0.0, dd), q + egui::vec2(-dd, 0.0)], B, Stroke::NONE));
                }
            }
            medalla::draw_t(&app, &l, atlas, cc, size, &b.id, &b.name, b.tier, b.tiers, Some(e));
            ctx.request_repaint();
        }
        // (el número de medallas va en el título)
        for (i, (when, what)) in d.activity.iter().take(4).enumerate() {
            let y = 796.0 + i as f32 * 42.0;
            app.line_segment([l.p(1254.0, y - 21.0), l.p(1812.0, y - 21.0)], l.stroke(1.0, G3));
            text(&app, &l, 1254.0, y, Align2::LEFT_CENTER, &when.to_uppercase(), mono(), 12.0, 3.0, G4);
            let clip = app.with_clip_rect(l.r(1320.0, y - 20.0, 494.0, 40.0).intersect(app.clip_rect()));
            text(&clip, &l, 1324.0, y, Align2::LEFT_CENTER, what, inter(), 18.0, 0.0, B);
        }
        if d.activity.is_empty() && d.mine {
            text(&app, &l, 1254.0, 796.0, Align2::LEFT_CENTER, &tx("Aún no hay actividad.", "No activity yet."), inter(), 18.0, 0.0, G4);
        }
        if back_button(ui, &app, &l, 108.0, 990.0, &tx("[<] VOLVER", "[<] BACK")) && free {
            act = Some(Action::Back);
        }
        let mut help: Vec<(&str, String)> = vec![("I", tx("medallas", "badges"))];
        if d.mine {
            help.extend([("K", tx("ranking", "ranking")), ("T", tx("tareas", "tasks")), ("P", tx("cuentas", "accounts")), ("E", tx("editar", "edit"))]);
        }
        help.push(("ESC", tx("volver", "back")));
        let hv: Vec<(&str, &str)> = help.iter().map(|(a, b)| (*a, b.as_str())).collect();
        keys_help(&app, &l, &hv);

        // ---- panel de edición (derecha)
        if self.editing {
            let a = self.edit_at.tick(&ctx);
            let fresh = self.edit_at.start.elapsed().as_secs_f32() < 0.05;
            egui::Area::new(egui::Id::new("pf_edit")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                fg.rect_filled(screen, 0.0, Color32::from_black_alpha((150.0 * a) as u8));
                let x0 = 900.0 + 300.0 * (1.0 - a);
                let panel = [l.p(x0, 50.0), l.p(1900.0, 50.0), l.p(1900.0, 1030.0), l.p(x0 - 60.0, 1030.0)];
                geom::fill(&fg, &panel, Color32::from_rgb(0x10, 0x10, 0x12));
                geom::line(&fg, &panel, true, l.stroke(3.0, B));
                text(&fg, &l, x0 + 40.0, 110.0, Align2::LEFT_CENTER, &tx("EDITAR PERFIL", "EDIT PROFILE"), bc(), 48.0, 0.0, B);
                text(&fg, &l, x0 + 40.0, 150.0, Align2::LEFT_CENTER, &tx("Así te ve cualquiera con quien coincidas.", "That's how anyone you meet sees you."), inter(), 17.0, 0.0, G4);
                ev = self.form.ui(ui, &l, x0 + 20.0, 180.0, 920.0 - (x0 - 900.0), 780.0, rows, input && !fresh);
                let (r, _) = button(ui, &fg, &l, x0 + 20.0, 976.0, &tx("LISTO [ESC]", "DONE [ESC]"), true, 22.0, "pf_listo");
                let esc = !fresh && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(Key::Escape));
                if r.clicked() || esc {
                    self.editing = false;
                    act = Some(Action::EditDone);
                    sfx::play("cerrar");
                }
            });
        }
        // ---- mis partidas
        if let Some((a, scroll)) = self.sessions {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(360.0, 170.0, 1200.0, 740.0);
            let mut close = false;
            let mut sc = scroll;
            egui::Area::new(egui::Id::new("pf_ses")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("MIS SESIONES", "MY SESSIONS"), bc(), 40.0, 0.0, N);
                text(&fg, &l, o.x + 40.0, o.y + 90.0, Align2::LEFT_CENTER, &tx("Solo lo ves tú: se guarda en este PC y no sale en tu perfil público.", "Only you see this: it's kept on this PC and isn't on your public profile."), inter(), 17.0, 0.0, G3);
                let st = scroll_steps(&ctx, "pf_ses");
                let n = d.sessions.len();
                let kd = ctx.input(|i| i.key_pressed(Key::ArrowDown)) as i32 - ctx.input(|i| i.key_pressed(Key::ArrowUp)) as i32;
                sc = (sc as i32 + st + kd).clamp(0, n.saturating_sub(12) as i32) as usize;
                if n == 0 {
                    text(&fg, &l, o.x + 40.0, o.y + 160.0, Align2::LEFT_CENTER, &tx("Aún no hay partidas.", "No sessions yet."), inter(), 20.0, 0.0, G3);
                }
                let cols = [0.0, 190.0, 760.0, 890.0];
                for (j, h) in [tx("CUÁNDO", "WHEN"), tx("DÓNDE Y A QUÉ", "WHERE AND WHAT"), tx("CUÁNTO", "HOW LONG"), tx("CON QUIÉN", "WITH WHOM")].iter().enumerate() {
                    text(&fg, &l, o.x + 40.0 + cols[j], o.y + 130.0, Align2::LEFT_CENTER, h, mono(), 12.0, 3.0, G4);
                }
                for (i, row) in d.sessions.iter().skip(sc).take(12).enumerate() {
                    let y = o.y + 168.0 + i as f32 * 40.0;
                    fg.line_segment([l.p(o.x + 40.0, y - 20.0), l.p(o.x + 1160.0, y - 20.0)], l.stroke(1.0, G5));
                    for (j, v) in row.iter().enumerate() {
                        let w = if j + 1 < 4 { cols[j + 1] - cols[j] - 16.0 } else { 270.0 };
                        let clip = fg.with_clip_rect(l.r(o.x + 40.0 + cols[j], y - 18.0, w, 36.0));
                        text(&clip, &l, o.x + 40.0 + cols[j], y, Align2::LEFT_CENTER, v, if j == 1 { inter() } else { mono() }, if j == 1 { 17.0 } else { 14.0 }, 0.0, N);
                    }
                }
                let (rc, _) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 680.0, &tx("CERRAR [ESC]", "CLOSE [ESC]"), true, 22.0, "pf_ses_x");
                if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::H))) {
                    close = true;
                }
            });
            self.sessions = if close { None } else { Some((a, sc)) };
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

/// Día de la semana de hoy (0 = lunes).
pub fn chrono_now_weekday() -> usize {
    let days = (crate::store::now_secs() as i64 + crate::xp::utc_offset()) / 86400;
    ((days + 3).rem_euclid(7)) as usize
}
