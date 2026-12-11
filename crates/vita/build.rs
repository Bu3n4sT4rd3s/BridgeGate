//! Enlaza SDL3 (renderizador GXM con shaders precompilados) y los stubs de VitaSDK que usa
//! (lista de sdl3.pc), después de SDL3 porque son bibliotecas estáticas.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("vita") {
        return;
    }
    let sdk = std::env::var("VITASDK").unwrap_or_else(|_| "/usr/local/vitasdk".into());
    println!("cargo:rustc-link-search=native={sdk}/arm-vita-eabi/lib");
    for lib in [
        "SDL3", "SceGxm_stub", "SceDisplay_stub", "SceCtrl_stub", "SceAppMgr_stub", "SceAppUtil_stub",
        "SceAudio_stub", "SceAudioIn_stub", "SceSysmodule_stub", "SceIofilemgr_stub", "SceCommonDialog_stub",
        "SceTouch_stub", "SceHid_stub", "SceMotion_stub", "ScePower_stub", "SceProcessmgr_stub", "SceCamera_stub",
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rerun-if-changed=build.rs");
}
