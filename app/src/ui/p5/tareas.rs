//! Perfil › Tareas y racha (prototipo `zr_tareas.html`): banda blanca en diagonal con la racha y
//! el extra de XP; diarias, semanales e historial de XP en tres columnas.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Task {
    pub text: String,
    pub progress: u64,
    pub target: u64,
    pub min: bool,
    pub done: bool,
    pub xp: u64,
}

pub struct Data {
    pub streak: u64,
    pub bonus: u64,
    pub daily: Vec<Task>,
    pub weekly: Vec<Task>,
    /// (día, xp, texto, hora)
    pub ledger: Vec<(String, u64, String, String)>,
    pub week_xp: u64,
    pub notices: usize,
}

pub struct Tareas {
    enter: Anim,
    scroll: usize,
    logo: Option<egui::TextureHandle>,
    /// Tareas ya hechas al verlas (None = aún no se ha dibujado) y cuándo se completó cada una aquí.
    seen: Option<std::collections::HashSet<String>>,
    stamped: std::collections::HashMap<String, std::time::Instant>,
    /// Entradas del historial el fotograma anterior y cuándo llegó la última (zr_tareas «hin»).
    ledger_n: Option<(usize, Instant)>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Llama (polígono) para la racha.
fn flame(p: &Painter, l: &Lienzo, c: Pos2, s: f32, col: Color32) {
    let pts = geom::path("M50 12 Q72 36 70 58 Q68 84 50 86 Q30 84 30 60 Q30 44 40 34 Q40 48 48 50 Q42 30 50 12 Z");
    for sub in pts {
        let v: Vec<Pos2> = sub.pts.iter().map(|q| c + vec2((q.x - 50.0) * l.s(s) / 100.0, (q.y - 50.0) * l.s(s) / 100.0)).collect();
        geom::fill(p, &v, col);
    }
}

impl Tareas {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), scroll: 0, logo, seen: None, stamped: Default::default(), ledger_n: None }
    }

    /// Devuelve true para volver.
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> bool {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut back = false;
        sfx::keys(&ctx);
        const VIS: usize = 8;
        if input && !ctx.text_edit_focused() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp) + scroll_steps(&ctx, "p5_tareas") as isize;
            self.scroll = (self.scroll as isize + mv).clamp(0, d.ledger.len().saturating_sub(VIS) as isize) as usize;
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                back = true;
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("perfil :: tareas", "profile :: tasks"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        text(&app, &l, 124.0, 172.0, Align2::LEFT_CENTER, &tx("TAREAS Y RACHA", "TASKS AND STREAK"), bc(), 72.0, 0.0, B);
        text(&app, &l, 124.0, 216.0, Align2::LEFT_CENTER, &tx("XP EXTRA CADA DÍA Y CADA SEMANA", "EXTRA XP EVERY DAY AND EVERY WEEK"), mono(), 14.0, 5.0, G4);
        text(&app, &l, 1804.0, 174.0, Align2::RIGHT_CENTER, &tx("ESC · VOLVER AL PERFIL", "ESC · BACK TO PROFILE"), bcb(), 16.0, 0.0, G4);

        // ---- banda blanca
        let off = 1900.0 * (1.0 - t);
        let band = [l.p(60.0 - off, 286.0), l.p(1900.0 - off, 222.0), l.p(1900.0 - off, 412.0), l.p(60.0 - off, 476.0)];
        geom::fill(&app, &band, B);
        flame(&app, &l, l.p(194.0 - off, 374.0), 150.0, N);
        let shown = (d.streak as f32 * t).round() as u64;
        text(&app, &l, 300.0 - off, 362.0, Align2::LEFT_CENTER, &shown.to_string(), bc(), 150.0, -4.0, N);
        text(&app, &l, 304.0 - off, 433.0, Align2::LEFT_CENTER, &tx("DÍAS DE RACHA", "DAY STREAK"), mono(), 17.0, 7.0, N);
        // la semana: rombos rellenos hasta hoy si la racha los cubre
        let today = super::perfil::chrono_now_weekday();
        let days = if en() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["L", "M", "X", "J", "V", "S", "D"] };
        let done_today = d.daily.iter().any(|x| x.done);
        for i in 0..7 {
            let c = l.p(610.0 + i as f32 * 62.0 - off, 344.0);
            let r = l.s(if i == today { 30.0 } else { 25.0 });
            let q = vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)];
            let back_days = today as i64 - i as i64;
            let st = d.streak as i64;
            let filled = if done_today { back_days >= 0 && back_days < st } else { back_days >= 1 && back_days <= st };
            if filled {
                app.add(Shape::convex_polygon(q.clone(), N, Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q.clone(), l.stroke(2.0, G4)));
            }
            if i == today {
                let q2: Vec<Pos2> = q.iter().map(|v| c + (*v - c) * 1.22).collect();
                app.add(Shape::closed_line(q2, l.stroke(3.0, N)));
            }
            text(&app, &l, 610.0 + i as f32 * 62.0 - off, 382.0, Align2::CENTER_CENTER, days[i], mono(), 13.0, 0.0, G3);
        }
        text(&app, &l, 1794.0 - off, 296.0, Align2::RIGHT_CENTER, &format!("+{} % XP", d.bonus), bc(), 60.0, 0.0, N);
        let next = (d.streak / 7 + 1) * 7;
        text(&app, &l, 1792.0 - off, 334.0, Align2::RIGHT_CENTER, &tx("EN TODAS LAS TAREAS · +10 % CADA 7 DÍAS", "ON EVERY TASK · +10 % EVERY 7 DAYS"), mono(), 13.0, 3.0, G3);
        text(&app, &l, 1792.0 - off, 355.0, Align2::RIGHT_CENTER, &tx(&format!("A {} DÍAS DEL +{} %", next - d.streak, d.bonus + 10), &format!("{} DAYS TO +{} %", next - d.streak, d.bonus + 10)), mono(), 13.0, 3.0, G3);
        progress(&app, l.r(1494.0 - off, 378.0, 300.0, 10.0), (d.streak % 7) as f32 / 7.0, true);

        // ---- columnas
        let secs = crate::store::now_secs() as i64 + crate::xp::utc_offset();
        let to_mid = 86400 - secs.rem_euclid(86400);
        let days_left = 7 - today;
        let cols = [
            (134.0, tx("DIARIAS", "DAILY"), tx(&format!("SE RENUEVAN EN {} H {} MIN", to_mid / 3600, to_mid % 3600 / 60), &format!("RENEW IN {} H {} MIN", to_mid / 3600, to_mid % 3600 / 60)), &d.daily, tx("HAZ UNA AL DÍA PARA NO PERDER LA RACHA", "DO ONE A DAY TO KEEP THE STREAK")),
            (704.0, tx("SEMANALES", "WEEKLY"), tx(&format!("QUEDAN {days_left} DÍAS"), &format!("{days_left} DAYS LEFT")), &d.weekly, tx("LAS 3 EN UNA SEMANA: MEDALLA «SEMANA COMPLETA»", "ALL 3 IN A WEEK: «FULL WEEK» BADGE")),
        ];
        // completar una tarea con la pantalla abierta: sello + xp (zr_tareas)
        {
            let now: std::collections::HashSet<String> = d.daily.iter().chain(&d.weekly).filter(|t| t.done).map(|t| t.text.clone()).collect();
            if let Some(prev) = &self.seen {
                for k_ in now.difference(prev) {
                    sfx::play("sello");
                    sfx::play_ex("xp", 0.9, 1.0);
                    self.stamped.insert(k_.clone(), std::time::Instant::now());
                }
            }
            self.seen = Some(now);
        }
        for (ci, (x, title, sub, tasks, foot)) in cols.iter().enumerate() {
            let x = *x + 0.0 * ci as f32;
            let g = text(&app, &l, x, 514.0, Align2::LEFT_CENTER, title, bc(), 32.0, 0.0, B);
            text(&app, &l, l.inv(g.right_center()).x + 14.0, 520.0, Align2::LEFT_CENTER, sub, mono(), 12.0, 4.0, G4);
            if tasks.is_empty() {
                text(&app, &l, x, 600.0, Align2::LEFT_CENTER, &tx("Cargando…", "Loading…"), inter(), 18.0, 0.0, G4);
            }
            for (i, task) in tasks.iter().take(3).enumerate() {
                let y = 544.0 + i as f32 * 124.0 + 60.0 * (1.0 - t) * (i + 1) as f32;
                let r = l.r(x, y, 520.0, 110.0);
                let q = skew_quad(r, -5.0).to_vec();
                if task.done {
                    app.add(Shape::convex_polygon(q, B, Stroke::NONE));
                } else {
                    app.add(Shape::convex_polygon(q.clone(), Color32::from_rgb(0x15, 0x15, 0x18), Stroke::NONE));
                    app.add(Shape::closed_line(q, l.stroke(2.0, G3)));
                }
                let fg = if task.done { N } else { B };
                let job = egui::text::LayoutJob::simple(task.text.clone(), l.font(bcb(), 24.0), fg, l.s(380.0));
                app.galley(l.p(x + 22.0, y + 14.0), app.layout_job(job), fg);
                text(&app, &l, x + 486.0, y + 30.0, Align2::RIGHT_CENTER, &format!("+{}", task.xp), bc(), 26.0, 0.0, fg);
                text(&app, &l, x + 486.0, y + 50.0, Align2::RIGHT_CENTER, "XP", mono(), 9.0, 0.0, if task.done { G3 } else { G4 });
                let frac = task.progress as f32 / task.target.max(1) as f32;
                if task.done {
                    // sello que cae (2 → 1) si se acaba de completar
                    let st = self.stamped.get(&task.text).map(|t0| (t0.elapsed().as_secs_f32() / 0.35).clamp(0.0, 1.0)).unwrap_or(1.0);
                    if st < 1.0 {
                        ctx.request_repaint();
                    }
                    let sc = 2.0 - ease(st);
                    let sr = l.r(x + 384.0, y + 60.0, 90.0, 34.0);
                    let sq: Vec<Pos2> = skew_quad(sr, 0.0).iter().map(|v| egui::emath::Rot2::from_angle(-0.1 - 0.3 * (1.0 - st)) * ((*v - sr.center()) * sc) + sr.center().to_vec2()).map(|v| v.to_pos2()).collect();
                    app.add(Shape::convex_polygon(sq.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
                    app.add(Shape::convex_polygon(sq.clone(), B, l.stroke(3.0, N)));
                    text(&app, &l, x + 429.0, y + 77.0, Align2::CENTER_CENTER, &tx("HECHO", "DONE"), bc(), 22.0, 0.0, N);
                    progress(&app, l.r(x + 30.0, y + 84.0, 330.0, 8.0), 0.0, true);
                } else {
                    // (la barra se acorta lo que ocupe el número: antes se pisaban)
                    let u = if task.min { " min" } else { "" };
                    let g = text(&app, &l, x + 490.0, y + 88.0, Align2::RIGHT_CENTER, &format!("{} / {}{u}", task.progress, task.target), mono(), 13.0, 2.0, G5);
                    let bar_end = (l.inv(g.left_center()).x - 16.0).min(x + 430.0);
                    progress(&app, l.r(x + 30.0, y + 84.0, (bar_end - x - 30.0).max(60.0), 8.0), frac * t, false);
                }
            }
            text(&app, &l, x, 926.0, Align2::LEFT_CENTER, foot, mono(), 12.0, 4.0, G4);
        }

        // ---- historial
        let hx = 1274.0;
        let g = text(&app, &l, hx, 514.0, Align2::LEFT_CENTER, &tx("HISTORIAL DE XP", "XP HISTORY"), bc(), 32.0, 0.0, B);
        text(&app, &l, l.inv(g.right_center()).x + 14.0, 520.0, Align2::LEFT_CENTER, &tx(&format!("ESTA SEMANA · {} XP", thousands(d.week_xp)), &format!("THIS WEEK · {} XP", thousands(d.week_xp))), mono(), 12.0, 4.0, G4);
        let mut y = 552.0;
        let mut last_day = String::new();
        let n = d.ledger.len();
        match self.ledger_n {
            Some((m, _)) if m < n => self.ledger_n = Some((n, Instant::now())),
            Some((m, t0)) if m > n => self.ledger_n = Some((n, t0)),
            None => self.ledger_n = Some((n, Instant::now() - std::time::Duration::from_secs(5))),
            _ => {}
        }
        let new_el = self.ledger_n.map(|x| x.1.elapsed().as_secs_f32()).unwrap_or(9.0);
        for (row, (day, xp, what, at)) in d.ledger.iter().skip(self.scroll).take(VIS).enumerate() {
            if *day != last_day {
                text(&app, &l, hx + 4.0, y, Align2::LEFT_CENTER, &day.to_uppercase(), mono(), 12.0, 4.0, G4);
                y += 28.0;
                last_day = day.clone();
            }
            if y > 960.0 {
                break;
            }
            // entra desde la derecha (400 ms, escalonadas 40 ms; la que acaba de llegar, otra vez)
            let ke = if reduce_motion() { 1.0 } else {
                let a = ease(((el - 0.3 - row as f32 * 0.04) / 0.4).clamp(0.0, 1.0));
                if row == 0 && self.scroll == 0 { a.min(ease((new_el / 0.4).clamp(0.0, 1.0))) } else { a }
            };
            if ke < 1.0 {
                ctx.request_repaint();
            }
            let hx = hx + 40.0 * (1.0 - ke);
            text(&app, &l, hx + 84.0, y + 6.0, Align2::RIGHT_CENTER, &format!("+{xp}"), bc(), 24.0, 0.0, B);
            let clip = app.with_clip_rect(l.r(hx + 96.0, y - 14.0, 390.0, 40.0).intersect(app.clip_rect()));
            text(&clip, &l, hx + 98.0, y + 6.0, Align2::LEFT_CENTER, what, bcb(), 21.0, 0.0, G5);
            text(&app, &l, hx + 536.0, y + 10.0, Align2::RIGHT_CENTER, at, mono(), 11.0, 2.0, G4);
            app.line_segment([l.p(hx, y + 28.0), l.p(hx + 540.0, y + 28.0)], l.stroke(1.0, G3));
            if ke < 1.0 {
                app.rect_filled(l.r(hx - 4.0, y - 18.0, 560.0, 48.0), 0.0, N.gamma_multiply(1.0 - ke));
            }
            y += 49.0;
        }
        if d.ledger.is_empty() {
            text(&app, &l, hx, 580.0, Align2::LEFT_CENTER, &tx("Aún no has ganado XP.", "No XP earned yet."), inter(), 18.0, 0.0, G4);
        }
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER AL PERFIL", "[<] BACK TO PROFILE")) {
            back = true;
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        input && back
    }
}
