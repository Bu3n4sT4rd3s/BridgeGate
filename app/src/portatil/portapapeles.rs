//! Portapapeles compartido del cliente portátil: en Windows, el de siempre (win::clipboard); en Mac
//! y Linux, arboard. Solo texto, hasta 100 KB (como el cliente de Windows).

pub struct Clip {
    /// Último texto que pasó por aquí (copiado aquí o llegado del PC2): no se reenvía.
    last: String,
    #[cfg(windows)]
    seq: u32,
    #[cfg(not(windows))]
    board: Option<arboard::Clipboard>,
}

impl Clip {
    pub fn new() -> Self {
        Self {
            last: String::new(),
            #[cfg(windows)]
            seq: crate::win::clipboard::seq(),
            #[cfg(not(windows))]
            board: arboard::Clipboard::new().map_err(|e| tracing::warn!("portapapeles: {e}")).ok(),
        }
    }

    fn get(&mut self) -> Option<String> {
        #[cfg(windows)]
        {
            let seq = crate::win::clipboard::seq();
            if seq == self.seq {
                return None;
            }
            self.seq = seq;
            crate::win::clipboard::get_text()
        }
        #[cfg(not(windows))]
        {
            self.board.as_mut()?.get_text().ok()
        }
    }

    /// Texto copiado aquí desde la última vez (si es nuevo).
    pub fn changed(&mut self) -> Option<String> {
        let t = self.get().filter(|t| *t != self.last && !t.is_empty() && t.len() <= 100_000)?;
        self.last = t.clone();
        Some(t)
    }

    /// Lo copiado en el PC2: aquí también.
    pub fn set(&mut self, t: &str) {
        if t == self.last {
            return;
        }
        self.last = t.to_string();
        #[cfg(windows)]
        {
            crate::win::clipboard::set_text(t);
            self.seq = crate::win::clipboard::seq();
        }
        #[cfg(not(windows))]
        if let Some(b) = self.board.as_mut() {
            let _ = b.set_text(t.to_string());
        }
    }
}
