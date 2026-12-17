//! Bucle de la app en Android (NativeActivity): ventana, entrada, interfaz P5 y vídeo.
use crate::entrada::Entrada;
use crate::mando_tactil::MandoTactil;
use crate::pintor::Pintor;
use crate::{app, net};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
use std::time::{Duration, Instant};

/// Alto lógico de la interfaz (en puntos de egui): el mismo que la pantalla de la Vita, para la
/// que están medidas las pantallas P5 de este cliente. El ancho sale de la proporción del móvil.
const ALTO_LOGICO: f32 = 544.0;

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

    let ctx = egui::Context::default();
    crate::estilo(&ctx);
    if let Err(e) = crate::empezar_cuenta() {
        tracing::error!("cuenta: {e:#}");
    }
    let mut app = app::App::new();
    crate::actualizar::empezar();
    let mut ent = Entrada::default();
    ent.ppp = 1.0;
    let mut pintor: Option<Pintor> = None;
    let t0 = Instant::now();
    let mut salir = false;
    let mut teclado = false;
    let mut mando = MandoTactil::new();
    let mut usuario = String::new();
    let mut t_usuario = Instant::now() - Duration::from_secs(10);
    // atajo tocado (botones de crate::atajos): llega a la pantalla como la tecla, en el fotograma siguiente
    let mut atajo_pendiente: Option<egui::Key> = None;

    while !salir {
        let jugando = matches!(app.pantalla, app::Pantalla::Jugando);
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
        let t = t0.elapsed().as_secs_f64();
        if let Ok(mut it) = aapp.input_events_iter() {
            loop {
                let mut seguir = false;
                let hubo = it.next(|e| {
                    seguir = true;
                    if ent.evento(&aapp, e, jugando, t) { InputStatus::Handled } else { InputStatus::Unhandled }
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
        ent.ppp = p.h as f32 / ALTO_LOGICO;
        ent.tick(t, jugando);
        let mut events = std::mem::take(&mut ent.eventos);
        if let Some(key) = atajo_pendiente.take() {
            for pressed in [true, false] {
                events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
            }
        }
        if std::mem::take(&mut ent.sala) && jugando {
            app.sala_alternar(&ctx);
            events.clear();
        }
        // «MIS CONTROLES» de la sala = editar el mando táctil
        if std::mem::take(&mut app.editar_mando) {
            mando.editar();
        }
        // «MIS CONTROLES» de Ajustes → Mandos = el editor sobre un fondo neutro, sin partida
        if std::mem::take(&mut app.editar_mando_ajustes) {
            mando.editar_neutro(&usuario);
        }
        let mando_activo = (jugando && app.sala.is_none() && (mando.editando() || !ent.hay_mando)) || (!jugando && mando.editando());
        if jugando && app.sala.is_none() {
            if ent.hay_mando {
                *app.pad.lock().unwrap() = ent.pad();
            }
            // (en la partida, las teclas del mando no mueven la interfaz)
            events.retain(|e| !matches!(e, egui::Event::Key { .. }));
        } else if jugando {
            *app.pad.lock().unwrap() = net::PadState { slot: 0, connected: true, ..Default::default() };
        }
        if !jugando && mando.editando() {
            // (editor desde Ajustes: las teclas no mueven la pantalla de debajo)
            events.retain(|e| !matches!(e, egui::Event::Key { .. }));
        }
        if mando_activo {
            // (los dedos son del mando táctil, no de la interfaz)
            events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::Touch { .. }));
        }
        if t_usuario.elapsed() > Duration::from_secs(5) {
            usuario = crate::account::info().and_then(|i| i.name).unwrap_or_default();
            t_usuario = Instant::now();
        }
        let juego = app.sesion.as_ref().map(|s| s.estado.lock().unwrap().status.name.clone()).unwrap_or_default();
        // teclado en pantalla cuando un campo de texto tiene el foco
        let quiere = ctx.egui_wants_keyboard_input();
        if quiere != teclado {
            if quiere {
                aapp.show_soft_input(true);
            } else {
                aapp.hide_soft_input(false);
            }
            teclado = quiere;
        }
        if let Some(img) = app.video_nuevo() {
            p.set_video(&img);
            app.video_devolver(img);
        }
        let (w, h) = (p.w as f32 / ent.ppp, p.h as f32 / ent.ppp);
        let mut input = crate::raw_input(t, events, w, h);
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ent.ppp);
        let mut salida = None;
        let dedos = ent.dedos.clone();
        let hay_mando = ent.hay_mando;
        let botones_atajos = !mando_activo && !(jugando && app.sala.is_none()) && !quiere;
        modo_de_prueba();
        let mut out = ctx.run_ui(input, |ui| {
            app.ui(ui);
            if botones_atajos {
                atajo_pendiente = crate::atajos::frame(ui.ctx(), ui.ctx().content_rect());
            } else {
                crate::atajos::olvidar();
            }
            if mando_activo {
                salida = Some(mando.frame(ui.ctx(), ui.ctx().content_rect(), &dedos, &usuario, &juego, hay_mando));
            }
        });
        if let Some(sal) = salida {
            if let Some(pad) = sal.pad {
                *app.pad.lock().unwrap() = pad;
            } else if mando.editando() {
                *app.pad.lock().unwrap() = net::PadState { slot: 0, connected: true, ..Default::default() };
            }
            if sal.sesion {
                app.sala_alternar(&ctx);
            }
        }
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let con_video = app.jugando_ahora();
        if !jugando {
            p.soltar_video();
        }
        p.paint(&mut out.textures_delta, prims, out.pixels_per_point, con_video);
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
