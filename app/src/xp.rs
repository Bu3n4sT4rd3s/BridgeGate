//! XP y medallas (diseno/spec-xp.md): la app solo envía hechos; el servidor decide la XP.
//! Las respuestas (nivel, medallas, novedades) llegan por `account::on_resp` → `on_xp`.

use puente_proto::AccReq;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static SENT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub(crate) fn send(ev: serde_json::Value) {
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
pub fn utc_offset() -> i64 {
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
/// `secs` = el rato con un juego abierto, no lo que duró la sala.
pub fn partida(kind: &str, start: u64, secs: u64, others: &[String], pc: &str, full: bool) {
    if secs == 0 {
        return;
    }
    let hour = ((start as i64 + utc_offset()).rem_euclid(86400) / 3600) as i8;
    send(serde_json::json!({
        "id": format!("p-{kind}-{start}-{}", rand::random::<u32>()),
        "kind": kind, "start": start, "secs": secs, "hour": hour,
        "others": others, "pc": pc, "full": full,
    }));
    if cfg!(target_os = "macos") && kind == "jugar" {
        funcion("mac");
    }
}

/// Ajustes de XP (privacidad, desconectar una plataforma, RetroAchievements).
pub fn command(kind: &str, pc: &str, detail: &str, full: bool) {
    send(serde_json::json!({ "id": format!("c-{kind}-{}", rid()), "kind": kind, "pc": pc, "detail": detail, "full": full }));
    with(|c| c.data.clear());
}

/// Conectar Steam: inicio de sesión oficial de Steam en el navegador; Steam vuelve a un puerto
/// local de este PC y la respuesta se pasa al servidor, que la comprueba con Steam.
pub fn connect_steam() {
    std::thread::spawn(|| {
        if let Err(e) = steam_login() {
            crate::account::set_message(&format!("Steam: {e}"), true);
        }
    });
}

fn steam_login() -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = l.local_addr()?.port();
    let back = format!("http://127.0.0.1:{port}/steam");
    let enc = |s: &str| -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() };
    let sel = "http://specs.openid.net/auth/2.0/identifier_select";
    let url = format!(
        "https://steamcommunity.com/openid/login?openid.ns={}&openid.mode=checkid_setup&openid.return_to={}&openid.realm={}&openid.identity={}&openid.claimed_id={}",
        enc("http://specs.openid.net/auth/2.0"),
        enc(&back),
        enc(&format!("http://127.0.0.1:{port}")),
        enc(sel),
        enc(sel)
    );
    open_url(&url);
    crate::account::set_message("Steam: inicia sesión en la página que se ha abierto…", false);
    l.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(300);
    loop {
        if Instant::now() > deadline {
            anyhow::bail!("no llegó la respuesta de Steam (5 min)");
        }
        match l.accept() {
            Ok((mut c, _)) => {
                c.set_nonblocking(false)?;
                c.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut buf = vec![0u8; 16384];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                let Some(q) = path.strip_prefix("/steam?") else {
                    let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                };
                let ok = q.contains("openid.mode=id_res");
                let html = if ok { "<h2>Listo: vuelve a Bridge;Gate</h2><p>Ya puedes cerrar esta pestaña.</p>" } else { "<h2>No se conectó Steam</h2><p>Puedes cerrar esta pestaña e intentarlo otra vez.</p>" };
                let body = format!("<!doctype html><meta charset=utf-8><title>Bridge;Gate</title><body style='font-family:sans-serif;text-align:center;margin-top:15vh'>{html}</body>");
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
                if !ok {
                    anyhow::bail!("se canceló el inicio de sesión");
                }
                command("steam_link", "", q, false);
                crate::account::set_message("Steam: comprobando…", false);
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(e.into()),
        }
    }
}

/// Cuentas encontradas en este PC (para «Estas son tus cuentas»).
#[derive(Clone, Default)]
pub struct Detected {
    /// (SteamID64, nombre en Steam)
    pub steam: Option<(String, String)>,
    /// Usuario de RetroAchievements (de RetroArch).
    pub ra: Option<String>,
    /// Juegos por tienda.
    pub stores: Vec<(String, u64)>,
}

static DETECTED: Mutex<Option<(Detected, Instant)>> = Mutex::new(None);
static DETECT_DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Ya se ha mirado el PC al menos una vez? (antes, detected() da una lista vacía)
pub fn detection_done() -> bool {
    let _ = detected();
    DETECT_DONE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Lo que se ve en el PC (se mira como mucho cada 5 min, en otro hilo).
pub fn detected() -> Option<Detected> {
    let mut g = DETECTED.lock().unwrap();
    let stale = g.as_ref().is_none_or(|(_, t)| t.elapsed() > Duration::from_secs(300));
    if stale {
        let old = g.as_ref().map(|d| d.0.clone());
        // (marca para no lanzar otro hilo mientras tanto)
        *g = Some((old.clone().unwrap_or_default(), Instant::now()));
        std::thread::spawn(|| {
            let d = detect_now();
            *DETECTED.lock().unwrap() = Some((d, Instant::now()));
            DETECT_DONE.store(true, std::sync::atomic::Ordering::Relaxed);
        });
        return old;
    }
    g.as_ref().map(|d| d.0.clone())
}

#[cfg(windows)]
fn detect_now() -> Detected {
    let (steam, ra) = crate::win::library::detected_accounts();
    let stores: Vec<(String, u64)> = crate::win::library::store_counts().into_iter().collect();
    tracing::info!("xp: en este PC hay Steam: {} · RetroAchievements: {} · tiendas: {stores:?}", steam.is_some(), ra.is_some());
    Detected { steam, ra, stores }
}

#[cfg(not(windows))]
fn detect_now() -> Detected {
    let home = std::env::var("HOME").unwrap_or_default();
    let steam = ["Library/Application Support/Steam/config/loginusers.vdf", ".steam/steam/config/loginusers.vdf", ".local/share/Steam/config/loginusers.vdf"]
        .iter()
        .find_map(|p| std::fs::read_to_string(std::path::Path::new(&home).join(p)).ok())
        .and_then(|t| {
            let u = crate::library::steam_login_users(&t);
            u.iter().find(|x| x.2).or(u.first()).map(|x| (x.0.clone(), x.1.clone()))
        });
    Detected { steam, ..Default::default() }
}

/// Enlaza a mi cuenta lo encontrado en el PC (el servidor comprueba que no lo tenga otra cuenta).
/// Reenviar la biblioteca en el siguiente repaso (tras conectar cuentas).
static LIB_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Pide reenviar la biblioteca (juegos y horas locales) en el siguiente repaso.
pub fn resend_library() {
    LIB_NOW.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn link_detected(d: &Detected, linked_steam: bool, linked_ra: bool) {
    LIB_NOW.store(true, std::sync::atomic::Ordering::Relaxed);
    if let (Some((id, name)), false) = (&d.steam, linked_steam) {
        command("steam_local", id, name, false);
    }
    if let (Some(u), false) = (&d.ra, linked_ra) {
        command("ra_link", u, "", false);
    }
}

/// Abre una página en el navegador.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

// ------------------------------------------------------------------ respuestas

struct Cache {
    data: HashMap<String, (std::sync::Arc<serde_json::Value>, Instant)>,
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
    with(|c| c.data.insert(user.to_lowercase(), (std::sync::Arc::new(v), Instant::now())));
    if !news.is_empty() {
        NEWS.lock().unwrap().extend(news);
    }
}

/// XP, nivel y medallas de un usuario («» = yo); la pide si no la hay o es vieja. (Compartida, sin
/// copiar: con cientos de juegos copiarla en cada fotograma hundía los FPS del Perfil.)
pub fn get(user: &str) -> Option<std::sync::Arc<serde_json::Value>> {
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

/// Fuerza a volver a pedir mis datos (tras conectar cuentas: el servidor tarda en sumarlas).
pub fn refresh_mine() {
    let Some(key) = crate::account::my_name().map(|n| n.to_lowercase()) else { return };
    with(|c| {
        if let Some(e) = c.data.get_mut(&key) {
            // (con el PC recién encendido no se pueden restar 2 minutos)
            e.1 = Instant::now().checked_sub(Duration::from_secs(120)).unwrap_or(e.1);
        }
        if c.asked.get(&key).is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
            c.asked.remove(&key);
        }
    });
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
                (Some("rango"), Some(r), Some(name)) => Some(format!("👑 ¡Nuevo rango {r}: {name}!")),
                (Some("tarea"), Some(_), _) => Some(format!("✅ Tarea hecha: {}", &n[6..])),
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

// ------------------------------------------------------------------ X2: horas fuera de Puente

/// (Windows) Cada 30 s mira qué juegos de la biblioteca están abiertos y, si hay actividad
/// (teclado/ratón/mando en los últimos 10 min) y este PC no está prestado a nadie, cuenta el rato.
/// Se envía al cerrarse el juego o cada 30 min. Además, una vez al día, cuántos juegos hay por tienda.
#[cfg(windows)]
pub fn start_tracker() {
    std::thread::Builder::new()
        .name("xp-tiempo".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(20));
            let mut t = Tracker::default();
            loop {
                t.tick();
                std::thread::sleep(Duration::from_secs(TICK));
            }
        })
        .ok();
}

#[cfg(not(windows))]
pub fn start_tracker() {}

#[cfg(windows)]
const TICK: u64 = 30;

#[cfg(windows)]
#[derive(Default)]
struct Seg {
    name: String,
    source: String,
    /// Inicio del trozo que aún no se ha enviado.
    start: u64,
    /// Segundos con actividad del trozo sin enviar.
    secs: u64,
    /// Segundos con actividad desde que se abrió (para «Maratón»).
    run: u64,
}

#[cfg(windows)]
#[derive(Default)]
struct Tracker {
    open: HashMap<String, Seg>,
    pads: [u32; 4],
    pad_at: Option<Instant>,
    lib_day: u64,
}

#[cfg(windows)]
impl Tracker {
    fn active(&mut self) -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
        for i in 0..4u32 {
            let mut st = XINPUT_STATE::default();
            if unsafe { XInputGetState(i, &mut st) } == 0 && st.dwPacketNumber != self.pads[i as usize] {
                if self.pads[i as usize] != 0 {
                    self.pad_at = Some(Instant::now());
                }
                self.pads[i as usize] = st.dwPacketNumber;
            }
        }
        let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let idle_ms = if unsafe { GetLastInputInfo(&mut li) }.as_bool() {
            let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
            now.wrapping_sub(li.dwTime) as u64
        } else {
            0
        };
        idle_ms < 600_000 || self.pad_at.is_some_and(|t| t.elapsed() < Duration::from_secs(600))
    }

    fn flush(id: &str, s: &mut Seg, closed: bool) {
        if s.secs >= 60 {
            send(serde_json::json!({
                "id": format!("l-{id}-{}-{}", s.start, rand::random::<u32>()), "kind": "local",
                "start": s.start, "secs": s.secs, "detail": s.name, "pc": id, "source": s.source,
                "run": s.run, "hour": ((s.start as i64 + utc_offset()).rem_euclid(86400) / 3600) as i8,
            }));
            s.start = crate::store::now_secs();
            s.secs = 0;
        } else if closed {
            s.secs = 0;
        }
    }

    fn tick(&mut self) {
        let now = crate::store::now_secs();
        if crate::account::my_name().is_none() {
            return;
        }
        // una vez al día: cuántos juegos por tienda (Coleccionista, Multitienda)
        // (y justo después de conectar cuentas: si no, hasta el día siguiente no llegaba nada)
        if now / 86400 != self.lib_day || LIB_NOW.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.lib_day = now / 86400;
            let counts = crate::win::library::store_counts();
            let games = crate::win::library::all_names();
            // horas de Steam según este PC (por si el perfil las tiene en privado)
            let mins = crate::win::library::steam_playtime();
            tracing::info!("xp: biblioteca: {} juegos, {} con horas locales de Steam", games.len(), mins.len());
            send(serde_json::json!({ "id": format!("b-{}-{}", self.lib_day, rand::random::<u16>()), "kind": "biblioteca", "stores": counts, "games": games, "mins": mins }));
        }
        // Epic conectado: biblioteca y horas cada 6 h (se mira cada 30 min)
        {
            static EPIC_AT: Mutex<Option<Instant>> = Mutex::new(None);
            let mut g = EPIC_AT.lock().unwrap();
            if g.is_none_or(|t| t.elapsed() > Duration::from_secs(1800)) {
                *g = Some(Instant::now());
                crate::epic::sync(false);
            }
        }
        let busy = crate::update::BUSY_HOST.load(std::sync::atomic::Ordering::Relaxed);
        let active = self.active() && !busy;
        let running = crate::win::library::running_games();
        for g in &running {
            let s = self.open.entry(g.id.clone()).or_insert_with(|| Seg { name: g.name.clone(), source: g.source.clone(), start: now, ..Default::default() });
            if active {
                s.secs += TICK;
                s.run += TICK;
            }
            if now.saturating_sub(s.start) >= 1800 {
                Self::flush(&g.id, s, false);
            }
        }
        let gone: Vec<String> = self.open.keys().filter(|k| !running.iter().any(|g| &g.id == *k)).cloned().collect();
        for id in gone {
            if let Some(mut s) = self.open.remove(&id) {
                Self::flush(&id, &mut s, true);
            }
        }
    }
}
