//! zp_sesion · fin de sesión: a la izquierda (blanco) tiempo, con quién y la imagen; a la derecha
//! (negro) la experiencia ganada línea a línea y el total. Enter salta las animaciones y vuelve.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Data {
    pub game: String,
    /// (nivel, xp total, xp al empezar el nivel, xp del siguiente)
    pub level: Option<(u32, u64, u64, u64)>,
    pub pc: String,
    pub secs: u64,
    pub people: Vec<String>,
    pub image: String,
    pub xp: Vec<(String, i64)>,
}

pub struct Sesion {
    enter: Anim,
    skipped: bool,
    snd: bool,
    lv_snd: bool,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn dur(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    if h > 0 { format!("{h} H {m} MIN") } else { format!("{} MIN", m.max(1)) }
}

impl Sesion {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        sfx::play("barrido");
        Self { enter: Anim::new(0.5), skipped: false, logo, snd: false, lv_snd: false }
    }

    /// true = volver al inicio.
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data) -> bool {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let el = self.enter.start.elapsed().as_secs_f32();
        let enter = ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape) || i.key_pressed(Key::Space));
        let total_t = 2.0 + d.xp.len() as f32 * 0.35 + if d.level.is_some() { 2.0 } else { 0.0 };
        let mut back = false;
        if enter && el > 0.3 {
            if self.skipped || el > total_t {
                back = true;
            } else {
                self.skipped = true;
            }
        }
        let tt = if self.skipped || reduce_motion() { 99.0 } else { el };
        if !self.snd && tt < 1.0 {
            // sonidos (zp_sesion): xp por fila, contador y tic al llenar la barra
            self.snd = true;
            let n = d.xp.len().min(8);
            for i in 0..n {
                sfx::play_ex("xp", 0.8 + i as f32 * 0.35 - tt, 1.0);
            }
            if n > 0 {
                sfx::play_ex("cuenta", 0.9 + n as f32 * 0.35 - tt, 1.0);
                if d.level.is_some() {
                    sfx::play_ex("tic", 1.7 + n as f32 * 0.35 - tt, 1.0);
                }
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let k = ease((tt / 0.5).clamp(0.0, 1.0));
        // (la franja blanca del diseño zp_sesion: girada 14°, de x 1165 arriba a 918 abajo)
        let white = [l.p(60.0, 50.0), l.p(1165.0 - 1100.0 * (1.0 - k), 50.0), l.p(918.0 - 1100.0 * (1.0 - k), 1040.0), l.p(60.0, 1040.0)];
        geom::fill(&app, &white, B);
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &format!("{} :: {}", tx("sesión terminada", "session over"), d.pc.to_lowercase()), notices: 0, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // (sobre el blanco, el nombre del logo va en negro)
        text(&app, &l, 134.0, 92.0, Align2::LEFT_CENTER, "bridge;gate", bc(), 26.0, 0.0, N);
        // título
        let a0 = ((tt - 0.2) / 0.4).clamp(0.0, 1.0);
        let tx0 = 150.0 - 120.0 * (1.0 - ease(a0));
        if !d.game.is_empty() {
            text(&app, &l, tx0 + 4.0, 176.0, Align2::LEFT_CENTER, &d.game.to_uppercase(), mono(), 16.0, 6.0, G4);
        }
        text(&app, &l, tx0, 252.0, Align2::LEFT_CENTER, &tx("SESIÓN", "SESSION"), bcb(), 120.0, -2.0, N);
        text(&app, &l, tx0, 360.0, Align2::LEFT_CENTER, &tx("TERMINADA", "OVER"), bcb(), 120.0, -2.0, N);
        // izquierda
        let rows: Vec<(String, String, String)> = {
            let mut v = vec![(tx("TIEMPO", "TIME"), dur(d.secs), String::new())];
            if !d.people.is_empty() {
                let names: Vec<String> = d.people.iter().take(3).map(|n| n.to_uppercase()).collect();
                let more = if d.people.len() > 3 { format!(" +{}", d.people.len() - 3) } else { String::new() };
                v.push((tx("CON", "WITH"), names.join(", ") + &more, String::new()));
            } else {
                v.push((tx("CON", "WITH"), tx("SOLO", "ALONE"), String::new()));
            }
            if !d.image.is_empty() {
                let parts: Vec<&str> = d.image.split(" · ").collect();
                v.push((tx("IMAGEN", "PICTURE"), parts.iter().take(2).copied().collect::<Vec<_>>().join(" · ").to_uppercase(), parts.get(2).map(|s| s.to_uppercase()).unwrap_or_default()));
            }
            v.push((tx("EN", "ON"), d.pc.to_uppercase(), String::new()));
            v
        };
        for (i, (k_, v, extra)) in rows.iter().enumerate() {
            let a = ((tt - 0.3 - i as f32 * 0.12) / 0.3).clamp(0.0, 1.0);
            let x = 160.0 - 80.0 * (1.0 - ease(a));
            let y = 500.0 + i as f32 * 66.0;
            let col = Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, (255.0 * a) as u8);
            text(&app, &l, x, y + 12.0, Align2::LEFT_CENTER, k_, mono(), 14.0, 5.0, G4);
            // (lo que cabe hasta la diagonal del blanco: se achica la letra y, si aún no cabe, se corta)
            let edge = |yy: f32| 1165.0 - 247.0 * (yy - 50.0) / 990.0;
            let room = (edge(y + 20.0) - (160.0 + 208.0) - 18.0).max(80.0);
            let mut px = 38.0;
            let mut shown = v.clone();
            while px > 22.0 && galley(&app, &l, &shown, bcb(), px, 0.0, col).size().x / l.scale > room {
                px -= 2.0;
            }
            while shown.chars().count() > 2 && galley(&app, &l, &shown, bcb(), px, 0.0, col).size().x / l.scale > room {
                let n = shown.chars().count();
                shown = shown.chars().take(n.saturating_sub(2)).collect::<String>().trim_end().to_string() + "…";
            }
            let vy = if extra.is_empty() { y } else { y - 6.0 };
            text(&app, &l, x + 208.0, vy, Align2::LEFT_CENTER, &shown, bcb(), px, 0.0, col);
            if !extra.is_empty() {
                text(&app, &l, x + 208.0, y + 24.0, Align2::LEFT_CENTER, &format!("{extra} {}", tx("DE MEDIA", "AVERAGE")), mono(), 11.0, 3.0, G4);
            }
            app.line_segment([l.p(160.0, y + 36.0), l.p(1165.0 - 247.0 * (y + 36.0 - 50.0) / 990.0 - 60.0, y + 36.0)], l.stroke(1.5, Color32::from_rgb(0xC8, 0xC8, 0xC4)));
        }
        // derecha: experiencia
        text(&app, &l, 1174.0, 212.0, Align2::LEFT_CENTER, &tx("EXPERIENCIA", "EXPERIENCE"), mono(), 14.0, 6.0, G4);
        let mut total = 0i64;
        let mut shown = 0usize;
        for (i, (t_, xp)) in d.xp.iter().take(8).enumerate() {
            let a = ((tt - 0.8 - i as f32 * 0.35) / 0.25).clamp(0.0, 1.0);
            if a <= 0.0 {
                break;
            }
            shown += 1;
            total += xp;
            let y = 254.0 + i as f32 * 61.0;
            let col = Color32::from_white_alpha((240.0 * a) as u8);
            let clip = app.with_clip_rect(l.r(1170.0, y - 30.0, 500.0, 60.0));
            text(&clip, &l, 1174.0 + 30.0 * (1.0 - a), y, Align2::LEFT_CENTER, t_, bcb(), 30.0, 0.0, col);
            text(&app, &l, 1814.0, y, Align2::RIGHT_CENTER, &format!("{}{xp}", if *xp >= 0 { "+" } else { "" }), bcb(), 34.0, 0.0, col);
            app.line_segment([l.p(1174.0, y + 28.0), l.p(1814.0, y + 28.0)], l.stroke(1.5, G3));
        }
        if d.xp.is_empty() {
            let job = egui::text::LayoutJob::simple(tx("La experiencia de esta sesión se suma en unos minutos: la verás en tu perfil.", "This session's experience is added in a few minutes: you'll see it in your profile."), l.font(inter(), 20.0), G5, l.s(620.0));
            app.galley(l.p(1174.0, 250.0), app.layout_job(job), G5);
        } else {
            let y = 254.0 + shown.max(1) as f32 * 61.0 + 40.0;
            text(&app, &l, 1174.0, y + 30.0, Align2::LEFT_CENTER, &tx("TOTAL", "TOTAL"), mono(), 14.0, 6.0, G4);
            // el total cuenta hacia arriba (900 ms) cuando ya han salido todas las líneas
            let all: i64 = d.xp.iter().take(8).map(|x| x.1).sum();
            let tc = ease(((tt - 0.8 - d.xp.len().min(8) as f32 * 0.35) / 0.9).clamp(0.0, 1.0));
            let shown_total = if tc >= 1.0 { total } else { (all.max(0) as f32 * tc) as i64 };
            if tc > 0.0 {
                text(&app, &l, 1816.0, y, Align2::RIGHT_CENTER, &format!("+{} XP", super::thousands(shown_total.max(0) as u64)), bcb(), 92.0, -2.0, B);
            }
            // barra de nivel: lo que había y lo ganado, que se va rellenando
            if let Some((lv, xp, from, to)) = d.level {
                let by = y + 90.0;
                let span = (to.saturating_sub(from)).max(1) as f32;
                let before = (xp.saturating_sub(total.max(0) as u64).max(from) - from) as f32 / span;
                let after = (xp.saturating_sub(from)) as f32 / span;
                let a = ((tt - 0.9 - shown as f32 * 0.35) / 0.8).clamp(0.0, 1.0);
                let f = before + (after - before) * ease(a);
                text(&app, &l, 1174.0, by, Align2::LEFT_CENTER, &format!("NV {lv}"), bcb(), 28.0, 0.0, B);
                text(&app, &l, 1814.0, by, Align2::RIGHT_CENTER, &format!("NV {}", lv + 1), bcb(), 28.0, 0.0, G4);
                let bar = l.r(1174.0, by + 24.0, 640.0, 14.0);
                app.rect_filled(bar, 0.0, G3);
                app.rect_filled(l.r(1174.0, by + 24.0, 640.0 * before.clamp(0.0, 1.0), 14.0), 0.0, G5);
                app.rect_filled(l.r(1174.0 + 640.0 * before.clamp(0.0, 1.0), by + 24.0, 640.0 * (f - before).clamp(0.0, 1.0), 14.0), 0.0, B);
                text(&app, &l, 1814.0, by + 56.0, Align2::RIGHT_CENTER, &format!("{} / {} XP", super::thousands(xp), super::thousands(to)), mono(), 12.0, 3.0, G5);
                // subida de nivel en esta sesión: rayos que giran y «NIVEL N» que cae (zp_sesion)
                let crossed = xp.saturating_sub(total.max(0) as u64) < from && total > 0;
                let t_lv = 0.9 + shown as f32 * 0.35 + 0.8;
                let k = tt - t_lv;
                if crossed && (0.0..1.8).contains(&k) && !self.skipped {
                    if !self.lv_snd {
                        self.lv_snd = true;
                        sfx::play("nivel");
                    }
                    let fade = if k < 0.2 { k / 0.2 } else if k > 1.5 { (1.8 - k) / 0.3 } else { 1.0 };
                    let full = super::app_rect(&l);
                    p.rect_filled(full, 0.0, N.gamma_multiply(fade));
                    let c = l.p(960.0, 480.0);
                    let rot = k * std::f32::consts::TAU / 40.0;
                    let pp = p.with_clip_rect(full);
                    for i in 0..24 {
                        let a0 = rot + i as f32 * std::f32::consts::TAU / 24.0;
                        let a1 = a0 + 6f32.to_radians();
                        let rr = l.s(1700.0);
                        pp.add(Shape::convex_polygon(vec![c, c + vec2(a0.cos(), a0.sin()) * rr, c + vec2(a1.cos(), a1.sin()) * rr], Color32::from_rgb(0x1B, 0x1B, 0x1E).gamma_multiply(fade), Stroke::NONE));
                    }
                    // franja (scaleX 0 → 1, 450 ms) y texto (2,4 → 0,94 → 1, 600 ms tras 200 ms)
                    let kb = ease((k / 0.45).clamp(0.0, 1.0));
                    let fr = l.r(960.0 - 520.0 * kb, 430.0, 1040.0 * kb, 120.0);
                    let rq = egui::emath::Rot2::from_angle((-6f32).to_radians());
                    pp.add(Shape::convex_polygon([fr.left_top(), fr.right_top(), fr.right_bottom(), fr.left_bottom()].iter().map(|v| fr.center() + rq * (*v - fr.center())).collect(), B.gamma_multiply(fade), Stroke::NONE));
                    let kt = ((k - 0.2) / 0.6).clamp(0.0, 1.0);
                    if kt > 0.0 {
                        let sc = if kt < 0.7 { 2.4 - 1.46 * ease(kt / 0.7) } else { 0.94 + 0.06 * ease((kt - 0.7) / 0.3) };
                        let g = galley(&pp, &l, &tx(&format!("NIVEL {lv}"), &format!("LEVEL {lv}")), bcb(), 96.0, 0.0, N);
                        text_rot_scaled(&pp, fr.center(), g, -6.0, N.gamma_multiply(fade * kt.min(0.7) / 0.7), sc);
                    }
                    text(&pp, &l, 960.0, 700.0, Align2::CENTER_CENTER, &tx("SUBES DE NIVEL", "LEVEL UP"), mono(), 18.0, 8.0, G4.gamma_multiply(fade));
                }
            }
        }
        if !(self.skipped || tt > total_t) {
            text(&app, &l, 1794.0, 950.0, Align2::RIGHT_CENTER, &tx("ENTER · SALTAR ANIMACIONES", "ENTER · SKIP ANIMATIONS"), mono(), 13.0, 5.0, G4);
        }
        if back_button(ui, &app, &l, 1180.0, 1000.0, &tx("[ENTER] VOLVER AL INICIO", "[ENTER] BACK TO HOME")) && el > 0.3 {
            back = true;
        }
        if tt < total_t + 0.5 {
            ctx.request_repaint();
        }
        if back {
            sfx::play("confirmar");
        }
        back
    }
}
