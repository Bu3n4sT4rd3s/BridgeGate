//! Notificaciones de Windows (las del centro de actividades) con botones: «X quiere jugar en tu
//! PC» [Aceptar] [Rechazar], invitaciones [Unirme], etc. Puente no es una app de la tienda: se
//! registra su identificador en HKCU (AppUserModelId) y los clics se reciben mientras Puente está
//! abierto (cada botón deja un texto en la cola; la ventana lo atiende).

use std::sync::{Mutex, mpsc};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::TypedEventHandler,
    UI::Notifications::{ToastActivatedEventArgs, ToastNotification, ToastNotificationManager},
    core::{HSTRING, IInspectable, Interface},
};

const AUMID: &str = "Puente.App";

/// Botones pulsados (su `arguments`), pendientes de atender.
static EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WORKER: Mutex<Option<mpsc::Sender<Toast>>> = Mutex::new(None);

struct Toast {
    tag: String,
    title: String,
    body: String,
    actions: Vec<(String, String)>,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Registra Puente para poder enseñar notificaciones (una vez; no pide permisos).
fn register() {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegSetValueExW};
    let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{AUMID}"));
    unsafe {
        let mut h = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &key, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None).is_ok() {
            let name: Vec<u16> = "Bridge;Gate".encode_utf16().chain([0]).collect();
            let bytes = std::slice::from_raw_parts(name.as_ptr() as *const u8, name.len() * 2);
            let _ = RegSetValueExW(h, &HSTRING::from("DisplayName"), None, REG_SZ, Some(bytes));
            let _ = RegCloseKey(h);
        }
    }
}

fn show_now(t: &Toast, keep: &mut Vec<ToastNotification>) -> windows::core::Result<()> {
    let mut xml = format!(
        "<toast launch=\"show\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual>",
        esc(&t.title),
        esc(&t.body)
    );
    if !t.actions.is_empty() {
        xml += "<actions>";
        for (arg, label) in &t.actions {
            xml += &format!("<action content=\"{}\" arguments=\"{}\" activationType=\"foreground\"/>", esc(label), esc(arg));
        }
        xml += "</actions>";
    }
    xml += "</toast>";
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    let _ = toast.SetTag(&HSTRING::from(t.tag.chars().take(60).collect::<String>()));
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(|_, args| {
        if let Some(a) = args.as_ref() {
            if let Ok(e) = a.cast::<ToastActivatedEventArgs>() {
                if let Ok(arg) = e.Arguments() {
                    EVENTS.lock().unwrap().push(arg.to_string());
                }
            }
        }
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(AUMID))?.Show(&toast)?;
    // (se guardan para que sigan recibiendo los clics)
    keep.push(toast);
    if keep.len() > 30 {
        keep.remove(0);
    }
    Ok(())
}

/// Enseña una notificación. `actions` = (texto que llega al pulsar, etiqueta del botón).
/// `tag` identifica la notificación (una nueva con el mismo tag sustituye a la anterior).
pub fn show(tag: &str, title: &str, body: &str, actions: &[(&str, &str)]) {
    let mut w = WORKER.lock().unwrap();
    if w.is_none() {
        let (tx, rx) = mpsc::channel::<Toast>();
        std::thread::Builder::new()
            .name("avisos".into())
            .spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
                }
                register();
                let mut keep = Vec::new();
                for t in rx {
                    if let Err(e) = show_now(&t, &mut keep) {
                        tracing::warn!("aviso de Windows: {e}");
                    }
                }
            })
            .ok();
        *w = Some(tx);
    }
    if let Some(tx) = w.as_ref() {
        let _ = tx.send(Toast { tag: tag.into(), title: title.into(), body: body.into(), actions: actions.iter().map(|(a, l)| (a.to_string(), l.to_string())).collect() });
    }
}

/// Botones pulsados desde la última vez.
pub fn take_events() -> Vec<String> {
    std::mem::take(&mut *EVENTS.lock().unwrap())
}
