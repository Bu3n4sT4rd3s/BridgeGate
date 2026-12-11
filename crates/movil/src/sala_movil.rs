//! Sala de la partida en el móvil (diseno/spec-android.md §4, prototipo zz20_sala_movil.html
//! `?v=partida|ficha|juegos`): lienzo de 2400×1080, columna izquierda con el juego, las acciones
//! (OPCIONES · INVITAR · DESCONECTAR) en botones de 100 px y VOLVER AL JUEGO; las pestañas en cajas
//! de 340×104; a la derecha la pestaña (PARTIDA con las fichas de los jugadores en 2×2, los
//! espectadores y el chat con su fila de 96 px; JUEGOS con MIS CONTROLES, CERRAR JUEGO, buscador
//! de 100 px y rejilla de 5 columnas). Al tocar a alguien se abre su ficha con las opciones en dos
//! columnas; las peligrosas, rayadas, se tocan dos veces. Sin letras de teclas en táctil.
//! Submódulo de `p5::sala` (usa su estado y sus datos; el teclado y el mando los lleva `Sala::ui`).
use super::*;
use egui::{Align2, Key};

pub const W: f32 = 2400.0;
pub const H: f32 = 1080.0;
const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
const RAYA: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x20);

/// Lienzo de 2400×1080 encajado en la pantalla.
pub fn lienzo(screen: Rect) -> Lienzo {
    let scale = (screen.width() / W).min(screen.height() / H);
    Lienzo { origin: screen.center() - vec2(W, H) * scale / 2.0, scale }
}

/// Lienzo para las pestañas que aún son formularios del PC (IMAGEN Y SONIDO, PC, BRIDGE;GATE):
/// su zona del PC (x 964, y 216, 900 de ancho) cae en la zona de contenido del móvil (x 1260,
/// y 212, 1080 de ancho), 1,2 veces más grande (filas más altas para el dedo).
/// Devuelve el lienzo, x, y, ancho y alto en unidades del formulario.
pub fn lienzo_formulario(screen: Rect) -> (Lienzo, f32, f32, f32, f32) {
    let m = lienzo(screen);
    let s = m.scale * 1.2;
    let origin = m.p(1260.0, 212.0) - vec2(964.0, 216.0) * s;
    (Lienzo { origin, scale: s }, 964.0, 216.0, 1080.0 / 1.2, (1050.0 - 212.0) / 1.2)
}

/// Título de una pestaña de formulario (como «PARTIDA» y «JUEGOS»).
pub fn titulo_formulario(p: &Painter, screen: Rect, s: &str) {
    let l = lienzo(screen);
    heavy(p, &l, 1260.0, 160.0, Align2::LEFT_CENTER, s, 70.0, B);
}

/// Un segmento recortado a un polígono convexo (Cyrus-Beck).
fn recorta(a: Pos2, b: Pos2, poly: &[Pos2]) -> Option<(Pos2, Pos2)> {
    let n = poly.len();
    let c = poly.iter().fold(vec2(0.0, 0.0), |s, p| s + p.to_vec2()) / n as f32;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    let d = b - a;
    for i in 0..n {
        let (p0, p1) = (poly[i], poly[(i + 1) % n]);
        let e = p1 - p0;
        let mut nn = vec2(-e.y, e.x);
        if nn.dot(c.to_pos2() - p0) < 0.0 {
            nn = -nn;
        }
        let num = nn.dot(a - p0);
        let den = nn.dot(d);
        if den.abs() < 1e-6 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = -num / den;
        if den > 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((a + d * t0, a + d * t1))
}

/// Fondo rayado a −45° (N y #1D1D20 cada 12 px) dentro de un polígono convexo.
fn rayado(p: &Painter, l: &Lienzo, q: &[Pos2]) {
    geom::fill(p, q, N);
    let bb = Rect::from_points(q);
    let paso = l.s(24.0) * std::f32::consts::SQRT_2;
    let ancho = l.s(12.0);
    let st = Stroke::new(ancho, RAYA);
    // (líneas de abajo a la izquierda a arriba a la derecha; se recorta con el polígono algo encogido)
    let c = bb.center();
    let enc: Vec<Pos2> = q.iter().map(|v| *v + (c - *v).normalized() * ancho * 0.5).collect();
    let mut x = bb.left() - bb.height();
    while x < bb.right() + paso {
        let a = pos2(x, bb.bottom());
        let b = pos2(x + bb.height(), bb.top());
        if let Some((a, b)) = recorta(a, b, &enc) {
            p.line_segment([a, b], st);
        }
        x += paso;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Estilo {
    Normal,
    Lleno,
    Rayado,
}

/// Iconos de las acciones (como los SVG del prototipo, 40×40).
#[derive(Clone, Copy)]
enum Icono {
    Opciones,
    Mas,
    Cruz,
}

fn icono(p: &Painter, l: &Lienzo, c: Pos2, i: Icono, col: Color32) {
    let s = l.scale;
    let st = Stroke::new(7.0 * s, col);
    match i {
        Icono::Opciones => {
            let cc = l.p(c.x, c.y);
            p.circle_filled(cc, 10.0 * s, col);
            for (x, y, w, h) in [(-4.0, -18.0, 8.0, 10.0), (-4.0, 8.0, 8.0, 10.0), (-18.0, -4.0, 10.0, 8.0), (8.0, -4.0, 10.0, 8.0)] {
                p.rect_filled(l.r(c.x + x, c.y + y, w, h), 0.0, col);
            }
            p.circle_filled(cc, 4.0 * s, N);
        }
        Icono::Mas => {
            p.line_segment([l.p(c.x, c.y - 16.0), l.p(c.x, c.y + 16.0)], st);
            p.line_segment([l.p(c.x - 16.0, c.y), l.p(c.x + 16.0, c.y)], st);
        }
        Icono::Cruz => {
            p.line_segment([l.p(c.x - 14.0, c.y - 14.0), l.p(c.x + 14.0, c.y + 14.0)], st);
            p.line_segment([l.p(c.x + 14.0, c.y - 14.0), l.p(c.x - 14.0, c.y + 14.0)], st);
        }
    }
}

fn micro_icono(p: &Painter, l: &Lienzo, c: Pos2, col: Color32) {
    let s = l.scale;
    p.rect_filled(l.r(c.x - 7.0, c.y - 18.0, 14.0, 24.0), 7.0 * s, col);
    let mut pts = Vec::new();
    for i in 0..=12 {
        let a = std::f32::consts::PI * i as f32 / 12.0;
        pts.push(l.p(c.x - 14.0 * a.cos(), c.y - 2.0 + 13.0 * a.sin()));
    }
    p.add(Shape::line(pts, Stroke::new(4.0 * s, col)));
    p.line_segment([l.p(c.x, c.y + 10.0), l.p(c.x, c.y + 18.0)], Stroke::new(4.0 * s, col));
}

/// Botón inclinado (borde 4 B): normal (fondo N), lleno (B) o rayado (peligroso). Con la tecla
/// visible según el aparato (`key_cap`: nada en táctil, su botón con mando, la letra con teclado).
#[allow(clippy::too_many_arguments)]
fn boton(ui: &egui::Ui, p: &Painter, l: &Lienzo, r: Rect, skew: f32, label: &str, px: f32, icon: Option<Icono>, estilo: Estilo, tecla: Option<&str>, centrado: bool, id: impl std::hash::Hash + std::fmt::Debug) -> egui::Response {
    let q = skew_quad(l.r(r.left(), r.top(), r.width(), r.height()), skew).to_vec();
    match estilo {
        Estilo::Lleno => geom::fill(p, &q, B),
        Estilo::Rayado => rayado(p, l, &q),
        Estilo::Normal => geom::fill(p, &q, N),
    }
    geom::line(p, &q, true, l.stroke(4.0, B));
    let fg = if estilo == Estilo::Lleno { N } else { B };
    let g = galley(p, l, label, bcb(), px, 0.0, fg);
    let gw = g.size().x / l.scale;
    let cy = r.center().y;
    let mut x = if centrado { r.center().x - gw / 2.0 - if icon.is_some() { 28.0 } else { 0.0 } } else { r.left() + 40.0 };
    if let Some(i) = icon {
        icono(p, l, pos2(x + 20.0, cy), i, fg);
        x += 56.0;
    }
    p.galley(l.p(x, cy) - vec2(0.0, g.size().y / 2.0), g, fg);
    if let Some(cap) = tecla.and_then(key_cap) {
        let gc = galley(p, l, &cap, mono(), 22.0, 0.0, if estilo == Estilo::Lleno { B } else { N });
        let w = gc.size().x / l.scale + 18.0;
        let kr = l.r(r.right() - 26.0 - w, cy - 17.0, w, 34.0);
        p.rect_filled(kr, 0.0, if estilo == Estilo::Lleno { N } else { B });
        p.galley(kr.center() - gc.size() / 2.0, gc, N);
    }
    ui.interact(l.r(r.left(), r.top(), r.width(), r.height()), ui.id().with(("sala_m", id)), egui::Sense::click())
}

/// Círculo con la foto o la inicial.
fn avatar(p: &Painter, l: &Lienzo, c: Pos2, d: f32, name: &str, tex: Option<&egui::TextureHandle>, fondo: Color32) {
    let cc = l.p(c.x, c.y);
    p.circle_filled(cc, l.s(d / 2.0), fondo);
    if let Some(t) = tex {
        let r = Rect::from_center_size(cc, l.v(d * 0.8, d * 0.8));
        p.image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        let letter: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        heavy(p, l, c.x, c.y, Align2::CENTER_CENTER, &letter, d * 0.44, N);
    }
}

/// Recuerdo de un fotograma a otro (lo que no cabe en `Sala` sin tocar el PC).
fn mem<T: Clone + Send + Sync + 'static + Default>(ctx: &egui::Context, k: &str) -> T {
    ctx.data(|d| d.get_temp::<T>(egui::Id::new(("sala_m_mem", k)))).unwrap_or_default()
}
fn set_mem<T: Clone + Send + Sync + 'static>(ctx: &egui::Context, k: &str, v: T) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("sala_m_mem", k)), v));
}

impl Sala {
    /// La sala del móvil (lo de las teclas ya lo ha hecho `ui`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ui_movil(&mut self, ui: &mut egui::Ui, mut d: Data, order: &[usize], input: bool, typing: bool, mut act: Option<Action>) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = lienzo(screen);
        let p = ui.painter_at(screen);
        let k = |key: Key| if input && !typing { ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, modifiers, .. } if *kk == key && !modifiers.ctrl)).count()) as isize } else { 0 };
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let mut tocado = false;
        // (con la ficha o las opciones abiertas, lo de debajo no se toca)
        let libre = self.ficha.is_none() && self.options.is_none();
        if self.ficha.is_none() {
            if mem::<bool>(&ctx, "ficha_vista") {
                tracing::info!("sala: la ficha se cerró fuera de la sala del móvil");
            }
            set_mem(&ctx, "ficha_vista", false);
        }
        if ctx.input(|i| i.pointer.any_click()) {
            tracing::info!("sala: toque en {:?} (lienzo {:?})", ctx.input(|i| i.pointer.interact_pos()), ctx.input(|i| i.pointer.interact_pos()).map(|q| l.inv(q)));
        }
        if self.options.is_none() {
            set_mem(&ctx, "opc_vista", false);
        }
        // ---- fondo: el juego detrás, tapado (el prototipo es opaco)
        p.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 246));
        // columna izquierda con su diagonal (#izq: 900 de ancho, abajo al 78 %) y la línea blanca
        let dx = -260.0 * (1.0 - t);
        let izq = [l.p(0.0, 0.0), l.p(900.0 + dx, 0.0), l.p(702.0 + dx, H), l.p(0.0, H)];
        geom::fill(&p, &izq, Color32::from_rgb(0x12, 0x12, 0x14));
        let a = 11.5f32.to_radians();
        p.line_segment([l.p(884.0 + dx, -20.0), l.p(884.0 + dx - 1140.0 * a.sin(), -20.0 + 1140.0 * a.cos())], l.stroke(8.0, B));
        // ---- izquierda: el juego
        let lx = 130.0 + dx * 0.4;
        let head = if d.local { tx("SESIÓN EN ESTE PC", "SESSION ON THIS PC") } else { tx("JUGANDO EN", "PLAYING ON") };
        text(&p, &l, lx, 72.0, Align2::LEFT_CENTER, &format!("{head} · {}", d.pc.to_uppercase()), mono(), 22.0, 5.0, G5);
        {
            let clip = p.with_clip_rect(l.r(0.0, 80.0, 760.0, 130.0));
            let title = if d.game.is_empty() { tx("CONECTADO", "CONNECTED") } else { d.game.to_uppercase() };
            heavy(&clip, &l, lx, 144.0, Align2::LEFT_CENTER, &title, 96.0, B);
        }
        let players = d.players.iter().filter(|pl| !pl.spectator).count();
        let info = if d.time.is_empty() { format!("{players} / {} {}", d.max, tx("JUGADORES", "PLAYERS")) } else { format!("{} · {players} / {} {}", d.time.to_uppercase(), d.max, tx("JUGADORES", "PLAYERS")) };
        text(&p, &l, lx, 208.0, Align2::LEFT_CENTER, &info, mono(), 22.0, 5.0, G5);
        if !d.role.is_empty() {
            let g = galley(&p, &l, &d.role.to_uppercase(), bcb(), 36.0, 0.0, N);
            let r = l.r(lx, 262.0, g.size().x / l.scale + 48.0, 62.0);
            geom::fill(&p, &skew_quad(r, -10.0), B);
            p.galley(r.center() - g.size() / 2.0, g, N);
        }
        // acciones: OPCIONES (admin) · INVITAR · DESCONECTAR/TERMINAR (rayado, dos toques)
        let disc_armed: bool = mem(&ctx, "disc");
        let mut y = 366.0;
        let mut acciones: Vec<(String, Icono, Estilo, &str, u8)> = Vec::new();
        if d.admin {
            acciones.push((tx("OPCIONES", "OPTIONS"), Icono::Opciones, Estilo::Normal, "A", 0));
        }
        if d.can_invite {
            acciones.push((tx("INVITAR", "INVITE"), Icono::Mas, Estilo::Normal, "I", 1));
        }
        let disc_txt = if disc_armed { tx("PULSA OTRA VEZ", "TAP AGAIN") } else if d.local { tx("TERMINAR", "END") } else { tx("DESCONECTAR", "DISCONNECT") };
        acciones.push((disc_txt, Icono::Cruz, if disc_armed { Estilo::Lleno } else { Estilo::Rayado }, "D", 2));
        let mut disc_click = k(Key::D) > 0 && self.ficha.is_none() && self.options.is_none() && !d.covered;
        for (label, ic, est, key, n) in &acciones {
            let r = Rect::from_min_size(pos2(lx, y), vec2(470.0, 104.0));
            let resp = boton(ui, &p, &l, r, -10.0, label, 38.0, Some(*ic), *est, Some(key), false, ("acc", *n));
            if resp.clicked() && input && libre {
                tocado = *n == 2;
                match n {
                    0 => {
                        self.options = Some(0);
                        sfx::play("abrir");
                    }
                    1 => act = Some(Action::Invite),
                    _ => disc_click = true,
                }
            }
            y += 118.0;
        }
        if disc_click {
            tocado = true;
            if disc_armed {
                act = Some(Action::Disconnect);
                set_mem(&ctx, "disc", false);
            } else {
                set_mem(&ctx, "disc", true);
                sfx::nav("mover");
            }
        }
        if let Some(n) = &d.notice {
            text(&p, &l, lx, 720.0, Align2::LEFT_CENTER, n, inter(), 24.0, 0.0, B);
        }
        if !d.stats.is_empty() {
            let w = d.stats.iter().map(|s| galley(&p, &l, s, mono(), 21.0, 3.0, B).size().x / l.scale).fold(0.0, f32::max) + 48.0;
            let h = 24.0 + d.stats.len() as f32 * 32.5;
            p.rect_filled(l.r(lx, 746.0, w, h), 0.0, Color32::BLACK);
            for (i, s) in d.stats.iter().enumerate() {
                text(&p, &l, lx + 24.0, 746.0 + 12.0 + 16.0 + i as f32 * 32.5, Align2::LEFT_CENTER, s, mono(), 21.0, 3.0, G5);
            }
        }
        // VOLVER AL JUEGO
        {
            let r = l.r(lx - 10.0, 904.0, 540.0, 116.0);
            let q = skew_quad(r, -8.0);
            geom::fill(&p, &q.map(|v| v + l.v(10.0, 10.0)), G3);
            geom::fill(&p, &q, B);
            let g = galley(&p, &l, &tx("VOLVER AL JUEGO", "BACK TO THE GAME"), bcb(), 60.0, 0.0, N);
            let gw = g.size().x / l.scale;
            let x0 = lx - 10.0 + 270.0 - (gw + 34.0 + 22.0) / 2.0;
            geom::fill(&p, &[l.p(x0, 940.0), l.p(x0 + 34.0, 962.0), l.p(x0, 984.0)], N);
            p.galley(l.p(x0 + 56.0, 962.0) - vec2(0.0, g.size().y / 2.0), g, N);
            if ui.interact(r, ui.id().with("sala_m_volver"), egui::Sense::click()).clicked() && input && libre {
                act = Some(Action::Close);
            }
        }
        // ---- pestañas: cajas de 340×104 en escalera (−22 por fila)
        let vis: &[usize] = if d.local { &[0, 1, 4] } else { &[0, 1, 2, 3, 4] };
        for (row, &i) in vis.iter().enumerate() {
            let x = 850.0 - row as f32 * 22.0 + 300.0 * (1.0 - t);
            let y = 150.0 + row as f32 * 126.0;
            let r = l.r(x, y, 340.0, 104.0);
            let q = skew_quad(r, -10.0);
            let on = i == self.tab;
            if on {
                geom::fill(&p, &q.map(|v| v + l.v(8.0, 8.0)), G3);
                geom::fill(&p, &q, B);
            } else {
                geom::fill(&p, &q, N);
                geom::line(&p, &q, true, l.stroke(4.0, B));
            }
            let label = if en() { TABS[i].1 } else { TABS[i].0 };
            let g = galley(&p, &l, label, bcb(), 46.0, 0.0, if on { N } else { B });
            // (la más larga, «IMAGEN Y SONIDO», se encoge para caber)
            let gw = g.size().x / l.scale;
            if gw > 290.0 {
                let g2 = galley(&p, &l, label, bcb(), 46.0 * 290.0 / gw, 0.0, if on { N } else { B });
                p.galley(l.p(x + 30.0, y + 52.0) - vec2(0.0, g2.size().y / 2.0), g2, N);
            } else {
                p.galley(l.p(x + 30.0, y + 52.0) - vec2(0.0, g.size().y / 2.0), g, N);
            }
            if ui.interact(r, ui.id().with(("sala_m_tab", i)), egui::Sense::click()).clicked() && input && libre && i != self.tab {
                self.tab = i;
                self.ficha = None;
                self.options = None;
                sfx::nav("pestana");
                act = Some(Action::Tab(i));
            }
        }
        let antes = self.ficha.is_some();
        match if d.covered { usize::MAX } else { self.tab } {
            0 => self.partida_movil(ui, &p, &l, &mut d, order, input, &mut act, &mut tocado),
            1 => self.juegos_movil(ui, &p, &l, &mut d, input, typing, &mut act, &mut tocado),
            _ => {}
        }
        if antes != self.ficha.is_some() {
            tracing::info!("sala: ficha {} (pestaña {}, tapada {})", if self.ficha.is_some() { "abierta" } else { "cerrada" }, self.tab, d.covered);
        }
        // (tocar en otro sitio desarma DESCONECTAR y CERRAR JUEGO)
        if ctx.input(|i| i.pointer.any_click()) && !tocado {
            set_mem(&ctx, "disc", false);
            self.close_armed = false;
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        act
    }

    #[allow(clippy::too_many_arguments)]
    fn partida_movil(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &mut Data, order: &[usize], input: bool, act: &mut Option<Action>, tocado: &mut bool) {
        let ctx = ui.ctx().clone();
        let cx = 1260.0;
        // cabecera: PARTIDA + estado + código
        let tr = heavy(p, l, cx, 160.0, Align2::LEFT_CENTER, &tx("PARTIDA", "GAME"), 70.0, B);
        let mut x = l.inv(tr.right_center()).x + 22.0;
        let st = match d.status.as_str() {
            "menu" => tx("EN EL MENÚ", "IN THE MENU"),
            "jugando" => tx("JUGANDO", "PLAYING"),
            _ => tx("ESPERANDO", "WAITING"),
        };
        let g = galley(p, l, &st, bcb(), 30.0, 0.0, N);
        let r = l.r(x, 136.0, g.size().x / l.scale + 36.0, 48.0);
        geom::fill(p, &skew_quad(r, -10.0), B);
        let gw = g.size().x / l.scale;
        p.galley(r.center() - g.size() / 2.0, g, N);
        x += gw + 36.0 + 22.0;
        let mut extra = Vec::new();
        if let Some(c) = &d.code {
            extra.push(format!("{} {}", tx("CÓDIGO", "CODE"), c.to_uppercase()));
        }
        extra.push(if d.closed { tx("CERRADA", "CLOSED") } else { tx("ABIERTA", "OPEN") });
        if d.pads_locked {
            extra.push(tx("MANDOS BLOQUEADOS", "CONTROLLERS LOCKED"));
        }
        text(p, l, x, 160.0, Align2::LEFT_CENTER, &extra.join(" · "), mono(), 20.0, 3.0, G5);
        // fichas de los jugadores: 2 columnas, 160 de alto (más bajas si hay más de 4 plazas)
        let seats = d.max.clamp(1, 8);
        let rows = (seats as usize).div_ceil(2);
        let ch = if rows <= 2 { 160.0 } else { ((336.0 - (rows as f32 - 1.0) * 16.0) / rows as f32).max(100.0) };
        let kk = (ch / 160.0).max(0.62);
        let cw = (1080.0 - 16.0) / 2.0;
        let y0 = 212.0;
        let mut hint_done = false;
        for n in 1..=seats {
            let i = (n - 1) as usize;
            let (cxx, cyy) = (cx + (i % 2) as f32 * (cw + 16.0), y0 + (i / 2) as f32 * (ch + 16.0));
            let r = l.r(cxx, cyy, cw, ch);
            let pl = d.players.iter().enumerate().find(|(_, pl)| pl.slot == n && !pl.spectator);
            let jt = format!("J{n}");
            match pl {
                Some((pi, pl)) => {
                    let on = order.get(self.sel) == Some(&pi);
                    p.rect_filled(r, 0.0, D1);
                    p.rect_stroke(r, 0.0, l.stroke(if pl.me { 5.0 } else { 3.0 }, if pl.me { B } else if on { G5 } else { G3 }), egui::StrokeKind::Inside);
                    if on && !pl.me {
                        p.rect_stroke(r.expand(l.s(3.0)), 0.0, l.stroke(2.0, G5), egui::StrokeKind::Outside);
                    }
                    let clip = p.with_clip_rect(r);
                    text(&clip, l, cxx + cw - 18.0, cyy + 6.0 + 38.0 * kk, Align2::RIGHT_CENTER, &jt, bcb(), 64.0 * kk, 0.0, G3);
                    let av = 96.0 * kk;
                    avatar(&clip, l, pos2(cxx + 24.0 + av / 2.0, cyy + ch / 2.0), av, &pl.name, pl.avatar.as_ref(), B);
                    let tx0 = cxx + 24.0 + av + 22.0;
                    let top = cyy + ch / 2.0 - 57.0 * kk;
                    let name = if pl.me { tx("TÚ", "YOU") } else { pl.name.to_uppercase() };
                    heavy(&clip, l, tx0, top + 25.0 * kk, Align2::LEFT_CENTER, &name, 44.0 * kk, B);
                    let mut tags: Vec<(String, bool)> = Vec::new();
                    if pl.admin {
                        tags.push(("ADMIN".into(), true));
                    }
                    tags.push((if pl.keyboard { tx("TECLADO", "KEYBOARD") } else if pl.me { yo_mando() } else { tx("MANDO", "CONTROLLER") }, false));
                    if pl.muted {
                        tags.push((tx("SILENCIADO", "MUTED"), false));
                    }
                    let mut tx_ = tx0;
                    for (tg, filled) in &tags {
                        let g = galley(&clip, l, tg, bcb(), 22.0 * kk, 0.0, if *filled { N } else { B });
                        let tr = l.r(tx_, top + 56.0 * kk, g.size().x / l.scale + 20.0, 30.0 * kk);
                        let q = skew_quad(tr, -10.0);
                        if *filled {
                            geom::fill(&clip, &q, B);
                        }
                        geom::line(&clip, &q, true, l.stroke(3.0, B));
                        let w = g.size().x / l.scale;
                        clip.galley(tr.center() - g.size() / 2.0, g, N);
                        tx_ += w + 20.0 + 8.0;
                    }
                    if ch >= 140.0 {
                        let sub = if pl.me { tx("ESTE MÓVIL", "THIS PHONE") } else { pl.sub.to_uppercase() };
                        text(&clip, l, tx0, top + 104.0 * kk, Align2::LEFT_CENTER, &sub, mono(), 18.0, 2.0, G4);
                    }
                    if !pl.me && !hint_done && crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) == crate::textos::MODO_TACTIL && ch >= 140.0 {
                        hint_done = true;
                        text(&clip, l, cxx + cw - 18.0, cyy + ch - 24.0, Align2::RIGHT_CENTER, &tx("TOCA = FICHA", "TAP = PROFILE"), mono(), 18.0, 2.0, G4);
                    }
                    let rc = ui.interact(r, ui.id().with(("sala_m_pl", n)), egui::Sense::click());
                    if rc.clicked() {
                        tracing::info!("sala: toque en la ficha J{n} (input {input}, ficha {:?}, opciones {:?})", self.ficha.is_some(), self.options.is_some());
                    }
                    if rc.clicked() && input && self.ficha.is_none() && self.options.is_none() {
                        self.sel = order.iter().position(|o| *o == pi).unwrap_or(0);
                        self.ficha = Some((pl.id, 0, None));
                        sfx::play("abrir");
                        *tocado = true;
                    }
                }
                None => {
                    if let Some((_, name, secs)) = d.reserved.iter().find(|r| r.0 == n) {
                        // reconectando: apagada (60 %), con la cuenta atrás
                        let mut rp = p.with_clip_rect(r);
                        rp.multiply_opacity(0.6);
                        rp.rect_filled(r, 0.0, D1);
                        rp.rect_stroke(r, 0.0, l.stroke(3.0, G3), egui::StrokeKind::Inside);
                        text(&rp, l, cxx + cw - 18.0, cyy + 6.0 + 38.0 * kk, Align2::RIGHT_CENTER, &jt, bcb(), 64.0 * kk, 0.0, G3);
                        let av = 96.0 * kk;
                        let tex = d.reserved_tex.iter().find(|t| t.0 == n).and_then(|t| t.1.as_ref());
                        avatar(&rp, l, pos2(cxx + 24.0 + av / 2.0, cyy + ch / 2.0), av, name, tex, G5);
                        let tx0 = cxx + 24.0 + av + 22.0;
                        let top = cyy + ch / 2.0 - 40.0 * kk;
                        heavy(&rp, l, tx0, top + 25.0 * kk, Align2::LEFT_CENTER, &name.to_uppercase(), 44.0 * kk, G5);
                        text(&rp, l, tx0, top + 70.0 * kk, Align2::LEFT_CENTER, &format!("{} · {} {}:{:02}", tx("RECONECTANDO", "RECONNECTING"), tx("SE GUARDA", "KEPT FOR"), secs / 60, secs % 60), mono(), 18.0, 2.0, G4);
                    } else {
                        // libre: borde a trazos
                        let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                        let st = l.stroke(3.0, G3);
                        for w in pts.windows(2) {
                            let (a, b) = (w[0], w[1]);
                            let len = (b - a).length();
                            let dir = (b - a) / len.max(1.0);
                            let mut tt = 0.0;
                            while tt < len {
                                p.line_segment([a + dir * tt, a + dir * (tt + l.s(9.0)).min(len)], st);
                                tt += l.s(15.0);
                            }
                        }
                        heavy(p, l, cxx + 24.0, cyy + ch / 2.0, Align2::LEFT_CENTER, &format!("{jt} · {}", tx("LIBRE", "FREE")), 40.0 * kk, G3);
                    }
                }
            }
        }
        // espectadores
        let mut y = y0 + rows as f32 * (ch + 16.0) + 0.0;
        let specs: Vec<(usize, &Player)> = d.players.iter().enumerate().filter(|(_, pl)| pl.spectator).collect();
        let et = text(p, l, cx, y + 36.0, Align2::LEFT_CENTER, &format!("{} {} / {}", tx("ESPECTADORES", "SPECTATORS"), specs.len(), d.max_spec), mono(), 22.0, 5.0, G5);
        let mut sx = l.inv(et.right_center()).x + 30.0;
        for (pi, pl) in &specs {
            let on = order.get(self.sel) == Some(pi);
            let label = format!("{}{}{}", pl.name.to_uppercase(), if pl.queued > 0 { format!(" · {} {}", tx("COLA", "QUEUE"), pl.queued) } else { tx(" · SOLO MIRA", " · WATCHING") }, if pl.me { tx(" (TÚ)", " (YOU)") } else { String::new() });
            let g = galley(p, l, &label, bcb(), 30.0, 0.0, if on { N } else { B });
            let w = g.size().x / l.scale + 40.0 + 56.0;
            if sx + w > 2340.0 {
                break;
            }
            let r = l.r(sx, y, w, 72.0);
            let q = skew_quad(r, -10.0);
            if on {
                geom::fill(p, &q, B);
            }
            geom::line(p, &q, true, l.stroke(3.0, G5));
            avatar(p, l, pos2(sx + 20.0 + 22.0, y + 36.0), 44.0, &pl.name, pl.avatar.as_ref(), G5);
            p.galley(l.p(sx + 20.0 + 44.0 + 12.0, y + 36.0) - vec2(0.0, g.size().y / 2.0), g, N);
            if ui.interact(r, ui.id().with(("sala_m_sp", *pi)), egui::Sense::click()).clicked() && input && self.ficha.is_none() {
                self.sel = order.iter().position(|o| o == pi).unwrap_or(0);
                self.ficha = Some((pl.id, 0, None));
                *tocado = true;
            }
            sx += w + 18.0;
        }
        y += 72.0 + 20.0;
        // peticiones / votación: barra blanca con SÍ y NO (96 px)
        let banner = if let Some(r) = d.reqs.first() {
            Some((r.text.clone(), Some((r.yes.clone(), r.no.clone()))))
        } else {
            d.vote.as_ref().map(|(t, can, mine)| {
                let t = match mine {
                    Some(true) => format!("{t} · {}", tx("HAS VOTADO SÍ", "YOU VOTED YES")),
                    Some(false) => format!("{t} · {}", tx("HAS VOTADO NO", "YOU VOTED NO")),
                    None => t.clone(),
                };
                (t, can.then(|| (RoomCmd::Cast { yes: true }, RoomCmd::Cast { yes: false })))
            })
        };
        if let Some((t, cmds)) = banner {
            let r = l.r(cx, y, 1080.0, 96.0);
            p.rect_filled(r, 0.0, B);
            let clip = p.with_clip_rect(l.r(cx, y, if cmds.is_some() { 700.0 } else { 1060.0 }, 96.0));
            text(&clip, l, cx + 24.0, y + 48.0, Align2::LEFT_CENTER, &t.to_uppercase(), bcb(), 32.0, 0.0, N);
            if let Some((yes, no)) = cmds {
                for (j, (lab, c)) in [(tx("SÍ", "YES"), yes), (tx("NO", "NO"), no)].into_iter().enumerate() {
                    let br = Rect::from_min_size(pos2(cx + 740.0 + j as f32 * 170.0, y + 8.0), vec2(150.0, 80.0));
                    let q = skew_quad(l.r(br.left(), br.top(), br.width(), br.height()), -10.0);
                    geom::fill(p, &q, if j == 0 { N } else { B });
                    geom::line(p, &q, true, l.stroke(4.0, N));
                    text(p, l, br.center().x, br.center().y, Align2::CENTER_CENTER, &lab, bcb(), 36.0, 0.0, if j == 0 { B } else { N });
                    if ui.interact(l.r(br.left(), br.top(), br.width(), br.height()), ui.id().with(("sala_m_voto", j)), egui::Sense::click()).clicked() && input {
                        *act = Some(Action::Room(c));
                    }
                }
            }
            y += 96.0 + 16.0;
        } else if let Some(lv) = &d.last_vote {
            text(p, l, cx, y + 16.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("VOTACIÓN", "VOTE"), lv.to_uppercase()), mono(), 20.0, 3.0, G5);
            y += 40.0;
        }
        // chat: caja de 300 (menos si no cabe) con la fila de escribir de 96 px
        let ch_h = (1046.0 - y).clamp(220.0, 300.0);
        self.chat_movil(ui, p, l, d, cx, y, ch_h, input, act);
        // ficha de un jugador (encima de todo)
        if self.ficha.is_some() {
            self.ficha_movil(ui, p, l, d, input, act);
            *tocado = true;
        }
        // opciones de la sala (admin): las del PC, más grandes (aún sin diseño de móvil)
        if self.options.is_some() {
            let s = l.scale * 1.45;
            let lk = Lienzo { origin: l.p(1210.0, 140.0) - vec2(1024.0, 220.0) * s, scale: s };
            let vista0: bool = mem(&ctx, "opc_vista");
            self.opciones(ui, p, &lk, 964.0, d, input && vista0, act);
            // (tocar fuera, cerrar)
            let r = lk.r(1024.0, 220.0, 760.0, 470.0);
            let vista: bool = mem(&ctx, "opc_vista");
            set_mem(&ctx, "opc_vista", true);
            if input && vista && ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| !r.contains(q))) {
                self.options = None;
            }
            *tocado = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn chat_movil(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &mut Data, cx: f32, top: f32, h: f32, input: bool, act: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let r = l.r(cx, top, 1080.0, h);
        p.rect_filled(r.translate(l.v(10.0, 10.0)), 0.0, G3);
        p.rect_filled(r, 0.0, D1);
        p.rect_stroke(r, 0.0, l.stroke(4.0, B), egui::StrokeKind::Inside);
        // sonido y entrada del último mensaje
        if let Some(n) = self.chat_n {
            if d.chat.len() > n {
                self.chat_at = Some(std::time::Instant::now());
                if d.chat.last().is_some_and(|(f, _)| !f.is_empty() && *f != d.me_label) {
                    sfx::play_ex("msg_recibido", 0.0, 0.45);
                }
            }
        }
        self.chat_n = Some(d.chat.len());
        // mensajes (de abajo arriba en la zona de 160)
        let ms_top = top + 16.0;
        let ms_bot = top + h - 16.0 - 96.0 - 10.0;
        let clip = p.with_clip_rect(l.r(cx + 24.0, ms_top, 1032.0, ms_bot - ms_top));
        let mut yy = ms_bot;
        for (from, msg) in d.chat.iter().rev() {
            let sys = from.is_empty() || from == "Bridge;Gate";
            yy -= 37.0;
            if yy + 37.0 < ms_top {
                break;
            }
            let cy = yy + 18.0;
            if sys {
                text(&clip, l, cx + 540.0, cy, Align2::CENTER_CENTER, &format!("— {} —", msg.to_uppercase()), mono(), 18.0, 2.0, G4);
            } else {
                let mine = *from == d.me_label;
                let who = if mine { tx("TÚ", "YOU") } else { from.to_uppercase() };
                let g = galley(&clip, l, &who, bcb(), 24.0, 0.0, N);
                let tr = l.r(cx + 24.0, cy - 15.0, g.size().x / l.scale + 20.0, 30.0);
                clip.rect_filled(tr, 0.0, B);
                let w = g.size().x / l.scale;
                clip.galley(tr.center() - g.size() / 2.0, g, N);
                text(&clip, l, cx + 24.0 + w + 20.0 + 12.0, cy, Align2::LEFT_CENTER, msg, inter(), 26.0, 0.0, B);
            }
        }
        if d.chat.is_empty() {
            text(p, l, cx + 24.0, ms_top + 24.0, Align2::LEFT_CENTER, &tx("Aún no hay mensajes.", "No messages yet."), inter(), 26.0, 0.0, G4);
        }
        // fila de escribir: campo + MICRO (110) + ENVIAR (200), 96 de alto
        let fy = top + h - 16.0 - 96.0;
        let fw = 1080.0 - 32.0 - 110.0 - 200.0 - 28.0;
        let fr = l.r(cx + 16.0, fy, fw, 96.0);
        let id = egui::Id::new(("p5tf", "sala_chat"));
        let focus = ctx.memory(|m| m.has_focus(id));
        p.rect_stroke(fr, 0.0, l.stroke(3.0, if focus { B } else { G3 }), egui::StrokeKind::Inside);
        let before = d.chat_input.chars().count();
        let te = egui::TextEdit::singleline(d.chat_input)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(l.font(mono(), 24.0))
            .text_color(B)
            .char_limit(300)
            .hint_text(egui::RichText::new(tx("ESCRIBE UN MENSAJE…", "WRITE A MESSAGE…")).color(G4).font(l.font(mono(), 24.0)))
            .desired_width(l.s(fw - 44.0));
        let resp = ui.put(l.r(cx + 16.0 + 22.0, fy + 30.0, fw - 44.0, 36.0), te);
        if fr.contains(ctx.input(|i| i.pointer.interact_pos().unwrap_or_default())) && ctx.input(|i| i.pointer.any_click()) && input {
            resp.request_focus();
        }
        if resp.changed() && d.chat_input.chars().count() > before {
            sfx::play("teclear");
        }
        let mut enviar = resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
        // MICRO
        let mr = Rect::from_min_size(pos2(cx + 16.0 + fw + 14.0, fy), vec2(110.0, 96.0));
        let q = skew_quad(l.r(mr.left(), mr.top(), mr.width(), mr.height()), -10.0);
        let mic_on = d.micro;
        geom::fill(p, &q, if mic_on { B } else { N });
        geom::line(p, &q, true, l.stroke(4.0, B));
        micro_icono(p, l, mr.center(), if mic_on { N } else { B });
        if !mic_on {
            p.line_segment([l.p(mr.center().x - 22.0, mr.center().y + 22.0), l.p(mr.center().x + 22.0, mr.center().y - 22.0)], l.stroke(4.0, B));
        }
        if ui.interact(l.r(mr.left(), mr.top(), mr.width(), mr.height()), ui.id().with("sala_m_mic"), egui::Sense::click()).clicked() && input {
            *act = Some(Action::Micro);
        }
        // ENVIAR
        let er = Rect::from_min_size(pos2(mr.right() + 14.0, fy), vec2(200.0, 96.0));
        let q = skew_quad(l.r(er.left(), er.top(), er.width(), er.height()), -10.0);
        geom::fill(p, &q, B);
        text(p, l, er.center().x, er.center().y, Align2::CENTER_CENTER, &tx("ENVIAR", "SEND"), bcb(), 38.0, 0.0, N);
        if ui.interact(l.r(er.left(), er.top(), er.width(), er.height()), ui.id().with("sala_m_enviar"), egui::Sense::click()).clicked() && input {
            enviar = true;
        }
        if enviar && !d.chat_input.trim().is_empty() {
            *act = Some(Action::Chat(std::mem::take(d.chat_input).trim().to_string()));
            sfx::play_ex("msg_enviado", 0.0, 0.45);
        }
    }

    fn ficha_movil(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &mut Data, input: bool, act: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let Some((id, s, armed)) = self.ficha else { return };
        let Some(pl) = d.players.iter().find(|pl| pl.id == id) else {
            tracing::info!("sala: la ficha {id} no está entre {:?}", d.players.iter().map(|p| p.id).collect::<Vec<_>>());
            self.ficha = None;
            return;
        };
        let items = Self::ficha_items(&*d, pl);
        if !mem::<bool>(&ctx, "ficha_vista") {
            tracing::info!("sala: ficha de {} abierta ({} opciones)", pl.name, items.len());
        }
        // (el toque que la abre no cuenta para sus botones: VER PERFIL cae justo debajo)
        let input = input && mem::<bool>(&ctx, "ficha_vista");
        set_mem(&ctx, "ficha_vista", true);
        let (x0, y0, w) = (1180.0, 80.0, 1100.0);
        let rows = items.len().div_ceil(2);
        let iy = y0 + 34.0 + 120.0 + 26.0;
        let cer_y = iy + rows as f32 * 120.0 - 16.0 + 24.0;
        let h = cer_y + 100.0 + 34.0 - y0;
        // velo
        p.rect_filled(ui.max_rect(), 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0xD0));
        // giro de −1° alrededor del centro de la ficha
        let c = pos2(x0 + w / 2.0, y0 + h / 2.0);
        let a = (-1.0f32).to_radians();
        let rot = |q: Pos2| -> Pos2 {
            let v = q - c;
            let r = pos2(c.x + v.x * a.cos() - v.y * a.sin(), c.y + v.x * a.sin() + v.y * a.cos());
            l.p(r.x, r.y)
        };
        let quad = |x: f32, y: f32, w: f32, h: f32, skew: f32| -> Vec<Pos2> {
            let dx = h * skew.abs().to_radians().tan() / 2.0;
            [pos2(x + dx, y), pos2(x + w + dx, y), pos2(x + w - dx, y + h), pos2(x - dx, y + h)].iter().map(|q| rot(*q)).collect()
        };
        let txt = |p: &Painter, x: f32, y: f32, s: &str, fam: FontFamily, px: f32, sp: f32, col: Color32, align: Align2| {
            let g = galley(p, l, s, fam, px, sp, col);
            let sz = g.size() / l.scale;
            let cxy = pos2(x - align.x().to_factor() * sz.x + sz.x / 2.0, y);
            text_rot(p, rot(cxy), g, -1.0, col);
        };
        geom::fill(p, &quad(x0 + 16.0, y0 + 16.0, w, h, 0.0), G3);
        let card = quad(x0, y0, w, h, 0.0);
        geom::fill(p, &card, N);
        geom::line(p, &card, true, l.stroke(5.0, B));
        // cabecera: foto ⌀120 y nombre
        let avc = rot(pos2(x0 + 40.0 + 60.0, y0 + 34.0 + 60.0));
        p.circle_filled(avc, l.s(60.0), B);
        if let Some(t) = pl.avatar.as_ref() {
            p.image(t.id(), Rect::from_center_size(avc, l.v(96.0, 96.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            let letter: String = pl.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            let g = galley(p, l, &letter, inter(), 56.0, 0.0, N);
            text_rot(p, avc, g, -1.0, N);
        }
        let nx = x0 + 40.0 + 120.0 + 26.0;
        txt(p, nx, y0 + 34.0 + 46.0, &if pl.me { tx("TÚ", "YOU") } else { pl.name.to_uppercase() }, inter(), 62.0, -2.0, B, Align2::LEFT_CENTER);
        let mut sub = vec![if pl.spectator { tx("ESPECTADOR", "SPECTATOR") } else { format!("J{}", pl.slot) }];
        if !pl.sub.is_empty() {
            sub.push(pl.sub.to_uppercase());
        }
        sub.push(if pl.keyboard { tx("TECLADO", "KEYBOARD") } else { tx("MANDO", "CONTROLLER") });
        if pl.admin {
            sub.push("ADMIN".into());
        }
        txt(p, nx, y0 + 34.0 + 96.0, &sub.join(" · "), mono(), 20.0, 3.0, G5, Align2::LEFT_CENTER);
        // opciones: 2 columnas de 100 px; las peligrosas, rayadas y con dos toques
        let colw = (w - 80.0 - 16.0) / 2.0;
        let mut clicked_any = false;
        for (i, (label, cmd, confirm)) in items.iter().enumerate() {
            let (ix, iyy) = (x0 + 40.0 + (i % 2) as f32 * (colw + 16.0), iy + (i / 2) as f32 * 120.0);
            let q = quad(ix, iyy, colw, 104.0, -8.0);
            let arm = armed == Some(i);
            let on = i == s && crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) != crate::textos::MODO_TACTIL;
            if arm {
                geom::fill(p, &q, B);
            } else if *confirm {
                rayado(p, l, &q);
            } else {
                geom::fill(p, &q, N);
            }
            geom::line(p, &q, true, l.stroke(if on { 6.0 } else { 4.0 }, B));
            let fg = if arm { N } else { B };
            txt(p, ix + 30.0, iyy + 52.0, label, bcb(), 38.0, 0.0, fg, Align2::LEFT_CENTER);
            if *confirm {
                let hint = if arm { tx("OTRA VEZ PARA CONFIRMAR", "AGAIN TO CONFIRM") } else { tx("TOCA DOS VECES", "TAP TWICE") };
                txt(p, ix + colw - 24.0, iyy + 52.0, &hint, mono(), 16.0, 2.0, if arm { N } else { G5 }, Align2::RIGHT_CENTER);
            }
            let resp = ui.interact(l.r(ix, iyy, colw, 104.0), ui.id().with(("sala_m_ficha", i)), egui::Sense::click());
            if resp.clicked() && input {
                clicked_any = true;
                match cmd {
                    None => {
                        *act = Some(Action::Profile(pl.user.clone()));
                        self.ficha = None;
                    }
                    Some(c) if !confirm || arm => {
                        *act = Some(Action::Room(c.clone()));
                        sfx::play("confirmar");
                        self.ficha = None;
                    }
                    Some(_) => self.ficha = Some((id, i, Some(i))),
                }
            }
        }
        // CERRAR (sustituye a «ESC CERRAR»)
        let q = quad(x0 + 40.0, cer_y, w - 80.0, 100.0, -8.0);
        geom::fill(p, &q, B);
        txt(p, x0 + w / 2.0, cer_y + 50.0, &tx("CERRAR", "CLOSE"), bcb(), 44.0, 0.0, N, Align2::CENTER_CENTER);
        let card_r = l.r(x0, y0, w, h);
        if ui.interact(l.r(x0 + 40.0, cer_y, w - 80.0, 100.0), ui.id().with("sala_m_ficha_cerrar"), egui::Sense::click()).clicked() && input {
            self.ficha = None;
            sfx::play("cerrar");
            return;
        }
        if input && !clicked_any && ctx.input(|i| i.pointer.any_click()) {
            let fuera = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|q| !card_r.contains(q));
            if fuera {
                self.ficha = None;
                sfx::play("cerrar");
            } else if let Some((id, s, Some(_))) = self.ficha {
                // tocar otra cosa desarma
                self.ficha = Some((id, s, None));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn juegos_movil(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &mut Data, input: bool, typing: bool, act: &mut Option<Action>, tocado: &mut bool) {
        let ctx = ui.ctx().clone();
        let cx = 1260.0;
        heavy(p, l, cx, 164.0, Align2::LEFT_CENTER, &tx("JUEGOS", "GAMES"), 70.0, B);
        if d.in_game {
            // MIS CONTROLES y CERRAR JUEGO (rayado, dos toques), a la derecha
            let lab2 = if self.close_armed { tx("PULSA OTRA VEZ", "TAP AGAIN") } else { tx("CERRAR JUEGO", "CLOSE GAME") };
            let w2 = galley(p, l, &lab2, bcb(), 36.0, 0.0, B).size().x / l.scale + 60.0;
            let lab1 = tx("MIS CONTROLES", "MY CONTROLS");
            let w1 = galley(p, l, &lab1, bcb(), 36.0, 0.0, B).size().x / l.scale + 60.0;
            let x2 = 2340.0 - w2;
            let x1 = x2 - 16.0 - w1;
            let r1 = boton(ui, p, l, Rect::from_min_size(pos2(x1, 110.0), vec2(w1, 104.0)), -10.0, &lab1, 36.0, None, Estilo::Normal, Some("C"), true, "ctl");
            let r2 = boton(ui, p, l, Rect::from_min_size(pos2(x2, 110.0), vec2(w2, 104.0)), -10.0, &lab2, 36.0, None, if self.close_armed { Estilo::Lleno } else { Estilo::Rayado }, Some("X"), true, "cerrar");
            if r1.clicked() && input {
                *act = Some(Action::Controls);
            }
            if r2.clicked() && input {
                *tocado = true;
                if self.close_armed {
                    *act = Some(Action::CloseGame);
                    self.close_armed = false;
                } else {
                    self.close_armed = true;
                }
            }
        }
        // buscador de 100 px
        let br = l.r(cx, 240.0, 1080.0, 104.0);
        let id = egui::Id::new(("p5tf", "sala_buscar"));
        let focus = ctx.memory(|m| m.has_focus(id));
        p.rect_stroke(br, 0.0, l.stroke(4.0, if focus { B } else { G5 }), egui::StrokeKind::Inside);
        let lc = l.p(cx + 26.0 + 16.0, 240.0 + 48.0);
        p.circle_stroke(lc, l.s(13.0), l.stroke(4.0, G5));
        p.line_segment([lc + l.v(9.0, 9.0), lc + l.v(20.0, 20.0)], l.stroke(5.0, G5));
        let te = egui::TextEdit::singleline(d.search)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(l.font(mono(), 28.0))
            .text_color(B)
            .hint_text(egui::RichText::new(tx("NOMBRE DEL JUEGO…", "GAME NAME…")).color(G4).font(l.font(mono(), 28.0)))
            .desired_width(l.s(980.0));
        let resp = ui.put(l.r(cx + 90.0, 240.0 + 32.0, 970.0, 40.0), te);
        if input && ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q| br.contains(q))) {
            resp.request_focus();
        }
        let filter = d.search.to_lowercase();
        let list: Vec<&GameCard> = d.games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)).collect();
        let n = list.len();
        if self.gsel >= n {
            self.gsel = n.saturating_sub(1);
        }
        let cols = 5;
        if input && !typing && self.ficha.is_none() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, modifiers, .. } if *kk == key && !modifiers.ctrl)).count()) as isize;
            let mv = k(Key::ArrowRight) - k(Key::ArrowLeft) + cols as isize * (k(Key::ArrowDown) - k(Key::ArrowUp));
            if mv != 0 && n > 0 {
                self.gsel = (self.gsel as isize + mv).clamp(0, n as isize - 1) as usize;
                sfx::nav("mover");
                set_mem(&ctx, "gscroll_sel", true);
            }
            if k(Key::Enter) > 0 {
                if let Some(g) = list.get(self.gsel) {
                    *act = Some(Action::Launch(g.name.clone()));
                }
            }
            if k(Key::Slash) > 0 {
                focus_field(&ctx, "sala_buscar");
            }
            if d.in_game && k(Key::C) > 0 {
                *act = Some(Action::Controls);
            }
            if d.in_game && k(Key::X) > 0 {
                *tocado = true;
                if self.close_armed {
                    *act = Some(Action::CloseGame);
                    self.close_armed = false;
                } else {
                    self.close_armed = true;
                }
            }
        }
        // rejilla de 5 columnas (200 × 290, hueco 20) que se desplaza con el dedo
        let (gy, cw, chh, gap) = (372.0, 200.0, 290.0, 20.0);
        let area = l.r(cx - 20.0, gy - 20.0, 1120.0, 1060.0 - gy + 20.0);
        let total_rows = n.div_ceil(cols);
        let max_scroll = ((total_rows as f32) * (chh + gap) - gap - (1050.0 - gy)).max(0.0);
        let mut scroll: f32 = mem(&ctx, "gscroll");
        let drag = ui.interact(area, ui.id().with("sala_m_grid"), egui::Sense::drag());
        if drag.dragged() {
            scroll -= drag.drag_delta().y / l.scale;
        }
        if mem::<bool>(&ctx, "gscroll_sel") {
            let row = (self.gsel / cols) as f32;
            let top = row * (chh + gap);
            if top < scroll {
                scroll = top;
            } else if top + chh > scroll + (1050.0 - gy) {
                scroll = top + chh - (1050.0 - gy);
            }
            set_mem(&ctx, "gscroll_sel", false);
        }
        scroll = scroll.clamp(0.0, max_scroll);
        set_mem(&ctx, "gscroll", scroll);
        let clip = p.with_clip_rect(area);
        let mut abierto: Option<(usize, Rect)> = None;
        for (i, g) in list.iter().enumerate() {
            let (c, r) = (i % cols, i / cols);
            let y = gy + r as f32 * (chh + gap) - scroll;
            if y + chh < gy - 20.0 || y > 1060.0 {
                continue;
            }
            let x = cx + c as f32 * (cw + gap);
            let rr = Rect::from_min_size(pos2(x, y), vec2(cw, chh));
            if g.playing {
                abierto = Some((i, rr));
                continue;
            }
            let sel = i == self.gsel && crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) != crate::textos::MODO_TACTIL;
            self.carta(&clip, l, rr, g, 0.0, sel, false);
            let vis = l.r(x, y, cw, chh).intersect(area);
            if vis.height() > 0.0 && ui.interact(vis, ui.id().with(("sala_m_g", i)), egui::Sense::click()).clicked() && input {
                if self.gsel == i {
                    *act = Some(Action::Launch(g.name.clone()));
                } else {
                    self.gsel = i;
                }
            }
        }
        // el abierto, girado −2° con su sombra (encima de los demás)
        if let Some((i, rr)) = abierto {
            self.carta(&clip, l, rr, list[i], -2.0, true, true);
            let vis = l.r(rr.left(), rr.top(), rr.width(), rr.height()).intersect(area);
            if vis.height() > 0.0 && ui.interact(vis, ui.id().with(("sala_m_g", i)), egui::Sense::click()).clicked() && input {
                self.gsel = i;
            }
        }
        if n == 0 {
            text(p, l, cx, gy + 40.0, Align2::LEFT_CENTER, &tx("No hay juegos.", "No games."), inter(), 28.0, 0.0, G4);
        }
    }

    /// Una carátula de la rejilla (fondo D2, borde 3 G3, nombre abajo); la abierta, girada, con
    /// borde 5 B, sombra y «ABIERTO».
    #[allow(clippy::too_many_arguments)]
    fn carta(&self, p: &Painter, l: &Lienzo, r: Rect, g: &GameCard, rot_deg: f32, sel: bool, abierto: bool) {
        let c = r.center();
        let a = rot_deg.to_radians();
        let tr = |x: f32, y: f32| -> Pos2 {
            let v = vec2(x, y) - c.to_vec2();
            l.p(c.x + v.x * a.cos() - v.y * a.sin(), c.y + v.x * a.sin() + v.y * a.cos())
        };
        let quad = |x: f32, y: f32, w: f32, h: f32| [tr(x, y), tr(x + w, y), tr(x + w, y + h), tr(x, y + h)];
        let fuerte = sel || abierto;
        if abierto {
            geom::fill(p, &quad(r.left() + 10.0, r.top() + 10.0, r.width(), r.height()), G3);
        }
        let all = quad(r.left(), r.top(), r.width(), r.height());
        geom::fill(p, &all, D2);
        let bar_h = 58.0;
        if let Some(t) = g.tex.as_ref() {
            image_quad(p, t.id(), quad(r.left(), r.top(), r.width(), r.height() - bar_h), Color32::WHITE);
        }
        let bar = quad(r.left(), r.bottom() - bar_h, r.width(), bar_h);
        geom::fill(p, &bar, if fuerte { B } else { N });
        p.line_segment([bar[0], bar[1]], l.stroke(3.0, if fuerte { B } else { G3 }));
        geom::line(p, &all, true, l.stroke(if fuerte { 5.0 } else { 3.0 }, if fuerte { B } else { G3 }));
        let gl = galley(p, l, &g.name.to_uppercase(), bcb(), 28.0, 0.0, if fuerte { N } else { B });
        let gw = gl.size().x / l.scale;
        let k = if gw > r.width() - 28.0 { (r.width() - 28.0) / gw } else { 1.0 };
        let gl = if k < 1.0 { galley(p, l, &g.name.to_uppercase(), bcb(), 28.0 * k, 0.0, if fuerte { N } else { B }) } else { gl };
        let gsz = gl.size() / l.scale;
        text_rot(p, tr(r.left() + 14.0 + gsz.x / 2.0, r.bottom() - bar_h / 2.0), gl, rot_deg, if fuerte { N } else { B });
        if abierto {
            let tg = galley(p, l, &tx("ABIERTO", "OPEN"), bcb(), 20.0, 0.0, N);
            let tsz = tg.size() / l.scale;
            let q = quad(r.right() - 10.0 - tsz.x - 20.0, r.top() + 10.0, tsz.x + 20.0, tsz.y + 4.0);
            geom::fill(p, &q, B);
            text_rot(p, tr(r.right() - 10.0 - tsz.x / 2.0 - 10.0, r.top() + 12.0 + tsz.y / 2.0), tg, rot_deg, N);
        }
    }
}

/// Con qué juegas tú (la etiqueta de tu ficha): táctil = mando táctil.
fn yo_mando() -> String {
    match crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) {
        crate::textos::MODO_TECLADO => tx("TECLADO", "KEYBOARD"),
        crate::textos::MODO_MANDO => tx("MANDO", "CONTROLLER"),
        _ => tx("MANDO TÁCTIL", "TOUCH CONTROLLER"),
    }
}
