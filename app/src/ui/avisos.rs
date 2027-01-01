//! Avisos (R5): notificaciones de Windows con botones (F-91) y lo que hace cada botón. Cada tipo
//! se puede apagar en Ajustes › Notificaciones. Lo pendiente también está en el centro de avisos
//! (Mi perfil y menú de inicio).

use super::*;

/// Tipos de aviso: (clave, nombre, explicación).
pub(super) fn kinds() -> Vec<(&'static str, String, String)> {
    vec![
        ("jugar", tx!("Alguien quiere jugar en este PC", "Someone wants to play on this PC"), tx!("Con botones para aceptar o rechazar.", "With buttons to accept or reject.")),
        ("unirse", tx!("Alguien quiere unirse a tu sala", "Someone wants to join your room"), tx!("Cuando eres el admin.", "When you're the admin.")),
        ("invitacion", tx!("Te invitan a una sala", "You're invited to a room"), tx!("Con botón para unirte.", "With a button to join.")),
        ("amistad", tx!("Peticiones de amistad", "Friend requests"), String::new()),
        ("conexion", tx!("Alguien se conecta a este PC", "Someone connects to this PC"), String::new()),
        ("archivo", tx!("Archivo recibido", "File received"), tx!("Con botón para abrir la carpeta.", "With a button to open the folder.")),
        ("apagado", tx!("Este PC se va a apagar solo", "This PC is about to shut down by itself"), tx!("Tras encenderse a distancia, con botón para cancelar.", "After a remote power-on, with a button to cancel.")),
        ("bateria", tx!("Mando con poca batería", "Controller with low battery"), String::new()),
        ("steaminput", tx!("Steam Input puede liar los mandos", "Steam Input may mix up controllers"), tx!("Con invitados jugando con mando a un juego de Steam.", "When guests play a Steam game with a controller.")),
        ("actualizacion", tx!("Bridge;Gate se ha actualizado", "Bridge;Gate has been updated"), String::new()),
        ("xp", tx!("Subes de nivel o de rango, o completas una tarea", "Level or rank up, or task done"), tx!("Las medallas nuevas no avisan: se ven en Mi perfil.", "New badges don't notify: see them in My profile.")),
    ]
}

impl App {
    fn notif_on(&self, kind: &str) -> bool {
        !self.prof.notif_off.iter().any(|k| k == kind)
    }

    /// Enseña un aviso una sola vez por `key` (si ese tipo está activado).
    fn toast_once(&mut self, kind: &str, key: String, title: String, body: String, actions: &[(String, String)]) {
        if !self.notif_on(kind) || !self.toasted.insert(key.clone()) {
            return;
        }
        backend::toast(&key, &title, &body, actions);
    }

    /// Cada fotograma: lanzar los avisos nuevos y atender los botones pulsados.
    pub(super) fn notifications(&mut self, ctx: &egui::Context) {
        if self.capture.is_some() {
            return;
        }
        // ---- actualización (una vez por versión)
        let build = crate::update::BUILD;
        if self.prof.last_build != build {
            if self.prof.last_build != 0 && build > self.prof.last_build {
                let v = crate::update::version_text();
                self.update_notice = Some(tx!("Bridge;Gate se ha actualizado ({v}).", "Bridge;Gate has been updated ({v})."));
                self.toast_once("actualizacion", format!("upd{build}"), "Bridge;Gate".into(), tx!("Se ha actualizado a la versión {v}.", "Updated to version {v}."), &[]);
            }
            // (quien ya tenía Bridge;Gate no tiene aún «notas vistas»: la versión anterior vale como vista,
            // así el aviso de novedades sale ya en esta actualización)
            if self.prof.last_build != 0 && build > self.prof.last_build && crate::notas::seen().is_none() {
                crate::notas::set_seen(self.prof.last_build);
            }
            self.prof.last_build = build;
            let _ = profile::save_profile(&self.prof);
        }
        // ---- invitados con mando en un juego de Steam con Steam Input (una vez por juego)
        if let Some((appid, name)) = steam_input_notice() {
            let (title, body) = steam_input_text(&name);
            self.toast_once("steaminput", format!("steamin:{appid}"), title, body, &[]);
        }
        // ---- Mac: no se puede poner la versión nueva → se abren los avisos (una vez) con qué hacer
        let blocked = crate::update::blocked();
        if blocked != 0 && self.toasted.insert(format!("updblk-abrir:{blocked}")) {
            self.p5_avisos = true;
        }
        // ---- alguien quiere jugar en este PC (aprobación)
        let pending = self.approval.lock().unwrap().as_ref().map(|(n, h, _)| (n.clone(), h.clone()));
        if let Some((name, huella)) = pending {
            let body = if huella == "#entrar" { tx!("«{name}» quiere jugar en este PC ahora.", "«{name}» wants to play on this PC now.") } else { tx!("«{name}» quiere conectarse a este PC.", "«{name}» wants to connect to this PC.") };
            self.toast_once("jugar", format!("aprobar:{name}:{huella}"), tx!("Nueva conexión", "New connection"), body, &[("approve|ok".to_string(), tx!("Aceptar", "Accept")), ("approve|no".to_string(), tx!("Rechazar", "Reject"))]);
        }
        // ---- quieren unirse a mi partida: en este PC (dueño) o en otro (soy admin)
        let local_asks = self.host.as_ref().map(|h| h.join_asks()).unwrap_or_default();
        for (id, label) in local_asks {
            self.toast_once("unirse", format!("lask:{id}"), tx!("Quieren unirse a tu sala", "Someone wants to join your room"), tx!("«{label}» quiere unirse.", "«{label}» wants to join."), &[(format!("lask|{id}|ok"), tx!("Dejarle entrar", "Let them in")), (format!("lask|{id}|no"), tx!("No", "No"))]);
        }
        let remote_asks = self.shared.as_ref().map(|s| s.lock().unwrap().join_asks.clone()).unwrap_or_default();
        for (id, label, _) in remote_asks {
            self.toast_once("unirse", format!("rask:{id}"), tx!("Quieren unirse a la sala", "Someone wants to join the room"), tx!("«{label}» quiere unirse.", "«{label}» wants to join."), &[(format!("rask|{id}|ok"), tx!("Aceptar", "Accept")), (format!("rask|{id}|no"), tx!("Rechazar", "Reject"))]);
        }
        // ---- invitaciones y amistad
        for inv in crate::account::invites() {
            let game = if inv.join.game.is_empty() { String::new() } else { tx!(" a «{}»", " «{}»", inv.join.game) };
            self.toast_once("invitacion", format!("inv:{}", inv.token), tx!("Invitación", "Invitation"), tx!("{} te invita a jugar{game} en «{}».", "{} invites you to play{game} on «{}».", inv.from, inv.join.pc), &[(format!("invite|{}", inv.token), tx!("Unirme", "Join"))]);
        }
        if let Some(info) = crate::account::info() {
            for r in &info.requests_in {
                self.toast_once("amistad", format!("amigo:{r}"), tx!("Petición de amistad", "Friend request"), tx!("{r} quiere ser tu amigo.", "{r} wants to be your friend."), &[(format!("friend|{r}"), tx!("Aceptar", "Accept"))]);
            }
        }
        // ---- apagado automático tras encenderse a distancia
        if backend::wake_state().shutdown_pending {
            self.toast_once("apagado", "apagado".into(), "Bridge;Gate".into(), tx!("Este PC se apagará en menos de 1 minuto (se encendió a distancia y ya no hay nadie).", "This PC will shut down in under a minute (it was turned on remotely and nobody is using it)."), &[("cancelshutdown".to_string(), tx!("Cancelar apagado", "Cancel shutdown"))]);
        } else {
            self.toasted.remove("apagado");
        }
        // ---- mandos con poca batería
        if matches!(self.conn, Conn::Playing) {
            for p in backend::pads() {
                if p.battery.is_some_and(|b| b <= 20) && !p.charging {
                    self.toast_once("bateria", format!("bat:{}", p.name), tx!("Mando con poca batería", "Controller with low battery"), tx!("{}: {} %", "{}: {} %", p.name, p.battery.unwrap_or(0)), &[]);
                }
            }
        }
        // ---- respuestas del soporte
        if self.tickets_at.is_none_or(|t| t.elapsed() > Duration::from_secs(300)) {
            self.tickets_at = Some(std::time::Instant::now());
            self.check_tickets();
        } else if crate::account::tickets(Duration::from_secs(3600)).is_some() && self.ticket_notice.is_none() {
            self.check_tickets();
        }
        // ---- «Estas son tus cuentas» (una vez: plataformas encontradas en el PC)
        self.accounts_window(ctx);
        // ---- nivel y medallas (también encima del juego, sin cortarlo)
        for n in crate::xp::take_news() {
            // (las medallas no salen como aviso de Windows: con el historial llegan muchas a la vez)
            if !n.starts_with("🏅") {
                let key = format!("xp:{n}");
                self.toast_once("xp", key, "Bridge;Gate".into(), n.clone(), &[]);
            }
            if matches!(self.conn, Conn::Playing) {
                backend::show_flash(n);
            }
        }
        // ---- botones pulsados
        for ev in backend::toast_events() {
            let parts: Vec<&str> = ev.split('|').collect();
            match parts.as_slice() {
                ["approve", ans] => {
                    if let Some((_, _, tx)) = self.approval.lock().unwrap().as_ref() {
                        let _ = tx.send(*ans == "ok");
                    }
                }
                ["lask", id, ans] => {
                    if let (Some(h), Ok(id)) = (&self.host, id.parse::<u32>()) {
                        h.answer_ask(id, *ans == "ok");
                    }
                }
                ["rask", id, ans] => {
                    if let Ok(id) = id.parse::<u32>() {
                        if let Some(s) = &self.shared {
                            s.lock().unwrap().join_asks.retain(|(i, _, _)| *i != id);
                        }
                        self.send(Cmd::Room(crate::room::RoomCmd::Approve { id, ok: *ans == "ok" }));
                    }
                }
                ["invite", token] => {
                    if let Some(inv) = crate::account::invites().into_iter().find(|i| i.token == *token) {
                        crate::account::dismiss_invite(&inv.token);
                        self.join_guest(inv.join.clone(), crate::account::GuestVia::Invite(inv.token.clone()));
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }
                ["friend", name] => crate::account::send(puente_proto::AccReq::FriendAdd { name: name.to_string() }),
                ["cancelshutdown"] => backend::wake_cancel_shutdown(),
                ["tickets"] => {
                    self.screen = Screen::Settings(6);
                    self.p5_tickets_open = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                ["open", path] => {
                    let _ = std::process::Command::new("explorer").arg(path).spawn();
                }
                _ => {
                    // clic en la notificación: enseñar Puente
                    self.tray.show.store(true, Ordering::SeqCst);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            }
        }
    }

    /// Ajustes › Notificaciones.
    pub(super) fn settings_notifications(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tx!("Qué avisos salen en Windows (abajo a la derecha), aunque Bridge;Gate esté minimizado. En Bridge;Gate siempre los verás en 🔔.", "Which notices show up in Windows (bottom right), even with Bridge;Gate minimized. In Bridge;Gate you always see them under 🔔.")).small().weak());
        ui.add_space(6.0);
        let mut changed = false;
        for (k, name, help) in kinds() {
            let mut on = self.notif_on(k);
            if ui.checkbox(&mut on, name).changed() {
                self.prof.notif_off.retain(|x| x != k);
                if !on {
                    self.prof.notif_off.push(k.to_string());
                }
                changed = true;
            }
            if !help.is_empty() {
                ui.label(RichText::new(help).small().weak());
            }
            ui.add_space(2.0);
        }
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        ui.add_space(6.0);
        if ui.button(tx!("Probar un aviso", "Try a notice")).clicked() {
            backend::toast("prueba", "Bridge;Gate", &tx!("Así se ven los avisos de Bridge;Gate.", "This is what Bridge;Gate's notices look like."), &[]);
        }
    }
}

impl App {
    /// Ajustes › Ayuda: abrir un ticket y ver mis tickets.
    pub(super) fn tickets_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tx!("¿Tienes un problema?", "Got a problem?")).size(17.0).strong());
        ui.label(RichText::new(tx!("Cuéntalo aquí y te responderemos en esta misma pantalla (y con un aviso).", "Tell us here and we'll answer on this same screen (and with a notice).")).small().weak());
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width().min(620.0));
            ui.add(egui::TextEdit::singleline(&mut self.t_subject).hint_text(tx!("Asunto (p. ej. «No se oye el juego»)", "Subject (e.g. «No game sound»)")).char_limit(80).desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::multiline(&mut self.t_text).hint_text(tx!("Explicación: ¿qué pasa? ¿cuándo empezó? ¿qué estabas haciendo?", "Explanation: what happens? when did it start? what were you doing?")).desired_rows(4).desired_width(f32::INFINITY));
            ui.checkbox(&mut self.t_diag, tx!("Adjuntar el diagnóstico y el registro de Bridge;Gate", "Attach Bridge;Gate's diagnostics and log"));
            ui.label(RichText::new(tx!("Ayuda mucho a encontrar el fallo. No incluye contraseñas ni tus archivos.", "It helps a lot to find the problem. It doesn't include passwords or your files.")).small().weak());
            let busy = self.t_sending.load(Ordering::SeqCst);
            if ui.add_enabled(!busy && !self.t_text.trim().is_empty() && !self.t_subject.trim().is_empty(), egui::Button::new(if busy { tx!("Enviando…", "Sending…") } else { tx!("Enviar ticket", "Send ticket") })).clicked() {
                let (cat, text, diag, flag) = (self.t_subject.trim().to_string(), self.t_text.trim().to_string(), self.t_diag, self.t_sending.clone());
                flag.store(true, Ordering::SeqCst);
                std::thread::spawn(move || {
                    let d = if diag { ticket_diag() } else { String::new() };
                    crate::account::send(puente_proto::AccReq::TicketNew { category: cat, text, diag: d });
                    flag.store(false, Ordering::SeqCst);
                });
                self.t_text.clear();
                self.t_subject.clear();
            }
        });
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
        // mis tickets
        let list = crate::account::tickets(Duration::from_secs(30)).unwrap_or_default();
        if list.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tx!("Mis tickets", "My tickets")).strong());
        for t in &list {
            let id = t["id"].as_str().unwrap_or("").to_string();
            let status = t["status"].as_str().unwrap_or("");
            let msgs = t["messages"].as_array().cloned().unwrap_or_default();
            // (al verlos, quedan como leídos)
            let support = msgs.iter().filter(|m| m["from"] == "soporte").count();
            if self.prof.tickets_seen.get(&id).copied().unwrap_or(0) != support {
                self.prof.tickets_seen.insert(id.clone(), support);
                let _ = profile::save_profile(&self.prof);
                self.ticket_notice = None;
            }
            let st = match status {
                "respondido" => RichText::new(tx!("respondido", "answered")).color(Color32::from_rgb(90, 200, 120)),
                "cerrado" => RichText::new(tx!("cerrado", "closed")).weak(),
                _ => RichText::new(tx!("abierto", "open")).color(Color32::from_rgb(230, 180, 80)),
            };
            egui::CollapsingHeader::new(format!("{id} · {} · {}", t["category"].as_str().unwrap_or(""), st.text())).id_salt(("ticket", &id)).default_open(status == "respondido").show(ui, |ui| {
                for m in &msgs {
                    let mine = m["from"] != "soporte";
                    let who = if mine { tx!("Tú", "You") } else { tx!("Soporte", "Support") };
                    ui.label(RichText::new(format!("{who} · {}", profile::ago(m["ts"].as_u64().unwrap_or(0)))).small().weak());
                    ui.label(if mine { RichText::new(m["text"].as_str().unwrap_or("")) } else { RichText::new(m["text"].as_str().unwrap_or("")).color(Color32::from_rgb(110, 170, 255)) });
                    ui.add_space(4.0);
                }
                if status != "cerrado" {
                    let r = self.t_reply.entry(id.clone()).or_default();
                    ui.add(egui::TextEdit::multiline(r).hint_text(tx!("Responder…", "Reply…")).desired_rows(2).desired_width(f32::INFINITY));
                    ui.horizontal(|ui| {
                        let text = self.t_reply.get(&id).cloned().unwrap_or_default();
                        if ui.add_enabled(!text.trim().is_empty(), egui::Button::new(tx!("Responder", "Reply"))).clicked() {
                            crate::account::send(puente_proto::AccReq::TicketReply { id: id.clone(), text: text.trim().to_string() });
                            self.t_reply.remove(&id);
                        }
                        if ui.button(tx!("Ya está resuelto (cerrar)", "It's solved (close)")).clicked() {
                            crate::account::send(puente_proto::AccReq::TicketClose { id: id.clone() });
                        }
                    });
                }
            });
        }
    }

    /// Panel de soporte (solo la cuenta admin del servidor): todos los tickets, responder,
    /// cerrar y «Enviar a Claude» (lo marca para que Claude lo revise con `tickets.sh claude`).
    pub(super) fn admin_tickets_ui(&mut self, ui: &mut egui::Ui) {
        let list = crate::account::admin_tickets(Duration::from_secs(20)).unwrap_or_default();
        let open = list.iter().filter(|t| t["status"] == "abierto").count();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tx!("{} tickets · {open} sin responder", "{} tickets · {open} unanswered", list.len())).strong());
            if ui.small_button(tx!("⟳ Actualizar", "⟳ Refresh")).clicked() {
                crate::account::ticket_admin("list", "", "");
            }
            ui.checkbox(&mut self.t_admin_closed, tx!("Ver también los cerrados", "Show closed ones too"));
        });
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
        if list.is_empty() {
            ui.label(RichText::new(tx!("No hay tickets.", "No tickets.")).weak());
            return;
        }
        for t in list.iter().filter(|t| self.t_admin_closed || t["status"] != "cerrado") {
            let id = t["id"].as_str().unwrap_or("").to_string();
            let status = t["status"].as_str().unwrap_or("");
            let claude = t["claude"].as_bool().unwrap_or(false);
            let msgs = t["messages"].as_array().cloned().unwrap_or_default();
            let color = match status {
                "abierto" => Color32::from_rgb(230, 180, 80),
                "respondido" => Color32::from_rgb(90, 200, 120),
                _ => Color32::GRAY,
            };
            let title = RichText::new(format!(
                "{}{id} · {} · {} · {} · {}",
                if claude { "🤖 " } else { "" },
                t["user"].as_str().unwrap_or(""),
                t["category"].as_str().unwrap_or(""),
                status,
                profile::ago(t["created"].as_u64().unwrap_or(0))
            ))
            .color(color);
            egui::CollapsingHeader::new(title).id_salt(("admin_ticket", &id)).default_open(status == "abierto").show(ui, |ui| {
                ui.label(RichText::new(tx!("PC {}", "PC {}", t["device"].as_str().unwrap_or(""))).small().weak());
                for m in &msgs {
                    let support = m["from"] == "soporte";
                    let who = if support { tx!("Soporte (tú)", "Support (you)") } else { t["user"].as_str().unwrap_or("").to_string() };
                    ui.label(RichText::new(format!("{who} · {}", profile::ago(m["ts"].as_u64().unwrap_or(0)))).small().weak());
                    let txt = RichText::new(m["text"].as_str().unwrap_or(""));
                    ui.label(if support { txt.color(Color32::from_rgb(110, 170, 255)) } else { txt });
                    ui.add_space(4.0);
                }
                if claude {
                    let note = t["claude_note"].as_str().unwrap_or("");
                    ui.label(RichText::new(tx!("🤖 Enviado a Claude{}", "🤖 Sent to Claude{}", if note.is_empty() { String::new() } else { format!(": «{note}»") })).small().color(Color32::from_rgb(110, 170, 255)));
                }
                let r = self.t_reply.entry(format!("admin:{id}")).or_default();
                ui.add(egui::TextEdit::multiline(r).hint_text(tx!("Respuesta, o nota para Claude…", "Answer, or a note for Claude…")).desired_rows(2).desired_width(f32::INFINITY));
                let text = self.t_reply.get(&format!("admin:{id}")).cloned().unwrap_or_default();
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!text.trim().is_empty(), egui::Button::new(tx!("Responder", "Answer"))).clicked() {
                        crate::account::ticket_admin("reply", &id, text.trim());
                        self.t_reply.remove(&format!("admin:{id}"));
                    }
                    if !claude {
                        if ui.button(tx!("🤖 Enviar a Claude", "🤖 Send to Claude")).on_hover_text(tx!("Lo marca para que Claude lo revise (con el diagnóstico). El texto de arriba va como nota. Luego dile a Claude «mira los tickets».", "Marks it for Claude to review (with the diagnostics). The text above goes as a note. Then tell Claude «check the tickets».")).clicked() {
                            crate::account::ticket_admin("claude", &id, text.trim());
                            self.t_reply.remove(&format!("admin:{id}"));
                        }
                    } else if ui.button(tx!("Quitar de Claude", "Remove from Claude")).clicked() {
                        crate::account::ticket_admin("unclaude", &id, "");
                    }
                    if status == "cerrado" {
                        if ui.button(tx!("Reabrir", "Reopen")).clicked() {
                            crate::account::ticket_admin("reopen", &id, "");
                        }
                    } else if ui.button(tx!("Cerrar", "Close")).clicked() {
                        crate::account::ticket_admin("close", &id, "");
                    }
                });
            });
        }
    }

    /// Cada 5 min: ¿ha respondido el soporte a alguno de mis tickets?
    pub(super) fn check_tickets(&mut self) {
        let Some(list) = crate::account::tickets(Duration::from_secs(300)) else { return };
        for t in list {
            let id = t["id"].as_str().unwrap_or("").to_string();
            let support = t["messages"].as_array().map(|a| a.iter().filter(|m| m["from"] == "soporte").count()).unwrap_or(0);
            if support > self.prof.tickets_seen.get(&id).copied().unwrap_or(0) {
                let text = tx!("El soporte ha respondido a tu ticket {id}.", "Support has answered your ticket {id}.");
                self.ticket_notice = Some(text.clone());
                self.toast_once("actualizacion", format!("ticket:{id}:{support}"), tx!("Soporte de Bridge;Gate", "Bridge;Gate support"), text, &[("tickets".to_string(), tx!("Ver", "View"))]);
            }
        }
    }
}

/// Juego de Steam abierto con Steam Input activado mientras hay invitados con mando: (appid, nombre).
pub(super) fn steam_input_notice() -> Option<(String, String)> {
    #[cfg(windows)]
    {
        if crate::win::pads_host::guest_pads() > 0 {
            return crate::win::library::steam_input_game();
        }
    }
    None
}

/// Texto del aviso de Steam Input.
pub(super) fn steam_input_text(name: &str) -> (String, String) {
    (
        tx!("Steam Input puede liar los mandos", "Steam Input may mix up controllers"),
        tx!(
            "«{name}» tiene Steam Input activado: puede esconder el mando de algún invitado o cambiar el orden de los jugadores. Para quitarlo: en Steam, clic derecho en el juego › Propiedades › Mando › «Desactivar Steam Input», y vuelve a abrir el juego.",
            "«{name}» has Steam Input on: it can hide a guest's controller or change the players' order. To turn it off: in Steam, right-click the game › Properties › Controller › «Disable Steam Input», then reopen the game."
        ),
    )
}

/// Lo que se adjunta a un ticket: el autodiagnóstico y el final del registro.
pub(super) fn ticket_diag_pub() -> String {
    ticket_diag()
}

fn ticket_diag() -> String {
    #[cfg(windows)]
    let mut d = crate::win::diag::run();
    #[cfg(not(windows))]
    let mut d = String::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())) {
        if let Ok(b) = std::fs::read(dir.join("puente.log")) {
            let b: Vec<u8> = b.into_iter().filter(|c| *c != 0).collect();
            let tail = &b[b.len().saturating_sub(30_000)..];
            d += "\n---- puente.log (final)\n";
            d += &String::from_utf8_lossy(tail);
        }
    }
    d.chars().take(45_000).collect()
}
