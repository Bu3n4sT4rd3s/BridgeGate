//! Emuladores: qué emuladores se conocen, cómo leer de su configuración las carpetas de juegos,
//! qué archivos son juegos para cada uno, cómo se abren y cómo poner un nombre limpio a la ROM.
//! (La búsqueda en disco está en win/library.rs; aquí solo la lógica, que se prueba en Linux.)

use std::path::{Path, PathBuf};

/// Familia de emulador (decide cómo leer su configuración y cómo abrir un juego).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Yuzu y derivados (Eden, Suyu, Citron, Sudachi…): qt-config.ini con `Paths\gamedirs\N\path`.
    YuzuLike,
    Ryujinx,
    Cemu,
    Dolphin,
    Pcsx2,
    DuckStation,
    Rpcs3,
    /// Citra y derivados (Azahar, Lime3DS).
    CitraLike,
    Ppsspp,
}

pub struct Emulator {
    pub name: &'static str,
    pub kind: Kind,
    /// Nombres de su ejecutable (minúsculas).
    pub exes: &'static [&'static str],
    /// Carpeta de su configuración en %APPDATA% (o Documentos), si la usa.
    pub appdata: &'static [&'static str],
    /// Extensiones de juego.
    pub exts: &'static [&'static str],
}

pub const EMULATORS: &[Emulator] = &[
    Emulator { name: "Eden", kind: Kind::YuzuLike, exes: &["eden.exe", "eden-qt.exe"], appdata: &["eden"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Yuzu", kind: Kind::YuzuLike, exes: &["yuzu.exe"], appdata: &["yuzu"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Suyu", kind: Kind::YuzuLike, exes: &["suyu.exe"], appdata: &["suyu"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Citron", kind: Kind::YuzuLike, exes: &["citron.exe"], appdata: &["citron"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Sudachi", kind: Kind::YuzuLike, exes: &["sudachi.exe"], appdata: &["sudachi"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Ryujinx", kind: Kind::Ryujinx, exes: &["ryujinx.exe", "ryujinx.ava.exe"], appdata: &["Ryujinx"], exts: &["nsp", "xci", "nro"] },
    Emulator { name: "Cemu", kind: Kind::Cemu, exes: &["cemu.exe"], appdata: &["Cemu"], exts: &["wud", "wux", "wua", "rpx"] },
    Emulator { name: "Dolphin", kind: Kind::Dolphin, exes: &["dolphin.exe"], appdata: &["Dolphin Emulator"], exts: &["iso", "gcm", "wbfs", "rvz", "ciso", "gcz", "wad", "wia"] },
    Emulator { name: "PCSX2", kind: Kind::Pcsx2, exes: &["pcsx2-qt.exe", "pcsx2.exe", "pcsx2-qtx64.exe", "pcsx2-qtx64-avx2.exe"], appdata: &["PCSX2"], exts: &["iso", "chd", "cso", "gz"] },
    Emulator { name: "DuckStation", kind: Kind::DuckStation, exes: &["duckstation-qt-x64-releaseltcg.exe", "duckstation-qt.exe", "duckstation.exe"], appdata: &["DuckStation"], exts: &["cue", "chd", "pbp", "m3u", "ecm"] },
    Emulator { name: "RPCS3", kind: Kind::Rpcs3, exes: &["rpcs3.exe"], appdata: &[], exts: &[] },
    Emulator { name: "Azahar", kind: Kind::CitraLike, exes: &["azahar.exe", "azahar-qt.exe"], appdata: &["Azahar"], exts: &["3ds", "cci", "cxi", "3dsx", "app"] },
    Emulator { name: "Lime3DS", kind: Kind::CitraLike, exes: &["lime3ds.exe", "lime3ds-gui.exe", "lime3ds-qt.exe"], appdata: &["Lime3DS"], exts: &["3ds", "cci", "cxi", "3dsx", "app"] },
    Emulator { name: "Citra", kind: Kind::CitraLike, exes: &["citra-qt.exe", "citra.exe"], appdata: &["Citra"], exts: &["3ds", "cci", "cxi", "3dsx", "app"] },
    Emulator { name: "PPSSPP", kind: Kind::Ppsspp, exes: &["ppssppwindows64.exe", "ppssppwindows.exe"], appdata: &[], exts: &["iso", "cso", "chd", "pbp"] },
];

/// El emulador de un ejecutable (por su nombre de archivo).
pub fn by_exe(exe: &Path) -> Option<&'static Emulator> {
    let f = exe.file_name()?.to_string_lossy().to_lowercase();
    EMULATORS.iter().find(|e| e.exes.contains(&f.as_str()))
}

/// Archivos de configuración donde mirar (según el emulador, junto al exe o en %APPDATA%/Documentos).
pub fn config_files(e: &Emulator, exe_dir: &Path, appdata: Option<&Path>, documents: Option<&Path>) -> Vec<PathBuf> {
    let mut v = Vec::new();
    let mut both = |rel: &str| {
        // portable (junto al exe) primero
        v.push(exe_dir.join("user").join(rel));
        v.push(exe_dir.join(rel));
        for base in [appdata, documents].into_iter().flatten() {
            for a in e.appdata {
                v.push(base.join(a).join(rel));
            }
        }
    };
    match e.kind {
        Kind::YuzuLike | Kind::CitraLike => both("config/qt-config.ini"),
        Kind::Ryujinx => both("Config.json"),
        Kind::Cemu => both("settings.xml"),
        Kind::Dolphin => both("Config/Dolphin.ini"),
        Kind::Pcsx2 => both("inis/PCSX2.ini"),
        Kind::DuckStation => both("settings.ini"),
        Kind::Rpcs3 => {
            v.push(exe_dir.join("config").join("games.yml"));
            v.push(exe_dir.join("games.yml"));
        }
        Kind::Ppsspp => {}
    }
    v
}

fn clean_path(p: &str) -> Option<PathBuf> {
    let p = p.trim().trim_matches('"').replace("\\\\", "\\");
    if p.is_empty() || !(p.contains(':') || p.starts_with('/') || p.starts_with('\\')) {
        return None;
    }
    Some(PathBuf::from(p))
}

/// Carpetas de juegos (y si hay que mirar dentro de subcarpetas) leídas de su configuración.
/// Para RPCS3, cada entrada es directamente la carpeta de un juego.
pub fn game_dirs(kind: Kind, text: &str) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    match kind {
        Kind::YuzuLike | Kind::CitraLike => {
            // Paths\gamedirs\1\path=C:/Juegos  (y Paths\gamedirs\1\deep_scan=true)
            let mut deep = std::collections::HashMap::new();
            for line in text.lines() {
                let l = line.trim();
                if let Some((k, v)) = l.split_once('=') {
                    let k = k.trim().replace('/', "\\");
                    if let Some(rest) = k.strip_prefix("Paths\\gamedirs\\") {
                        if let Some(n) = rest.strip_suffix("\\deep_scan") {
                            deep.insert(n.to_string(), v.trim() == "true");
                        }
                    }
                }
            }
            for line in text.lines() {
                let l = line.trim();
                if let Some((k, v)) = l.split_once('=') {
                    let k = k.trim().replace('/', "\\");
                    if let Some(n) = k.strip_prefix("Paths\\gamedirs\\").and_then(|r| r.strip_suffix("\\path")) {
                        if let Some(p) = clean_path(v) {
                            out.push((p, deep.get(n).copied().unwrap_or(false)));
                        }
                    }
                }
            }
        }
        Kind::Ryujinx => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
                for d in v["game_dirs"].as_array().into_iter().flatten() {
                    if let Some(p) = d.as_str().and_then(clean_path) {
                        out.push((p, true));
                    }
                }
            }
        }
        Kind::Cemu => {
            // <GamePaths><Entry>C:\Juegos\WiiU</Entry></GamePaths>
            if let Some(block) = text.split("<GamePaths>").nth(1).and_then(|b| b.split("</GamePaths>").next()) {
                for part in block.split("<Entry>").skip(1) {
                    if let Some(p) = part.split("</Entry>").next().and_then(clean_path) {
                        out.push((p, true));
                    }
                }
            }
        }
        Kind::Dolphin => {
            let mut recursive = false;
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == "RecursiveISOPaths" {
                        recursive = v.trim().eq_ignore_ascii_case("true");
                    }
                }
            }
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let k = k.trim();
                    if k.starts_with("ISOPath") && k != "ISOPaths" && k[7..].chars().all(|c| c.is_ascii_digit()) {
                        if let Some(p) = clean_path(v) {
                            out.push((p, recursive));
                        }
                    }
                }
            }
        }
        Kind::Pcsx2 | Kind::DuckStation => {
            // [GameList]  RecursivePaths = C:\a  /  Paths = C:\b
            let mut in_list = false;
            for line in text.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_list = l.eq_ignore_ascii_case("[GameList]");
                    continue;
                }
                if !in_list {
                    continue;
                }
                if let Some((k, v)) = l.split_once('=') {
                    let k = k.trim();
                    if k == "RecursivePaths" || k == "Paths" {
                        if let Some(p) = clean_path(v) {
                            out.push((p, k == "RecursivePaths"));
                        }
                    }
                }
            }
        }
        Kind::Rpcs3 => {
            // games.yml:  BLUS30443: C:/Juegos/PS3/Demons Souls/
            for line in text.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let k = k.trim();
                    if k.len() == 9 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
                        if let Some(p) = clean_path(v) {
                            out.push((p, false));
                        }
                    }
                }
            }
        }
        Kind::Ppsspp => {}
    }
    out
}

/// Argumentos para abrir `rom` directamente (a pantalla completa si el emulador lo permite).
pub fn launch_args(kind: Kind, rom: &Path) -> String {
    let r = format!("\"{}\"", rom.display());
    match kind {
        Kind::YuzuLike => format!("-f -g {r}"),
        Kind::Ryujinx => format!("{r} --fullscreen"),
        Kind::Cemu => format!("-f -g {r}"),
        Kind::Dolphin => format!("-b -e {r}"),
        Kind::Pcsx2 => format!("-fullscreen -batch -- {r}"),
        Kind::DuckStation => format!("-fullscreen -batch -- {r}"),
        Kind::Rpcs3 => format!("--no-gui {r}"),
        Kind::CitraLike => format!("-f {r}"),
        Kind::Ppsspp => format!("--fullscreen {r}"),
    }
}

/// ¿Es una actualización o un DLC de Switch (no se abre solo: no es un juego)? Por el ID del
/// título (los juegos base acaban en «000»; las actualizaciones en «800», los DLC en otra cosa)
/// o, si no lo lleva, por las palabras «update», «upd» o «dlc» en el nombre.
pub fn is_switch_extra(file: &str) -> bool {
    let l = file.to_lowercase();
    if !(l.ends_with(".nsp") || l.ends_with(".nsz") || l.ends_with(".xci") || l.ends_with(".xcz")) {
        return false;
    }
    let ids: Vec<&str> = l.split(|c: char| !c.is_ascii_hexdigit()).filter(|w| w.len() == 16 && w.starts_with("01")).collect();
    if let Some(id) = ids.first() {
        return !id.ends_with("000");
    }
    let stem = l.rsplit_once('.').map_or(l.as_str(), |(a, _)| a);
    stem.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "update" | "upd" | "dlc"))
}

/// «Mario Kart 8 Deluxe [0100152000022000][v0] (EU).nsp» → «Mario Kart 8 Deluxe».
pub fn clean_name(file: &str) -> String {
    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file.to_string());
    let mut out = String::new();
    let mut depth = 0i32;
    for c in stem.chars() {
        match c {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(if c == '_' { ' ' } else { c }),
            _ => {}
        }
    }
    // fuera las coletillas de los volcados: «Base», «NSP», «Update», «v1.2.0»…
    const JUNK: &[&str] = &["base", "nsp", "nsz", "xci", "xcz", "update", "upd", "dlc", "eshop", "switch", "game", "rom", "iso", "ntsc", "pal", "usa", "eur", "europe", "japan", "jpn", "multi", "en", "es"];
    let mut words: Vec<&str> = out.split_whitespace().collect();
    while let Some(w) = words.last() {
        let l = w.to_lowercase();
        let version = l.starts_with('v') && l[1..].chars().all(|c| c.is_ascii_digit() || c == '.') && l.len() > 1;
        if JUNK.contains(&l.as_str()) || version || l.chars().all(|c| c.is_ascii_digit() || c == '.') && l.contains('.') {
            words.pop();
        } else {
            break;
        }
    }
    let n = words.join(" ");
    let n = n.trim_matches(|c: char| c == '-' || c == '.' || c == ' ').to_string();
    if n.is_empty() { stem } else { n }
}

/// Plataforma de un emulador (para buscar su carátula) y su colección en libretro-thumbnails.
pub fn platform(emulator: &str) -> Option<(&'static str, &'static str)> {
    Some(match EMULATORS.iter().find(|e| e.name == emulator)?.kind {
        Kind::YuzuLike | Kind::Ryujinx => ("Nintendo Switch", "Nintendo_-_Nintendo_Switch"),
        Kind::Cemu => ("Wii U", "Nintendo_-_Wii_U"),
        Kind::Dolphin => ("GameCube Wii", "Nintendo_-_GameCube"),
        Kind::Pcsx2 => ("PlayStation 2", "Sony_-_PlayStation_2"),
        Kind::DuckStation => ("PlayStation", "Sony_-_PlayStation"),
        Kind::Rpcs3 => ("PlayStation 3", "Sony_-_PlayStation_3"),
        Kind::CitraLike => ("Nintendo 3DS", "Nintendo_-_Nintendo_3DS"),
        Kind::Ppsspp => ("PSP", "Sony_-_PlayStation_Portable"),
    })
}

/// Claves de consola del catálogo de carátulas del servidor ("switch:nombre").
pub fn catalog_tags(emulator: &str) -> &'static [&'static str] {
    match EMULATORS.iter().find(|e| e.name == emulator).map(|e| e.kind) {
        Some(Kind::YuzuLike | Kind::Ryujinx) => &["switch"],
        Some(Kind::Cemu) => &["wiiu"],
        Some(Kind::Dolphin) => &["gamecube", "wii"],
        Some(Kind::Pcsx2) => &["ps2"],
        Some(Kind::DuckStation) => &["ps1"],
        Some(Kind::Rpcs3) => &["ps3"],
        Some(Kind::CitraLike) => &["3ds"],
        Some(Kind::Ppsspp) => &["psp"],
        None => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuzu_like_dirs() {
        let ini = "[UI]\nPaths\\gamedirs\\1\\deep_scan=false\nPaths\\gamedirs\\1\\path=SDMC\nPaths\\gamedirs\\2\\deep_scan=true\nPaths\\gamedirs\\2\\path=C:/Juegos/Switch\nPaths\\gamedirs\\size=2\n";
        assert_eq!(game_dirs(Kind::YuzuLike, ini), vec![(PathBuf::from("C:/Juegos/Switch"), true)]);
    }

    #[test]
    fn other_configs() {
        assert_eq!(game_dirs(Kind::Ryujinx, r#"{"game_dirs":["D:\\Switch"]}"#), vec![(PathBuf::from("D:\\Switch"), true)]);
        assert_eq!(game_dirs(Kind::Cemu, "<content><GamePaths><Entry>E:\\WiiU</Entry></GamePaths></content>"), vec![(PathBuf::from("E:\\WiiU"), true)]);
        let dol = "[General]\nISOPaths = 1\nISOPath0 = F:\\GC\nRecursiveISOPaths = True\n";
        assert_eq!(game_dirs(Kind::Dolphin, dol), vec![(PathBuf::from("F:\\GC"), true)]);
        let ps2 = "[UI]\nX=1\n[GameList]\nRecursivePaths = G:\\PS2\nPaths = H:\\Sueltos\n";
        assert_eq!(game_dirs(Kind::Pcsx2, ps2), vec![(PathBuf::from("G:\\PS2"), true), (PathBuf::from("H:\\Sueltos"), false)]);
        assert_eq!(game_dirs(Kind::Rpcs3, "BLUS30443: C:/PS3/Demons Souls/\n"), vec![(PathBuf::from("C:/PS3/Demons Souls/"), false)]);
    }

    #[test]
    fn names_and_args() {
        assert_eq!(clean_name("Mario Kart 8 Deluxe [0100152000022000][v0] (EU).nsp"), "Mario Kart 8 Deluxe");
        assert_eq!(clean_name("The_Legend_of_Zelda.xci"), "The Legend of Zelda");
        assert_eq!(clean_name("Donkey Kong Country Returns Base NSP.nsp"), "Donkey Kong Country Returns");
        assert_eq!(clean_name("Super Mario Odyssey v1.3.0 Update.nsp"), "Super Mario Odyssey");
        assert_eq!(clean_name("Tetris 99.nsp"), "Tetris 99");
        assert!(is_switch_extra("Super Mario Party Jamboree update v[131072].nsp"));
        assert!(is_switch_extra("Mario Kart 8 Deluxe [0100152000022800][v1966080].nsp"));
        assert!(is_switch_extra("Mario Kart 8 Deluxe [0100152000023001][DLC].nsp"));
        assert!(!is_switch_extra("Mario Kart 8 Deluxe [0100152000022000][v0] (EU).nsp"));
        assert!(!is_switch_extra("Super Mario Party Jamboree.nsp"));
        assert!(!is_switch_extra("Updater Quest.iso"));
        assert_eq!(launch_args(Kind::YuzuLike, Path::new("C:/a b.nsp")), "-f -g \"C:/a b.nsp\"");
        assert!(by_exe(Path::new("C:/Emus/Eden/eden.exe")).is_some_and(|e| e.name == "Eden"));
    }
}
