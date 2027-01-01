//! Servicio de Windows «Puente» (SYSTEM): cuando el PC está bloqueado o nadie ha iniciado sesión,
//! abre el AGENTE (`puente --agente`) en la sesión de la consola. El agente es el host de Puente
//! corriendo como SYSTEM: puede capturar y manejar la pantalla de bloqueo / inicio de sesión.
//! Al desbloquear, el agente se cierra y vuelve a compartir el Puente normal del usuario.

use std::{
    ffi::OsString,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tracing::{info, warn};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Security::{DuplicateTokenEx, SECURITY_ATTRIBUTES, SecurityImpersonation, SetTokenInformation, TOKEN_ALL_ACCESS, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary, TokenSessionId},
        System::{
            RemoteDesktop::{WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx},
            Threading::{
                CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessAsUserW, GetCurrentProcess, OpenProcessToken, PROCESS_INFORMATION, ResetEvent, STARTUPINFOW, SetEvent,
                TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::{HSTRING, PWSTR, w},
};
use windows_service::{
    define_windows_service,
    service::{ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType},
    service_control_handler::{self, ServiceControlHandlerResult},
    service_dispatcher,
};

pub const NAME: &str = "PuenteServicio";

define_windows_service!(ffi_service_main, service_main);

/// Punto de entrada de `puente --servicio` (lo llama el administrador de servicios).
pub fn run() -> anyhow::Result<()> {
    service_dispatcher::start(NAME, ffi_service_main)?;
    Ok(())
}

fn service_main(_args: Vec<OsString>) {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let handler = move |c: ServiceControl| match c {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            s2.store(true, Ordering::SeqCst);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(status) = service_control_handler::register(NAME, handler) else { return };
    let mut st = ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: ServiceState::Running,
        controls_accepted: ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        exit_code: ServiceExitCode::Win32(0),
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    };
    let _ = status.set_service_status(st.clone());
    info!("servicio en marcha");
    // (con permisos de sistema: la regla del firewall pasa a llamarse Bridge;Gate)
    std::thread::spawn(crate::win::firewall::rename_old_rule);
    if migrate() {
        // (Windows lo vuelve a abrir en 5 s, ya desde Archivos de programa)
        std::process::exit(1);
    }
    supervise(&stop);
    st.current_state = ServiceState::Stopped;
    let _ = status.set_service_status(st);
}

/// ¿Necesita la sesión de la consola el agente? (nadie ha iniciado sesión, o está bloqueada)
/// (hay usuario, está bloqueada) de la sesión; None si no se puede saber.
fn session_state(session: u32) -> Option<(bool, bool)> {
    unsafe {
        let mut buf = PWSTR::null();
        let mut len = 0u32;
        if WTSQuerySessionInformationW(None, session, WTSSessionInfoEx, &mut buf, &mut len).is_err() || buf.is_null() {
            return None;
        }
        let info = &*(buf.0 as *const WTSINFOEXW);
        let l1 = info.Data.WTSInfoExLevel1;
        let user = String::from_utf16_lossy(&l1.UserName).trim_end_matches('\0').to_string();
        let locked = l1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK;
        WTSFreeMemory(buf.0 as *mut _);
        Some((!user.is_empty(), locked))
    }
}

fn needs_agent(session: u32) -> bool {
    session_state(session).is_none_or(|(user, locked)| !user || locked)
}

/// Sesión iniciada y desbloqueada: si el agente está abierto es solo de «vigía» (el Puente del
/// usuario está cerrado; se abre en cuanto alguien se conecta).
pub fn watch_mode() -> bool {
    let s = unsafe { WTSGetActiveConsoleSessionId() };
    s != u32::MAX && session_state(s).is_some_and(|(user, locked)| user && !locked)
}

/// ¿Hay algún Puente abierto en la sesión (sin contar el agente)?
fn user_puente_running(session: u32, skip: Option<u32>) -> bool {
    use windows::Win32::System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        RemoteDesktop::ProcessIdToSessionId,
    };
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let name = String::from_utf16_lossy(&e.szExeFile).trim_end_matches('\0').to_ascii_lowercase();
            if name == "puente.exe" && Some(e.th32ProcessID) != skip {
                let mut sid = u32::MAX;
                if ProcessIdToSessionId(e.th32ProcessID, &mut sid).is_ok() && sid == session {
                    found = true;
                    break;
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// (Agente, SYSTEM) abre el Puente del usuario en su sesión, oculto junto al reloj.
pub fn open_user_puente() -> bool {
    use windows::Win32::System::{Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock}, RemoteDesktop::WTSQueryUserToken};
    unsafe {
        let session = WTSGetActiveConsoleSessionId();
        let mut tok = HANDLE::default();
        if let Err(e) = WTSQueryUserToken(session, &mut tok) {
            warn!("no se puede abrir el Puente del usuario (sin su sesión): {e}");
            return false;
        }
        // (el Puente del usuario, el de su carpeta —lo deja escrito él—; no la copia del servicio)
        let user_exe = std::fs::read_to_string(crate::store::service_dir().join("usuario_exe.txt")).ok().map(|s| std::path::PathBuf::from(s.trim())).filter(|p| p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("puente.exe")));
        let Some(exe) = user_exe.or_else(|| std::env::current_exe().ok()) else { return false };
        let mut env: *mut std::ffi::c_void = std::ptr::null_mut();
        let _ = CreateEnvironmentBlock(&mut env, Some(tok), false);
        let mut cmd: Vec<u16> = format!("\"{}\" --segundo-plano", exe.display()).encode_utf16().chain([0]).collect();
        let mut desktop: Vec<u16> = "winsta0\\default".encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desktop.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let dir = exe.parent().map(|d| HSTRING::from(d.as_os_str())).unwrap_or_default();
        let r = CreateProcessAsUserW(Some(tok), &HSTRING::from(exe.as_os_str()), Some(PWSTR(cmd.as_mut_ptr())), None, None, false, CREATE_UNICODE_ENVIRONMENT, if env.is_null() { None } else { Some(env) }, &dir, &si, &mut pi);
        if !env.is_null() {
            let _ = DestroyEnvironmentBlock(env);
        }
        let _ = CloseHandle(tok);
        match r {
            Ok(()) => {
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
                info!("abierto el Puente del usuario (alguien se conecta y estaba cerrado)");
                true
            }
            Err(e) => {
                warn!("no se pudo abrir el Puente del usuario: {e}");
                false
            }
        }
    }
}

struct Agent {
    process: HANDLE,
    pid: u32,
    session: u32,
}

fn alive(a: &Agent) -> bool {
    unsafe { WaitForSingleObject(a.process, 0) != WAIT_OBJECT_0 }
}

/// Abre el agente como SYSTEM en la sesión indicada.
fn spawn_agent(session: u32) -> Option<Agent> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | windows::Win32::Security::TOKEN_ASSIGN_PRIMARY | windows::Win32::Security::TOKEN_ADJUST_SESSIONID | windows::Win32::Security::TOKEN_ADJUST_DEFAULT, &mut tok).ok()?;
        let mut dup = HANDLE::default();
        let r = DuplicateTokenEx(tok, TOKEN_ALL_ACCESS, None::<*const SECURITY_ATTRIBUTES>, SecurityImpersonation, TokenPrimary, &mut dup);
        let _ = CloseHandle(tok);
        r.ok()?;
        if SetTokenInformation(dup, TokenSessionId, &session as *const u32 as *const _, 4).is_err() {
            let _ = CloseHandle(dup);
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let mut cmd: Vec<u16> = format!("\"{}\" --agente", exe.display()).encode_utf16().chain([0]).collect();
        let mut desktop: Vec<u16> = "winsta0\\default".encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desktop.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let dir = exe.parent().map(|d| HSTRING::from(d.as_os_str())).unwrap_or_default();
        let ok = CreateProcessAsUserW(
            Some(dup),
            &HSTRING::from(exe.as_os_str()),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT,
            None,
            &dir,
            &si,
            &mut pi,
        );
        let _ = CloseHandle(dup);
        if let Err(e) = ok {
            warn!("no se pudo abrir el agente: {e}");
            return None;
        }
        let _ = CloseHandle(pi.hThread);
        info!("agente abierto en la sesión {session}");
        Some(Agent { process: pi.hProcess, pid: pi.dwProcessId, session })
    }
}

fn stop_agent(a: Agent, quit_event: HANDLE) {
    unsafe {
        // primero con aviso (cierra las sesiones pidiendo al PC1 que reconecte), luego a la fuerza
        let _ = SetEvent(quit_event);
        if WaitForSingleObject(a.process, 3000) != WAIT_OBJECT_0 {
            let _ = TerminateProcess(a.process, 0);
        }
        let _ = ResetEvent(quit_event);
        let _ = CloseHandle(a.process);
    }
    info!("agente cerrado");
}

fn supervise(stop: &AtomicBool) {
    // Evento para pedir al agente que se cierre (lo abre el agente por su nombre).
    let quit = unsafe { CreateEventW(None, false, false, w!("Global\\PuenteAgenteSalir")) }.unwrap_or_default();
    let mut agent: Option<Agent> = None;
    let busy = Arc::new(AtomicBool::new(false));
    self_update(busy.clone());
    let mut closed_since: Option<std::time::Instant> = None;
    let mut was_watch = false;
    let (mut fails, mut retry_at, mut spawned_at) = (0u32, std::time::Instant::now(), std::time::Instant::now());
    let exe_stamp = || std::env::current_exe().ok().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
    let started_stamp = exe_stamp();
    while !stop.load(Ordering::SeqCst) {
        // Puente se ha actualizado: salir «con error» para que Windows abra el servicio nuevo (5 s)
        // (a mitad de poner los archivos nuevos, no: se quedarían mezclados con los de antes)
        if !INSTALLING.load(Ordering::SeqCst) && exe_stamp().is_some_and(|t| Some(t) != started_stamp) {
            info!("Puente actualizado: el servicio se reinicia con la versión nueva");
            if let Some(a) = agent.take() {
                stop_agent(a, quit);
            }
            std::process::exit(1);
        }
        let session = unsafe { WTSGetActiveConsoleSessionId() };
        // Vigía: sesión iniciada pero sin Puente (lo cerraron o se cayó) → el agente atiende y,
        // si alguien se conecta, abre el Puente del usuario. (20 s de margen: actualizaciones)
        let closed = session != u32::MAX && !needs_agent(session) && !user_puente_running(session, agent.as_ref().map(|a| a.pid));
        if !closed {
            closed_since = None;
        } else if closed_since.is_none() {
            closed_since = Some(std::time::Instant::now());
        }
        let watch = closed_since.is_some_and(|t| t.elapsed() >= Duration::from_secs(20));
        if watch != was_watch {
            info!("{}", if watch { "Puente cerrado con la sesión iniciada: el agente vigila" } else { "vigía: ya hay un Puente abierto (o el PC está bloqueado)" });
            was_watch = watch;
        }
        let want = session != u32::MAX && (needs_agent(session) || watch);
        // (el evento es de reinicio automático: si se avisó sin nadie esperando se queda puesto, y
        // el agente nuevo se cerraría nada más abrirse; se limpia antes de cada arranque)
        let spawn = |s| {
            unsafe {
                let _ = ResetEvent(quit);
            }
            spawn_agent(s)
        };
        match (&agent, want) {
            (Some(a), true) if a.session == session && alive(a) => {}
            (Some(a), _) => {
                if !alive(a) {
                    // (si se cierra nada más abrirse, no reabrirlo sin parar: cada vez espera más)
                    fails = if spawned_at.elapsed() < Duration::from_secs(30) { (fails + 1).min(6) } else { 0 };
                    retry_at = std::time::Instant::now() + Duration::from_secs(5u64 << fails);
                    warn!("el agente se cerró solo (mira puente-agente.log); reintento en {} s", 5u64 << fails);
                }
                stop_agent(agent.take().unwrap(), quit);
            }
            (None, true) if std::time::Instant::now() >= retry_at => {
                agent = spawn(session);
                spawned_at = std::time::Instant::now();
            }
            (None, true) => {}
            (None, false) => {}
        }
        busy.store(agent.is_some(), Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(400));
    }
    if let Some(a) = agent.take() {
        stop_agent(a, quit);
    }
}

/// En el agente: espera la orden de cerrarse del servicio.
pub fn wait_quit_signal(on_quit: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, INFINITE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};
        let Ok(ev) = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE, false, w!("Global\\PuenteAgenteSalir")) else { return };
        // un aviso de antes de abrirse este agente (iba para el anterior) no cuenta
        let _ = ResetEvent(ev);
        if WaitForSingleObject(ev, INFINITE) == WAIT_OBJECT_0 {
            on_quit();
        }
    });
}

// ---------------------------------------------------------------- instalar (administrador)

fn sc(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    match std::process::Command::new("sc").args(args).creation_flags(0x0800_0000).output() {
        Ok(o) if o.status.success() => true,
        Ok(o) => {
            info!("sc {}: {}", args.join(" "), String::from_utf8_lossy(&o.stdout).trim());
            false
        }
        Err(e) => {
            warn!("sc {}: {e}", args.join(" "));
            false
        }
    }
}

/// Estado del servicio para mostrarlo en la ventana.
pub fn state_text() -> &'static str {
    use windows_service::{
        service::{ServiceAccess, ServiceState},
        service_manager::{ServiceManager, ServiceManagerAccess},
    };
    let Ok(m) = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT) else { return "?" };
    let Ok(s) = m.open_service(NAME, ServiceAccess::QUERY_STATUS) else { return "no instalado" };
    match s.query_status().map(|st| st.current_state) {
        Ok(ServiceState::Running) if crate::win::desktop::agent_running() => "en marcha (atendiendo la pantalla de bloqueo)",
        Ok(ServiceState::Running) => "en marcha",
        Ok(ServiceState::StartPending) => "arrancando",
        Ok(_) => "detenido",
        Err(_) => "?",
    }
}

/// Carpeta del programa para el servicio: %ProgramFiles%\BridgeGate. Solo los administradores
/// pueden escribir en ella; si el servicio (SYSTEM) arrancara el puente.exe de la carpeta del usuario,
/// cualquier programa de ese usuario podría cambiarlo y hacerse con SYSTEM.
pub fn secure_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_else(|| "C:\\Program Files".into())).join("BridgeGate")
}

pub fn in_secure_dir() -> bool {
    let norm = |p: &std::path::Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    std::env::current_exe().ok().and_then(|e| e.parent().map(norm)).is_some_and(|d| d == norm(&secure_dir()))
}

/// Copia puente.exe y sus DLL de la carpeta de este exe a `to` (lo que esté en uso se aparta a .old).
fn copy_program(to: &std::path::Path) -> std::io::Result<()> {
    let from = std::env::current_exe()?.parent().map(|p| p.to_path_buf()).ok_or_else(|| std::io::Error::other("sin carpeta"))?;
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(&from)?.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        if !(name == "puente.exe" || name.ends_with(".dll")) || !e.path().is_file() {
            continue;
        }
        let dst = to.join(e.file_name());
        let tmp = to.join(format!("{name}.nuevo"));
        std::fs::copy(e.path(), &tmp)?;
        if dst.exists() {
            let old = to.join(format!("{name}.old"));
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&dst, &old);
        }
        std::fs::rename(&tmp, &dst)?;
    }
    Ok(())
}

fn defender_exclude(dir: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let t = dir.display().to_string().replace('\'', "''");
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &format!("Add-MpPreference -ExclusionPath '{t}'")]).creation_flags(0x0800_0000).output();
}

fn valid_sid(s: &str) -> bool {
    s.starts_with("S-1-5-21-") && s.len() < 100 && s.bytes().all(|b| b.is_ascii_digit() || b == b'-' || b == b'S')
}

/// SID del usuario de este proceso (`whoami /user`).
pub fn my_sid() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let o = std::process::Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]).creation_flags(0x0800_0000).output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout);
    let sid = t.trim().rsplit(',').next()?.trim_matches('"').to_string();
    valid_sid(&sid).then_some(sid)
}

/// SID del usuario con la sesión abierta en la consola (para el servicio, que es SYSTEM).
fn console_user_sid() -> Option<String> {
    use std::os::windows::process::CommandExt;
    let ps = "$u=(Get-CimInstance Win32_ComputerSystem).UserName; if($u){([System.Security.Principal.NTAccount]$u).Translate([System.Security.Principal.SecurityIdentifier]).Value}";
    let o = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", ps]).creation_flags(0x0800_0000).output().ok()?;
    let sid = String::from_utf8_lossy(&o.stdout).trim().to_string();
    valid_sid(&sid).then_some(sid)
}

/// Permisos de la carpeta de datos del servicio: SYSTEM y administradores, y el usuario dueño (su
/// Puente deja ahí la copia de sus datos). Antes podía leerla y escribirla cualquier usuario del PC
/// (el PIN guardado, las claves de este PC…).
fn harden_data_dir(dir: &std::path::Path, owner: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let d = dir.display().to_string();
    let run = |args: &[&str]| std::process::Command::new("icacls").arg(&d).args(args).creation_flags(0x0800_0000).output().is_ok_and(|o| o.status.success());
    let owner_ace = format!("*{owner}:(OI)(CI)M");
    let ok = run(&["/inheritance:r", "/grant:r", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", &owner_ace, "/Q"]);
    // (las entradas de antes para todos: Usuarios, Usuarios autenticados, Todos)
    run(&["/remove:g", "*S-1-5-32-545", "*S-1-5-11", "*S-1-1-0", "/T", "/Q"]);
    ok
}

/// Instala (o quita) el servicio. Necesita administrador. `owner`: SID del usuario que lo pide.
pub fn set_installed(on: bool, owner: Option<&str>) -> bool {
    let dir = crate::store::service_dir();
    if on {
        let _ = std::fs::create_dir_all(&dir);
        let owner = owner.filter(|s| valid_sid(s)).map(str::to_string).or_else(my_sid);
        match &owner {
            Some(o) if harden_data_dir(&dir, o) => {
                let _ = std::fs::write(dir.join("acl2"), b"1");
            }
            _ => warn!("no se pudieron poner los permisos de la carpeta del servicio"),
        }
        sc(&["stop", NAME]);
        std::thread::sleep(Duration::from_millis(800));
        let target = secure_dir();
        if let Err(e) = copy_program(&target) {
            warn!("no se pudo copiar Bridge;Gate a {}: {e}", target.display());
            sc(&["start", NAME]); // (el que hubiera, que siga)
            return false;
        }
        // (el programa no va firmado: sin exclusión, Defender a veces lo pone en cuarentena; esta
        // carpeta solo la pueden escribir los administradores)
        defender_exclude(&target);
        let bin = format!("\"{}\" --servicio", target.join("puente.exe").display());
        sc(&["delete", NAME]);
        std::thread::sleep(Duration::from_millis(500));
        // (Windows tarda en borrar el de antes si algo lo tiene abierto, p. ej. la ventana de Servicios)
        let mut ok = false;
        for _ in 0..10 {
            ok = sc(&["create", NAME, "binPath=", &bin, "start=", "auto", "DisplayName=", "Bridge;Gate"]);
            if ok {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        if !ok {
            warn!("Windows no deja crear el servicio");
            let _ = std::fs::remove_file(dir.join("activo"));
            return false;
        }
        sc(&["description", NAME, "Permite jugar con Bridge;Gate aunque el PC esté bloqueado o sin sesión iniciada."]);
        sc(&["failure", NAME, "reset=", "86400", "actions=", "restart/5000"]);
        let _ = std::fs::write(dir.join("activo"), b"1");
        info!("instalando el servicio: {bin}");
        let started = sc(&["start", NAME]);
        info!("servicio instalado: {ok}, en marcha: {started}");
        ok
    } else {
        sc(&["stop", NAME]);
        let ok = sc(&["delete", NAME]);
        let _ = std::fs::remove_file(dir.join("activo"));
        let _ = std::fs::remove_file(dir.join("identidad.bin"));
        let _ = std::fs::remove_file(dir.join("pc1_autorizados.bin"));
        let _ = std::fs::remove_file(dir.join("pin.bin"));
        std::thread::sleep(Duration::from_millis(800));
        let _ = std::fs::remove_dir_all(secure_dir());
        info!("servicio quitado: {ok}");
        ok
    }
}

/// (Servicio, SYSTEM) Pasa las instalaciones de antes a lo seguro: permisos de la carpeta de datos
/// y el programa en Archivos de programa. Devuelve true si hay que reiniciar el servicio.
fn migrate() -> bool {
    let dir = crate::store::service_dir();
    if !dir.join("acl2").exists() {
        match console_user_sid() {
            Some(o) if harden_data_dir(&dir, &o) => {
                let _ = std::fs::write(dir.join("acl2"), b"1");
                info!("permisos de la carpeta del servicio corregidos (solo SYSTEM, administradores y su usuario)");
            }
            _ => info!("permisos de la carpeta del servicio: sin usuario en la consola, se reintenta luego"),
        }
    }
    if in_secure_dir() {
        return false;
    }
    let target = secure_dir();
    defender_exclude(&target);
    if let Err(e) = copy_program(&target) {
        warn!("no se pudo copiar el servicio a {}: {e}", target.display());
        return false;
    }
    let bin = format!("\"{}\" --servicio", target.join("puente.exe").display());
    let ok = sc(&["config", NAME, "binPath=", &bin]);
    info!("servicio movido a {}: {ok}", target.display());
    ok
}

/// Poniendo los archivos de una versión nueva.
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// (Servicio) Se actualiza solo, con el mismo paquete firmado que el Puente del usuario (nunca copia
/// el exe del usuario). Al cambiar el exe, `supervise` reinicia el servicio.
fn self_update(agent_busy: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(120));
        loop {
            if !crate::store::service_dir().join("acl2").exists() {
                migrate();
            }
            if in_secure_dir() && !agent_busy.load(Ordering::SeqCst) {
                if let Some(m) = crate::update::available() {
                    INSTALLING.store(true, Ordering::SeqCst);
                    let r = crate::update::install(&m);
                    INSTALLING.store(false, Ordering::SeqCst);
                    match r {
                        Ok(()) => info!("servicio actualizado a la compilación {}", m.build),
                        Err(e) => warn!("el servicio no se pudo actualizar: {e:#}"),
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(15 * 60));
        }
    });
}

/// Pide administrador y lo cambia (espera a que termine).
pub fn request(on: bool) -> bool {
    use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_HIDE};
    let Ok(exe) = std::env::current_exe() else { return false };
    let args = HSTRING::from(if on { format!("--servicio-instalar si {}", my_sid().unwrap_or_default()) } else { "--servicio-instalar no".to_string() });
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), &args, None, SW_HIDE) };
    if r.0 as isize <= 32 {
        return false;
    }
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(500));
        if crate::store::service_enabled() == on {
            return true;
        }
    }
    false
}
