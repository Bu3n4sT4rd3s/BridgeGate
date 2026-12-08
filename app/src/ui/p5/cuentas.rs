//! zo_cuentas · «Estas son tus cuentas» (lo que Bridge;Gate encuentra en este PC, para conectarlo
//! todo de una vez) y «Esto es lo que has desbloqueado» (XP por fuente, nivel y medallas).

use super::*;
use eframe::egui;
use egui::{Align2, Key};

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

pub struct Card {
    pub name: String,
    /// «ENCONTRADA EN ESTE PC» / «NO ENCONTRADA»
    pub found: bool,
    pub user: String,
    pub detail: String,
    /// Se puede conectar desde aquí (Steam, RetroAchievements).
    pub linkable: bool,
    pub linked: bool,
}

pub struct Unlock {
    pub sources: Vec<(String, i64)>,
    pub total: u64,
    pub level: u32,
    pub rank: usize,
    pub rank_name: String,
    pub frac: f32,
    /// (id, nombre, nivel, niveles)
    pub badges: Vec<(String, String, u8, u8)>,
    pub badge_count: usize,
    /// Aún llegando del servidor.
    pub waiting: bool,
}

pub enum Action {
    ConnectAll,
    Enter,
}

pub struct Cuentas {
    start: std::time::Instant,
    sel: usize,
    pub unlocked: Option<std::time::Instant>,
    atlas: medalla::Atlas,
    logo: Option<egui::TextureHandle>,
    /// Sonidos del desbloqueo ya programados / último nivel que sonó / cuentas conectadas antes.
    snd: bool,
    last_lv: (u32, f32),
    linked_prev: Vec<bool>,
}

impl Cuentas {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { start: std::time::Instant::now(), sel: 0, unlocked: None, atlas: medalla::Atlas::new(ctx), logo, snd: false, last_lv: (0, 0.0), linked_prev: Vec::new() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, cards: &[Card], unlock: Option<&Unlock>, msg: Option<(String, bool)>) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        sfx::keys(&ctx);
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
        let _ = &self.logo;
        if let (Some(u), Some(t0)) = (unlock, self.unlocked) {
            return self.unlock_ui(ui, &app, &l, u, t0, cards);
        }
        let el = self.start.elapsed().as_secs_f32();
        primera::floor(&app, &l, if reduce_motion() { 0.0 } else { el });
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.6).clamp(0.0, 1.0)) };
        text(&app, &l, 960.0, 240.0 + 20.0 * (1.0 - t), Align2::CENTER_CENTER, &tx("ESTAS SON TUS CUENTAS", "THESE ARE YOUR ACCOUNTS"), bcb(), 60.0, 2.0, B);
        text(&app, &l, 960.0, 290.0, Align2::CENTER_CENTER, &tx("LAS HEMOS ENCONTRADO EN ESTE PC · CUENTAN PARA TU NIVEL, TUS HORAS Y TUS MEDALLAS", "WE FOUND THEM ON THIS PC · THEY COUNT FOR YOUR LEVEL, HOURS AND BADGES"), mono(), 13.0, 5.0, G5);
        let n = cards.len().max(1);
        let mv = k(Key::ArrowRight) as isize - k(Key::ArrowLeft) as isize;
        if mv != 0 {
            self.sel = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
            sfx::nav("mover");
        }
        let w = 300.0;
        let gap = 24.0;
        let x0 = 960.0 - (n as f32 * w + (n as f32 - 1.0) * gap) / 2.0;
        // conectar + xp por cada cuenta que se acaba de conectar (zo_cuentas)
        let now: Vec<bool> = cards.iter().map(|c| c.linked).collect();
        if self.linked_prev.len() == now.len() {
            for (a, b) in self.linked_prev.iter().zip(&now) {
                if !a && *b {
                    sfx::play("conectar");
                    sfx::play_ex("xp", 0.25, 1.0);
                }
            }
        }
        self.linked_prev = now;
        for (i, c) in cards.iter().enumerate() {
            let on = i == self.sel;
            let a = ((el - 0.2 - i as f32 * 0.08) / 0.35).clamp(0.0, 1.0);
            let x = x0 + i as f32 * (w + gap);
            let y = 420.0 + 40.0 * (1.0 - ease(a)) - if on { 14.0 } else { 0.0 };
            let r = l.r(x, y, w, 250.0);
            let q = skew_quad(r, -4.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), G3, Stroke::NONE));
            }
            app.add(Shape::convex_polygon(q.clone(), Color32::from_rgb(0x12, 0x12, 0x15), l.stroke(if on { 5.0 } else { 2.0 }, if on { B } else if c.found { G4 } else { G3 })));
            // icono: cuadro blanco con la inicial
            let ir = l.r(x + 24.0, y + 22.0, 50.0, 50.0);
            app.rect_filled(ir, 0.0, if c.found { B } else { G3 });
            plat_logo(&ctx, &app, ir.shrink(l.s(4.0)), &c.name, false);
            text(&app, &l, x + 88.0, y + 38.0, Align2::LEFT_CENTER, &c.name.to_uppercase(), bcb(), 26.0, 0.0, if c.found { B } else { G4 });
            text(&app, &l, x + 88.0, y + 62.0, Align2::LEFT_CENTER, &if c.found { tx("ENCONTRADA EN ESTE PC", "FOUND ON THIS PC") } else { tx("NO ENCONTRADA", "NOT FOUND") }, mono(), 10.0, 3.0, G4);
            let clip = app.with_clip_rect(l.r(x + 10.0, y + 90.0, w - 20.0, 100.0));
            text(&clip, &l, x + 26.0, y + 116.0, Align2::LEFT_CENTER, &c.user, bcb(), 22.0, 0.0, if c.found { B } else { G4 });
            let job = egui::text::LayoutJob::simple(c.detail.clone(), l.font(mono(), 12.0), G5, l.s(w - 50.0));
            clip.galley(l.p(x + 26.0, y + 134.0), clip.layout_job(job), G5);
            let (state, filled) = if c.linked { (tx("CONECTADA", "CONNECTED"), true) } else if c.linkable && c.found { (tx("SIN CONECTAR", "NOT CONNECTED"), false) } else if c.found { (tx("CUENTA SUS JUEGOS", "COUNTS ITS GAMES"), false) } else { (tx("—", "—"), false) };
            let g = galley(&app, &l, &state, bcb(), 13.0, 0.0, if filled { N } else { B });
            let sr = l.r(x + 24.0, y + 206.0, g.size().x / l.scale + 18.0, 22.0);
            app.add(Shape::convex_polygon(skew_quad(sr, -10.0).to_vec(), if filled { B } else { Color32::TRANSPARENT }, l.stroke(1.5, B)));
            app.galley(sr.center() - g.size() / 2.0, g, N);
            if ui.interact(r, ui.id().with(("cta", i)), egui::Sense::click()).clicked() {
                self.sel = i;
            }
        }
        if let Some((m, err)) = msg {
            text(&app, &l, 960.0, 740.0, Align2::CENTER_CENTER, &m, inter(), 18.0, 0.0, if err { B } else { G5 });
        }
        // XP que ya han dado las cuentas conectadas (antes de conectar, 0, como en el diseño)
        let found_xp: i64 = unlock.map(|u| u.sources.iter().map(|s| s.1).sum()).unwrap_or(0);
        let gx = text(&app, &l, 960.0, 772.0, Align2::RIGHT_CENTER, &tx("XP ENCONTRADA", "XP FOUND"), mono(), 13.0, 4.0, G4);
        let _ = gx;
        text(&app, &l, 972.0, 770.0, Align2::LEFT_CENTER, &found_xp.to_string(), bc(), 24.0, 0.0, B);
        let any = cards.iter().any(|c| c.linkable && c.found && !c.linked);
        let mut act = None;
        let (r1, w1) = button(ui, &app, &l, 960.0 - 160.0, 800.0, &if any { tx("CONECTAR TODO [ENTER]", "CONNECT ALL [ENTER]") } else { tx("SEGUIR [ENTER]", "CONTINUE [ENTER]") }, true, 24.0, "cta_ok");
        let _ = w1;
        // (sin «más tarde»: si se salta, las estadísticas no se cargan hasta reiniciar)
        if r1.clicked() || k(Key::Enter) > 0 {
            act = Some(Action::ConnectAll);
        }
        text(&app, &l, 960.0, 880.0, Align2::CENTER_CENTER, &tx("← → VER · CADA CUENTA DE UNA PLATAFORMA SOLO PUEDE ESTAR EN UNA CUENTA DE BRIDGE;GATE · LUEGO, EN MI PERFIL › PLATAFORMAS", "← → VIEW · EACH PLATFORM ACCOUNT CAN ONLY BE IN ONE BRIDGE;GATE ACCOUNT · LATER, IN MY PROFILE › PLATFORMS"), mono(), 11.0, 3.0, G4);
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        act
    }

    fn unlock_ui(&mut self, ui: &mut egui::Ui, app: &Painter, l: &Lienzo, u: &Unlock, t0: std::time::Instant, cards: &[Card]) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let el = if reduce_motion() { 99.0 } else { t0.elapsed().as_secs_f32() };
        // rayos de fondo
        let c = l.p(960.0, 560.0);
        for i in 0..24 {
            let a0 = i as f32 / 24.0 * std::f32::consts::TAU + el * 0.05;
            let a1 = a0 + std::f32::consts::TAU / 48.0;
            let rr = l.s(1600.0);
            if i % 2 == 0 {
                app.add(Shape::convex_polygon(vec![c, c + vec2(a0.cos(), a0.sin()) * rr, c + vec2(a1.cos(), a1.sin()) * rr], Color32::from_rgb(0x16, 0x16, 0x19), Stroke::NONE));
            }
        }
        if !u.waiting {
            // título
            let tr = l.r(130.0, 100.0, 600.0, 66.0);
            app.add(Shape::convex_polygon(skew_quad(tr, -3.0).to_vec(), B, Stroke::NONE));
            text(app, l, 150.0, 134.0, Align2::LEFT_CENTER, &tx("ESTO ES LO QUE HAS DESBLOQUEADO", "THIS IS WHAT YOU'VE UNLOCKED"), bcb(), 40.0, 0.0, N);
            text(app, l, 140.0, 86.0, Align2::LEFT_CENTER, &tx("TU HISTORIAL YA CUENTA", "YOUR HISTORY COUNTS NOW"), mono(), 12.0, 5.0, G5);
        }
        if u.waiting {
            self.waiting_ui(app, l, el, cards);
            ctx.request_repaint();
        } else {
            if !self.snd {
                // línea de tiempo de sonidos (zo_cuentas): barrido, golpe+cuenta por fuente, medallas
                self.snd = true;
                let at = |t: f32| (t - el).max(0.0);
                if el < 3.0 {
                    sfx::play_ex("barrido", at(0.0), 1.0);
                    for i in 0..u.sources.len().min(6) {
                        sfx::play_ex("golpe", at(0.2 + i as f32 * 0.15), 1.0);
                        sfx::play_ex("cuenta", at(0.3 + i as f32 * 0.15), 1.0);
                    }
                    if u.rank > 1 {
                        sfx::play_ex("rango", at(2.4), 1.0);
                    }
                    sfx::play_ex("barrido_vuelta", at(1.6), 1.0);
                    for (i, (_, _, tier, tiers)) in u.badges.iter().take(8).enumerate() {
                        sfx::play_ex(medal_sound(*tier, *tiers), at(1.8 + i as f32 * 0.12), 1.0);
                    }
                }
            }
            // fuentes
            for (i, (name, xp)) in u.sources.iter().take(6).enumerate() {
                let a = ((el - 0.2 - i as f32 * 0.15) / 0.3).clamp(0.0, 1.0);
                let y = 300.0 + i as f32 * 74.0;
                let x = 130.0 - 60.0 * (1.0 - ease(a));
                let r = l.r(x, y, 560.0, 58.0);
                app.add(Shape::convex_polygon(skew_quad(r, -6.0).to_vec(), Color32::from_rgba_unmultiplied(0x10, 0x10, 0x12, (255.0 * a) as u8), l.stroke(2.0, Color32::from_white_alpha((230.0 * a) as u8))));
                let clip = app.with_clip_rect(l.r(x, y, 420.0, 58.0));
                text(&clip, l, x + 30.0, y + 29.0, Align2::LEFT_CENTER, name, bcb(), 22.0, 0.0, Color32::from_white_alpha((240.0 * a) as u8));
                let s = format!("+{}", thousands((*xp).max(0) as u64));
                let g = galley(app, l, &s, bcb(), 22.0, 0.0, N);
                let br = l.r(x + 540.0 - g.size().x / l.scale - 20.0, y + 13.0, g.size().x / l.scale + 16.0, 32.0);
                app.rect_filled(br, 0.0, Color32::from_white_alpha((240.0 * a) as u8));
                app.galley(br.center() - g.size() / 2.0, g, N);
            }
            let ty = 300.0 + u.sources.len().min(6) as f32 * 74.0 + 30.0;
            app.line_segment([l.p(130.0, ty), l.p(690.0, ty)], l.stroke(2.0, B));
            let at = ((el - 1.0) / 1.2).clamp(0.0, 1.0);
            text(app, l, 130.0, ty + 52.0, Align2::LEFT_CENTER, &tx("XP TOTAL", "TOTAL XP"), mono(), 12.0, 5.0, G5);
            text(app, l, 690.0, ty + 40.0, Align2::RIGHT_CENTER, &thousands((u.total as f32 * ease(at)) as u64), bcb(), 64.0, -1.0, B);
            // tarjeta de nivel
            let lt = ((el - 0.6) / 0.5).clamp(0.0, 1.0);
            let cr = l.r(780.0, 230.0 + 40.0 * (1.0 - ease(lt)), 400.0, 580.0);
            app.rect_filled(cr.translate(l.v(12.0, 12.0)), 0.0, G3);
            app.rect_filled(cr, 0.0, B);
            let cardp = app.with_clip_rect(cr.intersect(app.clip_rect()));
            for k in 0..30 {
                let x = cr.left() + l.s(k as f32 * 28.0 - 300.0);
                cardp.line_segment([pos2(x, cr.bottom()), pos2(x + l.s(300.0), cr.top())], egui::Stroke::new(l.s(6.0), Color32::from_rgb(0xE6, 0xE6, 0xE2)));
            }
            let rc = cr.center_top() + l.v(0.0, 170.0);
            app.circle_stroke(rc, l.s(126.0), egui::Stroke::new(l.s(14.0), Color32::from_rgb(0xCC, 0xCC, 0xC8)));
            let ring = ((el - 1.0) / 1.4).clamp(0.0, 1.0) * u.frac.clamp(0.0, 1.0);
            let pts: Vec<Pos2> = (0..=64).map(|j| {
                let a = -std::f32::consts::FRAC_PI_2 + j as f32 / 64.0 * ring * std::f32::consts::TAU;
                rc + vec2(a.cos(), a.sin()) * l.s(126.0)
            }).collect();
            if ring > 0.01 {
                app.add(Shape::line(pts, egui::Stroke::new(l.s(14.0), N)));
            }
            self.atlas.rank(app, l, rc, 230.0, u.rank.max(1), true);
            let cy = l.inv(cr.min).y;
            text(app, l, 980.0, cy + 350.0, Align2::CENTER_CENTER, &tx("NIVEL", "LEVEL"), mono(), 13.0, 6.0, G4);
            let lv = (u.level as f32 * ease(((el - 1.0) / 1.4).clamp(0.0, 1.0))).round() as u32;
            // tic por cada nivel que sube (como mucho uno cada 50 ms)
            if lv > self.last_lv.0 && el - self.last_lv.1 > 0.05 && el < 3.0 {
                sfx::play("tic");
                self.last_lv = (lv, el);
            }
            text(app, l, 980.0, cy + 430.0, Align2::CENTER_CENTER, &lv.max(1).to_string(), bcb(), 130.0, -2.0, N);
            let g = galley(app, l, &u.rank_name.to_uppercase(), bcb(), 28.0, 0.0, B);
            let rr = l.r(980.0 - g.size().x / l.scale / 2.0 - 20.0, cy + 500.0, g.size().x / l.scale + 40.0, 44.0);
            app.add(Shape::convex_polygon(skew_quad(rr, -6.0).to_vec(), N, Stroke::NONE));
            app.galley(rr.center() - g.size() / 2.0, g, B);
            // medallas
            let mt = ((el - 1.6) / 0.5).clamp(0.0, 1.0);
            if mt > 0.0 {
                let mr = [l.p(1250.0, 250.0), l.p(1800.0, 270.0), l.p(1790.0, 690.0), l.p(1240.0, 670.0)];
                geom::fill(app, &mr.map(|v| v + l.v(12.0, 12.0)), G3);
                geom::fill(app, &mr, B);
                text(app, l, 1280.0, 300.0, Align2::LEFT_CENTER, &tx("MEDALLAS", "BADGES"), bcb(), 28.0, 0.0, N);
                text(app, l, 1770.0, 304.0, Align2::RIGHT_CENTER, &format!("{} {}", u.badge_count, tx("DESBLOQUEADAS", "UNLOCKED")), mono(), 11.0, 4.0, G4);
                if u.badges.is_empty() {
                    text(app, l, 1280.0, 400.0, Align2::LEFT_CENTER, &tx("Juega para conseguir las primeras.", "Play to earn your first ones."), inter(), 18.0, 0.0, G3);
                }
                for (i, (id, name, tier, tiers)) in u.badges.iter().take(8).enumerate() {
                    let ba = ((el - 1.8 - i as f32 * 0.12) / 0.3).clamp(0.0, 1.0);
                    if ba <= 0.0 {
                        break;
                    }
                    let cx = 1330.0 + (i % 4) as f32 * 128.0;
                    let cyy = 400.0 + (i / 4) as f32 * 150.0;
                    medalla::draw(app, l, &self.atlas, l.p(cx, cyy), 76.0 * (0.6 + 0.4 * ease(ba)), id, name, *tier, *tiers);
                    let clip = app.with_clip_rect(l.r(cx - 62.0, cyy + 40.0, 124.0, 40.0));
                    text(&clip, l, cx, cyy + 56.0, Align2::CENTER_CENTER, name, bcb(), 14.0, 0.0, N);
                }
            }
            if el < 4.0 {
                ctx.request_repaint();
            }
        }
        // (no se puede salir hasta que estén las estadísticas y se hayan visto)
        if u.waiting || el < 3.0 {
            return None;
        }
        let (rb, _) = button(ui, app, l, 790.0, 880.0, &tx("ENTRAR A BRIDGE;GATE [ENTER]", "ENTER BRIDGE;GATE [ENTER]"), true, 26.0, "des_ok");
        text(app, l, 790.0, 950.0, Align2::LEFT_CENTER, &tx("LO QUE CONECTES MÁS TARDE TAMBIÉN SUMARÁ", "WHAT YOU CONNECT LATER WILL ADD UP TOO"), mono(), 11.0, 4.0, G4);
        if rb.clicked() || ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape)) {
            return Some(Action::Enter);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        None
    }
}

impl Cuentas {
    /// Mientras llegan las estadísticas: cada cuenta en su placa leyéndose, un contador de XP que
    /// baraja cifras, una barra a rayas que avanza y consejos que van cambiando.
    fn waiting_ui(&self, app: &Painter, l: &Lienzo, el: f32, cards: &[Card]) {
        let ctx = app.ctx().clone();
        let rm = reduce_motion();
        let tt = if rm { 1.0 } else { el };
        // título grande con golpe de entrada
        let a = ease((tt / 0.4).clamp(0.0, 1.0));
        text(app, l, 960.0, 300.0 - 30.0 * (1.0 - a), Align2::CENTER_CENTER, &tx("SUMANDO TU HISTORIAL", "ADDING UP YOUR HISTORY"), bcb(), 64.0, 2.0, Color32::from_white_alpha((255.0 * a) as u8));
        // contador que baraja cifras
        let mut seed = (tt * 14.0) as u64;
        let digits: String = (0..7u64).map(|i| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407 + i);
            if i == 3 { '.' } else { char::from(b'0' + ((seed >> 33) % 10) as u8) }
        }).collect();
        let xr = l.r(760.0, 352.0, 400.0, 92.0);
        app.add(Shape::convex_polygon(skew_quad(xr, -6.0).iter().map(|v| *v + l.v(8.0, 8.0)).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(skew_quad(xr, -6.0).to_vec(), B, Stroke::NONE));
        text(app, l, 790.0, 398.0, Align2::LEFT_CENTER, "XP", mono(), 16.0, 4.0, G3);
        text(app, l, 1130.0, 398.0, Align2::RIGHT_CENTER, &digits, bcb(), 64.0, 0.0, N);
        // placas de las cuentas que se leen
        let list: Vec<&Card> = cards.iter().filter(|c| c.found).collect();
        let n = list.len().max(1) as f32;
        let (w, gap) = (300.0, 20.0);
        let x0 = 960.0 - (n * w + (n - 1.0) * gap) / 2.0;
        for (i, c) in list.iter().enumerate() {
            let a = ease(((tt - 0.25 - i as f32 * 0.1) / 0.35).clamp(0.0, 1.0));
            let x = x0 + i as f32 * (w + gap);
            let y = 520.0 + 40.0 * (1.0 - a);
            let r = l.r(x, y, w, 120.0);
            let q = skew_quad(r, -4.0).to_vec();
            app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(8.0, 8.0)).collect(), G3, Stroke::NONE));
            app.add(Shape::convex_polygon(q, Color32::from_rgb(0x12, 0x12, 0x15), l.stroke(2.0, B)));
            // barrido de lectura
            let clip = app.with_clip_rect(r.intersect(app.clip_rect()));
            let sx = ((tt * 0.8 + i as f32 * 0.37) % 1.4) - 0.2;
            let bx = r.left() + r.width() * sx;
            clip.add(Shape::convex_polygon(vec![pos2(bx - l.s(60.0), r.bottom()), pos2(bx - l.s(20.0), r.top()), pos2(bx + l.s(10.0), r.top()), pos2(bx - l.s(30.0), r.bottom())], Color32::from_white_alpha(28), Stroke::NONE));
            let ir = l.r(x + 22.0, y + 20.0, 46.0, 46.0);
            app.rect_filled(ir, 0.0, B);
            plat_logo(&ctx, app, ir.shrink(l.s(4.0)), &c.name, false);
            text(app, l, x + 82.0, y + 34.0, Align2::LEFT_CENTER, &c.name.to_uppercase(), bcb(), 24.0, 0.0, B);
            let clip2 = app.with_clip_rect(l.r(x + 80.0, y + 44.0, w - 100.0, 30.0));
            text(&clip2, l, x + 82.0, y + 58.0, Align2::LEFT_CENTER, &c.user, inter(), 15.0, 0.0, G5);
            let dots = ".".repeat(1 + ((tt * 3.0) as usize + i) % 3);
            let lab = if c.linked { tx("LEYENDO LOGROS Y HORAS", "READING ACHIEVEMENTS AND HOURS") } else { tx("LEYENDO TUS JUEGOS", "READING YOUR GAMES") };
            text(app, l, x + 24.0, y + 96.0, Align2::LEFT_CENTER, &format!("{lab}{dots}"), mono(), 11.0, 3.0, G4);
        }
        // barra a rayas que avanza (no se sabe cuánto falta)
        let br = l.r(560.0, 712.0, 800.0, 22.0);
        app.add(Shape::convex_polygon(skew_quad(br, -10.0).to_vec(), Color32::from_rgb(0x12, 0x12, 0x15), l.stroke(2.0, B)));
        let clip = app.with_clip_rect(br.shrink(l.s(3.0)).intersect(app.clip_rect()));
        let off = (tt * 90.0) % 36.0;
        for k in -2..26 {
            let x = br.left() + l.s(k as f32 * 36.0 + off);
            clip.add(Shape::convex_polygon(vec![pos2(x, br.bottom()), pos2(x + l.s(14.0), br.top()), pos2(x + l.s(30.0), br.top()), pos2(x + l.s(16.0), br.bottom())], B, Stroke::NONE));
        }
        // consejos
        let tips = [
            tx("Las horas de Steam y de este PC suman XP.", "Hours on Steam and on this PC add XP."),
            tx("Cada logro de RetroAchievements cuenta.", "Every RetroAchievements achievement counts."),
            tx("Las medallas de saga salen por los juegos que tienes.", "Series badges come from the games you own."),
            tx("Lo que conectes más tarde también sumará.", "Whatever you connect later will add up too."),
        ];
        let ti = (tt / 3.5) as usize % tips.len();
        let fa = (((tt % 3.5) / 0.3).min(1.0)).min(((3.5 - tt % 3.5) / 0.3).min(1.0));
        text(app, l, 960.0, 790.0, Align2::CENTER_CENTER, &tips[ti], inter(), 19.0, 0.0, Color32::from_white_alpha((200.0 * fa.clamp(0.0, 1.0)) as u8));
        text(app, l, 960.0, 840.0, Align2::CENTER_CENTER, &tx("STEAM Y RETROACHIEVEMENTS TARDAN UNOS SEGUNDOS EN RESPONDER", "STEAM AND RETROACHIEVEMENTS TAKE A FEW SECONDS TO ANSWER"), mono(), 11.0, 4.0, G4);
    }
}

/// Sonido de una medalla según su nivel (las de un solo nivel suenan a oro).
pub fn medal_sound(tier: u8, tiers: u8) -> &'static str {
    if tiers <= 1 {
        return "medalla_oro";
    }
    match tier {
        0 | 1 => "medalla_bronce",
        2 => "medalla_plata",
        _ => "medalla_oro",
    }
}
