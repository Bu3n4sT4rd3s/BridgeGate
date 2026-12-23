//! Portapapeles de Windows (solo texto) y datos de red de este PC (MAC para Wake-on-LAN).

use windows::Win32::{
    Foundation::{HANDLE, HGLOBAL},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
};

const CF_UNICODETEXT: u32 = 13;

/// Cambia cada vez que algo se copia (para no leer el portapapeles sin necesidad).
pub fn seq() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

fn open() -> bool {
    // (otro programa puede tenerlo abierto un instante)
    for _ in 0..10 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

pub fn get_text() -> Option<String> {
    read().ok().flatten()
}

/// Texto copiado (None = hay otra cosa, p. ej. una imagen). Err = otro programa lo tiene ocupado.
pub fn read() -> Result<Option<String>, ()> {
    if !open() {
        return Err(());
    }
    let r = unsafe {
        GetClipboardData(CF_UNICODETEXT).ok().and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0usize;
            while *p.add(n) != 0 && n < 1_000_000 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        })
    };
    unsafe {
        let _ = CloseClipboard();
    }
    Ok(r)
}

/// false = no se ha podido (otro programa lo tiene ocupado).
pub fn set_text(text: &str) -> bool {
    if !open() {
        return false;
    }
    let mut ok = false;
    unsafe {
        let _ = EmptyClipboard();
        let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                ok = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0))).is_ok();
            }
        }
        let _ = CloseClipboard();
    }
    ok
}

/// MACs de las tarjetas de red conectadas (getmac).
pub fn macs() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let Ok(o) = std::process::Command::new("getmac").args(["/v", "/fo", "csv", "/nh"]).creation_flags(0x0800_0000).output() else { return vec![] };
    let text = String::from_utf8_lossy(&o.stdout);
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split("\",\"").map(|f| f.trim_matches('"')).collect();
        if fields.len() < 4 || !fields[3].contains("\\Device\\") {
            continue; // desconectada
        }
        let mac = fields[2];
        if crate::library::magic_packet(mac).is_some() && !out.iter().any(|m: &String| m == mac) {
            out.push(mac.to_string());
        }
    }
    out
}
