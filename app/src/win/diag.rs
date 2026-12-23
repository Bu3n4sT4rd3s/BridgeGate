//! Autodiagnóstico en los PCs del usuario: tras cada actualización (o a petición) comprueba lo
//! que GitHub no puede probar (GPU y NVENC, captura, sonido, mandos, servicio, red…) y lo deja en
//! `puente-diagnostico.log`, que se sube con los demás logs (si el PC está autorizado).

use std::os::windows::process::CommandExt;
/// (sin ventana de consola)
const NO_WINDOW: u32 = 0x0800_0000;
use std::{fmt::Write as _, time::Instant};

struct Report {
    text: String,
    fails: u32,
}

impl Report {
    fn line(&mut self, ok: Option<bool>, what: &str, detail: impl AsRef<str>) {
        let mark = match ok {
            Some(true) => "OK   ",
            Some(false) => {
                self.fails += 1;
                "FALLO"
            }
            None => "info ",
        };
        let _ = writeln!(self.text, "{mark} {what}: {}", detail.as_ref());
    }
}

pub fn reg_string(path: &str, name: &str) -> Option<String> {
    let o = std::process::Command::new("reg").args(["query", path, "/v", name]).creation_flags(NO_WINDOW).output().ok()?;
    let s = String::from_utf8_lossy(&o.stdout).to_string();
    s.lines().find(|l| l.contains(name)).and_then(|l| l.split_whitespace().last()).map(String::from)
}

pub fn run() -> String {
    let t0 = Instant::now();
    let mut r = Report { text: String::new(), fails: 0 };
    r.line(None, "Bridge;Gate", crate::update::version_text());
    r.line(None, "Windows", format!("compilación {}", reg_string(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild").unwrap_or_default()));
    r.line(None, "Carpeta", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default());

    // GPU, monitores y captura
    match super::capture::monitors() {
        Ok(ms) => {
            r.line(Some(!ms.is_empty()), "Monitores", format!("{}", ms.len()));
            for m in &ms {
                r.line(None, "  monitor", format!("{} {}x{} ({})", m.name, m.width, m.height, m.gpu));
            }
            if let Some(m) = ms.first() {
                match super::create_device(Some(&m.adapter)) {
                    Ok((dev, ctx)) => {
                        // (con un aviso de administrador en pantalla o el PC bloqueado, Windows no deja
                        // capturar nada: no es un fallo; se espera un poco a que se cierre)
                        let t = Instant::now();
                        while super::desktop::secure_desktop_active() && t.elapsed().as_secs() < 60 {
                            std::thread::sleep(std::time::Duration::from_millis(500));
                        }
                        match super::capture::Capture::new(&dev, &ctx, &m.output) {
                            Ok(_) => r.line(Some(true), "Captura de pantalla (DXGI)", "bien"),
                            Err(_) if super::desktop::secure_desktop_active() => r.line(None, "Captura de pantalla (DXGI)", "sin comprobar: hay un aviso de administrador o el PC está bloqueado"),
                            Err(e) => r.line(Some(false), "Captura de pantalla (DXGI)", format!("{e:#}")),
                        }
                        match super::HwDevice::new(&dev) {
                            Ok(hw) => {
                                for codec in ["hevc", "h264"] {
                                    match super::encode::Encoder::open(&hw, codec, (1920, 1080), 60, 15000) {
                                        Ok(e) => r.line(Some(!e.name.starts_with("lib") && !e.name.ends_with("_mf")), &format!("Codificador {codec}"), &e.name),
                                        Err(e) => r.line(Some(false), &format!("Codificador {codec}"), format!("{e:#}")),
                                    }
                                    // codificar → decodificar de verdad (y la recuperación sin keyframe)
                                    match super::diag_video::roundtrip(&dev, &ctx, &hw, codec) {
                                        Ok((name, basic, rfi)) => {
                                            r.line(Some(true), &format!("Vídeo de punta a punta {codec}"), format!("{name}: {basic}"));
                                            if let Some(rfi) = rfi {
                                                match rfi {
                                                    Ok(t) => r.line(Some(true), "Recuperar sin keyframe (RFI)", t),
                                                    Err(e) => r.line(Some(false), "Recuperar sin keyframe (RFI)", format!("{e:#}")),
                                                }
                                            }
                                        }
                                        Err(e) => r.line(Some(false), &format!("Vídeo de punta a punta {codec}"), format!("{e:#}")),
                                    }
                                }
                            }
                            Err(e) => r.line(Some(false), "Codificación por GPU", format!("{e:#}")),
                        }
                    }
                    Err(e) => r.line(Some(false), "Dispositivo gráfico", format!("{e:#}")),
                }
            }
        }
        Err(e) => r.line(Some(false), "Monitores", format!("{e:#}")),
    }
    r.line(Some(super::decode::hw_supports("hevc")), "Decodificar HEVC por GPU (como PC1)", if super::decode::hw_supports("hevc") { "sí" } else { "no (se usará H.264)" });
    let wgc = windows::Graphics::Capture::GraphicsCaptureSession::IsSupported().unwrap_or(false);
    r.line(Some(wgc), "Captura de ventanas (solo el juego)", if wgc { "disponible" } else { "no disponible" });
    r.line(None, "Pantalla virtual", if super::vdisplay::present() { "driver instalado" } else { "sin driver" });

    // sonido y mandos
    let audio = std::process::Command::new("powershell").args(["-NoProfile", "-Command", "Get-CimInstance Win32_SoundDevice | Select-Object -ExpandProperty Name"]).creation_flags(NO_WINDOW).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ")).unwrap_or_default();
    r.line(Some(!audio.is_empty()), "Tarjetas de sonido", if audio.is_empty() { "ninguna".into() } else { audio });
    let vigem = reg_string(r"HKLM\SYSTEM\CurrentControlSet\Services\ViGEmBus", "Start").is_some();
    r.line(None, "Mandos virtuales (ViGEmBus, para PC2)", if vigem { "instalado" } else { "no instalado (se instala al primer mando)" });
    // encendido a distancia: placa base, tarjetas de red, suspensiones (sin el router: tarda)
    for (ok, line) in super::wake::verdict(&super::wake::analyze()) {
        r.line(ok, "Encendido a distancia", line);
    }
    let pads = super::pads_client::pads();
    r.line(None, "Mandos conectados (como PC1)", if pads.is_empty() { "ninguno".into() } else { pads.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", ") });
    if let Some(m) = super::mouse::get() {
        r.line(None, "Ratón", format!("velocidad {} · mejorar precisión {}", m[0], if m[3] > 0 { "sí" } else { "no" }));
    }

    // servicio, arranque, biblioteca
    r.line(None, "Servicio (PC bloqueado)", super::service::state_text());
    r.line(None, "PIN guardado", if crate::store::has_unlock_pin() { "sí" } else { "no" });
    r.line(None, "Arranque con Windows", if super::autostart::enabled() { "sí" } else { "no" });
    r.line(None, "Instalado", if super::install::running_installed() { "sí" } else { "no (se ejecuta desde otra carpeta)" });
    let (_, games) = super::library::list_for(&[]);
    r.line(Some(!games.is_empty()), "Biblioteca", format!("{} juegos", games.len()));

    // red
    let t = Instant::now();
    let ok = crate::signal_client::tls_stream(crate::signal_client::SIGNAL_ADDR, crate::signal_client::SIGNAL_CERT_SHA256, std::time::Duration::from_secs(10)).is_ok();
    r.line(Some(ok), "Servidor de Bridge;Gate", if ok { format!("responde ({} ms)", t.elapsed().as_millis()) } else { "no responde".into() });
    let fw = ["name=Bridge;Gate", "name=Puente"].iter().any(|n| std::process::Command::new("netsh").args(["advfirewall", "firewall", "show", "rule", n]).creation_flags(NO_WINDOW).output().map(|o| o.status.success()).unwrap_or(false));
    r.line(Some(fw), "Regla del cortafuegos", if fw { "existe" } else { "no existe" });

    let head = format!("Autodiagnóstico de Bridge;Gate · {} · {} fallos · {:.1} s\n", crate::update::version_text(), r.fails, t0.elapsed().as_secs_f32());
    head + &r.text
}

/// Tras cada actualización (una vez por versión), en segundo plano.
pub fn after_update_background() {
    let marker = crate::store::Store::open().map(|s| s.dir().join("diagnostico_version.txt")).ok();
    let build = crate::update::version_text();
    if marker.as_ref().and_then(|m| std::fs::read_to_string(m).ok()).as_deref() == Some(build.as_str()) {
        return;
    }
    std::thread::Builder::new()
        .name("diagnostico".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(20));
            save(&run());
            if let Some(m) = marker {
                let _ = std::fs::write(m, build);
            }
        })
        .ok();
}

pub fn save(text: &str) {
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
        let _ = std::fs::write(dir.join("puente-diagnostico.log"), text);
    }
    tracing::info!("autodiagnóstico hecho ({} líneas)", text.lines().count());
}
