//! Pintor de iOS: OpenGL ES 3 (EAGL) con egui_glow y el vídeo YUV (`pintor_video.rs`). El contexto,
//! la superficie y el cambio de búfer los lleva `ios/main.m`, que deja su framebuffer enlazado.
use crate::pintor_video::Video;
use crate::video::Yuv;
use egui::TexturesDelta;
use egui::epaint::ClippedPrimitive;
use glow::HasContext;
use std::sync::Arc;

pub struct Pintor {
    gl: Arc<glow::Context>,
    painter: egui_glow::Painter,
    video: Option<Video>,
    /// Tamaño de la superficie en píxeles.
    pub w: u32,
    pub h: u32,
}

impl Pintor {
    /// Con el contexto EAGL ya puesto en este hilo.
    pub fn new() -> anyhow::Result<Self> {
        // SAFETY: OpenGLES.framework va enlazado: sus funciones se buscan por nombre.
        let gl = Arc::new(unsafe {
            glow::Context::from_loader_function(|s| {
                let c = std::ffi::CString::new(s).unwrap();
                libc::dlsym(libc::RTLD_DEFAULT, c.as_ptr()) as *const _
            })
        });
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false).map_err(|e| anyhow::anyhow!("egui_glow: {e}"))?;
        Ok(Self { gl, painter, video: None, w: 0, h: 0 })
    }

    pub fn set_video(&mut self, img: &Yuv) {
        if self.video.is_none() {
            match unsafe { Video::new(&self.gl) } {
                Ok(v) => self.video = Some(v),
                Err(e) => {
                    tracing::error!("vídeo GL: {e}");
                    return;
                }
            }
        }
        self.video.as_mut().unwrap().subir(&self.gl, img);
    }

    pub fn soltar_video(&mut self) {
        if let Some(v) = self.video.as_mut() {
            v.w = 0;
            v.h = 0;
        }
    }

    pub fn paint(&mut self, delta: &mut TexturesDelta, prims: Vec<ClippedPrimitive>, ppp: f32, con_video: bool) {
        unsafe {
            self.gl.viewport(0, 0, self.w as i32, self.h as i32);
            self.gl.disable(glow::SCISSOR_TEST);
            self.gl.clear_color(0.0, 0.0, 0.0, 1.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
        }
        if con_video
            && let Some(v) = self.video.as_ref().filter(|v| v.w > 0)
        {
            unsafe { v.draw(&self.gl, self.w as f32, self.h as f32) };
        }
        self.painter.paint_and_update_textures([self.w, self.h], ppp, &prims, delta);
    }
}
