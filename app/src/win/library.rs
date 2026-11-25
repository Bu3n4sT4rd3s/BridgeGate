//! Biblioteca del PC2: encuentra los juegos instalados (Steam, Epic, GOG, Ubisoft y los añadidos a
//! mano), los abre, sabe si siguen abiertos (procesos dentro de su carpeta) y los cierra.
//!
//! Juegos personalizados: %APPDATA%\Puente\juegos.json (se añaden desde la consola del host con
//! `a <ruta del exe> [nombre]`).

use crate::library::{Game, GameStatus, is_blocked, steam_is_tool, vdf_pairs};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tracing::{info, warn};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_SUCCESS, HWND, LPARAM, RECT, WPARAM},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Registry::*,
            Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess},
        },
        UI::{
            Shell::ShellExecuteW,
            WindowsAndMessaging::{EnumWindows, GW_OWNER, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow, WM_CLOSE},
        },
    },
    core::{BOOL, HSTRING, PCWSTR, PWSTR, w},
};

/// Cómo se abre un juego.
#[derive(Clone, Debug)]
enum Launch {
    Url(String),
    Exe { path: PathBuf, args: String },
}

#[derive(Clone, Debug)]
struct Entry {
    game: Game,
    launch: Launch,
    /// Carpeta de instalación (para saber qué procesos son del juego).
    dir: Option<PathBuf>,
}

// ---------------------------------------------------------------- registro

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn reg_str(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (k, v) = (wide(key), wide(value));
    let mut len = 0u32;
    unsafe {
        if RegGetValueW(root, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, None, Some(&mut len)) != ERROR_SUCCESS || len < 2 {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        if RegGetValueW(root, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut len)) != ERROR_SUCCESS {
            return None;
        }
        let s = String::from_utf16_lossy(&buf);
        Some(s.trim_end_matches('\0').to_string()).filter(|s| !s.is_empty())
    }
}

fn reg_subkeys(root: HKEY, key: &str) -> Vec<String> {
    let k = wide(key);
    let mut h = HKEY::default();
    let mut out = Vec::new();
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(k.as_ptr()), None, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 256];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(h, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        let _ = RegCloseKey(h);
    }
    out
}

// ---------------------------------------------------------------- launchers

fn steam() -> Vec<Entry> {
    let Some(root) = reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return vec![] };
    let root = PathBuf::from(root.replace('/', "\\"));
    let mut libs = vec![root.join("steamapps")];
    if let Ok(t) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        for (k, v) in vdf_pairs(&t) {
            if k == "path" {
                let p = PathBuf::from(v).join("steamapps");
                if !libs.iter().any(|l| l.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
                    libs.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    for lib in libs {
        let Ok(rd) = std::fs::read_dir(&lib) else { continue };
        for f in rd.flatten() {
            let name = f.file_name().to_string_lossy().to_ascii_lowercase();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(t) = std::fs::read_to_string(f.path()) else { continue };
            let p = vdf_pairs(&t);
            let get = |k: &str| p.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
            let (Some(appid), Some(title), Some(dir)) = (get("appid"), get("name"), get("installdir")) else { continue };
            if steam_is_tool(&appid, &title) {
                continue;
            }
            out.push(Entry {
                game: Game { id: format!("steam:{appid}"), name: title, source: "Steam".into() },
                launch: Launch::Url(format!("steam://rungameid/{appid}")),
                dir: Some(lib.join("common").join(dir)),
            });
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct EpicItem {
    display_name: String,
    install_location: String,
    #[serde(default)]
    catalog_namespace: String,
    #[serde(default)]
    catalog_item_id: String,
    app_name: String,
    #[serde(default)]
    app_categories: Vec<String>,
}

fn epic() -> Vec<Entry> {
    let base = std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into());
    let Ok(rd) = std::fs::read_dir(base.join(r"Epic\EpicGamesLauncher\Data\Manifests")) else { return vec![] };
    let mut out = Vec::new();
    for f in rd.flatten() {
        if !f.file_name().to_string_lossy().to_ascii_lowercase().ends_with(".item") {
            continue;
        }
        let Ok(raw) = std::fs::read(f.path()) else { continue };
        let Ok(it) = serde_json::from_slice::<EpicItem>(&raw) else { continue };
        if !it.app_categories.is_empty() && !it.app_categories.iter().any(|c| c == "games") {
            continue;
        }
        let url = format!("com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true", it.catalog_namespace, it.catalog_item_id, it.app_name);
        out.push(Entry {
            game: Game { id: format!("epic:{}", it.app_name), name: it.display_name, source: "Epic".into() },
            launch: Launch::Url(url),
            dir: Some(PathBuf::from(it.install_location)),
        });
    }
    out
}

fn gog() -> Vec<Entry> {
    let key = r"SOFTWARE\WOW6432Node\GOG.com\Games";
    let mut out = Vec::new();
    for id in reg_subkeys(HKEY_LOCAL_MACHINE, key) {
        let k = format!(r"{key}\{id}");
        let (Some(name), Some(exe)) = (reg_str(HKEY_LOCAL_MACHINE, &k, "gameName"), reg_str(HKEY_LOCAL_MACHINE, &k, "exe")) else { continue };
        let dir = reg_str(HKEY_LOCAL_MACHINE, &k, "path").map(PathBuf::from);
        let args = reg_str(HKEY_LOCAL_MACHINE, &k, "launchParam").unwrap_or_default();
        out.push(Entry { game: Game { id: format!("gog:{id}"), name, source: "GOG".into() }, launch: Launch::Exe { path: exe.into(), args }, dir });
    }
    out
}

fn ubisoft() -> Vec<Entry> {
    let key = r"SOFTWARE\WOW6432Node\Ubisoft\Launcher\Installs";
    let mut out = Vec::new();
    for id in reg_subkeys(HKEY_LOCAL_MACHINE, key) {
        let Some(dir) = reg_str(HKEY_LOCAL_MACHINE, &format!(r"{key}\{id}"), "InstallDir") else { continue };
        let dir = PathBuf::from(dir.replace('/', "\\"));
        let Some(name) = dir.components().next_back().map(|c| c.as_os_str().to_string_lossy().into_owned()) else { continue };
        out.push(Entry {
            game: Game { id: format!("ubi:{id}"), name, source: "Ubisoft".into() },
            launch: Launch::Url(format!("uplay://launch/{id}/0")),
            dir: Some(dir),
        });
    }
    out
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Custom {
    pub name: String,
    pub exe: String,
    #[serde(default)]
    pub args: String,
}

fn custom_file() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into()).join("Puente").join("juegos.json")
}

pub fn customs() -> Vec<Custom> {
    std::fs::read(custom_file()).ok().and_then(|r| serde_json::from_slice(&r).ok()).unwrap_or_default()
}

pub fn save_customs(c: &[Custom]) -> anyhow::Result<()> {
    let f = custom_file();
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(f, serde_json::to_vec_pretty(c)?)?;
    invalidate();
    Ok(())
}

fn custom_id(exe: &str) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(exe.to_ascii_lowercase().as_bytes());
    format!("custom:{}", data_encoding::HEXLOWER.encode(&h[..6]))
}

fn custom() -> Vec<Entry> {
    customs()
        .into_iter()
        .map(|c| {
            let path = PathBuf::from(&c.exe);
            Entry {
                game: Game { id: custom_id(&c.exe), name: c.name, source: "Personalizado".into() },
                dir: path.parent().map(Path::to_path_buf),
                launch: Launch::Exe { path, args: c.args },
            }
        })
        .collect()
}

// ---------------------------------------------------------------- lista (en caché)

struct Cache {
    at: Instant,
    entries: Vec<Entry>,
    version: u32,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn invalidate() {
    if let Some(c) = CACHE.lock().unwrap().as_mut() {
        c.at = Instant::now() - Duration::from_secs(3600);
    }
}

fn entries() -> (u32, Vec<Entry>) {
    let mut c = CACHE.lock().unwrap();
    if let Some(c) = c.as_ref().filter(|c| c.at.elapsed() < Duration::from_secs(60)) {
        return (c.version, c.entries.clone());
    }
    let mut all: Vec<Entry> = [steam(), epic(), gog(), ubisoft(), custom()].concat();
    all.retain(|e| e.dir.as_ref().is_none_or(|d| d.exists()));
    all.sort_by_key(|e| e.game.name.to_lowercase());
    all.dedup_by(|a, b| a.game.id == b.game.id);
    let version = {
        use sha2::{Digest, Sha256};
        let ids: String = all.iter().map(|e| format!("{}|{};", e.game.id, e.game.name)).collect();
        u32::from_le_bytes(Sha256::digest(ids.as_bytes())[..4].try_into().unwrap())
    };
    if c.as_ref().is_none_or(|old| old.version != version) {
        info!("biblioteca: {} juegos", all.len());
    }
    *c = Some(Cache { at: Instant::now(), entries: all.clone(), version });
    (version, all)
}

/// (versión, juegos) para enviar al PC1.
pub fn list() -> (u32, Vec<Game>) {
    let (v, e) = entries();
    (v, e.into_iter().map(|e| e.game).collect())
}

/// Nombres de archivo de la carpeta del juego (dos niveles), para la lista de bloqueos.
fn files_in(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for f in rd.flatten().take(2000) {
            let p = f.path();
            if p.is_dir() {
                if depth < 2 {
                    stack.push((p, depth + 1));
                }
            } else {
                out.push(f.file_name().to_string_lossy().into_owned());
            }
        }
    }
    out
}

// ---------------------------------------------------------------- procesos

/// (pid, ruta del exe) de todos los procesos que se pueden consultar.
fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        while ok {
            let pid = pe.th32ProcessID;
            if pid > 4 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let mut buf = [0u16; 1024];
                    let mut n = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok() {
                        out.push((pid, String::from_utf16_lossy(&buf[..n as usize])));
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn pids_in(dir: &Path) -> Vec<u32> {
    let mut prefix = dir.to_string_lossy().to_lowercase();
    if !prefix.ends_with('\\') {
        prefix.push('\\');
    }
    processes().into_iter().filter(|(_, p)| p.to_lowercase().starts_with(&prefix)).map(|(pid, _)| pid).collect()
}

/// Ventanas visibles (de primer nivel) de esos procesos, la más grande primero.
fn windows_of(pids: &[u32]) -> Vec<HWND> {
    struct Ctx<'a> {
        pids: &'a [u32],
        out: Vec<(i64, HWND)>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lp.0 as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if ctx.pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() && GetWindow(hwnd, GW_OWNER).is_err() {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
                if area > 100 * 100 {
                    ctx.out.push((area, hwnd));
                }
            }
            BOOL(1)
        }
    }
    let mut ctx = Ctx { pids, out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.out.sort_by_key(|(a, _)| -a);
    ctx.out.into_iter().map(|(_, h)| h).collect()
}

// ---------------------------------------------------------------- juego en marcha

struct Running {
    game: Game,
    dir: Option<PathBuf>,
    started: Instant,
    seen: bool,
    gone_since: Option<Instant>,
    closing: Option<Instant>,
    focused: bool,
}

struct State {
    running: Option<Running>,
    status: GameStatus,
}

static STATE: Mutex<State> = Mutex::new(State { running: None, status: GameStatus { state: String::new(), name: String::new(), msg: String::new() } });

fn set_status(st: &mut State, state: &str, name: &str, msg: &str) {
    if st.status.state != state || st.status.name != name {
        info!("juego: {state} {name} {msg}");
    }
    st.status = GameStatus { state: state.into(), name: name.into(), msg: msg.into() };
}

/// Abre un juego de la biblioteca.
pub fn launch(id: &str) {
    let (_, all) = entries();
    let mut st = STATE.lock().unwrap();
    let Some(e) = all.into_iter().find(|e| e.game.id == id) else {
        set_status(&mut st, "error", "", "ese juego ya no está en la biblioteca");
        return;
    };
    if st.running.as_ref().is_some_and(|r| r.game.id == e.game.id) {
        // Ya abierto: solo traerlo al frente.
        if let Some(r) = st.running.as_mut() {
            r.focused = false;
        }
        return;
    }
    let files = e.dir.as_deref().map(files_in).unwrap_or_default();
    let exe_name = match &e.launch {
        Launch::Exe { path, .. } => path.file_name().map(|n| n.to_string_lossy().into_owned()),
        _ => None,
    };
    if is_blocked(&e.game.id, files.iter().map(String::as_str).chain(exe_name.as_deref())) {
        warn!("juego bloqueado: {}", e.game.name);
        set_status(&mut st, "bloqueado", &e.game.name, "este juego no se puede abrir desde Puente");
        return;
    }
    let r = unsafe {
        match &e.launch {
            Launch::Url(u) => ShellExecuteW(None, w!("open"), &HSTRING::from(u.as_str()), None, None, SW_SHOWNORMAL),
            Launch::Exe { path, args } => {
                let cwd = path.parent().map(|p| HSTRING::from(p.as_os_str())).unwrap_or_default();
                let a = HSTRING::from(args.as_str());
                ShellExecuteW(None, w!("open"), &HSTRING::from(path.as_os_str()), if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) }, PCWSTR(cwd.as_ptr()), SW_SHOWNORMAL)
            }
        }
    };
    if r.0 as isize <= 32 {
        set_status(&mut st, "error", &e.game.name, "Windows no pudo abrirlo");
        return;
    }
    let name = e.game.name.clone();
    st.running = Some(Running { game: e.game, dir: e.dir, started: Instant::now(), seen: false, gone_since: None, closing: None, focused: false });
    set_status(&mut st, "abriendo", &name, "");
}

/// Cierra el juego en marcha: primero le pide cerrar; a los 10 s, lo fuerza.
pub fn close() {
    let mut st = STATE.lock().unwrap();
    let Some(r) = st.running.as_mut() else { return };
    if r.closing.is_none() {
        r.closing = Some(Instant::now());
        if let Some(d) = &r.dir {
            for h in windows_of(&pids_in(d)) {
                unsafe {
                    let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        let name = r.game.name.clone();
        set_status(&mut st, "cerrando", &name, "");
    }
}

/// Vigila el juego (llamar cada ~1 s). Devuelve el estado actual.
pub fn tick() -> GameStatus {
    let mut st = STATE.lock().unwrap();
    let Some(r) = st.running.as_mut() else { return st.status.clone() };
    let pids = r.dir.as_deref().map(pids_in).unwrap_or_default();
    let name = r.game.name.clone();
    if !pids.is_empty() {
        r.gone_since = None;
        if !r.seen {
            r.seen = true;
        }
        if !r.focused {
            if let Some(&h) = windows_of(&pids).first() {
                // Al frente, para que lo capture el seguimiento de monitor y reciba el teclado.
                crate::win::inject::nudge_foreground();
                unsafe {
                    let _ = SetForegroundWindow(h);
                }
                r.focused = true;
            }
        }
        if let Some(t) = r.closing {
            if t.elapsed() > Duration::from_secs(10) {
                warn!("juego: {name} no se cierra; se fuerza");
                for pid in &pids {
                    unsafe {
                        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, *pid) {
                            let _ = TerminateProcess(h, 1);
                            let _ = CloseHandle(h);
                        }
                    }
                }
                r.closing = Some(Instant::now());
            }
            return st.status.clone();
        }
        set_status(&mut st, "jugando", &name, "");
    } else if r.seen || r.closing.is_some() {
        // Sin procesos 5 s seguidos: cerrado (algunos juegos se relanzan a sí mismos).
        if r.gone_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) || r.closing.is_some() {
            st.running = None;
            set_status(&mut st, "cerrado", &name, "");
        }
    } else if r.started.elapsed() > Duration::from_secs(180) {
        st.running = None;
        set_status(&mut st, "error", &name, "no llegó a abrirse (¿pide algo en el launcher del PC2?)");
    }
    st.status.clone()
}

/// Ventana principal del juego en marcha (para capturar su monitor).
pub fn game_window() -> Option<HWND> {
    let dir = STATE.lock().unwrap().running.as_ref().and_then(|r| r.dir.clone())?;
    windows_of(&pids_in(&dir)).first().copied()
}
