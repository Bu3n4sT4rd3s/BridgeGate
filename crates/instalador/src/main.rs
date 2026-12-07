//! Instalador de Bridge;Gate: descomprime el paquete que lleva dentro y llama a
//! «puente.exe --instalar», que hace la instalación de siempre (Programas, menú Inicio, escritorio,
//! desinstalar desde Windows) y abre la app.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::io::Cursor;
use std::path::Path;

static PAQUETE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/paquete.zip"));

fn main() {
    if let Err(e) = run() {
        tell(&format!("No se pudo instalar Bridge;Gate:\n\n{e}"));
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    if PAQUETE.is_empty() {
        return Err("este instalador no lleva el programa dentro (compilación de prueba).".into());
    }
    let tmp = std::env::temp_dir().join(format!("bridgegate-instalar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("carpeta temporal: {e}"))?;
    let res = extract(&tmp).and_then(|_| install(&tmp));
    let _ = std::fs::remove_dir_all(&tmp);
    res
}

fn extract(dir: &Path) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(Cursor::new(PAQUETE)).map_err(|e| format!("paquete dañado: {e}"))?;
    z.extract(dir).map_err(|e| format!("al descomprimir: {e}"))
}

fn install(dir: &Path) -> Result<(), String> {
    let exe = dir.join("puente.exe");
    if !exe.exists() {
        return Err("el paquete no trae puente.exe".into());
    }
    // (puente.exe enseña él mismo el error si algo falla: aquí solo se espera a que acabe)
    let st = std::process::Command::new(&exe).arg("--instalar").current_dir(dir).status().map_err(|e| format!("no se puede ejecutar el programa: {e}"))?;
    if !st.success() {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(windows)]
fn tell(msg: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(None, &HSTRING::from(msg), &HSTRING::from("Bridge;Gate"), MB_OK | MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn tell(msg: &str) {
    eprintln!("{msg}");
}
