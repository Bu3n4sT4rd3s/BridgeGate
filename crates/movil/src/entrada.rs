//! Entrada del móvil (Android; el estado y el mando, también en iOS) → egui y → el mando para el otro PC.
//! - Pantalla táctil (y ratón): el puntero de egui.
//! - Mando (Bluetooth/USB): en los menús, como en la Vita y en el PC (cruceta/stick = flechas,
//!   A = Intro, B = Escape, LB/RB = Q/E, Y = avisos, X = Tab, Select = N); en la partida, el
//!   mando entero va al otro PC como un mando de Xbox.
//! - Atrás: Escape en los menús; en la partida abre la sala (como Ctrl+Mayús+O en el PC).
//! - Teclado (físico o en pantalla): texto y teclas.
#[cfg(target_os = "android")]
use android_activity::input::{Axis, InputEvent, KeyAction, KeyMapChar, Keycode, MotionAction, Source};
#[cfg(target_os = "android")]
use android_activity::AndroidApp;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};

#[derive(Default)]
pub struct Entrada {
    pub eventos: Vec<Event>,
    /// Píxeles por punto de egui.
    pub ppp: f32,
    toque: Option<i32>,
    ultimo: Pos2,
    /// Botones del mando (máscara XInput) por teclas, y la cruceta por los ejes HAT.
    botones: u16,
    hat: u16,
    lt_key: bool,
    rt_key: bool,
    ejes: [f32; 6],
    /// El mando se ha usado (aparece como conectado en el otro PC).
    pub hay_mando: bool,
    /// Atrás o START+SELECT o el botón central del mando en la partida: abrir/cerrar la sala.
    pub sala: bool,
    /// Botón central del mando, para notar cuándo se pulsa (iOS).
    central: bool,
    /// Stick izquierdo como flechas en los menús (con repetición).
    stick_dir: [bool; 4],
    stick_rep: [f64; 4],
    /// Todos los dedos en la pantalla (id, posición en puntos): para el mando táctil.
    pub dedos: Vec<(i32, Pos2)>,
    /// Dedos que han bajado desde el último fotograma, y los de ellos que ya se han levantado: un toque
    /// más corto que un fotograma se enseña uno entero (si no, el mando táctil no lo vería).
    nuevos: Vec<i32>,
    por_soltar: Vec<i32>,
}

fn key(k: Key, pressed: bool, repeat: bool) -> Event {
    Event::Key { key: k, physical_key: None, pressed, repeat, modifiers: Modifiers::NONE }
}

/// Botón del mando → bit XInput.
#[cfg(target_os = "android")]
fn bit(k: Keycode) -> u16 {
    match k {
        Keycode::DpadUp => 0x0001,
        Keycode::DpadDown => 0x0002,
        Keycode::DpadLeft => 0x0004,
        Keycode::DpadRight => 0x0008,
        Keycode::ButtonStart => 0x0010,
        Keycode::ButtonSelect => 0x0020,
        Keycode::ButtonThumbl => 0x0040,
        Keycode::ButtonThumbr => 0x0080,
        Keycode::ButtonL1 => 0x0100,
        Keycode::ButtonR1 => 0x0200,
        Keycode::ButtonA => 0x1000,
        Keycode::ButtonB => 0x2000,
        Keycode::ButtonX => 0x4000,
        Keycode::ButtonY => 0x8000,
        _ => 0,
    }
}

/// Tecla (o botón) → la tecla de egui en los menús.
#[cfg(target_os = "android")]
fn tecla_menu(k: Keycode) -> Option<Key> {
    Some(match k {
        Keycode::DpadUp => Key::ArrowUp,
        Keycode::DpadDown => Key::ArrowDown,
        Keycode::DpadLeft => Key::ArrowLeft,
        Keycode::DpadRight => Key::ArrowRight,
        Keycode::ButtonA | Keycode::DpadCenter | Keycode::Enter | Keycode::NumpadEnter => Key::Enter,
        Keycode::ButtonB | Keycode::Back | Keycode::Escape => Key::Escape,
        Keycode::ButtonL1 => Key::Q,
        Keycode::ButtonR1 => Key::E,
        Keycode::ButtonY => Key::V,
        Keycode::ButtonX | Keycode::Tab => Key::Tab,
        Keycode::ButtonSelect => Key::N,
        Keycode::Del => Key::Backspace,
        Keycode::ForwardDel => Key::Delete,
        Keycode::MoveHome => Key::Home,
        Keycode::MoveEnd => Key::End,
        Keycode::Space => Key::Space,
        _ => {
            let c: u32 = k.into();
            let a: u32 = Keycode::A.into();
            let z: u32 = Keycode::Z.into();
            if (a..=z).contains(&c) {
                return Key::from_name(&((b'A' + (c - a) as u8) as char).to_string());
            }
            return None;
        }
    })
}

fn modo(m: u8) {
    if m != 255 {
        crate::textos::MODO.store(m, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(target_os = "android")]
fn es_mando(s: Source) -> bool {
    let v: u32 = s.into();
    v & 0x0000_0401 == 0x0000_0401 || v & 0x0100_0010 == 0x0100_0010
}

impl Entrada {
    fn posar(&mut self, id: i32, pos: Pos2) {
        self.por_soltar.retain(|i| *i != id);
        match self.dedos.iter_mut().find(|d| d.0 == id) {
            Some(d) => d.1 = pos,
            None => {
                self.dedos.push((id, pos));
                self.nuevos.push(id);
            }
        }
    }

    fn levantar(&mut self, id: i32) {
        if self.nuevos.contains(&id) {
            self.por_soltar.push(id);
        } else {
            self.dedos.retain(|d| d.0 != id);
        }
    }

    /// Los dedos de este fotograma (los que ya se levantaron, por última vez).
    pub fn dedos_fotograma(&mut self) -> Vec<(i32, Pos2)> {
        let d = self.dedos.clone();
        self.nuevos.clear();
        let fuera = std::mem::take(&mut self.por_soltar);
        self.dedos.retain(|d| !fuera.contains(&d.0));
        d
    }

    /// Un evento de Android. `jugando`: el mando va al otro PC y no mueve los menús.
    #[cfg(target_os = "android")]
    pub fn evento(&mut self, app: &AndroidApp, ev: &InputEvent, jugando: bool, t: f64) -> bool {
        match ev {
            InputEvent::MotionEvent(m) => {
                let src = m.source();
                modo(if es_mando(src) && !matches!(src, Source::Touchscreen) { crate::textos::MODO_MANDO } else if matches!(src, Source::Touchscreen) { crate::textos::MODO_TACTIL } else { 255 });
                if es_mando(src) && !matches!(src, Source::Touchscreen) {
                    let p = m.pointer_at_index(0);
                    let v = |a: Axis| p.axis_value(a);
                    let lt = v(Axis::Ltrigger).max(v(Axis::Brake));
                    let rt = v(Axis::Rtrigger).max(v(Axis::Gas));
                    self.ejes = [v(Axis::X), v(Axis::Y), v(Axis::Z), v(Axis::Rz), lt, rt];
                    let (hx, hy) = (v(Axis::HatX), v(Axis::HatY));
                    let mut h = 0;
                    if hy < -0.5 {
                        h |= 0x0001;
                    }
                    if hy > 0.5 {
                        h |= 0x0002;
                    }
                    if hx < -0.5 {
                        h |= 0x0004;
                    }
                    if hx > 0.5 {
                        h |= 0x0008;
                    }
                    if !jugando {
                        // cruceta del HAT = flechas
                        for (i, (b, k)) in [(0x0001u16, Key::ArrowUp), (0x0002, Key::ArrowDown), (0x0004, Key::ArrowLeft), (0x0008, Key::ArrowRight)].into_iter().enumerate() {
                            let (now, was) = (h & b != 0, self.hat & b != 0);
                            if now != was {
                                self.eventos.push(key(k, now, false));
                                if now {
                                    self.stick_rep[i] = t + 0.40;
                                }
                            }
                        }
                    }
                    self.hat = h;
                    self.hay_mando = true;
                    return true;
                }
                // táctil o ratón: el puntero de egui (solo el primer dedo) y todos los dedos
                let k = self.ppp.max(0.1);
                match m.action() {
                    MotionAction::Cancel | MotionAction::Up => {
                        for id in self.dedos.iter().map(|d| d.0).collect::<Vec<_>>() {
                            self.levantar(id);
                        }
                    }
                    MotionAction::PointerUp => {
                        let id = m.pointer_at_index(m.pointer_index()).pointer_id();
                        self.levantar(id);
                    }
                    MotionAction::Down | MotionAction::PointerDown | MotionAction::Move => {
                        let ps: Vec<(i32, Pos2)> = m.pointers().map(|p| (p.pointer_id(), pos2(p.x() / k, p.y() / k))).collect();
                        for (id, pos) in ps {
                            self.posar(id, pos);
                        }
                    }
                    _ => {}
                }
                match m.action() {
                    MotionAction::Down | MotionAction::PointerDown => {
                        if self.toque.is_none() {
                            let p = m.pointer_at_index(m.pointer_index());
                            let pos = pos2(p.x() / k, p.y() / k);
                            self.toque = Some(p.pointer_id());
                            self.eventos.push(Event::PointerMoved(pos));
                            self.eventos.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
                            self.ultimo = pos;
                        }
                    }
                    MotionAction::Move => {
                        if let Some(id) = self.toque {
                            if let Some(p) = m.pointers().find(|p| p.pointer_id() == id) {
                                let pos = pos2(p.x() / k, p.y() / k);
                                self.eventos.push(Event::PointerMoved(pos));
                                self.ultimo = pos;
                            }
                        }
                    }
                    MotionAction::Up | MotionAction::PointerUp | MotionAction::Cancel => {
                        let p = m.pointer_at_index(m.pointer_index());
                        if self.toque == Some(p.pointer_id()) || matches!(m.action(), MotionAction::Up | MotionAction::Cancel) {
                            if self.toque.is_some() {
                                self.eventos.push(Event::PointerButton { pos: self.ultimo, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
                                self.eventos.push(Event::PointerGone);
                            }
                            self.toque = None;
                        }
                    }
                    MotionAction::HoverMove => {
                        let p = m.pointer_at_index(0);
                        self.eventos.push(Event::PointerMoved(pos2(p.x() / k, p.y() / k)));
                    }
                    MotionAction::Scroll => {
                        let p = m.pointer_at_index(0);
                        let d = egui::vec2(p.axis_value(Axis::Hscroll), p.axis_value(Axis::Vscroll)) * 40.0;
                        self.eventos.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: d, modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Wheel });
                    }
                    _ => {}
                }
                true
            }
            InputEvent::KeyEvent(e) => {
                let kc = e.key_code();
                let down = matches!(e.action(), KeyAction::Down);
                let up = matches!(e.action(), KeyAction::Up);
                let repeat = e.repeat_count() > 0;
                // (las flechas de un teclado también son KEYCODE_DPAD_*: solo cuentan como cruceta del
                // mando si vienen de un mando; si no, el mando táctil se ocultaría con un teclado)
                let cruceta = matches!(kc, Keycode::DpadUp | Keycode::DpadDown | Keycode::DpadLeft | Keycode::DpadRight | Keycode::DpadCenter);
                let b = if cruceta && !es_mando(e.source()) { 0 } else { bit(kc) };
                // (teclado físico: un dispositivo real, no el teclado en pantalla)
                let fisico = e.device_id() > 0 && matches!(e.source(), Source::Keyboard) && !matches!(kc, Keycode::Back);
                modo(if es_mando(e.source()) || b != 0 { crate::textos::MODO_MANDO } else if fisico { crate::textos::MODO_TECLADO } else { 255 });
                let del_mando = es_mando(e.source()) || b != 0 || matches!(kc, Keycode::ButtonL2 | Keycode::ButtonR2 | Keycode::ButtonMode);
                if del_mando && (b != 0 || matches!(kc, Keycode::ButtonL2 | Keycode::ButtonR2 | Keycode::ButtonMode)) {
                    self.hay_mando = true;
                    if down {
                        self.botones |= b;
                    } else if up {
                        self.botones &= !b;
                    }
                    match kc {
                        Keycode::ButtonL2 => self.lt_key = down,
                        Keycode::ButtonR2 => self.rt_key = down,
                        _ => {}
                    }
                    let ss = 0x0030;
                    if jugando {
                        if down && !repeat && (kc == Keycode::ButtonMode || (self.botones & ss == ss && (kc == Keycode::ButtonStart || kc == Keycode::ButtonSelect))) {
                            self.sala = true;
                        }
                        return true;
                    }
                    if kc == Keycode::ButtonMode {
                        return true;
                    }
                }
                if jugando && kc == Keycode::Back {
                    if up {
                        self.sala = true;
                    }
                    return true;
                }
                if let Some(k) = tecla_menu(kc) {
                    if down || up {
                        self.eventos.push(key(k, down, repeat));
                    }
                }
                // texto (teclado físico o en pantalla)
                if down && !del_mando {
                    if let Ok(map) = app.device_key_character_map(e.device_id()) {
                        if let Ok(KeyMapChar::Unicode(c)) = map.get(kc, e.meta_state()) {
                            if !c.is_control() {
                                self.eventos.push(Event::Text(c.to_string()));
                            }
                        }
                    }
                }
                // (Atrás siempre lo gestiona la app: si no, Android la cerraría)
                true
            }
            _ => false,
        }
    }

    /// Un dedo o el ratón (posición en píxeles). `fase`: 0 = baja, 1 = se mueve, 2 = sube, 3 = cancelado.
    #[allow(dead_code)]
    pub fn dedo(&mut self, fase: i32, id: i32, x: f32, y: f32) {
        let k = self.ppp.max(0.1);
        let pos = pos2(x / k, y / k);
        if fase < 2 {
            modo(crate::textos::MODO_TACTIL);
            self.posar(id, pos);
        } else {
            self.levantar(id);
        }
        // (el puntero de egui: solo el primer dedo)
        match fase {
            0 if self.toque.is_none() => {
                self.toque = Some(id);
                self.ultimo = pos;
                self.eventos.push(Event::PointerMoved(pos));
                self.eventos.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
            }
            1 if self.toque == Some(id) => {
                self.ultimo = pos;
                self.eventos.push(Event::PointerMoved(pos));
            }
            2 | 3 if self.toque == Some(id) => {
                self.toque = None;
                self.eventos.push(Event::PointerButton { pos: self.ultimo, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
                self.eventos.push(Event::PointerGone);
            }
            _ => {}
        }
    }

    /// El estado entero del mando, leído en cada fotograma (iOS). Botones en la máscara de XInput;
    /// `ejes`: stick izquierdo x/y, derecho x/y (abajo = +), gatillos.
    #[allow(dead_code)]
    pub fn mando(&mut self, conectado: bool, botones: u16, central: bool, ejes: [f32; 6], jugando: bool, sala_abierta: bool) {
        if !conectado {
            if self.hay_mando {
                tracing::info!("mando desconectado");
                self.hay_mando = false;
                self.botones = 0;
                self.ejes = [0.0; 6];
                modo(crate::textos::MODO_TACTIL);
            }
            return;
        }
        if !self.hay_mando {
            // (cuenta desde que se usa, como en Android: uno conectado sin tocar no quita el mando
            // táctil; el simulador siempre trae uno)
            if botones == 0 && !central && ejes.iter().all(|v| v.abs() < 0.3) {
                return;
            }
            tracing::info!("mando conectado");
            self.hay_mando = true;
        }
        let antes = self.botones;
        if botones != antes || ejes.iter().any(|v| v.abs() > 0.3) {
            modo(crate::textos::MODO_MANDO);
        }
        let nuevos = botones & !antes;
        self.botones = botones;
        self.ejes = ejes;
        let ss = 0x0030;
        let central_nuevo = central && !std::mem::replace(&mut self.central, central);
        if !central {
            self.central = false;
        }
        if jugando {
            if central_nuevo || (nuevos & ss != 0 && botones & ss == ss) {
                self.sala = true;
            }
            // (con la sala abierta, el mando mueve la sala, no el juego)
            if !sala_abierta {
                return;
            }
        }
        for (b, k) in [
            (0x0001u16, Key::ArrowUp),
            (0x0002, Key::ArrowDown),
            (0x0004, Key::ArrowLeft),
            (0x0008, Key::ArrowRight),
            (0x1000, Key::Enter),
            (0x2000, Key::Escape),
            (0x0100, Key::Q),
            (0x0200, Key::E),
            (0x8000, Key::V),
            (0x4000, Key::Tab),
            (0x0020, Key::N),
        ] {
            if (botones ^ antes) & b != 0 {
                self.eventos.push(key(k, botones & b != 0, false));
            }
        }
    }

    /// Cada fotograma: el stick izquierdo como flechas en los menús.
    pub fn tick(&mut self, t: f64, jugando: bool) {
        if jugando {
            self.stick_dir = [false; 4];
            return;
        }
        let (x, y) = (self.ejes[0], self.ejes[1]);
        let now = [y < -0.6, y > 0.6, x < -0.6, x > 0.6];
        for (i, k) in [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].into_iter().enumerate() {
            if now[i] && !self.stick_dir[i] {
                self.eventos.push(key(k, true, false));
                self.stick_rep[i] = t + 0.40;
            } else if now[i] && t >= self.stick_rep[i] {
                self.eventos.push(key(k, true, true));
                self.stick_rep[i] = t + 0.09;
            } else if !now[i] && self.stick_dir[i] {
                self.eventos.push(key(k, false, false));
            }
        }
        self.stick_dir = now;
    }

    /// El mando como un mando de Xbox para el otro PC.
    pub fn pad(&self) -> crate::net::PadState {
        let ax = |v: f32, inv: bool| -> i16 {
            let v = if v.abs() < 0.08 { 0.0 } else { v };
            let v = if inv { -v } else { v };
            (v * 32767.0).clamp(-32768.0, 32767.0) as i16
        };
        let tr = |v: f32, k: bool| if k { 255 } else { (v.clamp(0.0, 1.0) * 255.0) as u8 };
        crate::net::PadState {
            slot: 0,
            connected: true,
            buttons: self.botones | self.hat,
            lt: tr(self.ejes[4], self.lt_key),
            rt: tr(self.ejes[5], self.rt_key),
            lx: ax(self.ejes[0], false),
            ly: ax(self.ejes[1], true),
            rx: ax(self.ejes[2], false),
            ry: ax(self.ejes[3], true),
        }
    }
}
