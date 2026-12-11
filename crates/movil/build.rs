//! Bibliotecas del sistema de Android (khronos-egl sin pkg-config).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        for l in ["EGL", "GLESv3", "log", "mediandk", "aaudio", "android"] {
            println!("cargo:rustc-link-lib={l}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
