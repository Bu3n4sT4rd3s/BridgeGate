//! XP, niveles y medallas (diseno/spec-xp.md). La app envía *hechos* (una partida, una captura…)
//! y el servidor decide la XP. Un archivo por cuenta en PUENTE_DATA/xp/<usuario>.json.
//! Sin topes salvo la primera vez de cada función; el tiempo de partida que se solapa con otra
//! partida ya contada (p. ej. los dos PCs de la misma cuenta lo informan) no se cuenta dos veces.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

/// Lo que envía la app.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Event {
    /// Único por hecho: reenviarlo no suma dos veces.
    pub id: String,
    /// "jugar" (yo en otro PC) · "anfitrion" (otros en mi PC) · "funcion" (detail = qué).
    pub kind: String,
    #[serde(default)]
    pub start: u64,
    #[serde(default)]
    pub secs: u64,
    /// Hora local de inicio (0-23; -1 = no se sabe).
    #[serde(default = "no_hour")]
    pub hour: i8,
    /// Los demás de la partida («usuario» o «usuario-PC»).
    #[serde(default)]
    pub others: Vec<String>,
    /// El PC donde se jugó (para «jugar»).
    #[serde(default)]
    pub pc: String,
    /// La sala estaba llena.
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub detail: String,
}

fn no_hour() -> i8 {
    -1
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Entry {
    pub ts: u64,
    pub xp: u64,
    pub text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Badge {
    pub tier: u8,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Prog {
    pub xp: u64,
    #[serde(default)]
    pub ledger: VecDeque<Entry>,
    #[serde(default)]
    pub counters: BTreeMap<String, u64>,
    #[serde(default)]
    pub firsts: BTreeSet<String>,
    #[serde(default)]
    pub badges: BTreeMap<String, Badge>,
    /// Partidas ya contadas (inicio, fin), últimos 60 días.
    #[serde(default)]
    pub ivs: Vec<(u64, u64)>,
    #[serde(default)]
    pub seen: VecDeque<String>,
}

/// Funciones de Puente que dan XP la primera vez (y cuentan para «Explorador»).
pub const FUNCIONES: &[(&str, &str)] = &[
    ("captura", "Hacer una captura"),
    ("clip", "Guardar un clip"),
    ("archivo", "Enviar un archivo"),
    ("voz", "Hablar por el chat de voz"),
    ("mando", "Jugar con mando"),
    ("overlay", "Abrir el menú en partida"),
    ("sala", "Jugar juntos en una sala"),
    ("portapapeles", "Copiar entre PCs"),
];

const XP_HORA: u64 = 60;
const XP_HORA_JUNTOS: u64 = 30;
const XP_PRIMERA: u64 = 50;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("PUENTE_XP_DIR") {
        return d.into();
    }
    std::env::var("PUENTE_DATA").map(PathBuf::from).unwrap_or_else(|_| ".".into()).join("xp")
}

fn path(user: &str) -> PathBuf {
    dir().join(format!("{user}.json"))
}

pub fn load(user: &str) -> Prog {
    std::fs::read(path(user)).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

fn save(user: &str, p: &Prog) {
    let _ = std::fs::create_dir_all(dir());
    let tmp = path(user).with_extension("tmp");
    if let Ok(d) = serde_json::to_vec(p) {
        if std::fs::write(&tmp, d).is_ok() {
            let _ = std::fs::rename(tmp, path(user));
        }
    }
}

/// Nivel para una XP: hace falta 50·L² para llegar al nivel L (mínimo 1).
pub fn level(xp: u64) -> u32 {
    (((xp as f64) / 50.0).sqrt().floor() as u32).max(1)
}

pub fn xp_for(level: u32) -> u64 {
    if level <= 1 { 0 } else { 50 * (level as u64) * (level as u64) }
}

fn add(p: &mut Prog, xp: u64, text: String) {
    if xp == 0 {
        return;
    }
    p.xp += xp;
    p.ledger.push_front(Entry { ts: now(), xp, text });
    p.ledger.truncate(300);
}

/// Segundos de [a,b) que no están ya en `ivs`.
fn uncovered(ivs: &[(u64, u64)], a: u64, b: u64) -> u64 {
    let mut cut: Vec<(u64, u64)> = ivs.iter().filter(|(s, e)| *e > a && *s < b).map(|(s, e)| ((*s).max(a), (*e).min(b))).collect();
    cut.sort();
    let (mut covered, mut end) = (0u64, a);
    for (s, e) in cut {
        let s = s.max(end);
        if e > s {
            covered += e - s;
            end = e;
        }
    }
    (b - a).saturating_sub(covered)
}

fn bump(p: &mut Prog, key: &str, by: u64) {
    *p.counters.entry(key.to_string()).or_default() += by;
}

/// Datos de la cuenta que hacen falta para las medallas.
pub struct AccData {
    pub created: u64,
    pub friends: u64,
}

/// Aplica un hecho. `account` resuelve «usuario» o «usuario-PC» al nombre de cuenta.
/// Devuelve las novedades (subida de nivel, medallas) para avisar.
pub fn apply(user: &str, ev: Event, acc: &AccData, account: &dyn Fn(&str) -> Option<String>) -> (Prog, Vec<String>) {
    let mut p = load(user);
    if ev.id.is_empty() || ev.id.len() > 80 || p.seen.contains(&ev.id) {
        return (p, vec![]);
    }
    p.seen.push_back(ev.id.clone());
    while p.seen.len() > 1000 {
        p.seen.pop_front();
    }
    let lvl0 = level(p.xp);
    let t = now();
    match ev.kind.as_str() {
        "jugar" | "anfitrion" => {
            let secs = ev.secs.min(48 * 3600);
            let start = ev.start.min(t);
            let others: BTreeSet<String> = ev.others.iter().take(16).filter_map(|o| account(o)).filter(|o| o != user).collect();
            if ev.kind == "anfitrion" && others.is_empty() && ev.others.is_empty() {
                // nadie más en mi PC: no es una partida de Puente
            } else if secs >= 30 {
                let new = uncovered(&p.ivs, start, start + secs);
                p.ivs.push((start, start + secs));
                p.ivs.retain(|(_, e)| *e + 60 * 86400 > t);
                bump(&mut p, "secs_sesion", new);
                let place = if ev.kind == "jugar" { format!("en {}", ev.pc) } else { "en este PC".into() };
                add(&mut p, new * XP_HORA / 3600, format!("{} min de partida {place}", new / 60));
                if !others.is_empty() && p.firsts.insert("sala".into()) {
                    bump(&mut p, "sala", 1);
                    add(&mut p, XP_PRIMERA, "Primera vez: Jugar juntos en una sala".into());
                }
                if !others.is_empty() {
                    bump(&mut p, "secs_juntos", new);
                    add(&mut p, new * XP_HORA_JUNTOS / 3600, format!("jugando con {}", others.iter().cloned().collect::<Vec<_>>().join(", ")));
                }
                if ev.kind == "jugar" {
                    bump(&mut p, "jugar", 1);
                    if account(&ev.pc).is_some_and(|o| o != user) {
                        bump(&mut p, "invitado", 1);
                    }
                } else if !others.is_empty() {
                    bump(&mut p, "anfitrion", 1);
                }
                if ev.full {
                    bump(&mut p, "sala_llena", 1);
                }
                match ev.hour {
                    5..=7 => bump(&mut p, "madrugador", 1),
                    2..=4 => bump(&mut p, "noctambulo", 1),
                    _ => {}
                }
            }
        }
        "funcion" => {
            let d = ev.detail.as_str();
            let known = FUNCIONES.iter().find(|(k, _)| *k == d).map(|(_, n)| *n);
            let extra = ["mac", "teclado", "encendido"].contains(&d);
            if known.is_some() || extra {
                bump(&mut p, d, 1);
                if p.firsts.insert(d.to_string()) {
                    if let Some(n) = known {
                        add(&mut p, XP_PRIMERA, format!("Primera vez: {n}"));
                    }
                }
            }
        }
        _ => {}
    }
    let mut news = badges(&mut p, acc);
    let lvl1 = level(p.xp);
    if lvl1 > lvl0 {
        news.insert(0, format!("nivel:{lvl1}"));
    }
    save(user, &p);
    (p, news)
}

/// Una medalla: id, nombre, descripción, umbrales (1 = sin niveles) y qué contador mira.
struct Def {
    id: &'static str,
    name: &'static str,
    desc: &'static str,
    steps: &'static [u64],
    metric: fn(&Prog, &AccData) -> u64,
}

fn c(p: &Prog, k: &str) -> u64 {
    p.counters.get(k).copied().unwrap_or(0)
}

/// Hasta cuándo se da «Fundador» (unix; PUENTE_FUNDADOR_HASTA para cambiarlo).
fn fundador_hasta() -> u64 {
    std::env::var("PUENTE_FUNDADOR_HASTA").ok().and_then(|v| v.parse().ok()).unwrap_or(1_798_761_600) // 2027-01-01
}

const DEFS: &[Def] = &[
    Def { id: "primer_puente", name: "Primer puente", desc: "Tu primera partida en otro PC", steps: &[1], metric: |p, _| c(p, "jugar") },
    Def { id: "kilometros", name: "Kilómetros", desc: "Horas de partida con Puente", steps: &[10, 100, 500], metric: |p, _| c(p, "secs_sesion") / 3600 },
    Def { id: "madrugador", name: "Madrugador", desc: "Una partida empezada entre las 5 y las 8", steps: &[1], metric: |p, _| c(p, "madrugador") },
    Def { id: "noctambulo", name: "Noctámbulo", desc: "Una partida empezada entre las 2 y las 5", steps: &[1], metric: |p, _| c(p, "noctambulo") },
    Def { id: "encendido", name: "Encendido a distancia", desc: "Encender un PC apagado desde fuera", steps: &[1], metric: |p, _| c(p, "encendido") },
    Def { id: "multiplataforma", name: "Multiplataforma", desc: "Jugar desde un Mac", steps: &[1], metric: |p, _| c(p, "mac") },
    Def { id: "teclado", name: "Políglota del teclado", desc: "Jugar con una distribución de teclado distinta a la del otro PC", steps: &[1], metric: |p, _| c(p, "teclado") },
    Def { id: "director", name: "Director", desc: "Clips guardados", steps: &[10, 50, 200], metric: |p, _| c(p, "clip") },
    Def { id: "fotografo", name: "Fotógrafo", desc: "Capturas hechas", steps: &[25, 100, 500], metric: |p, _| c(p, "captura") },
    Def { id: "mensajero", name: "Mensajero", desc: "Archivos enviados", steps: &[10], metric: |p, _| c(p, "archivo") },
    Def {
        id: "explorador",
        name: "Explorador",
        desc: "Usar cada función de Puente al menos una vez",
        steps: &[FUNCIONES.len() as u64],
        metric: |p, _| FUNCIONES.iter().filter(|(k, _)| p.firsts.contains(*k)).count() as u64,
    },
    Def { id: "anfitrion", name: "Anfitrión", desc: "Veces que otra cuenta jugó en tu PC", steps: &[1, 10, 50], metric: |p, _| c(p, "anfitrion") },
    Def { id: "invitado", name: "Invitado", desc: "Jugar en el PC de otra cuenta", steps: &[1], metric: |p, _| c(p, "invitado") },
    Def { id: "cooperativo", name: "Cooperativo", desc: "Horas jugando con otras cuentas", steps: &[5, 50, 200], metric: |p, _| c(p, "secs_juntos") / 3600 },
    Def { id: "sala_llena", name: "Sala llena", desc: "Una partida con la sala completa", steps: &[1], metric: |p, _| c(p, "sala_llena") },
    Def { id: "embajador", name: "Embajador", desc: "Amigos añadidos", steps: &[1, 5, 15], metric: |_, a| a.friends },
    Def { id: "aniversario", name: "Aniversario", desc: "Un año con cuenta en Puente", steps: &[365], metric: |_, a| now().saturating_sub(a.created) / 86400 },
    Def { id: "fundador", name: "Fundador", desc: "Cuenta creada antes de la versión pública", steps: &[1], metric: |_, a| (a.created > 0 && a.created < fundador_hasta()) as u64 },
    Def { id: "probador", name: "Probador", desc: "Un ticket de soporte que llevó a un arreglo", steps: &[1], metric: |p, _| c(p, "probador") },
];

/// Recalcula las medallas; devuelve las nuevas o mejoradas ("medalla:<id>:<nivel>").
pub fn badges(p: &mut Prog, acc: &AccData) -> Vec<String> {
    let mut news = vec![];
    for d in DEFS {
        let v = (d.metric)(p, acc);
        let tier = d.steps.iter().filter(|s| v >= **s).count() as u8;
        let old = p.badges.get(d.id).map(|b| b.tier).unwrap_or(0);
        if tier > old {
            p.badges.insert(d.id.to_string(), Badge { tier, ts: now() });
            news.push(format!("medalla:{}:{tier}", d.id));
        }
    }
    news
}

/// Lo que ve la app (la mía con historial; la de otro sin él).
pub fn view(user: &str, p: &mut Prog, acc: &AccData, with_ledger: bool) -> serde_json::Value {
    let _ = badges(p, acc);
    let lvl = level(p.xp);
    let list: Vec<serde_json::Value> = DEFS
        .iter()
        .map(|d| {
            let v = (d.metric)(p, acc);
            let b = p.badges.get(d.id).cloned().unwrap_or_default();
            let next = d.steps.get(b.tier as usize).copied();
            serde_json::json!({
                "id": d.id, "name": d.name, "desc": d.desc, "tier": b.tier, "tiers": d.steps.len(),
                "ts": b.ts, "value": v, "next": next,
            })
        })
        .collect();
    let mut out = serde_json::json!({
        "user": user, "xp": p.xp, "level": lvl, "from": xp_for(lvl), "to": xp_for(lvl + 1), "badges": list,
    });
    if with_ledger {
        out["ledger"] = serde_json::to_value(p.ledger.iter().take(40).collect::<Vec<_>>()).unwrap_or_default();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn niveles() {
        assert_eq!(level(0), 1);
        assert_eq!(level(5000), 10);
        assert_eq!(level(4999), 9);
        assert_eq!(level(125_000), 50);
        assert_eq!(xp_for(10), 5000);
    }

    #[test]
    fn solapes() {
        assert_eq!(uncovered(&[], 0, 100), 100);
        assert_eq!(uncovered(&[(50, 150)], 0, 100), 50);
        assert_eq!(uncovered(&[(10, 20), (15, 30), (90, 200)], 0, 100), 70);
    }

    #[test]
    fn partida_y_medallas() {
        let d = std::env::temp_dir().join(format!("xp-test-{}", std::process::id()));
        unsafe { std::env::set_var("PUENTE_XP_DIR", &d) };
        let acc = AccData { created: 1, friends: 0 };
        let account = |s: &str| -> Option<String> { Some(s.split('-').next().unwrap_or(s).to_string()) };
        let ev = Event { id: "a".into(), kind: "jugar".into(), start: now() - 7200, secs: 7200, hour: 6, others: vec!["ana".into()], pc: "ana-PC".into(), ..Default::default() };
        let (p, news) = apply("yo", ev.clone(), &acc, &account);
        assert_eq!(p.xp, 120 + 60 + 50); // + primera vez en sala
        assert!(news.iter().any(|n| n == "medalla:primer_puente:1"));
        assert!(news.iter().any(|n| n == "medalla:invitado:1"));
        assert!(news.iter().any(|n| n == "medalla:madrugador:1"));
        // repetido: no suma
        let (p, _) = apply("yo", ev.clone(), &acc, &account);
        assert_eq!(p.xp, 230);
        // el mismo rato desde el otro lado: no suma horas otra vez
        let ev2 = Event { id: "b".into(), kind: "anfitrion".into(), others: vec!["ana".into()], ..ev };
        let (p, _) = apply("yo", ev2, &acc, &account);
        assert_eq!(p.xp, 230);
        let (p, _) = apply("yo", Event { id: "c".into(), kind: "funcion".into(), detail: "captura".into(), ..Default::default() }, &acc, &account);
        assert_eq!(p.xp, 280);
        let (p, _) = apply("yo", Event { id: "d".into(), kind: "funcion".into(), detail: "captura".into(), ..Default::default() }, &acc, &account);
        assert_eq!(p.xp, 280);
        let _ = std::fs::remove_dir_all(d);
    }
}
