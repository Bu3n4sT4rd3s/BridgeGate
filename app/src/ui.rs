//! Ventana de Puente (egui), estilo "launcher":
//! - Inicio: tus juegos (los de este PC) y tu perfil.
//! - Conectarme a un PC: tus PC2 (o agregar uno) → contraseña → su biblioteca → al entrar en un
//!   juego se abre la ventana de vídeo con SOLO ese juego.
//! - Mis conexiones: los PC1 que pueden entrar en este PC (o agregar uno) y sus ajustes (nombre,
//!   juegos permitidos, escritorio completo).
//! - Perfil: nombre, foto y tus juegos (nombre, carátula, ocultar).
//!
//! Este PC se comparte mientras Puente está abierto (también minimizado junto al reloj).

use crate::{
    library::{Cmd, Game, LibShared, Shared, UiLink},
    profile::{self, GameCfg},
    store::{PairedClient, PairedHost, Store},
};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Vec2};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

const CARD: Vec2 = Vec2::new(132.0, 198.0);

/// Idioma de la ventana: false = español, true = inglés.
static EN: AtomicBool = AtomicBool::new(false);

pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

/// Texto en español o inglés (con los mismos argumentos de format!).
macro_rules! tx {
    ($es:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if en() { format!($en $(, $a)*) } else { format!($es $(, $a)*) }
    };
}

#[derive(Clone, PartialEq)]
enum Screen {
    Home,
    Profile,
    Hosts,
    AddHost,
    Password(usize),
    Remote,
    Clients,
    AddClient,
    ClientCfg(String),
    Friends,
    /// Ajustes de otro PC de mi usuario (por su ID).
    DeviceCfg(String),
}

enum Conn {
    Idle,
    Connecting(mpsc::Receiver<Result<(), String>>),
    Playing,
}

/// Petición de emparejamiento pendiente de aceptar en la ventana.
type Approval = Arc<Mutex<Option<(String, String, mpsc::Sender<bool>)>>>;

/// Lo que pide el icono de la bandeja.
#[derive(Default)]
pub struct TrayFlags {
    pub show: AtomicBool,
    pub exit: AtomicBool,
}

struct App {
    screen: Screen,
    store: Option<Store>,
    hosts: Vec<PairedHost>,
    clients: Vec<PairedClient>,
    prof: profile::Profile,
    avatar: Option<Option<egui::TextureHandle>>,
    local: Vec<Game>,
    local_all: Vec<(Game, GameCfg)>,
    /// Carátulas de los juegos de este PC: None = pedida y aún no ha llegado.
    local_covers: Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>,
    requested: std::collections::HashSet<String>,
    cover_req: Option<mpsc::Sender<String>>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    search: String,
    pw: String,
    remember: bool,
    mbps: u32,
    conn: Conn,
    shared: Option<Shared>,
    cmd_tx: Option<mpsc::Sender<Cmd>>,
    remote_tex: HashMap<String, Option<egui::TextureHandle>>,
    msg: String,
    pair: [String; 4],
    pair_rx: Option<mpsc::Receiver<Result<String, String>>>,
    host: Option<backend::Host>,
    host_err: Option<String>,
    host_rx: Option<mpsc::Receiver<Result<backend::Host, String>>>,
    approval: Approval,
    code: Option<String>,
    tray: Arc<TrayFlags>,
    tray_started: bool,
    autostart: Option<bool>,
    /// PIN de Windows que se está escribiendo (desbloqueo automático).
    pin_input: String,
    connected_to: Option<String>,
    applied_theme: Option<String>,
    guest_hours: u32,
    power_confirm: Option<u8>,
    q_fps: u32,
    q_codec: String,
    q_res: Option<(u32, u32)>,
    sort_by: u8,
    open_opts: Option<String>,
    /// Menú de Puente abierto encima del juego (Ctrl+Mayús+O).
    overlay: bool,
    saved_rect: Option<Rect>,
    overlay_since: std::time::Instant,
    overlay_rect: Option<(i32, i32, i32, i32)>,
    overlay_show_pending: u8,
    /// El overlay es el de la sesión local (encima del juego de este PC, no del vídeo).
    overlay_local: bool,
    /// Editor de controles abierto.
    ctl: Option<CtlEdit>,
    /// Para reconectar sola si se pierde la conexión: PC2 y reintentos.
    last_host: Option<usize>,
    user_quit: bool,
    /// Contraseña de la conexión en curso (solo en memoria: para reconectar sola).
    session_pw: String,
    /// Reconexión programada (el otro PC pidió relevo o se perdió la conexión).
    reconnect_at: Option<std::time::Instant>,
    /// Reconectando sin salir de la pantalla de juegos (relevo al bloquear/desbloquear).
    reconnecting: bool,
    /// Juego en curso y desde cuándo (para el tiempo de la partida).
    play_started: Option<(String, std::time::Instant)>,
    /// Autoprueba: capturas de cada pantalla.
    capture: Option<Capture>,
    /// Pantalla de amigos: lo que se está escribiendo.
    f_name: String,
    f_friend: String,
    f_link: String,
    f_code: String,
    f_code_pw: String,
    /// Crear código de partida: minutos, personas, contraseña.
    c_min: u32,
    c_uses: u32,
    c_pw: String,
    /// Último código creado aquí (dueño del PC2).
    my_code: Option<String>,
    /// Entrando como invitado (a la espera de la conexión).
    joining_guest: bool,
    /// Ajustes de otro PC de mi usuario que se están editando.
    dev_cfg: Option<(String, serde_json::Value)>,
    f_pw: String,
    f_pw2: String,
    /// Nombre de este PC (editándose).
    pc_label: String,
    /// PC de mi cuenta al que estoy conectado (para reconectar).
    own_target: Option<String>,
    /// Puente bloqueado hasta escribir la contraseña de la cuenta.
    locked: bool,
    lock_pw: String,
    lock_wait: Option<std::time::Instant>,
    /// Invitar / crear código como espectador.
    invite_spec: bool,
    /// Mensaje del chat que se está escribiendo.
    chat_input: String,
    f_group: String,
    /// PC de mi cuenta cuyo nombre se está cambiando (id, texto).
    renaming: Option<(String, String)>,
    pc_label_init: bool,
    /// Lo que escribe el dueño en el chat de su sesión local.
    local_chat: String,
    reconnects: u32,
    wake_res: Arc<Mutex<Option<Result<(), String>>>>,
    /// Encendiendo uno de mis PCs para conectarme en cuanto aparezca: (id, desde).
    waking: Option<(String, std::time::Instant)>,
    /// «Probar encendido» pulsado una vez (pide confirmación).
    wake_test_armed: bool,
}

fn color_for(name: &str) -> Color32 {
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    egui::ecolor::Hsva::new((h % 360) as f32 / 360.0, 0.55, 0.45, 1.0).into()
}

/// Portada generada para un juego sin carátula, que ocupa todo el marco: degradado propio de cada
/// juego con sus iniciales de fondo y el título abajo; con icono, el icono ampliado y oscurecido de
/// fondo y nítido encima.
fn generated_cover(ui: &egui::Ui, p: &egui::Painter, rect: Rect, name: &str, icon: Option<&egui::TextureHandle>) {
    let r = CornerRadius::same(8);
    let h = name.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let hue = (h % 360) as f32 / 360.0;
    let top: Color32 = egui::ecolor::Hsva::new(hue, 0.65, 0.62, 1.0).into();
    let bottom: Color32 = egui::ecolor::Hsva::new((hue + 0.08) % 1.0, 0.75, 0.22, 1.0).into();
    let small = rect.width() < 80.0;
    match icon {
        Some(t) => {
            // fondo: el icono ampliado hasta cubrir el marco (recortado, sin deformar) y oscurecido
            let [tw, th] = t.size();
            let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
            let k = (rect.width() / tw).max(rect.height() / th);
            let (vw, vh) = (rect.width() / (tw * k), rect.height() / (th * k));
            let uv = Rect::from_min_max(Pos2::new((1.0 - vw) / 2.0, (1.0 - vh) / 2.0), Pos2::new((1.0 + vw) / 2.0, (1.0 + vh) / 2.0));
            p.rect_filled(rect, r, bottom);
            egui::Image::new(t).uv(uv).tint(Color32::from_gray(90)).corner_radius(r).paint_at(ui, rect);
        }
        None => {
            // degradado vertical (las esquinas redondeadas, con los colores de los extremos)
            p.rect_filled(rect, r, bottom);
            p.rect_filled(Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.center().y)), CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, top);
            let inner = Rect::from_min_max(rect.min + Vec2::new(0.0, 8.0), rect.max - Vec2::new(0.0, 8.0));
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(inner.left_top(), top);
            mesh.colored_vertex(inner.right_top(), top);
            mesh.colored_vertex(inner.right_bottom(), bottom);
            mesh.colored_vertex(inner.left_bottom(), bottom);
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(egui::Shape::mesh(mesh));
            // iniciales grandes y tenues de fondo
            let initials: String = name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect::<String>().to_uppercase();
            p.text(Pos2::new(rect.center().x, rect.min.y + rect.height() * 0.38), egui::Align2::CENTER_CENTER, initials, FontId::proportional(rect.width() * 0.55), Color32::from_white_alpha(38));
        }
    }
    // oscurecido abajo para que se lea el título
    let shade = Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + rect.height() * 0.55), rect.max);
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(shade.left_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(shade.right_top(), Color32::TRANSPARENT);
    mesh.colored_vertex(Pos2::new(shade.right(), shade.bottom() - 8.0), Color32::from_black_alpha(170));
    mesh.colored_vertex(Pos2::new(shade.left(), shade.bottom() - 8.0), Color32::from_black_alpha(170));
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(egui::Shape::mesh(mesh));
    // (y la franja redondeada de abajo, con el mismo oscurecido)
    p.rect_filled(Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - 8.0), rect.max), CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, Color32::from_black_alpha(170));
    if let Some(t) = icon {
        // el icono nítido, arriba
        let [tw, th] = t.size();
        let max = Vec2::new(rect.width() * 0.55, rect.height() * 0.36);
        let k = (max.x / tw.max(1) as f32).min(max.y / th.max(1) as f32);
        let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.min.y + rect.height() * 0.32), Vec2::new(tw as f32 * k, th as f32 * k));
        p.image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
    // el título, abajo a la izquierda, con sombra
    let size_font = if small { 9.0 } else { (rect.width() * 0.13).clamp(12.0, 20.0) };
    let font = FontId::new(size_font, egui::FontFamily::Proportional);
    let g = p.layout(name.to_string(), font.clone(), Color32::WHITE, rect.width() - 14.0);
    let pos = Pos2::new(rect.min.x + 7.0, rect.max.y - 9.0 - g.size().y);
    let shadow = p.layout(name.to_string(), font, Color32::from_black_alpha(200), rect.width() - 14.0);
    p.galley(pos + Vec2::new(1.0, 1.0), shadow, Color32::from_black_alpha(200));
    p.galley(pos, g, Color32::WHITE);
}

/// Tarjeta de juego: carátula o, si no hay, una generada con el nombre.
fn card(ui: &mut egui::Ui, name: &str, tex: Option<&egui::TextureHandle>, size: Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let r = CornerRadius::same(8);
    // Carátula: siempre llenando todo el marco (recortada al centro, sin deformar). Un icono
    // pequeño no se amplía (se vería borroso): entonces carátula generada con el nombre.
    let usable = tex.filter(|t| {
        let [w, h] = t.size();
        w.min(h) >= 150
    });
    match usable {
        Some(t) => {
            let [tw, th] = t.size();
            let (tw, th) = (tw.max(1) as f32, th.max(1) as f32);
            let k = (rect.width() / tw).max(rect.height() / th);
            let (vw, vh) = (rect.width() / (tw * k), rect.height() / (th * k));
            let uv = Rect::from_min_max(Pos2::new((1.0 - vw) / 2.0, (1.0 - vh) / 2.0), Pos2::new((1.0 + vw) / 2.0, (1.0 + vh) / 2.0));
            p.rect_filled(rect, r, Color32::BLACK);
            egui::Image::new(t).uv(uv).corner_radius(r).paint_at(ui, rect);
        }
        None => generated_cover(ui, &p, rect, name, None),
    }
    if resp.hovered() {
        p.rect_stroke(rect, r, egui::Stroke::new(2.0, Color32::from_rgb(90, 170, 255)), egui::StrokeKind::Inside);
    }
    resp
}

/// Estrella de favorito en la esquina de una tarjeta.
fn star(ui: &egui::Ui, rect: Rect) {
    ui.painter().text(rect.right_top() + Vec2::new(-8.0, 6.0), egui::Align2::RIGHT_TOP, "★", FontId::proportional(20.0), Color32::from_rgb(255, 205, 60));
}

fn game_tip(g: &Game) -> String {
    let mut t = format!("{} ({})", g.name, g.source);
    if g.played > 0 {
        t += &tx!("\nJugado: {}", "\nPlayed: {}", profile::duration_text(g.played));
    }
    if g.last > 0 {
        t += &tx!(" · última vez {}", " · last time {}", profile::ago(g.last));
    }
    t
}

fn sort_picker(ui: &mut egui::Ui, by: &mut u8) {
    ui.label(tx!("Orden:", "Sort:"));
    ui.selectable_value(by, 0, tx!("A-Z", "A-Z"));
    ui.selectable_value(by, 1, tx!("Recientes", "Recent"));
    ui.selectable_value(by, 2, tx!("Más jugados", "Most played"));
}

fn avatar_circle(ui: &mut egui::Ui, name: &str, tex: Option<&egui::TextureHandle>, d: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(d), Sense::click());
    let p = ui.painter_at(rect);
    match tex {
        Some(t) => {
            p.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            p.circle_filled(rect.center(), d / 2.0, color_for(name));
            let ini: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
            p.text(rect.center(), egui::Align2::CENTER_CENTER, ini, FontId::proportional(d * 0.5), Color32::WHITE);
        }
    }
    resp
}

fn add_button(ui: &mut egui::Ui, label: &str) -> bool {
    let mut clicked = false;
    ui.vertical(|ui| {
        ui.set_width(120.0);
        let (rect, r) = ui.allocate_exact_size(Vec2::splat(96.0), Sense::click());
        ui.painter().circle_stroke(rect.center(), 46.0, egui::Stroke::new(2.0, Color32::GRAY));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "+", FontId::proportional(44.0), Color32::GRAY);
        clicked = r.clicked();
        ui.label(label);
    });
    clicked
}

fn load_tex(ctx: &egui::Context, key: &str, data: &[u8], w: u32, h: u32) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(data).ok()?.thumbnail(w, h).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), egui::TextureOptions::LINEAR))
}

fn pick_image() -> Option<Vec<u8>> {
    let f = rfd::FileDialog::new().add_filter("Imágenes", &["png", "jpg", "jpeg"]).pick_file()?;
    std::fs::read(f).ok()
}

impl App {
    fn new(ctx: &egui::Context, tray: Arc<TrayFlags>) -> Self {
        let store = Store::open().ok();
        let mut a = Self {
            screen: Screen::Home,
            hosts: store.as_ref().and_then(|s| s.hosts().ok()).unwrap_or_default(),
            clients: store.as_ref().and_then(|s| s.clients().ok()).unwrap_or_default(),
            store,
            prof: profile::profile(),
            avatar: None,
            local: Vec::new(),
            local_all: Vec::new(),
            local_covers: Arc::new(Mutex::new(HashMap::new())),
            requested: Default::default(),
            cover_req: None,
            textures: HashMap::new(),
            search: String::new(),
            pw: String::new(),
            remember: false,
            mbps: 15,
            conn: Conn::Idle,
            shared: None,
            cmd_tx: None,
            remote_tex: HashMap::new(),
            msg: String::new(),
            pair: Default::default(),
            pair_rx: None,
            host: None,
            host_err: None,
            host_rx: None,
            approval: Arc::new(Mutex::new(None)),
            code: None,
            tray,
            tray_started: false,
            autostart: None,
            pin_input: String::new(),
            connected_to: None,
            applied_theme: None,
            guest_hours: 0,
            power_confirm: None,
            q_fps: 60,
            q_codec: "auto".into(),
            q_res: None,
            sort_by: 0,
            open_opts: None,
            overlay: false,
            saved_rect: None,
            overlay_since: std::time::Instant::now(),
            overlay_rect: None,
            overlay_show_pending: 0,
            overlay_local: false,
            ctl: None,
            last_host: None,
            user_quit: false,
            session_pw: String::new(),
            reconnect_at: None,
            reconnecting: false,
            play_started: None,
            reconnects: 0,
            wake_res: Arc::new(Mutex::new(None)),
            waking: None,
            wake_test_armed: false,
            capture: None,
            f_name: String::new(),
            f_friend: String::new(),
            f_link: String::new(),
            f_code: String::new(),
            f_code_pw: String::new(),
            c_min: 30,
            c_uses: 1,
            c_pw: String::new(),
            my_code: None,
            joining_guest: false,
            dev_cfg: None,
            f_pw: String::new(),
            f_pw2: String::new(),
            pc_label: String::new(),
            own_target: None,
            locked: profile::profile().lock_on_open && !capture_mode(),
            lock_pw: String::new(),
            lock_wait: None,
            invite_spec: false,
            chat_input: String::new(),
            f_group: String::new(),
            renaming: None,
            pc_label_init: false,
            local_chat: String::new(),
        };
        a.start_cover_worker(ctx.clone());
        a.reload_local();
        if !capture_mode() {
            a.start_sharing(ctx.clone());
        }
        a
    }

    /// Hilo que busca carátulas de los juegos de este PC (pueden tardar: tienda de Steam).
    fn start_cover_worker(&mut self, ctx: egui::Context) {
        let (tx, rx) = mpsc::channel::<String>();
        let covers = self.local_covers.clone();
        std::thread::Builder::new()
            .name("caratulas-ui".into())
            .spawn(move || {
                while let Ok(id) = rx.recv() {
                    let c = backend::local_cover(&id);
                    covers.lock().unwrap().insert(id, c);
                    ctx.request_repaint();
                }
            })
            .ok();
        self.cover_req = Some(tx);
    }

    fn reload_local(&mut self) {
        self.local = backend::local_games();
        self.local_all = backend::local_games_all();
    }

    fn start_sharing(&mut self, ctx: egui::Context) {
        let (approval, tray) = (self.approval.clone(), self.tray.clone());
        // (se puede necesitar dos veces si hay que cerrar antes otro Puente)
        let make_approver = move || -> Box<dyn Fn(&str, &str) -> bool + Send + Sync> {
            let (approval, tray, ctx) = (approval.clone(), tray.clone(), ctx.clone());
            Box::new(move |name: &str, huella: &str| {
                let (tx, rx) = mpsc::channel();
                *approval.lock().unwrap() = Some((name.to_string(), huella.to_string(), tx));
                tray.show.store(true, Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.request_repaint();
                let ok = rx.recv_timeout(Duration::from_secs(120)).unwrap_or(false);
                *approval.lock().unwrap() = None;
                ok
            })
        };
        // En segundo plano: si hay otro Puente compartiendo (versión antigua), primero se cierra.
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let r = backend::start_host(make_approver()).or_else(|e| {
                let msg = format!("{e:#}");
                if msg.contains("ya está abierto") && backend::close_other_instances_quiet() {
                    std::thread::sleep(Duration::from_millis(800));
                    return backend::start_host(make_approver()).map_err(|e| format!("{e:#}"));
                }
                Err(msg)
            });
            let _ = tx.send(r);
        });
        self.host_rx = Some(rx);
    }

    /// Abre o cierra el overlay: la ventana de Puente pasa a ser una capa transparente encima del
    /// juego (estilo Steam/Discord) y luego vuelve a ser la de siempre.
    fn set_overlay(&mut self, ctx: &egui::Context, on: bool) {
        if on == self.overlay {
            return;
        }
        if on {
            // Solo encima del vídeo si se está viendo; si no, la ventana normal de Puente hace de menú.
            let rect = if self.overlay_local { backend::local_overlay_rect() } else { backend::video_window_rect() };
            let Some((x, y, w, h)) = rect else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.screen = Screen::Remote;
                return;
            };
            self.overlay = true;
            self.overlay_since = std::time::Instant::now();
            self.overlay_rect = Some((x, y, w, h));
            let ppp = ctx.pixels_per_point();
            self.saved_rect = ctx.input(|i| i.viewport().outer_rect);
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(x as f32 / ppp, y as f32 / ppp)));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(w as f32 / ppp, h as f32 / ppp)));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            // se enseña cuando ya esté dibujado el overlay (sin parpadeo de la ventana normal)
            self.overlay_show_pending = 2;
            ctx.request_repaint();
        } else {
            self.overlay = false;
            self.overlay_rect = None;
            // Puente se aparta (oculta; vuelve al cerrar el juego o con el icono del reloj), recupera
            // su forma de ventana normal y, después, el juego toma el control.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
            if let Some(r) = self.saved_rect.take() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(r.min));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(r.size() - Vec2::new(16.0, 39.0)));
            }
            let local = std::mem::take(&mut self.overlay_local);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(150));
                if local {
                    backend::focus_local_game();
                } else {
                    backend::focus_video();
                }
            });
        }
    }

    /// El overlay: el juego se sigue viendo detrás (oscurecido) y encima van los paneles.
    fn overlay_ui(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        ctx.layer_painter(egui::LayerId::background()).rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        // cerrar: Esc, Ctrl+Mayús+O o clic fuera de los paneles
        // (recién abierto, ignorar la repetición de las teclas que lo abrieron)
        let fresh = self.overlay_since.elapsed() < Duration::from_millis(250);
        // Esc, o una pulsación nueva de la O con Ctrl+Mayús (la repetición de la tecla no cuenta)
        let close_keys = ctx.input(|i| {
            i.events.iter().any(|e| match e {
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => true,
                egui::Event::Key { key: egui::Key::O, pressed: true, repeat: false, modifiers, .. } => modifiers.ctrl && modifiers.shift,
                _ => false,
            })
        });
        let click_out = !fresh && ctx.input(|i| i.pointer.any_click()) && !ctx.is_pointer_over_egui();
        // Siempre encima de la ventana de vídeo: si se mueve, se sigue; si se minimiza, se cierra.
        match backend::video_window_rect() {
            None if self.capture.is_some() => {}
            None => {
                self.set_overlay(ctx, false);
                return;
            }
            Some(r) if Some(r) != self.overlay_rect => {
                let ppp = ctx.pixels_per_point();
                self.overlay_rect = Some(r);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(r.0 as f32 / ppp, r.1 as f32 / ppp)));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(r.2 as f32 / ppp, r.3 as f32 / ppp)));
            }
            _ => {}
        }
        let (games, status) = self.shared.as_ref().map(|s| {
            let g = s.lock().unwrap();
            (g.games.clone(), g.status.clone())
        }).unwrap_or_default();
        // (los paneles del overlay son siempre oscuros: también sus botones, aunque el tema sea claro)
        let saved_visuals = ctx.global_style().visuals.clone();
        ctx.set_visuals(egui::Visuals::dark());
        let panel = egui::Frame::new().fill(Color32::from_rgba_unmultiplied(18, 20, 26, 238)).corner_radius(12.0).inner_margin(14.0).stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(25)));
        let mut close = close_keys || click_out;
        let mut close_game = false;
        let mut open_full = false;
        ctx.request_repaint_after(std::time::Duration::from_secs(1)); // (el tiempo de la partida)
        let to = self.connected_to.clone().unwrap_or_default();
        // Barra superior
        egui::Area::new(egui::Id::new("ov_top")).anchor(egui::Align2::CENTER_TOP, [0.0, 24.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let playing = games.iter().find(|g| matches!(status.state.as_str(), "abriendo" | "jugando") && g.name == status.name).map(|g| g.id.clone());
                    if let Some(id) = playing {
                        let tex = self.remote_texture(ctx, &id);
                        card(ui, "", tex.as_ref(), Vec2::new(48.0, 72.0));
                    } else {
                        let tex = self.avatar_tex(ctx);
                        avatar_circle(ui, &self.prof.name, tex.as_ref(), 36.0);
                    }
                    ui.vertical(|ui| {
                        let title = match status.state.as_str() {
                            "abriendo" | "jugando" => tx!("Jugando a «{}»", "Playing «{}»", status.name),
                            _ => tx!("Conectado", "Connected"),
                        };
                        ui.label(RichText::new(title).size(18.0).strong().color(Color32::WHITE));
                        if let Some(t) = self.play_times_text(&games) {
                            ui.label(RichText::new(t).color(Color32::LIGHT_GRAY));
                        }
                        ui.label(RichText::new(tx!("en «{to}» · Esc para volver", "on «{to}» · Esc to go back")).small().color(Color32::GRAY));
                    });
                    ui.add_space(24.0);
                    if ui.add(egui::Button::new(RichText::new(tx!("▶ Volver al juego", "▶ Back to the game")).size(16.0).strong()).min_size(Vec2::new(170.0, 34.0))).clicked() {
                        close = true;
                    }
                    if matches!(status.state.as_str(), "abriendo" | "jugando") && ui.add(egui::Button::new(tx!("Cerrar juego", "Close game")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        self.send(Cmd::Close);
                        close_game = true;
                    }
                    if matches!(status.state.as_str(), "abriendo" | "jugando") && ui.add(egui::Button::new(tx!("🎮 Mis controles", "🎮 My controls")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        self.open_controls(&status.name);
                    }
                    if ui.add(egui::Button::new(tx!("☰ Abrir Puente", "☰ Open Puente")).min_size(Vec2::new(0.0, 34.0))).on_hover_text(tx!("El programa completo (el juego sigue abierto)", "The full program (the game keeps running)")).clicked() {
                        open_full = true;
                    }
                    if ui.add(egui::Button::new(tx!("Desconectar", "Disconnect")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        if let Some(s) = &self.shared {
                            s.lock().unwrap().quit = true;
                        }
                        self.user_quit = true;
                        close = true;
                    }
                });
            });
        });
        // Izquierda: cambiar de juego
        egui::Area::new(egui::Id::new("ov_games")).anchor(egui::Align2::LEFT_CENTER, [24.0, 20.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.set_width(330.0);
                ui.label(RichText::new(tx!("Juegos", "Games")).size(16.0).strong().color(Color32::WHITE));
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tx!("Buscar…", "Search…")).desired_width(300.0));
                let filter = self.search.to_lowercase();
                let mut games = games.clone();
                crate::library::sort_games(&mut games, 1);
                egui::ScrollArea::vertical().max_height(screen.height() * 0.55).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for g in games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)).take(60) {
                            let tex = self.remote_texture(ctx, &g.id);
                            let r = card(ui, &g.name, tex.as_ref(), Vec2::new(90.0, 135.0)).on_hover_text(game_tip(g));
                            if r.clicked() {
                                self.launch_or_vote(g);
                            }
                        }
                    });
                });
            });
        });
        // Derecha: la partida
        // (debajo de la barra de arriba y con desplazamiento: con jugadores y chat puede ser alto)
        egui::Area::new(egui::Id::new("ov_side")).anchor(egui::Align2::RIGHT_TOP, [-24.0, 140.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.set_width(320.0);
                egui::ScrollArea::vertical().max_height((screen.height() - 180.0).max(200.0)).show(ui, |ui| {
                ui.label(RichText::new(tx!("Partida", "Session")).size(16.0).strong().color(Color32::WHITE));
                let stats = backend::stats_text();
                for part in stats.split(" · ").take(6) {
                    ui.label(RichText::new(part).small().color(Color32::LIGHT_GRAY));
                }
                ui.separator();
                let pads = backend::pads();
                ui.label(RichText::new(tx!("Mandos", "Controllers")).strong().color(Color32::WHITE));
                if pads.is_empty() {
                    ui.label(RichText::new(tx!("Ninguno conectado", "None connected")).small().color(Color32::GRAY));
                }
                for p in &pads {
                    let bat = p.battery.map(|b| format!(" · {b} %{}", if p.charging { " ⚡" } else { "" })).unwrap_or_default();
                    let low = p.battery.is_some_and(|b| b <= 20) && !p.charging;
                    let t = RichText::new(tx!("Jugador {}: {}{bat}", "Player {}: {}{bat}", p.player, p.name)).small();
                    ui.label(if low { t.color(Color32::LIGHT_RED) } else { t.color(Color32::LIGHT_GRAY) });
                }
                ui.separator();
                ui.horizontal(|ui| {
                    let fs = backend::video_fullscreen();
                    if ui.selectable_label(fs, tx!("⛶ Pantalla completa", "⛶ Fullscreen")).clicked() && !fs {
                        backend::set_video_fullscreen(true);
                    }
                    if ui.selectable_label(!fs, tx!("▭ Ventana", "▭ Window")).clicked() && fs {
                        backend::set_video_fullscreen(false);
                    }
                });
                self.sensitivity_slider(ui);
                self.monitor_picker(ui);
                self.capture_buttons(ui);
                ui.separator();
                self.room_panel(ui, false);
                ui.separator();
                self.chat_panel(ui, 8);
                ui.separator();
                if let Some(sh) = &self.shared {
                    let mut g = sh.lock().unwrap();
                    ui.checkbox(&mut g.clipboard, tx!("Portapapeles compartido", "Shared clipboard"));
                    ui.checkbox(&mut g.show_video, tx!("Ver el escritorio", "Show the desktop"));
                    let fs = g.file_status.clone();
                    drop(g);
                    let mut st = backend::stats_overlay();
                    if ui.checkbox(&mut st, tx!("📊 Estadísticas encima del vídeo (Ctrl+Mayús+I)", "📊 Stats over the video (Ctrl+Shift+I)")).changed() {
                        backend::set_stats_overlay(st);
                    }
                    self.prof.stats_overlay = st;
                    if ui.button(tx!("Enviar archivo…", "Send file…")).clicked() {
                        if let Some(f) = rfd::FileDialog::new().pick_file() {
                            self.send(Cmd::SendFile(f));
                        }
                    }
                    if !fs.is_empty() {
                        ui.label(RichText::new(fs).small().color(Color32::LIGHT_GRAY));
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.small_button(tx!("Suspender PC", "Suspend PC")).clicked() {
                        self.power_confirm = Some(3);
                    }
                    if ui.small_button(tx!("Reiniciar PC", "Restart PC")).clicked() {
                        self.power_confirm = Some(2);
                    }
                    if ui.small_button(tx!("Apagar PC", "Shut down PC")).clicked() {
                        self.power_confirm = Some(1);
                    }
                });
                if let Some(a) = self.power_confirm {
                    let what = if en() { ["", "shut down", "restart", "suspend"] } else { ["", "apagar", "reiniciar", "suspender"] }[a as usize];
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(tx!("¿{what} el otro PC?", "{what} the other PC?")).color(Color32::WHITE));
                        if ui.button(tx!("Sí", "Yes")).clicked() {
                            self.send(Cmd::Power(a));
                            self.power_confirm = None;
                        }
                        if ui.button("No").clicked() {
                            self.power_confirm = None;
                        }
                    });
                }
                });
            });
        });
        ctx.set_visuals(saved_visuals);
        if close_game || open_full {
            self.overlay_to_window(ctx);
        } else if close {
            self.set_overlay(ctx, false);
        } else if self.overlay_show_pending > 0 {
            self.overlay_show_pending -= 1;
            if self.overlay_show_pending == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            }
            ctx.request_repaint();
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }


    /// Abre el editor de controles de un juego (lo que sabe el catálogo llega en segundo plano).
    fn open_controls(&mut self, game: &str) {
        let info: Arc<Mutex<Option<Option<crate::controls::GameInfo>>>> = Arc::new(Mutex::new(None));
        {
            let (info, game) = (info.clone(), game.to_string());
            std::thread::spawn(move || {
                let i = profile::controls_info(&game);
                *info.lock().unwrap() = Some(i);
            });
        }
        self.ctl = Some(CtlEdit { game: game.to_string(), choice: profile::controls_choice(game), info, tab: 0, wait: None, mods: egui::Modifiers::NONE, saved: true });
    }

    /// El editor de controles (ventana flotante: sirve en Puente y en los dos overlays).
    fn controls_window(&mut self, ctx: &egui::Context) {
        use crate::controls::{Out, key_name, outputs};
        let Some(mut e) = self.ctl.take() else { return };
        // Esperando una tecla (o un botón del ratón) para asignar.
        if let Some(w) = e.wait {
            let got = ctx.input(|i| {
                let mut got: Option<u16> = None;
                for ev in &i.events {
                    match ev {
                        egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => return Some(None),
                        egui::Event::Key { key, physical_key, pressed: true, .. } => {
                            if let Some(sc) = physical_key.and_then(egui_scancode).or_else(|| egui_scancode(*key)) {
                                got = Some(sc);
                            }
                        }
                        egui::Event::PointerButton { button, pressed: true, .. } => {
                            let n = match button {
                                egui::PointerButton::Primary => 0,
                                egui::PointerButton::Secondary => 1,
                                egui::PointerButton::Middle => 2,
                                egui::PointerButton::Extra1 => 3,
                                egui::PointerButton::Extra2 => 4,
                            };
                            // (los clics solo valen para el mando, y no el que pulsó «Asignar»)
                            if matches!(w, Wait::Out(_)) && i.pointer.press_start_time().is_some_and(|t| i.time - t < 0.05) {
                                got = Some(crate::controls::MOUSE + n);
                            }
                        }
                        _ => {}
                    }
                }
                // Ctrl, Mayús y Alt solos no son «teclas» en egui: por los modificadores
                let m = i.modifiers;
                if got.is_none() {
                    if m.shift && !e.mods.shift {
                        got = Some(0x2A);
                    } else if m.ctrl && !e.mods.ctrl {
                        got = Some(0x1D);
                    } else if m.alt && !e.mods.alt {
                        got = Some(0x38);
                    }
                }
                got.map(Some)
            });
            e.mods = ctx.input(|i| i.modifiers);
            match got {
                Some(None) => e.wait = None,
                Some(Some(sc)) => {
                    match w {
                        Wait::Out(out) => e.choice.layout.assign(sc, out),
                        Wait::KeyFrom => {
                            e.wait = Some(Wait::KeyTo(sc));
                            self.ctl = Some(e);
                            return;
                        }
                        Wait::KeyTo(from) => e.choice.layout.set_key(from, sc),
                    }
                    e.wait = None;
                    e.saved = false;
                }
                None => {}
            }
        } else {
            e.mods = ctx.input(|i| i.modifiers);
        }
        let info = e.info.lock().unwrap().clone();
        let mut open = true;
        let mut save = false;
        egui::Window::new(tx!("⌨ Controles · {}", "⌨ Controls · {}", e.game)).id(egui::Id::new("controles")).open(&mut open).collapsible(false).resizable(true).default_width(560.0).default_height(520.0).show(ctx, |ui| {
            if info.is_none() {
                ui.label(RichText::new(tx!("Buscando los controles del juego…", "Looking up the game's controls…")).weak());
            }
            let gi = info.clone().flatten().unwrap_or_default();
            ui.horizontal(|ui| {
                if ui.radio(!e.choice.custom, tx!("Por defecto", "Default")).on_hover_text(tx!(
                    "Las teclas de siempre.",
                    "The usual keys."
                )).clicked() {
                    e.choice.custom = false;
                    e.saved = false;
                }
                if ui.radio(e.choice.custom, tx!("Personalizados (solo para este juego)", "Custom (just for this game)")).clicked() {
                    e.choice.custom = true;
                    e.saved = false;
                }
            });
            ui.label(RichText::new(tx!(
                "Tus teclas no se solapan con las del J1.",
                "Your keys never overlap with player 1's."
            )).small().weak());
            ui.separator();
            ui.add_enabled_ui(e.choice.custom, |ui| {
                let waiting = e.wait;
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    egui::Grid::new("ctl_pad").striped(true).num_columns(3).show(ui, |ui| {
                        ui.label(RichText::new(tx!("Acción", "Action")).strong());
                        ui.label(RichText::new(tx!("Tus teclas", "Your keys")).strong());
                        ui.label("");
                        ui.end_row();
                        for (out, _, key) in outputs() {
                            ui.label(gi.acciones.get(key).filter(|a| !a.is_empty()).cloned().unwrap_or_else(|| action_name(key)));
                            let ks = e.choice.layout.keys_for(out);
                            ui.label(if ks.is_empty() { "—".to_string() } else { ks.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(" · ") });
                            ui.horizontal(|ui| {
                                let w = waiting == Some(Wait::Out(out));
                                if ui.add(egui::Button::new(if w { tx!("Pulsa una tecla…", "Press a key…") } else { tx!("Asignar", "Assign") }).selected(w)).clicked() {
                                    e.wait = if w { None } else { Some(Wait::Out(out)) };
                                }
                                if !ks.is_empty() && ui.small_button("✕").on_hover_text(tx!("Quitar sus teclas", "Remove its keys")).clicked() {
                                    e.choice.layout.to_pad.retain(|(_, o)| *o != out);
                                    e.saved = false;
                                }
                            });
                            ui.end_row();
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut e.choice.layout.look, tx!("El ratón mueve la cámara", "The mouse moves the camera")).changed() {
                            e.saved = false;
                        }
                        if ui.add(egui::Slider::new(&mut e.choice.layout.sens, 0.2..=4.0).text(tx!("sensibilidad", "sensitivity"))).changed() {
                            e.saved = false;
                        }
                    });
                });
                let _ = Out::Button(0);
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.add_enabled(!e.saved, egui::Button::new(RichText::new(tx!("💾 Guardar", "💾 Save")).strong())).clicked() {
                    save = true;
                }
                if e.choice.custom && ui.button(tx!("Restablecer", "Reset")).clicked() {
                    e.choice.layout = Default::default();
                    e.saved = false;
                }
                if e.saved {
                    ui.label(RichText::new(tx!("Guardado", "Saved")).weak());
                }
            });
        });
        if save {
            match profile::set_controls_choice(&e.game, &e.choice) {
                Ok(()) => {
                    e.saved = true;
                    tracing::info!("controles de «{}» guardados: {}", e.game, if e.choice.custom { "personalizados" } else { "por defecto" });
                    backend::controls_changed();
                }
                Err(err) => tracing::warn!("controles: no se pudieron guardar ({err:#})"),
            }
        }
        if e.wait.is_some() || info.is_none() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if open {
            self.ctl = Some(e);
        }
    }

    /// Overlay de la sesión local: encima del juego de este PC (Ctrl+Mayús+O), con la sesión
    /// (jugadores, teclado, mandos, invitar, chat), los juegos de este PC y los controles.
    fn local_overlay_ui(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        ctx.layer_painter(egui::LayerId::background()).rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        let fresh = self.overlay_since.elapsed() < Duration::from_millis(250);
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.ctl.as_ref().is_none_or(|c| c.wait.is_none());
        let click_out = !fresh && ctx.input(|i| i.pointer.any_click()) && !ctx.is_pointer_over_egui();
        // (sigue a la ventana del juego si se mueve)
        if let Some(r) = backend::local_overlay_rect().filter(|_| self.capture.is_none()) {
            if Some(r) != self.overlay_rect {
                let ppp = ctx.pixels_per_point();
                self.overlay_rect = Some(r);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(r.0 as f32 / ppp, r.1 as f32 / ppp)));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(r.2 as f32 / ppp, r.3 as f32 / ppp)));
            }
        }
        let status = backend::local_status();
        let playing = matches!(status.state.as_str(), "abriendo" | "jugando");
        let saved_visuals = ctx.global_style().visuals.clone();
        ctx.set_visuals(egui::Visuals::dark());
        let panel = egui::Frame::new().fill(Color32::from_rgba_unmultiplied(18, 20, 26, 238)).corner_radius(12.0).inner_margin(14.0).stroke(egui::Stroke::new(1.0, Color32::from_white_alpha(25)));
        let mut close = esc || click_out;
        let mut open_full = false;
        let mut end = false;
        let mut ctl: Option<String> = None;
        egui::Area::new(egui::Id::new("lov_top")).anchor(egui::Align2::CENTER_TOP, [0.0, 24.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let tex = self.avatar_tex(ctx);
                    avatar_circle(ui, &self.prof.name, tex.as_ref(), 36.0);
                    ui.vertical(|ui| {
                        let title = if playing { tx!("Jugando a «{}»", "Playing «{}»", status.name) } else { tx!("Sesión en este PC", "Session on this PC") };
                        ui.label(RichText::new(title).size(18.0).strong().color(Color32::WHITE));
                        ui.label(RichText::new(tx!("Ctrl+Mayús+O o Esc para volver · Ctrl+Mayús+B bloquea los mandos", "Ctrl+Shift+O or Esc to go back · Ctrl+Shift+B locks the controllers")).small().color(Color32::GRAY));
                    });
                    ui.add_space(24.0);
                    if ui.add(egui::Button::new(RichText::new(tx!("▶ Volver al juego", "▶ Back to the game")).size(16.0).strong()).min_size(Vec2::new(170.0, 34.0))).clicked() {
                        close = true;
                    }
                    if playing {
                        if ui.add(egui::Button::new(tx!("🎮 Mis controles", "🎮 My controls")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                            ctl = Some(status.name.clone());
                        }
                        if ui.add(egui::Button::new(tx!("Cerrar juego", "Close game")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                            backend::close_local_game();
                        }
                    }
                    if ui.add(egui::Button::new(tx!("☰ Abrir Puente", "☰ Open Puente")).min_size(Vec2::new(0.0, 34.0))).clicked() {
                        open_full = true;
                    }
                    if ui.add(egui::Button::new(tx!("■ Terminar sesión", "■ End session")).min_size(Vec2::new(0.0, 34.0))).on_hover_text(tx!("Los que se hayan unido salen también", "Everyone who joined leaves too")).clicked() {
                        end = true;
                    }
                });
            });
        });
        // Izquierda: los juegos de este PC
        egui::Area::new(egui::Id::new("lov_games")).anchor(egui::Align2::LEFT_CENTER, [24.0, 20.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.set_width(330.0);
                ui.label(RichText::new(tx!("Juegos de este PC", "Games on this PC")).size(16.0).strong().color(Color32::WHITE));
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tx!("Buscar…", "Search…")).desired_width(300.0));
                let filter = self.search.to_lowercase();
                let mut games = self.local.clone();
                crate::library::sort_games(&mut games, 1);
                egui::ScrollArea::vertical().id_salt("lov_games_sc").max_height(screen.height() * 0.55).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for g in games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)).take(60) {
                            let tex = self.local_tex(ctx, &g.id);
                            let r = card(ui, &g.name, tex.as_ref(), Vec2::new(90.0, 135.0)).on_hover_text(game_tip(g));
                            if r.clicked() {
                                backend::launch_local(&g.id);
                            }
                            r.context_menu(|ui| {
                                if ui.button(tx!("🎮 Controles…", "🎮 Controls…")).clicked() {
                                    ctl = Some(g.name.clone());
                                    ui.close();
                                }
                            });
                        }
                    });
                });
            });
        });
        // Derecha: la sesión
        egui::Area::new(egui::Id::new("lov_side")).anchor(egui::Align2::RIGHT_TOP, [-24.0, 140.0]).show(ctx, |ui| {
            panel.show(ui, |ui| {
                ui.set_width(380.0);
                egui::ScrollArea::vertical().id_salt("lov_side_sc").max_height((screen.height() - 180.0).max(200.0)).show(ui, |ui| {
                    self.owner_room_panel(ui);
                });
            });
        });
        ctx.set_visuals(saved_visuals);
        if let Some(g) = ctl {
            self.open_controls(&g);
        }
        if end {
            if let Some(h) = &self.host {
                h.local_stop();
            }
            self.set_overlay(ctx, false);
        } else if open_full {
            self.overlay_to_window(ctx);
        } else if close && self.ctl.is_none() {
            self.set_overlay(ctx, false);
        } else if self.overlay_show_pending > 0 {
            self.overlay_show_pending -= 1;
            if self.overlay_show_pending == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            }
            ctx.request_repaint();
        }
        ctx.request_repaint_after(Duration::from_millis(300));
    }

    /// Sensibilidad del ratón para este PC2 (se guarda con el PC).
    fn sensitivity_slider(&mut self, ui: &mut egui::Ui) {
        let mut k = backend::sensitivity() as f32;
        ui.horizontal(|ui| {
            ui.label(tx!("🖱 Sensibilidad", "🖱 Sensitivity"));
            let r = ui.add(egui::Slider::new(&mut k, 0.2..=5.0).logarithmic(true).fixed_decimals(2).suffix("×"));
            if r.changed() {
                backend::set_sensitivity(k as f64);
            }
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                self.save_sensitivity(k);
            }
            if ui.small_button("1×").on_hover_text(tx!("Igual que en este PC", "Same as on this PC")).clicked() {
                backend::set_sensitivity(1.0);
                self.save_sensitivity(1.0);
            }
        });
    }

    fn save_sensitivity(&mut self, k: f32) {
        if let Some(id) = &self.own_target {
            set_pc_sensitivity(id, k);
            return;
        }
        let (Some(st), Some(i)) = (&self.store, self.last_host) else { return };
        let Some(id) = self.hosts.get(i).map(|h| h.host_id.clone()) else { return };
        let mut hs = st.hosts().unwrap_or_default();
        if let Some(h) = hs.iter_mut().find(|h| h.host_id == id) {
            h.sens = Some(k);
            let _ = st.save_hosts(&hs);
        }
        if let Some(h) = self.hosts.get_mut(i) {
            h.sens = Some(k);
        }
    }

    /// «12 min en esta partida · 34 h 10 min en total» del juego en curso.
    fn play_times_text(&self, games: &[Game]) -> Option<String> {
        let (name, since) = self.play_started.as_ref()?;
        let session = since.elapsed().as_secs();
        let before = games.iter().find(|g| &g.name == name).map(|g| g.played).unwrap_or(0);
        let mut t = tx!("⏱ {} en esta partida", "⏱ {} this session", profile::duration_text(session.max(1)));
        if before > 0 {
            t += &tx!(" · {} en total", " · {} in total", profile::duration_text(before + session));
        }
        Some(t)
    }

    /// Tarjeta del juego en curso (pantalla de juegos del otro PC).
    fn now_playing_card(&mut self, ui: &mut egui::Ui, games: &[Game], status: &crate::library::GameStatus) {
        if !matches!(status.state.as_str(), "abriendo" | "jugando") {
            return;
        }
        let game = games.iter().find(|g| g.name == status.name).cloned();
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            ui.horizontal(|ui| {
                let tex = game.as_ref().and_then(|g| self.remote_texture(&ctx, &g.id));
                card(ui, &status.name, tex.as_ref(), Vec2::new(64.0, 96.0));
                ui.vertical(|ui| {
                    let title = if status.state == "jugando" { tx!("Jugando a «{}»", "Playing «{}»", status.name) } else { tx!("Abriendo «{}»…", "Opening «{}»…", status.name) };
                    ui.label(RichText::new(title).size(18.0).strong());
                    if let Some(t) = self.play_times_text(games) {
                        ui.label(t);
                    }
                    if let Some(g) = &game {
                        let mut extra = g.source.clone();
                        if g.last > 0 {
                            extra += &tx!(" · jugado antes: {}", " · played before: {}", profile::ago(g.last));
                        }
                        ui.label(RichText::new(extra).small().weak());
                    }
                    ui.label(RichText::new(tx!("Ctrl+Mayús+O dentro del juego abre el menú", "Ctrl+Shift+O in the game opens the menu")).small().weak());
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(tx!("▶ Volver al juego", "▶ Back to the game")).strong()).clicked() {
                            if self.overlay {
                                self.set_overlay(&ctx, false);
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                                std::thread::spawn(|| {
                                    std::thread::sleep(Duration::from_millis(150));
                                    backend::focus_video();
                                });
                            }
                        }
                        if ui.button(tx!("Cerrar juego", "Close game")).clicked() {
                            self.send(Cmd::Close);
                        }
                    });
                });
            });
        });
        ui.add_space(6.0);
    }

    /// Del overlay a la ventana normal de Puente (p. ej. al cerrar el juego), sin volver al vídeo.
    fn overlay_to_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.overlay_local) {
            if self.overlay {
                self.overlay = false;
                self.overlay_rect = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
                if let Some(r) = self.saved_rect.take() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(r.min));
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(r.size() - Vec2::new(16.0, 39.0)));
                }
            }
            self.screen = Screen::Clients;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            return;
        }
        if self.overlay {
            self.overlay = false;
            self.overlay_rect = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(egui::WindowLevel::Normal));
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
            if let Some(r) = self.saved_rect.take() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(r.min));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(r.size() - Vec2::new(16.0, 39.0)));
            }
        }
        self.screen = Screen::Remote;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn reload_peers(&mut self) {
        // (las fotos de los otros PCs pueden haber llegado con su perfil)
        self.textures.retain(|k, _| !k.starts_with("p:"));
        if let Some(st) = &self.store {
            self.hosts = st.hosts().unwrap_or_default();
            self.clients = st.clients().unwrap_or_default();
        }
    }

    fn local_tex(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(id) {
            return t.clone();
        }
        let got = self.local_covers.lock().unwrap().get(id).cloned();
        match got {
            Some(data) => {
                let t = data.and_then(|d| load_tex(ctx, &format!("l:{id}"), &d, 264, 396));
                self.textures.insert(id.to_string(), t.clone());
                t
            }
            None => {
                if self.requested.insert(id.to_string()) {
                    if let Some(tx) = &self.cover_req {
                        let _ = tx.send(id.to_string());
                    }
                }
                None
            }
        }
    }

    fn invalidate_local_cover(&mut self, id: &str) {
        self.local_covers.lock().unwrap().remove(id);
        self.textures.remove(id);
        self.requested.remove(id);
    }

    fn remote_texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.remote_tex.get(id) {
            return t.clone();
        }
        let data = self.shared.as_ref()?.lock().unwrap().covers.get(id)?.clone();
        let t = data.and_then(|d| load_tex(ctx, &format!("r:{id}"), &d, 264, 396));
        self.remote_tex.insert(id.to_string(), t.clone());
        t
    }

    fn avatar_tex(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.avatar.is_none() {
            self.avatar = Some(profile::avatar().and_then(|d| load_tex(ctx, "avatar", &d, 128, 128)));
        }
        self.avatar.clone().flatten()
    }

    fn peer_tex(&mut self, ctx: &egui::Context, key: &str) -> Option<egui::TextureHandle> {
        let k = format!("p:{key}");
        if let Some(t) = self.textures.get(&k) {
            return t.clone();
        }
        let t = profile::peer_avatar(key).and_then(|d| load_tex(ctx, &k, &d, 128, 128));
        self.textures.insert(k, t.clone());
        t
    }

    // ------------------------------------------------------------ cabecera

    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let tex = self.avatar_tex(&ctx);
            if avatar_circle(ui, &self.prof.name, tex.as_ref(), 40.0).on_hover_text(tx!("Tu perfil", "Your profile")).clicked() {
                self.screen = Screen::Profile;
            }
            // usuario (de la cuenta) y, debajo, en qué PC estoy
            let user = crate::account::my_name().unwrap_or_else(|| self.prof.name.clone());
            let pc = crate::account::my_label();
            let r = ui
                .vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let a = ui.add(egui::Label::new(RichText::new(&user).size(18.0).strong()).sense(Sense::click()));
                    let b = ui.add(egui::Label::new(RichText::new(tx!("en {pc}", "on {pc}")).small().weak()).sense(Sense::click()));
                    a.clicked() || b.clicked()
                })
                .inner;
            if r {
                self.screen = Screen::Profile;
            }
            ui.add_space(20.0);
            if ui.selectable_label(self.screen == Screen::Home, tx!("Mis juegos", "My games")).clicked() {
                self.search.clear();
                self.screen = Screen::Home;
            }
            let in_hosts = matches!(self.screen, Screen::Hosts | Screen::AddHost | Screen::Password(_) | Screen::Remote);
            if ui.selectable_label(in_hosts, tx!("Mis PCs", "My PCs")).clicked() {
                crate::account::send(puente_proto::AccReq::Get);
                self.search.clear();
                self.reload_peers();
                self.screen = if matches!(self.conn, Conn::Playing) { Screen::Remote } else { Screen::Hosts };
            }
            let in_clients = matches!(self.screen, Screen::Clients | Screen::AddClient | Screen::ClientCfg(_));
            if ui.selectable_label(in_clients, tx!("Este PC", "This PC")).clicked() {
                self.reload_peers();
                self.screen = Screen::Clients;
            }
            let pending = crate::account::invites().len() + crate::account::info().map(|i| i.requests_in.len()).unwrap_or(0);
            let label = if pending > 0 { format!("{} ({pending})", tx!("Amigos", "Friends")) } else { tx!("Amigos", "Friends").to_string() };
            if ui.selectable_label(matches!(self.screen, Screen::Friends | Screen::DeviceCfg(_)), label).clicked() {
                crate::account::send(puente_proto::AccReq::Get);
                self.screen = Screen::Friends;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let green = Color32::from_rgb(90, 200, 120);
                let blue = Color32::from_rgb(110, 170, 255);
                ui.label(RichText::new(crate::update::version_text()).small().weak());
                // Este PC compartiendo (PC2): quién está conectado y a qué juega.
                match (&self.host, &self.host_err) {
                    (Some(h), _) => match h.playing() {
                        Some((key, _)) if key == crate::room::LOCAL_KEY && h.members().len() == 1 => {
                            ui.label(RichText::new(tx!("● Sesión en este PC: esperando a los demás", "● Session on this PC: waiting for others")).color(green).strong())
                        }
                        Some((key, n)) => {
                            let several = h.members().len() > 1;
                            let who = if several { n } else { self.clients.iter().find(|c| c.noise_public == key).map(|c| c.shown_name().to_string()).unwrap_or(n) };
                            let st = backend::game_status();
                            let text = match st.state.as_str() {
                                "abriendo" | "jugando" => tx!("● «{who}» juega aquí a «{}»", "● «{who}» is playing «{}» here", st.name),
                                _ => tx!("● «{who}» conectado a este PC", "● «{who}» connected to this PC"),
                            };
                            ui.label(RichText::new(text).color(green).strong())
                        }
                        None => ui.label(RichText::new(tx!("○ Listo para conexiones", "○ Ready for connections")).weak()),
                    },
                    (None, Some(_)) => ui.label(RichText::new(tx!("○ Sin compartir", "○ Not sharing")).weak()),
                    _ => ui.label(""),
                };
                // Este PC conectado a otro (PC1).
                if matches!(self.conn, Conn::Playing) {
                    let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
                    let to = self.connected_to.clone().unwrap_or_default();
                    let text = match st.state.as_str() {
                        "abriendo" | "jugando" => tx!("▶ Jugando a «{}» en «{to}»", "▶ Playing «{}» on «{to}»", st.name),
                        _ => tx!("▶ Conectado a «{to}»", "▶ Connected to «{to}»"),
                    };
                    ui.separator();
                    ui.label(RichText::new(text).color(blue).strong());
                }
            });
        });
    }

    // ------------------------------------------------------------ inicio: mis juegos

    fn home(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(tx!("Mis juegos", "My games"));
            ui.add_space(12.0);
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tx!("Buscar…", "Search…")).desired_width(220.0));
            if ui.button(tx!("Actualizar", "Refresh")).clicked() {
                self.reload_local();
            }
            sort_picker(ui, &mut self.sort_by);
            ui.label(RichText::new(tx!("{} juegos · clic = jugar aquí · clic derecho = opciones", "{} games · click = play here · right click = options", self.local.len())).weak());
        });
        ui.add_space(6.0);
        let filter = self.search.to_lowercase();
        let mut games: Vec<Game> = self.local.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)).cloned().collect();
        crate::library::sort_games(&mut games, self.sort_by);
        let mut fav: Option<String> = None;
        let ctx = ui.ctx().clone();
        let mut hide: Option<String> = None;
        let mut edit: Option<String> = None;
        let mut ctl_open: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for g in &games {
                    let tex = self.local_tex(&ctx, &g.id);
                    ui.vertical(|ui| {
                        ui.set_width(CARD.x);
                        let r = card(ui, &g.name, tex.as_ref(), CARD);
                        if g.fav {
                            star(ui, r.rect);
                        }
                        let r = r.on_hover_text(game_tip(g));
                        if r.clicked() {
                            backend::launch_local(&g.id);
                        }
                        r.context_menu(|ui| {
                            if ui.button(tx!("Jugar", "Play")).clicked() {
                                backend::launch_local(&g.id);
                                ui.close();
                            }
                            if ui.button(if g.fav { tx!("Quitar de favoritos", "Remove from favorites") } else { tx!("★ Favorito", "★ Favorite") }).clicked() {
                                fav = Some(g.id.clone());
                                ui.close();
                            }
                            if ui.button(tx!("Editar (nombre, carátula)…", "Edit (name, cover)…")).clicked() {
                                edit = Some(g.name.clone());
                                ui.close();
                            }
                            if ui.button(tx!("🎮 Controles…", "🎮 Controls…")).clicked() {
                                ctl_open = Some(g.name.clone());
                                ui.close();
                            }
                            if ui.button(tx!("Ocultar", "Hide")).clicked() {
                                hide = Some(g.id.clone());
                                ui.close();
                            }
                        });
                        ui.label(RichText::new(&g.name).small());
                    });
                }
            });
        });
        if let Some(g) = ctl_open {
            self.open_controls(&g);
        }
        if let Some(id) = hide {
            let mut c = profile::games_cfg().remove(&id).unwrap_or_default();
            c.hidden = true;
            let _ = profile::set_game_cfg(&id, c);
            self.reload_local();
        }
        if let Some(id) = fav {
            let mut c = profile::games_cfg().remove(&id).unwrap_or_default();
            c.favorite = !c.favorite;
            let _ = profile::set_game_cfg(&id, c);
            self.reload_local();
        }
        if let Some(name) = edit {
            self.search = name;
            self.screen = Screen::Profile;
        }
    }

    // ------------------------------------------------------------ perfil

    fn profile_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.heading(tx!("Tu perfil", "Your profile"));
        self.account_panel(ui);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let tex = self.avatar_tex(&ctx);
            avatar_circle(ui, &self.prof.name, tex.as_ref(), 72.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(tx!("Nombre:", "Name:"));
                    if ui.add(egui::TextEdit::singleline(&mut self.prof.name).desired_width(220.0)).lost_focus() {
                        let _ = profile::save_profile(&self.prof);
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tx!("Cambiar foto…", "Change photo…")).clicked() {
                        if let Some(d) = pick_image() {
                            match profile::set_avatar(&d) {
                                Ok(()) => self.avatar = None,
                                Err(e) => self.msg = tx!("Esa imagen no vale: {e:#}", "That image can't be used: {e:#}"),
                            }
                        }
                    }
                    if ui.button(tx!("Quitar foto", "Remove photo")).clicked() {
                        profile::clear_avatar();
                        self.avatar = None;
                    }
                });
                ui.label(RichText::new(tx!("Tu nombre y tu foto los verán los PCs con los que te conectes.", "PCs you connect with will see your name and photo.")).weak());
                ui.horizontal(|ui| {
                    ui.label(tx!("Tema:", "Theme:"));
                    let before = self.prof.theme.clone();
                    ui.selectable_value(&mut self.prof.theme, String::new(), tx!("Como Windows", "Like Windows"));
                    ui.selectable_value(&mut self.prof.theme, "oscuro".to_string(), tx!("Oscuro", "Dark"));
                    ui.selectable_value(&mut self.prof.theme, "claro".to_string(), tx!("Claro", "Light"));
                    if self.prof.theme != before {
                        let _ = profile::save_profile(&self.prof);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tx!("Idioma:", "Language:"));
                    let before = self.prof.lang.clone();
                    ui.selectable_value(&mut self.prof.lang, String::new(), "Español");
                    ui.selectable_value(&mut self.prof.lang, "en".to_string(), "English");
                    if self.prof.lang != before {
                        let _ = profile::save_profile(&self.prof);
                    }
                });
            });
        });
        ui.add_space(6.0);
        ui.label(RichText::new(tx!("Al jugar en otro PC:", "When playing on another PC:")).strong());
        let mut changed = false;
        changed |= ui
            .checkbox(&mut self.prof.auto_quality, tx!("Calidad según el juego (competitivos: más fps y menos retraso · tranquilos: menos fps y mejor imagen)", "Quality by game (competitive: more fps, less delay · calm: fewer fps, better picture)"))
            .on_hover_text(tx!("Clic derecho en un juego del otro PC para elegirlo a mano", "Right-click a game on the other PC to choose it yourself"))
            .changed();
        changed |= ui.checkbox(&mut self.prof.battery_saver, tx!("Ahorro con batería: si este portátil está desenchufado, menos calidad para que dure más", "Battery saver: when this laptop is unplugged, lower quality so it lasts longer")).changed();
        if self.prof.battery_saver {
            ui.horizontal_wrapped(|ui| {
                ui.add_space(24.0);
                let sv = &mut self.prof.saver;
                ui.label(tx!("Con batería, como mucho:", "On battery, at most:"));
                egui::ComboBox::from_id_salt("ahorro_res")
                    .selected_text(if sv.height == 0 { tx!("resolución normal", "normal resolution") } else { format!("{}p", sv.height) })
                    .show_ui(ui, |ui| {
                        for (h, t) in [(540, "540p".to_string()), (720, "720p".to_string()), (900, "900p".to_string()), (0, tx!("resolución normal", "normal resolution"))] {
                            changed |= ui.selectable_value(&mut sv.height, h, t).changed();
                        }
                    });
                egui::ComboBox::from_id_salt("ahorro_fps").selected_text(format!("{} fps", sv.fps)).show_ui(ui, |ui| {
                    for f in [30, 45, 60] {
                        changed |= ui.selectable_value(&mut sv.fps, f, format!("{f} fps")).changed();
                    }
                });
                changed |= ui.add(egui::Slider::new(&mut sv.mbps, 2..=20).suffix(" Mbps")).changed();
            });
        }
        let mut st = backend::stats_overlay_saved(&self.prof);
        if ui.checkbox(&mut st, tx!("Estadísticas encima del vídeo (Ctrl+Mayús+I)", "Stats over the video (Ctrl+Shift+I)")).changed() {
            self.prof.stats_overlay = st;
            backend::set_stats_overlay(st);
        }
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.heading(tx!("Tus juegos", "Your games"));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tx!("Buscar…", "Search…")).desired_width(200.0));
            if ui.button(tx!("Añadir un juego (.exe)…", "Add a game (.exe)…")).clicked() {
                if let Some(f) = rfd::FileDialog::new().add_filter("Programa", &["exe"]).pick_file() {
                    let name = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    match backend::add_custom(f, name) {
                        Ok(()) => self.reload_local(),
                        Err(e) => self.msg = format!("{e:#}"),
                    }
                }
            }
        });
        if !self.msg.is_empty() {
            ui.label(&self.msg);
        }
        let filter = self.search.to_lowercase();
        let rows: Vec<(Game, GameCfg)> = self
            .local_all
            .iter()
            .filter(|(g, c)| filter.is_empty() || g.name.to_lowercase().contains(&filter) || c.name.as_ref().is_some_and(|n| n.to_lowercase().contains(&filter)))
            .cloned()
            .collect();
        let mut changed: Option<(String, GameCfg)> = None;
        let mut reload = false;
        let mut cover_changed: Option<String> = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for (g, c) in rows {
                ui.horizontal(|ui| {
                    let tex = self.local_tex(&ctx, &g.id);
                    let shown = c.name.clone().unwrap_or_else(|| g.name.clone());
                    card(ui, &shown, tex.as_ref(), Vec2::new(48.0, 72.0));
                    ui.vertical(|ui| {
                        let mut name = shown.clone();
                        ui.horizontal(|ui| {
                            let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(260.0));
                            ui.label(RichText::new(format!("({})", g.source)).weak());
                            if r.changed() {
                                let mut nc = c.clone();
                                nc.name = if name.trim().is_empty() || name == g.name { None } else { Some(name.clone()) };
                                changed = Some((g.id.clone(), nc));
                            }
                            if r.lost_focus() {
                                reload = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            if ui.button(tx!("Cambiar carátula…", "Change cover…")).clicked() {
                                if let Some(d) = pick_image() {
                                    if profile::set_own_cover(&g.id, &d).is_ok() {
                                        cover_changed = Some(g.id.clone());
                                    }
                                }
                            }
                            if c.cover && ui.button(tx!("Quitar carátula", "Remove cover")).clicked() {
                                let _ = profile::clear_own_cover(&g.id);
                                cover_changed = Some(g.id.clone());
                            }
                            let mut hidden = c.hidden;
                            if ui.checkbox(&mut hidden, "Oculto").changed() {
                                let mut nc = c.clone();
                                nc.hidden = hidden;
                                changed = Some((g.id.clone(), nc));
                                reload = true;
                            }
                            let mut favorite = c.favorite;
                            if ui.checkbox(&mut favorite, tx!("★ Favorito", "★ Favorite")).changed() {
                                let mut nc = c.clone();
                                nc.favorite = favorite;
                                changed = Some((g.id.clone(), nc));
                                reload = true;
                            }
                            let open = self.open_opts.as_deref() == Some(g.id.as_str());
                            if ui.selectable_label(open, tx!("Más opciones…", "More options…")).clicked() {
                                self.open_opts = if open { None } else { Some(g.id.clone()) };
                            }
                        });
                        if self.open_opts.as_deref() == Some(g.id.as_str()) {
                            let mut nc = c.clone();
                            let mut any = false;
                            ui.horizontal(|ui| {
                                ui.label("Argumentos:");
                                any |= ui.add(egui::TextEdit::singleline(&mut nc.args).hint_text(tx!("p. ej. -windowed -dx11", "e.g. -windowed -dx11")).desired_width(220.0)).changed();
                            });
                            any |= ui.checkbox(&mut nc.admin, tx!("Abrir como administrador", "Run as administrator")).changed();
                            any |= ui.checkbox(&mut nc.virtual_display, tx!("Abrir en una pantalla virtual con la resolución del otro PC (para jugar con los monitores de este PC apagados)", "Open on a virtual display with the other PC's resolution (to play with this PC's monitors off)")).changed();
                            if any {
                                changed = Some((g.id.clone(), nc));
                            }
                        }
                    });
                });
                ui.separator();
            }
        });
        if let Some(id) = cover_changed {
            self.invalidate_local_cover(&id);
            reload = true;
        }
        if let Some((id, c)) = changed {
            let _ = profile::set_game_cfg(&id, c);
            if let Some(row) = self.local_all.iter_mut().find(|(g, _)| g.id == id) {
                row.1 = profile::games_cfg().remove(&id).unwrap_or_default();
            }
        }
        if reload {
            self.reload_local();
        }
    }

    // ------------------------------------------------------------ conectarme a un PC (PC2)

    fn hosts_screen(&mut self, ui: &mut egui::Ui) {
        if self.need_account(ui) {
            return;
        }
        ui.heading(tx!("Mis PCs", "My PCs"));
        ui.label(RichText::new(tx!("Los PCs a cargo de tu cuenta. Elige uno para jugar a sus juegos desde aquí.", "The PCs your account controls. Pick one to play its games from here.")).weak());
        if !self.msg.is_empty() {
            ui.label(&self.msg);
        }
        if let Some(Err(e)) = self.wake_res.lock().unwrap().take() {
            self.msg = tx!("Encendido desde fuera: {e}", "Remote wake-up: {e}");
        }
        ui.add_space(10.0);
        let pcs = crate::account::my_pcs();
        if pcs.is_empty() {
            ui.label(tx!("Aún no tienes otros PCs. Vincula otro PC a tu cuenta desde tu perfil (pulsa tu nombre arriba).", "You don't have other PCs yet. Link another PC to your account from your profile (click your name above)."));
            return;
        }
        let busy = matches!(self.conn, Conn::Connecting(_));
        let user = crate::account::my_name().unwrap_or_default();
        let mut go: Option<crate::account::MyPc> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
            for pc in &pcs {
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    let r = avatar_circle(ui, &pc.label, None, 96.0).on_hover_text(&pc.id);
                    ui.label(RichText::new(crate::account::display(&user, &pc.label, crate::account::my_pc_count())).strong());
                    let st = if !pc.online {
                        RichText::new(tx!("○ apagado", "○ off")).weak()
                    } else if pc.away {
                        RichText::new(tx!("○ en otra sesión", "○ in another session")).color(Color32::from_rgb(230, 180, 80))
                    } else if pc.local {
                        RichText::new(if pc.game.is_empty() {
                            tx!("● en una sesión propia ({} jugando)", "● in its own session ({} playing)", pc.players)
                        } else {
                            tx!("● sesión propia: «{}» ({} jugando)", "● own session: «{}» ({} playing)", pc.game, pc.players)
                        })
                        .color(Color32::from_rgb(110, 170, 255))
                    } else if !pc.game.is_empty() {
                        RichText::new(tx!("● jugando a «{}»", "● playing «{}»", pc.game)).color(Color32::from_rgb(90, 200, 120))
                    } else {
                        RichText::new(tx!("● encendido", "● on")).color(Color32::from_rgb(90, 200, 120))
                    };
                    ui.label(st.small());
                    if pc.online && pc.away {
                        ui.add_enabled(false, egui::Button::new(tx!("Conectar", "Connect")))
                            .on_disabled_hover_text(tx!("Ese PC está jugando en otro PC ahora mismo: no se puede usar a la vez", "That PC is playing on another PC right now: it can't be used at the same time"));
                    } else if pc.online && pc.local {
                        ui.label(RichText::new(tx!("No puedes controlarlo: alguien lo está usando", "You can't control it: someone is using it")).small().weak());
                        if ui
                            .add_enabled(!busy && pc.join.is_some(), egui::Button::new(tx!("🎮 Entrar como J2", "🎮 Join as P2")))
                            .on_hover_text(tx!("Te unes a su partida como un jugador más (sin admin; tu teclado y ratón van como un mando)", "Join their game as one more player (no admin; your keyboard and mouse work as a controller)"))
                            .clicked()
                        {
                            go = Some(pc.clone());
                        }
                    } else if pc.online {
                        if ui.add_enabled(!busy && pc.join.is_some(), egui::Button::new(tx!("Conectar", "Connect"))).clicked() || (r.clicked() && pc.join.is_some() && !busy) {
                            go = Some(pc.clone());
                        }
                    } else if self.waking.as_ref().is_some_and(|(id, _)| *id == pc.id) {
                        let secs = self.waking.as_ref().map(|(_, t)| t.elapsed().as_secs()).unwrap_or(0);
                        ui.label(RichText::new(tx!("⏻ Encendiendo… {}:{:02} (se conecta solo)", "⏻ Turning on… {}:{:02} (connects by itself)", secs / 60, secs % 60)).color(Color32::from_rgb(230, 180, 80)));
                        if ui.small_button(tx!("Dejarlo", "Stop waiting")).clicked() {
                            self.waking = None;
                        }
                    } else if (pc.wake || !pc.macs.is_empty())
                        && ui
                            .button(tx!("⏻ Encender y conectar", "⏻ Turn on and connect"))
                            .on_hover_text(tx!("Lo enciende aunque esté apagado (si está preparado) y te conecta en cuanto arranque", "Turns it on even if it's off (if it's set up) and connects as soon as it boots"))
                            .clicked()
                    {
                        crate::library::wake(&pc.macs);
                        crate::encendido::relay(&pc.macs);
                        if pc.wake {
                            crate::account::send(puente_proto::AccReq::Wake { device: pc.id.clone(), delay_secs: 0 });
                        } else {
                            let (id, macs) = (pc.id.clone(), pc.macs.clone());
                            let res = self.wake_res.clone();
                            std::thread::spawn(move || {
                                let r = crate::connect::wake_remote(&crate::connect::ServerInfo::default(), &id, &macs);
                                *res.lock().unwrap() = Some(r.map_err(|e| format!("{e:#}")));
                            });
                        }
                        self.waking = Some((pc.id.clone(), std::time::Instant::now()));
                        self.msg = tx!("Encendiendo «{}»: tarda 1-2 min y te conectas solo.", "Turning on «{}»: it takes 1-2 min and you'll connect by yourself.", pc.label);
                    }
                });
            }
        });
        // encendiendo: en cuanto aparezca encendido (con datos para conectar), conectar
        if let Some((id, t)) = self.waking.clone() {
            if let Some(pc) = pcs.iter().find(|p| p.id == id && p.online && p.join.is_some()) {
                self.waking = None;
                if go.is_none() && !busy {
                    self.msg = tx!("«{}» ya está encendido: conectando…", "«{}» is on: connecting…", pc.label);
                    go = Some(pc.clone());
                }
            } else if t.elapsed() > Duration::from_secs(240) {
                self.waking = None;
                self.msg = tx!(
                    "No se ha encendido en 4 min. En ese PC: Este PC → Encendido a distancia (analizar y preparar), y revisa la BIOS.",
                    "It didn't turn on in 4 min. On that PC: This PC → Remote power-on (analyze and set up), and check the BIOS."
                );
            } else {
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
        }
        if let Some(pc) = go {
            self.connect_own(pc.id.clone());
        }
    }

    /// Sin cuenta todavía: se enseña la bienvenida (crear o vincular). Devuelve true si la enseñó.
    fn need_account(&mut self, ui: &mut egui::Ui) -> bool {
        match crate::account::info() {
            Some(i) if i.name.is_some() => false,
            Some(i) => {
                self.welcome_screen(ui, i.pending_link.clone());
                true
            }
            None => {
                ui.label(RichText::new(if crate::account::online() { tx!("Cargando tu cuenta…", "Loading your account…") } else { tx!("Conectando con el servidor de Puente…", "Connecting to the Puente server…") }).weak());
                true
            }
        }
    }

    /// Crear una cuenta (este PC queda a su cargo) o pedir que este PC pase a una cuenta existente.
    fn welcome_screen(&mut self, ui: &mut egui::Ui, pending: Option<String>) {
        use puente_proto::AccReq;
        ui.heading(tx!("Bienvenido a Puente", "Welcome to Puente"));
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
        if let Some(acc) = pending {
            ui.add_space(8.0);
            ui.label(RichText::new(tx!("Has pedido que este PC pase a la cuenta «{acc}». Acéptalo desde uno de sus PCs (perfil → peticiones).", "You asked for this PC to join the account «{acc}». Accept it from one of its PCs (profile → requests).")).strong());
            ui.add_space(8.0);
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tx!("Crear una cuenta (este PC quedará a su cargo)", "Create an account (this PC will belong to it)")).strong());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.f_name).hint_text(tx!("nombre de usuario", "username")).desired_width(170.0));
            ui.add(egui::TextEdit::singleline(&mut self.f_pw).password(true).hint_text(tx!("contraseña", "password")).desired_width(130.0));
            ui.add(egui::TextEdit::singleline(&mut self.f_pw2).password(true).hint_text(tx!("repítela", "repeat it")).desired_width(130.0));
            let ok = !self.f_name.trim().is_empty() && self.f_pw.chars().count() >= 4 && self.f_pw == self.f_pw2;
            if ui.add_enabled(ok, egui::Button::new(tx!("Crear cuenta", "Create account"))).clicked() {
                crate::account::send(AccReq::Register { name: self.f_name.trim().to_string(), label: self.prof.name.clone(), password: self.f_pw.clone() });
                self.f_pw.clear();
                self.f_pw2.clear();
            }
        });
        if !self.f_pw2.is_empty() && self.f_pw != self.f_pw2 {
            ui.label(RichText::new(tx!("Las contraseñas no coinciden", "Passwords don't match")).small().color(Color32::LIGHT_RED));
        }
        ui.add_space(14.0);
        ui.label(RichText::new(tx!("O vincular este PC a una cuenta que ya tienes", "Or link this PC to an account you already have")).strong());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.f_link).hint_text(tx!("tu usuario", "your username")).desired_width(170.0));
            if ui.add_enabled(!self.f_link.trim().is_empty(), egui::Button::new(tx!("Pedir vincular", "Request link"))).on_hover_text(tx!("La aceptas desde otro de tus PCs", "You accept it from another of your PCs")).clicked() {
                crate::account::send(AccReq::LinkRequest { name: self.f_link.trim().to_string(), label: self.prof.name.clone() });
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.f_code).hint_text(tx!("código de vinculación", "link code")).desired_width(170.0));
            if ui.add_enabled(!self.f_code.trim().is_empty(), egui::Button::new(tx!("Vincular con código", "Link with code"))).on_hover_text(tx!("El código sale en el perfil de otro de tus PCs", "The code is shown in the profile of another of your PCs")).clicked() {
                crate::account::send(AccReq::Link { code: self.f_code.trim().to_string(), label: self.prof.name.clone() });
                self.f_code.clear();
            }
        });
    }

    /// Conectar con otro PC de mi cuenta (por su ID; los datos para conectar, frescos).
    fn connect_own(&mut self, id: String) {
        let Some(pc) = crate::account::my_pcs().into_iter().find(|p| p.id == id) else { return };
        let Some(join) = pc.join.clone() else {
            self.msg = tx!("«{}» no está disponible ahora", "«{}» isn't available now", pc.label);
            return;
        };
        let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
        if self.reconnecting {
            if let Some(old) = &self.shared {
                let o = old.lock().unwrap();
                let mut n = shared.lock().unwrap();
                n.games = o.games.clone();
                n.covers = o.covers.clone();
                n.status = o.status.clone();
                n.clipboard = o.clipboard;
            }
        }
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        let link = UiLink { cmds: cmd_rx, shared: shared.clone() };
        let user = crate::account::my_name().unwrap_or_default();
        self.connected_to = Some(crate::account::display(&user, &pc.label, crate::account::my_pc_count()));
        self.own_target = Some(id.clone());
        self.user_quit = false;
        backend::set_sensitivity(pc_sensitivity(&id) as f64);
        backend::set_view_monitor(pc_monitor(&id).unwrap_or(crate::net::VIEW_DEFAULT));
        std::thread::Builder::new().name("sesion".into()).spawn(move || backend::play_owner(join, link, res_tx)).ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.remote_tex.clear();
        self.conn = Conn::Connecting(res_rx);
        if !self.reconnecting {
            self.joining_guest = true; // (mismo manejo: al conectar, a la pantalla de juegos)
            self.msg = tx!("Conectando…", "Connecting…").into();
        }
    }

    fn select_host(&mut self, i: usize) {
        self.pw.clear();
        self.remember = false;
        if let (Some(st), Some(h)) = (&self.store, self.hosts.get(i)) {
            if let Some(p) = st.saved_password(&h.host_id) {
                self.pw = p;
                self.remember = true;
            }
            self.q_fps = h.fps.unwrap_or(60);
            self.mbps = h.mbps.unwrap_or(15);
            self.q_codec = h.codec.clone().unwrap_or_else(|| "auto".into());
            self.q_res = h.res;
        }
        self.msg.clear();
        self.last_host = Some(i);
        self.screen = Screen::Password(i);
    }

    fn password_screen(&mut self, ui: &mut egui::Ui, i: usize) {
        let Some(h) = self.hosts.get(i).cloned() else {
            self.screen = Screen::Hosts;
            return;
        };
        if let Conn::Connecting(rx) = &self.conn {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    self.conn = Conn::Playing;
                    self.msg.clear();
                    self.reconnects = 0;
                    self.screen = Screen::Remote;
                    return;
                }
                Ok(Err(e)) => {
                    self.conn = Conn::Idle;
                    if (1..5).contains(&self.reconnects) && !self.user_quit && !self.reconnecting {
                        tracing::info!("reconexión fallida ({e}); reintento");
                        self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                    }
                    self.msg = e;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.conn = Conn::Idle,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        if ui.button(tx!("← Volver", "← Back")).clicked() {
            self.screen = Screen::Hosts;
            self.reconnect_at = None;
            self.user_quit = true;
            return;
        }
        ui.add_space(10.0);
        let ctx = ui.ctx().clone();
        let tex = self.peer_tex(&ctx, &h.noise_public);
        ui.horizontal(|ui| {
            avatar_circle(ui, h.shown_name(), tex.as_ref(), 64.0);
            ui.heading(h.shown_name());
        });
        ui.add_space(10.0);
        let busy = matches!(self.conn, Conn::Connecting(_));
        let mut go = false;
        ui.horizontal(|ui| {
            ui.label(tx!("Contraseña de la conexión:", "Connection password:"));
            let r = ui.add(egui::TextEdit::singleline(&mut self.pw).password(true).desired_width(220.0));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
        });
        ui.checkbox(&mut self.remember, tx!("Recordar en este PC", "Remember on this PC"));
        egui::CollapsingHeader::new(tx!("Calidad (se recuerda para este PC)", "Quality (remembered for this PC)")).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(tx!("Modo:", "Mode:"));
                if ui.button(tx!("Wi-Fi", "Wi-Fi")).clicked() {
                    (self.q_fps, self.mbps, self.q_codec, self.q_res) = (60, 10, "auto".into(), None);
                }
                if ui.button(tx!("Cable", "Wired")).clicked() {
                    (self.q_fps, self.mbps, self.q_codec, self.q_res) = (60, 30, "auto".into(), None);
                }
                if ui.button(tx!("Datos móviles", "Mobile data")).clicked() {
                    (self.q_fps, self.mbps, self.q_codec, self.q_res) = (30, 4, "auto".into(), Some((1280, 720)));
                }
            });
            ui.horizontal(|ui| {
                ui.label(tx!("Mbps máximos:", "Max Mbps:"));
                ui.add(egui::Slider::new(&mut self.mbps, 2..=80));
            });
            ui.horizontal(|ui| {
                ui.label(tx!("FPS:", "FPS:"));
                for f in [30, 60, 120, 144] {
                    ui.selectable_value(&mut self.q_fps, f, f.to_string());
                }
            });
            ui.horizontal(|ui| {
                ui.label(tx!("Resolución:", "Resolution:"));
                ui.selectable_value(&mut self.q_res, None, tx!("La de esta pantalla", "This screen's"));
                for r in [(1920, 1080), (1600, 900), (1280, 720)] {
                    ui.selectable_value(&mut self.q_res, Some(r), format!("{}x{}", r.0, r.1));
                }
            });
            ui.horizontal(|ui| {
                ui.label(tx!("Códec:", "Codec:"));
                for (c, l) in [("auto", tx!("Automático", "Automatic")), ("hevc", "HEVC".to_string()), ("h264", "H.264".to_string()), ("av1", "AV1".to_string())] {
                    ui.selectable_value(&mut self.q_codec, c.to_string(), l);
                }
            });
        });
        ui.add_space(8.0);
        if ui.add_enabled(!busy && !self.pw.is_empty(), egui::Button::new(if busy { tx!("Conectando…", "Connecting…") } else { tx!("Entrar", "Enter") })).clicked() {
            go = true;
        }
        if go && !busy && !self.pw.is_empty() {
            self.connect(h);
        }
        if !self.msg.is_empty() {
            ui.add_space(6.0);
            ui.label(&self.msg);
        }
    }

    fn connect(&mut self, mut host: PairedHost) {
        self.user_quit = false;
        backend::set_sensitivity(host.sens.unwrap_or(1.0) as f64);
        self.session_pw = self.pw.clone();
        if let Some(st) = &self.store {
            let _ = st.save_password(&host.host_id, self.remember.then_some(self.pw.as_str()));
            (host.fps, host.mbps, host.codec, host.res) = (Some(self.q_fps), Some(self.mbps), Some(self.q_codec.clone()), self.q_res);
            let mut hs = st.hosts().unwrap_or_default();
            if let Some(h) = hs.iter_mut().find(|h| h.host_id == host.host_id) {
                (h.fps, h.mbps, h.codec, h.res) = (host.fps, host.mbps, host.codec.clone(), host.res);
                let _ = st.save_hosts(&hs);
            }
        }
        let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
        if self.reconnecting {
            // (se sigue viendo la biblioteca mientras tanto, sin parpadeos)
            if let Some(old) = &self.shared {
                let o = old.lock().unwrap();
                let mut n = shared.lock().unwrap();
                n.games = o.games.clone();
                n.covers = o.covers.clone();
                n.status = o.status.clone();
                n.clipboard = o.clipboard;
            }
        }
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        let (pw, mbps) = (self.pw.clone(), self.mbps);
        let link = UiLink { cmds: cmd_rx, shared: shared.clone() };
        self.connected_to = Some(host.shown_name().to_string());
        std::thread::Builder::new().name("sesion".into()).spawn(move || backend::play(host, pw, mbps, link, res_tx)).ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.remote_tex.clear();
        self.conn = Conn::Connecting(res_rx);
        if !self.reconnecting {
            self.msg = tx!("Conectando…", "Connecting…").into();
        }
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(c);
        }
    }

    fn add_host_screen(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.pair_rx {
            if let Ok(r) = rx.try_recv() {
                self.pair_rx = None;
                match r {
                    Ok(name) => {
                        self.msg = tx!("¡Agregado «{name}»!", "«{name}» added!");
                        self.reload_peers();
                        self.screen = Screen::Hosts;
                        return;
                    }
                    Err(e) => self.msg = e,
                }
            }
        }
        if ui.button(tx!("← Volver", "← Back")).clicked() {
            self.msg.clear();
            self.screen = Screen::Hosts;
            return;
        }
        ui.heading(tx!("Agregar un PC", "Add a PC"));
        ui.label(tx!("En el otro PC: Puente → Mis conexiones → Agregar. Te mostrará su ID y un código de un solo uso.", "On the other PC: Puente → My connections → Add. It will show its ID and a one-time code."));
        ui.add_space(8.0);
        egui::Grid::new("pair").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label(tx!("ID del PC:", "PC ID:"));
            ui.add(egui::TextEdit::singleline(&mut self.pair[0]).hint_text("ABCD-EFGH-IJKL-MNOP").desired_width(240.0));
            ui.end_row();
            ui.label(tx!("Código:", "Code:"));
            ui.add(egui::TextEdit::singleline(&mut self.pair[1]).desired_width(240.0));
            ui.end_row();
            ui.label(tx!("Contraseña de la conexión:", "Connection password:"));
            ui.add(egui::TextEdit::singleline(&mut self.pair[2]).password(true).desired_width(240.0));
            ui.end_row();
            ui.label(tx!("Repítela:", "Repeat it:"));
            ui.add(egui::TextEdit::singleline(&mut self.pair[3]).password(true).desired_width(240.0));
            ui.end_row();
        });
        if let Some(st) = &self.store {
            if let Ok(me) = st.identity() {
                ui.label(RichText::new(tx!("El otro PC verá la huella {}: compruébala antes de aceptar.", "The other PC will see the fingerprint {}: check it before accepting.", crate::store::huella(&me.noise_public))).weak());
            }
        }
        ui.add_space(6.0);
        let busy = self.pair_rx.is_some();
        if ui.add_enabled(!busy, egui::Button::new(if busy { tx!("Esperando a que acepten en el otro PC…", "Waiting for the other PC to accept…") } else { tx!("Agregar", "Add") })).clicked() {
            if self.pair[2].chars().count() < crate::auth::MIN_PASSWORD {
                self.msg = tx!("La contraseña debe tener al menos {} caracteres.", "The password must have at least {} characters.", crate::auth::MIN_PASSWORD);
            } else if self.pair[2] != self.pair[3] {
                self.msg = tx!("Las contraseñas no coinciden.", "The passwords don't match.").into();
            } else {
                let (tx, rx) = mpsc::channel();
                let (id, code, pw) = (self.pair[0].trim().to_string(), self.pair[1].trim().to_string(), self.pair[2].clone());
                std::thread::spawn(move || {
                    let r = (|| -> anyhow::Result<String> {
                        let st = Store::open()?;
                        Ok(crate::connect::pair(&st, &crate::connect::ServerInfo::default(), &id, &code, &pw)?.name)
                    })();
                    let _ = tx.send(r.map_err(|e| tx!("No se pudo agregar: {e:#}", "Couldn't add it: {e:#}")));
                });
                self.pair_rx = Some(rx);
                self.msg = tx!("Conectando… acepta la petición en el otro PC.", "Connecting… accept the request on the other PC.").into();
            }
        }
        if !self.msg.is_empty() {
            ui.label(&self.msg);
        }
    }

    fn remote_screen(&mut self, ui: &mut egui::Ui) {
        // (con un juego abierto lo dice la tarjeta del juego; esta barra es para «Ver el escritorio»)
        let in_game = self.shared.as_ref().is_some_and(|s| {
            let g = s.lock().unwrap();
            g.show_video && !matches!(g.status.state.as_str(), "abriendo" | "jugando")
        });
        if in_game {
            ui.horizontal(|ui| {
                let back = ui.add(egui::Button::new(RichText::new(tx!("▶ Volver al juego", "▶ Back to the game")).size(18.0).strong()).min_size(Vec2::new(220.0, 36.0)));
                if back.clicked() {
                    let ctx = ui.ctx().clone();
                    if self.overlay {
                        self.set_overlay(&ctx, false);
                    } else {
                        backend::focus_video();
                    }
                }
                ui.label(RichText::new(tx!("En la partida, Ctrl+Mayús+O abre y cierra este menú", "In game, Ctrl+Shift+O opens and closes this menu")).weak());
            });
            ui.separator();
        }
        // pide el escritorio pero el otro PC no lo enseña: decir por qué (si no, solo se ve negro)
        let desk_why = self.shared.as_ref().map(|s| s.lock().unwrap()).filter(|g| g.show_video).map(|g| g.status.desk.clone()).unwrap_or_default();
        if !desk_why.is_empty() {
            ui.label(RichText::new(tx!("⚠ No se ve el escritorio: {}", "⚠ The desktop isn't shown: {}", desk_why)).strong().color(Color32::from_rgb(230, 180, 80)));
            ui.separator();
        }
        let (running, err, games, status) = match &self.shared {
            Some(s) => {
                let g = s.lock().unwrap();
                (g.running, g.error.clone(), g.games.clone(), g.status.clone())
            }
            None => (false, None, Vec::new(), Default::default()),
        };
        if !running && !self.reconnecting {
            // (si se perdió o el otro PC pidió reconectar, lo gestiona update(): no salir antes)
            if matches!(self.conn, Conn::Playing) {
                return;
            }
            self.conn = Conn::Idle;
            self.msg = err.map(|e| tx!("La conexión terminó: {e}", "The connection ended: {e}")).unwrap_or_else(|| tx!("Conexión terminada.", "Connection ended.").into());
            self.screen = Screen::Hosts;
            return;
        }
        if self.reconnecting {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tx!("Reconectando con el otro PC…", "Reconnecting to the other PC…"));
            });
        }
        self.now_playing_card(ui, &games, &status);
        // la partida (jugadores, invitar, chat), plegable para que no tape los juegos
        let several = self.shared.as_ref().is_some_and(|s| s.lock().unwrap().room.as_ref().is_some_and(|r| r.members.len() > 1));
        let unread = self.shared.as_ref().map(|s| s.lock().unwrap().chat_unread).unwrap_or(0);
        let title = if unread > 0 { tx!("👥 Partida · 💬 {unread} sin leer", "👥 Game · 💬 {unread} unread") } else { tx!("👥 Partida (jugadores, invitar, chat)", "👥 Game (players, invite, chat)") };
        egui::CollapsingHeader::new(title).id_salt("partida").default_open(several).show(ui, |ui| {
            self.room_panel(ui, true);
            self.chat_panel(ui, 5);
        });
        ui.horizontal(|ui| {
            ui.heading(tx!("Juegos del otro PC", "The other PC's games"));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text(tx!("Buscar…", "Search…")).desired_width(200.0));
            match status.state.as_str() {
                "desbloqueando" => ui.label(format!("«{}»: {}", status.name, status.msg)),
                "abriendo" if !status.msg.is_empty() => ui.label(format!("«{}»: {}", status.name, status.msg)),
                "abriendo" | "jugando" => ui.label(""), // (la tarjeta de arriba)
                "cerrando" => ui.label(tx!("Cerrando «{}»…", "Closing «{}»…", status.name)),
                "bloqueado" | "error" => ui.label(RichText::new(format!("«{}»: {}", status.name, status.msg)).color(Color32::LIGHT_RED)),
                _ => ui.label(RichText::new(tx!("Clic en un juego para jugarlo", "Click a game to play it")).weak()),
            };
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button("PC ⏻", |ui| {
                    if ui.button(tx!("Apagar el otro PC", "Shut down the other PC")).clicked() {
                        self.power_confirm = Some(1);
                        ui.close();
                    }
                    if ui.button(tx!("Reiniciar el otro PC", "Restart the other PC")).clicked() {
                        self.power_confirm = Some(2);
                        ui.close();
                    }
                    if ui.button(tx!("Suspender el otro PC", "Suspend the other PC")).clicked() {
                        self.power_confirm = Some(3);
                        ui.close();
                    }
                });
                if let Some(s) = &self.shared {
                    let mut g = s.lock().unwrap();
                    ui.checkbox(&mut g.show_video, tx!("Ver el escritorio", "Show the desktop")).on_hover_text(tx!("Solo si ese PC te ha dado permiso de escritorio completo; si no, se ve en negro", "Only if that PC gave you full desktop permission; otherwise it's black"));
                }
                if ui.button("Desconectar").clicked() {
                    if let Some(s) = &self.shared {
                        s.lock().unwrap().quit = true;
                    }
                }
            });
        });
        if matches!(status.state.as_str(), "abriendo" | "jugando") {
            ui.label(RichText::new(backend::stats_text()).small().weak());
        }
        if self.shared.as_ref().is_some_and(|s| s.lock().unwrap().locked) {
            ui.label(RichText::new(tx!(
                "🔒 Ese PC está bloqueado: al abrir un juego se desbloquea solo (si tiene el PIN guardado). Con «Ver el escritorio» ves su pantalla de bloqueo y la manejas tú.",
                "🔒 That PC is locked: opening a game unlocks it (if its PIN is saved). With «Show the desktop» you see its lock screen and control it yourself."
            )).color(Color32::from_rgb(230, 180, 80)));
        }
        ui.horizontal(|ui| {
            if let Some(sh) = &self.shared {
                let mut g = sh.lock().unwrap();
                ui.checkbox(&mut g.clipboard, tx!("Portapapeles compartido", "Shared clipboard")).on_hover_text(tx!("Necesita también el permiso en el otro PC", "Also needs permission on the other PC"));
                drop(g);
            }
            self.sensitivity_slider(ui);
            if ui.button(tx!("Enviar archivo…", "Send file…")).clicked() {
                if let Some(f) = rfd::FileDialog::new().pick_file() {
                    self.send(Cmd::SendFile(f));
                }
            }
            let fs = self.shared.as_ref().map(|s| s.lock().unwrap().file_status.clone()).unwrap_or_default();
            if !fs.is_empty() {
                ui.label(RichText::new(fs).small());
            }
        });
        self.monitor_picker(ui);
        self.capture_buttons(ui);
        let pads = backend::pads();
        if !pads.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("Mandos:", "Controllers:")).small());
                for p in &pads {
                    let bat = match (p.battery, p.charging) {
                        (Some(b), true) => tx!(" · {b} % (cargando)", " · {b} % (charging)"),
                        (Some(b), false) => format!(" · {b} %"),
                        _ => String::new(),
                    };
                    let low = p.battery.is_some_and(|b| b <= 20) && !p.charging;
                    let t = RichText::new(tx!("Jugador {}: {}{bat}", "Player {}: {}{bat}", p.player, p.name)).small();
                    ui.label(if low { t.color(Color32::LIGHT_RED) } else { t });
                }
            });
        }
        if let Some(a) = self.power_confirm {
            let what = if en() { ["", "shut down", "restart", "suspend"] } else { ["", "apagar", "reiniciar", "suspender"] }[a as usize];
            ui.horizontal(|ui| {
                ui.label(RichText::new(tx!("¿Seguro que quieres {what} el otro PC?", "Are you sure you want to {what} the other PC?")).strong());
                if ui.button(tx!("Sí", "Yes")).clicked() {
                    self.send(Cmd::Power(a));
                    self.power_confirm = None;
                }
                if ui.button(tx!("No", "No")).clicked() {
                    self.power_confirm = None;
                }
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| sort_picker(ui, &mut self.sort_by));
        let filter = self.search.to_lowercase();
        let ctx = ui.ctx().clone();
        let mut games = games;
        crate::library::sort_games(&mut games, self.sort_by);
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
                for g in games.iter().filter(|g| filter.is_empty() || g.name.to_lowercase().contains(&filter)) {
                    let tex = self.remote_texture(&ctx, &g.id);
                    ui.vertical(|ui| {
                        ui.set_width(CARD.x);
                        let r = card(ui, &g.name, tex.as_ref(), CARD);
                        if g.fav {
                            star(ui, r.rect);
                        }
                        let r = r.on_hover_text(game_tip(g));
                        if r.clicked() {
                            self.launch_or_vote(g);
                        }
                        let mut open = false;
                        let mut play = false;
                        r.context_menu(|ui| {
                            if ui.button(tx!("Jugar", "Play")).clicked() {
                                play = true;
                                ui.close();
                            }
                            if ui.button(tx!("⌨ Mis controles…", "⌨ My controls…")).clicked() {
                                open = true;
                                ui.close();
                            }
                            ui.menu_button(tx!("Calidad del vídeo", "Video quality"), |ui| {
                                use crate::calidad::Kind;
                                let cur = self.prof.game_quality.get(&g.name).copied().unwrap_or_default();
                                let auto = match crate::calidad::classify(&g.name) {
                                    Kind::Competitive => tx!("competitivo", "competitive"),
                                    Kind::Calm => tx!("tranquilo", "calm"),
                                    _ => tx!("normal", "normal"),
                                };
                                let mut sel = cur;
                                ui.radio_value(&mut sel, Kind::Auto, tx!("Automática ({auto})", "Automatic ({auto})"));
                                ui.radio_value(&mut sel, Kind::Competitive, tx!("Competitivo: más fps y menos retraso", "Competitive: more fps, less delay"));
                                ui.radio_value(&mut sel, Kind::Normal, tx!("Normal", "Normal"));
                                ui.radio_value(&mut sel, Kind::Calm, tx!("Tranquilo: menos fps y mejor imagen", "Calm: fewer fps, better picture"));
                                if sel != cur {
                                    if sel == Kind::Auto {
                                        self.prof.game_quality.remove(&g.name);
                                    } else {
                                        self.prof.game_quality.insert(g.name.clone(), sel);
                                    }
                                    let _ = profile::save_profile(&self.prof);
                                }
                            });
                        });
                        if open {
                            self.open_controls(&g.name);
                        }
                        if play {
                            self.launch_or_vote(g);
                        }
                        ui.label(RichText::new(&g.name).small());
                    });
                }
            });
        });
    }

    // ------------------------------------------------------------ mis conexiones (PC1)

    fn clients_screen(&mut self, ui: &mut egui::Ui) {
        if self.need_account(ui) {
            return;
        }
        ui.heading(tx!("Este PC", "This PC"));
        let mut retry = false;
        if let Some(e) = &self.host_err {
            ui.label(RichText::new(tx!("Este PC no se está compartiendo: {e}", "This PC is not being shared: {e}")).color(Color32::LIGHT_RED));
            if e.contains("ya está abierto") && ui.button(tx!("Cerrar el modo host antiguo y compartir desde aquí", "Close the old host mode and share from here")).clicked() {
                backend::close_other_instances();
                retry = true;
            }
        }
        if retry {
            self.host_err = None;
            let ctx = ui.ctx().clone();
            self.start_sharing(ctx);
        }
        ui.horizontal(|ui| {
            ui.label(tx!("Nombre de este PC:", "This PC's name:"));
            // (solo la primera vez: si no, al borrarlo entero volvería el nombre de antes)
            if !self.pc_label_init {
                self.pc_label = crate::account::my_label();
                self.pc_label_init = true;
            }
            let r = ui.add(egui::TextEdit::singleline(&mut self.pc_label).desired_width(200.0));
            if r.lost_focus() && !self.pc_label.trim().is_empty() && self.pc_label != crate::account::my_label() {
                crate::account::send(puente_proto::AccReq::Rename { device: String::new(), label: self.pc_label.trim().to_string() });
            }
        });
        if ui.checkbox(&mut self.prof.lock_on_open, tx!("Pedir la contraseña de mi cuenta al abrir Puente en este PC", "Ask for my account password when opening Puente on this PC")).changed() {
            let _ = profile::save_profile(&self.prof);
        }
        ui.add_space(8.0);
        ui.separator();
        self.owner_room_panel(ui);
        egui::CollapsingHeader::new(tx!("🕘 Historial de partidas en este PC", "🕘 Game history on this PC")).id_salt("historial").show(ui, |ui| {
            let h = profile::room_history();
            if h.is_empty() {
                ui.label(RichText::new(tx!("Aún no se ha jugado aquí desde otro PC.", "Nobody has played here from another PC yet.")).weak());
            }
            for r in h.iter().rev().take(15) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(profile::ago(r.start)).small().weak());
                    ui.label(RichText::new(profile::duration_text(r.end.saturating_sub(r.start).max(60))).small());
                    ui.label(r.players.join(", "));
                    if !r.games.is_empty() {
                        ui.label(RichText::new(format!("· {}", r.games.join(", "))).small().weak());
                    }
                });
            }
        });
        ui.add_space(10.0);
        ui.label(RichText::new(tx!("Mientras alguien juega en este PC:", "While someone plays on this PC:")).strong());
        let mut changed = ui.checkbox(&mut self.prof.privacy_screen, tx!("Poner sus monitores en negro (pantalla de privacidad; quien juega sigue viendo el juego)", "Black out its monitors (privacy screen; the player still sees the game)")).changed();
        changed |= ui.checkbox(&mut self.prof.mute_remote, tx!("Silenciar sus altavoces (si en el otro PC deja de oírse, desactívalo)", "Mute its speakers (if the other PC loses sound, turn this off)")).changed();
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        ui.add_space(6.0);
        let mut svc = backend::service_enabled();
        if ui
            .checkbox(&mut svc, tx!("Poder entrar con este PC bloqueado o recién encendido (servicio de Windows)", "Allow connecting while this PC is locked or just started (Windows service)"))
            .on_hover_text(tx!("Pide permiso de administrador. Desde el otro PC verás la pantalla de inicio de sesión y podrás escribir tu PIN o contraseña.", "Asks for administrator permission. From the other PC you'll see the sign-in screen and can type your PIN or password."))
            .changed()
        {
            backend::set_service(svc);
        }
        if svc {
            ui.label(RichText::new(format!("{} {}", tx!("Servicio:", "Service:"), backend::service_state())).small().weak());
            ui.horizontal(|ui| {
                if backend::has_unlock_pin() {
                    ui.label(tx!("✔ PIN guardado: al abrir un juego desde el otro PC, este se desbloquea solo (y se vuelve a bloquear al salir del juego).", "✔ PIN saved: opening a game from the other PC unlocks this one (and it locks again when the game ends)."));
                    if ui.button(tx!("Borrar PIN", "Delete PIN")).clicked() {
                        backend::set_unlock_pin(None);
                    }
                } else {
                    ui.label(tx!("PIN o contraseña de Windows para desbloquear solo:", "Windows PIN or password to unlock automatically:"));
                    ui.add(egui::TextEdit::singleline(&mut self.pin_input).password(true).desired_width(120.0));
                    if ui.button(tx!("Guardar", "Save")).clicked() && !self.pin_input.is_empty() {
                        backend::set_unlock_pin(Some(&self.pin_input));
                        self.pin_input.clear();
                    }
                }
            });
        }
        let mut on = *self.autostart.get_or_insert_with(backend::autostart_enabled);
        if ui.checkbox(&mut on, tx!("Abrir Puente al encender el PC (minimizado junto al reloj) para compartir siempre", "Open Puente when the PC starts (minimized next to the clock) to always share")).changed() {
            backend::set_autostart(on);
            self.autostart = Some(backend::autostart_enabled());
        }
        ui.add_space(10.0);
        self.wake_panel(ui, svc || on);
    }

    /// Encendido a distancia de este PC: análisis, preparar, permisos, prueba y apagado automático.
    fn wake_panel(&mut self, ui: &mut egui::Ui, starts_alone: bool) {
        let w = backend::wake_state();
        if w.shutdown_pending {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("⏻ Este PC se apagará en menos de 1 minuto (se encendió a distancia y ya no hay nadie).", "⏻ This PC will shut down in under a minute (it was turned on remotely and nobody is using it).")).strong().color(Color32::from_rgb(230, 180, 80)));
                if ui.button(RichText::new(tx!("Cancelar apagado", "Cancel shutdown")).strong()).clicked() {
                    backend::wake_cancel_shutdown();
                }
            });
        }
        egui::CollapsingHeader::new(RichText::new(tx!("⏻ Encendido a distancia", "⏻ Remote power-on")).strong()).id_salt("encendido").default_open(w.test.is_some() || w.shutdown_pending).show(ui, |ui| {
            ui.label(RichText::new(tx!(
                "Para poder encender este PC desde otro aunque esté apagado. Si lo enciendes así, se apaga solo al acabar.",
                "So you can turn this PC on from another one even when it's off. If it's turned on that way, it shuts down by itself afterwards."
            )).small().weak());
            match w.test {
                Some(true) => {
                    ui.label(RichText::new(tx!("✅ Prueba de encendido: ¡ha funcionado! Este PC se puede encender a distancia.", "✅ Power-on test: it worked! This PC can be turned on remotely.")).strong().color(Color32::from_rgb(90, 200, 120)));
                }
                Some(false) => {
                    ui.label(RichText::new(tx!("❌ Prueba de encendido: no se encendió solo. Revisa lo marcado abajo y la BIOS.", "❌ Power-on test: it didn't turn on by itself. Check what's marked below and the BIOS.")).strong().color(Color32::LIGHT_RED));
                }
                None => {}
            }
            let mut changed = ui.checkbox(&mut self.prof.wake_on, tx!("Permitir encender este PC a distancia (mis PCs)", "Allow turning this PC on remotely (my PCs)")).changed();
            ui.add_enabled_ui(self.prof.wake_on, |ui| {
                changed |= ui.checkbox(&mut self.prof.wake_friends, tx!("Mis amigos también pueden encenderlo", "My friends can turn it on too")).changed();
            });
            if changed {
                let _ = profile::save_profile(&self.prof);
                backend::wake_refresh();
            }
            if !self.prof.wake_on {
                return;
            }
            if !starts_alone {
                ui.label(RichText::new(tx!(
                    "⚠ Activa arriba «Poder entrar con este PC bloqueado o recién encendido» (o abrir Puente al encender): si no, al encenderse no habrá Puente para conectarse.",
                    "⚠ Turn on «Allow connecting while locked or just started» above (or open Puente at startup): otherwise there's no Puente to connect to after it boots."
                )).color(Color32::from_rgb(230, 180, 80)));
            }
            if w.analyzing {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tx!("Analizando la placa base, la red y el router…", "Analyzing the motherboard, network and router…"));
                });
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            }
            if let Some(r) = &w.report {
                let lines = backend::wake_verdict(r);
                if ui.small_button(tx!("📋 Copiar el análisis", "📋 Copy the analysis")).clicked() {
                    let t: Vec<String> = lines.iter().map(|(ok, l)| format!("{} {l}", match ok { Some(true) => "OK", Some(false) => "FALLO", None => "-" })).collect();
                    ui.ctx().copy_text(t.join("\n"));
                }
                for (ok, line) in lines {
                    let (icon, color) = match ok {
                        Some(true) => ("✔", Color32::from_rgb(90, 200, 120)),
                        Some(false) => ("✖", Color32::from_rgb(230, 120, 100)),
                        None => ("•", ui.visuals().weak_text_color()),
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(icon).color(color));
                        ui.label(RichText::new(line).small());
                    });
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tx!("🔧 Preparar este PC", "🔧 Set up this PC")).on_hover_text(tx!("Pide permiso de administrador: activa el encendido por red en la tarjeta (la red se corta un segundo)", "Asks for admin permission: enables wake-on-LAN on the network card (the network drops for a second)")).clicked() {
                    backend::wake_prepare();
                }
                if ui.add_enabled(!w.analyzing, egui::Button::new(tx!("↻ Analizar de nuevo", "↻ Analyze again"))).clicked() {
                    backend::wake_refresh();
                }
                let t = if self.wake_test_armed { tx!("⚠ Sí, apagar y probar", "⚠ Yes, shut down and test") } else { tx!("🧪 Probar encendido", "🧪 Test power-on") };
                if ui
                    .add(egui::Button::new(t).selected(self.wake_test_armed))
                    .on_hover_text(tx!(
                        "Apaga este PC ahora y el servidor intenta encenderlo a los 90 s. Guarda lo que tengas abierto. Al volver verás si funcionó.",
                        "Shuts this PC down now and the server tries to turn it on after 90 s. Save your work. When it's back you'll see if it worked."
                    ))
                    .clicked()
                {
                    if self.wake_test_armed {
                        backend::wake_test();
                    }
                    self.wake_test_armed = !self.wake_test_armed;
                }
            });
        });
    }

    fn add_client_screen(&mut self, ui: &mut egui::Ui) {
        if ui.button(tx!("← Volver", "← Back")).clicked() {
            self.reload_peers();
            self.screen = Screen::Clients;
            return;
        }
        ui.heading(tx!("Agregar una conexión", "Add a connection"));
        let mut new_code = false;
        match (&self.host, &self.code) {
            (Some(h), Some(code)) => {
                ui.label(tx!("En el otro PC: Puente → Conectarme a un PC → Agregar PC, y escribe:", "On the other PC: Puente → Connect to a PC → Add PC, and type:"));
                ui.add_space(8.0);
                egui::Grid::new("code").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                    ui.label(tx!("ID de este PC:", "This PC's ID:"));
                    ui.label(RichText::new(h.host_id.clone()).size(22.0).monospace().strong());
                    ui.end_row();
                    ui.label(tx!("Código:", "Code:"));
                    ui.label(RichText::new(code).size(22.0).monospace().strong());
                    ui.end_row();
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(tx!("Acceso:", "Access:"));
                    let mut g = self.guest_hours;
                    ui.selectable_value(&mut g, 0, tx!("Permanente", "Permanent"));
                    ui.selectable_value(&mut g, 1, tx!("Invitado 1 h", "Guest 1 h"));
                    ui.selectable_value(&mut g, 4, tx!("4 h", "4 h"));
                    ui.selectable_value(&mut g, 24, tx!("24 h", "24 h"));
                    if g != self.guest_hours {
                        self.guest_hours = g;
                    }
                });
                *crate::store::NEXT_PAIR_EXPIRES.lock().unwrap() = (self.guest_hours > 0).then(|| crate::store::now_secs() + self.guest_hours as u64 * 3600);
                ui.label(RichText::new(tx!("El código sirve una sola vez y caduca en 5 minutos. Cuando lo usen, aquí te pediremos que lo aceptes.", "The code works once and expires in 5 minutes. When it's used, you'll be asked here to accept it.")).weak());
                new_code = ui.button(tx!("Otro código", "Another code")).clicked();
            }
            _ => {
                ui.label(tx!("Este PC no se está compartiendo, así que nadie puede conectarse.", "This PC is not being shared, so nobody can connect."));
            }
        }
        if new_code {
            self.code = self.host.as_ref().map(|h| h.pairing_code());
        }
    }

    fn client_cfg_screen(&mut self, ui: &mut egui::Ui, key: &str) {
        let Some(idx) = self.clients.iter().position(|c| c.noise_public == key) else {
            self.screen = Screen::Clients;
            return;
        };
        if ui.button(tx!("← Volver", "← Back")).clicked() {
            self.screen = Screen::Clients;
            return;
        }
        let ctx = ui.ctx().clone();
        let tex = self.peer_tex(&ctx, key);
        let mut c = self.clients[idx].clone();
        let mut dirty = false;
        ui.horizontal(|ui| {
            avatar_circle(ui, c.shown_name(), tex.as_ref(), 64.0);
            ui.vertical(|ui| {
                ui.heading(c.shown_name().to_string());
                ui.label(RichText::new(tx!("Ordenador: {} · huella {}", "Computer: {} · fingerprint {}", c.name, crate::store::huella(&c.noise_public))).weak());
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(tx!("Nombre:", "Name:"));
            let mut alias = c.alias.clone().unwrap_or_else(|| c.shown_name().to_string());
            if ui.add(egui::TextEdit::singleline(&mut alias).desired_width(220.0)).changed() {
                c.alias = if alias.trim().is_empty() { None } else { Some(alias) };
                dirty = true;
            }
        });
        if ui.checkbox(&mut c.desktop, tx!("Puede ver y controlar el escritorio completo (si no, solo el juego)", "Can see and control the full desktop (otherwise only the game)")).changed() {
            dirty = true;
        }
        if ui
            .checkbox(&mut c.multi, tx!("Puede unirse a una partida en curso (jugar juntos)", "Can join a game in progress (play together)"))
            .on_hover_text(tx!("Si ya hay alguien jugando en este PC, podrá entrar a la misma partida con su mando", "If someone is already playing on this PC, they can join the same game with their controller"))
            .changed()
        {
            dirty = true;
        }
        if ui
            .checkbox(&mut c.locked, tx!("Puede entrar con este PC bloqueado o apagado (encenderlo a distancia y desbloquearlo)", "Can connect while this PC is locked or off (wake it remotely and unlock it)"))
            .on_hover_text(tx!("Sin este permiso, si el PC está bloqueado o apagado no podrá conectarse ni encenderlo", "Without it, if the PC is locked or off it can't connect or wake it"))
            .changed()
        {
            dirty = true;
        }
        if ui.checkbox(&mut c.ask_each_time, tx!("Pedirme permiso cada vez que quiera entrar", "Ask me every time it wants to come in")).changed() {
            dirty = true;
        }
        if ui.checkbox(&mut c.power, tx!("Puede apagar, reiniciar o suspender este PC", "Can shut down, restart or suspend this PC")).changed() {
            dirty = true;
        }
        if ui.checkbox(&mut c.clipboard, tx!("Portapapeles compartido (lo que se copie en un PC se puede pegar en el otro)", "Shared clipboard (what's copied on one PC can be pasted on the other)")).changed() {
            dirty = true;
        }
        if ui.checkbox(&mut c.files, tx!("Puede enviarme archivos (se guardan en Descargas\\Puente)", "Can send me files (saved in Downloads\\Puente)")).changed() {
            dirty = true;
        }
        ui.horizontal(|ui| {
            let mut on = c.schedule.is_some();
            if ui.checkbox(&mut on, tx!("Horario:", "Schedule:")).changed() {
                c.schedule = on.then_some((17, 21));
                dirty = true;
            }
            if let Some((a, b)) = &mut c.schedule {
                ui.label(tx!("de", "from"));
                dirty |= ui.add(egui::DragValue::new(a).range(0..=23).suffix(" h")).changed();
                ui.label(tx!("a", "to"));
                dirty |= ui.add(egui::DragValue::new(b).range(0..=23).suffix(" h")).changed();
            } else {
                ui.label(RichText::new(tx!("a cualquier hora", "any time")).weak());
            }
        });
        ui.horizontal(|ui| {
            let mut on = c.daily_limit_min.is_some();
            if ui.checkbox(&mut on, tx!("Límite diario:", "Daily limit:")).changed() {
                c.daily_limit_min = on.then_some(120);
                dirty = true;
            }
            if let Some(m) = &mut c.daily_limit_min {
                dirty |= ui.add(egui::DragValue::new(m).range(15..=1440).speed(5).suffix(" min")).changed();
            } else {
                ui.label(RichText::new(tx!("sin límite", "no limit")).weak());
            }
        });
        if let Some(t) = c.expires_at {
            ui.horizontal(|ui| {
                let now = crate::store::now_secs();
                if t > now {
                    ui.label(RichText::new(tx!("Invitado: le quedan {}", "Guest: {} left", profile::duration_text(t - now))).color(Color32::from_rgb(230, 180, 80)));
                } else {
                    ui.label(RichText::new(tx!("Invitado: su acceso ha caducado", "Guest: access has expired")).color(Color32::LIGHT_RED));
                }
                if ui.small_button(tx!("Hacerlo permanente", "Make it permanent")).clicked() {
                    c.expires_at = None;
                    dirty = true;
                }
            });
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tx!("Juegos a los que puede acceder", "Games it can access")).strong());
            if ui.small_button(tx!("Todos", "All")).clicked() {
                c.denied_games.clear();
                dirty = true;
            }
            if ui.small_button(tx!("Ninguno", "None")).clicked() {
                c.denied_games = self.local.iter().map(|g| g.id.clone()).collect();
                dirty = true;
            }
        });
        egui::ScrollArea::vertical().max_height((ui.available_height() - 50.0).max(100.0)).show(ui, |ui| {
            for g in &self.local {
                let mut allowed = !c.denied_games.contains(&g.id);
                if ui.checkbox(&mut allowed, &g.name).changed() {
                    if allowed {
                        c.denied_games.retain(|d| d != &g.id);
                    } else {
                        c.denied_games.push(g.id.clone());
                    }
                    dirty = true;
                }
            }
        });
        ui.add_space(6.0);
        egui::CollapsingHeader::new(tx!("Historial de sesiones", "Session history")).show(ui, |ui| {
            let h: Vec<profile::SessionRec> = profile::history().into_iter().filter(|r| r.key == key).rev().take(15).collect();
            if h.is_empty() {
                ui.label(RichText::new(tx!("Todavía no ha jugado.", "Hasn't played yet.")).weak());
            }
            for r in h {
                let games = if r.games.is_empty() { tx!("sin abrir juegos", "no games opened").to_string() } else { r.games.join(", ") };
                ui.label(format!("{} · {} · {}", profile::ago(r.start), profile::duration_text(r.end.saturating_sub(r.start)), games));
            }
        });
        let revoke = ui.button(RichText::new(tx!("Quitar el acceso a este PC", "Remove this PC's access")).color(Color32::LIGHT_RED)).clicked();
        if dirty || revoke {
            if let Some(st) = &self.store {
                let mut all = st.clients().unwrap_or_default();
                if revoke {
                    all.retain(|x| x.noise_public != key);
                    if let Some(h) = &self.host {
                        if h.playing().is_some_and(|(k, _)| k == key) {
                            h.disconnect();
                        }
                    }
                } else if let Some(x) = all.iter_mut().find(|x| x.noise_public == key) {
                    *x = c;
                }
                let _ = st.save_clients(&all);
            }
            self.reload_peers();
            if revoke {
                self.screen = Screen::Clients;
            }
        }
    }

    // ------------------------------------------------------------ emparejamiento pendiente

    fn approval_dialog(&mut self, ctx: &egui::Context) {
        let pending = self.approval.lock().unwrap().as_ref().map(|(n, h, _)| (n.clone(), h.clone()));
        let Some((name, huella)) = pending else { return };
        let mut answer: Option<bool> = None;
        egui::Window::new(tx!("Nueva conexión", "New connection")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            if huella == "#entrar" {
                ui.label(tx!("«{name}» quiere jugar en este PC ahora.", "«{name}» wants to play on this PC now."));
            } else {
                ui.label(tx!("«{name}» quiere conectarse a este PC.", "«{name}» wants to connect to this PC."));
                ui.label(tx!("Huella: {huella}", "Fingerprint: {huella}"));
                ui.label(RichText::new(tx!("Comprueba que coincide con la que muestra ese PC.", "Check that it matches the one shown on that PC.")).weak());
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(tx!("Aceptar", "Accept")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tx!("Rechazar", "Reject")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if let Some(a) = answer {
            if let Some((_, _, tx)) = self.approval.lock().unwrap().take() {
                let _ = tx.send(a);
            }
            std::thread::sleep(Duration::from_millis(300));
            self.reload_peers();
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        if self.overlay { [0.0, 0.0, 0.0, 0.0] } else { visuals.panel_fill.to_normalized_gamma_f32() }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.capture.is_some() {
            self.tray_started = true; // (sin icono junto al reloj)
            self.capture_step(&ctx);
        }
        EN.store(self.prof.lang == "en", Ordering::Relaxed);
        let theme = self.prof.theme.clone();
        if self.applied_theme.as_deref() != Some(theme.as_str()) {
            match theme.as_str() {
                "claro" => ctx.set_visuals(egui::Visuals::light()),
                "oscuro" => ctx.set_visuals(egui::Visuals::dark()),
                _ => {}
            }
            self.applied_theme = Some(theme);
        }
        if let Some(rx) = &self.host_rx {
            if let Ok(r) = rx.try_recv() {
                self.host_rx = None;
                match r {
                    Ok(h) => {
                        self.host = Some(h);
                        self.host_err = None;
                    }
                    Err(e) => self.host_err = Some(e),
                }
            }
        }
        // Reconexión programada.
        if let Some(t) = self.reconnect_at {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            if std::time::Instant::now() >= t && matches!(self.conn, Conn::Idle) {
                self.reconnect_at = None;
                if let Some(id) = self.own_target.clone() {
                    self.reconnects += 1;
                    self.connect_own(id);
                } else if let Some(h) = self.last_host.and_then(|i| self.hosts.get(i).cloned()) {
                    self.reconnects += 1;
                    self.pw = self.session_pw.clone();
                    self.connect(h);
                }
            }
        }
        // Entrando como invitado.
        if self.joining_guest {
            if let Conn::Connecting(rx) = &self.conn {
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        self.conn = Conn::Playing;
                        self.joining_guest = false;
                        self.msg.clear();
                        self.screen = Screen::Remote;
                    }
                    Ok(Err(e)) => {
                        self.conn = Conn::Idle;
                        self.joining_guest = false;
                        crate::account::set_message(&e, true);
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.conn = Conn::Idle;
                        self.joining_guest = false;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        // Resultado de la reconexión (sin cambiar de pantalla).
        if self.reconnecting {
            if let Conn::Connecting(rx) = &self.conn {
                match rx.try_recv() {
                    Ok(Ok(())) => {
                        tracing::info!("reconectado");
                        self.conn = Conn::Playing;
                        self.reconnecting = false;
                        self.reconnects = 0;
                    }
                    Ok(Err(e)) => {
                        self.conn = Conn::Idle;
                        if self.reconnects < 5 && !self.user_quit {
                            tracing::info!("reconexión fallida ({e}); reintento");
                            self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
                        } else {
                            self.reconnecting = false;
                            self.msg = tx!("No se pudo reconectar: {e}", "Couldn't reconnect: {e}");
                            if let Some(i) = self.last_host {
                                self.screen = Screen::Password(i);
                            }
                        }
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.conn = Conn::Idle;
                        self.reconnecting = false;
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        // Tiempo de la partida en curso.
        {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
            if matches!(st.state.as_str(), "abriendo" | "jugando") {
                if self.play_started.as_ref().is_none_or(|(n, _)| *n != st.name) {
                    self.play_started = Some((st.name.clone(), std::time::Instant::now()));
                }
            } else if !self.reconnecting {
                self.play_started = None;
            }
        }
        // Estado de la conexión (aunque no se esté en la pantalla de juegos del otro PC).
        if matches!(self.conn, Conn::Playing) && self.capture.is_none() && !self.shared.as_ref().is_some_and(|s| s.lock().unwrap().running) {
            self.conn = Conn::Idle;
            let lost = self.shared.as_ref().is_some_and(|s| s.lock().unwrap().lost);
            // Conexión perdida (no desconectada a mano) y contraseña recordada: reconectar sola.
            // (con la contraseña de esta conexión, aunque no esté recordada)
            if lost && !self.user_quit && self.reconnects < 5 && self.own_target.is_some() {
                tracing::info!("conexión perdida o relevo del otro PC: reconecto");
                self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_millis(1000));
                self.reconnecting = true;
                return;
            }
            if lost && !self.user_quit && self.reconnects < 5 && !self.session_pw.is_empty() {
                if let Some(i) = self.last_host {
                    tracing::info!("conexión perdida o relevo del otro PC: reconecto");
                    let _ = i;
                    self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_millis(1000));
                    self.reconnecting = true;
                    return;
                }
            }
            let err = self.shared.as_ref().and_then(|s| s.lock().unwrap().error.clone());
            self.msg = match err {
                Some(e) => tx!("La conexión terminó: {e}", "The connection ended: {e}"),
                None => tx!("Conexión terminada.", "Connection ended."),
            };
            if matches!(self.screen, Screen::Remote) {
                self.screen = Screen::Hosts;
            }
            self.set_overlay(&ctx, false);
        }
        // Overlay: Ctrl+Mayús+O en la ventana del juego abre/cierra este menú encima.
        if backend::take_overlay_request() && matches!(self.conn, Conn::Playing) && !self.overlay_local {
            let on = !self.overlay;
            self.set_overlay(&ctx, on);
        }
        // Sesión local: los mismos atajos, globales, en este PC (Ctrl+Mayús+O / Ctrl+Mayús+B).
        let local_on = self.host.as_ref().and_then(|h| h.local_id()).is_some();
        if backend::local_overlay_request() {
            if local_on && !matches!(self.conn, Conn::Playing) {
                if self.overlay {
                    self.set_overlay(&ctx, false);
                } else {
                    self.overlay_local = true;
                    self.set_overlay(&ctx, true);
                }
            }
        }
        if backend::local_lock_request() && local_on {
            if let Some(h) = &self.host {
                h.room_cmd(crate::room::RoomCmd::LockPads { on: !h.pads_locked() });
            }
        }
        if self.overlay_local && !local_on && self.capture.is_none() {
            self.overlay_to_window(&ctx);
        }
        // Si se cierra el juego con el menú abierto, el menú se queda como ventana normal.
        if self.overlay && !self.overlay_local {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.state.clone()).unwrap_or_default();
            let video = self.shared.as_ref().is_some_and(|s| s.lock().unwrap().show_video);
            if !matches!(st.as_str(), "abriendo" | "jugando") && !video {
                self.overlay_to_window(&ctx);
            }
        }
        if !self.tray_started {
            self.tray_started = true;
            backend::tray(ctx.clone(), self.tray.clone());
        }
        // Bandeja: mostrar / salir. Cerrar la ventana = minimizar junto al reloj (sigue compartiendo).
        if self.tray.show.swap(false, Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let exiting = self.tray.exit.load(Ordering::SeqCst);
        if ctx.input(|i| i.viewport().close_requested()) && !exiting && self.host.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        if exiting {
            if let Some(s) = &self.shared {
                s.lock().unwrap().quit = true;
            }
            if let Some(h) = &self.host {
                h.disconnect();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        if self.overlay {
            self.approval_dialog(&ctx);
            if self.overlay_local {
                self.local_overlay_ui(&ctx);
            } else {
                self.overlay_ui(&ctx);
            }
            self.controls_window(&ctx);
            return;
        }
        self.controls_window(&ctx);
        if self.locked {
            self.lock_screen(ui);
            return;
        }
        egui::Panel::top("cabecera").show(ui, |ui| {
            ui.add_space(4.0);
            self.header(ui);
            ui.add_space(4.0);
        });
        if backend::offer_install() {
            egui::Panel::bottom("instalar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tx!("Puente no está instalado en este PC (se ejecuta desde esta carpeta).", "Puente is not installed on this PC (it runs from this folder)."));
                    if ui.button(tx!("Instalar", "Install")).on_hover_text(tx!("Menú Inicio, escritorio, desinstalador y exclusión de Defender", "Start menu, desktop, uninstaller and Defender exclusion")).clicked() {
                        match backend::install() {
                            Ok(()) => std::process::exit(0),
                            Err(e) => self.msg = tx!("No se pudo instalar: {e:#}", "Couldn't install: {e:#}"),
                        }
                    }
                });
            });
        }
        let screen = self.screen.clone();
        egui::CentralPanel::default_margins().show(ui, |ui| match screen {
            Screen::Home => self.home(ui),
            Screen::Profile => self.profile_screen(ui),
            Screen::Remote => self.remote_screen(ui),
            Screen::ClientCfg(k) => self.client_cfg_screen(ui, &k),
            Screen::Friends => self.friends_screen(ui),
            // (estas no tienen su propia barra: si no caben, se cortaba el texto)
            other => {
                egui::ScrollArea::vertical().id_salt(("pantalla_sc", std::mem::discriminant(&other))).auto_shrink([false, false]).show(ui, |ui| match other {
                    Screen::Hosts => self.hosts_screen(ui),
                    Screen::AddHost => self.add_host_screen(ui),
                    Screen::Password(i) => self.password_screen(ui, i),
                    Screen::Clients => self.clients_screen(ui),
                    Screen::AddClient => self.add_client_screen(ui),
                    Screen::DeviceCfg(d) => self.device_cfg_screen(ui, &d),
                    _ => {}
                });
            }
        });
        self.approval_dialog(&ctx);
        ctx.request_repaint_after(Duration::from_millis(if matches!(self.conn, Conn::Idle) { 1000 } else { 250 }));
    }
}

/// Abre la ventana de Puente (bloquea hasta salir). `hidden`: empezar minimizado junto al reloj.
/// Fuentes de Windows de respaldo: símbolos (▶ ⏱ ⏻ ☰ 🖱…) que no trae la fuente de egui.
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| r"C:\Windows".into()).join("Fonts");
    for (name, file) in [("segoe-symbol", "seguisym.ttf"), ("segoe-emoji", "seguiemj.ttf")] {
        if let Ok(data) = std::fs::read(dir.join(file)) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(data)));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push(name.into());
            }
        }
    }
    ctx.set_fonts(fonts);
}

pub fn run(hidden: bool) -> anyhow::Result<()> {
    // Una sola ventana de Puente: si ya hay una (quizá junto al reloj), se muestra esa.
    if !backend::first_instance() {
        return Ok(());
    }
    // autodiagnóstico tras cada actualización (me llega con los logs)
    #[cfg(windows)]
    crate::win::diag::after_update_background();
    // actualizaciones también sin compartir este PC (p. ej. el PC1), cuando no se está jugando
    crate::update::host_background(crate::update::idle, backend::before_update);
    // logs de diagnóstico al servidor (solo si el desarrollador ha autorizado este PC)
    if let Ok(k) = crate::store::Store::open().and_then(|s| s.identity()).and_then(|i| i.signing_key()) {
        crate::update::upload_logs_background(k);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Puente").with_inner_size([1080.0, 720.0]).with_min_inner_size([720.0, 480.0]).with_visible(!hidden).with_transparent(true),
        ..Default::default()
    };
    let tray = Arc::new(TrayFlags::default());
    eframe::run_native(
        "Puente",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(App::new(&cc.egui_ctx, tray)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("ventana: {e}"))
}

#[cfg(windows)]
mod backend {
    use super::*;

    pub struct Host(crate::host::HostHandle);

    impl Host {
        pub fn playing(&self) -> Option<(String, String)> {
            let room = self.0.active.lock().unwrap();
            let first = room.first()?;
            let label = if room.members.len() > 1 { room.labels() } else { first.label() };
            Some((first.peer_key.clone(), label))
        }
        /// La partida: (id, clave del PC1, «usuario · PC», admin, teclado, pide el teclado)
        pub fn members(&self) -> Vec<RoomMember> {
            self.0
                .active
                .lock()
                .unwrap()
                .members
                .iter()
                .map(|m| RoomMember { id: m.id, key: m.peer_key.clone(), label: m.label(), admin: m.admin, keyboard: m.keyboard, wants_keyboard: m.wants_keyboard, spectator: m.spectator, muted: m.muted })
                .collect()
        }
        pub fn pads_locked(&self) -> bool {
            self.0.pads_locked()
        }
        pub fn room_cmd(&self, c: crate::room::RoomCmd) {
            if let Err(e) = self.0.room_cmd(&c) {
                tracing::warn!("partida: {e}");
            }
        }
        pub fn local_start(&self) {
            self.0.local_start()
        }
        pub fn local_stop(&self) {
            self.0.local_stop()
        }
        pub fn local_id(&self) -> Option<u32> {
            self.0.local_id()
        }
        pub fn local_chat(&self, t: &str) -> Result<(), String> {
            self.0.local_chat(t)
        }
        pub fn chat_lines(&self) -> Vec<(String, String)> {
            self.0.chat_lines()
        }
        pub fn join_asks(&self) -> Vec<(u32, String)> {
            self.0.join_asks()
        }
        pub fn answer_ask(&self, id: u32, ok: bool) {
            self.0.answer_ask(id, ok)
        }
        pub fn pairing_code(&self) -> String {
            self.0.ctx.new_pairing_code()
        }
        pub fn disconnect(&self) {
            self.0.disconnect()
        }
    }

    impl std::ops::Deref for Host {
        type Target = crate::host::HostHandle;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    pub fn start_host(approver: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> anyhow::Result<Host> {
        crate::host::start(0, approver).map(Host)
    }

    pub fn local_games() -> Vec<Game> {
        crate::win::library::list().1
    }

    pub fn game_status() -> crate::library::GameStatus {
        crate::win::library::status()
    }

    pub fn stats_text() -> String {
        crate::client::stats_text()
    }

    pub fn sensitivity() -> f64 {
        crate::client::sensitivity()
    }

    pub fn voice_on() -> bool {
        crate::client::VOICE_ON.load(Ordering::Relaxed)
    }

    pub fn view_monitor() -> u8 {
        crate::client::view_monitor()
    }

    pub fn take_screenshot() {
        crate::client::take_screenshot();
    }

    pub fn save_clip() {
        crate::client::save_clip();
    }

    pub fn capture_result() -> Option<(String, bool)> {
        crate::win::clip::last_result()
    }

    pub fn set_view_monitor(v: u8) {
        crate::client::set_view_monitor(v)
    }

    pub fn set_voice(on: bool) {
        crate::client::VOICE_ON.store(on, Ordering::Relaxed)
    }

    pub fn set_sensitivity(k: f64) {
        crate::client::set_sensitivity(k)
    }

    pub fn take_overlay_request() -> bool {
        crate::client::take_overlay_request()
    }

    pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
        crate::client::video_window_rect()
    }

    pub fn video_fullscreen() -> bool {
        crate::client::video_fullscreen()
    }

    pub fn set_video_fullscreen(on: bool) {
        crate::client::set_video_fullscreen(on)
    }

    pub fn focus_video() {
        crate::client::focus_video()
    }

    pub struct Pad {
        pub player: usize,
        pub name: String,
        pub battery: Option<i32>,
        pub charging: bool,
    }

    pub fn pads() -> Vec<Pad> {
        crate::win::pads_client::pads().into_iter().map(|p| Pad { player: p.player, name: p.name, battery: p.battery, charging: p.charging }).collect()
    }

    static SHOW_EVENT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    static OVERLAY_EVENT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

    /// ¿Somos la única ventana? Si no, avisa a la otra para que se muestre.
    pub fn first_instance() -> bool {
        use windows::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::{CreateEventW, CreateMutexW, OpenEventW, EVENT_MODIFY_STATE, SetEvent},
        };
        use windows::core::w;
        // tras una actualización, la anterior puede tardar un poco en cerrarse
        let tries = if std::env::var_os("PUENTE_RECIEN_ACTUALIZADO").is_some() { 30 } else { 1 };
        for i in 0..tries {
            unsafe {
                let Ok(m) = CreateMutexW(None, true, w!("Local\\PuenteVentana")) else { return true };
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    std::mem::forget(m);
                    if let Ok(ev) = CreateEventW(None, false, false, w!("Local\\PuenteMostrar")) {
                        let _ = SHOW_EVENT.set(ev.0 as usize);
                    }
                    if let Ok(ev) = CreateEventW(None, false, false, w!("Local\\PuenteOverlay")) {
                        let _ = OVERLAY_EVENT.set(ev.0 as usize);
                    }
                    return true;
                }
                let _ = windows::Win32::Foundation::CloseHandle(m);
                if i + 1 == tries {
                    if let Ok(ev) = OpenEventW(EVENT_MODIFY_STATE, false, w!("Local\\PuenteMostrar")) {
                        let _ = SetEvent(ev);
                    }
                    return false;
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        true
    }

    /// Cierra otros procesos de Puente sin pedir permisos. true si no queda ninguno.
    pub fn close_other_instances_quiet() -> bool {
        use windows::Win32::{
            Foundation::CloseHandle,
            System::{
                Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
                Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
            },
        };
        let me = std::process::id();
        let mut all_closed = true;
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
            let mut pe = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut pe).is_ok();
            while ok {
                let name = String::from_utf16_lossy(&pe.szExeFile).trim_end_matches('\0').to_lowercase();
                if name == "puente.exe" && pe.th32ProcessID != me {
                    match OpenProcess(PROCESS_TERMINATE, false, pe.th32ProcessID) {
                        Ok(h) => {
                            if TerminateProcess(h, 0).is_err() {
                                all_closed = false;
                            }
                            let _ = CloseHandle(h);
                        }
                        Err(_) => all_closed = false, // con más privilegios: hace falta el botón
                    }
                }
                ok = Process32NextW(snap, &mut pe).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        all_closed
    }

    /// Cierra otros procesos de Puente (p. ej. un modo host antiguo con privilegios).
    pub fn close_other_instances() {
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_HIDE};
        use windows::core::{HSTRING, w};
        let me = std::process::id();
        let args = HSTRING::from(format!("/c taskkill /F /IM puente.exe /FI \"PID ne {me}\""));
        unsafe {
            let _ = ShellExecuteW(None, w!("runas"), w!("cmd.exe"), &args, None, SW_HIDE);
        }
        std::thread::sleep(Duration::from_secs(3));
    }

    pub fn local_games_all() -> Vec<(Game, GameCfg)> {
        let mut v = crate::win::library::list_all();
        v.sort_by_key(|(g, c)| c.name.clone().unwrap_or_else(|| g.name.clone()).to_lowercase());
        v
    }

    pub fn local_cover(id: &str) -> Option<Vec<u8>> {
        crate::win::library::cover(id)
    }

    pub fn launch_local(id: &str) {
        crate::win::library::launch(id);
    }

    pub fn local_overlay_request() -> bool {
        crate::win::hotkeys::take_overlay_request()
    }
    pub fn wake_state() -> crate::host::WakeState {
        crate::host::wake_state()
    }
    pub fn wake_verdict(r: &crate::win::wake::Report) -> Vec<(Option<bool>, String)> {
        crate::win::wake::verdict(r)
    }
    pub fn wake_refresh() {
        crate::host::wake_refresh()
    }
    pub fn wake_prepare() {
        std::thread::spawn(|| {
            if crate::win::wake::prepare() {
                std::thread::sleep(Duration::from_secs(3));
                crate::host::wake_refresh();
            }
        });
    }
    pub fn wake_test() {
        crate::host::wake_test()
    }
    pub fn wake_cancel_shutdown() {
        crate::host::wake_cancel_shutdown()
    }
    pub fn local_lock_request() -> bool {
        crate::win::hotkeys::take_lock_request()
    }
    pub fn local_overlay_rect() -> Option<(i32, i32, i32, i32)> {
        crate::win::library::overlay_rect()
    }
    pub fn focus_local_game() {
        crate::win::library::ensure_game_focus()
    }
    pub fn local_status() -> crate::library::GameStatus {
        crate::win::library::status()
    }
    pub fn close_local_game() {
        crate::win::library::close()
    }
    pub fn controls_changed() {
        crate::client::controls_changed()
    }
    pub fn stats_overlay() -> bool {
        crate::client::stats_overlay()
    }
    /// Sin conexión: lo guardado en el perfil.
    pub fn stats_overlay_saved(p: &crate::profile::Profile) -> bool {
        p.stats_overlay
    }
    pub fn set_stats_overlay(on: bool) {
        crate::client::set_stats_overlay(on)
    }

    pub fn add_custom(exe: std::path::PathBuf, name: String) -> anyhow::Result<()> {
        let mut list = crate::win::library::customs();
        list.push(crate::win::library::Custom { name, exe: exe.display().to_string(), args: String::new() });
        crate::win::library::save_customs(&list)
    }

    pub fn tray(ctx: egui::Context, flags: Arc<TrayFlags>) {
        // El vídeo pide el overlay: pintar aunque la ventana esté oculta (se enseña ya dibujada).
        if let Some(&ev) = OVERLAY_EVENT.get() {
            let ctx = ctx.clone();
            std::thread::spawn(move || loop {
                use windows::Win32::{Foundation::{HANDLE, WAIT_OBJECT_0}, System::Threading::{INFINITE, WaitForSingleObject}};
                if unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) } != WAIT_OBJECT_0 {
                    break;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint();
            });
        }
        // Otra ventana de Puente pide mostrar esta.
        if let Some(&ev) = SHOW_EVENT.get() {
            let (ctx, flags) = (ctx.clone(), flags.clone());
            std::thread::spawn(move || loop {
                use windows::Win32::{Foundation::{HANDLE, WAIT_OBJECT_0}, System::Threading::{INFINITE, WaitForSingleObject}};
                if unsafe { WaitForSingleObject(HANDLE(ev as *mut _), INFINITE) } != WAIT_OBJECT_0 {
                    break;
                }
                flags.show.store(true, Ordering::SeqCst);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.request_repaint();
            });
        }
        std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                let _ = crate::win::tray::run(
                    "Puente",
                    || vec![(1, "Abrir Puente".into(), true), (0, String::new(), false), (2, "Salir (dejar de compartir)".into(), true)],
                    move |id| {
                        match id {
                            1 => flags.show.store(true, Ordering::SeqCst),
                            2 => flags.exit.store(true, Ordering::SeqCst),
                            _ => {}
                        }
                        // la ventana puede estar oculta: mostrarla para que procese la orden
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(id == 1));
                        ctx.request_repaint();
                        if id == 2 {
                            // por si la ventana no llega a procesarlo
                            let c = ctx.clone();
                            std::thread::spawn(move || {
                                std::thread::sleep(Duration::from_secs(3));
                                c.request_repaint();
                                std::thread::sleep(Duration::from_secs(2));
                                crate::win::vdisplay::restore_pending();
                                std::process::exit(0);
                            });
                        }
                        id != 2
                    },
                );
            })
            .ok();
    }

    pub fn play_owner(join: crate::account::JoinInfo, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let shared = link.shared.clone();
        let r = (|| -> anyhow::Result<crate::connect::Connected> {
            let st = Store::open()?;
            crate::win::firewall::ensure_in_background();
            crate::connect::connect_owner(&st, &crate::connect::ServerInfo::default(), &join)
        })();
        let conn = match r {
            Ok(c) => c,
            Err(e) => {
                let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
                return;
            }
        };
        shared.lock().unwrap().running = true;
        let _ = res.send(Ok(()));
        let args = crate::client::ClientArgs { res: None, fps: 60, mbps: 20, codec: "auto".into() };
        if let Err(e) = crate::client::run(args, conn, Some(link)) {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
    }

    pub fn play_guest(join: crate::account::JoinInfo, via: crate::account::GuestVia, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let shared = link.shared.clone();
        let r = (|| -> anyhow::Result<crate::connect::Connected> {
            let st = Store::open()?;
            crate::win::firewall::ensure_in_background();
            crate::connect::connect_guest(&st, &crate::connect::ServerInfo::default(), &join, &via)
        })();
        let conn = match r {
            Ok(c) => c,
            Err(e) => {
                let _ = res.send(Err(format!("No se pudo entrar: {e:#}")));
                return;
            }
        };
        shared.lock().unwrap().running = true;
        let _ = res.send(Ok(()));
        let args = crate::client::ClientArgs { res: None, fps: 60, mbps: 15, codec: "auto".into() };
        if let Err(e) = crate::client::run(args, conn, Some(link)) {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
    }

    pub fn play(host: PairedHost, pw: String, mbps: u32, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let shared = link.shared.clone();
        let r = (|| -> anyhow::Result<crate::connect::Connected> {
            let st = Store::open()?;
            crate::win::firewall::ensure_in_background();
            crate::connect::connect(&st, &crate::connect::ServerInfo::default(), &host, &pw, false)
        })();
        let conn = match r {
            Ok(c) => c,
            Err(e) => {
                let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
                return;
            }
        };
        shared.lock().unwrap().running = true;
        let _ = res.send(Ok(()));
        let args = crate::client::ClientArgs { res: host.res, fps: host.fps.unwrap_or(60), mbps, codec: host.codec.clone().unwrap_or_else(|| "auto".into()) };
        if let Err(e) = crate::client::run(args, conn, Some(link)) {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
    }

    pub fn autostart_enabled() -> bool {
        crate::win::autostart::enabled()
    }

    pub fn service_enabled() -> bool {
        crate::store::service_enabled()
    }

    /// Estado del servicio (consultado como mucho cada 3 s).
    pub fn has_unlock_pin() -> bool {
        crate::store::has_unlock_pin()
    }

    /// Antes de reiniciarse para actualizar: las pantallas como estaban.
    pub fn before_update() {
        crate::win::vdisplay::restore_pending();
    }

    pub fn set_unlock_pin(pin: Option<&str>) {
        if let Err(e) = crate::store::save_unlock_pin(pin) {
            tracing::warn!("no se pudo guardar el PIN: {e:#}");
        }
    }

    pub fn service_state() -> String {
        static CACHE: std::sync::Mutex<Option<(std::time::Instant, &'static str)>> = std::sync::Mutex::new(None);
        let mut c = CACHE.lock().unwrap();
        if c.is_none_or(|(t, _)| t.elapsed().as_secs() >= 3) {
            *c = Some((std::time::Instant::now(), crate::win::service::state_text()));
        }
        c.unwrap().1.to_string()
    }

    pub fn set_service(on: bool) {
        if crate::win::service::request(on) && on {
            // copia de la identidad y los PCs autorizados para el servicio
            if let Ok(st) = Store::open() {
                st.export_for_service();
            }
        }
    }

    pub fn set_autostart(on: bool) -> bool {
        crate::win::autostart::request(on)
    }

    pub fn offer_install() -> bool {
        !crate::win::install::running_installed()
    }

    pub fn install() -> anyhow::Result<()> {
        let exe = crate::win::install::install()?;
        std::process::Command::new(exe).spawn()?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod backend {
    use super::*;

    pub struct Host {
        pub host_id: String,
    }

    impl Host {
        pub fn playing(&self) -> Option<(String, String)> {
            None
        }
        pub fn members(&self) -> Vec<RoomMember> {
            Vec::new()
        }
        pub fn pads_locked(&self) -> bool {
            false
        }
        pub fn room_cmd(&self, _c: crate::room::RoomCmd) {}
        pub fn local_start(&self) {}
        pub fn local_stop(&self) {}
        pub fn local_id(&self) -> Option<u32> {
            None
        }
        pub fn local_chat(&self, _t: &str) -> Result<(), String> {
            Ok(())
        }
        pub fn chat_lines(&self) -> Vec<(String, String)> {
            Vec::new()
        }
        pub fn join_asks(&self) -> Vec<(u32, String)> {
            Vec::new()
        }
        pub fn answer_ask(&self, _id: u32, _ok: bool) {}
        pub fn invite_friend(&self, _to: &str, _s: bool) -> anyhow::Result<()> {
            Ok(())
        }
        pub fn new_code(&self, _m: u32, _u: u32, _p: &str, _s: bool) -> anyhow::Result<String> {
            Ok(String::new())
        }
        pub fn pairing_code(&self) -> String {
            String::new()
        }
        pub fn disconnect(&self) {}
    }

    pub fn start_host(_a: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> anyhow::Result<Host> {
        anyhow::bail!("solo funciona en Windows")
    }
    pub fn local_games() -> Vec<Game> {
        Vec::new()
    }
    pub fn game_status() -> crate::library::GameStatus {
        Default::default()
    }
    pub fn stats_text() -> String {
        String::new()
    }
    pub fn sensitivity() -> f64 {
        1.0
    }
    pub fn voice_on() -> bool {
        false
    }
    pub fn view_monitor() -> u8 {
        crate::net::VIEW_DEFAULT
    }
    pub fn take_screenshot() {}
    pub fn save_clip() {}
    pub fn capture_result() -> Option<(String, bool)> {
        None
    }
    pub fn set_view_monitor(_v: u8) {}
    pub fn set_voice(_on: bool) {}
    pub fn set_sensitivity(_k: f64) {}
    pub fn take_overlay_request() -> bool {
        false
    }
    pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn video_fullscreen() -> bool {
        false
    }
    pub fn set_video_fullscreen(_on: bool) {}
    pub fn focus_video() {}
    pub struct Pad {
        pub player: usize,
        pub name: String,
        pub battery: Option<i32>,
        pub charging: bool,
    }
    pub fn pads() -> Vec<Pad> {
        Vec::new()
    }
    pub fn first_instance() -> bool {
        true
    }
    pub fn close_other_instances() {}
    pub fn close_other_instances_quiet() -> bool {
        false
    }
    pub fn local_games_all() -> Vec<(Game, GameCfg)> {
        Vec::new()
    }
    pub fn local_cover(_id: &str) -> Option<Vec<u8>> {
        None
    }
    pub fn launch_local(_id: &str) {}
    pub fn local_overlay_request() -> bool {
        false
    }
    #[derive(Default, Clone)]
    pub struct WakeState {
        pub report: Option<()>,
        pub analyzing: bool,
        pub test: Option<bool>,
        pub shutdown_pending: bool,
    }
    pub fn wake_state() -> WakeState {
        WakeState::default()
    }
    pub fn wake_verdict(_r: &()) -> Vec<(Option<bool>, String)> {
        Vec::new()
    }
    pub fn wake_refresh() {}
    pub fn wake_prepare() {}
    pub fn wake_test() {}
    pub fn wake_cancel_shutdown() {}
    pub fn local_lock_request() -> bool {
        false
    }
    pub fn local_overlay_rect() -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn focus_local_game() {}
    pub fn local_status() -> crate::library::GameStatus {
        Default::default()
    }
    pub fn close_local_game() {}
    pub fn controls_changed() {}
    pub fn stats_overlay() -> bool {
        false
    }
    pub fn stats_overlay_saved(p: &crate::profile::Profile) -> bool {
        p.stats_overlay
    }
    pub fn set_stats_overlay(_on: bool) {}
    pub fn add_custom(_exe: std::path::PathBuf, _name: String) -> anyhow::Result<()> {
        anyhow::bail!("solo funciona en Windows")
    }
    pub fn tray(_ctx: egui::Context, _flags: Arc<TrayFlags>) {}
    pub fn play(_host: PairedHost, _pw: String, _mbps: u32, _link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let _ = res.send(Err("solo funciona en Windows".into()));
    }
    pub fn play_owner(_j: crate::account::JoinInfo, _link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let _ = res.send(Err("solo funciona en Windows".into()));
    }
    pub fn play_guest(_j: crate::account::JoinInfo, _v: crate::account::GuestVia, _link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let _ = res.send(Err("solo funciona en Windows".into()));
    }
    pub fn autostart_enabled() -> bool {
        false
    }
    pub fn service_enabled() -> bool {
        false
    }
    pub fn set_service(_on: bool) {}

    pub fn service_state() -> String {
        String::new()
    }

    pub fn has_unlock_pin() -> bool {
        false
    }

    pub fn before_update() {}

    pub fn set_unlock_pin(_pin: Option<&str>) {}
    pub fn set_autostart(_on: bool) -> bool {
        false
    }
    pub fn offer_install() -> bool {
        false
    }
    pub fn install() -> anyhow::Result<()> {
        anyhow::bail!("solo funciona en Windows")
    }
}

// ---------------------------------------------------------------- jugar juntos

/// Un jugador de la partida de este PC (vista del dueño del PC2).
#[derive(Clone)]
pub struct RoomMember {
    pub id: u32,
    pub key: String,
    pub label: String,
    pub admin: bool,
    pub keyboard: bool,
    pub wants_keyboard: bool,
    pub spectator: bool,
    pub muted: bool,
}

impl App {
    /// Chat de la partida: los últimos `n` mensajes y la caja para escribir.
    fn chat_panel(&mut self, ui: &mut egui::Ui, n: usize) {
        let Some(sh) = self.shared.clone() else { return };
        let msgs = {
            let mut g = sh.lock().unwrap();
            if g.room.is_none() {
                return;
            }
            g.chat_unread = 0;
            g.chat.iter().rev().take(n).rev().cloned().collect::<Vec<_>>()
        };
        ui.label(RichText::new(tx!("💬 Chat", "💬 Chat")).strong());
        for (_, from, text) in &msgs {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{from}:")).strong().small());
                ui.label(RichText::new(text).small());
            });
        }
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.chat_input).hint_text(tx!("Escribe un mensaje…", "Write a message…")).desired_width(220.0).char_limit(300));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button(tx!("Enviar", "Send")).clicked() || enter) && !self.chat_input.trim().is_empty() {
                let t = std::mem::take(&mut self.chat_input);
                self.send(Cmd::Chat(t));
                r.request_focus();
            }
        });
    }

    /// PC1: quién está en la partida y, si soy el admin, sus botones y ajustes.
    fn room_panel(&mut self, ui: &mut egui::Ui, compact: bool) {
        use crate::room::RoomCmd;
        let Some(sh) = self.shared.clone() else { return };
        let (room, asks, notice) = {
            let mut g = sh.lock().unwrap();
            g.join_asks.retain(|(_, _, t)| t.elapsed() < Duration::from_secs(45));
            if g.notice.as_ref().is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(8)) {
                g.notice = None;
            }
            (g.room.clone(), g.join_asks.clone(), g.notice.clone())
        };
        if let Some((n, _)) = &notice {
            ui.label(RichText::new(format!("⚠ {n}")).color(Color32::from_rgb(230, 180, 80)));
        }
        let Some(room) = room else { return };
        let admin = room.i_am_admin();
        let mut cmd: Option<RoomCmd> = None;
        let (speaking, muted_local) = {
            let g = sh.lock().unwrap();
            (g.speaking.clone(), g.muted_local.clone())
        };
        for (id, label, _) in &asks {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("«{label}» quiere unirse a la partida", "«{label}» wants to join the game")).strong());
                if ui.button(tx!("Aceptar", "Accept")).clicked() {
                    cmd = Some(RoomCmd::Approve { id: *id, ok: true });
                }
                if ui.button(tx!("Rechazar", "Reject")).clicked() {
                    cmd = Some(RoomCmd::Approve { id: *id, ok: false });
                }
            });
        }
        if let Some(RoomCmd::Approve { id, .. }) = &cmd {
            sh.lock().unwrap().join_asks.retain(|(i, _, _)| i != id);
        }
        if compact && room.members.len() <= 1 && asks.is_empty() {
            ui.label(RichText::new(tx!("👥 Solo tú en la partida · otros PCs con permiso pueden unirse", "👥 Only you in the game · other PCs with permission can join")).small().weak());
        } else {
            ui.label(RichText::new(tx!("👥 Jugadores ({}/{}){}", "👥 Players ({}/{}){}", room.members.len(), room.max, if room.closed { tx!(" · cerrada", " · closed") } else { String::new() })).strong());
            for m in &room.members {
                ui.horizontal_wrapped(|ui| {
                    let mut t = String::new();
                    if m.admin {
                        t += "👑 ";
                    }
                    if m.keyboard {
                        t += "⌨ ";
                    }
                    if m.spectator {
                        t += "👁 ";
                    }
                    t += &m.label();
                    if m.id == room.you {
                        t += &tx!(" (tú)", " (you)");
                    }
                    let talking = speaking.get(&m.id).is_some_and(|t| t.elapsed() < Duration::from_millis(400) || *t > std::time::Instant::now());
                    if talking && VOICE_UI {
                        t += " 🔊";
                    }
                    if m.muted {
                        t += " 🔇";
                    }
                    ui.label(t);
                    if m.id != room.you && VOICE_UI {
                        let local = muted_local.contains(&m.id);
                        if ui.small_button(if local { "🔈" } else { "🔕" }).on_hover_text(if local { tx!("Volver a oírle", "Hear them again") } else { tx!("No oírle (solo tú)", "Don't hear them (only you)") }).clicked() {
                            let mut g = sh.lock().unwrap();
                            if local {
                                g.muted_local.remove(&m.id);
                            } else {
                                g.muted_local.insert(m.id);
                            }
                        }
                    }
                    if admin && m.id != room.you {
                        if !m.keyboard && ui.small_button(tx!("⌨ Dar teclado", "⌨ Give keyboard")).clicked() {
                            cmd = Some(RoomCmd::Keyboard { id: m.id });
                        }
                        if ui.small_button(tx!("👑 Hacer admin", "👑 Make admin")).clicked() {
                            cmd = Some(RoomCmd::Admin { id: m.id });
                        }
                        if ui.small_button(if m.spectator { tx!("🎮 Jugador", "🎮 Player") } else { tx!("👁 Espectador", "👁 Spectator") }).clicked() {
                            cmd = Some(RoomCmd::Role { id: m.id, spectator: !m.spectator });
                        }
                        if ui.small_button(if m.muted { tx!("Quitar silencio", "Unmute") } else { tx!("Silenciar", "Mute") }).on_hover_text(tx!("Su chat no llega a nadie", "Their chat reaches nobody")).clicked() {
                            cmd = Some(RoomCmd::Mute { id: m.id, on: !m.muted });
                        }
                        if ui.small_button(tx!("Expulsar", "Kick")).clicked() {
                            cmd = Some(RoomCmd::Kick { id: m.id });
                        }
                        if ui.small_button(tx!("Bloquear", "Block")).on_hover_text(tx!("No podrá volver a esta partida", "Can't come back to this game")).clicked() {
                            cmd = Some(RoomCmd::Ban { id: m.id });
                        }
                    }
                    if admin && m.id == room.you && !m.keyboard && ui.small_button(tx!("⌨ Recuperar el teclado", "⌨ Take the keyboard")).clicked() {
                        cmd = Some(RoomCmd::Keyboard { id: m.id });
                    }
                    if m.id == room.you && !m.keyboard && !m.spectator {
                        ui.label(RichText::new(tx!("Tu teclado y ratón van como un mando propio", "Your keyboard and mouse work as your own controller"))
                            .small()
                            .weak())
                            .on_hover_text(tx!(
                                "WASD o flechas: moverse · Espacio: A · J o clic izq.: X · K o clic der.: B · L: Y · Q/E: LB/RB · Ctrl/Mayús: LT/RT · Enter: Start · Tab: Back · 1-4: cruceta · ratón: stick derecho",
                                "WASD or arrows: move · Space: A · J or left click: X · K or right click: B · L: Y · Q/E: LB/RB · Ctrl/Shift: LT/RT · Enter: Start · Tab: Back · 1-4: d-pad · mouse: right stick"
                            ));
                    }
                    if !admin && m.id != room.you && !m.admin && room.vote.is_none() && !room.me().is_some_and(|x| x.spectator) && ui.small_button(tx!("🗳 Votar echarle", "🗳 Vote to kick")).clicked() {
                        cmd = Some(RoomCmd::StartVote { vote: crate::room::VoteKind::Kick { id: m.id, name: m.label() } });
                    }
                });
            }
            // votación en curso
            let me_spec = room.me().is_some_and(|m| m.spectator);
            if let Some(v) = &room.vote {
                ui.horizontal_wrapped(|ui| {
                    let what = v.kind.as_ref().map(vote_text).unwrap_or_else(|| v.text.clone());
                    ui.label(RichText::new(tx!("🗳 {} propone {what} · sí {}/{} · {} s", "🗳 {} proposes to {what} · yes {}/{} · {} s", v.by, v.yes, v.needed, v.secs_left)).strong().color(Color32::from_rgb(110, 170, 255)));
                    if !me_spec {
                        if ui.add(egui::Button::new(tx!("Sí", "Yes")).selected(v.mine == Some(true))).clicked() {
                            cmd = Some(RoomCmd::Cast { yes: true });
                        }
                        if ui.add(egui::Button::new("No").selected(v.mine == Some(false))).clicked() {
                            cmd = Some(RoomCmd::Cast { yes: false });
                        }
                    }
                });
                ui.ctx().request_repaint_after(Duration::from_millis(500));
            } else if let Some((ok, k)) = &room.last_vote_kind {
                let t = if *ok { tx!("🗳 Aprobado: {}", "🗳 Passed: {}", vote_text(k)) } else { tx!("🗳 Rechazado: {}", "🗳 Rejected: {}", vote_text(k)) };
                ui.label(RichText::new(t).small().weak());
            } else if let Some(l) = &room.last_vote {
                ui.label(RichText::new(format!("🗳 {l}")).small().weak());
            }
            if VOICE_UI {
                ui.horizontal_wrapped(|ui| {
                    let mut v = backend::voice_on();
                    if ui.checkbox(&mut v, tx!("🎤 Hablar con los demás (Ctrl+Mayús+M)", "🎤 Talk to the others (Ctrl+Shift+M)")).changed() {
                        backend::set_voice(v);
                    }
                });
            }
            if admin {
                if pads_lock_button(ui, room.pads_locked) {
                    cmd = Some(RoomCmd::LockPads { on: !room.pads_locked });
                }
            } else if room.pads_locked && !me_spec {
                ui.label(RichText::new(tx!("🔒 El admin ha bloqueado los mandos (p. ej. en los menús): espera a que los desbloquee", "🔒 The admin has locked the controllers (e.g. in menus): wait until they unlock them")).color(Color32::from_rgb(230, 180, 80)));
            }
            if admin || room.others_invite {
                self.invite_controls(ui, admin);
            }
            if admin {
                ui.horizontal_wrapped(|ui| {
                    let mut oi = room.others_invite;
                    if ui.checkbox(&mut oi, tx!("Los demás pueden invitar", "Others can invite")).changed() {
                        cmd = Some(RoomCmd::OthersInvite { on: oi });
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    let mut closed = room.closed;
                    if ui.checkbox(&mut closed, tx!("Cerrar la partida", "Close the game")).on_hover_text(tx!("No entra nadie más", "Nobody else can join")).changed() {
                        cmd = Some(RoomCmd::Close { closed });
                    }
                    let mut max = room.max as u32;
                    ui.label(tx!("Máx.:", "Max:"));
                    if ui.add(egui::DragValue::new(&mut max).range(1..=8)).changed() {
                        cmd = Some(RoomCmd::Max { max: max as u8 });
                    }
                    ui.label(tx!("Espectadores máx.:", "Max spectators:"));
                    let mut ms = room.max_spectators as u32;
                    if ui.add(egui::DragValue::new(&mut ms).range(0..=16)).changed() {
                        cmd = Some(RoomCmd::MaxSpectators { max: ms as u8 });
                    }
                    let mut gl = room.guests_launch;
                    if ui.checkbox(&mut gl, tx!("Los demás pueden cambiar de juego", "Others can change the game")).changed() {
                        cmd = Some(RoomCmd::GuestsLaunch { on: gl });
                    }
                });
            }
        }
        if let Some(c) = cmd {
            self.send(Cmd::Room(c));
        }
    }

    /// PC2 (dueño): la partida que se está jugando en este PC y sus ajustes.

    /// Sesión local: quien pide unirse (decide el dueño) y el chat de la partida.
    fn local_session_extras(&mut self, ui: &mut egui::Ui) {
        let Some(h) = &self.host else { return };
        for (id, who) in h.join_asks() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tx!("«{who}» quiere unirse", "«{who}» wants to join")).strong());
                if ui.button(tx!("Dejarle entrar", "Let in")).clicked() {
                    h.answer_ask(id, true);
                }
                if ui.button(tx!("No", "No")).clicked() {
                    h.answer_ask(id, false);
                }
            });
        }
        egui::CollapsingHeader::new(tx!("💬 Chat de la partida", "💬 Game chat")).id_salt("chat_local").default_open(true).show(ui, |ui| {
            let lines = h.chat_lines();
            egui::ScrollArea::vertical().max_height(140.0).stick_to_bottom(true).id_salt("chat_local_sc").show(ui, |ui| {
                if lines.is_empty() {
                    ui.label(RichText::new(tx!("Aún no hay mensajes.", "No messages yet.")).weak());
                }
                for (from, text) in &lines {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("{from}:")).strong());
                        ui.label(text);
                    });
                }
            });
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.local_chat).hint_text(tx!("Escribe un mensaje…", "Type a message…")).desired_width(260.0));
                let send = ui.button(tx!("Enviar", "Send")).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if send && !self.local_chat.trim().is_empty() {
                    if let Err(e) = h.local_chat(&self.local_chat) {
                        tracing::warn!("chat: {e}");
                    }
                    self.local_chat.clear();
                    r.request_focus();
                }
            });
        });
        // (para que lleguen solos los mensajes y las peticiones)
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }

    fn owner_room_panel(&mut self, ui: &mut egui::Ui) {
        use crate::room::RoomCmd;
        let members = self.host.as_ref().map(|h| h.members()).unwrap_or_default();
        ui.label(RichText::new(tx!("Jugar juntos", "Play together")).strong());
        // Sesión en este PC: el dueño sigue usándolo y los demás se unen.
        let local = self.host.as_ref().and_then(|h| h.local_id());
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match local {
                None => {
                    ui.label(tx!(
                        "Empieza una sesión aquí para seguir usando este PC mientras amigos e invitados se unen (con los permisos de siempre).",
                        "Start a session here to keep using this PC while friends and guests join (with the usual permissions)."
                    ));
                    if ui.button(RichText::new(tx!("▶ Iniciar sesión en este PC", "▶ Start a session on this PC")).strong()).clicked() {
                        if let Some(h) = &self.host {
                            h.local_start();
                        }
                    }
                }
                Some(_) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tx!("● Sesión en este PC en marcha", "● Session on this PC running")).color(Color32::from_rgb(90, 200, 120)).strong());
                        if ui.button(tx!("■ Terminar sesión", "■ End session")).on_hover_text(tx!("Los que se hayan unido salen también", "Everyone who joined leaves too")).clicked() {
                            if let Some(h) = &self.host {
                                h.local_stop();
                            }
                        }
                    });
                    ui.label(RichText::new(tx!(
                        "Invita a tus amigos o crea un código abajo. Tú tienes el teclado y el ratón: los demás juegan con mando hasta que se lo des.",
                        "Invite your friends or create a code below. You have the keyboard and mouse: the others play with a controller until you give it to them."
                    )).small().weak());
                }
            }
        });
        if local.is_some() {
            if let Some(h) = &self.host {
                let locked = h.pads_locked();
                if pads_lock_button(ui, locked) {
                    h.room_cmd(RoomCmd::LockPads { on: !locked });
                }
            }
            self.local_session_extras(ui);
        }
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(tx!("Jugadores a la vez como máximo:", "Max players at once:"));
            let mut m = self.prof.room_max.max(1) as u32;
            if ui.add(egui::DragValue::new(&mut m).range(1..=8)).changed() {
                self.prof.room_max = m as u8;
                changed = true;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tx!("Para unirse a una partida en curso:", "To join a game in progress:"));
            changed |= ui.radio_value(&mut self.prof.room_approval, 1, tx!("lo aprueba el admin de la partida", "the game's admin approves")).changed();
            changed |= ui.radio_value(&mut self.prof.room_approval, 2, tx!("lo apruebo yo", "I approve")).changed();
            changed |= ui.radio_value(&mut self.prof.room_approval, 0, tx!("entra directamente", "joins directly")).changed();
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tx!("Espectadores como máximo:", "Max spectators:"));
            let mut m = self.prof.room_spectators as u32;
            if ui.add(egui::DragValue::new(&mut m).range(0..=16)).changed() {
                self.prof.room_spectators = m as u8;
                changed = true;
            }
        });
        changed |= ui.checkbox(&mut self.prof.room_guests_launch, tx!("Los que no son admin pueden abrir y cerrar juegos", "Non-admins can open and close games")).changed();
        if changed {
            let _ = profile::save_profile(&self.prof);
        }
        if members.is_empty() {
            return;
        }
        ui.label(RichText::new(tx!("Partida en curso ({}):", "Game in progress ({}):", members.len())).strong());
        self.invite_controls(ui, true);
        let mut cmd: Option<RoomCmd> = None;
        for m in &members {
            ui.horizontal_wrapped(|ui| {
                let me = m.key == crate::room::LOCAL_KEY;
                ui.label(format!("{}{}{}{}", if m.admin { "👑 " } else { "" }, if m.keyboard { "⌨ " } else { "" }, m.label, if me { tx!(" (tú, en este PC)", " (you, on this PC)") } else { String::new() }));
                if me {
                    if !m.keyboard && ui.small_button(tx!("⌨ Recuperar teclado", "⌨ Take the keyboard back")).clicked() {
                        cmd = Some(RoomCmd::Keyboard { id: m.id });
                    }
                    if !m.admin && ui.small_button(tx!("👑 Volver a ser admin", "👑 Be admin again")).clicked() {
                        cmd = Some(RoomCmd::Admin { id: m.id });
                    }
                    return;
                }
                if ui.small_button(tx!("👁/🎮", "👁/🎮")).on_hover_text(tx!("Pasar a espectador o a jugador", "Switch between spectator and player")).clicked() {
                    cmd = Some(RoomCmd::Role { id: m.id, spectator: !m.spectator });
                }
                if ui.small_button(tx!("Silenciar", "Mute")).clicked() {
                    cmd = Some(RoomCmd::Mute { id: m.id, on: !m.muted });
                }
                if !m.keyboard && ui.small_button(tx!("⌨ Dar teclado", "⌨ Give keyboard")).clicked() {
                    cmd = Some(RoomCmd::Keyboard { id: m.id });
                }
                if !m.admin && ui.small_button(tx!("👑 Hacer admin", "👑 Make admin")).clicked() {
                    cmd = Some(RoomCmd::Admin { id: m.id });
                }
                if ui.small_button(tx!("Expulsar", "Kick")).clicked() {
                    cmd = Some(RoomCmd::Kick { id: m.id });
                }
                if ui.small_button(tx!("Bloquear", "Block")).clicked() {
                    cmd = Some(RoomCmd::Ban { id: m.id });
                }
            });
        }
        if let (Some(c), Some(h)) = (cmd, &self.host) {
            h.room_cmd(c);
        }
    }
}

// ---------------------------------------------------------------- autoprueba: capturas de la ventana

/// El chat de voz está oculto por ahora (el usuario lo pidió así; el código sigue).
const VOICE_UI: bool = false;

fn capture_mode() -> bool {
    std::env::var_os("PUENTE_CAPTURAS").is_some()
}

#[derive(Clone, Copy, Debug)]
enum Shot {
    Home,
    Profile,
    Hosts,
    AddHost,
    Password,
    Clients,
    AddClient,
    ClientCfg,
    Remote,
    Overlay,
    Friends,
    LocalOverlay,
    Controls,
}

struct Capture {
    out: std::path::PathBuf,
    /// (pantalla, inglés, claro)
    shots: Vec<(Shot, bool, bool)>,
    idx: usize,
    frames: u32,
    requested: bool,
    saved: Vec<String>,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
}

/// `puente --prueba-ui SALIDA`: abre la ventana con datos de ejemplo y guarda una captura de cada
/// pantalla (español/inglés, oscuro/claro) para revisarlas.
pub fn run_capture(out: std::path::PathBuf) -> anyhow::Result<()> {
    unsafe { std::env::set_var("PUENTE_CAPTURAS", "1") };
    std::fs::create_dir_all(&out)?;
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Puente").with_inner_size([1180.0, 760.0]), ..Default::default() };
    let tray = Arc::new(TrayFlags::default());
    eframe::run_native(
        "Puente",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let mut a = App::new(&cc.egui_ctx, tray);
            use Shot::*;
            let mut shots: Vec<(Shot, bool, bool)> = [Home, Profile, Hosts, Clients, Remote, Overlay, Friends, LocalOverlay, Controls].iter().map(|&s| (s, false, false)).collect();
            shots.extend([Home, Profile, Hosts, Remote, Overlay, Friends].iter().map(|&s| (s, true, true)));
            a.capture = Some(Capture { out, shots, idx: 0, frames: 0, requested: false, saved: Vec::new(), image: Default::default() });
            a.fake_data();
            Ok(Box::new(a))
        }),
    )
    .map_err(|e| anyhow::anyhow!("ventana: {e}"))
}

impl App {
    /// Datos de ejemplo (PCs, conexiones, juegos) para las capturas.
    fn fake_data(&mut self) {
        let g = |id: &str, name: &str, played: u64| Game { id: id.into(), name: name.into(), source: "Steam".into(), fav: false, played, last: crate::store::now_secs().saturating_sub(86400 * 2) };
        let games = vec![g("steam:960090", "Bloons TD 6", 123 * 3600), g("steam:730", "Counter-Strike 2", 40 * 3600), g("custom:1", "Minecraft", 300 * 3600), g("custom:2", "Juego de prueba", 0), g("steam:1145360", "Hades", 15 * 3600)];
        self.local = games.clone();
        self.prof.name = "Nova".into();
        self.hosts = vec![PairedHost { name: "PC-SALON".into(), host_id: "AB12-CD34-EF56-GH78".into(), noise_public: "clave-host".into(), paired_at: 0, alias: Some("PC del salón".into()), profile_name: Some("Nova".into()), fps: None, mbps: None, codec: None, res: None, macs: vec!["00:11:22:33:44:55".into()], sens: None }];
        self.clients = vec![PairedClient {
            name: "PORTATIL".into(),
            noise_public: "clave-cliente".into(),
            password_hash: String::new(),
            paired_at: 0,
            alias: Some("Portátil".into()),
            profile_name: Some("Nova".into()),
            denied_games: vec!["steam:730".into()],
            desktop: false,
            locked: true,
            multi: true,
            schedule: Some((17, 22)),
            daily_limit_min: Some(120),
            expires_at: None,
            ask_each_time: false,
            power: true,
            clipboard: true,
            files: false,
        }];
        let sh: Shared = Arc::new(Mutex::new(LibShared::default()));
        {
            let mut s = sh.lock().unwrap();
            s.games = games;
            s.running = true;
            s.status = crate::library::GameStatus { state: "jugando".into(), name: "Bloons TD 6".into(), msg: String::new(), desk: String::new() };
            let mv = |id: u32, user: &str, device: &str, admin: bool, keyboard: bool, wants: bool| crate::room::MemberView { id, user: user.into(), device: device.into(), admin, keyboard, wants_keyboard: wants, pcs: if id == 1 { 2 } else { 1 }, spectator: id == 3, muted: false };
            s.room = Some(crate::room::RoomView {
                you: 1,
                members: vec![mv(1, "Nova", "PORTATIL", true, true, false), mv(2, "Marc", "PC-MARC", false, false, true), mv(3, "Laia", "SOBREMESA", false, false, false)],
                max: 4,
                closed: false,
                pads_locked: false,
                guests_launch: false,
                others_invite: true,
                max_spectators: 4,
                vote: Some(crate::room::VoteView { text: "cambiar a «Hades»".into(), kind: Some(crate::room::VoteKind::Game { id: "steam:1145360".into(), name: "Hades".into() }), by: "Marc".into(), yes: 1, no: 0, needed: 2, secs_left: 21, mine: None }),
                last_vote: None,
                last_vote_kind: None,
            });
            s.join_asks = vec![(9, "Pau · PC-PAU".into(), std::time::Instant::now())];
            s.chat = vec![(1, "Marc".into(), "¿Una partida más?".into()), (2, "nova-PORTATIL".into(), "Venga, la última".into())];
            s.speaking.insert(2, std::time::Instant::now() + Duration::from_secs(3600));
        }
        self.shared = Some(sh);
        self.connected_to = Some("PC del salón".into());
        self.last_host = Some(0);
        self.play_started = std::time::Instant::now().checked_sub(Duration::from_secs(21 * 60)).map(|t| ("Bloons TD 6".to_string(), t));
        // amigos de ejemplo
        use puente_proto::{AccountInfo, DeviceInfo, FriendInfo};
        let dev = |id: &str, label: &str, online: bool, status: &str| DeviceInfo { id: id.into(), label: label.into(), online, status: status.into(), wake: false };
        let id = crate::store::Identity::generate().unwrap();
        let join = crate::account::JoinInfo::new(&id, "PC-MARC", "Hades").unwrap();
        crate::account::set_example(
            AccountInfo {
                name: Some("nova".into()),
                devices: vec![dev("A", "PORTATIL", true, ""), dev("B", "PC-SALON", false, "")],
                friends: vec![
                    FriendInfo { name: "marc".into(), devices: vec![dev("C", "PC-MARC", true, r#"{"game":"Hades","players":2,"max":4}"#)] },
                    FriendInfo { name: "laia".into(), devices: vec![dev("D", "SOBREMESA", false, "")] },
                ],
                requests_in: vec!["pau".into()],
                requests_out: vec!["nuria".into()],
                blocked: vec![],
                link_requests: vec![dev("E", "TELE-SALON", true, "")],
                pending_link: None,
                has_password: true,
                groups: vec![("Familia".into(), vec!["laia".into()]), ("Cole".into(), vec!["marc".into()])],
            },
            vec![crate::account::Invite { from: "marc".into(), join, token: "t".into(), at: std::time::Instant::now() }],
        );
    }

    fn capture_step(&mut self, ctx: &egui::Context) {
        ctx.request_repaint();
        // ¿llegó la captura pedida?
        let Some(c) = self.capture.as_mut() else { return };
        let shot = c.image.lock().unwrap().take();
        if let Some(img) = shot {
            let (s, en, light) = c.shots[c.idx];
            let name = format!("{:02}-{:?}-{}-{}.png", c.idx + 1, s, if en { "en" } else { "es" }, if light { "claro" } else { "oscuro" }).to_lowercase();
            let px: Vec<u8> = img.pixels.iter().flat_map(|p| p.to_array()).collect();
            if let Some(i) = image::RgbaImage::from_raw(img.size[0] as u32, img.size[1] as u32, px) {
                if i.save(c.out.join(&name)).is_ok() {
                    c.saved.push(name);
                }
            }
            c.idx += 1;
            c.frames = 0;
            c.requested = false;
        }
        if c.idx >= c.shots.len() {
            let _ = std::fs::write(c.out.join("capturas.txt"), c.saved.join("\n"));
            std::process::exit(if c.saved.len() == c.shots.len() { 0 } else { 1 });
        }
        // (que nada la oculte: oculta, egui deja de pintar y la captura no llegaría)
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        if c.frames == 0 {
            // preparar la pantalla
            let (s, en, light) = c.shots[c.idx];
            tracing::info!("captura {}: {:?} {} {}", c.idx + 1, s, if en { "en" } else { "es" }, if light { "claro" } else { "oscuro" });
            self.prof.lang = if en { "en".into() } else { "es".into() };
            let theme = if light { "claro" } else { "oscuro" };
            self.prof.theme = theme.into();
            self.applied_theme = None;
            self.overlay = false;
            self.overlay_local = false;
            self.ctl = None;
            self.conn = Conn::Idle;
            self.screen = match s {
                Shot::Home => Screen::Home,
                Shot::Profile => Screen::Profile,
                Shot::Hosts => Screen::Hosts,
                Shot::AddHost => Screen::AddHost,
                Shot::Password => Screen::Password(0),
                Shot::Clients => Screen::Clients,
                Shot::AddClient => Screen::AddClient,
                Shot::ClientCfg => Screen::ClientCfg("clave-cliente".into()),
                Shot::Friends => Screen::Friends,
                Shot::Remote | Shot::Overlay => {
                    self.conn = Conn::Playing;
                    Screen::Remote
                }
                Shot::LocalOverlay => {
                    self.overlay = true;
                    self.overlay_local = true;
                    self.overlay_since = std::time::Instant::now() - Duration::from_secs(5);
                    Screen::Clients
                }
                Shot::Controls => {
                    self.conn = Conn::Playing;
                    let mut choice = crate::controls::Choice { custom: true, layout: Default::default() };
                    choice.layout.assign(0x21, crate::controls::Out::Button(crate::controls::A));
                    let acc = [("A", "Saltar"), ("X", "Ataque ligero"), ("B", "Ataque pesado"), ("Y", "Coger / lanzar arma"), ("RT", "Esquivar"), ("Start", "Menú / unirse")];
                    let info = crate::controls::GameInfo {
                        mando: "parcial".into(),
                        local: true,
                        acciones: acc.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
                        teclado: Default::default(),
                        nota: "Cada mando nuevo es un jugador: el J2 entra pulsando un botón en la selección de personaje.".into(),
                    };
                    self.ctl = Some(CtlEdit { game: "Brawlhalla".into(), choice, info: Arc::new(Mutex::new(Some(Some(info)))), tab: 0, wait: None, mods: egui::Modifiers::NONE, saved: false });
                    Screen::Remote
                }
            };
            if matches!(s, Shot::Overlay) {
                self.overlay = true;
                self.overlay_since = std::time::Instant::now() - Duration::from_secs(5);
            }
        }
        let c = self.capture.as_mut().unwrap();
        c.frames += 1;
        // unos fotogramas para que se asiente (carátulas generadas, tema…) y se pide la captura
        if c.frames == 12 && !c.requested {
            c.requested = true;
            let slot = c.image.clone();
            ctx.request_screenshot(move |img| *slot.lock().unwrap() = Some(img));
        }
        if c.frames > 200 {
            // (no llegó: se salta)
            c.idx += 1;
            c.frames = 0;
            c.requested = false;
        }
    }
}

// ---------------------------------------------------------------- J2: amigos, invitaciones y códigos

impl App {
    /// Invitar a un amigo conectado y crear un código (en la partida). `owner_or_admin` = puede
    /// crear códigos. En el PC2 (dueño) se hace directamente; en un PC1, se lo pide al PC2.
    fn invite_controls(&mut self, ui: &mut egui::Ui, owner_or_admin: bool) {
        use crate::room::RoomCmd;
        let on_pc2 = self.screen == Screen::Clients;
        let friends: Vec<String> = crate::account::info().map(|i| i.friends.iter().filter(|f| f.devices.iter().any(|d| d.online)).map(|f| f.name.clone()).collect()).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            if friends.is_empty() {
                ui.label(RichText::new(tx!("Invitar: ningún amigo conectado (pestaña Amigos)", "Invite: no friends online (Friends tab)")).small().weak());
            } else {
                ui.menu_button(tx!("✉ Invitar a un amigo", "✉ Invite a friend"), |ui| {
                    // grupos: a todos los suyos que estén conectados
                    let groups = crate::account::info().map(|i| i.groups.clone()).unwrap_or_default();
                    for (g, members) in &groups {
                        let online: Vec<String> = members.iter().filter(|m| friends.contains(m)).cloned().collect();
                        if !online.is_empty() && ui.button(tx!("👥 Todo «{g}» ({})", "👥 All «{g}» ({})", online.len())).clicked() {
                            for f in &online {
                                if on_pc2 {
                                    if let Some(h) = &self.host {
                                        let _ = h.invite_friend(f, self.invite_spec);
                                    }
                                } else {
                                    self.send(Cmd::Room(RoomCmd::Invite { to: f.clone(), spectator: self.invite_spec }));
                                }
                            }
                            ui.close();
                        }
                    }
                    if !groups.is_empty() {
                        ui.separator();
                    }
                    for f in &friends {
                        if ui.button(f).clicked() {
                            if on_pc2 {
                                if let Some(h) = &self.host {
                                    if let Err(e) = h.invite_friend(f, self.invite_spec) {
                                        crate::account::set_message(&format!("{e:#}"), true);
                                    }
                                }
                            } else {
                                self.send(Cmd::Room(RoomCmd::Invite { to: f.clone(), spectator: self.invite_spec }));
                            }
                            ui.close();
                        }
                    }
                });
            }
            if owner_or_admin {
                ui.menu_button(tx!("# Crear código", "# Create code"), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(tx!("Dura (min):", "Lasts (min):"));
                        ui.add(egui::DragValue::new(&mut self.c_min).range(1..=1440));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tx!("Personas:", "People:"));
                        ui.add(egui::DragValue::new(&mut self.c_uses).range(1..=8));
                    });
                    ui.horizontal(|ui| {
                        ui.label(tx!("Contraseña (opcional):", "Password (optional):"));
                        ui.add(egui::TextEdit::singleline(&mut self.c_pw).password(true).desired_width(110.0));
                    });
                    if ui.button(tx!("Crear", "Create")).clicked() {
                        if on_pc2 {
                            if let Some(h) = &self.host {
                                match h.new_code(self.c_min, self.c_uses, &self.c_pw, self.invite_spec) {
                                    Ok(c) => self.my_code = Some(c),
                                    Err(e) => crate::account::set_message(&format!("{e:#}"), true),
                                }
                            }
                        } else {
                            self.send(Cmd::Room(RoomCmd::Code { minutes: self.c_min, uses: self.c_uses, password: self.c_pw.clone(), spectator: self.invite_spec }));
                        }
                        self.c_pw.clear();
                        ui.close();
                    }
                });
            }
            ui.checkbox(&mut self.invite_spec, tx!("como espectador", "as spectator")).on_hover_text(tx!("Solo verá la partida, sin mando ni teclado", "They'll only watch, without controller or keyboard"));
            let code = if on_pc2 { self.my_code.clone() } else { self.shared.as_ref().and_then(|s| s.lock().unwrap().room_code.clone()) };
            if let Some(c) = code {
                ui.label(RichText::new(tx!("Código: {c}", "Code: {c}")).strong().color(Color32::from_rgb(110, 170, 255)));
                if ui.small_button(tx!("Copiar", "Copy")).clicked() {
                    ui.ctx().copy_text(c.split_whitespace().next().unwrap_or("").to_string());
                }
            }
        });
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
    }

    /// Entrar como invitado a la partida de otro PC.
    fn join_guest(&mut self, join: crate::account::JoinInfo, via: crate::account::GuestVia) {
        let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        let link = UiLink { cmds: cmd_rx, shared: shared.clone() };
        self.connected_to = Some(if join.pc.is_empty() { join.host.clone() } else { join.pc.clone() });
        self.last_host = None;
        self.own_target = None;
        self.session_pw.clear(); // (sin reconexión automática como invitado)
        self.user_quit = false;
        std::thread::Builder::new().name("sesion".into()).spawn(move || backend::play_guest(join, via, link, res_tx)).ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.remote_tex.clear();
        self.conn = Conn::Connecting(res_rx);
        self.joining_guest = true;
        crate::account::set_message(&tx!("Entrando en la partida…", "Joining the game…"), false);
    }

    fn friends_screen(&mut self, ui: &mut egui::Ui) {
        use puente_proto::AccReq;
        ui.heading(tx!("Amigos", "Friends"));
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
        let Some(info) = crate::account::info() else {
            ui.label(RichText::new(if crate::account::online() { tx!("Cargando…", "Loading…") } else { tx!("Sin conexión con el servidor de Puente (este PC debe estar compartiendo).", "No connection to the Puente server (this PC must be sharing).") }).weak());
            return;
        };
        let busy = matches!(self.conn, Conn::Connecting(_));
        egui::ScrollArea::vertical().show(ui, |ui| {
            if info.name.is_none() {
                ui.label(tx!("Crea tu cuenta o vincula este PC a la tuya (pestaña «Mis PCs»).", "Create your account or link this PC to yours («My PCs» tab)."));
                return;
            }
            // ---- invitaciones
            for inv in crate::account::invites() {
                ui.horizontal_wrapped(|ui| {
                    let game = if inv.join.game.is_empty() { String::new() } else { tx!(" a «{}»", " «{}»", inv.join.game) };
                    ui.label(RichText::new(tx!("✉ {} te invita a jugar{game} en «{}»", "✉ {} invites you to play{game} on «{}»", inv.from, inv.join.pc)).strong());
                    if ui.add_enabled(!busy, egui::Button::new(tx!("Unirme", "Join"))).clicked() {
                        crate::account::dismiss_invite(&inv.token);
                        self.join_guest(inv.join.clone(), crate::account::GuestVia::Invite(inv.token.clone()));
                    }
                    if ui.button(tx!("Ignorar", "Ignore")).clicked() {
                        crate::account::dismiss_invite(&inv.token);
                    }
                });
            }
            // ---- entrar con código
            ui.horizontal_wrapped(|ui| {
                ui.label(tx!("Entrar con un código:", "Join with a code:"));
                ui.add(egui::TextEdit::singleline(&mut self.f_code).hint_text("ABC123").desired_width(90.0));
                ui.add(egui::TextEdit::singleline(&mut self.f_code_pw).password(true).hint_text(tx!("contraseña (si tiene)", "password (if any)")).desired_width(150.0));
                if ui.add_enabled(!busy && !self.f_code.trim().is_empty(), egui::Button::new(tx!("Entrar", "Join"))).clicked() {
                    self.join_by_code();
                }
            });
            ui.separator();
            // ---- peticiones
            for r in &info.requests_in {
                ui.horizontal(|ui| {
                    ui.label(tx!("{r} quiere ser tu amigo", "{r} wants to be your friend"));
                    if ui.button(tx!("Aceptar", "Accept")).clicked() {
                        crate::account::send(AccReq::FriendAdd { name: r.clone() });
                    }
                    if ui.button(tx!("Rechazar", "Reject")).clicked() {
                        crate::account::send(AccReq::FriendRemove { name: r.clone() });
                    }
                    if ui.button(tx!("Bloquear", "Block")).clicked() {
                        crate::account::send(AccReq::Block { name: r.clone() });
                    }
                });
            }
            for r in &info.requests_out {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tx!("Petición enviada a {r}", "Request sent to {r}")).weak());
                    if ui.small_button(tx!("Cancelar", "Cancel")).clicked() {
                        crate::account::send(AccReq::FriendRemove { name: r.clone() });
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.f_friend).hint_text(tx!("usuario de tu amigo", "your friend's username")).desired_width(180.0));
                if ui.add_enabled(!self.f_friend.trim().is_empty(), egui::Button::new(tx!("Añadir amigo", "Add friend"))).clicked() {
                    crate::account::send(AccReq::FriendAdd { name: self.f_friend.trim().to_string() });
                    self.f_friend.clear();
                }
            });
            // ---- grupos
            ui.add_space(6.0);
            ui.label(RichText::new(tx!("Grupos", "Groups")).strong());
            let names: Vec<String> = info.friends.iter().map(|f| f.name.clone()).collect();
            for (g, members) in &info.groups {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("👥 {g}:")).strong());
                    for m in members {
                        if ui.small_button(format!("{m} ✕")).on_hover_text(tx!("Quitar del grupo", "Remove from the group")).clicked() {
                            let rest: Vec<String> = members.iter().filter(|x| *x != m).cloned().collect();
                            crate::account::send(AccReq::SetGroup { name: g.clone(), members: rest });
                        }
                    }
                    ui.menu_button("+", |ui| {
                        for n in names.iter().filter(|n| !members.contains(n)) {
                            if ui.button(n).clicked() {
                                let mut all = members.clone();
                                all.push(n.clone());
                                crate::account::send(AccReq::SetGroup { name: g.clone(), members: all });
                                ui.close();
                            }
                        }
                    });
                    if ui.small_button(tx!("Borrar grupo", "Delete group")).clicked() {
                        crate::account::send(AccReq::SetGroup { name: g.clone(), members: Vec::new() });
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.f_group).hint_text(tx!("nombre del grupo nuevo", "new group name")).desired_width(170.0));
                ui.add_enabled_ui(!self.f_group.trim().is_empty() && !names.is_empty(), |ui| {
                    ui.menu_button(tx!("Crear con…", "Create with…"), |ui| {
                        for n in &names {
                            if ui.button(n).clicked() {
                                crate::account::send(AccReq::SetGroup { name: self.f_group.trim().to_string(), members: vec![n.clone()] });
                                self.f_group.clear();
                                ui.close();
                            }
                        }
                    });
                });
            });
            // ---- amigos
            ui.add_space(6.0);
            ui.label(RichText::new(tx!("Tus amigos ({})", "Your friends ({})", info.friends.len())).strong());
            let mut friends = info.friends.clone();
            friends.sort_by_key(|f| !f.devices.iter().any(|d| d.online));
            for f in &friends {
                ui.horizontal_wrapped(|ui| {
                    let on = f.devices.iter().any(|d| d.online);
                    ui.label(if on { RichText::new("●").color(Color32::from_rgb(90, 200, 120)) } else { RichText::new("○").weak() });
                    ui.label(RichText::new(&f.name).strong());
                    for d in f.devices.iter().filter(|d| d.online) {
                        let v: serde_json::Value = serde_json::from_str(&d.status).unwrap_or_default();
                        let game = v["game"].as_str().unwrap_or("");
                        let players = v["players"].as_u64().unwrap_or(0);
                        let t = if !game.is_empty() {
                            tx!("{}: jugando a «{game}» ({players}/{})", "{}: playing «{game}» ({players}/{})", d.label, v["max"].as_u64().unwrap_or(0))
                        } else {
                            tx!("{}: conectado", "{}: online", d.label)
                        };
                        ui.label(RichText::new(t).small());
                    }
                    for d in f.devices.iter().filter(|d| !d.online && d.wake) {
                        if ui.small_button(tx!("⏻ Encender {}", "⏻ Turn on {}", d.label)).on_hover_text(tx!("Tu amigo te deja encender este PC aunque esté apagado", "Your friend lets you turn this PC on even when it's off")).clicked() {
                            crate::account::send(AccReq::Wake { device: d.id.clone(), delay_secs: 0 });
                        }
                    }
                    if ui.small_button(tx!("Quitar", "Remove")).clicked() {
                        crate::account::send(AccReq::FriendRemove { name: f.name.clone() });
                    }
                    if ui.small_button(tx!("Bloquear", "Block")).clicked() {
                        crate::account::send(AccReq::Block { name: f.name.clone() });
                    }
                });
            }
            if !info.blocked.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(tx!("Bloqueados", "Blocked")).strong());
                for b in &info.blocked {
                    ui.horizontal(|ui| {
                        ui.label(b);
                        if ui.small_button(tx!("Desbloquear", "Unblock")).clicked() {
                            crate::account::send(AccReq::Unblock { name: b.clone() });
                        }
                    });
                }
            }
        });
    }

    fn join_by_code(&mut self) {
        let code = self.f_code.trim().to_ascii_uppercase();
        let pw = std::mem::take(&mut self.f_code_pw);
        // ¿de qué PC es? (el servidor lo sabe) → datos para conectar (su clave, firmada)
        match crate::account::resolve_code(&code, Duration::from_secs(5)) {
            Some(join) => self.join_guest(join, crate::account::GuestVia::Code { code, password: pw }),
            None => crate::account::set_message(&tx!("Código incorrecto o caducado", "Wrong or expired code"), true),
        }
    }

    /// Ajustes de otro PC de mi usuario (se le mandan por el servidor; si está apagado, al encender).
    fn device_cfg_screen(&mut self, ui: &mut egui::Ui, device: &str) {
        let label = crate::account::info().and_then(|i| i.devices.iter().find(|d| d.id == device).map(|d| d.label.clone())).unwrap_or_else(|| device.to_string());
        if ui.button(tx!("← Volver", "← Back")).clicked() {
            self.screen = Screen::Friends;
            return;
        }
        ui.heading(tx!("Ajustes de «{label}»", "Settings of «{label}»"));
        ui.label(RichText::new(tx!("Solo se cambian los que toques. Si ese PC está apagado, se aplican al encenderse.", "Only what you touch changes. If that PC is off, they apply when it starts.")).weak());
        if self.dev_cfg.as_ref().is_none_or(|(d, _)| d != device) {
            self.dev_cfg = Some((device.to_string(), serde_json::json!({})));
        }
        let (_, v) = self.dev_cfg.as_mut().unwrap();
        let mut b = |ui: &mut egui::Ui, key: &str, text: String| {
            let mut on = v[key].as_bool().unwrap_or(false);
            let set = v.get(key).is_some();
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, text).changed() {
                    v[key] = serde_json::Value::Bool(on);
                }
                if set {
                    ui.label(RichText::new(tx!("(cambiará)", "(will change)")).small().color(Color32::from_rgb(230, 180, 80)));
                }
            });
        };
        b(ui, "room_guests_launch", tx!("Los que no son admin pueden abrir y cerrar juegos", "Non-admins can open and close games").to_string());
        b(ui, "room_others_invite", tx!("Los demás jugadores pueden invitar a sus amigos", "Other players can invite their friends").to_string());
        b(ui, "privacy_screen", tx!("Pantalla de privacidad mientras juegan", "Privacy screen while playing").to_string());
        b(ui, "mute_remote", tx!("Silenciar sus altavoces mientras juegan", "Mute its speakers while playing").to_string());
        ui.horizontal(|ui| {
            ui.label(tx!("Jugadores a la vez como máximo:", "Max players at once:"));
            let mut m = v["room_max"].as_u64().unwrap_or(4) as u32;
            if ui.add(egui::DragValue::new(&mut m).range(1..=8)).changed() {
                v["room_max"] = serde_json::json!(m);
            }
        });
        ui.horizontal(|ui| {
            ui.label(tx!("Para unirse a una partida:", "To join a game:"));
            let mut a = v["room_approval"].as_u64().unwrap_or(1) as u8;
            let mut ch = ui.radio_value(&mut a, 1, tx!("el admin", "the admin")).changed();
            ch |= ui.radio_value(&mut a, 2, tx!("el dueño", "the owner")).changed();
            ch |= ui.radio_value(&mut a, 0, tx!("directo", "direct")).changed();
            if ch {
                v["room_approval"] = serde_json::json!(a);
            }
        });
        let empty = v.as_object().is_none_or(|o| o.is_empty());
        if ui.add_enabled(!empty, egui::Button::new(tx!("Enviar a ese PC", "Send to that PC"))).clicked() {
            crate::account::send(puente_proto::AccReq::PushConfig { device: device.to_string(), json: v.to_string() });
            self.dev_cfg = None;
        }
        if let Some((m, err)) = crate::account::message() {
            ui.label(RichText::new(m).color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
        }
    }
}

// ---------------------------------------------------------------- cuenta (perfil), bloqueo y sensibilidad por PC

fn sens_file() -> Option<std::path::PathBuf> {
    Store::open().ok().map(|s| s.dir().join("sensibilidad.json"))
}

/// Sensibilidad del ratón guardada para uno de mis PCs.
fn pc_sensitivity(id: &str) -> f32 {
    let m: HashMap<String, f32> = sens_file().and_then(|p| std::fs::read(p).ok()).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    m.get(id).copied().unwrap_or(1.0)
}

fn set_pc_sensitivity(id: &str, k: f32) {
    let Some(p) = sens_file() else { return };
    let mut m: HashMap<String, f32> = std::fs::read(&p).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    m.insert(id.to_string(), k);
    let _ = std::fs::write(p, serde_json::to_vec(&m).unwrap_or_default());
}

impl App {
    /// Puente pide la contraseña de la cuenta antes de enseñar nada.
    fn lock_screen(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            ui.add_space(80.0);
            ui.vertical_centered(|ui| {
                ui.heading("Puente");
                let user = crate::account::my_account().map(|a| a.0).unwrap_or_default();
                ui.label(tx!("Contraseña de la cuenta «{user}»", "Password of the account «{user}»"));
                let r = ui.add(egui::TextEdit::singleline(&mut self.lock_pw).password(true).desired_width(220.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(tx!("Entrar", "Enter")).clicked() || enter) && !self.lock_pw.is_empty() && self.lock_wait.is_none() {
                    crate::account::check_password(&self.lock_pw);
                    self.lock_wait = Some(std::time::Instant::now());
                }
                if let Some(t) = self.lock_wait {
                    match crate::account::password_result() {
                        Some(true) => {
                            self.locked = false;
                            self.lock_pw.clear();
                            self.lock_wait = None;
                        }
                        Some(false) => {
                            self.lock_wait = None;
                            self.lock_pw.clear();
                        }
                        None if t.elapsed() > Duration::from_secs(10) => {
                            self.lock_wait = None;
                            crate::account::set_message(&tx!("Sin respuesta del servidor; inténtalo de nuevo", "No answer from the server; try again"), true);
                        }
                        None => {
                            ui.spinner();
                            ui.ctx().request_repaint_after(Duration::from_millis(200));
                        }
                    }
                }
                if let Some((m, err)) = crate::account::message() {
                    ui.label(RichText::new(m).color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
                }
            });
        });
    }

    /// Perfil: la cuenta, sus PCs, peticiones para vincular, código y contraseña.
    fn account_panel(&mut self, ui: &mut egui::Ui) {
        use puente_proto::AccReq;
        let Some(info) = crate::account::info() else { return };
        let Some(name) = info.name.clone() else {
            ui.label(RichText::new(tx!("Este PC aún no tiene cuenta: créala o vincúlalo en «Mis PCs».", "This PC has no account yet: create one or link it in «My PCs».")).weak());
            return;
        };
        egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
            ui.label(RichText::new(tx!("Cuenta: {name}", "Account: {name}")).size(18.0).strong());
            if !info.has_password {
                ui.label(RichText::new(tx!("⚠ Tu cuenta no tiene contraseña: ponle una aquí abajo.", "⚠ Your account has no password: set one below.")).color(Color32::from_rgb(230, 180, 80)));
            }
            if let Some((m, err)) = crate::account::message() {
                ui.label(RichText::new(m).small().color(if err { Color32::LIGHT_RED } else { Color32::from_rgb(90, 200, 120) }));
            }
            let me = crate::account::my_device_id().unwrap_or_default();
            ui.label(RichText::new(tx!("PCs a cargo de tu cuenta:", "PCs your account controls:")).strong());
            for d in &info.devices {
                ui.horizontal_wrapped(|ui| {
                    ui.label(if d.online { RichText::new("●").color(Color32::from_rgb(90, 200, 120)) } else { RichText::new("○").weak() });
                    if self.renaming.as_ref().is_some_and(|(id, _)| *id == d.id) {
                        let (_, text) = self.renaming.as_mut().unwrap();
                        let r = ui.add(egui::TextEdit::singleline(text).desired_width(160.0));
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (ui.small_button(tx!("Guardar", "Save")).clicked() || enter) && !text.trim().is_empty() {
                            crate::account::send(AccReq::Rename { device: d.id.clone(), label: text.trim().to_string() });
                            self.renaming = None;
                            self.pc_label_init = false;
                        }
                    } else {
                        ui.label(format!("{}{}", d.label, if d.id == me { tx!(" (este PC)", " (this PC)") } else { String::new() }));
                        if ui.small_button(tx!("Renombrar", "Rename")).on_hover_text(tx!("Cambiar el nombre de este PC", "Rename this PC")).clicked() {
                            self.renaming = Some((d.id.clone(), d.label.clone()));
                        }
                    }
                    if d.id != me && ui.small_button(tx!("Ajustes", "Settings")).on_hover_text(tx!("Se aplican aunque esté apagado (al encenderse)", "Applied even if it's off (when it starts)")).clicked() {
                        self.dev_cfg = None;
                        self.screen = Screen::DeviceCfg(d.id.clone());
                    }
                    if ui.small_button(tx!("Quitar de mi cuenta", "Remove from my account")).clicked() {
                        crate::account::send(AccReq::Unlink { device: d.id.clone() });
                    }
                });
            }
            for r in &info.link_requests {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tx!("«{}» pide pasar a tu cuenta", "«{}» asks to join your account", r.label)).strong());
                    if ui.button(tx!("Aceptar", "Accept")).clicked() {
                        crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: true });
                    }
                    if ui.button(tx!("Rechazar", "Reject")).clicked() {
                        crate::account::send(AccReq::LinkAnswer { device: r.id.clone(), ok: false });
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button(tx!("Código para vincular otro PC", "Code to link another PC")).clicked() {
                    crate::account::send(AccReq::LinkCode);
                }
                if let Some(c) = crate::account::link_code() {
                    ui.label(RichText::new(tx!("{c}  (en el otro PC: «Mis PCs» → «Vincular con código», 5 min)", "{c}  (on the other PC: «My PCs» → «Link with code», 5 min)")).strong().color(Color32::from_rgb(110, 170, 255)));
                }
            });
            ui.label(RichText::new(tx!("También puedes, en el otro PC, «Pedir vincular» con tu usuario y aceptarlo aquí.", "On the other PC you can also «Request link» with your username and accept it here.")).small().weak());
            ui.horizontal(|ui| {
                ui.label(tx!("Nueva contraseña:", "New password:"));
                ui.add(egui::TextEdit::singleline(&mut self.f_pw).password(true).desired_width(130.0));
                ui.add(egui::TextEdit::singleline(&mut self.f_pw2).password(true).hint_text(tx!("repítela", "repeat it")).desired_width(130.0));
                if ui.add_enabled(self.f_pw.chars().count() >= 4 && self.f_pw == self.f_pw2, egui::Button::new(tx!("Cambiar", "Change"))).clicked() {
                    crate::account::send(AccReq::ChangePassword { password: self.f_pw.clone() });
                    self.f_pw.clear();
                    self.f_pw2.clear();
                }
            });
        });
    }
}

impl App {
    /// Clic en un juego del otro PC: abrirlo, o proponer una votación si no puedo cambiar de juego.
    fn launch_or_vote(&mut self, g: &Game) {
        let room = self.shared.as_ref().and_then(|s| s.lock().unwrap().room.clone());
        let must_vote = room.as_ref().is_some_and(|r| r.members.len() > 1 && !r.i_am_admin() && !r.guests_launch);
        if must_vote {
            self.send(Cmd::Room(crate::room::RoomCmd::StartVote { vote: crate::room::VoteKind::Game { id: g.id.clone(), name: g.name.clone() } }));
        } else {
            self.send(Cmd::LaunchId(g.id.clone()));
        }
    }
}

/// Qué se vota, en el idioma de este PC.
fn vote_text(k: &crate::room::VoteKind) -> String {
    match k {
        crate::room::VoteKind::Game { name, .. } => tx!("cambiar a «{name}»", "switch to «{name}»"),
        crate::room::VoteKind::Kick { name, .. } => tx!("echar a {name}", "kick {name}"),
    }
}

fn monitor_file() -> Option<std::path::PathBuf> {
    Store::open().ok().map(|s| s.dir().join("pantalla.json"))
}

/// Monitor guardado para uno de mis PCs.
fn pc_monitor(id: &str) -> Option<u8> {
    let m: HashMap<String, u8> = monitor_file().and_then(|p| std::fs::read(p).ok()).and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    m.get(id).copied()
}

fn set_pc_monitor(id: &str, v: u8) {
    let Some(p) = monitor_file() else { return };
    let mut m: HashMap<String, u8> = std::fs::read(&p).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    m.insert(id.to_string(), v);
    let _ = std::fs::write(p, serde_json::to_vec(&m).unwrap_or_default());
}

impl App {
    /// Con el escritorio: qué pantalla del otro PC ver (si tiene varias).
    fn monitor_picker(&mut self, ui: &mut egui::Ui) {
        let Some(sh) = self.shared.clone() else { return };
        let (mons, desktop) = {
            let g = sh.lock().unwrap();
            (g.monitors.clone(), g.show_video)
        };
        if mons.len() < 2 || !desktop {
            return;
        }
        let cur = backend::view_monitor();
        let mut pick: Option<u8> = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(tx!("🖥 Pantalla:", "🖥 Screen:"));
            if ui.selectable_label(cur == crate::net::VIEW_DEFAULT, tx!("Automática", "Automatic")).on_hover_text(tx!("La del juego o la ventana activa", "The one with the game or the active window")).clicked() {
                pick = Some(crate::net::VIEW_DEFAULT);
            }
            for (i, m) in mons.iter().enumerate() {
                if ui.selectable_label(cur == i as u8, format!("{} ({m})", i + 1)).clicked() {
                    pick = Some(i as u8);
                }
            }
            if ui.selectable_label(cur == crate::net::VIEW_ALL, tx!("Todas", "All")).on_hover_text(tx!("Todas juntas en la misma imagen", "All together in one picture")).clicked() {
                pick = Some(crate::net::VIEW_ALL);
            }
        });
        if let Some(v) = pick {
            backend::set_view_monitor(v);
            if let Some(id) = &self.own_target {
                set_pc_monitor(id, v);
            }
        }
    }
}

impl App {
    /// Captura y clip (en el PC1): botones y el último resultado.
    fn capture_buttons(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tx!("📷 Captura", "📷 Screenshot")).on_hover_text(tx!("Ctrl+Mayús+P dentro del juego · se guarda en Imágenes\\Puente", "Ctrl+Shift+P in game · saved in Pictures\\Puente")).clicked() {
                backend::take_screenshot();
            }
            if ui.button(tx!("🎬 Guardar los últimos 30 s", "🎬 Save the last 30 s")).on_hover_text(tx!("Ctrl+Mayús+G dentro del juego · se guarda en Vídeos\\Puente", "Ctrl+Shift+G in game · saved in Videos\\Puente")).clicked() {
                backend::save_clip();
            }
            if let Some((m, ok)) = backend::capture_result() {
                ui.label(RichText::new(m).small().color(if ok { Color32::from_rgb(90, 200, 120) } else { Color32::LIGHT_RED }));
            }
        });
    }
}

/// Botón del admin para bloquear o desbloquear los mandos de los demás. Devuelve true al pulsarlo.
fn pads_lock_button(ui: &mut egui::Ui, locked: bool) -> bool {
    let (text, tip) = if locked {
        (tx!("🔓 Desbloquear los mandos de los demás", "🔓 Unlock the others' controllers"), tx!("Vuelven a poder jugar (Ctrl+Mayús+B)", "They can play again (Ctrl+Shift+B)"))
    } else {
        (
            tx!("🔒 Bloquear los mandos de los demás", "🔒 Lock the others' controllers"),
            tx!(
                "Para los menús del juego: sus mandos siguen conectados pero quietos, así no pierden su sitio de jugador (Ctrl+Mayús+B)",
                "For the game's menus: their controllers stay connected but still, so they keep their player slot (Ctrl+Shift+B)"
            ),
        )
    };
    let b = egui::Button::new(RichText::new(text).strong()).selected(locked);
    ui.add(b).on_hover_text(tip).clicked()
}

/// Editor de controles abierto.
struct CtlEdit {
    game: String,
    choice: crate::controls::Choice,
    info: Arc<Mutex<Option<Option<crate::controls::GameInfo>>>>,
    tab: u8,
    wait: Option<Wait>,
    mods: egui::Modifiers,
    saved: bool,
}

/// Qué tecla se espera en el editor de controles.
#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)]
enum Wait {
    Out(crate::controls::Out),
    KeyFrom,
    KeyTo(u16),
}

/// Nombre de la acción cuando el catálogo no la trae (sin hablar de botones de mando).
fn action_name(key: &str) -> String {
    let es = [
        ("A", "Aceptar / acción 1"), ("B", "Atrás / acción 2"), ("X", "Acción 3"), ("Y", "Acción 4"),
        ("LB", "Acción 5"), ("RB", "Acción 6"), ("LT", "Acción 7"), ("RT", "Acción 8"),
        ("Start", "Pausa / menú"), ("Back", "Mapa / ver"), ("LS", "Acción 9"), ("RS", "Acción 10"),
        ("LS↑", "Moverse ↑"), ("LS↓", "Moverse ↓"), ("LS←", "Moverse ←"), ("LS→", "Moverse →"),
        ("RS↑", "Cámara ↑"), ("RS↓", "Cámara ↓"), ("RS←", "Cámara ←"), ("RS→", "Cámara →"),
        ("D↑", "Menú ↑"), ("D↓", "Menú ↓"), ("D←", "Menú ←"), ("D→", "Menú →"),
    ];
    let en_name = |t: &str| t.replace("Aceptar / acción", "Accept / action").replace("Atrás / acción", "Back / action").replace("Acción", "Action").replace("Pausa / menú", "Pause / menu").replace("Mapa / ver", "Map / view").replace("Moverse", "Move").replace("Cámara", "Camera").replace("Menú", "Menu");
    let t = es.iter().find(|(k, _)| *k == key).map(|(_, v)| v.to_string()).unwrap_or_else(|| key.to_string());
    if en() { en_name(&t) } else { t }
}

/// Tecla de egui → scancode (posición física, como los manda el PC1).
fn egui_scancode(k: egui::Key) -> Option<u16> {
    use egui::Key::*;
    Some(match k {
        Escape => 0x01, Num1 => 0x02, Num2 => 0x03, Num3 => 0x04, Num4 => 0x05, Num5 => 0x06, Num6 => 0x07, Num7 => 0x08, Num8 => 0x09, Num9 => 0x0A, Num0 => 0x0B,
        Minus => 0x35, Backspace => 0x0E, Tab => 0x0F,
        Q => 0x10, W => 0x11, E => 0x12, R => 0x13, T => 0x14, Y => 0x15, U => 0x16, I => 0x17, O => 0x18, P => 0x19,
        Enter => 0x1C, A => 0x1E, S => 0x1F, D => 0x20, F => 0x21, G => 0x22, H => 0x23, J => 0x24, K => 0x25, L => 0x26,
        Z => 0x2C, X => 0x2D, C => 0x2E, V => 0x2F, B => 0x30, N => 0x31, M => 0x32, Comma => 0x33, Period => 0x34,
        Space => 0x39, F1 => 0x3B, F2 => 0x3C, F3 => 0x3D, F4 => 0x3E, F5 => 0x3F, F6 => 0x40, F7 => 0x41, F8 => 0x42, F9 => 0x43, F10 => 0x44, F11 => 0x57, F12 => 0x58,
        ArrowUp => 0x148, ArrowDown => 0x150, ArrowLeft => 0x14B, ArrowRight => 0x14D, Home => 0x147, End => 0x14F, PageUp => 0x149, PageDown => 0x151, Insert => 0x152, Delete => 0x153,
        _ => return None,
    })
}
