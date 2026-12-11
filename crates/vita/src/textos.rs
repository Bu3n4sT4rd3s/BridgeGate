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

// --- Android: según lo último que se ha usado (spec-android §3) ---
// - teclado físico: los textos del PC tal cual (con sus letras);
// - mando: el símbolo del botón del mando (A B X Y, LB RB, SELECT/START);
// - táctil: sin letras de teclas (los atajos se tocan).
#[cfg(target_os = "android")]
pub static MODO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(MODO_TACTIL);
pub const MODO_TACTIL: u8 = 0;
pub const MODO_MANDO: u8 = 1;
pub const MODO_TECLADO: u8 = 2;

/// Lo que dice «Vita» en las pantallas de la Vita (compartidas): en Android, el móvil. En todos los
/// modos (también con teclado físico) y antes que las teclas. De lo más largo a lo más corto.
#[cfg(target_os = "android")]
const FRASES_DISPOSITIVO: &[(&str, &str)] = &[
    ("El Wi-Fi de la Vita es de 2,4 GHz: 8 es lo normal.", "Con Wi-Fi de 5 GHz, 10-15 va bien; con datos móviles, menos."),
    ("The Vita's Wi-Fi is 2.4 GHz: 8 is typical.", "On 5 GHz Wi-Fi, 10-15 works well; on mobile data, less."),
    ("De momento se instalan a mano (VPK nuevo con VitaShell).", "De momento se instalan a mano (APK nuevo)."),
    ("For now they're installed by hand (new VPK with VitaShell).", "For now they're installed by hand (new APK)."),
    ("Cualquiera con esta Vita podría usarla.", "Cualquiera con este móvil podría usarlo."),
    ("Anyone with this Vita could use it.", "Anyone with this phone could use it."),
    ("960×544 · H.264", "1280×720 · H.264 / HEVC"),
    ("en línea · PS Vita", "en línea · Android"),
    ("online · PS Vita", "online · Android"),
    ("PS VITA", "ESTE MÓVIL"),
    ("DE LA VITA", "DEL MÓVIL"),
    ("de la Vita", "del móvil"),
    ("EN LA VITA", "EN EL MÓVIL"),
    ("en la Vita", "en el móvil"),
    ("ESTA VITA", "ESTE MÓVIL"),
    ("esta Vita", "este móvil"),
    ("Esta Vita", "Este móvil"),
    ("LA VITA", "EL MÓVIL"),
    ("La Vita", "El móvil"),
    ("la Vita", "el móvil"),
    ("THE VITA'S", "THE PHONE'S"),
    ("THE VITA", "THE PHONE"),
    ("The Vita", "The phone"),
    ("the Vita", "the phone"),
    ("THIS VITA", "THIS PHONE"),
    ("This Vita", "This phone"),
    ("this Vita", "this phone"),
];

#[cfg(target_os = "android")]
const FRASES_MANDO: &[(&str, &str)] = &[
    ("JUEGAS CON LA VITA", "JUEGAS CON EL MÓVIL"),
    ("PLAYING ON THE VITA", "PLAYING ON THE PHONE"),
    ("LA VITA NO COMPARTE SU PANTALLA", "EL MÓVIL NO COMPARTE SU PANTALLA"),
    ("THE VITA DOESN'T SHARE ITS SCREEN", "THE PHONE DOESN'T SHARE ITS SCREEN"),
    ("ESTE PC QUEDARÁ A SU CARGO", "ESTE MÓVIL QUEDARÁ A SU CARGO"),
    ("THIS PC WILL BELONG TO IT", "THIS PHONE WILL BELONG TO IT"),
    ("CTRL + MAYÚS + O", "SELECT + START"),
    ("CTRL + SHIFT + O", "SELECT + START"),
    ("Ctrl+Mayús+O", "SELECT+START"),
    ("Ctrl+Shift+O", "SELECT+START"),
    ("ESTE PC AÚN NO TIENE CUENTA", "ESTE MÓVIL AÚN NO TIENE CUENTA"),
    ("THIS PC HAS NO ACCOUNT YET", "THIS PHONE HAS NO ACCOUNT YET"),
    ("Este PC aún no tiene cuenta", "Este móvil aún no tiene cuenta"),
    ("Pulsa N", "Pulsa SELECT"),
    ("pulsa N", "pulsa SELECT"),
    ("Press N", "Press SELECT"),
    ("press N", "press SELECT"),
    ("N ACTUALIZACIONES", "SELECT ACTUALIZACIONES"),
    ("N UPDATES", "SELECT UPDATES"),
    ("Q · E", "LB · RB"),
    ("Q E ", "LB RB "),
    ("CLIC EN UNA PERSONA", "TOCA UNA PERSONA"),
    ("CLICK A PERSON", "TAP A PERSON"),
    ("[V]", "[Y]"),
    ("[<]", "[B]"),
    ("[>]", "[A]"),
    ("[N]", "[SELECT]"),
    ("[ESC]", "[B]"),
    ("[ENTER]", "[A]"),
    ("[TAB]", "[X]"),
];
#[cfg(target_os = "android")]
const ENTEROS_MANDO: &[(&str, &str)] = &[("Q", "LB"), ("E", "RB"), ("[Q]", "[LB]"), ("[E]", "[RB]")];
#[cfg(target_os = "android")]
const PALABRAS_MANDO: &[(&str, &str)] = &[("ENTER", "A"), ("INTRO", "A"), ("Enter", "A"), ("Intro", "A"), ("ESC", "B"), ("Esc", "B"), ("TAB", "X"), ("Tab", "X")];
#[cfg(target_os = "android")]
const FRASES_TACTIL: &[(&str, &str)] = &[
    ("JUEGAS CON LA VITA", "JUEGAS CON EL MÓVIL"),
    ("PLAYING ON THE VITA", "PLAYING ON THE PHONE"),
    ("LA VITA NO COMPARTE SU PANTALLA", "EL MÓVIL NO COMPARTE SU PANTALLA"),
    ("THE VITA DOESN'T SHARE ITS SCREEN", "THE PHONE DOESN'T SHARE ITS SCREEN"),
    ("ESTE PC QUEDARÁ A SU CARGO", "ESTE MÓVIL QUEDARÁ A SU CARGO"),
    ("THIS PC WILL BELONG TO IT", "THIS PHONE WILL BELONG TO IT"),
    ("CTRL + MAYÚS + O", "SESIÓN"),
    ("CTRL + SHIFT + O", "SESSION"),
    ("Ctrl+Mayús+O", "SESIÓN"),
    ("Ctrl+Shift+O", "SESSION"),
    ("ESTE PC AÚN NO TIENE CUENTA", "ESTE MÓVIL AÚN NO TIENE CUENTA"),
    ("THIS PC HAS NO ACCOUNT YET", "THIS PHONE HAS NO ACCOUNT YET"),
    ("Este PC aún no tiene cuenta", "Este móvil aún no tiene cuenta"),
    ("CLIC EN UNA PERSONA", "TOCA UNA PERSONA"),
    ("CLICK A PERSON", "TAP A PERSON"),
];

/// Quita las etiquetas de teclas «[X]» (hasta 6 caracteres sin espacios) con el espacio de delante.
#[cfg(target_os = "android")]
fn sin_teclas(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        match rest[i..].find(']') {
            Some(j) if j <= 8 && !rest[i + 1..i + j].contains(' ') && j > 1 => {
                let antes = rest[..i].trim_end_matches(' ');
                out.push_str(antes);
                rest = &rest[i + j + 1..];
                if antes.is_empty() {
                    rest = rest.trim_start_matches(' ');
                }
            }
            _ => {
                out.push_str(&rest[..i + 1]);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

static CACHE: Mutex<Option<HashMap<String, Option<&'static str>>>> = Mutex::new(None);
#[cfg(target_os = "android")]
static CACHE_MODO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

pub fn adaptar(s: &str) -> Cow<'_, str> {
    if s.is_empty() || s.is_ascii() && !s.bytes().any(|b| b.is_ascii_uppercase()) {
        return Cow::Borrowed(s);
    }
    let mut g = CACHE.lock().unwrap();
    #[cfg(target_os = "android")]
    {
        use std::sync::atomic::Ordering::Relaxed;
        let modo = MODO.load(Relaxed);
        if CACHE_MODO.swap(modo, Relaxed) != modo {
            *g = None;
        }
    }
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
    #[cfg(target_os = "android")]
    {
        let modo = MODO.load(std::sync::atomic::Ordering::Relaxed);
        let tactil = modo == MODO_TACTIL;
        // (con teclado físico, las teclas del PC tal cual; solo cambia «la Vita» por el móvil)
        let (enteros, frases, palabras): (&[(&str, &str)], &[(&str, &str)], &[(&str, &str)]) = match modo {
            MODO_TACTIL => (&[], FRASES_TACTIL, &[]),
            MODO_MANDO => (ENTEROS_MANDO, FRASES_MANDO, PALABRAS_MANDO),
            _ => (&[], &[], &[]),
        };
        if let Some((_, b)) = enteros.iter().find(|(a, _)| *a == s) {
            return Some(b.to_string());
        }
        let mut t = s.to_string();
        for (a, b) in FRASES_DISPOSITIVO {
            if t.contains(a) {
                t = t.replace(a, b);
            }
        }
        for (a, b) in frases {
            if t.contains(a) {
                t = t.replace(a, b);
            }
        }
        for (a, b) in palabras {
            if t.contains(a) {
                t = palabra(&t, a, b);
            }
        }
        if tactil {
            t = sin_teclas(&t);
        }
        return (t != s).then_some(t);
    }
    #[allow(unreachable_code)]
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
