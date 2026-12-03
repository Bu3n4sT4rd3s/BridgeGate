//! Fase 6: Ajustes del rediseño. Cada pestaña se arma como filas de `p5::form`; lo más complejo
//! (calidad manual, reglas de la sala, PIN, encendido a distancia, preguntas frecuentes) sigue en la
//! vista clásica con «Más opciones…».

use super::*;
use p5::form::{Ev, Row};
use puente_proto::AccReq;

impl App {
    pub(super) fn ajustes_p5_screen(&mut self, ui: &mut egui::Ui, tab: u8) {
        let ctx = ui.ctx().clone();
        let tab = (tab as usize).min(6);
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        if tab == 4 {
            self.shortcut_capture(&ctx);
        }
        let mut keys: Vec<String> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |k: &str, r: Row| {
            keys.push(k.to_string());
            rows.push(r);
        };
        let more = |es: &str, en: &str| Row::Button { title: t(es, en), help: t("Se abre la vista completa de esta sección.", "Opens the full view of this section."), label: t("ABRIR…", "OPEN…") };
        let info = crate::account::info();
        let user = info.as_ref().and_then(|i| i.name.clone()).or_else(|| std::env::var_os("PUENTE_P5_MUESTRA").map(|_| "JUGADOR".to_string())).unwrap_or_default();
        let mut extra = String::new();
        match tab {
            0 => {
                add("", Row::Info { title: t("Usuario", "Username"), value: user.to_uppercase() });
                add("", Row::Group(t("CONTRASEÑA DE LA CUENTA", "ACCOUNT PASSWORD")));
                let warn = if info.as_ref().is_some_and(|i| !i.has_password) { t("Tu cuenta no tiene contraseña: cualquiera con acceso a este PC podría usarla. ", "Your account has no password: anyone with access to this PC could use it. ") } else { String::new() };
                add("pw", Row::Password { title: t("Nueva contraseña", "New password"), help: format!("{warn}{}", t("Mínimo 4 caracteres.", "At least 4 characters.")), value: self.f_pw.clone() });
                add("pw2", Row::Password { title: t("Repítela", "Repeat it"), help: t("Tiene que coincidir.", "It must match."), value: self.f_pw2.clone() });
                add("pw_ok", Row::Button { title: t("Cambiar contraseña", "Change password"), help: t("Se guarda en el servidor.", "Saved on the server."), label: t("CAMBIAR", "CHANGE") });
                add("lock", Row::Switch { title: t("Pedir mi contraseña al abrir Bridge;Gate", "Ask for my password when opening Bridge;Gate"), help: t("Útil si este PC lo usa más gente: sin la contraseña no pueden usar tu cuenta.", "Useful if other people use this PC: without the password they can't use your account."), on: self.prof.lock_on_open });
            }
            1 => {
                let th = match self.prof.theme.as_str() { "oscuro" => 1, "claro" => 2, _ => 0 };
                add("theme", Row::Chips { title: t("Tema", "Theme"), help: t("Las pantallas nuevas siempre son en blanco y negro; esto cambia las clásicas.", "The new screens are always black and white; this changes the classic ones."), opts: vec![t("COMO WINDOWS", "LIKE WINDOWS"), t("OSCURO", "DARK"), t("CLARO", "LIGHT")], cur: th });
                add("lang", Row::Chips { title: t("Idioma", "Language"), help: String::new(), opts: vec!["ESPAÑOL".into(), "ENGLISH".into()], cur: (self.prof.lang == "en") as usize });
                add("sfx", Row::Switch { title: t("Sonidos de la interfaz", "Interface sounds"), help: t("Los efectos al moverte por los menús (también F9).", "The effects when moving through menus (also F9)."), on: p5::sfx::on() });
            }
            2 => {
                add("", Row::Group(t("AL CONECTAR", "WHEN CONNECTING")));
                let secs = [0u32, 3, 5, 10, 15, 30];
                let cur = secs.iter().position(|s| *s >= self.prof.connect_countdown).unwrap_or(5);
                add("countdown", Row::Chips { title: t("Cuenta atrás antes de conectar", "Countdown before connecting"), help: t("Sale un aviso con «Aceptar» y «Cancelar». 0 = conectar enseguida.", "A notice shows «Accept» and «Cancel». 0 = connect right away."), opts: secs.iter().map(|s| format!("{s} S")).collect(), cur });
                if self.prof.connect_countdown > 0 {
                    add("cd_end", Row::Chips { title: t("Si se acaba el tiempo", "When time runs out"), help: String::new(), opts: vec![t("CONECTAR", "CONNECT"), t("CANCELAR", "CANCEL")], cur: (!self.prof.countdown_connect) as usize });
                }
                add("", Row::Group(t("CALIDAD", "QUALITY")));
                if self.prof.manual_quality.is_none() {
                    add("auto_q", Row::Switch { title: t("Ajustar la calidad según el juego", "Adjust quality to the game"), help: t("Competitivos: más fps y menos retraso. Tranquilos: mejor imagen.", "Competitive: more fps, less delay. Calm: better picture."), on: self.prof.auto_quality });
                }
                add("battery", Row::Switch { title: t("Ahorro con batería", "Battery saver"), help: t("Si el portátil está desenchufado, baja la calidad para que la batería dure más.", "When the laptop is unplugged, quality drops so the battery lasts longer."), on: self.prof.battery_saver });
                add("more", more("Calidad manual, ahorro y PCs con su calidad", "Manual quality, saver and PCs with their own quality"));
                add("", Row::Group(t("SOBRE EL VÍDEO", "OVER THE VIDEO")));
                add("stats", Row::Switch { title: t("Estadísticas encima del vídeo", "Stats over the video"), help: t("Retraso, fps, Mbps y pérdida en una esquina.", "Delay, fps, Mbps and loss in a corner."), on: backend::stats_overlay_saved(&self.prof) });
                add("chat", Row::Switch { title: t("Chat de la partida sobre el vídeo", "Game chat over the video"), help: t("Los mensajes aparecen unos segundos sin abrir el menú.", "Messages show up for a few seconds without opening the menu."), on: self.prof.chat_overlay });
                add("role", Row::Switch { title: t("Mostrar mi papel en la partida", "Show my role in the game"), help: t("«J2», «Espectador», «Tienes el teclado»… en una esquina.", "«P2», «Spectator», «You have the keyboard»… in a corner."), on: self.prof.role_badge });
            }
            3 => {
                if !self.pc_label_init {
                    self.pc_label = if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "PC-Salón".into() } else { crate::account::my_label() };
                    self.pc_label_init = true;
                }
                add("label", Row::Text { title: t("Nombre de este PC", "This PC's name"), help: t("Así lo ven tus otros PCs y tus amigos. Enter para guardar.", "That's how your other PCs and friends see it. Enter to save."), value: self.pc_label.clone(), hint: String::new() });
                let always = backend::service_enabled() && *self.autostart.get_or_insert_with(backend::autostart_enabled);
                add("always", Row::Switch { title: t("Estar siempre disponible", "Always available"), help: t("Arranca con Windows y deja entrar aunque el PC esté bloqueado. Pide permiso de administrador.", "Starts with Windows and lets people in even when the PC is locked. Asks for admin permission."), on: always });
                add("", Row::Group(t("MIENTRAS JUEGAN EN ESTE PC", "WHILE SOMEONE PLAYS ON THIS PC")));
                add("privacy", Row::Switch { title: t("Pantalla de privacidad", "Privacy screen"), help: t("Los monitores de este PC se ven en negro; quien juega sigue viendo el juego.", "This PC's monitors go black; the player still sees the game."), on: self.prof.privacy_screen });
                add("mute", Row::Switch { title: t("Silenciar mis altavoces", "Mute my speakers"), help: t("No se oye aquí. Si en el otro PC deja de oírse, desactívalo.", "No sound here. If the other PC loses sound, turn it off."), on: self.prof.mute_remote });
                add("access", Row::Button { title: t("Quién puede entrar", "Who can come in"), help: t("Permisos por nivel: mis PCs, amigos y con código.", "Permissions by level: my PCs, friends and with a code."), label: t("ACCESOS", "ACCESS") });
                add("more", more("Reglas de la sala, PIN de Windows y encendido a distancia", "Room rules, Windows PIN and remote power-on"));
            }
            4 => {
                use crate::atajos::{ACTIONS, GROUPS};
                let map = crate::atajos::effective(&self.prof.shortcuts);
                for (gi, (g_es, g_en)) in GROUPS.iter().enumerate() {
                    add("", Row::Group(if p5::en() { g_en.to_uppercase() } else { g_es.to_uppercase() }));
                    for (k, ..) in ACTIONS.iter().filter(|a| a.1 == gi) {
                        let cur = map.iter().find(|x| x.0 == *k).and_then(|x| x.1);
                        let label = if self.sc_wait == Some(*k) { t("PULSA LA COMBINACIÓN…", "PRESS THE COMBINATION…") } else { cur.map(|c| c.label(p5::en()).to_uppercase()).unwrap_or_else(|| t("SIN ASIGNAR", "NOT ASSIGNED")) };
                        add(&format!("sc:{k}"), Row::Button { title: crate::atajos::name(k, p5::en()), help: t("Enter y pulsa la combinación (vale un botón del ratón: central, 4, 5 o la rueda). Supr la quita, R vuelve a la de siempre.", "Enter and press the combination (a mouse button works: middle, 4, 5 or the wheel). Del removes it, R restores the default."), label });
                    }
                }
                if !self.prof.shortcuts.is_empty() {
                    add("sc_reset", Row::Button { title: t("Volver a los atajos de siempre", "Back to the usual shortcuts"), help: String::new(), label: t("RESTABLECER", "RESET") });
                }
            }
            5 => {
                add("", Row::Group(t("AVISOS DE WINDOWS (AUNQUE ESTÉ MINIMIZADO)", "WINDOWS NOTICES (EVEN WHEN MINIMIZED)")));
                for (k, name, help) in super::avisos::kinds() {
                    add(&format!("nt:{k}"), Row::Switch { title: name, help, on: !self.prof.notif_off.iter().any(|x| x == k) });
                }
                add("nt_test", Row::Button { title: t("Probar un aviso", "Try a notice"), help: String::new(), label: t("PROBAR", "TRY") });
            }
            _ => {
                add("tickets", Row::Button { title: t("Mis tickets", "My tickets"), help: t("Cuéntanos un problema; te respondemos aquí y con un aviso.", "Tell us about a problem; we answer here and with a notice."), label: t("ABRIR", "OPEN") });
                add("more", more("Comprobar que todo va bien, preguntas frecuentes y conceptos", "Check everything works, FAQ and concepts"));
                add("", Row::Info { title: t("Versión", "Version"), value: crate::update::version_text() });
                if crate::account::is_admin() {
                    add("more", more("Soporte (admin) y pruebas", "Support (admin) and tests"));
                }
            }
        }
        if let Some(i) = self.p5_ajustes.as_ref().map(|a| a.sel(tab)) {
            if let Some(k) = keys.get(i).and_then(|k| k.strip_prefix("sc:")) {
                extra = crate::atajos::effective(&self.prof.shortcuts).iter().find(|x| x.0 == k).and_then(|x| x.1).map(|c| c.label(p5::en())).unwrap_or_default();
            }
        }
        let data = p5::ajustes::Data { tab, user, notices: self.notice_count(), msg: if !self.msg.is_empty() && tab == 4 { Some((self.msg.clone(), false)) } else { crate::account::message() }, preview_extra: &extra, capturing: self.sc_wait.is_some() };
        let scr = self.p5_ajustes.get_or_insert_with(|| Box::new(p5::ajustes::Ajustes::new(&ctx)));
        let (act, ev) = scr.ui(ui, &data, &mut rows, input);
        if self.sc_wait.is_some() {
            ctx.request_repaint();
        }
        let mut save = false;
        if let Some((i, e)) = ev {
            let key = keys[i].clone();
            match (&rows[i], key.as_str()) {
                (Row::Password { value, .. }, "pw") => self.f_pw = value.clone(),
                (Row::Password { value, .. }, "pw2") => self.f_pw2 = value.clone(),
                (_, "pw_ok") | (Row::Password { .. }, _) if e == Ev::Pressed => {
                    if self.f_pw.chars().count() >= 4 && self.f_pw == self.f_pw2 {
                        crate::account::send(AccReq::ChangePassword { password: self.f_pw.clone() });
                        self.f_pw.clear();
                        self.f_pw2.clear();
                        p5::sfx::play("confirmar");
                    } else if key == "pw_ok" {
                        self.msg = t("Las contraseñas no coinciden o son cortas.", "Passwords don't match or are too short.");
                    }
                }
                (Row::Switch { on, .. }, "lock") => {
                    self.prof.lock_on_open = *on;
                    save = true;
                }
                (Row::Chips { cur, .. }, "theme") => {
                    self.prof.theme = ["", "oscuro", "claro"][*cur].to_string();
                    save = true;
                }
                (Row::Chips { cur, .. }, "lang") => {
                    self.prof.lang = if *cur == 1 { "en".into() } else { String::new() };
                    save = true;
                }
                (Row::Switch { on, .. }, "sfx") => p5::sfx::set_on(*on),
                (Row::Chips { cur, .. }, "countdown") => {
                    self.prof.connect_countdown = [0, 3, 5, 10, 15, 30][*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "cd_end") => {
                    self.prof.countdown_connect = *cur == 0;
                    save = true;
                }
                (Row::Switch { on, .. }, "auto_q") => {
                    self.prof.auto_quality = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "battery") => {
                    self.prof.battery_saver = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "stats") => {
                    self.prof.stats_overlay = *on;
                    backend::set_stats_overlay(*on);
                }
                (Row::Switch { on, .. }, "chat") => {
                    self.prof.chat_overlay = *on;
                    backend::set_layers(self.prof.chat_overlay, self.prof.role_badge);
                    save = true;
                }
                (Row::Switch { on, .. }, "role") => {
                    self.prof.role_badge = *on;
                    backend::set_layers(self.prof.chat_overlay, self.prof.role_badge);
                    save = true;
                }
                (Row::Text { value, .. }, "label") => {
                    self.pc_label = value.clone();
                    if e == Ev::Pressed && !self.pc_label.trim().is_empty() && self.pc_label != crate::account::my_label() {
                        crate::account::send(AccReq::Rename { device: String::new(), label: self.pc_label.trim().to_string() });
                    }
                }
                (Row::Switch { on, .. }, "always") => {
                    if backend::service_enabled() != *on {
                        backend::set_service(*on);
                    }
                    if backend::autostart_enabled() != *on {
                        backend::set_autostart(*on);
                    }
                    self.autostart = Some(backend::autostart_enabled());
                }
                (Row::Switch { on, .. }, "privacy") => {
                    self.prof.privacy_screen = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "mute") => {
                    self.prof.mute_remote = *on;
                    save = true;
                }
                (_, "access") => self.screen = Screen::Access,
                (_, "more") => self.p5_classic = true,
                (_, "tickets") => self.p5_tickets_open = true,
                (_, k) if k.starts_with("sc:") && e == Ev::Pressed => {
                    let a = &k[3..];
                    self.sc_wait = crate::atajos::ACTIONS.iter().find(|x| x.0 == a).map(|x| x.0);
                    self.msg.clear();
                }
                (_, "sc_reset") => {
                    self.prof.shortcuts.clear();
                    backend::reload_shortcuts();
                    save = true;
                }
                (Row::Switch { on, .. }, k) if k.starts_with("nt:") => {
                    let kind = &k[3..];
                    self.prof.notif_off.retain(|x| x != kind);
                    if !on {
                        self.prof.notif_off.push(kind.to_string());
                    }
                    save = true;
                }
                (_, "nt_test") => backend::toast("prueba", "Bridge;Gate", &t("Así se ven los avisos de Bridge;Gate.", "This is what Bridge;Gate's notices look like."), &[]),
                _ => {}
            }
        }
        match act {
            None => {}
            Some(p5::ajustes::Action::Back) => {
                self.sc_wait = None;
                self.screen = Screen::Menu;
            }
            Some(p5::ajustes::Action::Tab(i)) => {
                self.sc_wait = None;
                self.msg.clear();
                // (cambiar de pestaña sin barrido: misma pantalla)
                self.screen = Screen::Settings(i as u8);
                self.p5_prev = self.screen.clone();
            }
            Some(p5::ajustes::Action::Reset(i)) | Some(p5::ajustes::Action::Remove(i)) if tab == 4 => {
                if let Some(k) = keys.get(i).and_then(|k| k.strip_prefix("sc:")) {
                    if matches!(act, Some(p5::ajustes::Action::Reset(_))) {
                        self.prof.shortcuts.remove(k);
                    } else {
                        self.prof.shortcuts.insert(k.to_string(), String::new());
                    }
                    backend::reload_shortcuts();
                    save = true;
                }
            }
            Some(_) => {}
        }
        if save {
            let _ = profile::save_profile(&self.prof);
        }
    }
}

impl App {
    /// Ajustes › Ayuda › Mis tickets.
    pub(super) fn tickets_p5_screen(&mut self, ui: &mut egui::Ui) {
        use p5::tickets::{Action, Msg, Ticket};
        let ctx = ui.ctx().clone();
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        let mut raw = crate::account::tickets(Duration::from_secs(30)).unwrap_or_default();
        if raw.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            let now = crate::store::now_secs();
            raw = vec![
                serde_json::json!({ "id": "0142", "category": "No se oye el juego", "status": "respondido", "created": now - 90000, "messages": [
                    { "from": "yo", "ts": now - 80000, "text": "Desde ayer no se oye nada en IRON TIDE cuando juego en PC-ESTUDIO. El resto de juegos sí." },
                    { "from": "soporte", "ts": now - 3600, "text": "¡Hola! En PC-ESTUDIO está activado «Silenciar mis altavoces» solo para ese juego. Prueba a desactivarlo en Ajustes › Compartir y nos dices." } ] }),
                serde_json::json!({ "id": "0139", "category": "Idea: modo foto en el overlay", "status": "abierto", "created": now - 300000, "messages": [ { "from": "yo", "ts": now - 300000, "text": "Estaría bien poder ocultar la interfaz para hacer capturas." } ] }),
                serde_json::json!({ "id": "0121", "category": "No me llegaba el correo de vinculación", "status": "cerrado", "created": now - 1900000, "messages": [] }),
            ];
        }
        let list: Vec<Ticket> = raw.iter().map(|t| Ticket {
            id: t["id"].as_str().unwrap_or("").to_string(),
            subject: t["category"].as_str().unwrap_or("").to_string(),
            status: t["status"].as_str().unwrap_or("abierto").to_string(),
            when: profile::ago(t["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["ts"].as_u64()).unwrap_or(t["created"].as_u64().unwrap_or(0))),
            msgs: t["messages"].as_array().cloned().unwrap_or_default().iter().map(|m| Msg { mine: m["from"] != "soporte", when: profile::ago(m["ts"].as_u64().unwrap_or(0)), text: m["text"].as_str().unwrap_or("").to_string() }).collect(),
        }).collect();
        let supports: Vec<(String, usize)> = raw.iter().map(|t| (t["id"].as_str().unwrap_or("").to_string(), t["messages"].as_array().map(|m| m.iter().filter(|x| x["from"] == "soporte").count()).unwrap_or(0))).collect();
        let mut reply = self.t_reply.remove("_p5").unwrap_or_default();
        let mut subject = std::mem::take(&mut self.t_subject);
        let mut body = std::mem::take(&mut self.t_text);
        let mut diag = self.t_diag;
        let notices = self.notice_count();
        let sending = self.t_sending.load(Ordering::SeqCst);
        let scr = self.p5_tickets.get_or_insert_with(|| Box::new(p5::tickets::Tickets::new(&ctx)));
        let act = scr.ui(ui, p5::tickets::Data { list, notices, msg: crate::account::message(), sending, reply: &mut reply, subject: &mut subject, body: &mut body, diag: &mut diag }, input);
        self.t_diag = diag;
        match act {
            None => {}
            Some(Action::Back) => {
                self.p5_tickets_open = false;
                self.p5_tickets = None;
            }
            Some(Action::Seen(id)) => {
                let n = supports.iter().find(|s| s.0 == id).map(|s| s.1).unwrap_or(0);
                if self.prof.tickets_seen.get(&id).copied().unwrap_or(0) != n {
                    self.prof.tickets_seen.insert(id, n);
                    let _ = profile::save_profile(&self.prof);
                    self.ticket_notice = None;
                }
            }
            Some(Action::Reply(id)) => {
                crate::account::send(AccReq::TicketReply { id, text: reply.trim().to_string() });
                reply.clear();
            }
            Some(Action::Close(id)) => crate::account::send(AccReq::TicketClose { id }),
            Some(Action::New) => {
                let (cat, text, diag, flag) = (subject.trim().to_string(), body.trim().to_string(), self.t_diag, self.t_sending.clone());
                flag.store(true, Ordering::SeqCst);
                std::thread::spawn(move || {
                    let d = if diag { super::avisos::ticket_diag_pub() } else { String::new() };
                    crate::account::send(AccReq::TicketNew { category: cat, text, diag: d });
                    flag.store(false, Ordering::SeqCst);
                });
                subject.clear();
                body.clear();
            }
        }
        self.t_reply.insert("_p5".into(), reply);
        self.t_subject = subject;
        self.t_text = body;
    }
}

impl App {
    /// Avisos (capa sobre el inicio): todo lo pendiente, con sus botones.
    pub(super) fn avisos_p5_screen(&mut self, ui: &mut egui::Ui) {
        use p5::avisos::{Action, Item};
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let seen = |k: &str| self.notices_seen.contains(k);
        let mut items: Vec<Item> = Vec::new();
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        if let Some(h) = &self.host {
            for (id, label) in h.join_asks() {
                let k = format!("ask:{id}");
                items.push(Item { unread: !seen(&k), key: k, group: 1, tag: t("TU PARTIDA", "YOUR GAME"), title: t("Quieren unirse a tu partida", "Someone wants to join your game"), body: t(&format!("«{label}» quiere unirse. (Te sale porque eres el admin.)"), &format!("«{label}» wants to join. (You see this because you're the admin.)")), buttons: vec![(t("DEJARLE ENTRAR", "LET THEM IN"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
            }
        }
        if backend::wake_state().shutdown_pending {
            items.push(Item { unread: true, key: "apagado".into(), group: 2, tag: t("APAGADO", "SHUTDOWN"), title: t("Este PC se va a apagar solo", "This PC is about to shut down"), body: t("Se apagará en menos de 1 minuto (se encendió a distancia y ya no hay nadie).", "It will shut down in under a minute (it was turned on remotely and nobody is using it)."), buttons: vec![(t("CANCELAR APAGADO", "CANCEL SHUTDOWN"), "cancel".into())] });
        }
        let mut invites = crate::account::invites();
        let info = crate::account::info();
        let (mut reqs, mut links) = info.as_ref().map(|i| (i.requests_in.clone(), i.link_requests.iter().map(|r| (r.id.clone(), r.label.clone())).collect::<Vec<_>>())).unwrap_or_default();
        if muestra && invites.is_empty() && reqs.is_empty() {
            reqs = vec!["KAI".into()];
            links = vec![("muestra".into(), "PORTÁTIL".into())];
            invites.clear();
        }
        for inv in &invites {
            let k = format!("inv:{}", inv.token);
            let game = if inv.join.game.is_empty() { String::new() } else { format!(" {}", inv.join.game) };
            items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("INVITACIÓN", "INVITATION"), title: t("Invitación", "Invitation"), body: t(&format!("«{}» te invita a{game} en {}.", inv.from, inv.join.pc), &format!("«{}» invites you to{game} on {}.", inv.from, inv.join.pc)), buttons: vec![(t("UNIRME", "JOIN"), "join".into()), (t("IGNORAR", "IGNORE"), "ignore".into())] });
        }
        for r in &reqs {
            let k = format!("fr:{r}");
            items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("AMISTAD", "FRIENDS"), title: t("Petición de amistad", "Friend request"), body: t(&format!("«{r}» quiere ser tu amigo."), &format!("«{r}» wants to be your friend.")), buttons: vec![(t("ACEPTAR", "ACCEPT"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
        }
        for (id, label) in &links {
            let k = format!("link:{id}");
            items.push(Item { unread: !seen(&k), key: k, group: 0, tag: t("VINCULAR PC", "LINK PC"), title: t(&format!("El PC «{label}» pide pasar a tu cuenta"), &format!("The PC «{label}» asks to join your account")), body: t("Acepta solo si es uno de tus PCs.", "Only accept if it's one of your PCs."), buttons: vec![(t("ACEPTAR", "ACCEPT"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
        }
        if let Some(tk) = self.ticket_notice.clone() {
            let k = format!("tk:{tk}");
            items.push(Item { unread: !seen(&k), key: k, group: 2, tag: t("SOPORTE", "SUPPORT"), title: t("Respuesta de soporte", "Support answered"), body: tk, buttons: vec![(t("VER", "VIEW"), "view".into())] });
        }
        if let Some(u) = self.update_notice.clone() {
            let k = format!("upd:{u}");
            items.push(Item { unread: !seen(&k), key: k, group: 2, tag: t("ACTUALIZACIÓN", "UPDATE"), title: t("Bridge;Gate se ha actualizado", "Bridge;Gate has been updated"), body: u, buttons: vec![(t("CERRAR", "CLOSE"), "close".into())] });
        }
        if info.as_ref().is_some_and(|i| !i.has_password && i.name.is_some()) {
            items.push(Item { unread: false, key: "pw".into(), group: 2, tag: t("CUENTA", "ACCOUNT"), title: t("Tu cuenta no tiene contraseña", "Your account has no password"), body: t("Cualquiera con acceso a este PC podría usarla.", "Anyone with access to this PC could use it."), buttons: vec![(t("PONERLE UNA", "SET ONE"), "go".into())] });
        }
        if !self.prof.sharing {
            items.push(Item { unread: false, key: "share".into(), group: 2, tag: t("COMPARTIR", "SHARE"), title: t("Este PC no se está compartiendo", "This PC isn't being shared"), body: t("Nadie puede jugar en él desde otro PC.", "Nobody can play on it from another PC."), buttons: vec![(t("VER", "VIEW"), "go".into())] });
        }
        items.sort_by_key(|i| !i.unread);
        let input = self.p5_sweep.is_none();
        let scr = self.p5_avisos_scr.get_or_insert_with(|| Box::new(p5::avisos::Avisos::new(&ctx)));
        let act = scr.ui(ui, &p5::avisos::Data { items, msg: crate::account::message() }, input);
        let close = |s: &mut Self| {
            s.p5_avisos = false;
            s.p5_avisos_scr = None;
        };
        match act {
            None => {}
            Some(Action::Back) => close(self),
            Some(Action::MarkAll) => self.mark_notices_seen(),
            Some(Action::Button(key, b)) => {
                let (kind, rest) = key.split_once(':').unwrap_or((key.as_str(), ""));
                match (kind, b.as_str()) {
                    ("ask", y) => {
                        if let (Some(h), Ok(id)) = (&self.host, rest.parse::<u32>()) {
                            h.answer_ask(id, y == "yes");
                        }
                    }
                    ("apagado", _) => backend::wake_cancel_shutdown(),
                    ("inv", b) => {
                        if let Some(inv) = crate::account::invites().into_iter().find(|i| i.token == rest) {
                            crate::account::dismiss_invite(&inv.token);
                            if b == "join" && !matches!(self.conn, Conn::Connecting(_)) {
                                close(self);
                                self.join_guest(inv.join.clone(), crate::account::GuestVia::Invite(inv.token.clone()));
                            }
                        }
                    }
                    ("fr", "yes") => crate::account::send(AccReq::FriendAdd { name: rest.to_string() }),
                    ("fr", _) => crate::account::send(AccReq::FriendRemove { name: rest.to_string() }),
                    ("link", y) => crate::account::send(AccReq::LinkAnswer { device: rest.to_string(), ok: y == "yes" }),
                    ("tk", _) => {
                        close(self);
                        self.screen = Screen::Settings(6);
                        self.p5_tickets_open = true;
                    }
                    ("upd", _) => self.update_notice = None,
                    ("pw", _) => {
                        close(self);
                        self.screen = Screen::Settings(0);
                    }
                    ("share", _) => {
                        close(self);
                        self.screen = Screen::Clients;
                    }
                    _ => {}
                }
            }
        }
    }
}
