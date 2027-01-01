//! XP, niveles, medallas, tareas y ranking (diseno/spec-xp.md). La app envía *hechos* (una
//! partida, una captura, un rato de juego…) y el servidor decide la XP. Un archivo por cuenta en
//! PUENTE_DATA/xp/<usuario>.json. Sin topes salvo la primera vez de cada función y las tareas;
//! el tiempo de partida que se solapa con otra ya contada (p. ej. los dos PCs de la misma cuenta lo
//! informan) no se cuenta dos veces. Steam y RetroAchievements: `plataformas.rs`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

/// Lo que envía la app.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Event {
    /// Único por hecho: reenviarlo no suma dos veces.
    pub id: String,
    /// "jugar" (yo en otro PC) · "anfitrion" (otros en mi PC) · "funcion" (detail = qué) ·
    /// "local" (rato de juego fuera de Puente; pc = id del juego) · "biblioteca" (stores) ·
    /// "steam_link" (detail = respuesta de Steam) · "ra_link" (pc = usuario, detail = clave) ·
    /// "unlink" (detail = steam|ra) · "privacidad" (detail = rank|plataformas, full = ocultar).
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
    /// El PC donde se jugó (para «jugar») o el id del juego (para «local»).
    #[serde(default)]
    pub pc: String,
    /// La sala estaba llena / ocultar (privacidad).
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub detail: String,
    /// Tienda del juego (para «local»).
    #[serde(default)]
    pub source: String,
    /// Segundos con actividad desde que se abrió el juego (para «local»).
    #[serde(default)]
    pub run: u64,
    /// Juegos por tienda (para «biblioteca»).
    #[serde(default)]
    pub stores: BTreeMap<String, u64>,
    /// Juegos instalados (id, nombre) (para «biblioteca»: medallas de género y saga).
    #[serde(default)]
    pub games: Vec<(String, String)>,
    /// Minutos por juego de Steam según el PC (para «biblioteca»; valen con el perfil en privado).
    #[serde(default)]
    pub mins: BTreeMap<String, u64>,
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

/// Contadores de un día o una semana (para las tareas y el ranking semanal).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Period {
    pub key: u64,
    #[serde(default)]
    pub c: BTreeMap<String, u64>,
    #[serde(default)]
    pub games: BTreeSet<String>,
    #[serde(default)]
    pub done: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct GameStat {
    pub name: String,
    pub secs: u64,
    pub last: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct SteamGame {
    pub name: String,
    pub mins: u64,
    /// Logros conseguidos (apiname).
    #[serde(default)]
    pub ach: BTreeSet<String>,
    #[serde(default)]
    pub total: u64,
    /// Minutos que ya tenía al aparecer más tarde (horas del PC de un juego que antes no contaba,
    /// p. ej. al vincular otro PC que lo tiene instalado): ni dan XP ni cuentan como horas.
    #[serde(default)]
    pub base: u64,
}

impl SteamGame {
    /// Minutos que cuentan (sin los de antes de aparecer).
    pub fn counted(&self) -> u64 {
        self.mins.saturating_sub(self.base)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct EpicGame {
    pub name: String,
    pub mins: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Epic {
    /// Id de la cuenta de Epic (una cuenta de Epic = una cuenta de Puente).
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// appName → juego.
    #[serde(default)]
    pub games: BTreeMap<String, EpicGame>,
    #[serde(default)]
    pub last_sync: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Steam {
    pub id: String,
    /// Comprobada con el inicio de sesión de Steam (si no, la vio la app en el PC).
    #[serde(default)]
    pub verified: bool,
    /// Nombre en Steam (para enseñarlo).
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub last_sync: u64,
    /// "ok", "privado", "error: …", "sincronizando".
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub games: BTreeMap<String, SteamGame>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RaGame {
    pub name: String,
    #[serde(default)]
    pub ach: BTreeSet<String>,
    #[serde(default)]
    pub hard: BTreeSet<String>,
    #[serde(default)]
    pub total: u64,
    /// Lo que decía el resumen la última vez (para no pedir el detalle si no cambió).
    #[serde(default)]
    pub seen: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Ra {
    pub user: String,
    pub key: String,
    #[serde(default)]
    pub last_sync: u64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub games: BTreeMap<String, RaGame>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Prog {
    pub xp: u64,
    #[serde(default)]
    pub ledger: VecDeque<Entry>,
    /// XP que ha dado cada plataforma conectada ("steam", "ra").
    #[serde(default)]
    pub plat_xp: BTreeMap<String, u64>,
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
    /// Juegos jugados fuera de Puente (id → nombre, segundos, última vez).
    #[serde(default)]
    pub games: BTreeMap<String, GameStat>,
    /// Juegos por tienda (lo que dice el PC).
    #[serde(default)]
    pub lib: BTreeMap<String, u64>,
    /// Juegos instalados en los PCs de la cuenta (id → nombre).
    #[serde(default)]
    pub libgames: BTreeMap<String, String>,
    /// Minutos de Steam según el PC (appid → minutos): si Steam no los da (horas privadas).
    #[serde(default)]
    pub steam_local: BTreeMap<String, u64>,
    #[serde(default)]
    pub steam: Option<Steam>,
    #[serde(default)]
    pub ra: Option<Ra>,
    /// Cuenta de Epic conectada desde la app (la sesión se queda en el PC; aquí solo juegos y minutos).
    #[serde(default)]
    pub epic: Option<Epic>,
    #[serde(default)]
    pub hide_rank: bool,
    #[serde(default)]
    pub hide_platforms: bool,
    #[serde(default)]
    pub day: Period,
    #[serde(default)]
    pub week: Period,
    /// Días seguidos con alguna tarea hecha y el último de ellos.
    #[serde(default)]
    pub streak: u64,
    #[serde(default)]
    pub streak_day: u64,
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
const XP_HORA_LOCAL: u64 = 20;
pub const XP_HORA_HISTORIAL: u64 = 5;
const XP_PRIMERA: u64 = 50;
pub const XP_JUEGO_100: u64 = 200;
const XP_TAREA_DIA: u64 = 75;
const XP_TAREA_SEMANA: u64 = 400;

/// Tiendas que cuentan para «Multitienda».
const TIENDAS: &[&str] = &["Steam", "Epic", "GOG", "Ubisoft", "Xbox", "EA", "Battle.net"];

/// Un único cerrojo para leer-cambiar-guardar (la app y la sincronización de Steam a la vez).
static LOCK: Mutex<()> = Mutex::new(());

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Día (en hora de España, aprox. UTC+1) y semana (de lunes a domingo).
pub fn day_key(t: u64) -> u64 {
    (t + 3600) / 86400
}
pub fn week_key(t: u64) -> u64 {
    (day_key(t) + 3) / 7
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

/// Al borrar un usuario: su progreso se aparta (si alguien coge luego ese nombre, empieza de cero
/// y sin las cuentas de Steam/RetroAchievements del anterior).
pub fn forget(user: &str) {
    let p = path(user);
    if p.exists() {
        let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = std::fs::rename(&p, dir().join(format!("{user}.json.borrado-{ts}")));
    }
}

pub fn load(user: &str) -> Prog {
    let Ok(d) = std::fs::read(path(user)) else { return Prog::default() };
    serde_json::from_slice(&d).unwrap_or_else(|e| {
        // (dañado: se aparta en vez de escribir encima)
        tracing::error!("xp de «{user}» dañada: {e}");
        let _ = std::fs::rename(path(user), path(user).with_extension("danado"));
        Prog::default()
    })
}

fn save(user: &str, p: &Prog) {
    let _ = std::fs::create_dir_all(dir());
    let tmp = path(user).with_extension("tmp");
    let r = serde_json::to_vec(p).map_err(std::io::Error::other).and_then(|d| crate::accounts::write_sync(&tmp, &path(user), &d));
    if let Err(e) = r {
        tracing::error!("no se pudo guardar la xp de «{user}»: {e}");
    }
    RANK.lock().unwrap().take();
}

/// ¿Otra cuenta (no `me`) cumple esto? → (usuario, lo que devuelva `f`).
fn owner<T>(me: &str, f: impl Fn(&Prog) -> Option<T>) -> Option<(String, T)> {
    let rd = std::fs::read_dir(dir()).ok()?;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(u) = name.strip_suffix(".json") else { continue };
        if u == me {
            continue;
        }
        if let Some(t) = f(&load(u)) {
            return Some((u.to_string(), t));
        }
    }
    None
}

/// Lee, cambia y guarda con el cerrojo puesto.
pub fn update<T>(user: &str, f: impl FnOnce(&mut Prog) -> T) -> (Prog, T) {
    let _g = LOCK.lock().unwrap();
    let mut p = load(user);
    roll(&mut p);
    let r = f(&mut p);
    save(user, &p);
    (p, r)
}

/// XP por nivel²: hace falta 36·L² para llegar al nivel L (nivel 100 = 360 000 XP ≈ 2 años).
const K: u64 = 36;

/// Nivel para una XP (mínimo 1).
pub fn level(xp: u64) -> u32 {
    let mut l = ((xp as f64 / K as f64).sqrt().floor() as u32).max(1);
    // (por si el redondeo de la raíz se pasa o se queda corto)
    while l > 1 && xp_for(l) > xp {
        l -= 1;
    }
    while xp_for(l + 1) <= xp {
        l += 1;
    }
    l
}

pub fn xp_for(level: u32) -> u64 {
    if level <= 1 { 0 } else { K * (level as u64) * (level as u64) }
}

/// Rangos: (nivel desde el que se tiene, nombre elegido por el usuario el 2026-12-03).
/// Regla: cada salto se repite dos veces y luego crece 5 niveles (5, 5, 10, 10, 15, 15, 20, 20); el último (nivel 100, 360 000 XP) cuesta unos 2 años a ~500 XP/día.
pub const RANGOS: &[(u32, &str)] = &[
    (1, "Cojo"),
    (5, "Algo es algo"),
    (10, "Ni tan mal"),
    (20, "Le sabes"),
    (30, "Basado"),
    (45, "Gaymer"),
    (60, "Agarra la pala"),
    (80, "Madre el bicho"),
    (100, "Nada más que ver"),
];

/// Rango (1..=9) de un nivel.
pub fn rank(level: u32) -> usize {
    RANGOS.iter().filter(|(l, _)| level >= *l).count().max(1)
}

/// Cambio de día/semana: los contadores del periodo empiezan de cero.
fn roll(p: &mut Prog) {
    let t = now();
    if p.day.key != day_key(t) {
        p.day = Period { key: day_key(t), ..Default::default() };
    }
    if p.week.key != week_key(t) {
        p.week = Period { key: week_key(t), ..Default::default() };
    }
}

/// De qué plataforma viene una entrada del historial de XP.
fn plat_of(text: &str) -> Option<&'static str> {
    if text.starts_with("Steam:") {
        Some("steam")
    } else if text.starts_with("Epic:") {
        Some("epic")
    } else if text.starts_with("RetroAchievements:") {
        Some("ra")
    } else {
        None
    }
}

/// XP de una plataforma (si es de antes de llevar la cuenta, la del historial).
fn plat_xp(p: &Prog, k: &str) -> u64 {
    p.plat_xp.get(k).copied().unwrap_or_else(|| p.ledger.iter().filter(|e| plat_of(&e.text) == Some(k)).map(|e| e.xp).sum())
}

pub fn add(p: &mut Prog, xp: u64, text: String) {
    if xp == 0 {
        return;
    }
    p.xp += xp;
    *p.week.c.entry("xp".into()).or_default() += xp;
    if let Some(k) = plat_of(&text) {
        *p.plat_xp.entry(k.into()).or_default() += xp;
    }
    p.ledger.push_front(Entry { ts: now(), xp, text });
    p.ledger.truncate(300);
}

/// Suma a un contador (total, del día y de la semana).
pub fn bump(p: &mut Prog, key: &str, by: u64) {
    *p.counters.entry(key.to_string()).or_default() += by;
    *p.day.c.entry(key.to_string()).or_default() += by;
    *p.week.c.entry(key.to_string()).or_default() += by;
}

/// Solo el total (cosas del historial: no cuentan para las tareas de hoy).
pub fn bump_total(p: &mut Prog, key: &str, by: u64) {
    *p.counters.entry(key.to_string()).or_default() += by;
}

fn set_max(p: &mut Prog, key: &str, v: u64) {
    let e = p.counters.entry(key.to_string()).or_default();
    *e = (*e).max(v);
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

/// XP por logro según el % de jugadores que lo tienen.
pub fn xp_logro(pct: f64) -> u64 {
    match pct {
        p if p < 1.0 => 100,
        p if p < 5.0 => 50,
        p if p < 20.0 => 25,
        p if p < 50.0 => 10,
        _ => 5,
    }
}

/// Datos de la cuenta que hacen falta para las medallas.
pub struct AccData {
    pub created: u64,
    pub friends: u64,
}

/// Qué tiene que hacer `main` tras un hecho.
#[derive(Default)]
pub struct After {
    pub news: Vec<String>,
    /// Hay que sincronizar Steam/RetroAchievements ya.
    pub sync: bool,
    /// Para enseñar al usuario (p. ej. por qué no se pudo conectar Steam).
    pub msg: Option<(bool, String)>,
    /// Cambió la XP o algún ajuste: mandar la vista nueva.
    pub changed: bool,
}

/// Aplica un hecho. `account` resuelve «usuario» o «usuario-PC» al nombre de cuenta.
/// `steam_check` comprueba con Steam la respuesta de su inicio de sesión (→ SteamID).
pub fn apply(user: &str, ev: Event, acc: &AccData, account: &dyn Fn(&str) -> Option<String>, steam_check: &dyn Fn(&str) -> Result<String, String>) -> (Prog, After) {
    // (la comprobación con Steam va antes y sin el cerrojo: es una petición por internet)
    let steam_id = (ev.kind == "steam_link").then(|| steam_check(&ev.detail));
    let (p, after) = update(user, |p| {
        let mut out = After::default();
        if ev.id.is_empty() || ev.id.len() > 80 || p.seen.contains(&ev.id) {
            return out;
        }
        p.seen.push_back(ev.id.clone());
        while p.seen.len() > 1000 {
            p.seen.pop_front();
        }
        let lvl0 = level(p.xp);
        let xp0 = p.xp;
        apply_inner(p, user, &ev, account, steam_id, &mut out);
        check_tasks(p, user, &mut out);
        let mut news = badges(p, acc);
        let lvl1 = level(p.xp);
        if lvl1 > lvl0 {
            news.insert(0, format!("nivel:{lvl1}"));
            if rank(lvl1) > rank(lvl0) {
                news.insert(0, format!("rango:{}:{}", rank(lvl1), RANGOS[rank(lvl1) - 1].1));
            }
        }
        out.news.splice(0..0, news);
        out.changed = p.xp != xp0 || matches!(ev.kind.as_str(), "privacidad" | "unlink" | "ra_link" | "steam_link");
        out
    });
    (p, after)
}

fn apply_inner(p: &mut Prog, user: &str, ev: &Event, account: &dyn Fn(&str) -> Option<String>, steam_id: Option<Result<String, String>>, out: &mut After) {
    let t = now();
    match ev.kind.as_str() {
        "jugar" | "anfitrion" => {
            let secs = ev.secs.min(48 * 3600);
            let start = ev.start.min(t);
            let others: BTreeSet<String> = ev.others.iter().take(16).filter_map(|o| account(o)).filter(|o| o != user).collect();
            if (ev.kind == "anfitrion" && others.is_empty() && ev.others.is_empty()) || secs < 30 {
                return;
            }
            let new = uncovered(&p.ivs, start, start + secs);
            p.ivs.push((start, start + secs));
            p.ivs.retain(|(_, e)| *e + 60 * 86400 > t);
            // (60 días de sesiones: de sobra; lo que pase es de mala fe)
            let extra = p.ivs.len().saturating_sub(3000);
            p.ivs.drain(..extra);
            bump(p, "secs_sesion", new);
            bump(p, "secs_any", new);
            let place = if ev.kind == "jugar" { format!("en {}", ev.pc.chars().take(60).collect::<String>()) } else { "en este PC".into() };
            add(p, new * XP_HORA / 3600, format!("{} min de partida {place}", new / 60));
            if !others.is_empty() && p.firsts.insert("sala".into()) {
                bump(p, "sala", 1);
                add(p, XP_PRIMERA, "Primera vez: Jugar juntos en una sala".into());
            }
            if !others.is_empty() {
                bump(p, "secs_juntos", new);
                add(p, new * XP_HORA_JUNTOS / 3600, format!("jugando con {}", others.iter().cloned().collect::<Vec<_>>().join(", ")));
            }
            if ev.kind == "jugar" {
                bump(p, "jugar", 1);
                if account(&ev.pc).is_some_and(|o| o != user) {
                    bump(p, "invitado", 1);
                }
            } else if !others.is_empty() {
                bump(p, "anfitrion", 1);
            }
            if new > 0 && p.day.c.get("dia_sesion").copied().unwrap_or(0) == 0 {
                *p.day.c.entry("dia_sesion".into()).or_default() = 1;
                *p.week.c.entry("dias_sesion".into()).or_default() += 1;
            }
            if ev.full {
                bump(p, "sala_llena", 1);
            }
            match ev.hour {
                5..=7 => bump(p, "madrugador", 1),
                2..=4 => bump(p, "noctambulo", 1),
                _ => {}
            }
        }
        "funcion" => {
            let d = ev.detail.as_str();
            let known = FUNCIONES.iter().find(|(k, _)| *k == d).map(|(_, n)| *n);
            let extra = ["mac", "teclado", "encendido"].contains(&d);
            if known.is_some() || extra {
                bump(p, d, 1);
                if p.firsts.insert(d.to_string()) {
                    if let Some(n) = known {
                        add(p, XP_PRIMERA, format!("Primera vez: {n}"));
                    }
                }
            }
        }
        "local" => {
            let secs = ev.secs.min(24 * 3600);
            if secs < 60 || ev.pc.is_empty() || ev.pc.len() > 120 {
                return;
            }
            let g = p.games.entry(ev.pc.clone()).or_default();
            let back = g.last > 0 && t.saturating_sub(g.last) >= 7 * 86400;
            g.name = ev.detail.chars().take(80).collect();
            g.secs += secs;
            g.last = t;
            let game_secs = g.secs;
            if back {
                bump(p, "recuperado", 1);
            }
            set_max(p, "max_juego_secs", game_secs);
            bump(p, "secs_local", secs);
            bump(p, "secs_any", secs);
            if ev.pc.starts_with("emu:") {
                bump(p, "secs_retro", secs);
            }
            if ev.run >= 6 * 3600 {
                bump(p, "maraton", 1);
            }
            p.day.games.insert(ev.pc.clone());
            p.week.games.insert(ev.pc.clone());
            let n = p.week.games.len() as u64;
            set_max(p, "variado_max", n);
            // (si Steam está conectado, las horas de sus juegos salen de Steam)
            let from_steam = (ev.pc.starts_with("steam:") && p.steam.as_ref().is_some_and(|s| !s.id.is_empty())) || (ev.pc.starts_with("epic:") && p.epic.is_some());
            if !from_steam {
                add(p, secs * XP_HORA_LOCAL / 3600, format!("{} min jugando a {}", secs / 60, ev.detail.chars().take(60).collect::<String>()));
            }
        }
        "biblioteca" => {
            p.lib = ev.stores.iter().take(20).map(|(k, v)| (k.chars().take(30).collect(), (*v).min(100_000))).collect();
            // (se suman los de todos los PCs de la cuenta; hasta 5000)
            for (id, name) in ev.games.iter().take(3000) {
                if p.libgames.len() < 5000 || p.libgames.contains_key(id) {
                    p.libgames.insert(id.chars().take(120).collect(), name.chars().take(100).collect());
                }
            }
            // horas de Steam según el PC: se quedan las mayores; si cambian, se vuelve a sincronizar
            let mut changed = false;
            for (id, m) in ev.mins.iter().take(5000) {
                if !id.bytes().all(|b| b.is_ascii_digit()) || id.len() > 12 {
                    continue;
                }
                if p.steam_local.len() >= 20_000 && !p.steam_local.contains_key(id) {
                    continue;
                }
                let e = p.steam_local.entry(id.clone()).or_insert(0);
                if *m > *e {
                    *e = (*m).min(10_000_000);
                    changed = true;
                }
            }
            if changed && p.steam.is_some() {
                out.sync = true;
            }
        }
        "steam_link" | "steam_local" => {
            // steam_link: comprobada con Steam; steam_local: la cuenta con la que está el PC
            let (id, verified) = match (ev.kind.as_str(), steam_id) {
                ("steam_link", Some(Ok(id))) => (id, true),
                ("steam_link", Some(Err(e))) => {
                    out.msg = Some((true, format!("No se pudo conectar Steam: {e}")));
                    return;
                }
                ("steam_local", _) if ev.pc.len() == 17 && ev.pc.bytes().all(|b| b.is_ascii_digit()) => (ev.pc.clone(), false),
                _ => return,
            };
            if p.steam.as_ref().is_some_and(|s| s.id == id && (s.verified || !verified)) {
                return;
            }
            // una cuenta de Steam = una cuenta de Puente (la comprobada gana a la no comprobada)
            if let Some((other, other_verified)) = owner(user, |o| o.steam.as_ref().filter(|s| s.id == id).map(|s| s.verified)) {
                if other_verified || !verified {
                    out.msg = Some((true, format!("Esa cuenta de Steam ya está en otra cuenta de Bridge;Gate ({other})")));
                    return;
                }
                let mut o = load(&other);
                o.steam = None;
                save(&other, &o);
            }
            let name: String = ev.detail.chars().take(60).collect();
            let keep = p.steam.take().filter(|s| s.id == id);
            p.steam = Some(match keep {
                Some(mut s) => {
                    s.verified |= verified;
                    s
                }
                None => Steam { id, verified, name, status: "sincronizando".into(), ..Default::default() },
            });
            out.sync = true;
            out.msg = Some((false, "Steam conectado: leyendo tus juegos y logros…".into()));
        }
        "ra_link" => {
            let ra_user: String = ev.pc.trim().chars().take(40).collect();
            // (sin clave propia: la del servidor)
            let key: String = ev.detail.trim().chars().take(64).collect();
            if ra_user.is_empty() {
                return;
            }
            if key.is_empty() && std::env::var("RA_API_KEY").map(|k| k.is_empty()).unwrap_or(true) {
                out.msg = Some((true, "RetroAchievements aún no está disponible en el servidor".into()));
                return;
            }
            let low = ra_user.to_lowercase();
            if let Some((other, _)) = owner(user, |o| o.ra.as_ref().filter(|r| r.user.to_lowercase() == low).map(|_| true)) {
                out.msg = Some((true, format!("Esa cuenta de RetroAchievements ya está en otra cuenta de Bridge;Gate ({other})")));
                return;
            }
            p.ra = Some(Ra { user: ra_user, key, status: "sincronizando".into(), ..Default::default() });
            out.sync = true;
            out.msg = Some((false, "RetroAchievements conectado: leyendo tus logros…".into()));
        }
        // (lo ya ganado se queda: solo deja de sincronizar)
        // la biblioteca de Epic con sus horas (la app la pide con la sesión del usuario)
        "epic" => {
            let id: String = ev.pc.chars().take(64).collect();
            if !id.is_empty() {
                if let Some((other, _)) = owner(user, |o| o.epic.as_ref().filter(|e| e.id == id).map(|_| true)) {
                    out.msg = Some((true, format!("Esa cuenta de Epic ya está en otra cuenta de Bridge;Gate ({other})")));
                    return;
                }
            }
            let first = p.epic.is_none();
            let mut e = p.epic.take().filter(|e| e.id == id || e.id.is_empty()).unwrap_or_default();
            e.id = id;
            e.name = ev.detail.chars().take(60).collect();
            let mut new_mins = 0u64;
            for (id, name) in ev.games.iter().take(3000) {
                let id: String = id.chars().take(120).collect();
                let mins = ev.mins.get(&id).copied().unwrap_or(0).min(10_000_000);
                if e.games.len() >= 10_000 && !e.games.contains_key(&id) {
                    continue;
                }
                let g = e.games.entry(id.clone()).or_default();
                g.name = name.chars().take(100).collect();
                new_mins += mins.saturating_sub(g.mins);
                g.mins = g.mins.max(mins);
                // (para las medallas de género y saga)
                let key = format!("epic:{id}");
                if p.libgames.len() < 5000 || p.libgames.contains_key(&key) {
                    p.libgames.insert(key, g.name.clone());
                }
            }
            e.last_sync = now();
            p.epic = Some(e);
            add(p, new_mins * XP_HORA_HISTORIAL / 60, format!("Epic: {} h jugadas{}", new_mins / 60, if first { " (historial)" } else { "" }));
            out.msg = Some((false, "Epic conectado: biblioteca y horas al día".into()));
        }
        "unlink" => match ev.detail.as_str() {
            "steam" => p.steam = None,
            "ra" => p.ra = None,
            "epic" => p.epic = None,
            _ => {}
        },
        // «Sincronizar ahora» (como mucho una vez por minuto)
        "sincronizar" => {
            let last = p.steam.as_ref().map(|s| s.last_sync).into_iter().chain(p.ra.as_ref().map(|r| r.last_sync)).max().unwrap_or(0);
            if now().saturating_sub(last) >= 60 {
                out.sync = true;
            }
        }
        "privacidad" => match ev.detail.as_str() {
            "rank" => p.hide_rank = ev.full,
            "plataformas" => p.hide_platforms = ev.full,
            _ => {}
        },
        _ => {}
    }
}

// ------------------------------------------------------------------ tareas

/// Una tarea: id, texto, contador que mira (del día/semana) y objetivo.
pub struct Task {
    pub id: &'static str,
    pub text: &'static str,
    pub key: &'static str,
    pub target: u64,
}

pub const DIARIAS: &[Task] = &[
    Task { id: "jugar30", text: "Juega 30 min", key: "secs_any", target: 1800 },
    Task { id: "captura", text: "Haz una captura", key: "captura", target: 1 },
    Task { id: "sesion20", text: "Juega 20 min con Bridge;Gate en otro PC", key: "secs_sesion", target: 1200 },
    Task { id: "logro", text: "Consigue un logro", key: "logros", target: 1 },
    Task { id: "recuperar", text: "Juega a algo que no tocabas desde hace 7 días", key: "recuperado", target: 1 },
    Task { id: "juntos30", text: "Juega 30 min con otra cuenta", key: "secs_juntos", target: 1800 },
];

pub const SEMANALES: &[Task] = &[
    Task { id: "juntos3h", text: "Juega 3 h con otras cuentas", key: "secs_juntos", target: 3 * 3600 },
    Task { id: "variado5", text: "Juega a 5 juegos distintos", key: "#juegos", target: 5 },
    Task { id: "clip", text: "Guarda un clip", key: "clip", target: 1 },
    Task { id: "logros10", text: "Consigue 10 logros", key: "logros", target: 10 },
    Task { id: "dias3", text: "Juega con Bridge;Gate 3 días distintos", key: "dias_sesion", target: 3 },
    Task { id: "horas5", text: "Juega 5 h en total", key: "secs_any", target: 5 * 3600 },
];

fn hash(s: &str) -> u64 {
    // FNV-1a: estable entre versiones (la elección de tareas no cambia al reiniciar)
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

/// Las 3 tareas de este periodo para este usuario (siempre las mismas en el mismo periodo).
pub fn pick(pool: &'static [Task], user: &str, key: u64, salt: &str) -> Vec<&'static Task> {
    let mut v: Vec<&Task> = pool.iter().collect();
    v.sort_by_key(|t| hash(&format!("{user}|{key}|{salt}|{}", t.id)));
    v.truncate(3);
    v
}

fn progress(per: &Period, t: &Task) -> u64 {
    if t.key == "#juegos" { per.games.len() as u64 } else { per.c.get(t.key).copied().unwrap_or(0) }
}

fn check_tasks(p: &mut Prog, user: &str, out: &mut After) {
    let today = p.day.key;
    for t in pick(DIARIAS, user, p.day.key, "d") {
        if !p.day.done.contains(t.id) && progress(&p.day, t) >= t.target {
            p.day.done.insert(t.id.to_string());
            if p.streak_day != today {
                p.streak = if p.streak_day + 1 == today { p.streak + 1 } else { 1 };
                p.streak_day = today;
                let s = p.streak;
                set_max(p, "racha_max", s);
            }
            let bonus = 100 + 10 * (p.streak / 7);
            add(p, XP_TAREA_DIA * bonus / 100, format!("Tarea del día: {}", t.text));
            out.news.push(format!("tarea:{}", t.text));
        }
    }
    let bonus = 100 + 10 * (p.streak / 7);
    let week = pick(SEMANALES, user, p.week.key, "s");
    for t in &week {
        if !p.week.done.contains(t.id) && progress(&p.week, t) >= t.target {
            p.week.done.insert(t.id.to_string());
            add(p, XP_TAREA_SEMANA * bonus / 100, format!("Tarea de la semana: {}", t.text));
            out.news.push(format!("tarea:{}", t.text));
            if week.iter().all(|w| p.week.done.contains(w.id)) {
                bump_total(p, "semana_completa", 1);
            }
        }
    }
}

fn tasks_view(p: &Prog, user: &str) -> serde_json::Value {
    let one = |per: &Period, t: &Task, xp: u64| {
        let unit = if t.key.starts_with("secs") { 60 } else { 1 };
        serde_json::json!({ "id": t.id, "text": t.text, "progress": progress(per, t).min(t.target) / unit, "target": t.target / unit,
            "min": unit == 60, "done": per.done.contains(t.id), "xp": xp })
    };
    let bonus = 100 + 10 * (p.streak / 7);
    let streak = if p.streak_day + 1 >= p.day.key { p.streak } else { 0 };
    serde_json::json!({
        "daily": pick(DIARIAS, user, p.day.key, "d").into_iter().map(|t| one(&p.day, t, XP_TAREA_DIA * bonus / 100)).collect::<Vec<_>>(),
        "weekly": pick(SEMANALES, user, p.week.key, "s").into_iter().map(|t| one(&p.week, t, XP_TAREA_SEMANA * bonus / 100)).collect::<Vec<_>>(),
        "streak": streak, "bonus": bonus - 100,
    })
}

// ------------------------------------------------------------------ medallas

/// Una medalla: id, nombre, descripción, umbrales (1 = sin niveles) y qué mira.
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

/// Juegos por tienda (con los de Steam de su cuenta si está conectada: son más fiables).
pub fn stores(p: &Prog) -> BTreeMap<String, u64> {
    let mut m = p.lib.clone();
    if let Some(s) = p.steam.as_ref().filter(|s| !s.games.is_empty()) {
        let e = m.entry("Steam".into()).or_default();
        *e = (*e).max(s.games.len() as u64);
    }
    if let Some(ep) = p.epic.as_ref().filter(|e| !e.games.is_empty()) {
        let e = m.entry("Epic".into()).or_default();
        *e = (*e).max(ep.games.len() as u64);
    }
    m
}

#[cfg(test)]
pub fn steam_mins_pub(p: &Prog) -> u64 {
    steam_mins(p)
}

fn steam_mins(p: &Prog) -> u64 {
    p.steam.as_ref().map(|s| s.games.values().map(|g| g.counted()).sum()).unwrap_or(0)
}

/// Horas totales: Steam (si está) + lo jugado fuera de Steam + partidas de Puente.
fn epic_mins(p: &Prog) -> u64 {
    p.epic.as_ref().map(|e| e.games.values().map(|g| g.mins).sum()).unwrap_or(0)
}

/// Horas totales: Steam y Epic (si están) + lo jugado fuera de ellos + partidas de Puente.
fn total_hours(p: &Prog) -> u64 {
    let local_rest: u64 = p.games.iter().filter(|(id, _)| !(id.starts_with("steam:") && p.steam.is_some()) && !(id.starts_with("epic:") && p.epic.is_some())).map(|(_, g)| g.secs).sum();
    ((steam_mins(p) + epic_mins(p)) * 60 + local_rest + c(p, "secs_sesion")) / 3600
}

fn max_game_hours(p: &Prog) -> u64 {
    let steam = p.steam.as_ref().and_then(|s| s.games.values().map(|g| g.counted()).max()).unwrap_or(0) / 60;
    let epic = p.epic.as_ref().and_then(|e| e.games.values().map(|g| g.mins).max()).unwrap_or(0) / 60;
    steam.max(epic).max(c(p, "max_juego_secs") / 3600)
}

const DEFS: &[Def] = &[
    // Puente
    Def { id: "primer_puente", name: "Primer puente", desc: "Tu primera partida en otro PC", steps: &[1], metric: |p, _| c(p, "jugar") },
    Def { id: "kilometros", name: "Kilómetros", desc: "Horas de partida con Bridge;Gate", steps: &[10, 100, 500], metric: |p, _| c(p, "secs_sesion") / 3600 },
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
        desc: "Usar cada función de Bridge;Gate al menos una vez",
        steps: &[FUNCIONES.len() as u64],
        metric: |p, _| FUNCIONES.iter().filter(|(k, _)| p.firsts.contains(*k)).count() as u64,
    },
    // Social
    Def { id: "anfitrion", name: "Anfitrión", desc: "Veces que otra cuenta jugó en tu PC", steps: &[1, 10, 50], metric: |p, _| c(p, "anfitrion") },
    Def { id: "invitado", name: "Invitado", desc: "Jugar en el PC de otra cuenta", steps: &[1], metric: |p, _| c(p, "invitado") },
    Def { id: "cooperativo", name: "Cooperativo", desc: "Horas jugando con otras cuentas", steps: &[5, 50, 200], metric: |p, _| c(p, "secs_juntos") / 3600 },
    Def { id: "sala_llena", name: "Sala llena", desc: "Una partida con la sala completa", steps: &[1], metric: |p, _| c(p, "sala_llena") },
    Def { id: "embajador", name: "Embajador", desc: "Amigos añadidos", steps: &[1, 5, 15], metric: |_, a| a.friends },
    // Juego (cualquier plataforma)
    Def { id: "coleccionista", name: "Coleccionista", desc: "Juegos entre todas tus tiendas", steps: &[50, 200, 500], metric: |p, _| stores(p).iter().filter(|(k, _)| k.as_str() != "Emulador").map(|(_, v)| v).sum() },
    Def { id: "veterano", name: "Veterano", desc: "Horas jugadas en total", steps: &[100, 1000, 5000], metric: |p, _| total_hours(p) },
    Def { id: "monotematico", name: "Monotemático", desc: "500 h en un mismo juego", steps: &[500], metric: |p, _| max_game_hours(p) },
    Def { id: "variado", name: "Variado", desc: "10 juegos distintos en una semana", steps: &[10], metric: |p, _| c(p, "variado_max") },
    Def { id: "retro", name: "Retro", desc: "10 h en emuladores", steps: &[10], metric: |p, _| c(p, "secs_retro") / 3600 },
    Def { id: "maraton", name: "Maratón", desc: "6 h seguidas en un juego (con actividad)", steps: &[1], metric: |p, _| c(p, "maraton") },
    Def { id: "cazador", name: "Cazador de logros", desc: "Logros conseguidos (Steam y RetroAchievements)", steps: &[100, 1000, 5000], metric: |p, _| c(p, "logros") },
    Def { id: "rareza", name: "Rareza", desc: "Un logro que tiene menos del 1 % de jugadores", steps: &[1], metric: |p, _| c(p, "logros_raros") },
    Def { id: "perfeccionista", name: "Perfeccionista", desc: "Juegos con todos los logros", steps: &[1, 10, 50], metric: |p, _| c(p, "juegos_100") },
    Def { id: "hardcore", name: "Hardcore", desc: "Un logro en modo hardcore de RetroAchievements", steps: &[1], metric: |p, _| c(p, "logros_hardcore") },
    Def { id: "multitienda", name: "Multitienda", desc: "Juegos en 3 tiendas distintas", steps: &[3], metric: |p, _| stores(p).iter().filter(|(k, v)| **v > 0 && TIENDAS.contains(&k.as_str())).count() as u64 },
    // Constancia
    Def { id: "racha", name: "Racha", desc: "Días seguidos con alguna tarea hecha", steps: &[7, 30, 100], metric: |p, _| c(p, "racha_max") },
    Def { id: "semana_completa", name: "Semana completa", desc: "Todas las tareas de una semana", steps: &[1], metric: |p, _| c(p, "semana_completa") },
    Def { id: "aniversario", name: "Aniversario", desc: "Un año con cuenta en Bridge;Gate", steps: &[365], metric: |_, a| now().saturating_sub(a.created) / 86400 },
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
    let st = crate::categorias::stats(p);
    for c in crate::categorias::CATS {
        let (games, hours) = st.get(c.id).copied().unwrap_or((0, 0));
        let tier = crate::categorias::tier(c, games, hours);
        let old = p.badges.get(c.id).map(|b| b.tier).unwrap_or(0);
        if tier > old {
            p.badges.insert(c.id.to_string(), Badge { tier, ts: now() });
            news.push(format!("medalla:{}:{tier}", c.id));
        }
    }
    news
}

/// Lo que ve la app (la mía con historial, tareas y plataformas; la de otro sin ellos).
pub fn view(user: &str, p: &mut Prog, acc: &AccData, mine: bool) -> serde_json::Value {
    roll(p);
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
    let mut list = list;
    // medalla única de la cuenta del autor
    if user == "buen4st4rd3s" {
        list.push(serde_json::json!({
            "id": "dos_puntos_tres", "name": ":3", "desc": "Buen4sT4rd3s", "tier": 1, "tiers": 1,
            "ts": 1_796_688_000u64, "value": 1, "next": null,
        }));
    }
    let st = crate::categorias::stats(p);
    for c in crate::categorias::CATS {
        let (games, hours) = st.get(c.id).copied().unwrap_or((0, 0));
        let b = p.badges.get(c.id).cloned().unwrap_or_default();
        let (value, next, unit) = if c.saga {
            (games, crate::categorias::JUEGOS_SAGA.get(b.tier as usize).copied(), "juegos")
        } else {
            (hours, crate::categorias::HORAS_GENERO.get(b.tier as usize).copied(), "h")
        };
        let desc = if c.saga {
            format!("{} (3 / 5 / 8 juegos distintos) · tienes {games}", c.desc)
        } else {
            format!("{}: 50 / 250 / 1000 h o 3 / 6 / 10 juegos distintos · llevas {hours} h en {games} juegos", c.desc)
        };
        list.push(serde_json::json!({
            "id": c.id, "name": c.name, "desc": desc, "tier": b.tier, "tiers": 3, "ts": b.ts, "value": value, "next": next,
            "unit": unit, "group": if c.saga { "saga" } else { "genero" },
        }));
    }
    let mut out = serde_json::json!({
        "user": user, "xp": p.xp, "level": lvl, "from": xp_for(lvl), "to": xp_for(lvl + 1), "badges": list,
        "hours": total_hours(p), "week_xp": p.week.c.get("xp").copied().unwrap_or(0),
        "rank": rank(lvl), "rank_name": RANGOS[rank(lvl) - 1].1, "rank_from": RANGOS[rank(lvl) - 1].0,
        "rank_next": RANGOS.get(rank(lvl)).map(|r| r.0), "ranks": RANGOS.len(),
    });
    if mine || !p.hide_platforms {
        out["platforms"] = serde_json::json!({
            "steam": p.steam.as_ref().map(|s| serde_json::json!({ "status": s.status, "name": s.name, "verified": s.verified, "last_sync": s.last_sync, "games": s.games.len(), "xp": plat_xp(p, "steam"),
                "hours": steam_mins(p) / 60, "ach": s.games.values().map(|g| g.ach.len()).sum::<usize>() })),
            "ra": p.ra.as_ref().map(|r| serde_json::json!({ "user": r.user, "status": r.status, "last_sync": r.last_sync, "games": r.games.len(), "xp": plat_xp(p, "ra"),
                "ach": r.games.values().map(|g| g.ach.len()).sum::<usize>(), "hard": r.games.values().map(|g| g.hard.len()).sum::<usize>() })),
            "epic": p.epic.as_ref().map(|e| {
                let mut top: Vec<(&String, u64)> = e.games.values().map(|g| (&g.name, g.mins)).collect();
                top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
                serde_json::json!({ "name": e.name, "last_sync": e.last_sync, "games": e.games.len(), "hours": epic_mins(p) / 60, "xp": plat_xp(p, "epic"),
                    "top": top.iter().take(6).map(|(n, m)| serde_json::json!([n, m / 60])).collect::<Vec<_>>() })
            }),
            "stores": stores(p),
        });
    }
    if mine {
        out["ledger"] = serde_json::to_value(p.ledger.iter().take(40).collect::<Vec<_>>()).unwrap_or_default();
        out["tasks"] = tasks_view(p, user);
        out["hide_rank"] = p.hide_rank.into();
        out["hide_platforms"] = p.hide_platforms.into();
        // juegos de las cuentas conectadas (para enseñar en la biblioteca los no instalados)
        let mut owned: Vec<serde_json::Value> = Vec::new();
        if let Some(st) = &p.steam {
            owned.extend(st.games.iter().map(|(id, g)| serde_json::json!(["Steam", id, g.name, g.counted()])));
        }
        if let Some(e) = &p.epic {
            owned.extend(e.games.iter().map(|(id, g)| serde_json::json!(["Epic", id, g.name, g.mins])));
        }
        out["owned"] = owned.into();
    }
    out
}

// ------------------------------------------------------------------ ranking

/// (usuario, xp total, xp de la semana, nivel, ¿oculto?) de todos; se rehace al cambiar algo.
static RANK: Mutex<Option<Vec<(String, u64, u64, bool)>>> = Mutex::new(None);

fn all_users() -> Vec<(String, u64, u64, bool)> {
    if let Some(v) = RANK.lock().unwrap().clone() {
        return v;
    }
    let wk = week_key(now());
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(user) = name.strip_suffix(".json") else { continue };
            let p = load(user);
            let week = if p.week.key == wk { p.week.c.get("xp").copied().unwrap_or(0) } else { 0 };
            v.push((user.to_string(), p.xp, week, p.hide_rank));
        }
    }
    *RANK.lock().unwrap() = Some(v.clone());
    v
}

/// Ranking «global», «semanal» o «amigos» (los 100 primeros + mi puesto).
pub fn ranking(kind: &str, me: &str, friends: &BTreeSet<String>) -> serde_json::Value {
    // (las cuentas de las pruebas automáticas, «zzprueba-…», solo las ven otras cuentas de prueba)
    let test = me.starts_with("zzprueba");
    let mut v: Vec<(String, u64, u64, bool)> = all_users().into_iter().filter(|u| (!u.3 || u.0 == me) && (test || !u.0.starts_with("zzprueba"))).collect();
    if kind == "amigos" {
        v.retain(|u| u.0 == me || friends.contains(&u.0));
    }
    let weekly = kind == "semanal";
    v.sort_by(|a, b| (if weekly { b.2.cmp(&a.2) } else { b.1.cmp(&a.1) }).then_with(|| a.0.cmp(&b.0)));
    // (los 100 primeros, yo y quien tengo justo encima y debajo)
    let mine = v.iter().position(|u| u.0 == me);
    let rows: Vec<serde_json::Value> = v
        .iter()
        .enumerate()
        .filter(|(i, _)| *i < 100 || mine.is_some_and(|m| i.abs_diff(m) <= 1))
        .map(|(i, u)| serde_json::json!({ "pos": i + 1, "user": u.0, "xp": if weekly { u.2 } else { u.1 }, "level": level(u.1), "rank": rank(level(u.1)), "me": u.0 == me, "hidden": u.3 }))
        .collect();
    serde_json::json!({ "kind": kind, "rows": rows, "total": v.len() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn niveles() {
        assert_eq!(level(0), 1);
        assert_eq!(level(3600), 10);
        assert_eq!(level(3599), 9);
        assert_eq!(level(360_000), 100);
        assert_eq!(xp_for(10), 3600);
        assert_eq!(rank(1), 1);
        assert_eq!(rank(4), 1);
        assert_eq!(rank(5), 2);
        assert_eq!(rank(99), 8);
        assert_eq!(rank(100), 9);
        assert_eq!(rank(300), 9);
        assert_eq!(rank(45), 6);
        assert_eq!(rank(44), 5);
        // el último rango: unos 2 años a 500 XP/día
        let days = xp_for(100) / 500;
        assert!((700..=760).contains(&days), "{days}");
    }

    #[test]
    fn solapes() {
        assert_eq!(uncovered(&[], 0, 100), 100);
        assert_eq!(uncovered(&[(50, 150)], 0, 100), 50);
        assert_eq!(uncovered(&[(10, 20), (15, 30), (90, 200)], 0, 100), 70);
    }

    #[test]
    fn tareas_estables() {
        let a: Vec<&str> = pick(DIARIAS, "ana", 100, "d").iter().map(|t| t.id).collect();
        let b: Vec<&str> = pick(DIARIAS, "ana", 100, "d").iter().map(|t| t.id).collect();
        assert_eq!(a, b);
        assert_eq!(a.len(), 3);
    }

    #[test]
    fn partida_medallas_tareas_y_ranking() {
        let d = std::env::temp_dir().join(format!("xp-test-{}", std::process::id()));
        unsafe { std::env::set_var("PUENTE_XP_DIR", &d) };
        let acc = AccData { created: 1, friends: 0 };
        let account = |s: &str| -> Option<String> { Some(s.split('-').next().unwrap_or(s).to_string()) };
        let no_steam = |_: &str| -> Result<String, String> { Err("x".into()) };
        let ev = Event { id: "a".into(), kind: "jugar".into(), start: now() - 7200, secs: 7200, hour: 6, others: vec!["ana".into()], pc: "ana-PC".into(), ..Default::default() };
        let (p, out) = apply("yo", ev.clone(), &acc, &account, &no_steam);
        let base = 120 + 60 + 50; // 2 h + 2 h juntos + primera vez en sala
        assert!(p.xp >= base, "{}", p.xp);
        assert!(out.news.iter().any(|n| n == "medalla:primer_puente:1"));
        assert!(out.news.iter().any(|n| n == "medalla:invitado:1"));
        assert!(out.news.iter().any(|n| n == "medalla:madrugador:1"));
        // 2 h jugadas: las tareas de tiempo de hoy/semana que toquen ya están hechas
        let done = p.day.done.len() + p.week.done.len();
        let after_tasks = p.xp;
        // repetido: no suma
        let (p, _) = apply("yo", ev.clone(), &acc, &account, &no_steam);
        assert_eq!(p.xp, after_tasks);
        // el mismo rato desde el otro lado: no suma horas otra vez
        let ev2 = Event { id: "b".into(), kind: "anfitrion".into(), others: vec!["ana".into()], ..ev };
        let (p, _) = apply("yo", ev2, &acc, &account, &no_steam);
        assert_eq!(p.xp, after_tasks);
        assert_eq!(p.day.done.len() + p.week.done.len(), done);
        // rato de juego fuera de Puente: 20 XP/h
        let (p2, _) = apply("yo", Event { id: "c".into(), kind: "local".into(), pc: "epic:x".into(), detail: "X".into(), secs: 3600, run: 7 * 3600, ..Default::default() }, &acc, &account, &no_steam);
        assert!(p2.xp >= after_tasks + 20);
        assert_eq!(p2.counters["maraton"], 1);
        // ranking: ocultarse
        let (_, _) = apply("ana", Event { id: "z".into(), kind: "funcion".into(), detail: "captura".into(), ..Default::default() }, &acc, &account, &no_steam);
        let r = ranking("global", "ana", &BTreeSet::new());
        assert_eq!(r["rows"][0]["user"], "yo");
        let (_, _) = apply("yo", Event { id: "h".into(), kind: "privacidad".into(), detail: "rank".into(), full: true, ..Default::default() }, &acc, &account, &no_steam);
        let r = ranking("global", "ana", &BTreeSet::new());
        assert_eq!(r["rows"].as_array().unwrap().len(), 1);
        // Steam: una cuenta de Steam = una cuenta de Puente; la comprobada gana
        let sid = "76561197960287930";
        let local = |id: &str, u: &str| Event { id: id.into(), kind: "steam_local".into(), pc: sid.into(), detail: u.into(), ..Default::default() };
        let (p, _) = apply("yo", local("s1", "Yo"), &acc, &account, &no_steam);
        assert_eq!(p.steam.as_ref().unwrap().id, sid);
        let (p, out) = apply("ana", local("s2", "Ana"), &acc, &account, &no_steam);
        assert!(p.steam.is_none() && out.msg.as_ref().is_some_and(|m| m.0), "{:?}", out.msg);
        let ok = |_: &str| -> Result<String, String> { Ok("76561197960287930".into()) };
        let (p, _) = apply("ana", Event { id: "s3".into(), kind: "steam_link".into(), ..Default::default() }, &acc, &account, &ok);
        assert!(p.steam.as_ref().unwrap().verified);
        assert!(load("yo").steam.is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Un nombre de PC enorme no acaba en el historial, ni las sesiones crecen sin fin.
    #[test]
    fn topes_de_la_xp() {
        let mut p = Prog::default();
        let mut out = After::default();
        let t = now();
        for i in 0..3100u64 {
            let ev = Event { kind: "jugar".into(), start: t - 86_400 + i, secs: 60, pc: "x".repeat(5000), ..Default::default() };
            apply_inner(&mut p, "ana", &ev, &|_| None, None, &mut out);
        }
        assert!(p.ivs.len() <= 3000);
        assert!(p.ledger.iter().all(|e| e.text.chars().count() < 200));
    }
}
