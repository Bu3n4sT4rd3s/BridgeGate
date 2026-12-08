//! Puente — juego remoto PC1 → PC2. Un único ejecutable con modo host y modo cliente.
//!
//! Uso (F2, por internet a través del servidor propio):
//!   PC2:  puente --host [--monitor N]          (muestra su ID; orden «e» = código de emparejamiento)
//!   PC1:  puente --emparejar <ID_PC2> <CÓDIGO>  (solo la primera vez)
//!   PC1:  puente --cliente [ID_PC2] [--res 1920x1080] [--fps 60] [--mbps 15] [--codec auto|h264|hevc] [--relay]

// Programa de ventanas: así Windows no abre una consola cada vez que se arranca Puente (al abrirlo,
// al reiniciarse tras una actualización, los ayudantes…). Los modos de texto se enganchan a la
// consola desde la que se lancen (ver `attach_console`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod account;
mod archivos;
mod clip;
mod pads;
mod atajos;
mod auth;
mod calidad;
mod cc;
mod connect;
mod ice;
mod controls;
mod keypad;
mod latencia;
mod library;
mod net;
mod pacer;
mod profile;
mod room;
mod emu;
mod epic;
mod encendido;
mod signal_client;
mod store;
mod stun;
mod turn;
mod ui;
mod update;
mod upnp;
mod xp;
mod portatil;
#[cfg(windows)]
mod client;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod win;
#[cfg(windows)]
mod autoprueba;
#[cfg(windows)]
mod prueba_overlay;
mod pruebatotal;

use anyhow::{Context, Result, bail};

const USO: &str = "\
uso:
  puente --host [--monitor N]
  puente --emparejar <ID_PC2> <CÓDIGO>
  puente --cliente [ID_PC2] [--res ANCHOxALTO] [--fps N] [--mbps N] [--codec auto|h264|hevc] [--relay]
  (o sin opciones, para ver el menú)";

fn init_logging() {
    use tracing_subscriber::{Layer, filter::Targets, fmt, layer::SubscriberExt, util::SubscriberInitExt};
    // Solo nuestros mensajes (INFO+); de las librerías, solo avisos y errores.
    let filter = Targets::new().with_default(tracing::Level::WARN).with_target("puente", tracing::Level::INFO);
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| ".".into());
    let name = std::env::var("PUENTE_LOG_NAME").unwrap_or_else(|_| "puente.log".into());
    // (el agente se abre y se cierra a menudo: su log y el del servicio se acumulan)
    let path = dir.join(&name);
    let file = if name.contains("agente") || name.contains("servicio") {
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 2_000_000) {
            let _ = std::fs::remove_file(&path);
        }
        std::fs::OpenOptions::new().create(true).append(true).open(&path).ok()
    } else {
        std::fs::File::create(&path).ok()
    };
    let stderr = fmt::layer().with_target(false).with_ansi(false).with_writer(std::io::stderr);
    let file_layer = file.map(|f| fmt::layer().with_target(false).with_ansi(false).with_writer(std::sync::Mutex::new(f)));
    tracing_subscriber::registry().with(stderr.and_then(file_layer).with_filter(filter)).init();
    // (si el programa se cae, que el registro diga dónde: sin esto solo salía por la consola)
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let th = std::thread::current();
        tracing::error!("SE HA CAÍDO (hilo «{}»): {info}\n{}", th.name().unwrap_or("?"), std::backtrace::Backtrace::force_capture());
        default(info);
    }));
}

fn opt<T: std::str::FromStr>(args: &[String], name: &str) -> Result<Option<T>> {
    match args.iter().position(|a| a == name) {
        None => Ok(None),
        Some(i) => {
            let v = args.get(i + 1).with_context(|| format!("falta el valor de {name}"))?;
            v.parse().map(Some).map_err(|_| anyhow::anyhow!("valor inválido para {name}: {v}"))
        }
    }
}

/// Modos de texto (no la ventana): escribir en la consola desde la que se lanzó Puente, o en una
/// nueva si se pide el menú de texto (`--consola`).
#[cfg(windows)]
fn attach_console(new_if_none: bool) {
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AllocConsole, AttachConsole};
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() && new_if_none {
            let _ = AllocConsole();
        }
    }
}

fn main() {
    #[cfg(windows)]
    {
        let a1 = std::env::args().nth(1);
        let gui = matches!(a1.as_deref(), None | Some("--segundo-plano") | Some("--sin-actualizar")) || std::env::args().any(|a| a == "--segundo-plano");
        let silent = matches!(a1.as_deref(), Some("--servicio") | Some("--agente") | Some("--firewall") | Some("--autoarranque"));
        if !gui && !silent {
            attach_console(a1.as_deref() == Some("--consola"));
        }
    }
    // Antes de crear nada: coordenadas en píxeles reales (lo exige la captura moderna de DXGI y
    // evita que Windows escale/emborrone la ventana del cliente).
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Ayudante con permisos de administrador (lo lanza el propio Puente): solo crea la regla del
    // firewall y sale, sin tocar el log del proceso principal.
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--firewall") {
        std::process::exit(if win::firewall::fix() { 0 } else { 1 });
    }
    // Ayudante con administrador: arranque con Windows (tarea programada al iniciar sesión, con
    // privilegios altos para poder controlar también ventanas de administrador, sin avisos de UAC).
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--autoarranque") {
        let on = std::env::args().nth(2).as_deref() == Some("si");
        std::process::exit(if win::autostart::set(on) { 0 } else { 1 });
    }
    // Servicio de Windows y su agente (entrar con el PC bloqueado o sin sesión iniciada).
    #[cfg(windows)]
    match std::env::args().nth(1).as_deref() {
        Some("--servicio") => {
            unsafe { std::env::set_var("PUENTE_LOG_NAME", "puente-servicio.log") };
            init_logging();
            if let Err(e) = win::service::run() {
                tracing::error!("servicio: {e:#}");
            }
            std::process::exit(0);
        }
        Some("--agente") => {
            unsafe {
                std::env::set_var("PUENTE_LOG_NAME", "puente-agente.log");
                std::env::set_var("PUENTE_AGENTE", "1");
                std::env::set_var("PUENTE_DIR", store::service_dir());
            }
            store::MACHINE_SCOPE.store(true, std::sync::atomic::Ordering::SeqCst);
            init_logging();
            win::init_ffmpeg_log();
            tracing::info!("Puente {} — agente del servicio", update::version_text());
            if let Err(e) = host::run_agent() {
                tracing::error!("agente: {e:#}");
            }
            std::process::exit(1);
        }
        // Autoprueba (GitHub, en cada versión): ver autoprueba.rs.
        Some("--prueba-ui") => {
            init_logging();
            let out = std::path::PathBuf::from(std::env::args().nth(2).unwrap_or_else(|| "capturas".into()));
            if let Err(e) = ui::run_capture(out) {
                tracing::error!("capturas: {e:#}");
                std::process::exit(2);
            }
            std::process::exit(0);
        }
        Some("--en-sesion") => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            match prueba_overlay::in_user_session(&a) {
                Ok(code) => std::process::exit(code),
                Err(e) => {
                    eprintln!("--en-sesion: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        // Prueba total (diseno/spec-pruebas.md): ver pruebatotal.rs.
        Some("--prueba-total") => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            unsafe { std::env::set_var("PUENTE_LOG_NAME", "prueba-total.log") };
            init_logging();
            let out = std::path::PathBuf::from(a.first().cloned().unwrap_or_else(|| "prueba-total".into()));
            match pruebatotal::run(&out, a.get(1).map(String::as_str).unwrap_or("todo")) {
                Ok(ok) => std::process::exit(if ok { 0 } else { 1 }),
                Err(e) => {
                    eprintln!("prueba total: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        // Prueba automática del overlay: ver prueba_overlay.rs.
        Some("--prueba-overlay") => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            unsafe { std::env::set_var("PUENTE_LOG_NAME", "prueba-overlay.log") };
            init_logging();
            let out = std::path::PathBuf::from(a.first().cloned().unwrap_or_else(|| "prueba-overlay".into()));
            match prueba_overlay::run(&out, std::path::Path::new(a.get(1).map(String::as_str).unwrap_or("juego-prueba.exe"))) {
                Ok(ok) => std::process::exit(if ok { 0 } else { 1 }),
                Err(e) => {
                    tracing::error!("prueba del overlay: {e:#}");
                    eprintln!("prueba del overlay: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        // Prueba cruzada: la autoprueba con el pc1a en el PC1 de verdad (ver autoprueba.rs).
        Some(cmd @ ("--cruzada-pc2" | "--cruzada-pc1")) => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            unsafe { std::env::set_var("PUENTE_LOG_NAME", if cmd == "--cruzada-pc2" { "prueba.log" } else { "prueba-cruzada-pc1.log" }) };
            init_logging();
            win::init_ffmpeg_log();
            win::crash::install();
            let arg = |i: usize| a.get(i).cloned().unwrap_or_default();
            // «mac» al final: el PC1 usa el cliente portátil (por argumento: --en-sesion no pasa
            // las variables de entorno a la sesión del usuario)
            if cmd == "--cruzada-pc1" && arg(3) == "mac" {
                unsafe { std::env::set_var("PUENTE_PORTATIL", "1") };
            }
            let out = std::path::PathBuf::from(arg(0));
            let r = if cmd == "--cruzada-pc2" { autoprueba::cross_pc2(&out, std::path::Path::new(&arg(1)), &arg(2)) } else { autoprueba::cross_pc1(&out, &arg(1), &arg(2)) };
            match r {
                Ok(ok) => std::process::exit(if ok { 0 } else { 1 }),
                Err(e) => {
                    tracing::error!("prueba cruzada: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        Some(cmd @ ("--autoprueba" | "--prueba-host" | "--prueba-cliente")) => {
            let a: Vec<String> = std::env::args().skip(2).collect();
            if cmd == "--autoprueba" {
                unsafe { std::env::set_var("PUENTE_LOG_NAME", "prueba.log") };
            }
            init_logging();
            win::init_ffmpeg_log();
            win::crash::install();
            let out = std::path::PathBuf::from(a.first().cloned().unwrap_or_else(|| "autoprueba".into()));
            let r = match cmd {
                "--autoprueba" => {
                    let game = std::path::Path::new(a.get(1).map(String::as_str).unwrap_or("juego-prueba.exe"));
                    if a.get(2).map(String::as_str) == Some("mac") { autoprueba::run_mac(&out, game) } else { autoprueba::run(&out, game) }.map(|ok| if ok { 0 } else { 1 })
                }
                "--prueba-host" => autoprueba::host(&out, std::path::Path::new(a.get(1).map(String::as_str).unwrap_or(""))).map(|_| 0),
                _ => autoprueba::client(&out, a.get(1).map(String::as_str).unwrap_or("pc1a")).map(|_| 0),
            };
            match r {
                Ok(code) => std::process::exit(code),
                Err(e) => {
                    tracing::error!("autoprueba: {e:#}");
                    std::process::exit(2);
                }
            }
        }
        Some("--encendido-preparar") => {
            unsafe { std::env::set_var("PUENTE_LOG_NAME", "puente-encendido.log") };
            init_logging();
            let _ = win::wake::prepare_admin();
            std::process::exit(0);
        }
        Some("--servicio-instalar") => {
            unsafe { std::env::set_var("PUENTE_LOG_NAME", "puente-servicio-instalar.log") };
            init_logging();
            std::process::exit(if win::service::set_installed(std::env::args().nth(2).as_deref() == Some("si")) { 0 } else { 1 });
        }
        _ => {}
    }
    #[cfg(windows)]
    match std::env::args().nth(1).as_deref() {
        Some("--instalar-admin") => std::process::exit(if win::install::install_admin(std::env::args().nth(2).as_deref() == Some("si")) { 0 } else { 1 }),
        Some("--desinstalar-admin") => {
            win::install::uninstall_admin();
            std::process::exit(0);
        }
        Some("--desinstalar") => {
            init_logging();
            if let Err(e) = win::install::uninstall() {
                win::tray::tell("Bridge;Gate", &format!("No se pudo desinstalar: {e:#}"));
            }
            std::process::exit(0);
        }
        Some("--instalar") => {
            init_logging();
            match win::install::install() {
                Ok(exe) => {
                    let _ = std::process::Command::new(exe).spawn();
                    std::process::exit(0);
                }
                Err(e) => {
                    win::tray::tell("Bridge;Gate", &format!("No se pudo instalar: {e:#}"));
                    std::process::exit(1);
                }
            }
        }
        _ => {}
    }
    #[cfg(windows)]
    if std::env::args().nth(1).as_deref() == Some("--instalar-pantalla") {
        let r = win::vdisplay::install();
        if let Err(e) = &r {
            eprintln!("No se pudo instalar la pantalla virtual: {e:#}");
        }
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    // Herramientas de firma de actualizaciones (las usa GitHub al compilar).
    match std::env::args().nth(1).as_deref() {
        Some("--firmar-actualizacion") => {
            let a: Vec<String> = std::env::args().collect();
            let r = update::sign_cli(a.get(2).map_or("", |s| s), a.get(3).map_or("", |s| s));
            if let Err(e) = &r {
                eprintln!("{e:#}");
            }
            std::process::exit(if r.is_ok() { 0 } else { 1 });
        }
        Some("--generar-clave-firma") => {
            update::keygen_cli();
            return;
        }
        _ => {}
    }
    init_logging();
    #[cfg(windows)]
    win::init_ffmpeg_log();
    tracing::info!("Puente {} (protocolo {})", update::version_text(), net::PROTO_VERSION);
    // ¿Versión nueva? Se instala y se vuelve a abrir sola con las mismas opciones.
    update::at_startup();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Abierto con doble clic (sin opciones): la ventana de Puente. «--consola» = el menú de texto.
    args.retain(|a| a != "--sin-actualizar");
    // (`--host --segundo-plano` = arranque con Windows de versiones anteriores: ahora es la ventana)
    let hidden = args == ["--segundo-plano"] || args == ["--host", "--segundo-plano"];
    if args.is_empty() || hidden {
        #[cfg(windows)]
        unsafe {
            // la consola no hace falta con la ventana (el log va a puente.log)
            let _ = windows::Win32::System::Console::FreeConsole();
        }
        if let Err(e) = ui::run(hidden) {
            tracing::error!("{e:#}");
        }
        return;
    }
    if args.first().map(String::as_str) == Some("--consola") {
        args.clear();
    }
    let interactive = args.is_empty();
    if interactive {
        match menu() {
            Some(a) => args = a,
            None => return,
        }
    }
    let result = real_main(args);
    if let Err(e) = &result {
        tracing::error!("{e:#}");
        eprintln!("\n{USO}");
    }
    if interactive {
        println!("\nPulsa Enter para cerrar…");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    if result.is_err() {
        std::process::exit(1);
    }
}

fn ask(question: &str) -> String {
    use std::io::Write;
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    let _ = std::io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn menu() -> Option<Vec<String>> {
    println!();
    println!("  BRIDGE;GATE — ¿qué quieres hacer en este PC?");
    println!("    1) Compartir mis juegos (este es PC2, el host)");
    println!("    2) Jugar en un PC2 ya emparejado (este es PC1)");
    println!("    3) Emparejar este PC con un PC2 nuevo (solo la primera vez)");
    loop {
        match ask("  Elige 1, 2 o 3: ").as_str() {
            "1" => return Some(vec!["--host".into()]),
            "2" => {
                let mut a = vec!["--cliente".into()];
                let mbps = ask("  Mbps máximos (Enter = 15; con Wi-Fi floja prueba 8): ");
                if !mbps.is_empty() {
                    a.extend(["--mbps".into(), mbps]);
                }
                return Some(a);
            }
            "3" => {
                println!("  En el PC2 escribe «e» en su ventana de Bridge;Gate para ver el código.");
                let id = ask("  ID del PC2 (p. ej. ABCD-EFGH-IJKL-MNOP): ");
                let code = ask("  Código de emparejamiento: ");
                return Some(vec!["--emparejar".into(), id, code]);
            }
            "" => return None,
            _ => println!("  Escribe 1, 2 o 3 (o Enter para salir)."),
        }
    }
}

/// Pide una contraseña sin mostrarla en pantalla.
fn ask_password(prompt: &str) -> Result<String> {
    rpassword::prompt_password(prompt).context("no se pudo leer la contraseña")
}

#[cfg(windows)]
fn real_main(args: Vec<String>) -> Result<()> {
    let server = connect::ServerInfo::default();
    match args.first().map(String::as_str) {
        Some("--host") => host::run(host::HostArgs { monitor: opt(&args, "--monitor")?.unwrap_or(0), background: args.iter().any(|a| a == "--segundo-plano") }),
        Some("--emparejar") => {
            let id = args.get(1).context("falta el ID del PC2")?;
            let code = args.get(2).context("falta el código de emparejamiento")?;
            let st = store::Store::open()?;
            let me = st.identity()?;
            println!("  Este PC se presentará como «{}» (huella {}).", me.name, store::huella(&me.noise_public));
            println!("  Elige la contraseña con la que este PC entrará en el PC2 (mínimo {} caracteres).", auth::MIN_PASSWORD);
            let pw = loop {
                let p1 = ask_password("  Contraseña: ")?;
                if p1.chars().count() < auth::MIN_PASSWORD {
                    println!("  Demasiado corta.");
                    continue;
                }
                if ask_password("  Repítela: ")? != p1 {
                    println!("  No coinciden.");
                    continue;
                }
                break p1;
            };
            println!("  Conectando… acepta la petición en el PC2 cuando aparezca.");
            let h = connect::pair(&st, &server, id, code, &pw)?;
            println!("  ¡Emparejado con «{}»! Ya puedes jugar (opción 2 del menú).", h.name);
            Ok(())
        }
        Some("--cliente" | "--client") => {
            let st = store::Store::open()?;
            let hosts = st.hosts()?;
            anyhow::ensure!(!hosts.is_empty(), "este PC no está emparejado con ningún PC2 (usa la opción 3 del menú o --emparejar)");
            let wanted = args.get(1).filter(|a| !a.starts_with("--")).cloned();
            let host = match wanted {
                Some(w) => {
                    let norm = puente_proto::normalize_host_id(&w);
                    hosts.iter().find(|h| Some(&h.host_id) == norm.as_ref() || h.name.eq_ignore_ascii_case(&w)).cloned().with_context(|| format!("no hay ningún PC2 emparejado «{w}»"))?
                }
                None if hosts.len() == 1 => hosts[0].clone(),
                None => {
                    for (i, h) in hosts.iter().enumerate() {
                        println!("    {}) {} ({})", i + 1, h.name, h.host_id);
                    }
                    let n: usize = ask("  ¿A cuál? ").parse().unwrap_or(0);
                    hosts.get(n.wrapping_sub(1)).cloned().context("opción no válida")?
                }
            };
            let res = match opt::<String>(&args, "--res")? {
                None => None,
                Some(r) => {
                    let (w, h) = r.split_once(['x', 'X']).context("--res debe ser ANCHOxALTO")?;
                    Some((w.parse()?, h.parse()?))
                }
            };
            let codec: String = opt(&args, "--codec")?.unwrap_or_else(|| "auto".into());
            if !matches!(codec.as_str(), "auto" | "h264" | "hevc" | "av1") {
                bail!("códec no soportado: {codec}");
            }
            win::firewall::ensure_in_background();
            let pw = ask_password(&format!("  Contraseña para «{}»: ", host.name))?;
            println!("  Conectando con «{}»…", host.name);
            let conn = connect::connect(&st, &server, &host, &pw, args.iter().any(|a| a == "--relay"))?;
            println!("  Conectado. Abriendo la ventana del juego…");
            client::run(
                client::ClientArgs { res, fps: opt(&args, "--fps")?.unwrap_or(60), mbps: opt(&args, "--mbps")?.unwrap_or(15), codec },
                conn,
                None,
            )
        }
        _ => bail!("modo no indicado (usa --host, --emparejar o --cliente, o ábrelo sin opciones para ver el menú)"),
    }
}

/// Mac y Linux: solo la ventana de Puente para jugar a otros PCs (cliente portátil).
#[cfg(not(windows))]
fn real_main(args: Vec<String>) -> Result<()> {
    bail!("opción no disponible en este sistema: {} (abre Bridge;Gate sin opciones)", args.join(" "))
}
