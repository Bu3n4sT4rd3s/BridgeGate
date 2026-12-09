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
