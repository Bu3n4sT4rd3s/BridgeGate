//! Datos del equipo para la ficha de Conectar: GPU, CPU, pantalla principal (resolución · Hz) y
//! desde cuándo está encendido.

use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::core::PCWSTR;

/// Quita marcas y relleno: «NVIDIA GeForce RTX 4070» → «RTX 4070»,
/// «AMD Ryzen 7 7800X3D 8-Core Processor» → «Ryzen 7 7800X3D».
pub fn clean(s: &str) -> String {
    let mut t = s.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace("(r)", "");
    for p in ["NVIDIA GeForce ", "NVIDIA ", "AMD Radeon ", "Intel ", "AMD ", "Advanced Micro Devices, Inc. "] {
        if let Some(r) = t.strip_prefix(p) {
            t = if p == "AMD Radeon " { format!("Radeon {r}") } else { r.to_string() };
        }
    }
    if let Some(i) = t.find(" CPU @") {
        t.truncate(i);
    }
    let words: Vec<&str> = t.split_whitespace().filter(|w| !w.ends_with("-Core") && *w != "Processor" && *w != "CPU" && *w != "with" && *w != "Graphics").collect();
    words.join(" ")
}

fn gpu_cpu() -> &'static (String, String) {
    static V: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let gpu = super::capture::monitors().ok().and_then(|m| m.first().map(|m| m.gpu.clone())).unwrap_or_default();
        let cpu = super::library::reg_str(HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString").unwrap_or_default();
        (clean(&gpu), clean(&cpu))
    })
}

/// «2560×1440 · 144 Hz» de la pantalla principal.
pub fn screen() -> String {
    let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    if unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm) }.as_bool() && dm.dmPelsWidth > 0 {
        format!("{}×{} · {} Hz", dm.dmPelsWidth, dm.dmPelsHeight, dm.dmDisplayFrequency)
    } else {
        String::new()
    }
}

/// Para el estado publicado: {gpu, cpu, res, boot (encendido desde, Unix, al minuto)}.
pub fn status() -> serde_json::Value {
    let (gpu, cpu) = gpu_cpu();
    let boot = crate::store::now_secs().saturating_sub(super::wake::secs_since_power_on()) / 60 * 60;
    serde_json::json!({ "gpu": gpu, "cpu": cpu, "res": screen(), "boot": boot })
}
