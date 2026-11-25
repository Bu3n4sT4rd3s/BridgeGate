//! Ventana de Puente (egui): jugar en un PC2 emparejado con la biblioteca de juegos y sus
//! carátulas, emparejar un PC nuevo y compartir este PC (modo host).
//! La sesión de juego se abre en su propia ventana de vídeo; esta sigue abierta para elegir juego.

use crate::{
    library::{Cmd, LibShared, Shared, UiLink},
    store::{PairedHost, Store},
};
use eframe::egui;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Play,
    Pair,
    Host,
}

enum Conn {
    Idle,
    Connecting(mpsc::Receiver<Result<(), String>>),
    Playing,
}

struct App {
    tab: Tab,
    store: Option<Store>,
    hosts: Vec<PairedHost>,
    sel: usize,
    pw: String,
    remember: bool,
    mbps: u32,
    conn: Conn,
    shared: Option<Shared>,
    cmd_tx: Option<mpsc::Sender<Cmd>>,
    msg: String,
    search: String,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    pair_id: String,
    pair_code: String,
    pair_pw: String,
    pair_pw2: String,
    pair_rx: Option<mpsc::Receiver<Result<String, String>>>,
    pair_msg: String,
    host_msg: String,
    autostart: Option<bool>,
}

impl App {
    fn new() -> Self {
        let store = Store::open().ok();
        let hosts = store.as_ref().and_then(|s| s.hosts().ok()).unwrap_or_default();
        let mut a = Self {
            tab: if hosts.is_empty() { Tab::Pair } else { Tab::Play },
            store,
            hosts,
            sel: 0,
            pw: String::new(),
            remember: false,
            mbps: 15,
            conn: Conn::Idle,
            shared: None,
            cmd_tx: None,
            msg: String::new(),
            search: String::new(),
            textures: HashMap::new(),
            pair_id: String::new(),
            pair_code: String::new(),
            pair_pw: String::new(),
            pair_pw2: String::new(),
            pair_rx: None,
            pair_msg: String::new(),
            host_msg: String::new(),
            autostart: None,
        };
        a.load_saved_password();
        a
    }

    fn load_saved_password(&mut self) {
        if let (Some(st), Some(h)) = (&self.store, self.hosts.get(self.sel)) {
            match st.saved_password(&h.host_id) {
                Some(p) => {
                    self.pw = p;
                    self.remember = true;
                }
                None => {
                    self.pw.clear();
                    self.remember = false;
                }
            }
        }
    }

    fn connect(&mut self) {
        let Some(host) = self.hosts.get(self.sel).cloned() else { return };
        if let Some(st) = &self.store {
            let _ = st.save_password(&host.host_id, self.remember.then_some(self.pw.as_str()));
        }
        let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        let (pw, mbps) = (self.pw.clone(), self.mbps);
        let link = UiLink { cmds: cmd_rx, shared: shared.clone() };
        std::thread::Builder::new()
            .name("sesion".into())
            .spawn(move || backend::play(host, pw, mbps, link, res_tx))
            .ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.textures.clear();
        self.conn = Conn::Connecting(res_rx);
        self.msg = "Conectando…".into();
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(c);
        }
    }

    fn texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(id) {
            return t.clone();
        }
        let data = self.shared.as_ref()?.lock().unwrap().covers.get(id)?.clone();
        let tex = data.and_then(|d| image::load_from_memory(&d).ok()).map(|img| {
            let img = img.thumbnail(240, 360).to_rgba8();
            let size = [img.width() as usize, img.height() as usize];
            ctx.load_texture(id, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR)
        });
        self.textures.insert(id.to_string(), tex.clone());
        tex
    }

    fn play_tab(&mut self, ui: &mut egui::Ui) {
        // Estado de la conexión
        if let Conn::Connecting(rx) = &self.conn {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.conn = Conn::Playing;
                    self.msg.clear();
                }
                Ok(Err(e)) => {
                    self.conn = Conn::Idle;
                    self.msg = e;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.conn = Conn::Idle,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if matches!(self.conn, Conn::Playing) {
            let (running, err) = self.shared.as_ref().map(|s| {
                let g = s.lock().unwrap();
                (g.running, g.error.clone())
            }).unwrap_or((false, None));
            if !running {
                self.conn = Conn::Idle;
                self.msg = err.map(|e| format!("La sesión terminó: {e}")).unwrap_or_else(|| "Sesión terminada.".into());
            }
        }

        if !matches!(self.conn, Conn::Playing) {
            if self.hosts.is_empty() {
                ui.label("Este PC aún no está emparejado con ningún PC2. Ve a «Emparejar».");
                return;
            }
            ui.add_space(8.0);
            ui.label("PC2:");
            let before = self.sel;
            for (i, h) in self.hosts.iter().enumerate() {
                ui.radio_value(&mut self.sel, i, format!("{}  ({})", h.name, h.host_id));
            }
            if self.sel != before {
                self.load_saved_password();
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Contraseña:");
                ui.add(egui::TextEdit::singleline(&mut self.pw).password(true).desired_width(220.0));
                ui.checkbox(&mut self.remember, "Recordar en este PC");
            });
            ui.horizontal(|ui| {
                ui.label("Mbps máximos:");
                ui.add(egui::Slider::new(&mut self.mbps, 3..=50));
                ui.label("(con Wi-Fi floja, 8)");
            });
            ui.add_space(8.0);
            let busy = matches!(self.conn, Conn::Connecting(_));
            if ui.add_enabled(!busy && !self.pw.is_empty(), egui::Button::new(if busy { "Conectando…" } else { "Conectar" })).clicked() {
                self.connect();
            }
            if !self.msg.is_empty() {
                ui.add_space(6.0);
                ui.label(&self.msg);
            }
            return;
        }

        // Conectado: biblioteca
        let (games, status) = self.shared.as_ref().map(|s| {
            let g = s.lock().unwrap();
            (g.games.clone(), g.status.clone())
        }).unwrap_or_default();
        ui.horizontal(|ui| {
            match status.state.as_str() {
                "abriendo" => ui.label(format!("Abriendo «{}»…", status.name)),
                "jugando" => ui.label(format!("Jugando a «{}»", status.name)),
                "cerrando" => ui.label(format!("Cerrando «{}»…", status.name)),
                "bloqueado" | "error" => ui.label(format!("«{}»: {}", status.name, status.msg)),
                _ => ui.label("Elige un juego (se abre en el PC2 y lo ves en la ventana de vídeo)."),
            };
            if matches!(status.state.as_str(), "abriendo" | "jugando") && ui.button("Cerrar juego").clicked() {
                self.send(Cmd::Close);
            }
            if ui.button("Desconectar").clicked() {
                if let Some(s) = &self.shared {
                    s.lock().unwrap().quit = true;
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Buscar:");
            ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(240.0));
            ui.label(format!("{} juegos", games.len()));
        });
        ui.separator();
        let filter = self.search.to_lowercase();
        let ctx = ui.ctx().clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for g in games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)) {
                    let tex = self.texture(&ctx, &g.id);
                    ui.vertical(|ui| {
                        ui.set_width(124.0);
                        let size = egui::vec2(120.0, 180.0);
                        let resp = match &tex {
                            Some(t) => ui.add(egui::Image::from_texture(egui::load::SizedTexture::from_handle(t)).fit_to_exact_size(size).corner_radius(6.0).sense(egui::Sense::click())),
                            None => ui.add_sized(size, egui::Button::new(egui::RichText::new(&g.name).size(15.0)).wrap()),
                        };
                        let resp = resp.on_hover_text(format!("{} ({})", g.name, g.source));
                        if resp.clicked() {
                            self.send(Cmd::LaunchId(g.id.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Abrir").clicked() {
                                self.send(Cmd::LaunchId(g.id.clone()));
                                ui.close();
                            }
                            if ui.button("Ocultar (no es un juego)").clicked() {
                                self.send(Cmd::HideId(g.id.clone()));
                                ui.close();
                            }
                        });
                        ui.label(egui::RichText::new(&g.name).small());
                    });
                }
            });
        });
    }

    fn pair_tab(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.pair_rx {
            if let Ok(r) = rx.try_recv() {
                self.pair_rx = None;
                match r {
                    Ok(name) => {
                        self.pair_msg = format!("¡Emparejado con «{name}»! Ya puedes jugar.");
                        self.hosts = self.store.as_ref().and_then(|s| s.hosts().ok()).unwrap_or_default();
                        self.pair_pw.clear();
                        self.pair_pw2.clear();
                        self.pair_code.clear();
                    }
                    Err(e) => self.pair_msg = e,
                }
            }
        }
        ui.add_space(8.0);
        ui.label("En el PC2: abre Puente en modo host y escribe «e» para ver su ID y un código de un solo uso.");
        ui.add_space(6.0);
        egui::Grid::new("pair").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label("ID del PC2:");
            ui.add(egui::TextEdit::singleline(&mut self.pair_id).hint_text("ABCD-EFGH-IJKL-MNOP").desired_width(240.0));
            ui.end_row();
            ui.label("Código:");
            ui.add(egui::TextEdit::singleline(&mut self.pair_code).desired_width(240.0));
            ui.end_row();
            ui.label("Contraseña nueva:");
            ui.add(egui::TextEdit::singleline(&mut self.pair_pw).password(true).desired_width(240.0));
            ui.end_row();
            ui.label("Repítela:");
            ui.add(egui::TextEdit::singleline(&mut self.pair_pw2).password(true).desired_width(240.0));
            ui.end_row();
        });
        if let Some(st) = &self.store {
            if let Ok(me) = st.identity() {
                ui.label(format!("Este PC se presentará como «{}» (huella {}). Comprueba la huella en el PC2.", me.name, crate::store::huella(&me.noise_public)));
            }
        }
        ui.add_space(6.0);
        let busy = self.pair_rx.is_some();
        if ui.add_enabled(!busy, egui::Button::new(if busy { "Esperando a que aceptes en el PC2…" } else { "Emparejar" })).clicked() {
            if self.pair_pw.chars().count() < crate::auth::MIN_PASSWORD {
                self.pair_msg = format!("La contraseña debe tener al menos {} caracteres.", crate::auth::MIN_PASSWORD);
            } else if self.pair_pw != self.pair_pw2 {
                self.pair_msg = "Las contraseñas no coinciden.".into();
            } else {
                let (tx, rx) = mpsc::channel();
                let (id, code, pw) = (self.pair_id.trim().to_string(), self.pair_code.trim().to_string(), self.pair_pw.clone());
                std::thread::spawn(move || {
                    let r = (|| -> anyhow::Result<String> {
                        let st = Store::open()?;
                        Ok(crate::connect::pair(&st, &crate::connect::ServerInfo::default(), &id, &code, &pw)?.name)
                    })();
                    let _ = tx.send(r.map_err(|e| format!("No se pudo emparejar: {e:#}")));
                });
                self.pair_rx = Some(rx);
                self.pair_msg = "Conectando… acepta la petición en el PC2.".into();
            }
        }
        if !self.pair_msg.is_empty() {
            ui.label(&self.pair_msg);
        }
    }

    fn host_tab(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.label("Comparte los juegos de ESTE PC (será el PC2) para jugarlos desde otro.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Compartir en segundo plano").on_hover_text("Sin ventana: icono junto al reloj (emparejar, desconectar, salir)").clicked() {
                self.host_msg = match backend::start_host(true) {
                    Ok(()) => "Compartiendo: busca el icono de Puente junto al reloj.".into(),
                    Err(e) => format!("No se pudo iniciar: {e:#}"),
                };
            }
            if ui.button("Compartir con ventana de consola").on_hover_text("Con órdenes de texto: e, j, l, r N, o N…").clicked() {
                self.host_msg = match backend::start_host(false) {
                    Ok(()) => "Modo host abierto en su propia ventana.".into(),
                    Err(e) => format!("No se pudo iniciar: {e:#}"),
                };
            }
        });
        ui.add_space(8.0);
        let mut on = *self.autostart.get_or_insert_with(backend::autostart_enabled);
        if ui.checkbox(&mut on, "Compartir siempre al encender el PC (en segundo plano)").changed() {
            // pide permiso de administrador una vez
            self.host_msg = if backend::set_autostart(on) {
                if on { "Activado: al iniciar sesión, Puente compartirá este PC en segundo plano." } else { "Desactivado." }.into()
            } else {
                "No se pudo cambiar (¿se canceló el permiso de administrador?).".into()
            };
            self.autostart = Some(backend::autostart_enabled());
        }
        if !self.host_msg.is_empty() {
            ui.add_space(6.0);
            ui.label(&self.host_msg);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("pestanas").show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Puente");
                ui.add_space(16.0);
                ui.selectable_value(&mut self.tab, Tab::Play, "Jugar");
                ui.selectable_value(&mut self.tab, Tab::Pair, "Emparejar");
                ui.selectable_value(&mut self.tab, Tab::Host, "Compartir este PC");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(crate::update::version_text()).small().weak());
                });
            });
        });
        if backend::offer_install() {
            egui::Panel::top("instalar").show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Puente no está instalado en este PC (se ejecuta desde esta carpeta).");
                    if ui.button("Instalar").on_hover_text("Menú Inicio, escritorio, desinstalador y exclusión de Defender").clicked() {
                        match backend::install() {
                            Ok(()) => std::process::exit(0),
                            Err(e) => self.msg = format!("No se pudo instalar: {e:#}"),
                        }
                    }
                });
            });
        }
        egui::CentralPanel::default_margins().show(ui, |ui| match self.tab {
            Tab::Play => self.play_tab(ui),
            Tab::Pair => self.pair_tab(ui),
            Tab::Host => self.host_tab(ui),
        });
        // Mientras hay algo en marcha, refrescar (estado del juego, carátulas que llegan…).
        if !matches!(self.conn, Conn::Idle) || self.pair_rx.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
    }
}

/// Abre la ventana de Puente (bloquea hasta cerrarla).
pub fn run() -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Puente").with_inner_size([980.0, 680.0]).with_min_inner_size([640.0, 420.0]),
        ..Default::default()
    };
    eframe::run_native("Puente", options, Box::new(|_cc| Ok(Box::new(App::new())))).map_err(|e| anyhow::anyhow!("ventana: {e}"))
}

#[cfg(windows)]
mod backend {
    use super::*;

    pub fn play(host: PairedHost, pw: String, mbps: u32, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let shared = link.shared.clone();
        let r = (|| -> anyhow::Result<crate::connect::Connected> {
            let st = Store::open()?;
            crate::win::firewall::ensure_in_background();
            crate::connect::connect(&st, &crate::connect::ServerInfo::default(), &host, &pw, false)
        })();
        let conn = match r {
            Ok(c) => c,
            Err(e) => {
                let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
                return;
            }
        };
        shared.lock().unwrap().running = true;
        let _ = res.send(Ok(()));
        let args = crate::client::ClientArgs { res: None, fps: 60, mbps, codec: "auto".into() };
        if let Err(e) = crate::client::run(args, conn, Some(link)) {
            let mut g = shared.lock().unwrap();
            g.error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
    }

    pub fn start_host(background: bool) -> anyhow::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut c = std::process::Command::new(std::env::current_exe()?);
        c.arg("--host");
        if background {
            c.arg("--segundo-plano").creation_flags(CREATE_NO_WINDOW);
        } else {
            c.creation_flags(CREATE_NEW_CONSOLE);
        }
        c.spawn()?;
        Ok(())
    }

    pub fn autostart_enabled() -> bool {
        crate::win::autostart::enabled()
    }

    pub fn offer_install() -> bool {
        !crate::win::install::running_installed()
    }

    /// Instala y abre la copia instalada (la UI se cierra después).
    pub fn install() -> anyhow::Result<()> {
        let exe = crate::win::install::install()?;
        std::process::Command::new(exe).spawn()?;
        Ok(())
    }

    pub fn set_autostart(on: bool) -> bool {
        crate::win::autostart::request(on)
    }
}

#[cfg(not(windows))]
mod backend {
    use super::*;

    pub fn play(_host: PairedHost, _pw: String, _mbps: u32, _link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let _ = res.send(Err("solo funciona en Windows".into()));
    }

    pub fn start_host(_background: bool) -> anyhow::Result<()> {
        anyhow::bail!("solo funciona en Windows")
    }

    pub fn autostart_enabled() -> bool {
        false
    }

    pub fn offer_install() -> bool {
        false
    }

    pub fn install() -> anyhow::Result<()> {
        anyhow::bail!("solo funciona en Windows")
    }

    pub fn set_autostart(_on: bool) -> bool {
        false
    }
}
