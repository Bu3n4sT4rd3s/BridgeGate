//! Lo mínimo del diseño P5 de la app para la Vita. `geom.rs` y `bit.rs` se incluyen TAL CUAL
//! desde `app/src/ui/p5/`; el resto son copias pequeñas de `app/src/ui/p5/mod.rs` (sin lo que
//! depende de Windows/eframe).
#![allow(dead_code)]

use egui::{Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
use std::sync::Arc;

#[path = "../../../app/src/ui/p5/geom.rs"]
pub mod geom;
#[path = "../../../app/src/ui/p5/bit.rs"]
pub mod bit;

pub const N: Color32 = Color32::from_rgb(0x0B, 0x0B, 0x0C);
pub const NEGRO: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
pub const G3: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x40);
pub const G4: Color32 = Color32::from_rgb(0x77, 0x77, 0x7F);
pub const G5: Color32 = Color32::from_rgb(0xB4, 0xB4, 0xBA);
pub const B: Color32 = Color32::from_rgb(0xF1, 0xF0, 0xEC);
pub const FILA: Color32 = Color32::from_rgb(0x15, 0x15, 0x17);

pub fn bc() -> FontFamily {
    FontFamily::Name("bc".into())
}
pub fn bcb() -> FontFamily {
    FontFamily::Name("bcb".into())
}
pub fn mono() -> FontFamily {
    FontFamily::Name("mono".into())
}
pub fn inter() -> FontFamily {
    FontFamily::Name("inter".into())
}

/// Las fuentes del diseño (copia de `p5::add_fonts`, sin Cormorant para ahorrar memoria).
pub fn add_fonts(fonts: &mut egui::FontDefinitions) {
    fonts.font_data.insert("p5-simbolos".into(), Arc::new(egui::FontData::from_static(include_bytes!("../../../app/assets/p5/simbolos.ttf"))));
    let list: [(&str, &'static [u8]); 4] = [
        ("bc", include_bytes!("../../../app/assets/p5/BarlowCondensed-ExtraBoldItalic.ttf")),
        ("bcb", include_bytes!("../../../app/assets/p5/BarlowCondensed-BoldItalic.ttf")),
        ("mono", include_bytes!("../../../app/assets/p5/ShareTechMono-Regular.ttf")),
        ("inter", include_bytes!("../../../app/assets/p5/Inter.ttf")),
    ];
    let fallback: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (name, data) in list {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
        let mut fam = vec![name.to_string(), "p5-simbolos".to_string()];
        fam.extend(fallback.iter().cloned());
        fonts.families.insert(FontFamily::Name(name.into()), fam);
    }
}

/// Lienzo de diseño 1920×1080 encajado en la pantalla (en la Vita, 960×544 → escala 0,5).
pub struct Lienzo {
    pub origin: Pos2,
    pub scale: f32,
}

impl Lienzo {
    pub fn fit(screen: Rect) -> Self {
        let scale = (screen.width() / 1920.0).min(screen.height() / 1080.0);
        let size = vec2(1920.0, 1080.0) * scale;
        Self { origin: screen.center() - size / 2.0, scale }
    }
    pub fn p(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y) * self.scale
    }
    pub fn v(&self, x: f32, y: f32) -> Vec2 {
        vec2(x, y) * self.scale
    }
    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.p(x, y), self.v(w, h))
    }
    pub fn s(&self, px: f32) -> f32 {
        px * self.scale
    }
    pub fn inv(&self, p: Pos2) -> Pos2 {
        pos2((p.x - self.origin.x) / self.scale, (p.y - self.origin.y) / self.scale)
    }
    pub fn font(&self, fam: FontFamily, px: f32) -> FontId {
        let s = (px * self.scale).max(if px >= 8.0 { 8.5 } else { 1.0 });
        FontId::new(if s < 24.0 { (s * 2.0).round() / 2.0 } else { s.round() }, fam)
    }
    pub fn stroke(&self, px: f32, c: Color32) -> Stroke {
        Stroke::new((px * self.scale).max(1.0), c)
    }
}

pub fn skew_quad(r: Rect, skew_deg: f32) -> [Pos2; 4] {
    let dx = r.height() * (skew_deg.abs().to_radians()).tan() / 2.0;
    let s = if skew_deg < 0.0 { 1.0 } else { -1.0 };
    [
        pos2(r.left() + dx * s, r.top()),
        pos2(r.right() + dx * s, r.top()),
        pos2(r.right() - dx * s, r.bottom()),
        pos2(r.left() - dx * s, r.bottom()),
    ]
}

/// Placa inclinada: en reposo #151517 con contorno G3; elegida, blanca.
pub fn plate(p: &Painter, l: &Lienzo, r: Rect, skew_deg: f32, selected: bool) {
    let q = skew_quad(r, skew_deg).to_vec();
    if selected {
        p.add(Shape::convex_polygon(q, B, Stroke::NONE));
    } else {
        p.add(Shape::convex_polygon(q, FILA, l.stroke(2.0, G3)));
    }
}
