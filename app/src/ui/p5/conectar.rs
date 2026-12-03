//! P-20 · Conectar (prototipo `m3_conectar.html`): radar con tus PCs, ficha del elegido, lista,
//! «+ Añadir un PC» y «Entrar con un código».

use super::*;
use eframe::egui;
use egui::{Align2, Key, vec2};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Off,
    /// Encendido pero con Bridge;Gate cerrado (se abre al conectar).
    Closed,
    /// Jugando en otro PC (no se puede usar).
    Away,
    /// Alguien lo usa en persona: te unes como jugador.
    InUse,
    Playing,
    Free,
}

pub struct Pc {
    pub id: String,
    pub label: String,
    pub state: State,
    pub game: String,
    pub players: u32,
    pub can_join: bool,
    pub can_wake: bool,
    /// Encendiéndose: segundos desde que se pidió.
    pub waking: Option<u64>,
}

pub struct Data<'a> {
    pub pcs: Vec<Pc>,
    pub notices: usize,
    pub msg: String,
    pub busy: bool,
    pub code: &'a mut String,
    pub code_pw: &'a mut String,
    /// Mensaje del servidor (texto, ¿error?).
    pub server_msg: Option<(String, bool)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Connect(String),
    Wake(String),
    StopWaking,
    Settings(String),
    Add,
    JoinCode,
}

pub struct Conectar {
    enter: Anim,
    sel: usize,
    sel_id: Option<String>,
    code: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    start: std::time::Instant,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

const C: (f32, f32) = (623.0, 575.0);
const R: f32 = 390.0;

fn hash01(s: &str) -> f32 {
    let mut h: u32 = 2166136261;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    (h % 10000) as f32 / 10000.0
}

fn state_text(s: State) -> String {
    match s {
        State::Off => tx("APAGADO", "OFF"),
        State::Closed => tx("BRIDGE;GATE CERRADO", "BRIDGE;GATE CLOSED"),
        State::Away => tx("JUGANDO EN OTRO PC", "PLAYING ON ANOTHER PC"),
        State::InUse => tx("EN USO", "IN USE"),
        State::Playing => tx("JUGANDO", "PLAYING"),
        State::Free => tx("EN LÍNEA", "ONLINE"),
    }
}

impl Conectar {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { enter: Anim::new(0.6), sel: 0, sel_id: None, code: None, logo, start: std::time::Instant::now() }
    }

    pub fn reenter(&mut self) {
        self.enter = Anim::new(0.6);
    }

    fn select(&mut self, i: usize, n: usize) {
        if n > 0 && i.min(n - 1) != self.sel {
            self.sel = i.min(n - 1);
            sfx::nav("mover");
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let n = d.pcs.len();
        if let Some(id) = &self.sel_id {
            if let Some(i) = d.pcs.iter().position(|p| &p.id == id) {
                self.sel = i;
            }
        }
        if n > 0 && self.sel >= n {
            self.sel = n - 1;
        }
        let mut act = None;
        sfx::keys(&ctx);
        let dialog = self.code.is_some();
        let typing = ctx.text_edit_focused();
        if input && !dialog && !typing {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
            for _ in 0..k(Key::ArrowDown) + k(Key::ArrowRight) {
                self.select(self.sel + 1, n);
            }
            for _ in 0..k(Key::ArrowUp) + k(Key::ArrowLeft) {
                self.select(self.sel.saturating_sub(1), n);
            }
            match scroll_steps(&ctx, "p5_con") {
                s if s > 0 => self.select(self.sel + 1, n),
                s if s < 0 => self.select(self.sel.saturating_sub(1), n),
                _ => {}
            }
            if k(Key::N) > 0 {
                act = Some(Action::Add);
            }
            if k(Key::C) > 0 {
                self.code = Some(Anim::new(0.25));
                sfx::play("abrir");
            }
            if let Some(pc) = d.pcs.get(self.sel) {
                if k(Key::Enter) > 0 {
                    act = self.primary(pc, d.busy);
                }
                if k(Key::A) > 0 {
                    act = Some(Action::Settings(pc.id.clone()));
                }
            }
            if k(Key::Escape) > 0 || k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        self.sel_id = d.pcs.get(self.sel).map(|p| p.id.clone());

        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let on = d.pcs.iter().filter(|p| p.state != State::Off).count();
        let status = if !d.msg.is_empty() {
            d.msg.clone()
        } else if en() {
            format!("CONNECT :: {n} PCs in your account · {on} online")
        } else {
            format!("CONECTAR :: {n} PCs en tu cuenta · {on} en línea")
        };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.6).clamp(0.0, 1.0)) };
        self.title(&app, &l);
        let blips = self.radar(ui, &app, &l, &d.pcs, t);
        if let Some(i) = blips {
            self.select(i, n);
        }
        if back_button(ui, &app, &l, 96.0, 974.0, &tx("[<] VOLVER", "[<] BACK")) {
            act = Some(Action::Back);
        }

        // ---- derecha
        let rx = 1184.0 + 300.0 * (1.0 - t);
        if let Some(pc) = d.pcs.get(self.sel) {
            if let Some(a) = self.card(ui, &app, &l, rx, pc, d.busy) {
                act = Some(a);
            }
        } else {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(600.0);
            job.append(&tx("Aún no tienes otros PCs en tu cuenta. Instala Bridge;Gate en otro PC y añádelo con N, o entra en la partida de alguien con un código (C).", "You don't have other PCs in your account yet. Install Bridge;Gate on another PC and add it with N, or join someone's game with a code (C)."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 24.0), color: G5, line_height: Some(l.s(34.0)), ..Default::default() });
            app.galley(l.p(rx, 230.0), app.layout_job(job), G5);
        }
        // lista
        let ly = 614.0;
        for (i, pc) in d.pcs.iter().enumerate().take(5) {
            let y = ly + i as f32 * 32.0;
            let r = l.r(rx, y, 600.0, 30.0);
            if i == self.sel {
                app.rect_filled(r, 0.0, Color32::from_rgb(0x1A, 0x1A, 0x1E));
                app.rect_filled(l.r(rx, y, 3.0, 30.0), 0.0, B);
            }
            let c = if i == self.sel { B } else { G5 };
            text(&app, &l, rx + 24.0, y + 15.0, Align2::LEFT_CENTER, &pc.label.to_uppercase(), mono(), 15.0, 2.0, c);
            text(&app, &l, rx + 180.0, y + 15.0, Align2::LEFT_CENTER, &state_text(pc.state), mono(), 15.0, 2.0, if i == self.sel { B } else { G4 });
            let extra = if pc.game.is_empty() { String::new() } else { pc.game.to_uppercase() };
            let clip = app.with_clip_rect(l.r(rx + 400.0, y, 190.0, 30.0));
            text(&clip, &l, rx + 585.0, y + 15.0, Align2::RIGHT_CENTER, &extra, mono(), 14.0, 1.0, G4);
            let resp = ui.interact(r, ui.id().with(("con_fila", i)), egui::Sense::click());
            if resp.clicked() {
                self.select(i, n);
            }
            if resp.double_clicked() {
                act = self.primary(pc, d.busy);
            }
        }
        if n > 5 {
            text(&app, &l, rx + 24.0, ly + 5.0 * 32.0 + 12.0, Align2::LEFT_CENTER, &format!("+{} · ↑↓", n - 5), mono(), 14.0, 2.0, G4);
        }
        if dashed_button(ui, &app, &l, rx, 806.0, &tx("+ AÑADIR UN PC [N]", "+ ADD A PC [N]"), "con_add") {
            act = Some(Action::Add);
        }
        let (rc, _) = button(ui, &app, &l, rx + 300.0, 804.0, &tx("ENTRAR CON UN CÓDIGO [C]", "JOIN WITH A CODE [C]"), false, 22.0, "con_cod");
        if rc.clicked() {
            self.code = Some(Anim::new(0.25));
            sfx::play("abrir");
        }
        if let Some((m, err)) = &d.server_msg {
            text(&app, &l, rx, 880.0, Align2::LEFT_CENTER, m, inter(), 18.0, 0.0, if *err { B } else { G5 });
        }
        keys_help(&app, &l, &[("↑↓", &tx("elegir", "pick")), ("ENTER", &tx("conectar", "connect")), ("A", &tx("ajustes", "settings")), ("ESC", &tx("volver", "back"))]);

        if let Some(a) = self.code_dialog(ui, &l, screen, d.code, d.code_pw) {
            act = Some(a);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        if !input {
            return None;
        }
        act
    }

    fn primary(&self, pc: &Pc, busy: bool) -> Option<Action> {
        match pc.state {
            State::Off if pc.waking.is_some() => Some(Action::StopWaking),
            State::Off if pc.can_wake => Some(Action::Wake(pc.id.clone())),
            State::Off | State::Away => {
                sfx::play("error");
                None
            }
            _ if pc.can_join && !busy => Some(Action::Connect(pc.id.clone())),
            _ => None,
        }
    }

    /// «CONECTAR» en letras recortadas, en vertical.
    fn title(&self, p: &Painter, l: &Lienzo) {
        let word = tx("CONECTAR", "CONNECT");
        let mut s: u64 = 23;
        let mut r = || {
            s = (s * 9301 + 49297) % 233280;
            s as f32 / 233280.0
        };
        let fams = [bc(), cormorant(), bc(), inter(), bcb()];
        let mut y = 500.0;
        for (i, c) in word.chars().enumerate() {
            let low = i > 0 && r() < 0.45;
            let ch: String = if low { c.to_lowercase().collect() } else { c.to_string() };
            let fi = ((r() * 5.0).floor() as usize).min(4);
            let size = (60.0 * if i == 0 { 1.1 } else { 0.82 + r() * 0.3 }).round();
            let inv = r() < 0.22;
            let rot = -90.0 + (r() - 0.5) * 8.0;
            let (fg, bg) = if inv { (N, Some(B)) } else { (B, None) };
            let g = galley(p, l, &ch, fams[fi].clone(), size, 0.0, fg);
            let w = g.size().x / l.scale + if inv { 8.0 } else { 4.0 };
            let h = size * 0.95;
            let center = l.p(134.0, y - w / 2.0);
            if let Some(bg) = bg {
                let m = geom::Af::translate(center.x, center.y).then(geom::Af::rotate(rot));
                let (hw, hh) = (l.s(w) / 2.0, l.s(h) / 2.0);
                geom::fill(p, &[m.t(-hw, -hh), m.t(hw, -hh), m.t(hw, hh), m.t(-hw, hh)], bg);
            }
            text_rot(p, center, g, rot, fg);
            y -= w;
        }
    }

    /// Radar: anillos, marcas, barrido que gira, tú en el centro y un rombo por PC.
    /// Devuelve el PC pulsado.
    fn radar(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, pcs: &[Pc], t: f32) -> Option<usize> {
        let (cx, cy) = C;
        let c = l.p(cx, cy);
        let rr = R * (0.6 + 0.4 * t);
        p.circle_filled(c, l.s(rr), Color32::from_rgb(0x0C, 0x0C, 0x0E));
        let g2 = Color32::from_rgb(0x2C, 0x2C, 0x31);
        for k in [0.25f32, 0.5, 0.75] {
            p.circle_stroke(c, l.s(rr * k), l.stroke(1.5, g2));
        }
        p.circle_stroke(c, l.s(rr * 0.12), l.stroke(1.0, g2));
        p.line_segment([l.p(cx - rr, cy), l.p(cx + rr, cy)], l.stroke(1.5, g2));
        p.line_segment([l.p(cx, cy - rr), l.p(cx, cy + rr)], l.stroke(1.5, g2));
        // barrido
        let a0 = if reduce_motion() { 30.0 } else { self.start.elapsed().as_secs_f32() * 60.0 % 360.0 };
        for k in 0..24 {
            let a = (a0 - k as f32 * 1.5).to_radians();
            let b = (a0 - (k + 1) as f32 * 1.5).to_radians();
            let alpha = (60.0 * (1.0 - k as f32 / 24.0)) as u8;
            let col = Color32::from_rgba_unmultiplied(220, 220, 225, alpha);
            p.add(Shape::convex_polygon(vec![c, c + vec2(a.cos(), a.sin()) * l.s(rr), c + vec2(b.cos(), b.sin()) * l.s(rr)], col, Stroke::NONE));
        }
        let a = a0.to_radians();
        p.line_segment([c, c + vec2(a.cos(), a.sin()) * l.s(rr)], l.stroke(2.0, Color32::from_gray(180)));
        // borde y marcas
        p.circle_stroke(c, l.s(rr), l.stroke(4.0, B));
        for k in 0..36 {
            let a = (k as f32 * 10.0).to_radians();
            let len = if k % 3 == 0 { 22.0 } else { 10.0 };
            let (u, v) = (vec2(a.cos(), a.sin()), rr);
            p.line_segment([c + u * l.s(v - len), c + u * l.s(v)], l.stroke(if k % 9 == 0 { 3.0 } else { 2.0 }, B));
        }
        for (lab, dx, dy) in [("0°", 0.0, -rr - 22.0), ("90°", rr + 30.0, 0.0), ("180°", 0.0, rr + 26.0), ("270°", -rr - 34.0, 0.0)] {
            text(p, l, cx + dx, cy + dy, Align2::CENTER_CENTER, lab, mono(), 14.0, 1.0, G4);
        }
        text(p, l, 214.0, 157.0, Align2::LEFT_CENTER, &format!("{} {:03}° · {} {}", tx("AZIMUT", "AZIMUTH"), (a0 as i32 + 90) % 360, tx("EQUIPOS", "DEVICES"), pcs.len()), mono(), 14.0, 3.0, G4);
        // tú
        let star = |r1: f32, r2: f32| -> Vec<Pos2> {
            (0..10).map(|i| {
                let a = (i as f32 * 36.0 - 90.0).to_radians();
                let r = if i % 2 == 0 { r1 } else { r2 };
                c + vec2(a.cos(), a.sin()) * l.s(r)
            }).collect()
        };
        geom::fill(p, &star(30.0, 13.0), Color32::from_rgb(0x55, 0x55, 0x5B));
        geom::line(p, &star(30.0, 13.0), true, l.stroke(3.0, Color32::BLACK));
        text(p, l, cx, cy + 52.0, Align2::CENTER_CENTER, &tx("TÚ", "YOU"), mono(), 14.0, 2.0, B);
        // PCs
        let mut clicked = None;
        for (i, pc) in pcs.iter().enumerate() {
            let ang = (hash01(&pc.id) * 360.0).to_radians();
            let dist = match pc.state {
                State::Free | State::Playing => 0.35,
                State::InUse => 0.55,
                State::Closed => 0.7,
                State::Away => 0.8,
                State::Off => 0.88,
            } * rr;
            let pos = pos2(cx + ang.cos() * dist, cy + ang.sin() * dist);
            let pp = l.p(pos.x, pos.y);
            let on = i == self.sel;
            let d = l.s(if on { 14.0 } else { 12.0 });
            let dia = vec![pp + vec2(0.0, -d), pp + vec2(d, 0.0), pp + vec2(0.0, d), pp + vec2(-d, 0.0)];
            let off = pc.state == State::Off;
            if on {
                // línea a ti, círculo y esquinas
                let n_seg = 12;
                for k in (0..n_seg).step_by(2) {
                    let a = c + (pp - c) * (k as f32 / n_seg as f32);
                    let b = c + (pp - c) * ((k + 1) as f32 / n_seg as f32);
                    p.line_segment([a, b], l.stroke(4.0, B));
                }
                p.circle_stroke(pp, l.s(22.0), l.stroke(3.0, G5));
                let s = 34.0;
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let corner = pp + l.v(sx * s, sy * s);
                    p.line_segment([corner, corner - l.v(sx * 12.0, 0.0)], l.stroke(4.0, B));
                    p.line_segment([corner, corner - l.v(0.0, sy * 12.0)], l.stroke(4.0, B));
                }
                p.add(Shape::convex_polygon(dia.clone(), B, l.stroke(3.0, Color32::BLACK)));
            } else if off {
                geom::line(p, &dia, true, l.stroke(2.0, G4));
            } else {
                p.add(Shape::convex_polygon(dia.clone(), Color32::from_gray(120), l.stroke(2.0, Color32::BLACK)));
            }
            let right = pos.x >= cx;
            let (lx, al) = if right { (pos.x + 28.0, Align2::LEFT_BOTTOM) } else { (pos.x - 28.0, Align2::RIGHT_BOTTOM) };
            let col = if on { B } else if off { G3 } else { G4 };
            text(p, l, lx, pos.y - 4.0, al, &pc.label.to_uppercase(), inter(), 20.0, 0.0, col);
            let sub = if let Some(s) = pc.waking { format!("{} {}:{:02}", tx("ENCENDIENDO", "TURNING ON"), s / 60, s % 60) } else if off { tx("SIN SEÑAL", "NO SIGNAL") } else { state_text(pc.state) };
            let al2 = if right { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
            text(p, l, lx, pos.y + 2.0, al2, &sub, mono(), 12.0, 1.0, if on { G5 } else { G3 });
            let hit = Rect::from_center_size(pp, l.v(60.0, 60.0));
            let resp = ui.interact(hit, ui.id().with(("con_blip", i)), egui::Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// Ficha blanca del PC elegido.
    fn card(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, pc: &Pc, busy: bool) -> Option<Action> {
        let mut act = None;
        // «■ OBJETIVO FIJADO»
        let tr = text(p, l, x + 30.0, 188.0, Align2::LEFT_CENTER, &format!("■ {}", tx("OBJETIVO FIJADO", "TARGET LOCKED")), mono(), 15.0, 4.0, B);
        p.rect_stroke(tr.expand2(l.v(12.0, 6.0)), 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
        let (x0, y0, w, h) = (x - 4.0, 216.0, 600.0, 350.0);
        let poly = |dx: f32, dy: f32| vec![l.p(x0 + dx, y0 + 8.0 + dy), l.p(x0 + w - 36.0 + dx, y0 - 10.0 + dy), l.p(x0 + w + dx, y0 + 14.0 + dy), l.p(x0 + w + 6.0 + dx, y0 + h - 12.0 + dy), l.p(x0 + 10.0 + dx, y0 + h + dy)];
        geom::fill(p, &poly(14.0, 14.0), Color32::from_rgb(0x5A, 0x5A, 0x60));
        geom::fill(p, &poly(0.0, 0.0), B);
        // nombre (Inter engordada, recortado)
        let gt = galley(p, l, &pc.label.to_uppercase(), inter(), 66.0, -3.0, N);
        let clip = p.with_clip_rect(l.r(x0 + 20.0, y0 + 20.0, w - 40.0, 90.0).intersect(p.clip_rect()));
        for k in 0..=5 {
            clip.galley(l.p(x0 + 28.0 + 0.6 * k as f32, y0 + 26.0), gt.clone(), N);
        }
        // estado
        let st = state_text(pc.state);
        let gs = galley(p, l, &st, bc(), 20.0, 0.0, B);
        let sr = l.r(x0 + 30.0, y0 + 112.0, gs.size().x / l.scale + 24.0, 30.0);
        p.rect_filled(sr, 0.0, N);
        p.galley(sr.center() - gs.size() / 2.0, gs, B);
        // datos
        let mut rows: Vec<(String, String)> = Vec::new();
        if !pc.game.is_empty() {
            rows.push((tx("JUGANDO", "PLAYING"), pc.game.clone()));
        }
        if pc.players > 0 {
            rows.push((tx("JUGADORES", "PLAYERS"), pc.players.to_string()));
        }
        rows.push((tx("SE ABRE", "OPENS"), match pc.state {
            State::Closed => tx("al conectar", "when you connect"),
            State::Off if pc.can_wake => tx("lo encendemos a distancia", "we turn it on remotely"),
            State::Off => tx("enciéndelo a mano", "turn it on by hand"),
            State::Away => tx("cuando deje el otro PC", "when it leaves the other PC"),
            State::InUse => tx("como un jugador más", "as one more player"),
            _ => tx("ya", "now"),
        }));
        for (k, (a, b)) in rows.iter().enumerate() {
            let yy = y0 + 166.0 + k as f32 * 24.0;
            text(p, l, x0 + 32.0, yy, Align2::LEFT_CENTER, a, mono(), 14.0, 2.0, G3);
            text(p, l, x0 + 170.0, yy, Align2::LEFT_CENTER, b, mono(), 15.0, 1.0, N);
        }
        // botones
        let label = match pc.state {
            State::Off if pc.waking.is_some() => tx("DEJAR DE ESPERAR", "STOP WAITING"),
            State::Off => tx("ENCENDER Y JUGAR", "TURN ON AND PLAY"),
            State::InUse => tx("UNIRME COMO JUGADOR", "JOIN AS A PLAYER"),
            State::Away => tx("NO DISPONIBLE", "UNAVAILABLE"),
            _ => tx("CONECTAR", "CONNECT"),
        };
        let enabled = match pc.state {
            State::Off => pc.can_wake || pc.waking.is_some(),
            State::Away => false,
            _ => pc.can_join && !busy,
        };
        let by = y0 + h - 78.0;
        let pre = galley(p, l, "[>] ", mono(), 18.0, 0.0, B);
        let gl = galley(p, l, &label, bc(), 26.0, 0.0, if enabled { B } else { G4 });
        let bw = gl.size().x / l.scale + pre.size().x / l.scale + 44.0;
        let br = l.r(x0 + 30.0, by, bw, 46.0);
        let q = skew_quad(br, -12.0).to_vec();
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(q, if enabled { N } else { G5 }, Stroke::NONE));
        p.galley(pos2(br.left() + l.s(20.0), br.center().y - pre.size().y / 2.0), pre.clone(), B);
        p.galley(pos2(br.left() + l.s(20.0) + pre.size().x, br.center().y - gl.size().y / 2.0), gl, B);
        let r1 = ui.interact(br, ui.id().with("con_conectar"), egui::Sense::click());
        if r1.hovered() && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r1.clicked() {
            act = self.primary(pc, busy);
        }
        let ga = galley(p, l, &tx("AJUSTES [A]", "SETTINGS [A]"), bc(), 22.0, 0.0, N);
        let ar = l.r(x0 + 30.0 + bw + 24.0, by + 4.0, ga.size().x / l.scale + 30.0, 40.0);
        p.add(Shape::convex_polygon(skew_quad(ar, -12.0).to_vec(), Color32::TRANSPARENT, l.stroke(3.0, N)));
        p.galley(ar.center() - ga.size() / 2.0, ga, N);
        let r2 = ui.interact(ar, ui.id().with("con_ajustes"), egui::Sense::click());
        if r2.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r2.clicked() {
            act = Some(Action::Settings(pc.id.clone()));
        }
        act
    }

    /// Diálogo «Entrar con un código»: código + contraseña.
    fn code_dialog(&mut self, ui: &mut egui::Ui, l: &Lienzo, screen: Rect, code: &mut String, pw: &mut String) -> Option<Action> {
        let a = self.code?;
        let ctx = ui.ctx().clone();
        let fresh = a.start.elapsed().as_secs_f32() < 0.05;
        let r = l.r(560.0, 330.0, 800.0, 380.0);
        let mut out = None;
        let area = egui::Area::new(egui::Id::new("con_codigo_capa")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
            ui.set_min_size(screen.size());
            let fg = ui.painter().clone();
            dialog_box(&fg, l, screen, r, &a);
            a.tick(&ctx);
            let o = l.inv(r.min);
            text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("ENTRAR CON UN CÓDIGO", "JOIN WITH A CODE"), bc(), 40.0, 0.0, N);
            text(&fg, l, o.x + 40.0, o.y + 96.0, Align2::LEFT_CENTER, &tx("Para entrar en la partida de alguien: te lo da quien te invita.", "To join someone's game: the person inviting you gives it to you."), inter(), 18.0, 0.0, G3);
            // (el foco, un fotograma después: la tecla C que lo abrió no se escribe en el campo)
            if !fresh && !ctx.text_edit_focused() && code.is_empty() && pw.is_empty() && a.start.elapsed().as_secs_f32() < 0.3 {
                ctx.memory_mut(|m| m.request_focus(egui::Id::new(("p5tf", "con_codigo"))));
            }
            let r1 = text_field(ui, l, o.x + 40.0, o.y + 140.0, 720.0, &tx("CÓDIGO", "CODE"), code, "ABC123", "con_codigo");
            let r2 = text_field(ui, l, o.x + 40.0, o.y + 196.0, 720.0, &tx("CLAVE", "PASSWORD"), pw, &tx("si tiene", "if any"), "con_clave");
            let enter = !fresh && ctx.input(|i| i.key_pressed(Key::Enter)) && (r1.lost_focus() || r2.lost_focus() || !ctx.text_edit_focused());
            let (rb, w) = button_light(ui, &fg, l, o.x + 40.0, o.y + 280.0, &tx("ENTRAR", "JOIN"), true, 26.0, "con_entrar");
            let (rc, _) = button_light(ui, &fg, l, o.x + 60.0 + w, o.y + 280.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 26.0, "con_cancelar");
            if (rb.clicked() || enter) && !code.trim().is_empty() {
                out = Some(Action::JoinCode);
            }
            if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape))) {
                out = Some(Action::Back);
            }
        });
        let _ = area;
        match out {
            Some(Action::Back) => {
                self.code = None;
                sfx::play("cerrar");
                None
            }
            Some(a) => {
                self.code = None;
                Some(a)
            }
            None => None,
        }
    }
}
