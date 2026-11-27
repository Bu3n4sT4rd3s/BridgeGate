//! Perfiles personalizables (R7, F-104): mi perfil (P-50) con su edición (P-52) y el perfil de
//! otra persona (P-51). Se publican en el servidor y los ve cualquiera con quien coincidas.

use super::*;
use puente_proto::AccReq;

const GREEN: Color32 = Color32::from_rgb(90, 200, 120);

fn help(ui: &mut egui::Ui, text: String) {
    ui.label(RichText::new(text).small().weak());
    ui.add_space(3.0);
}

fn accent_of(v: &serde_json::Value) -> Color32 {
    let a = v["accent"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x.min(255) as u8).collect::<Vec<_>>()).unwrap_or_default();
    if a.len() == 3 { Color32::from_rgb(a[0], a[1], a[2]) } else { Color32::from_rgb(110, 170, 255) }
}

/// Lo que se dibuja de un perfil.
struct CardData {
    name: String,
    json: serde_json::Value,
    avatar: Option<egui::TextureHandle>,
    banner: Option<egui::TextureHandle>,
}

/// Tarjeta del perfil: banner, avatar con marco, nombre, frase, juego favorito, estadísticas.
fn card_ui(ui: &mut egui::Ui, c: &CardData) {
    let accent = accent_of(&c.json);
    let w = ui.available_width().min(560.0);
    egui::Frame::new().corner_radius(12.0).stroke(egui::Stroke::new(2.0, accent)).inner_margin(0.0).show(ui, |ui| {
        ui.set_width(w);
        // banner (o degradado del color)
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 150.0), Sense::hover());
        if let Some(b) = &c.banner {
            ui.painter().image(b.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        } else {
            ui.painter().rect_filled(rect, CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, accent.gamma_multiply(0.55));
        }
        // avatar con marco, montado sobre el banner
        let center = Pos2::new(rect.left() + 70.0, rect.bottom());
        let r = 46.0;
        match c.json["frame"].as_u64().unwrap_or(0) {
            1 => {
                ui.painter().circle_stroke(center, r + 4.0, egui::Stroke::new(5.0, accent));
            }
            2 => {
                ui.painter().circle_stroke(center, r + 4.0, egui::Stroke::new(5.0, Color32::from_rgb(222, 180, 70)));
                ui.painter().circle_stroke(center, r + 8.0, egui::Stroke::new(1.5, Color32::from_rgb(255, 230, 150)));
            }
            3 => {
                ui.painter().circle_stroke(center, r + 3.0, egui::Stroke::new(3.0, Color32::from_rgb(80, 240, 255)));
                ui.painter().circle_stroke(center, r + 8.0, egui::Stroke::new(2.0, Color32::from_rgb(255, 80, 220)));
            }
            _ => {}
        }
        if let Some(a) = &c.avatar {
            let ar = Rect::from_center_size(center, Vec2::splat(r * 2.0));
            ui.painter().add(egui::epaint::RectShape::filled(ar, CornerRadius::same(r as u8), Color32::WHITE).with_texture(a.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))));
        } else {
            ui.painter().circle_filled(center, r, color_for(&c.name));
            let ini: String = c.name.chars().take(1).collect::<String>().to_uppercase();
            ui.painter().text(center, egui::Align2::CENTER_CENTER, ini, FontId::proportional(36.0), Color32::WHITE);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(130.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(&c.name).size(22.0).strong());
                let phrase = c.json["phrase"].as_str().unwrap_or("");
                if !phrase.is_empty() {
                    ui.label(RichText::new(format!("«{phrase}»")).italics());
                }
            });
        });
        ui.add_space(14.0);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(16, 10)).show(ui, |ui| {
            let playing = c.json["playing"].as_str().unwrap_or("");
            if !playing.is_empty() {
                ui.label(RichText::new(tx!("● Jugando a «{playing}»", "● Playing «{playing}»")).color(GREEN));
            }
            let fav = c.json["fav_game"].as_str().unwrap_or("");
            if !fav.is_empty() {
                ui.label(tx!("★ Juego favorito: {fav}", "★ Favorite game: {fav}"));
            }
            let st = &c.json["stats"];
            if st.is_object() {
                ui.label(tx!(
                    "⏱ {} h jugadas · {} juegos · {} partidas compartidas",
                    "⏱ {} h played · {} games · {} shared sessions",
                    st["hours"].as_u64().unwrap_or(0),
                    st["games"].as_u64().unwrap_or(0),
                    st["sessions"].as_u64().unwrap_or(0)
                ));
                let partners: Vec<&str> = st["partners"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                if !partners.is_empty() {
                    ui.label(tx!("👥 Juega más con: {}", "👥 Plays most with: {}", partners.join(", ")));
                }
            }
            if c.json.is_null() {
                ui.label(RichText::new(tx!("Aún no ha personalizado su perfil.", "Hasn't customized their profile yet.")).weak());
            }
        });
    });
}

impl App {
    /// Textura desde bytes de imagen (caché por clave).
    fn bytes_tex(&mut self, ctx: &egui::Context, key: String, bytes: &[u8]) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(&key) {
            return t.clone();
        }
        let t = image::load_from_memory(bytes).ok().map(|img| {
            let img = img.to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), Default::default())
        });
        self.textures.insert(key, t.clone());
        t
    }

    /// Publica mi perfil en el servidor: al empezar, al cambiarlo y cada 10 min (estadísticas).
    pub(super) fn publish_profile_maybe(&mut self) {
        if self.capture.is_some() {
            return;
        }
        let Some(me) = crate::account::my_name() else { return };
        if !crate::account::online() {
            return;
        }
        let due = self.profile_dirty || self.profile_pub.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if !due {
            return;
        }
        let playing = backend::game_status();
        let playing = if matches!(playing.state.as_str(), "abriendo" | "jugando") { playing.name } else { String::new() };
        let json = profile::public_json(&self.prof, &me, &playing);
        let (avatar, banner) = if self.profile_dirty {
            let a = profile::avatar().and_then(|png| profile::to_jpeg(&png, 128, 128, 85).ok()).unwrap_or_default();
            (Some(a), Some(profile::banner().unwrap_or_default()))
        } else {
            (None, None)
        };
        crate::account::publish_profile(json, avatar, banner);
        self.profile_pub = Some(std::time::Instant::now());
        self.profile_dirty = false;
    }

    /// Abre el perfil de alguien (dentro del overlay si está abierto).
    pub(super) fn open_profile(&mut self, user: String) {
        if user.is_empty() {
            return;
        }
        if self.overlay {
            self.ov_tab = 4;
        }
        let me = crate::account::my_name().unwrap_or_default();
        self.screen = if user.eq_ignore_ascii_case(&me) { Screen::Profile } else { Screen::UserProfile(user) };
    }

    // ------------------------------------------------------------ P-50 · mi perfil

    pub(super) fn profile_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width().min(560.0));
            self.notices_panel(ui);
        });
        ui.add_space(8.0);
        let me = crate::account::my_name().unwrap_or_else(|| self.prof.name.clone());
        let playing = backend::game_status();
        let playing = if matches!(playing.state.as_str(), "abriendo" | "jugando") { playing.name } else { String::new() };
        let json: serde_json::Value = serde_json::from_str(&profile::public_json(&self.prof, &me, &playing)).unwrap_or_default();
        let avatar = self.avatar_tex(&ctx);
        let banner = profile::banner().and_then(|b| self.bytes_tex(&ctx, format!("mi_banner:{}", self.banner_rev), &b));
        card_ui(ui, &CardData { name: self.prof.name.clone(), json, avatar, banner });
        help(ui, tx!("Así te ve cualquiera con quien coincidas en Puente (amigos, gente de tus partidas).", "That's how anyone you meet on Puente sees you (friends, people in your games)."));
        ui.add_space(8.0);
        ui.heading(tx!("Editar perfil", "Edit profile"));
        let before = (self.prof.name.clone(), self.prof.card.clone());
        ui.horizontal(|ui| {
            ui.label(tx!("Nombre:", "Name:"));
            ui.add(egui::TextEdit::singleline(&mut self.prof.name).desired_width(220.0));
        });
        ui.horizontal(|ui| {
            if ui.button(tx!("Cambiar foto…", "Change photo…")).clicked() {
                if let Some(d) = pick_image() {
                    match profile::set_avatar(&d) {
                        Ok(()) => {
                            self.avatar = None;
                            self.profile_dirty = true;
                        }
                        Err(e) => self.msg = tx!("Esa imagen no vale: {e:#}", "That image can't be used: {e:#}"),
                    }
                }
            }
            if ui.button(tx!("Quitar foto", "Remove photo")).clicked() {
                profile::clear_avatar();
                self.avatar = None;
                self.profile_dirty = true;
            }
            if ui.button(tx!("Cambiar fondo…", "Change banner…")).clicked() {
                if let Some(d) = pick_image() {
                    match profile::set_banner(&d) {
                        Ok(()) => {
                            self.banner_rev += 1;
                            self.profile_dirty = true;
                        }
                        Err(e) => self.msg = tx!("Esa imagen no vale: {e:#}", "That image can't be used: {e:#}"),
                    }
                }
            }
            if profile::banner().is_some() && ui.button(tx!("Quitar fondo", "Remove banner")).clicked() {
                profile::clear_banner();
                self.banner_rev += 1;
                self.profile_dirty = true;
            }
        });
        help(ui, tx!("El fondo se recorta a 600×200.", "The banner is cropped to 600×200."));
        ui.horizontal(|ui| {
            ui.label(tx!("Frase:", "Phrase:"));
            ui.add(egui::TextEdit::singleline(&mut self.prof.card.phrase).char_limit(80).hint_text(tx!("p. ej. «¿Una partidita?»", "e.g. «Up for a game?»")).desired_width(320.0));
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Color:", "Color:"));
            let mut c = Color32::from_rgb(self.prof.card.accent[0], self.prof.card.accent[1], self.prof.card.accent[2]);
            if ui.color_edit_button_srgba(&mut c).changed() {
                self.prof.card.accent = [c.r(), c.g(), c.b()];
            }
            ui.label(tx!("Marco de la foto:", "Photo frame:"));
            ui.selectable_value(&mut self.prof.card.frame, 0, tx!("Ninguno", "None"));
            ui.selectable_value(&mut self.prof.card.frame, 1, tx!("De mi color", "My color"));
            ui.selectable_value(&mut self.prof.card.frame, 2, tx!("Dorado", "Gold"));
            ui.selectable_value(&mut self.prof.card.frame, 3, tx!("Neón", "Neon"));
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Juego favorito:", "Favorite game:"));
            let mut names: Vec<String> = self.local.iter().map(|g| g.name.clone()).collect();
            names.sort();
            egui::ComboBox::from_id_salt("fav_game").selected_text(if self.prof.card.fav_game.is_empty() { tx!("(ninguno)", "(none)") } else { self.prof.card.fav_game.clone() }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.prof.card.fav_game, String::new(), tx!("(ninguno)", "(none)"));
                for n in names {
                    ui.selectable_value(&mut self.prof.card.fav_game, n.clone(), n);
                }
            });
        });
        ui.checkbox(&mut self.prof.card.show_game, tx!("Mostrar a qué estoy jugando", "Show what I'm playing"));
        help(ui, tx!("Si lo quitas, nadie verá a qué juegas (tampoco tus amigos en su lista).", "If you turn it off, nobody sees what you play (not even friends in their list)."));
        if (self.prof.name.clone(), self.prof.card.clone()) != before {
            let _ = profile::save_profile(&self.prof);
            self.profile_dirty = true;
        }
        if !self.msg.is_empty() {
            ui.label(&self.msg);
        }
    }

    // ------------------------------------------------------------ P-51 · perfil de otra persona

    pub(super) fn user_profile_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        let ctx = ui.ctx().clone();
        let p = crate::account::public_profile(user);
        let (json, avatar, banner) = match &p {
            Some(p) => {
                let a = p.avatar.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:a:{}", p.version), &b));
                let b = p.banner.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:b:{}", p.version), &b));
                (p.json.clone(), a, b)
            }
            None => {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
                (serde_json::Value::Null, None, None)
            }
        };
        let name = json["name"].as_str().filter(|n| !n.is_empty()).map(|n| format!("{n} ({user})")).unwrap_or_else(|| user.to_string());
        card_ui(ui, &CardData { name, json, avatar, banner });
        ui.add_space(8.0);
        let info = crate::account::info();
        let friend = info.as_ref().and_then(|i| i.friends.iter().find(|f| f.name.eq_ignore_ascii_case(user)).cloned());
        let blocked = info.as_ref().is_some_and(|i| i.blocked.iter().any(|b| b.eq_ignore_ascii_case(user)));
        ui.horizontal_wrapped(|ui| {
            match &friend {
                Some(f) => {
                    ui.label(RichText::new(tx!("👥 Sois amigos", "👥 You're friends")).color(GREEN));
                    for d in f.devices.iter().filter(|d| !d.online && d.wake) {
                        if ui.button(tx!("⏻ Encender «{}»", "⏻ Turn on «{}»", d.label)).clicked() {
                            crate::account::send(AccReq::Wake { device: d.id.clone(), delay_secs: 0 });
                        }
                    }
                    if ui.button(tx!("Quitar de amigos…", "Remove friend…")).clicked() {
                        self.unlink_confirm = Some(format!("amigo:{user}"));
                    }
                }
                None if !blocked => {
                    if ui.button(tx!("➕ Añadir amigo", "➕ Add friend")).clicked() {
                        crate::account::send(AccReq::FriendAdd { name: user.to_string() });
                    }
                }
                None => {}
            }
            if blocked {
                if ui.button(tx!("Desbloquear", "Unblock")).clicked() {
                    crate::account::send(AccReq::Unblock { name: user.to_string() });
                }
            } else if ui.button(tx!("Bloquear…", "Block…")).clicked() {
                self.unlink_confirm = Some(format!("bloquear:{user}"));
            }
            if ui.button(tx!("Accesos a mi PC…", "Access to my PC…")).on_hover_text(tx!("Darle más o menos permisos que a su nivel", "Give them more or fewer permissions than their level")).clicked() {
                self.screen = Screen::Person(user.to_string());
            }
        });
        if let Some(what) = self.unlink_confirm.clone().filter(|w| w.ends_with(&format!(":{user}")) && (w.starts_with("amigo:") || w.starts_with("bloquear:"))) {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                let block = what.starts_with("bloquear:");
                ui.label(if block { tx!("¿Bloquear a {user}? No podrá pedirte amistad ni invitarte.", "Block {user}? They won't be able to friend or invite you.") } else { tx!("¿Quitar a {user} de tus amigos?", "Remove {user} from your friends?") });
                ui.horizontal(|ui| {
                    if ui.button(tx!("Sí", "Yes")).clicked() {
                        crate::account::send(if block { AccReq::Block { name: user.to_string() } } else { AccReq::FriendRemove { name: user.to_string() } });
                        self.unlink_confirm = None;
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
}
