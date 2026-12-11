//! Textos de la interfaz P5 (compartida con el PC) adaptados a la Vita: teclas del PC → botones.
//!
//! Se aplica en `p5::galley` (por donde pasan `text`, `heavy` y `text_k`) solo al compilar para
//! la Vita. El resultado se guarda (los textos se repiten en cada fotograma).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

/// Frases enteras (primero) y luego palabras sueltas.
const FRASES: &[(&str, &str)] = &[
    ("CTRL + MAYÚS + O", "START + SELECT"),
    ("CTRL + SHIFT + O", "START + SELECT"),
    ("CMD + MAYÚS + O", "START + SELECT"),
    ("CMD + SHIFT + O", "START + SELECT"),
    ("Ctrl+Mayús+O", "START+SELECT"),
    ("Ctrl+Shift+O", "START+SELECT"),
    ("ESTE PC AÚN NO TIENE CUENTA", "ESTA VITA AÚN NO TIENE CUENTA"),
    ("THIS PC HAS NO ACCOUNT YET", "THIS VITA HAS NO ACCOUNT YET"),
    ("Este PC aún no tiene cuenta", "Esta Vita aún no tiene cuenta"),
    ("Pulsa N", "Pulsa SELECT"),
    ("pulsa N", "pulsa SELECT"),
    ("Press N", "Press SELECT"),
    ("press N", "press SELECT"),
    ("N ACTUALIZACIONES", "SELECT ACTUALIZACIONES"),
    ("N UPDATES", "SELECT UPDATES"),
    ("Q · E", "L · R"),
    ("Q E ", "L R "),
    ("CLIC EN UNA PERSONA", "TOCA UNA PERSONA"),
    ("CLICK A PERSON", "TAP A PERSON"),
    ("[V]", "[△]"),
    ("[<]", "[◯]"),
    ("[>]", "[✕]"),
    ("[N]", "[SELECT]"),
    ("[ESC]", "[◯]"),
    ("[ENTER]", "[✕]"),
    ("[TAB]", "[□]"),
];

/// Textos que son solo una tecla (las cajitas de las pestañas: Q · E).
const ENTEROS: &[(&str, &str)] = &[("Q", "L"), ("E", "R"), ("[Q]", "[L]"), ("[E]", "[R]")];

/// Palabras sueltas (solo si van separadas por espacios o signos).
const PALABRAS: &[(&str, &str)] = &[
    ("ENTER", "✕"),
    ("INTRO", "✕"),
    ("Enter", "✕"),
    ("Intro", "✕"),
    ("ESC", "◯"),
    ("Esc", "◯"),
    ("TAB", "□"),
    ("Tab", "□"),
];

static CACHE: Mutex<Option<HashMap<String, Option<&'static str>>>> = Mutex::new(None);

pub fn adaptar(s: &str) -> Cow<'_, str> {
    if s.is_empty() || s.is_ascii() && !s.bytes().any(|b| b.is_ascii_uppercase()) {
        return Cow::Borrowed(s);
    }
    let mut g = CACHE.lock().unwrap();
    let m = g.get_or_insert_with(HashMap::new);
    if let Some(r) = m.get(s) {
        return match r {
            Some(t) => Cow::Borrowed(*t),
            None => Cow::Borrowed(s),
        };
    }
    let r = cambiar(s);
    if m.len() < 4000 {
        // (unos pocos KB en total: los textos de la interfaz son finitos)
        let v: Option<&'static str> = r.as_ref().map(|t| &*Box::leak(t.clone().into_boxed_str()));
        m.insert(s.to_string(), v);
        if let Some(t) = v {
            return Cow::Borrowed(t);
        }
    }
    match r {
        Some(t) => Cow::Owned(t),
        None => Cow::Borrowed(s),
    }
}

fn cambiar(s: &str) -> Option<String> {
    if let Some((_, b)) = ENTEROS.iter().find(|(a, _)| *a == s) {
        return Some(b.to_string());
    }
    let mut t = s.to_string();
    for (a, b) in FRASES {
        if t.contains(a) {
            t = t.replace(a, b);
        }
    }
    for (a, b) in PALABRAS {
        if t.contains(a) {
            t = palabra(&t, a, b);
        }
    }
    (t != s).then_some(t)
}

/// Cambia `a` por `b` donde `a` es una palabra entera.
fn palabra(s: &str, a: &str, b: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find(a) {
        let antes = rest[..i].chars().next_back();
        let despues = rest[i + a.len()..].chars().next();
        let sep = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        out.push_str(&rest[..i]);
        out.push_str(if sep(antes) && sep(despues) { b } else { a });
        rest = &rest[i + a.len()..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::adaptar;

    #[test]
    fn teclas() {
        assert_eq!(adaptar("CTRL + MAYÚS + O · CERRAR"), "START + SELECT · CERRAR");
        assert_eq!(adaptar("↑↓ AVISO · ← → BOTÓN · ENTER · Q E FILTRO · N ACTUALIZACIONES · ESC CERRAR"), "↑↓ AVISO · ← → BOTÓN · ✕ · L R FILTRO · SELECT ACTUALIZACIONES · ◯ CERRAR");
        assert_eq!(adaptar("Aún no tienes amigos. Pulsa N para añadir uno."), "Aún no tienes amigos. Pulsa SELECT para añadir uno.");
        assert_eq!(adaptar("A BRIDGE;GATE · ESTE PC AÚN NO TIENE CUENTA"), "A BRIDGE;GATE · ESTA VITA AÚN NO TIENE CUENTA");
        assert_eq!(adaptar("TAB · CAMBIAR"), "□ · CAMBIAR");
        // sin tocar palabras que solo contienen las letras
        assert_eq!(adaptar("ESCRITORIO · TABLA · ENTERO"), "ESCRITORIO · TABLA · ENTERO");
        assert_eq!(adaptar("hola"), "hola");
        assert_eq!(adaptar("+ AÑADIR JUEGO [N]"), "+ AÑADIR JUEGO [SELECT]");
        assert_eq!(adaptar("Q"), "L");
        assert_eq!(adaptar("[<] VOLVER"), "[◯] VOLVER");
    }
}
