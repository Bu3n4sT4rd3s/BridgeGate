//! Steam y RetroAchievements para la XP (diseno/spec-xp.md §4). Todo bloqueante (ureq): se llama
//! desde hilos aparte, nunca con el cerrojo de las cuentas puesto.
//! - Steam: el usuario inicia sesión en Steam (OpenID) y la app nos pasa la respuesta; aquí se
//!   comprueba con Steam (check_authentication) → SteamID verificado. Luego la Web API (clave en
//!   STEAM_API_KEY) da horas y logros; la rareza sale del % global de cada logro.
//! - RetroAchievements: usuario + su clave de la web; API pública.

use crate::xp::{self, AccData, Prog};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into()
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let mut r = agent().get(url).call().map_err(|e| e.to_string())?;
    let text = r.body_mut().with_config().limit(20 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

fn pause() {
    std::thread::sleep(Duration::from_millis(150));
}

/// Descodifica una query (`a=b&c=d`, con %xx y +).
pub fn parse_query(q: &str) -> BTreeMap<String, String> {
    fn dec(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            match b[i] {
                b'+' => out.push(b' '),
                b'%' if i + 2 < b.len() => {
                    match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                        Ok(v) => {
                            out.push(v);
                            i += 2;
                        }
                        Err(_) => out.push(b'%'),
                    }
                }
                c => out.push(c),
            }
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    q.trim_start_matches('?').split('&').filter(|kv| !kv.is_empty()).filter_map(|kv| kv.split_once('=').map(|(k, v)| (dec(k), dec(v)))).collect()
}

/// Comprueba con Steam la respuesta de su inicio de sesión → SteamID64.
pub fn steam_check(query: &str) -> Result<String, String> {
    let mut p = parse_query(query);
    if p.get("openid.mode").map(String::as_str) != Some("id_res") {
        return Err("Steam no confirmó el inicio de sesión".into());
    }
    if !p.get("openid.return_to").is_some_and(|r| r.starts_with("http://127.0.0.1:")) {
        return Err("respuesta de Steam no válida".into());
    }
    let id = p
        .get("openid.claimed_id")
        .and_then(|c| c.strip_prefix("https://steamcommunity.com/openid/id/"))
        .filter(|id| id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit()))
        .map(String::from)
        .ok_or("respuesta de Steam sin cuenta")?;
    p.insert("openid.mode".into(), "check_authentication".into());
    let form: Vec<(&str, &str)> = p.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut r = agent().post("https://steamcommunity.com/openid/login").send_form(form).map_err(|e| format!("no se pudo hablar con Steam: {e}"))?;
    let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if body.lines().any(|l| l.trim() == "is_valid:true") { Ok(id) } else { Err("Steam dice que el inicio de sesión no es válido".into()) }
}

// ------------------------------------------------------------------ Steam

/// % global de cada logro de un juego (guardado 7 días).
fn global_pct(appid: &str) -> BTreeMap<String, f64> {
    let cache = xp::dir().join("steam-global").join(format!("{appid}.json"));
    if let Ok(m) = std::fs::metadata(&cache) {
        if m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(7 * 86400)) {
            if let Some(v) = std::fs::read(&cache).ok().and_then(|d| serde_json::from_slice(&d).ok()) {
                return v;
            }
        }
    }
    pause();
    let url = format!("https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v2/?gameid={appid}");
    let mut out = BTreeMap::new();
    if let Ok(v) = get_json(&url) {
        for a in v["achievementpercentages"]["achievements"].as_array().into_iter().flatten() {
            let pct = a["percent"].as_f64().or_else(|| a["percent"].as_str().and_then(|s| s.parse().ok())).unwrap_or(100.0);
            if let Some(n) = a["name"].as_str() {
                out.insert(n.to_string(), pct);
            }
        }
    }
    let _ = std::fs::create_dir_all(cache.parent().unwrap());
    let _ = std::fs::write(&cache, serde_json::to_vec(&out).unwrap_or_default());
    out
}

struct SteamNew {
    appid: String,
    name: String,
    mins: u64,
    /// None = no se pidieron (no cambió nada); Some((conseguidos, total)).
    ach: Option<(BTreeSet<String>, u64)>,
    pct: BTreeMap<String, f64>,
}

fn steam_fetch(steam_id: &str, old: &Prog) -> Result<Vec<SteamNew>, String> {
    let key = std::env::var("STEAM_API_KEY").map_err(|_| "falta la clave de Steam en el servidor".to_string())?;
    let url = format!("https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/?key={key}&steamid={steam_id}&include_appinfo=1&include_played_free_games=1&format=json");
    let v = get_json(&url).map_err(|e| format!("Steam: {}", e.replace(&key, "***")))?;
    // (perfil con los juegos en privado: lo que dice el PC, si hay algo)
    let api: Vec<(String, u64, String)> = match v["response"]["games"].as_array() {
        Some(games) => games.iter().map(|g| (g["appid"].as_u64().unwrap_or(0).to_string(), g["playtime_forever"].as_u64().unwrap_or(0), g["name"].as_str().unwrap_or("").to_string())).collect(),
        None if old.steam_local.is_empty() => return Err("privado".into()),
        None => Vec::new(),
    };
    let mut list = api;
    // horas privadas (0 en todos) o juegos que no salen: se completan con las horas del PC, pero
    // solo de juegos de su cuenta o instalados (el PC guarda horas de cosas que no son suyas, como
    // la App 480 «Spacewar» que usan los juegos sin comprar)
    for (appid, m) in &old.steam_local {
        if appid == "480" {
            continue;
        }
        match list.iter_mut().find(|g| &g.0 == appid) {
            Some(g) => g.1 = g.1.max(*m),
            None => {
                if let Some(name) = old.libgames.get(&format!("steam:{appid}")) {
                    list.push((appid.clone(), *m, name.clone()));
                }
            }
        }
    }
    let prev = old.steam.as_ref().map(|s| s.games.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for (appid, mins, name) in list {
        let changed = prev.get(&appid).is_none_or(|p| p.mins != mins);
        let mut item = SteamNew { appid: appid.clone(), name, mins, ach: None, pct: BTreeMap::new() };
        if mins > 0 && changed {
            pause();
            let url = format!("https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/?key={key}&steamid={steam_id}&appid={appid}");
            if let Ok(a) = get_json(&url) {
                let list = a["playerstats"]["achievements"].as_array().cloned().unwrap_or_default();
                let got: BTreeSet<String> = list.iter().filter(|x| x["achieved"].as_u64() == Some(1)).filter_map(|x| x["apiname"].as_str().map(String::from)).collect();
                let had = prev.get(&appid).map(|p| p.ach.len()).unwrap_or(0);
                if got.len() > had {
                    item.pct = global_pct(&appid);
                }
                item.ach = Some((got, list.len() as u64));
            }
        }
        out.push(item);
    }
    Ok(out)
}

/// Más minutos que esto en un juego que aparece de repente = horas antiguas (ver `steam_commit`).
const NEW_GAME_MAX_MINS: u64 = 180;

fn steam_commit(p: &mut Prog, fetched: Vec<SteamNew>) {
    let first = p.steam.as_ref().is_none_or(|s| s.last_sync == 0);
    let Some(mut st) = p.steam.take() else { return };
    // (lo que ya no sale —ni en su cuenta ni instalado— se quita; la XP ya ganada se queda)
    let keep: BTreeSet<String> = fetched.iter().map(|f| f.appid.clone()).collect();
    if !keep.is_empty() {
        st.games.retain(|id, _| keep.contains(id));
    }
    let (mut new_mins, mut new_ach, mut ach_xp, mut perfect) = (0u64, 0u64, 0u64, 0u64);
    for f in fetched {
        let is_new = !st.games.contains_key(&f.appid);
        let g = st.games.entry(f.appid.clone()).or_default();
        g.name = f.name;
        // (un juego que aparece después de la primera vez con muchas horas ya hechas no es juego
        // nuevo: son horas antiguas del PC que antes no contaban —p. ej. al vincular otro PC que lo
        // tiene instalado—; esas no dan XP. Entre una sincronización y otra no da tiempo a jugar 3 h)
        if is_new && !first && f.mins > NEW_GAME_MAX_MINS {
            g.base = f.mins;
            g.mins = f.mins;
        }
        new_mins += f.mins.saturating_sub(g.mins);
        g.mins = f.mins;
        if let Some((got, total)) = f.ach {
            let was_perfect = g.total > 0 && g.ach.len() as u64 >= g.total;
            for a in got.difference(&g.ach) {
                let pct = f.pct.get(a).copied().unwrap_or(50.0);
                ach_xp += xp::xp_logro(pct);
                new_ach += 1;
                if pct < 1.0 {
                    xp::bump_total(p, "logros_raros", 1);
                }
            }
            g.ach = got;
            g.total = total;
            if !was_perfect && g.total > 0 && g.ach.len() as u64 >= g.total {
                perfect += 1;
            }
        }
    }
    if first { xp::bump_total(p, "logros", new_ach) } else { xp::bump(p, "logros", new_ach) }
    xp::bump_total(p, "juegos_100", perfect);
    xp::add(p, new_mins * xp::XP_HORA_HISTORIAL / 60, format!("Steam: {} h jugadas{}", new_mins / 60, if first { " (historial)" } else { "" }));
    xp::add(p, ach_xp, format!("Steam: {new_ach} logros"));
    xp::add(p, perfect * xp::XP_JUEGO_100, format!("Steam: {perfect} juegos al 100 %"));
    st.last_sync = xp::now();
    st.status = "ok".into();
    p.steam = Some(st);
}

// ------------------------------------------------------------------ RetroAchievements

struct RaNew {
    gid: String,
    name: String,
    seen: u64,
    total: u64,
    /// None = sin cambios; Some((logros, hardcore, % de cada logro)).
    detail: Option<(BTreeSet<String>, BTreeSet<String>, BTreeMap<String, f64>)>,
}

fn ra_fetch(ra: &xp::Ra) -> Result<Vec<RaNew>, String> {
    let key = if ra.key.is_empty() { std::env::var("RA_API_KEY").unwrap_or_default() } else { ra.key.clone() };
    if key.is_empty() {
        return Err("falta la clave de RetroAchievements en el servidor".into());
    }
    let (u, y) = (urlenc(&ra.user), urlenc(&key));
    let mut results = Vec::new();
    let mut offset = 0;
    loop {
        let url = format!("https://retroachievements.org/API/API_GetUserCompletionProgress.php?u={u}&y={y}&c=500&o={offset}");
        let v = get_json(&url).map_err(|e| format!("RetroAchievements: {}", e.replace(&key, "***")))?;
        let page = v["Results"].as_array().cloned().unwrap_or_default();
        let total = v["Total"].as_u64().unwrap_or(0);
        offset += page.len();
        results.extend(page);
        if offset as u64 >= total || offset == 0 || offset > 5000 {
            break;
        }
        pause();
    }
    let mut out = Vec::new();
    for r in results {
        let gid = r["GameID"].as_u64().map(|g| g.to_string()).unwrap_or_default();
        let seen = r["NumAwarded"].as_u64().unwrap_or(0) * 1000 + r["NumAwardedHardcore"].as_u64().unwrap_or(0);
        let mut item = RaNew { gid: gid.clone(), name: r["Title"].as_str().unwrap_or("").into(), seen, total: r["MaxPossible"].as_u64().unwrap_or(0), detail: None };
        if ra.games.get(&gid).is_none_or(|g| g.seen != seen) {
            pause();
            let url = format!("https://retroachievements.org/API/API_GetGameInfoAndUserProgress.php?g={gid}&u={u}&y={y}");
            if let Ok(d) = get_json(&url) {
                let players = d["NumDistinctPlayers"].as_f64().or_else(|| d["NumDistinctPlayers"].as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0).max(1.0);
                let (mut soft, mut hard, mut pct) = (BTreeSet::new(), BTreeSet::new(), BTreeMap::new());
                for (id, a) in d["Achievements"].as_object().into_iter().flatten() {
                    let num = a["NumAwarded"].as_f64().or_else(|| a["NumAwarded"].as_str().and_then(|s| s.parse().ok())).unwrap_or(players);
                    pct.insert(id.clone(), num / players * 100.0);
                    if a.get("DateEarned").is_some_and(|x| !x.is_null()) {
                        soft.insert(id.clone());
                    }
                    if a.get("DateEarnedHardcore").is_some_and(|x| !x.is_null()) {
                        hard.insert(id.clone());
                        soft.insert(id.clone());
                    }
                }
                item.detail = Some((soft, hard, pct));
            }
        }
        out.push(item);
    }
    Ok(out)
}

fn ra_commit(p: &mut Prog, fetched: Vec<RaNew>) {
    let first = p.ra.as_ref().is_none_or(|r| r.last_sync == 0);
    let Some(mut ra) = p.ra.take() else { return };
    let (mut new_ach, mut ach_xp, mut new_hard, mut perfect) = (0u64, 0u64, 0u64, 0u64);
    for f in fetched {
        let g = ra.games.entry(f.gid).or_default();
        g.name = f.name;
        g.total = f.total;
        let Some((soft, hard, pct)) = f.detail else { continue };
        g.seen = f.seen;
        let was_perfect = g.total > 0 && g.ach.len() as u64 >= g.total;
        for a in soft.difference(&g.ach) {
            let pc = pct.get(a).copied().unwrap_or(50.0);
            ach_xp += xp::xp_logro(pc);
            new_ach += 1;
            if pc < 1.0 {
                xp::bump_total(p, "logros_raros", 1);
            }
        }
        new_hard += hard.difference(&g.hard).count() as u64;
        g.ach = soft;
        g.hard = hard;
        if !was_perfect && g.total > 0 && g.ach.len() as u64 >= g.total {
            perfect += 1;
        }
    }
    if first { xp::bump_total(p, "logros", new_ach) } else { xp::bump(p, "logros", new_ach) }
    xp::bump_total(p, "logros_hardcore", new_hard);
    xp::bump_total(p, "juegos_100", perfect);
    xp::add(p, ach_xp, format!("RetroAchievements: {new_ach} logros"));
    xp::add(p, perfect * xp::XP_JUEGO_100, format!("RetroAchievements: {perfect} juegos al 100 %"));
    ra.last_sync = xp::now();
    ra.status = "ok".into();
    p.ra = Some(ra);
}

fn urlenc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

// ------------------------------------------------------------------ sincronizar

/// ¿Toca sincronizar a este usuario? (cada 6 h, o ya si acaba de conectar algo)
pub fn due(user: &str) -> bool {
    let p = xp::load(user);
    let old = |t: u64| xp::now().saturating_sub(t) > 6 * 3600;
    p.steam.as_ref().is_some_and(|s| old(s.last_sync)) || p.ra.as_ref().is_some_and(|r| old(r.last_sync))
}

/// Sincroniza Steam y RetroAchievements (bloqueante; puede tardar minutos la primera vez).
/// Devuelve las novedades (nivel, medallas) para avisar.
pub fn sync(user: &str, acc: &AccData) -> Vec<String> {
    let snap = xp::load(user);
    let lvl0 = xp::level(snap.xp);
    let steam = snap.steam.as_ref().filter(|s| !s.id.is_empty()).map(|s| steam_fetch(&s.id, &snap));
    let ra = snap.ra.as_ref().map(ra_fetch);
    let (p, mut news) = xp::update(user, |p| {
        if let Some(r) = steam {
            match r {
                Ok(f) => steam_commit(p, f),
                Err(e) => {
                    if let Some(s) = p.steam.as_mut() {
                        s.status = if e == "privado" { "privado".into() } else { format!("error: {e}") };
                        s.last_sync = xp::now();
                    }
                }
            }
        }
        if let Some(r) = ra {
            match r {
                Ok(f) => ra_commit(p, f),
                Err(e) => {
                    if let Some(s) = p.ra.as_mut() {
                        s.status = format!("error: {e}");
                        s.last_sync = xp::now();
                    }
                }
            }
        }
        xp::badges(p, acc)
    });
    let lvl1 = xp::level(p.xp);
    if lvl1 > lvl0 {
        news.insert(0, format!("nivel:{lvl1}"));
        if xp::rank(lvl1) > xp::rank(lvl0) {
            news.insert(0, format!("rango:{}:{}", xp::rank(lvl1), xp::RANGOS[xp::rank(lvl1) - 1].1));
        }
    }
    news
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query() {
        let q = parse_query("openid.mode=id_res&openid.claimed_id=https%3A%2F%2Fsteamcommunity.com%2Fopenid%2Fid%2F76561197960287930&x=a+b%");
        assert_eq!(q["openid.mode"], "id_res");
        assert_eq!(q["openid.claimed_id"], "https://steamcommunity.com/openid/id/76561197960287930");
        assert_eq!(q["x"], "a b%");
    }

    #[test]
    fn steam_rechaza_respuestas_raras() {
        assert!(steam_check("openid.mode=cancel").is_err());
        assert!(steam_check("openid.mode=id_res&openid.return_to=https%3A%2F%2Fmalo.com&openid.claimed_id=https%3A%2F%2Fsteamcommunity.com%2Fopenid%2Fid%2F76561197960287930").is_err());
        assert!(steam_check("openid.mode=id_res&openid.return_to=http%3A%2F%2F127.0.0.1%3A5000%2F&openid.claimed_id=https%3A%2F%2Fevil.com%2F1").is_err());
    }

    #[test]
    fn commit_steam() {
        let mut p = Prog { steam: Some(xp::Steam { id: "1".into(), ..Default::default() }), ..Default::default() };
        let f = vec![SteamNew { appid: "10".into(), name: "CS".into(), mins: 600, ach: Some((["a".to_string(), "b".to_string()].into(), 2)), pct: [("a".to_string(), 0.5), ("b".to_string(), 60.0)].into() }];
        steam_commit(&mut p, f);
        // 10 h · 5 XP + logro raro 100 + normal 5 + juego al 100 % 200
        assert_eq!(p.xp, 50 + 105 + 200);
        assert_eq!(p.counters["logros"], 2);
        assert_eq!(p.counters["logros_raros"], 1);
        assert_eq!(p.counters["juegos_100"], 1);
        // segunda vez sin cambios: nada
        let f = vec![SteamNew { appid: "10".into(), name: "CS".into(), mins: 600, ach: None, pct: BTreeMap::new() }];
        steam_commit(&mut p, f);
        assert_eq!(p.xp, 355);
        // aparece un juego con 1000 h ya hechas (otro PC lo tiene instalado): no da XP ni horas;
        // uno nuevo de verdad (1 h) sí; y lo que juegue después en el viejo, también
        let g = |id: &str, mins| SteamNew { appid: id.into(), name: id.into(), mins, ach: None, pct: BTreeMap::new() };
        steam_commit(&mut p, vec![g("10", 600), g("20", 60_000), g("30", 60)]);
        assert_eq!(p.xp, 355 + 5);
        assert_eq!(p.steam.as_ref().unwrap().games["20"].counted(), 0);
        steam_commit(&mut p, vec![g("10", 600), g("20", 60_120), g("30", 60)]);
        assert_eq!(p.xp, 355 + 5 + 10);
        assert_eq!(xp::steam_mins_pub(&p), 600 + 120 + 60);
    }
}

#[cfg(test)]
mod en_vivo {
    use super::*;

    /// Contra la API real de Steam (necesita STEAM_API_KEY): `cargo test -- --ignored en_vivo`.
    #[test]
    #[ignore]
    fn steam_en_vivo() {
        let d = std::env::temp_dir().join(format!("xp-vivo-{}", std::process::id()));
        unsafe { std::env::set_var("PUENTE_XP_DIR", &d) };
        // perfil con los juegos privados → «privado»
        xp::update("vivo", |p| p.steam = Some(xp::Steam { id: "76561197960287930".into(), ..Default::default() }));
        sync("vivo", &AccData { created: 1, friends: 0 });
        assert_eq!(xp::load("vivo").steam.unwrap().status, "privado");
        // % globales reales (el TF2 tiene cientos de logros)
        assert!(global_pct("440").len() > 100);
        let _ = std::fs::remove_dir_all(d);
    }
}
