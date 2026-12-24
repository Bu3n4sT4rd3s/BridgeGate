//! Textos de la interfaz P5 (compartida con el PC) adaptados a la Vita: teclas del PC → botones.
//!
//! Se aplica en `p5::galley` (por donde pasan `text`, `heavy` y `text_k`) solo al compilar para
//! la Vita. El resultado se guarda (los textos se repiten en cada fotograma).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

/// Frases enteras (primero) y luego palabras sueltas.
const FRASES: &[(&str, &str)] = &[
    // (sin tecla R: en Android sale como botón)
    (" · R LO DEVUELVE", ""),
    (" · R RESTORES IT", ""),
    // (escribir en el chat de la sala: se toca el campo, no hay Ctrl+Mayús+T)
    ("CTRL + MAYÚS + T", ""),
    ("CTRL + SHIFT + T", ""),
    (" (T)", ""),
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
#[cfg(any(target_os = "android", target_os = "ios"))]
pub static MODO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(MODO_TACTIL);
pub const MODO_TACTIL: u8 = 0;
pub const MODO_MANDO: u8 = 1;
pub const MODO_TECLADO: u8 = 2;

/// Lo que dice «Vita» en las pantallas de la Vita (compartidas): en Android, el móvil. En todos los
/// modos (también con teclado físico) y antes que las teclas. De lo más largo a lo más corto.
#[cfg(any(target_os = "android", target_os = "ios"))]
const FRASES_DISPOSITIVO: &[(&str, &str)] = &[
    ("El Wi-Fi de la Vita es de 2,4 GHz: 8 es lo normal.", "Con Wi-Fi de 5 GHz, 10-15 va bien; con datos móviles, menos."),
    ("The Vita's Wi-Fi is 2.4 GHz: 8 is typical.", "On 5 GHz Wi-Fi, 10-15 works well; on mobile data, less."),
    ("De momento se instalan a mano (VPK nuevo con VitaShell).", if cfg!(target_os = "ios") { "De momento se instalan a mano." } else { "De momento se instalan a mano (APK nuevo)." }),
    ("For now they're installed by hand (new VPK with VitaShell).", if cfg!(target_os = "ios") { "For now they're installed by hand." } else { "For now they're installed by hand (new APK)." }),
    ("Cualquiera con esta Vita podría usarla.", "Cualquiera con este móvil podría usarlo."),
    ("Anyone with this Vita could use it.", "Anyone with this phone could use it."),
    ("960×544 · H.264", "1280×720 · H.264 / HEVC"),
    ("en línea · PS Vita", if cfg!(target_os = "ios") { "en línea · iOS" } else { "en línea · Android" }),
    ("online · PS Vita", if cfg!(target_os = "ios") { "online · iOS" } else { "online · Android" }),
    ("PS VITA", "ESTE MÓVIL"),
    ("DESDE LA VITA", "DESDE EL MÓVIL"),
    ("Desde la Vita", "Desde el móvil"),
    ("desde la Vita", "desde el móvil"),
    ("la vita no comparte", "el móvil no comparte"),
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

#[cfg(any(target_os = "android", target_os = "ios"))]
const FRASES_MANDO: &[(&str, &str)] = &[
    // (sin tecla R: en Android sale como botón)
    (" · R LO DEVUELVE", ""),
    (" · R RESTORES IT", ""),
    ("CTRL + MAYÚS + T", ""),
    ("CTRL + SHIFT + T", ""),
    (" (T)", ""),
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
#[cfg(any(target_os = "android", target_os = "ios"))]
const ENTEROS_MANDO: &[(&str, &str)] = &[("Q", "LB"), ("E", "RB"), ("[Q]", "[LB]"), ("[E]", "[RB]")];
#[cfg(any(target_os = "android", target_os = "ios"))]
const PALABRAS_MANDO: &[(&str, &str)] = &[("ENTER", "A"), ("INTRO", "A"), ("Enter", "A"), ("Intro", "A"), ("ESC", "B"), ("Esc", "B"), ("TAB", "X"), ("Tab", "X")];
/// En táctil, las cajitas que solo son una tecla de moverse (las pestañas se tocan) no dicen nada.
#[cfg(any(target_os = "android", target_os = "ios"))]
const ENTEROS_TACTIL: &[(&str, &str)] = &[("Q · E", ""), ("Q", ""), ("E", ""), ("[Q]", ""), ("[E]", "")];
#[cfg(any(target_os = "android", target_os = "ios"))]
const FRASES_TACTIL: &[(&str, &str)] = &[
    ("Pulsa N para añadir uno.", "Toca «+ AÑADIR AMIGO»."),
    ("Press N to add one.", "Tap «+ ADD FRIEND»."),
    ("Sin grupos. Pulsa N para crear uno.", "Sin grupos."),
    ("No groups. Press N to create one.", "No groups."),
    // (sin tecla R: en Android sale como botón)
    (" · R LO DEVUELVE", ""),
    (" · R RESTORES IT", ""),
    ("CTRL + MAYÚS + T", ""),
    ("CTRL + SHIFT + T", ""),
    (" (T)", ""),
    ("JUEGAS CON LA VITA", "JUEGAS CON EL MÓVIL"),
    ("PLAYING ON THE VITA", "PLAYING ON THE PHONE"),
    ("LA VITA NO COMPARTE SU PANTALLA", "EL MÓVIL NO COMPARTE SU PANTALLA"),
    ("THE VITA DOESN'T SHARE ITS SCREEN", "THE PHONE DOESN'T SHARE ITS SCREEN"),
    ("ESTE PC QUEDARÁ A SU CARGO", "ESTE MÓVIL QUEDARÁ A SU CARGO"),
    ("THIS PC WILL BELONG TO IT", "THIS PHONE WILL BELONG TO IT"),
    ("CTRL + MAYÚS + O", "SALA"),
    ("CTRL + SHIFT + O", "ROOM"),
    ("Ctrl+Mayús+O", "SALA"),
    ("Ctrl+Shift+O", "ROOM"),
    ("ESTE PC AÚN NO TIENE CUENTA", "ESTE MÓVIL AÚN NO TIENE CUENTA"),
    ("THIS PC HAS NO ACCOUNT YET", "THIS PHONE HAS NO ACCOUNT YET"),
    ("Este PC aún no tiene cuenta", "Este móvil aún no tiene cuenta"),
    ("CLIC EN UNA PERSONA", "TOCA UNA PERSONA"),
    ("CLICK A PERSON", "TAP A PERSON"),
];

/// Cómo se enseña una tecla del PC en este aparato (las cajitas sueltas: «ENTER FICHA», las pestañas
/// Q · E…): `Some(lo que va en la cajita)` o `None` = sin cajita (el elemento se toca).
/// - Vita: el botón (✕ ◯ □ △ SELECT L R) o nada si la tecla no tiene botón.
/// - Android: con teclado, la tecla; con mando, su botón (A B X Y SELECT LB RB) o nada; táctil, nada.
pub fn tecla_visible(k: &str) -> Option<String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        return match MODO.load(std::sync::atomic::Ordering::Relaxed) {
            MODO_TECLADO => Some(k.to_string()),
            MODO_MANDO => glifo(k, true).map(str::to_string),
            _ => None,
        };
    }
    #[allow(unreachable_code)]
    glifo(k, false).map(str::to_string)
}

/// El botón del mando que hace de la tecla `k` (mando de Android = `true`; Vita = `false`).
/// Las mismas que `entrada.rs` / `input.rs`: A/✕ = Intro, B/◯ = Esc, X/□ = Tab, Y/△ = V,
/// SELECT = N, LB/L = Q, RB/R = E.
pub fn glifo(k: &str, android: bool) -> Option<&'static str> {
    let i = match k {
        "ENTER" | "INTRO" | "Enter" | "Intro" | "⏎" => 0,
        "ESC" | "Esc" => 1,
        "TAB" | "Tab" => 2,
        "V" => 3,
        "N" => 4,
        "Q" => 5,
        "E" => 6,
        _ => return None,
    };
    Some(if android { ["A", "B", "X", "Y", "SELECT", "LB", "RB"][i] } else { ["✕", "◯", "□", "△", "SELECT", "L", "R"][i] })
}

/// Teclas de moverse por la interfaz con las que empiezan los trozos de una línea de ayuda.
const NAV: &[&str] = &["↑↓", "← →", "←→", "ENTER", "INTRO", "ESC", "TAB", "Q E"];

fn tecla_de(seg: &str) -> Option<(&str, &str)> {
    let seg = seg.trim();
    for n in NAV {
        if seg == *n {
            return Some((n, ""));
        }
        if let Some(r) = seg.strip_prefix(n).and_then(|r| r.strip_prefix(' ')) {
            return Some((n, r));
        }
    }
    None
}

/// ¿Es una línea de ayuda de teclas? («↑↓ AJUSTE · ← → CAMBIAR · ENTER · R POR DEFECTO»): trozos con
/// « · » y alguno empieza por una tecla de moverse. (Así «A BRIDGE;GATE · …» no es una tecla A.)
pub fn es_linea_ayuda(s: &str) -> bool {
    // (o un solo trozo que empieza por una tecla de moverse y un espacio: «ESC CERRAR»)
    (s.contains(" · ") && s.split(" · ").any(|seg| tecla_de(seg).is_some())) || tecla_de(s).is_some_and(|(_, r)| !r.is_empty() && !s.contains(" · "))
}

/// Los atajos de letra de una línea de ayuda: («R», «POR DEFECTO»).
pub fn atajos_de_linea(s: &str) -> Vec<(&str, &str)> {
    if !es_linea_ayuda(s) {
        return Vec::new();
    }
    s.split(" · ")
        .filter_map(|seg| {
            let seg = seg.trim();
            if tecla_de(seg).is_some() {
                return None;
            }
            let (k, r) = seg.split_once(' ')?;
            let una = k.len() == 1 && (k.as_bytes()[0].is_ascii_uppercase() || k == "/");
            (una && !r.trim().is_empty()).then_some((k, r.trim()))
        })
        .collect()
}

/// Una línea de ayuda sin teclado: en táctil se quitan los trozos de teclas (moverse no hace falta y
/// los atajos de letra salen como botones); con mando, las teclas de moverse pasan a sus botones y
/// los atajos de letra se quitan (salen como botones), salvo los que tienen botón (V → Y, N → SELECT).
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
fn linea_ayuda(s: &str, modo: u8) -> String {
    // «ENTER · SUS EXCEPCIONES»: la tecla sola y lo que hace; en táctil sobra entera
    let segs: Vec<&str> = s.split(" · ").collect();
    if modo != MODO_MANDO && segs.len() == 2 && tecla_de(segs[0]).is_some_and(|(_, r)| r.is_empty()) {
        return String::new();
    }
    let mut out: Vec<String> = Vec::new();
    for seg in s.split(" · ") {
        let t = seg.trim();
        if let Some((k, r)) = tecla_de(t) {
            if modo == MODO_MANDO {
                let g = match k {
                    "Q E" => Some("LB RB"),
                    "↑↓" | "← →" | "←→" => Some(k),
                    _ => glifo(k, true),
                };
                if let Some(g) = g {
                    out.push(if r.is_empty() { g.to_string() } else { format!("{g} {r}") });
                }
            }
            continue;
        }
        if let Some((k, r)) = t.split_once(' ').filter(|(k, _)| k.len() == 1 && (k.as_bytes()[0].is_ascii_uppercase() || *k == "/")) {
            if modo == MODO_MANDO {
                if let Some(g) = glifo(k, true) {
                    out.push(format!("{g} {r}"));
                }
            }
            continue;
        }
        out.push(t.to_string());
    }
    out.join(" · ")
}

/// Quita las etiquetas de teclas «[X]» (hasta 6 caracteres sin espacios) con el espacio de delante.
#[cfg(any(target_os = "android", target_os = "ios"))]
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

/// Quita las etiquetas «[X]» de una letra (o «/») que no tiene botón en el mando (V, N, Q, E sí).
#[cfg(any(target_os = "android", target_os = "ios"))]
fn sin_teclas_sin_boton(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('[') {
        let k = rest[i + 1..].split(']').next().unwrap_or("");
        let una = rest[i + 1..].contains(']') && k.len() == 1 && (k.as_bytes()[0].is_ascii_uppercase() || k == "/");
        if una && glifo(k, true).is_none() {
            out.push_str(rest[..i].trim_end_matches(' '));
            rest = &rest[i + 3..];
        } else {
            out.push_str(&rest[..i + 1]);
            rest = &rest[i + 1..];
        }
    }
    out.push_str(rest);
    out
}

static CACHE: Mutex<Option<HashMap<String, Option<&'static str>>>> = Mutex::new(None);
#[cfg(any(target_os = "android", target_os = "ios"))]
static CACHE_MODO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

pub fn adaptar(s: &str) -> Cow<'_, str> {
    if s.is_empty() || s.is_ascii() && !s.bytes().any(|b| b.is_ascii_uppercase()) {
        return Cow::Borrowed(s);
    }
    let mut g = CACHE.lock().unwrap();
    #[cfg(any(target_os = "android", target_os = "ios"))]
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
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let modo = MODO.load(std::sync::atomic::Ordering::Relaxed);
        let tactil = modo == MODO_TACTIL;
        // (con teclado físico, las teclas del PC tal cual; solo cambia «la Vita» por el móvil)
        let (enteros, frases, palabras): (&[(&str, &str)], &[(&str, &str)], &[(&str, &str)]) = match modo {
            MODO_TACTIL => (ENTEROS_TACTIL, FRASES_TACTIL, &[]),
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
        if modo == MODO_MANDO {
            // («[O]»: las letras sin botón en el mando no se enseñan; los atajos salen como botones)
            t = sin_teclas_sin_boton(&t);
        }
        for (a, b) in frases {
            if t.contains(a) {
                t = t.replace(a, b);
            }
        }
        if modo != MODO_TECLADO && es_linea_ayuda(&t) {
            t = linea_ayuda(&t, modo);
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
        assert_eq!(adaptar("ESCRIBE UN MENSAJE… (T)"), "ESCRIBE UN MENSAJE…");
    }

    #[test]
    fn lineas_de_ayuda() {
        use super::{atajos_de_linea, es_linea_ayuda, glifo, tecla_visible};
        assert!(es_linea_ayuda("↑↓ AJUSTE · ← → CAMBIAR · ENTER · R POR DEFECTO"));
        assert!(es_linea_ayuda("ESC CERRAR"));
        assert!(!es_linea_ayuda("A BRIDGE;GATE · ESTE PC AÚN NO TIENE CUENTA"));
        assert!(!es_linea_ayuda("ESCRITORIO · TABLA"));
        assert_eq!(atajos_de_linea("↑↓ AJUSTE · ← → CAMBIAR · ENTER · R POR DEFECTO"), vec![("R", "POR DEFECTO")]);
        assert_eq!(atajos_de_linea("↑↓ AVISO · ENTER · Q E FILTRO · N ACTUALIZACIONES · ESC CERRAR"), vec![("N", "ACTUALIZACIONES")]);
        assert!(atajos_de_linea("A BRIDGE;GATE · ESTE PC AÚN NO TIENE CUENTA").is_empty());
        assert_eq!(glifo("V", true), Some("Y"));
        assert_eq!(glifo("ENTER", false), Some("✕"));
        assert_eq!(glifo("D", true), None);
        // (Vita)
        assert_eq!(tecla_visible("ENTER").as_deref(), Some("✕"));
        assert_eq!(tecla_visible("D"), None);
    }

    #[test]
    fn lineas_android() {
        use super::{MODO_MANDO, MODO_TACTIL, linea_ayuda};
        let l = "↑↓ AVISO · ← → BOTÓN · ENTER · Q E FILTRO · N ACTUALIZACIONES · ESC CERRAR";
        assert_eq!(linea_ayuda(l, MODO_TACTIL), "");
        assert_eq!(linea_ayuda(l, MODO_MANDO), "↑↓ AVISO · ← → BOTÓN · A · LB RB FILTRO · SELECT ACTUALIZACIONES · B CERRAR");
        assert_eq!(linea_ayuda("↑↓ AJUSTE · ← → CAMBIAR · ENTER · R POR DEFECTO", MODO_MANDO), "↑↓ AJUSTE · ← → CAMBIAR · A");
        assert_eq!(linea_ayuda("ENTER · SUS EXCEPCIONES", MODO_TACTIL), "");
        assert_eq!(linea_ayuda("ENTER · SUS EXCEPCIONES", MODO_MANDO), "A · SUS EXCEPCIONES");
        assert_eq!(linea_ayuda("FORMA 1 · ← →", MODO_TACTIL), "FORMA 1");
        assert_eq!(linea_ayuda("ESC CERRAR", MODO_TACTIL), "");
    }
}
