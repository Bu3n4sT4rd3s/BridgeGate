//! W · Avisos (prototipo `w_avisos.html`): panel a la derecha sobre el inicio oscurecido; pestañas
//! TODOS / PETICIONES / PARTIDA / SISTEMA, tarjetas con sus botones y «MARCAR TODO COMO LEÍDO [M]».

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Item {
    pub key: String,
    /// 0 peticiones · 1 partida · 2 sistema
    pub group: u8,
    pub tag: String,
    pub title: String,
    pub body: String,
    pub unread: bool,
    /// (texto, id) — el primero es el principal (Enter)
    pub buttons: Vec<(String, String)>,
}

pub struct Data {
    pub items: Vec<Item>,
    pub msg: Option<(String, bool)>,
}

pub enum Action {
    Back,
    MarkAll,
    /// Ver las notas de versión.
    Notes,
    Button(String, String),
}

pub struct Avisos {
    enter: Anim,
    tab: usize,
    sel: usize,
    bsel: usize,
    logo: Option<egui::TextureHandle>,
    /// Cuándo apareció cada aviso (entrada), los que se acaban de ir (salida) y el timbre.
    seen: std::collections::HashMap<String, std::time::Instant>,
    last: Vec<(String, String, String, String, f32, f32, f32)>,
    ghosts: Vec<((String, String, String, String, f32, f32, f32), std::time::Instant)>,
    unread_prev: Option<usize>,
    ring_at: Option<std::time::Instant>,
    last_n: usize,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Avisos {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.35), tab: 0, sel: 0, bsel: 0, logo, seen: Default::default(), last: Vec::new(), ghosts: Vec::new(), unread_prev: None, ring_at: None, last_n: 0 }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let shown: Vec<&Item> = d.items.iter().filter(|i| self.tab == 0 || i.group as usize + 1 == self.tab).collect();
        let n = shown.len();
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
        let unread = d.items.iter().filter(|i| i.unread).count();
        let el_open = self.enter.start.elapsed().as_secs_f32();
        if input {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let t = k(Key::E) - k(Key::Q);
            if t != 0 {
                self.tab = (self.tab as isize + t).rem_euclid(4) as usize;
                self.sel = 0;
                self.bsel = 0;
                trans::tab(&ctx);
            }
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp) + scroll_steps(&ctx, "p5_avisos") as isize;
            if mv != 0 && n > 0 {
                let s = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
                if s != self.sel {
                    self.sel = s;
                    self.bsel = 0;
                    sfx::nav("mover");
                }
            }
            if let Some(it) = shown.get(self.sel) {
                let h = k(Key::ArrowRight) - k(Key::ArrowLeft);
                if h != 0 && !it.buttons.is_empty() {
                    self.bsel = (self.bsel as isize + h).clamp(0, it.buttons.len() as isize - 1) as usize;
                    sfx::nav("mover");
                }
                if k(Key::Enter) > 0 {
                    if let Some(b) = it.buttons.get(self.bsel) {
                        act = Some(Action::Button(it.key.clone(), b.1.clone()));
                        sfx::play("confirmar");
                    }
                }
            }
            if k(Key::M) > 0 {
                act = Some(Action::MarkAll);
            }
            // (V abre y cierra)
            if k(Key::V) > 0 && el_open > 0.3 {
                act = Some(Action::Back);
            }
            if k(Key::N) > 0 {
                act = Some(Action::Notes);
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.35).clamp(0.0, 1.0)) };
        // el Inicio queda detrás, oscurecido
        app.rect_filled(app_rect(&l), 0.0, Color32::from_black_alpha((205.0 * t) as u8));
        // (la barra de arriba es la de avisos: tapa la del Inicio)
        app.rect_filled(l.r(60.0, 60.0, 1800.0, 62.0), 0.0, Color32::from_rgb(0x0B, 0x0B, 0x0C));
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx(&format!("avisos :: {unread} sin leer"), &format!("notices :: {unread} unread")), notices: unread, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // (otra vez AVISOS de la barra: se cierra)
        if clicks.notices && input && el > 0.3 {
            // (y que la App no lo tome como «abrir» en este mismo fotograma)
            let _ = hud_notices_clicked();
            act = Some(Action::Back);
        }
        let off = 900.0 * (1.0 - t);
        let px = 1010.0 + off;
        // clic fuera del panel (en el Inicio oscurecido de la izquierda): se cierra
        if input && el > 0.3 {
            if let Some(q) = ctx.input(|i| if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None }) {
                let d = l.inv(q);
                // (borde izquierdo del panel inclinado a esa altura)
                let edge = px + 14.0 - (d.y - 116.0) / (1040.0 - 116.0) * 120.0;
                if d.y > 122.0 && d.x < edge - 10.0 && d.x > 60.0 {
                    act = Some(Action::Back);
                }
            }
        }
        let panel = [l.p(px + 14.0, 116.0), l.p(1900.0, 116.0), l.p(1900.0, 1040.0), l.p(px - 106.0, 1040.0)];
        geom::fill(&app, &panel, Color32::from_rgb(0x0B, 0x0B, 0x0D));
        app.line_segment([panel[0], panel[3]], l.stroke(4.0, B));
        // cabecera
        // timbre al llegar uno nuevo (w_avisos «ring», 800 ms)
        if self.unread_prev.is_some_and(|u| unread > u) {
            self.ring_at = Some(std::time::Instant::now());
        }
        self.unread_prev = Some(unread);
        let rk = self.ring_at.map(|t0| t0.elapsed().as_secs_f32() / 0.8).unwrap_or(1.0);
        let ang = if rk < 1.0 && !reduce_motion() {
            ctx.request_repaint();
            let deg = if rk < 0.2 { 18.0 * rk / 0.2 } else if rk < 0.4 { 18.0 - 32.0 * (rk - 0.2) / 0.2 } else { -14.0 * (1.0 - (rk - 0.4) / 0.6) };
            deg.to_radians()
        } else {
            0.0
        };
        let br = l.r(px + 44.0, 142.0, 66.0, 30.0);
        let rot = egui::emath::Rot2::from_angle(ang);
        app.add(Shape::convex_polygon(skew_quad(br, -10.0).iter().map(|v| br.center() + rot * (*v - br.center())).collect(), B, Stroke::NONE));
        text_rot(&app, br.center(), galley(&app, &l, &unread.to_string(), bcb(), 22.0, 0.0, N), ang.to_degrees(), N);
        let tw = text(&app, &l, px + 124.0, 152.0, Align2::LEFT_CENTER, &tx("AVISOS", "NOTICES"), inter(), 64.0, -3.0, B);
        text(&app, &l, l.inv(tw.right_center()).x + 18.0, 168.0, Align2::LEFT_CENTER, &tx(&format!("{} AVISOS · {unread} SIN LEER", d.items.len()), &format!("{} NOTICES · {unread} UNREAD", d.items.len())), mono(), 13.0, 4.0, G4);
        // pestañas
        let names = [tx("TODOS", "ALL"), tx("PETICIONES", "REQUESTS"), tx("PARTIDA", "SESSION"), tx("SISTEMA", "SYSTEM")];
        let mut x = px + 30.0;
        for (i, nm) in names.iter().enumerate() {
            let c = if i == 0 { d.items.len() } else { d.items.iter().filter(|it| it.group as usize + 1 == i).count() };
            let on = i == self.tab;
            let g = galley(&app, &l, nm, bcb(), 19.0, 0.0, if on { N } else { G5 });
            let w = g.size().x / l.scale + 44.0;
            let r = l.r(x, 204.0, w, 30.0);
            let q = skew_quad(r, -8.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q, l.stroke(1.5, G3)));
            }
            app.galley(pos2(r.left() + l.s(16.0), r.center().y - g.size().y / 2.0), g, N);
            text(&app, &l, x + w - 16.0, 224.0, Align2::LEFT_CENTER, &c.to_string(), mono(), 11.0, 0.0, if on { G3 } else { G4 });
            if ui.interact(r, ui.id().with(("av_tab", i)), egui::Sense::click()).clicked() && input {
                self.tab = i;
                self.sel = 0;
                trans::tab(&ctx);
            }
            x += w + 8.0;
        }
        // «ACTUALIZACIONES» y «TODO LEÍDO»: a la altura de las pestañas, pegados a la derecha
        // (con su mismo aspecto, en blanco; si no caben, la letra baja un poco)
        let labs = [tx("ACTUALIZACIONES [N]", "UPDATES [N]"), tx("TODO LEÍDO [M]", "ALL READ [M]")];
        // (borde derecho: el de las tarjetas)
        let room = 1800.0 - (x + 16.0);
        let width_at = |fs: f32| labs.iter().map(|t| galley(&app, &l, t, bcb(), fs, 0.0, B).size().x / l.scale + 32.0).sum::<f32>() + 8.0;
        let mut fs = 19.0;
        while fs > 14.0 && width_at(fs) > room {
            fs -= 0.5;
        }
        let mut bx = 1800.0;
        for (i, t) in labs.iter().enumerate().rev() {
            let w = galley(&app, &l, t, bcb(), fs, 0.0, B).size().x / l.scale + 32.0;
            bx -= w;
            let r = l.r(bx, 204.0, w, 30.0);
            let resp = ui.interact(r, ui.id().with(("av_btn", i)), egui::Sense::click());
            let on = resp.hovered();
            let q = skew_quad(r, -8.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            } else {
                app.add(Shape::closed_line(q, l.stroke(2.0, B)));
            }
            let g = galley(&app, &l, t, bcb(), fs, 0.0, if on { N } else { B });
            app.galley(r.center() - g.size() / 2.0, g, N);
            if resp.clicked() && input {
                act = Some(if i == 0 { Action::Notes } else { Action::MarkAll });
            }
            bx -= 8.0;
        }
        if let Some((m, err)) = &d.msg {
            text(&app, &l, 1800.0, 252.0, Align2::RIGHT_CENTER, m, inter(), 15.0, 0.0, if *err { B } else { G5 });
        }
        if n == 0 {
            text(&app, &l, px + 40.0, 300.0, Align2::LEFT_CENTER, &tx("Nada pendiente.", "Nothing pending."), inter(), 22.0, 0.0, G4);
        }
        // tarjetas
        let first = self.sel.saturating_sub(3);
        let mut y = 268.0;
        let clip = app.with_clip_rect(l.r(0.0, 250.0, 1920.0, 790.0).intersect(app.clip_rect()));
        let mut last_unread: Option<bool> = None;
        let now = std::time::Instant::now();
        let fresh = self.seen.is_empty();
        let mut drawn = Vec::new();
        for (i, it) in shown.iter().enumerate().skip(first) {
            if y > 1040.0 {
                break;
            }
            if last_unread != Some(it.unread) {
                last_unread = Some(it.unread);
                let lx = px + 30.0 - (y - 268.0) * 0.12;
                text(&clip, &l, lx, y, Align2::LEFT_CENTER, &if it.unread { tx("NUEVOS", "NEW") } else { tx("VISTOS", "SEEN") }, mono(), 13.0, 4.0, G4);
                clip.line_segment([l.p(lx + 90.0, y), l.p(1830.0, y)], l.stroke(1.0, G3));
                y += 18.0;
            }
            let on = i == self.sel;
            let has_b = !it.buttons.is_empty();
            let h = if has_b { 136.0 } else { 92.0 };
            // entrada: desde la derecha, escalonada (500 ms)
            let t0 = *self.seen.entry(it.key.clone()).or_insert(if fresh { now + std::time::Duration::from_millis(((i - first) as u64) * 50) } else { now });
            let ea = if reduce_motion() { 1.0 } else { (now.saturating_duration_since(t0).as_secs_f32() / 0.5).clamp(0.0, 1.0) };
            if ea < 1.0 {
                ctx.request_repaint();
            }
            let x0 = px + 4.0 - (y - 268.0) * 0.12 + if on { -20.0 } else { 0.0 } + 80.0 * (1.0 - ease(ea));
            drawn.push((it.key.clone(), it.tag.clone(), it.title.clone(), it.body.clone(), x0, y, h));
            // (opacidad 0 → 1 con la entrada: se tapa con el fondo del panel)
            let veil = 1.0 - ease(ea);
            let cr = [l.p(x0, y), l.p(1800.0, y), l.p(1792.0, y + h), l.p(x0 - 6.0, y + h)];
            if on {
                geom::fill(&clip, &cr.map(|v| v + l.v(10.0, 10.0)), G3);
            }
            geom::fill(&clip, &cr, if on { B } else { Color32::from_rgb(0x17, 0x17, 0x1A) });
            clip.rect_filled(egui::Rect::from_min_max(cr[0], cr[3] + l.v(5.0, 0.0)), 0.0, if on { N } else { B });
            if it.unread {
                let c = l.p(x0 - 16.0, y + 20.0);
                clip.add(Shape::convex_polygon(vec![c + l.v(0.0, -8.0), c + l.v(8.0, 0.0), c + l.v(0.0, 8.0), c + l.v(-8.0, 0.0)], B, Stroke::NONE));
            }
            let fg = if on { N } else { B };
            let g = galley(&clip, &l, &it.tag, bcb(), 13.0, 1.0, if on { B } else { N });
            let tr = l.r(x0 + 26.0, y + 12.0, g.size().x / l.scale + 16.0, 20.0);
            clip.rect_filled(tr, 0.0, if on { N } else { B });
            clip.galley(tr.center() - g.size() / 2.0, g, N);
            text(&clip, &l, x0 + 28.0, y + 47.0, Align2::LEFT_CENTER, &it.title, bcb(), 26.0, 0.0, fg);
            let bclip = clip.with_clip_rect(l.r(x0, y, 1780.0 - x0, h).intersect(clip.clip_rect()));
            text(&bclip, &l, x0 + 28.0, y + 75.0, Align2::LEFT_CENTER, &it.body, inter(), 17.0, 0.0, if on { G3 } else { G5 });
            // (la tarjeta, antes que sus botones: si no, quedaba encima y se tragaba el clic de «CERRAR»)
            let rr = egui::Rect::from_min_max(cr[0], cr[2]);
            if ui.interact(rr, ui.id().with(("av_it", i)), egui::Sense::click()).clicked() && input && !on {
                self.sel = i;
                self.bsel = 0;
                sfx::nav("mover");
            }
            let mut bx = x0 + 26.0;
            for (bi, (lab, id)) in it.buttons.iter().enumerate() {
                let main = on && bi == self.bsel;
                let (rb, w) = if on { button_light(ui, &clip, &l, bx, y + 98.0, lab, main, 17.0, &format!("av_b{i}_{bi}")) } else { button(ui, &clip, &l, bx, y + 98.0, lab, bi == 0, 17.0, ("av_b", i, bi)) };
                if rb.clicked() && input {
                    act = Some(Action::Button(it.key.clone(), id.clone()));
                }
                bx += w + 12.0;
            }
            if veil > 0.0 {
                geom::fill(&clip, &[l.p(x0 - 30.0, y - 4.0), l.p(1830.0, y - 4.0), l.p(1830.0, y + h + 12.0), l.p(x0 - 36.0, y + h + 12.0)], Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, (255.0 * veil) as u8));
            }
            y += h + 16.0;
        }
        // salida: los que se acaban de ir se van a la derecha girando (450 ms)
        for old in std::mem::take(&mut self.last) {
            if !drawn.iter().any(|d| d.0 == old.0) && shown.len() < self.last_n {
                self.ghosts.push((old, now));
            }
        }
        self.last_n = shown.len();
        self.last = drawn;
        self.ghosts.retain(|(_, t0)| t0.elapsed().as_secs_f32() < 0.45);
        for ((_, tag, title, body, x0, y, h), t0) in &self.ghosts {
            let k = ease(t0.elapsed().as_secs_f32() / 0.45);
            let a = 1.0 - k;
            let (x0, y, h) = (*x0 + 300.0 * k, *y, *h);
            let c = l.p(x0 + 400.0, y + h / 2.0);
            let rot = egui::emath::Rot2::from_angle(4f32.to_radians() * k);
            let cr: Vec<Pos2> = [l.p(x0, y), l.p(1800.0, y), l.p(1792.0, y + h), l.p(x0 - 6.0, y + h)].iter().map(|v| c + rot * (*v - c)).collect();
            geom::fill(&clip, &cr, Color32::from_rgba_unmultiplied(0x17, 0x17, 0x1A, (255.0 * a) as u8));
            text(&clip, &l, x0 + 28.0, y + 22.0, Align2::LEFT_CENTER, tag, bcb(), 13.0, 1.0, G4.gamma_multiply(a));
            text(&clip, &l, x0 + 28.0, y + 48.0, Align2::LEFT_CENTER, title, bcb(), 26.0, 0.0, B.gamma_multiply(a));
            text(&clip, &l, x0 + 28.0, y + 74.0, Align2::LEFT_CENTER, body, inter(), 17.0, 0.0, G5.gamma_multiply(a));
            ctx.request_repaint();
        }
        text_fit(&app, &l, px - 60.0, 1012.0, Align2::LEFT_CENTER, &tx("↑↓ AVISO · ← → BOTÓN · ENTER · Q E FILTRO · N ACTUALIZACIONES · ESC CERRAR", "↑↓ NOTICE · ← → BUTTON · ENTER · Q E FILTER · N UPDATES · ESC CLOSE"), mono(), 12.0, 4.0, G4, 1830.0 - (px - 60.0));
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) && input {
            act = Some(Action::Back);
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        act
    }
}
