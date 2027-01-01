//! Efectos de sonido de la interfaz (§5 de spec-egui.md), portado de `diseno/menu/p5/lib/sfx.js`.
//! - Mismo mapa de nombres y volúmenes (maestro 0,38).
//! - Por defecto, sintetizados (objeto SYN del prototipo).
//! - Los sonidos van dentro del programa (`assets/sonidos/<nombre>.wav`; uso privado, no se publica).
//! - Si en la carpeta de datos hay `sonidos/<nombre>.wav`, ese archivo tiene prioridad.
//!
//! Se mezcla en un hilo de audio propio (cpal) que se abre al primer sonido.

use eframe::egui;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

const RATE: u32 = 48_000;
const MASTER: f32 = 0.38;

static ON: AtomicBool = AtomicBool::new(true);
/// Volumen general 0..1 (Ajustes › Interfaz › Sonido; 1 = el 0,38 del maestro).
static VOL: Mutex<f32> = Mutex::new(0.6);
/// Volumen de los sonidos de la interfaz (relativo al general).
static UI_VOL: Mutex<f32> = Mutex::new(0.7);
/// Sonido al pasar el ratón por algo que se puede pulsar.
static HOVER: AtomicBool = AtomicBool::new(true);
/// Sonidos de avisos, mensajes, medallas y niveles.
static NOTICES: AtomicBool = AtomicBool::new(true);
/// Sonido de navegación: 0 = suave, 1 = grave, 2 = original.
static NAV: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Aplica los ajustes de sonido del perfil (se llama cada fotograma; solo guarda valores).
pub fn apply(vol: f32, ui_vol: f32, hover: bool, notices: bool, nav: u8) {
    *VOL.lock().unwrap() = vol.clamp(0.0, 1.0);
    *UI_VOL.lock().unwrap() = ui_vol.clamp(0.0, 1.0);
    HOVER.store(hover, Ordering::Relaxed);
    NOTICES.store(notices, Ordering::Relaxed);
    NAV.store(nav.min(2), Ordering::Relaxed);
}

/// Avisos, mensajes y logros: se oyen aunque los sonidos de la interfaz estén apagados.
fn is_notice(name: &str) -> bool {
    matches!(name, "aviso" | "aviso_urgente" | "msg_recibido" | "msg_enviado" | "medalla_bronce" | "medalla_plata" | "medalla_oro" | "nivel" | "rango")
}

pub fn set_on(v: bool) {
    ON.store(v, Ordering::Relaxed);
    if v {
        play("interruptor");
    }
}
/// Enciende o apaga sin el «clic» del interruptor (al arrancar).
pub fn set_on_quiet(v: bool) {
    ON.store(v, Ordering::Relaxed);
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}
pub fn set_volume(v: f32) {
    *VOL.lock().unwrap() = v.clamp(0.0, 1.0);
}

/// Sonido de prueba de Ajustes (suena aunque la interfaz esté en silencio).
pub fn test() {
    push("confirmar".into(), 0.0, 1.0, true);
}

struct Voice {
    name: String,
    buf: Arc<Vec<f32>>,
    pos: f64,
    rate: f64,
    vol: f32,
    /// muestras (a 48 kHz) de espera antes de empezar
    wait: f64,
}

struct Mixer {
    voices: Mutex<Vec<Voice>>,
    files: Mutex<HashMap<String, Option<Arc<Vec<f32>>>>>,
}

fn mixer() -> Option<&'static Mixer> {
    // (sin altavoz al primer sonido no se queda mudo para siempre: se vuelve a probar cada 20 s)
    static M: OnceLock<&'static Mixer> = OnceLock::new();
    static TRIED: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if let Some(m) = M.get() {
        return Some(*m);
    }
    let mut t = TRIED.lock().unwrap();
    if let Some(m) = M.get() {
        return Some(*m);
    }
    if t.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(20)) {
        return None;
    }
    *t = Some(std::time::Instant::now());
    let made = (|| {
        let m: &'static Mixer = Box::leak(Box::new(Mixer { voices: Mutex::new(Vec::new()), files: Mutex::new(HashMap::new()) }));
        // el stream de cpal vive en su propio hilo (en Windows no es Send)
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("sfx".into())
            .spawn(move || match open(m) {
                Ok(s) => {
                    let _ = tx.send(true);
                    let _keep = s;
                    loop {
                        std::thread::park();
                    }
                }
                Err(e) => {
                    tracing::warn!("sfx: sin altavoz ({e:#})");
                    let _ = tx.send(false);
                }
            })
            .ok()?;
        rx.recv().ok().filter(|ok| *ok).map(|_| m)
    })();
    made.map(|m| *M.get_or_init(|| m))
}

fn open(m: &'static Mixer) -> anyhow::Result<cpal::Stream> {
    use anyhow::Context;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let dev = cpal::default_host().default_output_device().context("no hay altavoz")?;
    let cfg = dev.default_output_config().context("formato del altavoz")?.config();
    let ch = cfg.channels as usize;
    let step = RATE as f64 / cfg.sample_rate as f64;
    let s = dev
        .build_output_stream(
            cfg,
            move |data: &mut [f32], _| {
                data.fill(0.0);
                let mut vs = m.voices.lock().unwrap();
                if vs.is_empty() {
                    return;
                }
                let master = MASTER * *VOL.lock().unwrap();
                for frame in data.chunks_mut(ch) {
                    let mut acc = 0.0f32;
                    for v in vs.iter_mut() {
                        if v.wait > 0.0 {
                            v.wait -= step;
                            continue;
                        }
                        let i = v.pos as usize;
                        if i + 1 < v.buf.len() {
                            let f = (v.pos - i as f64) as f32;
                            acc += (v.buf[i] + (v.buf[i + 1] - v.buf[i]) * f) * v.vol;
                        }
                        v.pos += v.rate * step;
                    }
                    // (limitador suave: varios sonidos a la vez no saturan)
                    let x = acc * master;
                    let o = if x.abs() < 0.6 { x } else { x.signum() * (0.6 + 0.4 * ((x.abs() - 0.6) / 0.4).tanh()) };
                    for s in frame.iter_mut() {
                        *s = o;
                    }
                }
                vs.retain(|v| v.wait > 0.0 || (v.pos as usize) + 1 < v.buf.len());
            },
            |e| tracing::warn!("sfx: {e}"),
            None,
        )
        .context("abrir el altavoz")?;
    s.play().context("iniciar sonido")?;
    Ok(s)
}

/// Último sonido de navegación por tecla (para no repetirlo si la acción también suena).
static LAST_KEY: Mutex<Option<Instant>> = Mutex::new(None);

/// Suena `name` (con retraso opcional en segundos y volumen relativo).
pub fn play_ex(name: &str, delay: f32, vol: f32) {
    // (las pestañas suenan igual que el resto de la navegación)
    let name = if name == "pestana" { "mover" } else { name };
    if name == "mover" {
        *LAST_MOVER.lock().unwrap() = Some(Instant::now());
    }
    let notice = is_notice(name);
    // (SFX apagado: nada, tampoco los avisos ni el chat; con SFX encendido, los avisos tienen su propio interruptor)
    if !on() || notice && !NOTICES.load(Ordering::Relaxed) {
        return;
    }
    // el mismo sonido muy seguido (rueda, teclas repetidas) satura: separación mínima
    {
        static LAST: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
        let mut g = LAST.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap();
        let gap = if matches!(name, "mover" | "tic" | "tecleo_nombre" | "tecleo_sub" | "cuenta") { 70 } else { 40 };
        if delay <= 0.0 && g.get(name).is_some_and(|t| t.elapsed().as_millis() < gap) {
            return;
        }
        g.insert(name.to_string(), Instant::now());
    }
    let v = if notice { vol } else { vol * *UI_VOL.lock().unwrap() };
    push(name.to_string(), delay, v, false);
}

fn push(name: String, delay: f32, vol: f32, _test: bool) {
    // la síntesis y la lectura de archivos, fuera del hilo de la interfaz
    std::thread::spawn(move || {
        let Some(m) = mixer() else { return };
        let nav = NAV.load(Ordering::Relaxed);
        let (buf, rate) = if name == "mover" {
            match nav {
                0 => (synth_cached(m, "mover_suave"), 1.0),
                1 => (file(m, "mover").unwrap_or_else(|| Arc::new(synth("mover"))), 0.72),
                _ => (file(m, "mover").unwrap_or_else(|| Arc::new(synth("mover"))), 1.0),
            }
        } else {
            let rate = if matches!(name.as_str(), "glitch" | "cuenta") { 0.9 + rand::random::<f64>() * 0.2 } else { 1.0 };
            (file(m, &name).unwrap_or_else(|| Arc::new(synth(&name))), rate)
        };
        let mut vs = m.voices.lock().unwrap();
        // como mucho 2 copias del mismo sonido y 10 en total: se quita la más vieja
        if vs.iter().filter(|v| v.name == name).count() >= 2 {
            if let Some(i) = vs.iter().position(|v| v.name == name) {
                vs.remove(i);
            }
        }
        if vs.len() >= 10 {
            vs.remove(0);
        }
        vs.push(Voice { name, buf, pos: 0.0, rate, vol, wait: (delay.max(0.0) * RATE as f32) as f64 });
    });
}

/// Sonido sintetizado guardado (para no volver a generarlo en cada pulsación).
fn synth_cached(m: &Mixer, name: &str) -> Arc<Vec<f32>> {
    let mut g = m.files.lock().unwrap();
    if let Some(Some(v)) = g.get(name) {
        return v.clone();
    }
    let v = Arc::new(synth(name));
    g.insert(name.to_string(), Some(v.clone()));
    v
}

pub fn play(name: &str) {
    play_ex(name, 0.0, 1.0)
}

static LAST_MOVER: Mutex<Option<Instant>> = Mutex::new(None);

/// «mover» al pasar el ratón por algo clicable, salvo que la pantalla ya lo haya tocado (al elegir).
pub fn hover() {
    if !HOVER.load(Ordering::Relaxed) {
        return;
    }
    if LAST_MOVER.lock().unwrap().is_some_and(|t| t.elapsed().as_millis() < 120) {
        return;
    }
    play("mover");
}

/// Sonido de navegación disparado por una tecla (flechas, Enter, Esc, Q/E…).
pub fn key(name: &str) {
    *LAST_KEY.lock().unwrap() = Some(Instant::now());
    play(name);
}

/// Sonido de una acción de navegación, salvo que acabe de sonar por la tecla (150 ms).
pub fn nav(name: &str) {
    if LAST_KEY.lock().unwrap().is_some_and(|t| t.elapsed().as_millis() < 150) {
        return;
    }
    play(name);
}

/// Toca los sonidos de las teclas comunes de este fotograma (§5.1).
pub fn keys(ctx: &egui::Context) {
    use egui::Key::*;
    // (escribiendo en un cuadro de texto, Q, E, Retroceso… son letras, no navegación)
    if ctx.text_edit_focused() {
        return;
    }
    let k = ctx.input(|i| {
        let mut out = None;
        for e in &i.events {
            if let egui::Event::Key { key, pressed: true, repeat, .. } = e {
                if *repeat && !matches!(key, ArrowUp | ArrowDown) {
                    continue;
                }
                out = match key {
                    ArrowUp | ArrowDown | ArrowLeft | ArrowRight => Some("mover"),
                    Enter => Some("confirmar"),
                    Escape | Backspace => Some("volver"),
                    Tab | Q | E => Some("pestana"),
                    _ => out,
                };
            }
        }
        out
    });
    if let Some(n) = k {
        key(n);
    }
}

/// Archivo propio en `<datos>/sonidos/<nombre>.wav` (se lee una vez).
fn file(m: &Mixer, name: &str) -> Option<Arc<Vec<f32>>> {
    let mut g = m.files.lock().unwrap();
    if let Some(v) = g.get(name) {
        return v.clone();
    }
    let path = crate::store::Store::open().ok().map(|s| s.dir().join("sonidos").join(format!("{name}.wav")));
    let v = path.and_then(|p| std::fs::read(p).ok()).and_then(|b| wav(&b)).or_else(|| embedded(name).and_then(wav)).map(Arc::new);
    if v.is_some() {
        tracing::info!("sfx: «{name}» desde archivo propio");
    }
    g.insert(name.to_string(), v.clone());
    v
}

/// Sonidos incluidos en el programa.
fn embedded(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "abrir" => include_bytes!("../../../assets/sonidos/abrir.wav"),
        "aviso" => include_bytes!("../../../assets/sonidos/aviso.wav"),
        "aviso_urgente" => include_bytes!("../../../assets/sonidos/aviso_urgente.wav"),
        "barrido" => include_bytes!("../../../assets/sonidos/barrido.wav"),
        "barrido_vuelta" => include_bytes!("../../../assets/sonidos/barrido_vuelta.wav"),
        "bsod" => include_bytes!("../../../assets/sonidos/bsod.wav"),
        "cerrar" => include_bytes!("../../../assets/sonidos/cerrar.wav"),
        "conectar" => include_bytes!("../../../assets/sonidos/conectar.wav"),
        "confirmar" => include_bytes!("../../../assets/sonidos/confirmar.wav"),
        "cuenta" => include_bytes!("../../../assets/sonidos/cuenta.wav"),
        "desconectar" => include_bytes!("../../../assets/sonidos/desconectar.wav"),
        "encaje" => include_bytes!("../../../assets/sonidos/encaje.wav"),
        "engranaje" => include_bytes!("../../../assets/sonidos/engranaje.wav"),
        "enviar" => include_bytes!("../../../assets/sonidos/enviar.wav"),
        "error" => include_bytes!("../../../assets/sonidos/error.wav"),
        "glitch" => include_bytes!("../../../assets/sonidos/glitch.wav"),
        "glitch_fuerte" => include_bytes!("../../../assets/sonidos/glitch_fuerte.wav"),
        "golpe" => include_bytes!("../../../assets/sonidos/golpe.wav"),
        "interruptor" => include_bytes!("../../../assets/sonidos/interruptor.wav"),
        "medalla_bronce" => include_bytes!("../../../assets/sonidos/medalla_bronce.wav"),
        "medalla_oro" => include_bytes!("../../../assets/sonidos/medalla_oro.wav"),
        "medalla_plata" => include_bytes!("../../../assets/sonidos/medalla_plata.wav"),
        "mover" => include_bytes!("../../../assets/sonidos/mover.wav"),
        "msg_enviado" => include_bytes!("../../../assets/sonidos/msg_enviado.wav"),
        "msg_recibido" => include_bytes!("../../../assets/sonidos/msg_recibido.wav"),
        "nivel" => include_bytes!("../../../assets/sonidos/nivel.wav"),
        "pantallazo" => include_bytes!("../../../assets/sonidos/pantallazo.wav"),
        "pestana" => include_bytes!("../../../assets/sonidos/pestana.wav"),
        "rango" => include_bytes!("../../../assets/sonidos/rango.wav"),
        "revelar" => include_bytes!("../../../assets/sonidos/revelar.wav"),
        "sello" => include_bytes!("../../../assets/sonidos/sello.wav"),
        "tecleo_nombre" => include_bytes!("../../../assets/sonidos/tecleo_nombre.wav"),
        "tecleo_sub" => include_bytes!("../../../assets/sonidos/tecleo_sub.wav"),
        "tele" => include_bytes!("../../../assets/sonidos/tele.wav"),
        "tele_off" => include_bytes!("../../../assets/sonidos/tele_off.wav"),
        "tic" => include_bytes!("../../../assets/sonidos/tic.wav"),
        "volver" => include_bytes!("../../../assets/sonidos/volver.wav"),
        "xp" => include_bytes!("../../../assets/sonidos/xp.wav"),
        _ => return None,
    })
}

/// WAV PCM 16/24 bits o float 32 → mono a 48 kHz.
pub fn wav(b: &[u8]) -> Option<Vec<f32>> {
    if b.len() < 12 || &b[0..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut fmt, mut data) = (None, None);
    let mut i = 12;
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let body = b.get(i + 8..(i + 8 + len).min(b.len()))?;
        match id {
            b"fmt " if body.len() >= 16 => fmt = Some(body),
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    let (fmt, data) = (fmt?, data?);
    let tag = u16::from_le_bytes([fmt[0], fmt[1]]);
    let ch = u16::from_le_bytes([fmt[2], fmt[3]]).max(1) as usize;
    let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
    let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
    let bps = (bits / 8) as usize;
    if bps == 0 || rate == 0 {
        return None;
    }
    let float = tag == 3 || (tag == 0xFFFE && bits == 32 && fmt.len() >= 26 && fmt[24] == 3);
    let mut mono = Vec::with_capacity(data.len() / (bps * ch));
    for f in data.chunks_exact(bps * ch) {
        let mut acc = 0.0;
        for c in f.chunks_exact(bps) {
            acc += match (bps, float) {
                (2, _) => i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0,
                (3, _) => (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0,
                (4, true) => f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                (4, false) => i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0,
                (1, _) => (c[0] as f32 - 128.0) / 128.0,
                _ => 0.0,
            };
        }
        mono.push(acc / ch as f32);
    }
    if rate == RATE {
        return Some(mono);
    }
    let step = rate as f64 / RATE as f64;
    let n = (mono.len() as f64 / step) as usize;
    Some(
        (0..n)
            .map(|k| {
                let p = k as f64 * step;
                let i = p as usize;
                let f = (p - i as f64) as f32;
                let a = mono[i.min(mono.len() - 1)];
                let b = mono[(i + 1).min(mono.len() - 1)];
                a + (b - a) * f
            })
            .collect(),
    )
}

// ------------------------------------------------------------------ síntesis (SYN del prototipo)
#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Square,
    Triangle,
    Saw,
}

#[derive(Clone, Copy)]
enum Filt {
    Band,
    Low,
    High,
}

/// Lienzo de síntesis: suma de osciladores y ruidos filtrados, como Web Audio.
struct Syn {
    out: Vec<f32>,
}

/// Envolvente exponencial de Web Audio: 0,0001 → v en `a`, → 0,0001 en `d`.
fn env(x: f32, a: f32, d: f32, v: f32) -> f32 {
    const LO: f32 = 0.0001;
    if x < 0.0 {
        0.0
    } else if x < a {
        LO * (v / LO).powf(x / a)
    } else if x < a + d {
        v * (LO / v).powf((x - a) / d)
    } else {
        0.0
    }
}

impl Syn {
    fn new() -> Self {
        Self { out: Vec::new() }
    }
    fn ensure(&mut self, end: f32) {
        let n = ((end + 0.06) * RATE as f32) as usize;
        if self.out.len() < n {
            self.out.resize(n, 0.0);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn osc(&mut self, w: Wave, f0: f32, f1: f32, t: f32, a: f32, d: f32, v: f32) {
        self.ensure(t + a + d);
        let s0 = (t * RATE as f32) as usize;
        let n = ((a + d + 0.05) * RATE as f32) as usize;
        let mut ph = 0.0f32;
        for k in 0..n {
            let x = k as f32 / RATE as f32;
            let f = if f0 == f1 { f0 } else { f0 * (f1 / f0).powf((x / (a + d)).min(1.0)) };
            ph = (ph + f / RATE as f32).fract();
            let y = match w {
                Wave::Sine => (ph * TAU).sin(),
                Wave::Square => {
                    if ph < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Wave::Triangle => 1.0 - 4.0 * (ph - 0.5).abs(),
                Wave::Saw => 2.0 * ph - 1.0,
            };
            if let Some(o) = self.out.get_mut(s0 + k) {
                *o += y * env(x, a, d, v);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn noise(&mut self, t: f32, d: f32, f0: f32, f1: f32, q: f32, v: f32, kind: Filt, a: f32) {
        self.ensure(t + a + d);
        let s0 = (t * RATE as f32) as usize;
        let n = ((a + d + 0.05) * RATE as f32) as usize;
        let (mut x1, mut x2, mut y1, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut c = [0.0f32; 5];
        let mut seed = rand::random::<u32>() | 1;
        for k in 0..n {
            let x = k as f32 / RATE as f32;
            if k % 32 == 0 {
                let f = (f0 * (f1 / f0).powf((x / d).min(1.0))).min(RATE as f32 * 0.45);
                c = biquad(kind, f, q.max(0.0001));
            }
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let w = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
            let y = c[0] * w + c[1] * x1 + c[2] * x2 - c[3] * y1 - c[4] * y2;
            x2 = x1;
            x1 = w;
            y2 = y1;
            y1 = y;
            if let Some(o) = self.out.get_mut(s0 + k) {
                *o += y * env(x, a, d, v);
            }
        }
    }
}

/// Coeficientes RBJ normalizados [b0, b1, b2, a1, a2].
fn biquad(kind: Filt, f: f32, q: f32) -> [f32; 5] {
    let w0 = TAU * f / RATE as f32;
    let (s, c) = w0.sin_cos();
    let alpha = s / (2.0 * q);
    let (b0, b1, b2) = match kind {
        Filt::Band => (alpha, 0.0, -alpha),
        Filt::Low => ((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0),
        Filt::High => ((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0),
    };
    let a0 = 1.0 + alpha;
    [b0 / a0, b1 / a0, b2 / a0, (-2.0 * c) / a0, (1.0 - alpha) / a0]
}

fn rnd() -> f32 {
    rand::random::<f32>()
}

/// Un sonido sintetizado por nombre (si no existe, `tic`).
pub fn synth(name: &str) -> Vec<f32> {
    use Filt::*;
    use Wave::*;
    let mut s = Syn::new();
    fn golpe(s: &mut Syn, t: f32) {
        s.osc(Sine, 140.0, 45.0, t, 0.002, 0.25, 0.7);
        s.noise(t, 0.09, 1800.0, 400.0, 0.7, 0.35, Low, 0.004);
    }
    fn barrido(s: &mut Syn, t: f32) {
        s.noise(t, 0.32, 600.0, 7000.0, 0.7, 0.32, Band, 0.08);
    }
    fn plata(s: &mut Syn, t: f32) {
        for (i, f) in [1400.0, 2100.0].into_iter().enumerate() {
            s.osc(Triangle, f, f, t + i as f32 * 0.06, 0.002, 0.35, 0.16);
        }
        s.osc(Sine, 4200.0, 4200.0, t + 0.06, 0.002, 0.3, 0.05);
    }
    fn glitch(s: &mut Syn, t: f32) {
        for _ in 0..7 {
            let d = rnd() * 0.25;
            s.osc(Square, 80.0 + rnd() * 2000.0, 60.0 + rnd() * 3000.0, t + d, 0.001, 0.02 + rnd() * 0.05, 0.08);
        }
        s.noise(t, 0.3, 400.0, 8000.0, 0.5, 0.16, Band, 0.002);
    }
    let t = 0.0;
    match name {
        "mover_suave" => {
            // clic grave y corto, sin ruido (el «mover» original era muy agudo)
            s.osc(Sine, 880.0, 560.0, t, 0.003, 0.05, 0.32);
            s.osc(Triangle, 440.0, 330.0, t, 0.003, 0.04, 0.12);
        }
        "mover" => {
            s.osc(Square, 2400.0, 1800.0, t, 0.002, 0.035, 0.26);
            s.noise(t, 0.03, 7000.0, 5000.0, 4.0, 0.26, Band, 0.004);
        }
        "confirmar" => {
            s.osc(Square, 1300.0, 2600.0, t, 0.002, 0.06, 0.26);
            s.osc(Triangle, 650.0, 1300.0, t + 0.01, 0.002, 0.09, 0.32);
            s.noise(t, 0.12, 2000.0, 9000.0, 0.8, 0.3, Band, 0.004);
        }
        "volver" => {
            s.osc(Square, 1600.0, 700.0, t, 0.002, 0.07, 0.24);
            s.noise(t, 0.12, 6000.0, 1200.0, 0.8, 0.3, Band, 0.004);
        }
        "pestana" => {
            s.osc(Square, 1900.0, 1900.0, t, 0.002, 0.025, 0.2);
            s.osc(Square, 2500.0, 2500.0, t + 0.04, 0.002, 0.025, 0.2);
            s.noise(t, 0.08, 3000.0, 8000.0, 1.0, 0.2, Band, 0.004);
        }
        "interruptor" => {
            s.osc(Square, 900.0, 600.0, t, 0.001, 0.03, 0.18);
            s.noise(t, 0.04, 2500.0, 1500.0, 3.0, 0.16, Band, 0.004);
        }
        "barrido" => barrido(&mut s, t),
        "barrido_vuelta" => s.noise(t, 0.3, 7000.0, 500.0, 0.7, 0.3, Band, 0.06),
        "golpe" => golpe(&mut s, t),
        "sello" => {
            s.osc(Sine, 220.0, 70.0, t, 0.001, 0.14, 0.6);
            s.noise(t, 0.06, 3000.0, 900.0, 0.8, 0.45, Low, 0.001);
            s.osc(Square, 3200.0, 3200.0, t + 0.005, 0.001, 0.02, 0.06);
        }
        "cuenta" => s.osc(Triangle, 1800.0 + rnd() * 200.0, 1800.0, t, 0.001, 0.02, 0.08),
        "xp" => {
            s.osc(Triangle, 880.0, 1760.0, t, 0.003, 0.12, 0.14);
            s.osc(Sine, 1320.0, 2640.0, t + 0.05, 0.003, 0.12, 0.1);
        }
        "nivel" => {
            for (i, f) in [523.0, 659.0, 784.0, 1047.0].into_iter().enumerate() {
                s.osc(Square, f, f, t + i as f32 * 0.07, 0.004, 0.16, 0.09);
            }
            s.noise(t, 0.5, 1500.0, 9000.0, 0.7, 0.14, Band, 0.05);
            golpe(&mut s, t + 0.28);
        }
        "rango" => {
            barrido(&mut s, t);
            golpe(&mut s, t + 0.3);
            for (i, f) in [392.0, 523.0, 659.0, 784.0, 1047.0].into_iter().enumerate() {
                s.osc(Saw, f, f, t + 0.32 + i as f32 * 0.05, 0.004, 0.5, 0.05);
            }
            s.osc(Sine, 1568.0, 1568.0, t + 0.6, 0.01, 0.9, 0.06);
        }
        "medalla_bronce" => {
            s.osc(Triangle, 1200.0, 1200.0, t, 0.002, 0.25, 0.18);
            s.osc(Sine, 2400.0, 2400.0, t, 0.002, 0.18, 0.06);
        }
        "medalla_plata" => plata(&mut s, t),
        "medalla_oro" => {
            for (i, f) in [1047.0, 1319.0, 1568.0, 2093.0].into_iter().enumerate() {
                s.osc(Triangle, f, f, t + i as f32 * 0.06, 0.002, 0.5, 0.14);
            }
            s.noise(t + 0.1, 0.6, 6000.0, 12000.0, 1.0, 0.08, High, 0.02);
        }
        "revelar" => {
            s.noise(t, 0.5, 300.0, 4000.0, 1.2, 0.2, Band, 0.3);
            golpe(&mut s, t + 0.5);
            plata(&mut s, t + 0.52);
        }
        "aviso" => {
            s.osc(Square, 1568.0, 1568.0, t, 0.003, 0.07, 0.1);
            s.osc(Square, 2093.0, 2093.0, t + 0.08, 0.003, 0.12, 0.1);
        }
        "aviso_urgente" => {
            for d in [0.0, 0.14] {
                s.osc(Square, 1760.0, 1760.0, t + d, 0.002, 0.06, 0.14);
                s.osc(Square, 1320.0, 1320.0, t + d + 0.06, 0.002, 0.06, 0.14);
            }
        }
        "error" => {
            s.osc(Square, 220.0, 180.0, t, 0.002, 0.09, 0.2);
            s.osc(Square, 220.0, 160.0, t + 0.11, 0.002, 0.14, 0.2);
        }
        "teclear" | "tecleo_nombre" | "tecleo_sub" => {
            s.osc(Square, 2800.0 + rnd() * 800.0, 2400.0, t, 0.001, 0.012, 0.05);
            s.noise(t, 0.02, 5000.0, 4000.0, 3.0, 0.06, Band, 0.004);
        }
        "glitch" => glitch(&mut s, t),
        "glitch_fuerte" => {
            for i in 0..10 {
                glitch(&mut s, t + i as f32 * 0.04);
            }
            golpe(&mut s, t);
        }
        "conectar" => {
            s.osc(Sine, 660.0, 660.0, t, 0.003, 0.08, 0.16);
            s.osc(Sine, 990.0, 990.0, t + 0.09, 0.003, 0.2, 0.16);
            s.noise(t, 0.2, 1500.0, 6000.0, 1.0, 0.08, Band, 0.004);
        }
        "desconectar" => {
            s.osc(Sine, 990.0, 990.0, t, 0.003, 0.08, 0.16);
            s.osc(Sine, 520.0, 520.0, t + 0.09, 0.003, 0.25, 0.16);
        }
        "abrir" => {
            s.noise(t, 0.22, 800.0, 5000.0, 0.9, 0.22, Band, 0.03);
            s.osc(Square, 1200.0, 2400.0, t + 0.12, 0.002, 0.05, 0.08);
        }
        "cerrar" => {
            s.noise(t, 0.2, 5000.0, 700.0, 0.9, 0.2, Band, 0.02);
            s.osc(Square, 1800.0, 900.0, t + 0.1, 0.002, 0.05, 0.08);
        }
        "pantallazo" => {
            s.osc(Sine, 60.0, 40.0, t, 0.002, 0.5, 0.5);
            s.noise(t, 0.4, 200.0, 120.0, 0.5, 0.3, Low, 0.001);
        }
        "encaje" => {
            golpe(&mut s, t);
            s.osc(Square, 3000.0, 1200.0, t, 0.001, 0.08, 0.1);
            s.noise(t, 0.5, 9000.0, 3000.0, 1.0, 0.1, High, 0.001);
        }
        "latido" => {
            s.osc(Sine, 90.0, 50.0, t, 0.004, 0.12, 0.35);
            s.osc(Sine, 90.0, 50.0, t + 0.22, 0.004, 0.1, 0.22);
        }
        "enviar" | "msg_enviado" => {
            s.noise(t, 0.25, 1200.0, 9000.0, 0.8, 0.2, Band, 0.02);
            s.osc(Triangle, 1100.0, 2200.0, t + 0.05, 0.002, 0.12, 0.1);
        }
        "msg_recibido" => {
            s.osc(Triangle, 1760.0, 1760.0, t, 0.002, 0.08, 0.14);
            s.osc(Triangle, 1320.0, 1320.0, t + 0.07, 0.002, 0.12, 0.12);
        }
        "engranaje" => {
            // carraca: clics que se aceleran
            let mut x = 0.0;
            for i in 0..18 {
                s.osc(Square, 2600.0, 1800.0, x, 0.001, 0.012, 0.12);
                s.noise(x, 0.02, 4000.0, 2500.0, 3.0, 0.1, Band, 0.001);
                x += 0.07 - i as f32 * 0.0025;
            }
            golpe(&mut s, x);
        }
        "tele" => {
            s.osc(Sine, 15_600.0, 15_600.0, t, 0.05, 1.2, 0.03);
            s.noise(t, 0.6, 300.0, 6000.0, 0.6, 0.25, Band, 0.01);
        }
        "tele_off" => {
            s.osc(Sine, 400.0, 30.0, t, 0.002, 0.3, 0.4);
            s.noise(t, 0.25, 8000.0, 300.0, 0.7, 0.3, Band, 0.001);
        }
        "bsod" => {
            // audio atascado: el mismo trocito repetido
            let mut piece = Syn::new();
            piece.osc(Saw, 220.0, 230.0, 0.0, 0.002, 0.06, 0.3);
            piece.noise(0.0, 0.06, 900.0, 1200.0, 0.8, 0.25, Band, 0.002);
            let p = piece.out;
            let len = (0.07 * RATE as f32) as usize;
            for r in 0..28 {
                for (k, v) in p.iter().take(len).enumerate() {
                    let i = r * len + k;
                    if s.out.len() <= i {
                        s.out.resize(i + 1, 0.0);
                    }
                    s.out[i] += v;
                }
            }
        }
        _ => s.osc(Square, 3200.0, 3000.0, t, 0.001, 0.015, 0.07),
    }
    s.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_suenan() {
        for n in ["mover", "confirmar", "volver", "pestana", "interruptor", "barrido", "barrido_vuelta", "golpe", "sello", "tic", "cuenta", "xp", "nivel", "rango", "medalla_bronce", "medalla_plata", "medalla_oro", "revelar", "aviso", "aviso_urgente", "error", "teclear", "glitch", "glitch_fuerte", "conectar", "desconectar", "abrir", "cerrar", "pantallazo", "encaje", "latido", "enviar", "msg_recibido", "engranaje", "tele", "tele_off", "bsod"] {
            let b = synth(n);
            let peak = b.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(!b.is_empty() && peak > 0.01 && peak.is_finite(), "{n}: {peak}");
            assert!(b.len() < RATE as usize * 4, "{n} demasiado largo");
        }
    }

    #[test]
    fn lee_wav() {
        // 16 bits estéreo a 24 kHz → mono a 48 kHz (el doble de muestras)
        let mut b = Vec::new();
        let data: Vec<u8> = (0..100).flat_map(|i: i16| [(i * 100).to_le_bytes(), (i * 100).to_le_bytes()].concat()).collect();
        b.extend(b"RIFF");
        b.extend(((36 + data.len()) as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        b.extend(24000u32.to_le_bytes());
        b.extend((24000u32 * 4).to_le_bytes());
        b.extend(4u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(&data);
        let w = wav(&b).unwrap();
        assert_eq!(w.len(), 200);
        assert!((w[2] - 100.0 / 32768.0).abs() < 1e-4);
    }
}
