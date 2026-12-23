//! Codificador NVIDIA usando la API de NVENC directamente (sin FFmpeg).
//!
//! Por qué:
//! - **Recuperación sin keyframe**: si el PC1 pierde un frame, se le dice a NVENC que no use ese
//!   frame (ni los siguientes) como referencia y el próximo frame se apoya en el último que el PC1
//!   sí tiene. Sin el pico ni la espera de un keyframe entero. FFmpeg no da acceso a esto.
//! - **Drivers antiguos**: se usa la API 12.0 (driver 522+). La FFmpeg que llevamos exige la 13.1
//!   (driver 610+), y con un driver anterior se acababa usando el codificador de Windows.
//!
//! Si algo falla al abrirlo, `encode.rs` vuelve a los codificadores de FFmpeg de siempre.

use super::nvenc_sys::*;
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::ffi::c_void;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::core::Interface;

/// Frames que NVENC guarda como posibles referencias: si se pierde un frame de hace menos de
/// esto, se puede recuperar sin keyframe. HEVC nivel 5 admite 16 hasta ~1080p, 12 hasta 1440p
/// y 6 en 4K (más, y el decodificador podría rechazar el vídeo).
pub fn dpb_for(size: (u32, u32)) -> u32 {
    let px = size.0 as u64 * size.1 as u64;
    if px <= 2_228_224 {
        16
    } else if px <= 4_456_448 {
        12
    } else {
        6
    }
}

const fn sv(ver: u32) -> u32 {
    NVENCAPI_VERSION | (ver << 16) | (0x7 << 28)
}
const API_VERSION: u32 = NVENCAPI_MAJOR_VERSION | (NVENCAPI_MINOR_VERSION << 24);
const FUNCTION_LIST_VER: u32 = sv(2);
const OPEN_SESSION_EX_VER: u32 = sv(1);
const PRESET_CONFIG_VER: u32 = sv(4) | (1 << 31);
const CONFIG_VER: u32 = sv(8) | (1 << 31);
const INITIALIZE_PARAMS_VER: u32 = sv(5) | (1 << 31);
const RECONFIGURE_PARAMS_VER: u32 = sv(1) | (1 << 31);
const PIC_PARAMS_VER: u32 = sv(6) | (1 << 31);
const LOCK_BITSTREAM_VER: u32 = sv(2);
const MAP_INPUT_RESOURCE_VER: u32 = sv(4);
const REGISTER_RESOURCE_VER: u32 = sv(4);
const CREATE_BITSTREAM_BUFFER_VER: u32 = sv(1);

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> GUID {
    GUID { Data1: d1 as _, Data2: d2, Data3: d3, Data4: d4 }
}
const CODEC_H264: GUID = guid(0x6bc82762, 0x4e63, 0x4ca4, [0xaa, 0x85, 0x1e, 0x50, 0xf3, 0x21, 0xf6, 0xbf]);
const CODEC_HEVC: GUID = guid(0x790cdc88, 0x4522, 0x4d7b, [0x94, 0x25, 0xbd, 0xa9, 0x97, 0x5f, 0x76, 0x03]);
const PROFILE_H264_HIGH: GUID = guid(0xe7cbc309, 0x4f7a, 0x4b89, [0xaf, 0x2a, 0xd5, 0x37, 0xc9, 0x2b, 0xe3, 0x10]);
const PROFILE_HEVC_MAIN: GUID = guid(0xb514c39a, 0xb55b, 0x40fa, [0x87, 0x8f, 0xf1, 0x25, 0x3b, 0x4d, 0xfd, 0xec]);
const PRESET_P1: GUID = guid(0xfc0a8d3e, 0x45f8, 0x4cf8, [0x80, 0xc7, 0x29, 0x88, 0x71, 0x59, 0x0e, 0xbf]);

/// Si NVENC directo falla a mitad de sesión, no se vuelve a intentar hasta reiniciar el programa
/// (se usa FFmpeg como antes).
pub static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

type CreateInstance = unsafe extern "C" fn(*mut NV_ENCODE_API_FUNCTION_LIST) -> NVENCSTATUS;
type MaxVersion = unsafe extern "C" fn(*mut u32) -> NVENCSTATUS;

/// Llama a una función de la lista de NVENC y convierte el estado en error.
macro_rules! nv {
    ($s:expr, $f:ident ( $($a:expr),* )) => {{
        let f = $s.f.$f.context(concat!(stringify!($f), " no disponible"))?;
        let st = f($($a),*);
        if st != _NVENCSTATUS_NV_ENC_SUCCESS {
            bail!("{} falló: {}", stringify!($f), $s.last_error(st));
        }
    }};
}

pub struct NvEnc {
    f: NV_ENCODE_API_FUNCTION_LIST,
    enc: *mut c_void,
    init: NV_ENC_INITIALIZE_PARAMS,
    config: Box<NV_ENC_CONFIG>,
    bitstream: *mut c_void,
    /// Texturas ya registradas en NVENC: (puntero de la textura, slice) → recurso registrado.
    registered: HashMap<(usize, u32), (*mut c_void, ID3D11Texture2D)>,
    size: (u32, u32),
    fps: u32,
    rate_div: u32,
    /// Cuánto puede pesar una imagen, en veces la media.
    vbv: f32,
    ts: u64,
    pub hevc: bool,
    pub dpb: u32,
}

unsafe impl Send for NvEnc {}

impl NvEnc {
    /// `device`: el ID3D11Device (puntero COM crudo) donde están las texturas NV12.
    pub fn open(device: *mut c_void, codec: &str, size: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        if std::env::var("PUENTE_NVENC").is_ok_and(|v| v == "ffmpeg") {
            bail!("desactivado (PUENTE_NVENC=ffmpeg)");
        }
        if FAILED.load(std::sync::atomic::Ordering::Relaxed) {
            bail!("falló antes en esta sesión del programa");
        }
        let hevc = match codec {
            "hevc" => true,
            "h264" => false,
            _ => bail!("solo H.264 y HEVC"),
        };
        unsafe {
            use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
            // (no se libera nunca: la DLL se queda cargada mientras viva el programa)
            let lib = LoadLibraryW(windows::core::w!("nvEncodeAPI64.dll")).context("sin nvEncodeAPI64.dll (no es NVIDIA o falta el driver)")?;
            let maxv: MaxVersion = std::mem::transmute(GetProcAddress(lib, windows::core::s!("NvEncodeAPIGetMaxSupportedVersion")).context("NvEncodeAPIGetMaxSupportedVersion")?);
            let mut v = 0u32;
            if maxv(&mut v) != _NVENCSTATUS_NV_ENC_SUCCESS {
                bail!("NvEncodeAPIGetMaxSupportedVersion falló");
            }
            if v < (NVENCAPI_MAJOR_VERSION << 4 | NVENCAPI_MINOR_VERSION) {
                bail!("driver demasiado antiguo (API {}.{}; hace falta 12.0)", v >> 4, v & 0xf);
            }
            let create: CreateInstance = std::mem::transmute(GetProcAddress(lib, windows::core::s!("NvEncodeAPICreateInstance")).context("NvEncodeAPICreateInstance")?);
            let mut f: NV_ENCODE_API_FUNCTION_LIST = std::mem::zeroed();
            f.version = FUNCTION_LIST_VER;
            if create(&mut f) != _NVENCSTATUS_NV_ENC_SUCCESS {
                bail!("NvEncodeAPICreateInstance falló");
            }
            let mut s = Self {
                f,
                enc: std::ptr::null_mut(),
                init: std::mem::zeroed(),
                config: Box::new(std::mem::zeroed()),
                bitstream: std::ptr::null_mut(),
                registered: HashMap::new(),
                size,
                fps: fps.max(1),
                rate_div: 1,
                vbv: 1.0,
                ts: 0,
                hevc,
                dpb: dpb_for(size),
            };
            let mut p: NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS = std::mem::zeroed();
            p.version = OPEN_SESSION_EX_VER;
            p.deviceType = _NV_ENC_DEVICE_TYPE_NV_ENC_DEVICE_TYPE_DIRECTX;
            p.device = device;
            p.apiVersion = API_VERSION;
            let mut enc = std::ptr::null_mut();
            nv!(s, nvEncOpenEncodeSessionEx(&mut p, &mut enc));
            s.enc = enc;

            let codec_guid = if hevc { CODEC_HEVC } else { CODEC_H264 };
            let mut preset: NV_ENC_PRESET_CONFIG = std::mem::zeroed();
            preset.version = PRESET_CONFIG_VER;
            preset.presetCfg.version = CONFIG_VER;
            nv!(s, nvEncGetEncodePresetConfigEx(s.enc, codec_guid, PRESET_P1, NV_ENC_TUNING_INFO_NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY, &mut preset));
            *s.config = preset.presetCfg;
            let c = &mut *s.config;
            c.version = CONFIG_VER;
            c.profileGUID = if hevc { PROFILE_HEVC_MAIN } else { PROFILE_H264_HIGH };
            c.gopLength = NVENC_INFINITE_GOPLENGTH;
            c.frameIntervalP = 1; // sin B-frames
            let rc = &mut c.rcParams;
            rc.rateControlMode = _NV_ENC_PARAMS_RC_MODE_NV_ENC_PARAMS_RC_CBR;
            // AQ espacial: reparte mejor los bits (menos bloques en zonas oscuras)
            rc.set_enableAQ(1);
            rc.set_aqStrength(8);
            if hevc {
                let h = &mut c.encodeCodecConfig.hevcConfig;
                h.idrPeriod = NVENC_INFINITE_GOPLENGTH;
                h.set_repeatSPSPPS(1);
                h.set_chromaFormatIDC(1);
                h.maxNumRefFramesInDPB = s.dpb;
                h.numRefL0 = _NV_ENC_NUM_REF_FRAMES_NV_ENC_NUM_REF_FRAMES_1;
                let v = &mut h.hevcVUIParameters;
                v.videoSignalTypePresentFlag = 1;
                v.videoFormat = _NV_ENC_VUI_VIDEO_FORMAT_NV_ENC_VUI_VIDEO_FORMAT_UNSPECIFIED;
                v.videoFullRangeFlag = 0;
                v.colourDescriptionPresentFlag = 1;
                v.colourPrimaries = _NV_ENC_VUI_COLOR_PRIMARIES_NV_ENC_VUI_COLOR_PRIMARIES_BT709;
                v.transferCharacteristics = _NV_ENC_VUI_TRANSFER_CHARACTERISTIC_NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
                v.colourMatrix = _NV_ENC_VUI_MATRIX_COEFFS_NV_ENC_VUI_MATRIX_COEFFS_BT709;
            } else {
                let h = &mut c.encodeCodecConfig.h264Config;
                h.idrPeriod = NVENC_INFINITE_GOPLENGTH;
                h.set_repeatSPSPPS(1);
                h.chromaFormatIDC = 1;
                h.maxNumRefFrames = s.dpb;
                h.numRefL0 = _NV_ENC_NUM_REF_FRAMES_NV_ENC_NUM_REF_FRAMES_1;
                let v = &mut h.h264VUIParameters;
                v.videoSignalTypePresentFlag = 1;
                v.videoFormat = _NV_ENC_VUI_VIDEO_FORMAT_NV_ENC_VUI_VIDEO_FORMAT_UNSPECIFIED;
                v.videoFullRangeFlag = 0;
                v.colourDescriptionPresentFlag = 1;
                v.colourPrimaries = _NV_ENC_VUI_COLOR_PRIMARIES_NV_ENC_VUI_COLOR_PRIMARIES_BT709;
                v.transferCharacteristics = _NV_ENC_VUI_TRANSFER_CHARACTERISTIC_NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
                v.colourMatrix = _NV_ENC_VUI_MATRIX_COEFFS_NV_ENC_VUI_MATRIX_COEFFS_BT709;
            }
            s.set_rate(kbps);

            let i = &mut s.init;
            i.version = INITIALIZE_PARAMS_VER;
            i.encodeGUID = codec_guid;
            i.presetGUID = PRESET_P1;
            i.tuningInfo = NV_ENC_TUNING_INFO_NV_ENC_TUNING_INFO_ULTRA_LOW_LATENCY;
            i.encodeWidth = size.0;
            i.encodeHeight = size.1;
            i.darWidth = size.0;
            i.darHeight = size.1;
            i.maxEncodeWidth = size.0;
            i.maxEncodeHeight = size.1;
            i.frameRateNum = s.fps;
            i.frameRateDen = 1;
            i.enableEncodeAsync = 0;
            i.enablePTD = 1;
            i.encodeConfig = &mut *s.config;
            let mut init = s.init;
            nv!(s, nvEncInitializeEncoder(s.enc, &mut init));

            let mut b: NV_ENC_CREATE_BITSTREAM_BUFFER = std::mem::zeroed();
            b.version = CREATE_BITSTREAM_BUFFER_VER;
            nv!(s, nvEncCreateBitstreamBuffer(s.enc, &mut b));
            s.bitstream = b.bitstreamBuffer;
            Ok(s)
        }
    }

    fn last_error(&self, st: NVENCSTATUS) -> String {
        unsafe {
            if let Some(f) = self.f.nvEncGetLastErrorString
                && !self.enc.is_null()
            {
                let p = f(self.enc);
                if !p.is_null() {
                    let t = std::ffi::CStr::from_ptr(p).to_string_lossy();
                    if !t.is_empty() {
                        return format!("{t} ({st})");
                    }
                }
            }
        }
        format!("código {st}")
    }

    fn set_rate(&mut self, kbps: u32) {
        let fps = (self.fps / self.rate_div).max(1);
        let rc = &mut self.config.rcParams;
        rc.averageBitRate = kbps.saturating_mul(1000);
        rc.maxBitRate = rc.averageBitRate;
        // VBV de ~1 frame: ningún frame puede atascar la red con un pico de tamaño
        // (con el prototipo de nitidez, hasta 3: esa tarda más en llegar y lo tapa el esqueleto)
        rc.vbvBufferSize = (rc.averageBitRate as f32 / fps as f32 * self.vbv) as u32;
        rc.vbvInitialDelay = rc.vbvBufferSize;
    }

    fn reconfigure(&mut self) -> Result<()> {
        unsafe {
            self.init.frameRateNum = (self.fps / self.rate_div).max(1);
            self.init.encodeConfig = &mut *self.config;
            let mut r: NV_ENC_RECONFIGURE_PARAMS = std::mem::zeroed();
            r.version = RECONFIGURE_PARAMS_VER;
            r.reInitEncodeParams = self.init;
            nv!(self, nvEncReconfigureEncoder(self.enc, &mut r));
        }
        Ok(())
    }

    /// Cambia el bitrate en caliente (sin keyframe).
    pub fn set_bitrate(&mut self, kbps: u32) -> bool {
        self.set_rate(kbps);
        match self.reconfigure() {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("NVENC: {e:#}");
                false
            }
        }
    }

    /// Cuánto puede pesar una imagen, en veces la media (1 = como siempre).
    pub fn set_vbv(&mut self, frames: f32) {
        if frames != self.vbv {
            let kbps = self.config.rcParams.averageBitRate / 1000;
            self.vbv = frames;
            self.set_rate(kbps);
            if let Err(e) = self.reconfigure() {
                tracing::warn!("NVENC: {e:#}");
            }
        }
    }

    /// Con FPS a la mitad, el control de tasa reparte el bitrate entre los frames que de verdad se mandan.
    pub fn set_rate_div(&mut self, div: u32) {
        let div = div.max(1);
        if div != self.rate_div {
            let kbps = self.config.rcParams.averageBitRate / 1000;
            self.rate_div = div;
            self.set_rate(kbps);
            if let Err(e) = self.reconfigure() {
                tracing::warn!("NVENC: {e:#}");
            }
        }
    }

    /// Número interno del último frame codificado (para `invalidate`).
    pub fn last_ts(&self) -> u64 {
        self.ts
    }

    /// Que NVENC no use estos frames como referencia: el siguiente se apoyará en uno anterior que
    /// el PC1 sí tiene. Devuelve false si no se pudo (entonces hay que mandar un keyframe).
    pub fn invalidate(&mut self, ts: &[u64]) -> bool {
        let Some(f) = self.f.nvEncInvalidateRefFrames else { return false };
        for &t in ts {
            let st = unsafe { f(self.enc, t) };
            if st != _NVENCSTATUS_NV_ENC_SUCCESS {
                tracing::warn!("NVENC: invalidar frame {t}: {}", self.last_error(st));
                return false;
            }
        }
        true
    }

    /// Codifica la textura NV12 (`slice` = índice si es un array). Devuelve (datos, es keyframe).
    pub fn encode(&mut self, tex: &ID3D11Texture2D, slice: u32, force_idr: bool) -> Result<(Vec<u8>, bool)> {
        unsafe {
            let key = (tex.as_raw() as usize, slice);
            let reg = match self.registered.get(&key) {
                Some(r) => r.0,
                None => {
                    let mut r: NV_ENC_REGISTER_RESOURCE = std::mem::zeroed();
                    r.version = REGISTER_RESOURCE_VER;
                    r.resourceType = _NV_ENC_INPUT_RESOURCE_TYPE_NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
                    r.width = self.size.0;
                    r.height = self.size.1;
                    r.subResourceIndex = slice;
                    r.resourceToRegister = tex.as_raw();
                    r.bufferFormat = _NV_ENC_BUFFER_FORMAT_NV_ENC_BUFFER_FORMAT_NV12;
                    r.bufferUsage = _NV_ENC_BUFFER_USAGE_NV_ENC_INPUT_IMAGE;
                    nv!(self, nvEncRegisterResource(self.enc, &mut r));
                    self.registered.insert(key, (r.registeredResource, tex.clone()));
                    r.registeredResource
                }
            };
            let mut m: NV_ENC_MAP_INPUT_RESOURCE = std::mem::zeroed();
            m.version = MAP_INPUT_RESOURCE_VER;
            m.registeredResource = reg;
            nv!(self, nvEncMapInputResource(self.enc, &mut m));
            self.ts += 1;
            let mut p: NV_ENC_PIC_PARAMS = std::mem::zeroed();
            p.version = PIC_PARAMS_VER;
            p.inputWidth = self.size.0;
            p.inputHeight = self.size.1;
            p.inputBuffer = m.mappedResource;
            p.outputBitstream = self.bitstream;
            p.bufferFmt = m.mappedBufferFmt;
            p.pictureStruct = _NV_ENC_PIC_STRUCT_NV_ENC_PIC_STRUCT_FRAME;
            p.inputTimeStamp = self.ts;
            if force_idr {
                p.encodePicFlags = (_NV_ENC_PIC_FLAGS_NV_ENC_PIC_FLAG_FORCEIDR | _NV_ENC_PIC_FLAGS_NV_ENC_PIC_FLAG_OUTPUT_SPSPPS) as u32;
            }
            let r = (|| -> Result<(Vec<u8>, bool)> {
                super::step(5);
                nv!(self, nvEncEncodePicture(self.enc, &mut p));
                super::step(6);
                let mut l: NV_ENC_LOCK_BITSTREAM = std::mem::zeroed();
                l.version = LOCK_BITSTREAM_VER;
                l.outputBitstream = self.bitstream;
                nv!(self, nvEncLockBitstream(self.enc, &mut l));
                let data = std::slice::from_raw_parts(l.bitstreamBufferPtr as *const u8, l.bitstreamSizeInBytes as usize).to_vec();
                let key = l.pictureType == _NV_ENC_PIC_TYPE_NV_ENC_PIC_TYPE_IDR;
                nv!(self, nvEncUnlockBitstream(self.enc, self.bitstream));
                Ok((data, key))
            })();
            super::step(7);
            if let Some(unmap) = self.f.nvEncUnmapInputResource {
                unmap(self.enc, m.mappedResource);
            }
            r
        }
    }
}

impl Drop for NvEnc {
    fn drop(&mut self) {
        unsafe {
            if self.enc.is_null() {
                return;
            }
            if let Some(f) = self.f.nvEncUnregisterResource {
                for (_, (r, _)) in self.registered.drain() {
                    f(self.enc, r);
                }
            }
            if !self.bitstream.is_null()
                && let Some(f) = self.f.nvEncDestroyBitstreamBuffer
            {
                f(self.enc, self.bitstream);
            }
            if let Some(f) = self.f.nvEncDestroyEncoder {
                f(self.enc);
            }
        }
    }
}
