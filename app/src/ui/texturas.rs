//! Carátulas, fotos y fondos: de los archivos o del otro PC a la gráfica.

use super::*;

pub(super) fn load_tex(ctx: &egui::Context, key: &str, data: &[u8], w: u32, h: u32) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(data).ok()?.thumbnail(w, h).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), p5::TEX))
}

/// Lo que se pide para la carátula de un juego de la cuenta («steam#ID#nombre», «url#…#nombre» o el
/// nombre); None si es un juego de este PC (va por su ID).
pub(super) fn account_cover_req(g: &Game) -> Option<String> {
    let raw = g.id.strip_prefix("cuenta:")?;
    let n = g.name.replace('#', " ");
    Some(if let Some(app) = raw.strip_prefix("steam:") {
        format!("steam#{app}#{n}")
    } else if let Some(u) = raw.strip_prefix("epic:").and_then(crate::epic::cover_url) {
        format!("url#{}#{n}", u.replace('#', ""))
    } else {
        n
    })
}

/// Carátula por nombre («steam#ID#nombre» / «url#dirección#nombre»: primero por número o imagen
/// oficial; si no, catálogo de Puente y tiendas).
pub(super) fn name_cover_fetch(name: &str) -> Option<Vec<u8>> {
    let mut parts = name.splitn(3, '#');
    let (kind, val, plain) = match (parts.next(), parts.next(), parts.next()) {
        (Some(k), Some(v), Some(n)) if k == "steam" || k == "url" => (k, v, n),
        _ => ("", "", name),
    };
    let first = match kind {
        "steam" => crate::profile::steam_cover_id(val),
        "url" => crate::profile::url_cover(val),
        _ => None,
    };
    first.or_else(|| crate::profile::catalog_cover(plain, &[]).or_else(|| crate::profile::store_cover(plain)).map(|c| crate::profile::fit_vertical(&c)))
}

/// Cola de carátulas atendida por varios hilos; lo último pedido va primero (la pantalla que se
/// está viendo), y lo que ya está en cola no se repite aunque se pida en cada fotograma.
pub(crate) struct CoverPool {
    pub(super) q: Mutex<(std::collections::VecDeque<(String, String)>, std::collections::HashSet<String>)>,
    pub(super) cv: std::sync::Condvar,
}

impl CoverPool {
    pub(super) fn start(name: &str, threads: usize, out: Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>, ctx: egui::Context, fetch: fn(&str) -> Option<Vec<u8>>) -> Arc<Self> {
        let pool = Arc::new(Self { q: Mutex::new(Default::default()), cv: std::sync::Condvar::new() });
        for i in 0..threads {
            let (p, out, ctx) = (pool.clone(), out.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name(format!("{name}-{i}")).spawn(move || {
                loop {
                    let (key, req) = {
                        let mut g = p.q.lock().unwrap();
                        loop {
                            if let Some(x) = g.0.pop_front() {
                                break x;
                            }
                            g = p.cv.wait(g).unwrap();
                        }
                    };
                    let c = fetch(&req);
                    out.lock().unwrap().insert(key.clone(), c);
                    p.q.lock().unwrap().1.remove(&key);
                    ctx.request_repaint();
                }
            });
        }
        pool
    }

    /// Pide una carátula (`key` para el resultado, `req` lo que se busca).
    pub(super) fn ask(&self, key: &str, req: &str) {
        let mut g = self.q.lock().unwrap();
        if !g.1.insert(key.to_string()) {
            return;
        }
        g.0.push_front((key.to_string(), req.to_string()));
        drop(g);
        self.cv.notify_one();
    }
}

impl App {
    /// Hilos que buscan carátulas de los juegos de este PC (pueden tardar: tienda de Steam).
    pub(super) fn start_cover_worker(&mut self, ctx: egui::Context) {
        self.cover_req = Some(CoverPool::start("caratulas-ui", 3, self.local_covers.clone(), ctx, backend::local_cover));
    }

    pub(super) fn local_tex(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(id) {
            return t.clone();
        }
        let got = self.local_covers.lock().unwrap().get(id).cloned();
        match got {
            Some(data) => {
                let t = data.and_then(|d| load_tex(ctx, &format!("l:{id}"), &d, 264, 396));
                self.textures.insert(id.to_string(), t.clone());
                t
            }
            None => {
                if self.requested.insert(id.to_string()) {
                    if let Some(p) = &self.cover_req {
                        p.ask(id, id);
                    }
                }
                None
            }
        }
    }

    pub(super) fn invalidate_local_cover(&mut self, id: &str) {
        self.local_covers.lock().unwrap().remove(id);
        self.textures.remove(id);
        self.requested.remove(id);
    }

    pub(super) fn name_cover_tex(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        type Bytes = Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>;
        static BYTES: std::sync::OnceLock<Bytes> = std::sync::OnceLock::new();
        static POOL: std::sync::OnceLock<Arc<CoverPool>> = std::sync::OnceLock::new();
        let key = format!("n:{}", name.to_lowercase());
        if let Some(t) = self.remote_tex.get(&key) {
            // (si no se encontró, se vuelve a intentar pasados unos minutos: un fallo de red no es «no tiene»)
            if t.is_some() || self.cover_miss.get(&key).is_none_or(|at| at.elapsed() < Duration::from_secs(300)) {
                return t.clone();
            }
            self.remote_tex.remove(&key);
            self.cover_miss.remove(&key);
            if let Some(b) = BYTES.get() {
                b.lock().unwrap().remove(&key);
            }
        }
        let bytes = BYTES.get_or_init(Default::default).clone();
        let got = bytes.lock().unwrap().get(&key).cloned();
        match got {
            Some(data) => {
                let t = data.and_then(|d| load_tex(ctx, &key, &d, 264, 396));
                if t.is_none() {
                    self.cover_miss.insert(key.clone(), Instant::now());
                }
                self.remote_tex.insert(key, t.clone());
                t
            }
            None => {
                // (varios hilos y lo último pedido primero: antes era uno solo, en orden, y las de la
                // pantalla abierta esperaban detrás de toda la biblioteca)
                POOL.get_or_init(|| CoverPool::start("caratulas-nombre", 4, bytes, ctx.clone(), name_cover_fetch)).ask(&key, name);
                None
            }
        }
    }

    pub(super) fn remote_texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.remote_tex.get(id) {
            return t.clone();
        }
        let data = self.shared.as_ref()?.lock().unwrap().covers.get(id)?.clone();
        let t = data.and_then(|d| load_tex(ctx, &format!("r:{id}"), &d, 264, 396));
        self.remote_tex.insert(id.to_string(), t.clone());
        t
    }

    /// Mi foto y mi fondo (bytes), leídos del disco solo cuando cambian (`banner_rev`) o cada 10 s
    /// (por si se cambian desde otro PC). Antes el Perfil los leía en cada fotograma y se hundían los FPS.
    pub(super) fn my_images(&self) -> (Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>) {
        type Cache = Option<(u32, std::time::Instant, Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>)>;
        static C: std::sync::Mutex<Cache> = std::sync::Mutex::new(None);
        let mut c = C.lock().unwrap();
        if c.as_ref().is_none_or(|(rev, t, _, _)| *rev != self.banner_rev || t.elapsed() > std::time::Duration::from_secs(10)) {
            *c = Some((self.banner_rev, std::time::Instant::now(), profile::avatar().map(Arc::new), profile::banner().map(Arc::new)));
        }
        let (_, _, a, b) = c.as_ref().unwrap();
        (a.clone(), b.clone())
    }

    pub(super) fn avatar_tex(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.avatar.is_none() {
            let d = profile::avatar();
            self.avatar_gif = d.as_ref().filter(|d| profile::is_gif(d)).map(|d| Arc::new(d.clone()));
            self.avatar = Some(d.and_then(|d| load_tex(ctx, "avatar", &d, 128, 128)));
        }
        // (si es un GIF, animado)
        if let Some(g) = self.avatar_gif.clone() {
            return self.bytes_tex(ctx, format!("mi_foto:{}", self.banner_rev), &g);
        }
        self.avatar.clone().flatten()
    }

    /// Foto de perfil de cualquiera (la mía o la de su perfil público), animada si es un GIF.
    pub(super) fn user_avatar_tex(&mut self, ctx: &egui::Context, user: &str) -> Option<egui::TextureHandle> {
        if user.is_empty() {
            return None;
        }
        if crate::account::my_name().is_some_and(|me| me.eq_ignore_ascii_case(user)) {
            return self.avatar_tex(ctx);
        }
        let bytes = crate::account::public_profile(user)?.avatar?;
        if bytes.is_empty() {
            return None;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // (solo el tamaño y el principio: hacer el hash entero en cada fotograma pesaba)
        bytes.len().hash(&mut h);
        bytes[..bytes.len().min(4096)].hash(&mut h);
        self.bytes_tex(ctx, format!("foto:{}:{:x}", user.to_lowercase(), h.finish()), &bytes)
    }

    /// Fondo (banner) del perfil de cualquiera (el mío o el de su perfil público), animado si es un GIF.
    pub(super) fn user_banner_tex(&mut self, ctx: &egui::Context, user: &str) -> Option<egui::TextureHandle> {
        if user.is_empty() {
            return None;
        }
        let bytes = if crate::account::my_name().is_some_and(|me| me.eq_ignore_ascii_case(user)) {
            // (leerlo del disco en cada fotograma pesa: como mucho cada 5 s)
            static MINE: std::sync::Mutex<Option<(std::time::Instant, Option<Arc<Vec<u8>>>)>> = std::sync::Mutex::new(None);
            let mut m = MINE.lock().unwrap();
            if m.as_ref().is_none_or(|(t, _)| t.elapsed() > std::time::Duration::from_secs(5)) {
                *m = Some((std::time::Instant::now(), profile::banner().map(Arc::new)));
            }
            m.as_ref().and_then(|(_, b)| b.clone())?
        } else {
            crate::account::public_profile(user)?.banner?
        };
        if bytes.is_empty() {
            return None;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.len().hash(&mut h);
        bytes[..bytes.len().min(4096)].hash(&mut h);
        self.bytes_tex(ctx, format!("banner:{}:{:x}", user.to_lowercase(), h.finish()), &bytes)
    }

    /// Fotos de los de la partida (para la sala).
    pub(super) fn room_avatars(&mut self, ctx: &egui::Context, room: &crate::room::RoomView) -> HashMap<String, egui::TextureHandle> {
        let mut m = HashMap::new();
        for mb in &room.members {
            if !m.contains_key(&mb.user) {
                if let Some(t) = self.user_avatar_tex(ctx, &mb.user) {
                    m.insert(mb.user.clone(), t);
                }
            }
        }
        m
    }
}
