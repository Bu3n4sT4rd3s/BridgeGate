//! Medallas y emblemas de rango (de `diseno/menu/p5/lib/medallas.js`). La forma, el relleno por
//! nivel y los rombos se dibujan aquí; los iconos y los emblemas salen de `assets/p5/medallas.png`
//! (iconos blancos de 128 px que se tiñen; emblemas de 256 px en versión oscura y clara; la imagen está al doble de resolución y las coordenadas siguen en la escala 1024×2304).

use super::*;
use eframe::egui;

/// Orden de los iconos en el atlas (8 por fila).
const ICONS: &[&str] = &[
    "primer_puente", "kilometros", "madrugador", "noctambulo", "encendido", "multiplataforma", "teclado", "director", "fotografo", "mensajero", "explorador",
    "anfitrion", "invitado", "cooperativo", "sala_llena", "embajador",
    "coleccionista", "veterano", "monotematico", "variado", "retro", "maraton", "cazador", "rareza", "perfeccionista", "hardcore", "multitienda",
    "racha", "semana_completa", "aniversario", "fundador", "probador",
    "g_shooter", "g_moba", "g_lucha", "g_carreras", "g_souls", "g_estrategia", "g_mmo", "g_supervivencia", "g_deportes", "g_terror",
    "dos_puntos_tres",
];

/// Familias: (clave, nombre ES, nombre EN, forma ES, forma EN).
pub const FAMILIES: [(&str, &str, &str, &str, &str); 6] = [
    ("bg", "BRIDGE;GATE", "BRIDGE;GATE", "ROMBO", "DIAMOND"),
    ("so", "SOCIAL", "SOCIAL", "HEXÁGONO", "HEXAGON"),
    ("ju", "JUEGO", "GAMES", "CÍRCULO", "CIRCLE"),
    ("co", "CONSTANCIA", "CONSISTENCY", "ESTRELLA", "STAR"),
    ("ge", "GÉNERO", "GENRE", "ESCUDO", "SHIELD"),
    ("sa", "SAGA · SECRETAS", "SERIES · SECRET", "CARTA", "CARD"),
];

/// Familia (0-5) de una medalla por su id.
pub fn family(id: &str) -> usize {
    if id == "dos_puntos_tres" {
        return 0;
    }
    if id.starts_with("g_") {
        return 4;
    }
    if id.starts_with("s_") {
        return 5;
    }
    match ICONS.iter().position(|x| *x == id) {
        Some(i) if i < 11 => 0,
        Some(i) if i < 16 => 1,
        Some(i) if i < 27 => 2,
        _ => 3,
    }
}

/// Sagas en el orden de `assets/p5/sagas.png` (símbolos propios de diseño, 8 por fila, 128 px).
const SAGAS: &[&str] = &["FIFA / EA FC", "Persona", "Shin Megami Tensei", "Final Fantasy", "Call of Duty", "Assassin's Creed", "Resident Evil", "GTA", "The Elder Scrolls", "Fallout", "Battlefield", "Far Cry", "Yakuza", "FromSoftware", "Kingdom Hearts", "Metal Gear", "Tomb Raider", "Batman Arkham", "Dragon Ball", "Need for Speed", "Total War", "Civilization", "Monster Hunter", "Tales of", "Mass Effect", "Borderlands", "Hitman", "Sonic", "Star Wars", "LEGO", "Los Sims", "Diablo", "Trails / Kiseki", "Dragon Quest", "Silent Hill", "Devil May Cry", "Halo", "Pokémon", "Zelda", "Mario", "Metroid", "Crash", "Spyro"];

/// Índice del símbolo de una saga por su nombre (sin distinguir mayúsculas ni acentos básicos).
fn saga_index(name: &str) -> Option<usize> {
    let norm = |s: &str| s.to_lowercase().replace(['é', 'è'], "e").replace(['á'], "a").replace(['í'], "i").replace(['ó'], "o").replace(['ú'], "u");
    let n = norm(name);
    // (nombres del servidor que no coinciden con el del dibujo)
    let alias = match n.as_str() {
        "grand theft auto" => Some("GTA"),
        "yakuza / like a dragon" => Some("Yakuza"),
        "the legend of heroes" => Some("Trails / Kiseki"),
        "crash y spyro" => Some("Crash"),
        _ => None,
    };
    if let Some(a) = alias {
        return SAGAS.iter().position(|s| *s == a);
    }
    SAGAS.iter().position(|s| norm(s) == n).or_else(|| SAGAS.iter().position(|s| norm(s).split(" / ").any(|part| part == n || n.contains(part))))
}

pub struct Atlas {
    tex: Option<egui::TextureHandle>,
    sagas: Option<egui::TextureHandle>,
}

impl Atlas {
    pub fn new(ctx: &egui::Context) -> Self {
        let tex = image::load_from_memory(include_bytes!("../../../assets/p5/medallas.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_medallas", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..super::TEX })
        });
        let sagas = image::load_from_memory(include_bytes!("../../../assets/p5/sagas.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_sagas", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..super::TEX })
        });
        Self { tex, sagas }
    }

    /// Símbolo de una saga teñido de `color`; false si no hay dibujo para ese nombre.
    fn saga(&self, p: &Painter, name: &str, r: Rect, color: Color32) -> bool {
        let (Some(t), Some(k)) = (&self.sagas, saga_index(name)) else { return false };
        let uv = Rect::from_min_size(pos2((k % 8) as f32 * 128.0 / 1024.0, (k / 8) as f32 * 128.0 / 768.0), vec2(128.0 / 1024.0, 128.0 / 768.0));
        p.image(t.id(), r, uv, color);
        true
    }

    fn uv(x: f32, y: f32, s: f32) -> Rect {
        Rect::from_min_size(pos2(x / 1024.0, y / 2304.0), vec2(s / 1024.0, s / 2304.0))
    }

    /// Icono de una medalla teñido de `color`, dentro de `r` (cuadrado).
    fn icon(&self, p: &Painter, id: &str, r: Rect, color: Color32) {
        let (Some(t), Some(k)) = (&self.tex, ICONS.iter().position(|x| *x == id)) else { return };
        p.image(t.id(), r, Self::uv((k % 8) as f32 * 128.0, (k / 8) as f32 * 128.0, 128.0), color);
    }

    /// Emblema del rango `rank` (1-9) centrado en `c`, de `size` px de lienzo (el aro mide ~38 %).
    pub fn rank(&self, p: &Painter, l: &Lienzo, c: Pos2, size: f32, rank: usize, light: bool) {
        let Some(t) = &self.tex else { return };
        let i = rank.clamp(1, 9) - 1;
        let uv = Self::uv((i % 4) as f32 * 256.0, 768.0 + (i / 4) as f32 * 512.0 + if light { 256.0 } else { 0.0 }, 256.0);
        let h = l.s(size) / 2.0;
        p.image(t.id(), Rect::from_center_size(c, vec2(h * 2.0, h * 2.0)), uv, Color32::WHITE);
    }

    /// Medalla de rango animada (zz4_perfil): entra en grande girando (0,9 s), luego flota, le cruza
    /// un brillo cada 3,2 s y detrás gira una corona de rayos finos. `age` = segundos desde que
    /// apareció; pide repintar (es animación continua).
    #[allow(clippy::too_many_arguments)]
    pub fn rank_anim(&self, p: &Painter, l: &Lienzo, c: Pos2, size: f32, rank: usize, light: bool, age: f32) {
        let Some(t) = &self.tex else { return };
        let now = p.ctx().input(|i| i.time) as f32;
        p.ctx().request_repaint();
        let rm = reduce_motion();
        // entrada: escala 2,2 → 0,9 → 1 y giro −25° → 6° → 0
        let e = if rm { 1.0 } else { (age / 0.9).clamp(0.0, 1.0) };
        if age < 0.0 {
            return;
        }
        let (sc, rot) = if e < 0.6 {
            let k = ease(e / 0.6);
            (2.2 + (0.9 - 2.2) * k, -25.0 + 31.0 * k)
        } else {
            let k = ease((e - 0.6) / 0.4);
            (0.9 + 0.1 * k, 6.0 - 6.0 * k)
        };
        let alpha = (e * 3.0).min(1.0);
        // flotar: −6 px y −3° en 4 s
        let fl = if rm || e < 1.0 { 0.0 } else { ((now % 4.0) / 4.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5 };
        let c = c + vec2(0.0, -l.s(6.0) * fl * size / 190.0);
        let rot = rot - 3.0 * fl;
        let r = l.s(size) / 2.0 * sc;
        // rayos detrás (blanco 8 %), una vuelta cada 18 s
        let ra = if rm { 0.0 } else { now / 18.0 * std::f32::consts::TAU };
        for k in 0..24 {
            let a = ra + k as f32 / 24.0 * std::f32::consts::TAU;
            let d = vec2(a.cos(), a.sin());
            let n = vec2(-d.y, d.x) * r * 0.035;
            p.add(egui::Shape::convex_polygon(vec![c + d * r * 0.55 + n, c + d * r * 1.25, c + d * r * 0.55 - n], Color32::from_white_alpha((20.0 * alpha) as u8), egui::Stroke::NONE));
        }
        // la medalla, girada (malla con la textura)
        let i = rank.clamp(1, 9) - 1;
        let uv = Self::uv((i % 4) as f32 * 256.0, 768.0 + (i / 4) as f32 * 512.0 + if light { 256.0 } else { 0.0 }, 256.0);
        let rt = egui::emath::Rot2::from_angle(rot.to_radians());
        let col = Color32::from_white_alpha((255.0 * alpha) as u8);
        let mut mesh = egui::Mesh::with_texture(t.id());
        for (dx, dy, u, v) in [(-1.0, -1.0, uv.min.x, uv.min.y), (1.0, -1.0, uv.max.x, uv.min.y), (1.0, 1.0, uv.max.x, uv.max.y), (-1.0, 1.0, uv.min.x, uv.max.y)] {
            mesh.vertices.push(egui::epaint::Vertex { pos: c + rt * vec2(dx * r, dy * r), uv: pos2(u, v), color: col });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        p.add(egui::Shape::mesh(mesh));
        // brillo: franja diagonal (blanco 40 %) que cruza cada 3,2 s, recortada al círculo
        if !rm && e >= 1.0 {
            let ph = (now % 3.2) / 3.2;
            if ph < 0.35 {
                let center_off = (-1.2 + 2.4 * ph / 0.35) * r * 0.8;
                let dir = vec2(1.0, -1.0).normalized();
                let nrm = vec2(1.0, 1.0).normalized();
                let rc = r * 0.78;
                for k in -4..=4 {
                    let s = center_off + k as f32 * r * 0.03;
                    if s.abs() >= rc {
                        continue;
                    }
                    let half = (rc * rc - s * s).sqrt();
                    let m = c + nrm * s;
                    p.line_segment([m - dir * half, m + dir * half], egui::Stroke::new(r * 0.03, Color32::from_white_alpha(40)));
                }
            }
        }
    }
}

fn star(n: usize, r1: f32, r2: f32) -> Vec<(f32, f32)> {
    (0..n * 2)
        .map(|i| {
            let r = if i % 2 == 1 { r2 } else { r1 };
            let a = (i as f32 * 180.0 / n as f32 - 90.0).to_radians();
            (50.0 + a.cos() * r, 50.0 + a.sin() * r)
        })
        .collect()
}

/// Contorno de la forma de una familia en unidades 0-100.
fn shape(fam: usize) -> Vec<(f32, f32)> {
    match fam {
        0 => vec![(50.0, -4.0), (104.0, 50.0), (50.0, 104.0), (-4.0, 50.0)],
        1 => vec![(50.0, -4.0), (97.0, 23.0), (97.0, 77.0), (50.0, 104.0), (3.0, 77.0), (3.0, 23.0)],
        2 => (0..48).map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            (50.0 + a.cos() * 52.0, 50.0 + a.sin() * 52.0)
        }).collect(),
        3 => star(8, 56.0, 44.0),
        4 => {
            let mut v = vec![(50.0, -4.0), (98.0, 10.0), (98.0, 52.0)];
            let q = |a: (f32, f32), c: (f32, f32), b: (f32, f32), v: &mut Vec<(f32, f32)>| {
                for k in 1..=10 {
                    let t = k as f32 / 10.0;
                    let u = 1.0 - t;
                    v.push((u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1));
                }
            };
            q((98.0, 52.0), (98.0, 88.0), (50.0, 106.0), &mut v);
            q((50.0, 106.0), (2.0, 88.0), (2.0, 52.0), &mut v);
            v.push((2.0, 10.0));
            v
        }
        _ => {
            let (s, c) = (-6f32).to_radians().sin_cos();
            [(8.0, -4.0), (92.0, -4.0), (92.0, 104.0), (8.0, 104.0)].iter().map(|(x, y)| (50.0 + (x - 50.0) * c - (y - 50.0) * s, 50.0 + (x - 50.0) * s + (y - 50.0) * c)).collect()
        }
    }
}

/// Siglas de una saga para la carta («Final Fantasy» → «FF»).
fn initials(name: &str) -> String {
    let w: Vec<&str> = name.split([' ', '/', ':']).filter(|w| !w.is_empty() && w.chars().next().is_some_and(|c| c.is_uppercase() || c.is_ascii_digit())).collect();
    let s: String = if w.len() >= 2 { w.iter().take(3).filter_map(|w| w.chars().next()).collect() } else { name.chars().take(3).collect() };
    s.to_uppercase()
}

/// Una medalla centrada en `c`; `size` es lo que mide la forma (100 unidades) en px de lienzo.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &Painter, l: &Lienzo, atlas: &Atlas, c: Pos2, size: f32, id: &str, name: &str, tier: u8, tiers: u8) {
    draw_t(p, l, atlas, c, size, id, name, tier, tiers, None)
}

/// Como `draw`, con `t` = segundos de animación (al pasar el ratón / ficha). Solo la «:3» la usa.
#[allow(clippy::too_many_arguments)]
pub fn draw_t(p: &Painter, l: &Lienzo, atlas: &Atlas, c: Pos2, size: f32, id: &str, name: &str, tier: u8, tiers: u8, t: Option<f32>) {
    if id == "dos_puntos_tres" && tier > 0 {
        return draw_33(p, l, atlas, c, size, t);
    }
    let fam = family(id);
    let k = l.s(size) / 100.0;
    let at = |x: f32, y: f32| c + vec2((x - 50.0) * k, (y - 50.0) * k);
    let pts: Vec<Pos2> = shape(fam).into_iter().map(|(x, y)| at(x, y)).collect();
    if tier == 0 {
        // bloqueada: contorno discontinuo y «?»
        let n = pts.len();
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let len = (b - a).length();
            let steps = (len / (11.0 * k)).max(1.0) as usize;
            for s in 0..steps {
                let t0 = s as f32 / steps as f32;
                let t1 = t0 + 0.55 / steps as f32;
                p.line_segment([a + (b - a) * t0, a + (b - a) * t1], Stroke::new(3.0 * k, G3));
            }
        }
        p.text(c + vec2(0.0, 2.0 * k), egui::Align2::CENTER_CENTER, "?", l.font(bc(), 48.0 * size / 100.0), G3);
        return;
    }
    let uni = tiers <= 1;
    let tt = if uni { 3 } else { tier.min(3) };
    let fill = [G3, G5, B][tt as usize - 1];
    let ic = if tt == 1 { B } else { N };
    let ring = match tt {
        3 => N,
        2 => B,
        _ => G4,
    };
    let shadow: Vec<Pos2> = pts.iter().map(|q| *q + vec2(7.0 * k, 7.0 * k)).collect();
    geom::fill(p, &shadow, Color32::from_rgb(0x2A, 0x2A, 0x2F));
    geom::fill(p, &pts, fill);
    // media sombra en diagonal (la mitad de abajo a la derecha algo más oscura)
    let shade: Vec<Pos2> = pts.iter().filter(|q| (q.x - c.x) + (q.y - c.y) > 0.0).copied().collect();
    if shade.len() >= 2 {
        let mut v = shade;
        v.sort_by(|a, b| (a.y - c.y).atan2(a.x - c.x).partial_cmp(&(b.y - c.y).atan2(b.x - c.x)).unwrap());
        let cut = |s: f32| c + vec2(s, -s) * 60.0 * k;
        let mut poly = vec![cut(1.0)];
        poly.extend(v);
        poly.push(cut(-1.0));
        let clip = p.with_clip_rect(Rect::from_points(&pts));
        geom::fill(&clip, &poly, Color32::from_black_alpha(46));
    }
    geom::line(p, &pts, true, Stroke::new(4.0 * k, B));
    let inner: Vec<Pos2> = pts.iter().map(|q| c + (*q - c) * 0.84).collect();
    geom::line(p, &inner, true, Stroke::new(2.5 * k, ring));
    if fam == 5 {
        // (símbolo propio de la saga; si no hay, las siglas)
        let r = Rect::from_center_size(c + vec2(0.0, -8.0 * k), vec2(64.0 * k, 64.0 * k));
        if !atlas.saga(p, name, r, ic) {
            p.text(c + vec2(0.0, -4.0 * k), egui::Align2::CENTER_CENTER, initials(name), l.font(bc(), 30.0 * size / 100.0), ic);
        }
    } else {
        let r = Rect::from_center_size(c, vec2(56.0 * k * 1.28, 56.0 * k * 1.28));
        atlas.icon(p, id, r, ic);
    }
    if !uni {
        let y = match fam {
            4 => 93.5,
            5 => 93.5,
            _ => 91.5,
        };
        let col = if tt == 3 { N } else { B };
        for i in 0..3 {
            let cc = at(39.5 + i as f32 * 10.0, y);
            let d = 4.9 * k;
            let q = vec![cc + vec2(0.0, -d), cc + vec2(d, 0.0), cc + vec2(0.0, d), cc + vec2(-d, 0.0)];
            if (i as u8) < tier {
                p.add(Shape::convex_polygon(q, col, Stroke::new(2.0 * k, col)));
            } else {
                p.add(Shape::closed_line(q, Stroke::new(2.0 * k, col)));
            }
        }
    }
}

/// Marco de la «:3» (zz7_marco33.html, C · engranaje invertido): engranaje blanco de 12 dientes,
/// centro negro con estrella de 8 puntas (dos cuadrados) y el icono en blanco; con `t`, el
/// engranaje gira, los cuadrados contragiran, el rombo de abajo parpadea y orbitan 3 rombos.
fn draw_33(p: &Painter, l: &Lienzo, atlas: &Atlas, c: Pos2, size: f32, t: Option<f32>) {
    use std::f32::consts::TAU;
    let k = l.s(size) / 100.0;
    let at = |x: f32, y: f32| c + vec2((x - 50.0) * k, (y - 50.0) * k);
    let tt = t.unwrap_or(0.0);
    let rg = if t.is_some() { tt / 9.0 * TAU } else { 0.0 };
    let rq = if t.is_some() { -tt / 6.0 * TAU } else { 0.0 };
    let polar = |r: f32, a: f32| at(50.0 + r * a.cos(), 50.0 + r * a.sin());
    let gear: Vec<(f32, f32)> = (0..12).flat_map(|i| {
        let a = i as f32 / 12.0 * TAU - TAU / 4.0 + rg;
        let d = |deg: f32| deg.to_radians();
        [(44.0, a - d(11.0)), (53.0, a - d(7.0)), (53.0, a + d(7.0)), (44.0, a + d(11.0))]
    }).collect();
    let pts: Vec<Pos2> = gear.iter().map(|(r, a)| polar(*r, *a)).collect();
    let shadow: Vec<Pos2> = pts.iter().map(|q| *q + vec2(7.0 * k, 7.0 * k)).collect();
    geom::fill(p, &shadow, Color32::from_rgb(0x2A, 0x2A, 0x2F));
    geom::fill(p, &pts, B);
    geom::line(p, &pts, true, Stroke::new(2.5 * k, N));
    p.circle_filled(c, 40.0 * k, B);
    p.circle_filled(c, 36.0 * k, N);
    for off in [-TAU / 4.0, -TAU / 8.0] {
        let sq: Vec<Pos2> = (0..4).map(|i| polar(31.0, off + rq + i as f32 * TAU / 4.0)).collect();
        geom::fill(p, &sq, B);
        geom::line(p, &sq, true, Stroke::new(2.0 * k, N));
    }
    p.circle_filled(c, 25.0 * k, N);
    atlas.icon(p, "dos_puntos_tres", Rect::from_center_size(c, vec2(46.0 * k, 46.0 * k)), B);
    // rombo de abajo (parpadea con animación)
    let on = t.is_none_or(|t| (t * 2.5) as i32 % 2 == 0);
    let rh = |q: Pos2, r: f32| vec![q + vec2(0.0, -r * k), q + vec2(r * k, 0.0), q + vec2(0.0, r * k), q + vec2(-r * k, 0.0)];
    let q = at(50.0, 92.0);
    geom::fill(p, &rh(q, 4.5), N);
    geom::line(p, &rh(q, 4.5), true, Stroke::new(1.5 * k, B));
    if on {
        p.circle_filled(q, 2.0 * k, B);
    }
    if t.is_some() {
        let a0 = tt / 5.0 * TAU;
        for (x, y) in [(50.0, -14.0), (105.0, 82.0), (-5.0, 82.0)] {
            let (dx, dy) = (x - 50.0, y - 50.0);
            let (sa, ca) = a0.sin_cos();
            let q = at(50.0 + dx * ca - dy * sa, 50.0 + dx * sa + dy * ca);
            geom::fill(p, &rh(q, 3.5), B);
        }
        p.ctx().request_repaint();
    }
}
