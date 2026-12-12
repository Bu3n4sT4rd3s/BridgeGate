//! Discord: «Jugando a Bridge;Gate» en el perfil (Rich Presence por la tubería local de Discord).
//! Con la ventana delante («En el menú») o con un juego abierto (en este PC o en otro desde aquí);
//! si Discord no está abierto, nada.
//! Sin secretos: solo el número de la aplicación de Discord.

use std::io::{Read, Write};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

/// Aplicación «Bridge;Gate» del portal de desarrolladores de Discord.
const APP_ID: &str = "1581268989324165235";

/// Juego que se está jugando en otro PC desde aquí (lo pone la sesión) y cuándo se dijo.
/// Este Discord no acepta los enlaces de las líneas de la tarjeta (se mandan sin ellos).
static NO_URLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static REMOTE: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// La sesión avisa del juego del otro PC (vacío = ninguno). Se repite cada ~2 s mientras dure.
pub fn set_remote(name: &str) {
    *REMOTE.lock().unwrap() = (!name.is_empty()).then(|| (name.to_string(), Instant::now()));
}

/// Qué enseñar ahora: (juego, desde otro PC); juego vacío = en el menú de Bridge;Gate (con la
/// ventana delante). None = nada (en segundo plano o escondido, y sin jugar).
fn now_playing() -> Option<(String, bool)> {
    if let Some((n, t)) = REMOTE.lock().unwrap().clone() {
        if t.elapsed() < Duration::from_secs(10) {
            return Some((n, true));
        }
    }
    let local = super::library::presence();
    if !local.is_empty() {
        return Some((local, false));
    }
    (crate::update::ui_seen_within(Duration::from_secs(5)) && in_front()).then(|| (String::new(), false))
}

/// ¿La ventana de delante es de Bridge;Gate? (en segundo plano no sale «En el menú»)
fn in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    pid == std::process::id()
}

struct Pipe {
    f: std::fs::File,
}

impl Pipe {
    fn open() -> Option<Pipe> {
        for i in 0..10 {
            if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")) {
                let mut p = Pipe { f };
                p.send(0, &serde_json::json!({ "v": 1, "client_id": APP_ID })).ok()?;
                p.recv().ok()?;
                return Some(p);
            }
        }
        None
    }

    fn send(&mut self, op: u32, v: &serde_json::Value) -> std::io::Result<()> {
        let body = v.to_string();
        let mut b = Vec::with_capacity(8 + body.len());
        b.extend_from_slice(&op.to_le_bytes());
        b.extend_from_slice(&(body.len() as u32).to_le_bytes());
        b.extend_from_slice(body.as_bytes());
        self.f.write_all(&b)
    }

    /// Lee una respuesta (Discord contesta a cada mensaje; si no se leen, la tubería se llena).
    fn recv(&mut self) -> std::io::Result<serde_json::Value> {
        let mut h = [0u8; 8];
        self.f.read_exact(&mut h)?;
        let len = u32::from_le_bytes(h[4..8].try_into().unwrap()) as usize;
        if len > 1 << 20 {
            return Err(std::io::Error::other("respuesta demasiado grande"));
        }
        let mut body = vec![0u8; len];
        self.f.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body).unwrap_or_default())
    }

    fn set(&mut self, what: Option<&(String, bool)>, start: u64) -> std::io::Result<()> {
        let activity = match what {
            Some((game, remote)) => {
                let show_game = crate::profile::profile().card.show_game;
                let details = if game.is_empty() {
                    "En el menú".to_string()
                } else if show_game {
                    format!("Jugando a {game}")
                } else {
                    "Jugando".to_string()
                };
                let state = if game.is_empty() {
                    "" // (en el menú: el nombre ya sale arriba)
                } else if *remote {
                    "En otro PC, por Bridge;Gate"
                } else {
                    "Con Bridge;Gate"
                };
                let mut a = serde_json::json!({
                    "details": details,
                    "state": state,
                    "timestamps": { "start": start },
                    // (Discord no enseña los botones en tu propio perfil: solo los ven los demás)
                    "buttons": [
                        { "label": "Descargar Bridge;Gate", "url": "https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest" },
                        { "label": "Qué es Bridge;Gate", "url": "https://github.com/Bu3n4sT4rd3s/BridgeGate" },
                    ],
                });
                if state.is_empty() {
                    a.as_object_mut().map(|o| o.remove("state"));
                }
                // (las líneas de la tarjeta, pulsables: llevan a GitHub; si este Discord no las
                // conoce y da error, se quitan)
                if !NO_URLS.load(std::sync::atomic::Ordering::Relaxed) {
                    a["details_url"] = "https://github.com/Bu3n4sT4rd3s/BridgeGate".into();
                    if !state.is_empty() {
                        a["state_url"] = "https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest".into();
                    }
                }
                a
            }
            None => serde_json::Value::Null,
        };
        let nonce = format!("{:x}", SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        self.send(1, &serde_json::json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": nonce }))?;
        let r = self.recv()?;
        if r["evt"] == "ERROR" {
            warn!("discord: {}", r["data"]["message"]);
            if what.is_some() && !NO_URLS.swap(true, std::sync::atomic::Ordering::Relaxed) {
                return self.set(what, start);
            }
        }
        Ok(())
    }
}

/// Hilo que mantiene la presencia al día (cada 5 s mira; solo escribe si cambia).
pub fn spawn() {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) || std::env::var_os("PUENTE_PRUEBA").is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("discord".into()).spawn(|| {
        let mut pipe: Option<Pipe> = None;
        let mut shown: Option<(String, bool)> = None;
        let mut start = 0u64;
        let mut retry_at = Instant::now();
        let mut said_hello = false;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let want = now_playing();
            if want == shown && pipe.is_some() {
                continue;
            }
            if want.is_none() && pipe.is_none() {
                shown = None;
                continue;
            }
            if pipe.is_none() {
                if Instant::now() < retry_at {
                    continue;
                }
                pipe = Pipe::open();
                if pipe.is_none() {
                    retry_at = Instant::now() + Duration::from_secs(30);
                    continue;
                }
                if !said_hello {
                    said_hello = true;
                    info!("discord: conectado (presencia «jugando»)");
                }
            }
            if want.as_ref().map(|w| &w.0) != shown.as_ref().map(|s| &s.0) {
                start = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            }
            let ok = pipe.as_mut().is_some_and(|p| p.set(want.as_ref(), start).is_ok());
            if ok {
                shown = want;
            } else {
                // (Discord se cerró: se reintenta más tarde)
                pipe = None;
                shown = None;
                retry_at = Instant::now() + Duration::from_secs(30);
            }
        }
    });
}
