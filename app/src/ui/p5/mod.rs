//! Rediseño Bridge;Gate (estilo P5R monocromo): piezas comunes dibujadas con `Painter`.
//! Fuente de verdad: `diseno/spec-egui.md` y los prototipos de `diseno/menu/p5/*.html`.
//! Todas las medidas van en px del lienzo de diseño (1920×1080); `Lienzo` las pasa a la pantalla.

pub mod accesos;
pub mod amigos;
pub mod ajustes;
pub mod avisos;
pub mod dialogos;
pub mod anadir;
pub mod biblioteca;
pub mod bit;
pub mod intro;
pub mod cuentas;
pub mod compartir;
pub mod conectar;
pub mod demo;
pub mod form;
pub mod juego;
pub mod medalla;
pub mod medallas;
pub mod pc;
pub mod previa;
pub mod perfil;
pub mod persona;
pub mod trans;
pub mod plataformas;
pub mod primera;
pub mod ranking;
pub mod tema;
pub mod sala;
pub mod salon;
pub mod modo;
pub mod horario;
pub mod controles;
pub mod mando;
pub mod recorte;
pub mod marco;
pub mod favorito;
pub mod sesion;
pub mod sesiones;
pub mod tareas;
pub mod tickets;
pub mod novedades;
pub mod geom;
pub mod inicio;
pub mod sfx;

use eframe::egui;
use egui::epaint::{PathShape, TextShape};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use std::sync::Arc;
use std::time::Instant;

/// ¿Interfaz en inglés? (la misma que el resto del programa)
pub fn en() -> bool {
    super::en()
}

/// Pasos de la rueda del ratón de este fotograma (+1 = abajo), acumulando el desplazamiento suave.
pub fn scroll_steps(ctx: &egui::Context, key: &str) -> i32 {
    let dy: f32 = ctx.input(|i| {
        i.events
            .iter()
            .map(|e| match e {
                egui::Event::MouseWheel { unit, delta, .. } => match unit {
                    egui::MouseWheelUnit::Point => delta.y,
                    egui::MouseWheelUnit::Line => delta.y * 40.0,
                    egui::MouseWheelUnit::Page => delta.y * 400.0,
                },
                _ => 0.0,
            })
            .sum()
    });
    let id = egui::Id::new(("p5_scroll", key));
    let mut acc: f32 = ctx.data(|d| d.get_temp(id).unwrap_or(0.0));
    acc += dy;
    let mut steps = 0;
    while acc <= -40.0 {
        steps += 1;
        acc += 40.0;
    }
    while acc >= 40.0 {
        steps -= 1;
        acc -= 40.0;
    }
    if dy == 0.0 {
        acc *= 0.9;
    }
    ctx.data_mut(|d| d.insert_temp(id, acc));
    if dy != 0.0 {
        tracing::debug!("p5: rueda {dy} → {steps} pasos");
    }
    steps
}

/// Barrido entre pantallas (k_inicio `#zz`): disco de cuñas blanco/negro que crece girando, tapa
/// la pantalla y se recoge. `back` = al volver (gira al revés).
pub fn sweep(p: &Painter, screen: Rect, a: &Anim, back: bool) {
    let t = a.lin();
    if t >= 1.0 {
        return;
    }
    let ez = |u: f32| {
        // cubic-bezier(.65,0,.35,1) ≈ ease-in-out
        if u < 0.5 { 4.0 * u * u * u } else { 1.0 - (-2.0 * u + 2.0).powi(3) / 2.0 }
    };
    let (sc, rot) = if t < 0.4 {
        let u = ez(t / 0.4);
        (1.5 * u, 120.0 * u)
    } else if t < 0.6 {
        (1.5, 120.0 + 30.0 * (t - 0.4) / 0.2)
    } else {
        let u = ez((t - 0.6) / 0.4);
        (1.5 * (1.0 - u), 150.0 + 150.0 * u)
    };
    let rot = if back { -rot } else { rot };
    let c = screen.center();
    let r = screen.size().length() * 0.5 * sc;
    if r < 1.0 {
        return;
    }
    for k in 0..24 {
        let a0 = (rot + k as f32 * 15.0).to_radians();
        let a1 = (rot + (k + 1) as f32 * 15.0).to_radians();
        let col = if k % 2 == 0 { B } else { N };
        let mut pts = vec![c];
        for s in 0..=3 {
            let a = a0 + (a1 - a0) * s as f32 / 3.0;
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
        p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    }
}

// ------------------------------------------------------------------ tokens (§2.1)
pub const N: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0C);
pub const NEGRO: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
pub const G3: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x40);
pub const G4: Color32 = Color32::from_rgb(0x77, 0x77, 0x7F);
/// G4 sobre papel (fondo claro), donde sí se lee: no pasa a G5 (ver `legible`).
pub const G4_PAPEL: Color32 = Color32::from_rgb(0x76, 0x76, 0x7E);
pub const G5: Color32 = Color32::from_rgb(0xB4, 0xB4, 0xBA);
pub const B: Color32 = Color32::from_rgb(0xF1, 0xF0, 0xEC);
pub const FILA: Color32 = Color32::from_rgb(0x15, 0x15, 0x17);
pub const LINEA: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x20);
pub const VELO: Color32 = Color32::from_rgba_premultiplied(0x02, 0x02, 0x02, 0x22);

// ------------------------------------------------------------------ fuentes (§2.2)
pub fn bc() -> FontFamily {
    FontFamily::Name("bc".into())
}
pub fn bcb() -> FontFamily {
    FontFamily::Name("bcb".into())
}
pub fn mono() -> FontFamily {
    FontFamily::Name("mono".into())
}
pub fn inter() -> FontFamily {
    FontFamily::Name("inter".into())
}
pub fn cormorant() -> FontFamily {
    FontFamily::Name("cormorant".into())
}

/// Añade las fuentes del diseño (todas OFL) a las de egui, con las de siempre de respaldo
/// para símbolos que no traigan.
pub fn add_fonts(fonts: &mut egui::FontDefinitions) {
    // símbolos que BC y Mono no traen (▶ ◆ ▌ ✕ flechas): subconjunto de DejaVu Sans Bold
    // (licencia libre Bitstream Vera/DejaVu), el primero de los respaldos
    fonts.font_data.insert("p5-simbolos".into(), Arc::new(egui::FontData::from_static(include_bytes!("../../../assets/p5/simbolos.ttf"))));
    let list: [(&str, &'static [u8]); 5] = [
        ("bc", include_bytes!("../../../assets/p5/BarlowCondensed-ExtraBoldItalic.ttf")),
        ("bcb", include_bytes!("../../../assets/p5/BarlowCondensed-BoldItalic.ttf")),
        ("mono", include_bytes!("../../../assets/p5/ShareTechMono-Regular.ttf")),
        ("inter", include_bytes!("../../../assets/p5/Inter.ttf")),
        ("cormorant", include_bytes!("../../../assets/p5/CormorantGaramond.ttf")),
    ];
    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, data) in list {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
        let mut fam = vec![name.to_string(), "p5-simbolos".to_string()];
        fam.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), fam);
    }
}

// ------------------------------------------------------------------ movimiento (§2.3)
/// Curva única: cubic-bezier(.25,.8,.25,1), resuelta con Newton.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let (x1, y1, x2, y2) = (0.25f32, 0.8f32, 0.25f32, 1.0f32);
    let bez = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * (1.0 - s) * s * a + 3.0 * (1.0 - s) * s * s * b + s * s * s;
    let dbez = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * (1.0 - s) * a + 6.0 * (1.0 - s) * s * (b - a) + 3.0 * s * s * (1.0 - b);
    let mut s = t;
    for _ in 0..8 {
        let d = dbez(s, x1, x2);
        if d.abs() < 1e-5 {
            break;
        }
        s = (s - (bez(s, x1, x2) - t) / d).clamp(0.0, 1.0);
    }
    bez(s, y1, y2)
}

/// «Reducir movimiento» (§0.9): sin barridos, sacudidas ni glitches.
pub static REDUCE_MOTION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn reduce_motion() -> bool {
    REDUCE_MOTION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Una animación: empieza en `start` y dura `dur` segundos (con retraso opcional).
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    pub start: Instant,
    pub delay: f32,
    pub dur: f32,
}

impl Anim {
    /// (si se crea mientras una transición destapa la pantalla, empieza cuando acaba)
    pub fn new(dur: f32) -> Self {
        Self { start: Instant::now() + trans::reveal_left(), delay: 0.0, dur }
    }
    pub fn delayed(dur: f32, delay: f32) -> Self {
        Self { start: Instant::now() + trans::reveal_left(), delay, dur }
    }
    /// Progreso lineal 0..1.
    pub fn lin(&self) -> f32 {
        let dur = if reduce_motion() { 0.12f32.min(self.dur) } else { self.dur };
        if dur <= 0.0 {
            return 1.0;
        }
        ((self.start.elapsed().as_secs_f32() - self.delay) / dur).clamp(0.0, 1.0)
    }
    /// Progreso con la curva del diseño.
    pub fn t(&self) -> f32 {
        ease(self.lin())
    }
    pub fn done(&self) -> bool {
        self.lin() >= 1.0
    }
    /// Pide repintar si sigue en marcha (§0.8: sin animaciones, sin repintado).
    pub fn tick(&self, ctx: &egui::Context) -> f32 {
        if !self.done() {
            ctx.request_repaint();
        }
        self.t()
    }
}

/// Sacudida de ±6 px en 260 ms (errores, rango arriba, golpe).
pub fn shake(a: &Anim) -> f32 {
    if reduce_motion() || a.done() {
        return 0.0;
    }
    let l = a.lin();
    (l * 40.0).sin() * 6.0 * (1.0 - l)
}

// ------------------------------------------------------------------ lienzo (§1)
/// El lienzo de 1920×1080 px escalado y centrado en la ventana.
#[derive(Clone, Copy)]
pub struct Lienzo {
    pub origin: Pos2,
    pub scale: f32,
}

impl Lienzo {
    pub fn fit(screen: Rect) -> Self {
        // ventana propia (§13): el marco (1800×980 en (60, 50)) ocupa toda la ventana
        if let Some((win, _)) = chrome() {
            if (win.min - screen.min).length() < 0.5 && (win.size() - screen.size()).length() < 0.5 {
                let scale = (screen.width() / 1800.0).min(screen.height() / 980.0);
                return Self { origin: screen.center() - vec2(960.0, 540.0) * scale, scale };
            }
        }
        let scale = (screen.width() / 1920.0).min(screen.height() / 1080.0);
        let size = vec2(1920.0, 1080.0) * scale;
        Self { origin: screen.center() - size / 2.0, scale }
    }
    /// Punto del lienzo → pantalla.
    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }
    pub fn v(&self, x: f32, y: f32) -> Vec2 {
        vec2(x, y) * self.scale
    }
    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), self.v(w, h))
    }
    pub fn s(&self, px: f32) -> f32 {
        px * self.scale
    }
    /// Pantalla → lienzo.
    pub fn inv(&self, p: Pos2) -> Pos2 {
        pos2((p.x - self.origin.x) / self.scale, (p.y - self.origin.y) / self.scale)
    }
    pub fn font(&self, fam: FontFamily, px: f32) -> FontId {
        // (en ventana el diseño se dibuja al ~65 %: hay un mínimo real de letra, zz24: 10 en los rótulos
        // en mono, 12 en las frases y 8,5 en lo demás)
        // (tamaños redondeados: con cualquier tamaño de ventana salían tamaños nuevos sin fin y egui
        // rasterizaba todas las letras otra vez: tirones de segundos al cambiar de tamaño)
        let min = match &fam {
            FontFamily::Name(n) if px >= 11.0 && &**n == "mono" => 10.0,
            FontFamily::Name(n) if px >= 14.0 && &**n == "inter" => 12.0,
            _ if px >= 8.0 => 8.5,
            _ => 1.0,
        };
        let s = (px * self.scale).max(min);
        FontId::new(if s < 24.0 { (s * 2.0).round() / 2.0 } else { s.round() }, fam)
    }
    pub fn stroke(&self, px: f32, c: Color32) -> Stroke {
        Stroke::new((px * self.scale).max(1.0), c)
    }
}

// ------------------------------------------------------------------ texto
/// Texto con espaciado entre letras (Mono «// PREVIEW», subtítulos…).
/// Imágenes del rediseño: con mipmaps, para que al dibujarlas más pequeñas (la ventana no ocupa
/// toda la pantalla) no salgan pixeladas.
pub const TEX: egui::TextureOptions = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };

/// El gris de los rótulos que hay que leer: G4 sobre negro no llega al contraste mínimo (4,1:1) y se
/// queda para los adornos («// VISTA PREVIA», números) y las letras grandes (zz24).
fn legible(text: &str, fam: &FontFamily, px: f32, color: Color32) -> Color32 {
    let mono = matches!(fam, FontFamily::Name(n) if &**n == "mono");
    if color == G4 && mono && px <= 16.0 && !text.starts_with("//") && text.chars().any(char::is_alphabetic) { G5 } else { color }
}

/// Frase de ayuda (zz24): Inter 20, interlineado 1,4 y nunca por debajo de 12 px de verdad.
pub fn ayuda(p: &Painter, l: &Lienzo, text: &str, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let font_id = l.font(inter(), 20.0);
    let line = font_id.size * 1.4;
    // (en la Vita y en Android, las teclas del PC se cambian por sus botones)
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let adaptado = crate::textos::adaptar(text);
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let text = &*adaptado;
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id, color, line_height: Some(line), ..Default::default() });
    job.wrap.max_width = l.s(max_w.max(40.0));
    p.layout_job(job)
}

pub fn galley(p: &Painter, l: &Lienzo, text: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32) -> Arc<egui::Galley> {
    // (en la Vita y en Android, las teclas del PC se cambian por sus botones)
    // (una letra suelta solo es una tecla en las cajitas Mono de las pestañas: en un título recortado,
    // letra a letra, la «E» de AJUSTES no es la tecla E)
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let adaptado;
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let text = if text.chars().count() <= 1 && fam != mono() {
        text
    } else {
        adaptado = crate::textos::adaptar(text);
        &*adaptado
    };
    let color = legible(text, &fam, px, color);
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: l.font(fam, px), color, extra_letter_spacing: l.s(spacing), ..Default::default() });
    p.layout_job(job)
}

/// Como `galley`, pero partido en líneas de como mucho `max_w` (unidades del lienzo) y `rows` líneas;
/// lo que no quepa termina en «…» (para textos que llegan de fuera: avisos, mensajes del servidor).
#[allow(clippy::too_many_arguments)]
pub fn galley_wrap(p: &Painter, l: &Lienzo, text: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32, max_w: f32, rows: usize) -> Arc<egui::Galley> {
    // (en la Vita y en Android, las teclas del PC se cambian por sus botones)
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let adaptado = crate::textos::adaptar(text);
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let text = &*adaptado;
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: l.font(fam, px), color, extra_letter_spacing: l.s(spacing), ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: l.s(max_w.max(40.0)), max_rows: rows.max(1), break_anywhere: false, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Una línea que cabe en `max_w` (unidades del lienzo). En ventanas pequeñas la letra no baja de su
/// mínimo y el texto ocupa más: primero se junta y, si ni así, termina en «…».
#[allow(clippy::too_many_arguments)]
pub fn galley_fit(p: &Painter, l: &Lienzo, text: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let g = galley(p, l, text, fam.clone(), px, spacing, color);
    let (over, n) = (g.size().x / l.scale - max_w, text.chars().count().max(1) as f32);
    if over <= 0.0 {
        return g;
    }
    if over < spacing * n {
        return galley(p, l, text, fam, px, (spacing - over / n - 0.05).max(0.0), color);
    }
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let adaptado = crate::textos::adaptar(text);
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    let text = &*adaptado;
    let mut job = LayoutJob::default();
    job.append(text, 0.0, TextFormat { font_id: l.font(fam, px), color, ..Default::default() });
    job.wrap = egui::text::TextWrapping { max_width: l.s(max_w.max(10.0)), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// Como `text`, sin pasar de `max_w` (unidades del lienzo).
#[allow(clippy::too_many_arguments)]
pub fn text_fit(p: &Painter, l: &Lienzo, x: f32, y: f32, anchor: egui::Align2, text: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32, max_w: f32) -> Rect {
    let g = galley_fit(p, l, text, fam, px, spacing, color, max_w);
    let r = anchor.anchor_size(l.p(x, y), g.size());
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_texto(text, r);
    p.galley(r.min, g, color);
    r
}

/// Escribe un texto con la esquina `anchor` en (x, y) del lienzo. Devuelve su caja en pantalla.
#[allow(clippy::too_many_arguments)]
/// Título grueso y apretado (como «font:900» del prototipo): Inter pintada varias veces desplazada.
#[allow(clippy::too_many_arguments)]
pub fn heavy(p: &Painter, l: &Lienzo, x: f32, y: f32, anchor: egui::Align2, s: &str, px: f32, color: Color32) -> Rect {
    let g = galley(p, l, s, inter(), px, -px * 0.07, color);
    let r = anchor.anchor_size(l.p(x, y), g.size());
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_texto(s, r);
    let n = (px / 10.0).round().max(2.0) as i32;
    for k in 0..=n {
        p.galley(r.min + l.v(0.45 * k as f32, 0.0), g.clone(), color);
    }
    r.expand2(l.v(0.45 * n as f32, 0.0) * 0.5).translate(l.v(0.225 * n as f32, 0.0))
}

pub fn text(p: &Painter, l: &Lienzo, x: f32, y: f32, anchor: egui::Align2, text: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32) -> Rect {
    let g = galley(p, l, text, fam, px, spacing, color);
    let r = anchor.anchor_size(l.p(x, y), g.size());
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_texto(text, r);
    // (solo lo que se ve a medias en horizontal: lo que queda fuera del todo no se ve, y lo cortado por
    // arriba o abajo suele ser una lista con desplazamiento)
    let clip = p.clip_rect();
    if TEXT_CHECK.load(std::sync::atomic::Ordering::Relaxed) && color.a() > 20 && !text.trim().is_empty() && clip.intersects(r) && (r.min.x < clip.min.x - 2.0 || r.max.x > clip.max.x + 2.0) {
        let mut v = TEXT_OUT.lock().unwrap();
        let s = format!("«{}» en ({:.0}, {:.0})", text.chars().take(60).collect::<String>(), x, y);
        if v.len() < 200 && !v.contains(&s) {
            v.push(s);
        }
    }
    p.galley(r.min, g, color);
    r
}

/// Prueba total: anotar los textos que se salen de su zona de pintado (se cortan).
static TEXT_CHECK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TEXT_OUT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn set_text_check(on: bool) {
    TEXT_CHECK.store(on, std::sync::atomic::Ordering::Relaxed);
}
pub fn text_check_list() -> Vec<String> {
    TEXT_OUT.lock().unwrap().clone()
}
pub fn text_check_clear() {
    TEXT_OUT.lock().unwrap().clear();
}

/// Texto girado `deg` grados alrededor de su centro.
pub fn text_rot(p: &Painter, center: Pos2, g: Arc<egui::Galley>, deg: f32, color: Color32) {
    let size = g.size();
    let a = deg.to_radians();
    // TextShape gira alrededor de `pos` (esquina): se compensa para girar sobre el centro
    let half = size / 2.0;
    let rot = vec2(half.x * a.cos() - half.y * a.sin(), half.x * a.sin() + half.y * a.cos());
    p.add(TextShape::new(center - rot, g, color).with_angle(a));
}

/// Como [`text_rot`], pero escalando `k` veces el texto ya maquetado (malla con la misma textura).
/// Para animar el tamaño: pedir a egui un tamaño de letra nuevo en cada fotograma llena el atlas de
/// glifos, y al pasar del 80 % egui lo vacía y lo vuelve a subir entero (el «destello» del menú).
pub fn text_rot_scaled(p: &Painter, center: Pos2, g: Arc<egui::Galley>, deg: f32, color: Color32, k: f32) {
    if (k - 1.0).abs() < 0.001 {
        return text_rot(p, center, g, deg, color);
    }
    let [tw, th] = p.ctx().fonts(|f| f.font_image_size());
    let norm = vec2(1.0 / tw as f32, 1.0 / th as f32);
    let rot = egui::emath::Rot2::from_angle(deg.to_radians());
    let half = g.size() / 2.0;
    let mut mesh = egui::Mesh::default();
    for row in &g.rows {
        let m = &row.visuals.mesh;
        let base = mesh.vertices.len() as u32;
        mesh.indices.extend(m.indices.iter().map(|i| i + base));
        mesh.vertices.extend(m.vertices.iter().map(|v| egui::epaint::Vertex {
            pos: center + rot * ((row.pos.to_vec2() + v.pos.to_vec2() - half) * k),
            uv: (v.uv.to_vec2() * norm).to_pos2(),
            color: if v.color == Color32::PLACEHOLDER { color } else { v.color },
        }));
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Como [`text`] con el tamaño `px * k` animado, sin pedir tamaños de letra nuevos: maqueta a `px`
/// y escala la malla (ver [`text_rot_scaled`]). Devuelve el rectángulo ocupado.
#[allow(clippy::too_many_arguments)]
pub fn text_k(p: &Painter, l: &Lienzo, x: f32, y: f32, align: egui::Align2, s: &str, fam: FontFamily, px: f32, spacing: f32, color: Color32, k: f32) -> Rect {
    let g = galley(p, l, s, fam, px, spacing, color);
    let size = g.size() * k;
    let r = align.anchor_size(l.p(x, y), size);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_texto(s, r);
    text_rot_scaled(p, r.center(), g, 0.0, color, k);
    r
}

/// Esc recién pulsado, sin las repeticiones de mantenerlo (mantenerlo abría y cerraba diálogos).
pub fn esc_once(i: &egui::InputState) -> bool {
    i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, repeat: false, .. }))
}

/// Tamaño de letra animado redondeado a pasos de 2 px del lienzo (pocos tamaños distintos en el atlas).
pub fn snap_px(px: f32) -> f32 {
    (px * 0.5).round().max(0.5) * 2.0
}

/// Número con punto de miles («22.942»), sin depender del idioma del sistema.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Contador que sube de 0 a `value` con la curva del diseño (600-1200 ms).
pub fn counter(a: &Anim, value: u64) -> String {
    thousands((value as f64 * a.t() as f64).round() as u64)
}

/// Texto que se desencripta: símbolos al azar que se fijan letra a letra.
pub fn decrypt(a: &Anim, text: &str, seed: u64) -> String {
    const SYM: &[u8] = b"#$%&@<>/\\=+*";
    let n = text.chars().count().max(1);
    let t = a.lin();
    let frame = (a.start.elapsed().as_millis() / 50) as u64;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            if c == ' ' || t >= (i + 1) as f32 / n as f32 {
                c
            } else {
                let h = hash(seed ^ (i as u64) << 20 ^ frame);
                SYM[(h % SYM.len() as u64) as usize] as char
            }
        })
        .collect()
}

/// Hash pequeño y fijo (FNV-1a) para el «azar» con semilla.
pub fn hash(x: u64) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for b in x.to_le_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

// ------------------------------------------------------------------ piezas (§3)
/// Fondo exterior con rejilla de 48 px y el marco redondeado de la app (1800×980 en (60, 50)).
pub fn frame(p: &Painter, l: &Lienzo, screen: Rect) {
    if let Some((win, maxd)) = chrome().filter(|c| c.0 == screen) {
        // ventana propia: solo el marco, sin rejilla ni margen
        let base = Lienzo::fit(win);
        let r = app_rect(&base).translate(l.origin - base.origin);
        if maxd {
            p.rect_filled(r, 0.0, N);
        } else {
            p.rect_filled(r, l.s(34.0), N);
            win_border(p, l, r);
        }
        *FRAME_PASS.lock().unwrap() = Some(base);
        return;
    }
    p.rect_filled(screen, 0.0, NEGRO);
    let grid = Color32::from_rgba_unmultiplied(255, 255, 255, 8);
    let step = l.s(48.0);
    if step > 4.0 {
        let mut x = l.origin.x.rem_euclid(step) + screen.left();
        while x < screen.right() {
            p.line_segment([pos2(x, screen.top()), pos2(x, screen.bottom())], Stroke::new(1.0, grid));
            x += step;
        }
        let mut y = l.origin.y.rem_euclid(step) + screen.top();
        while y < screen.bottom() {
            p.line_segment([pos2(screen.left(), y), pos2(screen.right(), y)], Stroke::new(1.0, grid));
            y += step;
        }
    }
    p.rect(app_rect(l), l.s(34.0), N, l.stroke(4.0, B), egui::StrokeKind::Middle);
    *FRAME_PASS.lock().unwrap() = Some(*l);
}

/// Degradado de 40 px arriba y/o abajo de una zona con desplazamiento (lo cortado se funde con el fondo).
pub fn fade_edges(p: &Painter, l: &Lienzo, r: Rect, top: bool, bottom: bool) {
    let band = |y0: f32, solid_up: bool| {
        let rr = Rect::from_min_max(pos2(r.left(), y0), pos2(r.right(), y0 + l.s(40.0)));
        let (a, b) = if solid_up { (N, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, N) };
        let mut m = egui::Mesh::default();
        m.colored_vertex(rr.left_top(), a);
        m.colored_vertex(rr.right_top(), a);
        m.colored_vertex(rr.right_bottom(), b);
        m.colored_vertex(rr.left_bottom(), b);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(Shape::mesh(m));
    };
    if top {
        band(r.top(), true);
    }
    if bottom {
        band(r.bottom() - l.s(40.0), false);
    }
}

/// Lienzo del último `frame` pintado en esta pasada (para volver a pintar el borde encima).
static FRAME_PASS: std::sync::Mutex<Option<Lienzo>> = std::sync::Mutex::new(None);

/// Al final de la pasada: tapa lo que se haya salido por las esquinas redondeadas y vuelve a
/// pintar el borde del marco encima de todo el contenido.
pub fn frame_over(ctx: &egui::Context) {
    let pass = FRAME_PASS.lock().unwrap().take();
    // la barra de Windows solo cuando una pantalla no pinta el marco propio durante varios
    // fotogramas seguidos: al redimensionar hay pasadas sueltas sin marco, y encenderla y apagarla
    // hacía que la barra blanca de Windows asomara un instante arriba
    static MISSES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let framed = FRAMED.load(std::sync::atomic::Ordering::Relaxed);
    if pass.is_some() {
        MISSES.store(0, std::sync::atomic::Ordering::Relaxed);
        if !framed {
            FRAMED.store(true, std::sync::atomic::Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
        }
    } else if framed {
        let n = MISSES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n >= 12 {
            FRAMED.store(false, std::sync::atomic::Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
        } else {
            ctx.request_repaint();
        }
    }
    let Some(l) = pass else { return };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("p5_marco_encima")));
    let r = app_rect(&l);
    let rad = l.s(34.0);
    if let Some((win, maxd)) = chrome() {
        if !maxd {
            win_border(&p, &l, r);
        }
        window_controls(ctx, &l, win, maxd);
        return;
    }
    let n = 12;
    for (corner, center, a0) in [
        (r.left_top(), r.left_top() + vec2(rad, rad), std::f32::consts::PI),
        (r.right_top(), r.right_top() + vec2(-rad, rad), 1.5 * std::f32::consts::PI),
        (r.right_bottom(), r.right_bottom() + vec2(-rad, -rad), 0.0),
        (r.left_bottom(), r.left_bottom() + vec2(rad, -rad), 0.5 * std::f32::consts::PI),
    ] {
        let mut m = egui::Mesh::default();
        m.colored_vertex(corner, NEGRO);
        for i in 0..=n {
            let a = a0 + i as f32 / n as f32 * std::f32::consts::FRAC_PI_2;
            m.colored_vertex(center + vec2(a.cos(), a.sin()) * rad, NEGRO);
        }
        for i in 0..n as u32 {
            m.add_triangle(0, 1 + i, 2 + i);
        }
        p.add(Shape::mesh(m));
    }
    p.rect_stroke(r, rad, l.stroke(4.0, B), egui::StrokeKind::Middle);
}

/// Borde blanco de la ventana propia: entero por dentro y un poco metido, para que el recorte
/// redondeado de Windows (que no suaviza) caiga sobre el negro y no parta el blanco en escalera.
fn win_border(p: &Painter, l: &Lienzo, r: Rect) {
    let inset = 1.5 / p.pixels_per_point();
    p.rect_stroke(r.shrink(inset), (l.s(34.0) - inset).max(0.0), l.stroke(4.0, B), egui::StrokeKind::Inside);
}

/// Caja de la app (dentro del marco). Con la ventana propia, la ventana entera.
pub fn app_rect(l: &Lienzo) -> Rect {
    if let Some((win, maxd)) = chrome() {
        let w = Lienzo::fit(win);
        if (w.origin - l.origin).length() < 0.5 && (w.scale - l.scale).abs() < 1e-4 {
            return if maxd { win } else { win.shrink(l.s(2.0)) };
        }
    }
    l.r(60.0, 50.0, 1800.0, 980.0)
}

// ------------------------------------------------------------------ ventana propia (spec-egui §13)
/// (ventana, ¿maximizada?) mientras se pinta la ventana principal con el marco propio.
static CHROME: std::sync::Mutex<Option<(Rect, bool)>> = std::sync::Mutex::new(None);
/// ¿La pasada anterior pintó el marco? (si no, la ventana vuelve a tener la barra de Windows)
static FRAMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Widgets que ya pintan su propio estado con el ratón encima (esta pasada).
static HOVER_OWN: std::sync::Mutex<Vec<egui::Id>> = std::sync::Mutex::new(Vec::new());

/// Marca un widget que ya se resalta solo (no lleva las esquinas genéricas).
pub fn hover_own(resp: &egui::Response) {
    if resp.hovered() {
        HOVER_OWN.lock().unwrap().push(resp.id);
    }
}

/// Con una partida abierta, la caja de estado del HUD es la placa «◀ VOLVER A LA PARTIDA».
static HUD_PLACA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Se ha pulsado la placa del HUD (lo recoge la app).
static HUD_PLACA_CLICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// La caja de estado del HUD empieza como pronto en esta x del lienzo (0 = justo tras el logo); solo para la próxima llamada a `hud`.
static HUD_MIN_X: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_hud_status_from(x: f32) {
    HUD_MIN_X.store(x.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub fn set_hud_placa(on: bool) {
    HUD_PLACA.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Se ha pulsado el logo + «bridge;gate» del HUD: volver al menú (lo recoge la app).
static HUD_HOME_CLICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// «AVISOS · N» de la barra de arriba pulsado (en cualquier pantalla: lo abre la App).
static HUD_NOTICES_CLICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn hud_notices_clicked() -> bool {
    HUD_NOTICES_CLICK.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn hud_home_clicked() -> bool {
    HUD_HOME_CLICK.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn hud_placa_clicked() -> bool {
    HUD_PLACA_CLICK.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Zona del HUD para arrastrar la ventana (la deja `hud` en esta pasada).
static HUD_DRAG: std::sync::Mutex<Option<Rect>> = std::sync::Mutex::new(None);

pub fn chrome() -> Option<(Rect, bool)> {
    *CHROME.lock().unwrap()
}

/// Al empezar la pasada de la ventana principal.
/// ¿Resaltado? Con el ratón encima o con el foco (el mando o el tabulador lo mueven por la pantalla).
fn hov(r: &egui::Response) -> bool {
    // (has_focus() no vale con el foco que pone el mando: se mira la memoria directamente)
    r.hovered() || r.ctx.memory(|m| m.focused() == Some(r.id))
}

/// Este botón ya enseña él mismo que tiene el foco (sin el marco blanco del mando).
static NO_FRAME: std::sync::Mutex<Vec<egui::Id>> = std::sync::Mutex::new(Vec::new());
pub fn no_frame(id: egui::Id) {
    let mut v = NO_FRAME.lock().unwrap();
    if !v.contains(&id) {
        v.push(id);
        if v.len() > 64 {
            v.remove(0);
        }
    }
}
/// ¿Este botón dibuja su propio foco? (del fotograma anterior)
pub fn own_frame(id: egui::Id) -> bool {
    NO_FRAME.lock().unwrap().contains(&id)
}

/// Esta pantalla no tiene navegación propia con flechas: el mando mueve el foco de egui por sus
/// botones (llamar en cada fotograma).
static FOCUS_NAV: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn focus_nav() {
    FOCUS_NAV.store(true, std::sync::atomic::Ordering::Relaxed);
}
/// Pantallas con su propia lista (Amigos, Conectar, Biblioteca): el mando mueve la lista con su eje
/// (`vertical` / `horizontal`, o los dos) y salta a los botones con el otro, o al pasar del
/// principio (`first`) o del final (`last`) de la lista. `anchor` = lo elegido (desde ahí se busca).
#[derive(Clone, Copy)]
pub struct OwnList {
    pub vertical: bool,
    pub horizontal: bool,
    pub anchor: egui::Rect,
    pub first: bool,
    pub last: bool,
}
static OWN_AXIS: std::sync::Mutex<Option<OwnList>> = std::sync::Mutex::new(None);
pub fn own_list(l: OwnList) {
    *OWN_AXIS.lock().unwrap() = Some(l);
}
pub fn take_own_list() -> Option<OwnList> {
    OWN_AXIS.lock().unwrap().take()
}

/// ¿La pantalla del fotograma anterior pidió el foco por botones? (y se reinicia)
pub fn take_focus_nav() -> bool {
    FOCUS_NAV.swap(false, std::sync::atomic::Ordering::Relaxed)
}

pub fn chrome_begin(ctx: &egui::Context) {
    let on = FRAMED.load(std::sync::atomic::Ordering::Relaxed) && std::env::var_os("PUENTE_VENTANA_WINDOWS").is_none();
    let maxd = ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false));
    *CHROME.lock().unwrap() = on.then(|| (ctx.content_rect(), maxd));
    *HUD_DRAG.lock().unwrap() = None;
    HOVER_OWN.lock().unwrap().clear();
}

/// Al acabar la pasada (antes de las otras ventanas, que no cambian).
pub fn chrome_end() {
    *CHROME.lock().unwrap() = None;
}

/// Pasada sin marco propio (cliente portátil con el juego en la ventana): barra de Windows.
pub fn chrome_skip(ctx: &egui::Context) {
    *CHROME.lock().unwrap() = None;
    *FRAME_PASS.lock().unwrap() = None;
    if FRAMED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
    }
}

/// De dónde a dónde va el HUD (lienzo): en una ventana más ancha que el diseño, hasta sus bordes, para
/// que los botones de la ventana queden en la esquina.
pub fn hud_edges(l: &Lienzo) -> (f32, f32) {
    let r = app_rect(l);
    ((l.inv(r.min).x.min(60.0) + 30.0).round(), (l.inv(r.max).x.max(1860.0) - 30.0).round())
}

/// Ancho (lienzo) que el HUD deja a la derecha para los botones de la ventana.
pub fn chrome_buttons_w() -> f32 {
    if chrome().is_some() { 3.0 * 40.0 + 14.0 } else { 0.0 }
}

/// Botones (minimizar, maximizar, cerrar), arrastre desde el HUD y bordes para redimensionar.
fn window_controls(ctx: &egui::Context, l: &Lienzo, win: Rect, maxd: bool) {
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("p5_ventana")));
    let area = |id: &str, r: Rect, sense: egui::Sense| -> egui::Response {
        egui::Area::new(egui::Id::new(("p5_ventana", id)))
            .order(egui::Order::Foreground)
            .fixed_pos(r.min)
            .constrain(false)
            .show(ctx, |ui| ui.allocate_rect(Rect::from_min_size(r.min, r.size()), sense))
            .inner
    };
    // botones: tres chips inclinados de 34×26 al final del HUD
    let cy = 70.0 + 22.0;
    let right = hud_edges(l).1;
    let mut x = right - 34.0;
    for (i, kind) in [2usize, 1, 0].iter().enumerate() {
        let _ = i;
        let r = l.r(x, cy - 13.0, 34.0, 26.0);
        let resp = area(&format!("b{kind}"), r, egui::Sense::click());
        let hot = resp.hovered();
        hover_own(&resp);
        let close = *kind == 2;
        let (bg, fg) = match (close, hot) {
            (true, false) | (false, true) => (B, N),
            _ => (N, B),
        };
        let q = skew_quad(r, -10.0).to_vec();
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(3.0, 3.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(q, bg, l.stroke(2.0, if close && hot { N } else { B })));
        let c = r.center();
        let st = l.stroke(2.5, fg);
        match kind {
            0 => {
                p.line_segment([c + l.v(-6.0, 4.0), c + l.v(6.0, 4.0)], st);
            }
            1 => {
                if maxd {
                    p.rect_stroke(Rect::from_center_size(c + l.v(-1.5, 1.5), l.v(9.0, 8.0)), 0.0, st, egui::StrokeKind::Middle);
                    p.line_segment([c + l.v(-1.5, -5.0), c + l.v(5.5, -5.0)], st);
                    p.line_segment([c + l.v(5.5, -5.0), c + l.v(5.5, 1.0)], st);
                } else {
                    p.rect_stroke(Rect::from_center_size(c, l.v(12.0, 10.0)), 0.0, st, egui::StrokeKind::Middle);
                }
            }
            _ => {
                p.line_segment([c + l.v(-5.0, -5.0), c + l.v(5.0, 5.0)], st);
                p.line_segment([c + l.v(5.0, -5.0), c + l.v(-5.0, 5.0)], st);
            }
        }
        if hot {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() && TEXT_CHECK.load(std::sync::atomic::Ordering::Relaxed) {
            // (prueba total: los botones de la ventana no se pulsan de verdad, o la prueba se quedaría sin ventana)
            tracing::info!("prueba total: botón de la ventana {kind} (no se hace nada)");
        } else if resp.clicked() {
            sfx::nav("mover");
            match kind {
                0 => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                1 => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxd)),
                _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        x -= 40.0;
    }
    // arrastrar: toda la franja de arriba (margen + HUD) donde no haya nada que se pueda pulsar.
    // (antes era un área encima de la caja de estado: si la ventana no tenía la proporción del
    // marco, la caja bajaba y arriba quedaba una franja muerta; y la caja era pequeña)
    let _ = HUD_DRAG.lock().unwrap().take();
    let band = Rect::from_min_max(win.min, pos2(l.p(x + 34.0 - 10.0, 0.0).x, l.p(0.0, 50.0 + 64.0 + 8.0).y));
    let (pressed, dbl, at) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.button_double_clicked(egui::PointerButton::Primary), i.pointer.interact_pos()));
    if (pressed || dbl) && at.is_some_and(|p| band.contains(p) && win.shrink(8.0).contains(p)) {
        let top = ctx.interaction_snapshot(|s| s.hovered.iter().next().copied());
        // (el fondo de un Area —p. ej. el aviso de novedades, que ocupa toda la ventana— no cuenta:
        // egui le da el id «capa + move»; si contara, con el aviso abierto la ventana no se podía mover)
        let busy = top.and_then(|id| ctx.read_response(id)).is_some_and(|r| r.id != r.layer_id.id.with("move") && (r.sense.senses_click() || r.sense.senses_drag()));
        static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::info!("ventana: clic en la franja de arriba · encima hay algo pulsable: {busy} (maximizada: {maxd})");
        }
        if !busy {
            if dbl {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxd));
            } else {
                if maxd {
                    // (maximizada no se puede arrastrar: primero vuelve a su tamaño)
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        }
    }
    // redimensionar: franja de 6 px por dentro de los bordes
    if !maxd {
        use egui::viewport::ResizeDirection as D;
        let e = 6.0;
        let c = 14.0;
        let (w0, w1) = (win.min, win.max);
        // (las esquinas de la ventana están redondeadas: la región recorta los clics del pico, así
        // que la zona de cada esquina se mete hacia dentro, sobre el arco)
        let k = l.s(34.0) * 0.4;
        let corner = |p: Pos2, sx: f32, sy: f32| Rect::from_center_size(p + vec2(sx * k, sy * k), vec2(c * 1.6, c * 1.6));
        let zones = [
            ("n", Rect::from_min_max(pos2(w0.x + c, w0.y), pos2(w1.x - c, w0.y + e)), D::North, egui::CursorIcon::ResizeVertical),
            ("s", Rect::from_min_max(pos2(w0.x + c, w1.y - e), pos2(w1.x - c, w1.y)), D::South, egui::CursorIcon::ResizeVertical),
            ("w", Rect::from_min_max(pos2(w0.x, w0.y + c), pos2(w0.x + e, w1.y - c)), D::West, egui::CursorIcon::ResizeHorizontal),
            ("e", Rect::from_min_max(pos2(w1.x - e, w0.y + c), pos2(w1.x, w1.y - c)), D::East, egui::CursorIcon::ResizeHorizontal),
            ("nw", corner(w0, 1.0, 1.0), D::NorthWest, egui::CursorIcon::ResizeNwSe),
            ("se", corner(w1, -1.0, -1.0), D::SouthEast, egui::CursorIcon::ResizeNwSe),
            ("ne", corner(pos2(w1.x, w0.y), -1.0, 1.0), D::NorthEast, egui::CursorIcon::ResizeNeSw),
            ("sw", corner(pos2(w0.x, w1.y), 1.0, -1.0), D::SouthWest, egui::CursorIcon::ResizeNeSw),
        ];
        for (id, r, dir, cur) in zones {
            let resp = area(id, r, egui::Sense::drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(cur);
            }
            // (al pulsar, no al empezar a arrastrar: como con StartDrag, si se espera a que el ratón
            // se mueva, Windows empieza tarde y el borde se queda atrás)
            if resp.hovered() && ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
            }
        }
    }
    // Windows: esquinas redondeadas de verdad (región de la ventana)
    #[cfg(windows)]
    crate::win::ventana::round_corners(if maxd { 0.0 } else { l.s(34.0) * ctx.pixels_per_point() }, win.size() * ctx.pixels_per_point());
}

/// Lo que enseña el HUD de arriba.
pub struct Hud<'a> {
    pub logo: Option<&'a egui::TextureHandle>,
    pub status: &'a str,
    pub notices: usize,
    pub sfx_on: bool,
}

/// Lo que se ha pulsado en el HUD.
#[derive(Default)]
pub struct HudClicks {
    pub sfx: bool,
    pub notices: bool,
}

/// HUD fijo de arriba: logo + «bridge;gate» · estado · fecha · avisos · SFX · reloj.
pub fn hud(ui: &egui::Ui, p: &Painter, l: &Lienzo, h: &Hud) -> HudClicks {
    let mut out = HudClicks::default();
    // (en coordenadas de la app: x = 60 + 30, y = 50 + 20, alto 44)
    let (x0, x1) = hud_edges(l);
    let (y0, hgt) = (70.0, 44.0);
    let cy = y0 + hgt / 2.0;
    let mut x = x0;
    if let Some(t) = h.logo {
        p.image(t.id(), l.r(x, cy - 17.0, 34.0, 34.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        x += 44.0;
    }
    let r = text(p, l, x, cy, egui::Align2::LEFT_CENTER, "bridge;gate", bc(), 26.0, 0.0, B);
    // logo + nombre: clic = volver al menú
    let home = ui.interact(Rect::from_min_max(l.p(x0 - 4.0, cy - 20.0), pos2(r.right() + l.s(6.0), l.p(0.0, cy + 20.0).y)), egui::Id::new("hud_home"), egui::Sense::click());
    hover_own(&home);
    if home.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        p.line_segment([pos2(r.left(), r.bottom() + l.s(2.0)), pos2(r.right(), r.bottom() + l.s(2.0))], l.stroke(2.0, B));
    }
    if home.clicked() {
        HUD_HOME_CLICK.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    x = l.inv(r.right_top()).x + 20.0;
    // de derecha a izquierda: reloj, SFX, avisos, fecha
    let now = chrono_now();
    let x1 = x1 - chrome_buttons_w();
    // fecha y hora (zz3 ?p=8): «04 DIC ◆ 17:33», en BC blanco con contorno oscuro de 2 px:
    // se lee sobre fondo claro, oscuro o mitad y mitad, sin placa
    let outlined = |x: f32, s: &str, px: f32| -> Rect {
        let g = galley(p, l, s, bc(), px, 0.5, B);
        let r = egui::Align2::RIGHT_CENTER.anchor_size(l.p(x, cy), g.size());
        let o = l.s(2.0);
        for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
            p.galley_with_override_text_color(r.min + egui::vec2(dx * o, dy * o), g.clone(), N);
        }
        p.galley(r.min, g, B);
        r
    };
    let mut right = x1;
    let chip_sfx = chip(ui, p, l, right, cy, if h.sfx_on { "SFX ON" } else { "SFX OFF" }, false, "hud_sfx");
    out.sfx = chip_sfx.1;
    right = chip_sfx.0 - 20.0;
    // (siempre a la vista: con sin leer, relleno y con el número; con 0, el apagado de zz13 A)
    {
        let c = if h.notices > 0 {
            chip(ui, p, l, right, cy, &if en() { format!("NOTICES · {} [V]", h.notices) } else { format!("AVISOS · {} [V]", h.notices) }, true, "hud_avs")
        } else {
            chip_quiet(ui, p, l, right, cy, &tx_en("AVISOS", "NOTICES"), "hud_avs")
        };
        out.notices = c.1;
        if c.1 {
            HUD_NOTICES_CLICK.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        right = c.0 - 20.0;
    }
    // hora, rombo y fecha
    let r = outlined(right, &format!("{:02}:{:02}", now.3, now.4), 22.0);
    right = l.inv(r.left_top()).x - 12.0;
    let dc = l.p(right - 5.0, cy);
    let dd = l.s(5.0);
    p.add(Shape::convex_polygon(vec![dc + egui::vec2(0.0, -dd - 2.0), dc + egui::vec2(dd + 2.0, 0.0), dc + egui::vec2(0.0, dd + 2.0), dc + egui::vec2(-dd - 2.0, 0.0)], N, Stroke::NONE));
    p.add(Shape::convex_polygon(vec![dc + egui::vec2(0.0, -dd), dc + egui::vec2(dd, 0.0), dc + egui::vec2(0.0, dd), dc + egui::vec2(-dd, 0.0)], B, Stroke::NONE));
    right -= 22.0;
    let months = if en() { ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"] } else { ["ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC"] };
    let date = format!("{:02} {}", now.2, months[(now.1 as usize).clamp(1, 12) - 1]);
    let r = outlined(right, &date, 17.0);
    right = l.inv(r.left_top()).x - 20.0;
    let x = x.max(f32::from_bits(HUD_MIN_X.swap(0, std::sync::atomic::Ordering::Relaxed)));
    let placa = HUD_PLACA.load(std::sync::atomic::Ordering::Relaxed) && right - x > 60.0;
    if chrome().is_some() {
        // (con la placa, se arrastra solo por el logo: la placa es un botón)
        let w = if placa { x - 10.0 - x0 } else { right - x0 };
        *HUD_DRAG.lock().unwrap() = Some(l.r(x0, cy - 20.0, w.max(10.0), 40.0));
    }
    if placa {
        // placa blanca inclinada «◀ VOLVER A LA PARTIDA» en el sitio de la caja de estado
        let b = l.r(x + 4.0, cy - 17.0, right - x - 8.0, 34.0);
        let resp = ui.interact(b, egui::Id::new("hud_placa"), egui::Sense::click());
        hover_own(&resp);
        let q = skew_quad(b, -10.0).to_vec();
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(q, if hov(&resp) { Color32::WHITE } else { B }, Stroke::NONE));
        let t = ui.ctx().input(|i| i.time) as f32;
        let a = if reduce_motion() { 1.0 } else { 0.75 + 0.25 * (t * std::f32::consts::PI).cos() };
        let ga = text(p, l, x + 22.0, cy, egui::Align2::LEFT_CENTER, "◀", bcb(), 20.0, 0.0, N.gamma_multiply(a));
        let gx = l.inv(ga.right_top()).x + 10.0;
        let gl = text(p, l, gx, cy, egui::Align2::LEFT_CENTER, if en() { "BACK TO THE SESSION" } else { "VOLVER A LA PARTIDA" }, bcb(), 20.0, 0.0, N);
        text(p, l, l.inv(gl.right_top()).x + 16.0, cy + 1.0, egui::Align2::LEFT_CENTER, match (cfg!(target_os = "macos"), en()) { (true, true) => "CMD + SHIFT + O", (true, false) => "CMD + MAYÚS + O", (false, true) => "CTRL + SHIFT + O", _ => "CTRL + MAYÚS + O" }, mono(), 11.0, 2.0, G3);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            HUD_PLACA_CLICK.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    } else if right - x > 60.0 {
        let b = l.r(x, cy - 17.0, right - x, 34.0);
        p.rect_stroke(b, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
        // (la pantalla, antes de «::», siempre en mayúsculas; el resto tal cual)
        let st = match h.status.split_once("::") { Some((a, b)) => format!("{}::{}", a.to_uppercase(), b), None => h.status.to_string() };
        let g = galley(p, l, &st, mono(), 15.0, 1.0, G5);
        let clip = p.with_clip_rect(b.shrink(l.s(4.0)));
        clip.galley(pos2(b.left() + l.s(14.0), b.center().y - g.size().y / 2.0), g, G5);
    }
    out
}

/// Chip con contorno blanco, sombra dura y giro de −2°; su borde derecho en `right`.
/// Devuelve (borde izquierdo en el lienzo, ¿pulsado?).
#[allow(clippy::too_many_arguments)]
pub fn chip(ui: &egui::Ui, p: &Painter, l: &Lienzo, right: f32, cy: f32, label: &str, filled: bool, id: &str) -> (f32, bool) {
    let w = galley(p, l, label, bc(), 20.0, 0.0, B).size().x / l.scale + 24.0;
    let r = l.r(right - w, cy - 16.0, w, 32.0);
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_texto(label, r);
    let resp = ui.interact(r, ui.id().with(id), egui::Sense::click());
    hover_own(&resp);
    let (fg, bg) = if filled != hov(&resp) { (N, B) } else { (B, N) };
    let g = galley(p, l, label, bc(), 20.0, 0.0, fg);
    let sh = l.v(3.0, 3.0);
    p.rect_filled(r.translate(sh), 0.0, G3);
    p.rect(r, 0.0, bg, l.stroke(2.0, B), egui::StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, fg);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (right - w, resp.clicked())
}

/// Chip apagado (AVISOS sin nada por leer, zz13 A): «TEXTO [V]» en G5/G4, borde G4 de 2 px,
/// fondo N y sombra G3; con el ratón encima se invierte como los demás.
pub fn chip_quiet(ui: &egui::Ui, p: &Painter, l: &Lienzo, right: f32, cy: f32, label: &str, id: &str) -> (f32, bool) {
    let mut job = LayoutJob::default();
    let font = l.font(bc(), 20.0);
    let w = galley(p, l, &format!("{label} [V]"), bc(), 20.0, 0.0, B).size().x / l.scale + 24.0;
    let r = l.r(right - w, cy - 16.0, w, 32.0);
    let resp = ui.interact(r, ui.id().with(id), egui::Sense::click());
    hover_own(&resp);
    let on = hov(&resp);
    let (c1, c2, bg, border) = if on { (N, N, B, B) } else { (G5, G4, N, G4) };
    job.append(label, 0.0, TextFormat { font_id: font.clone(), color: c1, ..Default::default() });
    job.append(chip_quiet_key(), 0.0, TextFormat { font_id: font, color: c2, ..Default::default() });
    let g = p.layout_job(job);
    p.rect_filled(r.translate(l.v(3.0, 3.0)), 0.0, G3);
    p.rect(r, 0.0, bg, l.stroke(2.0, border), egui::StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, c1);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (right - w, resp.clicked())
}

/// Lo que va en la cajita de una tecla suelta («ENTER FICHA», las pestañas Q · E…): en el PC, la
/// tecla; en la Vita y Android, su botón o `None` (sin cajita: el elemento se toca). Ver
/// `crates/vita/src/textos.rs`.
pub fn key_cap(k: &str) -> Option<String> {
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    {
        return crate::textos::tecla_visible(k);
    }
    #[allow(unreachable_code)]
    Some(k.to_string())
}

/// Un texto que no pasa por `galley` (la pista de un campo): en la Vita y Android, con las teclas
/// adaptadas igual que el resto; en el PC, tal cual.
pub fn adapt(s: String) -> String {
    #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
    {
        return crate::textos::adaptar(&s).into_owned();
    }
    #[allow(unreachable_code)]
    s
}

/// La tecla de AVISOS en el chip apagado: [V] en el PC, [△] en la Vita; en Android según lo último
/// usado (táctil: nada, el chip se toca; mando: [Y]; teclado: [V]).
fn chip_quiet_key() -> &'static str {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        match crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) {
            crate::textos::MODO_TACTIL => "",
            crate::textos::MODO_MANDO => " [Y]",
            _ => " [V]",
        }
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        if cfg!(target_os = "vita") { " [△]" } else { " [V]" }
    }
}

fn tx_en(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Botón con el ratón encima: un poco más grande (prototipos: `#bini:hover{scale(1.07)}`).
pub fn grow(q: Vec<Pos2>, on: bool) -> Vec<Pos2> {
    if !on {
        return q;
    }
    let c = q.iter().fold(Vec2::ZERO, |a, v| a + v.to_vec2()) / q.len() as f32;
    q.into_iter().map(|v| (c + (v.to_vec2() - c) * 1.07).to_pos2()).collect()
}

/// ¿El ratón acaba de moverse encima de `resp`? (en el diseño, pasar el ratón por una lista = elegir)
pub fn hover_pick(ui: &egui::Ui, resp: &egui::Response) -> bool {
    resp.hovered() && ui.ctx().input(|i| i.pointer.delta() != egui::Vec2::ZERO)
}

/// Al final de la pasada: sonido «mover» al entrar con el ratón en algo clicable (mano).
pub fn hover_sound(ctx: &egui::Context) {
    static LAST: std::sync::Mutex<Option<egui::Id>> = std::sync::Mutex::new(None);
    // lo que se puede pulsar (clic, no arrastre): mano y sonido, aunque la pantalla no lo pida
    let hov = ctx.interaction_snapshot(|s| s.hovered.iter().next().copied());
    // (se puede pulsar: sentido de clic, activo y no una zona enorme —las que cubren media ventana
    // son «clic en cualquier sitio» y no deben sonar ni enmarcarse—)
    let win = ctx.content_rect();
    let clickable = hov.and_then(|id| ctx.read_response(id)).is_some_and(|r| r.sense.senses_click() && r.enabled() && r.rect.area() < win.area() * 0.4);
    if clickable && ctx.output(|o| o.cursor_icon) == egui::CursorIcon::Default {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    // lo que no se resalta solo: esquinas de cursor alrededor (como la carátula o la celda elegidas)
    // (mientras entra una pantalla o pestaña el contenido aún se está colocando: el marco espera)
    if clickable && FRAMED.load(std::sync::atomic::Ordering::Relaxed) && !trans::settling() {
        let id = hov.unwrap();
        if !HOVER_OWN.lock().unwrap().contains(&id) {
            if let Some(r) = ctx.read_response(id).map(|r| r.rect) {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("p5_hover")));
                let r = r.expand(4.0);
                let k = (r.width().min(r.height()) * 0.3).clamp(6.0, 18.0);
                let st = Stroke::new(3.0, B);
                for (c, sx, sy) in [(r.left_top(), 1.0, 1.0), (r.right_top(), -1.0, 1.0), (r.left_bottom(), 1.0, -1.0), (r.right_bottom(), -1.0, -1.0)] {
                    p.line_segment([c, c + vec2(k * sx, 0.0)], st);
                    p.line_segment([c, c + vec2(0.0, k * sy)], st);
                }
            }
        }
    }
    // (solo lo que de verdad se puede pulsar: la mano puesta a mano en zonas sin clic no suena)
    let now = if clickable { hov } else { None };
    let mut last = LAST.lock().unwrap();
    if now.is_some() && now != *last && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
        sfx::hover();
    }
    *last = now;
}

/// (año, mes, día, hora, minuto) en hora local.
pub fn chrono_now() -> (i32, u32, u32, u32, u32) {
    local_date(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
}

/// (año, mes, día, hora, minuto) en hora local de un instante unix.
pub fn local_date(unix: u64) -> (i32, u32, u32, u32, u32) {
    local_date_off(unix, crate::xp::utc_offset())
}

/// Como [`local_date`] con el desfase horario ya calculado (`utc_offset` no es gratis).
pub fn local_date_off(unix: u64, off: i64) -> (i32, u32, u32, u32, u32) {
    let t = unix as i64 + off;
    let days = t.div_euclid(86400);
    let secs = t.rem_euclid(86400);
    // días desde 1970 → fecha civil (Howard Hinnant)
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d, (secs / 3600) as u32, (secs % 3600 / 60) as u32)
}

/// Cuadrilátero inclinado: caja `r` con `skew` grados (negativo = arriba hacia la derecha, como skewX(-n)).
pub fn skew_quad(r: Rect, skew_deg: f32) -> [Pos2; 4] {
    let dx = r.height() * (skew_deg.abs().to_radians()).tan() / 2.0;
    let s = if skew_deg < 0.0 { 1.0 } else { -1.0 };
    [
        pos2(r.left() + dx * s, r.top()),
        pos2(r.right() + dx * s, r.top()),
        pos2(r.right() - dx * s, r.bottom()),
        pos2(r.left() - dx * s, r.bottom()),
    ]
}

/// Placa inclinada: en reposo #151517 con contorno G3; elegida, blanca.
pub fn plate(p: &Painter, l: &Lienzo, r: Rect, skew_deg: f32, selected: bool) {
    let q = skew_quad(r, skew_deg).to_vec();
    if selected {
        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    } else {
        p.add(Shape::convex_polygon(q, FILA, l.stroke(2.0, G3)));
    }
}

/// Fila de lista en escalera (§3): placa + texto BC 25 + dato Mono a la derecha.
/// Devuelve la respuesta (para ratón y foco).
#[allow(clippy::too_many_arguments)]
pub fn row(ui: &egui::Ui, p: &Painter, l: &Lienzo, r: Rect, label: &str, data: &str, selected: bool, id: egui::Id) -> egui::Response {
    let resp = ui.interact(r, id, egui::Sense::click());
    hover_own(&resp);
    plate(p, l, r, -12.0, selected);
    if !selected && hov(&resp) {
        p.add(Shape::closed_line(skew_quad(r, -12.0).to_vec(), l.stroke(2.0, B)));
    }
    let (fg, dim) = if selected { (N, N) } else { (B, G4) };
    let g = galley(p, l, label, bc(), 25.0, 0.0, fg);
    p.galley(pos2(r.left() + l.s(26.0), r.center().y - g.size().y / 2.0), g, fg);
    if !data.is_empty() {
        let g = galley(p, l, data, mono(), 15.0, 1.0, dim);
        p.galley(pos2(r.right() - l.s(26.0) - g.size().x, r.center().y - g.size().y / 2.0), g, dim);
    }
    if selected {
        let g = galley(p, l, "[>]", mono(), 15.0, 0.0, N);
        p.galley(pos2(r.left() + l.s(4.0), r.center().y - g.size().y / 2.0), g, N);
    }
    resp
}

/// Pestañas Q/E (l2_biblioteca): chips «Q» y «E» a los lados; cada pestaña es una placa inclinada
/// con contorno G3; la activa, blanca con sombra dura. Devuelve la pestaña pulsada con el ratón.
pub fn tabs(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, labels: &[&str], active: usize) -> Option<usize> {
    let mut clicked = None;
    let h = 38.0;
    let key = |cx: f32, k: &str| -> f32 {
        // (sin cajita si en este aparato la tecla no se enseña: en táctil las pestañas se tocan)
        let Some(k) = key_cap(k) else { return cx };
        let g = galley(p, l, &k, mono(), 15.0, 0.0, N);
        let r = Rect::from_min_size(l.p(cx, y + h / 2.0) - vec2(0.0, g.size().y / 2.0 + l.s(2.0)), g.size() + l.v(16.0, 4.0));
        p.rect_filled(r, 0.0, G5);
        p.galley(r.min + l.v(8.0, 2.0), g, N);
        cx + r.width() / l.scale
    };
    let mut cx = key(x, "Q") + 12.0;
    for (i, lab) in labels.iter().enumerate() {
        let on = i == active;
        let g = galley(p, l, lab, bc(), 22.0, 0.0, if on { N } else { G5 });
        let w = g.size().x / l.scale + 36.0;
        let r = l.r(cx, y, w, h);
        let resp = ui.interact(r, ui.id().with(("tab", i, lab)), egui::Sense::click());
        hover_own(&resp);
        let q = skew_quad(r, -12.0).to_vec();
        if !on && hov(&resp) {
            p.add(Shape::convex_polygon(q.clone(), G3, l.stroke(2.0, B)));
        }
        if on {
            p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), Color32::from_rgb(0x5A, 0x5A, 0x60), Stroke::NONE));
            p.add(Shape::convex_polygon(q, B, l.stroke(2.0, B)));
        } else {
            p.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, G3)));
        }
        p.galley(r.center() - g.size() / 2.0, g, if on { N } else { G5 });
        if resp.clicked() {
            clicked = Some(i);
        }
        cx += w + 10.0;
    }
    key(cx + 2.0, "E");
    clicked
}

/// Sello: caja blanca con borde negro de 3 px, rotada −8°, sombra dura y entrada 2→1.
pub fn stamp(p: &Painter, l: &Lienzo, center: Pos2, label: &str, a: &Anim) {
    let t = a.t();
    let scale = 2.0 - t;
    let g = galley(p, l, label, bc(), 34.0 * scale, 0.0, N);
    let pad = l.v(18.0, 6.0) * scale;
    let half = g.size() / 2.0 + pad;
    let ang = (-8.0f32).to_radians();
    let corners = |off: Vec2| -> Vec<Pos2> {
        [vec2(-half.x, -half.y), vec2(half.x, -half.y), vec2(half.x, half.y), vec2(-half.x, half.y)]
            .iter()
            .map(|v| center + off + vec2(v.x * ang.cos() - v.y * ang.sin(), v.x * ang.sin() + v.y * ang.cos()))
            .collect()
    };
    let alpha = (t * 4.0).min(1.0);
    let fade = |c: Color32| c.gamma_multiply(alpha);
    p.add(Shape::convex_polygon(corners(l.v(4.0, 4.0)), fade(G3), Stroke::NONE));
    p.add(Shape::convex_polygon(corners(Vec2::ZERO), fade(B), Stroke::new(l.s(3.0) * scale, fade(N))));
    text_rot(p, center, g, -8.0, fade(N));
}

/// Barra de progreso inclinada −20°: vacía en G3 (o velo sobre placa blanca), llena en B.
pub fn progress(p: &Painter, r: Rect, frac: f32, on_white: bool) {
    let frac = frac.clamp(0.0, 1.0);
    p.add(Shape::convex_polygon(skew_quad(r, -20.0).to_vec(), if on_white { VELO } else { G3 }, Stroke::NONE));
    if frac > 0.0 {
        let f = Rect::from_min_size(r.min, vec2(r.width() * frac, r.height()));
        p.add(Shape::convex_polygon(skew_quad(f, -20.0).to_vec(), if on_white { N } else { B }, Stroke::NONE));
    }
}

/// Ayuda de teclas abajo a la derecha: chips pequeños con contorno («[tecla] acción»).
const SHOW_KEYS_HELP: bool = false;

pub fn keys_help(p: &Painter, l: &Lienzo, keys: &[(&str, &str)]) {
    // (Android: estos atajos salen como botones con su nombre; ver crates/movil/src/atajos.rs)
    #[cfg(any(target_os = "android", target_os = "ios"))]
    crate::atajos::nota_lista(keys);
    // (el usuario las quitó: «no sirven para nada»; se deja la función por si vuelven)
    if !SHOW_KEYS_HELP {
        return;
    }
    let (mut right, y) = (1820.0, 1000.0);
    for (k, what) in keys.iter().rev() {
        let gk = galley(p, l, k, mono(), 13.0, 0.0, N);
        let gw = galley(p, l, what, mono(), 13.0, 1.0, G4);
        let w = (gk.size().x + gw.size().x) / l.scale + 34.0;
        let r = l.r(right - w, y - 14.0, w, 28.0);
        p.add(Shape::convex_polygon(skew_quad(r, -10.0).to_vec(), Color32::TRANSPARENT, l.stroke(1.5, G3)));
        let kr = Rect::from_min_size(pos2(r.left() + l.s(10.0), r.center().y - gk.size().y / 2.0), gk.size() + l.v(8.0, 0.0));
        p.rect_filled(kr, 0.0, G5);
        p.galley(kr.min + l.v(4.0, 0.0), gk, N);
        p.galley(pos2(kr.right() + l.s(8.0), r.center().y - gw.size().y / 2.0), gw, G4);
        right -= w + 12.0;
    }
}

/// Número de sección gigante con contorno, como marca de agua.
pub fn big_number(p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, px: f32) {
    let g = galley(p, l, label, bc(), px, 0.0, G3);
    let pos = l.p(x, y);
    for (dx, dy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0), (-1.5, -1.5), (1.5, 1.5), (-1.5, 1.5), (1.5, -1.5)] {
        p.galley(pos + l.v(dx, dy), g.clone(), G3);
    }
    let g = galley(p, l, label, bc(), px, 0.0, N);
    p.galley(pos, g, N);
}

/// Título de pantalla (64 BC) que entra desde la izquierda con una máscara que se abre (500 ms),
/// y su subtítulo Mono 13 con espaciado 5.
pub fn title(p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, sub: &str, a: &Anim) {
    let t = a.t();
    let g = galley(p, l, label, bc(), 64.0, 0.0, B);
    let w = g.size().x;
    let pos = l.p(x - 60.0 * (1.0 - t), y);
    let clip = Rect::from_min_size(pos - vec2(l.s(10.0), 0.0), vec2((w + l.s(30.0)) * t, g.size().y + l.s(8.0)));
    p.with_clip_rect(clip.intersect(p.clip_rect())).galley(pos, g.clone(), B);
    if !sub.is_empty() {
        let gs = galley(p, l, sub, mono(), 13.0, 5.0, G4);
        p.with_clip_rect(Rect::from_min_size(pos2(pos.x, pos.y + g.size().y), vec2(gs.size().x * t + 1.0, gs.size().y + 4.0)))
            .galley(pos2(l.p(x, 0.0).x, pos.y + g.size().y), gs, G4);
    }
}

/// Aviso (toast, §6): placa negra inclinada que entra desde la derecha, con barra de tiempo.
/// `a` es la vida del aviso (5 s).
pub fn toast(p: &Painter, l: &Lienzo, idx: usize, head: &str, body: &str, a: &Anim) {
    let total = a.dur.max(0.1);
    let el = a.start.elapsed().as_secs_f32();
    let enter = ease((el / 0.45).min(1.0));
    let leave = ease(((el - total + 0.35) / 0.35).clamp(0.0, 1.0));
    let off = (1.0 - enter) * 520.0 + leave * 520.0;
    let r = l.r(1300.0 + off, 130.0 + idx as f32 * 104.0, 500.0, 88.0);
    let q = skew_quad(r, -8.0).to_vec();
    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), G3, Stroke::NONE));
    p.add(Shape::convex_polygon(q, NEGRO, l.stroke(2.0, B)));
    let g = galley(p, l, head, bc(), 26.0, 0.0, B);
    p.galley(r.min + l.v(26.0, 10.0), g, B);
    let g = galley(p, l, body, mono(), 14.0, 1.0, G5);
    p.galley(r.min + l.v(26.0, 46.0), g, G5);
    let left = 1.0 - (el / total).clamp(0.0, 1.0);
    let bar = Rect::from_min_size(r.left_bottom() + l.v(20.0, -10.0), l.v(440.0, 4.0));
    progress(p, bar, left, false);
}

/// Diálogo (§3): velo negro al 70 % y placa blanca con doble contorno y esquinas en pico.
pub fn dialog_box(p: &Painter, l: &Lienzo, screen: Rect, r: Rect, a: &Anim) {
    let t = a.t();
    p.rect_filled(screen, 0.0, Color32::from_black_alpha((180.0 * t) as u8));
    let r = r.translate(vec2(0.0, l.s(40.0) * (1.0 - t)));
    let cut = l.s(22.0);
    let pts = |r: Rect| vec![
        pos2(r.left() + cut, r.top()),
        r.right_top(),
        pos2(r.right(), r.bottom() - cut),
        pos2(r.right() - cut, r.bottom()),
        r.left_bottom(),
        pos2(r.left(), r.top() + cut),
    ];
    p.add(Shape::convex_polygon(pts(r.expand(l.s(7.0))), B, Stroke::NONE));
    p.add(Shape::convex_polygon(pts(r.expand(l.s(4.0))), N, Stroke::NONE));
    p.add(Shape::convex_polygon(pts(r), B, Stroke::NONE));
}

/// Línea quebrada (cintas rasgadas, picos).
pub fn polyline(p: &Painter, pts: Vec<Pos2>, fill: Color32) {
    p.add(Shape::Path(PathShape::convex_polygon(pts, fill, Stroke::NONE)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curva() {
        assert!(ease(0.0).abs() < 1e-3 && (ease(1.0) - 1.0).abs() < 1e-3);
        // ease-out: va por delante de la lineal
        assert!(ease(0.25) > 0.5 && ease(0.5) > 0.8);
        let mut prev = 0.0;
        for i in 0..=64 {
            let v = ease(i as f32 / 64.0);
            assert!(v + 1e-4 >= prev);
            prev = v;
        }
    }

    #[test]
    fn miles() {
        assert_eq!(thousands(22942), "22.942");
        assert_eq!(thousands(1234567), "1.234.567");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(0), "0");
    }
}

// ------------------------------------------------------------------ piezas de las secciones

/// Letras recortadas de un título de sección (como `recorte()` de los prototipos, sin cinta).
/// Devuelve el ancho en px del lienzo. `y` = línea de abajo de las letras.
pub fn cut_title(p: &Painter, l: &Lienzo, x: f32, y: f32, t: &str, base: f32, seed: u64) -> f32 {
    cut_title_ink(p, l, x, y, t, base, seed, B, N)
}

/// Como `cut_title` con tinta y papel a elegir (sobre fondo blanco: tinta negra).
#[allow(clippy::too_many_arguments)]
pub fn cut_title_ink(p: &Painter, l: &Lienzo, x: f32, y: f32, t: &str, base: f32, seed: u64, ink: Color32, paper: Color32) -> f32 {
    let mut s = seed % 233280;
    let mut r = || {
        s = (s * 9301 + 49297) % 233280;
        s as f32 / 233280.0
    };
    let fams = [bc(), cormorant(), bc(), inter(), bcb()];
    let mut cx = x;
    for (i, c) in t.chars().enumerate() {
        let low = i > 0 && r() < 0.45;
        let ch: String = if low { c.to_lowercase().collect() } else { c.to_string() };
        let fi = ((r() * 5.0).floor() as usize).min(4);
        let size = (base * if i == 0 { 1.1 } else { 0.82 + r() * 0.3 }).round();
        let inv = r() < 0.22;
        let rot = (r() - 0.5) * 8.0;
        let (fg, bg) = if inv { (paper, Some(ink)) } else { (ink, None) };
        let g = galley(p, l, &ch, fams[fi].clone(), size, 0.0, fg);
        let w = g.size().x / l.scale + if inv { 8.0 } else { 4.0 };
        let h = size * 0.95;
        let center = l.p(cx + w / 2.0, y - h / 2.0);
        if let Some(bg) = bg {
            let m = geom::Af::translate(center.x, center.y).then(geom::Af::rotate(rot));
            let (hw, hh) = (l.s(w) / 2.0, l.s(h) / 2.0);
            geom::fill(p, &[m.t(-hw, -hh), m.t(hw, -hh), m.t(hw, hh), m.t(-hw, hh)], bg);
        }
        if fi == 1 || fi == 3 {
            for k in 1..=3 {
                text_rot(p, center + l.v(0.6 * k as f32, 0.0), g.clone(), rot, fg);
            }
        }
        text_rot(p, center, g, rot, fg);
        cx += w;
    }
    cx - x
}

/// «[<] VOLVER» de las secciones (placa blanca inclinada con sombra). Devuelve si se ha pulsado.
pub fn back_button(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str) -> bool {
    let g = galley(p, l, label, bc(), 22.0, 0.0, N);
    let w = g.size().x / l.scale + 28.0;
    let r = l.r(x, y, w, 32.0);
    let resp = ui.interact(r, ui.id().with(("p5back", label)), egui::Sense::click());
    hover_own(&resp);
    let q = grow(skew_quad(r, -12.0).to_vec(), hov(&resp));
    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
    p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    p.galley(r.center() - g.size() / 2.0, g, N);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

/// Cabecera de sección: «[<] VOLVER» + título recortado + subtítulo Mono. Devuelve si se vuelve.
pub fn section_header(ui: &egui::Ui, p: &Painter, l: &Lienzo, title: &str, sub: &str, seed: u64) -> bool {
    let back = back_button(ui, p, l, 106.0, 168.0, if en() { "[<] BACK" } else { "[<] VOLVER" });
    let w = cut_title(p, l, 300.0, 208.0, title, 58.0, seed);
    text(p, l, 300.0 + w + 22.0, 184.0, egui::Align2::LEFT_CENTER, sub, mono(), 15.0, 3.0, G4);
    back
}

/// Botón de acción inclinado (BC 28, contorno blanco). `primary` = relleno blanco con sombras y «[>]».
#[allow(clippy::too_many_arguments)]
pub fn button(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, primary: bool, px: f32, id: impl std::hash::Hash + std::fmt::Debug) -> (egui::Response, f32) {
    let pre = if primary { galley(p, l, "[>] ", mono(), px * 0.7, 0.0, N).size().x / l.scale } else { 0.0 };
    let g = galley(p, l, label, bc(), px, 0.0, if primary { N } else { B });
    let w = g.size().x / l.scale + pre + 52.0;
    let h = px * 1.55;
    let r = l.r(x, y, w, h);
    let resp = ui.interact(r, ui.id().with(("p5btn", id)), egui::Sense::click());
    hover_own(&resp);
    let hover = hov(&resp);
    let q = grow(skew_quad(r, -12.0).to_vec(), hover && primary);
    if primary {
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), Color32::BLACK, Stroke::NONE));
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), Color32::from_rgb(0x5A, 0x5A, 0x60), Stroke::NONE));
        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
        let gp = galley(p, l, "[>] ", mono(), px * 0.7, 0.0, N);
        let x0 = r.left() + l.s(26.0);
        p.galley(pos2(x0, r.center().y - gp.size().y / 2.0), gp, N);
        p.galley(pos2(x0 + l.s(pre), r.center().y - g.size().y / 2.0), g, N);
    } else {
        p.add(Shape::convex_polygon(q, if hover { G3 } else { Color32::TRANSPARENT }, l.stroke(3.0, B)));
        p.galley(r.center() - g.size() / 2.0, g, B);
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp, w)
}

/// Botón de línea discontinua («+ AÑADIR JUEGO [N]»).
pub fn dashed_button(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, id: &str) -> bool {
    let g = galley(p, l, label, bc(), 22.0, 0.0, B);
    let w = g.size().x / l.scale + 40.0;
    let r = l.r(x, y, w, 36.0);
    let resp = ui.interact(r, ui.id().with(("p5dash", id)), egui::Sense::click());
    hover_own(&resp);
    let q = skew_quad(r, -12.0);
    if resp.hovered() {
        // (#addpc:hover: blanco, texto negro, borde continuo)
        p.add(Shape::convex_polygon(q.to_vec(), B, l.stroke(2.0, B)));
        p.galley(r.center() - g.size() / 2.0, galley(p, l, label, bc(), 22.0, 0.0, N), N);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        return resp.clicked();
    }
    let st = l.stroke(2.0, G5);
    for k in 0..4 {
        let (a, b) = (q[k], q[(k + 1) % 4]);
        let len = a.distance(b);
        let n = (len / l.s(10.0)).max(1.0) as usize;
        for j in (0..n).step_by(2) {
            let t0 = j as f32 / n as f32;
            let t1 = ((j + 1) as f32 / n as f32).min(1.0);
            p.line_segment([a + (b - a) * t0, a + (b - a) * t1], st);
        }
    }
    p.galley(r.center() - g.size() / 2.0, g, B);
    resp.clicked()
}

/// Imagen en un cuadrilátero cualquiera (carátulas giradas).
pub fn image_quad(p: &Painter, tex: egui::TextureId, q: [Pos2; 4], tint: Color32) {
    use egui::epaint::{Mesh, Vertex};
    let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    let mut m = Mesh::with_texture(tex);
    for k in 0..4 {
        m.vertices.push(Vertex { pos: q[k], uv: uv[k], color: tint });
    }
    m.indices = vec![0, 1, 2, 0, 2, 3];
    p.add(Shape::mesh(m));
}

/// Carátula girada: borde blanco de `border` px, sombras duras opcionales y la imagen (o un
/// marcador gris con el nombre si aún no hay carátula). `center`, `w`, `h` en px del lienzo.
#[allow(clippy::too_many_arguments)]
pub fn cover(p: &Painter, l: &Lienzo, center: Pos2, w: f32, h: f32, rot: f32, border: f32, shadows: bool, tex: Option<&egui::TextureHandle>, name: &str, dim: f32) {
    let m = geom::Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(geom::Af::translate(center.x, center.y)).then(geom::Af::rotate(rot));
    let q = |e: f32, dx: f32, dy: f32| [m.t(-w / 2.0 - e + dx, -h / 2.0 - e + dy), m.t(w / 2.0 + e + dx, -h / 2.0 - e + dy), m.t(w / 2.0 + e + dx, h / 2.0 + e + dy), m.t(-w / 2.0 - e + dx, h / 2.0 + e + dy)];
    if shadows {
        let s = border * 2.0;
        geom::fill(p, &q(0.0, s * 1.9, s * 1.9), Color32::BLACK);
        geom::fill(p, &q(0.0, s, s), Color32::from_rgb(0x5A, 0x5A, 0x60));
    }
    geom::fill(p, &q(0.0, 0.0, 0.0), Color32::from_gray((240.0 * (0.4 + 0.6 * dim)) as u8));
    let inner = q(-border, 0.0, 0.0);
    let tint = Color32::from_gray((255.0 * dim) as u8);
    match tex {
        Some(t) => image_quad(p, t.id(), inner, tint),
        None => {
            let sh = |c: u8| (c as f32 * dim) as u8;
            geom::fill(p, &inner, Color32::from_rgb(sh(0x2A), sh(0x2A), sh(0x2E)));
            let tri = [inner[3], inner[2], m.t(w / 2.0 - border, h * 0.05)];
            geom::fill(p, &tri, Color32::from_rgb(sh(0x55), sh(0x55), sh(0x5B)));
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(w - border * 2.0 - 16.0);
            job.append(name, 0.0, egui::text::TextFormat { font_id: l.font(cormorant(), (w / 7.0).clamp(14.0, 40.0)), color: Color32::from_gray((240.0 * dim.max(0.4)) as u8), ..Default::default() });
            let g = p.layout_job(job);
            let pos = m.t(-w / 2.0 + border + 8.0, h / 2.0 - border - 8.0 - g.size().y / l.scale);
            p.add(egui::epaint::TextShape::new(pos, g, B).with_angle(rot.to_radians()));
        }
    }
}

/// Etiqueta girada con fondo (p. ej. el PC de una carátula). `filled` = blanca con texto negro.
#[allow(clippy::too_many_arguments)]
pub fn tag(p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, fam: FontFamily, px: f32, rot: f32, filled: bool, border: f32) {
    let (fg, bg) = if filled { (N, B) } else { (B, N) };
    let g = galley(p, l, label, fam, px, 1.0, fg);
    let (w, h) = (g.size().x / l.scale + 18.0, g.size().y / l.scale + 4.0);
    let m = geom::Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(geom::Af::translate(x, y)).then(geom::Af::rotate(rot));
    let rect = |e: f32| vec![m.t(-e, -e), m.t(w + e, -e), m.t(w + e, h + e), m.t(-e, h + e)];
    geom::fill(p, &rect(border), if filled { N } else { B });
    geom::fill(p, &rect(0.0), bg);
    let pos = m.t(9.0, 2.0);
    p.add(egui::epaint::TextShape::new(pos, g, fg).with_angle(rot.to_radians()));
}

/// Interruptor (cajita con cuadrado: a la derecha y blanco = sí).
pub fn switch(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, on: bool, id: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let r = l.r(x, y, 66.0, 30.0);
    let resp = ui.interact(r, ui.id().with(("p5sw", id)), egui::Sense::click());
    hover_own(&resp);
    let hc = if on || hov(&resp) { B } else { G4 };
    p.rect_stroke(r, 0.0, l.stroke(3.0, hc), egui::StrokeKind::Inside);
    let k = if on { l.r(x + 34.0, y + 7.0, 24.0, 12.0) } else { l.r(x + 8.0, y + 7.0, 24.0, 12.0) };
    p.rect_filled(k, 0.0, hc);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        sfx::play("interruptor");
    }
    resp.clicked()
}

/// Caja de texto con la estética del diseño (fondo negro, contorno G3 inclinado, Mono 18).
/// `label` va delante en una placa blanca. Devuelve la respuesta del campo.
#[allow(clippy::too_many_arguments)]
pub fn text_field(ui: &mut egui::Ui, l: &Lienzo, x: f32, y: f32, w: f32, label: &str, value: &mut String, hint: &str, id: &str) -> egui::Response {
    let p = ui.painter().clone();
    let gl = galley(&p, l, label, bc(), 20.0, 0.0, N);
    let lw = if label.is_empty() { 0.0 } else { gl.size().x / l.scale + 24.0 };
    let r = l.r(x, y, w, 36.0);
    let focus = ui.ctx().memory(|m| m.has_focus(egui::Id::new(("p5tf", id))));
    let q = skew_quad(r, -12.0).to_vec();
    if focus {
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), Color32::from_rgb(0x5A, 0x5A, 0x60), Stroke::NONE));
    }
    p.add(Shape::convex_polygon(q, Color32::BLACK, l.stroke(2.0, if focus { B } else { G3 })));
    if lw > 0.0 {
        let lr = l.r(x, y, lw, 36.0);
        p.add(Shape::convex_polygon(skew_quad(lr, -12.0).to_vec(), B, Stroke::NONE));
        p.galley(lr.center() - gl.size() / 2.0, gl, N);
    }
    let fr = l.r(x + lw + 12.0, y + 4.0, w - lw - 24.0, 28.0);
    let te = egui::TextEdit::singleline(value)
        .id(egui::Id::new(("p5tf", id)))
        .frame(egui::Frame::NONE)
        .font(l.font(mono(), 18.0))
        .text_color(B)
        .hint_text(egui::RichText::new(adapt(hint.to_string())).color(G3).font(l.font(mono(), 18.0)))
        .desired_width(fr.width())
        // (texto centrado en vertical: antes quedaba pegado arriba)
        .vertical_align(egui::Align::Center)
        .min_size(fr.size());
    ui.put(fr, te)
}

/// Fila de ajuste (t_juego / u_pc): placa oscura y título BC; la elegida, blanca. La ayuda, si se
/// enseña (ver `form`), debajo del título. Devuelve la respuesta (clic = elegir).
#[allow(clippy::too_many_arguments)]
pub fn setting_row(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, h: f32, title: &str, help: Option<Arc<egui::Galley>>, selected: bool, id: impl std::hash::Hash + std::fmt::Debug) -> egui::Response {
    let r = l.r(x, y, w, h);
    let resp = ui.interact(r, ui.id().with(("p5set", id)), egui::Sense::click());
    hover_own(&resp);
    let q = skew_quad(r, -4.0).to_vec();
    if selected {
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    } else if hov(&resp) {
        // ratón encima: fila más clara con la marca blanca a la izquierda
        p.add(Shape::convex_polygon(q, Color32::from_rgb(0x22, 0x22, 0x27), Stroke::NONE));
        p.rect_filled(Rect::from_min_size(r.min, vec2(l.s(4.0), r.height())), 0.0, B);
    } else {
        p.add(Shape::convex_polygon(q, FILA, Stroke::NONE));
    }
    let fg = if selected { N } else { B };
    let g = galley(p, l, title, bc(), 24.0, 0.0, fg);
    p.galley(pos2(r.left() + l.s(18.0), r.top() + l.s(h.min(form::ALTO) / 2.0) - g.size().y / 2.0), g, fg);
    if let Some(g) = help {
        p.galley(pos2(r.left() + l.s(18.0), r.top() + l.s(form::ALTO - 4.0)), g, G5);
    }
    resp
}

/// Encabezado numerado de grupo de ajustes («01  FICHA ———»).
pub fn group_header(p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, num: &str, label: &str) {
    let g = galley(p, l, num, bc(), 28.0, 0.0, B);
    let nw = g.size().x / l.scale;
    p.galley(l.p(x, y - 2.0), g, B);
    let r = text(p, l, x + nw + 12.0, y + 14.0, egui::Align2::LEFT_CENTER, label, mono(), 14.0, 4.0, G4);
    let lx = l.inv(r.right_center()).x + 14.0;
    p.line_segment([l.p(lx, y + 14.0), l.p(x + w, y + 14.0)], l.stroke(1.0, LINEA.gamma_multiply(1.6)));
}

/// Selector de opciones en línea («AUTOMÁTICO · COMPETITIVO · NORMAL»): devuelve la pulsada.
pub fn chips_select(ui: &egui::Ui, p: &Painter, l: &Lienzo, right: f32, y: f32, opts: &[String], cur: usize, id: &str) -> Option<usize> {
    chips_select_on(ui, p, l, right, y, opts, cur, id, false)
}

/// Como `chips_select`; `light` = sobre fondo blanco (fila elegida).
#[allow(clippy::too_many_arguments)]
pub fn chips_select_on(ui: &egui::Ui, p: &Painter, l: &Lienzo, right: f32, y: f32, opts: &[String], cur: usize, id: &str, light: bool) -> Option<usize> {
    let (act_bg, act_fg, off_fg, off_line) = if light { (N, B, G3, G4) } else { (B, N, G5, G3) };
    let gs: Vec<_> = opts.iter().enumerate().map(|(i, o)| galley(p, l, o, bc(), 19.0, 0.0, if i == cur { act_fg } else { off_fg })).collect();
    let ws: Vec<f32> = gs.iter().map(|g| g.size().x / l.scale + 24.0).collect();
    let mut x = right - ws.iter().sum::<f32>() - 6.0 * (ws.len() as f32 - 1.0);
    let mut out = None;
    for (i, g) in gs.into_iter().enumerate() {
        let r = l.r(x, y, ws[i], 28.0);
        let resp = ui.interact(r, ui.id().with(("p5chip", id, i)), egui::Sense::click());
        hover_own(&resp);
        let q = skew_quad(r, -12.0).to_vec();
        if i == cur {
            p.add(Shape::convex_polygon(q, act_bg, Stroke::NONE));
        } else {
            p.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, if hov(&resp) { act_bg } else { off_line })));
        }
        p.galley(r.center() - g.size() / 2.0, g, if i == cur { act_fg } else { off_fg });
        if resp.clicked() {
            out = Some(i);
            sfx::play("interruptor");
        }
        x += ws[i] + 6.0;
    }
    out
}

/// Fondo común de las secciones: marco, estrellas suaves a la derecha.
pub fn section_bg(p: &Painter, l: &Lienzo, screen: Rect) {
    frame(p, l, screen);
    let app = app_rect(l);
    // patrón de rayas diagonales muy tenue a la izquierda (como t_juego)
    let _ = app;
}

/// Botón inclinado para fondos blancos (diálogos, fichas): `filled` = negro con texto blanco.
#[allow(clippy::too_many_arguments)]
pub fn button_light(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, filled: bool, px: f32, id: &str) -> (egui::Response, f32) {
    let g = galley(p, l, label, bc(), px, 0.0, if filled { B } else { N });
    let w = g.size().x / l.scale + 44.0;
    let r = l.r(x, y, w, px * 1.6);
    let resp = ui.interact(r, ui.id().with(("p5btnl", id)), egui::Sense::click());
    hover_own(&resp);
    let q = grow(skew_quad(r, -12.0).to_vec(), filled && hov(&resp));
    if filled {
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(q, N, Stroke::NONE));
    } else {
        p.add(Shape::convex_polygon(q, if hov(&resp) { Color32::from_gray(210) } else { Color32::TRANSPARENT }, l.stroke(3.0, N)));
    }
    p.galley(r.center() - g.size() / 2.0, g, N);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp, w)
}

/// Da el foco a un campo de texto sin que la tecla que lo pide (Enter, «/», «T»…) llegue a él.
pub fn focus_field(ctx: &egui::Context, id: &str) {
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter | egui::Key::Space, .. } | egui::Event::Text(_))));
    ctx.memory_mut(|m| m.request_focus(egui::Id::new(("p5tf", id))));
}

/// Logo de una plataforma (los SVG de `zs_plataformas.html`, ya pasados a `plataformas.png`):
/// fila de arriba sobre fondo claro; `inv` = la de abajo, para la fila elegida (fondo oscuro).
pub fn plat_logo(ctx: &egui::Context, p: &Painter, r: Rect, name: &str, inv: bool) {
    // (guardada en el contexto: en Android la app puede empezar otro en el mismo proceso)
    let id = egui::Id::new("p5_plataformas");
    let guardada = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id));
    let tex = guardada.unwrap_or_else(|| {
        let t = image::load_from_memory(include_bytes!("../../../assets/p5/plataformas.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_plataformas", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        ctx.data_mut(|d| d.insert_temp(id, t.clone()));
        t
    });
    let Some(t) = tex else { return };
    let n = name.to_lowercase();
    let i = if n.contains("steam") {
        0
    } else if n.contains("epic") {
        1
    } else if n == "ea" || n.starts_with("ea ") {
        2
    } else if n.contains("ubisoft") {
        3
    } else if n.contains("retro") || n == "ra" {
        5
    } else if n.contains("gog") {
        6
    } else if n.contains("battle") {
        7
    } else if n.contains("xbox") {
        8
    } else {
        4
    };
    let (u, v) = (i as f32 / 9.0, if inv { 0.5 } else { 0.0 });
    p.image(t.id(), r, Rect::from_min_max(pos2(u, v), pos2(u + 1.0 / 9.0, v + 0.5)), Color32::WHITE);
}

/// Imagen recortada en círculo (fotos de perfil).
pub fn circle_image(p: &Painter, c: Pos2, radius: f32, tex: egui::TextureId) {
    let mut m = egui::Mesh::with_texture(tex);
    let n = 40u32;
    m.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(a.cos(), a.sin());
        m.vertices.push(egui::epaint::Vertex { pos: c + d * radius, uv: pos2(0.5 + d.x / 2.0, 0.5 + d.y / 2.0), color: Color32::WHITE });
    }
    for i in 0..n {
        m.add_triangle(0, 1 + i, 2 + i);
    }
    p.add(Shape::mesh(m));
}
