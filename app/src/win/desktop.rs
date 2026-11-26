//! Escritorio de entrada de Windows: el normal ("Default") o el seguro ("Winlogon": pantalla de
//! bloqueo, inicio de sesión, avisos de administrador). El agente del servicio (SYSTEM) se pasa al
//! que esté activo para capturarlo y manejarlo.

use windows::Win32::{
    Foundation::{GENERIC_ALL, HANDLE},
    System::StationsAndDesktops::{CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, SetThreadDesktop, UOI_NAME},
};

/// ¿Es este proceso el agente del servicio?
pub fn is_agent() -> bool {
    std::env::var_os("PUENTE_AGENTE").is_some()
}

/// Nombre del escritorio que recibe la entrada ahora (None si no se puede abrir: p. ej. un
/// usuario normal con la pantalla bloqueada).
pub fn input_desktop_name() -> Option<String> {
    unsafe {
        let d = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS).ok()?;
        let mut buf = [0u16; 64];
        let mut need = 0u32;
        let r = GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(buf.as_mut_ptr() as *mut _), (buf.len() * 2) as u32, Some(&mut need));
        let _ = CloseDesktop(d);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf).trim_end_matches('\0').to_string())
    }
}

/// ¿Está la pantalla bloqueada / en el escritorio seguro (visto desde la sesión del usuario)?
pub fn secure_desktop_active() -> bool {
    !input_desktop_name().is_some_and(|n| n.eq_ignore_ascii_case("Default"))
}

/// Pasa este hilo al escritorio de entrada actual (solo funciona como SYSTEM y si el hilo no
/// tiene ventanas). Devuelve true si cambió.
pub fn attach_input_desktop() -> bool {
    thread_local! {
        static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    let Some(name) = input_desktop_name() else { return false };
    if LAST.with(|l| *l.borrow() == name) {
        return false;
    }
    unsafe {
        let Ok(d) = OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, windows::Win32::System::StationsAndDesktops::DESKTOP_ACCESS_FLAGS(GENERIC_ALL.0)) else { return false };
        if SetThreadDesktop(d).is_ok() {
            tracing::info!("agente: hilo en el escritorio «{name}»");
            LAST.with(|l| *l.borrow_mut() = name);
            true
        } else {
            let _ = CloseDesktop(d);
            false
        }
    }
}

/// ¿Está bloqueada la sesión de la consola (o sin nadie)? (vale desde cualquier proceso)
pub fn session_locked() -> bool {
    use windows::{
        Win32::System::RemoteDesktop::{WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSGetActiveConsoleSessionId, WTSINFOEXW, WTSQuerySessionInformationW, WTSSessionInfoEx},
        core::PWSTR,
    };
    unsafe {
        let session = WTSGetActiveConsoleSessionId();
        let mut buf = PWSTR::null();
        let mut len = 0u32;
        if session == u32::MAX || WTSQuerySessionInformationW(None, session, WTSSessionInfoEx, &mut buf, &mut len).is_err() || buf.is_null() {
            return false;
        }
        let l1 = (*(buf.0 as *const WTSINFOEXW)).Data.WTSInfoExLevel1;
        let user_empty = l1.UserName[0] == 0;
        let locked = l1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK;
        WTSFreeMemory(buf.0 as *mut _);
        user_empty || locked
    }
}

const AGENT_MUTEX: windows::core::PCWSTR = windows::core::w!("Global\\PuenteAgenteActivo");

/// En el agente: anuncia que está atendiendo (el Puente del usuario le cede el sitio solo
/// mientras esto exista; si el servicio falla, el Puente normal sigue atendiendo).
pub fn announce_agent() {
    unsafe {
        if let Ok(h) = windows::Win32::System::Threading::CreateMutexW(None, false, AGENT_MUTEX) {
            std::mem::forget(h); // vive lo que viva el proceso
        }
    }
}

/// ¿Hay un agente del servicio atendiendo ahora?
pub fn agent_running() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError},
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, AGENT_MUTEX) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            // (existe pero es de SYSTEM: sin permiso para abrirlo, pero está)
            Err(_) => GetLastError() == ERROR_ACCESS_DENIED,
        }
    }
}
