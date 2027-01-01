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

fn accent_of(v: &serde_json::Value) -> Color32 {
    let a = v["accent"].as_array().map(|a| a.iter().filter_map(|x| x.as_u64()).map(|x| x.min(255) as u8).collect::<Vec<_>>()).unwrap_or_default();
    if a.len() == 3 { Color32::from_rgb(a[0], a[1], a[2]) } else { Color32::from_rgb(110, 170, 255) }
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
}

/// Achica una imagen a `max` px de ancho como mucho (las de perfil nunca se ven más grandes).
fn fit_width(img: image::RgbaImage, max: u32) -> image::RgbaImage {
    if img.width() <= max {
        return img;
    }
    let h = (img.height() as u64 * max as u64 / img.width() as u64).max(1) as u32;
    image::imageops::resize(&img, max, h, image::imageops::FilterType::Triangle)
}
