//! ZY · Horario y límite por día (prototipo `zy_horario.html`): una ventana encima de Accesos con
//! varios tramos por día (bordes que se arrastran, doble clic borra), el límite de cada día
//! (– / + de 15 en 15 min o SIN LÍMITE), el resumen en palabras y las pestañas por nivel.

use super::geom::{self, Af};
use super::*;
use crate::store::{hhmm, DaySched};
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
/// Caja de la ventana (lienzo 1920×1080).
const BX: f32 = 180.0;
const BY: f32 = 120.0;
const BW: f32 = 1560.0;
const BH: f32 = 840.0;
/// Barra de horas (coordenadas dentro de la caja).
const BAR_X: f32 = 114.0;
const BAR_W: f32 = 926.0;
const ROW0: f32 = 250.0;
const ROW_H: f32 = 64.0;
const LIM_ROW0: f32 = 279.0;
const SNAP: u16 = 30;

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Left,
    Right,
    Move(u16),
}

pub struct Horario {
    /// 0 amigos, 1 con código, 2 mis PCs, 3 excepción.
    pub tab: usize,
    weeks: [Vec<DaySched>; 4],
    dirty: [bool; 4],
    person: Option<String>,
    sel: usize,
    same: bool,
    drag: Option<(usize, usize, Grab)>,
    at: Instant,
    tab_at: Instant,
}

pub enum Out {
    /// Guardar los horarios cambiados: (pestaña, semana).
    Save(Vec<(usize, Vec<DaySched>)>),
    Close,
}

pub struct Data {
    pub pc: String,
}

fn same_week(w: &[DaySched]) -> bool {
    w.iter().all(|d| *d == w[0])
}

impl Horario {
    /// `weeks`: amigos, con código, mis PCs y (si viene de una persona) su excepción.
    pub fn new(tab: usize, weeks: [Vec<DaySched>; 4], person: Option<String>) -> Self {
        let same = same_week(&weeks[tab]);
        Self { tab, weeks, dirty: [false; 4], person, sel: 0, same, drag: None, at: Instant::now(), tab_at: Instant::now() }
    }

    fn week(&mut self) -> &mut Vec<DaySched> {
        &mut self.weeks[self.tab]
    }

    /// Aplica un cambio a un día (y a todos si «igual todos los días»).
    fn edit(&mut self, day: usize, f: impl Fn(&mut DaySched)) {
        let same = self.same;
        let w = self.week();
        f(&mut w[day]);
        if same {
            let d = w[day].clone();
            for x in w.iter_mut() {
                *x = d.clone();
            }
        }
        self.dirty[self.tab] = true;
    }

    fn add_slot(&mut self, day: usize) {
        let d = &self.weeks[self.tab][day];
        let mut s = d.slots.clone();
        s.sort();
        // hueco libre más grande
        let mut best = (0u16, 0u16);
        let mut last = 0u16;
        for (a, b) in s.iter().chain(std::iter::once(&(1440, 1440))) {
            if a.saturating_sub(last) > best.1 - best.0 {
                best = (last, *a);
            }
            last = last.max(*b);
        }
        let gap = best.1 - best.0;
        if gap < SNAP {
            sfx::play("error");
            return;
        }
        let len = gap.min(120);
        let mid = (best.0 + best.1) / 2;
        let a = (mid.saturating_sub(len / 2) / SNAP * SNAP).max(best.0);
        let b = (a + len).min(best.1);
        self.edit(day, |d| {
            d.slots.push((a, b));
            d.slots.sort();
        });
        sfx::play("confirmar");
    }

    fn summary(&self, d: &Data) -> Vec<(String, bool)> {
        const DN: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
        const DE: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
        let w = &self.weeks[self.tab];
        let en = en();
        let pc = d.pc.to_uppercase();
        let who = match self.tab {
            0 => tx("Tus amigos pueden", "Your friends can"),
            1 => tx("Quien entre con un código puede", "People with a code can"),
            2 => tx("Tus otros PCs pueden", "Your other PCs can"),
            _ => tx(&format!("{} puede", self.person.clone().unwrap_or_default()), &format!("{} can", self.person.clone().unwrap_or_default())),
        };
        let any_limit = w.iter().any(|d| d.limit.is_some());
        let lim = |d: &DaySched, one: bool| -> String {
            match d.limit {
                Some(m) => {
                    let h = if m % 60 == 0 { format!("{} h", m / 60) } else if m < 60 { format!("{m} min") } else { format!("{} h {}", m / 60, m % 60) };
                    if one { format!(" ({h})") } else if en { format!(" ({h} a day)") } else { format!(" ({h} al día)") }
                }
                None if any_limit => if en { " (no limit)".into() } else { " (sin límite)".into() },
                None => String::new(),
            }
        };
        let hours = |d: &DaySched| -> String {
            if d.slots.is_empty() {
                return if en { "not at all".into() } else { "no".into() };
            }
            if d.slots == [(0, 1440)] {
                return if en { "any time".into() } else { "a cualquier hora".into() };
            }
            let parts: Vec<String> = d.slots.iter().map(|(a, b)| if en { format!("from {} to {}", hhmm(*a), hhmm(*b)) } else { format!("de {} a {}", hhmm(*a), hhmm(*b)) }).collect();
            let and = if en { " and " } else { " y " };
            match parts.len() {
                1 => parts[0].clone(),
                n => format!("{}{and}{}", parts[..n - 1].join(", "), parts[n - 1]),
            }
        };
        let mut out: Vec<(String, bool)> = vec![(format!("{who} {} {pc} ", if en { "come into" } else { "entrar en" }), false)];
        if same_week(w) {
            out.push((format!("{} {}", if en { "every day" } else { "todos los días" }, hours(&w[0])), true));
            out.push((lim(&w[0], false), false));
        } else {
            // días seguidos iguales juntos
            let mut groups: Vec<(usize, usize)> = Vec::new();
            for i in 0..7 {
                match groups.last_mut() {
                    Some((_, e)) if w[*e] == w[i] => *e = i,
                    _ => groups.push((i, i)),
                }
            }
            let n = groups.len();
            for (k, (a, b)) in groups.iter().enumerate() {
                let days = if a == b {
                    if en { format!("on {}", DE[*a]) } else { format!("el {}", DN[*a]) }
                } else if en {
                    format!("{} to {}", DE[*a], DE[*b])
                } else {
                    format!("de {} a {}", DN[*a], DN[*b])
                };
                out.push((format!("{days} {}", hours(&w[*a])), true));
                out.push((lim(&w[*a], a == b), false));
                if k + 2 == n {
                    out.push((if en { " and " } else { " y " }.into(), false));
                } else if k + 1 < n {
                    out.push((", ".into(), false));
                }
            }
        }
        out.push((tx(". Fuera de horario les sale «Este PC no admite visitas ahora».", ". Outside those hours they see «This PC isn't taking visitors now»."), false));
        out
    }

    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Out> {
        let l = Lienzo::fit(screen);
        let mut out = None;
        let el = self.at.elapsed().as_secs_f32();
        let a = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        if el < 0.6 || self.drag.is_some() {
            ctx.request_repaint();
        }
        // ---- teclas
        let typing = ctx.text_edit_focused();
        if !typing {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::ArrowUp) && self.sel > 0 {
                self.sel -= 1;
                sfx::nav("mover");
            }
            if k(Key::ArrowDown) && self.sel < 6 {
                self.sel += 1;
                sfx::nav("mover");
            }
            if k(Key::Delete) {
                self.drag = None; // (el tramo que se arrastraba ya no existe)
                self.edit(self.sel, |d| d.slots.clear());
            }
            if k(Key::Enter) {
                out = Some(self.save());
            }
            if k(Key::Escape) {
                out = Some(Out::Close);
            }
        }
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y };
        let m = base.then(Af::translate(BX + BW / 2.0, BY + BH / 2.0 + 40.0 * (1.0 - a))).then(Af::rotate(-0.6)).then(Af::translate(-BW / 2.0, -BH / 2.0));
        // inversa (para saber dónde cae el ratón dentro de la caja)
        let inv = |p: Pos2| -> Pos2 {
            let det = m.a * m.d - m.b * m.c;
            let (x, y) = (p.x - m.e, p.y - m.f);
            pos2((m.d * x - m.c * y) / det, (-m.b * x + m.a * y) / det)
        };
        let ang = (-0.6f32).to_radians();
        egui::Area::new(egui::Id::new("zy_horario")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((215.0 * a.min(1.0)) as u8));
            let resp = ui.interact(screen, ui.id().with("zy_all"), egui::Sense::click_and_drag());
            let ptr = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
            let lp = ptr.map(inv);
            let quad = |x: f32, y: f32, w: f32, h: f32| vec![m.t(x, y), m.t(x + w, y), m.t(x + w, y + h), m.t(x, y + h)];
            // skew en x (como `transform: skewX(deg)` alrededor del centro vertical)
            let skq = |x: f32, y: f32, w: f32, h: f32, deg: f32| {
                let k = (deg.to_radians()).tan() * h / 2.0;
                vec![m.t(x - k, y), m.t(x + w - k, y), m.t(x + w + k, y + h), m.t(x + k, y + h)]
            };
            let put = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| -> (f32, f32) {
                let g = galley(&p, &l, s, fam, px, sp, c);
                let (w, h) = (g.size().x / l.scale, g.size().y / l.scale);
                let x0 = x - w * an.x().to_factor();
                let y0 = y - h * an.y().to_factor();
                p.add(egui::epaint::TextShape::new(m.t(x0, y0), g, c).with_angle(ang));
                (w, h)
            };
            let inside = |x: f32, y: f32, w: f32, h: f32| lp.is_some_and(|q| q.x >= x && q.x <= x + w && q.y >= y && q.y <= y + h);
            let clicked = resp.clicked();
            let dbl = resp.double_clicked();
            // caja
            geom::fill(&p, &quad(16.0, 16.0, BW, BH), G3.gamma_multiply(a));
            geom::fill(&p, &quad(0.0, 0.0, BW, BH), N.gamma_multiply(a));
            geom::line(&p, &quad(-2.0, -2.0, BW + 4.0, BH + 4.0), true, l.stroke(4.0, B.gamma_multiply(a)));
            if a < 0.25 {
                return;
            }
            // título
            let lvl = match self.tab {
                0 => tx("NIVEL AMIGOS", "FRIENDS LEVEL"),
                1 => tx("NIVEL CON CÓDIGO", "WITH A CODE LEVEL"),
                2 => tx("NIVEL MIS PCS", "MY PCS LEVEL"),
                _ => tx(&format!("EXCEPCIÓN · {}", self.person.clone().unwrap_or_default().to_uppercase()), &format!("EXCEPTION · {}", self.person.clone().unwrap_or_default().to_uppercase())),
            };
            put(&format!("// {} · {lvl}", tx("ACCESOS", "ACCESS")), mono(), 14.0, 4.0, G4, 44.0, 28.0, Align2::LEFT_TOP);
            put(&tx("HORARIO Y LÍMITE", "SCHEDULE AND LIMIT"), bc(), 64.0, 0.0, B, 44.0, 46.0, Align2::LEFT_TOP);
            // pestañas
            let mut tabs = vec![tx("AMIGOS", "FRIENDS"), tx("CON CÓDIGO", "WITH A CODE"), tx("MIS PCS", "MY PCS")];
            if let Some(u) = &self.person {
                tabs.push(tx(&format!("EXCEPCIÓN · {}", u.to_uppercase()), &format!("EXCEPTION · {}", u.to_uppercase())));
            }
            let mut tx0 = 44.0;
            for (i, t) in tabs.iter().enumerate() {
                let g = galley(&p, &l, t, bc(), 20.0, 0.0, B);
                let w = g.size().x / l.scale + 28.0;
                let on = i == self.tab;
                let hov = inside(tx0, 132.0, w, 28.0);
                let q = skq(tx0, 132.0, w, 28.0, -12.0);
                if on {
                    geom::fill(&p, &q, B);
                } else {
                    geom::line(&p, &q, true, l.stroke(2.0, if hov { G5 } else { G3 }));
                }
                put(t, bc(), 20.0, 0.0, if on { N } else if hov { B } else { G5 }, tx0 + w / 2.0, 146.0, Align2::CENTER_CENTER);
                if hov && clicked && !on {
                    self.tab = i;
                    self.tab_at = Instant::now();
                    self.same = same_week(&self.weeks[i]);
                    sfx::play("mover");
                }
                tx0 += w + 8.0;
            }
            // horas
            for h in (0..=24).step_by(3) {
                put(&h.to_string(), mono(), 12.0, 0.0, G4, BAR_X + h as f32 / 24.0 * BAR_W, 200.0, Align2::LEFT_TOP);
            }
            let x_of = |min: u16| BAR_X + min as f32 / 1440.0 * BAR_W;
            let min_of = |x: f32| (((x - BAR_X) / BAR_W * 1440.0) / SNAP as f32).round().clamp(0.0, 1440.0 / SNAP as f32) as u16 * SNAP;
            // arrastre en curso
            if let Some((day, si, grab)) = self.drag {
                if ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(q) = lp {
                        let mut w = self.weeks[self.tab][day].clone();
                        let (lo, hi) = {
                            let mut lo = 0u16;
                            let mut hi = 1440u16;
                            for (k, (a, b)) in w.slots.iter().enumerate() {
                                if k == si {
                                    continue;
                                }
                                if *b <= w.slots[si].0 {
                                    lo = lo.max(*b);
                                }
                                if *a >= w.slots[si].1 {
                                    hi = hi.min(*a);
                                }
                            }
                            (lo, hi)
                        };
                        let mm = min_of(q.x);
                        let (a0, b0) = w.slots[si];
                        let nw = match grab {
                            Grab::Left => (mm.clamp(lo, b0 - SNAP), b0),
                            Grab::Right => (a0, mm.clamp(a0 + SNAP, hi)),
                            Grab::Move(off) => {
                                let len = b0 - a0;
                                let na = mm.saturating_sub(off).clamp(lo, hi - len);
                                (na, na + len)
                            }
                        };
                        if nw != (a0, b0) {
                            w.slots[si] = nw;
                            let slots = w.slots.clone();
                            self.edit(day, |d| d.slots = slots.clone());
                            sfx::nav("mover");
                        }
                    }
                } else {
                    self.drag = None;
                }
            }
            // días
            let dn = if en() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["L", "M", "X", "J", "V", "S", "D"] };
            let mut cursor = None;
            let mut tips: Vec<(String, f32, f32)> = Vec::new();
            for day in 0..7 {
                let cy = ROW0 + day as f32 * ROW_H;
                let ds = self.weeks[self.tab][day].clone();
                let off = ds.slots.is_empty();
                put(dn[day], bc(), 30.0, 0.0, if off { G4 } else { B }, 44.0, cy, Align2::LEFT_CENTER);
                let (by, bh) = (cy - 20.0, 40.0);
                let dim = if off { 0.35 } else { 1.0 };
                let cw = BAR_W / 24.0;
                for h in 0..24 {
                    geom::fill(&p, &skq(BAR_X + h as f32 * cw, by, cw - 2.0, bh, -10.0), D2.gamma_multiply(dim));
                }
                if day == self.sel {
                    geom::line(&p, &skq(BAR_X - 4.0, by - 4.0, BAR_W + 8.0, bh + 8.0, -10.0), true, l.stroke(3.0, B));
                }
                let row_hit = inside(BAR_X - 10.0, by - 4.0, BAR_W + 20.0, bh + 8.0);
                let mut on_block = false;
                for (si, (s0, s1)) in ds.slots.iter().enumerate() {
                    let (x0, x1) = (x_of(*s0), x_of(*s1));
                    let q = skq(x0, by, x1 - x0, bh, -10.0);
                    geom::fill(&p, &q, B);
                    for hx in [x0 + 4.0, x1 - 8.0] {
                        geom::fill(&p, &skq(hx, by + 6.0, 4.0, bh - 12.0, -10.0), N);
                    }
                    let lab = format!("{}–{}", hhmm(*s0), hhmm(*s1));
                    let lw = galley(&p, &l, &lab, bc(), 15.0, 0.0, N).size().x / l.scale;
                    let short = |m: u16| format!("{}:{:02}", m / 60, m % 60);
                    let lab2 = format!("{}–{}", short(*s0), short(*s1));
                    let lw2 = galley(&p, &l, &lab2, bc(), 12.0, 0.0, N).size().x / l.scale;
                    let shown = if x1 - x0 > lw + 24.0 {
                        put(&lab, bc(), 15.0, 0.0, N, (x0 + x1) / 2.0, cy, Align2::CENTER_CENTER);
                        true
                    } else if x1 - x0 > lw2 + 18.0 {
                        put(&lab2, bc(), 12.0, 0.0, N, (x0 + x1) / 2.0, cy, Align2::CENTER_CENTER);
                        true
                    } else {
                        false
                    };
                    // (si no cabe: encima, al pasar el ratón o mientras se arrastra)
                    let over = lp.is_some_and(|q| q.x >= x0 - 6.0 && q.x <= x1 + 6.0 && q.y >= by && q.y <= by + bh);
                    if !shown && (over || self.drag.is_some_and(|(dd, ss, _)| dd == day && ss == si)) {
                        tips.push((lab.clone(), (x0 + x1) / 2.0, by - 4.0));
                    }
                    // (al empezar a arrastrar cuenta dónde se pulsó, no dónde está ya el ratón)
                    let q0 = if resp.drag_started() { ctx.input(|i| i.pointer.press_origin()).map(inv).or(lp) } else { lp };
                    let hov = q0.is_some_and(|q| q.x >= x0 - 6.0 && q.x <= x1 + 6.0 && q.y >= by && q.y <= by + bh);
                    if hov && self.drag.is_none() {
                        on_block = true;
                        let q = q0.unwrap();
                        let edge = if q.x < x0 + 10.0 { Some(Grab::Left) } else if q.x > x1 - 10.0 { Some(Grab::Right) } else { None };
                        cursor = Some(if edge.is_some() { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grab });
                        if resp.drag_started() {
                            let g = edge.unwrap_or(Grab::Move(min_of(q.x).saturating_sub(*s0)));
                            self.drag = Some((day, si, g));
                            self.sel = day;
                        }
                        if dbl {
                            self.edit(day, |d| {
                                if si < d.slots.len() {
                                    d.slots.remove(si);
                                }
                            });
                            sfx::play("volver");
                        }
                    }
                    if self.drag.is_some_and(|(dd, ss, g)| dd == day && ss == si && g != Grab::Left && g != Grab::Right) {
                        cursor = Some(egui::CursorIcon::Grabbing);
                    }
                }
                if row_hit && clicked && !on_block && self.sel != day {
                    self.sel = day;
                    sfx::nav("mover");
                }
                // + TRAMO
                let mx = BAR_X + BAR_W + 20.0;
                let lab = tx("+ TRAMO", "+ SLOT");
                let g = galley(&p, &l, &lab, bc(), 15.0, 0.0, B);
                let mw = g.size().x / l.scale + 20.0;
                let hov = inside(mx, cy - 12.0, mw, 24.0);
                let q = skq(mx, cy - 12.0, mw, 24.0, -12.0);
                if hov {
                    geom::fill(&p, &q, B);
                    cursor = Some(egui::CursorIcon::PointingHand);
                } else {
                    let mut pts = q.clone();
                    pts.push(q[0]);
                    p.add(Shape::dashed_line(&pts, l.stroke(2.0, G4), l.s(5.0), l.s(4.0)));
                }
                put(&lab, bc(), 15.0, 0.0, if hov { N } else { G5 }, mx + mw / 2.0, cy, Align2::CENTER_CENTER);
                if hov && clicked {
                    self.sel = day;
                    self.add_slot(day);
                }
            }
            for (t, x, y) in tips {
                let g = galley(&p, &l, &t, bc(), 15.0, 0.0, N);
                let (w, h) = (g.size().x / l.scale + 14.0, 22.0);
                geom::fill(&p, &skq(x - w / 2.0, y - h, w, h, -12.0), B);
                put(&t, bc(), 15.0, 0.0, N, x, y - h / 2.0, Align2::CENTER_CENTER);
            }
            // límite al día
            let (lx, lw) = (1180.0, 340.0);
            let (w0, _) = put(&tx("LÍMITE AL DÍA", "DAILY LIMIT"), bc(), 24.0, 0.0, B, lx, 200.0, Align2::LEFT_TOP);
            let cabe = |s: &str, sp: f32, w: f32| galley(&p, &l, s, mono(), 12.0, sp, G5).size().x / l.scale <= w;
            let pista = tx("– / + CAMBIA 15 MIN", "– / + CHANGES 15 MIN");
            put(if cabe(&pista, 2.0, lw - w0 - 14.0) { &pista } else { "± 15 MIN" }, mono(), 12.0, 2.0, G4, lx + lw, 206.0, Align2::RIGHT_TOP);
            geom::fill(&p, &quad(lx, 235.0, lw, 2.0), G3);
            for day in 0..7 {
                let cy = LIM_ROW0 + day as f32 * ROW_H;
                let ds = self.weeks[self.tab][day].clone();
                put(dn[day], bc(), 22.0, 0.0, G5, lx, cy, Align2::LEFT_CENTER);
                let max = ds.minutes().max(15);
                for (k, (sx, sign)) in [(lx + 50.0, "–"), (lx + lw - 30.0, "+")].iter().enumerate() {
                    let hov = inside(*sx - 4.0, cy - 14.0, 34.0, 28.0);
                    geom::line(&p, &skq(*sx, cy - 12.0, 26.0, 24.0, -12.0), true, l.stroke(2.0, if hov { B } else { G3 }));
                    put(sign, bc(), 16.0, 0.0, if hov { B } else { G5 }, sx + 13.0, cy, Align2::CENTER_CENTER);
                    if hov {
                        cursor = Some(egui::CursorIcon::PointingHand);
                    }
                    if hov && clicked {
                        let new = if k == 0 {
                            match ds.limit {
                                None => Some(((max.saturating_sub(15)) / 15 * 15).max(15)),
                                Some(m) => Some(m.saturating_sub(15).max(15)),
                            }
                        } else {
                            match ds.limit {
                                None => None,
                                Some(m) if m + 15 >= max => None,
                                Some(m) => Some(m + 15),
                            }
                        };
                        self.edit(day, |d| d.limit = new);
                        sfx::play("mover");
                    }
                }
                let v = match ds.limit {
                    None => tx("SIN LÍMITE", "NO LIMIT"),
                    Some(m) if m < 60 => format!("{m} MIN"),
                    Some(m) if m % 60 == 0 => format!("{} H", m / 60),
                    Some(m) => format!("{} H {}", m / 60, m % 60),
                };
                put(&v, bc(), 30.0, 0.0, if ds.slots.is_empty() { G4 } else { B }, lx + 50.0 + (lw - 80.0) / 2.0 + 13.0, cy, Align2::CENTER_CENTER);
            }
            // resumen
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(1100.0);
            for (s, bold) in self.summary(d) {
                let mut f = egui::TextFormat { font_id: l.font(mono(), 15.0), color: if bold { B } else { G5 }, extra_letter_spacing: l.s(1.0), ..Default::default() };
                f.line_height = Some(l.s(24.0));
                job.append(&s, 0.0, f);
            }
            let g = p.layout_job(job);
            p.add(egui::epaint::TextShape::new(m.t(44.0, (BH - 30.0 - 16.0 - 14.0 - g.size().y / l.scale).min(690.0)), g, G5).with_angle(ang));
            // pie
            let fy = BH - 30.0 - 16.0;
            let swx = 44.0;
            let hov_sw = inside(swx, fy - 4.0, 280.0, 28.0);
            let c = if self.same || hov_sw { B } else { G4 };
            geom::line(&p, &quad(swx, fy + 2.0, 44.0, 20.0), true, l.stroke(2.0, c));
            geom::fill(&p, &quad(if self.same { swx + 21.0 } else { swx + 5.0 }, fy + 7.0, 18.0, 10.0), c);
            let (w1, _) = put(&tx("IGUAL TODOS LOS DÍAS", "SAME EVERY DAY"), mono(), 14.0, 2.0, G5, swx + 52.0, fy + 12.0, Align2::LEFT_CENTER);
            if hov_sw {
                cursor = Some(egui::CursorIcon::PointingHand);
            }
            if hov_sw && clicked {
                self.same = !self.same;
                if self.same {
                    let sel = self.sel;
                    self.edit(sel, |_| {});
                }
                sfx::play("interruptor");
            }
            // botones
            let lab_s = tx("GUARDAR [ENTER]", "SAVE [ENTER]");
            let lab_c = tx("COPIAR LUNES A TODOS", "COPY MONDAY TO ALL");
            let gs = galley(&p, &l, &lab_s, bc(), 24.0, 0.0, N);
            let gc = galley(&p, &l, &lab_c, bc(), 24.0, 0.0, B);
            let (ws, wc) = (gs.size().x / l.scale + 36.0, gc.size().x / l.scale + 36.0);
            let xs = BW - 44.0 - ws;
            let xc = xs - 22.0 - wc;
            // (la pista más larga que quepa hasta los botones)
            let px = swx + 52.0 + w1 + 22.0;
            for s in [tx("VARIOS TRAMOS POR DÍA · ARRASTRA BORDES · DOBLE CLIC BORRA", "SEVERAL SLOTS PER DAY · DRAG EDGES · DOUBLE CLICK DELETES"), tx("ARRASTRA BORDES · DOBLE CLIC BORRA", "DRAG EDGES · DOUBLE CLICK DELETES"), tx("DOBLE CLIC BORRA", "DOUBLE CLICK DELETES")] {
                if galley(&p, &l, &s, mono(), 14.0, 2.0, G5).size().x / l.scale <= xc - 20.0 - px {
                    put(&s, mono(), 14.0, 2.0, G5, px, fy + 12.0, Align2::LEFT_CENTER);
                    break;
                }
            }
            let hs = inside(xs, fy - 4.0, ws, 36.0);
            let hc = inside(xc, fy - 4.0, wc, 36.0);
            geom::fill(&p, &skq(xs + 5.0, fy - 1.0, ws, 34.0, -12.0), G3);
            geom::fill(&p, &skq(xs, fy - 6.0, ws, 34.0, -12.0), if hs { Color32::WHITE } else { B });
            put(&lab_s, bc(), 24.0, 0.0, N, xs + ws / 2.0, fy + 11.0, Align2::CENTER_CENTER);
            let qc = skq(xc, fy - 6.0, wc, 34.0, -12.0);
            if hc {
                geom::fill(&p, &qc, B);
            }
            geom::line(&p, &qc, true, l.stroke(2.0, B));
            put(&lab_c, bc(), 24.0, 0.0, if hc { N } else { B }, xc + wc / 2.0, fy + 11.0, Align2::CENTER_CENTER);
            if hs || hc {
                cursor = Some(egui::CursorIcon::PointingHand);
            }
            if hc && clicked {
                let mon = self.weeks[self.tab][0].clone();
                for x in self.week().iter_mut() {
                    *x = mon.clone();
                }
                self.dirty[self.tab] = true;
                sfx::play("confirmar");
            }
            if hs && clicked {
                out = Some(self.save());
            }
            // clic fuera de la caja = cerrar
            if clicked && lp.is_some_and(|q| q.x < 0.0 || q.y < 0.0 || q.x > BW || q.y > BH) {
                out = Some(Out::Close);
            }
            if let Some(c) = cursor {
                ctx.set_cursor_icon(c);
            }
        });
        match &out {
            Some(Out::Save(_)) => sfx::play("confirmar"),
            Some(Out::Close) => sfx::play("volver"),
            None => {}
        }
        out
    }

    fn save(&self) -> Out {
        Out::Save((0..4).filter(|i| self.dirty[*i]).map(|i| (i, self.weeks[i].clone())).collect())
    }
}
