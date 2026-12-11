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
    pub fn funcion(_name: &str) {}
    pub fn on_xp(_user: String, _json: String, _news: Vec<String>) {}
    /// Diferencia con UTC (s). La Vita no da la zona horaria por std: de momento, UTC.
    pub fn utc_offset() -> i64 {
        0
    }
}

pub mod encendido {
    /// (la Vita no puede encender PCs de su red con paquetes mágicos de momento)
    pub fn relay(_macs: &[String]) -> usize {
        0
    }
    pub fn mark_woken() {}
}


pub mod library {
    /// Juego de la biblioteca (la Vita no exporta biblioteca propia).
    #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
    pub struct Game {}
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
    pub fn offer_state() -> Option<(u32, Instant, bool)> {
        None
    }
    pub fn offer_notes() -> Vec<crate::notas::Version> {
        Vec::new()
    }
    pub fn offer_sample(_build: u32, _notes: Vec<crate::notas::Version>) {}
    pub fn offer_now() {}
    pub fn offer_later() {}
    pub fn idle() -> bool {
        true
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
