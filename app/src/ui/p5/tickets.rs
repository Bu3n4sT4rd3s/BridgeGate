//! Ajustes › Ayuda › Mis tickets (prototipo `zt_tickets.html`): lista a la izquierda y la
//! conversación en una hoja blanca; N = ticket nuevo, Enter = enviar, X = resuelto.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Msg {
    pub mine: bool,
    pub when: String,
    pub text: String,
}

pub struct Ticket {
    pub id: String,
    pub subject: String,
    /// "abierto", "respondido", "cerrado"
    pub status: String,
    pub when: String,
    pub msgs: Vec<Msg>,
    /// (admin) marcado para que lo revise Claude.
    pub claude: bool,
}

pub struct Data<'a> {
    pub list: Vec<Ticket>,
    pub notices: usize,
    pub msg: Option<(String, bool)>,
    pub sending: bool,
    pub reply: &'a mut String,
    pub subject: &'a mut String,
    pub body: &'a mut String,
    pub diag: &'a mut bool,
    /// Soporte (admin): los tickets de todos; N envía el elegido a Claude.
    pub admin: bool,
    /// (admin) se enseñan también los cerrados.
    pub show_closed: bool,
    /// (admin) cuántos cerrados hay en total (para decir cuántos se ocultan).
    pub closed: usize,
}

pub enum Action {
    Back,
    Reply(String),
    Close(String),
    New,
    Seen(String),
    /// (admin) marcarlo para que lo revise Claude; la respuesta escrita va como nota.
    Claude(String),
    /// (admin) quitarle la marca de Claude.
    Unclaude(String),
    /// (admin) reabrir un ticket cerrado.
    Reopen(String),
    /// (admin) pedir la lista otra vez.
    Refresh,
    /// (admin) ver también los cerrados / ocultarlos.
    ToggleClosed,
}

pub struct Tickets {
    enter: Anim,
    sel: usize,
    new: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    /// (id, mensajes, cerrado) del ticket visto el fotograma anterior; cuándo entró el último
    /// mensaje y cuándo se marcó resuelto (para animarlos).
    last: Option<(String, usize, bool)>,
    msg_at: Option<std::time::Instant>,
    solved_at: Option<Anim>,
    /// Aviso corto tras ACTUALIZAR / OCULTAR (si no, no se notaba nada).
    flash: Option<(String, std::time::Instant)>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn status_name(s: &str) -> String {
    match s {
        "respondido" => tx("RESPONDIDO", "ANSWERED"),
        "cerrado" => tx("RESUELTO", "SOLVED"),
        _ => tx("ABIERTO", "OPEN"),
    }
}

impl Tickets {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), sel: 0, new: None, logo, last: None, msg_at: None, solved_at: None, flash: None }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let n = d.list.len();
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
        let typing = ctx.text_edit_focused();
        let free = input && self.new.is_none() && !typing;
        if free {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp) + scroll_steps(&ctx, "p5_tickets") as isize;
            if mv != 0 && n > 0 {
                let s = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
                if s != self.sel {
                    self.sel = s;
                    sfx::nav("mover");
                }
            }
            if k(Key::N) > 0 && d.admin {
                if let Some(t) = d.list.get(self.sel) {
                    act = Some(if t.claude { Action::Unclaude(t.id.clone()) } else { Action::Claude(t.id.clone()) });
                    sfx::play("confirmar");
                }
            }
            if d.admin && k(Key::R) > 0 {
                act = Some(Action::Refresh);
            }
            if d.admin && k(Key::V) > 0 {
                act = Some(Action::ToggleClosed);
            }
            if d.admin && k(Key::O) > 0 {
                if let Some(t) = d.list.get(self.sel).filter(|t| t.status == "cerrado") {
                    act = Some(Action::Reopen(t.id.clone()));
                }
            } else if k(Key::N) > 0 {
                self.new = Some(Anim::new(0.25));
                sfx::play("abrir");
            }
            if k(Key::X) > 0 {
                if let Some(t) = d.list.get(self.sel).filter(|t| t.status != "cerrado") {
                    act = Some(Action::Close(t.id.clone()));
                }
            }
            if k(Key::Enter) > 0 && d.list.get(self.sel).is_some_and(|t| t.status != "cerrado") {
                focus_field(&ctx, "tk_reply");
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("ajustes :: soporte :: mis tickets", "settings :: support :: my tickets"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        text(&app, &l, 124.0, 172.0, Align2::LEFT_CENTER, &if d.admin { tx("SOPORTE", "SUPPORT") } else { tx("MIS TICKETS", "MY TICKETS") }, bc(), 72.0, 0.0, B);
        let open = d.list.iter().filter(|t| t.status == "abierto").count();
        text_fit(&app, &l, 124.0, 216.0, Align2::LEFT_CENTER, &if d.admin { tx(&format!("TICKETS DE TODOS · {open} SIN RESPONDER", ), &format!("EVERYONE'S TICKETS · {open} UNANSWERED")) } else { tx("HABLA CON SOPORTE · TE AVISAMOS AL RESPONDER", "TALK TO SUPPORT · WE NOTIFY YOU WHEN WE ANSWER") }, mono(), 14.0, 5.0, G5, 600.0);
        text(&app, &l, 1804.0, 174.0, Align2::RIGHT_CENTER, &tx("ESC · VOLVER A AJUSTES", "ESC · BACK TO SETTINGS"), bcb(), 16.0, 0.0, G4);
        let sel_claude = d.admin && d.list.get(self.sel).is_some_and(|t| t.claude);
        let (rn, wn) = button(ui, &app, &l, 124.0, 256.0, &if sel_claude { tx("QUITAR DE CLAUDE [N]", "REMOVE FROM CLAUDE [N]") } else if d.admin { tx("ENVIAR A CLAUDE [N]", "SEND TO CLAUDE [N]") } else { tx("+ NUEVO TICKET [N]", "+ NEW TICKET [N]") }, true, 22.0, "tk_new");
        if d.admin {
            let (rr, wr) = button(ui, &app, &l, 124.0 + wn + 18.0, 256.0, &tx("ACTUALIZAR [R]", "REFRESH [R]"), false, 22.0, "tk_refresh");
            if rr.clicked() && free {
                act = Some(Action::Refresh);
            }
            let (rv, _) = button(ui, &app, &l, 124.0 + wn + wr + 36.0, 256.0, &if d.show_closed { tx("OCULTAR CERRADOS [V]", "HIDE CLOSED [V]") } else { tx("VER CERRADOS [V]", "SHOW CLOSED [V]") }, false, 22.0, "tk_closed");
            if rv.clicked() && free {
                act = Some(Action::ToggleClosed);
            }
            if let Some((m, t0)) = &self.flash {
                let e = t0.elapsed().as_secs_f32();
                if e < 2.5 {
                    let a = if e < 2.0 { 1.0 } else { (2.5 - e) / 0.5 };
                    text(&app, &l, 1804.0, 216.0, Align2::RIGHT_CENTER, m, mono(), 14.0, 4.0, B.gamma_multiply(a));
                    ctx.request_repaint();
                }
            }
        }
        if rn.clicked() && free {
            if d.admin {
                if let Some(t) = d.list.get(self.sel) {
                    act = Some(if t.claude { Action::Unclaude(t.id.clone()) } else { Action::Claude(t.id.clone()) });
                }
            } else {
                self.new = Some(Anim::new(0.25));
            }
        }
        if n == 0 {
            text(&app, &l, 130.0, 360.0, Align2::LEFT_CENTER, &if d.admin && !d.show_closed && d.closed > 0 { tx(&format!("Nada sin cerrar ({} cerrados ocultos).", d.closed), &format!("Nothing open ({} closed hidden).", d.closed)) } else { tx("Aún no has abierto ningún ticket.", "You haven't opened any ticket yet.") }, inter(), 20.0, 0.0, G4);
        }
        let first = self.sel.saturating_sub(4);
        for (i, tk) in d.list.iter().enumerate().skip(first).take(6) {
            let on = i == self.sel;
            let y = 318.0 + (i - first) as f32 * 120.0;
            let x = if on { 150.0 } else { 126.0 } - 400.0 * (1.0 - t);
            let r = l.r(x, y, 560.0, 108.0);
            let q = skew_quad(r, -4.0).to_vec();
            app.add(Shape::convex_polygon(q, if on { B } else { Color32::from_rgb(0x15, 0x15, 0x18) }, Stroke::NONE));
            let fg = if on { N } else { B };
            let clip = app.with_clip_rect(l.r(x + 10.0, y, 520.0, 46.0).intersect(app.clip_rect()));
            text_fit(&clip, &l, x + 26.0, y + 30.0, Align2::LEFT_CENTER, &tk.subject, bcb(), 26.0, 0.0, fg, 496.0);
            text(&app, &l, x + 536.0, y + 85.0, Align2::RIGHT_CENTER, &format!("#{} · {}", tk.id.trim_start_matches('#'), tk.when.to_uppercase()), mono(), 12.0, 3.0, if on { G3 } else { G4 });
            if let Some(m) = tk.msgs.last() {
                let who = if m.mine { tx("Tú", "You") } else { tx("Soporte", "Support") };
                let s: String = format!("{who}: {}", m.text.replace('\n', " ")).chars().take(200).collect();
                let clip = app.with_clip_rect(l.r(x + 10.0, y + 46.0, 520.0, 28.0).intersect(app.clip_rect()));
                text_fit(&clip, &l, x + 22.0, y + 58.0, Align2::LEFT_CENTER, &s, mono(), 13.0, 0.0, if on { G3 } else { G5 }, 500.0);
            }
            let st = status_name(&tk.status);
            let g = galley(&app, &l, &st, bc(), 14.0, 0.0, B);
            let tr = l.r(x + 18.0, y + 74.0, g.size().x / l.scale + 22.0, 22.0);
            let tq = skew_quad(tr, -12.0).to_vec();
            match tk.status.as_str() {
                "respondido" => {
                    app.add(Shape::convex_polygon(tq, if on { N } else { B }, Stroke::NONE));
                    app.galley(tr.center() - g.size() / 2.0, galley(&app, &l, &st, bc(), 14.0, 0.0, if on { B } else { N }), B);
                }
                _ => {
                    app.add(Shape::closed_line(tq, l.stroke(1.5, if tk.status == "cerrado" { G4 } else { fg })));
                    app.galley(tr.center() - g.size() / 2.0, galley(&app, &l, &st, bc(), 14.0, 0.0, if tk.status == "cerrado" { G4 } else { fg }), B);
                }
            }
            if ui.interact(r, ui.id().with(("tk", i)), egui::Sense::click()).clicked() && free {
                self.sel = i;
                sfx::nav("mover");
            }
        }

        // conversación
        let sx = 760.0 + 300.0 * (1.0 - t);
        let sheet = [l.p(sx, 228.0), l.p(sx + 1050.0, 242.0), l.p(sx + 1040.0, 1000.0), l.p(sx - 12.0, 986.0)];
        if d.list.get(self.sel).is_none() {
            geom::fill(&app, &sheet, Color32::from_rgb(0x14, 0x14, 0x16));
            app.add(Shape::closed_line(sheet.to_vec(), l.stroke(2.0, G3)));
            // rayas tenues
            let rc = app.with_clip_rect(l.r(sx, 236.0, 1040.0, 756.0).intersect(app.clip_rect()));
            for k in 0..40 {
                let xx = sx - 400.0 + k as f32 * 40.0;
                rc.line_segment([l.p(xx, 1000.0), l.p(xx + 500.0, 228.0)], l.stroke(1.0, Color32::from_white_alpha(6)));
            }
            // billete girado: contorno con muescas y una línea de puntos
            let cx = sx + 520.0;
            let cy = 470.0;
            let rot = egui::emath::Rot2::from_angle((-8.0f32).to_radians());
            let c = l.p(cx, cy);
            let tp = |x: f32, y: f32| c + rot * l.v(x - 110.0, y - 80.0);
            let mut pts = vec![tp(20.0, 30.0), tp(200.0, 30.0)];
            for i in 0..=8 { let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 8.0; pts.push(tp(200.0 - 18.0 * a.cos(), 80.0 + 18.0 * a.sin())); }
            pts.extend([tp(200.0, 130.0), tp(20.0, 130.0)]);
            for i in 0..=8 { let a = std::f32::consts::FRAC_PI_2 - i as f32 * std::f32::consts::PI / 8.0; pts.push(tp(20.0 + 18.0 * a.cos(), 80.0 + 18.0 * a.sin())); }
            app.add(Shape::closed_line(pts, l.stroke(6.0, B)));
            for i in 0..6 { app.line_segment([tp(150.0, 34.0 + i as f32 * 16.0), tp(150.0, 42.0 + i as f32 * 16.0)], l.stroke(4.0, G4)); }
            for (yy, w) in [(66.0, 72.0), (82.0, 56.0), (98.0, 64.0)] { app.line_segment([tp(48.0, yy), tp(48.0 + w, yy)], l.stroke(4.0, G4)); }
            let empty = d.list.is_empty();
            text(&app, &l, cx, 612.0, Align2::CENTER_CENTER, &if empty { tx("AÚN NO HAY TICKETS", "NO TICKETS YET") } else { tx("ELIGE UN TICKET", "PICK A TICKET") }, bc(), 54.0, 0.0, B);
            text(&app, &l, cx, 662.0, Align2::CENTER_CENTER, &if empty { tx("Si algo falla o tienes una idea, abre uno y te respondemos aquí.", "If something breaks or you have an idea, open one and we answer here.") } else { tx("Toca uno de la lista para ver la conversación, o abre uno nuevo.", "Pick one from the list to see the conversation, or open a new one.") }, inter(), 19.0, 0.0, G5);
            let cnt = |st: &str| d.list.iter().filter(|t| t.status == st).count();
            for (k, (st, es, en_)) in [("abierto", "ABIERTO", "OPEN"), ("respondido", "RESPONDIDO", "ANSWERED"), ("cerrado", "CERRADO", "CLOSED")].iter().enumerate() {
                let bx = cx - 270.0 + k as f32 * 180.0;
                let r = l.r(bx, 700.0, 170.0, 86.0);
                app.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), Color32::from_rgb(0x1C, 0x1C, 0x20), l.stroke(2.0, G3)));
                text(&app, &l, bx + 85.0, 732.0, Align2::CENTER_CENTER, &cnt(st).to_string(), bc(), 40.0, 0.0, B);
                text(&app, &l, bx + 85.0, 768.0, Align2::CENTER_CENTER, &tx(es, en_), mono(), 12.0, 3.0, G4);
            }
            if !d.admin {
                let g = galley(&app, &l, &tx("+ NUEVO TICKET [N]", "+ NEW TICKET [N]"), bc(), 24.0, 0.0, N);
                let bw = g.size().x / l.scale + 40.0;
                let (rb, _) = button(ui, &app, &l, cx - bw / 2.0, 820.0, &tx("+ NUEVO TICKET [N]", "+ NEW TICKET [N]"), true, 24.0, "tk_new2");
                if rb.clicked() && free {
                    self.new = Some(Anim::new(0.25));
                }
            }
            text(&app, &l, cx, 950.0, Align2::CENTER_CENTER, &tx("↑ ↓ ELEGIR · ENTER ABRIR", "↑ ↓ PICK · ENTER OPEN"), mono(), 13.0, 4.0, G4);
        } else {
            geom::fill(&app, &sheet.map(|v| v + l.v(-14.0, 14.0)), G3);
            geom::fill(&app, &sheet, B);
        }
        if let Some(tk) = d.list.get(self.sel) {
            let now = (tk.id.clone(), tk.msgs.len(), tk.status == "cerrado");
            if let Some((id, n, closed)) = &self.last {
                if *id == now.0 {
                    if now.1 > *n {
                        self.msg_at = Some(std::time::Instant::now());
                        if tk.msgs.last().is_some_and(|m| !m.mine) {
                            sfx::play("msg_recibido");
                        }
                    }
                    if now.2 && !closed {
                        self.solved_at = Some(Anim::new(0.35));
                        sfx::play("sello");
                    }
                } else {
                    self.msg_at = None;
                    self.solved_at = None;
                }
            }
            self.last = Some(now);
            if tk.status == "respondido" || !tk.msgs.is_empty() {
                act = act.or(Some(Action::Seen(tk.id.clone()))).filter(|_| true);
            }
            text(&app, &l, sx + 34.0, 260.0, Align2::LEFT_CENTER, &format!("TICKET #{} · {}", tk.id.trim_start_matches('#'), status_name(&tk.status)), mono(), 13.0, 4.0, G3);
            text(&app, &l, sx + 32.0, 296.0, Align2::LEFT_CENTER, &tk.subject, bcb(), 44.0, 0.0, N);
            app.line_segment([l.p(sx - 4.0, 352.0), l.p(sx + 1046.0, 366.0)], l.stroke(3.0, N));
            // mensajes, de abajo arriba
            let mut y = 880.0;
            let clip = app.with_clip_rect(l.r(sx, 370.0, 1040.0, 530.0).intersect(app.clip_rect()));
            let mt = self.msg_at.map(|t0| (t0.elapsed().as_secs_f32() / 0.3).clamp(0.0, 1.0)).unwrap_or(1.0);
            if mt < 1.0 {
                ctx.request_repaint();
            }
            for (mi, m) in tk.msgs.iter().rev().enumerate() {
                let w = 700.0;
                let job = egui::text::LayoutJob::simple(m.text.clone(), l.font(inter(), 18.0), if m.mine { B } else { N }, l.s(w - 40.0));
                let g = clip.layout_job(job);
                let h = g.size().y / l.scale + 50.0;
                y -= h;
                // el último mensaje entra desde su lado (zt_tickets)
                let slide = if mi == 0 { (1.0 - ease(mt)) * if m.mine { 60.0 } else { -60.0 } } else { 0.0 };
                let x = if m.mine { sx + 1010.0 - w } else { sx + 34.0 } + slide;
                let r = l.r(x, y, w, h - 10.0);
                let q = skew_quad(r, -1.0).to_vec();
                if m.mine {
                    clip.add(Shape::convex_polygon(q, N, Stroke::NONE));
                } else {
                    clip.add(Shape::convex_polygon(q, Color32::from_rgb(0xDA, 0xDA, 0xD6), Stroke::NONE));
                    clip.rect_filled(l.r(x - 4.0, y, 6.0, h - 10.0), 0.0, N);
                }
                let who = if m.mine { tx("TÚ", "YOU") } else { tx("SOPORTE", "SUPPORT") };
                text(&clip, &l, x + 20.0, y + 16.0, Align2::LEFT_CENTER, &format!("{who} · {}", m.when.to_uppercase()), mono(), 11.0, 3.0, if m.mine { G5 } else { G3 });
                clip.galley(l.p(x + 20.0, y + 30.0), g, N);
                y -= 12.0;
                if y < 380.0 {
                    break;
                }
            }
            app.line_segment([l.p(sx - 8.0, 904.0), l.p(sx + 1042.0, 914.0)], l.stroke(3.0, N));
            if tk.status != "cerrado" {
                let fr = l.r(sx + 26.0, 922.0, 600.0, 50.0);
                app.rect_stroke(fr, 0.0, l.stroke(3.0, N), egui::StrokeKind::Inside);
                let te = egui::TextEdit::singleline(d.reply)
                    .id(egui::Id::new(("p5tf", "tk_reply")))
                    .frame(egui::Frame::NONE)
                    .font(l.font(inter(), 18.0))
                    .text_color(N)
                    .hint_text(egui::RichText::new(tx("Escribe una respuesta… (Enter envía)", "Write a reply… (Enter sends)")).color(G4).font(l.font(inter(), 18.0)))
                    .desired_width(fr.width() - l.s(24.0));
                let resp = ui.put(fr.shrink2(l.v(12.0, 10.0)), te);
                let sent_enter = resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                let (rs, ws) = button_light(ui, &app, &l, sx + 644.0, 926.0, &tx("ENVIAR [ENTER]", "SEND [ENTER]"), true, 22.0, "tk_send");
                let (rc, _) = button_light(ui, &app, &l, sx + 660.0 + ws, 926.0, &tx("RESUELTO [X]", "SOLVED [X]"), false, 22.0, "tk_close");
                if (rs.clicked() || sent_enter) && !d.reply.trim().is_empty() {
                    act = Some(Action::Reply(tk.id.clone()));
                    sfx::play("enviar");
                }
                if rc.clicked() {
                    act = Some(Action::Close(tk.id.clone()));
                }
            } else {
                text(&app, &l, sx + 34.0, 948.0, Align2::LEFT_CENTER, &tx("Marcado como resuelto.", "Marked as solved."), inter(), 18.0, 0.0, G3);
                if d.admin {
                    let (ro, _) = button_light(ui, &app, &l, sx + 644.0, 926.0, &tx("REABRIR [O]", "REOPEN [O]"), true, 22.0, "tk_reopen");
                    if ro.clicked() {
                        act = Some(Action::Reopen(tk.id.clone()));
                    }
                }
                if let Some(a) = &self.solved_at {
                    stamp(&app, &l, l.p(sx + 820.0, 300.0), &tx("RESUELTO", "SOLVED"), a);
                    a.tick(&ctx);
                }
            }
        }
        if let Some((m, err)) = &d.msg {
            text(&app, &l, 124.0, 960.0, Align2::LEFT_CENTER, m, inter(), 16.0, 0.0, if *err { B } else { G5 });
        }
        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) && free {
            act = Some(Action::Back);
        }

        // ticket nuevo
        if let Some(a) = self.new {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(460.0, 220.0, 1000.0, 640.0);
            let mut close = false;
            egui::Area::new(egui::Id::new("tk_nuevo")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("TICKET NUEVO", "NEW TICKET"), bc(), 40.0, 0.0, N);
                text(&fg, &l, o.x + 40.0, o.y + 94.0, Align2::LEFT_CENTER, &tx("Cuéntanos qué pasa; te respondemos aquí y con un aviso.", "Tell us what happens; we answer here and with a notice."), inter(), 18.0, 0.0, G3);
                if !fresh && a.start.elapsed().as_secs_f32() < 0.3 && !ctx.text_edit_focused() {
                    focus_field(&ctx, "tk_asunto");
                }
                text_field(ui, &l, o.x + 40.0, o.y + 130.0, 920.0, &tx("ASUNTO", "SUBJECT"), d.subject, "", "tk_asunto");
                let br = l.r(o.x + 40.0, o.y + 210.0, 920.0, 200.0);
                fg.rect_filled(br, 0.0, N);
                let te = egui::TextEdit::multiline(d.body)
                    .id(egui::Id::new(("p5tf", "tk_texto")))
                    .frame(egui::Frame::NONE)
                    .font(l.font(inter(), 18.0))
                    .text_color(B)
                    .hint_text(egui::RichText::new(tx("¿Qué pasa? ¿Cuándo empezó? ¿Qué estabas haciendo?", "What happens? When did it start? What were you doing?")).color(G4).font(l.font(inter(), 18.0)))
                    .desired_width(br.width() - l.s(28.0))
                    .desired_rows(6);
                ui.put(br.shrink(l.s(14.0)), te);
                fg.rect_filled(l.r(o.x + 36.0, o.y + 432.0, 74.0, 38.0), 0.0, N);
                if switch(ui, &fg, &l, o.x + 40.0, o.y + 436.0, *d.diag, "tk_diag") {
                    *d.diag = !*d.diag;
                }
                text(&fg, &l, o.x + 124.0, o.y + 444.0, Align2::LEFT_CENTER, &tx("ADJUNTAR EL DIAGNÓSTICO Y EL REGISTRO", "ATTACH DIAGNOSTICS AND LOG"), bcb(), 20.0, 0.0, N);
                text(&fg, &l, o.x + 124.0, o.y + 468.0, Align2::LEFT_CENTER, &tx("Ayuda mucho a encontrar el fallo. No incluye contraseñas ni tus archivos.", "It helps a lot to find the problem. No passwords or files."), inter(), 15.0, 0.0, G3);
                let ok = !d.subject.trim().is_empty() && !d.body.trim().is_empty() && !d.sending;
                let (rb, w) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 560.0, &if d.sending { tx("ENVIANDO…", "SENDING…") } else { tx("ENVIAR TICKET", "SEND TICKET") }, true, 24.0, "tk_ok");
                let (rc, _) = button_light(ui, &fg, &l, o.x + 60.0 + w, o.y + 560.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 24.0, "tk_no");
                if rb.clicked() && ok {
                    act = Some(Action::New);
                    sfx::play("enviar");
                    close = true;
                }
                if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape))) {
                    close = true;
                }
            });
            if close {
                self.new = None;
                sfx::play("cerrar");
            }
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        match &act {
            Some(Action::Refresh) if input => self.flash = Some((tx("✓ LISTA ACTUALIZADA", "✓ LIST REFRESHED"), std::time::Instant::now())),
            Some(Action::ToggleClosed) if input => {
                let m = if d.closed == 0 { tx("NO HAY TICKETS CERRADOS", "NO CLOSED TICKETS") } else if d.show_closed { tx(&format!("{} CERRADOS OCULTOS", d.closed), &format!("{} CLOSED HIDDEN", d.closed)) } else { tx(&format!("{} CERRADOS A LA VISTA", d.closed), &format!("{} CLOSED SHOWN", d.closed)) };
                self.flash = Some((m, std::time::Instant::now()));
            }
            _ => {}
        }
        if input { act } else { None }
    }
}
