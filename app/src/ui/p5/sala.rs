//! P-90 · Sala / overlay de la partida (prototipo `r_sala.html`): a la izquierda el juego que corre
//! detrás con un velo (nombre, tiempo, mi papel, estadísticas y «VOLVER AL JUEGO»); en medio las
//! pestañas (Q/E); a la derecha la pestaña: jugadores J1-J8 (4 × 2, `zz8_ocho.html?v=ov`),
//! espectadores, peticiones y el chat.

use super::*;
use crate::room::RoomCmd;
use eframe::egui;
use egui::{Align2, Key};

// La sala del móvil (Android: crates/movil, spec-android §4) usa el estado y los datos de aquí.
#[cfg(any(target_os = "android", target_os = "ios"))]
#[path = "../../../../crates/movil/src/sala_movil.rs"]
pub mod movil;

pub struct Player {
    pub id: u32,
    pub name: String,
    pub sub: String,
    pub user: String,
    pub slot: u8,
    pub admin: bool,
    pub keyboard: bool,
    pub spectator: bool,
    pub muted: bool,
    pub me: bool,
    pub queued: u8,
    pub avatar: Option<egui::TextureHandle>,
    /// Fondo (banner) de su perfil, animado si es un GIF.
    pub banner: Option<egui::TextureHandle>,
    /// Colores del marco de su perfil (vacío = sin marco).
    pub frame: Vec<Color32>,
}

pub struct Req {
    pub text: String,
    pub yes: RoomCmd,
    pub no: RoomCmd,
}

pub struct GameCard {
    pub name: String,
    pub tex: Option<egui::TextureHandle>,
    pub playing: bool,
}

pub struct Data<'a> {
    /// Sesión en este PC (el dueño juega aquí): sin Imagen y sonido ni PC; «Terminar sesión».
    pub local: bool,
    /// Encima va otra pantalla (Invitar): no se pinta la pestaña.
    pub covered: bool,
    pub game: String,
    pub pc: String,
    pub time: String,
    pub role: String,
    pub stats: Vec<String>,
    /// Código de la partida (si se ha creado uno).
    pub code: Option<String>,
    pub status: String,
    pub closed: bool,
    pub max: u8,
    pub max_spec: u8,
    pub pads_locked: bool,
    pub guests_launch: bool,
    pub others_invite: bool,
    pub players: Vec<Player>,
    pub reserved: Vec<(u8, String, u16)>,
    /// Foto y banner de quien se está reconectando, por plaza.
    pub reserved_tex: Vec<(u8, Option<egui::TextureHandle>, Option<egui::TextureHandle>)>,
    pub admin: bool,
    pub can_invite: bool,
    pub reqs: Vec<Req>,
    /// (texto, puedo votar, mi voto)
    pub vote: Option<(String, bool, Option<bool>)>,
    /// Resultado de la última votación (si no hay otra en marcha).
    pub last_vote: Option<String>,
    pub chat: Vec<(String, String)>,
    pub me_label: String,
    pub chat_input: &'a mut String,
    pub notice: Option<String>,
    pub games: Vec<GameCard>,
    pub search: &'a mut String,
    pub in_game: bool,
    pub notices: usize,
    /// (Android) el micro de la voz encendido (botón MICRO del chat).
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub micro: bool,
    /// (Android) la votación en marcha para su franja (spec-android §5): quién la propone, qué se
    /// vota, votos a favor, votos que hacen falta y segundos que quedan.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub vote_meta: Option<(String, String, u8, u8, u8)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Close,
    Tab(usize),
    Disconnect,
    Room(RoomCmd),
    Profile(String),
    Chat(String),
    Invite,
    Launch(String),
    Controls,
    CloseGame,
    /// (Android) encender o apagar el micro de la voz.
    #[cfg(any(target_os = "android", target_os = "ios"))]
    Micro,
}

pub const TABS: [(&str, &str); 6] = [("SALA", "ROOM"), ("JUEGOS", "GAMES"), ("IMAGEN Y SONIDO", "PICTURE AND SOUND"), ("PC", "PC"), ("BRIDGE;GATE", "BRIDGE;GATE"), ("DESCONECTAR", "DISCONNECT")];

pub struct Sala {
    enter: Anim,
    pub tab: usize,
    sel: usize,
    /// ficha de un jugador: (id, opción elegida, opción armada para confirmar)
    ficha: Option<(u32, usize, Option<usize>)>,
    options: Option<usize>,
    gsel: usize,
    close_armed: bool,
    logo: Option<egui::TextureHandle>,
    /// Mensajes del chat vistos y cuándo llegó el último (sonido y entrada).
    chat_n: Option<usize>,
    chat_at: Option<std::time::Instant>,
    /// Cuándo apareció cada jugador (entrada de su plaza, r_sala «entra» 500 ms).
    pl_in: std::collections::HashMap<u32, std::time::Instant>,
    /// Pestañas pintadas en este fotograma (borde derecho arriba, arriba, abajo), para que el chat no las tape.
    tabs: Vec<(f32, f32, f32)>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

/// Zona de la pestaña (para pintar dentro lo que aún es clásico).
pub fn content_rect(l: &Lienzo) -> Rect {
    l.r(964.0, 150.0, 870.0, 860.0)
}

impl Sala {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.35), tab: 0, sel: 0, ficha: None, options: None, gsel: 0, close_armed: false, logo, chat_n: None, chat_at: None, pl_in: Default::default(), tabs: Vec::new() }
    }

    /// Opciones de la ficha de un jugador: (texto, orden, pide confirmar).
    fn ficha_items(d: &Data, p: &Player) -> Vec<(String, Option<RoomCmd>, bool)> {
        let mut v: Vec<(String, Option<RoomCmd>, bool)> = vec![(tx("VER PERFIL", "VIEW PROFILE"), None, false)];
        if p.me && d.local && d.admin && !p.admin {
            // el dueño del PC, tras dar la corona a otro
            v.push((tx("VOLVER A SER ADMIN", "BE ADMIN AGAIN"), Some(RoomCmd::Admin { id: p.id }), false));
        }
        let me_plays = d.players.iter().any(|q| q.me && !q.spectator);
        if !p.me && !d.admin && me_plays && !p.admin && !p.spectator && d.vote.is_none() {
            v.push((tx("VOTAR PARA ECHARLE", "VOTE TO KICK"), Some(RoomCmd::StartVote { vote: crate::room::VoteKind::Kick { id: p.id, name: p.name.clone() } }), true));
        }
        if p.me {
            if p.spectator {
                if !d.admin {
                    v.push((tx("QUIERO JUGAR", "I WANT TO PLAY"), Some(RoomCmd::WantPlay), false));
                }
            } else if !p.keyboard {
                if d.admin {
                    v.push((tx("RECUPERAR EL TECLADO", "TAKE THE KEYBOARD BACK"), Some(RoomCmd::Keyboard { id: p.id }), false));
                } else {
                    v.push((tx("PEDIR EL TECLADO", "ASK FOR THE KEYBOARD"), Some(RoomCmd::RequestKeyboard), false));
                }
            }
        } else if d.admin {
            if !p.spectator && !p.keyboard {
                v.push((tx("DARLE EL TECLADO", "GIVE THE KEYBOARD"), Some(RoomCmd::Keyboard { id: p.id }), false));
            }
            // (quitárselo = que vuelva al admin)
            if let (true, Some(me)) = (p.keyboard, d.players.iter().find(|q| q.me)) {
                v.push((tx("QUITARLE EL TECLADO", "TAKE THE KEYBOARD AWAY"), Some(RoomCmd::Keyboard { id: me.id }), false));
            }
            if !p.admin {
                v.push((tx("HACERLE ADMIN", "MAKE ADMIN"), Some(RoomCmd::Admin { id: p.id }), true));
            }
            v.push((if p.spectator { tx("PASAR A JUGADOR", "MAKE PLAYER") } else { tx("PASAR A ESPECTADOR", "MAKE SPECTATOR") }, Some(RoomCmd::Role { id: p.id, spectator: !p.spectator }), false));
            v.push((if p.muted { tx("QUITAR SILENCIO", "UNMUTE") } else { tx("SILENCIAR", "MUTE") }, Some(RoomCmd::Mute { id: p.id, on: !p.muted }), false));
            v.push((tx("EXPULSAR", "KICK"), Some(RoomCmd::Kick { id: p.id }), true));
            v.push((tx("BLOQUEAR", "BLOCK"), Some(RoomCmd::Ban { id: p.id }), true));
        }
        v
    }

    /// Al volver a abrir el menú encima del juego: que entre otra vez con su animación.
    pub fn restart(&mut self) {
        self.enter = Anim::new(0.45);
    }

    #[cfg_attr(any(target_os = "android", target_os = "ios"), allow(unreachable_code, unused_mut))]
    pub fn ui(&mut self, ui: &mut egui::Ui, mut d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        // (escribiendo en el chat, Q/E/Retroceso son letras: también si el foco es del chat aunque
        // egui aún no lo cuente como cuadro de texto)
        let typing = ctx.text_edit_focused() || ctx.memory(|m| m.has_focus(egui::Id::new(("p5tf", "sala_chat"))));
        let k = |key: Key| if input && !typing { ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, modifiers, .. } if *kk == key && !modifiers.ctrl)).count()) as isize } else { 0 };
        // orden de los jugadores en pantalla: J1..Jmax, luego espectadores
        let slots = d.max.clamp(1, 8);
        let mut order: Vec<usize> = Vec::new();
        for n in 1..=slots {
            if let Some(i) = d.players.iter().position(|pl| pl.slot == n && !pl.spectator) {
                order.push(i);
            }
        }
        for i in 0..d.players.len() {
            if !order.contains(&i) {
                order.push(i);
            }
        }
        let esc = k(Key::Escape) + k(Key::Backspace) > 0;
        // ---- teclado
        if let Some((id, mut s, armed)) = self.ficha {
            let items = d.players.iter().find(|pl| pl.id == id).map(|pl| Self::ficha_items(&d, pl)).unwrap_or_default();
            let mv = k(Key::ArrowDown) - k(Key::ArrowUp);
            if mv != 0 && !items.is_empty() {
                s = (s as isize + mv).clamp(0, items.len() as isize - 1) as usize;
                sfx::nav("mover");
                self.ficha = Some((id, s, None));
            }
            if k(Key::Enter) > 0 {
                if let Some((_, c, confirm)) = items.get(s) {
                    match c {
                        None => {
                            act = d.players.iter().find(|pl| pl.id == id).map(|pl| Action::Profile(pl.user.clone()));
                            self.ficha = None;
                        }
                        Some(c) if !confirm || armed == Some(s) => {
                            act = Some(Action::Room(c.clone()));
                            sfx::play("confirmar");
                            self.ficha = None;
                        }
                        Some(_) => self.ficha = Some((id, s, Some(s))),
                    }
                }
            }
            if esc {
                self.ficha = None;
                sfx::play("cerrar");
            }
        } else if self.options.is_some() {
            if esc {
                self.options = None;
                sfx::play("cerrar");
            }
        } else if input && !typing {
            let t = k(Key::E) - k(Key::Q);
            if t != 0 {
                let vis: &[usize] = if d.local { &[0, 1, 4] } else { &[0, 1, 2, 3, 4] };
                let at = vis.iter().position(|v| *v == self.tab).unwrap_or(0) as isize;
                let n = vis[(at + t).rem_euclid(vis.len() as isize) as usize];
                self.tab = n;
                sfx::nav("pestana");
                act = Some(Action::Tab(n));
            }
            if esc {
                act = Some(Action::Close);
            }
            if self.tab == 0 && !d.covered {
                // (como la rejilla: ← → dentro de la pareja, ↑ ↓ por filas; los espectadores, una fila más abajo)
                let (dx, dy) = (k(Key::ArrowRight) - k(Key::ArrowLeft), k(Key::ArrowDown) - k(Key::ArrowUp));
                if (dx != 0 || dy != 0) && !order.is_empty() {
                    let g = Rejilla::new(d.max);
                    let mut spec = 0;
                    let at: Vec<(isize, isize)> = order.iter().map(|&i| {
                        let pl = &d.players[i];
                        if !pl.spectator && (1..=g.seats).contains(&pl.slot) {
                            (((pl.slot - 1) % 2) as isize, ((pl.slot - 1) / 2) as isize)
                        } else {
                            spec += 1;
                            (spec - 1, g.rows as isize)
                        }
                    }).collect();
                    let mut sel = self.sel.min(order.len() - 1);
                    for (dx, dy) in [(dx.signum(), 0), (0, dy.signum())] {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let cur = at[sel];
                        let best = (0..at.len()).filter(|&o| {
                            let c = at[o];
                            if dx != 0 { c.1 == cur.1 && (c.0 - cur.0).signum() == dx } else { (c.1 - cur.1).signum() == dy }
                        }).min_by_key(|&o| {
                            let c = at[o];
                            if dx != 0 { ((c.0 - cur.0).abs(), 0) } else { ((c.1 - cur.1).abs(), (c.0 - cur.0).abs()) }
                        });
                        if let Some(b) = best {
                            sel = b;
                        }
                    }
                    if sel != self.sel {
                        self.sel = sel;
                        sfx::nav("mover");
                    }
                }
                if k(Key::Enter) > 0 {
                    if let Some(&i) = order.get(self.sel) {
                        self.ficha = Some((d.players[i].id, 0, None));
                        sfx::play("abrir");
                    }
                }
                if let Some(r) = d.reqs.first() {
                    if k(Key::Y) > 0 {
                        act = Some(Action::Room(r.yes.clone()));
                    }
                    if k(Key::N) > 0 {
                        act = Some(Action::Room(r.no.clone()));
                    }
                } else if let Some((_, true, _)) = &d.vote {
                    if k(Key::Y) > 0 {
                        act = Some(Action::Room(RoomCmd::Cast { yes: true }));
                    }
                    if k(Key::N) > 0 {
                        act = Some(Action::Room(RoomCmd::Cast { yes: false }));
                    }
                }
                if k(Key::A) > 0 && d.admin {
                    self.options = Some(0);
                    sfx::play("abrir");
                }
                if k(Key::I) > 0 && d.can_invite {
                    act = Some(Action::Invite);
                }
                if k(Key::T) > 0 {
                    focus_field(&ctx, "sala_chat");
                }
            }
        }
        if input && ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(Key::T)) {
            focus_field(&ctx, "sala_chat");
        }
        // (en el móvil, la sala de spec-android §4; el teclado y el mando, como aquí arriba)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        return self.ui_movil(ui, d, &order, input, typing, act);
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        // ---- fondo: el juego (lo pinta quien llama) con velo; mitad derecha opaca
        let dark = [l.p(700.0 + 300.0 * (1.0 - t), 50.0), l.p(1870.0, 50.0), l.p(1870.0, 1040.0), l.p(500.0 + 300.0 * (1.0 - t), 1040.0)];
        p.rect_filled(screen, 0.0, Color32::from_black_alpha(110));
        geom::fill(&p, &dark, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0D, 246));
        p.line_segment([dark[0], dark[3]], l.stroke(4.0, B));
        p.line_segment([dark[0] + l.v(26.0, 0.0), dark[3] + l.v(26.0, 0.0)], l.stroke(1.5, G3));
        let status = format!("{} :: {} · {} {} {}", tx("SALA", "ROOM"), if en() { TABS[self.tab].1 } else { TABS[self.tab].0 }.to_lowercase(), d.game.to_lowercase(), tx("en", "on"), d.pc.to_lowercase());
        // (encima del juego no va la barra de la app con fecha y hora: una cabecera ligera con el
        // logo, una placa con la pestaña y a la derecha cómo cerrarlo)
        {
            let _ = &status;
            let hy = 86.0 - 14.0 * (1.0 - t);
            let a = t;
            let mut x = 92.0;
            if let Some(tx_) = self.logo.as_ref() {
                p.image(tx_.id(), l.r(x, hy - 14.0, 28.0, 28.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(a));
                x += 38.0;
            }
            let r = text(&p, &l, x, hy, Align2::LEFT_CENTER, "bridge;gate", bc(), 22.0, 0.0, B.gamma_multiply(a));
            x = l.inv(r.right_top()).x + 16.0;
            let tab = if en() { TABS[self.tab].1 } else { TABS[self.tab].0 };
            let g = galley(&p, &l, &tab.to_uppercase(), bcb(), 17.0, 0.0, N);
            let tw = g.size().x / l.scale + 22.0;
            geom::fill(&p, &skew_quad(l.r(x, hy - 13.0, tw, 26.0), -10.0), B.gamma_multiply(a));
            p.galley(l.p(x + 11.0, hy) - egui::vec2(0.0, g.size().y / 2.0), g, N);
            let close = tx("CTRL + MAYÚS + O · CERRAR", "CTRL + SHIFT + O · CLOSE");
            text(&p, &l, 1820.0 - 60.0 * (1.0 - t), hy, Align2::RIGHT_CENTER, &close, mono(), 12.0, 4.0, G5.gamma_multiply(a));
        }
        // ---- izquierda
        let lx = 104.0 - 200.0 * (1.0 - t);
        let head = if d.local { tx("SALA EN ESTE PC", "ROOM ON THIS PC") } else { tx("JUGANDO EN", "PLAYING ON") };
        text(&p, &l, lx, 160.0, Align2::LEFT_CENTER, &format!("{head} · {}", d.pc.to_uppercase()), mono(), 14.0, 5.0, G5);
        let clip_l = p.with_clip_rect(l.r(60.0, 170.0, 560.0, 80.0));
        text(&clip_l, &l, lx - 2.0, 204.0, Align2::LEFT_CENTER, &if d.game.is_empty() { tx("CONECTADO", "CONNECTED") } else { d.game.to_uppercase() }, inter(), 60.0, -3.0, B);
        text(&p, &l, lx, 244.0, Align2::LEFT_CENTER, &d.time.to_uppercase(), mono(), 14.0, 4.0, G5);
        if !d.role.is_empty() {
            let g = galley(&p, &l, &d.role, bcb(), 22.0, 0.0, N);
            let r = l.r(lx, 304.0, g.size().x / l.scale + 30.0, 34.0);
            p.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), B, Stroke::NONE));
            p.galley(r.center() - g.size() / 2.0, g, N);
        }
        if let Some(n) = &d.notice {
            text(&p, &l, lx, 372.0, Align2::LEFT_CENTER, n, inter(), 17.0, 0.0, B);
        }
        if !d.stats.is_empty() {
            let h = 20.0 + d.stats.len() as f32 * 24.0;
            let r = l.r(lx, 940.0 - 120.0 - h, 360.0, h);
            p.rect_filled(r, 0.0, Color32::from_black_alpha(200));
            for (i, s) in d.stats.iter().enumerate() {
                text_fit(&p, &l, lx + 14.0, 940.0 - 120.0 - h + 22.0 + i as f32 * 24.0, Align2::LEFT_CENTER, s, mono(), 13.0, 2.0, B, 336.0);
            }
        }
        let back = l.r(lx, 920.0, 300.0, 56.0);
        p.add(Shape::convex_polygon(skew_quad(back, -8.0).iter().map(|v| *v + l.v(6.0, 6.0)).collect(), G3, Stroke::NONE));
        p.add(Shape::convex_polygon(skew_quad(back, -8.0).to_vec(), B, Stroke::NONE));
        text(&p, &l, lx + 150.0, 948.0, Align2::CENTER_CENTER, &tx("▶ VOLVER AL JUEGO", "▶ BACK TO THE GAME"), bcb(), 32.0, 0.0, N);
        text(&p, &l, lx, 990.0, Align2::LEFT_CENTER, &tx("CTRL + MAYÚS + O · ESC", "CTRL + SHIFT + O · ESC"), mono(), 12.0, 4.0, G5);
        let rb = ui.interact(back, ui.id().with("sala_back"), egui::Sense::click());
        if rb.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if rb.clicked() && input {
            act = Some(Action::Close);
        }
        // ---- pestañas
        text(&p, &l, 790.0, 212.0, Align2::CENTER_CENTER, "Q · E", mono(), 12.0, 4.0, G4);
        let mut row = 0;
        self.tabs.clear();
        for (i, (es, en_)) in TABS.iter().enumerate() {
            if d.local && (i == 2 || i == 3) {
                continue;
            }
            let (es, en_) = if d.local && i == 5 { (&"TERMINAR SALA", &"END ROOM") } else { (es, en_) };
            let on = i == self.tab;
            // (con las 6 pestañas, más juntas: «Desconectar» no debe tocar el chat de «Partida»)
            let y = 256.0 + row as f32 * if d.local { 86.0 } else { 66.0 };
            row += 1;
            let x = 712.0 - (y - 256.0) * 0.2 + 300.0 * (1.0 - t);
            let label = if en() { *en_ } else { *es };
            let g = galley(&p, &l, label, bcb(), 26.0, 0.0, if on { N } else { B });
            let w = g.size().x / l.scale + 44.0;
            let r = l.r(x, y, w, 46.0);
            self.tabs.push((x + w + 46.0 * 8f32.to_radians().tan() / 2.0, y, y + 46.0));
            let q = skew_quad(r, -8.0).to_vec();
            if on {
                p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), G3, Stroke::NONE));
                p.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(q, l.stroke(2.0, if i == 5 { G4 } else { G3 })));
            }
            p.galley(r.center() - g.size() / 2.0, g, N);
            if i == 0 && !on && d.chat.len() > 0 {
                // (nada: el contador de no leídos lo pone quien llama en el título)
            }
            let resp = ui.interact(r, ui.id().with(("sala_tab", i)), egui::Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() && input {
                if i == 5 {
                    act = Some(Action::Disconnect);
                } else if i != self.tab {
                    self.tab = i;
                    self.ficha = None;
                    self.options = None;
                    sfx::nav("pestana");
                    act = Some(Action::Tab(i));
                }
            }
        }
        if k(Key::D) > 0 && self.tab == 0 && !d.covered && self.ficha.is_none() && self.options.is_none() {
            act = Some(Action::Disconnect);
        }
        let cx = 964.0 + 300.0 * (1.0 - t);
        match if d.covered { usize::MAX } else { self.tab } {
            0 => self.partida(ui, &p, &l, cx, &mut d, &order, input, &mut act),
            1 => self.juegos(ui, &p, &l, cx, &mut d, input, typing, &mut act),
            _ => {}
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        act
    }

    #[allow(clippy::too_many_arguments)]
    fn partida(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, cx: f32, d: &mut Data, order: &[usize], input: bool, act: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        let players = d.players.iter().filter(|pl| !pl.spectator).count();
        let tw = heavy(p, l, cx, 172.0, Align2::LEFT_CENTER, &tx("SALA", "ROOM"), 40.0, B);
        let mut x = l.inv(tw.right_center()).x + 18.0;
        let st = match d.status.as_str() {
            "menu" => tx("EN EL MENÚ", "IN THE MENU"),
            "jugando" => tx("▶ JUGANDO", "▶ PLAYING"),
            _ => tx("ESPERANDO", "WAITING"),
        };
        let g = galley(p, l, &st, bcb(), 18.0, 0.0, N);
        let r = l.r(x, 160.0, g.size().x / l.scale + 26.0, 26.0);
        p.add(Shape::convex_polygon(skew_quad(r, -10.0).to_vec(), B, Stroke::NONE));
        let gw = g.size().x;
        p.galley(r.center() - g.size() / 2.0, g, N);
        x += gw / l.scale + 44.0;
        if let Some(c) = &d.code {
            let gc = text(p, l, x, 176.0, Align2::LEFT_CENTER, &format!("{} {}", tx("CÓDIGO", "CODE"), c.to_uppercase()), mono(), 13.0, 4.0, G5);
            x = l.inv(gc.right_center()).x + 10.0;
            text(p, l, x, 176.0, Align2::LEFT_CENTER, "·", mono(), 13.0, 4.0, G5);
            x += 22.0;
        }
        let extra = format!("{}{}", if d.closed { tx("CERRADA", "CLOSED") } else { tx("ABIERTA", "OPEN") }, if d.pads_locked { tx(" · MANDOS BLOQUEADOS", " · CONTROLLERS LOCKED") } else { String::new() });
        text(p, l, x, 176.0, Align2::LEFT_CENTER, &extra, mono(), 13.0, 4.0, G5);
        text(p, l, cx, 218.0, Align2::LEFT_CENTER, &format!("{} {players} / {}", tx("JUGADORES", "PLAYERS"), d.max), mono(), 13.0, 5.0, G5);
        p.line_segment([l.p(cx + 200.0, 218.0), l.p(1824.0, 218.0)], l.stroke(1.0, G3));
        // plazas: 2 columnas por parejas (J1 J2 / J3 J4 / …) en filas inclinadas cuyo alto se adapta
        // a cuántas filas hay (zz11 v2)
        let g = Rejilla::new(d.max);
        let now = std::time::Instant::now();
        let first = self.pl_in.is_empty();
        for n in 1..=g.seats {
            let i = (n - 1) as usize;
            let pl = d.players.iter().enumerate().find(|(_, pl)| pl.slot == n && !pl.spectator);
            let ein = pl.map(|(_, pl)| {
                let t0 = *self.pl_in.entry(pl.id).or_insert(if first { now + std::time::Duration::from_millis(90 * i as u64) } else { now });
                if reduce_motion() { 1.0 } else { (now.saturating_duration_since(t0).as_secs_f32() / 0.5).clamp(0.0, 1.0) }
            }).unwrap_or(1.0);
            if ein < 1.0 {
                ui.ctx().request_repaint();
            }
            let (x0, y) = g.pos(cx, i);
            let x = x0 + 30.0 * (1.0 - ease(ein));
            let r = l.r(x, y, Rejilla::W, g.h);
            match pl {
                Some((pi, pl)) => {
                    let on = order.get(self.sel) == Some(&pi);
                    let mut rp = p.clone();
                    rp.multiply_opacity(ease(ein));
                    if on {
                        // (la elegida con el teclado: sombra G3 como las placas elegidas)
                        rp.add(Shape::convex_polygon(skew_quad(r.translate(l.v(6.0, 6.0)), -8.0).to_vec(), G3, Stroke::NONE));
                    }
                    fila(&rp, l, x, y, g.h, n, Fila::Jugador(pl));
                    if on || pl.me {
                        rp.add(Shape::closed_line(skew_quad(r.expand(l.s(4.5)), -8.0).to_vec(), l.stroke(3.0, B)));
                    }
                    let resp = ui.interact(r, ui.id().with(("sala_pl", n)), egui::Sense::click());
                    if resp.hovered() {
                        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    if resp.clicked() && input {
                        self.sel = order.iter().position(|o| *o == pi).unwrap_or(0);
                        self.ficha = Some((pl.id, 0, None));
                    }
                }
                None => {
                    if let Some((_, name, secs)) = d.reserved.iter().find(|r| r.0 == n) {
                        // reconectando: la fila apagada (55 %) y el banner en gris, con la cuenta atrás
                        let (avatar, banner) = d.reserved_tex.iter().find(|t| t.0 == n).map(|t| (t.1.as_ref(), t.2.as_ref())).unwrap_or((None, None));
                        let mut rp = p.clone();
                        rp.multiply_opacity(0.55);
                        fila(&rp, l, x, y, g.h, n, Fila::Reconecta { name, secs: *secs, avatar, banner });
                    } else {
                        fila(p, l, x, y, g.h, n, Fila::Libre);
                    }
                }
            }
        }
        // espectadores
        let esp = g.end() + 22.0;
        let mut y = esp + 14.0;
        let specs: Vec<(usize, &Player)> = d.players.iter().enumerate().filter(|(_, pl)| pl.spectator).collect();
        let tr = text(p, l, cx, y, Align2::LEFT_CENTER, &format!("{} {} / {}", tx("ESPECTADORES", "SPECTATORS"), specs.len(), d.max_spec), mono(), 13.0, 5.0, G5);
        // (los chips, tras el texto: con 13 px y espaciado 5 ocupaba más de lo previsto y tapaba el «/ 4»)
        let mut sx = (cx + 210.0).max(l.inv(tr.max).x + 18.0);
        for (pi, pl) in &specs {
            let on = order.get(self.sel) == Some(pi);
            let label = format!("{}{}{}", pl.name.to_uppercase(), if pl.queued > 0 { format!(" · {} {}", tx("COLA", "QUEUE"), pl.queued) } else { tx(" · SOLO MIRA", " · WATCHING") }, if pl.me { tx(" (TÚ)", " (YOU)") } else { String::new() });
            let g = galley(p, l, &label, bcb(), 18.0, 0.0, if on { N } else { B });
            let r = l.r(sx, y - 16.0, g.size().x / l.scale + 30.0, 32.0);
            let q = skew_quad(r, -8.0).to_vec();
            if on {
                p.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                p.add(Shape::closed_line(q, l.stroke(1.5, G4)));
            }
            let gw = g.size().x;
            p.galley(r.center() - g.size() / 2.0 + l.v(4.0, 0.0), g, N);
            if ui.interact(r, ui.id().with(("sala_sp", *pi)), egui::Sense::click()).clicked() && input {
                self.sel = order.iter().position(|o| o == pi).unwrap_or(0);
                self.ficha = Some((pl.id, 0, None));
            }
            sx += gw / l.scale + 44.0;
        }
        y = esp + 46.0;
        // peticiones / votación
        let banner = if let Some(r) = d.reqs.first() {
            Some((r.text.clone(), tx("[Y] SÍ · [N] NO", "[Y] YES · [N] NO")))
        } else {
            d.vote.as_ref().map(|(t, can, mine)| (t.clone(), if *can { match mine { Some(true) => tx("HAS VOTADO SÍ · [N] CAMBIAR", "YOU VOTED YES · [N] CHANGE"), Some(false) => tx("HAS VOTADO NO · [Y] CAMBIAR", "YOU VOTED NO · [Y] CHANGE"), None => tx("[Y] SÍ · [N] NO", "[Y] YES · [N] NO") } } else { String::new() }))
        };
        if let Some((t, keys)) = banner {
            let r = l.r(cx, y - 4.0, 866.0, 40.0);
            p.rect_filled(r, 0.0, B);
            let clip = p.with_clip_rect(l.r(cx, y - 4.0, 600.0, 40.0));
            text(&clip, l, cx + 16.0, y + 16.0, Align2::LEFT_CENTER, &t, bcb(), 20.0, 0.0, N);
            text(p, l, cx + 850.0, y + 16.0, Align2::RIGHT_CENTER, &keys, mono(), 13.0, 3.0, N);
            y += 52.0;
        } else if let Some(lv) = &d.last_vote {
            let r = l.r(cx, y - 4.0, 866.0, 34.0);
            p.rect_stroke(r, 0.0, l.stroke(2.0, G3), egui::StrokeKind::Inside);
            let g = galley(p, l, &tx("VOTACIÓN", "VOTE"), mono(), 11.0, 3.0, N);
            let tr = l.r(cx + 10.0, y + 3.0, g.size().x / l.scale + 14.0, 20.0);
            p.rect_filled(tr, 0.0, G4);
            p.galley(tr.center() - g.size() / 2.0, g, N);
            text(p, l, cx + 20.0 + tr.width() / l.scale, y + 13.0, Align2::LEFT_CENTER, lv, bcb(), 18.0, 0.0, G5);
            y += 46.0;
        }
        // atajos de la sala
        let mut hints = vec![tx("ENTER FICHA", "ENTER PROFILE")];
        if d.admin {
            hints.push(tx("A OPCIONES", "A OPTIONS"));
        }
        if d.can_invite {
            hints.push(tx("I INVITAR", "I INVITE"));
        }
        hints.push(if d.local { tx("D TERMINAR", "D END") } else { tx("D DESCONECTAR", "D DISCONNECT") });
        let mut hx = cx;
        for h in &hints {
            let (key, rest) = h.split_once(' ').unwrap_or((h, ""));
            // (en la Vita y Android, el botón de la tecla o nada: sin cajita, el texto se toca; la
            // ficha, sin tecla, se abre tocando a la persona, así que esa pista sobra)
            let cap = key_cap(key);
            if cap.is_none() && key == "ENTER" {
                continue;
            }
            let kr = match &cap {
                Some(c) => {
                    let g = galley(p, l, c, mono(), 12.0, 0.0, N);
                    let kr = l.r(hx, y + 2.0, g.size().x / l.scale + 12.0, 20.0);
                    p.rect_filled(kr, 0.0, B);
                    p.galley(kr.center() - g.size() / 2.0, g, N);
                    kr
                }
                None => l.r(hx - 8.0, y + 2.0, 0.0, 20.0),
            };
            let tr = text(p, l, hx + kr.width() / l.scale + 8.0, y + 12.0, Align2::LEFT_CENTER, rest, mono(), 12.0, 3.0, if cap.is_some() { G5 } else { B });
            let full = kr.union(tr);
            let resp = ui.interact(full, ui.id().with(("sala_h", h.as_str())), egui::Sense::click());
            if resp.clicked() && input {
                match key {
                    "A" => self.options = Some(0),
                    "I" => *act = Some(Action::Invite),
                    "D" => *act = Some(Action::Disconnect),
                    _ => {}
                }
            }
            hx = l.inv(tr.right_center()).x + 26.0;
        }
        // chat
        // (empieza 96 por debajo de «ESPECTADORES» y crece con menos filas; si sube a la altura de
        // las pestañas, su esquina de arriba a la izquierda se recorta en diagonal para no tocarlas)
        let top = y + 50.0;
        let (lx0, rx0) = (cx - 340.0, 1830.0);
        let top_at = |x: f32| top + 14.0 * (rx0 - x) / (rx0 - lx0);
        let near: Vec<&(f32, f32, f32)> = self.tabs.iter().filter(|t| t.2 + 6.0 > top).collect();
        let notch = (!near.is_empty()).then(|| {
            let xa = near.iter().map(|t| t.0 + 0.2 * (t.2 - top)).fold(lx0, f32::max) + 18.0;
            let yb = near.iter().map(|t| t.2).fold(top, f32::max) + 14.0;
            (xa, yb)
        });
        // x del corte a la altura `yy` (o el borde izquierdo si ya está por debajo)
        let cut_x = |yy: f32| match notch {
            Some((xa, yb)) if yy < yb => xa - 0.2 * (yy.max(top) - top),
            _ => lx0,
        };
        let box_: Vec<Pos2> = match notch {
            Some((xa, yb)) => vec![l.p(xa, top_at(xa)), l.p(rx0, top), l.p(1836.0, 952.0), l.p(cx - 334.0, 958.0), l.p(lx0, yb + 6.0), l.p(xa - 0.2 * (yb - top), yb)],
            None => vec![l.p(lx0, top + 14.0), l.p(rx0, top), l.p(1836.0, 952.0), l.p(cx - 334.0, 958.0)],
        };
        let shadow: Vec<Pos2> = box_.iter().map(|v| *v + l.v(10.0, 10.0)).collect();
        geom::fill(p, &shadow, G3);
        geom::fill(p, &box_, Color32::from_rgb(0x13, 0x13, 0x16));
        geom::line(p, &box_, true, l.stroke(4.0, B));
        // desplazamiento de lo que va pegado a la izquierda a la altura `yy` (por el corte)
        let shift = |yy: f32| (cut_x(yy) - lx0).max(0.0);
        text(p, l, cx - 306.0 + shift(top + 30.0), top + 40.0, Align2::LEFT_CENTER, &tx("CHAT DE LA SALA", "ROOM CHAT"), mono(), 13.0, 5.0, G4);
        let clip = p.with_clip_rect(l.r(cx - 330.0, top + 56.0, 1160.0, 952.0 - top - 66.0));
        let mut yy = 936.0;
        if let Some(n) = self.chat_n {
            if d.chat.len() > n {
                self.chat_at = Some(std::time::Instant::now());
                if d.chat.last().is_some_and(|(f, _)| !f.is_empty() && *f != d.me_label) {
                    sfx::play_ex("msg_recibido", 0.0, 0.45);
                }
            }
        }
        self.chat_n = Some(d.chat.len());
        let ct = self.chat_at.map(|t0| (t0.elapsed().as_secs_f32() / 0.28).clamp(0.0, 1.0)).unwrap_or(1.0);
        if ct < 1.0 {
            ui.ctx().request_repaint();
        }
        for (ci, (from, msg)) in d.chat.iter().rev().enumerate() {
            let mine = *from == d.me_label;
            // (los avisos de Bridge;Gate van como línea del sistema, sin foto: su «B» parecía la inicial de alguien)
            let sys = from.is_empty() || from == "Bridge;Gate";
            if sys {
                yy -= 30.0;
                text(&clip, l, (cx - 330.0 + 1830.0) / 2.0, yy + 12.0, Align2::CENTER_CENTER, &format!("— {} —", msg.to_uppercase()), mono(), 12.0, 3.0, G4);
            } else {
                let job = egui::text::LayoutJob::simple(msg.clone(), l.font(inter(), 17.0), if mine { N } else { B }, l.s(600.0));
                let g = clip.layout_job(job);
                let (w, h) = (g.size().x / l.scale + 36.0, g.size().y / l.scale + 18.0);
                yy -= h + 30.0;
                // el último mensaje entra desde abajo (r_sala)
                if ci == 0 {
                    yy += 24.0 * (1.0 - ease(ct));
                }
                let sh = if mine { 0.0 } else { shift(yy) };
                let bx = if mine { 1740.0 - w } else { cx - 236.0 + sh };
                let r = l.r(bx, yy + 18.0, w, h);
                if mine {
                    clip.rect_filled(r, 0.0, B);
                } else {
                    clip.rect_filled(r, 0.0, N);
                    clip.rect_stroke(r, 0.0, l.stroke(2.5, B), egui::StrokeKind::Inside);
                }
                clip.galley(r.min + l.v(18.0, 9.0), g, B);
                let who = if mine { tx("TÚ", "YOU") } else { from.to_uppercase() };
                text(&clip, l, if mine { 1736.0 } else { bx }, yy + 8.0, if mine { Align2::RIGHT_CENTER } else { Align2::LEFT_CENTER }, &who, mono(), 11.0, 3.0, G4);
                {
                    // (foto de quien escribe; la mía, a la derecha)
                    let ar = if mine { l.r(1752.0, yy + 18.0, 48.0, 40.0) } else { l.r(cx - 300.0 + sh, yy + 18.0, 48.0, 40.0) };
                    clip.rect_filled(ar, 0.0, G3);
                    // (la foto de perfil de quien escribe, si la tiene)
                    if let Some(t) = d.players.iter().find(|p| if mine { p.me } else { p.name == *from || p.user == *from || (!p.user.is_empty() && from.starts_with(&p.user)) }).and_then(|p| p.avatar.as_ref()) {
                        clip.image(t.id(), ar, Rect::from_min_max(pos2(0.0, 0.1), pos2(1.0, 0.9)), Color32::WHITE);
                    } else {
                        let letter: String = from.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        text(&clip, l, l.inv(ar.center()).x, yy + 38.0, Align2::CENTER_CENTER, &letter, bcb(), 24.0, 0.0, B);
                    }
                    clip.rect_stroke(ar, 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
                }
            }
            if yy < top + 60.0 {
                break;
            }
        }
        if d.chat.is_empty() {
            text(p, l, cx - 306.0 + shift(top + 76.0), top + 90.0, Align2::LEFT_CENTER, &tx("Aún no hay mensajes.", "No messages yet."), inter(), 18.0, 0.0, G4);
        }
        // escribir
        let fr = l.r(cx - 330.0, 970.0, 1190.0, 40.0);
        p.add(Shape::convex_polygon(skew_quad(fr, -3.0).to_vec(), Color32::from_rgb(0x10, 0x10, 0x12), l.stroke(1.5, G3)));
        let before = d.chat_input.chars().count();
        let te = egui::TextEdit::singleline(d.chat_input)
            .id(egui::Id::new(("p5tf", "sala_chat")))
            .frame(egui::Frame::NONE)
            .font(l.font(mono(), 15.0))
            .text_color(B)
            .char_limit(300)
            .hint_text(egui::RichText::new(adapt(tx("ESCRIBE UN MENSAJE… (T)", "WRITE A MESSAGE… (T)"))).color(G4).font(l.font(mono(), 15.0)))
            .desired_width(fr.width() - l.s(260.0));
        let resp = ui.put(l.r(cx - 310.0, 978.0, 900.0, 26.0), te);
        if resp.changed() && d.chat_input.chars().count() > before {
            sfx::play("teclear");
        }
        text(p, l, 1800.0, 990.0, Align2::RIGHT_CENTER, &tx("CTRL + MAYÚS + T", "CTRL + SHIFT + T"), bcb(), 15.0, 0.0, G4);
        if resp.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) && !d.chat_input.trim().is_empty() {
            *act = Some(Action::Chat(std::mem::take(d.chat_input).trim().to_string()));
            sfx::play_ex("msg_enviado", 0.0, 0.45);
            resp.request_focus();
        }

        // ficha de un jugador
        if let Some((id, s, armed)) = self.ficha {
            if let Some(pl) = d.players.iter().find(|pl| pl.id == id) {
                let items = Self::ficha_items(&*d, pl);
                let h = 176.0 + items.len() as f32 * 50.0;
                let r = l.r(cx + 160.0, 230.0, 540.0, h);
                p.rect_filled(screen_of(l), 0.0, Color32::from_black_alpha(150));
                p.add(Shape::convex_polygon(skew_quad(r.translate(l.v(12.0, 12.0)), -2.0).to_vec(), G3, Stroke::NONE));
                p.add(Shape::convex_polygon(skew_quad(r, -2.0).to_vec(), B, Stroke::NONE));
                let o = l.inv(r.min);
                text(p, l, o.x + 30.0, o.y + 34.0, Align2::LEFT_CENTER, &tx("FICHA", "PROFILE"), mono(), 13.0, 5.0, G3);
                text(p, l, o.x + 30.0, o.y + 76.0, Align2::LEFT_CENTER, &pl.name.to_uppercase(), inter(), 38.0, -2.0, N);
                text(p, l, o.x + 30.0, o.y + 112.0, Align2::LEFT_CENTER, &pl.sub, mono(), 12.0, 3.0, G3);
                for (i, (label, _, confirm)) in items.iter().enumerate() {
                    let on = i == s;
                    let ir = l.r(o.x + 20.0, o.y + 136.0 + i as f32 * 50.0, 500.0, 42.0);
                    if on {
                        p.add(Shape::convex_polygon(skew_quad(ir, -6.0).to_vec(), N, Stroke::NONE));
                    }
                    let lab = if armed == Some(i) { tx("PULSA OTRA VEZ PARA CONFIRMAR", "PRESS AGAIN TO CONFIRM") } else { label.clone() };
                    text(p, l, o.x + 44.0, o.y + 157.0 + i as f32 * 50.0, Align2::LEFT_CENTER, &lab, bcb(), 22.0, 0.0, if on { B } else if *confirm { G3 } else { N });
                    let resp = ui.interact(ir, ui.id().with(("ficha", i)), egui::Sense::click());
                    if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                        self.ficha = Some((id, i, armed.filter(|a| *a == i)));
                    }
                    if resp.clicked() && input {
                        match &items[i].1 {
                            None => {
                                *act = Some(Action::Profile(pl.user.clone()));
                                self.ficha = None;
                            }
                            Some(c) if !confirm || armed == Some(i) => {
                                *act = Some(Action::Room(c.clone()));
                                self.ficha = None;
                            }
                            Some(_) => self.ficha = Some((id, i, Some(i))),
                        }
                    }
                }
                text(p, l, o.x + 30.0, o.y + h - 18.0, Align2::LEFT_CENTER, &tx("↑↓ · ENTER · ESC CERRAR", "↑↓ · ENTER · ESC CLOSE"), mono(), 11.0, 3.0, G3);
            } else {
                self.ficha = None;
            }
        }
        // opciones de la sala (admin)
        if self.options.is_some() {
            self.opciones(ui, p, l, cx, d, input, act);
        }
    }

    /// Opciones de la sala (admin): interruptores y número de plazas.
    #[allow(clippy::too_many_arguments)]
    fn opciones(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, cx: f32, d: &mut Data, input: bool, act: &mut Option<Action>) {
            let r = l.r(cx + 60.0, 220.0, 760.0, 470.0);
            p.rect_filled(screen_of(l), 0.0, Color32::from_black_alpha(150));
            p.add(Shape::convex_polygon(skew_quad(r.translate(l.v(12.0, 12.0)), -2.0).to_vec(), G3, Stroke::NONE));
            p.add(Shape::convex_polygon(skew_quad(r, -2.0).to_vec(), B, Stroke::NONE));
            let o = l.inv(r.min);
            text(p, l, o.x + 30.0, o.y + 40.0, Align2::LEFT_CENTER, &tx("OPCIONES DE LA SALA", "ROOM OPTIONS"), bcb(), 30.0, 0.0, N);
            text(p, l, o.x + 730.0, o.y + 40.0, Align2::RIGHT_CENTER, &tx("ESC CERRAR", "ESC CLOSE"), mono(), 12.0, 3.0, G3);
            let switches: [(String, bool, RoomCmd); 4] = [
                (tx("Bloquear los mandos de los demás", "Lock the others' controllers"), d.pads_locked, RoomCmd::LockPads { on: !d.pads_locked }),
                (tx("No dejar entrar a nadie más", "Don't let anyone else in"), d.closed, RoomCmd::Close { closed: !d.closed }),
                (tx("Los demás pueden cambiar de juego", "Others can change the game"), d.guests_launch, RoomCmd::GuestsLaunch { on: !d.guests_launch }),
                (tx("Los demás pueden invitar", "Others can invite"), d.others_invite, RoomCmd::OthersInvite { on: !d.others_invite }),
            ];
            for (i, (t, on, c)) in switches.into_iter().enumerate() {
                let y = o.y + 86.0 + i as f32 * 56.0;
                p.rect_filled(l.r(o.x + 26.0, y + 4.0, 82.0, 42.0), 0.0, N);
                if switch(ui, p, l, o.x + 34.0, y + 10.0, on, ("sala_op", i)) && input {
                    *act = Some(Action::Room(c));
                }
                text(p, l, o.x + 128.0, y + 25.0, Align2::LEFT_CENTER, &t, bcb(), 22.0, 0.0, N);
            }
            let chips = |p: &Painter, ui: &egui::Ui, y: f32, title: &str, opts: &[u8], cur: u8, id: &str| -> Option<u8> {
                text(p, l, o.x + 30.0, y + 18.0, Align2::LEFT_CENTER, title, bcb(), 22.0, 0.0, N);
                let mut x = o.x + 300.0;
                let mut out = None;
                for v in opts {
                    let on = *v == cur;
                    let r = l.r(x, y, 46.0, 36.0);
                    p.add(Shape::convex_polygon(skew_quad(r, -8.0).to_vec(), if on { N } else { Color32::TRANSPARENT }, l.stroke(2.0, N)));
                    text(p, l, x + 23.0, y + 18.0, Align2::CENTER_CENTER, &v.to_string(), bcb(), 20.0, 0.0, if on { B } else { N });
                    if ui.interact(r, ui.id().with((id, *v)), egui::Sense::click()).clicked() {
                        out = Some(*v);
                    }
                    x += 54.0;
                }
                out
            };
            if let Some(v) = chips(p, ui, o.y + 320.0, &tx("Jugadores máx.", "Max players"), &[1, 2, 3, 4, 5, 6, 7, 8], d.max, "sala_max") {
                *act = Some(Action::Room(RoomCmd::Max { max: v }));
            }
            if let Some(v) = chips(p, ui, o.y + 380.0, &tx("Espectadores máx.", "Max spectators"), &[0, 1, 2, 4, 8, 16], d.max_spec, "sala_spec") {
                *act = Some(Action::Room(RoomCmd::MaxSpectators { max: v }));
            }
    }

    #[allow(clippy::too_many_arguments)]
    fn juegos(&mut self, ui: &mut egui::Ui, p: &Painter, l: &Lienzo, cx: f32, d: &mut Data, input: bool, typing: bool, act: &mut Option<Action>) {
        let ctx = ui.ctx().clone();
        heavy(p, l, cx, 172.0, Align2::LEFT_CENTER, &tx("JUEGOS", "GAMES"), 40.0, B);
        let mut bx = cx + 220.0;
        if d.in_game {
            let (r1, w1) = button(ui, p, l, bx, 156.0, &tx("MIS CONTROLES [C]", "MY CONTROLS [C]"), false, 18.0, "sala_ctl");
            bx += w1 + 14.0;
            let (r2, _) = button(ui, p, l, bx, 156.0, &if self.close_armed { tx("PULSA OTRA VEZ: CERRAR", "PRESS AGAIN: CLOSE") } else { tx("CERRAR JUEGO [X]", "CLOSE GAME [X]") }, false, 18.0, "sala_cerrar");
            if r1.clicked() && input {
                *act = Some(Action::Controls);
            }
            if r2.clicked() && input {
                if self.close_armed {
                    *act = Some(Action::CloseGame);
                    self.close_armed = false;
                } else {
                    self.close_armed = true;
                }
            }
        }
        let resp = text_field(ui, l, cx, 214.0, 860.0, &tx("BUSCAR", "SEARCH"), d.search, &tx("nombre del juego… [/]", "game name… [/]"), "sala_buscar");
        let _ = resp;
        let filter = d.search.to_lowercase();
        let list: Vec<&GameCard> = d.games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)).collect();
        let n = list.len();
        if self.gsel >= n {
            self.gsel = n.saturating_sub(1);
        }
        let cols = 6;
        if input && !typing && self.ficha.is_none() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, modifiers, .. } if *kk == key && !modifiers.ctrl)).count()) as isize;
            let mv = k(Key::ArrowRight) - k(Key::ArrowLeft) + cols as isize * (k(Key::ArrowDown) - k(Key::ArrowUp)) + cols as isize * scroll_steps(&ctx, "sala_juegos") as isize;
            if mv != 0 && n > 0 {
                self.gsel = (self.gsel as isize + mv).clamp(0, n as isize - 1) as usize;
                sfx::nav("mover");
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
                if self.close_armed {
                    *act = Some(Action::CloseGame);
                    self.close_armed = false;
                } else {
                    self.close_armed = true;
                }
            }
        }
        let row0 = (self.gsel / cols).saturating_sub(1);
        for (i, g) in list.iter().enumerate().skip(row0 * cols).take(cols * 3) {
            let (c, r) = (i % cols, i / cols - row0);
            let center = l.p(cx + 70.0 + c as f32 * 146.0, 400.0 + r as f32 * 236.0);
            let on = i == self.gsel;
            let cc = l.inv(center);
            cover(p, l, cc, if on { 128.0 } else { 116.0 }, if on { 192.0 } else { 174.0 }, if on { -0.03 } else { 0.0 }, if on { 5.0 } else { 3.0 }, on, g.tex.as_ref(), &g.name, if on { 1.0 } else { 0.72 });
            if g.playing {
                text(p, l, cc.x, cc.y - 104.0, Align2::CENTER_CENTER, &tx("▶ AHORA", "▶ NOW"), bcb(), 15.0, 0.0, B);
            }
            let rr = Rect::from_center_size(center, l.v(120.0, 180.0));
            let resp = ui.interact(rr, ui.id().with(("sala_g", i)), egui::Sense::click());
            if resp.clicked() && input {
                if self.gsel == i {
                    *act = Some(Action::Launch(g.name.clone()));
                } else {
                    self.gsel = i;
                }
            }
        }
        if n == 0 {
            text(p, l, cx, 340.0, Align2::LEFT_CENTER, &tx("No hay juegos.", "No games."), inter(), 20.0, 0.0, G4);
        }
        text(p, l, cx, 1000.0, Align2::LEFT_CENTER, &if d.local { tx("← → ↑↓ ELEGIR · ENTER ABRIR · / BUSCAR", "← → ↑↓ PICK · ENTER OPEN · / SEARCH") } else { tx("← → ↑↓ ELEGIR · ENTER ABRIR (O PROPONER A VOTACIÓN) · / BUSCAR", "← → ↑↓ PICK · ENTER OPEN (OR PROPOSE A VOTE) · / SEARCH") }, mono(), 12.0, 3.0, G4);
    }
}

fn screen_of(l: &Lienzo) -> Rect {
    l.r(0.0, 0.0, 1920.0, 1080.0)
}

/// Fondo de las filas de jugadores (`#141416`, como PERSONAS de Accesos).
const FONDO_FILA: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);

/// Rejilla de plazas del overlay (zz11 v2): 2 columnas por parejas (J1 J2 / J3 J4 / …) desde
/// y = 236; plazas = máximo de la sala redondeado a par; el alto de fila depende de cuántas filas hay.
struct Rejilla {
    seats: u8,
    rows: u8,
    h: f32,
}

impl Rejilla {
    /// Ancho de cada fila: (865 − 22 de hueco) / 2.
    const W: f32 = (865.0 - 22.0) / 2.0;

    fn new(max: u8) -> Self {
        let m = max.clamp(1, 8);
        let seats = (m + m % 2).min(8);
        let rows = seats / 2;
        Self { seats, rows, h: [130.0, 100.0, 72.0, 54.0][rows as usize - 1] }
    }

    /// Esquina de arriba a la izquierda de la plaza `i` (0 = J1).
    fn pos(&self, cx: f32, i: usize) -> (f32, f32) {
        (cx + 1.0 + (i % 2) as f32 * (Self::W + 22.0), self.top() + (i / 2) as f32 * (self.h + 8.0))
    }

    /// Alto fijo de la zona de jugadores (el de 4 filas): con menos filas, la rejilla va
    /// centrada en ella y el chat no cambia de sitio ni de tamaño.
    const ZONA: f32 = 4.0 * 54.0 + 3.0 * 8.0;

    /// Dónde empieza la rejilla (centrada en la zona).
    fn top(&self) -> f32 {
        let used = self.rows as f32 * self.h + (self.rows as f32 - 1.0) * 8.0;
        236.0 + ((Self::ZONA - used) / 2.0).max(0.0)
    }

    /// Dónde acaba la zona de jugadores (abajo; igual con cualquier número de plazas).
    fn end(&self) -> f32 {
        236.0 + Self::ZONA
    }
}

/// Lo que va en una fila de la rejilla.
enum Fila<'a> {
    Jugador(&'a Player),
    Reconecta { name: &'a str, secs: u16, avatar: Option<&'a egui::TextureHandle>, banner: Option<&'a egui::TextureHandle> },
    Libre,
}

/// Una fila de jugador (zz11 v2 · A): paralelogramo inclinado −8° con el banner de fondo (oscurecido
/// hacia la izquierda), chip «J#», foto con aro, nombre con etiquetas y debajo su mando virtual.
fn fila(p: &Painter, l: &Lienzo, x: f32, y: f32, h: f32, n: u8, f: Fila) {
    let r = l.r(x, y, Rejilla::W, h);
    let q = skew_quad(r, -8.0).to_vec();
    let cy = y + h / 2.0;
    let av = (h * 0.68).min(96.0).round();
    let fname = (18.0 + h * 0.13).min(40.0).round();
    let fsmall = if h >= 90.0 { 13.0 } else { 11.0 };
    let libre = matches!(f, Fila::Libre);
    // fondo y banner
    if libre {
        let qi = skew_quad(r.shrink(l.s(1.5)), -8.0);
        for k in 0..4 {
            p.extend(Shape::dashed_line(&[qi[k], qi[(k + 1) % 4]], l.stroke(3.0, G3), l.s(9.0), l.s(6.0)));
        }
    } else {
        p.add(Shape::convex_polygon(q.clone(), FONDO_FILA, Stroke::NONE));
        let (banner, gris) = match &f {
            Fila::Jugador(pl) => (pl.banner.as_ref(), false),
            Fila::Reconecta { banner, .. } => (*banner, true),
            Fila::Libre => (None, false),
        };
        if let Some(t) = banner {
            let area = Rect::from_points(&q);
            if gris {
                // (en gris: teñido y con un velo gris encima que le quita el color)
                super::persona::banner_poly_tint(p, t, area, &q, Color32::from_gray(150));
                p.add(Shape::convex_polygon(q.clone(), Color32::from_rgba_unmultiplied(0x50, 0x50, 0x54, 150), Stroke::NONE));
            } else {
                super::persona::banner_poly(p, t, area, &q);
            }
            // degradado #141416 a lo ancho de la fila (las líneas de igual tono van inclinadas como
            // los lados, igual que en el prototipo, donde el degradado se inclina con la fila)
            let k = 8f32.to_radians().tan();
            let from = l.p(x, cy);
            let to = from + egui::vec2(1.0, k) * (l.s(Rejilla::W) / (1.0 + k * k));
            super::persona::grad_poly(p, &q, from, to, FONDO_FILA, &[(0.0, 1.0), (0.32, 0.933), (0.75, 0.333), (1.0, 0.2)]);
        }
    }
    // chip «J#»
    let chip = skew_quad(l.r(x + 12.0, cy - 14.0, 40.0, 28.0), -12.0);
    if libre {
        for k in 0..4 {
            p.extend(Shape::dashed_line(&[chip[k], chip[(k + 1) % 4]], l.stroke(2.0, G3), l.s(5.0), l.s(4.0)));
        }
    } else {
        p.add(Shape::convex_polygon(chip.to_vec(), B, Stroke::NONE));
    }
    text(p, l, x + 32.0, cy, Align2::CENTER_CENTER, &format!("J{n}"), bc(), 20.0, 0.0, if libre { G4 } else { N });
    // foto: aro N de 3 px y contorno B de 2 px
    let (name, letter_of, avatar, frame): (String, &str, Option<&egui::TextureHandle>, &[Color32]) = match &f {
        Fila::Jugador(pl) => (if pl.me { tx("TÚ", "YOU") } else { pl.name.to_uppercase() }, pl.name.as_str(), pl.avatar.as_ref(), &pl.frame),
        Fila::Reconecta { name, avatar, .. } => (name.to_uppercase(), name, *avatar, &[]),
        Fila::Libre => (tx("LIBRE", "FREE"), "", None, &[]),
    };
    let mut tx0 = x + 66.0;
    if !libre {
        let c = l.p(x + 66.0 + av / 2.0 + 3.0, cy);
        p.circle_filled(c, l.s(av / 2.0 + 5.0), B);
        p.circle_filled(c, l.s(av / 2.0 + 3.0), N);
        // marco del perfil: el aro con sus colores (en degradado alrededor)
        if !frame.is_empty() {
            let segs = 48;
            let rr = l.s(av / 2.0 + 1.5);
            for k in 0..segs {
                let (a0, a1) = (k as f32 / segs as f32 * std::f32::consts::TAU, (k + 1) as f32 / segs as f32 * std::f32::consts::TAU);
                let fi = k as f32 / segs as f32 * frame.len() as f32;
                let (i0, t) = (fi.floor() as usize % frame.len(), fi.fract());
                let col = frame[i0].lerp_to_gamma(frame[(i0 + 1) % frame.len()], t);
                p.line_segment([c + egui::vec2(a0.cos(), a0.sin()) * rr, c + egui::vec2(a1.cos(), a1.sin()) * rr], Stroke::new(l.s(3.0), col));
            }
        }
        match avatar {
            Some(t) => circle_image(p, c, l.s(av / 2.0), t.id()),
            None => {
                p.circle_filled(c, l.s(av / 2.0), B);
                let letter: String = letter_of.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let lc = l.inv(c);
                heavy(p, l, lc.x, lc.y, Align2::CENTER_CENTER, &letter, (av * 0.48).round(), N);
            }
        }
        tx0 = x + 66.0 + av + 6.0 + 14.0;
    }
    // nombre (con las etiquetas en la misma línea) y debajo el mando virtual
    let right = x + Rejilla::W - 16.0;
    let clip = p.with_clip_rect(l.r(tx0, y, (right - tx0).max(0.0), h).intersect(p.clip_rect()));
    let small = match &f {
        Fila::Jugador(_) => Some(tx(&format!("MANDO VIRTUAL {n}"), &format!("VIRTUAL PAD {n}"))),
        Fila::Reconecta { secs, .. } => Some(format!("{} · {}:{:02}", tx("RECONECTANDO", "RECONNECTING"), secs / 60, secs % 60)),
        Fila::Libre => None,
    };
    let (nh, sh) = (fname * 1.2, fsmall * 1.2);
    let total = if small.is_some() { nh + 3.0 + sh } else { nh };
    let name_cy = cy - total / 2.0 + nh / 2.0;
    let nr = heavy(&clip, l, tx0, name_cy, Align2::LEFT_CENTER, &name, fname, if libre { Color32::from_rgb(0x55, 0x55, 0x5B) } else { B });
    if let Fila::Jugador(pl) = &f {
        let mut tags: Vec<(String, bool)> = Vec::new();
        if pl.admin {
            tags.push(("ADMIN".to_string(), true));
        }
        tags.push((if pl.keyboard { tx("TECLADO", "KEYBOARD") } else { tx("MANDO", "PAD") }, false));
        if pl.muted {
            tags.push((tx("SILENCIADO", "MUTED"), false));
        }
        let mut tgx = l.inv(nr.right_center()).x + 8.0;
        let tcy = name_cy + 0.35 * fname - 9.0;
        for (t, filled) in tags {
            let g = galley(p, l, &t, bc(), 12.0, 0.0, if filled { N } else { B });
            let tw = g.size().x / l.scale + 14.0;
            if tgx + tw > right {
                break;
            }
            let tr = l.r(tgx, tcy - 9.0, tw, 18.0);
            if filled {
                p.rect_filled(tr, 0.0, B);
            } else {
                p.rect_filled(tr, 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, 0x88));
                p.rect_stroke(tr, 0.0, l.stroke(2.0, B), egui::StrokeKind::Inside);
            }
            p.galley(tr.center() - g.size() / 2.0, g, N);
            tgx += tw + 4.0;
        }
    }
    if let Some(s) = small {
        text(&clip, l, tx0, cy + total / 2.0 - sh / 2.0, Align2::LEFT_CENTER, &s, mono(), fsmall, 2.0, G5);
    }
}
