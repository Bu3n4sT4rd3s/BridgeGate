//! Biblioteca de juegos (parte común a host y cliente): tipos, troceado de la lista para enviarla
//! por UDP, lectura de los ficheros VDF de Steam y la lista interna de juegos que no se pueden
//! abrir desde Puente (anti-cheat incompatible). Esa lista va como huellas, no como nombres.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Game {
    /// "steam:730", "epic:Fortnite", "gog:1207658924", "ubi:4", "custom:ab12…"
    pub id: String,
    pub name: String,
    /// Steam, Epic, GOG, Ubisoft, Personalizado
    pub source: String,
    /// Favorito del dueño.
    #[serde(default)]
    pub fav: bool,
    /// Segundos jugados y última vez (Unix), si se sabe.
    #[serde(default)]
    pub played: u64,
    #[serde(default)]
    pub last: u64,
    /// Juegos de emulador: los emuladores de este PC que pueden abrirlo (si hay más de uno, se
    /// elige en los ajustes del juego; `source` es el que se usa).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emus: Vec<String>,
}

/// Programas personales: nunca se toman por el juego que se está abriendo.
const USER_APPS: &[&str] = &[
    "telegram.exe", "whatsapp.exe", "whatsapp.root.exe", "signal.exe", "slack.exe", "teams.exe", "ms-teams.exe", "skype.exe", "zoom.exe", "messenger.exe",
    "discord.exe", "discordptb.exe", "discordcanary.exe", "teamspeak.exe", "ts3client_win64.exe", "spotify.exe", "vlc.exe", "obs64.exe",
    "outlook.exe", "olk.exe", "thunderbird.exe", "winword.exe", "excel.exe", "powerpnt.exe", "onenote.exe", "acrobat.exe", "acrord32.exe",
    "notepad.exe", "notepad++.exe", "code.exe", "windowsterminal.exe", "vivaldi.exe", "opera_gx.exe", "zen.exe", "librewolf.exe", "keepass.exe", "1password.exe", "bitwarden.exe",
];

/// ¿Es un programa del usuario y no el juego recién abierto? Los personales, y lo que se abre a
/// mano desde el escritorio, el menú Inicio o la barra de tareas (lo abre el Explorador).
pub fn is_user_app(exe: &str, parent: &str) -> bool {
    parent == "explorer.exe" || USER_APPS.contains(&exe)
}

/// Lanzadores en los que puede hacer falta iniciar sesión o aceptar algo para que el juego se abra.
const LAUNCHERS: &[&str] = &[
    "steam.exe", "steamwebhelper.exe", "eadesktop.exe", "ealauncher.exe", "origin.exe", "epicgameslauncher.exe", "epicwebhelper.exe",
    "battle.net.exe", "upc.exe", "ubisoftconnect.exe", "ubisoftgamelauncher.exe", "uplaywebcore.exe", "galaxyclient.exe", "galaxyclient helper.exe",
    "riotclientservices.exe", "riotclientux.exe", "riotclientuxrender.exe", "riot client.exe", "launcher.exe", "socialclubhelper.exe", "minecraftlauncher.exe", "xboxpcapp.exe",
];

/// Mientras un juego se abre, ¿se puede enseñar a los demás esta ventana del frente? Solo la de un
/// lanzador conocido y que no estuviera ya a la vista al abrir el juego: antes valía cualquiera, y
/// se veían los chats o el navegador del dueño hasta que salía el juego.
pub fn shareable_launcher(exe: &str, visible_before: bool) -> bool {
    !visible_before && LAUNCHERS.contains(&exe)
}

/// Orden de la biblioteca: favoritos primero y luego por nombre, recientes o más jugados.
pub fn sort_games(games: &mut [Game], by: u8) {
    games.sort_by(|a, b| {
        b.fav.cmp(&a.fav).then_with(|| match by {
            1 => b.last.cmp(&a.last),
            2 => b.played.cmp(&a.played),
            _ => std::cmp::Ordering::Equal,
        })
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// Estado del juego en el PC2 (host → cliente).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GameStatus {
    /// "ninguno", "abriendo", "jugando", "cerrando", "cerrado", "bloqueado", "error"
    pub state: String,
    pub name: String,
    #[serde(default)]
    pub msg: String,
    /// Por qué no se ve el escritorio aunque el PC1 lo pida (vacío = se ve o no lo pide).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub desk: String,
}

pub mod action {
    pub const LAUNCH: u8 = 1;
    pub const CLOSE: u8 = 2;
    /// Ocultar un juego de la biblioteca (no es un juego / no interesa).
    pub const HIDE: u8 = 3;
}

/// Lo que cabe en un paquete de biblioteca (con margen sobre net::MAX_PAYLOAD).
const CHUNK: usize = 1000;

/// Trocea la lista: cada trozo = [versión u32][índice u16][total u16][datos].
pub fn split(games: &[Game], version: u32) -> Vec<Vec<u8>> {
    let json = serde_json::to_vec(games).unwrap_or_default();
    let parts: Vec<&[u8]> = if json.is_empty() { vec![&[][..]] } else { json.chunks(CHUNK).collect() };
    let total = parts.len() as u16;
    parts
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let mut p = Vec::with_capacity(8 + d.len());
            p.extend_from_slice(&version.to_le_bytes());
            p.extend_from_slice(&(i as u16).to_le_bytes());
            p.extend_from_slice(&total.to_le_bytes());
            p.extend_from_slice(d);
            p
        })
        .collect()
}

/// Recompone la lista a partir de los trozos (en cualquier orden, con repetidos).
#[derive(Default)]
pub struct Assembler {
    version: u32,
    parts: Vec<Option<Vec<u8>>>,
    pub done: Option<(u32, Vec<Game>)>,
}

impl Assembler {
    /// Devuelve la lista nueva cuando se completa una versión distinta de la última.
    pub fn push(&mut self, p: &[u8]) -> Option<Vec<Game>> {
        if p.len() < 8 {
            return None;
        }
        let version = u32::from_le_bytes(p[0..4].try_into().ok()?);
        let idx = u16::from_le_bytes(p[4..6].try_into().ok()?) as usize;
        let total = u16::from_le_bytes(p[6..8].try_into().ok()?) as usize;
        if total == 0 || idx >= total || total > 512 {
            return None;
        }
        if self.done.as_ref().is_some_and(|(v, _)| *v == version) {
            return None;
        }
        if version != self.version || self.parts.len() != total {
            self.version = version;
            self.parts = vec![None; total];
        }
        self.parts[idx] = Some(p[8..].to_vec());
        if self.parts.iter().all(|x| x.is_some()) {
            let json: Vec<u8> = self.parts.iter().flatten().flatten().copied().collect();
            let games: Vec<Game> = serde_json::from_slice(&json).ok()?;
            self.done = Some((version, games.clone()));
            self.parts.clear();
            return Some(games);
        }
        None
    }

    pub fn complete(&self) -> bool {
        self.done.is_some()
    }
}

/// (XP) Cuentas de Steam de `config/loginusers.vdf`: (SteamID64, nombre, ¿la más reciente?).
pub fn steam_login_users(text: &str) -> Vec<(String, String, bool)> {
    // tokens: Some(texto) o None (llave)
    let mut tokens: Vec<Option<String>> = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                for c in chars.by_ref() {
                    if c == '"' {
                        break;
                    }
                    s.push(c);
                }
                tokens.push(Some(s));
            }
            '{' | '}' => tokens.push(None),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        if let (Some(id), None) = (&tokens[i], &tokens[i + 1]) {
            if id.len() == 17 && id.bytes().all(|b| b.is_ascii_digit()) {
                let (mut name, mut recent) = (String::new(), false);
                let mut j = i + 2;
                while j + 1 < tokens.len() {
                    match (&tokens[j], &tokens[j + 1]) {
                        (None, _) => break,
                        (Some(k), Some(v)) => {
                            if k.eq_ignore_ascii_case("PersonaName") {
                                name = v.clone();
                            } else if k.eq_ignore_ascii_case("MostRecent") {
                                recent = v == "1";
                            }
                            j += 2;
                        }
                        _ => j += 1,
                    }
                }
                out.push((id.clone(), name, recent));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// Minutos jugados por juego según el localconfig.vdf de Steam (sección «apps»: "Playtime"):
/// sirve aunque el perfil de Steam tenga las horas en privado. appid → minutos.
pub fn steam_local_playtime(text: &str) -> std::collections::BTreeMap<String, u64> {
    steam_app_values(text, "Playtime").into_iter().filter_map(|(k, v)| v.trim().parse::<u64>().ok().filter(|m| *m > 0).map(|m| (k, m))).collect()
}

/// Valor de `key` de cada juego en la sección «apps» del localconfig.vdf de Steam: appid → valor
/// (p. ej. "UseSteamControllerConfig": "0" = Steam Input desactivado en ese juego).
pub fn steam_app_values(text: &str, key_name: &str) -> std::collections::BTreeMap<String, String> {
    let mut out: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    // pila de claves abiertas; la última clave suelta espera su valor o su llave
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut tok = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                tok.push(n);
                            }
                        }
                        '"' => break,
                        c => tok.push(c),
                    }
                }
                match pending.take() {
                    None => pending = Some(tok),
                    Some(key) => {
                        let n = stack.len();
                        if key.eq_ignore_ascii_case(key_name) && n >= 2 && stack[n - 2].eq_ignore_ascii_case("apps") && stack[n - 1].bytes().all(|b| b.is_ascii_digit()) {
                            // (si sale repetido —varias secciones «apps»—, para las horas vale el mayor)
                            let e = out.entry(stack[n - 1].clone()).or_default();
                            if e.is_empty() || tok.trim().parse::<u64>().ok() > e.trim().parse::<u64>().ok() {
                                *e = tok;
                            }
                        }
                    }
                }
            }
            '{' => stack.push(pending.take().unwrap_or_default()),
            '}' => {
                pending = None;
                stack.pop();
            }
            _ => {}
        }
    }
    out
}

/// Pares "clave" "valor" de un fichero VDF/ACF de Steam (sin anidar; basta para lo que se lee).
pub fn vdf_pairs(text: &str) -> Vec<(String, String)> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                s.push(n);
                            }
                        }
                        '"' => break,
                        c => s.push(c),
                    }
                }
                tokens.push(Some(s));
            }
            '{' | '}' => tokens.push(None),
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < tokens.len() {
        match (&tokens[i], &tokens[i + 1]) {
            (Some(k), Some(v)) => {
                out.push((k.to_ascii_lowercase(), v.clone()));
                i += 2;
            }
            _ => i += 1,
        }
    }
    out
}

/// ¿Es un "juego" de Steam que en realidad es una herramienta?
pub fn steam_is_tool(appid: &str, name: &str) -> bool {
    const TOOLS: [&str; 7] = ["redistributable", "steamworks", "proton", "steam linux runtime", "steamvr", "dedicated server", "sdk"];
    let n = name.to_ascii_lowercase();
    appid == "228980" || TOOLS.iter().any(|t| n.contains(t)) || is_not_a_game(name)
}

/// Programas que se cuelan por parecer juegos (launchers, herramientas, utilidades).
pub fn is_not_a_game(name: &str) -> bool {
    const WORDS: &[&str] = &[
        "launcher", "update", "actualización", "actualizacion", "online services", "overwolf", "terabox", "hoyoplay", "installer", "setup", "helper", "service",
        "redistributable", "driver", "wallpaper engine", "crosshair", "eye tracker", "lossless scaling", "soundpad", "vtube studio", "obs studio", "voicemod",
        "benchmark", "3dmark", "furmark", "msi afterburner", "rivatuner", "discord", "spotify", "browser", "anti-cheat", "anticheat", "easyanticheat", "battleye",
        "uninstall", "crash", "reporter", "overlay", "companion", "game bar", "operating system", "microsoft windows", "dnspy", "ilspy", "cheat engine",
        "visual studio", "unity hub", "unreal editor", "blender", "steamcmd", "eoshost", "eoshust", "epic online", "java", "python", "nvidia", "geforce", "radeon",
        "razer", "logitech", "corsair", "realtek", "7-zip", "winrar", "teamviewer", "anydesk", "eos host", "il2cpp", "dumper", "mumuplayer", "bluestacks", "ldplayer", "noxplayer", "nueva carpeta", "new folder", "(tm) client", "riot client", "ubisoft connect", "ea app", "gog galaxy", "playnite", "retroarch", "modloader", "mod manager", "vortex", "r2modman", "thunderstore", "curseforge", "prism launcher", "tlauncher", "sklauncher", "trainer", "wemod", "fling", "unitycrashhandler", "cefsharp", "webhelper",
    ];
    /// Nombres que no dicen nada (carpetas de versión, binarios…).
    const BARE: [&str; 12] = ["live", "game", "client", "bin", "app", "main", "start", "run", "play", "default", "win64", "shipping"];
    let n = name.to_lowercase();
    let t = n.trim();
    // (también sin espacios: «EOS Host» = «eoshost»)
    let compact: String = n.chars().filter(|c| c.is_alphanumeric()).collect();
    t.chars().count() < 2 || BARE.contains(&t) || WORDS.iter().any(|w| n.contains(w) || (w.len() >= 5 && compact.contains(&w.chars().filter(|c| c.is_alphanumeric()).collect::<String>())))
}

fn digest(s: &str) -> [u8; 8] {
    let h = Sha256::digest(format!("puente-ac:{}", s.to_ascii_lowercase()).as_bytes());
    h[..8].try_into().unwrap()
}

/// Huellas de juegos con anti-cheat que no tolera el juego remoto (entrada inyectada, mandos
/// virtuales, drivers): por ID de launcher ("steam:N") o por nombre de archivo en su carpeta.
const BLOCKED: &[[u8; 8]] = &include!("library_blocked.in");

/// ¿Está bloqueado este juego? `id` del launcher y nombres de archivo de su carpeta.
pub fn is_blocked<'a>(id: &str, files: impl IntoIterator<Item = &'a str>) -> bool {
    if BLOCKED.contains(&digest(id)) {
        return true;
    }
    files.into_iter().any(|f| BLOCKED.contains(&digest(f)))
}

// ---------------------------------------------------------------- ayudas para detectar juegos

/// Valor de un atributo XML (`<tag ... attr="valor"`), sin entidades complejas.
pub fn xml_attr(text: &str, tag: &str, attr: &str) -> Option<String> {
    let open = format!("<{tag}");
    let key = format!(" {attr}=\"");
    let mut from = 0;
    while let Some(pos) = text[from..].find(&open) {
        let start = from + pos;
        from = start + open.len();
        // la etiqueta exacta (no <ExecutableList al buscar <Executable)
        if !text[from..].starts_with([' ', '\t', '\r', '\n', '/', '>']) {
            continue;
        }
        let rest = &text[start..];
        let el = &rest[..rest.find('>')?];
        if let Some(i) = el.find(&key) {
            let v = &el[i + key.len()..];
            return Some(v[..v.find('"')?].replace("&amp;", "&").replace("&apos;", "'"));
        }
    }
    None
}

/// Huella del editor de un paquete de la Microsoft Store (la parte "_8wekyb3d8bbwe" del nombre).
pub fn publisher_id(publisher: &str) -> String {
    const ALPHA: &[u8] = b"0123456789abcdefghjkmnpqrstvwxyz";
    let utf16: Vec<u8> = publisher.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    let h = Sha256::digest(&utf16);
    let bits = u64::from_be_bytes(h[..8].try_into().unwrap()) as u128;
    let bits = bits << 1; // 65 bits = 13 grupos de 5
    (0..13).map(|i| ALPHA[((bits >> (60 - 5 * i)) & 31) as usize] as char).collect()
}

/// Archivos que delatan un juego (motores y SDK de juegos).
pub const GAME_MARKERS: [&str; 24] = [
    "unityplayer.dll",
    "gameassembly.dll",
    "steam_api.dll",
    "steam_api64.dll",
    "eossdk-win64-shipping.dll",
    "galaxy.dll",
    "galaxy64.dll",
    "bink2w64.dll",
    "binkw64.dll",
    "binkw32.dll",
    "fmod.dll",
    "fmod64.dll",
    "fmodstudio.dll",
    "fmodex64.dll",
    "data.win",
    "physx3_x64.dll",
    "physxloader.dll",
    "xinput1_3.dll",
    "xinput9_1_0.dll",
    "sdl2.dll",
    "openal32.dll",
    "d3dx9_43.dll",
    "nvphysx.dll",
    "mono-2.0-bdwgc.dll",
];

/// Extensiones de archivo que delatan un juego (Godot, RPG Maker).
pub const GAME_EXTS: [&str; 4] = [".pck", ".rgssad", ".rgss2a", ".rgss3a"];

/// Carpetas "genéricas" dentro de un juego (para subir hasta su carpeta principal desde el exe).
pub fn generic_folder(name: &str) -> bool {
    let n = name.to_lowercase();
    // carpetas de versión: version-5a21…, app-1.2.3, 1.0.4
    if n.starts_with("version-") || n.starts_with("app-") || (!n.is_empty() && n.chars().all(|c| c.is_ascii_digit() || c == '.')) {
        return true;
    }
    matches!(
        name.to_lowercase().as_str(),
        "bin" | "bin64" | "bin32" | "x64" | "x86" | "win64" | "win32" | "binaries" | "retail" | "release" | "shipping" | "game" | "system" | "exe" | "windows" | "wingdk" | "versions" | "live" | "current" | "app"
    )
}

/// Elige el ejecutable principal de un juego: `exes` = (ruta relativa con '\\', tamaño).
pub fn choose_exe(exes: &[(String, u64)], name: &str) -> Option<String> {
    const BAD: [&str; 22] = [
        "unins", "setup", "install", "crash", "report", "redist", "vcredist", "dxsetup", "directx", "dotnet", "update", "patch", "helper", "config",
        "server", "editor", "benchmark", "uninst", "cleanup", "touchup", "prereq", "eac",
    ];
    let norm = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let want = norm(name);
    let ok: Vec<&(String, u64)> = exes
        .iter()
        .filter(|(p, _)| {
            let f = p.rsplit('\\').next().unwrap_or(p).to_lowercase();
            f.ends_with(".exe") && !BAD.iter().any(|b| f.contains(b)) && f != "unitycrashhandler64.exe"
        })
        .collect();
    let depth = |p: &str| p.matches('\\').count();
    let stem = |p: &str| norm(p.rsplit('\\').next().unwrap_or(p).trim_end_matches(".exe").trim_end_matches(".EXE"));
    // 1) el que se llama como el juego, lo menos profundo posible
    if let Some(e) = ok.iter().filter(|(p, _)| !want.is_empty() && (stem(p) == want || stem(p).starts_with(&want) || want.starts_with(&stem(p)) && stem(p).len() >= 4)).min_by_key(|(p, _)| depth(p)) {
        return Some(e.0.clone());
    }
    // 2) el más grande de la carpeta menos profunda
    let min_depth = ok.iter().map(|(p, _)| depth(p)).min()?;
    ok.iter().filter(|(p, _)| depth(p) == min_depth).max_by_key(|(_, s)| *s).map(|e| e.0.clone())
}

/// ¿Carpeta de juegos? (dentro, cualquier subcarpeta con un .exe se trata como juego).
pub fn is_games_folder(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "juegos" | "games" | "my games" | "jocs" | "jeux" | "spiele" | "giochi" | "jogos" | "videojuegos")
}

/// Nombre de carpeta presentable: sin coletillas de versión/compilación ("Juego_b20853985_Grupo").
pub fn clean_folder_name(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut cut = chars.len();
    for i in 0..chars.len() {
        if matches!(chars[i], ' ' | '_' | '-' | '.') && i + 1 < chars.len() && matches!(chars[i + 1], 'b' | 'B' | 'v' | 'V') {
            let digits = chars[i + 2..].iter().take_while(|c| c.is_ascii_digit()).count();
            if digits >= 5 {
                cut = i;
                break;
            }
        }
    }
    let t: String = chars[..cut].iter().collect::<String>().replace('_', " ");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { s.to_string() } else { t }
}

/// Código de lanzamiento de Battle.net a partir del `--uid=` de su desinstalador.
pub fn battlenet_code(uid: &str) -> Option<&'static str> {
    Some(match uid.to_lowercase().as_str() {
        "prometheus" => "Pro",
        "wow" => "WoW",
        "wow_classic" | "wowclassic" => "WoWC",
        "diablo3" => "D3",
        "fenris" => "Fen",
        "hs_beta" => "WTCG",
        "heroes" => "Hero",
        "s2" => "S2",
        "s1" => "S1",
        "osi" => "OSI",
        "w3" => "W3",
        "rtro" => "RTRO",
        "wlby" => "WLBY",
        "anbs" => "ANBS",
        "lazarus" => "LAZR",
        "zeus" => "ZEUS",
        "odin" => "ODIN",
        "viper" => "VIPR",
        "auks" => "AUKS",
        "fore" => "FORE",
        "aqua" => "AQUA",
        "gryphon" => "GRY",
        _ => return None,
    })
}

/// Valor de una opción `--clave=valor` (o `-clave valor`) dentro de una línea de órdenes.
pub fn arg_value(cmd: &str, key: &str) -> Option<String> {
    let lower = cmd.to_lowercase();
    let k = key.to_lowercase();
    if let Some(i) = lower.find(&format!("{k}=")) {
        let v = &cmd[i + k.len() + 1..];
        let v = v.trim_start_matches('"');
        let end = v.find(['"', ' ']).unwrap_or(v.len());
        return Some(v[..end].to_string()).filter(|s| !s.is_empty());
    }
    if let Some(i) = lower.find(&format!("{k} ")) {
        let v = cmd[i + k.len() + 1..].trim_start().trim_start_matches('"');
        let end = v.find(['"', ' ']).unwrap_or(v.len());
        return Some(v[..end].to_string()).filter(|s| !s.is_empty());
    }
    None
}

// ---------------------------------------------------------------- carátulas

/// Trocea un archivo (carátula) para un juego: [len id u8][id][índice u16][total u16][datos].
/// Sin datos → un único trozo con total = 0 ("no hay carátula").
pub fn split_blob(id: &str, data: &[u8]) -> Vec<Vec<u8>> {
    let idb = &id.as_bytes()[..id.len().min(200)];
    let head = |i: u16, total: u16| {
        let mut p = vec![idb.len() as u8];
        p.extend_from_slice(idb);
        p.extend_from_slice(&i.to_le_bytes());
        p.extend_from_slice(&total.to_le_bytes());
        p
    };
    if data.is_empty() {
        return vec![head(0, 0)];
    }
    let chunk = CHUNK - idb.len();
    let parts: Vec<&[u8]> = data.chunks(chunk).collect();
    parts
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let mut p = head(i as u16, parts.len() as u16);
            p.extend_from_slice(d);
            p
        })
        .collect()
}

/// Recompone carátulas de varios juegos a la vez.
pub struct BlobAssembler {
    parts: std::collections::HashMap<String, Vec<Option<Vec<u8>>>>,
    /// Por orden de llegada: al pasar de `max` a medias, se olvida el más antiguo.
    order: std::collections::VecDeque<String>,
    max: usize,
}

impl Default for BlobAssembler {
    fn default() -> Self {
        Self::limited(32)
    }
}

pub enum Blob {
    Done(String, Vec<u8>),
    Missing(String),
}

impl BlobAssembler {
    /// Con `max` archivos a medias como mucho.
    pub fn limited(max: usize) -> Self {
        Self { parts: Default::default(), order: Default::default(), max }
    }

    fn forget(&mut self, id: &str) -> Option<Vec<Option<Vec<u8>>>> {
        self.order.retain(|o| o != id);
        self.parts.remove(id)
    }

    pub fn push(&mut self, p: &[u8]) -> Option<Blob> {
        let n = *p.first()? as usize;
        if p.len() < 1 + n + 4 {
            return None;
        }
        let id = String::from_utf8_lossy(&p[1..1 + n]).into_owned();
        let idx = u16::from_le_bytes([p[1 + n], p[2 + n]]) as usize;
        let total = u16::from_le_bytes([p[3 + n], p[4 + n]]) as usize;
        if total == 0 {
            self.forget(&id);
            return Some(Blob::Missing(id));
        }
        if idx >= total || total > 2000 {
            return None;
        }
        if !self.parts.contains_key(&id) {
            while self.parts.len() >= self.max {
                let Some(old) = self.order.pop_front() else { break };
                self.parts.remove(&old);
            }
            self.order.push_back(id.clone());
        }
        let v = self.parts.entry(id.clone()).or_insert_with(|| vec![None; total]);
        if v.len() != total {
            *v = vec![None; total];
        }
        v[idx] = Some(p[5 + n..].to_vec());
        if v.iter().all(|x| x.is_some()) {
            let data: Vec<u8> = self.forget(&id)?.into_iter().flatten().flatten().collect();
            return Some(Blob::Done(id, data));
        }
        None
    }
}

/// Portapapeles compartido por UDP: cada texto se manda 3 veces (por si se pierde algún trozo) con su
/// propio número, para que el otro lado ponga cada uno una sola vez y no mezcle dos.
pub struct ClipSync {
    asm: BlobAssembler,
    last_id: String,
    out: Vec<Vec<u8>>,
    left: u8,
    at: std::time::Instant,
}

impl Default for ClipSync {
    fn default() -> Self {
        Self { asm: BlobAssembler::limited(2), last_id: String::new(), out: Vec::new(), left: 0, at: std::time::Instant::now() }
    }
}

impl ClipSync {
    /// Texto copiado aquí: se manda en las próximas llamadas a `due`.
    pub fn send(&mut self, text: &str, now: std::time::Instant) {
        self.out = split_blob(&format!("c{:08x}", rand::random::<u32>()), text.as_bytes());
        (self.left, self.at) = (3, now);
    }

    /// Paquetes que toca mandar ahora.
    pub fn due(&mut self, now: std::time::Instant) -> &[Vec<u8>] {
        if self.left == 0 || now < self.at {
            return &[];
        }
        self.left -= 1;
        self.at = now + std::time::Duration::from_millis(if self.left == 2 { 400 } else { 1200 });
        &self.out
    }

    /// Trozo recibido; el texto, cuando está completo y es nuevo.
    pub fn recv(&mut self, p: &[u8]) -> Option<String> {
        let Some(Blob::Done(id, d)) = self.asm.push(p) else { return None };
        // (una versión anterior manda siempre «c», sin número ni repeticiones)
        if id != "c" && id == self.last_id {
            return None;
        }
        self.last_id = id;
        self.left = 0; // lo del otro PC es más nuevo: no seguir repitiendo lo mío
        Some(String::from_utf8_lossy(&d).into_owned())
    }
}

/// Lo que hay que recordar del portapapeles de este PC para compartirlo. Si otro programa lo tiene
/// ocupado, se vuelve a intentar: antes el texto se daba por leído (o por puesto) y se perdía.
pub struct ClipState {
    seq: u32,
    /// Último texto que pasó por aquí (copiado aquí o llegado del otro PC): no se reenvía.
    last: String,
    /// Texto del otro PC que aún no se ha podido poner, y cuántas veces se ha intentado.
    pending: Option<(String, u8)>,
    at: std::time::Instant,
}

impl ClipState {
    pub fn new(seq: u32) -> Self {
        Self { seq, last: String::new(), pending: None, at: std::time::Instant::now() }
    }

    /// Cada medio segundo: texto nuevo copiado aquí, para mandarlo.
    pub fn poll(&mut self, now: std::time::Instant, seq: impl Fn() -> u32, read: impl Fn() -> Result<Option<String>, ()>, write: impl Fn(&str) -> bool) -> Option<String> {
        if now.saturating_duration_since(self.at) < std::time::Duration::from_millis(500) {
            return None;
        }
        self.at = now;
        if let Some((t, n)) = self.pending.take() {
            if write(&t) {
                (self.seq, self.last) = (seq(), t);
            } else if n < 20 {
                self.pending = Some((t, n + 1));
            } else {
                tracing::warn!("portapapeles: otro programa lo tiene ocupado; el texto del otro PC no se ha podido poner");
            }
            return None;
        }
        let s = seq();
        if s == self.seq {
            return None;
        }
        let t = read().ok()?; // (ocupado: en la próxima vuelta)
        self.seq = s;
        let t = t.filter(|t| *t != self.last && t.len() <= 100_000)?;
        tracing::info!("portapapeles: se manda lo copiado aquí ({} bytes)", t.len()); // (nunca el texto)
        self.last = t.clone();
        Some(t)
    }

    /// Texto copiado en el otro PC: aquí también.
    pub fn receive(&mut self, t: String, seq: impl Fn() -> u32, write: impl Fn(&str) -> bool) {
        if t == self.last {
            self.pending = None;
        } else if write(&t) {
            tracing::info!("portapapeles: puesto lo del otro PC ({} bytes)", t.len());
            (self.seq, self.last, self.pending) = (seq(), t, None);
        } else {
            tracing::info!("portapapeles: ocupado por otro programa; se reintenta");
            self.pending = Some((t, 0));
        }
    }
}

/// Teclas y botones del ratón que un PC1 tiene pulsados en este PC: si se va, se corta la red o
/// pierde el teclado, se sueltan.
#[derive(Default)]
pub struct Held {
    keys: std::collections::BTreeSet<u16>,
    buttons: std::collections::BTreeSet<u8>,
}

impl Held {
    pub fn seen(&mut self, e: &crate::net::InputEvent) {
        use crate::net::InputEvent::*;
        match *e {
            Key { scancode, down: true } => drop(self.keys.insert(scancode)),
            Key { scancode, down: false } => drop(self.keys.remove(&scancode)),
            MouseButton { button, down: true } => drop(self.buttons.insert(button)),
            MouseButton { button, down: false } => drop(self.buttons.remove(&button)),
            _ => {}
        }
    }

    pub fn has_key(&self, scancode: u16) -> bool {
        self.keys.contains(&scancode)
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }

    /// Lo que hay que inyectar para soltarlo todo.
    pub fn release(&mut self) -> Vec<crate::net::InputEvent> {
        use crate::net::InputEvent::*;
        let k = std::mem::take(&mut self.keys).into_iter().map(|scancode| Key { scancode, down: false });
        k.chain(std::mem::take(&mut self.buttons).into_iter().map(|button| MouseButton { button, down: false })).collect()
    }
}

/// Estado compartido entre la ventana de Puente (UI) y la sesión de juego.
#[derive(Default)]
pub struct LibShared {
    pub games: Vec<Game>,
    pub status: GameStatus,
    /// Carátulas ya recibidas (JPEG/PNG) por id de juego; None = no hay.
    pub covers: std::collections::HashMap<String, Option<Vec<u8>>>,
    /// La sesión de juego sigue abierta.
    pub running: bool,
    /// La UI pide terminar la sesión.
    pub quit: bool,
    /// «Conectar ya» durante la cuenta atrás de antes de conectar.
    pub go_now: bool,
    /// La UI pide ver la ventana de vídeo aunque no haya juego (permiso de escritorio).
    pub show_video: bool,
    /// Portapapeles compartido activado en este PC.
    pub clipboard: bool,
    /// Estado del envío de archivo en curso.
    pub file_status: String,
    /// La conexión se perdió (no la cerró nadie): se puede reconectar sola.
    pub lost: bool,
    /// El otro PC está bloqueado (atiende el servicio): al abrir un juego se desbloquea.
    pub locked: bool,
    /// En el otro PC Puente estaba cerrado: atiende su vigía mientras se abre (unos segundos).
    pub vigia: bool,
    /// El otro PC cerró para dar paso a su Puente recién abierto: reconectar con paciencia.
    pub handover: bool,
    /// El otro PC terminó la sesión (su dueño, el horario, te echaron…): hay resumen de la sesión.
    pub host_ended: bool,
    /// Partida compartida: quién está jugando (si el PC2 lo manda).
    pub room: Option<crate::room::RoomView>,
    /// Peticiones para unirse que debo aprobar (soy el admin): (id, «usuario · PC»).
    pub join_asks: Vec<(u32, String, std::time::Instant)>,
    /// Código de partida creado (para enseñarlo y pasarlo).
    pub room_code: Option<String>,
    /// Chat de la partida: (número, de quién, texto).
    pub chat: Vec<(u64, String, String)>,
    /// Mensajes sin leer (se pone a 0 al verlos).
    pub chat_unread: usize,
    /// Quién está hablando (id → último paquete de voz).
    pub speaking: std::collections::HashMap<u32, std::time::Instant>,
    /// Jugadores silenciados solo para mí.
    pub muted_local: std::collections::HashSet<u32>,
    /// Monitores del PC2 («1920x1080», …) para elegir cuál ver con el escritorio.
    pub monitors: Vec<String>,
    /// Paquetes de voz recibidos por jugador (para la autoprueba).
    pub voice_rx: std::collections::HashMap<u32, u64>,
    /// Aviso del PC2 para enseñar (p. ej. «solo el admin puede…»).
    pub notice: Option<(String, std::time::Instant)>,
    /// Por qué terminó (error) si terminó mal.
    pub error: Option<String>,
}

pub type Shared = std::sync::Arc<std::sync::Mutex<LibShared>>;

/// Canal de la UI hacia la sesión: órdenes y estado compartido.
pub struct UiLink {
    pub cmds: std::sync::mpsc::Receiver<Cmd>,
    pub shared: Shared,
}

/// Modo "solo el juego": teclas que sacarían al escritorio (Windows, Alt+Tab, Alt/Ctrl+Esc,
/// Ctrl+Alt+Supr) no llegan al PC2.
#[derive(Default)]
pub struct GameOnlyFilter {
    /// (izquierda, derecha): soltar una no suelta la otra.
    alt: [bool; 2],
    ctrl: [bool; 2],
}

/// Lo único que Windows mira de un código de tecla: con otros bits puestos pasaría por delante
/// del filtro siendo la misma tecla.
pub const SCANCODE_MASK: u16 = 0x1FF;

impl GameOnlyFilter {
    pub fn allow_key(&mut self, scancode: u16, down: bool) -> bool {
        match scancode {
            0x38 | 0x138 => self.alt[(scancode >> 8) as usize] = down,
            0x1D | 0x11D => self.ctrl[(scancode >> 8) as usize] = down,
            _ => {}
        }
        let (alt, ctrl) = (self.alt != [false; 2], self.ctrl != [false; 2]);
        // (Windows, las que abren programas —calculadora, navegador, Mi PC, correo, música— y las de energía)
        let blocked = scancode & !SCANCODE_MASK != 0
            || matches!(scancode, 0x15B | 0x15C | 0x121 | 0x132 | 0x16B | 0x16C | 0x16D | 0x15E | 0x15F | 0x163)
            || (scancode == 0x0F && alt)
            || (scancode == 0x01 && (alt || ctrl))
            || (scancode == 0x153 && alt && ctrl);
        !blocked
    }
}

// ---------------------------------------------------------------- encender a distancia

/// Paquete mágico de Wake-on-LAN para una MAC ("AA-BB-CC-DD-EE-FF" o con ":").
pub fn magic_packet(mac: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = mac.split(['-', ':']).filter_map(|h| u8::from_str_radix(h, 16).ok()).collect();
    if bytes.len() != 6 {
        return None;
    }
    let mut p = vec![0xFF; 6];
    for _ in 0..16 {
        p.extend_from_slice(&bytes);
    }
    Some(p)
}

/// Intenta encender un PC de la red local (necesita Wake-on-LAN activado en ese PC).
pub fn wake(macs: &[String]) -> usize {
    let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else { return 0 };
    let _ = sock.set_broadcast(true);
    let mut sent = 0;
    for m in macs {
        if let Some(p) = magic_packet(m) {
            for port in [9, 7] {
                if sock.send_to(&p, ("255.255.255.255", port)).is_ok() {
                    sent += 1;
                }
            }
        }
    }
    sent
}

// ---------------------------------------------------------------- envío de archivos

pub const FILE_CHUNK: usize = 1000;
/// Ventana de envío (trozos sin confirmar a la vez).
pub const FILE_WINDOW: u32 = 512;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FileMeta {
    pub id: u32,
    pub name: String,
    pub size: u64,
    pub chunks: u32,
}

/// Lado que recibe: qué trozos han llegado.
pub struct FileRecv {
    pub meta: FileMeta,
    got: Vec<bool>,
    pub missing: u32,
}

impl FileRecv {
    pub fn new(meta: FileMeta) -> Self {
        let n = meta.chunks as usize;
        Self { meta, got: vec![false; n], missing: n as u32 }
    }

    /// Marca un trozo; devuelve true si es nuevo.
    pub fn mark(&mut self, idx: u32) -> bool {
        match self.got.get_mut(idx as usize) {
            Some(g) if !*g => {
                *g = true;
                self.missing -= 1;
                true
            }
            _ => false,
        }
    }

    /// Confirmación: desde el primer trozo que falta, mapa de FILE_WINDOW trozos.
    pub fn ack(&self) -> Vec<u8> {
        let mut p = self.meta.id.to_le_bytes().to_vec();
        if self.missing == 0 {
            p.extend_from_slice(&u32::MAX.to_le_bytes());
            return p;
        }
        let base = self.got.iter().position(|g| !g).unwrap_or(0) as u32;
        let n = FILE_WINDOW.min(self.meta.chunks - base);
        p.extend_from_slice(&base.to_le_bytes());
        p.extend_from_slice(&(n as u16).to_le_bytes());
        let mut bits = vec![0u8; (n as usize).div_ceil(8)];
        for k in 0..n {
            if self.got[(base + k) as usize] {
                bits[k as usize / 8] |= 1 << (k % 8);
            }
        }
        p.extend_from_slice(&bits);
        p
    }
}

/// Lado que envía: interpreta una confirmación → (completo, trozos que faltan dentro de la ventana).
pub fn parse_ack(p: &[u8], id: u32) -> Option<(bool, Vec<u32>)> {
    if p.len() < 8 || u32::from_le_bytes(p[0..4].try_into().ok()?) != id {
        return None;
    }
    let base = u32::from_le_bytes(p[4..8].try_into().ok()?);
    if base == u32::MAX {
        return Some((true, Vec::new()));
    }
    let n = u16::from_le_bytes(p.get(8..10)?.try_into().ok()?) as u32;
    let bits = p.get(10..)?;
    let missing = (0..n).filter(|k| bits.get(*k as usize / 8).is_some_and(|b| b & (1 << (k % 8)) == 0)).map(|k| base + k).collect();
    Some((false, missing))
}

/// Orden escrita en la consola del PC1.
#[derive(Debug, PartialEq)]
pub enum Cmd {
    Launch(usize),
    Close,
    List,
    Hide(usize),
    /// Desde la UI: por id (no depende del orden de la lista).
    LaunchId(String),
    HideId(String),
    /// Apagar (1), reiniciar (2) o suspender (3) el PC2.
    Power(u8),
    /// Enviar un archivo al PC2.
    SendFile(std::path::PathBuf),
    /// Orden sobre la partida compartida (jugar juntos).
    Room(crate::room::RoomCmd),
    /// Mensaje para el chat de la partida.
    Chat(String),
}

pub fn parse_cmd(line: &str) -> Option<Cmd> {
    let l = line.trim().to_lowercase();
    match l.as_str() {
        "c" | "cerrar" => Some(Cmd::Close),
        "l" | "lista" | "" => Some(Cmd::List),
        o if o.starts_with("o ") => o[2..].trim().parse::<usize>().ok().filter(|&n| n > 0).map(Cmd::Hide),
        n => n.parse::<usize>().ok().filter(|&n| n > 0).map(Cmd::Launch),
    }
}

/// Lado del PC1: pide la biblioteca, envía órdenes (con reintentos) y muestra el estado.
pub struct LibClient {
    asm: Assembler,
    pub games: Vec<Game>,
    last_req: Option<std::time::Instant>,
    next_req: u32,
    /// (petición, acción, id, primer envío, último envío)
    pending: Option<(u32, u8, String, std::time::Instant, std::time::Instant)>,
    pub status: GameStatus,
    /// Orden de energía pendiente (acción, veces enviada).
    pub power: Option<(u8, u8)>,
}

impl Default for LibClient {
    fn default() -> Self {
        Self { asm: Assembler::default(), games: Vec::new(), last_req: None, next_req: 1, pending: None, status: GameStatus::default(), power: None }
    }
}

impl LibClient {
    /// ¿Toca pedir la biblioteca? (hasta tenerla, cada segundo).
    pub fn wants_library(&mut self, now: std::time::Instant) -> bool {
        if self.asm.complete() || self.last_req.is_some_and(|t| now - t < std::time::Duration::from_secs(1)) {
            return false;
        }
        self.last_req = Some(now);
        true
    }

    pub fn on_library(&mut self, payload: &[u8]) {
        if let Some(games) = self.asm.push(payload) {
            self.games = games;
            self.print_list();
        }
    }

    pub fn print_list(&self) {
        println!();
        if self.games.is_empty() {
            println!("  Biblioteca del PC2: vacía (en el PC2: «a <ruta del .exe>» para añadir juegos).");
            return;
        }
        println!("  BIBLIOTECA DEL PC2 — escribe aquí el número y Enter para abrirlo · c = cerrar el juego · l = lista · o N = ocultar el N");
        for (i, g) in self.games.iter().enumerate() {
            println!("  {:>3}) {}  ({})", i + 1, g.name, g.source);
        }
    }

    /// Procesa una orden de la consola.
    pub fn command(&mut self, cmd: Cmd, now: std::time::Instant) {
        let (action, id) = match cmd {
            Cmd::List => {
                self.print_list();
                return;
            }
            Cmd::Close => (action::CLOSE, String::new()),
            Cmd::LaunchId(id) => (action::LAUNCH, id),
            Cmd::Power(a) => {
                self.power = Some((a, 0));
                return;
            }
            Cmd::SendFile(_) | Cmd::Room(_) | Cmd::Chat(_) => return, // (lo atiende la sesión)
            Cmd::HideId(id) => (action::HIDE, id),
            Cmd::Hide(n) => match self.games.get(n - 1) {
                Some(g) => {
                    println!("  Ocultando «{}» (en el PC2, «v» para ver los ocultos).", g.name);
                    (action::HIDE, g.id.clone())
                }
                None => {
                    println!("  No hay ningún juego con el número {n}.");
                    return;
                }
            },
            Cmd::Launch(n) => match self.games.get(n - 1) {
                Some(g) => {
                    println!("  Abriendo «{}» en el PC2…", g.name);
                    (action::LAUNCH, g.id.clone())
                }
                None => {
                    println!("  No hay ningún juego con el número {n}.");
                    return;
                }
            },
        };
        if action == action::HIDE {
            self.asm = Assembler::default(); // volver a pedir la lista (ya sin el oculto)
            self.last_req = None;
        }
        let req = self.next_req;
        self.next_req += 1;
        self.pending = Some((req, action, id, now, now - std::time::Duration::from_secs(1)));
    }

    /// Paquete de la orden pendiente a (re)enviar: cada 400 ms, durante 5 s como mucho.
    pub fn pending_packet(&mut self, now: std::time::Instant) -> Option<Vec<u8>> {
        let (req, action, id, first, last) = self.pending.as_mut()?;
        if now - *first > std::time::Duration::from_secs(5) {
            self.pending = None;
            println!("  El PC2 no respondió a la orden.");
            return None;
        }
        if now - *last < std::time::Duration::from_millis(400) {
            return None;
        }
        *last = now;
        let mut p = req.to_le_bytes().to_vec();
        p.push(*action);
        p.extend_from_slice(id.as_bytes());
        Some(p)
    }

    pub fn on_status(&mut self, payload: &[u8]) {
        if payload.len() < 4 {
            return;
        }
        let req = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        if self.pending.as_ref().is_some_and(|p| req >= p.0) {
            self.pending = None;
        }
        let Ok(st) = serde_json::from_slice::<GameStatus>(&payload[4..]) else { return };
        if st != self.status {
            match st.state.as_str() {
                "abriendo" => println!("  Abriendo «{}»…", st.name),
                "jugando" => println!("  «{}» está abierto.", st.name),
                "cerrando" => println!("  Cerrando «{}»…", st.name),
                "cerrado" => println!("  «{}» se ha cerrado.", st.name),
                "bloqueado" => println!("  «{}»: {}.", st.name, st.msg),
                "error" => println!("  No se pudo abrir «{}»: {}.", st.name, st.msg),
                _ => {}
            }
            self.status = st;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portapapeles_ocupado_se_reintenta() {
        use std::cell::{Cell, RefCell};
        let (seq, busy, text) = (Cell::new(1u32), Cell::new(false), RefCell::new(String::from("viejo")));
        let rd = || if busy.get() { Err(()) } else { Ok(Some(text.borrow().clone())) };
        let wr = |t: &str| {
            if busy.get() {
                return false;
            }
            *text.borrow_mut() = t.to_string();
            seq.set(seq.get() + 1);
            true
        };
        let sq = || seq.get();
        let t0 = std::time::Instant::now();
        let at = |n: u64| t0 + std::time::Duration::from_millis(600 * n);
        let mut c = ClipState::new(1);
        assert_eq!(c.poll(at(1), sq, rd, wr), None, "lo que ya había no se manda");
        // se copia algo mientras otro programa lo tiene abierto
        *text.borrow_mut() = "nuevo".into();
        seq.set(2);
        busy.set(true);
        assert_eq!(c.poll(at(2), sq, rd, wr), None);
        busy.set(false);
        assert_eq!(c.poll(at(3), sq, rd, wr).as_deref(), Some("nuevo"));
        assert_eq!(c.poll(at(4), sq, rd, wr), None, "una sola vez");
        // llega uno del otro PC con el portapapeles ocupado
        busy.set(true);
        c.receive("del otro".into(), sq, wr);
        assert_eq!(c.poll(at(5), sq, rd, wr), None);
        assert_eq!(*text.borrow(), "nuevo");
        busy.set(false);
        assert_eq!(c.poll(at(6), sq, rd, wr), None);
        assert_eq!(*text.borrow(), "del otro");
        assert_eq!(c.poll(at(7), sq, rd, wr), None, "no se devuelve al otro PC");
    }

    #[test]
    fn al_abrir_un_juego_solo_se_ensena_su_lanzador() {
        assert!(shareable_launcher("eadesktop.exe", false));
        assert!(shareable_launcher("steamwebhelper.exe", false));
        // lo que el dueño ya tenía a la vista, no (ni la ventana de chats de Steam)
        assert!(!shareable_launcher("steamwebhelper.exe", true));
        for e in ["telegram.exe", "chrome.exe", "msedge.exe", "discord.exe", "explorer.exe", "cualquiera.exe", ""] {
            assert!(!shareable_launcher(e, false), "{e}");
        }
    }

    #[test]
    fn un_programa_del_usuario_no_es_el_juego() {
        assert!(is_user_app("telegram.exe", "explorer.exe"));
        assert!(is_user_app("telegram.exe", "updater.exe"));
        assert!(is_user_app("cualquiera.exe", "explorer.exe"));
        // el juego que abre su lanzador desde otra carpeta se sigue reconociendo
        assert!(!is_user_app("easteamlauncher.exe", "steam.exe"));
        assert!(!is_user_app("fc25.exe", "eadesktop.exe"));
    }

    #[test]
    fn steam_playtime_local() {
        let t = r#""UserLocalConfigStore"
{
	"Software"
	{
		"Valve"
		{
			"Steam"
			{
				"apps"
				{
					"271590"
					{
						"LastPlayed"		"1700000000"
						"Playtime"		"1890"
						"cloud" { "last_sync_state" "synchronized" }
					}
					"105600"
					{
						"Playtime2wks"		"5"
						"Playtime"		"0"
					}
				}
			}
		}
	}
	"Playtime" "99"
}"#;
        let m = steam_local_playtime(t);
        assert_eq!(m.get("271590"), Some(&1890));
        assert_eq!(m.len(), 1);
    }

    #[test]
    fn steam_input_por_juego() {
        let t = r#""UserLocalConfigStore" { "Software" { "Valve" { "Steam" { "apps" {
            "2669320" { "UseSteamControllerConfig" "0" "Playtime" "5" }
            "730" { "UseSteamControllerConfig" "2" }
            "440" { "Playtime" "7" }
        } } } } }"#;
        let m = steam_app_values(t, "UseSteamControllerConfig");
        assert_eq!(m.get("2669320").map(String::as_str), Some("0"));
        assert_eq!(m.get("730").map(String::as_str), Some("2"));
        assert!(!m.contains_key("440"));
        assert_eq!(steam_local_playtime(t).len(), 2);
    }

    fn g(i: usize) -> Game {
        Game { id: format!("steam:{i}"), name: format!("Juego con un nombre bastante largo número {i}"), source: "Steam".into(), ..Default::default() }
    }

    #[test]
    fn troceado_ida_y_vuelta() {
        let games: Vec<Game> = (0..120).map(g).collect();
        let mut parts = split(&games, 7);
        assert!(parts.len() > 3);
        assert!(parts.iter().all(|p| p.len() <= CHUNK + 8));
        parts.reverse();
        let mut a = Assembler::default();
        let mut got = None;
        for p in parts.iter().chain(parts.iter()) {
            if let Some(x) = a.push(p) {
                got = Some(x);
            }
        }
        assert_eq!(got.unwrap(), games);
        // la misma versión no se entrega dos veces
        assert!(a.push(&parts[0]).is_none());
    }

    #[test]
    fn lista_vacia() {
        let mut a = Assembler::default();
        let p = split(&[], 1);
        assert_eq!(a.push(&p[0]).unwrap(), Vec::<Game>::new());
    }

    #[test]
    fn steam_cuentas() {
        let t = "\"users\"\n{\n\t\"76561198000000001\"\n\t{\n\t\t\"AccountName\"\t\"ana\"\n\t\t\"PersonaName\"\t\"Ana\"\n\t\t\"MostRecent\"\t\"0\"\n\t}\n\t\"76561198000000002\"\n\t{\n\t\t\"PersonaName\"\t\"Bea\"\n\t\t\"MostRecent\"\t\"1\"\n\t}\n}";
        let u = steam_login_users(t);
        assert_eq!(u, vec![("76561198000000001".to_string(), "Ana".to_string(), false), ("76561198000000002".to_string(), "Bea".to_string(), true)]);
    }

    #[test]
    fn vdf() {
        let t = r#""libraryfolders" { "0" { "path" "C:\\Program Files (x86)\\Steam" "apps" { "730" "123" } } "1" { "path" "D:\\SteamLibrary" } }"#;
        let paths: Vec<String> = vdf_pairs(t).into_iter().filter(|(k, _)| k == "path").map(|(_, v)| v).collect();
        assert_eq!(paths, vec![r"C:\Program Files (x86)\Steam", r"D:\SteamLibrary"]);
        let acf = "\"AppState\"\n{\n\t\"appid\"\t\t\"730\"\n\t\"name\"\t\t\"Counter-Strike 2\"\n\t\"installdir\"\t\t\"Counter-Strike Global Offensive\"\n}";
        let p = vdf_pairs(acf);
        assert!(p.contains(&("name".into(), "Counter-Strike 2".into())));
        assert!(p.contains(&("installdir".into(), "Counter-Strike Global Offensive".into())));
    }

    #[test]
    fn ordenes_con_reintento() {
        let t0 = std::time::Instant::now();
        let mut c = LibClient::default();
        c.on_library(&split(&[g(1), g(2)], 3)[0]);
        assert_eq!(c.games.len(), 2);
        assert_eq!(parse_cmd(" 2 "), Some(Cmd::Launch(2)));
        assert_eq!(parse_cmd("C"), Some(Cmd::Close));
        assert_eq!(parse_cmd("0"), None);
        assert_eq!(parse_cmd("o 3"), Some(Cmd::Hide(3)));
        c.command(Cmd::Launch(2), t0);
        let p = c.pending_packet(t0).unwrap();
        assert_eq!(&p[0..4], &1u32.to_le_bytes());
        assert_eq!(p[4], action::LAUNCH);
        assert_eq!(&p[5..], b"steam:2");
        assert!(c.pending_packet(t0 + std::time::Duration::from_millis(100)).is_none());
        assert!(c.pending_packet(t0 + std::time::Duration::from_millis(500)).is_some());
        let mut st = 1u32.to_le_bytes().to_vec();
        st.extend_from_slice(br#"{"state":"abriendo","name":"x"}"#);
        c.on_status(&st);
        assert!(c.pending_packet(t0 + std::time::Duration::from_secs(1)).is_none());
        assert_eq!(c.status.state, "abriendo");
    }

    #[test]
    fn ayudas_de_deteccion() {
        assert_eq!(publisher_id("CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US"), "8wekyb3d8bbwe");
        let cfg = r#"<Game><Identity Name="Microsoft.Halo" Publisher="CN=Microsoft Corporation, O=Microsoft Corporation, L=Redmond, S=Washington, C=US" Version="1.0"/><ShellVisuals DefaultDisplayName="Halo Infinite" /><ExecutableList><Executable Name="HaloInfinite.exe" Id="Game" /></ExecutableList></Game>"#;
        assert_eq!(xml_attr(cfg, "Identity", "Name").unwrap(), "Microsoft.Halo");
        assert_eq!(xml_attr(cfg, "Executable", "Id").unwrap(), "Game");
        assert_eq!(xml_attr(cfg, "ShellVisuals", "DefaultDisplayName").unwrap(), "Halo Infinite");
        let exes = vec![
            ("unins000.exe".to_string(), 3_000_000),
            ("UnityCrashHandler64.exe".to_string(), 1_000_000),
            ("Hollow Knight.exe".to_string(), 600_000),
            ("tools\\big.exe".to_string(), 90_000_000),
        ];
        assert_eq!(choose_exe(&exes, "Hollow Knight").unwrap(), "Hollow Knight.exe");
        let exes = vec![("launcher.exe".to_string(), 1_000), ("game.exe".to_string(), 50_000_000), ("bin\\x.exe".to_string(), 90_000_000)];
        assert_eq!(choose_exe(&exes, "Otro nombre").unwrap(), "game.exe");
        assert_eq!(battlenet_code("prometheus"), Some("Pro"));
        let u = r#""C:\ProgramData\Battle.net\Agent\Blizzard Uninstaller.exe" --lang=esES --uid=prometheus --displayname="Overwatch""#;
        assert_eq!(arg_value(u, "--uid").unwrap(), "prometheus");
        let a = r#""C:\Program Files\Amazon Games\App\Amazon Game Remover.exe" -m Game -p 3f2a9c1e-aaaa"#;
        assert_eq!(arg_value(a, "-p").unwrap(), "3f2a9c1e-aaaa");
        let r = r#""C:\Riot Games\Riot Client\RiotClientServices.exe" --uninstall-product=valorant --uninstall-patchline=live"#;
        assert_eq!(arg_value(r, "--uninstall-product").unwrap(), "valorant");
    }

    #[test]
    fn caratulas() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        let mut parts = split_blob("steam:730", &data);
        parts.reverse();
        let mut a = BlobAssembler::default();
        let mut got = None;
        for p in &parts {
            if let Some(Blob::Done(id, d)) = a.push(p) {
                got = Some((id, d));
            }
        }
        assert_eq!(got.unwrap(), ("steam:730".to_string(), data));
        let p = split_blob("epic:x", &[]);
        assert!(matches!(a.push(&p[0]), Some(Blob::Missing(id)) if id == "epic:x"));
    }

    /// La misma tecla con otros bits, o con el otro Alt soltado, tampoco pasa.
    #[test]
    fn filtro_de_teclas_sin_atajos() {
        let mut f = GameOnlyFilter::default();
        assert!(!f.allow_key(0x15B, true) && !f.allow_key(0x35B, true) && !f.allow_key(0x132, true));
        assert!(f.allow_key(0x38, true) && f.allow_key(0x138, true) && f.allow_key(0x138, false));
        assert!(!f.allow_key(0x0F, true), "el Alt izquierdo sigue pulsado");
        assert!(!f.allow_key(0x20F, true));
        assert!(f.allow_key(0x38, false) && f.allow_key(0x0F, true));
    }

    #[test]
    fn solo_el_juego() {
        let mut f = GameOnlyFilter::default();
        assert!(!f.allow_key(0x15B, true)); // Windows
        assert!(f.allow_key(0x0F, true)); // Tab suelto: sí
        assert!(f.allow_key(0x38, true)); // Alt
        assert!(!f.allow_key(0x0F, true)); // Alt+Tab: no
        assert!(f.allow_key(0x38, false));
        assert!(f.allow_key(0x0F, true));
        assert!(f.allow_key(0x1D, true));
        assert!(!f.allow_key(0x01, true)); // Ctrl+Esc
        assert!(f.allow_key(0x1E, true)); // Ctrl+A
    }

    #[test]
    fn wol_y_archivos() {
        let p = magic_packet("AA-BB-CC-DD-EE-01").unwrap();
        assert_eq!(p.len(), 102);
        assert_eq!(&p[6..12], &[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01]);
        assert!(magic_packet("nada").is_none());
        let meta = FileMeta { id: 7, name: "a.txt".into(), size: 5000, chunks: 5 };
        let mut r = FileRecv::new(meta);
        assert!(r.mark(0) && r.mark(2) && !r.mark(2));
        let (done, miss) = parse_ack(&r.ack(), 7).unwrap();
        assert!(!done);
        assert_eq!(miss, vec![1, 3, 4]);
        for i in [1, 3, 4] {
            r.mark(i);
        }
        assert_eq!(parse_ack(&r.ack(), 7).unwrap(), (true, vec![]));
    }

    #[test]
    fn trozos_a_medias_con_limite() {
        let mut a = BlobAssembler::limited(4);
        for i in 0..5000 {
            a.push(&split_blob(&format!("n{i}"), &vec![1; 5000])[0]);
        }
        assert!(a.parts.len() == 4 && a.order.len() == 4);
        let mut got = false;
        for p in split_blob("bueno", &vec![2; 5000]) {
            got |= matches!(a.push(&p), Some(Blob::Done(id, d)) if id == "bueno" && d.len() == 5000);
        }
        assert!(got && a.parts.len() == 3 && a.order.len() == 3);
    }

    #[test]
    fn portapapeles_con_perdidas() {
        use std::time::{Duration, Instant};
        let (mut tx, mut rx) = (ClipSync::default(), ClipSync::default());
        let t0 = Instant::now();
        let text = "hola ".repeat(1000);
        tx.send(&text, t0);
        let mut got = Vec::new();
        for (n, ms) in [0u64, 100, 500, 2000, 9000].into_iter().enumerate() {
            for (i, p) in tx.due(t0 + Duration::from_millis(ms)).to_vec().iter().enumerate() {
                // la primera vez se pierde el segundo trozo
                if !(n == 0 && i == 1) {
                    got.extend(rx.recv(p));
                }
            }
        }
        assert_eq!(got, vec![text], "llega, y una sola vez");
        // de una versión anterior (sin número): siempre
        for _ in 0..2 {
            assert_eq!(rx.recv(&split_blob("c", b"x")[0]).as_deref(), Some("x"));
        }
    }

    #[test]
    fn soltar_lo_pulsado() {
        use crate::net::InputEvent::*;
        let mut h = Held::default();
        h.seen(&Key { scancode: 0x11, down: true });
        h.seen(&Key { scancode: 0x1E, down: true });
        h.seen(&Key { scancode: 0x1E, down: false });
        h.seen(&MouseButton { button: 0, down: true });
        assert!(h.has_key(0x11) && !h.has_key(0x1E));
        assert_eq!(h.release(), vec![Key { scancode: 0x11, down: false }, MouseButton { button: 0, down: false }]);
        assert!(h.is_empty() && h.release().is_empty());
    }

    #[test]
    fn bloqueos() {
        assert!(is_blocked("custom:x", ["VALORANT.exe"]));
        assert!(is_blocked("steam:1938090", []));
        assert!(is_blocked("custom:x", ["randgrid.sys"]));
        assert!(!is_blocked("steam:730", ["cs2.exe", "steam_api64.dll"]));
        assert!(steam_is_tool("228980", "Steamworks Common Redistributables"));
        assert!(steam_is_tool("431960", "Wallpaper Engine"));
        assert!(is_not_a_game("Epic Games Launcher") && is_not_a_game("Actualización de EA app") && is_not_a_game("TeraBox"));
        assert!(!is_not_a_game("Stardew Valley") && !is_not_a_game("Victoria 3"));
        assert!(is_not_a_game("Microsoft® Windows® Operating System") && is_not_a_game("Live") && is_not_a_game("dnSpy") && is_not_a_game("EOS Host"));
        assert!(is_not_a_game("Il2CppDumper") && is_not_a_game("MuMuPlayer") && is_not_a_game("Nueva carpeta (2)") && is_not_a_game("League of Legends (TM) Client"));
        assert!(!is_not_a_game("Kebab Chefs! - Restaurant Simulator") && !is_not_a_game("Hello Neighbor Alpha 2") && !is_not_a_game("Teamfight Tactics"));
        assert!(!is_not_a_game("League of Legends") && !is_not_a_game("osu!(lazer)") && !is_not_a_game("Fortnite"));
        assert!(generic_folder("version-5a21b87bbc2641cf") && generic_folder("Versions") && generic_folder("live") && generic_folder("1.2.3"));
        assert!(!generic_folder("Roblox"));
        assert_eq!(clean_folder_name("Five Hearts Under One Roof season2_b20853985_ElEnemigos"), "Five Hearts Under One Roof season2");
        assert_eq!(clean_folder_name("Schedule I b21741377_ELENEMIGOS"), "Schedule I");
        assert_eq!(clean_folder_name("Subnautica 2_b25085363_ElEnemigos"), "Subnautica 2");
        assert_eq!(clean_folder_name("Touhou 6  - The Embodiment of Scarlet Devil"), "Touhou 6 - The Embodiment of Scarlet Devil");
        assert_eq!(clean_folder_name("KLETKA"), "KLETKA");
        assert!(is_games_folder("Juegos") && !is_games_folder("propiedades"));
        assert!(!steam_is_tool("730", "Counter-Strike 2"));
    }
}
