//! ZZ9 · Notas de versión (prototipo `zz9_novedades.html`).
//!
//! A · tras actualizar: aviso grande sobre el Inicio («BRIDGE;GATE SE HA ACTUALIZADO», de la
//! versión vista la última vez a la actual, lista POR VERSIÓN / MEZCLADAS con filtros por tipo).
//! B · antes de actualizar: aviso pequeño abajo a la derecha («HAY VERSIÓN NUEVA · N») con tres
//! líneas de notas y ACTUALIZAR YA / VER NOTAS / LUEGO (VER NOTAS abre la vista A con esas notas).
//!
//! Todo el estado vive aquí (la App solo llama a [`wants_keys`] y a [`show`] en cada fotograma).

use super::*;
use crate::notas::{TIPOS, Version};
use eframe::egui;
use egui::{Align2, Key, emath::Rot2};
use std::cell::RefCell;
use std::collections::HashSet;
use std::time::Instant;

const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

fn tipo_label(t: usize) -> String {
    match t {
        0 => tx("NUEVO", "NEW"),
        1 => tx("ARREGLO", "FIX"),
        2 => tx("SEGURIDAD", "SECURITY"),
        _ => tx("RENDIMIENTO", "PERFORMANCE"),
    }
}

fn tipo_idx(s: &str) -> usize {
    TIPOS.iter().position(|t| *t == s).unwrap_or(1)
}

/// Datos de muestra del prototipo (PUENTE_P5_NOTAS=a-muestra): 400 → 411.
const MUESTRA: &str = r#"[{"build":411,"fecha":"09.12","items":[["nuevo","Implementación de 8 jugadores"],["nuevo","J5-J8 entran con mando PS4 virtual"],["arreglo","Bug arreglado relacionado con el overlay"],["arreglo","El chat ya no se corta con mensajes largos"],["arreglo","La sala ya no tarda en cargar con muchos jugadores"]]},
{"build":410,"fecha":"08.12","items":[["seguridad","Funciones de seguridad agregadas sobre el servicio"],["arreglo","La reconexión ya no duplica al jugador"],["arreglo","Arreglado el aviso de batería del mando"]]},
{"build":409,"fecha":"08.12","items":[["nuevo","Medalla especial con marco de engranaje"],["arreglo","Bug arreglado en el contador de horas"],["arreglo","El overlay ya no gasta CPU de más"]]},
{"build":408,"fecha":"07.12","items":[["arreglo","Las portadas de los juegos vuelven a salir"],["arreglo","Arreglado el atajo Ctrl+Mayús+O en pantalla completa"],["seguridad","El código de sala caduca antes si nadie lo usa"]]},
{"build":407,"fecha":"07.12","items":[["nuevo","Pestaña MANDO con el dibujo del mando"],["nuevo","Invertir eje Y y cambiar sticks por juego"],["arreglo","Vibración que se quedaba pegada"],["arreglo","El programa ya no se queda colgado al arrancar"]]},
{"build":406,"fecha":"06.12","items":[["arreglo","Bug arreglado relacionado con el portapapeles"],["arreglo","Los avisos ya no se repiten"]]},
{"build":405,"fecha":"06.12","items":[["nuevo","Pantalla de sesión terminada con resumen"],["arreglo","El micro ya no se queda abierto al salir"],["seguridad","Permisos de accesos revisados al entrar"]]},
{"build":404,"fecha":"05.12","items":[["arreglo","Menos cortes con wifi lenta"],["arreglo","Arreglado el ratón en ventanas pequeñas"]]},
{"build":403,"fecha":"05.12","items":[["nuevo","Transición de compartir con portones"],["arreglo","Ya no sale la pantalla antigua a mitad de la transición"],["arreglo","Arreglado el interruptor de abrir sala"],["arreglo","El historial de accesos guarda bien la hora"],["arreglo","Arreglada la lista de las últimas veces"],["arreglo","Las pantallas se encienden sin tirones"],["seguridad","El servicio comprueba la firma de cada actualización"],["arreglo","Bug arreglado en el selector de calidad"]]},
{"build":402,"fecha":"04.12","items":[["arreglo","Bug arreglado relacionado con las medallas"],["arreglo","Ranking que no se actualizaba"]]},
{"build":401,"fecha":"04.12","items":[["nuevo","Rachas de juego en el perfil"],["seguridad","Sesiones antiguas se cierran solas"],["arreglo","Corrección de textos en inglés"]]}]"#;

/// Notas de muestra del aviso B (PUENTE_P5_NOTAS=b).
const MUESTRA_B: &str = r#"[{"build":412,"fecha":"10.12","items":[["nuevo","Elegir el número de jugadores al crear la sala"],["arreglo","Bug arreglado relacionado con el overlay"],["seguridad","Funciones de seguridad agregadas sobre el servicio"],["arreglo","El chat ya no se corta con mensajes largos"]]}]"#;

// ------------------------------------------------------------------ transformación de la caja
/// Caja girada y escalada (el aviso grande va inclinado −0,8°, y entra girando desde −4°):
/// coordenadas en px de diseño relativas a la esquina de la caja → pantalla.
#[derive(Clone, Copy)]
struct Tf {
    l: Lienzo,
    o: Vec2,
    c: Pos2,
    rot: Rot2,
    deg: f32,
    k: f32,
}

impl Tf {
    fn new(l: Lienzo, x: f32, y: f32, w: f32, h: f32, deg: f32, k: f32) -> Self {
        Tf { l, o: vec2(x, y), c: l.p(x + w / 2.0, y + h / 2.0), rot: Rot2::from_angle(deg.to_radians()), deg, k }
    }
    fn p(&self, x: f32, y: f32) -> Pos2 {
        let s = self.l.p(self.o.x + x, self.o.y + y);
        self.c + self.rot * ((s - self.c) * self.k)
    }
    /// Pantalla → caja.
    fn inv(&self, s: Pos2) -> Pos2 {
        let q = self.c + (self.rot.inverse() * (s - self.c)) / self.k;
        self.l.inv(q) - self.o
    }
    fn pts(&self, v: &[Pos2]) -> Vec<Pos2> {
        v.iter().map(|q| self.p(q.x, q.y)).collect()
    }
    fn rect(&self, r: Rect) -> Vec<Pos2> {
        self.pts(&[r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()])
    }
    fn quad(&self, r: Rect, skew: f32) -> Vec<Pos2> {
        self.pts(&skew_quad(r, skew))
    }
    /// Caja en pantalla (sin girar) que contiene `r`.
    fn aabb(&self, r: Rect) -> Rect {
        let v = self.rect(r);
        Rect::from_points(&v)
    }
    fn fill(&self, p: &Painter, r: Rect, skew: f32, c: Color32) {
        p.add(Shape::convex_polygon(self.quad(r, skew), c, Stroke::NONE));
    }
    fn outline(&self, p: &Painter, r: Rect, skew: f32, px: f32, c: Color32) {
        p.add(Shape::closed_line(self.quad(r, skew), self.l.stroke(px * self.k, c)));
    }
    fn dashed(&self, p: &Painter, r: Rect, skew: f32, px: f32, c: Color32) {
        let q = self.quad(r, skew);
        let st = self.l.stroke(px * self.k, c);
        for i in 0..4 {
            let (a, b) = (q[i], q[(i + 1) % 4]);
            let n = ((a.distance(b) / self.l.s(6.0 * self.k)) as usize).max(1);
            for j in (0..n).step_by(2) {
                let (t0, t1) = (j as f32 / n as f32, ((j + 1) as f32 / n as f32).min(1.0));
                p.line_segment([a + (b - a) * t0, a + (b - a) * t1], st);
            }
        }
    }
    fn line(&self, p: &Painter, a: Pos2, b: Pos2, px: f32, c: Color32) {
        p.line_segment([self.p(a.x, a.y), self.p(b.x, b.y)], self.l.stroke(px * self.k, c));
    }
    fn width(&self, p: &Painter, s: &str, fam: FontFamily, px: f32, sp: f32) -> f32 {
        galley(p, &self.l, s, fam, px, sp, B).size().x / self.l.scale
    }
    fn galley(&self, p: &Painter, x: f32, y: f32, a: Align2, g: Arc<egui::Galley>, color: Color32) -> Rect {
        let r = a.anchor_size(pos2(x, y), g.size() / self.l.scale);
        let c = self.p(r.center().x, r.center().y);
        text_rot_scaled(p, c, g, self.deg, color, self.k);
        r
    }
    #[allow(clippy::too_many_arguments)]
    fn text(&self, p: &Painter, x: f32, y: f32, a: Align2, s: &str, fam: FontFamily, px: f32, sp: f32, color: Color32) -> Rect {
        let g = galley(p, &self.l, s, fam, px, sp, color);
        self.galley(p, x, y, a, g, color)
    }
}

/// Etiqueta de tipo (`.et`): NUEVO relleno, ARREGLO con contorno, SEGURIDAD relleno con contorno
/// por fuera, RENDIMIENTO con contorno discontinuo gris. `r` = caja de la etiqueta.
fn etiqueta(p: &Painter, tf: &Tf, r: Rect, t: usize, px: f32) {
    etiqueta_f(p, tf, r, t, bc(), px, 0.0);
}

/// Como [`etiqueta`] con otra letra (en las cabeceras de MEZCLADAS el prototipo la pinta en Mono 13).
fn etiqueta_f(p: &Painter, tf: &Tf, r: Rect, t: usize, fam: FontFamily, px: f32, sp: f32) {
    let lab = tipo_label(t);
    match t {
        0 => {
            tf.fill(p, r, -12.0, B);
            tf.text(p, r.center().x, r.center().y, Align2::CENTER_CENTER, &lab, fam.clone(), px, sp, N);
        }
        1 => {
            tf.outline(p, r.shrink(1.0), -12.0, 2.0, B);
            tf.text(p, r.center().x, r.center().y, Align2::CENTER_CENTER, &lab, fam.clone(), px, sp, B);
        }
        2 => {
            tf.fill(p, r, -12.0, B);
            tf.outline(p, r.expand(4.0), -12.0, 2.0, B);
            tf.text(p, r.center().x, r.center().y, Align2::CENTER_CENTER, &lab, fam.clone(), px, sp, N);
        }
        _ => {
            tf.dashed(p, r.shrink(1.0), -12.0, 2.0, G5);
            tf.text(p, r.center().x, r.center().y, Align2::CENTER_CENTER, &lab, fam.clone(), px, sp, G5);
        }
    }
}

/// Alto de la etiqueta (las de contorno son 4 px más altas, como en el prototipo).
fn et_h(t: usize) -> f32 {
    if t == 1 || t == 3 { 24.0 } else { 20.0 }
}

// ------------------------------------------------------------------ A · aviso grande
#[derive(Clone, Copy)]
enum Kind {
    /// Cabecera de versión (índice, cambios con el filtro, ¿abierta?).
    VHead { v: usize, n: usize, open: bool },
    /// Línea (versión, cambio, ¿con el número de versión a la derecha?, orden de entrada).
    Line { v: usize, i: usize, ver: bool, d: usize },
    /// «VER N CAMBIOS» (cerrada) / «VER N MÁS» (más de 5).
    Mas { v: usize, n: usize, expand: bool },
    /// Cabecera de grupo en MEZCLADAS (tipo, cambios).
    GHead { t: usize, n: usize },
}

#[derive(Clone, Copy)]
struct Row {
    y: f32,
    h: f32,
    kind: Kind,
}

/// Zona de la lista dentro de la caja (px de diseño).
const LX: f32 = 300.0;
const LW: f32 = 938.0;
const LY: f32 = 86.0;
const LH: f32 = 602.0;

struct Modal {
    enter: Instant,
    /// false = tras actualizar (A); true = notas de la versión que se ofrece (B › VER NOTAS)
    offer: bool,
    from: u32,
    to: u32,
    base: Vec<Version>,
    hist: Vec<Version>,
    full: bool,
    mixed: bool,
    filt: Option<usize>,
    open: HashSet<u32>,
    more: HashSet<u32>,
    scroll: f32,
    target: f32,
    list_t0: Instant,
    rows: Vec<Row>,
    content_h: f32,
    counts: [usize; 4],
    dirty: bool,
    /// Tras actualizar: al cerrar se apunta la versión como vista.
    mark_seen: bool,
    /// Abierto a mano desde Avisos (se ve encima de cualquier pantalla).
    manual: bool,
}

impl Modal {
    fn new(offer: bool, from: u32, to: u32, base: Vec<Version>, hist: Vec<Version>, mark_seen: bool) -> Self {
        let open = base.iter().take(3).map(|v| v.build).collect();
        sfx::play("abrir");
        Modal { enter: Instant::now(), offer, from, to, base, hist, full: false, mixed: false, filt: None, open, more: HashSet::new(), scroll: 0.0, target: 0.0, list_t0: Instant::now(), rows: Vec::new(), content_h: 0.0, counts: [0; 4], dirty: true, mark_seen, manual: false }
    }

    /// ¿Se puede pasar de las nuevas al historial y volver? (En el móvil, sin notas de la nueva solo
    /// hay historial.)
    fn cambia_historial(&self) -> bool {
        !self.hist.is_empty() && !self.manual && !(cfg!(any(target_os = "android", target_os = "ios")) && self.base.is_empty())
    }

    fn vers(&self) -> &[Version] {
        if self.full { &self.hist } else { &self.base }
    }

    fn reset_list(&mut self) {
        self.scroll = 0.0;
        self.target = 0.0;
        self.list_t0 = Instant::now();
        self.dirty = true;
    }

    /// `meas(texto, ancho)`: alto en px de diseño del texto partido en líneas a ese ancho.
    fn rebuild(&mut self, meas: &dyn Fn(&str, f32) -> f32) {
        self.dirty = false;
        let mut counts = [0usize; 4];
        for v in self.vers() {
            for (t, _) in &v.items {
                counts[tipo_idx(t)] += 1;
            }
        }
        self.counts = counts;
        if self.filt.is_some_and(|f| counts[f] == 0) {
            self.filt = None;
        }
        let filt = self.filt;
        let ok = |t: &str| filt.is_none_or(|f| tipo_idx(t) == f);
        let mut rows = Vec::new();
        let mut y = 0.0;
        let mut d = 0;
        let vers = if self.full { &self.hist } else { &self.base };
        if !self.mixed {
            for (vi, v) in vers.iter().enumerate() {
                let idx: Vec<usize> = v.items.iter().enumerate().filter(|(_, (t, _))| ok(t)).map(|(i, _)| i).collect();
                if idx.is_empty() {
                    continue;
                }
                // (todo abierto y sin «VER MÁS»: el usuario quiere el listado entero de entrada)
                let open = true;
                let vis = idx.len();
                rows.push(Row { y, h: 36.0, kind: Kind::VHead { v: vi, n: idx.len(), open } });
                y += 42.0;
                for &i in idx.iter().take(vis) {
                    let h = line_h(meas, &v.items[i].0, &v.items[i].1, false);
                    rows.push(Row { y, h, kind: Kind::Line { v: vi, i, ver: false, d } });
                    d += 1;
                    y += h;
                }
                if open && vis < idx.len() {
                    rows.push(Row { y: y + 4.0, h: 23.0, kind: Kind::Mas { v: vi, n: idx.len() - vis, expand: false } });
                    y += 27.0;
                } else if !open {
                    rows.push(Row { y: y + 4.0, h: 23.0, kind: Kind::Mas { v: vi, n: idx.len(), expand: true } });
                    y += 27.0;
                }
                y += 18.0;
            }
        } else {
            for t in [0usize, 2, 1, 3] {
                if counts[t] == 0 || filt.is_some_and(|f| f != t) {
                    continue;
                }
                rows.push(Row { y: y + 6.0, h: et_h(t), kind: Kind::GHead { t, n: counts[t] } });
                y += 14.0 + et_h(t);
                for (vi, v) in vers.iter().enumerate() {
                    for (i, (tt, _)) in v.items.iter().enumerate() {
                        if tipo_idx(tt) == t {
                            let h = line_h(meas, tt, &v.items[i].1, true);
                            rows.push(Row { y, h, kind: Kind::Line { v: vi, i, ver: true, d } });
                            d += 1;
                            y += h;
                        }
                    }
                }
                y += 18.0;
            }
        }
        self.rows = rows;
        self.content_h = y;
        let max = (self.content_h - LH).max(0.0);
        self.target = self.target.clamp(0.0, max);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    fn toggle_mode(&mut self) {
        self.mixed = !self.mixed;
        sfx::nav("mover");
        self.reset_list();
    }

    fn toggle_full(&mut self) {
        self.full = !self.full;
        self.filt = None;
        self.open = self.vers().iter().take(3).map(|v| v.build).collect();
        self.more.clear();
        sfx::nav("mover");
        self.reset_list();
    }

    /// Dibuja y atiende el aviso. true = cerrar.
    fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let app = ui.painter_at(screen).with_clip_rect(app_rect(&l));
        let mut close = false;
        if self.dirty {
            let lm = l;
            let pm = app.clone();
            self.rebuild(&|t, w| galley_wrap(&pm, &lm, t, w).size().y / lm.scale);
        }
        // entrada (.55 s): de −4° 60 px más abajo y al 94 % a −0,8°
        let el = self.enter.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.55).clamp(0.0, 1.0)) };
        let lin = (el / 0.55).clamp(0.0, 1.0);
        if lin < 1.0 {
            ctx.request_repaint();
        }
        let input = t > 0.6;
        // velo sobre el Inicio
        app.rect_filled(app_rect(&l), 0.0, Color32::from_black_alpha((170.0 * t) as u8));
        let deg = -4.0 + 3.2 * t;
        let tf = Tf::new(l, 310.0, 160.0 + 60.0 * (1.0 - t), 1300.0, 800.0, deg, 0.94 + 0.06 * t);
        let mut p = app.clone();
        p.multiply_opacity(t.min(1.0));
        let pointer = ctx.input(|i| i.pointer.hover_pos()).map(|s| tf.inv(s));
        let clicked = input && ctx.input(|i| i.pointer.primary_clicked());
        let hov = |r: Rect| pointer.is_some_and(|q| r.contains(q));
        let mut hand = false;

        // ---- teclas
        if input {
            sfx::keys(&ctx);
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as f32;
            if k(Key::Enter) > 0.0 || ctx.input(|i| esc_once(i)) {
                close = true;
            }
            if k(Key::Tab) > 0.0 {
                self.toggle_mode();
            }
            if k(Key::H) > 0.0 && self.cambia_historial() {
                self.toggle_full();
            }
            let mv = (k(Key::ArrowDown) - k(Key::ArrowUp)) * 60.0 + scroll_steps(&ctx, "p5_notas") as f32 * 50.0;
            if mv != 0.0 {
                self.target = (self.target + mv).clamp(0.0, (self.content_h - LH).max(0.0));
            }
        }
        if self.dirty {
            let lm = l;
            let pm = app.clone();
            self.rebuild(&|t, w| galley_wrap(&pm, &lm, t, w).size().y / lm.scale);
        }
        if (self.target - self.scroll).abs() > 0.5 {
            self.scroll += (self.target - self.scroll) * 0.3;
            ctx.request_repaint();
        } else {
            self.scroll = self.target;
        }

        // ---- caja: sombra, contorno, fondo y cuña blanca
        let bx = Rect::from_min_size(Pos2::ZERO, vec2(1300.0, 800.0));
        p.add(Shape::convex_polygon(tf.rect(bx.translate(vec2(16.0, 16.0))), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(tf.rect(bx.expand(4.0)), B, Stroke::NONE));
        p.add(Shape::convex_polygon(tf.rect(bx), D1, Stroke::NONE));
        p.add(Shape::convex_polygon(tf.pts(&[pos2(0.0, 0.0), pos2(300.0, 0.0), pos2(234.0, 800.0), pos2(0.0, 800.0)]), B, Stroke::NONE));

        // ---- lista (antes que la cabecera y el pie: lo que se sale por arriba y abajo lo tapan)
        let lp = p.with_clip_rect(tf.aabb(Rect::from_min_size(pos2(LX - 10.0, LY - 30.0), vec2(LW + 20.0, LH + 60.0))).intersect(p.clip_rect()));
        let vers = if self.full { &self.hist } else { &self.base };
        let lt = self.list_t0.elapsed().as_secs_f32();
        let mut act: Option<Kind> = None;
        let mut list_anim = false;
        for row in &self.rows {
            let y = LY + row.y - self.scroll;
            if y + row.h < LY - 10.0 || y > LY + LH + 10.0 {
                continue;
            }
            let inside = |r: Rect| hov(r) && pointer.is_some_and(|q| q.y >= LY && q.y <= LY + LH);
            match row.kind {
                Kind::VHead { v, n, open } => {
                    let ver = &vers[v];
                    let r = Rect::from_min_size(pos2(LX, y), vec2(LW, row.h));
                    let cy = y + row.h / 2.0;
                    let a = tf.text(&lp, LX, cy, Align2::LEFT_CENTER, &ver.build.to_string(), bc(), 30.0, 0.0, B);
                    let a = tf.text(&lp, a.right() + 12.0, cy, Align2::LEFT_CENTER, &ver.fecha, mono(), 13.0, 3.0, G4);
                    let mut x = a.right() + 12.0;
                    if ver.build == self.to {
                        let lab = if self.offer { tx("LA NUEVA", "THE NEW ONE") } else { tx("LA QUE TIENES", "YOUR VERSION") };
                        let w = tf.width(&lp, &lab, mono(), 11.0, 2.0);
                        tf.fill(&lp, Rect::from_min_size(pos2(x, cy - 8.5), vec2(w + 12.0, 17.0)), 0.0, B);
                        tf.text(&lp, x + 6.0, cy, Align2::LEFT_CENTER, &lab, mono(), 11.0, 2.0, N);
                        x += w + 12.0 + 12.0;
                    }
                    let cn = format!("{n} {} {}", tx("CAMBIOS", "CHANGES"), if open { "−" } else { "+" });
                    let cr = tf.text(&lp, LX + LW, cy, Align2::RIGHT_CENTER, &cn, mono(), 13.0, 2.0, G4);
                    tf.line(&lp, pos2(x, cy), pos2(cr.left() - 12.0, cy), 2.0, G3);
                    if inside(r) {
                        hand = true;
                        if clicked {
                            act = Some(row.kind);
                        }
                    }
                }
                Kind::GHead { t, n } => {
                    let r = Rect::from_min_size(pos2(LX, y), vec2(if t == 1 || t == 3 { 122.0 } else { 118.0 }, row.h));
                    etiqueta_f(&lp, &tf, r, t, mono(), 13.0, 2.0);
                    let cy = y + row.h / 2.0;
                    let a = tf.text(&lp, r.right() + 12.0, cy, Align2::LEFT_CENTER, &n.to_string(), mono(), 13.0, 2.0, G4);
                    tf.line(&lp, pos2(a.right() + 12.0, cy), pos2(LX + LW, cy), 2.0, G3);
                }
                Kind::Line { v, i, ver, d } => {
                    let (tt, s) = &vers[v].items[i];
                    let t = tipo_idx(tt);
                    // entrada de cada línea (.35 s, 25 ms una tras otra)
                    let la = if reduce_motion() { 1.0 } else { ((lt - d.min(24) as f32 * 0.025) / 0.35).clamp(0.0, 1.0) };
                    if la < 1.0 {
                        list_anim = true;
                    }
                    let e = ease(la);
                    let mut pl = lp.clone();
                    pl.multiply_opacity(e);
                    let dx = 30.0 * (1.0 - e);
                    let r = Rect::from_min_size(pos2(LX, y), vec2(LW, row.h));
                    if inside(r) {
                        pl.add(Shape::convex_polygon(tf.rect(r), D2, Stroke::NONE));
                        pl.add(Shape::convex_polygon(tf.rect(Rect::from_min_size(r.min, vec2(4.0, row.h))), B, Stroke::NONE));
                    }
                    let cy = y + row.h / 2.0;
                    let ew = if t == 1 || t == 3 { 122.0 } else { 118.0 };
                    let er = Rect::from_min_size(pos2(LX + 14.0 + dx, cy - et_h(t) / 2.0), vec2(ew, et_h(t)));
                    etiqueta(&pl, &tf, er, t, 15.0);
                    let mut right = LX + LW - 10.0;
                    if ver {
                        let a = tf.text(&pl, right + dx, cy, Align2::RIGHT_CENTER, &vers[v].build.to_string(), mono(), 13.0, 2.0, G4);
                        right = a.left() - 14.0 - dx;
                    }
                    let x0 = er.right() + 14.0;
                    // (las largas siguen en la línea de abajo, sin «…»)
                    let g = galley_wrap(&pl, &l, s, right - x0);
                    tf.galley(&pl, x0, cy, Align2::LEFT_CENTER, g, B);
                }
                Kind::Mas { n, expand, .. } => {
                    let lab = if expand { format!("{} {n} {}", tx("VER", "SEE"), tx("CAMBIOS", "CHANGES")) } else { format!("{} {n} {}", tx("VER", "SEE"), tx("MÁS", "MORE")) };
                    let w = tf.width(&lp, &lab, bc(), 16.0, 0.0) + 24.0 + 4.0;
                    let r = Rect::from_min_size(pos2(LX + 28.0, y), vec2(w, row.h));
                    let h = inside(r);
                    if h {
                        tf.fill(&lp, r, -12.0, B);
                        hand = true;
                        if clicked {
                            act = Some(row.kind);
                        }
                    } else {
                        tf.dashed(&lp, r.shrink(1.0), -12.0, 2.0, G4);
                    }
                    tf.text(&lp, r.center().x, r.center().y, Align2::CENTER_CENTER, &lab, bc(), 16.0, 0.0, if h { N } else { G5 });
                }
            }
        }
        if list_anim {
            ctx.request_repaint();
        }
        match act {
            Some(Kind::VHead { v, .. }) => {
                let b = vers[v].build;
                if !self.open.remove(&b) {
                    self.open.insert(b);
                }
                sfx::nav("mover");
                self.dirty = true;
            }
            Some(Kind::Mas { v, expand, .. }) => {
                let b = vers[v].build;
                if expand {
                    self.open.insert(b);
                } else {
                    self.more.insert(b);
                }
                sfx::nav("mover");
                self.dirty = true;
            }
            _ => {}
        }
        // degradado de abajo (máscara del prototipo: el 12 % final se funde) y tapas de la lista
        {
            let y0 = LY + LH * 0.88;
            let q = tf.rect(Rect::from_min_max(pos2(LX - 6.0, y0), pos2(LX + LW + 2.0, LY + LH)));
            let mut m = egui::Mesh::default();
            m.colored_vertex(q[0], Color32::TRANSPARENT);
            m.colored_vertex(q[1], Color32::TRANSPARENT);
            m.colored_vertex(q[2], D1);
            m.colored_vertex(q[3], D1);
            m.add_triangle(0, 1, 2);
            m.add_triangle(0, 2, 3);
            p.add(Shape::mesh(m));
            p.add(Shape::convex_polygon(tf.rect(Rect::from_min_max(pos2(LX - 6.0, 0.0), pos2(1300.0, LY))), D1, Stroke::NONE));
            p.add(Shape::convex_polygon(tf.rect(Rect::from_min_max(pos2(LX - 6.0, LY + LH), pos2(1300.0, 800.0))), D1, Stroke::NONE));
        }
        // barra de desplazamiento
        {
            let tr = Rect::from_min_size(pos2(1252.0, LY), vec2(8.0, LH));
            p.add(Shape::convex_polygon(tf.rect(tr), D2, Stroke::NONE));
            if self.content_h > LH {
                let h = (LH / self.content_h * LH).max(40.0);
                let top = LY + self.scroll / self.content_h * LH;
                let s = 4.0 * 20f32.to_radians().tan();
                p.add(Shape::convex_polygon(tf.pts(&[pos2(1252.0, top + s), pos2(1260.0, top - s), pos2(1260.0, top + h - s), pos2(1252.0, top + h + s)]), B, Stroke::NONE));
            }
        }

        // ---- cuña: título, versiones y totales
        let title = if self.manual {
            [tx("BRIDGE;GATE", "BRIDGE;GATE"), tx("NOTAS DE", "RELEASE"), tx("VERSIÓN", "NOTES")]
        } else if self.offer { [tx("BRIDGE;GATE", "BRIDGE;GATE"), tx("HAY VERSIÓN", "NEW VERSION"), tx("NUEVA", "AVAILABLE")] } else { [tx("BRIDGE;GATE", "BRIDGE;GATE"), tx("SE HA", "HAS BEEN"), tx("ACTUALIZADO", "UPDATED")] };
        for (i, s) in title.iter().enumerate() {
            tf.text(&p, 28.0, 30.0 + 20.24 + 40.48 * i as f32, Align2::LEFT_CENTER, s, bc(), 44.0, 0.0, N);
        }
        // (solo la versión en la que estás, sin «de la X a la Y»)
        tf.text(&p, 28.0, 241.0, Align2::LEFT_CENTER, &tx("ESTÁS EN LA VERSIÓN", "YOU ARE ON VERSION"), mono(), 16.0, 3.0, N);
        let cy = 296.0;
        // (compilación local = 0: la de la muestra)
        let cur = if crate::update::BUILD == 0 { if self.offer { self.from } else { self.to } } else { crate::update::BUILD };
        let g = galley(&p, &l, &cur.to_string(), bc(), 56.0, 0.0, B);
        let w = g.size().x / l.scale;
        let nr = Rect::from_min_size(pos2(24.0, cy - 33.6), vec2(w + 24.0, 67.2));
        tf.fill(&p, nr, -12.0, N);
        tf.galley(&p, nr.center().x, cy, Align2::CENTER_CENTER, g, B);
        {
            let n = if self.full { self.hist.len() as u32 } else { self.to.saturating_sub(self.from).max(self.base.len() as u32) };
            let head = if self.full {
                format!("{n} {}", tx("VERSIONES", "VERSIONS"))
            } else {
                format!("{n} {}", if n == 1 { tx("VERSIÓN", "VERSION") } else { tx("VERSIONES", "VERSIONS") })
            };
            let rest = if self.full {
                tx(" EN EL HISTORIAL COMPLETO DE NOTAS", " IN THE FULL NOTES HISTORY")
            } else if self.offer {
                tx(" NUEVAS DESDE LA QUE TIENES", " NEWER THAN THE ONE YOU HAVE")
            } else {
                tx(" DESDE LA ÚLTIMA VEZ QUE ABRISTE EL PROGRAMA", " SINCE THE LAST TIME YOU OPENED THE PROGRAM")
            };
            let mut job = egui::text::LayoutJob::default();
            let f = |c: Color32| egui::TextFormat { font_id: l.font(mono(), 13.0), color: c, extra_letter_spacing: l.s(2.0), line_height: Some(l.s(22.1)), ..Default::default() };
            job.append(&head, 0.0, f(N));
            job.append(&rest, 0.0, f(Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0xAA)));
            job.wrap.max_width = l.s(212.0);
            let g = p.layout_job(job);
            tf.galley(&p, 28.0, 360.0, Align2::LEFT_TOP, g, N);
        }
        let present: Vec<usize> = (0..4).filter(|&t| self.counts[t] > 0).collect();
        let top = 760.0 - 32.0 * present.len() as f32;
        for (i, &t) in present.iter().enumerate() {
            let y = top + 32.0 * i as f32;
            tf.text(&p, 28.0, y + 15.0, Align2::LEFT_CENTER, &tipo_label(t), bc(), 20.0, 0.0, N);
            tf.text(&p, 218.0, y + 15.0, Align2::RIGHT_CENTER, &self.counts[t].to_string(), bc(), 20.0, 0.0, N);
            tf.line(&p, pos2(28.0, y + 31.0), pos2(218.0, y + 31.0), 2.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x33));
        }

        // ---- arriba: modo y filtros
        let op = |p: &Painter, x: f32, label: &str, count: Option<usize>, on: bool, right: bool| -> (Rect, bool) {
            let w0 = tf.width(p, label, bc(), 18.0, 0.0);
            let cw = count.map_or(0.0, |c| 6.0 + tf.width(p, &c.to_string(), mono(), 12.0, 0.0));
            let w = w0 + cw + 24.0 + 4.0;
            let x = if right { x - w } else { x };
            let r = Rect::from_min_size(pos2(x, 30.0), vec2(w, 28.0));
            let h = hov(r);
            if on {
                tf.fill(p, r, -12.0, B);
            } else {
                tf.outline(p, r.shrink(1.0), -12.0, 2.0, if h { B } else { G3 });
            }
            let c = if on { N } else if h { B } else { G5 };
            let a = tf.text(p, x + 14.0, 44.0, Align2::LEFT_CENTER, label, bc(), 18.0, 0.0, c);
            if let Some(n) = count {
                let mut q = p.clone();
                q.multiply_opacity(0.7);
                tf.text(&q, a.right() + 6.0, 45.0, Align2::LEFT_CENTER, &n.to_string(), mono(), 12.0, 0.0, c);
            }
            (r, h)
        };
        let (r1, h1) = op(&p, LX, &tx("POR VERSIÓN", "BY VERSION"), None, !self.mixed, false);
        let (_, h2) = op(&p, r1.right() + 6.0, &tx("MEZCLADAS", "MIXED"), None, self.mixed, false);
        if h1 || h2 {
            hand = true;
            if clicked && (h1 == self.mixed) {
                self.toggle_mode();
            }
        }
        let mut x = 1264.0;
        let total: usize = self.counts.iter().sum();
        let mut filters: Vec<Option<usize>> = vec![None];
        filters.extend(present.iter().map(|&t| Some(t)));
        for f in filters.iter().rev() {
            let (lab, n) = match f {
                None => (tx("TODO", "ALL"), total),
                Some(t) => (tipo_label(*t), self.counts[*t]),
            };
            let (r, h) = op(&p, x, &lab, Some(n), self.filt == *f, true);
            if h {
                hand = true;
                if clicked && self.filt != *f {
                    self.filt = *f;
                    sfx::nav("mover");
                    self.reset_list();
                }
            }
            x = r.left() - 10.0;
        }

        // ---- pie
        let ok_lab = tx("ENTENDIDO [ENTER]", "GOT IT [ENTER]");
        let w = tf.width(&p, &ok_lab, bc(), 30.0, 0.0) + 52.0;
        let r = Rect::from_min_size(pos2(LX, 730.0), vec2(w, 40.0));
        tf.fill(&p, r.translate(vec2(6.0, 6.0)), -12.0, G3);
        tf.fill(&p, r, -12.0, B);
        tf.text(&p, r.center().x, r.center().y, Align2::CENTER_CENTER, &ok_lab, bc(), 30.0, 0.0, N);
        if hov(r) {
            hand = true;
            if clicked {
                close = true;
            }
        }
        if self.cambia_historial() {
            let hl = if self.full { tx("SOLO LAS NUEVAS [H]", "ONLY THE NEW ONES [H]") } else { tx("HISTORIAL COMPLETO [H]", "FULL HISTORY [H]") };
            let w2 = tf.width(&p, &hl, bc(), 22.0, 0.0) + 56.0;
            let r2 = Rect::from_min_size(pos2(r.right() + 16.0, 733.0), vec2(w2, 34.0));
            let h = hov(r2);
            if h {
                tf.fill(&p, r2, -12.0, G3);
            }
            tf.outline(&p, r2.shrink(1.0), -12.0, 2.0, B);
            tf.text(&p, r2.center().x, r2.center().y, Align2::CENTER_CENTER, &hl, bc(), 22.0, 0.0, B);
            if h {
                hand = true;
                if clicked {
                    self.toggle_full();
                }
            }
        }
        tf.text(&p, 1264.0, 750.0, Align2::RIGHT_CENTER, &tx("TAB · POR VERSIÓN / MEZCLADAS · ↑↓ · DESPLAZAR", "TAB · BY VERSION / MIXED · ↑↓ · SCROLL"), mono(), 12.0, 2.0, G4);
        if hand {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if close {
            sfx::play("confirmar");
        }
        close
    }
}

/// Texto de una línea de notas (Inter 19) partido en líneas a `w` px de diseño.
fn galley_wrap(p: &Painter, l: &Lienzo, s: &str, w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(s, 0.0, egui::TextFormat { font_id: l.font(inter(), 19.0), color: B, ..Default::default() });
    job.wrap.max_width = l.s(w.max(50.0));
    p.layout_job(job)
}

/// Alto de una fila de notas: la etiqueta o el texto (si ocupa varias líneas), con margen.
fn line_h(meas: &dyn Fn(&str, f32) -> f32, tipo: &str, s: &str, ver: bool) -> f32 {
    let t = tipo_idx(tipo);
    let ew = if t == 1 || t == 3 { 122.0 } else { 118.0 };
    let w = LW - 10.0 - (14.0 + ew + 14.0) - if ver { 60.0 } else { 0.0 };
    12.0 + et_h(t).max(22.0).max(meas(s, w))
}


// ------------------------------------------------------------------ B · aviso pequeño
struct Toast {
    build: u32,
    since: Instant,
    enter: Instant,
    notes: Vec<Version>,
}

fn toast_ui(ui: &mut egui::Ui, screen: Rect, t: &Toast) -> Option<u8> {
    let ctx = ui.ctx().clone();
    let l = Lienzo::fit(screen);
    let el = t.enter.elapsed().as_secs_f32();
    let e = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
    if el < 0.5 {
        ctx.request_repaint();
    }
    let mut p = ui.painter_at(screen).with_clip_rect(app_rect(&l));
    p.multiply_opacity(e);
    // (sin líneas de cambios: se leen con VER NOTAS)
    let h = 106.0;
    let (x0, x1) = (1260.0, 1820.0);
    let y1 = 990.0 + 60.0 * (1.0 - e);
    let y0 = y1 - h;
    let cy = (y0 + y1) / 2.0;
    let k = 4f32.to_radians().tan();
    // (la caja va inclinada −4°; su contenido, derecho pero desplazado con la inclinación)
    let sx = |y: f32| (cy - y) * k;
    let bx = l.r(x0, y0, x1 - x0, h);
    let q = skew_quad(bx, -4.0);
    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), G3, Stroke::NONE));
    p.add(Shape::convex_polygon(skew_quad(bx.expand(l.s(4.0)), -4.0).to_vec(), B, Stroke::NONE));
    p.add(Shape::convex_polygon(q.to_vec(), N, Stroke::NONE));
    let pointer = ctx.input(|i| i.pointer.hover_pos());
    let clicked = e > 0.6 && ctx.input(|i| i.pointer.primary_clicked());
    // (bloquea los clics a lo de detrás)
    hover_own(&ui.interact(bx.expand(l.s(4.0)), egui::Id::unique("notas_toast_blk"), egui::Sense::click()));
    let tf = Tf::new(l, 0.0, 0.0, 1920.0, 1080.0, 0.0, 1.0);
    let mut y = y0 + 16.0;
    tf.text(&p, 1280.0 + sx(y + 18.0), y + 18.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("HAY VERSIÓN NUEVA", "NEW VERSION AVAILABLE"), t.build), bc(), 30.0, 0.0, B);
    // (en la Vita y Android no se instala sola: solo si se pulsa)
    if !cfg!(any(target_os = "vita", target_os = "android", target_os = "ios")) {
        let left = crate::update::OFFER_WAIT.as_secs_f32() - t.since.elapsed().as_secs_f32();
        let mins = (left / 60.0).ceil().max(1.0) as u32;
        tf.text(&p, 1800.0 + sx(y + 22.0), y + 22.0, Align2::RIGHT_CENTER, &tx(&format!("EN {mins} MIN · AL CERRAR"), &format!("IN {mins} MIN · ON CLOSE")), mono(), 12.0, 3.0, G4);
    }
    y += 36.0;
    y += 10.0;
    let c = y + 14.0;
    let mut x = 1280.0 + sx(c);
    let mut act = None;
    let mut hand = false;
    for (i, lab) in [tx("ACTUALIZAR YA", "UPDATE NOW"), tx("VER NOTAS", "SEE NOTES"), tx("LUEGO", "LATER")].iter().enumerate() {
        // (en el móvil, sin notas que enseñar no hay VER NOTAS)
        if i == 1 && cfg!(any(target_os = "android", target_os = "ios")) && t.notes.is_empty() && crate::notas::all().is_empty() {
            continue;
        }
        let (px, hh) = if i == 0 { (20.0, 26.0) } else { (18.0, 28.0) };
        let w = tf.width(&p, lab, bc(), px, 0.0) + 28.0 + if i == 0 { 0.0 } else { 4.0 };
        let r = Rect::from_min_size(pos2(x, c - hh / 2.0), vec2(w, hh));
        // (con el dedo, la zona que se puede tocar es más alta que el botón)
        let zona = if cfg!(any(target_os = "vita", target_os = "android", target_os = "ios")) { tf.aabb(r).expand2(vec2(l.s(4.0), l.s(14.0))) } else { tf.aabb(r) };
        let h = pointer.is_some_and(|q| zona.contains(q));
        if i == 0 {
            tf.fill(&p, r.translate(vec2(6.0, 6.0)), -12.0, G3);
            tf.fill(&p, r, -12.0, B);
            tf.text(&p, r.center().x, c, Align2::CENTER_CENTER, lab, bc(), px, 0.0, N);
        } else {
            if h {
                tf.fill(&p, r, -12.0, G3);
            }
            tf.outline(&p, r.shrink(1.0), -12.0, 2.0, B);
            tf.text(&p, r.center().x, c, Align2::CENTER_CENTER, lab, bc(), px, 0.0, B);
        }
        if h {
            hand = true;
            if clicked {
                act = Some(i as u8);
            }
        }
        // (con el dedo, al soltar ya no hay puntero: el toque lo da egui)
        if cfg!(any(target_os = "vita", target_os = "android", target_os = "ios")) && e > 0.6 && ui.interact(zona, egui::Id::new(("notas_toast_boton", i)), egui::Sense::click()).clicked() {
            act = Some(i as u8);
        }
        x = r.right() + 10.0;
    }
    if hand {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    act
}

// ------------------------------------------------------------------ estado y entrada desde la App
#[derive(Default)]
struct State {
    decided: bool,
    sample_b: bool,
    modal: Option<Modal>,
    toast: Option<Toast>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

/// ¿Toca enseñar el aviso A (tras actualizar)? Una sola vez, en el primer Inicio normal.
fn decide(st: &mut State) {
    st.decided = true;
    let hook = std::env::var("PUENTE_P5_NOTAS").unwrap_or_default();
    let build = crate::update::BUILD;
    match hook.as_str() {
        "a" => {
            let all = crate::notas::all().to_vec();
            let to = build.max(all.first().map_or(0, |v| v.build));
            st.modal = Some(Modal::new(false, 400, to, crate::notas::between_in(&all, 400, to), all, false));
            return;
        }
        "a-muestra" => {
            let all = crate::notas::parse(MUESTRA.as_bytes());
            st.modal = Some(Modal::new(false, 400, 411, all.clone(), all, false));
            return;
        }
        _ => {}
    }
    if build == 0 {
        return;
    }
    // (sin «notas vistas» —instalado antes de que existieran—: vale la última versión abierta)
    let seen = crate::notas::seen().or_else(|| Some(crate::profile::profile_cached().last_build).filter(|&b| b > 0 && b < build));
    match seen {
        None => crate::notas::set_seen(build),
        Some(s) if s < build => {
            let v = crate::notas::between(s, build);
            if v.is_empty() {
                crate::notas::set_seen(build);
            } else {
                st.modal = Some(Modal::new(false, s, build, v, crate::notas::all().to_vec(), true));
            }
        }
        Some(s) if s > build => crate::notas::set_seen(build),
        _ => {}
    }
}

/// Abre el historial de notas de versión (desde Avisos).
pub fn open_history() {
    ST.with(|s| {
        let mut st = s.borrow_mut();
        if st.modal.is_some() {
            return;
        }
        let all = crate::notas::all().to_vec();
        let build = crate::update::BUILD;
        let from = all.last().map_or(build, |v| v.build);
        let mut m = Modal::new(false, from, build, all.clone(), all, false);
        m.manual = true;
        m.full = true;
        st.modal = Some(m);
    })
}

/// Llamar antes de pintar la pantalla: true = el aviso grande está abierto (las teclas son suyas).
/// `can_a`: en el Inicio normal, sin nada encima (ni la primera vez, ni la intro, ni otros paneles).
pub fn wants_keys(can_a: bool) -> bool {
    ST.with(|s| {
        let mut st = s.borrow_mut();
        if !st.decided && can_a {
            decide(&mut st);
        }
        if !st.sample_b && std::env::var("PUENTE_P5_NOTAS").is_ok_and(|v| v == "b") {
            st.sample_b = true;
            crate::update::offer_sample(412, crate::notas::parse(MUESTRA_B.as_bytes()));
        }
        // (el de tras actualizar solo en el Inicio; el de VER NOTAS, encima de cualquier pantalla)
        st.modal.as_ref().is_some_and(|m| m.offer || m.manual || can_a)
    })
}

/// Pinta los avisos (después de la pantalla). `can_b`: la ventana nueva está a la vista (sin
/// overlay ni la primera vez): solo así se ofrece la versión nueva antes de instalarla.
pub fn show(ctx: &egui::Context, can_a: bool, can_b: bool) {
    let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
    let can_b = can_b && !minimized;
    if can_b {
        crate::update::ui_beat();
    }
    ST.with(|s| {
        let mut st = s.borrow_mut();
        let full = ctx.content_rect();
        if st.modal.as_ref().is_some_and(|m| m.offer || m.manual || can_a) {
            let mut closed = false;
            egui::Area::new(egui::Id::unique("notas_capa")).order(egui::Order::Foreground).fixed_pos(full.min).show(ctx, |ui| {
                ui.set_min_size(full.size());
                // (el velo no cubre la franja de arriba: si no, la ventana no se podía mover con el aviso abierto)
                let mut velo = full;
                velo.min.y = Lienzo::fit(full).p(0.0, 50.0 + 64.0 + 8.0).y;
                hover_own(&ui.interact(velo, egui::Id::unique("notas_velo"), egui::Sense::click_and_drag()));
                if let Some(m) = st.modal.as_mut() {
                    closed = m.ui(ui);
                }
            });
            if closed {
                if let Some(m) = st.modal.take() {
                    if m.mark_seen {
                        crate::notas::set_seen(m.to);
                    }
                    if m.offer {
                        crate::update::OFFER_VIEWING.store(false, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
            return;
        }
        // ---- B: versión nueva ofrecida
        let offer = crate::update::offer_state().filter(|o| can_b && !o.2 && crate::update::idle());
        let Some((build, since, _)) = offer else {
            st.toast = None;
            return;
        };
        if st.toast.as_ref().is_none_or(|t| t.build != build) {
            st.toast = Some(Toast { build, since, enter: Instant::now(), notes: crate::update::offer_notes() });
            sfx::play("aviso");
        }
        let t = st.toast.as_mut().expect("aviso");
        t.since = since;
        let mut act = None;
        // (sin tamaño: solo la caja del aviso se queda los clics)
        egui::Area::new(egui::Id::unique("notas_toast")).order(egui::Order::Foreground).fixed_pos(full.min).show(ctx, |ui| {
            act = toast_ui(ui, full, t);
        });
        match act {
            Some(0) => {
                sfx::play("confirmar");
                crate::update::offer_now();
                st.toast = None;
            }
            Some(1) => {
                sfx::play("abrir");
                let notes = t.notes.clone();
                let mut hist = notes.clone();
                hist.extend(crate::notas::all().iter().filter(|v| !notes.iter().any(|n| n.build == v.build)).cloned());
                hist.sort_by(|a, b| b.build.cmp(&a.build));
                crate::update::OFFER_VIEWING.store(true, std::sync::atomic::Ordering::Relaxed);
                let from = if crate::update::BUILD > 0 { crate::update::BUILD } else { build.saturating_sub(1) };
                #[cfg(any(target_os = "android", target_os = "ios"))]
                let sin_nuevas = notes.is_empty();
                #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(unused_mut))]
                let mut m = Modal::new(true, from, build, notes, hist, false);
                // (en el móvil, sin las notas de la nueva se abre en el historial, no en una lista vacía)
                #[cfg(any(target_os = "android", target_os = "ios"))]
                {
                    m.full = sin_nuevas;
                }
                st.modal = Some(m);
            }
            Some(2) => {
                sfx::play("volver");
                crate::update::offer_later();
                st.toast = None;
            }
            _ => {}
        }
    });
}
