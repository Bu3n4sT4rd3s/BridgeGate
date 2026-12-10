//! Prueba total (diseno/spec-pruebas.md), lado de la app: con PUENTE_PRUEBA_TOTAL=carpeta, Puente
//! obedece las órdenes de `orden.txt` («N orden args») de una en una y escribe su estado en
//! `estado.json` (pantalla, botones que se pueden pulsar, textos que se salen, tiempo por fotograma…).
//! Las teclas y el ratón se meten en la entrada de egui (raw_input_hook), en coordenadas del lienzo
//! 1920×1080: así la prueba no depende del foco de Windows. Las fotos van a `fotos/NOMBRE.png`.
//! Quien manda las órdenes es `puente --prueba-total` (prueba_total.rs).

use super::*;

pub(super) struct PruebaTotal {
    dir: std::path::PathBuf,
    /// Última orden terminada.
    hecho: u32,
    /// Orden en curso: (número, orden, desde qué fotograma).
    actual: Option<(u32, String, u32)>,
    frame: u32,
    /// Eventos a meter en la entrada de egui en los próximos fotogramas (uno por fotograma).
    cola: std::collections::VecDeque<Vec<egui::Event>>,
    foto: Option<(String, Arc<Mutex<Option<Arc<egui::ColorImage>>>>)>,
    /// Tiempos de los últimos fotogramas (ms).
    tiempos: std::collections::VecDeque<f32>,
    ultimo: Option<std::time::Instant>,
    pointer: egui::Pos2,
    nota: String,
}

pub(super) fn from_env() -> Option<PruebaTotal> {
    let dir: std::path::PathBuf = std::env::var_os("PUENTE_PRUEBA_TOTAL")?.into();
    let _ = std::fs::create_dir_all(dir.join("fotos"));
    p5::set_text_check(true);
    Some(PruebaTotal { dir, hecho: 0, actual: None, frame: 0, cola: Default::default(), foto: None, tiempos: Default::default(), ultimo: None, pointer: egui::Pos2::ZERO, nota: String::new() })
}

fn key_of(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or_else(|| match name.to_lowercase().as_str() {
        "intro" | "enter" => Some(egui::Key::Enter),
        "esc" => Some(egui::Key::Escape),
        "arriba" => Some(egui::Key::ArrowUp),
        "abajo" => Some(egui::Key::ArrowDown),
        "izquierda" => Some(egui::Key::ArrowLeft),
        "derecha" => Some(egui::Key::ArrowRight),
        "espacio" => Some(egui::Key::Space),
        _ => None,
    })
}

impl App {
    /// Antes de cada fotograma: mete en la entrada de egui lo que toque (teclas, ratón).
    pub(super) fn prueba_total_input(&mut self, raw: &mut egui::RawInput) {
        let Some(p) = self.ptotal.as_mut() else { return };
        if let Some(evs) = p.cola.pop_front() {
            raw.events.extend(evs);
        }
        // (la ventana puede no tener el foco: que egui crea que sí, para que lleguen las teclas)
        raw.focused = true;
    }

    /// En cada fotograma: atiende la orden en curso y escribe el estado.
    pub(super) fn prueba_total_step(&mut self, ctx: &egui::Context) {
        if self.ptotal.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        if ctx.input(|i| i.viewport().minimized == Some(true)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        let now = std::time::Instant::now();
        {
            let p = self.ptotal.as_mut().unwrap();
            p.frame += 1;
            if let Some(t) = p.ultimo {
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                if ms > 300.0 {
                    tracing::warn!("prueba total: fotograma lento {ms:.0} ms (orden {:?}, {:?})", p.actual.as_ref().map(|a| a.1.clone()), self.screen);
                }
                p.tiempos.push_back(ms);
                while p.tiempos.len() > 120 {
                    p.tiempos.pop_front();
                }
            }
            p.ultimo = Some(now);
            if p.frame == 1 {
                // datos de ejemplo (juegos, PCs, conexiones), pero sin partida en curso
                self.fake_data();
                self.shared = None;
                self.connected_to = None;
            }
        }
        let l = p5::Lienzo::fit(ctx.content_rect());
        // ---- orden nueva
        if self.ptotal.as_ref().unwrap().actual.is_none() {
            let p = self.ptotal.as_mut().unwrap();
            let orden = std::fs::read_to_string(p.dir.join("orden.txt")).unwrap_or_default();
            let mut it = orden.trim().splitn(2, ' ');
            let n: u32 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let cmd = it.next().unwrap_or("").trim().to_string();
            if n > p.hecho {
                tracing::info!("prueba total: orden {n} «{cmd}»");
                p.actual = Some((n, cmd.clone(), p.frame));
                p.nota.clear();
                p5::text_check_clear();
                self.prueba_total_start(ctx, &l, &cmd);
            }
        }
        // ---- ¿terminada?
        let done = {
            let p = self.ptotal.as_mut().unwrap();
            match &p.actual {
                Some((_, cmd, since)) => {
                    let waited = p.frame - since;
                    if cmd.starts_with("foto ") {
                        let got = p.foto.as_ref().and_then(|(_, slot)| slot.lock().unwrap().take());
                        match got {
                            Some(img) => {
                                let name = p.foto.take().map(|f| f.0).unwrap_or_default();
                                let px: Vec<u8> = img.pixels.iter().flat_map(|c| { let a = c.to_array(); [a[0], a[1], a[2]] }).collect();
                                if let Some(i) = image::RgbImage::from_raw(img.size[0] as u32, img.size[1] as u32, px) {
                                    let mut buf = Vec::new();
                                    let ok = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 85).encode_image(&i).is_ok();
                                    if !ok || std::fs::write(p.dir.join("fotos").join(format!("{name}.jpg")), &buf).is_err() {
                                        p.nota = "no se pudo guardar".into();
                                    }
                                }
                                true
                            }
                            None if waited > 240 => {
                                p.nota = "la foto no llegó".into();
                                p.foto = None;
                                true
                            }
                            None => false,
                        }
                    } else {
                        // (las demás, cuando ya se ha metido todo lo de la cola y se ha pintado un fotograma más)
                        p.cola.is_empty() && waited >= 2
                    }
                }
                None => false,
            }
        };
        if done {
            let p = self.ptotal.as_mut().unwrap();
            if let Some((n, _, _)) = p.actual.take() {
                p.hecho = n;
            }
        }
        self.prueba_total_estado(ctx, &l);
    }

    fn prueba_total_start(&mut self, ctx: &egui::Context, l: &p5::Lienzo, cmd: &str) {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let arg = |i: usize| parts.get(i).copied().unwrap_or("");
        let num = |i: usize| parts.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let mut events: Vec<Vec<egui::Event>> = Vec::new();
        let pos_of = |x: f32, y: f32| l.p(x, y);
        match arg(0) {
            "ir" => self.prueba_total_ir(ctx, arg(1), arg(2)),
            "tecla" => {
                if let Some(k) = key_of(arg(1)) {
                    let mut mods = if parts.contains(&"ctrl") { egui::Modifiers::CTRL } else { egui::Modifiers::NONE };
                    // («cmd»: Cmd en Mac, Ctrl en lo demás, como lo da egui-winit)
                    if parts.contains(&"cmd") {
                        mods = mods | egui::Modifiers::COMMAND;
                    }
                    if parts.contains(&"shift") {
                        mods = mods | egui::Modifiers::SHIFT;
                    }
                    events.push(vec![egui::Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: mods }]);
                    // («sinsoltar»: sin el evento de soltar, como pasa en macOS con Cmd pulsado)
                    if !parts.contains(&"sinsoltar") {
                        events.push(vec![egui::Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: mods }]);
                    }
                } else {
                    self.ptotal.as_mut().unwrap().nota = format!("tecla desconocida «{}»", arg(1));
                }
            }
            "escribir" => {
                let text = cmd.splitn(2, ' ').nth(1).unwrap_or("").to_string();
                events.push(vec![egui::Event::Text(text)]);
            }
            "mover" => {
                let p = pos_of(num(1), num(2));
                self.ptotal.as_mut().unwrap().pointer = p;
                events.push(vec![egui::Event::PointerMoved(p)]);
                events.push(vec![]);
            }
            "clic" | "clicd" => {
                let p = pos_of(num(1), num(2));
                self.ptotal.as_mut().unwrap().pointer = p;
                let button = if arg(0) == "clicd" { egui::PointerButton::Secondary } else { egui::PointerButton::Primary };
                events.push(vec![egui::Event::PointerMoved(p)]);
                events.push(vec![egui::Event::PointerButton { pos: p, button, pressed: true, modifiers: Default::default() }]);
                events.push(vec![egui::Event::PointerButton { pos: p, button, pressed: false, modifiers: Default::default() }]);
                events.push(vec![]);
            }
            "rueda" => {
                let p = self.ptotal.as_ref().unwrap().pointer;
                events.push(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -num(1)), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Unknown }]);
                let _ = p;
            }
            "foto" => {
                let slot: Arc<Mutex<Option<Arc<egui::ColorImage>>>> = Default::default();
                let s2 = slot.clone();
                ctx.request_screenshot(move |img| *s2.lock().unwrap() = Some(img));
                self.ptotal.as_mut().unwrap().foto = Some((arg(1).to_string(), slot));
            }
            "tam" => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(num(1), num(2))));
            }
            "max" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
            "normal" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false)),
            "idioma" => self.prof.lang = if arg(1) == "en" { "en".into() } else { "es".into() },
            "salir" => std::process::exit(0),
            "nada" | "" => {}
            other => self.ptotal.as_mut().unwrap().nota = format!("orden desconocida «{other}»"),
        }
        self.ptotal.as_mut().unwrap().cola.extend(events);
    }

    /// Ir a una pantalla como una navegación normal (con su transición).
    fn prueba_total_ir(&mut self, ctx: &egui::Context, to: &str, arg: &str) {
        self.p5_avisos = false;
        self.p5_end = None;
        self.p5_tickets_open = false;
        let screen = match to {
            "menu" | "inicio" => Screen::Menu,
            "biblioteca" => Screen::Home,
            "conectar" => Screen::Hosts,
            "anadir" => Screen::AddPc,
            "compartir" => Screen::Clients,
            "perfil" => Screen::Profile,
            "perfilde" => Screen::UserProfile(arg.to_string()),
            "amigos" => Screen::Friends,
            "accesos" => Screen::Access,
            "persona" => Screen::Person(arg.to_string()),
            "ajustes" => Screen::Settings(arg.parse().unwrap_or(0)),
            "tickets" => {
                self.p5_tickets_open = true;
                Screen::Settings(6)
            }
            "avisos" => {
                self.p5_avisos = true;
                Screen::Menu
            }
            "juego" => Screen::GameCfg(if arg.is_empty() { self.local.first().map(|g| g.id.clone()).unwrap_or_else(|| "custom:0".into()) } else { arg.to_string() }),
            "pc" => Screen::PcCfg(if arg.is_empty() { crate::account::my_pcs().first().map(|p| p.id.clone()).unwrap_or_else(|| "muestra".into()) } else { arg.to_string() }),
            "sesion" => {
                self.p5_end = Some(sala_p5::SessionEnd { game: "Juego con un nombre bastante largo".into(), pc: "PC-SALÓN".into(), secs: 60, people: Vec::new(), image: String::new(), games: vec![("Juego con un nombre bastante largo".into(), 0), ("Otro juego".into(), 30)], since: crate::store::now_secs() });
                Screen::Menu
            }
            _ => {
                self.ptotal.as_mut().unwrap().nota = format!("pantalla desconocida «{to}»");
                return;
            }
        };
        if self.local.is_empty() {
            self.local = ["Iron Tide", "Neon Drift", "Hollow Peaks", "Grid Zero", "Ashfall", "Paper Moon"].iter().enumerate().map(|(i, n)| Game { id: format!("custom:{i}"), name: n.to_string(), source: "Steam".into(), ..Default::default() }).collect();
        }
        self.p5_pending = Some(screen);
        let secs = p5::trans::start(ctx);
        self.p5_sweep = Some((p5::Anim::new(secs), false));
    }

    fn prueba_total_estado(&mut self, ctx: &egui::Context, l: &p5::Lienzo) {
        // botones que se pueden pulsar (del fotograma anterior), en coordenadas del lienzo
        let content = ctx.content_rect();
        let mut botones: Vec<[i32; 4]> = ctx.viewport(|v| {
            v.prev_pass
                .widgets
                .layers()
                .flat_map(|(_, ws)| ws.iter())
                .filter(|w| w.enabled && w.sense.senses_click() && w.interact_rect.area() > 40.0 && content.contains_rect(w.interact_rect.shrink(1.0)))
                .map(|w| {
                    let a = l.inv(w.interact_rect.min);
                    let b = l.inv(w.interact_rect.max);
                    [a.x.round() as i32, a.y.round() as i32, (b.x - a.x).round() as i32, (b.y - a.y).round() as i32]
                })
                .collect()
        });
        botones.sort();
        botones.dedup();
        let p = self.ptotal.as_ref().unwrap();
        let ms: f32 = if p.tiempos.is_empty() { 0.0 } else { p.tiempos.iter().sum::<f32>() / p.tiempos.len() as f32 };
        let peor = p.tiempos.iter().copied().fold(0.0f32, f32::max);
        let j = serde_json::json!({
            "hecho": p.hecho,
            "nota": p.nota,
            "pantalla": format!("{:?}", self.screen),
            "avisos": self.p5_avisos,
            "fin_sesion": self.p5_end.is_some(),
            "transicion": self.p5_sweep.is_some() || self.p5_pending.is_some(),
            "foco_texto": ctx.text_edit_focused(),
            "lienzo": [l.origin.x, l.origin.y, l.scale],
            "tam": [content.width(), content.height()],
            "maximizada": ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
            "botones": botones,
            "recortes": p5::text_check_list(),
            "ms": ms,
            "ms_peor": peor,
            "cpu_ms": cpu_avg(),
        });
        let tmp = p.dir.join("estado.tmp");
        if std::fs::write(&tmp, j.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, p.dir.join("estado.json"));
        }
    }
}

static CPU: std::sync::Mutex<std::collections::VecDeque<f32>> = std::sync::Mutex::new(std::collections::VecDeque::new());

/// CPU por fotograma (lógica + teselado), últimos 120.
pub fn cpu_sample(ms: f32) {
    let mut q = CPU.lock().unwrap();
    q.push_back(ms);
    while q.len() > 120 {
        q.pop_front();
    }
}

fn cpu_avg() -> f32 {
    let q = CPU.lock().unwrap();
    if q.is_empty() { 0.0 } else { q.iter().sum::<f32>() / q.len() as f32 }
}
