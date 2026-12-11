//! Pantalla de prueba de la V0: el estilo P5 de la app (placas inclinadas, BarlowCondensed,
//! Bit de verdad) más botones egui normales para probar la táctil. Muestra los FPS.

use crate::p5::{self, B, G4, G5, Lienzo, N, bc, bit::Bit, mono};
use egui::{Align2, Color32, Key, LayerId, Pos2, Rect, Shape, Stroke, pos2, vec2};

const OPCIONES: [&str; 4] = ["CONECTARME A UN PC", "BIBLIOTECA", "PERFIL", "AJUSTES"];

pub struct Estado {
    sel: usize,
    bit: Bit,
    fps: f32,
    frames: u32,
    fps_t: f64,
    aviso: Option<(String, f64)>,
    toques: u32,
    ms_ui: f32,
}

impl Estado {
    pub fn new() -> Self {
        Self { sel: 0, bit: Bit::new(), fps: 0.0, frames: 0, fps_t: 0.0, aviso: None, toques: 0, ms_ui: 0.0 }
    }
    /// Tiempo (ms) que tardó el fotograma anterior en ui + teselado + pintado.
    pub fn set_ms(&mut self, ms: f32) {
        self.ms_ui = self.ms_ui * 0.9 + ms * 0.1;
    }
}

pub fn ui(ctx: &egui::Context, st: &mut Estado) {
    let t = ctx.input(|i| i.time);
    st.frames += 1;
    if t - st.fps_t >= 1.0 {
        st.fps = st.frames as f32 / (t - st.fps_t) as f32;
        st.frames = 0;
        st.fps_t = t;
    }
    let screen = ctx.content_rect();
    let l = Lienzo::fit(screen);
    let p = ctx.layer_painter(LayerId::background());
    p.rect_filled(screen, 0.0, N);

    // cabecera
    p.text(l.p(80.0, 60.0), Align2::LEFT_TOP, "BRIDGE;GATE", l.font(bc(), 120.0), B);
    p.text(l.p(86.0, 190.0), Align2::LEFT_TOP, "PS VITA · V0 · PRUEBA DE INTERFAZ", l.font(mono(), 30.0), G4);

    // navegación P5 con la cruceta / stick
    let (up, down, ok, back) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
    if up {
        st.sel = (st.sel + OPCIONES.len() - 1) % OPCIONES.len();
    }
    if down {
        st.sel = (st.sel + 1) % OPCIONES.len();
    }
    let mut activar = ok && ctx.memory(|m| m.focused().is_none());
    if back {
        st.aviso = Some(("◯ VOLVER: no hay nada detrás (V0)".into(), t));
    }
    let toque = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    for (i, txt) in OPCIONES.iter().enumerate() {
        let r = l.r(80.0 + i as f32 * 18.0, 270.0 + i as f32 * 118.0, 780.0, 92.0);
        if let Some(pt) = toque {
            if r.contains(pt) {
                st.sel = i;
                activar = true;
            }
        }
        let elegida = i == st.sel;
        p5::plate(&p, &l, r, -8.0, elegida);
        let c = if elegida { N } else { B };
        p.text(r.left_center() + vec2(l.s(36.0), 0.0), Align2::LEFT_CENTER, *txt, l.font(bc(), 58.0), c);
        if elegida {
            p.text(r.right_center() - vec2(l.s(30.0), 0.0), Align2::RIGHT_CENTER, "▶", l.font(bc(), 44.0), N);
        }
    }
    if activar {
        st.aviso = Some((format!("«{}»: llegará en la V1", OPCIONES[st.sel]), t));
    }

    // Bit (el mismo de Inicio), mirando a la opción elegida
    let look = (-0.7, (st.sel as f32 - 1.5) / 2.0);
    st.bit.paint(&p, &l, look, true);

    // widgets egui normales (táctil / L-R para enfocarlos y ✕ para pulsar)
    egui::Area::new(egui::Id::unique("botones")).fixed_pos(l.p(90.0, 790.0)).show(ctx, |ui| {
        ui.horizontal(|ui| {
            if ui.button(egui::RichText::new(format!("  TOCAR  ({})  ", st.toques)).font(l.font(bc(), 44.0))).clicked() {
                st.toques += 1;
            }
            ui.add_space(l.s(20.0));
            ui.label(egui::RichText::new("egui · táctil delantera").font(l.font(mono(), 26.0)).color(G4));
        });
    });

    // aviso temporal
    if let Some((msg, t0)) = &st.aviso {
        let k = ((t - t0) as f32).clamp(0.0, 2.5);
        if k >= 2.5 {
            st.aviso = None;
        } else {
            let r = l.r(80.0, 900.0, 1100.0, 64.0);
            p.add(Shape::convex_polygon(p5::skew_quad(r, -8.0).to_vec(), B, Stroke::NONE));
            p.text(r.left_center() + vec2(l.s(24.0), 0.0), Align2::LEFT_CENTER, msg, l.font(mono(), 30.0), N);
        }
    }

    // pie: ayuda y rendimiento
    p.text(l.p(80.0, 1040.0), Align2::LEFT_BOTTOM, "↑↓ ELEGIR   ✕ ACEPTAR   ◯ VOLVER   L/R ENFOCAR", l.font(mono(), 28.0), G5);
    let perf = format!("{:.0} FPS · {:.1} ms", st.fps, st.ms_ui);
    p.text(l.p(1880.0, 40.0), Align2::RIGHT_TOP, perf, l.font(mono(), 30.0), Color32::from_rgb(0x9C, 0xF0, 0x9C));
    let _ = (Pos2::ZERO, Rect::NOTHING, pos2(0.0, 0.0));
    ctx.request_repaint();
}

/// Estilo egui oscuro y monocromo para los widgets normales.
pub fn estilo(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    p5::add_fonts(&mut fonts);
    ctx.set_fonts(fonts);
    let mut v = egui::Visuals::dark();
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x15, 0x15, 0x17);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x3A, 0x3A, 0x40));
    v.widgets.hovered.weak_bg_fill = B;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, N);
    v.widgets.active.weak_bg_fill = B;
    v.widgets.active.fg_stroke = Stroke::new(1.0, N);
    v.selection.stroke = Stroke::new(2.0, B);
    ctx.set_visuals(v);
}
