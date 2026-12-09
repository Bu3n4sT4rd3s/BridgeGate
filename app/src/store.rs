//! Datos locales de Puente, solo en este PC (no hay servidor de cuentas):
//! - identidad del dispositivo (clave Ed25519 para registrarse en la señalización + clave X25519 de Noise)
//! - en PC2: los PC1 emparejados con el hash Argon2id de su contraseña
//! - en PC1: los PC2 emparejados (ID + clave pública Noise fijada al emparejar)
//!
//! En Windows todo se cifra con DPAPI (ligado al usuario de Windows). Carpeta: %APPDATA%\Puente.

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const NOISE_PARAMS_IK: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";

#[derive(Serialize, Deserialize, Clone)]
pub struct Identity {
    /// Semilla Ed25519 (b64): identifica al host ante el servidor de señalización.
    pub ed25519: String,
    /// Clave privada/pública X25519 de Noise (b64).
    pub noise_private: String,
    pub noise_public: String,
    /// Nombre visible del equipo.
    pub name: String,
}

impl Identity {
    pub fn generate() -> Result<Self> {
        let seed: [u8; 32] = rand::random();
        let kp = snow::Builder::new(NOISE_PARAMS_IK.parse()?).generate_keypair()?;
        Ok(Self {
            ed25519: B64.encode(seed),
            noise_private: B64.encode(&kp.private),
            noise_public: B64.encode(&kp.public),
            name: computer_name(),
        })
    }

    pub fn signing_key(&self) -> Result<ed25519_dalek::SigningKey> {
        let seed: [u8; 32] = B64.decode(&self.ed25519)?.try_into().map_err(|_| anyhow::anyhow!("clave Ed25519 dañada"))?;
        Ok(ed25519_dalek::SigningKey::from_bytes(&seed))
    }

    pub fn host_id(&self) -> Result<String> {
        Ok(puente_proto::host_id_from_pubkey(&self.signing_key()?.verifying_key().to_bytes()))
    }

    pub fn noise_private(&self) -> Result<Vec<u8>> {
        Ok(B64.decode(&self.noise_private)?)
    }
}

/// Un PC1 autorizado en este PC2.
#[derive(Serialize, Deserialize, Clone)]
pub struct PairedClient {
    pub name: String,
    pub noise_public: String,
    /// Hash Argon2id (formato PHC) de la contraseña elegida por ese PC1.
    pub password_hash: String,
    pub paired_at: u64,
    /// Nombre que le da el dueño de este PC (si lo ha cambiado).
    #[serde(default)]
    pub alias: Option<String>,
    /// Nombre de perfil que envía ese PC1.
    #[serde(default)]
    pub profile_name: Option<String>,
    /// Juegos a los que NO puede acceder (por defecto, a todos los visibles).
    #[serde(default)]
    pub denied_games: Vec<String>,
    /// Puede ver y controlar el escritorio completo (si no, solo el juego).
    #[serde(default)]
    pub desktop: bool,
    /// Puede entrar con el PC bloqueado o apagado (encenderlo a distancia y desbloquearlo).
    #[serde(default)]
    pub locked: bool,
    /// Puede unirse a una partida en curso de otro (jugar juntos).
    #[serde(default = "yes")]
    pub multi: bool,
    /// Como mucho en partidas de este número de jugadores (2, 4, 6 u 8).
    #[serde(default = "eight")]
    pub multi_max: u8,
    /// Horario permitido (hora local): de `.0` a `.1` (p. ej. 17 → 21). None = siempre.
    #[serde(default)]
    pub schedule: Option<(u8, u8)>,
    /// Días de la semana en que puede entrar (0 = lunes … 6 = domingo). Vacío = todos.
    #[serde(default)]
    pub days: Vec<u8>,
    /// Minutos al día como mucho. None = sin límite.
    #[serde(default)]
    pub daily_limit_min: Option<u32>,
    /// Acceso de invitado: caduca en este instante (segundos Unix). None = permanente.
    #[serde(default)]
    pub expires_at: Option<u64>,
    /// Pedir permiso en este PC cada vez que entre.
    #[serde(default)]
    pub ask_each_time: bool,
    /// Puede apagar, reiniciar o suspender este PC.
    #[serde(default)]
    pub power: bool,
    /// Portapapeles compartido con ese PC.
    #[serde(default)]
    pub clipboard: bool,
    /// Puede enviarme archivos (van a Descargas\Puente).
    #[serde(default)]
    pub files: bool,
    /// Horario por días (sustituye a `schedule`, `days` y `daily_limit_min` si está).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<Vec<DaySched>>,
}

/// Un día del horario: tramos en minutos desde las 00:00 (`(17*60, 21*60)`; 1440 = medianoche)
/// y el límite de ese día. Sin tramos = ese día no se puede entrar.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct DaySched {
    #[serde(default)]
    pub slots: Vec<(u16, u16)>,
    #[serde(default)]
    pub limit: Option<u32>,
}

impl DaySched {
    pub fn all_day() -> Self {
        Self { slots: vec![(0, 1440)], limit: None }
    }
    pub fn open_at(&self, minute: u16) -> bool {
        self.slots.iter().any(|(a, b)| minute >= *a && minute < *b)
    }
    pub fn minutes(&self) -> u32 {
        self.slots.iter().map(|(a, b)| b.saturating_sub(*a) as u32).sum()
    }
}

/// «17:00» / «23:30» / «24:00».
pub fn hhmm(m: u16) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// ¿Está una hora dentro de un horario? (admite horarios que pasan la medianoche: 22 → 2).
fn eight() -> u8 {
    8
}

fn yes() -> bool {
    true
}

/// Día de la semana (0 = lunes) de un instante en segundos locales.
pub fn weekday(local_secs: i64) -> u8 {
    // el 1-1-1970 fue jueves
    ((local_secs.div_euclid(86_400) + 3).rem_euclid(7)) as u8
}

pub fn in_schedule(hour: u8, (from, to): (u8, u8)) -> bool {
    if from == to {
        true
    } else if from < to {
        hour >= from && hour < to
    } else {
        hour >= from || hour < to
    }
}

/// Acceso de invitado para el próximo emparejamiento (lo elige quien genera el código).
pub static NEXT_PAIR_EXPIRES: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

impl PairedClient {
    pub fn shown_name(&self) -> &str {
        self.alias.as_deref().or(self.profile_name.as_deref()).unwrap_or(&self.name)
    }
}

/// Un PC2 al que este PC1 puede conectarse.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PairedHost {
    pub name: String,
    pub host_id: String,
    pub noise_public: String,
    pub paired_at: u64,
    #[serde(default)]
    pub alias: Option<String>,
    #[serde(default)]
    pub profile_name: Option<String>,
    /// Calidad elegida para este PC: FPS, Mbps máximos, códec ("auto"…), resolución (None = la de esta pantalla).
    #[serde(default)]
    pub fps: Option<u32>,
    #[serde(default)]
    pub mbps: Option<u32>,
    #[serde(default)]
    pub codec: Option<String>,
    #[serde(default)]
    pub res: Option<(u32, u32)>,
    /// Direcciones MAC del PC2 (para encenderlo con Wake-on-LAN).
    #[serde(default)]
    pub macs: Vec<String>,
    /// Sensibilidad del ratón con este PC2 (multiplicador; None = 1).
    #[serde(default)]
    pub sens: Option<f32>,
}

impl PairedHost {
    pub fn shown_name(&self) -> &str {
        self.alias.as_deref().or(self.profile_name.as_deref()).unwrap_or(&self.name)
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

pub fn computer_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "PC".into())
}

pub fn huella(noise_public_b64: &str) -> String {
    // Huella corta para comparar a ojo en la aprobación (8 caracteres del SHA-256).
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(noise_public_b64.as_bytes());
    let s = data_encoding::BASE32_NOPAD.encode(&d[..5]);
    format!("{}-{}", &s[..4], &s[4..8])
}

pub struct Store {
    dir: PathBuf,
}

/// Cifrado DPAPI del equipo (lo usa el agente del servicio, que corre como SYSTEM).
pub static MACHINE_SCOPE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// Este hilo está escribiendo la copia para el servicio (cifrado del equipo).
    static EXPORTING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Carpeta con la copia para el servicio (la crea el instalador del servicio).
pub fn service_dir() -> PathBuf {
    std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into()).join("Puente").join("servicio")
}

/// ¿Está instalado el servicio (entrar con el PC bloqueado o sin sesión)?
pub fn service_enabled() -> bool {
    service_dir().join("activo").exists()
}

impl Store {
    pub fn open() -> Result<Self> {
        let dir = match std::env::var_os("PUENTE_DIR") {
            Some(d) => PathBuf::from(d),
            None => {
                #[cfg(windows)]
                let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into());
                #[cfg(not(windows))]
                let base = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into());
                base.join(if cfg!(windows) { "Puente" } else { ".puente" })
            }
        };
        Self::open_at(dir)
    }

    pub fn open_at(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir).with_context(|| format!("no se puede crear {}", dir.display()))?;
        Ok(Self { dir })
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, file: &str) -> Result<Option<T>> {
        let path = self.dir.join(file);
        if !path.exists() {
            return Ok(None);
        }
        let raw = std::fs::read(&path)?;
        let plain = unprotect(&raw).with_context(|| format!("{} está dañado o es de otro usuario de Windows", path.display()))?;
        Ok(Some(serde_json::from_slice(&plain)?))
    }

    fn write<T: Serialize>(&self, file: &str, value: &T) -> Result<()> {
        let plain = serde_json::to_vec_pretty(value)?;
        let data = protect(&plain)?;
        let tmp = self.dir.join(format!("{file}.tmp"));
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, self.dir.join(file))?; // escritura atómica
        Ok(())
    }

    /// Datos privados de otras partes (p. ej. la sesión de Epic), cifrados igual que el resto.
    pub fn load<T: for<'de> Deserialize<'de>>(&self, file: &str) -> Result<Option<T>> {
        self.read(file)
    }

    pub fn save<T: Serialize>(&self, file: &str, value: &T) -> Result<()> {
        self.write(file, value)
    }

    pub fn identity(&self) -> Result<Identity> {
        if let Some(id) = self.read::<Identity>("identidad.bin")? {
            return Ok(id);
        }
        let id = Identity::generate()?;
        self.write("identidad.bin", &id)?;
        Ok(id)
    }

    pub fn clients(&self) -> Result<Vec<PairedClient>> {
        Ok(self.read("pc1_autorizados.bin")?.unwrap_or_default())
    }

    pub fn save_clients(&self, c: &[PairedClient]) -> Result<()> {
        self.write("pc1_autorizados.bin", &c)?;
        self.export_for_service();
        Ok(())
    }

    /// Copia la identidad y los PC1 autorizados para el servicio (cifrado del equipo).
    pub fn export_for_service(&self) {
        // (las pruebas usan su propia identidad: nunca deben pisar la del servicio del PC)
        if !service_enabled() || MACHINE_SCOPE.load(std::sync::atomic::Ordering::Relaxed) || std::env::var_os("PUENTE_PRUEBA").is_some() {
            return;
        }
        let (Ok(id), Ok(clients)) = (self.identity(), self.clients()) else { return };
        EXPORTING.with(|e| e.set(true));
        let svc = Store { dir: service_dir() };
        // (para que el servicio abra el Puente del usuario, no su propia copia de Archivos de programa)
        #[cfg(windows)]
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(service_dir().join("usuario_exe.txt"), exe.display().to_string());
        }
        let r = svc.write("identidad.bin", &id).and_then(|_| svc.write("pc1_autorizados.bin", &clients));
        EXPORTING.with(|e| e.set(false));
        if let Err(e) = r {
            tracing::warn!("no se pudo copiar los datos para el servicio: {e:#}");
        }
    }

    pub fn hosts(&self) -> Result<Vec<PairedHost>> {
        Ok(self.read("pc2_emparejados.bin")?.unwrap_or_default())
    }

    pub fn save_hosts(&self, h: &[PairedHost]) -> Result<()> {
        self.write("pc2_emparejados.bin", &h)
    }

    /// Contraseña recordada para un PC2 (cifrada con DPAPI, solo este usuario de Windows).
    pub fn saved_password(&self, host_id: &str) -> Option<String> {
        let m: std::collections::HashMap<String, String> = self.read("contrasenas.bin").ok()??;
        m.get(host_id).cloned()
    }

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn save_password(&self, host_id: &str, pw: Option<&str>) -> Result<()> {
        let mut m: std::collections::HashMap<String, String> = self.read("contrasenas.bin")?.unwrap_or_default();
        match pw {
            Some(p) => m.insert(host_id.to_string(), p.to_string()),
            None => m.remove(host_id),
        };
        self.write("contrasenas.bin", &m)
    }
}

#[cfg(test)]
mod horario_tests {
    #[test]
    fn horario() {
        use super::in_schedule;
        assert!(in_schedule(18, (17, 21)));
        assert!(!in_schedule(21, (17, 21)));
        assert!(in_schedule(23, (22, 2)) && in_schedule(1, (22, 2)) && !in_schedule(3, (22, 2)));
        // 4-12-2026 (viernes) a mediodía
        assert_eq!(super::weekday(1_796_385_600), 4);
        assert_eq!(super::weekday(0), 3);
    }
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, true)
}

#[cfg(windows)]
fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    dpapi(data, false)
}

#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        // El servicio (agente) usa copias cifradas para el equipo, no para un usuario.
        let flags = if MACHINE_SCOPE.load(std::sync::atomic::Ordering::Relaxed) || EXPORTING.with(|e| e.get()) {
            CRYPTPROTECT_UI_FORBIDDEN | windows::Win32::Security::Cryptography::CRYPTPROTECT_LOCAL_MACHINE
        } else {
            CRYPTPROTECT_UI_FORBIDDEN
        };
        if encrypt {
            CryptProtectData(&input, None, None, None, None, flags, &mut out)?;
        } else {
            CryptUnprotectData(&input, None, None, None, None, flags, &mut out)?;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData as *mut _)));
        Ok(v)
    }
}

// Fuera de Windows (solo tests): sin cifrado.
#[cfg(not(windows))]
fn protect(data: &[u8]) -> Result<Vec<u8>> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    Ok(data.to_vec())
}

// ---------------------------------------------------------------- PC bloqueado (servicio)

/// Guarda (o borra) el PIN / contraseña de Windows para que el agente desbloquee solo al abrir
/// un juego. Cifrado para el equipo (el agente es SYSTEM).
pub fn save_unlock_pin(pin: Option<&str>) -> Result<()> {
    let path = service_dir().join("pin.bin");
    match pin.filter(|p| !p.is_empty()) {
        None => {
            let _ = std::fs::remove_file(path);
            Ok(())
        }
        Some(p) => {
            EXPORTING.with(|e| e.set(true));
            let r = Store { dir: service_dir() }.write("pin.bin", &p.to_string());
            EXPORTING.with(|e| e.set(false));
            r
        }
    }
}

pub fn has_unlock_pin() -> bool {
    service_dir().join("pin.bin").exists()
}

/// (en el agente)
pub fn unlock_pin() -> Option<String> {
    Store { dir: service_dir() }.read::<String>("pin.bin").ok().flatten()
}

/// Copia de la biblioteca del usuario para el agente (SYSTEM no ve los juegos del usuario).
pub fn export_library(version: u32, games: &[crate::library::Game]) {
    if std::env::var_os("PUENTE_PRUEBA").is_some() {
        return;
    }
    let _ = std::fs::write(service_dir().join("biblioteca.json"), serde_json::to_vec(&(version, games)).unwrap_or_default());
}

pub fn exported_library() -> (u32, Vec<crate::library::Game>) {
    std::fs::read(service_dir().join("biblioteca.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

/// Aviso entre el agente y el Puente del usuario (juego pendiente, volver a bloquear).
#[derive(Serialize, Deserialize)]
struct Marker {
    peer: String,
    id: String,
    ts: u64,
}

pub fn set_marker(name: &str, peer: &str, id: &str) {
    let m = Marker { peer: peer.into(), id: id.into(), ts: now_secs() };
    let _ = std::fs::write(service_dir().join(name), serde_json::to_vec(&m).unwrap_or_default());
}

pub fn clear_marker(name: &str) {
    let _ = std::fs::remove_file(service_dir().join(name));
}

/// Lo recoge (y lo borra) sea de quien sea, si es reciente.
pub fn take_any_marker(name: &str, max_age: u64) -> Option<String> {
    let path = service_dir().join(name);
    let m: Marker = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    let _ = std::fs::remove_file(&path);
    (now_secs().saturating_sub(m.ts) <= max_age).then_some(m.id)
}

/// Segundos desde que se dejó el aviso (None si no hay).
pub fn marker_age(name: &str) -> Option<u64> {
    let m: Marker = serde_json::from_slice(&std::fs::read(service_dir().join(name)).ok()?).ok()?;
    Some(now_secs().saturating_sub(m.ts))
}

/// Lo recoge (y lo borra) si es de ese PC1 y reciente.
pub fn take_marker(name: &str, peer: &str, max_age: u64) -> Option<String> {
    let path = service_dir().join(name);
    let m: Marker = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    if m.peer != peer {
        return None;
    }
    let _ = std::fs::remove_file(&path);
    (now_secs().saturating_sub(m.ts) <= max_age).then_some(m.id)
}
