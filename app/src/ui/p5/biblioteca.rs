//! P-10 · Biblioteca (prototipo `l2_biblioteca.html`): ficha del juego elegido con carátula grande,
//! tira de carátulas abajo (o lista con L), pestañas Q/E, buscar con «/», añadir con N.

use super::*;
use eframe::egui;
use egui::{Align2, Key};

/// Un juego tal como lo enseña la Biblioteca.
pub struct Item {
    pub id: String,
    pub name: String,
    pub source: String,
    pub fav: bool,
    pub hidden: bool,
    pub played: u64,
    /// «hace 2 días»
    pub last: String,
    pub tex: Option<egui::TextureHandle>,
    /// Está en este PC.
    pub here: bool,
    /// Otros PCs míos donde está: (nombre, ID, encendido).
    pub on: Vec<(String, String, bool)>,
    /// De tu cuenta (Steam/Epic) pero sin instalar en ningún PC: dirección para instalarlo.
    pub install: Option<String>,
}

pub struct Data<'a> {
    pub items: &'a [Item],
    /// Pestañas por PC (la primera, este PC); vacío si solo hay este.
    pub pc_tabs: &'a [String],
    /// Cuántos juegos hay en total (para el HUD).
    pub total: usize,
    pub notices: usize,
    pub msg: String,
    pub search: &'a mut String,
    pub sort: u8,
    /// Hay juegos de tus cuentas sin instalar (pestaña NO INSTALADOS).
    pub uninstalled: usize,
}

/// Pestaña de los juegos de tus cuentas sin instalar (fuera de TODOS por defecto).
pub const TAB_NOT_INSTALLED: u8 = 200;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Play(String),
    Settings(String),
    Fav(String),
    Hide(String),
    Controls(String),
    Add,
    /// Cambiar el orden (0 favoritos/nombre, 1 recientes, 2 más jugados).
    Sort(u8),
    /// Jugar en otro de mis PCs: (ID del PC, nombre del juego).
    PlayOn(String, String),
    /// Instalarlo (abre Steam/Epic con esta dirección).
    Install(String),
}

pub struct Biblioteca {
    enter: Anim,
    pub tab: u8,
    sel: usize,
    sel_at: Anim,
    scroll: f32,
    list: bool,
    menu: Option<(Anim, usize)>,
    logo: Option<egui::TextureHandle>,
    last_id: Option<String>,
}

impl Biblioteca {
    /// Juego elegido (la Vita carga solo las carátulas que se ven, alrededor de este).
    #[cfg_attr(not(target_os = "vita"), allow(dead_code))]
    pub fn elegido(&self) -> usize {
        self.sel
    }
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Biblioteca {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.5), tab: 0, sel: 0, sel_at: Anim::new(0.5), scroll: 0.0, list: false, menu: None, logo, last_id: None }
    }

    pub fn reenter(&mut self) {
        self.enter = Anim::new(0.5);
    }

    fn select(&mut self, i: usize, n: usize) {
        if n == 0 {
            return;
        }
        let i = i.min(n - 1);
        if i != self.sel {
            self.sel = i;
            self.sel_at = Anim::new(0.5);
            sfx::nav("mover");
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: Data, input: bool) -> Option<Action> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let n = d.items.len();
        // mantener elegido el mismo juego aunque cambie la lista
        if let Some(id) = &self.last_id {
            if let Some(i) = d.items.iter().position(|g| &g.id == id) {
                self.sel = i;
            }
        }
        if n > 0 && self.sel >= n {
            self.sel = n - 1;
        }
        let mut act = None;
        let typing = ctx.text_edit_focused();
        sfx::keys(&ctx);

        // ---- teclas
        if input && !typing && self.menu.is_none() {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count());
            let next = if self.list { k(Key::ArrowDown) } else { k(Key::ArrowRight) };
            let prev = if self.list { k(Key::ArrowUp) } else { k(Key::ArrowLeft) };
            for _ in 0..next {
                self.select(self.sel + 1, n);
            }
            for _ in 0..prev {
                self.select(self.sel.saturating_sub(1), n);
            }
            match scroll_steps(&ctx, "p5_bib") {
                s if s > 0 => self.select(self.sel + 1, n),
                s if s < 0 => self.select(self.sel.saturating_sub(1), n),
                _ => {}
            }
            let mut order = tab_order(d.pc_tabs.len());
        if d.uninstalled > 0 {
            order.insert(order.len() - 1, TAB_NOT_INSTALLED);
        }
            let cur = order.iter().position(|t| *t == self.tab).unwrap_or(0);
            if k(Key::Q) > 0 {
                self.tab = order[(cur + order.len() - 1) % order.len()];
                self.sel = 0;
                self.last_id = None;
            }
            if k(Key::E) > 0 || k(Key::Tab) > 0 {
                self.tab = order[(cur + 1) % order.len()];
                self.sel = 0;
                self.last_id = None;
            }
            if k(Key::L) > 0 {
                self.list = !self.list;
                sfx::play("interruptor");
            }
            if k(Key::N) > 0 {
                act = Some(Action::Add);
            }
            if k(Key::O) > 0 {
                act = Some(Action::Sort((d.sort + 1) % 3));
                sfx::play("interruptor");
            }
            if k(Key::Slash) > 0 {
                focus_field(&ctx, "bib_buscar");
            }
            if let Some(g) = d.items.get(self.sel) {
                if k(Key::Enter) > 0 {
                    act = Some(if g.here {
                        Action::Play(g.id.clone())
                    } else if let (true, Some(u)) = (g.on.is_empty(), &g.install) {
                        Action::Install(u.clone())
                    } else {
                        let o = g.on.iter().find(|o| o.2).or(g.on.first());
                        Action::PlayOn(o.map(|o| o.1.clone()).unwrap_or_default(), g.name.clone())
                    });
                }
                if k(Key::A) > 0 && g.here {
                    act = Some(Action::Settings(g.id.clone()));
                }
                if k(Key::F) > 0 && g.here {
                    act = Some(Action::Fav(g.id.clone()));
                }
                if k(Key::M) > 0 && g.here {
                    self.menu = Some((Anim::new(0.25), 0));
                    sfx::play("abrir");
                }
            }
            if k(Key::Escape) > 0 || k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        } else if typing && ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
            ctx.memory_mut(|m| m.surrender_focus(egui::Id::new(("p5tf", "bib_buscar"))));
        }

        // ---- fondo, HUD, cabecera
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let status = if !d.msg.is_empty() {
            d.msg.clone()
        } else if en() {
            format!("LIBRARY :: {} games on this PC", d.total)
        } else {
            format!("BIBLIOTECA :: {} juegos en este PC", d.total)
        };
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        if section_header(ui, &app, &l, &tx("BIBLIOTECA", "LIBRARY"), &tx("// TUS JUEGOS", "// YOUR GAMES"), 41) {
            act = Some(Action::Back);
        }
        // TODOS · FAVORITOS · un PC por pestaña · OCULTOS (l2_biblioteca)
        let order = tab_order(d.pc_tabs.len());
        let tabs_l: Vec<String> = order.iter().map(|t| match *t {
            0 => tx("TODOS", "ALL"),
            1 => tx("FAVORITOS", "FAVORITES"),
            2 => tx("OCULTOS", "HIDDEN"),
            TAB_NOT_INSTALLED => tx(&format!("NO INSTALADOS ({})", d.uninstalled), &format!("NOT INSTALLED ({})", d.uninstalled)),
            n => d.pc_tabs.get(n as usize - 3).map(|s| s.to_uppercase()).unwrap_or_default(),
        }).collect();
        let tl: Vec<&str> = tabs_l.iter().map(|s| s.as_str()).collect();
        let shown_tab = order.iter().position(|t| *t == self.tab).unwrap_or(0);
        if let Some(t) = tabs(ui, &app, &l, 106.0, 228.0, &tl, shown_tab) {
            self.tab = order[t];
            self.sel = 0;
            self.last_id = None;
            trans::tab(&ctx);
        }
        let add_x = if d.pc_tabs.is_empty() { 700.0 } else { 690.0 + 140.0 * d.pc_tabs.len() as f32 } + if d.uninstalled > 0 { 250.0 } else { 0.0 };
        let search_x = (add_x + 250.0).max(1180.0);
        if dashed_button(ui, &app, &l, add_x, 229.0, &tx("+ AÑADIR JUEGO [N]", "+ ADD GAME [N]"), "bib_add") {
            act = Some(Action::Add);
        }
        text_field(ui, &l, search_x, 226.0, (1600.0 - search_x).max(240.0), &tx("BUSCAR", "SEARCH"), d.search, &tx("nombre del juego…  [/]", "game name…  [/]"), "bib_buscar");
        // rejilla / lista
        let vg = [tx("REJILLA", "GRID"), tx("LISTA", "LIST")];
        if let Some(v) = chips_select(ui, &app, &l, 1820.0, 230.0, &vg, self.list as usize, "bib_vista") {
            self.list = v == 1;
        }

        if n == 0 {
            let msg = match (self.tab, d.search.is_empty()) {
                (_, false) => tx("Ningún juego se llama así.", "No game is called that."),
                (1, _) => tx("Aún no tienes favoritos: elige un juego y pulsa F.", "No favorites yet: pick a game and press F."),
                (2, _) => tx("No hay juegos ocultos.", "No hidden games."),
                _ => tx("No hemos encontrado juegos. Pulsa N para añadir uno o abre tu launcher (Steam, Epic…) una vez.", "No games found. Press N to add one or open your launcher (Steam, Epic…) once."),
            };
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(900.0);
            job.append(&msg, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 28.0), color: G5, ..Default::default() });
            app.galley(l.p(110.0, 400.0), app.layout_job(job), G5);
            keys_help(&app, &l, &[("Q E", &tx("pestaña", "tab")), ("N", &tx("añadir", "add")), ("/", &tx("buscar", "search")), ("ESC", &tx("volver", "back"))]);
            return act;
        }
        self.last_id = d.items.get(self.sel).map(|g| g.id.clone());
        let g = &d.items[self.sel];

        // ---- ficha del juego elegido
        let el = self.enter.start.elapsed().as_secs_f32();
        let fi = if reduce_motion() { 1.0 } else { ease(((el - 0.15) / 0.35).clamp(0.0, 1.0)) };
        let fy = 80.0 * (1.0 - fi);
        let (fx, ftw, title_px) = if self.list { (900.0, 560.0, 64.0) } else { (106.0, 1100.0, 92.0) };
        let fy0 = if self.list { 300.0 } else { 320.0 } + fy;
        // chip «● EN ESTE PC · STEAM»
        let chip_t = if g.here {
            format!("●  {} · {}", tx("EN ESTE PC", "ON THIS PC"), g.source.to_uppercase())
        } else if g.on.is_empty() && g.install.is_some() {
            format!("○  {} · {}", tx("NO INSTALADO", "NOT INSTALLED"), g.source.to_uppercase())
        } else {
            format!("●  {} {}", tx("INSTALADO EN", "INSTALLED ON"), g.on.first().map(|o| o.0.to_uppercase()).unwrap_or_default())
        };
        let gc = galley(&app, &l, &chip_t, inter(), 20.0, 0.0, N);
        let cr = l.r(fx, fy0, gc.size().x / l.scale + 34.0, 32.0);
        let cq = vec![cr.left_top(), cr.right_top(), pos2(cr.right() - l.s(14.0), cr.bottom()), cr.left_bottom()];
        app.add(Shape::convex_polygon(cq, B, Stroke::NONE));
        app.galley(pos2(cr.left() + l.s(12.0), cr.center().y - gc.size().y / 2.0), gc.clone(), N);
        app.galley(pos2(cr.left() + l.s(12.6), cr.center().y - gc.size().y / 2.0), gc, N);
        // título enorme (Inter engordada), recortado al ancho de la ficha
        // (l2_biblioteca #ftit: 92 px, 10 px bajo la etiqueta; si no cabe se reduce y, como mucho, en dos líneas)
        let name = g.name.to_uppercase();
        let fit = |px: f32| galley(&app, &l, &name, inter(), px, -3.0, B).size().x / l.scale <= ftw - 10.0;
        let mut px = title_px;
        while px > title_px * 0.6 && !fit(px) {
            px -= 2.0;
        }
        let gt = if fit(px) {
            galley(&app, &l, &name, inter(), px, -3.0, B)
        } else {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = l.s(ftw - 10.0);
            job.wrap.max_rows = 2;
            job.append(&name, 0.0, egui::text::TextFormat { font_id: l.font(inter(), px), color: B, extra_letter_spacing: l.s(-3.0), line_height: Some(l.s(px * 0.98)), ..Default::default() });
            app.layout_job(job)
        };
        let th = gt.size().y / l.scale;
        let ty = fy0 + 34.0;
        let tclip = app.with_clip_rect(l.r(fx - 10.0, ty - 6.0, ftw + 20.0, th + 12.0).intersect(app.clip_rect()));
        for k in 0..=5 {
            tclip.galley(l.p(fx + 0.6 * k as f32, ty), gt.clone(), B);
        }
        // horas jugadas en letras recortadas + descripción
        let hy = ty + th - px * 0.1;
        let hours = format!("{}H", g.played / 3600);
        let hw = cut_title(&app, &l, fx, hy + 70.0, &hours, 66.0, 7 + g.played % 13);
        text(&app, &l, fx + hw + 10.0, hy + 66.0, Align2::LEFT_BOTTOM, &tx("JUGADAS", "PLAYED"), mono(), 15.0, 2.0, G4);
        let desc = if g.last.is_empty() && g.played > 0 { tx("Horas de su plataforma. Aún no lo has abierto con Bridge;Gate.", "Hours from its platform. Not opened with Bridge;Gate yet.") } else if g.last.is_empty() { tx("Aún no lo has jugado con Bridge;Gate.", "Not played with Bridge;Gate yet.") } else { tx(&format!("Última partida {}.", g.last), &format!("Last played {}.", g.last)) };
        let dx = if self.list { fx } else { fx + hw + 120.0 };
        let dy = if self.list { hy + 90.0 } else { hy + 20.0 };
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = l.s(500.0);
        job.append(&desc, 0.0, egui::text::TextFormat { font_id: l.font(inter(), 20.0), color: G5, line_height: Some(l.s(27.0)), ..Default::default() });
        app.galley(l.p(dx, dy), app.layout_job(job), G5);
        // botones
        let by = if self.list { dy + 80.0 } else { hy + 110.0 };
        let bpx = if self.list { 22.0 } else { 28.0 };
        let mut bx = fx;
        if g.here {
            let (r1, w1) = button(ui, &app, &l, bx, by, &tx("JUGAR AQUÍ", "PLAY HERE"), true, bpx, "bib_jugar");
            if r1.clicked() {
                act = Some(Action::Play(g.id.clone()));
            }
            bx += w1 + 22.0;
        }
        // jugar en otro PC (el primero encendido donde esté)
        if let Some((label, id, _)) = g.on.iter().find(|o| o.2).or(g.on.first()) {
            let (rp, wp) = button(ui, &app, &l, bx, by, &tx(&format!("JUGAR EN {}", label.to_uppercase()), &format!("PLAY ON {}", label.to_uppercase())), !g.here, bpx, "bib_jugar_en");
            if rp.clicked() {
                act = Some(Action::PlayOn(id.clone(), g.name.clone()));
            }
            bx += wp + 22.0;
        }
        if let (true, Some(u)) = (!g.here && g.on.is_empty(), &g.install) {
            let (ri, wi) = button(ui, &app, &l, bx, by, &tx(&format!("INSTALAR CON {}", g.source.to_uppercase()), &format!("INSTALL WITH {}", g.source.to_uppercase())), true, bpx, "bib_instalar");
            if ri.clicked() {
                act = Some(Action::Install(u.clone()));
            }
            bx += wi + 22.0;
        }
        if g.here {
            let (r2, w2) = button(ui, &app, &l, bx, by, &tx("AJUSTES DEL JUEGO [A]", "GAME SETTINGS [A]"), false, bpx, "bib_aj");
            if r2.clicked() {
                act = Some(Action::Settings(g.id.clone()));
            }
            bx += w2 + 22.0;
        }

        if self.list {
            self.list_view(ui, &app, &l, &d.items);
        } else {
            // ---- carátula grande con su etiqueta y número
            let st = self.sel_at.tick(&ctx);
            // cambio de juego (l2_biblioteca «coloca», 500 ms): entra girando desde la derecha
            let k = if reduce_motion() { 1.0 } else { st };
            let hero_rot = 4.0 + (1.0 - k) * 4.0;
            let hc = pos2(60.0 + 1800.0 - 170.0 - 170.0 + 60.0 * (1.0 - k), 50.0 + 225.0 + 210.0);
            let hs = 0.96 + 0.04 * k;
            cover(&app, &l, hc, 340.0 * hs, 420.0 * hs, hero_rot, 8.0, true, g.tex.as_ref(), &g.name, 0.2 + 0.8 * k);
            tag(&app, &l, hc.x + 70.0, hc.y - 150.0, &g.source.to_uppercase(), bc(), 26.0, -8.0, true, 4.0);
            if !g.here && g.on.is_empty() && g.install.is_some() {
                tag(&app, &l, hc.x - 150.0, hc.y + 190.0, &tx("NO INSTALADO", "NOT INSTALLED"), bc(), 24.0, 6.0, false, 4.0);
            }
            let num = format!("{:02}", self.sel + 1);
            big_number(&app, &l, hc.x - 330.0, hc.y - 250.0, &num, 120.0);
            // tira y contador
            let ty = 50.0 + 672.0;
            app.rect_filled(l.r(106.0, ty, 1708.0, 4.0), 0.0, B);
            let sorts = [tx("orden: favoritos", "sort: favorites"), tx("orden: recientes", "sort: recent"), tx("orden: más jugados", "sort: most played")];
            text(&app, &l, 106.0, ty - 8.0, Align2::LEFT_BOTTOM, &format!("// {:02} / {:02} · ← → · {} [O]", self.sel + 1, n, sorts[d.sort as usize % 3]), mono(), 15.0, 3.0, G4);
            if let Some(id) = self.strip(ui, &app, &l, &d.items, &ctx) {
                act = Some(Action::Play(id));
            }
        }

        // ---- menú «más opciones»
        if let Some(a) = self.more_menu(ui, &l, screen, g) {
            act = Some(a);
        }
        keys_help(&app, &l, &[(if self.list { "↑↓" } else { "← →" }, &tx("elegir", "pick")), ("ENTER", &tx("jugar", "play")), ("A", &tx("ajustes", "settings")), ("L", &tx("vista", "view")), ("ESC", &tx("volver", "back"))]);
        // (lo elegido con el ratón en esta pasada manda en la siguiente)
        self.last_id = d.items.get(self.sel).map(|g| g.id.clone());
        if !self.enter.done() {
            ctx.request_repaint();
        }
        if !input {
            return None;
        }
        act
    }

    /// Tira de carátulas (la elegida a la izquierda, con las esquinas del cursor).
    fn strip(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, items: &[Item], ctx: &egui::Context) -> Option<String> {
        let mut play = None;
        // desplazamiento suave hacia la elegida
        let target = self.sel as f32;
        let dt = ctx.input(|i| i.stable_dt).min(0.1);
        let k = if reduce_motion() { 1.0 } else { 1.0 - (-dt * 9.0).exp() };
        self.scroll += (target - self.scroll) * k;
        if (target - self.scroll).abs() > 0.002 {
            ctx.request_repaint();
        } else {
            self.scroll = target;
        }
        let el = self.enter.start.elapsed().as_secs_f32();
        let base_y = 50.0 + 690.0 + 20.0 + 100.0;
        let first = (self.scroll.floor() as isize - 1).max(0) as usize;
        for i in first..items.len().min(first + 12) {
            let x = 60.0 + 46.0 + 90.0 + (i as f32 - self.scroll) * 190.0;
            if x > 60.0 + 1800.0 + 120.0 {
                break;
            }
            let g = &items[i];
            let on = i == self.sel;
            // entrada desde la derecha
            let ti = ((el - i.saturating_sub(first) as f32 * 0.04) / 0.4).clamp(0.0, 1.0);
            let ex = if reduce_motion() { 0.0 } else { 900.0 * (1.0 - ease(ti)) };
            let c = pos2(x + ex, base_y);
            let (w, h, rot, dim) = if on { (165.0, 220.0, -4.0, 1.0) } else { (150.0, 200.0, 0.0, 0.62) };
            if on && !ctx.text_edit_focused() {
                // (mando: ← → los juegos; ↑ a los botones de la ficha)
                own_list(OwnList { vertical: false, horizontal: true, anchor: l.r(c.x - w / 2.0, c.y - h / 2.0, w, h), first: i == 0, last: i + 1 == items.len() });
            }
            cover(p, l, c, w, h, rot, 5.0, on, g.tex.as_ref(), &g.name, dim);
            tag(p, l, c.x - w / 2.0 - 6.0, c.y + h / 2.0 - 4.0, &g.source.to_uppercase(), mono(), 14.0, -4.0, false, 2.0);
            if g.fav {
                tag(p, l, c.x + w / 2.0 - 40.0, c.y - h / 2.0 - 18.0, "FAV", bc(), 18.0, 12.0, true, 3.0);
            }
            if !g.here && g.on.is_empty() && g.install.is_some() {
                tag(p, l, c.x - w / 2.0 + 4.0, c.y - h / 2.0 + 8.0, &tx("NO INSTALADO", "NOT INSTALLED"), mono(), 12.0, -4.0, false, 2.0);
            }
            let r = Rect::from_center_size(l.p(c.x, c.y), l.v(w, h));
            let resp = ui.interact(r, ui.id().with(("bib_car", i)), egui::Sense::click());
            if resp.double_clicked() || (resp.clicked() && on) {
                // segundo clic (o doble clic) en la elegida = jugar, como Enter
                play = Some(g.id.clone());
            } else if resp.clicked() {
                self.select(i, items.len());
            }
            if resp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if on {
                // esquinas del cursor
                let m = geom::Af { a: l.scale, b: 0.0, c: 0.0, d: l.scale, e: l.origin.x, f: l.origin.y }.then(geom::Af::translate(c.x, c.y)).then(geom::Af::rotate(-4.0));
                let (x0, y0, x1, y1) = (-w / 2.0 - 24.0, -h / 2.0 - 14.0, w / 2.0 + 26.0, h / 2.0 + 34.0);
                for (shade, off) in [(Color32::from_rgb(0x5A, 0x5A, 0x60), 6.0), (B, 0.0)] {
                    for (cx, cy, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x0, y1, 1.0, -1.0), (x1, y1, -1.0, -1.0)] {
                        let cx = cx + off;
                        let cy = cy + off;
                        geom::fill(p, &[m.t(cx, cy), m.t(cx + 34.0 * sx, cy), m.t(cx + 34.0 * sx, cy + 5.0 * sy), m.t(cx, cy + 5.0 * sy)], shade);
                        geom::fill(p, &[m.t(cx, cy), m.t(cx + 5.0 * sx, cy), m.t(cx + 5.0 * sx, cy + 34.0 * sy), m.t(cx, cy + 34.0 * sy)], shade);
                    }
                }
            }
        }
        // salida por la derecha: las carátulas se funden con el fondo
        let fr = Rect::from_min_max(l.p(1860.0 - 150.0, base_y - 150.0), l.p(1860.0, base_y + 150.0));
        let mut m = egui::Mesh::default();
        m.colored_vertex(fr.left_top(), Color32::TRANSPARENT);
        m.colored_vertex(fr.right_top(), N);
        m.colored_vertex(fr.right_bottom(), N);
        m.colored_vertex(fr.left_bottom(), Color32::TRANSPARENT);
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        p.add(Shape::mesh(m));
        play
    }

    /// Vista de lista (L): filas negras con muesca; la elegida, blanca y desplazada.
    fn list_view(&mut self, ui: &egui::Ui, p: &Painter, l: &Lienzo, items: &[Item]) {
        let top = 50.0 + 290.0;
        let rows = 9usize;
        let start = self.sel.saturating_sub(rows / 2).min(items.len().saturating_sub(rows));
        for (k, i) in (start..items.len().min(start + rows)).enumerate() {
            let g = &items[i];
            let on = i == self.sel;
            let x = 60.0 + 46.0 + if on { 24.0 } else { 0.0 };
            let y = top + k as f32 * 72.0;
            let (w, h) = (700.0, 64.0);
            let r = l.r(x, y, w, h);
            if on && !ui.ctx().text_edit_focused() {
                own_list(OwnList { vertical: true, horizontal: false, anchor: r, first: i == 0, last: i + 1 == items.len() });
            }
            let pts = [(0.03, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.02, 0.7), (0.0, 0.45), (0.025, 0.22)];
            let poly: Vec<Pos2> = pts.iter().map(|(a, b)| l.p(x + a * w, y + b * h)).collect();
            geom::fill(p, &poly, if on { B } else { Color32::BLACK });
            let fg = if on { N } else { B };
            let gn = galley(p, l, &g.name, inter(), 26.0, 0.0, fg);
            let clip = p.with_clip_rect(l.r(x + 40.0, y, 430.0, h));
            for k2 in 0..3 {
                clip.galley(pos2(r.left() + l.s(40.0 + 0.6 * k2 as f32), r.center().y - gn.size().y / 2.0), gn.clone(), fg);
            }
            let src = if !g.here && g.on.is_empty() && g.install.is_some() { format!("{} · {}", tx("NO INSTALADO", "NOT INSTALLED"), g.source.to_uppercase()) } else { g.source.to_uppercase() };
            text(p, l, x + w - 130.0, y + h / 2.0, Align2::RIGHT_CENTER, &src, mono(), 15.0, 1.0, if on { G3 } else { G4 });
            text(p, l, x + w - 26.0, y + h / 2.0, Align2::RIGHT_CENTER, &format!("{}H", g.played / 3600), bc(), 24.0, 0.0, if on { G3 } else { G5 });
            let resp = ui.interact(r, ui.id().with(("bib_fila", i)), egui::Sense::click());
            if resp.clicked() {
                self.select(i, items.len());
            }
        }
    }

    /// «Más opciones del juego»: favorito, controles para otros jugadores, ocultar/mostrar.
    fn more_menu(&mut self, ui: &egui::Ui, l: &Lienzo, screen: Rect, g: &Item) -> Option<Action> {
        let (a, sel) = self.menu.as_mut()?;
        let a = *a;
        let ctx = ui.ctx().clone();
        let opts = [
            if g.fav { tx("QUITAR DE FAVORITOS", "REMOVE FROM FAVORITES") } else { tx("AÑADIR A FAVORITOS", "ADD TO FAVORITES") },
            tx("CONTROLES PARA OTROS JUGADORES", "CONTROLS FOR OTHER PLAYERS"),
            if g.hidden { tx("MOSTRAR DE NUEVO", "SHOW AGAIN") } else { tx("OCULTAR DE LA BIBLIOTECA", "HIDE FROM THE LIBRARY") },
            tx("AJUSTES DEL JUEGO", "GAME SETTINGS"),
        ];
        // (el fotograma en que se abre, la M que lo abrió no lo cierra)
        let fresh = a.start.elapsed().as_secs_f32() < 0.05;
        let (down, up, enter, esc) = ctx.input(|i| (i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowUp), i.key_pressed(Key::Enter) && !fresh, (i.key_pressed(Key::Escape) || i.key_pressed(Key::M)) && !fresh));
        let st = scroll_steps(&ctx, "bib_menu");
        if down || st > 0 {
            *sel = (*sel + 1) % opts.len();
            sfx::nav("mover");
        }
        if up || st < 0 {
            *sel = (*sel + opts.len() - 1) % opts.len();
            sfx::nav("mover");
        }
        let mut choose = enter.then_some(*sel);
        let cur = *sel;
        let fg = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("bib_menu_capa")));
        let r = l.r(560.0, 330.0, 800.0, 400.0);
        dialog_box(&fg, l, screen, r, &a);
        a.tick(&ctx);
        let o = l.inv(r.min);
        let oy = o.y + 40.0 * (1.0 - a.t());
        text(&fg, l, o.x + 40.0, oy + 26.0, Align2::LEFT_TOP, &g.name.to_uppercase(), bc(), 40.0, 0.0, N);
        for (i, lab) in opts.iter().enumerate() {
            let rr = l.r(o.x + 40.0 + i as f32 * 10.0, oy + 100.0 + i as f32 * 66.0, 680.0, 52.0);
            let q = skew_quad(rr, -10.0).to_vec();
            if i == cur {
                fg.add(Shape::convex_polygon(q, N, Stroke::NONE));
            } else {
                fg.add(Shape::convex_polygon(q, Color32::TRANSPARENT, l.stroke(2.0, N)));
            }
            let gg = galley(&fg, l, lab, bc(), 24.0, 0.0, if i == cur { B } else { N });
            fg.galley(pos2(rr.left() + l.s(24.0), rr.center().y - gg.size().y / 2.0), gg, B);
            let resp = ui.interact(rr, ui.id().with(("bib_menu_op", i)), egui::Sense::click());
            if resp.hovered() && ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                self.menu.as_mut().unwrap().1 = i;
            }
            if resp.clicked() {
                choose = Some(i);
            }
        }
        if esc {
            self.menu = None;
            sfx::play("cerrar");
            return None;
        }
        let c = choose?;
        self.menu = None;
        Some(match c {
            0 => Action::Fav(g.id.clone()),
            1 => Action::Controls(g.name.clone()),
            2 => Action::Hide(g.id.clone()),
            _ => Action::Settings(g.id.clone()),
        })
    }
}

/// Orden de las pestañas: todos, favoritos, cada PC (3, 4, …), ocultos. Sin otros PCs, sin pestañas de PC.
fn tab_order(pcs: usize) -> Vec<u8> {
    let mut v = vec![0, 1];
    if pcs >= 2 {
        v.extend((0..pcs as u8).map(|i| 3 + i));
    }
    v.push(2);
    v
}
