//! La app de la Vita: las mismas pantallas P5 que en el PC (bienvenida, Inicio, Conectar),
//! movidas con los datos reales de la cuenta, y la sesión de juego a pantalla completa.

use crate::sesion::{self, Sesion};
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
        }
    }

    /// (prueba sin pantalla) lo escrito en «tu usuario» al vincular.
    #[allow(dead_code)]
    pub fn campo_cuenta(&self) -> &str {
        &self.f_link
    }

    fn ir(&mut self, p: Pantalla) {
        self.pantalla = p;
        self.entrada = Instant::now();
        if let Some(i) = self.inicio.as_mut() {
            i.reenter();
        }
        if let Some(c) = self.conectar.as_mut() {
            c.reenter();
        }
    }

    fn input_ok(&self) -> bool {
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
            _ => {}
        }
        // conexión en curso
        if let Some(rx) = &self.conectando {
            match rx.try_recv() {
                Ok(Ok(conn)) => {
                    self.conectando = None;
                    let s = sesion::empezar(conn);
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
                self.ir(Pantalla::Conectar);
            }
        }

        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| match self.pantalla {
            Pantalla::Arranque => self.arranque(ui),
            Pantalla::Primera => self.primera(ui),
            Pantalla::Inicio => self.inicio(ui),
            Pantalla::Conectar => self.conectar(ui),
            Pantalla::Jugando => self.jugando(ui),
        });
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
        let pronto = tx("Muy pronto en la Vita.", "Coming soon on the Vita.");
        let conectar = if pcs.is_empty() {
            tx("Juega en otro de tus PCs desde aquí.", "Play on another of your PCs from here.")
        } else if p5::en() {
            format!("Play on another PC. {on} of {} computers on.", pcs.len())
        } else {
            format!("Juega en otro PC. {on} de {} equipos encendidos.", pcs.len())
        };
        let ops: [(String, String, String); 6] = [
            (labels[0].clone(), tx("La Biblioteca", "The Library"), pronto.clone()),
            (labels[1].clone(), tx("Conectar", "Connect"), conectar),
            (labels[2].clone(), tx("Compartir", "Share"), tx("La Vita no puede compartir su pantalla: solo jugar en tus PCs.", "The Vita can't share its screen: it only plays on your PCs.")),
            (labels[3].clone(), tx("Los Amigos", "Friends"), pronto.clone()),
            (labels[4].clone(), tx("Tu Perfil", "Your Profile"), pronto.clone()),
            (labels[5].clone(), tx("Ajustes", "Settings"), pronto),
        ];
        let user = crate::account::info().and_then(|i| i.name).unwrap_or_default();
        let data = p5::inicio::Data {
            ops,
            status: if p5::en() { format!("HOME :: {user} · {on} PCs online") } else { format!("INICIO :: {user} · {on} PCs en línea") },
            notices: 0,
            friends: (vec![], String::new(), String::new(), false),
            back: None,
            sharing: false,
        };
        let input = self.input_ok();
        let ctx = ui.ctx().clone();
        let ini = self.inicio.get_or_insert_with(|| Box::new(p5::inicio::Inicio::new(&ctx, &labels)));
        let Some(act) = ini.ui(ui, &data, input) else { return };
        match act {
            p5::inicio::Action::Open(1) => {
                crate::account::send(puente_proto::AccReq::Get);
                self.ir(Pantalla::Conectar);
            }
            p5::inicio::Action::Open(_) => self.aviso = Some((tx("MUY PRONTO EN LA VITA", "COMING SOON ON THE VITA"), Instant::now())),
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
            Some(_) => self.aviso = Some((tx("MUY PRONTO EN LA VITA", "COMING SOON ON THE VITA"), Instant::now())),
            None => {}
        }
    }

    /// Sobre el vídeo: los datos de la sesión (arriba a la izquierda) y cómo salir.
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
        let g = p5::galley(&p, &l, &txt, p5::mono(), 20.0, 1.0, p5::B);
        let r = egui::Rect::from_min_size(l.p(16.0, 12.0), g.size() + egui::vec2(l.s(16.0), l.s(8.0)));
        p.rect_filled(r, 0.0, egui::Color32::from_black_alpha(150));
        p.galley(r.min + egui::vec2(l.s(8.0), l.s(4.0)), g, p5::B);
        p5::text(&p, &l, 1904.0, 1064.0, egui::Align2::RIGHT_BOTTOM, &tx("START + SELECT: SALIR", "START + SELECT: QUIT"), p5::mono(), 20.0, 1.0, egui::Color32::from_white_alpha(120));
        ui.ctx().request_repaint();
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
