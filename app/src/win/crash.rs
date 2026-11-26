//! (autoprueba) Si el proceso hace un acceso de memoria inválido, deja en `fallo-<pid>.txt`
//! junto al exe el módulo y la pila (módulo+desplazamiento) para poder localizarlo.

use std::io::Write;
use windows::Win32::{
    Foundation::{EXCEPTION_ACCESS_VIOLATION, HMODULE},
    System::{
        Diagnostics::Debug::{AddVectoredExceptionHandler, EXCEPTION_POINTERS, RtlCaptureStackBackTrace},
        LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW},
    },
};

fn module_of(addr: usize) -> String {
    unsafe {
        let mut m = HMODULE::default();
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, windows::core::PCWSTR(addr as *const u16), &mut m).is_err() {
            return format!("?+{addr:#x}");
        }
        let mut buf = [0u16; 260];
        let n = GetModuleFileNameW(Some(m), &mut buf) as usize;
        let name = String::from_utf16_lossy(&buf[..n]);
        let short = name.rsplit('\\').next().unwrap_or(&name).to_string();
        format!("{short}+{:#x}", addr - m.0 as usize)
    }
}

unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
    unsafe {
        let rec = &*(*info).ExceptionRecord;
        if rec.ExceptionCode == EXCEPTION_ACCESS_VIOLATION {
            let mut frames = [std::ptr::null_mut(); 48];
            let n = RtlCaptureStackBackTrace(0, &mut frames, None) as usize;
            let mut text = format!(
                "acceso inválido en {} (hilo {:?}, {} {:#x})\n",
                module_of(rec.ExceptionAddress as usize),
                std::thread::current().name().unwrap_or("?"),
                if rec.ExceptionInformation[0] == 0 { "leyendo" } else { "escribiendo" },
                rec.ExceptionInformation[1]
            );
            for f in &frames[..n] {
                text += &format!("  {}\n", module_of(*f as usize));
            }
            if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("fallo-{}.txt", std::process::id()))) {
                    let _ = f.write_all(text.as_bytes());
                }
            }
            tracing::error!("{text}");
        }
        0 // EXCEPTION_CONTINUE_SEARCH: que siga su curso
    }
}

pub fn install() {
    unsafe {
        let _ = AddVectoredExceptionHandler(1, Some(handler));
    }
}
