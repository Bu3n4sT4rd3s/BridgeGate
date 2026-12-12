//! ZW · Sala sin juego (prototipo `zw_sala.html`, spec-egui §15). Sustituye a «conectado a otro
//! PC» y a «VER LA SALA»: a la izquierda la sala, el juego y las plazas J1-J8 (dos columnas de
//! cuatro, prototipo `zz8_ocho.html`); en medio el chat
//! (estilo del overlay); a la derecha peticiones, invitar, código y opciones; abajo JUGAR.
//! Modales oscuros con borde blanco: invitar, ficha de una persona y la votación lateral.

use super::geom::{self, Af};
use super::*;
use crate::room::{RoomCmd, VoteKind};
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const D1: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
const G5A: Color32 = Color32::from_rgb(0x5A, 0x5A, 0x60);

pub struct Pl {
    pub id: u32,
    pub name: String,
    pub sub: String,
    pub user: String,
    pub slot: u8,
    pub admin: bool,
    pub keyboard: bool,
    pub spectator: bool,
    pub me: bool,
    pub ready: bool,
    pub muted: bool,
    /// Se le puede echar con una votación (no es el dueño del PC).
    pub kickable: bool,
    pub avatar: Option<egui::TextureHandle>,
    /// Nombre del PC desde el que está.
    pub pc: String,
}

pub struct Peticion {
    pub name: String,
    pub sub: String,
    pub yes: RoomCmd,
    pub no: RoomCmd,
}

pub struct Friend {
    /// Usuario (o nombre del grupo).
    pub id: String,
    pub name: String,
    pub sub: String,
    pub online: bool,
    /// Miembros si es un grupo.
    pub members: Vec<String>,
    pub avatar: Option<egui::TextureHandle>,
}

pub struct Vote {
    pub question: String,
    pub by: String,
    pub needed: u8,
    pub voters: u8,
    pub yes: u8,
    pub no: u8,
    pub secs_left: u8,
    pub mine: Option<bool>,
    pub can: bool,
}

pub struct CodeView {
    pub code: String,
    pub password: String,
    pub secs_left: u64,
    pub total_secs: u64,
    pub used: u32,
    pub uses: u32,
}

/// Opciones elegidas para el código (las guarda la pantalla).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct CodeOpts {
    pub minutes: u32,
    pub uses: u32,
    pub password: bool,
    pub spectator: bool,
}

impl Default for CodeOpts {
    fn default() -> Self {
        Self { minutes: 15, uses: 3, password: false, spectator: false }
    }
}

pub struct Data<'a> {
    /// Soy el admin de la sala.
    pub admin: bool,
    /// Soy quien creó la sala (el dueño del PC): solo él comparte el código.
    pub creator: bool,
    pub admin_name: String,
    pub pc: String,
    pub status: String,
    pub since_secs: u64,
    pub game: String,
    pub game_tex: Option<egui::TextureHandle>,
    pub players: Vec<Pl>,
    pub max: u8,
    pub max_spec: u8,
    /// Mandos PS4 virtuales de más (J5 en adelante): el juego puede no verlos (aviso).
    pub ps4_extra: u8,
    pub reqs: Vec<Peticion>,
    pub code: Option<CodeView>,
    pub guests_launch: bool,
    pub others_invite: bool,
    pub pads_locked: bool,
    pub vote: Option<Vote>,
    /// Resultado de la última votación: (aprobada, qué).
    pub vote_result: Option<(bool, String)>,
    pub chat: Vec<(String, String)>,
    pub me_label: String,
    pub chat_input: &'a mut String,
    pub friends: Vec<Friend>,
    pub groups: Vec<Friend>,
    pub games: Vec<(String, Option<egui::TextureHandle>)>,
    pub notices: usize,
    pub can_invite: bool,
    pub notice: Option<String>,
    /// «Jugar solo»: solo la lista de juegos (sin la sala detrás), con «ver el escritorio».
    pub solo: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Terminar la sala (admin creador) o salir de ella.
    End,
    Play,
    Ready(bool),
    Room(RoomCmd),
    Chat(String),
    Invite(Vec<String>, bool),
    NewCode(CodeOpts),
    /// Borrar el código (deja de valer).
    DropCode,
    Copy(String),
    PickGame(String),
    Profile(String),
    Controls,
    /// «Jugar solo» → ver el escritorio de ese PC (si lo permite).
    Desktop,
}

enum Modal {
    Invite { spectator: bool, tab: usize, sel: Vec<String>, at: Instant },
    Ficha { id: u32, anchor: Pos2, at: Instant },
    Games { at: Instant, sel: usize },
    /// Opciones del código (ventanita): lo elegido hasta GUARDAR.
    Code { at: Instant, draft: CodeOpts },
}

pub struct Salon {
    enter: Instant,
    logo: Option<egui::TextureHandle>,
    modal: Option<Modal>,
    pub code_opts: CodeOpts,
    /// Código tapado con rayas (ojo).
    code_hidden: bool,
    /// Silenciados solo para mí (chat).
    pub muted_me: std::collections::HashSet<String>,
    ready: bool,
    chat_n: Option<usize>,
    chat_at: Option<Instant>,
    pl_in: std::collections::HashMap<u32, Instant>,
    req_n: usize,
    vote_in: Option<Instant>,
    vote_out: Option<(Instant, bool, String)>,
    last_vote_seen: Option<String>,
    /// Mi voto recién pulsado (hasta que llega el estado de la sala).
    cast: Option<bool>,
    /// Líneas de sistema solo para mí («INVITACIÓN ENVIADA A …»).
    sys: Vec<String>,
    sys_n: usize,
    /// Dónde va el recuadro de la votación (debajo de las opciones si no soy admin).
    vote_y: f32,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Matriz del lienzo (para girar cosas como en el CSS).
fn base(l: &Lienzo) -> Af {
    Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }
}

/// Rectángulo (x, y, w, h) girado `deg` alrededor de su centro, con `dx, dy` de desplazamiento.
fn rot_rect(l: &Lienzo, x: f32, y: f32, w: f32, h: f32, deg: f32) -> Vec<Pos2> {
    let m = base(l).then(Af::translate(x + w / 2.0, y + h / 2.0)).then(Af::rotate(deg)).then(Af::translate(-w / 2.0, -h / 2.0));
    vec![m.t(0.0, 0.0), m.t(w, 0.0), m.t(w, h), m.t(0.0, h)]
}

fn shift(q: &[Pos2], d: Vec2) -> Vec<Pos2> {
    q.iter().map(|v| *v + d).collect()
}

/// Polígono en % de una caja girada (clip-path del CSS).
fn clip_poly(m: &Af, w: f32, h: f32, pts: &[(f32, f32)]) -> Vec<Pos2> {
    pts.iter().map(|(x, y)| m.t(x * w, y * h)).collect()
}

/// Rect con contorno (outline en CSS: por fuera).
fn outline(p: &Painter, q: &[Pos2], px: f32, c: Color32) {
    geom::line(p, q, true, Stroke::new(px, c));
}

#[derive(Clone, Copy, PartialEq)]
enum Btn {
    Filled,
    Outline,
    Dashed,
}

/// `.btn` del prototipo: BC, inclinado −12°, relleno con sombra 4,4 G3 o de contorno.
#[allow(clippy::too_many_arguments)]
fn btn(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, kind: Btn, px: f32, id: impl std::hash::Hash + std::fmt::Debug) -> (egui::Response, f32) {
    let g = galley(p, l, label, bc(), px, 0.0, N);
    let w = g.size().x / l.scale + 28.0 + if kind == Btn::Filled { 0.0 } else { 4.0 };
    let h = px * 1.18 + 6.0 + if kind == Btn::Filled { 0.0 } else { 4.0 };
    let r = l.r(x, y, w, h);
    let resp = ui.interact(r, ui.id().with(("zwbtn", id)), egui::Sense::click());
    hover_own(&resp);
    let hov = resp.hovered();
    let q = grow(skew_quad(r, -12.0).to_vec(), hov && kind != Btn::Dashed);
    let fg = match kind {
        Btn::Filled => {
            p.add(Shape::convex_polygon(shift(&q, l.v(4.0, 4.0)), G3, Stroke::NONE));
            p.add(Shape::convex_polygon(q.clone(), B, Stroke::NONE));
            N
        }
        Btn::Outline => {
            p.add(Shape::convex_polygon(q.clone(), Color32::TRANSPARENT, l.stroke(2.0, B)));
            B
        }
        Btn::Dashed => {
            if hov {
                p.add(Shape::convex_polygon(q.clone(), B, Stroke::NONE));
                N
            } else {
                p.add(Shape::dashed_line(&[q[0], q[1], q[2], q[3], q[0]], l.stroke(2.0, G4), l.s(6.0), l.s(4.0)));
                G5
            }
        }
    };
    let g = galley(p, l, label, bc(), px, 0.0, fg);
    p.galley(r.center() - g.size() / 2.0, g, fg);
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (resp, w)
}

/// Chip de opción (`.op` / `.num i`): elegido = blanco.
#[allow(clippy::too_many_arguments)]
fn op(ui: &egui::Ui, p: &Painter, l: &Lienzo, x: f32, y: f32, label: &str, on: bool, px: f32, min_w: f32, id: impl std::hash::Hash + std::fmt::Debug, enabled: bool) -> (bool, f32) {
    let g = galley(p, l, label, bc(), px, 0.0, N);
    let w = (g.size().x / l.scale + 20.0).max(min_w);
    let h = px * 1.15 + 4.0;
    let r = l.r(x, y, w, h);
    let resp = ui.interact(r, ui.id().with(("zwop", id)), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    hover_own(&resp);
    let hov = enabled && resp.hovered();
    let q = skew_quad(r, -12.0).to_vec();
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let fg = if on {
        p.add(Shape::convex_polygon(q, dim(B), Stroke::NONE));
        N
    } else {
        p.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, dim(if hov { B } else { G3 }))));
        dim(if hov { B } else { G5 })
    };
    let g = galley(p, l, label, bc(), px, 0.0, fg);
    p.galley(r.center() - g.size() / 2.0, g, fg);
    if hov {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    (enabled && resp.clicked(), w)
}

/// Interruptor `.sw` (44×20).
fn sw(p: &Painter, l: &Lienzo, x: f32, y: f32, on: bool, hov: bool) {
    let r = l.r(x, y, 44.0, 20.0);
    let c = if on || hov { B } else { G4 };
    p.rect_stroke(r, 0.0, l.stroke(2.0, c), egui::StrokeKind::Inside);
    let k = if on { l.r(x + 19.0, y + 5.0, 20.0, 10.0) } else { l.r(x + 5.0, y + 5.0, 20.0, 10.0) };
    p.rect_filled(k, 0.0, c);
}

fn letter(s: &str) -> String {
    s.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

/// Avatar redondo: foto si la hay; si no, la inicial.
#[allow(clippy::too_many_arguments)]
pub(super) fn avatar(p: &Painter, l: &Lienzo, c: Pos2, d: f32, name: &str, tex: Option<&egui::TextureHandle>, bg: Color32, fg: Color32, px: f32) {
    let rad = l.s(d / 2.0);
    if let Some(t) = tex {
        // (foto recortada en círculo: abanico de triángulos con la textura)
        let mut mesh = egui::Mesh::with_texture(t.id());
        mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: pos2(0.5, 0.5), color: Color32::WHITE });
        let n = 48;
        for i in 0..=n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let (sn, cs) = a.sin_cos();
            mesh.vertices.push(egui::epaint::Vertex { pos: c + egui::vec2(cs, sn) * rad, uv: pos2(0.5 + cs * 0.5, 0.5 + sn * 0.5), color: Color32::WHITE });
        }
        for i in 0..n as u32 {
            mesh.add_triangle(0, i + 1, i + 2);
        }
        p.add(Shape::mesh(mesh));
        p.circle_stroke(c, rad, l.stroke(3.0, bg));
    } else {
        p.circle_filled(c, rad, bg);
        let g = galley(p, l, &letter(name), bc(), px, 0.0, fg);
        p.galley(c - g.size() / 2.0, g, fg);
    }
}

impl Salon {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo_zw", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self {
            enter: Instant::now(),
            logo,
            modal: None,
            code_opts: CodeOpts::default(),
            code_hidden: false,
            muted_me: Default::default(),
            ready: false,
            chat_n: None,
            chat_at: None,
            pl_in: Default::default(),
            req_n: 0,
            vote_in: None,
            vote_out: None,
            last_vote_seen: None,
            cast: None,
            sys: Vec::new(),
            sys_n: 0,
            vote_y: 300.0,
        }
    }

    /// Abre el selector de juego (JUGAR sin juego elegido).
    pub fn open_games(&mut self) {
        self.modal = Some(Modal::Games { at: Instant::now(), sel: 0 });
        sfx::play("abrir");
    }

    pub fn modal_open(&self) -> bool {
        self.modal.is_some()
    }

    /// Acciones de la ficha: (texto, nota, peligrosa, acción). `None` = separador.
    fn ficha_items(d: &Data, p: &Pl) -> Vec<Option<(String, String, bool, Action)>> {
        let mut v = Vec::new();
        let it = |a: String, b: String, pel: bool, act: Action| Some((a, b, pel, act));
        if p.me {
            v.push(it(tx("VER MI PERFIL", "VIEW MY PROFILE"), String::new(), false, Action::Profile(p.user.clone())));
            if d.creator && !d.admin {
                v.push(it(tx("VOLVER A SER ADMIN", "BE ADMIN AGAIN"), String::new(), false, Action::Room(RoomCmd::Admin { id: p.id })));
            }
            if !d.admin {
                if p.spectator {
                    v.push(it(tx("QUIERO JUGAR", "I WANT TO PLAY"), tx("EL ADMIN DECIDE", "THE ADMIN DECIDES"), false, Action::Room(RoomCmd::WantPlay)));
                } else {
                    if !p.keyboard {
                        v.push(it(tx("PEDIR EL TECLADO", "ASK FOR THE KEYBOARD"), tx("EL ADMIN DECIDE", "THE ADMIN DECIDES"), false, Action::Room(RoomCmd::RequestKeyboard)));
                    }
                    v.push(it(tx("PASAR A ESPECTADOR", "BECOME A SPECTATOR"), tx("DEJAS TU PLAZA", "YOU LEAVE YOUR SLOT"), false, Action::Room(RoomCmd::Role { id: p.id, spectator: true })));
                }
                v.push(it(tx("MIS CONTROLES", "MY CONTROLS"), String::new(), false, Action::Controls));
            }
            return v;
        }
        v.push(it(tx("VER PERFIL", "VIEW PROFILE"), String::new(), false, Action::Profile(p.user.clone())));
        if d.admin {
            if !p.keyboard {
                v.push(it(tx("DAR EL TECLADO", "GIVE THE KEYBOARD"), tx("SOLO UNO A LA VEZ", "ONE AT A TIME"), false, Action::Room(RoomCmd::Keyboard { id: p.id })));
            } else if let Some(me) = d.players.iter().find(|q| q.me) {
                // (quitárselo = que vuelva al admin)
                v.push(it(tx("QUITAR EL TECLADO", "TAKE THE KEYBOARD AWAY"), tx("VUELVE A TI", "IT COMES BACK TO YOU"), false, Action::Room(RoomCmd::Keyboard { id: me.id })));
            }
            if !p.admin {
                v.push(it(tx("HACER ADMIN", "MAKE ADMIN"), String::new(), false, Action::Room(RoomCmd::Admin { id: p.id })));
            }
            if p.kickable {
                v.push(it(if p.spectator { tx("PASAR A JUGADOR", "MAKE PLAYER") } else { tx("PASAR A ESPECTADOR", "MAKE SPECTATOR") }, String::new(), false, Action::Room(RoomCmd::Role { id: p.id, spectator: !p.spectator })));
            }
            v.push(it(if p.muted { tx("QUITAR SILENCIO", "UNMUTE") } else { tx("SILENCIAR EN EL CHAT", "MUTE IN CHAT") }, String::new(), false, Action::Room(RoomCmd::Mute { id: p.id, on: !p.muted })));
            if p.kickable {
                v.push(None);
                v.push(it(tx("EXPULSAR", "KICK"), tx("PUEDE VOLVER", "CAN COME BACK"), true, Action::Room(RoomCmd::Kick { id: p.id })));
                v.push(it(tx("BLOQUEAR", "BLOCK"), tx("NO PUEDE VOLVER", "CAN'T COME BACK"), true, Action::Room(RoomCmd::Ban { id: p.id })));
            }
            return v;
        }
        // (silenciar para mí: lo guarda la pantalla; la acción es solo para cerrar la ficha)
        v.push(it(tx("SILENCIAR PARA MÍ", "MUTE FOR ME"), String::new(), false, Action::Chat(format!("\u{0}mute:{}", if p.user.is_empty() { &p.name } else { &p.user }))));
        let me_plays = d.players.iter().any(|q| q.me && !q.spectator);
        if !p.admin && p.kickable && !p.spectator && me_plays && d.vote.is_none() {
            let voters = d.players.iter().filter(|q| !q.spectator).count();
            v.push(None);
            v.push(it(tx("VOTAR PARA ECHAR", "VOTE TO KICK"), tx(&format!("{} DE {voters} VOTOS", voters / 2 + 1), &format!("{} OF {voters} VOTES", voters / 2 + 1)), true, Action::Room(RoomCmd::StartVote { vote: VoteKind::Kick { id: p.id, name: p.name.clone() } })));
        }
        v
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, mut d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act: Option<Action> = None;
        sfx::keys(&ctx);
        let now = Instant::now();
        let typing = ctx.text_edit_focused();
        if d.solo && !matches!(self.modal, Some(Modal::Games { .. })) {
            self.modal = Some(Modal::Games { at: now, sel: 0 });
        }
        if !d.admin && self.ready != d.players.iter().any(|q| q.me && q.ready) {
            self.ready = d.players.iter().any(|q| q.me && q.ready);
        }

        // ---- teclas
        if input && !typing {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if self.modal.is_none() {
                // (sin atajos de letras en la sala: lo pidió el usuario; Enter y Esc se quedan)
                if k(Key::Enter) {
                    if d.admin {
                        act = Some(Action::Play);
                    } else {
                        self.ready = !self.ready;
                        act = Some(Action::Ready(self.ready));
                    }
                }
                if k(Key::Escape) {
                    act = Some(Action::End);
                }
            } else if k(Key::Escape) {
                self.modal = None;
                sfx::play("volver");
                if d.solo {
                    act = Some(Action::End);
                }
            }
        }

        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        app.rect_filled(app_rect(&l), 0.0, N);
        // fondo: rayas a la izquierda (−55°) y la diagonal
        {
            let clip = [l.p(60.0, 50.0), l.p(60.0 + 828.0, 50.0), l.p(60.0 + 684.0, 1030.0), l.p(60.0, 1030.0)];
            let col = Color32::from_white_alpha(5);
            let dir = egui::vec2((55.0f32).to_radians().cos(), -(55.0f32).to_radians().sin());
            let perp = egui::vec2(dir.y, -dir.x);
            // bandas de 16 px cada 32 px, recortadas al trapecio
            let n = 80;
            for i in -n..n {
                let o = i as f32 * 32.0;
                let a0 = pos2(60.0, 1030.0) + perp * o;
                let a1 = a0 + perp * 16.0;
                let band = [a0 - dir * 3000.0, a0 + dir * 3000.0, a1 + dir * 3000.0, a1 - dir * 3000.0];
                if let Some(poly) = clip_convex(&band.map(|v| v), &clip.map(|v| l.inv(v))) {
                    geom::fill(&app, &poly.iter().map(|v| l.p(v.x, v.y)).collect::<Vec<_>>(), col);
                }
            }
            app.line_segment([l.p(850.0, 50.0), l.p(760.0, 1030.0)], l.stroke(3.0, G3));
        }

        let status = d.status.clone();
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let el = self.enter.elapsed().as_secs_f32();
        if el < 1.5 {
            ctx.request_repaint();
        }

        // ---- título SALA, estado y crono
        heavy_bc(&app, &l, 106.0, 120.0, "SALA", 120.0);
        let st = if d.admin && d.creator { tx("ABIERTA", "OPEN") } else { tx(&format!("DE {}", d.admin_name.to_uppercase()), &format!("{}'S", d.admin_name.to_uppercase())) };
        let gs = galley(&app, &l, &st, bc(), 22.0, 0.0, N);
        let sw_ = gs.size().x / l.scale + 28.0;
        let sr = l.r(110.0, 258.0, sw_, 28.0);
        let sq = skew_quad(sr, -12.0).to_vec();
        app.add(Shape::convex_polygon(shift(&sq, l.v(5.0, 5.0)), G3, Stroke::NONE));
        app.add(Shape::convex_polygon(sq, B, Stroke::NONE));
        app.galley(sr.center() - gs.size() / 2.0, gs, N);
        let blink = (el * 2.0) as i32 % 2 == 0 || reduce_motion();
        let cx0 = 110.0 + sw_ + 16.0;
        app.circle_filled(l.p(cx0 + 5.0, 272.0), l.s(5.0), if blink { B } else { B.gamma_multiply(0.15) });
        let s = d.since_secs;
        let crono = if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) };
        text(&app, &l, cx0 + 18.0, 272.0, Align2::LEFT_CENTER, &crono, mono(), 20.0, 3.0, B);
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        // ---- juego de la sala
        {
            let q = rot_rect(&l, 106.0, 337.0, 96.0, 128.0, -4.0);
            geom::fill(&app, &shift(&q, l.v(6.0, 6.0)), G3);
            if let Some(t) = &d.game_tex {
                image_quad(&app, t.id(), [q[0], q[1], q[2], q[3]], Color32::WHITE);
            } else {
                geom::fill(&app, &q, Color32::from_rgb(0x1E, 0x1E, 0x22));
            }
            outline(&app, &q, l.s(4.0), B);
            let x = 224.0;
            text(&app, &l, x, 351.0, Align2::LEFT_CENTER, &tx("// JUEGO DE LA SALA", "// ROOM GAME"), mono(), 13.0, 3.0, G4);
            let name = if d.game.is_empty() { tx("SIN ELEGIR", "NOT CHOSEN") } else { d.game.to_uppercase() };
            heavy(&app, &l, x, 362.0, Align2::LEFT_TOP, &name, 40.0, B);
            text(&app, &l, x, 413.0, Align2::LEFT_CENTER, &tx(&format!("EN {} · {} JUGADORES MÁX.", d.pc.to_uppercase(), d.max), &format!("ON {} · {} PLAYERS MAX.", d.pc.to_uppercase(), d.max)), mono(), 14.0, 2.0, G5);
            if d.admin {
                let (r, _) = btn(ui, &app, &l, x, 433.0, &tx("CAMBIAR JUEGO", "CHANGE GAME"), Btn::Outline, 20.0, "game");
                if r.clicked() && self.modal.is_none() {
                    self.modal = Some(Modal::Games { at: now, sel: 0 });
                    sfx::play("abrir");
                }
            } else {
                text(&app, &l, x, 448.0, Align2::LEFT_CENTER, &tx("SOLO EL ADMIN CAMBIA EL JUEGO", "ONLY THE ADMIN CHANGES THE GAME"), mono(), 13.0, 4.0, G4);
            }
        }

        // ---- plazas J1-J8: dos columnas de cuatro (J1-J4 a la izquierda, J5-J8 a la derecha), todas
        // iguales; las que pasan del máximo, apagadas («CERRADA»)
        let n_players = d.players.iter().filter(|q| !q.spectator).count();
        heavy_bc(&app, &l, 110.0, 497.0, &tx("JUGADORES", "PLAYERS"), 30.0);
        text(&app, &l, 806.0, 519.0, Align2::RIGHT_CENTER, &format!("{} / {}", n_players, d.max), mono(), 13.0, 4.0, G4);
        let max = d.max.clamp(1, 8) as usize;
        let mut ficha_click: Option<(u32, Pos2)> = None;
        const SW: f32 = 339.0;
        const SH: f32 = 58.0;
        for i in 0..8usize {
            let (x0, y) = (106.0 + (i / 4) as f32 * (SW + 22.0), 540.0 + (i % 4) as f32 * 66.0);
            let r = l.r(x0, y, SW, SH);
            let cy = y + SH / 2.0;
            let closed = i >= max;
            let pl = if closed { None } else { d.players.iter().find(|q| !q.spectator && q.slot as usize == i + 1) };
            let resp = ui.interact(r, ui.id().with(("zwpl", i)), if closed { egui::Sense::hover() } else { egui::Sense::click() });
            hover_own(&resp);
            let hov = resp.hovered() && self.modal.is_none() && !closed;
            if hov {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            // etiqueta del número (rellena si hay alguien; discontinua si no)
            let jn = |p: &Painter, ox: f32, filled: bool, a: f32| {
                let jr = l.r(ox + 12.0, cy - 15.0, 44.0, 30.0);
                let q = skew_quad(jr, -12.0).to_vec();
                if filled {
                    p.add(Shape::convex_polygon(q, B.gamma_multiply(a), Stroke::NONE));
                } else {
                    p.add(Shape::dashed_line(&[q[0], q[1], q[2], q[3], q[0]], l.stroke(2.0, G3.gamma_multiply(a)), l.s(4.0), l.s(3.0)));
                }
                let g = galley(p, &l, &format!("J{}", i + 1), bc(), 22.0, 0.0, if filled { N } else { G4 }.gamma_multiply(a));
                p.galley(jr.center() - g.size() / 2.0, g, N);
            };
            match pl {
                Some(pl) => {
                    let t_in = *self.pl_in.entry(pl.id).or_insert(now);
                    let k = if reduce_motion() { 1.0 } else { ease(((t_in.elapsed().as_secs_f32() - i as f32 * 0.08 * (el < 1.0) as i32 as f32) / 0.6).clamp(0.0, 1.0)) };
                    if k < 1.0 {
                        ctx.request_repaint();
                    }
                    // entrada: rotateX(80°) → plana (se aplasta en vertical)
                    let sy = 0.17 + 0.83 * k;
                    let dx = if hov { 5.0 } else { 0.0 };
                    let rr = Rect::from_center_size(r.center() + l.v(dx, 0.0), egui::vec2(r.width(), r.height() * sy));
                    let q = skew_quad(rr, -10.0).to_vec();
                    let a = 0.2 + 0.8 * k;
                    if hov {
                        app.add(Shape::convex_polygon(shift(&q, l.v(6.0, 6.0)), G3.gamma_multiply(a), Stroke::NONE));
                    }
                    app.add(Shape::convex_polygon(q.clone(), D2.gamma_multiply(a), Stroke::NONE));
                    let oc = if hov || pl.me && !d.admin { B } else { G3 };
                    app.add(Shape::closed_line(q, l.stroke(3.0, oc.gamma_multiply(a))));
                    if k > 0.5 {
                        let ox = x0 + dx;
                        jn(&app, ox, true, 1.0);
                        avatar(&app, &l, l.p(ox + 88.0, cy), 40.0, &pl.name, pl.avatar.as_ref(), B, N, 24.0);
                        // insignias a la derecha (el mando o el teclado van en la línea de abajo)
                        let mut badges: Vec<(String, bool)> = Vec::new();
                        if pl.admin {
                            badges.push(("ADMIN".into(), true));
                        }
                        if pl.ready {
                            badges.push((tx("LISTO", "READY"), false));
                        }
                        let mut bx = ox + SW - 14.0;
                        for (lab, filled) in badges.iter().rev() {
                            let g = galley(&app, &l, lab, bc(), 13.0, 0.0, N);
                            let w = g.size().x / l.scale + 10.0;
                            bx -= w;
                            let br = l.r(bx, cy - 18.0, w, 18.0);
                            if *filled {
                                app.rect_filled(br, 0.0, B);
                                app.galley(br.center() - g.size() / 2.0, g, N);
                            } else {
                                app.rect_stroke(br, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
                                let g = galley(&app, &l, lab, bc(), 13.0, 0.0, G5);
                                app.galley(br.center() - g.size() / 2.0, g, G5);
                            }
                            bx -= 4.0;
                        }
                        // nombre (hasta las insignias) y subtítulo (hasta el borde)
                        let tc = app.with_clip_rect(Rect::from_min_max(l.p(ox + 114.0, cy - 26.0), l.p(bx - 6.0, cy + 2.0)).intersect(app.clip_rect()));
                        text(&tc, &l, ox + 116.0, cy - 8.0, Align2::LEFT_CENTER, &pl.name.to_uppercase(), bc(), 21.0, 0.0, B);
                        let sc = app.with_clip_rect(Rect::from_min_max(l.p(ox + 114.0, cy + 2.0), l.p(ox + SW - 16.0, cy + 24.0)).intersect(app.clip_rect()));
                        text(&sc, &l, ox + 116.0, cy + 12.0, Align2::LEFT_CENTER, &pl.sub.to_uppercase(), mono(), 11.0, 1.5, G5);
                    }
                    if resp.clicked() && self.modal.is_none() {
                        ficha_click = Some((pl.id, l.p(806.0 - 60.0, y - 20.0)));
                    }
                }
                None => {
                    let a = if closed { 0.35 } else { 1.0 };
                    let q = skew_quad(r, -10.0).to_vec();
                    let c = if hov { B } else { G3 };
                    app.add(Shape::dashed_line(&[q[0], q[1], q[2], q[3], q[0]], l.stroke(3.0, c.gamma_multiply(a)), l.s(8.0), l.s(6.0)));
                    jn(&app, x0, false, a);
                    let lab = if closed {
                        tx("CERRADA", "CLOSED")
                    } else if d.can_invite {
                        tx("+ INVITAR", "+ INVITE")
                    } else {
                        String::new()
                    };
                    text(&app, &l, x0 + 70.0, cy, Align2::LEFT_CENTER, &lab, bc(), 18.0, 0.0, if hov { B } else { G4.gamma_multiply(a) });
                    if resp.clicked() && self.modal.is_none() && d.can_invite && !closed {
                        self.modal = Some(Modal::Invite { spectator: false, tab: 0, sel: Vec::new(), at: now });
                        sfx::play("abrir");
                    }
                }
            }
        }
        // aviso (solo si hay mandos PS4 de más): el juego puede admitir solo 4
        if d.ps4_extra > 0 {
            let n = d.ps4_extra;
            let game = if d.game.is_empty() { tx("EL JUEGO", "THE GAME") } else { d.game.to_uppercase() };
            let js = if n > 1 { format!("J5-J{}", 4 + n) } else { "J5".to_string() };
            let msg = if n > 1 {
                tx(&format!("HAY {n} MANDOS PS4 DE MÁS · {game} SOLO ADMITE 4 · {js} PUEDE QUE NO RESPONDAN"), &format!("{n} EXTRA PS4 CONTROLLERS · {game} ONLY SUPPORTS 4 · {js} MAY NOT RESPOND"))
            } else {
                tx(&format!("HAY 1 MANDO PS4 DE MÁS · {game} SOLO ADMITE 4 · J5 PUEDE QUE NO RESPONDA"), &format!("1 EXTRA PS4 CONTROLLER · {game} ONLY SUPPORTS 4 · J5 MAY NOT RESPOND"))
            };
            let c = l.p(122.0, 838.0);
            let rb: Vec<Pos2> = [(0.0, -11.5), (11.5, 0.0), (0.0, 11.5), (-11.5, 0.0)].iter().map(|(dx, dy)| c + l.v(*dx, *dy)).collect();
            app.add(Shape::convex_polygon(rb, B, Stroke::NONE));
            let g = galley(&app, &l, "!", bc(), 13.0, 0.0, N);
            app.galley(c - g.size() / 2.0, g, N);
            let tc = app.with_clip_rect(l.r(106.0, 820.0, 714.0, 36.0).intersect(app.clip_rect()));
            text(&tc, &l, 142.0, 838.0, Align2::LEFT_CENTER, &msg, mono(), 12.0, 1.0, B);
        }
        // espectadores
        {
            let specs: Vec<&Pl> = d.players.iter().filter(|q| q.spectator).collect();
            let y = 885.0;
            let r = text(&app, &l, 110.0, y, Align2::LEFT_CENTER, &tx(&format!("MIRANDO {}/{}", specs.len(), d.max_spec), &format!("WATCHING {}/{}", specs.len(), d.max_spec)), mono(), 13.0, 4.0, G4);
            let mut x = l.inv(r.right_center()).x + 14.0;
            for (i, sp) in specs.iter().enumerate() {
                let c = l.p(x + 20.0, y);
                let rr = Rect::from_center_size(c, l.v(40.0, 40.0));
                let resp = ui.interact(rr, ui.id().with(("zwsp", i)), egui::Sense::click());
                hover_own(&resp);
                let col = if resp.hovered() { B } else { G5 };
                app.circle_stroke(c, l.s(18.5), l.stroke(3.0, col));
                let g = galley(&app, &l, &letter(&sp.name), bc(), 22.0, 0.0, col);
                app.galley(c - g.size() / 2.0, g, col);
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && self.modal.is_none() {
                    ficha_click = Some((sp.id, l.p(x + 40.0, y - 20.0)));
                }
                x += 50.0;
            }
            if d.can_invite {
                let c = l.p(x + 20.0, y);
                let rr = Rect::from_center_size(c, l.v(40.0, 40.0));
                let resp = ui.interact(rr, ui.id().with("zwspadd"), egui::Sense::click());
                hover_own(&resp);
                let col = if resp.hovered() { B } else { G4 };
                let pts: Vec<Pos2> = (0..=40).map(|k| c + egui::vec2((k as f32 / 40.0 * std::f32::consts::TAU).cos(), (k as f32 / 40.0 * std::f32::consts::TAU).sin()) * l.s(19.0)).collect();
                app.add(Shape::dashed_line(&pts, l.stroke(2.0, col), l.s(4.0), l.s(4.0)));
                let g = galley(&app, &l, "+", bc(), 22.0, 0.0, col);
                app.galley(c - g.size() / 2.0, g, col);
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && self.modal.is_none() {
                    self.modal = Some(Modal::Invite { spectator: true, tab: 0, sel: Vec::new(), at: now });
                    sfx::play("abrir");
                }
            }
        }
        if let Some((id, anchor)) = ficha_click {
            self.modal = Some(Modal::Ficha { id, anchor, at: now });
            sfx::play("abrir");
        }

        // ---- chat
        self.chat(ui, &app, &l, &mut d, &mut act, input);

        // ---- derecha
        let mut y = 146.0;
        let (x0, x1) = (1384.0, 1824.0);
        let header = |p: &Painter, y: f32, t: &str, sub: &str| {
            heavy_bc(p, &l, x0, y + 6.0, t, 24.0);
            text(p, &l, x1, y + 22.0, Align2::RIGHT_CENTER, sub, mono(), 13.0, 4.0, G4);
            p.line_segment([l.p(x0, y + 39.0), l.p(x1, y + 39.0)], l.stroke(2.0, G3));
        };
        if d.admin {
            header(&app, y, &tx("PETICIONES", "REQUESTS"), &d.reqs.len().to_string());
            y += 51.0;
            if d.reqs.len() > self.req_n {
                sfx::play("aviso");
            }
            self.req_n = d.reqs.len();
            if d.reqs.is_empty() {
                text(&app, &l, x0 + 4.0, y + 14.0, Align2::LEFT_CENTER, &tx("NADIE ESPERA PARA ENTRAR", "NOBODY IS WAITING"), mono(), 12.0, 3.0, G4);
                y += 34.0;
            }
            for (i, rq) in d.reqs.iter().take(3).enumerate() {
                let r = l.r(x0, y, 440.0, 56.0);
                app.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), D2, Stroke::NONE));
                let cy = y + 28.0;
                app.circle_filled(l.p(x0 + 30.0, cy), l.s(18.0), G5);
                let g = galley(&app, &l, &letter(&rq.name), bc(), 20.0, 0.0, N);
                app.galley(l.p(x0 + 30.0, cy) - g.size() / 2.0, g, N);
                text(&app, &l, x0 + 60.0, cy - 7.0, Align2::LEFT_CENTER, &rq.name.to_uppercase(), bc(), 19.0, 0.0, B);
                text(&app, &l, x0 + 60.0, cy + 12.0, Align2::LEFT_CENTER, &rq.sub.to_uppercase(), mono(), 11.0, 2.0, G5);
                let (rn, wn) = {
                    let g = galley(&app, &l, "NO", bc(), 15.0, 0.0, G5);
                    let w = g.size().x / l.scale + 22.0;
                    let rr = l.r(x0 + 428.0 - w, cy - 12.0, w, 24.0);
                    let resp = ui.interact(rr, ui.id().with(("zwno", i)), egui::Sense::click());
                    hover_own(&resp);
                    let c = if resp.hovered() { B } else { G4 };
                    app.rect_stroke(rr, 0.0, l.stroke(2.0, c), egui::StrokeKind::Inside);
                    app.galley(rr.center() - g.size() / 2.0, g, if resp.hovered() { B } else { G5 });
                    (resp, w)
                };
                let g = galley(&app, &l, &tx("DEJAR ENTRAR", "LET IN"), bc(), 15.0, 0.0, N);
                let w = g.size().x / l.scale + 18.0;
                let rr = l.r(x0 + 428.0 - wn - 10.0 - w, cy - 12.0, w, 24.0);
                let ry = ui.interact(rr, ui.id().with(("zwok", i)), egui::Sense::click());
                hover_own(&ry);
                app.rect_filled(if ry.hovered() { rr.expand(l.s(2.0)) } else { rr }, 0.0, B);
                app.galley(rr.center() - g.size() / 2.0, g, N);
                if ry.hovered() || rn.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if self.modal.is_none() {
                    if ry.clicked() {
                        act = Some(Action::Room(rq.yes.clone()));
                        sfx::play("confirmar");
                    }
                    if rn.clicked() {
                        act = Some(Action::Room(rq.no.clone()));
                        sfx::play("volver");
                    }
                }
                y += 64.0;
            }
            y += 14.0;
        }
        if d.can_invite {
            header(&app, y, &tx("INVITAR", "INVITE"), &tx("AMIGOS O GRUPOS", "FRIENDS OR GROUPS"));
            y += 51.0;
            let (r1, w1) = btn(ui, &app, &l, x0, y, &tx("+ INVITAR", "+ INVITE"), Btn::Filled, 24.0, "inv");
            let (r2, _) = btn(ui, &app, &l, x0 + w1 + 8.0, y + 2.0, &tx("COMO ESPECTADOR", "AS SPECTATOR"), Btn::Outline, 20.0, "invesp");
            if self.modal.is_none() && (r1.clicked() || r2.clicked()) {
                self.modal = Some(Modal::Invite { spectator: r2.clicked(), tab: 0, sel: Vec::new(), at: now });
                sfx::play("abrir");
            }
            y += 58.0;
        }
        if d.creator && d.admin {
            header(&app, y, &tx("CÓDIGO", "CODE"), &tx("PARA QUIEN NO ES AMIGO", "FOR NON-FRIENDS"));
            y += 51.0;
            self.code_box(ui, &app, &l, y, &d, &mut act);
            y += 182.0;
        }
        // opciones
        {
            let sub = if d.admin { tx("SOLO ADMIN", "ADMIN ONLY") } else { tx("LAS CAMBIA EL ADMIN", "SET BY THE ADMIN") };
            header(&app, y, &tx("OPCIONES", "OPTIONS"), &sub);
            y += 51.0;
            let dim = if d.admin { 1.0 } else { 0.45 };
            let pp = app.clone();
            let rows: [(String, usize); 5] = [(tx("Máximo de jugadores", "Max players"), 0), (tx("Máximo mirando", "Max watching"), 1), (tx("Pueden cambiar de juego", "Can change game"), 2), (tx("Pueden invitar", "Can invite"), 3), (tx("Bloquear mandos", "Lock controllers"), 4)];
            for (lab, k) in rows {
                let r = l.r(x0 + 4.0, y, 436.0, 34.0);
                let resp = ui.interact(r, ui.id().with(("zwopt", k)), if d.admin { egui::Sense::click() } else { egui::Sense::hover() });
                hover_own(&resp);
                let hov = d.admin && resp.hovered() && self.modal.is_none();
                if hov {
                    pp.rect_filled(r, 0.0, D2);
                    pp.rect_filled(l.r(x0 + 4.0, y, 4.0, 34.0), 0.0, B);
                }
                text(&pp, &l, x0 + 14.0, y + 17.0, Align2::LEFT_CENTER, &lab, bcb(), 17.0, 0.0, B.gamma_multiply(dim));
                match k {
                    0 | 1 => {
                        let opts: Vec<u8> = if k == 0 { (1..=8).collect() } else { vec![0, 2, 4, 8] };
                        let cur = if k == 0 { d.max } else { d.max_spec };
                        let mut xx = x0 + 430.0 - opts.len() as f32 * 30.0;
                        for o in opts {
                            let (c, w) = op(ui, &pp, &l, xx, y + 6.0, &o.to_string(), o == cur, 15.0, 22.0, ("zwnum", k, o), d.admin && self.modal.is_none());
                            if c {
                                sfx::play("mover");
                                act = Some(Action::Room(if k == 0 { RoomCmd::Max { max: o } } else { RoomCmd::MaxSpectators { max: o } }));
                            }
                            xx += w + 8.0;
                        }
                    }
                    _ => {
                        let on = match k {
                            2 => d.guests_launch,
                            3 => d.others_invite,
                            _ => d.pads_locked,
                        };
                        if d.admin {
                            sw(&pp, &l, x0 + 382.0, y + 7.0, on, hov);
                        } else {
                            let r = l.r(x0 + 382.0, y + 7.0, 44.0, 20.0);
                            let c = if on { B } else { G4 }.gamma_multiply(0.45);
                            pp.rect_stroke(r, 0.0, l.stroke(2.0, c), egui::StrokeKind::Inside);
                            pp.rect_filled(if on { l.r(x0 + 401.0, y + 12.0, 20.0, 10.0) } else { l.r(x0 + 387.0, y + 12.0, 20.0, 10.0) }, 0.0, c);
                        }
                        if hov {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if d.admin && resp.clicked() && self.modal.is_none() {
                            sfx::play("interruptor");
                            act = Some(Action::Room(match k {
                                2 => RoomCmd::GuestsLaunch { on: !on },
                                3 => RoomCmd::OthersInvite { on: !on },
                                _ => RoomCmd::LockPads { on: !on },
                            }));
                        }
                    }
                }
                y += 37.5;
            }
            self.vote_y = if d.admin { 300.0 } else { y + 24.0 };
        }

        // ---- pie
        {
            let (lab, small) = if d.admin { ("JUGAR".to_string(), "[ENTER]".to_string()) } else if self.ready { (tx("¡LISTO!", "READY!"), tx("[ENTER] · ESPERANDO AL ADMIN", "[ENTER] · WAITING FOR THE ADMIN")) } else { (tx("ESTOY LISTO", "I'M READY"), tx("[ENTER] · EMPIEZA EL ADMIN", "[ENTER] · THE ADMIN STARTS")) };
            let g = galley(&app, &l, &lab, bc(), 44.0, 0.0, N);
            let gs = galley(&app, &l, &small, mono(), 16.0, 2.0, N);
            let w = (g.size().x + gs.size().x) / l.scale + 10.0 + 68.0;
            let r = l.r(108.0, 948.0, w, 56.0);
            let resp = ui.interact(r, ui.id().with("zwplay"), egui::Sense::click());
            hover_own(&resp);
            let hov = resp.hovered() && self.modal.is_none();
            let q = grow(skew_quad(r, -12.0).to_vec(), hov);
            let filled = d.admin || self.ready;
            if filled {
                app.add(Shape::convex_polygon(shift(&q, l.v(8.0, 8.0)), G5A, Stroke::NONE));
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(3.0, B)));
            }
            let fg = if filled { N } else { B };
            let g = galley(&app, &l, &lab, bc(), 44.0, 0.0, fg);
            let gs = galley(&app, &l, &small, mono(), 16.0, 2.0, fg);
            let x = r.left() + l.s(34.0);
            app.galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), fg);
            app.galley(pos2(x + g.size().x + l.s(10.0), r.center().y + l.s(6.0) - gs.size().y / 2.0), gs, fg);
            if hov {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && self.modal.is_none() && input {
                if d.admin {
                    act = Some(Action::Play);
                } else {
                    self.ready = !self.ready;
                    act = Some(Action::Ready(self.ready));
                }
            }
            let fin = if d.admin && d.creator { tx("TERMINAR SALA [ESC]", "END ROOM [ESC]") } else { tx("SALIR DE LA SALA [ESC]", "LEAVE THE ROOM [ESC]") };
            let (rf, _) = btn(ui, &app, &l, l.inv(r.right_top()).x + 12.0, 958.0, &fin, Btn::Outline, 22.0, "fin");
            if rf.clicked() && self.modal.is_none() && input {
                act = Some(Action::End);
            }
            if d.admin {
                let keys = if d.creator { tx("CLIC EN UNA PERSONA · OPCIONES   I · INVITAR   T · CHAT   C · COPIAR CÓDIGO", "CLICK A PERSON · OPTIONS   I · INVITE   T · CHAT   C · COPY CODE") } else { tx("CLIC EN UNA PERSONA · OPCIONES   I · INVITAR   T · CHAT", "CLICK A PERSON · OPTIONS   I · INVITE   T · CHAT") };
                text(&app, &l, 1824.0, 976.0, Align2::RIGHT_CENTER, &keys, mono(), 12.0, 2.0, G4);
            }
        }

        // ---- aviso suelto (errores de la sala)
        if let Some(n) = &d.notice {
            text(&app, &l, 1824.0, 1000.0, Align2::RIGHT_CENTER, &n.to_uppercase(), mono(), 12.0, 2.0, G5);
        }

        // ---- votación lateral
        self.vote_box(ui, &app, &l, &d, &mut act);

        // ---- modales
        if self.modal.is_some() {
            let a = match &self.modal {
                Some(Modal::Invite { at, .. }) | Some(Modal::Ficha { at, .. }) | Some(Modal::Games { at, .. }) | Some(Modal::Code { at, .. }) => ease((at.elapsed().as_secs_f32() / 0.25).clamp(0.0, 1.0)),
                None => 1.0,
            };
            if a < 1.0 {
                ctx.request_repaint();
            }
            let top = ui.painter().clone().with_layer_id(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("zw_modal"))).with_clip_rect(app_rect(&l));
            // («jugar solo»: la sala no se ve, solo la lista)
            top.rect_filled(app_rect(&l), 0.0, if d.solo { N } else { Color32::from_black_alpha((187.0 * a) as u8) });
            let close = self.modals(ui, &top, &l, &d, &mut act, input);
            // («jugar solo»: la sala no se ve; el aviso —p. ej. por qué no se abrió el juego— encima de la lista)
            if d.solo {
                if let Some(n) = &d.notice {
                    text(&top, &l, 1824.0, 1000.0, Align2::RIGHT_CENTER, &n.to_uppercase(), mono(), 12.0, 2.0, G5);
                }
            }
            if close {
                self.modal = None;
            }
        }

        // «silenciar para mí» (acción interna)
        if let Some(Action::Chat(m)) = &act {
            if let Some(name) = m.strip_prefix("\u{0}mute:") {
                if !self.muted_me.remove(name) {
                    self.muted_me.insert(name.to_string());
                }
                act = None;
            }
        }
        if !input {
            act = None;
        }
        act
    }

    /// Chat de la sala (zz3_ronda ?p=4): marco alto con decoración, mensajes seguidos agrupados
    /// con una sola foto y nombre, burbujas inclinadas y casilla que se marca al escribir.
    fn chat(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &mut Data, act: &mut Option<Action>, input: bool) {
        let ctx = ui.ctx().clone();
        let (cx, cy, w, h) = (846.0, 132.0, 500.0, 790.0);
        let q = rot_rect(l, cx, cy, w, h, -1.2);
        geom::fill(p, &shift(&q, l.v(14.0, 14.0)), G3);
        geom::fill(p, &q, D1);
        // decoración de fondo: rayas arriba a la izquierda, trama de puntos a la derecha y «CHAT» gigante
        {
            let deco = p.with_clip_rect(Rect::from_points(&q).intersect(p.clip_rect()));
            for k in 0..14 {
                let x0 = cx - 60.0 + k as f32 * 22.0;
                deco.line_segment([l.p(x0, cy + 230.0), l.p(x0 + 150.0, cy - 20.0)], l.stroke(8.0, Color32::from_white_alpha(5)));
            }
            for r in 0..16 {
                for c in 0..14 {
                    let fade = 1.0 - (r as f32 / 16.0 + (13 - c) as f32 / 28.0).min(1.0);
                    if fade > 0.05 {
                        deco.circle_filled(l.p(cx + w - 30.0 - c as f32 * 14.0, cy + 90.0 + r as f32 * 14.0), l.s(1.6), Color32::from_white_alpha((16.0 * fade) as u8));
                    }
                }
            }
            let g = galley(&deco, l, "CHAT", bc(), 220.0, 0.0, Color32::from_white_alpha(10));
            text_rot(&deco, l.p(cx + w - 60.0, cy + h - 250.0), g, -90.0, Color32::from_white_alpha(10));
        }
        outline(p, &q, l.s(4.0), B);
        heavy_bc(p, l, cx + 28.0, cy + 18.0, "CHAT", 34.0);
        let here = d.players.len();
        text(p, l, cx + w - 28.0, cy + 42.0, Align2::RIGHT_CENTER, &tx(&format!("// SOLO ESTA SALA · {here} AQUÍ"), &format!("// THIS ROOM ONLY · {here} HERE")), mono(), 12.0, 3.0, G4);
        p.line_segment([l.p(cx + 28.0, cy + 70.0), l.p(cx + w - 28.0, cy + 68.0)], l.stroke(2.0, G3));
        // mensajes nuevos: sonido y entrada
        if let Some(n) = self.chat_n {
            if d.chat.len() > n {
                self.chat_at = Some(Instant::now());
                if d.chat.last().is_some_and(|(f, _)| !f.is_empty() && *f != d.me_label) {
                    sfx::play_ex("msg_recibido", 0.0, 0.45);
                }
            }
        }
        self.chat_n = Some(d.chat.len());
        if self.sys.len() > self.sys_n {
            self.chat_at = Some(Instant::now());
        }
        self.sys_n = self.sys.len();
        let ct = self.chat_at.map(|t0| (t0.elapsed().as_secs_f32() / 0.35).clamp(0.0, 1.0)).unwrap_or(1.0);
        if ct < 1.0 {
            ctx.request_repaint();
        }
        let top = cy + 84.0;
        let bottom = cy + h - 96.0;
        let area = l.r(cx + 8.0, top, w - 16.0, bottom - top);
        let clip = p.with_clip_rect(area.intersect(p.clip_rect()));
        // grupos: mensajes seguidos de la misma persona (los del sistema van sueltos)
        let mine_sys: Vec<(String, String)> = self.sys.iter().map(|m| (String::new(), m.clone())).collect();
        let visible: Vec<&(String, String)> = d.chat.iter().filter(|(f, _)| !self.muted_me.iter().any(|u| f == u || f.starts_with(&format!("{u}-")) || f.starts_with(&format!("{u} (")))).chain(mine_sys.iter()).collect();
        let mut groups: Vec<(String, Vec<String>)> = Vec::new();
        for (from, msg) in &visible {
            match groups.last_mut() {
                Some((f, v)) if !from.is_empty() && from.as_str() != "Bridge;Gate" && f == from => v.push(msg.clone()),
                _ => groups.push((from.clone(), vec![msg.clone()])),
            }
        }
        let mut yb = bottom;
        for (gi, (from, msgs)) in groups.iter().rev().enumerate() {
            let k = if gi == 0 { ease(ct) } else { 1.0 };
            let off = 16.0 * (1.0 - k);
            // (los avisos de Bridge;Gate van como línea del sistema, sin foto)
            if from.is_empty() || from == "Bridge;Gate" {
                // (las largas —«INVITACIÓN ENVIADA A …» con varios nombres— en varias líneas dentro del
                // chat: antes salían en una sola, cortadas por los lados)
                let g = galley_wrap(&clip, l, &format!("— {} —", msgs[0].to_uppercase()), mono(), 13.0, 3.0, G4.gamma_multiply(k), w - 48.0, 3);
                yb -= 4.0 + g.size().y / l.scale;
                clip.galley(l.p(cx + w / 2.0, yb + off) - egui::vec2(g.size().x / 2.0, 0.0), g, G4);
                yb -= 16.0;
            } else {
                let mine = *from == d.me_label;
                let fg = if mine { B } else { N };
                let gals: Vec<_> = msgs.iter().map(|m| clip.layout_job(egui::text::LayoutJob::simple(m.clone(), l.font(inter(), 17.0), fg, l.s(360.0)))).collect();
                let hs: Vec<f32> = gals.iter().map(|g| g.size().y / l.scale + 14.0).collect();
                let body: f32 = hs.iter().sum::<f32>() + 6.0 * (hs.len() as f32 - 1.0);
                let gh = (30.0 + body).max(50.0);
                yb -= gh;
                let y0 = yb + off;
                let pl = d.players.iter().find(|p| p.name == *from || p.user == *from || (!p.user.is_empty() && from.starts_with(&p.user)));
                let tex = pl.and_then(|p| p.avatar.as_ref());
                // foto y nombre (una vez por grupo)
                let ax = if mine { cx + w - 24.0 - 23.0 } else { cx + 24.0 + 23.0 };
                avatar(&clip, l, l.p(ax, y0 + 23.0), 46.0, from, tex, B, N, 22.0);
                let nx = if mine { cx + w - 24.0 - 58.0 } else { cx + 24.0 + 58.0 };
                let who = if mine { tx("TÚ", "YOU") } else { pl.map(|p| p.name.as_str()).unwrap_or(from).to_uppercase() };
                text(&clip, l, nx, y0 + 12.0, if mine { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, &who, bc(), 21.0, 0.5, B.gamma_multiply(k));
                // burbujas apiladas
                let mut by = y0 + 30.0;
                for (g, bh) in gals.into_iter().zip(hs) {
                    let bw = g.size().x / l.scale + 28.0;
                    let bx = if mine { nx - bw } else { nx };
                    let r = l.r(bx, by, bw, bh);
                    let qb = skew_quad(r, -8.0).to_vec();
                    clip.add(Shape::convex_polygon(qb.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3.gamma_multiply(k), Stroke::NONE));
                    clip.add(Shape::convex_polygon(qb, if mine { N } else { B }.gamma_multiply(k), if mine { l.stroke(2.0, B.gamma_multiply(k)) } else { Stroke::NONE }));
                    clip.galley(l.p(bx + 14.0, by + 7.0), g, fg);
                    by += bh + 6.0;
                }
                yb -= 16.0;
            }
            if yb < top {
                break;
            }
        }
        // fundido de arriba
        let fade_h = (bottom - top) * 0.18;
        let mut mesh = egui::Mesh::default();
        let (t0, t1) = (l.p(cx + 6.0, top - 2.0), l.p(cx + w - 6.0, top + fade_h));
        mesh.colored_vertex(pos2(t0.x, t0.y), D1);
        mesh.colored_vertex(pos2(t1.x, t0.y), D1);
        mesh.colored_vertex(pos2(t1.x, t1.y), Color32::TRANSPARENT);
        mesh.colored_vertex(pos2(t0.x, t1.y), Color32::TRANSPARENT);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        clip.add(Shape::mesh(mesh));
        if visible.is_empty() {
            text(p, l, cx + w / 2.0, bottom - 40.0, Align2::CENTER_CENTER, &tx("— AÚN NO HAY MENSAJES —", "— NO MESSAGES YET —"), mono(), 13.0, 3.0, G4);
        }
        // casilla de escribir: misma inclinación que las burbujas; al pulsarla, borde blanco y sombra
        let focus = ctx.memory(|m| m.has_focus(egui::Id::new(("p5tf", "zw_chat"))));
        let fr = l.r(cx + 24.0, cy + h - 22.0 - 56.0, w - 48.0, 56.0);
        let qf = skew_quad(fr, -8.0).to_vec();
        if focus {
            p.add(Shape::convex_polygon(qf.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), G3, Stroke::NONE));
        }
        p.add(Shape::convex_polygon(qf, N, l.stroke(3.0, if focus { B } else { G3 })));
        let chip = galley(p, l, "ENTER", bc(), 16.0, 0.0, N);
        let cw = chip.size().x / l.scale + 20.0;
        let cr = l.r(cx + w - 24.0 - 16.0 - cw, fr.center().y / l.scale - 0.0, cw, 24.0);
        let cr = Rect::from_center_size(pos2(l.p(cx + w - 40.0 - cw / 2.0, 0.0).x, fr.center().y), cr.size());
        p.rect_filled(cr, 0.0, B);
        p.galley(cr.center() - chip.size() / 2.0, chip, N);
        text(p, l, cx + w - 52.0 - cw, l.inv(fr.center()).y, Align2::RIGHT_CENTER, "T", mono(), 15.0, 2.0, G5);
        let before = d.chat_input.chars().count();
        let te = egui::TextEdit::singleline(d.chat_input)
            .id(egui::Id::new(("p5tf", "zw_chat")))
            .frame(egui::Frame::NONE)
            .font(l.font(inter(), 17.0))
            .text_color(B)
            .char_limit(300)
            .vertical_align(egui::Align::Center)
            .hint_text(egui::RichText::new(tx("Escribe un mensaje…", "Write a message…")).color(G4).font(l.font(inter(), 17.0)));
        let ir = l.r(cx + 44.0, cy + h - 22.0 - 46.0, w - 150.0 - cw, 36.0);
        let resp = ui.put(ir, te.desired_width(ir.width()).min_size(ir.size()));
        if resp.changed() && d.chat_input.chars().count() > before {
            sfx::play("teclear");
        }
        if input && resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) && !d.chat_input.trim().is_empty() {
            *act = Some(Action::Chat(std::mem::take(d.chat_input).trim().to_string()));
            sfx::play_ex("msg_enviado", 0.0, 0.45);
            resp.request_focus();
        }
    }

    /// Caja del código: K7-3Q-9X, COPIAR, opciones (minutos, personas, contraseña, espectador) y caducidad.
    fn code_box(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, y: f32, d: &Data, act: &mut Option<Action>) {
        // (zz3 / sala_cod: no hay código hasta GENERAR; con ojo, COPIAR, OPCIONES en ventanita y BORRAR)
        let (x0, w, h) = (1383.0, 443.0, 160.0);
        let q = rot_rect(l, x0, y, w, h, -1.0);
        geom::fill(p, &q, D1);
        outline(p, &q, l.s(2.0), G3);
        let enabled = self.modal.is_none();
        match &d.code {
            None => {
                let lab = tx("GENERAR CÓDIGO", "CREATE CODE");
                let g = galley(p, l, &lab, bc(), 26.0, 0.0, N);
                let bw = g.size().x / l.scale + 52.0;
                let (rb, _) = btn(ui, p, l, x0 + (w - bw) / 2.0, y + 34.0, &lab, Btn::Filled, 26.0, "gencode");
                if rb.clicked() && enabled {
                    *act = Some(Action::NewCode(self.code_opts));
                    sfx::play("sello");
                }
                text(p, l, x0 + w / 2.0, y + 108.0, Align2::CENTER_CENTER, &tx("NO HAY CÓDIGO HASTA QUE LO CREES", "NO CODE UNTIL YOU CREATE ONE"), mono(), 12.0, 3.0, G4);
            }
            Some(c) => {
                if c.code.starts_with('-') {
                    text(p, l, x0 + 16.0, y + 40.0, Align2::LEFT_CENTER, &tx("NO SE PUDO CREAR", "COULDN'T CREATE IT"), mono(), 14.0, 2.0, G4);
                }
                let parts: Vec<String> = c.code.as_bytes().chunks(2).map(|b| String::from_utf8_lossy(b).to_string()).collect();
                let mut x = x0 + 16.0;
                for (i, part) in parts.iter().enumerate() {
                    if i > 0 {
                        text(p, l, x + 2.0, y + 44.0, Align2::LEFT_CENTER, "-", bc(), 30.0, 0.0, G4);
                        x += 20.0;
                    }
                    let r = l.r(x, y + 15.0, 62.0, 58.0);
                    let sq = skew_quad(r, -8.0).to_vec();
                    p.add(Shape::convex_polygon(sq.clone(), Color32::from_rgb(0x14, 0x14, 0x16), Stroke::NONE));
                    if self.code_hidden {
                        let sc = p.with_clip_rect(r.intersect(p.clip_rect()));
                        for k in 0..12 {
                            let xx = x - 50.0 + k as f32 * 9.0;
                            sc.line_segment([l.p(xx, y + 73.0), l.p(xx + 40.0, y + 15.0)], l.stroke(4.0, G3));
                        }
                    } else {
                        text(p, l, x + 31.0, y + 45.0, Align2::CENTER_CENTER, part, bc(), 38.0, 0.0, B);
                    }
                    p.add(Shape::closed_line(sq, l.stroke(3.0, B)));
                    x += 70.0;
                }
                // ojo
                let er = l.r(x0 + w - 62.0, y + 22.0, 44.0, 44.0);
                let eresp = ui.interact(er, ui.id().with("zw_ojo"), egui::Sense::click());
                hover_own(&eresp);
                let eq = skew_quad(er, -10.0).to_vec();
                p.add(Shape::convex_polygon(eq, if eresp.hovered() { D2 } else { Color32::TRANSPARENT }, l.stroke(2.0, B)));
                let ec = er.center();
                let eye: Vec<Pos2> = (0..=16).map(|i| {
                    let a = i as f32 / 16.0 * std::f32::consts::TAU;
                    ec + egui::vec2(a.cos() * l.s(13.0), a.sin() * l.s(7.0) * if a.sin() > 0.0 { 1.0 } else { 1.0 })
                }).collect();
                p.add(Shape::closed_line(eye, l.stroke(2.5, B)));
                p.circle_filled(ec, l.s(4.0), B);
                if self.code_hidden {
                    p.line_segment([ec + l.v(-14.0, 10.0), ec + l.v(14.0, -10.0)], l.stroke(2.5, B));
                }
                if eresp.clicked() && enabled {
                    self.code_hidden = !self.code_hidden;
                    sfx::play("interruptor");
                }
                // botones
                let (rc, wc) = op(ui, p, l, x0 + 16.0, y + 88.0, &tx("COPIAR", "COPY"), true, 17.0, 0.0, "zw_cp", enabled);
                let (ro, wo) = op(ui, p, l, x0 + 26.0 + wc, y + 88.0, &tx("OPCIONES", "OPTIONS"), false, 17.0, 0.0, "zw_op", enabled);
                let (rd, _) = op(ui, p, l, x0 + 36.0 + wc + wo, y + 88.0, &tx("BORRAR", "DELETE"), false, 17.0, 0.0, "zw_del", enabled);
                if rc {
                    *act = Some(Action::Copy(c.code.clone()));
                }
                if ro {
                    self.modal = Some(Modal::Code { at: Instant::now(), draft: self.code_opts });
                    sfx::play("abrir");
                }
                if rd {
                    *act = Some(Action::DropCode);
                    self.code_hidden = false;
                    sfx::play("volver");
                }
                // resumen, clave, caducidad y usos
                let o = self.code_opts;
                let dur = if o.minutes >= 60 * 6 { tx("HOY", "TODAY") } else if o.minutes >= 60 { format!("{} H", o.minutes / 60) } else { format!("{} MIN", o.minutes) };
                let uses = if o.uses >= 999 { tx("SIN LÍMITE", "UNLIMITED") } else if o.uses == 1 { tx("1 PERSONA", "1 PERSON") } else { tx(&format!("{} PERSONAS", o.uses), &format!("{} PEOPLE", o.uses)) };
                let mut info = format!("{dur} · {uses}");
                if o.spectator {
                    info += &tx(" · CON ESPECTADOR", " · WITH SPECTATOR");
                }
                if !c.password.is_empty() {
                    info += &tx(&format!(" · CLAVE {}", c.password), &format!(" · PIN {}", c.password));
                }
                text(p, l, x0 + 16.0, y + 126.0, Align2::LEFT_CENTER, &info, mono(), 12.0, 2.0, G4);
                let cy = y + 146.0;
                let left = format!("{}:{:02}", c.secs_left / 60, c.secs_left % 60);
                let r = text(p, l, x0 + 16.0, cy, Align2::LEFT_CENTER, &left, mono(), 12.0, 2.0, G4);
                let r2 = text(p, l, x0 + w - 16.0, cy, Align2::RIGHT_CENTER, &tx(&format!("USADO {}/{}", c.used, if c.uses >= 999 { "∞".into() } else { c.uses.to_string() }), &format!("USED {}/{}", c.used, if c.uses >= 999 { "∞".into() } else { c.uses.to_string() })), mono(), 12.0, 2.0, G4);
                let (bx0, bx1) = (l.inv(r.right_center()).x + 10.0, l.inv(r2.left_center()).x - 10.0);
                p.rect_filled(l.r(bx0, cy - 2.0, bx1 - bx0, 4.0), 0.0, G3);
                let frac = if c.total_secs > 0 { c.secs_left as f32 / c.total_secs as f32 } else { 0.0 };
                p.rect_filled(l.r(bx0, cy - 2.0, (bx1 - bx0) * frac.clamp(0.0, 1.0), 4.0), 0.0, B);
            }
        }
    }

    /// Recuadro lateral de la votación: entra desde la derecha; al acabar enseña el resultado 2,6 s.
    fn vote_box(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, d: &Data, act: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        match (&d.vote, self.vote_in) {
            (Some(_), None) => {
                self.vote_in = Some(now);
                self.vote_out = None;
                sfx::play("aviso_urgente");
            }
            (None, Some(_)) => {
                self.vote_in = None;
                self.cast = None;
                if let Some((ok, what)) = &d.vote_result {
                    self.vote_out = Some((now, *ok, what.clone()));
                    sfx::play("sello");
                }
            }
            _ => {}
        }
        // un resultado que llega sin haber visto la votación (p. ej. muy corta): no se enseña
        if let Some((ok, what)) = &d.vote_result {
            let key = format!("{ok}{what}");
            if self.last_vote_seen.is_none() {
                self.last_vote_seen = Some(key);
            } else if self.last_vote_seen.as_deref() != Some(&key) {
                self.last_vote_seen = Some(key);
            }
        }
        let (k, res) = if let Some(t0) = self.vote_in {
            (ease((t0.elapsed().as_secs_f32() / 0.5).clamp(0.0, 1.0)), None)
        } else if let Some((t0, ok, what)) = &self.vote_out {
            let e = t0.elapsed().as_secs_f32();
            if e > 3.1 {
                self.vote_out = None;
                return;
            }
            (if e < 2.6 { 1.0 } else { 1.0 - ease((e - 2.6) / 0.5) }, Some((*ok, what.clone())))
        } else {
            return;
        };
        if k < 1.0 || res.is_some() {
            ctx.request_repaint();
        }
        let top = p.clone().with_layer_id(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("zw_voto")));
        let (w, h) = (400.0 + 44.0, if res.is_some() { 150.0 } else { 240.0 });
        let x = 60.0 + 1800.0 - 30.0 - w + (1.0 - k) * (w + 490.0);
        let y = self.vote_y;
        let r = l.r(x, y, w, h);
        let q = skew_quad(r, -6.0).to_vec();
        top.add(Shape::convex_polygon(q.clone(), N, Stroke::NONE));
        top.add(Shape::closed_line(q, l.stroke(4.0, B)));
        let px = x + 22.0;
        text(&top, l, px, y + 26.0, Align2::LEFT_CENTER, &tx("// VOTACIÓN", "// VOTE"), mono(), 12.0, 3.0, G5);
        match (&d.vote, res) {
            (_, Some((ok, what))) => {
                let t = if ok { tx("SE VA", "OUT") } else { tx("SE QUEDA", "STAYS") };
                let g = galley(&top, l, &t, bc(), 40.0, 0.0, N);
                let tr = l.r(px, y + 44.0, g.size().x / l.scale + 24.0, 48.0);
                top.rect_filled(tr, 0.0, B);
                top.galley(tr.center() - g.size() / 2.0, g, N);
                let line = if ok { tx(&format!("Aprobado: {what}. Próxima votación en 1 min."), &format!("Passed: {what}. Next vote in 1 min.")) } else { tx(&format!("No hubo votos suficientes para {what}. Próxima votación en 1 min."), &format!("Not enough votes to {what}. Next vote in 1 min.")) };
                let job = egui::text::LayoutJob::simple(line, l.font(mono(), 14.0), G5, l.s(w - 44.0));
                let g = top.layout_job(job);
                top.galley(l.p(px, y + 102.0), g, G5);
            }
            (Some(v), None) => {
                let mine = v.mine.or(self.cast);
                let (vy, vn) = match (v.mine, self.cast) {
                    (None, Some(true)) => (v.yes + 1, v.no),
                    (None, Some(false)) => (v.yes, v.no + 1),
                    _ => (v.yes, v.no),
                };
                text(&top, l, x + w - 22.0, y + 26.0, Align2::RIGHT_CENTER, &format!("0:{:02}", v.secs_left), mono(), 12.0, 3.0, G5);
                heavy_bc(&top, l, px, y + 38.0, &v.question.to_uppercase(), 40.0);
                let desc = tx(&format!("La ha pedido {}. Hacen falta {} de {} votos.", v.by, v.needed, v.voters), &format!("Asked by {}. {} of {} votes needed.", v.by, v.needed, v.voters));
                text(&top, l, px, y + 100.0, Align2::LEFT_CENTER, &desc, mono(), 14.0, 1.0, G5);
                // casillas: blanca = sí, rayada = no, vacía = falta; las que sobran (sin jugador), discontinuas
                let boxes = d.max.max(v.voters).clamp(1, 8) as usize;
                let gap = 6.0;
                let bw = (w - 44.0 - gap * (boxes as f32 - 1.0)) / boxes as f32;
                for k in 0..boxes {
                    let br = l.r(px + k as f32 * (bw + gap), y + 116.0, bw, 30.0);
                    let q = skew_quad(br, -12.0).to_vec();
                    if k < vy as usize {
                        top.add(Shape::convex_polygon(q, B, Stroke::NONE));
                    } else if k < (vy + vn) as usize {
                        // rayas a −45° recortadas a la casilla
                        let rc = top.with_clip_rect(br.expand(l.s(4.0)).intersect(top.clip_rect()));
                        let mut xx = -30.0;
                        while xx < bw + 30.0 {
                            let a0 = l.p(px + k as f32 * (bw + gap) + xx, y + 146.0);
                            rc.line_segment([a0, a0 + l.v(30.0, -30.0)], l.stroke(2.0, Color32::from_white_alpha(40)));
                            xx += 7.0;
                        }
                        top.add(Shape::closed_line(q, l.stroke(2.0, G5)));
                    } else if k < v.voters as usize {
                        top.add(Shape::closed_line(q, l.stroke(2.0, G3)));
                    } else {
                        top.add(Shape::dashed_line(&[q[0], q[1], q[2], q[3], q[0]], l.stroke(2.0, G3.gamma_multiply(0.5)), l.s(4.0), l.s(3.0)));
                    }
                }
                let mut lx = px;
                for lab in [tx("BLANCO · SÍ", "WHITE · YES"), tx("RAYADO · NO", "STRIPED · NO"), tx("VACÍO · FALTA", "EMPTY · PENDING")] {
                    let r = text(&top, l, lx, y + 160.0, Align2::LEFT_CENTER, &lab, mono(), 11.0, 2.0, G4);
                    lx = l.inv(r.right_center()).x + 16.0;
                }
                let by = y + 182.0;
                if v.can && mine.is_none() {
                    let mut bx = px;
                    for (yes, lab) in [(true, tx("SÍ", "YES")), (false, "NO".to_string())] {
                        let g = galley(&top, l, &lab, bc(), 28.0, 0.0, N);
                        let bw = g.size().x / l.scale + 40.0;
                        let br = l.r(bx, by, bw, 38.0);
                        let resp = ui.interact(br, ui.id().with(("zwvote", yes)), egui::Sense::click());
                        hover_own(&resp);
                        let hov = resp.hovered();
                        let br2 = if hov { br.expand(l.s(2.0)) } else { br };
                        if yes {
                            top.rect_filled(br2, 0.0, B);
                            top.galley(br.center() - g.size() / 2.0, g, N);
                        } else {
                            top.rect_stroke(br2, 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
                            let g = galley(&top, l, &lab, bc(), 28.0, 0.0, B);
                            top.galley(br.center() - g.size() / 2.0, g, B);
                        }
                        if hov {
                            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if resp.clicked() {
                            sfx::play(if yes { "confirmar" } else { "volver" });
                            self.cast = Some(yes);
                            *act = Some(Action::Room(RoomCmd::Cast { yes }));
                        }
                        bx += bw + 12.0;
                    }
                } else {
                    let t = match mine {
                        Some(true) => tx("HAS VOTADO SÍ", "YOU VOTED YES"),
                        Some(false) => tx("HAS VOTADO NO", "YOU VOTED NO"),
                        None => tx("NO VOTAS", "YOU DON'T VOTE"),
                    };
                    text(&top, l, px, by + 19.0, Align2::LEFT_CENTER, &t, bc(), 22.0, 0.0, G5);
                }
                text(&top, l, x + w - 22.0, by + 19.0, Align2::RIGHT_CENTER, &tx(&format!("{vy} SÍ · {vn} NO"), &format!("{vy} YES · {vn} NO")), mono(), 13.0, 2.0, G5);
            }
            _ => {}
        }
    }

    /// Modales (devuelve true si hay que cerrar).
    fn modals(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, d: &Data, act: &mut Option<Action>, input: bool) -> bool {
        let ctx = ui.ctx().clone();
        let mut close = false;
        // (clic en el velo: cerrar)
        let velo = ui.interact(app_rect(l), ui.id().with("zwvelo"), egui::Sense::click());
        let mut inside = false;
        match self.modal.as_mut() {
            Some(Modal::Invite { spectator, tab, sel, at }) => {
                let a = ease((at.elapsed().as_secs_f32() / 0.4).clamp(0.0, 1.0));
                let (x, y, w, h) = (520.0, 200.0 + 40.0 * (1.0 - a), 880.0, 680.0);
                let q = rot_rect(l, x, y, w, h, -1.5);
                geom::fill(p, &shift(&q, l.v(14.0, 14.0)), G3.gamma_multiply(a));
                geom::fill(p, &q, D1.gamma_multiply(a));
                outline(p, &q, l.s(4.0), B.gamma_multiply(a));
                let r = Rect::from_points(&q);
                inside = r.contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default());
                heavy_bc(p, l, x + 36.0, y + 20.0, &tx("INVITAR", "INVITE"), 56.0);
                let online = d.friends.iter().filter(|f| f.online).count();
                let tabs_ = [tx(&format!("AMIGOS · {online} EN LÍNEA"), &format!("FRIENDS · {online} ONLINE")), tx(&format!("GRUPOS · {}", d.groups.len()), &format!("GROUPS · {}", d.groups.len()))];
                let mut tx_ = x + 36.0;
                for (i, t) in tabs_.iter().enumerate() {
                    let (c, tw) = op(ui, p, l, tx_, y + 100.0, t, *tab == i, 20.0, 0.0, ("zwtab", i), true);
                    if c {
                        *tab = i;
                        sfx::play("pestana");
                    }
                    tx_ += tw + 8.0;
                }
                let list = if *tab == 0 { &d.friends } else { &d.groups };
                if list.is_empty() {
                    text(p, l, x + 40.0, y + 180.0, Align2::LEFT_CENTER, &if *tab == 0 { tx("Aún no tienes amigos: añádelos en Amigos.", "No friends yet: add them in Friends.") } else { tx("No tienes grupos.", "You have no groups.") }, inter(), 18.0, 0.0, G4);
                }
                for (i, f) in list.iter().take(6).enumerate() {
                    let yy = y + 150.0 + i as f32 * 78.0;
                    let r = l.r(x + 36.0, yy, w - 72.0, 70.0);
                    let resp = ui.interact(r, ui.id().with(("zwam", *tab, i)), egui::Sense::click());
                    hover_own(&resp);
                    let on = sel.contains(&f.id);
                    let q = skew_quad(r, -8.0).to_vec();
                    p.add(Shape::convex_polygon(q.clone(), D2, Stroke::NONE));
                    if on || resp.hovered() {
                        p.add(Shape::closed_line(q, l.stroke(3.0, B)));
                    }
                    let cy = yy + 35.0;
                    avatar(p, l, l.p(x + 36.0 + 36.0, cy), 44.0, &f.name, f.avatar.as_ref(), if f.online { B } else { G4 }, N, 24.0);
                    text(p, l, x + 36.0 + 72.0, cy - 9.0, Align2::LEFT_CENTER, &f.name.to_uppercase(), bc(), 24.0, 0.0, B);
                    text(p, l, x + 36.0 + 72.0, cy + 14.0, Align2::LEFT_CENTER, &f.sub.to_uppercase(), mono(), 12.0, 2.0, G5);
                    let ck = l.r(x + w - 36.0 - 50.0, cy - 14.0, 28.0, 28.0);
                    if on {
                        p.rect_filled(ck, 0.0, B);
                        let g = galley(p, l, "✓", inter(), 20.0, 0.0, N);
                        p.galley(ck.center() - g.size() / 2.0, g, N);
                    } else {
                        p.rect_stroke(ck, 0.0, l.stroke(3.0, G4), egui::StrokeKind::Inside);
                    }
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        if on {
                            sel.retain(|s| *s != f.id);
                        } else {
                            sel.push(f.id.clone());
                        }
                        sfx::play("mover");
                    }
                }
                // pie: como espectador + enviar
                let py = y + h - 26.0 - 40.0;
                let sr = l.r(x + 36.0, py + 8.0, 330.0, 26.0);
                let rs = ui.interact(sr, ui.id().with("zwinvsp"), egui::Sense::click());
                hover_own(&rs);
                sw(p, l, x + 36.0, py + 11.0, *spectator, rs.hovered());
                text(p, l, x + 92.0, py + 21.0, Align2::LEFT_CENTER, &tx("COMO ESPECTADOR (SOLO MIRA)", "AS SPECTATOR (WATCH ONLY)"), bc(), 20.0, 0.0, B);
                if rs.clicked() {
                    *spectator = !*spectator;
                    sfx::play("interruptor");
                }
                let lab = tx("ENVIAR INVITACIÓN [ENTER]", "SEND INVITE [ENTER]");
                let g = galley(p, l, &lab, bc(), 26.0, 0.0, N);
                let bw = g.size().x / l.scale + 28.0;
                let (rb, _) = btn(ui, p, l, x + w - 36.0 - bw, py, &lab, Btn::Filled, 26.0, "send");
                let enter = input && ctx.input(|i| i.key_pressed(Key::Enter));
                if (rb.clicked() || enter) && !sel.is_empty() {
                    let mut users: Vec<String> = Vec::new();
                    for id in sel.iter() {
                        if let Some(g) = d.groups.iter().find(|g| g.id == *id) {
                            users.extend(g.members.iter().cloned());
                        } else {
                            users.push(id.clone());
                        }
                    }
                    users.sort();
                    users.dedup();
                    let names: Vec<String> = sel.iter().map(|id| d.friends.iter().chain(d.groups.iter()).find(|f| f.id == *id).map(|f| f.name.to_uppercase()).unwrap_or_default()).collect();
                    self.sys.push(tx(&format!("INVITACIÓN ENVIADA A {}", names.join(", ")), &format!("INVITE SENT TO {}", names.join(", "))));
                    *act = Some(Action::Invite(users, *spectator));
                    sfx::play("enviar");
                    close = true;
                }
            }
            Some(Modal::Ficha { id, anchor: _, at }) => {
                // ficha grande (zz3 ?p=5): velo, tarjeta girada −1,2° en el centro, foto, PC,
                // etiquetas, tres cifras y acciones en filas amplias
                let Some(pl) = d.players.iter().find(|q| q.id == *id) else { return true };
                let a = ease((at.elapsed().as_secs_f32() / 0.35).clamp(0.0, 1.0));
                if a < 1.0 {
                    ctx.request_repaint();
                }
                let items = Self::ficha_items(d, pl);
                let rows_h: f32 = items.iter().map(|i| if i.is_some() { 46.0 } else { 18.0 }).sum();
                let w = 620.0;
                let h = 150.0 + 92.0 + 36.0 + rows_h;
                let (x, y) = (650.0, (540.0 - h / 2.0).max(130.0) + 20.0 * (1.0 - a));
                let sc = 0.9 + 0.1 * a;
                let m = base(l).then(Af::translate(x + w / 2.0, y + h / 2.0)).then(Af::rotate(-1.2)).then(Af::scale(sc, sc)).then(Af::translate(-w / 2.0, -h / 2.0));
                let rr = |x0: f32, y0: f32, ww: f32, hh: f32| vec![m.t(x0, y0), m.t(x0 + ww, y0), m.t(x0 + ww, y0 + hh), m.t(x0, y0 + hh)];
                geom::fill(p, &shift(&rr(0.0, 0.0, w, h), l.v(16.0, 16.0)), G3.gamma_multiply(a));
                geom::fill(p, &rr(0.0, 0.0, w, h), D1.gamma_multiply(a));
                outline(p, &rr(0.0, 0.0, w, h), l.s(4.0) * sc, B.gamma_multiply(a));
                inside = Rect::from_points(&rr(0.0, 0.0, w, h)).contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default());
                if a > 0.5 {
                    let fa = ((a - 0.5) / 0.5).clamp(0.0, 1.0);
                    let ang = -1.2f32.to_radians();
                    let put = |p: &Painter, x0: f32, y0: f32, s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32| -> f32 {
                        let g = galley(p, l, s, fam, px, sp, c);
                        let ww = g.size().x / l.scale;
                        p.add(egui::epaint::TextShape::new(m.t(x0, y0 - g.size().y / l.scale / 2.0), g, c.gamma_multiply(fa)).with_angle(ang));
                        ww
                    };
                    // cabecera: foto 96 con aro, nombre, PC y etiquetas
                    let ac = m.t(32.0 + 48.0, 28.0 + 48.0);
                    p.circle_filled(ac, l.s(52.0), B.gamma_multiply(fa));
                    avatar(p, l, ac, 92.0, &pl.name, pl.avatar.as_ref(), B, N, 48.0);
                    let name = pl.name.to_uppercase();
                    let npx = if name.chars().count() > 18 { 32.0 } else { 44.0 };
                    put(p, 150.0, 48.0, &name, bc(), npx, 0.0, B);
                    let pc = if pl.pc.is_empty() { if pl.me { tx("ESTE PC", "THIS PC") } else { "—".into() } } else { pl.pc.to_uppercase() };
                    // icono de pantalla
                    let (ix, iy) = (150.0, 76.0);
                    geom::line(p, &rr(ix, iy, 20.0, 12.0), true, l.stroke(2.0, G5.gamma_multiply(fa)));
                    geom::line(p, &[m.t(ix + 6.0, iy + 17.0), m.t(ix + 14.0, iy + 17.0)], false, l.stroke(2.0, G5.gamma_multiply(fa)));
                    geom::line(p, &[m.t(ix + 10.0, iy + 12.0), m.t(ix + 10.0, iy + 17.0)], false, l.stroke(2.0, G5.gamma_multiply(fa)));
                    put(p, 180.0, 85.0, &pc, mono(), 16.0, 3.0, G5);
                    let mut tags: Vec<(String, bool)> = Vec::new();
                    if !pl.spectator && pl.slot > 0 {
                        tags.push((format!("J{}", pl.slot), true));
                    }
                    if !pl.kickable {
                        tags.push((tx("ANFITRIÓN", "HOST"), true));
                    } else if pl.admin {
                        tags.push(("ADMIN".into(), true));
                    }
                    if pl.spectator {
                        tags.push((tx("MIRANDO", "WATCHING"), false));
                    }
                    if pl.me {
                        tags.push((tx("TÚ", "YOU"), false));
                    }
                    if pl.keyboard {
                        tags.push((tx("TECLADO", "KEYBOARD"), false));
                    }
                    if pl.muted {
                        tags.push((tx("SILENCIADO", "MUTED"), false));
                    }
                    let mut tx0 = 150.0;
                    for (t, fill) in &tags {
                        let g = galley(p, l, t, bc(), 15.0, 0.0, N);
                        let tw = g.size().x / l.scale + 20.0;
                        let q = rr(tx0, 104.0, tw, 22.0);
                        let q: Vec<Pos2> = vec![q[0] + l.v(3.0, 0.0), q[1] + l.v(3.0, 0.0), q[2] - l.v(3.0, 0.0), q[3] - l.v(3.0, 0.0)];
                        if *fill {
                            geom::fill(p, &q, B.gamma_multiply(fa));
                        } else {
                            geom::line(p, &q, true, l.stroke(2.0, G4.gamma_multiply(fa)));
                        }
                        put(p, tx0 + 10.0, 115.0, t, bc(), 15.0, 0.0, if *fill { N } else { B });
                        tx0 += tw + 8.0;
                    }
                    // cifras
                    let yd = 150.0;
                    geom::line(p, &[m.t(32.0, yd), m.t(w - 32.0, yd)], false, l.stroke(2.0, G3.gamma_multiply(fa)));
                    geom::line(p, &[m.t(32.0, yd + 92.0), m.t(w - 32.0, yd + 92.0)], false, l.stroke(2.0, G3.gamma_multiply(fa)));
                    let mins = self.pl_in.get(&pl.id).map(|t| t.elapsed().as_secs() / 60).unwrap_or(0);
                    let tin = if mins >= 60 { format!("{} H {:02}", mins / 60, mins % 60) } else { format!("{mins} MIN") };
                    let cells = [
                        (if pl.spectator || pl.slot == 0 { "—".to_string() } else { format!("J{}", pl.slot) }, tx("PLAZA", "SLOT")),
                        (if !pl.kickable { tx("ANFITRIÓN", "HOST") } else if pl.admin { "ADMIN".into() } else if pl.spectator { tx("MIRA", "WATCHES") } else { tx("JUEGA", "PLAYS") }, tx("PAPEL", "ROLE")),
                        (tin, tx("EN LA SALA", "IN THE ROOM")),
                    ];
                    let cw = (w - 64.0) / 3.0;
                    for (k, (b, s2)) in cells.iter().enumerate() {
                        let cx = 32.0 + k as f32 * cw;
                        put(p, cx, yd + 38.0, b, bc(), 30.0, 0.0, B);
                        put(p, cx, yd + 70.0, s2, mono(), 12.0, 3.0, G4);
                    }
                    // acciones
                    let mut yy = yd + 92.0 + 16.0;
                    for (i, it) in items.iter().enumerate() {
                        match it {
                            None => {
                                p.add(Shape::dashed_line(&[m.t(34.0, yy + 9.0), m.t(w - 34.0, yy + 9.0)], l.stroke(2.0, G3.gamma_multiply(fa)), l.s(6.0), l.s(4.0)));
                                yy += 18.0;
                            }
                            Some((lab, note, pel, a2)) => {
                                let row = rr(20.0, yy, w - 40.0, 46.0);
                                let hit = Rect::from_points(&row);
                                let resp = ui.interact(hit, ui.id().with(("zwfp", i)), egui::Sense::click());
                                hover_own(&resp);
                                let on = resp.hovered();
                                let dx = if on { 8.0 } else { 0.0 };
                                if on {
                                    let q = &row;
                                    let k8 = l.v(6.0, 0.0);
                                    geom::fill(p, &[q[0] + k8, q[1] + k8, q[2] - k8, q[3] - k8], B.gamma_multiply(fa));
                                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                                }
                                put(p, 34.0 + dx, yy + 23.0, lab, bc(), 24.0, 0.0, if on { N } else if *pel { G5 } else { B });
                                if !note.is_empty() {
                                    let g = galley(p, l, note, mono(), 12.0, 3.0, G4);
                                    let nw = g.size().x / l.scale;
                                    p.add(egui::epaint::TextShape::new(m.t(w - 34.0 - nw, yy + 23.0 - g.size().y / l.scale / 2.0), g, (if on { G3 } else { G4 }).gamma_multiply(fa)).with_angle(ang));
                                }
                                if resp.clicked() {
                                    sfx::play(if *pel { "aviso" } else { "confirmar" });
                                    *act = Some(a2.clone());
                                    close = true;
                                }
                                yy += 46.0;
                            }
                        }
                    }
                }
            }
            Some(Modal::Games { at, sel }) => {
                let a = ease((at.elapsed().as_secs_f32() / 0.4).clamp(0.0, 1.0));
                let cols = 5;
                let per = cols * 2;
                let rows = d.games.len().div_ceil(cols).clamp(1, 2);
                let (cw, ch, gap_x, row_h) = (150.0, 200.0, 162.0, 262.0);
                let h = 130.0 + rows as f32 * row_h + 80.0;
                let (x, w) = (520.0, 880.0);
                let y = (540.0 - h / 2.0).max(120.0) + 40.0 * (1.0 - a);
                let q = rot_rect(l, x, y, w, h, -1.5);
                geom::fill(p, &shift(&q, l.v(14.0, 14.0)), G3.gamma_multiply(a));
                geom::fill(p, &q, D1.gamma_multiply(a));
                outline(p, &q, l.s(4.0), B.gamma_multiply(a));
                inside = Rect::from_points(&q).contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default());
                heavy_bc(p, l, x + 36.0, y + 20.0, &if d.solo { tx("¿A QUÉ JUEGAS?", "WHAT ARE YOU PLAYING?") } else { tx("CAMBIAR JUEGO", "CHANGE GAME") }, 56.0);
                let pages = d.games.len().div_ceil(per).max(1);
                let more = if pages > 1 { tx(" · RUEDA PARA VER MÁS", " · SCROLL FOR MORE") } else { String::new() };
                text(p, l, x + w - 36.0, y + 60.0, Align2::RIGHT_CENTER, &tx(&format!("{} JUEGOS{more}", d.games.len()), &format!("{} GAMES{more}", d.games.len())), mono(), 12.0, 3.0, G4);
                // (al abrir, el seleccionado es el juego actual)
                if at.elapsed().as_secs_f32() < 0.05 && *sel == 0 {
                    if let Some(i) = d.games.iter().position(|(n, _)| *n == d.game) {
                        *sel = i;
                    }
                }
                if input && !d.games.is_empty() {
                    let k = |key: Key| ctx.input(|i| i.key_pressed(key));
                    let n = d.games.len();
                    let old = *sel;
                    if k(Key::ArrowRight) { *sel = (*sel + 1).min(n - 1); }
                    if k(Key::ArrowLeft) { *sel = sel.saturating_sub(1); }
                    if k(Key::ArrowDown) { *sel = (*sel + cols).min(n - 1); }
                    if k(Key::ArrowUp) { *sel = sel.saturating_sub(cols); }
                    if *sel != old { sfx::nav("mover"); }
                }
                let steps = scroll_steps(&ctx, "zw_games");
                if steps != 0 {
                    let page = ((*sel / per) as i32 + steps).clamp(0, pages as i32 - 1) as usize;
                    *sel = page * per;
                }
                let page = *sel / per;
                for (i, (name, tex)) in d.games.iter().enumerate().skip(page * per).take(per) {
                    let k = i - page * per;
                    let (cx, cy) = (x + 36.0 + 4.0 + cw / 2.0 + (k % cols) as f32 * gap_x, y + 120.0 + ch / 2.0 + (k / cols) as f32 * row_h);
                    let r = l.r(cx - cw / 2.0, cy - ch / 2.0, cw, ch + 30.0);
                    let resp = ui.interact(r, ui.id().with(("zwgm", i)), egui::Sense::click());
                    hover_own(&resp);
                    if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) && *sel != i {
                        *sel = i;
                    }
                    let on = *sel == i;
                    let cur = *name == d.game;
                    cover(p, l, pos2(cx, cy), cw, ch, if on { -3.0 } else { 0.0 }, if on { 4.0 } else { 2.0 }, on || cur, tex.as_ref(), name, if on || cur { 1.0 } else { 0.72 });
                    let mut nm = name.to_uppercase();
                    if galley(p, l, &nm, bc(), 16.0, 0.0, B).size().x / l.scale > cw + 6.0 {
                        nm = nm.chars().take(16).collect::<String>() + "…";
                    }
                    if cur { nm = format!("{nm} · {}", tx("AHORA", "NOW")); }
                    text(p, l, cx, cy + ch / 2.0 + 18.0, Align2::CENTER_CENTER, &nm, bc(), 16.0, 0.0, if on { B } else { G5 });
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        *act = Some(Action::PickGame(name.clone()));
                        sfx::play("confirmar");
                        close = true;
                    }
                }
                // pie: cancelar + elegir (como invitar)
                let py = y + h - 26.0 - 40.0;
                let lab = tx("ELEGIR [ENTER]", "CHOOSE [ENTER]");
                let g = galley(p, l, &lab, bc(), 26.0, 0.0, N);
                let bw = g.size().x / l.scale + 28.0;
                let (rb, _) = btn(ui, p, l, x + w - 36.0 - bw, py, &lab, Btn::Filled, 26.0, "zwgpick");
                let labc = tx("CANCELAR [ESC]", "CANCEL [ESC]");
                let (rc, _) = btn(ui, p, l, x + 36.0, py, &labc, Btn::Outline, 22.0, "zwgcancel");
                let enter = input && ctx.input(|i| i.key_pressed(Key::Enter));
                if (rb.clicked() || enter) && !d.games.is_empty() {
                    if let Some((name, _)) = d.games.get(*sel) {
                        *act = Some(Action::PickGame(name.clone()));
                        sfx::play("confirmar");
                        close = true;
                    }
                }
                if d.solo {
                    // ver el escritorio en vez de un juego (si ese PC no lo permite, lo dice el aviso)
                    let labd = tx("VER EL ESCRITORIO", "SEE THE DESKTOP");
                    let gd = galley(p, l, &labd, bc(), 22.0, 0.0, B);
                    let dw = gd.size().x / l.scale + 28.0;
                    let (rd, _) = btn(ui, p, l, x + w / 2.0 - dw / 2.0, py, &labd, Btn::Outline, 22.0, "zwgdesk");
                    if rd.clicked()  {
                        *act = Some(Action::Desktop);
                        sfx::play("confirmar");
                        close = true;
                    }
                }
                if rc.clicked() {
                    sfx::play("volver");
                    if d.solo {
                        // (cancelar «jugar solo» es irse)
                        *act = Some(Action::End);
                    }
                    close = true;
                }
                if d.games.is_empty() {
                    text(p, l, x + 40.0, y + 180.0, Align2::LEFT_CENTER, &tx("No hay juegos en ese PC.", "No games on that PC."), inter(), 18.0, 0.0, G4);
                }
            }
            Some(Modal::Code { at, draft }) => {
                let a = ease((at.elapsed().as_secs_f32() / 0.3).clamp(0.0, 1.0));
                let (w, h) = (520.0, 330.0);
                let (x, y) = (1180.0, 470.0 + 14.0 * (1.0 - a));
                let q = rot_rect(l, x, y, w, h, -1.2);
                geom::fill(p, &shift(&q, l.v(14.0, 14.0)), G3.gamma_multiply(a));
                geom::fill(p, &q, D1.gamma_multiply(a));
                outline(p, &q, l.s(4.0), B.gamma_multiply(a));
                inside = Rect::from_points(&q).contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default());
                heavy_bc(p, l, x + 26.0, y + 18.0, &tx("OPCIONES DEL CÓDIGO", "CODE OPTIONS"), 30.0);
                let today = {
                    let n = super::chrono_now();
                    (24 * 60 - (n.3 as u32 * 60 + n.4 as u32)).max(30)
                };
                let rows: [(String, Vec<(String, bool, u8)>); 4] = [
                    (tx("Dura", "Lasts"), vec![("5 MIN".into(), draft.minutes == 5, 0), ("15 MIN".into(), draft.minutes == 15, 1), ("1 H".into(), draft.minutes == 60, 2), (tx("HOY", "TODAY"), draft.minutes > 60, 3)]),
                    (tx("Usos", "Uses"), vec![("1".into(), draft.uses == 1, 4), ("3".into(), draft.uses == 3, 5), (tx("SIN LÍMITE", "UNLIMITED"), draft.uses >= 999, 6)]),
                    (tx("Con contraseña", "With password"), vec![(if draft.password { tx("SÍ", "YES") } else { "NO".into() }, draft.password, 7)]),
                    (tx("Puede entrar como espectador", "Can join as spectator"), vec![(if draft.spectator { tx("SÍ", "YES") } else { "NO".into() }, draft.spectator, 8)]),
                ];
                let mut ry = y + 66.0;
                for (lab, chips) in rows.iter() {
                    text(p, l, x + 26.0, ry + 22.0, Align2::LEFT_CENTER, lab, bc(), 20.0, 0.0, B);
                    let widths: Vec<f32> = chips.iter().map(|(c, _, _)| galley(p, l, c, bc(), 15.0, 0.0, N).size().x / l.scale + 20.0).collect();
                    let mut cx = x + w - 26.0 - widths.iter().sum::<f32>() - 6.0 * (chips.len() as f32 - 1.0);
                    for (k, (c, on, id)) in chips.iter().enumerate() {
                        let (clk, _) = op(ui, p, l, cx, ry + 11.0, c, *on, 15.0, 0.0, ("zw_cop", *id), true);
                        if clk {
                            sfx::play("mover");
                            match id {
                                0 => draft.minutes = 5,
                                1 => draft.minutes = 15,
                                2 => draft.minutes = 60,
                                3 => draft.minutes = today,
                                4 => draft.uses = 1,
                                5 => draft.uses = 3,
                                6 => draft.uses = 999,
                                7 => draft.password = !draft.password,
                                _ => draft.spectator = !draft.spectator,
                            }
                        }
                        cx += widths[k] + 6.0;
                    }
                    p.line_segment([l.p(x + 26.0, ry + 44.0), l.p(x + w - 26.0, ry + 44.0)], l.stroke(1.0, G3));
                    ry += 44.0;
                }
                text(p, l, x + 26.0, ry + 20.0, Align2::LEFT_CENTER, &tx("AL CAMBIAR ALGO SE CREA OTRO CÓDIGO Y EL ANTERIOR DEJA DE VALER", "CHANGING ANYTHING CREATES A NEW CODE; THE OLD ONE STOPS WORKING"), mono(), 11.0, 2.0, G4);
                let labg = tx("GUARDAR [ENTER]", "SAVE [ENTER]");
                let gw = galley(p, l, &labg, bc(), 18.0, 0.0, N).size().x / l.scale + 28.0;
                let (rg, _) = btn(ui, p, l, x + w - 26.0 - gw, y + h - 50.0, &labg, Btn::Filled, 18.0, "zw_cog");
                let labc = tx("CANCELAR [ESC]", "CANCEL [ESC]");
                let cw = galley(p, l, &labc, bc(), 18.0, 0.0, N).size().x / l.scale + 28.0;
                let (rc, _) = btn(ui, p, l, x + w - 40.0 - gw - cw, y + h - 50.0, &labc, Btn::Outline, 18.0, "zw_coc");
                let fresh = at.elapsed().as_secs_f32() < 0.1;
                if rg.clicked() || (input && !fresh && ctx.input(|i| i.key_pressed(Key::Enter))) {
                    let n = *draft;
                    if n != self.code_opts {
                        self.code_opts = n;
                        if d.code.is_some() {
                            *act = Some(Action::NewCode(n));
                        }
                    }
                    sfx::play("confirmar");
                    close = true;
                }
                if rc.clicked() || (input && !fresh && ctx.input(|i| i.key_pressed(Key::Escape))) {
                    sfx::play("volver");
                    close = true;
                }
            }
            None => {}
        }
        if velo.clicked() && !inside {
            sfx::play("volver");
            close = true;
        }
        close
    }
}

/// Título BC (como `font: Npx BC` del prototipo).
fn heavy_bc(p: &Painter, l: &Lienzo, x: f32, y: f32, s: &str, px: f32) {
    let g = galley(p, l, s, bc(), px, -px * 0.015, B);
    p.galley(l.p(x, y), g, B);
}

/// Recorta el polígono convexo `subject` con el convexo `clip` (Sutherland–Hodgman).
fn clip_convex(subject: &[Pos2], clip: &[Pos2]) -> Option<Vec<Pos2>> {
    let mut out: Vec<Pos2> = subject.to_vec();
    let n = clip.len();
    // orientación del recorte
    let area: f32 = (0..n).map(|i| { let (a, b) = (clip[i], clip[(i + 1) % n]); a.x * b.y - b.x * a.y }).sum();
    let s = area.signum();
    for i in 0..n {
        let (a, b) = (clip[i], clip[(i + 1) % n]);
        let inside = |p: Pos2| s * ((b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)) >= 0.0;
        let input = std::mem::take(&mut out);
        if input.is_empty() {
            return None;
        }
        for j in 0..input.len() {
            let (cur, prev) = (input[j], input[(j + input.len() - 1) % input.len()]);
            let inter = || {
                let (d1, d2) = (prev - cur, a - b);
                let den = d1.x * d2.y - d1.y * d2.x;
                if den.abs() < 1e-6 {
                    return cur;
                }
                let t = ((a.x - cur.x) * d2.y - (a.y - cur.y) * d2.x) / den;
                cur + d1 * t
            };
            match (inside(cur), inside(prev)) {
                (true, true) => out.push(cur),
                (true, false) => {
                    out.push(inter());
                    out.push(cur);
                }
                (false, true) => out.push(inter()),
                _ => {}
            }
        }
    }
    (out.len() >= 3).then_some(out)
}
