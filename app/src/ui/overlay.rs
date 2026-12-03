//! Overlay en partida (P-90): pestañas «Imagen y sonido» y «PC». Aquí están los botones de lo que
//! antes solo se podía hacer con atajos (estirar, pantalla virtual, micrófono, modo del ratón).

use super::*;

fn help(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).small().color(Color32::GRAY));
    ui.add_space(4.0);
}

fn title(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).strong().color(Color32::WHITE));
}

impl App {
    pub(super) fn picture_and_sound(&mut self, ui: &mut egui::Ui, status: &crate::library::GameStatus) {
        conn_banner(ui);
        ui.columns(2, |c| {
            let ui = &mut c[0];
            title(ui, tx!("Imagen", "Picture"));
            let mut low = backend::low_quality();
            if ui.checkbox(&mut low, tx!("⬇ Bajar la calidad (si va a tirones)", "⬇ Lower the quality (if it stutters)")).changed() {
                backend::set_low_quality(low);
            }
            ui.horizontal(|ui| {
                let fs = backend::video_fullscreen();
                if ui.selectable_label(fs, tx!("⛶ Pantalla completa", "⛶ Fullscreen")).clicked() && !fs {
                    backend::set_video_fullscreen(true);
                }
                if ui.selectable_label(!fs, tx!("▭ Ventana", "▭ Window")).clicked() && fs {
                    backend::set_video_fullscreen(false);
                }
            });
            if let Some(sh) = self.shared.clone() {
                let (mut desk, why) = {
                    let g = sh.lock().unwrap();
                    (g.show_video, g.status.desk.clone())
                };
                ui.horizontal(|ui| {
                    ui.label(tx!("Ver:", "Show:"));
                    let a = ui.selectable_value(&mut desk, false, tx!("Solo el juego", "Game only")).changed();
                    let b = ui.selectable_value(&mut desk, true, tx!("Escritorio", "Desktop")).changed();
                    if a || b {
                        sh.lock().unwrap().show_video = desk;
                    }
                });
                if desk && !why.is_empty() {
                    ui.label(RichText::new(tx!("⚠ No se ve el escritorio: {why}", "⚠ The desktop isn't shown: {why}")).small().color(Color32::from_rgb(230, 180, 80)));
                } else {
                    help(ui, tx!("El escritorio completo solo si ese PC te ha dado permiso.", "The full desktop only if that PC has given you permission."));
                }
            }
            ui.horizontal(|ui| {
                ui.label(tx!("Ratón:", "Mouse:"));
                let mut d = backend::desktop_mouse();
                let a = ui.selectable_value(&mut d, false, tx!("Modo juego", "Game mode")).changed();
                let b = ui.selectable_value(&mut d, true, tx!("Modo escritorio", "Desktop mode")).changed();
                if a || b {
                    backend::set_desktop_mouse(d);
                }
            });
            help(ui, tx!("Modo escritorio: ves tu cursor y el ratón va donde apuntas (para menús y el escritorio).", "Desktop mode: you see your cursor and the mouse goes where you point (for menus and the desktop)."));
            self.monitor_picker(ui);
            ui.horizontal(|ui| {
                ui.label(tx!("Estirar la imagen:", "Stretch the picture:"));
                let mut v = backend::stretch();
                let mut ch = ui.selectable_value(&mut v, 0, tx!("Auto", "Auto")).changed();
                ch |= ui.selectable_value(&mut v, 1, tx!("Sí", "Yes")).changed();
                ch |= ui.selectable_value(&mut v, 2, tx!("No (bandas negras)", "No (black bars)")).changed();
                if ch {
                    backend::set_stretch(v);
                }
            });
            let mut vd = backend::virtual_display();
            if ui.checkbox(&mut vd, tx!("Pantalla virtual", "Virtual display")).changed() {
                backend::set_virtual_display(vd);
            }
            help(ui, tx!("El otro PC crea una pantalla invisible con la resolución de la tuya: se ve perfecto aunque sus monitores sean distintos o estén apagados.", "The other PC creates an invisible screen with your resolution: it looks right even if its monitors differ or are off."));
            title(ui, tx!("Calidad", "Quality"));
            if backend::pc_quality_own() {
                help(ui, tx!("Este PC tiene su propia calidad (Jugar en otro PC › ⋯): manda sobre esta.", "This PC has its own quality (Play on another PC › ⋯): it overrides this."));
            }
            pantallas::manual_quality_ui(ui, &mut self.prof);
            if self.prof.manual_quality.is_none() && matches!(status.state.as_str(), "abriendo" | "jugando") {
                help(ui, tx!("Automática para «{}»:", "Automatic for «{}»:", status.name));
                pantallas::quality_kind_picker(ui, &mut self.prof, &status.name);
            }
            self.sensitivity_slider(ui);
            let mut st = backend::stats_overlay();
            if ui.checkbox(&mut st, tx!("📊 Estadísticas encima del vídeo (Ctrl+Mayús+I)", "📊 Stats over the video (Ctrl+Shift+I)")).changed() {
                backend::set_stats_overlay(st);
                // (se guarda: si no, al volver a abrir Puente volvía a lo de antes)
                self.prof.stats_overlay = st;
                let _ = profile::save_profile(&self.prof);
            }

            let ui = &mut c[1];
            title(ui, tx!("Capturas", "Captures"));
            self.capture_buttons(ui);
            ui.add_space(8.0);
            title(ui, tx!("Sonido", "Sound"));
            let mut mic = backend::mic();
            if ui.checkbox(&mut mic, tx!("🎤 Mandar mi micrófono al otro PC", "🎤 Send my microphone to the other PC")).changed() {
                backend::set_mic(mic);
            }
            help(ui, tx!("Para juegos con chat de voz propio: el juego del otro PC te oye como si estuvieras allí.", "For games with their own voice chat: the game on the other PC hears you as if you were there."));
            ui.add_space(8.0);
            title(ui, tx!("Mandos", "Controllers"));
            let pads = backend::pads();
            if pads.is_empty() {
                help(ui, tx!("Ninguno conectado. Tu teclado y ratón también sirven.", "None connected. Your keyboard and mouse work too."));
            }
            for p in &pads {
                let bat = p.battery.map(|b| format!(" · {b} %{}", if p.charging { " ⚡" } else { "" })).unwrap_or_default();
                let low = p.battery.is_some_and(|b| b <= 20) && !p.charging;
                let t = RichText::new(tx!("Jugador {}: {}{bat}", "Player {}: {}{bat}", p.player, p.name)).small();
                ui.label(if low { t.color(Color32::LIGHT_RED) } else { t.color(Color32::LIGHT_GRAY) });
            }
            ui.add_space(8.0);
            title(ui, tx!("Conexión", "Connection"));
            for part in backend::stats_text().split(" · ").take(8) {
                ui.label(RichText::new(part).small().color(Color32::LIGHT_GRAY));
            }
        });
    }

    pub(super) fn remote_pc_tab(&mut self, ui: &mut egui::Ui) {
        help(ui, tx!("Lo que puedes hacer en el otro PC depende de los permisos que te haya dado su dueño.", "What you can do on the other PC depends on the permissions its owner gave you."));
        if let Some(sh) = self.shared.clone() {
            let (mut clip, fs) = {
                let g = sh.lock().unwrap();
                (g.clipboard, g.file_status.clone())
            };
            if ui.checkbox(&mut clip, tx!("📋 Portapapeles compartido", "📋 Shared clipboard")).changed() {
                sh.lock().unwrap().clipboard = clip;
            }
            help(ui, tx!("Lo que copies en un PC se puede pegar en el otro (texto).", "What you copy on one PC can be pasted on the other (text)."));
            if ui.button(tx!("📁 Enviar archivo…", "📁 Send file…")).clicked() {
                if let Some(f) = rfd::FileDialog::new().pick_file() {
                    self.send(Cmd::SendFile(f));
                }
            }
            help(ui, tx!("Se guarda en Descargas\\Puente del otro PC.", "It's saved in the other PC's Downloads\\Puente."));
            if !fs.is_empty() {
                ui.label(RichText::new(fs).small().color(Color32::LIGHT_GRAY));
            }
        }
        ui.add_space(8.0);
        ui.label(RichText::new(tx!("Apagar el otro PC", "Turn off the other PC")).strong().color(Color32::WHITE));
        ui.horizontal(|ui| {
            if ui.button(tx!("Suspender", "Sleep")).clicked() {
                self.power_confirm = Some(3);
            }
            if ui.button(tx!("Reiniciar", "Restart")).clicked() {
                self.power_confirm = Some(2);
            }
            if ui.button(tx!("Apagar", "Shut down")).clicked() {
                self.power_confirm = Some(1);
            }
        });
        if let Some(a) = self.power_confirm.filter(|a| *a <= 3) {
            let what = if en() { ["", "shut down", "restart", "put to sleep"] } else { ["", "apagar", "reiniciar", "suspender"] }[a as usize];
            ui.horizontal(|ui| {
                ui.label(RichText::new(tx!("¿Seguro que quieres {what} el otro PC? Se cortará la conexión.", "Sure you want to {what} the other PC? The connection will drop.")).color(Color32::WHITE));
                if ui.button(tx!("Sí", "Yes")).clicked() {
                    self.send(Cmd::Power(a));
                    self.power_confirm = None;
                }
                if ui.button(tx!("Cancelar", "Cancel")).clicked() {
                    self.power_confirm = None;
                }
            });
        }
    }
}

/// «Tu conexión va justa» con el botón para bajar la calidad (solo mientras va mal).
pub(super) fn conn_banner(ui: &mut egui::Ui) {
    if !backend::conn_bad() {
        return;
    }
    egui::Frame::group(ui.style()).fill(Color32::from_rgb(70, 50, 20)).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tx!("📶 Tu conexión va justa: se pierden imágenes o hay retraso.", "📶 Your connection is struggling: frames are lost or delayed.")).color(Color32::from_rgb(240, 200, 120)));
            if ui.button(tx!("⬇ Bajar la calidad", "⬇ Lower the quality")).clicked() {
                backend::set_low_quality(true);
            }
        });
    });
}

impl App {
    /// Pestañas «Imagen y sonido» (2) y «PC» (3) de la sala, con el diseño nuevo.
    /// `tab` 6 = Invitar (`admin`: puede crear códigos; `host`: la sala es la de este PC).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sala_tab_p5(&mut self, ctx: &egui::Context, tab: usize, status: &crate::library::GameStatus, input: bool, admin: bool, host: bool) {
        use super::ajustes_p5::{Q_FPS, Q_MBPS, Q_RES};
        use p5::form::{Ev, Row};
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        const SENS: [f32; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
        let near = |opts: &[u32], v: u32| opts.iter().enumerate().min_by_key(|(_, o)| (**o as i64 - v as i64).abs()).map(|(i, _)| i).unwrap_or(0);
        use crate::room::RoomCmd;
        const MINS: [u32; 6] = [15, 30, 60, 120, 240, 1440];
        let mut keys: Vec<String> = Vec::new();
        let mut rows: Vec<Row> = Vec::new();
        let mut add = |k: &str, r: Row| {
            keys.push(k.to_string());
            rows.push(r);
        };
        let sh = self.shared.clone();
        let mut mons: Vec<u8> = Vec::new();
        if tab == 2 {
            let playing = matches!(status.state.as_str(), "abriendo" | "jugando");
            add("", Row::Group(t("IMAGEN", "PICTURE")));
            let low_help = if backend::conn_bad() { t("TU CONEXIÓN VA JUSTA: se pierden imágenes o hay retraso. Actívalo.", "YOUR CONNECTION IS STRUGGLING: frames are lost or delayed. Turn this on.") } else { t("Si va a tirones.", "If it stutters.") };
            add("low", Row::Switch { title: t("Bajar la calidad", "Lower the quality"), help: low_help, on: backend::low_quality() });
            add("fs", Row::Chips { title: t("Ventana del vídeo", "Video window"), help: String::new(), opts: vec![t("PANTALLA COMPLETA", "FULLSCREEN"), t("VENTANA", "WINDOW")], cur: (!backend::video_fullscreen()) as usize });
            if let Some(sh) = &sh {
                let (desk, why, m) = {
                    let g = sh.lock().unwrap();
                    (g.show_video, g.status.desk.clone(), g.monitors.clone())
                };
                let help = if desk && !why.is_empty() { t(&format!("No se ve el escritorio: {why}"), &format!("The desktop isn't shown: {why}")) } else { t("El escritorio completo solo si ese PC te ha dado permiso.", "The full desktop only if that PC has given you permission.") };
                add("desk", Row::Chips { title: t("Ver", "Show"), help, opts: vec![t("SOLO EL JUEGO", "GAME ONLY"), t("ESCRITORIO", "DESKTOP")], cur: desk as usize });
                if desk && m.len() >= 2 {
                    mons.push(crate::net::VIEW_DEFAULT);
                    mons.extend((0..m.len()).map(|i| i as u8));
                    mons.push(crate::net::VIEW_ALL);
                    let cur = backend::view_monitor();
                    add("mon", Row::Chips { title: t("Pantalla", "Screen"), help: t("Automática: la del juego o la ventana activa.", "Automatic: the one with the game or the active window."), opts: mons.iter().map(|v| match *v { crate::net::VIEW_DEFAULT => t("AUTO", "AUTO"), crate::net::VIEW_ALL => t("TODAS", "ALL"), i => format!("{}", i + 1) }).collect(), cur: mons.iter().position(|v| *v == cur).unwrap_or(0) });
                }
            }
            add("mouse", Row::Chips { title: t("Ratón", "Mouse"), help: t("Modo escritorio: ves tu cursor y el ratón va donde apuntas (menús y escritorio).", "Desktop mode: you see your cursor and the mouse goes where you point (menus and desktop)."), opts: vec![t("MODO JUEGO", "GAME MODE"), t("MODO ESCRITORIO", "DESKTOP MODE")], cur: backend::desktop_mouse() as usize });
            add("stretch", Row::Chips { title: t("Estirar la imagen", "Stretch the picture"), help: String::new(), opts: vec![t("AUTO", "AUTO"), t("SÍ", "YES"), t("NO · BANDAS NEGRAS", "NO · BLACK BARS")], cur: (backend::stretch() as usize).min(2) });
            add("vd", Row::Switch { title: t("Pantalla virtual", "Virtual display"), help: t("Una pantalla invisible en el otro PC con tu resolución, aunque sus monitores sean otros.", "An invisible screen on the other PC at your resolution, whatever its monitors."), on: backend::virtual_display() });
            let k = backend::sensitivity() as f32;
            add("sens", Row::Chips { title: t("Sensibilidad del ratón", "Mouse sensitivity"), help: if (k - 1.0).abs() < 0.01 { t("Igual que en este PC.", "Same as on this PC.") } else { format!("{k:.2}×") }, opts: SENS.iter().map(|s| format!("{s}×")).collect(), cur: SENS.iter().enumerate().min_by(|a, b| (a.1 - k).abs().total_cmp(&(b.1 - k).abs())).map(|(i, _)| i).unwrap_or(2) });
            add("stats", Row::Switch { title: t("Estadísticas encima del vídeo", "Stats over the video"), help: "CTRL + MAYÚS + I".into(), on: backend::stats_overlay() });
            add("", Row::Group(t("CALIDAD", "QUALITY")));
            let qhelp = if backend::pc_quality_own() { t("Este PC tiene su propia calidad, que manda sobre esta.", "This PC has its own quality, which overrides this.") } else { String::new() };
            add("q_mode", Row::Chips { title: t("Calidad", "Quality"), help: qhelp, opts: vec![t("AUTOMÁTICA", "AUTOMATIC"), t("A MANO", "MANUAL")], cur: self.prof.manual_quality.is_some() as usize });
            if let Some(m) = self.prof.manual_quality {
                add("q_res", Row::Chips { title: t("Resolución", "Resolution"), help: String::new(), opts: Q_RES.iter().map(|h| if *h == 0 { t("LA MÁXIMA", "HIGHEST") } else { format!("{h}P") }).collect(), cur: Q_RES.iter().position(|h| *h == m.height).unwrap_or(0) });
                add("q_fps", Row::Chips { title: t("Fotogramas", "Frame rate"), help: String::new(), opts: Q_FPS.iter().map(|f| format!("{f} FPS")).collect(), cur: near(Q_FPS, m.fps) });
                add("q_mbps", Row::Chips { title: t("Mbps máximos", "Max Mbps"), help: String::new(), opts: Q_MBPS.iter().map(|f| format!("{f} MBPS")).collect(), cur: near(Q_MBPS, m.mbps) });
            } else if playing {
                use crate::calidad::Kind;
                let auto = match crate::calidad::classify(&status.name) { Kind::Competitive => t("COMPETITIVO", "COMPETITIVE"), Kind::Calm => t("TRANQUILO", "CALM"), _ => t("NORMAL", "NORMAL") };
                let cur = match self.prof.game_quality.get(&status.name).copied().unwrap_or_default() { Kind::Competitive => 1, Kind::Normal => 2, Kind::Calm => 3, _ => 0 };
                add("gq", Row::Chips { title: t(&format!("Para «{}»", status.name), &format!("For «{}»", status.name)), help: t("Competitivo: más fps y menos retraso. Tranquilo: mejor imagen.", "Competitive: more fps, less delay. Calm: better picture."), opts: vec![format!("AUTO · {auto}"), t("COMPETITIVO", "COMPETITIVE"), "NORMAL".into(), t("TRANQUILO", "CALM")], cur });
            }
            add("", Row::Group(t("CAPTURAS", "CAPTURES")));
            add("shot", Row::Button { title: t("Captura", "Screenshot"), help: t("Ctrl+Mayús+P · se guarda en Imágenes\\Puente.", "Ctrl+Shift+P · saved in Pictures\\Puente."), label: t("CAPTURAR", "TAKE") });
            add("clip", Row::Button { title: t("Guardar los últimos 30 s", "Save the last 30 s"), help: t("Ctrl+Mayús+G · se guarda en Vídeos\\Puente.", "Ctrl+Shift+G · saved in Videos\\Puente."), label: t("GUARDAR", "SAVE") });
            if let Some((m, _)) = backend::capture_result() {
                add("", Row::Info { title: t("Última", "Last"), value: m.to_uppercase() });
            }
            add("", Row::Group(t("SONIDO Y MANDOS", "SOUND AND CONTROLLERS")));
            add("mic", Row::Switch { title: t("Mandar mi micrófono al otro PC", "Send my microphone to the other PC"), help: t("Para juegos con chat de voz propio: te oyen como si estuvieras allí.", "For games with their own voice chat: they hear you as if you were there."), on: backend::mic() });
            let pads = backend::pads();
            if pads.is_empty() {
                add("", Row::Info { title: t("Mandos", "Controllers"), value: t("NINGUNO · EL TECLADO TAMBIÉN SIRVE", "NONE · THE KEYBOARD WORKS TOO") });
            }
            for p in &pads {
                let bat = p.battery.map(|b| format!(" · {b} %{}", if p.charging { t(" CARGANDO", " CHARGING") } else { String::new() })).unwrap_or_default();
                add("", Row::Info { title: format!("J{}", p.player), value: format!("{}{bat}", p.name.to_uppercase()) });
            }
            add("", Row::Group(t("CONEXIÓN", "CONNECTION")));
            for part in backend::stats_text().split(" · ").filter(|s| !s.trim().is_empty()).take(8) {
                let (a, b) = part.split_once(':').map(|(a, b)| (a.trim().to_string(), b.trim().to_uppercase())).unwrap_or((String::new(), part.trim().to_uppercase()));
                add("", Row::Info { title: a, value: b });
            }
        } else if tab == 4 {
            add("back", Row::Button { title: t("Volver a Bridge;Gate", "Back to Bridge;Gate"), help: t("El vídeo se minimiza. Para volver aquí: «Volver a la partida».", "The video is minimized. To come back: «Back to the game»."), label: t("VOLVER", "GO") });
            if matches!(status.state.as_str(), "abriendo" | "jugando") {
                add("ctl", Row::Button { title: t("Abrir mis controles del juego", "Open my game controls"), help: status.name.clone(), label: t("ABRIR", "OPEN") });
            }
            if !host {
                add("pause", Row::Switch { title: t("Pausa de entrada", "Input pause"), help: t("El juego no recibe nada de tu teclado, ratón ni mando.", "The game gets nothing from your keyboard, mouse or controller."), on: backend::input_paused() });
            }
            add("disc", Row::Danger { title: if host { t("Terminar sesión", "End session") } else { t("Desconectar", "Disconnect") }, help: if host { t("Los que se hayan unido saldrán.", "Everyone who joined will leave.") } else { String::new() }, label: if host { t("TERMINAR", "END") } else { t("DESCONECTAR", "DISCONNECT") } });
        } else if tab == 6 {
            let friends: Vec<String> = crate::account::info().map(|i| i.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).map(|f| f.name.clone()).collect()).unwrap_or_default();
            let friends = if friends.is_empty() && std::env::var_os("PUENTE_P5_MUESTRA").is_some() { vec!["ANA".to_string(), "KAI".to_string()] } else { friends };
            add("", Row::Group(t("AMIGOS CONECTADOS", "FRIENDS ONLINE")));
            if friends.is_empty() {
                add("", Row::Info { title: t("Amigos", "Friends"), value: t("NINGUNO CONECTADO", "NONE ONLINE") });
            }
            for (g, members) in crate::account::info().map(|i| i.groups.clone()).unwrap_or_default() {
                let n = members.iter().filter(|m| friends.contains(m)).count();
                if n > 0 {
                    add(&format!("g:{g}"), Row::Button { title: t(&format!("Todo «{g}»"), &format!("All «{g}»")), help: t(&format!("{n} conectados"), &format!("{n} online")), label: t("INVITAR", "INVITE") });
                }
            }
            for f in &friends {
                add(&format!("f:{f}"), Row::Button { title: f.clone(), help: String::new(), label: t("INVITAR", "INVITE") });
            }
            add("spec", Row::Switch { title: t("Como espectador", "As spectator"), help: t("Solo verá la partida, sin mando ni teclado. Vale también para el código.", "They'll only watch, without controller or keyboard. Also applies to the code."), on: self.invite_spec });
            if admin {
                add("", Row::Group(t("CÓDIGO", "CODE")));
                add("c_min", Row::Chips { title: t("Dura", "Lasts"), help: String::new(), opts: MINS.iter().map(|m| if *m >= 60 { format!("{} H", m / 60) } else { format!("{m} MIN") }).collect(), cur: MINS.iter().position(|m| *m >= self.c_min).unwrap_or(5) });
                add("c_uses", Row::Chips { title: t("Personas", "People"), help: String::new(), opts: (1..=8).map(|n| n.to_string()).collect(), cur: (self.c_uses.clamp(1, 8) - 1) as usize });
                add("c_pw", Row::Password { title: t("Contraseña", "Password"), help: t("Opcional.", "Optional."), value: self.c_pw.clone() });
                add("c_new", Row::Button { title: t("Crear código", "Create code"), help: String::new(), label: t("CREAR", "CREATE") });
            }
            let code = if host { self.my_code.clone() } else { sh.as_ref().and_then(|s| s.lock().unwrap().room_code.clone()) };
            if let Some(c) = code {
                add("copy", Row::Button { title: c.to_uppercase(), help: t("Pásaselo a quien quieras invitar.", "Give it to whoever you want to invite."), label: t("COPIAR", "COPY") });
            }
            if let Some((m, _)) = crate::account::message() {
                add("", Row::Info { title: t("Estado", "Status"), value: m.to_uppercase() });
            }
        } else {
            add("", Row::Note { title: t("Según los permisos", "Depends on permissions"), help: t("Lo que puedes hacer en el otro PC depende de los permisos que te haya dado su dueño.", "What you can do on the other PC depends on the permissions its owner gave you.") });
            if let Some(sh) = &sh {
                let (clip, fs) = {
                    let g = sh.lock().unwrap();
                    (g.clipboard, g.file_status.clone())
                };
                add("", Row::Group(t("COMPARTIR", "SHARE")));
                add("clipb", Row::Switch { title: t("Portapapeles compartido", "Shared clipboard"), help: t("Lo que copies en un PC se puede pegar en el otro (texto).", "What you copy on one PC can be pasted on the other (text)."), on: clip });
                add("file", Row::Button { title: t("Enviar archivo", "Send file"), help: if fs.is_empty() { t("Se guarda en Descargas\\Puente del otro PC.", "It's saved in the other PC's Downloads\\Puente.") } else { fs }, label: t("ELEGIR…", "PICK…") });
            }
            add("", Row::Group(t("APAGAR EL OTRO PC", "TURN OFF THE OTHER PC")));
            add("p3", Row::Button { title: t("Suspender", "Sleep"), help: t("Se cortará la conexión.", "The connection will drop."), label: t("SUSPENDER", "SLEEP") });
            add("p2", Row::Button { title: t("Reiniciar", "Restart"), help: t("Se cortará la conexión.", "The connection will drop."), label: t("REINICIAR", "RESTART") });
            add("p1", Row::Button { title: t("Apagar", "Shut down"), help: t("Se cortará la conexión.", "The connection will drop."), label: t("APAGAR", "SHUT DOWN") });
        }
        let screen = ctx.content_rect();
        let l = p5::Lienzo::fit(screen);
        let cr = p5::sala::content_rect(&l);
        let dialog = self.power_confirm.is_some_and(|a| a <= 3);
        let form = self.p5_sala_form.get_or_insert_with(|| Box::new(p5::form::Form::new("sala_tab")));
        if form.tab != tab {
            **form = p5::form::Form::new("sala_tab");
            form.tab = tab;
        }
        let mut ev = None;
        egui::Area::new(egui::Id::new("p5_sala_tab")).order(egui::Order::Foreground).fixed_pos(cr.min).show(ctx, |ui| {
            ui.set_min_size(cr.size());
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(cr));
            let title = match tab { 2 => t("IMAGEN Y SONIDO", "PICTURE AND SOUND"), 4 => "BRIDGE;GATE".to_string(), 6 => t("INVITAR", "INVITE"), _ => t("ESE PC", "THAT PC") };
            p5::heavy(ui.painter(), &l, 964.0, 172.0, egui::Align2::LEFT_CENTER, &title, 40.0, p5::B);
            ev = form.ui(&mut ui, &l, 964.0, 216.0, 850.0, 770.0, &mut rows, input && !dialog);
        });
        if let Some((i, e)) = ev {
            let mut save = false;
            match (&rows[i], keys[i].as_str()) {
                (Row::Switch { on, .. }, "low") => backend::set_low_quality(*on),
                (Row::Chips { cur, .. }, "fs") => backend::set_video_fullscreen(*cur == 0),
                (Row::Chips { cur, .. }, "desk") => {
                    if let Some(sh) = &sh {
                        sh.lock().unwrap().show_video = *cur == 1;
                    }
                }
                (Row::Chips { cur, .. }, "mon") => {
                    if let Some(v) = mons.get(*cur).copied() {
                        backend::set_view_monitor(v);
                        if let Some(id) = &self.own_target {
                            set_pc_monitor(id, v);
                        }
                    }
                }
                (Row::Chips { cur, .. }, "mouse") => backend::set_desktop_mouse(*cur == 1),
                (Row::Chips { cur, .. }, "stretch") => backend::set_stretch(*cur as u8),
                (Row::Switch { on, .. }, "vd") => backend::set_virtual_display(*on),
                (Row::Chips { cur, .. }, "sens") => {
                    backend::set_sensitivity(SENS[*cur] as f64);
                    self.save_sensitivity(SENS[*cur]);
                }
                (Row::Switch { on, .. }, "stats") => {
                    backend::set_stats_overlay(*on);
                    self.prof.stats_overlay = *on;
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
                (Row::Chips { cur, .. }, "gq") => {
                    use crate::calidad::Kind;
                    let k = [Kind::Auto, Kind::Competitive, Kind::Normal, Kind::Calm][*cur];
                    if k == Kind::Auto {
                        self.prof.game_quality.remove(&status.name);
                    } else {
                        self.prof.game_quality.insert(status.name.clone(), k);
                    }
                    save = true;
                }
                (_, "shot") if e == Ev::Pressed => backend::take_screenshot(),
                (_, "clip") if e == Ev::Pressed => backend::save_clip(),
                (Row::Switch { on, .. }, "mic") => backend::set_mic(*on),
                (Row::Switch { on, .. }, "clipb") => {
                    if let Some(sh) = &sh {
                        sh.lock().unwrap().clipboard = *on;
                    }
                }
                (_, "file") if e == Ev::Pressed => {
                    if let Some(f) = rfd::FileDialog::new().pick_file() {
                        self.send(Cmd::SendFile(f));
                    }
                }
                (_, "back") if e == Ev::Pressed => {
                    self.p5_ov_local = Some(host);
                    self.p5_sala = None;
                    self.p5_sala_invite = false;
                    self.overlay_to_window(ctx);
                    self.screen = Screen::Menu;
                }
                (_, "ctl") if e == Ev::Pressed => self.open_controls(&status.name),
                (Row::Switch { on, .. }, "pause") => backend::set_input_paused(*on),
                (_, "disc") if e == Ev::Pressed => self.p5_sala_disc = true,
                (Row::Switch { on, .. }, "spec") => self.invite_spec = *on,
                (Row::Chips { cur, .. }, "c_min") => self.c_min = MINS[*cur],
                (Row::Chips { cur, .. }, "c_uses") => self.c_uses = *cur as u32 + 1,
                (Row::Password { value, .. }, "c_pw") => self.c_pw = value.clone(),
                (_, "c_new") if e == Ev::Pressed => {
                    if host {
                        if let Some(h) = &self.host {
                            match h.new_code(self.c_min, self.c_uses, &self.c_pw, self.invite_spec) {
                                Ok(c) => self.my_code = Some(c),
                                Err(e) => crate::account::set_message(&format!("{e:#}"), true),
                            }
                        }
                    } else {
                        self.send(Cmd::Room(RoomCmd::Code { minutes: self.c_min, uses: self.c_uses, password: self.c_pw.clone(), spectator: self.invite_spec }));
                    }
                    self.c_pw.clear();
                }
                (Row::Button { title, .. }, "copy") if e == Ev::Pressed => ctx.copy_text(title.split_whitespace().next().unwrap_or("").to_string()),
                (_, k) if e == Ev::Pressed && (k.starts_with("f:") || k.starts_with("g:")) => {
                    let to: Vec<String> = if let Some(f) = k.strip_prefix("f:") {
                        vec![f.to_string()]
                    } else {
                        let g = &k[2..];
                        let online: Vec<String> = crate::account::info().map(|i| i.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).map(|f| f.name.clone()).collect()).unwrap_or_default();
                        crate::account::info().and_then(|i| i.groups.iter().find(|(n, _)| n == g).map(|(_, m)| m.clone())).unwrap_or_default().into_iter().filter(|m| online.contains(m)).collect()
                    };
                    for f in &to {
                        if host {
                            if let Some(h) = &self.host {
                                if let Err(e) = h.invite_friend(f, self.invite_spec) {
                                    crate::account::set_message(&format!("{e:#}"), true);
                                }
                            }
                        } else {
                            self.send(Cmd::Room(RoomCmd::Invite { to: f.to_string(), spectator: self.invite_spec }));
                        }
                    }
                    crate::account::set_message(&if p5::en() { format!("Invitation sent to {}", to.join(", ")) } else { format!("Invitación enviada a {}", to.join(", ")) }, false);
                }
                (_, "p1") if e == Ev::Pressed => self.power_confirm = Some(1),
                (_, "p2") if e == Ev::Pressed => self.power_confirm = Some(2),
                (_, "p3") if e == Ev::Pressed => self.power_confirm = Some(3),
                _ => {}
            }
            if save {
                let _ = profile::save_profile(&self.prof);
            }
        }
        if let Some(a) = self.power_confirm.filter(|a| *a <= 3) {
            let (what, btn) = match a { 1 => (t("apagar", "shut down"), t("APAGAR", "SHUT DOWN")), 2 => (t("reiniciar", "restart"), t("REINICIAR", "RESTART")), _ => (t("suspender", "put to sleep"), t("SUSPENDER", "SLEEP")) };
            let b = [btn, t("CANCELAR", "CANCEL")];
            let title = t(&format!("¿Seguro que quieres {what} el otro PC?"), &format!("Sure you want to {what} the other PC?"));
            let body = t("Se cortará la conexión.", "The connection will drop.");
            match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "apagar_otro", tag: &t("ESE PC", "THAT PC"), title: &title, code: None, big: None, bar: None, body: &body, buttons: &b }) {
                Some(0) => {
                    self.send(Cmd::Power(a));
                    self.power_confirm = None;
                }
                Some(_) => self.power_confirm = None,
                None => {}
            }
        }
    }
}

impl App {
    /// De la app a la sala otra vez (placa «Volver a la partida», Esc o R en el Inicio).
    pub(super) fn back_to_sala(&mut self, ctx: &egui::Context) {
        let local = self.p5_ov_local.take().unwrap_or(false);
        self.ov_tab = 0;
        self.p5_sala = None;
        if local {
            backend::focus_local_game();
        } else {
            backend::focus_video_now();
        }
        self.overlay_local = local;
        self.set_overlay(ctx, true);
    }

    /// Placa fija «◀ VOLVER A LA PARTIDA» arriba a la izquierda mientras se usa la app con la partida abierta.
    pub(super) fn volver_partida_placa(&mut self, ctx: &egui::Context) {
        let muestra = std::env::var_os("PUENTE_P5_PLACA").is_some();
        if self.overlay || !p5_style() {
            return;
        }
        let local = self.host.as_ref().is_some_and(|h| h.local_id().is_some());
        let playing = matches!(self.conn, Conn::Playing);
        if !muestra && (self.p5_ov_local.is_none() || !(playing || local)) {
            if !(playing || local) {
                self.p5_ov_local = None;
            }
            return;
        }
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let screen = ctx.content_rect();
        let l = p5::Lienzo::fit(screen);
        let label = t("◀ VOLVER A LA PARTIDA", "◀ BACK TO THE GAME");
        let keys = "CTRL + MAYÚS + O";
        let mut go = false;
        egui::Area::new(egui::Id::new("p5_volver_partida")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let p = ui.painter().clone();
            let g = p5::galley(&p, &l, &label, p5::bcb(), 20.0, 0.0, p5::N);
            let k = p5::galley(&p, &l, keys, p5::mono(), 11.0, 2.0, p5::N);
            let w = (g.size().x + k.size().x) / l.scale + 58.0;
            let r = l.r(92.0, 10.0, w, 34.0);
            let q = p5::skew_quad(r, -10.0).to_vec();
            p.add(egui::Shape::convex_polygon(q.iter().map(|v| *v + l.v(5.0, 5.0)).collect(), p5::G3, egui::Stroke::NONE));
            p.add(egui::Shape::convex_polygon(q, p5::B, egui::Stroke::NONE));
            p.galley(l.p(112.0, 27.0) - egui::vec2(0.0, g.size().y / 2.0), g.clone(), p5::N);
            p.galley(l.p(112.0, 27.0) + egui::vec2(g.size().x + l.s(16.0), -k.size().y / 2.0), k, p5::N);
            let resp = ui.interact(r, egui::Id::new("p5_volver_partida_btn"), egui::Sense::click());
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            go = resp.clicked();
        });
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::O)) {
            go = true;
        }
        if go && !muestra {
            p5::sfx::play("abrir");
            self.p5_ov_local.get_or_insert(local && !playing);
            self.back_to_sala(ctx);
        }
    }
}
