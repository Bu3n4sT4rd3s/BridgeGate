//! P-70 · Ajustes (prototipo `q2_ajustes.html`): título recortado, 7 pestañas (Q/E), la lista de
//! ajustes a la izquierda y una vista previa con la explicación del elegido a la derecha.

use super::form::{Ev, Form, Row};
use super::*;
use eframe::egui;
use egui::{Align2, Key};

/// Orden en pantalla de las pestañas (índices de [`TABS`]): Interfaz, Jugar, Compartir, Avisos,
/// Atajos, Cuenta, Avanzado (el usuario no quería empezar por Cuenta).
pub const ORDER: [usize; 7] = [1, 2, 3, 5, 4, 0, 6];

/// Frase de la franja de cada pestaña.
fn tab_desc(tab: usize, sub: &str) -> String {
    let es = ["Usuario, contraseña y seguridad de la cuenta.", "Tema, idioma y todos los sonidos.", "Cómo se ve y se juega cuando entras en otro PC.", "Quién puede usar este PC y cómo, y las reglas de las salas.", "Atajos de teclado mientras juegas.", "Qué avisos te salen en Windows.", "Ayuda, comprobaciones y tickets de soporte."];
    let en_ = ["Username, password and account security.", "Theme, language and every sound.", "How it looks and plays when you join another PC.", "Who can use this PC and how, and room rules.", "Keyboard shortcuts while you play.", "Which notices Windows shows you.", "Help, checks and support tickets."];
    let _ = sub;
    if en() { en_[tab.min(6)].to_string() } else { es[tab.min(6)].to_string() }
}

/// Posición en pantalla (0..7) de la pestaña `tab`.
pub fn pos_of(tab: usize) -> usize {
    ORDER.iter().position(|t| *t == tab).unwrap_or(0)
}

pub const TABS: [(&str, &str, &str, &str); 7] = [
    ("CUENTA", "ACCOUNT", "SEGURIDAD", "SECURITY"),
    ("INTERFAZ", "INTERFACE", "ASPECTO Y SONIDO", "LOOK & SOUND"),
    ("JUGAR", "PLAY", "EN OTRO PC", "ON ANOTHER PC"),
    ("COMPARTIR", "SHARE", "ESTE PC", "THIS PC"),
    ("ATAJOS", "SHORTCUTS", "TECLADO", "KEYBOARD"),
    ("AVISOS", "NOTICES", "NOTIFIC.", "NOTIFIC."),
    ("AVANZADO", "ADVANCED", "AYUDA", "HELP"),
];

pub struct Data<'a> {
    pub tab: usize,
    pub user: String,
    pub notices: usize,
    pub msg: Option<(String, bool)>,
    /// La combinación actual del atajo elegido.
    pub atajo: &'a str,
    /// El tema de color puesto.
    pub tema: &'a str,
    /// Clave de cada fila y su valor de serie (posición en las opciones, o 0/1), si lo tiene.
    pub keys: &'a [String],
    pub serie: &'a [Option<usize>],
    /// Si se está esperando una combinación (atajos): no se mueve la lista.
    pub capturing: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Back,
    Tab(usize),
    /// R = valor por defecto de la fila elegida
    Reset(usize),
    /// Supr = quitar (atajos)
    Remove(usize),
}

pub struct Ajustes {
    enter: Anim,
    tab_at: Anim,
    pub forms: Vec<Form>,
    logo: Option<egui::TextureHandle>,
}

fn tx(es: &str, en_: &str) -> String {
    if en() { en_.to_string() } else { es.to_string() }
}

impl Ajustes {
    pub fn new(ctx: &egui::Context) -> Self {
        let logo = image::load_from_memory(include_bytes!("../../../assets/p5/logo.png")).ok().map(|i| {
            let i = i.to_rgba8();
            ctx.load_texture("p5_logo", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), super::TEX)
        });
        Self { enter: Anim::new(0.45), tab_at: Anim::new(0.3), forms: (0..7).map(|i| { let mut f = Form::new(&format!("ajustes{i}")); f.aparte = true; f }).collect(), logo }
    }

    pub fn sel(&self, tab: usize) -> usize {
        self.forms[tab.min(6)].sel
    }

    /// La fila de la que se enseña la vista previa.
    pub fn mira(&self, tab: usize) -> usize {
        let f = &self.forms[tab.min(6)];
        f.encima.unwrap_or(f.sel)
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, d: &Data, rows: &mut [Row], input: bool) -> (Option<Action>, Option<(usize, Ev)>) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let l = Lienzo::fit(screen);
        let p = ui.painter_at(screen);
        let mut act = None;
        sfx::keys(&ctx);
        let typing = ctx.text_edit_focused();
        let free = input && !typing && !d.capturing;
        if free {
            let k = |key: Key| ctx.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::Key { key: kk, pressed: true, .. } if *kk == key)).count()) as isize;
            let n = k(Key::E) - k(Key::Q);
            if n != 0 {
                let t = ORDER[(pos_of(d.tab) as isize + n).rem_euclid(7) as usize];
                self.tab_at = Anim::new(0.3);
                sfx::nav("pestana");
                trans::settle(0.35);
                act = Some(Action::Tab(t));
            }
            if k(Key::R) > 0 {
                act = Some(Action::Reset(self.forms[d.tab].sel));
            }
            if k(Key::Delete) > 0 {
                act = Some(Action::Remove(self.forms[d.tab].sel));
            }
            if k(Key::Escape) + k(Key::Backspace) > 0 {
                act = Some(Action::Back);
            }
        }
        frame(&p, &l, screen);
        let app = p.with_clip_rect(app_rect(&l));
        let el = self.enter.start.elapsed().as_secs_f32();
        let t = if reduce_motion() { 1.0 } else { ease((el / 0.45).clamp(0.0, 1.0)) };
        let (tn_es, tn_en, ..) = TABS[d.tab];
        let sel_title = rows.get(self.forms[d.tab].sel).map(|r| r.texts().0.to_lowercase()).unwrap_or_default();
        let status = format!("{} :: {} · {}", tx("AJUSTES", "SETTINGS"), if en() { tn_en } else { tn_es }.to_lowercase(), sel_title);
        let clicks = hud(ui, &app, &l, &Hud { logo: self.logo.as_ref(), status: &status, notices: d.notices, sfx_on: sfx::on() });
        if clicks.sfx {
            sfx::set_on(!sfx::on());
        }
        // título recortado y pestañas
        let tw = 124.0 + cut_title(&app, &l, 124.0 - 200.0 * (1.0 - t), 232.0, &tx("AJUSTES", "SETTINGS"), 64.0, 41);
        // chips «Q» y «E» a los lados de las pestañas (como en Biblioteca)
        let key = |x: f32, k: &str| -> f32 {
            let Some(k) = key_cap(k) else { return x };
            let g = galley(&app, &l, &k, mono(), 15.0, 0.0, N);
            let r = Rect::from_min_size(l.p(x, 186.0) - vec2(0.0, g.size().y / 2.0 + l.s(2.0)), g.size() + l.v(16.0, 4.0));
            app.rect_filled(r, 0.0, G5);
            app.galley(r.min + l.v(8.0, 2.0), g, N);
            x + r.width() / l.scale
        };
        let mut x = key(tw.max(380.0) + 26.0, "Q") + 14.0;
        // (zz3 ?p=6: número pequeño encima y el nombre; el subtítulo, en una franja debajo)
        let mut hover_tab: Option<usize> = None;
        for (pos, &i) in ORDER.iter().enumerate() {
            let (a_es, a_en, ..) = TABS[i];
            let on = i == d.tab;
            let g = galley(&app, &l, if en() { a_en } else { a_es }, bc(), if on { 27.0 } else { 24.0 }, 0.0, if on { N } else { G5 });
            let w = g.size().x / l.scale + 36.0;
            let r = l.r(x, 148.0, w, 62.0);
            let resp = ui.interact(r, ui.id().with(("aj_tab", i)), egui::Sense::click());
            let hov = resp.hovered() && !on;
            if resp.hovered() {
                hover_tab = Some(i);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            let q = skew_quad(r, -12.0).to_vec();
            if on {
                app.add(Shape::convex_polygon(q.iter().map(|v| *v + l.v(6.0, 6.0)).collect(), G3, Stroke::NONE));
                app.add(Shape::convex_polygon(q, B, Stroke::NONE));
            } else {
                app.line_segment([l.p(x + 10.0, 208.0), l.p(x + w - 10.0, 208.0)], l.stroke(3.0, if hov { G5 } else { G3 }));
            }
            text(&app, &l, x + 18.0, 162.0, Align2::LEFT_CENTER, &format!("{:02}", pos + 1), mono(), 12.0, 3.0, if on { G3 } else { G4 });
            let col = if on { N } else if hov { B } else { G5 };
            let g = galley(&app, &l, if en() { a_en } else { a_es }, bc(), if on { 27.0 } else { 24.0 }, 0.0, col);
            app.galley(pos2(r.left() + l.s(16.0), r.top() + l.s(26.0)), g, col);
            if resp.clicked() && !on {
                self.tab_at = Anim::new(0.3);
                sfx::nav("pestana");
                trans::settle(0.35);
                act = Some(Action::Tab(i));
            }
            x += w + 6.0;
        }
        // franja con el subtítulo de la elegida (o de la que tiene el ratón)
        {
            let ti = hover_tab.unwrap_or(d.tab);
            let (a_es, a_en, b_es, b_en) = TABS[ti];
            let sx = tw.max(380.0) + 26.0;
            app.line_segment([l.p(sx - 6.0, 256.0), l.p(1830.0, 256.0)], l.stroke(2.0, G3));
            let _ = (a_es, a_en);
            text_fit(&app, &l, sx + 4.0, 236.0, Align2::LEFT_CENTER, &tab_desc(ti, if en() { b_en } else { b_es }), inter(), 20.0, 0.0, G5, 1800.0 - sx);
        }
        key(x + 6.0, "E");

        // lista
        let ta = self.tab_at.tick(&ctx);
        let lx = 120.0 - 60.0 * (1.0 - ta);
        let ev = self.forms[d.tab].ui(ui, &l, lx, 276.0, 994.0, 670.0, rows, input && !d.capturing);
        if let Some((m, err)) = &d.msg {
            text(&app, &l, 1130.0, 990.0, Align2::LEFT_CENTER, m, inter(), 17.0, 0.0, if *err { B } else { G5 });
        }

        // a la derecha, la fila elegida o la que tiene el ratón encima: qué cambia y su ayuda entera
        let form = &self.forms[d.tab];
        let i = form.encima.unwrap_or(form.sel);
        let key = d.keys.get(i).map(|s| s.as_str()).unwrap_or("");
        let (title, help) = rows.get(i).map(|r| r.texts()).unwrap_or(("", ""));
        let help = if d.tab == 4 && help.is_empty() { tx("Enter y pulsa la combinación (vale un botón del ratón). Supr la quita. Funciona en la ventana del juego y al juego no le llega.", "Enter and press the combination (a mouse button works). Del removes it. It works in the game window and the game doesn't get it.") } else { help.to_string() };
        #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
        let help = crate::textos::adaptar(&help).into_owned();
        let px = 1170.0 + 300.0 * (1.0 - t);
        let card = [l.p(px, 290.0), l.p(px + 640.0, 302.0), l.p(px + 626.0, 766.0), l.p(px - 12.0, 754.0)];
        geom::fill(&app, &card.map(|v| v + l.v(14.0, 14.0)), G3);
        geom::fill(&app, &card, N);
        geom::line(&app, &card, true, l.stroke(5.0, B));
        let previa = super::previa::tiene(key) || d.tab == 0;
        text(&app, &l, px + 26.0, 318.0, Align2::LEFT_CENTER, &if previa { tx("// VISTA PREVIA", "// PREVIEW") } else { tx("// AYUDA", "// HELP") }, mono(), 14.0, 4.0, G4);
        if previa {
            if d.tab == 0 {
                // tarjeta del usuario
                let cr = [l.p(px + 70.0, 380.0), l.p(px + 580.0, 390.0), l.p(px + 574.0, 590.0), l.p(px + 62.0, 580.0)];
                geom::fill(&app, &cr, Color32::from_rgb(0x1A, 0x1A, 0x1E));
                geom::line(&app, &cr, true, l.stroke(4.0, B));
                app.circle_filled(l.p(px + 156.0, 482.0), l.s(60.0), B);
                let letter: String = d.user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                text(&app, &l, px + 156.0, 484.0, Align2::CENTER_CENTER, &letter, inter(), 60.0, 0.0, N);
                // (el nombre se encoge para no salirse de la tarjeta)
                let name = d.user.to_uppercase();
                let g = galley(&app, &l, &name, inter(), 46.0, -1.0, B);
                let fit = (320.0 / (g.size().x / l.scale).max(1.0)).min(1.0);
                text(&app, &l, px + 240.0, 470.0, Align2::LEFT_CENTER, &name, inter(), 46.0 * fit, -1.0, B);
                let g = ayuda(&app, &l, &tx("Tus amigos te añaden con este nombre.", "Friends add you with this name."), G5, 540.0);
                app.galley(l.p(px + 70.0, 630.0), g, G5);
            } else {
                super::previa::dibuja(&app, &l, px + 14.0, 330.0, key, rows, d.keys, d.atajo, d.tema);
            }
            // (el nombre se encoge si no cabe)
            let w = galley(&app, &l, title, inter(), 34.0, -1.0, B).size().x / l.scale;
            text_fit(&app, &l, px + 4.0, 812.0, Align2::LEFT_CENTER, title, inter(), 34.0 * (620.0 / w.max(1.0)).min(1.0), -1.0, B, 640.0);
            let g = ayuda(&app, &l, &help, G5, 630.0);
            let fin = 836.0 + g.size().y / l.scale;
            app.galley(l.p(px + 4.0, 836.0), g, G5);
            // valor de ahora y de serie
            let val = |i: usize, de: Option<usize>| -> String {
                match rows.get(i) {
                    Some(Row::Chips { opts, cur, .. }) => opts.get(de.unwrap_or(*cur)).cloned().unwrap_or_default(),
                    Some(Row::Switch { on, .. }) => if de.map(|d| d == 1).unwrap_or(*on) { tx("SÍ", "YES") } else { "NO".into() },
                    Some(Row::Button { label, .. }) if key.starts_with("sc:") || key == "colores" => label.clone(),
                    _ => String::new(),
                }
            };
            let ahora = val(i, None);
            if !ahora.is_empty() {
                let y = (fin + 26.0).max(930.0);
                let r = text(&app, &l, px + 4.0, y, Align2::LEFT_CENTER, &tx("AHORA ", "NOW "), mono(), 15.0, 2.0, G5);
                let r = text(&app, &l, l.inv(r.right_center()).x, y, Align2::LEFT_CENTER, &ahora, mono(), 15.0, 2.0, B);
                let x = l.inv(r.right_center()).x;
                let cola = match d.serie.get(i).copied().flatten() {
                    Some(s) => { let s = val(i, Some(s)); if s == ahora { tx(" · DE SERIE", " · DEFAULT") } else { tx(&format!(" · DE SERIE {s} · R LO DEVUELVE"), &format!(" · DEFAULT {s} · R RESTORES IT")) } }
                    None if key.starts_with("sc:") => tx(" · R LO DEVUELVE", " · R RESTORES IT"),
                    None => String::new(),
                };
                text_fit(&app, &l, x, y, Align2::LEFT_CENTER, &cola, mono(), 15.0, 2.0, G5, 1826.0 - x);
            }
        } else {
            let g = galley_wrap(&app, &l, &title.to_uppercase(), bc(), 56.0, 0.0, B, 560.0, 3);
            let y = 344.0 + g.size().y / l.scale + 16.0;
            app.galley(l.p(px + 26.0, 344.0), g, B);
            let mut job = egui::text::LayoutJob::simple(help, l.font(inter(), 27.0), B, l.s(570.0));
            for s in &mut job.sections {
                s.format.line_height = Some(s.format.font_id.size * 1.45);
            }
            app.galley(l.p(px + 26.0, y), app.layout_job(job), B);
        }

        if back_button(ui, &app, &l, 108.0, 976.0, &tx("[<] VOLVER", "[<] BACK")) && free {
            act = Some(Action::Back);
        }
        // (en la Vita y los móviles la R es un botón a la vista: solo si la fila tiene algo que devolver)
        #[cfg(any(target_os = "vita", target_os = "android", target_os = "ios"))]
        let con_r = d.serie.get(i).copied().flatten().is_some_and(|s| match rows.get(i) {
            Some(Row::Chips { cur, .. }) => *cur != s,
            Some(Row::Switch { on, .. }) => *on != (s == 1),
            _ => false,
        });
        #[cfg(not(any(target_os = "vita", target_os = "android", target_os = "ios")))]
        let con_r = true;
        let teclas = if con_r { tx("↑↓ AJUSTE · ← → CAMBIAR · ENTER · R DE SERIE", "↑↓ SETTING · ← → CHANGE · ENTER · R DEFAULT") } else { tx("↑↓ AJUSTE · ← → CAMBIAR · ENTER", "↑↓ SETTING · ← → CHANGE · ENTER") };
        text(&app, &l, 314.0, 991.0, Align2::LEFT_CENTER, &teclas, mono(), 15.0, 2.0, G5);
        if !self.enter.done() || !self.tab_at.done() {
            ctx.request_repaint();
        }
        if !input {
            return (None, ev);
        }
        (act, ev)
    }
}
