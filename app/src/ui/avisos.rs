//! Avisos (R5): notificaciones de Windows con botones (F-91) y lo que hace cada botón. Cada tipo
//! se puede apagar en Ajustes › Notificaciones. Lo pendiente también está en el centro de avisos
//! (campana de la barra y menú de inicio).

use super::*;

/// Tipos de aviso: (clave, nombre, explicación).
pub(super) fn kinds() -> Vec<(&'static str, String, String)> {
    vec![
        ("jugar", tx!("Alguien quiere jugar en este PC", "Someone wants to play on this PC"), tx!("Con botones para aceptar o rechazar.", "With buttons to accept or reject.")),
        ("unirse", tx!("Alguien quiere unirse a tu partida", "Someone wants to join your game"), tx!("Cuando eres el admin.", "When you're the admin.")),
        ("invitacion", tx!("Te invitan a una partida", "You're invited to a game"), tx!("Con botón para unirte.", "With a button to join.")),
        ("amistad", tx!("Peticiones de amistad", "Friend requests"), String::new()),
        ("conexion", tx!("Alguien se conecta a este PC", "Someone connects to this PC"), String::new()),
        ("archivo", tx!("Archivo recibido", "File received"), tx!("Con botón para abrir la carpeta.", "With a button to open the folder.")),
        ("apagado", tx!("Este PC se va a apagar solo", "This PC is about to shut down by itself"), tx!("Tras encenderse a distancia, con botón para cancelar.", "After a remote power-on, with a button to cancel.")),
        ("bateria", tx!("Mando con poca batería", "Controller with low battery"), String::new()),
        ("actualizacion", tx!("Puente se ha actualizado", "Puente has been updated"), String::new()),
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
                self.update_notice = Some(tx!("Puente se ha actualizado ({v}).", "Puente has been updated ({v})."));
                self.toast_once("actualizacion", format!("upd{build}"), "Puente".into(), tx!("Se ha actualizado a la versión {v}.", "Updated to version {v}."), &[]);
            }
            self.prof.last_build = build;
            let _ = profile::save_profile(&self.prof);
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
            self.toast_once("unirse", format!("lask:{id}"), tx!("Quieren unirse a tu partida", "Someone wants to join your game"), tx!("«{label}» quiere unirse.", "«{label}» wants to join."), &[(format!("lask|{id}|ok"), tx!("Dejarle entrar", "Let them in")), (format!("lask|{id}|no"), tx!("No", "No"))]);
        }
        let remote_asks = self.shared.as_ref().map(|s| s.lock().unwrap().join_asks.clone()).unwrap_or_default();
        for (id, label, _) in remote_asks {
            self.toast_once("unirse", format!("rask:{id}"), tx!("Quieren unirse a la partida", "Someone wants to join the game"), tx!("«{label}» quiere unirse.", "«{label}» wants to join."), &[(format!("rask|{id}|ok"), tx!("Aceptar", "Accept")), (format!("rask|{id}|no"), tx!("Rechazar", "Reject"))]);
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
            self.toast_once("apagado", "apagado".into(), "Puente".into(), tx!("Este PC se apagará en menos de 1 minuto (se encendió a distancia y ya no hay nadie).", "This PC will shut down in under a minute (it was turned on remotely and nobody is using it)."), &[("cancelshutdown".to_string(), tx!("Cancelar apagado", "Cancel shutdown"))]);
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
        ui.label(RichText::new(tx!("Qué avisos salen en Windows (abajo a la derecha), aunque Puente esté minimizado. En Puente siempre los verás en 🔔.", "Which notices show up in Windows (bottom right), even with Puente minimized. In Puente you always see them under 🔔.")).small().weak());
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
            backend::toast("prueba", "Puente", &tx!("Así se ven los avisos de Puente.", "This is what Puente's notices look like."), &[]);
        }
    }
}
