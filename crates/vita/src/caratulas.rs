//! Carátulas de la Biblioteca en la Vita.
//!
//! Durante la sesión se piden al PC de una en una (como hace el PC: `COVER_REQ` → `COVER`) y se
//! guardan en `ux0:data/puente/caratulas/` por nombre del juego, así se ven también sin sesión.
//! Para la interfaz se cargan reducidas (como mucho 200×300) en un hilo aparte y solo las que se
//! están viendo, con un máximo en memoria (la Vita tiene poca).

use crate::library::{Blob, BlobAssembler, Game};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

/// Texturas a la vez como mucho (~240 KB cada una).
const MAX_TEX: usize = 40;
const MAX_W: u32 = 200;
const MAX_H: u32 = 300;

fn dir() -> PathBuf {
    PathBuf::from(std::env::var_os("PUENTE_DIR").unwrap_or_else(|| ".".into())).join("caratulas")
}

fn ruta(name: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    let h = data_encoding::HEXLOWER.encode(&Sha256::digest(name.trim().to_lowercase().as_bytes())[..8]);
    dir().join(format!("{h}.img"))
}

/// Ya hay carátula guardada (o se sabe que no hay: archivo vacío) para ese juego.
pub fn conocida(name: &str) -> bool {
    std::fs::metadata(ruta(name)).is_ok_and(|m| {
        // (si el PC no tenía, se vuelve a preguntar al cabo de un día)
        m.len() > 0 || m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < Duration::from_secs(86_400))
    })
}

fn guardar(name: &str, data: &[u8]) {
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(ruta(name), data);
    if !data.is_empty() {
        // (si ya se había intentado cargar sin éxito, que se vuelva a intentar)
        if let Some(t) = TEX.lock().unwrap().as_mut() {
            t.mapa.remove(&name.trim().to_lowercase());
        }
    }
}

/// Pide al PC las carátulas que faltan (una a la vez, con reintentos).
#[derive(Default)]
pub struct Pedidor {
    pub asm: BlobAssembler,
    actual: Option<(String, String, Instant, u8)>,
    fallidas: HashSet<String>,
}

impl Pedidor {
    /// Id del siguiente juego cuya carátula hay que pedir (o `None`).
    pub fn siguiente(&mut self, games: &[Game], now: Instant) -> Option<String> {
        if let Some((id, name, t, tries)) = &mut self.actual {
            if now - *t < Duration::from_secs(2) {
                return None;
            }
            if *tries >= 3 {
                self.fallidas.insert(id.clone());
                tracing::info!("carátula de «{name}»: sin respuesta");
                self.actual = None;
            } else {
                *t = now;
                *tries += 1;
                return Some(id.clone());
            }
        }
        let g = games.iter().find(|g| !self.fallidas.contains(&g.id) && !conocida(&g.name))?;
        self.actual = Some((g.id.clone(), g.name.clone(), now, 1));
        Some(g.id.clone())
    }

    pub fn recibido(&mut self, b: Blob, games: &[Game]) {
        let (id, data) = match b {
            Blob::Done(id, d) => (id, d),
            Blob::Missing(id) => (id, Vec::new()),
        };
        if let Some(g) = games.iter().find(|g| g.id == id) {
            guardar(&g.name, &data);
        }
        if self.actual.as_ref().is_some_and(|a| a.0 == id) {
            self.actual = None;
        }
    }
}

struct Texturas {
    /// nombre (en minúsculas) → textura (None = no hay o no se pudo leer)
    mapa: HashMap<String, Option<egui::TextureHandle>>,
    orden: VecDeque<String>,
    en_curso: HashSet<String>,
    pedir: mpsc::Sender<String>,
    hechas: mpsc::Receiver<(String, Option<egui::ColorImage>)>,
}

static TEX: Mutex<Option<Texturas>> = Mutex::new(None);

/// Suelta las texturas (la interfaz empieza de cero); se vuelven a cargar al pedirlas.
#[allow(dead_code)]
pub fn olvidar() {
    *TEX.lock().unwrap() = None;
}

fn cargar(name: &str) -> Option<egui::ColorImage> {
    let data = std::fs::read(ruta(name)).ok().filter(|d| !d.is_empty())?;
    let img = image::load_from_memory(&data).ok()?;
    let img = if img.width() > MAX_W || img.height() > MAX_H { img.thumbnail(MAX_W, MAX_H) } else { img };
    let rgba = img.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// Textura de la carátula del juego si ya está cargada; si no, la pide (aparece en otro fotograma).
pub fn textura(ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
    let key = name.trim().to_lowercase();
    let mut g = TEX.lock().unwrap();
    let t = g.get_or_insert_with(|| {
        let (ptx, prx) = mpsc::channel::<String>();
        let (htx, hrx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("caratulas".into()).stack_size(256 * 1024).spawn(move || {
            while let Ok(n) = prx.recv() {
                let img = cargar(&n);
                if htx.send((n, img)).is_err() {
                    break;
                }
            }
        });
        Texturas { mapa: HashMap::new(), orden: VecDeque::new(), en_curso: HashSet::new(), pedir: ptx, hechas: hrx }
    });
    // las que ya están decodificadas → texturas (como mucho unas pocas por fotograma)
    for _ in 0..3 {
        let Ok((n, img)) = t.hechas.try_recv() else { break };
        t.en_curso.remove(&n);
        let tex = img.map(|i| ctx.load_texture(format!("caratula-{n}"), i, egui::TextureOptions::LINEAR));
        t.mapa.insert(n.clone(), tex);
        t.orden.push_back(n);
        while t.orden.len() > MAX_TEX {
            if let Some(viejo) = t.orden.pop_front() {
                t.mapa.remove(&viejo);
            }
        }
        ctx.request_repaint();
    }
    if let Some(v) = t.mapa.get(&key) {
        return v.clone();
    }
    if !t.en_curso.contains(&key) && t.en_curso.len() < 8 {
        if std::fs::metadata(ruta(&key)).is_ok_and(|m| m.len() > 0) {
            t.en_curso.insert(key.clone());
            let _ = t.pedir.send(key);
        } else {
            // (sin archivo: no mirar el disco en cada fotograma; al guardarla se quita de aquí)
            t.mapa.insert(key, None);
        }
    }
    None
}
