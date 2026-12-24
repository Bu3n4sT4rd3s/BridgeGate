//! Cliente «portátil» (ver diseno/spec-mac.md): jugar a un PC2 desde Mac o Linux, y desde Windows
//! con `PUENTE_PORTATIL=1` (para probarlo en el PC1 sin tener Mac).
//! El vídeo se pinta dentro de la ventana de Puente (en macOS las ventanas solo viven en el hilo
//! principal) y el teclado/ratón salen de los eventos de egui. Cmd/Ctrl+Mayús+O alterna entre el
//! juego y el menú de Puente.

pub mod audio;
mod carga;
mod portapapeles;
mod sesion;
pub mod teclas;
pub mod video;

use crate::net::{self, InputEvent};
use eframe::egui;
use anyhow::Result;
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use tracing::info;

/// ¿Se usa el cliente portátil? (siempre fuera de Windows; en Windows solo para probarlo)
pub fn enabled() -> bool {
    cfg!(not(windows)) || std::env::var_os("PUENTE_PORTATIL").is_some()
}

/// Estado de la sesión para la ventana (estadísticas y errores).
#[derive(Default)]
pub struct Estado {
    pub config: Option<net::Config>,
    pub rtt_us: u64,
    pub loss_permille: u64,
    pub frames: u64,
    pub frames_lost: u64,
    pub decoder: &'static str,
    pub error: Option<String>,
}

pub(crate) static STATE: Mutex<Estado> = Mutex::new(Estado { config: None, rtt_us: 0, loss_permille: 0, frames: 0, frames_lost: 0, decoder: "", error: None });
/// Teclado y ratón pendientes de enviar (los pone la UI, los manda el hilo de red).
pub(crate) static INPUT_Q: Mutex<Vec<InputEvent>> = Mutex::new(Vec::new());
/// Último frame decodificado (la UI se lo lleva).
pub(crate) static FRAME: Mutex<Option<video::Rgba>> = Mutex::new(None);
pub(crate) static ROOM: Mutex<Option<crate::room::RoomView>> = Mutex::new(None);
/// Hay una sesión abierta.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Hay que enseñar el vídeo (juego abierto o escritorio pedido).
pub(crate) static VIDEO_WANTED: AtomicBool = AtomicBool::new(false);
/// El usuario ha pedido ver el menú de Puente encima del juego.
static MENU: AtomicBool = AtomicBool::new(false);
/// Ratón en modo escritorio (posición absoluta) en vez de modo juego.
pub(crate) static DESKTOP: AtomicBool = AtomicBool::new(false);
/// Pedir una imagen completa nueva (keyframe).
pub(crate) static FIX_IMAGE: AtomicBool = AtomicBool::new(false);
/// Sensibilidad del ratón (×100), elegida por PC2 en la ventana de Puente.
static SENS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Micrófono para el juego (MIC) y para hablar con los demás (VOICE).
pub(crate) static MIC_ON: AtomicBool = AtomicBool::new(false);
pub(crate) static VOICE_ON: AtomicBool = AtomicBool::new(false);
/// Juego que se está jugando (para el nombre de las capturas y clips).
pub(crate) static CURRENT_GAME: Mutex<String> = Mutex::new(String::new());

pub fn mic() -> bool {
    MIC_ON.load(Ordering::Relaxed)
}

pub fn set_mic(on: bool) {
    MIC_ON.store(on, Ordering::Relaxed);
}

pub fn voice_on() -> bool {
    VOICE_ON.load(Ordering::Relaxed)
}

pub fn set_voice(on: bool) {
    VOICE_ON.store(on, Ordering::Relaxed);
}

/// Captura del fotograma que se ve (PNG, en Imágenes/Puente).
pub fn take_screenshot() -> std::path::PathBuf {
    let path = crate::clip::folder(false).join(crate::clip::file_name(&CURRENT_GAME.lock().unwrap(), "png"));
    crate::clip::request_shot(path.clone());
    path
}

/// Últimos segundos en MP4 (Vídeos/Películas › Puente), sin volver a comprimir.
pub fn save_clip() -> std::path::PathBuf {
    let path = crate::clip::folder(true).join(crate::clip::file_name(&CURRENT_GAME.lock().unwrap(), "mp4"));
    let p = path.clone();
    std::thread::spawn(move || match crate::clip::save(&p) {
        Ok(secs) => {
            info!("clip guardado: {} ({secs:.0} s)", p.display());
            crate::clip::set_result(format!("{} ({secs:.0} s)", p.display()), true);
            crate::xp::funcion("clip");
        }
        Err(e) => crate::clip::set_result(format!("no se pudo guardar el clip: {e:#}"), false),
    });
    path
}

/// ¿Va con batería? (para la calidad automática). Se mira como mucho cada 30 s.
pub fn on_battery() -> bool {
    static CACHE: Mutex<Option<(bool, std::time::Instant)>> = Mutex::new(None);
    let mut c = CACHE.lock().unwrap();
    if let Some((v, t)) = *c {
        if t.elapsed().as_secs() < 30 {
            return v;
        }
    }
    let v = battery_now();
    *c = Some((v, std::time::Instant::now()));
    v
}

#[cfg(windows)]
fn battery_now() -> bool {
    crate::client::on_battery()
}

#[cfg(target_os = "macos")]
fn battery_now() -> bool {
    // «Now drawing from 'Battery Power'» / «'AC Power'»
    std::process::Command::new("pmset").args(["-g", "batt"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("Battery Power"))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn battery_now() -> bool {
    std::fs::read_dir("/sys/class/power_supply").is_ok_and(|d| {
        let mains: Vec<_> = d.flatten().filter(|e| std::fs::read_to_string(e.path().join("type")).is_ok_and(|t| t.trim() == "Mains")).collect();
        !mains.is_empty() && mains.iter().all(|e| std::fs::read_to_string(e.path().join("online")).is_ok_and(|t| t.trim() == "0"))
    })
}

pub fn sensitivity() -> f64 {
    SENS.load(Ordering::Relaxed) as f64 / 100.0
}

pub fn set_sensitivity(k: f64) {
    SENS.store((k.clamp(0.2, 5.0) * 100.0).round() as u32, Ordering::Relaxed);
}

static CTX: OnceLock<egui::Context> = OnceLock::new();
/// Tamaño de la pantalla en píxeles (para pedir esa resolución al PC2).
static SCREEN: Mutex<(u32, u32)> = Mutex::new((1920, 1080));

pub(crate) fn repaint() {
    if let Some(c) = CTX.get() {
        c.request_repaint();
    }
}

pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

pub fn stats_text() -> String {
    if !active() {
        return String::new();
    }
    let s = STATE.lock().unwrap();
    let Some(c) = &s.config else { return "conectando…".into() };
    format!(
        "{}x{} {} ({}) · {} ms · pérdida {:.1} % · {} fps · {} kbps",
        c.width,
        c.height,
        c.codec,
        s.decoder,
        s.rtt_us / 1000,
        s.loss_permille as f64 / 10.0,
        c.fps,
        c.bitrate_kbps
    )
}

/// Distribución de teclado de este Mac, traducida a la de Windows (la mira el hilo de la ventana:
/// macOS solo deja preguntarlo desde el hilo principal).
#[cfg(not(windows))]
static KBD: Mutex<String> = Mutex::new(String::new());

/// Distribución de teclado para el PC2 (identificador de Windows, «0000040A»).
fn kbd_layout() -> String {
    #[cfg(windows)]
    return crate::win::kbd::current_klid();
    #[cfg(not(windows))]
    KBD.lock().unwrap().clone()
}

/// Abre la sesión de juego y no vuelve hasta que termina.
pub fn run(res: Option<(u32, u32)>, fps: u32, mbps: u32, codec: &str, conn: crate::connect::Connected, link: Option<crate::library::UiLink>) -> Result<()> {
    let res = res.unwrap_or_else(|| *SCREEN.lock().unwrap());
    let codecs: Vec<String> = match codec {
        "auto" if video::hevc_ok() => vec!["hevc".into(), "h264".into()],
        "auto" => vec!["h264".into()],
        c => vec![c.to_string()],
    };
    let hello = net::Hello { version: net::PROTO_VERSION, width: res.0, height: res.1, fps, bitrate_kbps: mbps * 1000, codecs: codecs.clone(), build: crate::update::BUILD, kbd: kbd_layout(), relay: false, skel: false, sharp: false, tiles: false };
    info!("cliente portátil: conectado con «{}»; pidiendo {}x{} {} fps {} Mbps {}", conn.peer_name, res.0, res.1, fps, mbps, codecs.join("/"));
    let random: [u8; 32] = rand::random();
    let keys = net::session_keys(&conn.stream_secret, &random);
    *STATE.lock().unwrap() = Estado::default();
    *FRAME.lock().unwrap() = None;
    INPUT_Q.lock().unwrap().clear();
    MENU.store(false, Ordering::SeqCst);
    VIDEO_WANTED.store(link.is_none(), Ordering::SeqCst);
    ACTIVE.store(true, Ordering::SeqCst);
    let running = Arc::new(AtomicBool::new(true));
    let (cmds, shared) = match link {
        Some(l) => (Some(l.cmds), Some(l.shared)),
        None => (None, None),
    };
    let sh = shared.clone();
    let r = sesion::run(sesion::Ctx {
        sock: conn.transport.clone(),
        tx: net::Crypto::new(&keys.c2h, net::Dir::ClientToHost),
        rx: net::Crypto::new(&keys.h2c, net::Dir::ClientToHost),
        random,
        hello,
        peer_key: conn.peer_key.clone(),
        cmds,
        shared,
        running: running.clone(),
    });
    // (fallo de la red: que la ventana de Puente reconecte sola)
    if let (Err(_), Some(sh)) = (&r, &sh) {
        sh.lock().unwrap().lost = true;
    }
    running.store(false, Ordering::SeqCst);
    ACTIVE.store(false, Ordering::SeqCst);
    VIDEO_WANTED.store(false, Ordering::SeqCst);
    repaint();
    r
}

/// Estado de la ventana de vídeo (solo lo toca el hilo de la UI).
#[derive(Default)]
struct Vista {
    tex: Option<egui::TextureHandle>,
    captured: bool,
    pressed: HashSet<u16>,
    mods: [(u16, bool); 3],
    /// Movimiento del ratón con decimales (egui da puntos, no píxeles).
    frac: (f32, f32),
    was_showing: bool,
    /// La O del atajo del menú ya ha contado y no se ha visto soltar (ni soltar Cmd/Ctrl o Mayús).
    o_held: bool,
    /// Desde cuándo se enseña la pantalla de carga (aún sin imagen del otro PC).
    load_t0: Option<std::time::Instant>,
}

static VISTA: Mutex<Option<Vista>> = Mutex::new(None);

fn push(ev: InputEvent) {
    INPUT_Q.lock().unwrap().push(ev);
}

/// Llamar al principio de cada fotograma de la ventana de Puente. Si toca enseñar el juego, lo pinta
/// (ocupa toda la ventana) y devuelve true: entonces no hay que dibujar el resto de la interfaz.
pub fn ui_hook(ui: &mut egui::Ui) -> bool {
    let ctx = ui.ctx().clone();
    let _ = CTX.set(ctx.clone());
    // muestra para las capturas: una sesión «abierta» sin red (pantalla de carga y menú encima)
    if std::env::var_os("PUENTE_PORTATIL_MUESTRA").is_some() {
        static HECHO: std::sync::Once = std::sync::Once::new();
        HECHO.call_once(|| {
            ACTIVE.store(true, Ordering::SeqCst);
            VIDEO_WANTED.store(true, Ordering::SeqCst);
        });
    }
    // distribución de teclado (al empezar y cada ~5 s; en el hilo principal)
    #[cfg(target_os = "macos")]
    if ctx.cumulative_frame_nr() % 300 == 0 {
        let k = teclas::mac_klid();
        let mut cur = KBD.lock().unwrap();
        if *cur != k {
            info!("teclado del Mac: distribución {k} para el PC2");
            *cur = k;
        }
    }
    // tamaño de la pantalla, para pedir esa resolución al conectar
    if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
        let ppp = ctx.pixels_per_point();
        let (w, h) = ((m.x * ppp) as u32 & !1, (m.y * ppp) as u32 & !1);
        if w >= 640 && h >= 360 {
            *SCREEN.lock().unwrap() = (w, h);
        }
    }
    let mut guard = VISTA.lock().unwrap();
    let v = guard.get_or_insert_with(Vista::default);
    // Atajo del menú (Cmd/Ctrl+Mayús+O), también desde el menú para volver al juego.
    // (no se usa el `repeat` de egui: si se pierde el «soltar» de la O —en macOS con Cmd pulsado
    // puede pasar—, egui marca todas las pulsaciones siguientes como repetición y el atajo dejaba de
    // funcionar estando en el menú; la repetición se descarta aquí: cuenta una vez hasta ver soltar
    // la O o soltar Cmd/Ctrl o Mayús)
    let (o_press, o_release, mods, focused) = ctx.input(|i| {
        let is_o = |key: &egui::Key, phys: &Option<egui::Key>| *key == egui::Key::O || *phys == Some(egui::Key::O);
        let press = i.events.iter().any(|e| matches!(e, egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } if is_o(key, physical_key) && (modifiers.command || modifiers.mac_cmd) && modifiers.shift));
        let release = i.events.iter().any(|e| matches!(e, egui::Event::Key { key, physical_key, pressed: false, .. } if is_o(key, physical_key)));
        (press, release, i.modifiers, i.focused)
    });
    let toggle = o_press && !v.o_held;
    v.o_held = (v.o_held || toggle) && !o_release && (mods.command || mods.mac_cmd) && mods.shift && focused;
    if toggle && active() && VIDEO_WANTED.load(Ordering::SeqCst) {
        let m = !MENU.load(Ordering::SeqCst);
        MENU.store(m, Ordering::SeqCst);
        info!("cliente portátil: {}", if m { "menú de Puente encima del juego" } else { "de vuelta al juego" });
    } else if toggle && MENU.load(Ordering::SeqCst) {
        MENU.store(false, Ordering::SeqCst);
    }
    // (sin juego que enseñar, el menú no se queda «pedido»: al abrir otro juego se ve el juego)
    if !VIDEO_WANTED.load(Ordering::SeqCst) {
        MENU.store(false, Ordering::SeqCst);
    }
    let show = active() && VIDEO_WANTED.load(Ordering::SeqCst) && !MENU.load(Ordering::SeqCst);
    if !show {
        if v.was_showing {
            release(v, &ctx);
            v.was_showing = false;
        }
        if !active() {
            v.tex = None;
        }
        v.load_t0 = None;
        return false;
    }
    v.was_showing = true;
    // frame nuevo → textura
    if let Some(img) = FRAME.lock().unwrap().take() {
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.w, img.h], &img.px);
        match &mut v.tex {
            Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
            None => v.tex = Some(ctx.load_texture("puente-video", ci, egui::TextureOptions::LINEAR)),
        }
    }
    let mut video_rect = egui::Rect::NOTHING;
    egui::CentralPanel::no_frame().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ui, |ui| {
        let full = ui.max_rect();
        let resp = ui.allocate_rect(full, egui::Sense::click());
        if let Some(t) = &v.tex {
            v.load_t0 = None;
            let [tw, th] = t.size();
            let k = (full.width() / tw as f32).min(full.height() / th as f32);
            video_rect = egui::Rect::from_center_size(full.center(), egui::vec2(tw as f32 * k, th as f32 * k));
            ui.painter().image(t.id(), video_rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        } else {
            // pantalla de carga (la misma que la ventana de vídeo de Windows) hasta la primera imagen
            let t0 = *v.load_t0.get_or_insert_with(std::time::Instant::now);
            let sub = STATE.lock().unwrap().error.clone().map(|e| e.to_uppercase()).unwrap_or_else(|| if crate::ui::p5::en() { "WAITING FOR THE HOST'S PICTURE…".into() } else { "ESPERANDO LA IMAGEN DEL ANFITRIÓN…".into() });
            carga::pintar(ui.painter(), full, t0.elapsed().as_secs_f32(), &sub);
        }
        let menu_key = if cfg!(target_os = "macos") { "Cmd+Mayús+O" } else { "Ctrl+Mayús+O" };
        if !v.captured {
            let t = format!("Haz clic para jugar · {menu_key}: menú de Bridge;Gate");
            ui.painter().text(full.center_top() + egui::vec2(0.0, 12.0), egui::Align2::CENTER_TOP, t, egui::FontId::proportional(14.0), egui::Color32::from_white_alpha(200));
        }
        let stats_on = crate::profile::profile_cached().stats_overlay;
        if stats_on {
            ui.painter().text(full.left_top() + egui::vec2(8.0, 8.0), egui::Align2::LEFT_TOP, stats_text(), egui::FontId::monospace(12.0), egui::Color32::from_rgb(120, 255, 120));
        }
        if resp.clicked() && !v.captured {
            v.captured = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::Locked));
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(false));
            return; // (ese clic no va al juego)
        }
    });
    forward_input(v, &ctx, video_rect);
    ctx.request_repaint();
    true
}

/// El menú de Puente está encima del juego (Cmd/Ctrl+Mayús+O): el juego sigue abierto detrás.
pub fn menu_open() -> bool {
    active() && VIDEO_WANTED.load(Ordering::SeqCst) && MENU.load(Ordering::SeqCst)
}

/// Volver al juego desde el menú de Puente (placa «VOLVER A LA PARTIDA», «Volver al juego»…).
pub fn back_to_game() {
    if MENU.swap(false, Ordering::SeqCst) {
        info!("cliente portátil: de vuelta al juego");
        repaint();
    }
}

/// Suelta el ratón y todo lo pulsado.
fn release(v: &mut Vista, ctx: &egui::Context) {
    if v.captured {
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::None));
        ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(true));
        v.captured = false;
    }
    for sc in v.pressed.drain() {
        push(InputEvent::Key { scancode: sc, down: false });
    }
    for (sc, on) in v.mods.iter_mut() {
        if *on {
            push(InputEvent::Key { scancode: *sc, down: false });
            *on = false;
        }
    }
    for b in 0..5 {
        push(InputEvent::MouseButton { button: b, down: false });
    }
}

fn forward_input(v: &mut Vista, ctx: &egui::Context, video: egui::Rect) {
    let (events, focused) = ctx.input(|i| (i.events.clone(), i.viewport().focused.unwrap_or(true)));
    if !focused {
        release(v, ctx);
        return;
    }
    if !v.captured {
        return;
    }
    // Soltar el ratón: Ctrl+Alt (Ctrl+Opción en Mac), como en el cliente de Windows.
    let m = ctx.input(|i| i.modifiers);
    if m.ctrl && m.alt {
        release(v, ctx);
        return;
    }
    let new_mods = teclas::mods(&m);
    for (i, (sc, on)) in new_mods.iter().enumerate() {
        if v.mods[i].1 != *on {
            push(InputEvent::Key { scancode: *sc, down: *on });
        }
    }
    v.mods = new_mods;
    let mut dx = 0f32;
    let mut dy = 0f32;
    for e in events {
        match e {
            egui::Event::Key { key, physical_key, pressed, repeat, modifiers } => {
                if key == egui::Key::O && modifiers.command && modifiers.shift {
                    continue; // atajo del menú
                }
                let Some(sc) = teclas::scancode(physical_key.unwrap_or(key)) else { continue };
                if pressed {
                    if repeat && v.pressed.contains(&sc) {
                        continue; // (Windows ya repite solo)
                    }
                    v.pressed.insert(sc);
                } else {
                    v.pressed.remove(&sc);
                }
                push(InputEvent::Key { scancode: sc, down: pressed });
            }
            egui::Event::MouseMoved(d) => {
                dx += d.x;
                dy += d.y;
            }
            egui::Event::PointerButton { button, pressed, pos, .. } => {
                if DESKTOP.load(Ordering::Relaxed) {
                    abs(pos, video);
                }
                let b = match button {
                    egui::PointerButton::Primary => 0,
                    egui::PointerButton::Secondary => 1,
                    egui::PointerButton::Middle => 2,
                    egui::PointerButton::Extra1 => 3,
                    egui::PointerButton::Extra2 => 4,
                };
                push(InputEvent::MouseButton { button: b, down: pressed });
            }
            egui::Event::PointerMoved(pos) if DESKTOP.load(Ordering::Relaxed) => abs(pos, video),
            egui::Event::MouseWheel { unit, delta, .. } => {
                let k = match unit {
                    egui::MouseWheelUnit::Line => 120.0,
                    egui::MouseWheelUnit::Page => 360.0,
                    egui::MouseWheelUnit::Point => 120.0 / 40.0,
                };
                let (wx, wy) = ((delta.x * k) as i32, (delta.y * k) as i32);
                if wy != 0 {
                    push(InputEvent::Wheel { delta: wy.clamp(-32768, 32767) as i16 });
                }
                if wx != 0 {
                    push(InputEvent::HWheel { delta: wx.clamp(-32768, 32767) as i16 });
                }
            }
            _ => {}
        }
    }
    // Movimiento relativo (modo juego): MouseMoved ya viene en píxeles del ratón; se acumulan los
    // decimales para no perder movimientos lentos.
    if !DESKTOP.load(Ordering::Relaxed) && (dx != 0.0 || dy != 0.0) {
        let k = SENS.load(Ordering::Relaxed) as f32 / 100.0;
        v.frac.0 += dx * k;
        v.frac.1 += dy * k;
        let (ix, iy) = (v.frac.0.trunc(), v.frac.1.trunc());
        v.frac.0 -= ix;
        v.frac.1 -= iy;
        if ix != 0.0 || iy != 0.0 {
            push(InputEvent::MouseMove { dx: (ix as i32).clamp(-32768, 32767) as i16, dy: (iy as i32).clamp(-32768, 32767) as i16 });
        }
    }
}

fn abs(pos: egui::Pos2, video: egui::Rect) {
    if video.width() <= 0.0 || !video.contains(pos) {
        return;
    }
    let x = ((pos.x - video.left()) / video.width() * 65535.0).clamp(0.0, 65535.0) as u16;
    let y = ((pos.y - video.top()) / video.height() * 65535.0).clamp(0.0, 65535.0) as u16;
    push(InputEvent::MouseAbs { x, y });
}

// ---------------------------------------------------------------- autoprueba («cliente Mac simulado»)

/// Lo que manda ahora el PC2 (ancho, alto, fps).
pub fn test_config() -> Option<(u32, u32, u32)> {
    STATE.lock().unwrap().config.as_ref().map(|c| (c.width, c.height, c.fps))
}

/// Entrada como si viniera del teclado/ratón de la ventana.
pub fn test_input(ev: InputEvent) {
    push(ev);
}

/// Guarda en PNG el último frame decodificado y devuelve la fracción de píxeles «magenta» (el
/// color del juego de prueba). (Sin ventana nadie se lleva el frame: se mira sin quitarlo.)
pub fn test_screenshot(path: &std::path::Path) -> Option<f32> {
    let f = FRAME.lock().unwrap();
    let img = f.as_ref()?;
    let magenta = img.px.chunks_exact(4).filter(|p| p[0] > 180 && p[2] > 180 && p[1] < 90).count();
    if let Some(i) = image::RgbaImage::from_raw(img.w as u32, img.h as u32, img.px.clone()) {
        let _ = i.save(path);
    }
    Some(magenta as f32 / (img.w * img.h).max(1) as f32)
}
