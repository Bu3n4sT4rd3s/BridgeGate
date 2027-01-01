//! Navegación nueva (ver diseno/spec-navegacion.md): barra superior, menú de inicio (P-00),
//! Ajustes (P-70), ficha del juego (P-11), ficha del PC (P-21), añadir un PC (P-22) y Ayuda (P-80).

use super::*;
use puente_proto::AccReq;

const GREEN: Color32 = Color32::from_rgb(90, 200, 120);
const BLUE: Color32 = Color32::from_rgb(110, 170, 255);
const AMBER: Color32 = Color32::from_rgb(230, 180, 80);

/// Secciones de Ajustes (P-70), en orden.
const SECTIONS: [(&str, &str); 7] = [
    ("Cuenta y seguridad", "Account and security"),
    ("Apariencia", "Appearance"),
    ("Jugar en otro PC", "Playing on another PC"),
    ("Compartir este PC", "Sharing this PC"),
    ("Atajos de teclado", "Keyboard shortcuts"),
    ("Notificaciones", "Notifications"),
    ("Avanzado", "Advanced"),
];

fn sec_name(i: u8) -> String {
    let (es, en_) = SECTIONS[(i as usize).min(SECTIONS.len() - 1)];
    if en() { en_.into() } else { es.into() }
}

/// Explicación corta bajo una opción.
fn help(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).small().weak());
    ui.add_space(4.0);
}

/// Entrada grande del menú de inicio: título y subtexto. Devuelve true al pulsarla.
fn menu_entry(ui: &mut egui::Ui, title: String, sub: String, strong: bool) -> bool {
    menu_entry_r(ui, title, sub, strong).clicked()
}

fn menu_entry_r(ui: &mut egui::Ui, title: String, sub: String, strong: bool) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    let fg = ui.visuals().strong_text_color();
    job.append(&title, 0.0, egui::TextFormat { font_id: FontId::proportional(if strong { 22.0 } else { 19.0 }), color: if strong { GREEN } else { fg }, ..Default::default() });
    if !sub.is_empty() {
        job.append(&format!("\n{sub}"), 0.0, egui::TextFormat { font_id: FontId::proportional(12.5), color: ui.visuals().weak_text_color(), ..Default::default() });
    }
    ui.add(egui::Button::new(job).min_size(Vec2::new(360.0, if sub.is_empty() { 44.0 } else { 58.0 })).corner_radius(10))
}

/// Claves de los avisos pendientes de la cuenta (invitaciones, amistad, vincular PC).
fn pending_keys() -> Vec<String> {
    let mut k: Vec<String> = crate::account::invites().iter().map(|i| format!("inv:{}", i.token)).collect();
    if let Some(i) = crate::account::info() {
        k.extend(i.requests_in.iter().map(|r| format!("fr:{r}")));
        k.extend(i.link_requests.iter().map(|r| format!("link:{}", r.id)));
    }
    k
}

/// Avisos pendientes (para el título del panel).
fn pending_count() -> usize {
    let info = crate::account::info();
    crate::account::invites().len() + info.as_ref().map(|i| i.requests_in.len() + i.link_requests.len()).unwrap_or(0)
}

/// (muestra) la pregunta de ZX se abre una sola vez.
static MUESTRA_MODO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// «LIBRE · IRON TIDE ABIERTO» / «2 JUGANDO · IRON TIDE»… (ZX).
fn pc_state_line(pc: &crate::account::MyPc) -> String {
    let en = p5::en();
    let game = pc.game.trim();
    if pc.local {
        return if en { "OWNER PLAYING THERE".into() } else { "SU DUEÑO ESTÁ JUGANDO".into() };
    }
    if pc.players > 0 {
        return if en { format!("{} PLAYING · {}", pc.players, game) } else { format!("{} JUGANDO · {}", pc.players, game) };
    }
    match (game.is_empty(), en) {
        (true, false) => "LIBRE".into(),
        (true, true) => "FREE".into(),
        (false, false) => format!("LIBRE · {game} ABIERTO"),
        (false, true) => format!("FREE · {game} OPEN"),
    }
}

/// Lista de la Biblioteca ya calculada (ver `biblioteca_screen`).
pub(super) struct BibCache {
    at: std::time::Instant,
    key: u64,
    /// Pestaña efectiva (la pedida puede no existir ya).
    tab: u8,
    items: Vec<p5::biblioteca::Item>,
    /// De dónde sale la carátula de cada juego de `items`.
    tex: Vec<BibTex>,
    pc_tabs: Vec<String>,
    uninstalled: usize,
    notices: usize,
}

enum BibTex {
    Local(String),
    Name(String),
}

impl App {
    /// Avisos pendientes (puntito de la foto y «Mi perfil»).
    /// Solo cuentan los que no se han visto aún en «Mi perfil».
    pub(super) fn notice_count(&self) -> usize {
        self.notice_keys().iter().filter(|k| !self.notices_seen.contains(*k)).count()
    }

    fn notice_keys(&self) -> Vec<String> {
        let mut k = pending_keys();
        if let Some(u) = &self.update_notice {
            k.push(format!("upd:{u}"));
        }
        if crate::update::blocked() != 0 {
            k.push(format!("updblk:{}", crate::update::blocked()));
        }
        if let Some((appid, _)) = super::avisos::steam_input_notice() {
            k.push(format!("steamin:{appid}"));
        }
        if let Some(t) = &self.ticket_notice {
            k.push(format!("tk:{t}"));
        }
        if let Some(h) = &self.host {
            k.extend(h.join_asks().into_iter().map(|(id, _)| format!("ask:{id}")));
        }
        k
    }

    /// Al abrir «Mi perfil» los avisos que hay pasan a vistos (el puntito se quita).
    pub(super) fn mark_notices_seen(&mut self) {
        self.notices_seen = self.notice_keys().into_iter().collect();
    }

    // ------------------------------------------------------------ barra superior

    fn screen_title(&self) -> String {
        match &self.screen {
            Screen::Menu => "Bridge;Gate".into(),
            Screen::Home => tx!("Mis juegos", "My games"),
            Screen::Profile => tx!("Mi perfil", "My profile"),
            Screen::Hosts | Screen::PcCfg(_) | Screen::AddPc => tx!("Jugar en otro PC", "Play on another PC"),
            Screen::Remote => self.connected_to.clone().unwrap_or_else(|| tx!("Jugar en otro PC", "Play on another PC")),
            Screen::Clients | Screen::Access | Screen::Person(_) => tx!("Compartir este PC", "Share this PC"),
            Screen::Friends => tx!("Amigos", "Friends"),
            Screen::UserProfile(_) => tx!("Perfil", "Profile"),
            Screen::GameCfg(_) => tx!("Mis juegos", "My games"),
            Screen::Settings(_) => tx!("Ajustes", "Settings"),
        }
    }

    /// Pantalla a la que se vuelve con «‹» / Esc.
    fn parent_screen(&self) -> Screen {
        match &self.screen {
            Screen::GameCfg(_) => Screen::Home,
            Screen::PcCfg(_) | Screen::AddPc => Screen::Hosts,
            Screen::Access => Screen::Clients,
            // (abierta desde el perfil de alguien, vuelve a su perfil)
            Screen::Person(u) if self.person_from_profile => Screen::UserProfile(u.clone()),
            Screen::Person(_) => Screen::Access,
            _ => Screen::Menu,
        }
    }

    pub(super) fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Esc = volver (si no se está escribiendo ni hay otra ventana encima)
        // (en el overlay, Esc ya lo cierra: no además volver atrás)
        if self.screen != Screen::Menu && !self.overlay && self.ctl.is_none() && ctx.input(p5::esc_once) && ctx.memory(|m| m.focused().is_none()) {
            self.screen = self.parent_screen();
        }
        ui.horizontal(|ui| {
            if self.screen == Screen::Menu {
                ui.label(RichText::new("Bridge;Gate").size(22.0).strong());
            } else {
                let parent = self.parent_screen();
                let back = if parent == Screen::Menu { tx!("‹ Menú", "‹ Menu") } else { tx!("‹ Volver", "‹ Back") };
                if ui.button(RichText::new(back).size(15.0)).clicked() {
                    self.screen = parent;
                }
                ui.add_space(8.0);
                ui.label(RichText::new(self.screen_title()).size(20.0).strong());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tex = self.avatar_tex(&ctx);
                let n = self.notice_count();
                let r = avatar_circle(ui, &self.prof.name, tex.as_ref(), 34.0).on_hover_text(if n > 0 { tx!("Mi perfil · {n} aviso(s)", "My profile · {n} notice(s)") } else { tx!("Mi perfil", "My profile") });
                if n > 0 {
                    // puntito con el número de avisos (se ven dentro de Mi perfil)
                    let c = Pos2::new(r.rect.right() - 3.0, r.rect.top() + 3.0);
                    ui.painter().circle_filled(c, 8.0, Color32::from_rgb(230, 70, 60));
                    ui.painter().text(c, egui::Align2::CENTER_CENTER, if n > 9 { "9+".to_string() } else { n.to_string() }, FontId::proportional(10.0), Color32::WHITE);
                }
                if r.clicked() {
                    self.screen = Screen::Profile;
                }
                ui.add_space(8.0);
                ui.label(self.status_text());
            });
        });
    }

    /// Estado corto para la barra: jugando en otro PC / compartiendo / sin compartir.
    fn status_text(&self) -> RichText {
        if matches!(self.conn, Conn::Playing) {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
            let to = self.connected_to.clone().unwrap_or_default();
            return RichText::new(match st.state.as_str() {
                "abriendo" | "jugando" => tx!("▶ «{}» en «{to}»", "▶ «{}» on «{to}»", st.name),
                _ => tx!("▶ Conectado a «{to}»", "▶ Connected to «{to}»"),
            })
            .color(BLUE)
            .strong();
        }
        match (&self.host, self.prof.sharing) {
            (Some(h), true) => match h.playing() {
                Some((k, _)) if k == crate::room::LOCAL_KEY => RichText::new(tx!("● Jugando aquí con amigos", "● Playing here with friends")).color(GREEN),
                Some((_, n)) => RichText::new(tx!("● «{n}» está en este PC", "● «{n}» is on this PC")).color(GREEN),
                None => RichText::new(tx!("○ Compartiendo", "○ Sharing")).weak(),
            },
            (Some(_), false) => RichText::new(tx!("○ Sin compartir", "○ Not sharing")).weak(),
            (None, _) if self.host_err.is_some() => RichText::new(tx!("⚠ No se puede compartir", "⚠ Can't share")).color(AMBER),
            _ => RichText::new(""),
        }
    }

    /// Contenido de la pantalla actual (en la ventana y dentro del overlay, pestaña Puente).
    pub(super) fn screen_content(&mut self, ui: &mut egui::Ui) {
        let screen = self.screen.clone();
        match screen {
            Screen::Menu => self.menu_screen(ui),
            Screen::Home => self.home(ui),
            Screen::Remote => self.remote_screen(ui),
            Screen::Friends => self.friends_screen(ui),
            Screen::Settings(t) => self.settings_screen(ui, t),
            // (estas no tienen su propia barra: si no caben, se cortaba el texto)
            other => {
                egui::ScrollArea::vertical().id_salt(("pantalla_sc", std::mem::discriminant(&other))).auto_shrink([false, false]).show(ui, |ui| match other {
                    Screen::Profile => self.profile_screen(ui),
                    Screen::Hosts => self.hosts_screen(ui),
                    Screen::Clients => self.clients_screen(ui),
                    Screen::GameCfg(id) => self.game_cfg_screen(ui, &id),
                    Screen::PcCfg(id) => self.pc_cfg_screen(ui, &id),
                    Screen::AddPc => self.add_pc_screen(ui),
                    Screen::Access => self.access_screen(ui),
                    Screen::Person(u) => self.person_screen(ui, &u),
                    Screen::UserProfile(u) => self.user_profile_screen(ui, &u),
                    _ => {}
                });
            }
        }
    }

    // ------------------------------------------------------------ P-00 · menú de inicio

    pub(super) fn menu_screen(&mut self, ui: &mut egui::Ui) {
        if self.need_account(ui) {
            return;
        }
        let pcs = crate::account::my_pcs();
        let on = pcs.iter().filter(|p| p.online).count();
        let info = crate::account::info();
        let friends_on = info.as_ref().map(|i| i.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).count()).unwrap_or(0);
        let invites = crate::account::invites().len();
        let mut go: Option<Screen> = None;
        // (sin barra de arriba: título y estado aquí)
        if self.ctl.is_none() && ui.ctx().input(p5::esc_once) {
            self.exit_confirm = false;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Bridge;Gate").size(26.0).strong());
            ui.add_space(10.0);
            ui.label(self.status_text());
        });
        ui.add_space(6.0);
        ui.horizontal_top(|ui| {
            // ---- entradas
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                // Continuar (solo si hay algo que continuar)
                if matches!(self.conn, Conn::Playing) {
                    let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
                    let to = self.connected_to.clone().unwrap_or_default();
                    let t = if matches!(st.state.as_str(), "abriendo" | "jugando") { tx!("▶ Volver a «{}»", "▶ Back to «{}»", st.name) } else { tx!("▶ Volver a «{to}»", "▶ Back to «{to}»") };
                    if menu_entry(ui, t, tx!("Sigues conectado a «{to}»", "You're still connected to «{to}»"), true) {
                        go = Some(Screen::Remote);
                    }
                } else if self.host.as_ref().and_then(|h| h.local_id()).is_some() {
                    if menu_entry(ui, tx!("👥 Ver la sala", "👥 See the room"), tx!("Estás jugando aquí con amigos: jugadores, papeles y chat", "You're playing here with friends: players, roles and chat"), true) {
                        go = Some(Screen::Clients);
                    }
                }
                if menu_entry(ui, tx!("Mis juegos", "My games"), tx!("Juega en este PC · {} juegos", "Play on this PC · {} games", self.local.len()), false) {
                    go = Some(Screen::Home);
                }
                let sub = if pcs.is_empty() { tx!("Usa los juegos de otro de tus PCs desde aquí", "Use another of your PCs' games from here") } else { tx!("{on} de {} encendidos", "{on} of {} on", pcs.len()) };
                if menu_entry(ui, tx!("Jugar en otro PC", "Play on another PC"), sub, false) {
                    crate::account::send(AccReq::Get);
                    go = Some(if matches!(self.conn, Conn::Playing) { Screen::Remote } else { Screen::Hosts });
                }
                let share_sub = match (&self.host, self.prof.sharing) {
                    (_, false) => tx!("No se está compartiendo", "Not being shared"),
                    (Some(h), true) => match h.playing() {
                        Some((k, _)) if k == crate::room::LOCAL_KEY => tx!("Estás jugando aquí con amigos", "You're playing here with friends"),
                        Some((_, n)) => tx!("«{n}» está jugando en este PC", "«{n}» is playing on this PC"),
                        None => tx!("Compartiendo · nadie conectado", "Sharing · nobody connected"),
                    },
                    _ => tx!("Deja que tus amigos o tus otros PCs jueguen en este", "Let your friends or other PCs play on this one"),
                };
                if menu_entry(ui, tx!("Compartir este PC", "Share this PC"), share_sub, false) {
                    self.reload_peers();
                    go = Some(Screen::Clients);
                }
                let fsub = if invites > 0 { tx!("{friends_on} en línea · {invites} invitación(es)", "{friends_on} online · {invites} invite(s)") } else { tx!("{friends_on} en línea", "{friends_on} online") };
                if menu_entry(ui, tx!("Amigos", "Friends"), fsub, false) {
                    crate::account::send(AccReq::Get);
                    go = Some(Screen::Friends);
                }
                let n = self.notice_count();
                let r = menu_entry_r(ui, tx!("Mi perfil", "My profile"), if n > 0 { tx!("{n} aviso(s) nuevo(s)", "{n} new notice(s)") } else { tx!("Tu foto, tu marco, tus estadísticas y tus partidas", "Your photo, frame, stats and sessions") }, false);
                if n > 0 {
                    // puntito con el número (se quita al entrar)
                    let c = Pos2::new(r.rect.right() - 18.0, r.rect.center().y);
                    ui.painter().circle_filled(c, 10.0, Color32::from_rgb(230, 70, 60));
                    ui.painter().text(c, egui::Align2::CENTER_CENTER, if n > 9 { "9+".to_string() } else { n.to_string() }, FontId::proportional(11.0), Color32::WHITE);
                }
                if r.clicked() {
                    go = Some(Screen::Profile);
                }
                if menu_entry(ui, tx!("Ajustes", "Settings"), tx!("También la ayuda", "Help too"), false) {
                    go = Some(Screen::Settings(0));
                }
                if menu_entry(ui, tx!("Salir", "Quit"), String::new(), false) {
                    if self.host.is_some() && self.prof.sharing {
                        self.exit_confirm = true;
                    } else {
                        self.tray.exit.store(true, Ordering::SeqCst);
                    }
                }
                if self.exit_confirm {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(340.0);
                        ui.label(tx!("Si sales, nadie podrá conectarse a este PC. ¿Salir o dejar Bridge;Gate junto al reloj?", "If you quit, nobody can connect to this PC. Quit or keep Bridge;Gate next to the clock?"));
                        ui.horizontal(|ui| {
                            if ui.button(tx!("Dejar junto al reloj", "Keep next to the clock")).clicked() {
                                self.exit_confirm = false;
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
                            }
                            if ui.button(tx!("Salir", "Quit")).clicked() {
                                self.tray.exit.store(true, Ordering::SeqCst);
                            }
                            if ui.button(tx!("Cancelar", "Cancel")).clicked() {
                                self.exit_confirm = false;
                            }
                        });
                    });
                }
            });
            ui.add_space(24.0);
            // ---- panel lateral: amigos jugando
            ui.vertical(|ui| {
                ui.set_max_width(420.0);
                if let Some(info) = &info {
                    let playing: Vec<(String, String)> = info
                        .friends
                        .iter()
                        .flat_map(|f| {
                            f.devices.iter().filter(|d| d.online).filter_map(move |d| {
                                let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
                                let g = v["game"].as_str().unwrap_or("").to_string();
                                (!g.is_empty()).then(|| (f.name.clone(), g))
                            })
                        })
                        .collect();
                    if !playing.is_empty() {
                        ui.add_space(10.0);
                        ui.label(RichText::new(tx!("Amigos jugando", "Friends playing")).strong());
                        for (who, g) in playing.iter().take(6) {
                            ui.label(RichText::new(tx!("● {who} juega a «{g}»", "● {who} is playing «{g}»")).color(GREEN));
                        }
                        help(ui, tx!("Pídeles que te inviten o que te den un código.", "Ask them to invite you or give you a code."));
                    }
                }
            });
        });
        if let Some(s) = go {
            self.screen = s;
        }
    }

    /// P-00 · Inicio del rediseño Bridge;Gate (`ui/p5/inicio.rs`) con los datos reales.
    /// P-30 · Compartir este PC del rediseño.
    /// Compartir «1 hora» / «solo esta partida»: se cierra solo.
    pub(super) fn share_mode_tick(&mut self, ctx: &egui::Context) {
        if !self.prof.sharing {
            self.share_until = None;
            self.share_played = false;
            return;
        }
        let busy = self.host.as_ref().is_some_and(|h| h.playing().is_some() || h.local_id().is_some());
        let close = match self.share_mode {
            1 => {
                // (compartir se puede volver a encender desde la bandeja: la hora cuenta igual)
                self.share_until.get_or_insert_with(|| std::time::Instant::now() + std::time::Duration::from_secs(3600));
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
                self.share_until.is_some_and(|t| std::time::Instant::now() >= t)
            }
            2 => {
                if busy {
                    self.share_played = true;
                }
                self.share_played && !busy
            }
            _ => false,
        };
        if close {
            self.prof.sharing = false;
            let _ = profile::save_profile(&self.prof);
            if let Some(h) = &self.host {
                h.disconnect();
            }
            self.share_until = None;
            self.share_played = false;
        }
    }

    pub(super) fn compartir_screen(&mut self, ui: &mut egui::Ui) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        use p5::compartir::{Action, Slot};
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        // (muestra: «crear sala» abre una sala de mentira y van entrando jugadores)
        static MUESTRA_SALA: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        let fake = if muestra { *MUESTRA_SALA.lock().unwrap() } else { None };
        let room_on = self.host.as_ref().and_then(|h| h.local_id()).is_some() || muestra && !self.p5_salon_closed && (std::env::var_os("PUENTE_P5_SALON").is_some() || fake.is_some());
        // con la sala abierta, su propia pantalla (zw_sala): se entra directamente al crearla
        if room_on {
            self.salon_p5(ui, true);
            p5::compartir::crt_overlay(&ctx, &p5::Lienzo::fit(ui.max_rect()));
            p5::compartir::gates_overlay(&ctx, &p5::Lienzo::fit(ui.max_rect()));
            if self.p5_salon_closed {
                *MUESTRA_SALA.lock().unwrap() = None;
            }
            return;
        }
        self.p5_salon_closed = false;
        // (mientras la sala se está abriendo, aquí siguen los portones y el negro: si la sala tarda
        // unos fotogramas en existir, no se ve Compartir con las puertas abiertas por debajo)
        {
            let l = p5::Lienzo::fit(ui.max_rect());
            p5::compartir::gates_overlay(&ctx, &l);
            if p5::compartir::CRT_AT.lock().unwrap().is_some() {
                ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("crt_espera"))).rect_filled(p5::app_rect(&l), 0.0, egui::Color32::BLACK);
            }
        }
        // «abrir sala»: primero la transición tapa Compartir y a mitad se abre la sala de verdad
        // (antes saltaba de golpe a la sala)
        static OPEN_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        let due = OPEN_AT.lock().unwrap().is_some_and(|t| std::time::Instant::now() >= t);
        if due {
            *OPEN_AT.lock().unwrap() = None;
            if let Some(h) = &self.host {
                h.local_start();
            } else if muestra {
                *MUESTRA_SALA.lock().unwrap() = Some(std::time::Instant::now());
            } else {
                // (este PC no está compartiendo: sin sala que encender, la pantalla se quedaba en negro)
                *p5::compartir::CRT_AT.lock().unwrap() = None;
            }
        } else if OPEN_AT.lock().unwrap().is_some() {
            ctx.request_repaint();
        }
        let mut slots: Vec<Option<Slot>> = vec![None, None, None, None];
        if let Some(view) = self.host.as_ref().and_then(|h| h.room_view()) {
            for m in view.members.iter().filter(|m| !m.spectator) {
                let i = (m.slot.max(1) as usize - 1).min(3);
                if slots[i].is_none() {
                    slots[i] = Some(Slot { user: m.user.clone(), device: m.device.clone(), keyboard: m.keyboard, admin: m.admin });
                }
            }
        } else if let Some(t0) = fake {
            let e = t0.elapsed().as_secs_f32();
            let all = [("JUGADOR", "PC-SALÓN", true, true), ("Ana", "PC-ANA", false, false), ("Kai", "PORTÁTIL-KAI", false, false)];
            for (i, (u, dv, kb, ad)) in all.iter().enumerate() {
                if e > [1.76, 4.26, 5.66][i] {
                    slots[i] = Some(Slot { user: (*u).into(), device: (*dv).into(), keyboard: *kb, admin: *ad });
                }
            }
            ctx.request_repaint();
        } else if muestra && room_on {
            slots[0] = Some(Slot { user: "JUGADOR".into(), device: "PC-SALÓN".into(), keyboard: true, admin: true });
            slots[1] = Some(Slot { user: "Ana".into(), device: "PC-ANA".into(), keyboard: false, admin: false });
        }
        let remote = match self.host.as_ref().and_then(|h| h.playing()) {
            Some((key, n)) if key != crate::room::LOCAL_KEY => {
                let who = self.clients.iter().find(|c| c.noise_public == key).map(|c| c.shown_name().to_string()).unwrap_or(n);
                let st = backend::game_status();
                Some((who, if matches!(st.state.as_str(), "abriendo" | "jugando") { t(&format!("está jugando a «{}»", st.name), &format!("is playing «{}»", st.name)) } else { t("está conectado", "is connected") }))
            }
            _ => None,
        };
        let st = backend::game_status();
        let (game, game_state) = match st.state.as_str() {
            "abriendo" => (st.name.clone(), t("ABRIÉNDOSE…", "OPENING…")),
            "jugando" => (st.name.clone(), t("ABIERTO AHORA EN ESTE PC", "OPEN NOW ON THIS PC")),
            _ if muestra => ("Iron Tide".into(), t("ABIERTO AHORA EN ESTE PC", "OPEN NOW ON THIS PC")),
            _ => (String::new(), String::new()),
        };
        // (usuario de verdad detrás de «usuario» o «usuario-PC»: yo o un amigo; para su foto)
        let known = |label: &str| -> Option<String> {
            let info = crate::account::info()?;
            let lo = label.to_lowercase();
            info.name.clone().into_iter().chain(info.friends.iter().map(|f| f.name.clone())).filter(|n| lo == n.to_lowercase() || lo.starts_with(&format!("{}-", n.to_lowercase()))).max_by_key(|n| n.len())
        };
        let remote_now = if let Some((who, _)) = &remote {
            let since = self.host.as_ref().and_then(|h| h.playing_since());
            let user = since.as_ref().map(|s| s.0.clone()).filter(|u| !u.is_empty()).or_else(|| known(who));
            let avatar = user.as_deref().and_then(|u| self.user_avatar_tex(&ctx, u));
            let st = backend::game_status();
            let mins = since.map(|s| crate::store::now_secs().saturating_sub(s.1) / 60);
            Some(p5::compartir::Remote { name: who.clone(), avatar, game: if matches!(st.state.as_str(), "abriendo" | "jugando") { st.name } else { String::new() }, mins })
        } else if muestra && std::env::var_os("PUENTE_P5_REMOTO").is_some() {
            Some(p5::compartir::Remote { name: "Ana".into(), avatar: None, game: "Iron Tide".into(), mins: Some(38) })
        } else {
            None
        };
        let mut last: Vec<p5::compartir::Last> = Vec::new();
        for r in profile::room_history().iter().rev().take(4) {
            let who = r.players.first().cloned().unwrap_or_default();
            let user = known(&who);
            let name = user.clone().unwrap_or_else(|| who.clone());
            let game = r.games.first().cloned().unwrap_or_default();
            let up = name.to_uppercase();
            let line = if game.is_empty() { t(&format!("{up} entró"), &format!("{up} joined")) } else { t(&format!("{up} jugó a {game}"), &format!("{up} played {game}")) };
            let sub = format!("{} · {}", profile::ago(r.start), profile::duration_text(r.played_secs().max(60))).to_uppercase();
            let avatar = user.as_deref().and_then(|u| self.user_avatar_tex(&ctx, u));
            last.push(p5::compartir::Last { name, avatar, line, sub });
        }
        if muestra && last.is_empty() {
            for (n, line, sub) in [("Ana", "ANA jugó a Iron Tide", "AYER · 2 H"), ("Kai", "KAI entró con código", "LUN · 40 MIN"), ("PC-Estudio", "PC-ESTUDIO vio el escritorio", "DOM · 15 MIN"), ("Marcos", "MARCOS jugó a Ashfall", "28 NOV · 1 H")] {
                last.push(p5::compartir::Last { name: n.into(), avatar: None, line: line.into(), sub: sub.into() });
            }
        }
        let log = p5::sesiones::muestra().unwrap_or_else(|| {
            let en = p5::en();
            profile::room_history()
                .iter()
                .rev()
                .map(|r| p5::sesiones::Fila {
                    start: r.start,
                    what: if r.games.is_empty() { if en { "On this PC".into() } else { "En este PC".into() } } else { r.games.join(", ") },
                    dur: profile::duration_text(r.played_secs().max(60)),
                    who: r.players.join(", "),
                })
                .collect()
        });
        let a = &self.prof.access;
        let lvl = |p: &crate::profile::Perms| if p.desktop { t("TODO", "ALL") } else { t("JUGAR", "PLAY") };
        let access = t(&format!("MIS PCS: {} · AMIGOS: {} · CÓDIGO: {}", lvl(&a.mine), lvl(&a.friends), lvl(&a.guests)), &format!("MY PCS: {} · FRIENDS: {} · CODE: {}", lvl(&a.mine), lvl(&a.friends), lvl(&a.guests)));
        let data = p5::compartir::Data {
            pc: if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "PC-Salón".into() } else { crate::account::my_label() },
            sharing: self.prof.sharing,
            error: self.host_err.as_ref().map(|e| (e.clone(), e.contains("ya está abierto"))),
            room_on,
            slots,
            remote_now,
            friends: crate::account::info().map(|i| i.friends.len()).unwrap_or(if muestra { 4 } else { 0 }),
            last,
            remote,
            game,
            game_state,
            log,
            access,
            notices: self.notice_count(),
            who: (self.prof.room_friends, self.prof.room_codes),
            max: self.prof.room_max.clamp(1, 8),
            pc_lines: if muestra && !cfg!(windows) {
                vec![(t("GRÁFICA", "GRAPHICS"), "RTX 4070 · RYZEN 7 7800X3D".into()), (t("PANTALLA", "SCREEN"), "2560×1440 · 144 HZ".into()), (t("RED", "NETWORK"), t("LAN · ENCENDIDO 4 H 12", "LAN · ON FOR 4 H 12"))]
            } else {
                pc_rows()
            },
            levels: {
                let lv = |p: &crate::profile::Perms| if p.desktop { t("TODO", "EVERYTHING") } else { t("SOLO JUGAR", "PLAY ONLY") };
                let sched = |p: &crate::profile::Perms| p.schedule.map(|(a, b)| format!(" · {a}–{b} H")).unwrap_or_default();
                let yn = |b: bool| if b { t("SÍ", "YES") } else { "NO".to_string() };
                vec![
                    (t("MIS PCS", "MY PCS"), lv(&a.mine), yn(a.mine.enter)),
                    (t("AMIGOS", "FRIENDS"), format!("{}{}", lv(&a.friends), sched(&a.friends)), yn(a.friends.enter && self.prof.room_friends)),
                    (t("CON CÓDIGO", "WITH A CODE"), format!("{}{}", lv(&a.guests), sched(&a.guests)), if a.guests.enter && self.prof.room_codes { t("AL CREARLO", "WHEN CREATED") } else { "NO".to_string() }),
                ]
            },
            always: backend::service_enabled() && *self.autostart.get_or_insert_with(backend::autostart_enabled),
            mode: self.share_mode,
            mode_left: if self.share_mode == 1 { self.share_until.map(|u| u.saturating_duration_since(std::time::Instant::now()).as_secs()) } else { None },
            screens: Vec::new(),
            screen_sel: None,
            band: Vec::new(),
        };
        let input = self.p5_prev == Screen::Clients && self.p5_sweep.is_none();
        let scr = self.p5_comp.get_or_insert_with(|| Box::new(p5::compartir::Compartir::new(&ctx)));
        match scr.ui(ui, &data, input) {
            None => {}
            Some(Action::Back) => self.screen = Screen::Menu,
            Some(Action::ToggleShare) => {
                self.prof.sharing = !self.prof.sharing;
                self.share_until = (self.prof.sharing && self.share_mode == 1).then(|| std::time::Instant::now() + std::time::Duration::from_secs(3600));
                self.share_played = false;
                let _ = profile::save_profile(&self.prof);
                p5::sfx::play("interruptor");
                if !self.prof.sharing {
                    if let Some(h) = &self.host {
                        h.disconnect();
                    }
                }
            }
            Some(Action::CreateRoom) => {
                // (las puertas ya se han cerrado hacia dentro: la sala se abre ya y se enciende por pantallas)
                *OPEN_AT.lock().unwrap() = Some(std::time::Instant::now());
                ctx.request_repaint();
            }
            Some(Action::Always(on)) => {
                if backend::service_enabled() != on {
                    backend::set_service(on);
                }
                if backend::autostart_enabled() != on {
                    backend::set_autostart(on);
                }
                self.autostart = Some(backend::autostart_enabled());
            }
            Some(Action::Mode(m)) => {
                self.share_mode = m;
                self.share_until = (self.prof.sharing && m == 1).then(|| std::time::Instant::now() + std::time::Duration::from_secs(3600));
                self.share_played = false;
            }
            Some(Action::Invite) => self.screen = Screen::Friends,
            Some(Action::Screen(_)) | Some(Action::Band(..)) => {}
            Some(Action::Who(f, c)) => {
                self.prof.room_friends = f;
                self.prof.room_codes = c;
                let _ = profile::save_profile(&self.prof);
            }
            Some(Action::Max(n)) => {
                self.prof.room_max = n;
                let _ = profile::save_profile(&self.prof);
            }
            Some(Action::EndRoom) => {
                if let Some(h) = &self.host {
                    h.local_stop();
                } else if muestra {
                    *MUESTRA_SALA.lock().unwrap() = None;
                }
            }
            Some(Action::OpenRoom) => self.p5_classic = true,
            Some(Action::Library) => self.screen = Screen::Home,
            Some(Action::Access) => self.screen = Screen::Access,
            Some(Action::MoreSettings) => self.screen = Screen::Settings(3),
            Some(Action::Disconnect) => {
                if let Some(h) = &self.host {
                    h.disconnect();
                }
            }
            Some(Action::FixOld) => {
                backend::close_other_instances();
                self.host_err = None;
                self.start_sharing(ctx.clone());
            }
        }
    }

    /// P-22 · Añadir un PC del rediseño.
    pub(super) fn anadir_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Muestra (solo con PUENTE_P5_MUESTRA): código al pulsar ENTER y peticiones que llegan y se contestan.
        static MUESTRA_AN: std::sync::Mutex<(Option<std::time::Instant>, Vec<String>)> = std::sync::Mutex::new((None, Vec::new()));
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        let (m_code, m_reqs) = if muestra {
            let g = MUESTRA_AN.lock().unwrap();
            let code = g.0.map(|_| "7K4-P9Q".to_string());
            let e = g.0.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
            let reqs: Vec<(String, String)> = [("a", "PC-SALÓN", 1.0), ("b", "PORTÁTIL-ANA", 1.8)].iter().filter(|r| e > r.2 && !g.1.iter().any(|x| x == r.0)).map(|r| (r.0.to_string(), r.1.to_string())).collect();
            (code, reqs)
        } else {
            (None, Vec::new())
        };
        let data = p5::anadir::Data {
            user: crate::account::my_name().unwrap_or_else(|| "JUGADOR".into()),
            code: if muestra { m_code } else { crate::account::link_code() },
            requests: if muestra { m_reqs } else { crate::account::info().map(|i| i.link_requests.iter().map(|r| (r.id.clone(), r.label.clone())).collect()).unwrap_or_default() },
            notices: self.notice_count(),
            server_msg: crate::account::message(),
        };
        if muestra {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let input = self.p5_prev == Screen::AddPc && self.p5_sweep.is_none();
        let scr = self.p5_anadir.get_or_insert_with(|| Box::new(p5::anadir::Anadir::new(&ctx)));
        match scr.ui(ui, &data, input) {
            Some(p5::anadir::Action::Back) => self.screen = Screen::Hosts,
            Some(p5::anadir::Action::CreateCode) if muestra => MUESTRA_AN.lock().unwrap().0 = Some(std::time::Instant::now()),
            Some(p5::anadir::Action::Answer(id, _)) if muestra => MUESTRA_AN.lock().unwrap().1.push(id),
            Some(p5::anadir::Action::CreateCode) => crate::account::send(AccReq::LinkCode),
            Some(p5::anadir::Action::Answer(id, ok)) => crate::account::send(AccReq::LinkAnswer { device: id, ok }),
            None => {}
        }
    }

    /// P-21 · Ficha de un PC del rediseño.
    pub(super) fn pc_screen(&mut self, ui: &mut egui::Ui, id: &str) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        use p5::form::{Ev, Row};
        #[derive(Clone, Copy, PartialEq)]
        enum Tag {
            None,
            Preset,
            Mbps,
            Fps,
            Res,
            Codec,
            Sens,
            Mon,
            Name,
            RemB(&'static str),
            RemMax,
            RemSpec,
            RemAppr,
            RemSend,
            Unlink,
        }
        let ctx = ui.ctx().clone();
        let found = crate::account::my_pcs().into_iter().find(|p| p.id == id).or_else(|| {
            std::env::var_os("PUENTE_P5_MUESTRA").map(|_| crate::account::MyPc { id: id.into(), label: "PC-Salón".into(), online: true, join: None, game: "Iron Tide".into(), players: 1, macs: vec![], local: false, away: false, wake: true, closed: false, gpu: "RTX 4070".into(), cpu: "Ryzen 7 7800X3D".into(), res: "2560×1440 · 144 Hz".into(), boot: Some(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) - 15120), ..Default::default() })
        });
        let Some(pc) = found else {
            self.screen = Screen::Hosts;
            return;
        };
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let q = profile::pc_quality(&self.prof, id);
        let sens = pc_sensitivity(id);
        let mon = pc_monitor(id).unwrap_or(crate::net::VIEW_DEFAULT);
        let mons: Vec<u8> = vec![crate::net::VIEW_DEFAULT, 0, 1, 2, 3, crate::net::VIEW_ALL];
        let mon_name = |m: u8| match m {
            crate::net::VIEW_DEFAULT => t("AUTOMÁTICA", "AUTOMATIC"),
            crate::net::VIEW_ALL => t("TODAS", "ALL"),
            i => format!("{} {}", t("PANTALLA", "SCREEN"), i + 1),
        };
        let mbps_opts = [5u32, 10, 15, 20, 30, 50, 80];
        let fps_opts = [30u32, 60, 120, 144];
        let res_opts: [Option<(u32, u32)>; 4] = [None, Some((1920, 1080)), Some((1600, 900)), Some((1280, 720))];
        let codecs = ["auto", "hevc", "h264", "av1"];
        let preset_help = match q.preset {
            1 => t("Para cuando vas por Wi-Fi: 60 fps y hasta 15 Mbps.", "For Wi-Fi: 60 fps and up to 15 Mbps."),
            2 => t("Con cable de red: la mejor imagen, hasta 30 Mbps.", "With a network cable: the best picture, up to 30 Mbps."),
            3 => t("Para conexiones lentas o con datos: 720p, 30 fps y 6 Mbps.", "For slow connections or mobile data: 720p, 30 fps and 6 Mbps."),
            4 => t("Eliges tú cada valor. Se aplica la próxima vez que te conectes.", "You choose each value. Applies the next time you connect."),
            _ => t("La de Ajustes › Jugar en otro PC. Cualquier otra manda solo para este PC.", "The one in Settings › Play on another PC. Any other overrides it for this PC only."),
        };
        let mut rows: Vec<Row> = Vec::new();
        let mut tags: Vec<Tag> = Vec::new();
        let mut push = |r: Row, tg: Tag| {
            rows.push(r);
            tags.push(tg);
        };
        push(Row::Group(t("CALIDAD PARA ESTE PC", "QUALITY FOR THIS PC")), Tag::None);
        // u_pc #pista + #lect: deslizador de rombos y lo que pide cada opción
        push(Row::Track { help: preset_help, opts: vec![t("COMO EN AJUSTES", "LIKE SETTINGS"), "WI-FI".into(), t("CABLE", "CABLE"), t("DATOS MÓVILES", "MOBILE DATA"), t("A MANO", "MANUAL")], cur: q.preset as usize }, Tag::Preset);
        {
            let here = t("LA DE ESTA PANTALLA", "THIS SCREEN'S");
            let (r, f, m) = match q.preset {
                0 => ("AUTO".to_string(), "AUTO".to_string(), "AUTO".to_string()),
                1 => (here, "60 FPS".into(), "15".into()),
                2 => (here, "60 FPS".into(), "30".into()),
                3 => ("1280×720".into(), "30 FPS".into(), "6".into()),
                _ => (q.res.map(|(w, h)| format!("{w}×{h}")).unwrap_or(here), format!("{} FPS", q.fps), q.mbps.to_string()),
            };
            push(Row::Readout(vec![(t("RESOLUCIÓN", "RESOLUTION"), r), (t("FOTOGRAMAS", "FRAME RATE"), f), (t("MBPS MÁXIMOS", "MAX MBPS"), m)]), Tag::None);
        }
        if q.preset == 4 {
            push(Row::Chips { title: t("Mbps máximos", "Max Mbps"), help: String::new(), opts: mbps_opts.iter().map(|m| m.to_string()).collect(), cur: mbps_opts.iter().position(|m| *m >= q.mbps).unwrap_or(3) }, Tag::Mbps);
            push(Row::Chips { title: t("Fotogramas", "Frame rate"), help: String::new(), opts: fps_opts.iter().map(|f| format!("{f} FPS")).collect(), cur: fps_opts.iter().position(|f| *f == q.fps).unwrap_or(1) }, Tag::Fps);
            push(Row::Chips { title: t("Resolución", "Resolution"), help: String::new(), opts: vec![t("ESTA PANTALLA", "THIS SCREEN"), "1080P".into(), "900P".into(), "720P".into()], cur: res_opts.iter().position(|r| *r == q.res).unwrap_or(0) }, Tag::Res);
        }
        push(Row::Chips { title: t("Códec", "Codec"), help: if q.preset == 0 { t("Con «Como en Ajustes» manda el de Ajustes; con otra calidad, este.", "With «Like Settings» the one in Settings rules; with any other quality, this one.") } else { t("HEVC da mejor imagen si tu gráfica lo soporta; H.264 funciona en todas.", "HEVC looks better if your GPU supports it; H.264 works everywhere.") }, opts: vec![t("AUTO", "AUTO"), "HEVC".into(), "H.264".into(), "AV1".into()], cur: codecs.iter().position(|c| *c == q.codec).unwrap_or(0) }, Tag::Codec);
        push(Row::Group(t("RATÓN", "MOUSE")), Tag::None);
        // ajuste fino: ← → de 0,1 en 0,1 (0,2×-5×)
        push(Row::Chips { title: t("Sensibilidad", "Sensitivity"), help: if (sens - 1.0).abs() < 0.01 { t("Igual que en este PC. ← → de 0,1 en 0,1 (0,2×-5×).", "Same as on this PC. ← → in steps of 0.1 (0.2×-5×).") } else { t("← → de 0,1 en 0,1 (0,2×-5×).", "← → in steps of 0.1 (0.2×-5×).") }, opts: vec!["−".into(), format!("{sens:.1}×"), "+".into()], cur: 1 }, Tag::Sens);
        push(Row::Group(t("PANTALLA PREFERIDA", "PREFERRED SCREEN")), Tag::None);
        push(Row::Chips { title: t("Pantalla", "Screen"), help: t("Al ver el escritorio de un PC con varios monitores.", "When viewing the desktop of a PC with several monitors."), opts: mons.iter().map(|m| match *m { crate::net::VIEW_DEFAULT => t("AUTO", "AUTO"), crate::net::VIEW_ALL => t("TODAS", "ALL"), i => format!("{}", i + 1) }).collect(), cur: mons.iter().position(|m| *m == mon).unwrap_or(0) }, Tag::Mon);
        push(Row::Group(t("ENCENDIDO A DISTANCIA", "REMOTE POWER-ON")), Tag::None);
        push(Row::Info { title: t("Estado", "Status"), value: if pc.wake { t("PREPARADO", "READY") } else { t("SIN PREPARAR · EN ESE PC: AJUSTES › COMPARTIR", "NOT SET UP · ON THAT PC: SETTINGS › SHARE") } }, Tag::None);
        push(Row::Group(t("NOMBRE Y CUENTA", "NAME AND ACCOUNT")), Tag::None);
        let name_val = self.renaming.as_ref().filter(|(r, _)| r == id).map(|(_, v)| v.clone()).unwrap_or_else(|| pc.label.clone());
        push(Row::Text { title: t("Cambiar nombre", "Rename"), help: t("Escribe y pulsa Enter para guardarlo.", "Type and press Enter to save it."), value: name_val, hint: pc.label.clone() }, Tag::Name);
        push(Row::Group(t("AJUSTES DE ESE PC, A DISTANCIA", "THAT PC'S SETTINGS, REMOTELY")), Tag::None);
        if self.dev_cfg.as_ref().is_none_or(|(d, _)| d != id) {
            self.dev_cfg = Some((id.to_string(), serde_json::json!({})));
        }
        let dv = self.dev_cfg.as_ref().map(|d| d.1.clone()).unwrap_or_default();
        let will = |k: &str| if dv.get(k).is_some() { t("Cambiará al enviarlo.", "Will change when sent.") } else { String::new() };
        for (k, es, en) in [
            ("room_guests_launch", "Los demás pueden abrir y cambiar de juego", "Others can open and change games"),
            ("room_others_invite", "Los demás pueden invitar", "Others can invite"),
            ("own_pcs_direct", "Mis otros PCs entran sin pedir permiso", "My other PCs join without asking"),
            ("privacy_screen", "Pantalla de privacidad mientras juegan", "Privacy screen while playing"),
            ("mute_remote", "Silenciar sus altavoces mientras juegan", "Mute its speakers while playing"),
        ] {
            push(Row::Switch { title: t(es, en), help: will(k), on: dv[k].as_bool().unwrap_or(false) }, Tag::RemB(k));
        }
        push(Row::Chips { title: t("Jugadores a la vez como máximo", "Max players at once"), help: will("room_max"), opts: (1..=8).map(|n| n.to_string()).collect(), cur: (dv["room_max"].as_u64().unwrap_or(4).clamp(1, 8) - 1) as usize }, Tag::RemMax);
        const SPEC: [u64; 8] = [0, 1, 2, 4, 6, 8, 12, 16];
        push(Row::Chips { title: t("Espectadores como máximo", "Max spectators"), help: will("room_spectators"), opts: SPEC.iter().map(|n| n.to_string()).collect(), cur: SPEC.iter().position(|n| *n >= dv["room_spectators"].as_u64().unwrap_or(4)).unwrap_or(7) }, Tag::RemSpec);
        push(Row::Chips { title: t("Quién deja entrar en la sala", "Who lets people into the room"), help: will("room_approval"), opts: vec![t("EL ADMIN", "THE ADMIN"), t("EL DUEÑO", "THE OWNER"), t("ENTRAN SIN PEDIR", "THEY JOIN DIRECTLY")], cur: match dv["room_approval"].as_u64().unwrap_or(1) { 2 => 1, 0 => 2, _ => 0 } }, Tag::RemAppr);
        push(Row::Button { title: t("Enviar a ese PC", "Send to that PC"), help: t("Solo se cambian los que toques. Si está apagado, se aplican al encenderse.", "Only what you touch changes. If it's off, they apply when it starts."), label: t("ENVIAR", "SEND") }, Tag::RemSend);
        push(Row::Button { title: t("Quitar de mi cuenta…", "Remove from my account…"), help: String::new(), label: t("QUITAR", "REMOVE") }, Tag::Unlink);
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        let data = p5::pc::Data {
            label: pc.label.clone(),
            online: pc.online,
            state: if pc.online { t("encendido", "on") } else { t("apagado", "off") },
            game: pc.game.clone(),
            monitor: mon_name(mon),
            can_play: pc.online && pc.join.is_some() && !pc.away && matches!(self.conn, Conn::Idle),
            notices: self.notice_count(),
            server_msg: crate::account::message(),
            gpu: pc.gpu.clone(),
            cpu: pc.cpu.clone(),
            screens: pc.res.clone(),
            on_since: match (pc.online, pc.boot) {
                (false, _) => t("apagado", "off"),
                (true, Some(b)) => {
                    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0).saturating_sub(b);
                    t(&format!("desde hace {}", profile::duration_text(s)), &format!("for {}", profile::duration_text(s)))
                }
                (true, None) => "—".into(),
            },
            mon_fill: [mon == 0 || mon == crate::net::VIEW_ALL, mon == 1 || mon == crate::net::VIEW_ALL],
        };
        let scr = self.p5_pc.get_or_insert_with(|| Box::new(p5::pc::PcScreen::new(&ctx, id)));
        if scr.id != id {
            **scr = p5::pc::PcScreen::new(&ctx, id);
        }
        let (act, ev) = scr.ui(ui, &data, &mut rows, input);
        let mut nq = q.clone();
        if let Some((i, e)) = ev {
            match (tags[i], &rows[i], e) {
                (Tag::Preset, Row::Track { cur, .. }, _) => nq.preset = *cur as u8,
                (Tag::Mbps, Row::Chips { cur, .. }, _) => nq.mbps = mbps_opts[*cur],
                (Tag::Fps, Row::Chips { cur, .. }, _) => nq.fps = fps_opts[*cur],
                (Tag::Res, Row::Chips { cur, .. }, _) => nq.res = res_opts[*cur],
                (Tag::Codec, Row::Chips { cur, .. }, _) => nq.codec = codecs[*cur].to_string(),
                (Tag::Sens, Row::Chips { cur, .. }, _) if *cur != 1 => {
                    let k = ((sens + if *cur == 0 { -0.1 } else { 0.1 }) * 10.0).round() / 10.0;
                    set_pc_sensitivity(id, k.clamp(0.2, 5.0));
                }
                (Tag::Mon, Row::Chips { cur, .. }, _) => set_pc_monitor(id, mons[*cur]),
                (Tag::Name, Row::Text { value, .. }, Ev::Changed) => self.renaming = Some((id.to_string(), value.clone())),
                (Tag::Name, Row::Text { value, .. }, Ev::Pressed) => {
                    if !value.trim().is_empty() && value.trim() != pc.label {
                        crate::account::send(AccReq::Rename { device: id.to_string(), label: value.trim().to_string() });
                    }
                    self.renaming = None;
                }
                (Tag::RemB(k), Row::Switch { on, .. }, _) => {
                    if let Some((_, v)) = self.dev_cfg.as_mut() {
                        v[k] = serde_json::Value::Bool(*on);
                    }
                }
                (Tag::RemMax, Row::Chips { cur, .. }, _) => {
                    if let Some((_, v)) = self.dev_cfg.as_mut() {
                        v["room_max"] = serde_json::json!(*cur + 1);
                    }
                }
                (Tag::RemSpec, Row::Chips { cur, .. }, _) => {
                    if let Some((_, v)) = self.dev_cfg.as_mut() {
                        v["room_spectators"] = serde_json::json!([0, 1, 2, 4, 6, 8, 12, 16][*cur]);
                    }
                }
                (Tag::RemAppr, Row::Chips { cur, .. }, _) => {
                    if let Some((_, v)) = self.dev_cfg.as_mut() {
                        v["room_approval"] = serde_json::json!([1, 2, 0][*cur]);
                    }
                }
                (Tag::RemSend, _, Ev::Pressed) => {
                    if let Some((_, v)) = self.dev_cfg.take() {
                        if v.as_object().is_some_and(|o| !o.is_empty()) {
                            crate::account::send(AccReq::PushConfig { device: id.to_string(), json: v.to_string() });
                        }
                    }
                }
                (Tag::Unlink, _, Ev::Pressed) => scr.ask_unlink(),
                _ => {}
            }
        }
        if nq != q {
            self.prof.pc_quality.insert(id.to_string(), nq);
            let _ = profile::save_profile(&self.prof);
        }
        match act {
            Some(p5::pc::Action::Back) => self.screen = Screen::Hosts,
            Some(p5::pc::Action::Play) => self.connect_own_click(pc.id.clone()),
            Some(p5::pc::Action::Unlink) => {
                crate::account::send(AccReq::Unlink { device: id.to_string() });
                self.screen = Screen::Hosts;
            }
            None => {}
        }
    }

    /// P-20 · Conectar del rediseño.
    pub(super) fn conectar_screen(&mut self, ui: &mut egui::Ui) {
        use p5::conectar::{Action, Pc, State};
        let ctx = ui.ctx().clone();
        if let Some(Err(e)) = self.wake_res.lock().unwrap().take() {
            self.msg = tx!("Encendido desde fuera: {e}", "Remote wake-up: {e}");
        }
        let mut pcs = crate::account::my_pcs();
        if pcs.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            let mk = |id: &str, label: &str, online: bool, game: &str, local: bool, away: bool, closed: bool| crate::account::MyPc { id: id.into(), label: label.into(), online, join: None, game: game.into(), players: if game.is_empty() { 0 } else { 1 }, macs: vec![], local, away, wake: !online, closed, ..Default::default() };
            pcs = vec![mk("a1", "PC-Salón", true, "Iron Tide", false, false, false), mk("b2", "PC-Estudio", false, "", false, false, false), mk("c3", "PC-Ana", true, "", true, false, false), mk("d4", "Portátil", true, "", false, false, true), mk("e5", "PC-Marcos", true, "", false, true, false)];
            // (muestra: datos del equipo y ping de mentira)
            let hw = [("RTX 4070", "Ryzen 7 7800X3D", "2560×1440 · 144 Hz", "192.168.1.20", 15), ("RTX 5070 Ti", "Core i7-14700", "1920×1080 · 240 Hz", "", 20), ("RX 7800 XT", "Ryzen 5 7600", "1920×1080 · 165 Hz", "", 30), ("RTX 4060 Laptop", "Core i7-13620H", "1920×1200 · 120 Hz", "192.168.1.31", 15), ("RTX 3080", "Ryzen 9 5900X", "2560×1440 · 165 Hz", "", 40)];
            let now = crate::store::now_secs();
            for (pc, (g, c, r, lan, srv)) in pcs.iter_mut().zip(hw) {
                pc.gpu = g.into();
                pc.cpu = c.into();
                pc.res = r.into();
                pc.lan = lan.into();
                pc.srv = Some(srv);
                pc.boot = pc.online.then_some(now - 15_120);
            }
        }
        // PCs de amigos que se pueden encender a distancia (encender un PC de un amigo: solo aquí)
        let mut owners: std::collections::HashMap<String, String> = Default::default();
        for f in crate::account::info().map(|i| i.friends).unwrap_or_default() {
            for d in f.devices.iter().filter(|d| d.wake) {
                owners.insert(d.id.clone(), f.name.clone());
                let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
                let game = v["game"].as_str().unwrap_or("").to_string();
                pcs.push(crate::account::MyPc { id: d.id.clone(), label: d.label.clone(), online: d.online, join: None, game, players: v["players"].as_u64().unwrap_or(0), wake: true, ..Default::default() });
            }
        }
        // ping: por la red local, eco UDP; por internet, lo que tardamos los dos en llegar al servidor
        let my_lan = crate::latencia::local_ip().unwrap_or_default();
        let my_srv = crate::latencia::server_rtt();
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        let net_of = |pc: &crate::account::MyPc| -> (Option<u32>, String) {
            if !pc.online || pc.closed && pc.lan.is_empty() {
                return (None, String::new());
            }
            if !pc.lan.is_empty() && (crate::latencia::same_lan(&my_lan, &pc.lan) || muestra) {
                let ms = if muestra { Some(pc.srv.unwrap_or(10) / 5) } else { crate::latencia::lan_ping(&pc.id, &pc.lan) };
                return (ms, "LAN".into());
            }
            let ms = if muestra { pc.srv.map(|s| s + 15) } else { my_srv.zip(pc.srv).map(|(a, b)| a + b) };
            (ms, "INTERNET".into())
        };
        let busy = matches!(self.conn, Conn::Connecting(_));
        let list: Vec<Pc> = pcs
            .iter()
            .map(|pc| Pc {
                id: pc.id.clone(),
                label: pc.label.clone(),
                state: if !pc.online {
                    State::Off
                } else if pc.closed {
                    State::Closed
                } else if pc.away {
                    State::Away
                } else if pc.local {
                    State::InUse
                } else if !pc.game.is_empty() {
                    State::Playing
                } else {
                    State::Free
                },
                game: pc.game.clone(),
                players: pc.players as u32,
                can_join: pc.join.is_some() || std::env::var_os("PUENTE_P5_MUESTRA").is_some(),
                can_wake: pc.wake || !pc.macs.is_empty(),
                waking: self.waking.as_ref().filter(|(id, _)| *id == pc.id).map(|(_, t)| t.elapsed().as_secs()),
                owner: owners.get(&pc.id).cloned().unwrap_or_default(),
                ping: net_of(pc).0,
                net: net_of(pc).1,
                gpu: pc.gpu.clone(),
                cpu: pc.cpu.clone(),
                res: pc.res.clone(),
                up: pc.boot.filter(|_| pc.online).map(crate::latencia::since),
                quality: {
                    let q = profile::pc_quality(&self.prof, &pc.id);
                    match (q.preset, q.res) {
                        (0, _) => 0,
                        (4, Some((_, 720))) => 1,
                        (4, Some((_, 1080))) => 2,
                        (4, Some((_, 1440))) => 3,
                        _ => usize::MAX,
                    }
                },
            })
            .collect();
        let input = self.p5_prev == Screen::Hosts && self.p5_sweep.is_none();
        let notices = self.notice_count();
        let msg = self.msg.clone();
        let server_msg = crate::account::message();
        let mut code = std::mem::take(&mut self.f_code);
        let mut code_pw = std::mem::take(&mut self.f_code_pw);
        let con = self.p5_con.get_or_insert_with(|| Box::new(p5::conectar::Conectar::new(&ctx)));
        let modo_open = self.p5_modo.is_some();
        let act = con.ui(ui, p5::conectar::Data { pcs: list, notices, msg, busy, code: &mut code, code_pw: &mut code_pw, server_msg, my_code: self.my_code.clone().or_else(|| std::env::var_os("PUENTE_P5_MUESTRA").map(|_| "BG-7Q4-K2M".into())), toggles: [backend::virtual_display(), !backend::stream_muted(), crate::pads::SEND.load(std::sync::atomic::Ordering::Relaxed)] }, input && !modo_open);
        let act = if modo_open { None } else { act };
        self.f_code = code;
        self.f_code_pw = code_pw;
        let mut go = self.wake_poll(&ctx, &pcs, busy);
        match act {
            None => {}
            Some(Action::Back) => self.screen = Screen::Menu,
            Some(Action::Connect(id)) => {
                let pc = pcs.iter().find(|p| p.id == id).cloned();
                // (ese PC ya tiene una sala o una partida: se entra en ella, sin preguntar solo/sesión)
                let busy_pc = pc.as_ref().is_some_and(|p| p.local || p.players > 0);
                match self.prof.pc_mode.get(&id).copied() {
                    _ if busy_pc => {
                        self.p5_solo = None;
                        go = pc;
                    }
                    Some(m) if pc.as_ref().is_some_and(|p| p.join.is_some()) => {
                        self.p5_solo = (m == 1).then_some(false);
                        go = pc;
                    }
                    _ if pc.as_ref().is_some_and(|p| p.join.is_some()) => self.p5_modo = Some(p5::modo::Modo::new(&id)),
                    _ => go = pc,
                }
            }
            Some(Action::Wake(id)) => {
                if let Some(pc) = pcs.iter().find(|p| p.id == id).cloned() {
                    self.wake_pc(&pc);
                }
            }
            Some(Action::StopWaking) => self.waking = None,
            Some(Action::Settings(id)) => self.screen = Screen::PcCfg(id),
            Some(Action::Add) => self.screen = Screen::AddPc,
            Some(Action::JoinCode) => {
                self.p5_solo = None;
                self.join_by_code();
            }
            Some(Action::Toggle(k)) => match k {
                0 => backend::set_virtual_display(!backend::virtual_display()),
                1 => backend::set_stream_muted(!backend::stream_muted()),
                _ => {
                    let s = &crate::pads::SEND;
                    s.store(!s.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
                }
            },
            Some(Action::Quality(id, k)) => {
                let mut q = profile::pc_quality(&self.prof, &id);
                if k == 0 {
                    q.preset = 0;
                } else {
                    let (res, mbps) = [((1280, 720), 10), ((1920, 1080), 20), ((2560, 1440), 35)][(k - 1).min(2)];
                    q.preset = 4;
                    q.res = Some(res);
                    q.mbps = mbps;
                }
                self.prof.pc_quality.insert(id, q);
                let _ = profile::save_profile(&self.prof);
            }
        }
        // ZX · jugar solo o crear una sesión
        if std::env::var_os("PUENTE_P5_MODO").is_some() && self.p5_modo.is_none() && !MUESTRA_MODO.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.p5_modo = pcs.first().map(|p| p5::modo::Modo::new(&p.id));
        }
        let modo_pc = self.p5_modo.as_ref().map(|m| m.pc_id.clone());
        if let Some(id) = modo_pc {
            match pcs.iter().find(|p| p.id == id).cloned() {
                None => self.p5_modo = None,
                Some(pc) => {
                    let st = pc_state_line(&pc);
                    let screen = ctx.content_rect();
                    let choice = self.p5_modo.as_mut().and_then(|m| m.ui(&ctx, screen, &p5::modo::Data { pc: pc.label.clone(), state: st }));
                    if let Some(c) = choice {
                        let m = self.p5_modo.take().unwrap();
                        let mode = match c {
                            p5::modo::Choice::Solo => 1,
                            p5::modo::Choice::Session => 2,
                            p5::modo::Choice::Cancel => 0,
                        };
                        if mode != 0 {
                            if m.remember {
                                self.prof.pc_mode.insert(id.clone(), mode);
                                let _ = profile::save_profile(&self.prof);
                            }
                            self.p5_solo = (mode == 1).then_some(false);
                            go = Some(pc);
                        }
                    }
                }
            }
        }
        if let Some(pc) = go {
            if pc.join.is_some() {
                self.connect_own_click(pc.id.clone());
            }
        }
    }

    /// P-11 · Ajustes de un juego del rediseño.
    pub(super) fn juego_screen(&mut self, ui: &mut egui::Ui, id: &str) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        use crate::calidad::Kind;
        use p5::form::{Ev, Row};
        let ctx = ui.ctx().clone();
        let found = self.local_all.iter().find(|(g, _)| g.id == id).cloned().or_else(|| {
            // (muestra para capturas de prueba)
            std::env::var_os("PUENTE_P5_MUESTRA").map(|_| (Game { id: id.into(), name: "Iron Tide".into(), source: "Steam".into(), fav: true, played: 42 * 3600, last: 0, emus: vec![] }, profile::GameCfg { favorite: true, ..Default::default() }))
        });
        let Some((g, c)) = found else {
            self.screen = Screen::Home;
            return;
        };
        let shown = c.name.clone().unwrap_or_else(|| g.name.clone());
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let qcur = self.prof.game_quality.get(&shown).copied().unwrap_or_default();
        let auto = match crate::calidad::classify(&shown) {
            Kind::Competitive => t("competitivo", "competitive"),
            Kind::Calm => t("tranquilo", "calm"),
            _ => t("normal", "normal"),
        };
        let kinds = [Kind::Auto, Kind::Competitive, Kind::Normal, Kind::Calm];
        let mut rows = vec![
            Row::Group(t("FICHA", "DETAILS")),
            Row::Text { title: t("Nombre", "Name"), help: t("Así sale en tu biblioteca y en tus partidas.", "How it shows in your library and your sessions."), value: shown.clone(), hint: g.name.clone() },
            Row::Button { title: t("Cambiar carátula…", "Change cover…"), help: String::new(), label: t("ELEGIR", "PICK") },
            Row::Button { title: t("Quitar carátula", "Remove cover"), help: if c.cover { String::new() } else { t("Ahora usa la carátula automática.", "It uses the automatic cover now.") }, label: t("QUITAR", "REMOVE") },
            Row::Switch { title: t("Favorito", "Favorite"), help: String::new(), on: c.favorite },
            Row::Switch { title: t("Oculto", "Hidden"), help: t("No sale en la biblioteca (sí en la pestaña «Ocultos»).", "Not shown in the library (only in the «Hidden» tab)."), on: c.hidden },
            Row::Group(t("CONTROLES", "CONTROLS")),
            Row::Button { title: t("Controles para otros jugadores (J2)…", "Controls for other players (P2)…"), help: t("Cómo juegan con teclado los que se unen a tu sala.", "How people who join your room play with a keyboard."), label: t("ABRIR", "OPEN") },
            Row::Group(t("CALIDAD AL JUGARLO EN OTRO PC", "QUALITY WHEN PLAYED ON ANOTHER PC")),
            Row::Chips {
                title: t("Perfil de calidad", "Quality profile"),
                help: String::new(),
                opts: vec![format!("{} ({auto})", t("AUTO", "AUTO")), t("COMPETITIVO", "COMPETITIVE"), t("NORMAL", "NORMAL"), t("TRANQUILO", "CALM")],
                cur: kinds.iter().position(|k| *k == qcur).unwrap_or(0),
            },
            // (t_juego #med: lo que prima cada perfil)
            Row::Meters({
                let v: [u8; 3] = match qcur {
                    Kind::Competitive => [95, 55, 95],
                    Kind::Calm => [45, 95, 45],
                    _ => [70, if qcur == Kind::Normal { 70 } else { 60 }, 70],
                };
                vec![("FPS".into(), v[0]), (t("NITIDEZ", "SHARPNESS"), v[1]), (t("RESPUESTA", "RESPONSE"), v[2])]
            }),
            Row::Group(t("AVANZADO", "ADVANCED")),
            Row::Text { title: t("Argumentos de inicio", "Launch arguments"), help: t("Solo si sabes lo que haces: sustituyen a los del launcher.", "Only if you know what you're doing: they replace the launcher's."), value: c.args.clone(), hint: t("ninguno", "none") },
            Row::Switch { title: t("Abrir como administrador", "Run as administrator"), help: t("Windows pedirá permiso cada vez.", "Windows will ask for permission every time."), on: c.admin },
            Row::Switch { title: t("Abrir en una pantalla virtual", "Open on a virtual display"), help: t("Con la resolución del PC desde el que juegas.", "With the resolution of the PC you play from."), on: c.virtual_display },
        ];
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        let tex = self.local_tex(&ctx, &g.id);
        let notices = self.notice_count();
        let jg = self.p5_juego.get_or_insert_with(|| Box::new(p5::juego::Juego::new(&ctx, id)));
        if jg.id != id {
            **jg = p5::juego::Juego::new(&ctx, id);
        }
        // ZZ2 ?p=1 · en qué PCs está el juego (este y los que vi al conectarme)
        let mine = crate::account::my_pcs();
        let mut pcs: Vec<(String, String, bool, Option<String>)> = vec![(crate::account::my_label(), format!("{} · {} H", t("ESTE PC", "THIS PC"), g.played / 3600), false, None)];
        for (pc, list) in profile::pc_games() {
            if let Some((_, secs)) = list.iter().find(|(n, _)| n.eq_ignore_ascii_case(&g.name) || n.eq_ignore_ascii_case(&shown)) {
                if let Some(m) = mine.iter().find(|m| m.id == pc) {
                    let off = m.join.is_none();
                    let sub = if off { t("APAGADO · SE GUARDA", "OFF · SAVED") } else { format!("{} · {} H", t("OTRO PC", "OTHER PC"), secs / 3600) };
                    pcs.push((m.label.clone(), sub, off, Some(pc.clone())));
                }
            }
        }
        if std::env::var_os("PUENTE_P5_MUESTRA").is_some() && pcs.len() == 1 {
            pcs[0].0 = "PC-Salón".into();
            pcs.push(("PC-Estudio".into(), "OTRO PC · 3 H".into(), false, None));
            pcs.push(("Portátil".into(), "APAGADO · SE GUARDA".into(), true, None));
        }
        let sel = jg.pc_sel.min(pcs.len() - 1);
        let path = jg.path.get_or_insert_with(|| if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "C:\\Juegos\\Iron Tide\\IronTide.exe".into() } else { backend::game_path(&g.id) }).clone();
        // (otro PC: lo de la ficha y lo avanzado se cambia allí; aquí, controles y calidad)
        let map: Vec<usize> = if sel > 0 { vec![usize::MAX, 6, 7, 8, 9, 10] } else { (0..rows.len()).collect() };
        if sel > 0 {
            let full = std::mem::take(&mut rows);
            rows.push(Row::Note { title: t(&format!("Ajustes del juego en {}", pcs[sel].0), &format!("Game settings on {}", pcs[sel].0)), help: t("El nombre, la carátula y lo avanzado se cambian en ese PC. Desde aquí: controles y calidad. «Jugar» se conecta a ese PC y abre el juego.", "Name, cover and advanced settings are changed on that PC. From here: controls and quality. «Play» connects to that PC and opens the game.") });
            rows.extend(full.into_iter().skip(6).take(5));
        }
        // (zz23: juego de emulador que encuentran varios → «Emulador» detrás de «Oculto», solo en este PC;
        // en `map` va como EMU_ROW para no mover los índices de las demás filas)
        const EMU_ROW: usize = usize::MAX - 1;
        let mut map = map;
        let emu_cur = g.emus.iter().position(|e| *e == g.source).unwrap_or(0);
        if sel == 0 && g.emus.len() > 1 {
            let n = g.emus.len();
            rows.insert(6, Row::Chips {
                title: t("Emulador", "Emulator"),
                help: t(&format!("Con cuál se abre este juego. Lo encuentran {n} emuladores; se recuerda para este juego."), &format!("Which one opens this game. {n} emulators find it; it's remembered for this game.")),
                opts: g.emus.iter().map(|e| e.to_uppercase()).collect(),
                cur: emu_cur,
            });
            map.insert(6, EMU_ROW);
        }
        let data = p5::juego::Data { name: shown.clone(), source: g.source.clone(), fav: c.favorite, played: g.played, tex: tex.as_ref(), notices, pcs: pcs.iter().map(|(a, b, c, _)| (a.clone(), b.clone(), *c)).collect(), pc_sel: sel, path: if sel == 0 { path } else { String::new() }, opens_with: (sel == 0 && g.emus.len() > 1).then(|| g.source.clone()) };
        let (act, ev) = jg.ui(ui, &data, &mut rows, input);
        let mut nc = c.clone();
        let mut cover_changed = false;
        if let Some((si, e)) = ev.filter(|(si, _)| map.get(*si).is_some_and(|o| *o != usize::MAX)) {
            let i = map[si];
            match (&rows[si], e) {
                (Row::Text { value, .. }, _) if i == 1 => nc.name = if value.trim().is_empty() || *value == g.name { None } else { Some(value.clone()) },
                (_, Ev::Pressed) if i == 2 => {
                    if let Some(d) = pick_image() {
                        if profile::set_own_cover(&g.id, &d).is_ok() {
                            cover_changed = true;
                        }
                    }
                }
                (_, Ev::Pressed) if i == 3 => {
                    if c.cover {
                        let _ = profile::clear_own_cover(&g.id);
                        cover_changed = true;
                    }
                }
                (Row::Chips { cur, .. }, _) if i == EMU_ROW => {
                    if let Some(e) = g.emus.get(*cur) {
                        nc.emulator = Some(e.clone());
                    }
                }
                (Row::Switch { on, .. }, _) if i == 4 => nc.favorite = *on,
                (Row::Switch { on, .. }, _) if i == 5 => nc.hidden = *on,
                (_, Ev::Pressed) if i == 7 => self.open_controls(&shown),
                (Row::Chips { cur, .. }, _) if i == 9 => {
                    let k = kinds[*cur];
                    if k == Kind::Auto {
                        self.prof.game_quality.remove(&shown);
                    } else {
                        self.prof.game_quality.insert(shown.clone(), k);
                    }
                    let _ = profile::save_profile(&self.prof);
                }
                (Row::Text { value, .. }, _) if i == 12 => nc.args = value.clone(),
                (Row::Switch { on, .. }, _) if i == 13 => nc.admin = *on,
                (Row::Switch { on, .. }, _) if i == 14 => nc.virtual_display = *on,
                _ => {}
            }
        }
        if nc != c {
            let _ = profile::set_game_cfg(&g.id, nc.clone());
            if let Some(row) = self.local_all.iter_mut().find(|(x, _)| x.id == g.id) {
                row.1 = nc.clone();
            }
            if nc.emulator != c.emulator {
                if let Some(j) = self.p5_juego.as_mut() {
                    j.path = None; // (la ruta del subtítulo es la del emulador elegido)
                }
            }
            if nc.hidden != c.hidden || nc.favorite != c.favorite || nc.name != c.name || nc.emulator != c.emulator {
                self.reload_local();
            }
        }
        if cover_changed {
            self.invalidate_local_cover(&g.id);
            self.reload_local();
        }
        match act {
            Some(p5::juego::Action::Back) => self.screen = Screen::Home,
            Some(p5::juego::Action::Play) if sel > 0 => {
                match pcs[sel].3.clone() {
                    Some(_) if pcs[sel].2 => self.msg = t("Ese PC está apagado", "That PC is off"),
                    Some(id) => {
                        self.p5_solo = None;
                        self.connect_own_click(id);
                        self.p5_launch_after = Some(g.name.clone());
                    }
                    None => {}
                }
            }
            Some(p5::juego::Action::Play) => backend::launch_local(&g.id),
            Some(p5::juego::Action::Pc(i)) => {
                if let Some(jg) = self.p5_juego.as_mut() {
                    jg.pc_sel = i;
                    jg.form.sel = 0;
                }
            }
            None => {}
        }
    }

    /// Calcula la lista de la Biblioteca (sin carátulas) para una pestaña.
    fn bib_build(&self, raw_tab: u8, key: u64) -> BibCache {
        let tab = raw_tab;
        let filter = self.search.to_lowercase();
        let cfg = profile::games_cfg();
        // juegos de mis otros PCs (los vistos la última vez que me conecté a cada uno)
        let mine = crate::account::my_pcs();
        let mut others: Vec<(String, String, bool, Vec<(String, u64)>)> = profile::pc_games()
            .into_iter()
            .filter_map(|(id, list)| mine.iter().find(|m| m.id == id).map(|m| (m.label.clone(), id, m.join.is_some(), list)))
            .collect();
        others.sort_by(|a, b| a.0.cmp(&b.0));
        let muestra = std::env::var_os("PUENTE_P5_MUESTRA").is_some();
        if others.is_empty() && muestra {
            others.push(("PC-Estudio".into(), "m-estudio".into(), true, ["Neon Drift", "Grid Zero", "Paper Moon", "North Wire", "Static Bloom"].iter().map(|n| (n.to_string(), 3 * 3600)).collect()));
        }
        let on_of = |name: &str| -> Vec<(String, String, bool)> {
            others.iter().filter(|o| o.3.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))).map(|o| (o.0.clone(), o.1.clone(), o.2)).collect()
        };
        let pc_tabs: Vec<String> = if others.is_empty() { Vec::new() } else { std::iter::once(if muestra { "PC-Salón".to_string() } else { crate::account::my_label() }).chain(others.iter().map(|o| o.0.clone())).collect() };
        const NI: u8 = p5::biblioteca::TAB_NOT_INSTALLED;
        let acc_all = if muestra { Vec::new() } else { self.account_games() };
        let tab = if tab >= 3 && tab != NI && tab as usize - 3 >= pc_tabs.len() { 0 } else if tab == NI && acc_all.is_empty() { 0 } else { tab };
        let mut games: Vec<Game> = if tab == 2 {
            self.local_all.iter().filter(|(_, c)| c.hidden).map(|(g, c)| Game { name: c.name.clone().unwrap_or_else(|| g.name.clone()), ..g.clone() }).collect()
        } else if tab >= 4 || tab == NI {
            Vec::new()
        } else {
            self.local.iter().filter(|g| tab != 1 || g.fav).cloned().collect()
        };
        if muestra && self.local.is_empty() && tab != 2 && tab < 4 {
            games = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon"].iter().enumerate().map(|(i, n)| Game { id: format!("m{i}"), name: n.to_string(), source: if i % 2 == 0 { "Steam".into() } else { "Epic".into() }, fav: i == 1, played: 3600 * (42 - i as u64 * 3), ..Default::default() }).filter(|g| tab != 1 || g.fav).collect();
        }
        games.retain(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter));
        crate::library::sort_games(&mut games, self.sort_by);
        let mut items: Vec<p5::biblioteca::Item> = games
            .iter()
            .map(|g| p5::biblioteca::Item {
                id: g.id.clone(),
                name: g.name.clone(),
                source: g.source.clone(),
                fav: g.fav,
                hidden: cfg.get(&g.id).is_some_and(|c| c.hidden),
                played: g.played,
                last: if g.last > 0 { profile::ago(g.last) } else { String::new() },
                tex: None,
                here: true,
                on: on_of(&g.name),
                install: None,
            })
            .collect();
        // todos: también los que solo están en otros PCs; pestaña de un PC: sus juegos
        if tab == 0 || (tab >= 4 && tab != NI) {
            let only: Vec<usize> = if tab == 0 { (0..others.len()).collect() } else { vec![tab as usize - 4] };
            for oi in only {
                let Some(o) = others.get(oi) else { continue };
                for (n, secs) in &o.3 {
                    if items.iter().any(|i| i.name.eq_ignore_ascii_case(n)) || !(filter.is_empty() || n.to_lowercase().contains(&filter)) {
                        continue;
                    }
                    items.push(p5::biblioteca::Item { id: format!("pc:{}:{n}", o.1), name: n.clone(), source: o.0.clone(), fav: false, hidden: false, played: *secs, last: String::new(), tex: None, here: false, on: on_of(n), install: None });
                }
            }
        }
        // pestaña NO INSTALADOS: los de tus cuentas (Steam/Epic) sin instalar (en TODOS no salen)
        let uninstalled = acc_all.len();
        let mut acc_req: HashMap<String, String> = HashMap::new();
        if tab == NI {
            let mut acc = acc_all;
            acc.retain(|g| !items.iter().any(|i| i.name.eq_ignore_ascii_case(&g.name)) && (filter.is_empty() || g.name.to_lowercase().contains(&filter)));
            crate::library::sort_games(&mut acc, self.sort_by);
            for g in acc {
                if let Some(r) = account_cover_req(&g) {
                    acc_req.insert(g.id.clone(), r);
                }
                let raw = g.id.trim_start_matches("cuenta:").to_string();
                let install = if let Some(app) = raw.strip_prefix("steam:") { format!("steam://install/{app}") } else { format!("com.epicgames.launcher://apps/{}?action=install", raw.trim_start_matches("epic:")) };
                items.push(p5::biblioteca::Item { id: g.id.clone(), name: g.name.clone(), source: g.source.clone(), fav: false, hidden: false, played: g.played, last: String::new(), tex: None, here: false, on: Vec::new(), install: Some(install) });
            }
        }
        // carátulas: las de este PC por su ID; las de otros PCs y las de la cuenta, por nombre
        let tex = items
            .iter()
            .map(|i| {
                if i.here {
                    BibTex::Local(i.id.clone())
                } else if i.install.is_some() {
                    BibTex::Name(acc_req.get(&i.id).cloned().unwrap_or_else(|| i.name.clone()))
                } else {
                    BibTex::Name(i.name.clone())
                }
            })
            .collect();
        BibCache { at: std::time::Instant::now(), key, tab, items, tex, pc_tabs, uninstalled, notices: self.notice_count() }
    }

    /// P-10 · Biblioteca del rediseño.
    pub(super) fn biblioteca_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let raw_tab = self.p5_bib.as_ref().map(|b| b.tab).unwrap_or(self.game_filter);
        self.game_filter = raw_tab;
        // (la lista lee archivos, mis PCs y los juegos de las cuentas: se calcula de nuevo si cambia
        // lo que la define —pestaña, búsqueda, orden, juegos de este PC— o cada 2 s; las carátulas, siempre)
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (raw_tab, &self.search, self.sort_by).hash(&mut h);
            for g in &self.local {
                (&g.id, &g.name, &g.source, g.fav, g.played, g.last).hash(&mut h);
            }
            for (g, c) in &self.local_all {
                (&g.id, &g.name, &g.source, g.fav, g.played, g.last, c.hidden, &c.name).hash(&mut h);
            }
            h.finish()
        };
        let mut cache = match self.p5_bib_cache.take() {
            Some(c) if c.key == key && c.at.elapsed() < Duration::from_secs(2) => c,
            _ => Box::new(self.bib_build(raw_tab, key)),
        };
        for (it, src) in cache.items.iter_mut().zip(&cache.tex) {
            it.tex = match src {
                BibTex::Local(id) => self.local_tex(&ctx, id),
                BibTex::Name(n) => self.name_cover_tex(&ctx, n),
            };
        }
        let tab = cache.tab;
        let msg = self.msg.clone();
        let total = self.local.len();
        let notices = cache.notices;
        let input = self.p5_prev == Screen::Home && self.p5_sweep.is_none();
        let mut search = std::mem::take(&mut self.search);
        let sort = self.sort_by;
        let bib = self.p5_bib.get_or_insert_with(|| {
            let mut b = Box::new(p5::biblioteca::Biblioteca::new(&ctx));
            b.tab = tab;
            b
        });
        let act = bib.ui(ui, p5::biblioteca::Data { items: &cache.items, pc_tabs: &cache.pc_tabs, total, notices, msg, search: &mut search, sort, uninstalled: cache.uninstalled }, input);
        self.p5_bib_cache = Some(cache);
        self.search = search;
        use p5::biblioteca::Action;
        match act {
            None => {}
            Some(Action::Back) => {
                self.screen = Screen::Menu;
            }
            Some(Action::Play(id)) => backend::launch_local(&id),
            Some(Action::PlayOn(pc, name)) => {
                if crate::account::my_pcs().iter().any(|m| m.id == pc && m.join.is_some()) {
                    self.p5_solo = None;
                    self.connect_own_click(pc);
                    self.p5_launch_after = Some(name);
                } else {
                    self.msg = if p5::en() { "That PC is off: turn it on from Connect".into() } else { "Ese PC está apagado: enciéndelo desde Conectar".into() };
                }
            }
            Some(Action::Install(url)) => {
                crate::xp::open_url(&url);
                self.msg = if p5::en() { "Opening the store to install it…".into() } else { "Abriendo la tienda para instalarlo…".into() };
            }
            Some(Action::Settings(id)) => self.screen = Screen::GameCfg(id),
            Some(Action::Controls(name)) => self.open_controls(&name),
            Some(Action::Add) => self.add_game_dialog(),
            Some(Action::Sort(s)) => self.sort_by = s,
            Some(Action::Fav(id)) => {
                let mut c = profile::games_cfg().remove(&id).unwrap_or_default();
                c.favorite = !c.favorite;
                let _ = profile::set_game_cfg(&id, c);
                self.reload_local();
            }
            Some(Action::Hide(id)) => {
                let mut c = profile::games_cfg().remove(&id).unwrap_or_default();
                c.hidden = !c.hidden;
                let _ = profile::set_game_cfg(&id, c);
                self.reload_local();
            }
        }
    }

    pub(super) fn inicio_screen(&mut self, ui: &mut egui::Ui) {
        let pcs = crate::account::my_pcs();
        let on = pcs.iter().filter(|p| p.online).count();
        let info = crate::account::info();
        let online: Vec<&puente_proto::FriendInfo> = info.as_ref().map(|i| i.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).collect()).unwrap_or_default();
        let playing: Vec<(String, String)> = online
            .iter()
            .flat_map(|f| {
                f.devices.iter().filter(|d| d.online).filter_map(move |d| {
                    let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
                    let g = v["game"].as_str().unwrap_or("").to_string();
                    (!g.is_empty()).then(|| (f.name.clone(), g))
                })
            })
            .collect();
        let invites = crate::account::invites().len();
        let labels: [String; 6] = [
            tx!("BIBLIOTECA", "LIBRARY"),
            tx!("CONECTAR", "CONNECT"),
            tx!("COMPARTIR", "SHARE"),
            tx!("AMIGOS", "FRIENDS"),
            tx!("PERFIL", "PROFILE"),
            tx!("AJUSTES", "SETTINGS"),
        ];
        let share = match (&self.host, self.prof.sharing) {
            (_, false) => tx!("Ahora no se comparte. Deja que tus amigos jueguen en este PC, con los permisos que tú decidas.", "Not shared right now. Let your friends play on this PC, with the permissions you choose."),
            (Some(h), true) => match h.playing() {
                Some((k, _)) if k == crate::room::LOCAL_KEY => tx!("Estás jugando aquí con amigos: jugadores, papeles y chat.", "You're playing here with friends: players, roles and chat."),
                Some((_, n)) => tx!("«{n}» está jugando en este PC.", "«{n}» is playing on this PC."),
                None => tx!("Compartiendo, nadie conectado. Tus amigos pueden jugar en este PC con los permisos que tú decidas.", "Sharing, nobody connected. Your friends can play on this PC with the permissions you choose."),
            },
            _ => tx!("Deja que tus amigos o tus otros PCs jueguen en este.", "Let your friends or your other PCs play on this one."),
        };
        let level = crate::xp::get("").map(|x| (x["level"].as_u64().unwrap_or(1), x["rank_name"].as_str().unwrap_or("").to_string()));
        let ops: [(String, String, String); 6] = [
            (labels[0].clone(), tx!("La Biblioteca", "The Library"), tx!("{} juegos en este PC. Elige uno y juega aquí.", "{} games on this PC. Pick one and play here.", self.local.len())),
            (
                labels[1].clone(),
                tx!("Conectar", "Connect"),
                if pcs.is_empty() { tx!("Juega en otro de tus PCs desde aquí.", "Play on another of your PCs from here.") } else { tx!("Juega en otro PC. {on} de {} equipos encendidos.", "Play on another PC. {on} of {} computers on.", pcs.len()) },
            ),
            (labels[2].clone(), tx!("Compartir", "Share"), share),
            (
                labels[3].clone(),
                tx!("Los Amigos", "Friends"),
                {
                    let mut t = tx!("{} en línea, {} jugando ahora. Mira sus fichas e invítalos.", "{} online, {} playing now. See their cards and invite them.", online.len(), playing.len());
                    if invites > 0 {
                        t += &tx!(" Tienes {invites} invitación(es).", " You have {invites} invite(s).");
                    }
                    t
                },
            ),
            (
                labels[4].clone(),
                tx!("Tu Perfil", "Your Profile"),
                match &level {
                    Some((n, r)) => tx!("Nivel {n} · {r}. Tu tarjeta, tus medallas y tus partidas.", "Level {n} · {r}. Your card, badges and sessions."),
                    None => tx!("Tu tarjeta, tus medallas y tus partidas.", "Your card, badges and sessions."),
                },
            ),
            (labels[5].clone(), tx!("Ajustes", "Settings"), tx!("Calidad, mandos, idioma y tema. También la ayuda.", "Quality, controllers, language and theme. Help too.")),
        ];
        // abajo a la izquierda: sala propia o amigos conectados
        let room = self.host.as_ref().and_then(|h| h.local_id()).is_some();
        let friends = if room {
            let g = self.host.as_ref().and_then(|h| h.playing()).map(|(_, n)| n).unwrap_or_default();
            (vec![], tx!("Jugando aquí con amigos", "Playing here with friends"), tx!("{} · EN ESTE PC", "{} · ON THIS PC", g.to_uppercase()), true)
        } else {
            let letters = online.iter().take(3).map(|f| f.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default()).collect();
            let sub = match playing.first() {
                Some((who, g)) => tx!("{} JUEGA A {}", "{} IS PLAYING {}", who.to_uppercase(), g.to_uppercase()),
                None if online.is_empty() => tx!("NADIE EN LÍNEA", "NOBODY ONLINE"),
                None => tx!("NADIE JUGANDO AHORA", "NOBODY PLAYING NOW"),
            };
            (letters, tx!("{} conectados", "{} online", online.len()), sub, false)
        };
        let back = matches!(self.conn, Conn::Playing).then(|| {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
            let to = self.connected_to.clone().unwrap_or_default();
            let game = if matches!(st.state.as_str(), "abriendo" | "jugando") { format!(" · {}", st.name.to_uppercase()) } else { String::new() };
            (tx!("VOLVER A {}", "BACK TO {}", to.to_uppercase()), tx!("SIGUES CONECTADO{game}", "STILL CONNECTED{game}"))
        });
        let back = back.or_else(|| (self.p5_ov_local == Some(true) && self.host.as_ref().is_some_and(|h| h.local_id().is_some())).then(|| (tx!("VOLVER A LA PARTIDA", "BACK TO THE SESSION"), tx!("SIGUES JUGANDO EN ESTE PC", "STILL PLAYING ON THIS PC"))));
        // (muestra para capturas de prueba: amigos y «Volver a…» con datos de ejemplo)
        let (friends, back) = if std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            (
                (vec!["A".into(), "M".into(), "K".into()], "3 conectados".into(), "ANA JUEGA A IRON TIDE".into(), false),
                Some(("VOLVER A PC-SALÓN".into(), "SIGUES CONECTADO · IRON TIDE · 1:24:07".into())),
            )
        } else {
            (friends, back)
        };
        // (las fotos de los amigos conectados de la placa; las de muestra no tienen)
        let friend_avatars: Vec<Option<egui::TextureHandle>> = if std::env::var_os("PUENTE_P5_MUESTRA").is_some() || friends.3 {
            Vec::new()
        } else {
            let ctx = ui.ctx().clone();
            let names: Vec<String> = online.iter().take(3).map(|f| f.name.clone()).collect();
            names.iter().map(|n| self.user_avatar_tex(&ctx, n)).collect()
        };
        let data = p5::inicio::Data {
            friend_avatars,
            ops,
            status: {
                let n = online.len();
                let (pc, fr) = (if on == 1 { "PC" } else { "PCs" }, if n == 1 { tx!("amigo conectado", "friend online") } else { tx!("amigos conectados", "friends online") });
                tx!("INICIO :: {on} {pc} en línea · {n} {fr}", "HOME :: {on} {pc} online · {n} {fr}")
            },
            notices: self.notice_count(),
            friends,
            back,
            sharing: self.host.is_some() && self.prof.sharing,
        };
        // (el fotograma en que se vuelve al Inicio, la tecla que trajo aquí no cuenta)
        let input = self.p5_prev == Screen::Menu && self.p5_sweep.is_none();
        let ctx = ui.ctx().clone();
        let ini = self.p5_inicio.get_or_insert_with(|| Box::new(p5::inicio::Inicio::new(&ctx, &labels)));
        ini.relabel(&labels);
        let Some(act) = ini.ui(ui, &data, input) else { return };
        use p5::inicio::Action;
        let target = match act {
            Action::Open(0) => Some(Screen::Home),
            Action::Open(1) => {
                crate::account::send(AccReq::Get);
                Some(if matches!(self.conn, Conn::Playing) { Screen::Remote } else { Screen::Hosts })
            }
            Action::Open(2) | Action::Room => {
                self.reload_peers();
                Some(Screen::Clients)
            }
            Action::Open(3) => {
                crate::account::send(AccReq::Get);
                Some(Screen::Friends)
            }
            Action::Notices => {
                self.p5_notices_req = true;
                None
            }
            Action::Open(4) => Some(Screen::Profile),
            Action::Open(_) => Some(Screen::Settings(1)),
            Action::Back => {
                // (solo con una partida de verdad: la de las capturas de muestra no existe)
                if matches!(self.conn, Conn::Playing) || self.host.as_ref().is_some_and(|h| h.local_id().is_some()) {
                    self.back_to_sala(&ctx);
                }
                None
            }
            Action::Hide => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                None
            }
            Action::Quit => {
                self.tray.exit.store(true, Ordering::SeqCst);
                None
            }
        };
        if let Some(t) = target {
            // (la transición la pone p5_transitions)
            self.screen = t;
        }
    }

    /// Avisos pendientes con su acción (invitaciones, peticiones de amistad y de vincular PC).
    pub(super) fn notices_panel(&mut self, ui: &mut egui::Ui) {
        let info = crate::account::info();
        let invites = crate::account::invites();
        let n = pending_count();
        ui.label(RichText::new(if n > 0 { tx!("🔔 Avisos ({n})", "🔔 Notifications ({n})") } else { tx!("🔔 Avisos", "🔔 Notifications") }).strong());
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { GREEN }));
        }
        if let Some(t) = self.ticket_notice.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("💬 {t}")).color(BLUE));
                if ui.small_button(tx!("Ver", "View")).clicked() {
                    self.screen = Screen::Settings(6);
                }
            });
        }
        if let Some(u) = self.update_notice.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("✨ {u}")).color(BLUE));
                if ui.small_button("✕").clicked() {
                    self.update_notice = None;
                }
            });
        }
        // quieren unirse a la partida de este PC
        if let Some(h) = &self.host {
            for (id, label) in h.join_asks() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(tx!("«{label}» quiere unirse a tu sala", "«{label}» wants to join your room"));
                    ui.horizontal(|ui| {
                        if ui.button(tx!("Dejarle entrar", "Let them in")).clicked() {
                            h.answer_ask(id, true);
                        }
                        if ui.button(tx!("No", "No")).clicked() {
                            h.answer_ask(id, false);
                        }
                    });
                });
            }
        }
        if info.as_ref().is_some_and(|i| !i.has_password && i.name.is_some()) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("⚠ Tu cuenta no tiene contraseña.", "⚠ Your account has no password.")).color(AMBER));
                if ui.small_button(tx!("Ponerle una", "Set one")).clicked() {
                    self.screen = Screen::Settings(0);
                }
            });
        }
        if !self.prof.sharing {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("Este PC no se está compartiendo.", "This PC isn't being shared.")).weak());
                if ui.small_button(tx!("Ver", "View")).clicked() {
                    self.screen = Screen::Clients;
                }
            });
        }
        let busy = matches!(self.conn, Conn::Connecting(_));
        for inv in invites {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let game = if inv.join.game.is_empty() { String::new() } else { tx!(" a «{}»", " «{}»", inv.join.game) };
                ui.label(tx!("✉ {} te invita a jugar{game} en «{}»", "✉ {} invites you to play{game} on «{}»", inv.from, inv.join.pc));
                ui.horizontal(|ui| {
                    if ui.add_enabled(!busy, egui::Button::new(tx!("Unirme", "Join"))).clicked() {
                        crate::account::dismiss_invite(&inv.token);
                        self.join_guest(inv.join.clone(), crate::account::GuestVia::Invite(inv.token.clone()));
                    }
                    if ui.button(tx!("Ignorar", "Ignore")).clicked() {
                        crate::account::dismiss_invite(&inv.token);
                    }
                });
            });
        }
        if let Some(info) = &info {
            for r in &info.requests_in {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(tx!("{r} quiere ser tu amigo", "{r} wants to be your friend"));
                    ui.horizontal(|ui| {
                        if ui.button(tx!("Aceptar", "Accept")).clicked() {
                            crate::account::send(AccReq::FriendAdd { name: r.clone() });
                        }
                        if ui.button(tx!("Rechazar", "Reject")).clicked() {
                            crate::account::send(AccReq::FriendRemove { name: r.clone() });
                        }
                    });
                });
            }
            for r in &info.link_requests {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.label(tx!("El PC «{}» pide pasar a tu cuenta", "The PC «{}» asks to join your account", r.label));
                    help(ui, tx!("Acepta solo si es uno de tus PCs.", "Only accept if it's one of your PCs."));
                    ui.horizontal(|ui| {
                        if ui.button(tx!("Aceptar", "Accept")).clicked() {
                            crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: true });
                        }
                        if ui.button(tx!("Rechazar", "Reject")).clicked() {
                            crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: false });
                        }
                    });
                });
            }
        }
        if n == 0 && self.prof.sharing {
            ui.label(RichText::new(tx!("Nada pendiente.", "Nothing pending.")).weak());
        }
    }

    // ------------------------------------------------------------ P-70 · ajustes

    pub(super) fn settings_screen(&mut self, ui: &mut egui::Ui, tab: u8) {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(190.0);
                for i in 0..SECTIONS.len() as u8 {
                    if ui.add(egui::Button::selectable(tab == i, RichText::new(sec_name(i)).size(15.0)).min_size(Vec2::new(180.0, 32.0))).clicked() {
                        self.screen = Screen::Settings(i);
                    }
                }
            });
            ui.separator();
            egui::ScrollArea::vertical().id_salt(("ajustes", tab)).auto_shrink([false, false]).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_max_width(ui.available_width().min(860.0));
                    ui.heading(sec_name(tab));
                    ui.add_space(6.0);
                    match tab {
                        0 => self.settings_account(ui),
                        1 => self.settings_look(ui),
                        2 => self.settings_play(ui),
                        3 => self.settings_share(ui),
                        4 => self.settings_shortcuts(ui),
                        5 => self.settings_notifications(ui),
                        _ => self.help_screen(ui),
                    }
                });
            });
        });
    }

    fn settings_account(&mut self, ui: &mut egui::Ui) {
        let Some(info) = crate::account::info() else {
            ui.label(RichText::new(tx!("Conectando con el servidor de Bridge;Gate…", "Connecting to the Bridge;Gate server…")).weak());
            return;
        };
        let Some(name) = info.name.clone() else {
            ui.label(tx!("Este PC aún no tiene cuenta.", "This PC has no account yet."));
            return;
        };
        ui.label(RichText::new(tx!("Usuario: {name}", "Username: {name}")).strong());
        help(ui, tx!("Con él te añaden tus amigos y vinculas tus otros PCs.", "Friends add you with it and you link your other PCs with it."));
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { GREEN }));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tx!("Contraseña de la cuenta", "Account password")).strong());
        if !info.has_password {
            ui.label(RichText::new(tx!("⚠ Tu cuenta no tiene contraseña: cualquiera con acceso a este PC podría usarla.", "⚠ Your account has no password: anyone with access to this PC could use it.")).color(AMBER));
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.f_pw).password(true).hint_text(tx!("nueva contraseña", "new password")).desired_width(150.0));
            ui.add(egui::TextEdit::singleline(&mut self.f_pw2).password(true).hint_text(tx!("repítela", "repeat it")).desired_width(150.0));
            if ui.add_enabled(self.f_pw.chars().count() >= 4 && self.f_pw == self.f_pw2, egui::Button::new(tx!("Cambiar", "Change"))).clicked() {
                crate::account::send(AccReq::ChangePassword { password: self.f_pw.clone() });
                self.f_pw.clear();
                self.f_pw2.clear();
            }
        });
        help(ui, tx!("Mínimo 4 caracteres.", "At least 4 characters."));
        ui.add_space(8.0);
        if ui.checkbox(&mut self.prof.lock_on_open, tx!("Pedir mi contraseña al abrir Bridge;Gate en este PC", "Ask for my password when opening Bridge;Gate on this PC")).changed() {
            let _ = profile::save_profile(&self.prof);
        }
        help(ui, tx!("Útil si este PC lo usa más gente: sin la contraseña no pueden usar tu cuenta.", "Useful if other people use this PC: without the password they can't use your account."));
    }

    fn settings_look(&mut self, ui: &mut egui::Ui) {
        let (t0, l0) = (self.prof.theme.clone(), self.prof.lang.clone());
        ui.label(RichText::new(tx!("Tema", "Theme")).strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.prof.theme, String::new(), tx!("Como Windows", "Like Windows"));
            ui.selectable_value(&mut self.prof.theme, "oscuro".to_string(), tx!("Oscuro", "Dark"));
            ui.selectable_value(&mut self.prof.theme, "claro".to_string(), tx!("Claro", "Light"));
        });
        ui.add_space(8.0);
        ui.label(RichText::new(tx!("Idioma", "Language")).strong());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.prof.lang, String::new(), "Español");
            ui.selectable_value(&mut self.prof.lang, "en".to_string(), "English");
        });
        if self.prof.theme != t0 || self.prof.lang != l0 {
            let _ = profile::save_profile(&self.prof);
        }
    }

    fn settings_play(&mut self, ui: &mut egui::Ui) {
        help(ui, tx!("Cómo se ve y se juega cuando usas los juegos de otro PC.", "How it looks and plays when you use another PC's games."));
        // Cuenta atrás antes de conectar
        ui.horizontal(|ui| {
            ui.label(tx!("⏳ Cuenta atrás antes de conectar:", "⏳ Countdown before connecting:"));
            let mut secs = self.prof.connect_countdown;
            if ui.add(egui::Slider::new(&mut secs, 0..=30).suffix(" s")).changed() {
                self.prof.connect_countdown = secs;
                let _ = profile::save_profile(&self.prof);
            }
        });
        if self.prof.connect_countdown > 0 {
            ui.horizontal(|ui| {
                ui.label(tx!("Si se acaba el tiempo:", "When time runs out:"));
                let mut c = self.prof.countdown_connect;
                ui.radio_value(&mut c, true, tx!("conectar", "connect"));
                ui.radio_value(&mut c, false, tx!("cancelar", "cancel"));
                if c != self.prof.countdown_connect {
                    self.prof.countdown_connect = c;
                    let _ = profile::save_profile(&self.prof);
                }
            });
        }
        help(ui, tx!("Antes de conectarte a otro PC sale un aviso con «Aceptar» y «Cancelar». 0 = conectar enseguida.", "Before connecting to another PC a notice shows «Accept» and «Cancel». 0 = connect right away."));
        // Calidad del vídeo: todo en un sitio (el overlay, la ficha de cada PC y el menú de cada juego
        // son atajos a esto mismo)
        ui.add_space(10.0);
        ui.label(RichText::new(tx!("📺 Calidad del vídeo", "📺 Video quality")).size(16.0).strong());
        help(ui, tx!("Vale para todos tus PCs y juegos. Un PC con su propia calidad (abajo) manda sobre esto.", "Applies to all your PCs and games. A PC with its own quality (below) takes priority over this."));
        manual_quality_ui(ui, &mut self.prof);
        let mut changed = false;
        if self.prof.manual_quality.is_none() {
            changed |= ui.checkbox(&mut self.prof.auto_quality, tx!("Ajustarla según el juego", "Adjust it to the game")).changed();
            help(ui, tx!("Competitivos (Valorant, CS2, FC…): más fps y menos retraso. Tranquilos (Stardew…): menos fps y mejor imagen. Cada juego se puede cambiar con clic derecho.", "Competitive (Valorant, CS2, FC…): more fps, less delay. Calm (Stardew…): fewer fps, better picture. Each game can be changed with right click."));
            if self.prof.auto_quality && !self.prof.game_quality.is_empty() {
                let mut names: Vec<String> = self.prof.game_quality.keys().cloned().collect();
                names.sort();
                egui::CollapsingHeader::new(tx!("Juegos con su propia calidad ({})", "Games with their own quality ({})", names.len())).id_salt("calidad_juegos").show(ui, |ui| {
                    for n in names {
                        ui.label(RichText::new(&n).strong());
                        quality_kind_picker(ui, &mut self.prof, &n);
                    }
                });
            }
        }
        if cfg!(windows) {
            changed |= ui.checkbox(&mut self.prof.nitidez, tx!("Más nitidez con poca red (en pruebas)", "Sharper picture on slow networks (testing)")).changed();
            help(ui, tx!("Si la red va justa, la imagen de otro PC se ve más definida. Se aplica la próxima vez que te conectes; los dos PCs necesitan la última versión.", "When the network struggles, the picture from another PC looks sharper. Applies the next time you connect; both PCs need the latest version."));
        }
        changed |= ui.checkbox(&mut self.prof.battery_saver, tx!("Ahorro con batería", "Battery saver")).changed();
        help(ui, tx!("Si este portátil está desenchufado, baja la calidad para que la batería dure más. Al enchufarlo vuelve sola.", "When this laptop is unplugged, quality drops so the battery lasts longer. It goes back when plugged in."));
        if self.prof.battery_saver {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(24.0);
                let sv = &mut self.prof.saver;
                ui.label(tx!("Con batería, como mucho:", "On battery, at most:"));
                egui::ComboBox::from_id_salt("ahorro_res")
                    .selected_text(if sv.height == 0 { tx!("resolución normal", "normal resolution") } else { format!("{}p", sv.height) })
                    .show_ui(ui, |ui| {
                        for (h, t) in [(540, "540p".to_string()), (720, "720p".to_string()), (900, "900p".to_string()), (0, tx!("resolución normal", "normal resolution"))] {
                            changed |= ui.selectable_value(&mut sv.height, h, t).changed();
                        }
                    });
                egui::ComboBox::from_id_salt("ahorro_fps").selected_text(format!("{} fps", sv.fps)).show_ui(ui, |ui| {
                    for f in [30, 45, 60] {
                        changed |= ui.selectable_value(&mut sv.fps, f, format!("{f} fps")).changed();
                    }
                });
                changed |= ui.add(egui::Slider::new(&mut sv.mbps, 2..=20).suffix(" Mbps")).changed();
            });
        }
        // PCs con su propia calidad
        let pcs: Vec<_> = crate::account::my_pcs().into_iter().filter(|p| profile::pc_quality(&self.prof, &p.id).preset != 0).collect();
        if !pcs.is_empty() {
            ui.label(tx!("PCs con su propia calidad:", "PCs with their own quality:"));
            let mut go: Option<String> = None;
            for pc in &pcs {
                let q = profile::pc_quality(&self.prof, &pc.id);
                ui.horizontal(|ui| {
                    ui.add_space(16.0);
                    ui.label(format!("{}: {}", pc.label, pc_preset_name(q.preset)));
                    if ui.small_button(tx!("Cambiar…", "Change…")).clicked() {
                        go = Some(pc.id.clone());
                    }
                    if ui.small_button(tx!("Como en Ajustes", "Like Settings")).clicked() {
                        self.prof.pc_quality.remove(&pc.id);
                        changed = true;
                    }
                });
            }
            if let Some(id) = go {
                self.screen = Screen::PcCfg(id);
            }
        }
        ui.add_space(10.0);
        let mut st = backend::stats_overlay_saved(&self.prof);
        if ui.checkbox(&mut st, tx!("Estadísticas encima del vídeo", "Stats over the video")).changed() {
            self.prof.stats_overlay = st;
            backend::set_stats_overlay(st);
        }
        help(ui, tx!("Retraso, fps, Mbps y pérdida en una esquina (verde bien, amarillo regular, rojo mal). Atajo: Ctrl+Mayús+I.", "Delay, fps, Mbps and loss in a corner (green good, yellow so-so, red bad). Shortcut: Ctrl+Shift+I."));
        let mut layers = false;
        layers |= ui.checkbox(&mut self.prof.chat_overlay, tx!("Chat de la sala sobre el vídeo", "Room chat over the video")).changed();
        help(ui, tx!("Los mensajes aparecen unos segundos, translúcidos, sin abrir el menú. Para escribir: Ctrl+Mayús+T, Intro para enviar, Esc para cancelar.", "Messages show up for a few seconds, translucent, without opening the menu. To write: Ctrl+Shift+T, Enter to send, Esc to cancel."));
        layers |= ui.checkbox(&mut self.prof.role_badge, tx!("Mostrar mi papel en la sala", "Show my role in the room")).changed();
        help(ui, tx!("Una insignia en la esquina: «J2», «Espectador», «Tienes el teclado», «Mandos bloqueados».", "A badge in the corner: «P2», «Spectator», «You have the keyboard», «Controllers locked»."));
        if layers {
            backend::set_layers(self.prof.chat_overlay, self.prof.role_badge);
            changed = true;
        }
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
    }

    fn settings_share(&mut self, ui: &mut egui::Ui) {
        // Nombre de este PC
        ui.label(RichText::new(tx!("Nombre de este PC", "This PC's name")).strong());
        if !self.pc_label_init {
            self.pc_label = crate::account::my_label();
            self.pc_label_init = true;
        }
        let r = ui.add(egui::TextEdit::singleline(&mut self.pc_label).desired_width(220.0));
        if r.lost_focus() && !self.pc_label.trim().is_empty() && self.pc_label != crate::account::my_label() {
            crate::account::send(AccReq::Rename { device: String::new(), label: self.pc_label.trim().to_string() });
        }
        help(ui, tx!("Así lo ven tus otros PCs y tus amigos.", "That's how your other PCs and friends see it."));
        // Siempre disponible = servicio + abrir al encender (+ PIN)
        ui.add_space(6.0);
        let svc = backend::service_enabled();
        let auto = *self.autostart.get_or_insert_with(backend::autostart_enabled);
        let mut always = svc && auto;
        ui.horizontal(|ui| {
            if toggle(ui, &mut always).changed() {
                if svc != always {
                    backend::set_service(always);
                }
                if auto != always {
                    backend::set_autostart(always);
                    self.autostart = Some(backend::autostart_enabled());
                }
            }
            ui.label(RichText::new(tx!("Estar siempre disponible", "Always available")).strong());
        });
        help(ui, tx!("Bridge;Gate arranca con Windows y deja entrar aunque el PC esté bloqueado o recién encendido. Pide permiso de administrador.", "Bridge;Gate starts with Windows and lets people in even when the PC is locked or just started. Asks for admin permission."));
        if svc != auto {
            ui.label(RichText::new(tx!("Ahora: {} · {}", "Now: {} · {}", if svc { tx!("entrar con el PC bloqueado: sí", "entering while locked: yes") } else { tx!("entrar con el PC bloqueado: no", "entering while locked: no") }, if auto { tx!("abrir al encender: sí", "open at startup: yes") } else { tx!("abrir al encender: no", "open at startup: no") })).small().color(AMBER));
        }
        if svc {
            ui.label(RichText::new(format!("{} {}", tx!("Servicio:", "Service:"), backend::service_state())).small().weak());
            ui.horizontal_wrapped(|ui| {
                if backend::has_unlock_pin() {
                    ui.label(tx!("✔ PIN guardado: al abrir un juego desde otro PC, este se desbloquea solo (y se vuelve a bloquear al salir).", "✔ PIN saved: opening a game from another PC unlocks this one (and it locks again afterwards)."));
                    if ui.small_button(tx!("Borrar PIN", "Delete PIN")).clicked() {
                        backend::set_unlock_pin(None);
                    }
                } else {
                    ui.label(tx!("PIN o contraseña de Windows para desbloquear solo:", "Windows PIN or password to unlock by itself:"));
                    ui.add(egui::TextEdit::singleline(&mut self.pin_input).password(true).desired_width(120.0));
                    if ui.button(tx!("Guardar", "Save")).clicked() && !self.pin_input.is_empty() {
                        backend::set_unlock_pin(Some(&self.pin_input));
                        self.pin_input.clear();
                    }
                }
            });
            help(ui, tx!("⚠ Se guarda cifrado en este PC y solo se usa para desbloquearlo cuando entras tú o alguien con ese permiso.", "⚠ It's stored encrypted on this PC and only used to unlock it when you or someone with that permission comes in."));
        }
        // Mientras juegan
        ui.add_space(8.0);
        ui.label(RichText::new(tx!("Mientras juegan en este PC", "While someone plays on this PC")).strong());
        let mut changed = ui.checkbox(&mut self.prof.privacy_screen, tx!("Pantalla de privacidad", "Privacy screen")).changed();
        help(ui, tx!("Los monitores de este PC se ven en negro; quien juega sigue viendo el juego.", "This PC's monitors go black; the player still sees the game."));
        changed |= ui.checkbox(&mut self.prof.mute_remote, tx!("Silenciar mis altavoces", "Mute my speakers")).changed();
        help(ui, tx!("No se oye aquí. Si en el otro PC deja de oírse, desactívalo.", "No sound here. If the other PC loses sound, turn it off."));
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        // Reglas por defecto
        ui.add_space(8.0);
        ui.label(RichText::new(tx!("Reglas de la sala (por defecto)", "Room rules (default)")).strong());
        help(ui, tx!("Para las salas de este PC. El admin puede cambiarlas desde la sala.", "For rooms on this PC. The admin can change them from the room."));
        self.room_rules_defaults(ui);
        // Encendido a distancia
        ui.add_space(8.0);
        self.wake_panel(ui, svc || auto);
    }

    /// Si se está esperando una combinación para un atajo, la recoge (teclas, botones del ratón
    /// central/4/5 y la rueda; Esc cancela).
    pub(super) fn shortcut_capture(&mut self, ctx: &egui::Context) {
        use crate::atajos::Combo;
        // capturando una combinación
        if let Some(action) = self.sc_wait {
            // (también botones del ratón: central, 4 y 5, y la rueda; los clics izquierdo y derecho no,
            // para no romper el uso normal)
            let got = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => Some((if *key == egui::Key::Escape { None } else { egui_scancode(*key) }, *key == egui::Key::Escape, *modifiers)),
                    egui::Event::PointerButton { button, pressed: true, modifiers, .. } => {
                        let n = match button {
                            egui::PointerButton::Middle => 2,
                            egui::PointerButton::Extra1 => 3,
                            egui::PointerButton::Extra2 => 4,
                            _ => return None,
                        };
                        Some((Some(crate::controls::MOUSE + n), false, *modifiers))
                    }
                    egui::Event::MouseWheel { delta, modifiers, .. } if delta.y != 0.0 => {
                        Some((Some(crate::controls::MOUSE + if delta.y > 0.0 { crate::controls::WHEEL_UP } else { crate::controls::WHEEL_DOWN }), false, *modifiers))
                    }
                    _ => None,
                })
            });
            if let Some((sc, esc, m)) = got {
                if esc {
                    self.sc_wait = None;
                } else if let Some(sc) = sc {
                    let c = Combo { ctrl: m.ctrl, alt: m.alt, shift: m.shift, sc };
                    let map = crate::atajos::effective(&self.prof.shortcuts);
                    if let Some(other) = crate::atajos::conflict(&map, action, c) {
                        self.prof.shortcuts.insert(other.to_string(), String::new());
                        self.msg = tx!("«{}» lo usaba: se le ha quitado.", "«{}» was using it: it's been removed from it.", crate::atajos::name(other, en()));
                    } else {
                        self.msg.clear();
                    }
                    if !(m.ctrl || m.alt) && !(sc >= 0x3B && sc <= 0x44 || sc == 0x57 || sc == 0x58) && sc < crate::controls::MOUSE {
                        self.msg = tx!("⚠ Sin Ctrl ni Alt, esa tecla ya no llegará al juego.", "⚠ Without Ctrl or Alt, that key won't reach the game any more.");
                    } else if !(m.ctrl || m.alt || m.shift) && sc >= crate::controls::MOUSE {
                        self.msg = tx!("⚠ Sin Ctrl, Alt ni Mayús, ese botón del ratón ya no llegará al juego.", "⚠ Without Ctrl, Alt or Shift, that mouse button won't reach the game any more.");
                    }
                    self.prof.shortcuts.insert(action.to_string(), c.encode());
                    let _ = profile::save_profile(&self.prof);
                    backend::reload_shortcuts();
                    self.sc_wait = None;
                }
            }
        }
    }

    fn settings_shortcuts(&mut self, ui: &mut egui::Ui) {
        use crate::atajos::{ACTIONS, Combo, GROUPS};
        help(ui, tx!("Funcionan en la ventana del juego (no llegan al juego). Pulsa «Cambiar» y luego la combinación que quieras (también vale un botón del ratón: central, 4, 5 o la rueda, con Ctrl/Alt/Mayús); Esc cancela. Las que no tienen tecla las puedes asignar tú.", "They work in the game window (the game doesn't get them). Press «Change» and then the combination you want (a mouse button works too: middle, 4, 5 or the wheel, with Ctrl/Alt/Shift); Esc cancels. You can assign the ones without a key yourself."));
        self.shortcut_capture(ui.ctx());
        if !self.msg.is_empty() {
            ui.label(RichText::new(&self.msg).small().color(AMBER));
        }
        let map = crate::atajos::effective(&self.prof.shortcuts);
        let mut set: Option<(&'static str, Option<String>)> = None;
        for (gi, (g_es, g_en)) in GROUPS.iter().enumerate() {
            ui.add_space(6.0);
            ui.label(RichText::new(if en() { *g_en } else { *g_es }).strong());
            egui::Grid::new(("atajos", gi)).striped(true).num_columns(3).min_col_width(120.0).show(ui, |ui| {
                for (k, g, _, _, def) in ACTIONS.iter().filter(|a| a.1 == gi) {
                    let _ = g;
                    ui.label(crate::atajos::name(k, en()));
                    let cur = map.iter().find(|x| x.0 == *k).and_then(|x| x.1);
                    if self.sc_wait == Some(*k) {
                        ui.label(RichText::new(tx!("Pulsa la combinación…", "Press the combination…")).color(BLUE));
                    } else {
                        ui.label(RichText::new(cur.map(|c| c.label(en())).unwrap_or_else(|| tx!("Sin asignar", "Not assigned"))).monospace());
                    }
                    ui.horizontal(|ui| {
                        if ui.small_button(tx!("Cambiar", "Change")).clicked() {
                            self.sc_wait = Some(*k);
                        }
                        if cur.is_some() && ui.small_button(tx!("Quitar", "Remove")).clicked() {
                            set = Some((*k, Some(String::new())));
                        }
                        if cur != *def && ui.small_button(tx!("Por defecto", "Default")).clicked() {
                            set = Some((*k, None));
                        }
                    });
                    ui.end_row();
                }
            });
        }
        if let Some((k, v)) = set {
            match v {
                Some(x) => {
                    self.prof.shortcuts.insert(k.to_string(), x);
                }
                None => {
                    self.prof.shortcuts.remove(k);
                }
            }
            let _ = profile::save_profile(&self.prof);
            backend::reload_shortcuts();
        }
        ui.add_space(8.0);
        if !self.prof.shortcuts.is_empty() && ui.button(tx!("Volver a los atajos de siempre", "Back to the usual shortcuts")).clicked() {
            self.prof.shortcuts.clear();
            let _ = profile::save_profile(&self.prof);
            backend::reload_shortcuts();
        }
        if self.sc_wait.is_some() {
            ui.ctx().request_repaint();
        }
    }

    /// «Comprobar que todo va bien» (autodiagnóstico).
    fn diag_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(tx!("Comprobar que todo va bien", "Check that everything works")).strong());
        help(ui, tx!("Revisa pantalla, gráfica, sonido, red y servidor. El resultado también llega al soporte de Bridge;Gate.", "Checks screen, graphics, sound, network and server. The result also reaches Bridge;Gate support."));
        if ui.button(tx!("Comprobar ahora", "Check now")).clicked() {
            let out = self.diag_out.clone();
            *out.lock().unwrap() = Some(tx!("Comprobando…", "Checking…"));
            std::thread::spawn(move || {
                #[cfg(windows)]
                let r = crate::win::diag::run();
                #[cfg(not(windows))]
                let r = String::from("solo en Windows");
                *out.lock().unwrap() = Some(r);
            });
        }
        if let Some(t) = self.diag_out.lock().unwrap().clone() {
            egui::ScrollArea::vertical().id_salt("diag").max_height(240.0).show(ui, |ui| {
                for l in t.lines() {
                    let c = if l.starts_with("FALLO") { Color32::LIGHT_RED } else if l.starts_with("OK") { GREEN } else { ui.visuals().text_color() };
                    ui.label(RichText::new(l).small().color(c));
                }
            });
        }
    }

    /// Versión, instalar / desinstalar.
    fn version_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(crate::update::version_text());
        help(ui, tx!("Bridge;Gate se actualiza solo.", "Bridge;Gate updates by itself."));
        if backend::offer_install() {
            if ui.button(tx!("Instalar Bridge;Gate en este PC", "Install Bridge;Gate on this PC")).clicked() {
                match backend::install() {
                    Ok(()) => std::process::exit(0),
                    Err(e) => self.msg = tx!("No se pudo instalar: {e:#}", "Couldn't install: {e:#}"),
                }
            }
            help(ui, tx!("Menú Inicio, escritorio y actualizaciones automáticas.", "Start menu, desktop and automatic updates."));
        } else if ui.button(tx!("Desinstalar Bridge;Gate…", "Uninstall Bridge;Gate…")).clicked() {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).arg("--desinstalar").spawn();
            }
        }
    }

    // ------------------------------------------------------------ P-11 · ficha del juego

    pub(super) fn game_cfg_screen(&mut self, ui: &mut egui::Ui, id: &str) {
        let ctx = ui.ctx().clone();
        let Some((g, c)) = self.local_all.iter().find(|(g, _)| g.id == id).cloned() else {
            ui.label(tx!("Ese juego ya no está en la biblioteca.", "That game is no longer in the library."));
            return;
        };
        let shown = c.name.clone().unwrap_or_else(|| g.name.clone());
        let mut nc = c.clone();
        let mut cover_changed = false;
        ui.horizontal_top(|ui| {
            let tex = self.local_tex(&ctx, &g.id);
            card(ui, &shown, tex.as_ref(), CARD);
            ui.vertical(|ui| {
                ui.heading(&shown);
                ui.label(RichText::new(game_tip(&g)).weak());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new(tx!("▶ Jugar", "▶ Play")).strong()).clicked() {
                        backend::launch_local(&g.id);
                    }
                    ui.checkbox(&mut nc.favorite, tx!("★ Favorito", "★ Favorite"));
                    ui.checkbox(&mut nc.hidden, tx!("Oculto", "Hidden")).on_hover_text(tx!("No sale en Mis juegos (sí en el filtro «Ocultos»)", "Not shown in My games (only in the «Hidden» filter)"));
                });
                ui.add_space(6.0);
                let mut name = shown.clone();
                ui.horizontal(|ui| {
                    ui.label(tx!("Nombre:", "Name:"));
                    if ui.add(egui::TextEdit::singleline(&mut name).desired_width(260.0)).changed() {
                        nc.name = if name.trim().is_empty() || name == g.name { None } else { Some(name.clone()) };
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tx!("Cambiar carátula…", "Change cover…")).clicked() {
                        if let Some(d) = pick_image() {
                            if profile::set_own_cover(&g.id, &d).is_ok() {
                                cover_changed = true;
                            }
                        }
                    }
                    if c.cover && ui.button(tx!("Quitar carátula", "Remove cover")).clicked() {
                        let _ = profile::clear_own_cover(&g.id);
                        cover_changed = true;
                    }
                });
            });
        });
        ui.add_space(10.0);
        if ui.button(tx!("⌨ Controles para otros jugadores (J2)…", "⌨ Controls for other players (P2)…")).clicked() {
            self.open_controls(&shown);
        }
        help(ui, tx!("Cómo juegan con teclado los que se unen a tu sala.", "How people who join your room play with a keyboard."));
        // calidad cuando se juega en otro PC (por nombre del juego)
        ui.label(RichText::new(tx!("Calidad del vídeo al jugarlo en otro PC", "Video quality when playing it on another PC")).strong());
        quality_kind_picker(ui, &mut self.prof, &shown);
        ui.add_space(8.0);
        egui::CollapsingHeader::new(tx!("Avanzado", "Advanced")).id_salt(("juego_av", id)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(tx!("Argumentos de inicio:", "Launch arguments:"));
                ui.add(egui::TextEdit::singleline(&mut nc.args).hint_text(tx!("p. ej. -windowed -dx11", "e.g. -windowed -dx11")).desired_width(220.0));
            });
            help(ui, tx!("Solo si sabes lo que haces: sustituyen a los del launcher.", "Only if you know what you're doing: they replace the launcher's."));
            ui.checkbox(&mut nc.admin, tx!("Abrir como administrador", "Run as administrator"));
            help(ui, tx!("⚠ Windows pedirá permiso cada vez.", "⚠ Windows will ask for permission every time."));
            ui.checkbox(&mut nc.virtual_display, tx!("Abrir en una pantalla virtual", "Open on a virtual display"));
            help(ui, tx!("Con la resolución del PC desde el que juegas; útil con los monitores de este PC apagados.", "With the resolution of the PC you play from; useful with this PC's monitors off."));
        });
        if nc != c {
            let _ = profile::set_game_cfg(&g.id, nc.clone());
            if let Some(row) = self.local_all.iter_mut().find(|(x, _)| x.id == g.id) {
                row.1 = nc.clone();
            }
            if nc.hidden != c.hidden || nc.favorite != c.favorite {
                self.reload_local();
            }
        }
        if cover_changed {
            self.invalidate_local_cover(&g.id);
            self.reload_local();
        }
    }

    // ------------------------------------------------------------ P-21 · ficha del PC

    pub(super) fn pc_cfg_screen(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(pc) = crate::account::my_pcs().into_iter().find(|p| p.id == id) else {
            ui.label(tx!("Ese PC ya no está en tu cuenta.", "That PC is no longer in your account."));
            return;
        };
        let user = crate::account::my_name().unwrap_or_default();
        ui.heading(crate::account::display(&user, &pc.label, crate::account::my_pc_count()));
        ui.label(if pc.online { RichText::new(tx!("● Encendido", "● On")).color(GREEN) } else { RichText::new(tx!("○ Apagado", "○ Off")).weak() });
        if pc.online && pc.join.is_some() && !pc.away && matches!(self.conn, Conn::Idle) && ui.button(RichText::new(tx!("▶ Jugar", "▶ Play")).strong()).clicked() {
            self.connect_own_click(pc.id.clone());
            return;
        }
        ui.add_space(10.0);
        // Calidad
        ui.label(RichText::new(tx!("Calidad para este PC", "Quality for this PC")).strong());
        let mut q = profile::pc_quality(&self.prof, id);
        let before = q.clone();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut q.preset, 0, tx!("Como en Ajustes (recomendada)", "Like Settings (recommended)"));
            ui.selectable_value(&mut q.preset, 1, "Wi-Fi");
            ui.selectable_value(&mut q.preset, 2, tx!("Cable", "Cable"));
            ui.selectable_value(&mut q.preset, 3, tx!("Datos móviles", "Mobile data"));
            ui.selectable_value(&mut q.preset, 4, tx!("A mano", "Manual"));
        });
        help(
            ui,
            match q.preset {
                1 => tx!("Para cuando vas por Wi-Fi: 60 fps y hasta 15 Mbps.", "For Wi-Fi: 60 fps and up to 15 Mbps."),
                2 => tx!("Con cable de red: la mejor imagen, hasta 30 Mbps.", "With a network cable: the best picture, up to 30 Mbps."),
                3 => tx!("Para conexiones lentas o con datos: 720p, 30 fps y 6 Mbps.", "For slow connections or mobile data: 720p, 30 fps and 6 Mbps."),
                4 => tx!("Eliges tú cada valor.", "You choose each value."),
                _ => tx!("La de Ajustes › Jugar en otro PC › Calidad del vídeo. Cualquier otra opción manda sobre aquella solo para este PC.", "The one in Settings › Play on another PC › Video quality. Any other option overrides it for this PC only."),
            },
        );
        if q.preset == 4 {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Slider::new(&mut q.mbps, 2..=80).text(tx!("Mbps máximos", "Max Mbps")));
                egui::ComboBox::from_id_salt("pc_fps").selected_text(format!("{} fps", q.fps)).show_ui(ui, |ui| {
                    for f in [30, 60, 120, 144] {
                        ui.selectable_value(&mut q.fps, f, format!("{f} fps"));
                    }
                });
                egui::ComboBox::from_id_salt("pc_res").selected_text(q.res.map(|r| format!("{}x{}", r.0, r.1)).unwrap_or_else(|| tx!("La de esta pantalla", "This screen's"))).show_ui(ui, |ui| {
                    ui.selectable_value(&mut q.res, None, tx!("La de esta pantalla", "This screen's"));
                    for r in [(1920, 1080), (1600, 900), (1280, 720)] {
                        ui.selectable_value(&mut q.res, Some(r), format!("{}x{}", r.0, r.1));
                    }
                });
                egui::ComboBox::from_id_salt("pc_codec").selected_text(q.codec.to_uppercase()).show_ui(ui, |ui| {
                    for (c, l) in [("auto", tx!("Automático", "Automatic")), ("hevc", "HEVC".into()), ("h264", "H.264".into()), ("av1", "AV1".into())] {
                        ui.selectable_value(&mut q.codec, c.to_string(), l);
                    }
                });
            });
            help(ui, tx!("HEVC da mejor imagen si tu gráfica lo soporta; H.264 funciona en todas.", "HEVC gives a better picture if your graphics card supports it; H.264 works everywhere."));
        }
        if q != before {
            self.prof.pc_quality.insert(id.to_string(), q);
            let _ = profile::save_profile(&self.prof);
        }
        help(ui, tx!("Se aplica la próxima vez que te conectes.", "Applies the next time you connect."));
        // Ratón y pantalla
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tx!("Sensibilidad del ratón:", "Mouse sensitivity:"));
            let mut k = pc_sensitivity(id);
            if ui.add(egui::Slider::new(&mut k, 0.2..=5.0).logarithmic(true).fixed_decimals(2).suffix("×")).changed() {
                set_pc_sensitivity(id, k);
            }
            if ui.small_button("1×").on_hover_text(tx!("Igual que en este PC", "Same as on this PC")).clicked() {
                set_pc_sensitivity(id, 1.0);
            }
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Pantalla preferida:", "Preferred screen:"));
            let cur = pc_monitor(id).unwrap_or(crate::net::VIEW_DEFAULT);
            let mut sel = cur;
            egui::ComboBox::from_id_salt("pc_mon")
                .selected_text(match sel {
                    crate::net::VIEW_DEFAULT => tx!("Automática", "Automatic"),
                    crate::net::VIEW_ALL => tx!("Todas", "All"),
                    i => format!("{}", i + 1),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut sel, crate::net::VIEW_DEFAULT, tx!("Automática", "Automatic"));
                    for i in 0..4u8 {
                        ui.selectable_value(&mut sel, i, format!("{}", i + 1));
                    }
                    ui.selectable_value(&mut sel, crate::net::VIEW_ALL, tx!("Todas", "All"));
                });
            if sel != cur {
                set_pc_monitor(id, sel);
            }
        });
        help(ui, tx!("Solo cuenta al ver el escritorio de un PC con varios monitores. Automática = la del juego.", "Only matters when viewing the desktop of a PC with several monitors. Automatic = the game's."));
        // Ajustes remotos
        ui.add_space(8.0);
        egui::CollapsingHeader::new(RichText::new(tx!("Ajustes de ese PC", "That PC's settings")).strong()).id_salt(("pc_remoto", id)).show(ui, |ui| {
            self.device_cfg_body(ui, id);
        });
        // Encendido a distancia
        ui.add_space(4.0);
        ui.label(RichText::new(tx!("Encendido a distancia", "Remote power-on")).strong());
        if pc.wake {
            ui.label(RichText::new(tx!("✔ Preparado: puedes encenderlo desde «Jugar en otro PC».", "✔ Ready: you can turn it on from «Play on another PC».")).color(GREEN));
        } else {
            help(ui, tx!("No preparado. En ese PC: Ajustes › Compartir este PC › Encendido a distancia.", "Not set up. On that PC: Settings › Share this PC › Remote power-on."));
        }
        // Nombre y quitar
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if self.renaming.as_ref().is_some_and(|(r, _)| r == id) {
                let (_, text) = self.renaming.as_mut().unwrap();
                let r = ui.add(egui::TextEdit::singleline(text).desired_width(180.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(tx!("Guardar", "Save")).clicked() || enter) && !text.trim().is_empty() {
                    crate::account::send(AccReq::Rename { device: id.to_string(), label: text.trim().to_string() });
                    self.renaming = None;
                }
            } else if ui.button(tx!("Cambiar nombre", "Rename")).clicked() {
                self.renaming = Some((id.to_string(), pc.label.clone()));
            }
            if ui.button(RichText::new(tx!("Quitar de mi cuenta", "Remove from my account")).color(Color32::LIGHT_RED)).clicked() {
                self.unlink_confirm = Some(id.to_string());
            }
        });
        if self.unlink_confirm.as_deref() == Some(id) {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.label(tx!("Ese PC dejará de estar en tu cuenta; para volver a usarlo tendrás que vincularlo otra vez. ¿Seguro?", "That PC will leave your account; to use it again you'll have to link it again. Sure?"));
                ui.horizontal(|ui| {
                    if ui.button(tx!("Sí, quitarlo", "Yes, remove it")).clicked() {
                        crate::account::send(AccReq::Unlink { device: id.to_string() });
                        self.unlink_confirm = None;
                        self.screen = Screen::Hosts;
                    }
                    if ui.button(tx!("Cancelar", "Cancel")).clicked() {
                        self.unlink_confirm = None;
                    }
                });
            });
        }
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { GREEN }));
        }
    }

    // ------------------------------------------------------------ P-22 · añadir un PC

    pub(super) fn add_pc_screen(&mut self, ui: &mut egui::Ui) {
        ui.heading(tx!("Añadir un PC a tu cuenta", "Add a PC to your account"));
        help(ui, tx!("Instala Bridge;Gate en el otro PC y elige una de estas dos formas:", "Install Bridge;Gate on the other PC and choose one of these two ways:"));
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tx!("1 · Con un código", "1 · With a code")).strong());
            ui.horizontal_wrapped(|ui| {
                if ui.button(tx!("Crear código", "Create code")).clicked() {
                    crate::account::send(AccReq::LinkCode);
                }
                if let Some(c) = crate::account::link_code() {
                    ui.label(RichText::new(c).size(22.0).strong().color(BLUE));
                }
            });
            help(ui, tx!("En el otro PC, al abrir Bridge;Gate: «Vincular este PC a una cuenta que ya tienes» → escribe el código. Caduca en 5 minutos.", "On the other PC, when opening Bridge;Gate: «Link this PC to an account you already have» → type the code. Expires in 5 minutes."));
        });
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(tx!("2 · Pidiendo vincular", "2 · Requesting a link")).strong());
            let user = crate::account::my_name().unwrap_or_default();
            help(ui, tx!("En el otro PC escribe tu usuario («{user}») y pulsa «Pedir vincular». La petición aparecerá aquí abajo y en tus avisos.", "On the other PC type your username («{user}») and press «Request link». The request shows up below and in your notifications."));
            let reqs = crate::account::info().map(|i| i.link_requests.clone()).unwrap_or_default();
            if reqs.is_empty() {
                ui.label(RichText::new(tx!("Sin peticiones ahora mismo.", "No requests right now.")).weak());
            }
            for r in reqs {
                ui.horizontal(|ui| {
                    ui.label(tx!("El PC «{}» pide pasar a tu cuenta", "The PC «{}» asks to join your account", r.label));
                    if ui.button(tx!("Aceptar", "Accept")).clicked() {
                        crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: true });
                    }
                    if ui.button(tx!("Rechazar", "Reject")).clicked() {
                        crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: false });
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------ P-80 · ayuda

    /// Ajustes › Avanzado: si algo va mal, soporte, conceptos, versión (y el panel del admin).
    pub(super) fn help_screen(&mut self, ui: &mut egui::Ui) {
        // 1. Si algo va mal
        ui.label(RichText::new(tx!("Si algo va mal", "If something goes wrong")).size(17.0).strong());
        let faq = [
            (tx!("No se ve nada", "Nothing is shown"), tx!("Si estás viendo el escritorio, puede que ese PC no te haya dado permiso. Abre un juego desde la lista.", "If you're viewing the desktop, that PC may not have given you permission. Open a game from the list.")),
            (tx!("Va a tirones", "It stutters"), tx!("Abre las estadísticas (Ctrl+Mayús+I). Si la pérdida está en rojo, acércate al router o usa cable; en la ficha del PC puedes bajar la calidad.", "Open the stats (Ctrl+Shift+I). If loss is red, get closer to the router or use a cable; you can lower the quality in the PC's page.")),
            (tx!("No se oye", "No sound"), tx!("En ese PC, desactiva «Silenciar mis altavoces» (Ajustes › Compartir este PC).", "On that PC, turn off «Mute my speakers» (Settings › Share this PC).")),
            (tx!("No encuentra mi juego", "My game isn't found"), tx!("Mis juegos › «+ Añadir juego» y elige su .exe.", "My games › «+ Add game» and pick its .exe.")),
        ];
        for (t, d) in faq {
            ui.label(RichText::new(t).strong());
            help(ui, d);
        }
        ui.add_space(6.0);
        self.diag_ui(ui);
        // 2. Soporte
        ui.add_space(12.0);
        ui.separator();
        self.tickets_ui(ui);
        // 3. Conceptos
        ui.add_space(12.0);
        ui.separator();
        egui::CollapsingHeader::new(RichText::new(tx!("Conceptos de Bridge;Gate", "Bridge;Gate concepts")).size(17.0).strong()).id_salt("conceptos").show(ui, |ui| {
        let concepts = [
                (tx!("Jugar en otro PC", "Play on another PC"), tx!("Usas los juegos de otro de tus PCs desde este: el juego corre allí y lo ves y controlas aquí.", "You use another of your PCs' games from this one: the game runs there and you see and control it here.")),
                (tx!("Compartir este PC", "Share this PC"), tx!("Dejas que tus otros PCs y tus amigos con permiso jueguen en este.", "You let your other PCs and friends with permission play on this one.")),
                (tx!("J1, J2, J3, J4", "P1, P2, P3, P4"), tx!("El número de jugador dentro del juego. J1 es el dueño del PC; los que se unen son J2, J3…", "The player number inside the game. P1 is the PC's owner; those who join are P2, P3…")),
                (tx!("👑 Admin", "👑 Admin"), tx!("Quien manda en la sala: deja entrar, da el teclado, cambia las reglas. Por defecto, el dueño.", "Who's in charge of the room: lets people in, gives the keyboard, changes the rules. By default, the owner.")),
                (tx!("⌨ Tener el teclado", "⌨ Having the keyboard"), tx!("Solo una persona controla el teclado y el ratón del PC a la vez; los demás juegan con mando (su teclado hace de mando).", "Only one person controls the PC's keyboard and mouse at a time; the others play with a controller (their keyboard acts as one).")),
                (tx!("👁 Espectador", "👁 Spectator"), tx!("Ve la partida pero no juega.", "Watches the game but doesn't play.")),
                (tx!("Solo el juego / escritorio", "Game only / desktop"), tx!("Normalmente solo se ve el juego. Ver el escritorio completo necesita permiso del dueño.", "Normally only the game is shown. Seeing the full desktop needs the owner's permission.")),
                (tx!("Pantalla virtual", "Virtual display"), tx!("Una pantalla invisible con la resolución del PC desde el que juegas: el juego se ve perfecto aunque los monitores sean distintos o estén apagados.", "An invisible screen with the resolution of the PC you play from: the game looks right even if the monitors differ or are off.")),
            ];
            for (t, d) in concepts {
                ui.label(RichText::new(t).strong());
                help(ui, d);
            }
        });
        // 4. Versión e instalación
        ui.add_space(12.0);
        ui.separator();
        ui.label(RichText::new(tx!("Versión", "Version")).size(17.0).strong());
        self.version_ui(ui);
        // (solo en los PCs del admin de Puente)
        if crate::account::is_admin() {
            let mut on = !self.prof.diag_off;
            if ui.checkbox(&mut on, tx!("🎞 Modo diagnóstico: grabar la pantalla al abrir y cerrar el overlay", "🎞 Diagnostic mode: record the screen when opening and closing the overlay")).changed() {
                self.prof.diag_off = !on;
                let _ = profile::save_profile(&self.prof);
            }
            help(ui, tx!("Solo en tus PCs: unas capturas pequeñas (medio segundo) que van con los registros, para revisar fallos visuales.", "Only on your PCs: a few small screenshots (half a second) sent with the logs, to review visual glitches."));
            // Prueba automática del overlay en este PC (prueba_overlay.rs): el informe y las fotos
            // van con los registros.
            let st = backend::overlay_test_state();
            ui.horizontal(|ui| {
                if ui.add_enabled(!st.starts_with("probando"), egui::Button::new(tx!("🧪 Probar el overlay en este PC", "🧪 Test the overlay on this PC"))).clicked() {
                    backend::overlay_test_start();
                }
                if !st.is_empty() {
                    ui.label(RichText::new(&st).weak());
                }
            });
            help(ui, tx!("1-2 minutos: abre un juego de prueba y el overlay varias veces, mueve el ratón y hace clics. No toques nada mientras. El resultado va con los registros.", "1-2 minutes: opens a test game and the overlay several times, moves the mouse and clicks. Don't touch anything meanwhile. The result goes with the logs."));
            if st.starts_with("probando") {
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
        }
        // 5. Solo para el admin de Puente: los tickets de todos
        if crate::account::is_admin() {
            ui.add_space(14.0);
            ui.separator();
            ui.label(RichText::new(tx!("Soporte (admin)", "Support (admin)")).size(17.0).strong());
            self.admin_tickets_ui(ui);
        }
    }

    /// «+ Añadir juego»: elegir un .exe.
    pub(super) fn add_game_dialog(&mut self) {
        if let Some(f) = crate::ui::dialogos_ok().then(rfd::FileDialog::new).and_then(|d| d.add_filter("Programa", &["exe"]).pick_file()) {
            let name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match backend::add_custom(f, name) {
                Ok(()) => self.reload_local(),
                Err(e) => self.msg = format!("{e:#}"),
            }
        }
    }
}

/// Nombre corto del ajuste de calidad de un PC.
pub(super) fn pc_preset_name(p: u8) -> String {
    match p {
        1 => "Wi-Fi".into(),
        2 => tx!("Cable", "Cable"),
        3 => tx!("Datos móviles", "Mobile data"),
        4 => tx!("A mano", "Manual"),
        _ => tx!("Como en Ajustes", "Like Settings"),
    }
}

/// Calidad a mano al jugar en otro PC (Ajustes › Jugar en otro PC y overlay). Se aplica al momento.
pub(super) fn manual_quality_ui(ui: &mut egui::Ui, prof: &mut profile::Profile) {
    let before = prof.manual_quality;
    let mut on = prof.manual_quality.is_some();
    ui.horizontal(|ui| {
        ui.radio_value(&mut on, false, tx!("Automática (recomendada)", "Automatic (recommended)")).on_hover_text(tx!("Se adapta sola a tu red, al juego y a la batería", "Adapts by itself to your network, the game and the battery"));
        ui.radio_value(&mut on, true, tx!("🎛 A mano", "🎛 Manual"));
    });
    if on != prof.manual_quality.is_some() {
        prof.manual_quality = on.then(profile::ManualQuality::default);
    }
    if let Some(m) = prof.manual_quality.as_mut() {
        egui::Grid::new("calidad_mano").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
            ui.label(tx!("Resolución", "Resolution"));
            let res_name = |h: u32| if h == 0 { tx!("La máxima", "Highest") } else { format!("{h}p") };
            egui::ComboBox::from_id_salt("cm_res").selected_text(res_name(m.height)).show_ui(ui, |ui| {
                for h in [0, 1440, 1080, 900, 720, 540] {
                    ui.selectable_value(&mut m.height, h, res_name(h));
                }
            });
            ui.end_row();
            ui.label(tx!("Fotogramas", "Frame rate"));
            egui::ComboBox::from_id_salt("cm_fps").selected_text(format!("{} fps", m.fps)).show_ui(ui, |ui| {
                for f in [30, 45, 60, 90, 120, 144] {
                    ui.selectable_value(&mut m.fps, f, format!("{f} fps"));
                }
            });
            ui.end_row();
            ui.label(tx!("Mbps máximos", "Max Mbps"));
            ui.add(egui::Slider::new(&mut m.mbps, 2..=80).suffix(" Mbps"));
            ui.end_row();
        });
        help(ui, tx!(
            "Más Mbps = imagen más nítida (Wi-Fi: 10-20, cable: 30-50). Más fps = más fluido, pero gasta más. Si la red va justa, Bridge;Gate baja un poco por debajo de esto para que no se corte.",
            "More Mbps = sharper picture (Wi-Fi: 10-20, cable: 30-50). More fps = smoother, but uses more. If the network struggles, Bridge;Gate goes a bit below this so it doesn't cut out."
        ));
    }
    if prof.manual_quality != before {
        let _ = profile::save_profile(prof);
    }
}

/// Calidad del vídeo de un juego al jugarlo en otro PC (P-11 y menú del juego remoto).
pub(super) fn quality_kind_picker(ui: &mut egui::Ui, prof: &mut profile::Profile, game: &str) {
    use crate::calidad::Kind;
    let cur = prof.game_quality.get(game).copied().unwrap_or_default();
    let auto = match crate::calidad::classify(game) {
        Kind::Competitive => tx!("competitivo", "competitive"),
        Kind::Calm => tx!("tranquilo", "calm"),
        _ => tx!("normal", "normal"),
    };
    let mut sel = cur;
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut sel, Kind::Auto, tx!("Automática ({auto})", "Automatic ({auto})"));
        ui.radio_value(&mut sel, Kind::Competitive, tx!("Competitivo", "Competitive")).on_hover_text(tx!("Más fps y menos retraso", "More fps, less delay"));
        ui.radio_value(&mut sel, Kind::Normal, tx!("Normal", "Normal"));
        ui.radio_value(&mut sel, Kind::Calm, tx!("Tranquilo", "Calm")).on_hover_text(tx!("Menos fps y mejor imagen", "Fewer fps, better picture"));
    });
    if sel != cur {
        if sel == Kind::Auto {
            prof.game_quality.remove(game);
        } else {
            prof.game_quality.insert(game.to_string(), sel);
        }
        let _ = profile::save_profile(prof);
    }
}


impl App {
    /// P-40 · Amigos del rediseño.
    pub(super) fn amigos_screen(&mut self, ui: &mut egui::Ui) {
        use p5::amigos::{Action, Device, Entry, Kind};
        use puente_proto::AccReq;
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let mut info = crate::account::info().unwrap_or_default();
        if info.friends.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
            let dev = |id: &str, label: &str, online: bool, status: &str| puente_proto::DeviceInfo { id: id.into(), label: label.into(), online, status: status.into(), ..Default::default() };
            info.friends = vec![
                puente_proto::FriendInfo { name: "Ana".into(), devices: vec![dev("a", "PC-Estudio", true, r#"{"game":"Iron Tide","players":2,"max":4}"#)] },
                puente_proto::FriendInfo { name: "Marcos".into(), devices: vec![dev("m", "PC-Marcos", true, "{}")] },
                puente_proto::FriendInfo { name: "Iris".into(), devices: vec![dev("i", "Portátil", false, "{}")] },
            ];
            info.requests_in = vec!["Kai".into()];
            info.groups = vec![("Los del finde".into(), vec!["Ana".into(), "Marcos".into()])];
        }
        let hist = profile::room_history();
        let invs = crate::account::invites();
        let friend_entry = |f: &puente_proto::FriendInfo| -> Entry {
            let low = f.name.to_lowercase();
            let mine: Vec<&profile::RoomRec> = hist.iter().filter(|r| r.players.iter().any(|p| p.to_lowercase() == low || p.to_lowercase().starts_with(&format!("{low}-")))).collect();
            let mut together = (mine.iter().map(|r| r.played_secs()).sum::<u64>(), mine.len());
            if together.1 == 0 && std::env::var_os("PUENTE_P5_MUESTRA").is_some() && f.name == "Ana" {
                together = (46 * 3600, 31);
            }
            let invite = invs.iter().find(|i| i.from.eq_ignore_ascii_case(&f.name)).map(|i| i.token.clone());
            let online = f.devices.iter().any(|d| d.online);
            let mut game = String::new();
            let mut badge = String::new();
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
            Entry { name: f.name.clone(), sub, badge, kind: Kind::Friend { online, game, devices, together, invite } }
        };
        let mut friends = info.friends.clone();
        friends.sort_by_key(|f| (!f.devices.iter().any(|d| d.online), f.name.to_lowercase()));
        let online: Vec<Entry> = friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).map(friend_entry).collect();
        let all: Vec<Entry> = friends.iter().map(friend_entry).collect();
        let mut reqs: Vec<Entry> = crate::account::invites()
            .into_iter()
            .map(|inv| Entry { name: inv.from.clone(), sub: t("te invita a jugar", "invites you to play"), badge: t("INVITACIÓN", "INVITE"), kind: Kind::Invite { token: inv.token.clone(), game: inv.join.game.clone(), pc: inv.join.pc.clone() } })
            .collect();
        reqs.extend(info.requests_in.iter().map(|r| Entry { name: r.clone(), sub: t("quiere ser tu amigo", "wants to be your friend"), badge: t("NUEVA", "NEW"), kind: Kind::Request }));
        reqs.extend(info.requests_out.iter().map(|r| Entry { name: r.clone(), sub: t("petición enviada", "request sent"), badge: String::new(), kind: Kind::Sent }));
        let groups: Vec<Entry> = info.groups.iter().map(|(g, m)| Entry { name: g.clone(), sub: m.join(" · "), badge: String::new(), kind: Kind::Group { members: m.clone() } }).collect();
        let blocked: Vec<Entry> = info.blocked.iter().map(|b| Entry { name: b.clone(), sub: t("bloqueado", "blocked"), badge: String::new(), kind: Kind::Blocked }).collect();
        let names: Vec<String> = info.friends.iter().map(|f| f.name.clone()).collect();
        // fotos y fondos de perfil de todos los que salen (menos los grupos)
        let (mut avatars, mut banners, mut shown) = (HashMap::new(), HashMap::new(), HashMap::new());
        let people: Vec<String> = [&online, &all, &reqs, &blocked].iter().flat_map(|v| v.iter().map(|e| e.name.clone())).collect();
        for u in people {
            let k = u.to_lowercase();
            if shown.contains_key(&k) || avatars.contains_key(&k) || banners.contains_key(&k) {
                continue;
            }
            if let Some(n) = crate::account::public_profile(&u).and_then(|p| p.json["name"].as_str().map(|s| s.trim().to_string())).filter(|n| !n.is_empty()) {
                shown.insert(k.clone(), n);
            }
            if let Some(t) = self.user_avatar_tex(&ctx, &u) {
                avatars.insert(k.clone(), t);
            }
            if let Some(t) = self.user_banner_tex(&ctx, &u) {
                banners.insert(k, t);
            }
        }
        let input = self.p5_prev == Screen::Friends && self.p5_sweep.is_none();
        let notices = self.notice_count();
        let mut add = std::mem::take(&mut self.f_friend);
        let mut group = std::mem::take(&mut self.f_group);
        let scr = self.p5_amigos.get_or_insert_with(|| Box::new(p5::amigos::Amigos::new(&ctx)));
        let data = p5::amigos::Data {
            tabs: [online, all, reqs, groups, blocked],
            friends: names,
            me: info.name.clone().unwrap_or_else(|| "JUGADOR".into()),
            notices,
            msg: crate::account::message(),
            add_name: &mut add,
            group_name: &mut group,
            avatars,
            banners,
            names: shown,
        };
        let act = scr.ui(ui, data, input);
        self.f_friend = add;
        self.f_group = group;
        let busy = matches!(self.conn, Conn::Connecting(_));
        match act {
            None => {}
            Some(Action::Back) => self.screen = Screen::Menu,
            Some(Action::Profile(u)) => self.open_profile(u),
            Some(Action::Exceptions(u)) => {
                self.person_from_profile = false;
                self.screen = Screen::Person(u);
            }
            Some(Action::Remove(u)) => crate::account::send(AccReq::FriendRemove { name: u }),
            Some(Action::Block(u)) => crate::account::send(AccReq::Block { name: u }),
            Some(Action::Unblock(u)) => crate::account::send(AccReq::Unblock { name: u }),
            Some(Action::Accept(u)) => crate::account::send(AccReq::FriendAdd { name: u }),
            Some(Action::Reject(u)) | Some(Action::Cancel(u)) => crate::account::send(AccReq::FriendRemove { name: u }),
            Some(Action::Join(tok)) => {
                if let Some(inv) = crate::account::invites().into_iter().find(|i| i.token == tok) {
                    if !busy {
                        crate::account::dismiss_invite(&tok);
                        self.join_guest(inv.join.clone(), crate::account::GuestVia::Invite(tok));
                    }
                }
            }
            Some(Action::Ignore(tok)) => crate::account::dismiss_invite(&tok),
            Some(Action::Wake(dev)) => crate::account::send(AccReq::Wake { device: dev, delay_secs: 0 }),
            Some(Action::Add) => {
                // (se pega «TU CÓDIGO · usuario» entero o solo el usuario)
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
}

/// ESTE PC en Compartir: gráfica, pantalla, red y desde cuándo está encendido (se mira una vez).
/// ESTE PC de Compartir en tres filas: GRÁFICA (gráfica · procesador), PANTALLA y RED (red · encendido).
fn pc_rows() -> Vec<(String, String)> {
    let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
    let v = pc_lines();
    let get = |es: &str, en: &str| v.iter().find(|(k, _)| k == es || k == en).map(|(_, x)| x.clone());
    let join = |a: Option<String>, b: Option<String>| {
        let s = [a, b].into_iter().flatten().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        if s.is_empty() { "—".to_string() } else { s }
    };
    let on = get("ENCENDIDO", "ON FOR").map(|x| if p5::en() { format!("ON FOR {x}") } else { x.replace("DESDE HACE ", "ENCENDIDO ") });
    vec![
        (t("GRÁFICA", "GRAPHICS"), join(get("GRÁFICA", "GRAPHICS"), get("PROCESADOR", "PROCESSOR"))),
        (t("PANTALLA", "SCREEN"), join(get("PANTALLA", "SCREEN"), None)),
        (t("RED", "NETWORK"), join(get("RED", "NETWORK"), on)),
    ]
}

fn pc_lines() -> Vec<(String, String)> {
    let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
    static CACHE: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    let (gpu, scr) = CACHE.get_or_init(|| {
        #[cfg(windows)]
        {
            if let Ok(m) = crate::win::capture::monitors() {
                let gpu = m.first().map(|x| x.gpu.replace("NVIDIA GeForce ", "").replace("AMD Radeon ", "RADEON ")).unwrap_or_default();
                let scr = m.iter().map(|x| format!("{}×{}", x.width, x.height)).collect::<Vec<_>>().join(" + ");
                return (gpu.to_uppercase(), scr);
            }
        }
        (String::new(), String::new())
    });
    let mut v = Vec::new();
    if !gpu.is_empty() {
        v.push((t("GRÁFICA", "GRAPHICS"), gpu.clone()));
    }
    #[cfg(windows)]
    {
        static CPU: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if let Some(c) = CPU.get_or_init(|| crate::win::library::reg_str(windows::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").map(|s| s.replace("(R)", "").replace("(TM)", "").replace(" CPU", "").split(" @").next().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase())) {
            v.push((t("PROCESADOR", "PROCESSOR"), c.clone()));
        }
    }
    if !scr.is_empty() {
        v.push((t("PANTALLA", "SCREEN"), scr.clone()));
    }
    v.push((t("RED", "NETWORK"), if crate::account::online() { t("EN LÍNEA", "ONLINE") } else { t("SIN CONEXIÓN", "OFFLINE") }));
    #[cfg(windows)]
    {
        let secs = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() } / 1000;
        let (h, m) = (secs / 3600, secs / 60 % 60);
        v.push((t("ENCENDIDO", "ON FOR"), if h > 0 { t(&format!("DESDE HACE {h} H {m:02}"), &format!("{h} H {m:02}")) } else { t(&format!("DESDE HACE {m} MIN"), &format!("{m} MIN")) }));
    }
    v
}
