//! Ajustes del puntero de Windows (velocidad y «mejorar la precisión»). El PC2 adopta durante la
//! sesión los del PC1, así el ratón se siente igual que en el PC1 (sin guardarlos: al acabar, los
//! suyos vuelven).

use windows::Win32::UI::WindowsAndMessaging::{SPI_GETMOUSE, SPI_GETMOUSESPEED, SPI_SETMOUSE, SPI_SETMOUSESPEED, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};

/// [velocidad 1-20, umbral1, umbral2, aceleración 0-2]
pub fn get() -> Option<[u8; 4]> {
    unsafe {
        let mut speed = 0u32;
        let mut m = [0i32; 3];
        SystemParametersInfoW(SPI_GETMOUSESPEED, 0, Some(&mut speed as *mut u32 as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        SystemParametersInfoW(SPI_GETMOUSE, 0, Some(m.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        Some([speed.clamp(1, 20) as u8, m[0].clamp(0, 255) as u8, m[1].clamp(0, 255) as u8, m[2].clamp(0, 2) as u8])
    }
}

/// Aplica sin guardar en el perfil (temporal).
pub fn set(v: [u8; 4]) {
    unsafe {
        let mut m = [v[1] as i32, v[2] as i32, v[3] as i32];
        let _ = SystemParametersInfoW(SPI_SETMOUSESPEED, 0, Some(v[0].clamp(1, 20) as usize as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let _ = SystemParametersInfoW(SPI_SETMOUSE, 0, Some(m.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

/// Los ajustes de verdad de este PC y cuántas sesiones tienen puestos los suyos: con dos jugadores,
/// el segundo apuntaba como «originales» los del primero y se quedaban puestos.
static ORIGINAL: std::sync::Mutex<Option<([u8; 4], u32)>> = std::sync::Mutex::new(None);

/// Mientras exista, el ratón del PC2 va con los ajustes del PC1; al soltarlo, vuelven los suyos.
pub struct Adopted(());

impl Adopted {
    pub fn new(pc1: [u8; 4]) -> Option<Self> {
        let mut g = ORIGINAL.lock().unwrap();
        let original = get()?;
        g.get_or_insert((original, 0)).1 += 1;
        if original != pc1 {
            tracing::info!("ratón: uso los ajustes del PC1 (velocidad {} → {}, precisión {} → {})", original[0], pc1[0], original[3] > 0, pc1[3] > 0);
            set(pc1);
        }
        Some(Self(()))
    }
}

impl Drop for Adopted {
    fn drop(&mut self) {
        let mut g = ORIGINAL.lock().unwrap();
        if let Some((v, n)) = g.as_mut() {
            *n -= 1;
            if *n == 0 {
                set(*v);
                *g = None;
            }
        }
    }
}
