//! Pantalla virtual en el PC2 (driver Virtual Display Driver, MIT, firmado): durante la sesión se
//! crea una pantalla "invisible" con la resolución y los Hz exactos del PC1 y se pone como
//! PRINCIPAL, así los juegos se abren en ella y el PC2 puede tener sus monitores apagados.
//! Solo se usa si el PC1 la pide (Ctrl+Alt+Mayús+V). Los cambios son TEMPORALES (no se guardan en
//! Windows): al terminar, al cerrar Puente o al reiniciar el PC2, todo vuelve a como estaba.
//!
//! - Instalación (una vez, con permiso de administrador): `puente --instalar-pantalla`.
//! - Control (sin administrador): ajustes en %ProgramData%\Puente\vdd\vdd_settings.xml + orden
//!   RELOAD_DRIVER por la tubería del driver, y SetDisplayConfig (CCD) para la disposición.

use crate::pantallas::{self, End, Plan, Real, Saved};
use anyhow::{Context, Result, bail};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};
use tracing::{info, warn};
use windows::{
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, Display::*},
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID, POINTL},
        Graphics::Gdi::*,
        UI::{Shell::{IsUserAnAdmin, ShellExecuteW}, WindowsAndMessaging::SW_HIDE},
    },
    core::{HSTRING, PCWSTR, w},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const HWID: &str = "Root\\MttVDD";
const PIPE: &str = r"\\.\pipe\MTTVirtualDisplayPipe";

static DLL: &[u8] = include_bytes!("../../drivers/vdd/MttVDD.dll");
static INF: &[u8] = include_bytes!("../../drivers/vdd/MttVDD.inf");
static CAT: &[u8] = include_bytes!("../../drivers/vdd/mttvdd.cat");

fn base_dir() -> PathBuf {
    std::env::var_os("PROGRAMDATA").map(PathBuf::from).unwrap_or_else(|| r"C:\ProgramData".into()).join("Puente").join("vdd")
}

/// Lo apuntado mientras está puesta. Junto al driver, donde pueden leerlo y cambiarlo los dos que la
/// usan: el agente del servicio (SYSTEM) y el Puente del usuario.
fn saved_layout_file() -> PathBuf {
    base_dir().join("pantallas_guardadas.json")
}

/// Donde se apuntaba antes (cada usuario, el suyo).
fn old_layout_file() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into()).join("Puente").join("pantallas_guardadas.json")
}

fn wide_str(w: &[u16]) -> String {
    String::from_utf16_lossy(w).trim_end_matches('\0').to_string()
}

/// Una salida de pantalla de Windows (\\.\DISPLAYn).
struct Display {
    name: String,
    attached: bool,
    primary: bool,
    is_virtual: bool,
}

fn displays() -> Vec<Display> {
    let mut out = Vec::new();
    for i in 0.. {
        let mut d = DISPLAY_DEVICEW { cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
        if !unsafe { EnumDisplayDevicesW(PCWSTR::null(), i, &mut d, 0) }.as_bool() {
            break;
        }
        let id = wide_str(&d.DeviceID);
        let desc = wide_str(&d.DeviceString);
        out.push(Display {
            name: wide_str(&d.DeviceName),
            attached: d.StateFlags.0 & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP.0 != 0,
            primary: d.StateFlags.0 & DISPLAY_DEVICE_PRIMARY_DEVICE.0 != 0,
            is_virtual: id.to_ascii_lowercase().contains("mttvdd") || desc.contains("Virtual Display Driver"),
        });
    }
    out
}

/// ¿Está el driver instalado y funcionando?
pub fn present() -> bool {
    displays().iter().any(|d| d.is_virtual)
}

// ---------------------------------------------------------------- instalación (administrador)

fn settings_xml(width: u32, height: u32, fps: u32, gpu: &str) -> String {
    let mut res = vec![(width, height), (1920, 1080), (2560, 1440), (1280, 720), (3840, 2160), (1600, 900)];
    res.dedup();
    let mut hz = vec![fps, 60, 120, 144];
    hz.sort();
    hz.dedup();
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut x = String::from("<?xml version='1.0' encoding='utf-8'?>\n<!-- Generado por Puente: no editar a mano -->\n<vdd_settings>\n");
    x += "  <monitors><count>1</count></monitors>\n";
    x += &format!("  <gpu><friendlyname>{}</friendlyname></gpu>\n  <global>\n", esc(if gpu.is_empty() { "default" } else { gpu }));
    for h in &hz {
        x += &format!("    <g_refresh_rate>{h}</g_refresh_rate>\n");
    }
    x += "  </global>\n  <resolutions>\n";
    for (w, h) in res {
        x += &format!("    <resolution><width>{w}</width><height>{h}</height><refresh_rate>{fps}</refresh_rate></resolution>\n");
    }
    x += "  </resolutions>\n  <options>\n    <CustomEdid>false</CustomEdid>\n    <PreventSpoof>false</PreventSpoof>\n";
    x += "    <EdidCeaOverride>false</EdidCeaOverride>\n    <HardwareCursor>true</HardwareCursor>\n    <SDR10bit>false</SDR10bit>\n";
    x += "    <HDRPlus>false</HDRPlus>\n    <logging>false</logging>\n    <debuglogging>false</debuglogging>\n  </options>\n</vdd_settings>\n";
    x
}

fn run(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).creation_flags(CREATE_NO_WINDOW).output().map(|o| o.status.success()).unwrap_or(false)
}

/// Instala el driver (necesita administrador). Lo llama `puente --instalar-pantalla`.
pub fn install() -> Result<()> {
    let base = base_dir();
    let drv = base.join("driver");
    std::fs::create_dir_all(&drv)?;
    std::fs::write(drv.join("MttVDD.dll"), DLL)?;
    std::fs::write(drv.join("MttVDD.inf"), INF)?;
    std::fs::write(drv.join("MttVDD.cat"), CAT)?;
    let settings = base.join("vdd_settings.xml");
    if !settings.exists() {
        std::fs::write(&settings, settings_xml(1920, 1080, 60, ""))?;
    }
    // El driver lee sus ajustes de la carpeta indicada aquí; Puente (sin administrador) debe poder
    // cambiarlos → permiso de modificación para los usuarios en esa carpeta.
    let base_s = base.display().to_string();
    run("reg", &["add", r"HKLM\SOFTWARE\MikeTheTech\VirtualDisplayDriver", "/v", "VDDPATH", "/t", "REG_SZ", "/d", &base_s, "/f"]);
    run("icacls", &[&base_s, "/grant", "*S-1-5-32-545:(OI)(CI)M", "/T", "/Q"]);

    let inf = drv.join("MttVDD.inf").display().to_string();
    let exists = Command::new("pnputil")
        .args(["/enum-devices", "/class", "Display", "/ids"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("root\\mttvdd"))
        .unwrap_or(false);
    unsafe {
        if !exists {
            // Dispositivo "raíz" (no hay hardware que lo detecte): lo que hace devcon install.
            let set = SetupDiCreateDeviceInfoList(Some(&GUID_DEVCLASS_DISPLAY), None).context("SetupDiCreateDeviceInfoList")?;
            let mut dev = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            let r = (|| -> Result<()> {
                SetupDiCreateDeviceInfoW(set, w!("Display"), &GUID_DEVCLASS_DISPLAY, PCWSTR::null(), None, DICD_GENERATE_ID, Some(&mut dev))
                    .context("SetupDiCreateDeviceInfo")?;
                let hwid: Vec<u8> = HWID.encode_utf16().chain([0, 0]).flat_map(|c| c.to_le_bytes()).collect();
                SetupDiSetDeviceRegistryPropertyW(set, &mut dev, SPDRP_HARDWAREID, Some(&hwid)).context("hardware id")?;
                SetupDiCallClassInstaller(DIF_REGISTERDEVICE, set, Some(&dev)).context("DIF_REGISTERDEVICE")?;
                Ok(())
            })();
            let _ = SetupDiDestroyDeviceInfoList(set);
            r?;
        }
        let mut reboot = windows::core::BOOL(0);
        UpdateDriverForPlugAndPlayDevicesW(None, &HSTRING::from(HWID), &HSTRING::from(inf.as_str()), INSTALLFLAG_FORCE, Some(&mut reboot))
            .context("instalar el driver (¿aceptaste el aviso de Windows?)")?;
    }
    // Recién instalada, Windows la enciende como pantalla extra (o como principal si recuerda una
    // configuración antigua): se apaga y se guarda así. Solo se enciende durante las sesiones.
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(10) {
        if virtual_active() {
            std::thread::sleep(Duration::from_millis(500));
            deactivate_virtual("", true, false);
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

/// Si falta el driver, pide permiso de administrador y lo instala (una vez). No bloquea.
pub fn ensure_in_background() {
    std::thread::spawn(|| {
        if present() {
            return;
        }
        if unsafe { IsUserAnAdmin() }.as_bool() {
            match install() {
                Ok(()) => info!("pantalla virtual instalada"),
                Err(e) => warn!("no se pudo instalar la pantalla virtual: {e:#}"),
            }
            return;
        }
        let Ok(exe) = std::env::current_exe() else { return };
        println!("  Bridge;Gate va a instalar su pantalla virtual (para jugar con los monitores del PC2 apagados).");
        println!("  Windows pedirá permiso y preguntará si instalas el driver de «SignPath Foundation»: acepta.");
        let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), w!("--instalar-pantalla"), None, SW_HIDE) };
        if r.0 as isize <= 32 {
            warn!("pantalla virtual: permiso denegado (se usarán los monitores físicos)");
            return;
        }
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(120) {
            std::thread::sleep(Duration::from_secs(2));
            if present() {
                info!("pantalla virtual instalada");
                println!("  Pantalla virtual lista.");
                return;
            }
        }
        warn!("la pantalla virtual no apareció (¿se canceló el aviso del driver?)");
    });
}

// ---------------------------------------------------------------- uso durante la sesión

// Disposición con la API moderna (CCD, SetDisplayConfig):
// - Durante la sesión los cambios se aplican SIN guardarlos en Windows: si el PC se reinicia o
//   Puente se cierra de golpe, al reiniciar vuelve la configuración de siempre.
// - Al terminar (o al arrancar el host, si quedó algo puesto) se apaga la salida virtual, se
//   devuelven los monitores a su sitio y ESO sí se guarda, para que Windows recuerde que la
//   pantalla virtual va apagada aunque el driver siga instalado.

const MODE_IDX_INVALID: u32 = 0xffff_ffff;
const PATH_ACTIVE: u32 = 0x1;

#[derive(Clone)]
struct Layout {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
}

fn query(flags: QUERY_DISPLAY_CONFIG_FLAGS) -> Option<Layout> {
    unsafe {
        for _ in 0..3 {
            let (mut np, mut nm) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(flags, &mut np, &mut nm) != ERROR_SUCCESS {
                return None;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
            let r = QueryDisplayConfig(flags, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), None);
            if r == ERROR_SUCCESS {
                paths.truncate(np as usize);
                modes.truncate(nm as usize);
                return Some(Layout { paths, modes });
            }
            if r != ERROR_INSUFFICIENT_BUFFER {
                return None;
            }
        }
        None
    }
}

fn source_name(adapter: LUID, id: u32) -> Option<String> {
    let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
    src.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
    src.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
    src.header.adapterId = adapter;
    src.header.id = id;
    (unsafe { DisplayConfigGetDeviceInfo(&mut src.header) } == 0).then(|| wide_str(&src.viewGdiDeviceName))
}

fn same(a: LUID, b: LUID) -> bool {
    a.LowPart == b.LowPart && a.HighPart == b.HighPart
}

fn src_idx(p: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    unsafe { p.sourceInfo.Anonymous.modeInfoIdx }
}

fn tgt_idx(p: &DISPLAYCONFIG_PATH_INFO) -> u32 {
    unsafe { p.targetInfo.Anonymous.modeInfoIdx }
}

/// Copia solo los modos que usan `paths` (reindexados): SetDisplayConfig no admite sobrantes.
fn compact(paths: &[DISPLAYCONFIG_PATH_INFO], modes: &[DISPLAYCONFIG_MODE_INFO]) -> Layout {
    let mut out = Layout { paths: Vec::new(), modes: Vec::new() };
    let mut map = std::collections::HashMap::new();
    let mut take = |i: u32, out: &mut Layout| -> u32 {
        if i == MODE_IDX_INVALID || i as usize >= modes.len() {
            return MODE_IDX_INVALID;
        }
        *map.entry(i).or_insert_with(|| {
            out.modes.push(modes[i as usize]);
            (out.modes.len() - 1) as u32
        })
    };
    for p in paths {
        let mut q = *p;
        q.sourceInfo.Anonymous.modeInfoIdx = take(src_idx(p), &mut out);
        q.targetInfo.Anonymous.modeInfoIdx = take(tgt_idx(p), &mut out);
        out.paths.push(q);
    }
    out
}

fn set(l: &Layout, save: bool) -> i32 {
    let mut flags = SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES;
    if save {
        flags |= SDC_SAVE_TO_DATABASE;
    }
    unsafe { SetDisplayConfig(Some(&l.paths), Some(&l.modes), flags) }
}

fn virtual_name() -> Option<String> {
    displays().into_iter().find(|d| d.is_virtual).map(|d| d.name)
}

/// GPU (LUID) de la pantalla virtual.
fn virtual_adapter(vname: &str) -> Option<LUID> {
    let all = query(QDC_ALL_PATHS)?;
    all.paths.iter().find(|p| source_name(p.sourceInfo.adapterId, p.sourceInfo.id).is_some_and(|n| n.eq_ignore_ascii_case(vname))).map(|p| p.sourceInfo.adapterId)
}

fn source_pos(l: &Layout, p: &DISPLAYCONFIG_PATH_INFO) -> Option<(i32, i32)> {
    let m = l.modes.get(src_idx(p) as usize)?;
    (m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE).then(|| unsafe { (m.Anonymous.sourceMode.position.x, m.Anonymous.sourceMode.position.y) })
}

/// ¿Está la pantalla virtual encendida (en el escritorio)?
fn virtual_active() -> bool {
    displays().iter().any(|d| d.is_virtual && d.attached)
}

/// Las salidas físicas de este PC y las que están en el escritorio (con sus modos).
fn real_outputs(vluid: Option<LUID>) -> Option<(Real, Vec<DISPLAYCONFIG_PATH_INFO>, Layout)> {
    let is_virtual = |p: &DISPLAYCONFIG_PATH_INFO| vluid.is_some_and(|v| same(p.sourceInfo.adapterId, v));
    let connected = |p: &DISPLAYCONFIG_PATH_INFO| p.targetInfo.targetAvailable.as_bool();
    let cur = match query(QDC_ONLY_ACTIVE_PATHS) {
        Some(l) => l,
        // (un fallo al preguntar no es que no haya monitores: se daría por buena la virtual sola)
        None if displays().iter().any(|d| d.attached && !d.is_virtual) => return None,
        None => Layout { paths: Vec::new(), modes: Vec::new() },
    };
    let phys: Vec<DISPLAYCONFIG_PATH_INFO> = cur.paths.iter().filter(|p| !is_virtual(p)).copied().collect();
    let all = query(QDC_ALL_PATHS)?;
    // (cada monitor sale una vez por cada salida de la tarjeta por la que podría ir)
    let on = |p: &DISPLAYCONFIG_PATH_INFO| phys.iter().any(|q| same(q.targetInfo.adapterId, p.targetInfo.adapterId) && q.targetInfo.id == p.targetInfo.id);
    let mut idle: Vec<(u32, i32, u32)> = all.paths.iter().filter(|p| !is_virtual(p) && connected(p) && !on(p)).map(|p| (p.targetInfo.adapterId.LowPart, p.targetInfo.adapterId.HighPart, p.targetInfo.id)).collect();
    idle.sort();
    idle.dedup();
    let r = Real { active: phys.len(), connected: phys.iter().filter(|p| connected(p)).count(), idle: idle.len() };
    Some((r, phys, cur))
}

/// Apaga la salida virtual y pone de principal `primary` (o el monitor físico más a la izquierda),
/// moviendo los demás con él. `save`: que Windows lo recuerde. Si no hay otra pantalla que dejar, la
/// virtual se queda (`headless`: se encendió ya sin monitores).
fn deactivate_virtual(primary: &str, save: bool, headless: bool) -> bool {
    let vluid = virtual_name().and_then(|n| virtual_adapter(&n));
    let Some((mut real, mut phys, mut cur)) = real_outputs(vluid) else { return false };
    if pantallas::at_end(real, headless) == End::WakeReal {
        info!("pantallas: hay un monitor conectado sin encender; se enciende antes de quitar la virtual");
        let r = unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_TOPOLOGY_EXTEND) };
        std::thread::sleep(Duration::from_millis(500));
        match real_outputs(vluid) {
            Some(x) => (real, phys, cur) = x,
            None => return false,
        }
        if real.connected == 0 {
            warn!("pantallas: Windows no ha encendido el monitor ({r}); se deja la pantalla virtual");
            return false;
        }
    }
    if pantallas::at_end(real, headless) != End::TurnOff {
        info!("pantallas: no hay ningún monitor; se deja encendida la pantalla virtual hasta que aparezca uno");
        return false;
    }
    let mut l = compact(&phys, &cur.modes);
    let mons: Vec<(String, (i32, i32))> = l.paths.iter().filter_map(|p| Some((source_name(p.sourceInfo.adapterId, p.sourceInfo.id).unwrap_or_default(), source_pos(&l, p)?))).collect();
    if let Some((ox, oy)) = pantallas::origin(&mons, primary) {
        for m in l.modes.iter_mut().filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            unsafe {
                m.Anonymous.sourceMode.position.x -= ox;
                m.Anonymous.sourceMode.position.y -= oy;
            }
        }
    }
    let r = set(&l, save);
    if r != 0 {
        warn!("pantallas: Windows no aceptó restaurar los monitores ({r})");
        // Último recurso: la configuración que Windows tiene guardada.
        let r2 = unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT) };
        return r2 == 0 && !virtual_active();
    }
    true
}

fn read_saved() -> Option<Saved> {
    [saved_layout_file(), old_layout_file()].iter().find_map(|f| serde_json::from_slice(&std::fs::read(f).ok()?).ok())
}

fn write_saved(s: &Saved) -> std::io::Result<()> {
    let data = serde_json::to_vec(s)?;
    if let Err(e) = std::fs::write(saved_layout_file(), &data) {
        // (carpeta sin permiso: donde siempre, que al menos lo lea este usuario)
        warn!("pantallas: no se puede apuntar en {}: {e}", saved_layout_file().display());
        let f = old_layout_file();
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(f, &data)?;
    }
    Ok(())
}

fn forget_saved() {
    let _ = std::fs::remove_file(saved_layout_file());
    let _ = std::fs::remove_file(old_layout_file());
}

/// ¿Sigue vivo ese proceso de Puente? (en la lista de procesos: la ve también quien no puede abrirlo)
fn puente_alive(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
    };
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        let mut found = false;
        while ok && !found {
            found = e.th32ProcessID == pid && wide_str(&e.szExeFile).split('\0').next().is_some_and(|n| n.eq_ignore_ascii_case("puente.exe"));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Quién la usa en este proceso (sesiones, o un juego con esa opción). Se tiene cogido mientras se
/// cambian las pantallas: dos cambios a la vez se pisarían.
struct Uses {
    count: usize,
    name: String,
    primary: String,
    headless: bool,
}

static USES: Mutex<Uses> = Mutex::new(Uses { count: 0, name: String::new(), primary: String::new(), headless: false });

/// ¿La usa alguien en este proceso, o se está poniendo o quitando?
pub fn busy() -> bool {
    USES.try_lock().map_or(true, |u| u.count > 0)
}

/// Deja las pantallas normales si quedó la virtual puesta (cierre inesperado, versión antigua…).
/// Seguro llamarlo siempre: si no hay nada que arreglar, no toca nada.
pub fn restore_pending() {
    // (se llama al cerrarse el programa: si otro hilo está con las pantallas, se le espera un poco, no más)
    let t = Instant::now();
    let _uses = loop {
        match USES.try_lock() {
            Ok(g) => break Some(g),
            Err(_) if t.elapsed() > Duration::from_secs(2) => break None,
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let saved = read_saved();
    if saved.as_ref().is_some_and(|s| pantallas::of_other(s, std::process::id(), puente_alive)) {
        info!("pantallas: la virtual la tiene puesta otro proceso de Puente; se repasa cuando acabe");
        return;
    }
    restore(saved);
}

fn restore(saved: Option<Saved>) {
    if virtual_active() {
        let s = saved.clone().unwrap_or_default();
        // (sin nada apuntado y sin monitores, la ha encendido Windows por ser la única que hay)
        let headless = s.headless || s.primary.is_empty();
        info!("pantallas: la pantalla virtual seguía encendida; se apaga y se restauran los monitores");
        if deactivate_virtual(&s.primary, true, headless) {
            forget_saved();
        } else if saved.is_some_and(|s| s.owner != 0) {
            let _ = write_saved(&Saved { owner: 0, ..s });
        }
    } else if saved.is_some() {
        forget_saved();
    }
}

/// Repasa cada pocos segundos lo que haya quedado puesto: el agente cerrado a la fuerza al
/// desbloquear, o una sesión sin monitores cuando vuelve a haber uno. Sin nada apuntado no hace nada.
pub fn watch() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // (si Windows no lo acepta, no se insiste: cada intento puede hacer parpadear las pantallas)
        let mut fails = 0;
        let _ = std::thread::Builder::new().name("pantallas".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_secs(5));
            if !saved_layout_file().exists() && !old_layout_file().exists() {
                fails = 0;
                continue;
            }
            if fails >= 3 {
                continue;
            }
            let Ok(uses) = USES.try_lock() else { continue };
            let saved = read_saved();
            if !pantallas::left_behind(saved.as_ref(), uses.count, std::process::id(), puente_alive) {
                continue;
            }
            // (sin monitores todavía: nada que hacer, y sin repetirlo en el registro)
            let headless = saved.as_ref().is_some_and(|s| s.headless || s.primary.is_empty());
            if virtual_active() && real_outputs(virtual_name().and_then(|n| virtual_adapter(&n))).is_none_or(|(r, ..)| pantallas::at_end(r, headless) == End::Leave) {
                continue;
            }
            restore(saved);
            if virtual_active() {
                fails += 1;
            }
        });
    });
}

/// Pantalla virtual activa; al soltarla se restauran las pantallas.
pub struct VirtualDisplay {
    pub name: String,
}

impl VirtualDisplay {
    pub fn start(width: u32, height: u32, fps: u32, gpu: &str) -> Result<Self> {
        if !present() {
            bail!("la pantalla virtual no está instalada");
        }
        let mut uses = USES.lock().unwrap();
        // Ya la usa otra sesión, o un juego: la misma, como esté (con otra resolución se la cambiaría).
        if uses.count > 0 && virtual_active() {
            uses.count += 1;
            info!("pantalla virtual {}: la comparten {} (se queda como estaba)", uses.name, uses.count);
            return Ok(Self { name: uses.name.clone() });
        }
        // 1) Resolución y Hz del PC1 disponibles en el driver (si cambian, se recarga).
        let settings = base_dir().join("vdd_settings.xml");
        let xml = settings_xml(width, height, fps, gpu);
        if std::fs::read_to_string(&settings).ok().as_deref() != Some(xml.as_str()) {
            std::fs::write(&settings, &xml).with_context(|| format!("no se puede escribir {}", settings.display()))?;
            let msg: Vec<u8> = "RELOAD_DRIVER".encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect();
            match std::fs::OpenOptions::new().write(true).open(PIPE) {
                Ok(mut p) => {
                    use std::io::Write;
                    let _ = p.write_all(&msg);
                    info!("pantalla virtual: recargando con {width}x{height} {fps} Hz");
                    std::thread::sleep(Duration::from_millis(1500));
                }
                Err(e) => warn!("pantalla virtual: no se pudo recargar ({e}); se usa la configuración anterior"),
            }
        }
        // 2) Esperar a que exista la salida virtual.
        let t = Instant::now();
        let (vname, vluid) = loop {
            if let Some(n) = virtual_name() {
                if let Some(l) = virtual_adapter(&n) {
                    break (n, l);
                }
            }
            if t.elapsed() > Duration::from_secs(8) {
                bail!("la pantalla virtual no responde");
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        // 3) Disposición actual de los monitores físicos (sin la virtual, por si ya estaba).
        let (real, phys, cur) = real_outputs(Some(vluid)).context("no se pudo leer la disposición de pantallas")?;
        if real.headless() {
            info!("pantallas: no hay ningún monitor; la virtual será la única");
        }
        let primary = displays().into_iter().find(|d| d.primary && !d.is_virtual).map(|d| d.name).unwrap_or_default();
        let saved = pantallas::to_save(read_saved(), &primary, real, std::process::id());
        write_saved(&saved)?;
        let all = query(QDC_ALL_PATHS).context("no se pudo leer las salidas de pantalla")?;
        let mut vp = *all
            .paths
            .iter()
            .find(|p| same(p.sourceInfo.adapterId, vluid) && same(p.targetInfo.adapterId, vluid) && p.targetInfo.targetAvailable.as_bool())
            .context("la salida de la pantalla virtual no está disponible")?;
        vp.flags = PATH_ACTIVE;
        // 4) Virtual = principal en (0,0); los físicos, a su derecha tal cual estaban (sin ninguno, ella
        // sola). SIN guardar.
        let mut r = -1;
        for plan in pantallas::plans(real) {
            let mut l = compact(if plan == Plan::Beside { &phys } else { &[] }, &cur.modes);
            let min_x = l.paths.iter().filter_map(|p| source_pos(&l, p)).map(|p| p.0).min().unwrap_or(0);
            let min_y = l.paths.iter().filter_map(|p| source_pos(&l, p)).map(|p| p.1).min().unwrap_or(0);
            for m in l.modes.iter_mut().filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
                unsafe {
                    m.Anonymous.sourceMode.position.x += width as i32 - min_x;
                    m.Anonymous.sourceMode.position.y -= min_y;
                }
            }
            l.modes.push(DISPLAYCONFIG_MODE_INFO {
                infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
                id: vp.sourceInfo.id,
                adapterId: vluid,
                Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
                    sourceMode: DISPLAYCONFIG_SOURCE_MODE { width, height, pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP, position: POINTL { x: 0, y: 0 } },
                },
            });
            let mut v = vp;
            v.sourceInfo.Anonymous.modeInfoIdx = (l.modes.len() - 1) as u32;
            v.targetInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;
            l.paths.insert(0, v);
            r = set(&l, false);
            if r == 0 {
                break;
            }
            warn!("pantalla virtual: Windows no acepta la disposición {plan:?} ({r})");
        }
        if r != 0 {
            restore(Some(saved));
            bail!("Windows no aceptó la pantalla virtual ({r})");
        }
        // 5) Hz exactos (cambio dinámico, tampoco se guarda).
        std::thread::sleep(Duration::from_millis(300));
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        if unsafe { EnumDisplaySettingsW(&HSTRING::from(vname.as_str()), ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool()
            && (dm.dmDisplayFrequency != fps || dm.dmPelsWidth != width || dm.dmPelsHeight != height)
        {
            dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
            dm.dmPelsWidth = width;
            dm.dmPelsHeight = height;
            dm.dmDisplayFrequency = fps;
            let r = unsafe { ChangeDisplaySettingsExW(&HSTRING::from(vname.as_str()), Some(&dm), None, CDS_TYPE(0), None) };
            if r != DISP_CHANGE_SUCCESSFUL {
                warn!("pantalla virtual: no se pudo poner {width}x{height} {fps} Hz ({})", r.0);
            }
        }
        info!("pantalla virtual {vname} activa: {width}x{height} {fps} Hz (principal, temporal)");
        *uses = Uses { count: uses.count + 1, name: vname.clone(), primary: saved.primary, headless: saved.headless };
        Ok(Self { name: vname })
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        let mut uses = USES.lock().unwrap();
        uses.count = uses.count.saturating_sub(1);
        if uses.count > 0 {
            info!("pantalla virtual {}: aún la usan {}", self.name, uses.count);
            return;
        }
        let saved = read_saved();
        if saved.as_ref().is_some_and(|s| pantallas::of_other(s, std::process::id(), puente_alive)) {
            info!("pantalla virtual {}: ahora la tiene otro proceso de Puente; no se apaga", self.name);
            return;
        }
        if deactivate_virtual(&uses.primary, true, uses.headless) {
            forget_saved();
            info!("pantalla virtual apagada; pantallas del PC2 restauradas");
        } else {
            // (sin dueño: la quita `watch` en cuanto haya un monitor, o el siguiente Puente que se abra)
            let _ = write_saved(&Saved { primary: uses.primary.clone(), owner: 0, headless: uses.headless });
            warn!("pantallas: la virtual se queda encendida; se quitará al haber un monitor (o al reiniciar el PC2)");
        }
    }
}

/// Prueba en un Windows con administrador (`puente --prueba-pantalla MODO SALIDA.txt`; driver ya
/// instalado): «normal» = dos usos a la vez y quitarla; «cuelga» = encenderla y quedarse así hasta que
/// lo maten; «repasa» = lo que hace Puente al arrancar y después.
pub fn test(mode: &str, out: &str) {
    use std::io::Write;
    let say = |t: &str| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(out) {
            let _ = writeln!(f, "{t}");
        }
    };
    let state = |when: &str| {
        let d: Vec<String> = displays().iter().filter(|d| d.attached).map(|d| format!("{}{}{}", d.name, if d.is_virtual { " virtual" } else { "" }, if d.primary { " principal" } else { "" })).collect();
        let seen: Vec<String> = super::capture::monitors().unwrap_or_default().iter().map(|m| format!("{} {}x{} en {},{}", m.name, m.width, m.height, m.desktop.left, m.desktop.top)).collect();
        let real = real_outputs(virtual_name().and_then(|n| virtual_adapter(&n))).map(|r| r.0);
        say(&format!("{when}: escritorio [{}] · captura [{}] · físicas {real:?} · apuntado {:?}", d.join(", "), seen.join(", "), read_saved()));
    };
    state("al empezar");
    if mode != "repasa" {
        let a = match VirtualDisplay::start(1280, 720, 60, "") {
            Ok(v) => v,
            Err(e) => {
                state("tras fallar");
                return say(&format!("FALLO al encenderla: {e:#}"));
            }
        };
        std::thread::sleep(Duration::from_secs(2));
        state("encendida");
        if mode == "cuelga" {
            loop {
                std::thread::sleep(Duration::from_secs(60));
            }
        }
        let b = VirtualDisplay::start(1920, 1080, 60, "");
        drop(a);
        std::thread::sleep(Duration::from_secs(1));
        state("uno de los dos ha acabado");
        drop(b);
        std::thread::sleep(Duration::from_secs(1));
        state("han acabado los dos");
    } else {
        restore_pending();
        state("repasado");
    }
    watch();
    for i in 1..=8 {
        std::thread::sleep(Duration::from_secs(5));
        state(&format!("a los {} s", i * 5));
    }
}
