//! Sonido entre PCs con Opus en trozos de 10 ms (libopus de FFmpeg) y reproducción con un colchón
//! mínimo (~20-30 ms) que nunca deja crecer el retraso:
//! - PC2 → PC1: lo que suena en el PC2 (WASAPI "loopback" del altavoz por defecto), 128 kbps.
//! - PC1 → PC2: el micrófono del PC1, 64 kbps, que en el PC2 se reproduce en un micrófono virtual
//!   (VB-CABLE o el de Steam): los juegos y Discord lo ven como un micrófono normal.
//!
//! Formato fijo 48 kHz estéreo float: Windows convierte desde/hacia el formato del dispositivo
//! (AUTOCONVERTPCM), así no hace falta remuestrear a mano.
//! Cada paquete lleva también el anterior: si se pierde uno, se recupera con el siguiente.

use super::{AVERROR_EAGAIN, av_err};
use anyhow::{Context, Result, bail};
use ffmpeg_sys_next as ff;
use std::{
    collections::VecDeque,
    ffi::CString,
    sync::mpsc,
    time::{Duration, Instant},
};
use tracing::{info, warn};
use windows::Win32::{
    Media::Audio::*,
    System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
};

pub const RATE: u32 = 48_000;
const CH: usize = 2;
/// 10 ms por paquete.
const FRAME: usize = 480;

fn wave_format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
        nChannels: CH as u16,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * (CH as u32) * 4,
        nBlockAlign: (CH * 4) as u16,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("MMDeviceEnumerator")
    }
}

fn default_endpoint(flow: EDataFlow) -> Result<IMMDevice> {
    unsafe { enumerator()?.GetDefaultAudioEndpoint(flow, eConsole) }.context(if flow == eCapture { "no hay micrófono" } else { "no hay dispositivo de sonido" })
}

fn device_name(dev: &IMMDevice) -> String {
    use windows::Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, System::Com::{CoTaskMemFree, STGM_READ, StructuredStorage::PropVariantToStringAlloc}};
    unsafe {
        let Ok(store) = dev.OpenPropertyStore(STGM_READ) else { return String::new() };
        let Ok(v) = store.GetValue(&PKEY_Device_FriendlyName) else { return String::new() };
        let Ok(p) = PropVariantToStringAlloc(&v) else { return String::new() };
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Altavoces "falsos" cuyo sonido sale por un micrófono virtual (lo que se reproduce en ellos lo
/// "oye" quien use ese micrófono).
const VIRTUAL_MICS: [&str; 3] = ["CABLE Input", "Steam Streaming Microphone", "VB-Audio"];

fn virtual_mic_endpoint() -> Result<IMMDevice> {
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            let d = all.Item(i)?;
            let name = device_name(&d);
            if VIRTUAL_MICS.iter().any(|v| name.to_ascii_lowercase().contains(&v.to_ascii_lowercase())) {
                info!("micrófono del PC1 → «{name}» (elige su micrófono en el juego / Discord)");
                return Ok(d);
            }
        }
    }
    bail!("no hay micrófono virtual en el PC2: instala VB-CABLE (gratis): https://vb-audio.com/Cable/")
}

/// Qué se captura.
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    /// Lo que suena en este PC.
    Loopback,
    /// El micrófono por defecto.
    Microphone,
}

/// Dónde se reproduce.
#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    /// Altavoz por defecto.
    Speakers,
    /// Micrófono virtual (VB-CABLE / Steam).
    VirtualMic,
}

// ---------------------------------------------------------------- Opus (FFmpeg)

fn stereo() -> ff::AVChannelLayout {
    let mut l: ff::AVChannelLayout = unsafe { std::mem::zeroed() };
    unsafe { ff::av_channel_layout_default(&mut l, CH as i32) };
    l
}

struct OpusEnc {
    ctx: *mut ff::AVCodecContext,
    frame: *mut ff::AVFrame,
    pkt: *mut ff::AVPacket,
    pts: i64,
}

unsafe impl Send for OpusEnc {}

impl OpusEnc {
    fn new(kbps: u32) -> Result<Self> {
        unsafe {
            let name = CString::new("libopus").unwrap();
            let codec = ff::avcodec_find_encoder_by_name(name.as_ptr());
            if codec.is_null() {
                bail!("FFmpeg sin libopus");
            }
            let ctx = ff::avcodec_alloc_context3(codec);
            (*ctx).sample_rate = RATE as i32;
            (*ctx).sample_fmt = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT;
            (*ctx).ch_layout = stereo();
            (*ctx).bit_rate = kbps as i64 * 1000;
            (*ctx).time_base = ff::AVRational { num: 1, den: RATE as i32 };
            let mut opts: *mut ff::AVDictionary = std::ptr::null_mut();
            for (k, v) in [("application", "lowdelay"), ("frame_duration", "10")] {
                let (k, v) = (CString::new(k).unwrap(), CString::new(v).unwrap());
                ff::av_dict_set(&mut opts, k.as_ptr(), v.as_ptr(), 0);
            }
            let r = ff::avcodec_open2(ctx, codec, &mut opts);
            ff::av_dict_free(&mut opts);
            if r < 0 {
                let mut c = ctx;
                ff::avcodec_free_context(&mut c);
                bail!("abrir Opus: {}", av_err(r));
            }
            let frame = ff::av_frame_alloc();
            (*frame).nb_samples = FRAME as i32;
            (*frame).format = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT as i32;
            (*frame).sample_rate = RATE as i32;
            ff::av_channel_layout_copy(&mut (*frame).ch_layout, &(*ctx).ch_layout);
            if ff::av_frame_get_buffer(frame, 0) < 0 {
                bail!("av_frame_get_buffer (audio)");
            }
            Ok(Self { ctx, frame, pkt: ff::av_packet_alloc(), pts: 0 })
        }
    }

    /// `pcm`: exactamente FRAME muestras estéreo intercaladas.
    fn encode(&mut self, pcm: &[f32], out: &mut Vec<Vec<u8>>) {
        unsafe {
            if ff::av_frame_make_writable(self.frame) < 0 {
                return;
            }
            std::ptr::copy_nonoverlapping(pcm.as_ptr(), (*self.frame).data[0] as *mut f32, FRAME * CH);
            (*self.frame).pts = self.pts;
            self.pts += FRAME as i64;
            if ff::avcodec_send_frame(self.ctx, self.frame) < 0 {
                return;
            }
            while ff::avcodec_receive_packet(self.ctx, self.pkt) >= 0 {
                out.push(std::slice::from_raw_parts((*self.pkt).data, (*self.pkt).size as usize).to_vec());
                ff::av_packet_unref(self.pkt);
            }
        }
    }
}

impl Drop for OpusEnc {
    fn drop(&mut self) {
        unsafe {
            ff::av_frame_free(&mut self.frame);
            ff::av_packet_free(&mut self.pkt);
            ff::avcodec_free_context(&mut self.ctx);
        }
    }
}

struct OpusDec {
    ctx: *mut ff::AVCodecContext,
    frame: *mut ff::AVFrame,
    pkt: *mut ff::AVPacket,
}

impl OpusDec {
    fn new() -> Result<Self> {
        unsafe {
            let codec = ff::avcodec_find_decoder(ff::AVCodecID::AV_CODEC_ID_OPUS);
            if codec.is_null() {
                bail!("FFmpeg sin decodificador Opus");
            }
            let ctx = ff::avcodec_alloc_context3(codec);
            (*ctx).sample_rate = RATE as i32;
            (*ctx).ch_layout = stereo();
            let r = ff::avcodec_open2(ctx, codec, std::ptr::null_mut());
            if r < 0 {
                let mut c = ctx;
                ff::avcodec_free_context(&mut c);
                bail!("abrir decodificador Opus: {}", av_err(r));
            }
            Ok(Self { ctx, frame: ff::av_frame_alloc(), pkt: ff::av_packet_alloc() })
        }
    }

    /// Añade a `out` las muestras estéreo intercaladas.
    fn decode(&mut self, data: &[u8], out: &mut VecDeque<f32>) {
        unsafe {
            (*self.pkt).data = data.as_ptr() as *mut u8;
            (*self.pkt).size = data.len() as i32;
            let r = ff::avcodec_send_packet(self.ctx, self.pkt);
            (*self.pkt).data = std::ptr::null_mut();
            (*self.pkt).size = 0;
            if r < 0 && r != AVERROR_EAGAIN {
                return;
            }
            while ff::avcodec_receive_frame(self.ctx, self.frame) >= 0 {
                let f = &*self.frame;
                let n = f.nb_samples as usize;
                let chans = (f.ch_layout.nb_channels as usize).max(1);
                let planar = ff::av_sample_fmt_is_planar(std::mem::transmute::<i32, ff::AVSampleFormat>(f.format)) != 0;
                for i in 0..n {
                    for c in 0..CH {
                        let src_c = c.min(chans - 1);
                        let v = if planar {
                            *(f.data[src_c] as *const f32).add(i)
                        } else {
                            *(f.data[0] as *const f32).add(i * chans + src_c)
                        };
                        out.push_back(v);
                    }
                }
                ff::av_frame_unref(self.frame);
            }
        }
    }
}

impl Drop for OpusDec {
    fn drop(&mut self) {
        unsafe {
            ff::av_frame_free(&mut self.frame);
            ff::av_packet_free(&mut self.pkt);
            ff::avcodec_free_context(&mut self.ctx);
        }
    }
}

// ---------------------------------------------------------------- PC2: captura

/// Captura y envía hasta que `stop()` diga que pare. Si el dispositivo cambia o falla, reintenta.
pub fn capture_loop(source: Source, stop: impl Fn() -> bool, send: impl FnMut(&[u8])) {
    capture_loop_game(source, stop, || Share::All, send)
}

/// Qué sonido de este PC se manda.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Share {
    /// Todo menos Discord.
    All,
    /// Solo el de un juego (su programa y sus hijos). None = aún no hay ninguno: silencio.
    Game(Option<u32>),
}

/// Como `capture_loop`, pero `game()` dice qué se comparte: con un juego no se cuela la música ni
/// los avisos del resto del PC.
pub fn capture_loop_game(source: Source, stop: impl Fn() -> bool, game: impl Fn() -> Share, mut send: impl FnMut(&[u8])) {
    // (lo primero: preguntar por el juego puede leer la biblioteca, que pone este hilo en el otro modo de
    // COM, y entonces Windows no deja apartar el sonido del juego y se mandaba el de todo el PC)
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut warned = false;
    while !stop() {
        match capture_session(source, &stop, &game, &mut send) {
            // (se ha abierto o cerrado Discord: se vuelve a empezar para dejarlo fuera o no)
            Ok(true) => continue,
            Ok(false) => return,
            Err(e) => {
                if !warned {
                    warn!("audio: {e:#} (se reintenta)");
                    warned = true;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
}

/// Chats de voz que no se mandan al PC1: si no, la voz de cada uno le vuelve por el vídeo (eco).
const VOICE_APPS: [&str; 3] = ["discord.exe", "discordptb.exe", "discordcanary.exe"];

/// El proceso principal de Discord (el padre de los demás), si está abierto.
fn voice_app_root() -> Option<u32> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
    };
    let mut all: Vec<(u32, u32, String)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            all.push((e.th32ProcessID, e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase()));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    let name_of = |pid: u32| all.iter().find(|p| p.0 == pid).map(|p| p.2.clone()).unwrap_or_default();
    all.iter().find(|(_, parent, name)| VOICE_APPS.contains(&name.as_str()) && name_of(*parent) != *name).map(|p| p.0)
}

#[windows::core::implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(std::sync::Mutex<Option<mpsc::Sender<()>>>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(&self, _op: windows::core::Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        if let Some(tx) = self.0.lock().unwrap().take() {
            let _ = tx.send(());
        }
        Ok(())
    }
}

/// Captura de lo que suena en un programa y sus hijos (`only`) o en todo menos ellos (Windows 10
/// 2004 o más nuevo).
fn loopback_process(pid: u32, only: bool) -> Result<IAudioClient> {
    use windows::Win32::System::{Com::BLOB, Com::StructuredStorage::PROPVARIANT, Variant::VT_BLOB};
    use windows::core::Interface;
    unsafe {
        let params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 { ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: if only { PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE } else { PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE } } },
        });
        // (sin soltarlo al final: PROPVARIANT liberaría el blob, que es memoria de la pila → el
        // programa se cerraba de golpe al entrar alguien con Discord abierto)
        let mut pv = std::mem::ManuallyDrop::new(PROPVARIANT::default());
        (*pv.Anonymous.Anonymous).vt = VT_BLOB;
        (*pv.Anonymous.Anonymous).Anonymous.blob = BLOB { cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: &*params as *const _ as *mut u8 };
        let (tx, rx) = mpsc::channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Activated(std::sync::Mutex::new(Some(tx))).into();
        let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*pv), &handler).context("ActivateAudioInterfaceAsync")?;
        if rx.recv_timeout(Duration::from_secs(5)).is_err() {
            // (Windows aún podría leerlos más tarde: no se liberan)
            std::mem::forget(params);
            bail!("Windows no contesta");
        }
        let mut hr = windows::core::HRESULT(0);
        let mut unk = None;
        op.GetActivateResult(&mut hr, &mut unk)?;
        hr.ok().context("captura por programa")?;
        unk.context("sin IAudioClient")?.cast::<IAudioClient>().context("IAudioClient")
    }
}

/// Devuelve true si hay que volver a empezar (se ha abierto o cerrado Discord, o el juego).
fn capture_session(source: Source, stop: &impl Fn() -> bool, game: &impl Fn() -> Share, send: &mut impl FnMut(&[u8])) -> Result<bool> {
    let share = if source == Source::Loopback { game() } else { Share::All };
    if share == Share::Game(None) {
        info!("audio: en silencio hasta que se abra un juego");
        while !stop() {
            std::thread::sleep(Duration::from_millis(500));
            if game() != share {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    let dev = default_endpoint(if source == Source::Loopback { eRender } else { eCapture })?;
    // Solo el juego, si se comparte uno y Windows deja (si no, todo menos Discord).
    let game_pid = if let Share::Game(pid) = share { pid } else { None };
    let only = game_pid.and_then(|pid| match loopback_process(pid, true) {
        Ok(c) => Some(c),
        Err(e) => {
            warn!("audio: no se puede capturar solo el juego ({e:#}); se manda todo menos Discord");
            None
        }
    });
    let is_game = only.is_some();
    // (lo que suena en el PC2, sin Discord: si no, a quien habla le vuelve su voz por el vídeo)
    let voice = if source == Source::Loopback && !is_game { voice_app_root() } else { None };
    let excluded = only.or_else(|| voice.and_then(|pid| match loopback_process(pid, false) {
        Ok(c) => Some(c),
        Err(e) => {
            warn!("audio: no se puede dejar fuera Discord ({e:#}); se manda todo");
            None
        }
    }));
    let mut voice_check = Instant::now();
    unsafe {
        let is_excl = excluded.is_some() && !is_game;
        let client: IAudioClient = match excluded {
            Some(c) => c,
            None => dev.Activate(CLSCTX_ALL, None).context("IAudioClient")?,
        };
        let fmt = wave_format();
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                if source == Source::Loopback { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 }
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                1_000_000, // 100 ms de margen en Windows (no añade retraso: se lee cada 5 ms)
                0,
                &fmt,
                None,
            )
            .context("iniciar captura de sonido")?;
        let cap: IAudioCaptureClient = client.GetService().context("IAudioCaptureClient")?;
        let mut enc = OpusEnc::new(if source == Source::Loopback { 128 } else { 64 })?;
        client.Start()?;
        match source {
            Source::Loopback => info!("audio: capturando el sonido del PC2 (Opus 128 kbps, 10 ms){}", if is_game { " · solo el juego" } else if is_excl { " · sin Discord" } else { "" }),
            Source::Microphone => info!("micrófono activado: «{}»", device_name(&dev)),
        }
        let mut acc: Vec<f32> = Vec::with_capacity(FRAME * CH * 8);
        let mut pkts = Vec::new();
        let mut prev: Vec<u8> = Vec::new();
        let mut seq: u32 = 0;
        let mut payload = Vec::with_capacity(1500);
        while !stop() {
            std::thread::sleep(Duration::from_millis(4));
            if source == Source::Loopback && voice_check.elapsed() > Duration::from_secs(5) {
                voice_check = Instant::now();
                // (el juego se ha abierto, cerrado o cambiado: si falló, no insistir con el mismo)
                if game() != share {
                    let _ = client.Stop();
                    return Ok(true);
                }
                let now = if is_game { None } else { voice_app_root() };
                // (se ha abierto o cerrado: si falló la exclusión, no insistir mientras siga abierto)
                if !is_game && (now.is_some() != voice.is_some() || (is_excl && now != voice)) {
                    let _ = client.Stop();
                    return Ok(true);
                }
            }
            loop {
                let n = cap.GetNextPacketSize()?;
                if n == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let samples = frames as usize * CH;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    acc.resize(acc.len() + samples, 0.0);
                } else {
                    acc.extend_from_slice(std::slice::from_raw_parts(data as *const f32, samples));
                }
                cap.ReleaseBuffer(frames)?;
            }
            while acc.len() >= FRAME * CH {
                enc.encode(&acc[..FRAME * CH], &mut pkts);
                acc.drain(..FRAME * CH);
                for p in pkts.drain(..) {
                    payload.clear();
                    payload.extend_from_slice(&seq.to_le_bytes());
                    payload.extend_from_slice(&(p.len() as u16).to_le_bytes());
                    payload.extend_from_slice(&p);
                    payload.extend_from_slice(&prev);
                    send(&payload);
                    prev = p;
                    seq = seq.wrapping_add(1);
                }
            }
        }
        let _ = client.Stop();
    }
    Ok(false)
}

// ---------------------------------------------------------------- PC1: reproducción

/// Volumen de lo que se reproduce por los altavoces (0-100; atajos de volumen y silencio).
pub static GAIN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);

/// Reproductor en su propio hilo; `push` no bloquea nunca.
#[derive(Clone)]
pub struct Player {
    tx: mpsc::SyncSender<Vec<u8>>,
}

impl Player {
    pub fn spawn(target: Target) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(256);
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let mut warned = false;
                loop {
                    match play_session(target, &rx) {
                        Ok(()) => return, // canal cerrado: fin de la sesión
                        Err(e) => {
                            if !warned {
                                warn!("audio (reproducción): {e:#} (se reintenta)");
                                warned = true;
                            }
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    }
                }
            })
            .expect("hilo audio");
        Self { tx }
    }

    pub fn push(&self, packet: &[u8]) {
        let _ = self.tx.try_send(packet.to_vec());
    }
}

/// Lleva la cuenta de secuencias para usar la copia del paquete anterior si se perdió uno.
struct Depacketizer {
    last: Option<u32>,
}

impl Depacketizer {
    /// Devuelve los trozos Opus a decodificar, en orden.
    fn take<'a>(&mut self, p: &'a [u8]) -> Vec<&'a [u8]> {
        if p.len() < 6 {
            return vec![];
        }
        let seq = u32::from_le_bytes(p[0..4].try_into().unwrap());
        let n = u16::from_le_bytes([p[4], p[5]]) as usize;
        let Some(cur) = p.get(6..6 + n) else { return vec![] };
        let prev = &p[6 + n..];
        let r = match self.last {
            Some(l) if seq.wrapping_sub(l) == 0 || seq.wrapping_sub(l) > u32::MAX / 2 => vec![], // repetido o viejo
            Some(l) if seq.wrapping_sub(l) == 2 && !prev.is_empty() => vec![prev, cur],          // se perdió uno: recuperado
            _ => vec![cur],
        };
        if !r.is_empty() {
            self.last = Some(seq);
        }
        r
    }
}

fn play_session(target: Target, rx: &mpsc::Receiver<Vec<u8>>) -> Result<()> {
    let dev = match target {
        Target::Speakers => default_endpoint(eRender)?,
        Target::VirtualMic => {
            // sin micrófono virtual: se descartan los paquetes (sin acumular) y se reintenta luego
            match virtual_mic_endpoint() {
                Ok(d) => d,
                Err(e) => {
                    while rx.try_recv().is_ok() {}
                    return Err(e);
                }
            }
        }
    };
    let mut dec = OpusDec::new()?;
    unsafe {
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).context("IAudioClient")?;
        let fmt = wave_format();
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                400_000, // 40 ms
                0,
                &fmt,
                None,
            )
            .context("iniciar reproducción de sonido")?;
        let render: IAudioRenderClient = client.GetService().context("IAudioRenderClient")?;
        let buf_frames = client.GetBufferSize()?;
        client.Start()?;
        let mut queue: VecDeque<f32> = VecDeque::with_capacity(RATE as usize);
        let mut depack = Depacketizer { last: None };
        let mut buffering = true;
        let mut last_rx = Instant::now();
        // Objetivos (en frames estéreo): colchón en Windows y máximo propio antes de recortar.
        let device_target = (RATE as usize / 1000 * 20).min(buf_frames as usize); // 20 ms
        let start_level = RATE as usize / 1000 * 20; // empezar con 20 ms acumulados
        let max_queue = RATE as usize / 1000 * 80; // más de 80 ms → recortar a 30 ms
        loop {
            match rx.recv_timeout(Duration::from_millis(3)) {
                Ok(p) => {
                    for chunk in depack.take(&p) {
                        dec.decode(chunk, &mut queue);
                    }
                    while let Ok(p) = rx.try_recv() {
                        for chunk in depack.take(&p) {
                            dec.decode(chunk, &mut queue);
                        }
                    }
                    last_rx = Instant::now();
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    let _ = client.Stop();
                    return Ok(());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            let queued = queue.len() / CH;
            if queued > max_queue {
                // Se ha acumulado retraso (p. ej. tras un parón de red): fuera lo más viejo.
                let drop = (queued - RATE as usize / 1000 * 30) * CH;
                queue.drain(..drop);
            }
            if buffering {
                if queue.len() / CH < start_level {
                    continue;
                }
                buffering = false;
            }
            let padding = client.GetCurrentPadding()? as usize;
            let want = device_target.saturating_sub(padding).min(queue.len() / CH);
            if want > 0 {
                let ptr = render.GetBuffer(want as u32)? as *mut f32;
                let gain = if matches!(target, Target::Speakers) { GAIN.load(std::sync::atomic::Ordering::Relaxed).min(100) as f32 / 100.0 } else { 1.0 };
                for i in 0..want * CH {
                    *ptr.add(i) = queue.pop_front().unwrap_or(0.0) * gain;
                }
                render.ReleaseBuffer(want as u32, 0)?;
            } else if queue.is_empty() && padding == 0 {
                buffering = true; // se vació: volver a acumular un poco antes de seguir
            }
            if last_rx.elapsed() > Duration::from_secs(2) {
                buffering = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkt(seq: u32, cur: &[u8], prev: &[u8]) -> Vec<u8> {
        let mut p = seq.to_le_bytes().to_vec();
        p.extend_from_slice(&(cur.len() as u16).to_le_bytes());
        p.extend_from_slice(cur);
        p.extend_from_slice(prev);
        p
    }

    #[test]
    fn recupera_un_paquete_perdido() {
        let mut d = Depacketizer { last: None };
        assert_eq!(d.take(&pkt(0, b"a", b"")), vec![&b"a"[..]]);
        // se pierde el 1: el 2 trae el 1 como "anterior"
        assert_eq!(d.take(&pkt(2, b"c", b"b")), vec![&b"b"[..], &b"c"[..]]);
        assert!(d.take(&pkt(2, b"c", b"b")).is_empty(), "repetido");
        assert!(d.take(&pkt(1, b"b", b"a")).is_empty(), "viejo");
        assert_eq!(d.take(&pkt(5, b"f", b"e")), vec![&b"f"[..]], "hueco grande: se sigue");
    }
}

/// Silencia los altavoces de este PC mientras exista (y los deja como estaban al soltar el último).
pub struct MuteGuard {
    vol: windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume,
}

/// Cómo estaban antes de la primera sesión, y cuántas hay: la segunda los encuentra ya silenciados.
static MUTED: std::sync::Mutex<(bool, u32)> = std::sync::Mutex::new((false, 0));

unsafe impl Send for MuteGuard {}

impl MuteGuard {
    pub fn new() -> Option<Self> {
        use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
        unsafe {
            let dev = default_endpoint(eRender).ok()?;
            let vol: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None).ok()?;
            let mut g = MUTED.lock().unwrap();
            let was_muted = vol.GetMute().ok()?.as_bool();
            vol.SetMute(true, std::ptr::null()).ok()?;
            tracing::info!("altavoces de este PC silenciados mientras juegan a distancia");
            if g.1 == 0 {
                g.0 = was_muted;
            }
            g.1 += 1;
            Some(Self { vol })
        }
    }
}

impl Drop for MuteGuard {
    fn drop(&mut self) {
        unsafe {
            let mut g = MUTED.lock().unwrap();
            g.1 -= 1;
            if g.1 == 0 {
                let _ = self.vol.SetMute(g.0, std::ptr::null());
            }
        }
    }
}
