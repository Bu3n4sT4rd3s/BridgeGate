//! Registro: cada evento de `tracing` en una línea, a un archivo (datos de la app) y al logcat
//! de Android (etiqueta «puente»).
use std::io::Write;
use std::net::IpAddr;
use std::sync::Mutex;
use tracing::field::{Field, Visit};
use tracing::{Event, Metadata, Subscriber, span};

/// Cambia cada dirección IP por una etiqueta («[IP 1]», «[IP local 2]»): el registro se comparte
/// para pedir ayuda. El número es siempre el mismo para la misma IP, así se siguen las rutas.
fn tapar_ips(s: &str) -> String {
    static VISTAS: Mutex<Vec<IpAddr>> = Mutex::new(Vec::new());
    let de_ip = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    let mut out = String::with_capacity(s.len());
    let mut resto = s;
    let mut antes = ' ';
    while let Some(c) = resto.chars().next() {
        let n = resto.find(|c| !de_ip(c)).unwrap_or(resto.len());
        if n == 0 {
            out.push(c);
            antes = c;
            resto = &resto[c.len_utf8()..];
            continue;
        }
        let (trozo, cola) = resto.split_at(n);
        let pegado = antes.is_alphanumeric() || antes == '_' || cola.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        // «ip», «ip:puerto» o la ip con el punto o los dos puntos de la frase detrás
        let limpio = trozo.trim_end_matches('.');
        let ip = |x: &str| x.parse::<IpAddr>().ok().filter(|_| x.len() > 3);
        let hallada = if pegado {
            None
        } else {
            ip(limpio).map(|i| (i, limpio.len())).or_else(|| limpio.rfind(':').and_then(|k| ip(&limpio[..k]).map(|i| (i, k))))
        };
        match hallada {
            Some((i, k)) => {
                let mut v = VISTAS.lock().unwrap();
                let num = v.iter().position(|x| *x == i).unwrap_or_else(|| {
                    v.push(i);
                    v.len() - 1
                }) + 1;
                let local = match i {
                    IpAddr::V4(x) => x.is_private() || x.is_loopback() || x.is_link_local(),
                    IpAddr::V6(x) => x.is_loopback() || matches!(x.segments()[0] & 0xFFC0, 0xFE80) || x.segments()[0] & 0xFE00 == 0xFC00,
                };
                out += &if local { format!("[IP local {num}]") } else { format!("[IP {num}]") };
                out += &trozo[k..];
            }
            None => out += trozo,
        }
        antes = trozo.chars().last().unwrap_or(' ');
        resto = cola;
    }
    out
}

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
        let line = format!("{lvl} {}: {}", e.metadata().target(), tapar_ips(&m.0));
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
    // (que no crezca sin fin: pasado 2 MB, se guarda aparte y se empieza otro)
    if std::fs::metadata(path).is_ok_and(|m| m.len() > 2_000_000) {
        let _ = std::fs::rename(path, path.with_file_name("puente-anterior.log"));
    }
    let f = std::fs::OpenOptions::new().create(true).append(true).open(path).ok();
    let _ = tracing::subscriber::set_global_default(Lite(Mutex::new(f)));
}

#[cfg(test)]
mod tests {
    #[test]
    fn ips_tapadas() {
        let t = super::tapar_ips;
        let a = t("host 203.0.113.7:63573, host [2001:db8::7]:63573, host 192.168.1.20:5, relay 203.0.113.7:9 (IP pública 203.0.113.7).");
        for x in ["203.0", "192.168", "2001", "db8"] {
            assert!(!a.contains(x), "{a}");
        }
        assert!(a.contains(":63573") && a.contains("[IP local "), "{a}");
        let u = |x: &str| x.split("relay ").nth(1).unwrap().split(':').next().unwrap().to_string();
        assert_eq!(a.matches(&u(&a)).count(), 3, "{a}");
        assert!(!t("a fe80::1: sin red").contains("fe80"));
        for x in ["puente::ice: vídeo +3 s: 12:34:56", "1280x720 30 fps 0.1.550", "código ABCD-1234 «x::y»", "decodificar: VideoToolbox: -12903"] {
            assert_eq!(t(x), x);
        }
    }
}
