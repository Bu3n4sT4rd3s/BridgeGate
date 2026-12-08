//! Perfil › Medallas y rangos (prototipo `zm_medallas.html`): rejilla por familias a la izquierda
//! y la ficha de la elegida en una hoja blanca a la derecha. Pestaña RANGOS con los 9 emblemas.

use super::medalla::{self, Atlas, FAMILIES};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Badge {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub tier: u8,
    pub tiers: u8,
    pub value: u64,
    pub next: Option<u64>,
    pub unit: String,
}

pub struct Data {
    pub badges: Vec<Badge>,
    pub level: u64,
    pub rank: usize,
    pub notices: usize,
    pub mine: bool,
    pub who: String,
    /// Medallas fijadas en el expositor del perfil.
    pub pinned: Vec<String>,
}

pub const RANKS: [(&str, u64); 9] = [("COJO", 1), ("ALGO ES ALGO", 5), ("NI TAN MAL", 10), ("LE SABES", 20), ("BASADO", 30), ("GAYMER", 45), ("AGARRA LA PALA", 60), ("MADRE EL BICHO", 80), ("NADA MÁS QUE VER", 100)];

/// Descripción de cada rango (en broma, a juego con el nombre).
const RANK_JOKES: [(&str, &str); 9] = [
    ("Acabas de llegar y ya se te nota. Tranqui, todos empezamos pulsando el botón equivocado.", "You just got here and it shows. Relax, we all started by pressing the wrong button."),
    ("No es mucho, pero es trabajo honrado. Tu madre está orgullosa. Más o menos.", "It's not much, but it's honest work. Your mum is proud. Sort of."),
    ("Ya no das pena. Tampoco das miedo, pero vamos avanzando.", "You're no longer embarrassing. Not scary either, but we're getting there."),
    ("Se te ve suelto. Ya explicas los controles a otros como si los hubieras inventado tú.", "You look comfortable. You explain the controls to others as if you invented them."),
    ("Opiniones fuertes, horas fuertes. Tu mando ha visto cosas.", "Strong opinions, strong hours. Your controller has seen things."),
    ("Silla con luces, auriculares con luces y probablemente un ventilador con luces.", "RGB chair, RGB headset and probably an RGB fan."),
    ("Toca trabajar… pero antes otra partida. Bueno, dos. Esa pala no se va a agarrar sola.", "Time to work… but one more game first. Fine, two. That shovel won't grab itself."),
    ("Lo tuyo ya es de estudio. Lo hemos perdido: ya solo sale de casa para comprar mandos nuevos.", "You're a case study now. We've lost them: they only go out to buy new controllers."),
    ("Has visto todo lo que había que ver. Toca salir a que te dé el sol. O no.", "You've seen everything there is to see. Time to touch grass. Or not."),
];

pub struct Medallas {
    enter: Anim,
    pub tab: usize,
    sel: usize,
    rsel: usize,
    sel_at: Anim,
    /// Medalla de la ficha el fotograma anterior (para el sonido al revelarla).
    last_id: Option<String>,
    /// Medalla que fijar o quitar del expositor del perfil (lo recoge quien llama).
    pub pin: Option<String>,
    /// Medalla que elegir al entrar (desde el perfil).
    pub focus: Option<String>,
    scroll: f32,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

const PER_ROW: usize = 10;

impl Medallas {
    pub fn new(ctx: &egui::Context, rank: usize) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), tab: 0, sel: 0, rsel: rank.saturating_sub(1), sel_at: Anim::new(0.6), scroll: 0.0, logo, last_id: None, pin: None, focus: None }
    }

    /// Devuelve true para volver al perfil.
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, atlas: &Atlas, input: bool) -> bool {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut back = false;
        sfx::keys(&ctx);
        // las secretas (sagas sin conseguir) no se ven
        let shown: Vec<&Badge> = d.badges.iter().filter(|b| !(medalla::family(&b.id) == 5 && b.tier == 0)).collect();
        let secret = d.badges.len() - shown.len();
        // filas por familia: (familia, índices en `shown`)
        let mut fams: Vec<(usize, Vec<usize>)> = Vec::new();
        for f in 0..6 {
            let v: Vec<usize> = shown.iter().enumerate().filter(|(_, b)| medalla::family(&b.id) == f).map(|(i, _)| i).collect();
            if !v.is_empty() || f == 5 {
                fams.push((f, v));
            }
        }
        let order: Vec<usize> = fams.iter().flat_map(|(_, v)| v.iter().copied()).collect();
        if let Some(id) = self.focus.take() {
            if let Some(s) = order.iter().position(|i| shown[*i].id == id) {
                self.tab = 0;
                self.sel = s;
                self.sel_at = Anim::new(0.6);
            }
        }
        if self.sel >= order.len() {
            self.sel = 0;
        }
        if input && !ctx.text_edit_focused() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            if k(Key::Q) + k(Key::E) + k(Key::Tab) > 0 {
                self.tab = 1 - self.tab;
                trans::tab(&ctx);
            }
            let st = scroll_steps(&ctx, "p5_medallas") as isize;
            if self.tab == 0 && !order.is_empty() {
                // posición (familia, columna) para subir y bajar de fila
                let pos = |s: usize| -> (usize, usize, usize) {
                    let mut acc = 0;
                    for (fi, (_, v)) in fams.iter().enumerate() {
                        if s < acc + v.len() {
                            let j = s - acc;
                            return (fi, j / PER_ROW, j % PER_ROW);
                        }
                        acc += v.len();
                    }
                    (0, 0, 0)
                };
                let start = |fi: usize| fams[..fi].iter().map(|(_, v)| v.len()).sum::<usize>();
                let mut s = self.sel as isize + k(Key::ArrowRight) - k(Key::ArrowLeft);
                let dv = k(Key::ArrowDown) - k(Key::ArrowUp) + st.signum();
                if dv != 0 {
                    let (fi, r, c) = pos(self.sel);
                    let rows = |fi: usize| fams[fi].1.len().div_ceil(PER_ROW);
                    let (mut nf, mut nr) = (fi as isize, r as isize + dv);
                    if nr < 0 {
                        nf -= 1;
                        while nf >= 0 && fams[nf as usize].1.is_empty() {
                            nf -= 1;
                        }
                        nr = if nf >= 0 { rows(nf as usize) as isize - 1 } else { 0 };
                    } else if nr as usize >= rows(fi) {
                        nf += 1;
                        while (nf as usize) < fams.len() && fams[nf as usize].1.is_empty() {
                            nf += 1;
                        }
                        nr = 0;
                    }
                    if nf >= 0 && (nf as usize) < fams.len() {
                        let n = fams[nf as usize].1.len();
                        s = (start(nf as usize) + (nr as usize * PER_ROW + c).min(n.saturating_sub(1))) as isize;
                    }
                }
                let s = s.clamp(0, order.len() as isize - 1) as usize;
                if s != self.sel {
                    self.sel = s;
                    self.sel_at = Anim::new(0.6);
                    sfx::nav("mover");
                }
            } else if self.tab == 1 {
                let s = (self.rsel as isize + k(Key::ArrowRight) - k(Key::ArrowLeft) + 3 * (k(Key::ArrowDown) - k(Key::ArrowUp)) + st.signum()).clamp(0, 8) as usize;
                if s != self.rsel {
                    self.rsel = s;
                    self.sel_at = Anim::new(0.6);
                    sfx::nav("mover");
                }
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                back = true;
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &if d.mine { tx("perfil :: medallas", "profile :: badges") } else { format!("{} :: {}", d.who.to_lowercase(), tx("medallas", "badges")) }, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let got = d.badges.iter().filter(|b| b.tier > 0).count();
        text(&app, &l, 124.0, 172.0, Align2::LEFT_CENTER, &if self.tab == 0 { tx("MEDALLAS", "BADGES") } else { tx("RANGOS", "RANKS") }, bc(), 72.0, 0.0, B);
        let sub = if self.tab == 0 { tx(&format!("{got} DE {} · 6 FAMILIAS · BRONCE / PLATA / ORO", shown.len()), &format!("{got} OF {} · 6 FAMILIES · BRONZE / SILVER / GOLD", shown.len())) } else { tx(&format!("9 RANGOS · NIVEL {}", d.level), &format!("9 RANKS · LEVEL {}", d.level)) };
        text(&app, &l, 124.0, 216.0, Align2::LEFT_CENTER, &sub, mono(), 14.0, 5.0, G4);
        if let Some(i) = tabs(ui, &app, &l, 124.0, 238.0, &[&tx("MEDALLAS", "BADGES"), &tx("RANGOS", "RANKS")], self.tab) {
            self.tab = i;
            trans::tab(&ctx);
        }

        // hoja blanca de la derecha
        let sx = 1230.0 + 400.0 * (1.0 - t);
        let sheet = [l.p(sx, 198.0), l.p(sx + 594.0, 210.0), l.p(sx + 578.0, 1040.0), l.p(sx - 16.0, 1040.0)];
        geom::fill(&app, &sheet.map(|v| v + l.v(-16.0, 16.0)), G3);
        geom::fill(&app, &sheet, B);

        if self.tab == 0 {
            // rejilla con desplazamiento
            let mut y = 300.0;
            let mut tops = Vec::new();
            let mut sel_y = 0.0;
            for (f, v) in &fams {
                tops.push(y);
                y += 40.0;
                for (j, _) in v.iter().enumerate() {
                    let idx = order.iter().position(|o| *o == v[j]).unwrap_or(0);
                    if idx == self.sel {
                        sel_y = y + (j / PER_ROW) as f32 * 122.0;
                    }
                }
                y += v.len().div_ceil(PER_ROW).max(if *f == 5 { 1 } else { 0 }) as f32 * 122.0 + 14.0;
            }
            let total = y - 300.0;
            let view = 640.0;
            let mut target = self.scroll;
            if sel_y - 300.0 - target > view - 150.0 {
                target = sel_y - 300.0 - view + 150.0;
            }
            if sel_y - 300.0 - target < 40.0 {
                target = (sel_y - 300.0 - 40.0).max(0.0);
            }
            target = target.clamp(0.0, (total - view).max(0.0));
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            self.scroll += (target - self.scroll) * if reduce_motion() { 1.0 } else { 1.0 - (-dt * 14.0).exp() };
            if (target - self.scroll).abs() > 0.3 {
                ctx.request_repaint();
            }
            let clip = app.with_clip_rect(l.r(100.0, 286.0, 1110.0, 664.0).intersect(app.clip_rect()));
            for (fi, (f, v)) in fams.iter().enumerate() {
                let fy = tops[fi] - self.scroll;
                let (k, n_es, n_en, s_es, s_en) = FAMILIES[*f];
                let _ = k;
                let g = text(&clip, &l, 124.0, fy + 8.0, Align2::LEFT_CENTER, if en() { n_en } else { n_es }, bc(), 26.0, 0.0, B);
                let extra = if *f == 5 { tx(&format!(" · {secret} SIN DESCUBRIR"), &format!(" · {secret} UNDISCOVERED")) } else { String::new() };
                text(&clip, &l, l.inv(g.right_center()).x + 12.0, fy + 10.0, Align2::LEFT_CENTER, &format!("{} {} · {}{extra}", v.len(), tx("MEDALLAS", "BADGES"), if en() { s_en } else { s_es }), mono(), 14.0, 4.0, G4);
                if v.is_empty() {
                    text(&clip, &l, 124.0, fy + 80.0, Align2::LEFT_CENTER, &tx("Juega a sagas conocidas para descubrirlas.", "Play well-known series to discover them."), inter(), 17.0, 0.0, G4);
                }
                for (j, bi) in v.iter().enumerate() {
                    let b = shown[*bi];
                    let cx = 163.0 + (j % PER_ROW) as f32 * 102.0;
                    let cy = fy + 82.0 + (j / PER_ROW) as f32 * 122.0;
                    if cy < 240.0 || cy > 1100.0 {
                        continue;
                    }
                    let idx = order.iter().position(|o| o == bi).unwrap_or(0);
                    medalla::draw(&clip, &l, atlas, l.p(cx, cy), 70.0, &b.id, &b.name, b.tier, b.tiers);
                    let lab = galley(&clip, &l, &b.name, bcb(), 13.0, 0.0, if b.tier > 0 { B } else { G4 });
                    let lw = lab.size().x;
                    clip.galley(l.p(cx, cy + 50.0) - vec2(lw.min(l.s(96.0)) / 2.0, 0.0), lab, B);
                    let r = l.r(cx - 48.0, cy - 48.0, 96.0, 116.0);
                    if idx == self.sel {
                        let a = self.sel_at.t();
                        brackets(&clip, &l, r.expand(l.s(6.0 * (1.0 - a))), 18.0, 3.0, B);
                    }
                    if ui.interact(r, ui.id().with(("md", bi)), egui::Sense::click()).clicked() {
                        self.sel = idx;
                        self.sel_at = Anim::new(0.6);
                        sfx::nav("mover");
                    }
                }
            }
            // degradado en los bordes de la lista, como en los formularios
            fade_edges(&app, &l, l.r(100.0, 286.0, 1110.0, 664.0), self.scroll > 1.0, total - self.scroll > view + 1.0);
            if total > view {
                let bh = view * view / total;
                let by = 300.0 + (view - bh) * (self.scroll / (total - view)).clamp(0.0, 1.0);
                app.rect_filled(l.r(1196.0, by, 4.0, bh), 0.0, G4);
            }
            // ficha
            if let Some(b) = order.get(self.sel).map(|i| shown[*i]) {
                let a = self.sel_at.t();
                if self.last_id.as_deref() != Some(b.id.as_str()) {
                    // revelar al ver una medalla conseguida (zm_medallas)
                    if self.last_id.is_some() && b.tier > 0 {
                        sfx::play_ex("revelar", 0.08, 1.0);
                    }
                    self.last_id = Some(b.id.clone());
                }
                let f = medalla::family(&b.id);
                let top = [l.p(sx, 198.0), l.p(sx + 594.0, 210.0), l.p(sx + 587.0, 540.0), l.p(sx - 6.0, 520.0)];
                super::perfil::stripes_poly(&app.with_clip_rect(Rect::from_points(&top)), &l, &top, Color32::from_rgb(0xDD, 0xDD, 0xDA), 40.0);
                if b.tier > 0 && (b.tiers <= 1 || b.tier >= 3) {
                    // halo de oro
                    let c = l.p(sx + 296.0, 380.0);
                    let rot = el * 0.3;
                    for i in 0..6 {
                        let ang = rot + i as f32 * std::f32::consts::TAU / 6.0;
                        let q = c + vec2(ang.cos(), ang.sin()) * l.s(150.0);
                        let d = l.s(10.0);
                        app.add(Shape::convex_polygon(vec![q + vec2(0.0, -d), q + vec2(d, 0.0), q + vec2(0.0, d), q + vec2(-d, 0.0)], N, Stroke::NONE));
                    }
                    let n = 40;
                    for i in 0..n {
                        if i % 2 == 0 {
                            let a0 = -rot + i as f32 / n as f32 * std::f32::consts::TAU;
                            let a1 = a0 + std::f32::consts::TAU / n as f32;
                            app.line_segment([c + vec2(a0.cos(), a0.sin()) * l.s(132.0), c + vec2(a1.cos(), a1.sin()) * l.s(132.0)], l.stroke(2.5, G4));
                        }
                    }
                    ctx.request_repaint();
                }
                // entrada de la ficha (600 ms: 0,6 → 1,08 → 1) y levitación (dlev, 2,8 s)
                let k = self.sel_at.start.elapsed().as_secs_f32() / 0.6;
                let sc = if reduce_motion() || k >= 1.0 { 1.0 } else if k < 0.7 { 0.6 + 0.48 * ease(k / 0.7) } else { 1.08 - 0.08 * ease((k - 0.7) / 0.3) };
                let lev = if reduce_motion() { 0.0 } else { -2.0 - 10.0 * (el * std::f32::consts::TAU / 2.8).sin() };
                medalla::draw_t(&app, &l, atlas, l.p(sx + 296.0, 380.0 + lev), 200.0 * sc, &b.id, &b.name, b.tier, b.tiers, Some(el));
                ctx.request_repaint();
                let (_, n_es, n_en, ..) = FAMILIES[f];
                let kind = if b.tiers <= 1 { tx("ÚNICA", "UNIQUE") } else { tx("3 NIVELES", "3 TIERS") };
                text(&app, &l, sx + 30.0, 560.0, Align2::LEFT_CENTER, &format!("// {} · {kind}", if en() { n_en } else { n_es }), mono(), 14.0, 4.0, G3);
                let gn = galley(&app, &l, &b.name, inter(), 44.0, -1.5, N);
                for k in 0..=3 {
                    app.galley(l.p(sx + 28.0 + 0.5 * k as f32, 576.0), gn.clone(), N);
                }
                let gd = egui::text::LayoutJob::simple(b.desc.clone(), l.font(inter(), 19.0), G3, l.s(530.0));
                let gd = app.layout_job(gd);
                let dh = gd.size().y / l.scale;
                app.galley(l.p(sx + 30.0, 640.0), gd, G3);
                let by = 660.0 + dh;
                let box_ = [l.p(sx + 26.0, by), l.p(sx + 552.0, by + 8.0), l.p(sx + 546.0, by + 76.0), l.p(sx + 20.0, by + 70.0)];
                geom::fill(&app, &box_, N);
                let (state, sub) = if b.tier == 0 {
                    (tx("SIN CONSEGUIR", "NOT EARNED"), b.next.map(|n| format!("{} / {n} {}", b.value, b.unit)).unwrap_or_default())
                } else if b.id == "dos_puntos_tres" {
                    (tx("CONSEGUIDA", "EARNED"), "1/1".to_string())
                } else if b.tiers <= 1 {
                    (tx("CONSEGUIDA", "EARNED"), tx("MEDALLA ÚNICA", "UNIQUE BADGE"))
                } else {
                    let tn = [tx("BRONCE", "BRONZE"), tx("PLATA", "SILVER"), tx("ORO", "GOLD")][b.tier.min(3) as usize - 1].clone();
                    (tx(&format!("CONSEGUIDA · {tn}"), &format!("EARNED · {tn}")), match b.next {
                        Some(n) => tx(&format!("SIGUIENTE NIVEL: {} / {n} {}", b.value, b.unit), &format!("NEXT TIER: {} / {n} {}", b.value, b.unit)),
                        None => tx("NIVEL MÁXIMO", "TOP TIER"),
                    })
                };
                text(&app, &l, sx + 44.0, by + 28.0, Align2::LEFT_CENTER, &state, bc(), 26.0, 0.0, B);
                text(&app, &l, sx + 44.0, by + 54.0, Align2::LEFT_CENTER, &sub.to_uppercase(), mono(), 12.0, 2.0, G5);
                if b.tier == 0 {
                    if let Some(n) = b.next {
                        progress(&app, l.r(sx + 330.0, by + 46.0, 190.0, 8.0), b.value as f32 / n.max(1) as f32, false);
                    }
                }
                // expositor del perfil: fijar o quitar (solo las mías y conseguidas)
                if d.mine && b.tier > 0 {
                    let on = d.pinned.iter().any(|p| *p == b.id);
                    let full = !on && d.pinned.len() >= 6;
                    let label = if on { tx("[F] QUITAR DEL PERFIL", "[F] REMOVE FROM PROFILE") } else if full { tx("EXPOSITOR LLENO · 6 / 6", "SHOWCASE FULL · 6 / 6") } else { tx("[F] FIJAR EN EL PERFIL", "[F] PIN TO PROFILE") };
                    let (r, w) = super::button(ui, &app, &l, sx + 26.0, by + 100.0, &label, true, 22.0, "fijar_medalla");
                    text(&app, &l, sx + 26.0 + w + 16.0, by + 117.0, Align2::LEFT_CENTER, &tx(&format!("EXPOSITOR · {} / 6", d.pinned.len()), &format!("SHOWCASE · {} / 6", d.pinned.len())), mono(), 12.0, 2.0, G4);
                    let key = input && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(Key::F) || i.key_pressed(Key::Enter)); // (Enter = A del mando)
                    if (r.clicked() || key) && !full {
                        self.pin = Some(b.id.clone());
                    }
                }
            }
        } else {
            // rangos: 3 × 3
            for i in 0..9 {
                let cx = 260.0 + (i % 3) as f32 * 320.0;
                let cy = 400.0 + (i / 3) as f32 * 220.0;
                let on = d.rank > i;
                let c = l.p(cx, cy);
                if on {
                    atlas.rank_anim(&app, &l, c, 185.0, i + 1, false, el - 0.3 - i as f32 * 0.08);
                } else {
                    app.circle_stroke(c, l.s(38.0), Stroke::new(l.s(3.0), G3));
                    text(&app, &l, cx, cy + 2.0, Align2::CENTER_CENTER, "?", bc(), 40.0, 0.0, G3);
                }
                text(&app, &l, cx, cy + 92.0, Align2::CENTER_CENTER, RANKS[i].0, bc(), 20.0, 0.0, if on { B } else { G4 });
                let r = l.r(cx - 120.0, cy - 90.0, 240.0, 200.0);
                if i == self.rsel {
                    brackets(&app, &l, r.shrink(l.s(10.0)), 20.0, 3.0, B);
                }
                if d.rank == i + 1 {
                    tag(&app, &l, cx + 50.0, cy - 80.0, &tx("ACTUAL", "CURRENT"), bc(), 16.0, 4.0, true, 2.0);
                }
                if ui.interact(r, ui.id().with(("rg", i)), egui::Sense::click()).clicked() {
                    self.rsel = i;
                    self.sel_at = Anim::new(0.6);
                }
            }
            let i = self.rsel;
            let on = d.rank > i;
            let top = [l.p(sx, 198.0), l.p(sx + 594.0, 210.0), l.p(sx + 586.0, 560.0), l.p(sx - 7.0, 540.0)];
            super::perfil::stripes_poly(&app.with_clip_rect(Rect::from_points(&top)), &l, &top, Color32::from_rgb(0xDD, 0xDD, 0xDA), 40.0);
            if on {
                atlas.rank_anim(&app, &l, l.p(sx + 296.0, 380.0), 350.0, i + 1, true, self.sel_at.start.elapsed().as_secs_f32());
            } else {
                app.circle_stroke(l.p(sx + 296.0, 380.0), l.s(70.0), Stroke::new(l.s(4.0), G4));
                text(&app, &l, sx + 296.0, 382.0, Align2::CENTER_CENTER, "?", bc(), 70.0, 0.0, G4);
            }
            text(&app, &l, sx + 30.0, 580.0, Align2::LEFT_CENTER, &tx(&format!("// RANGO {} DE 9 · DESDE EL NIVEL {}", i + 1, RANKS[i].1), &format!("// RANK {} OF 9 · FROM LEVEL {}", i + 1, RANKS[i].1)), mono(), 14.0, 4.0, G3);
            text(&app, &l, sx + 28.0, 630.0, Align2::LEFT_CENTER, RANKS[i].0, bc(), 54.0, 0.0, N);
            let msg = if d.rank == i + 1 {
                tx("Es tu rango ahora mismo.", "It's your rank right now.")
            } else if on {
                tx("Ya lo has superado.", "You've already passed it.")
            } else {
                let left = RANKS[i].1.saturating_sub(d.level);
                tx(&format!("Te faltan {left} niveles."), &format!("{left} levels to go."))
            };
            text(&app, &l, sx + 30.0, 690.0, Align2::LEFT_CENTER, &msg, inter(), 22.0, 0.0, G3);
            let mut legend = egui::text::LayoutJob::default();
            legend.wrap.max_width = l.s(540.0);
            legend.append(&tx(RANK_JOKES[i].0, RANK_JOKES[i].1), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 19.0), color: G4, line_height: Some(l.s(27.0)), ..Default::default() });
            app.galley(l.p(sx + 30.0, 740.0), app.layout_job(legend), G4);
        }
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER AL PERFIL", "[<] BACK TO PROFILE")) {
            back = true;
        }
        if !self.enter.done() || !self.sel_at.done() {
            ctx.request_repaint();
        }
        input && back
    }
}

use super::perfil::brackets;
