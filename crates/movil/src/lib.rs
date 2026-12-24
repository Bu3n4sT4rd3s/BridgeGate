//! Bridge;Gate para Android e iOS (cliente). Es el mismo cliente que la Vita (crates/vita: la app, la
//! sesión de juego y las pantallas P5 incluidas sin copiar) con lo propio de Android:
//! EGL + egui_glow para pintar, la pantalla táctil y los mandos (android-activity), el
//! decodificador de vídeo del sistema (MediaCodec) y el sonido (AAudio). En iOS, lo del sistema (UIKit,
//! EAGL, VideoToolbox, AudioUnit) está en `ios/*.m` y llama a `ios.rs`.
#![allow(clippy::all, dead_code, unused_imports, unused_variables, unused_mut)]

// --- El cliente de la Vita (todo lo que no es de la consola) ---
#[path = "../../vita/src/app.rs"]
mod app;
#[path = "../../vita/src/actualizar.rs"]
#[allow(dead_code)]
mod actualizar;
#[path = "../../vita/src/biblio.rs"]
mod biblio;
#[path = "../../vita/src/cfg.rs"]
mod cfg;
#[path = "../../vita/src/sesion.rs"]
mod sesion;
#[path = "../../vita/src/ui.rs"]
mod ui;
#[path = "../../vita/src/video.rs"]
pub mod video;
#[path = "../../vita/src/sps.rs"]
mod sps;
#[path = "../../vita/src/caratulas.rs"]
mod caratulas;
#[path = "../../vita/src/textos.rs"]
pub mod textos;
#[path = "../../vita/src/audio.rs"]
mod audio;

// --- Los mismos módulos que la app de PC: red, cifrado, cuenta, conexión ---
#[path = "../../../app/src/account.rs"]
mod account;
#[path = "../../../app/src/auth.rs"]
mod auth;
#[path = "../../../app/src/connect.rs"]
mod connect;
#[path = "../../../app/src/controls.rs"]
#[allow(dead_code)]
mod controls;
#[path = "../../../app/src/ice.rs"]
mod ice;
#[path = "../../../app/src/library.rs"]
#[allow(dead_code)]
mod library;
#[path = "../../../app/src/net.rs"]
mod net;
#[path = "../../../app/src/notas.rs"]
#[allow(dead_code)]
mod notas;
#[path = "../../../app/src/ordenes.rs"]
#[allow(dead_code)]
mod ordenes;
#[path = "../../../app/src/calidad.rs"]
#[allow(dead_code)]
mod calidad;
#[path = "../../../app/src/room.rs"]
#[allow(dead_code)]
mod room;
#[path = "../../../app/src/signal_client.rs"]
mod signal_client;
#[path = "../../../app/src/store.rs"]
mod store;
#[path = "../../../app/src/stun.rs"]
mod stun;
#[path = "../../../app/src/turn.rs"]
mod turn;
#[path = "../../vita/src/shims.rs"]
mod shims;
use shims::{encendido, pads, portatil, profile, update, win, xp};
#[allow(unused_imports)]
use win as _win;

// --- Lo de cada sistema ---
#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
mod instalar;
#[cfg(target_os = "android")]
mod permisos;
#[cfg(target_os = "android")]
mod pintor;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(target_os = "ios")]
#[path = "pintor_ios.rs"]
mod pintor;
#[cfg(target_os = "android")]
pub(crate) use android::{muestra_sala, muestra_variante};
#[cfg(target_os = "ios")]
pub(crate) use ios::{muestra_sala, muestra_variante};

// --- Lo común del móvil (Android e iOS) ---
#[cfg(any(target_os = "android", target_os = "ios"))]
mod atajos;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod entrada;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod mando_tactil;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod marco;
#[cfg(any(target_os = "android", target_os = "ios"))]
mod pintor_video;
#[cfg(any(target_os = "ios", test))]
mod nal;
mod registro;

use std::sync::{Arc, Mutex};

pub(crate) fn raw_input(t: f64, events: Vec<egui::Event>, w: f32, h: f32) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
        time: Some(t),
        events,
        focused: true,
        max_texture_side: Some(4096),
        ..Default::default()
    }
}

pub(crate) fn estilo(ctx: &egui::Context) {
    cfg::apply(&cfg::get());
    let mut fonts = egui::FontDefinitions::default();
    ui::p5::add_fonts(&mut fonts);
    ctx.set_fonts(fonts);
    ctx.set_visuals(egui::Visuals::dark());
}

/// Sesión con el servidor: la cuenta, los amigos y los PCs (este equipo se registra pero no
/// comparte pantalla), igual que la Vita y el Mac.
pub(crate) fn empezar_cuenta() -> anyhow::Result<()> {
    let store = store::Store::open()?;
    let identity = store.identity()?;
    let ctx = Arc::new(connect::HostCtx {
        store,
        identity,
        server: connect::ServerInfo::default(),
        guard: Mutex::new(Default::default()),
        pairing: Mutex::new(None),
        approver: Box::new(|_: &str, _: &str| false),
        on_connected: Box::new(|_| {}),
        can_connect: Box::new(|_: &str| Some("el móvil no comparte su pantalla".to_string())),
        should_serve: Box::new(|| true),
        force_relay: false,
    });
    std::thread::Builder::new().name("servidor".into()).spawn(move || connect::run_host(ctx))?;
    Ok(())
}

/// Lo que manda el teclado al terminar un campo (el texto entero) como eventos de egui.
#[allow(dead_code)]
pub(crate) fn texto_teclado(s: &str) -> Vec<egui::Event> {
    let k = |key: egui::Key, pressed: bool, m: egui::Modifiers| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m };
    let mut v = vec![k(egui::Key::A, true, egui::Modifiers::COMMAND), k(egui::Key::A, false, egui::Modifiers::COMMAND)];
    if s.is_empty() {
        v.push(k(egui::Key::Backspace, true, egui::Modifiers::NONE));
    } else {
        v.push(egui::Event::Text(s.to_string()));
    }
    v
}
