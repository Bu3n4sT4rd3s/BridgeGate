//! Pintor de Android: EGL (OpenGL ES 3) sobre la ventana nativa, egui con egui_glow y el vídeo
//! YUV 4:2:0 en tres texturas R8 (la GPU convierte el color, como en la Vita).
use crate::pintor_video::Video;
use crate::video::Yuv;
use egui::epaint::ClippedPrimitive;
use egui::TexturesDelta;
use glow::HasContext;
use khronos_egl as egl;
use std::sync::Arc;

type Egl = egl::Instance<egl::Static>;

pub struct Pintor {
    egl: Egl,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
    surface: Option<egl::Surface>,
    pub gl: Arc<glow::Context>,
    painter: egui_glow::Painter,
    video: Option<Video>,
    /// Tamaño de la superficie en píxeles.
    pub w: u32,
    pub h: u32,
}

impl Pintor {
    /// Crea el contexto y la superficie sobre `window` (ANativeWindow*).
    pub fn new(window: *mut std::ffi::c_void) -> anyhow::Result<Self> {
        let egl = egl::Instance::new(egl::Static);
        let display = unsafe { egl.get_display(egl::DEFAULT_DISPLAY) }.ok_or_else(|| anyhow::anyhow!("sin pantalla EGL"))?;
        egl.initialize(display)?;
        let attrs = [egl::RED_SIZE, 8, egl::GREEN_SIZE, 8, egl::BLUE_SIZE, 8, egl::ALPHA_SIZE, 8, egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::SURFACE_TYPE, egl::WINDOW_BIT, egl::NONE];
        let config = egl.choose_first_config(display, &attrs)?.ok_or_else(|| anyhow::anyhow!("sin configuración EGL"))?;
        let context = egl.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE])?;
        let surface = unsafe { egl.create_window_surface(display, config, window as egl::NativeWindowType, None) }?;
        egl.make_current(display, Some(surface), Some(surface), Some(context))?;
        let _ = egl.swap_interval(display, 1);
        // (las funciones del núcleo de GLES, de libGLESv3; las extensiones, de EGL)
        let gles = unsafe { libc::dlopen(c"libGLESv3.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        let gl = unsafe {
            glow::Context::from_loader_function(|s| {
                let c = std::ffi::CString::new(s).unwrap();
                let p = if gles.is_null() { std::ptr::null_mut() } else { libc::dlsym(gles, c.as_ptr()) };
                if !p.is_null() {
                    return p as *const _;
                }
                match egl.get_proc_address(s) {
                    Some(f) => f as *const _,
                    None => std::ptr::null(),
                }
            })
        };
        let gl = Arc::new(gl);
        let painter = egui_glow::Painter::new(gl.clone(), "", None, false).map_err(|e| anyhow::anyhow!("egui_glow: {e}"))?;
        let mut p = Self { egl, display, config, context, surface: Some(surface), gl, painter, video: None, w: 0, h: 0 };
        p.medir();
        Ok(p)
    }

    pub fn medir(&mut self) {
        if let Some(s) = self.surface {
            self.w = self.egl.query_surface(self.display, s, egl::WIDTH).unwrap_or(0) as u32;
            self.h = self.egl.query_surface(self.display, s, egl::HEIGHT).unwrap_or(0) as u32;
        }
    }

    /// La ventana desaparece (la app pasa a segundo plano): se suelta la superficie, el contexto sigue.
    pub fn soltar_ventana(&mut self) {
        if let Some(s) = self.surface.take() {
            let _ = self.egl.make_current(self.display, None, None, Some(self.context));
            let _ = self.egl.destroy_surface(self.display, s);
        }
    }

    /// Vuelve la ventana (o cambia de tamaño).
    pub fn ventana(&mut self, window: *mut std::ffi::c_void) -> anyhow::Result<()> {
        self.soltar_ventana();
        let s = unsafe { self.egl.create_window_surface(self.display, self.config, window as egl::NativeWindowType, None) }?;
        self.egl.make_current(self.display, Some(s), Some(s), Some(self.context))?;
        self.surface = Some(s);
        self.medir();
        Ok(())
    }

    pub fn tiene_ventana(&self) -> bool {
        self.surface.is_some()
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
        if self.surface.is_none() {
            return;
        }
        let gl = self.gl.clone();
        unsafe {
            gl.viewport(0, 0, self.w as i32, self.h as i32);
            gl.disable(glow::SCISSOR_TEST);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
        if con_video {
            if let Some(v) = &self.video {
                if v.w > 0 {
                    unsafe { v.draw(&gl, self.w as f32, self.h as f32) };
                }
            }
        }
        self.painter.paint_and_update_textures([self.w, self.h], ppp, &prims, delta);
        if let Some(s) = self.surface {
            if let Err(e) = self.egl.swap_buffers(self.display, s) {
                tracing::warn!("swap_buffers: {e}");
            }
        }
    }
}
