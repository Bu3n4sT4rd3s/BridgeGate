//! Pintor de Android: EGL (OpenGL ES 3) sobre la ventana nativa, egui con egui_glow y el vídeo
//! YUV 4:2:0 en tres texturas R8 (la GPU convierte el color, como en la Vita).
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

struct Video {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    tex: [glow::Texture; 3],
    /// Tamaño de la imagen (para el encuadre); 0 = sin imagen.
    w: usize,
    h: usize,
}

const VS: &str = r#"#version 300 es
in vec2 a_pos;
in vec2 a_uv;
out vec2 v_uv;
void main() { v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }
"#;
const FS: &str = r#"#version 300 es
precision mediump float;
in vec2 v_uv;
uniform sampler2D ty;
uniform sampler2D tu;
uniform sampler2D tv;
out vec4 color;
void main() {
    float y = texture(ty, v_uv).r * 255.0 - 16.0;
    float u = texture(tu, v_uv).r * 255.0 - 128.0;
    float v = texture(tv, v_uv).r * 255.0 - 128.0;
    vec3 c = vec3(1.164 * y + 1.596 * v, 1.164 * y - 0.392 * u - 0.813 * v, 1.164 * y + 2.017 * u) / 255.0;
    color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
"#;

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
        let gl = self.gl.clone();
        if self.video.is_none() {
            match unsafe { Video::new(&gl) } {
                Ok(v) => self.video = Some(v),
                Err(e) => {
                    tracing::error!("vídeo GL: {e}");
                    return;
                }
            }
        }
        let v = self.video.as_mut().unwrap();
        let (y, u, vv) = img.planes();
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (i, (data, w, h, pitch)) in [(y, img.w, img.h, img.pitch), (u, img.w / 2, img.h / 2, img.pitch / 2), (vv, img.w / 2, img.h / 2, img.pitch / 2)].into_iter().enumerate() {
                gl.bind_texture(glow::TEXTURE_2D, Some(v.tex[i]));
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, pitch as i32);
                if v.w != img.w || v.h != img.h {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, w as i32, h as i32, 0, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data[..pitch * (h - 1) + w])));
                } else {
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data[..pitch * (h - 1) + w])));
                }
            }
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
        v.w = img.w;
        v.h = img.h;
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

impl Video {
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let prog = gl.create_program()?;
            for (ty, src) in [(glow::VERTEX_SHADER, VS), (glow::FRAGMENT_SHADER, FS)] {
                let s = gl.create_shader(ty)?;
                gl.shader_source(s, src);
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    return Err(gl.get_shader_info_log(s));
                }
                gl.attach_shader(prog, s);
            }
            gl.bind_attrib_location(prog, 0, "a_pos");
            gl.bind_attrib_location(prog, 1, "a_uv");
            gl.link_program(prog);
            if !gl.get_program_link_status(prog) {
                return Err(gl.get_program_info_log(prog));
            }
            gl.use_program(Some(prog));
            for (i, n) in ["ty", "tu", "tv"].iter().enumerate() {
                let loc = gl.get_uniform_location(prog, n);
                gl.uniform_1_i32(loc.as_ref(), i as i32);
            }
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            let tex = [gl.create_texture()?, gl.create_texture()?, gl.create_texture()?];
            for t in tex.iter() {
                gl.bind_texture(glow::TEXTURE_2D, Some(*t));
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            }
            Ok(Self { prog, vao, vbo, tex, w: 0, h: 0 })
        }
    }

    /// La imagen encajada en la pantalla sin deformarla (bandas negras si hace falta).
    unsafe fn draw(&self, gl: &glow::Context, sw: f32, sh: f32) {
        let (iw, ih) = (self.w as f32, self.h as f32);
        let k = (sw / iw).min(sh / ih);
        let (x, y) = (iw * k / sw, ih * k / sh);
        #[rustfmt::skip]
        let v: [f32; 16] = [
            -x, -y, 0.0, 1.0,
             x, -y, 1.0, 1.0,
            -x,  y, 0.0, 0.0,
             x,  y, 1.0, 0.0,
        ];
        unsafe {
            gl.disable(glow::BLEND);
            gl.use_program(Some(self.prog));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let bytes = std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(&v));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STREAM_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 16, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, 16, 8);
            for (i, t) in self.tex.iter().enumerate() {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(*t));
            }
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(None);
            gl.disable_vertex_attrib_array(0);
            gl.disable_vertex_attrib_array(1);
        }
    }
}
