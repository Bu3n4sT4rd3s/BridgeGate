//! Controles por juego: cómo se traducen el teclado, el ratón y el mando de un jugador.
//!
//! - `to_pad`: teclado y ratón → mando virtual propio (el J2, J3… que no tiene el teclado).
//! - `keys`: remapeo de teclas (quien tiene el teclado, o el dueño en su propia sesión).
//! - `pad`: remapeo de botones del mando.
//!
//! Cada jugador guarda sus controles en su PC, por juego («por defecto» o «personalizados»), y se
//! los manda al PC2 al jugar a ese juego. Sin dependencias de Windows (se prueba en Linux).

use crate::net::PadState;
use serde::{Deserialize, Serialize};

pub const A: u32 = 0x1000;
pub const B: u32 = 0x2000;
pub const X: u32 = 0x4000;
pub const Y: u32 = 0x8000;
pub const LB: u32 = 0x0100;
pub const RB: u32 = 0x0200;
pub const START: u32 = 0x0010;
pub const BACK: u32 = 0x0020;
pub const LS: u32 = 0x0040;
pub const RS: u32 = 0x0080;
pub const UP: u32 = 0x0001;
pub const DOWN: u32 = 0x0002;
pub const LEFT: u32 = 0x0004;
pub const RIGHT: u32 = 0x0008;
/// Gatillos como «botones» (para remapear el mando).
pub const LT: u32 = 1 << 16;
pub const RT: u32 = 1 << 17;

/// Botones del ratón como «teclas» de `to_pad`.
pub const MOUSE: u16 = 0xF000;
/// Rueda arriba / abajo como «botones» (solo para atajos): MOUSE + esto.
pub const WHEEL_UP: u16 = 5;
pub const WHEEL_DOWN: u16 = 6;

/// A qué va una tecla en el mando.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Out {
    /// Botón (bits de XInput) o gatillo (LT/RT).
    Button(u32),
    /// Eje: 0 = stick izq. X, 1 = stick izq. Y, 2 = stick der. X, 3 = stick der. Y; `true` = positivo
    /// (derecha / arriba).
    Axis(u8, bool),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Layout {
    #[serde(default)]
    pub to_pad: Vec<(u16, Out)>,
    /// El ratón mueve el stick derecho.
    #[serde(default = "yes")]
    pub look: bool,
    #[serde(default = "one")]
    pub sens: f32,
    /// (tu tecla, la tecla que recibe el juego)
    #[serde(default)]
    pub keys: Vec<(u16, u16)>,
    /// (botón de tu mando, botón que recibe el juego)
    #[serde(default)]
    pub pad: Vec<(u32, u32)>,
    /// Stick derecho con la Y invertida.
    #[serde(default)]
    pub invert_ry: bool,
    /// Los sticks cambiados (el izquierdo hace de derecho y al revés).
    #[serde(default)]
    pub swap_sticks: bool,
    /// Vibración: 0 = no, 1 = baja, 2 = media, 3 = alta (la de siempre).
    #[serde(default = "three")]
    pub vibra: u8,
}

fn three() -> u8 {
    3
}

fn yes() -> bool {
    true
}
fn one() -> f32 {
    1.0
}

impl Default for Layout {
    /// El mando del teclado de siempre: WASD o flechas = stick izquierdo · Espacio = A ·
    /// J/clic izq. = X · K/clic der. = B · L = Y · Q/E = LB/RB · Ctrl/Mayús = LT/RT ·
    /// Enter/Esc = Start · Tab = Back · 1-4 = cruceta · ratón = stick derecho.
    fn default() -> Self {
        let b = Out::Button;
        let to_pad = vec![
            (0x11, Out::Axis(1, true)),
            (0x148, Out::Axis(1, true)),
            (0x1F, Out::Axis(1, false)),
            (0x150, Out::Axis(1, false)),
            (0x1E, Out::Axis(0, false)),
            (0x14B, Out::Axis(0, false)),
            (0x20, Out::Axis(0, true)),
            (0x14D, Out::Axis(0, true)),
            (0x39, b(A)),
            (0x24, b(X)),
            (MOUSE, b(X)),
            (0x25, b(B)),
            (MOUSE + 1, b(B)),
            (0x26, b(Y)),
            (0x10, b(LB)),
            (0x12, b(RB)),
            (0x1D, b(LT)),
            (0x11D, b(LT)),
            (0x2A, b(RT)),
            (0x36, b(RT)),
            (0x1C, b(START)),
            (0x01, b(START)),
            (0x0F, b(BACK)),
            (0x02, b(UP)),
            (0x03, b(DOWN)),
            (0x04, b(LEFT)),
            (0x05, b(RIGHT)),
        ];
        Self { to_pad, look: true, sens: 1.0, keys: Vec::new(), pad: Vec::new(), invert_ry: false, swap_sticks: false, vibra: 3 }
    }
}

impl Layout {
    /// Estado del mando con estas teclas y botones del ratón pulsados (y el stick del ratón).
    pub fn pad_state(&self, slot: u8, held: impl Fn(u16) -> bool, look: (f32, f32)) -> PadState {
        let mut buttons = 0u32;
        let mut axes = [[false; 2]; 4];
        for (k, out) in &self.to_pad {
            if !held(*k) {
                continue;
            }
            match *out {
                Out::Button(bit) => buttons |= bit,
                Out::Axis(a, pos) if a < 4 => axes[a as usize][pos as usize] = true,
                Out::Axis(..) => {}
            }
        }
        let axis = |a: usize| -> i16 {
            match (axes[a][0], axes[a][1]) {
                (false, true) => i16::MAX,
                (true, false) => -i16::MAX,
                _ => 0,
            }
        };
        let mut rx = axis(2);
        let mut ry = axis(3);
        if self.look && rx == 0 && ry == 0 {
            rx = (look.0 * i16::MAX as f32) as i16;
            ry = (-look.1 * i16::MAX as f32) as i16;
        }
        PadState {
            slot,
            connected: true,
            buttons: (buttons & 0xFFFF) as u16,
            lt: if buttons & LT != 0 { 255 } else { 0 },
            rt: if buttons & RT != 0 { 255 } else { 0 },
            lx: axis(0),
            ly: axis(1),
            rx,
            ry,
        }
    }

    /// La tecla que recibe el juego.
    pub fn map_key(&self, sc: u16) -> u16 {
        self.keys.iter().find(|(from, _)| *from == sc).map(|(_, to)| *to).unwrap_or(sc)
    }

    /// El mando con los botones remapeados.
    pub fn map_pad(&self, st: &PadState) -> PadState {
        let mut st = *st;
        if self.swap_sticks {
            (st.lx, st.ly, st.rx, st.ry) = (st.rx, st.ry, st.lx, st.ly);
        }
        if self.invert_ry {
            st.ry = st.ry.saturating_neg().max(-32767);
        }
        let st = &st;
        if self.pad.is_empty() {
            return *st;
        }
        let src = st.buttons as u32 | if st.lt > 127 { LT } else { 0 } | if st.rt > 127 { RT } else { 0 };
        let mut dst = src;
        // (los remapeados dejan de dar su botón original y dan el nuevo)
        for (from, _) in &self.pad {
            dst &= !from;
        }
        for (from, to) in &self.pad {
            if src & from != 0 {
                dst |= to;
            }
        }
        let trig = |bit: u32, analog: u8, src_has: bool| -> u8 {
            if dst & bit == 0 {
                0
            } else if src_has && !self.pad.iter().any(|(f, _)| *f == bit) {
                analog
            } else {
                255
            }
        };
        PadState { buttons: (dst & 0xFFFF) as u16, lt: trig(LT, st.lt, src & LT != 0), rt: trig(RT, st.rt, src & RT != 0), ..*st }
    }

    /// Asigna una tecla a una salida del mando (la quita de cualquier otra: sin solapes).
    pub fn assign(&mut self, key: u16, out: Out) {
        self.to_pad.retain(|(k, o)| *k != key && *o != out);
        self.to_pad.push((key, out));
    }

    /// Teclas asignadas a una salida.
    pub fn keys_for(&self, out: Out) -> Vec<u16> {
        self.to_pad.iter().filter(|(_, o)| *o == out).map(|(k, _)| *k).collect()
    }

    /// Remapeo de teclas sin solapes: cada tecla tuya da una sola tecla del juego.
    pub fn set_key(&mut self, from: u16, to: u16) {
        self.keys.retain(|(f, _)| *f != from);
        if from != to {
            self.keys.push((from, to));
        }
    }

    pub fn set_pad(&mut self, from: u32, to: u32) {
        self.pad.retain(|(f, _)| *f != from);
        if from != to {
            self.pad.push((from, to));
        }
    }
}

/// Lo que ha elegido el jugador para un juego.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub custom: bool,
    #[serde(default)]
    pub layout: Layout,
}

/// Lo que va al PC2: el juego y los controles (None = por defecto).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Msg {
    pub game: String,
    pub layout: Option<Layout>,
}

impl Msg {
    /// Binario compacto (cabe en un datagrama: hasta 64 teclas al mando, 32 remapeos de cada).
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(600);
        let g: String = self.game.chars().take(60).collect();
        v.push(g.len() as u8);
        v.extend_from_slice(g.as_bytes());
        let Some(l) = &self.layout else {
            v.push(0);
            return v;
        };
        v.push(1);
        v.push(l.look as u8);
        v.push((l.sens.clamp(0.1, 5.0) * 20.0) as u8);
        let tp: Vec<_> = l.to_pad.iter().take(64).collect();
        v.push(tp.len() as u8);
        for (k, o) in tp {
            v.extend_from_slice(&k.to_le_bytes());
            match *o {
                Out::Button(b) => {
                    v.push(0);
                    v.extend_from_slice(&b.to_le_bytes());
                }
                Out::Axis(a, pos) => {
                    v.push(1);
                    v.extend_from_slice(&[a, pos as u8, 0, 0]);
                }
            }
        }
        let ks: Vec<_> = l.keys.iter().take(32).collect();
        v.push(ks.len() as u8);
        for (a, b) in ks {
            v.extend_from_slice(&a.to_le_bytes());
            v.extend_from_slice(&b.to_le_bytes());
        }
        let ps: Vec<_> = l.pad.iter().take(32).collect();
        v.push(ps.len() as u8);
        for (a, b) in ps {
            v.extend_from_slice(&a.to_le_bytes());
            v.extend_from_slice(&b.to_le_bytes());
        }
        // (añadido después: un PC2 antiguo no lo lee y uno nuevo, sin él, toma lo de siempre)
        v.push(l.invert_ry as u8 | (l.swap_sticks as u8) << 1 | (l.vibra.min(3)) << 2);
        v
    }

    pub fn decode(d: &[u8]) -> Option<Self> {
        let mut i = 0usize;
        let mut take = |n: usize| -> Option<&[u8]> {
            let r = d.get(i..i + n)?;
            i += n;
            Some(r)
        };
        let gl = take(1)?[0] as usize;
        let game = String::from_utf8_lossy(take(gl)?).into_owned();
        if take(1)?[0] == 0 {
            return Some(Self { game, layout: None });
        }
        let look = take(1)?[0] != 0;
        let sens = take(1)?[0] as f32 / 20.0;
        let u16_ = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
        let u32_ = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let n = take(1)?[0] as usize;
        let mut to_pad = Vec::with_capacity(n);
        for _ in 0..n {
            let e = take(7)?;
            let out = if e[2] == 0 { Out::Button(u32_(&e[3..7])) } else { Out::Axis(e[3].min(3), e[4] != 0) };
            to_pad.push((u16_(&e[0..2]), out));
        }
        let n = take(1)?[0] as usize;
        let mut keys = Vec::with_capacity(n);
        for _ in 0..n {
            let e = take(4)?;
            keys.push((u16_(&e[0..2]), u16_(&e[2..4])));
        }
        let n = take(1)?[0] as usize;
        let mut pad = Vec::with_capacity(n);
        for _ in 0..n {
            let e = take(8)?;
            pad.push((u32_(&e[0..4]), u32_(&e[4..8])));
        }
        let extra = take(1).map(|b| b[0]).unwrap_or(3 << 2);
        Some(Self { game, layout: Some(Layout { to_pad, look, sens, keys, pad, invert_ry: extra & 1 != 0, swap_sticks: extra & 2 != 0, vibra: (extra >> 2) & 3 }) })
    }
}

/// Lo que se sabe de los controles de un juego (catálogo del servidor).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct GameInfo {
    /// "completo", "parcial" o "no" (soporte de mando); vacío = no se sabe.
    #[serde(default)]
    pub mando: String,
    /// Botón del mando ("A", "LB", "LS↑"…) → qué hace en el juego.
    #[serde(default)]
    pub acciones: std::collections::BTreeMap<String, String>,
    /// Tecla del J1 ("W", "Espacio"…) → qué hace en el juego.
    #[serde(default)]
    pub teclado: std::collections::BTreeMap<String, String>,
    /// Tiene multijugador en el mismo PC (pantalla compartida / partida).
    #[serde(default)]
    pub local: bool,
    /// Nota (p. ej. «el J2 entra pulsando Start»).
    #[serde(default)]
    pub nota: String,
}

/// Las salidas del mando en el orden del editor: (salida, nombre, clave en `GameInfo::acciones`).
pub fn outputs() -> Vec<(Out, &'static str, &'static str)> {
    let b = Out::Button;
    vec![
        (b(A), "A", "A"),
        (b(B), "B", "B"),
        (b(X), "X", "X"),
        (b(Y), "Y", "Y"),
        (b(LB), "LB", "LB"),
        (b(RB), "RB", "RB"),
        (b(LT), "LT", "LT"),
        (b(RT), "RT", "RT"),
        (b(START), "Start", "Start"),
        (b(BACK), "Back", "Back"),
        (b(LS), "Pulsar stick izq.", "LS"),
        (b(RS), "Pulsar stick der.", "RS"),
        (Out::Axis(1, true), "Stick izq. ↑", "LS↑"),
        (Out::Axis(1, false), "Stick izq. ↓", "LS↓"),
        (Out::Axis(0, false), "Stick izq. ←", "LS←"),
        (Out::Axis(0, true), "Stick izq. →", "LS→"),
        (Out::Axis(3, true), "Stick der. ↑", "RS↑"),
        (Out::Axis(3, false), "Stick der. ↓", "RS↓"),
        (Out::Axis(2, false), "Stick der. ←", "RS←"),
        (Out::Axis(2, true), "Stick der. →", "RS→"),
        (b(UP), "Cruceta ↑", "D↑"),
        (b(DOWN), "Cruceta ↓", "D↓"),
        (b(LEFT), "Cruceta ←", "D←"),
        (b(RIGHT), "Cruceta →", "D→"),
    ]
}

/// Botones remapeables del mando: (bit, nombre).
pub fn pad_buttons() -> Vec<(u32, &'static str)> {
    vec![(A, "A"), (B, "B"), (X, "X"), (Y, "Y"), (LB, "LB"), (RB, "RB"), (LT, "LT"), (RT, "RT"), (START, "Start"), (BACK, "Back"), (LS, "LS"), (RS, "RS"), (UP, "↑"), (DOWN, "↓"), (LEFT, "←"), (RIGHT, "→")]
}

/// Nombre de una tecla (scancode del teclado español/estándar) o botón del ratón.
pub fn key_name(sc: u16) -> String {
    if sc >= MOUSE {
        return match sc - MOUSE {
            0 => "Clic izq.".into(),
            1 => "Clic der.".into(),
            2 => "Clic central".into(),
            WHEEL_UP => "Rueda arriba".into(),
            WHEEL_DOWN => "Rueda abajo".into(),
            n => format!("Ratón {}", n + 1),
        };
    }
    const ROW: [(u16, &str); 60] = [
        (0x01, "Esc"), (0x02, "1"), (0x03, "2"), (0x04, "3"), (0x05, "4"), (0x06, "5"), (0x07, "6"), (0x08, "7"), (0x09, "8"), (0x0A, "9"), (0x0B, "0"),
        (0x0E, "Retroceso"), (0x0F, "Tab"), (0x10, "Q"), (0x11, "W"), (0x12, "E"), (0x13, "R"), (0x14, "T"), (0x15, "Y"), (0x16, "U"), (0x17, "I"), (0x18, "O"), (0x19, "P"),
        (0x1C, "Enter"), (0x1D, "Ctrl"), (0x1E, "A"), (0x1F, "S"), (0x20, "D"), (0x21, "F"), (0x22, "G"), (0x23, "H"), (0x24, "J"), (0x25, "K"), (0x26, "L"), (0x27, "Ñ"),
        (0x2A, "Mayús"), (0x2C, "Z"), (0x2D, "X"), (0x2E, "C"), (0x2F, "V"), (0x30, "B"), (0x31, "N"), (0x32, "M"), (0x33, ","), (0x34, "."), (0x35, "-"), (0x36, "Mayús der."),
        (0x38, "Alt"), (0x39, "Espacio"), (0x3A, "Bloq Mayús"), (0x3B, "F1"), (0x3C, "F2"), (0x3D, "F3"), (0x3E, "F4"), (0x3F, "F5"), (0x40, "F6"), (0x41, "F7"), (0x42, "F8"), (0x43, "F9"), (0x44, "F10"),
    ];
    const EXT: [(u16, &str); 12] = [
        (0x148, "↑"), (0x150, "↓"), (0x14B, "←"), (0x14D, "→"), (0x11D, "Ctrl der."), (0x138, "Alt Gr"), (0x11C, "Enter num."), (0x147, "Inicio"), (0x14F, "Fin"), (0x149, "RePág"), (0x151, "AvPág"), (0x153, "Supr"),
    ];
    ROW.iter().chain(EXT.iter()).find(|(c, _)| *c == sc).map(|(_, n)| n.to_string()).unwrap_or_else(|| match sc {
        0x57 => "F11".into(),
        0x58 => "F12".into(),
        0x152 => "Insert".into(),
        0x47..=0x53 => format!("Num {sc:#x}"),
        _ => format!("Tecla {sc:#x}"),
    })
}

/// `key_name`, y los nombres de `outputs`, en el idioma de la ventana. (El nombre en español es además
/// la clave de `GameInfo::teclado`: por eso no se cambia allí.)
pub fn key_label(sc: u16, en: bool) -> String {
    label(&key_name(sc), en)
}

pub fn label(name: &str, en: bool) -> String {
    if !en {
        return name.to_string();
    }
    const T: [(&str, &str); 24] = [
        ("Clic izq.", "Left click"), ("Clic der.", "Right click"), ("Clic central", "Middle click"), ("Rueda arriba", "Wheel up"), ("Rueda abajo", "Wheel down"),
        ("Retroceso", "Backspace"), ("Mayús der.", "Right Shift"), ("Mayús", "Shift"), ("Espacio", "Space"), ("Bloq Mayús", "Caps Lock"), ("Ctrl der.", "Right Ctrl"), ("Enter num.", "Num Enter"),
        ("Inicio", "Home"), ("Fin", "End"), ("RePág", "Page Up"), ("AvPág", "Page Down"), ("Supr", "Del"), ("Pulsar stick izq.", "Press left stick"), ("Pulsar stick der.", "Press right stick"),
        ("Ratón ", "Mouse "), ("Tecla ", "Key "), ("Stick izq. ", "Left stick "), ("Stick der. ", "Right stick "), ("Cruceta ", "D-pad "),
    ];
    if let Some((_, e)) = T.iter().find(|(s, _)| *s == name) {
        return e.to_string();
    }
    T.iter().filter(|(s, _)| s.ends_with(' ')).find_map(|(s, e)| name.strip_prefix(s).map(|r| format!("{e}{r}"))).unwrap_or_else(|| name.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn nombres_en_ingles() {
        use super::{MOUSE, key_label, key_name, label, outputs};
        assert_eq!(key_label(0x39, false), "Espacio");
        assert_eq!([key_label(0x39, true), key_label(0x36, true), key_label(MOUSE + 3, true)], ["Space", "Right Shift", "Mouse 4"]);
        assert_eq!(label("Stick izq. ↑", true), "Left stick ↑");
        // ninguno se queda en español
        let es = ["izq", "der.", "Mayús", "Espacio", "Clic", "Rueda", "Ratón", "Tecla", "Cruceta", "Pulsar", "Supr", "Pág", "Inicio", "Retroceso"];
        let all = (0..0x160).chain(MOUSE..MOUSE + 40).map(key_name).chain(outputs().into_iter().map(|o| o.1.to_string()));
        for n in all {
            let t = label(&n, true);
            assert!(!es.iter().any(|e| t.contains(e)) && t != "Fin", "{n} → {t}");
        }
    }

    use super::*;

    #[test]
    fn controles_por_juego() {
        let l = Layout::default();
        // por defecto: D + espacio = derecha y A
        let st = l.pad_state(3, |k| k == 0x20 || k == 0x39, (0.0, 0.0));
        assert_eq!((st.lx, st.ly, st.buttons as u32 & A), (i16::MAX, 0, A));
        // personalizado: la F hace de A y deja de hacerlo el espacio (sin solapes)
        let mut c = l.clone();
        c.assign(0x21, Out::Button(A));
        assert_eq!(c.keys_for(Out::Button(A)), vec![0x21]);
        assert_eq!(c.pad_state(3, |k| k == 0x39, (0.0, 0.0)).buttons, 0);
        // asignar una tecla a otra salida la quita de la anterior
        c.assign(0x21, Out::Button(B));
        assert!(c.keys_for(Out::Button(A)).is_empty() && c.keys_for(Out::Button(B)) == vec![0x21]);
        // remapeo de teclas
        c.set_key(0x12, 0x10);
        assert_eq!((c.map_key(0x12), c.map_key(0x11)), (0x10, 0x11));
        // remapeo del mando: A ↔ B y LT → RB
        c.set_pad(A, B);
        c.set_pad(B, A);
        c.set_pad(LT, RB);
        let st = PadState { slot: 0, connected: true, buttons: A as u16, lt: 200, ..Default::default() };
        let m = c.map_pad(&st);
        assert_eq!((m.buttons as u32 & (A | B | RB), m.lt), (B | RB, 0));
        // y vuelta por JSON
        let j = serde_json::to_string(&Choice { custom: true, layout: c.clone() }).unwrap();
        assert_eq!(serde_json::from_str::<Choice>(&j).unwrap().layout, c);
        // y por la red (compacto: cabe en un datagrama)
        let m = Msg { game: "Brawlhalla".into(), layout: Some(c.clone()) };
        let e = m.encode();
        assert!(e.len() < 400, "{}", e.len());
        assert_eq!(Msg::decode(&e).unwrap(), m);
        let d = Msg { game: "FC 25".into(), layout: None };
        assert_eq!(Msg::decode(&d.encode()).unwrap(), d);
        assert!(Msg::decode(&e[..e.len() - 3]).is_none());
        assert_eq!(key_name(0x11), "W");
        assert_eq!(key_name(MOUSE), "Clic izq.");
    }
}
