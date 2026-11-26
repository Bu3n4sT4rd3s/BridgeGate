//! Usuarios y amigos (J2). Lo único que el servidor guarda en disco: nombres de usuario, qué PCs
//! (IDs públicos) tiene cada uno, amistades, peticiones, bloqueos y los ajustes pendientes para PCs
//! apagados. Nada de contraseñas ni contenido de las partidas.

use puente_proto::{AccountInfo, ConfigItem, DeviceInfo, FriendInfo};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Usuarios de la autoprueba: se borran solos a las 2 h.
pub const TEST_PREFIX: &str = "zzprueba";
const MAX_DEVICES: usize = 8;
const MAX_FRIENDS: usize = 500;
const LINK_TTL: Duration = Duration::from_secs(5 * 60);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Device {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Account {
    /// Como lo escribió el usuario (se compara en minúsculas).
    pub name: String,
    pub devices: Vec<Device>,
    pub friends: BTreeSet<String>,
    /// Peticiones de amistad recibidas (nombres en minúsculas).
    pub requests_in: BTreeSet<String>,
    pub blocked: BTreeSet<String>,
    pub created: u64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Store {
    /// nombre en minúsculas → usuario
    pub accounts: BTreeMap<String, Account>,
    /// PC → ajustes pendientes (el más reciente)
    pub configs: BTreeMap<String, ConfigItem>,
}

/// Estado completo: lo guardado + lo que solo vive en memoria.
#[derive(Default)]
pub struct Accounts {
    pub store: Store,
    /// PC → usuario (índice)
    by_device: HashMap<String, String>,
    link_codes: HashMap<String, (String, Instant)>,
    /// código de partida → (PC, caduca, datos para conectar)
    room_codes: HashMap<String, (String, Instant, String)>,
    /// PC → estado publicado
    pub status: HashMap<String, String>,
    path: Option<PathBuf>,
    dirty: bool,
}

pub fn normalize_name(name: &str) -> Result<String, String> {
    let n = name.trim();
    let ok = (3..=20).contains(&n.chars().count()) && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !ok {
        return Err("el nombre debe tener de 3 a 20 letras, números, «_», «-» o «.» (sin espacios ni tildes)".into());
    }
    Ok(n.to_ascii_lowercase())
}

fn clean_label(l: &str) -> String {
    l.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string()
}

impl Accounts {
    pub fn load(path: Option<PathBuf>) -> Self {
        let store: Store = path.as_ref().and_then(|p| std::fs::read(p).ok()).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let mut a = Self { store, path, ..Default::default() };
        a.reindex();
        a
    }

    fn reindex(&mut self) {
        self.by_device = self.store.accounts.iter().flat_map(|(k, a)| a.devices.iter().map(move |d| (d.id.clone(), k.clone()))).collect();
    }

    /// Guarda si hubo cambios (escritura atómica).
    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Some(p) = &self.path else { return };
        let tmp = p.with_extension("tmp");
        if let Ok(d) = serde_json::to_vec(&self.store) {
            if std::fs::write(&tmp, d).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        }
    }

    pub fn account_of(&self, device: &str) -> Option<&String> {
        self.by_device.get(device)
    }

    /// PCs de un usuario.
    pub fn devices_of(&self, name: &str) -> Vec<String> {
        self.store.accounts.get(name).map(|a| a.devices.iter().map(|d| d.id.clone()).collect()).unwrap_or_default()
    }

    /// PCs a los que avisar si cambia algo de `name`: los suyos y los de sus amigos.
    pub fn audience(&self, name: &str) -> Vec<String> {
        let mut out = self.devices_of(name);
        if let Some(a) = self.store.accounts.get(name) {
            for f in a.friends.iter().chain(a.requests_in.iter()) {
                out.extend(self.devices_of(f));
            }
        }
        // y los que le han pedido amistad a él (para que vean el cambio de estado de la petición)
        for (k, a) in &self.store.accounts {
            if a.requests_in.contains(name) {
                out.extend(self.devices_of(k));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn register(&mut self, device: &str, name: &str, label: &str) -> Result<String, String> {
        if self.by_device.contains_key(device) {
            return Err("este PC ya tiene usuario".into());
        }
        let key = normalize_name(name)?;
        if self.store.accounts.contains_key(&key) {
            return Err("ese nombre de usuario ya existe".into());
        }
        let acc = Account { name: name.trim().to_string(), devices: vec![Device { id: device.into(), label: clean_label(label) }], created: now(), ..Default::default() };
        self.store.accounts.insert(key.clone(), acc);
        self.by_device.insert(device.into(), key.clone());
        self.dirty = true;
        Ok(key)
    }

    pub fn link_code(&mut self, device: &str) -> Result<String, String> {
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene usuario")?;
        self.link_codes.retain(|_, (_, t)| t.elapsed() < LINK_TTL);
        let code: String = (0..8).map(|_| b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"[rand::random_range(0..32)] as char).collect();
        let code = format!("{}-{}", &code[..4], &code[4..]);
        self.link_codes.insert(code.clone(), (acc, Instant::now()));
        Ok(code)
    }

    pub fn link(&mut self, device: &str, code: &str, label: &str) -> Result<String, String> {
        if self.by_device.contains_key(device) {
            return Err("este PC ya tiene usuario (quítalo antes de su usuario)".into());
        }
        let code = code.trim().to_ascii_uppercase();
        let (acc, t) = self.link_codes.remove(&code).ok_or("código incorrecto o caducado")?;
        if t.elapsed() > LINK_TTL {
            return Err("código caducado".into());
        }
        let a = self.store.accounts.get_mut(&acc).ok_or("ese usuario ya no existe")?;
        if a.devices.len() >= MAX_DEVICES {
            return Err("ese usuario ya tiene demasiados PCs".into());
        }
        a.devices.push(Device { id: device.into(), label: clean_label(label) });
        self.by_device.insert(device.into(), acc.clone());
        self.dirty = true;
        Ok(acc)
    }

    /// Quita un PC de su usuario (lo pide un PC de ese mismo usuario). Sin PCs, el usuario se borra.
    pub fn unlink(&mut self, by: &str, device: &str) -> Result<(), String> {
        let acc = self.account_of(by).cloned().ok_or("este PC no tiene usuario")?;
        if self.account_of(device) != Some(&acc) {
            return Err("ese PC no es de tu usuario".into());
        }
        let a = self.store.accounts.get_mut(&acc).unwrap();
        a.devices.retain(|d| d.id != device);
        self.by_device.remove(device);
        self.store.configs.remove(device);
        if a.devices.is_empty() {
            self.delete_account(&acc);
        }
        self.dirty = true;
        Ok(())
    }

    fn delete_account(&mut self, acc: &str) {
        if let Some(a) = self.store.accounts.remove(acc) {
            for d in a.devices {
                self.by_device.remove(&d.id);
                self.store.configs.remove(&d.id);
            }
        }
        for a in self.store.accounts.values_mut() {
            a.friends.remove(acc);
            a.requests_in.remove(acc);
            a.blocked.remove(acc);
        }
        self.dirty = true;
    }

    pub fn set_label(&mut self, device: &str, label: &str) -> Result<(), String> {
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene usuario")?;
        if let Some(d) = self.store.accounts.get_mut(&acc).and_then(|a| a.devices.iter_mut().find(|d| d.id == device)) {
            d.label = clean_label(label);
            self.dirty = true;
        }
        Ok(())
    }

    fn device_info(&self, d: &Device, online: &dyn Fn(&str) -> bool) -> DeviceInfo {
        let on = online(&d.id);
        DeviceInfo { id: d.id.clone(), label: d.label.clone(), online: on, status: if on { self.status.get(&d.id).cloned().unwrap_or_default() } else { String::new() } }
    }

    pub fn info(&self, device: &str, online: &dyn Fn(&str) -> bool) -> AccountInfo {
        let Some(acc) = self.account_of(device) else { return AccountInfo::default() };
        let Some(a) = self.store.accounts.get(acc) else { return AccountInfo::default() };
        let display = |k: &str| self.store.accounts.get(k).map(|x| x.name.clone()).unwrap_or_else(|| k.to_string());
        AccountInfo {
            name: Some(a.name.clone()),
            devices: a.devices.iter().map(|d| self.device_info(d, online)).collect(),
            friends: a
                .friends
                .iter()
                .filter_map(|f| self.store.accounts.get(f).map(|fa| FriendInfo { name: fa.name.clone(), devices: fa.devices.iter().map(|d| self.device_info(d, online)).collect() }))
                .collect(),
            requests_in: a.requests_in.iter().map(|k| display(k)).collect(),
            requests_out: self.store.accounts.iter().filter(|(_, x)| x.requests_in.contains(acc)).map(|(_, x)| x.name.clone()).collect(),
            blocked: a.blocked.iter().map(|k| display(k)).collect(),
        }
    }

    /// Devuelve el usuario al que hay que avisar.
    pub fn friend_add(&mut self, device: &str, name: &str) -> Result<String, String> {
        let me = self.account_of(device).cloned().ok_or("crea antes tu usuario")?;
        let other = normalize_name(name)?;
        if other == me {
            return Err("no puedes ser tu propio amigo".into());
        }
        let Some(o) = self.store.accounts.get(&other) else { return Err("no existe ningún usuario con ese nombre".into()) };
        if o.blocked.contains(&me) {
            // (no se le dice que le han bloqueado)
            return Ok(other);
        }
        let m = self.store.accounts.get(&me).unwrap();
        if m.friends.contains(&other) {
            return Err("ya sois amigos".into());
        }
        if m.friends.len() >= MAX_FRIENDS {
            return Err("demasiados amigos".into());
        }
        if m.requests_in.contains(&other) {
            // él ya me lo pidió: amistad aceptada
            let m = self.store.accounts.get_mut(&me).unwrap();
            m.requests_in.remove(&other);
            m.friends.insert(other.clone());
            m.blocked.remove(&other);
            self.store.accounts.get_mut(&other).unwrap().friends.insert(me);
        } else {
            self.store.accounts.get_mut(&me).unwrap().blocked.remove(&other);
            self.store.accounts.get_mut(&other).unwrap().requests_in.insert(me);
        }
        self.dirty = true;
        Ok(other)
    }

    pub fn friend_remove(&mut self, device: &str, name: &str) -> Result<String, String> {
        let me = self.account_of(device).cloned().ok_or("crea antes tu usuario")?;
        let other = normalize_name(name)?;
        if let Some(m) = self.store.accounts.get_mut(&me) {
            m.friends.remove(&other);
            m.requests_in.remove(&other);
        }
        if let Some(o) = self.store.accounts.get_mut(&other) {
            o.friends.remove(&me);
            o.requests_in.remove(&me);
        }
        self.dirty = true;
        Ok(other)
    }

    pub fn block(&mut self, device: &str, name: &str, on: bool) -> Result<String, String> {
        let me = self.account_of(device).cloned().ok_or("crea antes tu usuario")?;
        let other = normalize_name(name)?;
        if on {
            self.friend_remove(device, name)?;
            self.store.accounts.get_mut(&me).unwrap().blocked.insert(other.clone());
        } else {
            self.store.accounts.get_mut(&me).unwrap().blocked.remove(&other);
        }
        self.dirty = true;
        Ok(other)
    }

    /// PCs del amigo al que se invita (si de verdad es amigo).
    pub fn invite_targets(&self, device: &str, to: &str) -> Result<(String, Vec<String>), String> {
        let me = self.account_of(device).ok_or("crea antes tu usuario")?;
        let other = normalize_name(to)?;
        let m = self.store.accounts.get(me).ok_or("—")?;
        if !m.friends.contains(&other) {
            return Err("solo puedes invitar a tus amigos".into());
        }
        Ok((m.name.clone(), self.devices_of(&other)))
    }

    /// Ajustes de un PC de mi usuario para otro PC de mi usuario.
    pub fn push_config(&mut self, by: &str, device: &str, json: &str) -> Result<ConfigItem, String> {
        let acc = self.account_of(by).ok_or("este PC no tiene usuario")?;
        if self.account_of(device) != Some(acc) || by == device {
            return Err("ese PC no es otro de tus PCs".into());
        }
        if json.len() > 32 * 1024 {
            return Err("ajustes demasiado grandes".into());
        }
        let item = ConfigItem { from_device: by.into(), ts: now().max(self.store.configs.get(device).map(|c| c.ts + 1).unwrap_or(0)), json: json.into() };
        self.store.configs.insert(device.into(), item.clone());
        self.dirty = true;
        Ok(item)
    }

    pub fn pending_config(&self, device: &str) -> Option<ConfigItem> {
        self.store.configs.get(device).cloned()
    }

    pub fn ack_config(&mut self, device: &str, ts: u64) {
        if self.store.configs.get(device).is_some_and(|c| c.ts <= ts) {
            self.store.configs.remove(device);
            self.dirty = true;
        }
    }

    pub fn register_code(&mut self, device: &str, code: &str, ttl: u32, json: &str) -> Result<(), String> {
        let code = code.trim().to_ascii_uppercase();
        if !(4..=16).contains(&code.len()) {
            return Err("código inválido".into());
        }
        self.room_codes.retain(|_, (_, t, _)| *t > Instant::now());
        if self.room_codes.get(&code).is_some_and(|(d, _, _)| d != device) {
            return Err("ese código ya existe".into());
        }
        if self.room_codes.values().filter(|(d, _, _)| d == device).count() >= 8 {
            return Err("demasiados códigos".into());
        }
        if json.len() > 2048 {
            return Err("datos demasiado grandes".into());
        }
        self.room_codes.insert(code, (device.into(), Instant::now() + Duration::from_secs(ttl.clamp(60, 24 * 3600) as u64), json.into()));
        Ok(())
    }

    pub fn drop_code(&mut self, device: &str, code: &str) {
        let code = code.trim().to_ascii_uppercase();
        if self.room_codes.get(&code).is_some_and(|(d, _, _)| d == device) {
            self.room_codes.remove(&code);
        }
    }

    pub fn resolve_code(&mut self, code: &str) -> Option<(String, String)> {
        let code = code.trim().to_ascii_uppercase();
        self.room_codes.retain(|_, (_, t, _)| *t > Instant::now());
        self.room_codes.get(&code).map(|(d, _, j)| (d.clone(), j.clone()))
    }

    /// Borra los usuarios de la autoprueba con más de 2 h.
    pub fn cleanup_tests(&mut self) {
        let old: Vec<String> = self.store.accounts.iter().filter(|(k, a)| k.starts_with(TEST_PREFIX) && now().saturating_sub(a.created) > 2 * 3600).map(|(k, _)| k.clone()).collect();
        for k in old {
            self.delete_account(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn users_links_friends() {
        let mut a = Accounts::default();
        let off = |_: &str| false;
        assert!(a.register("PC1", "a b", "x").is_err());
        assert_eq!(a.register("PC1", "Nova", "Portátil").unwrap(), "nova");
        assert!(a.register("PC9", "NOVA", "x").is_err(), "nombre único sin distinguir mayúsculas");
        assert!(a.register("PC1", "otro", "x").is_err(), "un PC, un usuario");
        // vincular el segundo PC
        let code = a.link_code("PC1").unwrap();
        assert!(a.link("PC2", "MAL-CODE", "Sobremesa").is_err());
        assert_eq!(a.link("PC2", &code.to_lowercase(), "Sobremesa").unwrap(), "nova");
        assert!(a.link("PC3", &code, "x").is_err(), "un solo uso");
        assert_eq!(a.info("PC2", &off).devices.len(), 2);
        // amigos
        a.register("PC3", "marc", "PC-MARC").unwrap();
        a.friend_add("PC3", "nova").unwrap();
        assert_eq!(a.info("PC1", &off).requests_in, vec!["marc"]);
        assert_eq!(a.info("PC3", &off).requests_out, vec!["Nova"]);
        a.friend_add("PC2", "marc").unwrap(); // aceptar desde el otro PC del mismo usuario
        assert_eq!(a.info("PC1", &off).friends[0].name, "marc");
        assert_eq!(a.info("PC3", &off).friends[0].devices.len(), 2);
        assert!(a.invite_targets("PC3", "nova").unwrap().1.contains(&"PC2".to_string()));
        // bloquear: deja de ser amigo y sus peticiones no llegan
        a.block("PC1", "marc", true).unwrap();
        assert!(a.info("PC3", &off).friends.is_empty());
        a.friend_add("PC3", "nova").unwrap();
        assert!(a.info("PC1", &off).requests_in.is_empty());
        assert!(a.invite_targets("PC3", "nova").is_err());
        // ajustes para un PC apagado de mi usuario
        assert!(a.push_config("PC3", "PC1", "{}").is_err());
        let it = a.push_config("PC2", "PC1", r#"{"room_max":2}"#).unwrap();
        assert_eq!(a.pending_config("PC1").unwrap().json, r#"{"room_max":2}"#);
        a.ack_config("PC1", it.ts);
        assert!(a.pending_config("PC1").is_none());
        // códigos de partida
        a.register_code("PC1", "abcd12", 600, "{}").unwrap();
        assert!(a.register_code("PC3", "ABCD12", 600, "{}").is_err());
        assert_eq!(a.resolve_code("abcd12").map(|x| x.0).as_deref(), Some("PC1"));
        // desvincular: sin PCs, el usuario desaparece
        a.unlink("PC1", "PC2").unwrap();
        a.unlink("PC1", "PC1").unwrap();
        assert!(a.info("PC1", &off).name.is_none());
        assert!(a.register("PC5", "nova", "x").is_ok(), "el nombre queda libre");
    }

    #[test]
    fn persistence() {
        let dir = std::env::temp_dir().join(format!("puente-cuentas-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("cuentas.json");
        let mut a = Accounts::load(Some(p.clone()));
        a.register("PC1", "laia", "x").unwrap();
        a.save();
        let b = Accounts::load(Some(p));
        assert_eq!(b.account_of("PC1").map(String::as_str), Some("laia"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
