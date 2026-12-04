//! P-30 · Compartir este PC (prototipo `n4_compartir.html`): panel negro a la izquierda con el
//! interruptor, el estado de la sala, historial y accesos; a la derecha, en blanco, los huecos
//! J1-J4, la cinta «+ CREAR SALA» y el juego.

use super::*;
use eframe::egui;
use egui::{Align2, Key, vec2};

pub struct Slot {
    pub user: String,
    pub device: String,
    pub keyboard: bool,
    pub admin: bool,
}

pub struct Data {
    pub pc: String,
    pub sharing: bool,
    /// Error al compartir (y si se puede arreglar cerrando el Bridge;Gate antiguo).
    pub error: Option<(String, bool)>,
    pub room_on: bool,
    pub slots: Vec<Option<Slot>>,
    /// Alguien conectado desde otro PC (sin sala): (quién, qué hace).
    pub remote: Option<(String, String)>,
    pub game: String,
    pub game_state: String,
    /// (cuándo, duración, jugadores, juegos)
    pub history: Vec<(String, String, String, String)>,
    pub access: String,
    pub notices: usize,
    /// Quién puede entrar en las salas de este PC: amigos, con código.
    pub who: (bool, bool),
    /// Plazas de jugador.
    pub max: u8,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    ToggleShare,
    CreateRoom,
    EndRoom,
    OpenRoom,
    Library,
    Access,
    MoreSettings,
    Disconnect,
    FixOld,
    /// Quién puede entrar: (amigos, con código).
    Who(bool, bool),
    Max(u8),
}

pub struct Compartir {
    enter: Anim,
    hist: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    /// Crear sala (n4_compartir · crear()): cuándo se cortó la cinta, cuándo se abrió la sala,
    /// cuándo se cerró y cuándo entró cada jugador.
    cut_at: Option<std::time::Instant>,
    opened_at: Option<std::time::Instant>,
    closed_at: Option<std::time::Instant>,
    prev: Option<(bool, [bool; 4])>,
    slot_in: [Option<std::time::Instant>; 4],
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

const INK: Color32 = Color32::from_rgb(0x0E, 0x0E, 0x10);
const DIM: Color32 = Color32::from_rgb(0xB8, 0xB8, 0xBC);

fn dashed_rect(p: &Painter, pts: [Pos2; 4], st: Stroke, dash: f32) {
    for k in 0..4 {
        let (a, b) = (pts[k], pts[(k + 1) % 4]);
        let n = (a.distance(b) / dash).max(1.0) as usize;
        for j in (0..n).step_by(2) {
            p.line_segment([a + (b - a) * (j as f32 / n as f32), a + (b - a) * (((j + 1) as f32 / n as f32).min(1.0))], st);
        }
    }
}

impl Compartir {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), egui::TextureOptions::LINEAR)
        });
        Self { enter: Anim::new(0.5), hist: None, logo, cut_at: None, opened_at: None, closed_at: None, prev: None, slot_in: [None; 4] }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let mut l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        // ---- estado de la sala (para las animaciones de abrir/cerrar y de los que entran)
        let now = std::time::Instant::now();
        let occ: [bool; 4] = std::array::from_fn(|i| d.slots.get(i).is_some_and(|s| s.is_some()));
        if let Some((was, prev_occ)) = self.prev {
            if d.room_on && !was {
                self.opened_at = Some(now);
                self.closed_at = None;
                sfx::play_ex("sello", 0.2, 1.0);
            }
            if !d.room_on && was {
                self.closed_at = Some(now);
                self.opened_at = None;
                self.cut_at = None;
            }
            for i in 0..4 {
                if occ[i] && !prev_occ[i] {
                    self.slot_in[i] = Some(now);
                }
            }
        }
        self.prev = Some((d.room_on, occ));
        let since = |t: Option<std::time::Instant>| if reduce_motion() { 99.0 } else { t.map(|t| t.elapsed().as_secs_f32()).unwrap_or(99.0) };
        let (cut, open, closed) = (since(self.cut_at), since(self.opened_at), since(self.closed_at));
        if cut > 3.0 && !d.room_on {
            self.cut_at = None; // (la sala no llegó a abrirse)
        }
        // «vivo» empieza cuando ya se cortó la cinta (260 ms) y la sala está abierta
        let open = if d.room_on { open.min(cut - 0.26) } else { 99.0 };
        if cut < 3.0 || open < 3.0 || closed < 1.0 || self.slot_in.iter().any(|s| since(*s) < 1.0) {
            ctx.request_repaint();
        }
        sfx::keys(&ctx);
        let dialog = self.hist.is_some();
        if input && !dialog {
            let k = |key: Key| ctx.input(|i| i.key_pressed(key));
            if k(Key::Space) {
                act = Some(Action::ToggleShare);
            }
            if k(Key::Enter) && d.sharing {
                act = Some(if d.room_on { Action::OpenRoom } else { Action::CreateRoom });
            }
            if k(Key::T) && d.room_on {
                act = Some(Action::EndRoom);
            }
            if k(Key::B) {
                act = Some(Action::Library);
            }
            if k(Key::A) {
                act = Some(Action::Access);
            }
            if k(Key::H) {
                self.hist = Some(Anim::new(0.25));
                sfx::play("abrir");
            }
            if k(Key::Escape) || k(Key::Backspace) {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        // sacudida al abrir la sala (320 ms, retardo 200 ms)
        if (0.2..0.52).contains(&open) {
            let k = (open - 0.2) / 0.32;
            let (dx, dy) = match (k * 4.0) as usize {
                0 => (-6.0 * k * 4.0, 4.0 * k * 4.0),
                1 => (5.0, -3.0),
                2 => (-2.0, 1.0),
                _ => (0.0, 0.0),
            };
            l.origin += l.v(dx, dy);
        }
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.5).clamp(0.0, 1.0)) };
        // blanco a la derecha, panel negro a la izquierda
        app.rect_filled(app_rect(&l), 0.0, B);
        // trama de puntos arriba a la derecha
        for yy in 0..14 {
            for xx in 0..22 {
                let (x, y) = (1340.0 + xx as f32 * 24.0, 64.0 + yy as f32 * 24.0);
                if (x - 1340.0) > (y - 64.0) * 1.2 {
                    app.circle_filled(l.p(x, y), l.s(1.6), Color32::from_gray(205));
                }
            }
        }
        let off = -420.0 * (1.0 - t);
        geom::fill(&app, &[l.p(60.0 + off, 50.0), l.p(464.0 + off, 50.0), l.p(418.0 + off, 1040.0), l.p(60.0 + off, 1040.0)], INK);
        // «SESIÓN» enorme y tenue en vertical
        let gs = galley(&app, &l, &tx("SESIÓN", "SESSION"), inter(), 210.0, -6.0, Color32::from_rgb(0x1A, 0x1A, 0x1D));
        text_rot(&app, l.p(130.0 + off, 560.0), gs, -90.0, Color32::from_rgb(0x1A, 0x1A, 0x1D));
        let status = if d.room_on {
            tx(&format!("COMPARTIR :: {} · sala abierta", d.pc), &format!("SHARE :: {} · room open", d.pc))
        } else if d.sharing {
            tx(&format!("COMPARTIR :: {} compartido · sin sala", d.pc), &format!("SHARE :: {} shared · no room", d.pc))
        } else {
            tx(&format!("COMPARTIR :: {} sin compartir", d.pc), &format!("SHARE :: {} not shared", d.pc))
        };
        // (la caja de estado empieza a la derecha del panel negro, como en el diseño)
        set_hud_status_from(490.0 + off);
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }

        // ---- panel izquierdo
        let x = 108.0 + off;
        text(&app, &l, x, 173.0, Align2::LEFT_CENTER, &tx("COMPARTIR ESTE PC · [ESPACIO]", "SHARE THIS PC · [SPACE]"), mono(), 14.0, 4.0, G4);
        let tr = l.r(x, 214.0, 290.0, 78.0);
        let tq = skew_quad(tr, -6.0).to_vec();
        app.add(Shape::convex_polygon(tq.clone(), Color32::TRANSPARENT, l.stroke(4.0, B)));
        let half = if d.sharing { l.r(x + 150.0, 222.0, 132.0, 62.0) } else { l.r(x + 8.0, 222.0, 132.0, 62.0) };
        app.add(Shape::convex_polygon(skew_quad(half, -6.0).to_vec(), if d.sharing { B } else { G3 }, Stroke::NONE));
        text(&app, &l, x + 74.0, 254.0, Align2::CENTER_CENTER, "OFF", bc(), 34.0, 0.0, if d.sharing { G3 } else { B });
        text(&app, &l, x + 216.0, 254.0, Align2::CENTER_CENTER, "ON", bc(), 34.0, 0.0, if d.sharing { N } else { G3 });
        let rt = ui.interact(tr, ui.id().with("comp_toggle"), egui::Sense::click());
        if rt.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if rt.clicked() {
            act = Some(Action::ToggleShare);
        }
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(310.0);
        let desc = if d.sharing { tx("Tus PCs y tus amigos con permiso ven este PC y puedes crear salas.", "Your PCs and friends with permission see this PC and you can create rooms.") } else { tx("Nadie puede conectarse a este PC hasta que lo vuelvas a activar.", "Nobody can connect to this PC until you turn it back on.") };
        job.append(&desc, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 17.0), color: G5, line_height: Some(l.s(24.0)), ..Default::default() });
        app.galley(l.p(x, 310.0), app.layout_job(job), G5);
        text(&app, &l, x, 393.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("SALA", "ROOM"), d.pc.to_uppercase()), mono(), 14.0, 4.0, G4);
        let state = if d.room_on { tx("SALA ABIERTA", "ROOM OPEN") } else if d.remote.is_some() { tx("CONECTADO", "CONNECTED") } else { tx("SIN SALA", "NO ROOM") };
        let on = d.room_on || d.remote.is_some();
        if on {
            app.circle_filled(l.p(x + 10.0, 433.0), l.s(9.0), B);
        } else {
            app.circle_stroke(l.p(x + 10.0, 433.0), l.s(8.0), l.stroke(3.0, G5));
        }
        let gst = galley(&app, &l, &state, inter(), 46.0, -2.0, if on { B } else { G5 });
        let sclip = app.with_clip_rect(l.r(x, 400.0, 300.0, 70.0).intersect(app.clip_rect()));
        for k in 0..=4 {
            sclip.galley(l.p(x + 32.0 + 0.5 * k as f32, 406.0), gst.clone(), if on { B } else { G5 });
        }
        let sub = if let Some((who, what)) = &d.remote {
            format!("«{who}» {what}")
        } else if d.room_on {
            let n = d.slots.iter().filter(|s| s.is_some()).count();
            tx(&format!("{n} en la sala. Tú tienes el teclado y el ratón."), &format!("{n} in the room. You have the keyboard and mouse."))
        } else {
            tx("Crea una sala para que entren.", "Create a room so they can come in.")
        };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(310.0);
        job.append(&sub, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 17.0), color: G5, line_height: Some(l.s(24.0)), ..Default::default() });
        app.galley(l.p(x, 466.0), app.layout_job(job), G5);
        if d.remote.is_some() {
            let (r, _) = button(ui, &app, &l, x, 540.0, &tx("DESCONECTAR", "DISCONNECT"), false, 22.0, "comp_desc");
            if r.clicked() {
                act = Some(Action::Disconnect);
            }
        }
        if let Some((e, fixable)) = &d.error {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(300.0);
            job.append(&tx(&format!("No se puede compartir: {e}"), &format!("Can't share: {e}")), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 16.0), color: B, background: Color32::from_rgb(0x3A, 0x3A, 0x40), ..Default::default() });
            app.galley(l.p(x, 600.0), app.layout_job(job), B);
            if *fixable {
                let (r, _) = button(ui, &app, &l, x, 690.0, &tx("CERRAR EL ANTIGUO", "CLOSE THE OLD ONE"), true, 20.0, "comp_fix");
                if r.clicked() {
                    act = Some(Action::FixOld);
                }
            }
        }
        let side = |ui: &egui::Ui, y: f32, label: &str, sub: &str, id: &str| -> bool {
            let g = galley(&app, &l, label, bc(), 22.0, 0.0, B);
            let r = l.r(x, y, 290.0, 34.0);
            app.add(Shape::convex_polygon(skew_quad(r, -6.0).to_vec(), Color32::TRANSPARENT, l.stroke(2.0, G5)));
            app.galley(pos2(r.left() + l.s(16.0), r.center().y - g.size().y / 2.0), g, B);
            let clip = app.with_clip_rect(l.r(x, y + 38.0, 300.0, 24.0));
            text(&clip, &l, x, y + 50.0, Align2::LEFT_CENTER, sub, mono(), 12.0, 1.0, G4);
            let resp = ui.interact(r, ui.id().with(("comp_side", id)), egui::Sense::click());
            if resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            resp.clicked()
        };
        if side(ui, 770.0, &tx("HISTORIAL DE PARTIDAS [H]", "GAME HISTORY [H]"), &tx("QUIÉN HA JUGADO EN ESTE PC", "WHO HAS PLAYED ON THIS PC"), "h") {
            self.hist = Some(Anim::new(0.25));
            sfx::play("abrir");
        }
        if side(ui, 843.0, &tx("ACCESOS A ESTE PC [A]", "ACCESS TO THIS PC [A]"), &d.access, "a") {
            act = Some(Action::Access);
        }
        let mt = text(&app, &l, x, 930.0, Align2::LEFT_CENTER, &tx("MÁS AJUSTES PARA COMPARTIR →", "MORE SHARING SETTINGS →"), mono(), 13.0, 2.0, G5);
        if ui.interact(mt, ui.id().with("comp_mas"), egui::Sense::click()).clicked() {
            act = Some(Action::MoreSettings);
        }
        if back_button(ui, &app, &l, x - 4.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) {
            act = Some(Action::Back);
        }

        // ---- derecha (blanca)
        let rx = 530.0 + 300.0 * (1.0 - t);
        cut_title_ink(&app, &l, rx, 238.0, &tx("COMPARTIR", "SHARE"), 64.0, 59, INK, B);
        let slots = [(rx + 4.0, 270.0, -1.0), (rx + 648.0, 272.0, 1.0), (rx + 4.0, 470.0, 0.5), (rx + 648.0, 470.0, -0.5)];
        for (i, (sx, sy, rot)) in slots.iter().enumerate() {
            let (w, h) = (588.0, 196.0);
            let c = pos2(sx + w / 2.0, sy + h / 2.0);
            // al abrir la sala, las plazas caen girando (rotateX 80° → 0, 650 ms, 1,2 s + 120 ms cada una)
            let dt = ((open - 1.2 - i as f32 * 0.12) / 0.65).clamp(0.0, 1.0);
            let fall = if open < 3.0 { ease(dt) } else { 1.0 };
            let sy_ = 0.17 + 0.83 * fall;
            let alpha = 0.2 + 0.8 * fall;
            let m = geom::Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(geom::Af::translate(c.x, c.y)).then(geom::Af::rotate(*rot));
            let q = [m.t(-w / 2.0, -h / 2.0 * sy_), m.t(w / 2.0, -h / 2.0 * sy_), m.t(w / 2.0, h / 2.0 * sy_), m.t(-w / 2.0, h / 2.0 * sy_)];
            let member = d.slots.get(i).and_then(|s| s.as_ref());
            // jugador que entra: la plaza se rellena desde la izquierda y el nombre aparece
            let ein = ease((since(self.slot_in[i]) / 0.45).clamp(0.0, 1.0));
            if let Some(mb) = member.filter(|_| fall >= 1.0) {
                let qf = [q[0], q[0] + (q[1] - q[0]) * ein, q[3] + (q[2] - q[3]) * ein, q[3]];
                dashed_rect(&app, q, l.stroke(3.0, DIM), l.s(10.0));
                geom::fill(&app, &qf, INK);
                let app = app.with_clip_rect(Rect::from_points(&qf).expand(2.0).intersect(app.clip_rect()));
                text(&app, &l, sx + 30.0, sy + 70.0, Align2::LEFT_CENTER, &mb.user.to_uppercase(), inter(), 46.0, -2.0, B);
                text(&app, &l, sx + 32.0, sy + 120.0, Align2::LEFT_CENTER, &mb.device.to_uppercase(), mono(), 14.0, 3.0, G4);
                let mut tags = Vec::new();
                if mb.keyboard {
                    tags.push(tx("TECLADO Y RATÓN", "KEYBOARD AND MOUSE"));
                } else {
                    tags.push(tx("MANDO", "CONTROLLER"));
                }
                if mb.admin {
                    tags.push("ADMIN".into());
                }
                let mut tx0 = sx + 32.0;
                for tg in tags {
                    let g = galley(&app, &l, &tg, bc(), 18.0, 0.0, INK);
                    let r = l.r(tx0, sy + 146.0, g.size().x / l.scale + 20.0, 26.0);
                    app.rect_filled(r, 0.0, B);
                    app.galley(r.center() - g.size() / 2.0, g, INK);
                    tx0 += r.width() / l.scale + 10.0;
                }
            } else {
                dashed_rect(&app, q, l.stroke(3.0, DIM.gamma_multiply(alpha)), l.s(10.0));
                if fall >= 1.0 {
                    app.line_segment([l.p(c.x - 120.0, c.y), l.p(c.x - 80.0, c.y)], l.stroke(4.0, DIM));
                }
            }
            if fall >= 1.0 {
                text(&app, &l, sx + w - 20.0, sy + 50.0, Align2::RIGHT_CENTER, &format!("J{}", i + 1), bc(), 66.0, 0.0, if member.is_some() { G3 } else { DIM });
            }
        }
        // cinta negra en diagonal
        if d.sharing && d.room_on && open > 1.0 {
            let (r, w) = button_light(ui, &app, &l, 1180.0, 690.0, &tx("VER LA SALA [ENTER]", "SEE THE ROOM [ENTER]"), true, 22.0, "comp_ver");
            if r.clicked() {
                act = Some(Action::OpenRoom);
            }
            let (r, _) = button_light(ui, &app, &l, 1200.0 + w, 690.0, &tx("TERMINAR SALA [T]", "END ROOM [T]"), false, 22.0, "comp_fin");
            if r.clicked() {
                act = Some(Action::EndRoom);
            }
        }
        if d.sharing && (!d.room_on || open < 1.3) {
            let big = tx("+ CREAR SALA", "+ CREATE ROOM");
            let hint = tx("[ENTER]\nJUEGAS TÚ AQUÍ Y\nTUS AMIGOS SE UNEN", "[ENTER]\nYOU PLAY HERE AND\nYOUR FRIENDS JOIN");
            // al cerrar la sala, la cinta vuelve (400 ms)
            let back = if closed < 0.4 { ease(closed / 0.4) } else { 1.0 };
            let ox = 300.0 * (1.0 - t) + 200.0 * (1.0 - back);
            let rb = [l.p(480.0 + ox, 468.0), l.p(1864.0, 325.0), l.p(1864.0, 476.0), l.p(496.0 + ox, 618.0)];
            let cut_x = l.p(rx + 690.0, 0.0).x;
            // corte: tajo blanco 220 ms; luego las dos mitades salen volando (1 s)
            let fly = if d.room_on { (open / 1.0).clamp(0.0, 1.0) } else { 0.0 };
            let fe = 1.0 - (1.0 - fly).powi(3);
            let halves: [(f32, Vec2, f32); 2] = [(-1.0, l.v(-1100.0, 260.0) * fe, -14.0 * fe), (1.0, l.v(1200.0, -300.0) * fe, 12.0 * fe)];
            for (side, off, deg) in halves {
                let alpha = (1.0 - fly * 1.25).clamp(0.0, 1.0) * back;
                if alpha <= 0.0 {
                    continue;
                }
                let full = app.clip_rect();
                let half = if fly > 0.0 || cut < 99.0 {
                    if side < 0.0 { Rect::from_min_max(full.min, pos2(cut_x, full.max.y)) } else { Rect::from_min_max(pos2(cut_x, full.min.y), full.max) }
                } else if side < 0.0 {
                    full
                } else {
                    continue;
                };
                let hp = app.with_clip_rect(half.translate(off).intersect(full));
                let pivot = pos2(cut_x, l.p(0.0, 470.0).y);
                let rot = egui::emath::Rot2::from_angle(deg.to_radians());
                let tr = |v: Pos2| pivot + rot * (v - pivot) + off;
                let sc = if cut < 0.26 { 1.0 + 0.03 * (cut / 0.26) } else { 1.0 };
                let rq: Vec<Pos2> = rb.iter().map(|v| tr(pivot + (*v - pivot) * sc)).collect();
                geom::fill(&hp, &rq, INK.gamma_multiply(alpha));
                let g = galley(&hp, &l, &big, bc(), 104.0, 2.0, B);
                let gw = g.size().x / l.scale;
                text_rot(&hp, tr(l.p(rx + 50.0 + gw / 2.0, 512.0)), g, -6.0 + deg, B.gamma_multiply(alpha));
                for (k, line) in hint.lines().enumerate() {
                    let gh = galley(&hp, &l, line, mono(), 15.0, 3.0, G4);
                    let hw = gh.size().x / l.scale;
                    let dx = gw / 2.0 + 50.0 + hw / 2.0;
                    text_rot(&hp, tr(l.p(rx + 50.0 + gw / 2.0 + dx, 512.0 - dx * 0.105 - 30.0 + k as f32 * 26.0)), gh, -6.0 + deg, G4.gamma_multiply(alpha));
                }
            }
            // el tajo
            if cut < 0.26 + 0.3 {
                let ky = (cut / 0.22).clamp(0.0, 1.0);
                let fade = if cut > 0.26 { 1.0 - (cut - 0.26) / 0.3 } else { 1.0 };
                let top = l.p(rx + 694.0, 380.0);
                let bot = top + (l.p(rx + 664.0, 600.0) - top) * ky;
                app.add(Shape::line_segment([top, bot], Stroke::new(l.s(16.0), INK.gamma_multiply(fade))));
                app.add(Shape::line_segment([top, bot], Stroke::new(l.s(8.0), B.gamma_multiply(fade))));
            }
            if !d.room_on && cut >= 99.0 {
                let hit = ui.interact(egui::Rect::from_points(&rb), ui.id().with("comp_cinta"), egui::Sense::click());
                if hit.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if hit.clicked() {
                    act = Some(Action::CreateRoom);
                }
            }
        }
        // sello «SALA ABIERTA» que cruza (1,5 s) y destello (420 ms, retardo 180 ms)
        if open < 1.5 {
            let k = open / 1.5;
            let x = if k < 0.3 { -1.3 + 1.3 * ease(k / 0.3) } else if k < 0.7 { 0.02 * (k - 0.3) / 0.4 } else { 0.02 + 1.28 * ((k - 0.7) / 0.3).powi(2) };
            let g = galley(&app, &l, &tx("SALA ABIERTA", "ROOM OPEN"), bc(), 130.0, 0.0, INK);
            let w = g.size().x / l.scale + 80.0;
            let cx = 1200.0 + x * w;
            let r = l.r(cx - w / 2.0, 440.0, w, 170.0);
            let rot = egui::emath::Rot2::from_angle((-6.0f32).to_radians());
            let q: Vec<Pos2> = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].iter().map(|v| r.center() + rot * (*v - r.center())).collect();
            app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(10.0, 10.0)).collect(), G3, Stroke::NONE));
            app.add(Shape::convex_polygon(q, B, l.stroke(6.0, INK)));
            text_rot(&app, r.center(), g, -6.0, INK);
        }
        if (0.18..0.6).contains(&open) {
            let k = (open - 0.18) / 0.42;
            let a = if k < 0.5 { k * 2.0 } else { (1.0 - k) * 2.0 } * 0.55;
            app.rect_filled(app_rect(&l), 0.0, Color32::from_white_alpha((255.0 * a) as u8));
        }
        // juego
        let gx = rx;
        let cq = [l.p(gx, 742.0), l.p(gx + 152.0, 732.0), l.p(gx + 166.0, 930.0), l.p(gx + 12.0, 940.0)];
        dashed_rect(&app, cq, l.stroke(3.0, DIM), l.s(9.0));
        text_rot(&app, l.p(gx + 84.0, 836.0), galley(&app, &l, if d.game.is_empty() { "—" } else { "▶" }, bc(), 40.0, 0.0, DIM), -4.0, DIM);
        text(&app, &l, gx + 190.0, 747.0, Align2::LEFT_CENTER, &tx("JUEGO · EN ESTE PC", "GAME · ON THIS PC"), mono(), 14.0, 4.0, Color32::from_gray(120));
        let gname = if d.game.is_empty() { tx("SIN JUEGO ABIERTO", "NO GAME OPEN") } else { d.game.to_uppercase() };
        let gn = galley(&app, &l, &gname, inter(), 48.0, -2.0, INK);
        let gclip = app.with_clip_rect(l.r(gx + 186.0, 760.0, 560.0, 64.0).intersect(app.clip_rect()));
        for k in 0..=4 {
            gclip.galley(l.p(gx + 188.0 + 0.5 * k as f32, 764.0), gn.clone(), INK);
        }
        text(&app, &l, gx + 190.0, 832.0, Align2::LEFT_CENTER, &if d.game_state.is_empty() { tx("Se abre desde la biblioteca de este PC", "Open one from this PC's library") } else { d.game_state.clone() }, mono(), 15.0, 2.0, Color32::from_gray(110));
        let (rl, _) = button_light(ui, &app, &l, gx + 190.0, 864.0, &tx("BIBLIOTECA DEL PC [B]", "PC LIBRARY [B]"), true, 24.0, "comp_bib");
        if rl.clicked() {
            act = Some(Action::Library);
        }
        // quién puede entrar y plazas (n4_compartir)
        {
            let cx = gx + 770.0;
            let small = |app: &Painter, x: f32, y: f32, label: &str, on: bool, id: (&str, u8)| -> (f32, bool) {
                let g = galley(app, &l, label, bc(), 19.0, 0.0, if on { B } else { INK });
                let w = g.size().x / l.scale + 26.0;
                let r = l.r(x, y, w, 30.0);
                let q = skew_quad(r, -10.0).to_vec();
                if on {
                    app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
                    app.add(Shape::convex_polygon(q, INK, Stroke::NONE));
                } else {
                    app.add(Shape::closed_line(q, l.stroke(2.0, INK)));
                }
                app.galley(r.center() - g.size() / 2.0, g, INK);
                let resp = ui.interact(r, ui.id().with(id), egui::Sense::click());
                hover_own(&resp);
                if resp.hovered() {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                (x + w + 10.0, resp.clicked())
            };
            text(&app, &l, cx, 747.0, Align2::LEFT_CENTER, &tx("QUIÉN PUEDE ENTRAR · VARIAS", "WHO CAN COME IN · SEVERAL"), mono(), 14.0, 4.0, Color32::from_gray(120));
            let (fx, cf) = small(&app, cx, 768.0, &format!("{}{}", if d.who.0 { "✓ " } else { "" }, tx("AMIGOS", "FRIENDS")), d.who.0, ("comp_who", 0));
            let (_, cc) = small(&app, fx, 768.0, &format!("{}{}", if d.who.1 { "✓ " } else { "" }, tx("CON CÓDIGO", "WITH A CODE")), d.who.1, ("comp_who", 1));
            // (siempre queda al menos una: tus propios PCs entran igual)
            if cf && (d.who.1 || !d.who.0) {
                act = Some(Action::Who(!d.who.0, d.who.1));
                sfx::play("interruptor");
            }
            if cc && (d.who.0 || !d.who.1) {
                act = Some(Action::Who(d.who.0, !d.who.1));
                sfx::play("interruptor");
            }
            text(&app, &l, cx, 828.0, Align2::LEFT_CENTER, &tx("PLAZAS", "SEATS"), mono(), 14.0, 4.0, Color32::from_gray(120));
            let mut x = cx;
            for n in 2..=4u8 {
                let on = d.max == n;
                let (nx, c) = small(&app, x, 848.0, &format!("{}{n}", if on { "✓ " } else { "" }), on, ("comp_max", n));
                if c && !on {
                    act = Some(Action::Max(n));
                    sfx::play("mover");
                }
                x = nx;
            }
        }
        keys_help(&app, &l, &[("ESPACIO", &tx("compartir", "share")), ("ENTER", &tx("sala", "room")), ("B", &tx("biblioteca", "library")), ("ESC", &tx("volver", "back"))]);

        // ---- historial
        if let Some(a) = self.hist {
            let fresh = a.start.elapsed().as_secs_f32() < 0.05;
            let r = l.r(460.0, 220.0, 1000.0, 640.0);
            let mut close = false;
            egui::Area::new(egui::Id::new("comp_hist_capa")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                let fg = ui.painter().clone();
                dialog_box(&fg, &l, screen, r, &a);
                a.tick(&ctx);
                let o = l.inv(r.min);
                text(&fg, &l, o.x + 40.0, o.y + 50.0, Align2::LEFT_CENTER, &tx("HISTORIAL DE PARTIDAS", "GAME HISTORY"), bc(), 40.0, 0.0, N);
                if d.history.is_empty() {
                    text(&fg, &l, o.x + 40.0, o.y + 120.0, Align2::LEFT_CENTER, &tx("Aún no se ha jugado aquí desde otro PC.", "Nobody has played here from another PC yet."), inter(), 20.0, 0.0, G3);
                }
                for (k, (when, dur, who, games)) in d.history.iter().take(14).enumerate() {
                    let y = o.y + 110.0 + k as f32 * 34.0;
                    text(&fg, &l, o.x + 40.0, y, Align2::LEFT_CENTER, &when.to_uppercase(), mono(), 14.0, 1.0, G3);
                    text(&fg, &l, o.x + 220.0, y, Align2::LEFT_CENTER, dur, mono(), 14.0, 1.0, N);
                    let clip = fg.with_clip_rect(l.r(o.x + 330.0, y - 15.0, 620.0, 30.0));
                    text(&clip, &l, o.x + 330.0, y, Align2::LEFT_CENTER, &format!("{who}  {games}"), inter(), 17.0, 0.0, N);
                    fg.line_segment([l.p(o.x + 40.0, y + 17.0), l.p(o.x + 960.0, y + 17.0)], l.stroke(1.0, Color32::from_gray(200)));
                }
                let (rc, _) = button_light(ui, &fg, &l, o.x + 40.0, o.y + 580.0, &tx("CERRAR [ESC]", "CLOSE [ESC]"), true, 22.0, "comp_hist_x");
                if rc.clicked() || (!fresh && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::H))) {
                    close = true;
                }
            });
            if close {
                self.hist = None;
                sfx::play("cerrar");
            }
        }
        let _ = vec2;
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        if matches!(act, Some(Action::CreateRoom)) && !d.room_on && self.cut_at.is_none() {
            self.cut_at = Some(std::time::Instant::now());
            sfx::play("barrido");
        }
        act
    }
}
