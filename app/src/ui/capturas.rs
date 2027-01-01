//! Autoprueba: capturas de la ventana con datos de ejemplo.

use super::*;

pub(super) fn capture_mode() -> bool {
    std::env::var_os("PUENTE_CAPTURAS").is_some()
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Shot {
    Menu,
    Home,
    Profile,
    Hosts,
    Settings,
    Help,
    Clients,
    Remote,
    Overlay,
    Friends,
    LocalOverlay,
    Controls,
}

pub(super) struct Capture {
    pub(super) out: std::path::PathBuf,
    /// (pantalla, inglés, claro)
    pub(super) shots: Vec<(Shot, bool, bool)>,
    pub(super) idx: usize,
    pub(super) frames: u32,
    pub(super) requested: bool,
    pub(super) saved: Vec<String>,
    pub(super) image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

/// `puente --prueba-ui SALIDA`: abre la ventana con datos de ejemplo y guarda una captura de cada
/// pantalla (español/inglés, oscuro/claro) para revisarlas.
pub fn run_capture(out: std::path::PathBuf) -> anyhow::Result<()> {
    unsafe { std::env::set_var("PUENTE_CAPTURAS", "1") };
    std::fs::create_dir_all(&out)?;
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Bridge;Gate").with_icon(app_icon()).with_inner_size([1180.0, 760.0]), ..Default::default() };
    let tray = Arc::new(TrayFlags::default());
    eframe::run_native(
        "Puente",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let mut a = App::new(&cc.egui_ctx, tray);
            use Shot::*;
            let mut shots: Vec<(Shot, bool, bool)> = [Menu, Home, Profile, Hosts, Clients, Settings, Help, Remote, Overlay, Friends, LocalOverlay, Controls].iter().map(|&s| (s, false, false)).collect();
            shots.extend([Menu, Home, Hosts, Settings, Remote, Overlay, Friends].iter().map(|&s| (s, true, true)));
            a.capture = Some(Capture { out, shots, idx: 0, frames: 0, requested: false, saved: Vec::new(), image: Default::default() });
            a.fake_data();
            Ok(Box::new(a))
        }),
    )
    .map_err(|e| anyhow::anyhow!("ventana: {e}"))
}

impl App {
    /// Datos de ejemplo (PCs, conexiones, juegos) para las capturas.
    pub(super) fn fake_data(&mut self) {
        let g = |id: &str, name: &str, played: u64| Game { id: id.into(), name: name.into(), source: "Steam".into(), fav: false, played, last: crate::store::now_secs().saturating_sub(86400 * 2), emus: vec![] };
        let games = vec![g("custom:10", "Neon Drift", 123 * 3600), g("custom:11", "Hollow Peaks", 40 * 3600), g("custom:12", "Grid Zero", 300 * 3600), g("custom:13", "Star Courier", 0), g("custom:14", "Paper Moon", 15 * 3600)];
        self.local = games.clone();
        self.prof.name = "Nova".into();
        let sh: Shared = Arc::new(Mutex::new(LibShared::default()));
        {
            let mut s = sh.lock().unwrap();
            s.games = games;
            s.running = true;
            s.status = crate::library::GameStatus { state: "jugando".into(), name: "Neon Drift".into(), msg: String::new(), desk: String::new() };
            let mv = |id: u32, user: &str, device: &str, admin: bool, keyboard: bool, wants: bool| crate::room::MemberView { id, user: user.into(), device: device.into(), admin, keyboard, wants_keyboard: wants, pcs: if id == 1 { 2 } else { 1 }, spectator: id == 3, muted: false, slot: if id == 3 { 0 } else { id as u8 }, wants_play: id == 3, queued: 0, ..Default::default() };
            s.room = Some(crate::room::RoomView {
                you: 1,
                members: vec![mv(1, "Nova", "PORTATIL", true, true, false), mv(2, "Marc", "PC-MARC", false, false, true), mv(3, "Laia", "SOBREMESA", false, false, false)],
                max: 4,
                closed: false,
                pads_locked: false,
                ps4_extra: 0,
                guests_launch: false,
                others_invite: true,
                max_spectators: 4,
                vote: Some(crate::room::VoteView { text: "cambiar a «Paper Moon»".into(), kind: Some(crate::room::VoteKind::Game { id: "custom:14".into(), name: "Paper Moon".into() }), by: "Marc".into(), yes: 1, no: 0, needed: 2, secs_left: 21, mine: None }),
                last_vote: None,
                last_vote_kind: None,
                status: "jugando".into(),
                game: "Neon Drift".into(),
                picked: String::new(),
                reserved: vec![(3, "Pau".into(), 95)],
                orders: true,
            });
            s.join_asks = vec![(9, "Pau · PC-PAU".into(), std::time::Instant::now())];
            s.chat = vec![(1, "Marc".into(), "¿Una partida más?".into()), (2, "nova-PORTATIL".into(), "Venga, la última".into())];
            s.speaking.insert(2, std::time::Instant::now() + Duration::from_secs(3600));
        }
        self.shared = Some(sh);
        self.connected_to = Some("PC del salón".into());
        self.play_started = std::time::Instant::now().checked_sub(Duration::from_secs(21 * 60)).map(|t| ("Neon Drift".to_string(), t));
        // amigos de ejemplo
        use puente_proto::{AccountInfo, DeviceInfo, FriendInfo};
        let dev = |id: &str, label: &str, online: bool, status: &str| DeviceInfo { id: id.into(), label: label.into(), online, status: status.into(), wake: false };
        let id = crate::store::Identity::generate().unwrap();
        let join = crate::account::JoinInfo::new(&id, "PC-MARC", "Paper Moon").unwrap();
        crate::account::set_example(
            AccountInfo {
                name: Some("nova".into()),
                devices: vec![dev("A", "PORTATIL", true, ""), dev("B", "PC-SALON", false, "")],
                friends: vec![
                    FriendInfo { name: "marc".into(), devices: vec![dev("C", "PC-MARC", true, r#"{"game":"Paper Moon","players":2,"max":4}"#)] },
                    FriendInfo { name: "laia".into(), devices: vec![dev("D", "SOBREMESA", false, "")] },
                ],
                requests_in: vec!["pau".into()],
                requests_out: vec!["nuria".into()],
                blocked: vec![],
                link_requests: vec![dev("E", "TELE-SALON", true, "")],
                pending_link: None,
                has_password: true,
                groups: vec![("Familia".into(), vec!["laia".into()]), ("Cole".into(), vec!["marc".into()])],
            },
            vec![crate::account::Invite { from: "marc".into(), join, token: "t".into(), at: std::time::Instant::now() }],
        );
    }

    pub(super) fn capture_step(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        // ¿llegó la captura pedida?
        let Some(c) = self.capture.as_mut() else { return };
        let shot = c.image.lock().unwrap().take();
        if let Some(img) = shot {
            let (s, en, light) = c.shots[c.idx];
            let name = format!("{:02}-{:?}-{}-{}.png", c.idx + 1, s, if en { "en" } else { "es" }, if light { "claro" } else { "oscuro" }).to_lowercase();
            let px: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            if let Some(i) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, px) {
                if i.save(c.out.join(&name)).is_ok() {
                    c.saved.push(name);
                }
            }
            c.idx += 1;
            c.frames = 0;
            c.requested = false;
        }
        if c.idx >= c.shots.len() {
            let _ = std::fs::write(c.out.join("capturas.txt"), c.saved.join("\n"));
            std::process::exit(if c.saved.len() == c.shots.len() { 0 } else { 1 });
        }
        // (que nada la oculte: oculta, egui deja de pintar y la captura no llegaría)
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        if c.frames == 0 {
            // preparar la pantalla
            let (s, en, light) = c.shots[c.idx];
            tracing::info!("captura {}: {:?} {} {}", c.idx + 1, s, if en { "en" } else { "es" }, if light { "claro" } else { "oscuro" });
            self.prof.lang = if en { "en".into() } else { "es".into() };
            let theme = if light { "claro" } else { "oscuro" };
            self.prof.theme = theme.into();
            self.applied_theme = None;
            self.overlay = false;
            self.overlay_local = false;
            self.ctl = None;
            self.conn = Conn::Idle;
            self.screen = match s {
                Shot::Menu => Screen::Menu,
                Shot::Home => Screen::Home,
                Shot::Profile => Screen::Profile,
                Shot::Hosts => Screen::Hosts,
                Shot::Settings => Screen::Settings(3),
                Shot::Help => Screen::Settings(6),
                Shot::Clients => Screen::Clients,
                Shot::Friends => Screen::Friends,
                Shot::Remote | Shot::Overlay => {
                    self.conn = Conn::Playing;
                    Screen::Remote
                }
                Shot::LocalOverlay => {
                    self.overlay = true;
                    self.overlay_local = true;
                    self.overlay_since = std::time::Instant::now() - Duration::from_secs(5);
                    Screen::Clients
                }
                Shot::Controls => {
                    self.conn = Conn::Playing;
                    let mut choice = crate::controls::Choice { custom: true, layout: Default::default() };
                    choice.layout.assign(0x21, crate::controls::Out::Button(crate::controls::A));
                    let acc = [("A", "Saltar"), ("X", "Ataque ligero"), ("B", "Ataque pesado"), ("Y", "Coger / lanzar arma"), ("RT", "Esquivar"), ("Start", "Menú / unirse")];
                    let info = crate::controls::GameInfo {
                        mando: "parcial".into(),
                        local: true,
                        acciones: acc.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
                        teclado: Default::default(),
                        nota: "Cada mando nuevo es un jugador: el J2 entra pulsando un botón en la selección de personaje.".into(),
                    };
                    self.ctl = Some(CtlEdit { game: "Brawlhalla".into(), choice, info: Arc::new(Mutex::new(Some(Some(info)))), wait: None, mods: egui::Modifiers::NONE, saved: false });
                    Screen::Remote
                }
            };
            if matches!(s, Shot::Overlay) {
                self.overlay = true;
                self.overlay_since = std::time::Instant::now() - Duration::from_secs(5);
            }
        }
        let c = self.capture.as_mut().unwrap();
        c.frames += 1;
        // unos fotogramas para que se asiente (carátulas generadas, tema…) y se pide la captura
        if c.frames == 12 && !c.requested {
            c.requested = true;
            let slot = c.image.clone();
            ctx.request_screenshot(move |img| *slot.lock().unwrap() = Some(img));
        }
        if c.frames > 200 {
            // (no llegó: se salta)
            c.idx += 1;
            c.frames = 0;
            c.requested = false;
        }
    }
}
