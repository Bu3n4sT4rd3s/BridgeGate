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
/// Identificador de esta autoprueba (para nombres de usuario únicos en el servidor).
fn run_id(out: &Path) -> String {
    let p = out.join("id.txt");
    if let Ok(s) = std::fs::read_to_string(&p) {
        return s;
    }
    let id = format!("{:06x}", rand::random::<u32>() & 0xff_ffff);
    let _ = std::fs::write(&p, &id);
    id
}

fn user_name(out: &Path, who: char) -> String {
    format!("{}-{who}-{}", "zzprueba", run_id(out))
}

/// Un PC1 de prueba no abre el host completo (choca con el PC2 en el mismo Windows): solo la
/// sesión con el servidor que lleva el usuario y los amigos.
fn start_account_session() -> Result<()> {
    let store = Store::open()?;
    let identity = store.identity()?;
    let ctx = Arc::new(crate::connect::HostCtx {
        store: Store::open()?,
        identity,
        server: crate::connect::ServerInfo::default(),
        guard: Mutex::new(Default::default()),
        pairing: Mutex::new(None),
        approver: Box::new(|_, _| false),
        on_connected: Box::new(|_| {}),
        can_connect: Box::new(|_| Some("PC de pruebas".into())),
        should_serve: Box::new(|| true),
        force_relay: false,
    });
    std::thread::spawn(move || crate::connect::run_host(ctx));
    Ok(())
}

fn wait_account(secs: u64) -> Option<puente_proto::AccountInfo> {
    wait_for(Duration::from_secs(secs), crate::account::info)
}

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
    run_id(out);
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
        let mut children = Vec::new();
        for name in ["pc1a", "pc1b", "pc1c"] {
            let mut c = Command::new(&exe);
            c.arg("--prueba-cliente").arg(out).arg(name);
            isolate(&mut c, &out.join(name), &format!("prueba-{name}.log"));
            match c.spawn() {
                Ok(child) => children.push((name, child, Instant::now())),
                Err(e) => steps.push(Step { role: name.into(), step: "abrir".into(), ok: false, detail: e.to_string(), secs: 0.0 }),
            }
        }
        for (name, mut child, t) in children {
            let done = wait_for(Duration::from_secs(300).saturating_sub(t.elapsed()), || child.try_wait().ok().flatten());
            if done.is_none() {
                let _ = child.kill();
                steps.push(Step { role: name.into(), step: "terminar a tiempo".into(), ok: false, detail: "más de 5 min: se corta".into(), secs: t.elapsed().as_secs_f32() });
            }
            let res: Vec<Step> = std::fs::read(out.join(name).join("resultado.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
            if res.is_empty() {
                steps.push(Step { role: name.into(), step: "resultado".into(), ok: false, detail: "el PC1 no dejó resultado (¿se cerró de golpe?)".into(), secs: 0.0 });
            }
            steps.extend(res);
        }
    }
    // ¿Sigue vivo el PC2? (si se cerró de golpe, decirlo)
    match host.try_wait() {
        Ok(Some(st)) => steps.push(Step { role: "pc2".into(), step: "seguir funcionando hasta el final".into(), ok: false, detail: format!("se cerró de golpe ({st})"), secs: started.elapsed().as_secs_f32() }),
        _ => {
            let beat = std::fs::metadata(out.join("pc2").join("latido")).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(999);
            steps.push(Step { role: "pc2".into(), step: "seguir funcionando hasta el final".into(), ok: beat < 10, detail: if beat < 10 { String::new() } else { format!("colgado: sin latido desde hace {beat} s") }, secs: started.elapsed().as_secs_f32() });
        }
    }
    let _ = host.kill();
    // diagnóstico del Windows de GitHub (informativo: sin GPU ni sonido es normal que falle algo)
    let _ = std::fs::write(out.join("diagnostico.txt"), crate::win::diag::run());
    // logs junto al informe
    if let Some(dir) = exe.parent() {
        for f in ["prueba-ui.log", "prueba-pc2.log", "prueba-pc1a.log", "prueba-pc1b.log", "prueba-pc1c.log"] {
            let _ = std::fs::copy(dir.join(f), out.join(f));
        }
        // informes de fallo (si alguno se cerró de golpe)
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().starts_with("fallo-") {
                    let _ = std::fs::copy(e.path(), out.join(e.file_name()));
                }
            }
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
    let mut linked = false;
    // latido: el hilo principal escribe cada 300 ms; otro hilo comprueba la sesión y la biblioteca
    {
        let d = dir.clone();
        let active = h.active.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let t = Instant::now();
            let n = active.lock().unwrap().members.len();
            let st = crate::win::library::status();
            let _ = std::fs::write(d.join("latido"), format!("{n} {} {:?}", st.state, t.elapsed()));
        });
    }
    loop {
        // J2: pc1c pide vincular este PC a su usuario
        if !linked {
            if let Ok(code) = std::fs::read_to_string(out.join("sync").join("c-vincular")) {
                linked = true;
                crate::account::send(puente_proto::AccReq::Link { code: code.trim().to_string(), label: "PC2-PRUEBA".into() });
            }
        }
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

fn touch(out: &Path, name: &str) {
    let _ = std::fs::create_dir_all(out.join("sync"));
    let _ = std::fs::write(out.join("sync").join(name), b"1");
}

fn flag(out: &Path, name: &str) -> bool {
    out.join("sync").join(name).exists()
}

fn wait_flag(out: &Path, name: &str, secs: u64) -> bool {
    wait_for(Duration::from_secs(secs), || flag(out, name).then_some(())).is_some()
}

fn room_of(s: &Session) -> Option<crate::room::RoomView> {
    s.shared.lock().unwrap().room.clone()
}

/// Llegó la tecla `vk` al juego desde la línea `from` del registro.
fn key_arrived(out: &Path, from: usize, vk: u32) -> bool {
    let l = game_log_lines(out);
    l[from.min(l.len())..].iter().any(|x| *x == format!("K {vk}"))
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
    if name == "pc1b" {
        return guest_steps(c, out, name);
    }
    if name == "pc1c" {
        return friend_steps(c, out);
    }
    let info_path = out.join("pc2").join("info.json");
    let code = wait_for(Duration::from_secs(30), || {
        let i: HostInfo = serde_json::from_slice(&std::fs::read(&info_path).ok()?).ok()?;
        Some((i.host_id.clone(), i.codes.get(name)?.clone()))
    });
    let Some((host_id, code)) = code else { bail!("el PC2 no dio código de emparejamiento") };
    let st = Store::open()?;
    // J2: usuario de pc1a (para hacerse amigo de pc1c)
    start_account_session()?;
    if wait_account(20).is_some() {
        crate::account::send(puente_proto::AccReq::Register { name: user_name(out, 'a'), label: "PC1-A".into() });
    }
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
            admin_room_steps(c, out, &s);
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

// ---------------------------------------------------------------- jugar juntos (J1)

/// pc1a (admin): acepta a pc1b, le pasa el teclado y luego lo bloquea.
fn admin_room_steps(c: &mut Client, out: &Path, s: &Session) {
    touch(out, "a-jugando");
    // aprobar la petición de unirse y esperar a que esté dentro
    let joined = wait_for(Duration::from_secs(120), || {
        let asks: Vec<u32> = s.shared.lock().unwrap().join_asks.iter().map(|a| a.0).collect();
        for id in asks {
            let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Approve { id, ok: true }));
            s.shared.lock().unwrap().join_asks.retain(|a| a.0 != id);
        }
        room_of(s).filter(|r| r.members.len() == 2)
    });
    let ok = c.check("jugar juntos: aprobar a otro PC1 como admin", joined.is_some(), joined.as_ref().map(|r| format!("{} jugadores", r.members.len())).unwrap_or_else(|| "no ha entrado".into()));
    if !ok {
        touch(out, "a-fin");
        return;
    }
    let room = joined.unwrap();
    let me_admin = room.i_am_admin() && room.me().is_some_and(|m| m.keyboard);
    c.check("jugar juntos: el primero es admin y tiene el teclado", me_admin, "");
    let guest = room.members.iter().find(|m| m.id != room.you).map(|m| m.id).unwrap_or(0);
    if wait_flag(out, "b-sin-teclado", 60) {
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Keyboard { id: guest }));
        let moved = wait_for(Duration::from_secs(10), || room_of(s).filter(|r| r.members.iter().any(|m| m.id == guest && m.keyboard)));
        c.check("jugar juntos: pasar el teclado", moved.is_some(), "");
        touch(out, "a-teclado-dado");
    }
    if wait_flag(out, "b-con-teclado", 60) {
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Ban { id: guest }));
        let gone = wait_for(Duration::from_secs(15), || room_of(s).filter(|r| r.members.len() == 1));
        let kb_back = gone.as_ref().is_some_and(|r| r.me().is_some_and(|m| m.keyboard));
        c.check("jugar juntos: bloquear a un jugador", gone.is_some(), "");
        c.check("jugar juntos: el teclado vuelve al admin", kb_back, "");
        touch(out, "a-bloqueado");
    }
    wait_flag(out, "b-fin", 60);
    admin_j2_steps(c, out, s);
}

/// pc1a (admin) con pc1c: aceptar su amistad, invitarle y darle un código con contraseña.
fn admin_j2_steps(c: &mut Client, out: &Path, s: &Session) {
    let cname = user_name(out, 'c');
    touch(out, "a-listo-j2");
    if !wait_flag(out, "c-amistad", 90) {
        c.check("amigos: pc1c pide amistad", false, "no llegó");
        return;
    }
    let req = wait_for(Duration::from_secs(20), || crate::account::info().filter(|i| i.requests_in.iter().any(|r| *r == cname)));
    c.check("amigos: llega la petición de amistad", req.is_some(), "");
    crate::account::send(puente_proto::AccReq::FriendAdd { name: cname.clone() });
    let friends = wait_for(Duration::from_secs(20), || crate::account::info().filter(|i| i.friends.iter().any(|f| f.name == cname)));
    c.check("amigos: aceptar la amistad", friends.is_some(), "");
    // invitar a la partida (la invitación la crea el PC2 y la manda pc1a por su usuario)
    let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Invite { to: cname.clone() }));
    touch(out, "a-invitado");
    let joined = wait_for(Duration::from_secs(60), || room_of(s).filter(|r| r.members.iter().any(|m| m.user == cname)));
    c.check("invitados: el amigo invitado entra sin emparejar", joined.is_some(), room_of(s).map(|r| r.members.iter().map(|m| m.user.clone()).collect::<Vec<_>>().join(", ")).unwrap_or_default());
    wait_flag(out, "c-fuera-1", 40);
    // (que haya salido de verdad de la partida antes de seguir)
    wait_for(Duration::from_secs(20), || room_of(s).filter(|r| !r.members.iter().any(|m| m.user == cname)));
    // código con contraseña
    let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Code { minutes: 10, uses: 2, password: "clave-123".into() }));
    let code = wait_for(Duration::from_secs(15), || s.shared.lock().unwrap().room_code.clone());
    c.check("invitados: crear un código con contraseña", code.is_some(), code.clone().unwrap_or_default());
    if let Some(code) = code {
        let _ = std::fs::write(out.join("sync").join("codigo"), code.split_whitespace().next().unwrap_or(""));
        // aprobar al que entra con el código (aprobación del admin)
        let mut approved = false;
        let joined = wait_for(Duration::from_secs(60), || {
            let asks: Vec<u32> = s.shared.lock().unwrap().join_asks.iter().map(|a| a.0).collect();
            for id in asks {
                let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Approve { id, ok: true }));
                s.shared.lock().unwrap().join_asks.retain(|a| a.0 != id);
                approved = true;
            }
            room_of(s).filter(|r| approved && r.members.iter().any(|m| m.user == cname))
        });
        c.check("invitados: entrar con código (con aprobación del admin)", joined.is_some(), "");
    }
    wait_flag(out, "c-fin", 60);
}

/// pc1b (invitado): se une a la partida de pc1a.
fn guest_steps(c: &mut Client, out: &Path, name: &str) -> Result<()> {
    if !wait_flag(out, "a-jugando", 180) {
        c.check("jugar juntos: esperar a que el admin esté jugando", false, "pc1a no llegó a jugar");
        return Ok(());
    }
    let _ = std::fs::write(out.join("pc2").join(format!("pedir-{name}")), b"1");
    let info_path = out.join("pc2").join("info.json");
    let code = wait_for(Duration::from_secs(30), || {
        let i: HostInfo = serde_json::from_slice(&std::fs::read(&info_path).ok()?).ok()?;
        Some((i.host_id.clone(), i.codes.get(name)?.clone()))
    });
    let Some((host_id, code)) = code else { bail!("el PC2 no dio código para el segundo PC1") };
    let st = Store::open()?;
    let host = crate::connect::pair(&st, &crate::connect::ServerInfo::default(), &host_id, &code, PASSWORD);
    if !c.check("emparejar (segundo PC1)", host.is_ok(), host.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
        touch(out, "b-fin");
        return Ok(());
    }
    let host = host?;
    let s = start_session(&st, &host);
    if !c.check("jugar juntos: unirse a la partida en curso (con aprobación)", s.is_ok(), s.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
        touch(out, "b-fin");
        return Ok(());
    }
    let s = s?;
    let room = wait_for(Duration::from_secs(15), || room_of(&s).filter(|r| r.members.len() == 2 && r.members.iter().all(|m| !m.user.is_empty())));
    let detail = room.as_ref().map(|r| r.members.iter().map(|m| format!("{} · {}{}{}", m.user, m.device, if m.admin { " (admin)" } else { "" }, if m.keyboard { " (teclado)" } else { "" })).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    c.check("jugar juntos: ver a los dos jugadores con usuario y PC", room.as_ref().is_some_and(|r| !r.i_am_admin() && r.members.iter().all(|m| !m.device.is_empty() && !m.user.is_empty())), detail);
    let shot = out.join(format!("{name}-video.png"));
    let ratio = wait_for(Duration::from_secs(25), || crate::client::test_screenshot(&shot).filter(|&r| r > 0.25));
    c.check("jugar juntos: el segundo PC1 ve el juego", ratio.is_some(), format!("{:.0} %", ratio.unwrap_or(0.0) * 100.0));
    // sin el teclado, sus teclas no llegan
    std::thread::sleep(Duration::from_secs(1));
    let before = game_log_lines(out).len();
    crate::client::test_input(InputEvent::Key { scancode: 0x30, down: true });
    crate::client::test_input(InputEvent::Key { scancode: 0x30, down: false });
    std::thread::sleep(Duration::from_secs(2));
    c.check("jugar juntos: sin el teclado no controla el juego", !key_arrived(out, before, 66), "");
    touch(out, "b-sin-teclado");
    if wait_flag(out, "a-teclado-dado", 60) {
        wait_for(Duration::from_secs(10), || room_of(&s).filter(|r| r.me().is_some_and(|m| m.keyboard)));
        std::thread::sleep(Duration::from_millis(600));
        let before = game_log_lines(out).len();
        crate::client::test_input(InputEvent::Key { scancode: 0x30, down: true });
        crate::client::test_input(InputEvent::Key { scancode: 0x30, down: false });
        let got = wait_for(Duration::from_secs(5), || key_arrived(out, before, 66).then_some(()));
        c.check("jugar juntos: con el teclado sí controla", got.is_some(), "");
    }
    touch(out, "b-con-teclado");
    wait_flag(out, "a-bloqueado", 60);
    {
        let ended = wait_for(Duration::from_secs(20), || (!s.shared.lock().unwrap().running).then_some(()));
        let err = s.shared.lock().unwrap().error.clone().unwrap_or_default();
        c.check("jugar juntos: el bloqueado sale con aviso", ended.is_some() && err.contains("bloque"), err);
        std::thread::sleep(Duration::from_secs(2));
        let again = crate::connect::connect(&st, &crate::connect::ServerInfo::default(), &host, PASSWORD, false);
        let why = again.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_else(|| "entró".into());
        c.check("jugar juntos: el bloqueado no puede volver a entrar", again.is_err() && why.contains("bloque"), why);
    }
    touch(out, "b-fin");
    Ok(())
}

/// pc1c: usuario propio, vincula el PC2 a su usuario y le manda ajustes, se hace amigo de pc1a y
/// entra como invitado (por invitación y por código).
fn friend_steps(c: &mut Client, out: &Path) -> Result<()> {
    let r = friend_steps_inner(c, out);
    touch(out, "c-fin");
    r
}

fn friend_steps_inner(c: &mut Client, out: &Path) -> Result<()> {
    let me = user_name(out, 'c');
    start_account_session()?;
    let info = wait_account(30);
    if !c.check("usuario: conectar con el servidor", info.is_some(), "") {
        return Ok(());
    }
    crate::account::send(puente_proto::AccReq::Register { name: me.clone(), label: "PC1-C".into() });
    let reg = wait_for(Duration::from_secs(15), || crate::account::info().filter(|i| i.name.as_deref() == Some(me.as_str())));
    if !c.check("usuario: crear un nombre único", reg.is_some(), crate::account::message().map(|m| m.0).unwrap_or_default()) {
        return Ok(());
    }
    // vincular el PC2 a mi usuario y mandarle ajustes desde aquí
    crate::account::send(puente_proto::AccReq::LinkCode);
    let code = wait_for(Duration::from_secs(15), crate::account::link_code);
    if let Some(code) = code {
        touch(out, "");
        let _ = std::fs::write(out.join("sync").join("c-vincular"), &code);
        let linked = wait_for(Duration::from_secs(30), || crate::account::info().filter(|i| i.devices.len() == 2));
        c.check("usuario: vincular otro PC (el PC2) a mi usuario", linked.is_some(), "");
        if let Some(info) = linked {
            let host = info.devices.iter().find(|d| d.label == "PC2-PRUEBA").map(|d| d.id.clone()).unwrap_or_default();
            crate::account::send(puente_proto::AccReq::PushConfig { device: host, json: r#"{"room_max":6}"#.into() });
            let perfil = out.join("pc2").join("appdata").join("Puente").join("perfil.json");
            let applied = wait_for(Duration::from_secs(20), || {
                let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&perfil).ok()?).ok()?;
                (v["room_max"].as_u64() == Some(6)).then_some(())
            });
            c.check("usuario: cambiar ajustes de otro de mis PCs", applied.is_some(), "");
        }
    } else {
        c.check("usuario: código para vincular", false, "");
    }
    // amistad con pc1a
    if !wait_flag(out, "a-listo-j2", 240) {
        c.check("amigos: esperar a pc1a", false, "");
        return Ok(());
    }
    crate::account::send(puente_proto::AccReq::FriendAdd { name: user_name(out, 'a') });
    touch(out, "c-amistad");
    let friends = wait_for(Duration::from_secs(40), || crate::account::info().filter(|i| i.friends.iter().any(|f| f.name == user_name(out, 'a'))));
    let online = friends.as_ref().is_some_and(|i| i.friends.iter().any(|f| f.devices.iter().any(|d| d.online)));
    c.check("amigos: ver al amigo conectado", friends.is_some() && online, "");
    // invitación
    let inv = wait_for(Duration::from_secs(40), || crate::account::invites().into_iter().next());
    if !c.check("invitados: recibir la invitación", inv.is_some(), "") {
        return Ok(());
    }
    let inv = inv.unwrap();
    let st = Store::open()?;
    match crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &inv.join, &crate::account::GuestVia::Invite(inv.token.clone())) {
        Ok(conn) => {
            let s = run_session(conn);
            let shot = out.join("pc1c-invitado.png");
            let ratio = wait_for(Duration::from_secs(25), || crate::client::test_screenshot(&shot).filter(|&r| r > 0.25));
            c.check("invitados: el invitado ve el juego", ratio.is_some(), "");
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
        Err(e) => {
            c.check("invitados: entrar por invitación", false, format!("{e:#}"));
        }
    }
    touch(out, "c-fuera-1");
    // código con contraseña
    let code = wait_for(Duration::from_secs(40), || std::fs::read_to_string(out.join("sync").join("codigo")).ok().filter(|c| !c.is_empty()));
    let Some(code) = code else {
        c.check("invitados: recibir el código", false, "");
        return Ok(());
    };
    let join = crate::account::resolve_code(&code, Duration::from_secs(10));
    if !c.check("invitados: encontrar el PC con el código", join.is_some(), "") {
        return Ok(());
    }
    let join = join.unwrap();
    std::thread::sleep(Duration::from_secs(2));
    let bad = crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &join, &crate::account::GuestVia::Code { code: code.clone(), password: "mala".into() });
    c.check("invitados: con contraseña mala no entra", bad.as_ref().is_err_and(|e| format!("{e:#}").contains("contraseña")), bad.err().map(|e| format!("{e:#}")).unwrap_or_else(|| "entró".into()));
    std::thread::sleep(Duration::from_secs(2));
    match crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &join, &crate::account::GuestVia::Code { code, password: "clave-123".into() }) {
        Ok(conn) => {
            let s = run_session(conn);
            std::thread::sleep(Duration::from_secs(3));
            c.check("invitados: con el código y la contraseña entra", true, "");
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
        Err(e) => {
            c.check("invitados: con el código y la contraseña entra", false, format!("{e:#}"));
        }
    }
    Ok(())
}

fn run_session(conn: crate::connect::Connected) -> Session {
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
    Session { shared, cmds: tx }
}
