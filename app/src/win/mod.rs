//! Piezas específicas de Windows: D3D11, FFmpeg (D3D11VA), captura, codificación,
//! decodificación, renderizado e inyección de entradas.

pub mod audio;
pub mod autostart;
pub mod capture;
pub(crate) use crate::clip;
pub mod clipboard;
pub mod cursor;
pub mod decode;
pub mod crash;
pub mod desktop;
pub mod diag;
pub mod encode;
pub mod ensanche;
pub mod esqueleto;
pub mod zonas;
pub mod nitidez;
pub mod nvenc;
pub mod diag_video;
mod nvenc_sys;
pub mod firewall;
pub mod hw;
pub mod icon;
pub mod hotkeys;
pub mod bloqueo;
pub mod hud;
pub mod toast;
pub mod inject;
pub mod kbd;
pub mod install;
pub mod discord;
pub mod library;
pub mod losetas;
pub mod mouse;
pub mod overlay_fx;
pub(crate) use crate::pads as pads_client;
pub mod pads_host;
pub mod privacy;
pub mod render;
pub mod screens;
pub mod service;
pub mod tray;
pub mod vdisplay;
pub mod ventana;
pub mod vproc;
pub mod wake;
pub mod wgc;
pub mod wlan;

use anyhow::{Context, Result, bail};
use ffmpeg_sys_next as ff;
use std::{sync::OnceLock, time::Instant};
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1},
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
            },
            Dxgi::{IDXGIAdapter, IDXGIAdapter1, IDXGIDevice},
        },
        Media::timeBeginPeriod,
    },
    core::Interface,
};

/// Reloj monotónico en µs desde el arranque del proceso (cada PC tiene el suyo; el cliente
/// estima el desfase con PING/PONG).
pub fn now_us() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// Temporizador del sistema a 1 ms (sleep y timeouts precisos).
pub fn high_res_timer() {
    unsafe {
        timeBeginPeriod(1);
    }
}

/// Crea un dispositivo D3D11 con soporte de vídeo, protegido para uso multihilo
/// (FFmpeg y nuestro código lo usan a la vez).
pub fn create_device(adapter: Option<&IDXGIAdapter1>) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let adapter: Option<IDXGIAdapter> = adapter.map(|a| a.cast()).transpose()?;
    let driver = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
    let try_create = |adapter: Option<&IDXGIAdapter>, driver, flags| -> windows::core::Result<(Option<ID3D11Device>, Option<ID3D11DeviceContext>)> {
        let (mut device, mut ctx) = (None, None);
        unsafe { D3D11CreateDevice(adapter, driver, HMODULE::default(), flags, Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx))? };
        Ok((device, ctx))
    };
    let video = D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    // Lo normal: la GPU con soporte de vídeo. Si no hay (PC sin GPU, el Windows de la autoprueba):
    // WARP (por CPU) con vídeo y, en último caso, sin vídeo.
    let (device, ctx) = match try_create(adapter.as_ref(), driver, video) {
        Ok(r) => r,
        Err(e) => {
            tracing::warn!("D3D11 con vídeo no disponible en esta GPU ({e}); pruebo WARP");
            try_create(None, D3D_DRIVER_TYPE_WARP, video)
                .or_else(|_| try_create(adapter.as_ref(), driver, D3D11_CREATE_DEVICE_BGRA_SUPPORT))
                .context("D3D11CreateDevice")?
        }
    };
    let device: ID3D11Device = device.context("sin dispositivo D3D11")?;
    let ctx: ID3D11DeviceContext = ctx.context("sin contexto D3D11")?;
    if let Ok(mt) = ctx.cast::<ID3D11Multithread>() {
        unsafe {
            let _ = mt.SetMultithreadProtected(true);
        }
    }
    Ok((device, ctx))
}

/// Sube la prioridad de la GPU para este proceso, para que la captura y la codificación no se
/// queden sin turno cuando el juego satura la GPU (sin admin puede no tener efecto; no es fatal).
pub fn raise_gpu_priority(device: &ID3D11Device) {
    if let Ok(dxgi) = device.cast::<IDXGIDevice>() {
        unsafe {
            let _ = dxgi.SetGPUThreadPriority(7);
        }
    }
}

/// Contexto de dispositivo D3D11VA de FFmpeg que envuelve NUESTRO ID3D11Device, para que
/// codificador/decodificador y nuestro procesado de vídeo compartan texturas sin copias.
pub struct HwDevice {
    pub buf: *mut ff::AVBufferRef,
}

unsafe impl Send for HwDevice {}

impl HwDevice {
    pub fn new(device: &ID3D11Device) -> Result<Self> {
        unsafe {
            let buf = ff::av_hwdevice_ctx_alloc(ff::AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA);
            if buf.is_null() {
                bail!("av_hwdevice_ctx_alloc");
            }
            let hw = (*buf).data as *mut ff::AVHWDeviceContext;
            let d3d = (*hw).hwctx as *mut ff::AVD3D11VADeviceContext;
            // FFmpeg libera esta referencia al destruir el contexto → le damos una propia.
            (*d3d).device = device.clone().into_raw() as *mut ff::ID3D11Device;
            let r = ff::av_hwdevice_ctx_init(buf);
            if r < 0 {
                let mut b = buf;
                ff::av_buffer_unref(&mut b);
                bail!("av_hwdevice_ctx_init: {}", av_err(r));
            }
            Ok(Self { buf })
        }
    }
}

impl HwDevice {
    /// El ID3D11Device de FFmpeg (puntero COM sin referencia propia: vive lo que viva `self`).
    pub fn d3d_device_raw(&self) -> *mut std::ffi::c_void {
        if self.buf.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            let hw = (*self.buf).data as *mut ff::AVHWDeviceContext;
            let d3d = (*hw).hwctx as *mut ff::AVD3D11VADeviceContext;
            (*d3d).device as *mut std::ffi::c_void
        }
    }
}

impl Drop for HwDevice {
    fn drop(&mut self) {
        unsafe { ff::av_buffer_unref(&mut self.buf) }
    }
}

/// Lleva los avisos y errores internos de FFmpeg a nuestro log (por defecto se pierden en la
/// consola y suelen ser la única pista de por qué falla un codificador).
pub fn init_ffmpeg_log() {
    unsafe extern "C" fn cb(ptr: *mut std::ffi::c_void, level: i32, fmt: *const std::ffi::c_char, vl: ff::va_list) {
        if level > ff::AV_LOG_WARNING as i32 {
            return;
        }
        let mut buf = [0 as std::ffi::c_char; 1024];
        let mut prefix = 1;
        unsafe {
            ff::av_log_format_line2(ptr, level, fmt, vl, buf.as_mut_ptr(), buf.len() as i32, &mut prefix);
            let line = std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy();
            let line = line.trim_end();
            if line.is_empty() {
                return;
            }
            if level <= ff::AV_LOG_ERROR as i32 {
                tracing::error!("ffmpeg: {line}");
            } else {
                tracing::warn!("ffmpeg: {line}");
            }
        }
    }
    unsafe {
        ff::av_log_set_level(ff::AV_LOG_WARNING as i32);
        ff::av_log_set_callback(Some(cb));
    }
}

pub fn av_err(code: i32) -> String {
    let mut buf = [0 as std::ffi::c_char; 128];
    unsafe {
        ff::av_strerror(code, buf.as_mut_ptr(), buf.len());
        std::ffi::CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
    }
}

/// EAGAIN de FFmpeg (AVERROR(EAGAIN)) sin depender de constantes de libc.
pub const AVERROR_EAGAIN: i32 = -11;

thread_local! {
    /// Paso por el que va el bucle de vídeo de este hilo (para el vigía de host.rs).
    static STEP: std::sync::Arc<std::sync::atomic::AtomicU8> = Default::default();
}

pub fn step(n: u8) {
    STEP.with(|s| s.store(n, std::sync::atomic::Ordering::Relaxed));
}

/// El contador de pasos de este hilo, para mirarlo desde otro.
pub fn step_of_thread() -> std::sync::Arc<std::sync::atomic::AtomicU8> {
    STEP.with(|s| s.clone())
}

pub fn step_name(n: u8) -> &'static str {
    match n {
        0 => "esperar imagen o cambiar de captura",
        1 => "preparar",
        2 => "pedir superficie",
        3 => "convertir",
        4 => "NVENC: registrar",
        5 => "NVENC: codificar",
        6 => "NVENC: recoger",
        7 => "NVENC: soltar",
        8 => "sonda de la prueba",
        9 => "esqueleto",
        10 => "enviar",
        11 => "cursor",
        12 => "losetas",
        _ => "?",
    }
}
