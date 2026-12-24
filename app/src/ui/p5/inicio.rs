//! P-00 · Inicio (prototipo `diseno/menu/p5/k_inicio.html`): 6 opciones con letras recortadas y
//! cinta rasgada, vista previa con tarjeta e icono, Bit detrás, fondo de estrellas y diagonal,
//! «amigos» abajo a la izquierda y «Volver a…» si sigues conectado.

use super::geom::{Af, draw, fill, path};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

// El Inicio del móvil (Android: crates/movil, spec-android §2) usa las letras, la cinta y los iconos de aquí.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[path = "../../../../crates/movil/src/inicio_movil.rs"]
pub mod movil;

/// Lo que enseña el Inicio (lo rellena la app con los datos reales).
pub struct Data {
    /// (OPCIÓN, título de la vista previa, descripción)
    pub ops: [(String, String, String); 6],
    pub status: String,
    pub notices: usize,
    /// Abajo a la izquierda: iniciales, titular, subtítulo y si se puede ver la sala.
    pub friends: (Vec<String>, String, String, bool),
    /// Fotos de perfil de esos amigos (en el mismo orden que las iniciales; sin foto, la inicial).
    pub friend_avatars: Vec<Option<egui::TextureHandle>>,
    /// «Volver a…» (título, subtítulo) si se sigue conectado a otro PC.
    pub back: Option<(String, String)>,
    /// Este PC se comparte (al salir se ofrece dejarlo junto al reloj).
    pub sharing: bool,
}

/// Lo que pide el Inicio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Open(usize),
    Back,
    Room,
    Notices,
    Hide,
    Quit,
}

/// Una letra recortada.
#[derive(Clone)]
struct Letter {
    ch: String,
    font: usize,
    size: f32,
    inv: bool,
    rot: f32,
}

pub struct Inicio {
    enter: Anim,
    sel: usize,
    sel_at: Anim,
    title_at: Instant,
    bit: bit::Bit,
    look_keys: bool,
    stars: Vec<(Vec<Pos2>, Color32)>,
    letters: Vec<Vec<Letter>>,
    labels: [String; 6],
    logo: Option<egui::TextureHandle>,
    exit: Option<(Anim, usize)>,
    started: Instant,
}

/// Fuentes de las letras recortadas: BC, (Georgia →) Cormorant, (Impact →) BC, (Arial Black →) Inter, BCb.
fn rec_font(i: usize) -> FontFamily {
    match i {
        0 | 2 => bc(),
        1 => cormorant(),
        3 => inter(),
        _ => bcb(),
    }
}

/// Las letras de `recorte()` del prototipo, con la misma semilla y el mismo orden de azar.
fn recorte(t: &str, base: f32, seed: u64) -> Vec<Letter> {
    let mut s = seed;
    let mut r = || {
        s = (s * 9301 + 49297) % 233280;
        s as f32 / 233280.0
    };
    t.chars()
        .enumerate()
        .map(|(i, c)| {
            let low = i > 0 && r() < 0.45;
            let ch = if low { c.to_lowercase().collect() } else { c.to_string() };
            let font = (r() * 5.0).floor() as usize;
            let size = (base * if i == 0 { 1.1 } else { 0.82 + r() * 0.3 }).round();
            let inv = r() < 0.22;
            let rot = (r() - 0.5) * 8.0;
            Letter { ch, font: font.min(4), size, inv, rot }
        })
        .collect()
}

/// Estrellas y esquirlas del fondo (mismo generador que el prototipo).
fn stars() -> Vec<(Vec<Pos2>, Color32)> {
    let mut s: u64 = 29;
    let mut rr = || {
        s = (s * 16807) % 2147483647;
        s as f32 / 2147483647.0
    };
    let mut out = Vec::new();
    let mut star = |rr: &mut dyn FnMut() -> f32, cx: f32, cy: f32, r1: f32, r2: f32, n: usize, rot: f32, col: Color32| {
        let mut p = Vec::new();
        for k in 0..n * 2 {
            let a = rot + k as f32 * std::f32::consts::PI / n as f32;
            let rad = if k % 2 == 1 { r2 * (0.75 + rr() * 0.5) } else { r1 * (0.85 + rr() * 0.3) };
            p.push(pos2((cx + a.cos() * rad).round(), (cy + a.sin() * rad).round()));
        }
        (p, col)
    };
    for (cx, cy, r0) in [(1500.0f32, 300.0f32, 520.0f32), (1150.0, 900.0, 380.0)] {
        for k in 0..5 {
            let f = 1.0 - k as f32 * 0.18;
            let col = if k % 2 == 1 { N } else { Color32::from_rgb(0x1B, 0x1B, 0x1E) };
            out.push(star(&mut rr, cx, cy, r0 * f, r0 * f * 0.55, 5 + (k % 2), -0.3 + k as f32 * 0.07, col));
        }
    }
    for _ in 0..14 {
        let x = 900.0 + rr() * 900.0;
        let y = rr() * 980.0;
        let w = 60.0 + rr() * 220.0;
        let a = rr();
        let b = rr();
        let c = rr();
        let col = if rr() < 0.5 { Color32::from_rgba_unmultiplied(0x22, 0x22, 0x26, 230) } else { Color32::from_rgba_unmultiplied(0x14, 0x14, 0x16, 230) };
        out.push((vec![pos2(x, y), pos2(x + w, y + w * 0.2 * a), pos2(x + w * 0.6, y + w * (0.4 + b * 0.5)), pos2(x - w * 0.2 * c, y + w * 0.3)], col));
    }
    for _ in 0..9 {
        let (cx, cy) = (rr() * 1800.0, rr() * 980.0);
        let (r1, r2) = (20.0 + rr() * 50.0, 8.0 + rr() * 14.0);
        let n = 4 + (rr() * 3.0).floor() as usize;
        let rot = rr() * 3.0;
        out.push(star(&mut rr, cx, cy, r1, r2, n, rot, Color32::from_rgba_unmultiplied(0x2A, 0x2A, 0x2F, 204)));
    }
    out
}

/// Interpolación por fotogramas clave (t de 0 a 1).
fn keys(t: f32, k: &[(f32, f32)]) -> f32 {
    for w in k.windows(2) {
        if t <= w[1].0 {
            let u = ((t - w[0].0) / (w[1].0 - w[0].0)).clamp(0.0, 1.0);
            return w[0].1 + (w[1].1 - w[0].1) * ease(u);
        }
    }
    k.last().map(|x| x.1).unwrap_or(0.0)
}

/// Curva con rebote (cubic-bezier(.2,1.6,.4,1) aproximada).
fn back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}

impl Inicio {
    pub fn new(ctx: &egui::Context, labels: &[String; 6]) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self {
            enter: Anim::new(0.6),
            sel: 0,
            sel_at: Anim::new(0.42),
            title_at: Instant::now(),
            bit: bit::Bit::new(),
            look_keys: false,
            stars: stars(),
            letters: labels.iter().enumerate().map(|(i, t)| recorte(t, 78.0, 13 + i as u64 * 17)).collect(),
            labels: labels.clone(),
            logo,
            exit: None,
            started: Instant::now(),
        }
    }

    /// Vuelve a entrar (al volver de una sección): las opciones entran otra vez.
    pub fn reenter(&mut self) {
        self.enter = Anim::new(0.6);
    }

    /// Cambia los textos de las opciones (idioma).
    pub fn relabel(&mut self, labels: &[String; 6]) {
        if self.labels == *labels {
            return;
        }
        self.labels = labels.clone();
        self.letters = labels.iter().enumerate().map(|(i, t)| recorte(t, 78.0, 13 + i as u64 * 17)).collect();
    }

    fn select(&mut self, i: usize) {
        let i = i % 6;
        if i != self.sel {
            self.sel = i;
            self.sel_at = Anim::new(0.42);
            self.title_at = Instant::now();
            sfx::nav("mover");
        }
    }

    /// `input` = false el primer fotograma tras volver (la tecla que trajo aquí no cuenta).
    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);

        // (con el diálogo de salir abierto, el Inicio se ve detrás pero no responde)
        let input = input && self.exit.is_none();

        // ---- teclas, rueda y mando
        let typing = ctx.text_edit_focused();
        if !typing && input {
            let (down, up, enter, v, s, r, esc) = ctx.input(|i| (presses(i, Key::ArrowDown), presses(i, Key::ArrowUp), i.key_pressed(Key::Enter), i.key_pressed(Key::V), i.key_pressed(Key::S), i.key_pressed(Key::R), esc_once(i)));
            for _ in 0..down {
                self.look_keys = true;
                self.select(self.sel + 1);
            }
            for _ in 0..up {
                self.look_keys = true;
                self.select(self.sel + 5);
            }
            match scroll_steps(&ctx, "p5_inicio") {
                n if n > 0 => self.select(self.sel + 1),
                n if n < 0 => self.select(self.sel + 5),
                _ => {}
            }
            if enter {
                act = Some(Action::Open(self.sel));
            }
            if v {
                act = Some(Action::Notices);
            }
            if s && d.friends.3 {
                act = Some(Action::Room);
            }
            if r && d.back.is_some() {
                act = Some(Action::Back);
            }
            if esc && d.back.is_some() {
                // (conectado: Esc vuelve a la partida)
                act = Some(Action::Back);
            } else if esc {
                // (siempre se pregunta: Esc no debe cerrar el programa de golpe)
                self.exit = Some((Anim::new(0.3), 0));
                sfx::play("abrir");
            }
        }

        // ---- fondo
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let motion = !reduce_motion();
        let t = self.started.elapsed().as_secs_f32();
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x + 60.0 * l.scale, f: l.origin.y + 50.0 * l.scale };
        // estrellas que derivan muy despacio (30 s ida y vuelta)
        let dr = if motion { ((t / 30.0 * std::f32::consts::PI).sin() + 1.0) / 2.0 } else { 0.0 };
        let sm = base.then(Af::translate(-30.0 * dr, 12.0 * dr)).then(Af::rotate(0.6 * dr));
        for (pts, c) in &self.stars {
            fill(&app, &pts.iter().map(|q| sm.p(*q)).collect::<Vec<_>>(), *c);
        }
        // Bit: mira al ratón o, con teclado, a la opción elegida
        let ptr = ctx.input(|i| i.pointer.hover_pos());
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.look_keys = false;
        }
        let look = match (ptr, self.look_keys) {
            (Some(pp), false) => {
                let a = app_rect(&l);
                (((pp.x - a.left()) / a.width() - 0.5) * 2.0, ((pp.y - a.top()) / a.height() - 0.5) * 2.0)
            }
            _ => (-0.7, ((170.0 + self.sel as f32 * 104.0 + 52.0) / 980.0 - 0.5) * 2.0),
        };
        // (Bit sigue el tema, pero sin invertir sus tonos)
        super::tema::mark_art(app.ctx(), app.layer_id());
        self.bit.paint(&app, &l, look, motion);
        super::tema::mark_art(app.ctx(), app.layer_id());
        // diagonal blanca (entra estirándose)
        let dg = ease((self.enter.start.elapsed().as_secs_f32() / 0.3).min(1.0));
        let dm = base.then(Af::translate(1003.0, -40.0)).then(Af::rotate(14.0)).then(Af::scale(1.0, dg));
        fill(&app, &[dm.t(-3.0, 0.0), dm.t(3.0, 0.0), dm.t(3.0, 1100.0), dm.t(-3.0, 1100.0)], B);

        // ---- HUD
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &d.status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        if clicks.notices {
            act = Some(Action::Notices);
        }
        if ctx.input(|i| i.key_pressed(Key::F9)) {
            sfx::set_on(!sfx::on());
        }

        // ---- opciones
        let el = self.enter.start.elapsed().as_secs_f32();
        for i in 0..6 {
            let on = i == self.sel;
            // entrada: desde la izquierda con giro y rebote
            let ti = ((el - 0.05 - i as f32 * 0.035) / 0.32).clamp(0.0, 1.0);
            let k = if motion { back(ti) } else { 1.0 };
            let ox = -700.0 * (1.0 - k);
            let orot = -6.0 * (1.0 - k);
            let left = 60.0 + 56.0 + if i % 2 == 1 { 40.0 } else { 0.0 } + i as f32 * 14.0 + ox;
            let top = 50.0 + 170.0 + i as f32 * 104.0;
            let m = Af::translate(left, top + 52.0).then(Af::rotate(orot));
            // ancho de la palabra (para la cinta y el ratón)
            let word_w: f32 = self.letters[i].iter().map(|lt| letter_w(&app, &l, lt)).sum();
            let an = word_w * 1.14 + 230.0;
            let hit = Rect::from_min_max(l.p(left - 30.0, top), l.p(left - 30.0 + an.max(word_w + 80.0), top + 104.0));
            let resp = ui.interact(hit, ui.id().with(("p5op", i)), egui::Sense::click());
            hover_own(&resp);
            if input && resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.select(i);
            }
            if input && resp.clicked() {
                self.select(i);
                act = Some(Action::Open(i));
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if on {
                self.ribbon(&app, &l, m, an);
            }
            // [>] y letras
            let st = self.sel_at.lin();
            let (sc, rot, dx, dy) = if on {
                if motion {
                    (keys(st, &[(0.0, 1.7), (0.4, 1.32), (1.0, 1.14)]), keys(st, &[(0.0, -9.0), (0.4, -1.0), (1.0, -3.0)]), keys(st, &[(0.0, 30.0), (0.4, 0.0), (1.0, 0.0)]), keys(st, &[(0.0, -10.0), (0.4, 0.0), (1.0, 0.0)]))
                } else {
                    (1.14, -3.0, 0.0, 0.0)
                }
            } else {
                (1.0, 0.0, 0.0, 0.0)
            };
            if on {
                let g = galley(&app, &l, "[>]", mono(), 28.0, 0.0, N);
                let c = m.t(21.0, 0.0);
                app.galley(l.p(c.x, c.y) - g.size() / 2.0, g, N);
            }
            // origen del giro: al principio de la palabra, al 60 % de su alto
            let wm = m.then(Af::translate(56.0 + dx, 10.0 + dy)).then(Af::rotate(rot)).then(Af::scale(sc, sc));
            let glitch_ms = self.sel_at.start.elapsed().as_millis() as f32;
            let mut x = 0.0;
            for (j, lt) in self.letters[i].iter().enumerate() {
                let w = letter_w(&app, &l, lt);
                let gray = on && j % 3 == 1 && glitch_ms < 180.0 + j as f32 * 25.0 && motion;
                self.letter(&app, &l, &wm, x, w, lt, on, gray, sc);
                x += w;
            }
        }
        if !self.sel_at.done() || el < 0.6 {
            ctx.request_repaint();
        }

        // ---- vista previa
        self.preview(&app, &l, d, el, motion);

        // ---- abajo: amigos y «Volver a…»
        if let Some(a) = self.friends_plate(ui, &app, &l, d) {
            act = Some(a);
        }
        if let Some(a) = self.back_plate(ui, &app, &l, d) {
            act = Some(a);
        }
        // Bit vive a 30 fps mientras la ventana tiene el foco (§8)
        if ctx.input(|i| i.focused) && motion {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        if !input {
            act = None;
        }
        if self.exit.is_some() {
            return self.exit_dialog(ui, &l, screen, d);
        }
        if let Some(Action::Open(_)) = act {
            sfx::play("confirmar");
        }
        act
    }

    /// Cinta de 5 capas de la opción elegida (sombra, contorno, cinta con cola en pico, esquirla).
    fn ribbon(&self, p: &Painter, l: &Lienzo, m: Af, an: f32) {
        let el = self.sel_at.start.elapsed().as_secs_f32();
        let rev = |delay: f32| if reduce_motion() { 1.0 } else { ease(((el - delay) / 0.22).clamp(0.0, 1.0)) };
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(m).then(Af::translate(-30.0, -50.0));
        let cola = [(0.0, 0.14), (0.84, 0.0), (0.84, 0.18), (1.0, 0.04), (0.87, 0.5), (1.0, 0.98), (0.84, 0.80), (0.83, 1.0), (0.02, 0.88)];
        // transformaciones CSS alrededor del centro de la capa (an × 100)
        let layer = |extra: Af| base.then(Af::translate(an / 2.0, 50.0)).then(extra).then(Af::translate(-an / 2.0, -50.0));
        let poly = |mm: &Af, t: f32| -> Vec<Pos2> { cola.iter().map(|(x, y)| mm.t(x * an * t, y * 100.0)).collect() };
        let c1 = layer(Af::translate(16.0, 12.0).then(Af::skew_x(-8.0)).then(Af::rotate(-1.5)));
        fill(p, &poly(&c1, rev(0.0)), Color32::from_rgb(0x5A, 0x5A, 0x60));
        let c2 = layer(Af::translate(-6.0, -5.0).then(Af::scale(1.03, 1.12)).then(Af::rotate(-2.5)));
        fill(p, &poly(&c2, rev(0.03)), Color32::BLACK);
        let c3 = layer(Af::rotate(-2.5));
        fill(p, &poly(&c3, rev(0.06)), B);
        // esquirla de la cola: caja (an−160, −14, 150×60) girada 9°
        let t4 = rev(0.12);
        if t4 > 0.0 {
            let c4 = base.then(Af::translate(an - 160.0 + 75.0, -14.0 + 30.0)).then(Af::rotate(9.0)).then(Af::translate(-75.0, -30.0));
            let shard = [(0.0, 0.7), (1.0, 0.0), (0.78, 1.0), (0.0, 1.0)];
            fill(p, &shard.iter().map(|(x, y)| c4.t(x * 150.0 * t4, y * 60.0)).collect::<Vec<_>>(), B);
        }
    }

    /// Una letra recortada en `x` (px de la palabra) bajo la transformación de la palabra.
    #[allow(clippy::too_many_arguments)]
    fn letter(&self, p: &Painter, l: &Lienzo, wm: &Af, x: f32, w: f32, lt: &Letter, on: bool, gray: bool, sc: f32) {
        let fam = rec_font(lt.font);
        let h = lt.size * 0.95;
        // caja de la letra: abajo alineada (flex-end), centro de giro en su centro
        let cxl = x + w / 2.0;
        let cyl = -h / 2.0 + 30.0;
        let center_lienzo = wm.t(cxl, cyl);
        let center = l.p(center_lienzo.x, center_lienzo.y);
        let rot_total = lt.rot + (wm.b.atan2(wm.a)).to_degrees();
        let (fg, bg) = match (lt.inv, on) {
            (false, false) => (B, None),
            (true, false) => (N, Some(B)),
            (false, true) => (N, None),
            (true, true) => (B, Some(N)),
        };
        let fg = if gray { G4 } else { fg };
        // (las letras se maquetan a su tamaño final y la animación escala la malla: ver text_rot_scaled)
        let base_sc = if on { 1.14 } else { 1.0 };
        let px = lt.size * base_sc;
        let zk = sc / base_sc;
        if let Some(bg) = bg {
            let m = Af::translate(center.x, center.y).then(Af::rotate(rot_total));
            let (hw, hh) = (l.s(w * sc) / 2.0, l.s(h * sc) / 2.0);
            fill(p, &[m.t(-hw, -hh), m.t(hw, -hh), m.t(hw, hh), m.t(-hw, hh)], bg);
        }
        let mk = |c: Color32| galley(p, l, &lt.ch, fam.clone(), px, 0.0, c);
        if on && bg.is_none() {
            // contorno blanco (text-shadow de 2 px) para que se lea sobre la cinta
            for (ox, oy) in [(2.0, 0.0), (-2.0, 0.0), (0.0, 2.0), (0.0, -2.0)] {
                text_rot_scaled(p, center + l.v(ox, oy), mk(B), rot_total, B, zk);
            }
        }
        if lt.font == 1 || lt.font == 3 {
            // (Georgia Bold y Arial Black de los prototipos no se pueden distribuir: Cormorant e
            // Inter se engordan pintándolas desplazadas)
            for k in 1..=3 {
                text_rot_scaled(p, center + l.v(0.6 * k as f32 * sc, 0.0), mk(fg), rot_total, fg, zk);
            }
        }
        text_rot_scaled(p, center, mk(fg), rot_total, fg, zk);
    }

    fn preview(&self, p: &Painter, l: &Lienzo, d: &Data, el: f32, motion: bool) {
        let (x0, y0) = (60.0 + 1380.0, 50.0 + 210.0);
        // entrada desde la derecha con giro
        let tp = ((el - 0.12) / 0.35).clamp(0.0, 1.0);
        let k = if motion { back(tp) } else { 1.0 };
        let (ox, orot) = (500.0 * (1.0 - k), 10.0 * (1.0 - k));
        let alpha = tp.min(1.0);
        let fade = |c: Color32| c.gamma_multiply(alpha);
        text(p, l, x0 + ox, y0, Align2::LEFT_TOP, if en() { "// PREVIEW" } else { "// VISTA PREVIA" }, mono(), 16.0, 3.0, fade(G4));
        // tarjeta: al cambiar de opción entra girada desde la derecha (200 ms)
        let ct = (self.title_at.elapsed().as_secs_f32() / 0.2).clamp(0.0, 1.0);
        let ck = if motion { back(ct) } else { 1.0 };
        let crot = -9.0 + 6.0 * ck + orot;
        let cdx = 40.0 * (1.0 - ck) + ox;
        let calpha = (0.3 + 0.7 * ct.min(1.0)) * alpha;
        let cm = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(Af::translate(x0 + 170.0 + cdx, y0 + 34.0 + 170.0)).then(Af::rotate(crot)).then(Af::translate(-170.0, -170.0));
        let sq = |m: &Af, dx: f32, dy: f32| vec![m.t(dx, dy), m.t(340.0 + dx, dy), m.t(340.0 + dx, 340.0 + dy), m.t(dx, 340.0 + dy)];
        fill(p, &sq(&cm, 12.0, 12.0), G3.gamma_multiply(calpha));
        fill(p, &sq(&cm, 0.0, 0.0), B.gamma_multiply(calpha));
        // semitono en la esquina (triángulo de 140 px)
        let dot = G4.gamma_multiply(calpha);
        let mut yy = 206.0;
        while yy < 340.0 {
            let mut xx = 206.0;
            while xx < 340.0 {
                if (xx - 200.0) + (yy - 200.0) >= 140.0 {
                    p.circle_filled(cm.t(xx, yy), 2.0 * cm.k(), dot);
                }
                xx += 12.0;
            }
            yy += 12.0;
        }
        icon(p, &cm.then(Af::translate(40.0, 40.0)).then(Af::scale(2.6, 2.6)), self.sel, calpha);
        // título que se desencripta (38 ms por letra) y descripción
        let (title, desc) = (&d.ops[self.sel].1, &d.ops[self.sel].2);
        let kk = (self.title_at.elapsed().as_millis() / 38) as usize;
        let ty = y0 + 34.0 + 340.0 + 34.0 + 16.0;
        let mut job = egui::text::LayoutJob::default();
        const S: &[u8] = b"#$%&@!?*";
        for (i, c) in title.chars().enumerate() {
            let (ch, col) = if i < kk || !motion {
                (c.to_string(), B)
            } else if i == kk {
                ((S[(hash(i as u64 ^ kk as u64) % S.len() as u64) as usize] as char).to_string(), G4)
            } else {
                (c.to_string(), G3)
            };
            job.append(&ch, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 52.0), color: fade(col), extra_letter_spacing: l.s(-2.0), ..Default::default() });
        }
        let g = p.layout_job(job);
        let tpos = l.p(x0 + ox, ty);
        for k in 1..=4 {
            p.galley(tpos + l.v(0.5 * k as f32, 0.0), g.clone(), B);
        }
        p.galley(tpos, g, B);
        if kk <= title.chars().count() && motion {
            p.ctx().request_repaint();
        }
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(380.0);
        job.append(desc, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 21.0), color: fade(G5), line_height: Some(l.s(28.0)), ..Default::default() });
        let g = p.layout_job(job);
        p.galley(l.p(x0 + ox, ty + 72.0), g, G5);
    }

    fn friends_plate(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, d: &Data) -> Option<Action> {
        let (letters, head, sub, room) = &d.friends;
        let gh = galley(p, l, head, inter(), 22.0, 0.0, N);
        let av = if letters.is_empty() { 0.0 } else { 40.0 + (letters.len() as f32 - 1.0) * 30.0 + 16.0 };
        // (con «Volver a…» al lado, sin llegar a su placa)
        let gs = galley_fit(p, l, sub, mono(), 14.0, 1.0, G3, if d.back.is_some() && !*room { 336.0 - av } else { 900.0 });
        let gr = room.then(|| galley(p, l, &tx_room(), bc(), 16.0, 0.0, B));
        let text_w = (gh.size().x.max(gs.size().x)) / l.scale;
        let w = 12.0 + av + text_w + 16.0 + 12.0 + gr.as_ref().map(|g| g.size().x / l.scale + 36.0).unwrap_or(0.0) + 22.0;
        let h = 66.0;
        let (x, y) = (60.0 + 40.0, 50.0 + 980.0 - 30.0 - h);
        let m = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(Af::translate(x + w / 2.0, y + h / 2.0)).then(Af::rotate(-2.0)).then(Af::translate(-w / 2.0, -h / 2.0));
        let rect = |e: f32| vec![m.t(-e, -e), m.t(w + e, -e), m.t(w + e, h + e), m.t(-e, h + e)];
        fill(p, &rect(6.0), B);
        fill(p, &rect(3.0), N);
        fill(p, &rect(0.0), B);
        let mut cx = 12.0;
        for (i, lt) in letters.iter().enumerate() {
            let c = m.t(cx + 20.0 + i as f32 * 30.0, h / 2.0);
            match d.friend_avatars.get(i).and_then(|t| t.as_ref()) {
                Some(t) => super::salon::avatar(p, l, c, 40.0, lt, Some(t), B, N, 18.0),
                None => {
                    p.circle(c, l.s(20.0), N, l.stroke(3.0, B));
                    let g = galley(p, l, lt, inter(), 18.0, 0.0, B);
                    p.galley(c - g.size() / 2.0, g, B);
                }
            }
        }
        cx += av;
        // (las dos líneas, centradas en vertical en la placa)
        let (hh, hs) = (gh.size().y / l.scale, gs.size().y / l.scale);
        let tm = m.then(Af::translate(cx, (h - hh - hs) / 2.0));
        text_rot_at(p, l, &tm, 0.0, 0.0, gh, N);
        text_rot_at(p, l, &tm, 0.0, hh, gs, G3);
        cx += text_w + 16.0;
        // punto que late
        let beat = 0.62 + 0.38 * (self.started.elapsed().as_secs_f32() * std::f32::consts::TAU / 1.2).cos();
        p.circle_filled(m.t(cx + 6.0, h / 2.0), l.s(6.0), N.gamma_multiply(beat));
        cx += 12.0 + 14.0;
        let chip_x = cx;
        if let Some(g) = gr {
            let gw = g.size().x / l.scale;
            let r = [m.t(cx + 6.0, 18.0), m.t(cx + gw + 30.0, 18.0), m.t(cx + gw + 24.0, 48.0), m.t(cx, 48.0)];
            fill(p, &r, N);
            text_rot_at(p, l, &m, cx + 15.0, 22.0, g, B);
        }
        let hit = Rect::from_min_max(l.p(x, y), l.p(x + w, y + h));
        let resp = ui.interact(hit, ui.id().with("p5ult"), egui::Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if !resp.clicked() {
            return None;
        }
        // la sala (si hay) en su etiqueta de la derecha; el resto de la placa lleva a Amigos
        let on_chip = *room && resp.interact_pointer_pos().is_some_and(|q| l.inv(q).x >= x + chip_x - 4.0);
        Some(if on_chip { Action::Room } else { Action::Open(3) })
    }

    fn back_plate(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, d: &Data) -> Option<Action> {
        let (title, sub) = d.back.as_ref()?;
        let gt = galley(p, l, title, bc(), 30.0, 0.5, B);
        let gs = galley(p, l, sub, mono(), 12.0, 2.0, G5);
        let tw = gt.size().x.max(gs.size().x) / l.scale + 50.0;
        let h = 64.0;
        let (x, y) = (60.0 + 470.0, 50.0 + 980.0 - 34.0 - h);
        let m = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(Af::translate(x, y + h / 2.0)).then(Af::rotate(-2.0)).then(Af::translate(0.0, -h / 2.0));
        let beat = 0.62 + 0.38 * (self.started.elapsed().as_secs_f32() * std::f32::consts::TAU / 1.2).cos();
        // cuadro del ▶
        let sq = |e: f32| vec![m.t(-e, -e), m.t(64.0 + e, -e), m.t(64.0 + e, h + e), m.t(-e, h + e)];
        fill(p, &sq(6.0), B);
        fill(p, &sq(3.0), N);
        fill(p, &sq(0.0), B);
        fill(p, &[m.t(21.0, 17.0), m.t(43.0, 32.0), m.t(21.0, 47.0)], N.gamma_multiply(beat));
        // texto en placa negra inclinada
        let sk = m.then(Af::translate(60.0, 0.0)).then(Af::skew_x(-10.0));
        let pl = vec![sk.t(0.0, 0.0), sk.t(tw, 0.0), sk.t(tw, h), sk.t(0.0, h)];
        fill(p, &pl, N);
        super::geom::line(p, &pl, true, l.stroke(3.0, B));
        let (ht, hsub) = (gt.size().y / l.scale, gs.size().y / l.scale);
        let ty0 = (h - ht - hsub) / 2.0;
        text_rot_at(p, l, &m, 80.0, ty0, gt, B);
        p.circle_filled(m.t(84.0, 47.0), l.s(4.0), B.gamma_multiply(beat));
        text_rot_at(p, l, &m, 96.0, ty0 + ht, gs, G5);
        // tecla R
        let gk = galley(p, l, "R", bc(), 15.0, 0.0, N);
        let kx = 60.0 + tw - 4.0;
        fill(p, &[m.t(kx, -16.0), m.t(kx + 22.0, -14.0), m.t(kx + 20.0, 4.0), m.t(kx - 2.0, 2.0)], B);
        text_rot_at(p, l, &m, kx + 5.0, -15.0, gk, N);
        let hit = Rect::from_min_max(l.p(x, y), l.p(x + 60.0 + tw, y + h));
        let resp = ui.interact(hit, ui.id().with("p5volv"), egui::Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked().then_some(Action::Back)
    }

    /// «¿Salir?» si se comparte este PC: dejar junto al reloj · salir · cancelar.
    fn exit_dialog(&mut self, ui: &mut egui::Ui, l: &Lienzo, screen: Rect, d: &Data) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let (a, sel) = self.exit.as_mut().unwrap();
        let a = *a;
        let opts: Vec<String> = if d.sharing { vec![tx_keep(), tx_quit(), tx_cancel()] } else { vec![tx_quit(), tx_cancel()] };
        let nopt = opts.len();
        let (down, up, enter, esc) = ctx.input(|i| (i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight), i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::Enter), esc_once(i)));
        // (el mismo Esc que lo abrió no lo cierra: antes solo parpadeaba)
        let esc = esc && a.start.elapsed().as_secs_f32() > 0.2;
        let st = scroll_steps(&ctx, "p5_salir");
        if down || st > 0 {
            *sel = (*sel + 1) % nopt;
        }
        if up || st < 0 {
            *sel = (*sel + nopt - 1) % nopt;
        }
        let mut choose = if enter { Some(*sel) } else { None };
        if esc {
            choose = Some(nopt - 1);
        }
        let sel_now = *sel;
        let fg = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("p5salir")));
        let r = l.r(560.0, 330.0, 800.0, 380.0);
        dialog_box(&fg, l, screen, r, &a);
        a.tick(&ctx);
        let t = a.t();
        let r = r.translate(egui::vec2(0.0, l.s(40.0) * (1.0 - t)));
        let o = l.inv(r.min);
        text(&fg, l, o.x + 40.0, o.y + 30.0, Align2::LEFT_TOP, &tx_exit_title(), bc(), 44.0, 0.0, N);
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(720.0);
        job.append(&if d.sharing { tx_exit_body() } else { tx_exit_body_alone() }, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 20.0), color: N, ..Default::default() });
        fg.galley(l.p(o.x + 40.0, o.y + 100.0), fg.layout_job(job), N);
        let mut x = o.x + 40.0;
        for (i, lab) in opts.iter().enumerate() {
            let g = galley(&fg, l, lab, bc(), 24.0, 0.0, if i == sel_now { B } else { N });
            let w = g.size().x / l.scale + 40.0;
            let br = l.r(x, o.y + 280.0, w, 48.0);
            let q = skew_quad(br, -12.0).to_vec();
            if i == sel_now {
                fg.add(Shape::convex_polygon(q, N, Stroke::NONE));
            } else {
                fg.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, N)));
            }
            fg.galley(br.center() - g.size() / 2.0, g, B);
            let resp = ui.interact(br, ui.id().with(("p5salir_b", i)), egui::Sense::click());
            if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.exit.as_mut().unwrap().1 = i;
            }
            if resp.clicked() {
                choose = Some(i);
            }
            x += w + 18.0;
        }
        // (sin compartir no hay «dejar junto al reloj»: las opciones empiezan en «salir»)
        let choose = choose.map(|c| if d.sharing { c } else { c + 1 });
        match choose {
            Some(0) => {
                self.exit = None;
                Some(Action::Hide)
            }
            Some(1) => Some(Action::Quit),
            Some(_) => {
                self.exit = None;
                sfx::play("cerrar");
                None
            }
            None => None,
        }
    }
}

/// Veces que se ha pulsado `k` en este fotograma (con repetición).
fn presses(i: &egui::InputState, k: Key) -> usize {
    i.events.iter().filter(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if *key == k)).count()
}

/// Ancho de una letra recortada (con su relleno lateral).
fn letter_w(p: &Painter, l: &Lienzo, lt: &Letter) -> f32 {
    let g = galley(p, l, &lt.ch, rec_font(lt.font), lt.size, 0.0, B);
    g.size().x / l.scale + if lt.inv { 10.0 } else { 4.0 }
}

/// Texto con la transformación `m` (lienzo) en (x, y) de esa transformación, girado como ella.
fn text_rot_at(p: &Painter, l: &Lienzo, m: &Af, x: f32, y: f32, g: std::sync::Arc<egui::Galley>, c: Color32) {
    let pos = m.t(x, y);
    let ang = m.b.atan2(m.a);
    let _ = l;
    p.add(egui::epaint::TextShape::new(pos, g, c).with_angle(ang));
}

/// Iconos propios de la vista previa (viewBox 100, negro sobre blanco).
fn icon(p: &Painter, m: &Af, i: usize, alpha: f32) {
    let n = N.gamma_multiply(alpha);
    let w = B.gamma_multiply(alpha);
    let rect = |x: f32, y: f32, ww: f32, h: f32, r: f32, rot: Option<(f32, f32, f32)>, c: Color32| {
        let mm = match rot {
            Some((a, cx, cy)) => m.then(Af::translate(cx, cy)).then(Af::rotate(a)).then(Af::translate(-cx, -cy)),
            None => *m,
        };
        fill(p, &super::geom::rrect(x, y, ww, h, r).iter().map(|q| mm.p(*q)).collect::<Vec<_>>(), c);
    };
    let circ = |x: f32, y: f32, r: f32, c: Color32| p.circle_filled(m.t(x, y), r * m.k(), c);
    match i {
        0 => {
            rect(14.0, 24.0, 16.0, 60.0, 2.0, None, n);
            rect(34.0, 16.0, 16.0, 68.0, 2.0, None, n);
            rect(56.0, 28.0, 14.0, 56.0, 2.0, Some((-14.0, 63.0, 56.0)), n);
            rect(10.0, 84.0, 80.0, 6.0, 0.0, None, n);
        }
        1 => {
            circ(24.0, 70.0, 13.0, n);
            circ(76.0, 30.0, 13.0, n);
            draw(p, &path("M30 62 L70 38"), m, None, Some((10.0, n)));
            rect(58.0, 62.0, 28.0, 20.0, 3.0, None, n);
            rect(14.0, 18.0, 28.0, 20.0, 3.0, None, n);
        }
        2 => {
            circ(50.0, 56.0, 9.0, n);
            draw(p, &path("M30 76 A28 28 0 0 1 30 36 M70 36 A28 28 0 0 1 70 76 M18 88 A44 44 0 0 1 18 24 M82 24 A44 44 0 0 1 82 88"), m, None, Some((8.0, n)));
        }
        3 => {
            circ(50.0, 30.0, 14.0, n);
            circ(22.0, 42.0, 10.0, n);
            circ(78.0, 42.0, 10.0, n);
            draw(p, &path("M24 90 Q50 40 76 90 Z"), m, Some(n), None);
            draw(p, &path("M4 86 Q22 50 38 74 L34 86 Z M96 86 Q78 50 62 74 L66 86 Z"), m, Some(n), None);
        }
        4 => {
            rect(12.0, 20.0, 76.0, 60.0, 6.0, None, n);
            circ(36.0, 46.0, 11.0, w);
            draw(p, &path("M20 72 Q36 52 52 72 Z"), m, Some(w), None);
            rect(58.0, 38.0, 22.0, 6.0, 0.0, None, w);
            rect(58.0, 52.0, 16.0, 6.0, 0.0, None, w);
        }
        _ => {
            for k in 0..10 {
                let mm = m.then(Af::translate(50.0, 50.0)).then(Af::rotate(k as f32 * 36.0));
                fill(p, &[mm.t(-6.0, -40.0), mm.t(6.0, -40.0), mm.t(6.0, -24.0), mm.t(-6.0, -24.0)], n);
            }
            circ(50.0, 50.0, 26.0, n);
            circ(50.0, 50.0, 10.0, w);
        }
    }
}

// textos (castellano / inglés según el idioma del programa)
fn es() -> bool {
    !en()
}
fn tx_room() -> String {
    if es() { "VER LA SALA [S]".into() } else { "SEE THE ROOM [S]".into() }
}
fn tx_keep() -> String {
    if es() { "DEJAR JUNTO AL RELOJ".into() } else { "KEEP NEXT TO THE CLOCK".into() }
}
fn tx_quit() -> String {
    if es() { "SALIR".into() } else { "QUIT".into() }
}
fn tx_cancel() -> String {
    if es() { "CANCELAR".into() } else { "CANCEL".into() }
}
fn tx_exit_title() -> String {
    if es() { "¿SALIR DE BRIDGE;GATE?".into() } else { "QUIT BRIDGE;GATE?".into() }
}
fn tx_exit_body_alone() -> String {
    if es() { "Se cerrará Bridge;Gate en este PC.".into() } else { "Bridge;Gate will close on this PC.".into() }
}
fn tx_exit_body() -> String {
    if es() {
        "Si sales, nadie podrá conectarse a este PC. Puedes dejarlo junto al reloj para que siga disponible.".into()
    } else {
        "If you quit, nobody can connect to this PC. You can keep it next to the clock so it stays available.".into()
    }
}
