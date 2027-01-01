//! ZW · la sala sin juego (p5::salon) con los datos de verdad: en el PC que comparte (quien crea
//! la sala) y en el que se conecta (sustituye a «conectado a otro PC»).

use super::*;
use crate::room::{RoomCmd, RoomView, VoteKind};
use p5::salon::{Action, CodeView, Friend, Peticion, Pl, Vote};

/// (muestra) «estoy listo» sin sala de verdad.
static MUESTRA_VOTO: std::sync::Mutex<Option<(bool, std::time::Instant)>> = std::sync::Mutex::new(None);
static MUESTRA_LISTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl App {
    /// Amigos (y grupos) para el modal de invitar.
    fn salon_friends(&mut self, ctx: &egui::Context) -> (Vec<Friend>, Vec<Friend>) {
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let info = crate::account::info().unwrap_or_default();
        let mut friends: Vec<Friend> = info
            .friends
            .iter()
            .map(|f| {
                let on: Vec<&puente_proto::DeviceInfo> = f.devices.iter().filter(|d| d.online).collect();
                let game = on.iter().find_map(|d| serde_json::from_str::<serde_json::Value>(&d.status).ok().and_then(|v| v["game"].as_str().filter(|g| !g.is_empty()).map(String::from)));
                let sub = match (on.is_empty(), game) {
                    (true, _) => t("DESCONECTADO", "OFFLINE"),
                    (false, Some(g)) => t(&format!("EN LÍNEA · JUGANDO A {g}"), &format!("ONLINE · PLAYING {g}")),
                    (false, None) => t("EN LÍNEA", "ONLINE"),
                };
                (f.name.clone(), sub, !on.is_empty())
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(user, sub, online)| {
                let avatar = self.user_avatar_tex(ctx, &user);
                let name = crate::account::display_name(&user).unwrap_or_else(|| user.clone());
                Friend { id: user, name, sub, online, members: Vec::new(), avatar }
            })
            .collect();
        friends.sort_by_key(|f| !f.online);
        let groups = info
            .groups
            .iter()
            .map(|(name, members)| {
                let online = members.iter().filter(|m| friends.iter().any(|f| f.id == **m && f.online)).count();
                Friend { id: format!("\u{1}{name}"), name: t(&format!("GRUPO · {name}"), &format!("GROUP · {name}")), sub: t(&format!("GRUPO · {} PERSONAS · {online} EN LÍNEA", members.len()), &format!("GROUP · {} PEOPLE · {online} ONLINE", members.len())), online: online > 0, members: members.clone(), avatar: None }
            })
            .collect();
        (friends, groups)
    }

    /// Plazas, peticiones y votación a partir de la vista de la sala.
    #[allow(clippy::type_complexity)]
    fn salon_room(&mut self, ctx: &egui::Context, r: &RoomView, asks: &[(u32, String)], pc: &str) -> (Vec<Pl>, Vec<Peticion>, Option<Vote>, Option<(bool, String)>) {
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let avatars = self.room_avatars(ctx, r);
        let players = r
            .members
            .iter()
            .map(|m| {
                let me = m.id == r.you;
                let mut sub: Vec<String> = Vec::new();
                if me {
                    sub.push(t("TÚ", "YOU"));
                }
                if m.owner {
                    sub.push(t(&format!("ANFITRIÓN · DUEÑO DE {pc}"), &format!("HOST · OWNER OF {pc}")));
                } else if m.guest {
                    sub.push(t("CON CÓDIGO", "WITH A CODE"));
                } else if !me {
                    sub.push(t("AMIGO", "FRIEND"));
                }
                if !m.device.is_empty() && m.device != m.user {
                    sub.push(m.device.to_uppercase());
                }
                if !m.spectator && !m.keyboard && m.slot > 0 {
                    sub.push(t(&format!("MANDO {}", m.slot), &format!("PAD {}", m.slot)));
                } else if !m.spectator && m.keyboard {
                    sub.push(t("TECLADO", "KEYBOARD"));
                }
                if m.muted {
                    sub.push(t("SILENCIADO", "MUTED"));
                }
                Pl { id: m.id, name: m.shown(), sub: sub.join(" · "), user: m.user.clone(), slot: m.slot, admin: m.admin, keyboard: m.keyboard, spectator: m.spectator, me, ready: m.ready, muted: m.muted, kickable: !m.owner, avatar: avatars.get(&m.user).cloned(), pc: m.device.clone() }
            })
            .collect();
        let admin = r.i_am_admin();
        let mut reqs: Vec<Peticion> = asks.iter().map(|(id, label)| Peticion { name: label.clone(), sub: t("QUIERE ENTRAR", "WANTS TO JOIN"), yes: RoomCmd::Approve { id: *id, ok: true }, no: RoomCmd::Approve { id: *id, ok: false } }).collect();
        if admin {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Peticion { name: m.shown(), sub: t("QUIERE JUGAR", "WANTS TO PLAY"), yes: RoomCmd::Role { id: m.id, spectator: false }, no: RoomCmd::Deny { id: m.id } }
                } else {
                    Peticion { name: m.shown(), sub: t("PIDE EL TECLADO", "ASKS FOR THE KEYBOARD"), yes: RoomCmd::Keyboard { id: m.id }, no: RoomCmd::Deny { id: m.id } }
                });
            }
        }
        let voters = r.members.iter().filter(|m| !m.spectator).count() as u8;
        let vote = r.vote.as_ref().map(|v| {
            let q = match &v.kind {
                Some(VoteKind::Kick { name, .. }) => t(&format!("¿ECHAR A {name}?"), &format!("KICK {name}?")),
                Some(VoteKind::Game { name, .. }) => t(&format!("¿CAMBIAR A {name}?"), &format!("SWITCH TO {name}?")),
                None => format!("¿{}?", v.text),
            };
            Vote { question: q, by: v.by.clone(), needed: v.needed, voters, yes: v.yes, no: v.no, secs_left: v.secs_left, mine: v.mine, can: r.me().is_some_and(|m| !m.spectator) }
        });
        let result = r.last_vote_kind.as_ref().map(|(ok, k)| (*ok, vote_text(k)));
        (players, reqs, vote, result)
    }

    /// La sala sin juego. `host` = en el PC que comparte (quien la creó).
    pub(super) fn salon_p5(&mut self, ui: &mut egui::Ui, host: bool) {
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        let since = *self.p5_salon_since.get_or_insert_with(std::time::Instant::now);
        let (mut friends, mut groups) = self.salon_friends(&ctx);
        if muestra && friends.is_empty() {
            let f = |n: &str, sub: &str, on: bool| Friend { id: n.into(), name: n.into(), sub: sub.into(), online: on, members: Vec::new(), avatar: None };
            friends = vec![f("MARCOS", "EN LÍNEA · EN EL MENÚ", true), f("IRIS", "EN LÍNEA · JUGANDO A HOLLOW PEAKS", true), f("RAÚLITO_99", "AUSENTE · HACE 5 MIN", false)];
            groups = vec![Friend { id: "\u{1}jueves".into(), name: "GRUPO · LOS DEL JUEVES".into(), sub: "GRUPO · 5 PERSONAS · 2 EN LÍNEA".into(), online: true, members: vec!["MARCOS".into(), "IRIS".into()], avatar: None }];
        }
        // ---- datos de la sala
        let (room, asks, chat, games, notice, status_game): (Option<RoomView>, Vec<(u32, String)>, Vec<(String, String)>, Vec<Game>, Option<String>, String) = if host {
            let room = self.host.as_ref().and_then(|h| h.room_view());
            let asks = self.host.as_ref().map(|h| h.join_asks()).unwrap_or_default();
            let chat = self.host.as_ref().map(|h| h.chat_lines()).unwrap_or_default();
            (room, asks, chat, self.local.clone(), None, backend::game_status().name)
        } else {
            match self.shared.clone() {
                Some(sh) => {
                    let mut g = sh.lock().unwrap();
                    g.join_asks.retain(|(_, _, t)| t.elapsed() < std::time::Duration::from_secs(125));
                    if g.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > std::time::Duration::from_secs(8)) {
                        g.notice = None;
                    }
                    g.chat_unread = 0;
                    let chat = g.chat.iter().rev().take(30).rev().map(|(_, f, x)| (f.clone(), x.clone())).collect();
                    // (el nombre del juego solo cuenta si está abierto: tras cerrarse o fallar, el PC
                    // lo sigue mandando y «jugar solo» se quedaba en la sala; si falló, se dice por qué)
                    let open = matches!(g.status.state.as_str(), "abriendo" | "jugando" | "cerrando");
                    let failed = (matches!(g.status.state.as_str(), "error" | "bloqueado") && !g.status.msg.is_empty()).then(|| g.status.msg.clone());
                    let name = if open { g.status.name.clone() } else { String::new() };
                    (g.room.clone(), g.join_asks.iter().map(|(i, l, _)| (*i, l.clone())).collect(), chat, g.games.clone(), g.notice.as_ref().map(|n| n.0.clone()).or(failed), name)
                }
                None => (None, Vec::new(), Vec::new(), Vec::new(), None, String::new()),
            }
        };
        let pc = if host { if muestra { "PC-SALÓN".to_string() } else { crate::account::my_label().to_uppercase() } } else { self.connected_to.clone().unwrap_or_default().to_uppercase() };
        let (mut players, reqs, vote, vote_result) = match &room {
            Some(r) => self.salon_room(&ctx, r, &asks, &pc),
            None => (Vec::new(), Vec::new(), None, None),
        };
        let muestra_noadmin = muestra && std::env::var_os("PUENTE_P5_NOADMIN").is_some();
        // (muestra de 8 jugadores: PUENTE_P5_OCHO, prototipo zz8_ocho)
        let muestra_ocho = muestra && room.is_none() && std::env::var_os("PUENTE_P5_OCHO").is_some();
        let cast = *MUESTRA_VOTO.lock().unwrap();
        let vote = if muestra && cast.is_some_and(|(_, t)| t.elapsed().as_secs_f32() > 0.7) {
            None
        } else if muestra && vote.is_none() && std::env::var_os("PUENTE_P5_VOTO").is_some() {
            let left = 30u64.saturating_sub(since.elapsed().as_secs() % 40) as u8;
            if muestra_ocho {
                (left > 0).then(|| Vote { question: "¿CAMBIAR A RIVET RACERS?".into(), by: "ANA".into(), needed: 4, voters: 6, yes: 3, no: 1, secs_left: left, mine: None, can: true })
            } else {
                (left > 0).then(|| Vote { question: "¿ECHAR A KAI?".into(), by: "ANA".into(), needed: 2, voters: 3, yes: 1, no: 0, secs_left: left, mine: None, can: true })
            }
        } else {
            vote
        };
        let vote_result = if muestra && vote_result.is_none() && std::env::var_os("PUENTE_P5_VOTO").is_some() { Some((cast.is_some_and(|c| c.0), "echar a KAI".to_string())) } else { vote_result };
        let mut chat = chat;
        let mut reqs = reqs;
        if players.is_empty() {
            // (solo tú por ahora, o la muestra del prototipo)
            let me_name = if muestra || self.prof.name.is_empty() { "JUGADOR".to_string() } else { self.prof.name.clone() };
            let tex = self.avatar_tex(&ctx);
            if muestra {
                let mk = |id: u32, name: &str, sub: &str, slot: u8, admin: bool, kb: bool, spec: bool, me: bool| Pl { id, name: name.into(), sub: sub.into(), user: name.into(), slot, admin, keyboard: kb, spectator: spec, me, ready: false, muted: false, kickable: !admin, avatar: None, pc: "PC-SALÓN".into() };
                if muestra_ocho {
                    players = vec![mk(1, "JUGADOR", "TÚ · ANFITRIÓN · TECLADO", 1, true, true, false, true), mk(2, "ANA", "AMIGA · MANDO 2", 2, false, false, false, false), mk(3, "KAI", "CON CÓDIGO · MANDO 3", 3, false, false, false, false), mk(4, "MARCOS", "AMIGO · MANDO 4", 4, false, false, false, false), mk(5, "IRIS", "AMIGA · MANDO 5", 5, false, false, false, false), mk(6, "LEO", "AMIGO · TECLADO", 6, false, true, false, false), mk(7, "LUNA", "AMIGA", 0, false, false, true, false)];
                } else if muestra_noadmin {
                    players = vec![mk(1, "LEO", "ANFITRIÓN · DUEÑO DE PC-SALÓN", 1, true, true, false, false), mk(2, "JUGADOR", "TÚ · MANDO 2", 2, false, false, false, true), mk(3, "KAI", "CON CÓDIGO · MANDO 3", 3, false, false, false, false), mk(4, "LUNA", "AMIGA", 0, false, false, true, false)];
                } else {
                    players = vec![mk(1, "JUGADOR", "TÚ · ANFITRIÓN", 1, true, true, false, true), mk(2, "ANA", "AMIGA · MANDO 2", 2, false, false, false, false), mk(3, "KAI", "CON CÓDIGO · MANDO 3", 3, false, false, false, false), mk(4, "LUNA", "AMIGA", 0, false, false, true, false)];
                    reqs = vec![Peticion { name: "IRIS".into(), sub: "QUIERE JUGAR · AMIGA".into(), yes: RoomCmd::Approve { id: 9, ok: true }, no: RoomCmd::Approve { id: 9, ok: false } }, Peticion { name: "PC-PORTÁTIL".into(), sub: "QUIERE MIRAR · CON CÓDIGO".into(), yes: RoomCmd::Approve { id: 8, ok: true }, no: RoomCmd::Approve { id: 8, ok: false } }];
                }
                if chat.is_empty() {
                    chat = vec![(String::new(), "ANA HA ENTRADO COMO J2".into()), ("ANA".into(), "voy con el mando".into()), (String::new(), "KAI HA ENTRADO CON CÓDIGO COMO J3".into()), ("KAI".into(), "holaa".into()), ("JUGADOR".into(), "esperamos a marcos y empezamos".into())];
                }
            } else {
                players.push(Pl { id: 0, name: me_name, sub: t("TÚ · ANFITRIÓN", "YOU · HOST"), user: String::new(), slot: 1, admin: true, keyboard: true, spectator: false, me: true, ready: false, muted: false, kickable: false, avatar: tex, pc: String::new() });
            }
        }
        if muestra && room.is_none() {
            for p in players.iter_mut().filter(|p| p.me) {
                p.ready = MUESTRA_LISTO.load(std::sync::atomic::Ordering::Relaxed);
            }
        }
        let admin = match &room {
            Some(r) => r.i_am_admin(),
            None => !muestra_noadmin && host,
        };
        let admin_name = room.as_ref().and_then(|r| r.members.iter().find(|m| m.admin).map(|m| m.label())).unwrap_or_else(|| if muestra_noadmin { "LEO".into() } else { players.iter().find(|p| p.admin).map(|p| p.name.clone()).unwrap_or_default() });
        let me_label = if host { if muestra { "JUGADOR".into() } else { self.prof.name.clone() } } else { room.as_ref().and_then(|r| r.me().map(|m| m.label())).unwrap_or_default() };
        // (juegos de mis otros PCs: para saber en cuáles está cada juego)
        if !host && !games.is_empty() {
            if let Some(id) = self.own_target.clone() {
                if self.p5_pcg_saved.as_ref() != Some(&(id.clone(), games.len())) {
                    profile::set_pc_games(&id, games.iter().map(|g| (g.name.clone(), g.played)).collect());
                    self.p5_pcg_saved = Some((id, games.len()));
                }
            }
            if let Some(n) = self.p5_launch_after.clone() {
                if let Some(g) = games.iter().find(|g| g.name.eq_ignore_ascii_case(&n)).cloned() {
                    self.p5_launch_after = None;
                    self.launch_or_vote(&g);
                }
            }
        }
        let mut sorted = games.clone();
        if muestra && sorted.is_empty() {
            for (i, n) in ["Iron Tide", "Hollow Peaks", "Neon Drift", "Pixel Brawl", "Deep Station", "Sky Rally", "Grim Tales", "Rune Forge", "Frost Line", "Night Shift"].iter().enumerate() {
                sorted.push(Game { id: format!("muestra:{i}"), name: (*n).into(), source: "Steam".into(), fav: false, played: 0, last: 0, emus: vec![] });
            }
        }
        crate::library::sort_games(&mut sorted, 1);
        let game_name = self.p5_salon_game.clone().filter(|g| sorted.iter().any(|x| x.name == *g)).or_else(|| room.as_ref().map(|r| r.game.clone()).filter(|g| !g.is_empty())).or_else(|| room.as_ref().map(|r| r.picked.clone()).filter(|g| !g.is_empty() && sorted.iter().any(|x| x.name == *g))).or_else(|| (!status_game.is_empty()).then(|| status_game.clone())).unwrap_or_else(|| if muestra { "Iron Tide".into() } else { String::new() });
        let game_tex = sorted.iter().find(|g| g.name == game_name).map(|g| g.id.clone()).and_then(|id| if host { self.local_tex(&ctx, &id) } else { self.remote_texture(&ctx, &id) });
        let cards: Vec<(String, Option<egui::TextureHandle>)> = sorted.iter().take(120).map(|g| (g.name.clone(), if host { self.local_tex(&ctx, &g.id) } else { self.remote_texture(&ctx, &g.id) })).collect();
        // ---- código (solo quien creó la sala); se crea al abrirla
        let mut code_view = None;
        if host && admin {
            let scr_opts = self.p5_salon.as_ref().map(|s| s.code_opts).unwrap_or_default();
            let valid = self.p5_salon_code.as_ref().and_then(|(c, _, _)| if muestra { Some((560, 2)) } else { crate::account::code_state(c) });
            // (no hay código hasta GENERAR; si caduca o se gasta, desaparece y vuelve el botón)
            if valid.is_none() && self.p5_salon_code.as_ref().is_some_and(|c| !c.0.starts_with('-')) {
                self.p5_salon_code = None;
            }
            if let Some((c, pw, total)) = &self.p5_salon_code {
                let (left, uses_left) = if muestra { (558, 2) } else { crate::account::code_state(c).unwrap_or((0, 0)) };
                code_view = Some(CodeView { code: c.clone(), password: pw.clone(), secs_left: left, total_secs: *total, used: scr_opts.uses.saturating_sub(uses_left), uses: scr_opts.uses });
            }
        }
        let n_play = players.iter().filter(|p| !p.spectator).count();
        let n_spec = players.len() - n_play;
        let status = if host && admin {
            t(&format!("COMPARTIR :: sala abierta en {pc} · {n_play} jugadores · {n_spec} mirando"), &format!("SHARE :: room open on {pc} · {n_play} players · {n_spec} watching"))
        } else {
            let slot = players.iter().find(|p| p.me).map(|p| if p.spectator { t("mirando", "watching") } else { format!("J{}", p.slot) }).unwrap_or_default();
            if admin {
                t(&format!("SALA :: estás en {pc} · {slot} · eres admin"), &format!("ROOM :: you're on {pc} · {slot} · you're admin"))
            } else {
                t(&format!("SALA :: estás en la sala de {admin_name} ({pc}) · {slot} · no eres admin"), &format!("ROOM :: you're in {admin_name}'s room ({pc}) · {slot} · not admin"))
            }
        };
        let mut chat_input = std::mem::take(&mut self.chat_input);
        // «jugar solo»: mientras no haya juego ni escritorio, solo la lista de juegos
        let desk_on = self.shared.as_ref().is_some_and(|sh| sh.lock().unwrap().show_video);
        // (tras escoger, se sigue en la lista hasta que el juego se abre; si falla o se cierra, vuelve a ella)
        let solo_pick = !host && self.p5_solo.is_some() && status_game.is_empty() && !desk_on;
        let data = p5::salon::Data {
            admin,
            creator: host && !muestra_noadmin,
            admin_name: admin_name.clone(),
            pc: pc.clone(),
            status,
            since_secs: since.elapsed().as_secs() + if muestra { 724 } else { 0 },
            game: game_name.clone(),
            game_tex,
            players,
            max: room.as_ref().map(|r| r.max).unwrap_or(if muestra_ocho { 8 } else { 4 }),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(4),
            ps4_extra: room.as_ref().map(|r| r.ps4_extra).unwrap_or(if muestra_ocho { 2 } else { 0 }),
            reqs,
            code: code_view,
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite) || muestra && room.is_none(),
            pads_locked: room.as_ref().is_some_and(|r| r.pads_locked),
            vote,
            vote_result,
            chat,
            me_label,
            chat_input: &mut chat_input,
            friends,
            groups,
            games: cards,
            notices: self.notice_count(),
            can_invite: admin || room.as_ref().is_some_and(|r| r.others_invite) || muestra && room.is_none(),
            notice: PLAY_WARN.lock().unwrap().as_ref().filter(|w| w.1.elapsed().as_secs() < 5).map(|w| w.0.clone()).or(notice),
            solo: solo_pick,
        };
        let input = !self.p5_salon_end && self.ctl.is_none();
        let scr = self.p5_salon.get_or_insert_with(|| Box::new(p5::salon::Salon::new(&ctx)));
        // ZX · «jugar solo»: se cierra la sala a los demás y se abre directamente la lista de juegos
        let solo_now = !host && self.p5_solo == Some(false) && (admin && room.is_some() || muestra);
        if solo_now {
            scr.open_games();
        }
        let act = scr.ui(ui, data, input);
        if solo_now {
            self.p5_solo = Some(true);
            if !muestra {
                self.send(Cmd::Room(RoomCmd::Close { closed: true }));
            }
        }
        self.chat_input = chat_input;
        // ---- terminar / salir (se confirma)
        if self.p5_salon_end {
            let (tag, title, body, b) = if host {
                (t("TERMINAR SALA", "END ROOM"), t("¿Terminar la sala?", "End the room?"), t("Los que estén dentro saldrán y el código dejará de valer.", "Everyone inside will leave and the code will stop working."), [t("TERMINAR", "END"), t("CANCELAR", "CANCEL")])
            } else {
                (t("SALIR", "LEAVE"), t(&format!("¿Salir de la sala de {admin_name}?"), &format!("Leave {admin_name}'s room?")), t("Te desconectas de ese PC.", "You disconnect from that PC."), [t("SALIR", "LEAVE"), t("CANCELAR", "CANCEL")])
            };
            match p5::dialogos::alert(&ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "salon_fin", tag: &tag, title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
                Some(0) => {
                    self.p5_salon_end = false;
                    self.salon_close(host);
                    return;
                }
                Some(_) => self.p5_salon_end = false,
                None => {}
            }
        }
        let Some(act) = act else { return };
        match act {
            Action::End => self.p5_salon_end = true,
            Action::Play if {
                // (alguien que juega aún no está listo: se avisa y hay que pulsar otra vez)
                let missing: Vec<String> = room.as_ref().map(|r| r.members.iter().filter(|m| !m.admin && !m.spectator && !m.ready && m.id != r.you).map(|m| m.label()).collect()).unwrap_or_default();
                let mut w = PLAY_WARN.lock().unwrap();
                let armed = w.as_ref().is_some_and(|w| w.1.elapsed().as_secs() < 5);
                if !missing.is_empty() && !armed {
                    *w = Some((t(&format!("Falta por estar listo: {} · pulsa JUGAR otra vez para empezar igualmente", missing.join(", ")), &format!("Not ready yet: {} · press PLAY again to start anyway", missing.join(", "))), std::time::Instant::now()));
                    p5::sfx::play("aviso");
                    true
                } else {
                    *w = None;
                    false
                }
            } => {}
            Action::Play => {
                let g = sorted.iter().find(|g| g.name == game_name).cloned();
                match g {
                    None => {
                        if let Some(s) = self.p5_salon.as_mut() {
                            s.open_games();
                        }
                    }
                    Some(g) if host => backend::launch_local(&g.id),
                    Some(g) => self.launch_or_vote(&g),
                }
            }
            Action::Ready(on) if muestra && room.is_none() => MUESTRA_LISTO.store(on, std::sync::atomic::Ordering::Relaxed),
            Action::Ready(on) => self.salon_cmd(host, RoomCmd::Ready { on }),
            Action::Room(RoomCmd::Cast { yes }) if muestra && room.is_none() => *MUESTRA_VOTO.lock().unwrap() = Some((yes, std::time::Instant::now())),
            Action::Room(c) => self.salon_cmd(host, c),
            Action::Chat(m) => {
                if host {
                    if let Some(h) = &self.host {
                        if let Err(e) = h.local_chat(&m) {
                            self.msg = e;
                        }
                    }
                } else {
                    self.send(Cmd::Chat(m));
                }
            }
            Action::Invite(users, spectator) => {
                for u in users {
                    if host {
                        if let Some(h) = &self.host {
                            if let Err(e) = h.invite_friend(&u, spectator) {
                                self.msg = format!("{e:#}");
                            }
                        }
                    } else {
                        self.send(Cmd::Room(RoomCmd::Invite { to: u, spectator }));
                    }
                }
            }
            Action::NewCode(o) => self.salon_new_code(o),
            Action::DropCode => {
                crate::account::drop_codes();
                self.p5_salon_code = None;
            }
            Action::Copy(c) => {
                ctx.copy_text(c);
                p5::sfx::play("confirmar");
            }
            Action::PickGame(name) => {
                self.p5_salon_game = Some(name.clone());
                // (que lo vean los demás de la sala)
                self.salon_cmd(host, RoomCmd::Pick { name: name.clone() });
                // (ya hay un juego abierto: cambiarlo es abrir el nuevo)
                let running = self.p5_solo.is_some() || if host { matches!(backend::game_status().state.as_str(), "abriendo" | "jugando") } else { !status_game.is_empty() };
                if running {
                    if let Some(g) = sorted.iter().find(|g| g.name == name).cloned() {
                        if host {
                            backend::launch_local(&g.id);
                        } else {
                            self.launch_or_vote(&g);
                        }
                    }
                }
            }
            Action::Profile(u) => {
                if !u.is_empty() {
                    self.open_profile(u);
                }
            }
            Action::Desktop => {
                if let Some(sh) = &self.shared {
                    sh.lock().unwrap().show_video = true;
                }
                backend::set_desktop_mouse(true);
            }
            Action::Controls => {
                let g = game_name.clone();
                self.open_controls(&g);
            }
        }
    }

    fn salon_cmd(&mut self, host: bool, c: RoomCmd) {
        if host {
            if let Some(h) = &self.host {
                match c {
                    RoomCmd::Approve { id, ok } => h.answer_ask(id, ok),
                    c => h.room_cmd(c),
                }
            }
        } else {
            if let (RoomCmd::Approve { id, .. }, Some(sh)) = (&c, &self.shared) {
                sh.lock().unwrap().join_asks.retain(|(i, _, _)| i != id);
            }
            self.send(Cmd::Room(c));
        }
    }

    /// Código nuevo con las opciones elegidas (el anterior deja de valer).
    fn salon_new_code(&mut self, o: p5::salon::CodeOpts) {
        let pw = if o.password { format!("{:04}", rand::random_range(0..10000u32)) } else { String::new() };
        if std::env::var_os("PUENTE_P5_MUESTRA").is_some() && self.host.is_none() {
            self.p5_salon_code = Some(("K73Q9X".into(), pw, o.minutes as u64 * 60));
            return;
        }
        let Some(h) = &self.host else { return };
        crate::account::drop_codes();
        match h.new_code(o.minutes, o.uses, &pw, o.spectator) {
            Ok(c) => self.p5_salon_code = Some((c, pw, o.minutes as u64 * 60)),
            Err(e) => {
                self.msg = format!("{e:#}");
                // (no reintentar en cada fotograma)
                self.p5_salon_code = Some(("------".into(), String::new(), 1));
            }
        }
    }

    /// Terminar la sala (quien la creó) o salir de ella (quien se conectó).
    fn salon_close(&mut self, host: bool) {
        self.p5_salon = None;
        self.p5_salon_game = None;
        self.p5_salon_since = None;
        self.p5_salon_code = None;
        self.p5_solo = None;
        if host {
            crate::account::drop_codes();
            if let Some(h) = &self.host {
                h.local_stop();
            }
            self.p5_salon_closed = true;
        } else {
            if let Some(s) = &self.shared {
                s.lock().unwrap().quit = true;
            }
            self.user_quit = true;
            // (la conexión ya se había perdido: nadie más iba a quitar esta pantalla)
            if matches!(self.conn, Conn::Idle) && matches!(self.screen, Screen::Remote) {
                self.screen = Screen::Hosts;
            }
        }
    }
}

/// Aviso al darle a JUGAR con alguien sin estar listo (y cuándo: la segunda pulsación empieza).
static PLAY_WARN: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);

impl App {
    /// Plazas J1-J8 de la sala para la pestaña MANDOS DE LA SALA de los controles (vacía sin sala).
    pub(super) fn controls_seats(&self) -> Vec<p5::controles::Seat> {
        use p5::controles::Seat;
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let room = self.host.as_ref().and_then(|h| h.room_view()).or_else(|| self.shared.as_ref().and_then(|s| s.lock().unwrap().room.clone()));
        // (muestra de 8 jugadores, prototipo zz8 ?v=re)
        if room.is_none() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() && std::env::var_os("PUENTE_P5_OCHO").is_some() {
            let s = |slot: u8, name: &str, sub: &str, device: &str| Seat { slot, name: name.into(), sub: sub.into(), device: device.into(), closed: false };
            return vec![
                s(1, "JUGADOR", "TÚ · ANFITRIÓN", "TECLADO"),
                s(2, "ANA", "AMIGA", "MANDO 2 · 8BITDO"),
                s(3, "KAI", "CON CÓDIGO", "MANDO 3 · XBOX USB"),
                s(4, "MARCOS", "AMIGO", "MANDO 4 · DUALSENSE"),
                s(5, "IRIS", "AMIGA", "MANDO 5 · DUALSHOCK 4"),
                s(6, "LEO", "AMIGO", "TECLADO (SU PC)"),
                s(7, "", "", ""),
                s(8, "", "", ""),
            ];
        }
        let Some(r) = room else { return Vec::new() };
        let max = r.max.clamp(1, 8);
        let my_pad = crate::pads::pads().first().map(|p| p.name.to_uppercase());
        (1..=8u8)
            .map(|slot| match r.members.iter().find(|m| !m.spectator && m.slot == slot) {
                Some(m) => {
                    let me = m.id == r.you;
                    let mut sub = Vec::new();
                    if me {
                        sub.push(t("TÚ", "YOU"));
                    }
                    sub.push(if m.owner { t("ANFITRIÓN", "HOST") } else if m.guest { t("CON CÓDIGO", "WITH A CODE") } else { t("AMIGO", "FRIEND") });
                    let device = if m.keyboard {
                        t("TECLADO", "KEYBOARD")
                    } else if let (true, Some(n)) = (me, my_pad.as_ref()) {
                        t(&format!("MANDO {slot} · {n}"), &format!("PAD {slot} · {n}"))
                    } else {
                        t(&format!("MANDO {slot}"), &format!("PAD {slot}"))
                    };
                    Seat { slot, name: m.shown(), sub: sub.join(" · "), device, closed: false }
                }
                None => Seat { slot, name: String::new(), sub: String::new(), device: String::new(), closed: slot > max },
            })
            .collect()
    }
}
