//! X · Diálogos (prototipo `x_dialogos.html`): hoja blanca inclinada con cinta de rayas y su
//! etiqueta, título grande, huella en fichas, número de cuenta atrás y botones ←→ / Enter / Esc.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Spec<'a> {
    pub id: &'a str,
    pub tag: &'a str,
    pub title: &'a str,
    /// Huella en fichas (los separadores - : y espacio salen como un punto).
    pub code: Option<&'a str>,
    /// Número grande (cuenta atrás) y barra (0..1).
    pub big: Option<String>,
    pub bar: Option<f32>,
    pub body: &'a str,
    /// El primero es el principal; Esc = el último.
    pub buttons: &'a [String],
}

#[derive(Default)]
pub struct State {
    id: String,
    /// Último fotograma en que se pintó: con dos a la vez, el primero de cada fotograma (el otro sale
    /// al cerrarse este; turnándose, ninguno respondía).
    frame: u64,
    anim: Option<Anim>,
    sel: usize,
    /// Número grande anterior y cuándo cambió (aro: pop 500 ms).
    big: Option<(String, std::time::Instant)>,
}

/// Pinta el diálogo (encima de todo). Devuelve el botón pulsado.
pub fn alert(ctx: &egui::Context, st: &mut State, s: &Spec) -> Option<usize> {
    let now = ctx.cumulative_frame_nr();
    if st.id != s.id && st.anim.is_some() && st.frame == now {
        return None;
    }
    st.frame = now;
    if st.id != s.id || st.anim.is_none() {
        st.id = s.id.to_string();
        st.anim = Some(Anim::new(0.55));
        st.big = None;
        st.sel = 0;
        sfx::play("abrir");
    }
    let a = st.anim.unwrap();
    let screen = ctx.content_rect();
    let l = Lienzo::fit(screen);
    let fresh = a.start.elapsed().as_secs_f32() < 0.05;
    let nb = s.buttons.len().max(1);
    let mut out = None;
    {
        // (se las queda: la pantalla de detrás no las recibe)
        let k = |key: Key| ctx.input_mut(|i| {
            let n = i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count();
            i.events.retain(|e| !matches!(e, egui::Event::Key { key: kk, .. } if *kk == key));
            n
        }) as isize;
        let h = k(Key::ArrowRight) - k(Key::ArrowLeft);
        if h != 0 {
            st.sel = (st.sel as isize + h).clamp(0, nb as isize - 1) as usize;
            sfx::nav("mover");
        }
        if k(Key::Enter) > 0 && !s.buttons.is_empty() && !fresh {
            out = Some(st.sel);
        }
        if k(Key::Escape) > 0 && !s.buttons.is_empty() && !fresh {
            out = Some(nb - 1);
        }
        for key in [Key::ArrowUp, Key::ArrowDown, Key::Backspace, Key::Q, Key::E] {
            k(key);
        }
    }
    egui::Area::new(egui::Id::new(("p5dlg", s.id))).order(egui::Order::Tooltip).fixed_pos(screen.min).show(ctx, |ui| {
        ui.set_min_size(screen.size());
        // (bloquea los clics de detrás)
        let _ = ui.interact(screen, ui.id().with("tapa"), egui::Sense::click());
        let p = ui.painter().clone();
        let t = a.tick(ctx);
        p.rect_filled(screen, 0.0, Color32::from_black_alpha((190.0 * t) as u8));
        // tarjeta (x_dialogos «tarj», 550 ms): sube un 10 % y pasa de 0,92 a 1
        let dy = 40.0 * (1.0 - t);
        let (x0, y0, w, h) = (530.0, 340.0 + dy, 870.0, if s.code.is_some() || s.big.is_some() { 400.0 } else { 300.0 });
        let sc = 0.92 + 0.08 * t;
        let cc = l.p(x0 + w / 2.0, y0 + h / 2.0);
        let sheet = [l.p(x0, y0 + 20.0), l.p(x0 + w, y0), l.p(x0 + w + 16.0, y0 + h - 30.0), l.p(x0 + 12.0, y0 + h)].map(|v| cc + (v - cc) * sc);
        geom::fill(&p, &sheet.map(|v| v + l.v(18.0, 18.0)), Color32::from_rgb(0x3A, 0x3A, 0x40));
        geom::fill(&p, &sheet, B);
        // cinta de rayas
        let tape_y = y0 + 4.0;
        for i in 0..44 {
            let x = x0 + i as f32 * 20.0;
            let yy = tape_y + 16.0 - (x - x0) * 20.0 / w;
            p.add(Shape::convex_polygon(vec![l.p(x, yy), l.p(x + 10.0, yy), l.p(x + 2.0, yy + 16.0), l.p(x - 8.0, yy + 16.0)], N, Stroke::NONE));
        }
        let g = galley(&p, &l, s.tag, bcb(), 22.0, 0.0, B);
        let tr = l.r(x0 - 14.0, y0 - 10.0, g.size().x / l.scale + 26.0, 34.0);
        p.add(Shape::convex_polygon(skew_quad(tr, -6.0).to_vec(), N, Stroke::NONE));
        p.galley(tr.center() - g.size() / 2.0, g, B);
        // título
        let job = egui::text::LayoutJob::simple(s.title.to_string(), l.font(inter(), 40.0), N, l.s(w - 110.0));
        let tg = p.layout_job(job);
        let th = tg.size().y / l.scale;
        // (negrita como en el diseño: Inter se pinta varias veces desplazada medio píxel)
        for k in 0..=3 {
            p.galley(l.p(x0 + 52.0 + 0.4 * k as f32, y0 + 56.0), tg.clone(), N);
        }
        let mut y = y0 + 64.0 + th + 10.0;
        if let Some(code) = s.code {
            let mut x = x0 + 54.0;
            let el = a.start.elapsed().as_secs_f32();
            for (ci, ch) in code.chars().enumerate() {
                if matches!(ch, '-' | ':' | ' ') {
                    p.circle_filled(l.p(x + 10.0, y + 42.0), l.s(5.0), G4);
                    x += 22.0;
                    continue;
                }
                // huella: cada ficha cae (450 ms, escalonadas 60 ms)
                let k = if reduce_motion() { 1.0 } else { ((el - 0.25 - ci as f32 * 0.06) / 0.45).clamp(0.0, 1.0) };
                if k < 1.0 {
                    ctx.request_repaint();
                }
                let fy = -30.0 * (1.0 - ease(k));
                let r = l.r(x, y + fy, 62.0, 78.0);
                p.add(Shape::convex_polygon(skew_quad(r, -5.0).to_vec(), N.gamma_multiply(k), Stroke::NONE));
                text(&p, &l, x + 31.0, y + 40.0 + fy, Align2::CENTER_CENTER, &ch.to_uppercase().to_string(), bcb(), 50.0, 0.0, B.gamma_multiply(k));
                x += 70.0;
            }
            text(&p, &l, x + 18.0, y + 24.0, Align2::LEFT_CENTER, "HUELLA", mono(), 13.0, 4.0, G4_PAPEL);
            y += 92.0;
        }
        if let Some(big) = &s.big {
            if st.big.as_ref().map(|b| b.0.as_str()) != Some(big.as_str()) {
                st.big = Some((big.to_string(), std::time::Instant::now()));
            }
            let k = st.big.as_ref().map(|b| (b.1.elapsed().as_secs_f32() / 0.5).clamp(0.0, 1.0)).unwrap_or(1.0);
            if k < 1.0 {
                ctx.request_repaint();
            }
            let g = galley(&p, &l, big, bcb(), 80.0, 0.0, N);
            let zk = 1.5 - 0.5 * ease(k);
            let c = l.p(x0 + 52.0, y + 40.0) + vec2(g.size().x * zk / 2.0, 0.0);
            text_rot_scaled(&p, c, g, 0.0, N.gamma_multiply(0.2 + 0.8 * ease(k)), zk);
            y += 86.0;
        }
        if let Some(f) = s.bar {
            p.rect_filled(l.r(x0 + 54.0, y, w - 110.0, 8.0), 0.0, Color32::from_rgb(0xD0, 0xD0, 0xCC));
            p.rect_filled(l.r(x0 + 54.0, y, (w - 110.0) * f.clamp(0.0, 1.0), 8.0), 0.0, N);
            y += 22.0;
        }
        if !s.body.is_empty() {
            let job = egui::text::LayoutJob::simple(s.body.to_string(), l.font(inter(), 19.0), G3, l.s(w - 110.0));
            let bg = p.layout_job(job);
            let bh = bg.size().y / l.scale;
            p.galley(l.p(x0 + 56.0, y), bg, G3);
            y += bh + 18.0;
        }
        let mut bx = x0 + 56.0;
        for (i, lab) in s.buttons.iter().enumerate() {
            let (r, bw) = button_light(ui, &p, &l, bx, y + 4.0, lab, i == st.sel, 26.0, &format!("p5dlg_{}_{i}", s.id));
            if r.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                st.sel = i;
            }
            if r.clicked() && !fresh {
                out = Some(i);
            }
            bx += bw + 16.0;
        }
        if !a.done() {
            ctx.request_repaint();
        }
    });
    if out.is_some() {
        st.anim = None;
        st.id.clear();
        sfx::play(if out == Some(0) { "confirmar" } else { "cerrar" });
    }
    out
}
