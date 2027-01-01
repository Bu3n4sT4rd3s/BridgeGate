//! Actualizaciones automáticas.
//!
//! Cómo llega una versión nueva:
//!   1. GitHub compila cada cambio y FIRMA el paquete (Ed25519; la clave privada solo está en los
//!      secretos de GitHub, ni en el repositorio ni en el servidor).
//!   2. El servidor propio la publica en `https://SERVIDOR/v1/actualizacion/` (certificado fijado).
//!   3. Puente, al arrancar (y el host cada rato mientras nadie está jugando), mira `ultima.txt`;
//!      si hay una compilación más nueva la descarga, comprueba firma y SHA-256, sustituye sus
//!      archivos y se vuelve a abrir solo con las mismas opciones.
//!
//! Aunque alguien tomara el servidor, no podría colar un programa: sin la firma no se instala.
//!
//! `ultima.txt` = línea 1: `{"build":N,"sha256":"…","size":N}` · línea 2: firma (hex) de la línea 1.
//!
//! Mac: lo mismo en `/v1/actualizacion/mac/` (`ultima.txt` + `puente-mac-N.zip` con Puente.app);
//! se sustituye la app entera y se vuelve a abrir.

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tracing::{info, warn};

/// Número de compilación de GitHub (0 = compilado a mano: nunca se actualiza solo).
pub const BUILD: u32 = match option_env!("PUENTE_BUILD") {
    Some(s) => parse_u32(s),
    None => 0,
};

/// Clave pública con la que se firman las actualizaciones.
const UPDATE_PUBLIC_KEY: &str = "ec6be78cfbc206a71bfb676bc214e768eae3188709438403dd27ce8c375c916f";

const BASE: &str = "/v1/actualizacion";
/// Puesto en el proceso relanzado tras actualizar: no volver a comprobar (evita bucles).
const ENV_UPDATED: &str = "PUENTE_RECIEN_ACTUALIZADO";
/// Este proceso lo ha abierto la versión anterior al actualizarse: puede que aún se esté cerrando. (La
/// variable se quita al arrancar; mirándola después, la ventana nueva creía que ya había otra abierta,
/// se cerraba, y el PC se quedaba sin Bridge;Gate.)
pub static JUST_UPDATED: AtomicBool = AtomicBool::new(false);

/// El host pide comprobar ya (p. ej. un PC1 llegó con una versión más nueva).
pub static CHECK_NOW: AtomicBool = AtomicBool::new(false);
/// Versión que se ha rechazado al abrir (0 = ninguna).
static DECLINED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Versión que no se pudo poner porque el sistema no deja sustituir la app (Mac: fuera de
/// Aplicaciones o sin permiso de «Gestión de apps»). La ventana lo enseña en «Avisos».
static BLOCKED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// La versión nueva que no se ha podido instalar (0 = ninguna).
pub fn blocked() -> u32 {
    BLOCKED.load(Ordering::Relaxed)
}

/// Mac: la app no está en /Applications (desde el Escritorio o Descargas no se deja sustituir).
pub fn outside_applications() -> bool {
    #[cfg(target_os = "macos")]
    return app_bundle().is_some_and(|a| !a.starts_with("/Applications"));
    #[cfg(not(target_os = "macos"))]
    false
}

/// Tras un fallo al instalar: en el Mac, si es de permisos, se avisa en la ventana y no se
/// vuelve a ofrecer esa versión hasta reabrir (si no, el «HAY VERSIÓN NUEVA» saldría cada 3 min).
fn failed(m: &Manifest, e: &anyhow::Error) {
    let _ = (m, e);
    #[cfg(target_os = "macos")]
    if e.chain().any(|c| c.downcast_ref::<std::io::Error>().is_some_and(|io| matches!(io.raw_os_error(), Some(1) | Some(13)))) {
        BLOCKED.store(m.build, Ordering::Relaxed);
        DECLINED.store(m.build, Ordering::Relaxed);
    }
}

const fn parse_u32(s: &str) -> u32 {
    let b = s.as_bytes();
    let mut i = 0;
    let mut n: u32 = 0;
    while i < b.len() {
        if b[i] >= b'0' && b[i] <= b'9' {
            n = n * 10 + (b[i] - b'0') as u32;
        }
        i += 1;
    }
    n
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Manifest {
    pub build: u32,
    pub sha256: String,
    pub size: u64,
}

pub fn version_text() -> String {
    if BUILD == 0 { format!("v{} (compilación local)", env!("CARGO_PKG_VERSION")) } else { format!("v{}.{BUILD}", env!("CARGO_PKG_VERSION")) }
}

fn disabled() -> bool {
    BUILD == 0 || std::env::args().any(|a| a == "--sin-actualizar") || exe_dir().is_some_and(|d| d.join("no-actualizar.txt").exists()) || cannot_write()
}

/// La copia de Archivos de programa abierta sin administrador: no puede cambiarse a sí misma.
fn cannot_write() -> bool {
    #[cfg(windows)]
    return crate::win::service::in_secure_dir() && !unsafe { windows::Win32::UI::Shell::IsUserAnAdmin() }.as_bool();
    #[cfg(not(windows))]
    false
}

/// Número de la compilación que hay en una carpeta (se escribe al acabar de ponerla).
#[cfg(windows)]
const BUILD_FILE: &str = "compilacion.txt";

#[cfg(windows)]
pub fn build_in(dir: &Path) -> Option<u32> {
    std::fs::read_to_string(dir.join(BUILD_FILE)).ok()?.trim().parse().ok()
}

/// Solo un proceso de este PC cambia los archivos a la vez: la copia de Archivos de programa la usan
/// el servicio y el arranque con Windows, y los dos se actualizan solos.
#[cfg(windows)]
struct InstallLock(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl InstallLock {
    const NAME: windows::core::PCWSTR = windows::core::w!("Global\\PuenteActualizando");

    fn take() -> Option<Self> {
        use windows::Win32::{Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW};
        unsafe {
            let h = CreateMutexW(None, false, Self::NAME).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

#[cfg(windows)]
impl Drop for InstallLock {
    fn drop(&mut self) {
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// ¿Está algún proceso poniendo los archivos de una versión nueva?
#[cfg(windows)]
pub fn installing() -> bool {
    use windows::Win32::{Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND}, System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE}};
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, InstallLock::NAME) } {
        Ok(h) => {
            let _ = unsafe { CloseHandle(h) };
            true
        }
        // (existe, pero es de otro usuario: también cuenta)
        Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
    }
}

/// Pone en `dir` la última versión publicada, con su firma comprobada.
#[cfg(windows)]
pub fn install_latest_in(dir: &Path) -> Result<u32> {
    let m = fetch_manifest()?;
    anyhow::ensure!(m.build >= BUILD, "la publicada ({}) es anterior a esta", m.build);
    install_into(dir, &m, &|| true)?;
    Ok(m.build)
}

/// Esta copia es más vieja que la de Archivos de programa (la que arranca con Windows, que se
/// actualiza por su cuenta): se pone igual que ella, sin bajar nada ni preguntar.
#[cfg(windows)]
fn catch_up() -> Result<bool> {
    let from = crate::win::service::secure_dir();
    if BUILD == 0 || disabled() || crate::win::service::in_secure_dir() || build_in(&from).is_none_or(|b| b <= BUILD) || installing() {
        return Ok(false);
    }
    let dir = exe_dir().context("carpeta del programa")?;
    let staging = dir.join(".actualizacion");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let mut files = Vec::new();
    for e in std::fs::read_dir(&from)?.flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if e.path().is_file() && (n.ends_with(".exe") || n.ends_with(".dll")) {
            std::fs::copy(e.path(), staging.join(e.file_name()))?;
            files.push(e.file_name());
        }
    }
    anyhow::ensure!(files.iter().any(|n| n.eq_ignore_ascii_case("puente.exe")), "sin puente.exe");
    let mut moved = Vec::new();
    let r = swap_files(&dir, &staging, &files, &mut moved);
    if r.is_err() {
        undo_swap(&moved);
    }
    let _ = std::fs::remove_dir_all(&staging);
    r.map(|_| true)
}

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

// ---------- HTTP mínimo sobre el TLS fijado ----------

/// GET al servidor propio; escribe el cuerpo en `out` (como mucho `max` bytes).
fn http_get(path: &str, out: &mut dyn Write, max: u64, mut progress: impl FnMut(u64, u64)) -> Result<u64> {
    use crate::signal_client::{SIGNAL_ADDR, SIGNAL_CERT_SHA256, tls_stream};
    let mut s = tls_stream(SIGNAL_ADDR, SIGNAL_CERT_SHA256, Duration::from_secs(20))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {SIGNAL_ADDR}\r\nConnection: close\r\nUser-Agent: puente\r\n\r\n")?;
    s.flush()?;
    // Cabeceras
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut b)? == 0 {
            bail!("respuesta cortada");
        }
        head.push(b[0]);
        anyhow::ensure!(head.len() < 16 * 1024, "cabeceras demasiado largas");
    }
    let head = String::from_utf8_lossy(&head);
    let status = head.split_whitespace().nth(1).unwrap_or("");
    if status == "404" {
        bail!("no publicado");
    }
    anyhow::ensure!(status == "200", "el servidor respondió {status}");
    let len: Option<u64> = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())?
    });
    anyhow::ensure!(!head.to_ascii_lowercase().contains("transfer-encoding: chunked"), "respuesta en trozos no soportada");
    let total = len.unwrap_or(0);
    anyhow::ensure!(total <= max, "archivo demasiado grande");
    let mut got = 0u64;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            // rustls: el servidor cerró sin close_notify al acabar → vale si ya está todo
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && len.is_some_and(|l| got >= l) => break,
            Err(e) => return Err(e.into()),
        };
        got += n as u64;
        anyhow::ensure!(got <= max, "archivo demasiado grande");
        out.write_all(&buf[..n])?;
        progress(got, total);
        if len.is_some_and(|l| got >= l) {
            break;
        }
    }
    if let Some(l) = len {
        anyhow::ensure!(got == l, "descarga incompleta ({got} de {l} bytes)");
    }
    Ok(got)
}

fn public_key() -> Result<VerifyingKey> {
    let b = data_encoding::HEXLOWER_PERMISSIVE.decode(UPDATE_PUBLIC_KEY.as_bytes())?;
    Ok(VerifyingKey::from_bytes(&b.try_into().map_err(|_| anyhow::anyhow!("clave pública inválida"))?)?)
}

/// Un archivo publicado junto a las actualizaciones (p. ej. el catálogo de carátulas).
pub fn get_file(rel: &str, out: &mut Vec<u8>, max: u64) -> Result<u64> {
    http_get(&format!("{BASE}/{rel}"), out, max, |_, _| {})
}

/// Carpeta de las actualizaciones de este sistema en el servidor.
fn base() -> String {
    if cfg!(target_os = "macos") { format!("{BASE}/mac") } else { BASE.to_string() }
}

/// Lee y verifica `ultima.txt`.
fn fetch_manifest() -> Result<Manifest> {
    let mut body = Vec::new();
    http_get(&format!("{}/ultima.txt", base()), &mut body, 4096, |_, _| {})?;
    let text = String::from_utf8(body).context("ultima.txt no es texto")?;
    let mut lines = text.lines();
    let (Some(json), Some(sig)) = (lines.next(), lines.next()) else { bail!("ultima.txt mal formado") };
    let sig = data_encoding::HEXLOWER_PERMISSIVE.decode(sig.trim().as_bytes()).context("firma ilegible")?;
    let sig = Signature::from_slice(&sig).context("firma inválida")?;
    public_key()?.verify(json.as_bytes(), &sig).context("la FIRMA de la actualización no es válida: se ignora")?;
    Ok(serde_json::from_str(json)?)
}

/// ¿Hay una versión más nueva? (None si no, o si no se puede saber).
pub fn available() -> Option<Manifest> {
    // (se publican para Windows y Mac; Linux se instala a mano)
    if disabled() || !(cfg!(windows) || cfg!(target_os = "macos")) {
        return None;
    }
    match fetch_manifest() {
        Ok(m) if m.build > BUILD => Some(m),
        Ok(_) => None,
        Err(e) => {
            info!("actualizaciones: no se pudo comprobar ({e:#})");
            None
        }
    }
}

/// Descarga y comprueba el paquete de `m` (tamaño y SHA-256 firmados).
fn download(m: &Manifest, name: &str) -> Result<Vec<u8>> {
    let mut zip_bytes = Vec::with_capacity(m.size as usize);
    let mut last_pct = u64::MAX;
    http_get(&format!("{}/{name}", base()), &mut zip_bytes, m.size, |got, total| {
        let total = if total == 0 { m.size } else { total };
        let pct = got * 100 / total.max(1);
        if pct / 10 != last_pct / 10 {
            last_pct = pct;
            print!("\r  Descargando la actualización… {pct:>3} %");
            let _ = std::io::stdout().flush();
        }
    })?;
    println!();
    anyhow::ensure!(zip_bytes.len() as u64 == m.size, "tamaño inesperado");
    let got = data_encoding::HEXLOWER.encode(&Sha256::digest(&zip_bytes));
    anyhow::ensure!(got.eq_ignore_ascii_case(&m.sha256), "el paquete descargado no coincide con la firma");
    Ok(zip_bytes)
}

/// Descarga, verifica e instala `m`.
pub fn install(m: &Manifest) -> Result<()> {
    #[cfg(target_os = "macos")]
    return install_mac(m);
    #[cfg(not(target_os = "macos"))]
    install_windows(m, &|| true)
}

/// Windows: junto al exe; los archivos en uso se renombran a `.old`.
#[cfg(not(target_os = "macos"))]
fn install_windows(m: &Manifest, ready: &dyn Fn() -> bool) -> Result<()> {
    let dir = exe_dir().context("carpeta del programa")?;
    // (ya la ha puesto el servicio, que usa esta misma carpeta: solo falta volver a abrir)
    #[cfg(windows)]
    if build_in(&dir) == Some(m.build) && !installing() {
        anyhow::ensure!(ready(), "{BUSY_NOW}");
        return Ok(());
    }
    install_into(&dir, m, ready)
}

#[cfg(not(target_os = "macos"))]
fn install_into(dir: &Path, m: &Manifest, ready: &dyn Fn() -> bool) -> Result<()> {
    let zip_bytes = download(m, &format!("puente-{}.zip", m.build))?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).context("paquete dañado")?;
    // Primero se extrae todo a una carpeta temporal (si algo falla, no se toca nada).
    let staging = dir.join(".actualizacion");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).context("no se puede escribir en la carpeta de Bridge;Gate")?;
    let mut files = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        // Solo nombres planos y seguros (nada de rutas).
        let Some(name) = f.enclosed_name().and_then(|p| p.file_name().map(|n| n.to_owned())) else { continue };
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        std::fs::write(staging.join(&name), &data)?;
        files.push(name);
    }
    anyhow::ensure!(files.iter().any(|n| n.eq_ignore_ascii_case("puente.exe")), "el paquete no trae puente.exe");
    // (bajar tarda: si mientras tanto ha empezado una partida, para otra vez)
    anyhow::ensure!(ready(), "{BUSY_NOW}");
    #[cfg(windows)]
    let _lock = InstallLock::take().context("otro proceso ya está poniendo una versión")?;
    // Sustituir: lo que está en uso (el exe, las DLL) se puede renombrar aunque no borrar. Si algo
    // falla a mitad, se deja todo como estaba (si no, podía quedarse sin puente.exe).
    let mut moved: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let r = swap_files(dir, &staging, &files, &mut moved);
    if let Err(e) = r {
        undo_swap(&moved);
        let _ = std::fs::remove_dir_all(&staging);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&staging);
    #[cfg(windows)]
    let _ = std::fs::write(dir.join(BUILD_FILE), m.build.to_string());
    info!("actualizado a la compilación {}", m.build);
    Ok(())
}

/// Hay una partida: la versión nueva espera.
const BUSY_NOW: &str = "hay una partida en marcha";

/// (un antivirus puede tener cogido el archivo un momento)
#[cfg(not(target_os = "macos"))]
fn rename_retry(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
    let mut r = std::fs::rename(a, b);
    for _ in 0..10 {
        if r.is_ok() || !a.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        r = std::fs::rename(a, b);
    }
    r
}

/// Deja cada archivo como estaba antes de [`swap_files`].
#[cfg(not(target_os = "macos"))]
fn undo_swap(moved: &[(PathBuf, Option<PathBuf>)]) {
    for (dst, old) in moved.iter().rev() {
        let _ = std::fs::remove_file(dst);
        if let Some(old) = old
            && let Err(e) = rename_retry(old, dst)
        {
            warn!("actualización: no se pudo devolver {} a su sitio: {e}", dst.display());
        }
    }
}

/// Pone cada archivo nuevo en su sitio; en `moved`, lo ya hecho: (sitio, adónde fue el anterior).
#[cfg(not(target_os = "macos"))]
fn swap_files(dir: &std::path::Path, staging: &std::path::Path, files: &[std::ffi::OsString], moved: &mut Vec<(PathBuf, Option<PathBuf>)>) -> Result<()> {
    for name in files {
        let dst = dir.join(name);
        let mut prev = None;
        if dst.exists() {
            // (si un .old anterior sigue en uso por otro Puente abierto, se usa otro nombre)
            let mut old = dir.join(format!("{}.old", name.to_string_lossy()));
            let _ = std::fs::remove_file(&old);
            let mut k = 1;
            while old.exists() && k < 20 {
                old = dir.join(format!("{}.{k}.old", name.to_string_lossy()));
                let _ = std::fs::remove_file(&old);
                k += 1;
            }
            rename_retry(&dst, &old).with_context(|| format!("no se puede sustituir {}", name.to_string_lossy()))?;
            prev = Some(old);
        }
        moved.push((dst.clone(), prev));
        rename_retry(&staging.join(name), &dst).with_context(|| format!("no se puede poner {}", name.to_string_lossy()))?;
    }
    Ok(())
}

/// Nombre de la app en el Mac (antes «Puente.app»; el zip de actualización la sigue trayendo con
/// el nombre viejo para que los Mac antiguos sepan instalarla, y se renombra al instalarla).
#[cfg(target_os = "macos")]
const MAC_APP: &str = "Bridge;Gate.app";

/// La app que contiene este programa (…/Bridge;Gate.app/Contents/MacOS/puente).
#[cfg(target_os = "macos")]
fn app_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // (si se ha renombrado Puente.app → Bridge;Gate.app con el programa abierto, la ruta vieja ya no existe)
    let exe = exe.canonicalize().ok().or_else(|| {
        let s = exe.to_string_lossy().replace("/Puente.app/", &format!("/{MAC_APP}/"));
        PathBuf::from(s).canonicalize().ok()
    })?;
    let app = exe.parent()?.parent()?.parent()?.to_path_buf();
    app.extension().is_some_and(|e| e == "app").then_some(app)
}

/// Mac: si la app aún se llama «Puente.app», pasa a llamarse «Bridge;Gate.app» (al arrancar).
#[cfg(target_os = "macos")]
fn rename_mac_app() {
    let Some(app) = app_bundle() else { return };
    if app.file_name().is_none_or(|n| n != "Puente.app") {
        return;
    }
    let Some(parent) = app.parent() else { return };
    let target = parent.join(MAC_APP);
    if target.exists() {
        return;
    }
    match std::fs::rename(&app, &target) {
        Ok(()) => info!("la app pasa a llamarse {}", target.display()),
        Err(e) => warn!("no se pudo renombrar {} → {MAC_APP}: {e}", app.display()),
    }
}

/// Mac: el zip trae Puente.app entera; se extrae al lado y se cambia por la actual (la que está
/// abierta sigue funcionando hasta que se cierra).
#[cfg(target_os = "macos")]
fn install_mac(m: &Manifest) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let app = app_bundle().context("Puente no está dentro de Puente.app: actualízalo a mano")?;
    let parent = app.parent().context("carpeta de Puente.app")?;
    let zip_bytes = download(m, &format!("puente-mac-{}.zip", m.build))?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes)).context("paquete dañado")?;
    let staging = parent.join(".puente-actualizacion");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).with_context(|| format!("no se puede escribir en {}", parent.display()))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        let Some(rel) = f.enclosed_name() else { continue };
        if !rel.starts_with("Puente.app") {
            continue;
        }
        let dst = staging.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&dst)?;
            continue;
        }
        if let Some(p) = dst.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mode = f.unix_mode().unwrap_or(0o644);
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        if mode & 0o170000 == 0o120000 {
            // enlace simbólico (dentro de la app)
            std::os::unix::fs::symlink(String::from_utf8_lossy(&data).as_ref(), &dst)?;
        } else {
            std::fs::write(&dst, &data)?;
            std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(mode & 0o7777))?;
        }
    }
    let new_app = staging.join("Puente.app");
    anyhow::ensure!(new_app.join("Contents/MacOS/puente").exists(), "el paquete no trae Puente.app");
    let old = parent.join("Puente.app.old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(&app, &old).with_context(|| format!("no se puede sustituir {}", app.display()))?;
    // (la nueva, ya con el nombre Bridge;Gate; si ese nombre lo ocupa otra cosa, el de antes)
    let dest = parent.join(MAC_APP);
    let app = if !dest.exists() { dest } else { app };
    if let Err(e) = std::fs::rename(&new_app, &app) {
        let _ = std::fs::rename(&old, &app); // (dejarlo como estaba)
        bail!("no se pudo poner la versión nueva: {e}");
    }
    let _ = std::fs::remove_dir_all(&staging);
    info!("actualizado a la compilación {} ({})", m.build, app.display());
    Ok(())
}

/// Borra los `.old` de una actualización anterior (los que ya no estén en uso).
pub fn cleanup() {
    #[cfg(target_os = "macos")]
    rename_mac_app();
    #[cfg(target_os = "macos")]
    if let Some(old) = app_bundle().and_then(|a| a.parent().map(|p| p.join("Puente.app.old"))) {
        let _ = std::fs::remove_dir_all(old);
    }
    let Some(dir) = exe_dir() else { return };
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().ends_with(".old") {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

fn relaunch() -> std::io::Result<std::process::Child> {
    // (en Mac, el exe de la app nueva está en el mismo sitio que el de la vieja)
    #[cfg(target_os = "macos")]
    let exe = app_bundle().map(|a| a.join("Contents/MacOS/puente")).map_or_else(std::env::current_exe, Ok)?;
    #[cfg(not(target_os = "macos"))]
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe).args(std::env::args_os().skip(1)).env(ENV_UPDATED, "1").spawn()
}

/// Al arrancar: si hay versión nueva, se instala y se vuelve a abrir Puente (este proceso espera
/// al nuevo y sale con su código, así la ventana sigue igual). No vuelve si se actualizó.
pub fn at_startup() {
    cleanup();
    // recién actualizado: no volver a comprobar al arrancar (las comprobaciones en segundo plano
    // siguen funcionando; antes este aviso las apagaba para siempre)
    if std::env::var_os(ENV_UPDATED).is_some() {
        unsafe { std::env::remove_var(ENV_UPDATED) };
        JUST_UPDATED.store(true, Ordering::SeqCst);
        return;
    }
    #[cfg(windows)]
    match catch_up() {
        Ok(true) => {
            info!("esta copia era más vieja que la que arranca con Windows: puesta al día");
            if relaunch().is_ok() {
                std::process::exit(0);
            }
        }
        Ok(false) => {}
        Err(e) => warn!("no se pudo poner al día esta copia: {e:#}"),
    }
    let Some(m) = available() else { return };
    // Abierto a mano (doble clic, sin opciones): primero se avisa y se pregunta. En segundo plano
    // (arranque con Windows, PC que comparte) se sigue actualizando solo, sin preguntar.
    #[cfg(windows)]
    if std::env::args().len() == 1
        && !crate::win::tray::ask(
            "Actualización disponible",
            &format!("Hay una versión nueva de Bridge;Gate (la {}; tienes la {BUILD}).\n\n¿Actualizar ahora? Tarda unos segundos y se vuelve a abrir sola.", m.build),
        )
    {
        DECLINED.store(m.build, Ordering::Relaxed);
        return;
    }
    println!("  Hay una versión nueva de Bridge;Gate (compilación {}, tienes la {BUILD}). Actualizando…", m.build);
    match install(&m) {
        Ok(()) => {
            println!("  Actualizado. Abriendo la versión nueva…\n");
            match relaunch() {
                Ok(mut child) => {
                    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(0);
                    std::process::exit(code);
                }
                Err(e) => {
                    warn!("no se pudo abrir la versión nueva ({e}); ciérralo y vuelve a abrirlo");
                    println!("  Cierra Bridge;Gate y vuelve a abrirlo para usar la versión nueva.");
                }
            }
        }
        Err(e) => {
            warn!("actualización fallida: {e:#} (se sigue con esta versión)");
            failed(&m, &e);
        }
    }
}

/// Host: comprueba cada 3 min (o en cuanto se pida) y, si nadie está jugando, se actualiza y se
/// reinicia solo. `idle()` dice si no hay sesión; `before_exit` deja todo en orden.
pub fn host_background(idle: impl Fn() -> bool + Send + 'static, before_exit: impl Fn() + Send + 'static) {
    // (una sola vez por proceso: la llaman la ventana y el host)
    static STARTED: AtomicBool = AtomicBool::new(false);
    if disabled() || STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    BG_RUNNING.store(true, Ordering::SeqCst);
    let _ = std::thread::Builder::new().name("actualizaciones".into()).spawn(move || {
        let mut waited = Duration::ZERO;
        // (tras una partida, un rato: si solo se ha cortado la red, el otro vuelve en segundos)
        let mut busy_at: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            waited += Duration::from_secs(5);
            if !idle() {
                busy_at = Some(Instant::now());
            }
            let now = CHECK_NOW.swap(false, Ordering::Relaxed);
            if !now && waited < Duration::from_secs(3 * 60) {
                continue;
            }
            waited = Duration::ZERO;
            if !idle() || busy_at.is_some_and(|t| t.elapsed() < Duration::from_secs(90)) {
                if now {
                    CHECK_NOW.store(true, Ordering::Relaxed); // en cuanto acabe la sesión
                }
                continue;
            }
            let Some(m) = available() else { continue };
            // (si al abrir dijo que no a esta versión, no se le cierra la ventana para ponerla)
            if m.build == DECLINED.load(Ordering::Relaxed) {
                continue;
            }
            // Con la ventana abierta y a la vista, primero se avisa («HAY VERSIÓN NUEVA») y se
            // espera; escondida junto al reloj (o el agente del servicio), se actualiza sin más.
            if std::env::var_os("PUENTE_AGENTE").is_none() && ui_visible() && !wait_offer(&m, &idle) {
                continue;
            }
            println!("\n  Hay una versión nueva de Bridge;Gate (compilación {}). Actualizando…", m.build);
            #[cfg(target_os = "macos")]
            let r = install(&m);
            #[cfg(not(target_os = "macos"))]
            let r = install_windows(&m, &idle);
            if let Err(e) = r {
                if e.to_string() == BUSY_NOW {
                    info!("actualización: {BUSY_NOW}; se deja para después");
                    CHECK_NOW.store(true, Ordering::Relaxed);
                    continue;
                }
                warn!("actualización fallida: {e:#}");
                failed(&m, &e);
                continue;
            }
            before_exit();
            // El agente del servicio no se relanza solo: lo vuelve a abrir el servicio (que también
            // se reinicia con la versión nueva) y solo si el PC está bloqueado. Si se relanzaba él,
            // quedaba un agente huérfano con el PC desbloqueado peleando con el Puente normal
            // («otro Puente se ha registrado con esta misma identidad»).
            if std::env::var_os("PUENTE_AGENTE").is_some() {
                std::process::exit(0);
            }
            match relaunch() {
                Ok(_) => {
                    println!("  Actualizado: se abre la versión nueva en esta misma ventana.\n");
                    std::process::exit(0);
                }
                Err(e) => warn!("no se pudo abrir la versión nueva ({e}); reinicia Puente"),
            }
        }
    });
}

// ---------- Aviso «HAY VERSIÓN NUEVA» (ventana abierta) ----------

/// Versión nueva ofrecida en la ventana (aviso pequeño abajo a la derecha).
#[derive(Clone)]
pub struct Offer {
    pub build: u32,
    /// Desde cuándo se ofrece (a los [`OFFER_WAIT`] sin respuesta se instala).
    pub since: Instant,
    /// Notas de las versiones nuevas (vacío si no se pudieron bajar).
    pub notes: Vec<crate::notas::Version>,
    /// «LUEGO»: escondido hasta que se cierre la ventana o pase 1 h.
    pub later: Option<Instant>,
}

/// Tiempo sin respuesta tras el que se instala sola.
pub const OFFER_WAIT: Duration = Duration::from_secs(5 * 60);
/// Tras «LUEGO», se vuelve a ofrecer pasado este rato.
const OFFER_AGAIN: Duration = Duration::from_secs(60 * 60);

static OFFER: std::sync::Mutex<Option<Offer>> = std::sync::Mutex::new(None);
/// «ACTUALIZAR YA» pulsado.
static OFFER_NOW: AtomicBool = AtomicBool::new(false);
/// Se están leyendo sus notas (no se instala sola mientras tanto).
pub static OFFER_VIEWING: AtomicBool = AtomicBool::new(false);
/// Último fotograma de la ventana a la vista (lo pone la interfaz).
static UI_BEAT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
/// ¿Corre el hilo de las actualizaciones? (si no —muestras—, los botones solo quitan el aviso)
static BG_RUNNING: AtomicBool = AtomicBool::new(false);

/// La ventana está abierta y a la vista (llamar en cada fotograma).
pub fn ui_beat() {
    *UI_BEAT.lock().unwrap() = Some(Instant::now());
}

/// La ventana se ha pintado hace menos de `d` (abierta y no escondida junto al reloj).
pub fn ui_seen_within(d: Duration) -> bool {
    UI_BEAT.lock().unwrap().is_some_and(|t| t.elapsed() < d)
}

fn ui_visible() -> bool {
    UI_BEAT.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(5))
}

/// (compilación, desde cuándo, ¿«LUEGO»?) de la versión ofrecida.
pub fn offer_state() -> Option<(u32, Instant, bool)> {
    OFFER.lock().unwrap().as_ref().map(|o| (o.build, o.since, o.later.is_some()))
}

/// Las notas de la versión ofrecida.
pub fn offer_notes() -> Vec<crate::notas::Version> {
    OFFER.lock().unwrap().as_ref().map(|o| o.notes.clone()).unwrap_or_default()
}

/// Muestra: ofrecer una versión sin hilo de actualizaciones detrás.
pub fn offer_sample(build: u32, notes: Vec<crate::notas::Version>) {
    *OFFER.lock().unwrap() = Some(Offer { build, since: Instant::now(), notes, later: None });
}

/// «ACTUALIZAR YA».
pub fn offer_now() {
    if BG_RUNNING.load(Ordering::SeqCst) {
        OFFER_NOW.store(true, Ordering::SeqCst);
    } else {
        *OFFER.lock().unwrap() = None;
    }
}

/// «LUEGO»: al cerrar la ventana (o esconderla junto al reloj), o se vuelve a ofrecer en 1 h.
pub fn offer_later() {
    if let Some(o) = OFFER.lock().unwrap().as_mut() {
        o.later = Some(Instant::now());
    }
}

/// Notas de las versiones entre esta y `build`, del servidor (las de la nueva no están aquí).
fn fetch_notes(build: u32) -> Vec<crate::notas::Version> {
    let mut b = Vec::new();
    match get_file("notas.json", &mut b, 64 * 1024) {
        Ok(_) => crate::notas::between_in(&crate::notas::parse(&b), BUILD, build),
        Err(e) => {
            info!("actualizaciones: sin notas de la versión nueva ({e:#})");
            Vec::new()
        }
    }
}

/// Ofrece `m` en la ventana y espera. true = instalar ya (pulsado, 5 min sin respuesta, o la
/// ventana se ha cerrado o escondido); nunca durante una partida.
fn wait_offer(m: &Manifest, idle: &impl Fn() -> bool) -> bool {
    let notes = fetch_notes(m.build);
    info!("actualizaciones: se ofrece la compilación {} en la ventana ({} versiones con notas)", m.build, notes.len());
    OFFER_NOW.store(false, Ordering::SeqCst);
    *OFFER.lock().unwrap() = Some(Offer { build: m.build, since: Instant::now(), notes, later: None });
    let go = loop {
        std::thread::sleep(Duration::from_secs(1));
        let now = OFFER_NOW.swap(false, Ordering::SeqCst);
        let mut g = OFFER.lock().unwrap();
        let Some(o) = g.as_mut() else { break false };
        if !idle() {
            // (en partida no se enseña; al acabar vuelven a contar los 5 min)
            o.since = Instant::now();
            continue;
        }
        if now || !ui_visible() {
            break true;
        }
        if let Some(t) = o.later {
            if t.elapsed() >= OFFER_AGAIN {
                o.later = None;
                o.since = Instant::now();
            }
            continue;
        }
        if OFFER_VIEWING.load(Ordering::Relaxed) {
            o.since = Instant::now();
            continue;
        }
        if o.since.elapsed() >= OFFER_WAIT {
            break true;
        }
    };
    *OFFER.lock().unwrap() = None;
    go
}

// ---------- Firma (solo la usa GitHub al compilar) ----------

/// `puente --firmar-actualizacion paquete.zip BUILD` con la clave en PUENTE_CLAVE_FIRMA (hex):
/// escribe `ultima.txt` junto al zip.
pub fn sign_cli(zip: &str, build: &str) -> Result<()> {
    let seed = std::env::var("PUENTE_CLAVE_FIRMA").context("falta PUENTE_CLAVE_FIRMA")?;
    let seed = data_encoding::HEXLOWER_PERMISSIVE.decode(seed.trim().as_bytes())?;
    let key = SigningKey::from_bytes(&seed.try_into().map_err(|_| anyhow::anyhow!("la clave debe tener 32 bytes"))?);
    let data = std::fs::read(zip)?;
    let m = Manifest { build: build.trim().parse()?, sha256: data_encoding::HEXLOWER.encode(&Sha256::digest(&data)), size: data.len() as u64 };
    let json = serde_json::to_string(&m)?;
    let sig = data_encoding::HEXLOWER.encode(&key.sign(json.as_bytes()).to_bytes());
    let out = Path::new(zip).with_file_name("ultima.txt");
    std::fs::write(&out, format!("{json}\n{sig}\n"))?;
    println!("firmado: {}", out.display());
    Ok(())
}

/// `puente --generar-clave-firma`: clave nueva (privada → secreto de GitHub; pública → este archivo).
pub fn keygen_cli() {
    let seed: [u8; 32] = rand::random();
    let key = SigningKey::from_bytes(&seed);
    println!("privada: {}", data_encoding::HEXLOWER.encode(&seed));
    println!("publica: {}", data_encoding::HEXLOWER.encode(key.verifying_key().as_bytes()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numero_de_compilacion() {
        assert_eq!(parse_u32("123"), 123);
        assert_eq!(parse_u32(""), 0);
    }

    #[test]
    fn la_clave_publica_es_valida() {
        public_key().unwrap();
    }

    /// Comprueba un `ultima.txt` real: `PUENTE_PROBAR_ULTIMA=ruta cargo test`.
    #[test]
    fn firma_de_un_ultima_txt() {
        let Ok(path) = std::env::var("PUENTE_PROBAR_ULTIMA") else { return };
        let text = std::fs::read_to_string(path).unwrap();
        let mut l = text.lines();
        let (json, sig) = (l.next().unwrap(), l.next().unwrap());
        let sig = Signature::from_slice(&data_encoding::HEXLOWER.decode(sig.as_bytes()).unwrap()).unwrap();
        public_key().unwrap().verify(json.as_bytes(), &sig).unwrap();
    }
}

// ---------- Logs de diagnóstico ----------

/// POST al servidor propio; devuelve el código HTTP.
fn http_post(path: &str, headers: &[(&str, String)], body: &[u8]) -> Result<u16> {
    use crate::signal_client::{SIGNAL_ADDR, SIGNAL_CERT_SHA256, tls_stream};
    let mut s = tls_stream(SIGNAL_ADDR, SIGNAL_CERT_SHA256, Duration::from_secs(20))?;
    let mut req = format!("POST {path} HTTP/1.1\r\nHost: {SIGNAL_ADDR}\r\nConnection: close\r\nUser-Agent: puente\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    s.write_all(req.as_bytes())?;
    s.write_all(body)?;
    s.flush()?;
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n") {
        if s.read(&mut b)? == 0 {
            bail!("respuesta cortada");
        }
        head.push(b[0]);
        anyhow::ensure!(head.len() < 1024, "respuesta rara");
    }
    let line = String::from_utf8_lossy(&head);
    Ok(line.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0))
}

/// Sube al servidor los logs de esta carpeta cuando cambian (cada minuto). El servidor solo los
/// acepta de los PCs que el desarrollador tiene autorizados; si no, se deja de intentar.
pub fn upload_logs_background(signing: SigningKey) {
    if BUILD == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("logs".into()).spawn(move || {
        let Some(dir) = exe_dir() else { return };
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD;
        let headers = |name: &str, data: &[u8]| {
            let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
            let sig = signing.sign(&puente_proto::log_upload_message(ts, name, data));
            [("X-Puente-Clave", b64.encode(signing.verifying_key().to_bytes())), ("X-Puente-Firma", b64.encode(sig.to_bytes())), ("X-Puente-Hora", ts.to_string())]
        };
        // Primero se pregunta (sin mandar nada): solo los PCs autorizados suben sus registros.
        let probe = puente_proto::LOG_NAMES[0];
        loop {
            match http_post(&format!("/v1/registro/{probe}"), &headers(probe, &[]), &[]) {
                Ok(204) => break,
                Ok(_) => return, // no autorizado (o servidor viejo): no se sube nada
                Err(_) => std::thread::sleep(Duration::from_secs(300)),
            }
        }
        // (desde aquí, al arrancar se conserva del registro anterior lo que no se haya subido)
        let mark = dir.join(crate::registro::UPLOADED);
        if !mark.exists() {
            let _ = std::fs::write(&mark, "0");
        }
        let mut seen: std::collections::HashMap<&str, (u64, std::time::SystemTime)> = Default::default();
        loop {
            std::thread::sleep(Duration::from_secs(20));
            // (jugando no: le quitaría red a la partida; se sube al terminar o al volver a abrir)
            if !idle() {
                continue;
            }
            for &name in puente_proto::LOG_NAMES {
                let path = dir.join(name);
                let Ok(meta) = std::fs::metadata(&path) else { continue };
                let stamp = (meta.len(), meta.modified().unwrap_or(std::time::UNIX_EPOCH));
                if seen.get(name) == Some(&stamp) {
                    continue;
                }
                let Ok(mut data) = std::fs::read(&path) else { continue };
                if name.ends_with(".jpg") && data.len() > 1_000_000 {
                    continue; // (una imagen cortada no sirve)
                }
                let whole = data.len();
                if whole > 10_000_000 {
                    data.drain(..whole - 10_000_000);
                }
                if data.is_empty() {
                    continue;
                }
                let data = crate::registro::pack(name, data);
                match http_post(&format!("/v1/registro/{name}"), &headers(name, &data), &data) {
                    Ok(204) => {
                        seen.insert(name, stamp);
                        if name == puente_proto::LOG_NAMES[0] {
                            let _ = std::fs::write(&mark, whole.to_string());
                        }
                    }
                    Ok(403) | Ok(404) => return, // este PC no está autorizado: nada más que hacer
                    _ => {}
                }
            }
        }
    });
}

/// Hay una sesión de juego en curso en este proceso (como host o como cliente): no actualizar.
pub static BUSY_HOST: AtomicBool = AtomicBool::new(false);
pub static BUSY_CLIENT: AtomicBool = AtomicBool::new(false);

pub fn idle() -> bool {
    !BUSY_HOST.load(Ordering::SeqCst) && !BUSY_CLIENT.load(Ordering::SeqCst)
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests_sustituir {
    use super::*;

    #[test]
    fn se_pone_entera_o_se_deja_como_estaba() {
        let d = std::env::temp_dir().join(format!("puente-act-{}", std::process::id()));
        let st = d.join(".actualizacion");
        std::fs::create_dir_all(&st).unwrap();
        let names: Vec<std::ffi::OsString> = ["puente.exe", "a.dll", "nueva.dll"].iter().map(|n| n.into()).collect();
        let w = |p: PathBuf, t: &str| std::fs::write(p, t).unwrap();
        let r = |n: &str| std::fs::read_to_string(d.join(n)).ok();
        w(d.join("puente.exe"), "viejo");
        w(d.join("a.dll"), "vieja");
        // falta el último archivo nuevo: falla a mitad y vuelve todo a su sitio
        w(st.join("puente.exe"), "nuevo");
        w(st.join("a.dll"), "nueva");
        let mut moved = Vec::new();
        assert!(swap_files(&d, &st, &names, &mut moved).is_err());
        assert_eq!(r("puente.exe").as_deref(), Some("nuevo"));
        undo_swap(&moved);
        assert_eq!((r("puente.exe").as_deref(), r("a.dll").as_deref(), r("nueva.dll")), (Some("viejo"), Some("vieja"), None));
        // completa
        for n in &names {
            w(st.join(n), "2");
        }
        let mut moved = Vec::new();
        swap_files(&d, &st, &names, &mut moved).unwrap();
        for n in ["puente.exe", "a.dll", "nueva.dll"] {
            assert_eq!(r(n).as_deref(), Some("2"));
        }
        assert_eq!(r("puente.exe.old").as_deref(), Some("viejo"));
        let _ = std::fs::remove_dir_all(d);
    }
}
