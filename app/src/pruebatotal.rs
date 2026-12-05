//! `puente --prueba-total SALIDA [partes]`: la prueba total (diseno/spec-pruebas.md). Abre Puente con un
//! perfil aparte y PUENTE_PRUEBA_TOTAL, y le va mandando los guiones de `app/pruebas/*.txt` (una parte
//! por archivo). Cada foto se revisa sola (negra, textos que se salen, fotogramas lentos, errores) y todo
//! acaba en SALIDA/informe.md + SALIDA/fotos/.
//!
//! Guion, una orden por línea (# = comentario):
//! - `env K=V` (al principio): variable para el Puente de esta parte.
//! - `## Título`: empieza una sección (y la base que repite `cada_boton`).
//! - Órdenes de la app: `ir P [arg]`, `tecla K [ctrl]`, `escribir T`, `mover X Y`, `clic X Y`, `clicd X Y`,
//!   `rueda N`, `foto N`, `tam W H`, `max`, `normal`, `idioma es|en` (coordenadas del lienzo 1920×1080).
//! - Del director: `esperar MS`, `quieto` (sin transición), `pantalla TEXTO` (comprueba), `fotos3 N` (foto en
//!   tamaño normal, mínimo y maximizada), `cada_boton N` (para cada botón: repite la sección hasta aquí,
//!   ratón encima → foto, clic → foto y adónde lleva), `teclas N` (Q, E, flechas, Intro, Esc con foto).

use anyhow::{Context, Result, bail};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const PARTES: &[(&str, &str)] = &[
    ("pantallas", include_str!("../pruebas/pantallas.txt")),
    ("ventana", include_str!("../pruebas/ventana.txt")),
    ("transiciones", include_str!("../pruebas/transiciones.txt")),
    ("sala", include_str!("../pruebas/sala.txt")),
    ("primera", include_str!("../pruebas/primera.txt")),
];

#[derive(serde::Deserialize, Default, Clone)]
struct Estado {
    hecho: u32,
    #[serde(default)]
    nota: String,
    #[serde(default)]
    pantalla: String,
    #[serde(default)]
    transicion: bool,
    #[serde(default)]
    foco_texto: bool,
    #[serde(default)]
    botones: Vec<[i32; 4]>,
    #[serde(default)]
    recortes: Vec<String>,
    #[serde(default)]
    ms: f32,
    #[serde(default)]
    ms_peor: f32,
}

struct App {
    dir: PathBuf,
    seq: u32,
    child: std::process::Child,
}

impl App {
    fn estado(&self) -> Option<Estado> {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("estado.json")).ok()?).ok()
    }
    fn vivo(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    /// Manda una orden y espera a que la app la dé por hecha.
    fn orden(&mut self, cmd: &str) -> Result<Estado> {
        self.seq += 1;
        let tmp = self.dir.join("orden.tmp");
        std::fs::write(&tmp, format!("{} {cmd}", self.seq))?;
        std::fs::rename(&tmp, self.dir.join("orden.txt"))?;
        let t0 = Instant::now();
        loop {
            if let Some(e) = self.estado().filter(|e| e.hecho >= self.seq) {
                return Ok(e);
            }
            if !self.vivo() {
                bail!("Puente se ha cerrado (¿se ha colgado?) con «{cmd}»");
            }
            if t0.elapsed() > Duration::from_secs(20) {
                bail!("Puente no responde a «{cmd}» en 20 s");
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    fn quieto(&mut self) -> Result<Estado> {
        let t0 = Instant::now();
        std::thread::sleep(Duration::from_millis(120));
        loop {
            let e = self.orden("nada")?;
            if !e.transicion || t0.elapsed() > Duration::from_secs(8) {
                // (y que acaben las animaciones de entrada de la pantalla: la cortina del perfil dura 0,9 s)
                std::thread::sleep(Duration::from_millis(700));
                return self.orden("nada");
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

#[derive(Default)]
struct Informe {
    text: String,
    ok: usize,
    mal: usize,
    aviso: usize,
}

impl Informe {
    fn check(&mut self, what: &str, ok: bool, detail: &str) {
        if ok {
            self.ok += 1;
            let _ = writeln!(self.text, "- ✅ {what}{}", if detail.is_empty() { String::new() } else { format!(" · {detail}") });
        } else {
            self.mal += 1;
            let _ = writeln!(self.text, "- ❌ {what} · {detail}");
        }
    }
    fn warn(&mut self, what: &str, detail: &str) {
        self.aviso += 1;
        let _ = writeln!(self.text, "- ⚠️ {what} · {detail}");
    }
}

/// ¿Foto negra o vacía? (luminancia media y desviación).
fn foto_vacia(path: &Path) -> Option<String> {
    let img = image::open(path).ok()?.to_luma8();
    let n = img.pixels().len().max(1) as f64;
    let mean = img.pixels().map(|p| p.0[0] as f64).sum::<f64>() / n;
    let var = img.pixels().map(|p| (p.0[0] as f64 - mean).powi(2)).sum::<f64>() / n;
    if var.sqrt() < 3.0 {
        Some(format!("foto lisa (media {mean:.0}, desviación {:.1})", var.sqrt()))
    } else {
        None
    }
}

struct Run<'a> {
    app: App,
    rep: &'a mut Informe,
    out: PathBuf,
    parte: String,
}

impl Run<'_> {
    fn foto(&mut self, name: &str) -> Result<Estado> {
        let full = format!("{}-{name}", self.parte);
        let e = self.app.orden(&format!("foto {full}"))?;
        let path = self.out.join("ui").join("fotos").join(format!("{full}.jpg"));
        let mut bad = Vec::new();
        if !e.nota.is_empty() {
            bad.push(e.nota.clone());
        }
        if let Some(v) = foto_vacia(&path) {
            bad.push(v);
        }
        if !e.recortes.is_empty() {
            bad.push(format!("textos que se salen: {}", e.recortes.join(" · ")));
        }
        self.rep.check(&format!("foto {full}"), bad.is_empty(), &if bad.is_empty() { format!("{} · {:.0} ms/fotograma", e.pantalla, e.ms) } else { bad.join(" · ") });
        if e.ms > 33.0 {
            self.rep.warn(&format!("lento en {full}"), &format!("{:.0} ms de media, peor {:.0} ms", e.ms, e.ms_peor));
        }
        Ok(e)
    }

    fn line(&mut self, l: &str, base: &[String]) -> Result<()> {
        let parts: Vec<&str> = l.split_whitespace().collect();
        let arg = |i: usize| parts.get(i).copied().unwrap_or("");
        match arg(0) {
            "esperar" => std::thread::sleep(Duration::from_millis(arg(1).parse().unwrap_or(300))),
            "quieto" => {
                self.app.quieto()?;
            }
            "pantalla" => {
                let e = self.app.orden("nada")?;
                let want = l["pantalla".len()..].trim();
                self.rep.check(&format!("pantalla «{want}»"), e.pantalla.contains(want), &format!("está en {}", e.pantalla));
            }
            "foto" => {
                self.foto(arg(1))?;
            }
            "fotos3" => {
                let n = arg(1).to_string();
                for (cmd, tag) in [("tam 1260 686", "normal"), ("tam 900 490", "minima"), ("max", "max")] {
                    self.app.orden(cmd)?;
                    std::thread::sleep(Duration::from_millis(500));
                    self.app.quieto()?;
                    self.foto(&format!("{n}-{tag}"))?;
                }
                self.app.orden("tam 1260 686")?;
                std::thread::sleep(Duration::from_millis(400));
                self.app.quieto()?;
            }
            "teclas" => {
                let n = arg(1).to_string();
                for k in ["E", "Q", "abajo", "derecha", "arriba", "izquierda", "intro", "esc"] {
                    let antes = self.app.orden("nada")?.pantalla;
                    self.app.orden(&format!("tecla {k}"))?;
                    std::thread::sleep(Duration::from_millis(250));
                    let e = self.app.quieto()?;
                    self.foto(&format!("{n}-tecla-{k}"))?;
                    if e.pantalla != antes {
                        let _ = writeln!(self.rep.text, "  - {k}: {antes} → {}", e.pantalla);
                    }
                }
            }
            "cada_boton" => {
                let n = arg(1).to_string();
                let e = self.app.quieto()?;
                let botones = e.botones.clone();
                let antes = e.pantalla.clone();
                let _ = writeln!(self.rep.text, "  - {} botones en {antes}", botones.len());
                // (sin los bordes finos de arrastrar/redimensionar)
                let botones: Vec<[i32; 4]> = botones.into_iter().filter(|b| b[2] >= 14 && b[3] >= 14).collect();
                for (i, b) in botones.iter().take(40).enumerate() {
                    if i > 0 {
                        // volver a como estaba (la sección otra vez)
                        for bl in base {
                            self.line(bl, &[])?;
                        }
                        self.app.quieto()?;
                    }
                    let (cx, cy) = (b[0] + b[2] / 2, b[1] + b[3] / 2);
                    self.app.orden(&format!("mover {cx} {cy}"))?;
                    std::thread::sleep(Duration::from_millis(350));
                    self.foto(&format!("{n}-b{:02}-encima", i + 1))?;
                    self.app.orden(&format!("clic {cx} {cy}"))?;
                    std::thread::sleep(Duration::from_millis(300));
                    let e = self.app.quieto()?;
                    self.foto(&format!("{n}-b{:02}-clic", i + 1))?;
                    let _ = writeln!(self.rep.text, "  - botón {} en ({cx}, {cy}) {}×{}: {}", i + 1, b[2], b[3], if e.pantalla != antes { format!("→ {}", e.pantalla) } else if e.foco_texto { "foco en un texto".into() } else { "misma pantalla".into() });
                    self.app.orden("tecla esc")?;
                }
            }
            _ => {
                let e = self.app.orden(l)?;
                if !e.nota.is_empty() {
                    self.rep.check(l, false, &e.nota);
                }
            }
        }
        Ok(())
    }
}

static ARRANQUES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn start(out: &Path, env: &[(String, String)]) -> Result<App> {
    let n = ARRANQUES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let dir = out.join("ui");
    std::fs::create_dir_all(dir.join("fotos"))?;
    let _ = std::fs::remove_file(dir.join("estado.json"));
    let _ = std::fs::remove_file(dir.join("orden.txt"));
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.env("PUENTE_PRUEBA_TOTAL", &dir).env("PUENTE_LOG_NAME", format!("puente-prueba-total-{n:02}.log")).env("PUENTE_PRUEBA", "1").env("PUENTE_P5_FORZAR", "1").env("PUENTE_P5_MUESTRA", "1").env("APPDATA", out.join("appdata")).env("LOCALAPPDATA", out.join("localappdata"));
    for (k, v) in env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().context("abrir Puente")?;
    let mut app = App { dir, seq: 0, child };
    let t0 = Instant::now();
    while app.estado().is_none() {
        if t0.elapsed() > Duration::from_secs(60) || !app.vivo() {
            let _ = app.child.kill();
            bail!("Puente no arranca (sin estado.json en 60 s)");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_millis(1500));
    Ok(app)
}

pub fn run(out: &Path, partes: &str) -> Result<bool> {
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out.join("appdata"))?;
    std::fs::create_dir_all(out.join("localappdata"))?;
    let todas = partes.is_empty() || partes == "todo";
    let elegidas: Vec<&str> = partes.split(',').map(str::trim).collect();
    let mut rep = Informe { text: format!("# Prueba total · {}\n\nPartes: {}\n", env!("CARGO_PKG_VERSION"), if todas { "todo".to_string() } else { partes.to_string() }), ..Default::default() };
    for (nombre, guion) in PARTES {
        if !todas && !elegidas.contains(nombre) {
            continue;
        }
        let _ = writeln!(rep.text, "\n# Parte «{nombre}»\n");
        let t0 = Instant::now();
        let env: Vec<(String, String)> = guion.lines().filter_map(|l| l.trim().strip_prefix("env ")).filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
        let app = match start(out, &env) {
            Ok(a) => a,
            Err(e) => {
                rep.check("arrancar", false, &format!("{e:#}"));
                continue;
            }
        };
        let mut run = Run { app, rep: &mut rep, out: out.to_path_buf(), parte: nombre.to_string() };
        let mut base: Vec<String> = Vec::new();
        let mut skip = false;
        for raw in guion.lines() {
            let l = raw.trim();
            if l.is_empty() || l.starts_with("env ") || (l.starts_with('#') && !l.starts_with("##")) {
                continue;
            }
            if let Some(t) = l.strip_prefix("## ") {
                let _ = writeln!(run.rep.text, "\n## {t}\n");
                base.clear();
                skip = false;
                continue;
            }
            if skip {
                continue;
            }
            if let Err(e) = run.line(l, &base) {
                run.rep.check(l, false, &format!("{e:#}"));
                let colgado = format!("{e:#}").contains("no responde");
                if colgado {
                    let _ = run.app.child.kill();
                    std::thread::sleep(Duration::from_millis(800));
                }
                if colgado || !run.app.vivo() {
                    // se ha cerrado: se vuelve a abrir y se sigue con la sección siguiente
                    match start(out, &env) {
                        Ok(a) => run.app = a,
                        Err(e) => {
                            run.rep.check("volver a abrir", false, &format!("{e:#}"));
                            break;
                        }
                    }
                }
                skip = true;
                continue;
            }
            if !l.starts_with("cada_boton") && !l.starts_with("foto") && !l.starts_with("teclas") && !l.starts_with("fotos3") && !l.starts_with("pantalla") {
                base.push(l.to_string());
            }
        }
        let _ = run.app.orden("salir");
        std::thread::sleep(Duration::from_millis(600));
        let _ = run.app.child.kill();
        let _ = writeln!(rep.text, "\n(parte «{nombre}» en {:.0} s)", t0.elapsed().as_secs_f32());
    }
    // errores del registro de Puente
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        let mut t = String::new();
        for i in 1..=ARRANQUES.load(std::sync::atomic::Ordering::Relaxed) {
            t += &std::fs::read_to_string(dir.join(format!("puente-prueba-total-{i:02}.log"))).unwrap_or_default();
        }
        {
            let lentos: Vec<&str> = t.lines().filter(|l| l.contains("fotograma lento")).take(40).collect();
            if !lentos.is_empty() {
                let _ = writeln!(rep.text, "\n# Fotogramas lentos\n\n{}", lentos.iter().map(|l| format!("- {}", l.get(11..).unwrap_or(l))).collect::<Vec<_>>().join("\n"));
            }
            let malos: Vec<&str> = t.lines().filter(|l| l.contains("panicked") || l.contains(" ERROR ")).take(30).collect();
            let _ = writeln!(rep.text, "\n# Registro\n");
            rep.check("sin pánicos ni errores en el registro", malos.is_empty(), &malos.join("\n  "));
        }
    }
    let _ = writeln!(rep.text, "\n**Resultado: {} bien · {} mal · {} avisos**", rep.ok, rep.mal, rep.aviso);
    std::fs::write(out.join("informe.md"), &rep.text)?;
    Ok(rep.mal == 0)
}
