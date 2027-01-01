//! Quién puede entrar en este PC y con qué límites: permisos por niveles, horarios y minutos al día.

use super::*;

/// Desfase de la hora local respecto a UTC (segundos).
pub(super) fn local_offset_secs() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let mut d = (l.wHour as i64 * 60 + l.wMinute as i64) - (u.wHour as i64 * 60 + u.wMinute as i64);
    if l.wDay != u.wDay {
        // un día de diferencia (local por delante o por detrás)
        let ahead = (l.wDay > u.wDay && !(l.wDay > 27 && u.wDay == 1)) || (l.wDay == 1 && u.wDay > 27);
        d += if ahead { 1440 } else { -1440 };
    }
    d * 60
}

/// ¿Puede entrar (o seguir) ahora este PC1? Some(motivo) si no. `session_secs`: lo que lleva
/// la sesión actual.
pub(super) fn access_denied(c: &store::PairedClient, session_secs: u64) -> Option<String> {
    if !crate::profile::profile_cached().sharing {
        return Some("el dueño ha dejado de compartir este PC".into());
    }
    let now = store::now_secs();
    let off = local_offset_secs();
    let local = now as i64 + off;
    if let Some(w) = c.week.as_ref().filter(|w| w.len() == 7) {
        let day = &w[store::weekday(local) as usize];
        let minute = (local.rem_euclid(86_400) / 60) as u16;
        if !day.open_at(minute) {
            let today = if day.slots.is_empty() { "hoy no".to_string() } else { day.slots.iter().map(|(a, b)| format!("{}–{}", store::hhmm(*a), store::hhmm(*b))).collect::<Vec<_>>().join(", ") };
            return Some(format!("este PC no admite visitas ahora (hoy: {today})"));
        }
        if let Some(limit) = day.limit {
            let day_start = (local - local.rem_euclid(86_400) - off).max(0) as u64;
            let used: u64 = crate::profile::history().iter().filter(|r| r.key == c.noise_public && r.end > day_start).map(|r| r.end - r.start.max(day_start)).sum::<u64>() + session_secs.min(now.saturating_sub(day_start));
            if used >= limit as u64 * 60 {
                return Some(format!("ya has jugado tus {limit} min de hoy"));
            }
        }
        return None;
    }
    if !c.days.is_empty() && !c.days.contains(&store::weekday(local)) {
        const N: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];
        let list: Vec<&str> = c.days.iter().filter_map(|d| N.get(*d as usize).copied()).collect();
        return Some(format!("hoy no se puede jugar (solo: {})", list.join(", ")));
    }
    if let Some(sch) = c.schedule {
        let hour = (local.rem_euclid(86_400) / 3600) as u8;
        if !store::in_schedule(hour, sch) {
            return Some(format!("solo se puede jugar de {} a {} h", sch.0, sch.1));
        }
    }
    if let Some(limit) = c.daily_limit_min {
        let day_start = (local - local.rem_euclid(86_400) - off).max(0) as u64;
        let used: u64 = crate::profile::history()
            .iter()
            .filter(|r| r.key == c.noise_public && r.end > day_start)
            .map(|r| r.end - r.start.max(day_start))
            .sum::<u64>()
            + session_secs.min(now.saturating_sub(day_start));
        if used >= limit as u64 * 60 {
            return Some(format!("ya has jugado tus {limit} min de hoy"));
        }
    }
    None
}

/// Los emparejamientos del sistema antiguo (permisos por conexión) pasan a excepciones de esa
/// persona en el sistema de niveles (Compartir › Quién puede entrar) y se borran. Una sola vez.
pub fn migrate_legacy_clients() {
    let Ok(st) = Store::open() else { return };
    let Ok(old) = st.clients() else { return };
    if old.is_empty() {
        return;
    }
    let me = crate::account::my_name().unwrap_or_default();
    let mut p = crate::profile::profile();
    let mut moved = 0;
    for c in &old {
        let Some(user) = c.profile_name.clone().filter(|u| !u.is_empty() && !u.eq_ignore_ascii_case(&me)) else { continue };
        if p.access_ex.contains_key(&user) {
            continue;
        }
        p.access_ex.insert(
            user,
            crate::profile::PermsOver {
                blocked: false,
                desktop: Some(c.desktop),
                locked: Some(c.locked),
                multi: Some(c.multi),
                multi_max: None,
                power: Some(c.power),
                clipboard: Some(c.clipboard),
                files: Some(c.files),
                ask: Some(c.ask_each_time),
                schedule: Some(c.schedule),
                days: (!c.days.is_empty()).then(|| c.days.clone()),
                daily_min: Some(c.daily_limit_min),
                denied: (!c.denied_games.is_empty()).then(|| c.denied_games.clone()),
                week: c.week.clone(),
            },
        );
        moved += 1;
    }
    let _ = crate::profile::save_profile(&p);
    if st.save_clients(&[]).is_ok() {
        st.export_for_service();
        info!("permisos antiguos: {} conexiones pasadas a excepciones por persona ({} de ellas)", old.len(), moved);
    }
}

/// Ajustes de un PC1 (nombre, juegos permitidos, escritorio).
pub(super) fn peer_cfg(key: &str) -> Option<store::PairedClient> {
    use crate::profile::Level;
    // Permisos por niveles (Compartir este PC › Accesos): mis PCs, amigos, invitados con código;
    // con las excepciones de cada persona.
    let prof = crate::profile::profile_cached();
    let from = |device: String, user: String, p: crate::profile::Perms| store::PairedClient {
        name: device,
        noise_public: key.to_string(),
        password_hash: String::new(),
        paired_at: 0,
        alias: None,
        profile_name: Some(user),
        denied_games: p.denied,
        desktop: p.desktop,
        locked: p.locked,
        multi: p.multi,
        multi_max: p.multi_max,
        schedule: p.schedule,
        days: p.days,
        daily_limit_min: p.daily_min,
        expires_at: None,
        ask_each_time: p.ask,
        power: p.power,
        clipboard: p.clipboard,
        files: p.files,
        week: p.week,
    };
    // uno de mis PCs (misma cuenta), antes que un emparejamiento antiguo del mismo PC
    if let Some((user, device, _)) = crate::account::owner(key) {
        return crate::profile::effective(&prof, Level::Mine, &user).map(|p| from(device, user, p));
    }
    // invitado (jugar juntos): amigo o con código
    let g = crate::account::guest(key)?;
    // (quién es lo dice la identidad firmada de su PC, no el nombre que manda)
    let p = match g.friend_name() {
        // con invitación de la partida basta (solo para jugar en ella), aunque su nivel no entre
        Some(n) if g.invited => crate::profile::invited(&prof, Level::Friend, &n),
        Some(n) => crate::profile::effective(&prof, Level::Friend, &n),
        None => crate::profile::unverified(&prof, &g.user, g.invited),
    }?;
    Some(from(g.device.clone(), g.shown_user(), p))
}
