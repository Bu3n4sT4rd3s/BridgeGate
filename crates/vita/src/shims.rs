//! Piezas mínimas de la app de PC que piden los módulos compartidos (account, store, connect…) y
//! que en la Vita no existen todavía (perfil completo, XP local, encendido a distancia).

pub mod profile {
    #[derive(Clone, Default)]
    pub struct Card {
        pub show_game: bool,
    }
    #[derive(Clone, Default)]
    pub struct Profile {
        pub name: String,
        pub card: Card,
        pub last_build: u32,
    }
    /// (lo usa la sala del anfitrión, que en la Vita no existe)
    #[derive(Default)]
    pub struct PlayClock;
    pub fn profile() -> Profile {
        Profile { name: crate::store::computer_name(), card: Card::default(), last_build: 0 }
    }
    pub fn profile_cached() -> Profile {
        profile()
    }
    pub fn duration_text(secs: u64) -> String {
        if secs < 3600 { format!("{} min", secs.div_ceil(60)) } else { format!("{} h {} min", secs / 3600, (secs % 3600) / 60) }
    }
}

pub mod xp {
    //! XP, nivel y medallas (como app/src/xp.rs): los da el servidor; aquí solo se guardan.
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    #[derive(Default)]
    struct Cache {
        data: HashMap<String, (Arc<serde_json::Value>, Instant)>,
        asked: HashMap<String, Instant>,
        news: Vec<String>,
    }
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    fn with<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
        f(CACHE.lock().unwrap().get_or_insert_with(Cache::default))
    }

    pub fn funcion(name: &str) {
        let _ = name;
    }
    pub fn on_xp(user: String, json: String, news: Vec<String>) {
        let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
        with(|c| {
            c.data.insert(user.to_lowercase(), (Arc::new(v), Instant::now()));
            c.news.extend(news);
        });
    }
    /// XP de un usuario («» = yo); la pide al servidor si no la hay o es vieja.
    pub fn get(user: &str) -> Option<Arc<serde_json::Value>> {
        let key = if user.is_empty() { crate::account::my_name()?.to_lowercase() } else { user.to_lowercase() };
        with(|c| {
            let cur = c.data.get(&key).cloned();
            let old = cur.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(60));
            if old && crate::account::online() && c.asked.get(&key).is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
                c.asked.insert(key.clone(), Instant::now());
                crate::account::send(puente_proto::AccReq::GetXp { user: if user.is_empty() { String::new() } else { key.clone() } });
            }
            cur.map(|c| c.0)
        })
    }
    /// Novedades de XP (subidas de nivel, medallas, tareas) aún por cerrar, en texto.
    pub fn take_news_peek() -> Vec<String> {
        with(|c| c.news.clone()).iter().filter_map(|n| take_one(n)).collect()
    }
    pub fn dismiss_news(text: &str) {
        let keep: Vec<String> = with(|c| c.news.clone()).into_iter().filter(|n| {
            let shown = take_one(n);
            shown.as_deref() != Some(text)
        }).collect();
        with(|c| c.news = keep);
    }
    fn take_one(n: &str) -> Option<String> {
        let mut it = n.split(':');
        match (it.next(), it.next(), it.next()) {
            (Some("nivel"), Some(l), _) => Some(format!("¡Nivel {l}!")),
            (Some("rango"), Some(r), Some(name)) => Some(format!("¡Nuevo rango {r}: {name}!")),
            (Some("tarea"), Some(_), _) => Some(format!("Tarea hecha: {}", &n[6..])),
            (Some("medalla"), Some(id), _) => Some(format!("Medalla: {id}")),
            _ => None,
        }
    }
    /// Diferencia con UTC (s). La Vita no da la zona horaria por std: de momento, UTC.
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    pub fn utc_offset() -> i64 {
        0
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    pub fn utc_offset() -> i64 {
        let t = crate::store::now_secs() as libc::time_t;
        // SAFETY: `tm` es solo números (vale a cero) y localtime_r escribe en él.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&t, &mut tm).is_null() { 0 } else { tm.tm_gmtoff as i64 }
        }
    }
}

pub mod encendido {
    /// (la Vita no puede encender PCs de su red con paquetes mágicos de momento)
    pub fn relay(_macs: &[String]) -> usize {
        0
    }
    pub fn mark_woken() {}
}


pub mod update {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};
    pub const BUILD: u32 = match option_env!("PUENTE_BUILD") {
        Some(s) => {
            let b = s.as_bytes();
            let mut n = 0u32;
            let mut i = 0;
            while i < b.len() {
                n = n * 10 + (b[i] - b'0') as u32;
                i += 1;
            }
            n
        }
        None => 0,
    };
    pub const OFFER_WAIT: Duration = Duration::from_secs(5 * 60);
    pub static OFFER_VIEWING: AtomicBool = AtomicBool::new(false);
    pub fn ui_beat() {}
    // (el aviso «HAY VERSIÓN NUEVA» de p5::novedades: lo lleva crate::actualizar)
    pub use crate::actualizar::{offer_later, offer_notes, offer_now, offer_state};
    pub fn offer_sample(_build: u32, _notes: Vec<crate::notas::Version>) {}
    /// Sin partida ni conexión en marcha.
    pub fn idle() -> bool {
        !crate::actualizar::EN_PARTIDA.load(std::sync::atomic::Ordering::Relaxed)
    }
}

pub mod pads {
    use crate::net::PadState;
    pub fn capture() {}
    /// Botones del mando de la Vita en formato de la app (para la pantalla del mando).
    pub fn live() -> Option<(u32, PadState)> {
        None
    }
}

pub mod win {
    pub mod ventana {
        pub fn round_corners(_radius: f32, _size: egui::Vec2) {}
    }
    pub mod bloqueo {
        pub fn start() {}
        pub fn stop() {}
    }
}

pub mod portatil {
    pub use crate::video;
}
