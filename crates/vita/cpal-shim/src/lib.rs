//! El trozo de la API de cpal que usa `app/src/ui/p5/sfx.rs`, sobre el altavoz de la Vita
//! (SceAudio, un puerto VOICE estéreo a 48 kHz). Fuera de la Vita no hay altavoz.
use std::fmt;
use std::time::Duration;

#[derive(Debug)]
pub struct Error(&'static str);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Error {}
pub type BuildStreamError = Error;
pub type PlayStreamError = Error;
pub type DefaultStreamConfigError = Error;
pub type StreamError = Error;

pub struct Host;
pub struct Device;
pub struct Stream(#[allow(dead_code)] Option<std::sync::Arc<std::sync::atomic::AtomicBool>>);
impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(r) = &self.0 {
            r.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
}
pub struct OutputCallbackInfo;

#[derive(Clone, Debug)]
pub struct StreamConfig {
    pub channels: u16,
    pub sample_rate: u32,
}
pub struct SupportedStreamConfig(StreamConfig);
impl SupportedStreamConfig {
    pub fn config(&self) -> StreamConfig {
        self.0.clone()
    }
}

pub fn default_host() -> Host {
    Host
}

pub mod traits {
    use super::*;
    pub trait HostTrait {
        fn default_output_device(&self) -> Option<Device>;
    }
    pub trait DeviceTrait {
        fn default_output_config(&self) -> Result<SupportedStreamConfig, DefaultStreamConfigError>;
        fn build_output_stream<D, E>(&self, config: StreamConfig, data: D, error: E, timeout: Option<Duration>) -> Result<Stream, BuildStreamError>
        where
            D: FnMut(&mut [f32], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static;
    }
    pub trait StreamTrait {
        fn play(&self) -> Result<(), PlayStreamError>;
    }
    impl HostTrait for Host {
        fn default_output_device(&self) -> Option<Device> {
            if cfg!(target_os = "vita") { Some(Device) } else { None }
        }
    }
    impl DeviceTrait for Device {
        fn default_output_config(&self) -> Result<SupportedStreamConfig, DefaultStreamConfigError> {
            Ok(SupportedStreamConfig(StreamConfig { channels: 2, sample_rate: 48000 }))
        }
        #[cfg(not(target_os = "vita"))]
        fn build_output_stream<D, E>(&self, _config: StreamConfig, _data: D, _error: E, _timeout: Option<Duration>) -> Result<Stream, BuildStreamError>
        where
            D: FnMut(&mut [f32], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static,
        {
            Err(Error("sin altavoz"))
        }
        #[cfg(target_os = "vita")]
        fn build_output_stream<D, E>(&self, _config: StreamConfig, mut data: D, _error: E, _timeout: Option<Duration>) -> Result<Stream, BuildStreamError>
        where
            D: FnMut(&mut [f32], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static,
        {
            use std::sync::atomic::{AtomicBool, Ordering};
            use vitasdk_sys as sce;
            const GRAIN: usize = 256;
            // SAFETY: llamadas a SceAudio con un búfer que vive todo el hilo.
            let port = unsafe { sce::sceAudioOutOpenPort(sce::SCE_AUDIO_OUT_PORT_TYPE_VOICE, GRAIN as i32, 48000, sce::SCE_AUDIO_OUT_MODE_STEREO) };
            if port < 0 {
                return Err(Error("no se pudo abrir el altavoz de la Vita"));
            }
            unsafe {
                let mut vol = [32768i32, 32768];
                sce::sceAudioOutSetVolume(port, sce::SCE_AUDIO_VOLUME_FLAG_L_CH | sce::SCE_AUDIO_VOLUME_FLAG_R_CH, vol.as_mut_ptr());
            }
            let run = std::sync::Arc::new(AtomicBool::new(true));
            let r = run.clone();
            std::thread::Builder::new()
                .name("sfx-vita".into())
                .stack_size(64 * 1024)
                .spawn(move || {
                    let mut f = vec![0f32; GRAIN * 2];
                    let mut s = vec![0i16; GRAIN * 2];
                    while r.load(Ordering::Relaxed) {
                        data(&mut f, &OutputCallbackInfo);
                        for (o, x) in s.iter_mut().zip(&f) {
                            *o = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
                        }
                        // (bloquea hasta que hay sitio: marca el ritmo)
                        unsafe { sce::sceAudioOutOutput(port, s.as_ptr() as *const _) };
                    }
                    unsafe { sce::sceAudioOutReleasePort(port) };
                })
                .map_err(|_| Error("hilo del altavoz"))?;
            Ok(Stream(Some(run)))
        }
    }
    impl StreamTrait for Stream {
        fn play(&self) -> Result<(), PlayStreamError> {
            Ok(())
        }
    }
}
