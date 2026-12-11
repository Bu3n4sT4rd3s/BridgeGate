//! Inicio en el móvil (diseno/spec-android.md §2, prototipo zz19_movil.html?o=h&k=a): lienzo de
//! 2400×1080, menú grande en escalera a la izquierda, diagonal, vista previa a la derecha con
//! ENTRAR, la placa de amigos y los atajos como botones (BUSCAR · CHAT · MICRO). Al tocar una
//! sección se elige y se ve su vista previa; al tocarla otra vez (o ENTRAR), se entra.
//! Submódulo de `p5::inicio` (usa sus letras recortadas, la cinta y los iconos).
use super::*;
use egui::{Align2, Key};

fn tx(es: &str, en: &str) -> String {
    if super::en() { en.to_string() } else { es.to_string() }
}

const W: f32 = 2400.0;
const H: f32 = 1080.0;

/// Lo que piden los atajos del Inicio en el móvil (además de las acciones del Inicio).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Atajo {
    Buscar,
    Chat,
    Micro,
}

thread_local! {
    static ATAJO: std::cell::Cell<Option<Atajo>> = const { std::cell::Cell::new(None) };
}

/// El atajo tocado en el último fotograma (si hubo).
pub fn atajo() -> Option<Atajo> {
    ATAJO.with(|a| a.take())
}

/// Lienzo de 2400×1080 encajado en la pantalla.
fn lienzo(screen: Rect) -> Lienzo {
    let scale = (screen.width() / W).min(screen.height() / H);
    Lienzo { origin: screen.center() - vec2(W, H) * scale / 2.0, scale }
}

/// Las cifras de la derecha de cada opción (juegos, PCs encendidos, compartiendo, amigos en línea, nivel, avisos).
fn cifras(d: &Data) -> [String; 6] {
    let n_games: usize = crate::biblio::todos().values().map(|p| p.games.len()).sum();
    let pcs = crate::account::my_pcs().iter().filter(|p| p.online).count();
    let info = crate::account::info().unwrap_or_default();
    let amigos = info.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).count();
    let nivel = crate::xp::get("").and_then(|x| x["level"].as_u64()).unwrap_or(0);
    [n_games, pcs, 0, amigos, nivel as usize, d.notices].map(|n| format!("{n:02}"))
}

impl Inicio {
    /// El Inicio del móvil (horizontal). Devuelve lo mismo que `ui`.
    pub fn ui_movil(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = lienzo(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let motion = !reduce_motion();
        let el = self.enter.start.elapsed().as_secs_f32();
        let base = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y };

        // ---- teclas (teclado o mando), como en el PC
        if input && !ctx.text_edit_focused() {
            let (down, up, enter, v, s, r, esc) = ctx.input(|i| (presses(i, Key::ArrowDown), presses(i, Key::ArrowUp), i.key_pressed(Key::Enter), i.key_pressed(Key::V), i.key_pressed(Key::S), i.key_pressed(Key::R), esc_once(i)));
            for _ in 0..down {
                self.select(self.sel + 1);
            }
            for _ in 0..up {
                self.select(self.sel + 5);
            }
            if enter {
                act = Some(Action::Open(self.sel));
            }
            if v {
                act = Some(Action::Notices);
            }
            if s && d.friends.3 {
                act = Some(Action::Room);
            }
            if (r || esc) && d.back.is_some() {
                act = Some(Action::Back);
            }
            let (slash, c, m) = ctx.input(|i| (i.key_pressed(Key::Slash), i.key_pressed(Key::C), i.key_pressed(Key::M)));
            for (k, a) in [(slash, Atajo::Buscar), (c, Atajo::Chat), (m, Atajo::Micro)] {
                if k {
                    ATAJO.with(|x| x.set(Some(a)));
                }
            }
        }

        // ---- fondo: negro con cuadrícula suave
        p.rect_filled(screen, 0.0, N);
        let gs = Stroke::new(1.0, Color32::from_rgb(0x15, 0x15, 0x18));
        let mut x = 0.0;
        while x <= W {
            p.line_segment([l.p(x, 0.0), l.p(x, H)], gs);
            x += 60.0;
        }
        let mut y = 0.0;
        while y <= H {
            p.line_segment([l.p(0.0, y), l.p(W, y)], gs);
            y += 60.0;
        }
        // diagonal blanca de 8 px en x 1180, girada 14° (entra estirándose)
        let dg = ease((el / 0.3).min(1.0));
        let dm = base.then(Af::translate(1180.0, 540.0)).then(Af::rotate(14.0)).then(Af::scale(1.0, dg));
        fill(&p, &[dm.t(-4.0, -620.0), dm.t(4.0, -620.0), dm.t(4.0, 620.0), dm.t(-4.0, 620.0)], B);

        // ---- HUD: logo, estado, avisos y hora
        let hy = 26.0 + 48.0;
        if let Some(t) = &self.logo {
            p.image(t.id(), Rect::from_center_size(l.p(166.0, hy), l.v(52.0, 52.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let gl = galley(&p, &l, "bridge;gate", inter(), 34.0, 0.0, B);
        for k in 0..3 {
            p.galley(l.p(204.0 + k as f32 * 0.6, hy) - vec2(0.0, gl.size().y / 2.0), gl.clone(), B);
        }
        let (hh, mm) = {
            let (_, _, _, h, m) = chrono_now();
            (h, m)
        };
        let hora = format!("{hh:02}:{mm:02}");
        let gt = galley(&p, &l, &hora, mono(), 22.0, 0.0, G5);
        let hora_x = W - 60.0 - gt.size().x / l.scale;
        p.galley(l.p(hora_x, hy) - vec2(0.0, gt.size().y / 2.0), gt, G5);
        let avisos = if d.notices > 0 { format!("{} · {}", tx("AVISOS", "NOTICES"), d.notices) } else { tx("AVISOS", "NOTICES") };
        let ga = galley(&p, &l, &avisos, bc(), 34.0, 0.0, if d.notices > 0 { N } else { B });
        let aw = ga.size().x / l.scale + 36.0;
        let ax = hora_x - 30.0 - aw;
        let am = base.then(Af::translate(ax + aw / 2.0, hy)).then(Af::rotate(-2.0));
        let caja = [am.t(-aw / 2.0, -36.0), am.t(aw / 2.0, -36.0), am.t(aw / 2.0, 36.0), am.t(-aw / 2.0, 36.0)];
        if d.notices > 0 {
            fill(&p, &caja.iter().map(|q| *q + l.v(6.0, 6.0)).collect::<Vec<_>>(), G3);
            fill(&p, &caja, B);
        } else {
            geom::line(&p, &caja, true, l.stroke(3.0, B));
        }
        text_rot_at(&p, &l, &am, -aw / 2.0 + 18.0, -ga.size().y / l.scale / 2.0, ga, if d.notices > 0 { N } else { B });
        let r_av = Rect::from_min_max(l.p(ax, hy - 48.0), l.p(ax + aw, hy + 48.0));
        if input && ui.interact(r_av, ui.id().with("mv_avisos"), egui::Sense::click()).clicked() {
            act = Some(Action::Notices);
        }
        // ESTADO
        let (ex0, ex1) = (424.0, ax - 24.0);
        if ex1 > ex0 + 100.0 {
            let r = Rect::from_min_max(l.p(ex0, hy - 24.0), l.p(ex1, hy + 24.0));
            p.rect_stroke(r, 0.0, l.stroke(3.0, G3), egui::StrokeKind::Inside);
            let gs = galley(&p, &l, &format!("{} :: {}", tx("ESTADO", "STATUS"), d.status), mono(), 22.0, 0.0, G5);
            p.with_clip_rect(r.shrink(l.s(6.0))).galley(l.p(ex0 + 20.0, hy) - vec2(0.0, gs.size().y / 2.0), gs, G5);
        }

        // ---- menú: 6 filas de 132 px en escalera (+22 px), BC 104
        let cif = cifras(d);
        let k_sz = 104.0 / 78.0;
        for i in 0..6 {
            let on = i == self.sel;
            let ti = ((el - 0.05 - i as f32 * 0.035) / 0.32).clamp(0.0, 1.0);
            let kk = if motion { back(ti) } else { 1.0 };
            let ox = -900.0 * (1.0 - kk);
            let left = 140.0 + i as f32 * 22.0 + ox;
            let top = 150.0 + i as f32 * 132.0;
            let m = Af::translate(left, top + 66.0);
            let word_w: f32 = self.letters[i].iter().map(|lt| letter_w(&p, &l, lt)).sum::<f32>() * k_sz;
            let an = word_w * 1.08 + 120.0;
            let hit = Rect::from_min_max(l.p(left - 20.0, top), l.p((left + an.max(word_w + 80.0)).min(1150.0), top + 132.0));
            let resp = ui.interact(hit, ui.id().with(("mv_op", i)), egui::Sense::click());
            if input && resp.clicked() {
                // un toque elige y enseña la vista previa; otro en la misma, entra
                if on {
                    act = Some(Action::Open(i));
                } else {
                    self.select(i);
                }
            }
            if on {
                self.ribbon(&p, &l, m.then(Af::translate(0.0, 10.0)).then(Af::scale(k_sz, k_sz * 1.25)), an / k_sz);
            }
            let st = self.sel_at.lin();
            let (sc, rot) = if on {
                if motion { (keys(st, &[(0.0, 1.4), (0.4, 1.12), (1.0, 1.08)]) * k_sz, keys(st, &[(0.0, -9.0), (0.4, -1.0), (1.0, -3.0)])) } else { (1.08 * k_sz, -3.0) }
            } else {
                (k_sz, 0.0)
            };
            let wm = m.then(Af::translate(20.0, 14.0)).then(Af::rotate(rot)).then(Af::scale(sc, sc));
            let mut x = 0.0;
            for lt in self.letters[i].iter() {
                let w = letter_w(&p, &l, lt);
                self.letter(&p, &l, &wm, x, w, lt, on, false, sc / k_sz * 1.0);
                x += w;
            }
            if !on {
                text(&p, &l, 804.0, top + 66.0, Align2::LEFT_CENTER, &cif[i], mono(), 24.0, 0.0, G4);
            }
        }
        if !self.sel_at.done() || el < 0.6 {
            ctx.request_repaint();
        }

        // ---- vista previa
        let (x0, y0) = (1400.0, 170.0);
        let tp = ((el - 0.12) / 0.35).clamp(0.0, 1.0);
        let kp = if motion { back(tp) } else { 1.0 };
        let ox = 500.0 * (1.0 - kp);
        text(&p, &l, x0 + ox, y0, Align2::LEFT_TOP, &tx("// VISTA PREVIA", "// PREVIEW"), mono(), 20.0, 4.0, G4.gamma_multiply(tp));
        let ct = (self.title_at.elapsed().as_secs_f32() / 0.2).clamp(0.0, 1.0);
        let ck = if motion { back(ct) } else { 1.0 };
        let crot = -9.0 + 6.0 * ck;
        let cm = base.then(Af::translate(x0 + 180.0 + ox + 40.0 * (1.0 - ck), y0 + 34.0 + 180.0)).then(Af::rotate(crot)).then(Af::translate(-180.0, -180.0));
        let sq = |m: &Af, dx: f32, dy: f32| vec![m.t(dx, dy), m.t(360.0 + dx, dy), m.t(360.0 + dx, 360.0 + dy), m.t(dx, 360.0 + dy)];
        let ca = (0.3 + 0.7 * ct) * tp;
        fill(&p, &sq(&cm, 14.0, 14.0), G3.gamma_multiply(ca));
        fill(&p, &sq(&cm, 0.0, 0.0), B.gamma_multiply(ca));
        let mut yy = 216.0;
        while yy < 360.0 {
            let mut xx = 216.0;
            while xx < 360.0 {
                if (xx - 210.0) + (yy - 210.0) >= 150.0 {
                    p.circle_filled(cm.t(xx, yy), 2.2 * cm.k(), G4.gamma_multiply(ca));
                }
                xx += 13.0;
            }
            yy += 13.0;
        }
        icon(&p, &cm.then(Af::translate(44.0, 44.0)).then(Af::scale(2.7, 2.7)), self.sel, ca);
        let tx0 = x0 + 410.0 + ox;
        let (title, desc) = (&d.ops[self.sel].1, &d.ops[self.sel].2);
        let gt = galley(&p, &l, title, inter(), 72.0, -2.0, B);
        for k in 0..4 {
            p.galley(l.p(tx0 + 0.6 * k as f32, y0 + 50.0), gt.clone(), B.gamma_multiply(tp));
        }
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(W - 60.0 - tx0);
        job.append(desc, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 30.0), color: G5.gamma_multiply(tp), line_height: Some(l.s(40.0)), ..Default::default() });
        let gd = p.layout_job(job);
        let desc_h = gd.size().y / l.scale;
        p.galley(l.p(tx0, y0 + 140.0), gd, G5);
        // ENTRAR (skewX −10°, BC 46)
        let by = (y0 + 160.0 + desc_h).max(y0 + 290.0);
        let ge = galley(&p, &l, &tx("ENTRAR", "ENTER"), bc(), 46.0, 0.0, N);
        let bw = ge.size().x / l.scale + 70.0;
        let br = Rect::from_min_size(l.p(tx0, by), l.v(bw, 84.0));
        let q = skew_quad(br, -10.0);
        fill(&p, &q.iter().map(|v| *v + l.v(10.0, 10.0)).collect::<Vec<_>>(), G3);
        fill(&p, &q, B);
        p.galley(br.center() - ge.size() / 2.0, ge, N);
        if input && ui.interact(br, ui.id().with("mv_entrar"), egui::Sense::click()).clicked() {
            act = Some(Action::Open(self.sel));
        }
        text(&p, &l, x0 + ox, 640.0, Align2::LEFT_TOP, &tx("TOCA UNA SECCIÓN PARA VERLA · TOCA DE NUEVO O «ENTRAR» PARA ABRIRLA", "TAP A SECTION TO SEE IT · TAP IT AGAIN OR «ENTER» TO OPEN IT"), mono(), 20.0, 1.0, G4);

        // ---- amigos (con «VER LA SALA» dentro)
        if let Some(a) = self.amigos_movil(ui, &p, &l, d, input) {
            act = Some(a);
        }
        // ---- «Volver a…» (si sigue la partida): la placa del PC, abajo a la izquierda
        if let Some(a) = self.back_plate(ui, &p, &Lienzo { origin: l.origin + l.v(-200.0, 20.0), scale: l.scale }, d) {
            act = Some(a);
        }
        // ---- atajos: botones con su nombre (abajo a la derecha)
        let atajos = [(tx("BUSCAR", "SEARCH"), "/", Atajo::Buscar), (tx("CHAT", "CHAT"), "C", Atajo::Chat), (tx("MICRO", "MIC"), "M", Atajo::Micro)];
        let teclado = crate::textos::MODO.load(std::sync::atomic::Ordering::Relaxed) == crate::textos::MODO_TECLADO;
        let mut rx = W - 60.0;
        for (i, (name, key, at)) in atajos.iter().enumerate().rev() {
            let g = galley(&p, &l, name, bc(), 34.0, 0.0, B);
            let gk = teclado.then(|| galley(&p, &l, key, bc(), 20.0, 0.0, N));
            let w = 76.0 + g.size().x / l.scale + 34.0 + gk.as_ref().map(|g| g.size().x / l.scale + 18.0).unwrap_or(0.0);
            let r = Rect::from_min_size(l.p(rx - w, H - 50.0 - 96.0), l.v(w, 96.0));
            let qd = skew_quad(r, -10.0);
            fill(&p, &qd, N);
            geom::line(&p, &qd, true, l.stroke(4.0, B));
            atajo_icono(&p, l.p(rx - w + 46.0, H - 50.0 - 48.0), l.scale, i);
            p.galley(l.p(rx - w + 76.0, H - 50.0 - 48.0) - vec2(0.0, g.size().y / 2.0), g.clone(), B);
            if let Some(gk) = gk {
                let kx = rx - w + 76.0 + g.size().x / l.scale + 10.0;
                let kr = Rect::from_min_size(l.p(kx, H - 50.0 - 60.0), vec2(gk.size().x + l.s(12.0), l.s(26.0)));
                p.rect_filled(kr, 0.0, B);
                p.galley(kr.center() - gk.size() / 2.0, gk, N);
            }
            if input && ui.interact(r, ui.id().with(("mv_atajo", i)), egui::Sense::click()).clicked() {
                ATAJO.with(|x| x.set(Some(*at)));
            }
            rx -= w + 20.0;
        }
        if !input {
            act = None;
        }
        if let Some(Action::Open(_)) = act {
            sfx::play("confirmar");
        }
        act
    }

    /// Placa «N conectados» con las iniciales y «VER LA SALA» dentro (1400, 770).
    fn amigos_movil(&self, ui: &egui::Ui, p: &Painter, l: &Lienzo, d: &Data, input: bool) -> Option<Action> {
        let (letters, head, sub, room) = &d.friends;
        let (x, y, w, h) = (1400.0, 770.0, 700.0, 124.0);
        let m = Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(Af::translate(x + w / 2.0, y + h / 2.0)).then(Af::rotate(-1.5)).then(Af::translate(-w / 2.0, -h / 2.0));
        let rect = |e: f32| vec![m.t(-e, -e), m.t(w + e, -e), m.t(w + e, h + e), m.t(-e, h + e)];
        fill(p, &rect(8.0), B);
        fill(p, &rect(4.0), N);
        fill(p, &rect(0.0), B);
        let mut cx = 24.0;
        for (i, lt) in letters.iter().enumerate() {
            let c = m.t(cx + 30.0 + i as f32 * 44.0, h / 2.0);
            p.circle(c, l.s(30.0), N, l.stroke(4.0, B));
            let g = galley(p, l, lt, inter(), 26.0, 0.0, B);
            p.galley(c - g.size() / 2.0, g, B);
        }
        if !letters.is_empty() {
            cx += 60.0 + (letters.len() as f32 - 1.0) * 44.0 + 24.0;
        }
        let gh = galley(p, l, head, inter(), 34.0, 0.0, N);
        let gs = galley(p, l, sub, mono(), 18.0, 1.0, G3);
        let (hh, hs) = (gh.size().y / l.scale, gs.size().y / l.scale);
        let tm = m.then(Af::translate(cx, (h - hh - hs) / 2.0));
        text_rot_at(p, l, &tm, 0.0, 0.0, gh, N);
        text_rot_at(p, l, &tm, 0.0, hh, gs, G3);
        let mut chip: Option<Rect> = None;
        if *room {
            let g = galley(p, l, &tx("VER LA SALA", "SEE THE ROOM"), bc(), 30.0, 0.0, B);
            let gw = g.size().x / l.scale + 50.0;
            let (c0, c1) = (w - 24.0 - gw, w - 24.0);
            let q = [m.t(c0 + 8.0, 24.0), m.t(c1, 24.0), m.t(c1 - 8.0, h - 24.0), m.t(c0, h - 24.0)];
            fill(p, &q, N);
            text_rot_at(p, l, &m, c0 + 25.0, (h - g.size().y / l.scale) / 2.0, g, B);
            chip = Some(Rect::from_min_max(l.p(x + c0, y), l.p(x + c1, y + h)));
        }
        let hit = Rect::from_min_max(l.p(x, y), l.p(x + w, y + h));
        let resp = ui.interact(hit, ui.id().with("mv_amigos"), egui::Sense::click());
        if !input || !resp.clicked() {
            return None;
        }
        let en_chip = chip.zip(resp.interact_pointer_pos()).is_some_and(|(c, q)| c.contains(q));
        Some(if en_chip { Action::Room } else { Action::Open(3) })
    }
}

/// Iconos de los atajos (lupa, bocadillo, micro).
fn atajo_icono(p: &Painter, c: Pos2, s: f32, i: usize) {
    let st = Stroke::new(5.0 * s, B);
    match i {
        0 => {
            p.circle_stroke(c + vec2(-4.0, -4.0) * s, 13.0 * s, st);
            p.line_segment([c + vec2(5.0, 5.0) * s, c + vec2(16.0, 16.0) * s], Stroke::new(7.0 * s, B));
        }
        1 => {
            let r = Rect::from_center_size(c + vec2(0.0, -4.0) * s, vec2(34.0, 24.0) * s);
            p.rect_filled(r, 3.0 * s, B);
            p.add(egui::Shape::convex_polygon(vec![r.left_bottom() + vec2(6.0, 0.0) * s, r.left_bottom() + vec2(16.0, 0.0) * s, r.left_bottom() + vec2(5.0, 10.0) * s], B, Stroke::NONE));
        }
        _ => {
            let r = Rect::from_center_size(c + vec2(0.0, -6.0) * s, vec2(14.0, 24.0) * s);
            p.rect_filled(r, 7.0 * s, B);
            p.line_segment([c + vec2(0.0, 8.0) * s, c + vec2(0.0, 16.0) * s], st);
            p.line_segment([c + vec2(-8.0, 16.0) * s, c + vec2(8.0, 16.0) * s], st);
        }
    }
}
