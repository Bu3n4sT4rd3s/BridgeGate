//! El vídeo del otro PC en la GPU (YUV 4:2:0 en tres texturas R8), con OpenGL ES 3: común a los
//! pintores de Android (`pintor.rs`, EGL) y de iOS (`pintor_ios.rs`, EAGL).
use crate::video::Yuv;
use glow::HasContext;

pub struct Video {
    prog: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    tex: [glow::Texture; 3],
    /// Tamaño de la imagen (para el encuadre); 0 = sin imagen.
    pub w: usize,
    pub h: usize,
}

const VS: &str = r#"#version 300 es
in vec2 a_pos;
in vec2 a_uv;
out vec2 v_uv;
void main() { v_uv = a_uv; gl_Position = vec4(a_pos, 0.0, 1.0); }
"#;
const FS: &str = r#"#version 300 es
precision highp float;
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

impl Video {
    pub unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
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
    pub unsafe fn draw(&self, gl: &glow::Context, sw: f32, sh: f32) {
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

    /// Sube un fotograma a las texturas.
    pub fn subir(&mut self, gl: &glow::Context, img: &Yuv) {
        let (y, u, vv) = img.planes();
        unsafe {
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            for (i, (data, w, h, pitch)) in [(y, img.w, img.h, img.pitch), (u, img.w / 2, img.h / 2, img.pitch / 2), (vv, img.w / 2, img.h / 2, img.pitch / 2)].into_iter().enumerate() {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.tex[i]));
                gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, pitch as i32);
                if self.w != img.w || self.h != img.h {
                    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::R8 as i32, w as i32, h as i32, 0, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data[..pitch * (h - 1) + w])));
                } else {
                    gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, w as i32, h as i32, glow::RED, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&data[..pitch * (h - 1) + w])));
                }
            }
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        }
        self.w = img.w;
        self.h = img.h;
    }
}
