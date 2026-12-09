//! P-30 · Compartir este PC (prototipo `compartir_b.html`, «puertas» v2).
//! Cerrado: a la izquierda ESTE PC y las últimas veces, en el centro el interruptor grande, la
//! duración y «ABRIR Y CREAR SALA», a la derecha quién podrá entrar y abajo qué verán, sonido y
//! mandos. Al abrirlo, dos puertas giran sobre sus bisagras: ESTE PC (compartido) y SALA. Al crear
//! la sala, las puertas giran hacia dentro, todo queda en negro y la sala se enciende por pantallas
//! (ver [`crt_overlay`]).

use super::*;
use eframe::egui;
use egui::{Align2, Key, vec2};

pub struct Slot {
    pub user: String,
    pub device: String,
    pub keyboard: bool,
    pub admin: bool,
}

pub struct Data {
    pub pc: String,
    pub sharing: bool,
    /// Error al compartir (y si se puede arreglar cerrando el Bridge;Gate antiguo).
    pub error: Option<(String, bool)>,
    pub room_on: bool,
    pub slots: Vec<Option<Slot>>,
    /// Alguien conectado desde otro PC (sin sala): (quién, qué hace).
    pub remote: Option<(String, String)>,
    pub game: String,
    pub game_state: String,
    /// (cuándo, duración, jugadores, juegos)
    pub history: Vec<(String, String, String, String)>,
    pub access: String,
    pub notices: usize,
    /// Quién puede entrar en las salas de este PC: amigos, con código.
    pub who: (bool, bool),
    /// Plazas de jugador.
    pub max: u8,
    /// ESTE PC: (etiqueta, valor) — gráfica, pantalla, red, encendido.
    pub pc_lines: Vec<(String, String)>,
    /// PODRÁN ENTRAR: (quién, qué pueden, estado «SÍ» / «NO» / «AL CREARLO»).
    pub levels: Vec<(String, String, String)>,
    /// Arranca con Windows y deja entrar aunque esté bloqueado.
    pub always: bool,
    /// Duración al abrirlo: 0 hasta que lo cierre, 1 una hora, 2 solo esta partida.
    pub mode: u8,
    /// Para cuánto le queda (modo 1 hora), en segundos.
    pub mode_left: Option<u64>,
    /// Banda de abajo (qué verán, sonido, mandos); `None` = esa opción no se enseña.
    pub screens: Vec<(String, String)>,
    pub screen_sel: Option<usize>,
    pub band: Vec<Band>,
}

/// Una opción de la banda de abajo.
pub struct Band {
    /// 0 = SONIDO Y VOZ, 1 = MANDOS Y CONTROL.
    pub card: u8,
    pub key: &'static str,
    pub title: String,
    pub sub: String,
    /// Interruptor (`Some(on)`) o fichas (`opts`, `cur`).
    pub on: Option<bool>,
    pub opts: Vec<String>,
    pub cur: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    ToggleShare,
    /// Abrir el PC (si hace falta) y crear la sala: lo pide la pantalla cuando las puertas ya se
    /// han cerrado hacia dentro.
    CreateRoom,
    EndRoom,
    OpenRoom,
    Library,
    Access,
    MoreSettings,
    Disconnect,
    FixOld,
    /// Quién puede entrar: (amigos, con código).
    Who(bool, bool),
    Max(u8),
    Always(bool),
    Mode(u8),
    Invite,
    Screen(Option<usize>),
    /// Opción de la banda: (clave, valor: 0/1 en interruptores, índice en fichas).
    Band(&'static str, usize),
}

pub struct Compartir {
    enter: Anim,
    hist: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    /// Interruptor: (estado, desde cuándo se mueve, desde dónde 0..1).
    toggle: Option<(bool, std::time::Instant, f32)>,
    /// Puertas: (abiertas, desde cuándo, desde qué apertura 0..1).
    doors: Option<(bool, std::time::Instant, f32)>,
    /// Las puertas solo se abren si se enciende el interruptor en esta visita (al entrar con el PC
    /// ya compartido se ve el interruptor en ON, como pidió el usuario).
    opened_here: Option<bool>,
    last_sharing: bool,
    seen_closed: bool,
    /// Crear sala: cuándo empezaron a cerrarse las puertas hacia dentro.
    closing: Option<std::time::Instant>,
    /// «ABRIR Y CREAR SALA» con el PC cerrado: primero se abre y luego se crea.
    create_after_open: Option<std::time::Instant>,
    closing_started: Option<std::time::Instant>,
    crear_hover: bool,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);

/// Cuándo empezó a encenderse la sala (lo pone Compartir al crearla; lo dibuja la sala).
pub static CRT_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
/// Cuándo empezaron a cerrarse los portones de búnker al crear la sala.
pub static GATES_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// «ease» con rebote suave al final (cubic-bezier(.2,.9,.25,1.08) del diseño, aproximado).
fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let s = 0.9;
    let u = t - 1.0;
    1.0 + (s + 1.0) * u * u * u + s * u * u
}

impl Compartir {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), hist: None, logo, toggle: None, doors: None, opened_here: None, last_sharing: false, seen_closed: false, closing: None, create_after_open: None, closing_started: None, crear_hover: false }
    }

    /// Apertura de las puertas ahora mismo (0 cerradas … 1 abiertas) y el giro hacia dentro al crear.
    fn door_state(&mut self, ctx: &egui::Context, sharing: bool) -> (f32, f32) {
        let now = std::time::Instant::now();
        let cur = |d: &Option<(bool, std::time::Instant, f32)>| -> f32 {
            match d {
                None => 0.0,
                Some((open, t0, from)) => {
                    let e = t0.elapsed().as_secs_f32();
                    if *open {
                        // (el interruptor se mueve primero: las puertas esperan 380 ms y tardan 800)
                        let k = ((e - 0.38) / 0.8).clamp(0.0, 1.0);
                        from + (1.0 - from) * ease_back(k)
                    } else {
                        let k = (e / 0.6).clamp(0.0, 1.0);
                        from * (1.0 - ease(k))
                    }
                }
            }
        };
        if self.doors.is_none() {
            // (al entrar en la pantalla con el PC ya abierto, las puertas ya están abiertas)
            self.doors = Some((sharing, now - std::time::Duration::from_secs(5), sharing as u8 as f32));
        }
        if self.doors.map(|d| d.0) != Some(sharing) {
            let from = cur(&self.doors).clamp(0.0, 1.0);
            self.doors = Some((sharing, now, from));
            if sharing {
                let c = ctx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(380));
                    sfx::play("barrido");
                    c.request_repaint();
                });
            } else {
                sfx::play("barrido_vuelta");
            }
        }
        let k = if reduce_motion() { sharing as u8 as f32 } else { cur(&self.doors) };
        let inward = 0.0;
        let moving = self.doors.is_some_and(|d| d.1.elapsed().as_secs_f32() < 1.3) || self.closing.is_some();
        if moving {
            ctx.request_repaint();
        }
        (k, inward)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        // (con el PC ya compartido al entrar → interruptor en ON, sin puertas; si se enciende aquí → puertas)
        if !d.sharing {
            self.opened_here = Some(false);
            self.seen_closed = true;
        } else if !self.last_sharing && self.seen_closed {
            self.opened_here = Some(true);
        }
        self.last_sharing = d.sharing;
        // (el usuario prefiere el interruptor siempre: las puertas ya no se abren)
        let doors_open = false;
        let _ = self.opened_here;
        let (open, inward) = self.door_state(&ctx, doors_open);
        let dialog = self.hist.is_some() || self.closing.is_some();
        let mut create = false;
        if input && !dialog {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::Space) {
                act = Some(Action::ToggleShare);
            }
            if k(Key::Enter) {
                create = true;
            }
            if k(Key::A) {
                act = Some(Action::Access);
            }
            if k(Key::I) {
                act = Some(Action::Invite);
            }
            if k(Key::S) {
                act = Some(Action::MoreSettings);
            }
            if k(Key::H) {
                self.hist = Some(Anim::new(0.25));
                sfx::play("abrir");
            }
            if k(Key::Escape) || k(Key::Backspace) {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        let status = if d.sharing {
            tx(&format!("COMPARTIR :: {} compartido · sin sala", d.pc), &format!("SHARE :: {} shared · no room", d.pc))
        } else {
            tx(&format!("COMPARTIR :: {} sin compartir", d.pc), &format!("SHARE :: {} not shared", d.pc))
        };

        // ================= pantalla 1: PC cerrado (debajo de las puertas)
        if open < 0.999 || inward > 0.0 {
            self.closed_screen(ui, &app, &l, d, t, &mut act, &mut create);
        }
        // ================= puertas
        if open > 0.001 {
            self.doors_ui(ui, &app, &l, d, open, inward, &mut act, &mut create);
        }
        // (la barra de arriba, encima de las puertas, como en el diseño)
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        if back_button(ui, &app, &l, 108.0, 990.0, &tx("[<] VOLVER", "[<] BACK")) && !dialog {
            act = Some(Action::Back);
        }

        // ================= crear sala: abrir (si hace falta) → puertas hacia dentro → negro
        if create && self.closing.is_none() {
            if d.sharing {
                self.closing = Some(std::time::Instant::now());
                sfx::play("barrido_vuelta");
            } else if self.create_after_open.is_none() {
                act = Some(Action::ToggleShare);
                self.create_after_open = Some(std::time::Instant::now());
            }
        }
        if let Some(t0) = self.create_after_open {
            if d.sharing && t0.elapsed().as_secs_f32() > 0.5 && self.closing.is_none() {
                self.create_after_open = None;
                self.closing = Some(std::time::Instant::now());
                sfx::play("barrido_vuelta");
            } else if t0.elapsed().as_secs_f32() > 4.0 {
                self.create_after_open = None; // (no se pudo abrir)
            }
            ctx.request_repaint();
        }
        if let Some(t0) = self.closing {
            // portones de búnker (los dibuja [`gates_overlay`]); a los 380 ms, golpe y la sala se
            // abre detrás (en negro hasta que se encienden las pantallas)
            if self.closing_started != Some(t0) {
                self.closing_started = Some(t0);
                *GATES_AT.lock().unwrap() = if reduce_motion() { None } else { Some(t0) };
            }
            gates_overlay(&ctx, &l);
            if t0.elapsed().as_secs_f32() > 0.4 || reduce_motion() {
                self.closing = None;
                *CRT_AT.lock().unwrap() = if reduce_motion() { None } else { Some(t0 + std::time::Duration::from_millis(1150)) };
                return Some(Action::CreateRoom);
            }
            ctx.request_repaint();
        }

        // ---- historial
        if let Some(a) = self.hist {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(460.0, 220.0, 1000.0, 640.0);
            let mut close = false;
            egui::Area::new(egui::Id::new("comp_hist_capa")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("HISTORIAL DE PARTIDAS", "GAME HISTORY"), bc(), 40.0, 0.0, N);
                if d.history.is_empty() {
                    text(&fg, &l, o.x + 40.0, o.y + 120.0, Align2::LEFT_CENTER, &tx("Aún no se ha jugado aquí desde otro PC.", "Nobody has played here from another PC yet."), inter(), 20.0, 0.0, G3);
                }
                for (k, (when, dur, who, games)) in d.history.iter().take(14).enumerate() {
                    let y = o.y + 110.0 + k as f32 * 34.0;
                    text(&fg, &l, o.x + 40.0, y, Align2::LEFT_CENTER, &when.to_uppercase(), mono(), 14.0, 1.0, G3);
                    text(&fg, &l, o.x + 220.0, y, Align2::LEFT_CENTER, dur, mono(), 14.0, 1.0, N);
                    let clip = fg.with_clip_rect(l.r(o.x + 330.0, y - 15.0, 620.0, 30.0));
                    text(&clip, &l, o.x + 330.0, y, Align2::LEFT_CENTER, &format!("{who}  {games}"), inter(), 17.0, 0.0, N);
                    fg.line_segment([l.p(o.x + 40.0, y + 17.0), l.p(o.x + 960.0, y + 17.0)], l.stroke(1.0, Color32::from_gray(200)));
                }
                let (rc, _) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 580.0, &tx("CERRAR [ESC]", "CLOSE [ESC]"), true, 22.0, "comp_hist_x");
                if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::H))) {
                    close = true;
                }
            });
            if close {
                self.hist = None;
                sfx::play("barrido_vuelta");
            }
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        act
    }

    /// Pantalla con el PC cerrado (v3): ESTE PC a la izquierda y el interruptor grande a la derecha.
    fn closed_screen(&mut self, ui: &egui::Ui, app: &Painter, l: &Lienzo, d: &Data, t: f32, act: &mut Option<Action>, create: &mut bool) {
        let ctx = ui.ctx().clone();
        super::perfil::stripes_poly(app, l, &[l.p(60.0, 50.0), l.p(1860.0, 50.0), l.p(1860.0, 1030.0), l.p(60.0, 1030.0)], Color32::from_white_alpha(4), 36.0);
        // («CERRADO»/«ABIERTO» gigante abajo a la derecha: quitado, lo pidió el usuario)
        if false {
            let g = galley(app, l, &if d.sharing { tx("ABIERTO", "OPEN") } else { tx("CERRADO", "CLOSED") }, bc(), 93.0, -2.0, B);
            let k = 3.0;
            let sz = g.size() * k / l.scale;
            let c = l.p(1890.0 - sz.x / 2.0, 1080.0 - sz.y * 0.32);
            let o = l.s(3.0);
            for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                text_rot_scaled(app, c + vec2(dx * o, dy * o), g.clone(), 0.0, Color32::from_white_alpha(13), k);
            }
            text_rot_scaled(app, c, g, 0.0, N, k);
        }
        let off = -60.0 * (1.0 - t);
        text(app, l, 108.0 + off, 172.0, Align2::LEFT_CENTER, &tx("COMPARTIR", "SHARE"), bc(), 84.0, 0.0, B);
        let sub = if let Some((e, _)) = &d.error { tx(&format!("No se puede compartir: {e}"), &format!("Can't share: {e}")) } else { if d.sharing { tx("Tu PC está abierto: tus PCs y tus amigos con permiso pueden entrar.", "Your PC is open: your PCs and friends with permission can come in.") } else { tx("Tu PC está cerrado: nadie puede verlo ni usarlo.", "Your PC is closed: nobody can see or use it.") } };
        text(app, l, 110.0 + off, 232.0, Align2::LEFT_CENTER, &sub, inter(), 18.0, 0.0, if d.error.is_some() { B } else { G5 });
        if let Some((_, true)) = &d.error {
            let (r, _) = button(ui, app, l, 760.0, 216.0, &tx("CERRAR EL ANTIGUO", "CLOSE THE OLD ONE"), true, 20.0, "comp_fix");
            if r.clicked() {
                *act = Some(Action::FixOld);
            }
        }
        let head = |x: f32, y: f32, w: f32, a: &str, b: &str| -> Rect {
            text(app, l, x, y, Align2::LEFT_CENTER, a, mono(), 14.0, 5.0, G4);
            let r = text(app, l, x + w, y, Align2::RIGHT_CENTER, b, mono(), 14.0, 5.0, G4);
            app.line_segment([l.p(x, y + 16.0), l.p(x + w, y + 16.0)], l.stroke(2.0, G3));
            r
        };
        // ---- izquierda: ESTE PC
        let (lx, lw) = (108.0 + off, 620.0);
        let rs = head(lx, 278.0, lw, &tx("ESTE PC", "THIS PC"), &tx("AJUSTES [S]", "SETTINGS [S]"));
        if ui.interact(rs, ui.id().with("comp_aj"), egui::Sense::click()).clicked() {
            *act = Some(Action::MoreSettings);
        }
        let nclip = app.with_clip_rect(l.r(lx, 296.0, lw, 72.0).intersect(app.clip_rect()));
        text(&nclip, l, lx, 334.0, Align2::LEFT_CENTER, &d.pc.to_uppercase(), bc(), 64.0, 0.0, B);
        for (i, (k, v)) in d.pc_lines.iter().enumerate() {
            let y = 392.0 + i as f32 * 31.0;
            text(app, l, lx, y, Align2::LEFT_CENTER, k, mono(), 17.0, 1.0, G4);
            let c = app.with_clip_rect(l.r(lx + 170.0, y - 14.0, lw - 170.0, 28.0).intersect(app.clip_rect()));
            text(&c, l, lx + 170.0, y, Align2::LEFT_CENTER, v, mono(), 17.0, 1.0, B);
        }
        let ly = 392.0 + d.pc_lines.len() as f32 * 31.0 + 18.0;
        let rh = head(lx, ly, lw, &tx("LAS ÚLTIMAS VECES", "THE LAST TIMES"), &tx("HISTORIAL [H]", "HISTORY [H]"));
        if ui.interact(rh, ui.id().with("comp_hist"), egui::Sense::click()).clicked() {
            self.hist = Some(Anim::new(0.25));
            sfx::play("abrir");
        }
        if d.history.is_empty() {
            text(app, l, lx, ly + 46.0, Align2::LEFT_CENTER, &tx("Nadie ha jugado aquí todavía.", "Nobody has played here yet."), inter(), 16.0, 0.0, G5);
        }
        let rows = d.history.len().min(4);
        for (i, (when, dur, who, games)) in d.history.iter().take(4).enumerate() {
            let y = ly + 46.0 + i as f32 * 48.0;
            let first = who.split(',').next().unwrap_or("").trim().to_string();
            app.circle_filled(l.p(lx + 14.0, y), l.s(14.0), B);
            text(app, l, lx + 14.0, y + 1.0, Align2::CENTER_CENTER, &first.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default(), bc(), 16.0, 0.0, N);
            let game = games.split(',').next().unwrap_or("").trim().to_string();
            let line = if game.is_empty() { tx(&format!("{} entró", first.to_uppercase()), &format!("{} joined", first.to_uppercase())) } else { tx(&format!("{} jugó a {game}", first.to_uppercase()), &format!("{} played {game}", first.to_uppercase())) };
            let c = app.with_clip_rect(l.r(lx + 40.0, y - 14.0, lw - 200.0, 28.0).intersect(app.clip_rect()));
            text(&c, l, lx + 40.0, y, Align2::LEFT_CENTER, &line, inter(), 16.0, 0.0, G5);
            text(app, l, lx + lw, y, Align2::RIGHT_CENTER, &format!("{} · {}", when.to_uppercase(), dur.to_uppercase()), mono(), 12.0, 2.0, G4);
            app.line_segment([l.p(lx, y + 24.0), l.p(lx + lw, y + 24.0)], l.stroke(1.0, G3));
        }
        let by = ly + 46.0 + rows.max(1) as f32 * 48.0 + 14.0;
        let (ra, wa) = button(ui, app, l, lx, by, &tx("ACCESOS A ESTE PC [A]", "ACCESS TO THIS PC [A]"), false, 22.0, "comp_acc");
        let (rh2, _) = button(ui, app, l, lx + wa + 14.0, by, &tx("HISTORIAL [H]", "HISTORY [H]"), false, 22.0, "comp_hist2");
        if ra.clicked() {
            *act = Some(Action::Access);
        }
        if rh2.clicked() {
            self.hist = Some(Anim::new(0.25));
            sfx::play("abrir");
        }
        // ---- plazas de jugador: selector 1-8 en bloques grandes (zz8 `.sel8`), encendidos hasta el elegido
        let hy = by + 70.0;
        head(lx, hy, lw, &tx("JUGADORES A LA VEZ", "PLAYERS AT ONCE"), &tx("MÁXIMO EN ESTE PC", "MAX ON THIS PC"));
        let n = d.max.clamp(1, 8) as usize;
        for i in 0..8usize {
            let r = l.r(lx + 6.0 + i as f32 * 76.0, hy + 34.0, 66.0, 74.0);
            let resp = ui.interact(r, ui.id().with(("comp_max", i)), egui::Sense::click());
            hover_own(&resp);
            let lift = if resp.hovered() { l.s(-4.0) } else { 0.0 };
            let q = skew_quad(r.translate(egui::vec2(0.0, lift)), -12.0);
            let on = i < n;
            if on {
                geom::fill(app, &q, B);
            } else {
                geom::line(app, &q, true, l.stroke(3.0, if resp.hovered() { G5 } else { G3 }));
            }
            let g = galley(app, l, &(i + 1).to_string(), bc(), 46.0, 0.0, if on { N } else { G4 });
            app.galley(r.center() + egui::vec2(0.0, lift) - g.size() / 2.0, g, N);
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && i + 1 != n {
                sfx::play("mover");
                *act = Some(Action::Max(i as u8 + 1));
            }
        }

        // ---- derecha: interruptor grande, duración, ABRIR Y CREAR SALA, nota y autoarranque
        let cx = 1308.0;
        let sy = 290.0 - 30.0 * (1.0 - t);
        let sr = l.r(cx - 340.0, sy, 680.0, 240.0);
        let sq = skew_quad(sr, -10.0).to_vec();
        app.add(Shape::convex_polygon(sq.iter().map(|v| *v + l.v(16.0, 16.0)).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(sq.clone(), D1, l.stroke(5.0, B)));
        let rt = ui.interact(sr, ui.id().with("comp_toggle"), egui::Sense::click());
        hover_own(&rt);
        if self.toggle.map(|t| t.0) != Some(d.sharing) {
            let from = self.toggle.map(|t| t.0 as u8 as f32).unwrap_or(d.sharing as u8 as f32);
            self.toggle = Some((d.sharing, std::time::Instant::now(), from));
        }
        let (_, t0, from) = self.toggle.unwrap();
        let kt = if reduce_motion() { 1.0 } else { ease((t0.elapsed().as_secs_f32() / 0.4).min(1.0)) };
        if kt < 1.0 {
            ctx.request_repaint();
        }
        let pos = from + (d.sharing as u8 as f32 - from) * kt;
        text(app, l, cx - 340.0 + 60.0 + 70.0, sy + 120.0, Align2::CENTER_CENTER, "OFF", bc(), 90.0, 0.0, G3);
        text(app, l, cx + 340.0 - 60.0 - 60.0, sy + 120.0, Align2::CENTER_CENTER, "ON", bc(), 90.0, 0.0, G3);
        let kr = l.r(cx - 340.0 + 14.0 + 338.0 * pos, sy + 14.0, 310.0, 212.0);
        let kq = skew_quad(kr, -10.0).to_vec();
        if rt.hovered() {
            app.add(Shape::convex_polygon(grow(kq.clone(), true), Color32::from_white_alpha(34), Stroke::NONE));
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        app.add(Shape::convex_polygon(kq, B, Stroke::NONE));
        text(app, l, l.inv(kr.center()).x, sy + 120.0, Align2::CENTER_CENTER, if pos > 0.5 { "ON" } else { "OFF" }, bc(), 110.0, 0.0, N);
        if rt.clicked() && self.closing.is_none() {
            *act = Some(Action::ToggleShare);
        }
        text(app, l, cx, sy + 290.0, Align2::CENTER_CENTER, &if d.sharing { tx("ESPACIO · CERRAR TU PC", "SPACE · CLOSE YOUR PC") } else { tx("ESPACIO · ABRIR TU PC", "SPACE · OPEN YOUR PC") }, mono(), 15.0, 4.0, G5);
        // ABIERTO + duración
        let modes = [tx("HASTA QUE LO CIERRE", "UNTIL I CLOSE IT"), tx("1 HORA", "1 HOUR"), tx("SOLO ESTA PARTIDA", "THIS GAME ONLY")];
        let ws: Vec<f32> = modes.iter().map(|m| galley(app, l, m, bc(), 19.0, 0.0, N).size().x / l.scale + 28.0).collect();
        let lab_w = galley(app, l, &tx("ABIERTO", "OPEN"), mono(), 15.0, 4.0, G4).size().x / l.scale;
        let total = lab_w + 16.0 + ws.iter().sum::<f32>() + 10.0 * 2.0;
        let my = sy + 336.0;
        text(app, l, cx - total / 2.0, my, Align2::LEFT_CENTER, &tx("ABIERTO", "OPEN"), mono(), 15.0, 4.0, G4);
        let mut mx = cx - total / 2.0 + lab_w + 16.0;
        for (i, m) in modes.iter().enumerate() {
            let on = d.mode == i as u8;
            let r = l.r(mx, my - 16.0, ws[i], 32.0);
            let q = skew_quad(r, -12.0).to_vec();
            let resp = ui.interact(r, ui.id().with(("comp_modo", i)), egui::Sense::click());
            hover_own(&resp);
            if on {
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q, l.stroke(2.0, if resp.hovered() { B } else { G3 })));
            }
            text(app, l, mx + ws[i] / 2.0, my, Align2::CENTER_CENTER, m, bc(), 19.0, 0.0, if on { N } else { G5 });
            if resp.clicked() && !on {
                *act = Some(Action::Mode(i as u8));
                sfx::play("mover");
            }
            mx += ws[i] + 10.0;
        }
        if let Some(s) = d.mode_left {
            text(app, l, cx, my + 32.0, Align2::CENTER_CENTER, &tx(&format!("SE CIERRA SOLO EN {}:{:02}", s / 60, s % 60), &format!("CLOSES BY ITSELF IN {}:{:02}", s / 60, s % 60)), mono(), 12.0, 3.0, G4);
        }
        let lab = if d.sharing { tx("CREAR SALA [ENTER]", "CREATE ROOM [ENTER]") } else { tx("ABRIR Y CREAR SALA [ENTER]", "OPEN AND CREATE ROOM [ENTER]") };
        let bw = galley(app, l, &lab, bc(), 38.0, 0.0, N).size().x / l.scale + 72.0;
        let (rb, _) = button(ui, app, l, cx - bw / 2.0, my + 54.0, &lab, true, 38.0, "comp_ya");
        if rb.clicked() {
            *create = true;
        }
        text(app, l, cx, my + 150.0, Align2::CENTER_CENTER, &tx("Quién entra, el sonido, la voz y los mandos se eligen al crear la sala.", "Who comes in, sound, voice and controllers are chosen when you create the room."), inter(), 15.0, 0.0, G4);
        // abrirlo solo al encender el PC
        let ay = my + 186.0;
        let aw = 420.0;
        let ax = cx - aw / 2.0;
        let ar = l.r(ax, ay, aw, 40.0);
        let aresp = ui.interact(ar, ui.id().with("comp_auto"), egui::Sense::click());
        hover_own(&aresp);
        let swr = l.r(ax, ay + 6.0, 60.0, 28.0);
        app.add(Shape::closed_line(skew_quad(swr, -10.0).to_vec(), l.stroke(3.0, if d.always || aresp.hovered() { B } else { G5 })));
        app.rect_filled(l.r(ax + if d.always { 32.0 } else { 6.0 }, ay + 12.0, 22.0, 16.0), 0.0, if d.always { B } else { G5 });
        text(app, l, ax + 76.0, ay + 12.0, Align2::LEFT_CENTER, &tx("Abrirlo solo al encender el PC", "Open it by itself when the PC starts"), bc(), 19.0, 0.0, B);
        text(app, l, ax + 76.0, ay + 33.0, Align2::LEFT_CENTER, &tx("ÚTIL SI LO USAS SIEMPRE DESDE FUERA", "HANDY IF YOU ALWAYS USE IT REMOTELY"), mono(), 11.0, 2.0, G4);
        if aresp.clicked() {
            *act = Some(Action::Always(!d.always));
            sfx::play("interruptor");
        }
    }

    /// Las dos puertas: giran sobre su bisagra (borde exterior) con perspectiva.
    #[allow(clippy::too_many_arguments)]
    fn doors_ui(&mut self, ui: &egui::Ui, app: &Painter, l: &Lienzo, d: &Data, open: f32, inward: f32, act: &mut Option<Action>, create: &mut bool) {
        let ctx = ui.ctx().clone();
        let (top, bot, x0, x1) = (50.0, 1030.0, 60.0, 1860.0);
        let cxm = (x0 + x1) / 2.0;
        let (cy, persp) = ((top + bot) / 2.0, 1800.0);
        let w = (x1 - x0) / 2.0;
        // ángulo: al abrir, de ±92° a 0; al crear, de 0 a ∓88° (hacia dentro)
        let theta = if inward > 0.0 { 88.0 * inward } else { -92.0 * (1.0 - open) };
        let th = theta.to_radians();
        if th.cos() <= 0.01 {
            return;
        }
        let shade = if inward > 0.0 { inward } else { 0.8 * (1.0 - open) };
        let content_a = (1.0 - theta.abs() / 18.0).clamp(0.0, 1.0);
        if content_a < 1.0 {
            ctx.request_repaint();
        }
        // punto de la puerta (u 0 = bisagra … 1 = borde libre, v 0 arriba … 1 abajo)
        let proj = |left: bool, u: f32, v: f32| -> Pos2 {
            let (hx, dir) = if left { (x0, 1.0) } else { (x1, -1.0) };
            let x = hx + dir * w * u * th.cos();
            let z = -w * u * th.sin();
            let s = persp / (persp - z);
            let y = top + (bot - top) * v;
            l.p(cxm + (x - cxm) * s, cy + (y - cy) * s)
        };
        for left in [true, false] {
            let q = vec![proj(left, 0.0, 0.0), proj(left, 1.0, 0.0), proj(left, 1.0, 1.0), proj(left, 0.0, 1.0)];
            geom::fill(app, &q, if left { N } else { D1 });
            // rayas tenues
            super::perfil::stripes_poly(app, l, &q, Color32::from_white_alpha(5), 36.0);
            // borde a cuadros en el canto
            let ub = 1.0 - 24.0 / w;
            let n = ((bot - top) / 30.0) as usize;
            for k in 0..n {
                if k % 2 == 0 {
                    let (v0, v1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
                    geom::fill(app, &[proj(left, ub, v0), proj(left, 1.0, v0), proj(left, 1.0, v1), proj(left, ub, v1)], B);
                }
            }
            geom::line(app, &[proj(left, 1.0, 0.0), proj(left, 1.0, 1.0)], false, l.stroke(3.0, B));
            if shade > 0.001 {
                geom::fill(app, &q, Color32::from_black_alpha((255.0 * shade) as u8));
            }
        }
        if content_a <= 0.01 {
            return;
        }
        let f = |c: Color32| c.gamma_multiply(content_a);
        // ---- puerta 1: ESTE PC
        let px = 130.0;
        text(app, l, px, 170.0, Align2::LEFT_CENTER, &tx("PUERTA 1 · ESTE PC", "DOOR 1 · THIS PC"), mono(), 14.0, 5.0, f(G4));
        let nclip = app.with_clip_rect(l.r(px, 185.0, w - 120.0, 100.0).intersect(app.clip_rect()));
        text(&nclip, l, px, 235.0, Align2::LEFT_CENTER, &d.pc.to_uppercase(), bc(), 92.0, 0.0, f(B));
        let people: Vec<(String, String)> = if let Some((who, what)) = &d.remote { vec![(who.clone(), what.to_uppercase())] } else { Vec::new() };
        let desc = if people.is_empty() { tx("Compartido. Tus PCs y tus amigos con permiso pueden entrar. Ahora no hay nadie.", "Shared. Your PCs and friends with permission can come in. Nobody's here right now.") } else { tx(&format!("Compartido. Tus PCs y tus amigos con permiso pueden entrar. Ahora hay {} persona{}.", people.len(), if people.len() == 1 { "" } else { "s" }), &format!("Shared. Your PCs and friends with permission can come in. {} here now.", people.len())) };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(560.0);
        job.append(&desc, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 17.0), color: f(G5), line_height: Some(l.s(26.0)), ..Default::default() });
        app.galley(l.p(px, 294.0), app.layout_job(job), f(G5));
        let mut y = 372.0;
        for (who, what) in &people {
            let r = l.r(px, y, 600.0, 50.0);
            app.rect_filled(r, 0.0, f(D1));
            app.circle_filled(l.p(px + 30.0, y + 25.0), l.s(16.0), f(B));
            text(app, l, px + 30.0, y + 26.0, Align2::CENTER_CENTER, &who.chars().next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default(), bc(), 19.0, 0.0, f(N));
            text(app, l, px + 58.0, y + 26.0, Align2::LEFT_CENTER, &who.to_uppercase(), bc(), 22.0, 0.0, f(B));
            text(app, l, px + 585.0, y + 25.0, Align2::RIGHT_CENTER, what, mono(), 11.0, 3.0, f(G4));
            y += 58.0;
        }
        if d.remote.is_some() {
            let (r, _) = button(ui, app, l, px + 620.0, 362.0, &tx("DESCONECTAR", "DISCONNECT"), false, 20.0, "comp_desc");
            if r.clicked() {
                *act = Some(Action::Disconnect);
            }
        }
        let by = if people.is_empty() { y } else { y + 16.0 };
        let (ra, wa) = button(ui, app, l, px, by, &tx("ACCESOS [A]", "ACCESS [A]"), false, 22.0, "comp_d_acc");
        let (rh, _) = button(ui, app, l, px + wa + 14.0, by, &tx("HISTORIAL [H]", "HISTORY [H]"), false, 22.0, "comp_d_hist");
        if ra.clicked() {
            *act = Some(Action::Access);
        }
        if rh.clicked() {
            self.hist = Some(Anim::new(0.25));
            sfx::play("abrir");
        }
        if let Some(s) = d.mode_left {
            text(app, l, px, by + 76.0, Align2::LEFT_CENTER, &tx(&format!("SE CIERRA SOLO EN {}:{:02}", s / 60, s % 60), &format!("CLOSES BY ITSELF IN {}:{:02}", s / 60, s % 60)), mono(), 13.0, 3.0, f(G4));
        } else if d.mode == 2 {
            text(app, l, px, by + 76.0, Align2::LEFT_CENTER, &tx("SE CIERRA SOLO AL ACABAR LA PARTIDA", "CLOSES BY ITSELF WHEN THE GAME ENDS"), mono(), 13.0, 3.0, f(G4));
        }
        // mini interruptor
        let my = by + if d.mode_left.is_some() || d.mode == 2 { 96.0 } else { 56.0 };
        let mr = l.r(px, my, 70.0, 30.0);
        let mresp = ui.interact(l.r(px, my, 520.0, 30.0), ui.id().with("comp_apaga"), egui::Sense::click());
        hover_own(&mresp);
        app.add(Shape::closed_line(skew_quad(mr, -10.0).to_vec(), l.stroke(3.0, f(B))));
        app.rect_filled(l.r(px + 38.0, my + 7.0, 28.0, 16.0), 0.0, f(B));
        text(app, l, px + 86.0, my + 15.0, Align2::LEFT_CENTER, &tx("COMPARTIENDO · ESPACIO PARA CERRAR", "SHARING · SPACE TO CLOSE"), bc(), 20.0, 0.0, f(if mresp.hovered() { B } else { G5 }));
        if mresp.clicked() {
            *act = Some(Action::ToggleShare);
        }

        // ---- puerta 2: SALA
        let qx = cxm + 70.0;
        text(app, l, qx, 170.0, Align2::LEFT_CENTER, &tx("PUERTA 2 · JUGAR JUNTOS", "DOOR 2 · PLAY TOGETHER"), mono(), 14.0, 5.0, f(G4));
        text(app, l, qx, 235.0, Align2::LEFT_CENTER, &tx("SALA", "ROOM"), bc(), 92.0, 0.0, f(B));
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(560.0);
        job.append(&tx("Abre una sala: invitas a amigos, compartís chat y mandos, y elegís el juego juntos.", "Open a room: invite friends, share chat and controllers, and pick the game together."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 17.0), color: f(G5), line_height: Some(l.s(26.0)), ..Default::default() });
        app.galley(l.p(qx, 294.0), app.layout_job(job), f(G5));
        // plazas de jugador: selector 1-8 en bloques grandes (zz8 `.sel8`); se encienden hasta el elegido
        text(app, l, qx, 378.0, Align2::LEFT_CENTER, &tx("JUGADORES · MÁXIMO EN ESTE PC", "PLAYERS · MAX ON THIS PC"), mono(), 13.0, 4.0, f(G4));
        let n = d.max.clamp(1, 8) as usize;
        for i in 0..8usize {
            let r = l.r(qx + 8.0 + i as f32 * 79.0, 398.0, 70.0, 92.0);
            let resp = ui.interact(r, ui.id().with(("comp_max", i)), egui::Sense::click());
            hover_own(&resp);
            let lift = if resp.hovered() { l.s(-4.0) } else { 0.0 };
            let q = skew_quad(r.translate(egui::vec2(0.0, lift)), -12.0);
            let on = i < n;
            if on {
                geom::fill(app, &q, f(B));
            } else {
                geom::line(app, &q, true, l.stroke(3.0, f(if resp.hovered() { G5 } else { G3 })));
            }
            let g = galley(app, l, &(i + 1).to_string(), bc(), 52.0, 0.0, f(if on { N } else { G4 }));
            app.galley(r.center() + egui::vec2(0.0, lift) - g.size() / 2.0, g, f(N));
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && i + 1 != n {
                sfx::play("mover");
                *act = Some(Action::Max(i as u8 + 1));
            }
        }
        {
            let c = l.p(qx + 16.0, 524.0);
            let rb: Vec<Pos2> = [(0.0, -10.0), (10.0, 0.0), (0.0, 10.0), (-10.0, 0.0)].iter().map(|(dx, dy)| c + l.v(*dx, *dy)).collect();
            geom::line(app, &rb, true, l.stroke(2.0, f(G5)));
            let g = galley(app, l, "!", bc(), 12.0, 0.0, f(G5));
            app.galley(c - g.size() / 2.0, g, f(G5));
            text(app, l, qx + 36.0, 524.0, Align2::LEFT_CENTER, &tx("CUÁNTAS PERSONAS PUEDEN JUGAR A LA VEZ EN ESTE PC", "HOW MANY PEOPLE CAN PLAY AT ONCE ON THIS PC"), mono(), 12.0, 2.0, f(G5));
        }
        // CREAR SALA: caja blanca inclinada con sombra, título grande y [ENTER] pequeño
        let big = galley(app, l, &tx("CREAR SALA", "CREATE ROOM"), bc(), 62.0, 0.0, f(N));
        let small = galley(app, l, "[ENTER]", mono(), 16.0, 4.0, f(G3));
        let bw = (big.size().x + small.size().x) / l.scale + 40.0 + 18.0 + 40.0;
        let br = l.r(qx - 6.0, 586.0, bw, 92.0);
        let rc = ui.interact(br, ui.id().with("comp_crear"), egui::Sense::click());
        hover_own(&rc);
        let lift = if rc.hovered() { l.s(-3.0) } else { 0.0 };
        geom::fill(app, &skew_quad(br.translate(l.v(8.0, 8.0)), -6.0), f(G3));
        let bq = skew_quad(br.translate(egui::vec2(0.0, lift)), -6.0);
        geom::fill(app, &bq, f(B));
        let bx = br.min.x + l.s(40.0);
        let bcy = br.center().y + lift;
        app.galley(Pos2::new(bx, bcy - big.size().y / 2.0), big.clone(), f(N));
        app.galley(Pos2::new(bx + big.size().x + l.s(18.0), bcy - small.size().y / 2.0 + l.s(6.0)), small, f(G3));
        if rc.hovered() && !self.crear_hover {
            sfx::play("mover");
        }
        self.crear_hover = rc.hovered();
        if rc.clicked() {
            *create = true;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// Encendido de la sala como una sala de control (se dibuja encima de la sala recién creada):
/// todo en negro y cada pantalla se enciende como una tele (línea → alto → brillo → parpadeos),
/// con líneas de barrido y su etiqueta «[ SALA · SEÑAL 01 ]».
pub fn crt_overlay(ctx: &egui::Context, l: &Lienzo) {
    let Some(t0) = *CRT_AT.lock().unwrap() else { return };
    if std::time::Instant::now() < t0 {
        // (aún no: todo en negro detrás de los portones)
        ctx.request_repaint();
        ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("crt_sala"))).rect_filled(app_rect(l), 0.0, Color32::BLACK);
        return;
    }
    let e = t0.elapsed().as_secs_f32();
    if e > 1.95 {
        *CRT_AT.lock().unwrap() = None;
        return;
    }
    ctx.request_repaint();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("crt_sala"))).with_clip_rect(app_rect(l));
    // (pantallas: nombre, x, y, w, h, retraso) en el lienzo de la sala
    let regs: [(&str, f32, f32, f32, f32, f32); 5] = [
        ("SALA", 70.0, 130.0, 770.0, 800.0, 0.0),
        ("CHAT", 846.0, 120.0, 508.0, 810.0, 0.26),
        ("PANEL", 1370.0, 120.0, 480.0, 840.0, 0.48),
        ("HUD", 60.0, 50.0, 1800.0, 64.0, 0.70),
        ("PIE", 60.0, 940.0, 1800.0, 90.0, 0.82),
    ];
    static TICS: std::sync::Mutex<(Option<std::time::Instant>, u8)> = std::sync::Mutex::new((None, 0));
    {
        let mut g = TICS.lock().unwrap();
        if g.0 != Some(t0) {
            *g = (Some(t0), 0);
        }
        for (i, r) in regs.iter().enumerate() {
            if e >= r.5 && g.1 & (1 << i) == 0 {
                g.1 |= 1 << i;
                sfx::play("tic");
            }
        }
        if e >= 1.7 && g.1 & 0x80 == 0 {
            g.1 |= 0x80;
            sfx::play("encaje");
        }
    }
    // rectángulo visible de cada pantalla (escala x 0,06→1 en el 18 %, y 0,006→1 hasta el 42 %)
    let mut vis: Vec<(Rect, f32, f32, usize)> = Vec::new(); // (rect, brillo extra, opacidad, índice)
    for (i, (_, x, y, w, h, dl)) in regs.iter().enumerate() {
        let k = (e - dl) / 0.75;
        if k <= 0.0 {
            continue;
        }
        let k = k.min(1.0);
        let (sx, sy) = if k < 0.18 { (0.06 + 0.94 * (k / 0.18), 0.006) } else if k < 0.42 { (1.0, 0.006 + 0.994 * ((k - 0.18) / 0.24)) } else { (1.0, 1.0) };
        let bright = if k < 0.18 { 5.0 } else if k < 0.42 { 5.0 - 2.8 * ((k - 0.18) / 0.24) } else if k < 0.52 { 2.2 - 1.2 * ((k - 0.42) / 0.1) } else { 1.0 };
        let op = if (0.5..0.55).contains(&k) { 0.35 } else if (0.62..0.7).contains(&k) { 0.6 } else { 1.0 };
        let c = l.p(x + w / 2.0, y + h / 2.0);
        let r = Rect::from_center_size(c, l.v(w * sx, (h * sy).max(2.0)));
        vis.push((r, bright, op, i));
    }
    // negro donde no se ve nada (por franjas horizontales, para dejar los huecos de las pantallas)
    let fade = if e > 1.7 { 1.0 - ((e - 1.7) / 0.25).clamp(0.0, 1.0) } else { 1.0 };
    let black = Color32::from_black_alpha((255.0 * fade) as u8);
    let full = app_rect(l);
    let mut ys = vec![full.top(), full.bottom()];
    for (r, ..) in &vis {
        ys.push(r.top().clamp(full.top(), full.bottom()));
        ys.push(r.bottom().clamp(full.top(), full.bottom()));
    }
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ys.dedup();
    for wy in ys.windows(2) {
        let (y0, y1) = (wy[0], wy[1]);
        if y1 - y0 < 0.5 {
            continue;
        }
        let ym = (y0 + y1) / 2.0;
        let mut spans: Vec<(f32, f32)> = vis.iter().filter(|(r, ..)| r.top() <= ym && r.bottom() >= ym).map(|(r, ..)| (r.left(), r.right())).collect();
        spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        let mut x = full.left();
        for (a, b) in spans {
            if a > x {
                p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(a, y1)), 0.0, black);
            }
            x = x.max(b);
        }
        if x < full.right() {
            p.rect_filled(Rect::from_min_max(pos2(x, y0), pos2(full.right(), y1)), 0.0, black);
        }
    }
    // brillo, parpadeo, barrido y etiqueta en cada pantalla
    for (r, bright, op, i) in &vis {
        if *bright > 1.0 {
            p.rect_filled(*r, 0.0, Color32::from_white_alpha((((bright - 1.0) / 4.0).clamp(0.0, 1.0) * 200.0) as u8));
        }
        if *op < 1.0 {
            p.rect_filled(*r, 0.0, Color32::from_black_alpha((255.0 * (1.0 - op)) as u8));
        }
        let ke = e - regs[*i].5;
        let scan = if ke < 0.98 { 1.0 } else { (1.0 - (ke - 0.98) / 0.42).clamp(0.0, 1.0) };
        if scan > 0.0 {
            let mut yy = r.top();
            while yy < r.bottom() {
                p.rect_filled(Rect::from_min_max(pos2(r.left(), yy), pos2(r.right(), (yy + l.s(2.0)).min(r.bottom()))), 0.0, Color32::from_black_alpha((85.0 * scan) as u8));
                yy += l.s(4.0);
            }
        }
        // etiqueta: parpadea en 5 pasos durante 0,9 s
        if ke < 0.9 && ((ke / 0.18) as i32) % 2 == 1 {
            let lab = format!("[ {} · {} {:02} ]", regs[*i].0, if en() { "SIGNAL" } else { "SEÑAL" }, i + 1);
            let g = galley(&p, l, &lab, mono(), 13.0, 3.0, B);
            let at = l.p(regs[*i].1 + 12.0, regs[*i].2 + 12.0);
            p.rect_filled(Rect::from_min_size(at, g.size() + l.v(16.0, 4.0)), 0.0, Color32::BLACK);
            p.galley(at + l.v(8.0, 2.0), g, B);
        }
    }
}

/// Portones de búnker al crear la sala: se cierran desde cada lado (380 ms, acelerando), golpe con
/// temblor, destello en la junta y luces; cerrados unos 770 ms y se abren (900 ms) mientras detrás
/// se enciende la sala.
pub fn gates_overlay(ctx: &egui::Context, l: &Lienzo) {
    let Some(t0) = *GATES_AT.lock().unwrap() else { return };
    let e = t0.elapsed().as_secs_f32();
    if e > 2.1 {
        *GATES_AT.lock().unwrap() = None;
        return;
    }
    ctx.request_repaint();
    static SND: std::sync::Mutex<(Option<std::time::Instant>, u8)> = std::sync::Mutex::new((None, 0));
    {
        let mut g = SND.lock().unwrap();
        if g.0 != Some(t0) {
            *g = (Some(t0), 0);
        }
        for (bit, at, name) in [(1u8, 0.38f32, "golpe"), (2, 0.42, "encaje"), (4, 1.15, "barrido")] {
            if e >= at && g.1 & bit == 0 {
                g.1 |= bit;
                sfx::play(name);
            }
        }
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("portones"))).with_clip_rect(app_rect(l));
    // cerrado: 0 fuera … 1 cerrado
    let k = if e < 0.38 {
        let u = e / 0.38;
        u * u * u
    } else if e < 1.15 {
        1.0
    } else {
        1.0 - ease(((e - 1.15) / 0.9).clamp(0.0, 1.0))
    };
    // temblor (−14/+10/−6 px en 280 ms)
    let shake = if (0.38..0.66).contains(&e) {
        let u = (e - 0.38) / 0.28;
        let keys = [(0.0, 0.0, 0.0), (0.25, -14.0, 6.0), (0.5, 10.0, -8.0), (0.75, -6.0, 4.0), (1.0, 0.0, 0.0)];
        let i = ((u * 4.0) as usize).min(3);
        let f = u * 4.0 - i as f32;
        (keys[i].1 + (keys[i + 1].1 - keys[i].1) * f, keys[i].2 + (keys[i + 1].2 - keys[i].2) * f)
    } else {
        (0.0, 0.0)
    };
    if (0.38..1.15).contains(&e) {
        // (detrás, negro: la sala aún no se ve)
        p.rect_filled(app_rect(l), 0.0, Color32::BLACK);
    }
    let lit = (0.38..1.15).contains(&e);
    let (x0, x1, top, bot) = (60.0, 1860.0, 50.0, 1030.0);
    let gw = (x1 - x0) * 0.505;
    for left in [true, false] {
        let gx = if left { x0 - gw * (1.0 - k) * 1.01 } else { x1 - gw + gw * (1.0 - k) * 1.01 };
        let gx = gx + shake.0;
        let r = l.r(gx, top + shake.1, gw, bot - top);
        // degradado gris
        let n = 12;
        for i in 0..n {
            let a = i as f32 / n as f32;
            let b = (i + 1) as f32 / n as f32;
            let tt = if left { a } else { 1.0 - a };
            let g = if tt < 0.4 { 0x2a as f32 + (0x3c - 0x2a) as f32 * tt / 0.4 } else { 0x3c as f32 - (0x3c - 0x26) as f32 * (tt - 0.4) / 0.6 };
            let c = Color32::from_rgb(g as u8, g as u8, (g + 4.0) as u8);
            p.rect_filled(Rect::from_min_max(pos2(r.left() + r.width() * a, r.top()), pos2(r.left() + r.width() * b + 1.0, r.bottom())), 0.0, c);
        }
        // nervios cada 120 px
        let mut yy = top + 118.0;
        while yy < bot {
            p.rect_filled(l.r(gx, yy + shake.1, gw, 4.0), 0.0, Color32::from_black_alpha(100));
            p.rect_filled(l.r(gx, yy + 4.0 + shake.1, gw, 2.0), 0.0, Color32::from_white_alpha(16));
            yy += 120.0;
        }
        p.rect_stroke(r, 0.0, l.stroke(6.0, Color32::from_rgb(0x18, 0x18, 0x1A)), egui::StrokeKind::Inside);
        // franjas de peligro en el borde que cierra
        let hx = if left { gx + gw - 70.0 } else { gx };
        let hz = Rect::from_min_size(l.p(hx, top + shake.1), l.v(70.0, bot - top));
        p.rect_filled(hz, 0.0, N);
        let hp = p.with_clip_rect(hz.intersect(p.clip_rect()));
        let mut s0 = top - 80.0;
        while s0 < bot + 80.0 {
            let pts = vec![l.p(hx, s0 + shake.1), l.p(hx + 70.0, s0 - 70.0 + shake.1), l.p(hx + 70.0, s0 - 70.0 + 26.0 * 1.414 + shake.1), l.p(hx, s0 + 26.0 * 1.414 + shake.1)];
            hp.add(Shape::convex_polygon(pts, B, Stroke::NONE));
            s0 += 52.0 * 1.414;
        }
        // remaches
        for rx in [if left { gx + gw - 103.0 } else { gx + 103.0 }, if left { gx + 37.0 } else { gx + gw - 37.0 }] {
            let mut ry = top + 60.0;
            while ry < bot - 30.0 {
                p.circle_filled(l.p(rx, ry + shake.1), l.s(5.0), Color32::from_rgb(0x18, 0x18, 0x1A));
                p.circle_filled(l.p(rx, ry + shake.1), l.s(4.0), Color32::from_rgb(0x77, 0x77, 0x7F));
                ry += 60.0;
            }
        }
        // placa
        let px = if left { gx + gw - 140.0 - 260.0 } else { gx + 140.0 };
        let py = top + (bot - top) * 0.44 + shake.1;
        let pr = l.r(px, py, 260.0, 120.0);
        p.rect_filled(pr, 0.0, Color32::from_rgb(0x1F, 0x1F, 0x23));
        p.rect_stroke(pr, 0.0, l.stroke(4.0, N), egui::StrokeKind::Inside);
        text(&p, l, px + 130.0, py + 50.0, Align2::CENTER_CENTER, if left { "BRIDGE" } else { "GATE" }, bc(), 44.0, 2.0, Color32::from_rgb(0xB4, 0xB4, 0xBA));
        text(&p, l, px + 130.0, py + 88.0, Align2::CENTER_CENTER, if left { if en() { "CLOSING · ROOM" } else { "CERRANDO · SALA" } } else { "SALA · 01" }, mono(), 12.0, 3.0, G4);
        // luz
        let lc = l.p(if left { gx + gw - 150.0 - 11.0 } else { gx + 150.0 + 11.0 }, top + 131.0 + shake.1);
        if lit {
            p.circle_filled(lc, l.s(24.0), Color32::from_white_alpha(40));
        }
        p.circle_filled(lc, l.s(14.0), N);
        p.circle_filled(lc, l.s(11.0), if lit { B } else { G3 });
    }
    // destello en la junta
    if (0.38..0.64).contains(&e) {
        let a = 1.0 - (e - 0.38) / 0.26;
        let c = l.p(960.0 + shake.0, 540.0);
        for (w, al) in [(80.0, 0.15), (40.0, 0.3), (6.0, 1.0)] {
            p.rect_filled(Rect::from_center_size(c, l.v(w, 980.0)), 0.0, Color32::from_white_alpha((255.0 * al * a) as u8));
        }
    }
}
