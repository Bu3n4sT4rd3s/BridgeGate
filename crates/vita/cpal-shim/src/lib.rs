//! El trozo de la API de cpal que usa `app/src/ui/p5/sfx.rs`. De momento no hay altavoz (los
//! sonidos de la interfaz se callan); el sonido de la Vita (SceAudio) llega en la V2.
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
pub struct Stream;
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
            None
        }
    }
    impl DeviceTrait for Device {
        fn default_output_config(&self) -> Result<SupportedStreamConfig, DefaultStreamConfigError> {
            Ok(SupportedStreamConfig(StreamConfig { channels: 2, sample_rate: 48000 }))
        }
        fn build_output_stream<D, E>(&self, _config: StreamConfig, _data: D, _error: E, _timeout: Option<Duration>) -> Result<Stream, BuildStreamError>
        where
            D: FnMut(&mut [f32], &OutputCallbackInfo) + Send + 'static,
            E: FnMut(StreamError) + Send + 'static,
        {
            Err(Error("sin altavoz"))
        }
    }
    impl StreamTrait for Stream {
        fn play(&self) -> Result<(), PlayStreamError> {
            Ok(())
        }
    }
}
