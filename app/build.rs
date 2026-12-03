//! Icono y nombre del .exe en Windows (barra de tareas, Administrador de tareas, propiedades).
fn main() {
    println!("cargo:rerun-if-changed=assets/icono.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/icono.ico")
        .set("FileDescription", "Bridge;Gate")
        .set("ProductName", "Bridge;Gate")
        .set("InternalName", "Bridge;Gate")
        .set("CompanyName", "Bridge;Gate");
    // (sin compilador de recursos, p. ej. al comprobar desde Linux, el .exe sale sin icono)
    if let Err(e) = res.compile() {
        println!("cargo:warning=sin icono en el .exe: {e}");
    }
}
