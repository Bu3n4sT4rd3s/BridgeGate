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
    /// Hash Argon2id de la contraseña de la cuenta.
    #[serde(default)]
    pub password: String,
    /// PCs que piden pasar a esta cuenta.
    #[serde(default)]
    pub link_requests: Vec<Device>,
    /// Grupos de amigos (nombre → usuarios en minúsculas).
    #[serde(default)]
    pub groups: BTreeMap<String, BTreeSet<String>>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Store {
    /// nombre en minúsculas → usuario
    pub accounts: BTreeMap<String, Account>,
    /// PC → ajustes pendientes (el más reciente)
    pub configs: BTreeMap<String, ConfigItem>,
    /// PC → lo necesario para encenderlo a distancia (se guarda: el PC estará apagado)
    #[serde(default)]
    pub wake: BTreeMap<String, WakeEntry>,
    /// usuario (minúsculas) → perfil público
    #[serde(default)]
    pub profiles: BTreeMap<String, PublicProfile>,
}

/// Perfil público de un usuario (lo ve cualquiera que coincida con él en Puente).
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct PublicProfile {
    pub json: String,
    /// Imágenes en base64 (JPEG pequeños).
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub banner: String,
    /// Marco propio del avatar (PNG con transparencia).
    #[serde(default)]
    pub frame: String,
}

/// Tamaño máximo de cada imagen del perfil (base64): cabe holgada en un mensaje.
/// (los GIF animados del perfil pueden llegar a ~250 KB → ~340 KB en base64)
pub const PROFILE_IMAGE_MAX: usize = 1_450_000;
/// Todas las imágenes de perfil juntas (viven en memoria, guardar las copia otra vez, y el servidor tiene 128 MB).
const PROFILE_TOTAL_MAX: usize = 20_000_000;
/// Las de una cuenta de la autoprueba.
const PROFILE_TEST_MAX: usize = 100_000;
const MAX_BLOCKED: usize = 500;
const MAX_REQUESTS_IN: usize = 200;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
pub struct WakeEntry {
    /// JSON del PC: {"macs":[..], "port":u16, "ipv6":[..], "friends":bool}
    pub json: String,
    /// Su IP pública cuando lo mandó.
    pub ip: String,
    pub ts: u64,
}

impl WakeEntry {
    pub fn friends(&self) -> bool {
        serde_json::from_str::<serde_json::Value>(&self.json).ok().and_then(|v| v["friends"].as_bool()).unwrap_or(false)
    }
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

fn hash_password(pw: &str) -> Result<String, String> {
    use argon2::PasswordHasher;
    if pw.chars().count() < 4 {
        return Err("la contraseña debe tener al menos 4 caracteres".into());
    }
    argon2::Argon2::default().hash_password(pw.as_bytes()).map(|h| h.to_string()).map_err(|e| format!("argon2: {e}"))
}

fn verify_password(pw: &str, hash: &str) -> bool {
    use argon2::PasswordVerifier;
    argon2::PasswordHash::new(hash).is_ok_and(|h| argon2::Argon2::default().verify_password(pw.as_bytes(), &h).is_ok())
}

/// Escribe en `tmp`, lo fuerza al disco y lo pone en su sitio: un corte de luz deja el de antes.
pub fn write_sync(tmp: &std::path::Path, dst: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    std::fs::rename(tmp, dst)
}

fn clean_label(l: &str) -> String {
    l.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string()
}

impl Accounts {
    pub fn load(path: Option<PathBuf>) -> Self {
        // (si el archivo existe pero no se puede leer, no se arranca: empezar de cero lo sobrescribía)
        let store: Store = match path.as_ref().map(|p| (p, std::fs::read(p))) {
            None => Store::default(),
            Some((_, Err(e))) if e.kind() == std::io::ErrorKind::NotFound => Store::default(),
            Some((p, Err(e))) => panic!("no se puede leer {}: {e}", p.display()),
            Some((p, Ok(d))) => serde_json::from_slice(&d).unwrap_or_else(|e| panic!("{} está dañado: {e} (hay una copia en cuentas.dia.json)", p.display())),
        };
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
        let Some(p) = &self.path else {
            self.dirty = false;
            return;
        };
        // una copia al día, de antes de este cambio
        let copy = p.with_extension("dia.json");
        let old = std::fs::metadata(&copy).and_then(|m| m.modified()).map_or(true, |t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(86_400)));
        if old && p.exists() {
            let _ = std::fs::copy(p, &copy);
        }
        let tmp = p.with_extension("tmp");
        let r = serde_json::to_vec(&self.store).map_err(std::io::Error::other).and_then(|d| write_sync(&tmp, p, &d));
        match r {
            Ok(()) => self.dirty = false,
            // (se vuelve a intentar en la próxima vuelta)
            Err(e) => tracing::error!("no se pudieron guardar las cuentas: {e}"),
        }
    }

    /// Datos de la cuenta para las medallas.
    pub fn xp_data(&self, user: &str) -> crate::xp::AccData {
        let a = self.store.accounts.get(user);
        crate::xp::AccData { created: a.map(|a| a.created).unwrap_or(0), friends: a.map(|a| a.friends.len() as u64).unwrap_or(0) }
    }

    /// «usuario» o «usuario-PC» → nombre de la cuenta (si existe).
    pub fn resolve_user(&self, shown: &str) -> Option<String> {
        let n = shown.trim().to_ascii_lowercase();
        if self.store.accounts.contains_key(&n) {
            return Some(n);
        }
        let (head, _) = n.rsplit_once('-')?;
        self.store.accounts.contains_key(head).then(|| head.to_string())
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

    pub fn register(&mut self, device: &str, name: &str, label: &str, password: &str) -> Result<String, String> {
        if self.by_device.contains_key(device) {
            return Err("este PC ya tiene usuario".into());
        }
        let key = normalize_name(name)?;
        if self.store.accounts.contains_key(&key) {
            return Err("ese nombre de usuario ya existe".into());
        }
        // (el panel de soporte se abre por el nombre: que nadie lo herede si esa cuenta se borra)
        if std::env::var("PUENTE_ADMIN").is_ok_and(|a| a.trim().to_ascii_lowercase() == key) {
            return Err("ese nombre está reservado".into());
        }
        let password = hash_password(password)?;
        self.drop_link_requests_from(device);
        let acc = Account { name: name.trim().to_string(), devices: vec![Device { id: device.into(), label: clean_label(label) }], created: now(), password, ..Default::default() };
        self.store.accounts.insert(key.clone(), acc);
        self.by_device.insert(device.into(), key.clone());
        self.dirty = true;
        Ok(key)
    }

    fn drop_link_requests_from(&mut self, device: &str) {
        for a in self.store.accounts.values_mut() {
            a.link_requests.retain(|d| d.id != device);
        }
    }

    /// (PC sin cuenta) pide pasar a la cuenta `name`. Devuelve la cuenta a avisar.
    pub fn link_request(&mut self, device: &str, name: &str, label: &str) -> Result<String, String> {
        if self.by_device.contains_key(device) {
            return Err("este PC ya está a cargo de una cuenta".into());
        }
        let key = normalize_name(name)?;
        self.drop_link_requests_from(device);
        let a = self.store.accounts.get_mut(&key).ok_or("no existe ninguna cuenta con ese nombre")?;
        if a.link_requests.len() >= 10 {
            // (la más vieja deja sitio: si no, 10 peticiones falsas la dejaban sin poder añadir PCs)
            a.link_requests.remove(0);
        }
        a.link_requests.push(Device { id: device.into(), label: clean_label(label) });
        self.dirty = true;
        Ok(key)
    }

    /// (PC de la cuenta) acepta/rechaza. Devuelve la cuenta.
    pub fn link_answer(&mut self, by: &str, device: &str, ok: bool) -> Result<String, String> {
        let acc = self.account_of(by).cloned().ok_or("este PC no tiene cuenta")?;
        let a = self.store.accounts.get_mut(&acc).unwrap();
        let Some(i) = a.link_requests.iter().position(|d| d.id == device) else { return Err("esa petición ya no existe".into()) };
        let d = a.link_requests.remove(i);
        if ok {
            if self.by_device.contains_key(device) {
                return Err("ese PC ya está a cargo de otra cuenta".into());
            }
            let a = self.store.accounts.get_mut(&acc).unwrap();
            if a.devices.len() >= MAX_DEVICES {
                return Err("ya tienes demasiados PCs".into());
            }
            a.devices.push(d);
            self.by_device.insert(device.into(), acc.clone());
        }
        self.dirty = true;
        Ok(acc)
    }

    pub fn pending_link_of(&self, device: &str) -> Option<String> {
        self.store.accounts.values().find(|a| a.link_requests.iter().any(|d| d.id == device)).map(|a| a.name.clone())
    }

    pub fn change_password(&mut self, device: &str, password: &str) -> Result<(), String> {
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene cuenta")?;
        let h = hash_password(password)?;
        self.store.accounts.get_mut(&acc).unwrap().password = h;
        self.dirty = true;
        Ok(())
    }

    pub fn check_password(&self, device: &str, password: &str) -> Result<(), String> {
        let acc = self.account_of(device).ok_or("este PC no tiene cuenta")?;
        let a = self.store.accounts.get(acc).unwrap();
        if a.password.is_empty() || verify_password(password, &a.password) { Ok(()) } else { Err("contraseña incorrecta".into()) }
    }

    pub fn rename(&mut self, by: &str, device: &str, label: &str) -> Result<String, String> {
        let acc = self.account_of(by).cloned().ok_or("este PC no tiene cuenta")?;
        let device = if device.is_empty() { by } else { device };
        let a = self.store.accounts.get_mut(&acc).unwrap();
        let d = a.devices.iter_mut().find(|d| d.id == device).ok_or("ese PC no es tuyo")?;
        let l = clean_label(label);
        if l.is_empty() {
            return Err("el nombre no puede estar vacío".into());
        }
        d.label = l;
        self.dirty = true;
        Ok(acc)
    }

    /// Grupo de amigos (solo amigos; sin miembros, se borra).
    /// Mi perfil público (texto). Solo desde un PC de la cuenta.
    pub fn set_profile(&mut self, device: &str, json: &str) -> Result<(), String> {
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene cuenta")?;
        if json.len() > 6000 {
            return Err("perfil demasiado grande".into());
        }
        serde_json::from_str::<serde_json::Value>(json).map_err(|_| "perfil no válido".to_string())?;
        self.store.profiles.entry(acc).or_default().json = json.to_string();
        self.dirty = true;
        Ok(())
    }

    /// Imagen de mi perfil público ("avatar" o "banner").
    pub fn set_profile_image(&mut self, device: &str, kind: &str, b64: &str) -> Result<(), String> {
        use base64::Engine;
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene cuenta")?;
        if b64.len() > PROFILE_IMAGE_MAX {
            return Err("imagen demasiado grande".into());
        }
        if !b64.is_empty() && base64::engine::general_purpose::STANDARD.decode(b64).is_err() {
            return Err("imagen no válida".into());
        }
        let size = |p: &PublicProfile| p.avatar.len() + p.banner.len() + p.frame.len();
        let test = acc.starts_with(TEST_PREFIX);
        let now: usize = if test { self.store.profiles.get(&acc).map_or(0, size) } else { self.store.profiles.values().map(size).sum() };
        if !b64.is_empty() && now + b64.len() > if test { PROFILE_TEST_MAX } else { PROFILE_TOTAL_MAX } {
            return Err("ahora mismo no caben más imágenes de perfil".into());
        }
        let p = self.store.profiles.entry(acc).or_default();
        match kind {
            "avatar" => p.avatar = b64.to_string(),
            "banner" => p.banner = b64.to_string(),
            "frame" => p.frame = b64.to_string(),
            _ => return Err("tipo de imagen desconocido".into()),
        }
        self.dirty = true;
        Ok(())
    }

    /// Perfil público de un usuario (por su nombre, sin distinguir mayúsculas).
    pub fn profile(&self, user: &str) -> Option<&PublicProfile> {
        self.store.profiles.get(&user.to_lowercase())
    }

    pub fn set_group(&mut self, device: &str, name: &str, members: &[String]) -> Result<(), String> {
        let acc = self.account_of(device).cloned().ok_or("este PC no tiene cuenta")?;
        let name: String = name.chars().filter(|c| !c.is_control()).take(30).collect::<String>().trim().to_string();
        if name.is_empty() {
            return Err("el grupo necesita un nombre".into());
        }
        let a = self.store.accounts.get_mut(&acc).unwrap();
        let set: BTreeSet<String> = members.iter().filter_map(|m| normalize_name(m).ok()).filter(|m| a.friends.contains(m)).collect();
        if set.is_empty() {
            a.groups.remove(&name);
        } else {
            if !a.groups.contains_key(&name) && a.groups.len() >= 30 {
                return Err("demasiados grupos".into());
            }
            a.groups.insert(name, set);
        }
        self.dirty = true;
        Ok(())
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
        self.drop_link_requests_from(device);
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
        // (ni con un código de vinculación que pidió antes)
        self.link_codes.retain(|_, (a, _)| *a != acc);
        self.store.configs.remove(device);
        self.store.wake.remove(device);
        if a.devices.is_empty() {
            self.delete_account(&acc);
        }
        self.dirty = true;
        Ok(())
    }

    fn delete_account(&mut self, acc: &str) {
        if let Some(a) = self.store.accounts.remove(acc) {
            crate::xp::forget(acc);
            for d in a.devices {
                self.by_device.remove(&d.id);
                self.store.configs.remove(&d.id);
                self.store.wake.remove(&d.id);
            }
            // (que no los herede quien coja después este nombre)
            self.store.profiles.remove(acc);
            crate::tickets::forget(acc);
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

    fn device_info(&self, d: &Device, online: &dyn Fn(&str) -> bool, friend: bool) -> DeviceInfo {
        let on = online(&d.id);
        let wake = self.store.wake.get(&d.id).is_some_and(|w| !friend || w.friends());
        DeviceInfo { id: d.id.clone(), label: d.label.clone(), online: on, status: if on { self.status.get(&d.id).cloned().unwrap_or_default() } else { String::new() }, wake }
    }

    /// (PC2) guarda cómo encenderlo.
    /// Devuelve si ha cambiado (para avisar a los PCs de la cuenta y a sus amigos).
    pub fn set_wake(&mut self, device: &str, json: &str, ip: &str) -> Result<bool, String> {
        if self.account_of(device).is_none() {
            return Err("este PC no tiene usuario".into());
        }
        if json.len() > 2048 || serde_json::from_str::<serde_json::Value>(json).is_err() {
            return Err("datos de encendido no válidos".into());
        }
        let changed = self.store.wake.get(device).is_none_or(|w| w.json != json || w.ip != ip);
        if changed {
            self.store.wake.insert(device.to_string(), WakeEntry { json: json.to_string(), ip: ip.to_string(), ts: now() });
            self.dirty = true;
        }
        Ok(changed)
    }

    /// ¿Puede `me` encender `device`? Devuelve sus datos y su usuario.
    pub fn wake_target(&self, me: &str, device: &str) -> Result<(WakeEntry, String), String> {
        let mine = self.account_of(me).ok_or("este PC no tiene usuario")?;
        let owner = self.account_of(device).ok_or("ese PC no existe")?.clone();
        let w = self.store.wake.get(device).cloned().ok_or("ese PC no está preparado para encenderse a distancia (en él: Este PC → Encendido a distancia)")?;
        if *mine == owner {
            return Ok((w, owner));
        }
        let friends = self.store.accounts.get(mine).is_some_and(|a| a.friends.contains(&owner));
        if friends && w.friends() {
            return Ok((w, owner));
        }
        Err("no tienes permiso para encender ese PC".into())
    }

    /// Usuarios cuyos PCs pueden hacer de relevo para encender un PC de `owner`: el propio
    /// usuario y sus amigos (deben estar en la misma red, eso lo mira quien llama).
    pub fn relay_accounts(&self, owner: &str) -> BTreeSet<String> {
        let mut s: BTreeSet<String> = self.store.accounts.get(owner).map(|a| a.friends.clone()).unwrap_or_default();
        s.insert(owner.to_string());
        s
    }

    pub fn info(&self, device: &str, online: &dyn Fn(&str) -> bool) -> AccountInfo {
        let Some(acc) = self.account_of(device) else { return AccountInfo { pending_link: self.pending_link_of(device), ..Default::default() } };
        let Some(a) = self.store.accounts.get(acc) else { return AccountInfo::default() };
        let display = |k: &str| self.store.accounts.get(k).map(|x| x.name.clone()).unwrap_or_else(|| k.to_string());
        AccountInfo {
            name: Some(a.name.clone()),
            devices: a.devices.iter().map(|d| self.device_info(d, online, false)).collect(),
            friends: a
                .friends
                .iter()
                .filter_map(|f| self.store.accounts.get(f).map(|fa| FriendInfo { name: fa.name.clone(), devices: fa.devices.iter().map(|d| self.device_info(d, online, true)).collect() }))
                .collect(),
            requests_in: a.requests_in.iter().map(|k| display(k)).collect(),
            requests_out: self.store.accounts.iter().filter(|(_, x)| x.requests_in.contains(acc)).map(|(_, x)| x.name.clone()).collect(),
            blocked: a.blocked.iter().map(|k| display(k)).collect(),
            link_requests: a.link_requests.iter().map(|d| DeviceInfo { id: d.id.clone(), label: d.label.clone(), online: online(&d.id), status: String::new(), wake: false }).collect(),
            pending_link: None,
            has_password: !a.password.is_empty(),
            groups: a.groups.iter().map(|(g, m)| (g.clone(), m.iter().filter_map(|k| self.store.accounts.get(k).map(|x| x.name.clone())).collect())).collect(),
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
            if o.requests_in.len() >= MAX_REQUESTS_IN {
                return Err("ese usuario tiene demasiadas peticiones pendientes".into());
            }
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
            let b = &mut self.store.accounts.get_mut(&me).unwrap().blocked;
            if b.len() >= MAX_BLOCKED {
                return Err("tienes demasiados usuarios bloqueados".into());
            }
            b.insert(other.clone());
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
        // (datos de encendido de PCs que ya no están en ninguna cuenta)
        let n = self.store.wake.len();
        self.store.wake.retain(|d, _| self.by_device.contains_key(d));
        self.dirty |= self.store.wake.len() != n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfiles_publicos() {
        let mut a = Accounts::default();
        a.register("PC1", "Nova", "Portátil", "clave").unwrap();
        assert!(a.set_profile("PCX", "{}").is_err(), "un PC sin cuenta no tiene perfil");
        a.set_profile("PC1", r#"{"frase":"hola"}"#).unwrap();
        assert!(a.set_profile("PC1", "no es json").is_err());
        a.set_profile_image("PC1", "avatar", "aGVsbG8=").unwrap();
        assert!(a.set_profile_image("PC1", "avatar", &"A".repeat(PROFILE_IMAGE_MAX + 4)).is_err());
        assert!(a.set_profile_image("PC1", "fondo", "aGVsbG8=").is_err());
        let p = a.profile("NOVA").unwrap();
        assert!(p.json.contains("hola") && p.avatar == "aGVsbG8=" && p.banner.is_empty());
    }

    #[test]
    fn imagenes_con_tope_y_cuenta_borrada() {
        let mut a = Accounts::default();
        a.register("PC1", "Nova", "", "clave").unwrap();
        a.register("PZ", "zzprueba1", "", "clave").unwrap();
        assert!(a.set_profile_image("PZ", "avatar", &"A".repeat(PROFILE_TEST_MAX + 4)).is_err());
        a.set_profile_image("PC1", "avatar", "aGVsbG8=").unwrap();
        a.set_wake("PC1", "{}", "203.0.113.9").unwrap();
        a.link_code("PC1").unwrap();
        a.unlink("PC1", "PC1").unwrap();
        assert!(a.profile("nova").is_none() && a.store.wake.is_empty());
        assert!(a.link_codes.is_empty());
        // otra persona con el mismo nombre empieza de cero
        a.register("PC2", "Nova", "", "clave").unwrap();
        assert!(a.profile("nova").is_none());
    }

    #[test]
    #[should_panic(expected = "está dañado")]
    fn un_archivo_danado_no_se_sobrescribe() {
        let p = std::env::temp_dir().join(format!("puente-cuentas-mal-{}.json", std::process::id()));
        std::fs::write(&p, "{").unwrap();
        Accounts::load(Some(p));
    }

    #[test]
    fn encendido_a_distancia() {
        let mut a = Accounts::default();
        let off = |_: &str| false;
        a.register("PC1", "nova", "Portátil", "clave").unwrap();
        let code = a.link_code("PC1").unwrap();
        a.link("PC2", &code, "Sobremesa").unwrap();
        a.register("PCM", "marc", "PC-MARC", "clave").unwrap();
        assert!(a.wake_target("PC1", "PC2").is_err(), "sin preparar no se puede");
        a.set_wake("PC2", r#"{"macs":["AA-BB-CC-DD-EE-FF"],"port":40009,"friends":false}"#, "83.40.1.2").unwrap();
        assert!(a.info("PC1", &off).devices.iter().any(|d| d.id == "PC2" && d.wake));
        assert_eq!(a.wake_target("PC1", "PC2").unwrap().1, "nova");
        assert!(a.wake_target("PCM", "PC2").is_err(), "un extraño no");
        // amigos: solo si el PC lo permite
        a.friend_add("PCM", "nova").unwrap();
        a.friend_add("PC1", "marc").unwrap();
        assert!(a.wake_target("PCM", "PC2").is_err());
        assert!(!a.info("PCM", &off).friends[0].devices.iter().any(|d| d.wake));
        a.set_wake("PC2", r#"{"macs":["AA-BB-CC-DD-EE-FF"],"friends":true}"#, "83.40.1.2").unwrap();
        assert!(a.wake_target("PCM", "PC2").is_ok());
        assert!(a.relay_accounts("nova").contains("marc"));
        assert!(a.set_wake("PC2", "no es json", "x").is_err());
    }

    #[test]
    fn users_links_friends() {
        let mut a = Accounts::default();
        let off = |_: &str| false;
        assert!(a.register("PC1", "a b", "x", "clave").is_err());
        assert_eq!(a.register("PC1", "Nova", "Portátil", "clave").unwrap(), "nova");
        assert!(a.register("PC9", "NOVA", "x", "clave").is_err(), "nombre único sin distinguir mayúsculas");
        assert!(a.register("PC1", "otro", "x", "clave").is_err(), "un PC, un usuario");
        // vincular el segundo PC
        let code = a.link_code("PC1").unwrap();
        assert!(a.link("PC2", "MAL-CODE", "Sobremesa").is_err());
        assert_eq!(a.link("PC2", &code.to_lowercase(), "Sobremesa").unwrap(), "nova");
        assert!(a.link("PC3", &code, "x").is_err(), "un solo uso");
        assert_eq!(a.info("PC2", &off).devices.len(), 2);
        // contraseña y petición de vinculación con aceptación
        assert!(a.check_password("PC2", "clave").is_ok() && a.check_password("PC2", "mala").is_err());
        a.change_password("PC2", "nueva1").unwrap();
        assert!(a.check_password("PC1", "nueva1").is_ok());
        a.link_request("PC7", "nova", "Tele").unwrap();
        assert_eq!(a.info("PC7", &off).pending_link.as_deref(), Some("Nova"));
        assert_eq!(a.info("PC1", &off).link_requests[0].label, "Tele");
        a.link_answer("PC2", "PC7", true).unwrap();
        assert_eq!(a.info("PC7", &off).devices.len(), 3);
        a.rename("PC1", "PC7", "Salón").unwrap();
        assert!(a.info("PC1", &off).devices.iter().any(|d| d.label == "Salón"));
        a.unlink("PC1", "PC7").unwrap();
        // amigos
        a.register("PC3", "marc", "PC-MARC", "clave").unwrap();
        a.friend_add("PC3", "nova").unwrap();
        assert_eq!(a.info("PC1", &off).requests_in, vec!["marc"]);
        assert_eq!(a.info("PC3", &off).requests_out, vec!["Nova"]);
        a.friend_add("PC2", "marc").unwrap(); // aceptar desde el otro PC del mismo usuario
        a.set_group("PC1", "Familia", &["marc".into(), "nadie".into()]).unwrap();
        assert_eq!(a.info("PC2", &off).groups, vec![("Familia".to_string(), vec!["marc".to_string()])]);
        a.set_group("PC1", "Familia", &[]).unwrap();
        assert!(a.info("PC2", &off).groups.is_empty());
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
        assert!(a.register("PC5", "nova", "x", "clave").is_ok(), "el nombre queda libre");
    }

    #[test]
    fn persistence() {
        let dir = std::env::temp_dir().join(format!("puente-cuentas-{}", rand::random::<u32>()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("cuentas.json");
        let mut a = Accounts::load(Some(p.clone()));
        a.register("PC1", "laia", "x", "clave").unwrap();
        a.save();
        let b = Accounts::load(Some(p));
        assert_eq!(b.account_of("PC1").map(String::as_str), Some("laia"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
