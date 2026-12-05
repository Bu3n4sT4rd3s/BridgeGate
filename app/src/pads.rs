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
            })
        }
    }
}

/// Función de la biblioteca cargada (el tipo, el del campo donde se guarda).
unsafe fn sym<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Option<T> {
    unsafe { lib.get::<T>(name).ok().map(|s| *s) }
}

/// Botones de SDL (posición) → bit de XInput.
const BUTTONS: [(c_int, u16); 15] = [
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
];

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
    rumble: (u8, u8),
    rumble_at: Instant,
    rumble_dirty: bool,
}

/// Hilo de mandos: `send(estado)` para cada envío; vibración por `rumble_rx` ([hueco, grande, pequeño]).
pub fn spawn(send: impl Fn(&PadState) + Send + 'static, rumble_rx: mpsc::Receiver<[u8; 3]>, running: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("mandos".into())
        .spawn(move || {
            let Some(sdl) = Sdl::load() else {
                info!("mandos: falta SDL3 ({}) → sin mandos", if cfg!(windows) { "SDL3.dll junto a puente.exe" } else { "libSDL3 dentro de Puente.app" });
                return;
            };
            unsafe {
                // Que los mandos funcionen aunque la ventana no tenga el foco.
                (sdl.SDL_SetHint)(c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS".as_ptr(), c"1".as_ptr());
                if !(sdl.SDL_Init)(SDL_INIT_GAMEPAD) {
                    warn!("mandos: SDL_Init: {}", CStr::from_ptr((sdl.SDL_GetError)()).to_string_lossy());
                    return;
                }
            }
            let mut slots: [Option<Slot>; MAX_PADS] = Default::default();
            let mut last_scan = Instant::now() - Duration::from_secs(10);
            while running.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(4)); // 250 Hz
                unsafe {
                    (sdl.SDL_UpdateGamepads)();
                    // Mandos nuevos / desconectados (cada 500 ms).
                    if last_scan.elapsed() > Duration::from_millis(500) {
                        last_scan = Instant::now();
                        for (i, s) in slots.iter_mut().enumerate() {
                            if s.as_ref().is_some_and(|s| !(sdl.SDL_GamepadConnected)(s.pad)) {
                                let old = s.take().unwrap();
                                (sdl.SDL_CloseGamepad)(old.pad);
                                info!("mando {} desconectado", i + 1);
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
                                info!("mando {} conectado: {name}", free + 1);
                                // luz del mando = número de jugador (si tiene)
                                (sdl.SDL_SetGamepadPlayerIndex)(pad, free as c_int);
                                slots[free] = Some(Slot {
                                    id,
                                    pad,
                                    last: PadState::default(),
                                    sent_at: Instant::now() - Duration::from_secs(1),
                                    repeat: 0,
                                    rumble: (0, 0),
                                    rumble_at: Instant::now(),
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
                        st.lx = (sdl.SDL_GetGamepadAxis)(s.pad, 0);
                        st.ly = flip((sdl.SDL_GetGamepadAxis)(s.pad, 1));
                        st.rx = (sdl.SDL_GetGamepadAxis)(s.pad, 2);
                        st.ry = flip((sdl.SDL_GetGamepadAxis)(s.pad, 3));
                        st.lt = trigger((sdl.SDL_GetGamepadAxis)(s.pad, 4));
                        st.rt = trigger((sdl.SDL_GetGamepadAxis)(s.pad, 5));
                        if st != s.last {
                            // (cambio muy seguido: el estado anterior, otra vez, para que no se pierda una pulsación cortísima)
                            if s.repeat > 0 {
                                send(&s.last);
                            }
                            s.repeat = 3; // (y otras 3 veces en los próximos ~12 ms)
                            send(&st);
                            s.last = st;
                            s.sent_at = Instant::now();
                        } else if s.repeat > 0 || s.sent_at.elapsed() > Duration::from_millis(100) {
                            s.repeat = s.repeat.saturating_sub(1);
                            send(&st);
                            s.sent_at = Instant::now();
                        }
                    }
                }
            }
            PADS.lock().unwrap().clear();
            // Fin de la sesión: avisar de que ya no hay mandos.
            for (i, s) in slots.iter_mut().enumerate() {
                if let Some(s) = s.take() {
                    unsafe { (sdl.SDL_CloseGamepad)(s.pad) };
                    send(&PadState { slot: i as u8, connected: false, ..Default::default() });
                }
            }
        })
        .expect("hilo mandos");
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
