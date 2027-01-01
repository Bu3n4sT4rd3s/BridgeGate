//! Modo cliente (PC1): ventana, entradas (Raw Input), red, decodificación y presentación.
//!
//! Hilos:
//! - principal: ventana + entradas (se envían en el acto, sin esperar a nadie)
//! - red: HELLO/PING, recepción y reensamblado de vídeo, petición de keyframes
//! - render: decodificación por hardware + presentación
//!
//! Atajos (con el control activo): Ctrl+Alt+Mayús+Z suelta el control · Ctrl+Alt+Mayús+M cambia
//! entre modo juego (ratón relativo, cursor del host dibujado en el vídeo) y modo escritorio (ratón
//! absoluto con el cursor local, sin retraso) · Ctrl+Alt+Mayús+F pantalla completa ·
//! Ctrl+Alt+Mayús+Q salir. Sin control: clic en la ventana para activarlo.

use crate::connect::Connected;
use crate::ice::Transport;
use crate::net::{self, Config, Crypto, Dir, Frame, Hello, InputEvent, InputSender, Reassembled, Reassembler, kind};
use crate::win::{self, HwDevice, decode::Decoder, render::Renderer};
use anyhow::Result;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicU8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tracing::{debug, error, info, warn};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::{
            BLACK_BRUSH, ClientToScreen, GetMonitorInfoW, GetStockObject, HBRUSH, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            InvalidateRect, MonitorFromWindow, ScreenToClient, ValidateRect,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::{KeyboardAndMouse::{VK_F11, VK_RETURN}, *},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

pub struct ClientArgs {
    pub res: Option<(u32, u32)>,
    pub fps: u32,
    pub mbps: u32,
    pub codec: String,
}

/// Estadísticas compartidas (se muestran en el título de la ventana cada segundo).
#[derive(Default)]
struct Stats {
    presented: AtomicU64,
    bytes: AtomicU64,
    rtt_us: AtomicU64,
    offset_us: AtomicI64, // reloj_host - reloj_cliente
    e2e_sum: AtomicU64,
    e2e_n: AtomicU64,
    enc_sum: AtomicU64,
    dec_sum: AtomicU64,
    lost: AtomicU64,
    fec_recovered: AtomicU64,
    /// Pérdida de paquetes del último segundo, en décimas de %.
    loss_permille: AtomicU64,
    last_rx_us: AtomicU64,
    config: Mutex<Option<Config>>,
    hw_decode: AtomicBool,
    host_error: Mutex<Option<String>>,
}

enum RenderMsg {
    Config(Config),
    Frame(Frame),
    /// Imagen del esqueleto (prototipo «Esqueleto y Detalle»).
    Skel(net::SkelFrame),
    /// Losetas (losetas.rs).
    Tiles(crate::losetas::Update),
}

/// Estado de entradas (lo usa el procedimiento de ventana).
struct InputState {
    sock: Arc<Transport>,
    tx: Arc<Mutex<Crypto>>,
    sender: InputSender,
    captured: bool,
    pressed: HashSet<u16>,
    /// Movimientos del ratón aún sin enviar, uno por lectura del ratón (sin sumarlos: con «mejorar
    /// la precisión del puntero», Windows acelera según el tamaño de cada movimiento, y sumar
    /// varios en uno hacía que al mover rápido el puntero del PC2 se pasara, como si resbalara).
    pending_moves: Vec<(i32, i32)>,
    pending_abs: Option<(u16, u16)>,
    last_send: Instant,
    frac: (f64, f64),
}

/// Multiplicador de sensibilidad del ratón (×100), elegido por PC2.
static SENS: AtomicU32 = AtomicU32::new(100);

pub fn sensitivity() -> f64 {
    SENS.load(Ordering::Relaxed) as f64 / 100.0
}

pub fn set_sensitivity(k: f64) {
    SENS.store((k.clamp(0.2, 5.0) * 100.0).round() as u32, Ordering::Relaxed);
}

static INPUT: OnceLock<Mutex<InputState>> = OnceLock::new();
/// Fuera del Mutex de entradas: lo consultan manejadores (WM_SIZE…) que Windows invoca de forma
/// síncrona mientras otro manejador ya tiene el Mutex → con un Mutex sería un interbloqueo.
static CAPTURED: AtomicBool = AtomicBool::new(false);
/// Solo lo toca `toggle_fullscreen` (nunca con el Mutex de entradas tomado).
static FULLSCREEN: Mutex<Option<WINDOWPLACEMENT>> = Mutex::new(None);
/// Modo escritorio: ratón absoluto con el cursor local (el host no dibuja el suyo).
static DESKTOP_MODE: AtomicBool = AtomicBool::new(false);
/// Monitor del host que se ve (net::VIEW_*) y modo de estirado (0 auto, 1 estirar, 2 bandas negras).
static VIEW_MONITOR: AtomicU8 = AtomicU8::new(net::VIEW_DEFAULT);
static VIEW_STRETCH: AtomicU8 = AtomicU8::new(0);
/// 1 = jugar en la pantalla virtual del PC2 (por defecto), 0 = en sus monitores físicos.
static VIEW_VIRTUAL: AtomicU8 = AtomicU8::new(0);
/// Enviar el micrófono al PC2 (apagado por defecto: privacidad).
static MIC_ON: AtomicBool = AtomicBool::new(false);
/// Hablar en la partida (micrófono abierto al chat de voz). Ctrl+Mayús+M lo activa o silencia.
pub static VOICE_ON: AtomicBool = AtomicBool::new(false);
/// Ctrl+Alt+Mayús+K: cerrar el juego abierto en el PC2.
static CLOSE_GAME: AtomicBool = AtomicBool::new(false);
/// Ctrl+Mayús+B (admin): bloquear o desbloquear los mandos de los demás.
static LOCK_PADS_REQ: AtomicBool = AtomicBool::new(false);
/// El jugador ha cambiado sus controles: reenviarlos al PC2.
static CONTROLS_DIRTY: AtomicBool = AtomicBool::new(false);
/// Vibración elegida en los controles del juego (0 = no … 3 = alta, la de siempre).
static VIBRA: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(3);

pub fn controls_changed() {
    CONTROLS_DIRTY.store(true, Ordering::SeqCst);
}

/// ¿Están bloqueados los mandos de los demás? (lo dice el último estado de la partida)
static PADS_LOCKED: AtomicBool = AtomicBool::new(false);
/// Juego del PC2 para el título de la ventana.
static GAME_LINE: Mutex<String> = Mutex::new(String::new());
/// Estadísticas encima del vídeo (Ctrl+Mayús+I).
static STATS_ON: AtomicBool = AtomicBool::new(false);
/// Capas sobre el vídeo: chat translúcido y mi papel en la partida (se pueden quitar en Ajustes).
static CHAT_LAYER: AtomicBool = AtomicBool::new(true);
static BADGE_LAYER: AtomicBool = AtomicBool::new(true);
/// Mi papel: (texto completo, corto, cuándo cambió).
static BADGE: Mutex<(String, String, Option<Instant>)> = Mutex::new((String::new(), String::new(), None));
/// Últimos mensajes del chat para la capa (texto, cuándo llegó).
static HUD_CHAT: Mutex<std::collections::VecDeque<(String, Instant)>> = Mutex::new(std::collections::VecDeque::new());
/// Escribiendo en el chat sin abrir el menú (Ctrl+Mayús+T): lo escrito hasta ahora.
static CHAT_TYPING: Mutex<Option<String>> = Mutex::new(None);
/// Mensajes escritos así, pendientes de mandar.
static CHAT_OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Atajos en vigor (acción, combinación), cargados del perfil.
static SHORTCUTS: Mutex<Vec<(&'static str, Option<crate::atajos::Combo>)>> = Mutex::new(Vec::new());
/// Teclas de un atajo pulsadas: su «soltar» tampoco llega al otro PC.
static SWALLOW: Mutex<std::collections::BTreeSet<u16>> = Mutex::new(std::collections::BTreeSet::new());
/// Pausa de entrada (atajo): nada de teclado ni ratón llega al juego.
static INPUT_PAUSED: AtomicBool = AtomicBool::new(false);
/// Órdenes de la partida pedidas por atajo (las manda el hilo de red).
static ROOM_OUT: Mutex<Vec<crate::room::RoomCmd>> = Mutex::new(Vec::new());
/// Última vista de la partida (para los atajos y la lista de jugadores).
static ROOM_LAST: Mutex<Option<crate::room::RoomView>> = Mutex::new(None);

/// Quién está en la partida del otro PC (para mi historial).
pub fn room_labels() -> Vec<String> {
    ROOM_LAST.lock().unwrap().as_ref().map(|r| r.members.iter().filter(|m| m.id != r.you).map(|m| m.label()).collect()).unwrap_or_default()
}
/// Pausa de entrada desde la sala (como el atajo).
pub fn input_paused() -> bool {
    INPUT_PAUSED.load(Ordering::SeqCst)
}
pub fn set_input_paused(on: bool) {
    INPUT_PAUSED.store(on, Ordering::SeqCst);
}
/// Pedir una imagen completa nueva («arreglar la imagen»).
static FIX_IMAGE: AtomicBool = AtomicBool::new(false);
/// Cambiar entre solo el juego y el escritorio (lo aplica el hilo de red).
static DESKTOP_TOGGLE: AtomicBool = AtomicBool::new(false);
/// «Bajar la calidad ya»: mitad de Mbps y como mucho 720p hasta quitarlo.
static LOW_QUALITY: AtomicBool = AtomicBool::new(false);
/// Volumen del sonido del otro PC (0-100) y silencio (atajos).
static STREAM_VOLUME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
static STREAM_MUTED: AtomicBool = AtomicBool::new(false);
/// Peticiones de atajos que hace la ventana de Puente (copiar el código, reconectar).
pub static COPY_CODE_REQ: AtomicBool = AtomicBool::new(false);
pub static RECONNECT_REQ: AtomicBool = AtomicBool::new(false);
/// La conexión va mal desde hace unos segundos (la UI ofrece «Bajar la calidad»).
static CONN_BAD: AtomicBool = AtomicBool::new(false);
static BAD_SECS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static BAD_WARNED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn conn_bad() -> bool {
    CONN_BAD.load(Ordering::SeqCst) && !LOW_QUALITY.load(Ordering::SeqCst)
}

pub fn low_quality() -> bool {
    LOW_QUALITY.load(Ordering::SeqCst)
}

pub fn set_low_quality(on: bool) {
    LOW_QUALITY.store(on, Ordering::SeqCst);
    if on {
        CONN_BAD.store(false, Ordering::SeqCst);
        BAD_SECS.store(0, Ordering::SeqCst);
    }
}

/// Cada segundo: ¿va mal? (mucha pérdida o latencia alta durante ~8 s) → aviso, como mucho cada 3 min.
fn check_conn(loss: f64, lat: f64) {
    let bad = loss > 3.0 || lat > 120.0;
    let n = if bad { BAD_SECS.load(Ordering::SeqCst) + 1 } else { BAD_SECS.load(Ordering::SeqCst).saturating_sub(2) };
    BAD_SECS.store(n.min(30), Ordering::SeqCst);
    if n == 0 {
        CONN_BAD.store(false, Ordering::SeqCst);
    }
    if n >= 8 && !LOW_QUALITY.load(Ordering::SeqCst) {
        CONN_BAD.store(true, Ordering::SeqCst);
        let mut w = BAD_WARNED.lock().unwrap();
        if w.is_none_or(|t| t.elapsed() > Duration::from_secs(180)) {
            *w = Some(Instant::now());
            let keys = crate::atajos::effective(&crate::profile::profile_cached().shortcuts);
            let how = match keys.iter().find(|k| k.0 == "lower_quality").and_then(|k| k.1) {
                Some(c) => format!("pulsa {} para bajar la calidad", c.label(false)),
                None => "bájala en el menú de la partida (Imagen y sonido)".to_string(),
            };
            flash(format!("📶 Tu conexión va justa: {how}"));
        }
    }
}
/// La ventana de Puente debe abrir los controles del juego (atajo).
pub static CONTROLS_REQ: AtomicBool = AtomicBool::new(false);
/// Ver los jugadores hasta este momento (atajo).
static PLAYERS_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);
/// Aviso corto en la esquina (respuesta a un atajo).
static FLASH: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// «Cerrar el juego»: hay que pulsarlo dos veces.
static CLOSE_ARMED: Mutex<Option<Instant>> = Mutex::new(None);

/// Vuelve a leer los atajos del perfil (al empezar y si se cambian en Ajustes).
pub fn reload_shortcuts() {
    *SHORTCUTS.lock().unwrap() = crate::atajos::effective(&crate::profile::profile().shortcuts);
}

pub fn take_controls_request() -> bool {
    CONTROLS_REQ.swap(false, Ordering::SeqCst)
}

/// Mensaje grande un momento encima del vídeo (también desde la ventana de Puente).
pub fn show_flash(text: impl Into<String>) {
    flash(text);
}

fn flash(text: impl Into<String>) {
    *FLASH.lock().unwrap() = Some((text.into(), Instant::now()));
}

fn key_down(vk: u16) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 }
}

fn is_modifier(sc: u16) -> bool {
    matches!(sc, 0x1D | 0x11D | 0x2A | 0x36 | 0x38 | 0x138 | 0x15B | 0x15C)
}

/// Lo que hace cada atajo (salvo pantalla completa y volver a Puente, que van aparte).
fn run_action(hwnd: HWND, st: &mut InputState, action: &str) {
    match action {
        "overlay" => {
            set_captured(hwnd, st, false);
            st.pressed.clear();
            OVERLAY_REQ.store(true, Ordering::SeqCst);
            signal_event(w!("Local\\PuenteOverlay"));
        }
        "chat" => {
            if CHAT_LAYER.load(Ordering::SeqCst) {
                *CHAT_TYPING.lock().unwrap() = Some(String::new());
                // (sin capturar llegan los caracteres de verdad, con acentos y mayúsculas)
                set_captured(hwnd, st, false);
            } else {
                flash("El chat sobre el vídeo está apagado (Ajustes › Jugar en otro PC)");
            }
        }
        "chat_toggle" => {
            let on = !CHAT_LAYER.load(Ordering::SeqCst);
            CHAT_LAYER.store(on, Ordering::SeqCst);
            crate::profile::change(move |p| p.chat_overlay = on);
            flash(if on { "💬 Chat sobre el vídeo: sí" } else { "💬 Chat sobre el vídeo: no" });
        }
        "players" => *PLAYERS_UNTIL.lock().unwrap() = Some(Instant::now() + Duration::from_secs(5)),
        "lockpads" => LOCK_PADS_REQ.store(true, Ordering::SeqCst),
        "ask_keyboard" => {
            let me = ROOM_LAST.lock().unwrap().as_ref().and_then(|r| r.me().cloned());
            match me {
                Some(m) if m.spectator => {
                    ROOM_OUT.lock().unwrap().push(crate::room::RoomCmd::WantPlay);
                    flash("✋ Has pedido jugar");
                }
                Some(m) if !m.keyboard => {
                    ROOM_OUT.lock().unwrap().push(crate::room::RoomCmd::RequestKeyboard);
                    flash("✋ Has pedido el teclado");
                }
                _ => flash("⌨ Ya tienes el teclado"),
            }
        }
        "stats" => {
            set_stats_overlay(!stats_overlay());
            if !stats_overlay() {
                win::hud::update(hwnd, None);
            }
        }
        "release" => set_captured(hwnd, st, false),
        "screenshot" => {
            let _ = take_screenshot();
        }
        "clip" => {
            let _ = save_clip();
        }
        "desktop" => DESKTOP_TOGGLE.store(true, Ordering::SeqCst),
        "mouse_mode" => {
            let d = !DESKTOP_MODE.load(Ordering::SeqCst);
            DESKTOP_MODE.store(d, Ordering::SeqCst);
            apply_mouse_mode(hwnd);
            flash(if d { "🖱 Ratón en modo escritorio" } else { "🖱 Ratón en modo juego" });
        }
        "next_monitor" => {
            let v = match VIEW_MONITOR.load(Ordering::SeqCst) {
                net::VIEW_DEFAULT => 0,
                net::VIEW_ALL => net::VIEW_DEFAULT,
                n if n >= 3 => net::VIEW_ALL,
                n => n + 1,
            };
            VIEW_MONITOR.store(v, Ordering::SeqCst);
            flash(match v {
                net::VIEW_DEFAULT => "🖥 Pantalla: automática".to_string(),
                net::VIEW_ALL => "🖥 Pantalla: todas".to_string(),
                n => format!("🖥 Pantalla {}", n + 1),
            });
        }
        "stretch" => {
            let m = (VIEW_STRETCH.load(Ordering::SeqCst) + 1) % 3;
            VIEW_STRETCH.store(m, Ordering::SeqCst);
            flash(format!("Estirar: {}", ["auto", "sí", "no"][m as usize]));
        }
        "virtual" => {
            let v = 1 - VIEW_VIRTUAL.load(Ordering::SeqCst).min(1);
            VIEW_VIRTUAL.store(v, Ordering::SeqCst);
            flash(if v == 1 { "Pantalla virtual: sí" } else { "Pantalla virtual: no" });
        }
        "fix_image" => {
            FIX_IMAGE.store(true, Ordering::SeqCst);
            flash("Pidiendo una imagen nueva…");
        }
        "lower_quality" => {
            let on = !LOW_QUALITY.load(Ordering::SeqCst);
            set_low_quality(on);
            flash(if on { "⬇ Calidad bajada (vuelve a pulsarlo para quitarlo)" } else { "Calidad normal" });
        }
        "quality_kind" => {
            use crate::calidad::Kind;
            let game = GAME_LINE.lock().unwrap().split_once(": ").map(|(_, n)| n.to_string()).unwrap_or_default();
            if game.is_empty() {
                flash("No hay ningún juego abierto");
            } else {
                let p = crate::profile::profile();
                let next = match p.game_quality.get(&game).copied().unwrap_or_default() {
                    Kind::Auto => Kind::Competitive,
                    Kind::Competitive => Kind::Normal,
                    Kind::Normal => Kind::Calm,
                    Kind::Calm => Kind::Auto,
                };
                let name = game.clone();
                crate::profile::change(move |p| {
                    if next == Kind::Auto {
                        p.game_quality.remove(&name);
                    } else {
                        p.game_quality.insert(name.clone(), next);
                    }
                });
                flash(format!("Calidad de «{game}»: {}", match next {
                    Kind::Auto => "automática",
                    Kind::Competitive => "competitivo",
                    Kind::Normal => "normal",
                    Kind::Calm => "tranquilo",
                }));
            }
        }
        "battery" => {
            let on = !crate::profile::profile().battery_saver;
            crate::profile::change(move |p| p.battery_saver = on);
            flash(if on { "🔋 Ahorro con batería: sí" } else { "🔋 Ahorro con batería: no" });
        }
        "mic" => {
            let on = !MIC_ON.load(Ordering::SeqCst);
            MIC_ON.store(on, Ordering::SeqCst);
            flash(if on { "🎤 Micrófono: sí" } else { "🎤 Micrófono: no" });
        }
        "controls" => {
            CONTROLS_REQ.store(true, Ordering::SeqCst);
            set_captured(hwnd, st, false);
            st.pressed.clear();
            OVERLAY_REQ.store(true, Ordering::SeqCst);
            signal_event(w!("Local\\PuenteOverlay"));
        }
        "close_game" => {
            let mut armed = CLOSE_ARMED.lock().unwrap();
            if armed.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                *armed = None;
                CLOSE_GAME.store(true, Ordering::SeqCst);
                flash("Cerrando el juego…");
            } else {
                *armed = Some(Instant::now());
                flash("Pulsa otra vez para cerrar el juego");
            }
        }
        "zoom" => {
            use crate::win::vproc::{ZOOM, ZOOM_CENTER};
            let next = match ZOOM.load(Ordering::SeqCst) {
                0..=100 => 150,
                101..=150 => 200,
                _ => 100,
            };
            if next == 150 {
                // centrado donde está el ratón (en modo escritorio) o en el centro
                let mut c = 0x8000_8000u32;
                if DESKTOP_MODE.load(Ordering::SeqCst) || !CAPTURED.load(Ordering::SeqCst) {
                    let mut p = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut p);
                        let _ = ScreenToClient(hwnd, &mut p);
                    }
                    if let Some((x, y)) = video_coords(hwnd, p.x, p.y) {
                        c = (x as u32) << 16 | y as u32;
                    }
                }
                ZOOM_CENTER.store(c, Ordering::SeqCst);
            }
            ZOOM.store(next, Ordering::SeqCst);
            flash(if next > 100 { format!("🔍 Zoom ×{:.1} (otra vez para más / quitarlo)", next as f64 / 100.0) } else { "🔍 Sin zoom".to_string() });
        }
        "volume_up" | "volume_down" => {
            let v = STREAM_VOLUME.load(Ordering::SeqCst) as i32 + if action == "volume_up" { 10 } else { -10 };
            let v = v.clamp(0, 100) as u32;
            STREAM_VOLUME.store(v, Ordering::SeqCst);
            crate::win::audio::GAIN.store(if STREAM_MUTED.load(Ordering::SeqCst) { 0 } else { v }, Ordering::SeqCst);
            flash(format!("🔊 Volumen {v} %"));
        }
        "mute" => {
            let on = !STREAM_MUTED.load(Ordering::SeqCst);
            STREAM_MUTED.store(on, Ordering::SeqCst);
            crate::win::audio::GAIN.store(if on { 0 } else { STREAM_VOLUME.load(Ordering::SeqCst) }, Ordering::SeqCst);
            flash(if on { "🔇 Sonido del otro PC: silenciado" } else { "🔊 Sonido del otro PC: activado" });
        }
        "copy_code" => {
            COPY_CODE_REQ.store(true, Ordering::SeqCst);
        }
        "reconnect" => {
            RECONNECT_REQ.store(true, Ordering::SeqCst);
            flash("🔄 Reconectando…");
        }
        "input_pause" => {
            let on = !INPUT_PAUSED.load(Ordering::SeqCst);
            INPUT_PAUSED.store(on, Ordering::SeqCst);
            if on {
                st.release_all();
            }
            flash(if on { "⏸ Entrada en pausa: el juego no recibe nada (pulsa el atajo otra vez)" } else { "▶ Entrada de nuevo activa" });
        }
        _ => {}
    }
}

fn chat_typing() -> bool {
    CHAT_TYPING.lock().unwrap().is_some()
}

/// Mi papel en la partida, para la insignia (vacío = no se enseña: estoy solo).
fn badge_for(v: &crate::room::RoomView) -> (String, String) {
    let Some(me) = v.me() else { return Default::default() };
    if v.members.len() <= 1 && !me.spectator {
        return Default::default();
    }
    if me.spectator {
        return if me.queued > 0 {
            (format!("👁 Mirando · en la cola ({}.º)", me.queued), format!("👁 Cola {}", me.queued))
        } else {
            ("👁 Estás mirando (espectador)".into(), "👁 Espectador".into())
        };
    }
    let mut full = if me.slot > 0 { format!("🎮 Eres el J{}", me.slot) } else { "🎮 Jugador".into() };
    let mut short = if me.slot > 0 { format!("🎮 J{}", me.slot) } else { "🎮".into() };
    if me.keyboard {
        full += " · ⌨ tienes el teclado";
        short += " ⌨";
    }
    if me.admin {
        full += " · 👑 admin";
        short += " 👑";
    }
    if v.pads_locked && !me.admin {
        full += " · 🔒 mandos bloqueados";
        short += " 🔒";
    }
    (full, short)
}

pub fn set_layers(chat: bool, badge: bool) {
    CHAT_LAYER.store(chat, Ordering::SeqCst);
    BADGE_LAYER.store(badge, Ordering::SeqCst);
}

pub fn stats_overlay() -> bool {
    STATS_ON.load(Ordering::SeqCst)
}

pub fn set_stats_overlay(on: bool) {
    STATS_ON.store(on, Ordering::SeqCst);
    if crate::profile::profile().stats_overlay != on {
        crate::profile::change(move |p| p.stats_overlay = on);
    }
}

/// Calidad automática en uso («competitivo», «ahorro de batería»…; vacío = normal).
static QUALITY_LINE: Mutex<String> = Mutex::new(String::new());

/// ¿El portátil va con batería (desenchufado)?
pub fn on_battery() -> bool {
    let mut st = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut st).is_ok() && st.ACLineStatus == 0 }
}

/// Refresco de la pantalla principal (Hz).
fn screen_refresh_hz() -> u32 {
    use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, VREFRESH};
    unsafe {
        let dc = GetDC(None);
        let hz = GetDeviceCaps(Some(dc), VREFRESH);
        ReleaseDC(None, dc);
        if hz > 1 { hz as u32 } else { 60 }
    }
}

/// Última línea de estadísticas (la enseña la ventana de Puente).
static LAST_TITLE: Mutex<String> = Mutex::new(String::new());

pub fn stats_text() -> String {
    LAST_TITLE.lock().unwrap().clone()
}

/// Ventana del vídeo (para cerrarla si la UI lo pide).
static STREAM_HWND: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Estadísticas de la conexión de ahora (se sustituyen en cada conexión).
static STATS: Mutex<Option<Arc<Stats>>> = Mutex::new(None);

/// Intervalo mínimo entre envíos de movimiento de ratón (los ratones de 1000 Hz saturarían la Wi-Fi
/// de paquetes; 4 ms es imperceptible y agrupa el movimiento).
const MOUSE_FLUSH: Duration = Duration::from_millis(4);

impl InputState {
    fn push(&mut self, ev: InputEvent) {
        self.flush_mouse_into_queue();
        self.sender.push(ev);
        self.send();
    }

    fn flush_mouse_into_queue(&mut self) {
        if let Some((x, y)) = self.pending_abs.take() {
            self.sender.push(InputEvent::MouseAbs { x, y });
        }
        // (como mucho 8 por paquete, para que la redundancia de 24 cubra varios paquetes perdidos:
        // si hay más, se juntan de dos en dos)
        let mut moves = std::mem::take(&mut self.pending_moves);
        while moves.len() > 8 {
            moves = moves.chunks(2).map(|c| c.iter().fold((0, 0), |a, m| (a.0 + m.0, a.1 + m.1))).collect();
        }
        for (mut dx, mut dy) in moves {
            while dx != 0 || dy != 0 {
                let x = dx.clamp(i16::MIN as i32, i16::MAX as i32);
                let y = dy.clamp(i16::MIN as i32, i16::MAX as i32);
                dx -= x;
                dy -= y;
                self.sender.push(InputEvent::MouseMove { dx: x as i16, dy: y as i16 });
            }
        }
    }

    fn mouse_move(&mut self, dx: i32, dy: i32) {
        // sensibilidad elegida para este PC2 (los restos de píxel se guardan para no perderlos)
        let k = sensitivity();
        let (dx, dy) = if (k - 1.0).abs() < 0.01 {
            (dx, dy)
        } else {
            self.frac.0 += dx as f64 * k;
            self.frac.1 += dy as f64 * k;
            let (ix, iy) = (self.frac.0.trunc(), self.frac.1.trunc());
            self.frac = (self.frac.0 - ix, self.frac.1 - iy);
            (ix as i32, iy as i32)
        };
        if dx != 0 || dy != 0 {
            self.pending_moves.push((dx, dy));
        }
        if self.last_send.elapsed() >= MOUSE_FLUSH {
            self.flush_mouse_into_queue();
            self.send();
        }
    }

    fn mouse_abs(&mut self, x: u16, y: u16) {
        self.pending_abs = Some((x, y));
        if self.last_send.elapsed() >= MOUSE_FLUSH {
            self.flush_mouse_into_queue();
            self.send();
        }
    }

    /// Lo llama el hilo de red periódicamente para no dejar movimiento pendiente.
    fn flush_if_due(&mut self) {
        let pending = !self.pending_moves.is_empty() || self.pending_abs.is_some();
        if pending && self.last_send.elapsed() >= MOUSE_FLUSH {
            self.flush_mouse_into_queue();
            self.send();
        }
    }

    fn send(&mut self) {
        if let Some(p) = self.sender.payload() {
            let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
            self.tx.lock().unwrap().seal(kind::INPUT, &p, &mut out);
            let _ = self.sock.send(&out);
            self.last_send = Instant::now();
        }
    }

    /// Suelta en el host todo lo que esté pulsado (al perder el foco o soltar el ratón).
    fn release_all(&mut self) {
        let keys: Vec<u16> = self.pressed.drain().collect();
        for sc in keys {
            self.sender.push(InputEvent::Key { scancode: sc, down: false });
        }
        for b in 0..5 {
            self.sender.push(InputEvent::MouseButton { button: b, down: false });
        }
        self.send();
    }
}

pub fn run(args: ClientArgs, conn: Connected, ui: Option<crate::library::UiLink>) -> Result<()> {
    win::high_res_timer();
    let res = args.res.unwrap_or_else(|| unsafe {
        (GetSystemMetrics(SM_CXSCREEN) as u32, GetSystemMetrics(SM_CYSCREEN) as u32)
    });

    {
        let p = crate::profile::profile();
        STATS_ON.store(p.stats_overlay, Ordering::SeqCst);
        set_layers(p.chat_overlay, p.role_badge);
    }
    reload_shortcuts();
    // (el rato entre dos conexiones no es un tirón)
    LAST_PRESENT_US.store(0, Ordering::Relaxed);
    ARR_LAST_US.store(0, Ordering::Relaxed);
    INPUT_PAUSED.store(false, Ordering::SeqCst);
    LOW_QUALITY.store(false, Ordering::SeqCst);
    crate::win::vproc::ZOOM.store(100, Ordering::SeqCst);
    crate::win::audio::GAIN.store(if STREAM_MUTED.load(Ordering::SeqCst) { 0 } else { STREAM_VOLUME.load(Ordering::SeqCst) }, Ordering::SeqCst);
    CONN_BAD.store(false, Ordering::SeqCst);
    BAD_SECS.store(0, Ordering::SeqCst);
    *BADGE.lock().unwrap() = Default::default();
    HUD_CHAT.lock().unwrap().clear();
    *CHAT_TYPING.lock().unwrap() = None;
    let random: [u8; 32] = rand::random();
    let keys = net::session_keys(&conn.stream_secret, &random);
    let tx = Arc::new(Mutex::new(Crypto::new(&keys.c2h, Dir::ClientToHost)));
    let rx = Crypto::new(&keys.h2c, Dir::ClientToHost);
    let sock = conn.transport.clone();
    let peer_key = conn.peer_key.clone();
    let stats = Arc::new(Stats::default());
    *STATS.lock().unwrap() = Some(stats.clone());
    let running = Arc::new(AtomicBool::new(true));

    // Wi-Fi en modo "media streaming": menos escaneos en segundo plano = menos picos de latencia.
    let _wifi = crate::win::wlan::StreamingMode::enable();
    let hwnd = create_window(res)?;
    // Con la ventana de Puente, el vídeo solo se enseña mientras hay un juego abierto.
    if ui.is_some() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
    STREAM_HWND.store(hwnd.0 as usize, Ordering::SeqCst);
    // ventana nueva: no está a pantalla completa (lo de la anterior no vale)
    *FULLSCREEN.lock().unwrap() = None;
    O_DOWN.store(false, Ordering::SeqCst);
    let state = InputState {
        sock: sock.clone(),
        tx: tx.clone(),
        sender: InputSender::default(),
        captured: false,
        pressed: HashSet::new(),
        pending_moves: Vec::new(),
        pending_abs: None,
        last_send: Instant::now(),
        frac: (0.0, 0.0),
    };
    // (en la misma ventana de Puente puede haber varias conexiones seguidas, p. ej. el relevo al
    // bloquear/desbloquear: el teclado y el ratón van siempre por la conexión de ahora)
    if let Err(m) = INPUT.set(Mutex::new(state)) {
        if let Some(cur) = INPUT.get() {
            *cur.lock().unwrap() = m.into_inner().unwrap();
        }
    }
    register_raw_input(hwnd, false);

    let (rtx, rrx) = mpsc::channel::<RenderMsg>();
    // "auto": HEVC (≈30-40 % más calidad con el mismo bitrate) si esta GPU lo decodifica por hardware.
    let codecs: Vec<String> = match args.codec.as_str() {
        "auto" if crate::win::decode::hw_supports("hevc") => vec!["hevc".into(), "h264".into()],
        "auto" => vec!["h264".into()],
        c => vec![c.to_string()],
    };
    let (skel, sharp, tiles) = (skel_wanted(), sharp_wanted(), tiles_wanted());
    ASKED_SHARP.store(sharp, Ordering::Relaxed);
    ASKED_TILES.store(tiles, Ordering::Relaxed);
    if skel || sharp {
        info!("más nitidez con poca red: activada (esqueleto {skel} · nitidez {sharp} · losetas {tiles})");
    }
    let hello = Hello {
        version: net::PROTO_VERSION,
        width: res.0,
        height: res.1,
        fps: args.fps,
        // (prueba: `PUENTE_PRUEBA_KBPS`, como una red lenta)
        bitrate_kbps: std::env::var("PUENTE_PRUEBA_KBPS").ok().and_then(|v| v.parse().ok()).unwrap_or(args.mbps * 1000),
        codecs: codecs.clone(),
        build: crate::update::BUILD,
        kbd: crate::win::kbd::current_klid(),
        relay: true,
        skel,
        sharp,
        tiles,
    };
    ASKED_H.store(res.1, Ordering::Relaxed);
    info!("conectado con «{}»; pidiendo {}x{} {} fps {} Mbps {}", conn.peer_name, res.0, res.1, args.fps, args.mbps, codecs.join("/"));

    let net_thread = {
        let (sock, tx, stats, running) = (sock.clone(), tx.clone(), stats.clone(), running.clone());
        let player = crate::win::audio::Player::spawn(crate::win::audio::Target::Speakers);
        // Micrófono → PC2 (solo mientras esté activado: Ctrl+Alt+Mayús+N).
        {
            let (sock, tx, running) = (sock.clone(), tx.clone(), running.clone());
            // (el mismo micrófono sirve para el juego —MIC— y para hablar con los demás —VOICE—)
            std::thread::Builder::new().name("micro".into()).spawn(move || {
                let any = || MIC_ON.load(Ordering::Relaxed) || VOICE_ON.load(Ordering::Relaxed);
                while running.load(Ordering::Relaxed) {
                    if !any() {
                        std::thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    crate::win::audio::capture_loop(
                        crate::win::audio::Source::Microphone,
                        || !any() || !running.load(Ordering::Relaxed),
                        |p| {
                            let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
                            if MIC_ON.load(Ordering::Relaxed) {
                                tx.lock().unwrap().seal(kind::MIC, p, &mut out);
                                let _ = sock.send(&out);
                            }
                            if VOICE_ON.load(Ordering::Relaxed) {
                                tx.lock().unwrap().seal(kind::VOICE, p, &mut out);
                                let _ = sock.send(&out);
                            }
                        },
                    );
                }
            })?;
        }
        // Mandos: estado al host; la vibración vuelve por `rumble_tx`.
        let (rumble_tx, rumble_rx) = mpsc::channel::<[u8; 3]>();
        // (en las pruebas, los PC1 simulados están en el mismo Windows que el PC2 y verían sus mandos
        // virtuales como propios: los reenviaban y quedaban botones pulsados)
        if std::env::var_os("PUENTE_PRUEBA").is_none() {
            let (sock, tx) = (sock.clone(), tx.clone());
            crate::win::pads_client::spawn(
                move |st| {
                    let mut out = Vec::with_capacity(64);
                    tx.lock().unwrap().seal(kind::PAD, &st.encode(), &mut out);
                    crate::xp::funcion("mando");
                    sock.send(&out);
                },
                rumble_rx,
                running.clone(),
            );
        }
        // Biblioteca: órdenes desde la ventana de Puente (UI) o escritas en esta consola.
        let (cmd_rx, shared) = match ui {
            Some(link) => (link.cmds, Some(link.shared)),
            None => {
                let (cmd_tx, cmd_rx) = mpsc::channel::<crate::library::Cmd>();
                spawn_console(cmd_tx)?;
                (cmd_rx, None)
            }
        };
        std::thread::Builder::new().name("red".into()).spawn(move || {
            let sh = shared.clone();
            if let Some(s) = &sh {
                s.lock().unwrap().running = true;
            }
            crate::update::BUSY_CLIENT.store(true, Ordering::SeqCst);
            crate::registro::begin(crate::registro::Side::Client);
            let r = net_loop(sock, tx, rx, random, hello, rtx, stats, running, player, rumble_tx, cmd_rx, shared, peer_key);
            crate::update::BUSY_CLIENT.store(false, Ordering::SeqCst);
            crate::registro::end(crate::registro::Side::Client);
            if let Err(e) = &r {
                error!("red: {e:#}");
            }
            if let Some(s) = &sh {
                let mut g = s.lock().unwrap();
                g.running = false;
                if let Err(e) = r {
                    // (fallo de la red: se cierra el vídeo y se reconecta)
                    g.error = Some(format!("{e:#}"));
                    g.lost = true;
                    g.quit = true;
                    let h = STREAM_HWND.load(Ordering::SeqCst);
                    if h != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
        })?
    };
    let hwnd_raw = hwnd.0 as usize;
    FIRST_SHOWN.store(false, Ordering::SeqCst);
    OPENING.store(false, Ordering::SeqCst);
    *LOAD_T0.lock().unwrap() = Some(Instant::now());
    let render_thread = {
        let (stats, running) = (stats.clone(), running.clone());
        std::thread::Builder::new().name("render".into()).spawn(move || {
            if let Err(e) = render_loop(HWND(hwnd_raw as *mut _), rrx, stats, running) {
                error!("render: {e:#}");
                picture_lost();
            }
        })?
    };

    unsafe {
        SetTimer(Some(hwnd), 1, 1000, None);
        SetTimer(Some(hwnd), 2, 33, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    running.store(false, Ordering::SeqCst);
    {
        let mut out = Vec::new();
        tx.lock().unwrap().seal(kind::BYE, &[], &mut out);
        let _ = sock.send(&out);
    }
    let _ = net_thread.join();
    let _ = render_thread.join();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
/// Lee órdenes de la biblioteca escritas en la consola (número = abrir, c = cerrar, l = lista).
fn spawn_console(cmd_tx: mpsc::Sender<crate::library::Cmd>) -> Result<()> {
    std::thread::Builder::new().name("consola".into()).spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            if std::io::stdin().read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            match crate::library::parse_cmd(&line) {
                Some(c) => {
                    if cmd_tx.send(c).is_err() {
                        break;
                    }
                }
                None => println!("  Escribe el número de un juego, c (cerrar el juego), o N (ocultar) o l (lista)."),
            }
        }
    })?;
    Ok(())
}

fn net_loop(
    sock: Arc<Transport>,
    tx: Arc<Mutex<Crypto>>,
    mut rx: Crypto,
    random: [u8; 32],
    hello: Hello,
    render: mpsc::Sender<RenderMsg>,
    stats: Arc<Stats>,
    running: Arc<AtomicBool>,
    player: crate::win::audio::Player,
    rumble_tx: mpsc::Sender<[u8; 3]>,
    cmd_rx: mpsc::Receiver<crate::library::Cmd>,
    shared: Option<crate::library::Shared>,
    peer_key: String,
) -> Result<()> {
    let mut lib = crate::library::LibClient::default();
    let mut orders = crate::ordenes::Sender::default();
    // voz de los demás jugadores: un reproductor por cada uno (Windows los mezcla)
    let mut voices: HashMap<u32, crate::win::audio::Player> = HashMap::new();
    // Perfil (nombre + foto): se envía al empezar y otra vez a los 3 s por si se pierde algo.
    let mut profile_sent: (u8, Instant) = (0, Instant::now());
    let mut controls_sent: (String, Instant) = (String::new(), Instant::now());
    // Calidad automática (juego y batería): última pedida al PC2 y cuándo.
    let mut quality_sent: (crate::calidad::Want, Instant) = (crate::calidad::Want { fps: hello.fps, kbps: hello.bitrate_kbps, height: 0 }, Instant::now());
    let mut quality_check = Instant::now();
    let screen_hz = screen_refresh_hz();
    let mut profile_asm = crate::library::BlobAssembler::default();
    // (estado de la sala troceado cuando no cabe en un paquete: 4+ jugadores)
    let mut room_asm = crate::library::BlobAssembler::default();
    // Portapapeles compartido (si se activa en la ventana de Puente) y envío de archivos.
    let mut clip = crate::library::ClipSync::default();
    let mut clip_state = crate::library::ClipState::new(win::clipboard::seq());
    let mut files = crate::archivos::Envios::default();
    let mut covers = CoverFetcher::default();
    let mut video_shown = shared.is_none();
    // (si el otro PC no llega a mandar nada, también es una conexión perdida: 20 s para lo primero)
    stats.last_rx_us.store(win::now_us() + 10_000_000, Ordering::Relaxed);
    // A quién he pedido invitar hace poco: solo esas invitaciones se mandan en mi nombre.
    let mut inviting: Vec<(String, Instant)> = Vec::new();
    let mut chores_at = Instant::now();
    let mut error_lines = 0u32;
    let hello_json = serde_json::to_vec(&hello)?;
    let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
    let mut buf = vec![0u8; 2048];
    let mut configured: Option<Config> = None;
    let mut reasm = Reassembler::default();
    // esqueleto (prototipo): paquetes, cadena y pérdidas provocadas para probar
    let mut skel_rx = net::SkelReceiver::default();
    let mut skel_chain = crate::esqueleto::Chain::default();
    let mut tiles = crate::losetas::Receiver::default();
    let mut recov_since: Option<std::time::Instant> = None;
    let mut loss_sim = crate::esqueleto::LossSim::from_env();
    if loss_sim.is_some() {
        warn!("prueba: se tiran a propósito paquetes del vídeo (PUENTE_PERDIDA_DETALLE)");
    }
    // (y del esqueleto, por separado: `PUENTE_PERDIDA_ESQUELETO`, mismo formato)
    let mut skel_loss = crate::esqueleto::LossSim::from_var("PUENTE_PERDIDA_ESQUELETO", 0x2545_F491_4F6C_DD1D);
    if skel_loss.is_some() {
        warn!("prueba: se tiran a propósito paquetes del esqueleto (PUENTE_PERDIDA_ESQUELETO)");
    }
    // (y de las órdenes de la partida y el chat: `PUENTE_PERDIDA_ORDENES`)
    let mut order_loss = crate::esqueleto::LossSim::from_var("PUENTE_PERDIDA_ORDENES", 0x1234_5678_9ABC_DEF1);
    if order_loss.is_some() {
        warn!("prueba: se tiran a propósito órdenes de la partida (PUENTE_PERDIDA_ORDENES)");
    }
    let fake_pauses = std::env::var("PUENTE_PRUEBA_PAUSAS").is_ok_and(|v| v == "1");
    if fake_pauses {
        warn!("prueba: pausas de la radio provocadas (PUENTE_PRUEBA_PAUSAS)");
    }
    let mut last_hello = Instant::now() - Duration::from_secs(1);
    let mut last_ping = Instant::now() - Duration::from_secs(1);
    // Pérdidas de vídeo: recuperar sin keyframe si el host sabe; si no, pedir keyframe.
    let mut recovery = net::Recovery::default();
    let mut best_rtt = u64::MAX;
    let mut best_rtt_at = Instant::now();
    let mut sent_mode: Option<bool> = None;
    let mut sent_view = (net::VIEW_DEFAULT, 0u8, 1u8);
    let mut last_mode = Instant::now();
    // Informe de red para el control de congestión del host.
    let mut fb_t = Instant::now();
    let (mut fb_recv, mut fb_lost, mut fb_bytes) = (0u32, 0u32, 0u32);
    let mut max_seq = 0u64;
    // Reenvío entre invitados (el vídeo puede llegar a través de otro invitado).
    let mut relay = crate::relevo::Relay::default();
    let mut fb_burst = 0u16;
    let mut frames_lost_sent = 0u64;
    let mut delay = net::QueueDelay::default();
    let (mut sec_recv, mut sec_lost, mut sec_t) = (0u64, 0u64, Instant::now());

    while running.load(Ordering::Relaxed) {
        if configured.is_none() && last_hello.elapsed() > Duration::from_millis(300) {
            tx.lock().unwrap().seal_prefixed(kind::HELLO, &random, &hello_json, &mut out);
            let _ = sock.send(&out);
            last_hello = Instant::now();
        }
        let beat = LATIDO_MS.load(Ordering::Relaxed);
        if last_ping.elapsed() >= Duration::from_millis(if beat > 0 { beat } else { 500 }) {
            tx.lock().unwrap().seal(kind::PING, &win::now_us().to_le_bytes(), &mut out);
            let _ = sock.send(&out);
            last_ping = Instant::now();
        }
        // Sin keyframe todavía (o perdido): insistir, sin saturar.
        if configured.is_some() {
            ask_recovery(&mut recovery, &mut reasm, &tx, &sock, &mut out);
        }
        if let Some(inp) = INPUT.get() {
            inp.lock().unwrap().flush_if_due();
        }
        if configured.is_some() && fb_t.elapsed() >= Duration::from_millis(100) {
            let fb = net::Feedback {
                interval_ms: fb_t.elapsed().as_millis().min(u16::MAX as u128) as u16,
                received: fb_recv,
                lost: fb_lost,
                bytes: fb_bytes,
                queue_delay_us: delay.take_queue_delay_us(),
                frames_lost: (reasm.frames_lost - frames_lost_sent).min(u16::MAX as u64) as u16,
                burst: std::mem::take(&mut fb_burst),
            };
            frames_lost_sent = reasm.frames_lost;
            tx.lock().unwrap().seal(kind::FEEDBACK, &fb.encode(), &mut out);
            let _ = sock.send(&out);
            (fb_recv, fb_lost, fb_bytes) = (0, 0, 0);
            fb_t = Instant::now();
        }
        if sec_t.elapsed() >= Duration::from_secs(1) {
            let total = sec_recv + sec_lost;
            stats.loss_permille.store(if total > 0 { sec_lost * 1000 / total } else { 0 }, Ordering::Relaxed);
            (sec_recv, sec_lost, sec_t) = (0, 0, Instant::now());
        }
        let desktop = DESKTOP_MODE.load(Ordering::Relaxed);
        let view_now = (VIEW_MONITOR.load(Ordering::Relaxed), VIEW_STRETCH.load(Ordering::Relaxed), VIEW_VIRTUAL.load(Ordering::Relaxed));
        if view_now != sent_view {
            sent_mode = None; // fuerza el envío inmediato
            sent_view = view_now;
        }
        if configured.is_some() && (sent_mode != Some(desktop) || last_mode.elapsed() > Duration::from_secs(1)) {
            tx.lock().unwrap().seal(kind::CURSOR, &[!desktop as u8], &mut out);
            let _ = sock.send(&out);
            // 4.º: ¿quiero ver el escritorio? (si no, el PC2 enseña solo el juego)
            let want_desktop = shared.as_ref().is_some_and(|s| s.lock().unwrap().show_video) as u8;
            let v = [VIEW_MONITOR.load(Ordering::Relaxed), VIEW_STRETCH.load(Ordering::Relaxed), VIEW_VIRTUAL.load(Ordering::Relaxed), want_desktop];
            tx.lock().unwrap().seal(kind::VIEW, &v, &mut out);
            let _ = sock.send(&out);
            sent_mode = Some(desktop);
            last_mode = Instant::now();
        }

        // Biblioteca, órdenes de juego, perfil y «desconectar»: aunque el vídeo no haya arrancado
        // (p. ej. si el PC2 no puede capturar), para poder elegir juego o salir.
        // (cada 2 ms, como cuando no llega nada: no con cada paquete)
        if chores_at.elapsed() >= Duration::from_millis(2) {
            let now = Instant::now();
            chores_at = now;
            if profile_sent.0 < 2 && now - profile_sent.1 > Duration::from_secs(if profile_sent.0 == 0 { 1 } else { 3 }) {
                for p in crate::profile::my_profile_packets() {
                    tx.lock().unwrap().seal(kind::PROFILE, &p, &mut out);
                    let _ = sock.send(&out);
                }
                profile_sent = (profile_sent.0 + 1, now);
            }
            if lib.wants_library(now) {
                tx.lock().unwrap().seal(kind::LIBRARY_REQ, &[], &mut out);
                let _ = sock.send(&out);
            }
            for rc in std::mem::take(&mut *ROOM_OUT.lock().unwrap()) {
                note_invite(&rc, &mut inviting);
                let p = serde_json::to_vec(&rc).unwrap_or_default();
                if !orders.push(kind::ROOM_CMD, &p) {
                    tx.lock().unwrap().seal(kind::ROOM_CMD, &p, &mut out);
                    let _ = sock.send(&out);
                }
            }
            if FIX_IMAGE.swap(false, Ordering::SeqCst) {
                tx.lock().unwrap().seal(kind::IDR_REQ, &[], &mut out);
                let _ = sock.send(&out);
            }
            if DESKTOP_TOGGLE.swap(false, Ordering::SeqCst) {
                if let Some(sh) = &shared {
                    let mut g = sh.lock().unwrap();
                    g.show_video = !g.show_video;
                }
            }
            for t in std::mem::take(&mut *CHAT_OUT.lock().unwrap()) {
                if !orders.push(kind::CHAT, t.as_bytes()) {
                    tx.lock().unwrap().seal(kind::CHAT, t.as_bytes(), &mut out);
                    let _ = sock.send(&out);
                }
            }
            while let Ok(c) = cmd_rx.try_recv() {
                if let crate::library::Cmd::Chat(t) = &c {
                    if !orders.push(kind::CHAT, t.as_bytes()) {
                        tx.lock().unwrap().seal(kind::CHAT, t.as_bytes(), &mut out);
                        let _ = sock.send(&out);
                    }
                    continue;
                }
                if let crate::library::Cmd::Room(rc) = &c {
                    note_invite(rc, &mut inviting);
                    let p = serde_json::to_vec(rc).unwrap_or_default();
                    if !orders.push(kind::ROOM_CMD, &p) {
                        tx.lock().unwrap().seal(kind::ROOM_CMD, &p, &mut out);
                        let _ = sock.send(&out);
                    }
                    continue;
                }
                if let crate::library::Cmd::SendFile(path) = &c {
                    files.add(path.clone());
                    continue;
                }
                lib.command(c, now);
            }
            if let Some(sh) = &shared {
                files.tick(&sock, &tx, sh);
            }
            // Portapapeles: lo copiado aquí va al PC2.
            if shared.as_ref().is_some_and(|sh| sh.lock().unwrap().clipboard) {
                if let Some(t) = clip_state.poll(now, win::clipboard::seq, win::clipboard::read, win::clipboard::set_text) {
                    crate::xp::funcion("portapapeles");
                    clip.send(&t, now);
                }
            }
            for p in clip.due(now) {
                tx.lock().unwrap().seal(kind::CLIPBOARD, p, &mut out);
                let _ = sock.send(&out);
            }
            if CLOSE_GAME.swap(false, Ordering::SeqCst) {
                lib.command(crate::library::Cmd::Close, now);
            }
            // Controles del jugador para el juego del PC2 (al cambiar de juego, al editarlos y,
            // por si se pierde el paquete, cada 4 s).
            {
                let game = if matches!(lib.status.state.as_str(), "abriendo" | "jugando") { lib.status.name.clone() } else { String::new() };
                let dirty = CONTROLS_DIRTY.swap(false, Ordering::SeqCst);
                if !game.is_empty() && (dirty || game != controls_sent.0 || now - controls_sent.1 > Duration::from_secs(4)) {
                    let m = crate::profile::controls_msg(&game);
                    VIBRA.store(m.layout.as_ref().map_or(3, |l| l.vibra.min(3)), Ordering::Relaxed);
                    if game != controls_sent.0 || dirty {
                        info!("controles para «{game}»: {}", if m.layout.is_some() { "personalizados" } else { "por defecto" });
                    }
                    tx.lock().unwrap().seal(kind::CONTROLS, &m.encode(), &mut out);
                    let _ = sock.send(&out);
                    controls_sent = (game, now);
                }
            }
            // Calidad automática: según el juego (competitivo / tranquilo) y la batería del portátil.
            // Se pide al cambiar y, por si se pierde el paquete, cada 5 s mientras no sea la de inicio.
            if now - quality_check > Duration::from_secs(2) {
                quality_check = now;
                let prof = crate::profile::profile_cached();
                let game = if matches!(lib.status.state.as_str(), "abriendo" | "jugando") { lib.status.name.clone() } else { String::new() };
                let qkind = if prof.auto_quality && !game.is_empty() { crate::profile::quality_kind(&prof, &game) } else { crate::calidad::Kind::Normal };
                let battery = on_battery();
                let saver = prof.battery_saver && battery;
                let mut want = crate::calidad::decide((hello.fps, hello.bitrate_kbps), screen_hz, qkind, saver.then_some(prof.saver));
                if LOW_QUALITY.load(Ordering::SeqCst) {
                    want.kbps = (want.kbps / 2).max(1500);
                    want.height = if want.height == 0 { 720 } else { want.height.min(720) };
                }
                // (si el PC tiene su propia calidad, la general «a mano» no la pisa)
                let manual = prof.manual_quality.filter(|_| !PC_QUALITY_OWN.load(Ordering::SeqCst));
                if let Some(m) = manual {
                    want = crate::calidad::Want { fps: m.fps.clamp(10, 240), kbps: m.mbps.clamp(1, 150) * 1000, height: m.height };
                }
                // (más fps que los Hz de la pantalla no se ven y dan tirones: 90 fps en una de 60 Hz)
                want.fps = want.fps.min(screen_hz.max(30));
                *QUALITY_LINE.lock().unwrap() = match (saver, qkind) {
                    _ if manual.is_some() => "a mano".into(),
                    (true, _) => "ahorro de batería".into(),
                    (_, crate::calidad::Kind::Competitive) => "competitivo".into(),
                    (_, crate::calidad::Kind::Calm) => "tranquilo".into(),
                    _ => String::new(),
                };
                let base = crate::calidad::Want { fps: hello.fps, kbps: hello.bitrate_kbps, height: 0 };
                if want != quality_sent.0 || (want != base && now - quality_sent.1 > Duration::from_secs(5)) {
                    if want != quality_sent.0 {
                        info!("calidad automática: {} fps · {} kbps · {} ({}{})", want.fps, want.kbps, if want.height > 0 { format!("{}p", want.height) } else { "resolución normal".into() }, if game.is_empty() { "sin juego".into() } else { format!("«{game}» {qkind:?}") }, if saver { ", con batería" } else { "" });
                    }
                    tx.lock().unwrap().seal(kind::QUALITY, &want.encode(), &mut out);
                    let _ = sock.send(&out);
                    quality_sent = (want, now);
                }
            }
            if LOCK_PADS_REQ.swap(false, Ordering::SeqCst) {
                let rc = crate::room::RoomCmd::LockPads { on: !PADS_LOCKED.load(Ordering::SeqCst) };
                let p = serde_json::to_vec(&rc).unwrap_or_default();
                if !orders.push(kind::ROOM_CMD, &p) {
                    tx.lock().unwrap().seal(kind::ROOM_CMD, &p, &mut out);
                    let _ = sock.send(&out);
                }
            }
            if let Some(p) = orders.poll(now) {
                if order_loss.as_mut().is_some_and(|l| l.drop_packet()) {
                    warn!("prueba: orden de la partida tirada a propósito");
                } else {
                    tx.lock().unwrap().seal(kind::ORDER, &p, &mut out);
                    let _ = sock.send(&out);
                }
            }
            if let Some(p) = lib.pending_packet(now) {
                tx.lock().unwrap().seal(kind::GAME, &p, &mut out);
                let _ = sock.send(&out);
            }
            if let Some((a, n)) = lib.power {
                // (3 veces por si se pierde alguna; el PC2 solo hace caso a la primera)
                tx.lock().unwrap().seal(kind::POWER, &[a], &mut out);
                let _ = sock.send(&out);
                lib.power = if n >= 2 { None } else { Some((a, n + 1)) };
            }
            if let Some(sh) = &shared {
                // Atajo «Reconectar»: como si se hubiera perdido (la ventana de Puente reconecta).
                if RECONNECT_REQ.swap(false, Ordering::SeqCst) {
                    let mut g = sh.lock().unwrap();
                    info!("reconexión pedida con el atajo");
                    g.lost = true;
                    g.error = Some("reconectando".into());
                    g.quit = true;
                }
                // Sin noticias del otro PC en 10 s: conexión perdida (la ventana de Puente reconecta).
                if win::now_us().saturating_sub(stats.last_rx_us.load(Ordering::Relaxed)) > 10_000_000 {
                    let mut g = sh.lock().unwrap();
                    if !g.quit {
                        warn!("sin noticias del otro PC en 10 s: conexión perdida");
                        g.lost = true;
                        g.error = Some("se perdió la conexión".into());
                        g.quit = true;
                    }
                }
                if sh.lock().unwrap().quit {
                    let h = STREAM_HWND.load(Ordering::SeqCst);
                    if h != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                // Ventana de vídeo visible solo con un juego abierto (o si la UI lo pide).
                let want = {
                    let g = sh.lock().unwrap();
                    g.show_video || matches!(lib.status.state.as_str(), "abriendo" | "jugando")
                };
                if want != video_shown {
                    video_shown = want;
                    let h = STREAM_HWND.load(Ordering::SeqCst);
                    if h != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_VIDEO, WPARAM(want as usize), LPARAM(0));
                        }
                    }
                    // Sin juego: la ventana de Puente vuelve a verse (aunque estuviera oculta).
                    if !want {
                        signal_event(w!("Local\\PuenteMostrar"));
                    }
                }
                // Carátulas: de una en una (cada una son ~100 paquetes).
                if let Some(id) = covers.next_request(&lib.games, sh, now) {
                    tx.lock().unwrap().seal(kind::COVER_REQ, id.as_bytes(), &mut out);
                    let _ = sock.send(&out);
                }
            }
        }

        // (prueba, `PUENTE_PRUEBA_PAUSAS=1`: como el punto de acceso de un móvil en una mala racha, 3 s de
        // cada 10 con 150 ms de cada 180 sin recibir nada; lo retenido espera en Windows y sale de golpe)
        if fake_pauses {
            let t = win::now_us();
            let part = t % 180_000;
            if (5_000_000..8_000_000).contains(&(t % 10_000_000)) && part < 150_000 {
                std::thread::sleep(Duration::from_micros(150_000 - part));
            }
        }
        if let Some(u) = tiles.tick(net::mono_us()) {
            let _ = render.send(RenderMsg::Tiles(u));
        }
        relay.poll();
        let (n, from_link) = match relay.next_from_link() {
            Some(p) if p.len() <= buf.len() => {
                buf[..p.len()].copy_from_slice(&p);
                (p.len(), true)
            }
            _ => match sock.recv(&mut buf, Duration::from_millis(2))? {
                Some((n, _)) => (n, false),
                None => continue,
            },
        };
        // Vídeo del grupo (para reenviar): con su clave; a mis seguidores, tal cual.
        let group_pkt = buf.get(1) == Some(&kind::VIDEO_G);
        if from_link && !group_pkt {
            continue;
        }
        let (k, payload) = if group_pkt {
            // (se reenvía tal cual llegó, pero solo si es auténtico; descifrarlo lo cambia en el sitio)
            let copy = (!from_link && relay.serving()).then(|| buf[..n].to_vec());
            let max = relay.g_max_seq;
            let Some((seq, p)) = relay.open(&mut buf[..n]) else { continue };
            if let Some(c) = copy {
                relay.forward(&c);
            }
            // (cambia de dónde llega el vídeo: se empieza de cero con un keyframe)
            if from_link && relay.arrived() {
                info!("reenvío: el vídeo llega ahora por el otro invitado");
                reasm.restart();
            }
            if seq > max {
                if max > 0 {
                    let gap = (seq - max - 1).min(10_000) as u32;
                    fb_lost += gap;
                    fb_burst = fb_burst.max(gap.min(u16::MAX as u32) as u16);
                    sec_lost += gap as u64;
                }
                relay.g_max_seq = seq;
            } else {
                // (llega tarde, no se había perdido)
                fb_lost = fb_lost.saturating_sub(1);
                sec_lost = sec_lost.saturating_sub(1);
            }
            (kind::VIDEO, p)
        } else {
            let Some((k, payload)) = rx.open(&mut buf[..n]) else { continue };
            net_log(k, n, payload);
            // (prueba: pérdidas provocadas en el detalle; cuentan como pérdidas de la red)
            if k == kind::VIDEO && loss_sim.as_mut().is_some_and(|l| l.drop_packet()) {
                continue;
            }
            if k == kind::SKEL && skel_loss.as_mut().is_some_and(|l| l.drop_packet()) {
                continue;
            }
            // Pérdidas: huecos en la secuencia del host (cada paquete lleva la suya).
            let seq = rx.last_seq;
            if seq > max_seq {
                if max_seq > 0 {
                    let gap = (seq - max_seq - 1).min(10_000) as u32;
                    fb_lost += gap;
                    fb_burst = fb_burst.max(gap.min(u16::MAX as u32) as u16);
                    sec_lost += gap as u64;
                }
                max_seq = seq;
            } else {
                // (llega tarde, no se había perdido)
                fb_lost = fb_lost.saturating_sub(1);
                sec_lost = sec_lost.saturating_sub(1);
            }
            // (con el vídeo llegando por otro invitado, el directo que aún quede se ignora)
            if k == kind::VIDEO && relay.via_link() {
                continue;
            }
            (k, payload)
        };
        fb_recv += 1;
        sec_recv += 1;
        fb_bytes = fb_bytes.saturating_add(n as u32);
        stats.bytes.fetch_add(n as u64, Ordering::Relaxed);
        stats.last_rx_us.store(win::now_us(), Ordering::Relaxed);
        match k {
            kind::CONFIG => {
                let cfg: Config = serde_json::from_slice(payload)?;
                if cfg.version != net::PROTO_VERSION {
                    let mut cur = stats.host_error.lock().unwrap();
                    if cur.is_none() {
                        error!("{} (PC2 v{}, este PC v{})", net::VERSION_MISMATCH, cfg.version, net::PROTO_VERSION);
                        *cur = Some(net::VERSION_MISMATCH.into());
                    }
                    continue;
                }
                // Solo un cambio de códec o de codificador obliga a recrear el decodificador; un cambio
                // de resolución lo resuelve el propio flujo (el nuevo keyframe trae los parámetros).
                let same_stream = configured.as_ref().is_some_and(|c| c.codec == cfg.codec && c.encoder == cfg.encoder);
                if configured.is_none() {
                    // el ratón del PC2 se ajusta como el de este PC (velocidad y aceleración)
                    if let Some(m) = crate::win::mouse::get() {
                        let mut o = Vec::new();
                        tx.lock().unwrap().seal(kind::MOUSECFG, &m, &mut o);
                        let _ = sock.send(&o);
                    }
                }
                if configured.as_ref() != Some(&cfg) {
                    info!("configuración: {} ({}) {}x{} {} fps {} kbps", cfg.codec, cfg.encoder, cfg.width, cfg.height, cfg.fps, cfg.bitrate_kbps);
                    *stats.config.lock().unwrap() = Some(cfg.clone());
                    crate::win::clip::configure(&cfg.codec, (cfg.width, cfg.height));
                    if !same_stream {
                        reasm = Reassembler::default();
                        let _ = render.send(RenderMsg::Config(cfg.clone()));
                    }
                    reasm.rfi = cfg.rfi;
                    configured = Some(cfg);
                }
            }
            kind::VIDEO if configured.is_some() => match {
                delay.on_video(net::mono_us(), payload);
                let r = reasm.push(payload);
                // (diagnóstico: cuánto dura cada espera tras una pérdida)
                match (reasm.waiting_key(), recov_since) {
                    (true, None) => recov_since = Some(std::time::Instant::now()),
                    (false, Some(t)) => {
                        diag(&RECOV[0]);
                        RECOV[1].fetch_max(t.elapsed().as_millis() as u64, Ordering::Relaxed);
                        recov_since = None;
                    }
                    _ => {}
                }
                r
            } {
                Reassembled::Frame => {
                    stats.fec_recovered.store(reasm.fec_recovered, Ordering::Relaxed);
                    while let Some(f) = reasm.ready.pop_front() {
                        stats.enc_sum.fetch_add(f.encode_us as u64, Ordering::Relaxed);
                        if crate::win::clip::push_video(f.key, &f.data) {
                            tx.lock().unwrap().seal(kind::IDR_REQ, &[], &mut out);
                            let _ = sock.send(&out);
                        }
                        let _ = render.send(RenderMsg::Frame(f));
                    }
                }
                Reassembled::Loss => {
                    stats.lost.store(reasm.frames_lost, Ordering::Relaxed);
                    ask_recovery(&mut recovery, &mut reasm, &tx, &sock, &mut out);
                }
                Reassembled::Nothing => {}
            },
            kind::SKEL if configured.as_ref().is_some_and(|c| c.skel_kbps > 0) => {
                for f in skel_rx.push(payload) {
                    diag(&SKEL_DIAG[0]);
                    match skel_chain.push(f.id, f.key, net::mono_us()) {
                        crate::esqueleto::Step::Decode => {
                            let _ = render.send(RenderMsg::Skel(f));
                        }
                        crate::esqueleto::Step::Skip { ask } => {
                            diag(&SKEL_DIAG[1]);
                            if ask {
                                tx.lock().unwrap().seal(kind::SKEL_KEY, &[], &mut out);
                                let _ = sock.send(&out);
                            }
                        }
                    }
                }
            }
            kind::TILE | kind::TILE_STATE if ASKED_TILES.load(Ordering::Relaxed) => {
                if let Some((u, ack)) = tiles.push(k, payload, net::mono_us()) {
                    let _ = render.send(RenderMsg::Tiles(u));
                    tx.lock().unwrap().seal(kind::TILE_ACK, &ack, &mut out);
                    let _ = sock.send(&out);
                }
            }
            kind::RELAY => {
                if relay.on_msg(payload, &tx, &sock) {
                    reasm.restart();
                }
            }
            kind::PONG if payload.len() >= 16 => {
                let t_cli = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                let t_host = u64::from_le_bytes(payload[8..16].try_into().unwrap());
                let now = win::now_us();
                let rtt = now.saturating_sub(t_cli);
                stats.rtt_us.store(rtt, Ordering::Relaxed);
                // El desfase de relojes se estima con la muestra de menor RTT (la más fiable).
                if rtt <= best_rtt || best_rtt_at.elapsed() > Duration::from_secs(10) {
                    best_rtt = rtt;
                    best_rtt_at = Instant::now();
                    let offset = t_host as i64 - (t_cli + rtt / 2) as i64;
                    stats.offset_us.store(offset, Ordering::Relaxed);
                }
            }
            kind::AUDIO => {
                crate::win::clip::push_audio(payload);
                player.push(payload)
            }
            kind::LIBRARY => {
                lib.on_library(payload);
                if let Some(sh) = &shared {
                    sh.lock().unwrap().games = lib.games.clone();
                }
            }
            kind::ROOM | kind::ROOM_PART => {
                let whole = if k == kind::ROOM_PART {
                    match room_asm.push(payload) {
                        Some(crate::library::Blob::Done(_, d)) => Some(d),
                        _ => None,
                    }
                } else {
                    Some(payload.to_vec())
                };
                if let Some(v) = whole.and_then(|d| serde_json::from_slice::<crate::room::RoomView>(&d).ok()) {
                    orders.acks = v.orders;
                    PADS_LOCKED.store(v.pads_locked, Ordering::SeqCst);
                    *ROOM_LAST.lock().unwrap() = Some(v.clone());
                    let (full, short) = badge_for(&v);
                    {
                        let mut b = BADGE.lock().unwrap();
                        if b.0 != full {
                            *b = (full, short, Some(Instant::now()));
                        }
                    }
                    if let Some(sh) = &shared {
                        sh.lock().unwrap().room = Some(v);
                    }
                }
            }
            kind::ROOM_ASK => {
                if let (Some(sh), Ok(v)) = (&shared, serde_json::from_slice::<serde_json::Value>(payload)) {
                    let id = v["id"].as_u64().unwrap_or(0) as u32;
                    let (user, device) = (v["user"].as_str().unwrap_or(""), v["device"].as_str().unwrap_or(""));
                    let label = if user.is_empty() || user == device { device.to_string() } else { format!("{user} · {device}") };
                    let mut g = sh.lock().unwrap();
                    if !g.join_asks.iter().any(|(i, _, _)| *i == id) {
                        info!("«{label}» pide unirse a la partida");
                        // (el aviso de Windows con botones lo pone la ventana de Puente)
                        g.join_asks.push((id, label, Instant::now()));
                    }
                }
            }
            kind::CHAT => {
                if let (Some(sh), Ok(v)) = (&shared, serde_json::from_slice::<serde_json::Value>(payload)) {
                    let seq = v["seq"].as_u64().unwrap_or(0);
                    let mut g = sh.lock().unwrap();
                    if !g.chat.iter().any(|(n, _, _)| *n == seq) {
                        g.chat.push((seq, v["from"].as_str().unwrap_or("").to_string(), v["text"].as_str().unwrap_or("").to_string()));
                        let mut hc = HUD_CHAT.lock().unwrap();
                        hc.push_back((format!("{}: {}", v["from"].as_str().unwrap_or(""), v["text"].as_str().unwrap_or("")), Instant::now()));
                        while hc.len() > 6 {
                            hc.pop_front();
                        }
                        g.chat.sort_by_key(|c| c.0);
                        if g.chat.len() > 100 {
                            g.chat.remove(0);
                        }
                        g.chat_unread += 1;
                    }
                }
            }
            kind::VOICE if payload.len() > 4 => {
                let from = u32::from_le_bytes(payload[0..4].try_into().unwrap());
                let muted = shared.as_ref().is_some_and(|sh| {
                    let mut g = sh.lock().unwrap();
                    g.speaking.insert(from, Instant::now());
                    *g.voice_rx.entry(from).or_default() += 1;
                    g.muted_local.contains(&from)
                });
                if !muted && (voices.len() < 16 || voices.contains_key(&from)) {
                    voices.entry(from).or_insert_with(|| crate::win::audio::Player::spawn(crate::win::audio::Target::Speakers)).push(&payload[4..]);
                }
            }
            kind::INVITE => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(payload) {
                    match v["kind"].as_str() {
                        // el PC2 dio la invitación: se la mando a mi amigo por mi usuario
                        Some("invite") => {
                            let to = v["to"].as_str().unwrap_or("").to_string();
                            let join = v["join"].as_str().unwrap_or("");
                            if !invite_ok(&inviting, &to, join, &peer_key) {
                                warn!("el otro PC manda una invitación que no he pedido: no se envía");
                                continue;
                            }
                            crate::account::send(puente_proto::AccReq::Invite { to, token: v["token"].as_str().unwrap_or("").into(), json: v["join"].as_str().unwrap_or("").into() });
                        }
                        Some("code") => {
                            if let Some(sh) = &shared {
                                let pw = if v["password"].as_bool() == Some(true) { " · con contraseña" } else { "" };
                                sh.lock().unwrap().room_code = Some(format!("{} ({} min · {} personas{pw})", v["code"].as_str().unwrap_or(""), v["minutes"], v["uses"]));
                            }
                        }
                        _ => {}
                    }
                }
            }
            kind::NOTICE => {
                if let Some(sh) = &shared {
                    sh.lock().unwrap().notice = Some((String::from_utf8_lossy(payload).into_owned(), Instant::now()));
                }
            }
            kind::HOSTINFO => {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(payload) {
                    // El otro PC está bloqueado / sin sesión: se ve la biblioteca (al abrir un juego se
                    // desbloquea solo) y su pantalla de inicio con «Ver el escritorio».
                    if let Some(sh) = &shared {
                        let mut g = sh.lock().unwrap();
                        g.locked = v["login"].as_bool() == Some(true);
                        g.vigia = v["vigia"].as_bool() == Some(true);
                        g.monitors = v["monitors"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                    }
                    let macs: Vec<String> = v["macs"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
                    if let Ok(st) = crate::store::Store::open() {
                        let mut hs = st.hosts().unwrap_or_default();
                        if let Some(h) = hs.iter_mut().find(|h| h.noise_public == peer_key && h.macs != macs) {
                            h.macs = macs;
                            let _ = st.save_hosts(&hs);
                        }
                    }
                }
            }
            kind::CLIPBOARD if shared.as_ref().is_some_and(|sh| sh.lock().unwrap().clipboard) => {
                if let Some(t) = clip.recv(payload) {
                    clip_state.receive(t, win::clipboard::seq, win::clipboard::set_text);
                }
            }
            kind::ORDER_ACK => orders.ack(payload),
            kind::FILE_ACK if payload.len() >= 8 => {
                files.ack(payload);
            }
            kind::PROFILE => match profile_asm.push(payload) {
                Some(crate::library::Blob::Done(name, png)) => crate::profile::store_peer_profile(&peer_key, &name, Some(&png), true),
                Some(crate::library::Blob::Missing(name)) => crate::profile::store_peer_profile(&peer_key, &name, None, true),
                None => {}
            },
            kind::COVER => {
                if let (Some(sh), Some(b)) = (&shared, covers.asm.push(payload)) {
                    covers.done(b, sh);
                }
            }
            kind::GAME_STATUS => {
                lib.on_status(payload);
                if let Some(sh) = &shared {
                    sh.lock().unwrap().status = lib.status.clone();
                }
                let st = &lib.status;
                if st.state == "jugando" {
                    set_current_game(&st.name);
                }
                // (Discord: «jugando a …» mientras dure)
                crate::win::discord::set_remote(if matches!(st.state.as_str(), "abriendo" | "jugando") { &st.name } else { "" });
                // Abriéndose (lanzador, inicio de sesión…): pantalla «abriendo…» en vez de negro;
                // quien tiene el teclado sí ve el lanzador (por si hay que iniciar sesión).
                let keyboard = ROOM_LAST.lock().unwrap().as_ref().and_then(|r| r.me().map(|m| m.keyboard)).unwrap_or(true);
                let opening = st.state == "abriendo" && !keyboard;
                if opening != OPENING.swap(opening, Ordering::SeqCst) && opening {
                    FIRST_SHOWN.store(false, Ordering::SeqCst);
                    *LOAD_T0.lock().unwrap() = Some(Instant::now());
                    let h = STREAM_HWND.load(Ordering::SeqCst);
                    if h != 0 {
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_LOADING, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                *GAME_LINE.lock().unwrap() = match st.state.as_str() {
                    "abriendo" | "jugando" | "cerrando" => format!("{}: {}", st.state, st.name),
                    _ => String::new(),
                };
            }
            kind::RUMBLE if payload.len() >= 3 => {
                let k = VIBRA.load(Ordering::Relaxed) as u32;
                let sc = |v: u8| (v as u32 * k / 3) as u8;
                let _ = rumble_tx.send([payload[0], sc(payload[1]), sc(payload[2])]);
            }
            kind::ERROR => {
                let msg: String = String::from_utf8_lossy(payload).chars().filter(|c| !c.is_control()).take(600).collect();
                let mut cur = stats.host_error.lock().unwrap();
                if cur.as_deref() != Some(msg.as_str()) && error_lines < 100 {
                    error_lines += 1;
                    error!("error en el host: {msg}");
                    *cur = Some(msg);
                }
            }
            kind::BYE => {
                warn!("el host cerró la sesión");
                configured = None;
                // Con la ventana de Puente: terminar y contar por qué (horario, límite…).
                if let Some(sh) = &shared {
                    let mut g = sh.lock().unwrap();
                    if matches!(payload.first(), Some(&1 | &2)) && !g.lost {
                        info!("el otro PC pide volver a conectar (relevo)");
                    }
                    if payload.first() == Some(&2) {
                        // su vigía da paso al Puente del usuario, que se está abriendo
                        g.lost = true;
                        g.handover = true;
                        g.error = Some("abriendo Bridge;Gate en el otro PC".into());
                    } else if payload.first() == Some(&1) {
                        // el otro PC pide volver a conectar (p. ej. se ha bloqueado: atiende su servicio)
                        g.lost = true;
                        g.error = Some("el otro PC ha cambiado de pantalla; reconectando".into());
                    } else {
                        g.error = Some(stats.host_error.lock().unwrap().clone().unwrap_or_else(|| "el otro PC cerró la conexión".into()));
                        g.host_ended = true;
                    }
                    g.quit = true;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Envía un archivo al PC2 en su propio hilo (trozos con confirmación: no se pierde nada).

/// Pide las carátulas que faltan (de una en una) y las guarda en caché en disco.
#[derive(Default)]
struct CoverFetcher {
    asm: crate::library::BlobAssembler,
    /// (id, desde cuándo, intentos)
    current: Option<(String, Instant, u32)>,
    failed: HashSet<String>,
    /// Pedidas alguna vez: las demás no se guardan.
    asked: HashSet<String>,
}

fn cover_cache(id: &str) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from)?;
    let h = data_encoding::HEXLOWER.encode(&Sha256::digest(id.as_bytes())[..8]);
    // (caratulas3: con el catálogo nuevo se vuelven a pedir)
    Some(base.join("Puente").join("caratulas3").join(format!("{h}.img")))
}

impl CoverFetcher {
    fn next_request(&mut self, games: &[crate::library::Game], sh: &crate::library::Shared, now: Instant) -> Option<String> {
        if let Some((id, t, tries)) = &mut self.current {
            if now - *t < Duration::from_secs(2) {
                return None;
            }
            if *tries >= 3 {
                self.failed.insert(id.clone());
                sh.lock().unwrap().covers.insert(id.clone(), None);
                self.current = None;
            } else {
                *t = now;
                *tries += 1;
                return Some(id.clone());
            }
        }
        let mut g = sh.lock().unwrap();
        for game in games {
            if g.covers.contains_key(&game.id) || self.failed.contains(&game.id) {
                continue;
            }
            // ¿En caché?
            // (caché de un día: si en el PC2 cambian la carátula, se acaba viendo)
            let fresh = |p: &std::path::PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(86_400));
            if let Some(data) = cover_cache(&game.id).filter(fresh).and_then(|p| std::fs::read(p).ok()) {
                g.covers.insert(game.id.clone(), Some(data));
                continue;
            }
            self.current = Some((game.id.clone(), now, 1));
            self.asked.insert(game.id.clone());
            return Some(game.id.clone());
        }
        None
    }

    fn done(&mut self, b: crate::library::Blob, sh: &crate::library::Shared) {
        let (id, data) = match b {
            crate::library::Blob::Done(id, d) => (id, Some(d)),
            crate::library::Blob::Missing(id) => (id, None),
        };
        if !self.asked.contains(&id) {
            return;
        }
        if let (Some(d), Some(p)) = (&data, cover_cache(&id)) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, d);
        }
        if self.current.as_ref().is_some_and(|c| c.0 == id) {
            self.current = None;
        }
        sh.lock().unwrap().covers.insert(id, data);
    }
}

/// No se puede enseñar la imagen (sin decodificador, o la gráfica se ha reiniciado): volver a
/// conectar lo crea todo de nuevo. Una vez por minuto, para no hacerlo en bucle.
fn picture_lost() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap();
    if g.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
        *g = Some(Instant::now());
        warn!("no se puede pintar la imagen: se vuelve a conectar");
        RECONNECT_REQ.store(true, Ordering::SeqCst);
    }
}

fn note_invite(rc: &crate::room::RoomCmd, inviting: &mut Vec<(String, Instant)>) {
    if let crate::room::RoomCmd::Invite { to, .. } = rc {
        inviting.retain(|(_, t)| t.elapsed() < INVITE_WAIT);
        inviting.push((to.to_lowercase(), Instant::now()));
    }
}

/// Lo que tarda como mucho el PC2 en contestar con la invitación pedida.
const INVITE_WAIT: Duration = Duration::from_secs(30);

/// ¿Se manda esta invitación a mi amigo? Solo si la acabo de pedir y es para entrar en el PC al que
/// estoy conectado.
fn invite_ok(inviting: &[(String, Instant)], to: &str, join: &str, peer_key: &str) -> bool {
    let asked = inviting.iter().any(|(n, t)| *n == to.to_lowercase() && t.elapsed() < INVITE_WAIT);
    asked && serde_json::from_str::<crate::account::JoinInfo>(join).is_ok_and(|j| j.noise == peer_key)
}

/// Tras perder vídeo: pide al host recuperar sin keyframe (RFI) o un keyframe, sin saturar.
fn ask_recovery(rec: &mut net::Recovery, reasm: &mut Reassembler, tx: &Mutex<Crypto>, sock: &Transport, out: &mut Vec<u8>) {
    match rec.poll(reasm, net::mono_us() / 1000) {
        net::Ask::Rfi(first, attempt) => {
            diag(&RECOV[2]);
            let mut p = first.to_le_bytes().to_vec();
            p.push(attempt);
            tx.lock().unwrap().seal(kind::RFI_REQ, &p, out);
            let _ = sock.send(out);
        }
        net::Ask::Idr => {
            diag(&RECOV[3]);
            tx.lock().unwrap().seal(kind::IDR_REQ, &[], out);
            let _ = sock.send(out);
        }
        net::Ask::Nothing => {}
    }
}

enum AnyRenderer {
    Gpu(Renderer),
    Gdi(win::render::GdiRenderer),
}

impl AnyRenderer {
    fn reset_decoder_views(&mut self) {
        if let Self::Gpu(r) = self {
            r.reset_decoder_views();
        }
    }

    fn render(&mut self, f: &ffmpeg_sys_next::AVFrame) -> Result<()> {
        match self {
            Self::Gpu(r) => r.render(f),
            Self::Gdi(r) => r.render(f),
        }
    }

    fn ready(&mut self) -> bool {
        match self {
            Self::Gpu(r) => r.ready(),
            Self::Gdi(_) => true,
        }
    }

    fn render_skel(&mut self, f: &ffmpeg_sys_next::AVFrame, cap: u64) -> Result<()> {
        match self {
            Self::Gpu(r) => r.render_skel_at(f, cap),
            Self::Gdi(r) => r.render(f),
        }
    }

    fn render_detail(&mut self, f: &ffmpeg_sys_next::AVFrame, cap: u64) -> Result<()> {
        match self {
            Self::Gpu(r) => r.render_detail(f, cap),
            Self::Gdi(r) => r.render(f),
        }
    }
}

/// Que Windows no ralentice Puente aunque su ventana no tenga el foco («modo eficiencia» de los
/// portátiles): con ella detrás, la pantalla dejaba de aceptar imágenes ~460 ms cada pocos segundos.
fn no_throttling() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };
    let st = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        StateMask: 0,
    };
    let r = unsafe { SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &st as *const _ as *const _, std::mem::size_of_val(&st) as u32) };
    if let Err(e) = r {
        warn!("no se pudo quitar el modo eficiencia: {e:#}");
    }
}

/// Copia propia de una imagen decodificada (el decodificador reutiliza la suya en la siguiente).
struct OwnedFrame(*mut ffmpeg_sys_next::AVFrame);

impl OwnedFrame {
    fn clone_of(f: &ffmpeg_sys_next::AVFrame) -> Option<Self> {
        let p = unsafe { ffmpeg_sys_next::av_frame_clone(f) };
        (!p.is_null()).then_some(Self(p))
    }

    fn get(&self) -> &ffmpeg_sys_next::AVFrame {
        unsafe { &*self.0 }
    }
}

impl Drop for OwnedFrame {
    fn drop(&mut self) {
        unsafe { ffmpeg_sys_next::av_frame_free(&mut self.0) }
    }
}

/// Última imagen pintada (para `Awake`).
static SHOWN_US: AtomicU64 = AtomicU64::new(0);

/// Tras pintar una imagen (detalle o esqueleto) de la captura `capture_us`: latencia, medidas y tirones.
fn presented(stats: &Stats, capture_us: u64, tr: u64) {
    SHOWN_US.store(win::now_us(), Ordering::Relaxed);
    FIRST_SHOWN.store(true, Ordering::SeqCst);
    RENDER_MAX_US.fetch_max((win::now_us() - tr).max(0) as u64, Ordering::Relaxed);
    let offset = stats.offset_us.load(Ordering::Relaxed);
    let e2e = win::now_us() as i64 + offset - capture_us as i64;
    if (0..2_000_000).contains(&e2e) {
        stats.e2e_sum.fetch_add(e2e as u64, Ordering::Relaxed);
        stats.e2e_n.fetch_add(1, Ordering::Relaxed);
    }
    stats.presented.fetch_add(1, Ordering::Relaxed);
    if MEASURING.load(Ordering::Relaxed) {
        if let Some(m) = MEASURE.lock().unwrap().as_mut() {
            m.frame(win::now_us(), Some(e2e));
        }
    }
    // (huecos entre imágenes: los tirones que se notan)
    let now = win::now_us();
    let prev = LAST_PRESENT_US.swap(now, Ordering::Relaxed);
    if prev > 0 {
        let gap = now.saturating_sub(prev);
        static GAPS: Mutex<crate::registro::Gaps> = Mutex::new(crate::registro::Gaps::new());
        let real = GAPS.lock().unwrap().real(gap);
        if real {
            MAX_GAP_US.fetch_max(gap, Ordering::Relaxed);
        }
        if real && gap > 100_000 {
            FREEZES.fetch_add(1, Ordering::Relaxed);
            // (los que se notan de verdad, uno a uno y con su hora; como mucho uno cada 2 s)
            static SAID_US: AtomicU64 = AtomicU64::new(0);
            if gap > 250_000 && now.saturating_sub(SAID_US.load(Ordering::Relaxed)) > 2_000_000 {
                SAID_US.store(now, Ordering::Relaxed);
                info!("tirón: {} ms sin imagen nueva (hueco máx al llegar por la red en estos segundos: {} ms · pintar máx {:.1} ms)", gap / 1000, ARR_GAP_US.load(Ordering::Relaxed) / 1000, RENDER_MAX_US.load(Ordering::Relaxed) as f64 / 1000.0);
            }
        }
    }
}

/// Mientras se ve el vídeo, que Windows no apague ni atenúe la pantalla ni se duerma: jugando solo con
/// el mando no hay teclas ni ratón y, a los 3 min, saltaba el ahorro y cada pintado se quedaba parado
/// ~0,5 s en la gráfica. (El permiso es del hilo: al acabar la sesión se va solo.)
#[derive(Default)]
struct Awake {
    on: bool,
    checked_us: u64,
}

impl Awake {
    fn tick(&mut self, hwnd: HWND, last_present_us: u64) {
        use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};
        let now = win::now_us();
        if now.saturating_sub(self.checked_us) < 2_000_000 {
            return;
        }
        self.checked_us = now;
        let seen = unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() };
        let want = seen && last_present_us > 0 && now.saturating_sub(last_present_us) < 30_000_000;
        if want != self.on {
            unsafe { SetThreadExecutionState(if want { ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
            info!("pantalla siempre encendida mientras se ve el vídeo: {}", if want { "sí" } else { "no" });
            self.on = want;
        }
    }
}

fn render_loop(hwnd: HWND, rx: mpsc::Receiver<RenderMsg>, stats: Arc<Stats>, running: Arc<AtomicBool>) -> Result<()> {
    no_throttling();
    let (device, ctx) = win::create_device(None)?;
    // Sin decodificación por GPU (no hay o no deja): CPU + GDI, más lento pero funciona.
    let hw = match HwDevice::new(&device) {
        Ok(h) => Some(h),
        Err(e) => {
            warn!("sin decodificación por GPU ({e:#})");
            None
        }
    };
    let mut renderer = match hw.as_ref().map(|_| Renderer::new(&device, &ctx, hwnd)) {
        Some(Ok(r)) => AnyRenderer::Gpu(r),
        Some(Err(e)) => {
            warn!("presentación por GPU no disponible ({e:#})");
            AnyRenderer::Gdi(win::render::GdiRenderer::new(hwnd))
        }
        None => AnyRenderer::Gdi(win::render::GdiRenderer::new(hwnd)),
    };
    let hw = if matches!(renderer, AnyRenderer::Gdi(_)) { None } else { hw };
    let mut decoder: Option<Decoder> = None;
    // Esqueleto (prototipo): su decodificador (CPU), la última imagen y cuándo pintarla.
    let mut skel_dec: Option<Decoder> = None;
    let asked_h = ASKED_H.load(Ordering::Relaxed);
    let mut skel_img: Option<(u64, OwnedFrame)> = None;
    let mut presenter = crate::esqueleto::Presenter::default();
    // Imagen esperando a que Windows pueda cogerla (sin bloquearse en Present): (detalle o esqueleto, captura)
    let mut waiting: Option<(Option<OwnedFrame>, u64)> = None;
    // Colchón adaptable (prueba, `PUENTE_COLCHON=1`): imágenes esperando su hora (cuándo, imagen, captura)
    let mut smoother = crate::esqueleto::Smoother::default();
    let mut held: std::collections::VecDeque<(u64, OwnedFrame, u64)> = Default::default();
    let mut painted_cap = 0u64;
    // Imágenes adivinadas (prototipo, C): cuándo se pintó la última de verdad, si era detalle, el
    // intervalo normal entre capturas y cuántas se han adivinado desde entonces.
    let (mut real_us, mut real_detail, mut guesses) = (0u64, false, 0u32);
    let (mut iv_us, mut prev_cap) = (33_000u64, 0u64);

    let mut awake = Awake::default();
    // Fallos seguidos al decodificar o pintar: el último aviso, y desde cuándo no sale ninguna.
    let (mut bad_at, mut bad_since): (Option<Instant>, Option<Instant>) = (None, None);
    while running.load(Ordering::Relaxed) {
        awake.tick(hwnd, SHOWN_US.load(Ordering::Relaxed));
        if bad_since.is_some_and(|t| t.elapsed() > Duration::from_secs(4)) {
            // (p. ej. Windows ha reiniciado la gráfica: lo de antes ya no sirve, hay que empezar de nuevo)
            bad_since = None;
            picture_lost();
        }
        let now = win::now_us().max(0) as u64;
        let guess_on = GUESS.load(Ordering::Relaxed) && skel_dec.is_some() && !SKEL_OFF.load(Ordering::Relaxed) && real_detail && guesses < 3;
        let guess_at = guess_on.then(|| real_us + iv_us * (guesses as u64 + 1) + iv_us / 2);
        let deadline = [presenter.deadline(), held.front().map(|h| h.0), guess_at].into_iter().flatten().min();
        let wait = if waiting.is_some() { 2_000 } else { deadline.map_or(100_000, |d| d.saturating_sub(now).clamp(500, 100_000)) };
        let mut msgs = match rx.recv_timeout(Duration::from_micros(wait)) {
            Ok(m) => vec![m],
            Err(mpsc::RecvTimeoutError::Timeout) => Vec::new(),
            Err(_) => break,
        };
        msgs.extend(rx.try_iter());
        let last_frame = msgs.iter().rposition(|m| matches!(m, RenderMsg::Frame(_)));
        // (llegadas: el hueco entre imágenes que llegan completas, antes de decodificar; y las que
        // se saltan porque la pantalla va por detrás)
        {
            let n = msgs.iter().filter(|m| matches!(m, RenderMsg::Frame(_))).count() as u64;
            if n > 0 {
                let now = win::now_us() as u64;
                let prev = ARR_LAST_US.swap(now, Ordering::Relaxed);
                if prev > 0 {
                    ARR_GAP_US.fetch_max(now.saturating_sub(prev), Ordering::Relaxed);
                }
                SKIPPED.fetch_add(n - 1, Ordering::Relaxed);
            }
        }
        for (i, m) in msgs.into_iter().enumerate() {
            match m {
                RenderMsg::Config(cfg) => {
                    renderer.reset_decoder_views();
                    drop(decoder.take()); // liberar la GPU antes de crear el nuevo
                    decoder = Some(Decoder::new(hw.as_ref(), &cfg.codec)?);
                    skel_dec = None;
                    skel_img = None;
                    if ASKED_SHARP.load(Ordering::Relaxed)
                        && let AnyRenderer::Gpu(r) = &mut renderer
                    {
                        r.fps = cfg.fps;
                        r.enable_nitidez(asked_h);
                    }
                    if cfg.skel_kbps > 0 {
                        // (con la gráfica, como el detalle; si no, por CPU)
                        match Decoder::new(hw.as_ref(), "h264").or_else(|_| Decoder::new(None, "h264")) {
                            Ok(d) => {
                                info!("esqueleto: {} kbps", cfg.skel_kbps);
                                skel_dec = Some(d);
                                if let AnyRenderer::Gpu(r) = &mut renderer
                                    && !std::env::var("PUENTE_ESQUELETO_ZONAS").is_ok_and(|v| v == "0")
                                {
                                    r.enable_zonas();
                                }
                            }
                            Err(e) => warn!("esqueleto: sin decodificador ({e:#})"),
                        }
                    }
                }
                RenderMsg::Tiles(u) => {
                    if let AnyRenderer::Gpu(r) = &mut renderer {
                        r.tiles(&u);
                    }
                }
                RenderMsg::Skel(f) => {
                    let Some(dec) = skel_dec.as_mut() else { continue };
                    let ts = win::now_us();
                    let r = dec.decode(&f.data);
                    if win::now_us() - ts >= 100_000 {
                        warn!("decodificar el esqueleto: {} ms", (win::now_us() - ts) / 1000);
                    }
                    match r {
                        Ok(Some(frame)) => {
                            diag(&SKEL_DIAG[2]);
                            if let AnyRenderer::Gpu(r) = &mut renderer {
                                r.stash_skel(frame, f.capture_us);
                            }
                            if let Some(own) = OwnedFrame::clone_of(frame) {
                                skel_img = Some((f.capture_us, own));
                                presenter.on_skel(f.capture_us, win::now_us().max(0) as u64);
                                if presenter.deadline().is_some() {
                                    diag(&SKEL_DIAG[4]);
                                }
                            }
                        }
                        Ok(None) => diag(&SKEL_DIAG[3]),
                        Err(e) => warn!("esqueleto: {e:#}"),
                    }
                }
                RenderMsg::Frame(f) => {
                    let Some(dec) = decoder.as_mut() else { continue };
                    let t0 = win::now_us();
                    let out = match dec.decode(&f.data) {
                        Ok(o) => o,
                        Err(e) => {
                            // (lo siguiente se apoya en esta: se pide una entera, como mucho cada segundo)
                            if bad_at.is_none_or(|t: Instant| t.elapsed() > Duration::from_secs(1)) {
                                bad_at = Some(Instant::now());
                                warn!("{e:#}: se pide una imagen completa");
                                FIX_IMAGE.store(true, Ordering::SeqCst);
                            }
                            bad_since.get_or_insert_with(Instant::now);
                            continue;
                        }
                    };
                    let Some(frame) = out else { continue };
                    stats.dec_sum.fetch_add(win::now_us() - t0, Ordering::Relaxed);
                    if win::now_us() - t0 >= 100_000 {
                        warn!("decodificar: {} ms (imagen {}{})", (win::now_us() - t0) / 1000, f.id, if f.key { ", clave" } else { "" });
                    }
                    if prev_cap > 0 && f.capture_us > prev_cap {
                        iv_us = (iv_us * 7 + (f.capture_us - prev_cap).clamp(8_000, 70_000)) / 8;
                    }
                    prev_cap = prev_cap.max(f.capture_us);
                    // Hay que decodificar todos (los P-frames dependen de los anteriores), pero
                    // solo se presenta el último: si nos retrasamos, se salta imagen, no se acumula retraso.
                    // (y no si ya se pintó el esqueleto de una captura más nueva)
                    // (el orden por captura solo con el esqueleto: sin él, todo como siempre)
                    if Some(i) == last_frame && (skel_dec.is_none() || presenter.on_detail(f.capture_us, win::now_us().max(0) as u64)) {
                        stats.hw_decode.store(Decoder::is_hardware(frame), Ordering::Relaxed);
                        if OPENING.load(Ordering::SeqCst) {
                            continue;
                        }
                        if let Some(own) = OwnedFrame::clone_of(frame) {
                            let now = win::now_us().max(0) as u64;
                            let at = if COLCHON.load(Ordering::Relaxed) { smoother.on_arrival(f.capture_us, now) } else { now };
                            COLCHON_US.store(smoother.hold_us, Ordering::Relaxed);
                            if at <= now + 1_000 && held.is_empty() {
                                waiting = Some((Some(own), f.capture_us));
                            } else {
                                // (como mucho 2 esperando: el decodificador tiene pocas imágenes de sobra)
                                if held.len() >= 2 {
                                    let (_, img, c) = held.pop_front().unwrap();
                                    waiting = Some((Some(img), c));
                                }
                                held.push_back((at, own, f.capture_us));
                            }
                        }
                    }
                }
            }
        }
        // imágenes del colchón a las que ya les toca (la más nueva)
        let now = win::now_us().max(0) as u64;
        while held.front().is_some_and(|h| h.0 <= now) {
            let (_, img, c) = held.pop_front().unwrap();
            if c >= painted_cap {
                waiting = Some((Some(img), c));
            }
        }
        // ¿el detalle no ha llegado a tiempo? el esqueleto
        if let Some(cap) = presenter.due(win::now_us().max(0) as u64)
            && let Some((c, img)) = skel_img.as_ref()
            && *c >= cap
            && !OPENING.load(Ordering::SeqCst)
            && !SKEL_OFF.load(Ordering::Relaxed)
        {
            let _ = img;
            diag(&SKEL_DIAG[5]);
            waiting = Some((None, cap));
        }
        // pintar lo último que toca, si Windows puede cogerlo ya (si no, se prueba en 2 ms)
        if waiting.is_some() && !OPENING.load(Ordering::SeqCst) && renderer.ready() {
            let (img, cap) = waiting.take().unwrap();
            let tr = win::now_us();
            match img {
                Some(f) => match renderer.render_detail(f.get(), cap) {
                    Ok(()) => {
                        bad_since = None;
                        painted_cap = painted_cap.max(cap);
                        (real_us, real_detail, guesses) = (win::now_us().max(0) as u64, true, 0);
                        presented(&stats, cap, tr)
                    }
                    Err(e) => {
                        bad_since.get_or_insert_with(Instant::now);
                        if bad_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
                            bad_at = Some(Instant::now());
                            warn!("render: {e:#}");
                        }
                    }
                },
                None => {
                    if let Some((c, img)) = skel_img.as_ref().filter(|(c, _)| *c >= cap) {
                        match renderer.render_skel(img.get(), *c) {
                            Ok(()) => {
                                SKEL_SHOWN.fetch_add(1, Ordering::Relaxed);
                                diag(&SKEL_DIAG[6]);
                                if let AnyRenderer::Gpu(r) = &mut renderer {
                                    SKEL_DIAG[7].fetch_add(r.take_zonas_painted(), Ordering::Relaxed);
                                }
                                if MEASURING.load(Ordering::Relaxed) {
                                    SKEL_MEASURED.fetch_add(1, Ordering::Relaxed);
                                }
                                painted_cap = painted_cap.max(*c);
                                (real_us, real_detail, guesses) = (win::now_us().max(0) as u64, false, 0);
                                presented(&stats, *c, tr);
                            }
                            Err(e) => warn!("render del esqueleto: {e:#}"),
                        }
                    }
                }
            }
        }
        // nada nuevo que pintar y ya toca otra imagen: adivinarla (la última buena, movida)
        if waiting.is_none()
            && held.is_empty()
            && guess_at.is_some()
            // (otra vez con lo de ahora: en esta vuelta se puede haber pintado una de verdad)
            && GUESS.load(Ordering::Relaxed)
            && real_detail
            && guesses < 3
            && !SKEL_OFF.load(Ordering::Relaxed)
            && win::now_us().max(0) as u64 >= real_us + iv_us * (guesses as u64 + 1) + iv_us / 2
            && !OPENING.load(Ordering::SeqCst)
            && let AnyRenderer::Gpu(r) = &mut renderer
            && r.ready()
        {
            guesses += 1;
            let tg = win::now_us();
            // (la que tocaría: tantas imágenes por delante como van adivinadas)
            match r.render_guess(iv_us * guesses as u64) {
                Ok(true) => {
                    GUESS_SHOWN.fetch_add(1, Ordering::Relaxed);
                    if MEASURING.load(Ordering::Relaxed) {
                        GUESS_MEASURED.fetch_add(1, Ordering::Relaxed);
                        // (no cuentan como imagen: los tirones medidos son de lo que llega de verdad)
                        GUESS_MAX_US.fetch_max((win::now_us() - tg).max(0) as u64, Ordering::Relaxed);
                    }
                    LAST_PRESENT_US.store(win::now_us(), Ordering::Relaxed);
                }
                Ok(false) => guesses = 3, // (no se puede: hasta la próxima imagen de verdad)
                Err(e) => warn!("imagen adivinada: {e:#}"),
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- ventana

fn create_window(res: (u32, u32)) -> Result<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None)?;
        let class = w!("PuenteCliente");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // Ventana al 75 % de la pantalla con la proporción del stream.
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let scale = (sw as f64 * 0.75 / res.0 as f64).min(sh as f64 * 0.75 / res.1 as f64);
        let mut r = RECT { left: 0, top: 0, right: (res.0 as f64 * scale) as i32, bottom: (res.1 as f64 * scale) as i32 };
        let _ = AdjustWindowRect(&mut r, WS_OVERLAPPEDWINDOW, false);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("Bridge;Gate — conectando…"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            Some(hinst.into()),
            None,
        )?;
        Ok(hwnd)
    }
}

fn register_raw_input(hwnd: HWND, captured: bool) {
    // Capturado: NOLEGACY → Windows no procesa esas teclas/clics (Alt+F4, Win…) y van al juego.
    // En modo escritorio el ratón conserva los mensajes normales (WM_MOUSEMOVE da la posición absoluta).
    // (INPUTSINK: el teclado llega también sin estar delante, solo para el atajo del overlay: si al
    // cerrarlo Windows no devolvía el foco al vídeo, Ctrl+Mayús+O dejaba de responder)
    let kb = if captured { RIDEV_NOLEGACY | RIDEV_INPUTSINK } else { RIDEV_INPUTSINK };
    let mouse = if captured && !DESKTOP_MODE.load(Ordering::SeqCst) { RIDEV_NOLEGACY } else { RAWINPUTDEVICE_FLAGS(0) };
    let devs = [
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: mouse, hwndTarget: hwnd },
        RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: kb, hwndTarget: hwnd },
    ];
    unsafe {
        if let Err(e) = RegisterRawInputDevices(&devs, std::mem::size_of::<RAWINPUTDEVICE>() as u32) {
            warn!("RegisterRawInputDevices: {e}");
        }
    }
}

fn set_captured(hwnd: HWND, st: &mut InputState, on: bool) {
    if st.captured == on {
        return;
    }
    st.captured = on;
    CAPTURED.store(on, Ordering::SeqCst);
    if !on {
        st.release_all();
    }
    apply_mouse_mode(hwnd);
}

/// Cursor local oculto y encerrado en la ventana solo en modo juego con el control activo.
fn apply_mouse_mode(hwnd: HWND) {
    let captured = CAPTURED.load(Ordering::SeqCst);
    let game = captured && !DESKTOP_MODE.load(Ordering::SeqCst);
    unsafe {
        if game {
            clip_to_window(hwnd);
            while ShowCursor(false) >= 0 {}
        } else {
            let _ = ClipCursor(None);
            while ShowCursor(true) < 0 {}
        }
    }
    register_raw_input(hwnd, captured);
}

/// Posición del ratón (cliente) → coordenadas normalizadas sobre la imagen del vídeo.
fn video_coords(hwnd: HWND, mx: i32, my: i32) -> Option<(u16, u16)> {
    let st = STATS.lock().unwrap().clone()?;
    let cfg = st.config.lock().unwrap().clone()?;
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    let pic = crate::win::vproc::letterbox((cfg.width, cfg.height), (r.right.max(1) as u32, r.bottom.max(1) as u32));
    let fx = ((mx - pic.left) as f64 / (pic.right - pic.left).max(1) as f64).clamp(0.0, 1.0);
    let fy = ((my - pic.top) as f64 / (pic.bottom - pic.top).max(1) as f64).clamp(0.0, 1.0);
    // con zoom solo se ve una parte de la imagen
    let z = crate::win::vproc::zoom_src((cfg.width, cfg.height));
    let fx = (z.left as f64 + fx * (z.right - z.left) as f64) / cfg.width.max(1) as f64;
    let fy = (z.top as f64 + fy * (z.bottom - z.top) as f64) / cfg.height.max(1) as f64;
    Some(((fx.clamp(0.0, 1.0) * 65535.0) as u16, (fy.clamp(0.0, 1.0) * 65535.0) as u16))
}

fn clip_to_window(hwnd: HWND) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let mut tl = POINT { x: r.left, y: r.top };
        let mut br = POINT { x: r.right, y: r.bottom };
        let _ = ClientToScreen(hwnd, &mut tl);
        let _ = ClientToScreen(hwnd, &mut br);
        let _ = ClipCursor(Some(&RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y }));
    }
}

/// Pantalla completa sin bordes (sin cambio de modo de vídeo). No debe llamarse con el Mutex de
/// entradas tomado: SetWindowPos dispara WM_SIZE/WM_MOVE de forma síncrona.
fn toggle_fullscreen(hwnd: HWND) {
    let mut fs = FULLSCREEN.lock().unwrap();
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        match fs.take() {
            None => {
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                let mut placement = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                if GetWindowPlacement(hwnd, &mut placement).is_ok()
                    && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool()
                {
                    SetWindowLongW(hwnd, GWL_STYLE, (style & !WS_OVERLAPPEDWINDOW.0) as i32);
                    let m = mi.rcMonitor;
                    let _ = SetWindowPos(hwnd, Some(HWND_TOP), m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
                    *fs = Some(placement);
                }
            }
            Some(placement) => {
                SetWindowLongW(hwnd, GWL_STYLE, (style | WS_OVERLAPPEDWINDOW.0) as i32);
                let _ = SetWindowPlacement(hwnd, &placement);
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED);
            }
        }
    }
    drop(fs);
    if CAPTURED.load(Ordering::SeqCst) {
        clip_to_window(hwnd);
    }
}

const SC_CTRL: [u16; 2] = [0x1d, 0x11d];
const SC_ALT: [u16; 2] = [0x38, 0x138];
const SC_SHIFT: [u16; 2] = [0x2a, 0x36];
const SC_Z: u16 = 0x2c;
const SC_F: u16 = 0x21;
const SC_Q: u16 = 0x10;
const SC_M: u16 = 0x32;
const SC_S: u16 = 0x1f;
const SC_A: u16 = 0x1e;
const SC_V: u16 = 0x2f;
const SC_N: u16 = 0x31;
const SC_K: u16 = 0x25;
const SC_O: u16 = 0x18;
const SC_P: u16 = 0x19;
const SC_G: u16 = 0x22;
const SC_B: u16 = 0x30;
const SC_I: u16 = 0x17;
const SC_T: u16 = 0x14;
const WM_APP_VIDEO: u32 = WM_APP + 10;
const WM_APP_FOCUS: u32 = WM_APP + 12;
const WM_APP_FULLSCREEN: u32 = WM_APP + 13;
const WM_APP_LOADING: u32 = WM_APP + 19;

/// ¿Está el vídeo a pantalla completa?
pub fn video_fullscreen() -> bool {
    FULLSCREEN.lock().unwrap().is_some()
}

/// Pantalla completa (true) o ventana (false) para el vídeo.
pub fn set_video_fullscreen(on: bool) {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_FULLSCREEN, WPARAM(on as usize), LPARAM(0));
        }
    }
}

/// El PC al que se está conectado tiene su propia calidad (su ficha): manda sobre la general «a mano».
pub static PC_QUALITY_OWN: AtomicBool = AtomicBool::new(false);

/// Ctrl+Mayús+O: abrir/cerrar el menú de Puente (overlay) durante la partida.
static OVERLAY_REQ: AtomicBool = AtomicBool::new(false);
/// ¿Ya se ha pintado la primera imagen? (antes, la ventana enseña la pantalla de carga)
static FIRST_SHOWN: AtomicBool = AtomicBool::new(false);
/// El juego se está abriendo: se enseña «abriendo…» en vez de la imagen (negra o del lanzador).
static OPENING: AtomicBool = AtomicBool::new(false);
static LOAD_T0: Mutex<Option<Instant>> = Mutex::new(None);
/// La O del atajo está pulsada (para no contar la repetición).
static O_DOWN: AtomicBool = AtomicBool::new(false);

/// ¿Ctrl y Mayús pulsadas ahora mismo? (estado real del teclado, no el de esta ventana)
fn mods_ctrl_shift() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
    unsafe { (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 && (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 }
}

/// Avisa a la ventana de Puente (evento con nombre).
pub fn signal_event(name: windows::core::PCWSTR) {
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    unsafe {
        if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, name) {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
}

pub fn take_overlay_request() -> bool {
    OVERLAY_REQ.swap(false, Ordering::SeqCst)
}

/// Zona de la pantalla que ocupa la ventana de vídeo (si se ve y no está minimizada).
pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(h as *mut _);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

/// Zona de dentro de la ventana de vídeo (sin bordes), en coordenadas de pantalla.
pub fn video_client_rect() -> Option<(i32, i32, i32, i32)> {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(h as *mut _);
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let mut tl = windows::Win32::Foundation::POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut tl);
        Some((tl.x, tl.y, r.right - r.left, r.bottom - r.top))
    }
}

/// Monitor donde está la ventana de vídeo: (x, y, ancho, alto) en píxeles.
pub fn video_monitor_rect() -> Option<(i32, i32, i32, i32)> {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return None;
    }
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(HWND(h as *mut _), MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return None;
        }
        let r = mi.rcMonitor;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

/// Volver al juego: la ventana de vídeo al frente y con el control.
/// El vídeo delante ya (desde el hilo de la interfaz, antes de ocultar el overlay).
pub fn focus_video_now() {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            crate::win::inject::nudge_foreground();
            let _ = SetForegroundWindow(HWND(h as *mut _));
        }
    }
}

pub fn focus_video() {
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_FOCUS, WPARAM(0), LPARAM(0));
        }
    }
}
const SC_1: u16 = 0x02; // fila superior: 1..9 = 0x02..0x0A, 0 = 0x0B
const SC_0: u16 = 0x0b;

fn combo_held(st: &InputState) -> bool {
    let any = |set: [u16; 2]| set.iter().any(|k| st.pressed.contains(k));
    any(SC_CTRL) && any(SC_ALT) && any(SC_SHIFT)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let Some(input) = INPUT.get() else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
        match msg {
            WM_INPUT if (wparam.0 & 0xff) == 1 => {
                // (en segundo plano: solo el atajo del overlay)
                handle_raw_input_bg(hwnd, input, lparam);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_INPUT => {
                handle_raw_input(hwnd, input, lparam);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDOWN => {
                let mut st = input.lock().unwrap();
                set_captured(hwnd, &mut st, true);
                LRESULT(0)
            }
            // (al perder el foco, las teclas de atajo pulsadas se olvidan: su «soltar» le llega a otra
            // ventana, p. ej. al overlay, y si no la siguiente pulsación contaba como repetición:
            // había que pulsar dos veces Ctrl+Mayús+O)
            WM_ACTIVATE if (wparam.0 & 0xffff) as u32 == WA_INACTIVE => {
                SWALLOW.lock().unwrap().clear();
                set_captured(hwnd, &mut input.lock().unwrap(), false);
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                SWALLOW.lock().unwrap().clear();
                set_captured(hwnd, &mut input.lock().unwrap(), false);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if CAPTURED.load(Ordering::SeqCst) && DESKTOP_MODE.load(Ordering::SeqCst) {
                    let (mx, my) = ((lparam.0 & 0xffff) as i16 as i32, ((lparam.0 >> 16) & 0xffff) as i16 as i32);
                    if let Some((x, y)) = video_coords(hwnd, mx, my) {
                        input.lock().unwrap().mouse_abs(x, y);
                    }
                }
                LRESULT(0)
            }
            WM_SIZE | WM_MOVE => {
                if CAPTURED.load(Ordering::SeqCst) && !DESKTOP_MODE.load(Ordering::SeqCst) {
                    clip_to_window(hwnd);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SYSKEYDOWN if wparam.0 == VK_RETURN.0 as usize => {
                toggle_fullscreen(hwnd);
                LRESULT(0)
            }
            WM_CHAR if chat_typing() => {
                let c = char::from_u32(wparam.0 as u32).unwrap_or('\0');
                if let Some(t) = CHAT_TYPING.lock().unwrap().as_mut() {
                    if c == '\u{8}' {
                        t.pop();
                    } else if !c.is_control() && t.chars().count() < 300 {
                        t.push(c);
                    }
                }
                update_layers(hwnd);
                LRESULT(0)
            }
            WM_KEYDOWN if wparam.0 == VK_F11.0 as usize => {
                toggle_fullscreen(hwnd);
                LRESULT(0)
            }
            // Sin capturar, Alt solo no debe abrir el menú de sistema ni pitar.
            WM_SYSCHAR => LRESULT(0),
            WM_TIMER if wparam.0 == 2 => {
                // pantalla de carga animada hasta la primera imagen
                if FIRST_SHOWN.load(Ordering::SeqCst) {
                    let _ = KillTimer(Some(hwnd), 2);
                } else {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                update_title(hwnd);
                LRESULT(0)
            }
            // Mostrar/ocultar el vídeo (la sesión lo pide al abrir/cerrar un juego): a pantalla completa.
            WM_APP_VIDEO => {
                if wparam.0 == 1 && test_mode() {
                    // autoprueba: el juego (en este mismo PC) debe seguir al frente para recibir las teclas
                    // (cada PC1 de la prueba en su hueco, a la derecha: si se tapaban entre sí o tapaban
                    // el juego, el clic iba a otra ventana y la foto del vídeo salía tapada)
                    let k = std::env::var("PUENTE_LOG_NAME").ok().and_then(|n| n.strip_suffix(".log").and_then(|n| n.chars().last())).map(|c| (c as i32 - 'a' as i32).clamp(0, 3)).unwrap_or(0);
                    let sw = GetSystemMetrics(SM_CXSCREEN);
                    let sh = GetSystemMetrics(SM_CYSCREEN);
                    // (grabando lo que se pinta: más grande, para poder juzgar cómo se ve)
                    let (w, h) = if std::env::var_os("PUENTE_PRUEBA_GRANDE").is_some() {
                        (sw, sh) // (toda la pantalla: para medir lo que cuesta de verdad en la gráfica)
                    } else if std::env::var_os("PUENTE_PRUEBA_FILM").is_some() {
                        (976, 579)
                    } else {
                        (480, 270)
                    };
                    let _ = SetWindowPos(hwnd, None, (sw - w).max(0), (k * h).min((sh - h).max(0)), w, h, SWP_NOACTIVATE | SWP_NOZORDER);
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    // (prueba: la ventana delante, como al jugar; para ver si los parones de la
                    // pantalla vienen de no tener el foco)
                    if std::env::var("PUENTE_PRUEBA_DELANTE").is_ok_and(|v| v == "1") {
                        use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_MENU};
                        // (Windows solo deja pasar al frente a quien acaba de recibir una tecla)
                        let key = |up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VK_MENU, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } } };
                        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
                        let _ = SetForegroundWindow(hwnd);
                        info!("prueba: ventana del vídeo delante ({})", GetForegroundWindow() == hwnd);
                    }
                } else if wparam.0 == 1 {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    if FULLSCREEN.lock().unwrap().is_none() {
                        toggle_fullscreen(hwnd);
                    }
                    let _ = SetForegroundWindow(hwnd);
                } else {
                    set_captured(hwnd, &mut input.lock().unwrap(), false);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                LRESULT(0)
            }
            WM_APP_LOADING => {
                SetTimer(Some(hwnd), 2, 33, None);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_APP_FULLSCREEN => {
                if (wparam.0 == 1) != FULLSCREEN.lock().unwrap().is_some() {
                    toggle_fullscreen(hwnd);
                }
                LRESULT(0)
            }
            WM_APP_FOCUS => {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                let mut st = input.lock().unwrap();
                // (las teclas que se soltaron con el menú abierto no llegaron aquí)
                st.pressed.clear();
                O_DOWN.store(false, Ordering::SeqCst);
                SWALLOW.lock().unwrap().clear();
                set_captured(hwnd, &mut st, true);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT if !FIRST_SHOWN.load(Ordering::SeqCst) => {
                let t = LOAD_T0.lock().unwrap().map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
                let sub = match (OPENING.load(Ordering::SeqCst), crate::ui::en()) {
                    (true, true) => "THE GAME IS STARTING…",
                    (true, false) => "ABRIENDO EL JUEGO…",
                    (false, true) => "WAITING FOR THE HOST'S PICTURE…",
                    (false, false) => "ESPERANDO LA IMAGEN DEL ANFITRIÓN…",
                };
                win::hud::paint_loading(hwnd, t, sub);
                LRESULT(0)
            }
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Acción de un atajo con un botón del ratón o la rueda (`sc` = MOUSE + n) y los modificadores.
fn mouse_shortcut(sc: u16) -> Option<&'static str> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SHIFT};
    let combo = crate::atajos::Combo { ctrl: key_down(VK_CONTROL.0), alt: key_down(VK_MENU.0), shift: key_down(VK_SHIFT.0), sc };
    crate::atajos::action_for(&SHORTCUTS.lock().unwrap(), combo)
}

/// Teclado con el vídeo en segundo plano: solo cuenta el atajo del overlay, y no si delante hay
/// una ventana de Puente (ahí lo atiende ella; si no, se abriría y cerraría a la vez).
fn handle_raw_input_bg(hwnd: HWND, input: &Mutex<InputState>, lparam: LPARAM) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SHIFT};
    unsafe {
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let got = GetRawInputData(HRAWINPUT(lparam.0 as *mut _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut size, std::mem::size_of::<RAWINPUTHEADER>() as u32);
        if got == u32::MAX || got == 0 || raw.header.dwType != RIM_TYPEKEYBOARD.0 {
            return;
        }
        let k = raw.data.keyboard;
        let flags = k.Flags as u32;
        if k.MakeCode == 0 || k.VKey == 0xff || flags & RI_KEY_E1 != 0 {
            return;
        }
        let sc = k.MakeCode | if flags & RI_KEY_E0 != 0 { 0x100 } else { 0 };
        if flags & RI_KEY_BREAK != 0 {
            SWALLOW.lock().unwrap().remove(&sc);
            return;
        }
        if is_modifier(sc) {
            return;
        }
        let combo = crate::atajos::Combo { ctrl: key_down(VK_CONTROL.0), alt: key_down(VK_MENU.0), shift: key_down(VK_SHIFT.0), sc };
        if crate::atajos::action_for(&SHORTCUTS.lock().unwrap(), combo) != Some("overlay") {
            return;
        }
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if fg == hwnd || pid == std::process::id() {
            return;
        }
        if SWALLOW.lock().unwrap().insert(sc) {
            tracing::info!("overlay: atajo con el vídeo en segundo plano");
            let mut st = input.lock().unwrap();
            run_action(hwnd, &mut st, "overlay");
        }
    }
}

fn handle_raw_input(hwnd: HWND, input: &Mutex<InputState>, lparam: LPARAM) {
    unsafe {
        let mut raw = RAWINPUT::default();
        let mut size = std::mem::size_of::<RAWINPUT>() as u32;
        let got = GetRawInputData(
            HRAWINPUT(lparam.0 as *mut _),
            RID_INPUT,
            Some(&mut raw as *mut _ as *mut _),
            &mut size,
            std::mem::size_of::<RAWINPUTHEADER>() as u32,
        );
        if got == u32::MAX || got == 0 {
            return;
        }
        let mut st = input.lock().unwrap();
        // (sin capturar, el teclado solo cuenta para los atajos: al abrirse un juego la ventana sale
        // delante sin capturar y el primer Ctrl+Mayús+O se perdía: había que pulsarlo dos veces)
        if !st.captured && raw.header.dwType != RIM_TYPEKEYBOARD.0 {
            return;
        }
        if raw.header.dwType == RIM_TYPEMOUSE.0 {
            if INPUT_PAUSED.load(Ordering::SeqCst) {
                return;
            }
            let m = raw.data.mouse;
            // Movimiento absoluto (escritorio remoto, tabletas): no aplica a juegos; se ignora.
            // En modo escritorio el movimiento va por WM_MOUSEMOVE (posición absoluta).
            let desktop = DESKTOP_MODE.load(Ordering::SeqCst);
            if !desktop && m.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 && (m.lLastX != 0 || m.lLastY != 0) {
                st.mouse_move(m.lLastX, m.lLastY);
            }
            let f = m.Anonymous.Anonymous.usButtonFlags as u32;
            let data = m.Anonymous.Anonymous.usButtonData as i16;
            let buttons = [
                (RI_MOUSE_LEFT_BUTTON_DOWN, 0, true),
                (RI_MOUSE_LEFT_BUTTON_UP, 0, false),
                (RI_MOUSE_RIGHT_BUTTON_DOWN, 1, true),
                (RI_MOUSE_RIGHT_BUTTON_UP, 1, false),
                (RI_MOUSE_MIDDLE_BUTTON_DOWN, 2, true),
                (RI_MOUSE_MIDDLE_BUTTON_UP, 2, false),
                (RI_MOUSE_BUTTON_4_DOWN, 3, true),
                (RI_MOUSE_BUTTON_4_UP, 3, false),
                (RI_MOUSE_BUTTON_5_DOWN, 4, true),
                (RI_MOUSE_BUTTON_5_UP, 4, false),
            ];
            // Atajos con botones del ratón (central, 4, 5) o la rueda: no llegan al otro PC.
            let mut shortcut: Option<&'static str> = None;
            for (flag, button, down) in buttons {
                if f & flag != 0 {
                    let sc = crate::controls::MOUSE + button as u16;
                    if button >= 2 {
                        if !down && SWALLOW.lock().unwrap().remove(&sc) {
                            continue;
                        }
                        if down {
                            if let Some(a) = mouse_shortcut(sc) {
                                SWALLOW.lock().unwrap().insert(sc);
                                shortcut = Some(a);
                                continue;
                            }
                        }
                    }
                    st.push(InputEvent::MouseButton { button, down });
                }
            }
            if f & RI_MOUSE_WHEEL != 0 {
                let sc = crate::controls::MOUSE + if data > 0 { crate::controls::WHEEL_UP } else { crate::controls::WHEEL_DOWN };
                match mouse_shortcut(sc) {
                    Some(a) => shortcut = Some(a),
                    None => st.push(InputEvent::Wheel { delta: data }),
                }
            }
            if let Some(action) = shortcut {
                match action {
                    "fullscreen" => {
                        drop(st);
                        toggle_fullscreen(hwnd);
                    }
                    "back_to_puente" => {
                        set_captured(hwnd, &mut st, false);
                        drop(st);
                        let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        signal_event(w!("Local\\PuenteMostrar"));
                    }
                    a => run_action(hwnd, &mut st, a),
                }
                return;
            }
            if f & RI_MOUSE_HWHEEL != 0 {
                st.push(InputEvent::HWheel { delta: data });
            }
        } else if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
            let k = raw.data.keyboard;
            let flags = k.Flags as u32;
            if k.MakeCode == 0 || k.VKey == 0xff || flags & RI_KEY_E1 != 0 {
                return; // teclas falsas / Pausa
            }
            let sc = k.MakeCode | if flags & RI_KEY_E0 != 0 { 0x100 } else { 0 };
            let down = flags & RI_KEY_BREAK == 0;
            // Escribiendo en el chat (Ctrl+Mayús+T): nada llega al juego; Intro manda, Esc cancela.
            if chat_typing() {
                if down && (sc == 0x01 || sc == 0x1C || sc == 0x11C) {
                    let text = CHAT_TYPING.lock().unwrap().take().unwrap_or_default();
                    if sc != 0x01 && !text.trim().is_empty() {
                        CHAT_OUT.lock().unwrap().push(text.trim().chars().take(300).collect());
                    }
                    set_captured(hwnd, &mut st, true);
                }
                return;
            }
            // Atajos (Ajustes › Atajos de teclado): no llegan al otro PC.
            if !down && SWALLOW.lock().unwrap().remove(&sc) {
                return;
            }
            if down && !is_modifier(sc) {
                use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_MENU, VK_SHIFT};
                let combo = crate::atajos::Combo { ctrl: key_down(VK_CONTROL.0), alt: key_down(VK_MENU.0), shift: key_down(VK_SHIFT.0), sc };
                let action = crate::atajos::action_for(&SHORTCUTS.lock().unwrap(), combo);
                if let Some(action) = action {
                    // (la repetición de la tecla mantenida no repite la acción)
                    if SWALLOW.lock().unwrap().insert(sc) {
                        match action {
                            "fullscreen" => {
                                drop(st);
                                toggle_fullscreen(hwnd);
                            }
                            "back_to_puente" => {
                                set_captured(hwnd, &mut st, false);
                                drop(st);
                                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                                signal_event(w!("Local\\PuenteMostrar"));
                            }
                            a => run_action(hwnd, &mut st, a),
                        }
                    }
                    return;
                }
            }
            if !st.captured {
                return;
            }
            // Pausa de entrada: el juego no recibe nada (salvo los atajos, para quitarla)
            if INPUT_PAUSED.load(Ordering::SeqCst) {
                return;
            }
            if down {
                if !st.pressed.insert(sc) {
                    // repetición automática del teclado: el juego ya la genera en el host
                    return;
                }
            } else if !st.pressed.remove(&sc) {
                return;
            }
            st.push(InputEvent::Key { scancode: sc, down });
        }
    }
}

/// Para el registro (cada ~10 s): hueco máximo entre imágenes presentadas y huecos de más de 100 ms.
static LAST_PRESENT_US: AtomicU64 = AtomicU64::new(0);
static ARR_LAST_US: AtomicU64 = AtomicU64::new(0);
static ARR_GAP_US: AtomicU64 = AtomicU64::new(0);
static SKIPPED: AtomicU64 = AtomicU64::new(0);
static RENDER_MAX_US: AtomicU64 = AtomicU64::new(0);
static MAX_GAP_US: AtomicU64 = AtomicU64::new(0);
static FREEZES: AtomicU64 = AtomicU64::new(0);
/// Diagnóstico del esqueleto (cada 10 s al registro): recibidas, saltadas por la cadena,
/// decodificadas, sin salida del decodificador, puestas en espera, vencidas, pintadas.
static SKEL_DIAG: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
/// Recuperaciones del vídeo tras una pérdida: cuántas, la más larga (ms), RFI e IDR pedidos.
static RECOV: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
fn diag(a: &AtomicU64) {
    a.fetch_add(1, Ordering::Relaxed);
}
/// Imágenes del esqueleto pintadas (prototipo).
static SKEL_SHOWN: AtomicU64 = AtomicU64::new(0);
/// Prueba: no pintar el esqueleto aunque llegue (para comparar con y sin en la misma conexión).
static SKEL_OFF: AtomicBool = AtomicBool::new(false);
/// Colchón adaptable (prueba): encendido con `PUENTE_COLCHON=1` o desde la autoprueba.
static COLCHON: std::sync::LazyLock<AtomicBool> = std::sync::LazyLock::new(|| AtomicBool::new(std::env::var("PUENTE_COLCHON").is_ok_and(|v| v == "1")));
/// Colchón actual (µs), para el registro y la medida.
static COLCHON_US: AtomicU64 = AtomicU64::new(0);
/// Esqueletos pintados durante la medida de la prueba.
static SKEL_MEASURED: AtomicU64 = AtomicU64::new(0);
/// Imágenes adivinadas (C): `PUENTE_ESQUELETO_ADIVINAR=0` lo apaga.
static GUESS: std::sync::LazyLock<AtomicBool> = std::sync::LazyLock::new(|| AtomicBool::new(!std::env::var("PUENTE_ESQUELETO_ADIVINAR").is_ok_and(|v| v == "0")));
static GUESS_SHOWN: AtomicU64 = AtomicU64::new(0);
static GUESS_MEASURED: AtomicU64 = AtomicU64::new(0);
/// Lo que más ha tardado en pintarse una adivinada (en la CPU).
pub static GUESS_MAX_US: AtomicU64 = AtomicU64::new(0);

fn update_title(hwnd: HWND) {
    static PREV: Mutex<(u64, u64, u64, u64, u64)> = Mutex::new((0, 0, 0, 0, 0));
    let Some(s) = STATS.lock().unwrap().clone() else { return };
    let presented = s.presented.load(Ordering::Relaxed);
    let bytes = s.bytes.load(Ordering::Relaxed);
    let e2e_sum = s.e2e_sum.load(Ordering::Relaxed);
    let e2e_n = s.e2e_n.load(Ordering::Relaxed);
    let dec_sum = s.dec_sum.load(Ordering::Relaxed);
    let mut p = PREV.lock().unwrap();
    // (conexión nueva: los contadores vuelven a empezar)
    if presented < p.0 || bytes < p.1 || e2e_sum < p.2 || e2e_n < p.3 || dec_sum < p.4 {
        *p = (0, 0, 0, 0, 0);
    }
    let fps = presented - p.0;
    let mbps = (bytes - p.1) as f64 * 8.0 / 1e6;
    let e2e = if e2e_n > p.3 { (e2e_sum - p.2) as f64 / (e2e_n - p.3) as f64 / 1000.0 } else { 0.0 };
    let dec = if fps > 0 { (dec_sum - p.4) as f64 / fps as f64 / 1000.0 } else { 0.0 };
    *p = (presented, bytes, e2e_sum, e2e_n, dec_sum);
    drop(p);

    let silent = win::now_us().saturating_sub(s.last_rx_us.load(Ordering::Relaxed)) > 3_000_000;
    let captured = CAPTURED.load(Ordering::SeqCst);
    let cfg = s.config.lock().unwrap().clone();
    let host_error = s.host_error.lock().unwrap().clone();
    let text = match cfg.clone() {
        None if host_error.is_some() => format!("Bridge;Gate — ERROR EN EL HOST: {} (detalles en puente.log del host)", host_error.clone().unwrap()),
        None => "Bridge;Gate — iniciando el vídeo…".to_string(),
        Some(_) if silent => "Bridge;Gate — sin señal del host…".to_string(),
        Some(c) => format!(
            "Bridge;Gate — {}{}x{} {} · {} fps · {:.1} Mbps · latencia {:.0} ms (red {:.1} · decod {:.1} ms {}) · pérdida {:.1} % · FEC salvó {} · perdidos {} · {} · estirar {} · micro {} · {}",
            { let g = GAME_LINE.lock().unwrap().clone(); if g.is_empty() { g } else { format!("{g} · ") } },
            c.width,
            c.height,
            c.encoder,
            fps,
            mbps,
            e2e,
            s.rtt_us.load(Ordering::Relaxed) as f64 / 2000.0,
            dec,
            if s.hw_decode.load(Ordering::Relaxed) { "GPU" } else { "CPU" },
            s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0,
            s.fec_recovered.load(Ordering::Relaxed),
            s.lost.load(Ordering::Relaxed),
            match VIEW_MONITOR.load(Ordering::Relaxed) {
                net::VIEW_DEFAULT if VIEW_VIRTUAL.load(Ordering::Relaxed) == 1 => "pantalla virtual".to_string(),
                net::VIEW_DEFAULT => "monitor auto".to_string(),
                net::VIEW_ALL => "todos los monitores".to_string(),
                v => format!("monitor {}", v + 1),
            },
            ["auto", "sí", "no"][VIEW_STRETCH.load(Ordering::Relaxed).min(2) as usize],
            if MIC_ON.load(Ordering::Relaxed) { "ON" } else { "off (Ctrl+Alt+Mayús+N)" },
            match (captured, DESKTOP_MODE.load(Ordering::SeqCst)) {
                (false, _) => "clic para controlar",
                (true, false) => "MODO JUEGO · Ctrl+Alt+Mayús+M escritorio · Ctrl+Alt+Mayús+Z soltar",
                (true, true) => "MODO ESCRITORIO · Ctrl+Alt+Mayús+M juego · Ctrl+Alt+Mayús+Z soltar",
            }
        ),
    };
    if cfg.is_some() && !silent {
        let net_ms = s.rtt_us.load(Ordering::Relaxed) as f64 / 2000.0;
        check_conn(s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0, if e2e > 0.0 { e2e } else { net_ms });
    }
    // Estadísticas encima del vídeo
    let hud = STATS_ON.load(Ordering::SeqCst).then(|| match &cfg {
        Some(c) if !silent => {
            let loss = s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0;
            let net_ms = s.rtt_us.load(Ordering::Relaxed) as f64 / 2000.0;
            let lat = if e2e > 0.0 { e2e } else { net_ms };
            let q = QUALITY_LINE.lock().unwrap().clone();
            let mut t = format!(
                "{lat:.0} ms · {fps} fps · {mbps:.1} Mbps · pérdida {loss:.1} %\n{}x{} {} · red {net_ms:.0} ms · decod. {dec:.1} ms",
                c.width,
                c.height,
                c.codec.to_uppercase()
            );
            if !q.is_empty() {
                t.push_str(&format!(" · {q}"));
            }
            (t, win::hud::color_for(lat, loss))
        }
        _ => ("sin señal…".to_string(), win::hud::color_for(999.0, 0.0)),
    });
    win::hud::update(hwnd, hud);
    update_layers(hwnd);
    // Título corto (los datos técnicos están en las estadísticas, Ctrl+Mayús+I)
    let game = GAME_LINE.lock().unwrap().clone();
    let short = match &cfg {
        None if host_error.is_some() => text.clone(),
        None => "Bridge;Gate — iniciando el vídeo…".to_string(),
        Some(_) if silent => "Bridge;Gate — sin señal del otro PC…".to_string(),
        Some(_) => {
            let g = game.split_once(": ").map(|(_, n)| n.to_string()).unwrap_or_default();
            let hint = if captured { "" } else { " · clic para controlar" };
            if g.is_empty() { format!("Bridge;Gate{hint}") } else { format!("Bridge;Gate — {g}{hint}") }
        }
    };
    let wide: Vec<u16> = short.encode_utf16().chain([0]).collect();
    unsafe {
        let _ = SetWindowTextW(hwnd, PCWSTR(wide.as_ptr()));
    }
    *LAST_TITLE.lock().unwrap() = text.trim_start_matches("Bridge;Gate — ").to_string();
    // cada ~10 s, al registro: lo que ve el PC1 (el PC2 apunta lo que envía)
    static LOG_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut at = LOG_AT.lock().unwrap();
    if cfg.is_some() && !silent && at.is_none_or(|t| t.elapsed() >= Duration::from_secs(10)) {
        *at = Some(std::time::Instant::now());
        let gap = MAX_GAP_US.swap(0, Ordering::Relaxed) as f64 / 1000.0;
        let fr = FREEZES.swap(0, Ordering::Relaxed);
        let sk = SKEL_SHOWN.swap(0, Ordering::Relaxed);
        let skel_txt = if cfg.as_ref().is_some_and(|c| c.skel_kbps > 0) { format!(" · esqueleto pintado {sk} veces") } else { String::new() };
        // (también al PC2: así su registro dice cómo le va a cada invitado, sin tener su registro)
        let net_ms = s.rtt_us.load(Ordering::Relaxed) as f64 / 2000.0;
        let summary = format!(
            "latencia {e2e:.0} ms · red {net_ms:.0} ms · decod {dec:.1} ms · {fps} fps · {mbps:.1} Mbps · pérdida {:.1} % · pintar máx {:.1} ms · pantalla {} Hz{skel_txt}",
            s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0,
            RENDER_MAX_US.load(Ordering::Relaxed) as f64 / 1000.0,
            screen_refresh_hz()
        );
        send_stats(&summary);
        if let Some(c) = &cfg {
            crate::registro::tick(crate::registro::Side::Client, crate::registro::Tick { fps: fps as f64, mbps, ms: e2e, loss: s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0, gap_ms: gap, freezes: fr, size: (c.width, c.height) });
        }
        info!(
            "vídeo recibido: {fps} fps · {mbps:.1} Mbps · latencia {e2e:.0} ms · decod {dec:.1} ms · pérdida {:.1} % · FEC salvó {} · perdidos {} · hueco máx {gap:.0} ms · {fr} tirones (>100 ms) en 10 s · pantalla {} Hz{skel_txt}",
            s.loss_permille.load(Ordering::Relaxed) as f64 / 10.0,
            s.fec_recovered.load(Ordering::Relaxed),
            s.lost.load(Ordering::Relaxed),
            screen_refresh_hz()
        );
        info!(
            "vídeo recibido (detalle): hueco máx al llegar {} ms · saltadas por ir por detrás {} · pintar máx {:.1} ms · batería {}",
            ARR_GAP_US.swap(0, Ordering::Relaxed) / 1000,
            SKIPPED.swap(0, Ordering::Relaxed),
            RENDER_MAX_US.swap(0, Ordering::Relaxed) as f64 / 1000.0,
            if on_battery() { "sí" } else { "no" }
        );
        if cfg.as_ref().is_some_and(|c| c.skel_kbps > 0) {
            let d: Vec<u64> = SKEL_DIAG.iter().map(|a| a.swap(0, Ordering::Relaxed)).collect();
            info!(
                "esqueleto (10 s): recibidas {} · saltadas por la cadena {} · decodificadas {} (sin salida {}) · en espera {} · vencidas {} · pintadas {} (por zonas {})",
                d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]
            );
        }
        let r: Vec<u64> = RECOV.iter().map(|a| a.swap(0, Ordering::Relaxed)).collect();
        if r[0] + r[2] + r[3] > 0 {
            info!("recuperaciones (10 s): {} · la más larga {} ms · RFI pedidos {} · claves pedidas {}", r[0], r[1], r[2], r[3]);
        }
    }
}

// ---------------------------------------------------------------- autoprueba

/// Autoprueba en marcha (PC1 y PC2 en el mismo Windows de GitHub).
/// «Esqueleto y Detalle»: con «Más nitidez con poca red» (Ajustes › Jugar), `PUENTE_ESQUELETO=1` o el
/// archivo `C:\ProgramData\Puente\esqueleto`.
pub fn skel_wanted() -> bool {
    crate::profile::profile_cached().nitidez || std::env::var("PUENTE_ESQUELETO").is_ok_and(|v| v == "1") || crate::store::service_dir().parent().is_some_and(|d| d.join("esqueleto").exists())
}

/// El alto de vídeo pedido al conectar (para saber cuánto se ha encogido).
static ASKED_H: AtomicU32 = AtomicU32::new(0);

/// Lo que se pidió al conectar: cambiar el ajuste a mitad de partida no toca la conexión en marcha.
static ASKED_SHARP: AtomicBool = AtomicBool::new(false);
static ASKED_TILES: AtomicBool = AtomicBool::new(false);

/// Nitidez: con «Más nitidez con poca red» (Ajustes › Jugar), `PUENTE_NITIDEZ=1` o el archivo
/// `C:\ProgramData\Puente\nitidez`.
pub fn sharp_wanted() -> bool {
    crate::profile::profile_cached().nitidez || std::env::var("PUENTE_NITIDEZ").is_ok_and(|v| v == "1") || crate::store::service_dir().parent().is_some_and(|d| d.join("nitidez").exists())
}

/// Losetas: van con la nitidez (`PUENTE_LOSETAS=0` las quita, para comparar).
pub fn tiles_wanted() -> bool {
    sharp_wanted() && !std::env::var("PUENTE_LOSETAS").is_ok_and(|v| v == "0")
}

pub fn test_mode() -> bool {
    std::env::var_os("PUENTE_PRUEBA").is_some()
}

/// Autoprueba: lo que manda ahora el PC2 (ancho, alto, fps).
pub fn test_config() -> Option<(u32, u32, u32)> {
    let st = STATS.lock().unwrap().clone()?;
    let c = st.config.lock().unwrap().clone()?;
    Some((c.width, c.height, c.fps))
}

/// Autoprueba: manda una entrada como si viniera del teclado/ratón de este PC.
pub fn test_input(ev: InputEvent) {
    if let Some(i) = INPUT.get() {
        i.lock().unwrap().push(ev);
    }
}

/// Autoprueba: medida del vídeo presentado (latencia por percentiles y tirones).
static MEASURING: AtomicBool = AtomicBool::new(false);
static MEASURE: Mutex<Option<net::VideoMeter>> = Mutex::new(None);

pub fn test_measure_start() {
    *MEASURE.lock().unwrap() = Some(net::VideoMeter::default());
    SKEL_MEASURED.store(0, Ordering::SeqCst);
    GUESS_MEASURED.store(0, Ordering::SeqCst);
    MEASURING.store(true, Ordering::SeqCst);
}

/// Prueba: pintar o no el esqueleto (se sigue recibiendo igual).
pub fn test_colchon(on: bool) {
    COLCHON.store(on, Ordering::SeqCst);
}

pub fn colchon_ms() -> u64 {
    COLCHON_US.load(Ordering::Relaxed) / 1000
}

pub fn test_skel_paint(on: bool) {
    SKEL_OFF.store(!on, Ordering::SeqCst);
}

/// «Latido» (en estudio): un PING cada tantos ms, para que la radio del móvil no se duerma entre
/// imágenes. 0 = lo normal (cada 500 ms). `PUENTE_LATIDO=10`.
static LATIDO_MS: std::sync::LazyLock<AtomicU64> = std::sync::LazyLock::new(|| AtomicU64::new(std::env::var("PUENTE_LATIDO").ok().and_then(|v| v.parse().ok()).filter(|&v| (2..=500).contains(&v)).unwrap_or(0)));

pub fn test_latido(ms: u64) {
    LATIDO_MS.store(ms, Ordering::SeqCst);
}

/// (prueba) Llegada de cada paquete: hora, clase, tamaño y las horas que lleva dentro.
static NET_LOG: Mutex<Option<Vec<(u64, u8, u16, u64, u64)>>> = Mutex::new(None);
static NET_LOG_ON: AtomicBool = AtomicBool::new(false);

fn net_log(k: u8, n: usize, p: &[u8]) {
    if !NET_LOG_ON.load(Ordering::Relaxed) {
        return;
    }
    let at = |i: usize| p.get(i..i + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    // (vídeo: su captura y cuándo salió; esqueleto: la suya; PONG: cuándo salió el PING de aquí y cuándo pasó por allí)
    let (a, b) = match k {
        kind::VIDEO => (at(15), at(27)),
        kind::SKEL => (at(0), 0),
        kind::PONG => (at(0), at(8)),
        _ => (0, 0),
    };
    if let Some(l) = NET_LOG.lock().unwrap().as_mut().filter(|l| l.len() < 150_000) {
        l.push((win::now_us(), k, n as u16, a, b));
    }
}

pub fn test_net_log(on: bool) {
    if on {
        NET_LOG.lock().unwrap().get_or_insert_with(Vec::new);
    }
    NET_LOG_ON.store(on, Ordering::SeqCst);
}

/// Un aviso del Wi-Fi de Windows (clase 255), entre los paquetes.
pub fn test_net_event(source: u64, code: u64) {
    if let Some(l) = NET_LOG.lock().unwrap().as_mut() {
        l.push((win::now_us(), 255, 0, source, code));
    }
}

/// Una marca en el registro de paquetes (clase 0): qué tramo empieza.
pub fn test_net_mark(what: u64) {
    if let Some(l) = NET_LOG.lock().unwrap().as_mut() {
        l.push((win::now_us(), 0, 0, what, 0));
    }
}

pub fn test_net_save(path: &std::path::Path) {
    use std::fmt::Write;
    let Some(l) = NET_LOG.lock().unwrap().take() else { return };
    let mut s = String::new();
    for (t, k, n, a, b) in l {
        let _ = writeln!(s, "{t},{k},{n},{a},{b}");
    }
    let _ = std::fs::write(path, s);
}

/// Esqueletos pintados en la medida en curso.
pub fn test_guess_measured() -> u64 {
    GUESS_MEASURED.load(Ordering::SeqCst)
}

pub fn test_skel_measured() -> u64 {
    SKEL_MEASURED.load(Ordering::SeqCst)
}

pub fn test_measure_stop() -> Option<net::VideoMeter> {
    MEASURING.store(false, Ordering::SeqCst);
    MEASURE.lock().unwrap().take()
}

/// Autoprueba: guarda en PNG lo que se ve en la ventana de vídeo y devuelve la fracción de píxeles
/// «magenta» (el color del juego de prueba).
pub fn test_screenshot(path: &std::path::Path) -> Option<f32> {
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h == 0 {
        return None;
    }
    let hwnd = HWND(h as *mut _);
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let (w, hh) = (r.right.max(1), r.bottom.max(1));
        let wdc = GetDC(Some(hwnd));
        let dc = CreateCompatibleDC(Some(wdc));
        let bmp = CreateCompatibleBitmap(wdc, w, hh);
        let old = SelectObject(dc, bmp.into());
        // 1 = solo el área cliente, 2 = contenido completo (también DirectX)
        let _ = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3));
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -hh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * hh * 4) as usize];
        let lines = GetDIBits(dc, bmp, 0, hh as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(Some(hwnd), wdc);
        if lines == 0 {
            return None;
        }
        let mut magenta = 0usize;
        for p in px.chunks_exact_mut(4) {
            let (b, g, r) = (p[0], p[1], p[2]);
            if r > 180 && b > 180 && g < 90 {
                magenta += 1;
            }
            p.swap(0, 2);
            p[3] = 255;
        }
        if let Some(img) = image::RgbaImage::from_raw(w as u32, hh as u32, px) {
            let _ = img.save(path);
        }
        Some(magenta as f32 / (w * hh) as f32)
    }
}

/// Manda al PC2 un resumen de lo que ve este PC (para su registro).
fn send_stats(text: &str) {
    if let Some(i) = INPUT.get() {
        let st = i.lock().unwrap();
        let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
        st.tx.lock().unwrap().seal(kind::CLIENT_STATS, text.as_bytes(), &mut out);
        let _ = st.sock.send(&out);
    }
}

/// Autoprueba: manda un paquete de voz como si viniera del micrófono.
pub fn test_send_voice(p: &[u8]) {
    if let Some(i) = INPUT.get() {
        let st = i.lock().unwrap();
        let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
        st.tx.lock().unwrap().seal(kind::VOICE, p, &mut out);
        let _ = st.sock.send(&out);
    }
}

/// Qué monitor del PC2 se ve (net::VIEW_DEFAULT = automático, VIEW_ALL = todos, o su número desde 0).
/// Estirar la imagen: 0 auto, 1 sí, 2 no.
pub fn stretch() -> u8 {
    VIEW_STRETCH.load(Ordering::SeqCst)
}

pub fn set_stretch(v: u8) {
    VIEW_STRETCH.store(v.min(2), Ordering::SeqCst);
}

/// Jugar en la pantalla virtual del otro PC.
pub fn virtual_display() -> bool {
    VIEW_VIRTUAL.load(Ordering::SeqCst) == 1
}

pub fn set_virtual_display(on: bool) {
    VIEW_VIRTUAL.store(on as u8, Ordering::SeqCst);
}

/// Sonido del otro PC silenciado.
pub fn stream_muted() -> bool {
    STREAM_MUTED.load(Ordering::SeqCst)
}

pub fn set_stream_muted(on: bool) {
    STREAM_MUTED.store(on, Ordering::SeqCst);
    crate::win::audio::GAIN.store(if on { 0 } else { STREAM_VOLUME.load(Ordering::SeqCst) }, Ordering::SeqCst);
}

/// Mandar el micrófono al otro PC.
pub fn mic() -> bool {
    MIC_ON.load(Ordering::SeqCst)
}

/// Se empieza con otro PC: nada de lo que se hizo o quedó pendiente con el anterior (micrófono
/// abierto, mensajes sin mandar, quién había en la sala).
pub fn forget_session() {
    MIC_ON.store(false, Ordering::SeqCst);
    VOICE_ON.store(false, Ordering::SeqCst);
    ROOM_OUT.lock().unwrap().clear();
    CHAT_OUT.lock().unwrap().clear();
    *ROOM_LAST.lock().unwrap() = None;
    crate::clip::forget();
}

pub fn set_mic(on: bool) {
    MIC_ON.store(on, Ordering::SeqCst);
}

/// Ratón en modo escritorio (absoluto, con el cursor de este PC) o juego (relativo).
pub fn desktop_mouse() -> bool {
    DESKTOP_MODE.load(Ordering::SeqCst)
}

pub fn set_desktop_mouse(on: bool) {
    DESKTOP_MODE.store(on, Ordering::SeqCst);
    let h = STREAM_HWND.load(Ordering::SeqCst);
    if h != 0 {
        apply_mouse_mode(HWND(h as *mut _));
    }
}

pub fn view_monitor() -> u8 {
    VIEW_MONITOR.load(Ordering::Relaxed)
}

pub fn set_view_monitor(v: u8) {
    VIEW_MONITOR.store(v, Ordering::SeqCst);
}

/// Juego que se está jugando (para el nombre de las capturas y clips).
static CURRENT_GAME: Mutex<String> = Mutex::new(String::new());

pub fn set_current_game(name: &str) {
    *CURRENT_GAME.lock().unwrap() = name.to_string();
}

/// Captura del fotograma que se ve (Imágenes\Puente). Devuelve la ruta donde quedará.
pub fn take_screenshot() -> std::path::PathBuf {
    let path = crate::win::clip::folder(false).join(crate::win::clip::file_name(&CURRENT_GAME.lock().unwrap(), "png"));
    crate::win::clip::request_shot(path.clone());
    path
}

/// Guarda los últimos 30 s (Vídeos\Puente) en otro hilo. Devuelve la ruta donde quedará.
pub fn save_clip() -> std::path::PathBuf {
    let path = crate::win::clip::folder(true).join(crate::win::clip::file_name(&CURRENT_GAME.lock().unwrap(), "mp4"));
    let p = path.clone();
    std::thread::spawn(move || match crate::win::clip::save(&p) {
        Ok(secs) => {
            info!("clip guardado ({secs:.0} s): {}", p.display());
            crate::win::clip::set_result(format!("{} ({secs:.0} s)", p.display()), true);
            crate::xp::funcion("clip");
        }
        Err(e) => {
            warn!("clip: {e:#}");
            crate::win::clip::set_result(format!("no se pudo guardar el clip: {e:#}"), false);
        }
    });
    path
}

/// Insignia de mi papel (arriba a la derecha) y chat translúcido (abajo a la izquierda).
fn update_layers(hwnd: HWND) {
    use win::hud::{Corner, update_at};
    // papel: grande 3 s al cambiar; luego corto
    let flash = FLASH.lock().unwrap().clone().filter(|(_, t)| t.elapsed() < Duration::from_millis(2500));
    let players = PLAYERS_UNTIL.lock().unwrap().is_some_and(|t| Instant::now() < t);
    let badge = if let Some((t, _)) = flash {
        Some((t, 0x0080E0FF))
    } else if players {
        ROOM_LAST.lock().unwrap().as_ref().map(|r| {
            let mut ls: Vec<String> = r.members.iter().map(|m| {
                let mut l = if m.spectator { "MIRA · ".to_string() } else { format!("J{} · ", m.slot) };
                l += &m.label();
                if m.keyboard {
                    l += " · TECLADO";
                }
                if m.admin {
                    l += " · ADMIN";
                }
                l
            }).collect();
            ls.sort();
            (ls.join("\n"), 0x00FFD7A0)
        })
    } else if INPUT_PAUSED.load(Ordering::SeqCst) {
        Some(("Entrada en pausa".to_string(), 0x0080E0FF))
    } else {
        BADGE_LAYER.load(Ordering::SeqCst).then(|| {
            let b = BADGE.lock().unwrap();
            let t = if b.2.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) { b.0.clone() } else { b.1.clone() };
            (t, 0x00FFD7A0)
        })
    };
    update_at(1, Corner::TopRight, hwnd, badge);
    // chat: los mensajes de los últimos 8 s (todos mientras se escribe) y lo que se está escribiendo
    let typing = CHAT_TYPING.lock().unwrap().clone();
    let chat = CHAT_LAYER.load(Ordering::SeqCst).then(|| {
        let hc = HUD_CHAT.lock().unwrap();
        let mut lines: Vec<String> = hc.iter().filter(|(_, t)| typing.is_some() || t.elapsed() < Duration::from_secs(8)).map(|(l, _)| l.chars().take(90).collect()).collect();
        if let Some(t) = &typing {
            lines.push(format!("› {t}_   (INTRO: ENVIAR · ESC: CANCELAR)"));
        }
        (lines.join("\n"), 0x00F0F0F0)
    });
    update_at(2, Corner::BottomLeft, hwnd, chat);
}
