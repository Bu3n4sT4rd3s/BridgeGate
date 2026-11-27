//! Calidad automática del vídeo (lo decide el PC1 y se lo pide al PC2 a mitad de partida):
//! - perfil por juego: competitivo (más fps, menos retraso), normal o tranquilo (menos fps, más
//!   calidad por imagen);
//! - modo ahorro con batería (portátil desenchufado): 720p, 30 fps y menos Mbps.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    /// Automático (por el nombre del juego).
    #[default]
    Auto,
    Competitive,
    Normal,
    Calm,
}

/// Juegos donde cada milisegundo cuenta.
const COMPETITIVE: &[&str] = &[
    "valorant", "counter-strike", "cs2", "overwatch", "fortnite", "league of legends", "teamfight", "apex", "rocket league", "rainbow six", "call of duty",
    "warzone", "osu", "brawlhalla", "street fighter", "tekken", "mortal kombat", "smash bros", "rematch", "geometry dash", "dota", "pubg", "the finals",
    "marvel rivals", "deadlock", "fc 2", "fifa", "ea sports fc", "guilty gear", "rivals of aether", "splitgate", "halo", "titanfall", "quake",
];

/// Juegos tranquilos: mejor imagen que fluidez.
const CALM: &[&str] = &[
    "stardew", "chill with you", "victoria", "civilization", "crusader kings", "europa universalis", "hearts of iron", "stellaris", "bloons", "visual novel",
    "love story", "you and me and her", "five hearts", "doki doki", "football manager", "solitaire", "hearthstone", "slay the spire", "balatro",
    "animal crossing", "the sims", "cities: skylines", "frostpunk", "into the breach", "papers, please", "tabletop", "chess", "touhou",
];

pub fn classify(name: &str) -> Kind {
    let n = name.to_lowercase();
    if COMPETITIVE.iter().any(|k| n.contains(k)) {
        Kind::Competitive
    } else if CALM.iter().any(|k| n.contains(k)) {
        Kind::Calm
    } else {
        Kind::Normal
    }
}

/// Lo que se pide al PC2. 0 = lo de la conexión (sin cambiar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Want {
    pub fps: u32,
    pub kbps: u32,
    /// Altura máxima del vídeo (0 = la de la conexión).
    pub height: u32,
}

impl Want {
    pub fn encode(&self) -> Vec<u8> {
        let mut p = (self.fps.min(u16::MAX as u32) as u16).to_le_bytes().to_vec();
        p.extend_from_slice(&self.kbps.to_le_bytes());
        p.extend_from_slice(&(self.height.min(u16::MAX as u32) as u16).to_le_bytes());
        p
    }

    pub fn decode(p: &[u8]) -> Option<Self> {
        (p.len() >= 8).then(|| Self {
            fps: u16::from_le_bytes([p[0], p[1]]) as u32,
            kbps: u32::from_le_bytes(p[2..6].try_into().unwrap()),
            height: u16::from_le_bytes([p[6], p[7]]) as u32,
        })
    }
}

/// Modo ahorro con batería: lo que se pide como mucho (configurable en el perfil).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saver {
    pub fps: u32,
    pub mbps: u32,
    /// Altura máxima (0 = sin bajar la resolución).
    pub height: u32,
}

impl Default for Saver {
    fn default() -> Self {
        Self { fps: 30, mbps: 6, height: 720 }
    }
}
/// Juegos tranquilos.
pub const CALM_FPS: u32 = 30;
/// Competitivos: hasta 120 fps si la pantalla del PC1 los enseña.
pub const COMPETITIVE_FPS: u32 = 120;

/// Calidad que toca. `base` = lo pedido al conectar (fps, kbps); `hz` = refresco de la pantalla del
/// PC1; `kind` ya resuelto (no Auto); `saver` = con batería y el modo ahorro activado (sus límites).
pub fn decide(base: (u32, u32), hz: u32, kind: Kind, saver: Option<Saver>) -> Want {
    let (mut fps, mut kbps, mut height) = (base.0, base.1, 0);
    match kind {
        Kind::Competitive => fps = fps.max(COMPETITIVE_FPS.min(hz.max(60))),
        Kind::Calm => fps = fps.min(CALM_FPS),
        _ => {}
    }
    if let Some(sv) = saver {
        fps = fps.min(sv.fps.max(10));
        kbps = kbps.min(sv.mbps.max(1) * 1000);
        height = sv.height;
    }
    Want { fps, kbps, height }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calidad_automatica() {
        assert_eq!(classify("VALORANT"), Kind::Competitive);
        assert_eq!(classify("Counter-Strike 2"), Kind::Competitive);
        assert_eq!(classify("EA SPORTS FC 25"), Kind::Competitive);
        assert_eq!(classify("Stardew Valley"), Kind::Calm);
        assert_eq!(classify("Terraria"), Kind::Normal);
        // competitivo: 120 fps solo si la pantalla llega
        assert_eq!(decide((60, 15000), 144, Kind::Competitive, None), Want { fps: 120, kbps: 15000, height: 0 });
        assert_eq!(decide((60, 15000), 60, Kind::Competitive, None).fps, 60);
        // tranquilo: menos fps, mismos Mbps (más calidad por imagen)
        assert_eq!(decide((60, 15000), 60, Kind::Calm, None), Want { fps: 30, kbps: 15000, height: 0 });
        // batería manda sobre todo
        assert_eq!(decide((60, 20000), 144, Kind::Competitive, Some(Saver::default())), Want { fps: 30, kbps: 6000, height: 720 });
        // ahorro configurable: 1080p (sin bajar), 45 fps, 10 Mbps
        assert_eq!(decide((60, 20000), 60, Kind::Normal, Some(Saver { fps: 45, mbps: 10, height: 0 })), Want { fps: 45, kbps: 10000, height: 0 });
        assert_eq!(decide((60, 15000), 60, Kind::Normal, None), Want { fps: 60, kbps: 15000, height: 0 });
        let w = Want { fps: 120, kbps: 9000, height: 720 };
        assert_eq!(Want::decode(&w.encode()), Some(w));
    }
}
