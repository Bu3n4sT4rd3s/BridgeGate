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

/// Las tareas creadas por versiones anteriores, también (sin administrador no se puede, y no se pide).
pub fn check_in_background() {
    if unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool() {
        std::thread::spawn(|| {
            if enabled() {
                lift_limits();
            }
        });
    }
}

/// Crea o borra la tarea (proceso con administrador).
pub fn set(on: bool) -> bool {
    // (la tarea con el nombre viejo, fuera siempre)
    let _ = Command::new("schtasks").args(["/Delete", "/TN", OLD_TASK, "/F"]).creation_flags(CREATE_NO_WINDOW).output();
    let ok = if on {
        let Ok(exe) = std::env::current_exe() else { return false };
        let tr = format!("\"{}\" --segundo-plano", exe.display());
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
