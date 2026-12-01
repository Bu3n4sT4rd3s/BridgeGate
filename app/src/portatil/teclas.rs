//! Teclas de egui (Mac/Linux) → códigos de escaneo de PC (conjunto 1, como los manda el cliente de
//! Windows). Se usa la tecla física (posición en un teclado US), así WASD funciona en cualquier
//! distribución. Los modificadores no llegan como teclas en egui: se sacan de los cambios de
//! `Modifiers` (Cmd del Mac hace de Ctrl, como espera quien viene de macOS: Cmd+C copia en el PC2).

use eframe::egui::{self, Key};

/// Bit de tecla extendida (prefijo E0).
const EXT: u16 = 0x100;

pub const SC_CTRL: u16 = 0x1D;
pub const SC_SHIFT: u16 = 0x2A;
pub const SC_ALT: u16 = 0x38;

pub fn scancode(k: Key) -> Option<u16> {
    use Key::*;
    Some(match k {
        Escape => 0x01,
        Num1 | Exclamationmark => 0x02,
        Num2 => 0x03,
        Num3 => 0x04,
        Num4 => 0x05,
        Num5 => 0x06,
        Num6 => 0x07,
        Num7 => 0x08,
        Num8 => 0x09,
        Num9 => 0x0A,
        Num0 => 0x0B,
        Minus => 0x0C,
        Equals | Plus => 0x0D,
        Backspace => 0x0E,
        Tab => 0x0F,
        Q => 0x10,
        W => 0x11,
        Key::E => 0x12,
        R => 0x13,
        T => 0x14,
        Y => 0x15,
        U => 0x16,
        I => 0x17,
        O => 0x18,
        P => 0x19,
        OpenBracket | OpenCurlyBracket => 0x1A,
        CloseBracket | CloseCurlyBracket => 0x1B,
        Enter => 0x1C,
        A => 0x1E,
        S => 0x1F,
        D => 0x20,
        F => 0x21,
        G => 0x22,
        H => 0x23,
        J => 0x24,
        K => 0x25,
        L => 0x26,
        Semicolon | Colon => 0x27,
        Quote => 0x28,
        Backtick => 0x29,
        Backslash | Pipe => 0x2B,
        Z => 0x2C,
        X => 0x2D,
        C => 0x2E,
        V => 0x2F,
        B => 0x30,
        N => 0x31,
        M => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash | Questionmark => 0x35,
        Space => 0x39,
        F1 => 0x3B,
        F2 => 0x3C,
        F3 => 0x3D,
        F4 => 0x3E,
        F5 => 0x3F,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        F11 => 0x57,
        F12 => 0x58,
        Home => EXT | 0x47,
        ArrowUp => EXT | 0x48,
        PageUp => EXT | 0x49,
        ArrowLeft => EXT | 0x4B,
        ArrowRight => EXT | 0x4D,
        End => EXT | 0x4F,
        ArrowDown => EXT | 0x50,
        PageDown => EXT | 0x51,
        Insert => EXT | 0x52,
        Delete => EXT | 0x53,
        _ => return None,
    })
}

/// Modificadores como teclas: (Ctrl, Mayús, Alt). Cmd del Mac cuenta como Ctrl.
pub fn mods(m: &egui::Modifiers) -> [(u16, bool); 3] {
    [(SC_CTRL, m.ctrl || m.mac_cmd), (SC_SHIFT, m.shift), (SC_ALT, m.alt)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn teclas_basicas() {
        assert_eq!(scancode(Key::W), Some(0x11));
        assert_eq!(scancode(Key::Space), Some(0x39));
        assert_eq!(scancode(Key::ArrowUp), Some(0x148));
        assert_eq!(scancode(Key::F12), Some(0x58));
        let m = egui::Modifiers { mac_cmd: true, ..Default::default() };
        assert_eq!(mods(&m)[0], (SC_CTRL, true));
    }
}
