//! Archivos que manda el PC1: se escriben en «Descargas\Bridge;Gate» según llegan los trozos.

use super::*;

/// El archivo que se está recibiendo (uno a la vez por PC1).
#[derive(Default)]
pub(super) struct Incoming(Option<IncomingFile>);

/// Archivo que está llegando del PC1.
struct IncomingFile {
    recv: crate::library::FileRecv,
    out: std::fs::File,
    part: std::path::PathBuf,
    last_ack: Instant,
    done: bool,
}

impl Drop for IncomingFile {
    /// Se cortó a medias: fuera el «.part» (solo el de este envío).
    fn drop(&mut self) {
        if !self.done {
            let _ = std::fs::remove_file(&self.part);
        }
    }
}

/// Carpeta de los archivos recibidos.
pub fn downloads_dir() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_else(|| ".".into()).join("Downloads").join("Bridge;Gate")
}

impl Incoming {
    /// Empieza un archivo (o repite la confirmación del que ya se está recibiendo).
    pub(super) fn start(&mut self, payload: &[u8], allowed: bool, ack: impl Fn(&[u8])) {
        if !allowed {
            win::library::notice("Este PC no acepta archivos tuyos (pídele permiso)");
        } else if let Ok(meta) = serde_json::from_slice::<crate::library::FileMeta>(payload) {
            let fresh = !self.0.as_ref().is_some_and(|f| f.recv.meta.id == meta.id);
            // (los trozos tienen que cuadrar con el tamaño: si no, un número enorme de trozos
            // agotaba la memoria)
            let chunks_ok = meta.chunks as u64 == meta.size.div_ceil(crate::library::FILE_CHUNK as u64).max(1);
            if fresh && chunks_ok && meta.size <= 2_000_000_000 {
                let name: String = std::path::Path::new(&meta.name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
                // (Windows quita los puntos y espacios del final al crear el archivo, y la marca de
                // «descargado de internet» iba a otro nombre; «:» abriría un flujo aparte)
                let name: String = name.chars().filter(|c| !c.is_control() && !matches!(c, ':' | '"' | '<' | '>' | '|' | '?' | '*' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(180).collect();
                let name = match name.trim().trim_end_matches(['.', ' ']) {
                    "" => "archivo".to_string(),
                    n => n.to_string(),
                };
                let dir = downloads_dir();
                let _ = std::fs::create_dir_all(&dir);
                // (con su número: dos PCs pueden mandar a la vez archivos con el mismo nombre)
                let part = dir.join(format!("{name}.{:08x}.part", meta.id));
                if let Ok(out) = std::fs::File::create(&part) {
                    let _ = out.set_len(meta.size);
                    info!("recibiendo «{name}» ({} MB) del PC1", meta.size / 1_000_000);
                    self.0 = Some(IncomingFile { recv: crate::library::FileRecv::new(crate::library::FileMeta { name, ..meta }), out, part, last_ack: Instant::now(), done: false });
                }
            }
            if let Some(f) = &self.0 {
                ack(&f.recv.ack());
            }
        }
    }

    /// Un trozo.
    pub(super) fn chunk(&mut self, payload: &[u8], ack: impl Fn(&[u8])) {
        let id = u32::from_le_bytes(payload[0..4].try_into().unwrap());
        let idx = u32::from_le_bytes(payload[4..8].try_into().unwrap());
        let mut done = None;
        if let Some(f) = self.0.as_mut().filter(|f| f.recv.meta.id == id) {
            if f.recv.mark(idx) {
                use std::io::{Seek, SeekFrom, Write};
                let _ = f.out.seek(SeekFrom::Start(idx as u64 * crate::library::FILE_CHUNK as u64));
                let _ = f.out.write_all(&payload[8..]);
            }
            if idx % 64 == 63 || f.recv.missing == 0 || f.last_ack.elapsed() > Duration::from_millis(150) {
                f.last_ack = Instant::now();
                ack(&f.recv.ack());
            }
            if f.recv.missing == 0 {
                f.done = true;
                done = Some((f.part.clone(), f.recv.meta.name.clone()));
            }
        }
        if let Some((part, name)) = done {
            // (la confirmación final, repetida por si se pierde)
            let mut fin_ack = id.to_le_bytes().to_vec();
            fin_ack.extend_from_slice(&u32::MAX.to_le_bytes());
            for _ in 0..3 {
                ack(&fin_ack);
            }
            self.0 = None;
            // (sin pisar uno que ya exista: «nombre (2).ext»…)
            let mut fin = part.with_file_name(&name);
            let (stem, ext) = { let p = std::path::Path::new(&name); (p.file_stem().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default(), p.extension().map(|x| format!(".{}", x.to_string_lossy())).unwrap_or_default()) };
            let mut n = 2;
            while fin.exists() && n < 1000 {
                fin = part.with_file_name(format!("{stem} ({n}){ext}"));
                n += 1;
            }
            let _ = std::fs::rename(&part, &fin);
            // marca «descargado de internet»: Windows avisa (SmartScreen) antes de abrir un .exe
            #[cfg(windows)]
            {
                let mut ads = fin.clone().into_os_string();
                ads.push(":Zone.Identifier");
                if let Err(e) = std::fs::write(&ads, "[ZoneTransfer]\r\nZoneId=3\r\n") {
                    warn!("no se pudo marcar «{}» como descargado de internet: {e}", fin.display()); // (p. ej. un disco FAT)
                }
            }
            info!("archivo recibido: {}", fin.display());
            if !crate::profile::profile_cached().notif_off.iter().any(|k| k == "archivo") {
                let dir = fin.parent().map(|p| p.display().to_string()).unwrap_or_default();
                let open = format!("open|{dir}");
                win::toast::show(&format!("archivo:{name}"), "Archivo recibido", &format!("{name} (en Descargas\\Bridge;Gate)"), &[(open.as_str(), "Abrir la carpeta")]);
            }
        }
    }
}
