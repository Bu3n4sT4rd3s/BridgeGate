//! Enviar un archivo al PC2 (lo usan el cliente de Windows y el portátil): trozos con ventana y
//! acuses (FILE_META / FILE / FILE_ACK).

use crate::ice::Transport;
use crate::net::{self, Crypto, kind};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// Archivos por enviar en esta sesión: de uno en uno.
#[derive(Default)]
pub struct Envios {
    now: Option<(u32, mpsc::Sender<Vec<u8>>, std::thread::JoinHandle<()>)>,
    queue: std::collections::VecDeque<std::path::PathBuf>,
}

impl Envios {
    pub fn add(&mut self, path: std::path::PathBuf) {
        self.queue.push_back(path);
    }

    /// Empieza el siguiente si no hay ninguno en marcha (llamar a menudo).
    pub fn tick(&mut self, sock: &Arc<Transport>, tx: &Arc<Mutex<Crypto>>, sh: &crate::library::Shared) {
        if self.now.as_ref().is_some_and(|(_, _, t)| !t.is_finished()) {
            return;
        }
        self.now = self.queue.pop_front().map(|path| {
            let (atx, arx) = mpsc::channel();
            let id: u32 = rand::random::<u32>() & 0x7fff_ffff;
            (id, atx, spawn_file_sender(path, id, sock.clone(), tx.clone(), arx, sh.clone()))
        });
    }

    /// Confirmación del otro PC (FILE_ACK, al menos 8 bytes).
    pub fn ack(&self, payload: &[u8]) {
        if let Some((id, atx, _)) = &self.now {
            if payload[..4] == id.to_le_bytes() {
                let _ = atx.send(payload.to_vec());
            }
        }
    }
}

const MAX_FILE: u64 = 2_000_000_000;

fn spawn_file_sender(path: std::path::PathBuf, id: u32, sock: Arc<Transport>, tx: Arc<Mutex<Crypto>>, acks: mpsc::Receiver<Vec<u8>>, sh: crate::library::Shared) -> std::thread::JoinHandle<()> {
    use crate::library::{FILE_CHUNK, FILE_WINDOW, FileMeta, parse_ack};
    let set = move |s: String| sh.lock().unwrap().file_status = s;
    std::thread::spawn(move || {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
        // (se lee según se envía, sin cargarlo entero en memoria)
        let (mut file, size) = match std::fs::File::open(&path).and_then(|f| f.metadata().map(|m| (f, m.len()))) {
            Ok((_, n)) if n > MAX_FILE => return set(format!("«{name}» es demasiado grande (máximo 2 GB)")),
            Ok(x) => x,
            Err(e) => return set(format!("No se puede leer «{name}»: {e}")),
        };
        let chunks = size.div_ceil(FILE_CHUNK as u64).max(1) as u32;
        let meta = serde_json::to_vec(&FileMeta { id, name: name.clone(), size, chunks }).unwrap_or_default();
        let mut out = Vec::with_capacity(net::MAX_DATAGRAM);
        let send = |k: u8, p: &[u8], out: &mut Vec<u8>| {
            tx.lock().unwrap().seal(k, p, out);
            let _ = sock.send(out);
        };
        // 1) aviso del archivo, hasta que el PC2 conteste
        let mut first = None;
        for _ in 0..10 {
            send(kind::FILE_META, &meta, &mut out);
            if let Ok(a) = acks.recv_timeout(Duration::from_millis(700)) {
                first = Some(a);
                break;
            }
        }
        let Some(mut ack) = first else { return set(format!("El otro PC no ha aceptado «{name}» (¿te ha dado permiso para enviarle archivos?)")) };
        // 2) trozos: los que falten en cada confirmación + los nuevos que entren en la ventana
        let mut next_new = 0u32;
        let mut stalls = 0;
        loop {
            let Some((done, missing)) = parse_ack(&ack, id) else { break };
            if done {
                crate::xp::funcion("archivo");
                return set(format!("«{name}» enviado (en el otro PC: Descargas\\Bridge;Gate)"));
            }
            let base = missing.first().copied().unwrap_or(next_new);
            let mut todo: Vec<u32> = missing.into_iter().filter(|i| *i < next_new).collect();
            while next_new < chunks && next_new < base + FILE_WINDOW {
                todo.push(next_new);
                next_new += 1;
            }
            for (k, i) in todo.iter().enumerate() {
                let mut p = id.to_le_bytes().to_vec();
                p.extend_from_slice(&i.to_le_bytes());
                if let Err(e) = read_chunk(&mut file, size, *i, &mut p) {
                    return set(format!("No se puede leer «{name}»: {e}"));
                }
                send(kind::FILE, &p, &mut out);
                if k % 64 == 63 {
                    std::thread::sleep(Duration::from_millis(1)); // sin ráfagas enormes
                }
            }
            set(format!("Enviando «{name}»: {} %", (base as u64 * 100 / chunks as u64).min(99)));
            // la confirmación más reciente
            match acks.recv_timeout(Duration::from_millis(800)) {
                Ok(a) => {
                    ack = a;
                    std::thread::sleep(Duration::from_millis(20));
                    while let Ok(a) = acks.try_recv() {
                        ack = a;
                    }
                    stalls = 0;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    stalls += 1;
                    if stalls > 15 {
                        return set(format!("Se perdió la conexión enviando «{name}»"));
                    }
                    next_new = next_new.min(base); // reenviar la ventana
                }
                Err(_) => return,
            }
        }
    })
}

/// Añade a `out` el trozo `i` de un archivo de `size` bytes.
fn read_chunk(f: &mut (impl std::io::Read + std::io::Seek), size: u64, i: u32, out: &mut Vec<u8>) -> std::io::Result<()> {
    let start = i as u64 * crate::library::FILE_CHUNK as u64;
    let n = size.saturating_sub(start).min(crate::library::FILE_CHUNK as u64) as usize;
    let at = out.len();
    out.resize(at + n, 0);
    f.seek(std::io::SeekFrom::Start(start))?;
    f.read_exact(&mut out[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trozos_de_un_archivo() {
        let data: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        let mut f = std::io::Cursor::new(data.clone());
        // desordenados (reenvíos), el último más corto
        let mut got = vec![Vec::new(); 3];
        for i in [2u32, 0, 1] {
            read_chunk(&mut f, 2500, i, &mut got[i as usize]).unwrap();
        }
        assert_eq!(got[2].len(), 500);
        assert_eq!(got.concat(), data);
        // vacío: un trozo sin nada
        let mut e = Vec::new();
        read_chunk(&mut std::io::Cursor::new(Vec::new()), 0, 0, &mut e).unwrap();
        assert!(e.is_empty());
        // si el archivo encoge mientras se envía: error, no datos inventados
        assert!(read_chunk(&mut std::io::Cursor::new(vec![0; 10]), 2500, 0, &mut e).is_err());
    }
}
