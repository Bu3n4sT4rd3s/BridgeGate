//! Lo que la ventana pide al resto de Puente, en Windows. (Las mismas funciones que `backend_otros.rs`.)

use super::*;

pub struct Host(crate::host::HostHandle);

impl Host {
    pub fn playing(&self) -> Option<(String, String)> {
        let room = self.0.active.lock().unwrap();
        let first = room.first()?;
        let label = if room.members.len() > 1 { room.labels() } else { first.label() };
        Some((first.peer_key.clone(), label))
    }
    /// Quién está jugando (su usuario) y desde cuándo (segundos Unix), para Compartir.
    pub fn playing_since(&self) -> Option<(String, u64)> {
        let room = self.0.active.lock().unwrap();
        let first = room.first()?;
        Some((first.user.clone(), room.started))
    }
    pub fn pads_locked(&self) -> bool {
        self.0.pads_locked()
    }
    /// La sala vista por el dueño (como si fuera su miembro local, si juega delante).
    pub fn room_view(&self) -> Option<crate::room::RoomView> {
        let prof = crate::profile::profile_cached();
        let room = self.0.active.lock().unwrap();
        if room.members.is_empty() {
            return None;
        }
        let you = room.by_key(crate::room::LOCAL_KEY).map(|m| m.id).unwrap_or(0);
        Some(room.view(you, prof.room_max, prof.room_guests_launch, prof.room_others_invite, prof.room_spectators))
    }
    pub fn room_cmd(&self, c: crate::room::RoomCmd) {
        if let Err(e) = self.0.room_cmd(&c) {
            tracing::warn!("partida: {e}");
        }
    }
    pub fn local_start(&self) {
        self.0.local_start()
    }
    pub fn local_stop(&self) {
        self.0.local_stop()
    }
    pub fn local_id(&self) -> Option<u32> {
        self.0.local_id()
    }
    pub fn local_chat(&self, t: &str) -> Result<(), String> {
        self.0.local_chat(t)
    }
    pub fn chat_lines(&self) -> Vec<(String, String)> {
        self.0.chat_lines()
    }
    pub fn join_asks(&self) -> Vec<(u32, String)> {
        self.0.join_asks()
    }
    pub fn answer_ask(&self, id: u32, ok: bool) {
        self.0.answer_ask(id, ok)
    }
    pub fn disconnect(&self) {
        self.0.disconnect()
    }
}

impl std::ops::Deref for Host {
    type Target = crate::host::HostHandle;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

pub fn start_host(approver: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> anyhow::Result<Host> {
    crate::host::start(0, approver).map(Host)
}

pub fn local_games() -> Vec<Game> {
    crate::win::library::list().1
}

pub fn game_status() -> crate::library::GameStatus {
    crate::win::library::status()
}

pub fn game_presence() -> String {
    crate::win::library::presence()
}

pub fn stats_text() -> String {
    crate::client::stats_text()
}

pub fn room_labels() -> Vec<String> {
    crate::client::room_labels()
}

pub fn sensitivity() -> f64 {
    crate::client::sensitivity()
}
pub fn input_paused() -> bool {
    crate::client::input_paused()
}
pub fn set_input_paused(on: bool) {
    crate::client::set_input_paused(on)
}

pub fn view_monitor() -> u8 {
    crate::client::view_monitor()
}

pub fn take_screenshot() {
    if crate::portatil::enabled() {
        crate::portatil::take_screenshot();
        return;
    }
    crate::client::take_screenshot();
}

pub fn save_clip() {
    if crate::portatil::enabled() {
        crate::portatil::save_clip();
        return;
    }
    crate::client::save_clip();
}

pub fn capture_result() -> Option<(String, bool)> {
    crate::win::clip::last_result()
}

pub fn set_view_monitor(v: u8) {
    crate::client::set_view_monitor(v)
}
pub fn stretch() -> u8 {
    crate::client::stretch()
}
pub fn set_stretch(v: u8) {
    crate::client::set_stretch(v)
}
pub fn virtual_display() -> bool {
    crate::client::virtual_display()
}
pub fn set_virtual_display(on: bool) {
    crate::client::set_virtual_display(on)
}
pub fn stream_muted() -> bool {
    crate::client::stream_muted()
}
pub fn set_stream_muted(on: bool) {
    crate::client::set_stream_muted(on)
}
pub fn mic() -> bool {
    if crate::portatil::enabled() {
        return crate::portatil::mic();
    }
    crate::client::mic()
}
pub fn forget_session() {
    crate::portatil::set_mic(false);
    crate::client::forget_session();
}
pub fn set_mic(on: bool) {
    if crate::portatil::enabled() {
        return crate::portatil::set_mic(on);
    }
    crate::client::set_mic(on)
}
pub fn desktop_mouse() -> bool {
    crate::client::desktop_mouse()
}
pub fn set_desktop_mouse(on: bool) {
    crate::client::set_desktop_mouse(on)
}

pub fn set_sensitivity(k: f64) {
    crate::client::set_sensitivity(k)
}

pub fn take_overlay_request() -> bool {
    crate::client::take_overlay_request()
}

pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
    crate::client::video_window_rect()
}

pub fn video_client_rect() -> Option<(i32, i32, i32, i32)> {
    crate::client::video_client_rect().map(crate::win::overlay_fx::not_whole_monitor)
}

pub fn request_backdrop() {
    crate::win::render::BACKDROP_REQ.store(true, Ordering::SeqCst);
}

pub fn take_backdrop() -> Option<(usize, usize, Vec<u8>)> {
    crate::win::render::BACKDROP.lock().unwrap().take()
}

pub fn conn_bad() -> bool {
    crate::client::conn_bad()
}

pub fn low_quality() -> bool {
    crate::client::low_quality()
}

pub fn set_low_quality(on: bool) {
    crate::client::set_low_quality(on);
}

pub fn video_fullscreen() -> bool {
    crate::client::video_fullscreen()
}

pub fn set_video_fullscreen(on: bool) {
    crate::client::set_video_fullscreen(on)
}

pub fn focus_video() {
    crate::portatil::back_to_game();
    crate::client::focus_video()
}
pub fn focus_video_now() {
    crate::portatil::back_to_game();
    crate::client::focus_video_now()
}
pub fn set_pc_quality_own(on: bool) {
    crate::net_cliente::PC_QUALITY_OWN.store(on, std::sync::atomic::Ordering::SeqCst);
}
pub fn pc_quality_own() -> bool {
    crate::net_cliente::PC_QUALITY_OWN.load(std::sync::atomic::Ordering::SeqCst)
}
pub fn overlay_test_state() -> String {
    crate::prueba_overlay::local_state()
}
pub fn overlay_test_start() {
    crate::prueba_overlay::local_start()
}

pub struct Pad {
    pub player: usize,
    pub name: String,
    pub battery: Option<i32>,
    pub charging: bool,
}

pub fn pads() -> Vec<Pad> {
    crate::win::pads_client::pads().into_iter().map(|p| Pad { player: p.player, name: p.name, battery: p.battery, charging: p.charging }).collect()
}

static SHOW_EVENT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
static OVERLAY_EVENT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// ¿Somos la única ventana? Si no, avisa a la otra para que se muestre.
pub fn first_instance() -> bool {
    use windows::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::{CreateEventW, CreateMutexW, OpenEventW, EVENT_MODIFY_STATE, SetEvent},
    };
    use windows::core::w;
    // tras una actualización, la anterior puede tardar un poco en cerrarse
    let tries = if crate::update::JUST_UPDATED.load(Ordering::SeqCst) || std::env::var_os("PUENTE_REABIERTA").is_some() { 30 } else { 1 };
    for i in 0..tries {
        unsafe {
            let Ok(m) = CreateMutexW(None, true, w!("Local\\PuenteVentana")) else { return true };
            if GetLastError() != ERROR_ALREADY_EXISTS {
                std::mem::forget(m);
                if let Ok(ev) = CreateEventW(None, false, false, w!("Local\\PuenteMostrar")) {
                    let _ = SHOW_EVENT.set(ev.0 as usize);
                }
                if let Ok(ev) = CreateEventW(None, false, false, w!("Local\\PuenteOverlay")) {
                    let _ = OVERLAY_EVENT.set(ev.0 as usize);
                }
                return true;
            }
            let _ = windows::Win32::Foundation::CloseHandle(m);
            if i + 1 == tries {
                if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\PuenteMostrar")) {
                    let _ = SetEvent(ev);
                }
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    true
}

/// Cierra otros procesos de Puente sin pedir permisos. true si no queda ninguno.
pub fn close_other_instances_quiet() -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
        },
    };
    let me = std::process::id();
    let mut all_closed = true;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut pe).is_ok();
        while ok {
            let name = String::from_utf16_lossy(&pe.szExeFile).trim_end_matches('\0').to_lowercase();
            if name == "puente.exe" && pe.th32ProcessID != me {
                match OpenProcess(PROCESS_TERMINATE, false, pe.th32ProcessID) {
                    Ok(h) => {
                        if TerminateProcess(h, 0).is_err() {
                            all_closed = false;
                        }
                        let _ = CloseHandle(h);
                    }
                    Err(_) => all_closed = false, // con más privilegios: hace falta el botón
                }
            }
            ok = Process32NextW(snap, &mut pe).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    all_closed
}

/// Cierra otros procesos de Puente (p. ej. un modo host antiguo con privilegios).
pub fn close_other_instances() {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_HIDE};
    use windows::core::{HSTRING, w};
    let me = std::process::id();
    let args = HSTRING::from(format!("/c taskkill /F /IM puente.exe /FI \"PID ne {me}\""));
    unsafe {
        let _ = ShellExecuteW(None, w!("runas"), w!("cmd.exe"), &args, None, SW_HIDE);
    }
    std::thread::sleep(Duration::from_secs(3));
}

pub fn local_games_all() -> Vec<(Game, GameCfg)> {
    let mut v = crate::win::library::list_all();
    v.sort_by_key(|(g, c)| c.name.clone().unwrap_or_else(|| g.name.clone()).to_lowercase());
    v
}

pub fn local_cover(id: &str) -> Option<Vec<u8>> {
    crate::win::library::cover(id)
}

pub fn launch_local(id: &str) {
    crate::win::library::launch(id);
}
pub fn game_path(id: &str) -> String {
    crate::win::library::path_of(id)
}

pub fn local_overlay_request() -> bool {
    crate::win::hotkeys::take_overlay_request()
}
/// Atajos globales (Ctrl+Mayús+O) también cuando este PC solo hace de anfitrión.
pub fn host_hotkeys(on: bool) {
    if on && !crate::win::hotkeys::running() {
        crate::win::hotkeys::start();
    } else if !on && crate::win::hotkeys::running() {
        crate::win::hotkeys::stop();
    }
}
pub fn wake_state() -> crate::host::WakeState {
    crate::host::wake_state()
}
pub fn wake_verdict(r: &crate::win::wake::Report) -> Vec<(Option<bool>, String)> {
    crate::win::wake::verdict(r)
}
pub fn wake_refresh() {
    crate::host::wake_refresh()
}
pub fn wake_prepare() {
    std::thread::spawn(|| {
        if crate::win::wake::prepare() {
            std::thread::sleep(Duration::from_secs(3));
            crate::host::wake_refresh();
        }
    });
}
pub fn wake_test() {
    crate::host::wake_test()
}
pub fn wake_cancel_shutdown() {
    crate::host::wake_cancel_shutdown()
}
pub fn local_lock_request() -> bool {
    crate::win::hotkeys::take_lock_request()
}
pub fn local_overlay_rect() -> Option<(i32, i32, i32, i32)> {
    crate::win::library::overlay_rect().map(crate::win::overlay_fx::not_whole_monitor)
}
pub fn local_game_minimized() -> bool {
    crate::win::library::game_minimized()
}
pub fn local_game_fullscreen() -> bool {
    crate::win::overlay_fx::game_fullscreen()
}
pub fn overlay_nofocus(on: bool) {
    use crate::win::overlay_fx as fx;
    fx::NOFOCUS.store(on, Ordering::SeqCst);
    fx::KEYS.lock().unwrap().clear();
    fx::set_noactivate(fx::ui_thread(), on);
}
pub fn overlay_nofocus_on() -> bool {
    crate::win::overlay_fx::NOFOCUS.load(Ordering::SeqCst)
}
/// Teclas recogidas por el gancho (overlay sin foco) como eventos de egui.
pub fn overlay_nofocus_keys() -> Vec<egui::Event> {
    use crate::win::overlay_fx as fx;
    if !fx::NOFOCUS.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let q = std::mem::take(&mut *fx::KEYS.lock().unwrap());
    let held = |vk: i32| unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
    let modifiers = egui::Modifiers { alt: held(0x12), ctrl: held(0x11), shift: held(0x10), mac_cmd: false, command: held(0x11) };
    let mut out = Vec::new();
    for (vk, pressed, text) in q {
        if let Some(key) = vk_key(vk) {
            out.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
        }
        if let Some(t) = text.filter(|_| pressed && !modifiers.ctrl) {
            out.push(egui::Event::Text(t));
        }
    }
    out
}
fn vk_key(vk: u32) -> Option<egui::Key> {
    use egui::Key::*;
    Some(match vk {
        0x08 => Backspace,
        0x09 => Tab,
        0x0D => Enter,
        0x1B => Escape,
        0x20 => Space,
        0x21 => PageUp,
        0x22 => PageDown,
        0x23 => End,
        0x24 => Home,
        0x25 => ArrowLeft,
        0x26 => ArrowUp,
        0x27 => ArrowRight,
        0x28 => ArrowDown,
        0x2D => Insert,
        0x2E => Delete,
        0x30..=0x39 => [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9][(vk - 0x30) as usize],
        0x41..=0x5A => egui::Key::from_name(&((vk as u8) as char).to_string())?,
        0x70..=0x7B => [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12][(vk - 0x70) as usize],
        _ => return None,
    })
}
/// Foto del juego al abrir el overlay local: pedida a su ventana (justo su zona de dentro) y, si no
/// la da, de la pantalla.
pub fn screen_snapshot(r: (i32, i32, i32, i32)) -> Option<(usize, usize, Vec<u8>)> {
    crate::win::library::game_window().and_then(crate::win::overlay_fx::window_snapshot).or_else(|| crate::win::overlay_fx::snapshot(r.0, r.1, r.2, r.3))
}
/// El overlay de la sesión en este PC coge el foco y el ratón (un poco después de enseñarse).
/// Mientras está abierto el overlay de la sesión en este PC: soltar el ratón, recuperar el foco
/// si el juego se lo queda y decir dónde dibujar el cursor si el juego lo ha escondido.
pub fn overlay_cursor_watch(retake: bool) -> Option<(i32, i32)> {
    use crate::win::overlay_fx as fx;
    fx::unclip();
    if retake && !fx::NOFOCUS.load(Ordering::Relaxed) && fx::foreground_is_game() {
        fx::take_focus(fx::ui_thread());
    }
    if fx::cursor_hidden() { fx::cursor_pos() } else { None }
}
/// (y empieza el fondo en vivo, ya con la ventana enseñada)
pub fn overlay_take_focus(rect: Option<(i32, i32, i32, i32)>) {
    let t = crate::win::overlay_fx::ui_thread();
    if crate::win::overlay_fx::NOFOCUS.load(Ordering::Relaxed) {
        // (pantalla completa: el foco se queda en el juego; solo el fondo en vivo)
        if let Some(r) = rect {
            crate::win::overlay_fx::live_start(t, r);
        }
        return;
    }
    // (al momento: si el juego sigue delante, mantiene su pantalla completa exclusiva y la imagen
    // alterna entre él y el overlay —un parpadeo—; y otra vez un poco después, por si acaso)
    crate::win::overlay_fx::take_focus(t);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(60));
        crate::win::overlay_fx::take_focus(t);
        // (también en modo diagnóstico: si no, el fondo se quedaba congelado; las capturas de
        // diagnóstico de la sesión local ya no ven el overlay, solo el juego)
        if let Some(r) = rect {
            crate::win::overlay_fx::live_start(t, r);
        }
    });
}
pub fn overlay_live_stop() {
    crate::win::overlay_fx::live_stop(crate::win::overlay_fx::ui_thread());
}
pub fn overlay_focus_now() {
    crate::win::overlay_fx::take_focus(crate::win::overlay_fx::ui_thread());
}
pub fn cursor_pos() -> Option<(i32, i32)> {
    crate::win::overlay_fx::cursor_pos()
}
pub fn layer_set(alpha: u8, through: bool) -> bool {
    crate::win::overlay_fx::layer_set(crate::win::overlay_fx::ui_thread(), alpha, through)
}
pub fn diag_record(r: (i32, i32, i32, i32), what: &'static str) {
    crate::win::overlay_fx::diag_record(r, what)
}
pub fn set_our_hwnd(h: isize) {
    crate::win::overlay_fx::set_our_hwnd(h)
}
pub fn find_overlay_window(title: &str) -> Option<isize> {
    crate::win::overlay_fx::find_window(crate::win::overlay_fx::ui_thread(), title)
}
pub fn overlay_window_show(on: bool) {
    crate::win::overlay_fx::show(on)
}
pub fn overlay_is_foreground() -> bool {
    crate::win::overlay_fx::is_foreground()
}
pub fn place_window(r: (i32, i32, i32, i32)) {
    crate::win::overlay_fx::place(r.0, r.1, r.2, r.3)
}
pub fn our_rect() -> Option<(i32, i32, i32, i32)> {
    crate::win::overlay_fx::our_rect()
}
pub fn overlay_cursor_diag() -> String {
    crate::win::overlay_fx::cursor_diag(crate::win::overlay_fx::ui_thread())
}
pub fn overlay_live_take() -> Option<(usize, usize, Vec<u8>)> {
    crate::win::overlay_fx::live_take()
}
pub fn focus_local_game() {
    crate::win::library::ensure_game_focus()
}
pub fn local_status() -> crate::library::GameStatus {
    crate::win::library::status()
}
pub fn close_local_game() {
    crate::win::library::close()
}
pub fn controls_changed() {
    crate::net_cliente::controls_changed()
}
pub fn stats_overlay() -> bool {
    crate::client::stats_overlay()
}
/// Sin conexión: lo guardado en el perfil.
pub fn stats_overlay_saved(p: &crate::profile::Profile) -> bool {
    p.stats_overlay
}
pub fn set_stats_overlay(on: bool) {
    crate::client::set_stats_overlay(on)
}
pub fn set_layers(chat: bool, badge: bool) {
    crate::client::set_layers(chat, badge)
}
pub fn reload_shortcuts() {
    crate::client::reload_shortcuts()
}
pub fn take_copy_code() -> bool {
    crate::client::COPY_CODE_REQ.swap(false, Ordering::SeqCst)
}
pub fn show_flash(t: String) {
    crate::client::show_flash(t)
}
pub fn take_controls_request() -> bool {
    crate::client::take_controls_request()
}
pub fn toast(tag: &str, title: &str, body: &str, actions: &[(String, String)]) {
    let a: Vec<(&str, &str)> = actions.iter().map(|(x, y)| (x.as_str(), y.as_str())).collect();
    crate::win::toast::show(tag, title, body, &a)
}
pub fn toast_events() -> Vec<String> {
    crate::win::toast::take_events()
}

pub fn add_custom(exe: std::path::PathBuf, name: String) -> anyhow::Result<()> {
    let mut list = crate::win::library::customs();
    list.push(crate::win::library::Custom { name, exe: exe.display().to_string(), args: String::new() });
    crate::win::library::save_customs(&list)
}

pub fn tray(ctx: egui::Context, flags: Arc<TrayFlags>) {
    // El vídeo pide el overlay: pintar aunque la ventana esté oculta (se enseña ya dibujada).
    if let Some(&ev) = OVERLAY_EVENT.get() {
        let ctx = ctx.clone();
        std::thread::spawn(move || loop {
            use windows::Win32::{Foundation::{HANDLE, WAIT_OBJECT_0}, System::Threading::{INFINITE, WaitForSingleObject}};
            if unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) } != WAIT_OBJECT_0 {
                break;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        });
    }
    // Otra ventana de Puente pide mostrar esta.
    if let Some(&ev) = SHOW_EVENT.get() {
        let (ctx, flags) = (ctx.clone(), flags.clone());
        std::thread::spawn(move || loop {
            use windows::Win32::{Foundation::{HANDLE, WAIT_OBJECT_0}, System::Threading::{INFINITE, WaitForSingleObject}};
            if unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) } != WAIT_OBJECT_0 {
                break;
            }
            flags.show.store(true, Ordering::SeqCst);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
        });
    }
    std::thread::Builder::new()
        .name("bandeja".into())
        .spawn(move || {
            let _ = crate::win::tray::run(
                "Bridge;Gate",
                || {
                    let share = crate::profile::profile_cached().sharing;
                    vec![
                        (9, if share { "Bridge;Gate · compartiendo este PC".into() } else { "Bridge;Gate · sin compartir".into() }, false),
                        (0, String::new(), false),
                        (1, "Abrir Bridge;Gate".into(), true),
                        (3, if share { "✔ Compartir este PC".into() } else { "Compartir este PC".into() }, true),
                        (0, String::new(), false),
                        (2, "Salir".into(), true),
                    ]
                },
                move |id| {
                    match id {
                        1 => flags.show.store(true, Ordering::SeqCst),
                        2 => flags.exit.store(true, Ordering::SeqCst),
                        3 => flags.toggle_share.store(true, Ordering::SeqCst),
                        _ => {}
                    }
                    // la ventana puede estar oculta: mostrarla para que procese la orden
                    if id != 2 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                    } else {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    }
                    ctx.request_repaint();
                    if id == 2 {
                        // por si la ventana no llega a procesarlo
                        let c = ctx.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(3));
                            c.request_repaint();
                            std::thread::sleep(Duration::from_secs(2));
                            crate::win::vdisplay::restore_pending();
                            std::process::exit(0);
                        });
                    }
                    id != 2
                },
            );
        })
        .ok();
}

pub fn play_owner(join: crate::account::JoinInfo, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
    let shared = link.shared.clone();
    let r = (|| -> anyhow::Result<crate::connect::Connected> {
        let st = Store::open()?;
        crate::win::firewall::ensure_in_background();
        crate::connect::connect_owner(&st, &crate::connect::ServerInfo::default(), &join)
    })();
    let conn = match r {
        Ok(c) => c,
        Err(e) => {
            let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
            return;
        }
    };
    // (cancelado mientras conectaba: no se abre el vídeo)
    // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
    shared.lock().unwrap().running = true;
    if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
        tracing::info!("conexión cancelada: no se abre la sesión");
        shared.lock().unwrap().running = false;
        return;
    }
    let r = if crate::portatil::enabled() {
        crate::portatil::run(q.0, q.1, q.2, &q.3, conn, Some(link))
    } else {
        crate::client::run(crate::client::ClientArgs { res: q.0, fps: q.1, mbps: q.2, codec: q.3 }, conn, link)
    };
    if let Err(e) = r {
        shared.lock().unwrap().error = Some(format!("{e:#}"));
    }
    shared.lock().unwrap().running = false;
    super::wake_ui();
}

pub fn play_guest(join: crate::account::JoinInfo, via: crate::account::GuestVia, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
    let shared = link.shared.clone();
    let r = (|| -> anyhow::Result<crate::connect::Connected> {
        let st = Store::open()?;
        crate::win::firewall::ensure_in_background();
        crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &join, &via)
    })();
    let conn = match r {
        Ok(c) => c,
        Err(e) => {
            let _ = res.send(Err(format!("No se pudo entrar: {e:#}")));
            return;
        }
    };
    // (cancelado mientras conectaba: no se abre el vídeo)
    // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
    shared.lock().unwrap().running = true;
    if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
        tracing::info!("conexión cancelada: no se abre la sesión");
        shared.lock().unwrap().running = false;
        return;
    }
    let r = if crate::portatil::enabled() {
        crate::portatil::run(None, 60, 15, "auto", conn, Some(link))
    } else {
        crate::client::run(crate::client::ClientArgs { res: None, fps: 60, mbps: 15, codec: "auto".into() }, conn, link)
    };
    if let Err(e) = r {
        shared.lock().unwrap().error = Some(format!("{e:#}"));
    }
    shared.lock().unwrap().running = false;
    super::wake_ui();
}

pub fn autostart_enabled() -> bool {
    crate::win::autostart::enabled()
}

pub fn service_enabled() -> bool {
    crate::store::service_enabled()
}

/// Estado del servicio (consultado como mucho cada 3 s).
pub fn has_unlock_pin() -> bool {
    crate::store::has_unlock_pin()
}

/// Antes de reiniciarse para actualizar: las pantallas como estaban.
pub fn before_update() {
    crate::win::vdisplay::restore_pending();
}

pub fn set_unlock_pin(pin: Option<&str>) {
    if let Err(e) = crate::store::save_unlock_pin(pin) {
        tracing::warn!("no se pudo guardar el PIN: {e:#}");
    }
}

pub fn set_service(on: bool) {
    if crate::win::service::request(on) && on {
        // copia de la identidad y los PCs autorizados para el servicio
        if let Ok(st) = Store::open() {
            st.export_for_service();
        }
    }
}

pub fn set_autostart(on: bool) -> bool {
    crate::win::autostart::request(on)
}

pub fn offer_install() -> bool {
    !crate::win::install::running_installed()
}

pub fn install() -> anyhow::Result<()> {
    let exe = crate::win::install::install()?;
    std::process::Command::new(exe).spawn()?;
    Ok(())
}
