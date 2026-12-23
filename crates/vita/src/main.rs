//! Bridge;Gate para PS Vita (cliente). V1: la interfaz P5 de la app tal cual (app/src/ui/p5),
//! la cuenta y la conexión con los mismos módulos que el PC (app/src/*.rs incluidos sin copiar),
//! vídeo H.264 por hardware (sceAvcdec) y el mando de la Vita. Ver investigacion/vita.md.

mod app;
mod actualizar;
mod biblio;
mod cfg;
mod sesion;
mod ui;
pub mod video;
mod sps;
mod caratulas;
pub mod textos;
mod audio;
#[cfg(target_os = "vita")]
mod input;
#[cfg(target_os = "vita")]
mod sdl;
#[cfg(target_os = "vita")]
mod prueba;
#[cfg(not(target_os = "vita"))]
mod anfitrion;

// --- Los mismos módulos que la app de PC (sin copiar código): red, cifrado, cuenta, conexión. ---
#[path = "../../../app/src/account.rs"]
mod account;
#[path = "../../../app/src/auth.rs"]
mod auth;
#[path = "../../../app/src/connect.rs"]
mod connect;
#[path = "../../../app/src/controls.rs"]
#[allow(dead_code)]
mod controls;
#[path = "../../../app/src/ice.rs"]
mod ice;
#[path = "../../../app/src/library.rs"]
#[allow(dead_code)]
mod library;
#[path = "../../../app/src/net.rs"]
mod net;
#[path = "../../../app/src/notas.rs"]
#[allow(dead_code)]
mod notas;
#[path = "../../../app/src/ordenes.rs"]
#[allow(dead_code)]
mod ordenes;
#[path = "../../../app/src/calidad.rs"]
#[allow(dead_code)]
mod calidad;
#[path = "../../../app/src/room.rs"]
#[allow(dead_code)]
mod room;
#[path = "../../../app/src/signal_client.rs"]
mod signal_client;
#[path = "../../../app/src/store.rs"]
mod store;
#[path = "../../../app/src/stun.rs"]
mod stun;
#[path = "../../../app/src/turn.rs"]
mod turn;
// Lo que esos módulos piden de otras partes de la app que en la Vita no existen o son mínimas.
mod shims;
use shims::{encendido, pads, portatil, profile, update, win, xp};
#[allow(unused_imports)]
use win as _win;

use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Montón de newlib para la app (el resto queda para GXM y el decodificador).
#[cfg(target_os = "vita")]
#[unsafe(no_mangle)]
pub static _newlib_heap_size_user: u32 = 192 * 1024 * 1024;

fn raw_input(t: f64, events: Vec<egui::Event>, w: f32, h: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
        time: Some(t),
        events,
        focused: true,
        max_texture_side: Some(4096),
        ..Default::default()
    }
}

fn estilo(ctx: &egui::Context) {
    cfg::apply(&cfg::get());
    let mut fonts = egui::FontDefinitions::default();
    ui::p5::add_fonts(&mut fonts);
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
}

/// Sesión con el servidor: la cuenta, los amigos y los PCs (este equipo se registra pero no
/// comparte pantalla), igual que el cliente de Mac.
fn empezar_cuenta() -> anyhow::Result<()> {
    let store = store::Store::open()?;
    let identity = store.identity()?;
    let ctx = Arc::new(connect::HostCtx {
        store,
        identity,
        server: connect::ServerInfo::default(),
        guard: Mutex::new(Default::default()),
        pairing: Mutex::new(None),
        approver: Box::new(|_: &str, _: &str| false),
        on_connected: Box::new(|_| {}),
        can_connect: Box::new(|_: &str| Some("la PS Vita no comparte su pantalla".to_string())),
        should_serve: Box::new(|| true),
        force_relay: false,
    });
    std::thread::Builder::new().name("servidor".into()).stack_size(512 * 1024).spawn(move || connect::run_host(ctx))?;
    Ok(())
}

/// Registro en un archivo (en la Vita no hay consola).
fn registro(path: &std::path::Path) {
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = tracing_subscriber_lite::init(f);
    }
}

mod tracing_subscriber_lite {
    //! Un suscriptor mínimo de `tracing` que escribe cada evento en una línea (sin dependencias).
    use std::io::Write;
    use std::sync::Mutex;
    use tracing::field::{Field, Visit};
    use tracing::{Event, Metadata, Subscriber, span};

    struct Lite(Mutex<std::fs::File>);
    struct Msg(String);
    impl Visit for Msg {
        fn record_debug(&mut self, f: &Field, v: &dyn std::fmt::Debug) {
            if f.name() == "message" {
                self.0 += &format!("{v:?}");
            } else {
                self.0 += &format!(" {}={v:?}", f.name());
            }
        }
    }
    impl Subscriber for Lite {
        fn enabled(&self, m: &Metadata) -> bool {
            *m.level() <= tracing::Level::INFO
        }
        fn new_span(&self, _: &span::Attributes) -> span::Id {
            span::Id::from_u64(1)
        }
        fn record(&self, _: &span::Id, _: &span::Record) {}
        fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
        fn event(&self, e: &Event) {
            let mut m = Msg(String::new());
            e.record(&mut m);
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(self.0.lock().unwrap(), "{t} {} {}: {}", e.metadata().level(), e.metadata().target(), m.0);
        }
        fn enter(&self, _: &span::Id) {}
        fn exit(&self, _: &span::Id) {}
    }
    pub fn init(f: std::fs::File) -> Result<(), tracing::subscriber::SetGlobalDefaultError> {
        tracing::subscriber::set_global_default(Lite(Mutex::new(f)))
    }
}

#[cfg(target_os = "vita")]
fn main() {
    let dir = "ux0:data/puente";
    let _ = std::fs::create_dir_all(dir);
    // SAFETY: al arrancar, antes de abrir ningún hilo.
    unsafe {
        std::env::set_var("PUENTE_DIR", dir);
        std::env::set_var("HOSTNAME", "PS Vita");
        // (las notas de versión vistas, como en el PC: en la carpeta de la app)
        std::env::set_var("HOME", dir);
    }
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::write("ux0:data/puente/panic.txt", format!("{info}\n"));
        tracing::error!("pánico: {info}");
    }));
    registro(std::path::Path::new("ux0:data/puente/puente.log"));
    tracing::info!("Bridge;Gate para PS Vita, compilación {}", update::BUILD);
    let mut painter = sdl::Painter::new().unwrap_or_else(|e| panic!("{e}"));
    input::init();
    let ctx = egui::Context::default();
    estilo(&ctx);
    if let Err(e) = empezar_cuenta() {
        tracing::error!("cuenta: {e:#}");
    }
    let mut app = app::App::new();
    actualizar::empezar();
    let mut inp = input::Input::default();
    let t0 = Instant::now();
    // (el teclado en pantalla se abre una vez por campo enfocado; ✕ lo vuelve a abrir)
    let mut campo: Option<egui::Id> = None;
    let mut ss_antes = false;
    let mut ss_t: Option<Instant> = None;
    let mut intro_pendiente = 0u8;
    let mut prueba_ord = prueba::Prueba::default();
    loop {
        // versión nueva ya instalada: la app se vuelve a abrir (fuera de una partida)
        if actualizar::RELANZAR.swap(false, std::sync::atomic::Ordering::SeqCst) && !matches!(app.pantalla, app::Pantalla::Jugando) {
            actualizar::relanzar();
        }
        let t = t0.elapsed().as_secs_f64();
        let mut events = Vec::new();
        let (sim, captura) = prueba_ord.tick();
        painter.captura = captura;
        inp.poll(t, &mut events, &sim);
        let jugando = matches!(app.pantalla, app::Pantalla::Jugando);
        // START + SELECT abre o cierra la sala de la partida (como Ctrl+Mayús+O en el PC)
        let ss = sdl_vita_start_select(inp.raw.0);
        if jugando && ss && !ss_antes {
            app.sala_alternar(&ctx);
            events.clear();
        }
        ss_antes = ss;
        if jugando && app.sala.is_none() {
            // el mando entero va al otro PC (START o SELECT solos, tras 120 ms: si no, al pulsar
            // los dos para abrir la sala, el primero llegaría al juego un instante)
            let mut p = input::pad(&inp, cfg::get().rear_triggers);
            if p.buttons & 0x0030 != 0 {
                let since = *ss_t.get_or_insert_with(Instant::now);
                if since.elapsed().as_millis() < 120 {
                    p.buttons &= !0x0030;
                }
            } else {
                ss_t = None;
            }
            *app.pad.lock().unwrap() = p;
            events.clear();
        } else if jugando {
            // (con la sala abierta, el mando mueve la sala y el otro PC no recibe nada)
            *app.pad.lock().unwrap() = net::PadState { slot: 0, connected: true, ..Default::default() };
        }
        // teclado de la Vita
        let escribiendo = ctx.egui_wants_keyboard_input();
        let foco = if escribiendo { ctx.memory(|m| m.focused()) } else { None };
        // (pruebas en Vita3K, cuyo teclado no recibe texto desde xdotool: si existe
        // ux0:data/puente/prueba-teclado.txt, cada línea es lo que se «escribe» en un campo)
        let mut prueba: Option<String> = None;
        if foco != campo {
            if foco.is_some() {
                prueba = texto_de_prueba();
                if prueba.is_none() {
                    painter.abrir_teclado();
                }
            } else {
                painter.cerrar_teclado();
            }
            campo = foco;
        }
        if escribiendo && !painter.teclado_abierto() {
            let mut abrir = false;
            events.retain(|e| {
                let ok = matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, .. });
                abrir |= ok;
                !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. })
            });
            if abrir {
                painter.abrir_teclado();
            }
        }
        if intro_pendiente == 1 {
            events.push(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE });
            events.push(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: egui::Modifiers::NONE });
        }
        intro_pendiente = intro_pendiente.saturating_sub(1);
        let mut sdl_evs = painter.eventos();
        if let Some(t) = prueba {
            sdl_evs.push(sdl::Evento::Texto(t));
            sdl_evs.push(sdl::Evento::Intro);
        }
        for ev in sdl_evs {
            match ev {
                // (el teclado de la Vita devuelve el texto entero: sustituye al del campo)
                sdl::Evento::Texto(s) => events.extend(texto_teclado(&s)),
                // (un fotograma después del texto: si llegan juntos, el campo se cierra antes de recibirlo)
                sdl::Evento::Intro => intro_pendiente = 2,
            }
        }
        if let Some(img) = app.video_nuevo() {
            painter.set_video(&img);
            app.video_devolver(img);
        }
        let out = ctx.run_ui(raw_input(t, events, sdl::W as f32, sdl::H as f32), |ui| app.ui(ui));
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let con_video = app.jugando_ahora();
        if !jugando {
            painter.soltar_video();
        }
        painter.paint(&out.textures_delta, prims, out.pixels_per_point, con_video);
    }
}

/// Lo que manda el teclado de la Vita al terminar (el texto entero) como eventos de egui: se
/// selecciona todo lo del campo y se sustituye; luego Intro.
fn texto_teclado(s: &str) -> Vec<egui::Event> {
    let k = |key: egui::Key, pressed: bool, m: egui::Modifiers| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m };
    let mut v = vec![k(egui::Key::A, true, egui::Modifiers::COMMAND), k(egui::Key::A, false, egui::Modifiers::COMMAND)];
    if s.is_empty() {
        v.push(k(egui::Key::Backspace, true, egui::Modifiers::NONE));
    } else {
        v.push(egui::Event::Text(s.to_string()));
    }
    v
}

/// Siguiente línea de `prueba-teclado.txt` (y se quita del archivo).
#[cfg(target_os = "vita")]
fn texto_de_prueba() -> Option<String> {
    let path = "ux0:data/puente/prueba-teclado.txt";
    let s = std::fs::read_to_string(path).ok()?;
    let mut lines: Vec<&str> = s.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let first = lines.remove(0).to_string();
    let _ = std::fs::write(path, lines.join("\n"));
    tracing::info!("teclado de prueba: «{first}»");
    Some(first)
}

#[cfg(target_os = "vita")]
fn sdl_vita_start_select(b: u32) -> bool {
    use vitasdk_sys as sce;
    let m = sce::SCE_CTRL_START as u32 | sce::SCE_CTRL_SELECT as u32;
    b & m == m
}

/// Fuera de la Vita:
/// - sin argumentos: unos fotogramas de la interfaz sin pantalla (prueba de CI);
/// - `anfitrion …`: un PC de pruebas que emite un vídeo H.264 para probar la Vita (ver anfitrion.rs).
#[cfg(not(target_os = "vita"))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("anfitrion") {
        if let Err(e) = anfitrion::run(&args[1..]) {
            eprintln!("anfitrión: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    let dir = std::env::temp_dir().join(format!("puente-vita-prueba-{}", std::process::id()));
    // SAFETY: al arrancar, antes de abrir ningún hilo.
    unsafe { std::env::set_var("PUENTE_DIR", &dir) };
    let ctx = egui::Context::default();
    estilo(&ctx);
    let mut app = app::App::new();
    let t0 = Instant::now();
    let mut n_prims = 0;
    let key = |k: egui::Key, m: egui::Modifiers| vec![egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }, egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m }];
    let none = egui::Modifiers::NONE;
    let mut campo: Option<egui::Id> = None;
    let mut intro = false;
    for i in 0..240 {
        let t = i as f64 / 60.0;
        // (sin servidor: a los 30 fotogramas, la bienvenida como si no hubiera cuenta)
        if i == 30 {
            app.pantalla = app::Pantalla::Primera;
        }
        // VINCULAR A MI CUENTA y escribir la cuenta como lo hace el teclado de la Vita
        let mut ev = match i {
            90 => key(egui::Key::ArrowRight, none),
            100 => key(egui::Key::Enter, none),
            _ => vec![],
        };
        let foco = if ctx.egui_wants_keyboard_input() { ctx.memory(|m| m.focused()) } else { None };
        if foco != campo {
            if foco.is_some() {
                ev.extend(texto_teclado("zzpruebavita1"));
                intro = true;
            }
            campo = foco;
        } else if intro {
            // (el Intro del teclado, un fotograma después: si llega con el texto, el campo se cierra antes de recibirlo)
            ev.extend(key(egui::Key::Enter, none));
            intro = false;
        }
        let out = ctx.run_ui(raw_input(t, ev, 960.0, 544.0), |ui| app.ui(ui));
        n_prims = ctx.tessellate(out.shapes, out.pixels_per_point).len();
    }
    println!("campo de la cuenta: «{}»", app.campo_cuenta());
    assert_eq!(app.campo_cuenta(), "zzpruebavita1", "el texto del teclado de la Vita no llega al campo");
    let _ = std::fs::remove_dir_all(&dir);
    println!("240 fotogramas en {:?} ({} primitivas en el último)", t0.elapsed(), n_prims);
    let _ = registro;
}
