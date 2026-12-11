//! Pruebas automáticas en un emulador sin acceso al teclado ni a la pantalla del PC (p. ej. Vita3K
//! en un Windows con la sesión bloqueada): si existe `ux0:data/puente/prueba-ordenes.txt`, se lee,
//! se borra y sus órdenes se ejecutan como si fueran botones y toques de la Vita. En una Vita real
//! ese archivo no existe y esto no hace nada.
//!
//! Órdenes (una por línea):
//!   boton <x|o|cuadrado|triangulo|arriba|abajo|izq|der|l|r|start|select>[+otro...] [ms]
//!   toque <x> <y> [ms]        (táctil delantera, coordenadas 960×544)
//!   trasero <izq|der> [ms]    (táctil trasera, mitad izquierda o derecha)
//!   stick <lx> <ly> [ms]      (stick izquierdo, 0..255)
//!   espera <ms>
//!   captura <nombre>          (→ ux0:data/puente/capturas/<nombre>.bmp)

use std::collections::VecDeque;
use std::time::{Duration, Instant};
use vitasdk_sys as sce;

const ARCHIVO: &str = "ux0:data/puente/prueba-ordenes.txt";

enum Orden {
    Botones(u32, u64),
    Toque(f32, f32, u64),
    Trasero(bool, u64),
    Stick(u8, u8, u64),
    Espera(u64),
    Captura(String),
}

/// Lo que la prueba «pulsa» este fotograma (se suma a lo que lee SceCtrl/SceTouch).
#[derive(Default, Clone, Copy)]
pub struct Simulado {
    pub botones: u32,
    pub toque: Option<(f32, f32)>,
    pub trasero: Option<bool>,
    pub stick: Option<(u8, u8)>,
}

#[derive(Default)]
pub struct Prueba {
    cola: VecDeque<Orden>,
    actual: Option<(Simulado, Instant)>,
    /// (suelta un fotograma entre órdenes: dos pulsaciones seguidas del mismo botón cuentan dos)
    suelta: bool,
    ultimo_mirado: Option<Instant>,
}

fn boton(n: &str) -> u32 {
    (match n {
        "x" => sce::SCE_CTRL_CROSS,
        "o" => sce::SCE_CTRL_CIRCLE,
        "cuadrado" => sce::SCE_CTRL_SQUARE,
        "triangulo" => sce::SCE_CTRL_TRIANGLE,
        "arriba" => sce::SCE_CTRL_UP,
        "abajo" => sce::SCE_CTRL_DOWN,
        "izq" => sce::SCE_CTRL_LEFT,
        "der" => sce::SCE_CTRL_RIGHT,
        "l" => sce::SCE_CTRL_LTRIGGER,
        "r" => sce::SCE_CTRL_RTRIGGER,
        "start" => sce::SCE_CTRL_START,
        "select" => sce::SCE_CTRL_SELECT,
        _ => 0,
    }) as u32
}

impl Prueba {
    fn leer(&mut self) {
        let ahora = Instant::now();
        if self.ultimo_mirado.is_some_and(|t| ahora - t < Duration::from_millis(500)) {
            return;
        }
        self.ultimo_mirado = Some(ahora);
        let Ok(s) = std::fs::read_to_string(ARCHIVO) else { return };
        let _ = std::fs::remove_file(ARCHIVO);
        for l in s.lines() {
            let a: Vec<&str> = l.split_whitespace().collect();
            let ms = |i: usize, d: u64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
            let o = match a.first().copied() {
                Some("boton") => Orden::Botones(a.get(1).map(|v| v.split('+').map(boton).fold(0, |x, y| x | y)).unwrap_or(0), ms(2, 120)),
                Some("toque") => Orden::Toque(ms(1, 0) as f32, ms(2, 0) as f32, ms(3, 120)),
                Some("trasero") => Orden::Trasero(a.get(1) == Some(&"izq"), ms(2, 300)),
                Some("stick") => Orden::Stick(ms(1, 128) as u8, ms(2, 128) as u8, ms(3, 300)),
                Some("espera") => Orden::Espera(ms(1, 500)),
                Some("captura") => Orden::Captura(a.get(1).unwrap_or(&"captura").to_string()),
                _ => continue,
            };
            self.cola.push_back(o);
        }
        tracing::info!("prueba: {} órdenes", self.cola.len());
    }

    /// Lo simulado para este fotograma y, si toca, el nombre de una captura que hacer ahora.
    pub fn tick(&mut self) -> (Simulado, Option<String>) {
        let ahora = Instant::now();
        if let Some((s, hasta)) = self.actual {
            if ahora < hasta {
                return (s, None);
            }
            self.actual = None;
            self.suelta = true;
        }
        if self.suelta {
            self.suelta = false;
            return (Simulado::default(), None);
        }
        if self.cola.is_empty() {
            self.leer();
        }
        let Some(o) = self.cola.pop_front() else { return (Simulado::default(), None) };
        let mut s = Simulado::default();
        let dur = match o {
            Orden::Botones(b, ms) => {
                s.botones = b;
                ms
            }
            Orden::Toque(x, y, ms) => {
                s.toque = Some((x, y));
                ms
            }
            Orden::Trasero(izq, ms) => {
                s.trasero = Some(izq);
                ms
            }
            Orden::Stick(x, y, ms) => {
                s.stick = Some((x, y));
                ms
            }
            Orden::Espera(ms) => ms,
            Orden::Captura(n) => return (s, Some(n)),
        };
        self.actual = Some((s, ahora + Duration::from_millis(dur)));
        (s, None)
    }
}
