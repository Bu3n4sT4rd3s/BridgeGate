//! Bridge;Gate para PS Vita — V0: la interfaz egui de la app (estilo P5) sobre vitaGL, con
//! botones y táctil. Ver investigacion/vita.md.

mod p5;
mod pantalla;
#[cfg(target_os = "vita")]
mod gl;
#[cfg(target_os = "vita")]
mod input;

use std::time::Instant;

/// Montón de newlib para la app (el resto queda para vitaGL/GXM).
#[cfg(target_os = "vita")]
#[unsafe(no_mangle)]
pub static _newlib_heap_size_user: u32 = 192 * 1024 * 1024;

fn raw_input(t: f64, events: Vec<egui::Event>, w: f32, h: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
        time: Some(t),
        events,
        focused: true,
        max_texture_side: Some(4096),
        ..Default::default()
    }
}

#[cfg(target_os = "vita")]
fn main() {
    std::panic::set_hook(Box::new(|info| {
        let _ = std::fs::create_dir_all("ux0:data/puente");
        let _ = std::fs::write("ux0:data/puente/panic.txt", format!("{info}\n"));
        eprintln!("{info}");
    }));
    gl::init();
    input::init();
    let ctx = egui::Context::default();
    pantalla::estilo(&ctx);
    let mut painter = gl::Painter::default();
    let mut st = pantalla::Estado::new();
    let mut inp = input::Input::default();
    let t0 = Instant::now();
    loop {
        let f0 = Instant::now();
        let t = t0.elapsed().as_secs_f64();
        let mut events = Vec::new();
        inp.poll(t, &mut events);
        let out = ctx.run_pass(raw_input(t, events, gl::W as f32, gl::H as f32), |ctx| pantalla::ui(ctx, &mut st));
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        painter.paint(&out.textures_delta, prims, out.pixels_per_point);
        st.set_ms(f0.elapsed().as_secs_f32() * 1000.0);
        gl::swap();
    }
}

/// Fuera de la Vita: unos fotogramas sin pantalla (comprueba que la interfaz no falla y cuánto
/// tarda en CPU).
#[cfg(not(target_os = "vita"))]
fn main() {
    let ctx = egui::Context::default();
    pantalla::estilo(&ctx);
    let mut st = pantalla::Estado::new();
    let t0 = Instant::now();
    let mut n_prims = 0;
    for i in 0..120 {
        let t = i as f64 / 60.0;
        let ev = if i == 30 { vec![egui::Event::Key { key: egui::Key::ArrowDown, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }] } else { vec![] };
        let out = ctx.run_pass(raw_input(t, ev, 960.0, 544.0), |ctx| pantalla::ui(ctx, &mut st));
        n_prims = ctx.tessellate(out.shapes, out.pixels_per_point).len();
    }
    println!("120 fotogramas en {:?} ({} primitivas en el último)", t0.elapsed(), n_prims);
}
