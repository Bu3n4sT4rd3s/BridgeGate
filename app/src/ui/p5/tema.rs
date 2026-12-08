//! Temas de color. Toda la interfaz se dibuja en blanco y negro (con grises); al final de cada
//! fotograma, si hay un tema, se cambian por sus colores: el texto va del fondo a la tinta (para
//! leerse bien), y lo demás (placas, barras, bordes) del fondo a una superficie y, lo más claro, al
//! acento del tema. Así el color del tema sale solo en lo destacado, no como un filtro. Las
//! imágenes (carátulas, fotos, banners), Bit y lo que ya tiene color propio no se tocan. El
//! selector de color tampoco (enseña los colores de verdad).

use eframe::egui;
use egui::{Color32, LayerId, Shape, TextureId};
use std::sync::{Arc, Mutex};

/// Fondo, tinta (texto) y acento.
pub type Pal = [[u8; 3]; 3];

pub struct Tema {
    pub id: &'static str,
    pub es: &'static str,
    pub en: &'static str,
    pub pal: Pal,
}

/// El primero es el de siempre (sin cambios).
pub const TEMAS: &[Tema] = &[
    Tema { id: "", es: "NOCHE", en: "NIGHT", pal: [[0x0B, 0x0B, 0x0C], [0xF1, 0xF0, 0xEC], [0xF1, 0xF0, 0xEC]] },
    Tema { id: "papel", es: "PAPEL", en: "PAPER", pal: [[0xF1, 0xEE, 0xE6], [0x14, 0x14, 0x16], [0x14, 0x14, 0x16]] },
    Tema { id: "sangre", es: "SANGRE", en: "BLOOD", pal: [[0x0E, 0x0A, 0x0A], [0xF2, 0xEC, 0xEB], [0xE8, 0x26, 0x2E]] },
    Tema { id: "medianoche", es: "MEDIANOCHE", en: "MIDNIGHT", pal: [[0x08, 0x0B, 0x16], [0xE8, 0xEE, 0xF8], [0x5B, 0x8C, 0xFF]] },
    Tema { id: "ambar", es: "ÁMBAR", en: "AMBER", pal: [[0x0F, 0x0D, 0x0A], [0xF4, 0xEE, 0xE2], [0xFF, 0xB0, 0x00]] },
    Tema { id: "fosforo", es: "FÓSFORO", en: "PHOSPHOR", pal: [[0x09, 0x0E, 0x0B], [0xE9, 0xF4, 0xEC], [0x2E, 0xE8, 0x7A]] },
    Tema { id: "sepia", es: "SEPIA", en: "SEPIA", pal: [[0x1E, 0x18, 0x12], [0xF3, 0xE8, 0xD4], [0xC8, 0x8A, 0x4A]] },
    Tema { id: "neon", es: "NEÓN", en: "NEON", pal: [[0x0E, 0x09, 0x13], [0xF4, 0xEE, 0xF8], [0xFF, 0x4F, 0xD8]] },
    Tema { id: "hielo", es: "HIELO", en: "ICE", pal: [[0x09, 0x0F, 0x14], [0xEC, 0xF6, 0xFA], [0x4F, 0xD8, 0xFF]] },
    Tema { id: "oro", es: "ORO", en: "GOLD", pal: [[0x0D, 0x0C, 0x0A], [0xF2, 0xEE, 0xE4], [0xE2, 0xB8, 0x4A]] },
];

/// Colores del tema puesto; None = el de siempre.
static CUR: Mutex<Option<Pal>> = Mutex::new(None);

/// Colores de un tema guardado en el perfil: id de la lista o "custom:FONDO:TINTA[:ACENTO]".
pub fn colors_of(id: &str) -> Pal {
    if let Some(rest) = id.strip_prefix("custom:") {
        let v: Vec<[u8; 3]> = rest.split(':').filter_map(hex).collect();
        if v.len() >= 2 {
            return [v[0], v[1], *v.get(2).unwrap_or(&v[1])];
        }
    }
    TEMAS.iter().find(|t| t.id == id).unwrap_or(&TEMAS[0]).pal
}

pub fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn to_hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// Pone el tema (id de la lista o "custom:…"); el de siempre = sin repintar nada.
pub fn set(id: &str) {
    preview(colors_of(id));
}

/// Pone unos colores sin guardarlos (vista previa mientras se eligen).
pub fn preview(p: Pal) {
    *CUR.lock().unwrap() = if p == TEMAS[0].pal { None } else { Some(p) };
}

fn lerp3(a: [u8; 3], b: [u8; 3], t: f32) -> [f32; 3] {
    let m = |i: usize| a[i] as f32 + (b[i] as f32 - a[i] as f32) * t;
    [m(0), m(1), m(2)]
}

/// (t = 0 fondo … 1 lo más claro de la interfaz, y alfa) de un gris; None si tiene color propio.
fn grey(c: Color32) -> Option<(f32, u8)> {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 0 {
        return None;
    }
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn > 18 {
        return None; // con color propio (verde de «en línea», acento del perfil…)
    }
    let lum = (r as f32 + g as f32 + b as f32) / 3.0;
    Some((((lum - 11.0) / (241.0 - 11.0)).clamp(0.0, 1.0), a))
}

fn out(v: [f32; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(v[0].round() as u8, v[1].round() as u8, v[2].round() as u8, a)
}

/// Texto: del fondo a la tinta.
pub fn map_text(p: &Pal, c: Color32) -> Color32 {
    match grey(c) {
        Some((t, a)) => out(lerp3(p[0], p[1], t), a),
        None => c,
    }
}

/// Lo demás: del fondo a una superficie (gris del tema, con un poco de acento) y, lo más claro,
/// al acento.
pub fn map_fill(p: &Pal, c: Color32) -> Color32 {
    map_fill_k(p, c, 0.15)
}

/// Como `map_fill`, con `k` = cuánto acento lleva la superficie (Bit lleva más).
fn map_fill_k(p: &Pal, c: Color32, k_acc: f32) -> Color32 {
    let Some((t, a)) = grey(c) else { return c };
    const K: f32 = 0.62;
    let mid = lerp3(p[0], p[1], 0.55);
    let surf = [0, 1, 2].map(|i| mid[i] + (p[2][i] as f32 - mid[i]) * k_acc);
    let v = if t <= K {
        let k = t / K;
        [0, 1, 2].map(|i| p[0][i] as f32 + (surf[i] - p[0][i] as f32) * k)
    } else {
        let k = (t - K) / (1.0 - K);
        [0, 1, 2].map(|i| surf[i] + (p[2][i] as f32 - surf[i]) * k)
    };
    out(v, a)
}

/// Luminancia (0-1) aproximada.
fn lum(c: [u8; 3]) -> f32 {
    (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0
}

/// Paleta para los dibujos (Bit) e iconos: nunca se invierten (lo oscuro sigue oscuro), y lo
/// más claro va al acento si es claro (en Papel, con acento negro, a lo claro del tema).
fn art_pal(p: &Pal) -> Pal {
    let (dark, light) = if lum(p[0]) <= lum(p[1]) { (p[0], p[1]) } else { (p[1], p[0]) };
    let acc = if lum(p[2]) >= 0.3 { p[2] } else { light };
    [dark, light, acc]
}

/// Tinte de un icono (se multiplica por la imagen): el blanco pasa al acento.
fn art_tint(p: &Pal, c: Color32) -> Color32 {
    let Some((t, a)) = grey(c) else { return c };
    let acc = art_pal(p)[2];
    out([0, 1, 2].map(|i| acc[i] as f32 * t), a)
}

struct Map<'a> {
    p: &'a Pal,
    art: &'a Pal,
    /// Dentro de un dibujo (Bit): sin invertir.
    in_art: bool,
}

impl Map<'_> {
    fn f(&self, c: Color32) -> Color32 {
        if self.in_art { map_fill_k(self.art, c, 0.4) } else { map_fill(self.p, c) }
    }
    fn t(&self, c: Color32) -> Color32 {
        map_text(self.p, c)
    }
    fn stroke(&self, s: &mut egui::Stroke) {
        s.color = self.f(s.color);
    }
    fn path_stroke(&self, s: &mut egui::epaint::PathStroke) {
        if let egui::epaint::ColorMode::Solid(c) = &mut s.color {
            *c = self.f(*c);
        }
    }
}

fn shape(s: &mut Shape, m: &Map, icon: &mut impl FnMut(TextureId) -> bool) {
    match s {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(|s| shape(s, m, icon)),
        Shape::Circle(c) => {
            c.fill = m.f(c.fill);
            m.stroke(&mut c.stroke);
        }
        Shape::Ellipse(e) => {
            e.fill = m.f(e.fill);
            m.stroke(&mut e.stroke);
        }
        Shape::LineSegment { stroke: st, .. } => m.stroke(st),
        Shape::Path(p) => {
            p.fill = m.f(p.fill);
            m.path_stroke(&mut p.stroke);
        }
        Shape::Band(b) => {
            b.fill = m.f(b.fill);
            m.stroke(&mut b.stroke);
        }
        Shape::Rect(r) => {
            // (con imagen dentro: es una carátula o una foto, se deja)
            if let Some(tid) = r.brush.as_ref().map(|b| b.fill_texture_id).filter(|t| *t != TextureId::default()) {
                if icon(tid) {
                    r.fill = art_tint(m.p, r.fill);
                }
                return;
            }
            r.fill = m.f(r.fill);
            m.stroke(&mut r.stroke);
        }
        Shape::Text(t) => {
            t.fallback_color = m.t(t.fallback_color);
            if let Some(c) = &mut t.override_text_color {
                *c = m.t(*c);
            }
            t.underline.color = m.t(t.underline.color);
            let g = Arc::make_mut(&mut t.galley);
            for row in &mut g.rows {
                let row = Arc::make_mut(&mut row.row);
                for v in &mut row.visuals.mesh.vertices {
                    v.color = m.t(v.color);
                }
            }
        }
        Shape::Mesh(me) => {
            if me.texture_id != TextureId::default() {
                // (iconos de la interfaz —logo, medallas, rangos, plataformas— se tiñen; carátulas y fotos no)
                if icon(me.texture_id) {
                    for v in &mut Arc::make_mut(me).vertices {
                        v.color = art_tint(m.p, v.color);
                    }
                }
                return;
            }
            for v in &mut Arc::make_mut(me).vertices {
                v.color = m.f(v.color);
            }
        }
        Shape::QuadraticBezier(b) => {
            b.fill = m.f(b.fill);
            m.path_stroke(&mut b.stroke);
        }
        Shape::CubicBezier(b) => {
            b.fill = m.f(b.fill);
            m.path_stroke(&mut b.stroke);
        }
    }
}

/// Rectángulos de recorte imposibles que marcan dónde empieza y acaba lo que no se repinta
/// (el selector) y los dibujos (Bit).
const MARK: egui::Rect = egui::Rect { min: egui::pos2(-98765.0, -98765.0), max: egui::pos2(-98764.0, -98764.0) };
const MARK_ART: egui::Rect = egui::Rect { min: egui::pos2(-98763.0, -98763.0), max: egui::pos2(-98762.0, -98762.0) };

/// Marca el principio o el final de lo que no se repinta (en su capa): llamar antes y después de
/// dibujarlo (el selector).
pub fn mark(ctx: &egui::Context, layer: LayerId) {
    ctx.graphics_mut(|g| {
        g.entry(layer).add(MARK, Shape::Noop);
    });
}

/// Marca el principio o el final de un dibujo (Bit): se repinta sin invertir los tonos.
pub fn mark_art(ctx: &egui::Context, layer: LayerId) {
    ctx.graphics_mut(|g| {
        g.entry(layer).add(MARK_ART, Shape::Noop);
    });
}

/// Imágenes de la interfaz que siguen el tema (por su nombre al cargarlas).
const ICONS: &[&str] = &["p5_logo", "p5_logo_primera", "p5_logo_zw", "p5_medallas", "p5_sagas", "p5_plataformas"];

/// Repinta con el tema lo que sale en cada fotograma (justo antes de dibujarlo).
#[derive(Default)]
pub struct Plugin {
    icons: std::collections::HashMap<TextureId, bool>,
}

impl egui::plugin::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "tema"
    }
    fn output_hook(&mut self, ctx: &egui::Context, out: &mut egui::FullOutput) {
        let Some(p) = *CUR.lock().unwrap() else { return };
        let art = art_pal(&p);
        let mut m = Map { p: &p, art: &art, in_art: false };
        let mut inside = false;
        let tm = ctx.tex_manager();
        let icons = &mut self.icons;
        let mut icon = |id: TextureId| *icons.entry(id).or_insert_with(|| tm.read().meta(id).is_some_and(|x| ICONS.contains(&x.name.as_str())));
        for cs in &mut out.shapes {
            if cs.clip_rect == MARK {
                inside = !inside;
                continue;
            }
            if cs.clip_rect == MARK_ART {
                m.in_art = !m.in_art;
                continue;
            }
            if !inside {
                shape(&mut cs.shape, &m, &mut icon);
            }
        }
    }
}

/// Color de fondo de la ventana con el tema (para el borrado entre fotogramas).
pub fn clear(c: [f32; 4]) -> [f32; 4] {
    let Some(p) = *CUR.lock().unwrap() else { return c };
    let col = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    let m = map_fill(&p, col);
    [m.r() as f32 / 255.0, m.g() as f32 / 255.0, m.b() as f32 / 255.0, c[3]]
}

// ---------------------------------------------------------------- selector

use super::{Lienzo, bc, bcb, hover_own, mono, sfx, text, B, G4, N};
use egui::ecolor::HsvaGamma;
use egui::{Align2, Key, Pos2, Rect, pos2};

pub enum Out {
    /// Guardar este tema (id para el perfil).
    Save(String),
    Cancel,
}

/// Panel de colores (a la derecha, para ver detrás toda la app con el tema mientras se elige).
pub struct Selector {
    /// 0..TEMAS.len() = uno de la lista; TEMAS.len() = el tuyo.
    pub sel: usize,
    custom: [HsvaGamma; 3],
    /// Qué color del tuyo se edita: 0 fondo, 1 tinta, 2 acento.
    edit: usize,
}

fn hsv(c: [u8; 3]) -> HsvaGamma {
    HsvaGamma::from(Color32::from_rgb(c[0], c[1], c[2]))
}

fn rgb(h: HsvaGamma) -> [u8; 3] {
    let c = Color32::from(h);
    [c.r(), c.g(), c.b()]
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

impl Selector {
    pub fn new(saved: &str) -> Self {
        let pal = colors_of(saved);
        let sel = if saved.starts_with("custom:") { TEMAS.len() } else { TEMAS.iter().position(|t| t.id == saved).unwrap_or(0) };
        Self { sel, custom: pal.map(hsv), edit: 0 }
    }

    fn colors(&self) -> Pal {
        match TEMAS.get(self.sel) {
            Some(t) => t.pal,
            None => self.custom.map(rgb),
        }
    }

    fn id(&self) -> String {
        match TEMAS.get(self.sel) {
            Some(t) => t.id.to_string(),
            None => format!("custom:{}:{}:{}", to_hex(rgb(self.custom[0])), to_hex(rgb(self.custom[1])), to_hex(rgb(self.custom[2]))),
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, en: bool) -> Option<Out> {
        let tx = |es: &'static str, e: &'static str| if en { e } else { es };
        let mut out = None;
        let n = TEMAS.len() + 1;
        // teclado / mando: flechas por la cuadrícula (3 columnas), Enter guarda, Esc cancela
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
        let mv = k(Key::ArrowRight) - k(Key::ArrowLeft) + 3 * (k(Key::ArrowDown) - k(Key::ArrowUp));
        if mv != 0 {
            self.sel = (self.sel as isize + mv).clamp(0, n as isize - 1) as usize;
            sfx::nav("mover");
        }
        if k(Key::Enter) > 0 {
            out = Some(Out::Save(self.id()));
        }
        if k(Key::Escape) + k(Key::Backspace) > 0 {
            out = Some(Out::Cancel);
        }
        let screen = ctx.content_rect();
        let l = Lienzo::fit(screen);
        let id = egui::Id::new("p5_tema_selector");
        let layer = LayerId::new(egui::Order::Foreground, id);
        mark(ctx, layer);
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter().clone();
            let (x0, y0, w, h) = (1112.0, 112.0, 740.0, 900.0);
            p.rect_filled(l.r(x0 + 16.0, y0 + 16.0, w, h), 0.0, Color32::from_black_alpha(160));
            p.rect_filled(l.r(x0, y0, w, h), 0.0, N);
            p.rect_stroke(l.r(x0, y0, w, h), 0.0, l.stroke(4.0, B), egui::StrokeKind::Inside);
            // (mientras está abierto, los clics no llegan a lo de detrás)
            let _ = ui.interact(screen, id.with("bloqueo"), egui::Sense::click_and_drag());
            text(&p, &l, x0 + 40.0, y0 + 62.0, Align2::LEFT_CENTER, tx("COLORES", "COLOURS"), bc(), 58.0, 0.0, B);
            text(&p, &l, x0 + 42.0, y0 + 108.0, Align2::LEFT_CENTER, tx("// ELIGE UN TEMA O HAZ EL TUYO · DETRÁS SE VE CÓMO QUEDA", "// PICK A THEME OR MAKE YOUR OWN · SEE IT BEHIND"), mono(), 13.0, 3.0, G4);
            // ---- tarjetas
            let (cw, ch, gap) = (206.0, 92.0, 14.0);
            for i in 0..n {
                let (col, row) = ((i % 3) as f32, (i / 3) as f32);
                let r = l.r(x0 + 40.0 + col * (cw + gap), y0 + 140.0 + row * (ch + gap), cw, ch);
                let (pal, name) = match TEMAS.get(i) {
                    Some(t) => (t.pal, if en { t.en } else { t.es }),
                    None => (self.custom.map(rgb), tx("EL TUYO", "YOURS")),
                };
                let [bg, ink, acc] = pal;
                p.rect_filled(r, 0.0, c32(bg));
                let bar = Rect::from_min_size(r.left_bottom() + l.v(14.0, -30.0), l.v(cw * 0.42, 14.0));
                p.add(Shape::convex_polygon(super::skew_quad(bar, -12.0).to_vec(), c32(acc), egui::Stroke::NONE));
                p.circle_filled(r.right_bottom() + l.v(-26.0, -24.0), l.s(9.0), map_fill(&pal, Color32::from_gray(0x77)));
                p.text(r.left_top() + l.v(14.0, 12.0), Align2::LEFT_TOP, name, l.font(bcb(), 26.0), c32(ink));
                let on = i == self.sel;
                if on {
                    p.rect_stroke(r.expand(l.s(3.0)), 0.0, l.stroke(4.0, B), egui::StrokeKind::Outside);
                } else {
                    p.rect_stroke(r, 0.0, l.stroke(1.5, Color32::from_rgb(0x3A, 0x3A, 0x40)), egui::StrokeKind::Inside);
                }
                let resp = ui.interact(r, id.with(("t", i)), egui::Sense::click());
                hover_own(&resp);
                if resp.clicked() && !on {
                    self.sel = i;
                    sfx::play("interruptor");
                }
                if resp.double_clicked() {
                    out = Some(Out::Save(self.id()));
                }
            }
            // ---- el tuyo: fondo y tinta
            let yc = y0 + 140.0 + 4.0 * (ch + gap) + 6.0;
            text(&p, &l, x0 + 40.0, yc + 10.0, Align2::LEFT_CENTER, tx("EL TUYO", "YOURS"), bcb(), 22.0, 0.0, B);
            for k_ in 0..3 {
                let r = l.r(x0 + 40.0 + k_ as f32 * 222.0, yc + 30.0, 210.0, 54.0);
                let c = rgb(self.custom[k_]);
                let on = self.sel == TEMAS.len() && self.edit == k_;
                p.rect_filled(r, 0.0, Color32::from_rgb(0x15, 0x15, 0x18));
                p.rect_filled(Rect::from_min_size(r.min + l.v(8.0, 8.0), l.v(38.0, 38.0)), 0.0, c32(c));
                p.rect_stroke(Rect::from_min_size(r.min + l.v(8.0, 8.0), l.v(38.0, 38.0)), 0.0, l.stroke(1.5, G4), egui::StrokeKind::Inside);
                let lab = [tx("FONDO", "BACKGROUND"), tx("TEXTO", "TEXT"), tx("ACENTO", "ACCENT")][k_];
                p.text(r.left_center() + l.v(56.0, -9.0), Align2::LEFT_CENTER, lab, l.font(bcb(), 20.0), B);
                p.text(r.left_center() + l.v(56.0, 12.0), Align2::LEFT_CENTER, format!("#{}", to_hex(c)), l.font(mono(), 13.0), G4);
                p.rect_stroke(r, 0.0, l.stroke(if on { 4.0 } else { 1.5 }, if on { B } else { Color32::from_rgb(0x3A, 0x3A, 0x40) }), egui::StrokeKind::Inside);
                let resp = ui.interact(r, id.with(("c", k_)), egui::Sense::click());
                hover_own(&resp);
                if resp.clicked() {
                    if self.sel < TEMAS.len() {
                        // (se parte del tema que se estaba mirando)
                        let t = &TEMAS[self.sel];
                        self.custom = t.pal.map(hsv);
                    }
                    self.sel = TEMAS.len();
                    self.edit = k_;
                    sfx::play("interruptor");
                }
            }
            // ---- selector: saturación/brillo y tono
            let sq = l.r(x0 + 40.0, yc + 100.0, 570.0, 130.0);
            let hb = l.r(x0 + 630.0, yc + 100.0, 50.0, 130.0);
            let cur = self.custom[self.edit];
            let steps = 24;
            let mut m = egui::Mesh::default();
            for j in 0..=steps {
                for i in 0..=steps {
                    let (s, v) = (i as f32 / steps as f32, 1.0 - j as f32 / steps as f32);
                    let c = Color32::from(HsvaGamma { h: cur.h, s, v, a: 1.0 });
                    m.colored_vertex(pos2(sq.left() + sq.width() * s, sq.top() + sq.height() * (1.0 - v)), c);
                }
            }
            let row = (steps + 1) as u32;
            for j in 0..steps as u32 {
                for i in 0..steps as u32 {
                    let a = j * row + i;
                    m.add_triangle(a, a + 1, a + row);
                    m.add_triangle(a + 1, a + row + 1, a + row);
                }
            }
            p.add(Shape::mesh(m));
            let mut hm = egui::Mesh::default();
            for j in 0..=36 {
                let t = j as f32 / 36.0;
                let c = Color32::from(HsvaGamma { h: t, s: 1.0, v: 1.0, a: 1.0 });
                let y = hb.top() + hb.height() * t;
                hm.colored_vertex(pos2(hb.left(), y), c);
                hm.colored_vertex(pos2(hb.right(), y), c);
                if j > 0 {
                    let b = (j as u32 - 1) * 2;
                    hm.add_triangle(b, b + 1, b + 2);
                    hm.add_triangle(b + 1, b + 3, b + 2);
                }
            }
            p.add(Shape::mesh(hm));
            let dot = pos2(sq.left() + sq.width() * cur.s, sq.top() + sq.height() * (1.0 - cur.v));
            p.circle_stroke(dot, l.s(9.0), l.stroke(3.0, Color32::WHITE));
            p.circle_stroke(dot, l.s(12.0), l.stroke(2.0, Color32::BLACK));
            let hy = hb.top() + hb.height() * cur.h;
            p.rect_stroke(Rect::from_min_max(pos2(hb.left() - l.s(4.0), hy - l.s(4.0)), pos2(hb.right() + l.s(4.0), hy + l.s(4.0))), 0.0, l.stroke(3.0, Color32::WHITE), egui::StrokeKind::Outside);
            let take = |r: Rect, key: &str| -> Option<Pos2> {
                let resp = ui.interact(r, id.with(key), egui::Sense::click_and_drag());
                hover_own(&resp);
                if resp.dragged() || resp.clicked() { resp.interact_pointer_pos() } else { None }
            };
            if let Some(pt) = take(sq, "sv") {
                self.start_custom();
                let c = &mut self.custom[self.edit];
                c.s = ((pt.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
                c.v = (1.0 - (pt.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
            }
            if let Some(pt) = take(hb, "h") {
                self.start_custom();
                self.custom[self.edit].h = ((pt.y - hb.top()) / hb.height()).clamp(0.0, 0.999);
            }
            // ---- botones
            let yb = y0 + h - 70.0;
            let cancel = l.r(x0 + 40.0, yb, 300.0, 46.0);
            let save = l.r(x0 + w - 360.0, yb, 320.0, 46.0);
            p.rect_stroke(cancel, 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
            p.text(cancel.center(), Align2::CENTER_CENTER, tx("CANCELAR · ESC", "CANCEL · ESC"), l.font(bcb(), 22.0), B);
            p.add(Shape::convex_polygon(super::skew_quad(save, -8.0).to_vec(), B, egui::Stroke::NONE));
            p.text(save.center(), Align2::CENTER_CENTER, tx("GUARDAR · ENTER", "SAVE · ENTER"), l.font(bcb(), 22.0), N);
            let rc = ui.interact(cancel, id.with("cancel"), egui::Sense::click());
            hover_own(&rc);
            if rc.clicked() {
                out = Some(Out::Cancel);
            }
            let rs = ui.interact(save, id.with("save"), egui::Sense::click());
            hover_own(&rs);
            if rs.clicked() {
                out = Some(Out::Save(self.id()));
            }
        });
        mark(ctx, layer);
        preview(self.colors());
        out
    }

    /// Al tocar el selector de color, se pasa a «el tuyo» (partiendo del tema que se miraba).
    fn start_custom(&mut self) {
        if self.sel < TEMAS.len() {
            let t = &TEMAS[self.sel];
            self.custom = t.pal.map(hsv);
            self.sel = TEMAS.len();
        }
    }
}
