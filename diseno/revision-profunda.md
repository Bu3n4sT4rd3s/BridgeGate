# Revisión a fondo (pedida el 2026-12-04, tras la 320)

Lista del usuario (Telegram) → causa encontrada en el código → qué se hará. Se verifica cada fase en el PC2
(grabación con `abrir-puente.yml` acción `vista`, ahora también con ratón) antes de publicar.

## F1 · Ventana
- **No se puede mover**: ventana sin marco de Windows; el arrastre es la franja del HUD (`p5/mod.rs` ~664,
  `StartDrag`). Ya se intentó en la 316 y sigue fallando → reproducir en el PC2 con ratón automático y
  arreglar (probable: otra zona clicable del HUD/pantalla tapa la franja, o `StartDrag` llega tarde).
- **Al redimensionar se deforma y enseña zonas que no deberían verse**: el lienzo 1920×1080 se encaja
  (`Lienzo::fit`) y fuera de él queda a la vista lo de detrás. → mantener 16:9 al redimensionar (WM_SIZING)
  y rellenar siempre el exterior con el fondo.
- **Se ve con pocos píxeles**: con la ventana por defecto (1080×720) el diseño 1920×1080 se dibuja al 56 %
  (letras de 12 px → 7 px) y las imágenes se reducen sin mipmaps. → imágenes con mipmaps, tamaño mínimo de
  letra legible, ventana inicial más grande (según pantalla) y revisar el redondeo de la región de la ventana.

## F2 · Sonido
- **Demasiado alto**: maestro fijo 0,38 y el volumen (`sfx::set_volume`) no se llama desde ningún sitio.
- **«mover» agudo y que no encaja**: además se toca con tono aleatorio 0,8–1,25. → sonido de navegación más
  grave y suave, sin tono aleatorio; uno solo para toda la navegación (también pestañas de Ajustes y Amigos).
- **Se acumulan y saturan** (rueda, escribir en el chat): el mezclador no limita voces. Al escribir, Q, E y
  Retroceso disparan «pestana»/«volver» aunque estés en un cuadro de texto (`sfx::keys`). → no sonar al
  escribir, máx. 1–2 copias del mismo sonido, separación mínima, la rueda suena una vez por gesto, limitador.
- **Suena al pasar por zonas no interactivas / a veces no suena**: el hover sonoro no está ligado a los
  controles reales. → solo en controles clicables, siempre igual.
- **Falta un apartado de sonido en Ajustes** → pestaña SONIDO: activar/desactivar, volumen general, volumen
  de interfaz, sonido al pasar el ratón sí/no, sonidos de avisos y chat, botón de prueba.

## F3 · Interacción
- **Marco de hover mal puesto o que no sale**, y **al cambiar de pestaña aparece antes que el resto** →
  el marco usa la caja real del control y entra con la misma animación que el contenido.
- **Transiciones en cada pestaña de Amigos y Biblioteca** (`trans::tab`, también Añadir, Avisos, Medallas,
  Ranking, Accesos) → fuera; las transiciones solo al cambiar de pantalla.
- **Transición TELE**: a veces enseña la pantalla nueva antes de aplastarse (visto en la grabación) → revisar.

## F4 · Compartir (propuesta, se mantiene la sala real)
Hoy: panel con interruptor sin gracia + una «sala» de mentira (J1-J4, CREAR SALA con opciones) que al crearla
salta a la sala real. Propuesta: Compartir = «Tu PC»: interruptor con diseño, quién está conectado o
jugando, historial y accesos, y una sola acción grande «ABRIR SALA» que lleva directamente a la sala real
(las opciones de la sala se cambian dentro de ella). Nada que parezca una sala si no lo es.

## F5 · Revisión pantalla por pantalla
Recorrido automático en el PC2 (teclado y ratón) por todas las pantallas y pestañas, a 1080×720 y a pantalla
completa; reviso cada captura: textos mal escritos o mal traducidos, botones que no hacen nada, repetidos o
sueltos, cosas cortadas o superpuestas. Lista de fallos aquí abajo y se arreglan.
Base: `diseno/auditoria-funciones.md` (funciones que faltan en la UI nueva).

## Orden y publicación
F2 (sonido) → F1 (ventana) → F3 → F4 → F5. Publicar por tandas (cada push lo autoriza el usuario).

### F5 · Hallado en la grabación (run 47377056427) y arreglado
- Plazas de jugador distintas en Compartir (2-4), Sala y Ajustes (1-8) → Ajustes usa 2-4 y explica que es lo mismo.
- Ajustes › Cuenta: nombre largo se salía de la tarjeta → se encoge.
- Interfaz: Tema e Idioma sin grupo → grupo ASPECTO. Volumen de interfaz por defecto 70 (no era una opción) → 80.
- Accesos: «1 EXCEPCIONES» → singular.
- Biblioteca: «3h jugadas» + «Aún no lo has jugado» → explica que son horas de su plataforma; número grande tapado por la carátula.
- Conectar: radar «SIN SEÑAL» vs tarjeta «APAGADO» y estado repetido → «APAGADO» y sin fila repetida.
- Amigos: el juego salía 3 veces → en SUS PCS pone «EN PARTIDA».
- HUD: fecha/hora ilegibles sobre fondo blanco (Añadir PC) → placa oscura; título de la pantalla siempre en mayúsculas.
- Revisado y correcto: Esc en la Sala ya pide confirmación.
