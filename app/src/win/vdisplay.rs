//! Pantalla virtual en el PC2 (driver Virtual Display Driver, MIT, firmado): durante la sesión se
//! crea una pantalla "invisible" con la resolución y los Hz exactos del PC1 y se pone como
//! PRINCIPAL, así los juegos se abren en ella y el PC2 puede tener sus monitores apagados.
//! Al terminar se deja todo como estaba (también si Puente se cerró de golpe: se restaura al
//! volver a arrancar).
//!
//! - Instalación (una vez, con permiso de administrador): `puente --instalar-pantalla`.
//! - Control (sin administrador): ajustes en %ProgramData%\Puente\vdd\vdd_settings.xml + orden
//!   RELOAD_DRIVER por la tubería del driver, y la API clásica ChangeDisplaySettingsEx.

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
        Devices::DeviceAndDriverInstallation::*,
        Foundation::POINTL,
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
        println!("  Puente va a instalar su pantalla virtual (para jugar con los monitores del PC2 apagados).");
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

#[derive(Serialize, Deserialize)]
struct SavedDisplay {
    name: String,
    x: i32,
    y: i32,
    primary: bool,
}

fn current_pos(name: &str) -> Option<(i32, i32, u32, u32)> {
    let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    if !unsafe { EnumDisplaySettingsW(&HSTRING::from(name), ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() {
        return None;
    }
    let p = unsafe { dm.Anonymous1.Anonymous2.dmPosition };
    Some((p.x, p.y, dm.dmPelsWidth, dm.dmPelsHeight))
}

/// Prepara un cambio (se aplican todos juntos con `apply`).
fn stage(name: &str, pos: (i32, i32), size: Option<(u32, u32, u32)>, primary: bool) -> bool {
    let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    dm.dmFields = DM_POSITION;
    dm.Anonymous1.Anonymous2.dmPosition = POINTL { x: pos.0, y: pos.1 };
    if let Some((w, h, hz)) = size {
        dm.dmFields |= DM_PELSWIDTH | DM_PELSHEIGHT;
        dm.dmPelsWidth = w;
        dm.dmPelsHeight = h;
        if hz > 0 {
            dm.dmFields |= DM_DISPLAYFREQUENCY;
            dm.dmDisplayFrequency = hz;
        }
    }
    let mut flags = CDS_UPDATEREGISTRY | CDS_NORESET;
    if primary {
        flags |= CDS_SET_PRIMARY;
    }
    let r = unsafe { ChangeDisplaySettingsExW(&HSTRING::from(name), Some(&dm), None, flags, None) };
    if r != DISP_CHANGE_SUCCESSFUL {
        warn!("pantallas: no se pudo preparar {name} ({})", r.0);
    }
    r == DISP_CHANGE_SUCCESSFUL
}

fn apply() {
    let _ = unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
}

fn restore(saved: &[SavedDisplay]) {
    for d in displays().iter().filter(|d| d.is_virtual && d.attached) {
        stage(&d.name, (0, 0), Some((0, 0, 0)), false); // desconectar la virtual
    }
    for s in saved {
        stage(&s.name, (s.x, s.y), None, s.primary);
    }
    apply();
}

/// Si Puente se cerró con la pantalla virtual puesta, deja las pantallas como estaban.
pub fn restore_pending() {
    let f = saved_layout_file();
    let Ok(raw) = std::fs::read(&f) else { return };
    if let Ok(saved) = serde_json::from_slice::<Vec<SavedDisplay>>(&raw) {
        info!("restaurando las pantallas del PC2 tras un cierre inesperado");
        restore(&saved);
    }
    let _ = std::fs::remove_file(f);
}

/// Pantalla virtual activa; al soltarla se restauran las pantallas.
pub struct VirtualDisplay {
    pub name: String,
    saved: Vec<SavedDisplay>,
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
        let vname = loop {
            if let Some(d) = displays().into_iter().find(|d| d.is_virtual) {
                break d.name;
            }
            if t.elapsed() > Duration::from_secs(8) {
                bail!("la pantalla virtual no responde");
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        // 3) Guardar la disposición actual (por si Puente se cierra de golpe).
        let mut saved = Vec::new();
        for d in displays().iter().filter(|d| d.attached && !d.is_virtual) {
            if let Some((x, y, _, _)) = current_pos(&d.name) {
                saved.push(SavedDisplay { name: d.name.clone(), x, y, primary: d.primary });
            }
        }
        let f = saved_layout_file();
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // (si ya había una copia de un cierre inesperado, esa es la buena: no se sobrescribe)
        if !f.exists() {
            std::fs::write(&f, serde_json::to_vec(&saved)?)?;
        } else if let Ok(prev) = serde_json::from_slice::<Vec<SavedDisplay>>(&std::fs::read(&f)?) {
            saved = prev;
        }
        // 4) Virtual = principal en (0,0); los monitores físicos, a su derecha tal cual estaban.
        let min_x = saved.iter().map(|s| s.x).min().unwrap_or(0);
        let min_y = saved.iter().map(|s| s.y).min().unwrap_or(0);
        let ok = stage(&vname, (0, 0), Some((width, height, fps)), true);
        for s in &saved {
            stage(&s.name, (s.x - min_x + width as i32, s.y - min_y), None, false);
        }
        apply();
        if !ok {
            restore(&saved);
            let _ = std::fs::remove_file(&f);
            bail!("Windows no aceptó {width}x{height} {fps} Hz en la pantalla virtual");
        }
        info!("pantalla virtual {vname} activa: {width}x{height} {fps} Hz (principal)");
        Ok(Self { name: vname, saved })
    }
}

impl Drop for VirtualDisplay {
    fn drop(&mut self) {
        restore(&self.saved);
        let _ = std::fs::remove_file(saved_layout_file());
        info!("pantalla virtual desconectada; pantallas del PC2 restauradas");
    }
}
