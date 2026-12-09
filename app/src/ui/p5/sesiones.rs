//! Lista de sesiones (diseño `zz14_sesiones.html`): el diálogo blanco de «MIS SESIONES» y el
//! historial de Compartir. Filas de 40 agrupadas por mes (banda con el mes, raya y cuántas), el
//! desplazamiento se acerca suave al destino, el mes de arriba se queda pegado y el siguiente lo
//! empuja, fundidos y «▲ N MÁS / ▼ N MÁS» cuando hay filas ocultas, barra inclinada, contador
//! «31–42 DE 87» y una estela de rayas que aparece con la velocidad.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

/// Una sesión de la lista. `start` (unix) sirve para agruparlas por mes y escribir «CUÁNDO».
#[derive(Clone, Debug)]
pub struct Fila {
    pub start: u64,
    pub what: String,
    pub dur: String,
    pub who: String,
}

/// Textos del diálogo (cambian entre «MIS SESIONES» y el historial de Compartir).
pub struct Textos {
    pub title: String,
    pub note: String,
    pub heads: [String; 4],
    pub empty: String,
}

/// Estado de la lista: desplazamiento actual y destino (px del lienzo), fila elegida y la
/// opacidad de los fundidos de arriba y abajo.
#[derive(Clone, Copy, Default)]
pub struct Lista {
    y: f32,
    target: f32,
    sel: usize,
    fade_up: f32,
    fade_down: f32,
}

const RH: f32 = 40.0;
const VH: f32 = 500.0;
const VW: f32 = 1080.0;
/// Columnas (desde el borde izquierdo del visor, x 40 del diálogo).
const COLS: [f32; 4] = [0.0, 190.0, 760.0, 890.0];
const LINEA_FILA: Color32 = Color32::from_rgb(0xC9, 0xC9, 0xCC);
const PISTA: Color32 = Color32::from_rgb(0xD8, 0xD8, 0xDA);

enum It {
    Mes(usize),
    Fila(usize),
}

fn month_name(m: u32) -> &'static str {
    const ES: [&str; 12] = ["ENERO", "FEBRERO", "MARZO", "ABRIL", "MAYO", "JUNIO", "JULIO", "AGOSTO", "SEPTIEMBRE", "OCTUBRE", "NOVIEMBRE", "DICIEMBRE"];
    const EN: [&str; 12] = ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
    let i = (m.clamp(1, 12) - 1) as usize;
    if en() { EN[i] } else { ES[i] }
}

/// Sesiones de ejemplo para las capturas (`PUENTE_P5_SESIONES=1`): 87 en cuatro meses, como el diseño.
pub fn muestra() -> Option<Vec<Fila>> {
    std::env::var_os("PUENTE_P5_SESIONES")?;
    let pcs = ["PC-Salón", "Portátil", "PC-Estudio", "PC-Ana"];
    let games = ["Iron Tide", "Hollow Signal", "Rally Dust", "Neon Harbor", "Ashfall Keep", "Pocket Derby"];
    let who = ["solo", "Ana", "Ana, Marcos", "Marcos", "Lucía", "solo", "solo"];
    let mut rnd: u64 = 7;
    let mut r = |n: u64| {
        rnd = (rnd * 9301 + 49297) % 233280;
        rnd * n / 233280
    };
    let now = crate::store::now_secs();
    let mut v = Vec::new();
    // (cuatro meses hacia atrás, unas 3 sesiones por semana y alguna más en noviembre)
    let per = [14u64, 31, 26, 16];
    for (k, n) in per.iter().enumerate() {
        let month_end = now.saturating_sub(k as u64 * 30 * 86400);
        for i in 0..*n {
            let start = month_end.saturating_sub(i * 30 * 86400 / n + r(5) * 3600);
            let d = r(3) * 3600 + r(60) * 60 + 60;
            v.push(Fila { start, what: format!("{} · {}", pcs[r(4) as usize], games[r(6) as usize]), dur: crate::profile::duration_text(d), who: who[r(7) as usize].to_string() });
        }
    }
    v.sort_by(|a, b| b.start.cmp(&a.start));
    Some(v)
}

/// Diálogo blanco (360,170 · 1200×740) con la lista. Devuelve true si hay que cerrarlo.
#[allow(clippy::too_many_arguments)]
pub fn dialog(ctx: &egui::Context, l: &Lienzo, screen: Rect, a: &Anim, st: &mut Lista, rows: &[Fila], tx: &Textos, id: &str) -> bool {
    let fresh = a.start.elapsed().as_secs_f32() < 0.05;
    let r = l.r(360.0, 170.0, 1200.0, 740.0);
    let mut close = false;
    egui::Area::new(egui::Id::new(id)).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_min_size(screen.size());
        let fg = ui.painter().clone();
        dialog_box(&fg, l, screen, r, a);
        a.tick(ctx);
        let o = l.inv(r.min);
        text(&fg, l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx.title, bc(), 40.0, 0.0, N);
        text(&fg, l, o.x + 40.0, o.y + 90.0, Align2::LEFT_CENTER, &tx.note, inter(), 17.0, 0.0, G3);
        for (j, h) in tx.heads.iter().enumerate() {
            text(&fg, l, o.x + 40.0 + COLS[j], o.y + 130.0, Align2::LEFT_CENTER, h, mono(), 12.0, 3.0, G4);
        }
        if rows.is_empty() {
            text(&fg, l, o.x + 40.0, o.y + 176.0, Align2::LEFT_CENTER, &tx.empty, inter(), 20.0, 0.0, G3);
        } else {
            st.ui(ui, &fg, l, o, rows, !fresh, id);
        }
        let (rc, w) = button_light(ui, &fg, l, o.x + 40.0, o.y + 680.0, &if en() { "CLOSE [ESC]".to_string() } else { "CERRAR [ESC]".to_string() }, true, 22.0, &format!("{id}_x"));
        let hint = if en() { "↑↓ / WHEEL SCROLL · PG UP / PG DN JUMP · HOME / END" } else { "↑↓ / RUEDA DESPLAZAR · RE PÁG / AV PÁG SALTAR · INICIO / FIN" };
        text(&fg, l, (o.x + 250.0).max(o.x + 40.0 + w + 20.0), o.y + 697.0, Align2::LEFT_CENTER, hint, mono(), 13.0, 3.0, G4);
        if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::H))) {
            close = true;
        }
    });
    close
}

impl Lista {
    /// Pinta la lista dentro del diálogo de origen `o` (lienzo). `input` = atender teclas y rueda.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, o: Pos2, rows: &[Fila], input: bool, id: &str) {
        let ctx = ui.ctx().clone();
        let (vx, vy) = (o.x + 40.0, o.y + 146.0);
        let tot = rows.len();
        // ---- líneas: banda de cada mes y sus filas (las filas llegan de la más nueva a la más vieja)
        let off = crate::xp::utc_offset();
        let mut items: Vec<It> = Vec::with_capacity(tot + 8);
        let mut months: Vec<(String, usize)> = Vec::new();
        let mut whens: Vec<String> = Vec::with_capacity(tot);
        let mut last = None;
        for (i, f) in rows.iter().enumerate() {
            let (y, m, d, h, mi) = local_date_off(f.start, off);
            if last != Some((y, m)) {
                last = Some((y, m));
                months.push((format!("{} {y}", month_name(m)), 0));
                items.push(It::Mes(months.len() - 1));
            }
            if let Some(k) = months.last_mut() {
                k.1 += 1;
            }
            whens.push(format!("{d:02}/{m:02} {h:02}:{mi:02}"));
            items.push(It::Fila(i));
        }
        let line_of = |i: usize| items.iter().position(|x| matches!(x, It::Fila(j) if *j == i)).unwrap_or(0);
        let total_h = items.len() as f32 * RH;
        let max = (total_h - VH).max(0.0);
        self.sel = self.sel.min(tot.saturating_sub(1));

        // ---- entrada: rueda = 3 filas; ↑↓ elige; RePág/AvPág = 11; Inicio/Fin
        if input {
            let st = scroll_steps(&ctx, id);
            if st != 0 {
                self.target += st as f32 * RH * 3.0;
            }
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            let before = self.sel;
            let mut moved = false;
            if k(Key::ArrowDown) {
                self.sel = (self.sel + 1).min(tot - 1);
                moved = true;
            }
            if k(Key::ArrowUp) {
                self.sel = self.sel.saturating_sub(1);
                moved = true;
            }
            if k(Key::PageDown) {
                self.sel = (self.sel + 11).min(tot - 1);
                moved = true;
            }
            if k(Key::PageUp) {
                self.sel = self.sel.saturating_sub(11);
                moved = true;
            }
            if k(Key::Home) {
                self.sel = 0;
                moved = true;
            }
            if k(Key::End) {
                self.sel = tot - 1;
                moved = true;
            }
            // clic en una fila: la elige (sin widget propio: el foco del mando le pintaba esquinas)
            let vr = l.r(vx, vy, VW, VH);
            let click = ctx.input(|i| if i.pointer.primary_clicked() { i.pointer.interact_pos() } else { None });
            if let Some(pos) = click.filter(|p| vr.contains(*p)) {
                let j = ((l.inv(pos).y - vy + self.y) / RH).floor().max(0.0) as usize;
                if let Some(It::Fila(i)) = items.get(j) {
                    self.sel = *i;
                    sfx::play("mover");
                }
            }
            if moved {
                if self.sel != before {
                    sfx::play("mover");
                }
                // que la elegida se vea (con una línea de margen arriba y abajo)
                let at = line_of(self.sel) as f32 * RH;
                if at < self.target + RH {
                    self.target = at - RH;
                }
                if at > self.target + VH - 2.0 * RH {
                    self.target = at - VH + 2.0 * RH;
                }
            }
        }
        self.target = self.target.clamp(0.0, max);

        // ---- suavizado: y += (destino − y)·0.18 por fotograma (a 60 fps; igual a otros ritmos)
        let dt = ctx.input(|i| i.stable_dt).clamp(1.0 / 240.0, 0.1);
        let frames = dt * 60.0;
        let prev = self.y;
        self.y += (self.target - self.y) * (1.0 - (1.0 - 0.18f32).powf(frames));
        if (self.target - self.y).abs() < 0.3 {
            self.y = self.target;
        }
        let vel = (self.y - prev) / frames;
        let y = self.y;

        // ---- filas
        let clip_v = l.r(vx - 20.0, vy, VW + 40.0, VH).intersect(p.clip_rect());
        let pv = p.with_clip_rect(clip_v);
        let first = (y / RH).floor().max(0.0) as usize;
        let last_vis = (((y + VH) / RH).ceil() as usize).min(items.len());
        for (j, it) in items.iter().enumerate().take(last_vis).skip(first) {
            let top = vy + j as f32 * RH - y;
            match it {
                It::Mes(k) => band(&pv, l, vx, top, &months[*k]),
                It::Fila(i) => {
                    let f = &rows[*i];
                    let sel = *i == self.sel;
                    let ink = if sel { B } else { N };
                    pv.line_segment([l.p(vx, top), l.p(vx + VW, top)], l.stroke(1.0, if sel { N } else { LINEA_FILA }));
                    if sel {
                        pv.add(Shape::convex_polygon(skew_quad(l.r(vx - 14.0, top, VW + 28.0, RH), -8.0).to_vec(), N, Stroke::NONE));
                    }
                    let cy = top + RH / 2.0;
                    let cells: [(&str, FontFamily, f32, f32); 4] = [(&whens[*i], mono(), 14.0, 190.0), (&f.what, inter(), 17.0, 554.0), (&f.dur, mono(), 14.0, 130.0), (&f.who, mono(), 14.0, 190.0)];
                    for (c, (s, fam, px, w)) in cells.into_iter().enumerate() {
                        let cl = pv.with_clip_rect(l.r(vx + COLS[c], top, w, RH).intersect(clip_v));
                        text(&cl, l, vx + COLS[c], cy, Align2::LEFT_CENTER, s, fam, px, 0.0, ink);
                    }
                }
            }
        }

        // ---- fundidos (solo si hay filas ocultas por ese lado)
        let de = items.iter().skip(first).find_map(|x| if let It::Fila(i) = x { Some(*i + 1) } else { None }).unwrap_or(1);
        let ha = (de + 11).min(tot);
        let (above, below) = (de - 1, tot - ha);
        let step = dt / 0.25;
        let approach = |v: f32, on: bool| if on { (v + step).min(1.0) } else { (v - step).max(0.0) };
        self.fade_up = approach(self.fade_up, above > 0);
        self.fade_down = approach(self.fade_down, below > 0);
        let fade = |y0: f32, down: bool, a: f32| {
            if a <= 0.0 {
                return;
            }
            // (un poco más ancho que el visor: tapa también la fila elegida, que sobresale 14 px)
            let rr = l.r(vx - 20.0, y0, VW + 40.0, 70.0);
            let solid = B.gamma_multiply(a);
            let (c0, c1) = if down { (Color32::TRANSPARENT, solid) } else { (solid, Color32::TRANSPARENT) };
            let mut m = egui::Mesh::default();
            m.colored_vertex(rr.left_top(), c0);
            m.colored_vertex(rr.right_top(), c0);
            m.colored_vertex(rr.right_bottom(), c1);
            m.colored_vertex(rr.left_bottom(), c1);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
        };
        fade(vy + 40.0, false, self.fade_up);
        fade(vy + 430.0, true, self.fade_down);

        // ---- mes pegado arriba: el de la primera línea; el siguiente lo empuja al llegar
        let mut cur = 0;
        let mut next = None;
        for (j, it) in items.iter().enumerate() {
            if let It::Mes(k) = it {
                if j as f32 * RH <= y {
                    cur = *k;
                } else if next.is_none() {
                    next = Some(j as f32 * RH - y);
                }
            }
        }
        let push = match next {
            Some(n) if n < RH => n - RH,
            _ => 0.0,
        };
        let pp = p.with_clip_rect(l.r(vx, vy, VW, VH).intersect(p.clip_rect()));
        pp.rect_filled(l.r(vx, vy + push, VW, RH), 0.0, B);
        band(&pp, l, vx, vy + push, &months[cur]);

        // ---- «▲ N MÁS» / «▼ N MÁS»
        let more = |cy_top: f32, s: String, a: f32| {
            if a <= 0.0 {
                return;
            }
            let g = galley(p, l, &s, bcb(), 15.0, 0.0, B.gamma_multiply(a));
            let w = g.size().x / l.scale + 24.0;
            let rr = l.r(o.x + 1104.0 - w, cy_top, w, 20.0);
            p.add(Shape::convex_polygon(skew_quad(rr, -10.0).to_vec(), N.gamma_multiply(a), Stroke::NONE));
            p.galley(rr.center() - g.size() / 2.0, g, B.gamma_multiply(a));
        };
        let (up_s, down_s) = if en() { (format!("▲ {above} MORE"), format!("▼ {below} MORE")) } else { (format!("▲ {above} MÁS"), format!("▼ {below} MÁS")) };
        more(o.y + 190.0, up_s, self.fade_up);
        more(o.y + 618.0, down_s, self.fade_down);

        // ---- barra vertical (el usuario la quiere recta, no inclinada)
        let (tx0, ty0) = (o.x + 1146.0, vy);
        let k = 0.0;
        let mid = ty0 + VH / 2.0;
        let sk = |x: f32, yy: f32| l.p(x + (mid - yy) * k, yy);
        let quad = |y0: f32, h: f32| vec![sk(tx0, y0), sk(tx0 + 14.0, y0), sk(tx0 + 14.0, y0 + h), sk(tx0, y0 + h)];
        p.add(Shape::convex_polygon(quad(ty0, VH), PISTA, Stroke::NONE));
        let th = (VH * VH / total_h.max(1.0)).clamp(50.0, VH);
        let ty = if max > 0.0 { y / max * (VH - th) } else { 0.0 };
        p.add(Shape::convex_polygon(quad(ty0 + ty, th), N, Stroke::NONE));

        // ---- contador «31–42 DE 87» junto a «CON QUIÉN»
        let ctr = if en() { format!("{de}–{ha} OF {tot}") } else { format!("{de}–{ha} DE {tot}") };
        let g = galley(p, l, &ctr, mono(), 13.0, 2.0, N);
        let (w, h) = (g.size().x / l.scale + 16.0, g.size().y / l.scale + 8.0);
        let cr = l.r(o.x + 1148.0 - w, o.y + 114.0, w, h);
        p.rect_filled(cr, 0.0, B);
        p.rect_stroke(cr.shrink(l.s(1.0)), 0.0, l.stroke(2.0, N), egui::StrokeKind::Middle);
        p.galley(cr.center() - g.size() / 2.0, g, N);

        // ---- estela: 14 rayas que corren al revés según la velocidad (invisibles en reposo)
        let s = (vel.abs() / 12.0).min(1.0);
        if s > 0.01 {
            let ps = p.with_clip_rect(l.r(o.x + 1128.0, vy, 8.0, VH).intersect(p.clip_rect()));
            for i in 0..14 {
                let yy = (i as f32 * 37.0 - y * 1.6).rem_euclid(VH);
                ps.rect_filled(l.r(o.x + 1128.0, vy + yy, 8.0 * s, 3.0), 0.0, N.gamma_multiply(s));
            }
        }

        // solo se repinta mientras algo se mueve
        let fading = (self.fade_up > 0.0 && self.fade_up < 1.0) || (self.fade_down > 0.0 && self.fade_down < 1.0);
        if self.y != self.target || s > 0.01 || fading {
            ctx.request_repaint();
        }
    }
}

/// Banda de mes: «NOVIEMBRE 2026» BC 22, raya de 3 px hasta el final y «31 SESIONES» Mono 12.
fn band(p: &Painter, l: &Lienzo, x: f32, top: f32, m: &(String, usize)) {
    let cy = top + RH / 2.0;
    let a = text(p, l, x, cy, Align2::LEFT_CENTER, &m.0, bc(), 22.0, 0.0, N);
    let n = if en() { format!("{} SESSION{}", m.1, if m.1 == 1 { "" } else { "S" }) } else { format!("{} SESI{}", m.1, if m.1 == 1 { "ÓN" } else { "ONES" }) };
    let b = text(p, l, x + VW, cy, Align2::RIGHT_CENTER, &n, mono(), 12.0, 3.0, G4);
    let (x0, x1) = (a.right() + l.s(14.0), b.left() - l.s(14.0));
    if x1 > x0 {
        p.rect_filled(Rect::from_min_max(pos2(x0, l.p(0.0, cy).y - l.s(1.5)), pos2(x1, l.p(0.0, cy).y + l.s(1.5))), 0.0, N);
    }
}
