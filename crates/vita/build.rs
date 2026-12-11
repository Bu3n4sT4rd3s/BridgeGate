//! Enlaza vitaGL (OpenGL sobre GXM) y sus dependencias de VitaSDK, en este orden (bibliotecas
//! estáticas: cada una antes de las que usa).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("vita") {
        return;
    }
    let sdk = std::env::var("VITASDK").unwrap_or_else(|_| "/usr/local/vitasdk".into());
    println!("cargo:rustc-link-search=native={sdk}/arm-vita-eabi/lib");
    for lib in [
        "vitaGL", "vitashark", "SceShaccCgExt", "mathneon", "taihen_stub",
        "SceShaccCg_stub", "SceKernelDmacMgr_stub", "SceIme_stub", "SceCommonDialog_stub",
        "SceAppMgr_stub", "SceGxm_stub", "SceDisplay_stub", "SceSysmodule_stub",
        "SceCtrl_stub", "SceTouch_stub", "ScePower_stub", "stdc++",
    ] {
        println!("cargo:rustc-link-lib=static={lib}");
    }
    println!("cargo:rustc-link-lib=m");
    println!("cargo:rerun-if-changed=build.rs");
}
