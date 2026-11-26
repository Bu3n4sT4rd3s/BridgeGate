//! Mandos en el PC2: cada mando del PC1 aparece como un mando Xbox 360 "real" (driver ViGEmBus),
//! así lo reconoce cualquier juego. La vibración que pide el juego vuelve al PC1.
//!
//! Si ViGEmBus no está instalado, la primera vez que llega un mando se abre su instalador
//! (va junto a puente.exe) con permiso de administrador.

use crate::net::{MAX_PADS, PadState};
use std::sync::Arc;
use tracing::{info, warn};
use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};
use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{HSTRING, w},
};

const INSTALLER: &str = "ViGEmBus_1.22.0_x64_x86_arm64.exe";

pub struct Pads {
    client: Option<Arc<Client>>,
    targets: [Option<Xbox360Wired<Arc<Client>>>; MAX_PADS],
    install_tried: bool,
    last_try: Option<std::time::Instant>,
    /// Envía [hueco, motor grande, motor pequeño] al PC1.
    rumble: Arc<dyn Fn([u8; 3]) + Send + Sync>,
}

impl Pads {
    pub fn new(rumble: impl Fn([u8; 3]) + Send + Sync + 'static) -> Self {
        Self { client: None, targets: Default::default(), install_tried: false, last_try: None, rumble: Arc::new(rumble) }
    }

    fn client(&mut self) -> Option<Arc<Client>> {
        if self.client.is_none() {
            // (no reintentar en cada paquete: cada 2 s)
            if self.last_try.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
                return None;
            }
            self.last_try = Some(std::time::Instant::now());
            match Client::connect() {
                Ok(c) => self.client = Some(Arc::new(c)),
                Err(vigem_client::Error::BusNotFound) => {
                    if !self.install_tried {
                        self.install_tried = true;
                        install();
                    }
                    return None;
                }
                Err(e) => {
                    if !self.install_tried {
                        self.install_tried = true;
                        warn!("mandos: ViGEmBus no responde ({e:?})");
                    }
                    return None;
                }
            }
        }
        self.client.clone()
    }

    pub fn update(&mut self, st: &PadState) {
        let i = st.slot as usize;
        if i >= MAX_PADS {
            return;
        }
        if !st.connected {
            if self.targets[i].take().is_some() {
                info!("mando {} retirado", i + 1);
            }
            return;
        }
        if self.targets[i].is_none() {
            let Some(client) = self.client() else { return };
            let mut t = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
            if let Err(e) = t.plugin().and_then(|_| t.wait_ready()) {
                warn!("mandos: no se pudo crear el mando {} ({e:?})", i + 1);
                return;
            }
            // Vibración: el driver avisa cuando el juego la cambia.
            match t.request_notification() {
                Ok(n) => {
                    let rumble = self.rumble.clone();
                    n.spawn_thread(move |_, x| rumble([i as u8, x.large_motor, x.small_motor]));
                }
                Err(e) => warn!("mandos: sin vibración en el mando {} ({e:?})", i + 1),
            }
            info!("mando {} conectado en el PC2 (Xbox 360 virtual)", i + 1);
            self.targets[i] = Some(t);
        }
        let g = XGamepad {
            buttons: XButtons(st.buttons),
            left_trigger: st.lt,
            right_trigger: st.rt,
            thumb_lx: st.lx,
            thumb_ly: st.ly,
            thumb_rx: st.rx,
            thumb_ry: st.ry,
        };
        if let Some(t) = self.targets[i].as_mut() {
            if t.update(&g).is_err() {
                self.targets[i] = None; // se volverá a crear con el siguiente estado
            }
        }
    }
}

fn install() {
    // (en la autoprueba no: el instalador se quedaría esperando y colgaría la prueba)
    if std::env::var_os("PUENTE_PRUEBA").is_some() {
        info!("mandos: sin ViGEmBus (autoprueba: no se instala)");
        return;
    }
    let path = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(INSTALLER)));
    let Some(path) = path.filter(|p| p.exists()) else {
        warn!("mandos: falta {INSTALLER} junto a puente.exe; instala ViGEmBus a mano para usar mandos");
        return;
    };
    println!("  Ha llegado un mando: Puente va a instalar ViGEmBus (el driver de mandos virtuales).");
    println!("  Acepta el permiso de Windows y sigue el instalador EN EL PC2 (Siguiente → Instalar).");
    let r = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(path.as_os_str()), None, None, SW_SHOWNORMAL) };
    if r.0 as isize <= 32 {
        warn!("mandos: no se pudo abrir el instalador de ViGEmBus");
    } else {
        info!("mandos: instalador de ViGEmBus abierto; los mandos funcionarán al terminar");
    }
}
