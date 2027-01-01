//! Pantalla virtual: qué pantallas encender, cuál era la principal y cuándo apagarla. Solo las
//! decisiones, sin Windows, para poder probarlas; las aplica win/vdisplay.rs.

use serde::{Deserialize, Serialize};

/// Lo que se deja apuntado mientras la virtual está puesta, por si el programa no llega a quitarla.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Saved {
    /// Monitor físico que era el principal (\\.\DISPLAYn). Vacío: no había ninguno.
    pub primary: String,
    /// Proceso que la tiene puesta (0: nadie; se ha quedado encendida sin monitores).
    #[serde(default)]
    pub owner: u32,
    /// Se encendió sin ningún monitor de verdad.
    #[serde(default)]
    pub headless: bool,
}

/// Las salidas físicas de este PC (sin contar la virtual).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Real {
    /// En el escritorio, con o sin monitor detrás (sin ninguno, Windows puede dejar una ficticia).
    pub active: usize,
    /// De esas, con un monitor de verdad conectado.
    pub connected: usize,
    /// Con un monitor conectado, pero fuera del escritorio.
    pub idle: usize,
}

impl Real {
    /// Ninguna pantalla de verdad en el escritorio.
    pub fn headless(&self) -> bool {
        self.connected == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan {
    /// La virtual de principal y las físicas a su derecha, tal cual estaban.
    Beside,
    /// Solo la virtual.
    Alone,
}

/// Disposiciones que se piden a Windows al encenderla, en orden, hasta que acepte una.
pub fn plans(r: Real) -> Vec<Plan> {
    let mut v = Vec::new();
    if r.active > 0 {
        v.push(Plan::Beside);
    }
    // (con monitores de verdad, nunca se apagan para poner la virtual)
    if r.headless() {
        v.push(Plan::Alone);
    }
    v
}

/// Lo que hay que apuntar al encenderla. `before`: lo que quedó de un cierre inesperado (si sabe
/// cuál era el principal, ese es el bueno: el de ahora puede ser el que puso Windows).
pub fn to_save(before: Option<Saved>, primary_now: &str, r: Real, me: u32) -> Saved {
    let now = if r.headless() { "" } else { primary_now };
    let primary = before.map(|b| b.primary).filter(|p| !p.is_empty()).unwrap_or_else(|| now.to_string());
    Saved { primary, owner: me, headless: r.headless() }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Apagar la virtual y devolver los monitores a su sitio.
    TurnOff,
    /// Hay un monitor conectado que Windows no ha encendido: encenderlo y después, apagarla.
    WakeReal,
    /// No hay otra pantalla: se queda encendida hasta que aparezca una.
    Leave,
}

/// Qué hacer con la virtual cuando ya no la usa nadie. Nunca se apaga la única pantalla que hay.
pub fn at_end(r: Real, headless: bool) -> End {
    if r.connected > 0 || (r.active > 0 && !headless) {
        End::TurnOff
    } else if r.idle > 0 {
        End::WakeReal
    } else {
        End::Leave
    }
}

/// Punto del escritorio que pasa a ser (0,0): el antiguo principal o, si no se sabe o ya no está, el
/// monitor de más a la izquierda (y arriba).
pub fn origin(mons: &[(String, (i32, i32))], primary: &str) -> Option<(i32, i32)> {
    mons.iter().find(|m| !primary.is_empty() && m.0.eq_ignore_ascii_case(primary)).or_else(|| mons.iter().min_by_key(|m| m.1)).map(|m| m.1)
}

/// ¿La tiene puesta otro proceso que sigue vivo (el agente, o el Puente del usuario)? Entonces es
/// suya: quien llega tarde no se la apaga.
pub fn of_other(s: &Saved, me: u32, alive: impl Fn(u32) -> bool) -> bool {
    s.owner != 0 && s.owner != me && alive(s.owner)
}

/// ¿Hay algo que repasar? (lo que dejó puesto un proceso que ya no está, o una sesión sin monitores)
pub fn left_behind(s: Option<&Saved>, uses: usize, me: u32, alive: impl Fn(u32) -> bool) -> bool {
    uses == 0 && s.is_some_and(|s| !of_other(s, me, alive))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: Real = Real { active: 1, connected: 1, idle: 0 };
    const NONE: Real = Real { active: 0, connected: 0, idle: 0 };
    /// Sin monitores, con la pantalla que se inventa Windows.
    const FAKE: Real = Real { active: 1, connected: 0, idle: 0 };

    #[test]
    fn con_monitores_como_siempre() {
        for r in [ONE, Real { active: 3, connected: 3, idle: 0 }, Real { active: 2, connected: 1, idle: 1 }] {
            assert_eq!(plans(r), [Plan::Beside], "nunca solo la virtual");
            assert_eq!(at_end(r, false), End::TurnOff);
            let s = to_save(None, r"\\.\DISPLAY1", r, 7);
            assert_eq!((s.primary.as_str(), s.headless), (r"\\.\DISPLAY1", false));
        }
        // (se apagan o se desenchufan a mitad: también como siempre)
        assert_eq!(at_end(FAKE, false), End::TurnOff);
    }

    #[test]
    fn sin_ningun_monitor() {
        assert_eq!(plans(NONE), [Plan::Alone]);
        assert_eq!(plans(FAKE), [Plan::Beside, Plan::Alone]);
        for r in [NONE, FAKE] {
            let s = to_save(None, r"\\.\DISPLAY9", r, 7);
            assert_eq!(s, Saved { primary: String::new(), owner: 7, headless: true }, "sin principal inventado");
            assert_eq!(at_end(r, true), End::Leave, "es la única pantalla que hay");
        }
        // vuelve un monitor: encendido o solo conectado
        assert_eq!(at_end(ONE, true), End::TurnOff);
        assert_eq!(at_end(Real { idle: 1, ..NONE }, true), End::WakeReal);
        assert_eq!(at_end(Real { idle: 1, ..FAKE }, true), End::WakeReal);
        assert_eq!(at_end(NONE, false), End::Leave, "se desenchufó todo durante la sesión");
    }

    #[test]
    fn el_principal_bueno_es_el_de_antes() {
        let crash = Saved { primary: r"\\.\DISPLAY2".into(), owner: 3, headless: false };
        assert_eq!(to_save(Some(crash.clone()), r"\\.\DISPLAY1", ONE, 7).primary, r"\\.\DISPLAY2");
        assert_eq!(to_save(Some(crash), "", NONE, 7).primary, r"\\.\DISPLAY2", "los monitores pueden volver");
        // quedó encendida sin monitores y ahora hay uno: el de ahora
        let left = Saved { headless: true, ..Default::default() };
        assert_eq!(to_save(Some(left), r"\\.\DISPLAY1", ONE, 7).primary, r"\\.\DISPLAY1");

        let m = |n: &str, x: i32, y: i32| (n.to_string(), (x, y));
        let mons = [m(r"\\.\DISPLAY1", 1920, 0), m(r"\\.\DISPLAY2", 3840, 0)];
        assert_eq!(origin(&mons, r"\\.\display2"), Some((3840, 0)));
        assert_eq!(origin(&mons, ""), Some((1920, 0)));
        assert_eq!(origin(&mons, r"\\.\DISPLAY5"), Some((1920, 0)));
        assert_eq!(origin(&[], ""), None);
    }

    #[test]
    fn cada_uno_apaga_la_suya() {
        let of = |owner| Saved { owner, ..Default::default() };
        let alive = |p: u32| p == 10 || p == 20;
        assert!(of_other(&of(20), 10, alive), "el relevo ya la ha puesto: el agente no se la quita");
        assert!(!of_other(&of(10), 10, alive) && !of_other(&of(30), 10, alive) && !of_other(&of(0), 10, alive));
        assert!(left_behind(Some(&of(30)), 0, 10, alive), "el agente murió sin quitarla");
        assert!(left_behind(Some(&of(0)), 0, 10, alive));
        assert!(!left_behind(Some(&of(20)), 0, 10, alive) && !left_behind(Some(&of(10)), 1, 10, alive) && !left_behind(None, 0, 10, alive));
    }

    /// Las copias de versiones anteriores solo tienen el principal.
    #[test]
    fn lee_la_copia_antigua() {
        let s: Saved = serde_json::from_str(r#"{"primary":"\\\\.\\DISPLAY1"}"#).unwrap();
        assert_eq!(s, Saved { primary: r"\\.\DISPLAY1".into(), owner: 0, headless: false });
    }
}
