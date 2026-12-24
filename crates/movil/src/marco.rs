//! Un fotograma de la app del móvil: entrada → interfaz P5 y mando táctil → pintor. Común a Android
//! (`android.rs`) y a iOS (`ios.rs`); la ventana, los eventos y el teclado son de cada sistema.
use crate::entrada::Entrada;
use crate::mando_tactil::MandoTactil;
use crate::pintor::Pintor;
use crate::{app, net};
use std::time::{Duration, Instant};

/// Alto lógico de la interfaz (en puntos de egui): el mismo que la pantalla de la Vita, para la
/// que están medidas las pantallas P5 de este cliente. El ancho sale de la proporción del móvil.
const ALTO_LOGICO: f32 = 544.0;

pub struct Marco {
    pub ctx: egui::Context,
    pub app: app::App,
    pub ent: Entrada,
    mando: MandoTactil,
    usuario: String,
    t_usuario: Instant,
    /// Atajo tocado (botones de `crate::atajos`): llega a la pantalla como la tecla, en el fotograma siguiente.
    atajo_pendiente: Option<egui::Key>,
    t0: Instant,
}

/// Lo que el sistema tiene que hacer tras el fotograma.
pub struct Salida {
    /// Un campo de texto tiene el foco: hace falta el teclado en pantalla.
    pub teclado: bool,
    /// Dónde está ese campo (en puntos de egui).
    #[allow(dead_code)]
    pub campo: Option<egui::Rect>,
}

impl Marco {
    /// Arranca la cuenta, la app y las actualizaciones (con `PUENTE_DIR` ya puesto).
    pub fn new() -> Self {
        let ctx = egui::Context::default();
        crate::estilo(&ctx);
        // (Android puede cerrar la pantalla y abrir otra en el mismo proceso: la cuenta y las
        // actualizaciones siguen en marcha y no se abren dos veces; con dos, se quitaban el sitio en el
        // servidor una a otra y la versión nueva se descargaba dos veces a la vez)
        static UNA: std::sync::Once = std::sync::Once::new();
        let mut primera = false;
        UNA.call_once(|| primera = true);
        if primera && let Err(e) = crate::empezar_cuenta() {
            tracing::error!("cuenta: {e:#}");
        }
        // (las texturas son de la pantalla de antes)
        crate::caratulas::olvidar();
        let app = app::App::new();
        if primera {
            crate::actualizar::empezar();
        }
        let mut ent = Entrada::default();
        ent.ppp = 1.0;
        Self { ctx, app, ent, mando: MandoTactil::new(), usuario: String::new(), t_usuario: Instant::now() - Duration::from_secs(10), atajo_pendiente: None, t0: Instant::now() }
    }

    pub fn jugando(&self) -> bool {
        matches!(self.app.pantalla, app::Pantalla::Jugando)
    }

    pub fn t(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    /// Un fotograma entero, con el tamaño del pintor ya medido.
    pub fn fotograma(&mut self, p: &mut Pintor) -> Salida {
        let (t, jugando) = (self.t(), self.jugando());
        let ctx = &self.ctx.clone();
        let ent = &mut self.ent;
        ent.ppp = p.h as f32 / ALTO_LOGICO;
        ent.tick(t, jugando);
        let mut events = std::mem::take(&mut ent.eventos);
        if let Some(key) = self.atajo_pendiente.take() {
            for pressed in [true, false] {
                events.push(egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
            }
        }
        if std::mem::take(&mut ent.sala) && jugando {
            self.app.sala_alternar(ctx);
            events.clear();
        }
        // «MIS CONTROLES» de la sala = editar el mando táctil
        if std::mem::take(&mut self.app.editar_mando) {
            self.mando.editar();
        }
        // «MIS CONTROLES» de Ajustes → Mandos = el editor sobre un fondo neutro, sin partida
        if std::mem::take(&mut self.app.editar_mando_ajustes) {
            self.mando.editar_neutro(&self.usuario);
        }
        let mando_activo = (jugando && self.app.sala.is_none() && (self.mando.editando() || !ent.hay_mando)) || (!jugando && self.mando.editando());
        if jugando && self.app.sala.is_none() {
            if ent.hay_mando {
                *self.app.pad.lock().unwrap() = ent.pad();
            }
            // (en la partida, las teclas del mando no mueven la interfaz)
            events.retain(|e| !matches!(e, egui::Event::Key { .. }));
        } else if jugando {
            *self.app.pad.lock().unwrap() = net::PadState { slot: 0, connected: true, ..Default::default() };
        }
        if !jugando && self.mando.editando() {
            // (editor desde Ajustes: las teclas no mueven la pantalla de debajo)
            events.retain(|e| !matches!(e, egui::Event::Key { .. }));
        }
        if mando_activo {
            // (los dedos son del mando táctil, no de la interfaz)
            events.retain(|e| !matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::PointerGone | egui::Event::Touch { .. }));
        }
        if self.t_usuario.elapsed() > Duration::from_secs(5) {
            self.usuario = crate::account::info().and_then(|i| i.name).unwrap_or_default();
            self.t_usuario = Instant::now();
        }
        let juego = self.app.sesion.as_ref().map(|s| s.estado.lock().unwrap().status.name.clone()).unwrap_or_default();
        // teclado en pantalla cuando un campo de texto tiene el foco
        let quiere = ctx.egui_wants_keyboard_input();
        if let Some(img) = self.app.video_nuevo() {
            p.set_video(&img);
            self.app.video_devolver(img);
        }
        let (w, h) = (p.w as f32 / ent.ppp, p.h as f32 / ent.ppp);
        let mut input = crate::raw_input(t, events, w, h);
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ent.ppp);
        let mut salida = None;
        let dedos = ent.dedos_fotograma();
        let hay_mando = ent.hay_mando;
        let botones_atajos = !mando_activo && !(jugando && self.app.sala.is_none()) && !quiere;
        let (app, mando, usuario, atajo) = (&mut self.app, &mut self.mando, &self.usuario, &mut self.atajo_pendiente);
        let mut out = ctx.run_ui(input, |ui| {
            app.ui(ui);
            if botones_atajos {
                *atajo = crate::atajos::frame(ui.ctx(), ui.ctx().content_rect());
            } else {
                crate::atajos::olvidar();
            }
            if mando_activo {
                salida = Some(mando.frame(ui.ctx(), ui.ctx().content_rect(), &dedos, usuario, &juego, hay_mando));
            }
        });
        if let Some(sal) = salida {
            if let Some(pad) = sal.pad {
                *app.pad.lock().unwrap() = pad;
            } else if mando.editando() {
                *app.pad.lock().unwrap() = net::PadState { slot: 0, connected: true, ..Default::default() };
            }
            if sal.sesion {
                app.sala_alternar(ctx);
            }
        }
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        let con_video = app.jugando_ahora();
        if !jugando {
            p.soltar_video();
        }
        p.paint(&mut out.textures_delta, prims, out.pixels_per_point, con_video);
        Salida { teclado: quiere, campo: out.platform_output.ime.map(|i| i.rect) }
    }
}
