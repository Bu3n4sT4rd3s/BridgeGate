//! Notas de versión (`assets/notas.json`): qué trae cada compilación. Las enseña el aviso
//! «SE HA ACTUALIZADO» tras actualizar y el aviso «HAY VERSIÓN NUEVA» antes (las de la versión
//! nueva se bajan del servidor: no están en este programa).

use serde::Deserialize;
use std::sync::OnceLock;

/// Tipos de cambio (en este orden en filtros y totales).
pub const TIPOS: [&str; 4] = ["nuevo", "arreglo", "seguridad", "rendimiento"];

#[derive(Deserialize, Clone, Debug)]
pub struct Version {
    pub build: u32,
    #[serde(default)]
    pub fecha: String,
    /// (tipo, texto) — tipo ∈ [`TIPOS`]
    #[serde(default)]
    pub items: Vec<(String, String)>,
}

/// Lee un `notas.json` (los tipos desconocidos y las versiones vacías se descartan), de la más
/// nueva a la más antigua.
pub fn parse(b: &[u8]) -> Vec<Version> {
    let mut v: Vec<Version> = serde_json::from_slice(b).unwrap_or_default();
    for x in &mut v {
        x.items.retain(|(t, s)| TIPOS.contains(&t.as_str()) && !s.trim().is_empty());
    }
    v.retain(|x| !x.items.is_empty());
    v.sort_by(|a, b| b.build.cmp(&a.build));
    v.dedup_by_key(|x| x.build);
    v
}

/// Todas las notas que trae este programa (de la más nueva a la más antigua).
pub fn all() -> &'static [Version] {
    static V: OnceLock<Vec<Version>> = OnceLock::new();
    V.get_or_init(|| parse(include_bytes!("../assets/notas.json")))
}

/// Las versiones con `from_excl < build <= to_incl` (de la más nueva a la más antigua).
pub fn between(from_excl: u32, to_incl: u32) -> Vec<Version> {
    between_in(all(), from_excl, to_incl)
}

pub fn between_in(v: &[Version], from_excl: u32, to_incl: u32) -> Vec<Version> {
    v.iter().filter(|x| x.build > from_excl && x.build <= to_incl).cloned().collect()
}

/// Carpeta del perfil (la misma que `profile.rs`).
fn base() -> std::path::PathBuf {
    #[cfg(windows)]
    let b = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into()).join("Puente");
    #[cfg(not(windows))]
    let b = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into()).join(".puente");
    b
}

/// Última compilación cuyas notas ha visto el usuario (None = nunca: instalación nueva).
pub fn seen() -> Option<u32> {
    std::fs::read_to_string(base().join("notas_vista.txt")).ok()?.trim().parse().ok()
}

pub fn set_seen(build: u32) {
    let d = base();
    let _ = std::fs::create_dir_all(&d);
    let _ = std::fs::write(d.join("notas_vista.txt"), build.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_notas_se_leen() {
        assert!(!all().is_empty());
        assert!(all().windows(2).all(|w| w[0].build > w[1].build));
        let b = between(0, u32::MAX);
        assert_eq!(b.len(), all().len());
        assert!(between(10_000, 20_000).is_empty());
    }

    #[test]
    fn tipos_desconocidos_fuera() {
        let v = parse(br#"[{"build":3,"fecha":"x","items":[["raro","a"],["nuevo","b"]]},{"build":2,"items":[["raro","a"]]}]"#);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].items.len(), 1);
    }
}
