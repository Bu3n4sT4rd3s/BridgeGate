//! Vistas previas de Ajustes (diseño zz24, 2026-12-23): enseñan qué cambia con el valor puesto ahora.
//! Todo dibujado en un cuadro de 600×420 algo girado, dentro del marco de la derecha.

use super::form::Row;
use super::*;
use eframe::egui;
use egui::Align2;

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

const DEG: f32 = 1.0;
const D2: Color32 = Color32::from_rgb(0x1F, 0x1F, 0x23);

/// El cuadro: pasa de sus coordenadas (600×420) a la pantalla.
struct Cuadro<'a> {
    p: &'a Painter,
    l: &'a Lienzo,
    x: f32,
    y: f32,
}

impl Cuadro<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        let (s, c) = DEG.to_radians().sin_cos();
        self.l.p(self.x + x * c - y * s, self.y + x * s + y * c)
    }
    fn poly(&self, pts: &[(f32, f32)], fill: Color32, stroke: Option<(f32, Color32)>) {
        let q: Vec<Pos2> = pts.iter().map(|v| self.at(v.0, v.1)).collect();
        if fill.a() > 0 {
            geom::fill(self.p, &q, fill);
        }
        if let Some((w, c)) = stroke {
            geom::line(self.p, &q, true, self.l.stroke(w, c));
        }
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, fill: Color32, stroke: Option<(f32, Color32)>) {
        self.poly(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)], fill, stroke);
    }
    /// Placa inclinada.
    fn placa(&self, x: f32, y: f32, w: f32, h: f32, fill: Color32, stroke: Option<(f32, Color32)>) {
        self.poly(&[(x + 8.0, y), (x + w, y), (x + w - 8.0, y + h), (x, y + h)], fill, stroke);
    }
    fn linea(&self, a: (f32, f32), b: (f32, f32), w: f32, c: Color32) {
        self.p.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], self.l.stroke(w, c));
    }
    /// Texto con su centro vertical en `y`; `max` = ancho que no puede pasar.
    #[allow(clippy::too_many_arguments)]
    fn t(&self, x: f32, y: f32, s: &str, fam: FontFamily, px: f32, c: Color32, al: Align2, max: f32) -> f32 {
        // (lo grande se encoge; lo pequeño ya está en su mínimo y termina en «…»)
        let w0 = galley(self.p, self.l, s, fam.clone(), px, 0.0, c).size().x / self.l.scale;
        let k = if px >= 30.0 { (max * 0.97 / w0.max(1.0)).min(1.0) } else { 1.0 };
        let g = galley_fit(self.p, self.l, s, fam, px * k, 0.0, c, max);
        let w = g.size().x / self.l.scale;
        let cx = match al.x() {
            egui::Align::Min => x + w / 2.0,
            egui::Align::Center => x,
            egui::Align::Max => x - w / 2.0,
        };
        text_rot(self.p, self.at(cx, y), g, DEG, c);
        w
    }
    /// Frase grande de varias líneas, centrada en alto.
    fn frase(&self, s: &str) {
        let g = galley_wrap(self.p, self.l, s, bc(), 46.0, 0.0, B, 530.0, 5);
        let w = g.size().x / self.l.scale;
        text_rot(self.p, self.at(34.0 + w / 2.0, 210.0), g, DEG, B);
    }
    fn boton(&self, x: f32, y: f32, w: f32, s: &str, lleno: bool) {
        let (f, c) = if lleno { (N, B) } else { (Color32::TRANSPARENT, N) };
        self.placa(x, y, w, 44.0, f, Some((3.0, N)));
        self.t(x + w / 2.0, y + 22.0, s, bc(), 25.0, c, Align2::CENTER_CENTER, w - 16.0);
    }
    /// Un juego inventado: montañas, sol y un muñeco.
    fn escena(&self, x: f32, y: f32, w: f32, h: f32, marco: f32) {
        let (kx, ky) = (w / 320.0, h / 180.0);
        let m = |v: &[(f32, f32)]| -> Vec<(f32, f32)> { v.iter().map(|p| (x + p.0 * kx, y + p.1 * ky)).collect() };
        self.rect(x, y, w, h, Color32::from_rgb(0x26, 0x26, 0x2A), None);
        self.p.circle_filled(self.at(x + 250.0 * kx, y + 42.0 * ky), self.l.s(22.0 * kx), G5);
        self.poly(&m(&[(0.0, 130.0), (70.0, 60.0), (130.0, 118.0), (190.0, 52.0), (262.0, 126.0), (320.0, 84.0), (320.0, 180.0), (0.0, 180.0)]), Color32::from_rgb(0x43, 0x43, 0x49), None);
        let mut suelo: Vec<(f32, f32)> = (0..=24).map(|i| i as f32 / 24.0).map(|k| (k * 320.0, 137.0 - 13.0 * (k * std::f32::consts::TAU + 0.5).sin())).collect();
        suelo.extend([(320.0, 180.0), (0.0, 180.0)]);
        self.poly(&m(&suelo), Color32::from_rgb(0x7D, 0x7D, 0x84), None);
        let q = |a: f32, b: f32| (x + a * kx, y + b * ky);
        for (a, b) in [((120.0, 104.0), (120.0, 120.0)), ((120.0, 120.0), (112.0, 134.0)), ((120.0, 120.0), (128.0, 134.0))] {
            self.linea(q(a.0, a.1), q(b.0, b.1), 6.0 * kx, B);
        }
        self.p.circle_filled(self.at(q(120.0, 92.0).0, q(120.0, 92.0).1), self.l.s(8.0 * kx), B);
        self.rect(x, y, w, h, Color32::TRANSPARENT, Some((marco, B)));
    }
    fn monitor(&self, x: f32, juego: bool) {
        let (y, w, h) = (110.0, 250.0, 150.0);
        if juego {
            self.escena(x, y, w, h, 5.0);
        } else {
            self.rect(x, y, w, h, NEGRO, Some((5.0, B)));
        }
        self.linea((x + w / 2.0, y + h), (x + w / 2.0, y + h + 22.0), 5.0, B);
        self.linea((x + w / 2.0 - 34.0, y + h + 24.0), (x + w / 2.0 + 34.0, y + h + 24.0), 5.0, B);
    }
    fn altavoz(&self, x: f32, suena: bool) {
        let c = if suena { B } else { G4 };
        self.poly(&[(x, 170.0), (x + 34.0, 170.0), (x + 80.0, 130.0), (x + 80.0, 260.0), (x + 34.0, 220.0), (x, 220.0)], c, None);
        if suena {
            for (r, dx) in [(34.0, 100.0), (56.0, 118.0)] {
                let pts: Vec<Pos2> = (-8..=8).map(|i| i as f32 / 8.0 * 0.95).map(|a: f32| self.at(x + dx - r * 0.45 + r * 0.8 * a.cos(), 195.0 + r * a.sin())).collect();
                geom::line(self.p, &pts, false, self.l.stroke(9.0, c));
            }
        } else {
            self.linea((x + 106.0, 164.0), (x + 156.0, 226.0), 9.0, c);
            self.linea((x + 156.0, 164.0), (x + 106.0, 226.0), 9.0, c);
        }
    }
    fn pies(&self, a: &str, b: &str) {
        for (x, t, s) in [(149.0, tx("ESTE PC", "THIS PC"), a), (451.0, tx("QUIEN JUEGA", "THE PLAYER"), b)] {
            self.t(x, 324.0, &t, bc(), 30.0, B, Align2::CENTER_CENTER, 280.0);
            self.t(x, 358.0, s, inter(), 20.0, G5, Align2::CENTER_CENTER, 280.0);
        }
    }
    fn barras(&self, pct: usize, pie: &str) {
        for i in 0..20usize {
            let h = 30.0 + i as f32 * 9.0;
            let on = i < pct / 5;
            self.placa(34.0 + i as f32 * 27.0, 300.0 - h, 20.0, h, if on { B } else { Color32::TRANSPARENT }, Some((2.0, if on { B } else { G3 })));
        }
        self.t(34.0, 344.0, pie, bc(), 50.0, if pct > 0 { B } else { G4 }, Align2::LEFT_CENTER, 520.0);
    }
    fn plazas(&self, n: usize, total: usize, por_fila: usize, letra: bool) {
        let w = 544.0 / por_fila as f32;
        let h = if total / por_fila > 1 { 124.0 } else { 150.0 };
        for i in 0..total {
            let (x, y) = (34.0 + (i % por_fila) as f32 * w, 84.0 + (i / por_fila) as f32 * (h + 10.0));
            let on = i < n;
            self.placa(x, y, w - 12.0, h, if on { B } else { Color32::TRANSPARENT }, Some((3.0, if on { B } else { G3 })));
            if letra {
                self.t(x + (w - 12.0) / 2.0, y + h / 2.0, &format!("{}{}", tx("J", "P"), i + 1), bc(), 58.0, if on { N } else { G3 }, Align2::CENTER_CENTER, w - 24.0);
            }
        }
    }
    fn cajas(&self, vs: [(String, String); 3], sel: Option<usize>, nota: &str) {
        for (i, (v, lab)) in vs.iter().enumerate() {
            let x = 30.0 + i as f32 * 184.0;
            self.placa(x, 110.0, 172.0, 150.0, D2, Some((3.0, if sel == Some(i) { B } else { G3 })));
            self.t(x + 86.0, 176.0, v, bc(), 58.0, B, Align2::CENTER_CENTER, 140.0);
            self.t(x + 84.0, 234.0, lab, mono(), 15.0, G5, Align2::CENTER_CENTER, 150.0);
        }
        self.t(34.0, 312.0, nota, inter(), 21.0, G5, Align2::LEFT_CENTER, 540.0);
    }
    fn medidores(&self, k: crate::calidad::Kind) {
        use crate::calidad::Kind;
        // (los mismos valores que la ficha del juego)
        let v = match k {
            Kind::Competitive => [95u8, 55, 95],
            Kind::Calm => [45, 95, 45],
            _ => [70, 70, 70],
        };
        for (i, (lab, v)) in [("FPS".to_string(), v[0]), (tx("NITIDEZ", "SHARPNESS"), v[1]), (tx("RESPUESTA", "RESPONSE"), v[2])].iter().enumerate() {
            let y = 100.0 + i as f32 * 92.0;
            self.t(34.0, y, lab, bc(), 30.0, B, Align2::LEFT_CENTER, 300.0);
            self.placa(34.0, y + 24.0, 530.0, 20.0, D2, None);
            self.placa(34.0, y + 24.0, 530.0 * *v as f32 / 100.0, 20.0, B, None);
        }
    }
    fn aviso(&self, titulo: &str, sub: &str, botones: &[String]) {
        self.rect(20.0, 40.0, 560.0, 340.0, Color32::from_rgb(0x0F, 0x0F, 0x11), Some((3.0, G3)));
        self.t(44.0, 78.0, &tx("TU ESCRITORIO", "YOUR DESKTOP"), mono(), 16.0, G5, Align2::LEFT_CENTER, 400.0);
        if titulo.is_empty() {
            return;
        }
        self.placa(150.0, 150.0, 410.0, 196.0, B, None);
        self.t(182.0, 180.0, "BRIDGE;GATE", bc(), 20.0, G3, Align2::LEFT_CENTER, 340.0);
        self.t(182.0, 214.0, titulo, bc(), 36.0, N, Align2::LEFT_CENTER, 350.0);
        self.t(182.0, 250.0, sub, inter(), 20.0, G3, Align2::LEFT_CENTER, 350.0);
        let mut x = 178.0;
        for (i, b) in botones.iter().enumerate() {
            self.boton(x, 284.0, 158.0, b, i == 0);
            x += 170.0;
        }
    }
}

/// Valor de una fila por su clave: (posición elegida, texto).
fn valor(rows: &[Row], keys: &[String], k: &str) -> Option<(usize, String)> {
    let i = keys.iter().position(|x| x == k)?;
    Some(match &rows[i] {
        Row::Chips { opts, cur, .. } => (*cur, opts.get(*cur).cloned().unwrap_or_default()),
        Row::Switch { on, .. } => (*on as usize, String::new()),
        Row::Text { value, .. } => (0, value.clone()),
        Row::Button { label, .. } => (0, label.clone()),
        // (la Vita y el móvil: resolución fija, «1280×720 · H.264» → 720)
        Row::Info { value, .. } => (0, value.split(['×', ' ']).nth(1).unwrap_or(value).to_string()),
        _ => return None,
    })
}

/// ¿Este ajuste tiene vista previa? (si no, el marco enseña la ayuda en grande)
pub fn tiene(k: &str) -> bool {
    k.starts_with("nt:") || k.starts_with("sc:") || k.starts_with("gq:")
        || ["colores", "theme", "lang", "sfx_vol", "sfx_ui", "sfx", "sfx_nav", "sfx_hover", "sfx_not", "countdown", "cd_end", "q_mode", "q_res", "q_fps", "q_mbps", "auto_q", "battery", "sv_res", "sv_fps", "sv_mbps", "stats", "chat", "role", "label", "privacy", "mute", "rr_max", "rr_spec", "rr_appr", "rr_own", "rr_launch", "rr_inv", "wk_on", "wk_fr"].contains(&k)
}

/// Dibuja la vista previa del ajuste `k`, con la esquina del cuadro en (x, y) del lienzo.
#[allow(clippy::too_many_arguments)]
pub fn dibuja(p: &Painter, l: &Lienzo, x: f32, y: f32, k: &str, rows: &[Row], keys: &[String], atajo: &str, tema: &str) {
    let c = Cuadro { p, l, x, y };
    let v = |k: &str| valor(rows, keys, k);
    let (cur, val) = v(k).unwrap_or_default();
    let on = cur == 1;
    match k {
        "colores" => {
            // el puesto primero y los dos siguientes, con sus colores de verdad (sin pasar por el tema puesto)
            let puesto = super::tema::full_of(tema);
            let mut ts: Vec<(String, super::tema::Full)> = vec![(super::tema::name_of(tema, en()).to_string(), puesto)];
            ts.extend(super::tema::TEMAS.iter().filter(|t| t.id != tema).take(2).map(|t| (if en() { t.en } else { t.es }.to_string(), super::tema::full_of(t.id))));
            let col = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
            super::tema::mark(p.ctx(), p.layer_id());
            for (i, (_, f)) in ts.iter().enumerate() {
                let x = 30.0 + i as f32 * 184.0;
                let marco = if i == 0 { (7.0, col(puesto[4])) } else { (3.0, G4) };
                c.rect(x, 80.0, 168.0, 214.0, col(f[0]), Some(marco));
                c.placa(x + 14.0, 100.0, 110.0, 26.0, col(f[2]), None);
                for j in 0..4 {
                    let (yy, w) = (142.0 + j as f32 * 34.0, 60.0 - j as f32 * 8.0);
                    c.placa(x + 14.0, yy, 140.0, 24.0, super::tema::map_fill(f, D2), None);
                    c.rect(x + 26.0, yy + 9.0, w, 6.0, col(f[5]), None);
                }
            }
            super::tema::mark(p.ctx(), p.layer_id());
            for (i, (n, _)) in ts.iter().enumerate() {
                c.t(114.0 + i as f32 * 184.0, 328.0, n, bc(), 26.0, if i == 0 { B } else { G5 }, Align2::CENTER_CENTER, 176.0);
            }
        }
        "theme" => {
            let claro = cur == 2;
            let (f, t, li) = if claro { (Color32::from_gray(0xF3), Color32::from_gray(0x22), Color32::from_gray(0xC8)) } else { (Color32::from_gray(0x24), Color32::from_gray(0xE6), Color32::from_gray(0x48)) };
            super::tema::mark(p.ctx(), p.layer_id());
            c.rect(90.0, 66.0, 420.0, 270.0, f, Some((3.0, G4)));
            c.rect(90.0, 66.0, 420.0, 34.0, li, None);
            for i in 0..4 {
                let yy = 126.0 + i as f32 * 50.0;
                c.rect(114.0, yy, 24.0, 24.0, li, None);
                c.rect(152.0, yy + 7.0, 230.0 - i as f32 * 34.0, 10.0, t, None);
            }
            super::tema::mark(p.ctx(), p.layer_id());
            c.t(300.0, 366.0, &if cur == 0 { tx("El que tenga puesto Windows.", "Whichever Windows uses.") } else { tx("Así se ven las pantallas clásicas.", "How the classic screens look.") }, inter(), 21.0, G5, Align2::CENTER_CENTER, 540.0);
        }
        "lang" => {
            for (i, (es, en_)) in [("BIBLIOTECA", "LIBRARY"), ("CONECTAR", "CONNECT"), ("COMPARTIR", "SHARE")].iter().enumerate() {
                let y = 130.0 + i as f32 * 76.0;
                c.t(40.0, y, es, bc(), 54.0, if cur == 0 { B } else { G4 }, Align2::LEFT_CENTER, 270.0);
                c.t(330.0, y, en_, bc(), 54.0, if cur == 1 { B } else { G4 }, Align2::LEFT_CENTER, 240.0);
            }
        }
        "sfx_vol" | "sfx_ui" => c.barras(cur * 20, &val),
        "sfx_nav" => c.barras(100, &val),
        "sfx" | "sfx_hover" | "sfx_not" => c.barras(if on { 100 } else { 0 }, &if on { tx("SUENA", "ON") } else { tx("EN SILENCIO", "SILENT") }),
        "countdown" | "cd_end" => {
            let secs = v("countdown").map(|x| x.1.trim_end_matches(" S").to_string()).unwrap_or_default();
            if secs == "0" {
                return c.frase(&tx("SIN AVISO: CONECTA ENSEGUIDA", "NO NOTICE: CONNECTS RIGHT AWAY"));
            }
            let conecta = v("cd_end").is_none_or(|x| x.0 == 0);
            c.placa(60.0, 80.0, 480.0, 240.0, B, None);
            c.t(100.0, 118.0, &tx("CONECTANDO A", "CONNECTING TO"), bc(), 24.0, G3, Align2::LEFT_CENTER, 300.0);
            c.t(100.0, 164.0, "PC-ESTUDIO", bc(), 52.0, N, Align2::LEFT_CENTER, 300.0);
            c.t(500.0, 150.0, &secs, bc(), 88.0, N, Align2::RIGHT_CENTER, 110.0);
            c.rect(100.0, 208.0, 390.0, 8.0, Color32::from_rgb(0xC9, 0xC8, 0xC4), None);
            c.rect(100.0, 208.0, 240.0, 8.0, N, None);
            c.boton(96.0, 246.0, 180.0, &tx("ACEPTAR", "ACCEPT"), conecta);
            c.boton(292.0, 246.0, 180.0, &tx("CANCELAR", "CANCEL"), !conecta);
            let s = if conecta { tx("Si no tocas nada, se conecta.", "If you do nothing, it connects.") } else { tx("Si no tocas nada, se cancela.", "If you do nothing, it's cancelled.") };
            c.t(64.0, 356.0, &s, inter(), 21.0, G5, Align2::LEFT_CENTER, 500.0);
        }
        "q_mode" | "q_res" | "q_fps" | "q_mbps" | "battery" | "sv_res" | "sv_fps" | "sv_mbps" => {
            let bat = k == "battery" || k.starts_with("sv_");
            let pre = if bat { "sv" } else { "q" };
            let num = |k: &str, corta: &str| v(&format!("{pre}_{k}")).map(|x| x.1.replace(corta, "").replace(&tx("LA MÁXIMA", "HIGHEST"), "MAX")).unwrap_or_else(|| "AUTO".into());
            let labs = [tx("RESOLUCIÓN", "RESOLUTION"), "FPS".into(), tx("MBPS MÁX.", "MAX MBPS")];
            let vs = [(num("res", "-"), labs[0].clone()), (num("fps", " FPS"), labs[1].clone()), (num("mbps", " MBPS"), labs[2].clone())];
            let sel = match k.rsplit('_').next() { Some("res") => Some(0), Some("fps") => Some(1), Some("mbps") => Some(2), _ => None };
            let nota = if bat && k == "battery" && !on { tx("Con batería no cambia nada.", "Nothing changes on battery.") } else if bat { tx("Solo con el portátil desenchufado.", "Only while the laptop is unplugged.") } else if v("q_res").is_none() { tx("Se ajusta sola a tu red.", "Adjusts itself to your network.") } else { tx("Si la red va justa, baja un poco de aquí.", "If the network struggles, it drops a bit.") };
            c.cajas(vs, sel, &nota);
        }
        "auto_q" => {
            if on {
                c.medidores(crate::calidad::Kind::Competitive);
                c.t(34.0, 376.0, &tx("Así queda un juego competitivo.", "A competitive game ends up like this."), inter(), 21.0, G5, Align2::LEFT_CENTER, 540.0);
            } else {
                c.frase(&tx("LA MISMA CALIDAD EN TODOS LOS JUEGOS", "THE SAME QUALITY IN EVERY GAME"));
            }
        }
        "stats" | "chat" | "role" => {
            c.escena(30.0, 50.0, 540.0, 304.0, 4.0);
            if !on {
                return;
            }
            match k {
                "stats" => {
                    c.rect(44.0, 64.0, 236.0, 122.0, N, None);
                    for (i, (a, b)) in [(tx("RETRASO", "DELAY"), "14 MS"), ("FPS".into(), "60"), ("MBPS".into(), "18"), (tx("PÉRDIDA", "LOSS"), "0 %")].iter().enumerate() {
                        let y = 82.0 + i as f32 * 28.0;
                        c.t(58.0, y, a, mono(), 16.0, G5, Align2::LEFT_CENTER, 120.0);
                        c.t(266.0, y, b, mono(), 17.0, B, Align2::RIGHT_CENTER, 90.0);
                    }
                }
                "chat" => {
                    for (i, (a, s)) in [("A", tx("¿otra ronda?", "another round?")), ("K", tx("voy, dadme un minuto", "coming, one minute"))].iter().enumerate() {
                        let y = 254.0 + i as f32 * 52.0;
                        c.p.circle_filled(c.at(66.0, y), l.s(18.0), B);
                        c.t(66.0, y, a, bc(), 20.0, N, Align2::CENTER_CENTER, 30.0);
                        let w = galley(p, l, s, inter(), 19.0, 0.0, B).size().x / l.scale + 28.0;
                        c.rect(94.0, y - 19.0, w, 38.0, N, Some((2.0, B)));
                        c.t(108.0, y, s, inter(), 19.0, B, Align2::LEFT_CENTER, w);
                    }
                }
                _ => {
                    let s = tx("J2 · TIENES EL TECLADO", "P2 · YOU HAVE THE KEYBOARD");
                    let w = galley(p, l, &s, bc(), 25.0, 0.0, N).size().x / l.scale + 40.0;
                    c.placa(46.0, 68.0, w, 42.0, B, None);
                    c.t(66.0, 89.0, &s, bc(), 25.0, N, Align2::LEFT_CENTER, w);
                }
            }
        }
        "label" => {
            c.t(34.0, 84.0, &tx("ASÍ TE VEN AL CONECTAR", "HOW OTHERS SEE IT"), mono(), 16.0, G5, Align2::LEFT_CENTER, 520.0);
            c.placa(30.0, 120.0, 540.0, 150.0, B, None);
            c.t(66.0, 176.0, &val.to_uppercase(), bc(), 64.0, N, Align2::LEFT_CENTER, 420.0);
            c.t(68.0, 236.0, &tx("EN LÍNEA", "ONLINE"), mono(), 18.0, G3, Align2::LEFT_CENTER, 400.0);
            c.p.circle_filled(c.at(526.0, 160.0), l.s(9.0), N);
        }
        "privacy" => {
            c.monitor(24.0, !on);
            c.monitor(326.0, true);
            c.pies(&if on { tx("en negro", "black") } else { tx("se ve el juego", "shows the game") }, &tx("ve el juego", "sees the game"));
        }
        "mute" => {
            c.altavoz(80.0, !on);
            c.altavoz(376.0, true);
            c.pies(&if on { tx("no suena", "no sound") } else { tx("suena", "sound on") }, &tx("lo oye", "hears it"));
        }
        "rr_max" => {
            let n = cur + 1;
            c.plazas(n, 8, 4, true);
            c.t(34.0, 384.0, &match n { 1 => tx("Solo entras tú.", "Just you."), n => tx(&format!("Entran {n}: tú y {} más.", n - 1), &format!("{n} fit: you and {} more.", n - 1)) }, inter(), 22.0, G5, Align2::LEFT_CENTER, 540.0);
        }
        "rr_spec" => {
            let n: usize = val.parse().unwrap_or(0);
            c.plazas(n, 16, 8, false);
            c.t(34.0, 384.0, &match n { 0 => tx("Nadie puede mirar.", "Nobody can watch."), 1 => tx("1 puede mirar sin jugar.", "1 can watch without playing."), n => tx(&format!("{n} pueden mirar sin jugar."), &format!("{n} can watch without playing.")) }, inter(), 22.0, G5, Align2::LEFT_CENTER, 540.0);
        }
        "rr_appr" => c.frase(&match cur { 1 => tx("ENTRAN CUANDO TÚ ACEPTAS", "THEY COME IN WHEN YOU ACCEPT"), 2 => tx("ENTRAN SIN PEDIR PERMISO", "THEY COME IN WITHOUT ASKING"), _ => tx("ENTRAN CUANDO EL ADMIN ACEPTA", "THEY COME IN WHEN THE ADMIN ACCEPTS") }),
        "rr_own" => c.frase(&if on { tx("TUS OTROS PCS ENTRAN DIRECTAMENTE", "YOUR OTHER PCS COME STRAIGHT IN") } else { tx("TUS OTROS PCS TAMBIÉN PIDEN PERMISO", "YOUR OTHER PCS ASK TOO") }),
        "rr_launch" => c.frase(&if on { tx("CUALQUIERA EN LA SALA ABRE Y CAMBIA JUEGOS", "ANYONE IN THE ROOM OPENS AND CHANGES GAMES") } else { tx("SOLO EL ADMIN ABRE Y CAMBIA JUEGOS", "ONLY THE ADMIN OPENS AND CHANGES GAMES") }),
        "rr_inv" => c.frase(&if on { tx("CUALQUIERA EN LA SALA PUEDE INVITAR", "ANYONE IN THE ROOM CAN INVITE") } else { tx("SOLO INVITA EL ADMIN", "ONLY THE ADMIN INVITES") }),
        "wk_on" | "wk_fr" => {
            if k == "wk_on" && !on {
                return c.frase(&tx("APAGADO, NADIE LO PUEDE ENCENDER DESDE FUERA", "WHEN IT'S OFF, NOBODY CAN TURN IT ON REMOTELY"));
            }
            let uno = if k == "wk_fr" && on { tx("Lo pides tú, o un amigo", "You ask for it, or a friend") } else { tx("Lo pides desde otro de tus PCs", "You ask for it from another PC") };
            for (i, s) in [uno, tx("Este PC se enciende", "This PC turns on"), tx("Juegas", "You play"), tx("Se apaga solo al acabar", "It shuts down by itself")].iter().enumerate() {
                let (y, f) = (60.0 + i as f32 * 78.0, i == 1);
                c.placa(34.0, y, 58.0, 58.0, if f { B } else { Color32::TRANSPARENT }, Some((3.0, B)));
                c.t(63.0, y + 29.0, &(i + 1).to_string(), bc(), 40.0, if f { N } else { B }, Align2::CENTER_CENTER, 40.0);
                c.t(116.0, y + 29.0, s, inter(), 26.0, if f { B } else { G5 }, Align2::LEFT_CENTER, 460.0);
            }
        }
        _ if k.starts_with("gq:") => {
            use crate::calidad::Kind;
            c.medidores(match cur { 1 => Kind::Competitive, 2 => Kind::Normal, 3 => Kind::Calm, _ => crate::calidad::classify(&k[3..]) });
        }
        _ if k.starts_with("sc:") => {
            if atajo.is_empty() {
                c.t(300.0, 200.0, &tx("SIN ASIGNAR", "NOT ASSIGNED"), bc(), 64.0, G4, Align2::CENTER_CENTER, 520.0);
                return;
            }
            let ks: Vec<String> = atajo.split('+').map(|s| s.trim().to_uppercase()).collect();
            let ws: Vec<f32> = ks.iter().map(|k| galley(p, l, k, bc(), 44.0, 0.0, N).size().x / l.scale + 46.0).collect();
            let total = ws.iter().sum::<f32>() + 44.0 * (ks.len() as f32 - 1.0);
            let f = (560.0 / total).min(1.0);
            let mut x = 300.0 - total * f / 2.0;
            for (i, (s, w)) in ks.iter().zip(&ws).enumerate() {
                let w = w * f;
                c.rect(x, 150.0, w, 96.0, B, None);
                c.rect(x, 246.0, w, 12.0, G4, None);
                c.t(x + w / 2.0, 198.0, s, bc(), 44.0 * f, N, Align2::CENTER_CENTER, w - 10.0);
                x += w;
                if i + 1 < ks.len() {
                    c.t(x + 22.0 * f, 198.0, "+", bc(), 40.0, G5, Align2::CENTER_CENTER, 40.0);
                    x += 44.0 * f;
                }
            }
        }
        _ if k.starts_with("nt:") => {
            let (a, r) = (tx("ACEPTAR", "ACCEPT"), tx("RECHAZAR", "REJECT"));
            let pc = tx("En PC-Salón", "On PC-Salón");
            let (t, s, b): (String, String, Vec<String>) = match &k[3..] {
                "jugar" => (tx("ANA QUIERE JUGAR", "ANA WANTS TO PLAY"), pc, vec![a, r]),
                "unirse" => (tx("ANA QUIERE UNIRSE", "ANA WANTS TO JOIN"), tx("A tu sala en PC-Salón", "Your room on PC-Salón"), vec![a, r]),
                "invitacion" => (tx("MARC TE INVITA", "MARC INVITES YOU"), tx("A su sala en PC-Marc", "To their room on PC-Marc"), vec![tx("UNIRME", "JOIN")]),
                "amistad" => (tx("PETICIÓN DE AMISTAD", "FRIEND REQUEST"), tx("Pau quiere ser tu amigo", "Pau wants to be your friend"), vec![]),
                "conexion" => (tx("PORTÁTIL CONECTADO", "LAPTOP CONNECTED"), pc, vec![]),
                "archivo" => (tx("ARCHIVO RECIBIDO", "FILE RECEIVED"), "captura.png".into(), vec![tx("ABRIR", "OPEN")]),
                "apagado" => (tx("ESTE PC SE VA A APAGAR", "THIS PC WILL SHUT DOWN"), tx("En menos de 1 minuto", "In under a minute"), vec![tx("CANCELAR", "CANCEL")]),
                "bateria" => (tx("MANDO CON POCA BATERÍA", "CONTROLLER BATTERY LOW"), tx("Mando 1 · 10 %", "Controller 1 · 10 %"), vec![]),
                "steaminput" => (tx("STEAM INPUT ACTIVADO", "STEAM INPUT IS ON"), tx("Puede liar los mandos", "It may mix up controllers"), vec![]),
                "actualizacion" => (tx("SE HA ACTUALIZADO", "UPDATED"), tx("Mira qué ha cambiado", "See what's new"), vec![]),
                _ => (tx("SUBES DE NIVEL", "LEVEL UP"), tx("Nivel 25", "Level 25"), vec![]),
            };
            if on { c.aviso(&t, &s, &b) } else { c.aviso("", "", &[]) }
        }
        _ => {}
    }
}
