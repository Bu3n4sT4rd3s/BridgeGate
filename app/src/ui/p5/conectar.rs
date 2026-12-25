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
    /// De un amigo (su nombre); vacío si es tuyo. Solo se puede encender: se entra con su invitación.
    pub owner: String,
    /// Ping (ms) si se sabe; «LAN» o «INTERNET».
    pub ping: Option<u32>,
    pub net: String,
    /// Lo que publica de su equipo (vacío si no se sabe).
    pub gpu: String,
    pub cpu: String,
    pub res: String,
    /// «4 h 12 min» encendido (si está encendido y se sabe).
    pub up: Option<String>,
    /// Calidad de este PC: 0 auto · 1 720 · 2 1080 · 3 1440 · otro valor = a mano.
    pub quality: usize,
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
    /// Código de sala creado en «Compartir este PC» (si hay).
    pub my_code: Option<String>,
    /// Interruptores de la conexión: pantalla virtual, audio, mandos.
    pub toggles: [bool; 3],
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
    Quality(String, usize),
    /// Cambiar un interruptor (0 pantalla virtual, 1 audio, 2 mandos).
    Toggle(usize),
}

pub struct Conectar {
    enter: Anim,
    sel: usize,
    sel_id: Option<String>,
    code: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    start: std::time::Instant,
    /// Cuándo se eligió el PC actual (ficha, guía y nombre que se descifra).
    sel_t: std::time::Instant,
    sel_pos: Option<Pos2>,
    /// Ruido que deja el barrido: (x, y, nacido).
    noise: Vec<(f32, f32, f32)>,
    seed: u32,
    passed: Vec<bool>,
    glow: Option<std::time::Instant>,
}

fn lerp_col(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Línea discontinua (stroke-dasharray / dashoffset, en píxeles).
fn dashed(p: &Painter, a: Pos2, b: Pos2, on: f32, off: f32, offset: f32, st: Stroke) {
    let len = a.distance(b);
    if len <= 0.0 || on + off <= 0.0 {
        return;
    }
    let dir = (b - a) / len;
    let per = on + off;
    let mut s = -offset.rem_euclid(per);
    while s < len {
        let (s0, s1) = (s.max(0.0), (s + on).min(len));
        if s1 > s0 {
            p.line_segment([a + dir * s0, a + dir * s1], st);
        }
        s += per;
    }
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
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.6), sel: 0, sel_id: None, code: None, logo, start: std::time::Instant::now(), sel_t: std::time::Instant::now(), sel_pos: None, noise: Vec::new(), seed: 12345, passed: Vec::new(), glow: None }
    }

    pub fn reenter(&mut self) {
        self.enter = Anim::new(0.6);
        self.sel_t = std::time::Instant::now();
    }

    fn select(&mut self, i: usize, n: usize) {
        if n > 0 && i.min(n - 1) != self.sel {
            self.sel = i.min(n - 1);
            self.sel_t = std::time::Instant::now();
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
                if k(Key::A) > 0 && pc.owner.is_empty() {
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
        if let Some(i) = self.radar(ui, &app, &l, &d.pcs, t) {
            self.select(i, n);
        }
        if back_button(ui, &app, &l, 96.0, 974.0, &tx("[<] VOLVER", "[<] BACK")) {
            act = Some(Action::Back);
        }
        // «TU CÓDIGO» (solo si hay uno creado)
        if let Some(c) = &d.my_code {
            let gc = galley(&app, &l, c, mono(), 15.0, 2.0, B);
            let w = gc.size().x / l.scale + 24.0;
            let r = l.r(1814.0 - w, 128.0, w, 26.0);
            app.rect_stroke(r, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
            app.galley(r.center() - gc.size() / 2.0, gc, B);
            text(&app, &l, 1814.0 - w - 10.0, 141.0, Align2::RIGHT_CENTER, &tx("TU CÓDIGO", "YOUR CODE"), mono(), 15.0, 2.0, G4);
        }

        // ---- derecha
        let rx = 1184.0 + 300.0 * (1.0 - t);
        if let Some(pc) = d.pcs.get(self.sel) {
            self.guide(&app, &l, rx);
            if let Some(a) = self.card(ui, &app, &l, rx, pc, d.busy) {
                act = Some(a);
            }
        } else {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(600.0);
            job.append(&tx("Aún no tienes otros PCs en tu cuenta. Instala Bridge;Gate en otro PC y añádelo con N, o entra en la sala de alguien con un código (C).", "You don't have other PCs in your account yet. Install Bridge;Gate on another PC and add it with N, or join someone's room with a code (C)."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 24.0), color: G5, line_height: Some(l.s(34.0)), ..Default::default() });
            app.galley(l.p(rx, 230.0), app.layout_job(job), G5);
        }
        // lista (zz3_ronda ?p=2): cabecera, filas inclinadas con rombo de estado; la elegida, blanca
        let ly = 596.0;
        text(&app, &l, rx - 4.0, ly, Align2::LEFT_CENTER, &tx(&format!("TUS PCS · {n}"), &format!("YOUR PCS · {n}")), mono(), 14.0, 5.0, G4);
        if n > 1 {
            text(&app, &l, 1800.0, ly, Align2::RIGHT_CENTER, &tx("↑ ↓ ELEGIR", "↑ ↓ PICK"), mono(), 14.0, 5.0, G4);
        }
        app.line_segment([l.p(rx - 4.0, ly + 16.0), l.p(1800.0, ly + 16.0)], l.stroke(2.0, G3));
        const VIS: usize = 3;
        let first = self.sel.saturating_sub(VIS - 1).min(n.saturating_sub(VIS));
        let rw = 1800.0 - rx;
        for (i, pc) in d.pcs.iter().enumerate().skip(first).take(VIS) {
            let y = ly + 30.0 + (i - first) as f32 * 52.0;
            let s = i == self.sel;
            let r = l.r(rx - 4.0, y, rw, 46.0);
            if s && self.code.is_none() {
                // (mando: la cruceta mueve la lista; pasado el principio o el final, a los botones)
                own_list(OwnList { vertical: true, horizontal: true, anchor: r, first: i == 0, last: i + 1 == n });
            }
            let resp = ui.interact(r, ui.id().with(("con_fila", i)), egui::Sense::click());
            hover_own(&resp);
            let hov = resp.hovered() && !s;
            let r2 = if hov { r.translate(l.v(6.0, 0.0)) } else { r };
            let bg = if s { B } else if hov { Color32::from_rgb(0x22, 0x22, 0x26) } else { Color32::from_rgb(0x16, 0x16, 0x19) };
            app.add(Shape::convex_polygon(skew_quad(r2, -6.0).to_vec(), bg, Stroke::NONE));
            let ox = l.inv(r2.min).x;
            let (cn, cs) = if s { (N, N) } else { (B, G5) };
            // rombo: lleno si está encendido, hueco si no
            let dc = l.p(ox + 20.0, y + 23.0);
            let dd = l.s(6.0);
            let dq = vec![dc + vec2(0.0, -dd), dc + vec2(dd, 0.0), dc + vec2(0.0, dd), dc + vec2(-dd, 0.0)];
            if pc.state == State::Off {
                app.add(Shape::closed_line(dq, l.stroke(2.0, if s { N } else { G4 })));
            } else {
                app.add(Shape::convex_polygon(dq, cn, Stroke::NONE));
            }
            let nclip = app.with_clip_rect(l.r(ox + 40.0, y, rw * 0.42, 46.0));
            text(&nclip, &l, ox + 40.0, y + 23.0, Align2::LEFT_CENTER, &pc.label.to_uppercase(), bc(), 24.0, 0.0, cn);
            let sclip = app.with_clip_rect(l.r(ox + 40.0 + rw * 0.42, y, rw * 0.4, 46.0));
            text(&sclip, &l, ox + 48.0 + rw * 0.42, y + 23.0, Align2::LEFT_CENTER, &state_text(pc.state).to_uppercase(), mono(), 15.0, 2.0, cs);
            let extra = match pc.ping {
                Some(ms) => format!("{ms} MS"),
                None => "—".into(),
            };
            text(&app, &l, ox + rw - 16.0, y + 23.0, Align2::RIGHT_CENTER, &extra, bc(), 20.0, 0.0, cn);
            if hover_pick(ui, &resp) || resp.clicked() {
                self.select(i, n);
            }
            if resp.double_clicked() {
                act = self.primary(pc, d.busy);
            }
        }
        // botones a lo ancho: añadir (discontinuo) y entrar con código (blanco)
        let by = 802.0;
        let bw = (rw - 18.0) / 2.0;
        {
            let r = l.r(rx - 4.0, by, bw, 46.0);
            let resp = ui.interact(r, ui.id().with("con_add"), egui::Sense::click());
            hover_own(&resp);
            let q = skew_quad(r, -12.0);
            let col = if resp.hovered() { B } else { G5 };
            for k in 0..4 {
                let (a, b) = (q[k], q[(k + 1) % 4]);
                let nseg = ((b - a).length() / l.s(12.0)) as usize;
                for s2 in (0..nseg).step_by(2) {
                    app.line_segment([a + (b - a) * (s2 as f32 / nseg as f32), a + (b - a) * ((s2 + 1) as f32 / nseg as f32)], l.stroke(3.0, col));
                }
            }
            let g = galley(&app, &l, &tx("+ AÑADIR UN PC", "+ ADD A PC"), bc(), 24.0, 0.0, B);
            app.galley(r.center() - g.size() / 2.0, g, B);
            if resp.clicked() {
                act = Some(Action::Add);
            }
        }
        {
            let r = l.r(rx - 4.0 + bw + 18.0, by, bw, 46.0);
            let resp = ui.interact(r, ui.id().with("con_cod"), egui::Sense::click());
            hover_own(&resp);
            let q = grow(skew_quad(r, -12.0).to_vec(), resp.hovered());
            app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            let g = galley(&app, &l, &tx("ENTRAR CON UN CÓDIGO", "JOIN WITH A CODE"), bc(), 24.0, 0.0, N);
            app.galley(r.center() - g.size() / 2.0, g, N);
            if resp.clicked() {
                self.code = Some(Anim::new(0.25));
                sfx::play("abrir");
            }
        }
        text_fit(&app, &l, rx - 4.0, 880.0, Align2::LEFT_CENTER, &tx("CALIDAD, PANTALLA, AUDIO Y MANDOS: EN LOS AJUSTES DE CADA PC", "QUALITY, DISPLAY, AUDIO, CONTROLLERS: IN EACH PC'S SETTINGS"), mono(), 12.0, 2.0, G4, 1826.0 - (rx - 4.0));
        if let Some((m, err)) = &d.server_msg {
            text(&app, &l, rx - 4.0, 916.0, Align2::LEFT_CENTER, m, inter(), 18.0, 0.0, if *err { B } else { G5 });
        }
        // (calidad, pantalla virtual, audio y mandos: en los ajustes de cada PC)


        if let Some(a) = self.code_dialog(ui, &l, screen, d.code, d.code_pw) {
            act = Some(a);
        }
        // (lo elegido con el ratón en esta pasada manda en la siguiente)
        self.sel_id = d.pcs.get(self.sel).map(|p| p.id.clone());
        // (a cada fotograma, como el resto: a 30 fps el barrido se veía a saltos)
        ctx.request_repaint();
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
            _ if pc.can_join && !busy && pc.owner.is_empty() => Some(Action::Connect(pc.id.clone())),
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

    /// Radar (m3 · `radar()` + `bucle`): fondo radial, ondas, anillos, marcas que giran despacio,
    /// barrido con estela, ruido que deja el barrido, líneas a cada PC (la elegida fluye),
    /// halo al pasar el barrido, pulso en el elegido y la esquirla «TÚ» que brilla.
    fn radar(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, pcs: &[Pc], t: f32) -> Option<usize> {
        let (cx, cy) = C;
        let c = l.p(cx, cy);
        let rr = R * (0.6 + 0.4 * t);
        let k = rr / 420.0; // unidades del SVG (880) → lienzo
        let rm = reduce_motion();
        let now = self.start.elapsed().as_secs_f32();
        let u = |v: f32| l.s(v * k);
        // fondo radial #1a1a1d → #0B0B0C
        for j in 0..12 {
            let f = j as f32 / 12.0;
            let g = (0x0B as f32 + (0x1A - 0x0B) as f32 * f) as u8;
            p.circle_filled(c, l.s(rr) * (1.0 - f), Color32::from_rgb(g, g, g + 2));
        }
        // ondas
        if !rm {
            for j in 0..3 {
                let ph = ((now + j as f32 * 1.2) / 3.6).fract();
                let e = 1.0 - (1.0 - ph).powf(2.4);
                p.circle_stroke(c, l.s(rr) * (0.05 + 0.95 * e), Stroke::new(u(2.0), B.gamma_multiply(0.5 * (1.0 - ph))));
            }
        }
        // anillos (el del medio, discontinuo y girando)
        let g2 = Color32::from_rgb(0x2C, 0x2C, 0x31);
        let g4b = Color32::from_rgb(0x4A, 0x4A, 0x50);
        for (j, rad) in [105.0f32, 210.0, 315.0].into_iter().enumerate() {
            if j == 1 {
                let per = 14.0 / rad;
                let rot = if rm { 0.0 } else { now / 40.0 * std::f32::consts::TAU };
                let mut a = 0.0;
                while a < std::f32::consts::TAU {
                    let (a0, a1) = (a + rot, a + rot + 5.0 / rad);
                    p.line_segment([c + vec2(a0.cos(), a0.sin()) * u(rad), c + vec2(a1.cos(), a1.sin()) * u(rad)], Stroke::new(u(2.0), g2));
                    a += per;
                }
            } else {
                p.circle_stroke(c, u(rad), Stroke::new(u(2.0), g2));
            }
            // (distancias del anillo: el radio va por ping, como en el diseño)
            if pcs.iter().any(|p| p.ping.is_some()) {
                let lp = c + vec2(u(6.0), -u(rad + 6.0));
                // (tamaño fijo y se escala la malla: cambiar el tamaño de letra cada fotograma
                // rasteriza glifos nuevos y el radar iba a tirones al entrar)
                let g = galley(p, l, &format!("{} ms", [10, 25, 40][j]), mono(), 13.0, 0.0, g4b);
                let ks = k / 0.93;
                text_rot_scaled(p, lp + vec2(g.size().x * ks / 2.0, -g.size().y * ks / 2.0), g, 0.0, g4b, ks);
            }
        }
        p.line_segment([c - vec2(u(420.0), 0.0), c + vec2(u(420.0), 0.0)], Stroke::new(u(2.0), g2));
        p.line_segment([c - vec2(0.0, u(420.0)), c + vec2(0.0, u(420.0))], Stroke::new(u(2.0), g2));
        // marcas (giran al revés, una vuelta cada 90 s)
        let mrot = if rm { 0.0 } else { -now / 90.0 * 360.0 };
        let g4 = Color32::from_rgb(0x4A, 0x4A, 0x50);
        for j in 0..72 {
            let a = (j as f32 * 5.0 + mrot).to_radians();
            let big = j % 6 == 0;
            let len = if big { 22.0 } else { 10.0 };
            let dir = vec2(a.cos(), a.sin());
            p.line_segment([c + dir * u(420.0), c + dir * u(420.0 - len)], Stroke::new(u(if big { 3.0 } else { 2.0 }), if big { B } else { g4 }));
            if j % 18 == 0 {
                let g = galley(p, l, &format!("{}°", (j * 5 + 90) % 360), mono(), 14.0, 0.0, G4);
                text_rot_scaled(p, c + dir * u(450.0), g, mrot, G4, k / 0.93);
            }
        }
        // ruido que deja el barrido
        let rot = if rm { 30.0 } else { (now / 5.0 * 360.0) % 360.0 };
        let mut rnd = || {
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.seed >> 8) as f32 / 16777216.0
        };
        if !rm && rnd() < 0.12 {
            let a = (rot - 4.0).to_radians();
            let dd = 60.0 + rnd() * 340.0;
            self.noise.push((cx + a.cos() * dd * k, cy + a.sin() * dd * k, now));
        }
        self.noise.retain(|n| now - n.2 < 1.8);
        for (x, y, b) in &self.noise {
            let o = 0.8 * (1.0 - (now - b) / 1.8).powf(1.5);
            p.rect_filled(Rect::from_center_size(l.p(*x, *y), vec2(u(4.0), u(4.0))), 0.0, Color32::from_rgb(0xB4, 0xB4, 0xBA).gamma_multiply(o));
        }
        // barrido: cuña de 0,6 rad que se apaga hacia el borde + línea
        {
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(c, B.gamma_multiply(0.22));
            let steps = 18;
            for j in 0..=steps {
                let a = (rot - 34.4 * j as f32 / steps as f32).to_radians();
                mesh.colored_vertex(c + vec2(a.cos(), a.sin()) * l.s(rr), Color32::TRANSPARENT);
            }
            for j in 0..steps as u32 {
                mesh.add_triangle(0, j + 1, j + 2);
            }
            p.add(Shape::mesh(mesh));
            let a = rot.to_radians();
            p.line_segment([c, c + vec2(a.cos(), a.sin()) * l.s(rr)], Stroke::new(u(2.0), B.gamma_multiply(0.6)));
        }
        // borde
        p.circle_stroke(c, l.s(rr), Stroke::new(u(4.0), B));
        text(p, l, 210.0, 146.0, Align2::LEFT_CENTER, &format!("{} {:03}° · {} {}", tx("AZIMUT", "AZIMUTH"), (rot as i32 + 90) % 360, tx("EQUIPOS", "DEVICES"), pcs.len()), mono(), 14.0, 2.0, G4);

        // posiciones
        let pos_of = |pc: &Pc| -> Pos2 {
            let ang = (hash01(&pc.id) * 360.0).to_radians();
            // (anillos: 10 ms → 105, 25 → 210, 40 → 315; sin ping, 330 como en el diseño)
            let d = match pc.ping {
                Some(ms) => (35.0 + 7.0 * ms as f32).clamp(60.0, 360.0),
                None => match pc.state {
                    State::Off => 330.0,
                    State::Free | State::Playing => 150.0,
                    State::InUse => 220.0,
                    State::Closed => 270.0,
                    State::Away => 310.0,
                },
            } * k;
            pos2(cx + ang.cos() * d, cy + ang.sin() * d)
        };
        // líneas a ti
        for (i, pc) in pcs.iter().enumerate() {
            let pp = l.p(pos_of(pc).x, pos_of(pc).y);
            let s = i == self.sel;
            if pc.state == State::Off {
                dashed(p, c, pp, u(3.0), u(9.0), 0.0, Stroke::new(u(2.0), if s { B } else { Color32::from_rgb(0x2F, 0x2F, 0x35) }));
            } else if s {
                let off = if rm { 0.0 } else { -(now / 0.8 * 22.0) % 22.0 };
                dashed(p, c, pp, u(12.0), u(10.0), u(off), Stroke::new(u(5.0), B));
            } else {
                p.line_segment([c, pp], Stroke::new(u(2.0), Color32::from_rgb(0x2F, 0x2F, 0x35)));
            }
        }
        // PCs
        let mut clicked = None;
        self.passed.resize(pcs.len(), false);
        for (i, pc) in pcs.iter().enumerate() {
            let pos = pos_of(pc);
            let pp = l.p(pos.x, pos.y);
            let s = i == self.sel;
            let off = pc.state == State::Off;
            let ang = (pos.y - cy).atan2(pos.x - cx).to_degrees().rem_euclid(360.0);
            let dif = (rot - ang).rem_euclid(360.0);
            let v = if dif < 70.0 && !rm { 1.0 - dif / 70.0 } else { 0.0 };
            if dif < 8.0 && !self.passed[i] {
                self.passed[i] = true;
                self.glow = Some(std::time::Instant::now());
            }
            if dif > 30.0 {
                self.passed[i] = false;
            }
            let op = if s { 1.0 } else { 0.55 + v * 0.45 };
            if v > 0.0 {
                p.circle_filled(pp, u(26.0), B.gamma_multiply(v * 0.35));
            }
            if s && !off && !rm {
                let ph = (now / 1.6).fract();
                p.circle_stroke(pp, u(16.0) * (0.4 + 2.2 * ease(ph)), Stroke::new(u(3.0), B.gamma_multiply(0.9 * (1.0 - ph))));
            }
            let d = u(11.0 * std::f32::consts::SQRT_2);
            let dia = vec![pp + vec2(0.0, -d), pp + vec2(d, 0.0), pp + vec2(0.0, d), pp + vec2(-d, 0.0)];
            let dim = Color32::from_rgb(0x77, 0x77, 0x7F);
            if off {
                p.add(Shape::convex_polygon(dia.clone(), N, Stroke::NONE));
                for j in 0..4 {
                    dashed(p, dia[j], dia[(j + 1) % 4], u(4.0), u(3.0), 0.0, Stroke::new(u(3.0), dim.gamma_multiply(op)));
                }
            } else {
                let fill = if matches!(pc.state, State::Closed | State::Away) { dim } else { B };
                p.add(Shape::convex_polygon(dia.clone(), fill.gamma_multiply(op), Stroke::new(u(3.0), N)));
            }
            if s {
                for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let corner = pp + vec2(sx * u(34.0), sy * u(34.0));
                    p.line_segment([corner, corner - vec2(sx * u(12.0), 0.0)], Stroke::new(u(4.0), B));
                    p.line_segment([corner, corner - vec2(0.0, sy * u(12.0))], Stroke::new(u(4.0), B));
                }
                self.sel_pos = Some(pos);
            }
            let right = pos.x >= cx;
            let side = if right { 1.0 } else { -1.0 };
            let lx = pos.x + side * (if s { 58.0 } else { 26.0 }) * k;
            let col = if s { B } else if off { g4 } else { Color32::from_rgb(0x9A, 0x9A, 0x9A) };
            let al = if right { Align2::LEFT_BOTTOM } else { Align2::RIGHT_BOTTOM };
            let lab = pc.label.to_uppercase();
            let px = if s { 24.0 } else { 19.0 };
            for b in 0..3 {
                text_k(p, l, lx + b as f32 * 0.35, pos.y - 13.0 * k, al, &lab, inter(), px, 0.0, col.gamma_multiply(op), k / 0.93);
            }
            let sub = if let Some(sec) = pc.waking { format!("{} {}:{:02}", tx("ENCENDIENDO", "TURNING ON"), sec / 60, sec % 60) } else if off { tx("APAGADO", "OFF") } else if let Some(ms) = pc.ping { format!("{ms} ms") } else { state_text(pc.state) };
            let al2 = if right { Align2::LEFT_TOP } else { Align2::RIGHT_TOP };
            text_k(p, l, lx, pos.y - 8.0 * k, al2, &sub, mono(), 13.0, 1.0, dim.gamma_multiply(op), k / 0.93);
            let hit = Rect::from_center_size(pp, l.v(60.0, 60.0));
            let resp = ui.interact(hit, ui.id().with(("con_blip", i)), egui::Sense::click());
            hover_own(&resp);
            if hover_pick(ui, &resp) || resp.clicked() {
                clicked = Some(i);
            }
        }
        // tú: esquirla (YO=2), se ilumina cuando el barrido pasa por un PC
        let gl = self.glow.map(|g| g.elapsed().as_secs_f32()).filter(|e| *e < 0.9 && !rm);
        let sc = gl.map(|e| if e < 0.225 { 1.0 + 0.02 * e / 0.225 } else { 1.02 - 0.02 * (e - 0.225) / 0.675 }).unwrap_or(1.0);
        let pts: Vec<Pos2> = [(0.0, -46.0), (9.0, -12.0), (40.0, -18.0), (14.0, 4.0), (30.0, 38.0), (2.0, 16.0), (-22.0, 34.0), (-12.0, 6.0), (-44.0, -4.0), (-10.0, -10.0)].iter().map(|(x, y)| c + vec2(*x, *y) * 0.68 * sc * l.s(k)).collect();
        geom::fill(p, &pts.iter().map(|v| *v + vec2(u(4.0), u(4.0))).collect::<Vec<_>>(), Color32::from_rgb(0x2A, 0x2A, 0x2F));
        let body = match gl {
            Some(e) if e < 0.18 => lerp_col(Color32::from_rgb(0x6A, 0x6A, 0x70), Color32::from_rgb(0xD8, 0xD7, 0xD2), e / 0.18),
            Some(e) => lerp_col(Color32::from_rgb(0xD8, 0xD7, 0xD2), Color32::from_rgb(0x6A, 0x6A, 0x70), (e - 0.18) / 0.72),
            None => Color32::from_rgb(0x6A, 0x6A, 0x70),
        };
        geom::fill(p, &pts, body);
        geom::line(p, &pts, true, Stroke::new(u(3.0), N));
        geom::fill(p, &[c + vec2(u(-4.0), u(-5.0)), c + vec2(u(5.0), u(-3.0)), c + vec2(u(1.0), u(5.0))], N);
        text_k(p, l, cx, cy + 62.0 * k, Align2::CENTER_BOTTOM, &tx("TÚ", "YOU"), mono(), 15.0, 3.0, B, k / 0.93);
        clicked
    }

    /// Línea guía (#guia) del PC elegido a la ficha, trazándose en 0,6 s.
    fn guide(&self, p: &Painter, l: &Lienzo, rx: f32) {
        let Some(s) = self.sel_pos else { return };
        // (prototipo: sube por x=1100 y acaba con su punto en el borde de la ficha, 1120)
        let ax = rx - 24.0;
        let end = rx - 9.0;
        let pts = [pos2(s.x + 30.0, s.y - 30.0), pos2(s.x + 70.0, s.y - 70.0), pos2(ax, s.y - 70.0), pos2(ax, 310.0), pos2(end, 310.0)];
        let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
        let f = if reduce_motion() { 1.0 } else { ease((self.sel_t.elapsed().as_secs_f32() / 0.6).clamp(0.0, 1.0)) };
        let mut left = total * f;
        for w in pts.windows(2) {
            let d = w[0].distance(w[1]);
            if left <= 0.0 {
                break;
            }
            let e = w[0] + (w[1] - w[0]) * (left / d).min(1.0);
            p.line_segment([l.p(w[0].x, w[0].y), l.p(e.x, e.y)], l.stroke(2.0, B));
            left -= d;
        }
        if f >= 1.0 {
            p.circle_filled(l.p(end, 310.0), l.s(5.0), B);
        }
    }

    /// Ficha blanca del PC elegido (#obj › #lam): nombre que se descifra, estado, datos reales,
    /// nota y botones; entra recortándose de izquierda a derecha («lock»).
    fn card(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, pc: &Pc, busy: bool) -> Option<Action> {
        let mut act = None;
        let rm = reduce_motion();
        let el = self.sel_t.elapsed().as_secs_f32();
        // «■ OBJETIVO FIJADO» (el cuadrado parpadea)
        let tr = text(p, l, x + 46.0, 188.0, Align2::LEFT_CENTER, &tx("OBJETIVO FIJADO", "TARGET LOCKED"), mono(), 16.0, 3.0, B);
        let sq = l.r(x + 30.0, 183.5, 9.0, 9.0);
        if rm || self.start.elapsed().as_secs_f32() % 1.0 < 0.5 {
            p.rect_filled(sq, 0.0, B);
        }
        p.rect_stroke(tr.union(sq).expand2(l.v(12.0, 6.0)), 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
        // (alto según lo que lleva: filas de datos y nota)
        let blocked = matches!(pc.state, State::Closed | State::Away | State::InUse);
        let n_rows = (!pc.net.is_empty()) as usize + 1 + (pc.state == State::Off || pc.up.is_some()) as usize + if blocked { 0 } else { (!pc.gpu.is_empty() || !pc.cpu.is_empty()) as usize + (!pc.res.is_empty()) as usize };
        let has_nota = blocked || (pc.state == State::Off && !pc.can_wake);
        let h = (166.0 + n_rows as f32 * 24.0 + if has_nota { 70.0 } else { 6.0 } + 76.0).max(350.0);
        let (x0, y0, w) = (x - 4.0, 216.0, 600.0);
        let poly = |dx: f32, dy: f32| vec![l.p(x0 + dx, y0 + 8.0 + dy), l.p(x0 + w - 36.0 + dx, y0 - 10.0 + dy), l.p(x0 + w + dx, y0 + 14.0 + dy), l.p(x0 + w + 6.0 + dx, y0 + h - 12.0 + dy), l.p(x0 + 10.0 + dx, y0 + h + dy)];
        geom::fill(p, &poly(14.0, 14.0), Color32::from_rgb(0x4A, 0x4A, 0x50));
        let kx = if rm { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        let cp = p.with_clip_rect(Rect::from_min_max(l.p(x0 - 10.0, y0 - 20.0), l.p(x0 - 10.0 + (w + 30.0) * kx, y0 + h + 20.0)).intersect(p.clip_rect()));
        geom::fill(&cp, &poly(0.0, 0.0), B);
        // nombre: se descifra letra a letra (cifra, 30 ms por letra)
        let name: Vec<char> = pc.label.to_uppercase().chars().collect();
        let px = if name.len() > 8 { 54.0 } else { 74.0 };
        let shown = if rm { name.len() + 1 } else { (el / 0.03) as usize };
        let sym: Vec<char> = "#$%&@!?*".chars().collect();
        let build = |px: f32| {
            let mut job = egui::text::LayoutJob::default();
            for (i, ch) in name.iter().enumerate() {
                let (c, col) = if i < shown {
                    (*ch, N)
                } else if i == shown {
                    (sym[((el * 33.0) as usize + i * 5) % sym.len()], Color32::from_rgb(0x77, 0x77, 0x7F))
                } else {
                    (*ch, Color32::from_rgb(0x3A, 0x3A, 0x40))
                };
                job.append(&c.to_string(), 0.0, egui::text::TextFormat { font_id: l.font(inter(), px), color: col, extra_letter_spacing: l.s(-3.0), ..Default::default() });
            }
            cp.layout_job(job)
        };
        #[allow(unused_mut)]
        let mut gt = build(px);
        // (en la Vita y en el móvil: si el nombre no cabe al lado del ping, más pequeño en vez de cortado)
        #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
        {
            // (medido con el nombre entero, no con las letras que se están descifrando: así el
            // tamaño no cambia en cada fotograma)
            let sitio = l.s(w - if pc.ping.is_some() || pc.state != State::Off { 190.0 } else { 40.0 } - 16.0);
            let ancho = galley(&cp, l, &pc.label.to_uppercase(), inter(), px, -3.0, N).size().x;
            if ancho > sitio {
                gt = build((px * sitio / ancho).max(28.0).floor());
            }
        }
        let ny = if px > 60.0 { y0 + 24.0 } else { y0 + 38.0 };
        let nclip = cp.with_clip_rect(l.r(x0 + 20.0, y0 + 14.0, w - if pc.ping.is_some() || pc.state != State::Off { 190.0 } else { 40.0 }, 96.0).intersect(cp.clip_rect()));
        for b in 0..=5 {
            nclip.galley(l.p(x0 + 28.0 + 0.6 * b as f32, ny), gt.clone(), N);
        }
        // ping grande (#oping): letras recortadas, como el título
        if pc.ping.is_some() || pc.state != State::Off {
            let txt = pc.ping.map(|m| format!("{m}MS")).unwrap_or_else(|| "--".into());
            let mut sd: u64 = pc.ping.unwrap_or(7) as u64 * 17 + 3;
            let mut r = || {
                sd = (sd * 9301 + 49297) % 233280;
                sd as f32 / 233280.0
            };
            let fams = [bc(), cormorant(), bc(), inter(), bcb()];
            let parts: Vec<(String, egui::FontFamily, f32, bool, f32)> = txt.chars().enumerate().map(|(i, c)| {
                let ch: String = if i > 0 && r() < 0.45 { c.to_lowercase().collect() } else { c.to_string() };
                let fi = ((r() * 5.0).floor() as usize).min(4);
                let size = (50.0 * if i == 0 { 1.1 } else { 0.82 + r() * 0.3 }).round();
                let inv = r() < 0.25;
                let rot = (r() - 0.5) * 8.0;
                (ch, fams[fi].clone(), size, inv, rot)
            }).collect();
            let mut xr = x0 + w - 30.0;
            text(&cp, l, xr, y0 + 32.0, Align2::RIGHT_CENTER, "PING", mono(), 13.0, 2.0, Color32::from_rgb(0x6A, 0x6A, 0x70));
            for (ch, fam, size, inv, rot) in parts.into_iter().rev() {
                let (fg, bg) = if inv { (B, Some(N)) } else { (N, None) };
                let g = galley(&cp, l, &ch, fam, size, 0.0, fg);
                let cw = g.size().x / l.scale + 4.0;
                let center = l.p(xr - cw / 2.0, y0 + 74.0);
                if let Some(bg) = bg {
                    let m = geom::Af::translate(center.x, center.y).then(geom::Af::rotate(rot));
                    let (hw, hh) = (l.s(cw) / 2.0, l.s(size * 0.9) / 2.0);
                    geom::fill(&cp, &[m.t(-hw, -hh), m.t(hw, -hh), m.t(hw, hh), m.t(-hw, hh)], bg);
                }
                text_rot(&cp, center, g, rot, fg);
                xr -= cw;
            }
        }
        // estado (#oest; gris si no se puede entrar ya)
        let grey = matches!(pc.state, State::Off | State::Closed | State::Away);
        let (sbg, sfg) = if grey { (Color32::from_rgb(0x8A, 0x8A, 0x90), N) } else { (N, B) };
        let st = if pc.owner.is_empty() { state_text(pc.state) } else { format!("{} · {} {}", state_text(pc.state), tx("DE", "OF"), pc.owner.to_uppercase()) };
        let gs = galley(&cp, l, &st, bc(), 20.0, 0.0, sfg);
        let sr = l.r(x0 + 30.0, y0 + 112.0, gs.size().x / l.scale + 28.0, 30.0);
        cp.add(Shape::convex_polygon(skew_quad(sr, -8.0).to_vec(), sbg, Stroke::NONE));
        cp.galley(sr.center() - gs.size() / 2.0, gs, sfg);
        // datos (#odat): solo lo que se sabe de verdad
        let mut rows: Vec<(String, String)> = Vec::new();
        if !pc.net.is_empty() {
            rows.push((tx("RED", "NETWORK"), pc.net.clone()));
        }
        rows.push((tx("JUGANDO", "PLAYING"), if pc.game.is_empty() { "—".into() } else if pc.players > 1 { format!("{} · {} {}", pc.game, pc.players, tx("jugadores", "players")) } else { pc.game.clone() }));
        if pc.state == State::Off {
            // (el «apagado» ya lo dice la etiqueta de arriba: aquí solo el encendido en curso)
            if let Some(sec) = pc.waking {
                rows.push((tx("ESTADO", "STATUS"), format!("{} {}:{:02}", tx("encendiéndose", "turning on"), sec / 60, sec % 60)));
            }
        } else if let Some(u) = &pc.up {
            rows.push((tx("ENCENDIDO", "ON FOR"), u.clone()));
        }
        // (como en el diseño: sin equipo ni pantalla si no se puede entrar ya o lo está usando otro)
        if !matches!(pc.state, State::Closed | State::Away | State::InUse) {
            let hw: Vec<&str> = [pc.gpu.as_str(), pc.cpu.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
            if !hw.is_empty() {
                rows.push((tx("GPU / CPU", "GPU / CPU"), hw.join(" · ")));
            }
            if !pc.res.is_empty() {
                rows.push((tx("PANTALLA", "SCREEN"), pc.res.clone()));
            }
        }
        let lw = rows.iter().map(|(a, _)| galley(&cp, l, a, mono(), 16.0, 1.0, N).size().x / l.scale).fold(0.0, f32::max);
        let mut yy = y0 + 166.0;
        for (a, b) in &rows {
            text(&cp, l, x0 + 32.0, yy, Align2::LEFT_CENTER, a, mono(), 16.0, 1.0, Color32::from_rgb(0x6A, 0x6A, 0x70));
            // (el valor no se sale de la ficha: se junta y, si ni así, acaba en «…»)
            text_fit(&cp, l, x0 + 32.0 + lw + 18.0, yy, Align2::LEFT_CENTER, b, mono(), 16.0, 1.0, N, w - 32.0 - lw - 18.0 - 24.0);
            yy += 24.0;
        }
        // nota (#nota)
        let nota = match pc.state {
            State::Closed => Some((tx("SE ABRE AL CONECTAR", "OPENS WHEN YOU CONNECT"), tx("El PC está encendido pero Bridge;Gate está cerrado. Se abre solo al conectar.", "The PC is on but Bridge;Gate is closed. It opens by itself when you connect."))),
            State::Away => Some((tx("AHORA NO", "NOT NOW"), tx("Este PC está jugando desde otro PC. Vuelve a intentarlo cuando acabe.", "This PC is playing from another PC. Try again when it's done."))),
            State::InUse => Some((
                if pc.game.is_empty() { tx("ALGUIEN ESTÁ JUGANDO", "SOMEONE IS PLAYING") } else { format!("{} {}", tx("ESTÁN JUGANDO A", "PLAYING"), pc.game.to_uppercase()) },
                tx("Puedes entrar como jugador con tu mando o teclado. El dueño decide si te deja.", "You can join as a player with your pad or keyboard. The owner decides."),
            )),
            State::Off if !pc.can_wake => Some((tx("ENCIÉNDELO A MANO", "TURN IT ON BY HAND"), tx("Este PC no está preparado para encenderlo a distancia.", "This PC isn't set up to be turned on remotely."))),
            _ => None,
        };
        if let Some((tt, body)) = nota {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(w - 100.0);
            job.wrap.max_rows = 2;
            job.append(&body, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 13.0), color: G5, line_height: Some(l.s(17.0)), ..Default::default() });
            let gb = cp.layout_job(job);
            let nh = 30.0 + gb.size().y / l.scale + 6.0;
            let nr = l.r(x0 + 30.0, yy - 4.0, w - 70.0, nh);
            cp.add(Shape::convex_polygon(skew_quad(nr, -6.0).to_vec(), Color32::from_rgb(0x15, 0x15, 0x17), Stroke::NONE));
            cp.add(Shape::convex_polygon(skew_quad(Rect::from_min_size(nr.min, vec2(l.s(6.0), nr.height())), -6.0).to_vec(), B, Stroke::NONE));
            text(&cp, l, x0 + 48.0, yy + 9.0, Align2::LEFT_CENTER, &tt, bc(), 17.0, 0.5, B);
            cp.galley(l.p(x0 + 48.0, yy + 20.0), gb, G5);
        }
        // botones
        let label = match pc.state {
            State::Off if pc.waking.is_some() => tx("DEJAR DE ESPERAR", "STOP WAITING"),
            State::Off => tx("ENCENDER Y CONECTAR", "TURN ON AND CONNECT"),
            _ if !pc.owner.is_empty() => tx("ESPERA SU INVITACIÓN", "WAIT FOR THEIR INVITE"),
            State::InUse => tx("UNIRME COMO JUGADOR", "JOIN AS A PLAYER"),
            State::Away => tx("NO DISPONIBLE", "UNAVAILABLE"),
            _ => tx("CONECTAR", "CONNECT"),
        };
        let enabled = match pc.state {
            State::Off => pc.can_wake || pc.waking.is_some(),
            _ if !pc.owner.is_empty() => false,
            State::Away => false,
            _ => pc.can_join && !busy,
        };
        let by = y0 + h - 66.0;
        let pre = galley(&cp, l, "[>] ", mono(), 18.0, 0.0, B);
        let gl = galley(&cp, l, &label, bc(), 26.0, 0.0, if enabled { B } else { G4 });
        let bw = gl.size().x / l.scale + pre.size().x / l.scale + 44.0;
        let br = l.r(x0 + 30.0, by, bw, 44.0);
        let r1 = ui.interact(br, ui.id().with("con_conectar"), egui::Sense::click());
        hover_own(&r1);
        let q = grow(skew_quad(br, -12.0).to_vec(), r1.hovered() && enabled);
        cp.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), Color32::from_rgb(0x8A, 0x8A, 0x90), Stroke::NONE));
        cp.add(Shape::convex_polygon(q, if enabled { N } else { G5 }, Stroke::NONE));
        cp.galley(pos2(br.left() + l.s(20.0), br.center().y - pre.size().y / 2.0), pre, B);
        cp.galley(pos2(br.left() + l.s(20.0) + l.s(bw - 44.0) - gl.size().x, br.center().y - gl.size().y / 2.0), gl, B);
        if r1.hovered() && enabled {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r1.clicked() {
            act = self.primary(pc, busy);
        }
        if pc.state != State::Away && pc.owner.is_empty() {
            let ga = galley(&cp, l, &tx("AJUSTES [A]", "SETTINGS [A]"), bc(), 17.0, 0.0, N);
            let ar = l.r(x0 + 30.0 + bw + 14.0, by + 6.0, ga.size().x / l.scale + 20.0, 32.0);
            let r2 = ui.interact(ar, ui.id().with("con_ajustes"), egui::Sense::click());
            hover_own(&r2);
            cp.add(Shape::convex_polygon(skew_quad(ar, -12.0).to_vec(), if r2.hovered() { Color32::from_gray(210) } else { Color32::TRANSPARENT }, l.stroke(3.0, N)));
            cp.galley(ar.center() - ga.size() / 2.0, ga, N);
            if r2.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if r2.clicked() {
                act = Some(Action::Settings(pc.id.clone()));
            }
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
            // (todo entra con la ventana, que sube 40 px; y por dentro oscura: en blanco costaba leer)
            let dy = l.s(40.0) * (1.0 - a.t());
            let rr = r.translate(vec2(0.0, dy));
            fg.add(Shape::convex_polygon(vec![pos2(rr.left() + l.s(20.0), rr.top() + l.s(3.0)), pos2(rr.right() - l.s(3.0), rr.top() + l.s(3.0)), pos2(rr.right() - l.s(3.0), rr.bottom() - l.s(20.0)), pos2(rr.right() - l.s(20.0), rr.bottom() - l.s(3.0)), pos2(rr.left() + l.s(3.0), rr.bottom() - l.s(3.0)), pos2(rr.left() + l.s(3.0), rr.top() + l.s(20.0))], Color32::from_rgb(0x14, 0x14, 0x16), Stroke::NONE));
            let o = l.inv(rr.min);
            text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("ENTRAR CON UN CÓDIGO", "JOIN WITH A CODE"), bc(), 40.0, 0.0, B);
            text(&fg, l, o.x + 40.0, o.y + 96.0, Align2::LEFT_CENTER, &tx("Para entrar en la sala de alguien: te lo da quien te invita.", "To join someone's room: the person inviting you gives it to you."), inter(), 18.0, 0.0, G5);
            // (el foco, un fotograma después: la tecla C que lo abrió no se escribe en el campo)
            if !fresh && !ctx.text_edit_focused() && code.is_empty() && pw.is_empty() && a.start.elapsed().as_secs_f32() < 0.3 {
                focus_field(&ctx, "con_codigo");
            }
            let r1 = text_field(ui, l, o.x + 40.0, o.y + 140.0, 720.0, &tx("CÓDIGO", "CODE"), code, "ABC123", "con_codigo");
            let r2 = text_field(ui, l, o.x + 40.0, o.y + 196.0, 720.0, &tx("CLAVE", "PASSWORD"), pw, &tx("si tiene", "if any"), "con_clave");
            let enter = !fresh && ctx.input(|i| i.key_pressed(Key::Enter)) && (r1.lost_focus() || r2.lost_focus() || !ctx.text_edit_focused());
            let (rb, w) = button(ui, &fg, l, o.x + 40.0, o.y + 280.0, &tx("ENTRAR", "JOIN"), true, 26.0, "con_entrar");
            let (rc, _) = button(ui, &fg, l, o.x + 60.0 + w, o.y + 280.0, &tx("CANCELAR [ESC]", "CANCEL [ESC]"), false, 26.0, "con_cancelar");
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
