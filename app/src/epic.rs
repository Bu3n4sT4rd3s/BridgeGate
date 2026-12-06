//! Cuenta de Epic Games (para la XP): el launcher no guarda en el PC ni la biblioteca entera ni
//! las horas; las pide a Epic con la sesión. Aquí se hace lo mismo que Heroic/Legendary: el
//! usuario inicia sesión en la web de Epic, copia el código que le da y con él se piden la
//! biblioteca (descargada o no) y las horas de cada juego. La sesión (refresh token) se guarda
//! cifrada en este PC y nunca va al servidor: al servidor solo le llegan juegos y minutos.

use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Duration;
use tracing::{info, warn};

// (las credenciales públicas del launcher de Epic, las mismas que usan Legendary y Heroic)
const CLIENT_ID: &str = "34a02cf8f4414e29b15921876da36f9a";
const CLIENT_SECRET: &str = "daafbccc737745039dffe53d94fc76cf";
const OAUTH: &str = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/token";
const LIBRARY: &str = "https://library-service.live.use1a.on.epicgames.com/library/api/public";
const CATALOG: &str = "https://catalog-public-service-prod06.ol.epicgames.com/catalog/api/shared/namespace";
// (cliente público que admite el flujo de dispositivo; solo se usa para conectar)
const DEV_ID: &str = "98f7e42c2e3a4f86a74eb43fbb41ed39";
const DEV_SECRET: &str = "0a2449a2-001a-451e-afec-3e812901c4d7";
const DEVICE: &str = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/deviceAuthorization";
const EXCHANGE: &str = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/exchange";
const KILL: &str = "https://account-public-service-prod03.ol.epicgames.com/account/api/oauth/sessions/kill";
const FILE: &str = "epic.bin";

#[derive(Serialize, Deserialize, Clone, Default)]
struct Session {
    refresh_token: String,
    account_id: String,
    name: String,
    /// Última sincronización (unix).
    #[serde(default)]
    last_sync: u64,
    /// appName → imagen vertical oficial (para las carátulas de la biblioteca).
    #[serde(default)]
    covers: BTreeMap<String, String>,
}

/// Lo que ve la interfaz.
#[derive(Clone, Default)]
pub struct State {
    pub connected: bool,
    pub name: String,
    pub busy: bool,
    pub error: Option<String>,
    /// (nombre, minutos), de más a menos jugado.
    pub games: Vec<(String, u64)>,
    pub last_sync: u64,
    /// Conectando: (código que enseña la web de Epic, dirección para confirmar).
    pub pending: Option<(String, String)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut g = STATE.lock().unwrap();
    let st = g.get_or_insert_with(|| {
        let s = load();
        State { connected: s.is_some(), name: s.as_ref().map(|s| s.name.clone()).unwrap_or_default(), last_sync: s.map(|s| s.last_sync).unwrap_or(0), ..Default::default() }
    });
    f(st)
}

static COVERS: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);

/// Imagen vertical oficial de un juego de Epic (si se conoce).
pub fn cover_url(app: &str) -> Option<String> {
    let mut g = COVERS.lock().unwrap();
    let m = g.get_or_insert_with(|| load().map(|s| s.covers).unwrap_or_default());
    m.get(app).cloned()
}

pub fn state() -> State {
    with_state(|s| s.clone())
}

fn load() -> Option<Session> {
    crate::store::Store::open().ok()?.load::<Session>(FILE).ok().flatten().filter(|s| !s.refresh_token.is_empty())
}

fn save(s: &Session) {
    if let Err(e) = crate::store::Store::open().and_then(|st| st.save(FILE, s)) {
        warn!("epic: no se pudo guardar la sesión: {e:#}");
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(25))).http_status_as_error(false).build().into()
}

fn read_json(mut r: ureq::http::Response<ureq::Body>) -> Result<serde_json::Value> {
    let status = r.status().as_u16();
    let text = r.body_mut().with_config().limit(30 * 1024 * 1024).read_to_string()?;
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    if status >= 400 {
        let msg = v["errorMessage"].as_str().or(v["error_description"].as_str()).unwrap_or("error").to_string();
        let code = v["errorCode"].as_str().unwrap_or("");
        return Err(anyhow!("Epic respondió {status}: {msg} [{code}]"));
    }
    Ok(v)
}

fn basic(id: &str, secret: &str) -> String {
    use base64::Engine;
    format!("basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{id}:{secret}")))
}

/// Pide un token del launcher (con un código de intercambio o con el refresh token guardado).
fn token(form: &[(&str, &str)]) -> Result<(String, Session)> {
    let r = agent().post(OAUTH).header("Authorization", &basic(CLIENT_ID, CLIENT_SECRET)).send_form(form.iter().copied())?;
    let v = read_json(r)?;
    let access = v["access_token"].as_str().context("Epic no dio acceso")?.to_string();
    let s = Session {
        refresh_token: v["refresh_token"].as_str().unwrap_or("").to_string(),
        account_id: v["account_id"].as_str().unwrap_or("").to_string(),
        name: v["displayName"].as_str().unwrap_or("").to_string(),
        last_sync: 0,
        covers: BTreeMap::new(),
    };
    Ok((access, s))
}

/// Conectar sin copiar nada: se abre la web de Epic con un código ya puesto, el usuario solo
/// confirma y aquí se espera la respuesta (flujo de dispositivo de Epic). Con ese acceso se
/// pide un código de intercambio para el launcher, que da la sesión de siempre.
pub fn connect() {
    let started = with_state(|s| {
        if s.busy {
            return false;
        }
        s.busy = true;
        s.error = None;
        s.pending = None;
        true
    });
    if !started {
        return;
    }
    std::thread::spawn(move || {
        let r = device_flow();
        with_state(|st| st.pending = None);
        finish(r);
    });
}

/// Deja de esperar la confirmación.
pub fn cancel() {
    with_state(|s| s.pending = None);
}

/// Vuelve a abrir la web de confirmación.
pub fn reopen() {
    if let Some((_, url)) = with_state(|s| s.pending.clone()) {
        crate::xp::open_url(&url);
    }
}

fn device_flow() -> Result<()> {
    let a = agent();
    let dev_basic = basic(DEV_ID, DEV_SECRET);
    let v = read_json(a.post(OAUTH).header("Authorization", &dev_basic).send_form([("grant_type", "client_credentials")])?)?;
    let app_token = v["access_token"].as_str().context("Epic no respondió")?.to_string();
    let d = read_json(a.post(DEVICE).header("Authorization", &format!("bearer {app_token}")).send_form([("prompt", "")])?)?;
    let (Some(device), Some(user_code), Some(url)) = (d["device_code"].as_str(), d["user_code"].as_str(), d["verification_uri_complete"].as_str()) else {
        return Err(anyhow!("Epic no dio el código para conectar"));
    };
    let every = d["interval"].as_u64().unwrap_or(10).clamp(3, 30);
    let until = std::time::Instant::now() + Duration::from_secs(d["expires_in"].as_u64().unwrap_or(600).min(900));
    with_state(|s| s.pending = Some((user_code.to_string(), url.to_string())));
    crate::xp::open_url(url);
    info!("epic: esperando la confirmación en la web");
    let dev_access = loop {
        std::thread::sleep(Duration::from_secs(every));
        if with_state(|s| s.pending.is_none()) {
            return Err(anyhow!("Cancelado"));
        }
        if std::time::Instant::now() > until {
            return Err(anyhow!("Se acabó el tiempo para confirmar en Epic. Vuelve a pulsar CONECTAR."));
        }
        match a.post(OAUTH).header("Authorization", &dev_basic).send_form([("grant_type", "device_code"), ("device_code", device)]).map_err(anyhow::Error::from).and_then(read_json) {
            Ok(v) => break v["access_token"].as_str().context("Epic no dio acceso")?.to_string(),
            Err(e) if e.to_string().contains("authorization_pending") || e.to_string().contains("slow_down") => continue,
            Err(e) => return Err(e),
        }
    };
    // acceso del dispositivo → código de intercambio → sesión del launcher
    let ex = read_json(a.get(EXCHANGE).header("Authorization", &format!("bearer {dev_access}")).call()?)?;
    let code = ex["code"].as_str().context("Epic no dio el código de intercambio")?.to_string();
    let _ = a.delete(&format!("{KILL}/{dev_access}")).header("Authorization", &format!("bearer {dev_access}")).call();
    let (access, s) = token(&[("grant_type", "exchange_code"), ("exchange_code", &code), ("token_type", "eg1")])?;
    if s.refresh_token.is_empty() || s.account_id.is_empty() {
        return Err(anyhow!("Epic no dio la sesión"));
    }
    info!("epic: sesión iniciada como «{}»", s.name);
    save(&s);
    with_state(|st| {
        st.connected = true;
        st.name = s.name.clone();
        st.pending = None;
    });
    fetch_and_send(&access, s)
}

/// Vuelve a pedir biblioteca y horas (en otro hilo). `force` = aunque se hiciera hace poco.
pub fn sync(force: bool) {
    let Some(s) = load() else { return };
    let busy = with_state(|st| std::mem::replace(&mut st.busy, true));
    if busy || (!force && crate::store::now_secs().saturating_sub(s.last_sync) < 6 * 3600) {
        if !busy {
            with_state(|st| st.busy = false);
        }
        return;
    }
    with_state(|st| st.error = None);
    std::thread::spawn(move || {
        let r = token(&[("grant_type", "refresh_token"), ("refresh_token", &s.refresh_token), ("token_type", "eg1")]).and_then(|(access, mut n)| {
            if n.refresh_token.is_empty() {
                n.refresh_token = s.refresh_token.clone();
            }
            if n.name.is_empty() {
                n.name = s.name.clone();
            }
            n.covers = s.covers.clone();
            save(&n);
            fetch_and_send(&access, n)
        });
        if let Err(e) = &r {
            // (la sesión caducó o se cerró en Epic: hay que volver a conectar)
            if e.to_string().contains(" 400") || e.to_string().contains(" 401") {
                disconnect();
            }
        }
        finish(r);
    });
}

fn finish(r: Result<()>) {
    if let Err(e) = &r {
        warn!("epic: {e:#}");
    }
    with_state(|st| {
        st.busy = false;
        st.error = r.err().map(|e| format!("{e:#}"));
    });
}

pub fn disconnect() {
    if let Ok(st) = crate::store::Store::open() {
        let _ = std::fs::remove_file(st.dir().join(FILE));
    }
    with_state(|s| *s = State::default());
}

/// Biblioteca + horas → servidor (evento «epic»).
fn fetch_and_send(access: &str, mut s: Session) -> Result<()> {
    let auth = format!("bearer {access}");
    let a = agent();
    // biblioteca (paginada)
    let mut records: Vec<serde_json::Value> = Vec::new();
    let mut cursor = String::new();
    for _ in 0..50 {
        let url = if cursor.is_empty() { format!("{LIBRARY}/items?includeMetadata=true") } else { format!("{LIBRARY}/items?includeMetadata=true&cursor={cursor}") };
        let v = read_json(a.get(&url).header("Authorization", &auth).call()?)?;
        records.extend(v["records"].as_array().cloned().unwrap_or_default());
        match v["responseMetadata"]["nextCursor"].as_str() {
            Some(c) if !c.is_empty() => cursor = c.to_string(),
            _ => break,
        }
    }
    // horas (segundos por appName)
    let pt = read_json(a.get(&format!("{LIBRARY}/playtime/account/{}/all", s.account_id)).header("Authorization", &auth).call()?)?;
    let mut secs: HashMap<String, u64> = HashMap::new();
    for e in pt.as_array().cloned().unwrap_or_default() {
        if let Some(app) = e["artifactId"].as_str() {
            *secs.entry(app.to_string()).or_default() += e["totalTime"].as_u64().unwrap_or(0);
        }
    }
    // títulos y tipo (solo juegos, sin DLC ni programas), por espacio de nombres
    let mut by_ns: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for r in &records {
        let (Some(ns), Some(item), Some(app)) = (r["namespace"].as_str(), r["catalogItemId"].as_str(), r["appName"].as_str()) else { continue };
        // (motor y herramientas fuera; lo privado solo si se ha jugado, p. ej. betas)
        if ns == "ue" || (r["sandboxType"].as_str() == Some("PRIVATE") && !secs.contains_key(app)) {
            continue;
        }
        by_ns.entry(ns.to_string()).or_default().push((item.to_string(), app.to_string()));
    }
    let mut games: BTreeMap<String, (String, u64)> = BTreeMap::new();
    let mut covers: BTreeMap<String, String> = BTreeMap::new();
    for (ns, items) in &by_ns {
        for chunk in items.chunks(50) {
            let ids: Vec<&str> = chunk.iter().map(|c| c.0.as_str()).collect();
            let url = format!("{CATALOG}/{ns}/bulk/items?id={}&includeDLCDetails=true&includeMainGameDetails=true&country=ES&locale=es-ES", ids.join(","));
            let v = a.get(&url).header("Authorization", &auth).call().map_err(anyhow::Error::from).and_then(read_json).unwrap_or_default();
            for (item, app) in chunk {
                let it = &v[item.as_str()];
                // (imagen vertical oficial)
                if let Some(imgs) = it["keyImages"].as_array() {
                    let pick = ["DieselGameBoxTall", "OfferImageTall", "DieselStoreFrontTall", "Thumbnail"].iter().find_map(|t| imgs.iter().find(|i| i["type"].as_str() == Some(t)).and_then(|i| i["url"].as_str()));
                    if let Some(u) = pick.filter(|u| u.starts_with("https://")) {
                        covers.insert(app.clone(), u.to_string());
                    }
                }
                let mins = secs.get(app).copied().unwrap_or(0) / 60;
                // lo jugado entra siempre, aunque Epic no lo marque como juego (p. ej. Fortnite)
                if mins > 0 {
                    let title = it["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from).or_else(|| known_name(app));
                    if let Some(t) = title {
                        games.insert(app.clone(), (t, mins));
                        continue;
                    }
                }
                let cats: Vec<&str> = it["categories"].as_array().map(|a| a.iter().filter_map(|c| c["path"].as_str()).collect()).unwrap_or_default();
                let is_game = cats.contains(&"games") && !cats.iter().any(|c| c.starts_with("addons") || *c == "digitalextras" || *c == "software" || *c == "engines") && it["mainGameItem"].is_null();
                let Some(title) = it["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) else { continue };
                if !is_game {
                    continue;
                }
                games.insert(app.clone(), (title.to_string(), mins));
            }
        }
    }
    // horas de juegos que no salen en la biblioteca (gratuitos como Fortnite a veces no están)
    for (app, sec) in &secs {
        if sec / 60 > 0 && !games.contains_key(app) {
            match known_name(app) {
                Some(t) => {
                    games.insert(app.clone(), (t, sec / 60));
                }
                None => info!("epic: {} min de «{app}», que no está en la biblioteca", sec / 60),
            }
        }
    }
    info!("epic: {} juegos en la cuenta, {} con horas", games.len(), games.values().filter(|g| g.1 > 0).count());
    let list: Vec<(String, String)> = games.iter().map(|(k, v)| (k.clone(), v.0.clone())).collect();
    let mins: BTreeMap<String, u64> = games.iter().map(|(k, v)| (k.clone(), v.1)).collect();
    crate::xp::send(serde_json::json!({ "id": format!("e-{}-{}", crate::store::now_secs(), rand::random::<u16>()), "kind": "epic", "pc": s.account_id, "detail": s.name, "games": list, "mins": mins }));
    s.last_sync = crate::store::now_secs();
    if !covers.is_empty() {
        s.covers = covers;
    }
    save(&s);
    *COVERS.lock().unwrap() = Some(s.covers.clone());
    let mut view: Vec<(String, u64)> = games.into_values().collect();
    view.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    with_state(|st| {
        st.games = view;
        st.last_sync = s.last_sync;
        st.name = s.name.clone();
    });
    Ok(())
}

/// Nombre de un juego por su appName cuando Epic no lo da en la biblioteca.
fn known_name(app: &str) -> Option<String> {
    match app {
        "Fortnite" => Some("Fortnite".into()),
        _ => None,
    }
}
