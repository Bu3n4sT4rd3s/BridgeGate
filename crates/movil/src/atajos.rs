//! Atajos del PC como botones con su nombre (spec-android §3, opción A), en todas las pantallas.
//!
//! Las pantallas P5 son las del PC: escriben sus atajos como «TEXTO [X]» y algunas pasan su lista
//! de teclas a `p5::keys_help` (que en el PC no pinta nada). Aquí se recogen en cada fotograma:
//! - si el texto con la tecla está dentro de algo que ya se puede tocar (un botón, una ficha…), ese
//!   elemento ya es el atajo: no se repite;
//! - el resto sale como botones abajo a la derecha (derecha 60, abajo 50, 96 px, borde 4, skewX
//!   −10°, BC 34), como mucho 4: si hay más, 3 y «MÁS», que abre la lista;
//! - al tocar uno, la pantalla recibe la tecla como si se hubiera pulsado.
//! La letra de la tecla solo sale con un teclado físico conectado; con mando, el botón que la hace
//! (Y = V, SELECT = N), y en táctil nada (`textos::MODO`).
use crate::ui::p5::{self, B, Lienzo, N};
use egui::{Color32, Key, Pos2, Rect, Shape, Stroke, pos2, vec2};
use std::sync::Mutex;

struct Visto {
    tecla: String,
    key: Key,
    nombre: String,
    /// Dónde se escribió (si es un texto de la pantalla); `None` = de la lista de teclas.
    rect: Option<Rect>,
}

static VISTOS: Mutex<Vec<Visto>> = Mutex::new(Vec::new());
static MAS_ABIERTO: Mutex<bool> = Mutex::new(false);

/// Las teclas que son atajos (las de moverse por la interfaz —flechas, Q/E, Intro, Esc, Tab— no).
fn tecla(k: &str) -> Option<Key> {
    match k {
        "/" => Some(Key::Slash),
        "Q" | "E" => None,
        _ if k.len() == 1 && k.as_bytes()[0].is_ascii_uppercase() => Key::from_name(k),
        _ => None,
    }
}

fn nota(tecla_txt: &str, key: Key, nombre: &str, rect: Option<Rect>) {
    let nombre = nombre.trim().trim_end_matches(['·', ' ']).trim().to_uppercase();
    if nombre.is_empty() {
        return;
    }
    let mut v = VISTOS.lock().unwrap();
    if v.len() < 64 {
        v.push(Visto { tecla: tecla_txt.to_string(), key, nombre, rect });
    }
}

/// Un texto de la pantalla (antes de cambiar las teclas) y su caja: anota sus «[X]».
pub fn nota_texto(s: &str, r: Rect) {
    // las líneas de ayuda («↑↓ AJUSTE · ← → CAMBIAR · ENTER · R POR DEFECTO»): sus atajos de letra
    for (k, nombre) in crate::textos::atajos_de_linea(s) {
        if let Some(key) = tecla(k) {
            nota(k, key, nombre, Some(r));
        }
    }
    if !s.contains('[') {
        return;
    }
    for seg in s.split(" · ") {
        let Some(i) = seg.find('[') else { continue };
        let Some(j) = seg[i..].find(']') else { continue };
        let k = &seg[i + 1..i + j];
        let Some(key) = tecla(k) else { continue };
        let nombre = format!("{}{}", &seg[..i], &seg[i + j + 1..]);
        nota(k, key, &nombre, Some(r));
    }
}

/// La lista de teclas de una pantalla (`p5::keys_help`).
pub fn nota_lista(keys: &[(&str, &str)]) {
    for (k, que) in keys {
        // (en una lista, Q y E sí son atajos: «E editar» del perfil; en los textos son las pestañas)
        let key = match *k {
            "Q" => Some(Key::Q),
            "E" => Some(Key::E),
            _ => tecla(k),
        };
        if let Some(key) = key {
            nota(k, key, que, None);
        }
    }
}

/// Olvidar lo anotado (fotogramas en los que no se enseñan los botones).
pub fn olvidar() {
    VISTOS.lock().unwrap().clear();
    *MAS_ABIERTO.lock().unwrap() = false;
}

/// Pinta los botones de los atajos de este fotograma y devuelve la tecla tocada (si hubo).
pub fn frame(ctx: &egui::Context, screen: Rect) -> Option<Key> {
    let vistos = std::mem::take(&mut *VISTOS.lock().unwrap());
    // lo que ya se puede tocar en la pantalla (sin los fondos que lo cubren casi todo)
    let tocables: Vec<Rect> = ctx.viewport(|v| {
        v.this_pass
            .widgets
            .layers()
            .flat_map(|(_, ws)| ws.iter())
            .filter(|w| w.sense.senses_click() && w.enabled && w.interact_rect.area() < screen.area() * 0.25)
            .map(|w| w.interact_rect)
            .collect()
    });
    let es_elemento = |r: &Rect| tocables.iter().any(|t| t.contains(r.center()) || t.intersect(*r).area() > r.area() * 0.5);
    let con_elemento: Vec<Key> = vistos.iter().filter(|v| v.rect.as_ref().is_some_and(es_elemento)).map(|v| v.key).collect();
    let mut botones: Vec<&Visto> = Vec::new();
    for v in &vistos {
        if !con_elemento.contains(&v.key) && !botones.iter().any(|b| b.key == v.key) {
            botones.push(v);
        }
    }
    if botones.is_empty() {
        *MAS_ABIERTO.lock().unwrap() = false;
        return None;
    }
    // lo que va en la cajita tras el nombre: con teclado, la tecla; con mando, su botón (si lo tiene);
    // en táctil, nada (spec-android §3)
    let modo = crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed);
    let cajita = |t: &str| -> Option<String> {
        match modo {
            crate::textos::MODO_TECLADO => Some(t.to_string()),
            crate::textos::MODO_MANDO => crate::textos::glifo(t, true).map(str::to_string),
            _ => None,
        }
    };
    let scale = (screen.width() / 2400.0).min(screen.height() / 1080.0);
    let l = Lienzo { origin: screen.center() - vec2(2400.0, 1080.0) * scale / 2.0, scale };
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("atajos_movil")));
    // fila: como mucho 4; si hay más, 3 y «MÁS»
    let (fila, resto): (Vec<&Visto>, Vec<&Visto>) = if botones.len() > 4 { (botones[..3].to_vec(), botones[3..].to_vec()) } else { (botones.clone(), Vec::new()) };
    let mas_txt = if p5::en() { "MORE" } else { "MÁS" };
    let ancho = |nombre: &str, tec: Option<&str>| -> f32 {
        let g = p5::galley(&p, &l, nombre, p5::bc(), 34.0, 0.0, B);
        let tk = tec.and_then(|t| cajita(t)).map(|t| p5::galley(&p, &l, &t, p5::bc(), 20.0, 0.0, N).size().x / l.scale + 30.0).unwrap_or(0.0);
        g.size().x / l.scale + 68.0 + tk
    };
    let mut rects: Vec<(Rect, Option<usize>)> = Vec::new(); // (caja, índice en `botones`; None = MÁS)
    let mut rx = 2400.0 - 60.0;
    let y = 1080.0 - 50.0 - 96.0;
    if !resto.is_empty() {
        let w = ancho(mas_txt, None);
        rects.push((l.r(rx - w, y, w, 96.0), None));
        rx -= w + 20.0;
    }
    for (i, b) in fila.iter().enumerate().rev() {
        let w = ancho(&b.nombre, Some(&b.tecla));
        rects.push((l.r(rx - w, y, w, 96.0), Some(i)));
        rx -= w + 20.0;
    }
    let abierto = *MAS_ABIERTO.lock().unwrap() && !resto.is_empty();
    if abierto {
        // la lista de «MÁS», encima, alineada a la derecha
        let mut yy = y - 20.0 - 96.0;
        for (k, b) in resto.iter().enumerate() {
            let w = ancho(&b.nombre, Some(&b.tecla)).max(360.0);
            rects.push((l.r(2400.0 - 60.0 - w, yy, w, 96.0), Some(3 + k)));
            yy -= 96.0 + 16.0;
        }
    }
    let todo = rects.iter().fold(Rect::NOTHING, |a, (r, _)| a.union(*r)).expand(l.s(16.0));
    let mut tocado: Option<Option<usize>> = None;
    egui::Area::new(egui::Id::new("atajos_movil_area")).order(egui::Order::Foreground).fixed_pos(todo.min).show(ctx, |ui| {
        ui.allocate_rect(Rect::from_min_size(todo.min, todo.size()), egui::Sense::hover());
        for (n, (r, i)) in rects.iter().enumerate() {
            let resp = ui.interact(*r, egui::Id::new(("atajo_movil", n)), egui::Sense::click());
            let pulsado = resp.is_pointer_button_down_on();
            let tk = i.and_then(|i| cajita(&botones[i].tecla));
            pintar(&p, &l, *r, i.map(|i| botones[i].nombre.as_str()).unwrap_or(mas_txt), tk.as_deref(), pulsado || (i.is_none() && abierto));
            if resp.clicked() {
                tocado = Some(*i);
            }
        }
    });
    let mut mas = MAS_ABIERTO.lock().unwrap();
    match tocado {
        Some(None) => {
            *mas = !*mas;
            p5::sfx::play(if *mas { "abrir" } else { "cerrar" });
            None
        }
        Some(Some(i)) => {
            *mas = false;
            Some(botones[i].key)
        }
        None => {
            // tocar fuera cierra la lista
            if *mas && ctx.input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|q: Pos2| !todo.contains(q))) {
                *mas = false;
            }
            None
        }
    }
}

/// Un botón: paralelogramo (skewX −10°) negro con borde blanco de 4 y el nombre en BC 34; pulsado,
/// al revés. Con teclado físico, la tecla en una cajita (BC 20) tras el nombre.
fn pintar(p: &egui::Painter, l: &Lienzo, r: Rect, nombre: &str, tecla: Option<&str>, on: bool) {
    let (fondo, tinta) = if on { (B, N) } else { (N, B) };
    let q = p5::skew_quad(r, -10.0).to_vec();
    p.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(8.0, 8.0)).collect(), Color32::from_black_alpha(0x88), Stroke::NONE));
    p.add(Shape::convex_polygon(q.clone(), fondo, Stroke::NONE));
    p.add(Shape::closed_line(q, l.stroke(4.0, tinta)));
    let g = p5::galley(p, l, nombre, p5::bc(), 34.0, 0.0, tinta);
    let x = r.left() + l.s(34.0);
    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), tinta);
    if let Some(t) = tecla {
        let gk = p5::galley(p, l, t, p5::bc(), 20.0, 0.0, fondo);
        let kr = Rect::from_min_size(pos2(x + g.size().x + l.s(12.0), r.center().y - l.s(13.0)), vec2(gk.size().x + l.s(12.0), l.s(26.0)));
        p.rect_filled(kr, 0.0, tinta);
        p.galley(kr.center() - gk.size() / 2.0, gk, fondo);
    }
}
