//! El agente del servicio: atiende con el PC bloqueado o con Puente cerrado, y el relevo con el Puente
//! del usuario.

use super::*;

/// Al cerrar las sesiones, pedir al PC1 que vuelva a conectar.
pub(super) static BYE_RECONNECT: AtomicBool = AtomicBool::new(false);

/// Agente de vigía (PC desbloqueado con Puente cerrado): al cerrarse, el PC1 sabe que se está
/// abriendo el Puente del usuario y espera más (BYE [2]).
pub(super) static VIGIA: AtomicBool = AtomicBool::new(false);

/// (vigía) alguien sin permiso de escritorio quiso entrar: abrir el Puente del usuario.
pub(super) static VIGIA_PIDE: AtomicBool = AtomicBool::new(false);

/// (agente) Por qué no entra un invitado de la partida: con el PC bloqueado solo se vería la
/// pantalla de bloqueo; de vigía (Puente cerrado) se está abriendo el del usuario.
pub(super) fn agent_no_guests() -> &'static str {
    if win::service::watch_mode() {
        "Bridge;Gate se está abriendo en ese PC: pide que te vuelvan a invitar en unos segundos"
    } else {
        "ese PC está bloqueado y ahora solo se ve su pantalla de bloqueo: podrás entrar cuando quien te invitó lo desbloquee y te vuelva a invitar"
    }
}

/// (agente) Aviso a quien intenta invitar.
pub(super) fn agent_no_invite() -> &'static str {
    if win::service::watch_mode() {
        "Bridge;Gate se está abriendo en este PC: vuelve a invitar en unos segundos, cuando se reconecte"
    } else {
        "este PC está bloqueado: desbloquéalo (escribe la contraseña de Windows) y vuelve a invitar. Con el PC bloqueado no pueden entrar invitados"
    }
}

/// ¿Atiende este proceso? El agente, siempre (el servicio decide cuándo existe); el Puente del
/// usuario cede mientras el PC está bloqueado si el servicio está instalado.
/// El agente se está cerrando: deja de atender ya.
pub(super) static AGENT_QUITTING: AtomicBool = AtomicBool::new(false);

pub(super) fn should_serve() -> bool {
    // (el PC2 de la autoprueba es otra identidad: atiende aunque el PC esté bloqueado con el agente del usuario)
    if std::env::var_os("PUENTE_AUTOPRUEBA_HOST").is_some() {
        return true;
    }
    if win::desktop::is_agent() {
        return !AGENT_QUITTING.load(Ordering::SeqCst);
    }
    !(win::desktop::session_locked() && win::desktop::agent_running())
}

/// Con el PC bloqueado y sin agente, el Puente normal no puede enseñar ni manejar la pantalla de
/// bloqueo (se vería negra y el ratón no respondería): mejor explicárselo al PC1.
pub(super) fn locked_without_agent() -> Option<String> {
    if win::desktop::is_agent() || !win::desktop::session_locked() || win::desktop::agent_running() {
        return None;
    }
    Some(if store::service_enabled() {
        "el PC2 está bloqueado y el servicio de Bridge;Gate no responde (en el PC2, desmarca y vuelve a marcar «Poder entrar con este PC bloqueado» en Mis conexiones)".into()
    } else {
        "el PC2 está bloqueado: desbloquéalo, o activa en el PC2 «Poder entrar con este PC bloqueado o recién encendido» (Mis conexiones)".into()
    })
}

/// `puente --agente`: el host como SYSTEM para la pantalla de bloqueo / inicio de sesión.
pub fn run_agent() -> Result<()> {
    // (sin la copia de los datos del usuario no hay identidad: se crearía otra y otro ID)
    anyhow::ensure!(store::service_dir().join("identidad.bin").exists(), "falta la copia de los datos para el servicio (abre Bridge;Gate con tu usuario una vez)");
    let h = start(0, Box::new(|_: &str, _: &str| false))?;
    win::desktop::announce_agent();
    info!("agente listo: atiende mientras el PC esté bloqueado{}", if win::service::watch_mode() { " (ahora de vigía: Puente cerrado)" } else { "" });
    // Vigía (Puente del usuario cerrado): en cuanto alguien entra, se abre su Puente, que toma el
    // relevo (el servicio cierra este agente y el PC1 se reconecta solo).
    {
        let active = h.active.clone();
        std::thread::spawn(move || {
            let mut last: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let someone = !active.lock().unwrap().members.is_empty();
                let watch = win::service::watch_mode();
                // (si deja de serlo es porque ya está el Puente del usuario, y el valor de antes vale para
                // el BYE; o porque se ha bloqueado el PC y el agente atiende la pantalla de bloqueo)
                if watch {
                    VIGIA.store(true, Ordering::SeqCst);
                } else if win::desktop::session_locked() {
                    VIGIA.store(false, Ordering::SeqCst);
                }
                let asked = VIGIA_PIDE.swap(false, Ordering::SeqCst);
                if (someone || asked) && watch && last.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                    last = Some(Instant::now());
                    win::service::open_user_puente();
                }
            }
        });
    }
    let active = h.active.clone();
    win::service::wait_quit_signal(move || {
        info!("agente: el servicio pide cerrar (PC desbloqueado)");
        AGENT_QUITTING.store(true, Ordering::SeqCst); // deja el servidor libre para el Puente del usuario
        // el PC1 estaba aquí: al salir de sus juegos, el PC vuelve a bloquearse
        // (de vigía no: el PC no estaba bloqueado, solo Puente cerrado)
        if VIGIA.load(Ordering::SeqCst) {
            info!("agente: relevo de vigía, el Puente del usuario toma el sitio");
        } else if let Some(a) = active.lock().unwrap().first() {
            store::set_marker("rebloquear.json", &a.peer_key, "");
        }
        BYE_RECONNECT.store(true, Ordering::SeqCst);
        active.lock().unwrap().stop_all();
        std::thread::sleep(Duration::from_millis(300));
        // (que las sesiones acaben y se quite la pantalla virtual: el servicio da 3 s antes de cerrarlo a la
        // fuerza. Si no da tiempo, la quita el Puente del usuario)
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(2200) && (!active.lock().unwrap().members.is_empty() || vdisplay::busy()) {
            std::thread::sleep(Duration::from_millis(50));
        }
        std::process::exit(0);
    });
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// Agente: estado que se enseña al PC1 mientras se desbloquea el PC para abrir un juego.
pub(super) static UNLOCK_STATUS: Mutex<Option<crate::library::GameStatus>> = Mutex::new(None);

/// La sesión empezó con el PC bloqueado: al salir de un juego (o desconectarse) se vuelve a bloquear.
pub(super) static RELOCK: AtomicBool = AtomicBool::new(false);

pub(super) fn lock_pc() {
    info!("vuelvo a bloquear el PC (la sesión empezó en la pantalla de bloqueo)");
    unsafe {
        let _ = windows::Win32::System::Shutdown::LockWorkStation();
    }
}

/// Agente: el PC1 pide un juego con el PC bloqueado → se desbloquea (con el PIN guardado, o lo
/// escribe él viendo la pantalla) y el Puente del usuario lo abre al tomar el relevo.
pub(super) fn agent_launch(peer: &str, id: &str, denied: &[String]) {
    let Some(g) = store::exported_library().1.into_iter().find(|g| g.id == id && !denied.contains(&g.id)) else {
        warn!("el PC1 pidió un juego al que no tiene acceso: {id}");
        return;
    };
    // (un desbloqueo a la vez: dos a la vez mezclarían las teclas del PIN)
    static UNLOCKING: AtomicBool = AtomicBool::new(false);
    static ATTEMPTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if UNLOCKING.load(Ordering::SeqCst) {
        return;
    }
    store::set_marker("pendiente.json", peer, id);
    // Vigía (PC desbloqueado, Puente cerrado): no hay que desbloquear; el Puente del usuario se
    // está abriendo y abrirá el juego al tomar el relevo.
    if win::service::watch_mode() {
        info!("juego pedido con Puente cerrado: {} (se abre al tomar el relevo)", g.name);
        *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus { state: "abriendo".into(), name: g.name, msg: "Abriendo Bridge;Gate en el otro PC…".into(), desk: String::new() });
        win::service::open_user_puente();
        return;
    }
    // Nunca se enseña la pantalla de bloqueo sin que el PC1 lo pida («Ver el escritorio»).
    let Some(pin) = store::unlock_pin() else {
        info!("juego pedido con el PC bloqueado: {} (sin PIN guardado)", g.name);
        *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus {
            state: "error".into(),
            name: g.name,
            msg: "el PC está bloqueado y no tiene PIN guardado: desbloquéalo con «Ver el escritorio» y se abrirá el juego".into(),
            desk: String::new(),
        });
        return;
    };
    let retry = ATTEMPTS.fetch_add(1, Ordering::SeqCst) > 0;
    info!("juego pedido con el PC bloqueado: {} (desbloqueo automático{})", g.name, if retry { ", reintento" } else { "" });
    *UNLOCK_STATUS.lock().unwrap() = Some(crate::library::GameStatus { state: "desbloqueando".into(), name: g.name, msg: "Desbloqueando el PC…".into(), desk: String::new() });
    UNLOCKING.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        win::desktop::type_unlock(&pin, retry);
        for _ in 0..12 {
            std::thread::sleep(Duration::from_millis(500));
            if !win::desktop::session_locked() {
                break;
            }
        }
        if win::desktop::session_locked() {
            warn!("el PIN guardado no ha desbloqueado el PC");
            if let Some(st) = &mut *UNLOCK_STATUS.lock().unwrap() {
                st.msg = "no se pudo desbloquear con el PIN guardado: pulsa el juego para reintentar (o desbloquéalo con «Ver el escritorio»)".into();
                st.state = "error".into();
            }
        }
        UNLOCKING.store(false, Ordering::SeqCst);
    });
}
