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

/// Qué se vota.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VoteKind {
    /// Cambiar al juego `id`.
    Game { id: String, name: String },
    /// Echar al jugador `id`.
    Kick { id: u32, name: String },
}

impl VoteKind {
    pub fn text(&self) -> String {
        match self {
            VoteKind::Game { name, .. } => format!("cambiar a «{name}»"),
            VoteKind::Kick { name, .. } => format!("echar a {name}"),
        }
    }
}

pub struct Vote {
    pub kind: VoteKind,
    pub by: u32,
    pub yes: HashSet<u32>,
    pub no: HashSet<u32>,
    pub until: std::time::Instant,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VoteView {
    pub text: String,
    /// Qué se vota (el PC1 lo escribe en su idioma).
    #[serde(default)]
    pub kind: Option<VoteKind>,
    pub by: String,
    pub yes: u8,
    pub no: u8,
    pub needed: u8,
    pub secs_left: u8,
    /// Lo que he votado yo (None = aún no).
    pub mine: Option<bool>,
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
    /// Cuándo lo pidió (a los 2 min deja de esperar).
    pub at: std::time::Instant,
    pub id: u32,
    pub user: String,
    pub device: String,
    pub reply: mpsc::Sender<bool>,
}

/// Clave del dueño jugando en su propio PC (sesión local: no hay conexión, está delante).
pub const LOCAL_KEY: &str = "#local";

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
    /// Invitado que es amigo del dueño (comprobado por la identidad de su PC).
    pub friend: bool,
    /// Identidad de su PC (para los bloqueos; vacío si no es un invitado).
    pub ident: String,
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

/// Espera entre votaciones (no se pueden encadenar ni solapar).
pub const VOTE_COOLDOWN: std::time::Duration = std::time::Duration::from_secs(60);

#[derive(Default)]
pub struct Room {
    pub members: Vec<Member>,
    /// Bloqueados hasta que se vacíe la sala.
    pub banned: HashSet<String>,
    /// Silenciados por el admin (aunque salgan y vuelvan a entrar).
    muted_ids: HashSet<String>,
    /// Sala cerrada: no entra nadie más.
    pub closed: bool,
    /// Amigo que hace de admin porque el de verdad se fue (lo devuelve cuando vuelve un PC del dueño).
    stand_in: Option<u32>,
    /// Mandos de los que no son admin bloqueados (p. ej. en los menús del juego).
    pub pads_locked: bool,
    next_id: u32,
    /// Sube con cada cambio (para reenviar el estado a los PC1).
    pub version: u64,
    /// Últimos mensajes del chat (JSON), para quien entra tarde.
    pub chat: std::collections::VecDeque<String>,
    chat_seq: u64,
    pub vote: Option<Vote>,
    /// Resultado de la última votación.
    pub last_vote: Option<String>,
    pub last_vote_kind: Option<(bool, VoteKind)>,
    /// Hasta cuándo no se puede empezar otra votación (tras acabar una).
    pub vote_cool: Option<std::time::Instant>,
    /// Para el historial: cuándo empezó, quién ha estado y a qué se ha jugado.
    pub started: u64,
    pub players_seen: Vec<String>,
    pub games_seen: Vec<String>,
    /// El rato con un juego abierto.
    pub clock: crate::profile::PlayClock,
    // ---- lobby
    /// Plazas de jugador (lo pone el host antes de añadir; 0 = 4).
    pub max: u8,
    /// Hueco (J1-J8) de cada jugador (por id).
    slots: std::collections::HashMap<u32, u8>,
    /// Huecos guardados a quien se desconecta: (PC, hueco, nombre, desde).
    reserved: Vec<(String, u8, String, std::time::Instant)>,
    /// Cola de espera (ids de espectadores que quieren jugar en cuanto haya hueco).
    queue: Vec<u32>,
    /// Espectadores que han pedido jugar.
    wants_play: HashSet<u32>,
    /// Jugadores que han dicho «estoy listo» (sala sin juego).
    pub ready: HashSet<u32>,
    /// Juego en curso (lo pone el host).
    pub game: String,
    /// Juego escogido por el admin en la sala (aún sin abrir).
    pub picked: String,
}

/// Cuánto se guarda el hueco a quien se desconecta.
pub const RESERVE_SECS: u64 = 180;

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u8) -> bool {
    *n == 0
}

/// Lo que ve cada PC1 de la sala.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RoomView {
    pub you: u32,
    pub members: Vec<MemberView>,
    pub max: u8,
    pub closed: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pads_locked: bool,
    /// Mandos PS4 virtuales enchufados (del J5 en adelante): el juego puede no verlos.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ps4_extra: u8,
    pub guests_launch: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub others_invite: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max_spectators: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vote: Option<VoteView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_vote: Option<String>,
    /// La última votación: (¿aprobada?, qué).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_vote_kind: Option<(bool, VoteKind)>,
    /// Estado: "esperando", "menu" (mandos bloqueados) o "jugando".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game: String,
    /// Juego escogido por el admin en la sala (aún sin abrir).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub picked: String,
    /// Huecos guardados: (hueco, nombre, segundos que quedan).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reserved: Vec<(u8, String, u16)>,
    /// Este PC2 confirma las órdenes y el chat (kind::ORDER).
    #[serde(default, skip_serializing_if = "is_false")]
    pub orders: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MemberView {
    pub id: u32,
    pub user: String,
    pub device: String,
    pub admin: bool,
    pub keyboard: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wants_keyboard: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pcs: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    pub spectator: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Hueco J1-J8 (0 = espectador).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub slot: u8,
    #[serde(default, skip_serializing_if = "is_false")]
    pub wants_play: bool,
    /// En la cola de espera (posición desde 1; 0 = no).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub queued: u8,
    /// Ha dicho «estoy listo».
    #[serde(default, skip_serializing_if = "is_false")]
    pub ready: bool,
    /// Entró con invitación o código (no es amigo del dueño).
    #[serde(default, skip_serializing_if = "is_false")]
    pub guest: bool,
    /// Es el dueño del PC, jugando delante (no se le puede echar).
    #[serde(default, skip_serializing_if = "is_false")]
    pub owner: bool,
    /// Entre los de su mismo usuario, el n.º (1 = el primero): «USUARIO (2)», «(3)»…
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nth: u8,
}

impl MemberView {
    /// Nombre a mostrar: el usuario (el PC va aparte, debajo); si hay varios del mismo usuario,
    /// «(2)», «(3)»… desde el segundo.
    pub fn label(&self) -> String {
        if self.user.is_empty() {
            return self.device.clone();
        }
        if self.nth > 1 {
            format!("{} ({})", self.user, self.nth)
        } else if self.nth == 0 {
            // (un PC2 antiguo no lo manda: como antes)
            display(&self.user, &self.device, self.pcs as usize)
        } else {
            self.user.clone()
        }
    }

    /// Para la pantalla: el nombre que se ha puesto en su perfil (si tiene), si no `label()`.
    pub fn shown(&self) -> String {
        match crate::account::display_name(&self.user) {
            Some(n) if self.nth > 1 => format!("{n} ({})", self.nth),
            Some(n) => n,
            None => self.label(),
        }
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
    /// Bloquear los mandos de los demás (siguen enchufados pero quietos).
    LockPads { on: bool },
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
    /// Empezar una votación (cualquier jugador).
    StartVote { vote: VoteKind },
    /// Votar sí o no en la votación en curso.
    Cast { yes: bool },
    /// Los demás jugadores pueden invitar a sus amigos.
    OthersInvite { on: bool },
    /// Un espectador pide jugar.
    WantPlay,
    /// El admin dice «ahora no» a una petición (jugar / teclado).
    Deny { id: u32 },
    /// «Estoy listo» (o ya no) en la sala sin juego.
    Ready { on: bool },
    /// El admin escoge el juego en la sala (antes de abrirlo): lo ven todos.
    Pick { name: String },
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

    /// Aviso de Puente en el chat de la partida.
    pub fn post_system(&mut self, text: &str) {
        self.chat_seq += 1;
        let j = serde_json::json!({ "seq": self.chat_seq, "from": "Bridge;Gate", "id": 0, "text": text }).to_string();
        for x in &self.members {
            let _ = x.relay.send(Relay::Chat(j.clone()));
        }
        self.chat.push_back(j);
        while self.chat.len() > 30 {
            self.chat.pop_front();
        }
    }

    /// ¿Tiene `id` los mandos bloqueados? (al admin nunca se le bloquean)
    pub fn pads_locked_for(&self, id: u32) -> bool {
        self.pads_locked && !self.is_admin(id)
    }

    /// Voz de `from` a los demás (si no está silenciado).
    pub fn relay_voice(&self, from: u32, packet: &[u8]) {
        if self.get(from).is_none_or(|m| m.muted) {
            return;
        }
        // (al dueño en su propio PC no: nadie vacía ese canal y se quedaba todo en memoria)
        for x in self.members.iter().filter(|x| x.id != from && x.peer_key != LOCAL_KEY) {
            let _ = x.relay.send(Relay::Voice(from, packet.to_vec()));
        }
    }

    /// Votantes: los jugadores (no espectadores), menos el afectado si se le quiere echar.
    fn voters(&self, kind: &VoteKind) -> usize {
        self.members.iter().filter(|m| !m.spectator && !matches!(kind, VoteKind::Kick { id, .. } if *id == m.id)).count()
    }

    fn vote_needed(&self, kind: &VoteKind) -> usize {
        self.voters(kind) / 2 + 1
    }

    /// ¿Ya se ha decidido la votación? (o ha caducado: `tick`)
    fn vote_outcome(&mut self) -> Applied {
        let Some(v) = &self.vote else { return Applied::Nothing };
        let (needed, voters) = (self.vote_needed(&v.kind), self.voters(&v.kind));
        if v.yes.len() >= needed {
            let kind = v.kind.clone();
            self.last_vote = Some(format!("Aprobado: {}", kind.text()));
            self.last_vote_kind = Some((true, kind.clone()));
            self.vote = None;
            self.vote_cool = Some(std::time::Instant::now() + VOTE_COOLDOWN);
            self.version += 1;
            if let VoteKind::Kick { id, .. } = &kind {
                if let Some(t) = self.get(*id) {
                    *t.kick.lock().unwrap() = Some("la partida ha votado echarte".into());
                    t.stop.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            return Applied::VotePassed(kind);
        }
        if v.no.len() > voters.saturating_sub(needed) || std::time::Instant::now() > v.until {
            self.last_vote = Some(format!("Rechazado: {}", v.kind.text()));
            self.last_vote_kind = Some((false, v.kind.clone()));
            self.vote = None;
            self.vote_cool = Some(std::time::Instant::now() + VOTE_COOLDOWN);
            self.version += 1;
        }
        Applied::Nothing
    }

    /// Caducar la votación si pasó su tiempo (llamar a menudo).
    /// Si al acabarse el tiempo los síes ya bastaban (alguien ha salido), hay que aplicarla.
    pub fn tick(&mut self) -> Applied {
        let mut done = Applied::Nothing;
        if self.vote.as_ref().is_some_and(|v| std::time::Instant::now() > v.until) {
            done = self.vote_outcome();
        }
        // huecos guardados que caducan: se liberan (y entra el de la cola)
        let before = self.reserved.len();
        self.reserved.retain(|r| r.3.elapsed().as_secs() < RESERVE_SECS);
        if self.reserved.len() != before {
            self.promote_queue();
            self.version += 1;
        }
        done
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

    /// Jugadores con plaza (sin espectadores).
    pub fn player_count(&self) -> usize {
        self.slots.len()
    }

    /// «Ana · PORTATIL, Luis · PC-LUIS»
    pub fn labels(&self) -> String {
        self.members.iter().map(|m| m.label()).collect::<Vec<_>>().join(", ")
    }

    /// Quién tiene el teclado (para el registro).
    pub fn keyboard_label(&self) -> String {
        self.members.iter().find(|m| m.keyboard).map(|m| m.label()).unwrap_or_else(|| "nadie".into())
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
    /// se corta. El primero de la sala es admin y tiene el teclado (un invitado con código, nunca:
    /// solo si se lo dan).
    pub fn add(&mut self, mut m: Member) -> u32 {
        m.muted |= self.muted_ids.contains(if m.ident.is_empty() { &m.peer_key } else { &m.ident });
        if let Some(old) = self.members.iter_mut().find(|o| o.peer_key == m.peer_key) {
            m.admin = old.admin;
            m.keyboard = old.keyboard;
            // (salir y volver a entrar no quita el silencio ni el papel de espectador)
            m.muted |= old.muted;
            m.spectator |= old.spectator && !m.keyboard;
            old.admin = false;
            old.keyboard = false;
            old.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let old = old.id;
            if self.stand_in == Some(old) {
                self.stand_in = Some(m.id);
            }
            // su voto (o la votación para echarle) sigue siendo el mismo: no vota dos veces
            if let Some(v) = &mut self.vote {
                if v.yes.remove(&old) {
                    v.yes.insert(m.id);
                }
                if v.no.remove(&old) {
                    v.no.insert(m.id);
                }
                if v.by == old {
                    v.by = m.id;
                }
                if let VoteKind::Kick { id, .. } = &mut v.kind {
                    if *id == old {
                        *id = m.id;
                    }
                }
            }
        }
        // vuelve un PC del dueño: recupera el mando de la sala y el teclado
        if !m.guest && self.stand_in.take().is_some() {
            for o in &mut self.members {
                o.admin = false;
                o.keyboard = false;
            }
            m.admin = true;
            m.keyboard = true;
        }
        if !m.admin && self.admin().is_none() && (!m.guest || (m.friend && !m.spectator)) {
            m.admin = true;
            self.stand_in = m.guest.then_some(m.id);
        }
        if m.admin && !self.members.iter().any(|o| o.keyboard) {
            m.keyboard = true;
        }
        let id = m.id;
        if self.members.is_empty() {
            self.pads_locked = false;
            self.started = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            self.players_seen.clear();
            self.games_seen.clear();
            self.clock = Default::default();
        }
        let l = m.label();
        if !self.players_seen.contains(&l) {
            self.players_seen.push(l.clone());
        }
        let (key, spectator) = (m.peer_key.clone(), m.spectator);
        // reconexión: el viejo deja su hueco (sin reservarlo) y el nuevo lo hereda
        let old_slot = self.members.iter().filter(|o| o.peer_key == key).find_map(|o| self.slots.get(&o.id).copied());
        for o in self.members.iter().filter(|o| o.peer_key == key).map(|o| o.id).collect::<Vec<_>>() {
            self.slots.remove(&o);
            self.queue.retain(|q| *q != o);
        }
        self.members.push(m);
        if !spectator {
            if let Some(sl) = old_slot {
                self.slots.insert(id, sl);
            } else if self.free_slot(&key).is_some() {
                let sl = self.assign_slot(id, &key);
                let back = self.reserved.iter().any(|r| r.0 == key);
                self.reserved.retain(|r| r.0 != key);
                if self.members.len() > 1 {
                    self.post_system(&if back { format!("«{l}» ha vuelto como J{sl}") } else { format!("«{l}» entra como J{sl}") });
                }
            } else {
                // llena: entra mirando y a la cola
                if let Some(x) = self.get_mut(id) {
                    x.spectator = true;
                }
                self.queue.push(id);
                self.post_system(&format!("«{l}» espera un hueco (cola: {})", self.queue.len()));
            }
        } else if self.members.len() > 1 {
            self.post_system(&format!("«{l}» entra a mirar"));
        }
        self.version += 1;
        id
    }

    fn max_players(&self) -> usize {
        if self.max == 0 { 4 } else { self.max as usize }
    }

    /// Primer hueco libre para este PC (J1 es del dueño cuando está delante; los guardados no se dan).
    fn free_slot(&self, key: &str) -> Option<u8> {
        let now = std::time::Instant::now();
        let taken: Vec<u8> = self.slots.values().copied().collect();
        let reserved: Vec<(String, u8)> = self.reserved.iter().filter(|r| now.duration_since(r.3).as_secs() < RESERVE_SECS).map(|r| (r.0.clone(), r.1)).collect();
        if let Some((_, sl)) = reserved.iter().find(|(k, _)| k == key) {
            if !taken.contains(sl) {
                return Some(*sl);
            }
        }
        let used = taken.len() + reserved.iter().filter(|(k, _)| k != key).count();
        if used >= self.max_players() {
            return None;
        }
        let local_here = key != LOCAL_KEY && self.members.iter().any(|m| m.peer_key == LOCAL_KEY);
        (1..=8u8).find(|n| !taken.contains(n) && !reserved.iter().any(|(k, r)| r == n && k != key) && !(*n == 1 && local_here))
    }

    /// Da hueco a un jugador. El dueño (delante) siempre es J1: si estaba ocupado, el otro se mueve.
    fn assign_slot(&mut self, id: u32, key: &str) -> u8 {
        if key == LOCAL_KEY {
            if let Some((&other, _)) = self.slots.iter().find(|(_, s)| **s == 1) {
                self.slots.remove(&other);
                let key_o = self.get(other).map(|m| m.peer_key.clone()).unwrap_or_default();
                self.slots.insert(id, 1);
                if let Some(n) = self.free_slot(&key_o) {
                    self.slots.insert(other, n);
                }
                return 1;
            }
            self.slots.insert(id, 1);
            return 1;
        }
        let n = self.free_slot(key).unwrap_or(0);
        if n > 0 {
            self.slots.insert(id, n);
        }
        n
    }

    /// Huecos con jugador, desde 0 (J1 = 0).
    pub fn occupied(&self) -> Vec<usize> {
        self.slots.values().filter(|&&n| n > 0).map(|&n| n as usize - 1).collect()
    }

    /// Huecos de jugadores que juegan desde otro PC (sin el dueño en sesión local: él usa los
    /// mandos de verdad del PC, que no hay que guardarle).
    pub fn occupied_remote(&self) -> Vec<usize> {
        self.slots.iter().filter(|(id, n)| **n > 0 && !self.members.iter().any(|m| m.id == **id && m.peer_key == LOCAL_KEY)).map(|(_, &n)| n as usize - 1).collect()
    }

    /// Hueco de un jugador (0 = espectador / sin hueco).
    pub fn slot(&self, id: u32) -> u8 {
        self.slots.get(&id).copied().unwrap_or(0)
    }

    /// Si hay hueco, el primero de la cola pasa a jugar.
    fn promote_queue(&mut self) {
        while let Some(&q) = self.queue.first() {
            let Some(key) = self.get(q).map(|m| m.peer_key.clone()) else {
                self.queue.remove(0);
                continue;
            };
            if self.free_slot(&key).is_none() {
                return;
            }
            self.queue.remove(0);
            if let Some(m) = self.get_mut(q) {
                m.spectator = false;
            }
            let sl = self.assign_slot(q, &key);
            let l = self.get(q).map(|m| m.label()).unwrap_or_default();
            self.post_system(&format!("«{l}» deja la cola y entra como J{sl}"));
        }
    }

    /// Quita a alguien (al terminar su sesión). Si era admin, pasa a serlo otro PC del dueño, un amigo
    /// o nadie (nunca quien entró con código). Al vaciarse, se olvidan los bloqueos y se reabre.
    pub fn remove(&mut self, id: u32) {
        let Some(i) = self.members.iter().position(|m| m.id == id) else { return };
        let m = self.members.remove(i);
        self.queue.retain(|q| *q != id);
        self.wants_play.remove(&id);
        self.ready.remove(&id);
        if let Some(v) = &mut self.vote {
            v.yes.remove(&id);
            v.no.remove(&id);
        }
        if let Some(sl) = self.slots.remove(&id) {
            // (si vuelve el mismo PC en unos minutos, recupera su hueco)
            if !m.stop.load(std::sync::atomic::Ordering::SeqCst) || m.kick.lock().unwrap().is_none() {
                self.reserved.retain(|r| r.0 != m.peer_key);
                self.reserved.push((m.peer_key.clone(), sl, m.label(), std::time::Instant::now()));
            }
        }
        if !self.members.is_empty() && !self.members.iter().any(|x| x.peer_key == m.peer_key) {
            self.post_system(&format!("«{}» ha salido", m.label()));
        }
        if m.admin {
            let i = self.members.iter().position(|x| !x.guest).or_else(|| self.members.iter().position(|x| x.friend && !x.spectator));
            self.stand_in = i.map(|i| &self.members[i]).filter(|x| x.guest).map(|x| x.id);
            if let Some(i) = i {
                self.members[i].admin = true;
            }
        }
        if m.keyboard && let Some(n) = self.members.iter_mut().find(|x| x.admin) {
            n.keyboard = true;
        }
        if self.members.is_empty() {
            self.banned.clear();
            self.stand_in = None;
            self.closed = false;
            self.chat.clear();
            self.vote = None;
            self.last_vote = None;
            self.last_vote_kind = None;
            self.vote_cool = None;
            self.picked.clear();
            self.game.clear();
            self.muted_ids.clear();
            self.reserved.clear();
            self.slots.clear();
        }
        self.version += 1;
    }

    pub fn view(&self, you: u32, max: u8, guests_launch: bool, others_invite: bool, max_spectators: u8) -> RoomView {
        RoomView {
            you,
            members: self
                .members
                .iter()
                .map(|m| MemberView {
                    id: m.id,
                    user: m.user.clone(),
                    device: m.device.clone(),
                    admin: m.admin,
                    keyboard: m.keyboard,
                    wants_keyboard: m.wants_keyboard,
                    pcs: m.pcs.min(255) as u8,
                    spectator: m.spectator,
                    muted: m.muted,
                    slot: self.slot(m.id),
                    wants_play: self.wants_play.contains(&m.id),
                    queued: self.queue.iter().position(|q| *q == m.id).map(|p| (p + 1).min(255) as u8).unwrap_or(0),
                    ready: self.ready.contains(&m.id),
                    guest: m.guest,
                    owner: m.peer_key == LOCAL_KEY,
                    nth: self.members.iter().filter(|o| o.user == m.user && o.id <= m.id).count().min(255) as u8,
                })
                .collect(),
            max,
            closed: self.closed,
            pads_locked: self.pads_locked,
            ps4_extra: 0,
            orders: true,
            guests_launch,
            others_invite,
            max_spectators,
            vote: self.vote.as_ref().map(|v| VoteView {
                text: v.kind.text(),
                kind: Some(v.kind.clone()),
                by: self.get(v.by).map(|m| m.label()).unwrap_or_default(),
                yes: v.yes.len() as u8,
                no: v.no.len() as u8,
                needed: self.vote_needed(&v.kind) as u8,
                secs_left: v.until.saturating_duration_since(std::time::Instant::now()).as_secs().min(255) as u8,
                mine: if v.yes.contains(&you) { Some(true) } else if v.no.contains(&you) { Some(false) } else { None },
            }),
            last_vote: self.last_vote.clone(),
            last_vote_kind: self.last_vote_kind.clone(),
            status: if self.pads_locked { "menu".into() } else if !self.game.is_empty() { "jugando".into() } else { "esperando".into() },
            game: self.game.clone(),
            picked: self.picked.clone(),
            reserved: self.reserved.iter().map(|r| (r.1, r.2.clone(), RESERVE_SECS.saturating_sub(r.3.elapsed().as_secs()).min(u16::MAX as u64) as u16)).collect(),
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
            return Err("te han bloqueado en esta sala".into());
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
            // (entra mirando a la cola si caben espectadores)
            let n = self.members.iter().filter(|m| m.spectator).count();
            if n < max_spectators as usize {
                return Ok(());
            }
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
        // (ajustes que se quedan guardados en el PC: quien hace de admin en su ausencia no los toca)
        let stand_in = by.is_some() && by == self.stand_in;
        let need_owner = || {
            need_admin()?;
            if stand_in { Err("eso solo lo puede cambiar el dueño del PC".to_string()) } else { Ok(()) }
        };
        let r = match *cmd {
            // pedir el teclado: le llega al admin (lo da con «Dar teclado»)
            RoomCmd::RequestKeyboard => {
                let b = by.ok_or("—")?;
                let m = self.get_mut(b).ok_or("ya no está")?;
                if m.keyboard || m.wants_keyboard {
                    return Ok(Applied::Nothing);
                }
                m.wants_keyboard = true;
                let l = m.label();
                self.post_system(&format!("✋ «{l}» pide el teclado"));
                Applied::Nothing
            }
            RoomCmd::Deny { id } => {
                need_admin()?;
                self.wants_play.remove(&id);
                if let Some(m) = self.get_mut(id) {
                    m.wants_keyboard = false;
                }
                Applied::Nothing
            }
            RoomCmd::Pick { ref name } => {
                need_admin()?;
                self.picked = name.chars().take(120).collect();
                Applied::Nothing
            }
            RoomCmd::Ready { on } => {
                let b = by.ok_or("—")?;
                let changed = if on { self.ready.insert(b) } else { self.ready.remove(&b) };
                if changed && on {
                    let l = self.get(b).map(|m| m.label()).unwrap_or_default();
                    self.post_system(&format!("✔ «{l}» está listo"));
                }
                Applied::Nothing
            }
            RoomCmd::WantPlay => {
                let b = by.ok_or("—")?;
                if !self.is_spectator(b) || !self.wants_play.insert(b) {
                    return Ok(Applied::Nothing);
                }
                let l = self.get(b).map(|m| m.label()).unwrap_or_default();
                self.post_system(&format!("✋ «{l}» quiere jugar"));
                Applied::Nothing
            }
            RoomCmd::Kick { id } | RoomCmd::Ban { id } => {
                need_admin()?;
                let target = self.get(id).ok_or("ya no está")?;
                if target.peer_key == LOCAL_KEY {
                    return Err("al dueño del PC no se le puede echar de su propio PC".into());
                }
                if target.admin && !owner && by != Some(id) {
                    return Err("al admin solo lo puede echar el dueño del PC".into());
                }
                if !target.guest && by.is_some_and(|b| self.get(b).is_some_and(|m| m.guest)) {
                    return Err("a un PC del dueño no lo puede echar un invitado".into());
                }
                let ban = matches!(cmd, RoomCmd::Ban { .. });
                let (key, ident, kick, stop) = (target.peer_key.clone(), target.ident.clone(), target.kick.clone(), target.stop.clone());
                if ban {
                    self.banned.insert(key);
                    // (y su PC, aunque cambie de clave de conexión)
                    if !ident.is_empty() {
                        self.banned.insert(ident);
                    }
                }
                *kick.lock().unwrap() = Some(if ban { "te han bloqueado en esta sala".into() } else { "te han expulsado de la sala".into() });
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                Applied::Nothing
            }
            RoomCmd::Keyboard { id } => {
                need_admin()?;
                // (a un espectador, darle el teclado lo pasa a jugador, con hueco si lo hay)
                if let Some(m) = self.get_mut(id).filter(|m| m.spectator) {
                    m.spectator = false;
                    let key = m.peer_key.clone();
                    if self.slot(id) == 0 {
                        self.assign_slot(id, &key);
                    }
                    self.queue.retain(|q| *q != id);
                    self.wants_play.remove(&id);
                }
                self.get(id).ok_or("ya no está")?;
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
                let guest = self.get(id).ok_or("ya no está")?.guest;
                for m in &mut self.members {
                    m.admin = m.id == id;
                }
                // (quien hace de admin en ausencia del dueño no puede quitarse así sus límites: los hereda
                // aquel a quien se lo pase, también él mismo)
                self.stand_in = (stand_in && guest).then_some(id);
                Applied::Nothing
            }
            RoomCmd::LockPads { on } => {
                need_admin()?;
                if self.pads_locked != on {
                    self.pads_locked = on;
                    self.post_system(if on { "🔒 El admin ha bloqueado los mandos de los demás" } else { "🔓 Mandos desbloqueados: ya podéis jugar" });
                }
                Applied::Nothing
            }
            RoomCmd::Close { closed } => {
                need_admin()?;
                self.closed = closed;
                Applied::Nothing
            }
            RoomCmd::Max { max } => {
                need_owner()?;
                // (se ve ya en la sala, sin esperar a la siguiente vuelta de las sesiones)
                self.max = max.clamp(1, 8);
                self.version += 1;
                Applied::Max(max.clamp(1, 8))
            }
            RoomCmd::GuestsLaunch { on } => {
                need_owner()?;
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
                // (cada uno puede dejar su plaza y pasar a mirar)
                if !(spectator && by == Some(id)) {
                    need_admin()?;
                }
                if self.get(id).is_some_and(|m| m.peer_key == LOCAL_KEY) {
                    return Err("el dueño del PC está delante: no puede ser espectador".into());
                }
                let key = self.get(id).map(|m| m.peer_key.clone()).ok_or("ya no está")?;
                if !spectator && self.slot(id) == 0 {
                    if self.free_slot(&key).is_none() {
                        return Err("no hay hueco de jugador libre".into());
                    }
                    self.assign_slot(id, &key);
                    self.queue.retain(|q| *q != id);
                } else if spectator {
                    self.slots.remove(&id);
                }
                self.wants_play.remove(&id);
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
                    self.promote_queue();
                }
                Applied::Nothing
            }
            RoomCmd::Mute { id, on } => {
                need_admin()?;
                let m = self.get_mut(id).ok_or("ya no está")?;
                m.muted = on;
                let ident = if m.ident.is_empty() { m.peer_key.clone() } else { m.ident.clone() };
                if on {
                    self.muted_ids.insert(ident);
                } else {
                    self.muted_ids.remove(&ident);
                }
                Applied::Nothing
            }
            RoomCmd::MaxSpectators { max } => {
                need_owner()?;
                Applied::MaxSpectators(max.min(16))
            }
            RoomCmd::StartVote { ref vote } => {
                let b = by.ok_or("el dueño del PC no vota: decide directamente")?;
                if self.is_spectator(b) {
                    return Err("los espectadores no votan".into());
                }
                if self.vote.is_some() {
                    return Err("ya hay una votación en marcha".into());
                }
                if let Some(c) = self.vote_cool.filter(|c| *c > std::time::Instant::now()) {
                    return Err(format!("espera {} s para otra votación", (c - std::time::Instant::now()).as_secs() + 1).into());
                }
                // (una votación de uno solo no es una votación)
                if self.voters(vote) < 2 {
                    return Err("para votar hacen falta al menos dos jugadores".into());
                }
                let mut vote = vote.clone();
                if let VoteKind::Kick { id, name } = &mut vote {
                    let t = self.get(*id).ok_or("ya no está")?;
                    *name = t.label(); // (el de verdad, no el que diga quien la propone)
                    if t.peer_key == LOCAL_KEY {
                        return Err("al dueño del PC no se le puede echar de su propio PC".into());
                    }
                    if t.admin {
                        return Err("al admin no se le puede echar por votación".into());
                    }
                }
                let mut yes = HashSet::new();
                yes.insert(b);
                self.vote = Some(Vote { kind: vote, by: b, yes, no: HashSet::new(), until: std::time::Instant::now() + std::time::Duration::from_secs(30) });
                self.version += 1;
                return Ok(self.vote_outcome());
            }
            RoomCmd::Cast { yes } => {
                let b = by.ok_or("—")?;
                if self.is_spectator(b) {
                    return Err("los espectadores no votan".into());
                }
                let v = self.vote.as_mut().ok_or("no hay ninguna votación")?;
                if matches!(v.kind, VoteKind::Kick { id, .. } if id == b) {
                    return Err("no puedes votar sobre ti mismo".into());
                }
                v.yes.remove(&b);
                v.no.remove(&b);
                if yes {
                    v.yes.insert(b);
                } else {
                    v.no.insert(b);
                }
                self.version += 1;
                return Ok(self.vote_outcome());
            }
            RoomCmd::OthersInvite { on } => {
                need_owner()?;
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
    /// La votación ha salido: hay que hacerlo.
    VotePassed(VoteKind),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(room: &mut Room, key: &str) -> u32 {
        member_as(room, key, false, false)
    }

    fn member_as(room: &mut Room, key: &str, guest: bool, friend: bool) -> u32 {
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
            guest,
            friend,
            ident: if guest { format!("ID-{key}") } else { String::new() },
            pcs: 1,
            spectator: false,
            muted: false,
            relay: mpsc::channel().0,
            stop: Arc::new(AtomicBool::new(false)),
            kick: Default::default(),
            ask: tx,
        })
    }

    /// La 448 se cerraba al entrar el 4.º jugador: el estado de la sala no cabía en un paquete.
    #[test]
    fn sala_grande_cabe_o_va_troceada() {
        let mut r = Room::default();
        r.max = 8;
        let me = member(&mut r, LOCAL_KEY);
        for i in 0..3 {
            member(&mut r, &format!("amigo-con-un-nombre-largo-{i}"));
        }
        // 4 jugadores normales: en un solo paquete (lo entiende también un PC1 de la 448)
        let v4 = serde_json::to_vec(&r.view(me, 8, true, true, 4)).unwrap();
        assert!(v4.len() <= crate::net::MAX_PAYLOAD, "4 jugadores: {} bytes", v4.len());
        // 8 jugadores con nombres de 40 letras: troceado, y se recompone igual
        for i in 0..4 {
            member(&mut r, &format!("{i}{}", "x".repeat(39)));
        }
        let v8 = r.view(me, 8, true, true, 16);
        let j = serde_json::to_vec(&v8).unwrap();
        let parts = crate::library::split_blob("sala", &j);
        assert!(parts.iter().all(|p| p.len() <= crate::net::MAX_PAYLOAD));
        let mut asm = crate::library::BlobAssembler::default();
        let mut out = None;
        for p in &parts {
            if let Some(crate::library::Blob::Done(_, d)) = asm.push(p) {
                out = Some(d);
            }
        }
        let back: RoomView = serde_json::from_slice(&out.unwrap()).unwrap();
        assert_eq!(back, v8);
        // y un paquete demasiado grande ya no cierra el programa: no se envía
        let mut c = crate::net::Crypto::new(&[7; 32], crate::net::Dir::HostToClient);
        let mut buf = Vec::new();
        assert_eq!(c.seal(crate::net::kind::ROOM, &vec![b'x'; crate::net::MAX_PAYLOAD + 1], &mut buf), 0);
        assert!(buf.is_empty());
    }

    #[test]
    fn sesion_local() {
        let mut r = Room::default();
        let me = member(&mut r, LOCAL_KEY);
        let g = member(&mut r, "amigo");
        assert!(r.is_admin(me) && r.has_keyboard(me) && !r.has_keyboard(g));
        // el admin pasa a ser el amigo: aun así no puede echar ni hacer espectador al dueño
        r.apply(None, &RoomCmd::Admin { id: g }).unwrap();
        assert!(r.apply(Some(g), &RoomCmd::Kick { id: me }).is_err());
        assert!(r.apply(Some(g), &RoomCmd::Ban { id: me }).is_err());
        assert!(r.apply(Some(g), &RoomCmd::Role { id: me, spectator: true }).is_err());
        assert!(r.apply(Some(g), &RoomCmd::StartVote { vote: VoteKind::Kick { id: me, name: "yo".into() } }).is_err());
        // sí puede darle el teclado al amigo y recuperarlo el dueño
        r.apply(Some(g), &RoomCmd::Keyboard { id: g }).unwrap();
        assert!(r.has_keyboard(g));
        r.apply(None, &RoomCmd::Keyboard { id: me }).unwrap();
        assert!(r.has_keyboard(me));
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
        // pedir el teclado: queda pedido (lo da el admin)
        r.apply(Some(b), &RoomCmd::RequestKeyboard).unwrap();
        assert!(r.get(b).unwrap().wants_keyboard && !r.has_keyboard(b));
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
        // bloqueo de mandos: solo el admin, y al admin no le afecta
        let adm = r.members.iter().find(|m| m.admin).map(|m| m.id).unwrap();
        if let Some(other) = r.members.iter().find(|m| !m.admin).map(|m| m.id) {
            assert!(r.apply(Some(other), &RoomCmd::LockPads { on: true }).is_err());
            r.apply(Some(adm), &RoomCmd::LockPads { on: true }).unwrap();
            assert!(r.pads_locked_for(other) && !r.pads_locked_for(adm));
            assert!(r.view(other, 4, false, false, 0).pads_locked);
            r.apply(None, &RoomCmd::LockPads { on: false }).unwrap();
            assert!(!r.pads_locked_for(other));
        }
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

    /// Si el dueño pierde la conexión, un desconocido con código no se queda con su PC.
    #[test]
    fn sin_dueno_no_manda_un_desconocido() {
        let mut r = Room::default();
        let me = member(&mut r, "mi-portatil");
        let cod = member_as(&mut r, "codigo", true, false);
        r.remove(me);
        assert!(r.admin().is_none() && !r.has_keyboard(cod));
        let cod2 = member_as(&mut r, "codigo2", true, false);
        assert!(r.admin().is_none() && !r.has_keyboard(cod2), "ni uno que entre después");
        // vuelve el dueño: admin y teclado
        let me = member(&mut r, "mi-portatil");
        assert!(r.is_admin(me) && r.has_keyboard(me));
        // con un amigo en la sala, hace de admin mientras tanto… sin tocar los ajustes del PC
        let ana = member_as(&mut r, "ana", true, true);
        r.remove(me);
        assert!(r.is_admin(ana) && r.has_keyboard(ana) && !r.is_admin(cod));
        assert!(r.apply(Some(ana), &RoomCmd::GuestsLaunch { on: true }).is_err());
        assert!(r.apply(Some(ana), &RoomCmd::LockPads { on: true }).is_ok());
        let ana = member_as(&mut r, "ana", true, true);
        assert!(r.is_admin(ana), "reconectar no le quita el papel");
        assert!(r.apply(Some(ana), &RoomCmd::Max { max: 8 }).is_err());
        // …y se lo devuelve al dueño
        let me = member(&mut r, "mi-portatil");
        assert!(r.is_admin(me) && r.has_keyboard(me) && !r.is_admin(ana) && !r.has_keyboard(ana));
        // si el dueño se lo da a propósito, es admin del todo
        r.apply(Some(me), &RoomCmd::Admin { id: ana }).unwrap();
        assert!(r.apply(Some(ana), &RoomCmd::GuestsLaunch { on: true }).is_ok());
    }

    /// Quien hace de admin no se quita los límites nombrándose admin, ni echa a los PCs del dueño.
    #[test]
    fn el_suplente_no_gana_poder() {
        let mut r = Room::default();
        let me = member(&mut r, "mi-portatil");
        let pc2 = member(&mut r, "mi-sobremesa");
        let ana = member_as(&mut r, "ana", true, true);
        let luis = member_as(&mut r, "luis", true, true);
        r.remove(me);
        r.remove(pc2);
        assert!(r.is_admin(ana));
        r.apply(Some(ana), &RoomCmd::Admin { id: ana }).unwrap();
        assert!(r.apply(Some(ana), &RoomCmd::GuestsLaunch { on: true }).is_err());
        r.apply(Some(ana), &RoomCmd::Admin { id: luis }).unwrap();
        assert!(r.apply(Some(luis), &RoomCmd::Max { max: 8 }).is_err(), "los límites se pasan con el papel");
        let me = member(&mut r, "mi-portatil");
        assert!(r.is_admin(me) && !r.is_admin(luis), "el dueño lo recupera");
        r.apply(Some(me), &RoomCmd::Admin { id: ana }).unwrap();
        assert!(r.apply(Some(ana), &RoomCmd::Ban { id: me }).is_err());
    }

    #[test]
    fn salir_y_entrar_no_quita_el_silencio_ni_vota_uno_solo() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let b = member_as(&mut r, "b", true, false);
        r.apply(Some(a), &RoomCmd::Mute { id: b, on: true }).unwrap();
        r.remove(b);
        let b = member_as(&mut r, "b", true, false);
        assert!(r.get(b).unwrap().muted);
        r.remove(a);
        let v = VoteKind::Game { id: "x".into(), name: "X".into() };
        assert!(r.apply(Some(b), &RoomCmd::StartVote { vote: v }).is_err(), "uno solo no decide");
    }

    #[test]
    fn bloqueo_y_voto_al_reconectar() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let b = member_as(&mut r, "b", true, false);
        let _c = member_as(&mut r, "c", true, false);
        let _d = member_as(&mut r, "d", true, false);
        // 4 votantes: hacen falta 3 síes; b vota, reconecta y vuelve a votar: sigue siendo uno
        r.apply(Some(b), &RoomCmd::StartVote { vote: VoteKind::Game { id: "x".into(), name: "X".into() } }).unwrap();
        let b2 = member_as(&mut r, "b", true, false);
        r.remove(b);
        r.apply(Some(b2), &RoomCmd::Cast { yes: true }).unwrap();
        assert_eq!(r.vote.as_ref().unwrap().yes.len(), 1);
        // bloqueado: ni con otra clave de conexión
        r.apply(Some(a), &RoomCmd::Ban { id: b2 }).unwrap();
        assert!(r.banned.contains("b") && r.banned.contains("ID-b"));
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
        r.apply(Some(a), &RoomCmd::Keyboard { id: b }).unwrap();
        assert!(!r.is_spectator(b) && r.has_keyboard(b), "darle el teclado a un espectador lo pasa a jugador");
        r.apply(Some(a), &RoomCmd::Role { id: b, spectator: true }).unwrap();
        assert!(r.is_spectator(b) && r.has_keyboard(a), "de vuelta a espectador, el teclado vuelve");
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
        assert!(rx.try_iter().all(|x| !matches!(x, Relay::Voice(..))), "silenciado: su voz no llega");
        assert_eq!(r.chat.iter().filter(|c| c.contains("\"hola\"") || c.contains("\"x\"")).count(), 1, "solo su mensaje de antes de silenciarle");
    }

    #[test]
    fn votes() {
        let mut r = Room::default();
        let a = member(&mut r, "a");
        let b = member(&mut r, "b");
        let c = member(&mut r, "c");
        let game = VoteKind::Game { id: "steam:1".into(), name: "Hades".into() };
        // 3 jugadores: hacen falta 2 síes (b empieza y ya cuenta el suyo)
        assert_eq!(r.apply(Some(b), &RoomCmd::StartVote { vote: game.clone() }).unwrap(), Applied::Nothing);
        assert!(r.apply(Some(c), &RoomCmd::StartVote { vote: game.clone() }).is_err(), "una a la vez");
        assert_eq!(r.view(a, 4, false, false, 4).vote.unwrap().needed, 2);
        assert_eq!(r.apply(Some(a), &RoomCmd::Cast { yes: true }).unwrap(), Applied::VotePassed(game.clone()));
        assert!(r.vote.is_none() && r.last_vote.as_deref().unwrap().starts_with("Aprobado"));
        // tras acabar una, hay que esperar antes de empezar otra
        assert!(r.apply(Some(b), &RoomCmd::StartVote { vote: game.clone() }).unwrap_err().contains("espera"), "cooldown");
        r.vote_cool = None;
        // echar a c: votan a y b (c no); con un no ya no sale
        let kick = VoteKind::Kick { id: c, name: "c".into() };
        r.apply(Some(b), &RoomCmd::StartVote { vote: kick.clone() }).unwrap();
        assert!(r.apply(Some(c), &RoomCmd::Cast { yes: false }).is_err(), "no vota sobre sí mismo");
        r.apply(Some(a), &RoomCmd::Cast { yes: false }).unwrap();
        assert!(r.vote.is_none() && r.last_vote.as_deref().unwrap().starts_with("Rechazado"));
        r.vote_cool = None;
        r.apply(Some(b), &RoomCmd::StartVote { vote: kick }).unwrap();
        r.apply(Some(a), &RoomCmd::Cast { yes: true }).unwrap();
        assert!(r.get(c).unwrap().stop.load(std::sync::atomic::Ordering::SeqCst), "echado por votación");
        r.vote_cool = None;
        assert!(r.apply(Some(b), &RoomCmd::StartVote { vote: VoteKind::Kick { id: a, name: "a".into() } }).is_err(), "al admin no");
    }

    #[test]
    fn cmd_json() {
        let c: RoomCmd = serde_json::from_str(r#"{"op":"kick","id":3}"#).unwrap();
        assert_eq!(c, RoomCmd::Kick { id: 3 });
        assert_eq!(serde_json::to_string(&RoomCmd::RequestKeyboard).unwrap(), r#"{"op":"request_keyboard"}"#);
    }

    #[test]
    fn lobby_huecos_cola_y_reconexion() {
        let mut r = Room::default();
        r.max = 2;
        let a = member(&mut r, "a");
        let b = member(&mut r, "b");
        assert_eq!((r.slot(a), r.slot(b)), (1, 2));
        // llena: el tercero entra mirando, a la cola
        let c = member(&mut r, "c");
        assert!(r.is_spectator(c) && r.slot(c) == 0);
        assert_eq!(r.view(c, 2, false, false, 4).me().unwrap().queued, 1);
        // b se desconecta: su hueco queda guardado (c sigue en cola)
        r.remove(b);
        assert!(r.is_spectator(c));
        assert_eq!(r.view(a, 2, false, false, 4).reserved.len(), 1);
        // b vuelve: recupera J2
        let b2 = member(&mut r, "b");
        assert_eq!(r.slot(b2), 2);
        // el admin pasa a b a espectador: entra c desde la cola
        r.apply(Some(a), &RoomCmd::Role { id: b2, spectator: true }).unwrap();
        assert!(!r.is_spectator(c) && r.slot(c) == 2);
        // b pide jugar: queda pedido
        r.apply(Some(b2), &RoomCmd::WantPlay).unwrap();
        assert!(r.view(a, 2, false, false, 4).members.iter().any(|m| m.id == b2 && m.wants_play));
        // el dueño delante siempre es J1
        let mut r2 = Room::default();
        let x = member(&mut r2, "x");
        assert_eq!(r2.slot(x), 1);
        let l = member(&mut r2, LOCAL_KEY);
        assert_eq!((r2.slot(l), r2.slot(x)), (1, 2));
        assert!(r.chat.iter().any(|c| c.contains("cola")));
    }
}
