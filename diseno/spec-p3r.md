# Spec de diseño: Puente × Persona 3 Reload × Steins;Gate (opening)
Estado: ANÁLISIS v1 (2026-11-26). NO aplicar hasta que Puente esté funcionalmente cerrado.
Dirección: la BASE es la lógica y el estilo de los menús de P3R. Steins;Gate (SG) solo aporta capa gráfica (motivos, texturas) y alguna transición. Makise Kurisu sustituye a Makoto como figura recurrente.

## 0. Fuentes
- `videos/p3r.mp4`: «Pause Menu - Persona 3 Reload», 167 s, 720p60. Hojas: `videos/p3r/hoja_*`, `p3r/fijo/h_*` (1 frame/4 s), tramos a 20 fps en `p3r/tramo_*`.
- `videos/sg.mp4`: opening sin créditos de SG, 120 s, 720p60. Hojas: `videos/sg/hoja_*` (h2 = 13-15 s, h5 = 29-37 s, h8 = 51-57 s, h11 = 81-85 s; tramos rápidos: 10-20, 25-40, 50-55 y 80-85 s).
- Tiempos medidos a 20 fps (1 frame = 50 ms) → precisión de ±50 ms.

## 1. Principios de UI de programa (lo que no se negocia)
1. **Jerarquía:** 1 foco por pantalla; lo seleccionado es 2-3× más grande o pesado que lo demás.
2. **Consistencia:** mismas posiciones fijas (título, ayuda, atajos) en todas las pantallas → el usuario no busca.
3. **Navegación predecible:** profundidad ≤ 3; «atrás» siempre en el mismo sitio y con la misma tecla (Esc/B); pestañas con L/R ↔ Ctrl+Tab/←→.
4. **Feedback inmediato:** el cursor responde en ≤ 1 frame (≤ 16 ms); la animación decora, nunca bloquea. Input aceptado durante transiciones (se puede saltar).
5. **Legibilidad > estilo:** el texto funcional (listas, datos, ajustes) es horizontal y con contraste AA (4.5:1); la inclinación y la tipografía expresiva quedan para títulos y la opción seleccionada.
6. **Ratón y teclado/mando de primera clase:** hover = selección; todo lo que es «diagonal» necesita un hitbox rectangular generoso.
7. **Accesibilidad:** modo «reducir movimiento» (transiciones → fundido de 120 ms) y nada que dependa solo del color.

## 2. P3R: estructura reutilizable (layout, jerarquía, timing, movimiento)
### 2.1 Arquitectura de pantallas
- **Menú raíz:** lista vertical de 9 verbos (SKILL, ITEM, EQUIP, PERSONA, STATS, QUEST, SOCIAL LINK, CALENDAR, SYSTEM) en el centro-izquierda, escalonada en diagonal (cada línea desplazada ~+15 px a la derecha) y rotada ~-12°. La figura del protagonista ocupa la mitad izquierda, cortada por el borde (no se ve entera).
- **Esquinas fijas, en todas las pantallas:**
  - arriba-izq.: dato global (dinero «¥47,407» en una caja pequeña);
  - abajo-der.: «guide line» en 2 niveles (una pregunta en cursiva, p. ej. «Whose stats do you want to view?» o «View/Change Equipment», y debajo los atajos «Ⓑ Confirm Ⓐ Back»).
  - **→ Traducción a programa:** barra de estado abajo-derecha = descripción contextual + atajos. Reutilizable al 100 %.
- **Submenú:** el título del submenú aparece GIGANTE, recortado y semitransparente como marca de agua (EQUIP, PERSONA, DICTIONARY, CONFIG, REWIND, SOCIAL LINK); el contenido va encima. Así cada pantalla tiene identidad sin ocupar espacio útil.
- **Pestañas:** «‹ L  [Requests] Missing Persons  R ›», una píldora blanca para la activa y texto plano para el resto. Lo mismo en Tutorial (Battle / Dungeon / Daily Life / Fusion / System).
- **Listas:** fila seleccionada = barra blanca opaca que sobresale a la izquierda + texto oscuro + filo rojo/rosa; las no seleccionadas = texto claro sobre fondo oscuro translúcido. Columna de detalle a la derecha o debajo («Effect», «Task», descripción).
- **Ficha de detalle (Stats/Social Link):** número enorme (nivel o rango, «3», «5», «10 MAX») como elemento gráfico, cabecera en franja blanca diagonal, retrato grande a la derecha, datos en bloque compacto a la izquierda y etiqueta de estado («LEADER», «PARTY», «RESERVE») en caja negra con un cuadro rojo.
- **Navegación entre registros:** «‹ L ·····•··· R ›», una barra de puntos con la posición actual (página n de N). Muy útil en programa (perfiles, PCs).
- **Lista con estado (Quest):** No. | Nombre | Fecha límite | Estado (badge «In Progress» o «Rescued»). Equivale a una tabla de programa con chips de estado.
- **Guardar/Rewind:** filas-ranura grandes con fecha y hora, ubicación, nivel y tiempo; la seleccionada se expande (más alta, más datos) → patrón «fila expandible».

### 2.2 Geometría
- Eje dominante: **diagonal ~10-15°** (franjas, textos de menú, cortes de pantalla). Formas: paralelogramos, triángulos de corte, franjas paralelas (3-4 rayas negras y blancas tras el número grande), arcos/círculos enormes (Calendar y System usan un disco gigante como máscara).
- Nada «flota» centrado: todo se ancla a un borde o se sale de él (bleed).
- Las capas se superponen con recortes duros, no con sombras difusas. Contornos finos de color.

### 2.3 Movimiento y timing (medido)
| Evento | Duración | Coreografía |
|---|---|---|
| Abrir menú (desde el juego) | ~550 ms | 0-100 ms congelado → 100-300 ms salpicadura de «agua/tinta» que tapa la escena → 300-450 ms la figura entra deslizándose y las palabras aparecen con fundido escalonado → 500-550 ms la barra roja de selección se «dibuja» de izquierda a derecha |
| Mover el cursor (raíz) | 1 frame + ~100 ms | el cambio de foco es instantáneo: la palabra nueva crece de golpe (escala ~1.6×, negra con contorno blanco) y la barra roja salta detrás; ~100 ms de rebote/temblor. La anterior vuelve a su tamaño sin animar |
| Reposo con foco | continuo | la barra roja «vibra» y la figura deriva levemente (parallax lento) → la pantalla nunca está muerta |
| Entrar en submenú | ~250-300 ms | cortina diagonal oscura (triángulo) barre la lista (100 ms) → las filas nuevas entran escalonadas ~40-50 ms por fila → el título-marca de agua entra a la vez |
| Confirmar en una lista | ~150 ms | la fila parpadea (rosa) 1 frame → barra negra horizontal barre → aparece la lista siguiente |
| Volver atrás | ~150 ms | el inverso, más rápido que entrar (asimetría deliberada: volver se siente ágil) |
| Cambiar de ficha (L/R) | ~450-500 ms | la ficha sale → franjas blancas cruzan en diagonal (150 ms) → el número grande entra → el panel de datos desliza desde la izquierda → la etiqueta de estado aparece la última (pop) |
- **Curvas:** entradas con ease-out fuerte (rápido al inicio y frenada larga, ~cubic-bezier(.2,.9,.1,1)); salidas con ease-in corto. Pequeño overshoot solo en el elemento seleccionado.
- **Regla de ritmo:** el feedback del input es instantáneo; la decoración llega después. Las salidas siempre duran menos que las entradas.

### 2.4 Feedback de selección (capas, de abajo arriba)
1. Cambio de tamaño/peso del texto (instantáneo). 2. Barra/forma de acento detrás (roja). 3. Cambio de texto en la línea guía. 4. Micro-movimiento en reposo. (Además en el juego: sonido; en Puente: opcional y silenciable).

## 3. P3R: estilo propio (lo que se SUSTITUIRÁ)
- **Paleta:** azul profundo (#0A1E8C aprox.) → cian (#29C8F0) en degradado vertical «submarino» con cáusticas de luz; blanco puro para paneles; negro para tipografía grande; **acento rojo/rosa** (#E8173C / #FF3D7F) SOLO para selección y etiquetas. HP cian y SP amarillo en las barras.
- **Tipografía:** sans condensada, en cursiva y muy pesada para menús y títulos (tipo «Futura Condensed ExtraBold Oblique»); números enormes en sans negra; texto de datos en sans/serif humanista pequeña y horizontal. Mayúsculas en los menús.
- **Motivos:** agua, burbujas, salpicaduras, cartas de tarot (arcanos), el protagonista con auriculares, mariposas/pétalos rosas como partículas, fondo con la escena del juego tintada de azul.
- **Assets:** retratos en escala de grises con un único color de acento por personaje (Ken naranja, Akihiko rojo) → muy reutilizable como técnica.

## 4. Steins;Gate opening: capa gráfica (secundaria)
- **Paleta:** casi monocroma: blancos lavados, grises fríos, negro y **un único acento violeta/índigo** (#5A3FA0 aprox.) en manchas translúcidas; toques verde-agua apagados en los relojes. Contraste alto y muchas zonas sobreexpuestas.
- **Motivos:** planos técnicos/esquemas (círculos, retículas, cotas, cruces de registro) superpuestos; **engranajes** gigantes en silueta; **relojes de bolsillo** con números romanos en cascada; ruido de datos con barras verticales tipo glitch; ecuaciones de pizarra; retratos a lápiz y tinta en grises con doble exposición.
- **Animación (tramos rápidos):** cortes cada 0.3-0.5 s, dobles exposiciones y fundidos aditivos a blanco, zooms y rotaciones lentas de los engranajes y relojes bajo cortes rápidos, glitch de barras verticales como transición, destellos (flash a blanco de 1-2 frames).
- **Kurisu:** retrato B/N con un único acento (pelo rojizo/castaño desaturado, o el violeta de la paleta), aplicando la misma técnica que los retratos de P3R (gris + 1 color).

## 5. Viable en programa / solo en juego
| Elemento | Programa | Nota |
|---|---|---|
| Esquinas fijas (dato global, guía + atajos) | ✅ | núcleo de usabilidad |
| Selección = escala + barra de acento instantáneas | ✅ | |
| Título gigante como marca de agua | ✅ | identidad sin coste de espacio |
| Pestañas en píldora con L/R | ✅ | + Ctrl+Tab y clic |
| Paginador de puntos «L ···•·· R» | ✅ | perfiles y PCs |
| Fila expandible al seleccionar (Rewind) | ✅ | lista de conexiones |
| Ficha con número enorme y franjas | ✅ | detalle de PC o perfil (número = ping/fps/nº de PC) |
| Entradas escalonadas de 40-50 ms y asimetría entrada/salida | ✅ | |
| Menú raíz con texto rotado y escalonado | ⚠️ | solo en la pantalla de inicio; nunca en listas largas ni ajustes |
| Figura grande del personaje (Kurisu) | ⚠️ | inicio y estados vacíos; fuera en pantallas densas o durante el streaming |
| Partículas y vibración continua | ⚠️ | apagar mientras hay streaming (CPU/GPU) y con «reducir movimiento» |
| Salpicadura de apertura de 550 ms | ⚠️ | solo al arrancar la app o en el overlay, y saltable |
| Glitch, flashes a blanco y cortes rápidos de SG | ⚠️ | solo transiciones breves (≤ 200 ms) y sin flashes intensos (fotosensibilidad) |
| Escena 3D de fondo tintada | ❌ | sustituir por textura estática de esquemas o engranajes |
| Sonido en cada movimiento | ❌/opcional | |

## 6. Tokens propuestos (borrador, a validar con el estilo final)
- **Duraciones:** `instant 0`, `micro 100ms`, `exit 150ms`, `enter 280ms`, `hero 500ms`, `stagger 45ms/fila`.
- **Curvas:** `enter cubic-bezier(.2,.9,.1,1)`, `exit cubic-bezier(.5,0,.9,.4)`, `pop` con overshoot de 1.06.
- **Ángulo:** `skew -12°` (títulos y acentos), 0° en los datos.
- **Paleta DECIDIDA (2026-11-26): SIN AZUL.** Como el opening de SG con los valores invertidos: dominante negro/gris muy oscuro (#0B0B0D, #16161A, #24242A), blanco (#F2F2F0) para paneles y texto de foco, y **rojo Kurisu** (pelo #B23A2C; selección de UI #C4372D; corbata #8E1F22) como único acento: selección, etiquetas y estados. Sin violeta. Grises medios (#6B6B72) para el texto secundario. Las texturas de SG (esquemas, engranajes, relojes) en gris sobre negro, a baja opacidad.
- **Tipografía:** display condensada oblicua pesada (licencia libre, p. ej. «Barlow Condensed ExtraBold Italic») + texto «Inter» / «Noto Sans».

## 7. Decisiones pendientes
- ~~Azul vs monocromo~~ → resuelto: sin azul (§6).
- Asset de Kurisu: el usuario tiene 2 imágenes de referencia de un mismo dibujante; hay que desarrollar las partes no visibles y una versión más 3D (ver §8).
- Tecnología UI de Puente y coste real de las animaciones (revisar al aplicar).
- Mapear las pantallas de Puente (inicio, Conectarme, Mis conexiones, perfil, ajustes, overlay) a los patrones de §2.1.

## 8. Kurisu
Plan A+C decidido (2026-11-26), con dos atuendos: chaqueta + camisa y bata de laboratorio; pelo más rojo, como en el anime. Todo en `diseno/kurisu/plan.md`.

## 9. Logo (decidido 2026-11-30)
- Dos versiones, con el sigilo Geass en «V» (ave con muesca central, según la referencia del usuario) delante de un engranaje de 12 dientes:
  - **oscuro (G1):** fondo #0B0B0D, engranaje #24242A y sigilo rojo #C4372D con brillo;
  - **claro (G2):** fondo #F2F2F0, engranaje negro y el mismo sigilo del G1 (con brillo).
  - Uso previsto: tema oscuro y tema claro (o el oscuro como principal); se decide en el rediseño.
- Archivos: `logo/final/{oscuro,claro}/` (svg, png 16-1024, .ico). Generador: `logo/geass2.py` (g1/g2). Descartadas: `logo/variantes/` (A-F, la C llegó a elegirse), `variantes2/` (G3-G6) y `variantes3/` (ojos).
- Aplicar al .exe, la ventana y la barra de tareas junto con el rediseño visual completo, no antes.
- Si Puente se publica algún día: sustituir el sigilo por un símbolo propio, porque es de Code Geass.
