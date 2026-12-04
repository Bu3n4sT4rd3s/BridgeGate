//! Transiciones entre pantallas y pestañas (spec-egui.md §12, `zu_transiciones.html` entradas 4, 6
//! y 8): SEMITONO, TELE y ESTRELLA, una al azar cada vez y sin repetir la anterior. La pantalla
//! cambia a la mitad (t = 0,5): la primera mitad tapa la vieja y la segunda destapa la nueva.

use super::*;
use eframe::egui;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Semitono,
    Tele,
    Estrella,
}

impl Kind {
    pub fn secs(self) -> f32 {
        match self {
            Kind::Semitono => 1.1,
            Kind::Tele => 0.8,
            Kind::Estrella => 0.9,
        }
    }
    fn sound(self) -> &'static str {
        match self {
            Kind::Semitono => "barrido",
            Kind::Tele => "tele_off",
            Kind::Estrella => "encaje",
        }
    }
}

struct State {
    kind: Kind,
    start: Instant,
    /// Captura de la pantalla vieja (TELE), cuando llega.
    snap: Option<egui::TextureHandle>,
    wants_snap: bool,
}

static CUR: Mutex<Option<State>> = Mutex::new(None);
static LAST: Mutex<Option<Kind>> = Mutex::new(None);
static SNAP: Mutex<Option<std::sync::Arc<egui::ColorImage>>> = Mutex::new(None);

fn pick() -> Kind {
    let mut last = LAST.lock().unwrap();
    let all = [Kind::Semitono, Kind::Tele, Kind::Estrella];
    let opts: Vec<Kind> = all.iter().copied().filter(|k| Some(*k) != *last).collect();
    let k = opts[(rand::random::<u32>() as usize) % opts.len()];
    *last = Some(k);
    k
}

/// Empieza una transición completa y devuelve su duración (s).
pub fn start(ctx: &egui::Context) -> f32 {
    let kind = std::env::var("PUENTE_P5_TRANS").ok().and_then(|v| match v.as_str() {
        "semitono" => Some(Kind::Semitono),
        "tele" => Some(Kind::Tele),
        "estrella" => Some(Kind::Estrella),
        _ => None,
    }).unwrap_or_else(pick);
    sfx::play(kind.sound());
    if kind == Kind::Tele {
        *SNAP.lock().unwrap() = None;
        let c2 = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            *SNAP.lock().unwrap() = Some(img);
            c2.request_repaint();
        })));
    }
    *CUR.lock().unwrap() = Some(State { kind, start: Instant::now(), snap: None, wants_snap: kind == Kind::Tele });
    settle(kind.secs() + 0.35);
    kind.secs()
}

/// Cambio de pestaña dentro de una pantalla: solo el sonido de navegación (sin transición: las
/// transiciones son para cambiar de pantalla; en cada pestaña cansaban y tapaban el contenido).
pub fn tab(_ctx: &egui::Context) {
    sfx::nav("pestana");
    settle(0.35);
}

static SETTLE: Mutex<Option<Instant>> = Mutex::new(None);

/// El contenido está entrando (animación de entrada) durante `secs`.
pub fn settle(secs: f32) {
    *SETTLE.lock().unwrap() = Some(Instant::now() + std::time::Duration::from_secs_f32(secs));
}

/// ¿Aún entra el contenido? (transición en curso o pestaña recién cambiada)
pub fn settling() -> bool {
    CUR.lock().unwrap().is_some() || SETTLE.lock().unwrap().is_some_and(|t| Instant::now() < t)
}

/// Lo que le queda a la mitad que destapa (0 si no hay transición o aún está tapando).
pub fn reveal_left() -> std::time::Duration {
    let g = CUR.lock().unwrap();
    match g.as_ref() {
        Some(s) => {
            let total = std::time::Duration::from_secs_f32(s.kind.secs());
            let e = s.start.elapsed();
            if e >= total / 2 { total.saturating_sub(e) } else { std::time::Duration::ZERO }
        }
        None => std::time::Duration::ZERO,
    }
}

/// Progreso 0..1 (None si no hay ninguna).
pub fn progress() -> Option<f32> {
    CUR.lock().unwrap().as_ref().map(|s| (s.start.elapsed().as_secs_f32() / s.kind.secs()).min(1.0))
}

fn eio(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Dibuja la transición en curso encima de todo (llamar cada fotograma).
pub fn draw(ctx: &egui::Context) {
    let mut g = CUR.lock().unwrap();
    let Some(st) = g.as_mut() else { return };
    // captura para TELE
    if st.wants_snap {
        let img = SNAP.lock().unwrap().take();
        if let Some(img) = img {
            st.snap = Some(ctx.load_texture("p5_trans_snap", (*img).clone(), egui::TextureOptions::LINEAR));
            st.wants_snap = false;
        }
    }
    let t = (st.start.elapsed().as_secs_f32() / st.kind.secs()).min(1.0);
    if t >= 1.0 {
        *g = None;
        return;
    }
    let screen = ctx.content_rect();
    let l = Lienzo::fit(screen);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("p5_trans")));
    let p = p.with_clip_rect(app_rect(&l));
    // lienzo del prototipo: 1800×980 dentro del marco (60, 50)
    let (w, h) = (1800.0f32, 980.0f32);
    let at = |x: f32, y: f32| l.p(60.0 + x, 50.0 + y);
    match st.kind {
        Kind::Semitono => {
            let s = 46.0;
            let d2 = Color32::from_rgb(0x1F, 0x1F, 0x23);
            let mut y = 0.0;
            let mut row = 0;
            while y < h + s {
                let mut x = 0.0;
                while x < w + s {
                    let pp = x / w * 0.7 + y / h * 0.3;
                    let k = if t < 0.5 { t * 2.0 * 1.6 - pp } else { 1.0 - ((t - 0.5) * 2.0 * 1.6 - pp) };
                    let k = k.clamp(0.0, 1.0);
                    if k > 0.0 {
                        let r = s * 0.78 * eio(k);
                        let c = at(x + (row % 2) as f32 * s / 2.0, y);
                        p.circle_filled(c, l.s(r), if k < 0.999 { d2 } else { N });
                        if k > 0.05 && k < 0.7 {
                            p.circle_stroke(c, l.s(r), Stroke::new(l.s(2.0), B));
                        }
                    }
                    x += s;
                }
                y += s;
                row += 1;
            }
        }
        Kind::Tele => {
            // desgarro en franjas de la pantalla vieja (semilla fija por fotograma del prototipo)
            if t < 0.42 {
                let k = t / 0.42;
                if let Some(tex) = &st.snap {
                    let mut sem: u32 = (t * 60.0) as u32 + 1;
                    let mut rnd = || {
                        sem = (sem * 9301 + 49297) % 233280;
                        sem as f32 / 233280.0
                    };
                    let full = screen;
                    for _ in 0..14 {
                        let y = rnd() * full.height();
                        let hh = l.s(8.0 + rnd() * 60.0);
                        let dx = (rnd() - 0.5) * l.s(220.0) * k;
                        let r = Rect::from_min_size(pos2(full.left() + dx, full.top() + y), vec2(full.width(), hh));
                        let uv = Rect::from_min_max(pos2(0.0, y / full.height()), pos2(1.0, ((y + hh) / full.height()).min(1.0)));
                        p.image(tex.id(), r, uv, Color32::WHITE);
                    }
                }
                p.rect_filled(app_rect(&l), 0.0, Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, (k * 0.25 * 255.0) as u8));
            }
            let sq = if t < 0.5 { ((t - 0.42) / 0.08).max(0.0) } else if t < 0.58 { 1.0 } else { (1.0 - (t - 0.58) / 0.12).max(0.0) };
            if sq > 0.0 {
                let hh = h * (1.0 - sq) / 2.0;
                p.rect_filled(Rect::from_min_max(at(0.0, 0.0), at(w, hh + 2.0)), 0.0, Color32::BLACK);
                p.rect_filled(Rect::from_min_max(at(0.0, h - hh - 2.0), at(w, h)), 0.0, Color32::BLACK);
                if sq > 0.85 {
                    let f = 1.0 - (sq - 0.85) / 0.15 * 0.9;
                    p.rect_filled(Rect::from_min_max(at(w * (0.5 - 0.5 * f), h / 2.0 - 3.0), at(w * (0.5 + 0.5 * f), h / 2.0 + 3.0)), 0.0, B);
                }
            }
        }
        Kind::Estrella => {
            let k = if t < 0.5 { 1.0 - eio(t * 2.0) } else { eio((t - 0.5) * 2.0) };
            let rr = (w * w + h * h).sqrt() * 1.1 * k + 2.0;
            let rot = t * 2.4;
            let (cx, cy) = (w / 2.0, h / 2.0);
            let pts: Vec<Pos2> = (0..10)
                .map(|i| {
                    let r = if i % 2 == 1 { rr * 0.45 } else { rr };
                    let a = rot - std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
                    at(cx + a.cos() * r, cy + a.sin() * r)
                })
                .collect();
            // fuera de la estrella, negro: un triángulo por punta hasta el borde (relleno par-impar)
            let mut m = egui::Mesh::default();
            let big = l.s(4000.0);
            let c = at(cx, cy);
            for i in 0..10 {
                let a = pts[i];
                let b = pts[(i + 1) % 10];
                let fa = c + (a - c).normalized() * big;
                let fb = c + (b - c).normalized() * big;
                let base = m.vertices.len() as u32;
                for v in [a, b, fb, fa] {
                    m.colored_vertex(v, N);
                }
                m.add_triangle(base, base + 1, base + 2);
                m.add_triangle(base, base + 2, base + 3);
            }
            p.add(Shape::mesh(m));
            p.add(Shape::closed_line(pts, Stroke::new(l.s(10.0), B)));
        }
    }
    ctx.request_repaint();
}
