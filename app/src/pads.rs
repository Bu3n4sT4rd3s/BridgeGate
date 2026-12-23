//! Mandos en el PC1 con SDL3 (Xbox, PlayStation 4/5, Switch Pro y casi cualquier mando USB o
//! Bluetooth, con vibración). SDL3.dll va junto a puente.exe y se carga en tiempo de ejecución:
//! si falta, Puente funciona igual pero sin mandos.
//!
//! Hasta 4 mandos; cada uno ocupa un "hueco" (0..3) que en el PC2 es un mando Xbox virtual.

use crate::net::{MAX_PADS, PadState};
use std::{
    ffi::{CStr, c_char, c_int, c_void},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tracing::{info, warn};

type Gamepad = *mut c_void;

/// Mandar los mandos al otro PC (Conectar › MANDOS). Si no, el otro PC los ve desconectados.
pub static SEND: AtomicBool = AtomicBool::new(true);

/// El overlay está abierto: el mando navega por él (no va al juego).
pub static NAV: AtomicBool = AtomicBool::new(false);
/// Se ha pulsado SELECT+START (Share+Options en DualSense): abrir/cerrar el overlay.
static OVERLAY_COMBO: AtomicBool = AtomicBool::new(false);
/// Teclas de navegación pendientes (para el overlay): 0 ↑, 1 ↓, 2 ←, 3 →, 4 Enter, 5 Esc, 6 Q, 7 E.
static NAV_KEYS: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

pub fn take_overlay_combo() -> bool {
    OVERLAY_COMBO.swap(false, Ordering::SeqCst)
}

/// Prueba del mando sin mando (PUENTE_PRUEBA_MANDO=archivo): lo que se escriba en ese archivo
/// («arriba abajo izq der a b lb rb») se pulsa como si viniera del mando, y Puente cuenta como
/// delante. Para probar la navegación con capturas desde fuera.
pub fn test_script() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let Some(path) = std::env::var_os("PUENTE_PRUEBA_MANDO") else { return false };
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(100));
            let Ok(t) = std::fs::read_to_string(&path) else { continue };
            if t.trim().is_empty() {
                continue;
            }
            let _ = std::fs::write(&path, "");
            for w in t.split_whitespace() {
                let k = match w {
                    "arriba" => 0,
                    "abajo" => 1,
                    "izq" => 2,
                    "der" => 3,
                    "a" => 4,
                    "b" => 5,
                    "lb" => 6,
                    "rb" => 7,
                    _ => continue,
                };
                info!("prueba del mando: {w}");
                NAV_KEYS.lock().unwrap().push(k);
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        true
    })
}

pub fn take_nav_keys() -> Vec<u8> {
    std::mem::take(&mut *NAV_KEYS.lock().unwrap())
}

/// Del estado del mando a teclas del overlay (flancos; las flechas se repiten si se mantienen).
fn nav_from(st: &PadState, prev: &mut u16, rep_at: &mut Option<(u8, Instant)>) {
    let mut dir: u16 = st.buttons & 0x000F;
    // (stick izquierdo como cruceta)
    if st.ly > 16000 { dir |= 0x1 }
    if st.ly < -16000 { dir |= 0x2 }
    if st.lx < -16000 { dir |= 0x4 }
    if st.lx > 16000 { dir |= 0x8 }
    let now_b = (st.buttons & 0xFFF0) | dir;
    let pressed = now_b & !*prev;
    *prev = now_b;
    let mut keys = Vec::new();
    for (bit, k) in [(0x1u16, 0u8), (0x2, 1), (0x4, 2), (0x8, 3), (0x1000, 4), (0x2000, 5), (0x0100, 6), (0x0200, 7)] {
        if pressed & bit != 0 {
            keys.push(k);
            if k < 4 {
                *rep_at = Some((k, Instant::now() + Duration::from_millis(380)));
            }
        }
    }
    // repetición de flechas mantenidas
    if let Some((k, at)) = *rep_at {
        let bit = 1u16 << k;
        if dir & bit == 0 {
            *rep_at = None;
        } else if Instant::now() >= at {
            keys.push(k);
            *rep_at = Some((k, Instant::now() + Duration::from_millis(140)));
        }
    }
    if !keys.is_empty() {
        NAV_KEYS.lock().unwrap().extend(keys);
    }
}

#[allow(non_snake_case)]
struct Sdl {
    SDL_SetHint: unsafe extern "C" fn(*const c_char, *const c_char) -> bool,
    SDL_Init: unsafe extern "C" fn(u32) -> bool,
    SDL_GetError: unsafe extern "C" fn() -> *const c_char,
    SDL_UpdateGamepads: unsafe extern "C" fn(),
    SDL_GetGamepads: unsafe extern "C" fn(*mut c_int) -> *mut u32,
    SDL_free: unsafe extern "C" fn(*mut c_void),
    SDL_OpenGamepad: unsafe extern "C" fn(u32) -> Gamepad,
    SDL_CloseGamepad: unsafe extern "C" fn(Gamepad),
    SDL_GamepadConnected: unsafe extern "C" fn(Gamepad) -> bool,
    SDL_GetGamepadName: unsafe extern "C" fn(Gamepad) -> *const c_char,
    SDL_GetGamepadButton: unsafe extern "C" fn(Gamepad, c_int) -> bool,
    SDL_GetGamepadAxis: unsafe extern "C" fn(Gamepad, c_int) -> i16,
    SDL_RumbleGamepad: unsafe extern "C" fn(Gamepad, u16, u16, u32) -> bool,
    SDL_SetGamepadPlayerIndex: unsafe extern "C" fn(Gamepad, c_int) -> bool,
    SDL_GetGamepadPowerInfo: unsafe extern "C" fn(Gamepad, *mut c_int) -> c_int,
    SDL_PollEvent: unsafe extern "C" fn(*mut [u8; 128]) -> bool,
}

/// Mando conectado (para la ventana de Puente): jugador (1..4), nombre y batería.
#[derive(Clone, Debug)]
pub struct PadInfo {
    pub player: usize,
    pub name: String,
    /// Porcentaje de batería (None = con cable / no se sabe).
    pub battery: Option<i32>,
    pub charging: bool,
}

static PADS: std::sync::Mutex<Vec<PadInfo>> = std::sync::Mutex::new(Vec::new());

/// Lo que se está pulsando ahora en cada mando, tal cual (para probarlo en «Controles · Mando»).
static LIVE: std::sync::Mutex<[Option<PadState>; MAX_PADS]> = std::sync::Mutex::new([None; MAX_PADS]);
/// Hasta cuándo (ms desde el arranque) la pestaña «Mando» está abierta: el mando no navega ni va al juego.
static CAPTURE_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_ms() -> u64 {
    static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// La pestaña «Mando» sigue abierta (llamar en cada fotograma; caduca sola a los 400 ms).
pub fn capture() {
    CAPTURE_UNTIL.store(now_ms() + 400, Ordering::Relaxed);
}

fn capturing() -> bool {
    now_ms() < CAPTURE_UNTIL.load(Ordering::Relaxed)
}

/// Botones pulsados ahora en todos los mandos juntos (bits de XInput + LT/RT como en `controls`)
/// y los sticks del primero.
pub fn live() -> Option<(u32, PadState)> {
    let l = LIVE.lock().unwrap();
    let mut bits = 0u32;
    let mut first = None;
    for st in l.iter().flatten() {
        bits |= st.buttons as u32 | if st.lt > 100 { crate::controls::LT } else { 0 } | if st.rt > 100 { crate::controls::RT } else { 0 };
        first.get_or_insert(*st);
    }
    first.map(|f| (bits, f))
}

/// Mandos conectados a este PC ahora mismo.
pub fn pads() -> Vec<PadInfo> {
    PADS.lock().unwrap().clone()
}

const SDL_INIT_GAMEPAD: u32 = 0x0000_2000;

impl Sdl {
    /// Dónde buscar SDL3: junto a puente.exe (Windows), dentro de Puente.app (Mac) o el del sistema.
    fn candidates() -> Vec<std::path::PathBuf> {
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())).unwrap_or_default();
        if cfg!(windows) {
            vec![dir.join("SDL3.dll"), "SDL3.dll".into()]
        } else if cfg!(target_os = "macos") {
            vec![dir.join("../Frameworks/libSDL3.0.dylib"), dir.join("libSDL3.0.dylib"), "/opt/homebrew/lib/libSDL3.0.dylib".into(), "/usr/local/lib/libSDL3.0.dylib".into(), "libSDL3.0.dylib".into()]
        } else {
            vec![dir.join("libSDL3.so.0"), "libSDL3.so.0".into()]
        }
    }

    fn load() -> Option<Self> {
        unsafe {
            let lib = Self::candidates().into_iter().find_map(|p| libloading::Library::new(&p).ok())?;
            // (la biblioteca queda cargada mientras viva Puente)
            let lib: &'static libloading::Library = Box::leak(Box::new(lib));
            macro_rules! f {
                ($name:literal) => {
                    sym(lib, concat!($name, "\0").as_bytes())?
                };
            }
            Some(Self {
                SDL_SetHint: f!("SDL_SetHint"),
                SDL_Init: f!("SDL_Init"),
                SDL_GetError: f!("SDL_GetError"),
                SDL_UpdateGamepads: f!("SDL_UpdateGamepads"),
                SDL_GetGamepads: f!("SDL_GetGamepads"),
                SDL_free: f!("SDL_free"),
                SDL_OpenGamepad: f!("SDL_OpenGamepad"),
                SDL_CloseGamepad: f!("SDL_CloseGamepad"),
                SDL_GamepadConnected: f!("SDL_GamepadConnected"),
                SDL_GetGamepadName: f!("SDL_GetGamepadName"),
                SDL_GetGamepadButton: f!("SDL_GetGamepadButton"),
                SDL_GetGamepadAxis: f!("SDL_GetGamepadAxis"),
                SDL_RumbleGamepad: f!("SDL_RumbleGamepad"),
                SDL_SetGamepadPlayerIndex: f!("SDL_SetGamepadPlayerIndex"),
                SDL_GetGamepadPowerInfo: f!("SDL_GetGamepadPowerInfo"),
                SDL_PollEvent: f!("SDL_PollEvent"),
            })
        }
    }
}

/// Función de la biblioteca cargada (el tipo, el del campo donde se guarda).
unsafe fn sym<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Option<T> {
    unsafe { lib.get::<T>(name).ok().map(|s| *s) }
}

/// Botones de SDL (posición) → bit de XInput.
const BUTTONS: [(c_int, u16); 16] = [
    (0, 0x1000),  // SOUTH → A
    (1, 0x2000),  // EAST → B
    (2, 0x4000),  // WEST → X
    (3, 0x8000),  // NORTH → Y
    (4, 0x0020),  // BACK
    (5, 0x0400),  // GUIDE
    (6, 0x0010),  // START
    (7, 0x0040),  // LEFT_STICK
    (8, 0x0080),  // RIGHT_STICK
    (9, 0x0100),  // LEFT_SHOULDER
    (10, 0x0200), // RIGHT_SHOULDER
    (11, 0x0001), // DPAD_UP
    (12, 0x0002), // DPAD_DOWN
    (13, 0x0004), // DPAD_LEFT
    (14, 0x0008), // DPAD_RIGHT
    (20, 0x0020), // TOUCHPAD (DualSense/DS4: el panel táctil hace de SELECT, como en los juegos de PS)
];

const BUTTON_NAMES: [&str; 16] = ["A/✕", "B/○", "X/□", "Y/△", "SELECT", "GUÍA", "START", "L3", "R3", "LB/L1", "RB/R1", "↑", "↓", "←", "→", "PANEL"];

/// Registro de pulsaciones (para ver si se pierden): las primeras de cada partida, con la
/// hora en ms para compararlas con lo que aplica el PC2.
pub fn pad_log(text: &str) {
    let n = PAD_LOG_N.fetch_add(1, Ordering::Relaxed);
    if n < PAD_LOG_MAX {
        info!("{text}");
    } else if n == PAD_LOG_MAX {
        info!("mandos: registro de pulsaciones lleno ({PAD_LOG_MAX}): no se apuntan más hasta la próxima partida");
    }
}

static PAD_LOG_N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const PAD_LOG_MAX: u32 = 4000;

/// Empieza otra partida: se vuelven a apuntar.
pub fn pad_log_reset() {
    PAD_LOG_N.store(0, Ordering::Relaxed);
}

/// Nombre de un bit de botón (XInput).
pub fn bit_names(bits: u16) -> String {
    BUTTONS.iter().zip(BUTTON_NAMES).take(15).filter(|((_, b), _)| bits & b != 0).map(|(_, n)| n).collect::<Vec<_>>().join("+")
}

/// SDL: Y positivo hacia abajo; XInput: hacia arriba.
fn flip(v: i16) -> i16 {
    (-(v as i32) - 1).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

fn trigger(v: i16) -> u8 {
    (v.max(0) as u32 * 255 / 32767) as u8
}

/// Mando abierto en un hueco.
struct Slot {
    id: u32,
    pad: Gamepad,
    last: PadState,
    sent_at: Instant,
    /// Envíos repetidos que quedan del último cambio (por si se pierde un paquete en la Wi-Fi: una
    /// pulsación rápida iba en un solo paquete y, si se perdía, el juego no la veía).
    repeat: u8,
    /// Hasta cuándo se reenvía el estado cada ~15 ms tras pulsar o soltar un botón (si el Wi-Fi
    /// pierde unos paquetes seguidos, la suelta llega igual a tiempo y el juego no la alarga).
    burst_until: Option<Instant>,
    /// Botones pulsados (por evento) que se mantienen al menos 50 ms aunque se suelten antes:
    /// un toque cortísimo caía entre dos lecturas, o el juego no llegaba a verlo.
    hold: [(u16, Option<Instant>); 16],
    /// Cuándo se pulsó cada botón (para el registro: lo que dura el toque).
    down_at: [Option<Instant>; 16],
    rumble: (u8, u8),
    rumble_at: Instant,
    /// Navegación del overlay: botones anteriores y repetición de flechas.
    nav_prev: u16,
    nav_rep: Option<(u8, Instant)>,
    combo_on: bool,
    /// Desde cuándo está pulsado SELECT solo.
    select_at: Option<Instant>,
    rumble_dirty: bool,
}

/// Hilo de mandos: `send(estado)` para cada envío; vibración por `rumble_rx` ([hueco, grande, pequeño]).
/// La ventana principal de Puente tiene el foco: el mando navega por ella (no va al juego).
pub static FOCUS: AtomicBool = AtomicBool::new(false);
/// Hilos de mandos de una sesión en marcha (mientras haya alguno, el del menú se aparta).
static SESSIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// El hilo del menú tiene los mandos abiertos.
static MENU_ON: AtomicBool = AtomicBool::new(false);

/// Mando para moverse por Puente sin sesión (Inicio, biblioteca, ajustes…): lee los mandos solo
/// mientras no haya una sesión (esa ya los lee y navega igual cuando Puente tiene el foco).
pub fn spawn_menu() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) || std::env::var_os("PUENTE_PRUEBA").is_some() {
        return;
    }
    let _ = std::thread::Builder::new().name("mandos (menú)".into()).spawn(|| loop {
        // (solo con Puente delante: si no, ni se abren los mandos —un juego de este PC los usa—)
        while SESSIONS.load(Ordering::SeqCst) > 0 || !FOCUS.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
        }
        let running = Arc::new(AtomicBool::new(true));
        let r = running.clone();
        // (se aparta en cuanto empieza una sesión o Puente lleva 3 s sin el foco)
        std::thread::spawn(move || {
            let mut away: Option<Instant> = None;
            while r.load(Ordering::Relaxed) && SESSIONS.load(Ordering::SeqCst) == 0 {
                if FOCUS.load(Ordering::Relaxed) {
                    away = None;
                } else if away.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            r.store(false, Ordering::Relaxed);
        });
        let (_tx, rx) = mpsc::channel();
        MENU_ON.store(true, Ordering::SeqCst);
        let ok = run(|_| {}, rx, running, true);
        MENU_ON.store(false, Ordering::SeqCst);
        if !ok {
            return; // sin SDL: sin mando en el menú
        }
        std::thread::sleep(Duration::from_millis(300));
    });
}

pub fn spawn(send: impl Fn(&PadState) + Send + 'static, rumble_rx: mpsc::Receiver<[u8; 3]>, running: Arc<AtomicBool>) {
    SESSIONS.fetch_add(1, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("mandos".into())
        .spawn(move || {
            // (que el hilo del menú suelte antes los mandos)
            let t0 = Instant::now();
            while MENU_ON.load(Ordering::SeqCst) && t0.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(10));
            }
            let _ = run(send, rumble_rx, running, false);
            SESSIONS.fetch_sub(1, Ordering::SeqCst);
        })
        .expect("hilo mandos");
}

/// Lee los mandos hasta que `running` se apague. Devuelve false si no hay SDL.
fn run(send: impl Fn(&PadState), rumble_rx: mpsc::Receiver<[u8; 3]>, running: Arc<AtomicBool>, menu: bool) -> bool {
    {
        {
            let Some(sdl) = Sdl::load() else {
                info!("mandos: falta SDL3 ({}) → sin mandos", if cfg!(windows) { "SDL3.dll junto a puente.exe" } else { "libSDL3 dentro de Puente.app" });
                return false;
            };
            unsafe {
                // Que los mandos funcionen aunque la ventana no tenga el foco.
                (sdl.SDL_SetHint)(c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(), c"1".as_ptr());
                // (los mandos enchufados con la sesión ya empezada: Windows avisa con mensajes que este
                // hilo no atiende; con su propio hilo, SDL los ve)
                (sdl.SDL_SetHint)(c"SDL_JOYSTICK_THREAD".as_ptr(), c"1".as_ptr());
                if !(sdl.SDL_Init)(SDL_INIT_GAMEPAD) {
                    warn!("mandos: SDL_Init: {}", CStr::from_ptr((sdl.SDL_GetError)()).to_string_lossy());
                    return false;
                }
            }
            let mut slots: [Option<Slot>; MAX_PADS] = Default::default();
            let mut last_scan = Instant::now() - Duration::from_secs(10);
            let (mut lp_last, mut lp_max, mut lp_at) = (Instant::now(), Duration::ZERO, Instant::now());
            while running.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(4)); // 250 Hz
                // (diagnóstico: ¿se para la lectura del mando en este PC?)
                lp_max = lp_max.max(lp_last.elapsed());
                lp_last = Instant::now();
                if lp_at.elapsed() > Duration::from_secs(10) {
                    if lp_max > Duration::from_millis(40) && slots.iter().any(|s| s.is_some()) {
                        info!("mandos: la lectura en este PC se paró hasta {} ms en 10 s", lp_max.as_millis());
                    }
                    (lp_max, lp_at) = (Duration::ZERO, Instant::now());
                }
                unsafe {
                    (sdl.SDL_UpdateGamepads)();
                    // Pulsaciones por evento (no se pierden aunque duren menos que una lectura)
                    let mut ev = [0u8; 128];
                    while (sdl.SDL_PollEvent)(&mut ev) {
                        let ty = u32::from_ne_bytes([ev[0], ev[1], ev[2], ev[3]]);
                        // SDL_EVENT_GAMEPAD_BUTTON_DOWN / UP
                        if ty == 0x651 || ty == 0x652 {
                            let which = u32::from_ne_bytes([ev[16], ev[17], ev[18], ev[19]]);
                            let (b, down) = (ev[20] as usize, ev[21] != 0);
                            if let Some((i, s)) = slots.iter_mut().enumerate().find_map(|(i, s)| s.as_mut().filter(|s| s.id == which).map(|s| (i, s))) {
                                let pos = BUTTONS.iter().position(|&(id, _)| id as usize == b);
                                if pos.is_none() && down {
                                    pad_log(&format!("mando J{} en este PC: pulsa el botón {b} de SDL (no va al juego)", i + 1));
                                }
                                if let Some(b) = pos {
                                    let bit = BUTTONS[b].1;
                                    if down {
                                        s.hold[b] = (bit, Some(Instant::now() + Duration::from_millis(50)));
                                        s.down_at[b] = Some(Instant::now());
                                        pad_log(&format!("mando J{} en este PC: pulsa {}", i + 1, BUTTON_NAMES[b]));
                                    } else {
                                        let ms = s.down_at[b].take().map(|t| t.elapsed().as_millis()).unwrap_or(0);
                                        pad_log(&format!("mando J{} en este PC: suelta {} (toque de {ms} ms)", i + 1, BUTTON_NAMES[b]));
                                    }
                                }
                            }
                        }
                    }
                    // Mandos nuevos / desconectados (cada 500 ms).
                    if last_scan.elapsed() > Duration::from_millis(500) {
                        last_scan = Instant::now();
                        for (i, s) in slots.iter_mut().enumerate() {
                            if s.as_ref().is_some_and(|s| !(sdl.SDL_GamepadConnected)(s.pad)) {
                                let old = s.take().unwrap();
                                (sdl.SDL_CloseGamepad)(old.pad);
                                info!("mando {} desconectado", i + 1);
                                LIVE.lock().unwrap()[i] = None;
                                send(&PadState { slot: i as u8, connected: false, ..Default::default() });
                            }
                        }
                        let mut n: c_int = 0;
                        let ids = (sdl.SDL_GetGamepads)(&mut n);
                        if !ids.is_null() {
                            for k in 0..n as usize {
                                let id = *ids.add(k);
                                if slots.iter().flatten().any(|s| s.id == id) {
                                    continue;
                                }
                                let Some(free) = slots.iter().position(|s| s.is_none()) else { break };
                                let pad = (sdl.SDL_OpenGamepad)(id);
                                if pad.is_null() {
                                    continue;
                                }
                                let name = CStr::from_ptr((sdl.SDL_GetGamepadName)(pad)).to_string_lossy().into_owned();
                                if !menu { info!("mando {} conectado: {name}", free + 1); }
                                // luz del mando = número de jugador (si tiene)
                                // (en el menú no: cambiar la luz pasa el DualSense a otro modo y
                                // podría liar a un juego de este PC que lo lea directamente)
                                if !menu {
                                    (sdl.SDL_SetGamepadPlayerIndex)(pad, free as c_int);
                                }
                                slots[free] = Some(Slot {
                                    id,
                                    pad,
                                    last: PadState::default(),
                                    sent_at: Instant::now() - Duration::from_secs(1),
                                    repeat: 0,
                                    burst_until: None,
                                    hold: [(0, None); 16],
                                    down_at: [None; 16],
                                    rumble: (0, 0),
                                    rumble_at: Instant::now(),
                                    nav_prev: 0,
                                    nav_rep: None,
                                    combo_on: false,
                                    select_at: None,
                                    rumble_dirty: false,
                                });
                            }
                            (sdl.SDL_free)(ids as *mut c_void);
                        }
                        // Estado para la ventana de Puente (jugador, nombre, batería).
                        let mut info = Vec::new();
                        for (i, s) in slots.iter().enumerate() {
                            let Some(s) = s else { continue };
                            let mut pct: c_int = -1;
                            let state = (sdl.SDL_GetGamepadPowerInfo)(s.pad, &mut pct);
                            // SDL_PowerState: 1 con batería, 2 sin batería (cable), 3 cargando, 4 cargado
                            let name = CStr::from_ptr((sdl.SDL_GetGamepadName)(s.pad)).to_string_lossy().into_owned();
                            info.push(PadInfo { player: i + 1, name, battery: (matches!(state, 1 | 3) && pct >= 0).then_some(pct), charging: state == 3 });
                        }
                        *PADS.lock().unwrap() = info;
                    }
                    // Vibración pedida por el juego en el PC2.
                    while let Ok([i, big, small]) = rumble_rx.try_recv() {
                        if let Some(s) = slots.get_mut(i as usize).and_then(|s| s.as_mut()) {
                            s.rumble = (big, small);
                            s.rumble_dirty = true; // aplicar ya (también para parar)
                        }
                    }
                    for (i, s) in slots.iter_mut().enumerate() {
                        let Some(s) = s else { continue };
                        // (re)aplicar la vibración: SDL necesita una duración; se renueva mientras dure
                        if s.rumble_dirty || (s.rumble != (0, 0) && s.rumble_at.elapsed() > Duration::from_millis(1500)) {
                            let (b, l) = s.rumble;
                            (sdl.SDL_RumbleGamepad)(s.pad, b as u16 * 257, l as u16 * 257, 2000);
                            s.rumble_at = Instant::now();
                            s.rumble_dirty = false;
                        }
                        let mut st = PadState { slot: i as u8, connected: true, ..Default::default() };
                        if !SEND.load(Ordering::Relaxed) {
                            st.connected = false;
                            if st != s.last || s.sent_at.elapsed() > Duration::from_millis(1000) {
                                send(&st);
                                s.last = st;
                                s.sent_at = Instant::now();
                            }
                            continue;
                        }
                        for (b, bit) in BUTTONS {
                            if (sdl.SDL_GetGamepadButton)(s.pad, b) {
                                st.buttons |= bit;
                            }
                        }
                        // (toques cortos: se mantienen 50 ms)
                        for h in s.hold.iter_mut() {
                            if let (bit, Some(until)) = *h {
                                if Instant::now() < until {
                                    st.buttons |= bit;
                                } else {
                                    h.1 = None;
                                }
                            }
                        }
                        st.lx = (sdl.SDL_GetGamepadAxis)(s.pad, 0);
                        st.ly = flip((sdl.SDL_GetGamepadAxis)(s.pad, 1));
                        st.rx = (sdl.SDL_GetGamepadAxis)(s.pad, 2);
                        st.ry = flip((sdl.SDL_GetGamepadAxis)(s.pad, 3));
                        st.lt = trigger((sdl.SDL_GetGamepadAxis)(s.pad, 4));
                        st.rt = trigger((sdl.SDL_GetGamepadAxis)(s.pad, 5));
                        LIVE.lock().unwrap()[i] = Some(st);
                        // SELECT+START: abrir/cerrar el overlay (y esa pulsación no va al juego)
                        let combo = st.buttons & 0x0030 == 0x0030;
                        if combo && !s.combo_on {
                            OVERLAY_COMBO.store(true, Ordering::SeqCst);
                            pad_log(&format!("mando J{}: SELECT+START → overlay", i + 1));
                        }
                        // (hecha la combinación, ni SELECT ni START van al juego hasta soltar los
                        // dos: si no, el que se soltaba el último se colaba y abría su menú)
                        s.combo_on = if combo { true } else { s.combo_on && st.buttons & 0x0030 != 0 };
                        if s.combo_on {
                            st.buttons &= !0x0030;
                        }
                        // (SELECT solo espera 120 ms por si llega START: así no se cuela al empezar la combinación)
                        if st.buttons & 0x0030 == 0x0020 {
                            let t = *s.select_at.get_or_insert_with(Instant::now);
                            if t.elapsed() < Duration::from_millis(120) {
                                st.buttons &= !0x0020;
                            }
                        } else {
                            s.select_at = None;
                        }
                        // con el overlay abierto, el mando navega por él y al juego le llega en reposo
                        if capturing() {
                            s.nav_prev = 0xFFFF;
                            s.nav_rep = None;
                            st = PadState { slot: i as u8, connected: true, ..Default::default() };
                        } else if NAV.load(Ordering::Relaxed) || FOCUS.load(Ordering::Relaxed) {
                            nav_from(&st, &mut s.nav_prev, &mut s.nav_rep);
                            st = PadState { slot: i as u8, connected: true, ..Default::default() };
                        } else {
                            s.nav_prev = 0xFFFF; // (al abrirlo, lo que ya estaba pulsado no cuenta)
                            s.nav_rep = None;
                        }
                        if st.buttons != s.last.buttons {
                            pad_log(&format!("mando J{} envía: [{}]", i + 1, bit_names(st.buttons)));
                        }
                        if st.buttons != s.last.buttons {
                            s.burst_until = Some(Instant::now() + Duration::from_millis(300));
                        }
                        let burst = s.burst_until.is_some_and(|t| Instant::now() < t) && s.sent_at.elapsed() >= Duration::from_millis(15);
                        if st != s.last {
                            // (cambio muy seguido: el estado anterior, otra vez, para que no se pierda una pulsación cortísima)
                            if s.repeat > 0 {
                                send(&s.last);
                            }
                            s.repeat = 3; // (y otras 3 veces en los próximos ~12 ms)
                            send(&st);
                            s.last = st;
                            s.sent_at = Instant::now();
                        } else if s.repeat > 0 || burst || s.sent_at.elapsed() > Duration::from_millis(100) {
                            s.repeat = s.repeat.saturating_sub(1);
                            send(&st);
                            s.sent_at = Instant::now();
                        }
                    }
                }
            }
            PADS.lock().unwrap().clear();
            *LIVE.lock().unwrap() = [None; MAX_PADS];
            // Fin de la sesión: avisar de que ya no hay mandos.
            for (i, s) in slots.iter_mut().enumerate() {
                if let Some(s) = s.take() {
                    unsafe { (sdl.SDL_CloseGamepad)(s.pad) };
                    send(&PadState { slot: i as u8, connected: false, ..Default::default() });
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ejes() {
        assert_eq!(flip(i16::MIN), i16::MAX);
        assert_eq!(flip(i16::MAX), i16::MIN);
        assert_eq!(flip(0), -1);
        assert_eq!(trigger(32767), 255);
        assert_eq!(trigger(-5), 0);
    }
}
