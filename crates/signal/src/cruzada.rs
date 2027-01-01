//! Buzón temporal de la prueba cruzada por internet: los dos PCs de prueba se pasan por aquí sus
//! marcas y resultados (lo que en la red de casa va por TCP directo). Solo con la clave del
//! servidor (PUENTE_CRUZADA, la misma que el secreto CRUZADA_CLAVE de GitHub); todo en memoria,
//! con límites de tamaño, y cada buzón se borra solo a las 2 h.
//!
//!   POST /v1/cruzada   cabeceras x-cruzada-clave, x-cruzada-caja, x-cruzada-op (get|put|list),
//!                      x-cruzada-ruta; cuerpo = datos (put). Respuesta: datos (get), «ruta tamaño»
//!                      por línea (list) o vacío. 404 = no existe.

use axum::http::{HeaderMap, StatusCode};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_BOXES: usize = 2;
const MAX_FILE: usize = 6_000_000;
const MAX_BOX: usize = 24_000_000;
const LIFETIME: Duration = Duration::from_secs(2 * 3600);

struct Caja {
    at: Instant,
    files: HashMap<String, Vec<u8>>,
}

impl Caja {
    fn bytes(&self) -> usize {
        self.files.values().map(Vec::len).sum()
    }
}

static CAJAS: Mutex<Option<HashMap<String, Caja>>> = Mutex::new(None);

/// Igualdad sin cortar al primer byte distinto (no deja adivinar la clave por el tiempo).
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn valid_box(b: &str) -> bool {
    (8..=64).contains(&b.len()) && b.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Ruta relativa limpia: «sync/pc1-fin», «pc1a/resultado.json»… (sin «..», sin raíz).
pub fn valid_path(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 200
        && p.split('/').all(|c| !c.is_empty() && c != "." && c != ".." && c.chars().all(|ch| ch.is_alphanumeric() || "-_.".contains(ch)))
}

/// ¿Trae la clave? (se mira antes de leer el cuerpo)
pub fn check(secret: Option<&str>, headers: &HeaderMap) -> Result<(), StatusCode> {
    let secret = secret.filter(|s| s.len() >= 24).ok_or(StatusCode::NOT_FOUND)?;
    let got = headers.get("x-cruzada-clave").map(|v| v.as_bytes()).unwrap_or_default();
    if same(got, secret.as_bytes()) { Ok(()) } else { Err(StatusCode::UNAUTHORIZED) }
}

/// Suelta los buzones caducados (lo llama la limpieza del servidor: sin más peticiones, su memoria
/// se quedaba ocupada).
pub fn sweep() {
    if let Some(c) = CAJAS.lock().unwrap().as_mut() {
        c.retain(|_, c| c.at.elapsed() < LIFETIME);
    }
}

pub fn handle(secret: Option<&str>, headers: &HeaderMap, body: &[u8]) -> (StatusCode, Vec<u8>) {
    if let Err(code) = check(secret, headers) {
        return (code, vec![]);
    }
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("");
    let (caja, op, ruta) = (h("x-cruzada-caja"), h("x-cruzada-op"), h("x-cruzada-ruta"));
    if !valid_box(caja) {
        return (StatusCode::BAD_REQUEST, vec![]);
    }
    let mut g = CAJAS.lock().unwrap();
    let cajas = g.get_or_insert_with(HashMap::new);
    cajas.retain(|_, c| c.at.elapsed() < LIFETIME);
    match op {
        "get" => {
            if !valid_path(ruta) {
                return (StatusCode::BAD_REQUEST, vec![]);
            }
            match cajas.get(caja).and_then(|c| c.files.get(ruta)) {
                Some(d) => (StatusCode::OK, d.clone()),
                None => (StatusCode::NOT_FOUND, vec![]),
            }
        }
        "list" => {
            // (ruta vacía = todo; si no, lo que hay dentro de esa carpeta, solo el nombre)
            if !ruta.is_empty() && !valid_path(ruta) {
                return (StatusCode::BAD_REQUEST, vec![]);
            }
            let Some(c) = cajas.get(caja) else { return (StatusCode::OK, vec![]) };
            let pre = if ruta.is_empty() { String::new() } else { format!("{ruta}/") };
            let mut v: Vec<String> = c.files.iter().filter_map(|(k, d)| k.strip_prefix(&pre).map(|n| format!("{n} {}", d.len()))).collect();
            v.sort();
            (StatusCode::OK, v.join("\n").into_bytes())
        }
        "put" => {
            if !valid_path(ruta) || body.len() > MAX_FILE {
                return (StatusCode::BAD_REQUEST, vec![]);
            }
            // (lleno: la prueba nueva sustituye a la más vieja; si no, tras 2 pruebas seguidas
            // las siguientes no podían ni empezar hasta que caducaran, 2 h después)
            if !cajas.contains_key(caja) && cajas.len() >= MAX_BOXES {
                if let Some(old) = cajas.iter().min_by_key(|(_, c)| c.at).map(|(k, _)| k.clone()) {
                    cajas.remove(&old);
                }
            }
            let c = cajas.entry(caja.to_string()).or_insert_with(|| Caja { at: Instant::now(), files: HashMap::new() });
            let old = c.files.get(ruta).map_or(0, Vec::len);
            if c.bytes() - old + body.len() > MAX_BOX {
                return (StatusCode::PAYLOAD_TOO_LARGE, vec![]);
            }
            c.files.insert(ruta.to_string(), body.to_vec());
            (StatusCode::NO_CONTENT, vec![])
        }
        _ => (StatusCode::BAD_REQUEST, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.insert(*k, v.parse().unwrap());
        }
        h
    }

    #[test]
    fn buzon() {
        let s = Some("clave-de-prueba-bastante-larga");
        let base = [("x-cruzada-clave", "clave-de-prueba-bastante-larga"), ("x-cruzada-caja", "123456789-1")];
        let req = |op: &str, ruta: &str| {
            let mut v = base.to_vec();
            v.push(("x-cruzada-op", op));
            v.push(("x-cruzada-ruta", ruta));
            hm(&v)
        };
        assert_eq!(handle(None, &req("get", "a"), b"").0, StatusCode::NOT_FOUND);
        assert_eq!(handle(s, &hm(&[("x-cruzada-clave", "mala")]), b"").0, StatusCode::UNAUTHORIZED);
        assert_eq!(handle(s, &req("put", "../x"), b"1").0, StatusCode::BAD_REQUEST);
        assert_eq!(handle(s, &req("put", "sync/pc1-fin"), b"1").0, StatusCode::NO_CONTENT);
        assert_eq!(handle(s, &req("put", "id.txt"), b"abc").0, StatusCode::NO_CONTENT);
        assert_eq!(handle(s, &req("get", "id.txt"), b""), (StatusCode::OK, b"abc".to_vec()));
        assert_eq!(handle(s, &req("get", "nada"), b"").0, StatusCode::NOT_FOUND);
        assert_eq!(handle(s, &req("list", "sync"), b""), (StatusCode::OK, b"pc1-fin 1".to_vec()));
        assert_eq!(handle(s, &req("list", ""), b"").1, b"id.txt 3\nsync/pc1-fin 1".to_vec());
        assert_eq!(handle(s, &req("put", "grande"), &vec![0u8; MAX_FILE + 1]).0, StatusCode::BAD_REQUEST);
    }
}
