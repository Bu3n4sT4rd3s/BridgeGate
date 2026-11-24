//! Puente — juego remoto PC1 → PC2. Un único ejecutable con modo host y modo cliente.
//!
//! F1 (red local):
//!   PC2:  puente --host [--monitor N] [--puerto P]
//!   PC1:  puente --cliente <IP_DEL_HOST[:PUERTO]> <CÓDIGO> [--res 1920x1080] [--fps 60] [--mbps 15] [--codec h264|hevc]

mod auth;
mod connect;
mod ice;
mod net;
mod signal_client;
mod store;
mod stun;
mod turn;
#[cfg(windows)]
mod client;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod win;

use anyhow::{Context, Result, bail};

const USO: &str = "\
uso:
  puente --host [--monitor N] [--puerto P]
  puente --cliente <IP_DEL_HOST[:PUERTO]> <CÓDIGO> [--res ANCHOxALTO] [--fps N] [--mbps N] [--codec h264|hevc]";

fn init_logging() {
    use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt};
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| ".".into());
    let file = std::fs::File::create(dir.join("puente.log")).ok();
    let stderr = fmt::layer().with_target(false).with_ansi(false).with_writer(std::io::stderr);
    let file_layer = file.map(|f| fmt::layer().with_target(false).with_ansi(false).with_writer(std::sync::Mutex::new(f)));
    tracing_subscriber::registry().with(stderr).with(file_layer).init();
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

fn main() {
    // Antes de crear nada: coordenadas en píxeles reales (lo exige la captura moderna de DXGI y
    // evita que Windows escale/emborrone la ventana del cliente).
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    init_logging();
    #[cfg(windows)]
    win::init_ffmpeg_log();
    tracing::info!("Puente v{}", env!("CARGO_PKG_VERSION"));
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Abierto con doble clic (sin opciones): menú interactivo, y pausa al final para poder leer.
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
    println!("  PUENTE — ¿qué quieres hacer en este PC?");
    println!("    1) Compartir mis juegos (este es PC2, el host)");
    println!("    2) Jugar a los juegos de otro PC (este es PC1, el cliente)");
    loop {
        match ask("  Elige 1 o 2: ").as_str() {
            "1" => return Some(vec!["--host".into()]),
            "2" => {
                let ip = ask("  IP del PC2 (la que muestra su ventana): ");
                let code = ask("  Código que muestra el PC2: ");
                let mut a = vec!["--cliente".into(), ip, code];
                let mbps = ask("  Mbps máximos (Enter = 15; con Wi-Fi floja prueba 8): ");
                if !mbps.is_empty() {
                    a.extend(["--mbps".into(), mbps]);
                }
                return Some(a);
            }
            "" => return None,
            _ => println!("  Escribe 1 o 2 (o Enter para salir)."),
        }
    }
}

#[cfg(windows)]
fn real_main(args: Vec<String>) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("--host") => host::run(host::HostArgs {
            port: opt(&args, "--puerto")?.unwrap_or(net::DEFAULT_PORT),
            monitor: opt(&args, "--monitor")?.unwrap_or(0),
        }),
        Some("--cliente" | "--client") => {
            let target = args.get(1).context("falta la IP del host")?;
            let code = args.get(2).context("falta el código que muestra el host")?.clone();
            let host = if target.contains(':') { target.clone() } else { format!("{target}:{}", net::DEFAULT_PORT) };
            let host = std::net::ToSocketAddrs::to_socket_addrs(&host)
                .ok()
                .and_then(|mut a| a.next())
                .with_context(|| format!("dirección inválida: {host}"))?;
            let res = match opt::<String>(&args, "--res")? {
                None => None,
                Some(r) => {
                    let (w, h) = r.split_once(['x', 'X']).context("--res debe ser ANCHOxALTO")?;
                    Some((w.parse()?, h.parse()?))
                }
            };
            let codec: String = opt(&args, "--codec")?.unwrap_or_else(|| "h264".into());
            if !matches!(codec.as_str(), "h264" | "hevc" | "av1") {
                bail!("códec no soportado: {codec}");
            }
            client::run(client::ClientArgs {
                host,
                code,
                res,
                fps: opt(&args, "--fps")?.unwrap_or(60),
                mbps: opt(&args, "--mbps")?.unwrap_or(15),
                codec,
            })
        }
        _ => bail!("modo no indicado (usa --host o --cliente, o ábrelo sin opciones para ver el menú)"),
    }
}

#[cfg(not(windows))]
fn real_main(_args: Vec<String>) -> Result<()> {
    bail!("Puente solo funciona en Windows")
}
