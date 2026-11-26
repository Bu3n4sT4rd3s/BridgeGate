//! Autoprueba de punta a punta (la ejecuta GitHub en cada versión, en un Windows sin GPU):
//! un PC2 y varios PC1 simulados en el mismo Windows, con el servidor de verdad, un juego de
//! prueba (crates/juego-prueba) y comprobaciones de aprobado/fallo. Deja un informe y capturas
//! en la carpeta de salida; la versión solo se publica si todo pasa.
//!
//!   puente --autoprueba SALIDA JUEGO.exe       orquesta todo
//!   puente --prueba-host SALIDA JUEGO.exe      (interno) el PC2
//!   puente --prueba-cliente SALIDA NOMBRE      (interno) un PC1

use crate::{
    library::{Cmd, LibShared, Shared, UiLink},
    net::InputEvent,
    store::Store,
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};
use tracing::{info, warn};

const PASSWORD: &str = "contraseña-de-prueba-123";
const GAME_NAME: &str = "Juego de prueba";

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Step {
    pub role: String,
    pub step: String,
    pub ok: bool,
    pub detail: String,
    pub secs: f32,
}

#[derive(Serialize, Deserialize, Default)]
struct HostInfo {
    host_id: String,
    /// Códigos de emparejamiento por nombre de cliente.
    codes: std::collections::HashMap<String, String>,
}

fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let t = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if t.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Entorno aislado de cada papel: sus propios datos de Puente.
fn isolate(cmd: &mut Command, dir: &Path, log: &str) {
    let app = dir.join("appdata");
    let local = dir.join("localappdata");
    let _ = std::fs::create_dir_all(&app);
    let _ = std::fs::create_dir_all(&local);
    cmd.env("APPDATA", app).env("LOCALAPPDATA", local).env("PUENTE_LOG_NAME", log).env("PUENTE_PRUEBA", "1");
}

// ---------------------------------------------------------------- orquestador

pub fn run(out: &Path, game_exe: &Path) -> Result<bool> {
    let out = &std::path::absolute(out)?;
    let game_exe = &std::path::absolute(game_exe)?;
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out)?;
    let exe = std::env::current_exe()?;
    let started = Instant::now();
    info!("autoprueba: empieza (salida {})", out.display());

    // el juego, en su propia carpeta (Puente reconoce el juego por los procesos de su carpeta)
    let game_dir = out.join("juego");
    std::fs::create_dir_all(&game_dir)?;
    let game_exe_copy = game_dir.join("juego-prueba.exe");
    std::fs::copy(game_exe, &game_exe_copy).context("no encuentro juego-prueba.exe")?;
    // capturas de todas las pantallas de la ventana (datos de ejemplo)
    let mut steps = Vec::new();
    {
        let t = Instant::now();
        let mut ui = Command::new(&exe);
        ui.arg("--prueba-ui").arg(out.join("ventana"));
        isolate(&mut ui, &out.join("ui"), "prueba-ui.log");
        let ok = match ui.spawn() {
            Ok(mut ch) => wait_for(Duration::from_secs(90), || ch.try_wait().ok().flatten()).map(|s| s.success()).unwrap_or_else(|| {
                let _ = ch.kill();
                false
            }),
            Err(_) => false,
        };
        let n = std::fs::read_dir(out.join("ventana")).map(|d| d.filter(|e| e.as_ref().is_ok_and(|e| e.path().extension().is_some_and(|x| x == "png"))).count()).unwrap_or(0);
        steps.push(Step { role: "ventana".into(), step: "capturas de todas las pantallas".into(), ok, detail: format!("{n} capturas"), secs: t.elapsed().as_secs_f32() });
    }
    let mut host = Command::new(&exe);
    host.arg("--prueba-host").arg(out).arg(&game_exe_copy);
    isolate(&mut host, &out.join("pc2"), "prueba-pc2.log");
    let mut host: Child = host.spawn().context("no se pudo abrir el PC2 de prueba")?;
    let info_path = out.join("pc2").join("info.json");
    let ready = wait_for(Duration::from_secs(60), || std::fs::read(&info_path).ok().and_then(|d| serde_json::from_slice::<HostInfo>(&d).ok()));
    steps.push(Step { role: "pc2".into(), step: "arrancar y registrarse en el servidor".into(), ok: ready.is_some(), detail: String::new(), secs: started.elapsed().as_secs_f32() });

    if ready.is_some() {
        for name in ["pc1a"] {
            let mut c = Command::new(&exe);
            c.arg("--prueba-cliente").arg(out).arg(name);
            isolate(&mut c, &out.join(name), &format!("prueba-{name}.log"));
            match c.spawn() {
                Ok(mut child) => {
                    let t = Instant::now();
                    let done = wait_for(Duration::from_secs(240), || child.try_wait().ok().flatten());
                    if done.is_none() {
                        let _ = child.kill();
                        steps.push(Step { role: name.into(), step: "terminar a tiempo".into(), ok: false, detail: "más de 4 min: se corta".into(), secs: t.elapsed().as_secs_f32() });
                    }
                }
                Err(e) => steps.push(Step { role: name.into(), step: "abrir".into(), ok: false, detail: e.to_string(), secs: 0.0 }),
            }
            let res: Vec<Step> = std::fs::read(out.join(name).join("resultado.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
            if res.is_empty() {
                steps.push(Step { role: name.into(), step: "resultado".into(), ok: false, detail: "el PC1 no dejó resultado (¿se cerró de golpe?)".into(), secs: 0.0 });
            }
            steps.extend(res);
        }
    }
    let _ = host.kill();
    // diagnóstico del Windows de GitHub (informativo: sin GPU ni sonido es normal que falle algo)
    let _ = std::fs::write(out.join("diagnostico.txt"), crate::win::diag::run());
    // logs junto al informe
    if let Some(dir) = exe.parent() {
        for f in ["prueba-ui.log", "prueba-pc2.log", "prueba-pc1a.log", "prueba-pc1b.log"] {
            let _ = std::fs::copy(dir.join(f), out.join(f));
        }
    }
    let _ = std::fs::copy(out.join("juego.log"), out.join("juego-recibido.log"));
    let ok = steps.iter().all(|s| s.ok);
    let mut md = format!("# Autoprueba de Puente {}\n\n{} · {:.0} s\n\n| Papel | Paso | Resultado | Detalle | s |\n|---|---|---|---|---|\n", crate::update::version_text(), if ok { "TODO BIEN" } else { "HAY FALLOS" }, started.elapsed().as_secs_f32());
    for s in &steps {
        md += &format!("| {} | {} | {} | {} | {:.1} |\n", s.role, s.step, if s.ok { "✅" } else { "❌" }, s.detail.replace('|', "/").replace('\n', " "), s.secs);
    }
    std::fs::write(out.join("informe.md"), &md)?;
    std::fs::write(out.join("informe.json"), serde_json::to_vec_pretty(&steps)?)?;
    println!("{md}");
    Ok(ok)
}

// ---------------------------------------------------------------- PC2

pub fn host(out: &Path, game_exe: &Path) -> Result<()> {
    let dir = out.join("pc2");
    let game_log = out.join("juego.log");
    crate::win::library::save_customs(&[crate::win::library::Custom { name: GAME_NAME.into(), exe: game_exe.display().to_string(), args: format!("\"{}\"", game_log.display()) }])?;
    let h = crate::host::start(0, Box::new(|_: &str, _: &str| true))?;
    info!("autoprueba PC2: {} listo", h.host_id);
    // un código por cliente (cada código vale para un solo emparejamiento)
    let mut info = HostInfo { host_id: h.host_id.clone(), ..Default::default() };
    loop {
        let mut changed = info.codes.is_empty();
        for name in ["pc1a", "pc1b", "pc1c"] {
            if !info.codes.contains_key(name) && (name == "pc1a" || dir.join(format!("pedir-{name}")).exists()) {
                info.codes.insert(name.into(), h.ctx.new_pairing_code());
                changed = true;
            }
        }
        if changed {
            std::fs::write(dir.join("info.json.tmp"), serde_json::to_vec(&info)?)?;
            std::fs::rename(dir.join("info.json.tmp"), dir.join("info.json"))?;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

// ---------------------------------------------------------------- PC1

struct Client {
    name: String,
    out: PathBuf,
    t0: Instant,
    steps: Vec<Step>,
}

impl Client {
    fn check(&mut self, step: &str, ok: bool, detail: impl Into<String>) -> bool {
        let detail = detail.into();
        if ok {
            info!("autoprueba {}: ✓ {step} {detail}", self.name);
        } else {
            warn!("autoprueba {}: ✗ {step} {detail}", self.name);
        }
        self.steps.push(Step { role: self.name.clone(), step: step.into(), ok, detail, secs: self.t0.elapsed().as_secs_f32() });
        let _ = std::fs::write(self.out.join(&self.name).join("resultado.json"), serde_json::to_vec_pretty(&self.steps).unwrap_or_default());
        ok
    }
}

struct Session {
    shared: Shared,
    cmds: mpsc::Sender<Cmd>,
}

fn start_session(st: &Store, host: &crate::store::PairedHost) -> Result<Session> {
    let conn = crate::connect::connect(st, &crate::connect::ServerInfo::default(), host, PASSWORD, false)?;
    let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
    shared.lock().unwrap().running = true;
    let (tx, rx) = mpsc::channel();
    let link = UiLink { cmds: rx, shared: shared.clone() };
    let sh = shared.clone();
    std::thread::spawn(move || {
        let args = crate::client::ClientArgs { res: Some((1280, 720)), fps: 30, mbps: 6, codec: "auto".into() };
        if let Err(e) = crate::client::run(args, conn, Some(link)) {
            sh.lock().unwrap().error = Some(format!("{e:#}"));
        }
        sh.lock().unwrap().running = false;
    });
    Ok(Session { shared, cmds: tx })
}

fn game_log_lines(out: &Path) -> Vec<String> {
    std::fs::read_to_string(out.join("juego.log")).unwrap_or_default().lines().map(String::from).collect()
}

pub fn client(out: &Path, name: &str) -> Result<()> {
    let mut c = Client { name: name.into(), out: out.to_path_buf(), t0: Instant::now(), steps: Vec::new() };
    let _ = std::fs::create_dir_all(out.join(name));
    let r = client_steps(&mut c, out, name);
    if let Err(e) = &r {
        c.check("error inesperado", false, format!("{e:#}"));
    }
    std::process::exit(0);
}

fn client_steps(c: &mut Client, out: &Path, name: &str) -> Result<()> {
    let info_path = out.join("pc2").join("info.json");
    let code = wait_for(Duration::from_secs(30), || {
        let i: HostInfo = serde_json::from_slice(&std::fs::read(&info_path).ok()?).ok()?;
        Some((i.host_id.clone(), i.codes.get(name)?.clone()))
    });
    let Some((host_id, code)) = code else { bail!("el PC2 no dio código de emparejamiento") };
    let st = Store::open()?;
    let paired = crate::connect::pair(&st, &crate::connect::ServerInfo::default(), &host_id, &code, PASSWORD);
    if !c.check("emparejar con código y contraseña", paired.is_ok(), paired.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
        return Ok(());
    }
    let host = paired?;

    for round in 1..=2 {
        let tag = if round == 1 { "" } else { " (tras reconectar)" };
        let s = start_session(&st, &host);
        if !c.check(&format!("conectar{tag}"), s.is_ok(), s.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
            return Ok(());
        }
        let s = s?;
        let game = wait_for(Duration::from_secs(20), || s.shared.lock().unwrap().games.iter().find(|g| g.name == GAME_NAME).cloned());
        let n = s.shared.lock().unwrap().games.len();
        if !c.check(&format!("recibir la biblioteca{tag}"), game.is_some(), format!("{n} juegos")) {
            return Ok(());
        }
        let game = game.unwrap();
        let _ = s.cmds.send(Cmd::LaunchId(game.id.clone()));
        let playing = wait_for(Duration::from_secs(40), || {
            let g = s.shared.lock().unwrap();
            (g.status.state == "jugando").then_some(())
        });
        let st_now = s.shared.lock().unwrap().status.clone();
        if !c.check(&format!("abrir el juego desde el PC1{tag}"), playing.is_some(), format!("estado: {} {}", st_now.state, st_now.msg)) {
            return Ok(());
        }
        // vídeo: lo que se ve en el PC1 debe ser el juego (magenta)
        let shot = out.join(format!("{name}-video-{round}.png"));
        let ratio = wait_for(Duration::from_secs(20), || crate::client::test_screenshot(&shot).filter(|&r| r > 0.25));
        let last = crate::client::test_screenshot(&shot).unwrap_or(0.0);
        c.check(&format!("ver el juego en el PC1{tag}"), ratio.is_some(), format!("{:.0} % de la imagen es el juego · {}", ratio.unwrap_or(last) * 100.0, crate::client::stats_text()));
        // entradas: tecla A, clic y movimiento deben llegar al juego
        let before = game_log_lines(out).len();
        std::thread::sleep(Duration::from_millis(500));
        crate::client::test_input(InputEvent::Key { scancode: 0x1E, down: true });
        crate::client::test_input(InputEvent::Key { scancode: 0x1E, down: false });
        for _ in 0..5 {
            crate::client::test_input(InputEvent::MouseMove { dx: 20, dy: 5 });
            std::thread::sleep(Duration::from_millis(30));
        }
        crate::client::test_input(InputEvent::MouseButton { button: 0, down: true });
        crate::client::test_input(InputEvent::MouseButton { button: 0, down: false });
        let got = wait_for(Duration::from_secs(6), || {
            let l = game_log_lines(out);
            let new = &l[before.min(l.len())..];
            let k = new.iter().any(|x| x == "K 65");
            let m = new.iter().any(|x| x.starts_with("M "));
            let cl = new.iter().any(|x| x == "C 0");
            (k && m && cl).then_some(())
        });
        let l = game_log_lines(out);
        let new = l[before.min(l.len())..].join(", ");
        c.check(&format!("teclado y ratón llegan al juego{tag}"), got.is_some(), format!("recibido: {}", if new.is_empty() { "nada".into() } else { new.chars().take(200).collect::<String>() }));
        if round == 1 {
            // desconectar (el PC2 cierra el juego que abrió el PC1) y volver a entrar
            s.shared.lock().unwrap().quit = true;
            let closed = wait_for(Duration::from_secs(15), || game_log_lines(out).iter().any(|x| x == "Q").then_some(()));
            c.check("desconectar cierra el juego", closed.is_some(), "");
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
            std::thread::sleep(Duration::from_secs(2));
        } else {
            let q_before = game_log_lines(out).iter().filter(|x| *x == "Q").count();
            let _ = s.cmds.send(Cmd::Close);
            let closed = wait_for(Duration::from_secs(20), || (game_log_lines(out).iter().filter(|x| *x == "Q").count() > q_before).then_some(()));
            c.check("cerrar el juego desde el PC1", closed.is_some(), "");
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
    }
    Ok(())
}
