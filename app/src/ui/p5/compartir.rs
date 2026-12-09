//! P-30 · Compartir este PC (rediseño `zz15_compartir.html`).
//! Cabecera con sello CERRADO/ABIERTO, tira ESTE PC arriba a la derecha, panel TU PC (interruptor
//! grande, duración, autoarranque y quién hay ahora), panel SESIÓN (quién entra, cuántos jugadores
//! y crear la sala) y LAS ÚLTIMAS VECES abajo. Al crear la sala se cierran los portones de búnker
//! ([`gates_overlay`]) y la sala se enciende por pantallas ([`crt_overlay`]).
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
    /// Quién está conectado ahora (foto, a qué juega, cuánto lleva).
    pub remote_now: Option<Remote>,
    /// Cuántos amigos hay (para «Amigos con permiso»).
    pub friends: usize,
    /// LAS ÚLTIMAS VECES (como mucho 4).
    pub last: Vec<Last>,
    /// Todas las partidas, para el diálogo del historial.
    pub log: Vec<super::sesiones::Fila>,
    pub access: String,
    pub notices: usize,
    /// Quién puede entrar en las salas de este PC: amigos, con código.
    pub who: (bool, bool),
    /// Plazas de jugador.
    pub max: u8,
    /// ESTE PC: (etiqueta, valor) — GRÁFICA (gráfica · procesador), PANTALLA, RED (red · encendido).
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

/// Alguien conectado ahora desde otro PC.
pub struct Remote {
    pub name: String,
    pub avatar: Option<egui::TextureHandle>,
    /// Juego abierto (vacío = ninguno).
    pub game: String,
    pub mins: Option<u64>,
}

/// Una de LAS ÚLTIMAS VECES: quién (foto), qué pasó («ANA jugó a …») y cuándo y cuánto.
pub struct Last {
    pub name: String,
    pub avatar: Option<egui::TextureHandle>,
    pub line: String,
    pub sub: String,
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
    hist: Option<(Anim, super::sesiones::Lista)>,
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

/// «PASE DE SALA» (zz17 D): 450×290 girado −2°, borde troquelado, código de barras y sello.
fn pase(p: &Painter, l: &Lienzo, x: f32, y: f32, d: &Data) {
    use super::geom::{fill, Af};
    let (w, h) = (450.0, 290.0);
    let m = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(Af::translate(x + w / 2.0, y + h / 2.0)).then(Af::rotate(-2.0)).then(Af::translate(-w / 2.0, -h / 2.0));
    let q = |x0: f32, y0: f32, x1: f32, y1: f32| vec![m.t(x0, y0), m.t(x1, y0), m.t(x1, y1), m.t(x0, y1)];
    let rot = |px: f32, py: f32, g: std::sync::Arc<egui::Galley>, c: Color32| {
        p.add(egui::epaint::TextShape::new(m.t(px, py), g, c).with_angle(m.b.atan2(m.a)));
    };
    // sombra, cuerpo, borde y tira troquelada (medios círculos recortados cada 20 px)
    fill(p, &q(10.0, 10.0, w + 10.0, h + 24.0), G3);
    fill(p, &q(0.0, 0.0, w, h + 14.0), N);
    super::geom::line(p, &q(1.5, 1.5, w - 1.5, h - 1.5), true, l.stroke(3.0, B));
    let mut cx = 10.0;
    while cx < w {
        let c: Vec<Pos2> = super::geom::circle(cx, h + 14.0, 7.0, 16).into_iter().map(|v| m.t(v.x, v.y)).collect();
        fill(p, &c, D1);
        cx += 20.0;
    }
    // textos
    rot(30.0, 24.0, galley(p, l, &tx("PASE DE SALA", "ROOM PASS"), mono(), 12.0, 5.0, G4), G4);
    let gn = galley(p, l, &d.pc.to_uppercase(), bc(), 56.0, 0.0, B);
    let nh = gn.size().y / l.scale;
    rot(30.0, 24.0 + 16.0 + 6.0, gn, B);
    let (_, mo, dd, hh, mi) = chrono_now();
    let mes = ["ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC"];
    let mes_en = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    let mi_ = (mo as usize).clamp(1, 12) - 1;
    let mut entran = tx("TUS PCS", "YOUR PCS");
    if d.who.0 {
        entran += &tx(" · AMIGOS", " · FRIENDS");
    }
    if d.who.1 {
        entran += &tx(" · CÓDIGO", " · CODE");
    }
    let rows = [
        (tx("ANFITRIÓN", "HOST"), tx("TÚ", "YOU")),
        (tx("PLAZAS", "SLOTS"), d.max.to_string()),
        (tx("ENTRAN", "WHO"), entran),
        (tx("FECHA", "DATE"), format!("{dd:02} {} · {hh:02}:{mi:02}", if en() { mes_en[mi_] } else { mes[mi_] })),
    ];
    let lw = rows.iter().map(|(k, _)| galley(p, l, k, mono(), 13.0, 2.0, G4).size().x / l.scale).fold(0.0, f32::max);
    let mut ry = 24.0 + 16.0 + 6.0 + nh + 18.0;
    for (k, v) in rows {
        rot(30.0, ry, galley(p, l, &k, mono(), 13.0, 2.0, G4), G4);
        // (los valores no pasan por debajo del código de barras: si no caben, siguen en otra línea)
        let vx = 30.0 + lw + 18.0;
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(w - 26.0 - 70.0 - 14.0 - vx);
        job.append(&v, 0.0, egui::text::TextFormat { font_id: l.font(mono(), 13.0), color: B, extra_letter_spacing: l.s(2.0), ..Default::default() });
        let gv = p.layout_job(job);
        let vh = (gv.size().y / l.scale).max(17.0);
        rot(vx, ry, gv, B);
        ry += vh + 6.0;
    }
    // código de barras (decorativo): anchos 3,1,4 con huecos 2,4,2 → periodo 16
    let (bx0, by0) = (w - 26.0 - 70.0, 24.0);
    let mut bx = 0.0;
    let mut i = 0;
    while bx < 70.0 {
        let (bw, gap) = [(3.0, 2.0), (1.0, 4.0), (4.0, 2.0)][i % 3];
        let bw: f32 = f32::min(bw, 70.0 - bx);
        fill(p, &q(bx0 + bx, by0, bx0 + bx + bw, by0 + 150.0), B);
        bx += bw + gap;
        i += 1;
    }
    let num = d.pc.bytes().fold(7u32, |a, c| a.wrapping_mul(31).wrapping_add(c as u32)) % 10000;
    let gnum = galley(p, l, &format!("Nº {num:04}"), mono(), 13.0, 3.0, G4);
    rot(w - 26.0 - gnum.size().x / l.scale, 184.0, gnum, G4);
    // sello abajo a la derecha (−8° más)
    let st = if d.sharing { tx("LISTO", "READY") } else { tx("CERRADO", "CLOSED") };
    let gs = galley(p, l, &st, bc(), 26.0, 0.0, B);
    let (sw, sh) = (gs.size().x / l.scale + 24.0, gs.size().y / l.scale + 4.0);
    let sm = m.then(Af::translate(w - 20.0 - sw / 2.0, h - 20.0 - sh / 2.0)).then(Af::rotate(-8.0)).then(Af::translate(-sw / 2.0, -sh / 2.0));
    super::geom::line(p, &[sm.t(0.0, 0.0), sm.t(sw, 0.0), sm.t(sw, sh), sm.t(0.0, sh)], true, l.stroke(3.0, B));
    p.add(egui::epaint::TextShape::new(sm.t(12.0, 2.0), gs, B).with_angle(sm.b.atan2(sm.a)));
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
                self.hist = Some((Anim::new(0.25), Default::default()));
                sfx::play("abrir");
            }
            for (i, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8].into_iter().enumerate() {
                if k(key) && d.max as usize != i + 1 {
                    sfx::play("mover");
                    act = Some(Action::Max(i as u8 + 1));
                }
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
            let con = d.remote_now.as_ref().map(|r| (format!(" · {} conectado", r.name), format!(" · {} connected", r.name))).unwrap_or_default();
            tx(&format!("COMPARTIR :: {} compartido · sin sala{}", d.pc, con.0), &format!("SHARE :: {} shared · no room{}", d.pc, con.1))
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
        if back_button(ui, &app, &l, 96.0, 972.0, &tx("[<] VOLVER", "[<] BACK")) && !dialog {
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

        // ---- historial (lista común de sesiones, zz14)
        if let Some((a, mut lista)) = self.hist {
            let txt = super::sesiones::Textos {
                title: tx("HISTORIAL DE PARTIDAS", "GAME HISTORY"),
                note: tx("Quién ha jugado en este PC desde otro, cuánto rato y a qué.", "Who played on this PC from another one, for how long and what."),
                heads: [tx("CUÁNDO", "WHEN"), tx("A QUÉ", "WHAT"), tx("CUÁNTO", "HOW LONG"), tx("QUIÉN", "WHO")],
                empty: tx("Aún no se ha jugado aquí desde otro PC.", "Nobody has played here from another PC yet."),
            };
            if super::sesiones::dialog(&ctx, &l, screen, &a, &mut lista, &d.log, &txt, "comp_hist_capa") {
                self.hist = None;
                sfx::play("barrido_vuelta");
            } else {
                self.hist = Some((a, lista));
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

    /// Pantalla de Compartir (zz15): cabecera con sello, tira ESTE PC, panel TU PC (interruptor,
    /// duración, autoarranque, quién hay ahora), panel SESIÓN (quién entra, cuántos y la sala) y las
    /// últimas veces abajo.
    #[allow(clippy::too_many_arguments)]
    fn closed_screen(&mut self, ui: &egui::Ui, app: &Painter, l: &Lienzo, d: &Data, t: f32, act: &mut Option<Action>, create: &mut bool) {
        let ctx = ui.ctx().clone();
        super::perfil::stripes_poly(app, l, &[l.p(60.0, 50.0), l.p(1860.0, 50.0), l.p(1860.0, 1030.0), l.p(60.0, 1030.0)], Color32::from_white_alpha(4), 36.0);
        let off = -60.0 * (1.0 - t);

        // ================= cabecera: título, sello y frase
        let tr = text(app, l, 120.0 + off, 176.0, Align2::LEFT_CENTER, &tx("COMPARTIR", "SHARE"), bc(), 84.0, -2.0, B);
        {
            let sello = if d.sharing { tx("ABIERTO", "OPEN") } else { tx("CERRADO", "CLOSED") };
            let g = galley(app, l, &sello, bc(), 30.0, 0.0, if d.sharing { N } else { B });
            let x0 = (530.0 + off).max(l.inv(tr.right_top()).x + 14.0);
            let (w, h) = (g.size().x / l.scale + 40.0, 48.0);
            let c = l.p(x0 + w / 2.0, 154.0 + h / 2.0);
            let a = (-4.0f32).to_radians();
            let rot = |dx: f32, dy: f32| c + vec2(dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
            let (hw, hh) = (l.s(w / 2.0), l.s(h / 2.0));
            if d.sharing {
                app.add(Shape::convex_polygon(vec![rot(-hw, -hh), rot(hw, -hh), rot(hw, hh), rot(-hw, hh)], B, Stroke::NONE));
            } else {
                let i = l.s(2.0);
                app.add(Shape::closed_line(vec![rot(-hw + i, -hh + i), rot(hw - i, -hh + i), rot(hw - i, hh - i), rot(-hw + i, hh - i)], l.stroke(4.0, B)));
            }
            text_rot(app, c, g, -4.0, if d.sharing { N } else { B });
        }
        let sub = if let Some((e, _)) = &d.error {
            tx(&format!("No se puede compartir: {e}"), &format!("Can't share: {e}"))
        } else if d.sharing {
            tx("Tu PC está abierto: tus PCs y tus amigos con permiso pueden entrar.", "Your PC is open: your PCs and friends with permission can come in.")
        } else {
            tx("Tu PC está cerrado: nadie puede verlo ni usarlo.", "Your PC is closed: nobody can see or use it.")
        };
        let subc = app.with_clip_rect(l.r(110.0, 220.0, 860.0, 44.0).intersect(app.clip_rect()));
        let sr = text(&subc, l, 124.0 + off, 242.0, Align2::LEFT_CENTER, &sub, inter(), 19.0, 0.0, if d.error.is_some() { B } else { G5 });
        if let Some((_, true)) = &d.error {
            let bx = (l.inv(sr.right_center()).x + 20.0).min(800.0);
            let (r, _) = button(ui, app, l, bx, 226.0, &tx("CERRAR EL ANTIGUO", "CLOSE THE OLD ONE"), true, 20.0, "comp_fix");
            if r.clicked() {
                *act = Some(Action::FixOld);
            }
        }

        // ================= ESTE PC (tira arriba a la derecha)
        {
            let (x, y, w, h) = (990.0, 142.0, 810.0, 104.0);
            let cut = w * 0.03;
            app.add(Shape::convex_polygon(vec![l.p(x + cut, y), l.p(x + w, y), l.p(x + w - cut, y + h), l.p(x, y + h)], D1, Stroke::NONE));
            let cy = y + h / 2.0;
            let mut cx = x + 50.0;
            text(app, l, cx, cy - 26.0, Align2::LEFT_CENTER, &tx("ESTE PC", "THIS PC"), mono(), 12.0, 5.0, G4);
            let name = d.pc.to_uppercase();
            let nw = (galley(app, l, &name, bc(), 44.0, 0.0, B).size().x / l.scale).min(250.0);
            let nclip = app.with_clip_rect(l.r(cx, y, nw, h).intersect(app.clip_rect()));
            text(&nclip, l, cx, cy + 7.0, Align2::LEFT_CENTER, &name, bc(), 44.0, 0.0, B);
            cx += nw + 30.0;
            // AJUSTES [S] a la derecha
            let aj = galley(app, l, &tx("AJUSTES [S]", "SETTINGS [S]"), mono(), 13.0, 3.0, G5);
            let aw = aj.size().x / l.scale + 16.0;
            let ar = l.r(x + w - 50.0 - aw, cy - 12.0, aw, 24.0);
            let aresp = ui.interact(ar, ui.scope_id().with("comp_aj"), egui::Sense::click());
            hover_own(&aresp);
            if aresp.hovered() {
                app.rect_filled(ar, 0.0, G3);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            app.rect_stroke(ar, 0.0, l.stroke(1.0, G3), egui::StrokeKind::Inside);
            app.galley(ar.center() - aj.size() / 2.0, aj, G5);
            if aresp.clicked() {
                *act = Some(Action::MoreSettings);
            }
            // filas GRÁFICA / PANTALLA / RED
            let lw = d.pc_lines.iter().map(|(k, _)| galley(app, l, k, mono(), 13.0, 2.0, G4).size().x / l.scale).fold(0.0, f32::max);
            let n = d.pc_lines.len().min(3);
            let vx = cx + lw + 14.0;
            let vclip = app.with_clip_rect(l.r(vx, y, l.inv(ar.min).x - vx - 16.0, h).intersect(app.clip_rect()));
            for (i, (k, v)) in d.pc_lines.iter().take(3).enumerate() {
                let ry = cy + (i as f32 - (n as f32 - 1.0) / 2.0) * 19.0;
                text(app, l, cx, ry, Align2::LEFT_CENTER, k, mono(), 13.0, 2.0, G4);
                text(&vclip, l, vx, ry, Align2::LEFT_CENTER, v, mono(), 13.0, 2.0, B);
            }
        }

        // ================= panel TU PC
        let (px, py) = (120.0, 282.0);
        app.rect_filled(l.r(px, py, 540.0, 566.0), 0.0, D1);
        panel_head(app, l, px, py, 540.0, &tx("TU PC", "YOUR PC"), &tx("ABRIRLO PARA QUE SE PUEDA ENTRAR", "OPEN IT SO OTHERS CAN COME IN"));
        let ix = px + 36.0;
        // interruptor grande
        let sy = 400.0;
        let sr = l.r(ix, sy, 468.0, 112.0);
        let sq = skew_quad(sr, -10.0).to_vec();
        let rt = ui.interact(sr, ui.scope_id().with("comp_toggle"), egui::Sense::click());
        hover_own(&rt);
        app.add(Shape::convex_polygon(sq.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(sq.clone(), N, Stroke::NONE));
        if self.toggle.map(|t| t.0) != Some(d.sharing) {
            let from = self.toggle.map(|t| t.0 as u8 as f32).unwrap_or(d.sharing as u8 as f32);
            self.toggle = Some((d.sharing, std::time::Instant::now(), from));
        }
        let (_, t0, from) = self.toggle.unwrap();
        let kt = if reduce_motion() { 1.0 } else { ease_back((t0.elapsed().as_secs_f32() / 0.38).min(1.0)) };
        if t0.elapsed().as_secs_f32() < 0.4 {
            ctx.request_repaint();
        }
        let pos = from + (d.sharing as u8 as f32 - from) * kt;
        let (offc, onc) = (ix + 117.0, ix + 351.0);
        text(app, l, offc, sy + 56.0, Align2::CENTER_CENTER, "OFF", bc(), 66.0, 0.0, G3);
        text(app, l, onc, sy + 56.0, Align2::CENTER_CENTER, "ON", bc(), 66.0, 0.0, G3);
        let kr = l.r(ix + 14.0 + 224.0 * pos, sy + 14.0, 216.0, 84.0);
        let kq = skew_quad(kr, -10.0).to_vec();
        if rt.hovered() {
            app.add(Shape::convex_polygon(grow(kq.clone(), true), Color32::from_white_alpha(34), Stroke::NONE));
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        app.add(Shape::convex_polygon(kq.clone(), B, Stroke::NONE));
        {
            // (la palabra encendida, en negro, solo donde la tapa el botón)
            let bb = Rect::from_points(&kq);
            let kp = app.with_clip_rect(bb.intersect(app.clip_rect()));
            text(&kp, l, offc, sy + 56.0, Align2::CENTER_CENTER, "OFF", bc(), 66.0, 0.0, N);
            text(&kp, l, onc, sy + 56.0, Align2::CENTER_CENTER, "ON", bc(), 66.0, 0.0, N);
        }
        app.add(Shape::closed_line(sq, l.stroke(4.0, B)));
        if rt.clicked() && self.closing.is_none() {
            *act = Some(Action::ToggleShare);
        }
        text(app, l, ix + 234.0, sy + 112.0 + 24.0, Align2::CENTER_CENTER, &tx("ESPACIO · ABRIR/CERRAR TU PC", "SPACE · OPEN/CLOSE YOUR PC"), mono(), 13.0, 4.0, G5);
        // ABIERTO + duración
        text(app, l, ix, 571.0, Align2::LEFT_CENTER, &tx("ABIERTO", "OPEN"), mono(), 12.0, 4.0, G4);
        let left = d.mode_left.map(|s| s.div_ceil(60));
        let modes = [
            tx("HASTA QUE LO CIERRE", "UNTIL I CLOSE IT"),
            match left {
                Some(m) if d.sharing && d.mode == 1 => tx(&format!("1 HORA · QUEDAN {m} MIN"), &format!("1 HOUR · {m} MIN LEFT")),
                _ => tx("1 HORA", "1 HOUR"),
            },
            tx("SOLO ESTA PARTIDA", "THIS GAME ONLY"),
        ];
        let (mut mx, mut my) = (ix, 588.0);
        for (i, m) in modes.iter().enumerate() {
            let on = d.mode == i as u8;
            let w = galley(app, l, m, bc(), 20.0, 0.0, N).size().x / l.scale + 32.0;
            if mx + w > ix + 472.0 && mx > ix {
                mx = ix;
                my += 40.0;
            }
            let r = l.r(mx, my, w, 32.0);
            let q = skew_quad(r, -10.0).to_vec();
            let resp = ui.interact(r, ui.scope_id().with(("comp_modo", i)), egui::Sense::click());
            hover_own(&resp);
            if on {
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.add(Shape::closed_line(q, l.stroke(2.0, if resp.hovered() { B } else { G3 })));
            }
            text(app, l, mx + w / 2.0, my + 16.0, Align2::CENTER_CENTER, m, bc(), 20.0, 0.0, if on { N } else { G5 });
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && !on {
                *act = Some(Action::Mode(i as u8));
                sfx::play("mover");
            }
            mx += w + 8.0;
        }
        // abrirlo solo al encender el PC
        let ay = my + 32.0 + 14.0;
        let ar = toggle_row(ui, app, l, ix, ay, 468.0, &tx("Abrirlo solo al encender el PC", "Open it by itself when the PC starts"), &tx("ÚTIL SI LO USAS SIEMPRE DESDE FUERA", "HANDY IF YOU ALWAYS USE IT REMOTELY"), d.always, true, "comp_auto");
        if ar.clicked() {
            *act = Some(Action::Always(!d.always));
            sfx::play("interruptor");
        }
        // ahora mismo
        let ny = ay + 62.0 + 22.0;
        let nw = 468.0;
        let fmt = |c: Color32| egui::text::TextFormat { font_id: l.font(inter(), 16.0), color: c, line_height: Some(l.s(21.6)), ..Default::default() };
        let mut job = egui::text::LayoutJob::default();
        let mut tx0 = ix + 6.0 + 16.0;
        let mut desc_w = nw - 6.0 - 32.0;
        let mut btn: Option<f32> = None;
        if !d.sharing {
            job.append(&tx("Nadie puede entrar ahora.", "Nobody can come in right now."), 0.0, fmt(G5));
        } else if let Some(r) = &d.remote_now {
            job.append(&r.name.to_uppercase(), 0.0, fmt(B));
            job.append(&tx(" está conectada\n", " is connected\n"), 0.0, fmt(G5));
            let mins = r.mins.map(|m| format!(" · {m} MIN")).unwrap_or_default();
            let what = if r.game.is_empty() { tx("DESDE OTRO PC", "FROM ANOTHER PC") } else { tx(&format!("JUGANDO A {}", r.game.to_uppercase()), &format!("PLAYING {}", r.game.to_uppercase())) };
            job.append(&format!("{what}{mins}"), 0.0, fmt(G5));
            tx0 += 40.0 + 14.0;
            let bw = galley(app, l, &tx("DESCONECTAR", "DISCONNECT"), bc(), 16.0, 0.0, B).size().x / l.scale + 24.0;
            desc_w = nw - 6.0 - 32.0 - 54.0 - bw - 14.0;
            btn = Some(bw);
        } else {
            job.append(&tx("Ahora no hay nadie.", "Nobody's here right now."), 0.0, fmt(B));
            job.append(&tx(" Cuando alguien entre, lo verás aquí.", " When someone comes in, you'll see them here."), 0.0, fmt(G5));
        }
        job.wrap.max_width = l.s(desc_w);
        let g = app.layout_job(job);
        let inner_h = (g.size().y / l.scale).max(if d.remote_now.is_some() && d.sharing { 40.0 } else { 0.0 });
        let nh = inner_h + 24.0;
        app.rect_filled(l.r(ix, ny, nw, nh), 0.0, N);
        app.rect_filled(l.r(ix, ny, 6.0, nh), 0.0, if d.sharing { B } else { G3 });
        let ncy = ny + nh / 2.0;
        app.galley(l.p(tx0, ncy - g.size().y / l.scale / 2.0), g, G5);
        if let (Some(r), true) = (&d.remote_now, d.sharing) {
            super::salon::avatar(app, l, l.p(ix + 22.0 + 20.0, ncy), 40.0, &r.name, r.avatar.as_ref(), B, N, 20.0);
        }
        if let Some(bw) = btn {
            let r = l.r(ix + nw - 16.0 - bw, ncy - 13.0, bw, 26.0);
            if ghost(ui, app, l, r, &tx("DESCONECTAR", "DISCONNECT"), 16.0, false, "comp_desc").clicked() {
                *act = Some(Action::Disconnect);
            }
        }

        // ================= panel SESIÓN
        let (qx, qy) = (690.0, 282.0);
        app.rect_filled(l.r(qx, qy, 1110.0, 566.0), 0.0, D1);
        panel_head(app, l, qx, qy, 1110.0, &tx("SESIÓN", "SESSION"), &tx("QUIÉN ENTRA, CUÁNTOS Y LA SALA", "WHO COMES IN, HOW MANY AND THE ROOM"));
        let cx = qx + 36.0;
        text(app, l, cx, 401.0, Align2::LEFT_CENTER, &tx("PODRÁN ENTRAR", "CAN COME IN"), mono(), 12.0, 4.0, G4);
        toggle_row(ui, app, l, cx, 418.0, 470.0, &tx("Tus PCs", "Your PCs"), &tx("SIEMPRE · CON TU CUENTA", "ALWAYS · WITH YOUR ACCOUNT"), true, false, "comp_w0");
        let amigos = if en() { format!("{} FRIEND{} · BY THEIR ACCESS", d.friends, if d.friends == 1 { "" } else { "S" }) } else { format!("{} AMIGO{} · SEGÚN SUS ACCESOS", d.friends, if d.friends == 1 { "" } else { "S" }) };
        if toggle_row(ui, app, l, cx, 480.0, 470.0, &tx("Amigos con permiso", "Friends with permission"), &amigos, d.who.0, true, "comp_w1").clicked() {
            *act = Some(Action::Who(!d.who.0, d.who.1));
            sfx::play("interruptor");
        }
        if toggle_row(ui, app, l, cx, 542.0, 470.0, &tx("Cualquiera con el código", "Anyone with the code"), &tx("SOLO EN SALAS · CÓDIGO NUEVO CADA VEZ", "ROOMS ONLY · NEW CODE EVERY TIME"), d.who.1, true, "comp_w2").clicked() {
            *act = Some(Action::Who(d.who.0, !d.who.1));
            sfx::play("interruptor");
        }
        // jugadores a la vez: bloques 1-8, encendidos hasta el elegido
        text(app, l, cx, 637.0, Align2::LEFT_CENTER, &tx("JUGADORES A LA VEZ", "PLAYERS AT ONCE"), mono(), 12.0, 4.0, G4);
        let n = d.max.clamp(1, 8) as usize;
        for i in 0..8usize {
            let r = l.r(cx + 6.0 + i as f32 * 60.0, 654.0, 52.0, 66.0);
            let resp = ui.interact(r, ui.scope_id().with(("comp_max", i)), egui::Sense::click());
            hover_own(&resp);
            let lift = if resp.hovered() && i + 1 != n { l.s(-3.0) } else { 0.0 };
            let r = r.translate(vec2(0.0, lift));
            let on = i < n;
            if i + 1 == n {
                geom::fill(app, &skew_quad(r.expand(l.s(6.0)), -10.0), B);
                geom::fill(app, &skew_quad(r.expand(l.s(3.0)), -10.0), N);
            }
            geom::fill(app, &skew_quad(r, -10.0), if on { B } else { D2 });
            let g = galley(app, l, &(i + 1).to_string(), bc(), 32.0, 0.0, if on { N } else if resp.hovered() { G5 } else { G4 });
            app.galley(r.center() - g.size() / 2.0, g, N);
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && i + 1 != n {
                sfx::play("mover");
                *act = Some(Action::Max(i as u8 + 1));
            }
        }
        let s8n = if n == 1 {
            tx("Solo tú: nadie más puede jugar a la vez.", "Just you: nobody else can play at the same time.")
        } else {
            let extra = if n > 4 { tx(" · más de 4 puede depender del juego", " · more than 4 may depend on the game") } else { String::new() };
            tx(&format!("Tú y {} más{extra}.", n - 1), &format!("You and {} more{extra}.", n - 1))
        };
        text(app, l, cx, 739.0, Align2::LEFT_CENTER, &s8n, inter(), 14.0, 0.0, G4);
        let acc = tx("ACCESOS A ESTE PC [A]", "ACCESS TO THIS PC [A]");
        let aw = galley(app, l, &acc, bc(), 22.0, 0.0, B).size().x / l.scale + 40.0;
        if ghost(ui, app, l, l.r(cx + 4.0, 772.0, aw, 40.0), &acc, 22.0, true, "comp_acc").clicked() {
            *act = Some(Action::Access);
        }
        // columna de la sala
        app.line_segment([l.p(1260.0, 392.0), l.p(1260.0, 832.0)], l.stroke(2.0, G3));
        let rx = 1294.0;
        // pase de sala (zz17 D): billete girado con los datos de la sala que se crearía
        pase(app, l, rx, 392.0, d);
        let by = 710.0;
        let br = l.r(rx, by, 450.0, 117.0);
        let rc = ui.interact(br, ui.scope_id().with("comp_crear"), egui::Sense::click());
        hover_own(&rc);
        let k = if hov(&rc) { 1.04 } else { 1.0 };
        let c = br.center();
        let bq: Vec<Pos2> = skew_quad(br, -10.0).iter().map(|v| c + (*v - c) * k).collect();
        app.add(Shape::convex_polygon(bq.iter().map(|v| *v + l.v(10.0, 10.0) * k).collect(), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(bq, B, Stroke::NONE));
        let (title, hint) = if d.sharing { (tx("CREAR SALA", "CREATE ROOM"), tx("[ENTER] · TU PC YA ESTÁ ABIERTO", "[ENTER] · YOUR PC IS ALREADY OPEN")) } else { (tx("ABRIR Y CREAR SALA", "OPEN AND CREATE ROOM"), tx("[ENTER] · PRIMERO ABRE TU PC", "[ENTER] · OPENS YOUR PC FIRST")) };
        let g1 = galley(app, l, &title, bc(), 50.0, 0.0, N);
        let g2 = galley(app, l, &hint, mono(), 14.0, 4.0, GRIS_ENTER);
        let tl = c + (l.p(rx + 30.0, by + 22.0 + 25.0) - c) * k;
        text_rot_scaled(app, tl + vec2(g1.size().x * k / 2.0, 0.0), g1, 0.0, N, k);
        let hl = c + (l.p(rx + 30.0, by + 22.0 + 50.0 + 6.0 + 9.0) - c) * k;
        text_rot_scaled(app, hl + vec2(g2.size().x * k / 2.0, 0.0), g2, 0.0, GRIS_ENTER, k);
        if rc.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            if !self.crear_hover {
                sfx::play("mover");
            }
        }
        self.crear_hover = rc.hovered();
        if rc.clicked() {
            *create = true;
        }

        // ================= LAS ÚLTIMAS VECES
        let hy = 876.0;
        let hr = text(app, l, 120.0, hy, Align2::LEFT_CENTER, &tx("LAS ÚLTIMAS VECES", "THE LAST TIMES"), mono(), 13.0, 5.0, G4);
        let rh = text(app, l, 1800.0, hy, Align2::RIGHT_CENTER, &tx("HISTORIAL [H]", "HISTORY [H]"), mono(), 13.0, 5.0, G5);
        app.line_segment([pos2(hr.right() + l.s(14.0), l.p(0.0, hy).y), pos2(rh.left() - l.s(14.0), l.p(0.0, hy).y)], l.stroke(2.0, G3));
        let hresp = ui.interact(rh.expand(l.s(4.0)), ui.scope_id().with("comp_hist"), egui::Sense::click());
        hover_own(&hresp);
        if hresp.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let mut open_hist = hresp.clicked();
        if d.last.is_empty() {
            text(app, l, 120.0, 920.0, Align2::LEFT_CENTER, &tx("Nadie ha jugado aquí todavía.", "Nobody has played here yet."), inter(), 16.0, 0.0, G5);
        }
        let cw = (1680.0 - 3.0 * 14.0) / 4.0;
        for (i, it) in d.last.iter().take(4).enumerate() {
            let x = 120.0 + i as f32 * (cw + 14.0);
            let r = l.r(x, 896.0, cw, 48.0);
            let resp = ui.interact(r, ui.scope_id().with(("comp_ult", i)), egui::Sense::click());
            hover_own(&resp);
            geom::fill(app, &skew_quad(r, -8.0), if resp.hovered() { D2 } else { D1 });
            super::salon::avatar(app, l, l.p(x + 16.0 + 17.0, 920.0), 34.0, &it.name, it.avatar.as_ref(), B, N, 17.0);
            let tc = app.with_clip_rect(l.r(x + 62.0, 896.0, cw - 76.0, 48.0).intersect(app.clip_rect()));
            text(&tc, l, x + 62.0, 911.0, Align2::LEFT_CENTER, &it.line, inter(), 15.0, 0.0, B);
            text(&tc, l, x + 62.0, 931.0, Align2::LEFT_CENTER, &it.sub, mono(), 11.0, 2.0, G4);
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            open_hist |= resp.clicked();
        }
        if open_hist {
            self.hist = Some((Anim::new(0.25), Default::default()));
            sfx::play("abrir");
        }

        // ================= atajos
        let keys = [
            ("ESPACIO", "ABRIR / CERRAR", "SPACE", "OPEN / CLOSE"),
            ("ENTER", "CREAR SALA", "ENTER", "CREATE ROOM"),
            ("1-8", "JUGADORES", "1-8", "PLAYERS"),
            ("A", "ACCESOS", "A", "ACCESS"),
            ("H", "HISTORIAL", "H", "HISTORY"),
            ("S", "AJUSTES", "S", "SETTINGS"),
            ("ESC", "VOLVER", "ESC", "BACK"),
        ];
        let mut kx = 360.0;
        for (ke, le, kn, ln) in keys {
            let (kk, lab) = if en() { (kn, ln) } else { (ke, le) };
            let g = galley(app, l, kk, mono(), 13.0, 3.0, B);
            let kw = g.size().x / l.scale + 12.0;
            let kr = l.r(kx, 979.0, kw, 18.0);
            app.rect_stroke(kr, 0.0, l.stroke(1.0, G3), egui::StrokeKind::Inside);
            app.galley(kr.center() - g.size() / 2.0, g, B);
            let r = text(app, l, kx + kw + 6.0, 988.0, Align2::LEFT_CENTER, lab, mono(), 13.0, 3.0, G4);
            kx = l.inv(r.right_center()).x + 24.0;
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
            self.hist = Some((Anim::new(0.25), Default::default()));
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
        let mresp = ui.interact(l.r(px, my, 520.0, 30.0), ui.scope_id().with("comp_apaga"), egui::Sense::click());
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
            let resp = ui.interact(r, ui.scope_id().with(("comp_max", i)), egui::Sense::click());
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
        let rc = ui.interact(br, ui.scope_id().with("comp_crear"), egui::Sense::click());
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

const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
/// Línea entre filas con interruptor.
const LINEA: Color32 = Color32::from_rgb(0x1D, 0x1D, 0x21);
/// «[ENTER] · …» dentro del botón blanco.
const GRIS_ENTER: Color32 = Color32::from_rgb(0x55, 0x55, 0x5C);

/// Cabecera de panel (92 de alto, línea G3 debajo): título BC 34 y explicación Mono.
fn panel_head(p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, title: &str, sub: &str) {
    text(p, l, x + 36.0, y + 30.0, Align2::LEFT_CENTER, title, bc(), 34.0, 0.0, B);
    text(p, l, x + 36.0, y + 60.0, Align2::LEFT_CENTER, sub, mono(), 12.0, 4.0, G4);
    p.rect_filled(l.r(x, y + 92.0, w, 2.0), 0.0, G3);
}

/// Fila con interruptor pequeño inclinado (52×26), título y explicación; 62 de alto con su línea.
/// `can` = se puede cambiar (si no, solo se enseña).
#[allow(clippy::too_many_arguments)]
fn toggle_row(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, title: &str, sub: &str, on: bool, can: bool, id: &str) -> egui::Response {
    let r = l.r(x, y, w, 62.0);
    let resp = ui.interact(r, ui.scope_id().with(id), if can { egui::Sense::click() } else { egui::Sense::hover() });
    let hover = can && resp.hovered();
    if can {
        hover_own(&resp);
    }
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let cy = y + 31.0;
    let sw = l.r(x + 2.0, cy - 13.0, 52.0, 26.0);
    let q = skew_quad(sw, -10.0).to_vec();
    if on {
        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    } else {
        p.add(Shape::closed_line(q, l.stroke(2.0, if hover { G5 } else { G4 })));
    }
    let k = l.r(x + 2.0 + if on { 27.0 } else { 5.0 }, cy - 8.0, 20.0, 16.0);
    p.add(Shape::convex_polygon(skew_quad(k, -10.0).to_vec(), if on { N } else if hover { G5 } else { G4 }, Stroke::NONE));
    text(p, l, x + 70.0, y + 22.0, Align2::LEFT_CENTER, title, bcb(), 22.0, 0.0, B);
    text(p, l, x + 70.0, y + 45.0, Align2::LEFT_CENTER, sub, mono(), 12.0, 2.0, G4);
    p.rect_filled(l.r(x, y + 60.0, w, 2.0), 0.0, LINEA);
    resp
}

/// Botón de contorno inclinado (borde 2 B; `shadow` = sombra G3 4/4). `r` ya en pantalla.
#[allow(clippy::too_many_arguments)]
fn ghost(ui: &egui::Ui, p: &Painter, l: &Lienzo, r: Rect, label: &str, px: f32, shadow: bool, id: &str) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(id), egui::Sense::click());
    hover_own(&resp);
    let hover = hov(&resp);
    let q = skew_quad(r, -10.0).to_vec();
    if shadow {
        p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
    }
    p.add(Shape::convex_polygon(q, if hover { B } else if shadow { D1 } else { N }, l.stroke(2.0, B)));
    let g = galley(p, l, label, bc(), px, 0.0, if hover { N } else { B });
    p.galley(r.center() - g.size() / 2.0, g, B);
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Texto con saltos de línea en `w` (x, y = esquina de arriba a la izquierda). Devuelve el alto.
#[allow(clippy::too_many_arguments)]
fn wrapped(p: &Painter, l: &Lienzo, x: f32, y: f32, w: f32, s: &str, fam: egui::FontFamily, px: f32, spacing: f32, lh: f32, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = l.s(w);
    job.append(s, 0.0, egui::text::TextFormat { font_id: l.font(fam, px), color, extra_letter_spacing: l.s(spacing), line_height: Some(l.s(lh)), ..Default::default() });
    let g = p.layout_job(job);
    let h = g.size().y / l.scale;
    p.galley(l.p(x, y), g, color);
    h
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
