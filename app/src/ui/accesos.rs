//! Compartir este PC › Accesos (P-32) y excepciones de una persona (P-33): permisos por niveles
//! (mis PCs, amigos, invitados con código) con excepciones por persona. Los aplica host::peer_cfg.

use super::*;
use crate::profile::{Level, Perms, PermsOver};

const AMBER: Color32 = Color32::from_rgb(230, 180, 80);

fn help(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).small().weak());
    ui.add_space(3.0);
}

/// (campo, texto, explicación) de cada permiso sí/no, en orden.
fn perm_rows() -> Vec<(&'static str, String, String)> {
    vec![
        ("multi", tx!("Unirse a una partida en curso", "Join a game in progress"), tx!("Entrar como un jugador más cuando ya hay alguien jugando.", "Come in as one more player when someone is already playing.")),
        ("desktop", tx!("Ver y controlar el escritorio", "See and control the desktop"), tx!("⚠ Podrá ver todo lo que hay en tu pantalla, no solo el juego.", "⚠ They'll see everything on your screen, not just the game.")),
        ("locked", tx!("Entrar con el PC bloqueado o encenderlo", "Come in while locked or turn it on"), tx!("Usar el PC aunque esté bloqueado o apagado (si está preparado).", "Use the PC even if it's locked or off (if set up).")),
        ("power", tx!("Apagar, reiniciar o suspender", "Shut down, restart or sleep"), tx!("Desde el menú de la partida.", "From the game menu.")),
        ("clipboard", tx!("Portapapeles compartido", "Shared clipboard"), tx!("Lo que se copia en un PC se puede pegar en el otro.", "What's copied on one PC can be pasted on the other.")),
        ("files", tx!("Enviarme archivos", "Send me files"), tx!("Se guardan en Descargas\\Puente.", "They're saved in Downloads\\Puente.")),
        ("ask", tx!("Pedirme permiso cada vez", "Ask me every time"), tx!("Te sale un aviso para aceptar o rechazar cada vez que quiera entrar.", "You get a notice to accept or reject every time they want in.")),
    ]
}

fn get(p: &Perms, k: &str) -> bool {
    match k {
        "multi" => p.multi,
        "desktop" => p.desktop,
        "locked" => p.locked,
        "power" => p.power,
        "clipboard" => p.clipboard,
        "files" => p.files,
        _ => p.ask,
    }
}

fn set(p: &mut Perms, k: &str, v: bool) {
    match k {
        "multi" => p.multi = v,
        "desktop" => p.desktop = v,
        "locked" => p.locked = v,
        "power" => p.power = v,
        "clipboard" => p.clipboard = v,
        "files" => p.files = v,
        _ => p.ask = v,
    }
}

fn over<'a>(o: &'a mut PermsOver, k: &str) -> &'a mut Option<bool> {
    match k {
        "multi" => &mut o.multi,
        "desktop" => &mut o.desktop,
        "locked" => &mut o.locked,
        "power" => &mut o.power,
        "clipboard" => &mut o.clipboard,
        "files" => &mut o.files,
        _ => &mut o.ask,
    }
}

fn hours(ui: &mut egui::Ui, salt: &str, sch: &mut (u8, u8)) -> bool {
    let mut ch = false;
    ui.label(tx!("de", "from"));
    ch |= ui.add(egui::DragValue::new(&mut sch.0).range(0..=23).suffix(" h")).changed();
    ui.label(tx!("a", "to"));
    ch |= ui.add(egui::DragValue::new(&mut sch.1).range(0..=23).suffix(" h")).changed();
    let _ = salt;
    ch
}

/// Lista de juegos con casillas «puede abrirlo» (denied = los que no).
fn games_picker(ui: &mut egui::Ui, games: &[(Game, GameCfg)], denied: &mut Vec<String>) -> bool {
    let mut ch = false;
    ui.horizontal(|ui| {
        if ui.small_button(tx!("Todos", "All")).clicked() {
            denied.clear();
            ch = true;
        }
        if ui.small_button(tx!("Ninguno", "None")).clicked() {
            *denied = games.iter().map(|(g, _)| g.id.clone()).collect();
            ch = true;
        }
    });
    for (g, c) in games.iter().filter(|(_, c)| !c.hidden) {
        let mut ok = !denied.contains(&g.id);
        if ui.checkbox(&mut ok, c.name.clone().unwrap_or_else(|| g.name.clone())).changed() {
            if ok {
                denied.retain(|d| d != &g.id);
            } else {
                denied.push(g.id.clone());
            }
            ch = true;
        }
    }
    ch
}

/// Editor de los permisos de un nivel.
fn perms_editor(ui: &mut egui::Ui, salt: &str, p: &mut Perms, games: &[(Game, GameCfg)], mine: bool) -> bool {
    let mut ch = false;
    for (k, t, h) in perm_rows() {
        // (a tus propios PCs no se les pide permiso ni se les limita el escritorio: son tuyos)
        if mine && k == "ask" {
            continue;
        }
        let mut v = get(p, k);
        if ui.checkbox(&mut v, t).changed() {
            set(p, k, v);
            ch = true;
        }
        help(ui, h);
    }
    ui.horizontal(|ui| {
        let mut on = p.schedule.is_some();
        if ui.checkbox(&mut on, tx!("Solo en un horario:", "Only during:")).changed() {
            p.schedule = on.then_some((17, 21));
            ch = true;
        }
        if let Some(s) = p.schedule.as_mut() {
            ch |= hours(ui, salt, s);
        }
    });
    ui.horizontal(|ui| {
        let mut on = p.daily_min.is_some();
        if ui.checkbox(&mut on, tx!("Límite al día:", "Daily limit:")).changed() {
            p.daily_min = on.then_some(120);
            ch = true;
        }
        if let Some(m) = p.daily_min.as_mut() {
            ch |= ui.add(egui::DragValue::new(m).range(15..=1440).suffix(" min")).changed();
        }
    });
    egui::CollapsingHeader::new(if p.denied.is_empty() { tx!("Juegos: todos", "Games: all") } else { tx!("Juegos: todos menos {}", "Games: all but {}", p.denied.len()) }).id_salt(("juegos_nivel", salt)).show(ui, |ui| {
        ch |= games_picker(ui, games, &mut p.denied);
    });
    ch
}

/// Sí / No / «como su nivel».
fn tri(ui: &mut egui::Ui, salt: (&str, &str), text: &str, v: &mut Option<bool>, level: bool) -> bool {
    let mut ch = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(text);
        let lv = if level { tx!("Como su nivel (sí)", "As their level (yes)") } else { tx!("Como su nivel (no)", "As their level (no)") };
        ch |= ui.radio_value(v, None, lv).changed();
        ch |= ui.radio_value(v, Some(true), tx!("Sí", "Yes")).changed();
        ch |= ui.radio_value(v, Some(false), tx!("No", "No")).changed();
        let _ = salt;
    });
    ch
}

impl App {
    /// Resumen para Compartir este PC.
    pub(super) fn access_summary(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tx!("Accesos", "Access")).strong());
        let a = &self.prof.access;
        let lvl = |p: &Perms| if p.desktop { tx!("todo", "everything") } else { tx!("solo jugar", "play only") };
        let ex = self.prof.access_ex.len();
        ui.label(RichText::new(tx!("Mis PCs: {} · Amigos: {} · Con código: {} · {} excepción(es)", "My PCs: {} · Friends: {} · With a code: {} · {} exception(s)", lvl(&a.mine), lvl(&a.friends), lvl(&a.guests), ex)).small().weak());
        if ui.button(tx!("Quién puede entrar y qué puede hacer…", "Who can come in and what they can do…")).clicked() {
            self.screen = Screen::Access;
        }
    }

    /// P-32 · Accesos.
    pub(super) fn access_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tx!("Accesos a este PC", "Access to this PC"));
        help(ui, tx!("Cada persona tiene los permisos de su nivel. Si a alguien le quieres dejar más o menos, ponle una excepción.", "Everyone gets their level's permissions. To give someone more or less, add an exception."));
        let games = self.local_all.clone();
        let mut changed = false;
        let levels: [(&str, String, String); 3] = [
            ("mine", tx!("🖥 Mis PCs", "🖥 My PCs"), tx!("Tus otros PCs (tu cuenta).", "Your other PCs (your account).")),
            ("friends", tx!("👥 Amigos", "👥 Friends"), tx!("Tus amigos de Puente, cuando entran a tus partidas.", "Your Puente friends, when they join your games.")),
            ("guests", tx!("🎟 Con código", "🎟 With a code"), tx!("Quien entra con un código de partida sin ser tu amigo.", "Whoever comes in with a game code without being your friend.")),
        ];
        for (k, t, h) in levels {
            egui::CollapsingHeader::new(RichText::new(t).strong()).id_salt(("nivel", k)).default_open(k == "friends").show(ui, |ui| {
                help(ui, h);
                let p = match k {
                    "mine" => &mut self.prof.access.mine,
                    "friends" => &mut self.prof.access.friends,
                    _ => &mut self.prof.access.guests,
                };
                changed |= perms_editor(ui, k, p, &games, k == "mine");
            });
        }
        if ui.small_button(tx!("Volver a los valores recomendados", "Back to recommended values")).clicked() {
            self.prof.access = Default::default();
            changed = true;
        }
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        ui.separator();
        // Personas
        ui.label(RichText::new(tx!("Personas", "People")).strong());
        let info = crate::account::info();
        let friends: Vec<String> = info.as_ref().map(|i| i.friends.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
        let mut open: Option<String> = None;
        for f in &friends {
            ui.horizontal(|ui| {
                let o = self.prof.access_ex.get(f);
                ui.label(RichText::new(f).strong());
                ui.label(RichText::new(tx!("amigo", "friend")).small().weak());
                match o {
                    Some(o) if o.blocked => ui.label(RichText::new(tx!("· sin acceso", "· no access")).small().color(Color32::LIGHT_RED)),
                    Some(o) if o.count() > 0 => ui.label(RichText::new(tx!("· {} excepción(es)", "· {} exception(s)", o.count())).small().color(AMBER)),
                    _ => ui.label(""),
                };
                if ui.small_button(tx!("Excepciones…", "Exceptions…")).clicked() {
                    open = Some(f.clone());
                }
            });
        }
        let others: Vec<String> = self.prof.access_ex.keys().filter(|u| !friends.contains(u)).cloned().collect();
        for u in others {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&u).strong());
                ui.label(RichText::new(tx!("con código", "with a code")).small().weak());
                if ui.small_button(tx!("Excepciones…", "Exceptions…")).clicked() {
                    open = Some(u.clone());
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.f_friend).hint_text(tx!("usuario de Puente", "Puente username")).desired_width(160.0));
            if ui.add_enabled(!self.f_friend.trim().is_empty(), egui::Button::new(tx!("Poner una excepción", "Add an exception"))).clicked() {
                open = Some(self.f_friend.trim().to_string());
                self.f_friend.clear();
            }
        });
        help(ui, tx!("Para alguien que no es tu amigo (entra con código): p. ej. dejarle solo un juego o quitarle el acceso.", "For someone who isn't your friend (comes in with a code): e.g. allow only one game or remove their access."));
        // emparejamientos antiguos
        if !self.clients.is_empty() {
            ui.add_space(6.0);
            egui::CollapsingHeader::new(tx!("Conexiones antiguas", "Old connections")).id_salt("antiguas").show(ui, |ui| {
                help(ui, tx!("PCs emparejados con el sistema anterior. Siguen con sus permisos de entonces.", "PCs paired with the previous system. They keep their old permissions."));
                let mut cfg: Option<String> = None;
                for c in &self.clients {
                    ui.horizontal(|ui| {
                        ui.label(c.shown_name());
                        if ui.small_button(tx!("Permisos…", "Permissions…")).clicked() {
                            cfg = Some(c.noise_public.clone());
                        }
                    });
                }
                if let Some(k) = cfg {
                    self.screen = Screen::ClientCfg(k);
                }
            });
        }
        if let Some(u) = open {
            self.screen = Screen::Person(u);
        }
    }

    /// P-33 · Excepciones de una persona.
    pub(super) fn person_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        let friend = crate::account::info().is_some_and(|i| i.friends.iter().any(|f| f.name == user));
        let level = if friend { Level::Friend } else { Level::Guest };
        let base = if friend { self.prof.access.friends.clone() } else { self.prof.access.guests.clone() };
        ui.heading(user);
        ui.label(RichText::new(if friend { tx!("Nivel: 👥 Amigos", "Level: 👥 Friends") } else { tx!("Nivel: 🎟 Con código", "Level: 🎟 With a code") }).weak());
        help(ui, tx!("Solo cambia lo que marques; el resto sigue su nivel.", "Only what you change applies; the rest follows their level."));
        let mut o = self.prof.access_ex.get(user).cloned().unwrap_or_default();
        let before = o.clone();
        ui.horizontal(|ui| {
            let mut allowed = !o.blocked;
            if toggle(ui, &mut allowed).changed() {
                o.blocked = !allowed;
            }
            ui.label(RichText::new(if allowed { tx!("Puede entrar en este PC", "Can come into this PC") } else { tx!("Sin acceso a este PC", "No access to this PC") }).strong());
        });
        if !o.blocked {
            ui.add_space(6.0);
            for (k, t, h) in perm_rows() {
                tri(ui, ("p", k), &t, over(&mut o, k), get(&base, k));
                help(ui, h);
            }
            // horario
            ui.horizontal_wrapped(|ui| {
                ui.label(tx!("Horario:", "Schedule:"));
                let mut mode = match o.schedule {
                    None => 0,
                    Some(None) => 1,
                    Some(Some(_)) => 2,
                };
                let m0 = mode;
                ui.radio_value(&mut mode, 0, tx!("Como su nivel", "As their level"));
                ui.radio_value(&mut mode, 1, tx!("A cualquier hora", "Any time"));
                ui.radio_value(&mut mode, 2, tx!("Solo:", "Only:"));
                if mode != m0 {
                    o.schedule = match mode {
                        0 => None,
                        1 => Some(None),
                        _ => Some(Some(base.schedule.unwrap_or((17, 21)))),
                    };
                }
                if let Some(Some(s)) = o.schedule.as_mut() {
                    hours(ui, "persona", s);
                }
            });
            // límite
            ui.horizontal_wrapped(|ui| {
                ui.label(tx!("Límite al día:", "Daily limit:"));
                let mut mode = match o.daily_min {
                    None => 0,
                    Some(None) => 1,
                    Some(Some(_)) => 2,
                };
                let m0 = mode;
                ui.radio_value(&mut mode, 0, tx!("Como su nivel", "As their level"));
                ui.radio_value(&mut mode, 1, tx!("Sin límite", "No limit"));
                ui.radio_value(&mut mode, 2, tx!("Como mucho:", "At most:"));
                if mode != m0 {
                    o.daily_min = match mode {
                        0 => None,
                        1 => Some(None),
                        _ => Some(Some(base.daily_min.unwrap_or(120))),
                    };
                }
                if let Some(Some(m)) = o.daily_min.as_mut() {
                    ui.add(egui::DragValue::new(m).range(15..=1440).suffix(" min"));
                }
            });
            // juegos
            let mut own = o.denied.is_some();
            if ui.checkbox(&mut own, tx!("Elegir sus juegos (si no, los de su nivel)", "Choose their games (otherwise their level's)")).changed() {
                o.denied = own.then(|| base.denied.clone());
            }
            if let Some(d) = o.denied.as_mut() {
                let games = self.local_all.clone();
                egui::CollapsingHeader::new(tx!("Juegos que puede abrir", "Games they can open")).id_salt(("juegos_persona", user)).default_open(true).show(ui, |ui| {
                    games_picker(ui, &games, d);
                });
            }
        }
        // historial (por nombre en las partidas)
        egui::CollapsingHeader::new(tx!("Historial", "History")).id_salt(("hist_persona", user)).show(ui, |ui| {
            let h: Vec<_> = profile::room_history().into_iter().filter(|r| r.players.iter().any(|p| p.contains(user))).collect();
            if h.is_empty() {
                ui.label(RichText::new(tx!("Todavía no ha jugado aquí.", "Hasn't played here yet.")).weak());
            }
            for r in h.iter().rev().take(15) {
                ui.label(RichText::new(format!("{} · {} · {}", profile::ago(r.start), profile::duration_text(r.end.saturating_sub(r.start).max(60)), r.games.join(", "))).small());
            }
        });
        if !o.is_empty() && ui.button(tx!("Quitar sus excepciones", "Remove their exceptions")).clicked() {
            o = PermsOver::default();
        }
        if o != before {
            if o.is_empty() {
                self.prof.access_ex.remove(user);
            } else {
                self.prof.access_ex.insert(user.to_string(), o);
            }
            let _ = profile::save_profile(&self.prof);
        }
        let _ = level;
    }
}
