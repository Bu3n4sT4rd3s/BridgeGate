//! Fase 5 del rediseño: Perfil (mío y de otros) y sus subpantallas (medallas, ranking, tareas,
//! plataformas), con los datos reales de `crate::xp` y `profile`.

use super::*;
use puente_proto::AccReq;

fn muestra() -> bool {
    std::env::var_os("PUENTE_P5_MUESTRA").is_some()
}

/// XP de ejemplo para las capturas (`PUENTE_P5_MUESTRA`).
fn sample_xp() -> serde_json::Value {
    let now = crate::store::now_secs();
    let b = |id: &str, name: &str, tier: u8, tiers: u8, ts: u64| serde_json::json!({ "id": id, "name": name, "desc": "Horas de partida con Bridge;Gate", "tier": tier, "tiers": tiers, "ts": ts, "value": 120, "next": 500 });
    let mut badges = vec![
        b("primer_puente", "Primer puente", 1, 1, now - 900),
        b("kilometros", "Kilómetros", 2, 3, now - 3600),
        b("madrugador", "Madrugador", 0, 1, 0),
        b("noctambulo", "Noctámbulo", 1, 1, now - 86400),
        b("encendido", "Encendido a distancia", 0, 1, 0),
        b("anfitrion", "Anfitrión", 3, 3, now - 7200),
        b("invitado", "Invitado", 1, 1, now - 50000),
        b("cooperativo", "Cooperativo", 1, 3, now - 60000),
        b("veterano", "Veterano", 2, 3, now - 70000),
        b("cazador", "Cazador de logros", 1, 3, now - 80000),
        b("racha", "Racha", 1, 3, now - 90000),
        b("g_shooter", "Shooters", 2, 3, now - 100000),
        b("g_terror", "Terror", 0, 3, 0),
        b("g_carreras", "Carreras", 1, 3, now - 110000),
        b("g_estrategia", "Estrategia", 0, 3, 0),
    ];
    if std::env::var_os("PUENTE_P5_33").is_some() {
        badges.insert(0, serde_json::json!({ "id": "dos_puntos_tres", "name": ":3", "desc": "Buen4sT4rd3s", "tier": 1, "tiers": 1, "ts": now, "value": 1, "next": null }));
    }
    for id in ["director", "fotografo", "mensajero", "explorador", "sala_llena", "embajador", "coleccionista", "monotematico", "variado", "retro", "maraton", "rareza", "perfeccionista", "hardcore", "multitienda", "semana_completa", "aniversario", "fundador", "probador", "g_moba", "g_lucha", "g_souls", "g_mmo", "g_supervivencia", "g_deportes", "multiplataforma", "teclado"] {
        badges.push(b(id, &id.replace('_', " "), 0, 3, 0));
    }
    let t = |text: &str, p: u64, tg: u64, done: bool, xp: u64| serde_json::json!({ "text": text, "progress": p, "target": tg, "min": false, "done": done, "xp": xp });
    serde_json::json!({
        "xp": 21865, "level": 24, "from": 20736, "to": 22500, "rank": 4, "ranks": 9, "rank_name": "Le sabes", "hours": 312, "week_xp": 1180,
        "badges": badges,
        "tasks": { "streak": 12, "bonus": 10,
            "daily": [t("Juega 30 minutos", 30, 30, true, 83), t("Haz una captura", 0, 1, false, 83), t("Juega a algo que no tocabas desde hace 7 días", 0, 1, false, 83)],
            "weekly": [t("3 horas jugando juntos", 2, 3, false, 440), t("5 juegos distintos", 5, 5, true, 440), t("Conéctate desde otro PC 3 días", 1, 3, false, 440)] },
        "ledger": [
            { "ts": now - 600, "xp": 83, "text": "Tarea del día: Juega 30 minutos" },
            { "ts": now - 800, "xp": 64, "text": "Partida en PC-Salón" },
            { "ts": now - 900, "xp": 50, "text": "Medalla Kilómetros · plata" },
            { "ts": now - 9000, "xp": 134, "text": "Horas en Hollowsea (Steam)" },
            { "ts": now - 86400 - 100, "xp": 440, "text": "Tarea de la semana: 5 juegos distintos" },
            { "ts": now - 86400 - 3000, "xp": 75, "text": "Logros de Steam ×5" },
        ],
        "platforms": { "steam": { "status": "ok", "name": "vela_nocturna", "verified": true, "last_sync": now - 720, "games": 248, "hours": 1920, "ach": 3410, "xp": 18420 }, "ra": null, "stores": { "Steam": 248, "Epic": 31, "GOG": 12 } },
        "hide_rank": false, "hide_platforms": false,
    })
}

fn sample_rank(tab: usize) -> serde_json::Value {
    let names = ["Nocturno_77", "Kaira", "Bruma.exe", "Torrente", "Mirlo", "Oso_polar", "Zafiro", "Pelusa", "Cormorán", "JUGADOR", "Hueco"];
    let rows: Vec<serde_json::Value> = names.iter().enumerate().map(|(i, n)| {
        let pos = if i >= 8 { 1275 + i as u64 } else { i as u64 + 1 };
        let xp = if tab == 1 { 4000 - i as u64 * 300 } else { 412880 - i as u64 * 34000 };
        let lvl = if i >= 8 { 30 } else { 100 - i as u64 * 3 };
        serde_json::json!({ "pos": pos, "user": n, "xp": xp, "level": lvl, "rank": if i >= 8 { 5 } else if i == 0 { 9 } else { 8 }, "me": *n == "JUGADOR", "hidden": false })
    }).collect();
    serde_json::json!({ "rows": rows })
}

/// «HOY», «AYER», «LUN»… de una fecha.
fn day_label(ts: u64) -> String {
    let off = crate::xp::utc_offset();
    let day = |t: u64| (t as i64 + off).div_euclid(86400);
    let (d, today) = (day(ts), day(crate::store::now_secs()));
    let en = p5::en();
    match today - d {
        0 => if en { "today".into() } else { "hoy".into() },
        1 => if en { "yesterday".into() } else { "ayer".into() },
        n if n < 7 => {
            let wd = ((d + 3).rem_euclid(7)) as usize;
            (if en { ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] } else { ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"] })[wd].to_string()
        }
        _ => profile::ago(ts),
    }
}

fn hhmm(ts: u64) -> String {
    let s = (ts as i64 + crate::xp::utc_offset()).rem_euclid(86400);
    format!("{:02}:{:02}", s / 3600, s % 3600 / 60)
}

/// (muestra) la ventana del marco se abre una sola vez.
static MUESTRA_MARCO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn xp_of(user: &str) -> Option<std::sync::Arc<serde_json::Value>> {
    crate::xp::get(user).or_else(|| muestra().then(|| std::sync::Arc::new(sample_xp())))
}

impl App {
    /// Vuelta de una subpantalla al perfil, con su entrada (antes aparecía de golpe).
    fn psub_back(&mut self) {
        self.p5_psub = 0;
        if let Some(p) = self.p5_perfil.as_mut() {
            p.replay();
        }
        p5::sfx::play("volver");
    }

    /// P-50/51 y subpantallas. `other` = perfil de otra persona.
    pub(super) fn perfil_p5_screen(&mut self, ui: &mut egui::Ui, other: Option<String>) {
        let ctx = ui.ctx().clone();
        self.crop_window(&ctx);
        let me = crate::account::my_name().unwrap_or_else(|| if muestra() { "JUGADOR".into() } else { self.prof.name.clone() });
        let user = other.clone().unwrap_or_else(|| me.clone());
        let input = self.p5_prev == self.screen && self.p5_sweep.is_none();
        let notices = self.notice_count();
        // (capturas: abrir Medallas con la «:3» elegida)
        static M33: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if std::env::var("PUENTE_P5_33").as_deref() == Ok("medallas") && !M33.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.p5_psub = 1;
            self.p5_medal_focus = Some("dos_puntos_tres".into());
        }
        match self.p5_psub {
            1 => return self.medallas_p5(ui, &user, other.is_none(), input, notices),
            2 if other.is_none() => return self.ranking_p5(ui, input, notices),
            3 if other.is_none() => return self.tareas_p5(ui, input, notices),
            4 if other.is_none() => {
                p5::focus_nav();
                return self.plataformas_p5(ui, input, notices);
            }
            // (en el perfil de otro, no se toca: volviendo al ranking, la transición lo pinta un
            // momento con el 2 ya puesto, y ponerlo a 0 llevaba al perfil en vez de al ranking)
            _ if other.is_none() => self.p5_psub = 0,
            _ => {}
        }
        if self.p5_fav.is_none() {
            p5::focus_nav(); // (sin flechas propias: el mando mueve el foco por los botones; Medallas y Ranking tienen las suyas)
        }
        use p5::perfil::{Action, Badge, Data, Xp};
        let x = xp_of(if other.is_some() { &user } else { "" });
        let xp = x.as_ref().map(|x| Xp {
            level: x["level"].as_u64().unwrap_or(1),
            xp: x["xp"].as_u64().unwrap_or(0),
            from: x["from"].as_u64().unwrap_or(0),
            to: x["to"].as_u64().unwrap_or(1),
            rank: x["rank"].as_u64().unwrap_or(1) as usize,
            ranks: x["ranks"].as_u64().unwrap_or(9) as usize,
            rank_name: x["rank_name"].as_str().unwrap_or("").to_string(),
        });
        let all: Vec<serde_json::Value> = x.as_ref().and_then(|x| x["badges"].as_array().cloned()).unwrap_or_default();
        let secret = |b: &serde_json::Value| b["group"] == "saga" && b["tier"].as_u64().unwrap_or(0) == 0 || b["id"].as_str().is_some_and(|i| i.starts_with("s_")) && b["tier"].as_u64().unwrap_or(0) == 0;
        let mut got: Vec<&serde_json::Value> = all.iter().filter(|b| b["tier"].as_u64().unwrap_or(0) > 0).collect();
        got.sort_by_key(|b| std::cmp::Reverse(b["ts"].as_u64().unwrap_or(0)));
        // expositor: las fijadas (en su orden); si no hay ninguna, las más recientes
        let pinned: Vec<String> = if other.is_some() {
            crate::account::public_profile(&user).and_then(|p| p.json["showcase"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())).unwrap_or_default()
        } else {
            self.prof.card.showcase.clone()
        };
        let shown_pins: Vec<&serde_json::Value> = pinned.iter().filter_map(|id| got.iter().find(|b| b["id"].as_str() == Some(id.as_str())).copied()).collect();
        let earned = got.len();
        if !shown_pins.is_empty() {
            got.retain(|b| shown_pins.iter().any(|p| std::ptr::eq(*p, *b)));
            got.sort_by_key(|b| shown_pins.iter().position(|p| std::ptr::eq(*p, *b)));
        }
        let badges: Vec<Badge> = got.iter().take(6).map(|b| Badge { id: b["id"].as_str().unwrap_or("").into(), name: b["name"].as_str().unwrap_or("").into(), tier: b["tier"].as_u64().unwrap_or(0) as u8, tiers: b["tiers"].as_u64().unwrap_or(1) as u8 }).collect();
        let badge_count = (earned, all.iter().filter(|b| !secret(b)).count());
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };

        let (data_name, phrase, status, online, avatar, banner, favs, stats, week, activity, partners, friend, blocked, wake, sessions);
        if other.is_none() {
            data_name = if muestra() && crate::account::my_name().is_none() { "Jugador".into() } else { self.prof.name.clone() };
            phrase = self.prof.card.phrase.clone();
            let gs = backend::game_status();
            let playing = matches!(gs.state.as_str(), "abriendo" | "jugando");
            status = if playing && self.prof.card.show_game { t(&format!("jugando · {}", gs.name), &format!("playing · {}", gs.name)) } else { t("en línea", "online") };
            online = true;
            let (my_a, my_b) = self.my_images();
            avatar = my_a.and_then(|b| self.bytes_tex(&ctx, format!("mi_foto:{}", self.banner_rev), &b));
            banner = my_b.and_then(|b| self.bytes_tex(&ctx, format!("mi_banner:{}", self.banner_rev), &b));
            // favoritos: los 3 huecos que elige el usuario
            let mut slots = self.prof.card.favorites();
            if muestra() && slots.iter().all(|s| s.is_empty()) {
                slots = ["Iron Tide".into(), "Ashfall".into(), String::new()];
            }
            // (todo esto se recalculaba en cada fotograma —135 juegos de tus cuentas, historial,
            // tiempos del disco— y tu perfil iba a 18 FPS: ahora se guarda 2 s)
            let fresh = self.p5_own_cache.as_ref().is_some_and(|c| c.0.elapsed() < Duration::from_secs(2) && c.1 == slots);
            if !fresh {
                let acc = self.account_games();
                profile::LIBRARY_COUNT.store(self.local_all.len() + acc.len(), std::sync::atomic::Ordering::Relaxed);
                let fav_src: Vec<Option<(String, u64, FavTex)>> = slots.iter().map(|name| {
                    if name.is_empty() {
                        return None;
                    }
                    if let Some(g) = self.local.iter().find(|g| g.name == *name) {
                        return Some((name.clone(), profile::playtime(&g.id).0 / 3600, FavTex::Local(g.id.clone())));
                    }
                    // (de tu cuenta, sin instalar: sus horas de la plataforma y su carátula por nombre)
                    if let Some(a) = acc.iter().find(|g| g.name == *name) {
                        return Some((name.clone(), a.played / 3600, FavTex::Acc(Box::new(a.clone()))));
                    }
                    Some((name.clone(), 0, FavTex::None))
                }).collect();
                let st = profile::stats_json(&me);
                let hours = x.as_ref().and_then(|x| x["hours"].as_u64()).unwrap_or(0).max(st["hours"].as_u64().unwrap_or(0));
                let sample = serde_json::json!({ "sessions": 146, "games": 23, "bg_hours": 188 });
                let st = if muestra() && st["sessions"].as_u64().unwrap_or(0) == 0 { &sample } else { &st };
                let stats = vec![
                    (t("horas jugadas", "hours played"), thousands_es(hours)),
                    (t("sesiones", "sessions"), st["sessions"].as_u64().unwrap_or(0).to_string()),
                    (t("juegos", "games"), st["games"].as_u64().unwrap_or(0).to_string()),
                    (t("horas con Bridge;Gate", "hours with Bridge;Gate"), thousands_es(st["bg_hours"].as_u64().unwrap_or(0))),
                ];
                // horas por día de esta semana (de mis partidas)
                let off = crate::xp::utc_offset();
                let now = crate::store::now_secs() as i64 + off;
                let today = now.div_euclid(86400);
                let monday = today - (today + 3).rem_euclid(7);
                let mut w = vec![0f32; 7];
                let list = profile::my_sessions(&me);
                for (start, d, ..) in &list {
                    let day = (*start as i64 + off).div_euclid(86400);
                    if day >= monday && day < monday + 7 {
                        w[(day - monday) as usize] += *d as f32 / 3600.0;
                    }
                }
                if muestra() && w.iter().all(|v| *v == 0.0) {
                    w = vec![0.4, 1.2, 0.2, 0.1, 1.4, 2.6, 1.6];
                }
                let activity = x.as_ref().and_then(|x| x["ledger"].as_array().cloned()).unwrap_or_default().iter().take(4).map(|e| (day_label(e["ts"].as_u64().unwrap_or(0)), format!("{} · +{} XP", e["text"].as_str().unwrap_or(""), e["xp"].as_u64().unwrap_or(0)))).collect::<Vec<_>>();
                let mut pp: Vec<String> = st["partners"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                if pp.is_empty() && muestra() {
                    pp = vec!["Lucía".into(), "Ana".into(), "Teo".into()];
                }
                let sessions = list.iter().take(200).map(|(start, d, pc, games, players)| {
                    let place = if pc.is_empty() { t("En este PC", "On this PC") } else { t(&format!("En «{pc}»"), &format!("On «{pc}»")) };
                    let what = if games.is_empty() { place } else { format!("{place} · {}", games.join(", ")) };
                    p5::sesiones::Fila { start: *start, what, dur: profile::duration_text((*d).max(60)), who: if players.is_empty() { t("solo", "alone") } else { players.join(", ") } }
                }).collect::<Vec<_>>();
                let sessions = p5::sesiones::muestra().unwrap_or(sessions);
                self.p5_own_cache = Some(Box::new((std::time::Instant::now(), slots.clone(), OwnCache { fav_src, stats, week: w, activity, partners: pp, sessions })));
            }
            let c = self.p5_own_cache.take().unwrap();
            favs = c.2.fav_src.iter().map(|f| {
                f.as_ref().map(|(name, h, src)| {
                    let tex = match src {
                        FavTex::Local(id) => self.local_tex(&ctx, id),
                        FavTex::Acc(g) => self.any_tex(&ctx, g),
                        FavTex::None => None,
                    };
                    (name.clone(), *h, tex)
                })
            }).collect::<Vec<_>>();
            stats = c.2.stats.clone();
            week = c.2.week.clone();
            activity = c.2.activity.clone();
            partners = c.2.partners.clone();
            sessions = c.2.sessions.clone();
            self.p5_own_cache = Some(c);
            friend = false;
            blocked = false;
            wake = Vec::new();
        } else {
            let pp = crate::account::public_profile(&user);
            let json = pp.as_ref().map(|p| p.json.clone()).unwrap_or(serde_json::Value::Null);
            if pp.is_none() {
                ctx.request_repaint_after(Duration::from_millis(300));
            }
            data_name = json["name"].as_str().unwrap_or("").to_string();
            phrase = json["phrase"].as_str().unwrap_or("").to_string();
            let info = crate::account::info();
            let f = info.as_ref().and_then(|i| i.friends.iter().find(|f| f.name.eq_ignore_ascii_case(&user)).cloned());
            let on = f.as_ref().is_some_and(|f| f.devices.iter().any(|d| d.online));
            let playing = json["playing"].as_str().unwrap_or("");
            status = if !playing.is_empty() { t(&format!("jugando · {playing}"), &format!("playing · {playing}")) } else if on { t("en línea", "online") } else if f.is_some() { t("desconectado", "offline") } else { t("perfil público", "public profile") };
            online = on;
            avatar = pp.as_ref().and_then(|p| p.avatar.clone().map(|b| (b, p.version))).and_then(|(b, v)| self.bytes_tex(&ctx, format!("perfil:{user}:a:{v}"), &b));
            banner = pp.as_ref().and_then(|p| p.banner.clone().map(|b| (b, p.version))).and_then(|(b, v)| self.bytes_tex(&ctx, format!("perfil:{user}:b:{v}"), &b));
            let mut list: Vec<String> = json["fav_games"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if list.is_empty() {
                list.extend(json["fav_game"].as_str().filter(|f| !f.is_empty()).map(String::from));
            }
            favs = list.into_iter().take(3).map(|n| Some((n, 0, None))).collect();
            let s = &json["stats"];
            let mut v = Vec::new();
            // (lo que publica su perfil son solo las horas con Bridge;Gate: las de sus cuentas —Steam,
            // Epic, fuera de la app— vienen del servidor de XP; salvo que haya ocultado sus horas)
            if let Some(h) = s["hours"].as_u64() {
                // (sus horas de Steam/Epic llegan un momento después: mientras, «…» en vez de un 0)
                let shown = match x.as_ref() {
                    Some(x) => thousands_es(x["hours"].as_u64().unwrap_or(0).max(h)),
                    None if h == 0 => "...".to_string(),
                    None => thousands_es(h),
                };
                v.push((t("horas jugadas", "hours played"), shown));
            }
            if let Some(n) = s["sessions"].as_u64() {
                v.push((t("sesiones", "sessions"), n.to_string()));
            }
            if let Some(g) = s["games"].as_u64() {
                v.push((t("juegos", "games"), g.to_string()));
            }
            // (antes el nivel; las versiones viejas no publican estas horas: «—»)
            if s["hours"].is_u64() {
                v.push((t("horas con Bridge;Gate", "hours with Bridge;Gate"), s["bg_hours"].as_u64().map(thousands_es).unwrap_or_else(|| "—".into())));
            }
            stats = v;
            week = Vec::new();
            activity = Vec::new();
            partners = s["partners"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            friend = f.is_some();
            blocked = info.as_ref().is_some_and(|i| i.blocked.iter().any(|b| b.eq_ignore_ascii_case(&user)));
            wake = f.map(|f| f.devices.iter().filter(|d| !d.online && d.wake).map(|d| (d.id.clone(), d.label.clone())).collect()).unwrap_or_default();
            sessions = Vec::new();
        }
        let data = Data {
            mine: other.is_none(),
            user: user.clone(),
            name: data_name,
            phrase,
            status,
            online,
            avatar: avatar.as_ref(),
            banner: banner.as_ref(),
            xp,
            favs,
            stats,
            week,
            badges,
            badge_count,
            activity,
            partners,
            notices,
            friend,
            blocked,
            wake,
            sessions,
        };
        // filas de edición
        let mut keys: Vec<&str> = Vec::new();
        let mut rows: Vec<p5::form::Row> = Vec::new();
        use p5::form::Row;
        let editing = self.p5_perfil.as_ref().is_some_and(|p| p.editing && p.user == user);
        if editing {
            let mut add = |k: &'static str, r: Row| {
                keys.push(k);
                rows.push(r);
            };
            add("", Row::Group(t("PERFIL", "PROFILE")));
            add("name", Row::Text { title: t("Nombre", "Name"), help: t("El que ven los demás", "The one others see"), value: self.prof.name.clone(), hint: String::new() });
            add("phrase", Row::Text { title: t("Frase", "Phrase"), help: t("80 caracteres como mucho", "80 characters at most"), value: self.prof.card.phrase.clone(), hint: t("¿Una partidita?", "Up for a game?") });
            add("photo", Row::Button { title: t("Foto", "Photo"), help: t("Puedes moverla y hacer zoom; vale un GIF", "You can move and zoom it; GIFs work"), label: t("CAMBIAR…", "CHANGE…") });
            let (my_a, my_b) = self.my_images();
            if my_a.is_some() {
                add("photo_x", Row::Button { title: t("Quitar la foto", "Remove the photo"), help: String::new(), label: t("QUITAR", "REMOVE") });
            }
            add("banner", Row::Button { title: t("Fondo", "Banner"), help: t("La imagen del cartel de arriba", "The image at the top"), label: t("CAMBIAR…", "CHANGE…") });
            if my_b.is_some() {
                add("banner_x", Row::Button { title: t("Quitar el fondo", "Remove the banner"), help: String::new(), label: t("QUITAR", "REMOVE") });
            }
            add("", Row::Group(t("ASPECTO", "LOOK")));
            let fname = match self.prof.card.frame { 1 => t("DE UN COLOR", "ONE COLOR"), 2 => t("SIN MARCO", "NO FRAME"), 3 => t("DEL RANGO", "RANK"), _ => t("DEGRADADO", "GRADIENT") };
            add("frame", Row::Button { title: t("Marco", "Frame"), help: t("Sin marco, de un color, degradado con tu foto o el de tu rango", "No frame, one color, a gradient from your photo or your rank's"), label: format!("{fname} · {}", t("CAMBIAR…", "CHANGE…")) });
            let favs = self.prof.card.favorites();
            for (i, k) in ["fav0", "fav1", "fav2"].into_iter().enumerate() {
                let label = if favs[i].is_empty() { t("+ ELEGIR FAVORITO", "+ PICK A FAVORITE") } else { favs[i].to_uppercase() };
                add(k, Row::Button { title: t(&format!("Favorito {}", i + 1), &format!("Favorite {}", i + 1)), help: t("Enter abre tus juegos para elegir uno", "Enter opens your games to pick one"), label });
            }
            add("", Row::Group(t("QUÉ SE VE EN MI PERFIL", "WHAT MY PROFILE SHOWS")));
            add("show_game", Row::Switch { title: t("A qué estoy jugando", "What I'm playing"), help: t("Si lo quitas, nadie lo verá (tampoco tus amigos)", "If off, nobody sees it (not even friends)"), on: self.prof.card.show_game });
            for (k, es, en) in [("hours", "Horas jugadas", "Hours played"), ("games", "Mis juegos", "My games"), ("sessions", "Sesiones", "Sessions"), ("partners", "Con quién juego más", "Who I play with most"), ("fav_game", "Mi juego favorito", "My favorite game")] {
                let on = !self.prof.card.hide.iter().any(|h| h == k);
                add(k, Row::Switch { title: t(es, en), help: String::new(), on });
            }
        }
        let atlas = self.p5_atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        let scr = self.p5_perfil.get_or_insert_with(|| Box::new(p5::perfil::Perfil::new(&ctx, &user)));
        if scr.user != user {
            **scr = p5::perfil::Perfil::new(&ctx, &user);
        }
        if let Some(slot) = scr.edit_focus.take() {
            if let Some(i) = keys.iter().position(|k| *k == ["fav0", "fav1", "fav2"][slot.min(2)]) {
                scr.form.sel = i;
            }
            // (hueco vacío pulsado en el perfil: directamente a elegir)
            self.p5_fav = Some(p5::favorito::Favorito::new(slot.min(2)));
        }
        if std::env::var_os("PUENTE_P5_MARCO").is_some() && self.p5_marco.is_none() && !MUESTRA_MARCO.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.p5_marco = Some(p5::marco::Marco::new(1, [0xE8, 0xC5, 0x47]));
        }
        let marco_open = self.p5_marco.is_some() || self.p5_fav.is_some();
        let (act, ev) = scr.ui(ui, &data, atlas, &mut rows, input && !marco_open && self.crop.is_none());
        let (act, ev) = if marco_open { (None, None) } else { (act, ev) };
        if self.p5_fav.is_some() {
            self.fav_picker(&ctx);
        }
        if marco_open {
            if let Some(o) = self.p5_marco.as_mut().and_then(|m| m.ui(&ctx, ctx.content_rect(), [0xF1, 0xF0, 0xEC])) {
                if let p5::marco::Out::Save(frame, color) = o {
                    self.prof.card.frame = frame;
                    self.prof.card.accent = color;
                    self.profile_edited();
                }
                self.p5_marco = None;
            }
        }
        if let Some((i, e)) = ev {
            let before = (self.prof.name.clone(), self.prof.card.clone());
            let key = keys.get(i).copied().unwrap_or("");
            match (&rows[i], key) {
                (Row::Text { value, .. }, "name") => self.prof.name = value.clone(),
                (Row::Text { value, .. }, "phrase") => self.prof.card.phrase = value.chars().take(80).collect(),
                (_, "photo") if e == p5::form::Ev::Pressed => {
                    if let Some(d) = pick_image() {
                        self.open_crop(d, false);
                    }
                }
                (_, "photo_x") => {
                    profile::clear_avatar();
                    self.avatar = None;
                    self.banner_rev += 1;
                    self.profile_edited();
                }
                (_, "banner") if e == p5::form::Ev::Pressed => {
                    if let Some(d) = pick_image() {
                        self.open_crop(d, true);
                    }
                }
                (_, "banner_x") => {
                    profile::clear_banner();
                    self.banner_rev += 1;
                    self.profile_edited();
                }
                (_, "frame") if e == p5::form::Ev::Pressed => {
                    self.p5_marco = Some(p5::marco::Marco::new(self.prof.card.frame, self.prof.card.accent));
                    p5::sfx::play("abrir");
                }
                (_, k) if k.starts_with("fav") && k.len() == 4 && e == p5::form::Ev::Pressed => {
                    self.p5_fav = Some(p5::favorito::Favorito::new((k.as_bytes()[3] - b'0') as usize));
                }
                (Row::Switch { on, .. }, "show_game") => self.prof.card.show_game = *on,
                (Row::Switch { on, .. }, k) => {
                    self.prof.card.hide.retain(|h| h != k);
                    if !on {
                        self.prof.card.hide.push(k.to_string());
                    }
                }
                _ => {}
            }
            if (self.prof.name.clone(), self.prof.card.clone()) != before {
                let _ = profile::save_profile(&self.prof);
                self.profile_edited();
            }
        }
        match act {
            None | Some(Action::EditDone) => {}
            Some(Action::Notices) => self.p5_notices_req = true,
            Some(Action::Back) => {
                let to_rank = other.as_ref().is_some_and(|o| self.profile_from_rank.as_deref() == Some(o.to_lowercase().as_str()));
                self.profile_from_rank = None;
                if to_rank {
                    p5::sfx::play("volver");
                    self.screen = Screen::Profile;
                    self.p5_psub = 2;
                } else {
                    self.screen = if other.is_some() { Screen::Friends } else { Screen::Menu };
                }
            }
            Some(Action::Sub(s)) => {
                self.p5_psub = s;
                p5::sfx::play("abrir");
            }
            Some(Action::Reorder(ids)) => {
                // (el expositor pasa a ser estas, en este orden; si había más fijadas, detrás)
                let mut s = ids;
                for p in &self.prof.card.showcase {
                    if !s.contains(p) && s.len() < 6 {
                        s.push(p.clone());
                    }
                }
                self.prof.card.showcase = s;
                self.profile_edited();
            }
            Some(Action::Medal(id)) => {
                self.p5_psub = 1;
                self.p5_medal_focus = Some(id);
                p5::sfx::play("abrir");
            }
            Some(Action::AddFriend) => crate::account::send(AccReq::FriendAdd { name: user.clone() }),
            Some(Action::RemoveFriend) => crate::account::send(AccReq::FriendRemove { name: user.clone() }),
            Some(Action::Block) => crate::account::send(AccReq::Block { name: user.clone() }),
            Some(Action::Unblock) => crate::account::send(AccReq::Unblock { name: user.clone() }),
            Some(Action::Wake(d)) => crate::account::send(AccReq::Wake { device: d, delay_secs: 0 }),
            Some(Action::Permissions) => {
                self.person_from_profile = true;
                self.screen = Screen::Person(user.clone());
            }
        }
    }

    fn medallas_p5(&mut self, ui: &mut egui::Ui, user: &str, mine: bool, input: bool, notices: usize) {
        let ctx = ui.ctx().clone();
        let x = xp_of(if mine { "" } else { user });
        let badges: Vec<p5::medallas::Badge> = x.as_ref().and_then(|x| x["badges"].as_array().cloned()).unwrap_or_default().iter().map(|b| p5::medallas::Badge {
            id: b["id"].as_str().unwrap_or("").into(),
            name: b["name"].as_str().unwrap_or("").into(),
            desc: b["desc"].as_str().unwrap_or("").into(),
            tier: b["tier"].as_u64().unwrap_or(0) as u8,
            tiers: b["tiers"].as_u64().unwrap_or(1) as u8,
            value: b["value"].as_u64().unwrap_or(0),
            next: b["next"].as_u64(),
            unit: b["unit"].as_str().unwrap_or("").into(),
        }).collect();
        if x.is_none() {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
        let rank = x.as_ref().and_then(|x| x["rank"].as_u64()).unwrap_or(1) as usize;
        let pinned = if mine { self.prof.card.showcase.clone() } else { Vec::new() };
        let d = p5::medallas::Data { badges, level: x.as_ref().and_then(|x| x["level"].as_u64()).unwrap_or(1), rank, notices, mine, who: user.to_string(), pinned };
        let atlas = self.p5_atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        let scr = self.p5_medallas.get_or_insert_with(|| Box::new(p5::medallas::Medallas::new(&ctx, rank)));
        if let Some(id) = self.p5_medal_focus.take() {
            scr.focus = Some(id);
        }
        let back = scr.ui(ui, &d, atlas, input);
        if let Some(id) = scr.pin.take() {
            // fijar o quitar del expositor del perfil (se guarda y se publica para los amigos)
            let s = &mut self.prof.card.showcase;
            if let Some(i) = s.iter().position(|p| *p == id) {
                s.remove(i);
            } else if s.len() < 6 {
                s.push(id);
            }
            self.profile_edited();
        }
        if back {
            self.psub_back();
            self.p5_medallas = None;
        }
    }

    fn ranking_p5(&mut self, ui: &mut egui::Ui, input: bool, notices: usize) {
        let ctx = ui.ctx().clone();
        let tab = self.p5_ranking.as_ref().map(|r| r.tab).unwrap_or(0);
        let kind = ["@global", "@semanal", "@amigos"][tab];
        let r = crate::xp::get(kind).or_else(|| muestra().then(|| std::sync::Arc::new(sample_rank(tab))));
        let seen = profile::rank_seen(kind);
        let rows: Option<Vec<p5::ranking::RRow>> = r.map(|r| r["rows"].as_array().cloned().unwrap_or_default().iter().take(110).map(|row| p5::ranking::RRow {
            trend: if muestra() && seen.is_empty() { [0, 0, 0, 1, -1, 1, 0, -1, 1, 0, -1][(row["pos"].as_u64().unwrap_or(0) as usize) % 11] } else { seen.get(row["user"].as_str().unwrap_or("")).map(|old| (*old as i64 - row["pos"].as_u64().unwrap_or(0) as i64).signum() as i8).unwrap_or(0) },
            pos: row["pos"].as_u64().unwrap_or(0),
            user: row["user"].as_str().unwrap_or("").into(),
            xp: row["xp"].as_u64().unwrap_or(0),
            level: row["level"].as_u64().unwrap_or(1),
            rank: row["rank"].as_u64().unwrap_or(1) as usize,
            me: row["me"].as_bool().unwrap_or(false),
            hidden: row["hidden"].as_bool().unwrap_or(false),
        }).collect());
        // (se guarda lo visto al salir de la pantalla: las flechas comparan con la visita anterior)
        if let Some(rs) = &rows {
            self.p5_rank_now = Some((kind.to_string(), rs.iter().map(|r| (r.user.clone(), r.pos)).collect()));
        }
        let hide = xp_of("").and_then(|x| x["hide_rank"].as_bool()).unwrap_or(false);
        let scroll = self.p5_ranking.as_ref().map(|r| r.scroll).unwrap_or(0);
        let (mut avatars, mut banners) = (std::collections::HashMap::new(), std::collections::HashMap::new());
        for u in p5::ranking::visible_users(rows.as_deref().unwrap_or(&[]), scroll) {
            if let Some(t) = self.user_avatar_tex(&ctx, &u) {
                avatars.insert(u.clone(), t);
            }
            if let Some(t) = self.user_banner_tex(&ctx, &u) {
                banners.insert(u, t);
            }
        }
        let d = p5::ranking::Data { rows, hide, notices, avatars, banners };
        let atlas = self.p5_atlas.get_or_insert_with(|| p5::medalla::Atlas::new(&ctx));
        let scr = self.p5_ranking.get_or_insert_with(|| Box::new(p5::ranking::Ranking::new(&ctx)));
        let act = scr.ui(ui, &d, atlas, input);
        if act.as_ref().is_some_and(|a| !matches!(a, p5::ranking::Action::Hide(_))) && !muestra() {
            if let Some((k, m)) = self.p5_rank_now.take() {
                profile::set_rank_seen(&k, m);
            }
        }
        match act {
            None | Some(p5::ranking::Action::Tab(_)) => {}
            Some(p5::ranking::Action::Back) => {
                self.psub_back();
                self.p5_ranking = None;
            }
            Some(p5::ranking::Action::Hide(h)) => crate::xp::command("privacidad", "", "rank", h),
            Some(p5::ranking::Action::Profile(u)) => {
                self.p5_psub = 0;
                // (al salir de su perfil se vuelve al ranking, no a amigos)
                self.profile_from_rank = Some(u.to_lowercase());
                self.open_profile(u);
            }
        }
    }

    fn tareas_p5(&mut self, ui: &mut egui::Ui, input: bool, notices: usize) {
        let ctx = ui.ctx().clone();
        let x = xp_of("").unwrap_or_default();
        let task = |v: &serde_json::Value| p5::tareas::Task {
            text: v["text"].as_str().unwrap_or("").into(),
            progress: v["progress"].as_u64().unwrap_or(0),
            target: v["target"].as_u64().unwrap_or(1),
            min: v["min"].as_bool().unwrap_or(false),
            done: v["done"].as_bool().unwrap_or(false),
            xp: v["xp"].as_u64().unwrap_or(0),
        };
        let tk = &x["tasks"];
        let d = p5::tareas::Data {
            streak: tk["streak"].as_u64().unwrap_or(0),
            bonus: tk["bonus"].as_u64().unwrap_or(0),
            daily: tk["daily"].as_array().map(|a| a.iter().map(task).collect()).unwrap_or_default(),
            weekly: tk["weekly"].as_array().map(|a| a.iter().map(task).collect()).unwrap_or_default(),
            ledger: x["ledger"].as_array().cloned().unwrap_or_default().iter().map(|e| {
                let ts = e["ts"].as_u64().unwrap_or(0);
                (day_label(ts), e["xp"].as_u64().unwrap_or(0), e["text"].as_str().unwrap_or("").to_string(), hhmm(ts))
            }).collect(),
            week_xp: x["week_xp"].as_u64().unwrap_or(0),
            notices,
        };
        let scr = self.p5_tareas.get_or_insert_with(|| Box::new(p5::tareas::Tareas::new(&ctx)));
        if scr.ui(ui, &d, input) {
            self.psub_back();
            self.p5_tareas = None;
        }
    }

    fn plataformas_p5(&mut self, ui: &mut egui::Ui, input: bool, notices: usize) {
        use p5::plataformas::{Action, Plat, State};
        let ctx = ui.ctx().clone();
        let t = |es: &str, en: &str| if p5::en() { en.to_string() } else { es.to_string() };
        let x = xp_of("").unwrap_or_default();
        let pl = &x["platforms"];
        let det = crate::xp::detected();
        let ago = |ts: u64| if ts == 0 { t("aún no", "not yet") } else { profile::ago(ts) };
        let mut items = Vec::new();
        // Steam
        let st = &pl["steam"];
        if st.is_null() {
            let found = det.as_ref().and_then(|d| d.steam.clone());
            items.push(Plat {
                key: "steam".into(),
                name: "Steam".into(),
                user: found.as_ref().map(|f| f.1.clone()).unwrap_or_default(),
                state: if found.is_some() { State::Found } else { State::NotConnected },
                source: t("se conecta con el inicio de sesión oficial de Steam", "connects with Steam's official sign-in"),
                big: vec![],
                rows: vec![(t("Qué suma", "What it adds"), t("horas, juegos y logros", "hours, games and achievements"))],
                note: t("UNA CUENTA, UN JUGADOR · Tu perfil y los detalles de juegos de Steam tienen que ser públicos.", "ONE ACCOUNT, ONE PLAYER · Your Steam profile and game details must be public."),
                buttons: if found.is_some() { vec![(t("CONECTAR LA ENCONTRADA", "CONNECT THE ONE FOUND"), "link_found".into()), (t("OTRA CUENTA", "ANOTHER ACCOUNT"), "steam_link".into())] } else { vec![(t("CONECTAR STEAM", "CONNECT STEAM"), "steam_link".into())] },
            });
        } else {
            let status = st["status"].as_str().unwrap_or("");
            let (state, note) = match status {
                "ok" => (State::Connected, t("UNA CUENTA, UN JUGADOR · Esta cuenta de Steam solo puede estar en una cuenta de Bridge;Gate.", "ONE ACCOUNT, ONE PLAYER · This Steam account can only be in one Bridge;Gate account.")),
                "privado" => (State::Problem, t("TU PERFIL DE STEAM ES PRIVADO · En Steam › Perfil › Editar perfil › Privacidad, pon «Perfil» y «Detalles de juegos» en Público.", "YOUR STEAM PROFILE IS PRIVATE · In Steam › Profile › Edit profile › Privacy, set «Profile» and «Game details» to Public.")),
                "sincronizando" => (State::Syncing, t("Leyendo tus juegos y logros… la primera vez puede tardar unos minutos.", "Reading your games and achievements… the first time can take a few minutes.")),
                e => (State::Problem, e.to_string()),
            };
            items.push(Plat {
                key: "steam".into(),
                name: "Steam".into(),
                user: st["name"].as_str().unwrap_or("").into(),
                state,
                source: t("comprobada con el inicio de sesión de Steam", "verified with Steam sign-in"),
                big: vec![(thousands_es(st["games"].as_u64().unwrap_or(0)), t("juegos", "games")), (thousands_es(st["hours"].as_u64().unwrap_or(0)), t("horas", "hours")), (thousands_es(st["ach"].as_u64().unwrap_or(0)), t("logros", "achievements"))],
                rows: vec![(t("Perfil de Steam", "Steam profile"), if status == "privado" { t("Privado", "Private") } else { t("Público", "Public") }), (t("Última sincronización", "Last sync"), ago(st["last_sync"].as_u64().unwrap_or(0))), (t("XP que te ha dado", "XP it has given you"), format!("{} XP", thousands_dot(st["xp"].as_u64().unwrap_or(0))))],
                note,
                buttons: vec![(t("SINCRONIZAR AHORA", "SYNC NOW"), "sync".into()), (t("DESCONECTAR", "DISCONNECT"), "steam_unlink".into())],
            });
        }
        // RetroAchievements
        let ra = &pl["ra"];
        if ra.is_null() {
            let found = det.as_ref().and_then(|d| d.ra.clone());
            items.push(Plat {
                key: "ra".into(),
                name: "RetroAchievements".into(),
                user: found.clone().unwrap_or_default(),
                state: if found.is_some() { State::Found } else { State::NotConnected },
                source: t("logros de juegos retro (RetroArch y emuladores)", "retro game achievements (RetroArch and emulators)"),
                big: vec![],
                rows: vec![(t("Qué hace falta", "What you need"), t("usuario y clave de la web", "username and web key"))],
                note: t("La clave está en la web de RetroAchievements: Ajustes › Keys.", "The key is on the RetroAchievements site: Settings › Keys."),
                buttons: vec![(t("CONECTAR", "CONNECT"), "ra_link".into())],
            });
        } else {
            let status = ra["status"].as_str().unwrap_or("");
            items.push(Plat {
                key: "ra".into(),
                name: "RetroAchievements".into(),
                user: ra["user"].as_str().unwrap_or("").into(),
                state: match status { "ok" => State::Connected, "sincronizando" => State::Syncing, _ => State::Problem },
                source: t("logros de juegos retro", "retro game achievements"),
                big: vec![(thousands_es(ra["games"].as_u64().unwrap_or(0)), t("juegos", "games")), (thousands_es(ra["ach"].as_u64().unwrap_or(0)), t("logros", "achievements")), (thousands_es(ra["hard"].as_u64().unwrap_or(0)), "hardcore".into())],
                rows: vec![(t("Última sincronización", "Last sync"), ago(ra["last_sync"].as_u64().unwrap_or(0))), (t("XP que te ha dado", "XP it has given you"), format!("{} XP", thousands_dot(ra["xp"].as_u64().unwrap_or(0))))],
                note: if matches!(status, "ok" | "sincronizando") { String::new() } else { status.to_string() },
                buttons: vec![(t("SINCRONIZAR AHORA", "SYNC NOW"), "sync".into()), (t("DESCONECTAR", "DISCONNECT"), "ra_unlink".into())],
            });
        }
        // tiendas (se cuentan solas)
        let stores = pl["stores"].as_object().cloned().unwrap_or_default();
        // Epic: con la cuenta conectada, la biblioteca entera y sus horas
        let ep = &pl["epic"];
        let eps = crate::epic::state();
        if !ep.is_null() || eps.connected {
            let mut rows = vec![(t("Última sincronización", "Last sync"), ago(ep["last_sync"].as_u64().unwrap_or(eps.last_sync)))];
            if !ep.is_null() {
                rows.push((t("XP que te ha dado", "XP it has given you"), format!("{} XP", thousands_dot(ep["xp"].as_u64().unwrap_or(0)))));
            }
            for g in ep["top"].as_array().cloned().unwrap_or_default().iter().take(4) {
                rows.push((g[0].as_str().unwrap_or("").to_string(), format!("{} h", g[1].as_u64().unwrap_or(0))));
            }
            let (state, note) = if let Some((code, _)) = &eps.pending {
                (State::Syncing, t(&format!("CONFIRMA EN LA WEB DE EPIC · Debe salir el código {code}. Al confirmar, esto se actualiza solo."), &format!("CONFIRM ON EPIC'S WEBSITE · It should show the code {code}. Once confirmed, this updates by itself.")))
            } else if eps.busy {
                (State::Syncing, t("Leyendo tu biblioteca y tus horas de Epic…", "Reading your Epic library and hours…"))
            } else if let Some(e) = &eps.error {
                (State::Problem, e.clone())
            } else if !eps.connected {
                (State::Problem, t("LA SESIÓN DE EPIC DE ESTE PC SE HA CERRADO · Vuelve a conectar para seguir sumando horas.", "THIS PC'S EPIC SESSION ENDED · Connect again to keep adding hours."))
            } else {
                (State::Connected, t("UNA CUENTA, UN JUGADOR · La sesión se guarda cifrada en este PC; al servidor solo llegan juegos y horas.", "ONE ACCOUNT, ONE PLAYER · The session is kept encrypted on this PC; the server only gets games and hours."))
            };
            items.push(Plat {
                key: "Epic".into(),
                name: "Epic Games".into(),
                user: ep["name"].as_str().map(String::from).unwrap_or(eps.name.clone()),
                state,
                source: t("tu cuenta de Epic: todos tus juegos, descargados o no, con sus horas", "your Epic account: all your games, downloaded or not, with their hours"),
                big: vec![(thousands_es(ep["games"].as_u64().unwrap_or(eps.games.len() as u64)), t("juegos", "games")), (thousands_es(ep["hours"].as_u64().unwrap_or(eps.games.iter().map(|g| g.1).sum::<u64>() / 60)), t("horas", "hours"))],
                rows,
                note,
                buttons: if eps.pending.is_some() { vec![(t("ABRIR EPIC OTRA VEZ", "OPEN EPIC AGAIN"), "epic_reopen".into()), (t("CANCELAR", "CANCEL"), "epic_cancel".into())] } else if eps.connected { vec![(t("SINCRONIZAR AHORA", "SYNC NOW"), "epic_sync".into()), (t("DESCONECTAR", "DISCONNECT"), "epic_unlink".into())] } else { vec![(t("CONECTAR CUENTA DE EPIC", "CONNECT EPIC ACCOUNT"), "epic_login".into())] },
            });
        }
        let epic_done = !ep.is_null() || eps.connected;
        for (k, name) in [("Epic", "Epic Games".to_string()), ("EA", "EA app".into()), ("Ubisoft", "Ubisoft".into()), ("GOG", "GOG".into()), ("Battle.net", "Battle.net".into()), ("Xbox", "Xbox".into()), ("Emulador", t("Emuladores", "Emulators"))] {
            if k == "Epic" && epic_done {
                continue;
            }
            let n = stores.get(k).and_then(|v| v.as_u64()).or_else(|| det.as_ref().and_then(|d| d.stores.iter().find(|s| s.0 == k).map(|s| s.1))).unwrap_or(0);
            // (lo que se sabe en este PC: instalados con sus horas en Bridge;Gate, y en Epic la biblioteca entera)
            let inst = lib_installed_of(k);
            let owned = if k == "Epic" { lib_epic_owned() } else { 0 };
            let mut played: Vec<(String, u64, u64)> = inst.iter().map(|(id, nm)| { let (s, last) = profile::playtime(id); (nm.clone(), s, last) }).collect();
            played.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let secs: u64 = played.iter().map(|p| p.1).sum();
            let last = played.iter().map(|p| p.2).max().unwrap_or(0);
            let mut big = Vec::new();
            if owned > 0 {
                big.push((owned.to_string(), t("en tu biblioteca", "in your library")));
            }
            if !inst.is_empty() {
                big.push((inst.len().to_string(), t("instalados", "installed")));
            } else if n > 0 && owned == 0 {
                big.push((n.to_string(), t("juegos", "games")));
            }
            if secs > 0 {
                big.push((format!("{}", (secs + 1800) / 3600), t("horas aquí", "hours here")));
            }
            let mut rows = vec![(t("Última partida", "Last played"), if last > 0 { profile::ago(last) } else { t("aún no", "not yet") })];
            for (nm, s2, _) in played.iter().take(5) {
                rows.push((nm.clone(), if *s2 > 0 { format!("{} h", (s2 + 1800) / 3600) } else { "—".into() }));
            }
            let found = n > 0 || owned > 0 || !inst.is_empty();
            items.push(Plat {
                key: k.into(),
                name,
                user: if found { t(&format!("{} juegos", n.max(owned as u64).max(inst.len() as u64)), &format!("{} games", n.max(owned as u64).max(inst.len() as u64))) } else { String::new() },
                state: if found { State::Connected } else { State::NotFound },
                source: if k == "Epic" { t("se cuenta sola: biblioteca de la cuenta del launcher de este PC", "counted automatically: the account library from this PC's launcher") } else { t("se cuenta sola: juegos instalados en este PC", "counted automatically: games installed on this PC") },
                big,
                rows: if found { rows } else { vec![] },
                note: if let (true, Some((code, _))) = (k == "Epic", crate::epic::state().pending) { t(&format!("CONFIRMA EN LA WEB DE EPIC · Debe salir el código {code}. Al confirmar, esto se actualiza solo."), &format!("CONFIRM ON EPIC'S WEBSITE · It should show the code {code}. Once confirmed, this updates by itself.")) } else if k == "Epic" && crate::epic::state().error.is_some() { crate::epic::state().error.unwrap_or_default() } else if found { if k == "Epic" || inst.is_empty() { String::new() } else { t("Esta tienda no guarda en el PC la lista de lo que tienes comprado: salen los instalados.", "This store doesn't keep your purchases on the PC: installed games are shown.") } } else { t("No se ha encontrado en este PC.", "Not found on this PC.") },
                buttons: if k == "Epic" { if crate::epic::state().pending.is_some() { vec![(t("ABRIR EPIC OTRA VEZ", "OPEN EPIC AGAIN"), "epic_reopen".into()), (t("CANCELAR", "CANCEL"), "epic_cancel".into())] } else { vec![(t("CONECTAR CUENTA DE EPIC", "CONNECT EPIC ACCOUNT"), "epic_login".into()), (t("VOLVER A BUSCAR", "SEARCH AGAIN"), "rescan".into())] } } else { vec![(t("VOLVER A BUSCAR", "SEARCH AGAIN"), "rescan".into())] },
            });
        }
        let hide = x["hide_platforms"].as_bool().unwrap_or(false);
        let d = p5::plataformas::Data { items, hide, notices };
        let scr = self.p5_plat.get_or_insert_with(|| Box::new(p5::plataformas::Plataformas::new(&ctx)));
        match scr.ui(ui, &d, input) {
            None => {}
            Some(Action::Back) => {
                self.psub_back();
                self.p5_plat = None;
            }
            Some(Action::Hide(h)) => crate::xp::command("privacidad", "", "plataformas", h),
            Some(Action::RaLink(u, k)) => crate::xp::command("ra_link", &u, &k, false),
            Some(Action::Button(_, id)) => match id.as_str() {
                "steam_link" => crate::xp::connect_steam(),
                "rescan" => {
                    #[cfg(windows)]
                    crate::win::library::rescan();
                    // (y se manda otra vez la biblioteca y las horas al servidor)
                    crate::xp::resend_library();
                    crate::xp::command("sincronizar", "", "", false);
                    crate::account::set_message(&t("Buscando juegos otra vez y sincronizando…", "Searching for games again and syncing…"), false);
                }
                "sync" => {
                    // (una vez cada 15 s: pulsarlo seguido encadenaba sincronizaciones y se colgaba)
                    static LAST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
                    let mut last = LAST.lock().unwrap();
                    if last.is_some_and(|l| l.elapsed().as_secs() < 15) {
                        crate::account::set_message(&t("Ya se está sincronizando.", "Already syncing."), false);
                        return;
                    }
                    *last = Some(std::time::Instant::now());
                    drop(last);
                    crate::xp::resend_library();
                    crate::xp::command("sincronizar", "", "", false);
                    crate::account::set_message(&t("Sincronizando… tarda unos segundos", "Syncing… it takes a few seconds"), false);
                }
                "epic_login" => {
                    crate::epic::connect();
                    crate::account::set_message(&t("Se abre la web de Epic: confirma allí y vuelve, Bridge;Gate se entera solo.", "Epic's website opens: confirm there and come back, Bridge;Gate will notice."), false);
                }
                "epic_reopen" => crate::epic::reopen(),
                "epic_cancel" => crate::epic::cancel(),
                "epic_sync" => {
                    crate::epic::sync(true);
                    crate::account::set_message(&t("Sincronizando Epic…", "Syncing Epic…"), false);
                }
                "epic_unlink" => {
                    crate::epic::disconnect();
                    crate::xp::command("unlink", "", "epic", false);
                }
                "steam_unlink" => crate::xp::command("unlink", "", "steam", false),
                "ra_unlink" => crate::xp::command("unlink", "", "ra", false),
                "link_found" => {
                    if let Some(d) = det {
                        crate::xp::link_detected(&d, !pl["steam"].is_null(), !pl["ra"].is_null());
                    }
                }
                _ => {}
            },
        }
    }
}

/// 1.920 / 1,920 según el idioma.
fn thousands_es(n: u64) -> String {
    let s = p5::thousands(n);
    if p5::en() { s.replace('.', ",") } else { s }
}

/// 18420 → «18.420».
fn thousands_dot(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

/// Juegos instalados de una tienda (solo Windows lee las tiendas).
fn lib_installed_of(store: &str) -> Vec<(String, String)> {
    #[cfg(windows)]
    return crate::win::library::installed_of(store);
    #[cfg(not(windows))]
    {
        let _ = store;
        Vec::new()
    }
}

fn lib_epic_owned() -> usize {
    #[cfg(windows)]
    return crate::win::library::epic_owned().len();
    #[cfg(not(windows))]
    0

}

impl App {
    /// Rejilla para elegir un juego favorito (abierta desde Editar perfil o un hueco vacío).
    fn fav_picker(&mut self, ctx: &egui::Context) {
        use p5::favorito::{Item, Out};
        let Some(slot) = self.p5_fav.as_ref().map(|f| f.slot.min(2)) else { return };
        let cur = self.prof.card.favorites();
        let q = self.p5_fav.as_ref().map(|f| f.search.to_lowercase()).unwrap_or_default();
        let mut games: Vec<crate::library::Game> = self.local.iter().cloned().chain(self.account_games()).filter(|g| q.is_empty() || g.name.to_lowercase().contains(&q)).collect();
        games.sort_by_key(|g| g.name.to_lowercase());
        games.dedup_by(|a, b| a.name == b.name);
        let vis = self.p5_fav.as_ref().map(|f| f.visible(games.len())).unwrap_or(0..0);
        let items: Vec<Item> = games
            .iter()
            .enumerate()
            .map(|(i, g)| Item {
                name: g.name.clone(),
                hours: g.played / 3600,
                tex: if vis.contains(&i) { self.any_tex(ctx, g) } else { None },
                taken: cur.iter().enumerate().any(|(j, c)| j != slot && *c == g.name),
            })
            .collect();
        let out = self.p5_fav.as_mut().and_then(|f| f.ui(ctx, ctx.content_rect(), &items, &cur[slot]));
        match out {
            Some(Out::Pick(name)) => {
                self.prof.card.set_favorite(slot, name);
                let _ = profile::save_profile(&self.prof);
                self.profile_edited();
                self.p5_fav = None;
            }
            Some(Out::Clear) => {
                self.prof.card.set_favorite(slot, String::new());
                let _ = profile::save_profile(&self.prof);
                self.profile_edited();
                self.p5_fav = None;
            }
            Some(Out::Close) => self.p5_fav = None,
            None => {}
        }
    }
}

/// Carátula de un favorito: de un juego instalado o de uno de mis cuentas.
pub(super) enum FavTex {
    Local(String),
    Acc(Box<crate::library::Game>),
    None,
}

/// Lo calculado de mi perfil (se guarda 2 s: ver `perfil_p5`).
pub(super) struct OwnCache {
    fav_src: Vec<Option<(String, u64, FavTex)>>,
    stats: Vec<(String, String)>,
    week: Vec<f32>,
    activity: Vec<(String, String)>,
    partners: Vec<String>,
    sessions: Vec<p5::sesiones::Fila>,
}
