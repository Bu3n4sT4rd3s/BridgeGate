//! Bucle de la app en Android (NativeActivity): ventana, entrada, interfaz P5 y vídeo.
use crate::marco::Marco;
use crate::pintor::Pintor;
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use std::time::Duration;

fn propiedad(nombre: &str) -> String {
    unsafe extern "C" {
        fn __system_property_get(name: *const std::ffi::c_char, value: *mut std::ffi::c_char) -> i32;
    }
    let n = std::ffi::CString::new(nombre).unwrap();
    let mut buf = [0 as std::ffi::c_char; 92];
    // SAFETY: el valor de una propiedad cabe en PROP_VALUE_MAX (92) bytes.
    let len = unsafe { __system_property_get(n.as_ptr(), buf.as_mut_ptr()) };
    if len <= 0 {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

#[unsafe(no_mangle)]
fn android_main(aapp: AndroidApp) {
    let dir = aapp.internal_data_path().unwrap_or_else(|| "/data/local/tmp/puente".into());
    let _ = std::fs::create_dir_all(&dir);
    let modelo = propiedad("ro.product.model");
    // SAFETY: al arrancar, antes de abrir ningún hilo nuestro.
    unsafe {
        std::env::set_var("PUENTE_DIR", &dir);
        std::env::set_var("HOSTNAME", if modelo.is_empty() { "Android".to_string() } else { modelo.clone() });
    }
    let panic_path = dir.join("panic.txt");
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::write(&panic_path, format!("{info}\n"));
        crate::registro::logcat(6, &format!("pánico: {info}"));
        tracing::error!("pánico: {info}");
    }));
    crate::registro::init(&dir.join("puente.log"));
    crate::permisos::init(aapp.vm_as_ptr(), aapp.activity_as_ptr());
    tracing::info!("Bridge;Gate para Android ({modelo}, Android {}), compilación {}", propiedad("ro.build.version.release"), crate::update::BUILD);

    let mut m = Marco::new();
    let mut pintor: Option<Pintor> = None;
    let mut salir = false;
    let mut teclado = false;

    while !salir {
        let jugando = m.jugando();
        let visible = pintor.as_ref().is_some_and(|p| p.tiene_ventana());
        let espera = if visible { Duration::ZERO } else { Duration::from_millis(100) };
        aapp.poll_events(Some(espera), |ev| match ev {
            PollEvent::Main(MainEvent::InitWindow { .. }) => {
                if let Some(w) = aapp.native_window() {
                    let ptr = w.ptr().as_ptr() as *mut std::ffi::c_void;
                    match pintor.as_mut() {
                        Some(p) => {
                            if let Err(e) = p.ventana(ptr) {
                                tracing::error!("ventana: {e:#}");
                            }
                        }
                        None => match Pintor::new(ptr) {
                            Ok(p) => {
                                tracing::info!("pantalla {}x{}", p.w, p.h);
                                pintor = Some(p);
                            }
                            Err(e) => tracing::error!("EGL: {e:#}"),
                        },
                    }
                }
            }
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                if let Some(p) = pintor.as_mut() {
                    p.soltar_ventana();
                }
            }
            PollEvent::Main(MainEvent::Destroy) => salir = true,
            _ => {}
        });
        let t = m.t();
        if let Ok(mut it) = aapp.input_events_iter() {
            loop {
                let mut seguir = false;
                let hubo = it.next(|e| {
                    seguir = true;
                    if m.ent.evento(&aapp, e, jugando, t) { InputStatus::Handled } else { InputStatus::Unhandled }
                });
                if !hubo || !seguir {
                    break;
                }
            }
        }
        let Some(p) = pintor.as_mut() else { continue };
        if !p.tiene_ventana() {
            continue;
        }
        p.medir();
        if p.w == 0 || p.h == 0 {
            continue;
        }
        modo_de_prueba();
        let quiere = m.fotograma(p).teclado;
        // teclado en pantalla cuando un campo de texto tiene el foco
        if quiere != teclado {
            if quiere {
                aapp.show_soft_input(true);
            } else {
                aapp.hide_soft_input(false);
            }
            teclado = quiere;
        }
    }
    tracing::info!("fin");
}

/// Solo para la prueba del emulador: `adb shell setprop debug.puente.modo tactil|mando|teclado` fija
/// cómo se enseñan las teclas (el emulador no tiene teclado físico de verdad). Sin la propiedad (lo
/// normal, también en un móvil), nada. Se mira una vez por segundo.
fn modo_de_prueba() {
    use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};
    static ULTIMA: AtomicU64 = AtomicU64::new(0);
    static FORZADO: AtomicU8 = AtomicU8::new(255);
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if ULTIMA.swap(ahora, Relaxed) != ahora {
        let mut buf = [0u8; 92]; // PROP_VALUE_MAX
        let n = unsafe { libc::__system_property_get(c"debug.puente.modo".as_ptr(), buf.as_mut_ptr() as *mut libc::c_char) };
        let v = std::str::from_utf8(&buf[..n.max(0) as usize]).unwrap_or("");
        FORZADO.store(
            match v {
                "tactil" => crate::textos::MODO_TACTIL,
                "mando" => crate::textos::MODO_MANDO,
                "teclado" => crate::textos::MODO_TECLADO,
                _ => 255,
            },
            Relaxed,
        );
    }
    let f = FORZADO.load(Relaxed);
    if f != 255 {
        crate::textos::MODO.store(f, Relaxed);
    }
}

/// Solo para la prueba del emulador: `adb shell setprop debug.puente.sala muestra` llena la sala de
/// la partida con una muestra (jugadores, espectador, chat y juegos) para ver la sala del móvil
/// (spec-android §4) entera; el PC de pruebas no tiene sala. `voto`, `votado` y `peticion` añaden
/// a la muestra una votación (sin votar o ya votada) o una petición (spec §5). Sin la propiedad, nada.
pub fn muestra_sala() -> bool {
    !muestra_variante().is_empty()
}

/// La variante de la sala de muestra («muestra», «voto», «votado», «peticion») o "" sin ella.
pub fn muestra_variante() -> &'static str {
    use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};
    static ULTIMA: AtomicU64 = AtomicU64::new(0);
    static V: AtomicU8 = AtomicU8::new(0);
    const NOMBRES: [&str; 5] = ["", "muestra", "voto", "votado", "peticion"];
    let ahora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if ULTIMA.swap(ahora, Relaxed) != ahora {
        let mut buf = [0u8; 92];
        let n = unsafe { libc::__system_property_get(c"debug.puente.sala".as_ptr(), buf.as_mut_ptr() as *mut libc::c_char) };
        let v = std::str::from_utf8(&buf[..n.max(0) as usize]).unwrap_or("");
        V.store(NOMBRES.iter().position(|x| !x.is_empty() && *x == v).unwrap_or(0) as u8, Relaxed);
    }
    NOMBRES[V.load(Relaxed) as usize]
}
