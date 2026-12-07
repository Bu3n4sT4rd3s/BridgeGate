<p align="center">
  <img src="docs/demo.gif" alt="Bridge;Gate: menú, biblioteca y perfil" width="800">
</p>

<h1 align="center">Bridge;Gate</h1>

<p align="center"><b>Juega en cualquier PC a los juegos instalados en otro.</b><br>
Baja latencia, mandos, audio y micrófono, salas con amigos, niveles y medallas.</p>

## Cómo funciona

<p align="center"><img src="docs/como-funciona.png" alt="Cómo funciona: el PC con los juegos envía vídeo y audio; tu PC envía mandos, teclado, ratón y voz" width="900"></p>

El PC con los juegos captura solo la ventana del juego, la comprime con la gráfica y la envía por WebRTC, directo en casa o por internet. Tu PC devuelve el mando, el teclado, el ratón y la voz. El servidor solo se encarga de las cuentas, el emparejamiento, las salas y el progreso; si la conexión directa no es posible, hace de relevo (TURN).

## Pantallas

| | |
|---|---|
| <img src="docs/img/menu.jpg" alt="Menú"> **Menú** · todo a un paso, con teclado, ratón o mando. | <img src="docs/img/biblioteca.jpg" alt="Biblioteca"> **Biblioteca** · tus juegos con carátula y horas, los de tus otros PCs y los de Steam y Epic. |
| <img src="docs/img/conectar.jpg" alt="Conectar"> **Conectar** · tus PCs en el radar: en línea, apagados o por encender. | <img src="docs/img/sala.jpg" alt="Sala"> **Sala** · hasta 4 jugadores y espectadores, con chat y estado de la conexión. |
| <img src="docs/img/perfil.jpg" alt="Perfil"> **Perfil** · nivel, rango, medallas, favoritos y actividad. | <img src="docs/img/amigos.jpg" alt="Amigos"> **Amigos** · quién está en línea y a qué juega; únete a su sala. |
| <img src="docs/img/compartir.jpg" alt="Compartir"> **Compartir** · abre tu PC a tus amigos con un interruptor. | <img src="docs/img/accesos.jpg" alt="Accesos"> **Accesos** · qué puede hacer cada persona en tu PC. |
| <img src="docs/img/juego.jpg" alt="Ajustes del juego"> **Ajustes del juego** · controles, calidad y opciones por juego. | <img src="docs/img/pc.jpg" alt="Ajustes de un PC"> **Ajustes de un PC** · calidad, pantalla y encendido a distancia. |

<sub>Capturas generadas con datos de ejemplo.</sub>

## Funciones

- **Streaming de juegos** con WebRTC: conexión directa en la red local o por internet (con relevo TURN cuando hace falta), vídeo acelerado por la gráfica y calidad ajustable por PC.
- **Solo el juego o el escritorio entero**, con pantalla virtual opcional.
- **Mandos, teclado y ratón**: mandos virtuales en el PC anfitrión, segundo jugador con teclado y distribución de teclado respetada.
- **Audio y voz** en los dos sentidos, portapapeles compartido y envío de archivos.
- **Biblioteca** con carátulas, favoritos, tiempo jugado y opciones por juego.
- **Cuentas y amigos**: emparejamiento seguro de equipos, permisos por conexión, salas e invitaciones.
- **Encendido a distancia** (Wake-on-LAN) y servicio de Windows para conectar desde la pantalla de bloqueo.
- **Progreso**: niveles, medallas y cuentas de Steam y RetroAchievements vinculadas.
- **Actualizaciones automáticas** firmadas.
- Interfaz en español e inglés.

## Estructura

| Carpeta | Contenido |
|---|---|
| `app/` | Aplicación de escritorio (anfitrión y cliente), Rust + egui |
| `crates/proto` | Protocolo de señalización compartido |
| `crates/signal` | Servidor de señalización y cuentas |
| `servidor/` | Despliegue del servidor con Docker (señalización + coturn) |
| `herramientas/` | Scripts de comprobación y de CI |

## Compilar

Requiere Rust estable (edición 2024).

```sh
cargo build --release -p puente        # aplicación (Windows)
cargo build --release -p puente-signal # servidor
```

Las compilaciones oficiales para Windows y macOS se generan con GitHub Actions.

## Servidor

`servidor/` contiene la configuración de Docker Compose. Las claves y secretos se leen de `servidor/.env`, que no forma parte del repositorio.
