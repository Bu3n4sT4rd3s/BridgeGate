//! Firewall de Windows: Puente necesita recibir UDP de la red local (sobre todo cuando el otro PC
//! está detrás de otro router de la casa, p. ej. un repetidor/mesh). Si Windows lo bloquea, la
//! conexión acaba pasando por el relay de internet aunque los dos PCs estén en la misma casa.
//!
//! Al arrancar se comprueba (sin permisos especiales). Si falta el permiso o hay una regla de
//! bloqueo (las que crea Windows si en su aviso se pulsa "Cancelar"), se relanza Puente con
//! `--firewall` pidiendo permiso de administrador una vez: borra las reglas viejas de este .exe
//! y crea una que permite UDP entrante en todas las redes.

use std::os::windows::process::CommandExt;
use std::process::Command;
use tracing::{info, warn};
use windows::{
    Win32::UI::{Shell::{IsUserAnAdmin, ShellExecuteW}, WindowsAndMessaging::SW_HIDE},
    core::{HSTRING, w},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RULE_NAME: &str = "Bridge;Gate";
/// La de la copia del servicio (otro .exe): con el mismo nombre, cada uno borraba la del otro.
const SERVICE_RULE: &str = "Bridge;Gate (servicio)"; // (y la que arranca con Windows: mismo .exe)
/// Nombre antiguo de la regla (antes de llamarse Bridge;Gate).
const OLD_RULE: &str = "Puente";

fn exe() -> Option<String> {
    std::env::current_exe().ok().map(|p| p.display().to_string())
}

/// ¿Hay una regla de entrada que permita este .exe y ninguna que lo bloquee?
fn allowed(exe: &str) -> Option<bool> {
    // Los nombres de los enums (Inbound/Allow/Block/True) no se traducen: se pueden comparar.
    let script = format!(
        "Get-NetFirewallApplicationFilter -Program '{}' -ErrorAction SilentlyContinue | Get-NetFirewallRule | \
         ForEach-Object {{ \"$($_.Direction)|$($_.Action)|$($_.Enabled)\" }}",
        exe.replace('\'', "''")
    );
    let out = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let rules: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with("Inbound|") && l.ends_with("|True")).collect();
    let allow = rules.iter().any(|r| r.contains("|Allow|"));
    let block = rules.iter().any(|r| r.contains("|Block|"));
    Some(allow && !block)
}

/// Crea la regla (necesita administrador). Devuelve si ha ido bien.
pub fn fix() -> bool {
    exe().is_some_and(|e| fix_for(&e))
}

/// La regla de la copia de Archivos de programa (servicio y arranque con Windows).
pub fn fix_secure() -> bool {
    fix_for(&super::service::secure_dir().join("puente.exe").display().to_string())
}

fn fix_for(exe: &str) -> bool {
    let netsh = |args: &[&str]| {
        Command::new("netsh").args(args).creation_flags(CREATE_NO_WINDOW).output().map(|o| o.status.success()).unwrap_or(false)
    };
    let program = format!("program={exe}");
    let secure = super::service::secure_dir().display().to_string().to_lowercase();
    let name = if exe.to_lowercase().starts_with(&secure) { SERVICE_RULE } else { RULE_NAME };
    // Fuera las reglas anteriores de ESTE .exe (incluidas las de bloqueo). Las de otros, ni tocarlas.
    netsh(&["advfirewall", "firewall", "delete", "rule", "name=all", &program]);
    netsh(&[
        "advfirewall", "firewall", "add", "rule", &format!("name={name}"), "dir=in", "action=allow",
        &program, "protocol=udp", "profile=any", "enable=yes",
    ])
}

/// Quita las reglas de Puente (al desinstalar; necesita administrador).
pub fn remove() {
    for n in [RULE_NAME, SERVICE_RULE, OLD_RULE] {
        let _ = Command::new("netsh").args(["advfirewall", "firewall", "delete", "rule", &format!("name={n}")]).creation_flags(CREATE_NO_WINDOW).output();
    }
}

/// Cambia el nombre de la regla vieja «Puente» a «Bridge;Gate» (necesita administrador: lo hace el servicio).
pub fn rename_old_rule() {
    let out = Command::new("netsh").args(["advfirewall", "firewall", "set", "rule", &format!("name={OLD_RULE}"), "new", &format!("name={RULE_NAME}")]).creation_flags(CREATE_NO_WINDOW).output();
    if out.is_ok_and(|o| o.status.success()) {
        info!("firewall de Windows: regla «{OLD_RULE}» renombrada a «{RULE_NAME}»");
    }
}

/// Comprueba en segundo plano y, si hace falta, pide permiso de administrador para arreglarlo.
pub fn ensure_in_background() {
    // (en las pruebas automáticas no: el aviso de administrador tapa la pantalla y bloquea sus fotos)
    if std::env::var_os("PUENTE_PRUEBA").is_some() {
        return;
    }
    std::thread::spawn(|| {
        let Some(exe) = exe() else { return };
        match allowed(&exe) {
            Some(true) => info!("firewall de Windows: Puente tiene permiso"),
            None => warn!("firewall de Windows: no se pudo comprobar"),
            Some(false) => {
                if unsafe { IsUserAnAdmin() }.as_bool() {
                    let ok = fix();
                    info!("firewall de Windows: regla creada ({})", if ok { "bien" } else { "falló" });
                    return;
                }
                println!("  El Firewall de Windows bloquea a Bridge;Gate en tu red local: Windows te pedirá permiso para arreglarlo (solo esta vez).");
                warn!("firewall de Windows: falta el permiso; pidiendo administrador");
                let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(exe.as_str()), w!("--firewall"), None, SW_HIDE) };
                // ShellExecute devuelve > 32 si se lanzó (aunque el usuario aún pueda cancelar el aviso).
                if r.0 as isize <= 32 {
                    warn!("firewall de Windows: permiso denegado; la conexión en red local puede ir por internet");
                } else {
                    std::thread::sleep(std::time::Duration::from_secs(8));
                    if allowed(&exe) == Some(true) {
                        info!("firewall de Windows: arreglado");
                        println!("  Firewall arreglado.");
                    }
                }
            }
        }
    });
}
