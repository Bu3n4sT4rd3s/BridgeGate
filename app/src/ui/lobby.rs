//! Lobby de jugadores (F-102): huecos J1-J4, guardados al reconectar, espectadores, cola,
//! peticiones («quiero jugar», «quiero el teclado») y estado de la partida. El mismo para el dueño
//! (Compartir este PC) y para quien entra desde otro PC (panel de la partida / overlay).

use super::*;
use crate::room::{RoomCmd, RoomView};

const AMBER: Color32 = Color32::from_rgb(230, 180, 80);
const GREEN: Color32 = Color32::from_rgb(90, 200, 120);
const BLUE: Color32 = Color32::from_rgb(110, 170, 255);

/// Confirmación pendiente de expulsar (false) o bloquear (true) a alguien.
pub(super) type KickConfirm = Option<(u32, bool, String)>;

/// Dibuja el lobby. `admin` = puedo mandar; `owner` = soy el dueño del PC (puedo todo).
/// Devuelve la orden a mandar (si se pulsa algo).
pub(super) fn lobby(ui: &mut egui::Ui, room: &RoomView, admin: bool, owner: bool, confirm: &mut KickConfirm, view: &mut Option<String>, avatars: &HashMap<String, egui::TextureHandle>) -> Option<RoomCmd> {
    let mut cmd: Option<RoomCmd> = None;
    let me = room.me();
    let me_id = room.you;
    // ---- estado de la partida
    let players = room.members.iter().filter(|m| !m.spectator).count();
    let status = match room.status.as_str() {
        "menu" => RichText::new(tx!("🔒 En el menú (mandos bloqueados)", "🔒 In the menu (controllers locked)")).color(AMBER),
        "jugando" => RichText::new(tx!("▶ Jugando a «{}»", "▶ Playing «{}»", room.game)).color(GREEN),
        _ => RichText::new(tx!("⏳ Esperando", "⏳ Waiting")).weak(),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(status.strong());
        ui.label(RichText::new(tx!("· jugadores {players}/{}{}", "· players {players}/{}{}", room.max, if room.closed { tx!(" · cerrada", " · closed") } else { String::new() })).weak());
    });
    // ---- huecos
    let max = room.max.max(players as u8).max(1);
    egui::Grid::new(ui.next_auto_id()).num_columns(2).spacing([10.0, 4.0]).show(ui, |ui| {
        for n in 1..=max {
            ui.label(RichText::new(format!("J{n}")).strong().color(BLUE));
            if let Some(m) = room.members.iter().find(|m| m.slot == n) {
                member_row(ui, room, m, admin, owner, &mut cmd, confirm, view, avatars);
            } else if let Some((_, name, secs)) = room.reserved.iter().find(|r| r.0 == n) {
                ui.label(RichText::new(tx!("{name} (reconectando · se guarda {}:{:02})", "{name} (reconnecting · kept {}:{:02})", secs / 60, secs % 60)).italics().weak());
            } else {
                ui.label(RichText::new(tx!("libre", "free")).weak());
            }
            ui.end_row();
        }
    });
    // ---- espectadores y cola
    let mut specs: Vec<_> = room.members.iter().filter(|m| m.spectator).collect();
    specs.sort_by_key(|m| if m.queued == 0 { u8::MAX } else { m.queued });
    if !specs.is_empty() {
        ui.label(RichText::new(tx!("👁 Espectadores ({}/{})", "👁 Spectators ({}/{})", specs.len(), room.max_spectators)).strong());
        for m in specs {
            ui.horizontal_wrapped(|ui| {
                member_row(ui, room, m, admin, owner, &mut cmd, confirm, view, avatars);
                if m.queued > 0 {
                    ui.label(RichText::new(tx!("· en la cola ({}.º)", "· queued (#{})", m.queued)).small().color(AMBER));
                }
            });
        }
    }
    // ---- peticiones (las ve el admin)
    if admin {
        for m in room.members.iter().filter(|m| m.id != me_id && (m.wants_play || m.wants_keyboard)) {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if m.wants_play {
                        ui.label(RichText::new(tx!("✋ «{}» quiere jugar", "✋ «{}» wants to play", m.label())).strong());
                        if ui.button(tx!("Dejarle jugar", "Let them play")).clicked() {
                            cmd = Some(RoomCmd::Role { id: m.id, spectator: false });
                        }
                    } else {
                        ui.label(RichText::new(tx!("✋ «{}» pide el teclado", "✋ «{}» asks for the keyboard", m.label())).strong());
                        if ui.button(tx!("Darle el teclado", "Give them the keyboard")).clicked() {
                            cmd = Some(RoomCmd::Keyboard { id: m.id });
                        }
                    }
                    if ui.button(tx!("Ahora no", "Not now")).clicked() {
                        cmd = Some(RoomCmd::Deny { id: m.id });
                    }
                });
            });
        }
    }
    // ---- lo que puedo pedir yo
    if let Some(m) = me {
        ui.horizontal_wrapped(|ui| {
            if m.spectator {
                if m.wants_play {
                    ui.label(RichText::new(tx!("✋ Has pedido jugar: el admin decide", "✋ You asked to play: the admin decides")).small().weak());
                } else if !admin && ui.button(tx!("✋ Quiero jugar", "✋ I want to play")).clicked() {
                    cmd = Some(RoomCmd::WantPlay);
                }
            } else if !m.keyboard {
                if m.wants_keyboard {
                    ui.label(RichText::new(tx!("✋ Has pedido el teclado", "✋ You asked for the keyboard")).small().weak());
                } else if !admin && ui.button(tx!("✋ Pedir el teclado", "✋ Ask for the keyboard")).on_hover_text(tx!("Para manejar el PC con tu teclado y ratón (por ejemplo, en menús que no van con mando)", "To use the PC with your keyboard and mouse (e.g. in menus that don't work with a controller)")).clicked() {
                    cmd = Some(RoomCmd::RequestKeyboard);
                }
                if admin && ui.button(tx!("⌨ Recuperar el teclado", "⌨ Take the keyboard back")).clicked() {
                    cmd = Some(RoomCmd::Keyboard { id: m.id });
                }
            }
            if owner && !m.admin && ui.button(tx!("👑 Volver a ser admin", "👑 Be admin again")).clicked() {
                cmd = Some(RoomCmd::Admin { id: m.id });
            }
        });
    }
    // ---- confirmación de expulsar / bloquear
    if let Some((id, ban, name)) = confirm.clone() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.label(if ban { tx!("¿Bloquear a «{name}»? No podrá volver a esta partida.", "Block «{name}»? They can't come back to this game.") } else { tx!("¿Expulsar a «{name}» de la partida?", "Kick «{name}» from the game?") });
            ui.horizontal(|ui| {
                if ui.button(if ban { tx!("Sí, bloquear", "Yes, block") } else { tx!("Sí, expulsar", "Yes, kick") }).clicked() {
                    cmd = Some(if ban { RoomCmd::Ban { id } } else { RoomCmd::Kick { id } });
                    *confirm = None;
                }
                if ui.button(tx!("Cancelar", "Cancel")).clicked() {
                    *confirm = None;
                }
            });
        });
    }
    cmd
}

/// Un jugador: su foto, iconos, nombre y su menú (botón «⋯», o clic derecho en el nombre).
fn member_row(ui: &mut egui::Ui, room: &RoomView, m: &crate::room::MemberView, admin: bool, owner: bool, cmd: &mut Option<RoomCmd>, confirm: &mut KickConfirm, view: &mut Option<String>, avatars: &HashMap<String, egui::TextureHandle>) {
    let mine = m.id == room.you;
    let mut t = String::new();
    if m.admin {
        t += "👑 ";
    }
    if m.keyboard {
        t += "⌨ ";
    }
    t += &m.label();
    if mine {
        t += &tx!(" (tú)", " (you)");
    }
    if m.muted {
        t += " 🔇";
    }
    ui.horizontal(|ui| {
        let a = avatar_circle(ui, &m.label(), avatars.get(&m.user), 26.0);
        if a.clicked() {
            *view = Some(m.user.clone());
        }
        let r = ui.add(egui::Label::new(if mine { RichText::new(t).strong() } else { RichText::new(t) }).sense(Sense::click()));
        let r = r.on_hover_text(if m.keyboard {
            tx!("⌨ Tiene el teclado y el ratón del PC", "⌨ Has the PC's keyboard and mouse")
        } else if m.spectator {
            tx!("👁 Solo mira", "👁 Only watching")
        } else {
            tx!("🎮 Juega con mando (o con su teclado como mando)", "🎮 Plays with a controller (or their keyboard as one)")
        });
        if r.double_clicked() {
            *view = Some(m.user.clone());
        }
        r.context_menu(|ui| member_menu(ui, room, m, admin, owner, cmd, confirm, view));
        ui.menu_button("⋯", |ui| member_menu(ui, room, m, admin, owner, cmd, confirm, view)).response.on_hover_text(if admin && !mine {
            tx!("Papel, teclado, admin, silenciar, expulsar…", "Role, keyboard, admin, mute, kick…")
        } else {
            tx!("Ver perfil", "See profile")
        });
    });
}

/// El menú de un jugador (lo que puedo hacer con él).
fn member_menu(ui: &mut egui::Ui, room: &RoomView, m: &crate::room::MemberView, admin: bool, owner: bool, cmd: &mut Option<RoomCmd>, confirm: &mut KickConfirm, view: &mut Option<String>) {
    let mine = m.id == room.you;
    if ui.button(tx!("👤 Ver perfil", "👤 See profile")).clicked() {
        *view = Some(m.user.clone());
        ui.close();
    }
    if mine {
        return;
    }
    if admin {
        if !m.keyboard && ui.button(tx!("⌨ Dar teclado", "⌨ Give keyboard")).clicked() {
            *cmd = Some(RoomCmd::Keyboard { id: m.id });
            ui.close();
        }
        if !m.admin && ui.button(tx!("👑 Hacer admin", "👑 Make admin")).clicked() {
            *cmd = Some(RoomCmd::Admin { id: m.id });
            ui.close();
        }
        if ui.button(if m.spectator { tx!("🎮 Pasar a jugador", "🎮 Make player") } else { tx!("👁 Pasar a espectador", "👁 Make spectator") }).clicked() {
            *cmd = Some(RoomCmd::Role { id: m.id, spectator: !m.spectator });
            ui.close();
        }
        if ui.button(if m.muted { tx!("Quitar silencio en el chat", "Unmute in chat") } else { tx!("Silenciar en el chat", "Mute in chat") }).clicked() {
            *cmd = Some(RoomCmd::Mute { id: m.id, on: !m.muted });
            ui.close();
        }
        if (owner || !m.admin) && ui.button(tx!("Expulsar…", "Kick…")).clicked() {
            *confirm = Some((m.id, false, m.label()));
            ui.close();
        }
        if (owner || !m.admin) && ui.button(tx!("Bloquear…", "Block…")).clicked() {
            *confirm = Some((m.id, true, m.label()));
            ui.close();
        }
    } else if !m.admin && room.vote.is_none() && !room.me().is_some_and(|x| x.spectator) && ui.button(tx!("🗳 Votar para echarle", "🗳 Vote to kick")).clicked() {
        *cmd = Some(RoomCmd::StartVote { vote: crate::room::VoteKind::Kick { id: m.id, name: m.label() } });
        ui.close();
    } else {
        ui.label(RichText::new(tx!("Solo el admin puede cambiar su papel", "Only the admin can change their role")).weak());
    }
}
