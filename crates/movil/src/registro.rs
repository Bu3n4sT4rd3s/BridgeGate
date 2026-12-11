//! Registro: cada evento de `tracing` en una línea, a un archivo (datos de la app) y al logcat
//! de Android (etiqueta «puente»).
use std::io::Write;
use std::sync::Mutex;
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber, span};

struct Lite(Mutex<Option<std::fs::File>>);
struct Msg(String);
impl Visit for Msg {
    fn record_debug(&mut self, f: &Field, v: &dyn std::fmt::Debug) {
        if f.name() == "message" {
            self.0 += &format!("{v:?}");
        } else {
            self.0 += &format!(" {}={v:?}", f.name());
        }
    }
}

#[cfg(target_os = "android")]
pub fn logcat(prio: i32, s: &str) {
    unsafe extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    let t = std::ffi::CString::new(s.replace('\0', " ")).unwrap_or_default();
    // SAFETY: cadenas C terminadas en nulo, vivas durante la llamada.
    unsafe { __android_log_write(prio, c"puente".as_ptr(), t.as_ptr()) };
}
#[cfg(not(target_os = "android"))]
pub fn logcat(_prio: i32, s: &str) {
    eprintln!("{s}");
}

impl Subscriber for Lite {
    fn enabled(&self, m: &Metadata) -> bool {
        *m.level() <= tracing::Level::INFO
    }
    fn new_span(&self, _: &span::Attributes) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _: &span::Id, _: &span::Record) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, e: &Event) {
        let mut m = Msg(String::new());
        e.record(&mut m);
        let lvl = *e.metadata().level();
        let line = format!("{lvl} {}: {}", e.metadata().target(), m.0);
        // (ANDROID_LOG_INFO = 4, WARN = 5, ERROR = 6)
        logcat(if lvl == tracing::Level::ERROR { 6 } else if lvl == tracing::Level::WARN { 5 } else { 4 }, &line);
        if let Some(f) = self.0.lock().unwrap().as_mut() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = writeln!(f, "{t} {line}");
        }
    }
    fn enter(&self, _: &span::Id) {}
    fn exit(&self, _: &span::Id) {}
}

pub fn init(path: &std::path::Path) {
    let f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
    let _ = tracing::subscriber::set_global_default(Lite(Mutex::new(f)));
}
