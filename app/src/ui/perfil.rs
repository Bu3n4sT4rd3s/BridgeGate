//! Perfiles personalizables (R7, F-104): mi perfil (P-50) con su edición (P-52) y el perfil de
//! otra persona (P-51). Se publican en el servidor y los ve cualquiera con quien coincidas.

use super::*;
use puente_proto::AccReq;

/// Texturas de fotos: con mipmaps, para que al pintarlas más pequeñas no salgan con dientes.
const SMOOTH: egui::TextureOptions = egui::TextureOptions { magnification: egui::TextureFilter::Linear, minification: egui::TextureFilter::Linear, wrap_mode: egui::TextureWrapMode::ClampToEdge, mipmap_mode: Some(egui::TextureFilter::Linear) };

/// Editor de recorte abierto (foto o fondo del perfil).
pub(super) struct CropEdit {
    banner: bool,
    bytes: Arc<Vec<u8>>,
    /// Tamaño de la imagen (píxeles).
    size: (f32, f32),
    zoom: f32,
    /// Centro de la zona elegida (píxeles de la imagen).
    center: (f32, f32),
    key: String,
    busy: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
}

/// (muestra) el recorte se abre una sola vez.
static MUESTRA_RECORTE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
}

/// Puntos del contorno de un rectángulo redondeado (en el sentido de las agujas del reloj,
/// empezando arriba a la izquierda). `top`/`bottom` = radio de las esquinas de arriba/abajo.
fn rounded_outline(r: Rect, top: f32, bottom: f32) -> Vec<Pos2> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut pts = Vec::new();
    let mut arc = |c: Pos2, rad: f32, a0: f32| {
        if rad <= 0.0 {
            pts.push(c);
            return;
        }
        for i in 0..=8 {
            pts.push(c + Vec2::angled(a0 + FRAC_PI_2 * i as f32 / 8.0) * rad);
        }
    };
    arc(Pos2::new(r.left() + top, r.top() + top), top, PI);
    arc(Pos2::new(r.right() - top, r.top() + top), top, -FRAC_PI_2);
    arc(Pos2::new(r.right() - bottom, r.bottom() - bottom), bottom, 0.0);
    arc(Pos2::new(r.left() + bottom, r.bottom() - bottom), bottom, FRAC_PI_2);
    // los lados largos, en trozos (para que el degradado sea suave)
    let mut out = Vec::new();
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let n = ((b - a).length() / 12.0).ceil().max(1.0) as usize;
        for k in 0..n {
            out.push(a + (b - a) * (k as f32 / n as f32));
        }
    }
    out
}

/// Color en la posición t (0..1) de un degradado que recorre los colores y vuelve al primero.
fn grad_at(colors: &[Color32], t: f32) -> Color32 {
    let k = colors.len() as f32;
    let x = (t * k).rem_euclid(k);
    let (i, f) = (x.floor() as usize % colors.len(), x.fract());
    let (a, b) = (colors[i], colors[(i + 1) % colors.len()]);
    Color32::from_rgb(egui::lerp(a.r() as f32..=b.r() as f32, f) as u8, egui::lerp(a.g() as f32..=b.g() as f32, f) as u8, egui::lerp(a.b() as f32..=b.b() as f32, f) as u8)
}

/// Borde degradado alrededor de la tarjeta.
fn gradient_border(p: &egui::Painter, r: Rect, radius: f32, width: f32, colors: &[Color32]) {
    let pts = rounded_outline(r, radius, radius);
    let n = pts.len();
    for i in 0..n {
        p.line_segment([pts[i], pts[(i + 1) % n]], egui::Stroke::new(width, grad_at(colors, i as f32 / n as f32)));
    }
}

/// Relleno degradado (de izquierda a derecha) con esquinas redondeadas arriba.
fn gradient_fill(p: &egui::Painter, r: Rect, top: f32, colors: &[Color32]) {
    let pts = rounded_outline(r, top, 0.0);
    let mut mesh = egui::Mesh::default();
    let col = |q: Pos2| grad_at(colors, ((q.x - r.left()) / r.width().max(1.0)) * (colors.len() as f32 - 1.0).max(0.0) / colors.len() as f32);
    mesh.colored_vertex(r.center(), col(r.center()));
    for q in &pts {
        mesh.colored_vertex(*q, col(*q));
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Tarjeta del perfil: banner, avatar con marco, nombre, frase, juego favorito, estadísticas.
fn card_ui(ui: &mut egui::Ui, c: &CardData) {
    let accent = accent_of(&c.json);
    // marco del perfil: degradado con los colores de la foto (o su color, si lo ha elegido o no hay foto)
    let colors: Vec<Color32> = if c.json["frame"].as_u64() == Some(2) {
        vec![Color32::from_gray(60), Color32::from_gray(60)]
    } else if c.json["frame"].as_u64() == Some(3) {
        vec![Color32::from_gray(235), Color32::from_gray(150)]
    } else if c.json["frame"].as_u64() == Some(1) || c.palette.is_empty() {
        vec![accent, accent.gamma_multiply(0.6)]
    } else {
        c.palette.iter().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect()
    };
    let w = ui.available_width().min(560.0);
    let card = egui::Frame::new().corner_radius(12.0).inner_margin(0.0).show(ui, |ui| {
        ui.set_width(w);
        // banner (o degradado de los colores)
        // (el fondo se guarda con forma 3:1: se pinta con esa misma forma, sin estirarlo)
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, (w / 3.0).round()), Sense::hover());
        if let Some(b) = &c.banner {
            ui.painter().image(b.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        } else {
            let dim: Vec<Color32> = colors.iter().map(|c| c.gamma_multiply(0.7)).collect();
            gradient_fill(ui.painter(), rect, 12.0, &dim);
        }
        // avatar, montado sobre el banner (con un aro del fondo para separarlo)
        let center = Pos2::new(rect.left() + 70.0, rect.bottom());
        let r = 46.0;
        ui.painter().circle_filled(center, r + 4.0, ui.visuals().panel_fill);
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
            let favs: Vec<&str> = c.json["fav_games"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let fav = if favs.is_empty() { c.json["fav_game"].as_str().unwrap_or("").to_string() } else { favs.join(", ") };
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
    gradient_border(ui.painter(), card.response.rect.shrink(1.5), 12.0, 3.5, &colors);
}

impl App {
    /// Textura desde bytes de imagen (caché por clave). Los GIF animados se animan solos.
    pub(super) fn bytes_tex(&mut self, ctx: &egui::Context, key: String, bytes: &[u8]) -> Option<egui::TextureHandle> {
        if profile::is_gif(bytes) {
            if !self.anims.contains_key(&key) {
                // (decodificar un GIF de 1 MB —hasta 120 imágenes— tarda: en otro hilo, para que la
                // pantalla no se quede congelada mientras; aquí solo se suben las imágenes ya hechas.
                // En la memoria de la gráfica: a lo sumo 60 imágenes y 960 px de ancho)
                let job = self.anim_jobs.entry(key.clone()).or_insert_with(|| {
                    let slot: std::sync::Arc<std::sync::Mutex<Option<Vec<(image::RgbaImage, u32)>>>> = Default::default();
                    let (out, data, ctx) = (slot.clone(), bytes.to_vec(), ctx.clone());
                    std::thread::spawn(move || {
                        let raw = profile::gif_frames(&data, 120);
                        let step = raw.len().div_ceil(60).max(1);
                        let mut merged: Vec<(image::RgbaImage, u32)> = Vec::new();
                        for (i, (img, ms)) in raw.into_iter().enumerate() {
                            if i % step == 0 {
                                merged.push((fit_width(img, 960), ms));
                            } else if let Some(last) = merged.last_mut() {
                                last.1 += ms;
                            }
                        }
                        *out.lock().unwrap() = Some(merged);
                        ctx.request_repaint();
                    });
                    slot
                });
                let done = job.lock().unwrap().take();
                let merged = done?;
                self.anim_jobs.remove(&key);
                // (las de una versión anterior de la misma imagen ya no se verán: fuera de la gráfica)
                if let Some(base) = key.rsplit_once(':').map(|(b, _)| format!("{b}:")) {
                    self.anims.retain(|k, _| !k.starts_with(&base));
                }
                let frames: Vec<(egui::TextureHandle, u32)> = merged
                    .into_iter()
                    .enumerate()
                    .map(|(i, (img, ms))| {
                        let size = [img.width() as usize, img.height() as usize];
                        (ctx.load_texture(format!("{key}#{i}"), egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), SMOOTH), ms)
                    })
                    .collect();
                self.anims.insert(key.clone(), frames);
            }
            let frames = self.anims.get(&key)?;
            if frames.len() > 1 {
                let total: u32 = frames.iter().map(|f| f.1).sum::<u32>().max(1);
                let mut t = (ctx.input(|i| i.time) * 1000.0) as u64 % total as u64;
                for (tex, ms) in frames {
                    if t < *ms as u64 {
                        ctx.request_repaint_after(Duration::from_millis(t.max(15).min(*ms as u64)));
                        return Some(tex.clone());
                    }
                    t -= *ms as u64;
                }
            }
            return frames.first().map(|f| f.0.clone());
        }
        if let Some(t) = self.textures.get(&key) {
            return t.clone();
        }
        let t = image::load_from_memory(bytes).ok().map(|img| {
            let img = fit_width(img.to_rgba8(), 1600);
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), SMOOTH)
        });
        self.textures.insert(key, t.clone());
        t
    }

    /// Colores de una foto (con caché).
    /// Colores del marco del perfil de un usuario (vacío = sin marco), para pintarlo alrededor de
    /// su foto en la sala y el overlay.
    pub(super) fn user_frame(&mut self, user: &str) -> Vec<Color32> {
        if user.is_empty() {
            return Vec::new();
        }
        let me = crate::account::my_name().is_some_and(|m| m.eq_ignore_ascii_case(user));
        // (la foto solo se lee si hace falta calcular sus colores: antes se leía del disco en cada fotograma)
        let (frame, accent, photo, rev): (u64, Color32, Option<std::sync::Arc<Vec<u8>>>, u64) = if me {
            let a = self.prof.card.accent;
            (self.prof.card.frame as u64, Color32::from_rgb(a[0], a[1], a[2]), None, self.banner_rev as u64)
        } else {
            let Some(pp) = crate::account::public_profile(user) else { return Vec::new() };
            (pp.json["frame"].as_u64().unwrap_or(0), accent_of(&pp.json), pp.avatar.clone(), pp.version)
        };
        match frame {
            2 => Vec::new(),
            3 => vec![Color32::from_gray(235), Color32::from_gray(150)],
            1 => vec![accent, accent.gamma_multiply(0.6)],
            _ => {
                let key = format!("marco:{}:{rev}:{}", user.to_lowercase(), photo.as_ref().map(|p| p.len()).unwrap_or(0));
                let pal = self.palette_of(key, || if me { profile::avatar() } else { photo.map(|p| p.to_vec()) });
                if pal.is_empty() { vec![accent, accent.gamma_multiply(0.6)] } else { pal.iter().map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect() }
            }
        }
    }

    pub(super) fn palette_of(&mut self, key: String, bytes: impl FnOnce() -> Option<Vec<u8>>) -> Vec<[u8; 3]> {
        if let Some(p) = self.palettes.get(&key) {
            return p.clone();
        }
        let p = bytes().map(|b| profile::palette(&b)).unwrap_or_default();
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
        // Mis PCs comparten perfil: si en otro se ha editado después, se copia aquí antes de publicar
        // (si no, cada PC publicaría el suyo y se pisarían).
        if self.profile_check.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.profile_check = Some(std::time::Instant::now());
            let srv = crate::account::public_profile(&me);
            match srv {
                // (las imágenes llegan justo detrás del texto: se espera un momento)
                Some(pp) if pp.at.elapsed() > Duration::from_secs(2) => {
                    let edited = pp.json["edited"].as_u64().unwrap_or(0);
                    if edited > self.prof.edited {
                        self.adopt_profile(&pp, edited);
                    }
                    self.profile_synced = true;
                }
                Some(_) => {}
                None if self.profile_wait.get_or_insert_with(std::time::Instant::now).elapsed() > Duration::from_secs(20) => self.profile_synced = true,
                None => {}
            }
        }
        if !self.profile_synced {
            return;
        }
        // (nombre sin tocar —el del PC, el de por defecto—: el de la cuenta)
        if self.prof.name.trim().is_empty() || self.prof.name == crate::store::computer_name() {
            self.prof.name = me.clone();
            let _ = profile::save_profile(&self.prof);
            self.profile_edited();
        }
        // (el juego cambia: se publica ya, no a los 10 min; como mucho cada 15 s)
        static LAST_PLAYING: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
        let playing = backend::game_presence();
        let changed = *LAST_PLAYING.lock().unwrap() != playing && self.profile_pub.is_none_or(|t| t.elapsed() > Duration::from_secs(15));
        let due = self.profile_dirty || changed || self.profile_pub.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
        if !due {
            return;
        }
        *LAST_PLAYING.lock().unwrap() = playing.clone();
        let json = profile::public_json(&self.prof, &me, &playing);
        let (avatar, banner, frame) = if self.profile_dirty {
            // (los GIF van tal cual; el marco propio ya no existe: se borra el que hubiera)
            let a = profile::avatar().and_then(|d| if profile::is_gif(&d) { Some(d) } else { profile::to_jpeg(&d, 256, 256, 88).ok() }).unwrap_or_default();
            (Some(a), Some(profile::banner().unwrap_or_default()), Some(Vec::new()))
        } else {
            (None, None, None)
        };
        crate::account::publish_profile(json, avatar, banner, frame);
        self.profile_pub = Some(std::time::Instant::now());
        self.profile_dirty = false;
    }

    /// Abre el editor para elegir qué parte de la imagen se ve (foto o fondo).
    pub(super) fn open_crop(&mut self, bytes: Vec<u8>, banner: bool) {
        match profile::image_size(&bytes) {
            Some((w, h)) if w >= 8 && h >= 8 => {
                self.crop_seq += 1;
                self.crop = Some(CropEdit { banner, bytes: Arc::new(bytes), size: (w as f32, h as f32), zoom: 1.0, center: (w as f32 / 2.0, h as f32 / 2.0), key: format!("recorte:{}", self.crop_seq), busy: None });
            }
            _ => self.msg = tx!("Esa imagen no se puede abrir", "That image can't be opened"),
        }
    }

    /// El editor (como el de Discord): la imagen entera, arrastrar para moverla, rueda o barra para
    /// el zoom, y al lado cómo quedará en el perfil.
    pub(super) fn crop_window(&mut self, ctx: &egui::Context) {
        if self.crop.is_none() {
            if let Some(path) = std::env::var_os("PUENTE_P5_RECORTE").filter(|_| !MUESTRA_RECORTE.swap(true, std::sync::atomic::Ordering::Relaxed)) {
                if let Ok(d) = std::fs::read(path) {
                    self.open_crop(d, false);
                }
            }
        }
        let Some(mut c) = self.crop.take() else {
            self.p5_crop = None;
            return;
        };
        // (guardando: en otro hilo, los GIF tardan un poco)
        if let Some(rx) = &c.busy {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    if !c.banner {
                        self.avatar = None;
                    }
                    self.banner_rev += 1;
                    self.profile_edited();
                    return;
                }
                Ok(Err(e)) => {
                    self.msg = tx!("Esa imagen no vale: {e}", "That image can't be used: {e}");
                    return;
                }
                Err(_) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
        }
        let aspect = if c.banner { 3.0 } else { 1.0 };
        let (iw, ih) = c.size;
        // zona que se ve con zoom 1: lo más grande con esa forma que cabe en la imagen
        let (bw, bh) = if iw / ih > aspect { (ih * aspect, ih) } else { (iw, iw / aspect) };
        let clamp = |c: &mut CropEdit| {
            c.zoom = c.zoom.clamp(1.0, 8.0);
            let (cw, ch) = (bw / c.zoom, bh / c.zoom);
            c.center.0 = c.center.0.clamp(cw / 2.0, iw - cw / 2.0);
            c.center.1 = c.center.1.clamp(ch / 2.0, ih - ch / 2.0);
        };
        clamp(&mut c);
        let tex = self.bytes_tex(ctx, c.key.clone(), &c.bytes.clone());
        if p5_style() {
            use p5::recorte::Act;
            let level = super::perfil_p5::xp_of("").and_then(|x| x["level"].as_u64()).unwrap_or(1);
            let data = p5::recorte::Data { banner: c.banner, tex: tex.as_ref(), size: (iw, ih), base: (bw, bh), zoom: c.zoom, center: c.center, gif: profile::is_animated_gif(&c.bytes), busy: c.busy.is_some(), name: if self.prof.name.is_empty() || std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "JUGADOR".into() } else { self.prof.name.clone() }, level, other: None };
            let view = self.p5_crop.get_or_insert_with(p5::recorte::Recorte::new);
            match view.ui(ctx, ctx.content_rect(), &data) {
                None => {}
                Some(Act::Move(x, y)) => c.center = (x, y),
                Some(Act::Zoom(z)) => c.zoom = z,
                Some(Act::Center) => {
                    c.center = (iw / 2.0, ih / 2.0);
                    c.zoom = 1.0;
                }
                Some(Act::Other) => {
                    if let Some(d) = pick_image() {
                        self.p5_crop = None;
                        self.open_crop(d, c.banner);
                        return;
                    }
                }
                Some(Act::Close) => {
                    self.p5_crop = None;
                    return;
                }
                Some(Act::Save) if c.busy.is_none() => {
                    let (cw, ch) = (bw / c.zoom, bh / c.zoom);
                    let crop = [(c.center.0 - cw / 2.0) / iw, (c.center.1 - ch / 2.0) / ih, cw / iw, ch / ih];
                    let (bytes, banner) = (c.bytes.clone(), c.banner);
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let r = if banner { profile::set_banner_crop(&bytes, Some(crop)) } else { profile::set_avatar_crop(&bytes, Some(crop)) };
                        let _ = tx.send(r.map_err(|e| format!("{e:#}")));
                    });
                    c.busy = Some(rx);
                }
                Some(Act::Save) => {}
            }
            clamp(&mut c);
            self.crop = Some(c);
            return;
        }
        let mut open = true;
        let (mut ok, mut cancel) = (false, false);
        egui::Window::new(if c.banner { tx!("Ajustar el fondo", "Adjust the banner") } else { tx!("Ajustar la foto", "Adjust the photo") })
            .id(egui::Id::new("editor_recorte"))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                // (fondo: la vista previa va debajo y al tamaño real de la tarjeta)
                let layout = if c.banner { egui::Layout::top_down(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                ui.with_layout(layout, |ui| {
                    // ---- la imagen entera, con la zona elegida resaltada
                    let frame = if c.banner { Vec2::new(480.0, 160.0) } else { Vec2::new(300.0, 300.0) };
                    let canvas = frame + Vec2::splat(80.0);
                    let (rect, resp) = ui.allocate_exact_size(canvas, Sense::drag());
                    let p = ui.painter_at(rect);
                    p.rect_filled(rect, 6.0, Color32::from_gray(20));
                    let (cw, _) = (bw / c.zoom, bh / c.zoom);
                    let scale = frame.x / cw;
                    let fr = egui::Rect::from_center_size(rect.center(), frame);
                    let img_rect = egui::Rect::from_min_size(fr.center() - Vec2::new(c.center.0, c.center.1) * scale, Vec2::new(iw, ih) * scale);
                    if let Some(t) = &tex {
                        p.image(t.id(), img_rect, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    // lo de fuera, oscurecido
                    let dark = Color32::from_black_alpha(150);
                    p.rect_filled(egui::Rect::from_min_max(rect.min, Pos2::new(rect.max.x, fr.min.y)), 0.0, dark);
                    p.rect_filled(egui::Rect::from_min_max(Pos2::new(rect.min.x, fr.max.y), rect.max), 0.0, dark);
                    p.rect_filled(egui::Rect::from_min_max(Pos2::new(rect.min.x, fr.min.y), Pos2::new(fr.min.x, fr.max.y)), 0.0, dark);
                    p.rect_filled(egui::Rect::from_min_max(Pos2::new(fr.max.x, fr.min.y), Pos2::new(rect.max.x, fr.max.y)), 0.0, dark);
                    if c.banner {
                        p.rect_stroke(fr, 0.0, egui::Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
                    } else {
                        p.circle_stroke(fr.center(), frame.x / 2.0, egui::Stroke::new(2.0, Color32::WHITE));
                        p.rect_stroke(fr, 0.0, egui::Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Outside);
                    }
                    if resp.dragged() {
                        let d = resp.drag_delta() / scale;
                        c.center.0 -= d.x;
                        c.center.1 -= d.y;
                    }
                    if resp.hovered() {
                        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                        if scroll != 0.0 {
                            c.zoom *= (scroll * 0.003).exp();
                        }
                    }
                    let resp = resp.on_hover_cursor(egui::CursorIcon::Grab);
                    let _ = resp;
                    ui.add_space(12.0);
                    // ---- vista previa
                    ui.vertical(|ui| {
                        ui.label(RichText::new(tx!("Así se verá", "How it will look")).strong());
                        let (cw, ch) = (bw / c.zoom, bh / c.zoom);
                        let uv = egui::Rect::from_min_size(Pos2::new((c.center.0 - cw / 2.0) / iw, (c.center.1 - ch / 2.0) / ih), Vec2::new(cw / iw, ch / ih));
                        if let Some(t) = &tex {
                            if c.banner {
                                let (r, _) = ui.allocate_exact_size(Vec2::new(560.0, 187.0), Sense::hover());
                                egui::Image::from_texture(t).uv(uv).corner_radius(8.0).paint_at(ui, r);
                            } else {
                                for d in [96.0, 48.0, 26.0] {
                                    let (r, _) = ui.allocate_exact_size(Vec2::splat(d), Sense::hover());
                                    egui::Image::from_texture(t).uv(uv).corner_radius(d / 2.0).paint_at(ui, r);
                                }
                            }
                        }
                        ui.add_space(10.0);
                        ui.label(tx!("Zoom", "Zoom"));
                        ui.add(egui::Slider::new(&mut c.zoom, 1.0..=8.0).logarithmic(true).show_value(false));
                        help(ui, tx!("Arrastra la imagen para moverla; la rueda del ratón también hace zoom.", "Drag the image to move it; the mouse wheel zooms too."));
                        if profile::is_animated_gif(&c.bytes) {
                            help(ui, tx!("GIF animado: se recorta entero (todas sus imágenes).", "Animated GIF: the whole animation is cropped."));
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if c.busy.is_some() {
                                ui.spinner();
                                ui.label(tx!("Guardando…", "Saving…"));
                            } else {
                                ok = ui.button(RichText::new(tx!("✔ Aplicar", "✔ Apply")).strong()).clicked();
                                cancel = ui.button(tx!("Cancelar", "Cancel")).clicked();
                            }
                        });
                    });
                });
            });
        clamp(&mut c);
        if !open || cancel {
            return; // (se descarta)
        }
        if ok && c.busy.is_none() {
            let (cw, ch) = (bw / c.zoom, bh / c.zoom);
            let crop = [(c.center.0 - cw / 2.0) / iw, (c.center.1 - ch / 2.0) / ih, cw / iw, ch / ih];
            let (bytes, banner) = (c.bytes.clone(), c.banner);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let r = if banner { profile::set_banner_crop(&bytes, Some(crop)) } else { profile::set_avatar_crop(&bytes, Some(crop)) };
                let _ = tx.send(r.map_err(|e| format!("{e:#}")));
            });
            c.busy = Some(rx);
        }
        self.crop = Some(c);
    }

    /// He cambiado mi perfil desde este PC: pasa a ser el de todos mis PCs.
    pub(super) fn profile_edited(&mut self) {
        self.prof.edited = crate::store::now_secs();
        let _ = profile::save_profile(&self.prof);
        self.profile_dirty = true;
    }

    /// Copia aquí el perfil que se editó en otro de mis PCs (nombre, tarjeta, foto y fondo).
    fn adopt_profile(&mut self, pp: &crate::account::PublicProfile, edited: u64) {
        let j = &pp.json;
        if let Some(n) = j["name"].as_str().filter(|n| !n.trim().is_empty()) {
            self.prof.name = n.to_string();
        }
        let c = &mut self.prof.card;
        if let Some(x) = j["phrase"].as_str() {
            c.phrase = x.to_string();
        }
        if let Some(a) = j["accent"].as_array().filter(|a| a.len() == 3) {
            c.accent = [0, 1, 2].map(|i| a[i].as_u64().unwrap_or(0).min(255) as u8);
        }
        if let Some(x) = j["frame"].as_u64() {
            c.frame = x as u8;
        }
        if let Some(x) = j["show_game"].as_bool() {
            c.show_game = x;
        }
        if let Some(h) = j["hide"].as_array() {
            c.hide = h.iter().filter_map(|x| x.as_str().map(String::from)).collect();
        }
        if !c.hide.iter().any(|h| h == "fav_game") {
            if let Some(x) = j["fav_game"].as_str() {
                c.fav_game = x.to_string();
            }
            if let Some(v) = j["fav_games"].as_array() {
                c.favs = v.iter().filter_map(|x| x.as_str().map(String::from)).take(3).collect();
            }
            if let Some(v) = j["showcase"].as_array() {
                c.showcase = v.iter().filter_map(|x| x.as_str().map(String::from)).take(6).collect();
            }
        }
        match pp.avatar.as_deref().filter(|a| !a.is_empty()) {
            Some(a) => {
                let _ = profile::set_avatar(a);
            }
            None => profile::clear_avatar(),
        }
        match pp.banner.as_deref().filter(|b| !b.is_empty()) {
            Some(b) => {
                let _ = profile::set_banner(b);
            }
            None => profile::clear_banner(),
        }
        self.prof.edited = edited;
        let _ = profile::save_profile(&self.prof);
        self.avatar = None;
        self.banner_rev += 1;
        self.profile_dirty = false;
        tracing::info!("perfil copiado del servidor (editado en otro de mis PCs)");
    }

    /// Abre el perfil de alguien (dentro del overlay si está abierto).
    pub(super) fn open_profile(&mut self, user: String) {
        if user.is_empty() {
            return;
        }
        if self.overlay {
            // (la pestaña «Puente» del overlay: la 4 en el remoto y la 2 en el de la sesión local)
            self.ov_tab = if self.overlay_local { 2 } else { 4 };
        }
        let me = crate::account::my_name().unwrap_or_default();
        if !user.eq_ignore_ascii_case(&me) {
            crate::account::refresh_profile(&user);
        }
        self.screen = if user.eq_ignore_ascii_case(&me) { Screen::Profile } else { Screen::UserProfile(user) };
    }

    // ------------------------------------------------------------ P-50 · mi perfil

    pub(super) fn profile_screen(&mut self, ui: &mut egui::Ui) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        let ctx = ui.ctx().clone();
        self.crop_window(&ctx);
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            ui.set_width(ui.available_width().min(560.0));
            self.mark_notices_seen();
            self.notices_panel(ui);
        });
        ui.add_space(8.0);
        let me = crate::account::my_name().unwrap_or_else(|| self.prof.name.clone());
        let playing = backend::game_presence();
        let json: serde_json::Value = serde_json::from_str(&profile::public_json(&self.prof, &me, &playing)).unwrap_or_default();
        let (my_a, my_b) = self.my_images();
        let avatar = my_a.and_then(|b| self.bytes_tex(&ctx, format!("mi_foto:{}", self.banner_rev), &b));
        let banner = my_b.and_then(|b| self.bytes_tex(&ctx, format!("mi_banner:{}", self.banner_rev), &b));
        let palette = self.palette_of(format!("mi_foto:{}", self.banner_rev), profile::avatar);
        card_ui(ui, &CardData { name: self.prof.name.clone(), json, avatar, banner, palette });
        xp_ui(ui, "", true);
        help(ui, tx!("Así te ve cualquiera con quien coincidas en Bridge;Gate (amigos, gente de tus partidas).", "That's how anyone you meet on Bridge;Gate sees you (friends, people in your sessions)."));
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
                    self.open_crop(d, false);
                }
            }
            if ui.button(tx!("Quitar foto", "Remove photo")).clicked() {
                profile::clear_avatar();
                self.avatar = None;
                self.banner_rev += 1;
                self.profile_edited();
            }
            if ui.button(tx!("Cambiar fondo…", "Change banner…")).clicked() {
                if let Some(d) = pick_image() {
                    self.open_crop(d, true);
                }
            }
            if self.my_images().1.is_some() && ui.button(tx!("Quitar fondo", "Remove banner")).clicked() {
                profile::clear_banner();
                self.banner_rev += 1;
                self.profile_edited();
            }
        });
        help(ui, tx!("Al elegir la foto o el fondo puedes moverlos y hacer zoom. Pueden ser GIF animados (si son muy grandes, se achican).", "When picking the photo or banner you can move and zoom them. They can be animated GIFs (shrunk if too big)."));
        ui.horizontal(|ui| {
            ui.label(tx!("Frase:", "Phrase:"));
            ui.add(egui::TextEdit::singleline(&mut self.prof.card.phrase).char_limit(80).hint_text(tx!("p. ej. «¿Una partidita?»", "e.g. «Up for a game?»")).desired_width(320.0));
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Marco del perfil:", "Profile frame:"));
            let mine = self.prof.card.frame == 1;
            if ui.selectable_label(!mine, tx!("Colores de mi foto", "My photo's colors")).on_hover_text(tx!("Un degradado con los colores que más destacan en tu foto", "A gradient with the colors that stand out in your photo")).clicked() {
                self.prof.card.frame = 0;
            }
            if ui.selectable_label(mine, tx!("De un color", "One color")).clicked() {
                self.prof.card.frame = 1;
            }
            if mine || self.my_images().0.is_none() {
                let mut c = Color32::from_rgb(self.prof.card.accent[0], self.prof.card.accent[1], self.prof.card.accent[2]);
                if ui.color_edit_button_srgba(&mut c).changed() {
                    self.prof.card.accent = [c.r(), c.g(), c.b()];
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Juego favorito:", "Favorite game:"));
            let mut names: Vec<String> = self.local.iter().map(|g| g.name.clone()).collect();
            names.sort();
            let old_fav = self.prof.card.fav_game.clone();
            egui::ComboBox::from_id_salt("fav_game").selected_text(if self.prof.card.fav_game.is_empty() { tx!("(ninguno)", "(none)") } else { self.prof.card.fav_game.clone() }).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.prof.card.fav_game, String::new(), tx!("(ninguno)", "(none)"));
                for n in names {
                    ui.selectable_value(&mut self.prof.card.fav_game, n.clone(), n);
                }
            });
            if self.prof.card.fav_game != old_fav {
                let n = self.prof.card.fav_game.clone();
                self.prof.card.set_favorite(0, n);
            }
        });
        ui.add_space(6.0);
        ui.label(RichText::new(tx!("Qué se ve en mi perfil", "What my profile shows")).strong());
        ui.checkbox(&mut self.prof.card.show_game, tx!("A qué estoy jugando", "What I'm playing"));
        help(ui, tx!("Si lo quitas, nadie verá a qué juegas (tampoco tus amigos en su lista).", "If you turn it off, nobody sees what you play (not even friends in their list)."));
        for (k, t) in [
            ("hours", tx!("Horas jugadas", "Hours played")),
            ("games", tx!("Mis juegos", "My games")),
            ("sessions", tx!("Partidas", "Sessions")),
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
            self.profile_edited();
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

    /// «Estas son tus cuentas»: lo que Puente encuentra en el PC (Steam, RetroArch, tiendas), para
    /// conectarlo todo de una vez. Se enseña una vez; luego está en Mi perfil › Plataformas.
    pub(super) fn accounts_window(&mut self, ctx: &egui::Context) {
        if self.prof.xp_cuentas || matches!(self.conn, Conn::Playing) || crate::account::my_name().is_none() || super::p5_style() {
            return;
        }
        let Some(x) = crate::xp::get("") else { return };
        let Some(d) = crate::xp::detected() else { return };
        let (linked_steam, linked_ra) = (!x["platforms"]["steam"].is_null(), !x["platforms"]["ra"].is_null());
        if !((d.steam.is_some() && !linked_steam) || (d.ra.is_some() && !linked_ra)) {
            return;
        }
        let mut close = None;
        egui::Window::new(tx!("Estas son tus cuentas", "These are your accounts")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(tx!("Bridge;Gate las ha encontrado en este PC. Al conectarlas, tus horas, juegos y logros cuentan para tu nivel y tus medallas.", "Bridge;Gate found them on this PC. Once connected, your hours, games and achievements count towards your level and badges."));
            ui.add_space(6.0);
            accounts_list(ui, &d, linked_steam, linked_ra);
            ui.add_space(4.0);
            ui.label(RichText::new(tx!("Cada cuenta de una plataforma solo puede estar en una cuenta de Bridge;Gate. Puedes cambiarlo cuando quieras en Mi perfil › Plataformas.", "Each platform account can only be in one Bridge;Gate account. You can change it anytime in My profile › Platforms.")).small().weak());
            ui.horizontal(|ui| {
                if ui.button(RichText::new(tx!("Conectar", "Connect")).strong()).clicked() {
                    close = Some(true);
                }
                if ui.button(tx!("Ahora no", "Not now")).clicked() {
                    close = Some(false);
                }
            });
        });
        if let Some(c) = close {
            if c {
                crate::xp::link_detected(&d, linked_steam, linked_ra);
            }
            self.prof.xp_cuentas = true;
            let _ = profile::save_profile(&self.prof);
        }
    }

    // ------------------------------------------------------------ P-51 · perfil de otra persona

    pub(super) fn user_profile_screen(&mut self, ui: &mut egui::Ui, user: &str) {
        p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones)
        let ctx = ui.ctx().clone();
        let p = crate::account::public_profile(user);
        let (json, avatar, banner, palette) = match &p {
            Some(p) => {
                let a = p.avatar.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:a:{}", p.version), &b));
                let b = p.banner.clone().and_then(|b| self.bytes_tex(&ctx, format!("perfil:{user}:b:{}", p.version), &b));
                let pal = self.palette_of(format!("perfil:{user}:{}", p.version), || p.avatar.as_ref().map(|a| a.to_vec()));
                (p.json.clone(), a, b, pal)
            }
            None => {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
                (serde_json::Value::Null, None, None, Vec::new())
            }
        };
        let name = json["name"].as_str().filter(|n| !n.is_empty()).map(|n| format!("{n} ({user})")).unwrap_or_else(|| user.to_string());
        card_ui(ui, &CardData { name, json, avatar, banner, palette });
        xp_ui(ui, user, false);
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
                self.person_from_profile = true;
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

/// Nivel, barra de XP, medallas y (en el mío) de dónde sale la XP.
fn xp_ui(ui: &mut egui::Ui, user: &str, mine: bool) {
    let Some(x) = crate::xp::get(user) else {
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        return;
    };
    let (xp, lvl, from, to) = (x["xp"].as_u64().unwrap_or(0), x["level"].as_u64().unwrap_or(1), x["from"].as_u64().unwrap_or(0), x["to"].as_u64().unwrap_or(1));
    ui.add_space(6.0);
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width().min(560.0));
        ui.horizontal(|ui| {
            ui.label(RichText::new(tx!("Nivel {lvl}", "Level {lvl}")).size(20.0).strong());
            ui.label(RichText::new(format!("👑 {} · {}", tx!("Rango {}/{}", "Rank {}/{}", x["rank"], x["ranks"]), x["rank_name"].as_str().unwrap_or(""))).strong())
                .on_hover_text(match x["rank_next"].as_u64() {
                    Some(n) => tx!("Siguiente rango en el nivel {n}", "Next rank at level {n}"),
                    None => tx!("Rango máximo", "Top rank"),
                });
            let frac = if to > from { (xp.saturating_sub(from)) as f32 / (to - from) as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(frac.clamp(0.0, 1.0)).desired_width(220.0).text(format!("{xp} / {to} XP")));
        });
        let badges: Vec<serde_json::Value> = x["badges"].as_array().cloned().unwrap_or_default();
        let got: Vec<&serde_json::Value> = badges.iter().filter(|b| b["tier"].as_u64().unwrap_or(0) > 0).collect();
        // (las de sagas concretas son secretas: no se ven ni se cuentan hasta conseguirlas)
        let secret = |b: &serde_json::Value| b["group"] == "saga" && b["tier"].as_u64().unwrap_or(0) == 0;
        let total = badges.iter().filter(|b| !secret(b)).count();
        ui.label(RichText::new(tx!("🏅 Medallas: {} de {}", "🏅 Badges: {} of {}", got.len(), total)).strong());
        ui.horizontal_wrapped(|ui| {
            for b in &badges {
                let (tier, tiers) = (b["tier"].as_u64().unwrap_or(0) as u8, b["tiers"].as_u64().unwrap_or(1) as u8);
                // (las de género/saga bloqueadas solo si ya hay algo de progreso: son muchas)
                if tier == 0 && (!mine || secret(b) || (!b["group"].is_null() && b["value"].as_u64().unwrap_or(0) == 0)) {
                    continue;
                }
                let name = b["name"].as_str().unwrap_or("");
                let color = match (tier, tiers) {
                    (0, _) => Color32::from_gray(110),
                    (_, 1) => Color32::from_rgb(230, 190, 60),
                    (1, _) => Color32::from_rgb(205, 127, 50),
                    (2, _) => Color32::from_rgb(192, 192, 200),
                    _ => Color32::from_rgb(230, 190, 60),
                };
                let mut tip = b["desc"].as_str().unwrap_or("").to_string();
                if let Some(next) = b["next"].as_u64() {
                    tip.push_str(&format!("\n{} / {next}", b["value"].as_u64().unwrap_or(0)));
                }
                let text = format!("{}{name}{}", if tier == 0 { "🔒 " } else { "🏅 " }, crate::xp::tier_name(tier, tiers));
                ui.label(RichText::new(text).small().color(color)).on_hover_text(tip);
            }
        });
        if mine {
            xp_tasks_ui(ui, &x["tasks"]);
            xp_platforms_ui(ui, &x);
            xp_ranking_ui(ui);
            if let Some(l) = x["ledger"].as_array().filter(|l| !l.is_empty()) {
                egui::CollapsingHeader::new(tx!("De dónde sale tu XP", "Where your XP comes from")).id_salt("xp_ledger").show(ui, |ui| {
                    for e in l.iter().take(40) {
                        ui.label(RichText::new(format!("+{} · {} · {}", e["xp"].as_u64().unwrap_or(0), e["text"].as_str().unwrap_or(""), profile::ago(e["ts"].as_u64().unwrap_or(0)))).small());
                    }
                });
            }
        }
    });
}

/// Tareas de hoy y de la semana, con la racha.
fn xp_tasks_ui(ui: &mut egui::Ui, t: &serde_json::Value) {
    if t.is_null() {
        return;
    }
    ui.add_space(6.0);
    let streak = t["streak"].as_u64().unwrap_or(0);
    let bonus = t["bonus"].as_u64().unwrap_or(0);
    let mut head = tx!("🎯 Tareas", "🎯 Tasks");
    if streak > 0 {
        head += &tx!(" · 🔥 racha de {streak} días", " · 🔥 {streak}-day streak");
    }
    if bonus > 0 {
        head += &format!(" (+{bonus} %)");
    }
    ui.label(RichText::new(head).strong());
    for (title, key) in [(tx!("Hoy", "Today"), "daily"), (tx!("Esta semana", "This week"), "weekly")] {
        ui.label(RichText::new(title).small().weak());
        for task in t[key].as_array().into_iter().flatten() {
            let done = task["done"].as_bool().unwrap_or(false);
            let (pr, tg) = (task["progress"].as_u64().unwrap_or(0), task["target"].as_u64().unwrap_or(1));
            let unit = if task["min"].as_bool().unwrap_or(false) { " min" } else { "" };
            ui.horizontal(|ui| {
                ui.label(if done { "✅" } else { "⬜" });
                ui.label(task["text"].as_str().unwrap_or(""));
                if !done {
                    ui.add(egui::ProgressBar::new(pr as f32 / tg.max(1) as f32).desired_width(90.0).text(format!("{pr}/{tg}{unit}")));
                }
                ui.label(RichText::new(format!("+{} XP", task["xp"].as_u64().unwrap_or(0))).small().weak());
            });
        }
    }
}

/// Las cuentas encontradas en el PC, una por línea.
fn accounts_list(ui: &mut egui::Ui, d: &crate::xp::Detected, linked_steam: bool, linked_ra: bool) {
    let done = |l: bool| if l { tx!(" ✅ conectada", " ✅ connected") } else { String::new() };
    if let Some((_, name)) = &d.steam {
        ui.label(format!("🎮 Steam: {name}{}", done(linked_steam)));
    }
    if let Some(u) = &d.ra {
        ui.label(format!("🏆 RetroAchievements: {u}{}", done(linked_ra)));
    }
    for (store, n) in d.stores.iter().filter(|(s, n)| s != "Steam" && *n > 0) {
        ui.label(tx!("📦 {store}: {n} juegos (se cuentan solos)", "📦 {store}: {n} games (counted automatically)"));
    }
}

/// Steam, RetroAchievements y privacidad.
fn xp_platforms_ui(ui: &mut egui::Ui, x: &serde_json::Value) {
    egui::CollapsingHeader::new(tx!("🔗 Plataformas y privacidad", "🔗 Platforms and privacy")).id_salt("xp_plat").show(ui, |ui| {
        let pl = &x["platforms"];
        // lo encontrado en este PC y aún sin conectar
        if let Some(d) = crate::xp::detected() {
            let (ls, lr) = (!pl["steam"].is_null(), !pl["ra"].is_null());
            if (d.steam.is_some() && !ls) || (d.ra.is_some() && !lr) {
                ui.label(RichText::new(tx!("En este PC hay:", "On this PC:")).strong());
                accounts_list(ui, &d, ls, lr);
                if ui.button(tx!("Conectar lo encontrado", "Connect what was found")).clicked() {
                    crate::xp::link_detected(&d, ls, lr);
                }
                ui.separator();
            }
        }
        let ago = |t: u64| if t == 0 { tx!("aún no", "not yet") } else { profile::ago(t) };
        // Steam
        let st = &pl["steam"];
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Steam").strong());
            if st.is_null() {
                if ui.button(tx!("Conectar Steam", "Connect Steam")).on_hover_text(tx!("Se abre la página oficial de Steam para iniciar sesión. Tu perfil y los detalles de juegos tienen que ser públicos.", "Steam's official sign-in page opens. Your profile and game details must be public.")).clicked() {
                    crate::xp::connect_steam();
                }
            } else {
                let status = st["status"].as_str().unwrap_or("");
                let text = match status {
                    "ok" => tx!("{} juegos · {} h · {} logros · actualizado {}", "{} games · {} h · {} achievements · updated {}", st["games"], st["hours"], st["ach"], ago(st["last_sync"].as_u64().unwrap_or(0))),
                    "privado" => tx!("⚠ tu perfil de Steam es privado: en Steam › Perfil › Editar perfil › Privacidad, pon «Perfil» y «Detalles de juegos» en Público", "⚠ your Steam profile is private: in Steam › Profile › Edit profile › Privacy, set «Profile» and «Game details» to Public"),
                    "sincronizando" => tx!("leyendo tus juegos y logros… (la primera vez puede tardar unos minutos)", "reading your games and achievements… (the first time can take a few minutes)"),
                    e => e.to_string(),
                };
                ui.label(RichText::new(text).small());
                if ui.small_button(tx!("Desconectar", "Disconnect")).clicked() {
                    crate::xp::command("unlink", "", "steam", false);
                }
            }
        });
        // RetroAchievements
        let ra = &pl["ra"];
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("RetroAchievements").strong());
            if ra.is_null() {
                let id = egui::Id::new("xp_ra_fields");
                let (mut u, mut k): (String, String) = ui.data_mut(|d| d.get_temp(id).unwrap_or_default());
                ui.add(egui::TextEdit::singleline(&mut u).hint_text(tx!("usuario", "username")).desired_width(110.0));
                ui.add(egui::TextEdit::singleline(&mut k).hint_text(tx!("clave de la web (Ajustes › Keys)", "web API key (Settings › Keys)")).password(true).desired_width(170.0));
                if ui.add_enabled(!u.trim().is_empty() && !k.trim().is_empty(), egui::Button::new(tx!("Conectar", "Connect"))).clicked() {
                    crate::xp::command("ra_link", u.trim(), k.trim(), false);
                    u.clear();
                    k.clear();
                }
                ui.data_mut(|d| d.insert_temp(id, (u, k)));
            } else {
                let text = match ra["status"].as_str().unwrap_or("") {
                    "ok" => tx!("{} · {} juegos · {} logros ({} hardcore) · actualizado {}", "{} · {} games · {} achievements ({} hardcore) · updated {}", ra["user"].as_str().unwrap_or(""), ra["games"], ra["ach"], ra["hard"], ago(ra["last_sync"].as_u64().unwrap_or(0))),
                    "sincronizando" => tx!("leyendo tus logros…", "reading your achievements…"),
                    e => e.to_string(),
                };
                ui.label(RichText::new(text).small());
                if ui.small_button(tx!("Desconectar", "Disconnect")).clicked() {
                    crate::xp::command("unlink", "", "ra", false);
                }
            }
        });
        // Tiendas (lo que ve este PC)
        if let Some(m) = pl["stores"].as_object().filter(|m| !m.is_empty()) {
            let list: Vec<String> = m.iter().map(|(k, v)| format!("{k}: {v}")).collect();
            ui.label(RichText::new(tx!("Juegos por tienda: {}", "Games per store: {}", list.join(" · "))).small().weak());
        }
        ui.label(RichText::new(tx!("Las horas de cualquier juego de tu biblioteca cuentan aunque no lo abras desde Bridge;Gate (solo mientras usas teclado, ratón o mando).", "Hours in any game of your library count even if not opened from Bridge;Gate (only while you use keyboard, mouse or controller).")).small().weak());
        ui.separator();
        let mut hide_rank = x["hide_rank"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut hide_rank, tx!("Ocultarme del ranking", "Hide me from the ranking")).on_hover_text(tx!("Tu nivel y tus medallas siguen saliendo en tu perfil.", "Your level and badges still show on your profile.")).changed() {
            crate::xp::command("privacidad", "", "rank", hide_rank);
        }
        let mut hide_pl = x["hide_platforms"].as_bool().unwrap_or(false);
        if ui.checkbox(&mut hide_pl, tx!("Ocultar mis plataformas y tiendas a los demás", "Hide my platforms and stores from others")).changed() {
            crate::xp::command("privacidad", "", "plataformas", hide_pl);
        }
    });
}

/// Ranking global, semanal y entre amigos.
fn xp_ranking_ui(ui: &mut egui::Ui) {
    egui::CollapsingHeader::new(tx!("🏆 Ranking", "🏆 Ranking")).id_salt("xp_rank").show(ui, |ui| {
        let id = egui::Id::new("xp_rank_tab");
        let mut tab: u8 = ui.data_mut(|d| d.get_temp(id).unwrap_or(0));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut tab, 0, tx!("Global", "Global"));
            ui.selectable_value(&mut tab, 1, tx!("Esta semana", "This week"));
            ui.selectable_value(&mut tab, 2, tx!("Amigos", "Friends"));
        });
        ui.data_mut(|d| d.insert_temp(id, tab));
        let kind = ["@global", "@semanal", "@amigos"][tab as usize];
        let Some(r) = crate::xp::get(kind) else {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            ui.label(RichText::new(tx!("Cargando…", "Loading…")).weak());
            return;
        };
        egui::Grid::new("xp_rank_grid").striped(true).num_columns(4).spacing([14.0, 3.0]).show(ui, |ui| {
            for row in r["rows"].as_array().into_iter().flatten().take(101) {
                let me = row["me"].as_bool().unwrap_or(false);
                let t = |s: String| if me { RichText::new(s).strong() } else { RichText::new(s) };
                ui.label(t(format!("#{}", row["pos"])));
                ui.label(t(format!("{}{}", row["user"].as_str().unwrap_or(""), if row["hidden"].as_bool().unwrap_or(false) { tx!(" (oculto)", " (hidden)") } else { String::new() })));
                ui.label(t(tx!("nv {} · rango {}", "lv {} · rank {}", row["level"], row["rank"])));
                ui.label(t(format!("{} XP", row["xp"])));
                ui.end_row();
            }
        });
    });
}

/// «1 h 20 min», «35 min».
fn dur(secs: u64) -> String {
    let m = secs / 60;
    if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") }
}

/// Achica una imagen a `max` px de ancho como mucho (las de perfil nunca se ven más grandes).
fn fit_width(img: image::RgbaImage, max: u32) -> image::RgbaImage {
    if img.width() <= max {
        return img;
    }
    let h = (img.height() as u64 * max as u64 / img.width() as u64).max(1) as u32;
    image::imageops::resize(&img, max, h, image::imageops::FilterType::Triangle)
}
