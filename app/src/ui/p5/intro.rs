//! z_intro · intro de la primera vez (unos 14 s, no se puede saltar): la ventana salta a pantalla
//! completa → pantallazo azul → «hackeo» → firma (vídeo «Ignición» con glitch progresivo, MADE BY
//! Buen4sT4rd3s, BIENVENIDO A BRIDGE;GATE) → vuelve a la ventana con el Inicio.

use super::*;
use eframe::egui;
use egui::Align2;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AUTOR: &str = "Buen4sT4rd3s";
const SIM: &[char] = &['<', '>', '/', '\\', '#', '$', '%', '&', '@', '*', '+', '=', '?', '!', '0', '1'];
const BLUE: Color32 = Color32::from_rgb(0x00, 0x78, 0xD7);
/// (antes rojo; el programa es monocromo: decisión del usuario 2026-12-04)
const RED: Color32 = Color32::from_rgb(0x8C, 0x8C, 0x92);

/// Desatura un fotograma RGBA (el vídeo del logo trae el sigilo en rojo; dentro del programa, gris).
fn gray(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        let y = ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8;
        p[0] = y;
        p[1] = y;
        p[2] = y;
    }
}
/// Fin: a los 14 s vuelve la ventana; a los 14,5 s se suelta el teclado.
pub const END: f32 = 14.5;

fn rnd() -> f32 {
    rand::random::<f32>()
}

fn rompe(s: &str, p: f32) -> String {
    s.chars().map(|c| if c != ' ' && rnd() < p { SIM[(rnd() * SIM.len() as f32) as usize % SIM.len()] } else { c }).collect()
}

/// Reproduce el vídeo del logo (H.264 incrustado) a 30 fps desde `at`, en un hilo.
struct Video {
    frame: Arc<Mutex<Option<(usize, crate::portatil::video::Rgba)>>>,
    shown: usize,
    tex: Option<egui::TextureHandle>,
}

impl Video {
    fn new(at: Instant) -> Self {
        let frame = Arc::new(Mutex::new(None));
        // muestra para capturas (sin decodificador compatible): un fotograma fijo de disco
        if let Some(img) = std::env::var_os("PUENTE_P5_INTRO_FOTO").and_then(|p| image::open(p).ok()) {
            let mut i = img.to_rgba8();
            gray(&mut i);
            *frame.lock().unwrap() = Some((1, crate::portatil::video::Rgba { w: i.width() as usize, h: i.height() as usize, px: i.into_raw() }));
            return Self { frame, shown: 0, tex: None };
        }
        let f2 = frame.clone();
        #[cfg(not(test))]
        let _ = std::thread::Builder::new().name("intro-video".into()).spawn(move || {
            let data: &[u8] = include_bytes!("../../../assets/p5/ignicion.h264");
            // unidades de acceso: cada una empieza con su AUD (00 00 00 01 09)
            let mut cuts: Vec<usize> = data.windows(5).enumerate().filter(|(_, w)| *w == [0, 0, 0, 1, 9]).map(|(i, _)| i).collect();
            cuts.push(data.len());
            let Ok(mut dec) = crate::portatil::video::Decoder::new("h264") else {
                tracing::warn!("intro: sin decodificador H.264 (la firma irá sin vídeo)");
                return;
            };
            for (i, w) in cuts.windows(2).enumerate() {
                let due = at + Duration::from_secs_f32(i as f32 / 30.0);
                let now = Instant::now();
                if due > now {
                    std::thread::sleep(due - now);
                }
                if let Ok(Some(mut rgba)) = dec.decode(&data[w[0]..w[1]]) {
                    gray(&mut rgba.px);
                    *f2.lock().unwrap() = Some((i + 1, rgba));
                }
            }
        });
        Self { frame, shown: 0, tex: None }
    }

    fn texture(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if let Ok(mut g) = self.frame.lock() {
            if let Some((n, f)) = g.as_ref() {
                if *n != self.shown {
                    let img = egui::ColorImage::from_rgba_unmultiplied([f.w, f.h], &f.px);
                    match &mut self.tex {
                        Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                        None => self.tex = Some(ctx.load_texture("intro_video", img, egui::TextureOptions::LINEAR)),
                    }
                    self.shown = *n;
                }
            }
            let _ = g.as_mut();
        }
        self.tex.as_ref().map(|t| t.id())
    }
}

/// Estado del glitch del pantallazo (cambia cada 60 ms).
#[derive(Default)]
struct Hack {
    step: i32,
    g: [(f32, f32, f32); 2],
    g0dx: f32,
    inv: bool,
    g0hide: bool,
    texts: Option<[Vec<String>; 3]>,
    pct: String,
    hex: String,
}

pub struct Intro {
    t0: Instant,
    video: Video,
    hack: Hack,
    full: bool,
    restored: bool,
    /// Último fotograma (para el glitch aleatorio, independiente de los FPS).
    last_t: f32,
}

fn bs_texts() -> Vec<String> {
    vec![
        ":(".into(),
        "Tu PC tuvo un problema y necesita reiniciarse. Solo recopilamos información sobre el error y, a continuación, reiniciaremos el equipo.".into(),
        "% completado".into(),
        "Para más información acerca de este problema y posibles soluciones, visita https://www.windows.com/stopcode".into(),
        "Si llamas a un técnico de soporte, proporciónale esta información:".into(),
        "Código de detención: CRITICAL_PROCESS_DIED".into(),
    ]
}

impl Intro {
    pub fn new() -> Self {
        let t0 = Instant::now();
        // sonidos (línea de tiempo del prototipo)
        for (n, d, v) in [("golpe", 1.3, 1.0), ("bsod", 2.1, 2.4), ("tele", 4.3, 2.0), ("tele_off", 6.4, 1.0), ("engranaje", 6.9, 2.0), ("tecleo_nombre", 9.8, 1.8), ("tecleo_sub", 10.8, 1.8), ("tele_off", 13.3, 1.0), ("barrido_vuelta", 14.0, 1.0)] {
            sfx::play_ex(n, d, v);
        }
        for k in 0..4 {
            sfx::play_ex("latido", 8.8 + k as f32 * 1.3, 1.0);
        }
        #[cfg(windows)]
        crate::win::bloqueo::start();
        Self { t0, video: Video::new(t0 + Duration::from_millis(6900)), hack: Hack::default(), full: false, restored: false, last_t: 0.0 }
    }

    /// Dibuja la intro encima de todo y se come el teclado y el ratón. true = ha terminado.
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        let t = self.t0.elapsed().as_secs_f32();
        // glitch progresivo y aleatorio sobre la firma (6,9 s → 13,3 s), como en z_intro.html
        if (6.9..13.3).contains(&t) && !reduce_motion() {
            let i = ((t - 6.9) / 6.4).powi(2);
            let dt = (t - self.last_t).clamp(0.0, 0.1);
            if rand::random::<f32>() < i * 0.12 * dt * 60.0 {
                sfx::play("glitch");
            }
        }
        self.last_t = t;
        // nada llega a lo de debajo
        ctx.input_mut(|i| {
            i.events.clear();
            i.smooth_scroll_delta = egui::Vec2::ZERO;
            i.keys_down.clear();
        });
        if t < END {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        if t >= 1.3 && !self.full {
            self.full = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        }
        if t >= 14.0 && !self.restored {
            self.restored = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            #[cfg(windows)]
            crate::win::bloqueo::stop();
        }
        if t >= END {
            return true;
        }
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::new("p5_intro")).order(egui::Order::Debug).fixed_pos(screen.min).interactable(true).show(ctx, |ui| {
            let (_, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
            let p = ui.painter_at(screen);
            let l = Lienzo::fit(screen);
            if (1.7..2.1).contains(&t) || (6.4..6.9).contains(&t) || (13.75..14.0).contains(&t) {
                p.rect_filled(screen, 0.0, Color32::BLACK);
            } else if (2.1..6.4).contains(&t) {
                self.bsod(&p, &l, screen, t);
            } else if (6.9..13.75).contains(&t) {
                p.rect_filled(screen, 0.0, N);
                self.firma(ctx, &p, &l, t);
            }
        });
        ctx.request_repaint();
        false
    }

    fn bsod(&mut self, p: &Painter, l: &Lienzo, screen: Rect, t: f32) {
        p.rect_filled(screen, 0.0, BLUE);
        let h = &mut self.hack;
        let glitch = t >= 4.3;
        let pct = ((t - 2.1) / 0.18) as i32 * 5 / 2;
        if !glitch {
            h.pct = pct.min(47).to_string();
        }
        let step = if glitch { ((t - 4.3) / 0.06) as i32 + 1 } else { 0 };
        if step != h.step {
            h.step = step;
            let k = step as f32;
            for g in h.g.iter_mut() {
                let y = rnd() * 0.9;
                let hh = 0.03 + rnd() * 0.16;
                *g = (y, hh, (rnd() - 0.5) * (4.0 + k * 0.6) * 10.8);
            }
            h.g0dx = if rnd() < 0.3 { (rnd() - 0.5) * 2.0 * 10.8 } else { 0.0 };
            if step % 3 == 0 {
                let pr = (k * 0.018).min(0.9);
                h.texts = Some([0, 1, 2].map(|_| bs_texts().iter().map(|s| rompe(s, pr)).collect()));
                h.pct = if rnd() < 0.5 { "666".into() } else { "ERR".into() };
            }
            if step > 12 {
                let mut s = String::new();
                for _ in 0..70 {
                    s += &format!("0x{:07x}  ", (rnd() * 1e8) as u32);
                    for _ in 0..16 {
                        s += &format!("{:02x} ", (rnd() * 256.0) as u32);
                    }
                    if rnd() < 0.12 {
                        s += "  >> acceso concedido";
                    } else if rnd() < 0.1 {
                        s += "  >> tomando el control";
                    }
                    s.push('\n');
                }
                h.hex = s;
            }
            h.inv = rnd() < 0.08;
            h.g0hide = step > 16 && rnd() < 0.5;
        }
        if glitch && step > 12 {
            let job = egui::text::LayoutJob::simple(h.hex.clone(), l.font(mono(), 16.2), Color32::from_white_alpha(70), f32::INFINITY);
            p.galley(screen.min + l.v(38.0, 22.0), p.layout_job(job), Color32::WHITE);
        }
        let base = bs_texts();
        let texts = h.texts.clone().unwrap_or_else(|| [base.clone(), base.clone(), base.clone()]);
        if !h.g0hide {
            draw_bs(p, l, &texts[0], &h.pct, h.g0dx, Color32::WHITE);
        }
        if glitch {
            for (i, (y, hh, dx)) in h.g.iter().enumerate() {
                let clip = Rect::from_min_max(pos2(screen.left(), screen.top() + screen.height() * y), pos2(screen.right(), screen.top() + screen.height() * (y + hh)));
                let cp = p.with_clip_rect(clip);
                cp.rect_filled(clip, 0.0, if i == 0 { Color32::from_rgb(0x10, 0x88, 0xE8) } else { Color32::from_rgb(0x00, 0x60, 0xB0) });
                draw_bs(&cp, l, &texts[i + 1], &h.pct, *dx, if i == 0 { Color32::WHITE } else { Color32::from_rgb(0x7F, 0xBF, 0xFF) });
            }
            // líneas de barrido
            let mut y = screen.top();
            while y < screen.bottom() {
                p.rect_filled(Rect::from_min_size(pos2(screen.left(), y), vec2(screen.width(), 2.0)), 0.0, Color32::from_black_alpha(90));
                y += 4.0;
            }
            if h.inv {
                p.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, 200));
            }
        }
    }

    fn firma(&mut self, ctx: &egui::Context, p: &Painter, l: &Lienzo, t: f32) {
        let tf = t - 6.9;
        let k = (tf / 6.4).min(1.0);
        let i2 = k * k;
        let screen = p.clip_rect();
        // cierre (13,3 s): parpadea y se corta en franjas
        let mut clip = screen;
        if t >= 13.3 {
            if rnd() < 0.5 {
                return;
            }
            let a = rnd() * 0.8;
            let b = rnd() * 0.2;
            clip = Rect::from_min_max(pos2(screen.left(), screen.top() + screen.height() * a), pos2(screen.right(), screen.bottom() - screen.height() * b));
        }
        let p = &p.with_clip_rect(clip);
        let vh = 10.8;
        // temblor del bloque
        let (dx, dy) = if rnd() < 0.1 + i2 * 0.5 || t >= 13.3 { ((rnd() - 0.5) * (2.0 + i2 * 40.0), (rnd() - 0.5) * i2 * 14.0) } else { (0.0, 0.0) };
        let size = 66.0 * vh;
        let vc = l.p(960.0 + dx, 37.75 * vh + dy);
        let vr = Rect::from_center_size(vc, vec2(l.s(size), l.s(size)));
        if let Some(tex) = self.video.texture(ctx) {
            let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(tex, vr, full, Color32::WHITE);
            // fantasma rojo
            if rnd() < i2 * 0.7 {
                let o = l.s(4.0 + i2 * 26.0) * if rnd() < 0.5 { -1.0 } else { 1.0 };
                p.image(tex, vr.translate(vec2(o, 0.0)), full, Color32::from_rgba_unmultiplied(0x8C, 0x8C, 0x92, ((0.25 + i2 * 0.35) * 160.0) as u8));
            }
            // cortes horizontales desplazados
            if rnd() < 0.15 + i2 * 0.8 {
                for _ in 0..1 + (i2 * 9.0) as usize {
                    let y = rnd();
                    let hh = 0.01 + rnd() * (0.02 + i2 * 0.12);
                    let ox = l.s((rnd() - 0.5) * (20.0 + i2 * 260.0));
                    let r = Rect::from_min_size(pos2(vr.left() + ox, vr.top() + y * vr.height()), vec2(vr.width(), hh * vr.height()));
                    p.image(tex, r, Rect::from_min_max(pos2(0.0, y), pos2(1.0, y + hh)), Color32::WHITE);
                }
            }
        }
        // máscara redonda (fundido al fondo)
        ring(p, vc, l.s(size) * 0.41, l.s(size) * 0.502, Color32::TRANSPARENT, N);
        ring(p, vc, l.s(size) * 0.502, l.s(size) * 0.75, N, N);
        // textos
        let ta = ((tf - 2.9) / 0.4).clamp(0.0, 1.0);
        if ta > 0.0 {
            let wa = |c: Color32| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (255.0 * ta) as u8);
            text(p, l, 960.0 + dx + 7.0, 62.85 * vh + dy, Align2::CENTER_CENTER, "MADE BY", mono(), 2.2 * vh, 1.4 * vh, wa(Color32::from_rgb(0xB4, 0xB4, 0xBA)));
            let nk = ((tf - 2.9) / 1.1).clamp(0.0, 1.0);
            let mut nm = deco(AUTOR, nk);
            if rnd() < i2 * 0.12 {
                nm = rompe(&nm, 0.15 + i2 * 0.4);
            }
            let ny = 70.2 * vh + dy;
            let shake = if (4.0..4.26).contains(&tf) { (rnd() - 0.5) * 9.0 } else { 0.0 };
            text(p, l, 960.0 + dx + shake - 0.35 * vh, ny + 0.2 * vh, Align2::CENTER_CENTER, &nm, bcb(), 9.5 * vh, 0.4 * vh, Color32::from_rgba_unmultiplied(0x8C, 0x8C, 0x92, (140.0 * ta) as u8));
            text(p, l, 960.0 + dx + shake, ny, Align2::CENTER_CENTER, &nm, bcb(), 9.5 * vh, 0.4 * vh, wa(B));
            if tf >= 3.9 {
                let mut sub = deco(&tx("BIENVENIDO A BRIDGE;GATE", "WELCOME TO BRIDGE;GATE"), ((tf - 3.9) / 0.9).clamp(0.0, 1.0));
                if rnd() < i2 * 0.12 {
                    sub = rompe(&sub, 0.15 + i2 * 0.4);
                }
                text(p, l, 960.0 + dx, 78.85 * vh + dy, Align2::CENTER_CENTER, &sub, bcb(), 3.0 * vh, 0.5 * vh, Color32::from_rgb(0xD6, 0xD5, 0xD0));
            }
            if tf >= 4.3 {
                let w = 34.0 * vh * ((tf - 4.3) / 2.2).clamp(0.0, 1.0);
                p.rect_filled(l.r(960.0 + dx - w / 2.0, 82.5 * vh + dy, w, 0.5 * vh), 0.0, B);
            }
        }
        // ruido: bloques y líneas
        let nb = (i2 * i2 * 14.0 * rnd()) as usize;
        for _ in 0..nb {
            let c = if rnd() < 0.5 { B } else if rnd() < 0.5 { RED } else { G3 };
            p.rect_filled(l.r(60.0 + rnd() * 1800.0, rnd() * 1080.0, 10.0 + rnd() * (60.0 + i2 * 260.0), 2.0 + rnd() * (4.0 + i2 * 22.0)), 0.0, c);
        }
        if rnd() < i2 * 0.25 {
            p.rect_filled(Rect::from_min_size(pos2(screen.left(), screen.top() + rnd() * screen.height()), vec2(screen.width(), 1.0 + rnd() * 3.0)), 0.0, Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, 230));
        }
        // barrido fino
        let a = ((0.15 + i2 * 0.85) * 15.0) as u8;
        let mut y = screen.top();
        while y < screen.bottom() {
            p.rect_filled(Rect::from_min_size(pos2(screen.left(), y), vec2(screen.width(), 1.0)), 0.0, Color32::from_white_alpha(a));
            y += 3.0;
        }
        if rnd() < i2 * 0.08 {
            p.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0xF1, 0xF0, 0xEC, 210));
        }
    }
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Texto que se «desencripta»: lo ya revelado y el resto en símbolos.
fn deco(s: &str, k: f32) -> String {
    let n = (k * s.chars().count() as f32) as usize;
    s.chars().enumerate().map(|(i, c)| if i < n || c == ' ' { c } else { SIM[(rnd() * SIM.len() as f32) as usize % SIM.len()] }).collect()
}

/// Corona entre r0 y r1 con degradado de c0 a c1.
fn ring(p: &Painter, c: Pos2, r0: f32, r1: f32, c0: Color32, c1: Color32) {
    let n = 72u32;
    let mut m = egui::Mesh::default();
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        m.colored_vertex(c + d * r0, c0);
        m.colored_vertex(c + d * r1, c1);
    }
    for i in 0..n {
        let b = i * 2;
        m.add_triangle(b, b + 1, b + 2);
        m.add_triangle(b + 1, b + 2, b + 3);
    }
    p.add(Shape::mesh(m));
}

/// El pantallazo azul (en unidades del lienzo: vh = 10,8, vw = 19,2).
fn draw_bs(p: &Painter, l: &Lienzo, t: &[String], pct: &str, dx: f32, c: Color32) {
    let (vh, vw) = (10.8, 19.2);
    let x = 11.0 * vw + dx;
    let mut y = 14.0 * vh;
    p.text(l.p(x, y), Align2::LEFT_TOP, &t[0], l.font(inter(), 15.0 * vh), c);
    y += 15.0 * vh + 5.0 * vh;
    let wrap = |s: &str, px: f32, w: f32| egui::text::LayoutJob::simple(s.to_string(), l.font(inter(), px), c, l.s(w));
    let g = p.layout_job(wrap(&t[1], 3.4 * vh, 62.0 * vw));
    let gh = g.size().y / l.scale;
    p.galley(l.p(x, y), g, c);
    y += gh + 4.0 * vh;
    p.text(l.p(x, y), Align2::LEFT_TOP, format!("{pct}{}", t[2]), l.font(inter(), 3.4 * vh), c);
    y += 3.4 * vh * 1.35 + 6.0 * vh;
    // QR (inventado, con sus tres marcas)
    let q = 12.0 * vh;
    p.rect_filled(l.r(x, y, q, q), 0.0, Color32::WHITE);
    let cell = (q - 2.0 * vh) / 25.0;
    let mut s: u32 = 7;
    let mut r = || {
        s = (s * 9301 + 49297) % 233280;
        s as f32 / 233280.0
    };
    let ox = x + vh;
    let oy = y + vh;
    for i in 0..25 {
        for j in 0..25 {
            let finder = |a: i32, b: i32| (a..a + 7).contains(&i) && (b..b + 7).contains(&j);
            let on = if finder(0, 0) || finder(18, 0) || finder(0, 18) {
                let (fa, fb) = if i < 7 && j < 7 { (0, 0) } else if i >= 18 { (18, 0) } else { (0, 18) };
                let (di, dj) = (i - fa, j - fb);
                !((di == 1 || di == 5) && (1..=5).contains(&dj) || (dj == 1 || dj == 5) && (1..=5).contains(&di))
            } else {
                r() < 0.5
            };
            if on {
                p.rect_filled(l.r(ox + i as f32 * cell, oy + j as f32 * cell, cell + 0.3, cell + 0.3), 0.0, BLUE);
            }
        }
    }
    let sx = x + q + 2.4 * vh;
    let body = format!("{}\n\n{}\n{}", t[3], t[4], t[5]);
    let g = p.layout_job(wrap(&body, 1.75 * vh, 52.0 * vw));
    p.galley(l.p(sx, y), g, c);
}

/// Muestra (PUENTE_P5_INTRO=<segundos>): espera ese tiempo desde el arranque antes de empezar.
pub fn sample_ready() -> bool {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let s = *START.get_or_init(Instant::now);
    let d = std::env::var("PUENTE_P5_INTRO").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    s.elapsed().as_secs_f32() >= d
}

