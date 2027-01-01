//! Esqueleto (prototipo «Esqueleto y Detalle», investigacion/prototipo-esqueleto-plan.md): una
//! versión pequeña (≈480×270) de cada captura, codificada aparte a 100-200 kbps y enviada en un solo
//! paquete con la copia de la anterior. Si el detalle de una imagen no llega a tiempo, el PC1 pinta
//! esta (reconstruida) en vez de quedarse congelado.

use super::HwDevice;
use super::encode::Encoder;
use super::vproc::VideoProc;
use crate::net::SkelFrame;
use anyhow::Result;
use std::collections::HashMap;
use tracing::{info, warn};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709};

/// Ancho del esqueleto (el alto, con la proporción del vídeo).
pub const WIDTH: u32 = 480;

/// Caudal del esqueleto según lo que da la red: 200 kbps con más de 4 Mbps (menos del 5 %), si no 100.
/// `now`: el de ahora (con margen: cerca de 4 Mbps cambiaba varias veces por segundo).
pub fn kbps_for(total_kbps: u32, now: u32) -> u32 {
    if total_kbps > if now >= 200 { 3500 } else { 4300 } { 200 } else { 100 }
}

/// Tamaño del esqueleto para un vídeo de `out` (par, mínimo 64 de alto).
pub fn size_for(out: (u32, u32)) -> (u32, u32) {
    let h = ((WIDTH as u64 * out.1 as u64 / out.0.max(1) as u64) as u32).max(64) & !1;
    (WIDTH, h)
}

pub struct SkelEnc {
    enc: Encoder,
    size: (u32, u32),
    fps: u32,
    pub kbps: u32,
    /// Lo que se le pide al codificador (según los fps que llegan de verdad), imágenes por segundo
    /// medidas, captura anterior y último ajuste.
    asked: u32,
    real_fps: f64,
    last_cap: u64,
    tuned_us: u64,
    vp: Option<VideoProc>,
    in_views: HashMap<usize, ID3D11VideoProcessorInputView>,
    out_views: HashMap<(usize, u32), ID3D11VideoProcessorOutputView>,
    id: u32,
    prev: Option<SkelFrame>,
    /// Bytes y tiempo de codificación (para el registro cada 5 s).
    pub bytes: u64,
    pub enc_us: u64,
    pub frames: u64,
}

impl SkelEnc {
    pub fn open(hw: &HwDevice, out: (u32, u32), fps: u32, kbps: u32) -> Result<Self> {
        // (los números siguen siempre hacia delante aunque se vuelva a abrir: el PC1 tira los que
        // no superan el último que vio)
        let size = size_for(out);
        let enc = Encoder::open_ffmpeg(hw, "h264", size, fps, kbps)?;
        info!("esqueleto: {} {}x{} {fps} fps {kbps} kbps", enc.name, size.0, size.1);
        Ok(Self { enc, size, fps, kbps, asked: kbps, real_fps: fps as f64, last_cap: 0, tuned_us: 0, vp: None, in_views: HashMap::new(), out_views: HashMap::new(), id: (super::now_us() / 1000) as u32, prev: None, bytes: 0, enc_us: 0, frames: 0 })
    }

    pub fn set_kbps(&mut self, kbps: u32) {
        if kbps != self.kbps && self.ask(kbps) {
            info!("esqueleto: {kbps} kbps");
            self.kbps = kbps;
        }
    }

    fn ask(&mut self, kbps: u32) -> bool {
        let k = crate::net::skel_enc_kbps(kbps, self.fps, self.real_fps);
        let ok = k == self.asked || self.enc.set_bitrate(k, self.fps);
        if ok {
            self.asked = k;
        }
        ok
    }

    /// Sigue los fps de verdad (los del juego o los que deja la red): cada 2 s como mucho y solo si
    /// el caudal cambia un 15 % o más.
    fn follow_fps(&mut self, capture_us: u64) {
        let gap = capture_us.saturating_sub(std::mem::replace(&mut self.last_cap, capture_us));
        if !(1_000..=1_000_000).contains(&gap) {
            return; // (la primera, o tras una pausa larga)
        }
        let gap_avg = 1e6 / self.real_fps;
        self.real_fps = 1e6 / (gap_avg * 0.95 + gap as f64 * 0.05);
        if capture_us.saturating_sub(self.tuned_us) < 2_000_000 {
            return;
        }
        self.tuned_us = capture_us;
        let want = crate::net::skel_enc_kbps(self.kbps, self.fps, self.real_fps);
        if want.abs_diff(self.asked) * 100 >= self.asked * 15 && self.ask(self.kbps) {
            info!("esqueleto: el vídeo va a {:.0} fps de {}: se piden {want} kbps para que salgan {}", self.real_fps, self.fps, self.kbps);
        }
    }

    /// Codifica la captura `src` (de tamaño `cap`), colocada en `picture` (rectángulo dentro del
    /// vídeo principal de tamaño `out`), igual que el detalle.
    #[allow(clippy::too_many_arguments)]
    pub fn encode(&mut self, device: &ID3D11Device, ctx: &ID3D11DeviceContext, src: &ID3D11Texture2D, cap: (u32, u32), picture: RECT, out: (u32, u32), capture_us: u64, key: bool) -> Result<Option<SkelFrame>> {
        let t0 = super::now_us();
        self.follow_fps(capture_us);
        if self.vp.as_ref().is_none_or(|v| v.in_size != cap) {
            self.vp = Some(VideoProc::new(device, ctx, cap, self.size, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709)?);
            self.in_views.clear();
            self.out_views.clear();
        }
        let v = self.vp.as_ref().unwrap();
        let in_key = windows::core::Interface::as_raw(src) as usize;
        if !self.in_views.contains_key(&in_key) {
            if self.in_views.len() > 16 {
                self.in_views.clear();
            }
            self.in_views.insert(in_key, v.input_view(src, 0)?);
        }
        let surface = self.enc.surface()?;
        let okey = (windows::core::Interface::as_raw(&surface.texture) as usize, surface.slice);
        if !self.out_views.contains_key(&okey) {
            let o = v.output_view(&surface.texture, surface.slice)?;
            self.out_views.insert(okey, o);
        }
        // (la misma colocación que el detalle, a escala)
        let sx = |x: i32| (x as i64 * self.size.0 as i64 / out.0.max(1) as i64) as i32;
        let sy = |y: i32| (y as i64 * self.size.1 as i64 / out.1.max(1) as i64) as i32;
        let dst = RECT { left: sx(picture.left), top: sy(picture.top), right: sx(picture.right), bottom: sy(picture.bottom) };
        let srect = RECT { left: 0, top: 0, right: cap.0 as i32, bottom: cap.1 as i32 };
        v.blt(&self.in_views[&in_key], &self.out_views[&okey], srect, dst)?;
        let packets = self.enc.encode(surface, key)?;
        self.enc_us += (super::now_us() - t0).max(0) as u64;
        let mut last = None;
        for p in packets {
            if p.data.is_empty() {
                continue;
            }
            self.id = self.id.wrapping_add(1);
            self.bytes += p.data.len() as u64;
            self.frames += 1;
            last = Some(SkelFrame { capture_us, id: self.id, key: p.key, data: p.data });
        }
        Ok(last)
    }

    /// Paquetes `kind::SKEL` de `f` (con la copia de la anterior) y la guarda como anterior.
    pub fn packets(&mut self, f: SkelFrame) -> Vec<Vec<u8>> {
        let ps = crate::net::skel_packets(&f, self.prev.as_ref());
        if ps.len() > 1 && f.key {
            // (normal al empezar: la primera es grande)
        } else if f.data.len() > crate::net::MAX_PAYLOAD - 20 {
            warn!("esqueleto: imagen de {} bytes (troceada)", f.data.len());
        }
        self.prev = Some(f);
        ps
    }
}
