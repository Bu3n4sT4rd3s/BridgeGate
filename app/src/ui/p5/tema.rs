//! Temas de color. Toda la interfaz se dibuja en blanco y negro (con grises); al final de cada
//! fotograma, si hay un tema, cada gris se cambia por su punto entre el color de fondo y el de
//! tinta del tema. Las imágenes (carátulas, fotos, banners) y lo que ya tiene color propio no se
//! tocan. El selector de color se dibuja en su propia capa, que tampoco se toca (enseña los colores
//! de verdad).

use eframe::egui;
use egui::{Color32, LayerId, Shape, TextureId};
use std::sync::{Arc, Mutex};

pub struct Tema {
    pub id: &'static str,
    pub es: &'static str,
    pub en: &'static str,
    pub bg: [u8; 3],
    pub ink: [u8; 3],
}

/// El primero es el de siempre (sin cambios).
pub const TEMAS: &[Tema] = &[
    Tema { id: "", es: "NOCHE", en: "NIGHT", bg: [0x0B, 0x0B, 0x0C], ink: [0xF1, 0xF0, 0xEC] },
    Tema { id: "papel", es: "PAPEL", en: "PAPER", bg: [0xF1, 0xEE, 0xE6], ink: [0x12, 0x12, 0x14] },
    Tema { id: "sangre", es: "SANGRE", en: "BLOOD", bg: [0x14, 0x04, 0x05], ink: [0xFF, 0x3B, 0x3B] },
    Tema { id: "medianoche", es: "MEDIANOCHE", en: "MIDNIGHT", bg: [0x06, 0x0A, 0x1C], ink: [0x9E, 0xC4, 0xFF] },
    Tema { id: "ambar", es: "ÁMBAR", en: "AMBER", bg: [0x0E, 0x0A, 0x03], ink: [0xFF, 0xB0, 0x00] },
    Tema { id: "fosforo", es: "FÓSFORO", en: "PHOSPHOR", bg: [0x03, 0x0D, 0x06], ink: [0x3D, 0xFF, 0x7E] },
    Tema { id: "sepia", es: "SEPIA", en: "SEPIA", bg: [0x24, 0x1C, 0x14], ink: [0xF3, 0xE3, 0xC3] },
    Tema { id: "neon", es: "NEÓN", en: "NEON", bg: [0x10, 0x05, 0x16], ink: [0xFF, 0x6E, 0xD8] },
    Tema { id: "hielo", es: "HIELO", en: "ICE", bg: [0x03, 0x10, 0x18], ink: [0x7F, 0xE8, 0xFF] },
    Tema { id: "oro", es: "ORO", en: "GOLD", bg: [0x0C, 0x0B, 0x08], ink: [0xE8, 0xC8, 0x6A] },
];

/// (fondo, tinta) del tema puesto; None = el de siempre.
static CUR: Mutex<Option<([u8; 3], [u8; 3])>> = Mutex::new(None);

/// Colores de un tema guardado en el perfil: id de la lista o "custom:RRGGBB:RRGGBB".
pub fn colors_of(id: &str) -> ([u8; 3], [u8; 3]) {
    if let Some(rest) = id.strip_prefix("custom:") {
        let mut it = rest.split(':').map(hex);
        if let (Some(Some(b)), Some(Some(i))) = (it.next(), it.next()) {
            return (b, i);
        }
    }
    let t = TEMAS.iter().find(|t| t.id == id).unwrap_or(&TEMAS[0]);
    (t.bg, t.ink)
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
    let c = colors_of(id);
    *CUR.lock().unwrap() = if c == (TEMAS[0].bg, TEMAS[0].ink) { None } else { Some(c) };
}

/// Pone unos colores sin guardarlos (vista previa mientras se eligen).
pub fn preview(bg: [u8; 3], ink: [u8; 3]) {
    *CUR.lock().unwrap() = if (bg, ink) == (TEMAS[0].bg, TEMAS[0].ink) { None } else { Some((bg, ink)) };
}

/// Un gris de la interfaz (0x0B = fondo … 0xF1 = tinta) pasado al tema.
pub fn map_with(bg: [u8; 3], ink: [u8; 3], c: Color32) -> Color32 {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    if a == 0 {
        return c;
    }
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    if mx - mn > 18 {
        return c; // con color propio (verde de «en línea», acento del perfil…)
    }
    let lum = (r as f32 + g as f32 + b as f32) / 3.0;
    let t = ((lum - 11.0) / (241.0 - 11.0)).clamp(0.0, 1.0);
    let mix = |i: usize| (bg[i] as f32 + (ink[i] as f32 - bg[i] as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(mix(0), mix(1), mix(2), a)
}

fn stroke(s: &mut egui::Stroke, f: &impl Fn(Color32) -> Color32) {
    s.color = f(s.color);
}

fn path_stroke(s: &mut egui::epaint::PathStroke, f: &impl Fn(Color32) -> Color32) {
    if let egui::epaint::ColorMode::Solid(c) = &mut s.color {
        *c = f(*c);
    }
}

fn shape(s: &mut Shape, f: &impl Fn(Color32) -> Color32) {
    match s {
        Shape::Noop | Shape::Callback(_) => {}
        Shape::Vec(v) => v.iter_mut().for_each(|s| shape(s, f)),
        Shape::Circle(c) => {
            c.fill = f(c.fill);
            stroke(&mut c.stroke, f);
        }
        Shape::Ellipse(e) => {
            e.fill = f(e.fill);
            stroke(&mut e.stroke, f);
        }
        Shape::LineSegment { stroke: st, .. } => stroke(st, f),
        Shape::Path(p) => {
            p.fill = f(p.fill);
            path_stroke(&mut p.stroke, f);
        }
        Shape::Band(b) => {
            b.fill = f(b.fill);
            stroke(&mut b.stroke, f);
        }
        Shape::Rect(r) => {
            // (con imagen dentro: es una carátula o una foto, se deja)
            if r.brush.as_ref().is_some_and(|b| b.fill_texture_id != TextureId::default()) {
                return;
            }
            r.fill = f(r.fill);
            stroke(&mut r.stroke, f);
        }
        Shape::Text(t) => {
            t.fallback_color = f(t.fallback_color);
            if let Some(c) = &mut t.override_text_color {
                *c = f(*c);
            }
            stroke(&mut t.underline, f);
            let g = Arc::make_mut(&mut t.galley);
            for row in &mut g.rows {
                let row = Arc::make_mut(&mut row.row);
                for v in &mut row.visuals.mesh.vertices {
                    v.color = f(v.color);
                }
            }
        }
        Shape::Mesh(m) => {
            if m.texture_id != TextureId::default() {
                return; // imagen
            }
            for v in &mut Arc::make_mut(m).vertices {
                v.color = f(v.color);
            }
        }
        Shape::QuadraticBezier(b) => {
            b.fill = f(b.fill);
            path_stroke(&mut b.stroke, f);
        }
        Shape::CubicBezier(b) => {
            b.fill = f(b.fill);
            path_stroke(&mut b.stroke, f);
        }
    }
}

/// Rectángulo de recorte imposible que marca dónde empieza y acaba lo que no se repinta.
const MARK: egui::Rect = egui::Rect { min: egui::pos2(-98765.0, -98765.0), max: egui::pos2(-98764.0, -98764.0) };

/// Marca el principio o el final de lo que no se repinta (en su capa): llamar antes y después de
/// dibujar el selector.
pub fn mark(ctx: &egui::Context, layer: LayerId) {
    ctx.graphics_mut(|g| {
        g.entry(layer).add(MARK, Shape::Noop);
    });
}

/// Repinta con el tema lo que sale en cada fotograma (justo antes de dibujarlo).
pub struct Plugin;

impl egui::plugin::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "tema"
    }
    fn output_hook(&mut self, _ctx: &egui::Context, out: &mut egui::FullOutput) {
        let Some((bg, ink)) = *CUR.lock().unwrap() else { return };
        let f = move |c: Color32| map_with(bg, ink, c);
        let mut inside = false;
        for cs in &mut out.shapes {
            if cs.clip_rect == MARK {
                inside = !inside;
                continue;
            }
            if !inside {
                shape(&mut cs.shape, &f);
            }
        }
    }
}

/// Color de fondo de la ventana con el tema (para el borrado entre fotogramas).
pub fn clear(c: [f32; 4]) -> [f32; 4] {
    let Some((bg, ink)) = *CUR.lock().unwrap() else { return c };
    let col = Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8);
    let m = map_with(bg, ink, col);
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
    custom: [HsvaGamma; 2],
    /// Qué color del tuyo se edita: 0 fondo, 1 tinta.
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
        let (bg, ink) = colors_of(saved);
        let sel = if saved.starts_with("custom:") { TEMAS.len() } else { TEMAS.iter().position(|t| t.id == saved).unwrap_or(0) };
        Self { sel, custom: [hsv(bg), hsv(ink)], edit: 0 }
    }

    fn colors(&self) -> ([u8; 3], [u8; 3]) {
        match TEMAS.get(self.sel) {
            Some(t) => (t.bg, t.ink),
            None => (rgb(self.custom[0]), rgb(self.custom[1])),
        }
    }

    fn id(&self) -> String {
        match TEMAS.get(self.sel) {
            Some(t) => t.id.to_string(),
            None => format!("custom:{}:{}", to_hex(rgb(self.custom[0])), to_hex(rgb(self.custom[1]))),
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
                let (bg, ink, name) = match TEMAS.get(i) {
                    Some(t) => (t.bg, t.ink, if en { t.en } else { t.es }),
                    None => (rgb(self.custom[0]), rgb(self.custom[1]), tx("EL TUYO", "YOURS")),
                };
                p.rect_filled(r, 0.0, c32(bg));
                let bar = Rect::from_min_size(r.left_bottom() + l.v(14.0, -30.0), l.v(cw * 0.42, 14.0));
                p.add(Shape::convex_polygon(super::skew_quad(bar, -12.0).to_vec(), c32(ink), egui::Stroke::NONE));
                let mid = |a: u8, b: u8| ((a as u16 + b as u16) / 2) as u8;
                p.circle_filled(r.right_bottom() + l.v(-26.0, -24.0), l.s(9.0), Color32::from_rgb(mid(bg[0], ink[0]), mid(bg[1], ink[1]), mid(bg[2], ink[2])));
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
            for k_ in 0..2 {
                let r = l.r(x0 + 40.0 + k_ as f32 * 330.0, yc + 30.0, 316.0, 54.0);
                let c = rgb(self.custom[k_]);
                let on = self.sel == TEMAS.len() && self.edit == k_;
                p.rect_filled(r, 0.0, Color32::from_rgb(0x15, 0x15, 0x18));
                p.rect_filled(Rect::from_min_size(r.min + l.v(8.0, 8.0), l.v(38.0, 38.0)), 0.0, c32(c));
                p.rect_stroke(Rect::from_min_size(r.min + l.v(8.0, 8.0), l.v(38.0, 38.0)), 0.0, l.stroke(1.5, G4), egui::StrokeKind::Inside);
                let lab = format!("{} · #{}", if k_ == 0 { tx("FONDO", "BACKGROUND") } else { tx("TINTA", "INK") }, to_hex(c));
                p.text(r.left_center() + l.v(60.0, 0.0), Align2::LEFT_CENTER, lab, l.font(bcb(), 22.0), B);
                p.rect_stroke(r, 0.0, l.stroke(if on { 4.0 } else { 1.5 }, if on { B } else { Color32::from_rgb(0x3A, 0x3A, 0x40) }), egui::StrokeKind::Inside);
                let resp = ui.interact(r, id.with(("c", k_)), egui::Sense::click());
                hover_own(&resp);
                if resp.clicked() {
                    if self.sel < TEMAS.len() {
                        // (se parte del tema que se estaba mirando)
                        let t = &TEMAS[self.sel];
                        self.custom = [hsv(t.bg), hsv(t.ink)];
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
        let (bg, ink) = self.colors();
        preview(bg, ink);
        out
    }

    /// Al tocar el selector de color, se pasa a «el tuyo» (partiendo del tema que se miraba).
    fn start_custom(&mut self) {
        if self.sel < TEMAS.len() {
            let t = &TEMAS[self.sel];
            self.custom = [hsv(t.bg), hsv(t.ink)];
            self.sel = TEMAS.len();
        }
    }
}
