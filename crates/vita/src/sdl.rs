//! Pintor de egui sobre el renderizador GXM de SDL3 (shaders precompilados: no necesita
//! libshacccg.suprx, al contrario que vitaGL). `SDL_RenderGeometryRaw` con los vértices de
//! epaint tal cual (pos y uv); los colores se pasan sin premultiplicar porque el renderizador
//! de la Vita solo mezcla en modo normal (SRC_ALPHA, 1-SRC_ALPHA), y las texturas igual.
#![allow(non_camel_case_types)]

use egui::epaint::{ClippedPrimitive, ImageData, Primitive, TextureId, Vertex};
use egui::{TextureFilter, TexturesDelta};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};

pub const W: i32 = 960;
pub const H: i32 = 544;

#[repr(C)]
struct SDL_Window(u8);
#[repr(C)]
struct SDL_Renderer(u8);
#[repr(C)]
struct SDL_Texture(u8);
#[repr(C)]
struct SDL_Surface(u8);
#[repr(C)]
struct SDL_Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct SDL_FColor {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

const SDL_INIT_VIDEO: u32 = 0x20;
const SDL_PIXELFORMAT_ABGR8888: u32 = 0x1676_2004; // bytes R,G,B,A en memoria
const SDL_PIXELFORMAT_IYUV: u32 = 0x5655_5949; // Y, U, V planar 4:2:0
const SDL_TEXTUREACCESS_STATIC: i32 = 0;
const SDL_TEXTUREACCESS_STREAMING: i32 = 1;
const SDL_EVENT_KEY_DOWN: u32 = 0x300;
const SDL_EVENT_TEXT_INPUT: u32 = 0x303;
const SDL_SCANCODE_RETURN: u32 = 40;

/// `SDL_Event` (unión de 128 bytes).
#[repr(C, align(8))]
struct SdlEvent([u8; 128]);

/// Lo que llega de SDL que no son los botones: el texto del teclado de la Vita (IME).
pub enum Evento {
    Texto(String),
    Intro,
}
const SDL_BLENDMODE_NONE: u32 = 0;
const SDL_BLENDMODE_BLEND: u32 = 1;
const SDL_SCALEMODE_NEAREST: i32 = 0;
const SDL_SCALEMODE_LINEAR: i32 = 1;

unsafe extern "C" {
    fn SDL_SetMainReady();
    fn SDL_Init(flags: u32) -> bool;
    fn SDL_GetError() -> *const c_char;
    fn SDL_CreateWindow(title: *const c_char, w: i32, h: i32, flags: u64) -> *mut SDL_Window;
    fn SDL_CreateRenderer(window: *mut SDL_Window, name: *const c_char) -> *mut SDL_Renderer;
    fn SDL_SetRenderVSync(r: *mut SDL_Renderer, vsync: i32) -> bool;
    fn SDL_PumpEvents();
    fn SDL_PollEvent(ev: *mut SdlEvent) -> bool;
    fn SDL_StartTextInput(w: *mut SDL_Window) -> bool;
    fn SDL_StopTextInput(w: *mut SDL_Window) -> bool;
    fn SDL_ScreenKeyboardShown(w: *mut SDL_Window) -> bool;
    fn SDL_RenderTexture(r: *mut SDL_Renderer, t: *mut SDL_Texture, src: *const c_void, dst: *const c_void) -> bool;
    fn SDL_SetRenderDrawColor(r: *mut SDL_Renderer, red: u8, g: u8, b: u8, a: u8) -> bool;
    fn SDL_RenderClear(r: *mut SDL_Renderer) -> bool;
    fn SDL_RenderPresent(r: *mut SDL_Renderer) -> bool;
    fn SDL_RenderReadPixels(r: *mut SDL_Renderer, rect: *const SDL_Rect) -> *mut SDL_Surface;
    fn SDL_SaveBMP(s: *mut SDL_Surface, file: *const c_char) -> bool;
    fn SDL_DestroySurface(s: *mut SDL_Surface);
    fn SDL_SetRenderClipRect(r: *mut SDL_Renderer, rect: *const SDL_Rect) -> bool;
    fn SDL_CreateTexture(r: *mut SDL_Renderer, format: u32, access: i32, w: i32, h: i32) -> *mut SDL_Texture;
    fn SDL_UpdateYUVTexture(t: *mut SDL_Texture, rect: *const SDL_Rect, y: *const u8, yp: i32, u: *const u8, up: i32, v: *const u8, vp: i32) -> bool;
    fn SDL_UpdateTexture(t: *mut SDL_Texture, rect: *const SDL_Rect, pixels: *const c_void, pitch: i32) -> bool;
    fn SDL_SetTextureBlendMode(t: *mut SDL_Texture, mode: u32) -> bool;
    fn SDL_SetTextureScaleMode(t: *mut SDL_Texture, mode: i32) -> bool;
    fn SDL_DestroyTexture(t: *mut SDL_Texture);
    fn SDL_RenderGeometryRaw(
        r: *mut SDL_Renderer,
        t: *mut SDL_Texture,
        xy: *const f32,
        xy_stride: i32,
        color: *const SDL_FColor,
        color_stride: i32,
        uv: *const f32,
        uv_stride: i32,
        num_vertices: i32,
        indices: *const c_void,
        num_indices: i32,
        size_indices: i32,
    ) -> bool;
}

fn err() -> String {
    unsafe { CStr::from_ptr(SDL_GetError()).to_string_lossy().into_owned() }
}

pub struct Painter {
    win: *mut SDL_Window,
    ren: *mut SDL_Renderer,
    /// Vídeo del otro PC (textura de streaming) y su tamaño.
    video: Option<(*mut SDL_Texture, usize, usize)>,
    textures: HashMap<TextureId, *mut SDL_Texture>,
    colors: Vec<SDL_FColor>,
    xy: Vec<f32>,
    px: Vec<u8>,
    /// Pruebas: guardar este fotograma en ux0:data/puente/capturas/<nombre>.bmp (ver prueba.rs).
    pub captura: Option<String>,
}

impl Painter {
    /// Abre la ventana (pantalla completa en la Vita) y el renderizador GXM con sincronía vertical.
    pub fn new() -> Result<Self, String> {
        unsafe {
            SDL_SetMainReady();
            if !SDL_Init(SDL_INIT_VIDEO) {
                return Err(format!("SDL_Init: {}", err()));
            }
            let win = SDL_CreateWindow(c"Bridge;Gate".as_ptr(), W, H, 0);
            if win.is_null() {
                return Err(format!("SDL_CreateWindow: {}", err()));
            }
            let ren = SDL_CreateRenderer(win, std::ptr::null());
            if ren.is_null() {
                return Err(format!("SDL_CreateRenderer: {}", err()));
            }
            SDL_SetRenderVSync(ren, 1);
            Ok(Self { win, ren, video: None, textures: HashMap::new(), colors: Vec::new(), xy: Vec::new(), px: Vec::new(), captura: None })
        }
    }

    /// Eventos de SDL (el teclado en pantalla de la Vita manda el texto entero al terminar).
    pub fn eventos(&mut self) -> Vec<Evento> {
        let mut out = Vec::new();
        let mut ev = SdlEvent([0; 128]);
        unsafe {
            SDL_PumpEvents();
            while SDL_PollEvent(&mut ev) {
                let ty = u32::from_ne_bytes(ev.0[0..4].try_into().unwrap());
                match ty {
                    SDL_EVENT_TEXT_INPUT => {
                        // type u32, reserved u32, timestamp u64, windowID u32, text *const char
                        let off = 20 + if std::mem::size_of::<usize>() == 8 { 4 } else { 0 };
                        const N: usize = std::mem::size_of::<usize>();
                        let mut pb = [0u8; N];
                        pb.copy_from_slice(&ev.0[off..off + N]);
                        let ptr = usize::from_ne_bytes(pb) as *const c_char;
                        if !ptr.is_null() {
                            out.push(Evento::Texto(CStr::from_ptr(ptr).to_string_lossy().into_owned()));
                        }
                    }
                    SDL_EVENT_KEY_DOWN => {
                        let sc = u32::from_ne_bytes(ev.0[24..28].try_into().unwrap());
                        if sc == SDL_SCANCODE_RETURN {
                            out.push(Evento::Intro);
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    }

    /// Abre el teclado en pantalla de la Vita.
    pub fn abrir_teclado(&mut self) {
        unsafe {
            SDL_StopTextInput(self.win);
            SDL_StartTextInput(self.win);
        }
    }

    pub fn cerrar_teclado(&mut self) {
        unsafe { SDL_StopTextInput(self.win) };
    }

    pub fn teclado_abierto(&self) -> bool {
        unsafe { SDL_ScreenKeyboardShown(self.win) }
    }

    /// Sube un fotograma del otro PC (YUV 4:2:0; la GPU convierte el color).
    pub fn set_video(&mut self, img: &crate::video::Yuv) {
        unsafe {
            if self.video.is_some_and(|(_, w, h)| w != img.w || h != img.h) {
                SDL_DestroyTexture(self.video.take().unwrap().0);
            }
            if self.video.is_none() {
                let t = SDL_CreateTexture(self.ren, SDL_PIXELFORMAT_IYUV, SDL_TEXTUREACCESS_STREAMING, img.w as i32, img.h as i32);
                if t.is_null() {
                    eprintln!("SDL_CreateTexture vídeo: {}", err());
                    return;
                }
                SDL_SetTextureScaleMode(t, SDL_SCALEMODE_LINEAR);
                // (opaco: el alfa que deja el decodificador no cuenta)
                SDL_SetTextureBlendMode(t, SDL_BLENDMODE_NONE);
                self.video = Some((t, img.w, img.h));
            }
            let (t, _, _) = self.video.unwrap();
            let (y, u, v) = img.planes();
            let p = img.pitch as i32;
            SDL_UpdateYUVTexture(t, std::ptr::null(), y.as_ptr(), p, u.as_ptr(), p / 2, v.as_ptr(), p / 2);
        }
    }

    pub fn soltar_video(&mut self) {
        if let Some((t, _, _)) = self.video.take() {
            unsafe { SDL_DestroyTexture(t) };
        }
    }

    pub fn paint(&mut self, delta: &TexturesDelta, prims: Vec<ClippedPrimitive>, ppp: f32, con_video: bool) {
        for (id, ds) in &delta.set {
            for d in ds.iter() {
                self.set_texture(*id, d);
            }
        }
        unsafe {
            SDL_SetRenderClipRect(self.ren, std::ptr::null());
            SDL_SetRenderDrawColor(self.ren, 0x0B, 0x0B, 0x0C, 0xFF);
            SDL_RenderClear(self.ren);
            if let (true, Some((t, _, _))) = (con_video, self.video) {
                SDL_RenderTexture(self.ren, t, std::ptr::null(), std::ptr::null());
            }
        }
        for cp in prims {
            let Primitive::Mesh(mesh) = cp.primitive else { continue };
            let Some(&tex) = self.textures.get(&mesh.texture_id) else { continue };
            if mesh.indices.is_empty() {
                continue;
            }
            let c = cp.clip_rect;
            let x0 = (c.min.x * ppp).floor().clamp(0.0, W as f32) as i32;
            let y0 = (c.min.y * ppp).floor().clamp(0.0, H as f32) as i32;
            let x1 = (c.max.x * ppp).ceil().clamp(0.0, W as f32) as i32;
            let y1 = (c.max.y * ppp).ceil().clamp(0.0, H as f32) as i32;
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            self.colors.clear();
            self.colors.extend(mesh.vertices.iter().map(|v| {
                let [r, g, b, a] = v.color.to_srgba_unmultiplied();
                SDL_FColor { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0, a: a as f32 / 255.0 }
            }));
            let stride = std::mem::size_of::<Vertex>() as i32;
            let base = mesh.vertices.as_ptr() as *const u8;
            let (xy, xy_stride) = if ppp == 1.0 {
                (base as *const f32, stride)
            } else {
                self.xy.clear();
                self.xy.extend(mesh.vertices.iter().flat_map(|v| [v.pos.x * ppp, v.pos.y * ppp]));
                (self.xy.as_ptr(), 8)
            };
            unsafe {
                SDL_SetRenderClipRect(self.ren, &SDL_Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
                SDL_RenderGeometryRaw(
                    self.ren,
                    tex,
                    xy,
                    xy_stride,
                    self.colors.as_ptr(),
                    std::mem::size_of::<SDL_FColor>() as i32,
                    base.add(8) as *const f32,
                    stride,
                    mesh.vertices.len() as i32,
                    mesh.indices.as_ptr() as *const c_void,
                    mesh.indices.len() as i32,
                    4,
                );
            }
        }
        if let Some(n) = self.captura.take() {
            self.guardar_captura(&n);
        }
        unsafe { SDL_RenderPresent(self.ren) };
        for id in &delta.free {
            if let Some(tex) = self.textures.remove(id) {
                unsafe { SDL_DestroyTexture(tex) };
            }
        }
    }

    fn guardar_captura(&mut self, nombre: &str) {
        let _ = std::fs::create_dir_all("ux0:data/puente/capturas");
        let ruta = format!("ux0:data/puente/capturas/{nombre}.bmp");
        let Ok(c) = std::ffi::CString::new(ruta.clone()) else { return };
        unsafe {
            let s = SDL_RenderReadPixels(self.ren, std::ptr::null());
            if s.is_null() {
                tracing::warn!("captura {nombre}: {}", err());
                return;
            }
            let ok = SDL_SaveBMP(s, c.as_ptr());
            SDL_DestroySurface(s);
            tracing::info!("captura {ruta}: {}", if ok { "ok".to_string() } else { err() });
        }
    }

    fn set_texture(&mut self, id: TextureId, d: &egui::epaint::ImageDelta) {
        let ImageData::Color(img) = &d.image;
        let [w, h] = img.size;
        self.px.clear();
        self.px.extend(img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()));
        let px = self.px.as_ptr() as *const c_void;
        let mode = if d.options.magnification == TextureFilter::Nearest { SDL_SCALEMODE_NEAREST } else { SDL_SCALEMODE_LINEAR };
        unsafe {
            match (d.pos, self.textures.get(&id)) {
                (Some([x, y]), Some(&tex)) => {
                    SDL_UpdateTexture(tex, &SDL_Rect { x: x as i32, y: y as i32, w: w as i32, h: h as i32 }, px, (w * 4) as i32);
                }
                (_, existing) => {
                    if let Some(&old) = existing {
                        SDL_DestroyTexture(old);
                    }
                    let tex = SDL_CreateTexture(self.ren, SDL_PIXELFORMAT_ABGR8888, SDL_TEXTUREACCESS_STATIC, w as i32, h as i32);
                    if tex.is_null() {
                        eprintln!("SDL_CreateTexture {w}x{h}: {}", err());
                        return;
                    }
                    SDL_SetTextureBlendMode(tex, SDL_BLENDMODE_BLEND);
                    SDL_SetTextureScaleMode(tex, mode);
                    SDL_UpdateTexture(tex, std::ptr::null(), px, (w * 4) as i32);
                    self.textures.insert(id, tex);
                }
            }
        }
    }
}
