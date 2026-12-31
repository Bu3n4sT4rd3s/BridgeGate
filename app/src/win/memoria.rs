//! Quién gasta la memoria (solo para medir: no publicar, nombra los programas abiertos).
use windows::{
    Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation},
    Win32::{
        Graphics::{
            Direct3D11::ID3D11Device,
            Dxgi::{DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIDevice},
        },
        System::{
            ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION},
            WindowsProgramming::SYSTEM_PROCESS_INFORMATION,
        },
    },
    core::Interface,
};

const MB: usize = 1 << 20;

pub fn text(device: &ID3D11Device) -> String {
    let mut s = String::new();
    let mut p = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    if unsafe { K32GetPerformanceInfo(&mut p, p.cb) }.as_bool() {
        let m = |n: usize| n * p.PageSize / MB;
        s += &format!("PC (MB): libre {} · reservada {} de {} · núcleo {}+{}", m(p.PhysicalAvailable), m(p.CommitTotal), m(p.CommitLimit), m(p.KernelPaged), m(p.KernelNonpaged));
    }
    if let Ok(a) = device.cast::<IDXGIDevice>().and_then(|d| unsafe { d.GetAdapter() }).and_then(|a| a.cast::<IDXGIAdapter3>()) {
        for (n, g) in [("gráfica", DXGI_MEMORY_SEGMENT_GROUP_LOCAL), ("gráfica en RAM", DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL)] {
            let mut i = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            if unsafe { a.QueryVideoMemoryInfo(0, g, &mut i) }.is_ok() {
                s += &format!(" · mi {n} {} de {}", i.CurrentUsage as usize / MB, i.Budget as usize / MB);
            }
        }
    }
    s + " · privada/en uso: " + &top().unwrap_or_else(|| "?".into())
}

/// Los programas que más memoria tienen reservada.
fn top() -> Option<String> {
    let mut buf = vec![0u64; 1 << 18]; // 2 MB, alineado a 8
    let mut n = 0;
    unsafe { NtQuerySystemInformation(SystemProcessInformation, buf.as_mut_ptr() as *mut _, (buf.len() * 8) as u32, &mut n) }.ok().ok()?;
    let base = buf.as_ptr() as *const u8;
    let (mut at, mut all) = (0usize, Vec::new());
    loop {
        // (Windows rellena el búfer con una lista encadenada de estas estructuras)
        let e = unsafe { &*(base.add(at) as *const SYSTEM_PROCESS_INFORMATION) };
        let name = if e.ImageName.Buffer.is_null() { "Inactivo".into() } else { unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(e.ImageName.Buffer.0, e.ImageName.Length as usize / 2)) } };
        all.push((e.PrivatePageCount / MB, e.WorkingSetSize / MB, e.HandleCount, name));
        if e.NextEntryOffset == 0 {
            break;
        }
        at += e.NextEntryOffset as usize;
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    let own = std::env::current_exe().ok().and_then(|p| Some(p.file_name()?.to_string_lossy().to_lowercase())).unwrap_or_default();
    let keep = |i: usize, n: &str| i < 6 || n.eq_ignore_ascii_case("dwm.exe") || n.to_lowercase() == own;
    Some(all.iter().enumerate().filter(|(i, p)| keep(*i, &p.3)).map(|(_, p)| format!("{} {}/{} ({} asas)", p.3, p.0, p.1, p.2)).collect::<Vec<_>>().join(", "))
}
