//! Biblioteca de juegos (parte común a host y cliente): tipos, troceado de la lista para enviarla
//! por UDP, lectura de los ficheros VDF de Steam y la lista interna de juegos que no se pueden
//! abrir desde Puente (anti-cheat incompatible). Esa lista va como huellas, no como nombres.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Game {
    /// "steam:730", "epic:Fortnite", "gog:1207658924", "ubi:4", "custom:ab12…"
    pub id: String,
    pub name: String,
    /// Steam, Epic, GOG, Ubisoft, Personalizado
    pub source: String,
}

/// Estado del juego en el PC2 (host → cliente).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct GameStatus {
    /// "ninguno", "abriendo", "jugando", "cerrando", "cerrado", "bloqueado", "error"
    pub state: String,
    pub name: String,
    #[serde(default)]
    pub msg: String,
}

pub mod action {
    pub const LAUNCH: u8 = 1;
    pub const CLOSE: u8 = 2;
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
    appid == "228980" || TOOLS.iter().any(|t| n.contains(t))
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

/// Orden escrita en la consola del PC1.
#[derive(Debug, PartialEq)]
pub enum Cmd {
    Launch(usize),
    Close,
    List,
}

pub fn parse_cmd(line: &str) -> Option<Cmd> {
    let l = line.trim().to_lowercase();
    match l.as_str() {
        "c" | "cerrar" => Some(Cmd::Close),
        "l" | "lista" | "" => Some(Cmd::List),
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
}

impl Default for LibClient {
    fn default() -> Self {
        Self { asm: Assembler::default(), games: Vec::new(), last_req: None, next_req: 1, pending: None, status: GameStatus::default() }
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
        println!("  BIBLIOTECA DEL PC2 — escribe aquí el número y Enter para abrirlo · c = cerrar el juego · l = lista");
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

    fn g(i: usize) -> Game {
        Game { id: format!("steam:{i}"), name: format!("Juego con un nombre bastante largo número {i}"), source: "Steam".into() }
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
    fn bloqueos() {
        assert!(is_blocked("custom:x", ["VALORANT.exe"]));
        assert!(is_blocked("steam:1938090", []));
        assert!(is_blocked("custom:x", ["randgrid.sys"]));
        assert!(!is_blocked("steam:730", ["cs2.exe", "steam_api64.dll"]));
        assert!(steam_is_tool("228980", "Steamworks Common Redistributables"));
        assert!(!steam_is_tool("730", "Counter-Strike 2"));
    }
}
