//! SOLO VERSIONES DE PRUEBA. Con un juego con el que Windows corta la captura del monitor sin parar,
//! mide en otro proceso varias formas de capturarlo (unos segundos cada una) y lo deja en el registro.
//! Solo guarda huellas y recuentos, nunca imágenes.

use super::capture::monitors;
use anyhow::{Context, Result, bail};
use std::{
    collections::HashMap,
    hash::Hasher,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tracing::{info, warn};
use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{COLORREF, HWND, POINT},
        Graphics::{
            Direct3D11::*,
            Dxgi::{Common::*, *},
            Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint},
        },
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::*,
    },
    core::{Interface, w},
};

static DONE: AtomicBool = AtomicBool::new(false);
const EACH: Duration = Duration::from_secs(6);

/// La medición, vista desde el anfitrión: mientras dura, no captura él.
pub struct Run {
    child: std::process::Child,
    out: std::path::PathBuf,
    t0: Instant,
}

impl Run {
    /// Una sola vez por proceso.
    pub fn start(output: &IDXGIOutput1) -> Option<Self> {
        if DONE.swap(true, Ordering::SeqCst) {
            return None;
        }
        let hwnd = super::library::game_window()?;
        let d = unsafe { output.GetDesc() }.ok()?;
        let name = String::from_utf16_lossy(&d.DeviceName).trim_end_matches('\0').to_string();
        let out = std::env::temp_dir().join(format!("puente-medir-{}.txt", std::process::id()));
        let exe = std::env::current_exe().ok()?;
        info!("medición de captura: empieza (el vídeo se para menos de 1 min)");
        match std::process::Command::new(exe).arg("--medir-captura").arg(name).arg((hwnd.0 as isize).to_string()).arg(&out).spawn() {
            Ok(child) => Some(Self { child, out, t0: Instant::now() }),
            Err(e) => {
                warn!("medición de captura: no arranca: {e}");
                None
            }
        }
    }

    pub fn done(&mut self) -> bool {
        if matches!(self.child.try_wait(), Ok(None)) {
            if self.t0.elapsed() < Duration::from_secs(75) {
                return false;
            }
            warn!("medición de captura: tarda demasiado, se corta");
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        for l in std::fs::read_to_string(&self.out).unwrap_or_default().lines() {
            info!("medición de captura: {l}");
        }
        let _ = std::fs::remove_file(&self.out);
        info!("medición de captura: acaba ({} s)", self.t0.elapsed().as_secs());
        true
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            warn!("medición de captura: se corta antes de acabar ({} s)", self.t0.elapsed().as_secs());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

const GRID: u32 = 12;
const PATCH: u32 = 16;

/// Huella de cada uno de los GRID x GRID cuadraditos repartidos por la imagen.
struct Prints {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    /// Varias, para leerlas unas imágenes después: leer al momento retiene la imagen de Windows y
    /// cambia lo que se mide.
    ring: [ID3D11Texture2D; RING],
    queue: std::cell::RefCell<std::collections::VecDeque<(usize, usize, Instant)>>,
    next: std::cell::Cell<usize>,
}

const RING: usize = 6;

impl Prints {
    fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext) -> Result<Self> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: GRID * PATCH,
            Height: GRID * PATCH,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut ring = Vec::new();
        for _ in 0..RING {
            let mut t = None;
            unsafe { device.CreateTexture2D(&desc, None, Some(&mut t))? };
            ring.push(t.context("textura")?);
        }
        let ring = ring.try_into().map_err(|_| anyhow::anyhow!("texturas"))?;
        Ok(Self { device: device.clone(), ctx: ctx.clone(), ring, queue: Default::default(), next: Default::default() })
    }

    /// Apunta los trocitos de esta imagen (hay que sacar con `pop` si están todas ocupadas).
    fn push(&self, src: &ID3D11Texture2D, nth: usize) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { src.GetDesc(&mut d) };
        if d.Width < GRID * PATCH || d.Height < GRID * PATCH || d.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            bail!("imagen {}x{} de formato {}", d.Width, d.Height, d.Format.0);
        }
        for gy in 0..GRID {
            for gx in 0..GRID {
                let (x, y) = ((d.Width - PATCH) * gx / (GRID - 1), (d.Height - PATCH) * gy / (GRID - 1));
                let b = D3D11_BOX { left: x, top: y, front: 0, right: x + PATCH, bottom: y + PATCH, back: 1 };
                unsafe { self.ctx.CopySubresourceRegion(&self.ring[self.next.get()], 0, gx * PATCH, gy * PATCH, 0, src, 0, Some(&b)) };
            }
        }
        self.queue.borrow_mut().push_back((self.next.get(), nth, Instant::now()));
        self.next.set((self.next.get() + 1) % RING);
        Ok(())
    }

    /// La más antigua apuntada, si ya hay bastantes por detrás (o `all`).
    fn pop(&self, all: bool) -> Result<Option<(Vec<u64>, usize, Instant)>> {
        let mut q = self.queue.borrow_mut();
        if q.is_empty() || (!all && q.len() < RING - 1) {
            return Ok(None);
        }
        let Some((i, nth, at)) = q.pop_front() else { return Ok(None) };
        let tex = &self.ring[i];
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe { self.ctx.Map(tex, 0, D3D11_MAP_READ, 0, Some(&mut m))? };
        let p = PATCH as usize;
        let mut out = Vec::with_capacity((GRID * GRID) as usize);
        for gy in 0..GRID as usize {
            for gx in 0..GRID as usize {
                let mut h = std::collections::hash_map::DefaultHasher::new();
                for y in 0..p {
                    // (sin el canal alfa: cambia según quién entregue la imagen)
                    let row = unsafe { std::slice::from_raw_parts((m.pData as *const u8).add((gy * p + y) * m.RowPitch as usize + gx * p * 4), p * 4) };
                    for px in row.chunks_exact(4) {
                        h.write(&px[..3]);
                    }
                }
                out.push(h.finish());
            }
        }
        unsafe { self.ctx.Unmap(tex, 0) };
        Ok(Some((out, nth, at)))
    }
}

#[derive(Default)]
struct Stats {
    frames: u32,
    losses: u32,
    errors: u32,
    note: String,
    /// Huella entera → veces.
    whole: HashMap<u64, u32>,
    /// Iguales que la ventana quieta (lo que Windows compone) en casi todo.
    composed: u32,
    /// Por orden desde que se abrió la captura: (imágenes, de ellas compuestas).
    order: [(u32, u32); 4],
    /// Hueco más largo entre imágenes del juego.
    last_game: Option<Instant>,
    gap: Duration,
    game: HashMap<u64, u32>,
}

impl Stats {
    fn add(&mut self, p: &[u64], reference: Option<&Vec<u64>>, nth: usize, now: Instant) {
        self.frames += 1;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        p.iter().for_each(|v| h.write_u64(*v));
        let w = h.finish();
        *self.whole.entry(w).or_default() += 1;
        let same = reference.is_some_and(|r| r.iter().zip(p).filter(|(a, b)| a == b).count() * 10 >= p.len() * 7);
        let o = &mut self.order[nth.min(3)];
        o.0 += 1;
        if same {
            self.composed += 1;
            o.1 += 1;
        } else {
            *self.game.entry(w).or_default() += 1;
            if let Some(t) = self.last_game {
                self.gap = self.gap.max(now - t);
            }
            self.last_game = Some(now);
        }
    }

    fn drain(&mut self, pr: &Prints, reference: Option<&Vec<u64>>, all: bool) -> Option<Vec<u64>> {
        let mut last = None;
        loop {
            match pr.pop(all) {
                Ok(Some((p, nth, at))) => {
                    self.add(&p, reference, nth, at);
                    last = Some(p);
                }
                Ok(None) => return last,
                Err(e) => {
                    self.errors += 1;
                    self.note = format!("{e:#}");
                }
            }
        }
    }

    fn line(&self, name: &str) -> String {
        let s = EACH.as_secs_f32();
        let top = self.whole.values().max().copied().unwrap_or(0);
        let order: Vec<String> = self.order.iter().map(|(n, c)| format!("{c}/{n}")).collect();
        format!(
            "{name}: {:.0} img/s · {:.0} cortes/s · compuestas {} de {} · del juego distintas {:.0}/s, hueco máx {} ms · la más repetida {top} · compuestas según orden al abrir {} · errores {}{}",
            self.frames as f32 / s,
            self.losses as f32 / s,
            self.composed,
            self.frames,
            self.game.len() as f32 / s,
            self.gap.as_millis(),
            order.join(" "),
            self.errors,
            if self.note.is_empty() { String::new() } else { format!(" · {}", self.note) }
        )
    }
}

fn pump() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&m);
        }
    }
}

/// Duplicación del monitor; `wait`: cuánto se espera para reabrir tras un corte.
fn duplicate(output: &IDXGIOutput1, pr: &Prints, reference: Option<&Vec<u64>>, wait: Duration) -> Stats {
    let mut st = Stats::default();
    let t0 = Instant::now();
    let mut dup: Option<IDXGIOutputDuplication> = None;
    let mut nth = 0;
    while t0.elapsed() < EACH {
        pump();
        let Some(d) = &dup else {
            let r = unsafe { output.cast::<IDXGIOutput5>().and_then(|o| o.DuplicateOutput1(&pr.device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM])) };
            match r {
                Ok(d) => (dup, nth) = (Some(d), 0),
                Err(e) => {
                    st.errors += 1;
                    st.note = format!("{:#010x}", e.code().0);
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            continue;
        };
        let mut i = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        match unsafe { d.AcquireNextFrame(20, &mut i, &mut res) } {
            Ok(()) => {
                if i.LastPresentTime != 0
                    && let Some(t) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok())
                {
                    match pr.push(&t, nth) {
                        Ok(()) => nth += 1,
                        Err(e) => {
                            st.errors += 1;
                            st.note = format!("{e:#}");
                        }
                    }
                }
                unsafe {
                    let _ = d.ReleaseFrame();
                }
                st.drain(pr, reference, false);
            }
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
            Err(_) => {
                st.losses += 1;
                dup = None;
                std::thread::sleep(wait);
            }
        }
    }
    drop(dup);
    st.drain(pr, reference, true);
    st
}

/// Windows.Graphics.Capture de la ventana o del monitor. Devuelve también la última huella.
fn wgc(what: Result<HWND, HMONITOR>, pr: &Prints, reference: Option<&Vec<u64>>) -> Result<(Stats, Option<Vec<u64>>)> {
    let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = match what {
        Ok(h) => unsafe { interop.CreateForWindow(h) },
        Err(m) => unsafe { interop.CreateForMonitor(m) },
    }?;
    let dxgi: IDXGIDevice = pr.device.cast()?;
    let d3d: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }?.cast()?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, item.Size()?)?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let _ = session.SetIsBorderRequired(false);
    session.StartCapture()?;
    let (mut st, mut last) = (Stats::default(), None);
    let t0 = Instant::now();
    while t0.elapsed() < EACH {
        pump();
        let Ok(f) = pool.TryGetNextFrame() else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        let a: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
        let t: ID3D11Texture2D = unsafe { a.GetInterface()? };
        if let Err(e) = pr.push(&t, 0) {
            st.errors += 1;
            st.note = format!("{e:#}");
        }
        let _ = f.Close();
        last = st.drain(pr, reference, false).or(last);
    }
    last = st.drain(pr, reference, true).or(last);
    let _ = session.Close();
    let _ = pool.Close();
    Ok((st, last))
}

/// Ventana casi transparente encima de todo, por si obliga a Windows a componer.
fn veil(r: windows::Win32::Foundation::RECT) -> Result<HWND> {
    unsafe {
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
            w!("Static"),
            w!(""),
            WS_POPUP,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            None,
            None,
            None,
            None,
        )?;
        SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA)?;
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        pump();
        Ok(h)
    }
}

pub fn child(args: &[String]) -> bool {
    let [name, hwnd, out] = args else { return false };
    let mut lines = Vec::new();
    let r = measure(name, hwnd, &mut lines, out);
    if let Err(e) = &r {
        lines.push(format!("no se ha podido: {e:#}"));
    }
    std::fs::write(out, lines.join("\n")).is_ok() && r.is_ok()
}

fn measure(name: &str, hwnd: &str, lines: &mut Vec<String>, out: &str) -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let hwnd = HWND(hwnd.parse::<isize>()? as *mut _);
    let mon = monitors()?.into_iter().find(|m| m.name.eq_ignore_ascii_case(name)).context("monitor")?;
    let (device, ctx) = super::create_device(Some(&mon.adapter))?;
    let pr = Prints::new(&device, &ctx)?;
    let hmon = unsafe { MonitorFromPoint(POINT { x: mon.desktop.left + 1, y: mon.desktop.top + 1 }, MONITOR_DEFAULTTONEAREST) };
    // (se va guardando, por si el proceso se corta a mitad)
    let mut say = |l: String| {
        lines.push(l);
        let _ = std::fs::write(out, lines.join("\n"));
    };
    let mut reference = None;
    match wgc(Ok(hwnd), &pr, None) {
        Ok((s, last)) => {
            say(s.line("1 ventana (WGC)"));
            reference = last;
        }
        Err(e) => say(format!("1 ventana (WGC): {e:#}")),
    }
    let rf = reference.as_ref();
    say(duplicate(&mon.output, &pr, rf, Duration::ZERO).line("2 monitor (duplicación)"));
    say(duplicate(&mon.output, &pr, rf, Duration::from_millis(10)).line("3 monitor, reabrir a los 10 ms"));
    say(duplicate(&mon.output, &pr, rf, Duration::from_millis(33)).line("4 monitor, reabrir a los 33 ms"));
    match wgc(Err(hmon), &pr, rf) {
        Ok((s, _)) => say(s.line("5 monitor (WGC)")),
        Err(e) => say(format!("5 monitor (WGC): {e:#}")),
    }
    let v = veil(mon.desktop)?;
    say(duplicate(&mon.output, &pr, rf, Duration::ZERO).line("6 monitor (duplicación) con velo"));
    match wgc(Err(hmon), &pr, rf) {
        Ok((s, _)) => say(s.line("7 monitor (WGC) con velo")),
        Err(e) => say(format!("7 monitor (WGC) con velo: {e:#}")),
    }
    unsafe {
        let _ = DestroyWindow(v);
    }
    Ok(())
}
