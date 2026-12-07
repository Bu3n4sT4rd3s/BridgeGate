//! Encendido a distancia en el PC2 (Windows): analizar si la placa base y la tarjeta de red lo
//! permiten, prepararlo (como administrador) y abrir el puerto en el router (UPnP).
//!
//! Lo que Windows no deja ver es la BIOS (Wake on LAN, ErP): se da la guía para la marca de la
//! placa y la prueba de encendido lo confirma de verdad.

use serde::{Deserialize, Serialize};
use std::os::windows::process::CommandExt;
use tracing::{info, warn};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Adapter {
    pub name: String,
    pub desc: String,
    pub wifi: bool,
    pub up: bool,
    pub mac: String,
    /// Windows: «despertar con paquete mágico».
    pub magic: Option<bool>,
    /// El driver tiene opción de encender desde apagado (S5) y cómo está.
    pub s5: Option<(String, String)>,
    /// Ahorro de energía que suele impedirlo (EEE / Green Ethernet) activado.
    pub eee_on: bool,
    /// Windows deja que despierte el PC (powercfg).
    pub armed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Report {
    pub board: String,
    pub board_vendor: String,
    pub bios: String,
    pub adapters: Vec<Adapter>,
    /// Inicio rápido de Windows (apagar = hibernar el núcleo).
    pub fast_startup: Option<bool>,
    /// Estados de suspensión disponibles (powercfg /a).
    pub sleep: Vec<String>,
    /// Router: nombre, puerto abierto, IP pública según el router, error.
    pub router: String,
    pub router_ok: bool,
    pub cgnat: bool,
}

fn ps(script: &str) -> String {
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8\n{script}")])
        .creation_flags(NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

const ANALYZE: &str = r#"
$ErrorActionPreference='SilentlyContinue'
$b = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bi = Get-CimInstance Win32_BIOS | Select-Object -First 1
$armed = (powercfg /devicequery wake_armed) -join "`n"
$ad = @()
foreach ($a in Get-NetAdapter -Physical) {
  $pm = Get-NetAdapterPowerManagement -Name $a.Name
  $adv = Get-NetAdapterAdvancedProperty -Name $a.Name -AllProperties
  $s5 = $adv | Where-Object { $_.RegistryKeyword -match 'S5WakeOnLan|WakeFromS5|WakeOnLanFromS5|ShutdownWake|PowerOffWake|EnablePME' -or $_.DisplayName -match 'Shutdown Wake|apagado|Power Off|S5|PME' } | Select-Object -First 1
  $eee = $adv | Where-Object { $_.RegistryKeyword -match '^\*?EEE$|AdvancedEEE|EnableGreenEthernet|GreenEthernet|PowerSavingMode|GigaLite' -and $_.RegistryValue -ne '0' -and $_.RegistryValue -ne $null }
  $ad += [pscustomobject]@{
    name=$a.Name; desc=$a.InterfaceDescription; wifi=($a.PhysicalMediaType -match '802.11' -or $a.InterfaceDescription -match 'Wi-?Fi|Wireless|WLAN|802.11');
    up=($a.Status -eq 'Up'); mac=$a.MacAddress;
    magic=$(if ($pm -and $pm.WakeOnMagicPacket -ne $null) { [string]$pm.WakeOnMagicPacket } else { $m = $adv | Where-Object { $_.RegistryKeyword -eq '*WakeOnMagicPacket' } | Select-Object -First 1; if ($m) { [string]$m.RegistryValue } else { '' } });
    s5n=$(if ($s5) { $s5.DisplayName } else { '' }); s5v=$(if ($s5) { $s5.DisplayValue } else { '' });
    eee=[bool]$eee; armed=($armed -match [regex]::Escape($a.InterfaceDescription))
  }
}
$fs = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Power').HiberbootEnabled
$sl = (powercfg /a) -join "`n"
[pscustomobject]@{ board=$b.Product; vendor=$b.Manufacturer; bios=("" + $bi.Manufacturer + " " + $bi.SMBIOSBIOSVersion); fs=$fs; sleep=$sl; ad=$ad } | ConvertTo-Json -Depth 4 -Compress
"#;

/// Analiza el PC (unos segundos: PowerShell). No necesita administrador.
pub fn analyze() -> Report {
    let out = ps(ANALYZE);
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap_or_default();
    let s = |x: &serde_json::Value| x.as_str().unwrap_or("").trim().to_string();
    let mut r = Report { board: s(&v["board"]), board_vendor: s(&v["vendor"]), bios: s(&v["bios"]), ..Default::default() };
    r.fast_startup = v["fs"].as_i64().map(|x| x == 1);
    // powercfg /a: primera parte = disponibles (hasta la línea «no están disponibles»)
    let sl = s(&v["sleep"]);
    let avail = sl.split(|c| c == '\n').take_while(|l| !l.to_lowercase().contains("no est") && !l.to_lowercase().contains("not available")).collect::<Vec<_>>().join("\n");
    for (k, name) in [("(S3)", "suspensión (S3)"), ("(S4)", "hibernación (S4)"), ("(S0", "espera moderna (S0)")] {
        if avail.contains(k) {
            r.sleep.push(name.into());
        }
    }
    let ads = match &v["ad"] {
        serde_json::Value::Array(a) => a.clone(),
        o @ serde_json::Value::Object(_) => vec![o.clone()],
        _ => vec![],
    };
    for a in ads {
        let magic = match s(&a["magic"]).as_str() {
            // (la clase de Windows es booleana: «True»; a veces sale como enumerado o como 1/0)
            "Enabled" | "True" | "true" | "1" | "2" => Some(true),
            "Disabled" | "False" | "false" | "0" => Some(false),
            _ => None,
        };
        let s5n = s(&a["s5n"]);
        r.adapters.push(Adapter {
            name: s(&a["name"]),
            desc: s(&a["desc"]),
            wifi: a["wifi"].as_bool().unwrap_or(false),
            up: a["up"].as_bool().unwrap_or(false),
            mac: s(&a["mac"]),
            magic,
            s5: (!s5n.is_empty()).then(|| (s5n, s(&a["s5v"]))),
            eee_on: a["eee"].as_bool().unwrap_or(false),
            armed: a["armed"].as_bool().unwrap_or(false),
        });
    }
    r
}

/// Prepara la tarjeta de red para despertar el PC (como administrador: `puente --encendido-preparar`).
/// Devuelve lo que ha hecho (para el registro).
pub fn prepare_admin() -> String {
    let script = r#"
$ErrorActionPreference='SilentlyContinue'
$log=@()
foreach ($a in Get-NetAdapter -Physical) {
  Set-NetAdapterPowerManagement -Name $a.Name -WakeOnMagicPacket Enabled -ArpOffload Enabled -NSOffload Enabled -NoRestart
  $log += "$($a.Name): despertar con paquete mágico"
  foreach ($p in Get-NetAdapterAdvancedProperty -Name $a.Name -AllProperties) {
    $k = $p.RegistryKeyword
    if ($k -match '^\*WakeOnMagicPacket$|S5WakeOnLan|WakeFromS5|WakeOnLanFromS5|ShutdownWake|PowerOffWake|^EnablePME$|^\*ModernStandbyWoLMagicPacket$') {
      if ($p.ValidRegistryValues -contains '1') { Set-NetAdapterAdvancedProperty -Name $a.Name -RegistryKeyword $k -RegistryValue 1 -NoRestart; $log += "$($a.Name): $($p.DisplayName) = activado" }
    }
    if ($k -match '^\*EEE$|AdvancedEEE|EnableGreenEthernet|GreenEthernet|PowerSavingMode|GigaLite') {
      if ($p.ValidRegistryValues -contains '0') { Set-NetAdapterAdvancedProperty -Name $a.Name -RegistryKeyword $k -RegistryValue 0 -NoRestart; $log += "$($a.Name): $($p.DisplayName) = desactivado" }
    }
  }
  powercfg /deviceenablewake "$($a.InterfaceDescription)" | Out-Null
  $log += "$($a.Name): Windows le deja despertar el PC"
}
$log -join "`n"
"#;
    let out = ps(script);
    info!("encendido: preparado como administrador:\n{}", out.trim());
    out
}

/// Pide permiso de administrador y prepara (lanza `puente --encendido-preparar`). Espera a que acabe.
pub fn prepare() -> bool {
    use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::core::{HSTRING, PCWSTR, w};
    let Ok(exe) = std::env::current_exe() else { return false };
    let file = HSTRING::from(exe.as_os_str());
    let args = HSTRING::from("--encendido-preparar");
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: 0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut sei).is_err() {
            warn!("encendido: no se ha dado permiso de administrador");
            return false;
        }
        if !sei.hProcess.is_invalid() {
            windows::Win32::System::Threading::WaitForSingleObject(sei.hProcess, 60_000);
            let _ = windows::Win32::Foundation::CloseHandle(sei.hProcess);
        }
    }
    true
}

/// Abre en el router el puerto de encendido (UDP externo fijo del PC → este PC:9). Prueba primero
/// hacia la difusión de la red (llega aunque el PC esté apagado del todo) y si el router no lo
/// acepta, hacia la IP del PC. Devuelve (puerto, texto para el usuario, ok, cgnat).
pub fn open_router(host_id: &str) -> (u16, String, bool, bool) {
    let Some(igd) = crate::upnp::discover() else {
        return (0, "el router no responde por UPnP (actívalo en el router o abre a mano el puerto UDP 9 hacia este PC)".into(), false, false);
    };
    let ext_ip = crate::upnp::external_ip(&igd).unwrap_or_default();
    let cgnat = !ext_ip.is_empty() && crate::upnp::is_cgnat_or_private(&ext_ip);
    let port = crate::upnp::port_for(host_id);
    let o = igd.local_ip.octets();
    let bcast = format!("{}.{}.{}.255", o[0], o[1], o[2]);
    let mut last = String::new();
    for (target, what) in [(bcast.as_str(), "toda la red"), (&igd.local_ip.to_string() as &str, "este PC")] {
        match crate::upnp::add_udp(&igd, port, target, 9, "Bridge;Gate encendido") {
            Ok(()) => {
                info!("encendido: router «{}»: puerto UDP {port} → {target}:9 ({what}); IP pública {ext_ip}", igd.name);
                let note = if cgnat { " · ⚠ tu operador comparte la IP (CG-NAT): desde fuera no llegará; se usará el relevo" } else { "" };
                return (port, format!("router «{}»: puerto {port} abierto hacia {what}{note}", igd.name), true, cgnat);
            }
            Err(e) => last = e,
        }
    }
    warn!("encendido: el router «{}» no deja abrir el puerto: {last}", igd.name);
    (0, format!("el router «{}» no deja abrir el puerto ({last})", igd.name), false, cgnat)
}

/// Guía de la BIOS según la marca de la placa (lo que Windows no puede comprobar).
pub fn bios_hint(vendor: &str) -> &'static str {
    let v = vendor.to_lowercase();
    if v.contains("asus") {
        "ASUS: BIOS (Supr al arrancar) → Avanzado → APM: «ErP Ready» desactivado y «Power On By PCI-E» activado."
    } else if v.contains("micro-star") || v.contains("msi") {
        "MSI: BIOS (Supr) → Settings → Avanzado → Power Management: «ErP Ready» desactivado; Wake Up Event Setup: «Resume By PCI-E Device» activado."
    } else if v.contains("gigabyte") {
        "Gigabyte: BIOS (Supr) → Settings → Platform Power: «ErP» desactivado y «Wake on LAN» activado."
    } else if v.contains("asrock") {
        "ASRock: BIOS (F2) → Advanced → ACPI Configuration: «Deep Sleep» desactivado y «PCIE Devices Power On» activado."
    } else if v.contains("dell") {
        "Dell: BIOS (F2) → Power Management: «Wake on LAN» = LAN Only y «Deep Sleep Control» desactivado."
    } else if v.contains("hp") || v.contains("hewlett") {
        "HP: BIOS (F10) → Advanced → Power Management: «S5 Wake on LAN» activado y «S5 Maximum Power Savings» desactivado."
    } else if v.contains("lenovo") {
        "Lenovo: BIOS (F1/F2) → Power: «Wake on LAN» activado (y «Wake on LAN from Dock» si usas base)."
    } else {
        "En la BIOS busca «Wake on LAN» / «Power On By PCI-E» y actívalo; y «ErP» / «Deep Sleep» desactivado."
    }
}

/// Veredicto para el usuario: líneas (ok?, texto).
pub fn verdict(r: &Report) -> Vec<(Option<bool>, String)> {
    let mut v = Vec::new();
    v.push((None, format!("Placa base: {} {} · BIOS {}", r.board_vendor, r.board, r.bios)));
    let wired: Vec<&Adapter> = r.adapters.iter().filter(|a| !a.wifi).collect();
    let wifi: Vec<&Adapter> = r.adapters.iter().filter(|a| a.wifi).collect();
    let using_wifi = wifi.iter().any(|a| a.up) && !wired.iter().any(|a| a.up);
    for a in &r.adapters {
        let s5 = match &a.s5 {
            Some((n, val)) => format!(" · «{n}»: {val}"),
            None if a.wifi => String::new(),
            None => " · sin opción de encender desde apagado en el driver (depende solo de la BIOS)".into(),
        };
        let ok = a.magic != Some(false) && a.armed && !a.eee_on;
        // el Wi-Fi no cuenta como fallo si hay cable (desde apagado solo sirve el cable)
        let mark = if a.wifi && !wired.is_empty() { None } else { Some(ok) };
        v.push((
            mark,
            format!(
                "{} {} ({}): paquete mágico {} · Windows {}{}{}",
                if a.wifi { "📶" } else { "🔌" },
                a.name,
                if a.up { "conectada" } else { "sin conectar" },
                match a.magic {
                    Some(true) => "sí",
                    Some(false) => "no",
                    None => "?",
                },
                if a.armed { "le deja despertar" } else { "no le deja despertar" },
                s5,
                if a.eee_on { " · ahorro de energía (EEE) activado: puede impedirlo" } else { "" }
            ),
        ));
    }
    if wired.is_empty() {
        v.push((Some(false), "Sin tarjeta de cable: el encendido desde apagado necesita cable (por Wi-Fi solo despierta de la suspensión, y no todas las tarjetas)".into()));
    } else if using_wifi {
        v.push((Some(false), "Ahora vas por Wi-Fi: desde apagado solo funciona con el cable conectado al router".into()));
    }
    if !r.sleep.is_empty() {
        v.push((None, format!("Suspensiones disponibles: {}", r.sleep.join(", "))));
    }
    if let Some(fs) = r.fast_startup {
        v.push((None, format!("Inicio rápido de Windows: {}", if fs { "activado (apagar = hibernar: suele ayudar a encenderlo a distancia)" } else { "desactivado" })));
    }
    if !r.router.is_empty() {
        v.push((Some(r.router_ok && !r.cgnat), format!("Router: {}", r.router)));
    }
    v.push((None, format!("BIOS (Windows no la puede ver): {}", bios_hint(&r.board_vendor))));
    v
}

/// Segundos desde que el PC se encendió o despertó (de suspensión, hibernación o el «inicio
/// rápido» de Windows, que también es despertar). Para no creerse «encendido a distancia» si ya
/// llevaba rato encendido.
pub fn secs_since_power_on() -> u64 {
    use windows::Win32::System::Power::{CallNtPowerInformation, LastWakeTime};
    use windows::Win32::System::SystemInformation::GetTickCount64;
    use windows::Win32::System::WindowsProgramming::QueryInterruptTime;
    let mut wake: u64 = 0;
    let st = unsafe { CallNtPowerInformation(LastWakeTime, None, 0, Some(&mut wake as *mut u64 as *mut _), 8) };
    let since_boot = unsafe { GetTickCount64() } / 1000;
    if st.is_ok() && wake > 0 {
        let now = unsafe { QueryInterruptTime() };
        since_boot.min(now.saturating_sub(wake) / 10_000_000)
    } else {
        since_boot
    }
}
