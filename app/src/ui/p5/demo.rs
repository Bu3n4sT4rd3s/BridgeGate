//! Pantalla de muestra de la fase 1 (Ctrl+Mayús+D): todas las piezas comunes juntas, para
//! compararlas con los prototipos. No cambia nada del programa.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Demo {
    enter: Anim,
    sel: usize,
    prev_sel: usize,
    sel_anim: Anim,
    tab: usize,
    stamp: Option<Anim>,
    toasts: Vec<(String, String, Anim)>,
    count: Anim,
    decrypt: Anim,
    shake: Option<Anim>,
    dialog: Option<Anim>,
    logo: Option<egui::TextureHandle>,
}

const ROWS: [(&str, &str); 6] = [
    ("BIBLIOTECA", "128 juegos"),
    ("CONECTAR", "2 PCs en línea"),
    ("COMPARTIR", "sala cerrada"),
    ("AMIGOS", "3 conectados"),
    ("PERFIL", "nivel 24"),
    ("AJUSTES", ""),
];
const TABS: [&str; 3] = ["PIEZAS", "SONIDO", "TEXTO"];

impl Demo {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        sfx::play("barrido");
        Self {
            enter: Anim::new(0.6),
            sel: 0,
            prev_sel: 0,
            sel_anim: Anim::new(0.12),
            tab: 0,
            stamp: None,
            toasts: Vec::new(),
            count: Anim::delayed(1.2, 0.4),
            decrypt: Anim::delayed(1.0, 0.3),
            shake: None,
            dialog: None,
            logo,
        }
    }

    fn select(&mut self, i: usize) {
        if i != self.sel {
            self.prev_sel = self.sel;
            self.sel = i;
            self.sel_anim = Anim::new(0.12);
            sfx::nav("mover");
        }
    }

    /// Dibuja la muestra. Devuelve false cuando hay que cerrarla (Esc).
    pub fn ui(&mut self, ui: &mut egui::Ui) -> bool {
        let ctx = ui.ctx().clone();
        sfx::keys(&ctx);
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        // ---- teclas
        let mut close = false;
        ctx.input(|i| {
            if i.key_pressed(Key::Escape) {
                if self.dialog.is_some() {
                    self.dialog = None;
                } else {
                    close = true;
                }
            }
        });
        let keys = ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Q), i.key_pressed(Key::E), i.key_pressed(Key::Enter), i.key_pressed(Key::S), i.key_pressed(Key::A), i.key_pressed(Key::X), i.key_pressed(Key::D), i.key_pressed(Key::F9), i.key_pressed(Key::M)));
        let (down, up, q, e, enter, s, a, x, d, f9, m) = keys;
        if down {
            self.select((self.sel + 1) % ROWS.len());
        }
        if up {
            self.select((self.sel + ROWS.len() - 1) % ROWS.len());
        }
        if q {
            self.tab = (self.tab + TABS.len() - 1) % TABS.len();
        }
        if e {
            self.tab = (self.tab + 1) % TABS.len();
        }
        if enter || s {
            self.stamp = Some(Anim::new(0.4));
            sfx::play("sello");
        }
        if a {
            let n = self.toasts.len() + 1;
            self.toasts.push((format!("AVISO {n}"), "JUGADOR quiere conectarse".into(), Anim::new(5.0)));
            sfx::play(if n % 3 == 0 { "aviso_urgente" } else { "aviso" });
        }
        if x {
            self.shake = Some(Anim::new(0.26));
            sfx::play("error");
        }
        if d {
            self.dialog = Some(Anim::new(0.3));
            sfx::play("abrir");
        }
        if f9 {
            sfx::set_on(!sfx::on());
        }
        if m {
            let v = !reduce_motion();
            REDUCE_MOTION.store(v, std::sync::atomic::Ordering::Relaxed);
            sfx::play("interruptor");
        }
        self.toasts.retain(|t| !t.2.done());

        // ---- fondo, marco y HUD
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: "MUESTRA :: piezas comunes de la fase 1", notices: self.toasts.len(), sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        let shake = self.shake.as_ref().map(shake).unwrap_or(0.0);
        let et = self.enter.tick(&ctx);

        // ---- título y número de sección
        big_number(&app, &l, 1380.0, 150.0, "01", 260.0);
        title(&app, &l, 120.0 + shake, 140.0, "PIEZAS COMUNES", "// BRIDGE;GATE · FASE 1", &self.enter);
        if let Some(t) = tabs(ui, &app, &l, 120.0, 260.0, &TABS, self.tab) {
            self.tab = t;
            sfx::nav("pestana");
        }

        // ---- filas en escalera, con la placa blanca que salta (120 ms, ligero sobrepaso)
        let enter_start = self.enter.start;
        let row_rect = move |i: usize| -> Rect {
            let enter_off = (1.0 - ease(((enter_start.elapsed().as_secs_f32() - 0.08 * i as f32) / 0.5).clamp(0.0, 1.0))) * 40.0;
            l.r(150.0 + i as f32 * 24.0, 340.0 + i as f32 * 74.0 + enter_off, 620.0, 58.0)
        };
        if enter_start.elapsed().as_secs_f32() < 1.0 {
            ctx.request_repaint();
        }
        for i in 0..ROWS.len() {
            let r = row_rect(i);
            plate(&app, &l, r, -12.0, false);
            let resp = ui.interact(r, ui.id().with(("p5row", i)), egui::Sense::click());
            if resp.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.select(i);
            }
            if resp.clicked() {
                self.select(i);
                self.stamp = Some(Anim::new(0.4));
                sfx::play("confirmar");
            }
        }
        let st = self.sel_anim.tick(&ctx);
        let over = st + (st * std::f32::consts::PI).sin() * 0.08;
        let (a0, a1) = (row_rect(self.prev_sel), row_rect(self.sel));
        let moving = Rect::from_min_size(a0.min + (a1.min - a0.min) * over, a1.size());
        plate(&app, &l, moving, -12.0, true);
        for (i, (lab, data)) in ROWS.iter().enumerate() {
            let r = row_rect(i);
            let on = i == self.sel;
            let fg = if on { N } else { B };
            text(&app, &l, l.inv(r.left_center()).x + 34.0, l.inv(r.left_center()).y, Align2::LEFT_CENTER, lab, bc(), 30.0, 0.0, fg);
            if !data.is_empty() {
                text(&app, &l, l.inv(r.right_center()).x - 30.0, l.inv(r.right_center()).y, Align2::RIGHT_CENTER, data, mono(), 15.0, 1.0, if on { N } else { G4 });
            }
            if on {
                text(&app, &l, l.inv(r.left_center()).x + 6.0, l.inv(r.left_center()).y, Align2::LEFT_CENTER, "▶", mono(), 15.0, 0.0, N);
            }
        }

        // ---- panel derecho: contador, desencriptado, barra
        let px = 900.0;
        text(&app, &l, px, 360.0, Align2::LEFT_TOP, "// XP TOTAL", mono(), 13.0, 5.0, G4);
        let c = counter(&self.count, 22942);
        text(&app, &l, px, 380.0, Align2::LEFT_TOP, &c, bc(), 150.0, 0.0, B);
        if !self.count.done() {
            ctx.request_repaint();
        }
        let dec = decrypt(&self.decrypt, "MADE BY Buen4sT4rd3s", 7);
        text(&app, &l, px, 590.0, Align2::LEFT_TOP, &dec, mono(), 20.0, 3.0, G5);
        if !self.decrypt.done() {
            ctx.request_repaint();
        }
        text(&app, &l, px, 650.0, Align2::LEFT_TOP, "NIVEL 24 ▶ 25", bc(), 25.0, 0.0, B);
        progress(&app, l.r(px, 690.0, 620.0, 18.0), 0.64 * et, false);
        let white = l.r(px, 740.0, 620.0, 90.0);
        app.add(Shape::convex_polygon(skew_quad(white, -8.0).to_vec(), B, Stroke::NONE));
        text(&app, &l, px + 30.0, 760.0, Align2::LEFT_TOP, "RANGO 6 · GAYMER", bc(), 28.0, 0.0, N);
        progress(&app, l.r(px + 30.0, 800.0, 540.0, 12.0), 0.4 * et, true);
        let info = format!("TAB {} · SFX {} · REDUCIR MOVIMIENTO {}", TABS[self.tab], if sfx::on() { "ON" } else { "OFF" }, if reduce_motion() { "SÍ" } else { "NO" });
        text(&app, &l, px, 860.0, Align2::LEFT_TOP, &info, mono(), 14.0, 1.0, G4);

        if let Some(a) = &self.stamp {
            a.tick(&ctx);
            stamp(&app, &l, l.p(1560.0, 600.0), "¡HECHO!", a);
        }
        for (i, (h, b, a)) in self.toasts.iter().enumerate() {
            a.tick(&ctx);
            toast(&app, &l, i, h, b, a);
        }
        keys_help(&app, &l, &[("↑↓", "elegir"), ("Q E", "pestaña"), ("S", "sello"), ("A", "aviso"), ("X", "error"), ("D", "diálogo"), ("M", "reducir mov."), ("F9", "sonido"), ("ESC", "salir")]);
        if let Some(sh) = &self.shake {
            sh.tick(&ctx);
        }
        // ---- diálogo
        if let Some(a) = &self.dialog {
            a.tick(&ctx);
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("p5dlg")));
            let r = l.r(560.0, 360.0, 800.0, 320.0);
            dialog_box(&fg, &l, screen, r, a);
            let t = a.t();
            let r = r.translate(egui::vec2(0.0, l.s(40.0) * (1.0 - t)));
            let lx = l.inv(r.min).x + 40.0;
            let ly = l.inv(r.min).y;
            text(&fg, &l, lx, ly + 30.0, Align2::LEFT_TOP, "NUEVA CONEXIÓN", bc(), 44.0, 0.0, N);
            text(&fg, &l, lx, ly + 100.0, Align2::LEFT_TOP, "JUGADOR quiere usar este PC.", inter(), 20.0, 0.0, N);
            text(&fg, &l, lx, ly + 140.0, Align2::LEFT_TOP, "HUELLA  4F2A · 9C01 · 77EB", mono(), 16.0, 2.0, G3);
            text(&fg, &l, lx, ly + 240.0, Align2::LEFT_TOP, "[ENTER] ACEPTAR    [ESC] RECHAZAR", mono(), 15.0, 2.0, N);
            if enter {
                self.dialog = None;
            }
        }
        !close
    }
}
