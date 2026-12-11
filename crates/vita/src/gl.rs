//! Pintor de egui sobre vitaGL con la tubería fija (GL 1.x): arrays de vértices intercalados
//! (pos, uv, color) como `epaint::Vertex`, textura × color de vértice (GL_MODULATE) y mezcla
//! premultiplicada (ONE, ONE_MINUS_SRC_ALPHA). Sin shaders GLSL propios.
#![allow(non_snake_case, clippy::upper_case_acronyms)]

use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId, Vertex};
use egui::{TextureFilter, TexturesDelta};
use std::collections::HashMap;
use std::ffi::c_void;

pub const W: i32 = 960;
pub const H: i32 = 544;

const GL_TRIANGLES: u32 = 0x0004;
const GL_UNSIGNED_BYTE: u32 = 0x1401;
const GL_UNSIGNED_SHORT: u32 = 0x1403;
const GL_FLOAT: u32 = 0x1406;
const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_RGBA: u32 = 0x1908;
const GL_BLEND: u32 = 0x0BE2;
const GL_ONE: u32 = 1;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_SCISSOR_TEST: u32 = 0x0C11;
const GL_DEPTH_TEST: u32 = 0x0B71;
const GL_CULL_FACE: u32 = 0x0B44;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_VERTEX_ARRAY: u32 = 0x8074;
const GL_COLOR_ARRAY: u32 = 0x8076;
const GL_TEXTURE_COORD_ARRAY: u32 = 0x8078;
const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
const GL_TEXTURE_WRAP_S: u32 = 0x2802;
const GL_TEXTURE_WRAP_T: u32 = 0x2803;
const GL_NEAREST: i32 = 0x2600;
const GL_LINEAR: i32 = 0x2601;
const GL_CLAMP_TO_EDGE: i32 = 0x812F;
const GL_TEXTURE_ENV: u32 = 0x2300;
const GL_TEXTURE_ENV_MODE: u32 = 0x2200;
const GL_MODULATE: i32 = 0x2100;
const GL_PROJECTION: u32 = 0x1701;
const GL_MODELVIEW: u32 = 0x1700;
const GL_UNPACK_ALIGNMENT: u32 = 0x0CF5;

unsafe extern "C" {
    fn vglInitExtended(legacy_pool_size: i32, width: i32, height: i32, ram_threshold: i32, msaa: u32) -> u8;
    fn vglSwapBuffers(has_commondialog: u8);
    fn vglWaitVblankStart(enable: u8);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(mask: u32);
    fn glViewport(x: i32, y: i32, w: i32, h: i32);
    fn glMatrixMode(mode: u32);
    fn glLoadIdentity();
    fn glOrthof(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32);
    fn glEnable(cap: u32);
    fn glDisable(cap: u32);
    fn glBlendFunc(s: u32, d: u32);
    fn glTexEnvi(target: u32, pname: u32, param: i32);
    fn glEnableClientState(cap: u32);
    fn glGenTextures(n: i32, out: *mut u32);
    fn glDeleteTextures(n: i32, tex: *const u32);
    fn glBindTexture(target: u32, tex: u32);
    fn glTexParameteri(target: u32, pname: u32, param: i32);
    fn glTexImage2D(target: u32, level: i32, internal: i32, w: i32, h: i32, border: i32, format: u32, ty: u32, px: *const c_void);
    fn glTexSubImage2D(target: u32, level: i32, x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, px: *const c_void);
    fn glPixelStorei(pname: u32, param: i32);
    fn glScissor(x: i32, y: i32, w: i32, h: i32);
    fn glVertexPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void);
    fn glTexCoordPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void);
    fn glColorPointer(size: i32, ty: u32, stride: i32, ptr: *const c_void);
    fn glDrawElements(mode: u32, count: i32, ty: u32, idx: *const c_void);
}

/// Arranca vitaGL a 960×544 con sincronía vertical.
pub fn init() {
    unsafe {
        vglInitExtended(0x10_0000, W, H, 0x100_0000, 0);
        vglWaitVblankStart(1);
    }
}

pub fn swap() {
    unsafe { vglSwapBuffers(0) }
}

#[derive(Default)]
pub struct Painter {
    textures: HashMap<TextureId, (u32, [usize; 2])>,
}

impl Painter {
    pub fn paint(&mut self, delta: &TexturesDelta, prims: Vec<ClippedPrimitive>, ppp: f32) {
        for (id, ds) in &delta.set {
            for d in ds.iter() {
                self.set_texture(*id, d);
            }
        }
        unsafe {
            glViewport(0, 0, W, H);
            glDisable(GL_SCISSOR_TEST);
            glClearColor(0.043, 0.043, 0.047, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glMatrixMode(GL_PROJECTION);
            glLoadIdentity();
            glOrthof(0.0, W as f32 / ppp, H as f32 / ppp, 0.0, -1.0, 1.0);
            glMatrixMode(GL_MODELVIEW);
            glLoadIdentity();
            glDisable(GL_DEPTH_TEST);
            glDisable(GL_CULL_FACE);
            glEnable(GL_BLEND);
            glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
            glEnable(GL_TEXTURE_2D);
            glTexEnvi(GL_TEXTURE_ENV, GL_TEXTURE_ENV_MODE, GL_MODULATE);
            glEnableClientState(GL_VERTEX_ARRAY);
            glEnableClientState(GL_TEXTURE_COORD_ARRAY);
            glEnableClientState(GL_COLOR_ARRAY);
            glEnable(GL_SCISSOR_TEST);
        }
        for cp in prims {
            let Primitive::Mesh(mesh) = cp.primitive else { continue };
            let Some(&(tex, _)) = self.textures.get(&mesh.texture_id) else { continue };
            let c = cp.clip_rect;
            let x0 = (c.min.x * ppp).floor().clamp(0.0, W as f32) as i32;
            let y0 = (c.min.y * ppp).floor().clamp(0.0, H as f32) as i32;
            let x1 = (c.max.x * ppp).ceil().clamp(0.0, W as f32) as i32;
            let y1 = (c.max.y * ppp).ceil().clamp(0.0, H as f32) as i32;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            unsafe {
                glScissor(x0, H - y1, x1 - x0, y1 - y0);
                glBindTexture(GL_TEXTURE_2D, tex);
            }
            for m in mesh.split_to_u16() {
                if m.indices.is_empty() {
                    continue;
                }
                let stride = std::mem::size_of::<Vertex>() as i32;
                let base = m.vertices.as_ptr() as *const u8;
                unsafe {
                    glVertexPointer(2, GL_FLOAT, stride, base as *const c_void);
                    glTexCoordPointer(2, GL_FLOAT, stride, base.add(8) as *const c_void);
                    glColorPointer(4, GL_UNSIGNED_BYTE, stride, base.add(16) as *const c_void);
                    glDrawElements(GL_TRIANGLES, m.indices.len() as i32, GL_UNSIGNED_SHORT, m.indices.as_ptr() as *const c_void);
                }
            }
        }
        for id in &delta.free {
            if let Some((tex, _)) = self.textures.remove(id) {
                unsafe { glDeleteTextures(1, &tex) };
            }
        }
    }

    fn set_texture(&mut self, id: TextureId, d: &egui::epaint::ImageDelta) {
        let ImageData::Color(img) = &d.image;
        let [w, h] = img.size;
        let px = img.pixels.as_ptr() as *const c_void;
        let filt = |f: TextureFilter| if f == TextureFilter::Nearest { GL_NEAREST } else { GL_LINEAR };
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            match (d.pos, self.textures.get(&id)) {
                (Some([x, y]), Some(&(tex, _))) => {
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexSubImage2D(GL_TEXTURE_2D, 0, x as i32, y as i32, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, px);
                }
                (_, existing) => {
                    let tex = match existing {
                        Some(&(t, _)) => t,
                        None => {
                            let mut t = 0;
                            glGenTextures(1, &mut t);
                            t
                        }
                    };
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filt(d.options.minification));
                    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, filt(d.options.magnification));
                    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
                    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
                    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as i32, w as i32, h as i32, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
                    self.textures.insert(id, (tex, [w, h]));
                }
            }
        }
    }
}
