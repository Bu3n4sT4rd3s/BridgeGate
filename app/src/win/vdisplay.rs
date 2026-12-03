//! Pantalla virtual en el PC2 (driver Virtual Display Driver, MIT, firmado): durante la sesión se
//! crea una pantalla "invisible" con la resolución y los Hz exactos del PC1 y se pone como
//! PRINCIPAL, así los juegos se abren en ella y el PC2 puede tener sus monitores apagados.
//! Solo se usa si el PC1 la pide (Ctrl+Alt+Mayús+V). Los cambios son TEMPORALES (no se guardan en
//! Windows): al terminar, al cerrar Puente o al reiniciar el PC2, todo vuelve a como estaba.
//!
//! - Instalación (una vez, con permiso de administrador): `puente --instalar-pantalla`.
//! - Control (sin administrador): ajustes en %ProgramData%\Puente\vdd\vdd_settings.xml + orden
//!   RELOAD_DRIVER por la tubería del driver, y SetDisplayConfig (CCD) para la disposición.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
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

fn saved_layout_file() -> PathBuf {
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
            deactivate_virtual("", true);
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

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    /// Monitor físico que era el principal (\\.\DISPLAYn).
    primary: String,
}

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

/// Apaga la salida virtual y pone de principal `primary` (o el monitor físico más a la izquierda),
/// moviendo los demás con él. `save`: que Windows lo recuerde.
fn deactivate_virtual(primary: &str, save: bool) -> bool {
    let Some(cur) = query(QDC_ONLY_ACTIVE_PATHS) else { return false };
    let vluid = virtual_name().and_then(|n| virtual_adapter(&n));
    let phys: Vec<DISPLAYCONFIG_PATH_INFO> = cur.paths.iter().filter(|p| !vluid.is_some_and(|v| same(p.sourceInfo.adapterId, v))).copied().collect();
    if phys.is_empty() {
        warn!("pantallas: no hay ningún monitor físico activo; se deja la pantalla virtual");
        return false;
    }
    let mut l = compact(&phys, &cur.modes);
    // Origen: el antiguo principal; si no se sabe, el que esté más a la izquierda (y arriba).
    let named = l.paths.iter().find(|p| source_name(p.sourceInfo.adapterId, p.sourceInfo.id).is_some_and(|n| !primary.is_empty() && n.eq_ignore_ascii_case(primary)));
    let origin = named.and_then(|p| source_pos(&l, p)).or_else(|| l.paths.iter().filter_map(|p| source_pos(&l, p)).min_by_key(|&(x, y)| (x, y)));
    if let Some((ox, oy)) = origin {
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
    serde_json::from_slice(&std::fs::read(saved_layout_file()).ok()?).ok()
}

/// Deja las pantallas normales si quedó la virtual puesta (cierre inesperado, versión antigua…).
/// Seguro llamarlo siempre: si no hay nada que arreglar, no toca nada.
pub fn restore_pending() {
    let saved = read_saved();
    if virtual_active() {
        info!("pantallas: la pantalla virtual seguía encendida; se apaga y se restauran los monitores");
        let primary = saved.as_ref().map(|s| s.primary.clone()).unwrap_or_default();
        if deactivate_virtual(&primary, true) {
            let _ = std::fs::remove_file(saved_layout_file());
        }
    } else if saved.is_some() {
        let _ = std::fs::remove_file(saved_layout_file());
    }
}

/// Pantalla virtual activa; al soltarla se restauran las pantallas.
pub struct VirtualDisplay {
    pub name: String,
    primary: String,
}

impl VirtualDisplay {
    pub fn start(width: u32, height: u32, fps: u32, gpu: &str) -> Result<Self> {
        if !present() {
            bail!("la pantalla virtual no está instalada");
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
        let cur = query(QDC_ONLY_ACTIVE_PATHS).context("no se pudo leer la disposición de pantallas")?;
        let phys: Vec<DISPLAYCONFIG_PATH_INFO> = cur.paths.iter().filter(|p| !same(p.sourceInfo.adapterId, vluid)).copied().collect();
        anyhow::ensure!(!phys.is_empty(), "no hay monitores físicos activos");
        let primary = displays().into_iter().find(|d| d.primary && !d.is_virtual).map(|d| d.name).unwrap_or_default();
        let f = saved_layout_file();
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // (si ya había una copia de un cierre inesperado, esa es la buena)
        let primary = match read_saved() {
            Some(s) if !s.primary.is_empty() => s.primary,
            _ => {
                std::fs::write(&f, serde_json::to_vec(&Saved { primary: primary.clone() })?)?;
                primary
            }
        };
        // 4) Virtual = principal en (0,0); los físicos, a su derecha tal cual estaban. SIN guardar.
        let mut l = compact(&phys, &cur.modes);
        let min_x = l.paths.iter().filter_map(|p| source_pos(&l, p)).map(|p| p.0).min().unwrap_or(0);
        let min_y = l.paths.iter().filter_map(|p| source_pos(&l, p)).map(|p| p.1).min().unwrap_or(0);
        for m in l.modes.iter_mut().filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE) {
            unsafe {
                m.Anonymous.sourceMode.position.x += width as i32 - min_x;
                m.Anonymous.sourceMode.position.y -= min_y;
            }
        }
        let all = query(QDC_ALL_PATHS).context("no se pudo leer las salidas de pantalla")?;
        let mut vp = *all
            .paths
            .iter()
            .find(|p| same(p.sourceInfo.adapterId, vluid) && same(p.targetInfo.adapterId, vluid) && p.targetInfo.targetAvailable.as_bool())
            .context("la salida de la pantalla virtual no está disponible")?;
        vp.flags = PATH_ACTIVE;
        l.modes.push(DISPLAYCONFIG_MODE_INFO {
            infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
            id: vp.sourceInfo.id,
            adapterId: vluid,
            Anonymous: DISPLAYCONFIG_MODE_INFO_0 {
                sourceMode: DISPLAYCONFIG_SOURCE_MODE { width, height, pixelFormat: DISPLAYCONFIG_PIXELFORMAT_32BPP, position: POINTL { x: 0, y: 0 } },
            },
        });
        vp.sourceInfo.Anonymous.modeInfoIdx = (l.modes.len() - 1) as u32;
        vp.targetInfo.Anonymous.modeInfoIdx = MODE_IDX_INVALID;
        l.paths.insert(0, vp);
        let r = set(&l, false);
        if r != 0 {
            let _ = std::fs::remove_file(&f);
            restore_pending();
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
        Ok(Self { name: vname, primary })
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        if deactivate_virtual(&self.primary, true) {
            let _ = std::fs::remove_file(saved_layout_file());
            info!("pantalla virtual apagada; pantallas del PC2 restauradas");
        } else {
            warn!("pantallas: no se pudieron restaurar; reiniciar el PC2 las deja como siempre");
        }
    }
}
