//! Lo que la ventana pide al resto de Puente, fuera de Windows: solo el cliente; lo demás, vacío. (Las
//! mismas funciones que `backend_windows.rs`.)

use super::*;

pub struct Host {
    pub host_id: String,
}

impl Host {
    pub fn playing(&self) -> Option<(String, String)> {
        None
    }
    pub fn playing_since(&self) -> Option<(String, u64)> {
        None
    }
    pub fn room_view(&self) -> Option<crate::room::RoomView> {
        None
    }
    pub fn pads_locked(&self) -> bool {
        false
    }
    pub fn room_cmd(&self, _c: crate::room::RoomCmd) {}
    pub fn local_start(&self) {}
    pub fn local_stop(&self) {}
    pub fn local_id(&self) -> Option<u32> {
        None
    }
    pub fn local_chat(&self, _t: &str) -> Result<(), String> {
        Ok(())
    }
    pub fn chat_lines(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    pub fn join_asks(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    pub fn answer_ask(&self, _id: u32, _ok: bool) {}
    pub fn invite_friend(&self, _to: &str, _s: bool) -> anyhow::Result<()> {
        Ok(())
    }
    pub fn new_code(&self, _m: u32, _u: u32, _p: &str, _s: bool) -> anyhow::Result<String> {
        Ok(String::new())
    }
    pub fn disconnect(&self) {}
}

/// Mac/Linux no comparten pantalla, pero sí se registran en el servidor: la cuenta, los amigos y
/// los avisos van por esa conexión (sin ella la app se quedaba en «Conectando con el servidor…»).
pub fn start_host(_a: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> anyhow::Result<Host> {
    use crate::connect::{HostCtx, ServerInfo};
    let store = crate::store::Store::open()?;
    let identity = store.identity()?;
    let host_id = identity.host_id()?;
    let ctx = std::sync::Arc::new(HostCtx {
        identity,
        server: ServerInfo::default(),
        guard: Mutex::new(crate::auth::Guard::default()),
        on_connected: Box::new(|_| {}),
        can_connect: Box::new(|_: &str| Some(tx!("este equipo no comparte su pantalla", "this computer doesn't share its screen").to_string())),
        should_serve: Box::new(|| true),
        force_relay: false,
    });
    std::thread::Builder::new().name("servidor".into()).spawn(move || crate::connect::run_host(ctx))?;
    Ok(Host { host_id })
}
pub fn local_games() -> Vec<Game> {
    Vec::new()
}
pub fn game_status() -> crate::library::GameStatus {
    Default::default()
}
pub fn game_presence() -> String {
    String::new()
}
pub fn room_labels() -> Vec<String> {
    Vec::new()
}

pub fn stats_text() -> String {
    crate::portatil::stats_text()
}
pub fn sensitivity() -> f64 {
    crate::portatil::sensitivity()
}
pub fn input_paused() -> bool {
    false
}
pub fn set_input_paused(_on: bool) {}
pub fn view_monitor() -> u8 {
    crate::net::VIEW_DEFAULT
}
pub fn take_screenshot() {
    crate::portatil::take_screenshot();
}
pub fn save_clip() {
    crate::portatil::save_clip();
}
pub fn capture_result() -> Option<(String, bool)> {
    crate::clip::last_result()
}
pub fn set_view_monitor(_v: u8) {}
pub fn stretch() -> u8 {
    0
}
pub fn set_stretch(_v: u8) {}
pub fn virtual_display() -> bool {
    false
}
pub fn set_virtual_display(_on: bool) {}
pub fn stream_muted() -> bool {
    false
}
pub fn set_stream_muted(_on: bool) {}
pub fn mic() -> bool {
    crate::portatil::mic()
}
pub fn forget_session() {
    crate::portatil::set_mic(false);
}
pub fn set_mic(on: bool) {
    crate::portatil::set_mic(on)
}
pub fn desktop_mouse() -> bool {
    false
}
pub fn set_desktop_mouse(_on: bool) {}
pub fn set_sensitivity(k: f64) {
    crate::portatil::set_sensitivity(k)
}
pub fn take_overlay_request() -> bool {
    false
}
pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
    None
}
pub fn video_client_rect() -> Option<(i32, i32, i32, i32)> {
    None
}
pub fn request_backdrop() {}
pub fn take_backdrop() -> Option<(usize, usize, Vec<u8>)> {
    None
}
pub fn conn_bad() -> bool {
    false
}

pub fn low_quality() -> bool {
    false
}

pub fn set_low_quality(_on: bool) {}

pub fn video_fullscreen() -> bool {
    false
}
pub fn set_video_fullscreen(_on: bool) {}
// (el cliente portátil pinta el juego en la ventana de Puente: volver al juego = quitar el menú)
pub fn focus_video() {
    crate::portatil::back_to_game();
}
pub fn focus_video_now() {
    crate::portatil::back_to_game();
}
pub fn set_pc_quality_own(on: bool) {
    crate::net_cliente::PC_QUALITY_OWN.store(on, std::sync::atomic::Ordering::SeqCst);
}
pub fn pc_quality_own() -> bool {
    crate::net_cliente::PC_QUALITY_OWN.load(std::sync::atomic::Ordering::SeqCst)
}
pub fn overlay_test_state() -> String {
    String::new()
}
pub fn overlay_test_start() {}
pub struct Pad {
    pub player: usize,
    pub name: String,
    pub battery: Option<i32>,
    pub charging: bool,
}
pub fn pads() -> Vec<Pad> {
    crate::pads::pads().into_iter().map(|p| Pad { player: p.player, name: p.name, battery: p.battery, charging: p.charging }).collect()
}
pub fn first_instance() -> bool {
    true
}
pub fn close_other_instances() {}
pub fn close_other_instances_quiet() -> bool {
    false
}
pub fn local_games_all() -> Vec<(Game, GameCfg)> {
    Vec::new()
}
pub fn local_cover(_id: &str) -> Option<Vec<u8>> {
    None
}
pub fn launch_local(_id: &str) {}
pub fn game_path(_id: &str) -> String {
    String::new()
}
pub fn local_overlay_request() -> bool {
    false
}
pub fn host_hotkeys(_on: bool) {}
#[derive(Default, Clone)]
pub struct WakeState {
    pub report: Option<()>,
    pub analyzing: bool,
    pub test: Option<bool>,
    pub shutdown_pending: bool,
}
pub fn wake_state() -> WakeState {
    WakeState::default()
}
pub fn wake_verdict(_r: &()) -> Vec<(Option<bool>, String)> {
    Vec::new()
}
pub fn wake_refresh() {}
pub fn wake_prepare() {}
pub fn wake_test() {}
pub fn wake_cancel_shutdown() {}
pub fn local_lock_request() -> bool {
    false
}
pub fn local_overlay_rect() -> Option<(i32, i32, i32, i32)> {
    None
}
pub fn local_game_minimized() -> bool {
    false
}
pub fn local_game_fullscreen() -> bool {
    false
}
pub fn overlay_nofocus(_on: bool) {}
pub fn overlay_nofocus_on() -> bool {
    false
}
pub fn overlay_nofocus_keys() -> Vec<egui::Event> {
    Vec::new()
}
pub fn screen_snapshot(_r: (i32, i32, i32, i32)) -> Option<(usize, usize, Vec<u8>)> {
    None
}
pub fn overlay_take_focus(_r: Option<(i32, i32, i32, i32)>) {}
pub fn overlay_live_stop() {}
pub fn overlay_focus_now() {}
pub fn cursor_pos() -> Option<(i32, i32)> {
    None
}
pub fn layer_set(_alpha: u8, _through: bool) -> bool {
    false
}
pub fn diag_record(_r: (i32, i32, i32, i32), _what: &'static str) {}
pub fn set_our_hwnd(_h: isize) {}
pub fn find_overlay_window(_title: &str) -> Option<isize> {
    None
}
pub fn overlay_window_show(_on: bool) {}
pub fn overlay_is_foreground() -> bool {
    false
}
pub fn place_window(_r: (i32, i32, i32, i32)) {}
pub fn our_rect() -> Option<(i32, i32, i32, i32)> {
    None
}
pub fn overlay_cursor_diag() -> String {
    String::new()
}
pub fn overlay_live_take() -> Option<(usize, usize, Vec<u8>)> {
    None
}
pub fn overlay_cursor_watch(_retake: bool) -> Option<(i32, i32)> {
    None
}
pub fn focus_local_game() {}
pub fn local_status() -> crate::library::GameStatus {
    Default::default()
}
pub fn close_local_game() {}
pub fn controls_changed() {
    crate::net_cliente::controls_changed()
}
pub fn stats_overlay() -> bool {
    false
}
pub fn stats_overlay_saved(p: &crate::profile::Profile) -> bool {
    p.stats_overlay
}
pub fn set_stats_overlay(_on: bool) {}
pub fn set_layers(_chat: bool, _badge: bool) {}
pub fn reload_shortcuts() {}
pub fn take_copy_code() -> bool {
    false
}
pub fn show_flash(_t: String) {}
pub fn take_controls_request() -> bool {
    false
}
pub fn toast(_tag: &str, _title: &str, _body: &str, _actions: &[(String, String)]) {}
pub fn toast_events() -> Vec<String> {
    Vec::new()
}
pub fn add_custom(_exe: std::path::PathBuf, _name: String) -> anyhow::Result<()> {
    anyhow::bail!("solo funciona en Windows")
}
pub fn tray(_ctx: egui::Context, _flags: Arc<TrayFlags>) {}
/// Jugar con el cliente portátil (conectar, y abrir la sesión si no se ha cancelado).
fn play(connect: impl FnOnce(&Store) -> anyhow::Result<crate::connect::Connected>, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
    let shared = link.shared.clone();
    let conn = match Store::open().and_then(|st| connect(&st)) {
        Ok(c) => c,
        Err(e) => {
            let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
            return;
        }
    };
    // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
    shared.lock().unwrap().running = true;
    if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
        tracing::info!("conexión cancelada: no se abre la sesión");
        shared.lock().unwrap().running = false;
        return;
    }
    if let Err(e) = crate::portatil::run(q.0, q.1, q.2, &q.3, conn, Some(link)) {
        shared.lock().unwrap().error = Some(format!("{e:#}"));
    }
    shared.lock().unwrap().running = false;
    super::wake_ui();
}
pub fn play_owner(join: crate::account::JoinInfo, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
    play(|st| crate::connect::connect_owner(st, &crate::connect::ServerInfo::default(), &join), q, link, res)
}
pub fn play_guest(join: crate::account::JoinInfo, via: crate::account::GuestVia, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
    play(|st| crate::connect::connect_guest(st, &crate::connect::ServerInfo::default(), &join, &via), (None, 60, 15, "auto".into()), link, res)
}
pub fn autostart_enabled() -> bool {
    false
}
pub fn service_enabled() -> bool {
    false
}
pub fn set_service(_on: bool) {}

pub fn has_unlock_pin() -> bool {
    false
}

pub fn before_update() {}

pub fn set_unlock_pin(_pin: Option<&str>) {}
pub fn set_autostart(_on: bool) -> bool {
    false
}
pub fn offer_install() -> bool {
    false
}
pub fn install() -> anyhow::Result<()> {
    anyhow::bail!("solo funciona en Windows")
}
