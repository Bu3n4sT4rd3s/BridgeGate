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
pub fn shrink_image(data: &[u8], w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
    let img = image::load_from_memory(data)?;
    let img = img.resize_to_fill(w, h, image::imageops::FilterType::Triangle);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

// ---------------------------------------------------------------- perfil

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Profile {
    pub name: String,
    /// "oscuro", "claro" o "" (como Windows).
    #[serde(default)]
    pub theme: String,
    /// "es" o "en".
    #[serde(default)]
    pub lang: String,
    /// Mientras alguien juega a distancia: pantalla negra de privacidad en los monitores de este PC.
    #[serde(default)]
    pub privacy_screen: bool,
    /// Mientras alguien juega a distancia: silenciar los altavoces de este PC.
    #[serde(default)]
    pub mute_remote: bool,
    /// Jugar juntos: máximo de jugadores a la vez en este PC.
    #[serde(default = "default_room_max")]
    pub room_max: u8,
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
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            theme: String::new(),
            lang: String::new(),
            privacy_screen: false,
            mute_remote: false,
            room_max: default_room_max(),
            room_approval: default_one(),
            room_guests_launch: false,
            room_others_invite: false,
            lock_on_open: false,
            room_spectators: default_room_max(),
        }
    }
}

fn default_room_max() -> u8 {
    4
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
pub fn profile_cached() -> Profile {
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, Profile)>> = std::sync::Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((t, p)) = c.as_ref() {
        if t.elapsed() < std::time::Duration::from_secs(1) {
            return p.clone();
        }
    }
    let p = profile();
    *c = Some((std::time::Instant::now(), p.clone()));
    p
}

pub fn save_profile(p: &Profile) -> anyhow::Result<()> {
    write("perfil.json", p)
}

fn avatar_path() -> PathBuf {
    base().join("perfil.png")
}

/// Foto de perfil (PNG 128x128), si hay.
pub fn avatar() -> Option<Vec<u8>> {
    std::fs::read(avatar_path()).ok()
}

/// Cambia la foto de perfil a partir de cualquier imagen.
pub fn set_avatar(image: &[u8]) -> anyhow::Result<()> {
    let png = shrink_image(image, 128, 128)?;
    std::fs::create_dir_all(base())?;
    std::fs::write(avatar_path(), png)?;
    Ok(())
}

pub fn clear_avatar() {
    let _ = std::fs::remove_file(avatar_path());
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
    let m: HashMap<String, (u64, u64)> = read("tiempo_juego.json");
    m.get(id).copied().unwrap_or_default()
}

pub fn add_playtime(id: &str, secs: u64) {
    let mut m: HashMap<String, (u64, u64)> = read("tiempo_juego.json");
    let e = m.entry(id.to_string()).or_default();
    e.0 += secs;
    e.1 = crate::store::now_secs();
    let _ = write("tiempo_juego.json", &m);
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
}

pub fn room_history() -> Vec<RoomRec> {
    read("partidas.json")
}

pub fn add_room_history(r: RoomRec) {
    let mut h = room_history();
    h.push(r);
    let n = h.len();
    if n > 100 {
        h.drain(..n - 100);
    }
    let _ = write("partidas.json", &h);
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
    let dir = base().join("caratulas_tienda2"); // (2: búsqueda ampliada; se olvidan los «no encontrada» antiguos)
    let key = short_hash(&name.to_lowercase());
    let file = dir.join(format!("{key}.jpg"));
    let miss = dir.join(format!("{key}.no"));
    if let Ok(d) = std::fs::read(&file) {
        return Some(d);
    }
    if miss.exists() {
        return None;
    }
    let found = fetch_store_cover(name);
    let _ = std::fs::create_dir_all(&dir);
    match &found {
        Some(d) => {
            let _ = std::fs::write(&file, d);
        }
        None => {
            let _ = std::fs::write(&miss, b"");
        }
    }
    found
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
    for x in [no_paren, plain] {
        if !x.is_empty() && !v.contains(&x) {
            v.push(x);
        }
    }
    v
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(8))).user_agent("Puente/1.0 (caratulas de juegos)").build().into()
}

fn get_bytes(agent: &ureq::Agent, url: &str, limit: u64) -> Option<Vec<u8>> {
    let mut r = agent.get(url).call().ok()?;
    r.body_mut().with_config().limit(limit).read_to_vec().ok()
}

fn fetch_store_cover(name: &str) -> Option<Vec<u8>> {
    let agent = agent();
    for variant in name_variants(name) {
        if let Some(c) = steam_search(&agent, &variant) {
            return Some(c);
        }
    }
    for variant in name_variants(name) {
        if let Some(c) = wikipedia_image(&agent, &variant) {
            return Some(c);
        }
    }
    None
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
    let mut r = agent.get("https://store.steampowered.com/api/storesearch/").query("term", name).query("l", "english").query("cc", "US").call().ok()?;
    let raw = r.body_mut().with_config().limit(1_000_000).read_to_vec().ok()?;
    let resp: Resp = serde_json::from_slice(&raw).ok()?;
    // El primer resultado cuyo nombre se parezca de verdad (si no, mejor sin carátula que otra).
    let want = norm(name);
    let item = resp.items.into_iter().find(|i| {
        let n = norm(&i.name);
        n == want || (want.len() >= 3 && n.len() >= 3 && (n.starts_with(&want) || want.starts_with(&n)))
    })?;
    for url in [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg", item.id),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{}/library_600x900.jpg", item.id),
    ] {
        if let Some(d) = get_bytes(agent, &url, 2_000_000).filter(|d| image::load_from_memory(d).is_ok()) {
            return Some(d);
        }
    }
    None
}

fn get_json(agent: &ureq::Agent, url: &str, query: &[(&str, &str)]) -> Option<serde_json::Value> {
    let mut req = agent.get(url);
    for (k, v) in query {
        req = req.query(*k, *v);
    }
    let mut r = req.call().ok()?;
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
fn wikipedia_image(agent: &ureq::Agent, name: &str) -> Option<Vec<u8>> {
    const API: &str = "https://en.wikipedia.org/w/api.php";
    let search = format!("{name} video game");
    let res = get_json(agent, API, &[("action", "query"), ("format", "json"), ("list", "search"), ("srsearch", &search), ("srlimit", "3")])?;
    let want = norm(name);
    let title = res["query"]["search"].as_array()?.iter().filter_map(|x| x["title"].as_str()).find(|t| {
        let n = norm(t.split(" (").next().unwrap_or(t));
        n == want || (want.len() >= 3 && n.len() >= 3 && (n.starts_with(&want) || want.starts_with(&n)))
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
    fn ficha() {
        let w = "{{Infobox video game\n| title = Fortnite\n| image = FortniteLogo.svg\n| developer = Epic\n}}";
        assert_eq!(infobox_field(w, &["image", "cover", "logo"]).unwrap(), "FortniteLogo.svg");
        let w = "|logo=[[File:Osu! logo.png|200px]]";
        assert_eq!(infobox_field(w, &["image", "cover", "logo"]).unwrap(), "Osu! logo.png");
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

    /// Prueba real contra la tienda de Steam: `cargo test -- --ignored tienda`
    #[test]
    #[ignore]
    fn tienda() {
        assert!(fetch_store_cover("Schedule I").is_some());
        assert!(fetch_store_cover("Fortnite").is_some());
        assert!(fetch_store_cover("League of Legends").is_some());
        assert!(fetch_store_cover("osu!(lazer)").is_some());
        assert!(fetch_store_cover("Minecraft Dungeons").is_some());
        assert!(fetch_store_cover("zzzz juego que no existe qqq").is_none());
    }
}
