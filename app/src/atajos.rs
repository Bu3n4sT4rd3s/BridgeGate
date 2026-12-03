//! Atajos de teclado configurables (F-120): acciones, combinación por defecto (algunas sin tecla)
//! y lo que el usuario cambie (Profile.shortcuts). Los usa la ventana del vídeo (client.rs) y se
//! editan en Ajustes › Atajos de teclado.

use std::collections::HashMap;

/// Combinación: modificadores + tecla (scancode, como los manda el PC1; 0x1xx = extendida).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub sc: u16,
}

impl Combo {
    const fn new(ctrl: bool, alt: bool, shift: bool, sc: u16) -> Self {
        Self { ctrl, alt, shift, sc }
    }

    /// «C+A+S+0x18» (para guardarlo).
    pub fn encode(&self) -> String {
        format!("{}{}{}{:#x}", if self.ctrl { "C+" } else { "" }, if self.alt { "A+" } else { "" }, if self.shift { "S+" } else { "" }, self.sc)
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut c = Self::new(false, false, false, 0);
        for p in s.split('+') {
            match p {
                "C" => c.ctrl = true,
                "A" => c.alt = true,
                "S" => c.shift = true,
                h => c.sc = u16::from_str_radix(h.trim_start_matches("0x"), 16).ok()?,
            }
        }
        (c.sc != 0).then_some(c)
    }

    /// «Ctrl+Mayús+O».
    pub fn label(&self, en: bool) -> String {
        let mut s = String::new();
        if self.ctrl {
            s += "Ctrl+";
        }
        if self.alt {
            s += "Alt+";
        }
        if self.shift {
            s += if en { "Shift+" } else { "Mayús+" };
        }
        s + &crate::controls::key_name(self.sc)
    }
}

/// Grupos para enseñarlas ordenadas.
pub const GROUPS: [(&str, &str); 5] = [("Partida", "Game"), ("Imagen", "Picture"), ("Calidad", "Quality"), ("Sonido", "Sound"), ("Juego y PC", "Game and PC")];

/// (clave, grupo, nombre ES, nombre EN, por defecto).
pub const ACTIONS: &[(&str, usize, &str, &str, Option<Combo>)] = &[
    ("overlay", 0, "Abrir/cerrar el menú de la partida", "Open/close the game menu", Some(Combo::new(true, false, true, 0x18))),
    ("chat", 0, "Escribir en el chat", "Write in the chat", Some(Combo::new(true, false, true, 0x14))),
    ("chat_toggle", 0, "Mostrar/ocultar el chat sobre el vídeo", "Show/hide the chat over the video", None),
    ("players", 0, "Ver los jugadores un momento", "See the players for a moment", None),
    ("lockpads", 0, "Bloquear los mandos de los demás (admin)", "Lock the others' controllers (admin)", Some(Combo::new(true, false, true, 0x30))),
    ("ask_keyboard", 0, "Pedir el teclado / pedir jugar", "Ask for the keyboard / ask to play", None),
    ("copy_code", 0, "Copiar el código de la partida", "Copy the game code", None),
    ("reconnect", 0, "Reconectar (si se ha quedado pillado)", "Reconnect (if it got stuck)", None),
    ("stats", 1, "Estadísticas encima del vídeo", "Stats over the video", Some(Combo::new(true, false, true, 0x17))),
    ("fullscreen", 1, "Pantalla completa", "Fullscreen", Some(Combo::new(true, true, true, 0x21))),
    ("release", 1, "Soltar el ratón", "Release the mouse", Some(Combo::new(true, true, true, 0x2C))),
    ("screenshot", 1, "Captura de pantalla", "Screenshot", Some(Combo::new(true, false, true, 0x19))),
    ("clip", 1, "Guardar los últimos 30 s", "Save the last 30 s", Some(Combo::new(true, false, true, 0x22))),
    ("desktop", 1, "Ver solo el juego / el escritorio", "Show game only / the desktop", None),
    ("mouse_mode", 1, "Ratón en modo juego / escritorio", "Mouse in game / desktop mode", None),
    ("next_monitor", 1, "Siguiente pantalla", "Next screen", None),
    ("stretch", 1, "Estirar la imagen (auto / sí / no)", "Stretch the picture (auto / yes / no)", None),
    ("virtual", 1, "Pantalla virtual sí/no", "Virtual display on/off", None),
    ("zoom", 1, "Zoom (×1,5 / ×2 / sin zoom)", "Zoom (×1.5 / ×2 / off)", None),
    ("fix_image", 1, "Arreglar la imagen (si se ve rota)", "Fix the picture (if it looks broken)", None),
    ("lower_quality", 2, "Bajar la calidad ya (si va a tirones)", "Lower the quality now (if it stutters)", None),
    ("quality_kind", 2, "Cambiar el perfil de calidad del juego", "Change the game's quality profile", None),
    ("battery", 2, "Ahorro con batería sí/no", "Battery saver on/off", None),
    ("mic", 3, "Micrófono sí/no", "Microphone on/off", None),
    ("volume_up", 3, "Subir el volumen del otro PC", "Turn up the other PC's volume", None),
    ("volume_down", 3, "Bajar el volumen del otro PC", "Turn down the other PC's volume", None),
    ("mute", 3, "Silenciar el otro PC sí/no", "Mute the other PC on/off", None),
    ("controls", 4, "Abrir mis controles del juego", "Open my game controls", None),
    ("close_game", 4, "Cerrar el juego (pulsar dos veces)", "Close the game (press twice)", None),
    ("back_to_puente", 4, "Volver a Bridge;Gate (minimiza el vídeo)", "Back to Bridge;Gate (minimizes the video)", None),
    ("input_pause", 4, "Pausa de entrada (el juego no recibe nada)", "Input pause (the game gets nothing)", None),
];

pub fn name(action: &str, en: bool) -> String {
    ACTIONS.iter().find(|a| a.0 == action).map(|a| if en { a.3 } else { a.2 }.to_string()).unwrap_or_else(|| action.into())
}

pub fn default_of(action: &str) -> Option<Combo> {
    ACTIONS.iter().find(|a| a.0 == action).and_then(|a| a.4)
}

/// Combinación de cada acción: la del usuario («» = sin tecla) o la de por defecto.
pub fn effective(user: &HashMap<String, String>) -> Vec<(&'static str, Option<Combo>)> {
    ACTIONS
        .iter()
        .map(|(k, _, _, _, d)| {
            let c = match user.get(*k) {
                Some(s) if s.is_empty() => None,
                Some(s) => Combo::decode(s).or(*d),
                None => *d,
            };
            (*k, c)
        })
        .collect()
}

/// Acción de una combinación pulsada.
pub fn action_for(map: &[(&'static str, Option<Combo>)], c: Combo) -> Option<&'static str> {
    map.iter().find(|(_, x)| *x == Some(c)).map(|(k, _)| *k)
}

/// Otra acción que ya usa esa combinación (para avisar del choque).
pub fn conflict(map: &[(&'static str, Option<Combo>)], action: &str, c: Combo) -> Option<&'static str> {
    map.iter().find(|(k, x)| *k != action && *x == Some(c)).map(|(k, _)| *k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atajos_configurables() {
        let mut user = HashMap::new();
        let m = effective(&user);
        let o = Combo { ctrl: true, alt: false, shift: true, sc: 0x18 };
        assert_eq!(action_for(&m, o), Some("overlay"));
        assert_eq!(m.iter().find(|x| x.0 == "mic").unwrap().1, None, "sin tecla por defecto");
        // el usuario asigna el micrófono a Ctrl+Mayús+N y quita el de capturas
        let n = Combo { ctrl: true, alt: false, shift: true, sc: 0x31 };
        user.insert("mic".to_string(), n.encode());
        user.insert("screenshot".to_string(), String::new());
        let m = effective(&user);
        assert_eq!(action_for(&m, n), Some("mic"));
        assert_eq!(m.iter().find(|x| x.0 == "screenshot").unwrap().1, None);
        assert_eq!(conflict(&m, "chat", o), Some("overlay"));
        assert_eq!(Combo::decode(&o.encode()), Some(o));
        assert_eq!(o.label(false), "Ctrl+Mayús+O");
        // botones del ratón (central, 4, 5, rueda) con modificadores
        let m4 = Combo { ctrl: true, alt: false, shift: false, sc: crate::controls::MOUSE + 3 };
        assert_eq!(Combo::decode(&m4.encode()), Some(m4));
        assert_eq!(m4.label(false), "Ctrl+Ratón 4");
        user.insert("mute".to_string(), m4.encode());
        assert_eq!(action_for(&effective(&user), m4), Some("mute"));
        assert_eq!(crate::controls::key_name(crate::controls::MOUSE + crate::controls::WHEEL_UP), "Rueda arriba");
    }
}
