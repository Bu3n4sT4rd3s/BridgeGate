//! La app en iOS: lo que llama `ios/main.m` (UIKit), siempre desde el hilo principal.
use crate::marco::Marco;
use crate::pintor::Pintor;
use egui::{Event, Key, Modifiers};
use std::cell::RefCell;
use std::ffi::{CStr, c_char};
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

struct Estado {
    m: Marco,
    pintor: Option<Pintor>,
    teclado: bool,
    campo: Option<f32>,
    prueba: Option<Prueba>,
}

thread_local! {
    static E: RefCell<Option<Estado>> = const { RefCell::new(None) };
}

/// Con el estado, si la app ya ha empezado.
fn con<R>(defecto: R, f: impl FnOnce(&mut Estado) -> R) -> R {
    E.with(|e| match e.try_borrow_mut() {
        Ok(mut g) => match g.as_mut() {
            Some(s) => f(s),
            None => defecto,
        },
        Err(_) => defecto,
    })
}

unsafe fn texto(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

/// `dir`: datos de la app (cuenta y claves; fuera de las copias de iCloud). `registro`: el archivo del registro.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puente_inicio(dir: *const c_char, registro: *const c_char, nombre: *const c_char, sistema: *const c_char) {
    // SAFETY: cadenas C vivas durante la llamada.
    let (dir, registro, nombre, sistema) = unsafe { (texto(dir), texto(registro), texto(nombre), texto(sistema)) };
    let dir = std::path::PathBuf::from(dir);
    let _ = std::fs::create_dir_all(&dir);
    // SAFETY: al arrancar, antes de abrir ningún hilo nuestro.
    unsafe {
        std::env::set_var("PUENTE_DIR", &dir);
        std::env::set_var("HOSTNAME", &nombre);
    }
    let registro = std::path::PathBuf::from(registro);
    let panico = registro.with_file_name("panic.txt");
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::write(&panico, format!("{info}\n"));
        tracing::error!("pánico: {info}");
    }));
    crate::registro::init(&registro);
    tracing::info!("Bridge;Gate para iOS ({nombre}, {sistema}), compilación {}", crate::update::BUILD);
    let s = Estado { m: Marco::new(), pintor: None, teclado: false, campo: None, prueba: Prueba::nueva() };
    E.with(|e| *e.borrow_mut() = Some(s));
}

/// Un fotograma, con el contexto EAGL puesto y su framebuffer (de `w`×`h` píxeles) enlazado.
#[unsafe(no_mangle)]
pub extern "C" fn puente_fotograma(w: u32, h: u32) -> bool {
    con(false, |s| {
        if w == 0 || h == 0 {
            return false;
        }
        if s.pintor.is_none() {
            match Pintor::new() {
                Ok(p) => {
                    tracing::info!("pantalla {w}x{h}");
                    s.pintor = Some(p);
                }
                Err(e) => {
                    static AVISADO: std::sync::Once = std::sync::Once::new();
                    AVISADO.call_once(|| tracing::error!("OpenGL ES: {e:#}"));
                    return false;
                }
            }
        }
        if let Some(mut p) = s.prueba.take() {
            p.tick(&mut s.m, w as f32, h as f32);
            s.prueba = Some(p);
        }
        let p = s.pintor.as_mut().unwrap();
        (p.w, p.h) = (w, h);
        let r = s.m.fotograma(p);
        s.teclado = r.teclado;
        s.campo = r.campo.map(|c| c.max.y * s.m.ent.ppp / h as f32);
        true
    })
}

/// Un dedo, en píxeles. `fase`: 0 = baja, 1 = se mueve, 2 = sube, 3 = cancelado.
#[unsafe(no_mangle)]
pub extern "C" fn puente_toque(fase: i32, id: i32, x: f32, y: f32) {
    con((), |s| s.m.ent.dedo(fase, id, x, y));
}

fn tecla(k: Key, pressed: bool) -> Event {
    Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE }
}

/// Lo que escribe el teclado (en pantalla o físico); "\n" = Intro, "\u{8}" = borrar.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puente_texto(t: *const c_char) {
    // SAFETY: cadena C viva durante la llamada.
    let t = unsafe { texto(t) };
    con((), |s| escribir(&mut s.m, &t));
}

fn escribir(m: &mut Marco, t: &str) {
    match t {
        "\n" | "\r" => m.ent.eventos.extend([tecla(Key::Enter, true), tecla(Key::Enter, false)]),
        "\u{8}" => m.ent.eventos.extend([tecla(Key::Backspace, true), tecla(Key::Backspace, false)]),
        _ => {
            let t: String = t.chars().filter(|c| !c.is_control()).collect();
            if !t.is_empty() {
                m.ent.eventos.push(Event::Text(t));
            }
        }
    }
}

/// Tecla de un teclado físico, por su nombre en egui («ArrowUp», «Escape», «Q»…).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puente_tecla(nombre: *const c_char, pulsada: bool, fisico: bool) {
    // SAFETY: cadena C viva durante la llamada.
    let n = unsafe { texto(nombre) };
    let Some(k) = Key::from_name(&n) else { return };
    con((), |s| {
        if fisico {
            crate::textos::MODO.store(crate::textos::MODO_TECLADO, Relaxed);
        }
        s.m.ent.eventos.push(tecla(k, pulsada));
    });
}

/// Atrás (deslizar desde el borde): Escape en los menús; en la partida abre o cierra la sala.
#[unsafe(no_mangle)]
pub extern "C" fn puente_atras() {
    con((), |s| atras(&mut s.m));
}

fn atras(m: &mut Marco) {
    if m.jugando() {
        m.ent.sala = true;
    } else {
        m.ent.eventos.extend([tecla(Key::Escape, true), tecla(Key::Escape, false)]);
    }
}

/// El mando, en cada fotograma. `ejes`: izquierdo x/y, derecho x/y (abajo = +), gatillos.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn puente_mando(conectado: bool, botones: u16, central: bool, ejes: *const f32) {
    // SAFETY: `ejes` apunta a 6 valores.
    let ejes = unsafe { *(ejes as *const [f32; 6]) };
    con((), |s| {
        if s.prueba.as_ref().is_some_and(|p| p.botones != 0) {
            return;
        }
        let (j, sala) = (s.m.jugando(), s.m.app.sala.is_some());
        s.m.ent.mando(conectado, botones, central, ejes, j, sala);
    });
}

/// ¿Hace falta el teclado en pantalla?
#[unsafe(no_mangle)]
pub extern "C" fn puente_quiere_teclado() -> bool {
    con(false, |s| s.teclado)
}

/// Borde de abajo del campo que se escribe (0 = arriba de la pantalla, 1 = abajo), o −1 sin campo.
#[unsafe(no_mangle)]
pub extern "C" fn puente_campo() -> f32 {
    con(-1.0, |s| s.campo.unwrap_or(-1.0))
}

/// ¿Hay una partida abierta? (para que la pantalla no se apague)
#[unsafe(no_mangle)]
pub extern "C" fn puente_jugando() -> bool {
    con(false, |s| s.m.jugando())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn puente_registro(t: *const c_char) {
    // SAFETY: cadena C viva durante la llamada.
    tracing::info!("{}", unsafe { texto(t) });
}

// --- Prueba del simulador ---
// `simctl` no sabe tocar la pantalla: con PUENTE_PRUEBA=<archivo> al arrancar (solo se puede poner
// desde Xcode o simctl), la app hace las órdenes que se van añadiendo al archivo, una por línea:
//   toca X Y [ms] (en el lienzo de 2400×1080, centrado) · izq|der X Y [ms] (mando táctil, por su lado)
//   (con «ms DX DY», arrastra)
//   · tecla NOMBRE · texto LO QUE SEA · atras · mando BOTONES(hex) [ms]
//   modo tactil|mando|teclado|nada · sala muestra|voto|votado|peticion|nada

const VARIANTES: [&str; 5] = ["", "muestra", "voto", "votado", "peticion"];
static VARIANTE: AtomicU8 = AtomicU8::new(0);

pub fn muestra_variante() -> &'static str {
    VARIANTES[VARIANTE.load(Relaxed) as usize]
}

pub fn muestra_sala() -> bool {
    !muestra_variante().is_empty()
}

struct Prueba {
    archivo: std::path::PathBuf,
    leido: usize,
    cola: std::collections::VecDeque<String>,
    dedo: Option<(f32, f32, f64)>,
    arrastre: Option<(f32, f32)>,
    botones: u16,
    hasta: f64,
    modo: Option<u8>,
    t_leer: f64,
}

impl Prueba {
    fn nueva() -> Option<Self> {
        let archivo = std::env::var_os("PUENTE_PRUEBA")?.into();
        tracing::info!("prueba del simulador");
        Some(Self { archivo, leido: 0, cola: Default::default(), dedo: None, arrastre: None, botones: 0, hasta: 0.0, modo: None, t_leer: 0.0 })
    }

    fn tick(&mut self, m: &mut Marco, w: f32, h: f32) {
        let t = m.t();
        if let Some(modo) = self.modo {
            crate::textos::MODO.store(modo, Relaxed);
        }
        if let (Some((x, y, _)), Some((dx, dy))) = (&mut self.dedo, self.arrastre.take()) {
            (*x, *y) = (*x + dx, *y + dy);
            m.ent.dedo(1, 99, *x, *y);
        }
        if let Some((x, y, fin)) = self.dedo {
            if t < fin {
                return;
            }
            m.ent.dedo(2, 99, x, y);
            self.dedo = None;
        }
        if self.botones != 0 {
            let (j, sala) = (m.jugando(), m.app.sala.is_some());
            if t < self.hasta {
                m.ent.mando(true, self.botones, false, [0.0; 6], j, sala);
                return;
            }
            m.ent.mando(true, 0, false, [0.0; 6], j, sala);
            self.botones = 0;
        }
        if t >= self.t_leer {
            self.t_leer = t + 0.1;
            let s = std::fs::read_to_string(&self.archivo).unwrap_or_default();
            // (solo líneas enteras)
            let fin = s.rfind('\n').map_or(0, |i| i + 1);
            if fin > self.leido {
                self.cola.extend(s[self.leido..fin].lines().map(str::to_string));
                self.leido = fin;
            }
        }
        let Some(l) = self.cola.pop_front() else { return };
        tracing::info!("prueba: {l}");
        let (orden, resto) = l.split_once(' ').unwrap_or((&l, ""));
        let mut p = resto.split_whitespace();
        match orden {
            "toca" | "izq" | "der" => {
                let mut n = |d: f32| p.next().and_then(|x| x.parse::<f32>().ok()).unwrap_or(d);
                let (x, y, ms) = (n(0.0), n(0.0), n(80.0));
                let k = (w / 2400.0).min(h / 1080.0);
                let (x, y) = match orden {
                    "izq" => (x * k, y * k),
                    "der" => (w - (2400.0 - x) * k, y * k),
                    _ => ((w - 2400.0 * k) / 2.0 + x * k, (h - 1080.0 * k) / 2.0 + y * k),
                };
                m.ent.dedo(0, 99, x, y);
                self.dedo = Some((x, y, t + ms as f64 / 1000.0));
                let (dx, dy) = (n(0.0) * k, n(0.0) * k);
                self.arrastre = (dx != 0.0 || dy != 0.0).then_some((dx, dy));
            }
            "tecla" => {
                if let Some(k) = Key::from_name(resto) {
                    m.ent.eventos.extend([tecla(k, true), tecla(k, false)]);
                }
            }
            "texto" => escribir(m, resto),
            "atras" => atras(m),
            "mando" => {
                self.botones = p.next().and_then(|x| u16::from_str_radix(x, 16).ok()).unwrap_or(0);
                self.hasta = t + p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(300.0) / 1000.0;
            }
            "modo" => {
                self.modo = match resto {
                    "tactil" => Some(crate::textos::MODO_TACTIL),
                    "mando" => Some(crate::textos::MODO_MANDO),
                    "teclado" => Some(crate::textos::MODO_TECLADO),
                    _ => None,
                }
            }
            "sala" => VARIANTE.store(VARIANTES.iter().position(|v| *v == resto).unwrap_or(0) as u8, Relaxed),
            _ => tracing::warn!("prueba: orden desconocida"),
        }
    }
}
