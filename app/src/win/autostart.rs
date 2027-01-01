//! Arranque con Windows de Puente minimizado junto al reloj (compartiendo este PC): tarea programada "Puente" al iniciar
//! sesión, con privilegios altos (así puede manejar ventanas de administrador sin pedir UAC cada
//! vez). Crearla/borrarla necesita administrador; consultarla, no.

use std::{os::windows::process::CommandExt, process::Command};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_HIDE},
    core::{HSTRING, w},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TASK: &str = "Bridge;Gate";
/// Nombre antiguo (antes de llamarse Bridge;Gate): se sigue reconociendo y se borra al cambiarlo.
const OLD_TASK: &str = "Puente";

/// ¿Está activado?
pub fn enabled() -> bool {
    [TASK, OLD_TASK].iter().any(|t| Command::new("schtasks").args(["/Query", "/TN", t]).creation_flags(CREATE_NO_WINDOW).output().is_ok_and(|o| o.status.success()))
}

/// Una tarea creada con schtasks no arranca con batería, se para al desenchufar y dura 3 días como
/// mucho: fuera esos límites. Hace falta administrador (la propia tarea ya abre Puente con él).
pub fn lift_limits() {
    let ps = format!(
        "$t=Get-ScheduledTask -TaskName '{TASK}' -ErrorAction Stop; $s=$t.Settings; \
         if($s.DisallowStartIfOnBatteries -or $s.StopIfGoingOnBatteries -or $s.ExecutionTimeLimit -ne 'PT0S'){{ \
         $s.DisallowStartIfOnBatteries=$false; $s.StopIfGoingOnBatteries=$false; $s.ExecutionTimeLimit='PT0S'; \
         Set-ScheduledTask -InputObject $t -ErrorAction Stop | Out-Null; 'cambiada' }}"
    );
    let out = Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &ps]).creation_flags(CREATE_NO_WINDOW).output();
    match out {
        Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).contains("cambiada") => tracing::info!("arranque con Windows: sin límites de batería ni de tiempo"),
        Ok(o) if !o.status.success() => tracing::warn!("arranque con Windows: no se pudieron quitar los límites de la tarea"),
        _ => {}
    }
}

/// ¿Abre la tarea la copia de Archivos de programa?
fn opens_secure() -> bool {
    let want = super::service::secure_dir().join("puente.exe").display().to_string().to_lowercase();
    let out = Command::new("schtasks").args(["/Query", "/TN", TASK, "/XML"]).creation_flags(CREATE_NO_WINDOW).output();
    out.is_ok_and(|o| {
        let text: String = o.stdout.iter().filter(|b| **b != 0).map(|b| *b as char).collect();
        text.to_lowercase().contains(&want)
    })
}

/// Las tareas creadas por versiones anteriores, también (sin administrador no se puede, y no se pide).
pub fn check_in_background() {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
        std::thread::spawn(|| {
            if !enabled() {
                return;
            }
            // (las de antes abrían, con administrador, un programa que cualquiera del PC podía cambiar)
            if opens_secure() { lift_limits() } else { set(true); }
        });
    }
}

/// Crea o borra la tarea (proceso con administrador).
pub fn set(on: bool) -> bool {
    // (la tarea con el nombre viejo, fuera siempre)
    let _ = Command::new("schtasks").args(["/Delete", "/TN", OLD_TASK, "/F"]).creation_flags(CREATE_NO_WINDOW).output();
    let ok = if on {
        // Con privilegios altos solo se abre la copia de Archivos de programa, que únicamente puede cambiar
        // un administrador: la instalada está en una carpeta del usuario, y cualquier programa suyo
        // podía cambiarla y conseguir administrador al iniciar sesión.
        let dir = super::service::secure_dir();
        super::service::defender_exclude(&dir);
        if !super::service::in_secure_dir()
            && let Err(e) = super::service::copy_program(&dir)
        {
            tracing::warn!("arranque con Windows: no se pudo copiar el programa a {}: {e}", dir.display());
            return false;
        }
        super::firewall::fix_secure();
        let tr = format!("\"{}\" --segundo-plano", dir.join("puente.exe").display());
        Command::new("schtasks")
            .args(["/Create", "/TN", TASK, "/TR", &tr, "/SC", "ONLOGON", "/RL", "HIGHEST", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .is_ok_and(|o| o.status.success())
    } else {
        Command::new("schtasks").args(["/Delete", "/TN", TASK, "/F"]).creation_flags(CREATE_NO_WINDOW).output().is_ok_and(|o| o.status.success())
    };
    if on && ok {
        lift_limits();
        // (y el programa, del paquete firmado: la copia de arriba sale de la carpeta del usuario)
        if !super::service::in_secure_dir() {
            match crate::update::install_latest_in(&super::service::secure_dir()) {
                Ok(b) => tracing::info!("arranque con Windows: copia firmada de la compilación {b}"),
                Err(e) => tracing::warn!("arranque con Windows: se queda la copia de este programa ({e:#})"),
            }
        }
    }
    if !on && ok && !crate::store::service_enabled() && !super::service::in_secure_dir() {
        let dir = super::service::secure_dir();
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            tracing::warn!("arranque con Windows: no se pudo borrar {}: {e}", dir.display());
        }
    }
    tracing::info!("arranque con Windows {}: {}", if on { "activado" } else { "desactivado" }, if ok { "ok" } else { "falló" });
    ok
}

/// Pide administrador y cambia el arranque con Windows (espera a que termine).
pub fn request(on: bool) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let args = HSTRING::from(if on { "--autoarranque si" } else { "--autoarranque no" });
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_os_str()), &args, None, SW_HIDE) };
    if r.0 as isize <= 32 {
        return false;
    }
    // ShellExecute no espera: comprobar durante unos segundos.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if enabled() == on {
            return true;
        }
    }
    false
}
