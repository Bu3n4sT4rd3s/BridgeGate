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
    time::{Duration, Instant},
};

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

#[derive(Clone, PartialEq, Debug)]
enum Screen {
    /// P-00 · Menú de inicio.
    Menu,
    /// P-10 · Mis juegos.
    Home,
    /// P-50 · Mi perfil.
    Profile,
    /// P-20 · Jugar en otro PC.
    Hosts,
    /// P-90 · Sesión en otro PC (juegos del otro PC).
    Remote,
    /// P-30 · Compartir este PC.
    Clients,
    /// Accesos de una persona (provisional hasta R2).
    /// P-40 · Amigos.
    Friends,
    /// P-11 · Ficha de un juego de este PC (por su ID).
    GameCfg(String),
    /// P-21 · Ficha de uno de mis PCs (por su ID).
    PcCfg(String),
    /// P-22 · Añadir un PC a mi cuenta.
    AddPc,
    /// P-70 · Ajustes (sección).
    Settings(u8),
    /// P-32 · Accesos (niveles).
    Access,
    /// P-33 · Excepciones de una persona (usuario).
    Person(String),
    /// P-51 · Perfil de otra persona (usuario).
    UserProfile(String),
}

/// Desde cuándo se avisa del autoapagado (para la cuenta atrás del diálogo).
static APAGADO_SINCE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

mod accesos;
mod avisos;
mod overlay;
pub mod p5;
mod pantallas;
mod perfil;
mod perfil_p5;
mod ajustes_p5;
mod sala_p5;
mod salon_p5;
mod primera_p5;
mod prueba;
mod prueba_total;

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
    /// Compartir este PC: cambiar (desde el menú de la bandeja).
    pub toggle_share: AtomicBool,
}

struct App {
    screen: Screen,
    /// Muestra del rediseño (fase 1, Ctrl+Mayús+D).
    p5demo: Option<Box<p5::demo::Demo>>,
    /// Inicio del rediseño (P-00) y el barrido entre pantallas (con la pantalla a la que se va).
    p5_inicio: Option<Box<p5::inicio::Inicio>>,
    p5_bib: Option<Box<p5::biblioteca::Biblioteca>>,
    p5_juego: Option<Box<p5::juego::Juego>>,
    p5_con: Option<Box<p5::conectar::Conectar>>,
    /// ZX · «¿cómo quieres jugar?» al conectar con un PC.
    p5_modo: Option<p5::modo::Modo>,
    /// ZY · horario y límite por día.
    p5_horario: Option<p5::horario::Horario>,
    /// ZZ · ventana de controles (estado de la vista).
    p5_ctl: Option<p5::controles::Controles>,
    /// ZZ · ventana de recorte de la foto (estado de la vista).
    p5_crop: Option<p5::recorte::Recorte>,
    /// ZZ2 · ventana del marco del perfil.
    p5_marco: Option<p5::marco::Marco>,
    /// Elegir un juego favorito del perfil (rejilla de carátulas).
    p5_fav: Option<p5::favorito::Favorito>,
    /// Puestos del ranking que se están viendo (se guardan al salir, para las flechas ▲▼).
    p5_rank_now: Option<(String, std::collections::HashMap<String, u64>)>,
    /// Al conectar con otro PC desde «ajustes del juego»: abrir este juego en cuanto llegue la lista.
    p5_launch_after: Option<String>,
    /// Última lista de juegos de otro PC guardada: (PC, cuántos).
    p5_pcg_saved: Option<(String, usize)>,
    /// Conectado en modo «jugar solo»: sala cerrada y directo a los juegos (hecho = ya aplicado).
    p5_solo: Option<bool>,
    p5_pc: Option<Box<p5::pc::PcScreen>>,
    p5_anadir: Option<Box<p5::anadir::Anadir>>,
    p5_comp: Option<Box<p5::compartir::Compartir>>,
    p5_acc: Option<Box<p5::accesos::Accesos>>,
    p5_acc_games: Option<usize>,
    p5_amigos: Option<Box<p5::amigos::Amigos>>,
    p5_perfil: Option<Box<p5::perfil::Perfil>>,
    /// Datos de mi perfil ya calculados (cuándo, favoritos elegidos, datos).
    p5_own_cache: Option<Box<(std::time::Instant, [String; 3], perfil_p5::OwnCache)>>,
    /// Lista de la Biblioteca ya calculada (sin carátulas: esas se resuelven en cada fotograma).
    p5_bib_cache: Option<Box<pantallas::BibCache>>,
    p5_atlas: Option<p5::medalla::Atlas>,
    /// Clips de la sesión terminada (contados una vez).
    p5_end_clips: Option<u32>,
    p5_psub: u8,
    /// Medalla que elegir al abrir Medallas desde un perfil.
    p5_medal_focus: Option<String>,
    p5_medallas: Option<Box<p5::medallas::Medallas>>,
    p5_ranking: Option<Box<p5::ranking::Ranking>>,
    /// Panel de colores abierto (Ajustes › General).
    p5_tema_sel: Option<p5::tema::Selector>,
    /// Qué se ve detrás del panel de colores, la sala de muestra y desde cuándo salen los avisos de muestra.
    p5_tema_vista: usize,
    p5_tema_sala: Option<Box<p5::sala::Sala>>,
    p5_tema_t: Option<std::time::Instant>,
    /// Perfil ajeno abierto desde el ranking: Esc vuelve allí.
    profile_from_rank: Option<String>,
    p5_tareas: Option<Box<p5::tareas::Tareas>>,
    p5_plat: Option<Box<p5::plataformas::Plataformas>>,
    p5_notices_req: bool,
    p5_ajustes: Option<Box<p5::ajustes::Ajustes>>,
    p5_tickets_open: bool,
    p5_avisos: bool,
    p5_dlg: p5::dialogos::State,
    p5_shutdown_hidden: bool,
    p5_sala: Option<Box<p5::sala::Sala>>,
    /// ZW · sala sin juego (la nueva interfaz de sala).
    p5_salon: Option<Box<p5::salon::Salon>>,
    p5_salon_game: Option<String>,
    p5_salon_since: Option<std::time::Instant>,
    p5_salon_end: bool,
    p5_salon_code: Option<(String, String, u64)>,
    /// Compartir: duración (0 hasta que lo cierre, 1 una hora, 2 solo esta partida), hasta cuándo
    /// (1 hora) y si ya ha habido partida (solo esta partida).
    share_mode: u8,
    share_until: Option<std::time::Instant>,
    /// Sesión que se está cerrando para empezar otra.
    leaving: Option<Shared>,
    share_played: bool,
    /// (muestra) la sala de mentira se ha terminado.
    p5_salon_closed: bool,
    p5_sala_disc: bool,
    p5_primera: Option<Box<p5::primera::Primera>>,
    p5_cuentas: Option<Box<p5::cuentas::Cuentas>>,
    /// Se ha pasado por la bienvenida en esta ejecución (tras crear la cuenta: tus cuentas).
    p5_onboarding: bool,
    p5_tickets_admin: bool,
    p5_persona: Option<Box<p5::persona::Persona>>,
    p5_sala_form: Option<Box<p5::form::Form>>,
    /// Se ha salido de la sala a la app (pestaña BRIDGE;GATE › VOLVER): Some(sesión local).
    p5_ov_local: Option<bool>,
    p5_intro: Option<Box<p5::intro::Intro>>,
    /// Toca la intro en cuanto acaben la bienvenida y «tus cuentas».
    p5_intro_pending: bool,
    p5_muestra_hecha: bool,
    p5_muestra_ir: bool,
    p5_sala_invite: bool,
    /// sesión en curso: (inicio, inicio Unix, PC, con quién, última línea de estadísticas)
    p5_sess: Option<(std::time::Instant, u64, String, Vec<String>, String)>,
    p5_end: Option<sala_p5::SessionEnd>,
    /// La sesión que sigo la ha terminado el otro PC (también hay resumen).
    p5_sess_host_end: bool,
    /// Sesión en este PC (soy el anfitrión): (inicio, inicio unix, con quién, juegos y a los cuántos s).
    p5_local: Option<(std::time::Instant, u64, Vec<String>, Vec<(String, u64)>)>,
    p5_end_scr: Option<Box<p5::sesion::Sesion>>,
    p5_avisos_scr: Option<Box<p5::avisos::Avisos>>,
    p5_tickets: Option<Box<p5::tickets::Tickets>>,
    /// Ver la ficha de PC con el aspecto antiguo (sus ajustes a distancia aún no tienen versión nueva).
    p5_sweep: Option<(p5::Anim, bool)>,
    p5_pending: Option<Screen>,
    p5_prev: Screen,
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
    cover_req: Option<Arc<CoverPool>>,
    textures: HashMap<String, Option<egui::TextureHandle>>,
    search: String,
    conn: Conn,
    shared: Option<Shared>,
    cmd_tx: Option<mpsc::Sender<Cmd>>,
    remote_tex: HashMap<String, Option<egui::TextureHandle>>,
    /// Carátulas por nombre que no se encontraron (cuándo: se reintentan pasados unos minutos).
    cover_miss: HashMap<String, Instant>,
    /// Carátulas quitadas: se sueltan unos fotogramas después (si se soltaban en el mismo fotograma en que
    /// aún se pintaban, egui avisaba «Failed to find texture»).
    remote_tex_old: Vec<(u32, HashMap<String, Option<egui::TextureHandle>>)>,
    msg: String,
    host: Option<backend::Host>,
    host_err: Option<String>,
    host_rx: Option<mpsc::Receiver<Result<backend::Host, String>>>,
    approval: Approval,
    tray: Arc<TrayFlags>,
    tray_started: bool,
    autostart: Option<bool>,
    /// PIN de Windows que se está escribiendo (desbloqueo automático).
    pin_input: String,
    connected_to: Option<String>,
    applied_theme: Option<String>,
    power_confirm: Option<u8>,
    sort_by: u8,
    /// Menú de Puente abierto encima del juego (Ctrl+Mayús+O).
    overlay: bool,
    overlay_since: std::time::Instant,
    overlay_rect: Option<(i32, i32, i32, i32)>,
    /// Frames que faltan para enseñar la ventana (se dibuja antes oculta).
    show_soon: u8,
    /// Fundido del overlay: (inicio, opacidad de partida, de llegada, duración en ms).
    ov_fade: Option<(std::time::Instant, f32, f32, f32)>,
    /// Opacidad actual de la capa del overlay (0-1).
    ov_alpha: f32,
    /// La capa (opacidad por Win32) funciona en este PC.
    ov_layer_ok: bool,
    /// Veces que se ha registrado una recolocación del overlay.
    ov_fix_log: u8,
    /// Fotogramas seguidos que egui lleva dibujando ya con el tamaño bueno del overlay.
    ov_size_ok: u8,
    /// Fotogramas esperados al abrir: (foto del juego, sitio de la ventana, tamaño de egui, asentar).
    ov_waits: (u16, u16, u16, u16),
    /// Atajos globales puestos porque este PC hace de anfitrión con un juego abierto.
    host_hotkeys: bool,
    /// Modo de prueba del overlay (puente --prueba-overlay).
    prueba: Option<prueba::PruebaOv>,
    ptotal: Option<prueba_total::PruebaTotal>,
    /// La ventana del overlay existe (se crea al abrirlo la primera vez y ya no se quita).
    ov_alive: bool,
    /// Ya se sabe cuál es la ventana nativa del overlay.
    ov_hwnd: bool,
    /// Dónde se creó la ventana del overlay (su descripción no cambia nunca).
    ov_init_rect: Option<(i32, i32, i32, i32)>,
    /// Foto del juego al abrir el overlay local (fondo si el juego se minimiza).
    ov_snap: Option<egui::ColorImage>,
    /// El juego (local) se ha minimizado con el overlay abierto, y cuándo se miró.
    ov_game_min: bool,
    ov_min_at: Option<std::time::Instant>,
    /// Frames que faltan para hacer visible la capa la primera vez.
    ov_reveal: u8,
    /// Desde que se abrió el overlay se ha soltado la O (para que Ctrl+Mayús+O lo cierre).
    ov_o_released: bool,
    /// Último Ctrl+Mayús+O de la sesión local atendido.
    ov_toggle_at: Option<std::time::Instant>,
    /// El aviso de la cuenta atrás ya se ha enseñado (para traer Puente delante solo una vez).
    toast_shown: bool,
    /// Este overlay ha visto un juego abierto (para pasar a ventana normal solo si luego se cierra).
    ov_saw_game: bool,
    /// Editor para recortar la foto o el fondo del perfil.
    crop: Option<perfil::CropEdit>,
    crop_seq: u32,
    /// Había sesión en este PC en el frame anterior.
    was_local: bool,
    /// Overlay de la sesión en este PC: reintentos de coger el foco (y cuándo fue el último).
    ov_focus: (u8, Option<std::time::Instant>),
    /// Cuándo empezó a conectar (para el contador con «Cancelar»).
    connect_started: Option<std::time::Instant>,
    /// Mi foto si es un GIF (para animarla).
    avatar_gif: Option<Arc<Vec<u8>>>,
    /// Fondo del overlay: lo último que se ha visto del juego (por si la transparencia falla).
    backdrop: Option<(egui::TextureHandle, std::time::Instant)>,
    backdrop_at: Option<std::time::Instant>,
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
    /// Relevo del vigía (Puente se está abriendo en el otro PC): reintentar hasta esta hora.
    handover_until: Option<std::time::Instant>,
    /// Juego en curso y desde cuándo (para el tiempo de la partida).
    play_started: Option<(String, std::time::Instant)>,
    /// Partida en otro PC en curso (para «Mis partidas»).
    remote_rec: Option<profile::PlayRec>,
    /// El rato con un juego abierto de `remote_rec`.
    remote_clock: profile::PlayClock,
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
    reconnects: u32,
    wake_res: Arc<Mutex<Option<Result<(), String>>>>,
    /// Encendiendo uno de mis PCs para conectarme en cuanto aparezca: (id, desde).
    waking: Option<(String, std::time::Instant)>,
    /// «Probar encendido» pulsado una vez (pide confirmación).
    wake_test_armed: bool,
    /// Mis juegos: 0 todos · 1 favoritos · 2 ocultos.
    game_filter: u8,
    /// Las excepciones de una persona se abrieron desde su perfil (volver ahí).
    person_from_profile: bool,
    /// Resultado de «Comprobar que todo va bien».
    diag_out: Arc<Mutex<Option<String>>>,
    /// Lobby: expulsar / bloquear pendiente de confirmar.
    /// Pestaña del overlay: 0 partida · 1 juegos · 2 imagen y sonido · 3 PC · 4 Puente.
    ov_tab: u8,
    /// Avisos de Windows ya enseñados (por clave).
    toasted: std::collections::HashSet<String>,
    /// «Puente se ha actualizado» (en el centro de avisos hasta que se cierre).
    update_notice: Option<String>,
    /// Ajustes › Atajos: acción cuya combinación se está esperando.
    sc_wait: Option<&'static str>,
    /// Mi perfil público: cuándo se publicó y si hay que volver a mandarlo (con imágenes).
    profile_pub: Option<std::time::Instant>,
    profile_dirty: bool,
    /// Perfil comparado con el del servidor (mis otros PCs) al menos una vez.
    profile_synced: bool,
    profile_check: Option<std::time::Instant>,
    profile_wait: Option<std::time::Instant>,
    /// Sube al cambiar el fondo del perfil (para refrescar su textura).
    banner_rev: u32,
    /// Colores de las fotos de perfil (marco degradado).
    palettes: HashMap<String, Vec<[u8; 3]>>,
    /// GIF animados del perfil: imágenes y su duración (ms).
    anims: HashMap<String, Vec<(egui::TextureHandle, u32)>>,
    /// GIF que se están decodificando en otro hilo (clave → imágenes cuando estén).
    anim_jobs: HashMap<String, Arc<Mutex<Option<Vec<(image::RgbaImage, u32)>>>>>,
    /// Tickets: categoría, texto, adjuntar diagnóstico, enviando, respuestas a medias.
    t_subject: String,
    t_text: String,
    t_diag: bool,
    t_sending: Arc<AtomicBool>,
    t_reply: HashMap<String, String>,
    /// «El soporte ha respondido» (aviso) y cuándo se miró por última vez.
    ticket_notice: Option<String>,
    /// Avisos ya vistos al entrar en «Mi perfil» (no cuentan en el puntito rojo).
    notices_seen: std::collections::HashSet<String>,
    t_admin_closed: bool,
    tickets_at: Option<std::time::Instant>,
}

/// La interfaz (para despertarla desde otros hilos aunque la ventana esté oculta).
static UI_CTX: std::sync::OnceLock<egui::Context> = std::sync::OnceLock::new();

/// Despierta la ventana (p. ej. al acabar una sesión: tiene que volver a enseñarse).
/// La ventana del overlay (egui la reconoce por este id; Win32, por el título).
const OVERLAY_TITLE: &str = "Bridge;Gate · overlay";
fn overlay_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("puente_overlay")
}

pub fn wake_ui() {
    if let Some(c) = UI_CTX.get() {
        c.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        c.request_repaint();
    }
}

/// Sin cuenta todavía (y el servidor ya ha contestado): bienvenida.
/// ¿Se pueden abrir diálogos de archivo de Windows? (en la prueba total no: bloquean la ventana)
pub(crate) fn dialogos_ok() -> bool {
    std::env::var_os("PUENTE_PRUEBA_TOTAL").is_none()
}

fn primera_due() -> bool {
    std::env::var_os("PUENTE_P5_PRIMERA").is_some() || crate::account::info().is_some_and(|i| i.name.is_none())
}

/// Diálogos con el estilo nuevo (con cuenta, o forzado para las pruebas).
/// Icono de la ventana: el logo de Bridge;Gate.
fn app_icon() -> Arc<egui::IconData> {
    Arc::new(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icono.png")).unwrap_or_default())
}

/// Muestras (PUENTE_P5_*): con PUENTE_P5_ESPERA=<s> no salen hasta pasados esos segundos (para grabarlas).
pub(crate) fn muestra_lista() -> bool {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t0 = *T0.get_or_init(std::time::Instant::now);
    std::env::var("PUENTE_P5_ESPERA").ok().and_then(|v| v.parse::<f32>().ok()).is_none_or(|w| t0.elapsed().as_secs_f32() >= w)
}

/// (muestra) la ventana de controles se abre una sola vez.
static MUESTRA_CTL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Ya se sabe la cuenta de este PC? (las pantallas necesitan una; las pruebas la fuerzan)
fn p5_style() -> bool {
    crate::account::has_name() || std::env::var_os("PUENTE_P5_FORZAR").is_some()
}

/// Espera la cuenta atrás de antes de conectar (Ajustes › Jugar en otro PC). true = conectar.
/// Espera (10 s como mucho) a que la sesión anterior se cierre del todo.
fn wait_closed(old: Option<Shared>) {
    let Some(old) = old else { return };
    let t = std::time::Instant::now();
    while old.lock().unwrap().running && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn countdown(sh: &Shared) -> bool {
    let p = profile::profile_cached();
    let secs = p.connect_countdown as u64;
    tracing::info!("cuenta atrás antes de conectar: {secs} s (al acabar: {})", if p.countdown_connect { "conectar" } else { "cancelar" });
    let t0 = std::time::Instant::now();
    loop {
        {
            let mut g = sh.lock().unwrap();
            if g.quit {
                return false;
            }
            if g.go_now || secs == 0 {
                return true;
            }
            if t0.elapsed() >= Duration::from_secs(secs) {
                if p.countdown_connect {
                    return true;
                }
                // (se acabó el tiempo sin aceptar y está puesto «cancelar»)
                g.quit = true;
                drop(g);
                crate::account::set_message(&tx!("No has aceptado a tiempo: conexión cancelada", "You didn't accept in time: connection cancelled"), false);
                wake_ui();
                return false;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn load_tex(ctx: &egui::Context, key: &str, data: &[u8], w: u32, h: u32) -> Option<egui::TextureHandle> {
    let img = image::load_from_memory(data).ok()?.thumbnail(w, h).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), p5::TEX))
}

fn pick_image() -> Option<Vec<u8>> {
    let f = crate::ui::dialogos_ok().then(rfd::FileDialog::new).and_then(|d| d.add_filter("Imágenes", &["png", "jpg", "jpeg", "gif"]).pick_file())?;
    std::fs::read(f).ok()
}

impl App {
    fn new(ctx: &egui::Context, tray: Arc<TrayFlags>) -> Self {
        let _ = UI_CTX.set(ctx.clone());
        let store = Store::open().ok();
        let mut a = Self {
            screen: Screen::Menu,
            p5_inicio: None,
            p5_bib: None,
            p5_juego: None,
            p5_con: None,
            p5_modo: None,
            p5_horario: None,
            p5_ctl: None,
            p5_crop: None,
            p5_marco: None,
            p5_fav: None,
            p5_rank_now: None,
            p5_launch_after: None,
            p5_pcg_saved: None,
            p5_solo: None,
            p5_pc: None,
            p5_anadir: None,
            p5_comp: None,
            p5_acc: None,
            p5_acc_games: None,
            p5_amigos: None,
            p5_perfil: None,
            p5_own_cache: None,
            p5_bib_cache: None,
            p5_atlas: None,
            p5_end_clips: None,
            p5_psub: 0,
            p5_medal_focus: None,
            p5_medallas: None,
            p5_ranking: None,
            p5_tema_sel: None,
            p5_tema_vista: 0,
            p5_tema_sala: None,
            p5_tema_t: None,
            profile_from_rank: None,
            p5_tareas: None,
            p5_plat: None,
            p5_notices_req: false,
            p5_ajustes: None,
            p5_tickets_open: false,
            p5_avisos: false,
            p5_dlg: Default::default(),
            p5_shutdown_hidden: false,
            p5_sala: None,
            p5_salon: None,
            p5_salon_game: None,
            p5_salon_since: None,
            p5_salon_end: false,
            p5_salon_code: None,
            share_mode: 0,
            share_until: None,
            leaving: None,
            share_played: false,
            p5_salon_closed: false,
            p5_sala_disc: false,
            p5_primera: None,
            p5_cuentas: None,
            p5_onboarding: false,
            p5_tickets_admin: false,
            p5_persona: None,
            p5_sala_form: None,
            p5_ov_local: None,
            p5_intro: None,
            p5_intro_pending: std::env::var_os("PUENTE_P5_INTRO").is_some(),
            p5_muestra_hecha: false,
            p5_muestra_ir: false,
            p5_sala_invite: false,
            p5_sess: None,
            p5_end: None,
            p5_sess_host_end: false,
            p5_local: None,
            p5_end_scr: None,
            p5_avisos_scr: None,
            p5_tickets: None,
            p5_sweep: None,
            p5_pending: None,
            p5_prev: Screen::Menu,
            p5demo: std::env::var_os("PUENTE_P5_DEMO").map(|_| Box::new(p5::demo::Demo::new(ctx))),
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
            conn: Conn::Idle,
            shared: None,
            cmd_tx: None,
            remote_tex: HashMap::new(),
            cover_miss: HashMap::new(),
            remote_tex_old: Vec::new(),
            msg: String::new(),
            host: None,
            host_err: None,
            host_rx: None,
            approval: Arc::new(Mutex::new(None)),
            tray,
            tray_started: false,
            autostart: None,
            pin_input: String::new(),
            connected_to: None,
            applied_theme: None,
            power_confirm: None,
            sort_by: 0,
            overlay: false,
            overlay_since: std::time::Instant::now(),
            overlay_rect: None,
            show_soon: 0,
            ov_fade: None,
            ov_alpha: 1.0,
            ov_layer_ok: false,
            ov_fix_log: 0,
            ov_size_ok: 0,
            ov_waits: (0, 0, 0, 0),
            host_hotkeys: false,
            prueba: prueba::from_env(),
            ptotal: prueba_total::from_env(),
            ov_alive: false,
            ov_hwnd: false,
            ov_init_rect: None,
            ov_snap: None,
            ov_game_min: false,
            ov_min_at: None,
            ov_reveal: 0,
            ov_o_released: false,
            ov_toggle_at: None,
            toast_shown: false,
            ov_saw_game: false,
            crop: None,
            crop_seq: 0,
            was_local: false,
            ov_focus: (0, None),
            connect_started: None,
            avatar_gif: None,
            backdrop: None,
            backdrop_at: None,
            overlay_local: false,
            ctl: None,
            last_host: None,
            user_quit: false,
            session_pw: String::new(),
            reconnect_at: None,
            reconnecting: false,
            play_started: None,
            remote_rec: None,
            remote_clock: Default::default(),
            reconnects: 0,
            handover_until: None,
            wake_res: Arc::new(Mutex::new(None)),
            waking: None,
            wake_test_armed: false,
            game_filter: 0,
            person_from_profile: false,
            diag_out: Default::default(),
            ov_tab: 0,
            toasted: Default::default(),
            update_notice: None,
            sc_wait: None,
            profile_pub: None,
            profile_dirty: true,
            profile_synced: false,
            profile_check: None,
            profile_wait: None,
            banner_rev: 0,
            palettes: HashMap::new(),
            anims: HashMap::new(),
            anim_jobs: HashMap::new(),
            t_subject: String::new(),
            t_text: String::new(),
            t_diag: true,
            t_sending: Default::default(),
            t_reply: HashMap::new(),
            ticket_notice: None,
            notices_seen: Default::default(),
            t_admin_closed: false,
            tickets_at: None,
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
            locked: (profile::profile().lock_on_open && !capture_mode()) || std::env::var_os("PUENTE_P5_BLOQUEO").is_some(),
            lock_pw: String::new(),
            lock_wait: None,
            invite_spec: false,
            chat_input: String::new(),
            f_group: String::new(),
            renaming: None,
            pc_label_init: false,
        };
        a.start_cover_worker(ctx.clone());
        a.reload_local();
        // (la prueba automática del overlay no se registra en el servidor ni comparte este PC)
        if !capture_mode() && a.prueba.is_none() {
            a.start_sharing(ctx.clone());
        }
        a
    }

    /// Hilos que buscan carátulas de los juegos de este PC (pueden tardar: tienda de Steam).
    fn start_cover_worker(&mut self, ctx: egui::Context) {
        self.cover_req = Some(CoverPool::start("caratulas-ui", 3, self.local_covers.clone(), ctx, backend::local_cover));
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
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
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

    /// Abre o cierra el overlay. Es una ventana propia (un «viewport» de egui aparte), creada una sola
    /// vez, sin bordes y siempre encima; la ventana de Puente no se toca nunca (antes era ella la que
    /// se transformaba en overlay —sin bordes, a otro tamaño, encima— y de ahí venían la pantalla
    /// duplicada, las ventanas que salían al abrirlo y el negro al cerrarlo).
    /// Abrir: invisible (opacidad 0) → colocada → enseñada → unos fotogramas ya dibujados con su
    /// tamaño → opacidad 100 % con la foto del juego encima, que se funde. Cerrar: opacidad 0 y oculta.
    fn set_overlay(&mut self, ctx: &egui::Context, on: bool) {
        if on == self.overlay {
            return;
        }
        if on {
            crate::xp::funcion("overlay");
            // (encima del vídeo: justo su zona de imagen; en la sesión local: la zona de dentro del juego)
            let rect = if self.overlay_local { backend::local_overlay_rect() } else { backend::video_window_rect().and(backend::video_client_rect()) };
            let Some((x, y, w, h)) = rect else {
                tracing::info!("overlay: no se ve la ventana del {} (minimizada u oculta): se abre Puente normal", if self.overlay_local { "juego" } else { "vídeo" });
                self.overlay_local = false;
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                self.screen = Screen::Remote;
                return;
            };
            self.overlay = true;
            self.overlay_since = std::time::Instant::now();
            self.overlay_rect = Some((x, y, w, h));
            self.ov_focus = (0, None);
            self.ov_saw_game = false;
            self.ov_o_released = false;
            // (hasta que empiece el fundido, la foto del juego tapa todo)
            self.ov_alpha = 0.0;
            self.ov_fade = None;
            self.ov_reveal = 3;
            self.ov_size_ok = 0;
            self.ov_waits = (0, 0, 0, 0);
            self.ov_layer_ok = false;
            self.backdrop = None;
            if self.overlay_local {
                // (juego a pantalla completa: sin quitarle el foco, o se minimiza; en ventana, como siempre)
                let nofocus = backend::local_game_fullscreen();
                backend::overlay_nofocus(nofocus);
                if nofocus {
                    tracing::info!("overlay: el juego está a pantalla completa: se abre encima sin quitarle el foco");
                }
                // (el juego está en este PC: una foto de la pantalla antes de taparla)
                let snap = backend::screen_snapshot((x, y, w, h));
                match &snap {
                    Some((_, _, px)) => {
                        let n = (px.len() / 4).max(1) as u64;
                        let luma: u64 = px.chunks_exact(4).map(|p| (p[0] as u64 * 3 + p[1] as u64 * 6 + p[2] as u64) / 10).sum::<u64>() / n;
                        tracing::info!("overlay: foto de fondo {}x{}, brillo medio {luma}/255", w, h);
                    }
                    None => tracing::info!("overlay: sin foto de fondo (no se pudo o salió negra)"),
                }
                self.ov_snap = None;
                self.ov_game_min = false;
                self.ov_min_at = None;
                if let Some((w, h, rgba)) = snap {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                    self.ov_snap = Some(img.clone());
                    self.backdrop = Some((ctx.load_texture("ov_backdrop", img, egui::TextureOptions::LINEAR), std::time::Instant::now()));
                }
            } else {
                backend::request_backdrop();
            }
            if self.ov_hwnd {
                // ya existe: invisible, en su sitio y enseñada (sin activarla todavía)
                backend::layer_set(0, false);
                backend::place_window((x, y, w, h));
                backend::overlay_window_show(true);
            } else {
                // la primera vez se crea (oculta) en el siguiente fotograma: ver overlay_viewport
                self.ov_alive = true;
                self.ov_init_rect = Some((x, y, w, h));
            }
            if profile::diag_captures(&self.prof) {
                backend::diag_record((x, y, w, h), "abrir");
            }
            tracing::info!("overlay abierto ({}{}) en {:?}", if self.overlay_local { "sesión en este PC" } else { "encima del vídeo" }, if self.ov_hwnd { "" } else { ", ventana nueva" }, (x, y, w, h));
        } else {
            tracing::info!("overlay cerrado");
            self.ov_fade = None;
            self.overlay = false;
            self.overlay_rect = None;
            self.ov_reveal = 0;
            backend::overlay_live_stop();
            // (primero el foco al juego o al vídeo y luego se oculta: si se oculta teniendo el foco,
            // Windows se lo da a la ventana de Puente, que salía delante del juego un instante —un
            // fotograma gris o negro—)
            let local = std::mem::take(&mut self.overlay_local);
            backend::overlay_nofocus(false);
            if local {
                backend::focus_local_game();
            } else {
                backend::focus_video_now();
            }
            self.ov_hide_window();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(30));
                if local {
                    backend::focus_local_game();
                } else {
                    backend::focus_video();
                }
            });
        }
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }

    /// La ventana del overlay: invisible, el ratón la atraviesa y oculta.
    fn ov_hide_window(&mut self) {
        if self.ov_hwnd {
            backend::layer_set(0, true);
            backend::overlay_window_show(false);
        }
    }

    /// Cada fotograma de Puente (mientras exista la ventana del overlay): la ventana del overlay y,
    /// si está abierto, su contenido.
    fn overlay_viewport(&mut self, ctx: &egui::Context) {
        let (x, y, w, h) = self.ov_init_rect.unwrap_or((0, 0, 1280, 720));
        let ppp = ctx.pixels_per_point();
        // (siempre la misma descripción: si cambiara, egui le mandaría órdenes o la recrearía; dónde va y
        // si se ve se hace aparte, con Win32)
        let builder = egui::ViewportBuilder::default()
            .with_title(OVERLAY_TITLE)
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_transparent(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_visible(false)
            .with_active(false)
            .with_position(Pos2::new(x as f32 / ppp, y as f32 / ppp))
            .with_inner_size(Vec2::new(w as f32 / ppp, h as f32 / ppp));
        ctx.show_viewport_immediate(overlay_id(), builder, |ui, _class| {
            let ctx = ui.ctx().clone();
            if !self.ov_hwnd {
                match backend::find_overlay_window(OVERLAY_TITLE) {
                    Some(h) => {
                        backend::set_our_hwnd(h);
                        self.ov_hwnd = true;
                        backend::overlay_nofocus(backend::overlay_nofocus_on());
                        tracing::info!("overlay: ventana propia creada");
                        backend::layer_set(0, !self.overlay);
                        if let Some(r) = self.overlay_rect.filter(|_| self.overlay) {
                            backend::place_window(r);
                            backend::overlay_window_show(true);
                        }
                    }
                    None => {
                        ctx.request_repaint();
                        return;
                    }
                }
            }
            if !self.overlay {
                return;
            }
            // (sin el foco: las teclas las recoge el gancho de teclado y llegan aquí)
            if self.overlay_local {
                let keys = backend::overlay_nofocus_keys();
                if !keys.is_empty() {
                    ctx.input_mut(|i| i.events.extend(keys));
                    ctx.request_repaint();
                }
            }
            self.approval_dialog(&ctx);
            if self.overlay_local {
                self.local_overlay_ui(&ctx);
            } else {
                self.overlay_ui(&ctx);
            }
            self.controls_window(&ctx);
        });
    }

    /// Mientras se conecta a otro PC: un contador abajo a la derecha con «Cancelar».
    fn connecting_toast(&mut self, ctx: &egui::Context) {
        if !matches!(self.conn, Conn::Connecting(_)) || self.reconnecting {
            self.connect_started = None;
            self.toast_shown = false;
            return;
        }
        let Some(t0) = self.connect_started else { return };
        let secs = t0.elapsed().as_secs();
        let to = self.connected_to.clone().unwrap_or_default();
        let mut cancel = false;
        if !self.toast_shown {
            // (la primera vez: Puente delante y aviso en la barra de tareas, para que se vea seguro)
            self.toast_shown = true;
            let vis = ctx.input(|i| (i.viewport().focused, i.viewport().minimized));
            tracing::info!("aviso de cuenta atrás en pantalla (ventana con foco: {:?}, minimizada: {:?})", vis.0, vis.1);
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
        }
        let go_now = self.shared.as_ref().is_some_and(|s| s.lock().unwrap().go_now);
        let total = self.prof.connect_countdown as u64;
        let left = total.saturating_sub(secs);
        let counting = left > 0 && !go_now;
        let (title, big, bar, body, buttons) = if counting {
            (
                tx!("Te conectas a «{to}»", "Connecting you to «{to}»"),
                format!("0:{left:02}"),
                Some(left as f32 / total.max(1) as f32),
                if self.prof.countdown_connect { tx!("Se conecta sola al acabar la cuenta atrás.", "It connects by itself when the countdown ends.") } else { tx!("Acepta antes de que acabe o se cancela.", "Accept before it ends or it's cancelled.") },
                vec![tx!("ACEPTAR", "ACCEPT"), tx!("CANCELAR", "CANCEL")],
            )
        } else {
            (tx!("Conectando a «{to}»…", "Connecting to «{to}»…"), format!("{}:{:02}", secs / 60, secs % 60), None, String::new(), vec![tx!("CANCELAR", "CANCEL")])
        };
        let tag = if counting { tx!("CUENTA ATRÁS", "COUNTDOWN") } else { tx!("CONECTANDO", "CONNECTING") };
        let id = if counting { "cuenta" } else { "conectando" };
        match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id, tag: &tag, title: &title, code: None, big: Some(big), bar, body: &body, buttons: &buttons }) {
            Some(0) if counting => {
                if let Some(s) = &self.shared {
                    s.lock().unwrap().go_now = true;
                }
            }
            Some(_) => cancel = true,
            None => {}
        }
        if cancel {
            tracing::info!("conexión cancelada por el usuario");
            self.user_quit = true;
            if let Some(sh) = &self.shared {
                sh.lock().unwrap().quit = true;
            }
            self.conn = Conn::Idle;
            self.joining_guest = false;
            self.connect_started = None;
            self.msg.clear();
            crate::account::set_message(&tx!("Conexión cancelada", "Connection cancelled"), false);
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    /// Mientras se abre: la ventana ya está enseñada pero invisible; cuando tiene su sitio, la foto del
    /// juego y unos fotogramas dibujados con el tamaño bueno, se pone al 100 % y empieza el fundido.
    fn overlay_reveal_step(&mut self, ctx: &egui::Context) {
        // (si Windows le ha cambiado el sitio o el tamaño, p. ej. otra escala de pantalla, se recoloca)
        if let (Some(want), Some(have)) = (self.overlay_rect, backend::our_rect()) {
            if want != have && self.overlay {
                if self.ov_fix_log < 5 {
                    self.ov_fix_log += 1;
                    tracing::info!("overlay: la ventana estaba en {have:?} en vez de {want:?}: se recoloca");
                }
                backend::place_window(want);
                self.ov_size_ok = 0;
            }
        }
        // fundido (entrar / salir)
        if let Some((t0, from, to, ms)) = self.ov_fade {
            let k = (t0.elapsed().as_secs_f32() * 1000.0 / ms).clamp(0.0, 1.0);
            let e = k * k * (3.0 - 2.0 * k); // (suave al empezar y al acabar)
            // (la ventana está al 100 %: lo que se funde es el contenido, con la foto del juego por encima
            // —una opacidad intermedia de la ventana salía blanca con NVIDIA—)
            self.ov_alpha = from + (to - from) * e;
            if k >= 1.0 {
                self.ov_fade = None;
                if to <= 0.0 {
                    // terminado el fundido de salida: ahora sí se cierra
                    self.set_overlay(ctx, false);
                    return;
                }
            }
            ctx.request_repaint();
        }
        if self.ov_reveal == 0 || !self.overlay {
            return;
        }
        let waited = self.overlay_since.elapsed();
        // (la foto del juego tapa el primer fotograma: se espera un poco a tenerla)
        if self.backdrop.is_none() && waited < Duration::from_millis(400) {
            self.ov_waits.0 += 1;
            ctx.request_repaint();
            return;
        }
        // (y que egui ya dibuje con el tamaño de la ventana: si no, sale estirado o desplazado)
        if let Some(want) = self.overlay_rect {
            let r = ctx.content_rect();
            let ppp = ctx.pixels_per_point();
            let (gw, gh) = ((r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32);
            let placed = backend::our_rect() == Some(want);
            if (!placed || (gw - want.2).abs() > 2 || (gh - want.3).abs() > 2) && waited < Duration::from_millis(800) {
                if placed {
                    self.ov_waits.2 += 1;
                } else {
                    self.ov_waits.1 += 1;
                }
                self.ov_size_ok = 0;
                ctx.request_repaint();
                return;
            }
            if self.ov_size_ok < 2 {
                self.ov_waits.3 += 1;
                self.ov_size_ok += 1;
                ctx.request_repaint();
                return;
            }
        }
        self.ov_reveal -= 1;
        if self.ov_reveal == 0 {
            self.ov_alpha = 0.0;
            if backend::layer_set(255, false) {
                let r = ctx.content_rect();
                tracing::info!("overlay: visible a los {} ms del atajo (ventana {:?}, egui {:.0}x{:.0} a escala {}; fotogramas esperando foto/sitio/tamaño/asentar: {:?})", waited.as_millis(), backend::our_rect(), r.width(), r.height(), ctx.pixels_per_point(), self.ov_waits);
            } else {
                tracing::warn!("overlay: no se pudo poner la opacidad de la ventana");
            }
            self.ov_layer_ok = true;
            self.start_fade(0.0, 1.0, 140.0);
            if let Some(s) = self.p5_sala.as_mut() {
                s.restart();
            }
            // delante de verdad (el juego suelta el foco y el ratón); en la sesión local, con el fondo en vivo
            if self.overlay_local {
                backend::overlay_take_focus(self.overlay_rect);
            } else {
                backend::overlay_focus_now();
            }
        }
        ctx.request_repaint();
    }

    /// Encima de todo, la foto del juego con la opacidad que falta (fundido del contenido).
    fn overlay_cover(&self, ctx: &egui::Context) {
        if self.ov_alpha >= 1.0 {
            return;
        }
        let screen = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("ov_cover")));
        let k = 1.0 - self.ov_alpha.clamp(0.0, 1.0);
        match &self.backdrop {
            Some((t, _)) => {
                p.image(t.id(), screen, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::from_white_alpha((k * 255.0) as u8));
            }
            None => {
                p.rect_filled(screen, 0.0, Color32::from_black_alpha((k * 120.0) as u8));
            }
        }
    }

    fn start_fade(&mut self, from: f32, to: f32, ms: f32) {
        self.ov_alpha = from;
        self.ov_fade = Some((std::time::Instant::now(), from, to, ms));
    }

    /// ¿Se está yendo (fundido de salida)?
    fn overlay_closing(&self) -> bool {
        self.ov_fade.is_some_and(|f| f.2 <= 0.0)
    }

    /// Abrir o cerrar el overlay porque lo pide el usuario: con fundido (entra en ~120 ms y se va en
    /// ~90 ms; antes salía de golpe, como un «flashazo»).
    fn toggle_overlay_user(&mut self, ctx: &egui::Context, open: bool) {
        if open {
            if self.overlay && self.overlay_closing() {
                // (se estaba yendo: vuelve)
                self.start_fade(self.ov_alpha, 1.0, 140.0);
            } else {
                self.set_overlay(ctx, true);
            }
        } else if self.overlay && !self.overlay_closing() {
            if let (true, Some(r)) = (profile::diag_captures(&self.prof), self.overlay_rect) {
                backend::diag_record(r, "cerrar");
            }
            if self.ov_layer_ok && self.ov_reveal == 0 {
                self.start_fade(self.ov_alpha, 0.0, 110.0);
                ctx.request_repaint();
            } else {
                self.set_overlay(ctx, false);
            }
        }
    }

    /// El overlay: el juego se sigue viendo detrás (oscurecido) y encima van los paneles.
    fn overlay_ui(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        // De fondo, lo último que se ha visto del juego (se renueva ~25 veces por segundo): así nunca sale
        // negro aunque la transparencia de la ventana falle (pasa con algunas gráficas).
        if self.backdrop_at.is_none_or(|t| t.elapsed() > Duration::from_millis(40)) {
            self.backdrop_at = Some(std::time::Instant::now());
            backend::request_backdrop();
        }
        if let Some((w, h, rgba)) = backend::take_backdrop() {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            match &mut self.backdrop {
                Some((t, at)) => {
                    t.set(img, egui::TextureOptions::LINEAR);
                    *at = std::time::Instant::now();
                }
                None => self.backdrop = Some((ctx.load_texture("ov_backdrop", img, egui::TextureOptions::LINEAR), std::time::Instant::now())),
            }
        }
        let bg = ctx.layer_painter(egui::LayerId::background());
        if let Some((t, _)) = &self.backdrop {
            // (el overlay ocupa justo la zona de imagen del vídeo: la copia va a pantalla completa)
            bg.rect_filled(screen, 0.0, Color32::BLACK);
            bg.image(t.id(), screen, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        bg.rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        // cerrar: Esc, Ctrl+Mayús+O o clic fuera de los paneles
        // (recién abierto, ignorar la repetición de las teclas que lo abrieron)
        let fresh = self.overlay_since.elapsed() < Duration::from_millis(250);
        // Esc, o una pulsación nueva de la O con Ctrl+Mayús (la repetición de la tecla no cuenta)
        // (la O solo cierra si se ha soltado desde que se abrió: al coger el foco con la O aún
        // pulsada, la repetición de la tecla llegaba aquí como pulsación nueva y lo cerraba al momento)
        let o_released = self.ov_o_released;
        let opened_ms = self.overlay_since.elapsed().as_millis();
        let (close_keys, o_up) = ctx.input(|i| {
            let up = i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::O, pressed: false, .. }));
            let close = i.events.iter().any(|e| match e {
                egui::Event::Key { key: egui::Key::Escape, pressed: true, .. } => true,
                // (si no se ha visto soltar la O, solo pasado 1 s: antes es la repetición de la tecla mantenida)
                egui::Event::Key { key: egui::Key::O, pressed: true, repeat: false, modifiers, .. } => (o_released || opened_ms > 1000) && modifiers.ctrl && modifiers.shift,
                _ => false,
            });
            (close, up)
        });
        if o_up {
            self.ov_o_released = true;
        }
        let click_out = !fresh && ctx.input(|i| i.pointer.any_click()) && !ctx.is_pointer_over_egui();
        // Siempre encima de la ventana de vídeo: si se mueve, se sigue; si se minimiza, se cierra.
        match backend::video_window_rect().and(backend::video_client_rect()) {
            None if self.capture.is_some() => {}
            None => {
                tracing::info!("overlay: se cierra porque no se ve la ventana del vídeo (minimizada u oculta)");
                self.set_overlay(ctx, false);
                return;
            }
            Some(r) if Some(r) != self.overlay_rect => {
                self.overlay_rect = Some(r);
                backend::place_window(r);
            }
            _ => {}
        }
        let (games, status) = self.shared.as_ref().map(|s| {
            let g = s.lock().unwrap();
            (g.games.clone(), g.status.clone())
        }).unwrap_or_default();
        // el mando navega por el overlay (cruceta/stick, A = Enter, B = Esc, LB/RB = Q/E)
        let nav = crate::pads::take_nav_keys();
        if !nav.is_empty() {
            use egui::Key;
            ctx.input_mut(|i| {
                for k in nav {
                    let key = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Enter, Key::Escape, Key::Q, Key::E][k as usize % 8];
                    for pressed in [true, false] {
                        i.events.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE });
                    }
                }
            });
            ctx.request_repaint();
        }
        let esc = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Escape, pressed: true, .. })));
        self.sala_p5(ctx, &games, &status, close_keys && !esc);
        self.overlay_reveal_step(ctx);
        self.overlay_cover(ctx);
        ctx.request_repaint_after(Duration::from_millis(33));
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
        self.ctl = Some(CtlEdit { game: game.to_string(), choice: profile::controls_choice(game), info, wait: None, mods: egui::Modifiers::NONE, saved: true });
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
                        // («+» añade una tecla más a la acción)
                        Wait::Out(out) => {
                            e.choice.layout.to_pad.retain(|(k, _)| *k != sc);
                            e.choice.layout.to_pad.push((sc, out));
                        }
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
        use p5::controles::Act;
        let gi = info.clone().flatten().unwrap_or_default();
        let def = crate::controls::Layout::default();
        let rows = outputs().into_iter().map(|(out, name, key)| p5::controles::Row {
            out,
            action: gi.acciones.get(key).filter(|a| !a.is_empty()).cloned().unwrap_or_else(|| action_name(key)),
            game: crate::controls::label(name, en()),
            keys: if e.choice.custom { e.choice.layout.keys_for(out) } else { def.keys_for(out) },
        }).collect();
        let waiting = match e.wait { Some(Wait::Out(o)) => Some(o), _ => None };
        let pc = if std::env::var_os("PUENTE_P5_MUESTRA").is_some() { "PC-Salón".to_string() } else { crate::account::my_label() };
        let uses: Vec<(u32, String)> = p5::mando::ORD.iter().map(|b| {
            let key = match *b { crate::controls::START => "Start", crate::controls::BACK => "Back", crate::controls::UP => "D↑", crate::controls::DOWN => "D↓", crate::controls::LEFT => "D←", crate::controls::RIGHT => "D→", o => p5::mando::xn(o) };
            (*b, gi.acciones.get(key).filter(|a| !a.is_empty()).cloned().unwrap_or_default())
        }).collect();
        let mut pad_name = crate::pads::pads().first().map(|p| p.name.clone());
        // (capturas: un DualSense con algunos botones cambiados)
        if std::env::var("PUENTE_P5_MANDO").as_deref() == Ok("ps") && pad_name.is_none() {
            use crate::controls::{A, LB, RB, X};
            pad_name = Some("DualSense Wireless Controller".into());
            if e.choice.layout.pad.is_empty() {
                e.choice.custom = true;
                e.choice.layout.pad = vec![(A, X), (X, A), (LB, RB), (RB, LB)];
                e.choice.layout.invert_ry = true;
            }
        }
        let lay = &e.choice.layout;
        let data = p5::controles::Data { game: e.game.clone(), pc, custom: e.choice.custom, rows, waiting, look: lay.look, sens: lay.sens, loading: info.is_none(), saved: e.saved, pad: lay.pad.clone(), invert_ry: lay.invert_ry, swap_sticks: lay.swap_sticks, vibra: lay.vibra, pad_name, uses, seats: self.controls_seats() };
        let view = self.p5_ctl.get_or_insert_with(|| {
            let mut c = p5::controles::Controles::new();
            c.mando = std::env::var_os("PUENTE_P5_MANDO").is_some();
            c
        });
        let mut open = true;
        let mut save = false;
        match view.ui(ctx, ctx.content_rect(), &data) {
            None => {}
            Some(Act::Custom(c)) => {
                e.choice.custom = c;
                e.saved = false;
            }
            Some(Act::Wait(o)) => e.wait = o.map(Wait::Out),
            Some(Act::Remove(out, k)) => {
                e.choice.layout.to_pad.retain(|(kk, o)| !(*kk == k && *o == out));
                e.saved = false;
            }
            Some(Act::Clear(out)) => {
                e.choice.layout.to_pad.retain(|(_, o)| *o != out);
                e.saved = false;
            }
            Some(Act::Look(v)) => {
                e.choice.layout.look = v;
                e.saved = false;
            }
            Some(Act::Sens(v)) => {
                e.choice.layout.sens = v;
                e.saved = false;
            }
            Some(Act::Reset) => {
                e.choice.layout = Default::default();
                e.saved = false;
            }
            Some(Act::ClearAll) => {
                e.choice.layout.to_pad.clear();
                e.saved = false;
            }
            Some(Act::Save) => {
                save = true;
                open = false;
            }
            Some(Act::Close) => open = false,
            Some(Act::PadSet(from, to)) => {
                e.choice.custom = true;
                e.choice.layout.set_pad(from, to);
                e.saved = false;
            }
            Some(Act::PadInvert(v)) => {
                e.choice.custom = true;
                e.choice.layout.invert_ry = v;
                e.saved = false;
            }
            Some(Act::PadSwap(v)) => {
                e.choice.custom = true;
                e.choice.layout.swap_sticks = v;
                e.saved = false;
            }
            Some(Act::PadVibra(v)) => {
                e.choice.custom = true;
                e.choice.layout.vibra = v;
                e.saved = false;
            }
            Some(Act::PadReset) => {
                let l = &mut e.choice.layout;
                (l.pad, l.invert_ry, l.swap_sticks, l.vibra) = (Vec::new(), false, false, 3);
                e.saved = false;
            }
        }
        // (se guarda solo con cada cambio: al volver a este juego ya están; antes, al cerrar sin
        // pulsar «Guardar», se perdían)
        let _ = save;
        if !e.saved && e.wait.is_none() {
            match profile::set_controls_choice(&e.game, &e.choice) {
                Ok(()) => {
                    e.saved = true;
                    tracing::info!("controles de «{}» guardados: {}", e.game, if e.choice.custom { "personalizados" } else { "por defecto" });
                    backend::controls_changed();
                }
                Err(err) => tracing::warn!("controles: no se pudieron guardar ({err:#})"),
            }
        }
        if open {
            self.ctl = Some(e);
        } else {
            self.p5_ctl = None;
        }
    }

    /// Overlay de la sesión local: encima del juego de este PC (Ctrl+Mayús+O), con la sesión
    /// (jugadores, teclado, mandos, invitar, chat), los juegos de este PC y los controles.
    fn local_overlay_ui(&mut self, ctx: &egui::Context) {
        let screen = ctx.content_rect();
        // Juegos en pantalla completa exclusiva: al perder el foco se minimizan. Entonces el fondo es la
        // foto del principio (en vivo se veía el escritorio) y el overlay no se mueve.
        if self.ov_min_at.is_none_or(|t| t.elapsed() > Duration::from_millis(250)) {
            self.ov_min_at = Some(std::time::Instant::now());
            let m = backend::local_game_minimized();
            if m && !self.ov_game_min {
                tracing::info!("overlay local: el juego se ha minimizado (pantalla completa exclusiva): fondo fijo");
                backend::overlay_live_stop();
                let _ = backend::overlay_live_take();
                if let (Some(img), Some((t, _))) = (&self.ov_snap, &mut self.backdrop) {
                    t.set(img.clone(), egui::TextureOptions::LINEAR);
                }
            }
            self.ov_game_min = m;
        }
        // (fondo: la foto del principio y, si Windows deja, en vivo)
        if let Some((w, h, rgba)) = backend::overlay_live_take().filter(|_| !self.ov_game_min) {
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            match &mut self.backdrop {
                Some((t, at)) => {
                    t.set(img, egui::TextureOptions::LINEAR);
                    *at = std::time::Instant::now();
                }
                None => self.backdrop = Some((ctx.load_texture("ov_backdrop", img, egui::TextureOptions::LINEAR), std::time::Instant::now())),
            }
        }
        ctx.request_repaint_after(Duration::from_millis(66));
        let bg = ctx.layer_painter(egui::LayerId::background());
        if let Some((t, _)) = &self.backdrop {
            bg.image(t.id(), screen, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        bg.rect_filled(screen, 0.0, Color32::from_black_alpha(120));
        if self.ov_game_min {
            bg.text(
                Pos2::new(screen.center().x, screen.max.y - 18.0),
                egui::Align2::CENTER_BOTTOM,
                tx!("El juego se minimiza al abrir el menú porque está en pantalla completa exclusiva. Ponlo en «ventana sin bordes» para verlo detrás en vivo.", "The game minimizes when the menu opens because it's in exclusive fullscreen. Set it to borderless window to see it live behind."),
                FontId::proportional(14.0),
                Color32::from_white_alpha(200),
            );
        }
        // El ratón: si el juego se ha quedado con el foco, se recupera (unas pocas veces); si lo
        // tiene escondido, se dibuja aquí uno propio.
        if self.ov_layer_ok {
            let retake = self.ov_focus.1.is_none_or(|t| t.elapsed() > Duration::from_millis(400));
            if retake {
                self.ov_focus = (self.ov_focus.0.saturating_add(1), Some(std::time::Instant::now()));
                // (registro: cómo está el ratón, cada ~2 s y como mucho 15 veces por overlay)
                if self.ov_focus.0 % 5 == 1 && self.ov_focus.0 < 75 {
                    tracing::info!("overlay local · {}", backend::overlay_cursor_diag());
                }
            }
            // (siempre la flecha de Puente y sin la de Windows encima del overlay: algunos juegos, como
            // Brawlhalla, esconden el ratón desde la gráfica y Windows no se entera)
            let _ = backend::overlay_cursor_watch(retake);
            ctx.set_cursor_icon(egui::CursorIcon::None);
            if let (Some((cx, cy)), Some(r)) = (backend::cursor_pos(), self.overlay_rect) {
                let ppp = ctx.pixels_per_point();
                let p = Pos2::new((cx - r.0) as f32 / ppp, (cy - r.1) as f32 / ppp);
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("cursor_propio")));
                let at = |v: &[(f32, f32)]| v.iter().map(|(x, y)| p + Vec2::new(*x, *y)).collect::<Vec<_>>();
                // (flecha: punta + cola, rellenas por separado porque no es convexa; luego el borde)
                painter.add(egui::Shape::convex_polygon(at(&[(0.0, 0.0), (0.0, 17.0), (12.5, 12.0)]), Color32::WHITE, egui::Stroke::NONE));
                painter.add(egui::Shape::convex_polygon(at(&[(4.5, 13.0), (7.5, 19.5), (10.0, 18.5), (7.0, 12.0)]), Color32::WHITE, egui::Stroke::NONE));
                painter.add(egui::Shape::closed_line(at(&[(0.0, 0.0), (0.0, 17.0), (4.5, 13.0), (7.5, 19.5), (10.0, 18.5), (7.0, 12.0), (12.5, 12.0)]), egui::Stroke::new(1.2, Color32::BLACK)));
                ctx.request_repaint();
            }
        }
        let fresh = self.overlay_since.elapsed() < Duration::from_millis(250);
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.ctl.as_ref().is_none_or(|c| c.wait.is_none());
        let click_out = !fresh && ctx.input(|i| i.pointer.any_click()) && !ctx.is_pointer_over_egui();
        // (sigue a la ventana del juego si se mueve)
        if let Some(r) = backend::local_overlay_rect().filter(|_| self.capture.is_none() && !self.ov_game_min) {
            if Some(r) != self.overlay_rect {
                self.overlay_rect = Some(r);
                backend::place_window(r);
            }
        }
        let status = backend::local_status();
        if self.sala_local_p5(ctx, &status) && self.ctl.is_none() {
            self.toggle_overlay_user(ctx, false);
        }
        self.overlay_reveal_step(ctx);
        self.overlay_cover(ctx);
        self.prueba_button(ctx);
        if self.overlay {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        ctx.request_repaint_after(Duration::from_millis(33));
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

    /// Del overlay a la ventana normal de Puente (p. ej. al cerrar el juego), sin volver al vídeo.
    fn overlay_to_window(&mut self, ctx: &egui::Context) {
        backend::overlay_live_stop();
        if self.overlay {
            tracing::info!("overlay: pasa a la ventana normal de Puente");
            self.overlay = false;
            self.overlay_rect = None;
            self.ov_fade = None;
            self.ov_reveal = 0;
            self.ov_hide_window();
        }
        self.screen = if std::mem::take(&mut self.overlay_local) { Screen::Clients } else { Screen::Remote };
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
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
                    if let Some(p) = &self.cover_req {
                        p.ask(id, id);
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

    /// Carátula por el nombre del juego (juegos de otro PC mío sin estar conectado: solo se sabe el
    /// nombre). Del catálogo de Puente o de la tienda, en un hilo aparte; mientras, None.
    /// Juegos de las cuentas conectadas (Steam/Epic) que no están instalados en este PC, con las
    /// horas de su plataforma. Id «cuenta:steam:730» / «cuenta:epic:Fortnite».
    pub(crate) fn account_games(&self) -> Vec<Game> {
        let Some(x) = crate::xp::get("") else { return Vec::new() };
        let norm = |n: &str| n.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
        let here: std::collections::HashSet<String> = self.local_all.iter().map(|(g, _)| norm(&g.name)).collect();
        let ids: std::collections::HashSet<&str> = self.local_all.iter().map(|(g, _)| g.id.as_str()).collect();
        let mut out: Vec<Game> = Vec::new();
        // (nombres ya puestos: con cientos de juegos, buscarlos en `out` uno a uno era cuadrático)
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for v in x["owned"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let (Some(src), Some(id), Some(name)) = (v[0].as_str(), v[1].as_str(), v[2].as_str()) else { continue };
            let local_id = format!("{}:{id}", src.to_lowercase());
            let nn = norm(name);
            if name.is_empty() || name.starts_with("App ") || ids.contains(local_id.as_str()) || here.contains(&nn) || seen.contains(&nn) {
                continue;
            }
            if src == "Steam" && crate::library::steam_is_tool(id, name) {
                continue;
            }
            seen.insert(nn);
            out.push(Game { id: format!("cuenta:{local_id}"), name: name.to_string(), source: src.to_string(), played: v[3].as_u64().unwrap_or(0) * 60, ..Default::default() });
        }
        // (registro para diagnosticar, una vez por cambio)
        static LAST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let total = x["owned"].as_array().map(|a| a.len()).unwrap_or(0);
        if LAST.swap(total * 10000 + out.len(), std::sync::atomic::Ordering::Relaxed) != total * 10000 + out.len() {
            tracing::info!("biblioteca: {total} juegos en tus cuentas, {} sin instalar aquí", out.len());
        }
        out
    }

    /// Carátula de un juego de la biblioteca (los de la cuenta, por nombre).
    pub(crate) fn any_tex(&mut self, ctx: &egui::Context, g: &Game) -> Option<egui::TextureHandle> {
        match account_cover_req(g) {
            Some(req) => self.name_cover_tex(ctx, &req),
            None => self.local_tex(ctx, &g.id),
        }
    }

    fn name_cover_tex(&mut self, ctx: &egui::Context, name: &str) -> Option<egui::TextureHandle> {
        type Bytes = Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>;
        static BYTES: std::sync::OnceLock<Bytes> = std::sync::OnceLock::new();
        static POOL: std::sync::OnceLock<Arc<CoverPool>> = std::sync::OnceLock::new();
        let key = format!("n:{}", name.to_lowercase());
        if let Some(t) = self.remote_tex.get(&key) {
            // (si no se encontró, se vuelve a intentar pasados unos minutos: un fallo de red no es «no tiene»)
            if t.is_some() || self.cover_miss.get(&key).is_none_or(|at| at.elapsed() < Duration::from_secs(300)) {
                return t.clone();
            }
            self.remote_tex.remove(&key);
            self.cover_miss.remove(&key);
            if let Some(b) = BYTES.get() {
                b.lock().unwrap().remove(&key);
            }
        }
        let bytes = BYTES.get_or_init(Default::default).clone();
        let got = bytes.lock().unwrap().get(&key).cloned();
        match got {
            Some(data) => {
                let t = data.and_then(|d| load_tex(ctx, &key, &d, 264, 396));
                if t.is_none() {
                    self.cover_miss.insert(key.clone(), Instant::now());
                }
                self.remote_tex.insert(key, t.clone());
                t
            }
            None => {
                // (varios hilos y lo último pedido primero: antes era uno solo, en orden, y las de la
                // pantalla abierta esperaban detrás de toda la biblioteca)
                POOL.get_or_init(|| CoverPool::start("caratulas-nombre", 4, bytes, ctx.clone(), name_cover_fetch)).ask(&key, name);
                None
            }
        }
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

    /// Mi foto y mi fondo (bytes), leídos del disco solo cuando cambian (`banner_rev`) o cada 10 s
    /// (por si se cambian desde otro PC). Antes el Perfil los leía en cada fotograma y se hundían los FPS.
    pub(super) fn my_images(&self) -> (Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>) {
        type Cache = Option<(u32, std::time::Instant, Option<Arc<Vec<u8>>>, Option<Arc<Vec<u8>>>)>;
        static C: std::sync::Mutex<Cache> = std::sync::Mutex::new(None);
        let mut c = C.lock().unwrap();
        if c.as_ref().is_none_or(|(rev, t, _, _)| *rev != self.banner_rev || t.elapsed() > std::time::Duration::from_secs(10)) {
            *c = Some((self.banner_rev, std::time::Instant::now(), profile::avatar().map(Arc::new), profile::banner().map(Arc::new)));
        }
        let (_, _, a, b) = c.as_ref().unwrap();
        (a.clone(), b.clone())
    }

    fn avatar_tex(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.avatar.is_none() {
            let d = profile::avatar();
            self.avatar_gif = d.as_ref().filter(|d| profile::is_gif(d)).map(|d| Arc::new(d.clone()));
            self.avatar = Some(d.and_then(|d| load_tex(ctx, "avatar", &d, 128, 128)));
        }
        // (si es un GIF, animado)
        if let Some(g) = self.avatar_gif.clone() {
            return self.bytes_tex(ctx, format!("mi_foto:{}", self.banner_rev), &g);
        }
        self.avatar.clone().flatten()
    }

    /// Foto de perfil de cualquiera (la mía o la de su perfil público), animada si es un GIF.
    fn user_avatar_tex(&mut self, ctx: &egui::Context, user: &str) -> Option<egui::TextureHandle> {
        if user.is_empty() {
            return None;
        }
        if crate::account::my_name().is_some_and(|me| me.eq_ignore_ascii_case(user)) {
            return self.avatar_tex(ctx);
        }
        let bytes = crate::account::public_profile(user)?.avatar?;
        if bytes.is_empty() {
            return None;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // (solo el tamaño y el principio: hacer el hash entero en cada fotograma pesaba)
        bytes.len().hash(&mut h);
        bytes[..bytes.len().min(4096)].hash(&mut h);
        self.bytes_tex(ctx, format!("foto:{}:{:x}", user.to_lowercase(), h.finish()), &bytes)
    }

    /// Fondo (banner) del perfil de cualquiera (el mío o el de su perfil público), animado si es un GIF.
    fn user_banner_tex(&mut self, ctx: &egui::Context, user: &str) -> Option<egui::TextureHandle> {
        if user.is_empty() {
            return None;
        }
        let bytes = if crate::account::my_name().is_some_and(|me| me.eq_ignore_ascii_case(user)) {
            // (leerlo del disco en cada fotograma pesa: como mucho cada 5 s)
            static MINE: std::sync::Mutex<Option<(std::time::Instant, Option<Arc<Vec<u8>>>)>> = std::sync::Mutex::new(None);
            let mut m = MINE.lock().unwrap();
            if m.as_ref().is_none_or(|(t, _)| t.elapsed() > std::time::Duration::from_secs(5)) {
                *m = Some((std::time::Instant::now(), profile::banner().map(Arc::new)));
            }
            m.as_ref().and_then(|(_, b)| b.clone())?
        } else {
            crate::account::public_profile(user)?.banner?
        };
        if bytes.is_empty() {
            return None;
        }
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bytes.len().hash(&mut h);
        bytes[..bytes.len().min(4096)].hash(&mut h);
        self.bytes_tex(ctx, format!("banner:{}:{:x}", user.to_lowercase(), h.finish()), &bytes)
    }

    /// Fotos de los de la partida (para la sala).
    fn room_avatars(&mut self, ctx: &egui::Context, room: &crate::room::RoomView) -> HashMap<String, egui::TextureHandle> {
        let mut m = HashMap::new();
        for mb in &room.members {
            if !m.contains_key(&mb.user) {
                if let Some(t) = self.user_avatar_tex(ctx, &mb.user) {
                    m.insert(mb.user.clone(), t);
                }
            }
        }
        m
    }

    // ------------------------------------------------------------ conectarme a un PC (PC2)

    /// Código de la sala de este PC que sigue valiendo (el de la sala o el del overlay).
    fn room_code_here(&self) -> Option<String> {
        let ok = |c: &String| crate::account::code_state(c.split_whitespace().next().unwrap_or(c)).is_some();
        self.p5_salon_code.as_ref().map(|c| c.0.clone()).filter(ok).or_else(|| self.my_code.clone().filter(ok))
    }

    /// «Encender y jugar»: paquete mágico local, relevo y, si está preparado, el servidor.
    pub(super) fn wake_pc(&mut self, pc: &crate::account::MyPc) {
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

    /// Encendiendo: en cuanto aparezca encendido (con datos para conectar), devuelve el PC.
    pub(super) fn wake_poll(&mut self, ctx: &egui::Context, pcs: &[crate::account::MyPc], busy: bool) -> Option<crate::account::MyPc> {
        let (id, t) = self.waking.clone()?;
        // (el PC de un amigo se enciende, pero a él no se entra así: con su invitación)
        if let Some(pc) = pcs.iter().find(|p| p.id == id && p.online && p.join.is_none())
            && !crate::account::my_pcs().iter().any(|p| p.id == id)
        {
            self.waking = None;
            self.msg = tx!("«{}» ya está encendido.", "«{}» is on.", pc.label);
            return None;
        }
        // (se ha vuelto a esta pantalla mucho después: ya no se conecta solo)
        if t.elapsed() > Duration::from_secs(600) {
            self.waking = None;
            return None;
        }
        if let Some(pc) = pcs.iter().find(|p| p.id == id && p.online && p.join.is_some()) {
            self.waking = None;
            if !busy {
                self.msg = tx!("«{}» ya está encendido: conectando…", "«{}» is on: connecting…", pc.label);
                return Some(pc.clone());
            }
        } else if t.elapsed() > Duration::from_secs(240) {
            self.waking = None;
            self.msg = tx!(
                "No se ha encendido en 4 min. En ese PC: Ajustes › Compartir este PC › Encendido a distancia (analizar y preparar), y revisa la BIOS.",
                "It didn't turn on in 4 min. On that PC: Settings › Share this PC › Remote power-on (analyze and set up), and check the BIOS."
            );
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        None
    }

    /// Conectar con otro PC de mi cuenta (por su ID; los datos para conectar, frescos).
    /// Conectar porque lo pide el usuario (no es una reconexión: con cuenta atrás y todo).
    pub(super) fn connect_own_click(&mut self, id: String) {
        self.reconnecting = false;
        self.handover_until = None;
        self.reconnect_at = None;
        self.reconnects = 0;
        self.p5_launch_after = None; // (un «jugar en» anterior que no llegó a conectar)
        self.leave_current();
        self.connect_own(id);
    }

    /// Hay otra sesión (o se está conectando): se termina antes de empezar la nueva. Si no, quedaban
    /// dos ventanas de vídeo y la primera ya no se podía cerrar.
    fn leave_current(&mut self) {
        self.leaving = None;
        if matches!(self.conn, Conn::Playing | Conn::Connecting(_))
            && let Some(s) = self.shared.take()
        {
            s.lock().unwrap().quit = true;
            self.leaving = Some(s);
            self.conn = Conn::Idle;
        }
    }

    /// El otro PC ya no está para reconectar: fuera la sala que se quedó en pantalla.
    fn reconnect_failed(&mut self) {
        if std::mem::take(&mut self.reconnecting) && matches!(self.screen, Screen::Remote) {
            self.p5_salon = None;
            self.p5_sala = None;
            self.screen = Screen::Hosts;
            self.show_soon = 3;
        }
    }

    fn connect_own(&mut self, id: String) {
        // (si una reconexión no puede ni empezar, se deja de reconectar: si no, la siguiente
        // conexión a mano se trataba como reconexión, sin cuenta atrás)
        // (en el relevo del vigía el otro PC desaparece unos segundos: se espera, no se abandona)
        let waiting = self.reconnecting && self.handover_until.is_some_and(|t| std::time::Instant::now() < t);
        let pc = crate::account::my_pcs().into_iter().find(|p| p.id == id);
        if waiting && pc.as_ref().is_none_or(|p| p.join.is_none()) {
            self.own_target = Some(id);
            self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            return;
        }
        let Some(pc) = pc else {
            self.reconnect_failed();
            return;
        };
        let Some(join) = pc.join.clone() else {
            self.reconnect_failed();
            self.msg = tx!("«{}» no está disponible ahora", "«{}» isn't available now", pc.label);
            return;
        };
        if !self.reconnecting {
            self.forget_session_state();
        }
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
        let pcq = profile::pc_quality(&self.prof, &id);
        // (un PC con su propia calidad manda sobre la general «a mano»)
        backend::set_pc_quality_own(pcq.preset != 0);
        let args = pcq.args();
        let (sh, wait) = (shared.clone(), !self.reconnecting);
        let old = self.leaving.take();
        std::thread::Builder::new()
            .name("sesion".into())
            .spawn(move || {
                if wait && !countdown(&sh) {
                    return;
                }
                wait_closed(old);
                backend::play_owner(join, args, link, res_tx)
            })
            .ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.remote_tex_old.push((5, std::mem::take(&mut self.remote_tex)));
        self.conn = Conn::Connecting(res_rx);
        if !self.reconnecting {
            self.connect_started = Some(std::time::Instant::now());
            self.joining_guest = true; // (mismo manejo: al conectar, a la pantalla de juegos)
            self.msg = tx!("Conectando…", "Connecting…").into();
        }
    }

    fn send(&self, c: Cmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(c);
        }
    }

    // ------------------------------------------------------------ mis conexiones (PC1)

    /// Apagado automático tras encenderse a distancia (también sale como aviso de Windows).
    fn shutdown_dialog(&mut self, ctx: &egui::Context) {
        let sample = std::env::var("PUENTE_P5_DIALOGO").ok().filter(|_| muestra_lista());
        if !backend::wake_state().shutdown_pending && sample.as_deref() != Some("apagado") {
            *APAGADO_SINCE.lock().unwrap() = None;
            self.p5_shutdown_hidden = false;
            if sample.as_deref() == Some("cuenta") {
                let b = [tx!("ACEPTAR", "ACCEPT"), tx!("CANCELAR", "CANCEL")];
                let left = 7u64.saturating_sub(self.overlay_since.elapsed().as_secs() % 8);
                let _ = p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "cuenta", tag: &tx!("CUENTA ATRÁS", "COUNTDOWN"), title: &tx!("Te conectas a «PC-ESTUDIO»", "Connecting you to «PC-ESTUDIO»"), code: None, big: Some(format!("0:{left:02}")), bar: Some(left as f32 / 10.0), body: &tx!("Se conecta sola al acabar la cuenta atrás.", "It connects by itself when the countdown ends."), buttons: &b });
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            if let Some(v) = sample.as_deref().filter(|v| *v == "huella") {
                let b = [tx!("ACEPTAR", "ACCEPT"), tx!("RECHAZAR", "REJECT")];
                let _ = (v, p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "huella", tag: &tx!("NUEVA CONEXIÓN", "NEW CONNECTION"), title: "«PC-ESTUDIO» quiere conectarse a este PC.", code: Some("7C2E-9A41"), big: None, bar: None, body: &tx!("Comprueba que coincide con la que muestra ese PC.", "Check that it matches the one shown on that PC."), buttons: &b }));
            }
            return;
        }
        if self.p5_shutdown_hidden || !p5_style() {
            return;
        }
        let b = [tx!("CANCELAR APAGADO", "CANCEL SHUTDOWN"), tx!("VALE", "OK")];
        // cuenta atrás de 1 minuto desde que se avisa (0:49 y barra, como en el diseño)
        let since = *APAGADO_SINCE.lock().unwrap().get_or_insert_with(std::time::Instant::now);
        let left = 60.0 - since.elapsed().as_secs_f32().min(60.0);
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        let big = format!("{}:{:02}", left as u32 / 60, left.ceil() as u32 % 60);
        match p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "apagado", tag: &tx!("AUTOAPAGADO", "AUTO SHUTDOWN"), title: &tx!("Este PC se va a apagar solo", "This PC is about to shut down"), code: None, big: Some(big), bar: Some(left / 60.0), body: &tx!("Se apagará en menos de 1 minuto: se encendió a distancia y ya no hay nadie.", "It will shut down in under a minute: it was turned on remotely and nobody is using it."), buttons: &b }) {
            Some(0) => {
                backend::wake_cancel_shutdown();
                self.p5_shutdown_hidden = true;
            }
            Some(_) => self.p5_shutdown_hidden = true,
            None => {}
        }
        ctx.request_repaint_after(Duration::from_millis(500));
    }

    fn approval_dialog(&mut self, ctx: &egui::Context) {
        let pending = self.approval.lock().unwrap().as_ref().map(|(n, h, _)| (n.clone(), h.clone()));
        let Some((name, huella)) = pending else { return };
        let mut answer: Option<bool> = None;
        if p5_style() {
            let (title, code) = if huella == "#entrar" { (tx!("«{name}» quiere jugar en este PC ahora.", "«{name}» wants to play on this PC now."), None) } else { (tx!("«{name}» quiere conectarse a este PC.", "«{name}» wants to connect to this PC."), Some(huella.as_str())) };
            let body = if code.is_some() { tx!("Comprueba que coincide con la que muestra ese PC.", "Check that it matches the one shown on that PC.") } else { String::new() };
            let buttons = [tx!("ACEPTAR", "ACCEPT"), tx!("RECHAZAR", "REJECT")];
            answer = p5::dialogos::alert(ctx, &mut self.p5_dlg, &p5::dialogos::Spec { id: "huella", tag: &tx!("NUEVA CONEXIÓN", "NEW CONNECTION"), title: &title, code, big: None, bar: None, body: &body, buttons: &buttons }).map(|i| i == 0);
        } else {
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
        }
        if let Some(a) = answer {
            if let Some((_, _, tx)) = self.approval.lock().unwrap().take() {
                let _ = tx.send(a);
            }
            std::thread::sleep(Duration::from_millis(300));
            self.reload_peers();
        }
    }
}

/// Botón al que salta el mando: el más cercano a `from` en la dirección `dir` (0 arriba,
/// 1 abajo, 2 izquierda, 3 derecha) entre los que se ven y se pueden pulsar. Sin `from`, el primero
/// del contenido (arriba a la izquierda, sin la barra de arriba).
fn pad_target(ctx: &egui::Context, from: Option<egui::Rect>, dir: u8) -> Option<egui::Id> {
    let scr = ctx.content_rect();
    let cands: Vec<(egui::Id, egui::Rect)> = ctx.viewport(|v| {
        v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter()).filter(|w| {
            let r = w.interact_rect;
            w.enabled && w.visible && w.sense.senses_click() && r.width() > 6.0 && r.height() > 6.0 && r.width() < scr.width() * 0.9 && r.height() < scr.height() * 0.6 && scr.contains(r.center())
        }).map(|w| (w.id, w.interact_rect)).collect()
    });
    let Some(f) = from else {
        let top = scr.top() + scr.height() * 0.09;
        return cands.iter().filter(|(_, r)| r.top() > top).min_by(|a, b| ((a.1.top() / 8.0).floor(), a.1.left()).partial_cmp(&((b.1.top() / 8.0).floor(), b.1.left())).unwrap()).map(|c| c.0);
    };
    let c = f.center();
    cands.iter().filter(|(_, r)| !r.contains(c)).filter_map(|(id, r)| {
        // distancia de borde a borde en el eje de la dirección, y desvío en el otro
        let (main, side) = match dir {
            0 => (f.top() - r.bottom(), (r.center().x - c.x).abs() - (r.width() + f.width()) / 2.0),
            1 => (r.top() - f.bottom(), (r.center().x - c.x).abs() - (r.width() + f.width()) / 2.0),
            2 => (f.left() - r.right(), (r.center().y - c.y).abs() - (r.height() + f.height()) / 2.0),
            _ => (r.left() - f.right(), (r.center().y - c.y).abs() - (r.height() + f.height()) / 2.0),
        };
        (main > -4.0).then(|| (id, main.max(0.0) + 3.0 * side.max(0.0)))
    }).min_by(|a, b| a.1.partial_cmp(&b.1).unwrap()).map(|x| *x.0)
}

/// La pantalla del fotograma anterior movía el foco por botones con el mando.
static LAST_FOCUS_NAV: AtomicBool = AtomicBool::new(false);

/// Se está usando el mando (para enseñar el marco del botón con el foco).
static PAD_MODE: AtomicBool = AtomicBool::new(false);

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.prueba_total_input(raw_input);
        // Mando en todo Puente: con la ventana delante, cruceta/stick = flechas, A = Enter,
        // B = Esc, LB/RB = Q/E. Antes del fotograma, para que egui mueva también el foco.
        // (con el overlay abierto, las teclas son suyas)
        // (pantallas sin flechas propias —lo dicen en el fotograma anterior—: el mando mueve el foco por sus botones)
        let focus_nav = p5::take_focus_nav();
        let hybrid = p5::take_own_list().filter(|_| !focus_nav);
        LAST_FOCUS_NAV.store(focus_nav || hybrid.is_some(), Ordering::Relaxed);
        // temas de color: se repinta todo al final de cada fotograma (p5::tema)
        static TEMA: std::sync::Once = std::sync::Once::new();
        TEMA.call_once(|| {
            ctx.add_plugin(p5::tema::Plugin::default());
            p5::tema::set(&self.prof.p5_tema);
        });
        static HOOK: std::sync::Once = std::sync::Once::new();
        HOOK.call_once(|| {
            // En las pantallas con su propia selección (Medallas, Ajustes…), egui no debe dar el foco a
            // un botón al mover la cruceta: si no, A pulsaría ese botón en vez de lo elegido.
            ctx.on_begin_pass("mando_sin_foco", std::sync::Arc::new(|ui: &mut egui::Ui| {
                let ctx = ui.ctx();
                if PAD_MODE.load(Ordering::Relaxed) && !LAST_FOCUS_NAV.load(Ordering::Relaxed) && !ctx.text_edit_focused() {
                    ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
                }
            }));
        });
        // (el marco del foco solo mientras se usa el mando: al mover el ratón, fuera)
        if raw_input.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))) {
            PAD_MODE.store(false, Ordering::Relaxed);
        }
        if !self.overlay {
            let nav = crate::pads::take_nav_keys();
            if !nav.is_empty() && (raw_input.focused || crate::pads::test_script()) {
                use egui::Key;
                let mut none_focused = ctx.memory(|m| m.focused().is_none());
                for k in nav {
                    let mut key = [Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight, Key::Enter, Key::Escape, Key::Q, Key::E][k as usize % 8];
                    let mut mods = egui::Modifiers::NONE;
                    // pantallas con lista propia: un eje mueve la lista; el otro salta a los botones
                    // (con un botón elegido, la cruceta va de botón en botón; sin nada más allá, o con
                    // B, de vuelta a la lista; A lo pulsa con Espacio, que la pantalla no usa)
                    if let Some(ol) = hybrid {
                        let anchor = ol.anchor;
                        let focused = ctx.memory(|m| m.focused()).filter(|_| !none_focused);
                        if k < 4 {
                            let on_axis = if k < 2 { ol.vertical } else { ol.horizontal };
                            // (pasado el principio o el final de la lista, también a los botones)
                            let back = matches!(k, 0 | 2);
                            let past_end = on_axis && ((back && ol.first) || (!back && ol.last));
                            if focused.is_some() || !on_axis || past_end {
                                let from = focused.and_then(|id| ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.rect))).unwrap_or(anchor);
                                // (volver a lo elegido de la lista = soltar el foco)
                                let t = pad_target(ctx, Some(from), k).filter(|id| !ctx.viewport(|v| v.prev_pass.widgets.get(*id).is_some_and(|w| w.rect.intersects(anchor.shrink(2.0)))));
                                match t {
                                    Some(id) => {
                                        ctx.memory_mut(|m| m.request_focus(id));
                                        none_focused = false;
                                        p5::sfx::nav("mover");
                                    }
                                    None => {
                                        if let Some(id) = focused {
                                            ctx.memory_mut(|m| m.surrender_focus(id));
                                            none_focused = true;
                                        }
                                    }
                                }
                                PAD_MODE.store(true, Ordering::Relaxed);
                                continue;
                            }
                        } else if k == 4 && focused.is_some() {
                            key = Key::Space;
                        } else if k == 5 {
                            if let Some(id) = focused {
                                ctx.memory_mut(|m| m.surrender_focus(id));
                                none_focused = true;
                                PAD_MODE.store(true, Ordering::Relaxed);
                                continue;
                            }
                        }
                    }
                    // (B = volver: sin soltar antes el foco, la pantalla no lo recibe y había que pulsarlo dos veces)
                    if k == 5 {
                        ctx.memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
                        none_focused = true;
                    }
                    if focus_nav && k < 4 {
                        // (el mando salta entre los botones que se ven: el más cercano en esa dirección;
                        // sin nada con el foco, el primero del contenido, sin contar la barra de arriba)
                        let from = ctx.memory(|m| m.focused()).and_then(|id| ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.rect)));
                        let t = pad_target(ctx, if none_focused { None } else { from }, k);
                        if crate::pads::test_script() {
                            tracing::info!("prueba del mando: foco de {from:?} a {:?}", t.and_then(|id| ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.rect))));
                        }
                        if let Some(id) = t {
                            ctx.memory_mut(|m| m.request_focus(id));
                            none_focused = false;
                        }
                        PAD_MODE.store(true, Ordering::Relaxed);
                        let _ = (&mut key, &mut mods);
                        continue;
                    }
                    PAD_MODE.store(true, Ordering::Relaxed);
                    for pressed in [true, false] {
                        raw_input.events.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: mods });
                    }
                }
            }
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        // siempre opaco: con la ventana transparente, en Windows un fotograma sin fondo se ve blanco
        let mut c = visuals.panel_fill.to_normalized_gamma_f32();
        c[3] = 1.0;
        p5::tema::clear(c)
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // (medición: CPU del fotograma anterior —lógica + teselado—, para la prueba total)
        if let Some(c) = frame.info().cpu_usage {
            crate::ui::prueba_total::cpu_sample(c * 1000.0);
            perf_log(&format!("{:?}{}", self.screen, if self.p5_avisos { "+avisos" } else { "" }), c * 1000.0);
        }
        let ctx = ui.ctx().clone();
        // (con el overlay abierto encima del juego, la sesión no le devuelve el foco al juego: se
        // peleaban y el juego en pantalla completa parpadeaba y se minimizaba)
        #[cfg(windows)]
        crate::win::library::OVERLAY_OPEN.store(self.overlay && self.overlay_local, std::sync::atomic::Ordering::Relaxed);
        // Mando en todo Puente (las teclas se meten en raw_input_hook); sin sesión lo lee el hilo del menú.
        crate::pads::spawn_menu();
        #[cfg(windows)]
        crate::win::discord::spawn();
        let focused = ctx.input(|i| i.focused) || crate::pads::test_script();
        crate::pads::FOCUS.store(focused && !self.overlay, Ordering::Relaxed);
        // Marco del botón con el foco (lo mueve el mando o el tabulador): se ve en cualquier pantalla.
        if let Some(r) = PAD_MODE.load(Ordering::Relaxed).then(|| ctx.memory(|m| m.focused())).flatten().filter(|id| !p5::own_frame(*id)).and_then(|id| ctx.read_response(id)).map(|r| r.rect) {
            if r.is_positive() && r.width() < ctx.content_rect().width() * 0.9 {
                let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("marco_foco")));
                let r = r.expand(4.0);
                p.rect_stroke(r, 0.0, egui::Stroke::new(3.0, egui::Color32::WHITE), egui::StrokeKind::Outside);
                p.rect_stroke(r.expand(3.0), 0.0, egui::Stroke::new(2.0, egui::Color32::BLACK), egui::StrokeKind::Outside);
            }
        }
        // (con un mando enchufado y Puente delante, mirar a menudo si se ha pulsado algo)
        if focused && !self.overlay && !crate::pads::pads().is_empty() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        p5::chrome_begin(&ctx);
        self.prueba_step(&ctx);
        self.prueba_total_step(&ctx);
        self.share_mode_tick(&ctx);
        // Cliente portátil (Mac/Linux): el juego se pinta en esta misma ventana.
        if crate::portatil::ui_hook(ui) {
            // (el juego se ve en esta ventana: el mando es del juego)
            crate::pads::FOCUS.store(false, Ordering::Relaxed);
            p5::chrome_skip(&ctx);
            return;
        }
        // muestra del rediseño Bridge;Gate (fase 1)
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::D)) {
            self.p5demo = if self.p5demo.is_some() { None } else { Some(Box::new(p5::demo::Demo::new(&ctx))) };
        }
        if let Some(d) = self.p5demo.as_mut() {
            if !d.ui(ui) {
                self.p5demo = None;
                p5::sfx::play("barrido_vuelta");
            }
            p5::frame_over(&ctx);
            p5::chrome_end();
            return;
        }
        // muestra: abrir la ficha de una persona
        if let Some(u) = std::env::var("PUENTE_P5_PERSONA").ok().filter(|_| self.screen == Screen::Menu) {
            static HECHO: std::sync::Once = std::sync::Once::new();
            HECHO.call_once(|| {
                self.screen = Screen::Person(u);
                self.p5_prev = self.screen.clone();
            });
        }
                // intro de la primera vez: encima de todo y sin dejar pasar teclas
        if self.p5_intro.is_none() && self.p5_intro_pending && !self.cuentas_due() && !self.cuentas_unknown() && self.p5_primera.is_none() && p5_style() && p5::intro::sample_ready() {
            self.p5_intro_pending = false;
            self.p5_intro = Some(Box::new(p5::intro::Intro::new()));
            self.screen = Screen::Menu;
        }
        if let Some(it) = self.p5_intro.as_mut() {
            if it.ui(&ctx) {
                self.p5_intro = None;
            }
        }
        // notas de versión (ZZ9): A tras actualizar, solo en el Inicio normal (nada de la primera vez
        // encima); B «HAY VERSIÓN NUEVA», en cualquier pantalla nueva. El aviso grande se queda las teclas.
        let notas_a = p5_style() && self.screen == Screen::Menu && !self.overlay && self.p5_intro.is_none() && !self.p5_intro_pending && self.p5_primera.is_none() && !primera_due() && !self.p5_avisos && self.p5_end.is_none() && self.p5_tema_sel.is_none() && self.p5demo.is_none() && !self.cuentas_due() && !self.cuentas_unknown();
        let notas_b = p5_style() && !self.overlay && self.p5_intro.is_none() && self.p5_primera.is_none() && !primera_due();
        let notas_ev = (p5::novedades::wants_keys(notas_a) && self.p5_tema_sel.is_none()).then(|| ctx.input_mut(|i| std::mem::take(&mut i.events)));
        // (con el panel de colores abierto, lo de detrás es solo para verlo: sin teclas)
        let tema_ev = self.p5_tema_sel.is_some().then(|| ctx.input_mut(|i| std::mem::take(&mut i.events)));
        self.ui_main(ui, frame);
        if let Some(ev) = tema_ev {
            ctx.input_mut(|i| i.events = ev);
            self.tema_selector_step(&ctx);
        }
        if let Some(ev) = notas_ev {
            ctx.input_mut(|i| i.events = ev);
        }
        self.volver_partida_placa(ui.ctx());
        // sonido cuando llega un aviso nuevo (w_avisos: «llega»)
        {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static LAST: AtomicUsize = AtomicUsize::new(usize::MAX);
            let n = self.notice_count();
            let prev = LAST.swap(n, Ordering::Relaxed);
            if prev != usize::MAX && n > prev {
                p5::sfx::play("aviso");
            }
        }
        p5::novedades::show(&ctx, notas_a, notas_b);
        p5::frame_over(ui.ctx());
        // (AVISOS de la barra de arriba: en todas las pantallas, no solo en el Inicio)
        if p5::hud_notices_clicked() && !self.overlay && !self.p5_avisos {
            p5::sfx::play("abrir");
            self.p5_notices_req = true;
        }
        if p5::hud_home_clicked() && !self.overlay && self.screen != Screen::Menu {
            p5::sfx::play("volver");
            self.screen = Screen::Menu;
        }
        self.p5_transitions(&ctx);
        p5::hover_sound(&ctx);
        p5::chrome_end();
        // (la ventana del overlay, en todos los fotogramas desde que existe: si un fotograma no se
        // pidiera, egui la cerraría y al volver a crearla saldría un destello)
        if self.ov_alive {
            self.overlay_viewport(&ctx);
            if self.overlay {
                // (Puente puede estar oculta o tapada por el juego: que siga dibujando el overlay)
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint_after(Duration::from_millis(33));
            }
        }
    }
}

impl App {
    /// Barrido entre pantallas del rediseño: al salir del Inicio cambia de pantalla a mitad del
    /// barrido; al volver al Inicio, el mismo barrido al revés.
    fn p5_transitions(&mut self, ctx: &egui::Context) {
        // cualquier cambio de pantalla: se vuelve a la vieja y se cambia a mitad de la transición
        // (SEMITONO, TELE o ESTRELLA al azar; spec-egui §12)
        if self.screen != self.p5_prev && self.p5_sweep.is_none() && self.p5_pending.is_none() && p5_style() && !p5::reduce_motion() && self.p5_intro.is_none() {
            let to = std::mem::replace(&mut self.screen, self.p5_prev.clone());
            self.p5_pending = Some(to);
            let secs = p5::trans::start(ctx);
            self.p5_sweep = Some((p5::Anim::new(secs), false));
        }
        if self.screen != self.p5_prev {
            if !matches!(self.screen, Screen::Settings(6)) {
                self.p5_tickets_open = false;
            }
            if !matches!(self.screen, Screen::Profile | Screen::UserProfile(_)) || !matches!(self.p5_prev, Screen::Profile | Screen::UserProfile(_)) {
                self.p5_psub = 0;
            }
            if self.screen == Screen::Menu {
                if let Some(i) = self.p5_inicio.as_mut() {
                    i.reenter();
                }
            }
            self.p5_prev = self.screen.clone();
        }
        let Some((a, _)) = self.p5_sweep else {
            if let Some(s) = self.p5_pending.take() {
                self.screen = s;
            }
            p5::trans::draw(ctx);
            return;
        };
        if a.lin() >= 0.5 {
            if let Some(s) = self.p5_pending.take() {
                self.screen = s;
            }
        }
        if a.done() {
            self.p5_sweep = None;
        }
        p5::trans::draw(ctx);
        ctx.request_repaint();
    }

    fn ui_main(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        profile::adopt_changes(&mut self.prof);
        if self.capture.is_some() {
            self.tray_started = true; // (sin icono junto al reloj)
            self.capture_step(&ctx);
        }
        for o in self.remote_tex_old.iter_mut() {
            o.0 = o.0.saturating_sub(1);
        }
        self.remote_tex_old.retain(|o| o.0 > 0);
        EN.store(self.prof.lang == "en", Ordering::Relaxed);
        // sonido: al empezar se toma del perfil; luego el interruptor (HUD, F9, Ajustes) manda y se guarda
        {
            static INIT: std::sync::Once = std::sync::Once::new();
            INIT.call_once(|| p5::sfx::set_on_quiet(!self.prof.sfx_off));
            if p5::sfx::on() == self.prof.sfx_off {
                self.prof.sfx_off = !p5::sfx::on();
                let _ = profile::save_profile(&self.prof);
            }
            p5::sfx::apply(self.prof.sfx_vol as f32 / 100.0, self.prof.sfx_ui as f32 / 100.0, !self.prof.sfx_hover_off, !self.prof.sfx_notices_off, self.prof.sfx_nav);
        }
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
                        self.handover_until = None;
                    }
                    Ok(Err(e)) => {
                        self.conn = Conn::Idle;
                        let handover = self.handover_until.is_some_and(|t| std::time::Instant::now() < t);
                        if (self.reconnects < 5 || handover) && !self.user_quit {
                            tracing::info!("reconexión fallida ({e}); reintento");
                            self.reconnect_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(if handover { 2 } else { 1 }));
                        } else {
                            self.reconnecting = false;
                            self.handover_until = None;
                            self.msg = tx!("No se pudo reconectar: {e}", "Couldn't reconnect: {e}");
                            self.screen = Screen::Hosts;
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
        // Mis partidas en otro PC (historial privado).
        if matches!(self.conn, Conn::Playing) {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
            let r = self.remote_rec.get_or_insert_with(|| profile::PlayRec { start: crate::store::now_secs(), pc: self.connected_to.clone().unwrap_or_default(), ..Default::default() });
            r.end = crate::store::now_secs();
            self.remote_clock.tick(st.state == "jugando");
            r.played = Some(self.remote_clock.secs());
            if matches!(st.state.as_str(), "abriendo" | "jugando") && !st.name.is_empty() && !r.games.contains(&st.name) {
                r.games.push(st.name.clone());
            }
            if ctx.cumulative_frame_nr() % 120 == 0 {
                for l in backend::room_labels() {
                    if !r.players.contains(&l) {
                        r.players.push(l);
                    }
                }
            }
        } else if self.reconnecting || self.reconnect_at.is_some() || matches!(self.conn, Conn::Connecting(_)) {
            // (reconectando: el corte no cuenta)
            self.remote_clock.tick(false);
        } else {
            self.remote_clock = Default::default();
            if let Some(r) = self.remote_rec.take() {
                if r.end.saturating_sub(r.start) >= 60 {
                    profile::add_play_history(r);
                }
            }
        }
        // Estado de la conexión (aunque no se esté en la pantalla de juegos del otro PC).
        if matches!(self.conn, Conn::Playing) && self.capture.is_none() && !self.shared.as_ref().is_some_and(|s| s.lock().unwrap().running) {
            self.conn = Conn::Idle;
            let (lost, handover) = self.shared.as_ref().map(|s| {
                let g = s.lock().unwrap();
                (g.lost, g.handover)
            }).unwrap_or_default();
            if handover && !self.user_quit {
                tracing::info!("el otro PC está abriendo su Puente: espero hasta 45 s");
                self.handover_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(45));
                self.reconnects = 0;
            }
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
            // (Puente estaba apartado detrás del juego: vuelve a enseñarse, no se queda «cerrado»)
            if !self.tray.exit.load(Ordering::SeqCst) {
                self.show_soon = 3;
            }
        }
        // Overlay: Ctrl+Mayús+O en la ventana del juego abre/cierra este menú encima.
        // (el mando navega por el overlay mientras está abierto)
        crate::pads::NAV.store(self.overlay && !self.overlay_local && matches!(self.conn, Conn::Playing), Ordering::Relaxed);
        if backend::take_overlay_request() || crate::pads::take_overlay_combo() {
            let focused = backend::overlay_is_foreground();
            tracing::info!("overlay pedido (abierto: {}, delante: {focused}, conectado: {}, local: {})", self.overlay, matches!(self.conn, Conn::Playing), self.overlay_local);
            if matches!(self.conn, Conn::Playing) {
                // (si había quedado un overlay local colgado, no debe impedir este)
                if self.overlay_local && !self.overlay {
                    self.overlay_local = false;
                }
                if self.overlay && !self.overlay_closing() && !backend::overlay_is_foreground() && self.ov_layer_ok && self.overlay_since.elapsed() > Duration::from_millis(1000) {
                    // estaba abierto pero el juego se ha puesto delante: se trae delante en vez de cerrarlo
                    tracing::info!("overlay: estaba detrás del juego: se trae delante");
                    backend::overlay_focus_now();
                } else if !self.overlay_local {
                    let open = !self.overlay || self.overlay_closing();
                    self.toggle_overlay_user(&ctx, open);
                }
            }
        }
        // Sesión local: los mismos atajos, globales, en este PC (Ctrl+Mayús+O / Ctrl+Mayús+B).
        let really_local = self.host.as_ref().and_then(|h| h.local_id()).is_some();
        // Este PC solo hace de anfitrión (otro PC conectado a él) con un juego abierto: el que está
        // delante también tiene el overlay (Ctrl+Mayús+O), como en la sesión propia.
        let game_open = matches!(backend::local_status().state.as_str(), "abriendo" | "jugando");
        let hosting = !really_local && !matches!(self.conn, Conn::Playing) && self.host.as_ref().and_then(|h| h.playing()).is_some();
        let host_play = hosting && (game_open || (self.overlay && self.overlay_local));
        if host_play != self.host_hotkeys {
            self.host_hotkeys = host_play;
            tracing::info!("anfitrión con juego abierto: atajo del overlay {}", if host_play { "activo" } else { "quitado" });
            if !really_local {
                backend::host_hotkeys(host_play);
            }
        }
        // (en la prueba automática del overlay cuenta como sesión en este PC)
        let local_on = really_local || host_play || self.prueba.is_some();
        // (un segundo atajo justo después no cuenta: al mantener las teclas se abría y se cerraba)
        if backend::local_overlay_request() && self.ov_toggle_at.is_none_or(|t| t.elapsed() > Duration::from_millis(150)) {
            self.ov_toggle_at = Some(std::time::Instant::now());
            // (el overlay de la sesión en este PC solo tiene sentido con un juego abierto)
            if !local_on {
                tracing::info!("Ctrl+Mayús+O sin sesión en este PC: no se abre el overlay");
            } else if !matches!(self.conn, Conn::Playing) && !self.overlay && !game_open {
                tracing::info!("sesión local: Ctrl+Mayús+O sin ningún juego abierto: no se abre el overlay");
            } else if local_on && !matches!(self.conn, Conn::Playing) {
                if self.overlay && !self.overlay_closing() {
                    self.toggle_overlay_user(&ctx, false);
                } else {
                    if !self.overlay {
                        self.overlay_local = true;
                    }
                    self.toggle_overlay_user(&ctx, true);
                }
            }
        }
        if backend::local_lock_request() && really_local {
            if let Some(h) = &self.host {
                h.room_cmd(crate::room::RoomCmd::LockPads { on: !h.pads_locked() });
            }
        }
        if self.overlay_local && !local_on && self.capture.is_none() {
            self.overlay_to_window(&ctx);
        }
        // Al terminar la sesión en este PC, Puente vuelve a enseñarse (estaba oculto detrás del juego).
        if self.was_local && !really_local && !self.overlay && self.capture.is_none() && !self.tray.exit.load(Ordering::SeqCst) {
            self.show_soon = 3;
        }
        self.was_local = really_local;
        // Si se cierra el juego con el menú abierto, el menú se queda como ventana normal.
        // (solo si este overlay llegó a ver un juego abierto: en la sala de otro, el juego lo abre el
        // J1 y aquí no consta como «jugando»; antes el overlay se convertía al momento en la ventana
        // normal, que se quedaba detrás del vídeo, y parecía que no se abría)
        if self.overlay && !self.overlay_local {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.state.clone()).unwrap_or_default();
            let video = self.shared.as_ref().is_some_and(|s| s.lock().unwrap().show_video);
            if matches!(st.as_str(), "abriendo" | "jugando") || video {
                self.ov_saw_game = true;
            } else if self.ov_saw_game {
                tracing::info!("overlay: el juego se ha cerrado, pasa a ventana normal");
                self.overlay_to_window(&ctx);
            }
        }
        if !self.tray_started {
            self.tray_started = true;
            backend::tray(ctx.clone(), self.tray.clone());
        }
        self.notifications(&ctx);
        self.publish_profile_maybe();
        // Atajo «Copiar el código de la partida»
        if backend::take_copy_code() {
            let code = self.room_code_here().or_else(|| self.shared.as_ref().and_then(|s| s.lock().unwrap().room_code.clone()));
            match code.and_then(|c| c.split_whitespace().next().map(str::to_string)) {
                Some(c) => {
                    ctx.copy_text(c.clone());
                    backend::show_flash(tx!("📋 Código {c} copiado", "📋 Code {c} copied"));
                }
                None => backend::show_flash(tx!("No hay código: créalo en el menú de la sala (Invitar)", "No code: create one in the room menu (Invite)")),
            }
        }
        if backend::take_controls_request() && matches!(self.conn, Conn::Playing) {
            let st = self.shared.as_ref().map(|s| s.lock().unwrap().status.clone()).unwrap_or_default();
            if matches!(st.state.as_str(), "abriendo" | "jugando") {
                self.open_controls(&st.name);
            }
        }
        // Bandeja: compartir sí/no
        if self.tray.toggle_share.swap(false, Ordering::SeqCst) {
            self.prof.sharing = !self.prof.sharing;
            let _ = profile::save_profile(&self.prof);
            if !self.prof.sharing {
                if let Some(h) = &self.host {
                    h.disconnect();
                }
            }
        }
        // Bandeja: mostrar / salir. Cerrar la ventana = minimizar junto al reloj (sigue compartiendo).
        self.connecting_toast(&ctx);
        // (se dibuja un par de veces todavía oculta y luego se enseña: si no, sale un instante lo
        // último que tenía, p. ej. medio overlay, o la pantalla a medio dibujar)
        if self.tray.show.swap(false, Ordering::SeqCst) && !self.overlay {
            self.show_soon = 3;
        }
        if self.show_soon > 0 {
            self.show_soon -= 1;
            if self.show_soon == 0 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            }
            ctx.request_repaint();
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
            // (el menú va en su propia ventana, encima del juego: aquí solo un aviso por si se ve esta)
            egui::CentralPanel::default_margins().show(ui, |ui| {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tx!("El menú de Bridge;Gate está abierto encima del juego", "The Bridge;Gate menu is open over the game")).size(18.0));
                    ui.label(RichText::new(tx!("Ctrl+Mayús+O o Esc para volver al juego", "Ctrl+Shift+O or Esc to go back to the game")).weak());
                });
            });
            return;
        }
        if std::env::var_os("PUENTE_VIDEO_CUENTA").is_some() {
            crate::account::simulated_server();
        }
        if std::env::var_os("PUENTE_P5_CONTROLES").is_some() && self.ctl.is_none() && !MUESTRA_CTL.swap(true, std::sync::atomic::Ordering::Relaxed) {
            self.open_controls("Iron Tide");
        }
        self.controls_window(&ctx);
        if self.locked {
            if p5_style() {
                self.lock_p5(ui);
            } else {
                self.lock_screen(ui);
            }
            return;
        }
        // (prueba del mando sin servidor: con los datos de ejemplo)
        if crate::pads::test_script() && !crate::account::has_name() {
            self.fake_data();
        }
        // ¿Se pueden enseñar las pantallas? Con la cuenta cargada; y si otro PC ha quitado este de la cuenta
        // a mitad de una partida en otro PC, hasta que acabe.
        let out = matches!(self.conn, Conn::Playing | Conn::Connecting(_)) || self.reconnecting;
        let ready = p5_style() || out;
        // (este PC se ha quedado sin cuenta: a la bienvenida, se esté donde se esté)
        if !ready && crate::account::info().is_some() && !matches!(self.screen, Screen::Menu | Screen::Settings(_)) {
            self.screen = Screen::Menu;
        }
        if self.p5_notices_req {
            self.p5_notices_req = false;
            self.p5_avisos = ready;
        }
        // (solo antes de cargar la cuenta: en las pantallas, la barra encogería el lienzo)
        if backend::offer_install() && !p5_style() {
            egui::Panel::bottom("instalar").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tx!("Bridge;Gate no está instalado en este PC (se ejecuta desde esta carpeta).", "Bridge;Gate is not installed on this PC (it runs from this folder)."));
                    if ui.button(tx!("Instalar", "Install")).on_hover_text(tx!("Menú Inicio, escritorio, desinstalador y exclusión de Defender", "Start menu, desktop, uninstaller and Defender exclusion")).clicked() {
                        match backend::install() {
                            Ok(()) => std::process::exit(0),
                            Err(e) => self.msg = tx!("No se pudo instalar: {e:#}", "Couldn't install: {e:#}"),
                        }
                    }
                });
            });
        }
        self.track_session();
        self.track_local_session();
        // (antes que las pantallas: los diálogos se quedan las teclas)
        self.approval_dialog(&ctx);
        self.shutdown_dialog(&ctx);
        let first = (p5_style() || !out) && (self.screen == Screen::Menu || matches!(self.screen, Screen::Settings(_))) && (primera_due() || self.p5_primera.is_some());
        if first {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                self.primera_p5(ui);
            });
        } else if !ready {
            // (aún no ha contestado el servidor)
            egui::CentralPanel::default_margins().show(ui, |ui| self.sin_cuenta(ui));
        } else if self.cuentas_due() {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.cuentas_p5(ui));
        } else if self.p5_intro_pending && self.p5_intro.is_none() && self.cuentas_unknown() {
            // (recién creada la cuenta, mientras se mira qué cuentas hay en el PC: el suelo de la
            // bienvenida, no el menú, que solo sale después de la intro)
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let r = ui.max_rect();
                ui.painter().rect_filled(r, 0.0, p5::N);
                let l = p5::Lienzo::fit(r);
                p5::primera::floor(ui.painter(), &l, ui.ctx().input(|i| i.time) as f32);
                ui.ctx().request_repaint();
            });
        } else if self.sala_muestra(&ctx) {
        } else if self.p5_end.is_some() {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.sesion_p5(ui));
        } else if self.p5_avisos {
            // detrás, el Inicio (sin teclas ni clics) y oscurecido por el panel
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                let ev = ctx.input_mut(|i| std::mem::take(&mut i.events));
                ui.add_enabled_ui(false, |ui| {
                    ui.set_opacity(1.0);
                    self.pinta_pantalla(ui);
                });
                ctx.input_mut(|i| i.events = ev);
                // (en una capa por encima de todo: si no, partes del Inicio de detrás se quedaban los clics)
                let full = ctx.content_rect();
                egui::Area::new(egui::Id::new("avisos_capa")).order(egui::Order::Foreground).fixed_pos(full.min).show(&ctx, |ui| {
                    ui.set_min_size(full.size());
                    self.avisos_p5_screen(ui);
                });
            });
        } else {
            // (las pantallas ocupan toda la ventana)
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| self.pinta_pantalla(ui));
        }
        ctx.request_repaint_after(Duration::from_millis(if matches!(self.conn, Conn::Idle) { 1000 } else { 250 }));
    }
}

impl App {
    /// La pantalla en la que se está (también detrás del panel de AVISOS).
    fn pinta_pantalla(&mut self, ui: &mut egui::Ui) {
        match self.screen.clone() {
            Screen::Menu => self.inicio_screen(ui),
            Screen::Home => self.biblioteca_screen(ui),
            Screen::PcCfg(id) => self.pc_screen(ui, &id),
            Screen::Remote => self.salon_p5(ui, false),
            Screen::Clients => self.compartir_screen(ui),
            Screen::Profile => self.perfil_p5_screen(ui, None),
            Screen::UserProfile(u) => self.perfil_p5_screen(ui, Some(u)),
            Screen::Settings(tab) => {
                if self.p5_tickets_open && tab == 6 {
                    self.tickets_p5_screen(ui)
                } else {
                    self.ajustes_p5_screen(ui, tab)
                }
            }
            Screen::Friends => self.amigos_screen(ui),
            Screen::Person(u) => self.persona_p5_screen(ui, &u),
            Screen::Access => self.accesos_p5_screen(ui),
            Screen::AddPc => self.anadir_screen(ui),
            Screen::Hosts => self.conectar_screen(ui),
            Screen::GameCfg(id) => self.juego_screen(ui, &id),
        }
    }

    /// Aún no se sabe qué cuenta tiene este PC (el servidor no ha contestado).
    fn sin_cuenta(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new(if crate::account::online() { tx!("Cargando tu cuenta…", "Loading your account…") } else { tx!("Conectando con el servidor de Bridge;Gate…", "Connecting to the Bridge;Gate server…") }).weak());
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
    // (después de los símbolos de Windows, para que también les sirvan de respaldo)
    p5::add_fonts(&mut fonts);
    ctx.set_fonts(fonts);
}

pub fn run(hidden: bool) -> anyhow::Result<()> {
    // Una sola ventana de Puente: si ya hay una (quizá junto al reloj), se muestra esa.
    // (la prueba automática del overlay va aparte, aunque Puente esté abierto)
    if std::env::var_os("PUENTE_PRUEBA_OVERLAY").is_none() && std::env::var_os("PUENTE_PRUEBA_TOTAL").is_none() && !backend::first_instance() {
        return Ok(());
    }
    // autodiagnóstico tras cada actualización (me llega con los logs)
    #[cfg(windows)]
    crate::win::diag::after_update_background();
    #[cfg(windows)]
    crate::win::install::migrate_links();
    // actualizaciones también sin compartir este PC (p. ej. el PC1), cuando no se está jugando
    crate::update::host_background(crate::update::idle, backend::before_update);
    // logs de diagnóstico al servidor (solo si el desarrollador ha autorizado este PC)
    if let Ok(k) = crate::store::Store::open().and_then(|s| s.identity()).and_then(|i| i.signing_key()) {
        crate::update::upload_logs_background(k);
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("Bridge;Gate").with_icon(app_icon()).with_inner_size(std::env::var("PUENTE_VENTANA_TAM").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some([w.parse::<f32>().ok()?, h.parse::<f32>().ok()?]))).unwrap_or([1260.0, 686.0])).with_min_inner_size([900.0, 490.0]).with_visible(!hidden).with_transparent(!cfg!(windows) && std::env::var_os("PUENTE_SIN_TRANSPARENCIA").is_none()).with_decorations(std::env::var_os("PUENTE_VENTANA_WINDOWS").is_some()),
        // suavizado de la tarjeta (MSAA): las formas que pinta la app a mano (inclinadas,
        // semitransparentes, curvas) no tienen el de egui y salían con escalera
        multisampling: if std::env::var_os("PUENTE_SIN_MSAA").is_some() { 0 } else { 4 },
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
    .or_else(|e| {
        // tarjeta sin MSAA: no hay configuración que valga y la ventana no se crea; se vuelve a
        // abrir la app sin suavizado (en el mismo proceso no se puede: winit no deja otro bucle)
        if std::env::var_os("PUENTE_SIN_MSAA").is_none() && matches!(e, eframe::Error::NoGlutinConfigs(..)) {
            tracing::warn!("ventana sin MSAA ({e}): se reabre sin suavizado");
            if let Ok(exe) = std::env::current_exe() {
                if std::process::Command::new(exe).args(std::env::args_os().skip(1)).env("PUENTE_SIN_MSAA", "1").env("PUENTE_REABIERTA", "1").spawn().is_ok() {
                    return Ok(());
                }
            }
        }
        Err(anyhow::anyhow!("ventana: {e}"))
    })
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
        /// Quién está jugando (su usuario) y desde cuándo (segundos Unix), para Compartir.
        pub fn playing_since(&self) -> Option<(String, u64)> {
            let room = self.0.active.lock().unwrap();
            let first = room.first()?;
            Some((first.user.clone(), room.started))
        }
        pub fn pads_locked(&self) -> bool {
            self.0.pads_locked()
        }
        /// La sala vista por el dueño (como si fuera su miembro local, si juega delante).
        pub fn room_view(&self) -> Option<crate::room::RoomView> {
            let prof = crate::profile::profile_cached();
            let room = self.0.active.lock().unwrap();
            if room.members.is_empty() {
                return None;
            }
            let you = room.by_key(crate::room::LOCAL_KEY).map(|m| m.id).unwrap_or(0);
            Some(room.view(you, prof.room_max, prof.room_guests_launch, prof.room_others_invite, prof.room_spectators))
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

    pub fn game_presence() -> String {
        crate::win::library::presence()
    }

    pub fn stats_text() -> String {
        crate::client::stats_text()
    }

    pub fn room_labels() -> Vec<String> {
        crate::client::room_labels()
    }

    pub fn sensitivity() -> f64 {
        crate::client::sensitivity()
    }
    pub fn input_paused() -> bool {
        crate::client::input_paused()
    }
    pub fn set_input_paused(on: bool) {
        crate::client::set_input_paused(on)
    }

    pub fn view_monitor() -> u8 {
        crate::client::view_monitor()
    }

    pub fn take_screenshot() {
        if crate::portatil::enabled() {
            crate::portatil::take_screenshot();
            return;
        }
        crate::client::take_screenshot();
    }

    pub fn save_clip() {
        if crate::portatil::enabled() {
            crate::portatil::save_clip();
            return;
        }
        crate::client::save_clip();
    }

    pub fn capture_result() -> Option<(String, bool)> {
        crate::win::clip::last_result()
    }

    pub fn set_view_monitor(v: u8) {
        crate::client::set_view_monitor(v)
    }
    pub fn stretch() -> u8 {
        crate::client::stretch()
    }
    pub fn set_stretch(v: u8) {
        crate::client::set_stretch(v)
    }
    pub fn virtual_display() -> bool {
        crate::client::virtual_display()
    }
    pub fn set_virtual_display(on: bool) {
        crate::client::set_virtual_display(on)
    }
    pub fn stream_muted() -> bool {
        crate::client::stream_muted()
    }
    pub fn set_stream_muted(on: bool) {
        crate::client::set_stream_muted(on)
    }
    pub fn mic() -> bool {
        if crate::portatil::enabled() {
            return crate::portatil::mic();
        }
        crate::client::mic()
    }
    pub fn forget_session() {
        crate::portatil::set_mic(false);
        crate::client::forget_session();
    }
    pub fn set_mic(on: bool) {
        if crate::portatil::enabled() {
            return crate::portatil::set_mic(on);
        }
        crate::client::set_mic(on)
    }
    pub fn desktop_mouse() -> bool {
        crate::client::desktop_mouse()
    }
    pub fn set_desktop_mouse(on: bool) {
        crate::client::set_desktop_mouse(on)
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

    pub fn video_client_rect() -> Option<(i32, i32, i32, i32)> {
        crate::client::video_client_rect().map(crate::win::overlay_fx::not_whole_monitor)
    }

    pub fn request_backdrop() {
        crate::win::render::BACKDROP_REQ.store(true, Ordering::SeqCst);
    }

    pub fn take_backdrop() -> Option<(usize, usize, Vec<u8>)> {
        crate::win::render::BACKDROP.lock().unwrap().take()
    }

    pub fn conn_bad() -> bool {
        crate::client::conn_bad()
    }

    pub fn low_quality() -> bool {
        crate::client::low_quality()
    }

    pub fn set_low_quality(on: bool) {
        crate::client::set_low_quality(on);
    }

    pub fn video_fullscreen() -> bool {
        crate::client::video_fullscreen()
    }

    pub fn set_video_fullscreen(on: bool) {
        crate::client::set_video_fullscreen(on)
    }

    pub fn focus_video() {
        crate::portatil::back_to_game();
        crate::client::focus_video()
    }
    pub fn focus_video_now() {
        crate::portatil::back_to_game();
        crate::client::focus_video_now()
    }
    pub fn set_pc_quality_own(on: bool) {
        crate::client::PC_QUALITY_OWN.store(on, std::sync::atomic::Ordering::SeqCst);
    }
    pub fn pc_quality_own() -> bool {
        crate::client::PC_QUALITY_OWN.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub fn overlay_test_state() -> String {
        crate::prueba_overlay::local_state()
    }
    pub fn overlay_test_start() {
        crate::prueba_overlay::local_start()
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
        let tries = if crate::update::JUST_UPDATED.load(Ordering::SeqCst) || std::env::var_os("PUENTE_REABIERTA").is_some() { 30 } else { 1 };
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
    pub fn game_path(id: &str) -> String {
        crate::win::library::path_of(id)
    }

    pub fn local_overlay_request() -> bool {
        crate::win::hotkeys::take_overlay_request()
    }
    /// Atajos globales (Ctrl+Mayús+O) también cuando este PC solo hace de anfitrión.
    pub fn host_hotkeys(on: bool) {
        if on && !crate::win::hotkeys::running() {
            crate::win::hotkeys::start();
        } else if !on && crate::win::hotkeys::running() {
            crate::win::hotkeys::stop();
        }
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
        crate::win::library::overlay_rect().map(crate::win::overlay_fx::not_whole_monitor)
    }
    pub fn local_game_minimized() -> bool {
        crate::win::library::game_minimized()
    }
    pub fn local_game_fullscreen() -> bool {
        crate::win::overlay_fx::game_fullscreen()
    }
    pub fn overlay_nofocus(on: bool) {
        use crate::win::overlay_fx as fx;
        fx::NOFOCUS.store(on, Ordering::SeqCst);
        fx::KEYS.lock().unwrap().clear();
        fx::set_noactivate(fx::ui_thread(), on);
    }
    pub fn overlay_nofocus_on() -> bool {
        crate::win::overlay_fx::NOFOCUS.load(Ordering::SeqCst)
    }
    /// Teclas recogidas por el gancho (overlay sin foco) como eventos de egui.
    pub fn overlay_nofocus_keys() -> Vec<egui::Event> {
        use crate::win::overlay_fx as fx;
        if !fx::NOFOCUS.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let q = std::mem::take(&mut *fx::KEYS.lock().unwrap());
        let held = |vk: i32| unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
        let modifiers = egui::Modifiers { alt: held(0x12), ctrl: held(0x11), shift: held(0x10), mac_cmd: false, command: held(0x11) };
        let mut out = Vec::new();
        for (vk, pressed, text) in q {
            if let Some(key) = vk_key(vk) {
                out.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
            }
            if let Some(t) = text.filter(|_| pressed && !modifiers.ctrl) {
                out.push(egui::Event::Text(t));
            }
        }
        out
    }
    fn vk_key(vk: u32) -> Option<egui::Key> {
        use egui::Key::*;
        Some(match vk {
            0x08 => Backspace,
            0x09 => Tab,
            0x0D => Enter,
            0x1B => Escape,
            0x20 => Space,
            0x21 => PageUp,
            0x22 => PageDown,
            0x23 => End,
            0x24 => Home,
            0x25 => ArrowLeft,
            0x26 => ArrowUp,
            0x27 => ArrowRight,
            0x28 => ArrowDown,
            0x2D => Insert,
            0x2E => Delete,
            0x30..=0x39 => [Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9][(vk - 0x30) as usize],
            0x41..=0x5A => egui::Key::from_name(&((vk as u8) as char).to_string())?,
            0x70..=0x7B => [F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12][(vk - 0x70) as usize],
            _ => return None,
        })
    }
    /// Foto del juego al abrir el overlay local: pedida a su ventana (justo su zona de dentro) y, si no
    /// la da, de la pantalla.
    pub fn screen_snapshot(r: (i32, i32, i32, i32)) -> Option<(usize, usize, Vec<u8>)> {
        crate::win::library::game_window().and_then(crate::win::overlay_fx::window_snapshot).or_else(|| crate::win::overlay_fx::snapshot(r.0, r.1, r.2, r.3))
    }
    /// El overlay de la sesión en este PC coge el foco y el ratón (un poco después de enseñarse).
    /// Mientras está abierto el overlay de la sesión en este PC: soltar el ratón, recuperar el foco
    /// si el juego se lo queda y decir dónde dibujar el cursor si el juego lo ha escondido.
    pub fn overlay_cursor_watch(retake: bool) -> Option<(i32, i32)> {
        use crate::win::overlay_fx as fx;
        fx::unclip();
        if retake && !fx::NOFOCUS.load(Ordering::Relaxed) && fx::foreground_is_game() {
            fx::take_focus(fx::ui_thread());
        }
        if fx::cursor_hidden() { fx::cursor_pos() } else { None }
    }
    /// (y empieza el fondo en vivo, ya con la ventana enseñada)
    pub fn overlay_take_focus(rect: Option<(i32, i32, i32, i32)>) {
        let t = crate::win::overlay_fx::ui_thread();
        if crate::win::overlay_fx::NOFOCUS.load(Ordering::Relaxed) {
            // (pantalla completa: el foco se queda en el juego; solo el fondo en vivo)
            if let Some(r) = rect {
                crate::win::overlay_fx::live_start(t, r);
            }
            return;
        }
        // (al momento: si el juego sigue delante, mantiene su pantalla completa exclusiva y la imagen
        // alterna entre él y el overlay —un parpadeo—; y otra vez un poco después, por si acaso)
        crate::win::overlay_fx::take_focus(t);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            crate::win::overlay_fx::take_focus(t);
            // (también en modo diagnóstico: si no, el fondo se quedaba congelado; las capturas de
            // diagnóstico de la sesión local ya no ven el overlay, solo el juego)
            if let Some(r) = rect {
                crate::win::overlay_fx::live_start(t, r);
            }
        });
    }
    pub fn overlay_live_stop() {
        crate::win::overlay_fx::live_stop(crate::win::overlay_fx::ui_thread());
    }
    pub fn overlay_focus_now() {
        crate::win::overlay_fx::take_focus(crate::win::overlay_fx::ui_thread());
    }
    pub fn cursor_pos() -> Option<(i32, i32)> {
        crate::win::overlay_fx::cursor_pos()
    }
    pub fn layer_set(alpha: u8, through: bool) -> bool {
        crate::win::overlay_fx::layer_set(crate::win::overlay_fx::ui_thread(), alpha, through)
    }
    pub fn diag_record(r: (i32, i32, i32, i32), what: &'static str) {
        crate::win::overlay_fx::diag_record(r, what)
    }
    pub fn set_our_hwnd(h: isize) {
        crate::win::overlay_fx::set_our_hwnd(h)
    }
    pub fn find_overlay_window(title: &str) -> Option<isize> {
        crate::win::overlay_fx::find_window(crate::win::overlay_fx::ui_thread(), title)
    }
    pub fn overlay_window_show(on: bool) {
        crate::win::overlay_fx::show(on)
    }
    pub fn overlay_is_foreground() -> bool {
        crate::win::overlay_fx::is_foreground()
    }
    pub fn place_window(r: (i32, i32, i32, i32)) {
        crate::win::overlay_fx::place(r.0, r.1, r.2, r.3)
    }
    pub fn our_rect() -> Option<(i32, i32, i32, i32)> {
        crate::win::overlay_fx::our_rect()
    }
    pub fn overlay_cursor_diag() -> String {
        crate::win::overlay_fx::cursor_diag(crate::win::overlay_fx::ui_thread())
    }
    pub fn overlay_live_take() -> Option<(usize, usize, Vec<u8>)> {
        crate::win::overlay_fx::live_take()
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
    pub fn set_layers(chat: bool, badge: bool) {
        crate::client::set_layers(chat, badge)
    }
    pub fn reload_shortcuts() {
        crate::client::reload_shortcuts()
    }
    pub fn take_copy_code() -> bool {
        crate::client::COPY_CODE_REQ.swap(false, Ordering::SeqCst)
    }
    pub fn show_flash(t: String) {
        crate::client::show_flash(t)
    }
    pub fn take_controls_request() -> bool {
        crate::client::take_controls_request()
    }
    pub fn toast(tag: &str, title: &str, body: &str, actions: &[(String, String)]) {
        let a: Vec<(&str, &str)> = actions.iter().map(|(x, y)| (x.as_str(), y.as_str())).collect();
        crate::win::toast::show(tag, title, body, &a)
    }
    pub fn toast_events() -> Vec<String> {
        crate::win::toast::take_events()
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
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                ctx.request_repaint();
            });
        }
        std::thread::Builder::new()
            .name("bandeja".into())
            .spawn(move || {
                let _ = crate::win::tray::run(
                    "Bridge;Gate",
                    || {
                        let share = crate::profile::profile_cached().sharing;
                        vec![
                            (9, if share { "Bridge;Gate · compartiendo este PC".into() } else { "Bridge;Gate · sin compartir".into() }, false),
                            (0, String::new(), false),
                            (1, "Abrir Bridge;Gate".into(), true),
                            (3, if share { "✔ Compartir este PC".into() } else { "Compartir este PC".into() }, true),
                            (0, String::new(), false),
                            (2, "Salir".into(), true),
                        ]
                    },
                    move |id| {
                        match id {
                            1 => flags.show.store(true, Ordering::SeqCst),
                            2 => flags.exit.store(true, Ordering::SeqCst),
                            3 => flags.toggle_share.store(true, Ordering::SeqCst),
                            _ => {}
                        }
                        // la ventana puede estar oculta: mostrarla para que procese la orden
                        if id != 2 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
                        } else {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                        }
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

    pub fn play_owner(join: crate::account::JoinInfo, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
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
        // (cancelado mientras conectaba: no se abre el vídeo)
        // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
        shared.lock().unwrap().running = true;
        if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
            tracing::info!("conexión cancelada: no se abre la sesión");
            shared.lock().unwrap().running = false;
            return;
        }
        let r = if crate::portatil::enabled() {
            crate::portatil::run(q.0, q.1, q.2, &q.3, conn, Some(link))
        } else {
            crate::client::run(crate::client::ClientArgs { res: q.0, fps: q.1, mbps: q.2, codec: q.3 }, conn, Some(link))
        };
        if let Err(e) = r {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
        super::wake_ui();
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
        // (cancelado mientras conectaba: no se abre el vídeo)
        // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
        shared.lock().unwrap().running = true;
        if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
            tracing::info!("conexión cancelada: no se abre la sesión");
            shared.lock().unwrap().running = false;
            return;
        }
        let r = if crate::portatil::enabled() {
            crate::portatil::run(None, 60, 15, "auto", conn, Some(link))
        } else {
            crate::client::run(crate::client::ClientArgs { res: None, fps: 60, mbps: 15, codec: "auto".into() }, conn, Some(link))
        };
        if let Err(e) = r {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
        super::wake_ui();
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
        pub fn playing_since(&self) -> Option<(String, u64)> {
            None
        }
        pub fn room_view(&self) -> Option<crate::room::RoomView> {
            None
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
        pub fn disconnect(&self) {}
    }

    /// Mac/Linux no comparten pantalla, pero sí se registran en el servidor: la cuenta, los amigos y
    /// los avisos van por esa conexión (sin ella la app se quedaba en «Conectando con el servidor…»).
    pub fn start_host(_a: Box<dyn Fn(&str, &str) -> bool + Send + Sync>) -> anyhow::Result<Host> {
        use crate::connect::{HostCtx, ServerInfo};
        let store = crate::store::Store::open()?;
        let identity = store.identity()?;
        let host_id = identity.host_id()?;
        let ctx = std::sync::Arc::new(HostCtx {
            store,
            identity,
            server: ServerInfo::default(),
            guard: Mutex::new(crate::auth::Guard::default()),
            pairing: Mutex::new(None),
            approver: Box::new(|_: &str, _: &str| false),
            on_connected: Box::new(|_| {}),
            can_connect: Box::new(|_: &str| Some(tx!("este equipo no comparte su pantalla", "this computer doesn't share its screen").to_string())),
            should_serve: Box::new(|| true),
            force_relay: false,
        });
        std::thread::Builder::new().name("servidor".into()).spawn(move || crate::connect::run_host(ctx))?;
        Ok(Host { host_id })
    }
    pub fn local_games() -> Vec<Game> {
        Vec::new()
    }
    pub fn game_status() -> crate::library::GameStatus {
        Default::default()
    }
    pub fn game_presence() -> String {
        String::new()
    }
    pub fn room_labels() -> Vec<String> {
        Vec::new()
    }

    pub fn stats_text() -> String {
        crate::portatil::stats_text()
    }
    pub fn sensitivity() -> f64 {
        crate::portatil::sensitivity()
    }
    pub fn input_paused() -> bool {
        false
    }
    pub fn set_input_paused(_on: bool) {}
    pub fn view_monitor() -> u8 {
        crate::net::VIEW_DEFAULT
    }
    pub fn take_screenshot() {
        crate::portatil::take_screenshot();
    }
    pub fn save_clip() {
        crate::portatil::save_clip();
    }
    pub fn capture_result() -> Option<(String, bool)> {
        crate::clip::last_result()
    }
    pub fn set_view_monitor(_v: u8) {}
    pub fn stretch() -> u8 {
        0
    }
    pub fn set_stretch(_v: u8) {}
    pub fn virtual_display() -> bool {
        false
    }
    pub fn set_virtual_display(_on: bool) {}
    pub fn stream_muted() -> bool {
        false
    }
    pub fn set_stream_muted(_on: bool) {}
    pub fn mic() -> bool {
        crate::portatil::mic()
    }
    pub fn forget_session() {
        crate::portatil::set_mic(false);
    }
    pub fn set_mic(on: bool) {
        crate::portatil::set_mic(on)
    }
    pub fn desktop_mouse() -> bool {
        false
    }
    pub fn set_desktop_mouse(_on: bool) {}
    pub fn set_sensitivity(k: f64) {
        crate::portatil::set_sensitivity(k)
    }
    pub fn take_overlay_request() -> bool {
        false
    }
    pub fn video_window_rect() -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn video_client_rect() -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn request_backdrop() {}
    pub fn take_backdrop() -> Option<(usize, usize, Vec<u8>)> {
        None
    }
    pub fn conn_bad() -> bool {
        false
    }

    pub fn low_quality() -> bool {
        false
    }

    pub fn set_low_quality(_on: bool) {}

    pub fn video_fullscreen() -> bool {
        false
    }
    pub fn set_video_fullscreen(_on: bool) {}
    // (el cliente portátil pinta el juego en la ventana de Puente: volver al juego = quitar el menú)
    pub fn focus_video() {
        crate::portatil::back_to_game();
    }
    pub fn focus_video_now() {
        crate::portatil::back_to_game();
    }
    pub fn set_pc_quality_own(_on: bool) {}
    pub fn pc_quality_own() -> bool {
        false
    }
    pub fn overlay_test_state() -> String {
        String::new()
    }
    pub fn overlay_test_start() {}
    pub struct Pad {
        pub player: usize,
        pub name: String,
        pub battery: Option<i32>,
        pub charging: bool,
    }
    pub fn pads() -> Vec<Pad> {
        crate::pads::pads().into_iter().map(|p| Pad { player: p.player, name: p.name, battery: p.battery, charging: p.charging }).collect()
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
    pub fn game_path(_id: &str) -> String {
        String::new()
    }
    pub fn local_overlay_request() -> bool {
        false
    }
    pub fn host_hotkeys(_on: bool) {}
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
    pub fn local_game_minimized() -> bool {
        false
    }
    pub fn local_game_fullscreen() -> bool {
        false
    }
    pub fn overlay_nofocus(_on: bool) {}
    pub fn overlay_nofocus_on() -> bool {
        false
    }
    pub fn overlay_nofocus_keys() -> Vec<egui::Event> {
        Vec::new()
    }
    pub fn screen_snapshot(_r: (i32, i32, i32, i32)) -> Option<(usize, usize, Vec<u8>)> {
        None
    }
    pub fn overlay_take_focus(_r: Option<(i32, i32, i32, i32)>) {}
    pub fn overlay_live_stop() {}
    pub fn overlay_focus_now() {}
    pub fn cursor_pos() -> Option<(i32, i32)> {
        None
    }
    pub fn layer_set(_alpha: u8, _through: bool) -> bool {
        false
    }
    pub fn diag_record(_r: (i32, i32, i32, i32), _what: &'static str) {}
    pub fn set_our_hwnd(_h: isize) {}
    pub fn find_overlay_window(_title: &str) -> Option<isize> {
        None
    }
    pub fn overlay_window_show(_on: bool) {}
    pub fn overlay_is_foreground() -> bool {
        false
    }
    pub fn place_window(_r: (i32, i32, i32, i32)) {}
    pub fn our_rect() -> Option<(i32, i32, i32, i32)> {
        None
    }
    pub fn overlay_cursor_diag() -> String {
        String::new()
    }
    pub fn overlay_live_take() -> Option<(usize, usize, Vec<u8>)> {
        None
    }
    pub fn overlay_cursor_watch(_retake: bool) -> Option<(i32, i32)> {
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
    pub fn set_layers(_chat: bool, _badge: bool) {}
    pub fn reload_shortcuts() {}
    pub fn take_copy_code() -> bool {
        false
    }
    pub fn show_flash(_t: String) {}
    pub fn take_controls_request() -> bool {
        false
    }
    pub fn toast(_tag: &str, _title: &str, _body: &str, _actions: &[(String, String)]) {}
    pub fn toast_events() -> Vec<String> {
        Vec::new()
    }
    pub fn add_custom(_exe: std::path::PathBuf, _name: String) -> anyhow::Result<()> {
        anyhow::bail!("solo funciona en Windows")
    }
    pub fn tray(_ctx: egui::Context, _flags: Arc<TrayFlags>) {}
    /// Jugar con el cliente portátil (conectar, y abrir la sesión si no se ha cancelado).
    fn play(connect: impl FnOnce(&Store) -> anyhow::Result<crate::connect::Connected>, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        let shared = link.shared.clone();
        let conn = match Store::open().and_then(|st| connect(&st)) {
            Ok(c) => c,
            Err(e) => {
                let _ = res.send(Err(format!("No se pudo conectar: {e:#}")));
                return;
            }
        };
        // (en marcha antes de avisar: si no, la ventana podía darla por acabada en ese instante)
        shared.lock().unwrap().running = true;
        if res.send(Ok(())).is_err() || shared.lock().unwrap().quit {
            tracing::info!("conexión cancelada: no se abre la sesión");
            shared.lock().unwrap().running = false;
            return;
        }
        if let Err(e) = crate::portatil::run(q.0, q.1, q.2, &q.3, conn, Some(link)) {
            shared.lock().unwrap().error = Some(format!("{e:#}"));
        }
        shared.lock().unwrap().running = false;
        super::wake_ui();
    }
    pub fn play_owner(join: crate::account::JoinInfo, q: (Option<(u32, u32)>, u32, u32, String), link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        play(|st| crate::connect::connect_owner(st, &crate::connect::ServerInfo::default(), &join), q, link, res)
    }
    pub fn play_guest(join: crate::account::JoinInfo, via: crate::account::GuestVia, link: UiLink, res: mpsc::Sender<Result<(), String>>) {
        play(|st| crate::connect::connect_guest(st, &crate::connect::ServerInfo::default(), &join, &via), (None, 60, 15, "auto".into()), link, res)
    }
    pub fn autostart_enabled() -> bool {
        false
    }
    pub fn service_enabled() -> bool {
        false
    }
    pub fn set_service(_on: bool) {}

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

// ---------------------------------------------------------------- autoprueba: capturas de la ventana

fn capture_mode() -> bool {
    std::env::var_os("PUENTE_CAPTURAS").is_some()
}

#[derive(Clone, Copy, Debug)]
enum Shot {
    Menu,
    Home,
    Profile,
    Hosts,
    Settings,
    Help,
    Clients,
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
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Bridge;Gate").with_icon(app_icon()).with_inner_size([1180.0, 760.0]), ..Default::default() };
    let tray = Arc::new(TrayFlags::default());
    eframe::run_native(
        "Puente",
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            let mut a = App::new(&cc.egui_ctx, tray);
            use Shot::*;
            let mut shots: Vec<(Shot, bool, bool)> = [Menu, Home, Profile, Hosts, Clients, Settings, Help, Remote, Overlay, Friends, LocalOverlay, Controls].iter().map(|&s| (s, false, false)).collect();
            shots.extend([Menu, Home, Hosts, Settings, Remote, Overlay, Friends].iter().map(|&s| (s, true, true)));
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
        let g = |id: &str, name: &str, played: u64| Game { id: id.into(), name: name.into(), source: "Steam".into(), fav: false, played, last: crate::store::now_secs().saturating_sub(86400 * 2), emus: vec![] };
        let games = vec![g("custom:10", "Neon Drift", 123 * 3600), g("custom:11", "Hollow Peaks", 40 * 3600), g("custom:12", "Grid Zero", 300 * 3600), g("custom:13", "Star Courier", 0), g("custom:14", "Paper Moon", 15 * 3600)];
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
            multi_max: 8,
            schedule: Some((17, 22)),
            days: Vec::new(),
            week: None,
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
            s.status = crate::library::GameStatus { state: "jugando".into(), name: "Neon Drift".into(), msg: String::new(), desk: String::new() };
            let mv = |id: u32, user: &str, device: &str, admin: bool, keyboard: bool, wants: bool| crate::room::MemberView { id, user: user.into(), device: device.into(), admin, keyboard, wants_keyboard: wants, pcs: if id == 1 { 2 } else { 1 }, spectator: id == 3, muted: false, slot: if id == 3 { 0 } else { id as u8 }, wants_play: id == 3, queued: 0, ..Default::default() };
            s.room = Some(crate::room::RoomView {
                you: 1,
                members: vec![mv(1, "Nova", "PORTATIL", true, true, false), mv(2, "Marc", "PC-MARC", false, false, true), mv(3, "Laia", "SOBREMESA", false, false, false)],
                max: 4,
                closed: false,
                pads_locked: false,
                ps4_extra: 0,
                guests_launch: false,
                others_invite: true,
                max_spectators: 4,
                vote: Some(crate::room::VoteView { text: "cambiar a «Paper Moon»".into(), kind: Some(crate::room::VoteKind::Game { id: "custom:14".into(), name: "Paper Moon".into() }), by: "Marc".into(), yes: 1, no: 0, needed: 2, secs_left: 21, mine: None }),
                last_vote: None,
                last_vote_kind: None,
                status: "jugando".into(),
                game: "Neon Drift".into(),
                picked: String::new(),
                reserved: vec![(3, "Pau".into(), 95)],
                orders: true,
            });
            s.join_asks = vec![(9, "Pau · PC-PAU".into(), std::time::Instant::now())];
            s.chat = vec![(1, "Marc".into(), "¿Una partida más?".into()), (2, "nova-PORTATIL".into(), "Venga, la última".into())];
            s.speaking.insert(2, std::time::Instant::now() + Duration::from_secs(3600));
        }
        self.shared = Some(sh);
        self.connected_to = Some("PC del salón".into());
        self.last_host = Some(0);
        self.play_started = std::time::Instant::now().checked_sub(Duration::from_secs(21 * 60)).map(|t| ("Neon Drift".to_string(), t));
        // amigos de ejemplo
        use puente_proto::{AccountInfo, DeviceInfo, FriendInfo};
        let dev = |id: &str, label: &str, online: bool, status: &str| DeviceInfo { id: id.into(), label: label.into(), online, status: status.into(), wake: false };
        let id = crate::store::Identity::generate().unwrap();
        let join = crate::account::JoinInfo::new(&id, "PC-MARC", "Paper Moon").unwrap();
        crate::account::set_example(
            AccountInfo {
                name: Some("nova".into()),
                devices: vec![dev("A", "PORTATIL", true, ""), dev("B", "PC-SALON", false, "")],
                friends: vec![
                    FriendInfo { name: "marc".into(), devices: vec![dev("C", "PC-MARC", true, r#"{"game":"Paper Moon","players":2,"max":4}"#)] },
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
                Shot::Menu => Screen::Menu,
                Shot::Home => Screen::Home,
                Shot::Profile => Screen::Profile,
                Shot::Hosts => Screen::Hosts,
                Shot::Settings => Screen::Settings(3),
                Shot::Help => Screen::Settings(6),
                Shot::Clients => Screen::Clients,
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
                    self.ctl = Some(CtlEdit { game: "Brawlhalla".into(), choice, info: Arc::new(Mutex::new(Some(Some(info)))), wait: None, mods: egui::Modifiers::NONE, saved: false });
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
    /// Olvida lo de la sala de la sesión anterior (juego elegido, pantalla, tiempos).
    fn forget_session_state(&mut self) {
        backend::forget_session();
        self.p5_salon = None;
        self.p5_salon_game = None;
        self.p5_salon_since = None;
        self.p5_sala = None;
        self.play_started = None;
    }

    /// Entrar como invitado a la partida de otro PC.
    fn join_guest(&mut self, join: crate::account::JoinInfo, via: crate::account::GuestVia) {
        // (nada de la sesión anterior: si no, al volver se buscaba el juego que había antes)
        self.leave_current();
        self.forget_session_state();
        self.p5_solo = None;
        self.p5_launch_after = None;
        let shared: Shared = Arc::new(Mutex::new(LibShared::default()));
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        let link = UiLink { cmds: cmd_rx, shared: shared.clone() };
        self.connected_to = Some(if join.pc.is_empty() { join.host.clone() } else { join.pc.clone() });
        self.reconnecting = false;
        self.handover_until = None;
        self.reconnect_at = None;
        self.last_host = None;
        self.own_target = None;
        self.session_pw.clear(); // (sin reconexión automática como invitado)
        self.user_quit = false;
        let sh = shared.clone();
        let old = self.leaving.take();
        std::thread::Builder::new()
            .name("sesion".into())
            .spawn(move || {
                if !countdown(&sh) {
                    return;
                }
                wait_closed(old);
                backend::play_guest(join, via, link, res_tx)
            })
            .ok();
        self.shared = Some(shared);
        self.cmd_tx = Some(cmd_tx);
        self.remote_tex_old.push((5, std::mem::take(&mut self.remote_tex)));
        self.conn = Conn::Connecting(res_rx);
        self.joining_guest = true;
        self.connect_started = Some(std::time::Instant::now());
        crate::account::set_message(&tx!("Entrando en la sala…", "Joining the room…"), false);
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
                ui.heading("Bridge;Gate");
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

/// Editor de controles abierto.
struct CtlEdit {
    game: String,
    choice: crate::controls::Choice,
    info: Arc<Mutex<Option<Option<crate::controls::GameInfo>>>>,
    wait: Option<Wait>,
    mods: egui::Modifiers,
    saved: bool,
}

/// Qué tecla se espera en el editor de controles.
#[derive(Clone, Copy, PartialEq)]
enum Wait {
    Out(crate::controls::Out),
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

/// Lo que se pide para la carátula de un juego de la cuenta («steam#ID#nombre», «url#…#nombre» o el
/// nombre); None si es un juego de este PC (va por su ID).
fn account_cover_req(g: &Game) -> Option<String> {
    let raw = g.id.strip_prefix("cuenta:")?;
    let n = g.name.replace('#', " ");
    Some(if let Some(app) = raw.strip_prefix("steam:") {
        format!("steam#{app}#{n}")
    } else if let Some(u) = raw.strip_prefix("epic:").and_then(crate::epic::cover_url) {
        format!("url#{}#{n}", u.replace('#', ""))
    } else {
        n
    })
}

/// Registro de rendimiento: cada 20 s, fotogramas por segundo reales y CPU por fotograma de la
/// pantalla en la que se está (para ver en el PC del usuario qué pantalla va lenta).
fn perf_log(screen: &str, cpu_ms: f32) {
    struct P {
        screen: String,
        t0: std::time::Instant,
        frames: u32,
        cpu: f32,
        worst: f32,
    }
    static S: std::sync::Mutex<Option<P>> = std::sync::Mutex::new(None);
    let mut g = S.lock().unwrap();
    let p = g.get_or_insert_with(|| P { screen: screen.to_string(), t0: std::time::Instant::now(), frames: 0, cpu: 0.0, worst: 0.0 });
    let el = p.t0.elapsed().as_secs_f32();
    if p.screen != screen || el >= 20.0 {
        // (solo si se ha estado un rato y repintando: con la ventana quieta egui no pinta)
        // (y solo si va lenta: con la ventana abierta todo el día, esto llenaba el registro)
        if el >= 3.0 && p.frames >= 30 && (p.cpu / p.frames as f32 > 8.0 || p.worst > 100.0) {
            tracing::info!("rendimiento: {} · {:.0} fps · CPU {:.1} ms/fotograma (peor {:.0} ms) · {} fotogramas en {:.0} s", p.screen, p.frames as f32 / el, p.cpu / p.frames as f32, p.worst, p.frames, el);
        }
        *p = P { screen: screen.to_string(), t0: std::time::Instant::now(), frames: 0, cpu: 0.0, worst: 0.0 };
    }
    p.frames += 1;
    p.cpu += cpu_ms;
    p.worst = p.worst.max(cpu_ms);
}

/// Carátula por nombre («steam#ID#nombre» / «url#dirección#nombre»: primero por número o imagen
/// oficial; si no, catálogo de Puente y tiendas).
fn name_cover_fetch(name: &str) -> Option<Vec<u8>> {
    let mut parts = name.splitn(3, '#');
    let (kind, val, plain) = match (parts.next(), parts.next(), parts.next()) {
        (Some(k), Some(v), Some(n)) if k == "steam" || k == "url" => (k, v, n),
        _ => ("", "", name),
    };
    let first = match kind {
        "steam" => crate::profile::steam_cover_id(val),
        "url" => crate::profile::url_cover(val),
        _ => None,
    };
    first.or_else(|| crate::profile::catalog_cover(plain, &[]).or_else(|| crate::profile::store_cover(plain)).map(|c| crate::profile::fit_vertical(&c)))
}

/// Cola de carátulas atendida por varios hilos; lo último pedido va primero (la pantalla que se
/// está viendo), y lo que ya está en cola no se repite aunque se pida en cada fotograma.
pub(crate) struct CoverPool {
    q: Mutex<(std::collections::VecDeque<(String, String)>, std::collections::HashSet<String>)>,
    cv: std::sync::Condvar,
}

impl CoverPool {
    fn start(name: &str, threads: usize, out: Arc<Mutex<HashMap<String, Option<Vec<u8>>>>>, ctx: egui::Context, fetch: fn(&str) -> Option<Vec<u8>>) -> Arc<Self> {
        let pool = Arc::new(Self { q: Mutex::new(Default::default()), cv: std::sync::Condvar::new() });
        for i in 0..threads {
            let (p, out, ctx) = (pool.clone(), out.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name(format!("{name}-{i}")).spawn(move || {
                loop {
                    let (key, req) = {
                        let mut g = p.q.lock().unwrap();
                        loop {
                            if let Some(x) = g.0.pop_front() {
                                break x;
                            }
                            g = p.cv.wait(g).unwrap();
                        }
                    };
                    let c = fetch(&req);
                    out.lock().unwrap().insert(key.clone(), c);
                    p.q.lock().unwrap().1.remove(&key);
                    ctx.request_repaint();
                }
            });
        }
        pool
    }

    /// Pide una carátula (`key` para el resultado, `req` lo que se busca).
    fn ask(&self, key: &str, req: &str) {
        let mut g = self.q.lock().unwrap();
        if !g.1.insert(key.to_string()) {
            return;
        }
        g.0.push_front((key.to_string(), req.to_string()));
        drop(g);
        self.cv.notify_one();
    }
}
