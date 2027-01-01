//! Capturas y clips en el PC1.
//! - Captura: el fotograma que se está viendo, en PNG (lo saca el propio renderizador).
//! - Clip: los últimos segundos tal como llegan del PC2 (vídeo H.264/HEVC y sonido Opus, sin volver
//!   a comprimir), guardados como MP4 empezando en un fotograma completo. Si en ese rato cambió la
//!   resolución (mala red), se vuelve a comprimir todo a la mayor: muchos reproductores no aceptan
//!   un vídeo que cambia de tamaño (recodifica.rs).

use anyhow::{Context, Result, bail};
use ffmpeg_sys_next as ff;
use std::{
    collections::VecDeque,
    ffi::CString,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

/// Códec y tamaño del vídeo.
#[derive(Clone, PartialEq, Debug)]
pub struct Format {
    pub codec: String,
    pub size: (u32, u32),
}

/// Fotograma: µs, ¿completo?, datos (Annex B).
pub type Frame = (i64, bool, Vec<u8>);

/// Lo que se guarda del flujo (tiempo de llegada en µs desde `t0`).
struct Buffer {
    t0: Option<Instant>,
    /// Lo que ha dicho el PC2 que manda ahora, y desde cuándo hay cada formato en `video`.
    now: Format,
    formats: VecDeque<(i64, Format)>,
    video: VecDeque<Frame>,
    audio: VecDeque<(i64, Vec<u8>)>,
    bytes: usize,
    /// Cuándo llegaron los fotogramas completos que hay en `video`, y la última petición de uno.
    keys: VecDeque<i64>,
    asked: Option<i64>,
}

static BUF: Mutex<Option<Buffer>> = Mutex::new(None);
/// Segundos que dura un clip.
pub const CLIP_SECS: i64 = 30;
/// Más de esto sin un fotograma completo: se pide uno (el clip dura, como mucho, esto más `CLIP_SECS`).
const KEY_US: i64 = 60_000_000;
const MAX_BYTES: usize = 160 * 1024 * 1024;
/// Tanto rato sin imagen: es otra partida (o se cortó); un clip no junta las dos.
const GAP_US: i64 = 10_000_000;

fn now_us(b: &mut Buffer) -> i64 {
    b.t0.get_or_insert_with(Instant::now).elapsed().as_micros() as i64
}

/// (sesión) formato del vídeo que llega. Al cambiar se conserva lo anterior: el clip sigue entero.
pub fn configure(codec: &str, size: (u32, u32)) {
    let now = Format { codec: codec.to_string(), size };
    let mut g = BUF.lock().unwrap();
    match g.as_mut() {
        Some(b) => b.now = now,
        None => *g = Some(Buffer::new(now)),
    }
}

/// Se ha dejado ese PC: fuera lo guardado (hasta 160 MB), que el clip siguiente no lo mezcle.
pub fn forget() {
    *BUF.lock().unwrap() = None;
}

/// Guarda un fotograma. Devuelve true si conviene pedirle al PC2 uno completo: las pérdidas se
/// arreglan sin ellos, así que en una red buena pueden pasar minutos sin ninguno, y un clip solo
/// puede empezar ahí.
pub fn push_video(key: bool, data: &[u8]) -> bool {
    let mut g = BUF.lock().unwrap();
    let Some(b) = g.as_mut() else { return false };
    let t = now_us(b);
    b.push(t, key, data)
}

impl Buffer {
    fn new(now: Format) -> Self {
        Buffer { t0: None, now, formats: VecDeque::new(), video: VecDeque::new(), audio: VecDeque::new(), bytes: 0, keys: VecDeque::new(), asked: None }
    }

    fn clear(&mut self) {
        self.video.clear();
        self.keys.clear();
        self.formats.clear();
        self.bytes = 0;
    }

    fn push(&mut self, t: i64, key: bool, data: &[u8]) -> bool {
        if self.video.back().is_some_and(|f| t - f.0 > GAP_US) {
            self.clear();
        }
        // (cada formato empieza en un fotograma completo)
        if self.formats.back().is_none_or(|f| f.1 != self.now) {
            if !key {
                return self.ask(t);
            }
            self.formats.push_back((t, self.now.clone()));
        }
        self.bytes += data.len();
        self.video.push_back((t, key, data.to_vec()));
        if key {
            self.keys.push_back(t);
        }
        // Fuera lo viejo, de fotograma completo en completo, y solo si lo que queda da para un clip
        // entero (antes, sin ninguno más reciente, se vaciaba todo y no había nada que guardar).
        while self.keys.get(1).is_some_and(|&k| t - k >= CLIP_SECS * 1_000_000 || self.bytes > MAX_BYTES) {
            self.keys.pop_front();
            while self.video.front().is_some_and(|f| f.0 < self.keys[0]) {
                self.bytes -= self.video.pop_front().unwrap().2.len();
            }
            while self.formats.get(1).is_some_and(|f| f.0 <= self.keys[0]) {
                self.formats.pop_front();
            }
        }
        if self.bytes > MAX_BYTES {
            // (ni un fotograma completo en 160 MB: se empieza de cero con el que se pide)
            self.clear();
        }
        let first = self.video.front().map(|f| f.0).unwrap_or(t);
        while self.audio.front().is_some_and(|a| a.0 < first) {
            self.audio.pop_front();
        }
        let old = self.keys.back().is_none_or(|&k| t - k > KEY_US);
        // (lo que va desde el último completo ya es media memoria: vídeo de mucha calidad)
        (old || (self.keys.len() == 1 && self.bytes > MAX_BYTES / 2)) && self.ask(t)
    }

    /// Como mucho una petición cada 10 s.
    fn ask(&mut self, t: i64) -> bool {
        let yes = self.asked.is_none_or(|a| t - a > 10_000_000);
        if yes {
            self.asked = Some(t);
        }
        yes
    }
}

/// Paquete de sonido del PC2 ([seq u32][n u16][opus][opus anterior]): se guarda el actual.
pub fn push_audio(packet: &[u8]) {
    if packet.len() < 6 {
        return;
    }
    let n = u16::from_le_bytes([packet[4], packet[5]]) as usize;
    let Some(opus) = packet.get(6..6 + n) else { return };
    let mut g = BUF.lock().unwrap();
    let Some(b) = g.as_mut() else { return };
    if b.video.is_empty() {
        return;
    }
    let t = now_us(b);
    b.audio.push_back((t, opus.to_vec()));
    // (sin imagen nueva no se poda con ella)
    while b.audio.len() > 20_000 {
        b.audio.pop_front();
    }
}

/// Carpeta de vídeos o imágenes del usuario (\Bridge;Gate dentro).
pub fn folder(videos: bool) -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| ".".into());
    // (en Mac los vídeos van a «Películas»)
    let vids = if cfg!(target_os = "macos") { "Movies" } else { "Videos" };
    let d = home.join(if videos { vids } else { "Pictures" }).join("Bridge;Gate");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Nombre de archivo con el juego y la fecha.
pub fn file_name(game: &str, ext: &str) -> String {
    let clean: String = game.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect::<String>().trim().to_string();
    let t = chrono_like();
    if clean.is_empty() { format!("Bridge;Gate {t}.{ext}") } else { format!("{clean} {t}.{ext}") }
}

#[cfg(windows)]
pub(crate) fn chrono_like() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond)
}

#[cfg(not(windows))]
pub(crate) fn chrono_like() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as libc::time_t).unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:04}-{:02}-{:02} {:02}.{:02}.{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}

/// Guarda los últimos `CLIP_SECS` segundos en `path` (MP4). Devuelve los segundos guardados.
pub fn save(path: &Path) -> Result<f32> {
    let (parts, audio) = BUF.lock().unwrap().as_ref().context("todavía no hay vídeo")?.last_seconds()?;
    write_parts(path, parts, audio)
}

/// Un trozo del vídeo con un solo formato (empieza en un fotograma completo).
pub type Part = (Format, Vec<Frame>);

impl Buffer {
    /// Lo que entra en el clip, por trozos de un mismo formato, y su sonido.
    fn last_seconds(&self) -> Result<(Vec<Part>, Vec<(i64, Vec<u8>)>)> {
        let last = self.video.back().map(|f| f.0).context("todavía no hay vídeo")?;
        let want = last - CLIP_SECS * 1_000_000;
        // el último fotograma completo antes del inicio deseado (o el primero que haya)
        let start = self.keys.iter().rev().find(|&&k| k <= want).or(self.keys.front()).copied().context("sin fotogramas completos")?;
        let mut parts: Vec<Part> = Vec::new();
        for (i, (from, fmt)) in self.formats.iter().enumerate() {
            let to = self.formats.get(i + 1).map_or(i64::MAX, |f| f.0);
            let v: Vec<Frame> = self.video.iter().filter(|f| f.0 >= start.max(*from) && f.0 < to).cloned().collect();
            if !v.is_empty() {
                parts.push((fmt.clone(), v));
            }
        }
        anyhow::ensure!(!parts.is_empty(), "todavía no hay vídeo");
        Ok((parts, self.audio.iter().filter(|a| a.0 >= start).cloned().collect()))
    }
}

fn write_parts(path: &Path, mut parts: Vec<Part>, mut audio: Vec<(i64, Vec<u8>)>) -> Result<f32> {
    let same = parts.iter().all(|p| p.0 == parts[0].0);
    let (fmt, video) = if same {
        (parts[0].0.clone(), parts.into_iter().flat_map(|p| p.1).collect::<Vec<_>>())
    } else {
        let t = Instant::now();
        let n = parts.len();
        match crate::recodifica::unify(&parts) {
            Ok(r) => {
                tracing::info!("clip: {n} trozos de distinto tamaño, juntados a {}x{} en {:.1} s", r.0.size.0, r.0.size.1, t.elapsed().as_secs_f32());
                r
            }
            Err(e) => {
                if cfg!(test) {
                    panic!("{e:#}");
                }
                // (como antes: desde el último cambio)
                tracing::warn!("clip: no se pudieron juntar {n} trozos ({e:#}): se guarda el último");
                let p = parts.pop().unwrap();
                audio.retain(|a| a.0 >= p.1[0].0);
                p
            }
        }
    };
    let secs = (video.last().unwrap().0 - video[0].0) as f32 / 1e6;
    write_mp4(path, &fmt.codec, fmt.size, &video, &audio)?;
    Ok(secs)
}

/// Parámetros del códec (SPS/PPS, y VPS en HEVC) sacados de un fotograma completo (Annex B).
fn parameter_sets(codec: &str, frame: &[u8]) -> Vec<u8> {
    let hevc = codec == "hevc";
    let mut out = Vec::new();
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= frame.len() {
        if frame[i] == 0 && frame[i + 1] == 0 && frame[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    for (k, &s) in starts.iter().enumerate() {
        let mut end = starts.get(k + 1).map(|n| n - 3).unwrap_or(frame.len());
        while end > s && frame[end - 1] == 0 {
            end -= 1;
        }
        let Some(&h) = frame.get(s) else { continue };
        let is_ps = if hevc { matches!((h >> 1) & 0x3f, 32..=34) } else { matches!(h & 0x1f, 7 | 8) };
        if is_ps {
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(&frame[s..end]);
        }
    }
    out
}

unsafe fn set_extradata(par: *mut ff::AVCodecParameters, data: &[u8]) {
    unsafe {
        let p = ff::av_mallocz(data.len() + ff::AV_INPUT_BUFFER_PADDING_SIZE as usize) as *mut u8;
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        (*par).extradata = p;
        (*par).extradata_size = data.len() as i32;
    }
}

fn write_mp4(path: &Path, codec: &str, size: (u32, u32), video: &[Frame], audio: &[(i64, Vec<u8>)]) -> Result<()> {
    let cpath = CString::new(path.to_string_lossy().as_bytes())?;
    let fmt = CString::new("mp4")?;
    let t_start = video[0].0;
    unsafe {
        let mut oc: *mut ff::AVFormatContext = std::ptr::null_mut();
        if ff::avformat_alloc_output_context2(&mut oc, std::ptr::null(), fmt.as_ptr(), cpath.as_ptr()) < 0 || oc.is_null() {
            bail!("no se pudo preparar el MP4");
        }
        struct Ctx(*mut ff::AVFormatContext);
        impl Drop for Ctx {
            fn drop(&mut self) {
                unsafe {
                    if !(*self.0).pb.is_null() {
                        ff::avio_closep(&mut (*self.0).pb);
                    }
                    ff::avformat_free_context(self.0);
                }
            }
        }
        let _ctx = Ctx(oc);
        // vídeo
        let vs = ff::avformat_new_stream(oc, std::ptr::null());
        let vp = (*vs).codecpar;
        (*vp).codec_type = ff::AVMediaType::AVMEDIA_TYPE_VIDEO;
        (*vp).codec_id = if codec == "hevc" { ff::AVCodecID::AV_CODEC_ID_HEVC } else { ff::AVCodecID::AV_CODEC_ID_H264 };
        (*vp).width = size.0 as i32;
        (*vp).height = size.1 as i32;
        if codec == "hevc" {
            (*vp).codec_tag = u32::from_le_bytes(*b"hvc1"); // (que lo abra también el reproductor de Windows)
        }
        let ps = parameter_sets(codec, &video[0].2);
        if !ps.is_empty() {
            set_extradata(vp, &ps);
        }
        (*vs).time_base = ff::AVRational { num: 1, den: 90_000 };
        // sonido (Opus estéreo 48 kHz, paquetes de 10 ms)
        let as_ = if audio.is_empty() { std::ptr::null_mut() } else { ff::avformat_new_stream(oc, std::ptr::null()) };
        if !as_.is_null() {
            let ap = (*as_).codecpar;
            (*ap).codec_type = ff::AVMediaType::AVMEDIA_TYPE_AUDIO;
            (*ap).codec_id = ff::AVCodecID::AV_CODEC_ID_OPUS;
            (*ap).sample_rate = 48_000;
            ff::av_channel_layout_default(&mut (*ap).ch_layout, 2);
            // OpusHead: versión 1, 2 canales, 312 de pre-skip, 48 kHz, ganancia 0, mapa 0
            let mut head = b"OpusHead".to_vec();
            head.extend_from_slice(&[1, 2]);
            head.extend_from_slice(&312u16.to_le_bytes());
            head.extend_from_slice(&48_000u32.to_le_bytes());
            head.extend_from_slice(&[0, 0, 0]);
            set_extradata(ap, &head);
            (*as_).time_base = ff::AVRational { num: 1, den: 48_000 };
        }
        if ff::avio_open(&mut (*oc).pb, cpath.as_ptr(), ff::AVIO_FLAG_WRITE as i32) < 0 {
            bail!("no se pudo crear {}", path.display());
        }
        if ff::avformat_write_header(oc, std::ptr::null_mut()) < 0 {
            bail!("no se pudo escribir la cabecera del MP4");
        }
        let vtb = (*vs).time_base;
        let atb = if as_.is_null() { vtb } else { (*as_).time_base };
        let us = ff::AVRational { num: 1, den: 1_000_000 };
        let mut packets: Vec<(i64, bool, bool, &[u8])> = Vec::new(); // (µs, ¿vídeo?, clave, datos)
        let mut last_v = -1i64;
        for (t, key, d) in video {
            let mut t = t - t_start;
            if t <= last_v {
                t = last_v + 1;
            }
            last_v = t;
            packets.push((t, true, *key, d));
        }
        if let Some(a0) = audio.first() {
            let base = (a0.0 - t_start).max(0);
            for (i, (_, d)) in audio.iter().enumerate() {
                packets.push((base + i as i64 * 10_000, false, true, d));
            }
        }
        packets.sort_by_key(|p| (p.0, !p.1));
        let pkt = ff::av_packet_alloc();
        for (t, is_video, key, d) in packets {
            if ff::av_new_packet(pkt, d.len() as i32) < 0 {
                continue;
            }
            std::ptr::copy_nonoverlapping(d.as_ptr(), (*pkt).data, d.len());
            let (tb, idx) = if is_video { (vtb, (*vs).index) } else { (atb, (*as_).index) };
            let ts = ff::av_rescale_q(t, us, tb);
            (*pkt).pts = ts;
            (*pkt).dts = ts;
            // (el último también dura algo: con 0, los reproductores se lo saltan)
            (*pkt).duration = if !is_video { 480 } else if t == last_v { 90_000 / 60 } else { 0 };
            (*pkt).stream_index = idx;
            if key {
                (*pkt).flags |= ff::AV_PKT_FLAG_KEY as i32;
            }
            ff::av_interleaved_write_frame(oc, pkt);
            ff::av_packet_unref(pkt);
        }
        let mut p = pkt;
        ff::av_packet_free(&mut p);
        if ff::av_write_trailer(oc) < 0 {
            bail!("no se pudo terminar el MP4");
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- captura del fotograma

static SHOT: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Resultado de lo último guardado (para enseñarlo): texto y si fue bien.
static LAST: Mutex<Option<(String, bool, Instant)>> = Mutex::new(None);

/// Pide que el siguiente fotograma que se pinte se guarde en `path`.
pub fn request_shot(path: PathBuf) {
    *SHOT.lock().unwrap() = Some(path);
}

pub fn take_shot() -> Option<PathBuf> {
    SHOT.lock().unwrap().take()
}

pub fn set_result(text: String, ok: bool) {
    *LAST.lock().unwrap() = Some((text, ok, Instant::now()));
}

/// Lo último guardado (en los últimos 10 s).
pub fn last_result() -> Option<(String, bool)> {
    LAST.lock().unwrap().as_ref().filter(|(_, _, t)| t.elapsed().as_secs() < 10).map(|(m, ok, _)| (m.clone(), *ok))
}

/// Guarda en PNG una imagen BGRA (filas de `pitch` bytes), en otro hilo.
#[cfg(windows)]
pub fn save_bgra_png(path: PathBuf, w: u32, h: u32, pitch: usize, data: Vec<u8>) {
    std::thread::spawn(move || {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let row = &data[y * pitch..y * pitch + w as usize * 4];
            for p in row.chunks_exact(4) {
                rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        match image::RgbaImage::from_raw(w, h, rgba).map(|img| img.save(&path)) {
            Some(Ok(())) => {
                tracing::info!("captura guardada: {}", path.display());
                set_result(path.display().to_string(), true);
                crate::xp::funcion("captura");
            }
            other => set_result(format!("no se pudo guardar la captura: {other:?}"), false),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(codec: &str, size: (u32, u32)) -> Format {
        Format { codec: codec.into(), size }
    }

    fn buf() -> Buffer {
        Buffer::new(fmt("hevc", (1280, 720)))
    }

    /// 30 fps durante `secs`; el PC2 manda uno completo cuando se le pide (si `answers`).
    fn run(b: &mut Buffer, secs: i64, size: usize, answers: bool) -> (usize, Vec<i64>) {
        let (mut want, mut asks, mut spans) = (true, 0, Vec::new());
        for i in 0..secs * 30 {
            let t = i * 1_000_000 / 30;
            let key = i == 0 || (want && answers);
            want = b.push(t, key, &vec![0u8; size]);
            asks += want as usize;
            assert!(b.bytes <= MAX_BYTES && b.bytes == b.video.iter().map(|f| f.2.len()).sum::<usize>());
            assert!(b.video.front().is_none_or(|f| f.1 && Some(&f.0) == b.keys.front()));
            spans.push(b.video.front().map_or(0, |f| t - f.0) / 1_000_000);
        }
        (asks, spans)
    }

    #[test]
    fn sin_fotogramas_completos_sigue_habiendo_clip() {
        // 5 min de red buena: nunca menos de 30 s guardados (pasado el principio) ni mucho más de 90
        let (asks, spans) = run(&mut buf(), 300, 100, true);
        assert!(spans[31 * 30..].iter().all(|s| (30..=91).contains(s)), "{:?}", spans.iter().max());
        assert!(asks <= 5, "{asks}");
        // el PC2 no contesta: no se pierde nada y no se le agobia
        let (asks, spans) = run(&mut buf(), 300, 100, false);
        assert_eq!(*spans.last().unwrap(), 299);
        assert!(asks <= 25, "{asks}");
    }

    #[test]
    fn mucha_calidad_no_pasa_de_la_memoria() {
        // 50 Mbps: 160 MB son unos 26 s
        let (_, spans) = run(&mut buf(), 120, 208_000, true);
        assert!(spans[30 * 30..].iter().all(|&s| s >= 10), "{:?}", spans[30 * 30..].iter().min());
    }

    #[test]
    fn el_cambio_de_resolucion_no_borra_lo_anterior() {
        let mut b = buf();
        let f = |s: i64| s * 1_000_000;
        assert!(b.push(0, false, b"x")); // nada hasta uno completo (y se pide)
        b.push(f(1), true, b"a");
        b.push(f(2), false, b"b");
        b.now = fmt("hevc", (640, 360));
        b.push(f(3), false, b"viejo"); // uno que venía de camino con el tamaño de antes: fuera
        b.push(f(4), true, b"c");
        b.push(f(5), false, b"d");
        let (p, _) = b.last_seconds().unwrap();
        assert_eq!(p.len(), 2);
        assert_eq!((p[0].0.size, p[0].1.len(), p[1].0.size, p[1].1.len()), ((1280, 720), 2, (640, 360), 2));
        // pasados 30 s del cambio, lo de antes ya no hace falta
        for s in 6..40 {
            b.push(f(s), s % 5 == 0, b"e");
        }
        assert_eq!(b.formats.len(), 1);
        assert_eq!(b.last_seconds().unwrap().0.len(), 1);
        // otra partida después de un rato: no se mezclan
        b.push(f(100), true, b"z");
        assert_eq!(b.last_seconds().unwrap().0[0].1.len(), 1);
        assert_eq!(b.bytes, 1);
    }

    /// De verdad: dos tamaños y dos códecs → un MP4 de un solo tamaño, con todos los fotogramas.
    #[test]
    fn junta_trozos_de_distinto_tamano() {
        let mut parts = Vec::new();
        for (i, (codec, enc, size)) in [("h264", "libx264", (640u32, 360u32)), ("hevc", "libx265", (426, 240)), ("h264", "libx264", (320, 240))].into_iter().enumerate() {
            let v = crate::recodifica::sample(enc, size, 30, i as i64 * 1_000_000).unwrap();
            assert_eq!(v.len(), 30);
            parts.push((fmt(codec, size), v));
        }
        let path = std::env::temp_dir().join(format!("puente-clip-{}.mp4", std::process::id()));
        let secs = write_parts(&path, parts, vec![(0, vec![0xFC, 0xFF, 0xFE])]).unwrap();
        assert!((2.9..3.0).contains(&secs), "{secs}");
        let (size, n) = crate::recodifica::probe(&path).unwrap();
        if std::env::var_os("PUENTE_GUARDA_CLIP").is_none() {
            let _ = std::fs::remove_file(&path);
        }
        assert_eq!((size, n), ((640, 360), 90));
    }
}
