//! P-32 · Accesos (prototipo `s_accesos.html`): tabla de permisos por nivel (mis PCs, amigos, con
//! código) y a la derecha las personas con excepciones. ↑↓ fila, ←→ nivel, Enter cambia, Tab
//! pasa a la lista de personas.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

pub struct Cell {
    pub text: String,
    /// Sí/no (se pinta relleno o apagado); None = un valor (horario, límite…).
    pub on: Option<bool>,
    /// No aplica a ese nivel.
    pub na: bool,
}

pub struct MRow {
    pub group: Option<String>,
    pub title: String,
    pub help: String,
    pub cells: [Cell; 3],
}

pub struct Person {
    pub name: String,
    pub kind: String,
    pub badge: String,
    pub avatar: Option<egui::TextureId>,
    /// Banner de su perfil: fondo de la fila (zz10 ?v=A).
    pub banner: Option<egui::TextureHandle>,
}

pub struct Data {
    pub pc: String,
    pub summary: String,
    pub rows: Vec<MRow>,
    pub people: Vec<Person>,
    pub notices: usize,
    /// Elegir juegos de un nivel: (nivel, [(id, nombre, puede)]).
    pub games: Option<(usize, Vec<(String, String, bool)>)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Toggle(usize, usize),
    Reset,
    Person(String),
    GameToggle(usize, String),
    GamesAll(usize, bool),
    CloseGames,
}

pub struct Accesos {
    enter: Anim,
    row: usize,
    col: usize,
    zone: u8,
    person: usize,
    gsel: usize,
    gopen: Option<Anim>,
    logo: Option<egui::TextureHandle>,
    /// Valor de cada celda el fotograma anterior y cuándo cambió (sello, 450 ms).
    cells: std::collections::HashMap<(usize, usize), (String, Option<bool>, Option<std::time::Instant>)>,
}

/// Fondo de las filas con banner (`#141416`, como el prototipo).
const FILA_B: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Accesos {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), row: 0, col: 1, zone: 0, person: 0, gsel: 0, gopen: None, logo, cells: Default::default() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let nr = d.rows.len();
        let np = d.people.len();
        self.row = self.row.min(nr.saturating_sub(1));
        self.person = self.person.min(np.saturating_sub(1));
        if d.games.is_none() {
            self.gopen = None;
        } else if self.gopen.is_none() {
            self.gopen = Some(Anim::new(0.25));
            self.gsel = 0;
        }
        if input && d.games.is_none() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
            let st = scroll_steps(&ctx, "p5_acc");
            let down = k(Key::ArrowDown) as isize + (st > 0) as isize;
            let up = k(Key::ArrowUp) as isize + (st < 0) as isize;
            if k(Key::Tab) > 0 {
                self.zone = if self.zone == 0 && np > 0 { 1 } else { 0 };
                trans::tab(&ctx);
            }
            if self.zone == 0 {
                let r = (self.row as isize + down - up).clamp(0, nr as isize - 1) as usize;
                if r != self.row {
                    self.row = r;
                    sfx::nav("mover");
                }
                if k(Key::ArrowRight) > 0 && self.col < 2 {
                    self.col += 1;
                    sfx::nav("mover");
                }
                if k(Key::ArrowLeft) > 0 && self.col > 0 {
                    self.col -= 1;
                    sfx::nav("mover");
                }
                if k(Key::Enter) + k(Key::Space) > 0 && nr > 0 && !d.rows[self.row].cells[self.col].na {
                    act = Some(Action::Toggle(self.row, self.col));
                }
            } else if np > 0 {
                let r = (self.person as isize + down - up).clamp(0, np as isize - 1) as usize;
                if r != self.person {
                    self.person = r;
                    sfx::nav("mover");
                }
                if k(Key::Enter) > 0 {
                    act = Some(Action::Person(d.people[self.person].name.clone()));
                }
            }
            if k(Key::R) > 0 {
                act = Some(Action::Reset);
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &tx("compartir :: accesos a este pc", "share :: access to this pc"), notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // cabecera
        text_fit(&app, &l, 104.0, 146.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("COMPARTIR ESTE PC", "SHARE THIS PC"), d.pc.to_uppercase()), mono(), 14.0, 4.0, G5, 372.0);
        let gt = galley(&app, &l, &tx("ACCESOS", "ACCESS"), inter(), 66.0, -3.0, B);
        for k in 0..=5 {
            app.galley(l.p(104.0 + 0.6 * k as f32, 156.0), gt.clone(), B);
        }
        let r = text(&app, &l, 500.0, 146.0, Align2::LEFT_CENTER, &d.summary, mono(), 15.0, 2.0, B);
        text(&app, &l, l.inv(r.right_center()).x + 40.0, 146.0, Align2::LEFT_CENTER, &tx("TAB · CAMBIAR DE ZONA", "TAB · SWITCH ZONE"), mono(), 15.0, 2.0, G5);
        // niveles
        let levels = [(tx("MIS PCS", "MY PCS"), tx("Tus otros PCs, con tu misma cuenta.", "Your other PCs, on your account.")), (tx("AMIGOS", "FRIENDS"), tx("Tus amigos, cuando entran en tus salas.", "Your friends, when they join your rooms.")), (tx("CON CÓDIGO", "WITH A CODE"), tx("Quien entra con código sin ser amigo.", "Anyone with a code who isn't your friend."))];
        let colx = |c: usize| 480.0 + c as f32 * 318.0;
        for (c, (name, help)) in levels.iter().enumerate() {
            // (s_accesos «baja»: caen escalonadas, 600 ms)
            let kb = if reduce_motion() { 1.0 } else { ease(((el - c as f32 * 0.08) / 0.6).clamp(0.0, 1.0)) };
            let x = colx(c);
            let r = l.r(x, 170.0 - 40.0 * (1.0 - kb), 312.0, 150.0);
            let on = c == self.col && self.zone == 0;
            let q = skew_quad(r, -6.0).to_vec();
            app.add(Shape::convex_polygon(q, if on { B } else { FILA }, l.stroke(2.0, if on { B } else { G3 })));
            let fg = if on { N } else { B };
            text(&app, &l, x + 280.0, 208.0, Align2::RIGHT_CENTER, &format!("{:02}", c + 1), bc(), 58.0, 0.0, if on { Color32::from_gray(205) } else { Color32::from_rgb(0x2A, 0x2A, 0x2E) });
            text(&app, &l, x + 30.0, 208.0, Align2::LEFT_CENTER, name, bc(), 40.0, 0.0, fg);
            app.galley(l.p(x + 24.0, 240.0), ayuda(&app, &l, help, if on { G3 } else { G5 }, 264.0), G5);
            if ui.interact(r, ui.id().with(("acc_col", c)), egui::Sense::click()).clicked() {
                self.col = c;
                self.zone = 0;
            }
        }
        // filas
        let mut y = 330.0;
        for (i, row) in d.rows.iter().enumerate() {
            if let Some(g) = &row.group {
                text(&app, &l, 104.0, y + 12.0, Align2::LEFT_CENTER, &format!("// {}", g.to_uppercase()), mono(), 15.0, 2.0, G5);
                y += 30.0;
            }
            let sel = i == self.row && self.zone == 0;
            // (s_accesos «aparece»: desde la izquierda, escalonadas)
            let ka = if reduce_motion() { 1.0 } else { ease(((el - 0.2 - i as f32 * 0.04) / 0.5).clamp(0.0, 1.0)) };
            let y_row = y;
            let r = l.r(104.0 - 30.0 * (1.0 - ka), y, 1330.0, 40.0);
            app.add(Shape::convex_polygon(skew_quad(r, -3.0).to_vec(), if sel { Color32::from_rgb(0x22, 0x22, 0x27) } else { FILA }, Stroke::NONE));
            if sel {
                app.rect_filled(l.r(104.0, y, 4.0, 40.0), 0.0, B);
            }
            text_fit(&app, &l, 120.0, y + 20.0, Align2::LEFT_CENTER, &row.title, bc(), 26.0, 0.0, if sel { B } else { G5 }, 370.0);
            for (c, cell) in row.cells.iter().enumerate() {
                let cx = colx(c) + 156.0;
                let g = galley(&app, &l, &cell.text, bc(), 22.0, 0.0, N);
                let w = (g.size().x / l.scale + 30.0).max(if cell.on.is_some() { 110.0 } else { 210.0 });
                let cr = l.r(cx - w / 2.0, y + 4.0, w, 32.0);
                // sello al cambiar el valor (1,7 → 1 girando −8°)
                let now = std::time::Instant::now();
                let e = self.cells.entry((i, c)).or_insert((cell.text.clone(), cell.on, None));
                if e.0 != cell.text || e.1 != cell.on {
                    *e = (cell.text.clone(), cell.on, Some(now));
                }
                let kp = e.2.map(|t0| (t0.elapsed().as_secs_f32() / 0.45).clamp(0.0, 1.0)).unwrap_or(1.0);
                if kp < 1.0 {
                    ctx.request_repaint();
                }
                let ps = 1.0 + 0.7 * (1.0 - ease(kp));
                let prot = egui::emath::Rot2::from_angle((-8.0 * (1.0 - ease(kp))).to_radians());
                let cq: Vec<Pos2> = skew_quad(cr, -10.0).iter().map(|v| cr.center() + prot * ((*v - cr.center()) * ps)).collect();
                if cell.na {
                    text(&app, &l, cx, y + 20.0, Align2::CENTER_CENTER, "—", bc(), 24.0, 0.0, G4);
                } else {
                    match cell.on {
                        Some(true) => {
                            app.add(Shape::convex_polygon(cq.iter().map(|v| *v + l.v(4.0, 4.0)).collect(), G3, Stroke::NONE));
                            app.add(Shape::convex_polygon(cq, B, Stroke::NONE));
                            app.galley(cr.center() - g.size() / 2.0, g, N);
                        }
                        Some(false) => {
                            app.add(Shape::convex_polygon(cq, Color32::TRANSPARENT, l.stroke(2.0, G3)));
                            let g = galley(&app, &l, &cell.text, bc(), 22.0, 0.0, G5);
                            app.galley(cr.center() - g.size() / 2.0, g, G5);
                        }
                        None => {
                            app.add(Shape::convex_polygon(cq, Color32::TRANSPARENT, l.stroke(2.0, B)));
                            let g = galley(&app, &l, &cell.text, bc(), 22.0, 0.0, B);
                            app.galley(cr.center() - g.size() / 2.0, g, B);
                        }
                    }
                }
                if sel && c == self.col {
                    // esquinas del cursor
                    let (x0, y0, x1, y1) = (colx(c) + 6.0, y - 5.0, colx(c) + 306.0, y + 45.0);
                    let s = l.stroke(4.0, B);
                    for (px, py, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
                        app.line_segment([l.p(px, py), l.p(px + 16.0 * sx, py)], s);
                        app.line_segment([l.p(px, py), l.p(px, py + 16.0 * sy)], s);
                    }
                }
                let hit = l.r(colx(c), y, 312.0, 40.0);
                let resp = ui.interact(hit, ui.id().with(("acc_cell", i, c)), egui::Sense::click());
                // (el ratón encima: un borde, no las esquinas del elegido)
                hover_own(&resp);
                if hov(&resp) && !cell.na && !(sel && c == self.col) {
                    app.add(Shape::closed_line(skew_quad(cr.expand(l.s(5.0)), -10.0).to_vec(), l.stroke(2.0, G4)));
                }
                if resp.clicked() {
                    self.row = i;
                    self.col = c;
                    self.zone = 0;
                    if !cell.na {
                        act = Some(Action::Toggle(i, c));
                    }
                }
            }
            if ka < 1.0 {
                app.rect_filled(l.r(90.0, y_row - 2.0, 1360.0, 44.0), 0.0, Color32::from_rgba_unmultiplied(0x0B, 0x0B, 0x0C, (255.0 * (1.0 - ka)) as u8));
                ctx.request_repaint();
            }
            y += 46.0;
        }
        // ayuda de la celda elegida
        if let Some(row) = d.rows.get(self.row) {
            text_fit(&app, &l, 104.0, 960.0, Align2::LEFT_CENTER, &format!("{} · {}", row.title.to_uppercase(), levels[self.col].0), mono(), 15.0, 2.0, B, 930.0);
            app.galley(l.p(104.0, 974.0), ayuda(&app, &l, &row.help, G5, 930.0), G5);
        }
        let (rr, _) = button(ui, &app, &l, 1100.0, 960.0, &tx("VALORES RECOMENDADOS [R]", "RECOMMENDED VALUES [R]"), false, 19.0, "acc_reset");
        if rr.clicked() {
            act = Some(Action::Reset);
        }

        // personas
        let px = 1474.0 + 300.0 * (1.0 - t);
        let ph = text(&app, &l, px, 146.0, Align2::LEFT_CENTER, &format!("{} · {}", tx("PERSONAS", "PEOPLE"), np), mono(), 14.0, 4.0, G4);
        app.line_segment([l.p(l.inv(ph.right_center()).x + 14.0, 146.0), l.p(1824.0, 146.0)], l.stroke(1.0, G3));
        if np == 0 {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(340.0);
            job.append(&tx("Aún no tienes amigos ni excepciones. Las excepciones se ponen desde la ficha de cada amigo.", "No friends or exceptions yet. Exceptions are set from each friend's page."), 0.0, egui::text::TextFormat { font_id: l.font(inter(), 16.0), color: G4, ..Default::default() });
            app.galley(l.p(px, 176.0), app.layout_job(job), G4);
        }
        let start = self.person.saturating_sub(7);
        for (k, pe) in d.people.iter().enumerate().skip(start).take(8) {
            let y = 168.0 + (k - start) as f32 * 80.0;
            let sel = self.zone == 1 && k == self.person;
            let r = l.r(px, y, 350.0, 70.0);
            let rq = skew_quad(r, -3.0).to_vec();
            app.add(Shape::convex_polygon(rq.clone(), if sel { B } else { FILA }, Stroke::NONE));
            if let Some(tex) = &pe.banner {
                if sel {
                    // fila elegida (blanca): el banner asoma en el 42 % de la derecha con corte inclinado
                    let bx = px + 350.0 * 0.58;
                    let bw = 350.0 * 0.42;
                    let cut = [l.p(bx + bw * 0.18, y), l.p(px + 360.0, y), l.p(px + 360.0, y + 70.0), l.p(bx, y + 70.0)];
                    let poly = super::persona::clip_poly(&rq, &cut);
                    super::persona::banner_poly(&app, tex, Rect::from_min_max(l.p(bx, y), l.p(px + 352.0, y + 70.0)), &poly);
                    super::persona::grad_poly(&app, &poly, l.p(bx, y), l.p(bx + bw, y), B, &[(0.0, 1.0), (0.5, 0.0)]);
                } else {
                    // el banner de fondo, oscurecido hacia la izquierda para leer el nombre
                    super::persona::banner_poly(&app, tex, r, &rq);
                    super::persona::grad_poly(&app, &rq, l.p(px, y), l.p(px + 350.0, y), FILA_B, &[(0.0, 1.0), (0.3, 0.933), (0.75, 0.333), (1.0, 0.2)]);
                }
            }
            let fg = if sel { N } else { B };
            let c = l.p(px + 40.0, y + 35.0);
            app.circle(c, l.s(26.0), if sel { N } else { B }, l.stroke(2.0, if sel { B } else { N }));
            match pe.avatar {
                Some(tex) => super::circle_image(&app, c, l.s(24.0), tex),
                None => {
                    let ini: String = pe.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    text(&app, &l, px + 40.0, y + 36.0, Align2::CENTER_CENTER, &ini, inter(), 22.0, 0.0, if sel { B } else { N });
                }
            }
            text(&app, &l, px + 80.0, y + 26.0, Align2::LEFT_CENTER, &pe.name.to_uppercase(), bc(), 24.0, 0.0, fg);
            text(&app, &l, px + 80.0, y + 50.0, Align2::LEFT_CENTER, &pe.kind.to_uppercase(), mono(), 12.0, 2.0, if sel { G3 } else if pe.banner.is_some() { G5 } else { G4 });
            if !pe.badge.is_empty() {
                let g = galley(&app, &l, &pe.badge, bc(), 15.0, 0.0, if sel { B } else { N });
                let br = l.r(px + 330.0 - g.size().x / l.scale - 14.0, y + 26.0, g.size().x / l.scale + 12.0, 20.0);
                app.rect_filled(br, 0.0, if sel { N } else { B });
                app.galley(br.center() - g.size() / 2.0, g, B);
            }
            let resp = ui.interact(r, ui.id().with(("acc_per", k)), egui::Sense::click());
            if resp.clicked() {
                self.zone = 1;
                self.person = k;
                act = Some(Action::Person(pe.name.clone()));
            }
        }
        if np > 0 {
            let g = ayuda(&app, &l, &tx("Enter en una persona: sus excepciones. Mandan sobre la tabla.", "Enter on a person: their exceptions. They override the table."), G5, 340.0);
            app.galley(l.p(px, 168.0 + (np - start).min(8) as f32 * 80.0 + 14.0), g, G5);
        }
        if back_button(ui, &app, &l, px, 970.0, &tx("[<] VOLVER A COMPARTIR", "[<] BACK TO SHARE")) {
            act = Some(Action::Back);
        }
        if let (Some((col, games)), Some(a)) = (&d.games, self.gopen) {
            if let Some(g) = self.games_dialog(ui, &l, screen, a, *col, games, &levels[*col].0) {
                act = Some(g);
            }
        }
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        act
    }

    /// Juegos que puede abrir un nivel: lista con sí/no, «todos» y «ninguno».
    #[allow(clippy::too_many_arguments)]
    fn games_dialog(&mut self, ui: &mut egui::Ui, l: &Lienzo, screen: Rect, a: Anim, col: usize, games: &[(String, String, bool)], level: &str) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let fresh = a.start.elapsed().as_secs_f32() < 0.05;
        let n = games.len();
        let mut out = None;
        if !fresh {
            let st = scroll_steps(&ctx, "acc_games");
            if (ctx.input(|i| i.key_pressed(Key::ArrowDown)) || st > 0) && self.gsel + 1 < n {
                self.gsel += 1;
                sfx::nav("mover");
            }
            if (ctx.input(|i| i.key_pressed(Key::ArrowUp)) || st < 0) && self.gsel > 0 {
                self.gsel -= 1;
                sfx::nav("mover");
            }
            if ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
                if let Some(g) = games.get(self.gsel) {
                    out = Some(Action::GameToggle(col, g.0.clone()));
                    sfx::play("interruptor");
                }
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                out = Some(Action::CloseGames);
            }
        }
        let r = l.r(510.0, 150.0, 900.0, 780.0);
        egui::Area::new(egui::Id::new("acc_games_capa")).order(egui::Order::Foreground).fixed_pos(screen.min).show(&ctx, |ui| {
            ui.set_min_size(screen.size());
            let fg = ui.painter().clone();
            dialog_box(&fg, l, screen, r, &a);
            a.tick(&ctx);
            let o = l.inv(r.min);
            text(&fg, l, o.x + 40.0, o.y + 46.0, Align2::LEFT_CENTER, &tx("JUEGOS QUE PUEDE ABRIR", "GAMES THEY CAN OPEN"), bc(), 36.0, 0.0, N);
            text(&fg, l, o.x + 40.0, o.y + 82.0, Align2::LEFT_CENTER, level, mono(), 14.0, 4.0, G3);
            if n == 0 {
                text(&fg, l, o.x + 40.0, o.y + 130.0, Align2::LEFT_CENTER, &tx("No hay juegos en este PC.", "No games on this PC."), inter(), 19.0, 0.0, G3);
            }
            let rows = 13usize;
            let start = self.gsel.saturating_sub(rows - 1);
            for (k, (id, name, ok)) in games.iter().enumerate().skip(start).take(rows) {
                let y = o.y + 110.0 + (k - start) as f32 * 44.0;
                let sel = k == self.gsel;
                let rr = l.r(o.x + 40.0, y, 820.0, 38.0);
                if sel {
                    fg.rect_filled(rr, 0.0, Color32::from_gray(215));
                }
                text(&fg, l, o.x + 60.0, y + 19.0, Align2::LEFT_CENTER, name, inter(), 19.0, 0.0, N);
                let cr = l.r(o.x + 760.0, y + 6.0, 80.0, 26.0);
                let q = skew_quad(cr, -10.0).to_vec();
                if *ok {
                    fg.add(Shape::convex_polygon(q, N, Stroke::NONE));
                } else {
                    fg.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, G4)));
                }
                let g = galley(&fg, l, &if *ok { tx("SÍ", "YES") } else { "NO".into() }, bc(), 17.0, 0.0, if *ok { B } else { G4 });
                fg.galley(cr.center() - g.size() / 2.0, g, B);
                if ui.interact(rr, ui.id().with(("acc_game", k)), egui::Sense::click()).clicked() {
                    self.gsel = k;
                    out = Some(Action::GameToggle(col, id.clone()));
                    sfx::play("interruptor");
                }
            }
            let by = o.y + 710.0;
            let (r1, w1) = button_light(ui, &fg, l, o.x + 40.0, by, &tx("TODOS", "ALL"), false, 22.0, "acc_g_all");
            let (r2, w2) = button_light(ui, &fg, l, o.x + 60.0 + w1, by, &tx("NINGUNO", "NONE"), false, 22.0, "acc_g_none");
            let (r3, _) = button_light(ui, &fg, l, o.x + 80.0 + w1 + w2, by, &tx("LISTO [ESC]", "DONE [ESC]"), true, 22.0, "acc_g_ok");
            if r1.clicked() {
                out = Some(Action::GamesAll(col, true));
            }
            if r2.clicked() {
                out = Some(Action::GamesAll(col, false));
            }
            if r3.clicked() {
                out = Some(Action::CloseGames);
            }
        });
        out
    }
}
