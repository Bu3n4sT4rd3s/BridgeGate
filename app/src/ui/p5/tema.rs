//! Temas de color. Toda la interfaz se dibuja en blanco y negro (con grises); al final de cada
//! fotograma, si hay un tema, cada gris se cambia por el color de su papel: fondo, paneles,
//! resaltado, bordes, texto (principal, secundario y sobre resaltado), Bit, medallas e iconos, y
//! logo. Un tema «en conjunto» son 3 colores (fondo, texto, acento) de los que salen los 10; «por
//! partes» se cambia cualquiera de ellos por separado. Las imágenes (carátulas, fotos, banners) y
//! lo que ya tiene color propio no se tocan, ni el selector de color (enseña los colores de verdad).
//!
//! En el perfil: "<base>" o "<base>|<n>=RRGGBB,<n>=RRGGBB…", donde base es un id de `TEMAS` o
//! "custom:FONDO:TEXTO:ACENTO", y n el número de la parte (ver `PARTES`).

use eframe::egui;
use egui::{Color32, LayerId, Shape, TextureId};
use std::sync::{Arc, Mutex};

type Rgb = [u8; 3];
/// Fondo, texto y acento.
pub type Base = [Rgb; 3];

pub struct Tema {
    pub id: &'static str,
    pub es: &'static str,
    pub en: &'static str,
    pub pal: Base,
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

/// Las partes que se pueden cambiar por separado (es, en).
pub const PARTES: [(&str, &str); 10] = [
    ("FONDO", "BACKGROUND"),
    ("PANELES Y RAYAS", "PANELS & STRIPES"),
    ("RESALTADO", "HIGHLIGHT"),
    ("BORDES Y LÍNEAS", "BORDERS & LINES"),
    ("TEXTO", "TEXT"),
    ("TEXTO SECUNDARIO", "SECONDARY TEXT"),
    ("TEXTO SOBRE RESALTADO", "TEXT ON HIGHLIGHT"),
    ("BIT", "BIT"),
    ("MEDALLAS E ICONOS", "BADGES & ICONS"),
    ("LOGO", "LOGO"),
];
const FONDO: usize = 0;
const PANEL: usize = 1;
const RESALTE: usize = 2;
const BORDE: usize = 3;
const TEXTO: usize = 4;
const TEXTO2: usize = 5;
const TEXTO_SOBRE: usize = 6;
const BIT: usize = 7;
const ICONOS: usize = 8;
const LOGO: usize = 9;

/// Los 10 colores.
pub type Full = [Rgb; 10];

/// Colores del tema puesto; None = el de siempre.
static CUR: Mutex<Option<Full>> = Mutex::new(None);

pub fn hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

pub fn to_hex(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

fn lum(c: Rgb) -> f32 {
    (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8)
}

/// Los 10 colores que salen de un tema en conjunto.
pub fn derive(b: &Base) -> Full {
    let [bg, ink, acc] = *b;
    let light = if lum(bg) <= lum(ink) { ink } else { bg };
    // (los dibujos e iconos no se invierten: lo claro va al acento si es claro; si no, a lo claro)
    let art = if lum(acc) >= 0.3 { acc } else { light };
    [bg, mix(mix(bg, ink, 0.55), acc, 0.15), acc, acc, ink, mix(bg, ink, 0.48), bg, art, art, art]
}

/// Lo guardado: (base, cambios por parte).
pub fn parse(id: &str) -> (Base, [Option<Rgb>; 10]) {
    let (base, rest) = id.split_once('|').unwrap_or((id, ""));
    let mut ov = [None; 10];
    for kv in rest.split(',') {
        if let Some((k, v)) = kv.split_once('=') {
            if let (Ok(k), Some(c)) = (k.trim().parse::<usize>(), hex(v)) {
                if k < 10 {
                    ov[k] = Some(c);
                }
            }
        }
    }
    (base_of(base), ov)
}

fn base_of(id: &str) -> Base {
    if let Some(rest) = id.strip_prefix("custom:") {
        let v: Vec<Rgb> = rest.split(':').filter_map(hex).collect();
        if v.len() >= 2 {
            return [v[0], v[1], *v.get(2).unwrap_or(&v[1])];
        }
    }
    TEMAS.iter().find(|t| t.id == id).unwrap_or(&TEMAS[0]).pal
}

/// Los 10 colores de lo guardado.
pub fn full_of(id: &str) -> Full {
    let (b, ov) = parse(id);
    let mut f = derive(&b);
    for (i, o) in ov.iter().enumerate() {
        if let Some(c) = o {
            f[i] = *c;
        }
    }
    f
}

/// Pone el tema guardado; el de siempre = sin repintar nada.
pub fn set(id: &str) {
    preview(full_of(id));
}

/// Pone unos colores sin guardarlos (vista previa mientras se eligen).
pub fn preview(f: Full) {
    *CUR.lock().unwrap() = if f == derive(&TEMAS[0].pal) { None } else { Some(f) };
}

/// (t = 0 negro de la interfaz … 1 su blanco, y alfa) de un gris; None si tiene color propio.
fn grey(c: Color32) -> Option<(f32, u8)> {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 0 {
        return None;
    }
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn > 18 {
        return None; // con color propio (verde de «en línea», color del perfil…)
    }
    let lum = (r as f32 + g as f32 + b as f32) / 3.0;
    Some((((lum - 11.0) / (241.0 - 11.0)).clamp(0.0, 1.0), a))
}

/// Rampa de 3 colores: t = 0 → a, t = k → b, t = 1 → c.
fn ramp(a: Rgb, b: Rgb, c: Rgb, k: f32, col: Color32) -> Color32 {
    let Some((t, al)) = grey(col) else { return col };
    let v = if t <= k { mix(a, b, t / k) } else { mix(b, c, (t - k) / (1.0 - k)) };
    Color32::from_rgba_unmultiplied(v[0], v[1], v[2], al)
}

/// Tinte de un icono (se multiplica por la imagen): el blanco pasa a `c`.
fn tint(c: Rgb, col: Color32) -> Color32 {
    let Some((t, a)) = grey(col) else { return col };
    Color32::from_rgba_unmultiplied((c[0] as f32 * t) as u8, (c[1] as f32 * t) as u8, (c[2] as f32 * t) as u8, a)
}

/// Color de relleno con el tema puesto.
pub fn map_fill(f: &Full, c: Color32) -> Color32 {
    ramp(f[FONDO], f[PANEL], f[RESALTE], 0.62, c)
}

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Normal,
    Bit,
}

struct Map<'a> {
    f: &'a Full,
    modo: Modo,
    bit_dark: Rgb,
    bit_mid: Rgb,
}

impl Map<'_> {
    fn fill(&self, c: Color32) -> Color32 {
        match self.modo {
            Modo::Normal => map_fill(self.f, c),
            Modo::Bit => ramp(self.bit_dark, self.bit_mid, self.f[BIT], 0.62, c),
        }
    }
    fn line(&self, c: Color32) -> Color32 {
        match self.modo {
            Modo::Normal => ramp(self.f[FONDO], self.f[PANEL], self.f[BORDE], 0.62, c),
            Modo::Bit => self.fill(c),
        }
    }
    fn text(&self, c: Color32) -> Color32 {
        ramp(self.f[TEXTO_SOBRE], self.f[TEXTO2], self.f[TEXTO], 0.48, c)
    }
    fn stroke(&self, s: &mut egui::Stroke) {
        s.color = self.line(s.color);
    }
    fn path_stroke(&self, s: &mut egui::epaint::PathStroke) {
        if let egui::epaint::ColorMode::Solid(c) = &mut s.color {
            *c = self.line(*c);
        }
    }
}

/// Qué es una imagen: carátula o foto (no se toca), icono o logo.
#[derive(Clone, Copy, PartialEq)]
enum Img {
    Foto,
    Icono,
    Logo,
}

fn shape(s: &mut Shape, m: &Map, img: &mut impl FnMut(TextureId) -> Img) {
    match s {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(|s| shape(s, m, img)),
        Shape::Circle(c) => {
            c.fill = m.fill(c.fill);
            m.stroke(&mut c.stroke);
        }
        Shape::Ellipse(e) => {
            e.fill = m.fill(e.fill);
            m.stroke(&mut e.stroke);
        }
        Shape::LineSegment { stroke: st, .. } => m.stroke(st),
        Shape::Path(p) => {
            p.fill = m.fill(p.fill);
            m.path_stroke(&mut p.stroke);
        }
        Shape::Band(b) => {
            b.fill = m.fill(b.fill);
            m.stroke(&mut b.stroke);
        }
        Shape::Rect(r) => {
            if let Some(tid) = r.brush.as_ref().map(|b| b.fill_texture_id).filter(|t| *t != TextureId::default()) {
                match img(tid) {
                    Img::Foto => {}
                    Img::Icono => r.fill = tint(m.f[ICONOS], r.fill),
                    Img::Logo => r.fill = tint(m.f[LOGO], r.fill),
                }
                return;
            }
            r.fill = m.fill(r.fill);
            m.stroke(&mut r.stroke);
        }
        Shape::Text(t) => {
            t.fallback_color = m.text(t.fallback_color);
            if let Some(c) = &mut t.override_text_color {
                *c = m.text(*c);
            }
            t.underline.color = m.text(t.underline.color);
            let g = Arc::make_mut(&mut t.galley);
            for row in &mut g.rows {
                let row = Arc::make_mut(&mut row.row);
                for v in &mut row.visuals.mesh.vertices {
                    v.color = m.text(v.color);
                }
            }
        }
        Shape::Mesh(me) => {
            if me.texture_id != TextureId::default() {
                let c = match img(me.texture_id) {
                    Img::Foto => return,
                    Img::Icono => m.f[ICONOS],
                    Img::Logo => m.f[LOGO],
                };
                for v in &mut Arc::make_mut(me).vertices {
                    v.color = tint(c, v.color);
                }
                return;
            }
            for v in &mut Arc::make_mut(me).vertices {
                v.color = m.fill(v.color);
            }
        }
        Shape::QuadraticBezier(b) => {
            b.fill = m.fill(b.fill);
            m.path_stroke(&mut b.stroke);
        }
        Shape::CubicBezier(b) => {
            b.fill = m.fill(b.fill);
            m.path_stroke(&mut b.stroke);
        }
    }
}

/// Rectángulos de recorte imposibles que marcan dónde empieza y acaba lo que no se repinta
/// (el selector) y Bit.
const MARK: egui::Rect = egui::Rect { min: egui::pos2(-98765.0, -98765.0), max: egui::pos2(-98764.0, -98764.0) };
const MARK_ART: egui::Rect = egui::Rect { min: egui::pos2(-98763.0, -98763.0), max: egui::pos2(-98762.0, -98762.0) };

/// Marca el principio o el final de lo que no se repinta (en su capa).
pub fn mark(ctx: &egui::Context, layer: LayerId) {
    ctx.graphics_mut(|g| {
        g.entry(layer).add(MARK, Shape::Noop);
    });
}

/// Marca el principio o el final de Bit (toma su color).
pub fn mark_art(ctx: &egui::Context, layer: LayerId) {
    ctx.graphics_mut(|g| {
        g.entry(layer).add(MARK_ART, Shape::Noop);
    });
}

/// Imágenes de la interfaz que siguen el tema (por su nombre al cargarlas).
const LOGOS: &[&str] = &["p5_logo", "p5_logo_primera", "p5_logo_zw"];
const ICONOS_TEX: &[&str] = &["p5_medallas", "p5_sagas", "p5_plataformas"];

/// Repinta con el tema lo que sale en cada fotograma (justo antes de dibujarlo).
#[derive(Default)]
pub struct Plugin {
    imgs: std::collections::HashMap<TextureId, Img>,
}

impl egui::plugin::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "tema"
    }
    fn output_hook(&mut self, ctx: &egui::Context, out: &mut egui::FullOutput) {
        let Some(f) = *CUR.lock().unwrap() else { return };
        let dark = if lum(f[FONDO]) <= lum(f[TEXTO]) { f[FONDO] } else { f[TEXTO] };
        let mut m = Map { f: &f, modo: Modo::Normal, bit_dark: dark, bit_mid: mix(dark, f[BIT], 0.45) };
        let mut inside = false;
        let tm = ctx.tex_manager();
        let imgs = &mut self.imgs;
        let mut img = |id: TextureId| {
            *imgs.entry(id).or_insert_with(|| {
                let tm = tm.read();
                let name = tm.meta(id).map(|x| x.name.as_str()).unwrap_or("");
                if LOGOS.contains(&name) {
                    Img::Logo
                } else if ICONOS_TEX.contains(&name) {
                    Img::Icono
                } else {
                    Img::Foto
                }
            })
        };
        for cs in &mut out.shapes {
            if cs.clip_rect == MARK {
                inside = !inside;
                continue;
            }
            if cs.clip_rect == MARK_ART {
                m.modo = if m.modo == Modo::Bit { Modo::Normal } else { Modo::Bit };
                continue;
            }
            if !inside {
                shape(&mut cs.shape, &m, &mut img);
            }
        }
    }
}

/// Color de fondo de la ventana con el tema (para el borrado entre fotogramas).
pub fn clear(c: [f32; 4]) -> [f32; 4] {
    let Some(f) = *CUR.lock().unwrap() else { return c };
    let col = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    let m = map_fill(&f, col);
    [m.r() as f32 / 255.0, m.g() as f32 / 255.0, m.b() as f32 / 255.0, c[3]]
}

/// Nombre del tema guardado (para enseñarlo en Ajustes); «+» si tiene partes cambiadas.
pub fn name_of(id: &str, en: bool) -> String {
    let (base, rest) = id.split_once('|').unwrap_or((id, ""));
    let n = match TEMAS.iter().find(|t| t.id == base) {
        Some(t) => if en { t.en } else { t.es },
        None => if en { "YOURS" } else { "EL TUYO" },
    };
    if rest.is_empty() { n.to_string() } else { format!("{n} +") }
}

// ---------------------------------------------------------------- selector

use super::{Lienzo, bc, bcb, hover_own, mono, sfx, text, B, G4, N};
use egui::ecolor::HsvaGamma;
use egui::{Align2, Key, Pos2, Rect, pos2};

/// Qué se puede ver detrás del panel mientras se eligen los colores (es, en).
pub const VISTAS: [(&str, &str); 8] = [
    ("AJUSTES", "SETTINGS"),
    ("INICIO", "HOME"),
    ("BIBLIOTECA", "LIBRARY"),
    ("PERFIL", "PROFILE"),
    ("AMIGOS", "FRIENDS"),
    ("AVISOS", "NOTICES"),
    ("OVERLAY", "OVERLAY"),
    ("NOTIFICACIONES", "POP-UPS"),
];

pub enum Out {
    /// Guardar este tema (lo que va al perfil).
    Save(String),
    Cancel,
}

/// Panel de colores (a la derecha, para ver detrás toda la app con el tema mientras se elige).
pub struct Selector {
    /// false = en conjunto; true = por partes.
    partes: bool,
    /// 0..TEMAS.len() = uno de la lista; TEMAS.len() = el tuyo.
    pub sel: usize,
    /// El tuyo en conjunto: fondo, texto, acento.
    custom: [HsvaGamma; 3],
    /// Qué color del tuyo se edita (en conjunto).
    edit: usize,
    /// Cambios por parte (encima del tema).
    ov: [Option<HsvaGamma>; 10],
    /// Qué parte se edita (por partes).
    part: usize,
    /// Qué se ve detrás (`VISTAS`).
    pub vista: usize,
    /// Panel a la izquierda (para ver lo de la derecha).
    left: bool,
    /// Panel escondido (para verlo todo).
    hidden: bool,
}

fn hsv(c: Rgb) -> HsvaGamma {
    HsvaGamma::from(Color32::from_rgb(c[0], c[1], c[2]))
}

fn rgb(h: HsvaGamma) -> Rgb {
    let c = Color32::from(h);
    [c.r(), c.g(), c.b()]
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

const GRIS: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x40);

impl Selector {
    pub fn new(saved: &str) -> Self {
        let (base, ov) = parse(saved);
        let b = saved.split('|').next().unwrap_or("");
        let sel = if b.starts_with("custom:") { TEMAS.len() } else { TEMAS.iter().position(|t| t.id == b).unwrap_or(0) };
        let partes = ov.iter().any(Option::is_some);
        Self { partes, sel, custom: base.map(hsv), edit: 0, ov: ov.map(|o| o.map(hsv)), part: 0, vista: 0, left: false, hidden: false }
    }

    fn base(&self) -> Base {
        match TEMAS.get(self.sel) {
            Some(t) => t.pal,
            None => self.custom.map(rgb),
        }
    }

    fn full(&self) -> Full {
        let mut f = derive(&self.base());
        for (i, o) in self.ov.iter().enumerate() {
            if let Some(h) = o {
                f[i] = rgb(*h);
            }
        }
        f
    }

    fn id(&self) -> String {
        let base = match TEMAS.get(self.sel) {
            Some(t) => t.id.to_string(),
            None => format!("custom:{}:{}:{}", to_hex(rgb(self.custom[0])), to_hex(rgb(self.custom[1])), to_hex(rgb(self.custom[2]))),
        };
        let ov: Vec<String> = self.ov.iter().enumerate().filter_map(|(i, o)| o.map(|h| format!("{i}={}", to_hex(rgb(h))))).collect();
        if ov.is_empty() { base } else { format!("{base}|{}", ov.join(",")) }
    }

    /// El color que edita el selector ahora (lo crea si hace falta).
    fn editing(&mut self) -> &mut HsvaGamma {
        if self.partes {
            let f = self.full();
            let p = self.part;
            self.ov[p].get_or_insert_with(|| hsv(f[p]))
        } else {
            if self.sel < TEMAS.len() {
                // (se parte del tema que se estaba mirando)
                self.custom = TEMAS[self.sel].pal.map(hsv);
                self.sel = TEMAS.len();
            }
            &mut self.custom[self.edit]
        }
    }

    fn set_vista(&mut self, v: usize) {
        if v != self.vista {
            self.vista = v;
            // (el overlay y los avisos emergentes salen a la derecha: el panel se aparta)
            self.left = v >= 6;
            sfx::play("interruptor");
        }
    }

    fn editing_now(&self) -> HsvaGamma {
        if self.partes {
            self.ov[self.part].unwrap_or_else(|| hsv(self.full()[self.part]))
        } else {
            match TEMAS.get(self.sel) {
                Some(t) => hsv(t.pal[self.edit]),
                None => self.custom[self.edit],
            }
        }
    }

    pub fn ui(&mut self, ctx: &egui::Context, en: bool) -> Option<Out> {
        let tx = |es: &'static str, e: &'static str| if en { e } else { es };
        let mut out = None;
        // teclado / mando: flechas por la cuadrícula, Q/E cambia de modo, Tab lo de detrás, P el lado
        // del panel, H lo esconde, Enter guarda, Esc cancela
        let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
        let screen = ctx.content_rect();
        let l = Lienzo::fit(screen);
        let id = egui::Id::new("p5_tema_selector");
        let layer = LayerId::new(egui::Order::Foreground, id);
        if self.hidden {
            mark(ctx, layer);
            let mut show = k(Key::H) + k(Key::Escape) + k(Key::Enter) > 0;
            egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
                ui.set_min_size(screen.size());
                let p = ui.painter().clone();
                let r = l.r(660.0, 1000.0, 600.0, 44.0);
                p.add(Shape::convex_polygon(super::skew_quad(r, -8.0).to_vec(), N, l.stroke(2.0, B)));
                p.text(r.center(), Align2::CENTER_CENTER, tx("COLORES · H O CLIC PARA VOLVER", "COLOURS · H OR CLICK TO GO BACK"), l.font(bcb(), 20.0), B);
                if ui.interact(screen, id.with("bloqueo"), egui::Sense::click()).clicked() {
                    show = true;
                }
            });
            mark(ctx, layer);
            if show {
                self.hidden = false;
                sfx::play("interruptor");
            }
            preview(self.full());
            return None;
        }
        if k(Key::Q) + k(Key::E) > 0 {
            self.partes = !self.partes;
            sfx::play("interruptor");
        }
        let shift = ctx.input(|i| i.modifiers.shift);
        if k(Key::Tab) > 0 {
            let n = VISTAS.len();
            self.set_vista(if shift { (self.vista + n - 1) % n } else { (self.vista + 1) % n });
        }
        if k(Key::P) > 0 {
            self.left = !self.left;
            sfx::play("interruptor");
        }
        if k(Key::H) > 0 {
            self.hidden = true;
            sfx::play("interruptor");
        }
        let (cols, n) = if self.partes { (2, 10) } else { (3, TEMAS.len() + 1) };
        let mv = k(Key::ArrowRight) - k(Key::ArrowLeft) + cols as isize * (k(Key::ArrowDown) - k(Key::ArrowUp));
        if mv != 0 {
            let cur = if self.partes { &mut self.part } else { &mut self.sel };
            *cur = (*cur as isize + mv).clamp(0, n as isize - 1) as usize;
            sfx::nav("mover");
        }
        if k(Key::Enter) > 0 {
            out = Some(Out::Save(self.id()));
        }
        if k(Key::Escape) + k(Key::Backspace) > 0 {
            out = Some(Out::Cancel);
        }
        if self.partes && k(Key::R) > 0 {
            self.ov[self.part] = None;
        }
        mark(ctx, layer);
        egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter().clone();
            // (más abajo que los botones de la ventana —minimizar, cerrar—, que quedaban encima de las pestañas)
            let (x0, y0, w, h) = (if self.left { 68.0 } else { 1112.0 }, 124.0, 740.0, 930.0);
            p.rect_filled(l.r(x0 + 16.0, y0 + 16.0, w, h), 0.0, Color32::from_black_alpha(160));
            p.rect_filled(l.r(x0, y0, w, h), 0.0, N);
            p.rect_stroke(l.r(x0, y0, w, h), 0.0, l.stroke(4.0, B), egui::StrokeKind::Inside);
            // (mientras está abierto, los clics no llegan a lo de detrás)
            let _ = ui.interact(screen, id.with("bloqueo"), egui::Sense::click_and_drag());
            text(&p, &l, x0 + 40.0, y0 + 56.0, Align2::LEFT_CENTER, tx("COLORES", "COLOURS"), bc(), 54.0, 0.0, B);
            // pestañas: en conjunto / por partes
            for (j, lab) in [tx("EN CONJUNTO", "ALL TOGETHER"), tx("POR PARTES", "PIECE BY PIECE")].iter().enumerate() {
                let r = l.r(x0 + 300.0 + j as f32 * 205.0, y0 + 34.0, 195.0, 44.0);
                let on = self.partes == (j == 1);
                if on {
                    p.add(Shape::convex_polygon(super::skew_quad(r, -8.0).to_vec(), B, egui::Stroke::NONE));
                } else {
                    p.rect_stroke(r, 0.0, l.stroke(1.5, GRIS), egui::StrokeKind::Inside);
                }
                p.text(r.center(), Align2::CENTER_CENTER, *lab, l.font(bcb(), 21.0), if on { N } else { G4 });
                let rr = ui.interact(r, id.with(("modo", j)), egui::Sense::click());
                hover_own(&rr);
                hover_mark(ui, &l, r, &rr);
                if rr.clicked() && !on {
                    self.partes = j == 1;
                    sfx::play("interruptor");
                }
            }
            let sub = if self.partes {
                tx("// UN COLOR PARA CADA COSA · R = COMO EL TEMA · Q/E CAMBIA DE MODO", "// ONE COLOUR FOR EACH THING · R = LIKE THE THEME · Q/E SWITCHES MODE")
            } else {
                tx("// ELIGE UN TEMA O HAZ EL TUYO · DETRÁS SE VE CÓMO QUEDA", "// PICK A THEME OR MAKE YOUR OWN · SEE IT BEHIND")
            };
            text(&p, &l, x0 + 42.0, y0 + 104.0, Align2::LEFT_CENTER, sub, mono(), 12.0, 2.5, G4);
            // ---- qué se ve detrás, lado del panel y esconderlo
            let yv = y0 + 124.0;
            text(&p, &l, x0 + 40.0, yv + 12.0, Align2::LEFT_CENTER, tx("VER DETRÁS · TAB", "SHOW BEHIND · TAB"), bcb(), 20.0, 0.0, B);
            for (j, lab) in [tx("CAMBIAR LADO · P", "SWITCH SIDE · P"), tx("ESCONDER · H", "HIDE · H")].iter().enumerate() {
                let r = l.r(x0 + 380.0 + j as f32 * 162.0, yv - 2.0, 154.0, 28.0);
                p.rect_stroke(r, 0.0, l.stroke(1.5, GRIS), egui::StrokeKind::Inside);
                p.text(r.center(), Align2::CENTER_CENTER, *lab, l.font(bcb(), 16.0), G4);
                let rr = ui.interact(r, id.with(("lado", j)), egui::Sense::click());
                hover_own(&rr);
                hover_mark(ui, &l, r, &rr);
                if rr.clicked() {
                    if j == 0 {
                        self.left = !self.left;
                    } else {
                        self.hidden = true;
                    }
                    sfx::play("interruptor");
                }
            }
            for (j, v) in VISTAS.iter().enumerate() {
                let r = l.r(x0 + 40.0 + (j % 4) as f32 * 166.0, yv + 34.0 + (j / 4) as f32 * 36.0, 158.0, 30.0);
                let on = j == self.vista;
                if on {
                    p.add(Shape::convex_polygon(super::skew_quad(r, -6.0).to_vec(), B, egui::Stroke::NONE));
                } else {
                    p.rect_stroke(r, 0.0, l.stroke(1.5, GRIS), egui::StrokeKind::Inside);
                }
                p.text(r.center(), Align2::CENTER_CENTER, if en { v.1 } else { v.0 }, l.font(bcb(), 17.0), if on { N } else { G4 });
                let rr = ui.interact(r, id.with(("vista", j)), egui::Sense::click());
                hover_own(&rr);
                hover_mark(ui, &l, r, &rr);
                if rr.clicked() {
                    self.set_vista(j);
                }
            }
            // (lo de abajo, como antes pero 110 más abajo)
            let (y0, h) = (y0 + 110.0, h - 110.0);
            let full = self.full();
            let yc;
            if !self.partes {
                // ---- tarjetas de temas
                let (cw, ch, gap) = (206.0, 84.0, 14.0);
                for i in 0..TEMAS.len() + 1 {
                    let (col, row) = ((i % 3) as f32, (i / 3) as f32);
                    let r = l.r(x0 + 40.0 + col * (cw + gap), y0 + 130.0 + row * (ch + gap), cw, ch);
                    let (base, name) = match TEMAS.get(i) {
                        Some(t) => (t.pal, if en { t.en } else { t.es }),
                        None => (self.custom.map(rgb), tx("EL TUYO", "YOURS")),
                    };
                    let f = derive(&base);
                    p.rect_filled(r, 0.0, c32(f[FONDO]));
                    let bar = Rect::from_min_size(r.left_bottom() + l.v(14.0, -30.0), l.v(cw * 0.42, 14.0));
                    p.add(Shape::convex_polygon(super::skew_quad(bar, -12.0).to_vec(), c32(f[RESALTE]), egui::Stroke::NONE));
                    p.circle_filled(r.right_bottom() + l.v(-26.0, -24.0), l.s(9.0), c32(f[PANEL]));
                    p.text(r.left_top() + l.v(14.0, 12.0), Align2::LEFT_TOP, name, l.font(bcb(), 26.0), c32(f[TEXTO]));
                    let on = i == self.sel;
                    if on {
                        p.rect_stroke(r.expand(l.s(3.0)), 0.0, l.stroke(4.0, B), egui::StrokeKind::Outside);
                    } else {
                        p.rect_stroke(r, 0.0, l.stroke(1.5, GRIS), egui::StrokeKind::Inside);
                    }
                    let resp = ui.interact(r, id.with(("t", i)), egui::Sense::click());
                    hover_own(&resp);
                    hover_mark(ui, &l, r, &resp);
                    if resp.clicked() && !on {
                        self.sel = i;
                        sfx::play("interruptor");
                    }
                    if resp.double_clicked() {
                        out = Some(Out::Save(self.id()));
                    }
                }
                yc = y0 + 130.0 + 4.0 * (ch + gap) + 6.0;
                // ---- el tuyo: fondo, texto y acento
                text(&p, &l, x0 + 40.0, yc + 10.0, Align2::LEFT_CENTER, tx("EL TUYO", "YOURS"), bcb(), 22.0, 0.0, B);
                for k_ in 0..3 {
                    let r = l.r(x0 + 40.0 + k_ as f32 * 222.0, yc + 30.0, 210.0, 54.0);
                    let c = match TEMAS.get(self.sel) {
                        Some(t) => t.pal[k_],
                        None => rgb(self.custom[k_]),
                    };
                    let on = self.sel == TEMAS.len() && self.edit == k_;
                    let lab = [tx("FONDO", "BACKGROUND"), tx("TEXTO", "TEXT"), tx("ACENTO", "ACCENT")][k_];
                    if swatch(ui, &p, &l, r, c, lab, on, id.with(("c", k_))) {
                        if self.sel < TEMAS.len() {
                            self.custom = TEMAS[self.sel].pal.map(hsv);
                        }
                        self.sel = TEMAS.len();
                        self.edit = k_;
                        sfx::play("interruptor");
                    }
                }
            } else {
                // ---- partes (2 columnas)
                let base = match TEMAS.get(self.sel) {
                    Some(t) => if en { t.en } else { t.es },
                    None => tx("EL TUYO", "YOURS"),
                };
                text(&p, &l, x0 + 40.0, y0 + 140.0, Align2::LEFT_CENTER, &format!("{} · {base}", tx("SOBRE EL TEMA", "ON THEME")), bcb(), 20.0, 0.0, G4);
                for i in 0..10 {
                    let (col, row) = ((i % 2) as f32, (i / 2) as f32);
                    let r = l.r(x0 + 40.0 + col * 334.0, y0 + 160.0 + row * 64.0, 322.0, 54.0);
                    let lab = if en { PARTES[i].1 } else { PARTES[i].0 };
                    let lab = if self.ov[i].is_some() { format!("{lab} *") } else { lab.to_string() };
                    if swatch(ui, &p, &l, r, full[i], &lab, i == self.part, id.with(("p", i))) {
                        self.part = i;
                        sfx::play("interruptor");
                    }
                }
                yc = y0 + 160.0 + 5.0 * 64.0 + 4.0;
                // este como el tema / todo como el tema
                let r1 = l.r(x0 + 40.0, yc + 10.0, 322.0, 40.0);
                let r2 = l.r(x0 + 374.0, yc + 10.0, 322.0, 40.0);
                for (r, lab, key) in [(r1, tx("ESTE COMO EL TEMA · R", "THIS ONE LIKE THEME · R"), "r1"), (r2, tx("TODO COMO EL TEMA", "ALL LIKE THE THEME"), "r2")] {
                    p.rect_stroke(r, 0.0, l.stroke(1.5, GRIS), egui::StrokeKind::Inside);
                    p.text(r.center(), Align2::CENTER_CENTER, lab, l.font(bcb(), 19.0), G4);
                    let rr = ui.interact(r, id.with(key), egui::Sense::click());
                    hover_own(&rr);
                    hover_mark(ui, &l, r, &rr);
                    if rr.clicked() {
                        if key == "r1" {
                            self.ov[self.part] = None;
                        } else {
                            self.ov = [None; 10];
                        }
                        sfx::play("interruptor");
                    }
                }
            }
            // ---- selector: saturación/brillo y tono
            let top = if self.partes { yc + 64.0 } else { yc + 100.0 };
            let hgt = (y0 + h - 100.0 - top).max(60.0);
            let sq = l.r(x0 + 40.0, top, 570.0, hgt);
            let hb = l.r(x0 + 630.0, top, 50.0, hgt);
            let cur = self.editing_now();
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
                let c = self.editing();
                c.s = ((pt.x - sq.left()) / sq.width()).clamp(0.0, 1.0);
                c.v = (1.0 - (pt.y - sq.top()) / sq.height()).clamp(0.0, 1.0);
            }
            if let Some(pt) = take(hb, "h") {
                self.editing().h = ((pt.y - hb.top()) / hb.height()).clamp(0.0, 0.999);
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
            hover_mark(ui, &l, cancel, &rc);
            if rc.clicked() {
                out = Some(Out::Cancel);
            }
            let rs = ui.interact(save, id.with("save"), egui::Sense::click());
            hover_own(&rs);
            hover_mark(ui, &l, save, &rs);
            if rs.clicked() {
                out = Some(Out::Save(self.id()));
            }
        });
        mark(ctx, layer);
        preview(self.full());
        out
    }
}

/// Muestra de color con su nombre y su código; devuelve si se ha pulsado.
#[allow(clippy::too_many_arguments)]
fn swatch(ui: &egui::Ui, p: &egui::Painter, l: &Lienzo, r: Rect, c: Rgb, lab: &str, on: bool, id: egui::Id) -> bool {
    p.rect_filled(r, 0.0, Color32::from_rgb(0x15, 0x15, 0x18));
    let sw = Rect::from_min_size(r.min + l.v(8.0, 8.0), l.v(38.0, 38.0));
    p.rect_filled(sw, 0.0, c32(c));
    p.rect_stroke(sw, 0.0, l.stroke(1.5, G4), egui::StrokeKind::Inside);
    p.text(r.left_center() + l.v(56.0, -9.0), Align2::LEFT_CENTER, lab, l.font(bcb(), 19.0), B);
    p.text(r.left_center() + l.v(56.0, 12.0), Align2::LEFT_CENTER, format!("#{}", to_hex(c)), l.font(mono(), 12.0), G4);
    p.rect_stroke(r, 0.0, l.stroke(if on { 4.0 } else { 1.5 }, if on { B } else { GRIS }), egui::StrokeKind::Inside);
    let resp = ui.interact(r, id, egui::Sense::click());
    hover_own(&resp);
    hover_mark(ui, &l, r, &resp);
    resp.clicked()
}

/// Con el ratón encima: marco del color del texto (antes no se veía qué se iba a pulsar).
fn hover_mark(ui: &egui::Ui, l: &Lienzo, r: Rect, resp: &egui::Response) {
    if resp.hovered() {
        ui.painter().rect_stroke(r.expand(l.s(3.0)), 0.0, l.stroke(2.5, B), egui::StrokeKind::Outside);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}
