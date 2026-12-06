//! Capas encima del vídeo: ventanitas semitransparentes en las esquinas de la ventana del vídeo
//! (0 estadísticas arriba a la izquierda, 1 mi papel arriba a la derecha, 2 chat abajo a la
//! izquierda). No reciben clics ni foco (no estorban al juego).

use std::sync::Mutex;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM},
        Graphics::Gdi::{
            AddFontMemResourceEx, BeginPaint, CLEARTYPE_QUALITY, ClientToScreen, CreateFontW, CreatePen, CreateSolidBrush, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DeleteObject, DrawTextW,
            EndPaint, FillRect, GetDC, GetTextExtentPoint32W, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, PS_NULL, Polygon, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::{PCWSTR, w},
};

struct Hud {
    hwnd: usize,
    text: String,
    color: u32,
}

const EMPTY: Hud = Hud { hwnd: 0, text: String::new(), color: 0x00FFFFFF };
static HUD: Mutex<[Hud; 3]> = Mutex::new([EMPTY, EMPTY, EMPTY]);

/// Esquina de cada capa.
#[derive(Clone, Copy)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
}

/// Color del texto según cómo va: verde, amarillo o rojo (COLORREF = 0x00BBGGRR).
pub fn color_for(latency_ms: f64, loss_pct: f64) -> u32 {
    if latency_ms > 80.0 || loss_pct > 3.0 {
        0x006060F0
    } else if latency_ms > 40.0 || loss_pct > 1.0 {
        0x0040D0F0
    } else {
        0x0078DC5A
    }
}

/// Fuentes del diseño (van dentro del programa): se cargan una vez para GDI.
fn load_fonts() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        for data in [&include_bytes!("../../assets/p5/BarlowCondensed-ExtraBoldItalic.ttf")[..], &include_bytes!("../../assets/p5/ShareTechMono-Regular.ttf")[..]] {
            let mut n = 0u32;
            let _ = AddFontMemResourceEx(data.as_ptr() as *const _, data.len() as u32, None, &mut n);
        }
    });
}

/// Fuente: `bc` = Barlow Condensed ExtraBold Italic; si no, Share Tech Mono.
unsafe fn font(px: i32, bc: bool) -> HFONT {
    unsafe {
        if bc {
            CreateFontW(px, 0, 0, 0, 800, 1, 0, 0, Default::default(), Default::default(), Default::default(), CLEARTYPE_QUALITY, 0, w!("Barlow Condensed"))
        } else {
            CreateFontW(px, 0, 0, 0, 400, 0, 0, 0, Default::default(), Default::default(), Default::default(), CLEARTYPE_QUALITY, 0, w!("Share Tech Mono"))
        }
    }
}

/// Sin emojis (el diseño es monocromo y la fuente no los tiene).
fn clean(t: &str) -> String {
    t.lines()
        .map(|l| l.chars().filter(|c| !matches!(*c as u32, 0x2190..=0x21FF | 0x2300..=0x23FF | 0x2460..=0x27BF | 0x2900..=0x2BFF | 0xFE00..=0xFE0F | 0x1F000..=0x1FFFF)).collect::<String>().trim().to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

const N: u32 = 0x000C0B0B;
const B: u32 = 0x00ECF0F1;
const G3: u32 = 0x00403A3A;
const G5: u32 = 0x00BAB4B4;
const SKEW: f32 = 0.14; // tan 8°
const PAD: i32 = 22;

/// Qué se pinta en cada capa: (antetítulo Mono, texto grande en BC, líneas Mono).
fn layout(slot: usize, text: &str) -> (Option<&'static str>, bool) {
    match slot {
        1 => (Some("PARTIDA"), true),
        _ => (None, false),
    }
}

/// Nivel de la conexión (3 barras llenas = bien) a partir del color de `color_for`.
fn bars(color: u32) -> usize {
    match color {
        0x006060F0 => 1,
        0x0040D0F0 => 2,
        _ => 3,
    }
}

unsafe fn measure(text: &str, slot: usize) -> (i32, i32) {
    unsafe {
        let (kick, big) = layout(slot, text);
        let dc = GetDC(None);
        let f = font(if big { 27 } else { 15 }, big);
        let old = SelectObject(dc, HGDIOBJ(f.0));
        let mut w = 0;
        let mut h = 0;
        for l in text.lines() {
            let wide: Vec<u16> = l.encode_utf16().collect();
            let mut sz = SIZE::default();
            let _ = GetTextExtentPoint32W(dc, &wide, &mut sz);
            w = w.max(sz.cx);
            h += if big { 30 } else { 19 };
        }
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        ReleaseDC(None, dc);
        let extra_w = if slot == 0 { 40 } else { 0 };
        let extra_h = if kick.is_some() { 18 } else { 0 };
        (w + 2 * PAD + extra_w + 24, h + extra_h + 26)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let (slot, text, color) = {
                    let h = HUD.lock().unwrap();
                    h.iter().enumerate().find(|(_, x)| x.hwnd == hwnd.0 as usize).map(|(i, x)| (i, x.text.clone(), x.color)).unwrap_or_default()
                };
                let (kick, big) = layout(slot, &text);
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(hwnd, &mut r);
                // fondo: lo que queda fuera de la placa es el color clave (transparente)
                let key = CreateSolidBrush(COLORREF(0x00FF00FF));
                FillRect(hdc, &r, key);
                let _ = DeleteObject(key.into());
                // placa inclinada −8° con sombra y borde blanco a la izquierda
                let (w, h) = (r.right - 8, r.bottom - 8);
                let sk = (h as f32 * SKEW) as i32;
                let quad = |dx: i32, dy: i32, x0: i32, x1: i32| [POINT { x: x0 + sk + dx, y: dy }, POINT { x: x1 + dx, y: dy }, POINT { x: x1 - sk + dx, y: h + dy }, POINT { x: x0 + dx, y: h + dy }];
                let poly = |pts: [POINT; 4], c: u32| {
                    let br = CreateSolidBrush(COLORREF(c));
                    let pen = CreatePen(PS_NULL, 0, COLORREF(c));
                    let ob = SelectObject(hdc, HGDIOBJ(br.0));
                    let op = SelectObject(hdc, HGDIOBJ(pen.0));
                    let _ = Polygon(hdc, &pts);
                    SelectObject(hdc, ob);
                    SelectObject(hdc, op);
                    let _ = DeleteObject(br.into());
                    let _ = DeleteObject(pen.into());
                };
                poly(quad(7, 7, 0, w), 0x00000000);
                poly(quad(0, 0, 0, w), N);
                poly(quad(0, 0, 0, 6), B);
                SetBkMode(hdc, TRANSPARENT);
                let mut x = PAD + sk / 2;
                let mut y = 12;
                // estadísticas: barras de la conexión
                if slot == 0 {
                    for i in 0..3 {
                        let bh = 8 + i * 6;
                        let c = if (i as usize) < bars(color) { B } else { G3 };
                        let br = CreateSolidBrush(COLORREF(c));
                        let rr = RECT { left: x + i * 8, top: 12 + 20 - bh, right: x + i * 8 + 5, bottom: 32 };
                        FillRect(hdc, &rr, br);
                        let _ = DeleteObject(br.into());
                    }
                    x += 36;
                }
                if let Some(k) = kick {
                    let f = font(13, false);
                    let old = SelectObject(hdc, HGDIOBJ(f.0));
                    SetTextColor(hdc, COLORREF(0x007F7777));
                    let mut wide: Vec<u16> = k.encode_utf16().collect();
                    let mut tr = RECT { left: x, top: y, right: r.right, bottom: y + 16 };
                    DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_NOPREFIX | DT_SINGLELINE);
                    SelectObject(hdc, old);
                    let _ = DeleteObject(f.into());
                    y += 18;
                }
                let f = font(if big { 27 } else { 15 }, big);
                let old = SelectObject(hdc, HGDIOBJ(f.0));
                SetTextColor(hdc, COLORREF(if slot == 0 { G5 } else { B }));
                for l in text.lines() {
                    let mut wide: Vec<u16> = l.encode_utf16().collect();
                    let mut tr = RECT { left: x, top: y, right: r.right - 6, bottom: y + 32 };
                    DrawTextW(hdc, &mut wide, &mut tr, DT_LEFT | DT_NOPREFIX | DT_SINGLELINE);
                    y += if big { 30 } else { 19 };
                }
                SelectObject(hdc, old);
                let _ = DeleteObject(f.into());
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(-1), // HTTRANSPARENT: los clics pasan al vídeo
            WM_MOUSEACTIVATE => LRESULT(3), // MA_NOACTIVATE
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

fn create(owner: HWND) -> Option<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let class = w!("PuenteHud");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc); // (la segunda vez falla porque ya existe: da igual)
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            Some(owner), // ventana dueña: siempre encima del vídeo, y se minimiza con él
            None,
            Some(inst.into()),
            None,
        )
        .ok()?;
        // (rosa = transparente: así la placa puede ir inclinada; el resto, casi opaco)
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0x00FF00FF), 232, LWA_ALPHA | LWA_COLORKEY);
        Some(hwnd)
    }
}

/// Estadísticas (capa 0, arriba a la izquierda). `None` = ocultar.
pub fn update(owner: HWND, text: Option<(String, u32)>) {
    update_at(0, Corner::TopLeft, owner, text);
}

/// Pone o quita una capa. `None` = ocultar.
pub fn update_at(slot: usize, corner: Corner, owner: HWND, text: Option<(String, u32)>) {
    let mut all = HUD.lock().unwrap();
    let slot = slot.min(2);
    let h = &mut all[slot];
    let mut hwnd = HWND(h.hwnd as *mut _);
    let visible_owner = unsafe { IsWindowVisible(owner).as_bool() && !IsIconic(owner).as_bool() };
    let Some((text, color)) = text.filter(|(t, _)| visible_owner && !t.is_empty()) else {
        if h.hwnd != 0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
        return;
    };
    if h.hwnd == 0 || unsafe { !IsWindow(Some(hwnd)).as_bool() } {
        let Some(n) = create(owner) else { return };
        hwnd = n;
        h.hwnd = n.0 as usize;
    }
    load_fonts();
    let text = clean(&text);
    let (width, height) = unsafe { measure(&text, slot) };
    let width = width.min(960);
    let changed = h.text != text || h.color != color;
    h.text = text;
    h.color = color;
    drop(all);
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(owner, &mut rc);
        let (x, y) = match corner {
            Corner::TopLeft => (30, 28),
            Corner::TopRight => (rc.right - width - 34, 30),
            Corner::BottomLeft => (30, rc.bottom - height - 48),
        };
        let mut p = POINT { x, y };
        let _ = ClientToScreen(owner, &mut p);
        let _ = SetWindowPos(hwnd, None, p.x, p.y, width, height, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        if changed {
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
    }
}

/// Pantalla de carga de la ventana del vídeo mientras no llega la primera imagen (el J2 que se
/// une a la sesión del J1): negro con rayas, banda blanca inclinada con el título, barrido que
/// recorre la banda y tres rombos que laten. `t` = segundos desde que se abrió.
pub fn paint_loading(hwnd: HWND, t: f32, sub: &str) {
    use windows::Win32::Graphics::Gdi::{BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DT_CENTER, DeleteDC, SRCCOPY};
    load_fonts();
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let (w, h) = (r.right.max(1), r.bottom.max(1));
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, w, h);
        let old_bmp = SelectObject(mem, HGDIOBJ(bmp.0));
        let poly = |pts: &[POINT], c: u32| {
            let br = CreateSolidBrush(COLORREF(c));
            let pen = CreatePen(PS_NULL, 0, COLORREF(c));
            let ob = SelectObject(mem, HGDIOBJ(br.0));
            let op = SelectObject(mem, HGDIOBJ(pen.0));
            let _ = Polygon(mem, pts);
            SelectObject(mem, ob);
            SelectObject(mem, op);
            let _ = DeleteObject(br.into());
            let _ = DeleteObject(pen.into());
        };
        let fill = |l: i32, tp: i32, rr: i32, b: i32, c: u32| {
            let br = CreateSolidBrush(COLORREF(c));
            FillRect(mem, &RECT { left: l, top: tp, right: rr, bottom: b }, br);
            let _ = DeleteObject(br.into());
        };
        let txt = |s: &str, px: i32, bc: bool, c: u32, rect: RECT, center: bool| {
            let f = font(px, bc);
            let old = SelectObject(mem, HGDIOBJ(f.0));
            SetTextColor(mem, COLORREF(c));
            let mut wide: Vec<u16> = s.encode_utf16().collect();
            let mut rr = rect;
            DrawTextW(mem, &mut wide, &mut rr, (if center { DT_CENTER } else { DT_LEFT }) | DT_NOPREFIX | DT_SINGLELINE);
            SelectObject(mem, old);
            let _ = DeleteObject(f.into());
        };
        let u = (h as f32 / 1080.0).max(0.3);
        let s = |v: f32| (v * u) as i32;
        fill(0, 0, w, h, N);
        SetBkMode(mem, TRANSPARENT);
        // rayas diagonales que se desplazan despacio
        let gap = s(46.0).max(8);
        let off = ((t * 18.0 * u) as i32) % gap;
        let mut x = -h + off;
        while x < w {
            poly(&[POINT { x, y: h }, POINT { x: x + s(14.0).max(2), y: h }, POINT { x: x + h + s(14.0).max(2), y: 0 }, POINT { x: x + h, y: 0 }], 0x00141313);
            x += gap;
        }
        // banda blanca inclinada (entra deslizándose)
        let cy = h / 2 - s(40.0);
        let bh = s(150.0);
        let ent = (t / 0.35).clamp(0.0, 1.0);
        let ent = 1.0 - (1.0 - ent) * (1.0 - ent);
        let dx = ((1.0 - ent) * -(w as f32)) as i32;
        let sk = (bh as f32 * 0.21) as i32;
        let band = |dx2: i32, dy2: i32| [POINT { x: -s(40.0) + dx + dx2, y: cy - bh / 2 + dy2 + sk }, POINT { x: w + s(40.0) + dx + dx2, y: cy - bh / 2 + dy2 - sk }, POINT { x: w + s(40.0) + dx + dx2, y: cy + bh / 2 + dy2 - sk }, POINT { x: -s(40.0) + dx + dx2, y: cy + bh / 2 + dy2 + sk }];
        poly(&band(s(14.0), s(14.0)), G3);
        poly(&band(0, 0), B);
        let title = if crate::ui::en() { "JOINING THE SESSION" } else { "CONECTANDO CON LA SESIÓN" };
        txt(title, s(96.0), true, N, RECT { left: dx, top: cy - s(52.0), right: w + dx, bottom: cy + s(60.0) }, true);
        // barrido negro que recorre la banda
        let p = (t * 0.7).fract();
        let sx = (-0.2 + p * 1.4) * w as f32;
        let sw = s(26.0);
        let sx = sx as i32 + dx;
        poly(&[POINT { x: sx, y: cy + bh / 2 - s(18.0) }, POINT { x: sx + s(160.0), y: cy + bh / 2 - s(18.0) - sk / 4 }, POINT { x: sx + s(160.0), y: cy + bh / 2 - s(18.0) + sw / 3 - sk / 4 }, POINT { x: sx, y: cy + bh / 2 - s(18.0) + sw / 3 }], N);
        // tres rombos que laten en secuencia
        let by = cy + bh / 2 + s(90.0);
        for i in 0..3 {
            let ph = ((t * 2.2 - i as f32 * 0.33).rem_euclid(1.0) * std::f32::consts::TAU).sin().max(0.0);
            let rr = s(10.0 + 8.0 * ph);
            let cx = w / 2 + (i - 1) * s(54.0);
            poly(&[POINT { x: cx, y: by - rr }, POINT { x: cx + rr, y: by }, POINT { x: cx, y: by + rr }, POINT { x: cx - rr, y: by }], if ph > 0.5 { B } else { G5 });
        }
        txt(sub, s(26.0), false, G5, RECT { left: 0, top: by + s(40.0), right: w, bottom: by + s(80.0) }, true);
        // firma arriba a la izquierda
        fill(s(60.0), s(60.0), s(66.0), s(96.0), B);
        txt("BRIDGE;GATE", s(30.0), true, B, RECT { left: s(80.0), top: s(58.0), right: w, bottom: s(100.0) }, false);
        let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(hwnd, &ps);
    }
}
