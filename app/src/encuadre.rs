//! Compartiendo solo el juego: qué se captura, su ventana, un recorte del monitor o nada (negro).
//! Solo la decisión, sin Windows, para poder probarla; la aplica host/captura.rs cada medio segundo.

/// Lo que se ve ahora y cómo va. Las ventanas, por su número.
#[derive(Clone, Copy, Debug)]
pub struct State {
    /// Ventana que toca enseñar (el juego o, con el teclado, su lanzador).
    pub target: Option<isize>,
    /// El juego está minimizado.
    pub game_min: bool,
    /// Ventana que se captura ahora (entera o recortada del monitor).
    pub window: Option<isize>,
    /// La captura de ahora es un recorte del monitor.
    pub crop: bool,
    /// No se enseña nada.
    pub blank: bool,
    /// La captura sigue en pie.
    pub available: bool,
    /// Lleva segundos sin dar imagen (o solo negro).
    pub stalled: bool,
    /// El juego está delante y jugando: recortar el monitor no enseñaría otra cosa.
    pub safe: bool,
    /// El recorte es el plan B (la ventana no daba imagen), no el preferido.
    pub crop_forced: bool,
    /// Windows sabe quitar el recuadro amarillo de la captura de ventana (11).
    pub border_removable: bool,
    /// Hay más capturas en marcha en este PC.
    pub several: bool,
    /// El recorte falló hace menos de un minuto.
    pub crop_failed: bool,
    /// El plan B se intentó hace menos de 10 s.
    pub plan_b_tried: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Keep,
    /// Volver a elegir: ha cambiado la ventana, ha dejado de estar o se puede mejorar.
    Reopen,
    /// Volver a elegir: se recortaba y el juego ya no está delante (se vería lo de encima).
    NotInFront,
    /// Volver a elegir: ha entrado otra captura, las dos con la ventana.
    OtherCapture,
    /// Volver a elegir: el recorte tampoco da imagen (p. ej. ha cambiado la resolución).
    CropFailed,
    /// La ventana no da imagen (algunos juegos): recortar el monitor.
    PlanB,
}

pub fn decide(s: &State) -> Action {
    let changed = match (s.target, s.window) {
        (Some(h), Some(cur)) => h != cur || !s.available,
        (Some(_), None) => true,
        // (minimizado —pantalla completa exclusiva que ha perdido el foco, p. ej. por el overlay—:
        // se queda la última imagen en vez de negro)
        (None, _) => !s.blank && !s.game_min,
    };
    if changed {
        return Action::Reopen;
    }
    if s.crop && !s.safe {
        return Action::NotInFront;
    }
    // (si el recorte es el plan B porque la ventana no da imagen, se queda)
    if s.crop && !s.crop_forced && !s.border_removable && s.several {
        return Action::OtherCapture;
    }
    // (Windows 10: el juego vuelve a estar delante y jugando → otra vez el recorte, sin recuadro amarillo)
    if !s.crop && s.window.is_some() && !s.border_removable && !s.several && s.safe && !s.crop_failed {
        return Action::Reopen;
    }
    if s.stalled && s.crop {
        return Action::CropFailed;
    }
    if s.stalled && s.safe && !s.plan_b_tried {
        return Action::PlanB;
    }
    Action::Keep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Windows 11, el juego delante y su ventana dando imagen.
    fn bien() -> State {
        State { target: Some(7), game_min: false, window: Some(7), crop: false, blank: false, available: true, stalled: false, safe: true, crop_forced: false, border_removable: true, several: false, crop_failed: false, plan_b_tried: false }
    }

    #[test]
    fn la_ventana_del_juego() {
        assert_eq!(decide(&bien()), Action::Keep);
        assert_eq!(decide(&State { target: Some(8), ..bien() }), Action::Reopen, "es otra ventana");
        assert_eq!(decide(&State { available: false, ..bien() }), Action::Reopen);
        assert_eq!(decide(&State { target: None, ..bien() }), Action::Reopen, "ya no hay juego: a negro");
        assert_eq!(decide(&State { target: None, game_min: true, ..bien() }), Action::Keep, "minimizado: la última imagen");
        let negro = State { target: None, window: None, blank: true, safe: false, ..bien() };
        assert_eq!(decide(&negro), Action::Keep);
        assert_eq!(decide(&State { target: Some(7), ..negro }), Action::Reopen);
    }

    #[test]
    fn el_recorte_del_monitor() {
        // Windows 10: se prefiere el recorte mientras el juego esté delante y solo haya una captura
        let w10 = State { border_removable: false, ..bien() };
        assert_eq!(decide(&w10), Action::Reopen);
        assert_eq!(decide(&State { safe: false, ..w10 }), Action::Keep);
        assert_eq!(decide(&State { several: true, ..w10 }), Action::Keep);
        assert_eq!(decide(&State { crop_failed: true, ..w10 }), Action::Keep);
        let rec = State { crop: true, ..w10 };
        assert_eq!(decide(&rec), Action::Keep);
        assert_eq!(decide(&State { safe: false, ..rec }), Action::NotInFront, "se vería lo de encima");
        assert_eq!(decide(&State { several: true, ..rec }), Action::OtherCapture);
        assert_eq!(decide(&State { several: true, crop_forced: true, ..rec }), Action::Keep);
        assert_eq!(decide(&State { stalled: true, ..rec }), Action::CropFailed);
    }

    #[test]
    fn el_plan_b() {
        let s = State { stalled: true, ..bien() };
        assert_eq!(decide(&s), Action::PlanB);
        assert_eq!(decide(&State { plan_b_tried: true, ..s }), Action::Keep);
        assert_eq!(decide(&State { safe: false, ..s }), Action::Keep);
    }

    /// La misma decisión que la cadena de condiciones de la 588, en todas las combinaciones.
    #[test]
    fn como_antes() {
        for n in 0..(1u32 << 14) {
            let b = |k: u32| n >> k & 1 == 1;
            let s = State { target: b(0).then_some(if b(1) { 7 } else { 8 }), game_min: b(2), window: b(3).then_some(7), crop: b(4), blank: b(5), available: b(6), stalled: b(7), safe: b(8), crop_forced: b(9), border_removable: b(10), several: b(11), crop_failed: b(12), plan_b_tried: b(13) };
            let mut why = Action::Keep;
            let mut switch = match (s.target, s.window) {
                (Some(h), Some(cur)) => h != cur || !s.available,
                (Some(_), None) => true,
                (None, _) => !s.blank && !s.game_min,
            };
            if switch {
                why = Action::Reopen;
            }
            if !switch && s.crop && !s.safe {
                (switch, why) = (true, Action::NotInFront);
            }
            if !switch && s.crop && !s.crop_forced && !s.border_removable && s.several {
                (switch, why) = (true, Action::OtherCapture);
            }
            if !switch && !s.crop && s.window.is_some() && !s.border_removable && !s.several && s.safe && !s.crop_failed {
                (switch, why) = (true, Action::Reopen);
            }
            if !switch && s.stalled && s.crop {
                why = Action::CropFailed;
            } else if !switch && s.stalled && s.safe && !s.plan_b_tried {
                why = Action::PlanB;
            }
            assert_eq!(decide(&s), why, "{s:?}");
        }
    }
}
