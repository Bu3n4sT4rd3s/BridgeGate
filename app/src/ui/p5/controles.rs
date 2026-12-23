//! ZZ ?p=1 · Controles de un juego (prototipo `zz_ventanas.html?p=1`): tabla de acciones con tus
//! teclas, el ratón como cámara con su sensibilidad y cómo queda el teclado.

use super::geom;
use super::*;
use crate::controls::{key_label, Out, MOUSE};
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
const WX: f32 = 140.0;
const WY: f32 = 90.0;
const WW: f32 = 1640.0;
const WH: f32 = 900.0;
const ROW_H: f32 = 44.0;

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

pub struct Row {
    pub out: Out,
    pub action: String,
    /// Lo que recibe el juego («A», «STICK IZQ. ↑»…).
    pub game: String,
    pub keys: Vec<u16>,
}

pub struct Data {
    pub game: String,
    pub pc: String,
    pub custom: bool,
    pub rows: Vec<Row>,
    pub waiting: Option<Out>,
    pub look: bool,
    pub sens: f32,
    pub loading: bool,
    pub saved: bool,
    /// Mando: (botón tuyo, botón que recibe el juego), opciones y para qué sirve cada botón.
    pub pad: Vec<(u32, u32)>,
    pub invert_ry: bool,
    pub swap_sticks: bool,
    pub vibra: u8,
    pub pad_name: Option<String>,
    pub uses: Vec<(u32, String)>,
    /// Plazas de la sala (J1-J8) para la pestaña MANDOS DE LA SALA; vacía = no hay sala.
    pub seats: Vec<Seat>,
}

/// Una plaza de la sala: quién juega, con qué pulsa y su mando virtual (zz8 ?v=re).
pub struct Seat {
    pub slot: u8,
    pub name: String,
    pub sub: String,
    /// Con qué pulsa («TECLADO», «MANDO 2»…); vacío si la plaza está libre.
    pub device: String,
    /// Plaza por encima del máximo de la sala.
    pub closed: bool,
}

pub enum Act {
    Custom(bool),
    Wait(Option<Out>),
    Remove(Out, u16),
    Clear(Out),
    Look(bool),
    Sens(f32),
    Reset,
    ClearAll,
    Save,
    Close,
    PadSet(u32, u32),
    PadInvert(bool),
    PadSwap(bool),
    PadVibra(u8),
    PadReset,
}

pub struct Controles {
    pub(super) at: Instant,
    pub sel: usize,
    scroll: f32,
    drag_sens: bool,
    /// Pestaña MANDO (si no, TECLADO Y RATÓN).
    pub mando: bool,
    /// Pestaña MANDOS DE LA SALA (manda sobre `mando`); solo si hay plazas.
    pub sala: bool,
    /// Hay plazas de la sala (se enseña la tercera pestaña).
    pub(super) has_seats: bool,
    /// Mando: botón elegido para reasignar, lo pulsado antes, pulsaciones recientes, el último.
    pub(super) psel: Option<u32>,
    pub(super) prev_bits: u32,
    pub(super) pulses: Vec<(u32, Instant)>,
    pub(super) last: Option<u32>,
    pub(super) start_at: Option<Instant>,
}

impl Default for Controles {
    fn default() -> Self {
        Self::new()
    }
}

/// Teclado de la tarjeta: (texto, scancode, ancho en columnas).
const KB: [(&str, u16, u8); 46] = [
    ("ESC", 0x01, 1), ("1", 0x02, 1), ("2", 0x03, 1), ("3", 0x04, 1), ("4", 0x05, 1), ("5", 0x06, 1), ("6", 0x07, 1), ("7", 0x08, 1), ("8", 0x09, 1), ("9", 0x0A, 1), ("0", 0x0B, 1), ("←", 0x0E, 1),
    ("TAB", 0x0F, 1), ("Q", 0x10, 1), ("W", 0x11, 1), ("E", 0x12, 1), ("R", 0x13, 1), ("T", 0x14, 1), ("Y", 0x15, 1), ("U", 0x16, 1), ("I", 0x17, 1), ("O", 0x18, 1), ("P", 0x19, 1), ("⏎", 0x1C, 1),
    ("MAY", 0x2A, 1), ("A", 0x1E, 1), ("S", 0x1F, 1), ("D", 0x20, 1), ("F", 0x21, 1), ("G", 0x22, 1), ("H", 0x23, 1), ("J", 0x24, 1), ("K", 0x25, 1), ("L", 0x26, 1), ("Ñ", 0x27, 1), (".", 0x34, 1),
    ("CTRL", 0x1D, 1), ("Z", 0x2C, 1), ("X", 0x2D, 1), ("C", 0x2E, 1), ("V", 0x2F, 1), ("B", 0x30, 1), ("N", 0x31, 1), ("M", 0x32, 1), (",", 0x33, 1), ("ESPACIO", 0x39, 6),
];

impl Controles {
    pub fn new() -> Self {
        Self { at: Instant::now(), sel: 0, scroll: 0.0, drag_sens: false, mando: false, sala: false, has_seats: false, psel: None, prev_bits: u32::MAX, pulses: Vec::new(), last: None, start_at: None }
    }

    /// Secciones TECLADO Y RATÓN | MANDO | MANDOS DE LA SALA (en pantalla, esquina arriba a la izq.
    /// en (x, y) del lienzo). Devuelve true si se ha cambiado.
    pub(super) fn sections(&mut self, p: &Painter, l: &Lienzo, ui: &egui::Ui, ctx: &egui::Context, x: f32, y: f32) -> bool {
        let mut changed = false;
        let mut cx = x;
        let mut labels = vec![tx("TECLADO Y RATÓN", "KEYBOARD & MOUSE"), tx("MANDO", "CONTROLLER")];
        if self.has_seats {
            labels.push(tx("MANDOS DE LA SALA", "ROOM CONTROLLERS"));
        }
        let cur = self.section();
        for (i, t) in labels.iter().enumerate() {
            let on = cur == i;
            let g = galley(p, l, t, bc(), 28.0, 0.0, B);
            let w = g.size().x / l.scale;
            let r = ui.interact(l.r(cx, y, w, 36.0), ui.id().with(("zzsec", i)), egui::Sense::click());
            hover_own(&r);
            if r.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let c = if on { B } else if r.hovered() { G5 } else { G4 };
            text(p, l, cx, y, Align2::LEFT_TOP, t, bc(), 28.0, 0.0, c);
            if on {
                p.rect_filled(l.r(cx, y + 34.0, w, 4.0), 0.0, B);
            }
            if r.clicked() && !on {
                self.set_section(i);
                changed = true;
            }
            cx += w + 30.0;
        }
        changed
    }

    /// Pestaña actual: 0 teclado y ratón, 1 mando, 2 mandos de la sala.
    fn section(&self) -> usize {
        if self.sala && self.has_seats { 2 } else if self.mando { 1 } else { 0 }
    }

    fn set_section(&mut self, i: usize) {
        self.mando = i == 1;
        self.sala = i == 2;
        self.psel = None;
        self.prev_bits = u32::MAX;
    }

    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Act> {
        self.has_seats = !d.seats.is_empty();
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab)) && d.waiting.is_none() {
            let n = if self.has_seats { 3 } else { 2 };
            self.set_section((self.section() + 1) % n);
            sfx::nav("pestana");
        }
        if self.sala && self.has_seats {
            return self.ui_sala(ctx, screen, d);
        }
        if self.mando {
            return self.ui_mando(ctx, screen, d);
        }
        let l = Lienzo::fit(screen);
        let mut act = None;
        let el = self.at.elapsed().as_secs_f32();
        let a = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        ctx.request_repaint_after(std::time::Duration::from_millis(if el < 0.6 || d.waiting.is_some() { 16 } else { 200 }));
        let n = d.rows.len();
        // ---- teclas (si no se está esperando una)
        if d.waiting.is_none() {
            let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if k(Key::ArrowUp) && self.sel > 0 {
                self.sel -= 1;
                sfx::nav("mover");
            }
            if k(Key::ArrowDown) && self.sel + 1 < n {
                self.sel += 1;
                sfx::nav("mover");
            }
            if k(Key::Enter) {
                if d.custom {
                    if let Some(r) = d.rows.get(self.sel) {
                        act = Some(Act::Wait(Some(r.out)));
                    }
                } else {
                    act = Some(Act::Save);
                }
            }
            if k(Key::Delete) && d.custom {
                if let Some(r) = d.rows.get(self.sel) {
                    act = Some(Act::Clear(r.out));
                }
            }
            if k(Key::Escape) {
                act = Some(Act::Close);
            }
            if k(Key::S) && ctx.input(|i| i.modifiers.ctrl) {
                act = Some(Act::Save);
            }
        }
        let y0 = WY + 40.0 * (1.0 - a);
        let win = l.r(WX, y0, WW, WH);
        egui::Area::new(egui::Id::new("zz_controles")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((210.0 * a) as u8));
            let veil = ui.interact(screen, ui.id().with("zz_velo"), egui::Sense::click());
            p.rect_filled(win.translate(l.v(16.0, 16.0)), 0.0, G3.gamma_multiply(a));
            p.rect_filled(win, 0.0, N.gamma_multiply(a));
            p.rect_stroke(win.expand(l.s(2.0)), 0.0, l.stroke(4.0, B.gamma_multiply(a)), egui::StrokeKind::Middle);
            if a < 0.3 {
                return;
            }
            let wx = WX;
            let wy = y0;
            let txt = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| text(&p, &l, wx + x, wy + y, an, s, fam, px, sp, c);
            let hit = |x: f32, y: f32, w: f32, h: f32, id: &str| {
                let r = ui.interact(l.r(wx + x, wy + y, w, h), ui.id().with(("zz", id)), egui::Sense::click());
                hover_own(&r);
                if r.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                r
            };
            let skew_box = |x: f32, y: f32, w: f32, h: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>, dashed: bool| {
                let q = skew_quad(l.r(wx + x, wy + y, w, h), -12.0).to_vec();
                if let Some(f) = fill {
                    p.add(Shape::convex_polygon(q.clone(), f, Stroke::NONE));
                }
                if let Some((sw, c)) = stroke {
                    if dashed {
                        let mut pts = q.clone();
                        pts.push(q[0]);
                        p.add(Shape::dashed_line(&pts, l.stroke(sw, c), l.s(5.0), l.s(4.0)));
                    } else {
                        p.add(Shape::closed_line(q, l.stroke(sw, c)));
                    }
                }
            };
            // título
            txt(&tx(&format!("// AJUSTES DEL JUEGO · {}", d.pc.to_uppercase()), &format!("// GAME SETTINGS · {}", d.pc.to_uppercase())), mono(), 14.0, 4.0, G4, 40.0, 26.0, Align2::LEFT_TOP);
            txt(&tx(&format!("CONTROLES · {}", d.game.to_uppercase()), &format!("CONTROLS · {}", d.game.to_uppercase())), bc(), 60.0, 0.0, B, 40.0, 44.0, Align2::LEFT_TOP);
            // ESC
            let gx = galley(&p, &l, "ESC", bc(), 20.0, 0.0, N);
            let xw = gx.size().x / l.scale + 20.0;
            // (a la izquierda de los botones de la ventana, que quedan encima)
            let ex = (WW - 24.0).min(hud_edges(&l).1 - chrome_buttons_w() - 14.0 - wx) - xw;
            let rx = hit(ex, 24.0, xw, 28.0, "esc");
            skew_box(ex, 24.0, xw, 28.0, Some(if rx.hovered() { Color32::WHITE } else { B }), None, false);
            txt("ESC", bc(), 20.0, 0.0, N, ex + xw / 2.0, 38.0, Align2::CENTER_CENTER);
            if rx.clicked() {
                act = Some(Act::Close);
            }
            // pestañas
            let mut x = 40.0;
            for (i, t) in [tx("POR DEFECTO", "DEFAULT"), tx("PERSONALIZADOS · SOLO ESTE JUEGO", "CUSTOM · THIS GAME ONLY")].iter().enumerate() {
                let g = galley(&p, &l, t, bc(), 20.0, 0.0, B);
                let w = g.size().x / l.scale + 28.0;
                let on = d.custom == (i == 1);
                let r = hit(x, 124.0, w, 28.0, &format!("tab{i}"));
                if on {
                    skew_box(x, 124.0, w, 28.0, Some(B), None, false);
                } else {
                    skew_box(x, 124.0, w, 28.0, None, Some((2.0, if r.hovered() { G5 } else { G3 })), false);
                }
                txt(t, bc(), 20.0, 0.0, if on { N } else if r.hovered() { B } else { G5 }, x + w / 2.0, 138.0, Align2::CENTER_CENTER);
                if r.clicked() && !on {
                    act = Some(Act::Custom(i == 1));
                    sfx::play("mover");
                }
                x += w + 8.0;
            }
            if self.sections(&p, &l, ui, ctx, wx + 40.0, wy + 168.0) {
                sfx::play("pestana");
            }
            // tabla
            let (tx0, tw) = (40.0, 960.0);
            let cols = [tx0 + 14.0, tx0 + 14.0 + 314.0, tx0 + 14.0 + 528.0];
            txt(&tx("ACCIÓN", "ACTION"), mono(), 13.0, 3.0, G4, cols[0] - wx + wx, 222.0, Align2::LEFT_TOP);
            txt(&tx("EN EL JUEGO", "IN THE GAME"), mono(), 13.0, 3.0, G4, cols[1], 222.0, Align2::LEFT_TOP);
            text_fit(&p, &l, wx + cols[2], wy + 222.0, Align2::LEFT_TOP, &tx("TUS TECLAS · ENTER CAMBIA · SUPR QUITA", "YOUR KEYS · ENTER SETS · DEL CLEARS"), mono(), 13.0, 3.0, G4, tx0 + tw - cols[2]);
            p.rect_filled(l.r(wx + tx0, wy + 246.0, tw, 2.0), 0.0, G3);
            let top = 254.0;
            let view_h = ((WH - 28.0 - 60.0 - top - 10.0) / ROW_H).floor() * ROW_H;
            let content = n as f32 * ROW_H;
            let over_table = ui.rect_contains_pointer(l.r(wx + tx0, wy + top, tw, view_h));
            if over_table {
                let dy = ctx.input(|i| i.smooth_scroll_delta.y) / l.scale;
                self.scroll = (self.scroll - dy).clamp(0.0, (content - view_h).max(0.0));
            }
            // (el seleccionado siempre a la vista)
            let sy = self.sel as f32 * ROW_H;
            if sy < self.scroll {
                self.scroll = sy;
            } else if sy + ROW_H > self.scroll + view_h {
                self.scroll = sy + ROW_H - view_h;
            }
            let clip = l.r(wx + tx0, wy + top, tw, view_h);
            let pc = p.with_clip_rect(clip.intersect(screen));
            let dim = if d.custom { 1.0 } else { 0.5 };
            let blink = (el * 2.5) as i32 % 2 == 0;
            for (i, r) in d.rows.iter().enumerate() {
                let ry = top + i as f32 * ROW_H - self.scroll;
                if ry + ROW_H < top || ry > top + view_h {
                    continue;
                }
                let rr = l.r(wx + tx0, wy + ry, tw, ROW_H);
                let on = i == self.sel;
                let bg = if on { D2 } else if i % 2 == 0 { D1 } else { Color32::TRANSPARENT };
                pc.rect_filled(rr, 0.0, bg);
                if on {
                    pc.rect_filled(l.r(wx + tx0, wy + ry, 5.0, ROW_H), 0.0, B);
                }
                let resp = ui.interact(rr.intersect(clip), ui.id().with(("zzrow", i)), egui::Sense::click());
                hover_own(&resp);
                if resp.hovered() && ctx.input(|i| i.pointer.delta() != Vec2::ZERO) && self.sel != i {
                    self.sel = i;
                }
                let cy = ry + ROW_H / 2.0;
                let g = galley(&pc, &l, &r.action, bcb(), 21.0, 0.0, B.gamma_multiply(dim));
                pc.galley(l.p(wx + cols[0], wy + cy) - Vec2::new(0.0, g.size().y / 2.0), g, B);
                let g = galley(&pc, &l, &r.game.to_uppercase(), mono(), 14.0, 2.0, G4);
                pc.galley(l.p(wx + cols[1], wy + cy) - Vec2::new(0.0, g.size().y / 2.0), g, G4);
                // teclas
                let mut kx = cols[2];
                for k in &r.keys {
                    let name = key_label(*k, en()).to_uppercase();
                    let mouse = *k >= MOUSE;
                    let g = galley(&pc, &l, &name, bc(), 18.0, 0.0, N);
                    let w = (g.size().x / l.scale + 20.0).max(42.0);
                    let kr = l.r(wx + kx, wy + cy - 13.0, w, 26.0);
                    let q = skew_quad(kr, -12.0).to_vec();
                    let kh = ui.interact(kr.intersect(clip), ui.id().with(("zzk", i, *k)), egui::Sense::click());
                    hover_own(&kh);
                    if mouse {
                        pc.add(Shape::closed_line(q.clone(), l.stroke(2.0, B.gamma_multiply(dim))));
                    } else {
                        pc.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(3.0, 3.0)).collect(), G3, Stroke::NONE));
                        pc.add(Shape::convex_polygon(q.clone(), B.gamma_multiply(dim), Stroke::NONE));
                    }
                    let c = if mouse { B.gamma_multiply(dim) } else { N };
                    let g = galley(&pc, &l, &name, bc(), 18.0, 0.0, c);
                    pc.galley(kr.center() - g.size() / 2.0, g, c);
                    if d.custom && kh.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        pc.line_segment([kr.left_top() + l.v(4.0, 13.0), kr.right_top() + l.v(-4.0, 13.0)], l.stroke(2.0, G4));
                    }
                    if d.custom && kh.clicked() {
                        act = Some(Act::Remove(r.out, *k));
                        sfx::play("volver");
                    }
                    kx += w + 8.0;
                }
                if d.custom {
                    let waiting = d.waiting == Some(r.out);
                    let lab = if waiting { tx("PULSA UNA TECLA O BOTÓN…", "PRESS A KEY OR BUTTON…") } else { "+".into() };
                    let g = galley(&pc, &l, &lab, bc(), 18.0, 0.0, B);
                    let w = (g.size().x / l.scale + 20.0).max(42.0);
                    let kr = l.r(wx + kx, wy + cy - 13.0, w, 26.0);
                    let q = skew_quad(kr, -12.0).to_vec();
                    let kh = ui.interact(kr.intersect(clip), ui.id().with(("zzadd", i)), egui::Sense::click());
                    hover_own(&kh);
                    let c = if waiting { if blink { B } else { B.gamma_multiply(0.3) } } else if kh.hovered() { B } else { G4 };
                    if waiting {
                        pc.add(Shape::closed_line(q.clone(), l.stroke(2.0, c)));
                    } else {
                        let mut pts = q.clone();
                        pts.push(q[0]);
                        pc.add(Shape::dashed_line(&pts, l.stroke(2.0, if kh.hovered() { B } else { G3 }), l.s(5.0), l.s(4.0)));
                    }
                    pc.galley(kr.center() - g.size() / 2.0, galley(&pc, &l, &lab, bc(), 18.0, 0.0, c), c);
                    if kh.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if kh.clicked() {
                        self.sel = i;
                        act = Some(Act::Wait(if waiting { None } else { Some(r.out) }));
                        sfx::play("abrir");
                    }
                } else if resp.clicked() {
                    self.sel = i;
                }
            }
            // barra de desplazamiento y degradado abajo (si hay más filas)
            if content > view_h {
                let max = content - view_h;
                let tr = l.r(wx + tx0 + tw + 8.0, wy + top, 4.0, view_h);
                p.rect_filled(tr, 0.0, G3);
                let th = (view_h * view_h / content).max(30.0);
                let ty = (view_h - th) * (self.scroll / max);
                p.rect_filled(l.r(wx + tx0 + tw + 8.0, wy + top + ty, 4.0, th), 0.0, B);
                if self.scroll < max - 1.0 {
                    for k in 0..10 {
                        let y = top + view_h - 40.0 + k as f32 * 4.0;
                        pc.rect_filled(l.r(wx + tx0, wy + y, tw, 4.0), 0.0, N.gamma_multiply(k as f32 / 10.0));
                    }
                }
                if self.scroll > 1.0 {
                    for k in 0..6 {
                        let y = top + k as f32 * 4.0;
                        pc.rect_filled(l.r(wx + tx0, wy + y, tw, 4.0), 0.0, N.gamma_multiply(0.6 - k as f32 / 10.0));
                    }
                }
            }
            if d.loading {
                txt(&tx("Buscando los controles del juego…", "Looking up the game's controls…"), inter(), 14.0, 0.0, G4, tx0, WH - 100.0, Align2::LEFT_CENTER);
            }
            // ---- derecha: ratón
            let (dx, dw) = (1040.0, 560.0);
            let c1 = l.r(wx + dx, wy + 222.0, dw, 200.0);
            p.rect_filled(c1, 0.0, D1);
            p.rect_stroke(c1, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Outside);
            txt(&tx("EL RATÓN MUEVE LA CÁMARA", "THE MOUSE MOVES THE CAMERA"), bc(), 26.0, 0.0, B, dx + 20.0, 240.0, Align2::LEFT_TOP);
            let swr = hit(dx + dw - 20.0 - 46.0, 242.0, 46.0, 22.0, "look");
            let sc = if d.custom { B } else { G4 };
            p.rect_stroke(l.r(wx + dx + dw - 66.0, wy + 242.0, 46.0, 22.0), 0.0, l.stroke(2.0, sc), egui::StrokeKind::Inside);
            p.rect_filled(l.r(wx + dx + dw - 66.0 + if d.look { 24.0 } else { 4.0 }, wy + 247.0, 18.0, 12.0), 0.0, sc);
            if swr.clicked() && d.custom {
                act = Some(Act::Look(!d.look));
                sfx::play("interruptor");
            }
            // sensibilidad
            let gl = galley_fit(&p, &l, &tx("SENSIBILIDAD", "SENSITIVITY"), mono(), 14.0, 2.0, G5, 160.0);
            let lw = (gl.size().x / l.scale + 12.0).max(130.0);
            let (sx, sw) = (dx + 20.0 + lw, dw - 40.0 - lw - 90.0);
            p.galley(l.p(wx + dx + 20.0, wy + 304.0) - egui::vec2(0.0, gl.size().y / 2.0), gl, G5);
            let k = ((d.sens - 0.2) / 3.8).clamp(0.0, 1.0);
            let lo = if d.look && d.custom { 1.0 } else { 0.4 };
            p.rect_filled(l.r(wx + sx, wy + 301.0, sw, 6.0), 0.0, G3);
            p.rect_filled(l.r(wx + sx, wy + 301.0, sw * k, 6.0), 0.0, B.gamma_multiply(lo));
            let knob = l.r(wx + sx + sw * k - 8.0, wy + 292.0, 16.0, 24.0);
            p.add(Shape::convex_polygon(skew_quad(knob, -12.0).to_vec(), B.gamma_multiply(lo), Stroke::NONE));
            let sr = ui.interact(l.r(wx + sx - 10.0, wy + 288.0, sw + 20.0, 32.0), ui.id().with("zzsens"), egui::Sense::click_and_drag());
            hover_own(&sr);
            if sr.hovered() && d.custom {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if (sr.dragged() || sr.clicked()) && d.custom && d.look {
                if let Some(pp) = ctx.input(|i| i.pointer.interact_pos()) {
                    let kk = ((pp.x - l.p(wx + sx, 0.0).x) / l.s(sw)).clamp(0.0, 1.0);
                    let v = ((0.2 + kk * 3.8) * 20.0).round() / 20.0;
                    if (v - d.sens).abs() > 0.001 {
                        act = Some(Act::Sens(v));
                    }
                }
                self.drag_sens = true;
            }
            txt(&format!("{:.2}×", d.sens).replace('.', if en() { "." } else { "," }), bc(), 28.0, 0.0, B, dx + dw - 20.0, 304.0, Align2::RIGHT_CENTER);
            // ratón dibujado + botones asignados
            let mx = wx + dx + 20.0;
            let my = wy + 332.0;
            let mr = l.r(mx + 4.0 * 0.7, my + 4.0 * 0.7, 62.0 * 0.7, 92.0 * 0.7);
            p.rect_stroke(mr, l.s(21.0), l.stroke(3.0, B), egui::StrokeKind::Middle);
            p.line_segment([l.p(mx + 35.0 * 0.7, my + 4.0 * 0.7), l.p(mx + 35.0 * 0.7, my + 44.0 * 0.7)], l.stroke(3.0, B));
            let lb: Vec<Pos2> = (0..=12).map(|j| {
                let t = j as f32 / 12.0 * std::f32::consts::FRAC_PI_2;
                l.p(mx + (35.0 - 27.0 * t.sin()) * 0.7, my + (44.0 - 40.0 * (1.0 - t.cos()) - 0.0) * 0.7)
            }).chain([l.p(mx + 35.0 * 0.7, my + 44.0 * 0.7)]).collect();
            p.add(Shape::convex_polygon(lb, B, Stroke::NONE));
            p.rect_filled(l.r(mx + 31.0 * 0.7, my + 16.0 * 0.7, 8.0 * 0.7, 16.0 * 0.7), l.s(3.0), N);
            let mut mouse_lines: Vec<String> = Vec::new();
            for r in &d.rows {
                for k in r.keys.iter().filter(|k| **k >= MOUSE) {
                    mouse_lines.push(format!("{} · {}", key_label(*k, en()).to_uppercase(), r.action.to_uppercase()));
                }
            }
            if mouse_lines.is_empty() {
                mouse_lines.push(tx("SIN BOTONES DEL RATÓN ASIGNADOS", "NO MOUSE BUTTONS ASSIGNED"));
            }
            for (j, s) in mouse_lines.iter().take(4).enumerate() {
                txt(s, mono(), 13.0, 2.0, G5, dx + 20.0 + 70.0, 342.0 + j as f32 * 22.0, Align2::LEFT_TOP);
            }
            // ---- derecha: teclado
            let c2y = 222.0 + 200.0 + 22.0;
            let c2 = l.r(wx + dx, wy + c2y, dw, 285.0);
            p.rect_filled(c2, 0.0, D1);
            p.rect_stroke(c2, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Outside);
            let used: std::collections::HashSet<u16> = d.rows.iter().flat_map(|r| r.keys.iter().copied()).filter(|k| *k < MOUSE).collect();
            txt(&tx("ASÍ QUEDA TU TECLADO", "YOUR KEYBOARD"), bc(), 26.0, 0.0, B, dx + 20.0, c2y + 18.0, Align2::LEFT_TOP);
            txt(&tx(&format!("{} TECLAS", used.len()), &format!("{} KEYS", used.len())), mono(), 13.0, 3.0, G4, dx + dw - 20.0, c2y + 30.0, Align2::RIGHT_CENTER);
            let (kx0, kw) = (dx + 20.0, dw - 40.0);
            let cw = (kw - 11.0 * 5.0) / 12.0;
            let (mut col, mut row) = (0u8, 0usize);
            for (name, sc, span) in KB.iter() {
                if col + span > 12 {
                    col = 0;
                    row += 1;
                }
                let x = kx0 + col as f32 * (cw + 5.0);
                let w = cw * *span as f32 + 5.0 * (*span as f32 - 1.0);
                let r = l.r(wx + x, wy + c2y + 64.0 + row as f32 * 39.0, w, 34.0);
                let on = used.contains(sc);
                if on {
                    p.rect_filled(r, 0.0, B);
                } else {
                    p.rect_stroke(r, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
                }
                let name = match (en(), *name) { (true, "ESPACIO") => "SPACE", (true, "MAY") => "SHF", (_, n) => n };
                let g = galley(&p, &l, if name == "CTRL" && l.scale < 0.6 { "CTL" } else { name }, mono(), 13.0, 0.0, if on { N } else { G4 });
                p.galley(r.center() - g.size() / 2.0, g, if on { N } else { G4 });
                col += span;
            }
            // ---- pie
            let fy = WH - 28.0 - 34.0;
            let mut fx = 40.0;
            let foot = [(tx("RESTABLECER", "RESET"), 1u8), (tx("QUITAR TODAS SUS TECLAS", "REMOVE ALL KEYS"), 2)];
            for (lab, kind) in foot.iter() {
                let g = galley(&p, &l, lab, bc(), 24.0, 0.0, B);
                let w = g.size().x / l.scale + 36.0;
                let r = hit(fx, fy, w, 34.0, lab);
                let en_ = d.custom;
                let c = if !en_ { G3 } else if r.hovered() { B } else if *kind == 1 { B } else { G5 };
                if *kind == 1 {
                    skew_box(fx, fy, w, 34.0, if r.hovered() && en_ { Some(B) } else { None }, Some((2.0, c)), false);
                } else {
                    skew_box(fx, fy, w, 34.0, None, Some((2.0, if en_ { G4 } else { G3 })), true);
                }
                txt(lab, bc(), 24.0, 0.0, if r.hovered() && en_ && *kind == 1 { N } else { c }, fx + w / 2.0, fy + 17.0, Align2::CENTER_CENTER);
                if r.clicked() && en_ {
                    act = Some(if *kind == 1 { Act::Reset } else { Act::ClearAll });
                    sfx::play("volver");
                }
                fx += w + 16.0;
            }
            let lab = tx("GUARDAR [ENTER]", "SAVE [ENTER]");
            let g = galley(&p, &l, &lab, bc(), 24.0, 0.0, N);
            let w = g.size().x / l.scale + 36.0;
            let gx = WW - 40.0 - w;
            let note = { tx(&format!("SE GUARDA SOLO PARA ESTE JUEGO EN {}", d.pc.to_uppercase()), &format!("SAVED ONLY FOR THIS GAME ON {}", d.pc.to_uppercase())) };
            txt(&note, mono(), 13.0, 3.0, G4, gx - 16.0, fy + 17.0, Align2::RIGHT_CENTER);
            let r = hit(gx, fy, w, 34.0, "save");
            skew_box(gx + 5.0, fy + 5.0, w, 34.0, Some(G3), None, false);
            skew_box(gx, fy, w, 34.0, Some(if r.hovered() { Color32::WHITE } else { B }), None, false);
            txt(&lab, bc(), 24.0, 0.0, N, gx + w / 2.0, fy + 17.0, Align2::CENTER_CENTER);
            if r.clicked() {
                act = Some(Act::Save);
            }
            if veil.clicked() && !ui.rect_contains_pointer(win) {
                act = Some(Act::Close);
            }
            let _ = geom::Af::ID;
        });
        if matches!(act, Some(Act::Save)) {
            sfx::play("confirmar");
        }
        act
    }
}
