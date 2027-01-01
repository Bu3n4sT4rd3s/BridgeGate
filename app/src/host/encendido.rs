//! Encendido a distancia de este PC: qué hay preparado, publicarlo, la prueba y el apagado automático.

use super::*;

/// Estado del encendido a distancia de este PC (para la ventana de Puente).
#[derive(Default, Clone)]
pub struct WakeState {
    pub report: Option<win::wake::Report>,
    pub analyzing: bool,
    /// Resultado de la última prueba de encendido (Some(true) = funcionó).
    pub test: Option<bool>,
    /// Apagado automático avisado (se puede cancelar).
    pub shutdown_pending: bool,
}

pub static WAKE: Mutex<Option<WakeState>> = Mutex::new(None);

pub(super) static WAKE_REFRESH: AtomicBool = AtomicBool::new(true);

pub(super) static WAKE_CANCEL: AtomicBool = AtomicBool::new(false);

/// Volver a analizar y publicar (al cambiar los ajustes o tras prepararlo).
pub fn wake_refresh() {
    WAKE_REFRESH.store(true, Ordering::SeqCst);
}

/// El usuario cancela el apagado automático avisado.
pub fn wake_cancel_shutdown() {
    WAKE_CANCEL.store(true, Ordering::SeqCst);
}

pub fn wake_state() -> WakeState {
    WAKE.lock().unwrap().clone().unwrap_or_default()
}

pub(super) fn set_wake_state(f: impl FnOnce(&mut WakeState)) {
    let mut g = WAKE.lock().unwrap();
    f(g.get_or_insert_with(Default::default));
}

/// Hilo del encendido a distancia: analiza el PC, abre el puerto en el router y publica cómo
/// encenderlo (cada 30 min o al cambiar algo); y si se encendió a distancia, lo apaga al acabar.
pub(super) fn spawn_wake_thread(active: Arc<Mutex<Room>>, host_id: String) {
    use std::os::windows::process::CommandExt;
    let _ = std::thread::Builder::new().name("encendido".into()).spawn(move || {
        // ¿había una prueba de encendido pendiente?
        if let Some(ok) = crate::encendido::take_test() {
            info!("prueba de encendido a distancia: {}", if ok { "FUNCIONÓ (se encendió solo)" } else { "no se encendió a distancia" });
            if ok {
                crate::encendido::clear_woken(); // (era una prueba: no apagar)
            }
            set_wake_state(|w| w.test = Some(ok));
        }
        std::thread::sleep(Duration::from_secs(15));
        // (None = aún no; a un Instant no se le puede restar más de lo que lleva encendido el PC)
        let mut last_pub: Option<Instant> = None;
        let mut auto = crate::encendido::AutoOff::new(Instant::now());
        let mut wake_said = Vec::new();
        loop {
            let prof = crate::profile::profile();
            // (sin cuenta todavía no hay dónde publicarlo: se espera)
            let due = WAKE_REFRESH.load(Ordering::SeqCst) || last_pub.is_none_or(|t| t.elapsed() > Duration::from_secs(1800));
            if due && prof.wake_on && !win::desktop::is_agent() && crate::account::my_account().is_some() {
                WAKE_REFRESH.store(false, Ordering::SeqCst);
                last_pub = Some(Instant::now());
                set_wake_state(|w| w.analyzing = true);
                let mut r = win::wake::analyze();
                let (port, text, ok, cgnat) = win::wake::open_router(&host_id);
                r.router = text;
                r.router_ok = ok;
                r.cgnat = cgnat;
                // MACs: primero las de cable (desde apagado solo despierta por cable)
                let mut macs: Vec<String> = r.adapters.iter().filter(|a| !a.wifi).chain(r.adapters.iter().filter(|a| a.wifi)).map(|a| a.mac.replace(':', "-")).filter(|m| crate::library::magic_packet(m).is_some()).collect();
                macs.dedup();
                // (al registro, solo si ha cambiado algo: se mira cada media hora)
                let lines = win::wake::verdict(&r);
                let news = lines != wake_said;
                for (ok, line) in lines.iter().filter(|_| news) {
                    info!("encendido: {} {line}", match ok { Some(true) => "✓", Some(false) => "✗", None => "·" });
                }
                wake_said = lines;
                if !macs.is_empty() {
                    crate::account::send(puente_proto::AccReq::WakeInfo { json: crate::encendido::info_json(&macs, port, prof.wake_friends) });
                }
                set_wake_state(|w| {
                    w.report = Some(r);
                    w.analyzing = false;
                });
            }
            // apagado automático: solo si se encendió a distancia
            if WAKE_CANCEL.swap(false, Ordering::SeqCst) {
                crate::encendido::clear_woken();
                shutdown_cancel();
                set_wake_state(|w| w.shutdown_pending = false);
                info!("encendido: apagado automático cancelado por el usuario");
            }
            if crate::encendido::woken() {
                let remote = active.lock().unwrap().members.iter().any(|m| m.peer_key != crate::room::LOCAL_KEY);
                let local = LOCAL.lock().unwrap().is_some();
                match auto.tick(Instant::now(), remote, local) {
                    crate::encendido::Off::ShutdownSoon => {
                        info!("encendido: se encendió a distancia y ya no hay nadie: se apaga en 60 s");
                        crate::encendido::clear_woken();
                        set_wake_state(|w| w.shutdown_pending = true);
                        let _ = std::process::Command::new("shutdown")
                            .args(["/s", "/t", "60", "/c", "Bridge;Gate: este PC se encendió a distancia y ya no lo usa nadie. Se apagará en 1 minuto (para evitarlo: abre Bridge;Gate → Cancelar apagado)."])
                            .creation_flags(0x0800_0000)
                            .spawn();
                    }
                    crate::encendido::Off::Cancel => shutdown_cancel(),
                    crate::encendido::Off::Nothing => {}
                }
            } else if wake_state().shutdown_pending {
                // (marca ya borrada al avisar: si alguien vuelve en ese minuto, se cancela)
                let remote = active.lock().unwrap().members.iter().any(|m| m.peer_key != crate::room::LOCAL_KEY);
                if remote || LOCAL.lock().unwrap().is_some() {
                    shutdown_cancel();
                    set_wake_state(|w| w.shutdown_pending = false);
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}

pub(super) fn shutdown_cancel() {
    use std::os::windows::process::CommandExt;
    info!("encendido: apagado automático cancelado");
    let _ = std::process::Command::new("shutdown").arg("/a").creation_flags(0x0800_0000).status();
}

/// Prueba de encendido: pide al servidor que lo encienda dentro de 90 s y apaga el PC.
pub fn wake_test() {
    use std::os::windows::process::CommandExt;
    let Some(me) = crate::account::my_device_id() else { return };
    crate::encendido::mark_test();
    crate::account::send(puente_proto::AccReq::Wake { device: me, delay_secs: 90 });
    info!("prueba de encendido: el servidor lo encenderá en 90 s; apagando…");
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(4));
        let _ = std::process::Command::new("shutdown").args(["/s", "/t", "0"]).creation_flags(0x0800_0000).status();
    });
}
