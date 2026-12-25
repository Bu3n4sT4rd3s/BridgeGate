//! El resto de pantallas de la Vita: las mismas de la app (app/src/ui/p5) movidas con los datos
//! que tiene la Vita: Biblioteca (juegos de mis PCs vistos al conectarme), Amigos, Perfil (con
//! Medallas y Tareas), Ajustes (lo que aplica a la Vita), Avisos y la sala de la partida.
//! Lo que la Vita no puede hacer (compartir su pantalla, abrir juegos propios) no sale o se avisa.

use super::{App, Pantalla};
use crate::sesion::Orden;
use crate::ui::p5;
use puente_proto::AccReq;
use std::time::{Duration, Instant};

fn t(es: &str, en: &str) -> String {
    if p5::en() { en.into() } else { es.into() }
}

fn day_label(ts: u64) -> String {
    let now = crate::store::now_secs();
    let d = now.saturating_sub(ts) / 86400;
    match d {
        0 => t("hoy", "today"),
        1 => t("ayer", "yesterday"),
        n => if p5::en() { format!("{n} days ago") } else { format!("hace {n} días") },
    }
}

fn hhmm(ts: u64) -> String {
    let s = (ts as i64 + crate::xp::utc_offset()).rem_euclid(86400);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

fn miles(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn ago(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    day_label(ts)
}

impl App {
    // ───────────────────────────── Avisos ─────────────────────────────

    /// Todo lo pendiente (invitaciones, amistad, PCs que piden vincularse, contraseña).
    pub(crate) fn avisos_items(&self) -> Vec<p5::avisos::Item> {
        use p5::avisos::Item;
        let seen = |k: &str| self.vistos.contains(k);
        let mut items = Vec::new();
        let info = crate::account::info();
        for inv in crate::account::invites() {
            let k = format!("inv:{}", inv.token);
            let game = if inv.join.game.is_empty() { String::new() } else { format!(" {}", inv.join.game) };
            items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("INVITACIÓN", "INVITATION"), title: t("Invitación", "Invitation"), body: t(&format!("«{}» te invita a{game} en {}.", inv.from, inv.join.pc), &format!("«{}» invites you to{game} on {}.", inv.from, inv.join.pc)), buttons: vec![(t("UNIRME", "JOIN"), "join".into()), (t("IGNORAR", "IGNORE"), "ignore".into())] });
        }
        if let Some(i) = &info {
            for r in &i.requests_in {
                let k = format!("fr:{r}");
                items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("AMISTAD", "FRIENDS"), title: t("Petición de amistad", "Friend request"), body: t(&format!("«{r}» quiere ser tu amigo."), &format!("«{r}» wants to be your friend.")), buttons: vec![(t("ACEPTAR", "ACCEPT"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
            }
            for d in &i.link_requests {
                let k = format!("link:{}", d.id);
                items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("VINCULAR PC", "LINK PC"), title: t(&format!("El PC «{}» pide pasar a tu cuenta", d.label), &format!("The PC «{}» asks to join your account", d.label)), body: t("Acepta solo si es uno de tus PCs.", "Only accept if it's one of your PCs."), buttons: vec![(t("ACEPTAR", "ACCEPT"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
            }
            if !i.has_password && i.name.is_some() {
                items.push(Item { unread: false, key: "pw".into(), group: 2, tag: t("CUENTA", "ACCOUNT"), title: t("Tu cuenta no tiene contraseña", "Your account has no password"), body: t("Cualquiera con esta Vita podría usarla.", "Anyone with this Vita could use it."), buttons: vec![(t("PONERLE UNA", "SET ONE"), "go".into())] });
            }
        }
        for n in crate::xp::take_news_peek() {
            let k = format!("xp:{n}");
            items.push(Item { unread: !seen(&k), key: k, group: 2, tag: "XP".into(), title: n.clone(), body: String::new(), buttons: vec![(t("CERRAR", "CLOSE"), "close".into())] });
        }
        items.sort_by_key(|i| !i.unread);
        items
    }

    pub(crate) fn avisos_ui(&mut self, ui: &mut egui::Ui) {
        use p5::avisos::Action;
        let items = self.avisos_items();
        let ctx = ui.ctx().clone();
        let scr = self.avisos.get_or_insert_with(|| Box::new(p5::avisos::Avisos::new(&ctx)));
        let act = scr.ui(ui, &p5::avisos::Data { items, msg: crate::account::message() }, true);
        match act {
            None => {}
            Some(Action::Back) => self.avisos = None,
            Some(Action::MarkAll) => {
                for i in self.avisos_items() {
                    self.vistos.insert(i.key);
                }
            }
            Some(Action::Notes) => {}
            Some(Action::Button(key, b)) => {
                self.vistos.insert(key.clone());
                let (kind, rest) = key.split_once(':').unwrap_or((key.as_str(), ""));
                match (kind, b.as_str()) {
                    ("inv", b) => {
                        if let Some(inv) = crate::account::invites().into_iter().find(|i| i.token == rest) {
                            crate::account::dismiss_invite(&inv.token);
                            if b == "join" {
                                self.avisos = None;
                                self.unirse(inv.join.clone(), crate::account::GuestVia::Invite(inv.token.clone()));
                            }
                        }
                    }
                    ("fr", "yes") => crate::account::send(AccReq::FriendAdd { name: rest.to_string() }),
                    ("fr", _) => crate::account::send(AccReq::FriendRemove { name: rest.to_string() }),
                    ("link", y) => crate::account::send(AccReq::LinkAnswer { device: rest.to_string(), ok: y == "yes" }),
                    ("pw", _) => {
                        self.avisos = None;
                        self.ir(Pantalla::Ajustes);
                    }
                    ("xp", _) => crate::xp::dismiss_news(rest),
                    _ => {}
                }
            }
        }
    }

    // ───────────────────────────── Biblioteca ─────────────────────────────

    pub(crate) fn biblioteca_ui(&mut self, ui: &mut egui::Ui) {
        use p5::biblioteca::{Action, Item};
        let ctx = ui.ctx().clone();
        let mine = crate::account::my_pcs();
        let all = crate::biblio::todos();
        // pestañas por PC (TODOS, FAVORITOS, OCULTOS y luego cada PC)
        let pcs: Vec<(&String, &crate::biblio::Pc)> = all.iter().collect();
        let tab = self.bib.as_ref().map(|b| b.tab).unwrap_or(0);
        let filter = self.search.to_lowercase();
        let online = |id: &str| mine.iter().any(|m| m.id == id && m.join.is_some());
        let label = |id: &str, l: &str| mine.iter().find(|m| m.id == id).map(|m| m.label.clone()).unwrap_or_else(|| l.to_string());
        let mut items: Vec<Item> = Vec::new();
        for (i, (id, pc)) in pcs.iter().enumerate() {
            if tab >= 4 && tab != p5::biblioteca::TAB_NOT_INSTALLED && tab as usize - 4 != i {
                continue;
            }
            for g in &pc.games {
                if !(filter.is_empty() || g.name.to_lowercase().contains(&filter)) || (tab == 1 && !g.fav) {
                    continue;
                }
                let on = (label(id, &pc.label), id.to_string(), online(id));
                if let Some(it) = items.iter_mut().find(|it| it.name.eq_ignore_ascii_case(&g.name)) {
                    it.on.push(on);
                    it.played = it.played.max(g.played);
                    continue;
                }
                items.push(Item { id: format!("{id}|{}", g.id), name: g.name.clone(), source: g.source.clone(), fav: g.fav, hidden: false, played: g.played, last: ago(g.last), tex: None, here: false, on: vec![on], install: None });
            }
        }
        if tab == 2 {
            items.clear();
        }
        let mut games: Vec<crate::library::Game> = items.iter().map(|i| crate::library::Game { id: i.id.clone(), name: i.name.clone(), source: i.source.clone(), fav: i.fav, played: i.played, last: 0, emus: Vec::new() }).collect();
        crate::library::sort_games(&mut games, self.sort);
        items.sort_by_key(|i| games.iter().position(|g| g.id == i.id));
        // carátulas: solo las que se ven (alrededor del elegido)
        let sel = self.bib.as_ref().map(|b| b.elegido()).unwrap_or(0);
        for it in items.iter_mut().skip(sel.saturating_sub(2)).take(14) {
            it.tex = crate::caratulas::textura(&ctx, &it.name);
        }
        let pc_tabs: Vec<String> = if pcs.is_empty() { Vec::new() } else { std::iter::once("PS VITA".to_string()).chain(pcs.iter().map(|(id, p)| label(id, &p.label))).collect() };
        let total = items.len();
        let msg = if all.is_empty() { t("Aún no hay juegos: conéctate a uno de tus PCs y su biblioteca aparecerá aquí.", "No games yet: connect to one of your PCs and its library will show up here.") } else { self.msg.clone() };
        let notices = self.avisos_items().iter().filter(|i| i.unread).count();
        let input = self.input_ok();
        let mut search = std::mem::take(&mut self.search);
        let bib = self.bib.get_or_insert_with(|| Box::new(p5::biblioteca::Biblioteca::new(&ctx)));
        let act = bib.ui(ui, p5::biblioteca::Data { items: &items, pc_tabs: &pc_tabs, total, notices, msg, search: &mut search, sort: self.sort, uninstalled: 0 }, input);
        self.search = search;
        match act {
            None => {}
            Some(Action::Back) => self.ir(Pantalla::Inicio),
            Some(Action::Sort(s)) => self.sort = s,
            Some(Action::Play(id)) => {
                // el primer PC encendido que lo tenga
                if let Some(it) = items.iter().find(|i| i.id == id) {
                    match it.on.iter().find(|o| o.2) {
                        Some(o) => {
                            let gid = it.id.split_once('|').map(|x| x.1).unwrap_or("").to_string();
                            let pc = o.1.clone();
                            // (si ya está conectado a ese PC, se abre allí; si no, se conecta y se abre)
                            let game_id = all.get(&pc).and_then(|p| p.games.iter().find(|g| g.name.eq_ignore_ascii_case(&it.name)).map(|g| g.id.clone())).unwrap_or(gid);
                            self.jugar_en(&pc, game_id);
                        }
                        None => self.msg = t("Ningún PC con ese juego está encendido", "No PC with that game is on"),
                    }
                }
            }
            Some(Action::PlayOn(pc, name)) => {
                let gid = all.get(&pc).and_then(|p| p.games.iter().find(|g| g.name.eq_ignore_ascii_case(&name)).map(|g| g.id.clone()));
                match gid {
                    Some(g) if online(&pc) => self.jugar_en(&pc, g),
                    _ => self.msg = t("Ese PC está apagado", "That PC is off"),
                }
            }
            Some(_) => self.aviso = Some((t("NO DISPONIBLE EN LA VITA", "NOT AVAILABLE ON THE VITA"), Instant::now())),
        }
    }

    /// Abrir un juego en uno de mis PCs (conectándose si hace falta).
    fn jugar_en(&mut self, pc: &str, game_id: String) {
        if let Some(s) = self.sesion.as_ref().filter(|s| s.viva() && self.pc_sesion == pc) {
            let _ = s.ordenes.send(Orden::Abrir(game_id));
            self.ir(Pantalla::Jugando);
            return;
        }
        if self.sesion.as_ref().is_some_and(|s| s.viva()) {
            self.msg = t("Desconéctate antes del otro PC", "Disconnect from the other PC first");
            return;
        }
        self.abrir_al_conectar = Some((pc.to_string(), game_id));
        if self.conectar_a(pc) {
            self.ir(Pantalla::Conectar);
        }
    }

    // ───────────────────────────── Amigos ─────────────────────────────

    pub(crate) fn amigos_ui(&mut self, ui: &mut egui::Ui) {
        use p5::amigos::{Action, Device, Entry, Kind};
        let ctx = ui.ctx().clone();
        let info = crate::account::info().unwrap_or_default();
        let invs = crate::account::invites();
        let friend_entry = |f: &puente_proto::FriendInfo| -> Entry {
            let invite = invs.iter().find(|i| i.from.eq_ignore_ascii_case(&f.name)).map(|i| i.token.clone());
            let online = f.devices.iter().any(|d| d.online);
            let (mut game, mut badge) = (String::new(), String::new());
            let devices: Vec<Device> = f
                .devices
                .iter()
                .map(|d| {
                    let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
                    let g = v["game"].as_str().unwrap_or("").to_string();
                    let status = if !g.is_empty() {
                        if game.is_empty() {
                            game = g.clone();
                            badge = t(&format!("JUGANDO · {}/{}", v["players"].as_u64().unwrap_or(0), v["max"].as_u64().unwrap_or(0)), &format!("PLAYING · {}/{}", v["players"].as_u64().unwrap_or(0), v["max"].as_u64().unwrap_or(0)));
                        }
                        t(&format!("jugando a {g}"), &format!("playing {g}"))
                    } else {
                        t("conectado", "online")
                    };
                    Device { id: d.id.clone(), label: d.label.clone(), online: d.online, wake: d.wake, status }
                })
                .collect();
            let sub = if !game.is_empty() { t(&format!("jugando · {game}"), &format!("playing · {game}")) } else if online { t("en línea", "online") } else { t("desconectado", "offline") };
            Entry { name: f.name.clone(), sub, badge, kind: Kind::Friend { online, game, devices, together: (0, 0), invite } }
        };
        let mut friends = info.friends.clone();
        friends.sort_by_key(|f| (!f.devices.iter().any(|d| d.online), f.name.to_lowercase()));
        let online: Vec<Entry> = friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).map(friend_entry).collect();
        let all: Vec<Entry> = friends.iter().map(friend_entry).collect();
        let mut reqs: Vec<Entry> = invs.iter().map(|inv| Entry { name: inv.from.clone(), sub: t("te invita a jugar", "invites you to play"), badge: t("INVITACIÓN", "INVITE"), kind: Kind::Invite { token: inv.token.clone(), game: inv.join.game.clone(), pc: inv.join.pc.clone() } }).collect();
        reqs.extend(info.requests_in.iter().map(|r| Entry { name: r.clone(), sub: t("quiere ser tu amigo", "wants to be your friend"), badge: t("NUEVA", "NEW"), kind: Kind::Request }));
        reqs.extend(info.requests_out.iter().map(|r| Entry { name: r.clone(), sub: t("petición enviada", "request sent"), badge: String::new(), kind: Kind::Sent }));
        let groups: Vec<Entry> = info.groups.iter().map(|(g, m)| Entry { name: g.clone(), sub: m.join(" · "), badge: String::new(), kind: Kind::Group { members: m.clone() } }).collect();
        let blocked: Vec<Entry> = info.blocked.iter().map(|b| Entry { name: b.clone(), sub: t("bloqueado", "blocked"), badge: String::new(), kind: Kind::Blocked }).collect();
        let names: Vec<String> = info.friends.iter().map(|f| f.name.clone()).collect();
        let mut shown = std::collections::HashMap::new();
        for e in all.iter() {
            if let Some(n) = crate::account::public_profile(&e.name).and_then(|p| p.json["name"].as_str().map(|s| s.trim().to_string())).filter(|n| !n.is_empty()) {
                shown.insert(e.name.to_lowercase(), n);
            }
        }
        let notices = self.avisos_items().iter().filter(|i| i.unread).count();
        let input = self.input_ok();
        let mut add = std::mem::take(&mut self.f_friend);
        let mut group = std::mem::take(&mut self.f_group);
        let scr = self.amigos.get_or_insert_with(|| Box::new(p5::amigos::Amigos::new(&ctx)));
        let data = p5::amigos::Data {
            tabs: [online, all, reqs, groups, blocked],
            friends: names,
            me: info.name.clone().unwrap_or_else(|| "JUGADOR".into()),
            notices,
            msg: crate::account::message(),
            add_name: &mut add,
            group_name: &mut group,
            avatars: Default::default(),
            banners: Default::default(),
            names: shown,
        };
        let act = scr.ui(ui, data, input);
        self.f_friend = add;
        self.f_group = group;
        match act {
            None => {}
            Some(Action::Back) => self.ir(Pantalla::Inicio),
            Some(Action::Profile(_)) | Some(Action::Exceptions(_)) => self.aviso = Some((t("NO DISPONIBLE EN LA VITA", "NOT AVAILABLE ON THE VITA"), Instant::now())),
            Some(Action::Remove(u)) => crate::account::send(AccReq::FriendRemove { name: u }),
            Some(Action::Block(u)) => crate::account::send(AccReq::Block { name: u }),
            Some(Action::Unblock(u)) => crate::account::send(AccReq::Unblock { name: u }),
            Some(Action::Accept(u)) => crate::account::send(AccReq::FriendAdd { name: u }),
            Some(Action::Reject(u)) | Some(Action::Cancel(u)) => crate::account::send(AccReq::FriendRemove { name: u }),
            Some(Action::Join(tok)) => {
                if let Some(inv) = crate::account::invites().into_iter().find(|i| i.token == tok) {
                    crate::account::dismiss_invite(&tok);
                    self.unirse(inv.join.clone(), crate::account::GuestVia::Invite(tok));
                }
            }
            Some(Action::Ignore(tok)) => crate::account::dismiss_invite(&tok),
            Some(Action::Wake(dev)) => crate::account::send(AccReq::Wake { device: dev, delay_secs: 0 }),
            Some(Action::Add) => {
                let raw = self.f_friend.trim();
                let name = raw.rsplit('·').next().unwrap_or(raw).trim().trim_start_matches('@').to_string();
                crate::account::send(AccReq::FriendAdd { name });
                self.f_friend.clear();
            }
            Some(Action::SetGroup(g, m)) => {
                crate::account::send(AccReq::SetGroup { name: g, members: m });
                self.f_group.clear();
            }
        }
    }

    // ───────────────────────────── Perfil ─────────────────────────────

    pub(crate) fn perfil_ui(&mut self, ui: &mut egui::Ui) {
        use p5::perfil::{Action, Badge, Data, Xp};
        let ctx = ui.ctx().clone();
        let me = crate::account::my_name().unwrap_or_else(|| "JUGADOR".into());
        let notices = self.avisos_items().iter().filter(|i| i.unread).count();
        let input = self.input_ok();
        let x = crate::xp::get("");
        if x.is_none() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        match self.psub {
            1 => return self.medallas_ui(ui, &me, input, notices),
            3 => return self.tareas_ui(ui, input, notices),
            _ => self.psub = 0,
        }
        p5::focus_nav();
        let xp = x.as_ref().map(|x| Xp {
            level: x["level"].as_u64().unwrap_or(1),
            xp: x["xp"].as_u64().unwrap_or(0),
            from: x["from"].as_u64().unwrap_or(0),
            to: x["to"].as_u64().unwrap_or(1),
            rank: x["rank"].as_u64().unwrap_or(1) as usize,
            ranks: x["ranks"].as_u64().unwrap_or(9) as usize,
            rank_name: x["rank_name"].as_str().unwrap_or("").to_string(),
        });
        let all: Vec<serde_json::Value> = x.as_ref().and_then(|x| x["badges"].as_array().cloned()).unwrap_or_default();
        let secret = |b: &serde_json::Value| b["group"] == "saga" && b["tier"].as_u64().unwrap_or(0) == 0 || b["id"].as_str().is_some_and(|i| i.starts_with("s_")) && b["tier"].as_u64().unwrap_or(0) == 0;
        let mut got: Vec<&serde_json::Value> = all.iter().filter(|b| b["tier"].as_u64().unwrap_or(0) > 0).collect();
        got.sort_by_key(|b| std::cmp::Reverse(b["ts"].as_u64().unwrap_or(0)));
        let badges: Vec<Badge> = got.iter().take(6).map(|b| Badge { id: b["id"].as_str().unwrap_or("").into(), name: b["name"].as_str().unwrap_or("").into(), tier: b["tier"].as_u64().unwrap_or(0) as u8, tiers: b["tiers"].as_u64().unwrap_or(1) as u8 }).collect();
        let badge_count = (got.len(), all.iter().filter(|b| !secret(b)).count());
        let pp = crate::account::public_profile(&me);
        let name = pp.as_ref().and_then(|p| p.json["name"].as_str().map(String::from)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| me.clone());
        let phrase = pp.as_ref().and_then(|p| p.json["phrase"].as_str().map(String::from)).unwrap_or_default();
        let hours = x.as_ref().and_then(|x| x["hours"].as_u64()).unwrap_or(0);
        let stats = vec![
            (t("horas jugadas", "hours played"), miles(hours)),
            (t("XP esta semana", "XP this week"), miles(x.as_ref().and_then(|x| x["week_xp"].as_u64()).unwrap_or(0))),
            (t("medallas", "badges"), format!("{}/{}", badge_count.0, badge_count.1)),
            (t("juegos en tus PCs", "games on your PCs"), crate::biblio::todos().values().map(|p| p.games.len()).sum::<usize>().to_string()),
        ];
        let activity: Vec<(String, String)> = x.as_ref().and_then(|x| x["ledger"].as_array().cloned()).unwrap_or_default().iter().take(4).map(|e| (day_label(e["ts"].as_u64().unwrap_or(0)), format!("{} · +{} XP", e["text"].as_str().unwrap_or(""), e["xp"].as_u64().unwrap_or(0)))).collect();
        let playing = self.sesion.as_ref().filter(|s| s.viva()).map(|s| s.estado.lock().unwrap().status.clone()).filter(|g| g.state == "jugando");
        let data = Data {
            mine: true,
            user: me.clone(),
            name,
            phrase,
            status: match playing { Some(g) => t(&format!("jugando · {}", g.name), &format!("playing · {}", g.name)), None => t("en línea · PS Vita", "online · PS Vita") },
            online: true,
            avatar: None,
            banner: None,
            xp,
            favs: Vec::new(),
            stats,
            week: Vec::new(),
            badges,
            badge_count,
            activity,
            partners: Vec::new(),
            notices,
            friend: false,
            blocked: false,
            wake: Vec::new(),
            sessions: Vec::new(),
        };
        let atlas = self.atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        let scr = self.perfil.get_or_insert_with(|| Box::new(p5::perfil::Perfil::new(&ctx, &me)));
        let mut rows: Vec<p5::form::Row> = Vec::new();
        let (act, _) = scr.ui(ui, &data, atlas, &mut rows, input);
        match act {
            None => {}
            Some(Action::Back) => {
                self.perfil = None;
                self.ir(Pantalla::Inicio);
            }
            Some(Action::Sub(1)) | Some(Action::Medal(_)) => {
                if let Some(Action::Medal(id)) = &act {
                    let rank = x.as_ref().and_then(|x| x["rank"].as_u64()).unwrap_or(1) as usize;
                    let mut m = p5::medallas::Medallas::new(&ctx, rank);
                    m.focus = Some(id.clone());
                    self.medallas = Some(Box::new(m));
                }
                self.psub = 1;
                p5::sfx::play("abrir");
            }
            Some(Action::Sub(3)) => {
                self.psub = 3;
                p5::sfx::play("abrir");
            }
            Some(Action::Notices) => {
                self.ir(Pantalla::Inicio);
                self.avisos = Some(Box::new(p5::avisos::Avisos::new(&ctx)));
            }
            Some(_) => self.aviso = Some((t("NO DISPONIBLE EN LA VITA", "NOT AVAILABLE ON THE VITA"), Instant::now())),
        }
    }

    fn psub_back(&mut self) {
        self.psub = 0;
        if let Some(p) = self.perfil.as_mut() {
            p.replay();
        }
        p5::sfx::play("volver");
    }

    fn medallas_ui(&mut self, ui: &mut egui::Ui, user: &str, input: bool, notices: usize) {
        let ctx = ui.ctx().clone();
        let x = crate::xp::get("");
        let badges: Vec<p5::medallas::Badge> = x.as_ref().and_then(|x| x["badges"].as_array().cloned()).unwrap_or_default().iter().map(|b| p5::medallas::Badge {
            id: b["id"].as_str().unwrap_or("").into(),
            name: b["name"].as_str().unwrap_or("").into(),
            desc: b["desc"].as_str().unwrap_or("").into(),
            tier: b["tier"].as_u64().unwrap_or(0) as u8,
            tiers: b["tiers"].as_u64().unwrap_or(1) as u8,
            value: b["value"].as_u64().unwrap_or(0),
            next: b["next"].as_u64(),
            unit: b["unit"].as_str().unwrap_or("").into(),
        }).collect();
        let rank = x.as_ref().and_then(|x| x["rank"].as_u64()).unwrap_or(1) as usize;
        let d = p5::medallas::Data { badges, level: x.as_ref().and_then(|x| x["level"].as_u64()).unwrap_or(1), rank, notices, mine: true, who: user.to_string(), pinned: Vec::new() };
        let atlas = self.atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        let scr = self.medallas.get_or_insert_with(|| Box::new(p5::medallas::Medallas::new(&ctx, rank)));
        let back = scr.ui(ui, &d, atlas, input);
        // (fijar medallas en el expositor: desde el PC)
        let _ = scr.pin.take();
        if back {
            self.psub_back();
            self.medallas = None;
        }
    }

    fn tareas_ui(&mut self, ui: &mut egui::Ui, input: bool, notices: usize) {
        let ctx = ui.ctx().clone();
        let x = crate::xp::get("").map(|a| (*a).clone()).unwrap_or_default();
        let task = |v: &serde_json::Value| p5::tareas::Task {
            text: v["text"].as_str().unwrap_or("").into(),
            progress: v["progress"].as_u64().unwrap_or(0),
            target: v["target"].as_u64().unwrap_or(1),
            min: v["min"].as_bool().unwrap_or(false),
            done: v["done"].as_bool().unwrap_or(false),
            xp: v["xp"].as_u64().unwrap_or(0),
        };
        let tk = &x["tasks"];
        let d = p5::tareas::Data {
            streak: tk["streak"].as_u64().unwrap_or(0),
            bonus: tk["bonus"].as_u64().unwrap_or(0),
            daily: tk["daily"].as_array().map(|a| a.iter().map(task).collect()).unwrap_or_default(),
            weekly: tk["weekly"].as_array().map(|a| a.iter().map(task).collect()).unwrap_or_default(),
            ledger: x["ledger"].as_array().cloned().unwrap_or_default().iter().map(|e| {
                let ts = e["ts"].as_u64().unwrap_or(0);
                (day_label(ts), e["xp"].as_u64().unwrap_or(0), e["text"].as_str().unwrap_or("").to_string(), hhmm(ts))
            }).collect(),
            week_xp: x["week_xp"].as_u64().unwrap_or(0),
            notices,
        };
        let scr = self.tareas.get_or_insert_with(|| Box::new(p5::tareas::Tareas::new(&ctx)));
        if scr.ui(ui, &d, input) {
            self.psub_back();
            self.tareas = None;
        }
    }

    // ───────────────────────────── Ajustes ─────────────────────────────

    pub(crate) fn ajustes_ui(&mut self, ui: &mut egui::Ui) {
        use p5::form::{Ev, Row};
        let ctx = ui.ctx().clone();
        let tab = self.ajustes_tab;
        let mut c = crate::cfg::get();
        let info = crate::account::info().unwrap_or_default();
        let user = info.name.clone().unwrap_or_default();
        let mut keys: Vec<&str> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |k: &'static str, r: Row| {
            keys.push(k);
            rows.push(r);
        };
        const VOL: [u8; 6] = [0, 20, 40, 60, 80, 100];
        const MBPS: [u32; 5] = [3, 5, 8, 10, 15];
        let near = |v: &[u8], x: u8| v.iter().position(|y| *y >= x).unwrap_or(v.len() - 1);
        match tab {
            0 => {
                add("", Row::Group(t("TU CUENTA", "YOUR ACCOUNT")));
                add("", Row::Info { title: t("Usuario", "Username"), value: user.to_uppercase() });
                add("", Row::Info { title: t("Este equipo", "This device"), value: crate::account::my_label().to_uppercase() });
                add("", Row::Group(t("CONTRASEÑA", "PASSWORD")));
                add("pw", Row::Password { title: t("Nueva contraseña", "New password"), help: t("4 caracteres como mínimo.", "At least 4 characters."), value: self.f_pw_new.clone() });
                add("pw2", Row::Password { title: t("Repítela", "Repeat it"), help: String::new(), value: self.f_pw_new2.clone() });
                add("pw_ok", Row::Button { title: t("Cambiar la contraseña", "Change the password"), help: String::new(), label: t("CAMBIAR", "CHANGE") });
                if cfg!(any(target_os = "android", target_os = "ios")) {
                    add("", Row::Group(t("QUITAR DE MI CUENTA", "REMOVE FROM MY ACCOUNT")));
                    let label = match self.quitar_cuenta {
                        0 => t("QUITAR", "REMOVE"),
                        1 => t("¿SEGURO?", "SURE?"),
                        _ => t("QUITANDO…", "REMOVING…"),
                    };
                    add("quitar", Row::Button { title: t("Quitar este móvil de la cuenta", "Remove this phone from the account"), help: t("Dejará de ver tus PCs. Podrás volver a vincularlo o usar otra cuenta.", "It will stop seeing your PCs. You can link it again or use another account."), label });
                }
            }
            1 => {
                add("", Row::Group(t("IDIOMA", "LANGUAGE")));
                add("lang", Row::Chips { title: t("Idioma", "Language"), help: String::new(), opts: vec!["ESPAÑOL".into(), "ENGLISH".into()], cur: if c.lang == "en" { 1 } else { 0 } });
                add("", Row::Group(t("SONIDOS", "SOUNDS")));
                add("sfx", Row::Switch { title: t("Sonidos de la interfaz", "Interface sounds"), help: String::new(), on: c.sfx });
                add("sfx_vol", Row::Chips { title: t("Volumen general", "Overall volume"), help: String::new(), opts: VOL.iter().map(|v| format!("{v}")).collect(), cur: near(&VOL, c.sfx_vol) });
                add("sfx_ui", Row::Chips { title: t("Volumen de los menús", "Menu volume"), help: String::new(), opts: VOL.iter().map(|v| format!("{v}")).collect(), cur: near(&VOL, c.sfx_ui) });
                add("sfx_test", Row::Button { title: t("Probar los sonidos", "Test the sounds"), help: String::new(), label: t("PROBAR", "TEST") });
            }
            2 => {
                add("", Row::Group(t("IMAGEN", "PICTURE")));
                // (claves q_*: las de la vista previa de Ajustes)
                add("q_res", Row::Info { title: t("Resolución", "Resolution"), value: if cfg!(any(target_os = "android", target_os = "ios")) { "1280×720 · H.264 / HEVC".into() } else { "960×544 · H.264".into() } });
                add("q_fps", Row::Chips { title: t("Fotogramas", "Frame rate"), help: t("60 va más suave pero gasta más batería y Wi-Fi.", "60 is smoother but uses more battery and Wi-Fi."), opts: vec!["30 FPS".into(), "60 FPS".into()], cur: if c.fps >= 60 { 1 } else { 0 } });
                add("q_mbps", Row::Chips { title: t("Mbps máximos", "Max Mbps"), help: if cfg!(any(target_os = "android", target_os = "ios")) { t("Con Wi-Fi de 5 GHz, 10-15 va bien; con datos móviles, menos.", "On 5 GHz Wi-Fi, 10-15 works well; on mobile data, less.") } else { t("El Wi-Fi de la Vita es de 2,4 GHz: 8 es lo normal.", "The Vita's Wi-Fi is 2.4 GHz: 8 is typical.") }, opts: MBPS.iter().map(|m| format!("{m} MBPS")).collect(), cur: MBPS.iter().position(|m| *m >= c.mbps).unwrap_or(2) });
                add("stats", Row::Switch { title: t("Datos de la conexión en pantalla", "Connection info on screen"), help: if cfg!(any(target_os = "android", target_os = "ios")) { t("Abajo a la izquierda mientras juegas.", "Bottom left while you play.") } else { t("Arriba a la izquierda mientras juegas.", "Top left while you play.") }, on: c.stats });
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                {
                    add("", Row::Group(t("CONTROLES", "CONTROLS")));
                    add("rear", Row::Switch { title: t("L2/R2 en el panel trasero", "L2/R2 on the rear touchpad"), help: t("Mitad izquierda = L2, mitad derecha = R2.", "Left half = L2, right half = R2."), on: c.rear_triggers });
                }
                // (Android, spec-android: «MIS CONTROLES» también aquí, en Mandos)
                #[cfg(any(target_os = "android", target_os = "ios"))]
                {
                    add("", Row::Group(t("MANDOS", "CONTROLLERS")));
                    add("mis_controles", Row::Button { title: t("Mis controles", "My controls"), help: t("El mando táctil: posición, tamaño, opacidad y disposición.", "The touch controller: position, size, opacity and layout."), label: t("EDITAR", "EDIT") });
                }
                add("", Row::Group(t("VOZ", "VOICE")));
                add("voz", Row::Switch { title: t("Micrófono en la voz de la sala al entrar", "Microphone in room voice on join"), help: if cfg!(any(target_os = "android", target_os = "ios")) { t("Se puede cambiar en la sala (pestaña SALA).", "You can change it in the room (ROOM tab).") } else { t("Se puede cambiar en la sala (START + SELECT).", "You can change it in the room (START + SELECT).") }, on: c.voice_default });
            }
            3 => {
                add("", Row::Note { title: t("La Vita no comparte su pantalla", "The Vita doesn't share its screen"), help: t("Desde la Vita juegas en tus PCs; nadie puede jugar en la Vita desde otro equipo.", "From the Vita you play on your PCs; nobody can play on the Vita from another device.") });
            }
            4 => {
                add("", Row::Group(t("MIENTRAS JUEGAS", "WHILE YOU PLAY")));
                add("", Row::Info { title: "START + SELECT".into(), value: t("ABRE LA SALA", "OPENS THE ROOM") });
                add("", Row::Info { title: t("PANEL TRASERO", "REAR TOUCHPAD"), value: "L2 / R2".into() });
                add("", Row::Info { title: t("PANTALLA TÁCTIL", "TOUCHSCREEN"), value: t("TOCAR = PULSAR", "TAP = PRESS") });
            }
            5 => {
                add("sfx_not", Row::Switch { title: t("Sonido al llegar un aviso", "Sound when a notice arrives"), help: String::new(), on: c.sfx_notices });
            }
            _ => {
                add("", Row::Group(t("ESTA VITA", "THIS VITA")));
                add("", Row::Info { title: t("Compilación", "Build"), value: crate::update::BUILD.to_string() });
                add("", Row::Info { title: t("Servidor", "Server"), value: if crate::account::online() { t("CONECTADO", "CONNECTED") } else { t("SIN CONEXIÓN", "OFFLINE") } });
                add("", Row::Note { title: t("Registro", "Log"), help: if cfg!(target_os = "ios") { t("App Archivos → En mi iPhone → Bridge;Gate → puente.log", "Files app → On My iPhone → Bridge;Gate → puente.log") } else { "ux0:data/puente/puente.log".into() } });
                add("", Row::Group(t("ACTUALIZACIONES", "UPDATES")));
                // (iOS no deja que una app se actualice sola)
                #[cfg(target_os = "ios")]
                add("", Row::Note { title: t("Las versiones nuevas se instalan a mano", "New versions are installed by hand"), help: t("Con la misma app con la que instalaste esta.", "With the same app you used to install this one.") });
                #[cfg(not(target_os = "ios"))]
                {
                    add("avisar_ver", Row::Switch { title: t("Avisar cuando haya versión nueva", "Tell me when there's a new version"), help: t("Nunca se instala sola ni durante una partida.", "It never installs by itself or during a session."), on: c.avisar_versiones });
                    match crate::actualizar::ofrecida() {
                        Some(b) => add("act_inst", Row::Button { title: format!("{} {b}", t("Instalar la versión", "Install version")), help: if cfg!(any(target_os = "android", target_os = "ios")) { t("Se descarga y se abre el instalador de Android.", "It downloads and opens the Android installer.") } else { t("Se descarga, se instala y Bridge;Gate se vuelve a abrir.", "It downloads, installs and Bridge;Gate opens again.") }, label: t("INSTALAR", "INSTALL") }),
                        None => add("act_mirar", Row::Button { title: t("Buscar versión nueva", "Check for a new version"), help: String::new(), label: t("BUSCAR", "CHECK") }),
                    }
                }
            }
        }
        // valor de serie de cada fila (posición en sus opciones, o 0/1): lo pone la R de Ajustes
        let de = crate::cfg::Cfg::default();
        let serie: Vec<Option<usize>> = keys
            .iter()
            .map(|k| match *k {
                "sfx" => Some(de.sfx as usize),
                "sfx_vol" => Some(near(&VOL, de.sfx_vol)),
                "sfx_ui" => Some(near(&VOL, de.sfx_ui)),
                "sfx_not" => Some(de.sfx_notices as usize),
                "q_fps" => Some((de.fps >= 60) as usize),
                "q_mbps" => MBPS.iter().position(|m| *m >= de.mbps),
                "stats" => Some(de.stats as usize),
                "rear" => Some(de.rear_triggers as usize),
                "voz" => Some(de.voice_default as usize),
                "avisar_ver" => Some(de.avisar_versiones as usize),
                _ => None,
            })
            .collect();
        let claves: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
        let data = p5::ajustes::Data { tab, user, notices: self.avisos_items().iter().filter(|i| i.unread).count(), msg: if self.msg.is_empty() { crate::account::message() } else { Some((self.msg.clone(), false)) }, atajo: "", tema: "", keys: &claves, serie: &serie, capturing: false };
        let input = self.input_ok();
        let scr = self.ajustes.get_or_insert_with(|| Box::new(p5::ajustes::Ajustes::new(&ctx)));
        let (act, mut ev) = scr.ui(ui, &data, &mut rows, input);
        // R: el valor de serie, como si se hubiera elegido en la fila
        if let (Some(p5::ajustes::Action::Reset(i)), None) = (&act, &ev)
            && let Some(s) = serie.get(*i).copied().flatten()
        {
            let cambia = match rows.get_mut(*i) {
                Some(Row::Chips { cur, .. }) => std::mem::replace(cur, s) != s,
                Some(Row::Switch { on, .. }) => std::mem::replace(on, s == 1) != (s == 1),
                _ => false,
            };
            if cambia {
                p5::sfx::play("interruptor");
                ev = Some((*i, Ev::Changed));
            }
        }
        let mut save = false;
        if let Some((i, e)) = ev {
            match (&rows[i], keys[i]) {
                (Row::Password { value, .. }, "pw") => self.f_pw_new = value.clone(),
                (Row::Password { value, .. }, "pw2") => self.f_pw_new2 = value.clone(),
                (_, "pw_ok") if e == Ev::Pressed => {
                    if self.f_pw_new.chars().count() >= 4 && self.f_pw_new == self.f_pw_new2 {
                        crate::account::send(AccReq::ChangePassword { password: self.f_pw_new.clone() });
                        self.f_pw_new.clear();
                        self.f_pw_new2.clear();
                        self.msg.clear();
                        p5::sfx::play("confirmar");
                    } else {
                        self.msg = t("Las contraseñas no coinciden o son cortas.", "Passwords don't match or are too short.");
                    }
                }
                (_, "quitar") if e == Ev::Pressed => {
                    if info.devices.len() <= 1 {
                        // (el servidor borra la cuenta entera al quitar su último equipo)
                        self.msg = t("Es el único equipo de la cuenta: si lo quitas, la cuenta se borra. Vincula antes otro.", "It's the only device on the account: removing it would delete the account. Link another one first.");
                    } else if self.quitar_cuenta == 0 {
                        self.quitar_cuenta = 1;
                    } else if self.quitar_cuenta == 1
                        && let Some(yo) = crate::account::my_device_id()
                    {
                        self.quitar_cuenta = 2;
                        crate::account::send(AccReq::Unlink { device: yo });
                        p5::sfx::play("confirmar");
                    }
                }
                (Row::Chips { cur, .. }, "lang") => {
                    c.lang = if *cur == 1 { "en".into() } else { String::new() };
                    save = true;
                }
                (Row::Switch { on, .. }, "sfx") => {
                    c.sfx = *on;
                    save = true;
                }
                (Row::Chips { cur, .. }, "sfx_vol") => {
                    c.sfx_vol = VOL[*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "sfx_ui") => {
                    c.sfx_ui = VOL[*cur];
                    save = true;
                }
                (_, "sfx_test") if e == Ev::Pressed => p5::sfx::test(),
                (_, "mis_controles") if e == Ev::Pressed => {
                    self.editar_mando_ajustes = true;
                    p5::sfx::play("confirmar");
                }
                (Row::Switch { on, .. }, "sfx_not") => {
                    c.sfx_notices = *on;
                    save = true;
                }
                (Row::Chips { cur, .. }, "q_fps") => {
                    c.fps = if *cur == 1 { 60 } else { 30 };
                    save = true;
                }
                (Row::Chips { cur, .. }, "q_mbps") => {
                    c.mbps = MBPS[*cur];
                    save = true;
                }
                (Row::Switch { on, .. }, "stats") => {
                    c.stats = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "rear") => {
                    c.rear_triggers = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "voz") => {
                    c.voice_default = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "avisar_ver") => {
                    c.avisar_versiones = *on;
                    save = true;
                }
                (_, "act_mirar") if e == Ev::Pressed => crate::actualizar::mirar_ya(),
                (_, "act_inst") if e == Ev::Pressed => {
                    p5::sfx::play("confirmar");
                    crate::actualizar::offer_now();
                }
                _ => {}
            }
        }
        if save {
            crate::cfg::set(c);
        }
        match act {
            Some(p5::ajustes::Action::Back) => {
                self.msg.clear();
                self.quitar_cuenta = 0;
                self.ajustes = None;
                self.ir(Pantalla::Inicio);
            }
            Some(p5::ajustes::Action::Tab(i)) => {
                self.ajustes_tab = i;
                self.msg.clear();
                self.quitar_cuenta = 0;
            }
            _ => {}
        }
    }

    // ───────────────────────────── Sala (START + SELECT) ─────────────────────────────

    /// Abre o cierra la sala de la partida.
    pub fn sala_alternar(&mut self, ctx: &egui::Context) {
        if self.sala.is_some() {
            self.sala = None;
            self.sala_disc = false;
            p5::sfx::play("cerrar");
        } else if self.jugando_ahora() || matches!(self.pantalla, Pantalla::Jugando) {
            self.sala = Some(Box::new(p5::sala::Sala::new(ctx)));
            p5::sfx::play("abrir");
        }
    }

    pub(crate) fn sala_ui(&mut self, root: &mut egui::Ui) {
        use p5::sala::{Action, GameCard, Player, Req};
        let ctx = root.ctx().clone();
        let Some(s) = &self.sesion else { return };
        let (room, chat, games, status, notice, stats, peer, mic, voz, ordenes) = {
            let mut e = s.estado.lock().unwrap();
            if e.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(8)) {
                e.notice = None;
            }
            let cfg = e.config.as_ref().map(|c| format!("{}P · {} FPS", c.height, c.fps)).unwrap_or_default();
            let stats = vec![
                format!("{} {} MS · {cfg}", t("RETRASO", "DELAY"), e.rtt_us / 1000),
                format!("{} {:.1} · {} {:.1} %", "MBPS", e.kbps as f32 / 1000.0, t("PÉRDIDA", "LOSS"), e.loss_permille as f32 / 10.0),
            ];
            (e.room.clone(), e.chat.iter().rev().take(30).rev().map(|(_, f, x)| (f.clone(), x.clone())).collect::<Vec<_>>(), e.games.clone(), e.status.clone(), e.notice.clone().map(|n| n.0), stats, s.peer_name.clone(), s.mic.clone(), s.voz.clone(), s.ordenes.clone())
        };
        // (prueba del emulador: una sala de muestra; ver `android::muestra_sala`)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let (room, chat, games, status) = if crate::muestra_sala() { sala_de_muestra() } else { (room, chat, games, status) };
        let in_game = matches!(status.state.as_str(), "abriendo" | "jugando");
        let (players, admin, me_label, role) = match &room {
            Some(r) => {
                let players: Vec<Player> = r.members.iter().map(|m| Player {
                    id: m.id,
                    name: m.shown(),
                    sub: if m.id == r.you { format!("{} · {}", t("tú", "you"), m.device) } else { m.device.clone() },
                    user: m.user.clone(),
                    slot: m.slot,
                    admin: m.admin,
                    keyboard: m.keyboard,
                    spectator: m.spectator,
                    muted: m.muted,
                    me: m.id == r.you,
                    queued: m.queued,
                    avatar: None,
                    banner: None,
                    frame: Vec::new(),
                }).collect();
                let me = r.me();
                let role = me.map(|m| if m.spectator { t("ESPECTADOR · SOLO MIRAS", "SPECTATOR · WATCHING") } else { format!("J{} · {}", m.slot.max(1), rol_aparato()) }).unwrap_or_default();
                (players, r.i_am_admin(), me.map(|m| m.label()).unwrap_or_default(), role)
            }
            None => (Vec::new(), false, String::new(), rol_aparato()),
        };
        let mut reqs: Vec<Req> = Vec::new();
        if let (Some(r), true) = (&room, admin) {
            for m in r.members.iter().filter(|m| m.id != r.you && (m.wants_play || m.wants_keyboard)) {
                reqs.push(if m.wants_play {
                    Req { text: t(&format!("«{}» quiere jugar", m.shown()), &format!("«{}» wants to play", m.shown())), yes: crate::room::RoomCmd::Role { id: m.id, spectator: false }, no: crate::room::RoomCmd::Deny { id: m.id } }
                } else {
                    Req { text: t(&format!("«{}» pide el teclado", m.shown()), &format!("«{}» asks for the keyboard", m.shown())), yes: crate::room::RoomCmd::Keyboard { id: m.id }, no: crate::room::RoomCmd::Deny { id: m.id } }
                });
            }
        }
        let vote = room.as_ref().and_then(|r| r.vote.as_ref().map(|v| (format!("{} · {} {}/{} · {} s", v.text, t("sí", "yes"), v.yes, v.needed, v.secs_left), !r.me().is_some_and(|m| m.spectator), v.mine)));
        // (Android: la franja de la votación lleva cada dato en su sitio: spec-android §5)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let vote_meta = room.as_ref().and_then(|r| r.vote.as_ref().map(|v| (v.by.clone(), v.text.clone(), v.yes, v.needed, v.secs_left)));
        let mut sorted = games.clone();
        crate::library::sort_games(&mut sorted, 1);
        let cards: Vec<GameCard> = sorted
            .iter()
            .take(120)
            .enumerate()
            .map(|(i, g)| GameCard { name: g.name.clone(), tex: if i < 16 { crate::caratulas::textura(&ctx, &g.name) } else { None }, playing: in_game && g.name == status.name })
            .collect();
        let mut chat_input = std::mem::take(&mut self.chat_input);
        let mut search = std::mem::take(&mut self.search);
        let screen = root.max_rect();
        let input = !self.sala_disc;
        let scr = self.sala.as_mut().unwrap();
        let tab = scr.tab;
        let data = p5::sala::Data {
            local: false,
            covered: false,
            game: if in_game { status.name.clone() } else { String::new() },
            pc: peer.clone(),
            time: String::new(),
            role,
            stats,
            code: None,
            status: room.as_ref().map(|r| r.status.clone()).unwrap_or_default(),
            closed: room.as_ref().is_some_and(|r| r.closed),
            max: room.as_ref().map(|r| r.max).unwrap_or(4),
            max_spec: room.as_ref().map(|r| r.max_spectators).unwrap_or(0),
            pads_locked: room.as_ref().is_some_and(|r| r.pads_locked),
            guests_launch: room.as_ref().is_some_and(|r| r.guests_launch),
            others_invite: room.as_ref().is_some_and(|r| r.others_invite),
            players,
            reserved: room.as_ref().map(|r| r.reserved.clone()).unwrap_or_default(),
            reserved_tex: Vec::new(),
            admin,
            can_invite: false,
            reqs,
            vote,
            last_vote: room.as_ref().filter(|r| r.vote.is_none()).and_then(|r| r.last_vote.clone()),
            chat,
            me_label,
            chat_input: &mut chat_input,
            notice,
            games: cards,
            search: &mut search,
            in_game,
            notices: 0,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            micro: voz.load(std::sync::atomic::Ordering::Relaxed),
            #[cfg(any(target_os = "android", target_os = "ios"))]
            vote_meta,
        };
        let mut ui = root.new_child(egui::UiBuilder::new().max_rect(screen));
        let act = scr.ui(&mut ui, data, input);
        self.chat_input = chat_input;
        self.search = search;
        // pestañas con formulario: IMAGEN Y SONIDO, PC y BRIDGE;GATE
        if (2..=4).contains(&tab) {
            self.sala_tab(root, tab, &mic, &voz, input);
        }
        if self.sala_disc {
            let b = [t("DESCONECTAR", "DISCONNECT"), t("CANCELAR", "CANCEL")];
            let title = t(&format!("¿Desconectar de {peer}?"), &format!("Disconnect from {peer}?"));
            let body = if in_game { t(&format!("«{}» sigue abierto en el otro PC.", status.name), &format!("«{}» stays open on the other PC.", status.name)) } else { String::new() };
            match p5::dialogos::alert(&ctx, &mut self.dlg, &p5::dialogos::Spec { id: "desconectar", tag: &t("DESCONECTAR", "DISCONNECT"), title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
                Some(0) => {
                    self.sala_disc = false;
                    self.sala = None;
                    self.salir_partida();
                }
                Some(_) => self.sala_disc = false,
                None => {}
            }
        }
        match act {
            None => {}
            Some(Action::Close) => {
                self.sala = None;
            }
            Some(Action::Tab(i)) => {
                if let Some(sc) = self.sala.as_mut() {
                    sc.tab = i;
                }
                self.sala_form = None;
            }
            // (en el móvil DESCONECTAR ya pide dos toques: spec-android §4)
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Some(Action::Disconnect) => {
                self.sala = None;
                self.salir_partida();
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            Some(Action::Disconnect) => self.sala_disc = true,
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Some(Action::Micro) => {
                let on = !voz.load(std::sync::atomic::Ordering::Relaxed);
                voz.store(on, std::sync::atomic::Ordering::Relaxed);
            }
            Some(Action::Room(c)) => {
                let _ = ordenes.send(Orden::Sala(c));
            }
            Some(Action::Chat(m)) => {
                let _ = ordenes.send(Orden::Chat(m));
            }
            Some(Action::Launch(name)) => {
                if let Some(g) = games.iter().find(|g| g.name == name) {
                    let _ = ordenes.send(Orden::Abrir(g.id.clone()));
                }
            }
            Some(Action::CloseGame) => {
                let _ = ordenes.send(Orden::CerrarJuego);
            }
            // (Android: «MIS CONTROLES» = editar el mando táctil)
            #[cfg(any(target_os = "android", target_os = "ios"))]
            Some(Action::Controls) => {
                self.sala = None;
                self.editar_mando = true;
            }
            Some(_) => self.aviso = Some((t("NO DISPONIBLE EN LA VITA", "NOT AVAILABLE ON THE VITA"), Instant::now())),
        }
        ctx.request_repaint();
    }

    fn sala_tab(&mut self, root: &mut egui::Ui, tab: usize, mic: &std::sync::atomic::AtomicBool, voz: &std::sync::atomic::AtomicBool, input: bool) {
        use p5::form::{Ev, Row};
        use std::sync::atomic::Ordering;
        let mut keys: Vec<&str> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |k: &'static str, r: Row| {
            keys.push(k);
            rows.push(r);
        };
        let c = crate::cfg::get();
        match tab {
            2 => {
                add("", Row::Group(t("MICRÓFONO DE LA VITA", "VITA MICROPHONE")));
                add("voz", Row::Switch { title: t("Hablar con los demás", "Talk to the others"), help: t("Voz de la sala.", "Room voice."), on: voz.load(Ordering::Relaxed) });
                add("mic", Row::Switch { title: t("Micrófono para el juego", "Microphone for the game"), help: t("El juego del otro PC oye tu micrófono.", "The game on the other PC hears your microphone."), on: mic.load(Ordering::Relaxed) });
                add("", Row::Group(t("PANTALLA", "SCREEN")));
                add("stats", Row::Switch { title: t("Datos de la conexión", "Connection info"), help: if cfg!(any(target_os = "android", target_os = "ios")) { t("Abajo a la izquierda.", "Bottom left.") } else { t("Arriba a la izquierda.", "Top left.") }, on: c.stats });
                if !cfg!(any(target_os = "android", target_os = "ios")) {
                    add("rear", Row::Switch { title: t("L2/R2 en el panel trasero", "L2/R2 on the rear touchpad"), help: String::new(), on: c.rear_triggers });
                }
            }
            3 => {
                add("", Row::Note { title: t("Según los permisos", "Depends on permissions"), help: t("Lo que puedes hacer en el otro PC depende de los permisos que te haya dado su dueño.", "What you can do on the other PC depends on the permissions its owner gave you.") });
            }
            _ => {
                add("inicio", Row::Button { title: t("Ir al Inicio", "Go to Home"), help: t("La partida sigue; vuelve desde el Inicio.", "The session goes on; come back from Home."), label: t("IR", "GO") });
                add("desc", Row::Danger { title: t("Desconectar", "Disconnect"), help: t("Sales de la sala; el juego sigue abierto en el otro PC.", "You leave the room; the game stays open on the other PC."), label: t("DESCONECTAR", "DISCONNECT") });
            }
        }
        let screen = root.max_rect();
        let form = self.sala_form.get_or_insert_with(|| Box::new(p5::form::Form::new("sala_tab")));
        if form.tab != tab {
            **form = p5::form::Form::new("sala_tab");
            form.tab = tab;
        }
        let title = match tab { 2 => t("IMAGEN Y SONIDO", "PICTURE AND SOUND"), 4 => "BRIDGE;GATE".to_string(), _ => t("ESE PC", "THAT PC") };
        // (en el móvil, la lista genérica de spec-android §5: filas de 120 px que se desplazan con el dedo)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let ev = {
            let l = p5::sala::movil::lienzo(screen);
            p5::sala::movil::titulo_formulario(&root.painter_at(screen), screen, &title);
            let mut ui = root.new_child(egui::UiBuilder::new().max_rect(screen));
            let _ = &form;
            p5::sala::movil::lista::lista(&mut ui, &l, &format!("sala_tab{tab}"), &mut rows, input)
        };
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let ev = {
            let l = p5::Lienzo::fit(screen);
            let cr = p5::sala::content_rect(&l);
            let mut ui = root.new_child(egui::UiBuilder::new().max_rect(cr));
            p5::heavy(ui.painter(), &l, 964.0, 172.0, egui::Align2::LEFT_CENTER, &title, 40.0, p5::B);
            form.ui(&mut ui, &l, 964.0, 216.0, 850.0, 770.0, &mut rows, input)
        };
        if let Some((i, e)) = ev {
            let mut c = crate::cfg::get();
            match (&rows[i], keys[i]) {
                (Row::Switch { on, .. }, "voz") => voz.store(*on, Ordering::Relaxed),
                (Row::Switch { on, .. }, "mic") => mic.store(*on, Ordering::Relaxed),
                (Row::Switch { on, .. }, "stats") => {
                    c.stats = *on;
                    crate::cfg::set(c);
                }
                (Row::Switch { on, .. }, "rear") => {
                    c.rear_triggers = *on;
                    crate::cfg::set(c);
                }
                (_, "desc") if e == Ev::Pressed => self.sala_disc = true,
                (_, "inicio") if e == Ev::Pressed => {
                    self.sala = None;
                    self.ir(Pantalla::Inicio);
                }
                _ => {}
            }
        }
    }
}

/// Con qué juegas (el papel de la sala): la Vita; en el móvil, el mando táctil, un mando o el teclado.
fn rol_aparato() -> String {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        return match crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) {
            crate::textos::MODO_TECLADO => t("JUEGAS CON EL TECLADO", "PLAYING ON THE KEYBOARD"),
            crate::textos::MODO_MANDO => t("JUEGAS CON EL MANDO", "PLAYING ON THE CONTROLLER"),
            _ => t("JUEGAS CON EL MANDO TÁCTIL", "PLAYING ON THE TOUCH CONTROLLER"),
        };
    }
    #[allow(unreachable_code)]
    t("JUEGAS CON LA VITA", "PLAYING ON THE VITA")
}

/// Sala de muestra para la prueba del emulador (como `PUENTE_P5_SALA` del PC): 4 plazas con tú de
/// admin, otra persona con el teclado, alguien reconectando y un espectador; chat y juegos.
#[cfg(any(target_os = "android", target_os = "ios"))]
fn sala_de_muestra() -> (Option<crate::room::RoomView>, Vec<(String, String)>, Vec<crate::library::Game>, crate::library::GameStatus) {
    use crate::room::{MemberView, RoomView};
    let m = |id, user: &str, slot, admin, keyboard, spectator| MemberView { id, user: user.into(), device: String::new(), admin, keyboard, spectator, slot, pcs: 1, ..Default::default() };
    let v = crate::muestra_variante();
    let mut members = vec![m(1, "ANA", 1, false, true, false), m(2, "JUGADOR", 2, true, false, false), m(4, "KAI", 0, false, false, true)];
    // (spec-android §5: una petición de jugar o una votación en marcha)
    if v == "peticion" {
        let mut iris = m(5, "IRIS", 0, false, false, true);
        iris.wants_play = true;
        members.push(iris);
    }
    let vote = matches!(v, "voto" | "votado").then(|| crate::room::VoteView { text: "echar a Marcos".into(), kind: None, by: "Ana".into(), yes: 2, no: 0, needed: 3, secs_left: 24, mine: (v == "votado").then_some(true) });
    let room = RoomView {
        you: 2,
        members,
        vote,
        max: 4,
        max_spectators: 4,
        status: "jugando".into(),
        // (nombres largos: en la sala tienen que encogerse o acabar en «…», nunca cortarse)
        game: match v {
            "voto" => "Carreras de prueba",
            "peticion" => "Juego de prueba con un nombre larguísimo: edición completa",
            _ => "Iron Tide",
        }
        .into(),
        reserved: vec![(3, "MARCOS".into(), 105)],
        ..Default::default()
    };
    let chat = vec![("KAI".to_string(), "suerte".to_string()), ("MARCOS".into(), "se me ha ido el wifi".into()), ("ANA".into(), "te esperamos".into()), (String::new(), "Marcos se ha desconectado · su plaza se guarda 2:00".into())];
    let games = ["Iron Tide", "Neon Rally", "Pixel Fort", "Deep Hollow", "Sky Raiders", "Glass City", "River Run", "Stormline", "Moth King", "Half Drift", "North Wire", "Void Harbor"]
        .iter()
        .enumerate()
        .map(|(i, n)| crate::library::Game { id: format!("custom:{i}"), name: n.to_string(), source: "Steam".into(), ..Default::default() })
        .collect();
    let mut st = crate::library::GameStatus::default();
    st.state = "jugando".into();
    st.name = room.game.clone();
    (Some(room), chat, games, st)
}
