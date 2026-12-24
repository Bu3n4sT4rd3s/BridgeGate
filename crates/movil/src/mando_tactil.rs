//! Mando táctil de la partida (diseno/spec-android.md §1, prototipo zz18_mando_tactil.html):
//! lienzo de 2400×1080 escalado al móvil, controles semitransparentes multitáctiles, pestaña
//! SALA arriba (abre la sala), modo de edición (mover, tamaño, opacidad, 4 disposiciones) que
//! se guarda por juego y usuario. Se oculta solo si hay un mando de verdad.
use crate::ui::p5::{self, B, G3, G5, N};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Tipo {
    /// Paralelogramo (skewX), texto BC `px`.
    Gatillo { skew: f32, px: f32 },
    Stick,
    Cruceta,
    Boton,
    Pestana,
}

#[derive(Clone, Copy, PartialEq)]
enum Ancla {
    Izq,
    Der,
    Centro,
}

struct Control {
    id: &'static str,
    tipo: Tipo,
    r: [f32; 4],
    ancla: Ancla,
}

const G: Tipo = Tipo::Gatillo { skew: -14.0, px: 46.0 };
const P: Tipo = Tipo::Gatillo { skew: -12.0, px: 24.0 };

#[rustfmt::skip]
const CONTROLES: [Control; 14] = [
    Control { id: "L2", tipo: G, r: [110.0, 40.0, 260.0, 96.0], ancla: Ancla::Izq },
    Control { id: "L1", tipo: G, r: [150.0, 160.0, 260.0, 96.0], ancla: Ancla::Izq },
    Control { id: "R2", tipo: G, r: [2030.0, 40.0, 260.0, 96.0], ancla: Ancla::Der },
    Control { id: "R1", tipo: G, r: [1990.0, 160.0, 260.0, 96.0], ancla: Ancla::Der },
    Control { id: "L3", tipo: Tipo::Stick, r: [150.0, 300.0, 300.0, 300.0], ancla: Ancla::Izq },
    Control { id: "CRUCETA", tipo: Tipo::Cruceta, r: [540.0, 640.0, 330.0, 330.0], ancla: Ancla::Izq },
    Control { id: "Y", tipo: Tipo::Boton, r: [2040.0, 300.0, 130.0, 130.0], ancla: Ancla::Der },
    Control { id: "X", tipo: Tipo::Boton, r: [1900.0, 430.0, 130.0, 130.0], ancla: Ancla::Der },
    Control { id: "B", tipo: Tipo::Boton, r: [2180.0, 430.0, 130.0, 130.0], ancla: Ancla::Der },
    Control { id: "A", tipo: Tipo::Boton, r: [2040.0, 560.0, 130.0, 130.0], ancla: Ancla::Der },
    Control { id: "R3", tipo: Tipo::Stick, r: [1530.0, 680.0, 300.0, 300.0], ancla: Ancla::Der },
    Control { id: "SELECT", tipo: P, r: [1000.0, 960.0, 180.0, 70.0], ancla: Ancla::Centro },
    Control { id: "START", tipo: P, r: [1220.0, 960.0, 180.0, 70.0], ancla: Ancla::Centro },
    Control { id: "SESION", tipo: Tipo::Pestana, r: [1080.0, 0.0, 240.0, 76.0], ancla: Ancla::Centro },
];

const DISPOSICIONES: [(&str, &str); 4] = [("completo", "COMPLETO"), ("sticks", "SOLO STICKS"), ("carreras", "CARRERAS"), ("mio", "MÍO")];

fn visible(disp: &str, id: &str) -> bool {
    match disp {
        "sticks" => matches!(id, "L3" | "R3" | "A" | "B" | "X" | "Y" | "START" | "SESION"),
        "carreras" => matches!(id, "L3" | "L2" | "R2" | "A" | "B" | "SESION"),
        _ => true,
    }
}

/// Escala de serie de cada control en una disposición (CARRERAS: L2/R2 grandes).
fn escala_base(disp: &str, id: &str) -> f32 {
    if disp == "carreras" && matches!(id, "L2" | "R2") { 1.5 } else { 1.0 }
}

/// Lo guardado de un juego: opacidad, disposición y lo movido/redimensionado en cada una.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
struct CfgJuego {
    opacidad: f32,
    disp: String,
    /// disposición → control → (dx, dy, escala) en el lienzo de 2400×1080
    ajustes: HashMap<String, HashMap<String, (f32, f32, f32)>>,
}

impl Default for CfgJuego {
    fn default() -> Self {
        Self { opacidad: 0.55, disp: "completo".into(), ajustes: HashMap::new() }
    }
}

fn ruta() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("mando-tactil.json")
}

fn cargar_todo() -> HashMap<String, CfgJuego> {
    std::fs::read(ruta()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

#[derive(Clone, Copy)]
struct Toque {
    ctl: usize,
    inicio: Pos2,
    t0: Instant,
    pos: Pos2,
    movido: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Gesto {
    Mover { ctl: usize, desde: Pos2, orig: (f32, f32) },
    Tamano { ctl: usize, centro: Pos2, d0: f32, orig: f32 },
    Deslizador { cual: u8 },
    Nada,
}

struct Editor {
    sel: usize,
    /// Abierto desde Ajustes → Mandos (sin partida): fondo gris neutro en vez del juego.
    neutro: bool,
    gesto: Option<(i32, Gesto)>,
    copia: CfgJuego,
}

pub struct MandoTactil {
    clave: String,
    cfg: CfgJuego,
    toques: HashMap<i32, Toque>,
    pulsos: [Option<Instant>; 2],
    editor: Option<Editor>,
    aviso: Option<Instant>,
    con_mando: bool,
}

/// Lo que sale de un fotograma del mando táctil.
#[derive(Default)]
pub struct Salida {
    pub pad: Option<crate::net::PadState>,
    /// Pestaña SALA tocada: abrir la sala.
    pub sesion: bool,
    /// Los toques los usa el mando (no van a la interfaz).
    pub captura: bool,
}

/// Lienzo de 2400×1080 sobre la pantalla (en puntos).
struct Lz {
    s: f32,
    w: f32,
    origin: Pos2,
}

impl Lz {
    fn new(screen: Rect) -> Self {
        let s = (screen.width() / 2400.0).min(screen.height() / 1080.0);
        Self { s, w: screen.width(), origin: screen.min }
    }
    /// Rectángulo de un control (con su desplazamiento y escala) en pantalla.
    fn rect(&self, c: &Control, adj: (f32, f32, f32)) -> Rect {
        let [x, y, w, h] = c.r;
        let (dx, dy, k) = adj;
        let (cx, cy) = (x + w / 2.0 + dx, y + h / 2.0 + dy);
        let sx = match c.ancla {
            Ancla::Izq => cx * self.s,
            Ancla::Der => self.w - (2400.0 - cx) * self.s,
            Ancla::Centro => self.w / 2.0 + (cx - 1200.0) * self.s,
        };
        Rect::from_center_size(self.origin + vec2(sx, cy * self.s), vec2(w, h) * k * self.s)
    }
    fn p(&self, x: f32, y: f32) -> Pos2 {
        // (el panel de edición, centrado como la pestaña)
        self.origin + vec2(self.w / 2.0 + (x - 1200.0) * self.s, y * self.s)
    }
}

fn alpha(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a.clamp(0.0, 1.0))
}

fn paralelo(r: Rect, skew: f32) -> Vec<Pos2> {
    let d = (skew.to_radians()).tan() * r.height() / 2.0;
    vec![pos2(r.left() - d, r.top()), pos2(r.right() - d, r.top()), pos2(r.right() + d, r.bottom()), pos2(r.left() + d, r.bottom())]
}

fn anillo_rayado(p: &Painter, c: Pos2, r: f32, st: Stroke) {
    let n = 36;
    for i in (0..n).step_by(2) {
        let a0 = i as f32 / n as f32 * std::f32::consts::TAU;
        let a1 = (i as f32 + 1.0) / n as f32 * std::f32::consts::TAU;
        p.line_segment([c + vec2(a0.cos(), a0.sin()) * r, c + vec2(a1.cos(), a1.sin()) * r], st);
    }
}

fn marco_rayado(p: &Painter, r: Rect, st: Stroke) {
    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    let paso = 14.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b - a).length();
        let dir = (b - a) / len.max(1.0);
        let mut t = 0.0;
        while t < len {
            p.line_segment([a + dir * t, a + dir * (t + paso * 0.6).min(len)], st);
            t += paso;
        }
    }
}

impl MandoTactil {
    pub fn new() -> Self {
        Self { clave: String::new(), cfg: CfgJuego::default(), toques: HashMap::new(), pulsos: [None; 2], editor: None, aviso: None, con_mando: false }
    }

    pub fn editando(&self) -> bool {
        self.editor.is_some()
    }

    /// Entrar en el modo de edición (desde la sala: «MIS CONTROLES»).
    pub fn editar(&mut self) {
        self.toques.clear();
        self.editor = Some(Editor { sel: 4, neutro: false, gesto: None, copia: self.cfg.clone() });
    }

    /// Editar desde Ajustes → Mandos: la disposición general (sin juego) sobre un fondo gris neutro.
    pub fn editar_neutro(&mut self, usuario: &str) {
        self.usar_juego(usuario, "");
        self.editar();
        if let Some(e) = &mut self.editor {
            e.neutro = true;
            e.copia = self.cfg.clone();
        }
    }

    fn usar_juego(&mut self, usuario: &str, juego: &str) {
        let clave = format!("{usuario}/{}", if juego.is_empty() { "_" } else { juego });
        if clave != self.clave {
            self.cfg = cargar_todo().remove(&clave).unwrap_or_default();
            self.clave = clave;
        }
    }

    fn guardar(&self) {
        let mut todo = cargar_todo();
        todo.insert(self.clave.clone(), self.cfg.clone());
        let _ = std::fs::write(ruta(), serde_json::to_vec_pretty(&todo).unwrap_or_default());
    }

    fn adj(&self, i: usize) -> (f32, f32, f32) {
        let c = &CONTROLES[i];
        let base = escala_base(&self.cfg.disp, c.id);
        match self.cfg.ajustes.get(&self.cfg.disp).and_then(|m| m.get(c.id)) {
            Some(&(dx, dy, k)) => (dx, dy, k),
            None => (0.0, 0.0, base),
        }
    }

    fn set_adj(&mut self, i: usize, a: (f32, f32, f32)) {
        let disp = self.cfg.disp.clone();
        self.cfg.ajustes.entry(disp).or_default().insert(CONTROLES[i].id.to_string(), a);
    }

    /// Un fotograma. `toques` = dedos en la pantalla (id, posición en puntos).
    pub fn frame(&mut self, ctx: &egui::Context, screen: Rect, toques: &[(i32, Pos2)], usuario: &str, juego: &str, hay_mando: bool) -> Salida {
        let neutro = self.editor.as_ref().is_some_and(|e| e.neutro);
        self.usar_juego(usuario, if neutro { "" } else { juego });
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("mando_tactil")));
        let lz = Lz::new(screen);
        if hay_mando && !self.con_mando {
            self.aviso = Some(Instant::now());
        }
        self.con_mando = hay_mando;
        if let Some(t) = self.aviso {
            if t.elapsed() < Duration::from_secs(3) {
                let r = Rect::from_center_size(lz.p(1200.0, 140.0), vec2(1100.0, 70.0) * lz.s);
                p.rect_filled(r, 0.0, B);
                p.text(r.center(), Align2::CENTER_CENTER, "MANDO CONECTADO · EL MANDO TÁCTIL SE OCULTA SOLO", FontId::new(30.0 * lz.s, p5::bc()), N);
                ctx.request_repaint();
            } else {
                self.aviso = None;
            }
        }
        if self.editor.is_some() {
            return self.frame_editor(&p, &lz, toques);
        }
        if hay_mando {
            self.toques.clear();
            return Salida::default();
        }
        let mut out = Salida { captura: true, ..Default::default() };
        // dedos nuevos: a qué control van; los que se fueron: se sueltan
        let rects: Vec<Option<Rect>> = (0..CONTROLES.len()).map(|i| visible(&self.cfg.disp, CONTROLES[i].id).then(|| lz.rect(&CONTROLES[i], self.adj(i)))).collect();
        for &(id, pos) in toques {
            if let Some(t) = self.toques.get_mut(&id) {
                t.pos = pos;
                if (pos - t.inicio).length() > 12.0 * lz.s {
                    t.movido = true;
                }
                continue;
            }
            let margen = 24.0 * lz.s;
            let hit = (0..CONTROLES.len()).filter(|&i| rects[i].is_some_and(|r| r.expand(margen).contains(pos))).min_by(|&a, &b| {
                let da = (rects[a].unwrap().center() - pos).length();
                let db = (rects[b].unwrap().center() - pos).length();
                da.total_cmp(&db)
            });
            if let Some(ctl) = hit {
                self.toques.insert(id, Toque { ctl, inicio: pos, t0: Instant::now(), pos, movido: false });
            }
        }
        let vivos: Vec<i32> = toques.iter().map(|t| t.0).collect();
        let fuera: Vec<i32> = self.toques.keys().copied().filter(|k| !vivos.contains(k)).collect();
        for id in fuera {
            let t = self.toques.remove(&id).unwrap();
            match CONTROLES[t.ctl].id {
                "SESION" => out.sesion = true,
                // un toque en el stick sin moverlo = pulsarlo (L3/R3)
                "L3" if !t.movido && t.t0.elapsed() < Duration::from_millis(300) => self.pulsos[0] = Some(Instant::now()),
                "R3" if !t.movido && t.t0.elapsed() < Duration::from_millis(300) => self.pulsos[1] = Some(Instant::now()),
                _ => {}
            }
        }
        // el mando que resulta
        let mut pad = crate::net::PadState { slot: 0, connected: true, ..Default::default() };
        let mut pulsados = vec![false; CONTROLES.len()];
        let mut sticks: [Option<egui::Vec2>; 2] = [None; 2];
        let mut cruceta = 0u16;
        for t in self.toques.values() {
            let c = &CONTROLES[t.ctl];
            let Some(r) = rects[t.ctl] else { continue };
            pulsados[t.ctl] = true;
            match c.id {
                "L2" => pad.lt = 255,
                "R2" => pad.rt = 255,
                "L1" => pad.buttons |= 0x0100,
                "R1" => pad.buttons |= 0x0200,
                "A" => pad.buttons |= 0x1000,
                "B" => pad.buttons |= 0x2000,
                "X" => pad.buttons |= 0x4000,
                "Y" => pad.buttons |= 0x8000,
                "START" => pad.buttons |= 0x0010,
                "SELECT" => pad.buttons |= 0x0020,
                "L3" | "R3" => {
                    let max = 100.0 * lz.s * self.adj(t.ctl).2;
                    let d = t.pos - t.inicio;
                    let d = if d.length() > max { d * (max / d.length()) } else { d };
                    sticks[if c.id == "L3" { 0 } else { 1 }] = Some(d / max);
                }
                "CRUCETA" => {
                    let d = t.pos - r.center();
                    let dead = r.width() / 6.0;
                    if d.y < -dead {
                        cruceta |= 0x0001;
                    }
                    if d.y > dead {
                        cruceta |= 0x0002;
                    }
                    if d.x < -dead {
                        cruceta |= 0x0004;
                    }
                    if d.x > dead {
                        cruceta |= 0x0008;
                    }
                }
                _ => {}
            }
        }
        pad.buttons |= cruceta;
        for (k, bit) in [(0usize, 0x0040u16), (1, 0x0080)] {
            if let Some(t) = self.pulsos[k] {
                if t.elapsed() < Duration::from_millis(120) {
                    pad.buttons |= bit;
                    ctx.request_repaint();
                } else {
                    self.pulsos[k] = None;
                }
            }
        }
        let ax = |v: f32| (v * 32767.0).clamp(-32768.0, 32767.0) as i16;
        if let Some(v) = sticks[0] {
            pad.lx = ax(v.x);
            pad.ly = ax(-v.y);
        }
        if let Some(v) = sticks[1] {
            pad.rx = ax(v.x);
            pad.ry = ax(-v.y);
        }
        out.pad = Some(pad);
        // pintar
        let op = self.cfg.opacidad;
        for i in 0..CONTROLES.len() {
            if let Some(r) = rects[i] {
                let knob = if CONTROLES[i].tipo == Tipo::Stick { sticks[if CONTROLES[i].id == "L3" { 0 } else { 1 }] } else { None };
                pintar(&p, &CONTROLES[i], r, lz.s * self.adj(i).2, if CONTROLES[i].tipo == Tipo::Pestana { op + 0.2 } else { op }, pulsados[i], knob, if CONTROLES[i].tipo == Tipo::Cruceta { cruceta } else { 0 });
            }
        }
        if !self.toques.is_empty() {
            ctx.request_repaint();
        }
        out
    }

    fn frame_editor(&mut self, p: &Painter, lz: &Lz, toques: &[(i32, Pos2)]) -> Salida {
        let screen = Rect::from_min_size(lz.origin, vec2(lz.w, 1080.0 * lz.s));
        // el juego al 45 % (o, desde Ajustes, un fondo gris neutro) y una cuadrícula cada 60 px
        if self.editor.as_ref().is_some_and(|e| e.neutro) {
            p.rect_filled(p.clip_rect(), 0.0, Color32::from_gray(0x4A));
        } else {
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(140));
        }
        let gs = Stroke::new(1.0, alpha(G3, 0.8));
        let mut x = 0.0;
        while x < lz.w {
            p.line_segment([pos2(lz.origin.x + x, screen.top()), pos2(lz.origin.x + x, screen.bottom())], gs);
            x += 60.0 * lz.s;
        }
        let mut y = 0.0;
        while y < screen.height() {
            p.line_segment([pos2(screen.left(), lz.origin.y + y), pos2(screen.right(), lz.origin.y + y)], gs);
            y += 60.0 * lz.s;
        }
        let sel = self.editor.as_ref().unwrap().sel;
        let rects: Vec<Option<Rect>> = (0..CONTROLES.len()).map(|i| visible(&self.cfg.disp, CONTROLES[i].id).then(|| lz.rect(&CONTROLES[i], self.adj(i)))).collect();
        // panel
        let panel = Rect::from_min_size(lz.p(900.0, 110.0), vec2(540.0, 690.0) * lz.s);
        let pr = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(panel.min + vec2(x, y) * lz.s, vec2(w, h) * lz.s);
        let sl_op = pr(40.0, 228.0, 460.0, 40.0);
        let sl_tam = pr(40.0, 318.0, 460.0, 40.0);
        let chips: Vec<Rect> = (0..4).map(|i| pr(40.0 + (i % 2) as f32 * 236.0, 410.0 + (i / 2) as f32 * 84.0, 224.0, 70.0)).collect();
        let b_rest = pr(40.0, 574.0, 224.0, 96.0);
        let b_guardar = pr(276.0, 574.0, 224.0, 96.0);
        let mut salir: Option<bool> = None;
        // gestos (un dedo)
        let primero = toques.first().copied();
        let ed_gesto = self.editor.as_ref().unwrap().gesto;
        match (primero, ed_gesto) {
            (Some((id, pos)), None) => {
                let mut g = Gesto::Nada;
                if panel.contains(pos) {
                    if sl_op.expand(20.0 * lz.s).contains(pos) {
                        g = Gesto::Deslizador { cual: 0 };
                    } else if sl_tam.expand(20.0 * lz.s).contains(pos) {
                        g = Gesto::Deslizador { cual: 1 };
                    } else if let Some(i) = chips.iter().position(|c| c.contains(pos)) {
                        self.cfg.disp = DISPOSICIONES[i].0.to_string();
                    } else if b_rest.contains(pos) {
                        let d = self.cfg.disp.clone();
                        self.cfg.ajustes.remove(&d);
                        self.cfg.opacidad = 0.55;
                    } else if b_guardar.contains(pos) {
                        salir = Some(true);
                    }
                } else if let Some(r) = rects[sel] {
                    let h = Rect::from_min_size(r.right_bottom() - vec2(16.0, 16.0) * lz.s, vec2(32.0, 32.0) * lz.s);
                    if h.expand(16.0 * lz.s).contains(pos) {
                        g = Gesto::Tamano { ctl: sel, centro: r.center(), d0: (h.center() - r.center()).length().max(1.0), orig: self.adj(sel).2 };
                    }
                }
                if g == Gesto::Nada && !panel.contains(pos) {
                    if let Some(i) = (0..CONTROLES.len()).filter(|&i| rects[i].is_some_and(|r| r.expand(10.0 * lz.s).contains(pos))).next() {
                        self.editor.as_mut().unwrap().sel = i;
                        let a = self.adj(i);
                        g = Gesto::Mover { ctl: i, desde: pos, orig: (a.0, a.1) };
                    }
                }
                self.editor.as_mut().unwrap().gesto = Some((id, g));
            }
            (Some((id, pos)), Some((gid, g))) if id == gid => match g {
                Gesto::Mover { ctl, desde, orig } => {
                    let d = (pos - desde) / lz.s;
                    let snap = |v: f32| (v / 20.0).round() * 20.0;
                    let k = self.adj(ctl).2;
                    self.set_adj(ctl, (snap(orig.0 + d.x), snap(orig.1 + d.y), k));
                }
                Gesto::Tamano { ctl, centro, d0, orig } => {
                    let k = (orig * (pos - centro).length() / d0).clamp(0.6, 1.6);
                    let a = self.adj(ctl);
                    self.set_adj(ctl, (a.0, a.1, k));
                }
                Gesto::Deslizador { cual } => {
                    let r = if cual == 0 { sl_op } else { sl_tam };
                    let f = ((pos.x - r.left()) / r.width()).clamp(0.0, 1.0);
                    if cual == 0 {
                        self.cfg.opacidad = 0.2 + f * 0.8;
                    } else {
                        let a = self.adj(sel);
                        self.set_adj(sel, (a.0, a.1, 0.6 + f));
                    }
                }
                Gesto::Nada => {}
            },
            (None, Some(_)) => self.editor.as_mut().unwrap().gesto = None,
            _ => {}
        }
        // controles (opacidad 1) con su marco rayado; el elegido con marco y asa
        let rects: Vec<Option<Rect>> = (0..CONTROLES.len()).map(|i| visible(&self.cfg.disp, CONTROLES[i].id).then(|| lz.rect(&CONTROLES[i], self.adj(i)))).collect();
        for i in 0..CONTROLES.len() {
            let Some(r) = rects[i] else { continue };
            pintar(p, &CONTROLES[i], r, lz.s * self.adj(i).2, 1.0, false, None, 0);
            let m = r.expand(14.0 * lz.s);
            if i == sel {
                p.rect_stroke(m, 0.0, Stroke::new(4.0 * lz.s, B), egui::StrokeKind::Middle);
                let h = Rect::from_min_size(r.right_bottom() - vec2(16.0, 16.0) * lz.s, vec2(32.0, 32.0) * lz.s);
                p.rect_filled(h, 0.0, B);
            } else {
                marco_rayado(p, m, Stroke::new(2.0 * lz.s, G5));
            }
        }
        // panel
        // (girado −1°: el marco, la sombra y el fondo; el contenido va recto para que se lea igual)
        let girar = |r: Rect| -> Vec<Pos2> {
            let (sn, cs) = (-1.0f32).to_radians().sin_cos();
            let c = panel.center();
            [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].iter().map(|q| { let d = *q - c; c + vec2(d.x * cs - d.y * sn, d.x * sn + d.y * cs) }).collect()
        };
        p.add(Shape::convex_polygon(girar(panel.translate(vec2(14.0, 14.0) * lz.s)), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(girar(panel), N, Stroke::NONE));
        p.add(Shape::closed_line(girar(panel.shrink(2.5 * lz.s)), Stroke::new(5.0 * lz.s, B)));
        let s = lz.s;
        let t = |pos: Pos2, a: Align2, txt: &str, fam: egui::FontFamily, px: f32, c: Color32| {
            p.text(pos, a, txt, FontId::new(px * s, fam), c);
        };
        t(panel.min + vec2(40.0, 30.0) * s, Align2::LEFT_TOP, "EDITAR MANDO", p5::bc(), 64.0, B);
        t(panel.min + vec2(40.0, 112.0) * s, Align2::LEFT_TOP, &format!("TOCADO: {}", if CONTROLES[sel].id == "SESION" { if p5::en() { "ROOM" } else { "SALA" } } else { CONTROLES[sel].id }), p5::mono(), 17.0, G5);
        t(panel.min + vec2(40.0, 138.0) * s, Align2::LEFT_TOP, "ARRASTRA PARA MOVER · ESQUINA = TAMAÑO", p5::mono(), 17.0, G5);
        let deslizador = |r: Rect, f: f32, nombre: &str| {
            t(r.min - vec2(0.0, 30.0) * s, Align2::LEFT_TOP, nombre, p5::bc(), 26.0, B);
            let y = r.center().y;
            p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(4.0 * s, G3));
            let x = r.left() + r.width() * f.clamp(0.0, 1.0);
            p.line_segment([pos2(r.left(), y), pos2(x, y)], Stroke::new(4.0 * s, B));
            p.rect_filled(Rect::from_center_size(pos2(x, y), vec2(22.0, 40.0) * s), 0.0, B);
        };
        deslizador(sl_op, (self.cfg.opacidad - 0.2) / 0.8, &format!("OPACIDAD · {} %", (self.cfg.opacidad * 100.0).round()));
        deslizador(sl_tam, self.adj(sel).2 - 0.6, &format!("TAMAÑO · {} %", (self.adj(sel).2 * 100.0).round()));
        t(chips[0].min - vec2(0.0, 32.0) * s, Align2::LEFT_TOP, "DISPOSICIÓN", p5::bc(), 26.0, B);
        for (i, c) in chips.iter().enumerate() {
            let on = self.cfg.disp == DISPOSICIONES[i].0;
            if on {
                p.rect_filled(*c, 0.0, B);
            } else {
                p.rect_stroke(*c, 0.0, Stroke::new(3.0 * s, B), egui::StrokeKind::Inside);
            }
            t(c.center(), Align2::CENTER_CENTER, DISPOSICIONES[i].1, p5::bc(), 28.0, if on { N } else { B });
        }
        p.add(Shape::convex_polygon(paralelo(b_rest, -10.0), Color32::TRANSPARENT, Stroke::new(4.0 * s, B)));
        t(b_rest.center(), Align2::CENTER_CENTER, "RESTABLECER", p5::bc(), 34.0, B);
        p.add(Shape::convex_polygon(paralelo(b_guardar, -10.0), B, Stroke::NONE));
        t(b_guardar.center(), Align2::CENTER_CENTER, "GUARDAR", p5::bc(), 34.0, N);
        if let Some(true) = salir {
            self.guardar();
            self.editor = None;
        }
        Salida { captura: true, ..Default::default() }
    }
}

/// Un control: borde 5 px B, relleno #0B0B0C88, sombra 6 px #00000088; pulsado = relleno B y texto N.
#[allow(clippy::too_many_arguments)]
fn pintar(p: &Painter, c: &Control, r: Rect, s: f32, op: f32, on: bool, knob: Option<egui::Vec2>, cruceta: u16) {
    let borde = Stroke::new(5.0 * s, alpha(B, op));
    let relleno = alpha(if on { B } else { Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x88) }, op);
    let sombra = alpha(Color32::from_black_alpha(0x88), op);
    let txt = alpha(if on { N } else { B }, op);
    let sh = vec2(6.0, 6.0) * s;
    match c.tipo {
        Tipo::Gatillo { skew, px } => {
            let pts = paralelo(r, skew);
            p.add(Shape::convex_polygon(pts.iter().map(|q| *q + sh).collect(), sombra, Stroke::NONE));
            p.add(Shape::convex_polygon(pts, relleno, borde));
            p.text(r.center(), Align2::CENTER_CENTER, c.id, FontId::new(px * s, p5::bc()), txt);
        }
        Tipo::Boton => {
            let rad = r.width() / 2.0;
            p.circle_filled(r.center() + sh, rad, sombra);
            p.circle(r.center(), rad, relleno, borde);
            p.text(r.center(), Align2::CENTER_CENTER, c.id, FontId::new(56.0 * s, p5::bc()), txt);
        }
        Tipo::Stick => {
            let rad = r.width() / 2.0;
            let cen = r.center();
            p.circle_filled(cen + sh, rad, sombra);
            p.circle(cen, rad, alpha(Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x88), op), borde);
            anillo_rayado(p, cen, rad - 40.0 * s, Stroke::new(2.0 * s, alpha(G5, op)));
            let k = cen + knob.unwrap_or_default() * 100.0 * s;
            p.circle_filled(k, 65.0 * s, alpha(B, op.max(0.35) + 0.2));
            p.text(k, Align2::CENTER_CENTER, c.id, FontId::new(30.0 * s, p5::bc()), alpha(N, 1.0));
        }
        Tipo::Cruceta => {
            let u = r.width() / 3.0;
            for (i, (cx, cy, bit)) in [(1.0, 0.0, 0x0001u16), (0.0, 1.0, 0x0004), (2.0, 1.0, 0x0008), (1.0, 2.0, 0x0002)].into_iter().enumerate() {
                let cell = Rect::from_min_size(r.min + vec2(cx * u, cy * u), vec2(u, u));
                let pressed = cruceta & bit != 0;
                p.rect_filled(cell.translate(sh), 0.0, sombra);
                p.rect_filled(cell, 0.0, alpha(if pressed { B } else { Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x88) }, op));
                p.rect_stroke(cell, 0.0, borde, egui::StrokeKind::Inside);
                let c0 = cell.center();
                let t = u * 0.14;
                let tri = match i {
                    0 => vec![c0 + vec2(0.0, -t), c0 + vec2(t, t * 0.6), c0 + vec2(-t, t * 0.6)],
                    1 => vec![c0 + vec2(-t, 0.0), c0 + vec2(t * 0.6, -t), c0 + vec2(t * 0.6, t)],
                    2 => vec![c0 + vec2(t, 0.0), c0 + vec2(-t * 0.6, t), c0 + vec2(-t * 0.6, -t)],
                    _ => vec![c0 + vec2(0.0, t), c0 + vec2(-t, -t * 0.6), c0 + vec2(t, -t * 0.6)],
                };
                p.add(Shape::convex_polygon(tri, alpha(if pressed { N } else { B }, op), Stroke::NONE));
            }
        }
        Tipo::Pestana => {
            // abierta por arriba, esquinas de abajo redondeadas (18 px)
            let cr = egui::CornerRadius { nw: 0, ne: 0, sw: (18.0 * s) as u8, se: (18.0 * s) as u8 };
            p.rect_filled(r.translate(sh), cr, sombra);
            p.rect(r, cr, relleno, borde, egui::StrokeKind::Inside);
            // logo del HUD (gris, brillo 1,4) de 34 px + «SALA» BC 30, centrados (spec-android)
            let g = p.layout_no_wrap(if p5::en() { "ROOM" } else { "SALA" }.to_string(), FontId::new(30.0 * s, p5::bc()), txt);
            let (lw, gap) = (34.0 * s, 10.0 * s);
            let x0 = r.center().x - (lw + gap + g.size().x) / 2.0;
            let lr = Rect::from_min_size(pos2(x0, r.center().y - lw / 2.0), vec2(lw, lw));
            p.image(logo_gris(p.ctx()).id(), lr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), alpha(if on { N } else { Color32::WHITE }, op));
            p.galley(pos2(lr.right() + gap, r.center().y - g.size().y / 2.0), g, txt);
        }
    }
}

/// El logo del HUD en gris claro (grayscale + brillo 1,4, como el prototipo), cargado una vez.
fn logo_gris(ctx: &egui::Context) -> egui::TextureHandle {
    // (guardado en el propio contexto: si Android abre otra pantalla, la textura es otra)
    let id = egui::Id::new("movil_logo_gris");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let t = {
        let i = image::load_from_memory(include_bytes!("../../../app/assets/p5/logo.png")).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
        let mut px = i.as_raw().clone();
        for c in px.chunks_exact_mut(4) {
            let y = (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) * 1.4;
            let y = y.min(255.0) as u8;
            c[0] = y;
            c[1] = y;
            c[2] = y;
        }
        ctx.load_texture("movil_logo_gris", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &px), p5::TEX)
    };
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}
