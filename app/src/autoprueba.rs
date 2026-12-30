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
const GAME_NAME_2: &str = "Juego de prueba 2";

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
    run_with(out, game_exe, None)
}

/// Solo el pc1a, con el cliente portátil (el de Mac), contra el PC2 de verdad.
pub fn run_mac(out: &Path, game_exe: &Path) -> Result<bool> {
    MAC.store(true, std::sync::atomic::Ordering::SeqCst);
    run_with(out, game_exe, None)
}

/// `cross`: prueba cruzada (la CLAVE): el pc1a lo hace el PC1 de verdad por la red.
fn run_with(out: &Path, game_exe: &Path, cross: Option<&str>) -> Result<bool> {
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
    // (prueba con un juego de verdad: `PUENTE_PRUEBA_JUEGO_REAL=ruta\del\juego.exe`, en su carpeta;
    // las comprobaciones que dependen del juego de prueba —teclas, segundo juego— fallarán)
    let real = std::env::var("PUENTE_PRUEBA_JUEGO_REAL").ok().map(std::path::PathBuf::from).filter(|p| p.is_file());
    let game_exe_copy = match real {
        Some(p) => {
            info!("autoprueba: con un juego de verdad: {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            p
        }
        None => {
            let c = game_dir.join("juego-prueba.exe");
            std::fs::copy(game_exe, &c).context("no encuentro juego-prueba.exe")?;
            c
        }
    };
    // capturas de todas las pantallas de la ventana (datos de ejemplo)
    let mut steps = Vec::new();
    if let Some(key) = cross {
        match relay_of(key) {
            // por internet: el PC2 refleja su carpeta en el buzón del servidor
            Some(via) => cross_relay_mirror(out.clone(), via),
            None => cross_serve(out.clone(), key.into())?,
        }
    } else {
        let t = Instant::now();
        let mut ui = Command::new(&exe);
        ui.arg("--prueba-ui").arg(out.join("ventana"));
        isolate(&mut ui, &out.join("ui"), "prueba-ui.log");
        // (un reintento: el OpenGL por software de este Windows a veces se queda colgado al empezar)
        let mut ok = false;
        for _ in 0..2 {
            ok = match ui.spawn() {
                Ok(mut ch) => wait_for(Duration::from_secs(90), || ch.try_wait().ok().flatten()).map(|s| s.success()).unwrap_or_else(|| {
                    let _ = ch.kill();
                    false
                }),
                Err(_) => false,
            };
            if ok {
                break;
            }
        }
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

    let clip_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    clipboard_watch(out.clone(), clip_stop.clone());
    if ready.is_some() {
        let mut children = Vec::new();
        let mac = MAC.load(std::sync::atomic::Ordering::SeqCst);
        let names: &[&str] = if turn_only() { &[] } else if cross.is_some() { &["pc1b", "pc1c"] } else { &["pc1a", "pc1b", "pc1c"] };
        for &name in names {
            let mut c = Command::new(&exe);
            c.arg("--prueba-cliente").arg(out).arg(name);
            isolate(&mut c, &out.join(name), &format!("prueba-{name}.log"));
            // (el Mac simulado es el pc1a; pc1b y pc1c siguen en Windows: juegan juntos)
            if mac && name == "pc1a" {
                c.env("PUENTE_PORTATIL", "1");
            }
            match c.spawn() {
                Ok(child) => children.push((name, child, Instant::now())),
                Err(e) => steps.push(Step { role: name.into(), step: "abrir".into(), ok: false, detail: e.to_string(), secs: 0.0 }),
            }
        }
        for (name, mut child, t) in children {
            // (margen para que el pc1a llegue tarde o mida más rato)
            let done = wait_for(Duration::from_secs(600).saturating_sub(t.elapsed()), || child.try_wait().ok().flatten());
            if done.is_none() {
                let _ = child.kill();
                steps.push(Step { role: name.into(), step: "terminar a tiempo".into(), ok: false, detail: "más de 10 min: se corta".into(), secs: t.elapsed().as_secs_f32() });
            }
            let res: Vec<Step> = std::fs::read(out.join(name).join("resultado.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
            if res.is_empty() {
                steps.push(Step { role: name.into(), step: "resultado".into(), ok: false, detail: "el PC1 no dejó resultado (¿se cerró de golpe?)".into(), secs: 0.0 });
            }
            steps.extend(res);
        }
        if cross.is_some() {
            // el pc1a del PC1 de verdad: deja su resultado aquí al acabar
            let t = Instant::now();
            let fin = wait_flag(out, "pc1-fin", if turn_only() { 1080 } else { 480 });
            let res: Vec<Step> = std::fs::read(out.join("pc1a").join("resultado.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
            if !fin || res.is_empty() {
                steps.push(Step { role: "pc1a".into(), step: "el PC1 de verdad deja su resultado".into(), ok: false, detail: if fin { "vacío".into() } else { "no ha llegado (¿el PC1 no llegó a conectarse?)".into() }, secs: t.elapsed().as_secs_f32() });
            }
            let role = if out.join("sync").join("pc1-mac").exists() { "PC1 real (Mac simulado)" } else { "PC1 real" };
            steps.extend(res.into_iter().map(|mut s| {
                s.role = role.into();
                s
            }));
        }
    }
    // J4: historial de partidas en el PC2
    let hist: Vec<serde_json::Value> = std::fs::read(out.join("pc2").join("appdata").join("Puente").join("partidas.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    let with_b = hist.iter().any(|r| r["players"].as_array().is_some_and(|p| p.iter().any(|x| x.as_str().is_some_and(|x| x.contains("zzprueba-b")))));
    if !turn_only() {
        steps.push(Step { role: "pc2".into(), step: "historial: guarda las partidas con quién jugó".into(), ok: with_b, detail: format!("{} partidas", hist.len()), secs: started.elapsed().as_secs_f32() });
    }
    // ¿Sigue vivo el PC2? (si se cerró de golpe, decirlo)
    match host.try_wait() {
        Ok(Some(st)) => steps.push(Step { role: "pc2".into(), step: "seguir funcionando hasta el final".into(), ok: false, detail: format!("se cerró de golpe ({st})"), secs: started.elapsed().as_secs_f32() }),
        _ => {
            let beat = std::fs::metadata(out.join("pc2").join("latido")).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(999);
            steps.push(Step { role: "pc2".into(), step: "seguir funcionando hasta el final".into(), ok: beat < 10, detail: if beat < 10 { String::new() } else { format!("colgado: sin latido desde hace {beat} s") }, secs: started.elapsed().as_secs_f32() });
        }
    }
    clip_stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = host.kill();
    // (lo que quede abierto —p. ej. un juego— haría esperar a GitHub hasta cortar la prueba)
    for exe in ["juego-prueba.exe", "eden.exe"] {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/F", "/T", "/IM", exe]).creation_flags(0x0800_0000).output();
    }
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
    if MAC.load(std::sync::atomic::Ordering::SeqCst) {
        for s in steps.iter_mut().filter(|s| s.role == "pc1a") {
            s.role = "Mac simulado".into();
        }
    }
    let ok = steps.iter().all(|s| s.ok);
    let title = if cross.is_some() && out.join("sync").join("pc1-mac").exists() {
        "Prueba cruzada Mac (simulado en el PC1) ↔ PC2 Windows"
    } else if cross.is_some() {
        "Prueba cruzada PC1 ↔ PC2"
    } else if MAC.load(std::sync::atomic::Ordering::SeqCst) {
        "Autoprueba Mac (simulado) con jugadores en Windows"
    } else {
        "Autoprueba"
    };
    let mut md = format!("# {title} de Puente {}\n\n{} · {:.0} s\n\n| Papel | Paso | Resultado | Detalle | s |\n|---|---|---|---|---|\n", crate::update::version_text(), if ok { "TODO BIEN" } else { "HAY FALLOS" }, started.elapsed().as_secs_f32());
    for s in &steps {
        md += &format!("| {} | {} | {} | {} | {:.1} |\n", s.role, s.step, if s.ok { "✅" } else { "❌" }, s.detail.replace('|', "/").replace('\n', " "), s.secs);
    }
    std::fs::write(out.join("informe.md"), &md)?;
    std::fs::write(out.join("informe.json"), serde_json::to_vec_pretty(&steps)?)?;
    println!("{md}");
    Ok(ok)
}

// ---------------------------------------------------------------- sesión local: mandos y controles

/// Resultado de una comprobación del PC2 para que la cuente el PC1 (ok + detalle).
fn put_result(out: &Path, name: &str, ok: bool, detail: &str) {
    let _ = std::fs::create_dir_all(out.join("sync"));
    let _ = std::fs::write(out.join("sync").join(name), format!("{}\n{detail}", if ok { "ok" } else { "no" }));
}

fn get_result(out: &Path, name: &str, secs: u64) -> (bool, String) {
    match wait_for(Duration::from_secs(secs), || std::fs::read_to_string(out.join("sync").join(name)).ok().filter(|t| !t.is_empty())) {
        Some(t) => {
            let (ok, d) = t.split_once('\n').unwrap_or((&t, ""));
            (ok == "ok", d.to_string())
        }
        None => (false, "el PC2 no ha contestado".into()),
    }
}

/// Mandos del PC2 en texto (para el informe): lo que ve XInput, lo que Puente pide al mando
/// virtual y lo que aceptó el driver.
fn pads_text() -> String {
    let p = crate::win::pads_host::xinput_snapshot();
    let x = if p.is_empty() {
        "XInput: ninguno (Windows Server no trae el driver de mandos Xbox)".to_string()
    } else {
        p.iter().map(|(i, b, lt, rt, lx)| format!("XInput {}: botones {b:#06x} LT {lt} RT {rt} LX {lx}", i + 1)).collect::<Vec<_>>().join(" · ")
    };
    let list = |m: &std::sync::Mutex<[Option<u16>; crate::net::MAX_PADS]>| {
        let v: Vec<String> = m.lock().unwrap().iter().enumerate().filter_map(|(i, b)| b.map(|b| format!("mando {}: {b:#06x}", i + 1))).collect();
        if v.is_empty() { "nada".to_string() } else { v.join(" · ") }
    };
    format!("{x} · Puente pide: {} · el driver aceptó: {}", list(&crate::win::pads_host::WANT), list(&crate::win::pads_host::SENT))
}

/// ¿Hay un mando virtual en el PC2? (XInput o, si no lo ve, el que maneja Puente)
fn pad_exists() -> bool {
    !crate::win::pads_host::xinput_snapshot().is_empty() || crate::win::pads_host::WANT.lock().unwrap().iter().any(|b| b.is_some())
}

/// ¿Algún mando del PC2 tiene pulsado este botón? (XInput si lo ve; si no —Windows Server—, lo
/// que Puente le pide al mando virtual)
fn pad_has(bit: u16) -> bool {
    let x = crate::win::pads_host::xinput_snapshot();
    if !x.is_empty() {
        return x.iter().any(|(_, b, ..)| b & bit != 0);
    }
    crate::win::pads_host::WANT.lock().unwrap().iter().any(|b| b.is_some_and(|b| b & bit != 0))
}

/// El dueño abre el juego en su PC y se pone controles personalizados (su F → G del juego).
fn local_host_prepare(out: &Path) {
    let mut ch = crate::controls::Choice { custom: true, layout: Default::default() };
    ch.layout.set_key(0x21, 0x22);
    let _ = crate::profile::set_controls_choice(GAME_NAME, &ch);
    let Some(g) = crate::win::library::list().1.into_iter().find(|g| g.name == GAME_NAME) else {
        put_result(out, "h-r-juego", false, "el juego no está en la biblioteca");
        return;
    };
    crate::win::library::launch(&g.id);
    let ok = wait_for(Duration::from_secs(40), || (crate::win::library::tick().state == "jugando").then_some(()));
    put_result(out, "h-r-juego", ok.is_some(), &format!("estado: {}", crate::win::library::status().state));
}

/// Comprobaciones del PC2 en la sesión local, según las va pidiendo el J2 (pc1c).
#[derive(Default)]
struct PadSteps {
    owner_done: bool,
    a: bool,
    space: bool,
    lock: bool,
    lock_check: bool,
}

impl PadSteps {
    fn run(&mut self, h: &crate::host::HostHandle, out: &Path) {
        if !self.owner_done {
            self.owner_done = true;
            local_owner_steps(out);
        }
        if !self.a && flag(out, "c-j2-a") {
            self.a = true;
            let ok = wait_for(Duration::from_secs(8), || pad_has(0x1000).then_some(()));
            put_result(out, "h-r-a", ok.is_some(), &pads_text());
        }
        if !self.space && flag(out, "c-j2-espacio") {
            self.space = true;
            std::thread::sleep(Duration::from_millis(1500));
            let ok = !pad_has(0x1000) && pad_exists();
            put_result(out, "h-r-espacio", ok, &pads_text());
        }
        if !self.lock && flag(out, "c-j2-bloqueo-pide") {
            self.lock = true;
            h.room_cmd(&crate::room::RoomCmd::LockPads { on: true }).ok();
            std::thread::sleep(Duration::from_millis(800));
            touch(out, "h-bloqueado");
        }
        if !self.lock_check && flag(out, "c-j2-a2") {
            self.lock_check = true;
            std::thread::sleep(Duration::from_millis(1500));
            put_result(out, "h-r-bloqueo", pad_exists() && !pad_has(0x1000), &pads_text());
            h.room_cmd(&crate::room::RoomCmd::LockPads { on: false }).ok();
        }
    }
}

/// El dueño en su PC: atajos globales (overlay y bloqueo) y sus controles personalizados.
fn local_owner_steps(out: &Path) {
    use crate::win::inject::physical_key as key;
    let combo = |sc: u16| {
        key(0x1D, true);
        key(0x2A, true);
        key(sc, true);
        key(sc, false);
        key(0x2A, false);
        key(0x1D, false);
    };
    let _ = crate::win::hotkeys::take_overlay_request();
    combo(0x18); // O
    let o = wait_for(Duration::from_secs(3), || crate::win::hotkeys::take_overlay_request().then_some(()));
    let _ = crate::win::hotkeys::take_lock_request();
    combo(0x30); // B
    let b = wait_for(Duration::from_secs(3), || crate::win::hotkeys::take_lock_request().then_some(()));
    put_result(out, "h-r-atajos", o.is_some() && b.is_some(), &format!("Ctrl+Mayús+O: {} · Ctrl+Mayús+B: {}", if o.is_some() { "sí" } else { "no" }, if b.is_some() { "sí" } else { "no" }));
    // sus controles: con el juego delante, su F le llega al juego como G
    crate::win::library::ensure_game_focus();
    std::thread::sleep(Duration::from_millis(1200));
    let before = game_log_lines(out).len();
    key(0x21, true);
    std::thread::sleep(Duration::from_millis(60));
    key(0x21, false);
    let got = wait_for(Duration::from_secs(4), || {
        let l = game_log_lines(out);
        l[before.min(l.len())..].iter().any(|x| x == "K 71").then_some(())
    });
    let l = game_log_lines(out);
    let new = l[before.min(l.len())..].join(", ");
    let no_f = !new.split(", ").any(|x| x == "K 70");
    put_result(out, "h-r-dueno", got.is_some() && no_f, &format!("el juego recibe: {} · primer plano: {}", if new.is_empty() { "nada".into() } else { new.chars().take(120).collect::<String>() }, crate::win::library::game_is_foreground()));
}

// ---------------------------------------------------------------- PC2

pub fn host(out: &Path, game_exe: &Path) -> Result<()> {
    unsafe { std::env::set_var("PUENTE_AUTOPRUEBA_HOST", "1") };
    // (con varios invitados, el vídeo se reenvía de uno a otro: así se prueba ese camino)
    if std::env::var_os("PUENTE_RELE").is_none() {
        unsafe { std::env::set_var("PUENTE_RELE", "forzar") };
    }
    // (y que no vuelvan a salir delante mientras dura la prueba)
    std::thread::spawn(|| loop {
        let _ = minimize_popups();
        std::thread::sleep(Duration::from_secs(2));
    });
    let dir = out.join("pc2");
    let game_log = out.join("juego.log");
    // (y un segundo juego de prueba para la votación de cambiar de juego: en un PC de verdad el
    // primero de la biblioteca es un juego real, y la votación lo abría)
    let game2 = out.join("juego2").join("juego-prueba.exe");
    let _ = std::fs::create_dir_all(out.join("juego2"));
    let _ = std::fs::copy(game_exe, &game2);
    crate::win::library::save_customs(&[
        // (un juego de verdad no sabe qué hacer con el registro del juego de prueba: sin argumentos)
        crate::win::library::Custom {
            name: GAME_NAME.into(),
            exe: game_exe.display().to_string(),
            args: if std::env::var_os("PUENTE_PRUEBA_JUEGO_REAL").is_some() { String::new() } else { format!("\"{}\"", game_log.display()) },
        },
        crate::win::library::Custom { name: GAME_NAME_2.into(), exe: game2.display().to_string(), args: format!("\"{}\"", game_log.display()) },
    ])?;
    // un emulador de mentira (el juego de prueba con el nombre de Eden), su configuración y una ROM
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let emu_dir = appdata.join("Eden");
        let roms = out.join("roms");
        let _ = std::fs::create_dir_all(emu_dir.join("config"));
        let _ = std::fs::create_dir_all(&roms);
        let _ = std::fs::copy(game_exe, emu_dir.join("eden.exe"));
        let _ = std::fs::write(emu_dir.join("config").join("qt-config.ini"), format!("[UI]\nPaths\\gamedirs\\1\\deep_scan=true\nPaths\\gamedirs\\1\\path={}\nPaths\\gamedirs\\size=1\n", roms.display().to_string().replace('\\', "/")));
        let _ = std::fs::write(roms.join("Juego Emulado [0100000000000000][v0].nsp"), vec![0u8; 100 * 1024]);
    }
    let h = crate::host::start(0, Box::new(|_: &str, _: &str| true))?;
    info!("autoprueba PC2: {} listo", h.host_id);
    // latido (comprueba la sala y el estado del juego: si se cuelga, se nota)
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
    // la cuenta: la crea este PC (queda a su cargo); acepta las peticiones de vincular
    let name = user_name(out, 'h');
    let mut registered = false;
    // sesión local (fase final): 0 = no pedida, 1 = esperando a que se vacíe, 2 = en marcha, 3 = hecha
    let (mut local, mut asked_at, mut chat_at) = (0u8, Instant::now(), None::<Instant>);
    let mut pad_steps = PadSteps::default();
    loop {
        match local {
            0 if flag(out, "c-local-pide") => {
                local = 1;
                asked_at = Instant::now();
            }
            // (cuando pc1a y pc1b ya han acabado del todo y no queda nadie conectado)
            1 if (flag(out, "pc1a-terminado") && flag(out, "pc1b-terminado") && h.active.lock().unwrap().is_empty()) || asked_at.elapsed() > Duration::from_secs(150) => {
                h.local_start();
                if let Err(e) = h.invite_friend(&user_name(out, 'c'), false) {
                    warn!("autoprueba PC2: invitar en la sesión local: {e:#}");
                }
                local_host_prepare(out);
                touch(out, "h-local-listo");
                local = 2;
            }
            2 => {
                if chat_at.is_none() && h.chat_lines().iter().any(|(_, t)| t == "hola dueño") {
                    touch(out, "h-chat-ok");
                    let _ = h.local_chat("hola invitado");
                    chat_at = Some(Instant::now());
                }
                if chat_at.is_some() {
                    pad_steps.run(&h, out);
                }
                if (chat_at.is_some() && flag(out, "c-local-fin")) || asked_at.elapsed() > Duration::from_secs(330) {
                    h.local_stop();
                    crate::win::library::close();
                    local = 3;
                }
            }
            _ => {}
        }
        if let Some(i) = crate::account::info() {
            if i.name.is_none() && !registered {
                registered = true;
                crate::account::send(puente_proto::AccReq::Register { name: name.clone(), label: "PC2-PRUEBA".into(), password: PASSWORD.into() });
            }
            for r in &i.link_requests {
                crate::account::send(puente_proto::AccReq::LinkAnswer { device: r.id.clone(), ok: true });
            }
            if i.name.is_some() && !dir.join("info.json").exists() {
                let info = HostInfo { host_id: h.host_id.clone(), ..Default::default() };
                std::fs::write(dir.join("info.json.tmp"), serde_json::to_vec(&info)?)?;
                std::fs::rename(dir.join("info.json.tmp"), dir.join("info.json"))?;
            }
        }
        std::thread::sleep(Duration::from_millis(500));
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

/// Autoprueba con el cliente portátil (el de Mac) en el pc1a: ver diseno/spec-mac.md.
static MAC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn portable() -> bool {
    crate::portatil::enabled()
}

fn t_shot(p: &Path) -> Option<f32> {
    if portable() { crate::portatil::test_screenshot(p) } else { crate::client::test_screenshot(p) }
}

fn t_input(ev: InputEvent) {
    if portable() { crate::portatil::test_input(ev) } else { crate::client::test_input(ev) }
}

fn t_stats() -> String {
    if portable() { crate::portatil::stats_text() } else { crate::client::stats_text() }
}

struct Session {
    shared: Shared,
    cmds: mpsc::Sender<Cmd>,
}

fn run_session(conn: crate::connect::Connected) -> Session {
    let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
    shared.lock().unwrap().running = true;
    let (tx, rx) = mpsc::channel();
    let link = UiLink { cmds: rx, shared: shared.clone() };
    let sh = shared.clone();
    std::thread::spawn(move || {
        let r = if portable() {
            crate::portatil::run(Some((1280, 720)), 30, 6, "auto", conn, Some(link))
        } else {
            crate::client::run(crate::client::ClientArgs { res: Some((1280, 720)), fps: std::env::var("PUENTE_PRUEBA_FPS").ok().and_then(|v| v.parse().ok()).unwrap_or(30), mbps: 6, codec: "auto".into() }, conn, Some(link))
        };
        if let Err(e) = r {
            sh.lock().unwrap().error = Some(format!("{e:#}"));
        }
        sh.lock().unwrap().running = false;
    });
    Session { shared, cmds: tx }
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

/// Espera una invitación nueva (que no sea `skip`).
fn wait_invite(secs: u64, skip: &str) -> Option<crate::account::Invite> {
    wait_for(Duration::from_secs(secs), || crate::account::invites().into_iter().find(|i| i.token != skip))
}

pub fn client(out: &Path, name: &str) -> Result<()> {
    let mut c = Client { name: name.into(), out: out.to_path_buf(), t0: Instant::now(), steps: Vec::new() };
    let _ = std::fs::create_dir_all(out.join(name));
    let r = match name {
        "pc1b" => guest_steps(&mut c, out),
        "pc1c" => friend_steps(&mut c, out),
        _ => owner_steps(&mut c, out),
    };
    if let Err(e) = &r {
        c.check("error inesperado", false, format!("{e:#}"));
    }
    touch(out, &format!("{name}-terminado"));
    std::process::exit(0);
}

/// `PUENTE_PRUEBA_TURN=1`: la partida va obligada por el relay del servidor (coturn) y dura más de
/// 10 min, para cruzar todas sus renovaciones: permisos (4 min), reserva (5), canales (8) y clave de
/// sesión (10). Solo juegan el PC1 y el PC2: sin los otros jugadores ni el resto de pasos.
pub fn turn_only() -> bool {
    std::env::var("PUENTE_PRUEBA_TURN").is_ok_and(|v| v == "1")
}

/// 12 tramos de 1 min: en cada uno tiene que llegar vídeo y, al acabar, una tecla al juego.
fn turn_steps(c: &mut Client, out: &Path) {
    for i in 1..=12 {
        crate::client::test_measure_start();
        std::thread::sleep(Duration::from_secs(60));
        let m = crate::client::test_measure_stop();
        c.check(&format!("por el servidor: vídeo, minuto {i}"), m.as_ref().map_or(0, |m| m.frames()) > 0, m.map(|m| m.report()).unwrap_or_default());
        let before = game_log_lines(out).len();
        t_input(InputEvent::Key { scancode: 0x1E, down: true });
        t_input(InputEvent::Key { scancode: 0x1E, down: false });
        let got = wait_for(Duration::from_secs(6), || key_arrived(out, before, 65).then_some(()));
        c.check(&format!("por el servidor: tecla, minuto {i}"), got.is_some(), "");
    }
}

/// `PUENTE_PRUEBA_LATIDO=ms`: tramos alternos sin y con el latido (4 de cada), con la llegada de cada
/// paquete apuntada en «red.csv». Para saber si los parones con datos del móvil son la radio, que se
/// duerme entre imágenes. (Sin pintar el esqueleto: se mide lo que llega.)
fn latido_steps(c: &mut Client, secs: u64) {
    let Some(ms) = std::env::var("PUENTE_PRUEBA_LATIDO").ok().and_then(|v| v.parse::<u64>().ok()).filter(|&v| (2..=100).contains(&v)) else { return };
    crate::client::test_skel_paint(false);
    crate::client::test_net_log(true);
    for i in 0..8u64 {
        let on = i % 2 == 1;
        crate::client::test_latido(if on { ms } else { 0 });
        std::thread::sleep(Duration::from_secs(2));
        crate::client::test_net_mark(if on { ms } else { 0 });
        crate::client::test_measure_start();
        std::thread::sleep(Duration::from_secs(secs));
        let m = crate::client::test_measure_stop();
        c.check(&format!("vídeo medido (tramo {}, {})", i + 1, if on { format!("latido {ms} ms") } else { "sin latido".into() }), m.as_ref().map_or(0, |m| m.frames()) > 0, m.map(|m| m.report()).unwrap_or_default());
    }
    crate::client::test_latido(0);
    crate::client::test_net_log(false);
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        crate::client::test_net_save(&d.join("red.csv"));
    }
}

/// `PUENTE_PRUEBA_RECONEXIONES=N`: conectar, abrir el juego, verlo y cortar, N veces seguidas (para
/// cazar un parón que sale de vez en cuando al reconectar). Para en la primera que falle.
fn many_reconnects(c: &mut Client, out: &Path, st: &Store, host_id: &str) {
    let n: u32 = std::env::var("PUENTE_PRUEBA_RECONEXIONES").ok().and_then(|v| v.parse().ok()).unwrap_or(0).min(40);
    let mut good = 0;
    let mut why = String::new();
    for i in 0..n {
        // (el servidor deja pocas conexiones por minuto: una cada 9 s como mucho)
        let lap = Instant::now();
        let Some(join) = wait_for(Duration::from_secs(20), || crate::account::my_pcs().into_iter().find(|p| p.id == host_id).and_then(|p| p.join)) else {
            why = "no se ve el PC2".into();
            break;
        };
        let conn = match crate::connect::connect_owner(st, &crate::connect::ServerInfo::default(), &join) {
            Ok(x) => x,
            Err(e) => {
                why = format!("conectar: {e:#}");
                break;
            }
        };
        let s = run_session(conn);
        let game = wait_for(Duration::from_secs(15), || s.shared.lock().unwrap().games.iter().find(|g| g.name == GAME_NAME).cloned());
        if let Some(g) = &game {
            let _ = s.cmds.send(Cmd::LaunchId(g.id.clone()));
        }
        let shot = out.join("pc1a-reconexion.png");
        let seen = game.is_some() && wait_for(Duration::from_secs(15), || t_shot(&shot).filter(|&r| r > 0.25)).is_some();
        if !seen {
            why = format!("en la {}.ª no se ve el juego · {}", i + 1, t_stats());
            // (que al vigía del PC2 le dé tiempo a anotar dónde está)
            std::thread::sleep(Duration::from_secs(3));
        }
        s.shared.lock().unwrap().quit = true;
        wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        std::thread::sleep(Duration::from_secs(2));
        if !seen {
            break;
        }
        good += 1;
        std::thread::sleep(Duration::from_secs(9).saturating_sub(lap.elapsed()));
    }
    if n > 0 {
        c.check("reconectar muchas veces", good == n, format!("{good} de {n} {why}"));
    }
}

/// pc1a: pide vincularse a la cuenta del PC2, la cuenta lo acepta y se conecta a «su» PC2.
fn owner_steps(c: &mut Client, out: &Path) -> Result<()> {
    let h = user_name(out, 'h');
    start_account_session()?;
    let info_path = out.join("pc2").join("info.json");
    if !c.check("cuenta: el PC2 crea la cuenta", wait_for(Duration::from_secs(60), || info_path.exists().then_some(())).is_some(), "") {
        return Ok(());
    }
    wait_account(20);
    crate::account::send(puente_proto::AccReq::LinkRequest { name: h.clone(), label: "PC1-A".into() });
    let linked = wait_for(Duration::from_secs(30), || crate::account::info().filter(|i| i.name.as_deref() == Some(h.as_str())));
    if !c.check("cuenta: pedir vincular este PC y que la cuenta lo acepte", linked.is_some(), crate::account::message().map(|m| m.0).unwrap_or_default()) {
        return Ok(());
    }
    // ajustes del PC2 desde aquí (misma cuenta)
    let host_id = std::fs::read(&info_path).ok().and_then(|d| serde_json::from_slice::<HostInfo>(&d).ok()).map(|i| i.host_id).unwrap_or_default();
    crate::account::send(puente_proto::AccReq::PushConfig { device: host_id.clone(), json: r#"{"room_max":6}"#.into() });
    let perfil = out.join("pc2").join("appdata").join("Puente").join("perfil.json");
    let applied = wait_for(Duration::from_secs(20), || {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&perfil).ok()?).ok()?;
        (v["room_max"].as_u64() == Some(6)).then_some(())
    });
    c.check("cuenta: cambiar ajustes de otro de mis PCs", applied.is_some(), "");
    let st = Store::open()?;
    for round in 1..=2 {
        let tag = if round == 1 { "" } else { " (tras reconectar)" };
        let pc = wait_for(Duration::from_secs(30), || crate::account::my_pcs().into_iter().find(|p| p.id == host_id && p.join.is_some()));
        if !c.check(&format!("mis PCs: ver el PC2 encendido{tag}"), pc.is_some(), "") {
            return Ok(());
        }
        let conn = crate::connect::connect_owner(&st, &crate::connect::ServerInfo::default(), pc.unwrap().join.as_ref().unwrap());
        if !c.check(&format!("conectar a mi PC sin emparejar{tag}"), conn.is_ok(), conn.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
            return Ok(());
        }
        let conn = conn?;
        if turn_only() {
            let path = conn.transport.path();
            if !c.check("por el servidor: la ruta es el relay", matches!(path, Some(crate::ice::Path::Relay(_))), if path.is_some() { "" } else { "sin ruta" }) {
                return Ok(());
            }
        }
        let s = run_session(conn);
        let game = wait_for(Duration::from_secs(20), || s.shared.lock().unwrap().games.iter().find(|g| g.name == GAME_NAME).cloned());
        let n = s.shared.lock().unwrap().games.len();
        if !c.check(&format!("recibir la biblioteca{tag}"), game.is_some(), format!("{n} juegos")) {
            return Ok(());
        }
        let game = game.unwrap();
        let _ = s.cmds.send(Cmd::LaunchId(game.id.clone()));
        let playing = wait_for(Duration::from_secs(40), || (s.shared.lock().unwrap().status.state == "jugando").then_some(()));
        let st_now = s.shared.lock().unwrap().status.clone();
        if !c.check(&format!("abrir el juego desde el PC1{tag}"), playing.is_some(), format!("estado: {} {}", st_now.state, st_now.msg)) {
            return Ok(());
        }
        let shot = out.join(format!("pc1a-video-{round}.png"));
        let ratio = wait_for(Duration::from_secs(20), || t_shot(&shot).filter(|&r| r > 0.25));
        let last = t_shot(&shot).unwrap_or(0.0);
        c.check(&format!("ver el juego en el PC1{tag}"), ratio.is_some(), format!("{:.0} % de la imagen es el juego · {}", ratio.unwrap_or(last) * 100.0, t_stats()));
        if turn_only() {
            turn_steps(c, out);
            s.shared.lock().unwrap().quit = true;
            let closed = wait_for(Duration::from_secs(15), || game_log_lines(out).iter().any(|x| x == "Q").then_some(()));
            c.check("desconectar cierra el juego", closed.is_some(), "");
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
            return Ok(());
        }
        // (con un juego de verdad en el anfitrión no hay fondo de color que reconocer: se mide igual,
        // tras dejarle 20 s para cargar)
        let real = std::env::var("PUENTE_MEDIR_SIEMPRE").is_ok_and(|v| v == "1");
        if round == 1 && (ratio.is_some() || real) && !portable() {
            // Medida del vídeo de verdad (en la prueba cruzada, por la red real entre los dos PCs).
            // (tras 4 s: al abrir el juego el PC2 cambia a capturar solo su ventana y hay un hueco
            // de arranque que no es de la red; ese ya lo cuenta su registro «envío: hueco máx…»)
            std::thread::sleep(Duration::from_secs(if real { 20 } else { 4 }));
            // (con el esqueleto del prototipo: primero sin pintarlo y luego pintándolo, en la misma conexión)
            let ab = crate::client::skel_wanted();
            // (cuánto dura cada tramo: `PUENTE_PRUEBA_MEDIR_S`, 15 s si no)
            let secs: u64 = std::env::var("PUENTE_PRUEBA_MEDIR_S").ok().and_then(|v| v.parse().ok()).filter(|&v| (5..=300).contains(&v)).unwrap_or(15);
            latido_steps(c, secs);
            if ab {
                crate::client::test_skel_paint(false);
            }
            crate::client::test_measure_start();
            std::thread::sleep(Duration::from_secs(secs));
            let m = crate::client::test_measure_stop();
            let frames = m.as_ref().map_or(0, |m| m.frames());
            c.check(&if ab { format!("vídeo medido ({secs} s, sin pintar el esqueleto)") } else { format!("vídeo medido ({secs} s)") }, frames > 0, m.map(|m| m.report()).unwrap_or_default());
            if ab {
                crate::client::test_skel_paint(true);
                crate::client::test_measure_start();
                let film = std::env::var_os("PUENTE_PRUEBA_FILM").is_some();
                crate::win::render::FILMING.store(film, std::sync::atomic::Ordering::SeqCst);
                std::thread::sleep(Duration::from_secs(secs));
                crate::win::render::FILMING.store(false, std::sync::atomic::Ordering::SeqCst);
                let sk = crate::client::test_skel_measured();
                let gs = crate::client::test_guess_measured();
                let m = crate::client::test_measure_stop();
                let frames = m.as_ref().map_or(0, |m| m.frames());
                c.check(&format!("vídeo medido ({secs} s, con esqueleto)"), frames > 0, format!("{} · esqueleto pintado {sk} veces · adivinadas {gs} (aparte; máx {:.1} ms)", m.map(|m| m.report()).unwrap_or_default(), crate::client::GUESS_MAX_US.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1000.0));
            }
            // (y con el colchón adaptable, sin esqueleto: `PUENTE_PRUEBA_COLCHON=1`)
            if std::env::var("PUENTE_PRUEBA_COLCHON").is_ok_and(|v| v == "1") {
                crate::client::test_skel_paint(false);
                crate::client::test_colchon(true);
                std::thread::sleep(Duration::from_secs(3)); // (que aprenda cómo tiembla la red)
                crate::client::test_measure_start();
                std::thread::sleep(Duration::from_secs(secs));
                let m = crate::client::test_measure_stop();
                let frames = m.as_ref().map_or(0, |m| m.frames());
                c.check(&format!("vídeo medido ({secs} s, con colchón)"), frames > 0, format!("{} · colchón {} ms al final", m.map(|m| m.report()).unwrap_or_default(), crate::client::colchon_ms()));
                crate::client::test_colchon(false);
                crate::client::test_skel_paint(true);
            }
        }
        let before = game_log_lines(out).len();
        std::thread::sleep(Duration::from_millis(500));
        t_input(InputEvent::Key { scancode: 0x1E, down: true });
        t_input(InputEvent::Key { scancode: 0x1E, down: false });
        for _ in 0..5 {
            t_input(InputEvent::MouseMove { dx: 20, dy: 5 });
            std::thread::sleep(Duration::from_millis(30));
        }
        t_input(InputEvent::MouseButton { button: 0, down: true });
        t_input(InputEvent::MouseButton { button: 0, down: false });
        let got = wait_for(Duration::from_secs(6), || {
            let l = game_log_lines(out);
            let new = &l[before.min(l.len())..];
            (new.iter().any(|x| x == "K 65") && new.iter().any(|x| x.starts_with("M ")) && new.iter().any(|x| x == "C 0")).then_some(())
        });
        let l = game_log_lines(out);
        let new = l[before.min(l.len())..].join(", ");
        c.check(&format!("teclado y ratón llegan al juego{tag}"), got.is_some(), format!("recibido: {}", if new.is_empty() { "nada".into() } else { new.chars().take(200).collect::<String>() }));
        if round == 1 {
            // (cliente portátil: aún sin calidad automática ni capturas: M2; la partida compartida
            // sí, con los demás jugadores en Windows: Mac y Windows juntos)
            quality_steps(c);
            admin_room_steps(c, out, &s);
            admin_j2_steps(c, out, &s);
            capture_steps(c, out);
            files_clipboard_steps(c, out, &s);
            s.shared.lock().unwrap().quit = true;
            let closed = wait_for(Duration::from_secs(15), || game_log_lines(out).iter().any(|x| x == "Q").then_some(()));
            c.check("desconectar cierra el juego", closed.is_some(), "");
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
            std::thread::sleep(Duration::from_secs(2));
            drop(s);
            many_reconnects(c, out, &st, &host_id);
        } else {
            let q_before = game_log_lines(out).iter().filter(|x| *x == "Q").count();
            let _ = s.cmds.send(Cmd::Close);
            let closed = wait_for(Duration::from_secs(20), || (game_log_lines(out).iter().filter(|x| *x == "Q").count() > q_before).then_some(()));
            c.check("cerrar el juego desde el PC1", closed.is_some(), "");
            // emuladores: el juego del emulador está en la biblioteca y se abre con él
            wait_for(Duration::from_secs(10), || (s.shared.lock().unwrap().status.state != "jugando").then_some(()));
            let emu_game = s.shared.lock().unwrap().games.iter().find(|g| g.source == "Eden").cloned();
            c.check("emuladores: detectar los juegos del emulador", emu_game.as_ref().is_some_and(|g| g.name == "Juego Emulado"), emu_game.as_ref().map(|g| g.name.clone()).unwrap_or_else(|| "no aparece".into()));
            if let Some(g) = emu_game {
                std::thread::sleep(Duration::from_secs(2));
                let _ = s.cmds.send(Cmd::LaunchId(g.id.clone()));
                let playing = wait_for(Duration::from_secs(40), || {
                    let st = s.shared.lock().unwrap().status.clone();
                    (st.state == "jugando" && st.name == "Juego Emulado").then_some(())
                });
                c.check("emuladores: abrir un juego con su emulador", playing.is_some(), "");
                let _ = s.cmds.send(Cmd::Close);
                wait_for(Duration::from_secs(20), || (s.shared.lock().unwrap().status.state != "jugando").then_some(()));
            }
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
    }
    Ok(())
}

/// Acepta la petición de amistad de `friend` (usuario).
fn accept_friend(c: &mut Client, friend: &str) -> bool {
    let req = wait_for(Duration::from_secs(30), || crate::account::info().filter(|i| i.requests_in.iter().any(|r| r == friend)));
    if !c.check(&format!("amigos: llega la petición de {friend}"), req.is_some(), "") {
        return false;
    }
    crate::account::send(puente_proto::AccReq::FriendAdd { name: friend.to_string() });
    let ok = wait_for(Duration::from_secs(20), || crate::account::info().filter(|i| i.friends.iter().any(|f| f.name == friend))).is_some();
    c.check("amigos: aceptar la amistad", ok, "")
}

/// pc1a (admin de la partida) con pc1b: invitarle, pasarle el teclado y bloquearle.
/// Calidad automática: marcar el juego como competitivo → el PC2 sube los fps a mitad de partida;
/// volver a automático → vuelve a los de la conexión.
fn quality_steps(c: &mut Client) {
    let set = |k: crate::calidad::Kind| {
        let mut p = crate::profile::profile();
        if k == crate::calidad::Kind::Auto {
            p.game_quality.remove(GAME_NAME);
        } else {
            p.game_quality.insert(GAME_NAME.to_string(), k);
        }
        let _ = crate::profile::save_profile(&p);
    };
    let cfg = || if portable() { crate::portatil::test_config() } else { crate::client::test_config() };
    let base = cfg().map(|c| c.2).unwrap_or(0);
    set(crate::calidad::Kind::Competitive);
    // (con batería y el ahorro activado, el ahorro manda: los fps no suben, y eso es lo correcto)
    let saver = crate::profile::profile().battery_saver && crate::portatil::on_battery();
    if saver {
        std::thread::sleep(Duration::from_secs(5));
        let now = cfg().map(|c| c.2).unwrap_or(0);
        c.check("calidad: con batería manda el ahorro (no sube aunque sea competitivo)", now <= base, format!("{base} → {now} fps"));
    } else {
        let up = wait_for(Duration::from_secs(15), || cfg().filter(|c| c.2 > base).map(|c| c.2));
        c.check("calidad: juego competitivo → el PC2 sube los fps", up.is_some(), format!("{base} → {} fps", up.unwrap_or(base)));
    }
    set(crate::calidad::Kind::Auto);
    let back = wait_for(Duration::from_secs(15), || cfg().filter(|c| c.2 == base).map(|c| c.2));
    c.check("calidad: vuelve a la de la conexión", back.is_some(), cfg().map(|c| format!("{} fps", c.2)).unwrap_or_default());
}

fn admin_room_steps(c: &mut Client, out: &Path, s: &Session) {
    // encendido a distancia: el PC2 ya publicó cómo encenderlo; pedirlo con espera (como la
    // prueba de encendido) → el servidor lo acepta y avisa a los relevos de su red (aquí, este PC)
    let host = std::fs::read_to_string(out.join("pc2").join("info.json")).ok().and_then(|t| serde_json::from_str::<HostInfo>(&t).ok()).map(|i| i.host_id).unwrap_or_default();
    let ready = wait_for(Duration::from_secs(60), || crate::account::info().and_then(|i| i.devices.iter().find(|d| d.id == host && d.wake).map(|_| ())));
    c.check("encendido: el PC2 publica cómo encenderlo (y su cuenta lo ve)", ready.is_some(), "");
    if ready.is_some() {
        crate::account::send(puente_proto::AccReq::Wake { device: host.clone(), delay_secs: 2 });
        let msg = wait_for(Duration::from_secs(15), || crate::account::message().filter(|(m, _)| m.starts_with("Encendiendo")));
        c.check("encendido: el servidor acepta encender un PC de mi cuenta", msg.is_some(), msg.map(|m| m.0).unwrap_or_default());
    }

    let b = user_name(out, 'b');
    touch(out, "a-jugando");
    if !wait_flag(out, "b-amistad", 120) || !accept_friend(c, &b) {
        touch(out, "a-fin-b");
        return;
    }
    let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Invite { to: b.clone(), spectator: false }));
    let joined = wait_for(Duration::from_secs(60), || room_of(s).filter(|r| r.members.iter().any(|m| m.user == b)));
    if !c.check("jugar juntos: el amigo invitado entra a la partida", joined.is_some(), room_of(s).map(|r| r.members.iter().map(|m| m.label()).collect::<Vec<_>>().join(", ")).unwrap_or_default()) {
        touch(out, "a-fin-b");
        return;
    }
    let room = joined.unwrap();
    c.check("jugar juntos: el primero es admin y tiene el teclado", room.i_am_admin() && room.me().is_some_and(|m| m.keyboard), "");
    let guest = room.members.iter().find(|m| m.user == b).map(|m| m.id).unwrap_or(0);
    // J3: chat y voz
    let got = wait_for(Duration::from_secs(20), || s.shared.lock().unwrap().chat.iter().any(|c| c.2 == "hola desde b").then_some(()));
    c.check("chat: llega el mensaje de otro jugador", got.is_some(), "");
    let _ = s.cmds.send(Cmd::Chat("hola b".into()));
    if wait_flag(out, "b-voz", 40) {
        let n = wait_for(Duration::from_secs(10), || s.shared.lock().unwrap().voice_rx.get(&guest).copied().filter(|&n| n > 0));
        c.check("voz: llega la voz de otro jugador", n.is_some(), format!("{} paquetes", n.unwrap_or(0)));
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Mute { id: guest, on: true }));
        std::thread::sleep(Duration::from_secs(2));
        let before = s.shared.lock().unwrap().voice_rx.get(&guest).copied().unwrap_or(0);
        touch(out, "a-silencio");
        if wait_flag(out, "b-voz2", 30) {
            std::thread::sleep(Duration::from_secs(2));
            let after = s.shared.lock().unwrap().voice_rx.get(&guest).copied().unwrap_or(0);
            c.check("voz: silenciado por el admin, no se le oye", after == before, format!("{before} → {after}"));
        }
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Mute { id: guest, on: false }));
    }
    // J4: votación (pc1b propone cambiar de juego; con el sí del admin sale) y grupos
    if wait_flag(out, "b-voto", 40) {
        let v = wait_for(Duration::from_secs(10), || room_of(s).and_then(|r| r.vote));
        c.check("votación: llega la propuesta de otro jugador", v.is_some(), v.as_ref().map(|v| v.text.clone()).unwrap_or_default());
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Cast { yes: true }));
        let done = wait_for(Duration::from_secs(10), || room_of(s).and_then(|r| r.last_vote).filter(|l| l.starts_with("Aprobado")));
        c.check("votación: con mayoría se aprueba", done.is_some(), done.unwrap_or_default());
    }
    crate::account::send(puente_proto::AccReq::SetGroup { name: "Prueba".into(), members: vec![b.clone()] });
    let g = wait_for(Duration::from_secs(15), || crate::account::info().filter(|i| i.groups.iter().any(|(n, m)| n == "Prueba" && m.contains(&b))));
    c.check("grupos: crear un grupo de amigos", g.is_some(), "");
    if wait_flag(out, "b-sin-teclado", 60) {
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Keyboard { id: guest }));
        let moved = wait_for(Duration::from_secs(10), || room_of(s).filter(|r| r.members.iter().any(|m| m.id == guest && m.keyboard)));
        c.check("jugar juntos: pasar el teclado", moved.is_some(), "");
        touch(out, "a-teclado-dado");
    }
    if wait_flag(out, "b-con-teclado", 60) {
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Ban { id: guest }));
        let gone = wait_for(Duration::from_secs(15), || room_of(s).filter(|r| !r.members.iter().any(|m| m.user == b)));
        c.check("jugar juntos: bloquear a un jugador", gone.is_some(), "");
        c.check("jugar juntos: el teclado vuelve al admin", gone.as_ref().is_some_and(|r| r.me().is_some_and(|m| m.keyboard)), "");
        // otra invitación: el bloqueado no puede volver a entrar
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Invite { to: b.clone(), spectator: false }));
        touch(out, "a-bloqueado");
    }
    wait_flag(out, "b-fin", 60);
    touch(out, "a-fin-b");
}

/// pc1a (admin) con pc1c: invitarle y crear un código con contraseña.
fn admin_j2_steps(c: &mut Client, out: &Path, s: &Session) {
    let cname = user_name(out, 'c');
    touch(out, "a-listo-j2");
    if !wait_flag(out, "c-amistad", 90) || !accept_friend(c, &cname) {
        return;
    }
    let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Invite { to: cname.clone(), spectator: false }));
    let joined = wait_for(Duration::from_secs(60), || room_of(s).filter(|r| r.members.iter().any(|m| m.user == cname)));
    c.check("invitados: el amigo invitado entra sin emparejar", joined.is_some(), "");
    touch(out, "a-ve-a-c");
    wait_flag(out, "c-fuera-1", 40);
    wait_for(Duration::from_secs(20), || room_of(s).filter(|r| !r.members.iter().any(|m| m.user == cname)));
    let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Code { minutes: 10, uses: 2, password: "clave-123".into(), spectator: true }));
    let code = wait_for(Duration::from_secs(15), || s.shared.lock().unwrap().room_code.clone());
    c.check("invitados: crear un código con contraseña", code.is_some(), code.clone().unwrap_or_default());
    if let Some(code) = code {
        let _ = std::fs::write(out.join("sync").join("codigo"), code.split_whitespace().next().unwrap_or(""));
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
        if let Some(r) = joined {
            let spec = r.members.iter().find(|m| m.user == cname);
            c.check("espectadores: entra como espectador", spec.is_some_and(|m| m.spectator), "");
            if let Some(id) = spec.map(|m| m.id) {
                let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Keyboard { id }));
                let now = wait_for(Duration::from_secs(8), || room_of(s).filter(|r| r.members.iter().any(|m| m.id == id && m.keyboard && !m.spectator)));
                c.check("espectadores: darle el teclado lo pasa a jugador", now.is_some(), "");
                // bloquear los mandos de los demás (y desbloquear)
                let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::LockPads { on: true }));
                let locked = wait_for(Duration::from_secs(8), || room_of(s).filter(|r| r.pads_locked));
                let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::LockPads { on: false }));
                let unlocked = wait_for(Duration::from_secs(8), || room_of(s).filter(|r| !r.pads_locked));
                c.check("mandos: el admin bloquea y desbloquea los de los demás", locked.is_some() && unlocked.is_some(), "");
                let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::Keyboard { id: room_of(s).and_then(|r| r.me().map(|m| m.id)).unwrap_or(0) }));
            }
        }
    }
    wait_flag(out, "c-codigo-hecho", 60);
}

/// Cuenta propia para un jugador de prueba.
fn own_account(c: &mut Client, who: char, label: &str) -> Result<bool> {
    let me = user_name(&c.out.clone(), who);
    start_account_session()?;
    if !c.check("cuenta: conectar con el servidor", wait_account(30).is_some(), "") {
        return Ok(false);
    }
    crate::account::send(puente_proto::AccReq::Register { name: me.clone(), label: label.into(), password: PASSWORD.into() });
    let ok = wait_for(Duration::from_secs(15), || crate::account::info().filter(|i| i.name.as_deref() == Some(me.as_str()))).is_some();
    Ok(c.check("cuenta: crear una cuenta con nombre único", ok, crate::account::message().map(|m| m.0).unwrap_or_default()))
}

/// pc1b: otra cuenta, amigo de la del PC2; entra a la partida por invitación.
fn guest_steps(c: &mut Client, out: &Path) -> Result<()> {
    let r = guest_inner(c, out);
    touch(out, "b-fin");
    r
}

fn guest_inner(c: &mut Client, out: &Path) -> Result<()> {
    if !own_account(c, 'b', "PC1-B")? {
        return Ok(());
    }
    if !wait_flag(out, "a-jugando", 480) {
        c.check("jugar juntos: esperar a que el admin esté jugando", false, "");
        return Ok(());
    }
    crate::account::send(puente_proto::AccReq::FriendAdd { name: user_name(out, 'h') });
    touch(out, "b-amistad");
    let Some(inv) = wait_invite(60, "") else {
        c.check("jugar juntos: recibir la invitación", false, "");
        return Ok(());
    };
    let st = Store::open()?;
    let conn = crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &inv.join, &crate::account::GuestVia::Invite(inv.token.clone()));
    if !c.check("jugar juntos: unirse por invitación a la partida en curso", conn.is_ok(), conn.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default()) {
        return Ok(());
    }
    let s = run_session(conn?);
    let room = wait_for(Duration::from_secs(15), || room_of(&s).filter(|r| r.members.len() == 2 && r.members.iter().all(|m| !m.user.is_empty())));
    let detail = room.as_ref().map(|r| r.members.iter().map(|m| format!("{}{}{}", m.label(), if m.admin { " (admin)" } else { "" }, if m.keyboard { " (teclado)" } else { "" })).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    c.check("jugar juntos: ver a los jugadores con «usuario» o «usuario-PC»", room.as_ref().is_some_and(|r| !r.i_am_admin() && r.members.iter().any(|m| m.label().contains('-'))), detail);
    let shot = out.join("pc1b-video.png");
    let ratio = wait_for(Duration::from_secs(25), || crate::client::test_screenshot(&shot).filter(|&r| r > 0.25));
    c.check("jugar juntos: el invitado ve el juego", ratio.is_some(), format!("{:.0} %", ratio.unwrap_or(0.0) * 100.0));
    // J3: chat y voz (paquetes de voz de prueba: aquí no hay micrófono)
    let _ = s.cmds.send(Cmd::Chat("hola desde b".into()));
    let got = wait_for(Duration::from_secs(20), || s.shared.lock().unwrap().chat.iter().any(|c| c.2 == "hola b").then_some(()));
    c.check("chat: recibir la respuesta", got.is_some(), "");
    for _ in 0..20 {
        crate::client::test_send_voice(&[0, 0, 0, 0, 3, 0, 0xf8, 0xff, 0xfe]);
        std::thread::sleep(Duration::from_millis(20));
    }
    touch(out, "b-voz");
    if wait_flag(out, "a-silencio", 30) {
        for _ in 0..20 {
            crate::client::test_send_voice(&[1, 0, 0, 0, 3, 0, 0xf8, 0xff, 0xfe]);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    touch(out, "b-voz2");
    // J4: proponer cambiar de juego (no es admin: va por votación)
    let game = s.shared.lock().unwrap().games.iter().find(|g| g.name == GAME_NAME_2).cloned();
    if let Some(game) = game {
        let _ = s.cmds.send(Cmd::Room(crate::room::RoomCmd::StartVote { vote: crate::room::VoteKind::Game { id: game.id, name: game.name } }));
    }
    touch(out, "b-voto");
    let done = wait_for(Duration::from_secs(20), || room_of(&s).and_then(|r| r.last_vote).filter(|l| l.starts_with("Aprobado")));
    c.check("votación: ver el resultado", done.is_some(), done.unwrap_or_default());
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
    let ended = wait_for(Duration::from_secs(30), || (!s.shared.lock().unwrap().running).then_some(()));
    let err = s.shared.lock().unwrap().error.clone().unwrap_or_default();
    c.check("jugar juntos: el bloqueado sale con aviso", ended.is_some() && err.contains("bloque"), err);
    wait_flag(out, "a-bloqueado", 30);
    if let Some(inv2) = wait_invite(30, &inv.token) {
        std::thread::sleep(Duration::from_secs(1));
        let again = crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &inv2.join, &crate::account::GuestVia::Invite(inv2.token.clone()));
        let why = again.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_else(|| "entró".into());
        c.check("jugar juntos: el bloqueado no puede volver a entrar", again.is_err() && why.contains("bloque"), why);
    } else {
        c.check("jugar juntos: el bloqueado no puede volver a entrar", false, "no llegó la segunda invitación");
    }
    Ok(())
}

/// pc1c: otra cuenta; entra por invitación y luego con código y contraseña.
fn friend_steps(c: &mut Client, out: &Path) -> Result<()> {
    let r = friend_inner(c, out);
    touch(out, "c-fin");
    r
}

fn friend_inner(c: &mut Client, out: &Path) -> Result<()> {
    if !own_account(c, 'c', "PC1-C")? {
        return Ok(());
    }
    if !wait_flag(out, "a-listo-j2", 540) {
        c.check("amigos: esperar a pc1a", false, "");
        return Ok(());
    }
    crate::account::send(puente_proto::AccReq::FriendAdd { name: user_name(out, 'h') });
    touch(out, "c-amistad");
    let friends = wait_for(Duration::from_secs(40), || crate::account::info().filter(|i| i.friends.iter().any(|f| f.name == user_name(out, 'h'))));
    let online = friends.as_ref().is_some_and(|i| i.friends.iter().any(|f| f.devices.iter().any(|d| d.online)));
    c.check("amigos: ver al amigo y sus PCs conectados", friends.is_some() && online, "");
    let Some(inv) = wait_invite(40, "") else {
        c.check("invitados: recibir la invitación", false, "");
        return Ok(());
    };
    let first_token = inv.token.clone();
    let st = Store::open()?;
    match crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &inv.join, &crate::account::GuestVia::Invite(inv.token.clone())) {
        Ok(conn) => {
            let s = run_session(conn);
            let shot = out.join("pc1c-invitado.png");
            let ratio = wait_for(Duration::from_secs(25), || crate::client::test_screenshot(&shot).filter(|&r| r > 0.25));
            c.check("invitados: el invitado ve el juego", ratio.is_some(), "");
            // no salir antes de que el admin (que mira cada 200 ms) lo haya visto en la sala
            wait_flag(out, "a-ve-a-c", 20);
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
        Err(e) => {
            c.check("invitados: entrar por invitación", false, format!("{e:#}"));
        }
    }
    touch(out, "c-fuera-1");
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
            std::thread::sleep(Duration::from_secs(8));
            c.check("invitados: con el código y la contraseña entra", true, "");
            s.shared.lock().unwrap().quit = true;
            wait_for(Duration::from_secs(10), || (!s.shared.lock().unwrap().running).then_some(()));
        }
        Err(e) => {
            c.check("invitados: con el código y la contraseña entra", false, format!("{e:#}"));
        }
    }
    touch(out, "c-codigo-hecho");
    local_session_steps(c, out, &st, &first_token);
    Ok(())
}

/// Sesión local: el dueño del PC2 juega en su propio PC y el amigo se une por invitación.
fn local_session_steps(c: &mut Client, out: &Path, st: &Store, skip: &str) {
    touch(out, "c-local-pide");
    if !c.check("sesión local: el dueño la empieza en su PC", wait_flag(out, "h-local-listo", 170), "") {
        return;
    }
    let Some(inv) = wait_invite(40, skip) else {
        c.check("sesión local: recibir la invitación del dueño", false, "");
        return;
    };
    let conn = match crate::connect::connect_guest(st, &crate::connect::ServerInfo::default(), &inv.join, &crate::account::GuestVia::Invite(inv.token.clone())) {
        Ok(conn) => conn,
        Err(e) => {
            c.check("sesión local: unirse a la sesión del dueño", false, format!("{e:#}"));
            return;
        }
    };
    let s = run_session(conn);
    let h = user_name(out, 'h');
    let room = wait_for(Duration::from_secs(20), || room_of(&s).filter(|r| r.members.iter().any(|m| m.user == h) && r.me().is_some()));
    let owner_rules = room.as_ref().is_some_and(|r| r.members.iter().any(|m| m.user == h && m.admin && m.keyboard) && r.me().is_some_and(|m| !m.keyboard && !m.admin));
    c.check("sesión local: el dueño está en la partida (admin y con el teclado)", owner_rules, room.map(|r| format!("{} jugadores", r.members.len())).unwrap_or_default());
    let _ = s.cmds.send(Cmd::Chat("hola dueño".into()));
    let got = wait_for(Duration::from_secs(20), || s.shared.lock().unwrap().chat.iter().any(|x| x.2 == "hola invitado").then_some(()));
    c.check("sesión local: chat con el dueño (ida y vuelta)", got.is_some() && flag(out, "h-chat-ok"), "");
    let (ok, d) = get_result(out, "h-r-juego", 5);
    c.check("sesión local: el dueño abre un juego en su PC", ok, d);
    let (ok, d) = get_result(out, "h-r-atajos", 30);
    c.check("sesión local: atajos del dueño (overlay y bloqueo)", ok, d);
    let (ok, d) = get_result(out, "h-r-dueno", 20);
    c.check("controles: los personalizados del dueño (su F → G del juego)", ok, d);
    // J2: sus controles personalizados para este juego (la F hace de A; el espacio ya no)
    let mut ch = crate::controls::Choice { custom: true, layout: Default::default() };
    ch.layout.assign(0x21, crate::controls::Out::Button(crate::controls::A));
    let _ = crate::profile::set_controls_choice(GAME_NAME, &ch);
    crate::client::controls_changed();
    std::thread::sleep(Duration::from_secs(2));
    crate::client::test_input(InputEvent::Key { scancode: 0x21, down: true });
    touch(out, "c-j2-a");
    let (ok, d) = get_result(out, "h-r-a", 20);
    crate::client::test_input(InputEvent::Key { scancode: 0x21, down: false });
    c.check("J2: su teclado es un mando propio en el PC2 (F → A personalizado)", ok, d);
    crate::client::test_input(InputEvent::Key { scancode: 0x39, down: true });
    touch(out, "c-j2-espacio");
    let (ok, d) = get_result(out, "h-r-espacio", 20);
    crate::client::test_input(InputEvent::Key { scancode: 0x39, down: false });
    c.check("J2: sin solapes (el espacio ya no es A)", ok, d);
    touch(out, "c-j2-bloqueo-pide");
    if wait_flag(out, "h-bloqueado", 20) {
        crate::client::test_input(InputEvent::Key { scancode: 0x21, down: true });
        touch(out, "c-j2-a2");
        let (ok, d) = get_result(out, "h-r-bloqueo", 20);
        crate::client::test_input(InputEvent::Key { scancode: 0x21, down: false });
        c.check("mandos bloqueados: el mando del J2 sigue ahí pero quieto", ok, d);
    } else {
        c.check("mandos bloqueados: el mando del J2 sigue ahí pero quieto", false, "el PC2 no ha bloqueado");
    }
    touch(out, "c-local-fin");
    // el dueño termina la sesión: los que se unieron salen
    let out_ok = wait_for(Duration::from_secs(30), || (!s.shared.lock().unwrap().running).then_some(()));
    c.check("sesión local: al terminarla, los demás salen", out_ok.is_some(), "");
    if out_ok.is_none() {
        s.shared.lock().unwrap().quit = true;
    }
}

/// Captura del fotograma y clip de los últimos segundos (comprobado con ffprobe si está).
fn capture_steps(c: &mut Client, out: &Path) {
    let shot = if portable() { crate::portatil::take_screenshot() } else { crate::client::take_screenshot() };
    let ok = wait_for(Duration::from_secs(10), || std::fs::metadata(&shot).ok().filter(|m| m.len() > 1000).map(|m| m.len()));
    c.check("capturas: guardar una captura de lo que se ve", ok.is_some(), format!("{} bytes", ok.unwrap_or(0)));
    let _ = std::fs::copy(&shot, out.join("captura.png"));
    let clip = if portable() { crate::portatil::save_clip() } else { crate::client::save_clip() };
    let size = wait_for(Duration::from_secs(20), || std::fs::metadata(&clip).ok().filter(|m| m.len() > 10_000).map(|m| m.len()));
    let mut detail = format!("{} KB", size.unwrap_or(0) / 1024);
    let mut good = size.is_some();
    if let (true, Some(dir)) = (good, std::env::var_os("FFMPEG_DIR")) {
        let probe = std::path::PathBuf::from(dir).join("bin").join("ffprobe.exe");
        if let Ok(o) = Command::new(probe).args(["-v", "error", "-show_entries", "stream=codec_name:format=duration", "-of", "csv=p=0"]).arg(&clip).output() {
            let txt = String::from_utf8_lossy(&o.stdout).replace(['\r', '\n'], " ");
            good = txt.contains("h264") || txt.contains("hevc");
            detail = format!("{detail} · ffprobe: {txt}");
        }
    }
    let _ = std::fs::copy(&clip, out.join("clip.mp4"));
    c.check("capturas: guardar los últimos segundos en MP4 (y que se pueda abrir)", good, detail);
}

/// Enviar un archivo al PC2 y el portapapeles en los dos sentidos. (El lado del PC2 del
/// portapapeles lo comprueba `clipboard_watch`, en el PC2: en la prueba cruzada son dos PCs.)
fn files_clipboard_steps(c: &mut Client, out: &Path, s: &Session) {
    let f = out.join(format!("archivo-prueba-{:08x}.bin", rand::random::<u32>()));
    let data: Vec<u8> = (0..300_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let _ = std::fs::write(&f, &data);
    let _ = s.cmds.send(Cmd::SendFile(f.clone()));
    let st = wait_for(Duration::from_secs(40), || {
        let t = s.shared.lock().unwrap().file_status.clone();
        (t.contains("enviado") || t.contains("no ha aceptado") || t.contains("perdió")).then_some(t)
    });
    c.check("archivos: enviar un archivo al PC2 (300 KB)", st.as_ref().is_some_and(|t| t.contains("enviado")), st.unwrap_or_else(|| s.shared.lock().unwrap().file_status.clone()));
    // portapapeles: PC1 → PC2 → PC1
    s.shared.lock().unwrap().clipboard = true;
    std::thread::sleep(Duration::from_millis(800));
    let text = format!("puente-pc1-{:08x}", rand::random::<u32>());
    // (otro programa puede tenerlo ocupado: si no se copia aquí, no es que no llegue al PC2)
    let copied = wait_for(Duration::from_secs(5), || (crate::win::clipboard::set_text(&text) && crate::win::clipboard::get_text().as_deref() == Some(&text)).then_some(()));
    let _ = std::fs::write(out.join("sync").join("a-portapapeles"), &text);
    let (ok, d) = get_result(out, "h-portapapeles", 40);
    c.check("portapapeles: lo copiado en el PC1 llega al PC2", ok, if copied.is_some() { d } else { format!("{d} · en el PC1 no se pudo copiar") });
    let back = wait_for(Duration::from_secs(30), || std::fs::read_to_string(out.join("sync").join("h-portapapeles-texto")).ok().filter(|t| !t.is_empty()));
    let got = back.as_ref().and_then(|t| wait_for(Duration::from_secs(10), || crate::win::clipboard::get_text().filter(|g| g == t)));
    c.check("portapapeles: lo copiado en el PC2 llega al PC1", got.is_some(), back.map(|t| format!("esperado {t} · aquí: {}", crate::win::clipboard::get_text().unwrap_or_default())).unwrap_or_else(|| "el PC2 no lo ha copiado".into()));
    s.shared.lock().unwrap().clipboard = false;
}

/// PC2: cuando el pc1a copia algo, ¿llega al portapapeles de este PC? Y copia otra cosa aquí
/// para que el pc1a compruebe que le llega.
fn clipboard_watch(out: PathBuf, stop: Arc<std::sync::atomic::AtomicBool>) {
    std::thread::spawn(move || {
        let flag = out.join("sync").join("a-portapapeles");
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(300));
            let Some(text) = std::fs::read_to_string(&flag).ok().filter(|t| !t.is_empty()) else { continue };
            let got = wait_for(Duration::from_secs(15), || crate::win::clipboard::get_text().filter(|g| *g == text));
            put_result(&out, "h-portapapeles", got.is_some(), &format!("en el PC2: {}", crate::win::clipboard::get_text().unwrap_or_default().chars().take(40).collect::<String>()));
            std::thread::sleep(Duration::from_secs(1));
            let mine = format!("puente-pc2-{:08x}", rand::random::<u32>());
            crate::win::clipboard::set_text(&mine);
            let _ = std::fs::write(out.join("sync").join("h-portapapeles-texto"), &mine);
            return;
        }
    });
}

// ---------------------------------------------------------------- prueba cruzada (PC1 real ↔ PC2 real)
//
//   puente --cruzada-pc2 SALIDA JUEGO.exe CLAVE      en el PC2: anfitrión + pc1b/pc1c simulados
//   puente --cruzada-pc1 SALIDA IP_DEL_PC2 CLAVE     en el PC1: el pc1a de verdad, por la red
//
// El resto de la autoprueba se coordina con archivos en SALIDA (sync/, juego.log, pc2/info.json…).
// Aquí el PC2 sirve su carpeta por la red local (TCP, con la CLAVE de la ejecución) y el PC1 la
// refleja: trae lo que escribe el PC2 y le manda sus marcas y su resultado. Así el código de la
// autoprueba no cambia. (La regla del firewall para el puerto la pone el flujo de GitHub.)

pub const CROSS_PORT: u16 = 47990;
/// Lo que el PC1 trae del PC2 una y otra vez (crece o cambia durante la prueba).
const CROSS_PULL: &[&str] = &["id.txt", "pc2/info.json", "juego.log", "pc2/appdata/Puente/perfil.json"];

fn cross_path(out: &Path, rel: &str) -> Option<PathBuf> {
    let p = Path::new(rel);
    p.components().all(|c| matches!(c, std::path::Component::Normal(_))).then(|| out.join(p))
}

/// PC2: atiende «CLAVE GET ruta», «CLAVE PUT ruta tamaño» + datos y «CLAVE LIST carpeta».
fn cross_serve(out: PathBuf, key: String) -> Result<()> {
    use std::io::{BufRead, BufReader, Read, Write};
    let l = std::net::TcpListener::bind(("0.0.0.0", CROSS_PORT)).context("abrir el puerto de la prueba cruzada")?;
    info!("prueba cruzada: el PC2 escucha en el puerto {CROSS_PORT}");
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let (out, key) = (out.clone(), key.clone());
            std::thread::spawn(move || -> Option<()> {
                let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
                let mut r = BufReader::new(s.try_clone().ok()?);
                let mut line = String::new();
                r.read_line(&mut line).ok()?;
                let w: Vec<&str> = line.trim_end().splitn(4, ' ').collect();
                if w.first() != Some(&key.as_str()) || w.len() < 3 {
                    return None;
                }
                let p = cross_path(&out, w[2])?;
                let mut s = s;
                match w[1] {
                    "GET" => match std::fs::read(&p) {
                        Ok(d) => {
                            s.write_all(format!("{}\n", d.len()).as_bytes()).ok()?;
                            s.write_all(&d).ok()?;
                        }
                        Err(_) => s.write_all(b"-1\n").ok()?,
                    },
                    "PUT" => {
                        let n: usize = w.get(3)?.parse().ok()?;
                        let mut d = vec![0u8; n];
                        r.read_exact(&mut d).ok()?;
                        let _ = std::fs::create_dir_all(p.parent()?);
                        let tmp = p.with_extension("cruzada.tmp");
                        std::fs::write(&tmp, &d).ok()?;
                        std::fs::rename(&tmp, &p).ok()?;
                        s.write_all(b"0\n").ok()?;
                    }
                    "LIST" => {
                        let names: Vec<String> = std::fs::read_dir(&p).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
                        let d = names.join("\n");
                        s.write_all(format!("{}\n", d.len()).as_bytes()).ok()?;
                        s.write_all(d.as_bytes()).ok()?;
                    }
                    _ => {}
                }
                Some(())
            });
        }
    });
    Ok(())
}

/// Prueba cruzada por internet: «CAJA.CLAVE» (buzón del servidor, ver crates/signal/src/cruzada.rs).
#[derive(Clone)]
struct Relay {
    caja: String,
    clave: String,
}

fn relay_of(key: &str) -> Option<Relay> {
    let (caja, clave) = key.split_once('.')?;
    Some(Relay { caja: caja.into(), clave: clave.into() })
}

impl Relay {
    /// Una petición al buzón: (código HTTP, cuerpo).
    fn req(&self, op: &str, ruta: &str, body: &[u8]) -> Option<(u16, Vec<u8>)> {
        use crate::signal_client::{SIGNAL_ADDR, SIGNAL_CERT_SHA256, tls_stream};
        use std::io::{Read, Write};
        let mut s = tls_stream(SIGNAL_ADDR, SIGNAL_CERT_SHA256, Duration::from_secs(10)).ok()?;
        let head = format!(
            "POST /v1/cruzada HTTP/1.1\r\nHost: {SIGNAL_ADDR}\r\nConnection: close\r\nUser-Agent: puente\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nx-cruzada-clave: {}\r\nx-cruzada-caja: {}\r\nx-cruzada-op: {op}\r\nx-cruzada-ruta: {ruta}\r\n\r\n",
            body.len(),
            self.clave,
            self.caja
        );
        s.write_all(head.as_bytes()).ok()?;
        s.write_all(body).ok()?;
        s.flush().ok()?;
        let mut all = Vec::new();
        // (rustls: si el servidor cierra sin close_notify, vale lo leído)
        let _ = s.read_to_end(&mut all);
        let end = all.windows(4).position(|w| w == b"\r\n\r\n")?;
        let headers = String::from_utf8_lossy(&all[..end]).to_string();
        let code: u16 = headers.split_whitespace().nth(1)?.parse().ok()?;
        let len: Option<usize> = headers.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())?
        });
        let mut data = all[end + 4..].to_vec();
        if let Some(l) = len {
            if data.len() < l {
                return None; // cortada
            }
            data.truncate(l);
        }
        Some((code, data))
    }
    fn get(&self, rel: &str) -> Option<Vec<u8>> {
        self.req("get", rel, &[]).filter(|(c, _)| *c == 200).map(|(_, d)| d)
    }
    fn put(&self, rel: &str, data: &[u8]) -> bool {
        self.req("put", rel, data).is_some_and(|(c, _)| c == 204)
    }
    /// (ruta, tamaño) de lo que hay en `dir` («» = todo el buzón).
    fn list(&self, dir: &str) -> Option<Vec<(String, usize)>> {
        let (c, d) = self.req("list", dir, &[])?;
        (c == 200).then(|| String::from_utf8_lossy(&d).lines().filter_map(|l| l.rsplit_once(' ').map(|(n, s)| (n.to_string(), s.parse().unwrap_or(0)))).collect())
    }
}

/// PC2 por internet: sube su parte (lo que el PC1 trae y sus marcas) y baja lo que deja el PC1.
fn cross_relay_mirror(out: PathBuf, via: Relay) {
    info!("prueba cruzada: el PC2 usa el buzón del servidor (por internet)");
    std::thread::spawn(move || {
        let mut sent: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
        let write = |p: &Path, d: &[u8]| {
            let _ = std::fs::create_dir_all(p.parent().unwrap_or(&out));
            let tmp = p.with_extension("cruzada.tmp");
            if std::fs::write(&tmp, d).is_ok() {
                let _ = std::fs::rename(&tmp, p);
            }
        };
        loop {
            let mut mine: Vec<String> = CROSS_PULL.iter().map(|s| s.to_string()).collect();
            if let Ok(rd) = std::fs::read_dir(out.join("sync")) {
                mine.extend(rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.ends_with(".tmp")).map(|n| format!("sync/{n}")));
            }
            for rel in mine {
                if let Ok(d) = std::fs::read(out.join(&rel)) {
                    // (las marcas vacías están a medio escribir)
                    if (!rel.starts_with("sync/") || !d.is_empty()) && sent.get(&rel) != Some(&d) && via.put(&rel, &d) {
                        sent.insert(rel, d);
                    }
                }
            }
            if let Some(remote) = via.list("") {
                for (rel, len) in remote {
                    if sent.contains_key(&rel) {
                        continue;
                    }
                    let Some(p) = cross_path(&out, &rel) else { continue };
                    if std::fs::metadata(&p).map_or(true, |m| m.len() as usize != len) {
                        if let Some(d) = via.get(&rel) {
                            write(&p, &d);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

struct CrossLink {
    addr: String,
    key: String,
    relay: Option<Relay>,
}

impl CrossLink {
    fn ask(&self, head: &str, body: &[u8]) -> Option<Vec<u8>> {
        use std::io::{BufRead, BufReader, Read, Write};
        let addr: std::net::SocketAddr = self.addr.parse().ok()?;
        let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        s.write_all(format!("{} {head}\n", self.key).as_bytes()).ok()?;
        s.write_all(body).ok()?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).ok()?;
        let n: i64 = line.trim().parse().ok()?;
        if n < 0 {
            return None;
        }
        let mut d = vec![0u8; n as usize];
        r.read_exact(&mut d).ok()?;
        Some(d)
    }
    fn get(&self, rel: &str) -> Option<Vec<u8>> {
        match &self.relay {
            Some(r) => r.get(rel),
            None => self.ask(&format!("GET {rel}"), &[]),
        }
    }
    fn put(&self, rel: &str, data: &[u8]) -> bool {
        match &self.relay {
            Some(r) => r.put(rel, data),
            None => self.ask(&format!("PUT {rel} {}", data.len()), data).is_some(),
        }
    }
    fn list(&self, rel: &str) -> Vec<String> {
        match &self.relay {
            Some(r) => r.list(rel).unwrap_or_default().into_iter().map(|(n, _)| n).collect(),
            None => self.ask(&format!("LIST {rel}"), &[]).map(|d| String::from_utf8_lossy(&d).lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default(),
        }
    }
    fn put_file(&self, rel: &str, path: &Path) -> bool {
        std::fs::read(path).is_ok_and(|d| self.put(rel, &d))
    }
    /// Una vuelta: trae lo del PC2 y manda las marcas nuevas de aquí.
    fn sync(&self, out: &Path) -> bool {
        let mut any = false;
        for rel in CROSS_PULL {
            if let Some(d) = self.get(rel) {
                any = true;
                let p = out.join(rel);
                if std::fs::read(&p).ok().as_deref() != Some(&d[..]) {
                    let _ = std::fs::create_dir_all(p.parent().unwrap_or(out));
                    let tmp = p.with_extension("cruzada.tmp");
                    if std::fs::write(&tmp, &d).is_ok() {
                        let _ = std::fs::rename(&tmp, &p);
                    }
                }
            }
        }
        let remote = self.list("sync");
        let _ = std::fs::create_dir_all(out.join("sync"));
        // (con su contenido: alguna lleva datos, como «codigo»)
        for n in remote.iter().filter(|n| !n.ends_with(".tmp")) {
            if !out.join("sync").join(n).exists() {
                if let Some(d) = self.get(&format!("sync/{n}")) {
                    let tmp = out.join("sync").join(format!("{n}.cruzada.tmp"));
                    if std::fs::write(&tmp, &d).is_ok() {
                        let _ = std::fs::rename(&tmp, out.join("sync").join(n));
                    }
                }
            }
        }
        if let Ok(rd) = std::fs::read_dir(out.join("sync")) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                // (vacía = a medio escribir: en la siguiente vuelta)
                if !remote.contains(&n) && !n.ends_with(".tmp") && e.metadata().is_ok_and(|m| m.len() > 0) {
                    self.put_file(&format!("sync/{n}"), &e.path());
                }
            }
        }
        any
    }
}

/// PC2 de la prueba cruzada: la autoprueba de siempre, pero el pc1a viene del PC1 de verdad.
pub fn cross_pc2(out: &Path, game_exe: &Path, key: &str) -> Result<bool> {
    run_with(out, game_exe, Some(key))
}

/// PC1 de la prueba cruzada.
pub fn cross_pc1(out: &Path, ip: &str, key: &str) -> Result<bool> {
    let out = &std::path::absolute(out)?;
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out)?;
    // «internet»: por el buzón del servidor (la clave lleva «CAJA.CLAVE»); si no, IP del PC2 en casa
    let relay = if ip == "internet" { Some(relay_of(key).context("falta la clave del buzón")?) } else { None };
    let addr = if relay.is_some() { "el buzón del servidor".to_string() } else { format!("{ip}:{CROSS_PORT}") };
    let link = Arc::new(CrossLink { addr, key: key.into(), relay });
    info!("prueba cruzada PC1: esperando al PC2 en {}", link.addr);
    // hasta que el PC2 tenga su cuenta lista (como en la autoprueba normal)
    let ready = wait_for(Duration::from_secs(240), || (link.sync(out) && out.join("id.txt").exists() && out.join("pc2").join("info.json").exists()).then_some(()));
    if ready.is_none() {
        let step = Step { role: "pc1a".into(), step: if link.relay.is_some() { "PC1: llegar al PC2 por internet (buzón)".into() } else { "PC1: llegar al PC2 por la red local".into() }, ok: false, detail: format!("sin respuesta de {}", link.addr), secs: 0.0 };
        warn!("prueba cruzada PC1: el PC2 no responde");
        let _ = link.put("pc1a/resultado.json", &serde_json::to_vec_pretty(&[step])?);
        let _ = link.put("sync/pc1a-terminado", b"1");
        let _ = link.put("sync/pc1-fin", b"1");
        return Ok(false);
    }
    // espejo continuo mientras dure el pc1a
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mirror = {
        let (link, out, stop) = (link.clone(), out.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                link.sync(&out);
                std::thread::sleep(Duration::from_millis(300));
            }
        })
    };
    let exe = std::env::current_exe()?;
    let mut c = Command::new(&exe);
    c.arg("--prueba-cliente").arg(out).arg("pc1a");
    isolate(&mut c, &out.join("pc1a"), "prueba-pc1a.log");
    if portable() {
        info!("prueba cruzada PC1: con el cliente portátil (el de Mac)");
        let _ = std::fs::write(out.join("sync").join("pc1-mac"), "1");
    }
    let mut child = c.spawn().context("no se pudo abrir el pc1a")?;
    let done = wait_for(Duration::from_secs(if turn_only() { 960 } else if std::env::var_os("PUENTE_PRUEBA_RECONEXIONES").is_some() || std::env::var_os("PUENTE_PRUEBA_LATIDO").is_some() { 660 } else { 420 }), || child.try_wait().ok().flatten());
    if done.is_none() {
        let _ = child.kill();
    }
    std::thread::sleep(Duration::from_secs(1));
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = mirror.join();
    link.sync(out);
    // resultado, registros, capturas y diagnóstico del PC1 → carpeta del PC2 (van al informe)
    let mut res: Vec<Step> = std::fs::read(out.join("pc1a").join("resultado.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    if done.is_none() {
        res.push(Step { role: "pc1a".into(), step: "terminar a tiempo".into(), ok: false, detail: "más de 7 min: se corta".into(), secs: 420.0 });
    }
    let _ = std::fs::write(out.join("pc1a").join("resultado.json"), serde_json::to_vec_pretty(&res)?);
    link.put_file("pc1a/resultado.json", &out.join("pc1a").join("resultado.json"));
    if let Some(dir) = exe.parent() {
        link.put_file("prueba-pc1a.log", &dir.join("prueba-pc1a.log"));
        if let Ok(rd) = std::fs::read_dir(dir) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with("fallo-") || ((n.starts_with("esq-") || n.starts_with("adiv-")) && n.ends_with(".png")) || n.starts_with("film") || n == "red.csv" {
                    link.put_file(&format!("pc1-{n}"), &e.path());
                }
            }
        }
    }
    for f in ["captura.png", "clip.mp4"] {
        link.put_file(&format!("pc1-{f}"), &out.join(f));
    }
    let _ = link.put("diagnostico-pc1.txt", crate::win::diag::run().as_bytes());
    link.put("sync/pc1-fin", b"1");
    for exe in ["juego-prueba.exe"] {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill").args(["/F", "/T", "/IM", exe]).creation_flags(0x0800_0000).output();
    }
    Ok(res.iter().all(|s| s.ok) && !res.is_empty())
}

/// Ventanas del sistema que se quedan delante en el PC de pruebas (p. ej. «Cuenta de Microsoft»)
/// y tapan el juego: se minimizan (no se cierran). Devuelve cuántas.
fn minimize_popups() -> usize {
    use windows::Win32::{
        Foundation::{HWND, LPARAM},
        UI::WindowsAndMessaging::{EnumWindows, InternalGetWindowText, IsWindowVisible, SW_MINIMIZE, ShowWindow},
    };
    use windows::core::BOOL;
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let n = &mut *(lp.0 as *mut usize);
            if IsWindowVisible(hwnd).as_bool() {
                let mut buf = [0u16; 256];
                let len = InternalGetWindowText(hwnd, &mut buf).max(0) as usize;
                let t = String::from_utf16_lossy(&buf[..len]).to_lowercase();
                if t == "cuenta de microsoft" || t == "microsoft account" {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                    *n += 1;
                }
            }
            BOOL(1)
        }
    }
    let mut n = 0usize;
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut n as *mut usize as isize));
    }
    // (la que está en primer plano, aunque no salga en la lista —ventanas de UWP—)
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, PostMessageW, WM_SYSCOMMAND, SC_MINIMIZE};
        let fg = GetForegroundWindow();
        let mut buf = [0u16; 256];
        let len = InternalGetWindowText(fg, &mut buf).max(0) as usize;
        let t = String::from_utf16_lossy(&buf[..len]).to_lowercase();
        if t == "cuenta de microsoft" || t == "microsoft account" {
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, Some(&mut pid));
            let shown = ShowWindow(fg, SW_MINIMIZE).as_bool();
            let posted = PostMessageW(Some(fg), WM_SYSCOMMAND, windows::Win32::Foundation::WPARAM(SC_MINIMIZE as usize), LPARAM(0)).is_ok();
            static LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                info!("autoprueba PC2: «{t}» en primer plano (proceso {pid}): minimizar {shown}, mensaje {posted}");
            }
            n += 1;
        }
    }
    n
}
