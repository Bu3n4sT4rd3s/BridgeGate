//! Modo "media streaming" de la Wi-Fi (lo usa también Moonlight): mientras está activo, Windows
//! reduce los escaneos de redes en segundo plano, que provocan picos de 50-100 ms cada pocos segundos.
//! Se desactiva solo al cerrar el manejador (al terminar la sesión).

use tracing::{debug, info};
use windows::core::BOOL;
use windows::Win32::{
    Foundation::HANDLE,
    NetworkManagement::WiFi::*,
};

pub struct StreamingMode {
    handle: HANDLE,
    /// Ahorro de energía de la Wi-Fi en el plan de Windows antes de la sesión (corriente, batería).
    power: Option<(windows::core::GUID, u32, u32)>,
}

// «Configuración del adaptador inalámbrico» → «Modo de ahorro de energía» (0 = máximo rendimiento).
// Con batería viene en ahorro medio: la tarjeta duerme entre balizas del router y retiene los
// paquetes 100-900 ms (en los registros: botones del mando que llegan juntos y tarde, y tirones).
const WIFI_SUB: windows::core::GUID = windows::core::GUID::from_u128(0x19cbb8fa_5279_450e_9fac_8a3d5fedd0c1);
const WIFI_SAVE: windows::core::GUID = windows::core::GUID::from_u128(0x12bbebe6_58d6_4636_95bb_3217ef867c1a);

/// Lo que había, apuntado mientras está cambiado: si Puente muere a mitad, la próxima vez se
/// devuelve (si no, quedaba quitado para siempre y el portátil gastaba más batería).
fn saved_file() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Puente").join("wifi_energia.txt"))
}

fn restore_left() {
    let Some(f) = saved_file() else { return };
    let Ok(t) = std::fs::read_to_string(&f) else { return };
    let v: Vec<&str> = t.split_whitespace().collect();
    if let [g, ac, dc] = v[..]
        && let (Ok(g), Ok(ac), Ok(dc)) = (u128::from_str_radix(g, 16), ac.parse(), dc.parse())
    {
        info!("Wi-Fi: se devuelve el ahorro de energía que quitó una sesión que no acabó bien (corriente {ac}, batería {dc})");
        power_restore((windows::core::GUID::from_u128(g), ac, dc));
    }
    let _ = std::fs::remove_file(f);
}

/// Pone la Wi-Fi a máximo rendimiento en el plan activo; devuelve lo que había para dejarlo igual.
fn power_max() -> Option<(windows::core::GUID, u32, u32)> {
    use windows::Win32::System::Power::*;
    restore_left();
    unsafe {
        let mut p: *mut windows::core::GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).0 != 0 || p.is_null() {
            return None;
        }
        let scheme = *p;
        let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(p as _)));
        let (mut ac, mut dc) = (0u32, 0u32);
        if PowerReadACValueIndex(None, Some(&scheme), Some(&WIFI_SUB), Some(&WIFI_SAVE), &mut ac).0 != 0 {
            return None;
        }
        if PowerReadDCValueIndex(None, Some(&scheme), Some(&WIFI_SUB), Some(&WIFI_SAVE), &mut dc) != 0 {
            return None;
        }
        if ac == 0 && dc == 0 {
            info!("Wi-Fi: el plan de energía ya la tiene a máximo rendimiento");
            return None;
        }
        if let Some(f) = saved_file() {
            let _ = std::fs::write(f, format!("{:032x} {ac} {dc}", scheme.to_u128()));
        }
        let _ = PowerWriteACValueIndex(None, &scheme, Some(&WIFI_SUB), Some(&WIFI_SAVE), 0);
        let _ = PowerWriteDCValueIndex(None, &scheme, Some(&WIFI_SUB), Some(&WIFI_SAVE), 0);
        let r = PowerSetActiveScheme(None, Some(&scheme));
        info!("Wi-Fi: ahorro de energía quitado durante la sesión (antes: corriente {ac}, batería {dc}; {})", if r.0 == 0 { "ok" } else { "Windows no lo acepta" });
        Some((scheme, ac, dc))
    }
}

fn power_restore((scheme, ac, dc): (windows::core::GUID, u32, u32)) {
    use windows::Win32::System::Power::*;
    unsafe {
        let _ = PowerWriteACValueIndex(None, &scheme, Some(&WIFI_SUB), Some(&WIFI_SAVE), ac);
        let _ = PowerWriteDCValueIndex(None, &scheme, Some(&WIFI_SUB), Some(&WIFI_SAVE), dc);
        // (volver a activarlo aplica el cambio; si entretanto se ha elegido otro plan, ese se queda)
        let mut p: *mut windows::core::GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut p).0 == 0 && !p.is_null() {
            let now = *p;
            let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(p as _)));
            if now == scheme {
                let _ = PowerSetActiveScheme(None, Some(&scheme));
            }
        }
    }
    if let Some(f) = saved_file() {
        let _ = std::fs::remove_file(f);
    }
}

/// (prueba) Apunta en el registro cuándo Windows busca redes y cómo está la conexión (canal y señal;
/// nunca el nombre de la red), para casarlo con los parones.
fn watch(handle: HANDLE, guid: windows::core::GUID) {
    unsafe extern "system" fn cb(d: *mut L2_NOTIFICATION_DATA, _: *mut std::ffi::c_void) {
        if let Some(d) = unsafe { d.as_ref() } {
            info!("Wi-Fi aviso: origen {:#x} código {}", d.NotificationSource.0, d.NotificationCode);
            crate::client::test_net_event(d.NotificationSource.0 as u64, d.NotificationCode as u64);
        }
    }
    unsafe {
        // (8 = ACM: búsquedas y conexiones; 16 = MSM: señal, itinerancia…)
        let r = WlanRegisterNotification(handle, WLAN_NOTIFICATION_SOURCES(8 | 16), false, Some(cb), None, None, None);
        info!("Wi-Fi: avisos de búsqueda: {}", if r == 0 { "ok" } else { "no" });
    }
    let h = handle.0 as usize;
    std::thread::spawn(move || {
        let query = |op: WLAN_INTF_OPCODE| -> Option<Vec<u8>> {
            let (mut n, mut p) = (0u32, std::ptr::null_mut());
            unsafe {
                if WlanQueryInterface(HANDLE(h as *mut _), &guid, op, None, &mut n, &mut p, None) != 0 || p.is_null() {
                    return None;
                }
                let v = std::slice::from_raw_parts(p as *const u8, n as usize).to_vec();
                WlanFreeMemory(p);
                Some(v)
            }
        };
        // (hasta que se cierre el manejador al terminar la sesión)
        while let Some(v) = query(wlan_intf_opcode_rssi) {
            let num = |v: Option<Vec<u8>>| v.and_then(|v| v.get(..4).map(|b| i32::from_le_bytes(b.try_into().unwrap())));
            let (rssi, ch, scan) = (num(Some(v)), num(query(wlan_intf_opcode_channel_number)), num(query(wlan_intf_opcode_background_scan_enabled)));
            info!("Wi-Fi estado: señal {rssi:?} dBm · canal {ch:?} · búsqueda en segundo plano {scan:?}");
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    });
}

impl StreamingMode {
    pub fn enable() -> Option<Self> {
        unsafe {
            let mut version = 0u32;
            let mut handle = HANDLE::default();
            if WlanOpenHandle(2, None, &mut version, &mut handle) != 0 {
                debug!("sin servicio Wi-Fi (equipo por cable)");
                return None;
            }
            let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(handle, None, &mut list) != 0 || list.is_null() {
                let _ = WlanCloseHandle(handle, None);
                return None;
            }
            let n = (*list).dwNumberOfItems as usize;
            let items = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), n);
            let (on, off) = (BOOL(1), BOOL(0));
            let mut done = 0;
            for it in items {
                let r = WlanSetInterface(
                    handle,
                    &it.InterfaceGuid,
                    wlan_intf_opcode_media_streaming_mode,
                    std::mem::size_of::<BOOL>() as u32,
                    &on as *const _ as *const _,
                    None,
                );
                if r == 0 {
                    done += 1;
                }
                // (sin escaneos de redes en segundo plano mientras dure: cada uno corta la Wi-Fi un rato)
                let r2 = WlanSetInterface(
                    handle,
                    &it.InterfaceGuid,
                    wlan_intf_opcode_background_scan_enabled,
                    std::mem::size_of::<BOOL>() as u32,
                    &off as *const _ as *const _,
                    None,
                );
                info!("Wi-Fi: búsqueda de redes en segundo plano desactivada: {}", if r2 == 0 { "ok".into() } else { format!("Windows no lo acepta ({r2})") });
                if std::env::var_os("PUENTE_PRUEBA_LATIDO").is_some() {
                    watch(handle, it.InterfaceGuid);
                }
            }
            WlanFreeMemory(list as *const _);
            if done == 0 {
                let _ = WlanCloseHandle(handle, None);
                return None;
            }
            info!("Wi-Fi en modo media streaming ({done} adaptador/es)");
            Some(Self { handle, power: power_max() })
        }
    }
}

impl Drop for StreamingMode {
    fn drop(&mut self) {
        if let Some(p) = self.power.take() {
            power_restore(p);
        }
        unsafe {
            let _ = WlanCloseHandle(self.handle, None);
        }
    }
}
