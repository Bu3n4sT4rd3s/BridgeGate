//! Perfil › Ranking (prototipo `zq_ranking.html`): podio de 3 columnas a la izquierda, lista a la
//! derecha con mi puesto resaltado; pestañas global / esta semana / amigos; H = ocultarme.

use super::medalla::Atlas;
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct RRow {
    pub pos: u64,
    pub user: String,
    pub xp: u64,
    pub level: u64,
    pub rank: usize,
    pub me: bool,
    pub hidden: bool,
    /// Desde la última vez que lo miré: 1 sube, -1 baja, 0 igual o nuevo.
    pub trend: i8,
}

pub struct Data {
    pub rows: Option<Vec<RRow>>,
    pub hide: bool,
    pub notices: usize,
    /// Fotos y banners por usuario (en minúsculas); sin foto, la inicial.
    pub avatars: std::collections::HashMap<String, egui::TextureHandle>,
    pub banners: std::collections::HashMap<String, egui::TextureHandle>,
}

/// Usuarios que se ven ahora (podio, la lista con su desplazamiento y mis vecinos), para pedir solo sus fotos.
pub fn visible_users(rows: &[RRow], scroll: usize) -> Vec<String> {
    let mut v: Vec<String> = rows.iter().take(3).chain(rows.iter().skip(3 + scroll).take(9)).map(|r| r.user.to_lowercase()).collect();
    if let Some(m) = rows.iter().position(|r| r.me) {
        v.extend(rows.iter().skip(m.saturating_sub(1)).take(3).map(|r| r.user.to_lowercase()));
    }
    v.sort();
    v.dedup();
    v
}

/// Imagen recortada para cubrir un cuadrilátero (como object-fit: cover), teñida con `tint`.
fn tex_quad(p: &Painter, q: &[Pos2], t: &egui::TextureHandle, tint: Color32) {
    let bb = Rect::from_points(q);
    let [tw, th] = t.size();
    let (ia, ra) = (tw as f32 / th.max(1) as f32, bb.width() / bb.height().max(1.0));
    let uvr = if ia > ra {
        let w = ra / ia;
        Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
    } else {
        let h = ia / ra;
        Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
    };
    let mut mesh = egui::Mesh::with_texture(t.id());
    for v in q {
        let f = (*v - bb.min) / bb.size();
        mesh.vertices.push(egui::epaint::Vertex { pos: *v, uv: uvr.min + f * uvr.size(), color: tint });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(Shape::mesh(mesh));
}

pub enum Action {
    Back,
    Tab(usize),
    Hide(bool),
    Profile(String),
}

pub struct Ranking {
    enter: Anim,
    pub tab: usize,
    pub scroll: usize,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn rank_name(r: usize) -> &'static str {
    super::medallas::RANKS[r.clamp(1, 9) - 1].0
}

impl Ranking {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), tab: 0, scroll: 0, logo }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, atlas: &Atlas, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let rows: &[RRow] = d.rows.as_deref().unwrap_or(&[]);
        let rest = rows.len().saturating_sub(3);
        const VIS: usize = 9;
        if input && !ctx.text_edit_focused() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let n = k(Key::E) + k(Key::Tab) - k(Key::Q);
            if n != 0 {
                self.tab = (self.tab as isize + n).rem_euclid(3) as usize;
                self.scroll = 0;
                self.enter = Anim::new(0.5);
                trans::tab(&ctx);
                act = Some(Action::Tab(self.tab));
            }
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp) + scroll_steps(&ctx, "p5_rank") as isize;
            self.scroll = (self.scroll as isize + mv).clamp(0, rest.saturating_sub(VIS) as isize) as usize;
            if k(Key::H) > 0 {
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
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("perfil :: ranking", "profile :: ranking"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        text(&app, &l, 124.0, 172.0, Align2::LEFT_CENTER, "RANKING", bc(), 72.0, 0.0, B);
        let sub = [tx("TODOS LOS JUGADORES · POR XP TOTAL", "ALL PLAYERS · BY TOTAL XP"), tx("XP GANADA ESTA SEMANA", "XP EARNED THIS WEEK"), tx("TÚ Y TUS AMIGOS", "YOU AND YOUR FRIENDS")];
        text(&app, &l, 124.0, 216.0, Align2::LEFT_CENTER, &sub[self.tab], mono(), 14.0, 5.0, G4);
        if let Some(i) = tabs(ui, &app, &l, 124.0, 238.0, &[&tx("GLOBAL", "GLOBAL"), &tx("ESTA SEMANA", "THIS WEEK"), &tx("AMIGOS", "FRIENDS")], self.tab) {
            if i != self.tab {
                self.tab = i;
                self.scroll = 0;
                self.enter = Anim::new(0.5);
                act = Some(Action::Tab(i));
            }
        }
        text(&app, &l, 1804.0, 174.0, Align2::RIGHT_CENTER, &tx("ESC · VOLVER AL PERFIL", "ESC · BACK TO PROFILE"), bcb(), 16.0, 0.0, G4);
        if d.rows.is_none() {
            text(&app, &l, 960.0, 600.0, Align2::CENTER_CENTER, &tx("Cargando…", "Loading…"), inter(), 24.0, 0.0, G4);
            ctx.request_repaint_after(std::time::Duration::from_millis(400));
        } else if rows.is_empty() {
            text(&app, &l, 960.0, 600.0, Align2::CENTER_CENTER, &tx("Aún no hay nadie aquí.", "Nobody here yet."), inter(), 24.0, 0.0, G4);
        }
        let unit = if self.tab == 1 { tx("XP ESTA SEMANA", "XP THIS WEEK") } else { "XP".to_string() };

        // ---- podio (2º, 1º, 3º)
        for (slot, idx) in [(0usize, 1usize), (1, 0), (2, 2)] {
            let Some(r) = rows.get(idx) else { continue };
            let x = 124.0 + slot as f32 * 258.0;
            let top = [470.0, 350.0, 490.0][slot] + 400.0 * (1.0 - t) * [1.2, 1.0, 1.4][slot];
            let w = 224.0;
            // (lo de abajo, nombre y XP, sube con su columna: antes se quedaba quieto)
            let dy = top - [470.0, 350.0, 490.0][slot];
            let col = [Color32::from_rgb(0xB8, 0xB8, 0xBE), B, Color32::from_rgb(0x9A, 0x9A, 0xA2)][slot];
            let q = [l.p(x + 16.0, top + 84.0), l.p(x + w + 16.0, top + 84.0), l.p(x + w, 954.0), l.p(x, 954.0)];
            geom::fill(&app, &q, col);
            if let Some(bt) = d.banners.get(&r.user.to_lowercase()) {
                // (su banner dentro de la columna, aclarado con el color del puesto para que se lea el texto oscuro)
                tex_quad(&app, &q, bt, Color32::WHITE);
                geom::fill(&app, &q, col.gamma_multiply(0.62));
            } else {
                super::perfil::stripes_poly(&app.with_clip_rect(Rect::from_points(&q)), &l, &q, col.gamma_multiply(0.9), 30.0);
            }
            app.rect_filled(l.r(x + 16.0, top + 84.0, w, 14.0), 0.0, Color32::from_rgb(0x2A, 0x2A, 0x2E));
            // número gigante de fondo
            text(&app.with_clip_rect(Rect::from_points(&q).intersect(app.clip_rect())), &l, x + w / 2.0, 880.0 + dy, Align2::CENTER_CENTER, &(idx + 1).to_string(), bc(), 200.0, 0.0, col.gamma_multiply(0.8));
            let c = l.p(x + w / 2.0 + 8.0, top + 70.0);
            app.circle_filled(c, l.s(76.0), Color32::from_rgb(0x9A, 0x9A, 0xA0));
            super::salon::avatar(&app, &l, c, 136.0, &r.user, d.avatars.get(&r.user.to_lowercase()), Color32::from_rgb(0x2A, 0x2A, 0x2F), B, 70.0);
            if idx == 0 {
                let cr = l.p(x + w / 2.0 + 8.0, top - 16.0);
                let s = l.s(1.0);
                app.add(Shape::convex_polygon(vec![cr + vec2(-28.0, 12.0) * s, cr + vec2(28.0, 12.0) * s, cr + vec2(30.0, -12.0) * s, cr + vec2(-30.0, -12.0) * s], B, Stroke::NONE));
                for dx in [-28.0, 0.0, 28.0] {
                    app.add(Shape::convex_polygon(vec![cr + vec2(dx - 10.0, -10.0) * s, cr + vec2(dx + 10.0, -10.0) * s, cr + vec2(dx, -30.0) * s], B, Stroke::NONE));
                }
            }
            text(&app, &l, x + w / 2.0 + 4.0, top + 196.0, Align2::CENTER_CENTER, &format!("{}º", idx + 1), bc(), 54.0, 0.0, N);
            atlas.rank(&app, &l, l.p(x + w / 2.0 + 4.0, top + 290.0), 130.0, r.rank, true);
            let nm = galley(&app, &l, &r.user.to_uppercase(), bc(), 28.0, 0.0, N);
            let clip = app.with_clip_rect(l.r(x + 8.0, 830.0 + dy, w, 40.0).intersect(app.clip_rect()));
            clip.galley(l.p(x + w / 2.0, 856.0 + dy) - nm.size() / 2.0, nm, N);
            text(&app, &l, x + w / 2.0, 882.0 + dy, Align2::CENTER_CENTER, rank_name(r.rank), mono(), 11.0, 3.0, G3);
            let xr = l.r(x + 52.0, 896.0 + dy, w - 90.0, 36.0);
            app.add(Shape::convex_polygon(skew_quad(xr, -10.0).to_vec(), N, Stroke::NONE));
            text(&app, &l, x + w / 2.0 + 4.0, 914.0 + dy, Align2::CENTER_CENTER, &format!("{} XP", thousands(r.xp)), bc(), 26.0, 0.0, B);
            let resp = ui.interact(l.r(x, top, w, 954.0 - top), ui.id().with(("rk_pod", idx)), egui::Sense::click());
            if resp.clicked() && !r.me {
                act = Some(Action::Profile(r.user.clone()));
            }
        }

        // ---- lista
        let me = rows.iter().position(|r| r.me);
        // (con 3 o menos solo estaría el podio y la derecha quedaba vacía: entonces salen todos)
        let few = rows.len() <= 3;
        let mut list: Vec<Option<&RRow>> = rows.iter().skip(if few { 0 } else { 3 + self.scroll }).take(VIS).map(Some).collect();
        if rows.is_empty() {
            text(&app, &l, 1366.0, 400.0, Align2::CENTER_CENTER, &tx("AQUÍ AÚN NO HAY NADIE", "NOBODY HERE YET"), bcb(), 34.0, 0.0, G4);
        } else if few {
            text(&app, &l, 934.0, 250.0 + rows.len() as f32 * 64.0 + 30.0, Align2::LEFT_CENTER, &tx("// Cuantos más amigos tengas, más larga será la lista.", "// The more friends you have, the longer the list."), mono(), 13.0, 3.0, G4);
        }
        // (yo con mis vecinos cabemos sin saltos de puesto en lo que se ve)
        let contiguous = |a: usize, b: usize| rows.get(a).zip(rows.get(b)).is_some_and(|(x, y)| y.pos.saturating_sub(x.pos) as usize == b - a);
        let shown_me = few || me.is_some_and(|m| m < 3 || (m >= 3 + self.scroll && m + 1 < 3 + self.scroll + VIS && contiguous(3 + self.scroll, m)));
        if let (Some(m), false) = (me, shown_me) {
            list.truncate(VIS - 4);
            list.push(None);
            for j in m.saturating_sub(1)..(m + 2).min(rows.len()) {
                list.push(rows.get(j));
            }
        }
        for (i, r) in list.iter().enumerate() {
            let y = 250.0 + i as f32 * 64.0;
            let x = 934.0 + 300.0 * (1.0 - t) * (1.0 + i as f32 * 0.2);
            let Some(r) = r else {
                text(&app, &l, 1366.0, y + 30.0, Align2::CENTER_CENTER, "·  ·  ·", bc(), 26.0, 0.0, G4);
                continue;
            };
            let rr = l.r(x, y, 870.0, 56.0);
            let y = y - 4.0;
            let q = skew_quad(rr, -3.0).to_vec();
            app.add(Shape::convex_polygon(q.clone(), if r.me { B } else { Color32::from_rgb(0x15, 0x15, 0x18) }, Stroke::NONE));
            if let Some(bt) = d.banners.get(&r.user.to_lowercase()) {
                // (su banner de fondo, oscurecido; en mi fila, aclarado para que siga resaltando)
                tex_quad(&app, &q, bt, Color32::WHITE);
                app.add(Shape::convex_polygon(q, if r.me { Color32::from_white_alpha(215) } else { Color32::from_black_alpha(175) }, Stroke::NONE));
            }
            let fg = if r.me { N } else { B };
            let dim = if r.me { G3 } else { G4 };
            text(&app, &l, x + 108.0, y + 34.0, Align2::RIGHT_CENTER, &r.pos.to_string(), bc(), 38.0, 0.0, if r.me { N } else { G4 });
            let c = l.p(x + 146.0, y + 32.0);
            super::salon::avatar(&app, &l, c, 44.0, &r.user, d.avatars.get(&r.user.to_lowercase()), if r.me { N } else { Color32::from_rgb(0x2A, 0x2A, 0x2F) }, B, 22.0);
            let name = if r.hidden { format!("{} · {}", r.user.to_uppercase(), tx("OCULTO", "HIDDEN")) } else { r.user.to_uppercase() };
            text(&app, &l, x + 186.0, y + 26.0, Align2::LEFT_CENTER, &name, bc(), 28.0, 0.0, fg);
            text(&app, &l, x + 187.0, y + 48.0, Align2::LEFT_CENTER, rank_name(r.rank), mono(), 11.0, 3.0, dim);
            atlas.rank(&app, &l, l.p(x + 506.0, y + 32.0), 84.0, r.rank, r.me);
            text(&app, &l, x + 612.0, y + 33.0, Align2::RIGHT_CENTER, &format!("NV {}", r.level), bc(), 22.0, 0.0, fg);
            let gx = text(&app, &l, x + 786.0, y + 33.0, Align2::RIGHT_CENTER, &thousands(r.xp), bc(), 30.0, 0.0, fg);
            text(&app, &l, l.inv(gx.right_center()).x + 6.0, y + 40.0, Align2::LEFT_CENTER, "xp", mono(), 11.0, 0.0, dim);
            // tendencia desde la última vez
            let arrow = match r.trend { 1 => "▲", -1 => "▼", _ => "·" };
            text(&app, &l, x + 840.0, y + 33.0, Align2::CENTER_CENTER, arrow, bc(), 16.0, 0.0, if r.trend == 0 { G3 } else { dim });
            let resp = ui.interact(rr, ui.id().with(("rk_row", r.pos)), egui::Sense::click());
            if resp.hovered() && !r.me {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && !r.me {
                act = Some(Action::Profile(r.user.clone()));
            }
        }
        if rest > VIS {
            text(&app, &l, 934.0, 840.0, Align2::LEFT_CENTER, &format!("// {}-{} / {} · ↑ ↓", 4 + self.scroll, (3 + self.scroll + VIS).min(rows.len()), rows.len()), mono(), 13.0, 3.0, G4);
        }
        let _ = unit;
        if switch(ui, &app, &l, 934.0, 980.0, d.hide, "rk_hide") {
            act = Some(Action::Hide(!d.hide));
        }
        let g = text(&app, &l, 1018.0, 995.0, Align2::LEFT_CENTER, &tx("OCULTARME DEL RANKING", "HIDE ME FROM THE RANKING"), bcb(), 19.0, 0.0, B);
        let _ = g;
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) {
            act = Some(Action::Back);
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if input { act } else { None }
    }
}
