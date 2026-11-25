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

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Profile {
    pub name: String,
}

pub fn profile() -> Profile {
    let mut p: Profile = read("perfil.json");
    if p.name.trim().is_empty() {
        p.name = crate::store::computer_name();
    }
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
    let dir = base().join("caratulas_tienda");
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

fn fetch_store_cover(name: &str) -> Option<Vec<u8>> {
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
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(8))).build().into();
    let mut r = agent.get("https://store.steampowered.com/api/storesearch/").query("term", name).query("l", "english").query("cc", "US").call().ok()?;
    let raw = r.body_mut().with_config().limit(1_000_000).read_to_vec().ok()?;
    let resp: Resp = serde_json::from_slice(&raw).ok()?;
    // El primer resultado cuyo nombre se parezca de verdad (si no, mejor sin carátula que otra).
    let want = norm(name);
    let item = resp.items.into_iter().find(|i| {
        let n = norm(&i.name);
        n == want || (want.len() >= 5 && (n.starts_with(&want) || want.starts_with(&n)))
    })?;
    for url in [
        format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{}/library_600x900.jpg", item.id),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{}/library_600x900.jpg", item.id),
    ] {
        if let Ok(mut r) = agent.get(&url).call() {
            if let Ok(d) = r.body_mut().with_config().limit(2_000_000).read_to_vec() {
                if image::load_from_memory(&d).is_ok() {
                    return Some(d);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(fetch_store_cover("Minecraft Dungeons").is_some());
        assert!(fetch_store_cover("zzzz juego que no existe qqq").is_none());
    }
}
