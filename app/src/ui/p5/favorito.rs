//! Elegir un juego favorito del perfil: rejilla de carátulas a pantalla completa (en vez de ir
//! juego a juego con Enter). Flechas / cruceta para moverse, Enter / A elige, Esc / B cierra;
//! escribir filtra por nombre. Ratón: pasar por encima elige, clic confirma, rueda desplaza.

use super::*;
use eframe::egui;
use egui::{Align2, Key, Rect};
use std::time::Instant;

pub struct Favorito {
    at: Instant,
    /// Hueco que se está eligiendo (0..3).
    pub slot: usize,
    sel: usize,
    /// Primera fila visible.
    row0: usize,
    /// Texto para filtrar.
    pub search: String,
}

pub enum Out {
    Pick(String),
    Clear,
    Close,
}

/// Un juego de la rejilla.
pub struct Item {
    pub name: String,
    pub hours: u64,
    pub tex: Option<egui::TextureHandle>,
    /// Ya está en otro hueco (no se puede elegir).
    pub taken: bool,
}

const COLS: usize = 7;
const ROWS: usize = 2;
const CW: f32 = 176.0;
const CH: f32 = 234.0;
const GX: f32 = 214.0;
const GY: f32 = 300.0;
const X0: f32 = 240.0;
const Y0: f32 = 330.0;

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Favorito {
    pub fn new(slot: usize) -> Self {
        sfx::play("abrir");
        Self { at: Instant::now(), slot, sel: 0, row0: 0, search: String::new() }
    }

    /// Índices de la lista filtrada que se ven (para pedir solo esas carátulas).
    pub fn visible(&self, n: usize) -> std::ops::Range<usize> {
        let a = (self.row0 * COLS).min(n);
        a..(a + COLS * ROWS).min(n)
    }

    /// `items` = la lista ya filtrada por `search`; `current` = el favorito actual de este hueco.
    pub fn ui(&mut self, ctx: &egui::Context, screen: Rect, items: &[Item], current: &str) -> Option<Out> {
        let l = Lienzo::fit(screen);
        let n = items.len();
        let el = self.at.elapsed().as_secs_f32();
        let a = if reduce_motion() { 1.0 } else { ease((el / 0.35).clamp(0.0, 1.0)) };
        let mut out = None;
        if self.sel >= n {
            self.sel = n.saturating_sub(1);
        }
        // ---- teclado / mando
        let evs = ctx.input(|i| i.events.clone());
        let mut typed = false;
        for e in &evs {
            match e {
                egui::Event::Text(t) => {
                    for ch in t.chars().filter(|c| !c.is_control()) {
                        if self.search.chars().count() < 30 {
                            self.search.push(ch);
                            typed = true;
                        }
                    }
                }
                egui::Event::Key { key: Key::Backspace, pressed: true, .. } => {
                    self.search.pop();
                    typed = true;
                }
                _ => {}
            }
        }
        if typed {
            self.sel = 0;
            self.row0 = 0;
        }
        let k = |key: Key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let old = self.sel;
        if k(Key::ArrowRight) && self.sel + 1 < n {
            self.sel += 1;
        }
        if k(Key::ArrowLeft) && self.sel > 0 {
            self.sel -= 1;
        }
        if k(Key::ArrowDown) && self.sel + COLS < n {
            self.sel += COLS;
        }
        if k(Key::ArrowUp) && self.sel >= COLS {
            self.sel -= COLS;
        }
        if k(Key::Enter) {
            match items.get(self.sel) {
                Some(it) if !it.taken => out = Some(Out::Pick(it.name.clone())),
                Some(_) => sfx::play("error"),
                None => {}
            }
        }
        if k(Key::Escape) {
            out = Some(Out::Close);
        }
        // rueda: de fila en fila
        let wheel = ctx.input(|i| i.smooth_scroll_delta.y);
        if wheel.abs() > 20.0 {
            let rows = n.div_ceil(COLS);
            if wheel < 0.0 && self.row0 + ROWS < rows {
                self.row0 += 1;
                self.sel = (self.sel + COLS).min(n.saturating_sub(1));
            } else if wheel > 0.0 && self.row0 > 0 {
                self.row0 -= 1;
                self.sel = self.sel.saturating_sub(COLS);
            }
        }
        if self.sel != old {
            sfx::nav("mover");
        }
        // la fila elegida, siempre a la vista
        let r = self.sel / COLS;
        if r < self.row0 {
            self.row0 = r;
        } else if r >= self.row0 + ROWS {
            self.row0 = r + 1 - ROWS;
        }
        egui::Area::new(egui::Id::new("p5_fav_elegir")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            ui.set_min_size(screen.size());
            let p = ui.painter_at(screen);
            p.rect_filled(screen, 0.0, Color32::from_black_alpha((215.0 * a) as u8));
            // fondo que se come los clics de detrás
            let bg = ui.interact(screen, ui.id().with("fav_fondo"), egui::Sense::click());
            let dy = 40.0 * (1.0 - a);
            // banda del título
            let band = [l.p(120.0, 112.0 + dy), l.p(1800.0, 92.0 + dy), l.p(1800.0, 214.0 + dy), l.p(120.0, 234.0 + dy)];
            geom::fill(&p, &band.map(|v| v + l.v(12.0, 12.0)), G3);
            geom::fill(&p, &band, B);
            text(&p, &l, 160.0, 140.0 + dy, Align2::LEFT_CENTER, &tx(&format!("// PERFIL · FAVORITO {}", self.slot + 1), &format!("// PROFILE · FAVORITE {}", self.slot + 1)), mono(), 14.0, 4.0, G3);
            text(&p, &l, 156.0, 186.0 + dy, Align2::LEFT_CENTER, &tx("ELIGE TU JUEGO FAVORITO", "PICK YOUR FAVORITE GAME"), bcb(), 58.0, 0.0, N);
            // buscador (se escribe sin más)
            let sr = l.r(1240.0, 150.0 + dy, 500.0, 46.0);
            p.add(Shape::convex_polygon(skew_quad(sr, -8.0).to_vec(), N, Stroke::NONE));
            let (st, sc) = if self.search.is_empty() { (tx("ESCRIBE PARA BUSCAR…", "TYPE TO SEARCH…"), G4) } else { (self.search.to_uppercase(), B) };
            let w = text(&p, &l, 1262.0, 173.0 + dy, Align2::LEFT_CENTER, &st, bc(), 24.0, 0.0, sc).width() / l.scale;
            if !self.search.is_empty() && (ctx.input(|i| i.time) * 2.0).fract() < 0.6 {
                p.rect_filled(l.r(1266.0 + w, 160.0 + dy, 3.0, 26.0), 0.0, B);
            }
            if a < 0.3 {
                return;
            }
            // rejilla
            if n == 0 {
                text(&p, &l, 960.0, 560.0, Align2::CENTER_CENTER, &tx("NINGÚN JUEGO CON ESE NOMBRE", "NO GAME WITH THAT NAME"), bcb(), 40.0, 0.0, G4);
            }
            let vis = self.visible(n);
            let mut sel_draw = None;
            for i in vis.clone() {
                let it = &items[i];
                let k = i - vis.start;
                let (cx, cy) = (X0 + (k % COLS) as f32 * GX + CW / 2.0, Y0 + (k / COLS) as f32 * GY + CH / 2.0);
                let hit = l.r(cx - CW / 2.0, cy - CH / 2.0, CW, CH + 40.0);
                let resp = ui.interact(hit, ui.id().with(("fav_juego", i)), egui::Sense::click());
                hover_own(&resp);
                if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) && self.sel != i {
                    self.sel = i;
                    sfx::nav("mover");
                }
                if resp.clicked() {
                    if it.taken {
                        sfx::play("error");
                    } else {
                        out = Some(Out::Pick(it.name.clone()));
                    }
                }
                if i == self.sel {
                    sel_draw = Some((i, cx, cy));
                    continue;
                }
                let dim = if it.taken { 0.3 } else { 0.62 };
                cover(&p, &l, pos2(cx, cy), CW, CH, 0.0, 4.0, false, it.tex.as_ref(), &it.name, dim);
                if it.name == current {
                    tag(&p, &l, cx - CW / 2.0 - 6.0, cy - CH / 2.0 - 14.0, &tx("ACTUAL", "CURRENT"), bc(), 16.0, -4.0, true, 2.0);
                }
                if it.taken {
                    text(&p, &l, cx, cy + CH / 2.0 + 20.0, Align2::CENTER_CENTER, &tx("EN OTRO HUECO", "IN ANOTHER SLOT"), mono(), 11.0, 2.0, G4);
                }
            }
            // la elegida, encima: más grande, girada y con su nombre
            if let Some((i, cx, cy)) = sel_draw {
                let it = &items[i];
                let t = ctx.input(|i| i.time) as f32;
                let bob = if reduce_motion() { 0.0 } else { (t * 3.0).sin() * 3.0 };
                cover(&p, &l, pos2(cx, cy - 10.0 + bob), CW * 1.16, CH * 1.16, -4.0, 6.0, true, it.tex.as_ref(), &it.name, if it.taken { 0.4 } else { 1.0 });
                let name: String = it.name.chars().take(26).collect();
                let g = galley(&p, &l, &name.to_uppercase(), bcb(), 22.0, 0.0, N);
                let gw = g.size().x / l.scale + 30.0;
                let nr = l.r(cx - gw / 2.0, cy + CH / 2.0 + 18.0, gw, 34.0);
                p.add(Shape::convex_polygon(skew_quad(nr, -10.0).to_vec(), B, Stroke::NONE));
                p.galley(nr.center() - g.size() / 2.0, g, N);
                if it.hours > 0 {
                    text(&p, &l, cx, cy + CH / 2.0 + 66.0, Align2::CENTER_CENTER, &format!("{} H", it.hours), mono(), 13.0, 3.0, G5);
                }
                if it.name == current {
                    tag(&p, &l, cx - CW / 2.0 - 16.0, cy - CH / 2.0 - 34.0, &tx("ACTUAL", "CURRENT"), bc(), 18.0, -4.0, true, 3.0);
                }
            }
            // barra de posición
            let rows = n.div_ceil(COLS).max(1);
            if rows > ROWS {
                let (top, h) = (Y0 - 10.0, GY * ROWS as f32 - 20.0);
                p.rect_filled(l.r(1770.0, top, 4.0, h), 0.0, G3);
                let bh = h * ROWS as f32 / rows as f32;
                p.rect_filled(l.r(1768.0, top + (h - bh) * self.row0 as f32 / (rows - ROWS) as f32, 8.0, bh), 0.0, B);
            }
            // pie: ayuda y botones
            text(&p, &l, 240.0, 975.0, Align2::LEFT_CENTER, &tx(&format!("// {} / {} · ← → ↑ ↓ · ENTER ELIGE · ESC CIERRA", (self.sel + 1).min(n), n), &format!("// {} / {} · ← → ↑ ↓ · ENTER PICKS · ESC CLOSES", (self.sel + 1).min(n), n)), mono(), 14.0, 3.0, G4);
            let (rq, wq) = button(ui, &p, &l, 1310.0, 958.0, &tx("QUITAR FAVORITO", "REMOVE FAVORITE"), false, 22.0, "fav_quitar");
            if rq.clicked() {
                out = Some(Out::Clear);
            }
            let (rc, _) = button(ui, &p, &l, 1310.0 + wq + 20.0, 958.0, &tx("CERRAR [ESC]", "CLOSE [ESC]"), true, 22.0, "fav_cerrar");
            if rc.clicked() {
                out = Some(Out::Close);
            }
            let _ = bg;
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        if matches!(out, Some(Out::Pick(_))) {
            sfx::play("confirmar");
        } else if matches!(out, Some(Out::Close)) {
            sfx::play("volver");
        }
        out
    }
}
