//! zp_sesion · fin de sesión: a la izquierda (blanco) tiempo, con quién y los juegos; a la derecha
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
    /// Juegos jugados en la sesión y a los cuántos segundos empezó cada uno.
    pub games: Vec<(String, u64)>,
    /// Cuándo empezó (unix, s).
    pub since: u64,
    /// Clips guardados durante la sesión.
    pub clips: u32,
    /// Medallas nuevas: (id, nombre, nivel, niveles).
    pub medals: Vec<(String, String, u8, u8)>,
    pub xp: Vec<(String, i64)>,
}

pub struct Sesion {
    enter: Anim,
    skipped: bool,
    snd: bool,
    lv_snd: bool,
    logo: Option<egui::TextureHandle>,
    /// Al salir: abrir mis medallas (botón «VER MIS MEDALLAS»).
    pub to_medals: bool,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Desfase de la hora local (s).
fn local_offset() -> i64 {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
        let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
        let mut d = (l.wHour as i64 * 60 + l.wMinute as i64) - (u.wHour as i64 * 60 + u.wMinute as i64);
        if l.wDay != u.wDay {
            let ahead = (l.wDay > u.wDay && !(l.wDay > 27 && u.wDay == 1)) || (l.wDay == 1 && u.wDay > 27);
            d += if ahead { 1440 } else { -1440 };
        }
        d * 60
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        crate::xp::utc_offset()
    }
    #[cfg(not(any(windows, target_os = "android", target_os = "ios")))]
    {
        0
    }
}

/// (día, mes, hora, minuto) locales de un instante unix.
fn local_parts(t: u64) -> (u32, u32, u32, u32) {
    let t = t as i64 + local_offset();
    let (days, rem) = (t.div_euclid(86400), t.rem_euclid(86400));
    // (días desde 1970 → fecha civil)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (day, month, (rem / 3600) as u32, ((rem % 3600) / 60) as u32)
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
        Self { enter: Anim::new(0.5), skipped: false, logo, snd: false, lv_snd: false, to_medals: false }
    }

    /// true = volver al inicio.
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, atlas: &super::medalla::Atlas) -> bool {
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
        // ---- fondo «telemetría» (zp_sesion_b): radar arriba a la derecha, cruces y gráfica
        {
            let c = l.p(1630.0, 240.0);
            for i in 1..=5 {
                app.circle_stroke(c, l.s(80.0 * i as f32), l.stroke(2.0, Color32::from_rgb(0x1f, 0x1f, 0x23)));
            }
            app.circle_stroke(c, l.s(448.0), l.stroke(2.0, Color32::from_rgb(0x1f, 0x1f, 0x23)));
            if !reduce_motion() {
                let a0 = (el / 6.0).fract() * std::f32::consts::TAU;
                let n = 24;
                // (cono de 60° que se apaga hacia atrás)
                for k in 0..n {
                    let (t0, t1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                    let (b0, b1) = (a0 - t0 * std::f32::consts::FRAC_PI_3, a0 - t1 * std::f32::consts::FRAC_PI_3);
                    let r = l.s(450.0);
                    let alpha = (0x18 as f32 * (1.0 - t0)) as u8;
                    app.add(egui::Shape::convex_polygon(vec![c, c + egui::vec2(b0.cos(), b0.sin()) * r, c + egui::vec2(b1.cos(), b1.sin()) * r], Color32::from_white_alpha(alpha), egui::Stroke::NONE));
                }
                ctx.request_repaint();
            }
            for (x, y) in [(1090.0, 160.0), (1780.0, 690.0)] {
                let st = l.stroke(2.0, Color32::from_rgb(0x3A, 0x3A, 0x40));
                app.line_segment([l.p(x - 20.0, y), l.p(x + 20.0, y)], st);
                app.line_segment([l.p(x, y - 20.0), l.p(x, y + 20.0)], st);
            }
            // gráfica de la sesión (decorativa: no hay muestras guardadas) con el cambio de juego
            let (gx, gy, gw, gh) = (880.0, 740.0, 940.0, 230.0);
            let fade = |c: Color32| c.gamma_multiply(0.55);
            for i in 0..=10 {
                let x = gx + gw * i as f32 / 10.0;
                app.line_segment([l.p(x, gy + 24.0), l.p(x, gy + gh - 24.0)], l.stroke(1.0, fade(Color32::from_rgb(0x2a, 0x2a, 0x2f))));
            }
            let mut pts = Vec::new();
            let seed = d.secs as f32 * 0.013;
            for i in 0..=60 {
                let f = i as f32 / 60.0;
                let v = 0.55 + 0.18 * (f * 9.0 + seed).sin() + 0.09 * (f * 23.0 + seed * 2.0).sin() + 0.05 * (f * 51.0).sin();
                pts.push(l.p(gx + gw * f, gy + 30.0 + (gh - 60.0) * (1.0 - v.clamp(0.05, 0.95))));
            }
            let mut fill = pts.clone();
            fill.push(l.p(gx + gw, gy + gh - 24.0));
            fill.push(l.p(gx, gy + gh - 24.0));
            for w in fill.windows(2).take(pts.len() - 1) {
                // (relleno por franjas: el polígono no es convexo)
                let (a, b) = (w[0], w[1]);
                let base = l.p(0.0, gy + gh - 24.0).y;
                app.add(egui::Shape::convex_polygon(vec![a, b, pos2(b.x, base), pos2(a.x, base)], fade(Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, 0x10)), egui::Stroke::NONE));
            }
            app.add(egui::Shape::line(pts, l.stroke(3.0, fade(Color32::from_rgb(0x77, 0x77, 0x7F)))));
            text(&app, &l, gx, gy + 8.0, Align2::LEFT_CENTER, &format!("FPS · PING · {}", dur(d.secs)), mono(), 12.0, 3.0, fade(Color32::from_rgb(0x55, 0x55, 0x5c)));
            for (name, off) in d.games.iter().skip(1) {
                if d.secs == 0 {
                    break;
                }
                let x = gx + gw * (*off as f32 / d.secs as f32).clamp(0.0, 1.0);
                let mut y = gy + 24.0;
                while y < gy + gh - 24.0 {
                    app.line_segment([l.p(x, y), l.p(x, (y + 8.0).min(gy + gh - 24.0))], l.stroke(2.0, fade(Color32::from_rgb(0x77, 0x77, 0x7F))));
                    y += 14.0;
                }
                text(&app, &l, x + 8.0, gy + 34.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("CAMBIO", "SWITCH"), name.to_uppercase()), mono(), 11.0, 2.0, fade(Color32::from_rgb(0x99, 0x99, 0xA0)));
            }
            // horas en el eje X
            for i in 0..=4 {
                let f = i as f32 / 4.0;
                let (_, _, h, m) = local_parts(d.since + (d.secs as f32 * f) as u64);
                let al = if i == 0 { Align2::LEFT_CENTER } else if i == 4 { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
                text(&app, &l, gx + gw * f, gy + gh - 8.0, al, &format!("{h:02}:{m:02}"), mono(), 11.0, 2.0, fade(Color32::from_rgb(0x55, 0x55, 0x5c)));
            }
        }
        // (la franja blanca del diseño zp_sesion: girada 14°, de x 1165 arriba a 918 abajo)
        let white = [l.p(60.0, 50.0), l.p(1165.0 - 1100.0 * (1.0 - k), 50.0), l.p(918.0 - 1100.0 * (1.0 - k), 1040.0), l.p(60.0, 1040.0)];
        geom::fill(&app, &white, B);
        {
            let (h, m) = (d.secs / 3600, (d.secs % 3600) / 60);
            let big = if h > 0 { format!("{h}:{m:02}") } else { format!("0:{m:02}") };
            text(&app, &l, 700.0, 330.0, Align2::LEFT_CENTER, &big, bcb(), 230.0, 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, (255.0 * 0.07 * k) as u8));
            let (dd, mm, h0, m0) = local_parts(d.since);
            let (_, _, h1, m1) = local_parts(d.since + d.secs);
            text(&app, &l, 130.0, 146.0, Align2::LEFT_CENTER, &format!("{} {dd:02}.{mm:02} ◆ {h0:02}:{m0:02} → {h1:02}:{m1:02}", tx("REGISTRO", "LOG")), mono(), 13.0, 3.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x40));
        }
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &format!("{} :: {}", tx("partida terminada", "session over"), d.pc.to_lowercase()), notices: 0, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // (sobre el blanco, el nombre del logo va en negro)
        text(&app, &l, 134.0, 92.0, Align2::LEFT_CENTER, "bridge;gate", bc(), 26.0, 0.0, N);
        // título
        let a0 = ((tt - 0.2) / 0.4).clamp(0.0, 1.0);
        let tx0 = 150.0 - 120.0 * (1.0 - ease(a0));
        {
            let n = d.games.len();
            let sub = match n {
                0 if !d.game.is_empty() => format!("{} · {} {}", d.game.to_uppercase(), tx("EN", "ON"), d.pc.to_uppercase()),
                0 => format!("{} {}", tx("EN", "ON"), d.pc.to_uppercase()),
                1 => format!("{} · {} {}", d.games[0].0.to_uppercase(), tx("EN", "ON"), d.pc.to_uppercase()),
                _ => format!("{n} {} · {} {}", tx("JUEGOS", "GAMES"), tx("EN", "ON"), d.pc.to_uppercase()),
            };
            text(&app, &l, tx0 + 4.0, 186.0, Align2::LEFT_CENTER, &sub, mono(), 16.0, 6.0, G4_PAPEL);
        }
        text(&app, &l, tx0, 252.0, Align2::LEFT_CENTER, &tx("PARTIDA", "SESSION"), bcb(), 120.0, -2.0, N);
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
            v.push((tx("EN", "ON"), d.pc.to_uppercase(), String::new()));
            if !d.games.is_empty() {
                let more = if d.games.len() > 2 { format!(" +{}", d.games.len() - 2) } else { String::new() };
                v.push((tx("JUEGOS", "GAMES"), d.games.iter().take(2).map(|g| g.0.to_uppercase()).collect::<Vec<_>>().join(", ") + &more, String::new()));
            }
            if d.clips > 0 {
                v.push((tx("CLIPS", "CLIPS"), d.clips.to_string(), tx("EN CAPTURAS", "IN CAPTURES")));
            }
            v
        };
        for (i, (k_, v, extra)) in rows.iter().enumerate() {
            let a = ((tt - 0.3 - i as f32 * 0.12) / 0.3).clamp(0.0, 1.0);
            let x = 160.0 - 80.0 * (1.0 - ease(a));
            let y = 470.0 + i as f32 * 62.0;
            let col = Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, (255.0 * a) as u8);
            text(&app, &l, x, y + 12.0, Align2::LEFT_CENTER, k_, mono(), 14.0, 5.0, G4_PAPEL);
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
                text(&app, &l, x + 208.0, y + 24.0, Align2::LEFT_CENTER, extra, mono(), 11.0, 3.0, G4_PAPEL);
            }
            app.line_segment([l.p(160.0, y + 36.0), l.p(1165.0 - 247.0 * (y + 36.0 - 50.0) / 990.0 - 60.0, y + 36.0)], l.stroke(1.5, Color32::from_rgb(0xC8, 0xC8, 0xC4)));
        }
        // medallas nuevas: al final de la animación, entrando desde la izquierda
        if !d.medals.is_empty() {
            let a = ((tt - (total_t - 0.4)) / 0.45).clamp(0.0, 1.0);
            if a > 0.0 {
                if a < 1.0 {
                    ctx.request_repaint();
                }
                let x = 160.0 - 120.0 * (1.0 - ease(a));
                let y = 470.0 + rows.len() as f32 * 62.0 + 10.0;
                text(&app, &l, x, y + 12.0, Align2::LEFT_CENTER, &tx("MEDALLAS", "BADGES"), mono(), 14.0, 5.0, G4_PAPEL);
                let col = Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, (255.0 * a) as u8);
                let edge = 1165.0 - 247.0 * (y + 20.0 - 50.0) / 990.0 - 30.0;
                let mut mx = x + 208.0;
                for (i, (id, name, tier, tiers)) in d.medals.iter().enumerate() {
                    let nm = name.to_uppercase();
                    let w = 72.0 + galley(&app, &l, &nm, bcb(), 22.0, 0.0, col).size().x / l.scale + 24.0;
                    if mx + w > edge {
                        let left = d.medals.len() - i;
                        text(&app, &l, mx, y + 14.0, Align2::LEFT_CENTER, &format!("+{left}"), bcb(), 26.0, 0.0, col);
                        break;
                    }
                    super::medalla::draw(&app, &l, atlas, l.p(mx + 32.0, y + 14.0), 64.0, id, name, *tier, *tiers);
                    text(&app, &l, mx + 72.0, y + 14.0, Align2::LEFT_CENTER, &nm, bcb(), 22.0, 0.0, col);
                    mx += w;
                }
            }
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
            let job = egui::text::LayoutJob::simple(tx("La experiencia de esta partida se suma en unos minutos: la verás en tu perfil.", "This session's experience is added in a few minutes: you'll see it in your profile."), l.font(inter(), 20.0), G5, l.s(620.0));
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
                text(&app, &l, 1174.0, by, Align2::LEFT_CENTER, &tx(&format!("NV {lv}"), &format!("LV {lv}")), bcb(), 28.0, 0.0, B);
                text(&app, &l, 1814.0, by, Align2::RIGHT_CENTER, &tx(&format!("NV {}", lv + 1), &format!("LV {}", lv + 1)), bcb(), 28.0, 0.0, G4);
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
            text(&app, &l, 1794.0, 975.0, Align2::RIGHT_CENTER, &tx("ENTER · SALTAR ANIMACIONES", "ENTER · SKIP ANIMATIONS"), mono(), 13.0, 5.0, G4);
        }
        // botones del diseño (abajo a la derecha, al acabar): CONTINUAR [ENTER] y VER MIS MEDALLAS [I]
        if self.skipped || tt > total_t {
            let (l1, l2) = (tx("CONTINUAR  ENTER", "CONTINUE  ENTER"), tx("VER MIS MEDALLAS  I", "SEE MY BADGES  I"));
            let w2 = galley(&app, &l, &l2, bc(), 26.0, 0.0, B).size().x / l.scale + 52.0;
            let w1 = galley(&app, &l, &l1, bc(), 26.0, 0.0, N).size().x / l.scale + galley(&app, &l, "[>] ", mono(), 26.0 * 0.7, 0.0, N).size().x / l.scale + 52.0;
            let y = 1030.0 - 50.0 - 26.0 * 1.55;
            let x2 = 1790.0 - w2;
            let x1 = x2 - 20.0 - w1;
            let (r1, _) = button(ui, &app, &l, x1, y, &l1, true, 26.0, "ses_cont");
            let (r2, _) = button(ui, &app, &l, x2, y, &l2, false, 26.0, "ses_med");
            if r1.clicked() && el > 0.3 {
                back = true;
            }
            if r2.clicked() || ctx.input(|i| i.key_pressed(Key::I)) {
                self.to_medals = true;
                back = true;
            }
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
