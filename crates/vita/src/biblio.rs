//! Juegos de mis PCs vistos al conectarme a cada uno (como `profile::pc_games` del PC): la
//! Biblioteca de la Vita los enseña aunque no haya sesión. Se guardan en `juegos.json`.

use crate::library::Game;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(serde::Serialize, serde::Deserialize, Clone, Default)]
pub struct Pc {
    pub label: String,
    pub games: Vec<Game>,
}

static CACHE: Mutex<Option<BTreeMap<String, Pc>>> = Mutex::new(None);

fn path() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("juegos.json")
}

pub fn todos() -> BTreeMap<String, Pc> {
    let mut g = CACHE.lock().unwrap();
    g.get_or_insert_with(|| std::fs::read(path()).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()).clone()
}

pub fn guardar(pc_id: &str, label: &str, games: &[Game]) {
    let mut all = todos();
    all.insert(pc_id.to_string(), Pc { label: label.to_string(), games: games.to_vec() });
    let _ = std::fs::write(path(), serde_json::to_vec(&all).unwrap_or_default());
    *CACHE.lock().unwrap() = Some(all);
}
