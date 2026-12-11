//! La interfaz P5 de la app TAL CUAL (app/src/ui/p5, incluida sin copiar).
#[path = "../../../app/src/ui/p5/mod.rs"]
pub mod p5;
/// Interfaz en inglés (Ajustes → Interfaz → Idioma).
pub fn en() -> bool {
    crate::cfg::EN.load(std::sync::atomic::Ordering::Relaxed)
}
