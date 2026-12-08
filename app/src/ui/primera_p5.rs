//! Fase 8: primera vez, contraseña al abrir, «Estas son tus cuentas» y el desbloqueo.

use super::*;
use puente_proto::AccReq;

impl App {
    /// Sin cuenta: la bienvenida nueva. true = la ha pintado.
    pub(super) fn primera_p5(&mut self, ui: &mut egui::Ui) -> bool {
        let info = crate::account::info().unwrap_or_default();
        let muestra = std::env::var_os("PUENTE_P5_PRIMERA").is_some();
        let done = if muestra { std::env::var("PUENTE_P5_PRIMERA").ok().filter(|v| v.starts_with("listo")).map(|_| "JUGADOR".to_string()) } else { info.name.clone() };
        let pending = if muestra && std::env::var("PUENTE_P5_PRIMERA").is_ok_and(|v| v == "espera") { Some("JUGADOR".to_string()) } else { info.pending_link.clone() };
        if done.is_some() && self.p5_primera.is_none() && !muestra {
            return false;
        }
        let ctx = ui.ctx().clone();
        self.p5_onboarding = true;
        let mut name = std::mem::take(&mut self.f_name);
        let mut pw = std::mem::take(&mut self.f_pw);
        let mut pw2 = std::mem::take(&mut self.f_pw2);
        let mut link = std::mem::take(&mut self.f_link);
        let mut code = std::mem::take(&mut self.f_code);
        let scr = self.p5_primera.get_or_insert_with(|| Box::new(p5::primera::Primera::new(&ctx)));
        if done.is_some() {
            // (sin la pantalla «Cuenta creada · LISTO»: directo a «Estas son tus cuentas» / la intro)
            let _ = scr.done_at.get_or_insert_with(std::time::Instant::now);
            if !muestra {
                self.p5_primera = None;
                self.p5_intro_pending = true;
                return false;
            }
        }
        let act = scr.ui(ui, p5::primera::Data { msg: crate::account::message(), pending, done, name: &mut name, pw: &mut pw, pw2: &mut pw2, link: &mut link, code: &mut code });
        match act {
            Some(p5::primera::Action::Register) => {
                crate::account::send(AccReq::Register { name: name.trim().to_string(), label: self.prof.name.clone(), password: pw.clone() });
                pw.clear();
                pw2.clear();
            }
            Some(p5::primera::Action::LinkRequest) => crate::account::send(AccReq::LinkRequest { name: link.trim().to_string(), label: self.prof.name.clone() }),
            Some(p5::primera::Action::LinkCode) => {
                crate::account::send(AccReq::Link { code: code.trim().to_string(), label: self.prof.name.clone() });
                code.clear();
            }
            None => {}
        }
        self.f_name = name;
        self.f_pw = pw;
        self.f_pw2 = pw2;
        self.f_link = link;
        self.f_code = code;
        true
    }

    /// Contraseña al abrir (pantalla nueva).
    pub(super) fn lock_p5(&mut self, ui: &mut egui::Ui) {
        let user = crate::account::my_account().map(|a| a.0).filter(|u| !u.is_empty()).unwrap_or_else(|| if std::env::var_os("PUENTE_P5_BLOQUEO").is_some() { "JUGADOR".into() } else { String::new() });
        let waiting = self.lock_wait.is_some();
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            if p5::primera::lock(ui, &user, &mut self.lock_pw, crate::account::message(), waiting) {
                crate::account::check_password(&self.lock_pw);
                self.lock_wait = Some(std::time::Instant::now());
            }
        });
        if let Some(t) = self.lock_wait {
            match crate::account::password_result() {
                Some(true) => {
                    self.locked = false;
                    self.lock_pw.clear();
                    self.lock_wait = None;
                    p5::sfx::play("confirmar");
                }
                Some(false) => {
                    self.lock_wait = None;
                    self.lock_pw.clear();
                    p5::sfx::play("error");
                }
                None if t.elapsed() > Duration::from_secs(10) => {
                    self.lock_wait = None;
                    crate::account::set_message(&tx!("Sin respuesta del servidor; inténtalo de nuevo", "No answer from the server; try again"), true);
                }
                None => {}
            }
        }
    }

    /// Recién creada la cuenta: ¿aún no se sabe si tocará «Estas son tus cuentas»? (el intro espera, máx. 25 s)
    pub(super) fn cuentas_unknown(&mut self) -> bool {
        static T0: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        if !self.p5_onboarding || self.prof.xp_cuentas || crate::account::my_name().is_none() {
            return false;
        }
        let t0 = *T0.lock().unwrap().get_or_insert_with(std::time::Instant::now);
        if t0.elapsed() > Duration::from_secs(25) {
            return false;
        }
        crate::xp::get("").is_none() || !crate::xp::detection_done()
    }

    /// ¿Toca «Estas son tus cuentas»? (una vez; o justo después de crear la cuenta)
    pub(super) fn cuentas_due(&mut self) -> bool {
        if self.p5_cuentas.as_ref().is_some_and(|c| c.unlocked.is_some()) {
            return true;
        }
        if std::env::var_os("PUENTE_P5_CUENTAS").is_some() && !self.p5_muestra_hecha {
            return true;
        }
        if self.prof.xp_cuentas || matches!(self.conn, Conn::Playing) || crate::account::my_name().is_none() {
            return false;
        }
        let Some(x) = crate::xp::get("") else { return false };
        if !crate::xp::detection_done() {
            return false;
        }
        let Some(d) = crate::xp::detected() else { return false };
        let (ls, lr) = (!x["platforms"]["steam"].is_null(), !x["platforms"]["ra"].is_null());
        (d.steam.is_some() && !ls) || (d.ra.is_some() && !lr) || (self.p5_onboarding && (d.steam.is_some() || d.ra.is_some() || !d.stores.is_empty()))
    }

    pub(super) fn cuentas_p5(&mut self, ui: &mut egui::Ui) {
        use p5::cuentas::{Action, Card, Unlock};
        let ctx = ui.ctx().clone();
        let muestra = std::env::var_os("PUENTE_P5_CUENTAS").is_some();
        let x = crate::xp::get("").unwrap_or_default();
        let mut d = crate::xp::detected().unwrap_or_default();
        if muestra && d.steam.is_none() {
            d.steam = Some(("0".into(), "vela_nocturna".into()));
            d.ra = Some("pixel_tardes".into());
            d.stores = vec![("Steam".into(), 248), ("Epic".into(), 12), ("EA".into(), 3), ("Ubisoft".into(), 2), ("GOG".into(), 4)];
        }
        let (ls, lr) = (!x["platforms"]["steam"].is_null(), !x["platforms"]["ra"].is_null());
        let count = |keys: &[&str]| d.stores.iter().filter(|(s, _)| keys.iter().any(|k| s.eq_ignore_ascii_case(k))).map(|(_, n)| *n).sum::<u64>();
        let games = |n: u64| if n == 1 { tx!("1 juego instalado", "1 game installed") } else { tx!("{n} juegos instalados", "{n} games installed") };
        let mut cards = vec![Card { name: "Steam".into(), found: d.steam.is_some() || count(&["Steam"]) > 0, user: d.steam.as_ref().map(|s| s.1.clone()).unwrap_or_default(), detail: if count(&["Steam"]) > 0 { games(count(&["Steam"])) } else { String::new() }, linkable: d.steam.is_some(), linked: ls }];
        for (name, keys) in [("Epic Games", &["Epic"][..]), ("EA app", &["EA", "EA app", "Origin"][..]), ("Ubisoft", &["Ubisoft"][..])] {
            let n = count(keys);
            cards.push(Card { name: name.into(), found: n > 0, user: String::new(), detail: if n > 0 { games(n) } else { String::new() }, linkable: false, linked: false });
        }
        let others = count(&["GOG", "Xbox", "Battle.net", "Otros", "Emulador", "Amazon", "Personalizado"]);
        cards.push(Card {
            name: tx!("Otras", "Others"),
            found: d.ra.is_some() || others > 0,
            user: d.ra.as_ref().map(|u| format!("RetroAchievements · {u}")).unwrap_or_default(),
            detail: if others > 0 { games(others) } else { String::new() },
            linkable: d.ra.is_some(),
            linked: lr,
        });
        let unlock = self.p5_cuentas.as_ref().and_then(|c| c.unlocked).map(|t0| {
            // hasta que el servidor haya sumado algo (Steam y RA tardan), como mucho 40 s
            let empty = x["ledger"].as_array().is_none_or(|a| a.is_empty());
            let waiting = if muestra { std::env::var("PUENTE_P5_CUENTAS").as_deref() == Ok("espera") && t0.elapsed() < Duration::from_secs(6) } else { t0.elapsed() < Duration::from_secs(6) || (empty && t0.elapsed() < Duration::from_secs(40)) };
            if waiting {
                crate::xp::refresh_mine();
            }
            let mut sources: Vec<(String, i64)> = Vec::new();
            for e in x["ledger"].as_array().cloned().unwrap_or_default() {
                let t = e["text"].as_str().unwrap_or("").to_string();
                let v = e["xp"].as_i64().unwrap_or(0);
                match sources.iter_mut().find(|s| s.0 == t) {
                    Some(s) => s.1 += v,
                    None => sources.push((t, v)),
                }
            }
            sources.sort_by_key(|s| -s.1);
            let mut badges: Vec<(u64, String, String, u8, u8)> = x["badges"].as_array().cloned().unwrap_or_default().iter().filter(|b| b["tier"].as_u64().unwrap_or(0) > 0).map(|b| (b["ts"].as_u64().unwrap_or(0), b["id"].as_str().unwrap_or("").to_string(), b["name"].as_str().unwrap_or("").to_string(), b["tier"].as_u64().unwrap_or(0) as u8, b["tiers"].as_u64().unwrap_or(1) as u8)).collect();
            badges.sort_by_key(|b| std::cmp::Reverse(b.0));
            let (from, to, xp) = (x["from"].as_u64().unwrap_or(0), x["to"].as_u64().unwrap_or(1), x["xp"].as_u64().unwrap_or(0));
            let mut u = Unlock {
                badge_count: badges.len(),
                sources,
                total: xp,
                level: x["level"].as_u64().unwrap_or(1) as u32,
                rank: x["rank"].as_u64().unwrap_or(1) as usize,
                rank_name: x["rank_name"].as_str().unwrap_or("").to_string(),
                frac: (xp.saturating_sub(from)) as f32 / (to.saturating_sub(from)).max(1) as f32,
                badges: badges.into_iter().map(|b| (b.1, b.2, b.3, b.4)).collect(),
                waiting,
            };
            if muestra && u.sources.is_empty() {
                u.sources = vec![("Steam".into(), 16620), ("Epic Games".into(), 1260), ("EA app".into(), 576), ("Ubisoft".into(), 246), ("RetroAchievements".into(), 4240)];
                u.total = 22942;
                u.level = 25;
                u.rank = 4;
                u.rank_name = "Le sabes".into();
                u.frac = 0.4;
                u.badges = [("coleccionista", "Coleccionista", 3), ("veterano", "Veterano", 2), ("cazador", "Cazador de logros", 2), ("multitienda", "Multitienda", 3), ("retro", "Retro", 3), ("variado", "Variado", 3), ("maraton", "Maratón", 3), ("perfeccionista", "Perfeccionista", 1)].iter().map(|(a, b, c)| (a.to_string(), b.to_string(), *c, 3)).collect();
                u.badge_count = 8;
            }
            u
        });
        let scr = self.p5_cuentas.get_or_insert_with(|| Box::new(p5::cuentas::Cuentas::new(&ctx)));
        match scr.ui(ui, &cards, unlock.as_ref(), crate::account::message()) {
            Some(Action::ConnectAll) => {
                crate::xp::link_detected(&d, ls, lr);
                self.prof.xp_cuentas = true;
                let _ = profile::save_profile(&self.prof);
                scr.unlocked = Some(std::time::Instant::now());
            }
            Some(Action::Enter) => {
                crate::xp::refresh_mine();
                self.p5_cuentas = None;
                self.p5_onboarding = false;
                self.p5_muestra_hecha = true;
                self.screen = Screen::Menu;
            }
            None => {}
        }
    }
}
