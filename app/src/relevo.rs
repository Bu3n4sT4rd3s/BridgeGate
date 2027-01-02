//! Reenvío de vídeo entre invitados, lado del cliente: este PC reenvía a otros el vídeo que le
//! llega cifrado con la clave del grupo, o lo recibe de otro invitado en vez del host.
//! (El host decide cuándo, y vuelve a mandarlo directo si así va peor.)

use crate::{
    ice::{self, Transport},
    net::{Crypto, Dir, RelayMsg, kind},
};
use base64::{Engine, engine::general_purpose::STANDARD as B64};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tracing::{info, warn};

pub struct Relay {
    /// Clave del vídeo del grupo.
    group: Option<Crypto>,
    /// Última secuencia del vídeo del grupo (para contar pérdidas).
    pub g_max_seq: u64,
    /// Enlaces a los que reenvío.
    serve: Vec<(u32, Arc<Transport>)>,
    /// Enlace del que recibo el vídeo: (id, paquetes, parar).
    from: Option<(u32, mpsc::Receiver<Vec<u8>>, Arc<AtomicBool>)>,
    /// Ya ha llegado vídeo por ese enlace. Hasta entonces sigue valiendo el directo: el host no deja de
    /// mandarlo hasta que los dos invitados le dicen que están conectados (y puede que uno no lo esté).
    flowing: bool,
    /// Último paquete bueno por ese enlace.
    last: Instant,
    /// Enlaces preparándose: (id, para pasarles los candidatos del otro).
    pending: Vec<(u32, mpsc::Sender<Vec<String>>)>,
    done_tx: mpsc::Sender<(u32, bool, Arc<Transport>)>,
    done_rx: mpsc::Receiver<(u32, bool, Arc<Transport>)>,
}

impl Default for Relay {
    fn default() -> Self {
        let (done_tx, done_rx) = mpsc::channel();
        Self { group: None, g_max_seq: 0, serve: Vec::new(), from: None, flowing: false, last: Instant::now(), pending: Vec::new(), done_tx, done_rx }
    }
}

fn send_host(tx: &Mutex<Crypto>, sock: &Transport, m: &RelayMsg) {
    if let Ok(j) = serde_json::to_vec(m) {
        let mut out = Vec::new();
        tx.lock().unwrap().seal(kind::RELAY, &j, &mut out);
        sock.send(&out);
    }
}

impl Relay {
    /// ¿El vídeo llega ahora por otro invitado? (entonces el directo se ignora)
    pub fn via_link(&self) -> bool {
        self.from.is_some() && self.flowing
    }

    /// Ha llegado un paquete bueno por el enlace. Devuelve true si es el primero (desde aquí el vídeo
    /// llega por él: se empieza de cero).
    pub fn arrived(&mut self) -> bool {
        self.last = Instant::now();
        !std::mem::replace(&mut self.flowing, true)
    }

    /// Llega vídeo directo del host mientras se recibe por el enlace: ¿hay que volver a él? El aviso del
    /// host (`Stop`) puede perderse por el camino, y entonces la imagen se quedaba parada para siempre.
    /// El host solo manda directo a quien ya no recibe por el enlace, así que basta con que este calle.
    pub fn stop_was_lost(&mut self) -> bool {
        if !self.via_link() || self.last.elapsed() < Duration::from_millis(500) {
            return false;
        }
        if let Some((_, _, stop)) = self.from.take() {
            stop.store(true, Ordering::SeqCst);
        }
        self.flowing = false;
        info!("reenvío: el enlace ha callado y el vídeo llega directo del host: se vuelve a él");
        true
    }

    /// Un mensaje del host. Devuelve true si cambia de dónde llega el vídeo.
    pub fn on_msg(&mut self, payload: &[u8], tx: &Arc<Mutex<Crypto>>, sock: &Arc<Transport>) -> bool {
        let Ok(m) = serde_json::from_slice::<RelayMsg>(payload) else { return false };
        match m {
            RelayMsg::Key { key } => {
                if let Some(k) = B64.decode(key).ok().and_then(|k| <[u8; 32]>::try_from(k.as_slice()).ok()) {
                    self.group = Some(Crypto::new(&k, Dir::ClientToHost));
                    self.g_max_seq = 0;
                }
                false
            }
            RelayMsg::Peer { id, secret, serve } => {
                let Some(secret) = B64.decode(secret).ok().and_then(|s| <[u8; 32]>::try_from(s.as_slice()).ok()) else { return false };
                let (ctx, crx) = mpsc::channel::<Vec<String>>();
                self.pending.push((id, ctx));
                let (tx, sock, done) = (tx.clone(), sock.clone(), self.done_tx.clone());
                let _ = std::thread::Builder::new().name("relevo".into()).spawn(move || {
                    let r = (|| -> anyhow::Result<Transport> {
                        let t = Transport::new_p2p(sock.stun_server(), &secret)?;
                        send_host(&tx, &sock, &RelayMsg::Cands { id, list: ice::encode_all(&t.candidates()) });
                        let remote = crx.recv_timeout(Duration::from_secs(8))?;
                        let path = t.connect(&ice::decode_all(&remote), Duration::from_secs(6))?;
                        anyhow::ensure!(!matches!(path, ice::Path::Relay(_)), "solo por el relay del servidor");
                        info!("reenvío: enlace con el otro invitado por {path} ({})", if serve { "le reenvío el vídeo" } else { "me lo reenvía" });
                        Ok(t)
                    })();
                    match r {
                        Ok(t) => {
                            let _ = done.send((id, serve, Arc::new(t)));
                            send_host(&tx, &sock, &RelayMsg::Up { id, ok: true });
                        }
                        Err(e) => {
                            warn!("reenvío: sin enlace con el otro invitado: {e:#}");
                            send_host(&tx, &sock, &RelayMsg::Up { id, ok: false });
                        }
                    }
                });
                false
            }
            RelayMsg::Cands { id, list } => {
                if let Some((_, c)) = self.pending.iter().find(|(i, _)| *i == id) {
                    let _ = c.send(list);
                }
                false
            }
            RelayMsg::Stop { id } => {
                let all = id == u32::MAX;
                self.pending.retain(|(i, _)| !all && *i != id);
                self.serve.retain(|(i, _)| !all && *i != id);
                if self.from.as_ref().is_some_and(|(i, _, _)| all || *i == id) {
                    if let Some((_, _, stop)) = self.from.take() {
                        stop.store(true, Ordering::SeqCst);
                    }
                    // (si no llegó nada por el enlace, el directo no se ha dejado nunca)
                    let was = std::mem::take(&mut self.flowing);
                    info!("reenvío: {}", if was { "el vídeo vuelve a llegar directo del host" } else { "se deja el enlace; el vídeo seguía llegando directo" });
                    return was;
                }
                false
            }
            RelayMsg::Up { .. } => false,
        }
    }

    /// Enlaces que han terminado de prepararse.
    pub fn poll(&mut self) {
        while let Ok((id, serve, t)) = self.done_rx.try_recv() {
            // (el host ya lo había dejado por imposible mientras se conectaba)
            let n = self.pending.len();
            self.pending.retain(|(i, _)| *i != id);
            if self.pending.len() == n {
                info!("reenvío: el enlace {id} ha llegado tarde: no se usa");
                continue;
            }
            if serve {
                // (hay que seguir leyendo: el otro puede estar aún sondeando y espera respuesta)
                let w = Arc::downgrade(&t);
                let _ = std::thread::Builder::new().name("relevo-tx".into()).spawn(move || {
                    let mut buf = vec![0u8; 2048];
                    while let Some(t) = w.upgrade() {
                        if t.recv(&mut buf, Duration::from_millis(20)).is_err() {
                            std::thread::sleep(Duration::from_millis(20));
                        }
                    }
                });
                self.serve.push((id, t));
                continue;
            }
            let (ptx, prx) = mpsc::channel();
            let stop = Arc::new(AtomicBool::new(false));
            let st = stop.clone();
            let _ = std::thread::Builder::new().name("relevo-rx".into()).spawn(move || {
                let mut buf = vec![0u8; 2048];
                while !st.load(Ordering::Relaxed) {
                    match t.recv(&mut buf, Duration::from_millis(20)) {
                        Ok(Some((n, _))) => {
                            if ptx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(_) => std::thread::sleep(Duration::from_millis(20)),
                    }
                }
            });
            if let Some((_, _, old)) = self.from.replace((id, prx, stop)) {
                old.store(true, Ordering::SeqCst);
            }
            self.flowing = false;
        }
    }

    /// Un paquete que ha llegado por el enlace (si hay).
    pub fn next_from_link(&self) -> Option<Vec<u8>> {
        self.from.as_ref().and_then(|(_, r, _)| r.try_recv().ok())
    }

    /// ¿Hay alguien a quien reenviar?
    pub fn serving(&self) -> bool {
        !self.serve.is_empty()
    }

    /// Vídeo del grupo que llega del host: se reenvía tal cual a mis seguidores.
    pub fn forward(&self, pkt: &[u8]) {
        for (_, t) in &self.serve {
            t.send(pkt);
        }
    }

    /// Descifra un paquete de vídeo del grupo. Devuelve (secuencia, carga).
    pub fn open<'a>(&mut self, pkt: &'a mut [u8]) -> Option<(u64, &'a [u8])> {
        let g = self.group.as_mut()?;
        let (k, p) = g.open(pkt)?;
        (k == kind::VIDEO_G).then_some((g.last_seq, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Con un solo lado del enlace en marcha, el directo tiene que seguir valiendo.
    #[test]
    fn el_directo_vale_hasta_que_llega_algo_por_el_enlace() {
        let sock = Arc::new(Transport::new_p2p(None, &[1; 32]).unwrap());
        let tx = Arc::new(Mutex::new(Crypto::new(&[2; 32], Dir::ClientToHost)));
        let stop = serde_json::to_vec(&RelayMsg::Stop { id: 7 }).unwrap();
        let mut r = Relay::default();
        let link = |r: &mut Relay| {
            r.pending.push((7, mpsc::channel().0));
            r.done_tx.send((7, false, Arc::new(Transport::new_p2p(None, &[3; 32]).unwrap()))).unwrap();
            r.poll();
        };
        link(&mut r);
        assert!(!r.via_link());
        assert!(!r.on_msg(&stop, &tx, &sock), "no se ha cambiado: no hay que empezar de cero");
        link(&mut r);
        assert!(r.arrived() && r.via_link());
        assert!(!r.arrived(), "solo el primero");
        assert!(r.on_msg(&stop, &tx, &sock) && !r.via_link());
        // el aviso se pierde: con el enlace callado, vale el directo
        link(&mut r);
        r.arrived();
        assert!(!r.stop_was_lost(), "el enlace aún trae vídeo");
        r.last = Instant::now() - Duration::from_millis(600);
        assert!(r.stop_was_lost() && !r.via_link());
        assert!(!r.stop_was_lost(), "solo una vez");
    }
}
