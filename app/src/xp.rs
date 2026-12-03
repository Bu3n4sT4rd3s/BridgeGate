//! XP y medallas (diseno/spec-xp.md): la app solo envía hechos; el servidor decide la XP.
//! Las respuestas (nivel, medallas, novedades) llegan por `account::on_resp` → `on_xp`.

use puente_proto::AccReq;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static SENT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn send(ev: serde_json::Value) {
    if crate::account::my_name().is_none() {
        return;
    }
    crate::account::send(AccReq::Xp { json: ev.to_string() });
}

fn rid() -> String {
    format!("{:x}{:08x}", crate::store::now_secs(), rand::random::<u32>())
}

/// Se ha usado una función de Puente. Las que cuentan para medallas (captura, clip, archivo)
/// se envían siempre; las demás una vez por arranque (solo importa la primera vez).
pub fn funcion(name: &str) {
    let counted = matches!(name, "captura" | "clip" | "archivo");
    if !counted {
        let mut g = SENT.lock().unwrap();
        if !g.get_or_insert_with(HashSet::new).insert(name.to_string()) {
            return;
        }
    }
    send(serde_json::json!({ "id": format!("f-{name}-{}", rid()), "kind": "funcion", "detail": name }));
}

/// Segundos que hay que sumar a la hora UTC para tener la local.
fn utc_offset() -> i64 {
    let s = crate::clip::chrono_like(); // «AAAA-MM-DD hh.mm.ss»
    let hm = s.get(11..16).unwrap_or("");
    let (h, m) = (hm.get(0..2).and_then(|x| x.parse::<i64>().ok()), hm.get(3..5).and_then(|x| x.parse::<i64>().ok()));
    let (Some(h), Some(m)) = (h, m) else { return 0 };
    let utc = (crate::store::now_secs() % 86400) as i64;
    let mut off = h * 3600 + m * 60 - utc;
    if off > 14 * 3600 {
        off -= 86400;
    } else if off < -12 * 3600 {
        off += 86400;
    }
    (off + 450) / 900 * 900
}

/// Una partida terminada: «jugar» (yo en otro PC) o «anfitrion» (otros en mi PC).
pub fn partida(kind: &str, start: u64, end: u64, others: &[String], pc: &str, full: bool) {
    if end <= start {
        return;
    }
    let hour = ((start as i64 + utc_offset()).rem_euclid(86400) / 3600) as i8;
    send(serde_json::json!({
        "id": format!("p-{kind}-{start}-{}", rand::random::<u32>()),
        "kind": kind, "start": start, "secs": end - start, "hour": hour,
        "others": others, "pc": pc, "full": full,
    }));
    if cfg!(target_os = "macos") && kind == "jugar" {
        funcion("mac");
    }
}

// ------------------------------------------------------------------ respuestas

struct Cache {
    data: HashMap<String, (serde_json::Value, Instant)>,
    asked: HashMap<String, Instant>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static NEWS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn with<T>(f: impl FnOnce(&mut Cache) -> T) -> T {
    let mut g = CACHE.lock().unwrap();
    f(g.get_or_insert_with(|| Cache { data: HashMap::new(), asked: HashMap::new() }))
}

pub fn on_xp(user: String, json: String, news: Vec<String>) {
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    with(|c| c.data.insert(user.to_lowercase(), (v, Instant::now())));
    if !news.is_empty() {
        NEWS.lock().unwrap().extend(news);
    }
}

/// XP, nivel y medallas de un usuario («» = yo); la pide si no la hay o es vieja.
pub fn get(user: &str) -> Option<serde_json::Value> {
    let key = if user.is_empty() { crate::account::my_name()?.to_lowercase() } else { user.to_lowercase() };
    with(|c| {
        let cur = c.data.get(&key).cloned();
        let old = cur.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(60));
        if old && crate::account::online() && c.asked.get(&key).is_none_or(|t| t.elapsed() > Duration::from_secs(15)) {
            c.asked.insert(key.clone(), Instant::now());
            crate::account::send(AccReq::GetXp { user: if user.is_empty() { String::new() } else { key.clone() } });
        }
        cur.map(|c| c.0)
    })
}

/// Novedades por avisar (texto ya listo): subidas de nivel y medallas.
pub fn take_news() -> Vec<String> {
    let raw: Vec<String> = std::mem::take(&mut *NEWS.lock().unwrap());
    let me = get("");
    raw.into_iter()
        .filter_map(|n| {
            let mut it = n.split(':');
            match (it.next(), it.next(), it.next()) {
                (Some("nivel"), Some(l), _) => Some(format!("⭐ ¡Nivel {l}!")),
                (Some("medalla"), Some(id), Some(t)) => {
                    let b = me.as_ref().and_then(|m| m["badges"].as_array().and_then(|b| b.iter().find(|x| x["id"] == id).cloned()));
                    let name = b.as_ref().and_then(|x| x["name"].as_str().map(String::from)).unwrap_or_else(|| id.to_string());
                    let tiers = b.as_ref().and_then(|x| x["tiers"].as_u64()).unwrap_or(1) as u8;
                    Some(format!("🏅 Medalla: {name}{}", tier_name(t.parse().unwrap_or(1), tiers)))
                }
                _ => None,
            }
        })
        .collect()
}

/// « (bronce)», « (plata)», « (oro)» para medallas con niveles.
pub fn tier_name(tier: u8, tiers: u8) -> &'static str {
    if tiers <= 1 {
        return "";
    }
    match tier {
        1 => " (bronce)",
        2 => " (plata)",
        3 => " (oro)",
        _ => "",
    }
}
