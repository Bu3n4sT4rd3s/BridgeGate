//! Sonido del PC2 en el cliente portátil: Opus (FFmpeg) → altavoz con cpal (CoreAudio en Mac,
//! ALSA en Linux). En Windows se usa el reproductor de siempre (WASAPI).
//! Mismo colchón que en Windows: empezar con ~20 ms y no dejar pasar de ~80 ms (recorta a 30).

#[cfg(windows)]
pub struct Player(crate::win::audio::Player);

#[cfg(windows)]
impl Player {
    pub fn spawn() -> Self {
        Self(crate::win::audio::Player::spawn(crate::win::audio::Target::Speakers))
    }
    pub fn push(&self, packet: &[u8]) {
        self.0.push(packet)
    }
}

/// Micrófono → paquetes Opus (los mismos que el cliente de Windows) hasta que `stop()`.
#[cfg(windows)]
pub fn mic_loop(stop: impl Fn() -> bool, send: impl FnMut(&[u8])) {
    crate::win::audio::capture_loop(crate::win::audio::Source::Microphone, stop, send)
}

#[cfg(not(windows))]
pub use imp::{Player, mic_loop};

#[cfg(not(windows))]
mod imp {
    use anyhow::{Context, Result, bail};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use ffmpeg_sys_next as ff;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex, mpsc},
        time::Duration,
    };
    use tracing::{info, warn};

    const RATE: usize = 48_000;
    const CH: usize = 2;
    const MS: usize = RATE / 1000;

    pub struct Player {
        tx: mpsc::SyncSender<Vec<u8>>,
    }

    impl Player {
        pub fn spawn() -> Self {
            let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(256);
            std::thread::Builder::new()
                .name("audio".into())
                .spawn(move || {
                    if let Err(e) = play(&rx) {
                        warn!("audio: {e:#} (sin sonido en esta sesión)");
                        while rx.recv().is_ok() {}
                    }
                })
                .expect("hilo audio");
            Self { tx }
        }

        pub fn push(&self, packet: &[u8]) {
            let _ = self.tx.try_send(packet.to_vec());
        }
    }

    /// Micrófono con cpal (en Mac, macOS pide permiso la primera vez) → Opus 64 kbps, 10 ms.
    pub fn mic_loop(stop: impl Fn() -> bool, mut send: impl FnMut(&[u8])) {
        if let Err(e) = mic(&stop, &mut send) {
            warn!("micrófono: {e:#}");
        }
    }

    fn mic(stop: &impl Fn() -> bool, send: &mut impl FnMut(&[u8])) -> Result<()> {
        let host = cpal::default_host();
        let dev = host.default_input_device().context("no hay micrófono")?;
        let cfg = dev.default_input_config().context("formato del micrófono")?;
        let (rate, chans) = (cfg.sample_rate() as f64, cfg.channels() as usize);
        info!("micrófono activado: {} Hz, {} canal/es", rate, chans);
        // muestras estéreo a 48 kHz (remuestreo lineal)
        let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);
        let step = rate / RATE as f64;
        let mut pos = 0.0f64;
        let mut prev = [0f32; CH];
        let err = |e| warn!("micrófono: {e}");
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(
                cfg.config(),
                move |data: &[f32], _| {
                    let mut out = Vec::with_capacity(data.len() * 2);
                    for fr in data.chunks(chans) {
                        let cur = [fr[0], *fr.get(1).unwrap_or(&fr[0])];
                        while pos < 1.0 {
                            let t = pos as f32;
                            out.push(prev[0] + (cur[0] - prev[0]) * t);
                            out.push(prev[1] + (cur[1] - prev[1]) * t);
                            pos += step;
                        }
                        pos -= 1.0;
                        prev = cur;
                    }
                    let _ = tx.try_send(out);
                },
                err,
                None,
            ),
            cpal::SampleFormat::I16 => dev.build_input_stream(
                cfg.config(),
                move |data: &[i16], _| {
                    let mut out = Vec::with_capacity(data.len() * 2);
                    for fr in data.chunks(chans) {
                        let a = fr[0] as f32 / 32768.0;
                        let cur = [a, fr.get(1).map(|v| *v as f32 / 32768.0).unwrap_or(a)];
                        while pos < 1.0 {
                            let t = pos as f32;
                            out.push(prev[0] + (cur[0] - prev[0]) * t);
                            out.push(prev[1] + (cur[1] - prev[1]) * t);
                            pos += step;
                        }
                        pos -= 1.0;
                        prev = cur;
                    }
                    let _ = tx.try_send(out);
                },
                err,
                None,
            ),
            f => bail!("formato del micrófono no soportado: {f:?}"),
        }
        .context("abrir el micrófono")?;
        stream.play().context("iniciar el micrófono")?;
        let mut enc = OpusEnc::new(64)?;
        let frame = 10 * MS * CH;
        let mut acc: Vec<f32> = Vec::with_capacity(frame * 8);
        let (mut pkts, mut prev_pkt, mut seq, mut payload) = (Vec::new(), Vec::new(), 0u32, Vec::with_capacity(1500));
        while !stop() {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(s) => acc.extend_from_slice(&s),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            while acc.len() >= frame {
                enc.encode(&acc[..frame], &mut pkts);
                acc.drain(..frame);
                for p in pkts.drain(..) {
                    // [secuencia u32][largo u16][paquete][paquete anterior] (como en win/audio.rs)
                    payload.clear();
                    payload.extend_from_slice(&seq.to_le_bytes());
                    payload.extend_from_slice(&(p.len() as u16).to_le_bytes());
                    payload.extend_from_slice(&p);
                    payload.extend_from_slice(&prev_pkt);
                    send(&payload);
                    prev_pkt = p;
                    seq = seq.wrapping_add(1);
                }
            }
        }
        info!("micrófono desactivado");
        Ok(())
    }

    struct OpusEnc {
        ctx: *mut ff::AVCodecContext,
        frame: *mut ff::AVFrame,
        pkt: *mut ff::AVPacket,
        pts: i64,
    }

    impl OpusEnc {
        fn new(kbps: u32) -> Result<Self> {
            unsafe {
                let name = std::ffi::CString::new("libopus").unwrap();
                let codec = ff::avcodec_find_encoder_by_name(name.as_ptr());
                if codec.is_null() {
                    bail!("FFmpeg sin libopus");
                }
                let ctx = ff::avcodec_alloc_context3(codec);
                (*ctx).sample_rate = RATE as i32;
                (*ctx).sample_fmt = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT;
                let mut l: ff::AVChannelLayout = std::mem::zeroed();
                ff::av_channel_layout_default(&mut l, CH as i32);
                (*ctx).ch_layout = l;
                (*ctx).bit_rate = kbps as i64 * 1000;
                (*ctx).time_base = ff::AVRational { num: 1, den: RATE as i32 };
                let mut opts: *mut ff::AVDictionary = std::ptr::null_mut();
                for (k, v) in [("application", "lowdelay"), ("frame_duration", "10")] {
                    let (k, v) = (std::ffi::CString::new(k).unwrap(), std::ffi::CString::new(v).unwrap());
                    ff::av_dict_set(&mut opts, k.as_ptr(), v.as_ptr(), 0);
                }
                let r = ff::avcodec_open2(ctx, codec, &mut opts);
                ff::av_dict_free(&mut opts);
                if r < 0 {
                    let mut c = ctx;
                    ff::avcodec_free_context(&mut c);
                    bail!("abrir Opus ({r})");
                }
                let frame = ff::av_frame_alloc();
                (*frame).nb_samples = (10 * MS) as i32;
                (*frame).format = ff::AVSampleFormat::AV_SAMPLE_FMT_FLT as i32;
                (*frame).sample_rate = RATE as i32;
                ff::av_channel_layout_copy(&mut (*frame).ch_layout, &(*ctx).ch_layout);
                if ff::av_frame_get_buffer(frame, 0) < 0 {
                    bail!("av_frame_get_buffer (micrófono)");
                }
                Ok(Self { ctx, frame, pkt: ff::av_packet_alloc(), pts: 0 })
            }
        }

        /// `pcm`: 10 ms estéreo intercalado.
        fn encode(&mut self, pcm: &[f32], out: &mut Vec<Vec<u8>>) {
            unsafe {
                if ff::av_frame_make_writable(self.frame) < 0 {
                    return;
                }
                std::ptr::copy_nonoverlapping(pcm.as_ptr(), (*self.frame).data[0] as *mut f32, pcm.len());
                (*self.frame).pts = self.pts;
                self.pts += (10 * MS) as i64;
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

    /// Cola compartida con el hilo del altavoz (muestras estéreo intercaladas a 48 kHz).
    #[derive(Default)]
    struct Queue {
        q: VecDeque<f32>,
        buffering: bool,
    }

    fn play(rx: &mpsc::Receiver<Vec<u8>>) -> Result<()> {
        let mut dec = OpusDec::new()?;
        let queue = Arc::new(Mutex::new(Queue { q: VecDeque::with_capacity(RATE), buffering: true }));
        let host = cpal::default_host();
        let dev = host.default_output_device().context("no hay altavoz")?;
        // Primero 48 kHz estéreo tal cual; si el dispositivo no lo admite, su formato con remuestreo.
        let want = cpal::StreamConfig { channels: CH as u16, sample_rate: RATE as u32, buffer_size: cpal::BufferSize::Default };
        let stream = match build(&dev, &want, queue.clone()) {
            Ok(s) => s,
            Err(e) => {
                let def = dev.default_output_config().context("formato del altavoz")?.config();
                info!("altavoz sin 48 kHz estéreo ({e:#}): uso {} Hz, {} canales", def.sample_rate, def.channels);
                build(&dev, &def, queue.clone())?
            }
        };
        stream.play().context("iniciar sonido")?;
        let mut depack = Depacketizer { last: None };
        let mut tmp = VecDeque::new();
        loop {
            let p = match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(p) => p,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    queue.lock().unwrap().buffering = true;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            };
            for chunk in depack.take(&p) {
                dec.decode(chunk, &mut tmp);
            }
            let mut g = queue.lock().unwrap();
            g.q.extend(tmp.drain(..));
            let queued = g.q.len() / CH;
            if queued > 80 * MS {
                // retraso acumulado (parón de red): fuera lo más viejo
                let drop = (queued - 30 * MS) * CH;
                g.q.drain(..drop);
            }
            if g.buffering && g.q.len() / CH >= 20 * MS {
                g.buffering = false;
            }
        }
    }

    fn build(dev: &cpal::Device, cfg: &cpal::StreamConfig, queue: Arc<Mutex<Queue>>) -> Result<cpal::Stream> {
        let out_ch = cfg.channels as usize;
        let step = RATE as f64 / cfg.sample_rate as f64; // muestras de 48 kHz por muestra de salida
        let mut pos = 0.0f64;
        let mut cur = [0f32; CH];
        let mut next = [0f32; CH];
        let s = dev
            .build_output_stream(
                cfg.clone(),
                move |data: &mut [f32], _| {
                    let mut g = queue.lock().unwrap();
                    if g.buffering {
                        data.fill(0.0);
                        return;
                    }
                    for frame in data.chunks_mut(out_ch) {
                        // remuestreo lineal (paso 1.0 = sin cambios)
                        pos += step;
                        while pos >= 1.0 {
                            pos -= 1.0;
                            cur = next;
                            if g.q.len() >= CH {
                                for c in next.iter_mut() {
                                    *c = g.q.pop_front().unwrap_or(0.0);
                                }
                            } else {
                                g.buffering = true;
                                next = [0.0; CH];
                            }
                        }
                        let t = pos as f32;
                        for (i, o) in frame.iter_mut().enumerate() {
                            let c = i.min(CH - 1);
                            *o = cur[c] + (next[c] - cur[c]) * t;
                        }
                    }
                },
                |e| warn!("altavoz: {e}"),
                None,
            )
            .context("abrir el altavoz")?;
        Ok(s)
    }

    /// Lleva la cuenta de secuencias para usar la copia del paquete anterior si se perdió uno.
    /// (Igual que en win/audio.rs.)
    struct Depacketizer {
        last: Option<u32>,
    }

    impl Depacketizer {
        fn take<'a>(&mut self, p: &'a [u8]) -> Vec<&'a [u8]> {
            if p.len() < 6 {
                return vec![];
            }
            let seq = u32::from_le_bytes(p[0..4].try_into().unwrap());
            let n = u16::from_le_bytes([p[4], p[5]]) as usize;
            let Some(cur) = p.get(6..6 + n) else { return vec![] };
            let prev = &p[6 + n..];
            let r = match self.last {
                Some(l) if seq.wrapping_sub(l) == 0 || seq.wrapping_sub(l) > u32::MAX / 2 => vec![],
                Some(l) if seq.wrapping_sub(l) == 2 && !prev.is_empty() => vec![prev, cur],
                _ => vec![cur],
            };
            if !r.is_empty() {
                self.last = Some(seq);
            }
            r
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
                let mut l: ff::AVChannelLayout = std::mem::zeroed();
                ff::av_channel_layout_default(&mut l, CH as i32);
                (*ctx).ch_layout = l;
                let r = ff::avcodec_open2(ctx, codec, std::ptr::null_mut());
                if r < 0 {
                    let mut c = ctx;
                    ff::avcodec_free_context(&mut c);
                    bail!("abrir decodificador Opus ({r})");
                }
                Ok(Self { ctx, frame: ff::av_frame_alloc(), pkt: ff::av_packet_alloc() })
            }
        }

        fn decode(&mut self, data: &[u8], out: &mut VecDeque<f32>) {
            unsafe {
                (*self.pkt).data = data.as_ptr() as *mut u8;
                (*self.pkt).size = data.len() as i32;
                let r = ff::avcodec_send_packet(self.ctx, self.pkt);
                (*self.pkt).data = std::ptr::null_mut();
                (*self.pkt).size = 0;
                if r < 0 && r != -11 {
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
                            let v = if planar { *(f.data[src_c] as *const f32).add(i) } else { *(f.data[0] as *const f32).add(i * chans + src_c) };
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
}
