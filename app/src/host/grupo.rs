//! Los invitados que ven lo mismo (solo el juego, misma resolución y fps) comparten una sola
//! captura y codificación: menos trabajo para la GPU y sin chocar con el límite de sesiones de
//! NVENC. Cada uno sigue recibiendo su copia cifrada, con su numeración, su FEC y su ritmo.

use super::*;

/// Por qué deja un invitado su captura.
pub(super) enum Exit {
    /// Sigue, pero con su propia captura (pide otra cosa o va muy por debajo del resto).
    Alone,
    /// La captura falló: se vuelve a arrancar.
    Failed(String),
    /// Se ha ido.
    Gone,
}

#[derive(Default)]
pub(super) struct SinkExit {
    pub(super) why: Mutex<Option<Exit>>,
    pub(super) cv: std::sync::Condvar,
}

impl SinkExit {
    pub(super) fn set(&self, e: Exit) {
        let mut w = self.why.lock().unwrap();
        if w.is_none() {
            *w = Some(e);
        }
        self.cv.notify_all();
    }
}

/// Un invitado que recibe el vídeo de una captura (propia o compartida).
pub(super) struct Sink {
    pub(super) shared: Arc<Shared>,
    pub(super) hello: Hello,
    pub(super) exit: Arc<SinkExit>,
    pub(super) transport: Arc<Transport>,
    pub(super) tx: Arc<Mutex<Crypto>>,
    pub(super) pacer: Pacer,
    pub(super) rc: RateController,
    pub(super) decision: cc::Decision,
    /// Últimos frames enviados con su número en NVENC (para recuperar sin keyframe).
    pub(super) sent_ts: std::collections::VecDeque<(u32, u64)>,
    pub(super) last_rfi: Option<(u32, u8)>,
    /// El próximo frame ya no usa lo que este invitado perdió: se le marca como de recuperación.
    pub(super) recovering: bool,
    /// Última clave que se le envió (número y cuándo).
    pub(super) last_key: Option<(u32, Instant)>,
    /// Bytes realmente enviados desde el último informe (para distinguir "red llena" de "nada que enviar").
    pub(super) sent_bytes: u64,
    pub(super) sent_t: Instant,
    /// Cuándo entró.
    pub(super) since: Instant,
    /// Desde cuándo va muy por debajo del resto.
    pub(super) behind: Option<Instant>,
    /// Para el reenvío entre invitados.
    pub(super) id: u64,
    /// Lo que informa en el segundo en curso: retraso máx (µs), recibidos, perdidos.
    pub(super) sec: (u32, u64, u64),
    /// El segundo anterior: retraso (ms), pérdida (%), recibidos.
    pub(super) last: (f64, f64, u64),
    /// Cómo le va recibiendo directo (media): retraso (ms) y pérdida (%).
    pub(super) base: Option<(f64, f64)>,
    /// Le llega el vídeo a través de otro invitado / lo reenvía a otros.
    pub(super) relayed: bool,
    pub(super) serving: bool,
}

impl Sink {
    /// Se le acaba de enviar una clave y aún no ha podido llegarle: otra no arregla nada y, con la red
    /// llena, la llena más (en un corte se mandaban hasta 10 en 5 s).
    pub(super) fn key_on_the_way(&self) -> bool {
        let delay = self.last.0.max(self.sec.0 as f64 / 1000.0).clamp(0.0, 550.0);
        self.last_key.is_some_and(|(_, t)| t.elapsed() < Duration::from_millis(150 + delay as u64))
    }

    pub(super) fn new(transport: Arc<Transport>, tx: Arc<Mutex<Crypto>>, shared: Arc<Shared>, hello: Hello, exit: Arc<SinkExit>) -> Self {
        let (w, h, fps) = share_key(&hello);
        let mut rc = RateController::new(hello.bitrate_kbps.clamp(500, 150_000), (w, h), fps, Instant::now());
        if sharp(&hello) {
            rc = rc.sharp();
        }
        Self {
            decision: rc.decision(),
            rc,
            pacer: Pacer::spawn(transport.clone(), tx.clone()),
            transport,
            tx,
            shared,
            hello,
            exit,
            sent_ts: Default::default(),
            last_rfi: None,
            recovering: false,
            last_key: None,
            sent_bytes: 0,
            sent_t: Instant::now(),
            since: Instant::now(),
            behind: None,
            id: {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                NEXT.fetch_add(1, Ordering::Relaxed)
            },
            sec: (0, 0, 0),
            last: (0.0, 0.0, 0),
            base: None,
            relayed: false,
            serving: false,
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        // (si nadie ha dicho nada —p. ej. el hilo de captura se ha caído—, que se vuelva a arrancar)
        self.exit.set(Exit::Failed("fallo interno del hilo de captura".into()));
    }
}

/// Resolución y fps que pide el PC1 (lo que tiene que coincidir para compartir).
pub(super) fn share_key(h: &Hello) -> (u32, u32, u32) {
    (h.width.clamp(320, 7680) & !1, h.height.clamp(240, 4320) & !1, h.fps.clamp(10, 240))
}

/// Una captura en marcha y quién está esperando para entrar.
pub(super) struct Group {
    /// (ancho, alto, fps, códec) si se le puede unir alguien; None si no (escritorio, agente, aparte).
    pub(super) key: Mutex<Option<(u32, u32, u32, String)>>,
    pub(super) joining: Mutex<Vec<Sink>>,
    /// Captura aparte de alguien que salió de una compartida: no se le une nadie.
    pub(super) private: bool,
    /// Cómo avisar a cada invitado aunque el hilo de la captura no responda.
    pub(super) exits: Mutex<Vec<std::sync::Weak<SinkExit>>>,
    /// El vigía la dio por perdida: si el hilo vuelve, que acabe sin enviar nada.
    pub(super) dead: AtomicBool,
}

pub(super) static GROUPS: Mutex<Vec<Arc<Group>>> = Mutex::new(Vec::new());

impl Group {
    pub(super) fn set_key(&self, k: Option<(u32, u32, u32, String)>) {
        *self.key.lock().unwrap() = k;
    }

    /// El hilo se ha quedado clavado en la gráfica: se le deja y cada invitado arranca otra captura.
    pub(super) fn abandon(&self) {
        self.dead.store(true, Ordering::SeqCst);
        // (primero fuera de la lista: así no entra nadie más)
        GROUPS.lock().unwrap().retain(|g| !std::ptr::eq(Arc::as_ptr(g), self));
        for e in self.exits.lock().unwrap().drain(..).filter_map(|e| e.upgrade()) {
            e.set(Exit::Failed("la gráfica no responde: se arranca otra captura".into()));
        }
        drop(std::mem::take(&mut *self.joining.lock().unwrap()));
    }

    /// Sin invitados: se cierra (y deja de aceptar a nadie) si tampoco hay nadie esperando para entrar.
    pub(super) fn finish(&self) -> bool {
        let mut groups = GROUPS.lock().unwrap();
        let empty = self.joining.lock().unwrap().is_empty();
        if empty {
            groups.retain(|g| !std::ptr::eq(Arc::as_ptr(g), self));
        }
        empty
    }
}

/// Quita la captura de la lista al acabar (bien o mal); quien esperaba para entrar vuelve a empezar.
pub(super) struct GroupGuard(Arc<Group>);

impl Drop for GroupGuard {
    fn drop(&mut self) {
        GROUPS.lock().unwrap().retain(|g| !Arc::ptr_eq(g, &self.0));
        drop(std::mem::take(&mut *self.0.joining.lock().unwrap()));
    }
}

/// Prototipo de nitidez: si lo pide y puede con HEVC (con H.264 no compensa encoger menos).
pub(super) fn sharp(h: &Hello) -> bool {
    h.sharp && h.codecs.iter().any(|c| c == "hevc")
}

/// Cuánto puede pesar una imagen: 3 veces la media si todos usan la nitidez y tienen el esqueleto para
/// tapar la espera. Solo con poca red: con más de 3 Mbps apenas se gana nitidez. (El envío, al ritmo de
/// siempre: más repartido, la espera se dispara; simred::banco_red_nitidez.)
pub(super) fn vbv_frames(sinks: &[Sink], skel: bool, kbps: u32) -> f32 {
    if skel && kbps <= 3000 && sinks.iter().all(|s| sharp(&s.hello) && s.hello.skel && !s.relayed) { 3.0 } else { 1.0 }
}

/// Caudal para el codificador del detalle: lo del control de congestión sin la paridad del FEC
/// ni el esqueleto.
pub(super) fn det_kbps(d: &cc::Decision, skel_kbps: u32) -> u32 {
    d.video_kbps().saturating_sub(skel_kbps).max(300)
}

pub(super) fn announce(sinks: &[Sink], cfg: &Config) -> Result<()> {
    for s in sinks {
        // (el esqueleto, solo a quien lo pidió y le llega directo)
        let mut c = cfg.clone();
        if !s.hello.skel || s.relayed {
            c.skel_kbps = 0;
        }
        let json = serde_json::to_vec(&c)?;
        *s.shared.config.lock().unwrap() = Some(c);
        send(&s.transport, &s.tx, kind::CONFIG, &json);
    }
    Ok(())
}

pub(super) fn clear_sent(sinks: &mut [Sink]) {
    for s in sinks {
        s.sent_ts.clear();
    }
}

/// Saca a un invitado de la captura compartida (seguirá con la suya).
pub(super) fn detach(sinks: &mut Vec<Sink>, i: usize) {
    let s = sinks.remove(i);
    if s.relayed || s.serving {
        relay_send(&s, &net::RelayMsg::Stop { id: u32::MAX }); // (con su captura, todo directo)
    }
    s.exit.set(Exit::Alone);
}

/// Lo que se codifica para todo el grupo: lo que aguanta el peor (bitrate, resolución y fps).
pub(super) fn group_decision(sinks: &[Sink]) -> cc::Decision {
    let mut d = sinks.iter().map(|s| s.decision).min_by_key(|d| d.video_kbps()).expect("sin invitados");
    for s in sinks {
        d.level = d.level.max(s.decision.level);
        d.fps_div = d.fps_div.max(s.decision.fps_div);
    }
    d
}

/// Hilo de la captura: corre mientras le quede algún invitado.
pub(super) fn run_group(group: Arc<Group>, first: Sink, monitor: usize) {
    let guard = GroupGuard(group);
    let mut sinks = vec![first];
    if let Err(e) = produce(&guard.0, &mut sinks, monitor) {
        let msg = format!("{e:#}");
        for s in &sinks {
            s.exit.set(Exit::Failed(msg.clone()));
        }
    }
    drop(guard);
}

/// Hilo de cada invitado: entra en la captura de otro que ve lo mismo o arranca la suya, y espera.
pub(super) fn stream(transport: Arc<Transport>, tx: Arc<Mutex<Crypto>>, shared: Arc<Shared>, monitor: usize, hello: Hello) -> Result<()> {
    let mut alone = false;
    loop {
        let exit = Arc::new(SinkExit::default());
        let mut sink = Some(Sink::new(transport.clone(), tx.clone(), shared.clone(), hello.clone(), exit.clone()));
        let share = !alone && !win::desktop::is_agent() && shared.game_only.load(Ordering::SeqCst) && shared.quality.lock().unwrap().is_none() && std::env::var_os("PUENTE_SIN_COMPARTIR").is_none();
        if share {
            let want = share_key(&hello);
            let groups = GROUPS.lock().unwrap();
            let fits = |k: &(u32, u32, u32, String)| (k.0, k.1, k.2) == want && hello.codecs.iter().map(String::as_str).chain(["h264"]).any(|c| c == k.3);
            if let Some(g) = groups.iter().find(|g| g.key.lock().unwrap().as_ref().is_some_and(fits)) {
                info!("captura compartida: este invitado ve lo mismo que otro y usa su codificación");
                g.exits.lock().unwrap().push(Arc::downgrade(&exit));
                g.joining.lock().unwrap().push(sink.take().unwrap());
            }
        }
        if let Some(sink) = sink {
            let g = Arc::new(Group { key: Mutex::new(None), joining: Mutex::new(Vec::new()), private: !share, exits: Mutex::new(vec![Arc::downgrade(&exit)]), dead: AtomicBool::new(false) });
            GROUPS.lock().unwrap().push(g.clone());
            std::thread::Builder::new().name("captura".into()).spawn(move || run_group(g, sink, monitor))?;
        }
        let mut why = exit.why.lock().unwrap();
        loop {
            match why.take() {
                Some(Exit::Alone) => {
                    alone = true;
                    break;
                }
                Some(Exit::Failed(e)) => anyhow::bail!(e),
                Some(Exit::Gone) => return Ok(()),
                None => {}
            }
            if shared.stop.load(Ordering::SeqCst) {
                // (la captura lo quita en su siguiente vuelta; se le da un momento para que lo haga)
                let _ = exit.cv.wait_timeout_while(why, Duration::from_secs(1), |w| w.is_none());
                return Ok(());
            }
            why = exit.cv.wait_timeout(why, Duration::from_millis(100)).unwrap().0;
        }
    }
}
