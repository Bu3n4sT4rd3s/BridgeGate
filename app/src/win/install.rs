//! Instalación en este PC: copia Puente a %LOCALAPPDATA%\Programs\Puente, accesos directos
//! (menú Inicio y escritorio), entrada en "Aplicaciones instaladas" (para desinstalar) y, con un
//! único permiso de administrador, exclusión de Defender (el programa no va firmado) y regla del
//! firewall para la nueva ubicación. Las actualizaciones automáticas siguen funcionando allí.

use anyhow::{Context, Result};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
use tracing::{info, warn};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile},
        UI::{
            Shell::{IShellLinkW, ShellExecuteW, ShellLink},
            WindowsAndMessaging::SW_HIDE,
        },
    },
    core::{HSTRING, Interface, w},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Puente";

pub fn install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| ".".into()).join("Programs").join("Puente")
}

fn start_menu_link() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Start Menu\Programs\Bridge;Gate.lnk"))
}

fn desktop_link() -> Option<PathBuf> {
    // (el escritorio de verdad: con OneDrive no está en %USERPROFILE%\Desktop)
    let known = unsafe {
        windows::Win32::UI::Shell::SHGetKnownFolderPath(&windows::Win32::UI::Shell::FOLDERID_Desktop, windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG(0), None).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
            s
        })
    };
    let dir = known.filter(|s| !s.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join("Desktop")))?;
    Some(dir.join("Bridge;Gate.lnk"))
}

/// ¿Se está ejecutando desde la carpeta de instalación?
/// Los accesos directos de antes se llamaban «Puente»: se renombran a «Bridge;Gate».
pub fn migrate_links() {
    for new in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let old = new.with_file_name("Puente.lnk");
        if old.exists() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
}

pub fn running_installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .is_some_and(|d| d.to_string_lossy().eq_ignore_ascii_case(&install_dir().to_string_lossy()))
}

/// ¿Está instalado (aunque ahora se ejecute desde otra carpeta)?
pub fn installed() -> bool {
    install_dir().join("puente.exe").exists()
}

fn shortcut(link: &Path, target: &Path) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        sl.SetPath(&HSTRING::from(target.as_os_str()))?;
        if let Some(d) = target.parent() {
            sl.SetWorkingDirectory(&HSTRING::from(d.as_os_str()))?;
        }
        sl.SetDescription(w!("Bridge;Gate: juega en tu otro PC"))?;
        if let Some(d) = link.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        sl.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)?;
    }
    Ok(())
}

fn reg(args: &[&str]) -> bool {
    Command::new("reg").args(args).creation_flags(CREATE_NO_WINDOW).output().is_ok_and(|o| o.status.success())
}

/// Instala (o actualiza la instalación) y devuelve la ruta del exe instalado.
pub fn install() -> Result<PathBuf> {
    let src = std::env::current_exe()?.parent().context("carpeta del programa")?.to_path_buf();
    let dst = install_dir();
    std::fs::create_dir_all(&dst).with_context(|| format!("no se puede crear {}", dst.display()))?;
    if !running_installed() {
        for e in std::fs::read_dir(&src)?.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !p.is_file() || name.ends_with(".old") || name.ends_with(".log") {
                continue;
            }
            let to = dst.join(e.file_name());
            if std::fs::copy(&p, &to).is_err() {
                // en uso (otra copia abierta): apartarla y reintentar
                let _ = std::fs::rename(&to, dst.join(format!("{}.old", e.file_name().to_string_lossy())));
                std::fs::copy(&p, &to).with_context(|| format!("no se puede copiar {}", e.file_name().to_string_lossy()))?;
            }
        }
    }
    let exe = dst.join("puente.exe");
    if let Some(l) = start_menu_link() {
        shortcut(&l, &exe).context("acceso directo del menú Inicio")?;
    }
    if let Some(l) = desktop_link() {
        if let Err(e) = shortcut(&l, &exe) {
            warn!("acceso directo del escritorio ({}): {e:#}", l.display());
        }
    }
    let exe_s = exe.display().to_string();
    let un = format!("\"{exe_s}\" --desinstalar");
    let dst_s = dst.display().to_string();
    let ver = crate::update::version_text();
    for (name, kind, value) in [
        ("DisplayName", "REG_SZ", "Bridge;Gate"),
        ("DisplayVersion", "REG_SZ", ver.as_str()),
        ("Publisher", "REG_SZ", "Bridge;Gate"),
        ("InstallLocation", "REG_SZ", dst_s.as_str()),
        ("DisplayIcon", "REG_SZ", exe_s.as_str()),
        ("UninstallString", "REG_SZ", un.as_str()),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ] {
        reg(&["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", value, "/f"]);
    }
    // Administrador (una vez): Defender + firewall + arranque con Windows apuntando aquí.
    let autostart = super::autostart::enabled();
    let args = if autostart { "--instalar-admin si" } else { "--instalar-admin no" };
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), &HSTRING::from(args), None, SW_HIDE) };
    if r.0 as isize <= 32 {
        warn!("instalación: sin permiso de administrador (sin exclusión de Defender)");
    }
    info!("instalado en {}", dst.display());
    Ok(exe)
}

/// Parte con administrador (la lanza `install` desde el exe ya instalado).
pub fn install_admin(autostart: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let dir = exe.parent().map(|d| d.display().to_string()).unwrap_or_default();
    let ok = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Add-MpPreference -ExclusionPath '{}'", dir.replace('\'', "''"))])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|o| o.status.success());
    super::firewall::fix();
    super::pads_host::install_silent();
    if autostart {
        super::autostart::set(true); // ahora apunta a la copia instalada
    }
    ok
}

/// Desinstala: quita accesos, entrada, arranque y archivos (los datos de emparejamiento se
/// conservan salvo que el usuario diga lo contrario).
pub fn uninstall() -> Result<()> {
    if !super::tray::ask("Desinstalar Bridge;Gate", "¿Quitar Bridge;Gate de este PC?") {
        return Ok(());
    }
    let wipe_data = super::tray::ask("Desinstalar Bridge;Gate", "¿Borrar también tus datos (PCs emparejados, contraseñas recordadas)?\n\nSi dices que no, al reinstalar seguirá todo emparejado.");
    let dir = install_dir();
    // Administrador: arranque con Windows y exclusión de Defender.
    if let Ok(exe) = std::env::current_exe() {
        let _ = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), w!("--desinstalar-admin"), None, SW_HIDE) };
    }
    for l in [start_menu_link(), desktop_link()].into_iter().flatten() {
        let _ = std::fs::remove_file(l);
    }
    reg(&["delete", UNINSTALL_KEY, "/f"]);
    if wipe_data {
        for k in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(p) = std::env::var_os(k) {
                let _ = std::fs::remove_dir_all(PathBuf::from(p).join("Puente"));
            }
        }
    }
    // Este exe está en uso: lo borra un cmd aparte cuando Puente se cierre.
    let cmd = format!("ping -n 6 127.0.0.1 > nul & rmdir /s /q \"{}\"", dir.display());
    let _ = Command::new("cmd").raw_arg(format!("/c {cmd}")).creation_flags(CREATE_NO_WINDOW).spawn();
    super::tray::tell("Bridge;Gate", "Bridge;Gate se ha desinstalado.");
    Ok(())
}

pub fn uninstall_admin() {
    super::autostart::set(false);
    super::firewall::remove();
    if crate::store::service_enabled() {
        super::service::set_installed(false, None);
    }
    let dirs = [install_dir(), super::service::secure_dir()].map(|d| format!("'{}'", d.display().to_string().replace('\'', "''"))).join(",");
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("Remove-MpPreference -ExclusionPath {dirs}")])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}
