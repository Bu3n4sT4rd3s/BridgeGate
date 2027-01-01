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
    /// Juegos jugados durante la sesión (en orden) y a los cuántos segundos empezó cada uno.
    pub games: Vec<(String, u64)>,
    pub since: u64,
}

impl App {
    /// Lleva la cuenta de la sesión en este PC (soy el anfitrión), para el resumen al terminarla.
    pub(super) fn track_local_session(&mut self) {
        let view = self.host.as_ref().filter(|h| h.local_id().is_some()).map(|h| h.room_view());
        match (&mut self.p5_local, view) {
            (None, Some(_)) => self.p5_local = Some((std::time::Instant::now(), crate::store::now_secs(), Vec::new(), Vec::new())),
            (Some(s), Some(view)) => {
                if let Some(v) = view {
                    for m in v.members.iter().filter(|m| m.id != v.you) {
                        let n = m.label();
                        if !s.2.contains(&n) {
                            s.2.push(n);
                        }
                    }
                }
                let st = backend::game_status();
                if st.state == "jugando" && !st.name.is_empty() && !s.3.iter().any(|g| g.0 == st.name) {
                    s.3.push((st.name.clone(), s.0.elapsed().as_secs()));
                }
            }
            (Some(_), None) => {
                let (t0, since, people, games) = self.p5_local.take().unwrap();
                if t0.elapsed().as_secs() >= 20 && p5_style() && self.p5_end.is_none() {
                    let game = games.first().map(|g| g.0.clone()).unwrap_or_default();
                    self.p5_end = Some(SessionEnd { game, pc: tx!("Este PC", "This PC"), secs: t0.elapsed().as_secs(), people, image: String::new(), games, since });
                    self.p5_end_scr = None;
                }
            }
            (None, None) => {}
        }
    }

    /// Lleva la cuenta de la sesión (para el resumen al desconectar).
    pub(super) fn track_session(&mut self) {
        let playing = matches!(self.conn, Conn::Playing);
        match (&mut self.p5_sess, playing) {
            (None, true) => {
                self.p5_sess = Some((std::time::Instant::now(), crate::store::now_secs(), self.connected_to.clone().unwrap_or_default(), Vec::new(), String::new()));
            }
            (Some(s), true) => {
                if let Some(sh) = &self.shared {
                    self.p5_sess_host_end = sh.lock().unwrap().host_ended;
                }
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
                // juegos jugados (en el 5.º campo, separados por \n)
                if let Some(sh) = &self.shared {
                    let st = sh.lock().unwrap().status.clone();
                    if st.state == "jugando" && !st.name.is_empty() && !s.4.split('\n').any(|g| g.split('\u{1f}').next() == Some(st.name.as_str())) {
                        if !s.4.is_empty() {
                            s.4.push('\n');
                        }
                        s.4.push_str(&format!("{}\u{1f}{}", st.name, s.0.elapsed().as_secs()));
                    }
                }
            }
            (Some(_), false) => {
                let (t0, since, pc, people, games) = self.p5_sess.take().unwrap();
                // (al salir yo o al terminarla el otro PC; no si se ha cortado la conexión)
                let ended = std::mem::take(&mut self.p5_sess_host_end) || self.shared.as_ref().is_some_and(|sh| sh.lock().unwrap().host_ended);
                if (self.user_quit || ended) && t0.elapsed().as_secs() >= 20 && p5_style() {
                    let games: Vec<(String, u64)> = games.split('\n').filter(|g| !g.is_empty()).map(|g| { let mut it = g.split('\u{1f}'); (it.next().unwrap_or_default().to_string(), it.next().and_then(|n| n.parse().ok()).unwrap_or(0)) }).collect();
                    self.p5_end = Some(SessionEnd { game: self.play_started.as_ref().map(|p| p.0.clone()).unwrap_or_default(), pc, secs: t0.elapsed().as_secs(), people, image: String::new(), games, since });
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
        let banners: std::collections::HashMap<String, egui::TextureHandle> = room.as_ref().map(|r| r.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter().filter_map(|u| self.user_banner_tex(ctx, &u).or_else(|| self.muestra_banner(ctx, &u)).map(|t| (u, t))).collect();
        let frames: std::collections::HashMap<String, Vec<egui::Color32>> = room.as_ref().map(|r| r.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter().map(|u| { let f = self.user_frame(&u); (u, f) }).collect();
        let (players, admin, me_label, role) = match &room {
            Some(r) => {
                let players: Vec<Player> = r.members.iter().map(|m| Player {
                    id: m.id,
                    name: m.shown(),
                    // (el PC va debajo del nombre, no al lado)
                    sub: if m.id == r.you { format!("{} · {}", t("tú", "you"), m.device) } else { m.device.clone() },
                    user: m.user.clone(),
                    slot: m.slot,
                    admin: m.admin,
                    keyboard: m.keyboard,
                    spectator: m.spectator,
                    muted: m.muted,
                    me: m.id == r.you,
                    queued: m.queued,
                    avatar: avatars.get(&m.user).cloned(),
                    banner: banners.get(&m.user).cloned(),
                    frame: frames.get(&m.user).cloned().unwrap_or_default(),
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
        let mut reqs: Vec<Req> = asks.iter().map(|(id, label, _)| Req { text: t(&format!("«{label}» quiere unirse a la sala"), &format!("«{label}» wants to join the room")), yes: RoomCmd::Approve { id: *id, ok: true }, no: RoomCmd::Approve { id: *id, ok: false } }).collect();
        if let (Some(r), true) = (&room, admin) {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Req { text: t(&format!("«{}» quiere jugar", m.shown()), &format!("«{}» wants to play", m.shown())), yes: RoomCmd::Role { id: m.id, spectator: false }, no: RoomCmd::Deny { id: m.id } }
                } else {
                    Req { text: t(&format!("«{}» pide el teclado", m.shown()), &format!("«{}» asks for the keyboard", m.shown())), yes: RoomCmd::Keyboard { id: m.id }, no: RoomCmd::Deny { id: m.id } }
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
        let reserved_tex = room.as_ref().map(|r| self.reserved_tex(ctx, r)).unwrap_or_default();
        let scr = self.p5_sala.get_or_insert_with(|| Box::new(p5::sala::Sala::new(ctx)));
        scr.tab = tab;
        let data = p5::sala::Data {
            local: false,
            covered: self.p5_sala_invite,
            game: if in_game { status.name.clone() } else { String::new() },
            pc: to.clone(),
            time,
            role,
            stats: if stats.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() { vec!["RETRASO 14 MS · FPS 60".into(), "MBPS 24 · PÉRDIDA 0,1 %".into(), "CALIDAD AUTOMÁTICA · 1080P".into()] } else { stats },
            code: sh.lock().unwrap().room_code.clone().or_else(|| std::env::var_os("PUENTE_P5_MUESTRA").map(|_| "BG-704K".into())),
            status: room.as_ref().map(|r| r.status.clone()).unwrap_or_default(),
            closed: room.as_ref().is_some_and(|r| r.closed),
            max: room.as_ref().map(|r| r.max).unwrap_or(4),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(0),
            pads_locked: room.as_ref().is_some_and(|r| r.pads_locked),
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite),
            players,
            reserved: room.as_ref().map(|r| r.reserved.clone()).unwrap_or_default(),
            reserved_tex,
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
        // pestañas con formulario e Invitar
        if self.p5_sala_invite {
            self.sala_tab_p5(ctx, 6, status, input, admin, false);
        } else if (2..=4).contains(&tab) {
            self.sala_tab_p5(ctx, tab, status, input, admin, false);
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
                // (el perfil solo se pinta en la ventana)
                self.overlay_to_window(ctx);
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
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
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
            level = (Some(12), Some(5250), Some(5184), Some(6084)); // (sube de nivel en esta sesión)
        }
        let level = match level { (Some(a), Some(b), Some(c), Some(e)) => Some((a as u32, b, c, e)), _ => None };
        // medallas conseguidas (o subidas de nivel) desde que empezó la sesión
        let mut medals: Vec<(String, String, u8, u8)> = xp["badges"].as_array().map(|a| a.iter().filter(|b| b["tier"].as_u64().unwrap_or(0) > 0 && b["ts"].as_u64().unwrap_or(0) >= end.since).map(|b| (b["id"].as_str().unwrap_or("").to_string(), b["name"].as_str().unwrap_or("").to_string(), b["tier"].as_u64().unwrap_or(1) as u8, b["tiers"].as_u64().unwrap_or(1) as u8)).collect()).unwrap_or_default();
        if medals.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            medals = vec![("kilometros".into(), "Kilómetros".into(), 2, 3), ("rpg".into(), "Rol".into(), 1, 3)];
        }
        // clips guardados durante la sesión (se cuentan una vez)
        let clips = *self.p5_end_clips.get_or_insert_with(|| {
            let since = std::time::UNIX_EPOCH + std::time::Duration::from_secs(end.since);
            std::fs::read_dir(crate::clip::folder(true)).map(|r| r.flatten().filter(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since)).count() as u32).unwrap_or(0)
        });
        let d = p5::sesion::Data { game: end.game.clone(), level, pc: end.pc.clone(), secs: end.secs, people: end.people.clone(), games: end.games.clone(), since: end.since, clips, medals, xp: lines };
        let atlas = self.p5_atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        if scr.ui(ui, &d, atlas) {
            let medals = scr.to_medals;
            self.p5_end_clips = None;
            self.p5_end = None;
            self.p5_end_scr = None;
            self.screen = Screen::Menu;
            if medals {
                self.screen = Screen::Profile;
                self.p5_psub = 1;
            }
        }
    }
}

impl App {
    /// Muestra (solo con PUENTE_P5_SALA): la sala en la ventana principal con datos de ejemplo.
    pub(super) fn sala_muestra(&mut self, ctx: &egui::Context) -> bool {
        if std::env::var_os("PUENTE_P5_SESION").is_some() && super::muestra_lista() && self.p5_sess.is_none() && self.p5_end.is_none() && !self.p5_muestra_hecha {
            self.p5_muestra_hecha = true;
            self.p5_end = Some(SessionEnd { game: "Iron Tide".into(), pc: "PC-SALÓN".into(), secs: 8040, people: vec!["LUCÍA".into(), "ANA".into()], image: String::new(), games: vec![("Iron Tide".into(), 0), ("Neon Drift".into(), 4900)], since: crate::store::now_secs() - 8040 });
        }
        // Muestra (solo con PUENTE_P5_MUESTRA): abrir una pantalla directamente para grabarla.
        if std::env::var_os("PUENTE_P5_MUESTRA").is_some() && !self.p5_muestra_ir && super::muestra_lista() {
            if let Ok(v) = std::env::var("PUENTE_P5_IR") {
                self.p5_muestra_ir = true;
                let to = match v.as_str() {
                    "accesos" => Screen::Access,
                    "menu" => Screen::Menu,
                    "anadir" => Screen::AddPc,
                    "ajustes" => Screen::Settings(0),
                    "perfil" => Screen::Profile,
                    "conectar" => Screen::Hosts,
                    "compartir" => Screen::Clients,
                    "juego" => Screen::GameCfg("custom:0".into()),
                    "amigos" => Screen::Friends,
                    "pc" => Screen::PcCfg(crate::account::my_pcs().first().map(|p| p.id.clone()).unwrap_or_else(|| "muestra".into())),
                    "avisos" => {
                        self.p5_avisos = true;
                        Screen::Menu
                    }
                    s if s.starts_with("ajustes:") => Screen::Settings(s[8..].parse().unwrap_or(0)),
                    _ => Screen::Home,
                };
                // como una navegación normal: la pantalla nueva se crea a mitad de la transición
                self.p5_pending = Some(to);
                let secs = super::p5::trans::start(ctx);
                self.p5_sweep = Some((super::p5::Anim::new(secs), false));
                if self.local.is_empty() {
                    self.local = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon"].iter().enumerate().map(|(i, n)| Game { id: format!("custom:{i}"), name: n.to_string(), source: "Steam".into(), ..Default::default() }).collect();
                }
            }
        }
        if std::env::var_os("PUENTE_P5_SALA").is_none() || !super::muestra_lista() {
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
            let ocho = std::env::var_os("PUENTE_P5_OCHO").is_some();
            let room = if ocho {
                // (muestra de 8 jugadores, prototipo zz8_ocho ?v=ov)
                RoomView {
                    you: 6,
                    members: vec![m(1, "JUGADOR", 1, true, true, false), m(2, "ANA", 2, false, false, false), m(3, "KAI", 3, false, false, false), m(5, "IRIS", 5, false, false, false), m(6, "LEO", 6, false, true, false), m(7, "LUNA", 0, false, false, true)],
                    max: 8,
                    max_spectators: 4,
                    ps4_extra: 2,
                    status: "jugando".into(),
                    game: "Iron Tide".into(),
                    reserved: vec![(4, "MARCOS".into(), 105)],
                    ..Default::default()
                }
            } else { RoomView {
                you: 2,
                members: vec![m(1, "ANA", 1, false, true, false), m(2, "JUGADOR", 2, true, false, false), m(4, "KAI", 0, false, false, true), m(5, "LUCÍA", 0, false, false, true)],
                max: 4,
                max_spectators: 4,
                status: "jugando".into(),
                game: "Iron Tide".into(),
                reserved: vec![(3, "MARCOS".into(), 105)],
                ..Default::default()
            } };
            // (muestra) `PUENTE_P5_PLAZAS=n` con la de 8: la misma sala con n plazas (como zz11 ?n=…;
            // con menos de 6, tú pasas a J2)
            let mut room = room;
            if let Some(n) = std::env::var("PUENTE_P5_PLAZAS").ok().and_then(|v| v.parse::<u8>().ok()).filter(|_| ocho) {
                let n = n.clamp(1, 8);
                room.max = n;
                if n < 6 {
                    for mb in room.members.iter_mut() {
                        mb.slot = match mb.user.as_str() { "JUGADOR" => 1, "LEO" => 2, "ANA" => 3, "KAI" => 4, _ => mb.slot };
                    }
                    room.reserved.clear();
                }
                room.members.retain(|mb| mb.spectator || mb.slot <= n);
                room.reserved.retain(|r| r.0 <= n);
            }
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
        let banners: std::collections::HashMap<String, egui::TextureHandle> = room.as_ref().map(|r| r.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter().filter_map(|u| self.user_banner_tex(ctx, &u).or_else(|| self.muestra_banner(ctx, &u)).map(|t| (u, t))).collect();
        let frames: std::collections::HashMap<String, Vec<egui::Color32>> = room.as_ref().map(|r| r.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>()).unwrap_or_default().into_iter().map(|u| { let f = self.user_frame(&u); (u, f) }).collect();
        let mut players: Vec<Player> = room.as_ref().map(|r| r.members.iter().map(|m| Player {
            id: m.id,
            name: m.shown(),
            // (el PC va debajo del nombre, no al lado)
                    sub: if m.id == r.you { format!("{} · {}", t("tú", "you"), m.device) } else { m.device.clone() },
            user: m.user.clone(),
            slot: m.slot,
            admin: m.admin,
            keyboard: m.keyboard,
            spectator: m.spectator,
            muted: m.muted,
            me: m.id == r.you,
            queued: m.queued,
            avatar: avatars.get(&m.user).cloned(),
                    banner: banners.get(&m.user).cloned(),
                    frame: frames.get(&m.user).cloned().unwrap_or_default(),
        }).collect()).unwrap_or_default();
        if players.is_empty() {
            // (solo tú por ahora)
            let tex = self.avatar_tex(ctx);
            players.push(Player { id: 0, name: if muestra || self.prof.name.is_empty() { "JUGADOR".into() } else { self.prof.name.clone() }, sub: t("tú", "you"), user: String::new(), slot: 1, admin: true, keyboard: true, spectator: false, muted: false, me: true, queued: 0, avatar: tex, banner: self.user_banner_tex(ctx, &crate::account::my_name().unwrap_or_default()), frame: self.user_frame(&crate::account::my_name().unwrap_or_default()) });
        }
        let mut reqs: Vec<Req> = asks.iter().map(|(id, label)| Req { text: t(&format!("«{label}» quiere unirse a la sala"), &format!("«{label}» wants to join the room")), yes: RoomCmd::Approve { id: *id, ok: true }, no: RoomCmd::Approve { id: *id, ok: false } }).collect();
        if let Some(r) = &room {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Req { text: t(&format!("«{}» quiere jugar", m.shown()), &format!("«{}» wants to play", m.shown())), yes: RoomCmd::Role { id: m.id, spectator: false }, no: RoomCmd::Deny { id: m.id } }
                } else {
                    Req { text: t(&format!("«{}» pide el teclado", m.shown()), &format!("«{}» asks for the keyboard", m.shown())), yes: RoomCmd::Keyboard { id: m.id }, no: RoomCmd::Deny { id: m.id } }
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
        let reserved_tex = room.as_ref().map(|r| self.reserved_tex(ctx, r)).unwrap_or_default();
        let code_here = self.room_code_here();
        let scr = self.p5_sala.get_or_insert_with(|| Box::new(p5::sala::Sala::new(ctx)));
        scr.tab = tab;
        let data = p5::sala::Data {
            local: true,
            covered: self.p5_sala_invite,
            game: if in_game { status.name.clone() } else { String::new() },
            pc: if muestra { "PC-Salón".into() } else { crate::account::my_label() },
            time: String::new(),
            role: t("TÚ TIENES EL TECLADO · ERES EL DUEÑO", "YOU HAVE THE KEYBOARD · YOU'RE THE OWNER"),
            stats: Vec::new(),
            code: code_here,
            status: room.as_ref().map(|r| r.status.clone()).unwrap_or_default(),
            closed: room.as_ref().is_some_and(|r| r.closed),
            max: room.as_ref().map(|r| r.max).unwrap_or(4),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(0),
            pads_locked: self.host.as_ref().is_some_and(|h| h.pads_locked()),
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite),
            players,
            reserved: room.as_ref().map(|r| r.reserved.clone()).unwrap_or_default(),
            reserved_tex,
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
        // pestañas con formulario (BRIDGE;GATE) e Invitar
        if self.p5_sala_invite {
            self.sala_tab_p5(ctx, 6, status, input, true, true);
        } else if tab == 4 {
            self.sala_tab_p5(ctx, 4, status, input, true, true);
        }
        // terminar la sesión (se confirma)
        let mut end = false;
        if self.p5_sala_disc {
            let b = [t("TERMINAR", "END"), t("CANCELAR", "CANCEL")];
            let title = t("¿Terminar la sala?", "End the room?");
            let body = t("Los que se hayan unido saldrán. El juego sigue abierto en este PC.", "Everyone who joined will leave. The game stays open on this PC.");
            match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "terminar_local", tag: &t("TERMINAR SALA", "END ROOM"), title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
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
                // (el perfil solo se pinta en la ventana)
                self.overlay_to_window(ctx);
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

impl App {
    /// Overlay de muestra para el panel de colores: la sala con jugadores y chat de ejemplo (no
    /// toca ninguna sesión de verdad ni responde a nada).
    pub(super) fn tema_vista_sala(&mut self, ctx: &egui::Context) {
        use p5::sala::{GameCard, Player, Req};
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let me = crate::account::my_name().unwrap_or_default();
        let me_label = if self.prof.name.is_empty() { "JUGADOR".to_string() } else { self.prof.name.clone() };
        let (avatar, banner, frame) = (self.avatar_tex(ctx), self.user_banner_tex(ctx, &me), self.user_frame(&me));
        let pl = |id: u32, name: &str, sub: String, slot: u8, spectator: bool| Player { id, name: name.into(), sub, user: String::new(), slot, admin: false, keyboard: false, spectator, muted: false, me: false, queued: 0, avatar: None, banner: None, frame: Vec::new() };
        let mut players = vec![Player { id: 1, name: me_label.clone(), sub: t("tú · PORTÁTIL", "you · LAPTOP"), user: me, slot: 1, admin: true, keyboard: true, spectator: false, muted: false, me: true, queued: 0, avatar, banner, frame }];
        players.push(pl(2, "ANA", "PC-ESTUDIO".into(), 2, false));
        players.push(pl(3, "KAI", "MÓVIL".into(), 0, true));
        let names = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon"];
        let local = self.local.clone();
        let cards: Vec<GameCard> = if local.is_empty() {
            names.iter().enumerate().map(|(i, n)| GameCard { name: n.to_string(), tex: None, playing: i == 0 }).collect()
        } else {
            local.iter().take(12).enumerate().map(|(i, g)| GameCard { name: g.name.clone(), tex: self.local_tex(ctx, &g.id), playing: i == 0 }).collect()
        };
        let game = cards.first().map(|c| c.name.clone()).unwrap_or_default();
        let mut chat_input = String::new();
        let mut search = String::new();
        let screen = ctx.content_rect();
        let scr = self.p5_tema_sala.get_or_insert_with(|| Box::new(p5::sala::Sala::new(ctx)));
        let data = p5::sala::Data {
            local: false,
            covered: false,
            game,
            pc: "PC-SALÓN".into(),
            time: "1:12:05".into(),
            role: t("TIENES EL MANDO J1 · ERES EL ADMIN", "YOU HAVE PAD P1 · YOU'RE THE ADMIN"),
            stats: vec!["RETRASO 14 MS · FPS 60".into(), "MBPS 24 · PÉRDIDA 0,1 %".into(), "CALIDAD AUTOMÁTICA · 1080P".into()],
            code: Some("BG-704K".into()),
            status: "jugando".into(),
            closed: false,
            max: 4,
            max_spec: 4,
            pads_locked: false,
            guests_launch: false,
            others_invite: false,
            players,
            reserved: Vec::new(),
            reserved_tex: Vec::new(),
            admin: true,
            can_invite: true,
            reqs: vec![Req { text: t("«LUCÍA» quiere unirse a la sala", "«LUCÍA» wants to join the room"), yes: RoomCmd::Approve { id: 9, ok: true }, no: RoomCmd::Approve { id: 9, ok: false } }],
            vote: None,
            last_vote: None,
            chat: vec![("ANA".into(), t("¿otra partida?", "another round?")), (me_label.clone(), t("venga, la última", "ok, last one")), (String::new(), t("KAI mira la partida", "KAI is watching"))],
            me_label,
            chat_input: &mut chat_input,
            notice: None,
            games: cards,
            search: &mut search,
            in_game: true,
            notices: 2,
        };
        egui::Area::new(egui::Id::new("p5_tema_sala")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            // (de fondo, como si hubiera un juego detrás con el velo del overlay)
            let p = ui.painter();
            p.rect_filled(screen, 0.0, Color32::from_rgb(0x20, 0x26, 0x30));
            for i in 0..12 {
                let y = screen.top() + screen.height() * (0.55 + i as f32 * 0.04);
                p.line_segment([Pos2::new(screen.left(), y), Pos2::new(screen.right(), y)], egui::Stroke::new(1.0, Color32::from_rgb(0x30, 0x38, 0x44)));
            }
            p.rect_filled(screen, 0.0, Color32::from_black_alpha(120));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(screen));
            let _ = scr.ui(&mut ui, data, false);
        });
    }
}

impl App {
    /// Foto y banner de quienes se están reconectando (por plaza; su nombre como usuario).
    fn reserved_tex(&mut self, ctx: &egui::Context, r: &crate::room::RoomView) -> Vec<(u8, Option<egui::TextureHandle>, Option<egui::TextureHandle>)> {
        r.reserved.iter().map(|(slot, name, _)| (*slot, self.user_avatar_tex(ctx, name), self.user_banner_tex(ctx, name).or_else(|| self.muestra_banner(ctx, name)))).collect()
    }
}
