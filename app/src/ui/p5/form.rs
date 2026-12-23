//! Lista de ajustes del rediseño (t_juego, u_pc, ajustes): grupos numerados, filas con texto,
//! botón, interruptor u opciones. ↑↓ / rueda eligen, Enter activa, ←→ cambian opciones.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub enum Row {
    /// «01  FICHA ———»
    Group(String),
    Text { title: String, help: String, value: String, hint: String },
    /// Como `Text` pero con puntos (contraseñas).
    Password { title: String, help: String, value: String },
    Button { title: String, help: String, label: String },
    /// Botón de peligro (placa rellena inclinada): desconectar, borrar…
    Danger { title: String, help: String, label: String },
    Switch { title: String, help: String, on: bool },
    Chips { title: String, help: String, opts: Vec<String>, cur: usize },
    /// Texto con explicación (se puede elegir para leer la ayuda), sin acción.
    Note { title: String, help: String },
    /// Solo texto (p. ej. un dato), sin interacción.
    Info { title: String, value: String },
    /// Barras (t_juego #med): (etiqueta, 0-100).
    Meters(Vec<(String, u8)>),
    /// Deslizador de rombos (u_pc #pista): ← → se mueve sin dar la vuelta.
    Track { help: String, opts: Vec<String>, cur: usize },
    /// Lecturas (u_pc #lect): (etiqueta, valor).
    Readout(Vec<(String, String)>),
}

impl Row {
    /// (título, ayuda) para la vista previa.
    pub fn texts(&self) -> (&str, &str) {
        match self {
            Row::Group(t) => (t, ""),
            Row::Text { title, help, .. } | Row::Password { title, help, .. } | Row::Button { title, help, .. } | Row::Danger { title, help, .. } | Row::Switch { title, help, .. } | Row::Chips { title, help, .. } | Row::Note { title, help } => (title, help),
            Row::Info { title, .. } => (title, ""),
            Row::Meters(_) | Row::Readout(_) => ("", ""),
            Row::Track { help, .. } => ("", help),
        }
    }

    pub fn interactive(&self) -> bool {
        !matches!(self, Row::Group(_) | Row::Info { .. } | Row::Meters(_) | Row::Readout(_))
    }
    /// Alto sin la ayuda.
    fn height(&self) -> f32 {
        match self {
            Row::Group(_) => 46.0,
            Row::Meters(_) => 40.0,
            Row::Track { .. } => 112.0,
            Row::Readout(_) => 66.0,
            _ => ALTO,
        }
    }
}

/// Alto de una fila con solo el título (zz24).
pub const ALTO: f32 = 48.0;

/// Ayudas que evitan un error: se ven siempre, aunque la fila no esté elegida.
fn importante(help: &str) -> bool {
    ["permiso de administrador", "admin permission", "Apaga este PC ahora", "Shuts this PC down now"].iter().any(|s| help.contains(s))
}

/// Qué ha pasado en una fila.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ev {
    /// Botón pulsado (o Enter en él).
    Pressed,
    /// Interruptor, opción o texto cambiados (el valor nuevo ya está en la fila).
    Changed,
}

#[derive(Default)]
pub struct Form {
    pub sel: usize,
    /// La ayuda de cada fila sale en otro sitio (Ajustes: a la derecha). Si no, debajo de la elegida.
    pub aparte: bool,
    /// Fila con el ratón encima (para enseñar su ayuda aparte), si lo último que se movió fue el ratón.
    pub encima: Option<usize>,
    scroll: f32,
    /// Para quien reutiliza el formulario en varias pestañas.
    pub tab: usize,
    id: String,
    /// Entrada de las filas (q2_ajustes «entra»): pestaña y cuándo empezó.
    born: Option<(usize, std::time::Instant)>,
    /// Último valor de cada fila de opciones y cuándo cambió («cam», 350 ms).
    chips: std::collections::HashMap<usize, (usize, std::time::Instant)>,
}

impl Form {
    pub fn new(id: &str) -> Self {
        Self { sel: 0, aparte: false, encima: None, scroll: 0.0, tab: 0, id: id.to_string(), born: None, chips: Default::default() }
    }

    /// Dibuja las filas en el área (x, y, w, h) del lienzo. Devuelve (fila, evento).
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &mut egui::Ui, l: &Lienzo, x: f32, y: f32, w: f32, h: f32, rows: &mut [Row], input: bool) -> Option<(usize, Ev)> {
        let ctx = ui.ctx().clone();
        let inter: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.interactive()).map(|(i, _)| i).collect();
        if inter.is_empty() {
            return None;
        }
        if !inter.contains(&self.sel) {
            self.sel = inter[0];
        }
        let typing = ctx.text_edit_focused();
        let pos = inter.iter().position(|i| *i == self.sel).unwrap_or(0);
        let mut out = None;
        if input && !typing {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
            let mut np = pos as isize + k(Key::ArrowDown) as isize - k(Key::ArrowUp) as isize;
            np += scroll_steps(&ctx, &format!("form_{}", self.id)).signum() as isize;
            let np = np.clamp(0, inter.len() as isize - 1) as usize;
            if np != pos {
                self.sel = inter[np];
                self.encima = None;
                sfx::nav("mover");
            }
            let (left, right, enter) = (k(Key::ArrowLeft) > 0, k(Key::ArrowRight) > 0, k(Key::Enter) > 0 || k(Key::Space) > 0);
            match &mut rows[self.sel] {
                Row::Track { opts, cur, .. } if left || right => {
                    let nc = if right { (*cur + 1).min(opts.len() - 1) } else { cur.saturating_sub(1) };
                    if nc != *cur {
                        *cur = nc;
                        sfx::play("interruptor");
                        out = Some((self.sel, Ev::Changed));
                    }
                }
                Row::Chips { opts, cur, .. } if left || right => {
                    let n = opts.len();
                    *cur = if right { (*cur + 1) % n } else { (*cur + n - 1) % n };
                    sfx::play("interruptor");
                    out = Some((self.sel, Ev::Changed));
                }
                Row::Switch { on, .. } if enter => {
                    *on = !*on;
                    sfx::play("interruptor");
                    out = Some((self.sel, Ev::Changed));
                }
                Row::Button { .. } | Row::Danger { .. } if enter => {
                    sfx::play("confirmar");
                    out = Some((self.sel, Ev::Pressed));
                }
                Row::Text { .. } | Row::Password { .. } if enter => {
                    // (el mismo Enter no debe llegar al campo: lo cerraría al momento)
                    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: Key::Enter | Key::Space, .. } | egui::Event::Text(_))));
                    ctx.memory_mut(|m| m.request_focus(egui::Id::new(("p5tf", format!("{}_{}", self.id, self.sel)))));
                }
                _ => {}
            }
        } else if typing && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(("p5tf", format!("{}_{}", self.id, self.sel)))));
        }

        // la ayuda que se enseña en la lista y lo que ocupa
        let ayudas: Vec<Option<std::sync::Arc<egui::Galley>>> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let help = r.texts().1;
                let ve = !help.is_empty() && !matches!(r, Row::Track { .. }) && (importante(help) || (!self.aparte && i == self.sel));
                ve.then(|| ayuda(ui.painter(), l, help, if i == self.sel { G3 } else { G5 }, w - 44.0))
            })
            .collect();
        let altos: Vec<f32> = rows.iter().zip(&ayudas).map(|(r, a)| r.height() + a.as_ref().map(|g| g.size().y / l.scale + 8.0).unwrap_or(0.0)).collect();
        // desplazamiento: que la elegida se vea
        let mut tops = Vec::with_capacity(rows.len());
        let mut acc = 0.0;
        for h in altos.iter() {
            tops.push(acc);
            acc += h + 6.0;
        }
        let total = acc;
        let st = tops[self.sel];
        let sh = altos[self.sel];
        let mut target = self.scroll;
        if st - target < 40.0 {
            target = (st - 40.0).max(0.0);
        }
        if st + sh - target > h - 20.0 {
            target = st + sh - h + 20.0;
        }
        target = target.clamp(0.0, (total - h).max(0.0));
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        self.scroll += (target - self.scroll) * if reduce_motion() { 1.0 } else { 1.0 - (-dt * 14.0).exp() };
        if (target - self.scroll).abs() > 0.3 {
            ctx.request_repaint();
        }

        let p = ui.painter().with_clip_rect(l.r(x - 10.0, y, w + 30.0, h).intersect(ui.clip_rect()));
        if self.born.is_none_or(|b| b.0 != self.tab) {
            self.born = Some((self.tab, std::time::Instant::now() + super::trans::reveal_left()));
        }
        let bel = if reduce_motion() { 99.0 } else { self.born.map(|b| b.1.elapsed().as_secs_f32()).unwrap_or(99.0) };
        if bel < 1.0 {
            ctx.request_repaint();
        }
        if !ui.rect_contains_pointer(l.r(x, y, w, h)) {
            self.encima = None;
        }
        let x0 = x;
        let mut num = 0;
        let rects: Vec<(usize, Rect)> = Vec::new();
        let _ = rects;
        for (i, r) in rows.iter_mut().enumerate() {
            let ry = y + tops[i] - self.scroll;
            let rh = altos[i];
            if ry + rh < y - 10.0 || ry > y + h + 10.0 {
                if let Row::Group(_) = r {
                    num += 1;
                }
                continue;
            }
            let on = i == self.sel;
            if r.interactive() && ui.rect_contains_pointer(l.r(x, ry.max(y), w, rh.min(y + h - ry))) && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.encima = Some(i);
            }
            let rid = format!("{}_{}", self.id, i);
            // entrada: desde la izquierda, 450 ms, escalonadas 40 ms (hasta la 8.ª)
            let ke = ease(((bel - (i.min(8)) as f32 * 0.04) / 0.45).clamp(0.0, 1.0));
            let x = x0 - 40.0 * (1.0 - ke);
            let veil = 1.0 - ke;
            match r {
                Row::Group(label) => {
                    num += 1;
                    group_header(&p, l, x, ry + 10.0, w, &format!("{num:02}"), label);
                }
                Row::Note { title, .. } => {
                    if setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid).clicked() {
                        self.sel = i;
                    }
                    text(&p, l, x + w - 34.0, ry + ALTO / 2.0, Align2::CENTER_CENTER, "?", bc(), 24.0, 0.0, if on { G3 } else { G4 });
                }
                Row::Track { help, opts, cur } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, "", None, on, &rid);
                    if resp.clicked() {
                        self.sel = i;
                    }
                    let n = opts.len().max(2) as f32;
                    let (x0r, x1r) = (x + 40.0, x + w - 40.0);
                    let sx = |j: f32| x0r + (x1r - x0r) * j / (n - 1.0);
                    let rail_y = ry + 30.0;
                    p.rect_filled(egui::Rect::from_min_max(l.p(x0r, rail_y - 2.0), l.p(x1r, rail_y + 2.0)), 0.0, if on { Color32::from_rgb(0xB4, 0xB4, 0xBA) } else { Color32::from_rgb(0x2A, 0x2A, 0x2E) });
                    let diamond = |c: Pos2, r: f32| vec![c + l.v(0.0, -r), c + l.v(r, 0.0), c + l.v(0.0, r), c + l.v(-r, 0.0)];
                    for (j, o) in opts.iter().enumerate() {
                        let c = l.p(sx(j as f32), rail_y);
                        let s = j == *cur;
                        let (fill, stroke) = match (on, s) {
                            (false, true) => (B, B),
                            (false, false) => (N, Color32::from_rgb(0x3A, 0x3A, 0x40)),
                            (true, true) => (N, N),
                            (true, false) => (B, Color32::from_rgb(0x9A, 0x9A, 0xA0)),
                        };
                        p.add(Shape::convex_polygon(diamond(c, 12.0), fill, l.stroke(3.0, stroke)));
                        let col = match (on, s) { (false, true) => B, (false, false) => G4, (true, true) => N, (true, false) => Color32::from_rgb(0x77, 0x77, 0x7F) };
                        let hit = egui::Rect::from_center_size(c + l.v(0.0, 20.0), l.v((x1r - x0r) / (n - 1.0), 60.0));
                        let rc = ui.interact(hit, ui.id().with((&rid, "st", j)), egui::Sense::click());
                        hover_own(&rc);
                        if rc.clicked() && !s {
                            self.sel = i;
                            *cur = j;
                            sfx::play("interruptor");
                            out = Some((i, Ev::Changed));
                        }
                        let (tx_, al) = if j == 0 { (sx(0.0) - 24.0, Align2::LEFT_CENTER) } else if j + 1 == opts.len() { (sx(j as f32) + 24.0, Align2::RIGHT_CENTER) } else { (sx(j as f32), Align2::CENTER_CENTER) };
                        text(&p, l, tx_, rail_y + 36.0, al, o, bc(), 17.0, 0.0, col);
                    }
                    // marcador: rombo hueco que se desliza (0,45 s)
                    let mk = ctx.animate_value_with_time(egui::Id::new((&rid, "mk")), *cur as f32, 0.45);
                    let c = l.p(sx(mk), rail_y);
                    p.add(Shape::closed_line(diamond(c, 24.0), l.stroke(4.0, if on { N } else { B })));
                    if !help.is_empty() {
                        let g = galley_fit(&p, l, help, super::inter(), 18.0, 0.0, if on { G3 } else { G5 }, w - 36.0);
                        let pc = p.with_clip_rect(l.r(x, ry, w, rh).intersect(p.clip_rect()));
                        pc.galley(l.p(x + 18.0, ry + rh - 4.0) - egui::vec2(0.0, g.size().y), g, G4);
                    }
                }
                Row::Readout(vs) => {
                    let n = vs.len().max(1) as f32;
                    let gap = 10.0;
                    let bw = (w - 10.0 - gap * (n - 1.0)) / n;
                    for (k, (lab, v)) in vs.iter().enumerate() {
                        let bx = x + 10.0 + k as f32 * (bw + gap);
                        let br = l.r(bx, ry + 2.0, bw, rh - 6.0);
                        p.add(Shape::convex_polygon(skew_quad(br, -8.0).to_vec(), Color32::from_rgb(0x14, 0x14, 0x16), Stroke::NONE));
                        text(&p, l, bx + 14.0, ry + 16.0, Align2::LEFT_CENTER, lab, mono(), 12.0, 2.0, G4);
                        let pc = p.with_clip_rect(br.intersect(p.clip_rect()));
                        text(&pc, l, bx + 14.0, ry + 42.0, Align2::LEFT_CENTER, v, bc(), 28.0, 0.0, B);
                    }
                }
                Row::Meters(ms) => {
                    let n = ms.len().max(1) as f32;
                    let gap = 26.0;
                    let bw = (w - 32.0 - gap * (n - 1.0)) / n;
                    for (k, (lab, v)) in ms.iter().enumerate() {
                        let bx = x + 16.0 + k as f32 * (bw + gap);
                        text(&p, l, bx, ry + 8.0, Align2::LEFT_CENTER, lab, mono(), 12.0, 2.0, G4);
                        text(&p, l, bx + bw, ry + 8.0, Align2::RIGHT_CENTER, &v.to_string(), mono(), 12.0, 2.0, B);
                        let vv = ctx.animate_value_with_time(egui::Id::new((&rid, "m", k)), *v as f32, 0.6);
                        let br = l.r(bx, ry + 18.0, bw, 10.0);
                        geom::fill(&p, &skew_quad(br, -20.0), Color32::from_rgb(0x1F, 0x1F, 0x22));
                        let fr = l.r(bx, ry + 18.0, bw * vv / 100.0, 10.0);
                        geom::fill(&p, &skew_quad(fr, -20.0), B);
                    }
                }
                Row::Info { title, value } => {
                    let g = galley(&p, l, title, bc(), 21.0, 0.0, G5);
                    // (el valor —p. ej. «INVITACIÓN ENVIADA A …» con varios nombres— cabe en lo que deja el
                    // título, en dos líneas como mucho: antes se montaba encima y se salía de la fila)
                    let maxv = (w - g.size().x / l.scale - 18.0 - 18.0 - 30.0).max(120.0);
                    let gv = super::galley_wrap(&p, l, value, mono(), 16.0, 2.0, B, maxv, 2);
                    let vw = gv.size().x / l.scale;
                    let pc = p.with_clip_rect(l.r(x, ry, w - vw - 40.0, rh).intersect(p.clip_rect()));
                    pc.galley(l.p(x + 18.0, ry + rh / 2.0) - egui::vec2(0.0, g.size().y / 2.0), g, G5);
                    p.galley(Align2::RIGHT_CENTER.anchor_size(l.p(x + w - 18.0, ry + rh / 2.0), gv.size()).min, gv, B);
                }
                Row::Password { title,  value, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    let fid = egui::Id::new(("p5tf", rid.clone()));
                    if resp.clicked() {
                        self.sel = i;
                        ctx.memory_mut(|m| m.request_focus(fid));
                    }
                    let fr = l.r(x + w - 330.0, ry + ALTO / 2.0 - 16.0, 310.0, 30.0);
                    let te = egui::TextEdit::singleline(value).id(fid).password(true).frame(egui::Frame::NONE).font(l.font(mono(), 17.0)).text_color(if on { N } else { B }).horizontal_align(egui::Align::RIGHT).desired_width(fr.width());
                    let tr = ui.put(fr, te);
                    p.line_segment([l.p(x + w - 330.0, ry + ALTO / 2.0 + 14.0), l.p(x + w - 20.0, ry + ALTO / 2.0 + 14.0)], l.stroke(2.0, if on { N } else { G4 }));
                    if tr.changed() {
                        out = Some((i, Ev::Changed));
                    }
                    if tr.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                        out = Some((i, Ev::Pressed));
                    }
                    if tr.gained_focus() {
                        self.sel = i;
                    }
                }
                Row::Text { title, value, hint, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    if resp.clicked() {
                        self.sel = i;
                        ctx.memory_mut(|m| m.request_focus(egui::Id::new(("p5tf", rid.clone()))));
                    }
                    let fid = egui::Id::new(("p5tf", rid.clone()));
                    let fr = l.r(x + w - 330.0, ry + ALTO / 2.0 - 16.0, 310.0, 30.0);
                    let col = if on { N } else { B };
                    let te = egui::TextEdit::singleline(value)
                        .id(fid)
                        .frame(egui::Frame::NONE)
                        .font(l.font(mono(), 17.0))
                        .text_color(col)
                        .horizontal_align(egui::Align::RIGHT)
                        .hint_text(egui::RichText::new(hint.as_str()).color(if on { G3 } else { G4 }).font(l.font(mono(), 17.0)))
                        .desired_width(fr.width());
                    let tr = ui.put(fr, te);
                    p.line_segment([l.p(x + w - 330.0, ry + ALTO / 2.0 + 14.0), l.p(x + w - 20.0, ry + ALTO / 2.0 + 14.0)], l.stroke(2.0, if on { N } else { G4 }));
                    if tr.changed() {
                        out = Some((i, Ev::Changed));
                    }
                    if tr.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                        out = Some((i, Ev::Pressed));
                    }
                    if tr.gained_focus() {
                        self.sel = i;
                    }
                }
                Row::Button { title,  label, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    let g = galley(&p, l, label, bc(), 19.0, 0.0, if on { N } else { B });
                    let bw = g.size().x / l.scale + 28.0;
                    let br = l.r(x + w - bw - 18.0, ry + ALTO / 2.0 - 15.0, bw, 30.0);
                    p.rect_stroke(br, 0.0, l.stroke(2.0, if on { N } else { B }), egui::StrokeKind::Inside);
                    p.galley(br.center() - g.size() / 2.0, g, B);
                    if resp.clicked() {
                        self.sel = i;
                        sfx::play("confirmar");
                        out = Some((i, Ev::Pressed));
                    }
                }
                Row::Danger { title,  label, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    let (bg, fg) = if on { (N, B) } else { (B, N) };
                    let g = galley(&p, l, label, bcb(), 20.0, 0.0, fg);
                    let bw = g.size().x / l.scale + 40.0;
                    let br = l.r(x + w - bw - 22.0, ry + ALTO / 2.0 - 17.0, bw, 34.0);
                    let q = skew_quad(br, -10.0).to_vec();
                    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), G3, Stroke::NONE));
                    p.add(Shape::convex_polygon(q, bg, Stroke::NONE));
                    p.galley(br.center() - g.size() / 2.0, g, fg);
                    if resp.clicked() {
                        self.sel = i;
                        sfx::play("confirmar");
                        out = Some((i, Ev::Pressed));
                    }
                }
                Row::Switch { title, on: v, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    let sx = x + w - 84.0;
                    let sy = ry + ALTO / 2.0 - 15.0;
                    let r2 = l.r(sx, sy, 66.0, 30.0);
                    let col = if on { N } else if *v { B } else { G4 };
                    p.rect_stroke(r2, 0.0, l.stroke(3.0, col), egui::StrokeKind::Inside);
                    let kn = if *v { l.r(sx + 34.0, sy + 8.0, 24.0, 12.0) } else { l.r(sx + 8.0, sy + 8.0, 24.0, 12.0) };
                    p.rect_filled(kn, 0.0, col);
                    if resp.clicked() {
                        self.sel = i;
                        *v = !*v;
                        sfx::play("interruptor");
                        out = Some((i, Ev::Changed));
                    }
                }
                Row::Chips { title, opts, cur, .. } => {
                    let resp = setting_row(ui, &p, l, x, ry, w, rh, title, ayudas[i].clone(), on, &rid);
                    if resp.clicked() {
                        self.sel = i;
                    }
                    let cy = ry + ALTO / 2.0 - 14.0;
                    let e = self.chips.entry(i).or_insert((*cur, std::time::Instant::now() - std::time::Duration::from_secs(1)));
                    if e.0 != *cur {
                        *e = (*cur, std::time::Instant::now());
                    }
                    let kc = (e.1.elapsed().as_secs_f32() / 0.35).clamp(0.0, 1.0);
                    if kc < 1.0 {
                        ctx.request_repaint();
                    }
                    if let Some(c) = chips_select_on(ui, &p, l, x + w - 16.0 + 12.0 * (1.0 - ease(kc)), cy, opts, *cur, &rid, on) {
                        self.sel = i;
                        *cur = c;
                        out = Some((i, Ev::Changed));
                    }
                }
            }
            if veil > 0.0 {
                p.rect_filled(l.r(x0 - 12.0, ry - 2.0, w + 34.0, rh + 4.0), 0.0, N.gamma_multiply(veil));
            }
        }
        // bordes con degradado: lo que queda cortado arriba o abajo se funde con el fondo
        let fade = |p: &egui::Painter, top: f32, solid_up: bool| {
            let r = l.r(x - 10.0, top, w + 30.0, 40.0);
            let (a, b) = if solid_up { (N, Color32::TRANSPARENT) } else { (Color32::TRANSPARENT, N) };
            let mut m = egui::Mesh::default();
            m.colored_vertex(r.left_top(), a);
            m.colored_vertex(r.right_top(), a);
            m.colored_vertex(r.right_bottom(), b);
            m.colored_vertex(r.left_bottom(), b);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(m));
        };
        if self.scroll > 1.0 {
            fade(&p, y, true);
        }
        if total - self.scroll > h + 1.0 {
            fade(&p, y + h - 40.0, false);
        }
        // barra de desplazamiento fina si no cabe
        if total > h {
            let bh = h * h / total;
            let by = y + (h - bh) * (self.scroll / (total - h)).clamp(0.0, 1.0);
            p.rect_filled(l.r(x + w + 14.0, by, 4.0, bh), 0.0, G4);
        }
        out
    }
}
