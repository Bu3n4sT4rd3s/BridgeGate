//! Prueba automática del overlay (CI, en un Windows de GitHub; o a mano en un PC con gráfica):
//! abre Puente con el juego de prueba (patrón de colores distinto en cada zona), le pide abrir y
//! cerrar el overlay varias veces, hace clic en un botón de prueba del overlay y fotografía la
//! pantalla cada ~30 ms. Cada foto se compara con la del juego solo:
//!   J = el juego tal cual · O = overlay (juego oscurecido y en su sitio) · T = a medio fundido
//!   N = negro · D = el fondo desplazado respecto al juego · ? = otra cosa
//! y se exige: sin N ni D; al abrir, J… → O… sin volver a J (parpadeo); al cerrar, O… → J…;
//! el clic cae en el botón; al cerrar, la ventana del overlay queda oculta.
//!
//!   puente --prueba-overlay SALIDA JUEGO.exe
//!
//! Puente (la interfaz, otro proceso) se maneja con archivos en SALIDA/ui: `orden.txt` («N orden»)
//! y `estado.json`, que escribe ella (ver ui/prueba.rs).

use anyhow::{Context, Result, bail};
use std::os::windows::process::CommandExt as _;

trait Quiet {
    fn creation_flags_quiet(&mut self) -> &mut Self;
}
impl Quiet for Command {
    fn creation_flags_quiet(&mut self) -> &mut Self {
        self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
    }
}
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

const GAME_NAME: &str = "Juego de prueba";

#[derive(serde::Deserialize, Default, Clone, Debug)]
pub struct Estado {
    pub hecho: u32,
    pub juego: String,
    pub rect_juego: Option<(i32, i32, i32, i32)>,
    pub overlay: bool,
    pub capa_ok: bool,
    pub rect_overlay: Option<(i32, i32, i32, i32)>,
    pub rect_ventana: Option<(i32, i32, i32, i32)>,
    pub ventana_visible: bool,
    pub delante: String,
    pub boton: Option<(i32, i32, i32, i32)>,
    pub clics: u32,
}

struct Ui {
    dir: PathBuf,
    seq: u32,
}

impl Ui {
    fn estado(&self) -> Option<Estado> {
        let t = std::fs::read_to_string(self.dir.join("estado.json")).ok()?;
        serde_json::from_str(&t).ok()
    }
    fn orden(&mut self, o: &str) -> Result<Estado> {
        self.seq += 1;
        std::fs::write(self.dir.join("orden.txt"), format!("{} {o}", self.seq))?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(10) {
            if let Some(e) = self.estado().filter(|e| e.hecho >= self.seq) {
                return Ok(e);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        bail!("Puente no ha hecho «{o}» en 10 s")
    }
    fn esperar(&self, secs: u64, f: impl Fn(&Estado) -> bool) -> Option<Estado> {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(secs) {
            if let Some(e) = self.estado().filter(|e| f(e)) {
                return Some(e);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }
}

/// Foto de la pantalla (con las ventanas en capas, como el overlay) de `r`, a la mitad, en RGB.
fn grab(r: (i32, i32, i32, i32)) -> Option<Img> {
    use windows::Win32::Graphics::Gdi::*;
    let (w, h) = (r.2 / 2, r.3 / 2);
    if w < 8 || h < 8 {
        return None;
    }
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        SetStretchBltMode(mem, COLORONCOLOR);
        let ok = StretchBlt(mem, 0, 0, w, h, Some(screen), r.0, r.1, r.2, r.3, SRCCOPY | CAPTUREBLT).as_bool();
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        SelectObject(mem, old);
        let lines = if ok { GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS) } else { 0 };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        let rgb = px.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        Some(Img { w: w as usize, h: h as usize, rgb })
    }
}

#[derive(Clone)]
struct Img {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

impl Img {
    fn px(&self, x: usize, y: usize) -> [f32; 3] {
        let i = (y * self.w + x) * 3;
        [self.rgb[i] as f32, self.rgb[i + 1] as f32, self.rgb[i + 2] as f32]
    }
}

/// Lo que queda de la luz del juego debajo del overlay: el velo de su ventana (120 de 255, en
/// `local_overlay_ui`) y el de la sala (110 de 255, en ui/p5/sala.rs).
const VELO: f32 = (135.0 / 255.0) * (145.0 / 255.0);

fn luma(p: [f32; 3]) -> f32 {
    p[0] * 0.3 + p[1] * 0.59 + p[2] * 0.11
}

/// Qué se ve en `f` comparado con el juego solo (`base`). Devuelve (letra, detalle).
/// Para cada desplazamiento se cuenta qué parte de la foto coincide con el juego tal cual (k = 1) o
/// oscurecido como lo pone el overlay ([`VELO`]): los paneles no coinciden con nada y no estorban.
fn classify(base: &Img, f: &Img) -> (char, String) {
    if base.w != f.w || base.h != f.h {
        return ('?', "tamaño distinto".into());
    }
    const M: i32 = 6;
    let top = 34usize; // (la barra que se mueve, arriba, no cuenta)
    let mut pts = Vec::new();
    let mut lsum = 0.0;
    let mut y = top + M as usize;
    while y + (M as usize) < f.h {
        let mut x = M as usize;
        while x + (M as usize) < f.w {
            let p = f.px(x, y);
            lsum += luma(p);
            pts.push((x, y, p));
            x += 3;
        }
        y += 3;
    }
    if pts.is_empty() {
        return ('?', "sin muestras".into());
    }
    let mean = lsum / pts.len() as f32;
    if mean < 15.0 {
        return ('N', format!("brillo medio {mean:.0}"));
    }
    let sub: Vec<_> = pts.iter().step_by(5).cloned().collect();
    let frac_in = |pts: &[(usize, usize, [f32; 3])], k: f32, dx: i32, dy: i32| -> f32 {
        // (con el juego más oscuro los colores se parecen más entre sí: menos margen, o un
        // desplazamiento pasaría por bueno)
        let tol = 16.0 * (k / 0.53).min(1.0);
        let hit = pts
            .iter()
            .filter(|(x, y, p)| {
                let b = base.px((*x as i32 + dx) as usize, (*y as i32 + dy) as usize);
                (0..3).map(|c| (p[c] - b[c] * k).abs()).sum::<f32>() / 3.0 < tol
            })
            .count();
        hit as f32 / pts.len().max(1) as f32
    };
    let frac = |k: f32, dx: i32, dy: i32| frac_in(&pts, k, dx, dy);
    let ko = VELO;
    let (j0, o0) = (frac(1.0, 0, 0), frac(ko, 0, 0));
    let (j0s, o0s) = (frac_in(&sub, 1.0, 0, 0), frac_in(&sub, ko, 0, 0));
    // el mejor desplazamiento que no sea (0,0)
    let mut best = (0.0f32, 0, 0, 1.0f32);
    for dy in -M..=M {
        for dx in -M..=M {
            if (dx, dy) == (0, 0) {
                continue;
            }
            for k in [1.0, ko] {
                let v = frac_in(&sub, k, dx, dy);
                if v > best.0 {
                    best = (v, dx, dy, k);
                }
            }
        }
    }
    let det = format!("juego {:.0} % · overlay {:.0} % · desplazado ({},{}) px {:.0} %", j0 * 100.0, o0 * 100.0, best.1 * 2, best.2 * 2, best.0 * 100.0);
    // (a medio fundido: el juego en su sitio con un oscurecido intermedio)
    let t0 = [0.4f32, 0.5, 0.6, 0.7, 0.8, 0.9].iter().map(|k| frac_in(&sub, *k, 0, 0)).fold(0.0, f32::max);
    // (el margen, en proporción a lo que se ve del juego: la sala tapa casi dos tercios)
    if best.0 * 0.85 > j0s.max(o0s).max(t0) && best.0 > 0.2 {
        return ('D', det);
    }
    if j0 > 0.8 {
        ('J', det)
    } else if o0 > 0.2 && o0 > j0 {
        ('O', det)
    } else if j0 > 0.05 || o0 > 0.05 || t0 > 0.2 {
        ('T', det)
    } else {
        ('?', det)
    }
}

/// Fotos durante `ms` (cada ~30 ms).
fn record(r: (i32, i32, i32, i32), ms: u64) -> Vec<(u128, Img)> {
    let t = Instant::now();
    let mut out = Vec::new();
    while t.elapsed() < Duration::from_millis(ms) {
        if let Some(i) = grab(r) {
            out.push((t.elapsed().as_millis(), i));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    out
}

/// Hoja con las fotos (8 por fila, a 1/4) para mirarlas a ojo si algo falla.
fn save_sheet(path: &Path, frames: &[(u128, Img)]) {
    if frames.is_empty() {
        return;
    }
    let (w, h) = (frames[0].1.w / 2, frames[0].1.h / 2);
    let cols = 8usize;
    let rows = frames.len().div_ceil(cols);
    let mut sheet = image::RgbImage::new((w * cols) as u32, (h * rows) as u32);
    for (i, (_, f)) in frames.iter().enumerate() {
        let (ox, oy) = ((i % cols) * w, (i / cols) * h);
        for y in 0..h {
            for x in 0..w {
                let p = f.px((x * 2).min(f.w - 1), (y * 2).min(f.h - 1));
                sheet.put_pixel((ox + x) as u32, (oy + y) as u32, image::Rgb([p[0] as u8, p[1] as u8, p[2] as u8]));
            }
        }
    }
    let _ = sheet.save(path);
}

fn click_at(x: i32, y: i32) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;
    unsafe {
        // (primero fuera y luego hacia el botón, moviéndose: si el ratón no se mueve, egui no sabe
        // dónde está y no cuenta el clic)
        let _ = SetCursorPos(x - 40, y - 30);
        std::thread::sleep(Duration::from_millis(60));
        for i in 1..=8 {
            let _ = SetCursorPos(x - 40 + 5 * i, y - 30 + (30 * i) / 8);
            std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(80));
        let mk = |f| INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: f, time: 0, dwExtraInfo: 0 } } };
        SendInput(&[mk(MOUSEEVENTF_LEFTDOWN)], std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(Duration::from_millis(60));
        SendInput(&[mk(MOUSEEVENTF_LEFTUP)], std::mem::size_of::<INPUT>() as i32);
    }
}

struct Report {
    text: String,
    ok: bool,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: &str) {
        let _ = writeln!(self.text, "- {} {name}: {detail}", if ok { "✔" } else { "✘" });
        if !ok {
            self.ok = false;
        }
        tracing::info!("prueba overlay: {} {name}: {detail}", if ok { "bien" } else { "FALLO" });
    }
}

/// Una tanda: abrir, clic, cerrar, con fotos y comprobaciones.
fn cycle(ui: &mut Ui, rep: &mut Report, out: &Path, tag: &str, base: &Img, r: (i32, i32, i32, i32)) -> Result<()> {
    // abrir
    let rec = std::thread::spawn(move || record(r, 1300));
    std::thread::sleep(Duration::from_millis(60));
    ui.orden("abrir")?;
    let frames = rec.join().unwrap();
    let cls: Vec<(char, String)> = frames.iter().map(|(_, f)| classify(base, f)).collect();
    let seq: String = cls.iter().map(|c| c.0).collect();
    save_sheet(&out.join(format!("{tag}-abrir.jpg")), &frames);
    let first_o = seq.find('O');
    let flicker = first_o.is_some_and(|i| seq[i..].contains('J'));
    let bad: Vec<String> = cls.iter().zip(&frames).filter(|(c, _)| matches!(c.0, 'N' | 'D' | '?')).map(|(c, (t, _))| format!("{t} ms {} ({})", c.0, c.1)).take(4).collect();
    rep.check(&format!("{tag} · abrir"), first_o.is_some() && !flicker && bad.is_empty(), &format!("`{seq}`{}{}{}", if first_o.is_none() { " · no llega a verse" } else { "" }, if flicker { " · PARPADEO (vuelve al juego)" } else { "" }, if bad.is_empty() { String::new() } else { format!(" · {}", bad.join("; ")) }));
    // detalle de un fotograma ya abierto (para ver k y el desplazamiento)
    if let Some(i) = first_o {
        rep.text.push_str(&format!("  - abierto: {}\n", cls[(i + 3).min(cls.len() - 1)].1));
    }
    // clic en el botón de prueba
    let e = ui.esperar(3, |e| e.boton.is_some() && e.capa_ok).context("el overlay no enseña el botón de prueba")?;
    let b = e.boton.unwrap();
    let c0 = e.clics;
    click_at(b.0 + b.2 / 2, b.1 + b.3 / 2);
    let hit = ui.esperar(3, |e| e.clics > c0).is_some();
    rep.check(&format!("{tag} · clic en su sitio"), hit, &format!("botón en {b:?} · ventana del overlay {:?} · zona del overlay {:?}", e.rect_ventana, e.rect_overlay));
    std::thread::sleep(Duration::from_millis(300));
    // cerrar
    let rec = std::thread::spawn(move || record(r, 1300));
    std::thread::sleep(Duration::from_millis(60));
    ui.orden("cerrar")?;
    let frames = rec.join().unwrap();
    let cls: Vec<(char, String)> = frames.iter().map(|(_, f)| classify(base, f)).collect();
    let seq: String = cls.iter().map(|c| c.0).collect();
    save_sheet(&out.join(format!("{tag}-cerrar.jpg")), &frames);
    let first_j = seq.find('J');
    let back = first_j.is_some_and(|i| seq[i..].contains('O'));
    let ends_j = seq.ends_with("JJJJ");
    let bad: Vec<String> = cls.iter().zip(&frames).filter(|(c, _)| matches!(c.0, 'N' | 'D' | '?')).map(|(c, (t, _))| format!("{t} ms {} ({})", c.0, c.1)).take(4).collect();
    let e = ui.esperar(2, |e| !e.overlay).unwrap_or_default();
    rep.check(
        &format!("{tag} · cerrar"),
        ends_j && !back && bad.is_empty() && !e.ventana_visible,
        &format!("`{seq}`{}{}{}{}", if ends_j { "" } else { " · NO vuelve al juego" }, if back { " · vuelve a salir el overlay" } else { "" }, if e.ventana_visible { " · la ventana del overlay SIGUE VISIBLE" } else { "" }, if bad.is_empty() { String::new() } else { format!(" · {}", bad.join("; ")) }),
    );
    std::thread::sleep(Duration::from_millis(400));
    Ok(())
}

pub fn run(out: &Path, game_exe: &Path) -> Result<bool> {
    let _ = std::fs::remove_dir_all(out);
    let ui_dir = out.join("ui");
    std::fs::create_dir_all(&ui_dir)?;
    // perfil aparte (no toca el de este PC)
    let app = out.join("appdata");
    let local = out.join("localappdata");
    std::fs::create_dir_all(&app)?;
    std::fs::create_dir_all(&local)?;
    // (en este proceso también: así el juego se apunta en ese perfil)
    unsafe {
        std::env::set_var("APPDATA", &app);
        std::env::set_var("LOCALAPPDATA", &local);
    }
    let game_log = out.join("juego.log");
    crate::win::library::save_customs(&[crate::win::library::Custom { name: GAME_NAME.into(), exe: game_exe.display().to_string(), args: format!("\"{}\"", game_log.display()) }])?;
    let exe = std::env::current_exe()?;
    let mut child = Command::new(exe).env("PUENTE_PRUEBA_OVERLAY", &ui_dir).env("PUENTE_LOG_NAME", "puente-prueba-overlay.log").env("PUENTE_PRUEBA", "1").env("PUENTE_P5_FORZAR", "1").spawn().context("abrir Puente")?;
    let mut ui = Ui { dir: ui_dir, seq: 0 };
    let mut rep = Report { text: String::from("# Prueba del overlay\n\n"), ok: true };
    let res = (|| -> Result<()> {
        ui.esperar(60, |_| true).context("Puente no arranca (sin estado.json en 60 s)")?;
        for (modo, tag) in [("ventana", "ventana"), ("borde", "sin-bordes")] {
            ui.orden(&format!("lanzar {modo}"))?;
            let e = ui.esperar(30, |e| e.juego == "jugando" && e.rect_juego.is_some()).with_context(|| format!("el juego ({modo}) no se abre"))?;
            std::thread::sleep(Duration::from_millis(1500));
            let e = ui.estado().unwrap_or(e);
            let r = e.rect_juego.unwrap();
            let _ = writeln!(rep.text, "\n## Juego en {modo}: zona {r:?}\n");
            let base = grab(r).context("no se puede fotografiar la pantalla")?;
            let (_, b0) = classify(&base, &base);
            if classify(&base, &base).0 == 'N' {
                bail!("la foto del juego sale negra ({b0}): ¿pantalla apagada o PC bloqueado? Tiene que estar encendida y desbloqueada");
            }
            for k in 1..=3 {
                if let Err(err) = cycle(&mut ui, &mut rep, out, &format!("{tag}-{k}"), &base, r) {
                    rep.check(&format!("{tag}-{k}"), false, &format!("{err:#}"));
                    break;
                }
            }
            ui.orden("cerrar_juego")?;
            ui.esperar(15, |e| e.juego != "jugando" && e.juego != "abriendo" && e.juego != "cerrando");
            std::thread::sleep(Duration::from_millis(800));
        }
        Ok(())
    })();
    if let Err(e) = res {
        rep.check("prueba", false, &format!("{e:#}"));
    }
    let _ = ui.orden("salir");
    std::thread::sleep(Duration::from_millis(800));
    let _ = child.kill();
    // (y el juego de prueba, si sigue abierto: si no, quien espera a este proceso no acaba)
    let _ = Command::new("taskkill").args(["/F", "/IM", "juego-prueba.exe"]).creation_flags_quiet().status();
    let _ = writeln!(rep.text, "\n**Resultado: {}**", if rep.ok { "TODO BIEN" } else { "HAY FALLOS" });
    std::fs::write(out.join("informe.md"), &rep.text)?;
    println!("{}", rep.text);
    Ok(rep.ok)
}

/// `puente --en-sesion ARGS…`: abre `puente ARGS…` en la sesión del usuario que está delante del PC
/// (con su escritorio) y espera a que acabe; devuelve su código. La CI del portátil es un servicio
/// (SYSTEM, sin escritorio): desde ahí no se ven ventanas y la prueba del overlay no puede hacerse.
pub fn in_user_session(args: &[String]) -> Result<i32> {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
            System::{
                Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
                RemoteDesktop::{WTSGetActiveConsoleSessionId, WTSQueryUserToken},
                Threading::{CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject},
            },
        },
        core::{HSTRING, PWSTR},
    };
    unsafe {
        let session = WTSGetActiveConsoleSessionId();
        let mut tok = HANDLE::default();
        WTSQueryUserToken(session, &mut tok).context("no hay nadie con la sesión iniciada en este PC")?;
        let mut env: *mut std::ffi::c_void = std::ptr::null_mut();
        let _ = CreateEnvironmentBlock(&mut env, Some(tok), false);
        // (el entorno del usuario, más las opciones de prueba PUENTE_* de quien lanza la prueba)
        let mut block: Vec<u16> = Vec::new();
        if !env.is_null() {
            let mut p = env as *const u16;
            loop {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                if n == 0 {
                    break;
                }
                block.extend_from_slice(std::slice::from_raw_parts(p, n + 1));
                p = p.add(n + 1);
            }
        }
        for (k, v) in std::env::vars().filter(|(k, _)| k.starts_with("PUENTE_")) {
            block.extend(format!("{k}={v}").encode_utf16().chain([0]));
        }
        if block.is_empty() {
            block.push(0);
        }
        block.push(0);
        let exe = std::env::current_exe()?;
        let line = std::iter::once(format!("\"{}\"", exe.display())).chain(args.iter().map(|a| format!("\"{a}\""))).collect::<Vec<_>>().join(" ");
        let mut cmd: Vec<u16> = line.encode_utf16().chain([0]).collect();
        let mut desktop: Vec<u16> = "winsta0\\default".encode_utf16().chain([0]).collect();
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(desktop.as_mut_ptr()), ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let dir = exe.parent().map(|d| HSTRING::from(d.as_os_str())).unwrap_or_default();
        let r = CreateProcessAsUserW(Some(tok), &HSTRING::from(exe.as_os_str()), Some(PWSTR(cmd.as_mut_ptr())), None, None, false, CREATE_UNICODE_ENVIRONMENT, Some(block.as_ptr() as *const std::ffi::c_void), &dir, &si, &mut pi);
        if !env.is_null() {
            let _ = DestroyEnvironmentBlock(env);
        }
        let _ = CloseHandle(tok);
        r.context("abrir Puente en la sesión del usuario")?;
        println!("prueba abierta en la sesión {session} del usuario: {line}");
        let _ = CloseHandle(pi.hThread);
        let mut code = 1u32;
        if WaitForSingleObject(pi.hProcess, INFINITE) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(pi.hProcess, &mut code);
        }
        let _ = CloseHandle(pi.hProcess);
        Ok(code as i32)
    }
}

static LOCAL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Estado de la prueba lanzada desde Ajustes › Avanzado («» = no se ha hecho).
pub fn local_state() -> String {
    LOCAL.lock().unwrap().clone()
}

/// Ajustes › Avanzado › «Probar el overlay en este PC»: la prueba en otro proceso; luego el informe
/// va al registro de Puente y las fotos de la primera tanda con fallos a las hojas de capturas
/// (puente-capturas-*.jpg), que se suben con los registros.
pub fn local_start() {
    *LOCAL.lock().unwrap() = "probando… (no toques nada)".into();
    std::thread::spawn(|| {
        let r = (|| -> Result<bool> {
            let dir = crate::update::exe_dir().context("carpeta de Puente")?;
            let tmp = std::env::temp_dir();
            // (el juego en otra carpeta: si estuviera junto a puente.exe, Puente se tomaría por el juego)
            let gdir = tmp.join("puente-prueba-juego");
            std::fs::create_dir_all(&gdir)?;
            let game = gdir.join("juego-prueba.exe");
            std::fs::copy(dir.join("juego-prueba.exe"), &game).context("falta juego-prueba.exe (viene con las actualizaciones)")?;
            let out = tmp.join("puente-prueba-overlay");
            let st = Command::new(std::env::current_exe()?).arg("--prueba-overlay").arg(&out).arg(&game).creation_flags_quiet().status()?;
            let informe = std::fs::read_to_string(out.join("informe.md")).unwrap_or_default();
            for l in informe.lines().filter(|l| !l.trim().is_empty()) {
                tracing::info!("prueba del overlay · {l}");
            }
            // (y lo que dijo el overlay en la prueba: tiempos, recolocaciones…)
            if let Ok(t) = std::fs::read_to_string(dir.join("puente-prueba-overlay.log")) {
                for l in t.lines().filter(|l| l.contains("overlay") && !l.contains("cursor:")).take(80) {
                    tracing::info!("prueba del overlay (Puente) · {}", l.get(11..).unwrap_or(l));
                }
            }
            // fotos: la primera tanda con algún fallo (si no, la primera)
            let mut tag = None;
            for l in informe.lines() {
                if let Some(rest) = l.strip_prefix("- ✘ ") {
                    if let Some(t) = rest.split(" · ").next().filter(|t| t.contains('-')) {
                        tag = Some(t.trim().to_string());
                        break;
                    }
                }
            }
            let tag = tag.unwrap_or_else(|| "ventana-1".into());
            for (src, dst) in [("abrir", "puente-capturas-abrir.jpg"), ("cerrar", "puente-capturas-cerrar.jpg")] {
                if let Ok(img) = image::open(out.join(format!("{tag}-{src}.jpg"))) {
                    let img = if img.width() > 2400 { img.resize(2400, 2400 * img.height() / img.width(), image::imageops::FilterType::Triangle) } else { img };
                    let mut buf = Vec::new();
                    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 80);
                    if enc.encode_image(&img.to_rgb8()).is_ok() {
                        let _ = std::fs::write(dir.join(dst), &buf);
                    }
                }
            }
            tracing::info!("prueba del overlay: fotos de «{tag}» en las hojas de capturas");
            Ok(st.success())
        })();
        *LOCAL.lock().unwrap() = match r {
            Ok(true) => "hecho: todo bien (el informe va con los registros)".into(),
            Ok(false) => "hecho: hay fallos (el informe va con los registros)".into(),
            Err(e) => format!("no se pudo hacer: {e:#}"),
        };
        crate::ui::wake_ui();
    });
}
