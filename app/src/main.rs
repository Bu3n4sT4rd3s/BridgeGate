//! Puente — juego remoto PC1 → PC2. Un único ejecutable con modo host y modo cliente.
//!
//! F1 (red local):
//!   PC2:  puente --host [--monitor N] [--puerto P]
//!   PC1:  puente --cliente <IP_DEL_HOST[:PUERTO]> <CÓDIGO> [--res 1920x1080] [--fps 60] [--mbps 15] [--codec h264|hevc]

mod net;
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
    let stderr = fmt::layer().with_target(false).with_writer(std::io::stderr);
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
    init_logging();
    tracing::info!("Puente v{}", env!("CARGO_PKG_VERSION"));
    if let Err(e) = real_main() {
        tracing::error!("{e:#}");
        eprintln!("\n{USO}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn real_main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        _ => bail!("modo no indicado"),
    }
}

#[cfg(not(windows))]
fn real_main() -> Result<()> {
    bail!("Puente solo funciona en Windows")
}
