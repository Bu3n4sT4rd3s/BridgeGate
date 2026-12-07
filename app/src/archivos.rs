//! Enviar un archivo al PC2 (lo usan el cliente de Windows y el portátil): trozos con ventana y
//! acuses (FILE_META / FILE / FILE_ACK).

use crate::ice::Transport;
use crate::net::{self, Crypto, kind};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

pub fn spawn_file_sender(path: std::path::PathBuf, id: u32, sock: Arc<Transport>, tx: Arc<Mutex<Crypto>>, acks: mpsc::Receiver<Vec<u8>>, sh: crate::library::Shared) {
    use crate::library::{FILE_CHUNK, FILE_WINDOW, FileMeta, parse_ack};
    let set = move |s: String| sh.lock().unwrap().file_status = s;
    std::thread::spawn(move || {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archivo".into());
        let data = match std::fs::read(&path) {
            Ok(d) if d.len() as u64 <= 2_000_000_000 => d,
            Ok(_) => return set(format!("«{name}» es demasiado grande (máximo 2 GB)")),
            Err(e) => return set(format!("No se puede leer «{name}»: {e}")),
        };
        let chunks = data.len().div_ceil(FILE_CHUNK).max(1) as u32;
        let meta = serde_json::to_vec(&FileMeta { id, name: name.clone(), size: data.len() as u64, chunks }).unwrap_or_default();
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
                let start = *i as usize * FILE_CHUNK;
                let mut p = id.to_le_bytes().to_vec();
                p.extend_from_slice(&i.to_le_bytes());
                p.extend_from_slice(&data[start..(start + FILE_CHUNK).min(data.len())]);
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
    });
}
