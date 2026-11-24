//! Puente — juego remoto PC1 → PC2. Un único ejecutable con modo host y modo cliente.
//!
//! F0: esqueleto para validar la cadena de compilación de Windows en CI.
//! El streaming real llega en F1 (captura → codificación → red → decodificación → render).

fn main() {
    let modo = std::env::args().nth(1).unwrap_or_default();
    println!("Puente v{}", env!("CARGO_PKG_VERSION"));
    match modo.as_str() {
        "--host" => println!("modo host (pendiente F1)"),
        "--cliente" | "--client" => println!("modo cliente (pendiente F1)"),
        _ => println!("uso: puente --host | --cliente"),
    }
}
