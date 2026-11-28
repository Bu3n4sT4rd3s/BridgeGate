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
    /// Colores de la foto (marco degradado).
    palette: Vec<[u8; 3]>,
    /// Marco propio (imagen).
    frame_img: Option<egui::TextureHandle>,
}

/// Anillo degradado alrededor del avatar con los colores de la foto.
fn gradient_ring(p: &egui::Painter, center: Pos2, radius: f32, width: f32, colors: &[Color32]) {
    if colors.is_empty() {
        return;
    }
    let n = 96;
    let col = |t: f32| {
        // recorre los colores y vuelve al primero (sin salto)
        let k = colors.len() as f32;
        let x = (t * k).rem_euclid(k);
        let (i, f) = (x.floor() as usize % colors.len(), x.fract());
        let (a, b) = (colors[i], colors[(i + 1) % colors.len()]);
        Color32::from_rgb(egui::lerp(a.r() as f32..=b.r() as f32, f) as u8, egui::lerp(a.g() as f32..=b.g() as f32, f) as u8, egui::lerp(a.b() as f32..=b.b() as f32, f) as u8)
    };
    for i in 0..n {
        let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
        let (a0, a1) = (t0 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2, t1 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2);
        let p0 = center + Vec2::angled(a0) * radius;
        let p1 = center + Vec2::angled(a1) * radius;
        p.line_segment([p0, p1], egui::Stroke::new(width, col((t0 + t1) / 2.0)));
    }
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
            4 => {
                let cols: Vec<Color32> = if c.palette.is_empty() { vec![accent] } else { c.palette.iter().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect() };
                gradient_ring(ui.painter(), center, r + 5.0, 7.0, &cols);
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
        // marco propio: encima de la foto, algo más grande
        if c.json["frame"].as_u64() == Some(5) {
            if let Some(f) = &c.frame_img {
                let fr = Rect::from_center_size(center, Vec2::splat((r + 16.0) * 2.0));
                ui.painter().image(f.id(), fr, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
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
                let mut parts = Vec::new();
                if let Some(h) = st["hours"].as_u64() {
                    parts.push(tx!("⏱ {h} h jugadas", "⏱ {h} h played"));
                }
                if let Some(g) = st["games"].as_u64() {
                    parts.push(tx!("🎮 {g} juegos", "🎮 {g} games"));
                }
                if let Some(n) = st["sessions"].as_u64() {
                    parts.push(tx!("👥 {n} partidas compartidas", "👥 {n} shared sessions"));
                }
                if !parts.is_empty() {
                    ui.label(parts.join(" · "));
                }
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

    /// Colores de una foto (con caché).
    fn palette_of(&mut self, key: String, bytes: Option<Vec<u8>>) -> Vec<[u8; 3]> {
        if let Some(p) = self.palettes.get(&key) {
            return p.clone();
        }
        let p = bytes.map(|b| profile::palette(&b)).unwrap_or_default();
        self.palettes.insert(key, p.clone());
        p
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
        let (avatar, banner, frame) = if self.profile_dirty {
            let a = profile::avatar().and_then(|png| profile::to_jpeg(&png, 128, 128, 85).ok()).unwrap_or_default();
            (Some(a), Some(profile::banner().unwrap_or_default()), Some(profile::frame_image().unwrap_or_default()))
        } else {
            (None, None, None)
        };
        crate::account::publish_profile(json, avatar, banner, frame);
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
            self.mark_notices_seen();
            self.notices_panel(ui);
        });
        ui.add_space(8.0);
        let me = crate::account::my_name().unwrap_or_else(|| self.prof.name.clone());
        let playing = backend::game_status();
        let playing = if matches!(playing.state.as_str(), "abriendo" | "jugando") { playing.name } else { String::new() };
        let json: serde_json::Value = serde_json::from_str(&profile::public_json(&self.prof, &me, &playing)).unwrap_or_default();
        let avatar = self.avatar_tex(&ctx);
        let banner = profile::banner().and_then(|b| self.bytes_tex(&ctx, format!("mi_banner:{}", self.banner_rev), &b));
        let palette = self.palette_of(format!("mi_foto:{}", self.banner_rev), profile::avatar());
        let frame_img = profile::frame_image().and_then(|b| self.bytes_tex(&ctx, format!("mi_marco:{}", self.banner_rev), &b));
        card_ui(ui, &CardData { name: self.prof.name.clone(), json, avatar, banner, palette, frame_img });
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
                            self.banner_rev += 1;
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
            ui.selectable_value(&mut self.prof.card.frame, 4, tx!("Colores de mi foto", "My photo's colors")).on_hover_text(tx!("Un degradado con los colores que más destacan en tu foto", "A gradient with the colors that stand out in your photo"));
            ui.selectable_value(&mut self.prof.card.frame, 5, tx!("Imagen propia", "Custom image"));
        });
        if self.prof.card.frame == 5 {
            ui.horizontal(|ui| {
                if ui.button(tx!("Elegir imagen del marco…", "Choose frame image…")).clicked() {
                    if let Some(d) = pick_image() {
                        match profile::set_frame_image(&d) {
                            Ok(()) => {
                                self.banner_rev += 1;
                                self.profile_dirty = true;
                            }
                            Err(e) => self.msg = tx!("Esa imagen no vale: {e:#}", "That image can't be used: {e:#}"),
                        }
                    }
                }
                if profile::frame_image().is_some() && ui.button(tx!("Quitar imagen", "Remove image")).clicked() {
                    profile::clear_frame_image();
                    self.banner_rev += 1;
                    self.profile_dirty = true;
                }
            });
            help(ui, tx!("Mejor un PNG con el centro transparente (un aro): se pone encima de tu foto, a 160×160.", "Best a PNG with a transparent center (a ring): it goes on top of your photo, at 160×160."));
        }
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
        ui.add_space(6.0);
        ui.label(RichText::new(tx!("Qué se ve en mi perfil", "What my profile shows")).strong());
        ui.checkbox(&mut self.prof.card.show_game, tx!("A qué estoy jugando", "What I'm playing"));
        help(ui, tx!("Si lo quitas, nadie verá a qué juegas (tampoco tus amigos en su lista).", "If you turn it off, nobody sees what you play (not even friends in their list)."));
        for (k, t) in [
            ("hours", tx!("Horas jugadas", "Hours played")),
            ("games", tx!("Cuántos juegos he jugado", "How many games I've played")),
            ("sessions", tx!("Partidas compartidas", "Shared sessions")),
            ("partners", tx!("Con quién juego más", "Who I play with most")),
            ("fav_game", tx!("Mi juego favorito", "My favorite game")),
        ] {
            let mut on = !self.prof.card.hide.iter().any(|h| h == k);
            if ui.checkbox(&mut on, t).changed() {
                self.prof.card.hide.retain(|h| h != k);
                if !on {
                    self.prof.card.hide.push(k.to_string());
                }
            }
        }
        if (self.prof.name.clone(), self.prof.card.clone()) != before {
            let _ = profile::save_profile(&self.prof);
            self.profile_dirty = true;
        }
        if !self.msg.is_empty() {
            ui.label(&self.msg);
        }
        self.my_sessions_ui(ui, &me);
    }

    /// «Mis partidas»: historial privado (solo en este PC, no se manda al servidor).
    fn my_sessions_ui(&mut self, ui: &mut egui::Ui, me: &str) {
        ui.add_space(12.0);
        ui.separator();
        ui.label(RichText::new(tx!("Mis partidas", "My sessions")).size(17.0).strong());
        ui.label(RichText::new(tx!("🔒 Solo lo ves tú: se guarda en este PC y no aparece en tu perfil público.", "🔒 Only you see this: it's kept on this PC and isn't on your public profile.")).small().weak());
        let list = profile::my_sessions(me);
        if list.is_empty() {
            ui.label(RichText::new(tx!("Aún no hay partidas.", "No sessions yet.")).weak());
            return;
        }
        let week = crate::store::now_secs().saturating_sub(7 * 86400);
        let (n, secs) = list.iter().filter(|x| x.0 >= week).fold((0, 0), |a, x| (a.0 + 1, a.1 + x.1));
        ui.label(tx!("Esta semana: {n} partidas · {}", "This week: {n} sessions · {}", dur(secs)));
        egui::Grid::new("mis_partidas").striped(true).num_columns(4).spacing([14.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new(tx!("Cuándo", "When")).small().strong());
            ui.label(RichText::new(tx!("Dónde y a qué", "Where and what")).small().strong());
            ui.label(RichText::new(tx!("Cuánto", "How long")).small().strong());
            ui.label(RichText::new(tx!("Con quién", "With whom")).small().strong());
            ui.end_row();
            for (start, d, pc, games, players) in list.iter().take(40) {
                ui.label(RichText::new(profile::ago(*start)).small());
                let place = if pc.is_empty() { tx!("En este PC", "On this PC") } else { tx!("En «{pc}»", "On «{pc}»") };
                let what = if games.is_empty() { place } else { format!("{place} · {}", games.join(", ")) };
                ui.label(what);
                ui.label(RichText::new(dur(*d)).small());
                ui.label(RichText::new(if players.is_empty() { tx!("solo", "alone") } else { players.join(", ") }).small());
                ui.end_row();
            }
        });
    }

    // ------------------------------------------------------------ P-51 · perfil de otra persona

    pub(super) fn user_profile_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        let ctx = ui.ctx().clone();
        let p = crate::account::public_profile(user);
        let (json, avatar, banner, frame_img, palette) = match &p {
            Some(p) => {
                let a = p.avatar.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:a:{}", p.version), &b));
                let b = p.banner.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:b:{}", p.version), &b));
                let f = p.frame.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:f:{}", p.version), &b));
                let pal = self.palette_of(format!("perfil:{user}:{}", p.version), p.avatar.clone());
                (p.json.clone(), a, b, f, pal)
            }
            None => {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
                (serde_json::Value::Null, None, None, None, Vec::new())
            }
        };
        let name = json["name"].as_str().filter(|n| !n.is_empty()).map(|n| format!("{n} ({user})")).unwrap_or_else(|| user.to_string());
        card_ui(ui, &CardData { name, json, avatar, banner, palette, frame_img });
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

/// «1 h 20 min», «35 min».
fn dur(secs: u64) -> String {
    let m = secs / 60;
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}
