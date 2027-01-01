//! Fase 6: Ajustes del rediseño. Cada pestaña se arma como filas de `p5::form`; lo más complejo
//! (calidad manual, reglas de la sala, PIN, encendido a distancia, preguntas frecuentes) sigue en la
//! vista clásica con «Más opciones…».

use super::*;
use p5::form::{Ev, Row};
use puente_proto::AccReq;

pub(super) const Q_RES: &[u32] = &[0, 1440, 1080, 900, 720, 540];
pub(super) const Q_FPS: &[u32] = &[30, 45, 60, 90, 120, 144];
pub(super) const Q_MBPS: &[u32] = &[5, 10, 15, 20, 30, 40, 50, 60, 80];
const SV_RES: &[u32] = &[540, 720, 900, 0];
const SV_FPS: &[u32] = &[30, 45, 60];
const SV_MBPS: &[u32] = &[2, 4, 6, 8, 10, 15, 20];
const RR_SPEC: &[u8] = &[0, 1, 2, 4, 6, 8, 12, 16];

/// Valor de serie de un ajuste (posición en sus opciones, o 0/1), si volver a él es solo cambiarlo.
fn de_serie(k: &str) -> Option<usize> {
    let p = profile::Profile::default();
    let q = profile::ManualQuality::default();
    let near = |opts: &[u32], v: u32| opts.iter().enumerate().min_by_key(|(_, o)| (**o as i64 - v as i64).abs()).map(|(i, _)| i);
    let pct = |v: u8| near(&[0, 20, 40, 60, 80, 100], v as u32);
    let si = |v: bool| Some(v as usize);
    match k {
        "lock" => si(p.lock_on_open),
        "theme" => Some(0),
        "sfx_vol" => pct(p.sfx_vol),
        "sfx_ui" => pct(p.sfx_ui),
        "sfx" => si(!p.sfx_off),
        "sfx_nav" => Some(p.sfx_nav as usize),
        "sfx_hover" => si(!p.sfx_hover_off),
        "sfx_not" => si(!p.sfx_notices_off),
        "countdown" => near(&[0, 3, 5, 10, 15, 30], p.connect_countdown),
        "cd_end" => si(!p.countdown_connect),
        "q_mode" => si(p.manual_quality.is_some()),
        "q_res" => Q_RES.iter().position(|h| *h == q.height),
        "q_fps" => near(Q_FPS, q.fps),
        "q_mbps" => near(Q_MBPS, q.mbps),
        "auto_q" => si(p.auto_quality),
        "nitidez" => si(p.nitidez),
        "battery" => si(p.battery_saver),
        "sv_res" => SV_RES.iter().position(|h| *h == p.saver.height),
        "sv_fps" => near(SV_FPS, p.saver.fps),
        "sv_mbps" => near(SV_MBPS, p.saver.mbps),
        "stats" => si(p.stats_overlay),
        "chat" => si(p.chat_overlay),
        "role" => si(p.role_badge),
        "privacy" => si(p.privacy_screen),
        "mute" => si(p.mute_remote),
        "rr_max" => Some(p.room_max as usize - 1),
        "rr_appr" => Some(match p.room_approval { 2 => 1, 0 => 2, _ => 0 }),
        "rr_own" => si(p.own_pcs_direct),
        "rr_spec" => RR_SPEC.iter().position(|n| *n >= p.room_spectators),
        "rr_launch" => si(p.room_guests_launch),
        "rr_inv" => si(p.room_others_invite),
        "wk_on" => si(p.wake_on),
        "wk_fr" => si(p.wake_friends),
        _ if k.starts_with("gq:") => Some(0),
        _ if k.starts_with("nt:") => si(!p.notif_off.iter().any(|x| x == &k[3..])),
        _ => None,
    }
}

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
                add("", Row::Group(t("ASPECTO", "LOOK")));
                let th = match self.prof.theme.as_str() { "oscuro" => 1, "claro" => 2, _ => 0 };
                let tema = p5::tema::name_of(&self.prof.p5_tema, p5::en());
                add("colores", Row::Button { title: t("Colores", "Colours"), help: t("Un tema de color para toda la app, o los colores que tú quieras.", "A colour theme for the whole app, or any colours you like."), label: tema.to_string() });
                add("theme", Row::Chips { title: t("Tema de las pantallas clásicas", "Classic screens theme"), help: t("Solo cambia las pantallas de la vista clásica.", "Only changes the classic-view screens."), opts: vec![t("COMO WINDOWS", "LIKE WINDOWS"), t("OSCURO", "DARK"), t("CLARO", "LIGHT")], cur: th });
                add("lang", Row::Chips { title: t("Idioma", "Language"), help: String::new(), opts: vec!["ESPAÑOL".into(), "ENGLISH".into()], cur: (self.prof.lang == "en") as usize });
                add("", Row::Group(t("SONIDO", "SOUND")));
                let pct = [0u8, 20, 40, 60, 80, 100];
                let near = |v: u8| pct.iter().enumerate().min_by_key(|(_, p)| (**p as i16 - v as i16).abs()).map(|(i, _)| i).unwrap_or(3);
                add("sfx_vol", Row::Chips { title: t("Volumen general", "Overall volume"), help: t("Todos los sonidos de Bridge;Gate (no el del juego).", "Every Bridge;Gate sound (not the game's)."), opts: pct.iter().map(|p| format!("{p} %")).collect(), cur: near(self.prof.sfx_vol) });
                add("sfx", Row::Switch { title: t("Sonidos de la interfaz", "Interface sounds"), help: t("Los efectos al moverte por los menús (también F9).", "The effects when moving through menus (also F9)."), on: p5::sfx::on() });
                if p5::sfx::on() {
                    add("sfx_ui", Row::Chips { title: t("Volumen de la interfaz", "Interface volume"), help: t("Respecto al volumen general.", "Relative to the overall volume."), opts: pct.iter().map(|p| format!("{p} %")).collect(), cur: near(self.prof.sfx_ui) });
                    add("sfx_nav", Row::Chips { title: t("Sonido al navegar", "Navigation sound"), help: t("El que suena al moverte entre opciones y pestañas.", "The one you hear when moving between options and tabs."), opts: vec![t("SUAVE", "SOFT"), t("GRAVE", "LOW"), t("ORIGINAL", "ORIGINAL")], cur: self.prof.sfx_nav.min(2) as usize });
                    add("sfx_hover", Row::Switch { title: t("Sonar al pasar el ratón", "Sound on mouse hover"), help: t("Un toque al pasar por encima de algo que se puede pulsar.", "A tick when hovering something you can click."), on: !self.prof.sfx_hover_off });
                }
                add("sfx_not", Row::Switch { title: t("Sonidos de avisos y mensajes", "Notice and message sounds"), help: t("Avisos, mensajes del chat, medallas y subidas de nivel.", "Notices, chat messages, medals and level-ups."), on: !self.prof.sfx_notices_off });
                add("sfx_test", Row::Button { title: t("Probar el sonido", "Test the sound"), help: t("Suena un efecto con el volumen elegido.", "Plays an effect at the chosen volume."), label: t("PROBAR", "TEST") });
            }
            2 => {
                add("", Row::Group(t("AL CONECTAR", "WHEN CONNECTING")));
                let secs = [0u32, 3, 5, 10, 15, 30];
                let cur = secs.iter().position(|s| *s >= self.prof.connect_countdown).unwrap_or(5);
                add("countdown", Row::Chips { title: t("Cuenta atrás antes de conectar", "Countdown before connecting"), help: t("Sale un aviso con «Aceptar» y «Cancelar». 0 = conectar enseguida.", "A notice shows «Accept» and «Cancel». 0 = connect right away."), opts: secs.iter().map(|s| format!("{s} S")).collect(), cur });
                if self.prof.connect_countdown > 0 {
                    add("cd_end", Row::Chips { title: t("Si se acaba el tiempo", "When time runs out"), help: String::new(), opts: vec![t("CONECTAR", "CONNECT"), t("CANCELAR", "CANCEL")], cur: (!self.prof.countdown_connect) as usize });
                }
                add("", Row::Group(t("CALIDAD DEL VÍDEO", "VIDEO QUALITY")));
                let near = |opts: &[u32], v: u32| opts.iter().enumerate().min_by_key(|(_, o)| (**o as i64 - v as i64).abs()).map(|(i, _)| i).unwrap_or(0);
                add("q_mode", Row::Chips { title: t("Calidad", "Quality"), help: t("Vale para todos tus PCs y juegos. Un PC con su propia calidad (abajo) manda sobre esto.", "Applies to all your PCs and games. A PC with its own quality (below) takes priority."), opts: vec![t("AUTOMÁTICA", "AUTOMATIC"), t("A MANO", "MANUAL")], cur: self.prof.manual_quality.is_some() as usize });
                if let Some(m) = self.prof.manual_quality {
                    add("q_res", Row::Chips { title: t("Resolución", "Resolution"), help: String::new(), opts: Q_RES.iter().map(|h| if *h == 0 { t("LA MÁXIMA", "HIGHEST") } else { format!("{h}P") }).collect(), cur: Q_RES.iter().position(|h| *h == m.height).unwrap_or(0) });
                    add("q_fps", Row::Chips { title: t("Fotogramas", "Frame rate"), help: String::new(), opts: Q_FPS.iter().map(|f| format!("{f} FPS")).collect(), cur: near(Q_FPS, m.fps) });
                    add("q_mbps", Row::Chips { title: t("Mbps máximos", "Max Mbps"), help: t("Más Mbps = imagen más nítida (Wi-Fi: 10-20, cable: 30-50). Si la red va justa, baja un poco por debajo de esto.", "More Mbps = sharper picture (Wi-Fi: 10-20, cable: 30-50). If the network struggles, it goes a bit below this."), opts: Q_MBPS.iter().map(|f| format!("{f} MBPS")).collect(), cur: near(Q_MBPS, m.mbps) });
                } else {
                    add("auto_q", Row::Switch { title: t("Ajustar la calidad según el juego", "Adjust quality to the game"), help: t("Competitivos: más fps y menos retraso. Tranquilos: mejor imagen.", "Competitive: more fps, less delay. Calm: better picture."), on: self.prof.auto_quality });
                    if self.prof.auto_quality && !self.prof.game_quality.is_empty() {
                        let mut names: Vec<String> = self.prof.game_quality.keys().cloned().collect();
                        names.sort();
                        add("", Row::Group(t("JUEGOS CON SU PROPIA CALIDAD", "GAMES WITH THEIR OWN QUALITY")));
                        for n in names {
                            use crate::calidad::Kind;
                            let auto = match crate::calidad::classify(&n) { Kind::Competitive => t("COMPETITIVO", "COMPETITIVE"), Kind::Calm => t("TRANQUILO", "CALM"), _ => t("NORMAL", "NORMAL") };
                            let cur = match self.prof.game_quality.get(&n).copied().unwrap_or_default() { Kind::Competitive => 1, Kind::Normal => 2, Kind::Calm => 3, _ => 0 };
                            add(&format!("gq:{n}"), Row::Chips { title: n.clone(), help: String::new(), opts: vec![format!("AUTO ({auto})"), t("COMPETITIVO", "COMPETITIVE"), "NORMAL".into(), t("TRANQUILO", "CALM")], cur });
                        }
                    }
                }
                // (solo el cliente de Windows sabe hacerlo)
                if cfg!(windows) || std::env::var_os("PUENTE_P5_MUESTRA").is_some() {
                    add("nitidez", Row::Switch { title: t("Más nitidez con poca red (en pruebas)", "Sharper picture on slow networks (testing)"), help: t("Si la red va justa, la imagen de otro PC se ve más definida. Se aplica la próxima vez que te conectes; los dos PCs necesitan la última versión.", "When the network struggles, the picture from another PC looks sharper. Applies the next time you connect; both PCs need the latest version."), on: self.prof.nitidez });
                }
                add("battery", Row::Switch { title: t("Ahorro con batería", "Battery saver"), help: t("Si el portátil está desenchufado, baja la calidad para que la batería dure más. Al enchufarlo vuelve sola.", "When the laptop is unplugged, quality drops so the battery lasts longer. It goes back when plugged in."), on: self.prof.battery_saver });
                if self.prof.battery_saver {
                    let sv = self.prof.saver;
                    add("sv_res", Row::Chips { title: t("Con batería, resolución máxima", "On battery, max resolution"), help: String::new(), opts: SV_RES.iter().map(|h| if *h == 0 { t("NORMAL", "NORMAL") } else { format!("{h}P") }).collect(), cur: SV_RES.iter().position(|h| *h == sv.height).unwrap_or(1) });
                    add("sv_fps", Row::Chips { title: t("Con batería, fotogramas", "On battery, frame rate"), help: String::new(), opts: SV_FPS.iter().map(|f| format!("{f} FPS")).collect(), cur: near(SV_FPS, sv.fps) });
                    add("sv_mbps", Row::Chips { title: t("Con batería, Mbps", "On battery, Mbps"), help: String::new(), opts: SV_MBPS.iter().map(|f| format!("{f} MBPS")).collect(), cur: near(SV_MBPS, sv.mbps) });
                }
                let pcs: Vec<_> = crate::account::my_pcs().into_iter().filter(|p| profile::pc_quality(&self.prof, &p.id).preset != 0).collect();
                if !pcs.is_empty() {
                    add("", Row::Group(t("PCS CON SU PROPIA CALIDAD", "PCS WITH THEIR OWN QUALITY")));
                    for pc in &pcs {
                        let q = profile::pc_quality(&self.prof, &pc.id);
                        add(&format!("pcq:{}", pc.id), Row::Button { title: pc.label.clone(), help: super::pantallas::pc_preset_name(q.preset), label: t("CAMBIAR", "CHANGE") });
                        add(&format!("pcr:{}", pc.id), Row::Button { title: t("Volver a la calidad de Ajustes", "Back to the Settings quality"), help: String::new(), label: t("COMO EN AJUSTES", "LIKE SETTINGS") });
                    }
                }
                add("", Row::Group(t("SOBRE EL VÍDEO", "OVER THE VIDEO")));
                add("stats", Row::Switch { title: t("Estadísticas encima del vídeo", "Stats over the video"), help: t("Retraso, fps, Mbps y pérdida en una esquina.", "Delay, fps, Mbps and loss in a corner."), on: backend::stats_overlay_saved(&self.prof) });
                add("chat", Row::Switch { title: t("Chat de la sala sobre el vídeo", "Room chat over the video"), help: t("Los mensajes aparecen unos segundos sin abrir el menú.", "Messages show up for a few seconds without opening the menu."), on: self.prof.chat_overlay });
                add("role", Row::Switch { title: t("Mostrar mi papel en la sala", "Show my role in the room"), help: t("«J2», «Espectador», «Tienes el teclado»… en una esquina.", "«P2», «Spectator», «You have the keyboard»… in a corner."), on: self.prof.role_badge });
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
                if backend::service_enabled() {
                    add("", Row::Group(t("DESBLOQUEAR ESTE PC", "UNLOCK THIS PC")));
                    if backend::has_unlock_pin() {
                        add("pin_del", Row::Button { title: t("PIN de Windows guardado", "Windows PIN saved"), help: t("Al abrir un juego desde otro PC, este se desbloquea solo (y se vuelve a bloquear al salir).", "Opening a game from another PC unlocks this one (and it locks again afterwards)."), label: t("BORRAR PIN", "DELETE PIN") });
                    } else {
                        add("pin", Row::Password { title: t("PIN o contraseña de Windows", "Windows PIN or password"), help: t("Para desbloquearlo solo. Se guarda cifrado en este PC. Enter para guardar.", "To unlock it by itself. Stored encrypted on this PC. Enter to save."), value: self.pin_input.clone() });
                    }
                }
                add("", Row::Group(t("REGLAS DE LA SALA (POR DEFECTO)", "ROOM RULES (DEFAULT)")));
                add("rr_max", Row::Chips { title: t("Jugadores a la vez como máximo", "Max players at once"), help: t("Lo mismo que «Plazas de jugador» en Compartir. El admin puede cambiarlo desde la sala.", "Same as «Player seats» in Share. The admin can change it from the room."), opts: (1..=8).map(|n| n.to_string()).collect(), cur: (self.prof.room_max.clamp(1, 8) - 1) as usize });
                add("rr_appr", Row::Chips { title: t("Quién deja entrar en la sala", "Who lets people into the room"), help: String::new(), opts: vec![t("EL ADMIN", "THE ADMIN"), t("YO", "ME"), t("ENTRAN SIN PEDIR", "THEY JOIN DIRECTLY")], cur: match self.prof.room_approval { 2 => 1, 0 => 2, _ => 0 } });
                add("rr_own", Row::Switch { title: t("Mis otros PCs entran sin pedir permiso", "My other PCs join without asking"), help: String::new(), on: self.prof.own_pcs_direct });
                add("rr_spec", Row::Chips { title: t("Espectadores como máximo", "Max spectators"), help: String::new(), opts: RR_SPEC.iter().map(|n| n.to_string()).collect(), cur: RR_SPEC.iter().position(|n| *n >= self.prof.room_spectators).unwrap_or(RR_SPEC.len() - 1) });
                add("rr_launch", Row::Switch { title: t("Los demás pueden abrir y cambiar de juego", "Others can open and change games"), help: String::new(), on: self.prof.room_guests_launch });
                add("rr_inv", Row::Switch { title: t("Los demás pueden invitar", "Others can invite"), help: t("Si no, solo invita el admin.", "Otherwise only the admin invites."), on: self.prof.room_others_invite });
                let w = backend::wake_state();
                add("", Row::Group(t("ENCENDIDO A DISTANCIA", "REMOTE POWER-ON")));
                if w.shutdown_pending {
                    add("wk_cancel", Row::Button { title: t("Este PC se apagará en menos de 1 minuto", "This PC will shut down in under a minute"), help: t("Se encendió a distancia y ya no hay nadie.", "It was turned on remotely and nobody is using it."), label: t("CANCELAR APAGADO", "CANCEL SHUTDOWN") });
                }
                match w.test {
                    Some(true) => add("", Row::Info { title: t("Prueba de encendido", "Power-on test"), value: t("HA FUNCIONADO", "IT WORKED") }),
                    Some(false) => add("", Row::Info { title: t("Prueba de encendido", "Power-on test"), value: t("NO SE ENCENDIÓ", "IT DIDN'T TURN ON") }),
                    None => {}
                }
                add("wk_on", Row::Switch { title: t("Permitir encender este PC a distancia", "Allow turning this PC on remotely"), help: t("Desde tus PCs, aunque esté apagado. Si se enciende así, se apaga solo al acabar.", "From your PCs, even when it's off. If it's turned on that way, it shuts down by itself afterwards."), on: self.prof.wake_on });
                if self.prof.wake_on {
                    add("wk_fr", Row::Switch { title: t("Mis amigos también pueden encenderlo", "My friends can turn it on too"), help: String::new(), on: self.prof.wake_friends });
                    if !always {
                        add("", Row::Info { title: t("Activa «Estar siempre disponible»", "Turn on «Always available»"), value: t("SIN ÉL NO HABRÁ BRIDGE;GATE AL ENCENDER", "WITHOUT IT THERE'S NO BRIDGE;GATE AFTER BOOT") });
                    }
                    if w.analyzing {
                        add("", Row::Info { title: t("Analizando la placa, la red y el router…", "Analyzing the motherboard, network and router…"), value: String::new() });
                        ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    }
                    if let Some(r) = &w.report {
                        for (ok, line) in backend::wake_verdict(r) {
                            add("", Row::Info { title: line, value: match ok { Some(true) => "OK".into(), Some(false) => t("FALLO", "FAIL"), None => "—".into() } });
                        }
                        add("wk_copy", Row::Button { title: t("Copiar el análisis", "Copy the analysis"), help: String::new(), label: t("COPIAR", "COPY") });
                    }
                    add("wk_prep", Row::Button { title: t("Preparar este PC", "Set up this PC"), help: t("Pide permiso de administrador: activa el encendido por red en la tarjeta (la red se corta un segundo).", "Asks for admin permission: enables wake-on-LAN on the network card (the network drops for a second)."), label: t("PREPARAR", "SET UP") });
                    add("wk_ref", Row::Button { title: t("Analizar de nuevo", "Analyze again"), help: String::new(), label: t("ANALIZAR", "ANALYZE") });
                    add("wk_test", Row::Button { title: t("Probar el encendido", "Test power-on"), help: t("Apaga este PC ahora y el servidor intenta encenderlo a los 90 s. Guarda lo que tengas abierto.", "Shuts this PC down now and the server tries to turn it on after 90 s. Save your work."), label: if self.wake_test_armed { t("SÍ, APAGAR Y PROBAR", "YES, SHUT DOWN AND TEST") } else { t("PROBAR", "TEST") } });
                }
            }
            4 => {
                use crate::atajos::{ACTIONS, GROUPS};
                let map = crate::atajos::effective(&self.prof.shortcuts);
                for (gi, (g_es, g_en)) in GROUPS.iter().enumerate() {
                    add("", Row::Group(if p5::en() { g_en.to_uppercase() } else { g_es.to_uppercase() }));
                    for (k, ..) in ACTIONS.iter().filter(|a| a.1 == gi) {
                        let cur = map.iter().find(|x| x.0 == *k).and_then(|x| x.1);
                        let label = if self.sc_wait == Some(*k) { t("PULSA LA COMBINACIÓN…", "PRESS THE COMBINATION…") } else { cur.map(|c| c.label(p5::en()).to_uppercase()).unwrap_or_else(|| t("SIN ASIGNAR", "NOT ASSIGNED")) };
                        add(&format!("sc:{k}"), Row::Button { title: crate::atajos::name(k, p5::en()), help: String::new(), label });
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
                add("diag", Row::Button { title: t("Comprobar que todo va bien", "Check that everything works"), help: t("Revisa pantalla, gráfica, sonido, red y servidor. El resultado también llega al soporte.", "Checks screen, graphics, sound, network and server. The result also reaches support."), label: t("COMPROBAR", "CHECK") });
                if let Some(out) = self.diag_out.lock().unwrap().clone() {
                    for line in out.lines().filter(|l| !l.trim().is_empty()) {
                        let (v, txt) = if let Some(r) = line.strip_prefix("FALLO") { (t("FALLO", "FAIL"), r) } else if let Some(r) = line.strip_prefix("OK") { ("OK".to_string(), r) } else { (String::new(), line) };
                        add("", Row::Info { title: txt.trim_start_matches([':', ' ', '-']).to_string(), value: v });
                    }
                }
                add("", Row::Group(t("SI ALGO VA MAL", "IF SOMETHING GOES WRONG")));
                for (a, b) in [
                    (t("No se ve nada", "Nothing is shown"), t("Si estás viendo el escritorio, puede que ese PC no te haya dado permiso. Abre un juego desde la lista.", "If you're viewing the desktop, that PC may not have given you permission. Open a game from the list.")),
                    (t("Va a tirones", "It stutters"), t("Abre las estadísticas (Ctrl+Mayús+I). Si la pérdida está alta, acércate al router o usa cable; en la ficha del PC puedes bajar la calidad.", "Open the stats (Ctrl+Shift+I). If loss is high, get closer to the router or use a cable; you can lower the quality in the PC's page.")),
                    (t("No se oye", "No sound"), t("En ese PC, desactiva «Silenciar mis altavoces» (Ajustes › Compartir).", "On that PC, turn off «Mute my speakers» (Settings › Share).")),
                    (t("No encuentra mi juego", "My game isn't found"), t("Biblioteca › «+ Añadir juego» y elige su .exe.", "Library › «+ Add game» and pick its .exe.")),
                ] {
                    add("", Row::Note { title: a, help: b });
                }
                add("", Row::Group(t("CONCEPTOS", "CONCEPTS")));
                for (a, b) in [
                    (t("Sala y partida", "Room and session"), t("La sala es el sitio donde os juntáis: plazas, código y chat. La partida es el rato que juegas, solo o con gente.", "The room is where you get together: seats, code and chat. The session is the time you play, alone or with others.")),
                    (t("Jugar en otro PC", "Play on another PC"), t("Usas los juegos de otro de tus PCs desde este: el juego corre allí y lo ves y controlas aquí.", "You use another of your PCs' games from this one: the game runs there and you see and control it here.")),
                    (t("Compartir este PC", "Share this PC"), t("Dejas que tus otros PCs y tus amigos con permiso jueguen en este.", "You let your other PCs and friends with permission play on this one.")),
                    (t("J1, J2, J3, J4", "P1, P2, P3, P4"), t("El número de jugador dentro del juego. J1 es el dueño del PC; los que se unen son J2, J3…", "The player number inside the game. P1 is the PC's owner; those who join are P2, P3…")),
                    (t("Admin", "Admin"), t("Quien manda en la sala: deja entrar, da el teclado, cambia las reglas. Por defecto, el dueño.", "Who's in charge of the room: lets people in, gives the keyboard, changes the rules. By default, the owner.")),
                    (t("Tener el teclado", "Having the keyboard"), t("Solo una persona controla el teclado y el ratón a la vez; los demás juegan con mando (su teclado hace de mando).", "Only one person controls the keyboard and mouse at a time; the others play with a controller (their keyboard acts as one).")),
                    (t("Espectador", "Spectator"), t("Ve la partida pero no juega.", "Watches the game but doesn't play.")),
                    (t("Solo el juego / escritorio", "Game only / desktop"), t("Normalmente solo se ve el juego. Ver el escritorio completo necesita permiso del dueño.", "Normally only the game is shown. Seeing the full desktop needs the owner's permission.")),
                    (t("Pantalla virtual", "Virtual display"), t("Una pantalla invisible con la resolución del PC desde el que juegas: el juego se ve bien aunque los monitores sean distintos o estén apagados.", "An invisible screen with the resolution of the PC you play from: the game looks right even if the monitors differ or are off.")),
                ] {
                    add("", Row::Note { title: a, help: b });
                }
                add("", Row::Group(t("VERSIÓN", "VERSION")));
                add("", Row::Info { title: t("Versión", "Version"), value: crate::update::version_text() });
                if backend::offer_install() {
                    add("install", Row::Button { title: t("Instalar Bridge;Gate en este PC", "Install Bridge;Gate on this PC"), help: t("Menú Inicio, escritorio y actualizaciones automáticas.", "Start menu, desktop and automatic updates."), label: t("INSTALAR", "INSTALL") });
                } else {
                    add("uninstall", Row::Button { title: t("Desinstalar Bridge;Gate", "Uninstall Bridge;Gate"), help: t("Se actualiza solo; esto lo quita de este PC.", "It updates by itself; this removes it from this PC."), label: t("DESINSTALAR…", "UNINSTALL…") });
                }
                if crate::account::is_admin() {
                    add("", Row::Group(t("SOLO ADMIN", "ADMIN ONLY")));
                    add("adm_tk", Row::Button { title: t("Soporte: los tickets de todos", "Support: everyone's tickets"), help: t("Responder, cerrar o enviar a Claude.", "Answer, close or send to Claude."), label: t("ABRIR", "OPEN") });
                    add("adm_diag", Row::Switch { title: t("Modo diagnóstico", "Diagnostic mode"), help: t("Graba medio segundo de pantalla al abrir y cerrar el overlay; va con los registros.", "Records half a second of screen when opening and closing the overlay; goes with the logs."), on: !self.prof.diag_off });
                    let st = backend::overlay_test_state();
                    add("adm_ov", Row::Button { title: t("Probar el overlay en este PC", "Test the overlay on this PC"), help: if st.is_empty() { t("1-2 minutos: abre un juego de prueba y el overlay varias veces. No toques nada mientras.", "1-2 minutes: opens a test game and the overlay several times. Don't touch anything meanwhile.") } else { st.clone() }, label: if st.starts_with("probando") { t("PROBANDO…", "TESTING…") } else { t("PROBAR", "TEST") } });
                    if st.starts_with("probando") {
                        ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    }
                }
            }
        }
        let serie: Vec<Option<usize>> = keys.iter().map(|k| de_serie(k)).collect();
        if let Some(i) = self.p5_ajustes.as_ref().map(|a| a.mira(tab)) {
            if let Some(k) = keys.get(i).and_then(|k| k.strip_prefix("sc:")) {
                extra = crate::atajos::effective(&self.prof.shortcuts).iter().find(|x| x.0 == k).and_then(|x| x.1).map(|c| c.label(p5::en())).unwrap_or_default();
            }
        }
        let data = p5::ajustes::Data { tab, user, notices: self.notice_count(), msg: if !self.msg.is_empty() && tab == 4 { Some((self.msg.clone(), false)) } else { crate::account::message() }, atajo: &extra, tema: &self.prof.p5_tema, keys: &keys, serie: &serie, capturing: self.sc_wait.is_some() };
        let scr = self.p5_ajustes.get_or_insert_with(|| Box::new(p5::ajustes::Ajustes::new(&ctx)));
        let (act, mut ev) = scr.ui(ui, &data, &mut rows, input && self.p5_tema_sel.is_none());
        // R: el valor de serie, como si se hubiera elegido en la fila
        if let (Some(p5::ajustes::Action::Reset(i)), None) = (&act, &ev) {
            if let Some(s) = serie.get(*i).copied().flatten() {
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
        }
        if self.sc_wait.is_some() {
            ctx.request_repaint();
        }
        let mut save = false;
        if let Some((i, e)) = ev {
            let key = keys[i].clone();
            match (&rows[i], key.as_str()) {
                (Row::Password { value, .. }, "pw") if e != Ev::Pressed => self.f_pw = value.clone(),
                (Row::Password { value, .. }, "pw2") if e != Ev::Pressed => self.f_pw2 = value.clone(),
                (_, "pw_ok" | "pw" | "pw2") if e == Ev::Pressed => {
                    if self.f_pw.chars().count() >= 4 && self.f_pw == self.f_pw2 {
                        crate::account::send(AccReq::ChangePassword { password: self.f_pw.clone() });
                        self.f_pw.clear();
                        self.f_pw2.clear();
                        p5::sfx::play("confirmar");
                    } else if key == "pw_ok" {
                        crate::account::set_message(&t("Las contraseñas no coinciden o son cortas.", "Passwords don't match or are too short."), true);
                    }
                }
                (Row::Switch { on, .. }, "lock") => {
                    self.prof.lock_on_open = *on;
                    save = true;
                }
                (_, "colores") if e == Ev::Pressed => {
                    self.p5_tema_sel = Some(p5::tema::Selector::new(&self.prof.p5_tema));
                    self.p5_tema_vista = 0;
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
                (Row::Chips { cur, .. }, "sfx_vol") => {
                    self.prof.sfx_vol = [0, 20, 40, 60, 80, 100][*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "sfx_ui") => {
                    self.prof.sfx_ui = [0, 20, 40, 60, 80, 100][*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "sfx_nav") => {
                    self.prof.sfx_nav = *cur as u8;
                    p5::sfx::apply(self.prof.sfx_vol as f32 / 100.0, self.prof.sfx_ui as f32 / 100.0, !self.prof.sfx_hover_off, !self.prof.sfx_notices_off, self.prof.sfx_nav);
                    p5::sfx::play("mover");
                    save = true;
                }
                (Row::Switch { on, .. }, "sfx_hover") => {
                    self.prof.sfx_hover_off = !*on;
                    save = true;
                }
                (Row::Switch { on, .. }, "sfx_not") => {
                    self.prof.sfx_notices_off = !*on;
                    save = true;
                }
                (_, "sfx_test") if e == Ev::Pressed => {
                    p5::sfx::apply(self.prof.sfx_vol as f32 / 100.0, self.prof.sfx_ui as f32 / 100.0, !self.prof.sfx_hover_off, !self.prof.sfx_notices_off, self.prof.sfx_nav);
                    p5::sfx::test();
                }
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
                (Row::Chips { cur, .. }, "q_mode") => {
                    self.prof.manual_quality = (*cur == 1).then(profile::ManualQuality::default);
                    save = true;
                }
                (Row::Chips { cur, .. }, "q_res") => {
                    if let Some(m) = self.prof.manual_quality.as_mut() {
                        m.height = Q_RES[*cur];
                    }
                    save = true;
                }
                (Row::Chips { cur, .. }, "q_fps") => {
                    if let Some(m) = self.prof.manual_quality.as_mut() {
                        m.fps = Q_FPS[*cur];
                    }
                    save = true;
                }
                (Row::Chips { cur, .. }, "q_mbps") => {
                    if let Some(m) = self.prof.manual_quality.as_mut() {
                        m.mbps = Q_MBPS[*cur];
                    }
                    save = true;
                }
                (Row::Chips { cur, .. }, k) if k.starts_with("gq:") => {
                    use crate::calidad::Kind;
                    let n = k[3..].to_string();
                    match *cur {
                        1 => self.prof.game_quality.insert(n, Kind::Competitive),
                        2 => self.prof.game_quality.insert(n, Kind::Normal),
                        3 => self.prof.game_quality.insert(n, Kind::Calm),
                        _ => self.prof.game_quality.insert(n, Kind::Auto),
                    };
                    save = true;
                }
                (Row::Chips { cur, .. }, "sv_res") => {
                    self.prof.saver.height = SV_RES[*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "sv_fps") => {
                    self.prof.saver.fps = SV_FPS[*cur];
                    save = true;
                }
                (Row::Chips { cur, .. }, "sv_mbps") => {
                    self.prof.saver.mbps = SV_MBPS[*cur];
                    save = true;
                }
                (_, k) if k.starts_with("pcq:") => self.screen = Screen::PcCfg(k[4..].to_string()),
                (_, k) if k.starts_with("pcr:") => {
                    self.prof.pc_quality.remove(&k[4..]);
                    save = true;
                }
                (Row::Switch { on, .. }, "nitidez") => {
                    self.prof.nitidez = *on;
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
                (Row::Password { value, .. }, "pin") => {
                    self.pin_input = value.clone();
                    if e == Ev::Pressed && !self.pin_input.is_empty() {
                        backend::set_unlock_pin(Some(&self.pin_input));
                        self.pin_input.clear();
                    }
                }
                (_, "pin_del") => backend::set_unlock_pin(None),
                (Row::Chips { cur, .. }, "rr_max") => {
                    self.prof.room_max = *cur as u8 + 1;
                    save = true;
                }
                (Row::Chips { cur, .. }, "rr_appr") => {
                    self.prof.room_approval = [1, 2, 0][*cur];
                    save = true;
                }
                (Row::Switch { on, .. }, "rr_own") => {
                    self.prof.own_pcs_direct = *on;
                    save = true;
                }
                (Row::Chips { cur, .. }, "rr_spec") => {
                    self.prof.room_spectators = RR_SPEC[*cur];
                    save = true;
                }
                (Row::Switch { on, .. }, "rr_launch") => {
                    self.prof.room_guests_launch = *on;
                    save = true;
                }
                (Row::Switch { on, .. }, "rr_inv") => {
                    self.prof.room_others_invite = *on;
                    save = true;
                }
                (_, "wk_cancel") => backend::wake_cancel_shutdown(),
                (Row::Switch { on, .. }, "wk_on") => {
                    self.prof.wake_on = *on;
                    save = true;
                    let _ = profile::save_profile(&self.prof);
                    backend::wake_refresh();
                }
                (Row::Switch { on, .. }, "wk_fr") => {
                    self.prof.wake_friends = *on;
                    let _ = profile::save_profile(&self.prof);
                    backend::wake_refresh();
                }
                (_, "wk_copy") => {
                    if let Some(r) = &backend::wake_state().report {
                        let lines: Vec<String> = backend::wake_verdict(r).iter().map(|(ok, l)| format!("{} {l}", match ok { Some(true) => "OK", Some(false) => "FALLO", None => "-" })).collect();
                        ctx.copy_text(lines.join("\n"));
                    }
                }
                (_, "wk_prep") => backend::wake_prepare(),
                (_, "wk_ref") => backend::wake_refresh(),
                (_, "wk_test") => {
                    if self.wake_test_armed {
                        backend::wake_test();
                    }
                    self.wake_test_armed = !self.wake_test_armed;
                }
                (_, "diag") => {
                    let out = self.diag_out.clone();
                    *out.lock().unwrap() = Some(t("Comprobando…", "Checking…"));
                    std::thread::spawn(move || {
                        #[cfg(windows)]
                        let r = crate::win::diag::run();
                        #[cfg(not(windows))]
                        let r = String::from("solo en Windows");
                        *out.lock().unwrap() = Some(r);
                    });
                }
                (_, "install") => match backend::install() {
                    Ok(()) => std::process::exit(0),
                    Err(e) => self.msg = t(&format!("No se pudo instalar: {e:#}"), &format!("Couldn't install: {e:#}")),
                },
                (_, "uninstall") => {
                    if let Ok(exe) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe).arg("--desinstalar").spawn();
                    }
                }
                (_, "adm_tk") => {
                    self.p5_tickets_open = true;
                    self.p5_tickets_admin = true;
                    crate::account::ticket_admin("list", "", "");
                }
                (Row::Switch { on, .. }, "adm_diag") => {
                    self.prof.diag_off = !on;
                    save = true;
                }
                (_, "adm_ov") => {
                    if !backend::overlay_test_state().starts_with("probando") {
                        backend::overlay_test_start();
                    }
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
        let admin = self.p5_tickets_admin;
        let mut raw = if admin { crate::account::admin_tickets(Duration::from_secs(20)).unwrap_or_default() } else { crate::account::tickets(Duration::from_secs(30)).unwrap_or_default() };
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
        let show_closed = self.t_admin_closed;
        let list: Vec<Ticket> = raw.iter().filter(|t| !admin || show_closed || t["status"] != "cerrado").map(|t| Ticket {
            claude: t["claude"].as_bool().unwrap_or(false),
            id: t["id"].as_str().unwrap_or("").to_string(),
            subject: if admin { format!("{} · {}", t["user"].as_str().unwrap_or(""), t["category"].as_str().unwrap_or("")) } else { t["category"].as_str().unwrap_or("").to_string() },
            status: t["status"].as_str().unwrap_or("abierto").to_string(),
            when: profile::ago(t["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["ts"].as_u64()).unwrap_or(t["created"].as_u64().unwrap_or(0))),
            msgs: t["messages"].as_array().cloned().unwrap_or_default().iter().map(|m| Msg { mine: (m["from"] == "soporte") == admin, when: profile::ago(m["ts"].as_u64().unwrap_or(0)), text: m["text"].as_str().unwrap_or("").to_string() }).collect(),
        }).collect();
        let supports: Vec<(String, usize)> = raw.iter().map(|t| (t["id"].as_str().unwrap_or("").to_string(), t["messages"].as_array().map(|m| m.iter().filter(|x| x["from"] == "soporte").count()).unwrap_or(0))).collect();
        let mut reply = self.t_reply.remove("_p5").unwrap_or_default();
        let mut subject = std::mem::take(&mut self.t_subject);
        let mut body = std::mem::take(&mut self.t_text);
        let mut diag = self.t_diag;
        let notices = self.notice_count();
        let sending = self.t_sending.load(Ordering::SeqCst);
        let scr = self.p5_tickets.get_or_insert_with(|| Box::new(p5::tickets::Tickets::new(&ctx)));
        let act = scr.ui(ui, p5::tickets::Data { list, notices, msg: crate::account::message(), sending, reply: &mut reply, subject: &mut subject, body: &mut body, diag: &mut diag, admin, show_closed, closed: raw.iter().filter(|t| t["status"] == "cerrado").count() }, input);
        self.t_diag = diag;
        match act {
            None => {}
            Some(Action::Back) => {
                self.p5_tickets_open = false;
                self.p5_tickets_admin = false;
                self.p5_tickets = None;
            }
            Some(Action::Unclaude(id)) => crate::account::ticket_admin("unclaude", &id, ""),
            Some(Action::Reopen(id)) => crate::account::ticket_admin("reopen", &id, ""),
            Some(Action::Refresh) => crate::account::ticket_admin("list", "", ""),
            Some(Action::ToggleClosed) => self.t_admin_closed = !self.t_admin_closed,
            Some(Action::Claude(id)) => {
                crate::account::ticket_admin("claude", &id, reply.trim());
                reply.clear();
            }
            Some(Action::Reply(id)) if admin => {
                crate::account::ticket_admin("reply", &id, reply.trim());
                reply.clear();
            }
            Some(Action::Close(id)) if admin => crate::account::ticket_admin("close", &id, ""),
            Some(Action::Seen(_)) | Some(Action::New) if admin => {}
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
                items.push(Item { unread: !seen(&k), key: k, group: 1, tag: t("TU SALA", "YOUR ROOM"), title: t("Quieren unirse a tu sala", "Someone wants to join your room"), body: t(&format!("«{label}» quiere unirse. (Te sale porque eres el admin.)"), &format!("«{label}» wants to join. (You see this because you're the admin.)")), buttons: vec![(t("DEJARLE ENTRAR", "LET THEM IN"), "yes".into()), (t("RECHAZAR", "REJECT"), "no".into())] });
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
        let blocked = crate::update::blocked();
        if blocked != 0 {
            let k = format!("updblk:{blocked}");
            let body = if crate::update::outside_applications() {
                t(
                    "Hay una versión nueva, pero macOS no deja cambiar la app donde está. Cierra Bridge;Gate, arrástrala desde el Finder a la carpeta Aplicaciones y ábrela desde allí. Si aun así no se actualiza, pulsa PERMISO y activa Bridge;Gate en «Gestión de apps».",
                    "There's a new version, but macOS won't let the app be replaced where it is. Quit Bridge;Gate, drag it in Finder into the Applications folder and open it from there. If it still doesn't update, press PERMISSION and turn on Bridge;Gate in «App Management».",
                )
            } else {
                t(
                    "Hay una versión nueva, pero macOS no deja cambiar la app. Pulsa PERMISO, activa Bridge;Gate en «Gestión de apps» y vuelve a abrirla. También puedes bajarla a mano con DESCARGAR.",
                    "There's a new version, but macOS won't let the app be replaced. Press PERMISSION, turn on Bridge;Gate in «App Management» and reopen it. You can also get it by hand with DOWNLOAD.",
                )
            };
            items.push(Item { unread: !seen(&k), key: k, group: 2, tag: t("ACTUALIZACIÓN", "UPDATE"), title: t("No se puede actualizar", "Can't update"), body, buttons: vec![(t("PERMISO", "PERMISSION"), "perm".into()), (t("DESCARGAR", "DOWNLOAD"), "dl".into())] });
        }
        if let Some((appid, name)) = super::avisos::steam_input_notice() {
            let k = format!("steamin:{appid}");
            let (title, body) = super::avisos::steam_input_text(&name);
            items.push(Item { unread: !seen(&k), key: k, group: 2, tag: t("MANDOS", "CONTROLLERS"), title, body, buttons: vec![(t("ENTENDIDO", "GOT IT"), "ok".into())] });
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
            Some(Action::Notes) => p5::novedades::open_history(),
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
                            let busy = matches!(self.conn, Conn::Connecting(_));
                            if b != "join" || !busy {
                                crate::account::dismiss_invite(&inv.token);
                            }
                            if b == "join" && !busy {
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
                    ("updblk", "perm") => crate::xp::open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_AppBundles"),
                    ("updblk", _) => crate::xp::open_url("https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"),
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

impl App {
    /// Panel de colores (encima de cualquier pantalla): lo que se ve detrás lo elige el panel.
    pub(super) fn tema_selector_step(&mut self, ctx: &egui::Context) {
        let Some(vista) = self.p5_tema_sel.as_ref().map(|s| s.vista) else { return };
        match vista {
            6 => self.tema_vista_sala(ctx),
            7 => self.tema_vista_toasts(ctx),
            _ => {}
        }
        let Some(sel) = self.p5_tema_sel.as_mut() else { return };
        let out = sel.ui(ctx, p5::en());
        let v = sel.vista;
        if v != self.p5_tema_vista {
            self.p5_tema_vista = v;
            self.tema_vista_go(v);
        }
        match out {
            Some(p5::tema::Out::Save(id)) => {
                p5::sfx::play("confirmar");
                p5::tema::set(&id);
                self.prof.p5_tema = id;
                let _ = profile::save_profile(&self.prof);
                self.p5_tema_sel = None;
            }
            Some(p5::tema::Out::Cancel) => {
                p5::sfx::play("volver");
                p5::tema::set(&self.prof.p5_tema);
                self.p5_tema_sel = None;
            }
            None => {}
        }
        if self.p5_tema_sel.is_none() {
            // de vuelta a Ajustes
            if self.p5_tema_vista != 0 {
                self.tema_vista_go(0);
            }
            self.p5_tema_vista = 0;
            self.p5_tema_sala = None;
        }
        ctx.request_repaint();
    }

    /// Pone detrás la pantalla de la vista `v` (ver `p5::tema::VISTAS`).
    fn tema_vista_go(&mut self, v: usize) {
        self.p5_avisos = v == 5;
        self.p5_tema_sala = None;
        self.p5_tema_t = None;
        self.screen = match v {
            0 => Screen::Settings(1),
            2 => Screen::Home,
            3 => Screen::Profile,
            4 => Screen::Friends,
            _ => Screen::Menu,
        };
    }

    /// Avisos emergentes de muestra (entran por la derecha, en bucle).
    fn tema_vista_toasts(&mut self, ctx: &egui::Context) {
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let at = *self.p5_tema_t.get_or_insert_with(std::time::Instant::now);
        let el = at.elapsed().as_secs_f32() % 6.5;
        let screen = ctx.content_rect();
        let l = p5::Lienzo::fit(screen);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("tema_toasts")));
        let items = [
            (t("ANA QUIERE UNIRSE", "ANA WANTS TO JOIN"), t("A tu sala en PC-Salón", "Your room on PC-Salón")),
            (t("MEDALLA NUEVA", "NEW BADGE"), t("Kilómetros · plata · +50 XP", "Kilometres · silver · +50 XP")),
            (t("KAI SE HA CONECTADO", "KAI IS ONLINE"), t("Está jugando a Ashfall", "Playing Ashfall")),
        ];
        for (i, (h, b)) in items.iter().enumerate() {
            let off = i as f32 * 0.35;
            if el < off {
                continue;
            }
            let a = p5::Anim { start: std::time::Instant::now() - Duration::from_secs_f32(el - off), delay: 0.0, dur: 5.6 };
            p5::toast(&p, &l, i, h, b, &a);
        }
    }
}
