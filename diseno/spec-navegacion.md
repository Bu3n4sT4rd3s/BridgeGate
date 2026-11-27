# Puente — funciones, ajustes y navegación (spec)

Estado: fases 1 y 2 **cerradas**; **fase 3 (mapa final) escrita** — pendiente de revisión. Fases siguientes: 2) navegación nueva, 3) mapa final.
Destino: esta spec es la base para que otra sesión haga el aspecto visual completo (estilo P3R + Steins;Gate,
ver `diseno/spec-p3r.md`). Cada función tiene un ID (`F-xx`) que se mantendrá en el mapa final.

Público: **amigos no técnicos**. Principios:
1. Lo normal funciona sin tocar nada (valores por defecto buenos); lo raro va a «Avanzado» con explicación.
2. Cada cosa en un solo sitio (hoy hay ajustes repetidos en 2-3 sitios con nombres distintos).
3. Nombres de lo que el usuario quiere hacer («Jugar en otro PC», «Dejar que jueguen en el mío»), no de cómo funciona.
4. Toda acción peligrosa o irreversible: confirmación. Todo lo que pasa sin que el usuario mire: aviso.
5. Lo que solo se puede hacer con atajo también tiene botón (los atajos son para ir rápido, no la única vía).

Leyenda de veredictos: **MANTENER** · **MOVER** · **FUSIONAR** · **CAMBIAR** (comportamiento o texto) ·
**QUITAR** · **ARREGLAR** (fallo) · **NUEVO**. Soporte: 💬 explicación/ayuda · ⚠ aviso/disclaimer ·
🔔 notificación · ✋ confirmación · 🧭 primera vez (guía).

---

## 1. Problemas generales encontrados

| # | Problema | Ejemplo |
|---|---|---|
| G1 | **Pantallas a las que no se puede llegar** | Permisos de cada PC conectado (escritorio, horario, límite diario, juegos permitidos, quitar acceso), calidad por PC (Mbps/fps/resolución/códec), agregar PC/conexión con código. Hoy nadie puede ver ni quitar quién tiene acceso a su PC. |
| G2 | **Ajustes repetidos con nombres distintos** | Ajustes de la partida en 3 sitios: «Jugar juntos» (Este PC), panel de partida (admin) y «Ajustes de PC» (Tu perfil); p. ej. «Los demás pueden invitar» / «Los demás jugadores pueden invitar a sus amigos». Biblioteca editable en Mis juegos (menú) y en Tu perfil (lista). |
| G3 | **«Tu perfil» es un cajón de sastre** | Cuenta + otros PCs + contraseña + nombre/foto + tema/idioma + calidad al jugar fuera + edición de toda la biblioteca. |
| G4 | **«Este PC» mezcla 6 temas** | Nombre, bloqueo al abrir, sesión propia, historial, privacidad, servicio/PIN, arranque, encendido a distancia. |
| G5 | **«Mis PCs» y «Este PC» se confunden** | No queda claro que uno es «jugar en otro» y otro «que jueguen en el mío». |
| G6 | **Funciones solo por atajo** | Estirar imagen, pantalla virtual, micrófono, modo juego/escritorio, monitor N: solo Ctrl+Alt+Mayús+…, sin botón y sin lista de atajos visible. |
| G7 | **Funciones a medias** | Chat de voz oculto (código entero, `VOICE_UI=false`) y su atajo muerto. Cuenta/emparejamiento antiguo (huella, contraseña de conexión) conviviendo con cuentas y amigos. |
| G8 | **Sin avisos fuera de la ventana** | Solo globos de bandeja sueltos; no hay notificaciones de Windows, ni aviso de actualización/novedades, ni centro de avisos. |
| G9 | **Sin explicaciones de conceptos clave** | J1/J2, admin, «tener el teclado», espectador, sesión en este PC, solo el juego vs escritorio, pantalla virtual. |
| G10 | **Fallos de navegación** | «← Volver» de Ajustes de otro PC lleva a Amigos; textos sin traducir («Oculto», «Argumentos:», «Desconectar»). |
| G11 | **Título de la ventana del vídeo ilegible** | Una línea con ~15 datos técnicos; ya existe el recuadro de estadísticas (Ctrl+Mayús+I), que es mejor sitio. |

---

## 2. Análisis por función

### 2.1 Cuenta e inicio

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-01 | Crear cuenta / vincular (usuario, código) | CAMBIAR | Hoy aparece en Mis PCs y Este PC al no tener cuenta. Convertirlo en **asistente de primera vez** (3 pasos: cuenta → nombre del PC → ¿para qué lo usarás? jugar en otro / compartir este / ambos) que deja la configuración lista. | 🧭 💬 |
| F-02 | Lista de PCs de la cuenta (renombrar, ajustes, quitar) | MOVER | Está en Tu perfil. Es lo mismo que «Mis PCs»: la gestión de cada PC va en su ficha dentro de Mis PCs. | ✋ al quitar |
| F-03 | Peticiones de vincular PC (aceptar/rechazar) | MOVER | Al centro de avisos (F-90) + notificación. | 🔔 |
| F-04 | Código para vincular otro PC | MOVER | Mis PCs › «Añadir un PC» (con los dos métodos explicados). | 💬 |
| F-05 | Contraseña de la cuenta (cambiar, aviso si no tiene) | MOVER | Ajustes › Cuenta. El aviso «sin contraseña» pasa al centro de avisos. | ⚠ |
| F-06 | Pedir contraseña al abrir Puente en este PC | MOVER | Ajustes › Cuenta y seguridad. | 💬 (para PCs compartidos con familia) |
| F-07 | Pantalla de bloqueo (contraseña) | MANTENER | — | — |
| F-08 | Nombre y foto | MANTENER | Ajustes › Perfil. Cabecera sigue abriendo el perfil. | 💬 «lo ven tus amigos y los PCs a los que te conectes» |
| F-09 | Tema e idioma | MOVER | Ajustes › Apariencia (con el futuro tema P3R/Steins;Gate). | — |

### 2.2 Mis juegos (este PC)

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-10 | Biblioteca con buscar/ordenar, clic = jugar | MANTENER | Pantalla principal. | — |
| F-11 | Favorito, ocultar | MANTENER | En el menú del juego. Añadir filtro «Ocultos» para recuperarlos (hoy solo desde Tu perfil). | 💬 |
| F-12 | Editar juego (nombre, carátula, argumentos, admin, pantalla virtual) | FUSIONAR | Hoy: lista entera en Tu perfil. Pasa a **ficha del juego** (clic derecho › Ajustes del juego) — un solo sitio. Argumentos y admin → «Avanzado». | 💬 en pantalla virtual y argumentos |
| F-13 | Añadir juego (.exe) | MOVER | Botón «+ Añadir juego» en Mis juegos. | 💬 |
| F-14 | Controles por juego | MANTENER | En la ficha del juego y en el overlay. | 💬 J1/J2 |
| F-15 | Tiempo jugado / última vez | MANTENER | En la ficha. | — |
| F-16 | Botón «Actualizar» biblioteca | CAMBIAR | Que se refresque sola; dejar «Buscar juegos nuevos» discreto. | — |

### 2.3 Mis PCs (jugar en otro PC)

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-20 | Tarjetas de mis PCs con estado | MANTENER | Estados con texto claro + icono. | 💬 qué significa cada estado |
| F-21 | Conectar / Entrar como J2 | CAMBIAR | Un solo botón principal «Jugar» que hace lo correcto; si el PC está en uso, explica y ofrece «Unirme como jugador 2» o «Mirar». | 💬 |
| F-22 | Encender y conectar | MANTENER | Visible solo si el PC está preparado; si no, enlace «Cómo prepararlo». | 💬 ⚠ «tarda 1-2 min» |
| F-23 | **Calidad por PC (Mbps, fps, resolución, códec)** | ARREGLAR | Hoy inalcanzable. Ficha del PC › Calidad: preajustes «Automática (recomendada) / Wi-Fi / Cable / Datos móviles» y lo fino en Avanzado. | 💬 |
| F-24 | Sensibilidad del ratón por PC | MOVER | Ficha del PC (y en el overlay mientras juegas). | — |
| F-25 | Pantalla/monitor por PC | MANTENER | Overlay (solo con escritorio y 2+ monitores). | 💬 |
| F-26 | Ajustes remotos de otro PC propio (DeviceCfg) | FUSIONAR | Ficha del PC › «Ajustes de ese PC». Arreglar «Volver». | 💬 «se aplica al encenderse» |
| F-27 | Agregar PC por ID+código+contraseña (sistema antiguo) | QUITAR | Sustituido por cuentas y amigos. Quitar también contraseña de conexión y huella de la interfaz. | — |
| F-28 | Calidad automática por juego / ahorro con batería / estadísticas | MOVER | Ajustes › Jugar en otro PC (y por juego en su menú). | 💬 ya tiene |

### 2.4 Jugando en otro PC (pantalla «Juegos del otro PC» y overlay)

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-30 | Juegos del otro PC, clic = jugar/votar | MANTENER | — | 💬 cuando es votación |
| F-31 | Tarjeta «Jugando a…» + volver/cerrar | MANTENER | — | ✋ al cerrar juego |
| F-32 | Overlay Ctrl+Mayús+O | MANTENER | Es el centro mientras juegas. Reorganizar en pestañas: **Partida · Juegos · Imagen y sonido · PC**. | 🧭 primera vez: «pulsa Ctrl+Mayús+O» |
| F-33 | Ver el escritorio (casilla) | CAMBIAR | Es un modo, no una casilla: «Ver: Solo el juego / Escritorio». Si no hay permiso, deshabilitado con el motivo. | 💬 ⚠ |
| F-34 | Portapapeles compartido | MOVER | Imagen y sonido › no: va a «PC». Solo visible si el otro PC lo permite. | 💬 |
| F-35 | Enviar archivo | MANTENER | Pestaña PC. | 🔔 al terminar |
| F-36 | Apagar/reiniciar/suspender el otro PC | FUSIONAR | Hoy menú «PC ⏻» y 3 botones en overlay. Un solo menú, solo si hay permiso. | ✋ |
| F-37 | Captura y clip 30 s | MANTENER | Imagen y sonido. | 🔔 «guardado en…» con botón abrir carpeta |
| F-38 | Pantalla completa / ventana | MANTENER | — | — |
| F-39 | **Estirar imagen, pantalla virtual, micrófono, modo juego/escritorio** | NUEVO (UI) | Hoy solo atajos. Botones en Imagen y sonido. | 💬 en pantalla virtual |
| F-40 | Estadísticas encima del vídeo | MANTENER | — | 💬 qué es cada número (tooltip) |
| F-41 | Calidad del vídeo por juego (menú) | MANTENER | — | — |
| F-42 | Mandos conectados y batería | MANTENER | — | ⚠ batería baja → 🔔 |
| F-43 | Título de la ventana del vídeo | CAMBIAR | Solo «Puente — juego en PC»; los datos técnicos al recuadro de estadísticas. | — |
| F-44 | Reconexión automática | MANTENER | — | 💬 «reconectando…» |
| F-45 | Desconectar | MANTENER | — | ✋ si hay juego abierto («se cerrará el juego») |

### 2.5 Partida compartida (jugar juntos)

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-50 | Lista de jugadores con 👑 ⌨ 👁 | MANTENER | Leyenda de iconos. | 💬 |
| F-51 | Acciones admin (dar teclado, admin, espectador, silenciar, expulsar, bloquear) | CAMBIAR | Menú por jugador (clic en su nombre) en vez de 6 botones en fila. | ✋ expulsar/bloquear |
| F-52 | Votaciones (cambiar juego, echar) | MANTENER | — | 🔔 |
| F-53 | Bloquear mandos de los demás | MANTENER | — | 💬 «útil en menús» |
| F-54 | Invitar amigo / grupo, crear código | MANTENER | Un solo botón «Invitar» con las dos formas. | 💬 |
| F-55 | Ajustes de la partida (máx. jugadores, espectadores, cerrar, invitar, cambiar juego, aprobación) | FUSIONAR | **Un único bloque** «Reglas de la partida»: valores por defecto en Ajustes › Compartir este PC, y en vivo en el overlay para el admin. Mismos nombres en ambos. | 💬 |
| F-56 | Chat | MANTENER | — | 🔔 mensaje nuevo con el overlay cerrado (opcional) |
| F-57 | Chat de voz (oculto) | DECIDIR | O se termina y se enseña, o se quita el código. | — |
| F-58 | Teclado como mando (J2) | MANTENER | La ayuda con el mapa de teclas → enlace a la ventana de controles. | 💬 |
| F-59 | Unirse con código / invitaciones | MOVER | Botón «Entrar con código» visible en Inicio y Amigos; invitaciones al centro de avisos. | 🔔 |

### 2.6 Este PC (dejar que jueguen en el mío)

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-60 | Estado «compartiendo / sin compartir» | CAMBIAR | Interruptor grande y claro «Compartir este PC: Sí/No». | 💬 |
| F-61 | Nombre de este PC | MOVER | Ajustes › Este PC. | — |
| F-62 | Sesión en este PC (jugar tú y que se unan) | MANTENER | Botón destacado «Jugar aquí con amigos». | 💬 🧭 |
| F-63 | Peticiones para unirse / jugar (aceptar/rechazar) | CAMBIAR | Hoy: ventana en la app + MessageBox en segundo plano. Unificar en **notificación de Windows con botones** + centro de avisos. | 🔔 |
| F-64 | **Quién puede entrar en este PC y con qué permisos** | ARREGLAR | Hoy inalcanzable. Lista «Accesos» (mis PCs, amigos, invitados) con por cada uno: escritorio, encender/bloqueado, apagar, portapapeles, archivos, horario, límite diario, juegos permitidos, pedir permiso cada vez, quitar acceso. Por defecto prudente. | 💬 ⚠ escritorio completo («podrá ver todo») ✋ quitar |
| F-65 | Historial de partidas | MOVER | Dentro de Accesos (por persona) y resumen en Este PC. | — |
| F-66 | Pantalla de privacidad / silenciar altavoces | MOVER | Ajustes › Compartir › «Mientras juegan en este PC». | 💬 |
| F-67 | Servicio de Windows (bloqueado/recién encendido) + PIN | CAMBIAR | Renombrar «Entrar aunque el PC esté bloqueado o recién encendido»; PIN dentro. | 💬 ⚠ PIN guardado cifrado ✋ admin |
| F-68 | Abrir Puente al encender | FUSIONAR | Con F-67: una opción «Estar siempre disponible» que active lo necesario. | 💬 |
| F-69 | Encendido a distancia (análisis, preparar, probar, amigos) | MOVER | Ajustes › Compartir › Encendido a distancia (asistente paso a paso con el análisis). | 💬 ⚠ BIOS ✋ prueba apaga |
| F-70 | Aviso «se apagará en 1 min» + cancelar | MANTENER | Además 🔔 de Windows. | 🔔 |
| F-71 | Votar/aceptar de quien quiere jugar en este PC (diálogo «Nueva conexión») | FUSIONAR | Con F-63. | — |
| F-72 | Agregar conexión con código / invitado 1-24 h (antiguo) | QUITAR | Lo cubren los códigos de partida (F-54) y los amigos. | — |

### 2.7 Amigos

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-80 | Lista con estado y PCs | MANTENER | — | — |
| F-81 | Añadir amigo, peticiones, bloquear | MANTENER | Peticiones al centro de avisos también. | 🔔 ✋ bloquear/quitar |
| F-82 | Grupos | MANTENER | Plegado por defecto. | 💬 «para invitar a varios a la vez» |
| F-83 | Encender PC de un amigo | MANTENER | — | 💬 |
| F-84 | Invitar a un amigo desde su ficha | NUEVO | «Invitar a mi partida» directamente desde el amigo. | — |

### 2.8 Avisos, bandeja, sistema

| ID | Función | Veredicto | Motivo / propuesta | Soporte |
|---|---|---|---|---|
| F-90 | **Centro de avisos** | NUEVO | Campana en la barra: peticiones (amistad, vincular, unirse), invitaciones, actualizaciones, problemas (sin contraseña, sin compartir…). | 🔔 |
| F-91 | Notificaciones de Windows | NUEVO | Sustituyen globos y MessageBox: alguien quiere jugar/unirse (con Aceptar/Rechazar), invitación, archivo recibido, apagado automático, mando con poca batería. | 🔔 |
| F-92 | Actualizaciones | NUEVO (UI) | Aviso «Puente se ha actualizado a la vX» con novedades (1-3 líneas). | 🔔 |
| F-93 | Bandeja | CAMBIAR | Un solo menú (hoy hay dos según el modo): estado, Abrir Puente, Compartir sí/no, Salir. | — |
| F-94 | Instalar (aviso inferior) | MANTENER | — | 💬 |
| F-95 | Ayuda / atajos | NUEVO | Pantalla «Ayuda»: conceptos (J1/J2, admin, teclado, espectador, solo el juego), lista de atajos, «Enviar registros a soporte». | 💬 |
| F-96 | Autodiagnóstico | NUEVO (UI) | Hoy solo se sube solo; botón «Comprobar que todo va bien» con resultado legible. | 💬 |

### 2.9 Atajos de teclado

| Atajo | Veredicto | Motivo |
|---|---|---|
| Ctrl+Mayús+O (overlay), I (estadísticas), P (captura), G (clip), B (mandos) | MANTENER | Coherentes, fáciles. |
| Ctrl+Mayús+M (voz, muerto) | DECIDIR con F-57 | — |
| Ctrl+Alt+Mayús+Z/F/Q/M/K/N/V/A/S/1-0 | CAMBIAR | Demasiados y difíciles. Proponer: quedarse con **Z (soltar ratón)** y **F (pantalla completa)**; el resto a botones del overlay (F-39). Q (salir) → «Desconectar» del overlay. |
| Alt+Intro, F11 | MANTENER | Estándar. |
| Lista visible de atajos | NUEVO | En Ayuda y al pie del overlay. |

---

## 3. Preguntas para debatir (decisiones de la fase 1)

1. **Sistema antiguo de emparejamiento** (F-27, F-72: ID + código + contraseña + huella): ¿lo quitamos del todo? Todo se haría con cuenta, amigos y códigos de partida.
2. **Chat de voz** (F-57): ¿terminarlo (en una versión aparte) o quitarlo?
3. **Ajustes**: ¿una pantalla «Ajustes» con secciones (Cuenta · Perfil · Apariencia · Jugar en otro PC · Compartir este PC · Avanzado) en vez de repartirlos por Tu perfil y Este PC?
4. **Accesos** (F-64): ¿permisos **por persona** (cada amigo/PC) o **por niveles** (Mis PCs = todo · Amigos = solo jugar · Invitados = solo la partida) con excepción por persona? Recomiendo niveles + excepciones: más fácil para no técnicos.
5. **Atajos Ctrl+Alt+Mayús**: ¿de acuerdo en dejar solo Z y F y pasar el resto a botones?
6. **Notificaciones de Windows** para aceptar/rechazar (F-63, F-91): ¿ok aunque Puente esté minimizado?
7. **Asistente de primera vez** (F-01): ¿sí?
8. ¿Algo que eches en falta o que te moleste que no esté aquí?

---

## 4. Decisiones del debate de la fase 1 (2026-11-27)

1. Emparejamiento antiguo (F-27, F-72): **QUITAR** de la interfaz; todo con cuenta, amigos y códigos de partida.
2. Chat de voz (F-57): **QUITAR de la interfaz** (sin interés por ahora; el código puede quedar apagado).
3. Ajustes: **una pantalla Ajustes** bien ordenada, nombres claros y breve explicación donde haga falta.
4. Accesos (F-64): **niveles con excepciones por persona**.
5. Atajos: **sistema de atajos configurables**; muchas acciones disponibles, no todas con tecla por defecto (ver F-120).
6. Notificaciones de Windows con Aceptar/Rechazar: **sí**.
7. Asistente de primera vez (F-01): **después** de todo el diseño; de momento nada.

### Nuevas funciones pedidas por el usuario (punto 8)

| ID | Función | Propuesta inicial |
|---|---|---|
| F-100 | Chat en pantalla sin abrir el overlay | Mensajes que aparecen unos segundos sobre el vídeo (esquina, semitransparente, se desvanecen) + atajo para escribir sin abrir el overlay. |
| F-101 | Indicador claro de mi papel | Insignia pequeña sobre el vídeo: «🎮 Jugador 2», «👁 Espectador», «⌨ Tienes el teclado», «🔒 Mandos bloqueados»; grande unos segundos al cambiar, luego mínima. |
| F-102 | Lobby de jugadores (lógica) | Ver sección 5. |
| F-103 | Puente dentro del overlay | «Abrir Puente» desde el overlay abre la app completa DENTRO del overlay (como el perfil en el overlay de Steam), no otra ventana. |
| F-104 | Perfiles más personalizables | Ver sección 6. |
| F-120 | Atajos configurables | Ajustes › Atajos: lista de acciones con tecla asignable (y «sin asignar»); detecta choques; restablecer. |

Decisiones (2026-11-27, 2.ª ronda): perfiles **visibles para cualquiera**; chat en pantalla **activado por defecto,
translúcido, y para escribir hay que pulsar una tecla antes** (configurable); **J1 es siempre el dueño del PC**;
**sin botón «Listo»**.

## 5. Lobby de jugadores (lógica, F-102)

- **Huecos J1-J4** = número de mando que ve el juego. **J1 = dueño del PC** (el que juega delante; si no hay nadie
  delante, el primero que entró desde otro PC hace de J1 hasta que el dueño vuelva).
- **Hueco fijo**: quien se desconecta conserva su J unos minutos (reconexión sin perder el sitio).
- **Espectadores** aparte (sin hueco). **Cola de espera** si está llena: al quedar un hueco entra el primero (aviso 🔔).
- **Peticiones** en vez de esperar: espectador → «Quiero jugar»; jugador → «Quiero el teclado». Llegan al admin
  (aceptar/rechazar) y quedan en el chat como mensaje de sistema.
- **Estado de la partida** visible para todos: Esperando · En el menú (mandos bloqueados) · Jugando «X».
- **Mensajes de sistema** en el chat: entra/sale, cambia de papel, cambia de juego, votaciones.
- Admin: el dueño, o en quien delegue (👑). Reglas de la partida (máx. jugadores/espectadores, cerrar, quién
  invita, quién cambia de juego, cómo se aprueba la entrada) — un único bloque, mismos nombres en todos los sitios.

## 6. Perfiles personalizables (F-104)

Visibles para cualquiera. Contenido: nombre, foto, **banner/fondo**, **color de acento**, **marco del avatar**,
**frase/estado**, **juego favorito**, **estadísticas** (horas, partidas, con quién juegas más), privacidad
«mostrar a qué juego» (sí/no). Se ve al pulsar a cualquier jugador (lobby, amigos, cabecera).

---

## 7. FASE 2 — navegación nueva (propuesta para debatir)

### 7.1 Ventana principal

> **Cambio (2026-11-27):** al abrir Puente se entra a un **menú de inicio propio** (P-00), no a Mis juegos. Desde él
> se va a cada sitio; la barra superior pasa a ser secundaria (volver al menú, avisos, estado). Ver fase 3.

```mermaid
flowchart TD
  B[Barra superior] --> I[Inicio · Mis juegos]
  B --> P[Jugar en otro PC]
  B --> C[Compartir este PC]
  B --> A[Amigos]
  B --> N[🔔 Avisos]
  B --> S[⚙ Ajustes]
  B --> H[? Ayuda]
  B --> PF[Avatar → Mi perfil]
  I --> FJ[Ficha del juego]
  P --> FP[Ficha del PC]
  P --> SES[Sesión en otro PC = mismo panel que el overlay]
  C --> LOB[Lobby de la sesión en este PC]
  C --> ACC[Accesos: niveles + excepciones]
  A --> FA[Perfil del amigo]
```

**Barra superior** (siempre): Avatar (→ Mi perfil) · **Inicio** · **Jugar en otro PC** · **Compartir este PC** ·
**Amigos** · 🔔 Avisos (con número) · ⚙ Ajustes · ? Ayuda · estado (compartiendo / jugando en X).

1. **Inicio · Mis juegos** — biblioteca (buscar, ordenar, filtro Todos/Favoritos/Ocultos), «+ Añadir juego»,
   «Entrar con código». Clic = jugar aquí; clic derecho / ⋯ = **Ficha del juego**: Jugar · favorito · ocultar ·
   nombre · carátula · controles (J2) · calidad del vídeo cuando lo juegas en otro PC · tiempo jugado ·
   *Avanzado*: argumentos, abrir como admin, pantalla virtual.
2. **Jugar en otro PC** (antes «Mis PCs») — tarjetas de mis PCs con estado claro y **un botón «Jugar»** que hace lo
   correcto (conectar / unirse como J2 / mirar / encender y conectar). «+ Añadir un PC» (código o pedir vincular).
   **Ficha del PC**: estado · Calidad (Automática / Wi-Fi / Cable / Datos móviles; *Avanzado*: Mbps, fps, resolución,
   códec) · sensibilidad del ratón · pantalla preferida · «Ajustes de ese PC» (se aplican al encenderse) ·
   encendido a distancia (preparado sí/no) · renombrar · quitar de mi cuenta.
   **Conectado sin juego abierto** = el mismo **panel de sesión** que el overlay (7.2), a pantalla completa.
3. **Compartir este PC** (antes «Este PC») — interruptor **Compartir: Sí/No** · quién está ahora · **«Jugar aquí con
   amigos»** (sesión en este PC) → **Lobby** · **Accesos** · historial de partidas.
   **Accesos**: niveles **Mis PCs** (todo) · **Amigos** (jugar a juegos y unirse a partidas; sin escritorio) ·
   **Invitados con código** (solo esa partida, caduca). Cada nivel: escritorio, encender/bloqueado, apagar,
   portapapeles, archivos, pedir permiso cada vez, horario, límite diario, juegos permitidos. Lista de personas
   con **excepciones** (cambiar algo solo para alguien) y «quitar acceso».
4. **Amigos** — Entrar con código · invitaciones · amigos (en línea primero; clic = **perfil**: invitar a mi partida,
   unirme a la suya, encender su PC, quitar, bloquear) · añadir amigo · peticiones · grupos (plegado) · bloqueados.
5. **Mi perfil** — tarjeta personalizable (F-104) + «Editar perfil».
6. **🔔 Avisos** (panel desplegable) — peticiones (amistad, vincular PC, unirse/jugar), invitaciones, novedades de la
   actualización, problemas (sin contraseña, no se está compartiendo…). Cada uno con su acción.
7. **⚙ Ajustes** (secciones, cada opción con frase corta de explicación):
   - **Cuenta y seguridad**: usuario, contraseña, pedir contraseña al abrir Puente, cerrar sesión.
   - **Apariencia**: tema, idioma.
   - **Jugar en otro PC**: calidad según el juego, ahorro con batería (límites), estadísticas, chat en pantalla
     (mostrar sí/no, tecla para escribir), indicador de papel.
   - **Compartir este PC**: nombre del PC · **«Estar siempre disponible»** (servicio + abrir al encender + PIN de
     desbloqueo) · mientras juegan (privacidad, silenciar altavoces) · **reglas de la partida por defecto** ·
     **encendido a distancia** (asistente: analizar → preparar → BIOS → probar).
   - **Atajos** (F-120).
   - **Notificaciones**: qué avisos salen en Windows.
   - **Avanzado**: comprobar que todo va bien (diagnóstico), enviar registros, versión, desinstalar.
8. **? Ayuda** — conceptos (J1/J2, admin, teclado, espectador, solo el juego/escritorio, pantalla virtual), atajos,
   preguntas frecuentes, enviar registros.

### 7.2 Overlay en partida (Ctrl+Mayús+O) — remoto y sesión en este PC

Barra superior: juego y tiempo · ▶ Volver al juego · Desconectar (o «Terminar sesión» si es en este PC).
Pestañas:
- **Partida**: lobby (huecos J1-J4, espectadores, cola, peticiones), chat, invitar / código, reglas (admin),
  bloquear mandos (admin).
- **Juegos**: juegos del PC (clic = abrir o votar), cerrar juego, mis controles.
- **Imagen y sonido** (solo remoto): pantalla completa/ventana, ver solo el juego/escritorio, monitor, estirar,
  pantalla virtual, calidad, sensibilidad, estadísticas, captura y clip, volumen del otro PC, micrófono.
- **PC** (solo remoto, según permisos): portapapeles, enviar archivo, apagar/reiniciar/suspender.
- **Puente**: la app completa dentro del overlay (F-103).

Capas sobre el vídeo (sin overlay): **insignia de papel** (F-101) · **chat translúcido** (F-100) ·
**estadísticas** (F-40).

### 7.3 Bandeja y avisos
- Bandeja (un solo menú): estado · Abrir Puente · Compartir sí/no · Salir.
- Notificaciones de Windows (con botones): alguien quiere jugar/unirse · invitación · petición de amistad ·
  archivo recibido · apagado automático en 1 min · mando con poca batería · actualización instalada.

---

## 8. FASE 3 — mapa de navegación definitivo

Convenciones: `P-xx` = pantalla/panel; `F-xx` = función (sección 2). «Texto» = etiqueta exacta propuesta.
💬 = texto de ayuda (tooltip o frase bajo la opción) · ⚠ aviso · ✋ confirmación · 🔔 notificación de Windows +
centro de avisos. Estados vacíos y errores incluidos. La sesión visual decide el aspecto, **no** el contenido.

### 8.0 Mapa general

```mermaid
flowchart TD
  M[P-00 Menú de inicio] --> J[P-10 Mis juegos]
  M --> O[P-20 Jugar en otro PC]
  M --> C[P-30 Compartir este PC]
  M --> A[P-40 Amigos]
  M --> PF[P-50 Mi perfil]
  M --> S[P-70 Ajustes]
  M --> H[P-80 Ayuda]
  M --> CONT[Continuar: último juego / PC / partida]
  J --> FJ[P-11 Ficha del juego]
  FJ --> CT[P-12 Controles del juego]
  O --> FP[P-21 Ficha del PC]
  O --> ADD[P-22 Añadir un PC]
  O --> SES[P-90 Panel de sesión]
  C --> LOB[P-31 Lobby de la sesión en este PC]
  C --> ACC[P-32 Accesos]
  ACC --> EXC[P-33 Excepciones de una persona]
  A --> PA[P-51 Perfil de otra persona]
  PF --> EP[P-52 Editar perfil]
  M -. siempre .-> N[P-60 Avisos]
  SES --> OV[P-90 = Overlay en partida]
  OV --> PU[Pestaña Puente: la app dentro del overlay]
```

**Barra superior (en todas las pantallas salvo P-00):** «‹ Menú» (vuelve a P-00) · título de la pantalla ·
🔔 Avisos (n) · estado («Compartiendo» / «Jugando en «PC»» / «Sin compartir») · avatar (→ P-50).
Esc = volver atrás.

### P-00 · Menú de inicio
Primera pantalla al abrir Puente. Entradas grandes, en este orden:
1. **«Continuar»** (solo si hay algo): «Volver a «juego» en «PC»» si hay una sesión abierta; si no, «Jugar a «último
   juego»» o «Conectar a «último PC»». 💬 qué hará.
2. **«Mis juegos»** — 💬 «Juega en este PC».
3. **«Jugar en otro PC»** — 💬 «Usa los juegos de otro de tus PCs desde aquí». Subtexto: «2 PCs encendidos».
4. **«Compartir este PC»** — 💬 «Deja que tus amigos o tus otros PCs jueguen en este». Subtexto: estado
   («Compartiendo · nadie conectado» / «Laura está jugando»).
5. **«Amigos»** — subtexto «3 en línea · 1 invitación».
6. **«Mi perfil»**.
7. **«Ajustes»**.
8. **«Ayuda»**.
9. **«Salir»** — ✋ si se está compartiendo: «Si sales, nadie podrá conectarse a este PC. ¿Salir o dejar Puente
   junto al reloj?» [Dejar junto al reloj] [Salir].
Panel lateral: avisos pendientes (máx. 3, con acción directa), amigos en línea jugando (con «Unirme»),
«Entrar con código» (campo + botón).
Sin cuenta: en lugar del menú, pantalla de bienvenida (crear cuenta / vincular) — el asistente F-01 llegará después.

### P-10 · Mis juegos (F-10, F-11, F-13, F-16)
- Buscar · «Orden:» A-Z / Recientes / Más jugados · filtro «Todos / Favoritos / Ocultos».
- «+ Añadir juego» 💬 «Para juegos que Puente no encuentra solo: elige su .exe».
- Tarjetas: clic = **jugar en este PC**; ⋯ / clic derecho = menú: «Jugar» · «★ Favorito» · «Ajustes del juego»
  (→ P-11) · «Controles» (→ P-12) · «Ocultar» (💬 «Lo encuentras en el filtro Ocultos»).
- Vacío: «No hemos encontrado juegos. Pulsa «+ Añadir juego» o abre tu launcher (Steam, Epic…) una vez.»
- La biblioteca se refresca sola; «Buscar juegos nuevos» discreto al pie.

### P-11 · Ficha del juego (F-12, F-14, F-15, F-41)
Carátula, nombre, origen (Steam/Epic…), «Jugado 12 h · última vez ayer».
- «Jugar» · «★ Favorito» · «Ocultar».
- «Nombre» (campo) · «Cambiar carátula…» / «Quitar carátula».
- «Controles para otros jugadores (J2)…» → P-12. 💬 «Cómo juegan con teclado los que se unen a tu partida».
- «Calidad del vídeo al jugarlo en otro PC»: Automática (competitivo/normal/tranquilo) / Competitivo / Normal /
  Tranquilo. 💬 cada opción.
- **Avanzado** (plegado): «Argumentos de inicio» 💬 «Solo si sabes lo que haces (p. ej. -windowed)» ·
  «Abrir como administrador» ⚠ «Windows pedirá permiso cada vez» · «Abrir en una pantalla virtual» 💬 «Con la
  resolución del PC desde el que juegas; útil con los monitores de este PC apagados».

### P-12 · Controles del juego (F-14, F-58)
Ventana sobre la pantalla actual. «Por defecto» / «Personalizados (solo este juego)» · tabla Acción | Tus teclas |
«Asignar» · «El ratón mueve la cámara» + sensibilidad · «Guardar» · «Restablecer» ✋.
💬 «Tus teclas no chocan con las del jugador 1».

### P-20 · Jugar en otro PC (F-20, F-21, F-22)
- Tarjetas de mis PCs: nombre, estado con icono y texto: «Apagado» · «Encendido, libre» · «En uso por «X»
  (jugando a «juego»)» · «Jugando en otro PC» · «Encendiéndose… 1:20».
- Botón único **«Jugar»** según estado: libre → conecta · en uso → menú «Unirme como jugador» / «Solo mirar» ·
  apagado y preparado → «Encender y jugar» (⚠ «Tarda 1-2 minutos») · apagado sin preparar → desactivado,
  💬 «Prepáralo en ese PC: Ajustes › Compartir este PC › Encendido a distancia».
- ⋯ en la tarjeta → P-21.
- «+ Añadir un PC» → P-22.
- Vacío: «Aún no tienes otros PCs en tu cuenta.» + «+ Añadir un PC».

### P-21 · Ficha del PC (F-02, F-23, F-24, F-26)
- Estado, «Jugar».
- **Calidad**: «Automática (recomendada)» / «Wi-Fi» / «Cable» / «Datos móviles» 💬 cada una. **Avanzado**: Mbps
  máximos, fps, resolución, códec 💬 «HEVC: mejor imagen si tu PC lo soporta».
- «Sensibilidad del ratón en ese PC» + «1×».
- «Pantalla preferida» (Automática / 1 / 2 / Todas) — solo si tiene 2+ monitores.
- «Ajustes de ese PC»: reglas de la partida por defecto, privacidad, silenciar altavoces. 💬 «Se aplican aunque
  esté apagado, al encenderse».
- «Encendido a distancia»: «Preparado ✔» / «No preparado» + 💬 cómo.
- «Cambiar nombre» · «Quitar de mi cuenta» ✋ «Ese PC dejará de estar en tu cuenta; tendrás que volver a vincularlo».

### P-22 · Añadir un PC (F-03, F-04)
Dos caminos explicados: **«Con código»** (aquí se genera; en el otro PC: Menú › Jugar en otro PC › Añadir un PC ›
«Tengo un código») y **«Pidiendo vincular»** (en el otro PC escribes tu usuario y aquí lo aceptas → 🔔).

### P-30 · Compartir este PC (F-60, F-62, F-65)
- Interruptor grande **«Compartir este PC»** Sí/No. 💬 «Mientras esté en Sí, tus PCs y amigos con permiso pueden
  conectarse». ⚠ si No: «Nadie puede conectarse».
- «Ahora mismo»: quién está conectado y a qué juega · «Desconectar a «X»» ✋.
- **«Jugar aquí con amigos»** → P-31. 💬 «Juegas tú en este PC y tus amigos se unen desde los suyos».
- «Accesos» → P-32. Subtexto: «Mis PCs: todo · Amigos: solo jugar · 2 excepciones».
- «Historial» (plegado): últimas partidas (quién, cuándo, cuánto, qué).
- Enlace «Más ajustes para compartir» → P-70 › Compartir este PC.

### P-31 · Lobby (sesión en este PC; también pestaña Partida del overlay) (F-50…F-56, F-102)
- Estado de la partida: «Esperando» / «En el menú (mandos bloqueados)» / «Jugando a «X»».
- Huecos **J1** (dueño) · J2 · J3 · J4 con avatar, nombre e iconos (⌨ teclado, 👑 admin, 🎮 mando/⌨ teclado como mando).
  Hueco reservado: «J3 · «Ana» (reconectando, 2:00)».
- **Espectadores** · **Cola** («Esperando hueco: «Pepe»»).
- Peticiones: «Ana quiere jugar» / «Ana quiere el teclado» [Aceptar] [Rechazar] (🔔 al admin).
- Clic en un jugador → menú: «Ver perfil» · (admin) «Dar teclado» · «Hacer admin» · «Pasar a espectador» /
  «Pasar a jugador» · «Silenciar en el chat» · «Expulsar» ✋ · «Bloquear» ✋ «No podrá volver a esta partida».
  (no admin) «Votar para echarle».
- «Invitar» → amigo / grupo / «Crear código» (dura, personas, contraseña, «como espectador»).
- «Bloquear mandos de los demás» (admin) 💬 «Para que nadie toque los menús mientras eliges».
- «Reglas de la partida» (admin, plegado): «Jugadores como máximo» · «Espectadores como máximo» · «Quién deja
  entrar»: El admin / Yo (dueño) / Entran directamente · «Los demás pueden invitar» · «Los demás pueden abrir y
  cambiar de juego» · «Cerrar la partida (no entra nadie más)». Mismos nombres en P-70.
- Chat de la partida (mensajes de sistema en gris).
- (sesión en este PC) «Terminar sesión» ✋ «Los que se hayan unido saldrán».

### P-32 · Accesos (F-64)
Tres niveles, cada uno una tarjeta con sus permisos (casillas con 💬):
| Permiso | Mis PCs | Amigos | Invitados con código |
|---|---|---|---|
| Jugar a mis juegos | ✔ | ✔ | solo el juego de la partida |
| Unirse a una partida en curso | ✔ | ✔ | ✔ |
| Ver y controlar el escritorio ⚠ «Podrá ver todo lo que hay en tu pantalla» | ✔ | ✖ | ✖ |
| Entrar con el PC bloqueado / encenderlo | ✔ | ✖ | ✖ |
| Apagar, reiniciar o suspender | ✔ | ✖ | ✖ |
| Portapapeles compartido | ✔ | ✖ | ✖ |
| Enviarme archivos | ✔ | ✖ | ✖ |
| Pedirme permiso cada vez | ✖ | ✔ | ✔ |
| Horario / límite diario / juegos permitidos | sin límite | sin límite | — |
(valores = por defecto; editables por nivel)
- «Personas con acceso»: lista (PCs de mi cuenta, amigos que han entrado, invitados vigentes) con su nivel y
  «excepciones: 2». Clic → P-33.
- Amigos nuevos usan el nivel Amigos sin hacer nada.

### P-33 · Excepciones de una persona
Su perfil resumido · nivel · cada permiso con «Como su nivel / Sí / No» · horario · límite diario · juegos
permitidos · historial · «Quitar acceso» ✋.

### P-40 · Amigos (F-80…F-84, F-59)
«Entrar con código» · invitaciones («Ana te invita a «juego»» [Unirme] [Ignorar]) · «Tus amigos» (en línea primero;
estado «jugando a X en «PC» (2/4)» + «Unirme») · «Añadir amigo» · peticiones recibidas/enviadas · «Grupos» (plegado,
💬 «Para invitar a varios a la vez») · «Bloqueados» (plegado). Clic en amigo → P-51.

### P-50 · Mi perfil / P-51 · Perfil de otra persona / P-52 · Editar perfil (F-08, F-104)
Tarjeta: banner, avatar con marco, nombre, frase, color de acento, juego favorito, estadísticas, «jugando a…» (si lo
permite). P-51 añade acciones: «Añadir amigo» / «Invitar a mi partida» / «Unirme» / «Encender su PC» / «Quitar» ✋ /
«Bloquear» ✋. P-52: nombre, foto, banner, color, marco, frase, juego favorito, «Mostrar a qué juego» Sí/No.
💬 «Tu perfil lo puede ver cualquiera con quien coincidas».

### P-60 · Avisos (F-90, F-92)
Panel desplegable desde 🔔: cada aviso con su acción (Aceptar/Rechazar/Unirme/Ver). Tipos: amistad, vincular PC,
alguien quiere jugar/unirse, invitación, actualización («Puente se ha actualizado a la versión X: …»), problemas
(«Tu cuenta no tiene contraseña» → Ajustes; «Este PC no se está compartiendo» → P-30). «Marcar todo como leído».

### P-70 · Ajustes
Secciones (menú lateral), cada opción con su 💬:
- **Cuenta y seguridad** (F-05, F-06): usuario · «Cambiar contraseña» · «Pedir mi contraseña al abrir Puente en este
  PC» 💬 «Útil si este PC lo usa más gente» · «Cerrar sesión en este PC» ✋.
- **Apariencia** (F-09): Tema · Idioma.
- **Jugar en otro PC** (F-28, F-100, F-101, F-40): «Calidad según el juego» · «Ahorro con batería» + límites
  (resolución, fps, Mbps) · «Estadísticas encima del vídeo» · «Chat en pantalla» (Mostrar Sí/No · «Tecla para
  escribir») · «Mostrar mi papel en la partida».
- **Compartir este PC** (F-61, F-66, F-67/68, F-55, F-69): «Nombre de este PC» · **«Estar siempre disponible»**
  💬 «Puente arranca con Windows y deja entrar aunque el PC esté bloqueado» (✋ permiso de administrador) + «PIN de
  Windows para desbloquear solo» ⚠ «Se guarda cifrado en este PC» · «Mientras juegan en este PC»: «Pantalla de
  privacidad» 💬 · «Silenciar mis altavoces» 💬 · «Reglas de la partida por defecto» (mismas que P-31) ·
  **«Encendido a distancia»** → asistente: 1 Analizar (resultado legible + «Copiar el análisis») · 2 Preparar
  (✋ admin) · 3 BIOS (guía de su placa) · 4 Router (UPnP) · 5 Probar (✋ «El PC se apagará ahora») · casillas
  «Permitir encenderlo a distancia» / «Mis amigos también».
- **Atajos** (F-120): lista por categorías (Partida, Imagen, Calidad, Sonido, Juego y PC) con tecla o «Sin asignar»,
  «Cambiar», aviso de choque, «Restablecer todo» ✋.
- **Notificaciones** (F-91): qué avisos salen en Windows (cada tipo Sí/No).
- **Avanzado** (F-96, F-94): «Comprobar que todo va bien» (diagnóstico legible) · «Enviar registros» · versión ·
  «Instalar Puente» (si no lo está) · «Desinstalar» ✋.

### P-80 · Ayuda (F-95)
Conceptos (J1/J2, admin 👑, teclado ⌨, espectador 👁, solo el juego / escritorio, pantalla virtual, sesión en este
PC) · Atajos actuales · Preguntas frecuentes (no se ve, va a tirones, no se oye, no encuentra mi juego) ·
«Enviar registros».

### P-90 · Panel de sesión = Overlay en partida (F-30…F-45, F-103)
Mismo panel en dos sitios: overlay (Ctrl+Mayús+O sobre el juego) y pantalla completa de Puente cuando estás
conectado sin juego. Barra: juego + tiempo · «▶ Volver al juego» · «Desconectar» ✋ si hay juego («Se cerrará
«juego»») / «Terminar sesión» (en este PC).
Pestañas:
1. **Partida** = P-31.
2. **Juegos**: juegos del PC (clic = abrir o «Proponer» si es votación 💬) · «Cerrar juego» ✋ · «Mis controles» (P-12).
3. **Imagen y sonido** (remoto): «Pantalla completa / Ventana» · «Ver: Solo el juego / Escritorio» (sin permiso:
   desactivado + motivo) · «Pantalla» · «Estirar: Auto / Sí / No» · «Pantalla virtual» 💬 · «Calidad» (rápida:
   Automática/Competitivo/Normal/Tranquilo) · «Sensibilidad del ratón» · «Estadísticas encima del vídeo» ·
   «Captura» / «Guardar los últimos 30 s» (🔔 «Guardado en…» [Abrir carpeta]) · «Volumen del otro PC» ·
   «Micrófono» · Mandos conectados y batería (⚠ ≤20 % → 🔔).
4. **PC** (remoto, según permisos): «Portapapeles compartido» · «Enviar archivo…» (🔔 al terminar) · «Apagar /
   Reiniciar / Suspender» ✋.
5. **Puente**: la app completa (P-00 y todo lo demás) dentro del overlay; «‹ Volver a la partida».

### 8.1 Capas sobre el vídeo (sin abrir el overlay)
- **Insignia de papel** (F-101), esquina superior derecha: «🎮 J2» · «👁 Espectador» · «⌨ Tienes el teclado» ·
  «🔒 Mandos bloqueados» · «👑 Admin». Grande 3 s al cambiar; luego mínima.
- **Chat translúcido** (F-100), esquina inferior izquierda: últimos mensajes, se desvanecen a los 8 s. Para escribir:
  pulsar la tecla de chat (por defecto **Ctrl+Mayús+T**, configurable; una tecla sola llegaría al juego) → campo; Intro envía, Esc cancela.
- **Estadísticas** (F-40), esquina superior izquierda (Ctrl+Mayús+I).
- **Título de la ventana**: solo «Puente — «juego» en «PC»».

### 8.2 Atajos (F-120) — por defecto
| Acción | Por defecto |
|---|---|
| Abrir/cerrar overlay | Ctrl+Mayús+O |
| Estadísticas | Ctrl+Mayús+I |
| Captura / Últimos 30 s | Ctrl+Mayús+P / Ctrl+Mayús+G |
| Bloquear mandos (admin) | Ctrl+Mayús+B |
| Escribir en el chat | Ctrl+Mayús+T |
| Soltar el ratón | Ctrl+Alt+Mayús+Z |
| Pantalla completa | Ctrl+Alt+Mayús+F · F11 · Alt+Intro |
| Mostrar/ocultar chat en pantalla · ver jugadores · pedir/devolver teclado · espectador/jugador · copiar código · invitar al último amigo · solo juego/escritorio · siguiente monitor · estirar · zoom · arreglar imagen · bajar calidad ya · perfil de calidad · ahorro batería · silenciar otro PC · volumen ± · micrófono · controles del juego · cerrar juego · reconectar · volver a Puente · pausa de entrada | Sin asignar |
Quitados: Ctrl+Alt+Mayús+Q/M/K/N/V/A/S/1-0 (pasan a botones o a atajos asignables). Chat de voz: fuera.

### 8.3 Bandeja y notificaciones
- Bandeja (único menú): estado · «Abrir Puente» · «Compartir este PC» ✔ · «Salir».
- Notificaciones de Windows (configurables en P-70): «X quiere jugar en tu PC» [Aceptar] [Rechazar] · «X quiere
  unirse a tu partida» [Aceptar] [Rechazar] · «X te invita a «juego»» [Unirme] · «X quiere ser tu amigo» [Aceptar] ·
  «Archivo recibido: …» [Abrir] · «Este PC se apagará en 1 minuto» [Cancelar] · «Mando con poca batería» ·
  «Puente se ha actualizado a la versión X».

### 8.4 Fuera de la interfaz (se quita)
Emparejamiento antiguo (ID+código+contraseña+huella, pantallas AddHost/Password/AddClient), chat de voz, atajos
Ctrl+Alt+Mayús salvo Z y F, menú de bandeja del modo consola, título largo del vídeo.

---

## 9. Plan de implementación (decidido 2026-11-27)
Primero TODA la funcionalidad y la reorganización con el aspecto actual (egui); el diseño visual P3R va al final.
Versiones: R1 estructura (P-00, barra, P-70 Ajustes, P-11, P-21, quitar emparejamiento antiguo y voz, textos) ·
R2 Accesos (P-32/P-33) · R3 lobby + overlay con pestañas + Puente en el overlay · R4 capas sobre el vídeo ·
R5 avisos + notificaciones de Windows · R6 atajos configurables · R7 perfiles personalizables (servidor).
- **R1 hecha (2026-11-27)**: P-00 menú de inicio (Continuar, entradas, avisos con acción, entrar con código, amigos
  jugando, Salir con confirmación), barra nueva («‹ Menú/Volver», título, 🔔, estado, avatar; Esc = volver), P-70
  Ajustes (Cuenta y seguridad · Apariencia · Jugar en otro PC · Compartir este PC · Atajos (solo lista) · Avanzado),
  P-10 con filtros y «+ Añadir juego», P-11 ficha del juego, P-21 ficha del PC (calidad por PC con preajustes →
  Profile.pc_quality; sensibilidad; pantalla; ajustes remotos; encendido; renombrar; quitar con confirmación), P-22,
  P-30 con interruptor Compartir (Profile.sharing; host::access_denied lo respeta), P-80 Ayuda. Quitado el
  emparejamiento antiguo (AddHost/Password/AddClient, select_host, connect, play). Título del vídeo corto.
  Código: app/src/ui/pantallas.rs (hijo de ui.rs). Pendiente para R3/R6: quitar atajos Ctrl+Alt+Mayús (faltan botones).
- **R2 hecha (2026-11-27)**: Profile.access (mine/friends/guests: Perms) + Profile.access_ex (usuario → PermsOver,
  con `blocked`); profile::effective(); host::peer_cfg aplica nivel (owner → Mine; invitado amigo → Friend; si no →
  Guest) + excepción; emparejamientos antiguos con sus permisos. UI app/src/ui/accesos.rs: P-32 (niveles editables,
  personas, «poner una excepción» por usuario, conexiones antiguas) y P-33 (permitir/bloquear, Sí/No/Como su nivel,
  horario, límite, juegos, historial). Test profile::tests_accesos.
- **R3 hecha (2026-11-27)**: lobby en room.rs (huecos J1-J8 con J1 = dueño delante, hueco guardado RESERVE_SECS=180
  al desconectarse, cola si está llena (entra mirando), WantPlay / RequestKeyboard / Deny, estado esperando/menu/jugando,
  mensajes de sistema; test lobby_huecos_cola_y_reconexion) + ui/lobby.rs (mismo lobby para dueño y PC1; menú por
  jugador con confirmación). Overlay remoto con pestañas Partida · Juegos · Imagen y sonido · PC · Puente (la app
  completa dentro: screen_content), overlay local con Partida · Juegos · Puente, pantalla de sesión en ventana con las
  mismas pestañas. ui/overlay.rs: botones de estirar, pantalla virtual, micrófono, modo del ratón, calidad del juego.
  Atajos Ctrl+Alt+Mayús: solo Z y F. Confirmación al cerrar juego, desconectar con juego abierto y terminar sesión.
- **R4 hecha (2026-11-27)**: win/hud.rs con 3 capas (0 estadísticas arriba-izq., 1 papel arriba-der., 2 chat abajo-izq.).
  client.rs: badge_for(RoomView) (J/espectador/cola/teclado/admin/mandos bloqueados; grande 3 s y luego corto; oculto si
  estás solo), HUD_CHAT (últimos 6, visibles 8 s), Ctrl+Mayús+T = escribir sin overlay (suelta la captura para recibir
  WM_CHAR; Intro manda por CHAT_OUT, Esc cancela; nada llega al juego). Profile.chat_overlay / role_badge (Ajustes ›
  Jugar en otro PC).
- **R5 hecha (2026-11-27)**: win/toast.rs (WinRT ToastNotification con botones; AUMID «Puente.App» registrado en
  HKCU\Software\Classes\AppUserModelId; los clics llegan por Activated a una cola) + ui/avisos.rs (tipos: jugar, unirse,
  invitacion, amistad, conexion, archivo, apagado, bateria, actualizacion; Profile.notif_off; Ajustes › Notificaciones con
  «Probar un aviso»; botones: approve, lask (dueño), rask (admin remoto), invite, friend, cancelshutdown, open). Campana =
  desplegable con el centro de avisos (añade actualización y peticiones para unirse). Bandeja única: estado, Abrir,
  ✔ Compartir este PC (TrayFlags.toggle_share), Salir. host.rs: conexión y archivo recibido → aviso de Windows.
  Profile.last_build para «Puente se ha actualizado».
- **R6 hecha (2026-11-27)**: atajos.rs (Combo ctrl/alt/shift/scancode, 25 acciones en 5 grupos, por defecto o sin
  tecla, effective/action_for/conflict; test atajos_configurables). Profile.shortcuts (acción → combo, «» = sin tecla).
  client.rs: despachador único (SWALLOW para que el «soltar» no llegue al juego; run_action: overlay, chat, chat_toggle,
  players (lista 5 s), lockpads, ask_keyboard (WantPlay/RequestKeyboard por ROOM_OUT), stats, release, screenshot, clip,
  desktop, mouse_mode, next_monitor, stretch, virtual, fix_image (IDR_REQ), lower_quality (½ Mbps, ≤720p), quality_kind
  (ciclo por juego), battery, mic, controls (abre overlay + controles), close_game (doble pulsación), back_to_puente,
  input_pause) con aviso corto en la esquina (FLASH). Ajustes › Atajos: Cambiar/Quitar/Por defecto, choque → se quita
  al otro, aviso si no lleva Ctrl/Alt. Pendiente (no hechas): volumen/silenciar el otro PC, zoom, copiar código,
  invitar al último, reconectar. Los atajos de la sesión local (hotkeys.rs, Ctrl+Mayús+O/B) siguen fijos.
- **R7 hecha (2026-11-27)**: servidor: AccReq SetProfile/SetProfileImage/GetProfile, AccResp Profile/ProfileImage
  (imágenes aparte, ≤48 KB base64), Store.profiles (test perfiles_publicos). Cliente: account::public_profile (caché 1 min)
  y publish_profile; Profile.card (frase, color, marco 0-3, juego favorito, mostrar a qué juego) + banner 600×200 JPEG;
  profile::stats_json (horas, juegos, partidas, con quién juegas más). ui/perfil.rs: tarjeta (banner, avatar con marco,
  frase, juego, estadísticas), P-50 con edición, P-51 (añadir/quitar amigo, bloquear, encender su PC, accesos). Se abre
  desde Amigos (nombre), el lobby (doble clic / «Ver perfil») y dentro del overlay (pestaña Puente). Publicación al
  empezar, al editar y cada 10 min. Privacidad: sin «mostrar a qué juego», el estado a los amigos va sin juego.
  **Orden de despliegue: primero el servidor (contenedor signal), luego el cliente.**
