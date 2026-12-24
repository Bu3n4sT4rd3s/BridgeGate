//! La app de la Vita: las mismas pantallas P5 que en el PC (bienvenida, Inicio, Conectar),
//! movidas con los datos reales de la cuenta, y la sesión de juego a pantalla completa.

use crate::sesion::{self, Sesion};

// Biblioteca, Amigos, Perfil, Ajustes, Avisos y la sala: las pantallas P5 de la app con los datos
// de la Vita (submódulo: ve los campos de App).
#[path = "pantallas.rs"]
mod pantallas;
use crate::ui::p5;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

pub enum Pantalla {
    /// Esperando al servidor (aún no se sabe si este equipo tiene cuenta).
    Arranque,
    Primera,
    Inicio,
    Conectar,
    Jugando,
    Biblioteca,
    Amigos,
    Perfil,
    Ajustes,
}

pub struct App {
    pub pantalla: Pantalla,
    t0: Instant,
    primera: Option<Box<p5::primera::Primera>>,
    inicio: Option<Box<p5::inicio::Inicio>>,
    conectar: Option<Box<p5::conectar::Conectar>>,
    f_name: String,
    f_pw: String,
    f_pw2: String,
    f_link: String,
    f_code: String,
    f_code_pw: String,
    msg: String,
    /// Conectando: el resultado llega por aquí.
    conectando: Option<mpsc::Receiver<Result<crate::connect::Connected, String>>>,
    pub sesion: Option<Sesion>,
    /// Último fotograma enseñado (para no subir la textura si no hay uno nuevo).
    pub frame_visto: u64,
    /// La pantalla se acaba de cambiar: la tecla que trajo aquí no cuenta en la nueva.
    entrada: Instant,
    pub aviso: Option<(String, Instant)>,
    pub pad: Arc<Mutex<crate::net::PadState>>,
    // --- el resto de pantallas (pantallas.rs) ---
    pub(crate) bib: Option<Box<p5::biblioteca::Biblioteca>>,
    pub(crate) search: String,
    pub(crate) sort: u8,
    pub(crate) amigos: Option<Box<p5::amigos::Amigos>>,
    pub(crate) f_friend: String,
    pub(crate) f_group: String,
    pub(crate) perfil: Option<Box<p5::perfil::Perfil>>,
    /// Subpantalla del perfil: 0 perfil · 1 medallas · 3 tareas
    pub(crate) psub: u8,
    pub(crate) medallas: Option<Box<p5::medallas::Medallas>>,
    pub(crate) tareas: Option<Box<p5::tareas::Tareas>>,
    pub(crate) atlas: Option<p5::medalla::Atlas>,
    pub(crate) ajustes: Option<Box<p5::ajustes::Ajustes>>,
    pub(crate) ajustes_tab: usize,
    pub(crate) f_pw_new: String,
    pub(crate) f_pw_new2: String,
    /// (móvil) Quitar este aparato de la cuenta: 1 = falta confirmar, 2 = pedido al servidor.
    pub(crate) quitar_cuenta: u8,
    /// Avisos: capa sobre el Inicio, y los ya vistos.
    pub(crate) avisos: Option<Box<p5::avisos::Avisos>>,
    pub(crate) vistos: std::collections::HashSet<String>,
    /// Sala de la partida (START + SELECT) sobre el vídeo.
    pub sala: Option<Box<p5::sala::Sala>>,
    pub(crate) sala_form: Option<Box<p5::form::Form>>,
    pub(crate) chat_input: String,
    pub(crate) sala_disc: bool,
    /// (Android) «MIS CONTROLES» en la sala: editar el mando táctil.
    pub editar_mando: bool,
    /// Android: «MIS CONTROLES» desde Ajustes → Mandos (editor sobre fondo neutro, sin partida).
    pub editar_mando_ajustes: bool,
    pub(crate) dlg: p5::dialogos::State,
    /// Juego a abrir en cuanto se conecte (desde la Biblioteca): (PC, id del juego).
    pub(crate) abrir_al_conectar: Option<(String, String)>,
    /// PC de la sesión en curso.
    pub(crate) pc_sesion: String,
}

fn tx(es: &str, en: &str) -> String {
    if p5::en() { en.into() } else { es.into() }
}

impl App {
    pub fn new() -> Self {
        Self {
            pantalla: Pantalla::Arranque,
            t0: Instant::now(),
            primera: None,
            inicio: None,
            conectar: None,
            f_name: String::new(),
            f_pw: String::new(),
            f_pw2: String::new(),
            f_link: String::new(),
            f_code: String::new(),
            f_code_pw: String::new(),
            msg: String::new(),
            conectando: None,
            sesion: None,
            frame_visto: 0,
            entrada: Instant::now(),
            aviso: None,
            pad: Arc::new(Mutex::new(Default::default())),
            bib: None,
            search: String::new(),
            sort: 0,
            amigos: None,
            f_friend: String::new(),
            f_group: String::new(),
            perfil: None,
            psub: 0,
            medallas: None,
            tareas: None,
            atlas: None,
            ajustes: None,
            ajustes_tab: 1,
            f_pw_new: String::new(),
            f_pw_new2: String::new(),
            quitar_cuenta: 0,
            avisos: None,
            vistos: Default::default(),
            sala: None,
            sala_form: None,
            chat_input: String::new(),
            sala_disc: false,
            editar_mando: false,
            editar_mando_ajustes: false,
            dlg: Default::default(),
            abrir_al_conectar: None,
            pc_sesion: String::new(),
        }
    }

    /// (prueba sin pantalla) lo escrito en «tu usuario» al vincular.
    #[allow(dead_code)]
    pub fn campo_cuenta(&self) -> &str {
        &self.f_link
    }

    pub(crate) fn ir(&mut self, p: Pantalla) {
        self.pantalla = p;
        self.entrada = Instant::now();
        if let Some(i) = self.inicio.as_mut() {
            i.reenter();
        }
        if let Some(c) = self.conectar.as_mut() {
            c.reenter();
        }
    }

    pub(crate) fn input_ok(&self) -> bool {
        self.entrada.elapsed() > Duration::from_millis(250)
    }

    /// Un fotograma de la interfaz.
    pub fn ui(&mut self, root: &mut egui::Ui) {
        // ¿cuenta? (la sesión con el servidor la abre main al arrancar)
        let info = crate::account::info();
        match self.pantalla {
            Pantalla::Arranque => {
                if let Some(i) = &info {
                    self.ir(if i.name.is_some() { Pantalla::Inicio } else { Pantalla::Primera });
                }
            }
            Pantalla::Primera if info.as_ref().is_some_and(|i| i.name.is_some()) && self.primera.as_ref().is_some_and(|p| p.done_at.is_some_and(|t| t.elapsed() > Duration::from_secs(2))) => {
                self.primera = None;
                self.ir(Pantalla::Inicio);
            }
            // (quitado de la cuenta desde Ajustes: otra vez a la Bienvenida)
            Pantalla::Ajustes if self.quitar_cuenta == 2 && info.as_ref().is_some_and(|i| i.name.is_none()) => {
                self.quitar_cuenta = 0;
                (self.ajustes, self.primera) = (None, None);
                self.ir(Pantalla::Primera);
            }
            _ => {}
        }
        // conexión en curso
        if let Some(rx) = &self.conectando {
            match rx.try_recv() {
                Ok(Ok(conn)) => {
                    self.conectando = None;
                    let s = sesion::empezar(conn, self.pc_sesion.clone());
                    if let Some((pc, id)) = self.abrir_al_conectar.take() {
                        if pc == self.pc_sesion {
                            let _ = s.ordenes.send(sesion::Orden::Abrir(id));
                        }
                    }
                    if crate::cfg::get().voice_default {
                        s.voz.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    self.pad = s.pad.clone();
                    self.sesion = Some(s);
                    self.frame_visto = 0;
                    self.ir(Pantalla::Jugando);
                }
                Ok(Err(e)) => {
                    self.conectando = None;
                    self.msg = e;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.conectando = None,
            }
        }
        if let Pantalla::Jugando = self.pantalla {
            if self.sesion.as_ref().is_none_or(|s| !s.viva()) {
                if let Some(s) = self.sesion.take() {
                    let e = s.estado.lock().unwrap().error.clone();
                    self.msg = e.unwrap_or_default();
                }
                self.sala = None;
                self.ir(Pantalla::Conectar);
            }
        }

        // versión nueva (actualizar.rs): nunca con una partida o una conexión en marcha
        let partida = self.conectando.is_some() || matches!(self.pantalla, Pantalla::Jugando) || self.sesion.as_ref().is_some_and(|s| s.viva());
        crate::actualizar::EN_PARTIDA.store(partida, std::sync::atomic::Ordering::Relaxed);
        let ctx = root.ctx().clone();
        // (las notas de la versión nueva, abiertas, se quedan las teclas)
        let notas_ev = p5::novedades::wants_keys(false).then(|| ctx.input_mut(|i| std::mem::take(&mut i.events)));

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| match self.pantalla {
            Pantalla::Arranque => self.arranque(ui),
            Pantalla::Primera => self.primera(ui),
            Pantalla::Inicio => self.inicio(ui),
            Pantalla::Conectar => self.conectar(ui),
            Pantalla::Jugando => {
                self.jugando(ui);
                if self.sala.is_some() {
                    self.sala_ui(ui);
                }
            }
            Pantalla::Biblioteca => self.biblioteca_ui(ui),
            Pantalla::Amigos => self.amigos_ui(ui),
            Pantalla::Perfil => self.perfil_ui(ui),
            Pantalla::Ajustes => self.ajustes_ui(ui),
        });
        if let Some(ev) = notas_ev {
            ctx.input_mut(|i| i.events = ev);
        }
        let ofrecer = !partida && !matches!(self.pantalla, Pantalla::Arranque | Pantalla::Primera) && self.avisos.is_none() && self.sala.is_none();
        p5::novedades::show(&ctx, false, ofrecer);
        // cómo va la actualización (descargando, instalando, un error)
        if let Some(s) = crate::actualizar::estado_actual().filter(|_| !partida) {
            let screen = ctx.content_rect();
            let l = p5::Lienzo::fit(screen);
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("estado_act")));
            let g = p5::galley(&p, &l, &s, p5::mono(), 20.0, 1.0, p5::B);
            // (abajo, en el centro: dentro del marco de las pantallas)
            let r = egui::Rect::from_center_size(l.p(960.0, 1080.0 - 150.0), g.size() + egui::vec2(l.s(24.0), l.s(12.0)));
            p.rect_filled(r, 0.0, egui::Color32::from_black_alpha(200));
            p.galley(r.min + egui::vec2(l.s(12.0), l.s(6.0)), g, p5::B);
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn arranque(&mut self, ui: &mut egui::Ui) {
        let screen = ui.max_rect();
        let l = p5::Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        p.rect_filled(screen, 0.0, p5::N);
        p5::primera::floor(&p, &l, self.t0.elapsed().as_secs_f32());
        let dots = ".".repeat((self.t0.elapsed().as_millis() / 400 % 4) as usize);
        p5::text(&p, &l, 960.0, 540.0, egui::Align2::CENTER_CENTER, "BRIDGE;GATE", p5::bc(), 120.0, 2.0, p5::B);
        p5::text(&p, &l, 960.0, 640.0, egui::Align2::CENTER_CENTER, &format!("{}{dots}", tx("CONECTANDO CON EL SERVIDOR", "CONNECTING TO THE SERVER")), p5::mono(), 30.0, 3.0, p5::G4);
        ui.ctx().request_repaint();
    }

    fn primera(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let info = crate::account::info().unwrap_or_default();
        let scr = self.primera.get_or_insert_with(|| Box::new(p5::primera::Primera::new(&ctx)));
        if info.name.is_some() {
            let _ = scr.done_at.get_or_insert_with(Instant::now);
        }
        let label = crate::profile::profile().name;
        let act = scr.ui(ui, p5::primera::Data { msg: crate::account::message(), pending: info.pending_link.clone(), done: info.name.clone(), name: &mut self.f_name, pw: &mut self.f_pw, pw2: &mut self.f_pw2, link: &mut self.f_link, code: &mut self.f_code });
        use puente_proto::AccReq;
        match act {
            Some(p5::primera::Action::Register) => {
                crate::account::send(AccReq::Register { name: self.f_name.trim().to_string(), label, password: self.f_pw.clone() });
                self.f_pw.clear();
                self.f_pw2.clear();
            }
            Some(p5::primera::Action::LinkRequest) => crate::account::send(AccReq::LinkRequest { name: self.f_link.trim().to_string(), label }),
            Some(p5::primera::Action::LinkCode) => {
                crate::account::send(AccReq::Link { code: self.f_code.trim().to_string(), label });
                self.f_code.clear();
            }
            None => {}
        }
    }

    fn inicio(&mut self, ui: &mut egui::Ui) {
        let pcs = crate::account::my_pcs();
        let on = pcs.iter().filter(|p| p.online).count();
        let labels: [String; 6] = [tx("BIBLIOTECA", "LIBRARY"), tx("CONECTAR", "CONNECT"), tx("COMPARTIR", "SHARE"), tx("AMIGOS", "FRIENDS"), tx("PERFIL", "PROFILE"), tx("AJUSTES", "SETTINGS")];
        let bib = crate::biblio::todos();
        let n_games: usize = bib.values().map(|p| p.games.len()).sum();
        let biblioteca = if n_games == 0 {
            tx("Los juegos de tus PCs (se ven al conectarte a cada uno).", "Your PCs' games (they show up once you connect to each).")
        } else if p5::en() {
            format!("{n_games} games on {} PCs.", bib.len())
        } else {
            format!("{n_games} juegos en {} PCs.", bib.len())
        };
        let conectar = if pcs.is_empty() {
            tx("Juega en otro de tus PCs desde aquí.", "Play on another of your PCs from here.")
        } else if p5::en() {
            format!("Play on another PC. {on} of {} computers on.", pcs.len())
        } else {
            format!("Juega en otro PC. {on} de {} equipos encendidos.", pcs.len())
        };
        let info_ = crate::account::info().unwrap_or_default();
        let on_f: Vec<&puente_proto::FriendInfo> = info_.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).collect();
        let amigos_txt = if p5::en() { format!("{} friends, {} online.", info_.friends.len(), on_f.len()) } else { format!("{} amigos, {} en línea.", info_.friends.len(), on_f.len()) };
        let amigos_ini = (
            on_f.iter().take(4).map(|f| f.name.chars().next().unwrap_or('?').to_uppercase().to_string()).collect::<Vec<_>>(),
            if on_f.is_empty() { tx("NADIE EN LÍNEA", "NOBODY ONLINE") } else if p5::en() { format!("{} ONLINE", on_f.len()) } else { format!("{} EN LÍNEA", on_f.len()) },
            on_f.iter().take(3).map(|f| f.name.clone()).collect::<Vec<_>>().join(" · "),
            false,
        );
        let perfil_txt = match crate::xp::get("") {
            Some(x) => if p5::en() { format!("Level {} · {}", x["level"].as_u64().unwrap_or(1), x["rank_name"].as_str().unwrap_or("")) } else { format!("Nivel {} · {}", x["level"].as_u64().unwrap_or(1), x["rank_name"].as_str().unwrap_or("")) },
            None => tx("Tu nivel, medallas y tareas.", "Your level, badges and tasks."),
        };
        let ops: [(String, String, String); 6] = [
            (labels[0].clone(), tx("La Biblioteca", "The Library"), biblioteca),
            (labels[1].clone(), tx("Conectar", "Connect"), conectar),
            (labels[2].clone(), tx("Compartir", "Share"), tx("La Vita no puede compartir su pantalla: solo jugar en tus PCs.", "The Vita can't share its screen: it only plays on your PCs.")),
            (labels[3].clone(), tx("Los Amigos", "Friends"), amigos_txt),
            (labels[4].clone(), tx("Tu Perfil", "Your Profile"), perfil_txt),
            (labels[5].clone(), tx("Ajustes", "Settings"), tx("Idioma, sonidos, imagen y controles de la Vita.", "Language, sounds, picture and Vita controls.")),
        ];
        // (el Inicio parte estos textos en líneas por su cuenta, sin pasar por `p5::galley`)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let ops = ops.map(|(a, b, c)| (a, b, crate::textos::adaptar(&c).into_owned()));
        let user = crate::account::info().and_then(|i| i.name).unwrap_or_default();
        let notices = self.avisos_items().iter().filter(|i| i.unread).count();
        let back = self.sesion.as_ref().filter(|s| s.viva()).map(|s| {
            let g = s.estado.lock().unwrap().status.clone();
            let sub = if matches!(g.state.as_str(), "abriendo" | "jugando") { g.name.clone() } else { tx("sala abierta", "room open") };
            (if p5::en() { format!("Back to {}", s.peer_name) } else { format!("Volver a {}", s.peer_name) }, sub)
        });
        let data = p5::inicio::Data {
            ops,
            status: if p5::en() { format!("HOME :: {user} · {on} PCs online") } else { format!("INICIO :: {user} · {on} PCs en línea") },
            notices,
            friends: amigos_ini,
            back,
            sharing: false,
            friend_avatars: Vec::new(),
        };
        let input = self.input_ok();
        let ctx = ui.ctx().clone();
        let ini = self.inicio.get_or_insert_with(|| Box::new(p5::inicio::Inicio::new(&ctx, &labels)));
        let input = input && self.avisos.is_none();
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let act = ini.ui(ui, &data, input);
        // (Android: el Inicio del móvil, con sus atajos BUSCAR · CHAT · MICRO)
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let act = {
            let a = ini.ui_movil(ui, &data, input);
            match p5::inicio::movil::atajo() {
                Some(p5::inicio::movil::Atajo::Buscar) => {
                    self.ir(Pantalla::Biblioteca);
                    p5::focus_field(ui.ctx(), "bib_buscar");
                }
                Some(p5::inicio::movil::Atajo::Chat) => self.ir(Pantalla::Amigos),
                Some(p5::inicio::movil::Atajo::Micro) => {
                    let mut c = crate::cfg::get();
                    c.voice_default = !c.voice_default;
                    self.aviso = Some((if c.voice_default { tx("MICRO ACTIVADO EN LAS SALAS", "MIC ON IN ROOMS") } else { tx("MICRO DESACTIVADO EN LAS SALAS", "MIC OFF IN ROOMS") }, Instant::now()));
                    crate::cfg::set(c);
                }
                None => {}
            }
            a
        };
        if self.avisos.is_some() {
            self.avisos_ui(ui);
        }
        let Some(act) = act else { return };
        match act {
            p5::inicio::Action::Open(0) => self.ir(Pantalla::Biblioteca),
            p5::inicio::Action::Open(1) => {
                crate::account::send(puente_proto::AccReq::Get);
                self.ir(Pantalla::Conectar);
            }
            p5::inicio::Action::Open(3) => self.ir(Pantalla::Amigos),
            p5::inicio::Action::Open(4) => {
                self.psub = 0;
                self.ir(Pantalla::Perfil);
            }
            p5::inicio::Action::Open(5) => self.ir(Pantalla::Ajustes),
            p5::inicio::Action::Open(_) => self.aviso = Some((tx("LA VITA NO COMPARTE SU PANTALLA", "THE VITA DOESN'T SHARE ITS SCREEN"), Instant::now())),
            p5::inicio::Action::Notices => self.avisos = Some(Box::new(p5::avisos::Avisos::new(ui.ctx()))),
            p5::inicio::Action::Back if self.sesion.as_ref().is_some_and(|s| s.viva()) => self.ir(Pantalla::Jugando),
            _ => {}
        }
    }

    fn conectar(&mut self, ui: &mut egui::Ui) {
        use p5::conectar::{Action, Pc, State};
        let ctx = ui.ctx().clone();
        let pcs = crate::account::my_pcs();
        let list: Vec<Pc> = pcs
            .iter()
            .map(|pc| Pc {
                id: pc.id.clone(),
                label: pc.label.clone(),
                state: if !pc.online {
                    State::Off
                } else if pc.closed {
                    State::Closed
                } else if pc.away {
                    State::Away
                } else if pc.local {
                    State::InUse
                } else if !pc.game.is_empty() {
                    State::Playing
                } else {
                    State::Free
                },
                game: pc.game.clone(),
                players: pc.players as u32,
                can_join: pc.join.is_some(),
                can_wake: false,
                waking: None,
                owner: String::new(),
                ping: pc.srv,
                net: if pc.online { "INTERNET".into() } else { String::new() },
                gpu: pc.gpu.clone(),
                cpu: pc.cpu.clone(),
                res: pc.res.clone(),
                up: None,
                quality: 0,
            })
            .collect();
        let busy = self.conectando.is_some();
        let msg = if busy { tx("CONECTANDO…", "CONNECTING…") } else { self.msg.clone() };
        let input = self.input_ok();
        let con = self.conectar.get_or_insert_with(|| Box::new(p5::conectar::Conectar::new(&ctx)));
        let act = con.ui(ui, p5::conectar::Data { pcs: list, notices: 0, msg, busy, code: &mut self.f_code, code_pw: &mut self.f_code_pw, server_msg: crate::account::message(), my_code: None, toggles: [false, true, true] }, input);
        match act {
            Some(Action::Back) => self.ir(Pantalla::Inicio),
            Some(Action::Connect(id)) if !busy => {
                let Some(join) = pcs.iter().find(|p| p.id == id).and_then(|p| p.join.clone()) else {
                    self.msg = tx("Ese PC no está disponible ahora", "That PC isn't available now");
                    return;
                };
                self.msg.clear();
                self.pc_sesion = id.clone();
                let (tx_, rx) = mpsc::channel();
                self.conectando = Some(rx);
                std::thread::Builder::new()
                    .name("conectar".into())
                    .stack_size(512 * 1024)
                    .spawn(move || {
                        let r = crate::store::Store::open().and_then(|st| crate::connect::connect_owner(&st, &crate::connect::ServerInfo::default(), &join)).map_err(|e| format!("No se pudo conectar: {e:#}"));
                        let _ = tx_.send(r);
                    })
                    .ok();
            }
            Some(Action::Connect(_)) => {}
            Some(_) => self.aviso = Some((tx("NO DISPONIBLE EN LA VITA", "NOT AVAILABLE ON THE VITA"), Instant::now())),
            None => {}
        }
    }

    /// Conectarse a uno de mis PCs (desde Conectar o la Biblioteca).
    pub(crate) fn conectar_a(&mut self, id: &str) -> bool {
        if self.conectando.is_some() {
            return false;
        }
        let Some(join) = crate::account::my_pcs().into_iter().find(|p| p.id == id).and_then(|p| p.join) else {
            self.msg = tx("Ese PC no está disponible ahora", "That PC isn't available now");
            return false;
        };
        self.msg.clear();
        self.pc_sesion = id.to_string();
        let (tx_, rx) = mpsc::channel();
        self.conectando = Some(rx);
        std::thread::Builder::new()
            .name("conectar".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let r = crate::store::Store::open().and_then(|st| crate::connect::connect_owner(&st, &crate::connect::ServerInfo::default(), &join)).map_err(|e| format!("No se pudo conectar: {e:#}"));
                let _ = tx_.send(r);
            })
            .ok();
        true
    }

    /// Entrar como invitado (invitación de un amigo).
    pub(crate) fn unirse(&mut self, join: crate::account::JoinInfo, via: crate::account::GuestVia) {
        if self.conectando.is_some() {
            return;
        }
        self.msg.clear();
        self.pc_sesion = join.host.clone();
        let (tx_, rx) = mpsc::channel();
        self.conectando = Some(rx);
        std::thread::Builder::new()
            .name("unirse".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let r = crate::store::Store::open().and_then(|st| crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &join, &via)).map_err(|e| format!("No se pudo unir: {e:#}"));
                let _ = tx_.send(r);
            })
            .ok();
        self.ir(Pantalla::Conectar);
    }

    /// Sobre el vídeo: los datos de la sesión (a la izquierda, arriba o abajo) y cómo salir.
    fn jugando(&mut self, ui: &mut egui::Ui) {
        let screen = ui.max_rect();
        let l = p5::Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let Some(s) = &self.sesion else { return };
        let e = s.estado.lock().unwrap();
        if e.frames == 0 {
            p.rect_filled(screen, 0.0, p5::N);
            p5::primera::floor(&p, &l, self.t0.elapsed().as_secs_f32());
            let sub = e.error.clone().map(|e| e.to_uppercase()).unwrap_or_else(|| tx("ESPERANDO LA IMAGEN DEL OTRO PC…", "WAITING FOR THE OTHER PC'S PICTURE…"));
            p5::text(&p, &l, 960.0, 500.0, egui::Align2::CENTER_CENTER, &s.peer_name.to_uppercase(), p5::bc(), 96.0, 2.0, p5::B);
            p5::text(&p, &l, 960.0, 610.0, egui::Align2::CENTER_CENTER, &sub, p5::mono(), 28.0, 2.0, p5::G4);
        }
        let cfg = e.config.as_ref().map(|c| format!("{}x{} {} fps", c.width, c.height, c.fps)).unwrap_or_default();
        let txt = format!("{} · {cfg} · {} kbps · {} ms · pérdida {:.1} % · {}", s.peer_name, e.kbps, e.rtt_us / 1000, e.loss_permille as f32 / 10.0, e.decoder);
        drop(e);
        if crate::cfg::get().stats && self.sala.is_none() {
            let g = p5::galley(&p, &l, &txt, p5::mono(), 20.0, 1.0, p5::B);
            let tam = g.size() + egui::vec2(l.s(16.0), l.s(8.0));
            // (en el móvil, abajo: arriba están L2 y la pestaña SALA del mando táctil)
            let min = if cfg!(any(target_os = "android", target_os = "ios")) { l.p(16.0, 1068.0) - egui::vec2(0.0, tam.y) } else { l.p(16.0, 12.0) };
            let r = egui::Rect::from_min_size(min, tam);
            p.rect_filled(r, 0.0, egui::Color32::from_black_alpha(150));
            p.galley(r.min + egui::vec2(l.s(8.0), l.s(4.0)), g, p5::B);
        }
        if self.sala.is_none() {
            p5::text(&p, &l, 1904.0, 1064.0, egui::Align2::RIGHT_BOTTOM, &tx("START + SELECT: MENÚ", "START + SELECT: MENU"), p5::mono(), 20.0, 1.0, egui::Color32::from_white_alpha(120));
        }
        ui.ctx().request_repaint();
    }

    /// Devuelve el búfer de un fotograma ya subido a la GPU (se reutiliza).
    pub fn video_devolver(&mut self, img: crate::video::Yuv) {
        if let Some(s) = &self.sesion {
            s.estado.lock().unwrap().libre = Some(img.data);
        }
    }

    /// El vídeo a pintar este fotograma (si hay uno nuevo, se devuelve para subirlo).
    pub fn video_nuevo(&mut self) -> Option<crate::video::Yuv> {
        let s = self.sesion.as_ref()?;
        let mut e = s.estado.lock().unwrap();
        if e.frames == self.frame_visto {
            return None;
        }
        self.frame_visto = e.frames;
        e.frame.take()
    }

    pub fn jugando_ahora(&self) -> bool {
        matches!(self.pantalla, Pantalla::Jugando) && self.sesion.as_ref().is_some_and(|s| s.estado.lock().unwrap().frames > 0)
    }

    pub fn salir_partida(&mut self) {
        if let Some(s) = &self.sesion {
            s.parar();
        }
    }
}
