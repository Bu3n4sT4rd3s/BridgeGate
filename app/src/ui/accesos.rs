//! Compartir este PC › Accesos (P-32) y excepciones de una persona (P-33): permisos por niveles
//! (mis PCs, amigos, invitados con código) con excepciones por persona. Los aplica host::peer_cfg.

use super::*;
use crate::profile::{effective, Level, Perms, PermsOver};

const AMBER: Color32 = Color32::from_rgb(230, 180, 80);

fn help(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).small().weak());
    ui.add_space(3.0);
}

/// (campo, texto, explicación) de cada permiso sí/no, en orden.
fn perm_rows() -> Vec<(&'static str, String, String)> {
    vec![
        ("enter", tx!("Puede entrar en este PC", "Can come into this PC"), tx!("Si lo quitas, ese nivel no puede entrar nunca.", "If off, that level can never come in.")),
        ("multi", tx!("Unirse a una partida en curso", "Join a game in progress"), tx!("Entrar como un jugador más cuando ya hay alguien jugando.", "Come in as one more player when someone is already playing.")),
        ("desktop", tx!("Ver y controlar el escritorio", "See and control the desktop"), tx!("⚠ Podrá ver todo lo que hay en tu pantalla, no solo el juego.", "⚠ They'll see everything on your screen, not just the game.")),
        ("locked", tx!("Entrar con el PC bloqueado o encenderlo", "Come in while locked or turn it on"), tx!("Usar el PC aunque esté bloqueado o apagado (si está preparado).", "Use the PC even if it's locked or off (if set up).")),
        ("power", tx!("Apagar, reiniciar o suspender", "Shut down, restart or sleep"), tx!("Desde el menú de la partida.", "From the game menu.")),
        ("clipboard", tx!("Portapapeles compartido", "Shared clipboard"), tx!("Lo que se copia en un PC se puede pegar en el otro.", "What's copied on one PC can be pasted on the other.")),
        ("files", tx!("Enviarme archivos", "Send me files"), tx!("Se guardan en Descargas\\Bridge;Gate.", "They're saved in Downloads\\Bridge;Gate.")),
        ("ask", tx!("Pedirme permiso cada vez", "Ask me every time"), tx!("Te sale un aviso para aceptar o rechazar cada vez que quiera entrar.", "You get a notice to accept or reject every time they want in.")),
    ]
}

fn get(p: &Perms, k: &str) -> bool {
    match k {
        "enter" => p.enter,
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
        "enter" => p.enter = v,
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
            ("friends", tx!("👥 Amigos", "👥 Friends"), tx!("Tus amigos de Bridge;Gate, cuando entran a tus partidas.", "Your Bridge;Gate friends, when they join your games.")),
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
            ui.add(egui::TextEdit::singleline(&mut self.f_friend).hint_text(tx!("usuario de Bridge;Gate", "Bridge;Gate username")).desired_width(160.0));
            if ui.add_enabled(!self.f_friend.trim().is_empty(), egui::Button::new(tx!("Poner una excepción", "Add an exception"))).clicked() {
                open = Some(self.f_friend.trim().to_string());
                self.f_friend.clear();
            }
        });
        help(ui, tx!("Para alguien que no es tu amigo (entra con código): p. ej. dejarle solo un juego o quitarle el acceso.", "For someone who isn't your friend (comes in with a code): e.g. allow only one game or remove their access."));
        if let Some(u) = open {
            self.person_from_profile = false;
            self.screen = Screen::Person(u);
        }
    }

    /// P-33 · Excepciones de una persona.
    pub(super) fn person_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        let friend = crate::account::info().is_some_and(|i| i.friends.iter().any(|f| f.name == user));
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
            for (k, t, h) in perm_rows().into_iter().filter(|r| r.0 != "enter") {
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
    }
}

impl App {
    /// P-32 · Accesos del rediseño (tabla por niveles).
    pub(super) fn accesos_p5_screen(&mut self, ui: &mut egui::Ui) {
        use super::p5::accesos::{Action, Cell, MRow, Person};
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if super::p5::en() { en.to_string() } else { es.to_string() };
        const SCHED: [Option<(u8, u8)>; 5] = [None, Some((17, 21)), Some((16, 22)), Some((18, 23)), Some((10, 22))];
        const LIMIT: [Option<u32>; 7] = [None, Some(30), Some(60), Some(90), Some(120), Some(180), Some(240)];
        let keys = ["enter", "ask", "multi", "multi_max", "schedule", "limit", "games", "desktop", "locked", "power", "clipboard", "files"];
        let levels = [self.prof.access.mine.clone(), self.prof.access.friends.clone(), self.prof.access.guests.clone()];
        let yes = t("SÍ", "YES");
        let rows_text: Vec<(String, String)> = perm_rows().into_iter().map(|(k, a, b)| (k.to_string(), format!("{a}\u{1}{b}"))).collect();
        let title_help = |k: &str| -> (String, String) {
            match k {
                "schedule" => (t("Horario", "Schedule"), t("Fuera de ese horario no puede entrar. Enter abre el horario por días.", "Outside those hours they can't come in. Enter opens the schedule by day.")),
                "limit" => (t("Límite al día", "Daily limit"), t("Tiempo al día como mucho. Enter abre el horario por días.", "Time per day at most. Enter opens the schedule by day.")),
                "games" => (t("Juegos que puede abrir", "Games they can open"), t("Enter abre la lista de juegos de este PC.", "Enter opens this PC's game list.")),
                "multi_max" => (t("Hasta cuántos jugadores", "Up to how many players"), t("Cuántos pueden jugar a la vez en la partida a la que se une (2, 4, 6 u 8). Enter cambia.", "How many can play at once in the game they join (2, 4, 6 or 8). Enter changes it.")),
                _ => rows_text.iter().find(|(kk, _)| kk == k).map(|(_, v)| {
                    let mut it = v.split('\u{1}');
                    (it.next().unwrap_or_default().to_string(), it.next().unwrap_or_default().trim_start_matches("⚠ ").to_string())
                }).unwrap_or_default(),
            }
        };
        let mut rows = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            let (title, help) = title_help(k);
            let cells: [Cell; 3] = std::array::from_fn(|c| {
                let p = &levels[c];
                match *k {
                    "schedule" => Cell { text: week_text(&p.week_view()), on: None, na: false },
                    "limit" => Cell { text: limit_text(&p.week_view()), on: None, na: false },
                    "games" => Cell { text: if p.denied.is_empty() { t("TODOS", "ALL") } else { t(&format!("TODOS MENOS {}", p.denied.len()), &format!("ALL BUT {}", p.denied.len())) }, on: None, na: false },
                    "ask" if c == 0 => Cell { text: String::new(), on: None, na: true },
                    "multi_max" => Cell { text: t(&format!("HASTA {}", p.multi_max.clamp(2, 8)), &format!("UP TO {}", p.multi_max.clamp(2, 8))), on: None, na: !p.multi },
                    _ => {
                        let v = get(p, k);
                        Cell { text: if v { yes.clone() } else { "NO".into() }, on: Some(v), na: false }
                    }
                }
            });
            let group = match i {
                0 => Some(t("ENTRADA", "ENTRY")),
                7 => Some(t("CONTROL DEL PC", "PC CONTROL")),
                _ => None,
            };
            rows.push(MRow { group, title, help, cells });
        }
        let info = crate::account::info();
        let friends: Vec<String> = info.as_ref().map(|i| i.friends.iter().map(|f| f.name.clone()).collect()).unwrap_or_default();
        let badge = |u: &str| match self.prof.access_ex.get(u) {
            Some(o) if o.blocked => t("SIN ACCESO", "NO ACCESS"),
            Some(o) if o.count() > 0 => format!("{} EXC.", o.count()),
            _ => String::new(),
        };
        let mut people: Vec<Person> = friends.iter().map(|f| Person { name: f.clone(), kind: t("amigo", "friend"), badge: badge(f), avatar: None, banner: None }).collect();
        for u in self.prof.access_ex.keys().filter(|u| !friends.contains(u)) {
            people.push(Person { name: u.clone(), kind: t("con código", "with a code"), badge: badge(u), avatar: None, banner: None });
        }
        if muestra_banner_on() {
            for (n, k, b) in [("ANA", t("amigos", "friends"), "1 EXC."), ("LUCÍA", t("con código", "with a code"), "2 EXC."), ("KAI", t("con código · sin acceso", "with a code · no access"), "1 EXC.")] {
                people.push(Person { name: n.into(), kind: k, badge: b.into(), avatar: None, banner: None });
            }
        }
        // (las fotos y los banners de perfil: antes solo salía la inicial)
        for p in people.iter_mut() {
            p.avatar = self.user_avatar_tex(&ctx, &p.name).map(|t| t.id());
            p.banner = self.user_banner_tex(&ctx, &p.name).or_else(|| self.muestra_banner(&ctx, &p.name));
        }
        let lvl = |p: &Perms| if p.desktop { t("TODO", "ALL") } else { t("SOLO JUGAR", "PLAY ONLY") };
        let summary = t(
            &format!("MIS PCS: {} · AMIGOS: {} · CON CÓDIGO: {} · {} {}", lvl(&levels[0]), lvl(&levels[1]), lvl(&levels[2]), self.prof.access_ex.len(), if self.prof.access_ex.len() == 1 { "EXCEPCIÓN" } else { "EXCEPCIONES" }),
            &format!("MY PCS: {} · FRIENDS: {} · WITH A CODE: {} · {} EXCEPTIONS", lvl(&levels[0]), lvl(&levels[1]), lvl(&levels[2]), self.prof.access_ex.len()),
        );
        let games = self.p5_acc_games.map(|c| {
            let denied = &levels[c].denied;
            (c, self.local_all.iter().filter(|(_, gc)| !gc.hidden).map(|(g, gc)| (g.id.clone(), gc.name.clone().unwrap_or_else(|| g.name.clone()), !denied.contains(&g.id))).collect())
        });
        let data = super::p5::accesos::Data { pc: if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "PC-Salón".into() } else { crate::account::my_label() }, summary, rows, people, notices: self.notice_count(), games };
        let input = self.p5_prev == Screen::Access && self.p5_sweep.is_none();
        let scr = self.p5_acc.get_or_insert_with(|| Box::new(super::p5::accesos::Accesos::new(&ctx)));
        if std::env::var_os("PUENTE_P5_HORARIO").is_some() && self.p5_horario.is_none() && !MUESTRA_HORARIO.swap(true, std::sync::atomic::Ordering::Relaxed) {
            use crate::store::DaySched;
            let d = |s: &[(u16, u16)], l: Option<u32>| DaySched { slots: s.to_vec(), limit: l };
            let wk = |h: u16| (h * 60);
            let f = vec![d(&[(wk(17), wk(21))], Some(120)), d(&[(wk(17), wk(21))], Some(120)), d(&[(wk(17), wk(21))], Some(120)), d(&[(wk(17), wk(21))], Some(120)), d(&[(wk(17), 23 * 60 + 30)], Some(180)), d(&[(wk(10), wk(14)), (wk(16), wk(20)), (21 * 60 + 30, 1440)], Some(240)), d(&[(wk(10), wk(22))], None)];
            let a = &self.prof.access;
            self.p5_horario = Some(super::p5::horario::Horario::new(0, [f, a.guests.week_view(), a.mine.week_view(), a.friends.week_view()], Some("Ana".into())));
        }
        let horario_open = self.p5_horario.is_some();
        let act = scr.ui(ui, &data, (input || self.p5_acc_games.is_some()) && !horario_open);
        let act = if horario_open { None } else { act };
        if horario_open {
            let screen = ctx.content_rect();
            let pc = data.pc.clone();
            if let Some(o) = self.p5_horario.as_mut().and_then(|h| h.ui(&ctx, screen, &super::p5::horario::Data { pc })) {
                if let super::p5::horario::Out::Save(list) = o {
                    for (tab, w) in list {
                        match tab {
                            0 => self.prof.access.friends.week = Some(w),
                            1 => self.prof.access.guests.week = Some(w),
                            2 => self.prof.access.mine.week = Some(w),
                            _ => {}
                        }
                    }
                    let _ = profile::save_profile(&self.prof);
                }
                self.p5_horario = None;
            }
        }
        let mut changed = true;
        match act {
            None => changed = false,
            Some(Action::Back) => {
                changed = false;
                self.screen = Screen::Clients;
            }
            Some(Action::Reset) => self.prof.access = Default::default(),
            Some(Action::Person(u)) => {
                changed = false;
                self.person_from_profile = false;
                self.screen = Screen::Person(u);
            }
            Some(Action::CloseGames) => {
                changed = false;
                self.p5_acc_games = None;
            }
            Some(Action::GamesAll(c, all)) => {
                let p = level_mut(&mut self.prof.access, c);
                p.denied = if all { Vec::new() } else { self.local_all.iter().map(|(g, _)| g.id.clone()).collect() };
            }
            Some(Action::GameToggle(c, id)) => {
                let p = level_mut(&mut self.prof.access, c);
                if p.denied.contains(&id) {
                    p.denied.retain(|d| d != &id);
                } else {
                    p.denied.push(id);
                }
            }
            Some(Action::Toggle(r, c)) => {
                let p = level_mut(&mut self.prof.access, c);
                match keys[r] {
                    "schedule" | "limit" => {
                        changed = false;
                        // (columna 0 mis PCs, 1 amigos, 2 con código → pestañas amigos, código, mis PCs)
                        let tab = [2, 0, 1][c.min(2)];
                        let a = &self.prof.access;
                        let w = [a.friends.week_view(), a.guests.week_view(), a.mine.week_view(), a.friends.week_view()];
                        self.p5_horario = Some(super::p5::horario::Horario::new(tab, w, None));
                        super::p5::sfx::play("abrir");
                    }
                    "games" => {
                        changed = false;
                        self.p5_acc_games = Some(c);
                    }
                    "multi_max" => {
                        // 2 → 4 → 6 → 8 → 2
                        p.multi_max = if p.multi_max >= 8 { 2 } else { (p.multi_max.clamp(2, 8) / 2 + 1) * 2 };
                        super::p5::sfx::play("interruptor");
                    }
                    k => {
                        let v = get(p, k);
                        set(p, k, !v);
                        super::p5::sfx::play("interruptor");
                    }
                }
            }
        }
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
    }
}

/// (muestra) banners de ejemplo en Accesos y en el overlay: `PUENTE_P5_BANNER` (con
/// `PUENTE_P5_MUESTRA` o `PUENTE_P5_OCHO`).
fn muestra_banner_on() -> bool {
    (std::env::var_os("PUENTE_P5_MUESTRA").is_some() || std::env::var_os("PUENTE_P5_OCHO").is_some()) && std::env::var_os("PUENTE_P5_BANNER").is_some()
}

impl App {
    /// (muestra) un banner de ejemplo (degradado o rayas) para cada persona, como los del prototipo zz10.
    pub(super) fn muestra_banner(&mut self, ctx: &egui::Context, user: &str) -> Option<egui::TextureHandle> {
        if !muestra_banner_on() {
            return None;
        }
        let key = format!("muestra_banner:{user}");
        if let Some(t) = self.textures.get(&key) {
            return t.clone();
        }
        let (w, h) = (600usize, 200usize);
        let kind = user.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 4;
        let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
        let hex = |c: u32| [((c >> 16) & 255) as f32, ((c >> 8) & 255) as f32, (c & 255) as f32];
        let mut px = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                let c = match if user == "ANA" { 0 } else { kind } {
                    // 115° morado → rojo → naranja
                    0 => {
                        let t = (fx * 0.9 + fy * 0.42) / 1.32;
                        if t < 0.55 { lerp(hex(0x3B1D4A), hex(0xB8324A), t / 0.55) } else { lerp(hex(0xB8324A), hex(0xF0A44A), (t - 0.55) / 0.45) }
                    }
                    // rayas a −55° sobre gris
                    1 => {
                        let base = lerp(hex(0x4A4A52), hex(0x141416), (fx * 0.8 + fy * 0.5) / 1.3);
                        let s = ((x as f32 * 0.82 + y as f32 * 0.57) / 26.0).fract();
                        if s < 0.38 { lerp(base, [255.0; 3], 0.13) } else { base }
                    }
                    // azul
                    2 => lerp(hex(0x1C3550), hex(0x3F7A8C), fx),
                    // anillos claros sobre gris oscuro
                    _ => {
                        let base = lerp(hex(0x2A2A2E), hex(0x101012), fy);
                        let d = ((x as f32 - w as f32 * 0.2).powi(2) + (y as f32 - h as f32 * 1.2).powi(2)).sqrt();
                        if (d / 18.0).fract() < 0.33 { lerp(base, [255.0; 3], 0.11) } else { base }
                    }
                };
                px.extend_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
            }
        }
        let t = ctx.load_texture(key.clone(), egui::ColorImage::from_rgba_unmultiplied([w, h], &px), super::p5::TEX);
        self.textures.insert(key, Some(t.clone()));
        Some(t)
    }
}

/// (muestra) el horario se abre una sola vez.
static MUESTRA_HORARIO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Texto de la tabla para el horario por días.
fn week_text(w: &[crate::store::DaySched]) -> String {
    let t = |es: &str, en: &str| if super::p5::en() { en.to_string() } else { es.to_string() };
    if w.iter().all(|d| d.slots == w[0].slots) {
        match w[0].slots.as_slice() {
            [] => t("NUNCA", "NEVER"),
            [(0, 1440)] => t("A CUALQUIER HORA", "ANY TIME"),
            [(a, b)] => format!("{} - {}", crate::store::hhmm(*a), crate::store::hhmm(*b)),
            s => t(&format!("{} TRAMOS", s.len()), &format!("{} SLOTS", s.len())),
        }
    } else {
        t("POR DÍAS", "BY DAY")
    }
}

fn limit_text(w: &[crate::store::DaySched]) -> String {
    let t = |es: &str, en: &str| if super::p5::en() { en.to_string() } else { es.to_string() };
    if w.iter().all(|d| d.limit == w[0].limit) {
        w[0].limit.map(|m| format!("{m} MIN")).unwrap_or_else(|| t("SIN LÍMITE", "NO LIMIT"))
    } else {
        t("POR DÍAS", "BY DAY")
    }
}

fn level_mut(a: &mut crate::profile::Access, c: usize) -> &mut Perms {
    match c {
        0 => &mut a.mine,
        1 => &mut a.friends,
        _ => &mut a.guests,
    }
}

impl App {
    /// P-33 · Excepciones de una persona (rediseño).
    pub(super) fn persona_p5_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        use super::p5::form::{Ev, Row};
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if super::p5::en() { en.to_string() } else { es.to_string() };
        let friend = crate::account::info().is_some_and(|i| i.friends.iter().any(|f| f.name == user));
        let base = if friend { self.prof.access.friends.clone() } else { self.prof.access.guests.clone() };
        let mut o = self.prof.access_ex.get(user).cloned().unwrap_or_default();
        let before = o.clone();
        let mut keys: Vec<String> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |k: &str, r: Row| {
            keys.push(k.to_string());
            rows.push(r);
        };
        add("blocked", Row::Switch { title: t("Puede entrar en este PC", "Can come into this PC"), help: t("Solo cambia lo que marques; el resto sigue su nivel.", "Only what you change applies; the rest follows their level."), on: !o.blocked });
        let games = self.local_all.clone();
        if !o.blocked {
            add("", Row::Group(t("PERMISOS", "PERMISSIONS")));
            for (k, title, help) in perm_rows().into_iter().filter(|r| r.0 != "enter") {
                let lv = if get(&base, k) { t("COMO SU NIVEL (SÍ)", "AS LEVEL (YES)") } else { t("COMO SU NIVEL (NO)", "AS LEVEL (NO)") };
                let cur = match *over(&mut o, k) { None => 0, Some(true) => 1, Some(false) => 2 };
                add(&format!("p:{k}"), Row::Chips { title, help: help.replace('⚠', "").trim().to_string(), opts: vec![lv, t("SÍ", "YES"), "NO".into()], cur });
                if k == "multi" {
                    // hasta cuántos jugadores a la vez (2/4/6/8) en la partida a la que se une
                    let cur = match o.multi_max { None => 0, Some(n) => (n.clamp(2, 8) / 2) as usize };
                    add("multi_max", Row::Chips { title: t("Hasta cuántos jugadores", "Up to how many players"), help: t("Cuántos pueden jugar a la vez en la partida a la que se une.", "How many can play at once in the game they join."), opts: vec![t(&format!("COMO SU NIVEL ({})", base.multi_max.clamp(2, 8)), &format!("AS LEVEL ({})", base.multi_max.clamp(2, 8))), "2".into(), "4".into(), "6".into(), "8".into()], cur });
                }
            }
            add("", Row::Group(t("CUÁNDO Y CUÁNTO", "WHEN AND HOW LONG")));
            let own = o.week.is_some() || o.schedule.is_some() || o.daily_min.is_some() || o.days.is_some();
            add("week", Row::Chips { title: t("Horario y límite", "Schedule and limit"), help: t("Por días: varios tramos y un límite cada día. «Propio» abre su horario.", "By day: several slots and a limit each day. «Own» opens their schedule."), opts: vec![t("COMO SU NIVEL", "AS LEVEL"), t("PROPIO", "OWN")], cur: own as usize });
            if own {
                let w = effective(&self.prof, if friend { Level::Friend } else { Level::Guest }, user).map(|p| p.week_view()).unwrap_or_default();
                add("week_edit", Row::Button { title: week_text(&w), help: limit_text(&w), label: t("EDITAR HORARIO", "EDIT SCHEDULE") });
            }
            add("", Row::Group(t("JUEGOS", "GAMES")));
            add("own", Row::Switch { title: t("Elegir sus juegos", "Choose their games"), help: t("Si no, puede abrir los de su nivel.", "Otherwise they can open their level's."), on: o.denied.is_some() });
            if let Some(den) = &o.denied {
                for (g, c) in games.iter().filter(|(_, c)| !c.hidden) {
                    add(&format!("g:{}", g.id), Row::Switch { title: c.name.clone().unwrap_or_else(|| g.name.clone()), help: String::new(), on: !den.contains(&g.id) });
                }
            }
        }
        if !o.is_empty() {
            add("clear", Row::Button { title: t("Quitar sus excepciones", "Remove their exceptions"), help: t("Vuelve a seguir su nivel en todo.", "Back to following their level in everything."), label: t("QUITAR", "REMOVE") });
        }
        let changes = [o.multi, o.desktop, o.locked, o.power, o.clipboard, o.files, o.ask].iter().filter(|x| x.is_some()).count() + o.multi_max.is_some() as usize + (o.schedule.is_some() || o.week.is_some()) as usize + o.daily_min.is_some() as usize + o.denied.is_some() as usize;
        let history: Vec<(String, String, String)> = profile::room_history().into_iter().filter(|r| r.players.iter().any(|p| p.contains(user))).rev().take(8).map(|r| (profile::ago(r.start), profile::duration_text(r.end.saturating_sub(r.start).max(60)), r.games.join(", "))).collect();
        let avatar = self.user_avatar_tex(&ctx, user).map(|t| t.id());
        let banner = self.user_banner_tex(&ctx, user).or_else(|| self.muestra_banner(&ctx, user));
        let data = super::p5::persona::Data { user: user.to_string(), level: if friend { t("Amigos", "Friends") } else { t("Con código", "With a code") }, blocked: o.blocked, changes, history, avatar, banner, notices: self.notice_count() };
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        let scr = self.p5_persona.get_or_insert_with(|| Box::new(super::p5::persona::Persona::new(&ctx, user)));
        if scr.user != user {
            **scr = super::p5::persona::Persona::new(&ctx, user);
        }
        let horario_open = self.p5_horario.is_some();
        let (back, ev) = scr.ui(ui, &data, &mut rows, input && !horario_open);
        let (back, ev) = if horario_open { (false, None) } else { (back, ev) };
        let mut open_week = false;
        if let Some((i, e)) = ev {
            let key = keys[i].clone();
            match (&rows[i], key.as_str()) {
                (Row::Switch { on, .. }, "blocked") => o.blocked = !on,
                (Row::Chips { cur, .. }, k) if k.starts_with("p:") => *over(&mut o, &k[2..]) = match cur { 1 => Some(true), 2 => Some(false), _ => None },
                (Row::Chips { cur, .. }, "multi_max") => o.multi_max = (*cur > 0).then(|| *cur as u8 * 2),
                (Row::Chips { cur: 0, .. }, "week") => {
                    o.week = None;
                    o.schedule = None;
                    o.days = None;
                    o.daily_min = None;
                }
                (Row::Chips { .. }, "week") | (_, "week_edit") => open_week = true,
                (Row::Switch { on, .. }, "own") => o.denied = on.then(|| base.denied.clone()),
                (Row::Switch { on, .. }, k) if k.starts_with("g:") => {
                    if let Some(d) = o.denied.as_mut() {
                        let id = k[2..].to_string();
                        d.retain(|x| *x != id);
                        if !on {
                            d.push(id);
                        }
                    }
                }
                (_, "clear") if e == Ev::Pressed => o = PermsOver::default(),
                _ => {}
            }
        }
        if open_week {
            let lv = if friend { Level::Friend } else { Level::Guest };
            let mine = o.week.clone().unwrap_or_else(|| effective(&self.prof, lv, user).map(|p| p.week_view()).unwrap_or_default());
            let a = &self.prof.access;
            self.p5_horario = Some(super::p5::horario::Horario::new(3, [a.friends.week_view(), a.guests.week_view(), a.mine.week_view(), mine], Some(user.to_string())));
            super::p5::sfx::play("abrir");
        }
        if horario_open {
            let screen = ctx.content_rect();
            let pc = if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "PC-Salón".into() } else { crate::account::my_label() };
            if let Some(out) = self.p5_horario.as_mut().and_then(|h| h.ui(&ctx, screen, &super::p5::horario::Data { pc })) {
                if let super::p5::horario::Out::Save(list) = out {
                    for (tab, w) in list {
                        match tab {
                            0 => self.prof.access.friends.week = Some(w),
                            1 => self.prof.access.guests.week = Some(w),
                            2 => self.prof.access.mine.week = Some(w),
                            _ => {
                                o.week = Some(w);
                                o.schedule = None;
                                o.days = None;
                                o.daily_min = None;
                            }
                        }
                    }
                    let _ = profile::save_profile(&self.prof);
                }
                self.p5_horario = None;
            }
        }
        if o != before {
            if o.is_empty() {
                self.prof.access_ex.remove(user);
            } else {
                self.prof.access_ex.insert(user.to_string(), o);
            }
            let _ = profile::save_profile(&self.prof);
        }
        if back {
            self.p5_persona = None;
            self.screen = if self.person_from_profile { Screen::UserProfile(user.to_string()) } else { Screen::Access };
        }
    }
}
