//! Modo de prueba del overlay (PUENTE_PRUEBA_OVERLAY=carpeta; lo usa `puente --prueba-overlay`,
//! ver prueba_overlay.rs): Puente obedece órdenes de `orden.txt` («N orden») y escribe su estado
//! en `estado.json`; el overlay enseña un botón de prueba y cuenta sus clics.

use super::*;

pub(super) struct PruebaOv {
    dir: std::path::PathBuf,
    hecho: u32,
    pub(super) clics: u32,
    pub(super) boton: Option<(i32, i32, i32, i32)>,
    at: Option<std::time::Instant>,
    tick_at: Option<std::time::Instant>,
}

pub(super) fn from_env() -> Option<PruebaOv> {
    let dir = std::env::var_os("PUENTE_PRUEBA_OVERLAY")?;
    Some(PruebaOv { dir: dir.into(), hecho: 0, clics: 0, boton: None, at: None, tick_at: None })
}

impl App {
    /// Cada fotograma (si está el modo de prueba): órdenes y estado.
    pub(super) fn prueba_step(&mut self, ctx: &egui::Context) {
        let Some(p) = self.prueba.as_mut() else { return };
        ctx.request_repaint_after(Duration::from_millis(30));
        // (aunque la ventana de Puente quede tapada u oculta, que siga atendiendo las órdenes)
        if p.tick_at.is_none() {
            let c = ctx.clone();
            std::thread::spawn(move || loop {
                c.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::RequestPaintWhileHidden);
                c.request_repaint_of(egui::ViewportId::ROOT);
                std::thread::sleep(Duration::from_millis(40));
            });
            p.tick_at = Some(std::time::Instant::now());
        }
        if p.at.is_some_and(|t| t.elapsed() < Duration::from_millis(25)) {
            return;
        }
        p.at = Some(std::time::Instant::now());
        #[cfg(windows)]
        {
            if p.tick_at.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                p.tick_at = Some(std::time::Instant::now());
                crate::win::library::tick();
            }
            let orden = std::fs::read_to_string(p.dir.join("orden.txt")).unwrap_or_default();
            let mut it = orden.trim().splitn(2, ' ');
            let n: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let cmd = it.next().unwrap_or("").to_string();
            if n > p.hecho {
                p.hecho = n;
                tracing::info!("prueba overlay: orden «{cmd}»");
                match cmd.split_whitespace().collect::<Vec<_>>().as_slice() {
                    ["lanzar", modo] => {
                        // (el juego hereda el modo de este proceso)
                        unsafe { std::env::set_var("JUEGO_MODO", modo) };
                        if let Some(g) = crate::win::library::list().1.into_iter().find(|g| g.name == "Juego de prueba") {
                            crate::win::library::launch(&g.id);
                        }
                    }
                    ["abrir"] => {
                        self.overlay_local = true;
                        self.toggle_overlay_user(ctx, true);
                    }
                    ["cerrar"] => self.toggle_overlay_user(ctx, false),
                    ["cerrar_juego"] => crate::win::library::close(),
                    ["salir"] => std::process::exit(0),
                    _ => {}
                }
            }
            let p = self.prueba.as_ref().unwrap();
            let st = crate::win::library::status();
            let delante = if backend::overlay_is_foreground() {
                "overlay"
            } else if crate::win::library::game_is_foreground() {
                "juego"
            } else {
                "otro"
            };
            let j = serde_json::json!({
                "hecho": p.hecho,
                "juego": st.state,
                "rect_juego": crate::win::library::overlay_rect().filter(|_| crate::win::library::game_window().is_some()),
                "overlay": self.overlay,
                "capa_ok": self.ov_layer_ok && self.ov_reveal == 0,
                "rect_overlay": self.overlay_rect,
                "rect_ventana": backend::our_rect(),
                "ventana_visible": crate::win::overlay_fx::is_visible(),
                "delante": delante,
                "boton": p.boton.filter(|_| self.overlay),
                "clics": p.clics,
            });
            let tmp = p.dir.join("estado.tmp");
            if std::fs::write(&tmp, j.to_string()).is_ok() {
                let _ = std::fs::rename(&tmp, p.dir.join("estado.json"));
            }
        }
    }

    /// En el overlay: el botón de prueba (en el centro) y dónde está en la pantalla.
    pub(super) fn prueba_button(&mut self, ctx: &egui::Context) {
        if self.prueba.is_none() {
            return;
        }
        let screen = ctx.content_rect();
        let resp = egui::Area::new(egui::Id::new("prueba_boton"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.center() + Vec2::new(-60.0, 60.0))
            .show(ctx, |ui| ui.add_sized([120.0, 40.0], egui::Button::new("PRUEBA")))
            .inner;
        let ppp = ctx.pixels_per_point();
        let r = resp.rect;
        let origin = self.overlay_rect.map(|o| (o.0, o.1)).unwrap_or((0, 0));
        let p = self.prueba.as_mut().unwrap();
        p.boton = Some((origin.0 + (r.min.x * ppp) as i32, origin.1 + (r.min.y * ppp) as i32, (r.width() * ppp) as i32, (r.height() * ppp) as i32));
        if resp.clicked() {
            p.clics += 1;
            tracing::info!("prueba overlay: clic en el botón ({})", p.clics);
        }
    }
}
