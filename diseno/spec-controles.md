# Overlay en la sesión local + controles por juego (v139+)

## 1. Overlay en la sesión local (PC2)
- Con una sesión local en marcha, Puente registra los atajos globales Ctrl+Mayús+O (abrir o cerrar el
  overlay) y Ctrl+Mayús+B (bloquear mandos). Se quitan al terminar la sesión. Viven en `win/hotkeys.rs`:
  un hilo con RegisterHotKey y un bucle de mensajes. Cada atajo marca una bandera estática y avisa
  con el evento `Local\PuenteOverlay`.
- La UI tiene `overlay_local`. El rectángulo del overlay es el de la ventana del juego
  (`win::library::game_window`); si no la hay, el del monitor de la ventana en primer plano.
- Contenido del overlay local:
  - Barra superior: juego en marcha, «Volver al juego», «Cerrar juego», «🎮 Controles»,
    «Abrir Puente» y «Terminar sesión».
  - Izquierda: los juegos de este PC (se abren aquí).
  - Derecha: el panel de la sesión local (`owner_room_panel`: miembros, teclado, admin, bloqueo,
    invitar, chat).
- Al cerrar el overlay, el foco vuelve al juego (`ensure_game_focus`).

## 2. Controles por juego
### Detección
- Un juego tiene controles en cuanto se detecta en la biblioteca, sea la remota o la de este PC.
- Información del juego: soporte de mando y qué hace cada botón y tecla. Sale del catálogo del
  servidor, `caratulas/controles.json` (clave = `catalog_key`), que se genera desde
  `servidor/caratulas/controles.py`: unos cuantos juegos conocidos a mano, más el soporte de mando
  de Steam.
- La app descarga el índice igual que el de carátulas (`profile::controls_info`, cada 6 h).

### Modelo (`controls.rs`, sin dependencias de Windows)
- `Layout`:
  - `to_pad: Vec<(u16 tecla, Out)>`: teclado y ratón → mando, para cuando no tienes el teclado.
    Las teclas son scancodes; los botones del ratón se codifican como `0xF000 + n`.
  - `look: bool` y `sens: f32`: el ratón mueve el stick derecho.
  - `keys: Vec<(u16 tuya, u16 del juego)>`: remapeo de teclas, para cuando tienes el teclado o es
    tu propia sesión.
  - `pad: Vec<(u32 origen, u32 destino)>`: remapeo de botones del mando (bits XInput; LT = 1<<16,
    RT = 1<<17).
- `Out` = Button(bit) | Axis(eje 0..3, positivo) | Trigger(derecho).
- `Layout::default()` es el mapeo de siempre del mando del teclado.
- Por juego se guarda `Choice { custom: bool, layout: Layout }` en `controles.json`, en la carpeta
  de datos de cada PC. La clave es `catalog_key(nombre)`.
- Sin solapes: una tecla solo puede tener una salida; al asignarla se quita de las demás. Las teclas
  del J2 van siempre a su mando virtual, nunca al teclado del J1.

### Envío y aplicación
- El PC1 manda `kind::CONTROLS` (JSON `{game, layout|null}`) al conectar, cuando cambia el juego
  del PC2 y cuando guarda cambios.
- El host guarda `s.layout`:
  - `keypad` usa `to_pad`.
  - Con el teclado, en INPUT se traducen los scancodes con `keys`.
  - En PAD se remapean los botones con `pad`.
- Dueño en su sesión local, con «personalizados» en el juego que está en marcha: un gancho
  WH_KEYBOARD_LL (`win/keyhook.rs`) remapea `keys` solo con el juego en primer plano y deja pasar
  lo inyectado. Su mando físico no se remapea (Windows no lo permite sin un driver).

### UI
- «🎮 Controles» en el menú de cada juego (biblioteca remota, inicio y overlay) abre un editor:
  - «Por defecto» o «Personalizados».
  - Tabla de botones del mando con la acción del juego y la tecla asignada. Para asignar: clic y
    pulsar una tecla o un botón del ratón.
  - Remapeo de teclas (tu tecla → la del juego).
  - Remapeo de botones del mando.
  - «Restablecer».
