//! Ajustes propios de la Vita (`vita.json`): idioma, sonidos, calidad de la imagen y controles.

use std::sync::Mutex;

#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(default)]
pub struct Cfg {
    /// "" español · "en" inglés
    pub lang: String,
    pub sfx: bool,
    pub sfx_vol: u8,
    pub sfx_ui: u8,
    pub sfx_notices: bool,
    /// 30 o 60
    pub fps: u32,
    /// Mbps máximos (el Wi-Fi de la Vita es de 2,4 GHz)
    pub mbps: u32,
    /// L2/R2 en el panel trasero
    pub rear_triggers: bool,
    /// Micrófono al empezar la partida (voz de la partida)
    pub voice_default: bool,
    /// Datos de la sesión arriba a la izquierda
    pub stats: bool,
    /// Avisar cuando haya versión nueva (actualizar.rs). (`auto_update`, de versiones anteriores,
    /// se guardaba siempre en false y ya no se usa.)
    pub avisar_versiones: bool,
}

impl Default for Cfg {
    fn default() -> Self {
        Self { lang: String::new(), sfx: true, sfx_vol: 60, sfx_ui: 70, sfx_notices: true, fps: 30, mbps: 8, rear_triggers: true, voice_default: false, stats: true, avisar_versiones: true }
    }
}

static CFG: Mutex<Option<Cfg>> = Mutex::new(None);
/// (se mira muchas veces por fotograma: sin candado)
pub static EN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("vita.json")
}

pub fn get() -> Cfg {
    let mut g = CFG.lock().unwrap();
    g.get_or_insert_with(|| std::fs::read(path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()).clone()
}

pub fn set(c: Cfg) {
    let _ = std::fs::write(path(), serde_json::to_vec_pretty(&c).unwrap_or_default());
    apply(&c);
    *CFG.lock().unwrap() = Some(c);
}

/// Lo que se aplica al momento (sonidos de la interfaz).
pub fn apply(c: &Cfg) {
    EN.store(c.lang == "en", std::sync::atomic::Ordering::Relaxed);
    crate::ui::p5::sfx::apply(c.sfx_vol as f32 / 100.0, c.sfx_ui as f32 / 100.0, true, c.sfx_notices, 0);
    crate::ui::p5::sfx::set_on_quiet(c.sfx);
}
