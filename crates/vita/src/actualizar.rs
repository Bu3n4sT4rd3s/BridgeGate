//! Actualizaciones de la Vita y de Android (crates/movil incluye este archivo).
//!
//! Igual que el PC y el Mac (`app/src/update.rs`): el servidor publica en
//! `/v1/actualizacion/<vita|android>/` un `ultima.txt` (línea 1 `{"build":N,"sha256":"…","size":N}`,
//! línea 2 la firma Ed25519 en hex de la línea 1, con la misma clave que el PC) y el paquete
//! (`puente-vita-N.vpk` / `puente-android-N.apk`). Se descarga por el TLS con certificado fijado y
//! se comprueban la firma y el SHA-256.
//!
//! A diferencia del PC, nunca se instala sola: se ofrece con el aviso «HAY VERSIÓN NUEVA» de la
//! interfaz P5 (`p5::novedades`) y solo fuera de una partida. Al aceptar:
//! - Vita: se cambia `eboot.bin` en `ux0:app/BRGT00001/` (como VitaDB Downloader; necesita el
//!   «homebrew inseguro» de HENkaku, el mismo que pide VitaShell) y la app se vuelve a abrir. Si
//!   falla, el VPK se queda en `ux0:data/puente/upd/` para instalarlo con VitaShell.
//! - Android: el APK se guarda en Descargas y se abre el instalador del sistema (pide confirmar).

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Prueba local (`PUENTE_PRUEBA_ACT="dirección|sha256 del certificado|clave pública"` al
/// compilar): otro servidor y otra clave. Las versiones publicadas no lo llevan.
const PRUEBA: Option<&str> = option_env!("PUENTE_PRUEBA_ACT");

fn prueba(i: usize) -> Option<&'static str> {
    PRUEBA.and_then(|p| p.split('|').nth(i)).filter(|s| !s.is_empty())
}

const UPDATE_PUBLIC_KEY: &str = "ec6be78cfbc206a71bfb676bc214e768eae3188709438403dd27ce8c375c916f";

#[cfg(target_os = "android")]
const SISTEMA: &str = "android";
#[cfg(not(target_os = "android"))]
const SISTEMA: &str = "vita";

/// Extensión del paquete de este sistema.
const EXT: &str = if cfg!(target_os = "android") { "apk" } else { "vpk" };

/// Carpeta de la app en la Vita (la de `package.metadata.vita.title_id`).
#[cfg(target_os = "vita")]
const APP_DIR: &str = "ux0:app/BRGT00001";

/// Cada cuánto se mira si hay versión nueva.
const CADA: Duration = Duration::from_secs(3 * 60 * 60);

#[derive(serde::Deserialize, Clone)]
struct Ultima {
    build: u32,
    sha256: String,
    size: u64,
}

/// Versión nueva ofrecida y lo que se está haciendo con ella.
struct Oferta {
    m: Ultima,
    since: Instant,
    notes: Vec<crate::notas::Version>,
    /// «LUEGO»: escondida hasta la próxima comprobación.
    later: bool,
}

static OFERTA: Mutex<Option<Oferta>> = Mutex::new(None);
static INSTALAR: AtomicBool = AtomicBool::new(false);
static MIRAR: AtomicBool = AtomicBool::new(false);
/// Lo que se enseña mientras tanto («DESCARGANDO… 40 %», un error…) y desde cuándo.
static ESTADO: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// La interfaz dice si hay una partida (o una conexión) en marcha.
pub static EN_PARTIDA: AtomicBool = AtomicBool::new(false);
/// (Vita) Versión nueva ya en su sitio: el bucle principal vuelve a abrir la app.
pub static RELANZAR: AtomicBool = AtomicBool::new(false);

fn en() -> bool {
    crate::cfg::get().lang == "en"
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.into() } else { es.into() }
}

fn estado(s: String) {
    info!("actualizaciones: {s}");
    *ESTADO.lock().unwrap() = Some((s, Instant::now()));
}

/// Texto para la interfaz (`None` si no hay nada que contar).
pub fn estado_actual() -> Option<String> {
    let g = ESTADO.lock().unwrap();
    let (s, t) = g.as_ref()?;
    // (los errores se quitan solos; «descargando» se refresca mientras dura)
    (t.elapsed() < Duration::from_secs(10)).then(|| s.clone())
}

// ---- lo que usa el aviso «HAY VERSIÓN NUEVA» (por crate::update, como en el PC) ----

pub fn offer_state() -> Option<(u32, Instant, bool)> {
    if INSTALAR.load(Ordering::Relaxed) {
        return None;
    }
    OFERTA.lock().unwrap().as_ref().map(|o| (o.m.build, o.since, o.later))
}

pub fn offer_notes() -> Vec<crate::notas::Version> {
    OFERTA.lock().unwrap().as_ref().map(|o| o.notes.clone()).unwrap_or_default()
}

pub fn offer_now() {
    if OFERTA.lock().unwrap().is_some() {
        INSTALAR.store(true, Ordering::SeqCst);
    }
}

pub fn offer_later() {
    if let Some(o) = OFERTA.lock().unwrap().as_mut() {
        o.later = true;
    }
}

/// (Ajustes) Compilación ofrecida, si hay.
pub fn ofrecida() -> Option<u32> {
    OFERTA.lock().unwrap().as_ref().map(|o| o.m.build)
}

/// (Ajustes) Mirar ahora.
pub fn mirar_ya() {
    MIRAR.store(true, Ordering::SeqCst);
    estado(tx("BUSCANDO VERSIÓN NUEVA…", "CHECKING FOR A NEW VERSION…"));
}

/// Hilo de las actualizaciones (una vez al arrancar).
pub fn empezar() {
    if cfg!(target_os = "ios") {
        info!("actualizaciones: en iOS se instalan a mano");
        return;
    }
    if crate::update::BUILD == 0 {
        info!("actualizaciones: compilación sin número (de pruebas): no se buscan");
        return;
    }
    #[cfg(target_os = "vita")]
    limpiar_restos();
    #[cfg(target_os = "android")]
    crate::instalar::limpiar_descargas();
    let _ = std::thread::Builder::new().name("actualizaciones".into()).stack_size(256 * 1024).spawn(bucle);
}

fn bucle() {
    // (que arranque todo antes; y no en mitad del primer vistazo a la pantalla)
    std::thread::sleep(Duration::from_secs(20));
    let mut ultima: Option<Instant> = None;
    loop {
        let pedido = MIRAR.swap(false, Ordering::SeqCst);
        let toca = ultima.is_none_or(|t| t.elapsed() >= CADA);
        if (pedido || (toca && crate::cfg::get().avisar_versiones)) && !INSTALAR.load(Ordering::Relaxed) {
            ultima = Some(Instant::now());
            match comprobar() {
                Ok(Some(m)) => {
                    let mut g = OFERTA.lock().unwrap();
                    if g.as_ref().is_none_or(|o| o.m.build != m.build || o.later) {
                        drop(g);
                        let notes = notas(m.build);
                        info!("actualizaciones: se ofrece la compilación {} ({} versiones con notas)", m.build, notes.len());
                        g = OFERTA.lock().unwrap();
                        *g = Some(Oferta { m, since: Instant::now(), notes, later: false });
                    }
                    if pedido {
                        *ESTADO.lock().unwrap() = None;
                    }
                }
                Ok(None) => {
                    if pedido {
                        estado(tx("YA TIENES LA ÚLTIMA VERSIÓN", "YOU HAVE THE LATEST VERSION"));
                    }
                }
                Err(e) => {
                    warn!("actualizaciones: no se pudo comprobar ({e:#})");
                    if pedido {
                        estado(tx("NO SE PUDO COMPROBAR (SIN CONEXIÓN CON EL SERVIDOR)", "COULDN'T CHECK (NO CONNECTION TO THE SERVER)"));
                    }
                }
            }
        }
        if INSTALAR.load(Ordering::SeqCst) {
            let m = OFERTA.lock().unwrap().as_ref().map(|o| o.m.clone());
            if let Some(m) = m {
                if let Err(e) = instalar(&m) {
                    warn!("actualizaciones: no se pudo instalar la {}: {e:#}", m.build);
                    estado(format!("{} {}", tx("NO SE PUDO ACTUALIZAR:", "COULDN'T UPDATE:"), mensaje_error(&e)));
                }
            }
            INSTALAR.store(false, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn mensaje_error(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    let s = s.split(": ").next().unwrap_or(&s).to_uppercase();
    #[cfg(target_os = "vita")]
    let s = format!("{s} · {}", tx("INSTÁLALA CON VITASHELL DESDE ux0:data/puente/upd/", "INSTALL IT WITH VITASHELL FROM ux0:data/puente/upd/"));
    s
}

/// ¿Hay una compilación más nueva? (firma comprobada)
fn comprobar() -> Result<Option<Ultima>> {
    let mut body = Vec::new();
    http_get(&format!("{}/ultima.txt", base()), &mut body, 4096, |_, _| {})?;
    let text = String::from_utf8(body).context("ultima.txt no es texto")?;
    let mut lines = text.lines();
    let (Some(json), Some(sig)) = (lines.next(), lines.next()) else { bail!("ultima.txt mal formado") };
    let sig = Signature::from_slice(&data_encoding::HEXLOWER_PERMISSIVE.decode(sig.trim().as_bytes())?)?;
    let key = data_encoding::HEXLOWER_PERMISSIVE.decode(prueba(2).unwrap_or(UPDATE_PUBLIC_KEY).as_bytes())?;
    let key = VerifyingKey::from_bytes(&key.try_into().map_err(|_| anyhow::anyhow!("clave pública inválida"))?)?;
    key.verify(json.as_bytes(), &sig).context("la firma de la actualización no es válida")?;
    let u: Ultima = serde_json::from_str(json)?;
    Ok((u.build > crate::update::BUILD).then_some(u))
}

fn base() -> String {
    format!("/v1/actualizacion/{SISTEMA}")
}

/// Notas de las versiones entre esta y `build`: las de este sistema (`<sistema>/notas.json` del
/// servidor). Si no están, ninguna: las del PC hablan de cosas que aquí no hay.
fn notas(build: u32) -> Vec<crate::notas::Version> {
    let mut b = Vec::new();
    match http_get(&format!("{}/notas.json", base()), &mut b, 256 * 1024, |_, _| {}) {
        Ok(_) => crate::notas::between_in(&crate::notas::parse(&b), crate::update::BUILD, build),
        Err(e) => {
            info!("actualizaciones: sin notas ({e:#})");
            Vec::new()
        }
    }
}

fn carpeta() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("upd")
}

/// Descarga (si no estaba ya), comprueba y la instala.
fn instalar(m: &Ultima) -> Result<()> {
    let dir = carpeta();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("puente-{SISTEMA}-{}.{EXT}", m.build));
    // (paquetes de otras versiones: fuera)
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            if e.path() != path {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let ya = std::fs::read(&path).ok().filter(|d| d.len() as u64 == m.size && hex_sha(d).eq_ignore_ascii_case(&m.sha256));
    let datos = match ya {
        Some(d) => d,
        None => {
            let mut d = Vec::with_capacity(m.size as usize);
            let mut ult = Instant::now() - Duration::from_secs(1);
            let pre = tx("DESCARGANDO LA VERSIÓN", "DOWNLOADING VERSION");
            http_get(&format!("{}/puente-{SISTEMA}-{}.{EXT}", base(), m.build), &mut d, m.size.max(1), |got, total| {
                if ult.elapsed() >= Duration::from_millis(500) {
                    ult = Instant::now();
                    estado(format!("{pre} {}… {} %", m.build, got * 100 / total.max(1)));
                }
            })?;
            if !hex_sha(&d).eq_ignore_ascii_case(&m.sha256) {
                bail!("el paquete descargado no coincide (SHA-256)");
            }
            std::fs::write(&path, &d).context("no se pudo guardar el paquete")?;
            d
        }
    };
    // nunca durante una partida: si empezó una mientras se descargaba, se espera a que acabe
    while EN_PARTIDA.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_secs(1));
    }
    estado(tx("INSTALANDO LA VERSIÓN NUEVA…", "INSTALLING THE NEW VERSION…"));
    instalar_paquete(&path, &datos)?;
    Ok(())
}

fn hex_sha(d: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(d))
}

#[cfg(target_os = "vita")]
fn instalar_paquete(_path: &std::path::Path, vpk: &[u8]) -> Result<()> {
    let ficheros = zip_leer(vpk, |n| !n.starts_with("sce_sys/") && !n.ends_with('/'))?;
    if !ficheros.iter().any(|(n, _)| n == "eboot.bin") {
        bail!("el VPK no trae eboot.bin");
    }
    if std::fs::metadata(format!("{APP_DIR}/eboot.bin")).is_err() {
        bail!("no se encuentra la app en {APP_DIR}");
    }
    // (como VitaDB Downloader: sin app0: montado, el archivo de la app se puede cambiar)
    unsafe { vitasdk_sys::sceAppMgrUmount(c"app0:".as_ptr()) };
    cambiar_ficheros(std::path::Path::new(APP_DIR), &ficheros)?;
    info!("actualizaciones: versión nueva en su sitio; se vuelve a abrir la app");
    RELANZAR.store(true, Ordering::SeqCst);
    Ok(())
}

#[cfg(target_os = "android")]
fn instalar_paquete(path: &std::path::Path, _apk: &[u8]) -> Result<()> {
    crate::instalar::apk(path)?;
    // (el instalador del sistema pide confirmar; si se cancela, se puede volver a ofrecer)
    *ESTADO.lock().unwrap() = None;
    if let Some(o) = OFERTA.lock().unwrap().as_mut() {
        o.later = true;
    }
    Ok(())
}

#[cfg(not(any(target_os = "vita", target_os = "android")))]
fn instalar_paquete(path: &std::path::Path, vpk: &[u8]) -> Result<()> {
    // (Linux, pruebas: se extrae junto al paquete)
    let ficheros = zip_leer(vpk, |n| !n.starts_with("sce_sys/") && !n.ends_with('/'))?;
    let dest = path.with_extension("extraido");
    std::fs::create_dir_all(&dest)?;
    cambiar_ficheros(&dest, &ficheros)
}

/// Pone los ficheros nuevos en `dir`: primero todos como `.nuevo`; luego cada uno ocupa el sitio
/// del de antes (que queda como `.viejo` hasta el próximo arranque). Si se corta a medias, la
/// app de antes sigue entera.
#[allow(dead_code)]
fn cambiar_ficheros(dir: &std::path::Path, ficheros: &[(String, Vec<u8>)]) -> Result<()> {
    for (n, d) in ficheros {
        let p = dir.join(format!("{n}.nuevo"));
        if let Some(pd) = p.parent() {
            std::fs::create_dir_all(pd)?;
        }
        let mut f = std::fs::File::create(&p).with_context(|| format!("no se puede escribir en {}", dir.display()))?;
        f.write_all(d)?;
        f.sync_all()?;
    }
    for (n, _) in ficheros {
        let (nuevo, actual, viejo) = (dir.join(format!("{n}.nuevo")), dir.join(n), dir.join(format!("{n}.viejo")));
        let _ = std::fs::remove_file(&viejo);
        let habia = std::fs::rename(&actual, &viejo).is_ok();
        if let Err(e) = std::fs::rename(&nuevo, &actual) {
            if habia {
                let _ = std::fs::rename(&viejo, &actual);
            }
            return Err(e).context("no se pudo poner la versión nueva");
        }
    }
    Ok(())
}

/// (Vita) Lo que quedó de la actualización anterior.
#[cfg(target_os = "vita")]
fn limpiar_restos() {
    for n in ["eboot.bin.viejo", "eboot.bin.nuevo"] {
        let _ = std::fs::remove_file(format!("{APP_DIR}/{n}"));
    }
    let _ = std::fs::remove_dir_all(carpeta());
}

/// (Vita, bucle principal) Vuelve a abrir la app con la versión nueva.
#[cfg(target_os = "vita")]
pub fn relanzar() {
    let r = unsafe { vitasdk_sys::sceAppMgrLoadExec(c"app0:eboot.bin".as_ptr(), std::ptr::null(), std::ptr::null()) };
    warn!("actualizaciones: no se pudo volver a abrir la app (0x{:08x})", r as u32);
    estado(tx("VERSIÓN NUEVA INSTALADA: CIERRA Y ABRE BRIDGE;GATE", "NEW VERSION INSTALLED: CLOSE AND OPEN BRIDGE;GATE"));
}

/// Los ficheros de un ZIP (VPK) que cumplen `quiero`: (nombre, contenido).
pub fn zip_leer(z: &[u8], quiero: impl Fn(&str) -> bool) -> Result<Vec<(String, Vec<u8>)>> {
    let u16_at = |o: usize| -> Result<u16> { Ok(u16::from_le_bytes(z.get(o..o + 2).context("ZIP cortado")?.try_into()?)) };
    let u32_at = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(z.get(o..o + 4).context("ZIP cortado")?.try_into()?)) };
    // fin del directorio central (buscando desde el final: puede llevar un comentario)
    let eocd = (0..z.len().saturating_sub(21)).rev().take(70_000).find(|&i| z[i..].starts_with(b"PK\x05\x06")).context("no es un ZIP")?;
    let n = u16_at(eocd + 10)? as usize;
    let mut p = u32_at(eocd + 16)? as usize;
    let mut out = Vec::new();
    for _ in 0..n {
        if u32_at(p)? != 0x0201_4b50 {
            bail!("directorio del ZIP dañado");
        }
        let metodo = u16_at(p + 10)?;
        let comp = u32_at(p + 20)? as usize;
        let tam = u32_at(p + 24)? as usize;
        let (ln, le, lc) = (u16_at(p + 28)? as usize, u16_at(p + 30)? as usize, u16_at(p + 32)? as usize);
        let local = u32_at(p + 42)? as usize;
        let nombre = String::from_utf8_lossy(z.get(p + 46..p + 46 + ln).context("ZIP cortado")?).replace('\\', "/");
        p += 46 + ln + le + lc;
        if !quiero(&nombre) {
            continue;
        }
        if nombre.starts_with('/') || nombre.split('/').any(|c| c == ".." || c.contains(':')) {
            bail!("nombre no válido en el ZIP: {nombre}");
        }
        if u32_at(local)? != 0x0403_4b50 {
            bail!("ZIP dañado ({nombre})");
        }
        let ini = local + 30 + u16_at(local + 26)? as usize + u16_at(local + 28)? as usize;
        let datos = z.get(ini..ini + comp).context("ZIP cortado")?;
        let d = match metodo {
            0 => datos.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(datos, tam.max(1)).map_err(|e| anyhow::anyhow!("no se pudo descomprimir {nombre}: {e:?}"))?,
            m => bail!("compresión {m} no soportada ({nombre})"),
        };
        if d.len() != tam {
            bail!("tamaño incorrecto de {nombre}");
        }
        out.push((nombre, d));
    }
    Ok(out)
}

/// GET al servidor propio (mismo TLS fijado que la señalización). `progreso(recibido, total)`.
fn http_get(path: &str, out: &mut dyn Write, max: u64, mut progreso: impl FnMut(u64, u64)) -> Result<u64> {
    use crate::signal_client::{SIGNAL_ADDR, SIGNAL_CERT_SHA256, tls_stream};
    let (addr, cert) = (prueba(0).unwrap_or(SIGNAL_ADDR), prueba(1).unwrap_or(SIGNAL_CERT_SHA256));
    let mut s = tls_stream(addr, cert, Duration::from_secs(20))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nUser-Agent: puente-{SISTEMA}\r\n\r\n")?;
    s.flush()?;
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
    anyhow::ensure!(status == "200", "el servidor respondió {status}");
    let len: Option<u64> = head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())?
    });
    let mut got = 0u64;
    let mut buf = vec![0u8; 32 * 1024];
    loop {
        let n = match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && len.is_some_and(|l| got >= l) => break,
            Err(e) => return Err(e.into()),
        };
        got += n as u64;
        anyhow::ensure!(got <= max, "archivo demasiado grande");
        out.write_all(&buf[..n])?;
        progreso(got, len.unwrap_or(max));
        if len.is_some_and(|l| got >= l) {
            break;
        }
    }
    if let Some(l) = len {
        anyhow::ensure!(got == l, "descarga incompleta ({got} de {l} bytes)");
    }
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ZIP mínimo (sin comprimir y con deflate) como los VPK.
    fn zip(ficheros: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let (mut z, mut central) = (Vec::new(), Vec::new());
        for (n, d, comprimir) in ficheros {
            let datos = if *comprimir { miniz_oxide::deflate::compress_to_vec(d, 6) } else { d.to_vec() };
            let local = z.len() as u32;
            let cab = |firma: u32, extra: &[u8]| {
                let mut v = firma.to_le_bytes().to_vec();
                v.extend_from_slice(extra);
                v
            };
            let mut comun = Vec::new();
            comun.extend_from_slice(&20u16.to_le_bytes());
            comun.extend_from_slice(&0u16.to_le_bytes());
            comun.extend_from_slice(&(if *comprimir { 8u16 } else { 0 }).to_le_bytes());
            comun.extend_from_slice(&[0; 8]); // hora, fecha, crc (no se mira)
            comun.extend_from_slice(&(datos.len() as u32).to_le_bytes());
            comun.extend_from_slice(&(d.len() as u32).to_le_bytes());
            comun.extend_from_slice(&(n.len() as u16).to_le_bytes());
            comun.extend_from_slice(&0u16.to_le_bytes());
            z.extend(cab(0x0403_4b50, &comun));
            z.extend_from_slice(n.as_bytes());
            z.extend_from_slice(&datos);
            let mut c = cab(0x0201_4b50, &20u16.to_le_bytes());
            c.extend_from_slice(&comun);
            c.extend_from_slice(&[0; 6]); // comentario, disco, atributos internos
            c.extend_from_slice(&[0; 4]); // atributos externos
            c.extend_from_slice(&local.to_le_bytes());
            c.extend_from_slice(n.as_bytes());
            central.extend(c);
        }
        let ini = z.len() as u32;
        z.extend_from_slice(&central);
        z.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        z.extend_from_slice(&[0; 4]);
        z.extend_from_slice(&(ficheros.len() as u16).to_le_bytes());
        z.extend_from_slice(&(ficheros.len() as u16).to_le_bytes());
        z.extend_from_slice(&(central.len() as u32).to_le_bytes());
        z.extend_from_slice(&ini.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z
    }

    #[test]
    fn lee_un_vpk_y_cambia_los_ficheros() {
        let eboot = b"eboot nuevo ".repeat(5000);
        let z = zip(&[("sce_sys/param.sfo", b"sfo", false), ("eboot.bin", &eboot, true), ("datos/a.txt", b"hola", false)]);
        let f = zip_leer(&z, |n| !n.starts_with("sce_sys/")).unwrap();
        assert_eq!(f.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["eboot.bin", "datos/a.txt"]);
        assert_eq!(f[0].1, eboot);
        let dir = std::env::temp_dir().join(format!("puente-act-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("eboot.bin"), b"viejo").unwrap();
        cambiar_ficheros(&dir, &f).unwrap();
        assert_eq!(std::fs::read(dir.join("eboot.bin")).unwrap(), eboot);
        assert_eq!(std::fs::read(dir.join("eboot.bin.viejo")).unwrap(), b"viejo");
        assert_eq!(std::fs::read(dir.join("datos/a.txt")).unwrap(), b"hola");
        std::fs::remove_dir_all(&dir).unwrap();
        // un nombre que se sale de la carpeta: no
        assert!(zip_leer(&zip(&[("../x", b"x", false)]), |_| true).is_err());
        assert!(zip_leer(b"no es un zip", |_| true).is_err());
    }

    /// Con PRUEBA_VPK=paquete.vpk: lee un VPK de verdad.
    #[test]
    fn vpk_de_verdad() {
        let Ok(p) = std::env::var("PRUEBA_VPK") else { return };
        let f = zip_leer(&std::fs::read(p).unwrap(), |n| !n.starts_with("sce_sys/")).unwrap();
        assert!(f.iter().any(|(n, d)| n == "eboot.bin" && d.starts_with(b"SCE\0")));
    }
}
