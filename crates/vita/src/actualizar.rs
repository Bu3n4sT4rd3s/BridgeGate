//! Actualizaciones automáticas de la Vita: lado del cliente, DESACTIVADO (`ACTIVADO = false`).
//!
//! Igual que el PC y el Mac (`app/src/update.rs`): el servidor publicaría en
//! `/v1/actualizacion/vita/` un `ultima.txt` (línea 1 `{"build":N,"sha256":"…","size":N}`,
//! línea 2 la firma Ed25519 en hex de la línea 1, con la misma clave que el PC) y
//! `puente-vita-N.vpk`. La Vita lo descarga por el TLS con certificado fijado, comprueba firma y
//! SHA-256 y deja el VPK en `ux0:data/puente/upd/`.
//!
//! Falta para activarlo (ver investigacion/vita.md, «Actualizaciones»):
//! - servidor: que el cron que publica `upd-N`/`mac-N` publique también el VPK firmado (vita.yml
//!   tendría que firmarlo con el secreto de GitHub, como build.yml);
//! - instalar sin VitaShell: extraer el VPK en `ux0:temp/` y llamar a
//!   `scePromoterUtilityPromotePkgWithRif` (ScePromoterUtil, necesita «homebrew inseguro»
//!   activado en HENkaku), como hace VitaDB Downloader. Hasta entonces: avisar y que se instale
//!   a mano con VitaShell.
//! - no actualizar nunca durante una partida (misma norma que el PC).

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::time::Duration;

/// Interruptor general (además de `cfg.auto_update`): mientras el servidor no publique la Vita, no.
pub const ACTIVADO: bool = false;

const UPDATE_PUBLIC_KEY: &str = "ec6be78cfbc206a71bfb676bc214e768eae3188709438403dd27ce8c375c916f";
const BASE: &str = "/v1/actualizacion/vita";

#[derive(serde::Deserialize)]
struct Ultima {
    build: u32,
    sha256: String,
    size: u64,
}

/// Mira si hay una compilación más nueva y la deja descargada y comprobada. Devuelve la ruta del
/// VPK (o `None` si no hay nada nuevo o está desactivado).
#[allow(dead_code)]
pub fn comprobar() -> Result<Option<std::path::PathBuf>> {
    if !ACTIVADO || !crate::cfg::get().auto_update || crate::update::BUILD == 0 {
        return Ok(None);
    }
    let mut body = Vec::new();
    http_get(&format!("{BASE}/ultima.txt"), &mut body, 4096)?;
    let text = String::from_utf8(body).context("ultima.txt no es texto")?;
    let mut lines = text.lines();
    let (Some(json), Some(sig)) = (lines.next(), lines.next()) else { bail!("ultima.txt mal formado") };
    let sig = Signature::from_slice(&data_encoding::HEXLOWER_PERMISSIVE.decode(sig.trim().as_bytes())?)?;
    let key = data_encoding::HEXLOWER_PERMISSIVE.decode(UPDATE_PUBLIC_KEY.as_bytes())?;
    let key = VerifyingKey::from_bytes(&key.try_into().map_err(|_| anyhow::anyhow!("clave pública inválida"))?)?;
    key.verify(json.as_bytes(), &sig).context("la firma de la actualización no es válida")?;
    let u: Ultima = serde_json::from_str(json)?;
    if u.build <= crate::update::BUILD {
        return Ok(None);
    }
    let dir = std::path::PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("upd");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("puente-vita-{}.vpk", u.build));
    let mut f = std::fs::File::create(&path)?;
    let mut h = Sha256::new();
    struct Both<'a>(&'a mut std::fs::File, &'a mut Sha256);
    impl Write for Both<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.1.update(b);
            self.0.write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.0.flush()
        }
    }
    http_get(&format!("{BASE}/puente-vita-{}.vpk", u.build), &mut Both(&mut f, &mut h), u.size.max(1) + 1)?;
    let got = data_encoding::HEXLOWER.encode(&h.finalize());
    if !got.eq_ignore_ascii_case(&u.sha256) {
        let _ = std::fs::remove_file(&path);
        bail!("el VPK descargado no coincide (SHA-256)");
    }
    tracing::info!("actualización {} descargada en {}: instálala con VitaShell", u.build, path.display());
    Ok(Some(path))
}

/// GET mínimo al servidor propio (mismo TLS fijado que la señalización).
fn http_get(path: &str, out: &mut dyn Write, max: u64) -> Result<u64> {
    use crate::signal_client::{SIGNAL_ADDR, SIGNAL_CERT_SHA256, tls_stream};
    let mut s = tls_stream(SIGNAL_ADDR, SIGNAL_CERT_SHA256, Duration::from_secs(20))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: {SIGNAL_ADDR}\r\nConnection: close\r\nUser-Agent: puente-vita\r\n\r\n")?;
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
        if len.is_some_and(|l| got >= l) {
            break;
        }
    }
    if let Some(l) = len {
        anyhow::ensure!(got == l, "descarga incompleta ({got} de {l} bytes)");
    }
    Ok(got)
}
