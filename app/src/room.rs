//! «Jugar juntos»: la sala del PC2. Varios PC1 a la vez en el mismo juego: todos lo ven, cada uno
//! con su mando; el teclado y el ratón los tiene uno solo. El admin de la sala (el primero en
//! entrar, o a quien se lo pase) puede expulsar, bloquear en esta sesión, pasar el teclado, etc.
//! El dueño del PC2 (desde su ventana) puede todo, también con el admin.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, atomic::AtomicBool, mpsc},
};

pub fn display(user: &str, device: &str, pcs: usize) -> String {
    if user.is_empty() || user == device {
        device.to_string()
    } else if pcs > 1 && !device.is_empty() {
        format!("{user}-{device}")
    } else {
        user.to_string()
    }
}

/// De la sala a la sesión de un jugador.
pub enum Relay {
    /// Voz de otro jugador (su id, paquete Opus).
    Voice(u32, Vec<u8>),
    /// Mensaje de chat (JSON para el PC1).
    Chat(String),
}

/// Alguien pide unirse: el admin decide (respuesta por `reply`).
pub struct JoinAsk {
    pub id: u32,
    pub user: String,
    pub device: String,
    pub reply: mpsc::Sender<bool>,
}

pub struct Member {
    pub id: u32,
    pub peer_key: String,
    /// Nombre del usuario (perfil del PC1).
    pub user: String,
    /// Nombre del ordenador del PC1.
    pub device: String,
    pub admin: bool,
    pub keyboard: bool,
    /// Ha pedido el teclado y el ratón.
    pub wants_keyboard: bool,
    pub joined: u64,
    /// Invitado (entró con invitación o código): su nombre es el de su usuario, no el del perfil.
    pub guest: bool,
    /// Cuántos PCs tiene su cuenta (1 → se le ve solo por el usuario).
    pub pcs: usize,
    /// Espectador: solo ve (sin mando, teclado ni ratón).
    pub spectator: bool,
    /// Silenciado por el admin (su chat y su voz no llegan a nadie).
    pub muted: bool,
    /// Lo que hay que mandarle desde la sala (chat, voz de los demás).
    pub relay: mpsc::Sender<Relay>,
    pub stop: Arc<AtomicBool>,
    /// Si se le echa: por qué (se le enseña antes de cortar).
    pub kick: Arc<Mutex<Option<String>>>,
    pub ask: mpsc::Sender<JoinAsk>,
}

impl Member {
    /// «usuario» (un solo PC) o «usuario-PC» (varios).
    pub fn label(&self) -> String {
        display(&self.user, &self.device, self.pcs)
    }
}

#[derive(Default)]
pub struct Room {
    pub members: Vec<Member>,
    /// Bloqueados hasta que se vacíe la sala.
    pub banned: HashSet<String>,
    /// Sala cerrada: no entra nadie más.
    pub closed: bool,
    next_id: u32,
    /// Sube con cada cambio (para reenviar el estado a los PC1).
    pub version: u64,
    /// Últimos mensajes del chat (JSON), para quien entra tarde.
    pub chat: std::collections::VecDeque<String>,
    chat_seq: u64,
}

/// Lo que ve cada PC1 de la sala.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomView {
    pub you: u32,
    pub members: Vec<MemberView>,
    pub max: u8,
    pub closed: bool,
    pub guests_launch: bool,
    #[serde(default)]
    pub others_invite: bool,
    #[serde(default)]
    pub max_spectators: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MemberView {
    pub id: u32,
    pub user: String,
    pub device: String,
    pub admin: bool,
    pub keyboard: bool,
    #[serde(default)]
    pub wants_keyboard: bool,
    #[serde(default)]
    pub pcs: u8,
    #[serde(default)]
    pub spectator: bool,
    #[serde(default)]
    pub muted: bool,
}

impl MemberView {
    pub fn label(&self) -> String {
        display(&self.user, &self.device, self.pcs as usize)
    }
}

impl RoomView {
    pub fn me(&self) -> Option<&MemberView> {
        self.members.iter().find(|m| m.id == self.you)
    }
    pub fn i_am_admin(&self) -> bool {
        self.me().is_some_and(|m| m.admin)
    }
}

/// Órdenes sobre la sala (del admin desde su PC1, o del dueño del PC2).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RoomCmd {
    Kick { id: u32 },
    Ban { id: u32 },
    Keyboard { id: u32 },
    Admin { id: u32 },
    RequestKeyboard,
    Close { closed: bool },
    Max { max: u8 },
    GuestsLaunch { on: bool },
    Approve { id: u32, ok: bool },
    /// Invitar a un amigo (usuario): el PC2 da la invitación y quien la pide la manda a su amigo.
    Invite {
        to: String,
        #[serde(default)]
        spectator: bool,
    },
    /// Código para entrar: minutos, personas, contraseña (vacía = sin contraseña).
    Code {
        minutes: u32,
        uses: u32,
        password: String,
        #[serde(default)]
        spectator: bool,
    },
    /// Pasar a alguien a espectador o a jugador.
    Role { id: u32, spectator: bool },
    /// Silenciar (chat y voz) a alguien para todos.
    Mute { id: u32, on: bool },
    /// Máximo de espectadores.
    MaxSpectators { max: u8 },
    /// Los demás jugadores pueden invitar a sus amigos.
    OthersInvite { on: bool },
}

impl Room {
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// El admin (o el primero).
    pub fn first(&self) -> Option<&Member> {
        self.admin().or(self.members.first())
    }

    pub fn by_key(&self, key: &str) -> Option<&Member> {
        self.members.iter().find(|m| m.peer_key == key)
    }

    /// El nombre de usuario del PC1 (llega con su perfil, poco después de conectar).
    pub fn set_user(&mut self, id: u32, name: &str) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string();
        if let Some(m) = self.get_mut(id).filter(|m| !m.guest && !name.is_empty() && m.user != name) {
            m.user = name;
            self.version += 1;
        }
    }

    /// Mensaje de chat de `from` (id): lo reparte a todos (también a quien lo escribe) y lo guarda.
    pub fn post_chat(&mut self, from: u32, text: &str) -> Result<(), String> {
        let m = self.get(from).ok_or("—")?;
        if m.muted {
            return Err("el admin te ha silenciado".into());
        }
        let label = m.label();
        let text: String = text.chars().filter(|c| !c.is_control()).take(300).collect();
        if text.trim().is_empty() {
            return Ok(());
        }
        self.chat_seq += 1;
        let j = serde_json::json!({ "seq": self.chat_seq, "from": label, "id": from, "text": text.trim() }).to_string();
        for x in &self.members {
            let _ = x.relay.send(Relay::Chat(j.clone()));
        }
        self.chat.push_back(j);
        while self.chat.len() > 30 {
            self.chat.pop_front();
        }
        Ok(())
    }

    /// Voz de `from` a los demás (si no está silenciado).
    pub fn relay_voice(&self, from: u32, packet: &[u8]) {
        if self.get(from).is_none_or(|m| m.muted) {
            return;
        }
        for x in self.members.iter().filter(|x| x.id != from) {
            let _ = x.relay.send(Relay::Voice(from, packet.to_vec()));
        }
    }

    pub fn is_spectator(&self, id: u32) -> bool {
        self.get(id).is_some_and(|m| m.spectator)
    }

    /// Corta a todos.
    pub fn stop_all(&self) {
        for m in &self.members {
            m.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Corta a un PC1 concreto (p. ej. se le ha quitado el acceso).
    pub fn stop_key(&self, key: &str) {
        for m in self.members.iter().filter(|m| m.peer_key == key) {
            m.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// «Ana · PORTATIL, Luis · PC-LUIS»
    pub fn labels(&self) -> String {
        self.members.iter().map(|m| m.label()).collect::<Vec<_>>().join(", ")
    }

    pub fn get(&self, id: u32) -> Option<&Member> {
        self.members.iter().find(|m| m.id == id)
    }

    fn get_mut(&mut self, id: u32) -> Option<&mut Member> {
        self.members.iter_mut().find(|m| m.id == id)
    }

    pub fn admin(&self) -> Option<&Member> {
        self.members.iter().find(|m| m.admin)
    }

    pub fn is_admin(&self, id: u32) -> bool {
        self.get(id).is_some_and(|m| m.admin)
    }

    pub fn has_keyboard(&self, id: u32) -> bool {
        self.get(id).is_some_and(|m| m.keyboard)
    }

    pub fn next_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id
    }

    /// Añade a alguien. Si es el mismo PC1 que ya estaba (reconexión), hereda su papel y el viejo
    /// se corta. El primero de la sala es admin y tiene el teclado.
    pub fn add(&mut self, mut m: Member) -> u32 {
        if let Some(old) = self.members.iter_mut().find(|o| o.peer_key == m.peer_key) {
            m.admin = old.admin;
            m.keyboard = old.keyboard;
            old.admin = false;
            old.keyboard = false;
            old.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        if self.admin().is_none() {
            m.admin = true;
        }
        if !self.members.iter().any(|o| o.keyboard) {
            m.keyboard = true;
        }
        let id = m.id;
        self.members.push(m);
        self.version += 1;
        id
    }

    /// Quita a alguien (al terminar su sesión). Si era admin o tenía el teclado, pasan al que
    /// lleve más tiempo. Al vaciarse, se olvidan los bloqueos y se reabre.
    pub fn remove(&mut self, id: u32) {
        let Some(i) = self.members.iter().position(|m| m.id == id) else { return };
        let m = self.members.remove(i);
        if m.admin && let Some(n) = self.members.first_mut() {
            n.admin = true;
        }
        if m.keyboard && let Some(n) = self.members.iter_mut().find(|x| x.admin) {
            n.keyboard = true;
        }
        if self.members.is_empty() {
            self.banned.clear();
            self.closed = false;
            self.chat.clear();
        }
        self.version += 1;
    }

    pub fn view(&self, you: u32, max: u8, guests_launch: bool, others_invite: bool, max_spectators: u8) -> RoomView {
        RoomView {
            you,
            members: self
                .members
                .iter()
                .map(|m| MemberView { id: m.id, user: m.user.clone(), device: m.device.clone(), admin: m.admin, keyboard: m.keyboard, wants_keyboard: m.wants_keyboard, pcs: m.pcs.min(255) as u8, spectator: m.spectator, muted: m.muted })
                .collect(),
            max,
            closed: self.closed,
            guests_launch,
            others_invite,
            max_spectators,
        }
    }

    /// ¿Puede entrar este PC1? `max` = plazas de jugador.
    pub fn can_join(&self, key: &str, max: u8) -> Result<(), String> {
        self.can_join_as(key, max, false, 0)
    }

    /// Como `can_join`, contando jugadores y espectadores por separado.
    pub fn can_join_as(&self, key: &str, max: u8, spectator: bool, max_spectators: u8) -> Result<(), String> {
        if self.members.is_empty() || self.members.iter().any(|m| m.peer_key == key) {
            return Ok(());
        }
        if self.banned.contains(key) {
            return Err("te han bloqueado en esta partida".into());
        }
        if self.closed {
            return Err("la partida está cerrada: no entra nadie más".into());
        }
        if spectator {
            let n = self.members.iter().filter(|m| m.spectator).count();
            if n >= max_spectators as usize {
                return Err(format!("no caben más espectadores ({n}/{max_spectators})"));
            }
            return Ok(());
        }
        let players = self.members.iter().filter(|m| !m.spectator).count();
        if players >= max.max(1) as usize {
            return Err(format!("la partida está llena ({}/{})", players, max.max(1)));
        }
        Ok(())
    }

    /// Aplica una orden. `by` = quién la da (None = el dueño del PC2, que puede todo).
    /// Devuelve lo que hay que hacer fuera (cambios de ajustes, respuesta a peticiones).
    pub fn apply(&mut self, by: Option<u32>, cmd: &RoomCmd) -> Result<Applied, String> {
        let owner = by.is_none();
        let admin = owner || by.is_some_and(|b| self.is_admin(b));
        let need_admin = || if admin { Ok(()) } else { Err("solo el admin de la partida puede hacerlo".to_string()) };
        let r = match *cmd {
            RoomCmd::RequestKeyboard => {
                let b = by.ok_or("—")?;
                if let Some(m) = self.get_mut(b) {
                    m.wants_keyboard = !m.keyboard;
                }
                Applied::Nothing
            }
            RoomCmd::Kick { id } | RoomCmd::Ban { id } => {
                need_admin()?;
                let target = self.get(id).ok_or("ya no está")?;
                if target.admin && !owner && by != Some(id) {
                    return Err("al admin solo lo puede echar el dueño del PC".into());
                }
                let ban = matches!(cmd, RoomCmd::Ban { .. });
                let (key, kick, stop) = (target.peer_key.clone(), target.kick.clone(), target.stop.clone());
                if ban {
                    self.banned.insert(key);
                }
                *kick.lock().unwrap() = Some(if ban { "te han bloqueado en esta partida".into() } else { "te han expulsado de la partida".into() });
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                Applied::Nothing
            }
            RoomCmd::Keyboard { id } => {
                need_admin()?;
                if self.get(id).ok_or("ya no está")?.spectator {
                    return Err("un espectador no puede tener el teclado (pásalo antes a jugador)".into());
                }
                for m in &mut self.members {
                    m.keyboard = m.id == id;
                    if m.keyboard {
                        m.wants_keyboard = false;
                    }
                }
                Applied::Nothing
            }
            RoomCmd::Admin { id } => {
                need_admin()?;
                self.get(id).ok_or("ya no está")?;
                for m in &mut self.members {
                    m.admin = m.id == id;
                }
                Applied::Nothing
            }
            RoomCmd::Close { closed } => {
                need_admin()?;
                self.closed = closed;
                Applied::Nothing
            }
            RoomCmd::Max { max } => {
                need_admin()?;
                Applied::Max(max.clamp(1, 8))
            }
            RoomCmd::GuestsLaunch { on } => {
                need_admin()?;
                Applied::GuestsLaunch(on)
            }
            RoomCmd::Approve { id, ok } => {
                need_admin()?;
                Applied::Approve(id, ok)
            }
            RoomCmd::Invite { ref to, spectator } => Applied::Invite(to.clone(), admin, spectator),
            RoomCmd::Code { minutes, uses, ref password, spectator } => {
                need_admin()?;
                Applied::Code(minutes, uses, password.clone(), spectator)
            }
            RoomCmd::Role { id, spectator } => {
                need_admin()?;
                let m = self.get_mut(id).ok_or("ya no está")?;
                m.spectator = spectator;
                if spectator {
                    let had = m.keyboard;
                    m.keyboard = false;
                    m.wants_keyboard = false;
                    // el teclado vuelve al admin
                    if had && let Some(a) = self.members.iter_mut().find(|x| x.admin) {
                        a.keyboard = true;
                    }
                }
                Applied::Nothing
            }
            RoomCmd::Mute { id, on } => {
                need_admin()?;
                self.get_mut(id).ok_or("ya no está")?.muted = on;
                Applied::Nothing
            }
            RoomCmd::MaxSpectators { max } => {
                need_admin()?;
                Applied::MaxSpectators(max.min(16))
            }
            RoomCmd::OthersInvite { on } => {
                need_admin()?;
                Applied::OthersInvite(on)
            }
        };
        self.version += 1;
        Ok(r)
    }
}

#[derive(Debug, PartialEq)]
pub enum Applied {
    Nothing,
    Max(u8),
    GuestsLaunch(bool),
    Approve(u32, bool),
    /// (a quién, ¿lo pide el admin?, ¿como espectador?)
    Invite(String, bool, bool),
    Code(u32, u32, String, bool),
    OthersInvite(bool),
    MaxSpectators(u8),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(room: &mut Room, key: &str) -> u32 {
        let (tx, _rx) = mpsc::channel();
        let id = room.next_id();
        room.add(Member {
            id,
            peer_key: key.into(),
            user: key.into(),
            device: format!("PC-{key}"),
            admin: false,
            keyboard: false,
            wants_keyboard: false,
            joined: 0,
            guest: false,
            pcs: 1,
            spectator: false,
            muted: false,
            relay: mpsc::channel().0,
            stop: Arc::new(AtomicBool::new(false)),
            kick: Default::default(),
            ask: tx,
        })
    }

    #[test]
    fn roles_and_commands() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let b = member(&mut r, "b");
        assert!(r.is_admin(a) && r.has_keyboard(a) && !r.is_admin(b) && !r.has_keyboard(b));
        // b no puede echar ni pasar el teclado
        assert!(r.apply(Some(b), &RoomCmd::Kick { id: a }).is_err());
        assert!(r.apply(Some(b), &RoomCmd::Keyboard { id: b }).is_err());
        // pide el teclado y el admin se lo da
        r.apply(Some(b), &RoomCmd::RequestKeyboard).unwrap();
        assert!(r.get(b).unwrap().wants_keyboard);
        r.apply(Some(a), &RoomCmd::Keyboard { id: b }).unwrap();
        assert!(r.has_keyboard(b) && !r.has_keyboard(a) && !r.get(b).unwrap().wants_keyboard);
        // bloquear: se corta y no puede volver mientras dure la sala
        r.apply(Some(a), &RoomCmd::Ban { id: b }).unwrap();
        assert!(r.get(b).unwrap().stop.load(std::sync::atomic::Ordering::SeqCst));
        r.remove(b);
        assert!(r.has_keyboard(a), "el teclado vuelve al admin");
        assert!(r.can_join("b", 4).is_err());
        assert!(r.can_join("c", 4).is_ok());
        // llena / cerrada
        let _c = member(&mut r, "c");
        assert!(r.can_join("d", 2).is_err());
        r.apply(None, &RoomCmd::Close { closed: true }).unwrap();
        assert!(r.can_join("d", 8).is_err());
        // el admin se va: pasa al siguiente; al vaciarse, se olvida todo
        r.remove(a);
        assert!(r.admin().is_some_and(|m| m.peer_key == "c"));
        let ids: Vec<u32> = r.members.iter().map(|m| m.id).collect();
        for id in ids {
            r.remove(id);
        }
        assert!(r.can_join("b", 4).is_ok() && !r.closed);
    }

    #[test]
    fn reconnect_keeps_role() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let _b = member(&mut r, "b");
        let a2 = member(&mut r, "a");
        assert!(r.is_admin(a2) && r.has_keyboard(a2));
        assert!(!r.is_admin(a) && r.get(a).unwrap().stop.load(std::sync::atomic::Ordering::SeqCst));
        r.remove(a);
        assert!(r.is_admin(a2));
    }

    #[test]
    fn spectators_chat_voice() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let (tx, rx) = mpsc::channel();
        let b = member(&mut r, "b");
        r.members.iter_mut().find(|m| m.id == b).unwrap().relay = tx;
        r.apply(Some(a), &RoomCmd::Role { id: b, spectator: true }).unwrap();
        assert!(r.is_spectator(b));
        assert!(r.apply(Some(a), &RoomCmd::Keyboard { id: b }).is_err(), "un espectador no coge el teclado");
        assert!(r.can_join_as("c", 1, false, 0).is_err(), "1 jugador como máximo: a ya está");
        assert!(r.can_join_as("c", 1, true, 1).is_err(), "ya hay 1 espectador de 1");
        assert!(r.can_join_as("c", 1, true, 2).is_ok());
        r.post_chat(a, "hola").unwrap();
        r.relay_voice(a, &[1, 2, 3]);
        let got: Vec<Relay> = rx.try_iter().collect();
        assert!(matches!(&got[0], Relay::Chat(j) if j.contains("hola")));
        assert!(matches!(&got[1], Relay::Voice(id, p) if *id == a && p == &[1, 2, 3]));
        r.apply(Some(a), &RoomCmd::Mute { id: a, on: true }).unwrap();
        assert!(r.post_chat(a, "x").is_err());
        r.relay_voice(a, &[9]);
        assert!(rx.try_recv().is_err(), "silenciado: no llega nada");
        assert_eq!(r.chat.len(), 1);
    }

    #[test]
    fn cmd_json() {
        let c: RoomCmd = serde_json::from_str(r#"{"op":"kick","id":3}"#).unwrap();
        assert_eq!(c, RoomCmd::Kick { id: 3 });
        assert_eq!(serde_json::to_string(&RoomCmd::RequestKeyboard).unwrap(), r#"{"op":"request_keyboard"}"#);
    }
}
