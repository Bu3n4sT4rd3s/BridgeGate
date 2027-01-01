//! Perfil del usuario (nombre y foto) y ajustes de cada juego (nombre, carátula propia, oculto).
//! Se guardan en %APPDATA%\Puente (no son secretos: JSON sin cifrar; las imágenes, como archivos).

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf};

fn base() -> PathBuf {
    #[cfg(windows)]
    let b = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into()).join("Puente");
    #[cfg(not(windows))]
    let b = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into()).join(".puente");
    b
}

fn read<T: for<'de> Deserialize<'de> + Default>(file: &str) -> T {
    std::fs::read(base().join(file)).ok().and_then(|r| serde_json::from_slice(&r).ok()).unwrap_or_default()
}

fn write<T: Serialize>(file: &str, v: &T) -> anyhow::Result<()> {
    let p = base().join(file);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(tmp, p)?;
    Ok(())
}

fn short_hash(s: &str) -> String {
    use sha2::{Digest, Sha256};
    data_encoding::HEXLOWER.encode(&Sha256::digest(s.as_bytes())[..8])
}

/// Convierte una imagen cualquiera en un PNG cuadrado/vertical pequeño (para enviarla o guardarla).
/// Zona elegida de una imagen (fracciones de 0 a 1: x, y, ancho, alto).
pub type Crop = [f32; 4];

/// Recorta la zona elegida (si hay).
fn apply_crop(img: image::DynamicImage, crop: Option<Crop>) -> image::DynamicImage {
    let Some([x, y, w, h]) = crop else { return img };
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let px = (x.clamp(0.0, 1.0) * iw) as u32;
    let py = (y.clamp(0.0, 1.0) * ih) as u32;
    let pw = ((w * iw) as u32).clamp(1, img.width().saturating_sub(px).max(1));
    let ph = ((h * ih) as u32).clamp(1, img.height().saturating_sub(py).max(1));
    img.crop_imm(px, py, pw, ph)
}

/// Tamaño de una imagen (o del primer fotograma de un GIF) sin decodificarla entera.
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?.into_dimensions().ok()
}

pub fn shrink_image(data: &[u8], w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
    shrink_image_crop(data, w, h, None)
}

fn shrink_image_crop(data: &[u8], w: u32, h: u32, crop: Option<Crop>) -> anyhow::Result<Vec<u8>> {
    let img = apply_crop(image::load_from_memory(data)?, crop);
    let img = img.resize_to_fill(w, h, image::imageops::FilterType::Triangle);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

// ---------------------------------------------------------------- perfil

/// Calidad a mano: fps, Mbps máximos y altura máxima del vídeo (0 = la de la conexión).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ManualQuality {
    pub fps: u32,
    pub mbps: u32,
    pub height: u32,
}

impl Default for ManualQuality {
    fn default() -> Self {
        Self { fps: 60, mbps: 20, height: 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Profile {
    pub name: String,
    /// "oscuro", "claro" o "" (como Windows).
    #[serde(default)]
    pub theme: String,
    /// Tema de color de toda la interfaz: id de `p5::tema::TEMAS` ("" = el de siempre) o
    /// "custom:RRGGBB:RRGGBB" (fondo y tinta).
    #[serde(default)]
    pub p5_tema: String,
    /// "es" o "en".
    #[serde(default)]
    pub lang: String,
    /// Sonido (Ajustes › Interfaz): interfaz apagada, volumen general e interfaz (%), sonido al pasar
    /// el ratón, avisos, y sonido de navegación (0 suave, 1 grave, 2 original).
    #[serde(default)]
    pub sfx_off: bool,
    #[serde(default = "default_sfx_vol")]
    pub sfx_vol: u8,
    #[serde(default = "default_sfx_ui")]
    pub sfx_ui: u8,
    #[serde(default)]
    pub sfx_hover_off: bool,
    #[serde(default)]
    pub sfx_notices_off: bool,
    #[serde(default)]
    pub sfx_nav: u8,
    /// Mientras alguien juega a distancia: pantalla negra de privacidad en los monitores de este PC.
    #[serde(default)]
    pub privacy_screen: bool,
    /// Mientras alguien juega a distancia: silenciar los altavoces de este PC.
    #[serde(default)]
    pub mute_remote: bool,
    /// Jugar juntos: máximo de jugadores a la vez en este PC.
    #[serde(default = "default_room_max")]
    pub room_max: u8,
    /// Jugar juntos: pueden entrar mis amigos.
    #[serde(default = "default_true")]
    pub room_friends: bool,
    /// Jugar juntos: pueden entrar los que tienen un código.
    #[serde(default = "default_true")]
    pub room_codes: bool,
    /// Para unirse a una partida en curso: 0 entra directamente, 1 lo aprueba el admin de la
    /// partida, 2 lo apruebo yo (el dueño de este PC).
    #[serde(default = "default_one")]
    pub room_approval: u8,
    /// Los que no son admin pueden abrir y cerrar juegos.
    #[serde(default)]
    pub room_guests_launch: bool,
    /// Los que no son admin pueden invitar a sus amigos a la partida.
    #[serde(default)]
    pub room_others_invite: bool,
    /// Pedir la contraseña de la cuenta al abrir Puente en este PC.
    #[serde(default)]
    pub lock_on_open: bool,
    /// Jugar juntos: máximo de espectadores.
    #[serde(default = "default_room_max")]
    pub room_spectators: u8,
    /// Encendido a distancia de este PC (prepararlo y publicarlo).
    #[serde(default = "default_true")]
    pub wake_on: bool,
    /// Mis amigos también pueden encenderlo.
    #[serde(default)]
    pub wake_friends: bool,
    /// Estadísticas encima del vídeo (Ctrl+Mayús+I).
    #[serde(default)]
    pub stats_overlay: bool,
    /// Respuestas del soporte ya vistas en cada ticket (ID → cuántas).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub tickets_seen: HashMap<String, usize>,
    /// Tarjeta del perfil público (la ve cualquiera con quien coincidas).
    #[serde(default)]
    pub card: Card,
    /// Cuándo se editó el perfil por última vez (unix). Entre los PCs de una misma cuenta gana el
    /// más reciente: los demás lo copian del servidor.
    #[serde(default)]
    pub edited: u64,
    /// Calidad elegida a mano al jugar en otro PC (manda sobre la automática; se aplica al momento).
    #[serde(default)]
    pub manual_quality: Option<ManualQuality>,
    /// Cuenta atrás antes de conectar a otro PC (segundos; 0 = sin cuenta atrás).
    #[serde(default = "default_countdown")]
    pub connect_countdown: u32,
    /// Al acabar la cuenta atrás: true = conectar, false = cancelar.
    #[serde(default = "default_true")]
    pub countdown_connect: bool,
    /// Mis otros PCs (los de mi cuenta) entran sin pedir permiso.
    #[serde(default = "default_true")]
    pub own_pcs_direct: bool,
    /// Modo diagnóstico apagado a mano (solo existe en los PCs del admin de Puente, donde va encendido
    /// por defecto: graba la pantalla al abrir/cerrar el overlay para el soporte).
    #[serde(default)]
    pub diag_off: bool,
    /// Atajos cambiados por el usuario: acción → combinación («» = sin tecla). Ver atajos.rs.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub shortcuts: HashMap<String, String>,
    /// Avisos de Windows apagados (claves de ui::avisos::kinds).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notif_off: Vec<String>,
    /// Ya se enseñó «Estas son tus cuentas» (XP: plataformas encontradas en el PC).
    #[serde(default)]
    pub xp_cuentas: bool,
    /// Última compilación con la que se abrió Puente (para avisar de la actualización).
    #[serde(default)]
    pub last_build: u32,
    /// Chat de la partida translúcido sobre el vídeo (para escribir: Ctrl+Mayús+T).
    #[serde(default = "default_true")]
    pub chat_overlay: bool,
    /// Insignia con mi papel en la partida (J2, espectador, teclado…).
    #[serde(default = "default_true")]
    pub role_badge: bool,
    /// Con batería: 720p, 30 fps y menos Mbps.
    #[serde(default = "default_true")]
    pub battery_saver: bool,
    /// Límites del modo ahorro con batería.
    #[serde(default)]
    pub saver: crate::calidad::Saver,
    /// Calidad según el juego (competitivo / normal / tranquilo).
    #[serde(default = "default_true")]
    pub auto_quality: bool,
    /// Más nitidez con poca red (en pruebas): esqueleto, nitidez y losetas al ver otro PC.
    #[serde(default)]
    pub nitidez: bool,
    /// Compartir este PC (No = nadie puede conectarse; los que estén, salen).
    #[serde(default = "default_true")]
    pub sharing: bool,
    /// Accesos a este PC por niveles (mis PCs, amigos, invitados con código).
    #[serde(default)]
    pub access: Access,
    /// Excepciones por persona (usuario de Puente) sobre su nivel.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub access_ex: HashMap<String, PermsOver>,
    /// Calidad al jugar en cada uno de mis PCs (por su ID).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub pc_quality: HashMap<String, PcQuality>,
    /// Al conectar con cada PC: 1 = jugar solo, 2 = crear una sesión (sin preguntar).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub pc_mode: HashMap<String, u8>,
    /// Perfil de calidad elegido a mano por juego (nombre del juego → tipo).
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub game_quality: HashMap<String, crate::calidad::Kind>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            theme: String::new(),
            p5_tema: String::new(),
            lang: String::new(),
            sfx_off: false,
            sfx_vol: default_sfx_vol(),
            sfx_ui: default_sfx_ui(),
            sfx_hover_off: false,
            sfx_notices_off: false,
            sfx_nav: 0,
            privacy_screen: false,
            mute_remote: false,
            room_max: default_room_max(),
            room_friends: true,
            room_codes: true,
            room_approval: default_one(),
            room_guests_launch: false,
            room_others_invite: false,
            lock_on_open: false,
            room_spectators: default_room_max(),
            wake_on: true,
            wake_friends: false,
            stats_overlay: false,
            tickets_seen: HashMap::new(),
            card: Card::default(),
            edited: 0,
            manual_quality: None,
            connect_countdown: 5,
            countdown_connect: true,
            own_pcs_direct: true,
            diag_off: false,
            shortcuts: HashMap::new(),
            notif_off: Vec::new(),
            xp_cuentas: false,
            last_build: 0,
            chat_overlay: true,
            role_badge: true,
            battery_saver: true,
            saver: Default::default(),
            sharing: true,
            access: Access::default(),
            access_ex: HashMap::new(),
            pc_quality: HashMap::new(),
            pc_mode: HashMap::new(),
            auto_quality: true,
            nitidez: false,
            game_quality: HashMap::new(),
        }
    }
}

fn default_sfx_vol() -> u8 {
    60
}

fn default_sfx_ui() -> u8 {
    80
}

fn default_room_max() -> u8 {
    4
}

fn default_countdown() -> u32 {
    5
}

fn default_true() -> bool {
    true
}

fn default_one() -> u8 {
    1
}

pub fn profile() -> Profile {
    let mut p: Profile = read("perfil.json");
    if p.name.trim().is_empty() {
        p.name = crate::store::computer_name();
    }
    p
}

/// El perfil leído como mucho una vez por segundo (para consultarlo a menudo sin leer el disco).
/// ¿Grabar el overlay para el soporte? Solo en los PCs del admin de Puente (y si no lo ha apagado).
pub fn diag_captures(p: &Profile) -> bool {
    !p.diag_off && crate::account::is_admin()
}

static PROFILE_CACHE: std::sync::Mutex<Option<(std::time::Instant, Profile)>> = std::sync::Mutex::new(None);

pub fn profile_cached() -> Profile {
    let mut c = PROFILE_CACHE.lock().unwrap();
    if let Some((t, p)) = c.as_ref() {
        if t.elapsed() < std::time::Duration::from_secs(1) {
            return p.clone();
        }
    }
    let p = profile();
    *c = Some((std::time::Instant::now(), p.clone()));
    p
}

/// Cambios hechos fuera de la ventana (atajos de la partida, la sala, otro PC de la cuenta) que ella
/// aún no ha recogido: trabaja con su copia del perfil y, si no, al guardar los deshacía.
type Change = Box<dyn Fn(&mut Profile) + Send>;
static CHANGES: std::sync::Mutex<Vec<Change>> = std::sync::Mutex::new(Vec::new());

/// Cambia el perfil desde fuera de la ventana.
pub fn change(f: impl Fn(&mut Profile) + Send + 'static) {
    let mut q = CHANGES.lock().unwrap();
    let mut p = profile();
    f(&mut p);
    let _ = save_profile(&p);
    if q.len() < 1000 {
        q.push(Box::new(f));
    }
}

/// (ventana) Pone en su copia los cambios hechos fuera, y la guarda si había alguno.
pub fn adopt_changes(p: &mut Profile) {
    let q = std::mem::take(&mut *CHANGES.lock().unwrap());
    if !q.is_empty() {
        q.iter().for_each(|f| f(p));
        let _ = save_profile(p);
    }
}

pub fn save_profile(p: &Profile) -> anyhow::Result<()> {
    // (lo guardado se ve ya: con la copia de 1 s, cambiar las plazas de la sala tardaba y volvía atrás)
    *PROFILE_CACHE.lock().unwrap() = Some((std::time::Instant::now(), p.clone()));
    write("perfil.json", p)
}

fn avatar_path() -> PathBuf {
    base().join("perfil.png")
}

fn avatar_gif_path() -> PathBuf {
    base().join("perfil.gif")
}

/// Foto de perfil (PNG 128x128, o GIF animado), si hay.
pub fn avatar() -> Option<Vec<u8>> {
    std::fs::read(avatar_gif_path()).or_else(|_| std::fs::read(avatar_path())).ok()
}

/// Cambia la foto de perfil a partir de cualquier imagen (los GIF animados se quedan animados).
pub fn set_avatar(image: &[u8]) -> anyhow::Result<()> {
    set_avatar_crop(image, None)
}

/// Foto de perfil con la zona elegida en el editor.
pub fn set_avatar_crop(image: &[u8], crop: Option<Crop>) -> anyhow::Result<()> {
    std::fs::create_dir_all(base())?;
    if is_animated_gif(image) {
        std::fs::write(avatar_gif_path(), shrink_gif_crop(image, 192, 192, GIF_AVATAR_MAX, crop)?)?;
        let _ = std::fs::remove_file(avatar_path());
    } else {
        std::fs::write(avatar_path(), shrink_image_crop(image, 256, 256, crop)?)?;
        let _ = std::fs::remove_file(avatar_gif_path());
    }
    Ok(())
}

pub fn clear_avatar() {
    let _ = std::fs::remove_file(avatar_path());
    let _ = std::fs::remove_file(avatar_gif_path());
}

/// Tamaño máximo de los GIF del perfil (caben en un mensaje al servidor).
pub const GIF_AVATAR_MAX: usize = 400_000;
pub const GIF_BANNER_MAX: usize = 1_000_000;

pub fn is_gif(data: &[u8]) -> bool {
    data.starts_with(b"GIF8")
}

/// ¿GIF con más de una imagen?
pub fn is_animated_gif(data: &[u8]) -> bool {
    use image::AnimationDecoder;
    if !is_gif(data) {
        return false;
    }
    image::codecs::gif::GifDecoder::new(std::io::Cursor::new(data)).map(|d| d.into_frames().take(2).filter(|f| f.is_ok()).count() > 1).unwrap_or(false)
}

/// Imágenes de un GIF con su duración en ms (como mucho `max` imágenes).
pub fn gif_frames(data: &[u8], max: usize) -> Vec<(image::RgbaImage, u32)> {
    use image::AnimationDecoder;
    let Ok(d) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(data)) else { return Vec::new() };
    d.into_frames()
        .take(max)
        .filter_map(|f| f.ok())
        .map(|f| {
            let (n, dd) = f.delay().numer_denom_ms();
            let ms = if dd == 0 { 100 } else { (n / dd).max(20) };
            (f.into_buffer(), ms)
        })
        .collect()
}

/// GIF animado recortado a w×h y que ocupe como mucho `max` bytes (quita imágenes y lo achica si hace falta).
pub fn shrink_gif(data: &[u8], w: u32, h: u32, max: usize) -> anyhow::Result<Vec<u8>> {
    shrink_gif_crop(data, w, h, max, None)
}

fn shrink_gif_crop(data: &[u8], w: u32, h: u32, max: usize, crop: Option<Crop>) -> anyhow::Result<Vec<u8>> {
    use image::codecs::gif::{GifEncoder, Repeat};
    let frames = gif_frames(data, 120);
    anyhow::ensure!(!frames.is_empty(), "no se puede leer el GIF");
    // (como mucho ~40 imágenes: si tiene más, se salta alguna y cada una dura más)
    let mut step = frames.len().div_ceil(60).max(1);
    let mut scale = 1.0f32;
    for _ in 0..8 {
        let (fw, fh) = (((w as f32 * scale) as u32).max(16), ((h as f32 * scale) as u32).max(16));
        let mut out = Vec::new();
        {
            // (velocidad 1 = la mejor paleta de colores; con 10 los colores se perdían mucho)
            let mut enc = GifEncoder::new_with_speed(&mut out, 1);
            enc.set_repeat(Repeat::Infinite)?;
            for chunk in frames.chunks(step) {
                let ms: u32 = chunk.iter().map(|c| c.1).sum();
                let img = apply_crop(image::DynamicImage::ImageRgba8(chunk[0].0.clone()), crop).resize_to_fill(fw, fh, image::imageops::FilterType::Triangle).to_rgba8();
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(ms, 1)))?;
            }
        }
        if out.len() <= max {
            return Ok(out);
        }
        // demasiado grande: primero menos imágenes, luego más pequeño
        if frames.len() / (step * 2) >= 8 {
            step *= 2;
        } else {
            scale *= 0.8;
        }
    }
    anyhow::bail!("el GIF es demasiado grande (prueba con uno más corto o más sencillo)")
}

/// Foto de otro PC (recibida al conectar), por su clave.
pub fn peer_avatar_path(peer_key: &str) -> PathBuf {
    base().join("avatares").join(format!("{}.png", short_hash(peer_key)))
}

pub fn peer_avatar(peer_key: &str) -> Option<Vec<u8>> {
    std::fs::read(peer_avatar_path(peer_key)).ok()
}

pub fn save_peer_avatar(peer_key: &str, png: &[u8]) {
    let p = peer_avatar_path(peer_key);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // solo imágenes válidas y pequeñas
    if png.len() < 200_000 && image::load_from_memory(png).is_ok() {
        let _ = std::fs::write(p, png);
    }
}

/// Paquetes con mi perfil (nombre + foto) para el otro PC.
pub fn my_profile_packets() -> Vec<Vec<u8>> {
    let name: String = profile().name.chars().take(40).collect();
    crate::library::split_blob(&name, &avatar().unwrap_or_default())
}

/// Guarda el perfil recibido del otro PC (clave `peer_key`). `host` = el otro es un PC2.
pub fn store_peer_profile(peer_key: &str, name: &str, png: Option<&[u8]>, host: bool) {
    let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string();
    if let Some(p) = png {
        save_peer_avatar(peer_key, p);
    } else {
        let _ = std::fs::remove_file(peer_avatar_path(peer_key));
    }
    if name.is_empty() {
        return;
    }
    let Ok(st) = crate::store::Store::open() else { return };
    if host {
        let mut hs = st.hosts().unwrap_or_default();
        if let Some(h) = hs.iter_mut().find(|h| h.noise_public == peer_key) {
            if h.profile_name.as_deref() != Some(name.as_str()) {
                h.profile_name = Some(name);
                let _ = st.save_hosts(&hs);
            }
        }
    } else {
        let mut cs = st.clients().unwrap_or_default();
        if let Some(c) = cs.iter_mut().find(|c| c.noise_public == peer_key) {
            if c.profile_name.as_deref() != Some(name.as_str()) {
                c.profile_name = Some(name);
                let _ = st.save_clients(&cs);
            }
        }
    }
}

// ---------------------------------------------------------------- tiempo jugado

/// (segundos jugados, última vez) de un juego.
pub fn playtime(id: &str) -> (u64, u64) {
    // (se pregunta juego a juego, y alguna pantalla en cada fotograma: el archivo se lee una vez)
    let mut g = PLAYTIME.lock().unwrap();
    g.get_or_insert_with(|| read("tiempo_juego.json")).get(id).copied().unwrap_or_default()
}

static PLAYTIME: std::sync::Mutex<Option<HashMap<String, (u64, u64)>>> = std::sync::Mutex::new(None);

pub fn add_playtime(id: &str, secs: u64) {
    let mut g = PLAYTIME.lock().unwrap();
    let mut m: HashMap<String, (u64, u64)> = read("tiempo_juego.json");
    let e = m.entry(id.to_string()).or_default();
    e.0 += secs;
    e.1 = crate::store::now_secs();
    let _ = write("tiempo_juego.json", &m);
    *g = Some(m);
}

pub fn mark_played(id: &str) {
    add_playtime(id, 0);
}

// ---------------------------------------------------------------- historial de sesiones

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionRec {
    /// Clave del otro PC.
    pub key: String,
    pub name: String,
    pub start: u64,
    pub end: u64,
    #[serde(default)]
    pub games: Vec<String>,
}

pub fn history() -> Vec<SessionRec> {
    read("historial.json")
}

pub fn add_history(r: SessionRec) {
    // (dos sesiones que acaban a la vez: cada una lee, añade y escribe)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut h = history();
    h.push(r);
    let n = h.len();
    if n > 300 {
        h.drain(..n - 300);
    }
    let _ = write("historial.json", &h);
}

/// Una partida en este PC (de que entra el primero a que sale el último).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RoomRec {
    pub start: u64,
    pub end: u64,
    /// Quién estuvo («usuario» o «usuario-PC»).
    pub players: Vec<String>,
    pub games: Vec<String>,
    /// Segundos con un juego abierto (None = partida guardada por una versión que no lo medía).
    #[serde(default)]
    pub played: Option<u64>,
}

impl RoomRec {
    pub fn played_secs(&self) -> u64 {
        self.played.unwrap_or(self.end.saturating_sub(self.start))
    }
}

/// Cuenta solo el rato con un juego abierto (esperar en la sala no es jugar).
#[derive(Default)]
pub struct PlayClock {
    total: std::time::Duration,
    at: Option<std::time::Instant>,
}

impl PlayClock {
    /// Llamar a menudo con si ahora hay un juego abierto.
    pub fn tick(&mut self, playing: bool) {
        self.tick_at(playing, std::time::Instant::now());
    }

    fn tick_at(&mut self, playing: bool, now: std::time::Instant) {
        if let Some(t) = self.at {
            self.total += now.saturating_duration_since(t);
        }
        self.at = playing.then_some(now);
    }

    /// Segundos jugados hasta ahora.
    pub fn secs(&self) -> u64 {
        (self.total + self.at.map(|t| t.elapsed()).unwrap_or_default()).as_secs()
    }
}

static ROOM_HIST: std::sync::Mutex<Option<(std::time::Instant, Vec<RoomRec>)>> = std::sync::Mutex::new(None);

/// Historial de partidas (en memoria 3 s: algunas pantallas lo piden en cada fotograma).
pub fn room_history() -> Vec<RoomRec> {
    let mut c = ROOM_HIST.lock().unwrap();
    if let Some((t, h)) = c.as_ref() {
        if t.elapsed() < std::time::Duration::from_secs(3) {
            return h.clone();
        }
    }
    let h: Vec<RoomRec> = read("partidas.json");
    *c = Some((std::time::Instant::now(), h.clone()));
    h
}

pub fn add_room_history(r: RoomRec) {
    crate::xp::partida("anfitrion", r.start, r.played_secs(), &r.players, "", false);
    let mut h = room_history();
    h.push(r);
    let n = h.len();
    if n > 100 {
        h.drain(..n - 100);
    }
    let _ = write("partidas.json", &h);
    *ROOM_HIST.lock().unwrap() = None;
}

/// Una partida mía en otro PC (solo la veo yo, en «Mi perfil › Mis partidas»).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PlayRec {
    pub start: u64,
    pub end: u64,
    /// El PC al que me conecté.
    pub pc: String,
    pub games: Vec<String>,
    /// Con quién (los demás de la partida).
    pub players: Vec<String>,
    /// Segundos con un juego abierto (None = partida guardada por una versión que no lo medía).
    #[serde(default)]
    pub played: Option<u64>,
}

impl PlayRec {
    pub fn played_secs(&self) -> u64 {
        self.played.unwrap_or(self.end.saturating_sub(self.start))
    }
}

pub fn play_history() -> Vec<PlayRec> {
    read("mis_partidas.json")
}

pub fn add_play_history(r: PlayRec) {
    crate::xp::partida("jugar", r.start, r.played_secs(), &r.players, &r.pc, false);
    let mut h = play_history();
    h.push(r);
    let n = h.len();
    if n > 200 {
        h.drain(..n - 200);
    }
    let _ = write("mis_partidas.json", &h);
}

/// Todas mis partidas (en otro PC y en este), las más nuevas primero:
/// (inicio, duración en s, dónde — vacío = este PC —, juegos, con quién).
pub fn my_sessions(me: &str) -> Vec<(u64, u64, String, Vec<String>, Vec<String>)> {
    let mut v: Vec<_> = play_history().into_iter().map(|r| (r.start, r.played_secs(), r.pc.clone(), r.games.clone(), r.players.clone())).collect();
    for r in room_history() {
        let secs = r.played_secs();
        let others: Vec<String> = r.players.into_iter().filter(|p| !p.split(['-', ' ']).next().unwrap_or(p).eq_ignore_ascii_case(me) && p != crate::room::LOCAL_KEY).collect();
        v.push((r.start, secs, String::new(), r.games, others));
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v
}

/// "hace 5 min", "hace 3 h", "hace 2 días".
pub fn ago(secs: u64) -> String {
    let now = crate::store::now_secs();
    let d = now.saturating_sub(secs);
    let en = crate::ui::en();
    match (d, en) {
        (0..=59, false) => "hace un momento".into(),
        (0..=59, true) => "just now".into(),
        (60..=3599, false) => format!("hace {} min", d / 60),
        (60..=3599, true) => format!("{} min ago", d / 60),
        (3600..=86_399, false) => format!("hace {} h", d / 3600),
        (3600..=86_399, true) => format!("{} h ago", d / 3600),
        (_, false) => format!("hace {} días", d / 86_400),
        (_, true) => format!("{} days ago", d / 86_400),
    }
}

pub fn duration_text(secs: u64) -> String {
    if secs < 3600 { format!("{} min", secs.div_ceil(60)) } else { format!("{} h {} min", secs / 3600, (secs % 3600) / 60) }
}

// ---------------------------------------------------------------- ajustes de juegos

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct GameCfg {
    /// Nombre elegido por el usuario.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Tiene carátula propia (archivo en caratulas_propias/).
    #[serde(default)]
    pub cover: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub favorite: bool,
    /// Argumentos de lanzamiento (sustituyen a los del launcher; solo juegos con .exe).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Abrir como administrador.
    #[serde(default)]
    pub admin: bool,
    /// Abrir en una pantalla virtual con la resolución del PC1.
    #[serde(default)]
    pub virtual_display: bool,
    /// Juegos de emulador: con cuál abrirlo (si lo encuentran varios).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emulator: Option<String>,
}

pub fn games_cfg() -> HashMap<String, GameCfg> {
    let mut m: HashMap<String, GameCfg> = read("juegos_config.json");
    // Migración: la lista de ocultos antigua.
    let old: Vec<(String, String)> = read("ocultos.json");
    if !old.is_empty() {
        for (id, _) in old {
            m.entry(id).or_default().hidden = true;
        }
        if write("juegos_config.json", &m).is_ok() {
            let _ = std::fs::remove_file(base().join("ocultos.json"));
        }
    }
    m
}

pub fn set_game_cfg(id: &str, cfg: GameCfg) -> anyhow::Result<()> {
    let mut m = games_cfg();
    if cfg == GameCfg::default() {
        m.remove(id);
    } else {
        m.insert(id.to_string(), cfg);
    }
    write("juegos_config.json", &m)
}

fn own_cover_path(id: &str) -> PathBuf {
    base().join("caratulas_propias").join(format!("{}.png", short_hash(id)))
}

/// Carátula elegida por el usuario para un juego.
pub fn own_cover(id: &str) -> Option<Vec<u8>> {
    std::fs::read(own_cover_path(id)).ok()
}

pub fn set_own_cover(id: &str, image: &[u8]) -> anyhow::Result<()> {
    let png = shrink_image(image, 300, 450)?;
    let p = own_cover_path(id);
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(p, png)?;
    let mut c = games_cfg().remove(id).unwrap_or_default();
    c.cover = true;
    set_game_cfg(id, c)
}

pub fn clear_own_cover(id: &str) -> anyhow::Result<()> {
    let _ = std::fs::remove_file(own_cover_path(id));
    let mut c = games_cfg().remove(id).unwrap_or_default();
    c.cover = false;
    set_game_cfg(id, c)
}

// ---------------------------------------------------------------- carátulas de la tienda de Steam

/// Busca la carátula de un juego por su nombre en la tienda pública de Steam (solo se envía el
/// nombre). Resultado en caché en disco (también "no encontrada", para no repetir).
pub fn store_cover(name: &str) -> Option<Vec<u8>> {
    store_cover_for(name, None)
}

/// Deja una imagen cuadrada o apaisada como portada vertical 600x900 sin ampliarla de más:
/// la imagen entera al ancho, centrada, sobre su color de borde. Las verticales y los iconos
/// pequeños (que la ventana pinta aparte) se quedan como están.
pub fn fit_vertical(data: &[u8]) -> Vec<u8> {
    let Ok(img) = image::load_from_memory(data) else { return data.to_vec() };
    let (w, h) = (img.width().max(1), img.height().max(1));
    let ar = w as f32 / h as f32;
    if (0.55..=0.8).contains(&ar) || w.min(h) < 150 {
        return data.to_vec();
    }
    let rgb = img.to_rgb8();
    // color medio del borde (arriba y abajo, que es lo que se ve alrededor)
    let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
    for x in 0..w {
        for y in [0, 1, h - 2, h - 1] {
            let p = rgb.get_pixel(x, y.min(h - 1));
            r += p[0] as u64;
            g += p[1] as u64;
            b += p[2] as u64;
            n += 1;
        }
    }
    let bg = image::Rgb([(r / n) as u8, (g / n) as u8, (b / n) as u8]);
    let (cw, ch) = (600u32, 900u32);
    let k = (cw as f32 / w as f32).min(ch as f32 / h as f32);
    let (nw, nh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let small = image::imageops::resize(&rgb, nw, nh, image::imageops::FilterType::Lanczos3);
    let mut canvas = image::RgbImage::from_pixel(cw, ch, bg);
    image::imageops::overlay(&mut canvas, &small, ((cw - nw) / 2) as i64, ((ch - nh) / 2) as i64);
    let mut out = std::io::Cursor::new(Vec::new());
    if image::DynamicImage::ImageRgb8(canvas).write_to(&mut out, image::ImageFormat::Png).is_err() {
        return data.to_vec();
    }
    out.into_inner()
}

/// Clave del catálogo: minúsculas, sin tildes ni símbolos (igual que `norm` de construir.py).
pub fn catalog_key(s: &str) -> String {
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let m = match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => "a",
            'é' | 'è' | 'ê' | 'ë' => "e",
            'í' | 'ì' | 'î' | 'ï' => "i",
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => "o",
            'ú' | 'ù' | 'û' | 'ü' => "u",
            'ñ' => "n",
            'ç' => "c",
            '™' | '®' | '©' => "",
            c if c.is_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => continue,
        };
        out.push_str(m);
    }
    out
}

/// Índice del catálogo de carátulas del servidor (se renueva cada día).
fn catalog_index() -> Option<serde_json::Map<String, serde_json::Value>> {
    static MEM: std::sync::Mutex<Option<(std::time::Instant, serde_json::Map<String, serde_json::Value>)>> = std::sync::Mutex::new(None);
    let mut g = MEM.lock().ok()?;
    if let Some((t, m)) = g.as_ref() {
        if t.elapsed().as_secs() < 3600 {
            return Some(m.clone());
        }
    }
    let dir = base().join("caratulas_catalogo2");
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("indice.json");
    let fresh = std::fs::metadata(&file).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 6 * 3600);
    if !fresh {
        let mut body = Vec::new();
        if crate::update::get_file("caratulas/indice.json", &mut body, 4_000_000).is_ok() && serde_json::from_slice::<serde_json::Value>(&body).is_ok() {
            let _ = std::fs::write(&file, &body);
        }
    }
    let m: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    *g = Some((std::time::Instant::now(), m.clone()));
    Some(m)
}

/// Carátula del catálogo del servidor para este juego (por su nombre o sus alias; de consola, con su clave).
pub fn catalog_cover(name: &str, tags: &[&str]) -> Option<Vec<u8>> {
    let index = catalog_index()?;
    let mut keys: Vec<String> = Vec::new();
    for v in name_variants(name) {
        let k = catalog_key(&v);
        if k.is_empty() {
            continue;
        }
        for t in tags {
            keys.push(format!("{t}:{k}"));
        }
        keys.push(k);
    }
    let entry = keys.iter().find_map(|k| index.get(k))?;
    let dir = base().join("caratulas_catalogo2");
    if let Some(id) = entry["steam"].as_u64() {
        let f = dir.join(format!("steam-{id}.jpg"));
        if let Ok(d) = std::fs::read(&f) {
            return Some(d);
        }
        let agent = agent();
        for url in [
            format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg"),
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{id}/library_600x900.jpg"),
        ] {
            if let Some(d) = get_bytes(&agent, &url, 2_000_000).filter(|d| image::load_from_memory(d).is_ok()) {
                let _ = std::fs::write(&f, &d);
                return Some(d);
            }
        }
        return None;
    }
    let file = entry["file"].as_str()?;
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return None;
    }
    let f = dir.join(file);
    if let Ok(d) = std::fs::read(&f) {
        return Some(d);
    }
    let mut body = Vec::new();
    crate::update::get_file(&format!("caratulas/{file}"), &mut body, 3_000_000).ok()?;
    image::load_from_memory(&body).ok()?;
    let _ = std::fs::write(&f, &body);
    Some(body)
}

/// Carátula de un juego de Steam por su número (tienda de Steam; si no tiene vertical, la
/// cabecera adaptada). En caché en disco, también «no tiene».
pub fn steam_cover_id(appid: &str) -> Option<Vec<u8>> {
    if appid.is_empty() || !appid.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let dir = base().join("caratulas_catalogo2");
    let f = dir.join(format!("steam-{appid}.jpg"));
    let miss = dir.join(format!("steam-{appid}.no"));
    if let Ok(d) = std::fs::read(&f) {
        return Some(d);
    }
    if recent_miss(&miss) {
        return None;
    }
    let _ = std::fs::create_dir_all(&dir);
    let agent = agent();
    NET_FAIL.with(|f| f.set(false));
    for url in [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{appid}/library_600x900.jpg"),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/library_600x900.jpg"),
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{appid}/header.jpg"),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/header.jpg"),
    ] {
        if let Some(d) = get_bytes(&agent, &url, 3_000_000).filter(|d| image::load_from_memory(d).is_ok()) {
            let d = if url.ends_with("header.jpg") { fit_vertical(&d) } else { d };
            let _ = std::fs::write(&f, &d);
            return Some(d);
        }
    }
    if !NET_FAIL.with(|f| f.get()) {
        let _ = std::fs::write(&miss, b"");
    }
    None
}

/// Carátula desde una dirección (p. ej. la imagen oficial de Epic). En caché en disco.
pub fn url_cover(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") {
        return None;
    }
    let dir = base().join("caratulas_tienda3");
    let key = short_hash(url);
    let f = dir.join(format!("url-{key}.jpg"));
    if let Ok(d) = std::fs::read(&f) {
        return Some(d);
    }
    let d = get_bytes(&agent(), url, 8_000_000).filter(|d| image::load_from_memory(d).is_ok())?;
    // (las de Epic son enormes: se reducen a 600 de ancho)
    let d = match image::load_from_memory(&d) {
        Ok(img) if img.width() > 700 => {
            let small = img.resize(600, 900, image::imageops::FilterType::Triangle);
            let mut out = std::io::Cursor::new(Vec::new());
            if small.to_rgb8().write_to(&mut out, image::ImageFormat::Jpeg).is_ok() { out.into_inner() } else { d }
        }
        _ => d,
    };
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(&f, &d);
    Some(fit_vertical(&d))
}

/// Igual, con la plataforma si es de consola (emuladores): (pista para buscar, colección de libretro).
pub fn store_cover_for(name: &str, platform: Option<(&str, &str)>) -> Option<Vec<u8>> {
    let dir = base().join("caratulas_tienda3"); // (3: más fuentes; se vuelven a buscar las que faltaban)
    let key = short_hash(&format!("{}|{}", name.to_lowercase(), platform.map(|p| p.0).unwrap_or("")));
    let file = dir.join(format!("{key}.jpg"));
    // (.no2: los «no tiene» de antes se vuelven a buscar, ahora con los nombres limpios)
    let miss = dir.join(format!("{key}.no2"));
    if let Ok(d) = std::fs::read(&file) {
        return Some(d);
    }
    if recent_miss(&miss) {
        return None;
    }
    NET_FAIL.with(|f| f.set(false));
    let found = fetch_store_cover(name, platform);
    let _ = std::fs::create_dir_all(&dir);
    match &found {
        Some(d) => {
            let _ = std::fs::write(&file, d);
        }
        None if !NET_FAIL.with(|f| f.get()) => {
            let _ = std::fs::write(&miss, b"");
        }
        None => {}
    }
    found
}

thread_local! {
    /// Hubo un fallo de red (o la tienda pidió esperar) en esta búsqueda: no se apunta «no tiene».
    static NET_FAIL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn note_err(e: ureq::Error) -> ureq::Error {
    let real_answer = matches!(e, ureq::Error::StatusCode(c) if c < 500 && c != 429);
    if !real_answer {
        NET_FAIL.with(|f| f.set(true));
    }
    e
}

/// ¿Se buscó hace poco sin encontrarla? (marca «.no» de menos de 3 días; las viejas se vuelven a
/// buscar: un corte de red o un límite de la tienda no debe dejar un juego sin carátula para siempre)
fn recent_miss(miss: &std::path::Path) -> bool {
    std::fs::metadata(miss).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 3 * 86400)
}

fn norm(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Variantes del nombre para buscar: tal cual, sin lo que va entre paréntesis/corchetes, y sin
/// símbolos ("osu!(lazer)" → "osu!" → "osu").
fn name_variants(name: &str) -> Vec<String> {
    let mut v = vec![name.trim().to_string()];
    let mut no_paren = String::new();
    let mut depth = 0;
    for c in name.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => no_paren.push(c),
            _ => {}
        }
    }
    let no_paren = no_paren.split_whitespace().collect::<Vec<_>>().join(" ");
    let plain: String = no_paren.chars().map(|c| if c.is_alphanumeric() || c == ' ' { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean_name(&no_paren);
    let no_edition = strip_edition(&clean);
    for x in [no_paren, plain, clean, no_edition] {
        if !x.is_empty() && !v.contains(&x) {
            v.push(x);
        }
    }
    v
}

/// Nombre de carpeta o de copia → nombre del juego: «Internet.Cafe.Simulator.2.v1.2.4» →
/// «Internet Cafe Simulator 2»; «FiveNightsatFreddys4» → «Five Nightsat Freddys 4»; quita versiones
/// («v1.160», «version 1.0», «V2.11») y etiquetas de copias («MULTi12», «ElAmigos», «by …»).
fn clean_name(name: &str) -> String {
    let mut s = name.trim().to_string();
    if !s.contains(' ') {
        // separadores de copia
        if s.contains('.') || s.contains('_') {
            // (la versión —«v1.2.4»— y lo que venga detrás se quitan antes de separar los números)
            let parts: Vec<&str> = s.split(['.', '_']).collect();
            let end = parts.iter().position(|p| p.len() > 1 && (p.starts_with('v') || p.starts_with('V')) && p[1..].chars().all(|c| c.is_ascii_digit())).unwrap_or(parts.len());
            s = parts[..end].join(" ");
        } else {
            // TodoJunto → Todo Junto, y el número aparte
            let mut out = String::new();
            let mut prev: Option<char> = None;
            for c in s.chars() {
                if let Some(p) = prev {
                    if (c.is_uppercase() && p.is_lowercase()) || (c.is_ascii_digit() && p.is_alphabetic()) {
                        out.push(' ');
                    }
                }
                out.push(c);
                prev = Some(c);
            }
            s = out;
        }
    }
    s = s.replace(" - ", " ");
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut keep: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let l = w.to_lowercase();
        let digits_dots = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit() || c == '.') && x.chars().next().is_some_and(|c| c.is_ascii_digit());
        // «version 1.0», «build 123», «v 1 2»: se acaba aquí
        if (l == "version" || l == "versión" || l == "build" || l == "ver") && i > 0 {
            break;
        }
        // «by …» al final (quien lo subió)
        if l == "by" && keep.len() >= 2 {
            break;
        }
        // v1.2.4 / V2.11 / 1.160
        if (l.starts_with('v') && l.len() > 1 && digits_dots(&l[1..])) || (l.contains('.') && digits_dots(&l)) {
            i += 1;
            continue;
        }
        if l.starts_with("multi") && l[5..].chars().all(|c| c.is_ascii_digit()) {
            i += 1;
            continue;
        }
        if ["elamigos", "repack", "fitgirl", "dodi", "portable", "completo", "complete", "x64", "x86", "win64", "pc", "crack", "cracked"].contains(&l.as_str()) {
            i += 1;
            continue;
        }
        keep.push(w);
        i += 1;
    }
    keep.join(" ")
}

/// Sin «Deluxe Edition», «GOTY»… (la tienda suele tener el juego con el nombre corto).
fn strip_edition(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let cut = words.iter().position(|w| ["deluxe", "edition", "goty", "definitive", "remastered", "ultimate", "complete", "gold"].contains(&w.to_lowercase().as_str())).unwrap_or(words.len());
    if cut == 0 { name.to_string() } else { words[..cut].join(" ") }
}

#[cfg(test)]
mod nombres_tests {
    use super::*;
    #[test]
    fn limpia_nombres_de_copias() {
        assert_eq!(clean_name("Internet.Cafe.Simulator.2.v1.2.4"), "Internet Cafe Simulator 2");
        assert_eq!(clean_name("60 Seconds! v1.160"), "60 Seconds!");
        assert_eq!(clean_name("SpongeGlock SquarePants version 1.0"), "SpongeGlock SquarePants");
        assert_eq!(clean_name("Geometry Dash V2.11"), "Geometry Dash");
        assert_eq!(clean_name("Five Nights at Freddy's COMPLETO by SMIXXIMS1"), "Five Nights at Freddy's");
        assert_eq!(clean_name("FiveNightsatFreddys4"), "Five Nightsat Freddys 4");
        assert_eq!(clean_name("Dark Souls III Deluxe Edition MULTi12 - ElAmigos"), "Dark Souls III Deluxe Edition");
        assert_eq!(strip_edition("Dark Souls III Deluxe Edition"), "Dark Souls III");
        assert_eq!(clean_name("Hades"), "Hades");
        assert_eq!(clean_name("Half-Life 2"), "Half-Life 2");
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(10))).user_agent("PuenteRemotePlay/1.0 (game cover lookup)").build().into()
}

fn get_bytes(agent: &ureq::Agent, url: &str, limit: u64) -> Option<Vec<u8>> {
    let mut r = agent.get(url).call().map_err(note_err).ok()?;
    r.body_mut().with_config().limit(limit).read_to_vec().ok()
}

fn fetch_store_cover(name: &str, platform: Option<(&str, &str)>) -> Option<Vec<u8>> {
    let agent = agent();
    // De consola: primero su colección de carátulas y Wikipedia con la plataforma.
    if let Some((hint, repo)) = platform {
        if let Some(c) = libretro_boxart(&agent, repo, name) {
            return Some(c);
        }
        for variant in name_variants(name) {
            if let Some(c) = wikipedia_image(&agent, &variant, Some(hint)) {
                return Some(c);
            }
        }
    }
    for variant in name_variants(name) {
        if let Some(c) = steam_search(&agent, &variant) {
            return Some(c);
        }
    }
    for variant in name_variants(name) {
        if let Some(c) = wikipedia_image(&agent, &variant, None) {
            return Some(c);
        }
    }
    // último intento: la imagen principal del primer artículo que salga
    wikipedia_page_image(&agent, name, platform.map(|p| p.0))
}

/// ¿Se parecen dos títulos? (mismas palabras importantes, sin mayúsculas ni símbolos)
pub fn similar_title(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && !["the", "a", "of", "and", "el", "la", "de"].contains(w))
            .map(String::from)
            .collect()
    };
    let (wa, wb) = (words(a), words(b));
    if wa.is_empty() || wb.is_empty() {
        return false;
    }
    if norm(a) == norm(b) {
        return true;
    }
    let common = wa.iter().filter(|w| wb.contains(w)).count();
    // todas las palabras del más corto en el otro, y que no sobren muchas
    let (short, long) = if wa.len() <= wb.len() { (wa.len(), wb.len()) } else { (wb.len(), wa.len()) };
    let extra = wa.iter().filter(|w| !wb.contains(w)).chain(wb.iter().filter(|w| !wa.contains(w)));
    let sequel = extra.clone().any(|w| (w.len() <= 2 && w.chars().all(|c| c.is_ascii_digit())) || ["ii", "iii", "iv"].contains(&w.as_str()));
    common == short && long - short <= 2 && wa[0] == wb[0] && !sequel
}

/// Carátula de la colección libre de libretro (RetroArch) para consolas.
fn libretro_boxart(agent: &ureq::Agent, repo: &str, name: &str) -> Option<Vec<u8>> {
    // la lista de carátulas de esa consola (se guarda una semana)
    let dir = base().join("caratulas_libretro");
    let _ = std::fs::create_dir_all(&dir);
    let list_file = dir.join(format!("{repo}.json"));
    let fresh = std::fs::metadata(&list_file).ok().filter(|m| m.len() > 2).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 7 * 86400);
    let names: Vec<String> = if fresh {
        serde_json::from_slice(&std::fs::read(&list_file).ok()?).ok()?
    } else {
        // (la lista puede pesar varios MB: más tiempo y más límite que lo normal; primero se busca
        // la carpeta Named_Boxarts y luego solo su contenido, que la lista entera de golpe falla)
        let big: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(40))).user_agent("PuenteRemotePlay/1.0 (game cover lookup)").build().into();
        let tree = |url: &str| -> Option<serde_json::Value> {
            big.get(url).call().ok().and_then(|mut r| r.body_mut().with_config().limit(40_000_000).read_to_vec().ok()).and_then(|raw| serde_json::from_slice(&raw).ok())
        };
        let root = tree(&format!("https://api.github.com/repos/libretro-thumbnails/{repo}/git/trees/master"));
        let sha = root.as_ref().and_then(|v| v["tree"].as_array()).and_then(|a| a.iter().find(|x| x["path"] == "Named_Boxarts")).and_then(|x| x["sha"].as_str().map(String::from));
        let v = sha.and_then(|sha| tree(&format!("https://api.github.com/repos/libretro-thumbnails/{repo}/git/trees/{sha}")));
        let _ = agent;
        let names: Vec<String> = v
            .as_ref()
            .and_then(|v| v["tree"].as_array())
            .map(|a| a.iter().filter_map(|x| x["path"].as_str()).filter(|p| p.ends_with(".png")).map(String::from).collect())
            .unwrap_or_default();
        if names.is_empty() {
            return None; // (no se guarda: se volverá a intentar)
        }
        let _ = std::fs::write(&list_file, serde_json::to_vec(&names).unwrap_or_default());
        names
    };
    let file = names.iter().find(|n| {
        let title = n.trim_end_matches(".png");
        let title = title.split(" (").next().unwrap_or(title);
        similar_title(title, name)
    })?;
    let url = format!("https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{}", file.replace(' ', "%20").replace('&', "%26").replace('#', "%23"));
    get_bytes(agent, &url, 4_000_000).filter(|d| image::load_from_memory(d).is_ok())
}

/// Imagen principal (también no libres, como las portadas) del primer artículo que encuentre.
fn wikipedia_page_image(agent: &ureq::Agent, name: &str, hint: Option<&str>) -> Option<Vec<u8>> {
    const API: &str = "https://en.wikipedia.org/w/api.php";
    let search = format!("{name} {} video game", hint.unwrap_or(""));
    let v = get_json(agent, API, &[("action", "query"), ("format", "json"), ("generator", "search"), ("gsrsearch", &search), ("gsrlimit", "3"), ("prop", "pageimages"), ("piprop", "thumbnail"), ("pithumbsize", "600"), ("pilicense", "any")])?;
    let pages = v["query"]["pages"].as_object()?;
    let mut list: Vec<&serde_json::Value> = pages.values().collect();
    list.sort_by_key(|p| p["index"].as_i64().unwrap_or(99));
    let page = list.into_iter().find(|p| p["title"].as_str().is_some_and(|t| similar_title(t.split(" (").next().unwrap_or(t), name)))?;
    let url = page["thumbnail"]["source"].as_str()?;
    get_bytes(agent, url, 3_000_000).filter(|d| image::load_from_memory(d).is_ok())
}

fn steam_search(agent: &ureq::Agent, name: &str) -> Option<Vec<u8>> {
    #[derive(Deserialize)]
    struct Item {
        id: u64,
        name: String,
    }
    #[derive(Deserialize)]
    struct Resp {
        #[serde(default)]
        items: Vec<Item>,
    }
    let mut r = agent.get("https://store.steampowered.com/api/storesearch/").query("term", name).query("l", "english").query("cc", "US").call().map_err(note_err).ok()?;
    let raw = r.body_mut().with_config().limit(1_000_000).read_to_vec().ok()?;
    let resp: Resp = serde_json::from_slice(&raw).ok()?;
    // El primer resultado cuyo nombre se parezca de verdad (si no, mejor sin carátula que otra).
    let want = norm(name);
    let item = resp.items.into_iter().find(|i| {
        let n = norm(&i.name);
        // (no basta con que empiece igual: «Touhou» no es «Touhou 6 - The Embodiment…»)
        n == want || similar_title(&i.name, name)
    })?;
    for url in [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg", item.id),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{}/library_600x900.jpg", item.id),
    ] {
        if let Some(d) = get_bytes(agent, &url, 2_000_000).filter(|d| image::load_from_memory(d).is_ok()) {
            return Some(d);
        }
    }
    // (juegos viejos o pequeños sin portada vertical: su cabecera, adaptada)
    for url in [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{}/header.jpg", item.id),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{}/header.jpg", item.id),
    ] {
        if let Some(d) = get_bytes(agent, &url, 2_000_000).filter(|d| image::load_from_memory(d).is_ok()) {
            return Some(fit_vertical(&d));
        }
    }
    None
}

fn get_json(agent: &ureq::Agent, url: &str, query: &[(&str, &str)]) -> Option<serde_json::Value> {
    let mut req = agent.get(url);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    let mut r = req.call().map_err(note_err).ok()?;
    let raw = r.body_mut().with_config().limit(2_000_000).read_to_vec().ok()?;
    serde_json::from_slice(&raw).ok()
}

/// Valor de un campo de la ficha (infobox) en el wikitexto: "| image = X.png".
fn infobox_field(wikitext: &str, keys: &[&str]) -> Option<String> {
    for line in wikitext.lines() {
        let l = line.trim_start().trim_start_matches('|').trim_start();
        for k in keys {
            if let Some(rest) = l.strip_prefix(k) {
                let rest = rest.trim_start();
                if let Some(v) = rest.strip_prefix('=') {
                    let v = v.trim();
                    let v = v.trim_start_matches("[[").trim_start_matches("File:").trim_start_matches("Image:");
                    let v = v.split(['|', ']', '<', '{']).next().unwrap_or("").trim();
                    if v.contains('.') {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Imagen de la ficha del artículo de Wikipedia del juego (portada o logo).
fn wikipedia_image(agent: &ureq::Agent, name: &str, hint: Option<&str>) -> Option<Vec<u8>> {
    const API: &str = "https://en.wikipedia.org/w/api.php";
    let search = format!("{name} {} video game", hint.unwrap_or(""));
    let res = get_json(agent, API, &[("action", "query"), ("format", "json"), ("list", "search"), ("srsearch", &search), ("srlimit", "5")])?;
    let want = norm(name);
    let title = res["query"]["search"].as_array()?.iter().filter_map(|x| x["title"].as_str()).find(|t| {
        let base = t.split(" (").next().unwrap_or(t);
        let n = norm(base);
        n == want || (want.len() >= 3 && n.len() >= 3 && (n.starts_with(&want) || want.starts_with(&n))) || similar_title(base, name)
    })?.to_string();
    let page = get_json(agent, API, &[("action", "parse"), ("format", "json"), ("page", &title), ("prop", "wikitext"), ("section", "0"), ("redirects", "1")])?;
    let wikitext = page["parse"]["wikitext"]["*"].as_str()?;
    let file = infobox_field(wikitext, &["image", "cover", "logo"])?;
    let ftitle = format!("File:{file}");
    let info = get_json(agent, API, &[("action", "query"), ("format", "json"), ("titles", &ftitle), ("prop", "imageinfo"), ("iiprop", "url"), ("iiurlwidth", "600")])?;
    let pages = info["query"]["pages"].as_object()?;
    let ii = pages.values().next()?["imageinfo"].as_array()?.first()?.clone();
    let url = ii["thumburl"].as_str().or(ii["url"].as_str())?.to_string();
    get_bytes(agent, &url, 3_000_000).filter(|d| image::load_from_memory(d).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esperar_en_la_sala_no_es_jugar() {
        use std::time::{Duration, Instant};
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let mut c = PlayClock::default();
        c.tick_at(false, at(0));
        c.tick_at(false, at(3600)); // una hora en la sala
        assert_eq!(c.secs(), 0);
        c.tick_at(true, at(3600));
        c.tick_at(true, at(3900));
        c.tick_at(false, at(4200)); // 10 min de juego
        c.tick_at(false, at(9000));
        assert_eq!(c.secs(), 600);
        // las partidas guardadas por versiones de antes se siguen leyendo, con su duración
        let r: RoomRec = serde_json::from_str(r#"{"start":100,"end":160,"players":[],"games":[]}"#).unwrap();
        assert_eq!(r.played_secs(), 60);
    }

    #[test]
    fn ficha() {
        let w = "{{Infobox video game\n| title = Fortnite\n| image = FortniteLogo.svg\n| developer = Epic\n}}";
        assert_eq!(infobox_field(w, &["image", "cover", "logo"]).unwrap(), "FortniteLogo.svg");
        let w = "|logo=[[File:Osu! logo.png|200px]]";
        assert_eq!(infobox_field(w, &["image", "cover", "logo"]).unwrap(), "Osu! logo.png");
    }

    #[test]
    fn ajuste_vertical() {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 300, image::Rgb([200, 30, 30]))).write_to(&mut out, image::ImageFormat::Png).unwrap();
        let v = image::load_from_memory(&fit_vertical(out.get_ref())).unwrap();
        assert_eq!((v.width(), v.height()), (600, 900));
        // un icono pequeño no se toca
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::new(64, 64)).write_to(&mut out, image::ImageFormat::Png).unwrap();
        assert_eq!(image::load_from_memory(&fit_vertical(out.get_ref())).unwrap().width(), 64);
    }

    #[test]
    fn clave_catalogo() {
        assert_eq!(catalog_key("Pokémon Scarlet"), "pokemonscarlet");
        assert_eq!(catalog_key("HELLDIVERS™ 2"), "helldivers2");
        assert_eq!(catalog_key("Baldur's Gate 3"), "baldursgate3");
    }

    #[test]
    fn titulos_parecidos() {
        assert!(similar_title("Donkey Kong Country Returns HD", "Donkey Kong Country Returns"));
        assert!(similar_title("The Legend of Zelda: Breath of the Wild", "Legend of Zelda Breath of the Wild"));
        assert!(!similar_title("Mario Kart 8", "Mario Party"));
        assert!(!similar_title("Halo", "Halo Infinite Multiplayer Season Pass Bundle"));
    }

    #[test]
    fn variantes() {
        assert_eq!(name_variants("osu!(lazer)"), vec!["osu!(lazer)", "osu!", "osu"]);
    }

    #[test]
    fn imagen_reducida() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(500, 300, image::Rgba([10, 200, 30, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let out = shrink_image(&png.into_inner(), 128, 128).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!((img.width(), img.height()), (128, 128));
    }

    /// Prueba real de la colección de libretro: `cargo test -- --ignored libretro`
    #[test]
    #[ignore]
    fn libretro() {
        let a = agent();
        for (emu, g) in [("Dolphin", "Super Mario Sunshine"), ("Azahar", "Super Mario 3D Land"), ("PCSX2", "Shadow of the Colossus"), ("Cemu", "Mario Kart 8")] {
            let (_, repo) = crate::emu::platform(emu).unwrap();
            assert!(libretro_boxart(&a, repo, g).is_some(), "{g}");
        }
    }

    /// Prueba real contra la tienda de Steam: `cargo test -- --ignored tienda`
    #[test]
    #[ignore]
    fn tienda() {
        for g in ["Schedule I", "Fortnite", "League of Legends", "osu!(lazer)", "Minecraft Dungeons"] {
            assert!(fetch_store_cover(g, None).is_some(), "{g}");
        }
        assert!(fetch_store_cover("zzzz juego que no existe qqq", None).is_none());
        // de consola (emuladores)
        let switch = crate::emu::platform("Eden");
        for g in ["Donkey Kong Country Returns", "Mario Kart 8 Deluxe", "Super Mario Odyssey", "Pokémon Scarlet"] {
            assert!(fetch_store_cover(g, switch).is_some(), "{g}");
        }
        assert!(fetch_store_cover("Shadow of the Colossus", crate::emu::platform("PCSX2")).is_some());
        assert!(fetch_store_cover("Super Mario Sunshine", crate::emu::platform("Dolphin")).is_some());
    }
}

// ---- Controles por juego (ver controls.rs) ----

/// Lo elegido para este juego (por defecto si nunca se tocó).
pub fn controls_choice(game: &str) -> crate::controls::Choice {
    let all: HashMap<String, crate::controls::Choice> = read("controles.json");
    all.get(&catalog_key(game)).cloned().unwrap_or_default()
}

pub fn set_controls_choice(game: &str, c: &crate::controls::Choice) -> anyhow::Result<()> {
    let mut all: HashMap<String, crate::controls::Choice> = read("controles.json");
    all.insert(catalog_key(game), c.clone());
    write("controles.json", &all)
}

/// Lo que va al PC2 para este juego (None = por defecto).
pub fn controls_msg(game: &str) -> crate::controls::Msg {
    let c = controls_choice(game);
    crate::controls::Msg { game: game.to_string(), layout: c.custom.then_some(c.layout) }
}

/// Lo que se sabe de los controles del juego (catálogo del servidor `caratulas/controles.json`,
/// renovado cada 6 h). También por sus alias del catálogo de carátulas.
pub fn controls_info(game: &str) -> Option<crate::controls::GameInfo> {
    static MEM: std::sync::Mutex<Option<(std::time::Instant, HashMap<String, crate::controls::GameInfo>)>> = std::sync::Mutex::new(None);
    let mut g = MEM.lock().ok()?;
    if g.as_ref().is_none_or(|(t, _)| t.elapsed().as_secs() > 3600) {
        let dir = base().join("caratulas_catalogo2");
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("controles.json");
        let fresh = std::fs::metadata(&file).ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 6 * 3600);
        if !fresh {
            let mut body = Vec::new();
            if crate::update::get_file("caratulas/controles.json", &mut body, 4_000_000).is_ok() && serde_json::from_slice::<serde_json::Value>(&body).is_ok() {
                let _ = std::fs::write(&file, &body);
            }
        }
        let m = std::fs::read(&file).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        *g = Some((std::time::Instant::now(), m));
    }
    let m = &g.as_ref()?.1;
    let keys: Vec<String> = name_variants(game).iter().map(|v| catalog_key(v)).filter(|k| !k.is_empty()).collect();
    keys.iter().find_map(|k| m.get(k).cloned()).or_else(|| {
        // juegos de emulador: en el catálogo van como «consola:clave»
        keys.iter().find_map(|k| m.iter().find(|(mk, _)| mk.split_once(':').is_some_and(|(_, rest)| rest == k)).map(|(_, v)| v.clone()))
    })
}

/// Perfil de calidad de un juego (el elegido a mano o, si no, por su nombre).
pub fn quality_kind(p: &Profile, game: &str) -> crate::calidad::Kind {
    match p.game_quality.get(game).copied().unwrap_or_default() {
        crate::calidad::Kind::Auto => crate::calidad::classify(game),
        k => k,
    }
}

/// Calidad al jugar en uno de mis PCs: un preajuste o valores a mano.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PcQuality {
    /// 0 automática · 1 Wi-Fi · 2 cable · 3 datos móviles · 4 a mano.
    pub preset: u8,
    pub mbps: u32,
    pub fps: u32,
    #[serde(default)]
    pub res: Option<(u32, u32)>,
    pub codec: String,
}

impl Default for PcQuality {
    fn default() -> Self {
        Self { preset: 0, mbps: 20, fps: 60, res: None, codec: "auto".into() }
    }
}

impl PcQuality {
    /// (resolución, fps, Mbps, códec) que se piden al conectar.
    pub fn args(&self) -> (Option<(u32, u32)>, u32, u32, String) {
        match self.preset {
            1 => (None, 60, 15, self.codec.clone()),
            2 => (None, 60, 30, self.codec.clone()),
            3 => (Some((1280, 720)), 30, 6, self.codec.clone()),
            4 => (self.res, self.fps.clamp(30, 240), self.mbps.clamp(2, 150), self.codec.clone()),
            _ => (None, 60, 20, "auto".into()),
        }
    }
}

pub fn pc_quality(p: &Profile, id: &str) -> PcQuality {
    p.pc_quality.get(id).cloned().unwrap_or_default()
}

// ---------------------------------------------------------------- accesos (niveles + excepciones)

fn multi_max_default() -> u8 {
    8
}

/// Lo que puede hacer alguien que entra en este PC.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Perms {
    /// Puede entrar en este PC (si no, este nivel no entra nunca).
    #[serde(default = "default_true")]
    pub enter: bool,
    /// Ver y controlar el escritorio completo (si no, solo el juego).
    pub desktop: bool,
    /// Entrar con el PC bloqueado o recién encendido (y encenderlo a distancia).
    pub locked: bool,
    /// Unirse a una partida en curso.
    pub multi: bool,
    /// …como mucho en partidas de este número de jugadores (2, 4, 6 u 8).
    #[serde(default = "multi_max_default")]
    pub multi_max: u8,
    /// Apagar, reiniciar o suspender este PC.
    pub power: bool,
    /// Portapapeles compartido.
    pub clipboard: bool,
    /// Enviarme archivos.
    pub files: bool,
    /// Pedirme permiso cada vez que entre.
    pub ask: bool,
    /// Horario (de, a) en horas locales; None = a cualquier hora.
    #[serde(default)]
    pub schedule: Option<(u8, u8)>,
    /// Días de la semana en que puede entrar (0 = lunes … 6 = domingo); vacío = todos.
    #[serde(default)]
    pub days: Vec<u8>,
    /// Minutos al día como mucho; None = sin límite.
    #[serde(default)]
    pub daily_min: Option<u32>,
    /// Juegos que NO puede abrir.
    #[serde(default)]
    pub denied: Vec<String>,
    /// Horario y límite por día (7 días, lunes primero). Si está, manda sobre `schedule`,
    /// `days` y `daily_min`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<Vec<crate::store::DaySched>>,
}

impl Perms {
    /// El horario por días (si no lo hay, el que sale de horario + días + límite).
    pub fn week_view(&self) -> Vec<crate::store::DaySched> {
        if let Some(w) = self.week.as_ref().filter(|w| w.len() == 7) {
            return w.clone();
        }
        week_from(self.schedule, &self.days, self.daily_min)
    }
    fn all() -> Self {
        Self { enter: true, desktop: true, locked: true, multi: true, multi_max: 8, power: true, clipboard: true, files: true, ask: false, schedule: None, days: Vec::new(), daily_min: None, denied: Vec::new(), week: None }
    }
    fn play_only(ask: bool) -> Self {
        Self { enter: true, desktop: false, locked: false, multi: true, multi_max: 8, power: false, clipboard: false, files: false, ask, schedule: None, days: Vec::new(), daily_min: None, denied: Vec::new(), week: None }
    }
}

/// Los tres niveles. Por defecto: mis PCs todo; amigos y códigos, solo jugar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Access {
    pub mine: Perms,
    pub friends: Perms,
    pub guests: Perms,
}

impl Default for Access {
    fn default() -> Self {
        // (amigos y códigos ya pasan por la aprobación de la partida: no se pide permiso aparte)
        Self { mine: Perms::all(), friends: Perms::play_only(false), guests: Perms::play_only(false) }
    }
}

/// Nivel de acceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Mine,
    Friend,
    Guest,
}

/// Excepción de una persona: cada campo None = como su nivel.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct PermsOver {
    /// Sin acceso a este PC.
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub desktop: Option<bool>,
    #[serde(default)]
    pub locked: Option<bool>,
    #[serde(default)]
    pub multi: Option<bool>,
    #[serde(default)]
    pub multi_max: Option<u8>,
    #[serde(default)]
    pub power: Option<bool>,
    #[serde(default)]
    pub clipboard: Option<bool>,
    #[serde(default)]
    pub files: Option<bool>,
    #[serde(default)]
    pub ask: Option<bool>,
    #[serde(default)]
    pub schedule: Option<Option<(u8, u8)>>,
    #[serde(default)]
    pub days: Option<Vec<u8>>,
    #[serde(default)]
    pub daily_min: Option<Option<u32>>,
    #[serde(default)]
    pub denied: Option<Vec<String>>,
    /// Horario por días propio (None = como su nivel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<Vec<crate::store::DaySched>>,
}

/// Horario por días a partir del antiguo (de-a, días, límite).
pub fn week_from(schedule: Option<(u8, u8)>, days: &[u8], limit: Option<u32>) -> Vec<crate::store::DaySched> {
    use crate::store::DaySched;
    (0..7u8)
        .map(|d| {
            if !days.is_empty() && !days.contains(&d) {
                return DaySched { slots: Vec::new(), limit };
            }
            let slots = match schedule {
                None => vec![(0, 1440)],
                Some((a, b)) if a == b => vec![(0, 1440)],
                Some((a, b)) if a < b => vec![(a as u16 * 60, b as u16 * 60)],
                Some((a, b)) => vec![(0, b as u16 * 60), (a as u16 * 60, 1440)],
            };
            DaySched { slots, limit }
        })
        .collect()
}

impl PermsOver {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    /// Cuántas cosas cambia respecto a su nivel.
    pub fn count(&self) -> usize {
        [self.desktop.is_some(), self.locked.is_some(), self.multi.is_some() || self.multi_max.is_some(), self.power.is_some(), self.clipboard.is_some(), self.files.is_some(), self.ask.is_some(), self.schedule.is_some() || self.week.is_some(), self.days.is_some(), self.daily_min.is_some(), self.denied.is_some()]
            .iter()
            .filter(|b| **b)
            .count()
    }
}

/// Permisos de una persona: su nivel con sus excepciones. None = sin acceso (bloqueada).
pub fn effective(p: &Profile, level: Level, user: &str) -> Option<Perms> {
    let mut e = match level {
        Level::Mine => return Some(p.access.mine.clone()).filter(|m| m.enter),
        Level::Friend => p.access.friends.clone(),
        Level::Guest => p.access.guests.clone(),
    };
    if !e.enter {
        return None;
    }
    if let Some(o) = p.access_ex.get(user) {
        if o.blocked {
            return None;
        }
        e.desktop = o.desktop.unwrap_or(e.desktop);
        e.locked = o.locked.unwrap_or(e.locked);
        e.multi = o.multi.unwrap_or(e.multi);
        e.multi_max = o.multi_max.unwrap_or(e.multi_max);
        e.power = o.power.unwrap_or(e.power);
        e.clipboard = o.clipboard.unwrap_or(e.clipboard);
        e.files = o.files.unwrap_or(e.files);
        e.ask = o.ask.unwrap_or(e.ask);
        if let Some(s) = o.schedule {
            e.schedule = s;
        }
        if let Some(d) = &o.days {
            e.days = d.clone();
        }
        if let Some(d) = o.daily_min {
            e.daily_min = d;
        }
        if let Some(d) = &o.denied {
            e.denied = d.clone();
        }
        if let Some(w) = &o.week {
            e.week = Some(w.clone());
        } else if o.schedule.is_some() || o.days.is_some() || o.daily_min.is_some() {
            // (excepción antigua: su horario manda sobre el del nivel)
            e.week = None;
        }
    }
    Some(e)
}

/// Permisos de un invitado que no es amigo: las excepciones del nombre que dice solo le quitan cosas.
/// `by_invite` = entra con una invitación de la partida (ver `invited`).
pub fn unverified(p: &Profile, says: &str, by_invite: bool) -> Option<Perms> {
    let f = if by_invite { invited } else { effective };
    let mut e = f(p, Level::Guest, "")?;
    let o = f(p, Level::Guest, says)?;
    e.desktop &= o.desktop;
    e.locked &= o.locked;
    e.multi &= o.multi;
    e.multi_max = e.multi_max.min(o.multi_max);
    e.power &= o.power;
    e.clipboard &= o.clipboard;
    e.files &= o.files;
    e.ask |= o.ask;
    // (horario y límite puestos a esa persona, si su nivel no tiene ya los suyos)
    if e.week.is_none() && e.schedule.is_none() && e.days.is_empty() {
        (e.week, e.schedule, e.days) = (o.week.clone(), o.schedule, o.days.clone());
    }
    e.daily_min = match (e.daily_min, o.daily_min) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    for d in o.denied {
        if !e.denied.contains(&d) {
            e.denied.push(d);
        }
    }
    Some(e)
}

/// Permisos de alguien que entra con una invitación de la partida en curso: basta la invitación
/// (aunque su nivel no tenga «entrar» o «unirse»), pero solo para jugar en esa partida: sin
/// escritorio, sin PC bloqueado, sin apagar, sin portapapeles ni archivos y sin horario (quien
/// invita está en la partida). Se respetan los bloqueos explícitos y los juegos denegados.
pub fn invited(p: &Profile, level: Level, user: &str) -> Option<Perms> {
    let base = match level {
        Level::Mine => &p.access.mine,
        Level::Friend => &p.access.friends,
        Level::Guest => &p.access.guests,
    };
    let ex = p.access_ex.get(user);
    if ex.is_some_and(|o| o.blocked) {
        return None;
    }
    let mut e = Perms::play_only(false);
    e.denied = ex.and_then(|o| o.denied.clone()).unwrap_or_else(|| base.denied.clone());
    Some(e)
}

#[cfg(test)]
mod tests_accesos {
    use super::*;

    #[test]
    fn decir_que_eres_otro_no_da_permisos() {
        let mut p = Profile::default();
        p.access_ex.insert("ana".into(), PermsOver { desktop: Some(true), power: Some(true), files: Some(true), denied: Some(vec!["Juego X".into()]), ..Default::default() });
        p.access_ex.insert("pepe".into(), PermsOver { blocked: true, ..Default::default() });
        assert!(effective(&p, Level::Friend, "ana").unwrap().desktop);
        let a = unverified(&p, "ana", false).unwrap();
        assert!(!a.desktop && !a.power && !a.files);
        assert_eq!(a.denied, vec!["Juego X".to_string()], "lo que quita, sí");
        assert!(unverified(&p, "pepe", false).is_none() && unverified(&p, "pepe", true).is_none(), "un bloqueo sí vale");
        assert_eq!(unverified(&p, "nadie", false), effective(&p, Level::Guest, "nadie"));
    }

    #[test]
    fn invitacion_basta_solo_para_jugar() {
        let mut p = Profile::default();
        // el dueño cierra amigos y códigos del todo, y a «ana» además le da escritorio
        p.access.friends.enter = false;
        p.access.guests.enter = false;
        p.access.friends.denied = vec!["Juego X".into()];
        p.access_ex.insert("ana".into(), PermsOver { desktop: Some(true), files: Some(true), ..Default::default() });
        assert!(effective(&p, Level::Friend, "ana").is_none());
        let a = invited(&p, Level::Friend, "ana").unwrap();
        assert!(a.enter && a.multi && a.multi_max == 8 && !a.ask);
        assert!(!a.desktop && !a.locked && !a.power && !a.clipboard && !a.files);
        assert!(a.week.is_none() && a.schedule.is_none() && a.days.is_empty() && a.daily_min.is_none());
        assert_eq!(a.denied, vec!["Juego X".to_string()]);
        assert!(invited(&p, Level::Guest, "desconocido").is_some());
        // bloqueado explícitamente: ni con invitación
        p.access_ex.insert("pepe".into(), PermsOver { blocked: true, ..Default::default() });
        assert!(invited(&p, Level::Friend, "pepe").is_none());
    }

    #[test]
    fn niveles_con_excepciones() {
        let mut p = Profile::default();
        // por defecto: mis PCs todo, amigos solo jugar
        assert!(effective(&p, Level::Mine, "yo").unwrap().desktop);
        let f = effective(&p, Level::Friend, "ana").unwrap();
        assert!(!f.desktop && f.multi && !f.files);
        // excepción: a Ana le dejo el portapapeles y un horario
        p.access_ex.insert("ana".into(), PermsOver { clipboard: Some(true), schedule: Some(Some((17, 21))), ..Default::default() });
        let f = effective(&p, Level::Friend, "ana").unwrap();
        assert!(f.clipboard && !f.desktop);
        assert_eq!(f.schedule, Some((17, 21)));
        assert_eq!(p.access_ex["ana"].count(), 2);
        // otro amigo sigue con el nivel
        assert!(!effective(&p, Level::Friend, "luis").unwrap().clipboard);
        // bloqueada: sin acceso
        p.access_ex.insert("pepe".into(), PermsOver { blocked: true, ..Default::default() });
        assert!(effective(&p, Level::Guest, "pepe").is_none());
        // las excepciones no tocan a mis PCs
        p.access_ex.insert("yo".into(), PermsOver { blocked: true, ..Default::default() });
        assert!(effective(&p, Level::Mine, "yo").is_some());
    }
}

// ---------------------------------------------------------------- perfil público (tarjeta)

/// Lo personalizable del perfil (además del nombre y la foto).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Card {
    /// Frase o estado (80 caracteres como mucho).
    #[serde(default)]
    pub phrase: String,
    /// Color de acento (RGB).
    #[serde(default = "default_accent")]
    pub accent: [u8; 3],
    /// Marco del perfil: 1 = de mi color; cualquier otro = degradado con los colores de mi foto.
    #[serde(default)]
    pub frame: u8,
    /// Estadísticas que NO se enseñan: "hours", "games", "sessions", "partners", "fav_game".
    #[serde(default)]
    pub hide: Vec<String>,
    /// Juego favorito (nombre).
    #[serde(default)]
    pub fav_game: String,
    /// Hasta 3 juegos favoritos (nombres; "" = hueco vacío). Los perfiles viejos solo tienen
    /// `fav_game`: ver `favorites()`.
    #[serde(default)]
    pub favs: Vec<String>,
    /// Enseñar a qué estoy jugando.
    #[serde(default = "default_true")]
    pub show_game: bool,
    /// Medallas del expositor del perfil (ids, hasta 6; vacío = las más recientes).
    #[serde(default)]
    pub showcase: Vec<String>,
}

impl Card {
    /// Los 3 huecos de favoritos ("" = vacío), con el `fav_game` de los perfiles viejos.
    pub fn favorites(&self) -> [String; 3] {
        let mut out = [String::new(), String::new(), String::new()];
        if self.favs.is_empty() {
            out[0] = self.fav_game.clone();
        } else {
            for (i, f) in self.favs.iter().take(3).enumerate() {
                out[i] = f.clone();
            }
        }
        out
    }

    /// Cambia un hueco; `fav_game` queda con el primero no vacío (para versiones viejas).
    pub fn set_favorite(&mut self, slot: usize, name: String) {
        let mut f = self.favorites();
        if slot < 3 {
            f[slot] = name;
        }
        self.favs = f.to_vec();
        self.fav_game = f.iter().find(|x| !x.is_empty()).cloned().unwrap_or_default();
    }
}

fn default_accent() -> [u8; 3] {
    [110, 170, 255]
}

impl Default for Card {
    fn default() -> Self {
        Self { phrase: String::new(), accent: default_accent(), frame: 0, hide: Vec::new(), fav_game: String::new(), favs: Vec::new(), show_game: true, showcase: Vec::new() }
    }
}

fn banner_path() -> PathBuf {
    base().join("perfil_banner.jpg")
}

/// Banner del perfil (JPEG 600x200).
pub fn banner() -> Option<Vec<u8>> {
    std::fs::read(banner_gif_path()).or_else(|_| std::fs::read(banner_path())).ok()
}

fn banner_gif_path() -> PathBuf {
    base().join("perfil_banner.gif")
}

pub fn set_banner(image: &[u8]) -> anyhow::Result<()> {
    set_banner_crop(image, None)
}

/// Fondo del perfil con la zona elegida en el editor.
pub fn set_banner_crop(image: &[u8], crop: Option<Crop>) -> anyhow::Result<()> {
    std::fs::create_dir_all(base())?;
    if is_animated_gif(image) {
        std::fs::write(banner_gif_path(), shrink_gif_crop(image, 600, 200, GIF_BANNER_MAX, crop)?)?;
        let _ = std::fs::remove_file(banner_path());
    } else {
        // (a 1200×400: la tarjeta lo pinta a ~560×187 y en pantallas con escala se nota la diferencia)
        let img = apply_crop(image::load_from_memory(image)?, crop).resize_to_fill(1200, 400, image::imageops::FilterType::Lanczos3).to_rgb8();
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&img)?;
        std::fs::write(banner_path(), out.into_inner())?;
        let _ = std::fs::remove_file(banner_gif_path());
    }
    Ok(())
}

pub fn clear_banner() {
    let _ = std::fs::remove_file(banner_path());
    let _ = std::fs::remove_file(banner_gif_path());
}

/// Imagen recortada al tamaño y en JPEG (para el servidor: cabe en un mensaje).
pub fn to_jpeg(data: &[u8], w: u32, h: u32, quality: u8) -> anyhow::Result<Vec<u8>> {
    let img = image::load_from_memory(data)?.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&img)?;
    Ok(out.into_inner())
}

/// Estadísticas para el perfil: horas jugadas, juegos, partidas compartidas y con quién juegas más.
pub fn stats_json(me: &str) -> serde_json::Value {
    let m: HashMap<String, (u64, u64)> = read("tiempo_juego.json");
    let secs: u64 = m.values().map(|v| v.0).sum();
    let games = m.values().filter(|v| v.0 > 60).count();
    let h = room_history();
    let mut partners: HashMap<String, usize> = HashMap::new();
    for r in &h {
        for p in &r.players {
            let n = p.split(['-', ' ']).next().unwrap_or(p).to_string();
            if !n.eq_ignore_ascii_case(me) && !n.is_empty() {
                *partners.entry(n).or_default() += 1;
            }
        }
    }
    let mut top: Vec<(String, usize)> = partners.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // sesiones: cada juego que se abre en una sesión, en mi PC (anfitrión, también solo) o
    // uniéndome a la de otro; horas con Bridge;Gate: lo que han durado esas sesiones
    let plays = play_history();
    let sessions: usize = h.iter().map(|r| r.games.len()).sum::<usize>() + plays.iter().map(|r| r.games.len()).sum::<usize>();
    let bg_secs: u64 = h.iter().filter(|r| !r.games.is_empty()).map(|r| r.played_secs()).sum::<u64>() + plays.iter().filter(|r| !r.games.is_empty()).map(|r| r.played_secs()).sum::<u64>();
    // juegos: los de mi biblioteca (instalados + de mis cuentas), si la interfaz ya los ha contado
    let lib = LIBRARY_COUNT.load(std::sync::atomic::Ordering::Relaxed);
    serde_json::json!({ "hours": secs / 3600, "games": if lib > 0 { lib } else { games }, "sessions": sessions, "bg_hours": bg_secs / 3600, "partners": top.into_iter().take(3).map(|t| t.0).collect::<Vec<_>>() })
}

/// Juegos de mi biblioteca (instalados + de mis cuentas); lo pone la interfaz.
pub static LIBRARY_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Mi perfil público (JSON para el servidor): sin lo que el usuario ha decidido ocultar.
pub fn public_json(p: &Profile, me: &str, playing: &str) -> String {
    let hidden = |k: &str| p.card.hide.iter().any(|h| h == k);
    let mut stats = stats_json(me);
    if let Some(o) = stats.as_object_mut() {
        o.retain(|k, _| !hidden(if k == "bg_hours" { "hours" } else { k }));
    }
    serde_json::json!({
        "name": p.name,
        "phrase": p.card.phrase.chars().take(80).collect::<String>(),
        "accent": p.card.accent,
        "frame": p.card.frame,
        "fav_game": if hidden("fav_game") { "" } else { p.card.fav_game.as_str() },
        "fav_games": if hidden("fav_game") { Vec::new() } else { p.card.favorites().into_iter().filter(|f| !f.is_empty()).collect::<Vec<_>>() },
        "show_game": p.card.show_game,
        "showcase": p.card.showcase.iter().take(6).collect::<Vec<_>>(),
        "hide": p.card.hide,
        "edited": p.edited,
        "playing": if p.card.show_game { playing } else { "" },
        "stats": stats,
    })
    .to_string()
}

/// Los 3 colores más llamativos de una imagen (para el marco degradado). Por zonas de tono,
/// dando más peso a lo saturado y luminoso.
pub fn palette(image: &[u8]) -> Vec<[u8; 3]> {
    let Ok(img) = image::load_from_memory(image) else { return Vec::new() };
    let img = img.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgb8();
    let mut buckets = [(0f32, [0f32; 3]); 12];
    for p in img.pixels() {
        let [r, g, b] = p.0.map(|x| x as f32 / 255.0);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if mx < 0.12 {
            continue;
        }
        let h = if mx == mn {
            0.0
        } else if mx == r {
            ((g - b) / (mx - mn)).rem_euclid(6.0)
        } else if mx == g {
            (b - r) / (mx - mn) + 2.0
        } else {
            (r - g) / (mx - mn) + 4.0
        };
        let i = ((h / 6.0 * 12.0) as usize).min(11);
        let w = 0.15 + sat * mx;
        buckets[i].0 += w;
        for (c, v) in buckets[i].1.iter_mut().zip([r, g, b]) {
            *c += v * w;
        }
    }
    let mut idx: Vec<usize> = (0..12).filter(|i| buckets[*i].0 > 0.0).collect();
    idx.sort_by(|a, b| buckets[*b].0.partial_cmp(&buckets[*a].0).unwrap_or(std::cmp::Ordering::Equal));
    idx.into_iter()
        .take(3)
        .map(|i| {
            let (w, c) = buckets[i];
            // (un poco más vivos que la media, para que el marco luzca)
            c.map(|v| ((v / w).powf(0.8) * 255.0).clamp(0.0, 255.0) as u8)
        })
        .collect()
}

#[cfg(test)]
mod tests_paleta {
    use super::{image_size, shrink_image_crop};

    #[test]
    fn recorte_del_perfil() {
        // imagen 200x100: mitad izquierda roja, derecha azul; recortar la derecha
        let mut img = image::RgbImage::new(200, 100);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 100 { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) };
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        assert_eq!(image_size(&png), Some((200, 100)));
        let out = shrink_image_crop(&png, 64, 64, Some([0.5, 0.0, 0.5, 1.0])).unwrap();
        let o = image::load_from_memory(&out).unwrap().to_rgb8();
        assert_eq!(o.dimensions(), (64, 64));
        let px = o.get_pixel(32, 32).0;
        assert!(px[2] > 200 && px[0] < 50, "se ve la parte azul: {px:?}");
    }

    #[test]
    fn gif_animado_del_perfil() {
        use image::codecs::gif::GifEncoder;
        let mut gif = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut gif);
            for i in 0..30u8 {
                let img = image::RgbaImage::from_pixel(300, 300, image::Rgba([i * 8, 100, 255 - i * 8, 255]));
                enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(50, 1))).unwrap();
            }
        }
        assert!(super::is_animated_gif(&gif));
        let small = super::shrink_gif(&gif, 128, 128, super::GIF_AVATAR_MAX).unwrap();
        assert!(small.len() <= super::GIF_AVATAR_MAX);
        let f = super::gif_frames(&small, 200);
        assert!(f.len() > 1 && f[0].0.width() <= 128);
        assert!(!super::palette(&small).is_empty(), "la paleta sale del primer fotograma");
        let png = super::shrink_image(&gif, 64, 64).unwrap();
        assert!(!super::is_animated_gif(&png));
    }

    #[test]
    fn paleta_de_la_foto() {
        // mitad roja, mitad azul → dos colores dominantes: rojo y azul
        let mut img = image::RgbImage::new(16, 16);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 8 { image::Rgb([220, 30, 30]) } else { image::Rgb([30, 60, 220]) };
        }
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let p = super::palette(png.get_ref());
        assert!(p.len() >= 2);
        let top = &p[..2];
        assert!(top.iter().any(|c| c[0] > 150 && c[2] < 100) && top.iter().any(|c| c[2] > 150 && c[0] < 100), "{p:?}");
    }
}

#[cfg(test)]
mod favoritos_tests {
    use super::*;

    #[test]
    fn tres_favoritos_compatibles() {
        // perfil viejo: solo `fav_game`
        let mut c: Card = serde_json::from_str(r#"{"fav_game":"Iron Tide"}"#).unwrap();
        assert_eq!(c.favorites(), ["Iron Tide".to_string(), String::new(), String::new()]);
        c.set_favorite(2, "Ashfall".into());
        assert_eq!(c.favorites(), ["Iron Tide".to_string(), String::new(), "Ashfall".to_string()]);
        c.set_favorite(0, String::new());
        assert_eq!(c.fav_game, "Ashfall", "las versiones viejas ven el primero no vacío");
    }
}

// ---------------------------------------------------------------- juegos de mis otros PCs

/// Juegos que tiene cada uno de mis PCs (por su ID), vistos la última vez que me conecté:
/// (nombre, segundos jugados). Sirve para saber en qué PCs está un juego.
pub fn pc_games() -> HashMap<String, Vec<(String, u64)>> {
    std::fs::read(base().join("juegos_pcs.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

pub fn set_pc_games(pc: &str, games: Vec<(String, u64)>) {
    let mut all = pc_games();
    if all.get(pc) == Some(&games) {
        return;
    }
    all.insert(pc.to_string(), games);
    if let Ok(d) = serde_json::to_vec(&all) {
        let _ = std::fs::create_dir_all(base());
        let _ = std::fs::write(base().join("juegos_pcs.json"), d);
    }
}

/// Puestos del ranking vistos la última vez (por pestaña): usuario → puesto.
pub fn rank_seen(kind: &str) -> HashMap<String, u64> {
    let all: HashMap<String, HashMap<String, u64>> = std::fs::read(base().join("ranking_visto.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    all.get(kind).cloned().unwrap_or_default()
}

pub fn set_rank_seen(kind: &str, pos: HashMap<String, u64>) {
    let mut all: HashMap<String, HashMap<String, u64>> = std::fs::read(base().join("ranking_visto.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    all.insert(kind.to_string(), pos);
    if let Ok(d) = serde_json::to_vec(&all) {
        let _ = std::fs::write(base().join("ranking_visto.json"), d);
    }
}
