//! Fase 7: la sala (overlay de la partida) y el fin de sesión con el diseño nuevo.

use super::*;
use crate::room::RoomCmd;

/// Resumen de la sesión que acaba de terminar (pantalla zp_sesion).
#[derive(Clone, Debug, Default)]
pub(super) struct SessionEnd {
    pub game: String,
    pub pc: String,
    pub secs: u64,
    pub people: Vec<String>,
    pub image: String,
    pub since: u64,
}

impl App {
    /// Lleva la cuenta de la sesión (para el resumen al desconectar).
    pub(super) fn track_session(&mut self) {
        let playing = matches!(self.conn, Conn::Playing);
        match (&mut self.p5_sess, playing) {
            (None, true) => {
                self.p5_sess = Some((std::time::Instant::now(), crate::store::now_secs(), self.connected_to.clone().unwrap_or_default(), Vec::new(), String::new()));
            }
            (Some(s), true) => {
                if let Some(sh) = &self.shared {
                    if let Some(room) = sh.lock().unwrap().room.as_ref() {
                        for m in room.members.iter().filter(|m| m.id != room.you) {
                            let n = m.label();
                            if !s.3.contains(&n) {
                                s.3.push(n);
                            }
                        }
                    }
                }
                let st = backend::stats_text();
                if !st.is_empty() {
                    s.4 = st;
                }
            }
            (Some(_), false) => {
                let (t0, since, pc, people, image) = self.p5_sess.take().unwrap();
                if self.user_quit && t0.elapsed().as_secs() >= 20 && p5_style() {
                    self.p5_end = Some(SessionEnd { game: self.play_started.as_ref().map(|p| p.0.clone()).unwrap_or_default(), pc, secs: t0.elapsed().as_secs(), people, image, since });
                    self.p5_end_scr = None;
                }
            }
            (None, false) => {}
        }
    }

    /// P-90 · la sala. `close_o` = se ha pulsado Ctrl+Mayús+O para cerrarla.
    pub(super) fn sala_p5(&mut self, ctx: &egui::Context, games: &[Game], status: &crate::library::GameStatus, close_o: bool) {
        use p5::sala::{Action, GameCard, Player, Req};
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let Some(sh) = self.shared.clone() else { return };
        let (room, asks, notice, chat) = {
            let mut g = sh.lock().unwrap();
            g.join_asks.retain(|(_, _, t)| t.elapsed() < Duration::from_secs(125));
            if g.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(8)) {
                g.notice = None;
            }
            if self.ov_tab == 0 {
                g.chat_unread = 0;
            }
            (g.room.clone(), g.join_asks.clone(), g.notice.clone(), g.chat.iter().rev().take(30).rev().map(|(_, f, x)| (f.clone(), x.clone())).collect::<Vec<_>>())
        };
        let in_game = matches!(status.state.as_str(), "abriendo" | "jugando");
        let to = self.connected_to.clone().unwrap_or_default();
        let avatars = room.as_ref().map(|r| self.room_avatars(ctx, r)).unwrap_or_default();
        let (players, admin, me_label, role) = match &room {
            Some(r) => {
                let players: Vec<Player> = r.members.iter().map(|m| Player {
                    id: m.id,
                    name: m.label(),
                    sub: if m.id == r.you { t("tú", "you") } else if m.pcs > 1 { m.device.clone() } else { String::new() },
                    user: m.user.clone(),
                    slot: m.slot,
                    admin: m.admin,
                    keyboard: m.keyboard,
                    spectator: m.spectator,
                    muted: m.muted,
                    me: m.id == r.you,
                    queued: m.queued,
                    avatar: avatars.get(&m.user).cloned(),
                }).collect();
                let me = r.me();
                let role = me.map(|m| {
                    if m.spectator {
                        t("ESPECTADOR · SOLO MIRAS", "SPECTATOR · WATCHING")
                    } else {
                        format!("J{} · {}", m.slot.max(1), if m.keyboard { t("TIENES EL TECLADO", "YOU HAVE THE KEYBOARD") } else { t("JUEGAS CON MANDO", "PLAYING WITH A CONTROLLER") })
                    }
                }).unwrap_or_default();
                (players, r.i_am_admin(), me.map(|m| m.label()).unwrap_or_default(), role)
            }
            None => (Vec::new(), false, String::new(), String::new()),
        };
        let mut reqs: Vec<Req> = asks.iter().map(|(id, label, _)| Req { text: t(&format!("«{label}» quiere unirse a la partida"), &format!("«{label}» wants to join the game")), yes: RoomCmd::Approve { id: *id, ok: true }, no: RoomCmd::Approve { id: *id, ok: false } }).collect();
        if let (Some(r), true) = (&room, admin) {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Req { text: t(&format!("«{}» quiere jugar", m.label()), &format!("«{}» wants to play", m.label())), yes: RoomCmd::Role { id: m.id, spectator: false }, no: RoomCmd::Deny { id: m.id } }
                } else {
                    Req { text: t(&format!("«{}» pide el teclado", m.label()), &format!("«{}» asks for the keyboard", m.label())), yes: RoomCmd::Keyboard { id: m.id }, no: RoomCmd::Deny { id: m.id } }
                });
            }
        }
        let vote = room.as_ref().and_then(|r| r.vote.as_ref().map(|v| {
            let what = v.kind.as_ref().map(vote_text).unwrap_or_else(|| v.text.clone());
            (t(&format!("{} propone {what} · sí {}/{} · {} s", v.by, v.yes, v.needed, v.secs_left), &format!("{} proposes to {what} · yes {}/{} · {} s", v.by, v.yes, v.needed, v.secs_left)), !r.me().is_some_and(|m| m.spectator), v.mine)
        }));
        let mut sorted = games.to_vec();
        crate::library::sort_games(&mut sorted, 1);
        let cards: Vec<GameCard> = sorted.iter().take(120).map(|g| GameCard { name: g.name.clone(), tex: self.remote_texture(ctx, &g.id), playing: in_game && g.name == status.name }).collect();
        let stats: Vec<String> = backend::stats_text().split(" · ").filter(|s| !s.trim().is_empty()).map(|s| s.trim().to_uppercase()).collect::<Vec<_>>().chunks(2).map(|c| c.join(" · ")).collect();
        let time = self.play_times_text(games).map(|s| s.trim_start_matches("⏱ ").to_string()).unwrap_or_default();
        let mut chat_input = std::mem::take(&mut self.chat_input);
        let mut search = std::mem::take(&mut self.search);
        let tab = (self.ov_tab as usize).min(4);
        let screen = ctx.content_rect();
        let input = !self.p5_sala_disc && self.ctl.is_none();
        let scr = self.p5_sala.get_or_insert_with(|| Box::new(p5::sala::Sala::new(ctx)));
        scr.tab = tab;
        let data = p5::sala::Data {
            local: false,
            game: if in_game { status.name.clone() } else { String::new() },
            pc: to.clone(),
            time,
            role,
            stats,
            status: room.as_ref().map(|r| r.status.clone()).unwrap_or_default(),
            closed: room.as_ref().is_some_and(|r| r.closed),
            max: room.as_ref().map(|r| r.max).unwrap_or(4),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(0),
            pads_locked: room.as_ref().is_some_and(|r| r.pads_locked),
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite),
            players,
            reserved: room.as_ref().map(|r| r.reserved.clone()).unwrap_or_default(),
            admin,
            can_invite: admin || room.as_ref().is_some_and(|r| r.others_invite),
            reqs,
            vote,
            last_vote: room.as_ref().filter(|r| r.vote.is_none()).and_then(|r| match &r.last_vote_kind {
                Some((ok, k)) => Some(if *ok { t(&format!("Aprobado: {}", vote_text(k)), &format!("Passed: {}", vote_text(k))) } else { t(&format!("Rechazado: {}", vote_text(k)), &format!("Rejected: {}", vote_text(k))) }),
                None => r.last_vote.clone(),
            }),
            chat,
            me_label,
            chat_input: &mut chat_input,
            notice: notice.map(|n| n.0),
            games: cards,
            search: &mut search,
            in_game,
            notices: 0,
        };
        let mut act = None;
        egui::Area::new(egui::Id::new("p5_sala")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(screen));
            act = scr.ui(&mut ui, data, input);
        });
        self.chat_input = chat_input;
        self.search = search;
        // pestañas que aún son clásicas: dentro de la zona de la pestaña
        let l = p5::Lienzo::fit(screen);
        let cr = p5::sala::content_rect(&l);
        if (2..=4).contains(&tab) || self.p5_sala_invite {
            let saved = ctx.global_style().visuals.clone();
            ctx.set_visuals(egui::Visuals::dark());
            egui::Area::new(egui::Id::new("p5_sala_cls")).order(egui::Order::Foreground).fixed_pos(cr.min).show(ctx, |ui| {
                ui.set_width(cr.width());
                ui.set_max_width(cr.width());
                egui::Frame::new().fill(Color32::from_rgb(0x0B, 0x0B, 0x0D)).inner_margin(12.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(("sala_cls", tab, self.p5_sala_invite)).max_height(cr.height() - 24.0).show(ui, |ui| {
                        if self.p5_sala_invite {
                            ui.label(RichText::new(t("INVITAR", "INVITE")).size(26.0).strong().color(Color32::WHITE));
                            if ui.button(t("‹ Volver a la partida (Esc)", "‹ Back to the game (Esc)")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.p5_sala_invite = false;
                            }
                            ui.add_space(8.0);
                            self.invite_controls(ui, admin);
                        } else {
                            match tab {
                                2 => self.picture_and_sound(ui, status),
                                3 => self.remote_pc_tab(ui),
                                _ => {
                                    if self.screen != Screen::Menu {
                                        self.header(ui);
                                        ui.separator();
                                    }
                                    self.overlay_app(ui, cr.width() - 24.0, cr.height() - 40.0);
                                }
                            }
                        }
                    });
                });
            });
            ctx.set_visuals(saved);
        }
        // desconectar (con juego abierto, se confirma)
        let mut quit = false;
        if self.p5_sala_disc {
            let b = [t("DESCONECTAR", "DISCONNECT"), t("CANCELAR", "CANCEL")];
            let title = t(&format!("¿Desconectar de {to}?"), &format!("Disconnect from {to}?"));
            let body = t(&format!("Se cerrará «{}». Lo que no esté guardado se perderá.", status.name), &format!("«{}» will close. Anything unsaved will be lost.", status.name));
            match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "desconectar", tag: &t("DESCONECTAR", "DISCONNECT"), title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
                Some(0) => {
                    quit = true;
                    self.p5_sala_disc = false;
                }
                Some(_) => self.p5_sala_disc = false,
                None => {}
            }
        }
        let mut close = close_o && !self.p5_sala_disc;
        match act {
            None => {}
            Some(Action::Close) => {
                if self.p5_sala_invite {
                    self.p5_sala_invite = false;
                } else {
                    close = true;
                }
            }
            Some(Action::Tab(i)) => {
                self.p5_sala_invite = false;
                if i == 4 && self.ov_tab != 4 {
                    self.screen = Screen::Menu;
                }
                self.ov_tab = i as u8;
            }
            Some(Action::Disconnect) => {
                if in_game {
                    self.p5_sala_disc = true;
                } else {
                    quit = true;
                }
            }
            Some(Action::Room(c)) => {
                if let RoomCmd::Approve { id, .. } = &c {
                    sh.lock().unwrap().join_asks.retain(|(i, _, _)| i != id);
                }
                self.send(Cmd::Room(c));
            }
            Some(Action::Profile(u)) => {
                self.ov_tab = 4;
                self.open_profile(u);
            }
            Some(Action::Chat(m)) => self.send(Cmd::Chat(m)),
            Some(Action::Invite) => self.p5_sala_invite = true,
            Some(Action::Launch(name)) => {
                if let Some(g) = games.iter().find(|g| g.name == name).cloned() {
                    self.launch_or_vote(&g);
                }
            }
            Some(Action::Controls) => self.open_controls(&status.name),
            Some(Action::CloseGame) => {
                self.send(Cmd::Close);
                self.overlay_to_window(ctx);
                return;
            }
        }
        if quit {
            if let Some(s) = &self.shared {
                s.lock().unwrap().quit = true;
            }
            self.user_quit = true;
            close = true;
        }
        if close {
            self.p5_sala = None;
            self.p5_sala_invite = false;
            self.toggle_overlay_user(ctx, false);
        }
    }

    /// zp_sesion · fin de sesión (en la ventana principal, tras desconectar).
    pub(super) fn sesion_p5(&mut self, ui: &mut egui::Ui) {
        let Some(end) = self.p5_end.clone() else { return };
        let ctx = ui.ctx().clone();
        let xp = crate::xp::get("").unwrap_or_default();
        let mut lines: Vec<(String, i64)> = xp["ledger"].as_array().map(|a| a.iter().filter(|e| e["ts"].as_u64().unwrap_or(0) >= end.since).map(|e| (e["text"].as_str().unwrap_or("").to_string(), e["xp"].as_i64().unwrap_or(0))).collect()).unwrap_or_default();
        if lines.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            lines = vec![("Tiempo jugado".into(), 134), ("Con amigos".into(), 34), ("Racha de 5 días".into(), 20), ("Medallas nuevas".into(), 50)];
        }
        let scr = self.p5_end_scr.get_or_insert_with(|| Box::new(p5::sesion::Sesion::new(&ctx)));
        let mut level = (xp["level"].as_u64(), xp["xp"].as_u64(), xp["from"].as_u64(), xp["to"].as_u64());
        if level.0.is_none() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            level = (Some(12), Some(5450), Some(5184), Some(6084));
        }
        let level = match level { (Some(a), Some(b), Some(c), Some(e)) => Some((a as u32, b, c, e)), _ => None };
        let d = p5::sesion::Data { game: end.game.clone(), level, pc: end.pc.clone(), secs: end.secs, people: end.people.clone(), image: end.image.clone(), xp: lines };
        if scr.ui(ui, &d) {
            self.p5_end = None;
            self.p5_end_scr = None;
            self.screen = Screen::Menu;
        }
    }
}

impl App {
    /// Muestra (solo con PUENTE_P5_SALA): la sala en la ventana principal con datos de ejemplo.
    pub(super) fn sala_muestra(&mut self, ctx: &egui::Context) -> bool {
        if std::env::var_os("PUENTE_P5_SESION").is_some() && self.p5_sess.is_none() && self.p5_end.is_none() && !self.p5_muestra_hecha {
            self.p5_muestra_hecha = true;
            self.p5_end = Some(SessionEnd { game: "Iron Tide".into(), pc: "PC-SALÓN".into(), secs: 8040, people: vec!["LUCÍA".into(), "ANA".into()], image: "1080p · 60 fps · 14 ms".into(), since: crate::store::now_secs() });
        }
        if std::env::var_os("PUENTE_P5_SALA").is_none() {
            return false;
        }
        if std::env::var("PUENTE_P5_SALA").as_deref() == Ok("local") {
            if self.local.is_empty() {
                self.local = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon"].iter().enumerate().map(|(i, n)| Game { id: format!("custom:{i}"), name: n.to_string(), source: "Steam".into(), ..Default::default() }).collect();
            }
            let r = ctx.content_rect();
            ctx.layer_painter(egui::LayerId::background()).rect_filled(r, 0.0, Color32::from_rgb(0x20, 0x26, 0x30));
            let mut st = crate::library::GameStatus::default();
            st.state = "jugando".into();
            st.name = "Neon Drift".into();
            self.sala_local_p5(ctx, &st);
            ctx.request_repaint_after(Duration::from_millis(33));
            return true;
        }
        if self.shared.is_none() {
            use crate::room::{MemberView, RoomView};
            let m = |id, user: &str, slot, admin, keyboard, spectator| MemberView { id, user: user.into(), device: String::new(), admin, keyboard, spectator, slot, pcs: 1, ..Default::default() };
            let room = RoomView {
                you: 2,
                members: vec![m(1, "ANA", 1, false, true, false), m(2, "JUGADOR", 2, true, false, false), m(4, "KAI", 0, false, false, true), m(5, "LUCÍA", 0, false, false, true)],
                max: 4,
                max_spectators: 4,
                status: "jugando".into(),
                game: "Iron Tide".into(),
                reserved: vec![(3, "MARCOS".into(), 105)],
                ..Default::default()
            };
            let mut g = crate::library::LibShared::default();
            g.room = Some(room);
            g.chat = vec![(1, "MARCOS".into(), "se me ha ido el wifi".into()), (2, "MARCOS".into(), "vuelvo en nada".into()), (3, "JUGADOR".into(), "no cerréis la partida".into()), (4, String::new(), "Marcos se ha desconectado · su plaza se guarda 2:00".into())];
            g.status.state = "jugando".into();
            g.status.name = "Iron Tide".into();
            g.games = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon", "Static Bloom", "North Wire", "Void Harbor"].iter().enumerate().map(|(i, n)| Game { id: format!("custom:{i}"), name: n.to_string(), source: "Steam".into(), ..Default::default() }).collect();
            self.shared = Some(std::sync::Arc::new(std::sync::Mutex::new(g)));
            self.connected_to = Some("PC-ESTUDIO".into());
            self.play_started = Some(("Iron Tide".into(), std::time::Instant::now() - Duration::from_secs(4325)));
        }
        let (games, status) = self.shared.as_ref().map(|s| {
            let g = s.lock().unwrap();
            (g.games.clone(), g.status.clone())
        }).unwrap_or_default();
        let bg = ctx.layer_painter(egui::LayerId::background());
        let r = ctx.content_rect();
        bg.rect_filled(r, 0.0, Color32::from_rgb(0x20, 0x26, 0x30));
        for i in 0..12 {
            let y = r.top() + r.height() * (0.55 + i as f32 * 0.04);
            bg.line_segment([Pos2::new(r.left(), y), Pos2::new(r.right(), y)], egui::Stroke::new(1.0, Color32::from_rgb(0x30, 0x38, 0x44)));
        }
        self.sala_p5(ctx, &games, &status, false);
        true
    }
}

impl App {
    /// La sala nueva en la sesión local (el dueño juega en este PC y los demás se unen).
    /// Devuelve true si hay que cerrar el overlay.
    pub(super) fn sala_local_p5(&mut self, ctx: &egui::Context, status: &crate::library::GameStatus) -> bool {
        use p5::sala::{Action, GameCard, Player, Req};
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        let room = self.host.as_ref().and_then(|h| h.room_view());
        let asks = self.host.as_ref().map(|h| h.join_asks()).unwrap_or_default();
        let chat = self.host.as_ref().map(|h| h.chat_lines()).unwrap_or_default();
        let chat: Vec<(String, String)> = chat.iter().rev().take(30).rev().cloned().collect();
        let in_game = matches!(status.state.as_str(), "abriendo" | "jugando");
        let avatars = room.as_ref().map(|r| self.room_avatars(ctx, r)).unwrap_or_default();
        let mut players: Vec<Player> = room.as_ref().map(|r| r.members.iter().map(|m| Player {
            id: m.id,
            name: m.label(),
            sub: if m.id == r.you { t("tú", "you") } else if m.pcs > 1 { m.device.clone() } else { String::new() },
            user: m.user.clone(),
            slot: m.slot,
            admin: m.admin,
            keyboard: m.keyboard,
            spectator: m.spectator,
            muted: m.muted,
            me: m.id == r.you,
            queued: m.queued,
            avatar: avatars.get(&m.user).cloned(),
        }).collect()).unwrap_or_default();
        if players.is_empty() {
            // (solo tú por ahora)
            let tex = self.avatar_tex(ctx);
            players.push(Player { id: 0, name: if self.prof.name.is_empty() { "JUGADOR".into() } else { self.prof.name.clone() }, sub: t("tú", "you"), user: String::new(), slot: 1, admin: true, keyboard: true, spectator: false, muted: false, me: true, queued: 0, avatar: tex });
        }
        let mut reqs: Vec<Req> = asks.iter().map(|(id, label)| Req { text: t(&format!("«{label}» quiere unirse a la partida"), &format!("«{label}» wants to join the game")), yes: RoomCmd::Approve { id: *id, ok: true }, no: RoomCmd::Approve { id: *id, ok: false } }).collect();
        if let Some(r) = &room {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Req { text: t(&format!("«{}» quiere jugar", m.label()), &format!("«{}» wants to play", m.label())), yes: RoomCmd::Role { id: m.id, spectator: false }, no: RoomCmd::Deny { id: m.id } }
                } else {
                    Req { text: t(&format!("«{}» pide el teclado", m.label()), &format!("«{}» asks for the keyboard", m.label())), yes: RoomCmd::Keyboard { id: m.id }, no: RoomCmd::Deny { id: m.id } }
                });
            }
        }
        let vote = room.as_ref().and_then(|r| r.vote.as_ref().map(|v| {
            let what = v.kind.as_ref().map(vote_text).unwrap_or_else(|| v.text.clone());
            (t(&format!("{} propone {what} · sí {}/{} · {} s", v.by, v.yes, v.needed, v.secs_left), &format!("{} proposes to {what} · yes {}/{} · {} s", v.by, v.yes, v.needed, v.secs_left)), true, v.mine)
        }));
        let mut games = self.local.clone();
        crate::library::sort_games(&mut games, 1);
        let cards: Vec<GameCard> = games.iter().take(120).map(|g| GameCard { name: g.name.clone(), tex: self.local_tex(ctx, &g.id), playing: in_game && g.name == status.name }).collect();
        let me_label = self.prof.name.clone();
        let mut chat_input = std::mem::take(&mut self.chat_input);
        let mut search = std::mem::take(&mut self.search);
        let tab = match self.ov_tab { 0 | 1 => self.ov_tab as usize, _ => 4 };
        let screen = ctx.content_rect();
        let input = !self.p5_sala_disc && self.ctl.is_none();
        let scr = self.p5_sala.get_or_insert_with(|| Box::new(p5::sala::Sala::new(ctx)));
        scr.tab = tab;
        let data = p5::sala::Data {
            local: true,
            game: if in_game { status.name.clone() } else { String::new() },
            pc: if muestra { "PC-Salón".into() } else { crate::account::my_label() },
            time: String::new(),
            role: t("TÚ TIENES EL TECLADO · ERES EL DUEÑO", "YOU HAVE THE KEYBOARD · YOU'RE THE OWNER"),
            stats: Vec::new(),
            status: room.as_ref().map(|r| r.status.clone()).unwrap_or_default(),
            closed: room.as_ref().is_some_and(|r| r.closed),
            max: room.as_ref().map(|r| r.max).unwrap_or(4),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(0),
            pads_locked: self.host.as_ref().is_some_and(|h| h.pads_locked()),
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite),
            players,
            reserved: room.as_ref().map(|r| r.reserved.clone()).unwrap_or_default(),
            admin: true,
            can_invite: true,
            reqs,
            vote,
            last_vote: room.as_ref().filter(|r| r.vote.is_none()).and_then(|r| match &r.last_vote_kind {
                Some((ok, k)) => Some(if *ok { t(&format!("Aprobado: {}", vote_text(k)), &format!("Passed: {}", vote_text(k))) } else { t(&format!("Rechazado: {}", vote_text(k)), &format!("Rejected: {}", vote_text(k))) }),
                None => r.last_vote.clone(),
            }),
            chat,
            me_label,
            chat_input: &mut chat_input,
            notice: None,
            games: cards,
            search: &mut search,
            in_game,
            notices: 0,
        };
        let mut act = None;
        egui::Area::new(egui::Id::new("p5_sala")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(screen));
            act = scr.ui(&mut ui, data, input);
        });
        self.chat_input = chat_input;
        self.search = search;
        // la app (pestaña BRIDGE;GATE) e Invitar, aún clásicas, dentro de la zona de la pestaña
        let l = p5::Lienzo::fit(screen);
        let cr = p5::sala::content_rect(&l);
        if tab == 4 || self.p5_sala_invite {
            let saved = ctx.global_style().visuals.clone();
            ctx.set_visuals(egui::Visuals::dark());
            egui::Area::new(egui::Id::new("p5_sala_cls")).order(egui::Order::Foreground).fixed_pos(cr.min).show(ctx, |ui| {
                ui.set_width(cr.width());
                ui.set_max_width(cr.width());
                egui::Frame::new().fill(Color32::from_rgb(0x0B, 0x0B, 0x0D)).inner_margin(12.0).show(ui, |ui| {
                    egui::ScrollArea::vertical().id_salt(("sala_lcls", tab, self.p5_sala_invite)).max_height(cr.height() - 24.0).show(ui, |ui| {
                        if self.p5_sala_invite {
                            ui.label(RichText::new(t("INVITAR", "INVITE")).size(26.0).strong().color(Color32::WHITE));
                            if ui.button(t("‹ Volver a la partida (Esc)", "‹ Back to the game (Esc)")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.p5_sala_invite = false;
                            }
                            ui.add_space(8.0);
                            self.invite_controls(ui, true);
                        } else {
                            if self.screen != Screen::Menu {
                                self.header(ui);
                                ui.separator();
                            }
                            self.overlay_app(ui, cr.width() - 24.0, cr.height() - 40.0);
                        }
                    });
                });
            });
            ctx.set_visuals(saved);
        }
        // terminar la sesión (se confirma)
        let mut end = false;
        if self.p5_sala_disc {
            let b = [t("TERMINAR", "END"), t("CANCELAR", "CANCEL")];
            let title = t("¿Terminar la sesión?", "End the session?");
            let body = t("Los que se hayan unido saldrán. El juego sigue abierto en este PC.", "Everyone who joined will leave. The game stays open on this PC.");
            match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "terminar_local", tag: &t("TERMINAR SESIÓN", "END SESSION"), title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
                Some(0) => {
                    end = true;
                    self.p5_sala_disc = false;
                }
                Some(_) => self.p5_sala_disc = false,
                None => {}
            }
        }
        let mut close = false;
        match act {
            None => {}
            Some(Action::Close) => {
                if self.p5_sala_invite {
                    self.p5_sala_invite = false;
                } else {
                    close = true;
                }
            }
            Some(Action::Tab(i)) => {
                self.p5_sala_invite = false;
                if i == 4 && self.ov_tab != 4 {
                    self.screen = Screen::Menu;
                }
                self.ov_tab = i as u8;
            }
            Some(Action::Disconnect) => self.p5_sala_disc = true,
            Some(Action::Room(RoomCmd::Approve { id, ok })) => {
                if let Some(h) = &self.host {
                    h.answer_ask(id, ok);
                }
            }
            Some(Action::Room(c)) => {
                if let Some(h) = &self.host {
                    h.room_cmd(c);
                }
            }
            Some(Action::Profile(u)) => {
                self.ov_tab = 4;
                self.open_profile(u);
            }
            Some(Action::Chat(m)) => {
                if let Some(h) = &self.host {
                    if let Err(e) = h.local_chat(&m) {
                        self.msg = e;
                    }
                }
            }
            Some(Action::Invite) => self.p5_sala_invite = true,
            Some(Action::Launch(name)) => {
                if let Some(g) = games.iter().find(|g| g.name == name) {
                    backend::launch_local(&g.id);
                }
            }
            Some(Action::Controls) => self.open_controls(&status.name),
            Some(Action::CloseGame) => backend::close_local_game(),
        }
        if end {
            if let Some(h) = &self.host {
                h.local_stop();
            }
            self.p5_sala = None;
            self.set_overlay(ctx, false);
            return false;
        }
        if close {
            self.p5_sala = None;
            self.p5_sala_invite = false;
        }
        close
    }
}
