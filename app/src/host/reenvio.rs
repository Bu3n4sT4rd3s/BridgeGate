//! Reenvío entre invitados: si la subida de este PC no da para mandar el vídeo a todos, uno de ellos (el
//! que mejor lo recibe) lo reenvía a los demás tal cual, cifrado con una clave del grupo. Red de seguridad:
//! a quien le vaya peor así, vuelve a recibirlo directo.

use super::*;

pub(super) fn relay_send(s: &Sink, m: &net::RelayMsg) {
    if matches!(m, net::RelayMsg::Stop { .. }) {
        info!("prueba: el aviso de volver a directo se pierde");
        return;
    }
    if let Ok(j) = serde_json::to_vec(m) {
        send(&s.transport, &s.tx, kind::RELAY, &j);
    }
}

/// Enlace reenviador → seguidor.
pub(super) struct RelayLink {
    pub(super) id: u32,
    pub(super) follower: u64,
    pub(super) since: Instant,
    /// Confirmado por el reenviador (bit 0) y por el seguidor (bit 1).
    pub(super) ups: u8,
    pub(super) live: bool,
    /// Segundos seguidos yéndole peor que directo.
    pub(super) bad: u8,
}

pub(super) struct Chain {
    pub(super) relay: u64,
    pub(super) crypto: Arc<Mutex<Crypto>>,
    pub(super) links: Vec<RelayLink>,
}

#[derive(Default)]
pub(super) struct Relaying {
    pub(super) chain: Option<Chain>,
    /// No se vuelve a intentar antes de esto (tras un fallo o una vuelta a directo).
    pub(super) cool: Option<Instant>,
    /// Segundos seguidos con varios invitados congestionados a la vez.
    pub(super) congested: u32,
}

impl Relaying {
    /// Reenviador y su cifrado, si hay algún seguidor recibiendo ya a través de él.
    pub(super) fn active(&self) -> Option<(u64, Arc<Mutex<Crypto>>)> {
        self.chain.as_ref().filter(|c| c.links.iter().any(|l| l.live)).map(|c| (c.relay, c.crypto.clone()))
    }

    pub(super) fn stop_link(sinks: &mut [Sink], relay: u64, l: &RelayLink) {
        for s in sinks.iter_mut() {
            if s.id == relay || s.id == l.follower {
                relay_send(s, &net::RelayMsg::Stop { id: l.id });
            }
            if s.id == l.follower && s.relayed {
                s.relayed = false;
                s.last_rfi = None;
                s.last_key = None;
                s.shared.idr.store(true, Ordering::SeqCst); // (otra vez directo: empieza con keyframe)
            }
        }
    }

    pub(super) fn give_up(&mut self, secs: u64) {
        self.cool = Some(Instant::now() + Duration::from_secs(secs));
        self.congested = 0;
    }

    /// Mensajes de los clientes (cada vuelta) y quién se ha ido.
    pub(super) fn poll(&mut self, sinks: &mut [Sink]) {
        let msgs: Vec<(u64, net::RelayMsg)> = sinks.iter().flat_map(|s| std::mem::take(&mut *s.shared.relay_in.lock().unwrap()).into_iter().map(move |m| (s.id, m))).collect();
        let Some(c) = self.chain.as_mut() else { return };
        let mut failed = false;
        for (from, m) in msgs {
            match m {
                net::RelayMsg::Cands { id, list } => {
                    if let Some(l) = c.links.iter().find(|l| l.id == id) {
                        let to = if from == c.relay { l.follower } else { c.relay };
                        if let Some(s) = sinks.iter().find(|s| s.id == to) {
                            relay_send(s, &net::RelayMsg::Cands { id, list });
                        }
                    }
                }
                net::RelayMsg::Up { id, ok } => {
                    let Some(i) = c.links.iter().position(|l| l.id == id) else { continue };
                    if !ok {
                        info!("reenvío: no se pudo conectar a los dos invitados entre sí");
                        let l = c.links.remove(i);
                        Self::stop_link(sinks, c.relay, &l);
                        failed = true;
                        continue;
                    }
                    let l = &mut c.links[i];
                    l.ups |= if from == c.relay { 1 } else { 2 };
                    if l.ups == 3 && !l.live {
                        l.live = true;
                        l.since = Instant::now();
                        let follower = l.follower;
                        for s in sinks.iter_mut() {
                            if s.id == follower {
                                s.relayed = true;
                                s.last_rfi = None;
                            }
                            if s.id == c.relay {
                                s.serving = true;
                            }
                        }
                        // (desde ya, el seguidor lo recibe del otro: empieza con keyframe)
                        sinks[0].last_key = None;
                        sinks[0].shared.idr.store(true, Ordering::SeqCst);
                        info!("reenvío: un invitado recibe ahora el vídeo a través de otro (menos subida para este PC)");
                    }
                }
                _ => {}
            }
        }
        // ¿Se ha ido alguien?
        if !sinks.iter().any(|s| s.id == c.relay) {
            info!("reenvío: el invitado que reenviaba se ha ido: todos otra vez directo");
            for l in std::mem::take(&mut c.links) {
                Self::stop_link(sinks, c.relay, &l);
            }
        }
        let relay = c.relay;
        c.links.retain(|l| {
            let here = sinks.iter().any(|s| s.id == l.follower);
            if !here {
                if let Some(s) = sinks.iter().find(|s| s.id == relay) {
                    relay_send(s, &net::RelayMsg::Stop { id: l.id });
                }
            }
            here
        });
        if c.links.is_empty() {
            for s in sinks.iter_mut() {
                s.serving = false;
            }
            self.chain = None;
            self.give_up(if failed { 120 } else { 60 });
        }
    }

    /// Cada segundo: ¿empezar?, ¿le va peor a alguien?
    pub(super) fn tick(&mut self, sinks: &mut [Sink]) {
        if let Some(c) = self.chain.as_mut() {
            let relay = c.relay;
            let mut gone = Vec::new();
            for (i, l) in c.links.iter_mut().enumerate() {
                if !l.live {
                    if l.since.elapsed() > Duration::from_secs(8) {
                        info!("reenvío: los invitados no llegan a conectarse entre sí");
                        gone.push(i);
                    }
                    continue;
                }
                let Some(f) = sinks.iter().find(|s| s.id == l.follower) else { continue };
                let (qd, loss, recv) = f.last;
                let (bqd, bloss) = f.base.unwrap_or((qd, loss));
                // (los primeros 2 s, el keyframe del cambio)
                if l.since.elapsed() < Duration::from_secs(2) {
                    continue;
                }
                let worse = recv == 0 || qd > bqd + 25.0 || loss > bloss + 1.0;
                l.bad = if worse { l.bad + if recv == 0 { 3 } else { 1 } } else { 0 };
                if l.bad >= 3 {
                    info!("reenvío: a un invitado le va peor así ({} recibidos, retraso {:.0} ms frente a {:.0}, pérdida {:.1} % frente a {:.1}): vuelve a directo", recv, qd, bqd, loss, bloss);
                    gone.push(i);
                }
            }
            for i in gone.into_iter().rev() {
                let l = c.links.remove(i);
                Self::stop_link(sinks, relay, &l);
            }
            if c.links.is_empty() {
                for s in sinks.iter_mut() {
                    s.serving = false;
                }
                self.chain = None;
                self.give_up(60);
            }
            return;
        }
        let force = std::env::var("PUENTE_RELE").is_ok_and(|v| v == "forzar");
        if sinks.iter().filter(|s| s.hello.relay).count() < 2 || self.cool.is_some_and(|t| Instant::now() < t) || std::env::var("PUENTE_RELE").is_ok_and(|v| v == "no") {
            self.congested = 0;
            return;
        }
        // Varios congestionados a la vez → el cuello de botella es la subida de este PC.
        let n = sinks.iter().filter(|s| s.hello.relay && s.last.2 > 0 && (s.last.0 > 30.0 || s.last.1 > 2.0)).count();
        self.congested = if n >= 2 && n * 2 >= sinks.len() { self.congested + 1 } else { 0 };
        if !(force || self.congested >= 3) {
            return;
        }
        // El que mejor lo recibe reenvía a los demás.
        let Some(r) = sinks.iter().filter(|s| s.hello.relay).max_by_key(|s| s.id).map(|s| s.id) else { return };
        let others: Vec<u64> = sinks.iter().filter(|s| s.hello.relay && s.id != r).map(|s| s.id).collect();
        info!("reenvío: {} — un invitado reenviará el vídeo a los otros {}", if force { "forzado" } else { "la subida de este PC no da para todos" }, others.len());
        let key: [u8; 32] = rand::random();
        let km = net::RelayMsg::Key { key: B64.encode(key) };
        let mut links = Vec::new();
        for s in sinks.iter().filter(|s| s.id == r || others.contains(&s.id)) {
            relay_send(s, &km);
        }
        for f in others {
            let id: u32 = rand::random::<u32>() & 0x7fff_ffff;
            let secret = B64.encode(rand::random::<[u8; 32]>());
            for s in sinks.iter() {
                if s.id == r || s.id == f {
                    relay_send(s, &net::RelayMsg::Peer { id, secret: secret.clone(), serve: s.id == r });
                }
            }
            links.push(RelayLink { id, follower: f, since: Instant::now(), ups: 0, live: false, bad: 0 });
        }
        self.chain = Some(Chain { relay: r, crypto: Arc::new(Mutex::new(Crypto::new(&key, net::Dir::HostToClient))), links });
        self.congested = 0;
        self.give_up(0);
    }
}

/// Cierra el segundo de estadísticas de cada invitado (y su referencia cuando recibe directo).
pub(super) fn close_second(sinks: &mut [Sink]) {
    for s in sinks.iter_mut() {
        let (qd, recv, lost) = std::mem::take(&mut s.sec);
        let loss = lost as f64 * 100.0 / (recv + lost).max(1) as f64;
        s.last = (qd as f64 / 1000.0, loss, recv);
        if !s.relayed && recv > 0 {
            s.base = Some(match s.base {
                Some((q, l)) => (q * 0.8 + s.last.0 * 0.2, l * 0.8 + loss * 0.2),
                None => (s.last.0, loss),
            });
        }
    }
}
