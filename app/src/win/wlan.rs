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
            let on = BOOL(1);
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
            }
            WlanFreeMemory(list as *const _);
            if done == 0 {
                let _ = WlanCloseHandle(handle, None);
                return None;
            }
            info!("Wi-Fi en modo media streaming ({done} adaptador/es)");
            Some(Self { handle })
        }
    }
}

impl Drop for StreamingMode {
    fn drop(&mut self) {
        unsafe {
            let _ = WlanCloseHandle(self.handle, None);
        }
    }
}
