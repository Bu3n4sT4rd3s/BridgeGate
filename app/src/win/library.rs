//! Biblioteca del PC2: encuentra los juegos instalados (Steam, Epic, GOG, Ubisoft, Xbox/Game Pass,
//! EA, Battle.net, Amazon, Riot, Rockstar, itch.io, juegos sueltos reconocidos por su motor y los
//! añadidos a mano), los abre, sabe si siguen abiertos (procesos dentro de su carpeta) y los cierra.
//!
//! Juegos personalizados: %APPDATA%\Puente\juegos.json (se añaden desde la consola del host con
//! `a <ruta del exe> [nombre]`).

use crate::library::{GAME_EXTS, GAME_MARKERS, Game, clean_folder_name, generic_folder, is_games_folder, is_not_a_game, GameStatus, arg_value, battlenet_code, choose_exe, is_blocked, publisher_id, steam_is_tool, vdf_pairs, xml_attr};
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

pub(crate) fn reg_str(root: HKEY, key: &str, value: &str) -> Option<String> {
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
                game: Game { id: format!("steam:{appid}"), name: title, source: "Steam".into(), ..Default::default() },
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
            game: Game { id: format!("epic:{}", it.app_name), name: it.display_name, source: "Epic".into(), ..Default::default() },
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
        out.push(Entry { game: Game { id: format!("gog:{id}"), name, source: "GOG".into(), ..Default::default() }, launch: Launch::Exe { path: exe.into(), args }, dir });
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
            game: Game { id: format!("ubi:{id}"), name, source: "Ubisoft".into(), ..Default::default() },
            launch: Launch::Url(format!("uplay://launch/{id}/0")),
            dir: Some(dir),
        });
    }
    out
}

// ---------------------------------------------------------------- más plataformas y juegos sueltos

/// Unidades fijas (C:\, D:\…).
fn fixed_drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    (b'C'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|d| unsafe { GetDriveTypeW(&HSTRING::from(d.as_str())) } == 3 /* DRIVE_FIXED */)
        .map(PathBuf::from)
        .collect()
}

/// Archivos bajo `dir` hasta `depth` niveles: (ruta relativa con '\', tamaño).
fn walk(dir: &Path, depth: usize) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new(), 0usize)];
    while let Some((d, rel, lvl)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for f in rd.flatten().take(3000) {
            let name = f.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { name.clone() } else { format!("{rel}\\{name}") };
            let Ok(ft) = f.file_type() else { continue };
            if ft.is_dir() {
                if lvl < depth {
                    stack.push((f.path(), r, lvl + 1));
                }
            } else if ft.is_file() {
                out.push((r, f.metadata().map(|m| m.len()).unwrap_or(0)));
            }
            if out.len() > 20_000 {
                return out;
            }
        }
    }
    out
}

/// ¿Parece la carpeta de un juego? (motor o SDK de juegos dentro).
fn has_markers(dir: &Path) -> bool {
    if dir.join("Engine").join("Binaries").is_dir() {
        return true; // Unreal
    }
    // Unity: carpeta <Juego>_Data con sus datos
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if n.ends_with("_data") && (e.path().join("globalgamemanagers").exists() || e.path().join("Managed").is_dir()) {
                return true;
            }
            if n == "renpy" && e.path().is_dir() {
                return true; // Ren'Py
            }
        }
    }
    walk(dir, 3).iter().any(|(p, _)| {
        let f = p.rsplit('\\').next().unwrap_or(p).to_lowercase();
        GAME_MARKERS.contains(&f.as_str()) || GAME_EXTS.iter().any(|e| f.ends_with(e))
    })
}

fn main_exe(dir: &Path, name: &str) -> Option<PathBuf> {
    let exes: Vec<(String, u64)> = walk(dir, 2).into_iter().filter(|(p, _)| p.to_lowercase().ends_with(".exe")).collect();
    choose_exe(&exes, name).map(|r| dir.join(r))
}

fn short_hash(s: &str) -> String {
    use sha2::{Digest, Sha256};
    data_encoding::HEXLOWER.encode(&Sha256::digest(s.to_lowercase().as_bytes())[..6])
}

/// Juegos de la app Xbox / Game Pass (carpetas XboxGames con MicrosoftGame.config).
fn xbox() -> Vec<Entry> {
    let mut roots = Vec::new();
    for d in fixed_drives() {
        roots.push(d.join("XboxGames"));
        // .GamingRoot: carpetas de juegos elegidas en la app Xbox (UTF-16 tras 8 bytes de cabecera)
        if let Ok(raw) = std::fs::read(d.join(".GamingRoot")) {
            if raw.len() > 8 {
                let u: Vec<u16> = raw[8..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                for part in String::from_utf16_lossy(&u).split('\0').filter(|s| !s.trim().is_empty()) {
                    roots.push(d.join(part.trim()));
                }
            }
        }
    }
    roots.sort();
    roots.dedup();
    let mut out = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for g in rd.flatten() {
            let content = g.path().join("Content");
            let Ok(cfg) = std::fs::read_to_string(content.join("MicrosoftGame.config")) else { continue };
            let (Some(ident), Some(publisher), Some(app)) = (xml_attr(&cfg, "Identity", "Name"), xml_attr(&cfg, "Identity", "Publisher"), xml_attr(&cfg, "Executable", "Id")) else { continue };
            let name = xml_attr(&cfg, "ShellVisuals", "DefaultDisplayName").filter(|n| !n.starts_with("ms-resource")).unwrap_or_else(|| g.file_name().to_string_lossy().into_owned());
            let pfn = format!("{ident}_{}", publisher_id(&publisher));
            out.push(Entry {
                game: Game { id: format!("xbox:{pfn}"), name, source: "Xbox".into(), ..Default::default() },
                launch: Launch::Exe { path: "explorer.exe".into(), args: format!("shell:AppsFolder\\{pfn}!{app}") },
                dir: Some(content),
            });
        }
    }
    out
}

fn battlenet_exe() -> PathBuf {
    reg_str(HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Blizzard Entertainment\Battle.net\Capabilities", "ApplicationIcon")
        .map(|s| s.trim_matches('"').split(['"', ',']).next().unwrap_or("").to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files (x86)\Battle.net\Battle.net.exe".into())
}

/// Primer programa (entre comillas o hasta el espacio) de una línea de órdenes.
fn first_program(cmd: &str) -> String {
    let c = cmd.trim();
    match c.strip_prefix('"') {
        Some(r) => r.split('"').next().unwrap_or("").to_string(),
        None => c.split(" -").next().unwrap_or(c).trim().to_string(),
    }
}

/// Programas instalados (Panel de control): EA, Battle.net, Amazon, Riot, Rockstar y juegos sueltos.
fn uninstall() -> Vec<Entry> {
    const KEYS: [(bool, &str); 3] = [
        (true, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (true, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (false, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    let bnet = battlenet_exe();
    let mut out = Vec::new();
    for (machine, key) in KEYS {
        let root = if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
        for sub in reg_subkeys(root, key) {
            let k = format!(r"{key}\{sub}");
            let Some(name) = reg_str(root, &k, "DisplayName") else { continue };
            let us = reg_str(root, &k, "UninstallString").unwrap_or_default();
            let usl = us.to_lowercase();
            let publisher = reg_str(root, &k, "Publisher").unwrap_or_default().to_lowercase();
            let dir = reg_str(root, &k, "InstallLocation").map(|d| PathBuf::from(d.trim_matches('"').trim_end_matches('\\'))).filter(|d| d.is_dir());
            if usl.contains("steam://") || sub.starts_with("Steam App ") || sub.starts_with("Uplay Install") {
                continue; // ya los ve Steam / Ubisoft
            }
            let entry = if usl.contains("blizzard uninstaller") || usl.contains("battle.net") {
                if name.eq_ignore_ascii_case("Battle.net") {
                    continue;
                }
                match arg_value(&us, "--uid").as_deref().and_then(battlenet_code) {
                    Some(code) => Some((format!("bnet:{code}"), "Battle.net", Launch::Exe { path: bnet.clone(), args: format!("--exec=\"launch {code}\"") })),
                    None => dir.as_deref().and_then(|d| main_exe(d, &name)).map(|e| (format!("bnet:{}", short_hash(&name)), "Battle.net", Launch::Exe { path: e, args: String::new() })),
                }
            } else if usl.contains("amazon game remover") {
                arg_value(&us, "-p").map(|id| (format!("amazon:{id}"), "Amazon", Launch::Url(format!("amazon-games://play/{id}"))))
            } else if usl.contains("riotclientservices") {
                let (Some(prod), Some(line)) = (arg_value(&us, "--uninstall-product"), arg_value(&us, "--uninstall-patchline")) else { continue };
                if prod == "riot_client" {
                    continue;
                }
                Some((format!("riot:{prod}"), "Riot", Launch::Exe { path: first_program(&us).into(), args: format!("--launch-product={prod} --launch-patchline={line}") }))
            } else {
                let Some(d) = dir.as_deref() else { continue };
                let source = if usl.contains("eainstaller") || usl.contains("ea desktop") || usl.contains("origin") || publisher.contains("electronic arts") {
                    "EA"
                } else if publisher.contains("rockstar") {
                    "Rockstar"
                } else if has_markers(d) {
                    "Otros"
                } else {
                    continue;
                };
                main_exe(d, &name).map(|e| (format!("{}:{}", source.to_lowercase(), short_hash(&d.to_string_lossy())), source, Launch::Exe { path: e, args: String::new() }))
            };
            if let Some((id, source, launch)) = entry {
                out.push(Entry { game: Game { id, name, source: source.into(), ..Default::default() }, launch, dir });
            }
        }
    }
    out
}

/// Marcadores de juego mirando solo la carpeta y su primer nivel (rápido, para recorrer árboles).
fn quick_markers(dir: &Path) -> bool {
    if dir.join("Engine").join("Binaries").is_dir() {
        return true;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    for e in rd.flatten().take(500) {
        let n = e.file_name().to_string_lossy().to_lowercase();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() {
            if (n.ends_with("_data") && (e.path().join("globalgamemanagers").exists() || e.path().join("Managed").is_dir())) || n == "renpy" {
                return true;
            }
            if generic_folder(&n) {
                if let Ok(sub) = std::fs::read_dir(e.path()) {
                    if sub.flatten().take(500).any(|f| GAME_MARKERS.contains(&f.file_name().to_string_lossy().to_lowercase().as_str())) {
                        return true;
                    }
                }
            }
        } else if GAME_MARKERS.contains(&n.as_str()) || GAME_EXTS.iter().any(|x| n.ends_with(x)) {
            return true;
        }
    }
    false
}

const SKIP_DIRS: [&str; 27] = [
    "windows", "users", "programdata", "$recycle.bin", "system volume information", "recovery", "perflogs", "windowsapps", "modifiablewindowsapps", "steam",
    "steamlibrary", "xboxgames", "common files", "internet explorer", "windows defender", "windows nt", "msbuild", "reference assemblies", "nvidia corporation",
    "amd", "intel", "microsoft", "dotnet", "puente", "bridge;gate", "node_modules", "appdata",
];

/// ¿Está en la carpeta de los archivos recibidos? Nada de ahí es un juego de la biblioteca: quien
/// puede mandar archivos podría abrirse así su propio programa (los añadidos a mano sí valen).
fn is_received(p: &Path) -> bool {
    let (p, d) = (p.to_string_lossy().to_lowercase(), crate::host::downloads_dir().to_string_lossy().to_lowercase());
    p.starts_with(&d) || p.contains("\\downloads\\bridge;gate\\")
}

/// Carpetas de todo un poco (la raíz de un disco, Descargas, Escritorio…): un juego suelto ahí es
/// solo su .exe, no lo demás que haya al lado.
fn shared_folder(d: &Path) -> bool {
    if d.file_name().is_none() {
        return true;
    }
    let same = |a: &Path| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(d.to_string_lossy().trim_end_matches('\\'));
    for k in ["USERPROFILE", "OneDrive", "PUBLIC"] {
        let Some(p) = std::env::var_os(k).map(PathBuf::from) else { continue };
        if same(&p) || ["Desktop", "Escritorio", "Downloads", "Descargas", "Documents", "Documentos", "Games", "Juegos"].iter().any(|s| same(&p.join(s))) {
            return true;
        }
    }
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA", "APPDATA"].iter().filter_map(|k| std::env::var_os(k).map(PathBuf::from)).any(|p| same(&p))
}

/// Lo que se sigue de un juego abierto con `exe`: su carpeta, o solo el .exe si está en una común.
fn tracked(dir: PathBuf, exe: &Path) -> PathBuf {
    if shared_folder(&dir) { exe.to_path_buf() } else { dir }
}

/// ¿Es `exe` (en minúsculas) de lo que se sigue: esa carpeta o ese mismo .exe?
fn belongs(dir: &Path, exe: &str) -> bool {
    let d = dir.to_string_lossy().to_lowercase();
    let d = d.trim_end_matches('\\');
    exe.strip_prefix(d).is_some_and(|r| r.is_empty() || r.starts_with('\\'))
}

/// Recorre un árbol buscando juegos: carpetas con marcadores de motor, o (dentro de una carpeta
/// "Juegos"/"Games") cualquier carpeta con un .exe de juego.
fn scan_tree(dir: &Path, depth: usize, games_mode: bool, budget: &mut usize, out: &mut Vec<Entry>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for c in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        if !c.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = c.file_name().to_string_lossy().into_owned();
        let low = name.to_lowercase();
        if SKIP_DIRS.contains(&low.as_str()) || low.starts_with('.') || low.starts_with('$') || low.starts_with("windows") || low.starts_with("microsoft") {
            continue;
        }
        let path = c.path();
        let exe = if quick_markers(&path) || games_mode { main_exe_shallow(&path, &name) } else { None };
        match exe {
            Some(exe) => {
                let name = product_name(&exe).unwrap_or_else(|| clean_folder_name(&name));
                if !is_not_a_game(&name) {
                    out.push(Entry {
                        game: Game { id: format!("otros:{}", short_hash(&path.to_string_lossy())), name, source: "Otros".into(), ..Default::default() },
                        launch: Launch::Exe { path: exe, args: String::new() },
                        dir: Some(path),
                    });
                }
            }
            None if depth > 0 => scan_tree(&path, depth - 1, games_mode || is_games_folder(&name), budget, out),
            None => {}
        }
    }
}

/// Exe principal mirando la carpeta y sus subcarpetas genéricas (bin, x64…) y, si no, un nivel más.
fn main_exe_shallow(dir: &Path, name: &str) -> Option<PathBuf> {
    let exes: Vec<(String, u64)> = walk(dir, 1)
        .into_iter()
        .filter(|(p, _)| p.to_lowercase().ends_with(".exe") && (!p.contains('\\') || generic_folder(p.split('\\').next().unwrap_or(""))))
        .collect();
    choose_exe(&exes, name).map(|r| dir.join(r)).or_else(|| if dir.join("Engine").is_dir() { main_exe(dir, name) } else { None })
}

/// Juegos sueltos: discos (Archivos de programa, C:\Games, D:\Juegos…), las carpetas del usuario
/// (escritorio, descargas, documentos) e itch.io.
fn loose_folders() -> Vec<Entry> {
    let mut out = Vec::new();
    for d in fixed_drives() {
        let mut budget = 6000;
        scan_tree(&d, 3, false, &mut budget, &mut out);
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut user_roots = Vec::new();
    for k in ["USERPROFILE", "OneDrive"] {
        if let Some(p) = env(k) {
            for sub in ["Desktop", "Escritorio", "Downloads", "Descargas", "Documents", "Documentos", "Games", "Juegos"] {
                user_roots.push(p.join(sub));
            }
        }
    }
    if let Some(a) = env("APPDATA") {
        user_roots.push(a.join("itch").join("apps"));
    }
    for r in user_roots {
        let mut budget = 4000;
        let games = r.file_name().is_some_and(|n| is_games_folder(&n.to_string_lossy()) || n.to_string_lossy().eq_ignore_ascii_case("apps"));
        scan_tree(&r, 5, games, &mut budget, &mut out);
    }
    out
}

/// Carpeta principal de un juego a partir de su exe (sube por bin, x64, Binaries\Win64, carpetas
/// de versión… y por encima del proyecto de Unreal, junto a su carpeta Engine).
fn game_root(exe: &Path) -> Option<PathBuf> {
    let climb = |mut d: PathBuf| -> Option<PathBuf> {
        for _ in 0..5 {
            let name = d.file_name()?.to_string_lossy().into_owned();
            if !generic_folder(&name) {
                break;
            }
            d = d.parent()?.to_path_buf();
        }
        Some(d)
    };
    let mut d = climb(exe.parent()?.to_path_buf())?;
    if let Some(p) = d.parent() {
        if p.join("Engine").is_dir() && p.parent().is_some() {
            d = climb(p.to_path_buf())?;
        }
    }
    Some(d)
}

/// Nombre del producto según el propio exe (Propiedades → Detalles), si es útil.
fn product_name(exe: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let path = HSTRING::from(exe.as_os_str());
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr() as *mut _).ok()?;
        let mut p: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let mut langs = vec![(0x0409u16, 0x04b0u16)];
        if VerQueryValueW(data.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool() && len >= 4 {
            let t = std::slice::from_raw_parts(p as *const u16, (len / 2) as usize);
            langs.insert(0, (t[0], t[1]));
        }
        for (lang, cp) in langs {
            for field in ["ProductName", "FileDescription"] {
                let q = HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{field}"));
                if VerQueryValueW(data.as_ptr() as *const _, &q, &mut p, &mut len).as_bool() && len > 1 {
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len as usize));
                    let s = s.trim_end_matches('\0').trim().to_string();
                    let l = s.to_lowercase();
                    let useless = s.len() < 2 || ["unreal", "unity", "bootstrap", "microsoft", "windows", "game", "launcher", "application", "shipping"].iter().any(|b| l == *b || l.starts_with("unreal engine") || l.contains("bootstrap"));
                    if !useless {
                        return Some(s);
                    }
                }
            }
        }
        None
    }
}

fn in_system_dir(p: &Path) -> bool {
    let l = p.to_string_lossy().to_lowercase();
    ["\\windows\\", "\\windowsapps\\", "\\microsoft\\", "\\nvidia", "\\amd\\", "\\common files\\", "\\puente"].iter().any(|s| l.contains(s))
}

fn exe_entry(exe: PathBuf, name: Option<String>) -> Option<Entry> {
    if !exe.is_file() || in_system_dir(&exe) || is_received(&exe) {
        return None;
    }
    let dir = game_root(&exe)?;
    let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Nombre: el del acceso directo; si no, el que trae el exe; si no, el de la carpeta.
    let name = name.or_else(|| product_name(&exe)).unwrap_or(folder);
    if is_not_a_game(&name) || is_not_a_game(&exe.file_name()?.to_string_lossy()) {
        return None;
    }
    Some(Entry {
        game: Game { id: format!("otros:{}", short_hash(&dir.to_string_lossy())), name, source: "Otros".into(), ..Default::default() },
        dir: Some(tracked(dir, &exe)),
        launch: Launch::Exe { path: exe, args: String::new() },
    })
}

/// Juegos que Windows ya reconoció al ejecutarse (Barra de juego / Modo juego).
fn game_config_store() -> Vec<Entry> {
    let key = r"System\GameConfigStore\Children";
    reg_subkeys(HKEY_CURRENT_USER, key)
        .into_iter()
        .filter_map(|sub| reg_str(HKEY_CURRENT_USER, &format!(r"{key}\{sub}"), "MatchedExeFullPath"))
        .filter_map(|exe| exe_entry(PathBuf::from(exe), None))
        .collect()
}

/// Destino de un acceso directo .lnk.
fn lnk_target(lnk: &Path) -> Option<PathBuf> {
    use windows::Win32::{
        Storage::FileSystem::WIN32_FIND_DATAW,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM_READ},
        UI::Shell::{IShellLinkW, ShellLink},
    };
    use windows::core::Interface;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        let mut fd = WIN32_FIND_DATAW::default();
        link.GetPath(&mut buf, &mut fd, 0).ok()?;
        let s = String::from_utf16_lossy(&buf);
        let s = s.trim_end_matches('\0');
        (!s.is_empty()).then(|| PathBuf::from(s))
    }
}

/// Accesos directos del menú Inicio y del escritorio que apuntan a un juego.
fn shortcuts() -> Vec<Entry> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = env("PROGRAMDATA") {
        dirs.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = env("APPDATA") {
        dirs.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(p) = env("PUBLIC") {
        dirs.push(p.join("Desktop"));
    }
    for k in ["USERPROFILE", "OneDrive"] {
        if let Some(p) = env(k) {
            dirs.push(p.join("Desktop"));
            dirs.push(p.join("Escritorio"));
        }
    }
    let mut out = Vec::new();
    for d in dirs {
        for (rel, _) in walk(&d, 3) {
            if !rel.to_lowercase().ends_with(".lnk") {
                continue;
            }
            let lnk = d.join(&rel);
            let Some(target) = lnk_target(&lnk) else { continue };
            if !target.to_string_lossy().to_lowercase().ends_with(".exe") {
                continue;
            }
            let Some(root) = game_root(&target) else { continue };
            if in_system_dir(&root) || !has_markers(&root) {
                continue;
            }
            let name = lnk.file_stem().map(|n| n.to_string_lossy().into_owned());
            if let Some(e) = exe_entry(target, name) {
                out.push(e);
            }
        }
    }
    out
}

/// ¿Se solapan dos carpetas (igual, o una dentro de la otra)?
fn overlaps(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.to_string_lossy().to_lowercase(), b.to_string_lossy().to_lowercase());
    let (a, b) = (a.trim_end_matches('\\').to_string() + "\\", b.trim_end_matches('\\').to_string() + "\\");
    a.starts_with(&b) || b.starts_with(&a)
}

/// Añade los que no estén ya (por id o por carpeta).
fn add_unique(all: &mut Vec<Entry>, more: Vec<Entry>) {
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    for e in more {
        // (juegos de emulador: todos comparten la carpeta del emulador; solo cuenta su id)
        let emu = e.game.id.starts_with("emu:");
        if !emu && e.game.source != "Personalizado" && is_not_a_game(&e.game.name) {
            continue;
        }
        let same_name = e.game.source == "Otros" && all.iter().any(|x| norm(&x.game.name) == norm(&e.game.name));
        let dup = same_name || all.iter().any(|x| x.game.id == e.game.id || (!emu && matches!((&x.dir, &e.dir), (Some(a), Some(b)) if overlaps(a, b))));
        if !dup {
            all.push(e);
        }
    }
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

/// Oculta un juego de la biblioteca (por id).
pub fn hide(id: &str) {
    let mut c = crate::profile::games_cfg().remove(id).unwrap_or_default();
    c.hidden = true;
    if crate::profile::set_game_cfg(id, c).is_ok() {
        info!("biblioteca: ocultado {id}");
    }
}

/// Juegos ocultos: (id, nombre).
pub fn hidden() -> Vec<(String, String)> {
    let cfg = crate::profile::games_cfg();
    entries().1.into_iter().filter(|e| cfg.get(&e.game.id).is_some_and(|c| c.hidden)).map(|e| (e.game.id, e.game.name)).collect()
}

/// Vuelve a mostrar el oculto número `n` (1..).
pub fn unhide(n: usize) -> Option<String> {
    let (id, name) = hidden().into_iter().nth(n.checked_sub(1)?)?;
    let mut c = crate::profile::games_cfg().remove(&id).unwrap_or_default();
    c.hidden = false;
    crate::profile::set_game_cfg(&id, c).ok()?;
    Some(name)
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
                game: Game { id: custom_id(&c.exe), name: c.name, source: "Personalizado".into(), ..Default::default() },
                dir: path.parent().map(|d| tracked(d.to_path_buf(), &path)),
                launch: Launch::Exe { path, args: c.args },
            }
        })
        .collect()
}

// ---------------------------------------------------------------- emuladores

/// Emuladores instalados (por sus accesos directos y carpetas habituales) y los juegos de las
/// carpetas configuradas en cada uno: se abren directamente con el emulador.
fn emulators() -> Vec<Entry> {
    use crate::emu;
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut exes: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if emu::by_exe(&p).is_some() && p.exists() && !is_received(&p) && !exes.iter().any(|x| x.eq(&p)) {
            exes.push(p);
        }
    };
    // 1) accesos directos (menú Inicio y escritorio)
    let mut lnk_dirs: Vec<PathBuf> = Vec::new();
    for k in ["PROGRAMDATA", "APPDATA"] {
        if let Some(p) = env(k) {
            lnk_dirs.push(p.join(r"Microsoft\Windows\Start Menu\Programs"));
        }
    }
    for k in ["USERPROFILE", "OneDrive", "PUBLIC"] {
        if let Some(p) = env(k) {
            lnk_dirs.push(p.join("Desktop"));
            lnk_dirs.push(p.join("Escritorio"));
        }
    }
    for d in &lnk_dirs {
        for (rel, _) in walk(d, 3) {
            if rel.to_lowercase().ends_with(".lnk") {
                if let Some(t) = lnk_target(&d.join(&rel)) {
                    add(t);
                }
            }
        }
    }
    // 2) carpetas habituales (portables descomprimidos incluidos)
    let mut roots: Vec<(PathBuf, usize)> = Vec::new();
    for k in ["LOCALAPPDATA", "APPDATA", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(p) = env(k) {
            roots.push((p, 2));
        }
    }
    if let Some(p) = env("LOCALAPPDATA") {
        roots.push((p.join("Programs"), 2));
    }
    if let Some(home) = env("USERPROFILE") {
        for sub in ["Desktop", "Escritorio", "Downloads", "Descargas", "Documents", "Documentos", "Games", "Juegos", "Emulators", "Emuladores"] {
            roots.push((home.join(sub), 3));
        }
    }
    for l in b'C'..=b'Z' {
        let drive = PathBuf::from(format!("{}:\\", l as char));
        if drive.exists() {
            for sub in ["Emulators", "Emuladores", "Emulación", "Emulacion", "Emus", "Games", "Juegos"] {
                roots.push((drive.join(sub), 3));
            }
        }
    }
    for (r, depth) in roots {
        if !r.exists() {
            continue;
        }
        for (rel, _) in walk(&r, depth) {
            if rel.to_lowercase().ends_with(".exe") {
                add(r.join(&rel));
            }
        }
    }
    // 3) los juegos de cada emulador
    let appdata = env("APPDATA");
    let documents = env("USERPROFILE").map(|h| h.join("Documents"));
    let mut out: Vec<Entry> = Vec::new();
    let mut alts: std::collections::HashMap<String, Vec<EmuAlt>> = std::collections::HashMap::new();
    for exe in exes {
        let Some(e) = emu::by_exe(&exe) else { continue };
        let Some(exe_dir) = exe.parent().map(Path::to_path_buf) else { continue };
        let mut dirs: Vec<(PathBuf, bool)> = Vec::new();
        for cfg in emu::config_files(e, &exe_dir, appdata.as_deref(), documents.as_deref()) {
            if let Ok(t) = std::fs::read_to_string(&cfg) {
                dirs.extend(emu::game_dirs(e.kind, &t));
            }
        }
        dirs.sort();
        dirs.dedup();
        let mut found = 0;
        for (d, deep) in dirs {
            if !d.exists() {
                continue;
            }
            let roms: Vec<PathBuf> = if e.kind == emu::Kind::Rpcs3 {
                // la carpeta del juego: se abre su EBOOT.BIN si está
                let eboot = d.join("PS3_GAME").join("USRDIR").join("EBOOT.BIN");
                vec![if eboot.exists() { eboot } else { d.clone() }]
            } else {
                walk(&d, if deep { 4 } else { 0 })
                    .into_iter()
                    .filter(|(rel, size)| {
                        let l = rel.to_lowercase();
                        *size > 64 * 1024 && e.exts.iter().any(|x| l.ends_with(&format!(".{x}"))) && !emu::is_switch_extra(&l)
                    })
                    .map(|(rel, _)| d.join(rel))
                    .collect()
            };
            for rom in roms.into_iter().take(500) {
                let name = if e.kind == emu::Kind::Rpcs3 {
                    d.file_name().map(|n| emu::clean_name(&n.to_string_lossy())).unwrap_or_default()
                } else {
                    rom.file_name().map(|n| emu::clean_name(&n.to_string_lossy())).unwrap_or_default()
                };
                if name.is_empty() {
                    continue;
                }
                use sha2::{Digest, Sha256};
                // (la misma ROM vista por dos emuladores —uno con «/» y otro con «\\»— es el mismo juego)
                let key = rom.to_string_lossy().to_lowercase().replace('/', "\\");
                let h = Sha256::digest(key.as_bytes());
                let id = format!("emu:{}", data_encoding::HEXLOWER.encode(&h[..6]));
                let launch = Launch::Exe { path: exe.clone(), args: emu::launch_args(e.kind, &rom) };
                let alt = EmuAlt { emulator: e.name.into(), launch: launch.clone(), dir: exe_dir.clone() };
                match out.iter().position(|x: &Entry| x.game.id == id) {
                    Some(i) => {
                        if !out[i].game.emus.iter().any(|n| n == e.name) {
                            out[i].game.emus.push(e.name.into());
                            alts.entry(id).or_default().push(alt);
                        }
                    }
                    None => {
                        alts.insert(id.clone(), vec![alt]);
                        out.push(Entry {
                            game: Game { id, name, source: e.name.into(), emus: vec![e.name.into()], ..Default::default() },
                            launch,
                            dir: Some(exe_dir.clone()),
                        });
                    }
                }
                found += 1;
            }
        }
        // (al registro, la primera vez y cuando cambia: se mira cada 5 minutos)
        static SAID: std::sync::Mutex<std::collections::BTreeMap<PathBuf, i32>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
        if SAID.lock().unwrap().insert(exe.clone(), found) != Some(found) {
            info!("emulador {}: {} juegos ({})", e.name, found, exe.display());
        }
    }
    // (con un solo emulador no hay nada que elegir)
    for g in out.iter_mut() {
        if g.game.emus.len() < 2 {
            g.game.emus.clear();
        }
    }
    alts.retain(|_, v| v.len() > 1);
    *EMU_ALTS.lock().unwrap() = Some(alts);
    out
}

/// Un emulador que puede abrir un juego (cuando lo encuentran varios).
#[derive(Clone, Debug)]
struct EmuAlt {
    emulator: String,
    launch: Launch,
    dir: PathBuf,
}

/// Juegos que encuentran varios emuladores: id → con qué se puede abrir.
static EMU_ALTS: Mutex<Option<std::collections::HashMap<String, Vec<EmuAlt>>>> = Mutex::new(None);

/// Aplica el emulador elegido en los ajustes de cada juego (si no, el primero que lo encontró).
fn apply_emu_choice(all: &mut [Entry]) {
    let g = EMU_ALTS.lock().unwrap();
    let Some(alts) = g.as_ref().filter(|a| !a.is_empty()) else { return };
    let cfg = crate::profile::games_cfg();
    for e in all.iter_mut() {
        let Some(list) = alts.get(&e.game.id) else { continue };
        let want = cfg.get(&e.game.id).and_then(|c| c.emulator.as_deref());
        if let Some(a) = want.and_then(|w| list.iter().find(|a| a.emulator == w)) {
            e.game.source = a.emulator.clone();
            e.launch = a.launch.clone();
            e.dir = Some(a.dir.clone());
        }
    }
}

// ---------------------------------------------------------------- lista (en caché)

struct Cache {
    /// None = caducada.
    at: Option<Instant>,
    entries: Vec<Entry>,
    version: u32,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
/// Veces que se ha dado por caducada a propósito (lo escaneado antes ya no vale).
static STALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn invalidate() {
    STALE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Some(c) = CACHE.lock().unwrap().as_mut() {
        c.at = None;
    }
}

/// Programas que se cuelan en la biblioteca y no son juegos (salían como «jugando a Roblox Studio»).
fn not_a_game(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    const EXACT: &[&str] = &["steam", "ea", "ea app", "medal", "medal.tv", "opera gx", "opera gx browser", "letsview", "apowermirror", "rapidcrc", "rapidcrc unicode", "battle.net", "ubisoft connect", "epic games launcher", "gog galaxy", "discord", "obs studio"];
    const PART: &[&str] = &["roblox studio", "wondershare", "maintenance tool", "uninstall", "redistributable", "远控"];
    EXACT.contains(&n.as_str()) || PART.iter().any(|p| n.contains(p))
}

#[test]
fn no_juegos() {
    assert!(not_a_game("Roblox Studio"));
    assert!(not_a_game("yuzu Maintenance Tool"));
    assert!(not_a_game("Medal"));
    assert!(!not_a_game("Medal of Honor"));
    assert!(!not_a_game("Roblox"));
    assert!(!not_a_game("EA SPORTS FC 25"));
}

fn entries() -> (u32, Vec<Entry>) {
    let mut c = CACHE.lock().unwrap();
    if let Some((c, at)) = c.as_ref().and_then(|c| Some((c, c.at?))) {
        // (vieja: se da la que hay y se mira otra vez aparte. Tarda hasta 5 s, y quien preguntaba
        // —la imagen, el teclado…— se quedaba parado todo ese rato)
        if at.elapsed() >= Duration::from_secs(300) {
            refresh();
        }
        let mut all = c.entries.clone();
        apply_emu_choice(&mut all);
        return (c.version ^ emu_choice_hash(&all), all);
    }
    let new = scan(c.as_ref().map(|c| c.version));
    let (version, mut all) = (new.version, new.entries.clone());
    *c = Some(new);
    drop(c);
    apply_emu_choice(&mut all);
    (version ^ emu_choice_hash(&all), all)
}

/// Mira otra vez los juegos instalados en otro hilo (uno a la vez) y cambia la lista al acabar.
fn refresh() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static BUSY: AtomicBool = AtomicBool::new(false);
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::SeqCst);
        }
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let done = Done;
    let stale = STALE.load(Ordering::SeqCst);
    let _ = std::thread::Builder::new().name("biblioteca".into()).spawn(move || {
        let _done = done;
        let old = CACHE.lock().unwrap().as_ref().map(|c| c.version);
        let new = scan(old);
        let mut c = CACHE.lock().unwrap();
        // (si mientras tanto han añadido o quitado algo a mano, esto ya es viejo)
        if STALE.load(Ordering::SeqCst) == stale {
            *c = Some(new);
        }
    });
}

fn scan(old: Option<u32>) -> Cache {
    let t = Instant::now();
    let mut all: Vec<Entry> = Vec::new();
    for (k, part) in [custom(), emulators(), steam(), epic(), gog(), ubisoft(), xbox(), uninstall(), shortcuts(), loose_folders(), game_config_store()].into_iter().enumerate() {
        // (los añadidos a mano —k == 0— se respetan aunque parezcan programas)
        let part: Vec<Entry> = part.into_iter().filter(|e| e.dir.as_ref().is_none_or(|d| d.exists()) && (k == 0 || !not_a_game(&e.game.name) && !e.dir.as_deref().is_some_and(is_received))).collect();
        add_unique(&mut all, part);
    }
    tracing::debug!("biblioteca escaneada en {} ms", t.elapsed().as_millis());
    all.sort_by_key(|e| e.game.name.to_lowercase());
    all.dedup_by(|a, b| a.game.id == b.game.id);
    let version = {
        use sha2::{Digest, Sha256};
        let ids: String = all.iter().map(|e| format!("{}|{};", e.game.id, e.game.name)).collect();
        u32::from_le_bytes(Sha256::digest(ids.as_bytes())[..4].try_into().unwrap())
    };
    if old != Some(version) {
        // (la lista, para poder revisar desde los logs qué se cuela que no es un juego)
        let names: Vec<String> = all.iter().map(|e| format!("{} [{}]", e.game.name, e.game.source)).collect();
        info!("biblioteca: {} juegos: {}", all.len(), names.join(" · "));
    }
    Cache { at: Some(Instant::now()), entries: all, version }
}

/// Cambia la versión de la lista si cambia el emulador elegido (para que se vuelva a mandar).
fn emu_choice_hash(all: &[Entry]) -> u32 {
    use sha2::{Digest, Sha256};
    let s: String = all.iter().filter(|e| !e.game.emus.is_empty()).map(|e| format!("{}={};", e.game.id, e.game.source)).collect();
    if s.is_empty() {
        return 0;
    }
    u32::from_le_bytes(Sha256::digest(s.as_bytes())[..4].try_into().unwrap())
}

/// Carátula de un juego: la elegida por el usuario, la de la caché de Steam o, si no, la de la
/// tienda de Steam buscando por el nombre (puede tardar: llamar fuera del hilo de red).
pub fn cover(id: &str) -> Option<Vec<u8>> {
    // (las cuadradas o apaisadas se ajustan a portada vertical, sin ampliarlas de más)
    cover_raw(id).map(|c| crate::profile::fit_vertical(&c))
}

fn cover_raw(id: &str) -> Option<Vec<u8>> {
    if let Some(c) = crate::profile::own_cover(id) {
        return Some(c);
    }
    let e = entries().1.into_iter().find(|e| e.game.id == id)?;
    // catálogo de Puente (portadas revisadas, verticales): antes que lo que haya en el PC
    let tags = if id.starts_with("emu:") { crate::emu::catalog_tags(&e.game.source) } else { &[] };
    if let Some(c) = crate::profile::catalog_cover(&e.game.name, tags) {
        return Some(c);
    }
    if let Some(c) = steam_cache_cover(id) {
        return Some(c);
    }
    // (instalados de Steam o Epic: su imagen oficial antes que buscar por el nombre)
    if let Some(c) = id.strip_prefix("steam:").and_then(crate::profile::steam_cover_id) {
        return Some(c);
    }
    if let Some(c) = id.strip_prefix("epic:").and_then(crate::epic::cover_url).and_then(|u| crate::profile::url_cover(&u)) {
        return Some(c);
    }
    // Juegos de Xbox: su propio logo (MicrosoftGame.config → ShellVisuals).
    if id.starts_with("xbox:") {
        if let Some(c) = e.dir.as_deref().and_then(xbox_logo) {
            return Some(c);
        }
    }
    // juegos de emulador: con la plataforma (colección de carátulas de consola, Wikipedia)
    let platform = if id.starts_with("emu:") { crate::emu::platform(&e.game.source) } else { None };
    if let Some(c) = crate::profile::store_cover_for(&e.game.name, platform) {
        return Some(c);
    }
    // Último recurso: el icono del juego (cuadrado: la ventana lo pinta sobre una carátula generada).
    let exe = match &e.launch {
        Launch::Exe { path, .. } if !path.to_string_lossy().to_lowercase().ends_with("explorer.exe") => Some(path.clone()),
        _ => e.dir.as_deref().and_then(|d| main_exe(d, &e.game.name).or_else(|| deep_exe(d, &e.game.name))),
    }?;
    super::icon::exe_icon_png(&exe)
}

/// Exe principal buscando más hondo (Unreal: Juego\Binaries\Win64\Juego-Win64-Shipping.exe).
fn deep_exe(dir: &Path, name: &str) -> Option<PathBuf> {
    let exes: Vec<(String, u64)> = walk(dir, 4).into_iter().filter(|(p, _)| p.to_lowercase().ends_with(".exe")).collect();
    choose_exe(&exes, name).map(|r| dir.join(r))
}

/// Logo de un juego de Xbox / Microsoft Store (el más grande que declare).
fn xbox_logo(content: &Path) -> Option<Vec<u8>> {
    let cfg = std::fs::read_to_string(content.join("MicrosoftGame.config")).ok()?;
    for attr in ["Square480x480Logo", "Square150x150Logo", "StoreLogo", "Square44x44Logo"] {
        let Some(rel) = xml_attr(&cfg, "ShellVisuals", attr) else { continue };
        let p = content.join(rel.replace('/', "\\"));
        if let Ok(d) = std::fs::read(&p) {
            if image::load_from_memory(&d).is_ok() {
                return Some(d);
            }
        }
    }
    None
}

fn steam_cache_cover(id: &str) -> Option<Vec<u8>> {
    let appid = id.strip_prefix("steam:")?;
    let root = PathBuf::from(reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?.replace('/', "\\"));
    let cache = root.join("appcache").join("librarycache");
    // Formato antiguo: <appid>_library_600x900.jpg; nuevo: carpeta <appid>\…\library_600x900.jpg
    let mut candidates = vec![cache.join(format!("{appid}_library_600x900.jpg"))];
    for (rel, _) in walk(&cache.join(appid), 2) {
        let l = rel.to_lowercase();
        if l.ends_with("library_600x900.jpg") || l.ends_with("library_capsule.jpg") {
            candidates.insert(if l.ends_with("library_600x900.jpg") { 0 } else { candidates.len() }, cache.join(appid).join(rel));
        }
    }
    candidates.into_iter().find_map(|p| std::fs::read(p).ok()).filter(|d| d.len() < 1_500_000)
}

/// Prepara la biblioteca en segundo plano (el primer escaneo puede tardar unos segundos).
pub fn warm_up() {
    let _ = std::thread::Builder::new().name("biblioteca".into()).spawn(|| {
        let _ = entries();
    });
}

/// Todos los juegos (también los ocultos) con sus ajustes y su nombre ORIGINAL (para configurarlos).
pub fn list_all() -> Vec<(Game, crate::profile::GameCfg)> {
    let cfg = crate::profile::games_cfg();
    entries().1.into_iter().map(|e| {
        let c = cfg.get(&e.game.id).cloned().unwrap_or_default();
        (e.game, c)
    }).collect()
}

/// Juegos visibles (con los nombres elegidos), sin los de `denied`. Devuelve (versión, juegos).
pub fn list_for(denied: &[String]) -> (u32, Vec<Game>) {
    let mut games: Vec<Game> = list_all()
        .into_iter()
        .filter(|(g, c)| !c.hidden && !denied.contains(&g.id))
        .map(|(mut g, c)| {
            if let Some(n) = c.name.filter(|n| !n.trim().is_empty()) {
                g.name = n;
            }
            g.fav = c.favorite;
            let (played, last) = crate::profile::playtime(&g.id);
            (g.played, g.last) = (played, last);
            g
        })
        .collect();
    crate::library::sort_games(&mut games, 0);
    let version = {
        use sha2::{Digest, Sha256};
        let ids: String = games.iter().map(|g| format!("{}|{}|{}|{};", g.id, g.name, g.fav, g.played / 60)).collect();
        u32::from_le_bytes(Sha256::digest(ids.as_bytes())[..4].try_into().unwrap())
    };
    (version, games)
}

/// Juegos visibles para el dueño de este PC.
pub fn list() -> (u32, Vec<Game>) {
    list_for(&[])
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

/// El proceso que abrió a este.
fn parent_pid(pid: u32) -> Option<u32> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        let mut out = None;
        while ok && out.is_none() {
            out = (pe.th32ProcessID == pid).then_some(pe.th32ParentProcessID);
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
        out
    }
}

/// (XP) Juegos de la biblioteca que están abiertos ahora mismo, se hayan abierto desde Puente o no.
pub fn running_games() -> Vec<Game> {
    let procs: Vec<String> = processes().into_iter().map(|(_, p)| p.to_lowercase()).collect();
    let mut out: Vec<Game> = Vec::new();
    for e in entries().1 {
        let Some(dir) = e.dir.as_ref() else { continue };
        // (carpetas demasiado generales darían falsos positivos)
        if dir.to_string_lossy().matches('\\').count() < 2 && dir.extension().is_none() {
            continue;
        }
        if procs.iter().any(|p| belongs(dir, p)) && !out.iter().any(|g| g.id == e.game.id) {
            out.push(e.game);
        }
    }
    out
}

/// (XP) Cuentas de este PC: Steam (SteamID64, nombre) con la que se entra, y el usuario de
/// RetroAchievements de RetroArch.
pub fn detected_accounts() -> (Option<(String, String)>, Option<String>) {
    let steam = reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").and_then(|root| {
        let text = std::fs::read_to_string(PathBuf::from(root.replace('/', "\\")).join("config").join("loginusers.vdf")).ok()?;
        let users = crate::library::steam_login_users(&text);
        users.iter().find(|u| u.2).or(users.first()).map(|u| (u.0.clone(), u.1.clone()))
    });
    let mut cfgs: Vec<PathBuf> = Vec::new();
    if let Some(a) = std::env::var_os("APPDATA") {
        cfgs.push(PathBuf::from(a).join("RetroArch").join("retroarch.cfg"));
    }
    for e in entries().1 {
        if let Launch::Exe { path, .. } = &e.launch {
            if path.file_name().is_some_and(|f| f.eq_ignore_ascii_case("retroarch.exe")) {
                if let Some(d) = path.parent() {
                    cfgs.push(d.join("retroarch.cfg"));
                }
            }
        }
    }
    let ra = cfgs.iter().find_map(|c| {
        let text = std::fs::read_to_string(c).ok()?;
        text.lines().find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "cheevos_username").then(|| v.trim().trim_matches('"').to_string()).filter(|v| !v.is_empty())
        })
    });
    (steam, ra)
}

/// (XP) Minutos jugados por juego de Steam según este PC (localconfig.vdf de la cuenta con la que
/// está Steam): valen aunque el perfil tenga las horas en privado. appid → minutos.
pub fn steam_playtime() -> std::collections::BTreeMap<String, u64> {
    let Some(root) = reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath") else { return Default::default() };
    let root = PathBuf::from(root.replace('/', "\\"));
    let Some((id64, _)) = detected_accounts().0 else { return Default::default() };
    let Some(acc) = id64.parse::<u64>().ok().and_then(|v| v.checked_sub(76561197960265728)) else { return Default::default() };
    let f = root.join("userdata").join(acc.to_string()).join("config").join("localconfig.vdf");
    match std::fs::read_to_string(&f) {
        Ok(t) => crate::library::steam_local_playtime(&t),
        Err(e) => {
            tracing::info!("xp: sin horas locales de Steam ({}): {e}", f.display());
            Default::default()
        }
    }
}

/// (XP) Todos los juegos de la biblioteca (id, nombre original) para las medallas de género y saga.
pub fn all_names() -> Vec<(String, String)> {
    entries().1.into_iter().map(|e| (e.game.id, e.game.name)).collect()
}

/// (XP) Cuántos juegos hay de cada tienda.
pub fn store_counts() -> std::collections::BTreeMap<String, u64> {
    let mut m = std::collections::BTreeMap::new();
    for e in entries().1 {
        let src = if e.game.id.starts_with("emu:") { "Emulador".to_string() } else { e.game.source.clone() };
        *m.entry(src).or_insert(0) += 1;
    }
    // (Epic: también los comprados o reclamados sin instalar)
    let owned = epic_owned().len() as u64;
    if owned > 0 {
        let e = m.entry("Epic".to_string()).or_insert(0);
        *e = (*e).max(owned);
    }
    m
}

/// Juegos instalados de una tienda («Epic», «Xbox»…): (id, nombre).
pub fn installed_of(store: &str) -> Vec<(String, String)> {
    entries().1.into_iter().filter(|e| if store == "Emulador" { e.game.id.starts_with("emu:") } else { e.game.source == store && !e.game.id.starts_with("emu:") }).map(|e| (e.game.id, e.game.name)).collect()
}

/// Vuelve a buscar los juegos (botón «VOLVER A BUSCAR» de Plataformas).
pub fn rescan() {
    invalidate();
    *EPIC_OWNED.lock().unwrap() = None;
}

static EPIC_OWNED: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);

/// Biblioteca de Epic (comprados y gratis reclamados, instalados o no), de la caché del launcher
/// (`catcache.bin`: JSON en base64 con los artículos de la cuenta). Solo juegos, sin DLC.
pub fn epic_owned() -> Vec<String> {
    let mut g = EPIC_OWNED.lock().unwrap();
    if let Some((at, v)) = g.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(300)) {
        let _ = at;
        return v.clone();
    }
    let base = std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into());
    let v = std::fs::read(base.join(r"Epic\EpicGamesLauncher\Data\Catalog\catcache.bin")).ok().map(|raw| parse_epic_catcache(&raw)).unwrap_or_default();
    if !v.is_empty() {
        info!("epic: {} juegos en la biblioteca de la cuenta", v.len());
    }
    *g = Some((Instant::now(), v.clone()));
    v
}

pub(crate) fn parse_epic_catcache(raw: &[u8]) -> Vec<String> {
    use base64::Engine;
    let txt: Vec<u8> = raw.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let Ok(json) = base64::engine::general_purpose::STANDARD.decode(&txt) else { return vec![] };
    let Ok(items) = serde_json::from_slice::<Vec<serde_json::Value>>(&json) else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for it in items {
        let cats: Vec<&str> = it["categories"].as_array().map(|a| a.iter().filter_map(|c| c["path"].as_str()).collect()).unwrap_or_default();
        let is_game = cats.contains(&"games") && !cats.iter().any(|c| c.starts_with("addons") || *c == "digitalextras" || *c == "software" || *c == "engines");
        if !is_game || !it["mainGameItem"].is_null() {
            continue;
        }
        let Some(t) = it["title"].as_str().map(str::trim).filter(|t| !t.is_empty()) else { continue };
        if !out.iter().any(|o| o.eq_ignore_ascii_case(t)) {
            out.push(t.to_string());
        }
    }
    out.sort_by_key(|t| t.to_lowercase());
    out
}

#[cfg(test)]
mod epic_tests {
    #[test]
    fn catcache() {
        use base64::Engine;
        let j = r#"[{"title":"Hades","categories":[{"path":"games"},{"path":"applications"}]},{"title":"Hades Soundtrack","categories":[{"path":"addons"},{"path":"games"}],"mainGameItem":{"id":"x"}},{"title":"Unreal Engine","categories":[{"path":"engines"}]},{"title":"hades","categories":[{"path":"games"}]}]"#;
        let b = base64::engine::general_purpose::STANDARD.encode(j);
        assert_eq!(super::parse_epic_catcache(b.as_bytes()), vec!["Hades".to_string()]);
    }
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

/// Las ventanas que están a la vista ahora mismo (ni ocultas ni minimizadas).
fn visible_windows() -> Vec<isize> {
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
                (*(lp.0 as *mut Vec<isize>)).push(hwnd.0 as isize);
            }
            BOOL(1)
        }
    }
    let mut out: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut Vec<isize> as isize));
    }
    out
}

/// Ventana visible de Steam pidiendo reparar o instalar su servicio («Steam Service Error», «Steam
/// Client Service», «Servicio de Steam»…).
fn steam_service_window() -> Option<HWND> {
    // (InternalGetWindowText no manda mensajes: GetWindowTextW se queda esperando a las ventanas
    // colgadas, como la de un juego que arranca, y con ella se colgaba todo Bridge;Gate)
    use windows::Win32::UI::WindowsAndMessaging::InternalGetWindowText;
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(lp.0 as *mut Option<HWND>);
            if IsWindowVisible(hwnd).as_bool() {
                let mut buf = [0u16; 256];
                let n = InternalGetWindowText(hwnd, &mut buf).max(0) as usize;
                let t = String::from_utf16_lossy(&buf[..n]).to_lowercase();
                if t.contains("steam") && (t.contains("service") || t.contains("servicio")) {
                    *out = Some(hwnd);
                    return BOOL(0);
                }
            }
            BOOL(1)
        }
    }
    let mut out: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut out as *mut Option<HWND> as isize));
    }
    out
}

// ---------------------------------------------------------------- juego en marcha

struct Running {
    game: Game,
    dir: Option<PathBuf>,
    /// Pantalla virtual abierta para este juego (se quita al cerrarlo).
    _vdisp: Option<super::vdisplay::VirtualDisplay>,
    started: Instant,
    seen: bool,
    gone_since: Option<Instant>,
    closing: Option<Instant>,
    focused: bool,
    /// Abierto desde otro PC (se cierra si esa sesión termina).
    remote: bool,
    /// Procesos que ya estaban al abrirlo (no son el juego).
    before: Vec<u32>,
    /// Ventanas que ya estaban a la vista al abrirlo: nunca se enseñan como «el lanzador».
    before_wins: Vec<isize>,
    /// Procesos del juego fuera de su carpeta (número y ruta): a veces el juego de verdad lo abre
    /// otro programa (EA app, un selector…) desde otro sitio.
    extra: Vec<(u32, String)>,
    /// Ya ha tenido ventana: hasta entonces sigue «abriendo» (lanzador, inicio de sesión…).
    shown: bool,
    /// Se le ha visto alguna ventana (`shown` también se pone a los 3 min sin verla).
    had_window: bool,
    /// Se abrió fuera de Puente: solo valen los programas de su carpeta.
    adopted: bool,
    /// Última vez que estuvo en primer plano (para «jugando a…» en el perfil).
    last_fg: Instant,
}

/// Programas que no son el juego aunque aparezcan al abrirlo (lanzadores, inicios de sesión,
/// navegadores): mientras solo esté uno de estos, los demás ven «abriendo…».
const NOT_GAME: &[&str] = &[
    "eadesktop.exe", "ealauncher.exe", "eabackgroundservice.exe", "ealocalhostsvc.exe", "origin.exe", "originwebhelperservice.exe",
    "steam.exe", "steamwebhelper.exe", "steamservice.exe", "epicgameslauncher.exe", "epicwebhelper.exe", "battle.net.exe", "agent.exe",
    "upc.exe", "ubisoftconnect.exe", "ubisoftgamelauncher.exe", "uplaywebcore.exe", "galaxyclient.exe", "galaxyclient helper.exe",
    "riotclientservices.exe", "riotclientux.exe", "riotclientuxrender.exe", "launcher.exe", "socialclubhelper.exe", "rockstarservice.exe",
    "xboxpcapp.exe", "gamingservices.exe", "explorer.exe", "applicationframehost.exe", "searchhost.exe", "startmenuexperiencehost.exe",
    "shellexperiencehost.exe", "chrome.exe", "msedge.exe", "msedgewebview2.exe", "firefox.exe", "opera.exe", "brave.exe", "discord.exe",
    "easyanticheat.exe", "easyanticheat_eos.exe", "crashreportclient.exe", "unitycrashhandler64.exe", "werfault.exe", "puente.exe",
];

fn exe_file(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Procesos del juego: los de su carpeta y los de fuera ya reconocidos como suyos.
fn pids_of(dir: Option<&Path>, extra: &[(u32, String)]) -> Vec<u32> {
    let me = std::process::id();
    processes()
        .into_iter()
        .filter(|(pid, p)| *pid != me && (extra.iter().any(|(e, ep)| e == pid && ep == p) || dir.is_some_and(|d| belongs(d, &p.to_lowercase()))))
        .map(|(pid, _)| pid)
        .collect()
}

/// Procesos del juego en marcha (vacío si no hay).
fn running_pids() -> Vec<u32> {
    let (dir, extra) = {
        let st = STATE.lock().unwrap();
        let Some(r) = st.running.as_ref() else { return Vec::new() };
        (r.dir.clone(), r.extra.clone())
    };
    pids_of(dir.as_deref(), &extra)
}

/// La ventana del frente, si parece el juego recién abierto aunque no sea de su carpeta: grande, de
/// un proceso que no estaba antes, que no ha abierto el usuario y que no es un lanzador ni un navegador.
fn foreground_newcomer(before: &[u32]) -> Option<(u32, String)> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let (hwnd, pid) = unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (h, pid)
    };
    if pid == 0 || pid == std::process::id() || before.contains(&pid) {
        return None;
    }
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    if r.right - r.left < 640 || r.bottom - r.top < 400 {
        return None;
    }
    let procs = processes();
    let path_of = |id: u32| procs.iter().find(|(p, _)| *p == id).map(|(_, p)| p.clone());
    let path = path_of(pid)?;
    let f = exe_file(&path);
    let parent = parent_pid(pid).and_then(path_of).map(|p| exe_file(&p)).unwrap_or_default();
    if crate::library::is_user_app(&f, &parent) {
        return None;
    }
    if NOT_GAME.contains(&f.as_str()) || path.to_lowercase().contains("\\windows\\") {
        return None;
    }
    Some((pid, path))
}

struct State {
    running: Option<Running>,
    status: GameStatus,
}

/// Resolución y Hz del PC1 conectado (para abrir juegos en una pantalla virtual igual).
static DISPLAY_HINT: Mutex<(u32, u32, u32)> = Mutex::new((1920, 1080, 60));

pub fn set_display_hint(w: u32, h: u32, fps: u32) {
    *DISPLAY_HINT.lock().unwrap() = (w, h, fps);
}

/// Juegos abiertos durante la sesión en curso (para el historial).
static SESSION_GAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Devuelve y vacía la lista de juegos abiertos en la sesión.
pub fn take_session_games() -> Vec<String> {
    std::mem::take(&mut *SESSION_GAMES.lock().unwrap())
}

static STATE: Mutex<State> = Mutex::new(State { running: None, status: GameStatus { state: String::new(), name: String::new(), msg: String::new(), desk: String::new() } });

fn set_status(st: &mut State, state: &str, name: &str, msg: &str) {
    if st.status.state != state || st.status.name != name {
        info!("juego: {state} {name} {msg}");
    }
    st.status = GameStatus { state: state.into(), name: name.into(), msg: msg.into(), desk: String::new() };
}

/// Abre un juego de la biblioteca.
pub fn launch(id: &str) {
    launch_from(id, false);
}

/// Abre un juego; `remote` = lo pide un PC1 (se cerrará al terminar su sesión).
/// Dónde está instalado un juego (el .exe si se sabe; si no, su carpeta).
pub fn path_of(id: &str) -> String {
    let (_, all) = entries();
    all.into_iter()
        .find(|e| e.game.id == id)
        .and_then(|e| match &e.launch {
            Launch::Exe { path, .. } => Some(path.display().to_string()),
            _ => e.dir.map(|d| d.display().to_string()),
        })
        .unwrap_or_default()
}

/// Si el juego no se puede abrir aún: no está instalado o su tienda lo está instalando o
/// actualizando (abrirlo así fallaría o lanzaría la descarga).
fn not_ready(e: &Entry) -> Option<String> {
    if e.dir.as_ref().is_some_and(|d| !d.exists()) {
        return Some("no está instalado en este PC".into());
    }
    if let Some(appid) = e.game.id.strip_prefix("steam:") {
        let lib = e.dir.as_ref()?.parent()?.parent()?;
        let t = std::fs::read_to_string(lib.join(format!("appmanifest_{appid}.acf"))).ok()?;
        let flags: u32 = vdf_pairs(&t).into_iter().find(|(k, _)| k.eq_ignore_ascii_case("StateFlags"))?.1.trim().parse().ok()?;
        // (Steam: 4 = instalado; 2 = le falta una actualización; el resto, instalando/actualizando/verificando)
        const BUSY: u32 = 256 | 512 | 1024 | 2048 | 131072 | 262144 | 524288 | 1048576 | 2097152 | 4194304;
        if flags & BUSY != 0 {
            return Some("Steam lo está instalando o actualizando: espera a que acabe".into());
        }
        if flags & 2 != 0 {
            return Some("le falta una actualización en Steam: actualízalo primero".into());
        }
        if flags & 4 == 0 || flags & (32 | 128) != 0 {
            return Some("no está instalado del todo en Steam".into());
        }
        return None;
    }
    if let Some(app) = e.game.id.strip_prefix("epic:") {
        let base = std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into());
        for f in std::fs::read_dir(base.join(r"Epic\EpicGamesLauncher\Data\Manifests")).ok()?.flatten() {
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(&std::fs::read(f.path()).unwrap_or_default()) else { continue };
            if v["AppName"].as_str() == Some(app) {
                if v["bIsIncompleteInstall"].as_bool() == Some(true) {
                    return Some("Epic lo está instalando o actualizando: espera a que acabe".into());
                }
                return None;
            }
        }
    }
    None
}

pub fn launch_from(id: &str, remote: bool) {
    let (_, all) = entries();
    // (antes de bloquear el estado: estas dos también lo consultan)
    let visible = game_window().is_some() || minimized_game_window().is_some();
    let mut st = STATE.lock().unwrap();
    let Some(e) = all.into_iter().find(|e| e.game.id == id) else {
        set_status(&mut st, "error", "", "ese juego ya no está en la biblioteca");
        return;
    };
    // (recién cerrado —«cerrando» unos segundos—: volver a darle a jugar lo abre otra vez; antes
    // se ignoraba y los demás se quedaban en negro)
    if st.running.as_ref().is_some_and(|r| r.game.id == e.game.id && (r.closing.is_some() || r.gone_since.is_some())) {
        info!("juego: {} se vuelve a abrir (estaba cerrándose)", e.game.name);
        st.running = None;
    }
    // (tuvo ventana y ya no: solo queda algún proceso suyo de fondo, no hay nada que traer al frente)
    if st.running.as_ref().is_some_and(|r| r.game.id == e.game.id && r.had_window && !visible) {
        info!("juego: {} se vuelve a abrir (ya no tenía ventana)", e.game.name);
        st.running = None;
    }
    if st.running.as_ref().is_some_and(|r| r.game.id == e.game.id) {
        // Ya abierto: solo traerlo al frente.
        info!("juego: {} ya estaba abierto: se trae al frente", e.game.name);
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
        set_status(&mut st, "bloqueado", &e.game.name, "este juego no se puede abrir desde Bridge;Gate");
        return;
    }
    if let Some(why) = not_ready(&e) {
        warn!("juego no listo: {} ({why})", e.game.name);
        set_status(&mut st, "error", &e.game.name, &why);
        return;
    }
    // Había otro juego abierto: se cierra (solo uno a la vez).
    if let Some(old) = st.running.take() {
        close_previous(old);
    }
    // (lo lento —pantalla virtual, ShellExecute— sin el estado bloqueado: si no, la sesión y la
    // captura, que lo consultan a menudo, se quedarían esperando)
    set_status(&mut st, "abriendo", &e.game.name, "");
    drop(st);
    let before: Vec<u32> = processes().into_iter().map(|(p, _)| p).collect();
    let before_wins = visible_windows();
    // Opciones del juego (perfil): argumentos, administrador, pantalla virtual.
    let cfg = crate::profile::games_cfg().remove(&e.game.id).unwrap_or_default();
    let vdisp = if cfg.virtual_display {
        let (w, h, fps) = *DISPLAY_HINT.lock().unwrap();
        if !super::vdisplay::present() {
            super::vdisplay::ensure_in_background();
            None
        } else {
            match super::vdisplay::VirtualDisplay::start(w, h, fps, "") {
                Ok(v) => Some(v),
                Err(err) => {
                    warn!("pantalla virtual para {}: {err:#}", e.game.name);
                    None
                }
            }
        }
    } else {
        None
    };
    let verb = if cfg.admin { w!("runas") } else { w!("open") };
    let r = unsafe {
        match &e.launch {
            Launch::Url(u) => ShellExecuteW(None, w!("open"), &HSTRING::from(u.as_str()), None, None, SW_SHOWNORMAL),
            Launch::Exe { path, args } => {
                let args = if cfg.args.trim().is_empty() { args.clone() } else { cfg.args.clone() };
                let cwd = path.parent().map(|p| HSTRING::from(p.as_os_str())).unwrap_or_default();
                let a = HSTRING::from(args.as_str());
                ShellExecuteW(None, verb, &HSTRING::from(path.as_os_str()), if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) }, PCWSTR(cwd.as_ptr()), SW_SHOWNORMAL)
            }
        }
    };
    let mut st = STATE.lock().unwrap();
    if r.0 as isize <= 32 {
        set_status(&mut st, "error", &e.game.name, "Windows no pudo abrirlo");
        return;
    }
    let name = e.game.name.clone();
    {
        let mut sg = SESSION_GAMES.lock().unwrap();
        if !sg.contains(&name) {
            sg.push(name.clone());
        }
    }
    crate::profile::mark_played(&e.game.id);
    st.running = Some(Running { game: e.game, dir: e.dir, _vdisp: vdisp, started: Instant::now(), seen: false, gone_since: None, closing: None, focused: false, remote, before, before_wins, extra: Vec::new(), shown: false, had_window: false, adopted: false, last_fg: Instant::now() });
    set_status(&mut st, "abriendo", &name, "");
}

/// Cierra el juego anterior al abrir otro: le pide cerrar y a los 10 s lo fuerza (los emuladores,
/// que preguntan «¿seguro?», al momento: la partida guardada no se toca).
fn close_previous(old: Running) {
    info!("se abre otro juego: se cierra «{}»", old.game.name);
    let (d, extra) = (old.dir.clone(), old.extra.clone());
    let pids = pids_of(d.as_deref(), &extra);
    let kill = move |pids: &[u32]| {
        // (solo los que siguen siendo del juego: el número de proceso se puede reutilizar)
        let still = pids_of(d.as_deref(), &extra);
        for pid in pids.iter().filter(|p| still.contains(p)) {
            unsafe {
                if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, *pid) {
                    let _ = TerminateProcess(h, 0);
                    let _ = CloseHandle(h);
                }
            }
        }
    };
    if old.game.id.starts_with("emu:") {
        kill(&pids);
        return;
    }
    for h in windows_of(&pids) {
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        kill(&pids);
    });
}

/// El overlay de la sesión local está abierto encima del juego (no se le quita el foco).
pub static OVERLAY_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// El juego en marcha al frente (si no lo está): las teclas inyectadas van a la ventana activa.
pub fn ensure_game_focus() {
    if OVERLAY_OPEN.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // (lo normal: ya está delante. Buscarlo recorre todos los procesos, y esto corre en el hilo que
    // atiende el teclado y los mandos)
    if game_window_cached().0.is_some_and(|h| h == unsafe { GetForegroundWindow() }) {
        return;
    }
    let wins = {
        let st = STATE.lock().unwrap();
        let Some(r) = st.running.as_ref() else { return };
        let (d, extra) = (r.dir.clone(), r.extra.clone());
        drop(st);
        windows_of(&pids_of(d.as_deref(), &extra))
    };
    // (si el juego se minimizó —pantalla completa exclusiva al perder el foco—, se restaura)
    if wins.is_empty() {
        if let Some(h) = minimized_game_window() {
            info!("el juego estaba minimizado: se restaura");
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(h, windows::Win32::UI::WindowsAndMessaging::SW_RESTORE);
                crate::win::inject::nudge_foreground();
                let _ = SetForegroundWindow(h);
            }
        }
        return;
    }
    let Some(&first) = wins.first() else { return };
    unsafe {
        let fg = GetForegroundWindow();
        if !wins.contains(&fg) {
            crate::win::inject::nudge_foreground();
            let _ = SetForegroundWindow(first);
        }
    }
}

/// Cierra el juego si lo abrió un PC1 (su sesión ha terminado).
pub fn close_remote() {
    let remote = STATE.lock().unwrap().running.as_ref().is_some_and(|r| r.remote);
    if remote {
        info!("la sesión ha terminado: se cierra el juego que abrió el otro PC");
        close();
    }
}

/// Cierra el juego en marcha: primero le pide cerrar; a los 10 s, lo fuerza.
pub fn close() {
    let mut st = STATE.lock().unwrap();
    let Some(r) = st.running.as_mut() else { return };
    if r.closing.is_none() {
        r.closing = Some(Instant::now());
        for h in windows_of(&pids_of(r.dir.as_deref(), &r.extra)) {
            unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(d) = &r.dir {
            // Emuladores: preguntan «¿seguro que quieres parar?» y no se cierran solos → al poco,
            // se cierra el proceso (la partida guardada del juego no se toca).
            if r.game.id.starts_with("emu:") {
                let d = d.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1500));
                    for pid in pids_in(&d) {
                        unsafe {
                            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                                let _ = TerminateProcess(h, 0);
                                let _ = CloseHandle(h);
                            }
                        }
                    }
                });
            }
        }
        let name = r.game.name.clone();
        set_status(&mut st, "cerrando", &name, "");
    }
}

/// Aviso para el PC1 (se le muestra como estado del juego).
pub fn notice(msg: &str) {
    let mut st = STATE.lock().unwrap();
    set_status(&mut st, "error", "", msg);
}

/// Juego para «jugando a…» del perfil: el abierto, si se está jugando de verdad (desde otro PC o
/// en primer plano hace menos de 5 min; minimizado o en segundo plano no cuenta).
pub fn presence() -> String {
    let st = STATE.lock().unwrap();
    let Some(r) = st.running.as_ref() else { return String::new() };
    let active = r.remote || r.last_fg.elapsed() < Duration::from_secs(5 * 60);
    if active && matches!(st.status.state.as_str(), "abriendo" | "jugando") {
        r.game.name.clone()
    } else {
        String::new()
    }
}

/// Estado actual del juego (sin vigilar).
pub fn status() -> GameStatus {
    STATE.lock().unwrap().status.clone()
}

/// Vigila el juego (llamar cada ~1 s). Devuelve el estado actual.
pub fn tick() -> GameStatus {
    let (dir, extra, before, look) = {
        // (buscarlo, sin el candado puesto: si toca mirar todos los juegos, tarda segundos)
        let idle = STATE.lock().unwrap().running.is_none();
        let front = if idle { foreground_game() } else { None };
        let mut st = STATE.lock().unwrap();
        if let Some(e) = front.filter(|_| st.running.is_none()) {
            adopt(&mut st, e);
        }
        let Some(r) = st.running.as_ref() else { return st.status.clone() };
        (r.dir.clone(), r.extra.clone(), r.before.clone(), !r.adopted && r.closing.is_none() && r.started.elapsed() < Duration::from_secs(20 * 60))
    };
    // (recorrer los procesos tarda 50-500 ms: sin el candado puesto, o `status()` esperaba y con
    // él el bucle de la sesión del PC2: los mandos y la imagen llegaban a tirones)
    let mut pids = pids_of(dir.as_deref(), &extra);
    let mut has_window = !windows_of(&pids).is_empty();
    // Sin ventana del juego todavía: ¿la del frente es el juego abierto desde otro sitio (EA app…)?
    let newcomer = if !has_window && look { foreground_newcomer(&before) } else { None };
    if let Some((pid, _)) = &newcomer {
        pids.push(*pid);
        has_window = true;
    }
    let fg = {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        }
        pid != 0 && pids.contains(&pid)
    };
    let mut st = STATE.lock().unwrap();
    let Some(r) = st.running.as_mut() else { return st.status.clone() };
    if r.dir != dir {
        return st.status.clone();
    }
    if fg {
        r.last_fg = Instant::now();
    }
    if let Some(n) = newcomer {
        info!("juego: {} se ha abierto desde fuera de su carpeta ({}): se sigue esa ventana", r.game.name, n.1);
        r.extra.push(n);
    }
    let name = r.game.name.clone();
    r.had_window |= has_window;
    // (si en 3 min no se le ve ventana —algunas no las encontramos—, se da por abierto igual)
    if has_window || (!pids.is_empty() && r.started.elapsed() > Duration::from_secs(180)) {
        r.shown = true;
    }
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
        // (solo con ventana: mientras haya solo un lanzador o un inicio de sesión, «abriendo»)
        if r.shown {
            set_status(&mut st, "jugando", &name, "");
        }
    } else if r.seen || r.closing.is_some() {
        // Sin procesos 5 s seguidos: cerrado (algunos juegos se relanzan a sí mismos).
        if r.gone_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(5) || r.closing.is_some() {
            crate::profile::add_playtime(&r.game.id, r.started.elapsed().as_secs().saturating_sub(5));
            st.running = None;
            set_status(&mut st, "cerrado", &name, "");
        } else if st.status.state == "jugando" {
            // (ya no hay ventana: los PC1 vuelven a su pantalla en vez de ver negro esos segundos;
            // si el juego se relanza a sí mismo, vuelve a «jugando»)
            set_status(&mut st, "cerrando", &name, "");
        }
    } else if let Some(h) = (r.started.elapsed() > Duration::from_secs(45)).then(steam_service_window).flatten() {
        // Steam pide reparar su servicio («Steam Client Service»): sin el dueño delante no se abre nunca.
        // Se cancela, se cierra ese aviso y se avisa a los dos.
        unsafe {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        warn!("juego: {name} no se abre: Steam pide reparar su servicio (Steam Client Service); se cancela");
        st.running = None;
        set_status(&mut st, "error", &name, "Steam pide reparar su servicio en el PC2 (Steam Client Service): su dueño tiene que aceptarlo allí. Se ha cancelado.");
        crate::win::tray::notify("Steam necesita tu permiso", &format!("Alguien intentó abrir «{name}» desde otro PC, pero Steam pide reparar su servicio (Steam Client Service). Abre Steam en este PC y acéptalo; se ha cancelado."));
    } else if r.started.elapsed() > Duration::from_secs(600) {
        st.running = None;
        set_status(&mut st, "error", &name, "no llegó a abrirse (¿pide algo en el launcher del PC2?)");
    }
    st.status.clone()
}

/// Juego abierto fuera de Puente (desde Steam, el escritorio…): si la ventana del frente es de un
/// juego de la biblioteca, se trata como abierto (así quien entre a la partida lo ve solo). Como
/// mucho cada 3 s; no se cierra al acabar la sesión (no lo abrió nadie desde otro PC).
fn foreground_game() -> Option<Entry> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut l = LAST.lock().unwrap();
        if l.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
            return None;
        }
        *l = Some(Instant::now());
    }
    let (hwnd, pid) = unsafe {
        let h = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        (h, pid)
    };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    if r.right - r.left < 640 || r.bottom - r.top < 400 {
        return None;
    }
    let exe = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return None };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        String::from_utf16_lossy(&buf[..n as usize]).to_lowercase()
    };
    let (_, all) = entries();
    let inside = |d: &Path| d.as_os_str().len() >= 10 && belongs(d, &exe);
    // (solo si es de un único juego: la carpeta de un emulador sirve para varios)
    let mut found = all.into_iter().filter(|e| e.dir.as_deref().is_some_and(inside));
    let (Some(e), None) = (found.next(), found.next()) else { return None };
    Some(e)
}

fn adopt(st: &mut State, e: Entry) {
    let name = e.game.name.clone();
    info!("juego: {name} estaba abierto fuera de Puente (se trata como abierto)");
    st.running = Some(Running { game: e.game, dir: e.dir, _vdisp: None, started: Instant::now(), seen: true, gone_since: None, closing: None, focused: true, remote: false, before: Vec::new(), before_wins: Vec::new(), extra: Vec::new(), shown: true, had_window: true, adopted: true, last_fg: Instant::now() });
    set_status(st, "jugando", &name, "");
}

/// Mientras el juego se abre (aún sin ventana suya): la ventana del frente si es de un lanzador
/// conocido y ha salido ahora (inicio de sesión, aviso…), para que quien tiene el teclado pueda
/// usarla. Nunca otra cosa: la ven todos los que están en la partida.
pub fn launcher_window() -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let front = unsafe { GetForegroundWindow() };
    let visible_before = {
        let st = STATE.lock().unwrap();
        let r = st.running.as_ref()?;
        if r.shown || r.closing.is_some() {
            return None;
        }
        r.before_wins.contains(&(front.0 as isize))
    };
    let (h, pid) = unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(front, Some(&mut pid));
        (front, pid)
    };
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    if r.right - r.left < 400 || r.bottom - r.top < 300 {
        return None;
    }
    let exe = unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))?
    };
    crate::library::shareable_launcher(&exe_file(&exe), visible_before).then_some(h)
}

/// El programa dueño de una ventana.
pub fn window_exe(h: HWND) -> Option<PathBuf> {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&buf[..n as usize]).into())
    }
}

/// Ventana principal del juego en marcha (para capturar su monitor).
pub fn game_window() -> Option<HWND> {
    windows_of(&running_pids()).first().copied()
}

/// El programa dueño de la ventana del juego (el que suele sonar; también minimizado, p. ej. con
/// el overlay abierto en pantalla completa exclusiva).
pub fn game_pid() -> Option<u32> {
    let h = game_window().or_else(minimized_game_window)?;
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    (pid != 0).then_some(pid)
}

/// La ventana del juego si está minimizada (los juegos en pantalla completa exclusiva se minimizan
/// al perder el foco, p. ej. al abrir el overlay).
pub fn minimized_game_window() -> Option<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    struct Ctx {
        pids: Vec<u32>,
        out: Option<HWND>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let ctx = &mut *(lp.0 as *mut Ctx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if ctx.pids.contains(&pid) && IsWindowVisible(hwnd).as_bool() && GetWindow(hwnd, GW_OWNER).is_err() && IsIconic(hwnd).as_bool() {
                ctx.out = Some(hwnd);
                return BOOL(0);
            }
            BOOL(1)
        }
    }
    let mut ctx = Ctx { pids: running_pids(), out: None };
    if ctx.pids.is_empty() {
        return None;
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.out
}

/// ¿El juego está minimizado (y no tiene otra ventana normal)?
/// La ventana del juego y si está minimizado, buscados en otro hilo cada 400 ms: buscarlos
/// recorre todos los procesos (50-150 ms) y, en el bucle de captura, eso daba tirones.
pub fn game_window_cached() -> (Option<HWND>, bool) {
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    static H: AtomicIsize = AtomicIsize::new(0);
    static MIN: AtomicBool = AtomicBool::new(false);
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("ventana del juego".into()).spawn(|| loop {
            let h = game_window();
            H.store(h.map(|h| h.0 as isize).unwrap_or(0), Ordering::Relaxed);
            MIN.store(h.is_none() && minimized_game_window().is_some(), Ordering::Relaxed);
            std::thread::sleep(std::time::Duration::from_millis(400));
        });
        // (la primera vez, sin esperar al hilo)
        let h = game_window();
        H.store(h.map(|h| h.0 as isize).unwrap_or(0), Ordering::Relaxed);
    });
    let h = H.load(Ordering::Relaxed);
    ((h != 0).then(|| HWND(h as *mut _)), MIN.load(Ordering::Relaxed))
}

pub fn game_minimized() -> bool {
    let (h, min) = game_window_cached();
    h.is_none() && min
}

/// ¿Está el juego en marcha en primer plano? (para remapear las teclas del dueño solo en el juego)
pub fn game_is_foreground() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
    }
    pid != 0 && running_pids().contains(&pid)
}

/// Rectángulo (x, y, ancho, alto) para el overlay de la sesión local: la ventana del juego o, si no
/// la hay, el monitor de la ventana en primer plano.
pub fn overlay_rect() -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    unsafe {
        // (se pregunta en cada fotograma: buscarla recorre todos los procesos)
        if let Some(h) = game_window_cached().0 {
            // (la zona de dentro del juego: con GetWindowRect entraban la barra de título y los bordes
            // invisibles de Windows, y el overlay y su foto quedaban desplazados)
            let mut r = RECT::default();
            let mut tl = windows::Win32::Foundation::POINT { x: 0, y: 0 };
            if windows::Win32::UI::WindowsAndMessaging::GetClientRect(h, &mut r).is_ok() && windows::Win32::Graphics::Gdi::ClientToScreen(h, &mut tl).as_bool() && r.right - r.left > 300 && r.bottom - r.top > 200 {
                return Some((tl.x, tl.y, r.right - r.left, r.bottom - r.top));
            }
        }
        let m = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(m, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            return Some((r.left, r.top, r.right - r.left, r.bottom - r.top));
        }
        None
    }
}

/// Juego de Steam abierto ahora con Steam Input sin desactivar: (appid, nombre). Steam Input se
/// apodera de los mandos virtuales de los invitados y puede esconder alguno o cambiarlos de orden.
/// (localconfig.vdf, "UseSteamControllerConfig": "0" = desactivado; se lee como mucho cada 30 s)
pub fn steam_input_game() -> Option<(String, String)> {
    static CACHE: Mutex<Option<(Instant, String, bool)>> = Mutex::new(None);
    let (appid, name) = {
        let st = STATE.lock().unwrap();
        let r = st.running.as_ref()?;
        (r.game.id.strip_prefix("steam:")?.to_string(), r.game.name.clone())
    };
    let mut c = CACHE.lock().unwrap();
    if let Some((t, a, on)) = c.as_ref() {
        if *a == appid && t.elapsed() < Duration::from_secs(30) {
            return on.then_some((appid, name));
        }
    }
    let on = (|| {
        let root = PathBuf::from(reg_str(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath")?.replace('/', "\\"));
        let acc = detected_accounts().0?.0.parse::<u64>().ok()?.checked_sub(76561197960265728)?;
        let text = std::fs::read_to_string(root.join("userdata").join(acc.to_string()).join("config").join("localconfig.vdf")).ok()?;
        Some(crate::library::steam_app_values(&text, "UseSteamControllerConfig").get(&appid).is_none_or(|v| v.trim() != "0"))
    })()
    .unwrap_or(false);
    *c = Some((Instant::now(), appid.clone(), on));
    on.then_some((appid, name))
}
