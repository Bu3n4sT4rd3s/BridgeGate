//! Órdenes de la sala que tocan este PC (ajustes, invitaciones, códigos) y los ajustes que manda otro PC
//! de la cuenta.

use super::*;

/// Efectos de una orden sobre la sala que van más allá de la sala (ajustes del PC2).
pub(super) fn apply_room_effect(a: crate::room::Applied) {
    use crate::room::Applied;
    match a {
        Applied::Max(m) => crate::profile::change(move |p| p.room_max = m),
        Applied::GuestsLaunch(on) => crate::profile::change(move |p| p.room_guests_launch = on),
        Applied::OthersInvite(on) => crate::profile::change(move |p| p.room_others_invite = on),
        Applied::MaxSpectators(m) => crate::profile::change(move |p| p.room_spectators = m),
        _ => {}
    }
}

/// Datos para entrar a la partida de este PC (los ve el invitado).
pub(super) fn join_info() -> Result<crate::account::JoinInfo> {
    let id = Store::open()?.identity()?;
    let pc = crate::account::my_label();
    crate::account::JoinInfo::new(&id, &pc, &win::library::status().name)
}

/// Invitación para `to` → JSON para el PC1 que la pidió (la manda él a su amigo).
pub fn make_invite(to: &str, spectator: bool) -> Result<String> {
    let join = join_info()?;
    let token = crate::account::new_invite(to, spectator);
    info!("invitación creada para «{to}»");
    Ok(serde_json::json!({ "kind": "invite", "to": to, "token": token, "join": serde_json::to_string(&join)? }).to_string())
}

/// Código de partida → JSON con el código (para enseñarlo).
pub fn make_code(minutes: u32, uses: u32, password: &str, spectator: bool) -> Result<String> {
    let code = crate::account::new_code(minutes, uses, Some(password), &join_info()?, spectator)?;
    info!("código de partida creado ({minutes} min, {uses} personas, {})", if password.is_empty() { "sin contraseña" } else { "con contraseña" });
    Ok(serde_json::json!({ "kind": "code", "code": code, "minutes": minutes, "uses": uses, "password": !password.is_empty(), "spectator": spectator }).to_string())
}

/// Ajustes enviados desde otro PC de mi usuario (solo los que vengan).
pub(super) fn apply_remote_config(json: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return };
    crate::profile::change(move |p| remote_config(p, &v));
}

pub(super) fn remote_config(p: &mut crate::profile::Profile, v: &serde_json::Value) {
    if let Some(x) = v["room_max"].as_u64() {
        p.room_max = (x as u8).clamp(1, 8);
    }
    if let Some(x) = v["room_approval"].as_u64() {
        p.room_approval = (x as u8).min(2);
    }
    if let Some(x) = v["room_guests_launch"].as_bool() {
        p.room_guests_launch = x;
    }
    if let Some(x) = v["room_others_invite"].as_bool() {
        p.room_others_invite = x;
    }
    if let Some(x) = v["privacy_screen"].as_bool() {
        p.privacy_screen = x;
    }
    if let Some(x) = v["mute_remote"].as_bool() {
        p.mute_remote = x;
    }
    if let Some(x) = v["room_spectators"].as_u64() {
        p.room_spectators = (x as u8).min(16);
    }
    if let Some(x) = v["own_pcs_direct"].as_bool() {
        p.own_pcs_direct = x;
    }
}
