# Prueba total de Bridge;Gate (diseño)

Objetivo: una sola prueba que recorra **todo el programa actual** (pantallas del rediseño p5,
sala, overlay, conexión PC1↔PC2, ventana, sistema) y que se pueda lanzar **entera o por partes**.
Sustituye a las tres pruebas antiguas (autoprueba, prueba del overlay, cruzada), que eran de antes del
rediseño, y las reutiliza por dentro donde sirven.

## Cómo se lanza

- Workflow `prueba-total.yml` (a mano): entrada `partes` = `todo` o lista (`pantallas,overlay,…`),
  `build` (vacío = última publicada) y `pc1` (sí/no: si el portátil participa).
- Local: `puente --prueba-total SALIDA partes`.
- Resultado: `informe.md` (✅/❌ por paso, con detalle), `fotos/` (PNG por paso) y `video/` (tiras de
  fotogramas de las animaciones) → Release `prueba-total-N`. Claude revisa fotos e informe.

## Motor común

- **Guion por parte**: lista de pasos `ir PANTALLA`, `tecla K`, `clic X Y` (coordenadas del lienzo
  1920×1080), `rueda N`, `escribir TEXTO`, `esperar MS`, `foto NOMBRE`, `tira NOMBRE MS` (fotos cada
  33 ms), `comprobar COSA`.
- La app obedece por `orden.txt` / `estado.json` (como ui/prueba.rs) y además informa: pantalla actual,
  pestaña, modal abierto, foco de texto, overlay visible, último sonido, avisos de error.
- **Comprobaciones automáticas en cada foto**: pantalla no negra ni vacía; nada pintado fuera del marco;
  textos que no se salen de su caja (la app anota los textos recortados/«…» y los que salen de su
  zona); ningún pánico ni error nuevo en el registro; tiempo por fotograma (< 16 ms de media).
- Tamaños de ventana: 1260×686 (por defecto), 900×490 (mínimo), maximizada. ES y EN.

## Partes

| Parte | Qué recorre | Máquinas |
|---|---|---|
| `pantallas` | Todas las pantallas p5 con datos de ejemplo: Inicio, Biblioteca (rejilla/lista, buscar, filtros, pestañas por PC), ficha de juego, Conectar (radar, código), Añadir PC, Compartir (cerrado/abierto), Accesos, Persona, Amigos (pestañas, diálogos), Perfil propio y ajeno, Medallas, Ranking, Tareas, Cuentas, Plataformas, Ajustes (7 pestañas), Tickets, Avisos, Sesión terminada (textos largos), Primera vez. Cada una: foto en los 3 tamaños, Q/E, flechas, Intro, Esc, ratón por encima (hover) y clic en cada botón. | PC2 |
| `ventana` | Redimensionar por bordes y esquinas (tiras: sin destello de barra de Windows), maximizar/restaurar, arrastrar, esquinas redondeadas (zoom de las fotos), suavizado (MSAA y sin él con PUENTE_SIN_MSAA). | PC2 |
| `transiciones` | Barrido entre pantallas, Compartir: interruptor, puertas, portones, encendido CRT de la sala (tiras: sin pantalla vieja entre medias). | PC2 |
| `sala` | Crear sala, código (generar, ojo, opciones, copiar, borrar), invitar, jugadores simulados (J2-J4, espectador), ficha, votaciones, chat, Cambiar juego (carátulas con luz), Jugar solo (lista + escritorio). | PC2 (+ PC1 simulados) |
| `overlay` | Abrir/cerrar 5 veces (tiras: animación de entrada, sin parpadeo), cabecera, cada pestaña, Q/E, chat (escribir con Q/E sin cambiar de pestaña), clic en botones, atajo con el vídeo en segundo plano, en ventana y sin bordes. | PC2 (sesión local) y PC1 (remota) |
| `conexion` | La cruzada actual: cuenta, conectar, biblioteca, abrir juego, teclado + **clic** + movimiento, calidad, amigos, jugar juntos, voz, votación, archivos, portapapeles, reconexión. | PC1 + PC2 |
| `fluidez` | 60 s de juego en movimiento por LAN (y por relevo): FPS recibidos, pérdida, FEC, latencia, tirones (> 50 ms sin fotograma); umbrales y gráfica. Con y sin Wi-Fi si el PC1 la tiene. Ratón: 1000 Hz simulados, el recorrido final debe coincidir (sin resbalar). | PC1 + PC2 |
| `servidor` | Contra el servidor con cuentas de prueba: amigos, grupos, perfil, XP, medallas, ranking, tickets (crear como otro usuario), avisos, carátulas por nombre. | cualquiera |
| `sistema` | Firewall (que no salga el aviso de Windows: regla por ruta), servicio y autoarranque, actualización (descarga y reapertura), una sola instancia, reapertura sin MSAA. | PC2 |

## Orden de construcción

1. Motor (guion, órdenes, estado ampliado, comprobaciones de foto, informe) + parte `pantallas`.
2. `ventana`, `transiciones`, `overlay` (local).
3. `sala`, `servidor`, `sistema`.
4. `conexion` y `fluidez` (cruzada adaptada al motor) cuando el portátil esté disponible.

## Notas

- Usa pantalla, teclado y ratón: el PC debe estar desbloqueado, sin usar y con Puente cerrado.
- Antes de cada parte se cierra cualquier diálogo de Windows encima (y se anota cuál era).
- Los fallos de entorno (diálogo de Windows, PC bloqueado) se marcan como ⚠️, no como ❌ del programa.
