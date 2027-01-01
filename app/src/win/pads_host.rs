//! Mandos en el PC2: cada mando del PC1 aparece como un mando Xbox 360 "real" (driver ViGEmBus),
//! así lo reconoce cualquier juego. La vibración que pide el juego vuelve al PC1.
//!
//! Si ViGEmBus no está instalado, la primera vez que llega un mando se abre su instalador
//! (va junto a puente.exe) con permiso de administrador.

use crate::net::{MAX_PADS, PadState};
use std::sync::Arc;
use tracing::{info, warn};
use vigem_client::{Client, DS4Report, DualShock4Wired, TargetId, XButtons, XGamepad, Xbox360Wired};

/// Mando virtual: Xbox 360 mientras queden huecos de XInput (Windows solo deja 4); a partir de
/// ahí, PS4 (DualShock 4), para llegar a 8 jugadores. (Los PS4 virtuales no tienen vibración.)
enum Target {
    X(Xbox360Wired<Arc<Client>>),
    D(DualShock4Wired<Arc<Client>>),
}

impl Target {
    fn update(&mut self, g: &XGamepad) -> Result<(), vigem_client::Error> {
        match self {
            Target::X(t) => t.update(g),
            Target::D(t) => t.update(&ds4_report(g)),
        }
    }
    fn unplug(&mut self) -> Result<(), vigem_client::Error> {
        match self {
            Target::X(t) => t.unplug(),
            Target::D(t) => t.unplug(),
        }
    }
    fn kind(&self) -> &'static str {
        match self {
            Target::X(_) => "Xbox 360",
            Target::D(_) => "PS4",
        }
    }
}

/// Mandos PS4 virtuales enchufados ahora (todas las sesiones): la sala avisa de que el juego
/// puede no verlos (muchos solo admiten 4 mandos).
pub static DS4_LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Mandos Xbox 360 virtuales enchufados ahora (todas las sesiones).
static X_LIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

impl Drop for Target {
    fn drop(&mut self) {
        if matches!(self, Target::D(_)) {
            DS4_LIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        } else {
            X_LIVE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

/// Huecos de XInput ocupados ahora mismo (mandos de verdad y virtuales de todas las sesiones).
fn xinput_used() -> usize {
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    (0..4u32).filter(|&i| unsafe { XInputGetState(i, &mut XINPUT_STATE::default()) } == 0).count()
}

/// Estado de un mando Xbox (XInput) traducido al informe de un DualShock 4.
fn ds4_report(g: &XGamepad) -> DS4Report {
    let b = g.buttons.raw;
    let has = |m: u16| b & m != 0;
    let (up, down, left, right) = (has(0x0001), has(0x0002), has(0x0004), has(0x0008));
    // cruceta: 0 = arriba, en el sentido de las agujas del reloj; 8 = suelta
    let hat: u16 = match (up, right, down, left) {
        (true, false, false, false) => 0,
        (true, true, false, false) => 1,
        (false, true, false, false) => 2,
        (false, true, true, false) => 3,
        (false, false, true, false) => 4,
        (false, false, true, true) => 5,
        (false, false, false, true) => 6,
        (true, false, false, true) => 7,
        _ => 8,
    };
    let mut buttons = hat;
    for (x, d) in [(0x4000u16, 1u16 << 4), (0x1000, 1 << 5), (0x2000, 1 << 6), (0x8000, 1 << 7), (0x0100, 1 << 8), (0x0200, 1 << 9), (0x0020, 1 << 12), (0x0010, 1 << 13), (0x0040, 1 << 14), (0x0080, 1 << 15)] {
        if has(x) {
            buttons |= d;
        }
    }
    if g.left_trigger > 30 {
        buttons |= 1 << 10;
    }
    if g.right_trigger > 30 {
        buttons |= 1 << 11;
    }
    let ax = |v: i16| ((v as i32 >> 8) + 128).clamp(0, 255) as u8;
    // (en el DS4 el eje Y crece hacia abajo)
    let ay = |v: i16| ((-(v as i32 + 1) >> 8) + 128).clamp(0, 255) as u8;
    DS4Report { thumb_lx: ax(g.thumb_lx), thumb_ly: ay(g.thumb_ly), thumb_rx: ax(g.thumb_rx), thumb_ry: ay(g.thumb_ry), buttons, special: has(0x0400) as u8, trigger_l: g.left_trigger, trigger_r: g.right_trigger }
}
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};

/// Lo mínimo que dura una pulsación en el PC2.
const MIN_HOLD: std::time::Duration = std::time::Duration::from_millis(50);

use std::os::windows::process::CommandExt;

const INSTALLER: &str = "ViGEmBus_1.22.0_x64_x86_arm64.exe";

pub struct Pads {
    client: Option<Arc<Client>>,
    targets: [Option<Target>; MAX_PADS],
    /// Envíos fallidos seguidos por hueco (al recién creado le cuesta un poco estar listo: no
    /// se recrea por un fallo suelto, o el juego lo vería como un jugador nuevo cada vez).
    fails: [u32; MAX_PADS],
    /// Último estado que el driver no aceptó (se reintenta en `retry`: si no, esa pulsación se
    /// perdería hasta el siguiente cambio).
    pending: [Option<(XGamepad, u16)>; MAX_PADS],
    last_retry: Option<std::time::Instant>,
    /// Reintentos fallidos seguidos por hueco (para el registro).
    retries: [u32; MAX_PADS],
    /// Mandos creados en esta sesión (para el registro).
    created: u32,
    install_tried: bool,
    /// Cuándo se pulsó cada botón (para que ninguna pulsación dure menos de `MIN_HOLD`).
    down_at: [[Option<std::time::Instant>; 16]; MAX_PADS],
    /// Botones puestos ahora en cada mando de esta sesión.
    want: [u16; MAX_PADS],
    /// Estado real que llegó mientras se alargaba una pulsación corta (se aplica en `retry`).
    later: [Option<PadState>; MAX_PADS],
    /// Cuándo llegó el último paquete de cada mando (registro).
    last_rx: [Option<std::time::Instant>; MAX_PADS],
    last_try: Option<std::time::Instant>,
    /// Envía [hueco, motor grande, motor pequeño] al PC1.
    rumble: Arc<dyn Fn([u8; 3]) + Send + Sync>,
    /// Plaza de esta sesión (J1 = 0) y plazas con jugador (para el orden de los mandos).
    plaza: Option<usize>,
    occupied: Vec<usize>,
    /// Plaza en la que se contó cada mando (en `PLAZA_PADS`).
    counted: [Option<usize>; MAX_PADS],
}

impl Pads {
    pub fn new(rumble: impl Fn([u8; 3]) + Send + Sync + 'static) -> Self {
        Self { client: None, targets: Default::default(), fails: [0; MAX_PADS], pending: Default::default(), last_retry: None, retries: [0; MAX_PADS], created: 0, install_tried: false, down_at: [[None; 16]; MAX_PADS], want: [0; MAX_PADS], later: Default::default(), last_rx: [None; MAX_PADS], last_try: None, rumble: Arc::new(rumble), plaza: None, occupied: Vec::new(), counted: [None; MAX_PADS] }
    }

    fn client(&mut self) -> Option<Arc<Client>> {
        if self.client.is_none() {
            // (no reintentar en cada paquete: cada 2 s)
            if self.last_try.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
                return None;
            }
            self.last_try = Some(std::time::Instant::now());
            match Client::connect() {
                Ok(c) => self.client = Some(Arc::new(c)),
                Err(vigem_client::Error::BusNotFound) => {
                    if !self.install_tried {
                        self.install_tried = true;
                        install();
                    }
                    return None;
                }
                Err(e) => {
                    if !self.install_tried {
                        self.install_tried = true;
                        warn!("mandos: ViGEmBus no responde ({e:?})");
                    }
                    return None;
                }
            }
        }
        self.client.clone()
    }

    /// Crea y enchufa el mando virtual del hueco `i` (`rumble`: con vibración hacia esta sesión).
    fn make(&mut self, i: usize, rumble: bool) -> Option<Target> {
        let client = self.client()?;
        let t = if xinput_used() < 4 {
                let mut t = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
                if let Err(e) = t.plugin() {
                    warn!("mandos: no se pudo enchufar el mando {} ({e:?})", i + 1);
                    return None;
                }
                // (en algunos PCs el driver no confirma que está listo aunque funcione: se deja
                // enchufado y los primeros envíos que fallen se toleran)
                if let Err(e) = t.wait_ready() {
                    warn!("mandos: el mando {} no confirma que está listo ({e:?}); se deja y se reintenta", i + 1);
                }
                // Vibración: el driver avisa cuando el juego la cambia.
                match if rumble { t.request_notification().map(Some) } else { Ok(None) } {
                    Ok(Some(n)) => {
                        let rumble = self.rumble.clone();
                        n.spawn_thread(move |_, x| rumble([i as u8, x.large_motor, x.small_motor]));
                    }
                    Ok(None) => {}
                    Err(e) => warn!("mandos: sin vibración en el mando {} ({e:?})", i + 1),
                }
                if i < MAX_PADS {
                    VIRTUAL_XI.lock().unwrap()[i] = t.get_user_index().ok();
                }
                X_LIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Target::X(t)
            } else {
                // XInput lleno (4): del 5.º jugador en adelante, mando PS4 virtual
                let mut t = DualShock4Wired::new(client, TargetId::DUALSHOCK4_WIRED);
                if let Err(e) = t.plugin() {
                    warn!("mandos: no se pudo enchufar el mando PS4 {} ({e:?})", i + 1);
                    return None;
                }
                if let Err(e) = t.wait_ready() {
                    warn!("mandos: el mando PS4 {} no confirma que está listo ({e:?}); se deja y se reintenta", i + 1);
                }
                if i < MAX_PADS {
                    VIRTUAL_XI.lock().unwrap()[i] = None;
                }
                DS4_LIVE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Target::D(t)
        };
        Some(t)
    }

    fn listen_rumble(&self, i: usize, t: &mut Target) {
        if let Target::X(x) = t {
            match x.request_notification() {
                Ok(n) => {
                    let rumble = self.rumble.clone();
                    n.spawn_thread(move |_, x| rumble([i as u8, x.large_motor, x.small_motor]));
                }
                Err(e) => warn!("mandos: sin vibración en el mando {} ({e:?})", i + 1),
            }
        }
    }

    /// Plaza de esta sesión (J1 = 0) y plazas con jugador (la sesión lo pone al día cada segundo).
    pub fn set_room(&mut self, plaza: Option<usize>, occupied: Vec<usize>) {
        // (mandos que ya tenía, contados en su plaza actual: puede que al crearlos aún no la supiera)
        for i in 0..MAX_PADS {
            if self.targets[i].is_some() && self.counted[i] != plaza {
                uncount(&mut self.counted[i]);
                if let Some(p) = plaza {
                    *PLAZA_PADS.lock().unwrap().entry(p).or_default() += 1;
                    self.counted[i] = Some(p);
                }
            }
        }
        // (ya tiene mando propio: su guardasitio sobra)
        if let Some(p) = plaza.filter(|_| self.count() > 0) {
            if take_reserved(p).is_some() {
                info!("J{}: ya tiene su mando, se quita el guardasitio", p + 1);
            }
        }
        self.plaza = plaza;
        self.occupied = occupied;
    }

    /// Antes del primer mando de esta sesión: las plazas anteriores con jugador que aún no tienen
    /// mando reciben uno quieto («guardasitio»), para que el juego numere en orden (J1, J2…)
    /// aunque J2 pulse antes que J1.
    fn keep_order(&mut self) {
        let Some(me) = self.plaza else { return };
        let mut lower: Vec<usize> = self.occupied.iter().copied().filter(|&j| j < me).collect();
        lower.sort_unstable();
        for j in lower {
            let has = PLAZA_PADS.lock().unwrap().get(&j).copied().unwrap_or(0) > 0 || RESERVED.lock().unwrap().iter().any(|(k, _)| *k == j);
            if !has {
                if let Some(mut t) = self.make(MAX_PADS, false) {
                    let xi = if let Target::X(x) = &mut t { x.get_user_index().ok().map(|u| u + 1) } else { None };
                    info!("mando quieto para J{} (guardasitio: aún no ha pulsado; XInput {xi:?})", j + 1);
                    RESERVED.lock().unwrap().push((j, t));
                }
            }
        }
    }

    pub fn update(&mut self, st: &PadState) {
        let i = st.slot as usize;
        if i >= MAX_PADS {
            return;
        }
        if !st.connected {
            self.want[i] = 0;
            SENT.lock().unwrap()[i] = None;
            WANT.lock().unwrap()[i] = None;
            if let Some(mut t) = self.targets[i].take() {
                uncount(&mut self.counted[i]);
                VIRTUAL_XI.lock().unwrap()[i] = None;
                let r = t.unplug();
                info!("mando {} retirado ({})", i + 1, if r.is_ok() { "ok".to_string() } else { format!("{r:?}") });
            }
            return;
        }
        if self.targets[i].is_none() {
            // Primer mando de esta sesión: si ya tenía un «guardasitio» enchufado se queda con ese
            // (mismo número en el juego); si no, antes se enchufan quietos los de las plazas anteriores.
            let first = self.count() == 0;
            let reserved = if first { self.plaza.and_then(take_reserved) } else { None };
            if first && reserved.is_none() {
                self.keep_order();
            }
            let t = match reserved {
                Some(mut t) => {
                    self.listen_rumble(i, &mut t);
                    if let Target::X(x) = &mut t {
                        VIRTUAL_XI.lock().unwrap()[i] = x.get_user_index().ok();
                    }
                    info!("J{}: usa su mando guardasitio", self.plaza.map_or(0, |p| p + 1));
                    t
                }
                None => {
                    let Some(t) = self.make(i, true) else { return };
                    t
                }
            };
            self.created += 1;
            let xi = match (&t, VIRTUAL_XI.lock().unwrap()[i]) {
                (Target::X(_), Some(u)) => format!("XInput {}", u + 1),
                (Target::X(_), None) => "XInput ?".to_string(),
                (Target::D(_), _) => "DualShock 4".to_string(),
            };
            let alive = self.targets.iter().filter(|t| t.is_some()).count() + 1;
            let used: Vec<u32> = xinput_snapshot().iter().map(|x| x.0 + 1).collect();
            info!("mando {} conectado en el PC2 ({} virtual, {xi}; mandos de esta sesión ahora: {alive}, creados: {}; XInput ocupados en el PC2: {used:?}, PS4 virtuales: {})", i + 1, t.kind(), self.created, DS4_LIVE.load(std::sync::atomic::Ordering::SeqCst));
            self.targets[i] = Some(t);
            self.fails[i] = 0;
            if let Some(p) = self.plaza {
                *PLAZA_PADS.lock().unwrap().entry(p).or_default() += 1;
                self.counted[i] = Some(p);
            }
        }
        // Si la pulsación y la suelta llegan juntas (un tirón de la red o del PC2), el juego no
        // vería el botón: se mantiene pulsado al menos MIN_HOLD y la suelta se aplica después.
        let now = std::time::Instant::now();
        let gap = self.last_rx[i].replace(now).map(|t| (now - t).as_millis()).unwrap_or(0);
        // (lo último de ESTE jugador: dos invitados suelen usar el mismo hueco)
        let prev = self.want[i];
        let mut buttons = st.buttons;
        for b in 0..16 {
            let bit = 1u16 << b;
            if st.buttons & bit != 0 && prev & bit == 0 {
                self.down_at[i][b] = Some(now);
            } else if st.buttons & bit == 0 && prev & bit != 0 {
                if self.down_at[i][b].is_some_and(|t| now - t < MIN_HOLD) {
                    buttons |= bit;
                }
            }
        }
        if buttons != st.buttons {
            self.later[i] = Some(st.clone());
        } else {
            self.later[i] = None;
        }
        self.want[i] = buttons;
        let st = &PadState { buttons, ..st.clone() };
        let g = XGamepad {
            buttons: XButtons(st.buttons),
            left_trigger: st.lt,
            right_trigger: st.rt,
            thumb_lx: st.lx,
            thumb_ly: st.ly,
            thumb_rx: st.rx,
            thumb_ry: st.ry,
        };
        {
            // (registro de pulsaciones: lo que llega del PC1 y se aplica aquí)
            let mut w = WANT.lock().unwrap();
            let old = w[i].unwrap_or(0);
            if old != st.buttons {
                let (on, off) = (st.buttons & !old, old & !st.buttons);
                let mut t = String::new();
                if on != 0 {
                    t += &format!(" pulsa {}", crate::pads::bit_names(on));
                }
                if off != 0 {
                    t += &format!(" suelta {}", crate::pads::bit_names(off));
                }
                crate::pads::pad_log(&format!("mando J{} llega al PC2:{t} (paquete anterior hace {gap} ms)", i + 1));
            }
            w[i] = Some(st.buttons);
        }
        if let Some(t) = self.targets[i].as_mut() {
            self.pending[i] = None;
            match t.update(&g) {
                Ok(()) => {
                    self.fails[i] = 0;
                    SENT.lock().unwrap()[i] = Some(st.buttons);
                }
                Err(e) => {
                    // (se reintenta en `retry`: si no, esta pulsación se perdería)
                    self.pending[i] = Some((g, st.buttons));
                    if matches!(e, vigem_client::Error::TargetNotReady) && self.fails[i] < 200 {
                        // recién creado: aún no está listo
                        self.fails[i] += 1;
                    } else {
                        self.fails[i] += 1;
                        if self.fails[i] == 1 || self.fails[i] % 50 == 0 {
                            warn!("mandos: fallo al mover el mando {} ({e:?}, {} seguidos)", i + 1, self.fails[i]);
                        }
                        // (muchos fallos seguidos: el mando se ha perdido; quitarlo bien y recrearlo)
                        if self.fails[i] >= 100 {
                            if let Some(mut t) = self.targets[i].take() {
                                VIRTUAL_XI.lock().unwrap()[i] = None;
                                let r = t.unplug();
                                warn!("mandos: el mando {} no responde: se recrea (quitar: {r:?})", i + 1);
                            }
                            self.fails[i] = 0;
                            self.pending[i] = None;
                        }
                    }
                }
            }
        }
    }

    /// Reintenta los estados que el driver no aceptó (llamar a menudo).
    pub fn retry(&mut self) {
        for i in 0..MAX_PADS {
            if let Some(st) = self.later[i].clone() {
                let ready = (0..16).all(|b| st.buttons & (1 << b) != 0 || self.down_at[i][b].is_none_or(|t| t.elapsed() >= MIN_HOLD));
                if ready {
                    self.later[i] = None;
                    self.update(&st);
                }
            }
        }
        if self.pending.iter().all(|p| p.is_none()) || self.last_retry.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(15)) {
            return;
        }
        self.last_retry = Some(std::time::Instant::now());
        for i in 0..MAX_PADS {
            let Some((g, b)) = self.pending[i] else { continue };
            let Some(t) = self.targets[i].as_mut() else {
                self.pending[i] = None;
                continue;
            };
            match t.update(&g) {
                Ok(()) => {
                    if self.retries[i] > 0 {
                        info!("mandos: el mando {} acepta el estado tras {} reintentos", i + 1, self.retries[i]);
                    }
                    self.retries[i] = 0;
                    self.pending[i] = None;
                    self.fails[i] = 0;
                    SENT.lock().unwrap()[i] = Some(b);
                }
                Err(e) => {
                    self.retries[i] += 1;
                    if self.retries[i] == 60 || self.retries[i] % 2000 == 0 {
                        warn!("mandos: el mando {} sigue sin aceptar el estado ({e:?}, {} reintentos)", i + 1, self.retries[i]);
                    }
                }
            }
        }
    }

    /// Deja quietos (sin soltarlos) todos los mandos de esta sesión.
    pub fn neutral_all(&mut self) {
        self.pending = Default::default();
        for t in self.targets.iter_mut().flatten() {
            let _ = t.update(&XGamepad::default());
        }
    }

    /// ¿Hay una suelta esperando? (el bucle debe llamar a `retry` pronto)
    pub fn busy(&self) -> bool {
        self.later.iter().any(|l| l.is_some())
    }

    /// Cuántos mandos virtuales tiene ahora esta sesión.
    pub fn count(&self) -> usize {
        self.targets.iter().filter(|t| t.is_some()).count()
    }
}

/// ¿Está ya el driver de mandos virtuales?
pub fn bus_installed() -> bool {
    std::process::Command::new("sc")
        .args(["query", "ViGEmBus"])
        .creation_flags(0x0800_0000)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Instala ViGEmBus sin preguntar nada (desde la instalación de Bridge;Gate, que ya es
/// administrador): así no hay que hacerlo al entrar en la primera sesión.
pub fn install_silent() {
    if bus_installed() {
        return;
    }
    let path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(INSTALLER)));
    let Some(path) = path.filter(|p| p.exists()) else {
        warn!("mandos: falta {INSTALLER} junto a puente.exe");
        return;
    };
    match std::process::Command::new(&path).args(["/quiet", "/norestart"]).spawn() {
        Ok(mut c) => {
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_secs(180) {
                if let Ok(Some(st)) = c.try_wait() {
                    info!("mandos: ViGEmBus instalado con la instalación ({st})");
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            warn!("mandos: el instalador de ViGEmBus no acaba en 3 min");
        }
        Err(e) => warn!("mandos: no se pudo lanzar el instalador de ViGEmBus ({e})"),
    }
}

fn install() {
    // (en la autoprueba no: el instalador se quedaría esperando y colgaría la prueba)
    if std::env::var_os("PUENTE_PRUEBA").is_some() {
        info!("mandos: sin ViGEmBus (autoprueba: no se instala)");
        return;
    }
    let path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(INSTALLER)));
    let Some(path) = path.filter(|p| p.exists()) else {
        warn!("mandos: falta {INSTALLER} junto a puente.exe; instala ViGEmBus a mano para usar mandos");
        return;
    };
    println!("  Ha llegado un mando: Bridge;Gate va a instalar ViGEmBus (el driver de mandos virtuales).");
    println!("  Acepta el permiso de Windows EN EL PC2 (se instala solo, sin pasos).");
    // (sin asistente: solo el permiso de Windows)
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(path.as_os_str()), w!("/quiet /norestart"), None, SW_SHOWNORMAL) };
    if r.0 as isize <= 32 {
        warn!("mandos: no se pudo abrir el instalador de ViGEmBus");
    } else {
        info!("mandos: instalador de ViGEmBus abierto; los mandos funcionarán al terminar");
    }
}

/// Lo último que el driver aceptó para cada mando virtual (botones), para la autoprueba: en
/// Windows Server no hay driver de mandos Xbox y XInput no los ve aunque ViGEm los cree.
pub static SENT: std::sync::Mutex<[Option<u16>; MAX_PADS]> = std::sync::Mutex::new([None; MAX_PADS]);
/// Lo último que Puente pidió para cada mando virtual (botones), lo acepte o no el driver.
pub static WANT: std::sync::Mutex<[Option<u16>; MAX_PADS]> = std::sync::Mutex::new([None; MAX_PADS]);

/// Mandos XInput conectados en este PC ahora: (índice, botones, gatillo izq., gatillo der., stick izq. X).
/// (para la autoprueba y el registro)
pub fn xinput_snapshot() -> Vec<(u32, u16, u8, u8, i16)> {
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    (0..4)
        .filter_map(|i| {
            let mut st = XINPUT_STATE::default();
            (unsafe { XInputGetState(i, &mut st) } == 0).then(|| (i, st.Gamepad.wButtons.0, st.Gamepad.bLeftTrigger, st.Gamepad.bRightTrigger, st.Gamepad.sThumbLX))
        })
        .collect()
}

/// Índice XInput de cada mando virtual de Puente (para no confundirlos con los mandos físicos del PC2).
pub static VIRTUAL_XI: std::sync::Mutex<[Option<u32>; MAX_PADS]> = std::sync::Mutex::new([None; MAX_PADS]);

/// ¿Algún mando físico de este PC (no los virtuales de Puente) tiene SELECT+START pulsados?
pub fn local_combo() -> bool {
    let virt = *VIRTUAL_XI.lock().unwrap();
    xinput_snapshot().iter().any(|(i, b, ..)| !virt.contains(&Some(*i)) && b & 0x0030 == 0x0030)
}

/// Mandos «guardasitio» (hueco, mando): enchufados quietos para mantener el orden de los jugadores.
static RESERVED: std::sync::Mutex<Vec<(usize, Target)>> = std::sync::Mutex::new(Vec::new());

fn take_reserved(i: usize) -> Option<Target> {
    let mut r = RESERVED.lock().unwrap();
    let k = r.iter().position(|(j, _)| *j == i)?;
    Some(r.remove(k).1)
}

/// Quita los guardasitios de huecos que ya no tienen jugador.
pub fn keep_only(occupied: &[usize]) {
    RESERVED.lock().unwrap().retain(|(j, _)| occupied.contains(j));
}

/// Mandos enchufados por plaza (todas las sesiones).
static PLAZA_PADS: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<usize, usize>>> = std::sync::LazyLock::new(Default::default);

fn uncount(c: &mut Option<usize>) {
    if let Some(p) = c.take() {
        if let Some(n) = PLAZA_PADS.lock().unwrap().get_mut(&p) {
            *n = n.saturating_sub(1);
        }
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        for c in self.counted.iter_mut() {
            uncount(c);
        }
        let mut xi = VIRTUAL_XI.lock().unwrap();
        let (mut sent, mut want) = (SENT.lock().unwrap(), WANT.lock().unwrap());
        for (i, t) in self.targets.iter().enumerate() {
            if t.is_some() {
                sent[i] = None;
                want[i] = None;
                xi[i] = None;
            }
        }
    }
}

/// Mandos virtuales de invitados enchufados ahora (todas las sesiones).
pub fn guest_pads() -> usize {
    X_LIVE.load(std::sync::atomic::Ordering::SeqCst) + DS4_LIVE.load(std::sync::atomic::Ordering::SeqCst)
}
