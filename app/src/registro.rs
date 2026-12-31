//! Lo que el registro (puente.log) cuenta de cada partida, para poder revisarla después: cómo va el PC
//! mientras se juega y un resumen al terminar. Y qué parte del registro anterior no llegó a subirse.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::info;

/// Resumen de una partida, con los datos que se apuntan cada pocos segundos.
#[derive(Default, Clone)]
pub struct Summary {
    n: u32,
    fps: f64,
    mbps: f64,
    lat: (f64, f64),
    loss: (f64, f64),
    /// Peor hueco sin imagen (ms) y en qué segundo de la partida.
    gap: (f64, u64),
    freezes: u64,
    /// Ratos (de unos segundos) con algún tirón.
    bad: u32,
    sizes: Vec<(u32, u32)>,
    changes: u32,
}

/// Con la imagen quieta (sala de espera, menú sin nada que se mueva) se manda una cada medio segundo a
/// propósito: esos huecos no son tirones. El primero sí cuenta, porque aún no se sabe.
pub struct Gaps {
    still: bool,
}

impl Gaps {
    pub const fn new() -> Self {
        Self { still: false }
    }

    /// Un hueco entre dos imágenes: ¿cuenta como hueco de verdad?
    pub fn real(&mut self, us: u64) -> bool {
        let beat = (450_000..600_000).contains(&us);
        let real = !(beat && self.still);
        self.still = beat;
        real
    }
}

/// Un apunte: lo visto en los últimos segundos.
pub struct Tick {
    pub fps: f64,
    pub mbps: f64,
    /// Lado que ve: latencia. Lado que comparte: lo que tarda en codificar.
    pub ms: f64,
    pub loss: f64,
    pub gap_ms: f64,
    pub freezes: u64,
    pub size: (u32, u32),
}

impl Summary {
    pub fn add(&mut self, t: &Tick, at_s: u64) {
        self.n += 1;
        self.fps += t.fps;
        self.mbps += t.mbps;
        self.lat = (self.lat.0 + t.ms, self.lat.1.max(t.ms));
        self.loss = (self.loss.0 + t.loss, self.loss.1.max(t.loss));
        if t.gap_ms > self.gap.0 {
            self.gap = (t.gap_ms, at_s);
        }
        self.freezes += t.freezes;
        self.bad += (t.freezes > 0) as u32;
        if self.sizes.last() != Some(&t.size) {
            self.changes += !self.sizes.is_empty() as u32;
            self.sizes.retain(|s| *s != t.size);
            self.sizes.push(t.size);
        }
    }

    /// `ms`: qué es el tiempo apuntado («latencia» o «codificar»).
    pub fn text(&self, secs: u64, ms: &str) -> Option<String> {
        if self.n == 0 {
            return None;
        }
        let n = self.n as f64;
        let mut sizes = self.sizes.clone();
        sizes.sort();
        let sizes: Vec<String> = sizes.iter().map(|s| format!("{}x{}", s.0, s.1)).collect();
        Some(format!(
            "{} min {} s · {:.0} fps · {:.1} Mbps · {ms} {:.1} ms (peor {:.1}) · pérdida {:.1} % (peor {:.1}) · {} tirones (>100 ms) en {} de {} ratos · peor hueco {:.0} ms (a los {} min {} s) · {} cambios de resolución ({})",
            secs / 60,
            secs % 60,
            self.fps / n,
            self.mbps / n,
            self.lat.0 / n,
            self.lat.1,
            self.loss.0 / n,
            self.loss.1,
            self.freezes,
            self.bad,
            self.n,
            self.gap.0,
            self.gap.1 / 60,
            self.gap.1 % 60,
            self.changes,
            sizes.join(", ")
        ))
    }
}

/// Qué lado de la partida es este PC.
#[derive(Clone, Copy, PartialEq)]
pub enum Side {
    /// Comparte su juego.
    Host = 0,
    /// Ve el juego de otro PC.
    Client = 1,
}

static NOW: Mutex<[Option<(Instant, Summary)>; 2]> = Mutex::new([None, None]);

/// Empieza una partida (si ya había una de ese lado, sigue siendo la misma).
pub fn begin(side: Side) {
    let mut g = NOW.lock().unwrap();
    let watching = g.iter().any(|s| s.is_some());
    if g[side as usize].is_none() {
        g[side as usize] = Some((Instant::now(), Summary::default()));
        crate::pads::pad_log_reset();
        info!("partida: empieza ({})", if side == Side::Host { "este PC comparte" } else { "este PC ve a otro" });
    }
    drop(g);
    if !watching {
        let _ = std::thread::Builder::new().name("partida".into()).spawn(watch);
    }
}

pub fn tick(side: Side, t: Tick) {
    if let Some((t0, s)) = NOW.lock().unwrap()[side as usize].as_mut() {
        s.add(&t, t0.elapsed().as_secs());
    }
}

pub fn end(side: Side) {
    let Some((t0, s)) = NOW.lock().unwrap()[side as usize].take() else { return };
    let ms = if side == Side::Host { "codificar" } else { "latencia" };
    match s.text(t0.elapsed().as_secs(), ms) {
        Some(t) => info!("partida: resumen ({}): {t}", if side == Side::Host { "este PC comparte" } else { "este PC ve a otro" }),
        None => info!("partida: termina sin haber vídeo ({} s)", t0.elapsed().as_secs()),
    }
}

/// Mientras hay partida: cada 30 s, cómo va el PC (si va ahogado, el tirón no es de la red).
fn watch() {
    let mut last = usage();
    loop {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_secs(1));
            if NOW.lock().unwrap().iter().all(|s| s.is_none()) {
                return;
            }
        }
        let now = usage();
        if let (Some(a), Some(b)) = (last, now) {
            let total = b.total.saturating_sub(a.total).max(1) as f64;
            info!(
                "equipo: procesador al {:.0} % (Bridge;Gate {:.0} %) · memoria libre {:.1} de {:.1} GB",
                b.busy.saturating_sub(a.busy) as f64 * 100.0 / total,
                b.own.saturating_sub(a.own) as f64 * 100.0 / total,
                b.free as f64 / 1e9,
                b.ram as f64 / 1e9
            );
        }
        last = now;
    }
}

/// Tiempos del procesador (de todos los núcleos, en las mismas unidades) y memoria (bytes).
#[derive(Clone, Copy)]
struct Usage {
    total: u64,
    busy: u64,
    own: u64,
    free: u64,
    ram: u64,
}

#[cfg(windows)]
fn usage() -> Option<Usage> {
    use windows::Win32::{
        Foundation::FILETIME,
        System::{
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes},
        },
    };
    let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    let (mut created, mut exited, mut own_k, mut own_u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut own_k, &mut own_u).ok()?;
        GlobalMemoryStatusEx(&mut m).ok()?;
    }
    // (el tiempo del núcleo incluye el de no hacer nada)
    let total = v(kernel) + v(user);
    Some(Usage { total, busy: total.saturating_sub(v(idle)), own: v(own_k) + v(own_u), free: m.ullAvailPhys, ram: m.ullTotalPhys })
}

#[cfg(not(windows))]
fn usage() -> Option<Usage> {
    None
}

/// Memoria libre del PC (bytes).
#[cfg(windows)]
pub fn free_memory() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m) }.ok()?;
    Some(m.ullAvailPhys)
}

/// Junto a puente.log: cuántos bytes suyos se han subido ya (solo en los PCs autorizados).
pub const UPLOADED: &str = "puente-subido.txt";

/// Del registro anterior, las líneas que hay que conservar en el nuevo: si este PC sube los suyos, todo lo
/// que faltó por subir (con un tope); y siempre, las 40 últimas. Sin lo que él copió del anterior.
pub fn keep(prev: &[u8], uploaded: Option<usize>) -> Vec<String> {
    const MAX: usize = 3_000_000;
    let own = |b: &[u8]| -> Vec<String> { String::from_utf8_lossy(b).lines().filter(|l| !l.starts_with("  | ") && !l.starts_with("  ! ") && !l.starts_with("——")).map(str::to_string).collect() };
    let all = own(prev);
    let mut n = 40;
    if let Some(up) = uploaded {
        // (si el archivo es más corto que lo subido, no es el mismo: entero)
        let from = if up <= prev.len() { up } else { 0 };
        n = n.max(own(&prev[from.max(prev.len().saturating_sub(MAX))..]).len());
    }
    all[all.len().saturating_sub(n)..].to_vec()
}

/// Para subir: tal cual si cabe de sobra; si es grande, comprimido en un zip (el servidor lo abre).
pub fn pack(name: &str, data: Vec<u8>) -> Vec<u8> {
    if data.len() < 200_000 || !name.ends_with(".log") {
        return data;
    }
    let zipped = (|| -> anyhow::Result<Vec<u8>> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        z.start_file(name, zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated))?;
        z.write_all(&data)?;
        Ok(z.finish()?.into_inner())
    })();
    match zipped {
        Ok(z) if z.len() <= 1_000_000 => z,
        // (no cabe ni así: el final)
        _ => data[data.len().saturating_sub(1_000_000)..].to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_imagen_quieta_no_son_tirones() {
        let mut g = Gaps::new();
        assert!(g.real(16_000));
        assert!(g.real(510_000), "el primero puede ser de verdad");
        assert!(!g.real(505_000) && !g.real(520_000));
        assert!(g.real(1_300_000), "uno largo cuenta siempre");
        assert!(g.real(16_000) && g.real(130_000) && g.real(500_000));
    }

    #[test]
    fn el_resumen_junta_los_ratos() {
        let mut s = Summary::default();
        assert!(s.text(3, "latencia").is_none());
        let t = |gap_ms, freezes, size| Tick { fps: 60.0, mbps: 2.0, ms: 20.0, loss: 1.0, gap_ms, freezes, size };
        s.add(&t(30.0, 0, (1280, 720)), 10);
        s.add(&t(400.0, 2, (640, 360)), 70);
        s.add(&t(50.0, 0, (1280, 720)), 80);
        let x = s.text(95, "latencia").unwrap();
        assert!(x.starts_with("1 min 35 s · 60 fps · 2.0 Mbps · latencia 20.0 ms"), "{x}");
        assert!(x.contains("2 tirones (>100 ms) en 1 de 3 ratos · peor hueco 400 ms (a los 1 min 10 s)"), "{x}");
        assert!(x.ends_with("2 cambios de resolución (640x360, 1280x720)"), "{x}");
    }

    #[test]
    fn se_conserva_lo_que_no_se_subio() {
        let line = |i: usize| format!("línea {i}\n");
        let prev: String = std::iter::once("  | vieja\n—— registro nuevo ——\n".to_string()).chain((0..500).map(line)).collect();
        let b = prev.as_bytes();
        assert_eq!(keep(b, None).len(), 40);
        assert_eq!(keep(b, Some(b.len())).len(), 40);
        assert_eq!(keep(b, Some(0)).len(), 500);
        assert_eq!(keep(b, Some(b.len() + 9)).len(), 500);
        let up = prev.find("línea 200\n").unwrap();
        let k = keep(b, Some(up));
        assert_eq!((k.len(), k[0].as_str()), (300, "línea 200"));
        assert!(keep(b"", Some(0)).is_empty());
    }

    #[test]
    fn un_registro_grande_se_comprime() {
        let big = b"2026-12-23T12:24:13.6Z  INFO 60 fps\n".repeat(60_000);
        let z = pack("puente.log", big.clone());
        assert!(z.starts_with(b"PK") && z.len() < 1_000_000);
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(z)).unwrap();
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut a.by_index(0).unwrap(), &mut out).unwrap();
        assert_eq!(out, big);
        assert_eq!(pack("puente.log", b"poco".to_vec()), b"poco");
    }
}
