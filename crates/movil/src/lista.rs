//! Lista genérica del móvil (diseno/spec-android.md §5, prototipo `zz21_sala_movil_extra.html
//! ?v=imagen|pc|bg`): las filas de un `p5::form::Row` en filas de al menos 120 px que se desplazan con
//! el dedo, con su interruptor de 150×84 (SÍ/NO), sus opciones de 96 px (que bajan debajo del título
//! si no caben), sus botones de 96 px (los peligrosos, rayados y con dos toques), la barra de
//! desplazamiento a la derecha y el degradado de abajo con «▼ N MÁS · DESLIZA». Sin ayudas de
//! teclas. También se maneja con un mando o el teclado (↑↓ elige, ←→ cambia, Intro pulsa).
//! Submódulo de `p5::sala::movil`; la usan las pestañas IMAGEN Y SONIDO, PC y BRIDGE;GATE.
use super::*;
use crate::ui::p5::form::{Ev, Row};

const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);
const X0: f32 = 1260.0;
const X1: f32 = 2280.0;
const TOP: f32 = 228.0;
const ALTO: f32 = 820.0;

/// Estado de una lista (va en la memoria de egui con su id).
#[derive(Clone, Default)]
struct Estado {
    scroll: f32,
    sel: usize,
    /// Fila peligrosa armada (primer toque) y cuándo.
    armada: Option<(usize, f64)>,
}

/// Quita del texto de ayuda lo que son teclas del PC («Ctrl+Mayús+P · …», «CTRL + MAYÚS + I»).
fn sin_teclas(s: &str) -> String {
    let up = s.to_uppercase();
    if up.starts_with("CTRL") || up.starts_with("ALT+") {
        return match s.split_once(" · ") {
            Some((_, resto)) => resto.to_string(),
            None => String::new(),
        };
    }
    s.to_string()
}

/// Alto de una fila (en unidades del lienzo) y si sus opciones van debajo del título.
fn medida(p: &Painter, l: &Lienzo, row: &Row) -> (f32, bool) {
    match row {
        Row::Group(_) => (70.0, false),
        Row::Chips { title, opts, .. } | Row::Track { help: title, opts, .. } => {
            let w: f32 = opts.iter().map(|o| ancho_chip(p, l, o)).sum::<f32>() + 12.0 * opts.len().saturating_sub(1) as f32;
            let tw = galley(p, l, title, bcb(), 40.0, 0.0, B).size().x / l.scale;
            if tw + 40.0 + w > X1 - X0 {
                (120.0 + 96.0 + 16.0, true)
            } else {
                (120.0, false)
            }
        }
        Row::Note { help, .. } if !help.is_empty() => {
            let g = p.layout(help.clone(), l.font(inter(), 22.0), B, l.s(X1 - X0));
            ((g.size().y / l.scale + 90.0).max(120.0), false)
        }
        Row::Meters(v) => (40.0 + 40.0 * v.len() as f32, false),
        Row::Readout(v) => (40.0 + 40.0 * v.len() as f32, false),
        _ => (120.0, false),
    }
}

fn ancho_chip(p: &Painter, l: &Lienzo, s: &str) -> f32 {
    (galley(p, l, &s.to_uppercase(), bcb(), 32.0, 0.0, B).size().x / l.scale + 48.0).max(110.0)
}

/// Interruptor del móvil (150×84, borde 4, inclinado −10°): apagado, mando G4 a la izquierda y «NO»;
/// encendido, lleno de blanco con el mando negro a la derecha y «SÍ». Con `texto` = false, sin letras
/// (las casillas de OPCIONES DE LA SALA, 120×72).
pub fn interruptor(p: &Painter, l: &Lienzo, r: Rect, on: bool, texto: bool) {
    let q = skew_quad(l.r(r.left(), r.top(), r.width(), r.height()), -10.0);
    geom::fill(p, &q, if on { B } else { N });
    geom::line(p, &q, true, l.stroke(4.0, B));
    let k = r.height() - 24.0;
    let kr = if on { Rect::from_min_size(pos2(r.right() - 12.0 - k, r.top() + 12.0), vec2(k, k)) } else { Rect::from_min_size(pos2(r.left() + 12.0, r.top() + 12.0), vec2(k, k)) };
    geom::fill(p, &skew_quad(l.r(kr.left(), kr.top(), kr.width(), kr.height()), -10.0), if on { N } else { G4 });
    if texto {
        let (s, x) = if on { (tx("SÍ", "YES"), r.left() + (r.width() - k - 12.0) / 2.0) } else { ("NO".to_string(), r.left() + 12.0 + k + (r.width() - k - 24.0) / 2.0) };
        text(p, l, x, r.center().y, Align2::CENTER_CENTER, &s, bcb(), 30.0, 0.0, if on { N } else { G4 });
    }
}

/// Dibuja la lista con sus filas en la zona de contenido de la sala del móvil (y 228, 820 de alto).
/// Devuelve (fila, evento), como `Form::ui`.
pub fn lista(ui: &mut egui::Ui, l: &Lienzo, id: &str, rows: &mut [Row], input: bool) -> Option<(usize, Ev)> {
    let ctx = ui.ctx().clone();
    let key = egui::Id::new(("lista_movil", id));
    let mut st: Estado = ctx.data_mut(|d| d.get_temp(key)).unwrap_or_default();
    let now = ctx.input(|i| i.time);
    if st.armada.is_some_and(|(_, t)| now - t > 3.0) {
        st.armada = None;
    }
    let p = ui.painter().clone();
    let view = l.r(X0 - 20.0, TOP, X1 - X0 + 100.0, ALTO);
    // alturas
    let medidas: Vec<(f32, bool)> = rows.iter().map(|r| medida(&p, l, r)).collect();
    let total: f32 = medidas.iter().map(|m| m.0).sum();
    let max_scroll = (total - ALTO + 40.0).max(0.0);
    // (el arrastre, debajo de todo: los toques en los controles van a ellos)
    let drag = ui.interact(view, key.with("arrastre"), egui::Sense::click_and_drag());
    if drag.dragged() {
        st.scroll -= drag.drag_delta().y / l.scale;
    }
    if input && ctx.input(|i| i.pointer.hover_pos()).is_some_and(|q| view.contains(q)) {
        let rueda = ctx.input(|i| i.smooth_scroll_delta.y);
        st.scroll -= rueda / l.scale;
    }
    // mando / teclado
    let interact: Vec<usize> = rows.iter().enumerate().filter(|(_, r)| r.interactive()).map(|(i, _)| i).collect();
    let mut out = None;
    let mut pulsar = None;
    if !interact.is_empty() {
        if !interact.contains(&st.sel) {
            st.sel = interact[0];
        }
        if input && !ctx.text_edit_focused() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let pos = interact.iter().position(|i| *i == st.sel).unwrap_or(0) as isize;
            let np = (pos + k(Key::ArrowDown) - k(Key::ArrowUp)).clamp(0, interact.len() as isize - 1) as usize;
            if np as isize != pos {
                st.sel = interact[np];
                sfx::nav("mover");
                // (que se vea la elegida)
                let y0: f32 = medidas[..st.sel].iter().map(|m| m.0).sum();
                let h = medidas[st.sel].0;
                if y0 < st.scroll {
                    st.scroll = y0 - 20.0;
                } else if y0 + h > st.scroll + ALTO - 140.0 {
                    st.scroll = y0 + h - ALTO + 140.0;
                }
            }
            let (izq, der) = (k(Key::ArrowLeft) > 0, k(Key::ArrowRight) > 0);
            match &mut rows[st.sel] {
                Row::Chips { opts, cur, .. } | Row::Track { opts, cur, .. } if izq || der => {
                    let n = opts.len();
                    let nc = if der { (*cur + 1).min(n - 1) } else { cur.saturating_sub(1) };
                    if nc != *cur {
                        *cur = nc;
                        sfx::play("interruptor");
                        out = Some((st.sel, Ev::Changed));
                    }
                }
                _ => {}
            }
            if k(Key::Enter) > 0 || k(Key::Space) > 0 {
                pulsar = Some(st.sel);
            }
        }
    }
    st.scroll = st.scroll.clamp(0.0, max_scroll);
    // filas
    let clip = p.with_clip_rect(l.r(X0 - 20.0, TOP, X1 - X0 + 60.0, ALTO));
    let mut y = TOP - st.scroll;
    let mut debajo = 0;
    let n_rows = rows.len();
    for i in 0..n_rows {
        let (h, abajo) = medidas[i];
        if y > TOP + ALTO - 60.0 {
            if !matches!(rows[i], Row::Group(_)) {
                debajo += 1;
            }
            y += h;
            continue;
        }
        if y + h < TOP {
            y += h;
            continue;
        }
        let visible = y >= TOP - 1.0 && y + h <= TOP + ALTO + 1.0;
        let sel = st.sel == i && crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) != crate::textos::MODO_TACTIL;
        let cy = y + if abajo || matches!(rows[i], Row::Note { .. }) { 60.0 } else { h / 2.0 };
        // título y ayuda a la izquierda
        let (title, help) = rows[i].texts();
        let (title, help) = (title.to_string(), sin_teclas(help));
        if !matches!(rows[i], Row::Group(_) | Row::Meters(_) | Row::Readout(_)) {
            let ty = if help.is_empty() { cy } else { cy - 18.0 };
            text(&clip, l, X0, ty, Align2::LEFT_CENTER, &title, bcb(), 40.0, 0.0, B);
            if !help.is_empty() {
                if matches!(rows[i], Row::Note { .. }) {
                    // (una nota no tiene control: su ayuda ocupa todo el ancho, en varias líneas)
                    let g = clip.layout(help.clone(), l.font(inter(), 22.0), G5, l.s(X1 - X0));
                    clip.galley(l.p(X0, cy + 6.0), g, G5);
                } else {
                    let hc = clip.with_clip_rect(l.r(X0, cy, 760.0, 60.0).intersect(clip.clip_rect()));
                    text(&hc, l, X0, cy + 22.0, Align2::LEFT_CENTER, &help, inter(), 22.0, 0.0, G5);
                }
            }
            if i + 1 < n_rows && !matches!(rows[i + 1], Row::Group(_)) {
                clip.rect_filled(l.r(X0, y + h - 2.0, X1 - X0, 2.0), 0.0, D2);
            }
        }
        if sel {
            clip.rect_filled(l.r(X0 - 20.0, y + 8.0, 8.0, h - 16.0), 0.0, B);
        }
        let danger = matches!(rows[i], Row::Danger { .. });
        let toca = |r: Rect, n: usize| -> bool { visible && input && ui.interact(l.r(r.left(), r.top(), r.width(), r.height()), key.with(("t", i, n)), egui::Sense::click()).clicked() };
        match &mut rows[i] {
            Row::Group(g) => {
                let tr = text(&clip, l, X0, y + 38.0, Align2::LEFT_CENTER, &g.to_uppercase(), mono(), 22.0, 5.0, G4);
                let x = l.inv(tr.right_center()).x + 24.0;
                clip.rect_filled(l.r(x, y + 37.0, (X1 - x).max(0.0), 3.0), 0.0, G3);
            }
            Row::Switch { on, .. } => {
                let r = Rect::from_min_size(pos2(X1 - 150.0, cy - 42.0), vec2(150.0, 84.0));
                interruptor(&clip, l, r, *on, true);
                if toca(r.expand(10.0), 0) || pulsar == Some(i) {
                    *on = !*on;
                    sfx::play("interruptor");
                    st.sel = i;
                    out = Some((i, Ev::Changed));
                }
            }
            Row::Chips { opts, cur, .. } | Row::Track { opts, cur, .. } => {
                let ws: Vec<f32> = opts.iter().map(|o| ancho_chip(&p, l, o)).collect();
                let total: f32 = ws.iter().sum::<f32>() + 12.0 * ws.len().saturating_sub(1) as f32;
                let (mut x, yy) = if abajo { (X0, y + 120.0) } else { (X1 - total, cy - 48.0) };
                for (j, o) in opts.iter().enumerate() {
                    let r = Rect::from_min_size(pos2(x, yy), vec2(ws[j], 96.0));
                    let q = skew_quad(l.r(r.left(), r.top(), r.width(), r.height()), -10.0);
                    let on = j == *cur;
                    geom::fill(&clip, &q, if on { B } else { N });
                    geom::line(&clip, &q, true, l.stroke(4.0, if on { B } else { G5 }));
                    text(&clip, l, r.center().x, r.center().y, Align2::CENTER_CENTER, &o.to_uppercase(), bcb(), 32.0, 0.0, if on { N } else { B });
                    if toca(r, j + 1) && j != *cur {
                        *cur = j;
                        sfx::play("interruptor");
                        st.sel = i;
                        out = Some((i, Ev::Changed));
                    }
                    x += ws[j] + 12.0;
                }
            }
            Row::Button { label, .. } | Row::Danger { label, .. } => {
                let label = label.clone();
                let armada = st.armada.is_some_and(|(n, _)| n == i);
                let s = if armada { tx("PULSA OTRA VEZ", "TAP AGAIN") } else { label.to_uppercase() };
                let g = galley(&p, l, &s, bcb(), 36.0, 0.0, B);
                let w = g.size().x / l.scale + 80.0;
                let r = Rect::from_min_size(pos2(X1 - w, cy - 48.0), vec2(w, 96.0));
                let q = skew_quad(l.r(r.left(), r.top(), r.width(), r.height()), -10.0);
                if armada {
                    geom::fill(&clip, &q, B);
                } else if danger {
                    super::rayado(&clip, l, &q);
                } else {
                    geom::fill(&clip, &q, N);
                }
                geom::line(&clip, &q, true, l.stroke(4.0, B));
                text(&clip, l, r.center().x, r.center().y, Align2::CENTER_CENTER, &s, bcb(), 36.0, 0.0, if armada { N } else { B });
                if toca(r, 0) || pulsar == Some(i) {
                    st.sel = i;
                    if danger && !armada {
                        st.armada = Some((i, now));
                        sfx::nav("mover");
                    } else {
                        st.armada = None;
                        sfx::play("confirmar");
                        out = Some((i, Ev::Pressed));
                    }
                }
            }
            Row::Info { value, .. } | Row::Text { value, .. } => {
                text(&clip, l, X1, cy, Align2::RIGHT_CENTER, value, mono(), 26.0, 0.0, B);
            }
            Row::Meters(v) => {
                for (j, (t, pct)) in v.iter().enumerate() {
                    let yy = y + 40.0 + j as f32 * 40.0;
                    text(&clip, l, X0, yy, Align2::LEFT_CENTER, t, mono(), 22.0, 3.0, G5);
                    clip.rect_filled(l.r(X0 + 400.0, yy - 4.0, 600.0, 8.0), 0.0, G3);
                    clip.rect_filled(l.r(X0 + 400.0, yy - 4.0, 6.0 * *pct as f32, 8.0), 0.0, B);
                }
            }
            Row::Readout(v) => {
                for (j, (a, b)) in v.iter().enumerate() {
                    let yy = y + 40.0 + j as f32 * 40.0;
                    text(&clip, l, X0, yy, Align2::LEFT_CENTER, a, mono(), 22.0, 3.0, G5);
                    text(&clip, l, X1, yy, Align2::RIGHT_CENTER, b, mono(), 22.0, 3.0, B);
                }
            }
            Row::Note { .. } | Row::Password { .. } => {}
        }
        y += h;
    }
    // barra de desplazamiento (16×820, borde 3 G3, inclinada −8°, el tirador en B)
    if max_scroll > 0.0 {
        let tr = l.r(X1 + 36.0, TOP, 16.0, ALTO);
        let q = skew_quad(tr, -8.0);
        geom::line(&p, &q, true, l.stroke(3.0, G3));
        let th = (ALTO * ALTO / total).clamp(80.0, ALTO);
        let ty = TOP + (ALTO - th) * st.scroll / max_scroll;
        geom::fill(&p, &skew_quad(l.r(X1 + 36.0, ty, 16.0, th), -8.0), B);
    }
    // degradado de abajo con «▼ N MÁS · DESLIZA»
    if debajo > 0 {
        let fondo = Color32::from_rgb(0x0B, 0x0B, 0x0C);
        let r = l.r(X0 - 20.0, TOP + ALTO - 140.0, X1 - X0 + 40.0, 140.0);
        let mut m = egui::Mesh::default();
        let (a, b) = (Color32::TRANSPARENT, fondo);
        m.colored_vertex(r.left_top(), a);
        m.colored_vertex(r.right_top(), a);
        m.colored_vertex(r.right_bottom(), b);
        m.colored_vertex(r.left_bottom(), b);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(Shape::mesh(m));
        let s = format!("▼ {debajo} {} · {}", tx("MÁS", "MORE"), tx("DESLIZA", "SWIPE"));
        text(&p, l, (X0 + X1) / 2.0, TOP + ALTO - 36.0, Align2::CENTER_CENTER, &s, mono(), 22.0, 5.0, G5);
    }
    ctx.data_mut(|d| d.insert_temp(key, st));
    out
}
