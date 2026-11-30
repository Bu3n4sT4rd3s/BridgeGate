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
