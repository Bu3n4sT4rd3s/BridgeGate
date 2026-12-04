//! ZZ ?p=2 · Ajustar la foto (o el fondo) del perfil (prototipo `zz_ventanas.html?p=2`): la imagen
//! con el círculo, zoom, y a la derecha «ASÍ SE VERÁ».

use super::geom;
use super::*;
use eframe::egui;
use egui::{Align2, Key};
use std::time::Instant;

const WX: f32 = 220.0;
const WY: f32 = 110.0;
const WW: f32 = 1480.0;
const WH: f32 = 860.0;
/// Zona de la imagen (dentro de la ventana).
const AX: f32 = 40.0;
const AY: f32 = 130.0;
const AW: f32 = 820.0;
const AH: f32 = 540.0;
const RING: f32 = 230.0;

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

pub struct Data<'a> {
    pub banner: bool,
    pub tex: Option<&'a egui::TextureHandle>,
    /// Tamaño de la imagen (px).
    pub size: (f32, f32),
    /// Lo que se ve con zoom 1 (px).
    pub base: (f32, f32),
    pub zoom: f32,
    pub center: (f32, f32),
    pub gif: bool,
    pub busy: bool,
    pub name: String,
    pub level: u64,
    /// La otra imagen del perfil para la vista previa (fondo si se edita la foto y al revés).
    pub other: Option<&'a egui::TextureHandle>,
}

pub enum Act {
    /// Mover el centro (px de la imagen).
    Move(f32, f32),
    Zoom(f32),
    Center,
    Other,
    Save,
    Close,
}

pub struct Recorte {
    at: Instant,
}

impl Default for Recorte {
    fn default() -> Self {
        Self::new()
    }
}

/// Imagen recortada en un círculo (`uv` = parte de la textura).
fn circle_img(p: &Painter, tex: egui::TextureId, c: Pos2, r: f32, uv: Rect) {
    let mut m = egui::Mesh::with_texture(tex);
    m.vertices.push(egui::epaint::Vertex { pos: c, uv: uv.center(), color: Color32::WHITE });
    let n = 64;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let (s, co) = a.sin_cos();
        let idx = m.vertices.len() as u32;
        m.vertices.push(egui::epaint::Vertex { pos: c + Vec2::new(co, s) * r, uv: pos2(uv.center().x + co * uv.width() / 2.0, uv.center().y + s * uv.height() / 2.0), color: Color32::WHITE });
        if i > 0 {
            m.add_triangle(0, idx - 1, idx);
        }
    }
    p.add(Shape::mesh(m));
}

/// Avatar de muestra (degradado gris como en el prototipo) cuando no hay imagen.
fn circle_plain(p: &Painter, c: Pos2, r: f32) {
    for k in 0..12 {
        let t = k as f32 / 12.0;
        p.circle_filled(c - Vec2::new(0.0, r * 0.12 * t), r * (1.0 - t * 0.8), Color32::from_gray((0x33 as f32 + (0xE8 - 0x33) as f32 * t) as u8));
    }
}

impl Recorte {
    pub fn new() -> Self {
        Self { at: Instant::now() }
    }

    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, d: &Data) -> Option<Act> {
        let l = Lienzo::fit(screen);
        let mut act = None;
        let el = self.at.elapsed().as_secs_f32();
        let a = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        if el < 0.6 || d.busy {
            ctx.request_repaint();
        }
        {
            let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
            if k(Key::Enter) && !d.busy {
                act = Some(Act::Save);
            }
            if k(Key::Escape) {
                act = Some(Act::Close);
            }
        }
        let wy = WY + 40.0 * (1.0 - a);
        let wx = WX;
        let win = l.r(wx, wy, WW, WH);
        egui::Area::new(egui::Id::new("zz_recorte")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((210.0 * a) as u8));
            let veil = ui.interact(screen, ui.id().with("zzr_velo"), egui::Sense::click());
            p.rect_filled(win.translate(l.v(16.0, 16.0)), 0.0, G3.gamma_multiply(a));
            p.rect_filled(win, 0.0, N.gamma_multiply(a));
            p.rect_stroke(win.expand(l.s(2.0)), 0.0, l.stroke(4.0, B.gamma_multiply(a)), egui::StrokeKind::Middle);
            if a < 0.3 {
                return;
            }
            let txt = |s: &str, fam: FontFamily, px: f32, sp: f32, c: Color32, x: f32, y: f32, an: Align2| text(&p, &l, wx + x, wy + y, an, s, fam, px, sp, c);
            let skew_box = |x: f32, y: f32, w: f32, h: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>| {
                let q = skew_quad(l.r(wx + x, wy + y, w, h), -12.0).to_vec();
                if let Some(f) = fill {
                    p.add(Shape::convex_polygon(q.clone(), f, Stroke::NONE));
                }
                if let Some((sw, c)) = stroke {
                    p.add(Shape::closed_line(q, l.stroke(sw, c)));
                }
            };
            let hit = |x: f32, y: f32, w: f32, h: f32, id: &str| {
                let r = ui.interact(l.r(wx + x, wy + y, w, h), ui.id().with(("zzr", id)), egui::Sense::click());
                hover_own(&r);
                if r.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                r
            };
            txt(&tx("// PERFIL · EDITAR", "// PROFILE · EDIT"), mono(), 14.0, 4.0, G4, 40.0, 26.0, Align2::LEFT_TOP);
            txt(&if d.banner { tx("AJUSTAR EL FONDO", "ADJUST THE BANNER") } else { tx("AJUSTAR LA FOTO", "ADJUST THE PHOTO") }, bc(), 60.0, 0.0, B, 40.0, 44.0, Align2::LEFT_TOP);
            let gx = galley(&p, &l, "ESC", bc(), 20.0, 0.0, N);
            let xw = gx.size().x / l.scale + 20.0;
            let rx = hit(WW - 24.0 - xw, 24.0, xw, 28.0, "esc");
            skew_box(WW - 24.0 - xw, 24.0, xw, 28.0, Some(if rx.hovered() { Color32::WHITE } else { B }), None);
            txt("ESC", bc(), 20.0, 0.0, N, WW - 24.0 - xw / 2.0, 38.0, Align2::CENTER_CENTER);
            if rx.clicked() {
                act = Some(Act::Close);
            }
            // ---- zona de la imagen
            let area = l.r(wx + AX, wy + AY, AW, AH);
            let pa = p.with_clip_rect(area.intersect(screen));
            pa.rect_filled(area, 0.0, Color32::from_gray(0x11));
            let mut k = -AH;
            while k < AW {
                let q = vec![l.p(wx + AX + k, wy + AY + AH), l.p(wx + AX + k + 12.0, wy + AY + AH), l.p(wx + AX + k + 12.0 + AH, wy + AY), l.p(wx + AX + k + AH, wy + AY)];
                pa.add(Shape::convex_polygon(q, Color32::from_white_alpha(6), Stroke::NONE));
                k += 24.0;
            }
            // marco: círculo (foto) o rectángulo 3:1 (fondo)
            let (fw, fh) = if d.banner { (690.0, 230.0) } else { (RING * 2.0, RING * 2.0) };
            let fc = l.p(wx + AX + AW / 2.0, wy + AY + AH / 2.0);
            let fr = Rect::from_center_size(fc, l.v(fw, fh));
            let (iw, ih) = d.size;
            let (cw, _ch) = (d.base.0 / d.zoom, d.base.1 / d.zoom);
            let scale = fr.width() / cw;
            let img = Rect::from_min_size(fc - Vec2::new(d.center.0, d.center.1) * scale, Vec2::new(iw, ih) * scale);
            match d.tex {
                Some(t) => {
                    pa.image(t.id(), img, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => circle_plain(&pa, fc, fr.width() / 2.0),
            }
            // lo de fuera, oscuro (alfa .8)
            let dark = Color32::from_black_alpha(204);
            pa.rect_filled(Rect::from_min_max(area.min, pos2(area.max.x, fr.min.y)), 0.0, dark);
            pa.rect_filled(Rect::from_min_max(pos2(area.min.x, fr.max.y), area.max), 0.0, dark);
            pa.rect_filled(Rect::from_min_max(pos2(area.min.x, fr.min.y), fr.left_bottom()), 0.0, dark);
            pa.rect_filled(Rect::from_min_max(fr.right_top(), pos2(area.max.x, fr.max.y)), 0.0, dark);
            if d.banner {
                pa.rect_stroke(fr, 0.0, l.stroke(4.0, B), egui::StrokeKind::Outside);
            } else {
                // esquinas del cuadrado fuera del círculo
                let r = fr.width() / 2.0;
                for (cx, cy, a0) in [(fr.min.x, fr.min.y, 180.0f32), (fr.max.x, fr.min.y, 270.0), (fr.max.x, fr.max.y, 0.0), (fr.min.x, fr.max.y, 90.0)] {
                    let mut pts = vec![pos2(cx, cy)];
                    for j in 0..=16 {
                        let t = (a0 + j as f32 / 16.0 * 90.0).to_radians();
                        pts.push(fc + Vec2::new(t.cos(), t.sin()) * r);
                    }
                    geom::fill(&pa, &pts, dark);
                }
                pa.circle_stroke(fc, r + l.s(2.0), l.stroke(4.0, B));
            }
            // tercios
            let thirds = Color32::from_white_alpha(64);
            for t in [1.0 / 3.0, 2.0 / 3.0] {
                pa.line_segment([pos2(fr.min.x + fr.width() * t, fr.min.y), pos2(fr.min.x + fr.width() * t, fr.max.y)], Stroke::new(1.0, thirds));
                pa.line_segment([pos2(fr.min.x, fr.min.y + fr.height() * t), pos2(fr.max.x, fr.min.y + fr.height() * t)], Stroke::new(1.0, thirds));
            }
            let ar = ui.interact(area, ui.id().with("zzr_area"), egui::Sense::click_and_drag());
            hover_own(&ar);
            if ar.hovered() {
                ctx.set_cursor_icon(if ar.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
                let s = ctx.input(|i| i.smooth_scroll_delta.y);
                if s != 0.0 {
                    act = Some(Act::Zoom(d.zoom * (s * 0.003).exp()));
                }
            }
            if ar.dragged() {
                let dd = ar.drag_delta() / scale;
                act = Some(Act::Move(d.center.0 - dd.x, d.center.1 - dd.y));
            }
            if ar.double_clicked() {
                act = Some(Act::Center);
                sfx::play("mover");
            }
            // ---- zoom
            let zy = 694.0 + 12.0;
            txt("ZOOM", mono(), 14.0, 2.0, G5, AX, zy, Align2::LEFT_CENTER);
            let (sx, sw) = (AX + 80.0, AW - 80.0 - 90.0);
            // (escala logarítmica 1–8×)
            let kz = (d.zoom.ln() / 8f32.ln()).clamp(0.0, 1.0);
            p.rect_filled(l.r(wx + sx, wy + zy - 3.0, sw, 6.0), 0.0, G3);
            p.rect_filled(l.r(wx + sx, wy + zy - 3.0, sw * kz, 6.0), 0.0, B);
            p.add(Shape::convex_polygon(skew_quad(l.r(wx + sx + sw * kz - 8.0, wy + zy - 12.0, 16.0, 24.0), -12.0).to_vec(), B, Stroke::NONE));
            let sr = ui.interact(l.r(wx + sx - 10.0, wy + zy - 16.0, sw + 20.0, 32.0), ui.id().with("zzr_zoom"), egui::Sense::click_and_drag());
            hover_own(&sr);
            if sr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if sr.dragged() || sr.clicked() {
                if let Some(pp) = ctx.input(|i| i.pointer.interact_pos()) {
                    let kk = ((pp.x - l.p(wx + sx, 0.0).x) / l.s(sw)).clamp(0.0, 1.0);
                    act = Some(Act::Zoom(8f32.powf(kk)));
                }
            }
            txt(&format!("{:.1}×", d.zoom).replace('.', if en() { "." } else { "," }), bc(), 28.0, 0.0, B, AX + AW, zy, Align2::RIGHT_CENTER);
            txt(&tx("ARRASTRA PARA MOVER · RUEDA DEL RATÓN = ZOOM · DOBLE CLIC CENTRA", "DRAG TO MOVE · MOUSE WHEEL = ZOOM · DOUBLE CLICK CENTERS"), mono(), 13.0, 3.0, G4, AX, zy + 32.0, Align2::LEFT_TOP);
            // ---- vista previa
            let (px, pw) = (910.0, 530.0);
            txt(&tx("// ASÍ SE VERÁ", "// HOW IT WILL LOOK"), mono(), 13.0, 3.0, G4, px, AY, Align2::LEFT_TOP);
            let card = l.r(wx + px, wy + AY + 28.0, pw, 300.0);
            p.rect_filled(card, 0.0, N);
            p.rect_stroke(card, 0.0, l.stroke(3.0, G3), egui::StrokeKind::Outside);
            let ban = Rect::from_min_size(card.min, Vec2::new(card.width(), l.s(130.0)));
            let pc = p.with_clip_rect(ban.intersect(screen));
            let uv = Rect::from_min_size(pos2((d.center.0 - d.base.0 / d.zoom / 2.0) / iw, (d.center.1 - d.base.1 / d.zoom / 2.0) / ih), Vec2::new(d.base.0 / d.zoom / iw, d.base.1 / d.zoom / ih));
            let banner_tex = if d.banner { d.tex } else { d.other };
            match banner_tex {
                Some(t) if d.banner => {
                    // (el fondo se ve 3:1; en la tarjeta la franja es más baja: se centra)
                    let h = ban.width() / 3.0;
                    pc.image(t.id(), Rect::from_center_size(ban.center(), Vec2::new(ban.width(), h)), uv, Color32::WHITE);
                }
                Some(t) => {
                    pc.image(t.id(), ban, Rect::from_min_max(pos2(0.0, 0.33), pos2(1.0, 0.66)), Color32::WHITE);
                }
                None => {
                    let mut k = -130.0;
                    while k < pw + 130.0 {
                        let q = vec![l.p(wx + px + k, wy + AY + 28.0), l.p(wx + px + k + 14.0, wy + AY + 28.0), l.p(wx + px + k + 14.0 + 91.0, wy + AY + 28.0 + 130.0), l.p(wx + px + k + 91.0, wy + AY + 28.0 + 130.0)];
                        pc.add(Shape::convex_polygon(q, Color32::from_rgb(0x2A, 0x2A, 0x2E), Stroke::NONE));
                        k += 28.0;
                    }
                }
            }
            let avc = l.p(wx + px + 30.0 + 65.0, wy + AY + 28.0 + 70.0 + 65.0);
            let avatar = if d.banner { d.other } else { d.tex };
            let avatar_uv = if d.banner { Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)) } else { uv };
            p.circle_filled(avc, l.s(71.0), B);
            match avatar {
                Some(t) => circle_img(&p, t.id(), avc, l.s(65.0), avatar_uv),
                None => circle_plain(&p, avc, l.s(65.0)),
            }
            txt(&d.name.to_uppercase(), bc(), 48.0, 0.0, B, px + 180.0, AY + 28.0 + 150.0, Align2::LEFT_TOP);
            txt(&tx(&format!("NV {} · EN LÍNEA", d.level), &format!("LV {} · ONLINE", d.level)), mono(), 13.0, 2.0, G5, px + 182.0, AY + 28.0 + 212.0, Align2::LEFT_TOP);
            // pequeños
            let mut mx = px;
            let my = AY + 28.0 + 300.0 + 22.0 + 40.0;
            for s in [80.0f32, 50.0, 32.0] {
                let c = l.p(wx + mx + s / 2.0, wy + my);
                p.circle_filled(c, l.s(s / 2.0 + 3.0), B);
                match avatar {
                    Some(t) => circle_img(&p, t.id(), c, l.s(s / 2.0), avatar_uv),
                    None => circle_plain(&p, c, l.s(s / 2.0)),
                }
                mx += s + 16.0;
            }
            txt(&tx("PERFIL · AMIGOS · SALA", "PROFILE · FRIENDS · ROOM"), mono(), 13.0, 3.0, G4, mx, my, Align2::LEFT_CENTER);
            // ---- pie
            let fy = WH - 28.0 - 34.0;
            let lab = tx("OTRA IMAGEN", "ANOTHER IMAGE");
            let g = galley(&p, &l, &lab, bc(), 24.0, 0.0, B);
            let w = g.size().x / l.scale + 36.0;
            let r = hit(40.0, fy, w, 34.0, "otra");
            skew_box(40.0, fy, w, 34.0, if r.hovered() { Some(B) } else { None }, Some((2.0, B)));
            txt(&lab, bc(), 24.0, 0.0, if r.hovered() { N } else { B }, 40.0 + w / 2.0, fy + 17.0, Align2::CENTER_CENTER);
            if r.clicked() {
                act = Some(Act::Other);
            }
            let note = if d.busy { tx("GUARDANDO…", "SAVING…") } else if d.gif { tx("LOS GIF ANIMADOS SE RECORTAN ENTEROS (TODAS SUS IMÁGENES)", "ANIMATED GIFS ARE CROPPED WHOLE (ALL THEIR FRAMES)") } else { tx("SE VE EN TU PERFIL, EN TUS AMIGOS Y EN LAS SALAS", "SHOWN ON YOUR PROFILE, TO FRIENDS AND IN ROOMS") };
            txt(&note, mono(), 13.0, 3.0, G4, 40.0 + w + 16.0, fy + 17.0, Align2::LEFT_CENTER);
            let lab = tx("GUARDAR [ENTER]", "SAVE [ENTER]");
            let g = galley(&p, &l, &lab, bc(), 24.0, 0.0, N);
            let w = g.size().x / l.scale + 36.0;
            let gx = WW - 40.0 - w;
            let r = hit(gx, fy, w, 34.0, "save");
            skew_box(gx + 5.0, fy + 5.0, w, 34.0, Some(G3), None);
            skew_box(gx, fy, w, 34.0, Some(if r.hovered() { Color32::WHITE } else { B }), None);
            txt(&lab, bc(), 24.0, 0.0, N, gx + w / 2.0, fy + 17.0, Align2::CENTER_CENTER);
            if r.clicked() && !d.busy {
                act = Some(Act::Save);
            }
            if veil.clicked() && !ui.rect_contains_pointer(win) {
                act = Some(Act::Close);
            }
        });
        match act {
            Some(Act::Save) => sfx::play("confirmar"),
            Some(Act::Close) => sfx::play("volver"),
            _ => {}
        }
        act
    }
}
