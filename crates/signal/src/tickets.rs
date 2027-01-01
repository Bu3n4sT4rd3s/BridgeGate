//! Tickets de soporte: un usuario cuenta su problema desde Puente (con su diagnóstico) y el
//! soporte responde con `servidor/tickets.sh` (edita los archivos de PUENTE_DATA/tickets). El
//! servidor los lee del disco en cada petición, así que las respuestas llegan sin reiniciar nada.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Msg {
    /// "usuario" o "soporte".
    pub from: String,
    pub text: String,
    pub ts: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Ticket {
    pub id: String,
    pub user: String,
    pub device: String,
    pub created: u64,
    /// "abierto", "respondido" o "cerrado".
    pub status: String,
    pub category: String,
    pub messages: Vec<Msg>,
    /// Marcado desde el panel para que lo revise Claude (con una nota).
    #[serde(default)]
    pub claude: bool,
    #[serde(default)]
    pub claude_note: String,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn dir() -> PathBuf {
    std::env::var("PUENTE_DATA").map(PathBuf::from).unwrap_or_else(|_| ".".into()).join("tickets")
}

fn load(id: &str) -> Option<Ticket> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(dir().join(format!("{id}.json"))).ok()?).ok()
}

fn save(t: &Ticket) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let tmp = dir().join(format!("{}.json.tmp", t.id));
    std::fs::write(&tmp, serde_json::to_vec_pretty(t).unwrap_or_default()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir().join(format!("{}.json", t.id))).map_err(|e| e.to_string())
}

fn all() -> Vec<Ticket> {
    let mut v: Vec<Ticket> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    v.sort_by(|a, b| b.created.cmp(&a.created));
    v
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect::<String>().trim().to_string()
}

/// Abre un ticket. Devuelve su ID.
pub fn create(user: &str, device: &str, category: &str, text: &str, diag: &str) -> Result<String, String> {
    let text = clean(text, 4000);
    if text.is_empty() {
        return Err("cuenta qué pasa".into());
    }
    if clean(category, 80).is_empty() {
        return Err("ponle un asunto".into());
    }
    let mine = all();
    // (tope de todo el servidor: cada lista los lee del disco)
    if mine.len() >= 2000 || mine.iter().filter(|t| t.status == "abierto").count() >= 300 {
        return Err("ahora mismo hay demasiados tickets; prueba más tarde".into());
    }
    if mine.iter().filter(|t| t.user == user && t.status != "cerrado").count() >= 5 {
        return Err("ya tienes 5 tickets abiertos: responde o cierra alguno".into());
    }
    let n = mine.iter().filter_map(|t| t.id.trim_start_matches('T').parse::<u32>().ok()).max().unwrap_or(0) + 1;
    let t = Ticket {
        id: format!("T{n:04}"),
        user: user.into(),
        device: device.into(),
        created: now(),
        status: "abierto".into(),
        category: clean(category, 80),
        messages: vec![Msg { from: "usuario".into(), text, ts: now() }],
        claude: false,
        claude_note: String::new(),
    };
    save(&t)?;
    if !diag.is_empty() {
        let _ = std::fs::write(dir().join(format!("{}-diag.txt", t.id)), diag.chars().take(60_000).collect::<String>());
    }
    Ok(t.id)
}

/// Los tickets de un usuario (los 20 últimos).
pub fn list(user: &str) -> Vec<Ticket> {
    all().into_iter().filter(|t| t.user == user).take(20).collect()
}

pub fn reply(user: &str, id: &str, text: &str) -> Result<(), String> {
    let mut t = load(id).filter(|t| t.user == user).ok_or("ese ticket no existe")?;
    let text = clean(text, 4000);
    if text.is_empty() {
        return Err("mensaje vacío".into());
    }
    if t.messages.len() >= 60 {
        return Err("este ticket ya es muy largo: abre otro".into());
    }
    t.messages.push(Msg { from: "usuario".into(), text, ts: now() });
    t.status = "abierto".into();
    save(&t)
}

pub fn close(user: &str, id: &str) -> Result<(), String> {
    let mut t = load(id).filter(|t| t.user == user).ok_or("ese ticket no existe")?;
    t.status = "cerrado".into();
    save(&t)
}

/// Se ha borrado la cuenta: sus tickets se cierran y dejan de ser de ese nombre (otra persona puede
/// cogerlo después).
pub fn forget(user: &str) {
    for mut t in all().into_iter().filter(|t| t.user == user) {
        t.user = format!("{user} (cuenta borrada)");
        t.status = "cerrado".into();
        let _ = save(&t);
    }
}

/// Panel de soporte (solo el admin): todos los tickets, abiertos primero (los 100 últimos).
pub fn admin_list() -> Vec<Ticket> {
    let mut v = all();
    let order = |s: &str| match s {
        "abierto" => 0,
        "respondido" => 1,
        _ => 2,
    };
    v.sort_by(|a, b| order(&a.status).cmp(&order(&b.status)).then(b.created.cmp(&a.created)));
    v.truncate(100);
    v
}

/// Acción del admin sobre un ticket.
pub fn admin(op: &str, id: &str, text: &str) -> Result<(), String> {
    let mut t = load(id).ok_or("ese ticket no existe")?;
    match op {
        "reply" => {
            let text = clean(text, 4000);
            if text.is_empty() {
                return Err("mensaje vacío".into());
            }
            t.messages.push(Msg { from: "soporte".into(), text, ts: now() });
            t.status = "respondido".into();
        }
        "close" => t.status = "cerrado".into(),
        "reopen" => t.status = "abierto".into(),
        "claude" => {
            t.claude = true;
            t.claude_note = clean(text, 2000);
        }
        "unclaude" => t.claude = false,
        _ => return Err("orden desconocida".into()),
    }
    save(&t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets_de_soporte() {
        let d = std::env::temp_dir().join(format!("puente-tickets-{}", std::process::id()));
        unsafe { std::env::set_var("PUENTE_DATA", &d) };
        let id = create("nova", "PC1", "No se ve", "pantalla negra", "diag…").unwrap();
        assert_eq!(id, "T0001");
        assert!(create("nova", "PC1", "x", "  ", "").is_err());
        reply("nova", &id, "sigue igual").unwrap();
        assert!(reply("marc", &id, "hola").is_err(), "solo su dueño");
        let l = list("nova");
        assert_eq!((l.len(), l[0].messages.len(), l[0].status.as_str()), (1, 2, "abierto"));
        close("nova", &id).unwrap();
        assert_eq!(list("nova")[0].status, "cerrado");
        assert!(list("marc").is_empty());
        assert!(load("../x").is_none());
        admin("reply", &id, "prueba a reiniciar").unwrap();
        admin("claude", &id, "mira el diagnóstico").unwrap();
        let t = &admin_list()[0];
        assert_eq!((t.status.as_str(), t.claude, t.messages.last().unwrap().from.as_str()), ("respondido", true, "soporte"));
        let _ = std::fs::remove_dir_all(d);
    }
}
