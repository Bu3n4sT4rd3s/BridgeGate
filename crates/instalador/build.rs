//! Mete en el instalador el paquete indicado en INSTALADOR_ZIP (en CI); sin él, un paquete vacío
//! (así compila al comprobar desde Linux, y el instalador avisa de que no lleva nada).
fn main() {
    println!("cargo:rerun-if-env-changed=INSTALADOR_ZIP");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("paquete.zip");
    match std::env::var("INSTALADOR_ZIP") {
        Ok(p) if !p.is_empty() => {
            println!("cargo:rerun-if-changed={p}");
            std::fs::copy(&p, &out).expect("no se puede leer INSTALADOR_ZIP");
        }
        _ => std::fs::write(&out, b"").unwrap(),
    }
    println!("cargo:rerun-if-changed=../../app/assets/icono.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../app/assets/icono.ico")
        .set("FileDescription", "Instalador de Bridge;Gate")
        .set("ProductName", "Bridge;Gate")
        .set("CompanyName", "Bridge;Gate");
    if let Err(e) = res.compile() {
        println!("cargo:warning=sin icono en el instalador: {e}");
    }
}
