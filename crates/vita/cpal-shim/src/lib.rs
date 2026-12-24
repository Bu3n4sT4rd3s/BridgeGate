//! El trozo de la API de cpal que usa `app/src/ui/p5/sfx.rs`, sobre el altavoz de la Vita
//! (SceAudio, un puerto VOICE estéreo a 48 kHz). En iOS, el altavoz de
//! `crates/movil/ios/audio.m`; en lo demás no hay.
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
#[cfg(target_os = "ios")]
pub struct Stream(*mut std::ffi::c_void, *mut ios::Canal);
#[cfg(target_os = "ios")]
impl Drop for Stream {
    fn drop(&mut self) {
        // SAFETY: abiertos juntos en build_output_stream; tras pa_cerrar no hay más llamadas.
        unsafe {
            ios::pa_cerrar(self.0);
            drop(Box::from_raw(self.1));
        }
    }
}

/// El altavoz de iOS (RemoteIO, `crates/movil/ios/audio.m`): i16 estéreo a 48 kHz.
#[cfg(target_os = "ios")]
mod ios {
    use std::ffi::c_void;
    pub struct Canal {
        pub data: Box<dyn FnMut(&mut [f32], &super::OutputCallbackInfo) + Send>,
        pub f: Vec<f32>,
    }
    unsafe extern "C" {
        pub fn pa_altavoz_menus(cb: extern "C" fn(*mut c_void, *mut i16, usize), ctx: *mut c_void) -> *mut c_void;
        pub fn pa_cerrar(h: *mut c_void);
    }
    pub extern "C" fn sacar(ctx: *mut c_void, out: *mut i16, fotogramas: usize) {
        // SAFETY: `ctx` es el `Canal` de este altavoz y `out` tiene 2 canales.
        let (c, out) = unsafe { (&mut *(ctx as *mut Canal), std::slice::from_raw_parts_mut(out, fotogramas * 2)) };
        if c.f.len() < out.len() {
            c.f.resize(out.len(), 0.0);
        }
        let f = &mut c.f[..out.len()];
        (c.data)(f, &super::OutputCallbackInfo);
        for (o, x) in out.iter_mut().zip(f) {
            *o = (x.clamp(-1.0, 1.0) * 32767.0) as i16;
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub struct Stream(#[allow(dead_code)] Option<std::sync::Arc<std::sync::atomic::AtomicBool>>);
#[cfg(not(target_os = "ios"))]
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
            if cfg!(any(target_os = "vita", target_os = "ios")) { Some(Device) } else { None }
        }
    }
    impl DeviceTrait for Device {
        fn default_output_config(&self) -> Result<SupportedStreamConfig, DefaultStreamConfigError> {
            Ok(SupportedStreamConfig(StreamConfig { channels: 2, sample_rate: 48000 }))
        }
        #[cfg(target_os = "ios")]
        fn build_output_stream<D, E>(&self, _config: StreamConfig, data: D, _error: E, _timeout: Option<Duration>) -> Result<Stream, BuildStreamError>
        where
            D: FnMut(&mut [f32], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static,
        {
            let c = Box::into_raw(Box::new(ios::Canal { data: Box::new(data), f: vec![0.0; 8192] }));
            // SAFETY: `c` solo lo toca el hilo de audio hasta que `pa_cerrar` vuelve (en Drop).
            let h = unsafe { ios::pa_altavoz_menus(ios::sacar, c.cast()) };
            if h.is_null() {
                // SAFETY: sin altavoz no hay llamadas pendientes: `c` vuelve a ser nuestro.
                drop(unsafe { Box::from_raw(c) });
                return Err(Error("no se pudo abrir el altavoz del iPhone"));
            }
            Ok(Stream(h, c))
        }
        #[cfg(not(any(target_os = "vita", target_os = "ios")))]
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
