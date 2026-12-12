<p align="center">
  <img src="docs/demo.gif" alt="Bridge;Gate: menú, biblioteca y perfil" width="800">
</p>

<h1 align="center">Bridge;Gate</h1>

<p align="center"><b>Streaming de juegos de baja latencia desde tu PC a cualquier dispositivo, en solitario o en multijugador local a distancia.</b><br>
Windows · Mac · Android (beta) · PS Vita (beta)</p>

<p align="center"><a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"><b>⬇ Descargar</b></a></p>

## Qué es

Bridge;Gate convierte el PC donde están instalados tus juegos en un anfitrión al que puedes conectarte desde cualquier otro dispositivo. El juego se ejecuta en ese PC; el vídeo y el audio se envían en tiempo real y los controles vuelven al anfitrión, tanto en la red local como por internet.

Además del juego individual, Bridge;Gate permite **sesiones multijugador**: varias personas se conectan al mismo anfitrión desde sus propios dispositivos y cada una dispone de su propio mando virtual, de modo que cualquier juego con multijugador local se puede jugar a distancia.

## Plataformas y conexiones

<p align="center"><img src="docs/plataformas.png" alt="El PC con los juegos (Windows) envía vídeo y audio a Windows, Mac, Android y PS Vita; ellos devuelven mandos, teclado y voz" width="900"></p>

| Plataforma | Qué puede hacer |
|---|---|
| **Windows** | Todo: compartir sus juegos (anfitrión) y jugar a los de otros PCs. |
| **Mac** (Apple Silicon) | Jugar a los juegos de tus PCs y entrar en sesiones de amigos. |
| **Android** · beta | Lo mismo que el Mac, en horizontal, con mando táctil o con un mando de verdad. |
| **PS Vita** · beta | Lo mismo, con la propia consola como mando. La interfaz es la misma que en el PC. |

Solo un PC con Windows puede hacer de anfitrión, porque es donde están los juegos. Desde cualquier plataforma ves tus PCs, tus amigos, tu perfil y tus ajustes con la misma cuenta.

## Conceptos

**Jugar en otro PC.** En *Conectar* aparecen tus PCs. Eliges uno, escoges un juego (o su escritorio) y empiezas a jugar. Puedes encender el PC a distancia si está apagado y preparado para ello.

**Sesión.** Es una partida compartida en un PC con juegos:
- **Plazas.** Hasta 8 jugadores, cada uno con su mando virtual (J1, J2…), y espectadores que solo miran.
- **Admin.** El admin elige el juego y las plazas, y decide quién tiene el teclado y el ratón (solo uno a la vez). También puede bloquear los mandos o echar a alguien.
- **Entrar.** Se entra con una invitación, con un código o pidiendo permiso.
- **Durante la partida.** Hay chat, voz y votaciones (cambiar de juego, echar a alguien).
- **Sesión local.** Tú juegas delante del PC y tus amigos se unen desde los suyos.

**Compartir y accesos.** Tú decides quién puede entrar en tu PC: tus otros PCs, tus amigos o quien tenga un código. Para cada uno eliges qué puede hacer: abrir juegos, ver el escritorio, a qué horas, cuánto rato al día…

**Overlay.** Con `Ctrl+Mayús+O`, dentro del juego, ves la sesión, los jugadores, el chat, los mandos y la calidad sin salir de la partida.

**Perfil y progreso.** Niveles, rangos, medallas, tareas diarias y semanales, ranking entre amigos, y horas de juego (también las de Steam y RetroAchievements si las vinculas).

## Imagen y sonido

- **Solo el juego.** Se captura solo la ventana del juego, no el resto de tu escritorio. Si quieres, puedes ver el escritorio entero.
- **Vídeo por la gráfica.** Se usa H.264, HEVC o AV1, según lo que sepan hacer los dos equipos.
- **Calidad automática.** La resolución, los fotogramas y los Mbps se ajustan a la red. También puedes fijarlos a mano para cada PC.
- **Pantalla virtual.** El juego puede correr a la resolución y frecuencia exactas de tu pantalla, aunque el PC anfitrión tenga otra.
- **Sonido.** El audio del juego llega en los dos sentidos, junto con tu micrófono, el portapapeles y el envío de archivos.

## Pantallas

| | |
|---|---|
| <img src="docs/img/menu.jpg" alt="Menú"> **Menú** · todo a un paso, con teclado, ratón o mando. | <img src="docs/img/biblioteca.jpg" alt="Biblioteca"> **Biblioteca** · tus juegos con carátula y horas, los de tus otros PCs y los de Steam y Epic. |
| <img src="docs/img/conectar.jpg" alt="Conectar"> **Conectar** · tus PCs en el radar: en línea, apagados o por encender. | <img src="docs/img/sala.jpg" alt="Sesión"> **Sesión** · jugadores, espectadores, chat y estado de la conexión. |
| <img src="docs/img/perfil.jpg" alt="Perfil"> **Perfil** · nivel, rango, medallas, favoritos y actividad. | <img src="docs/img/amigos.jpg" alt="Amigos"> **Amigos** · quién está en línea y a qué juega; únete a su sesión. |
| <img src="docs/img/compartir.jpg" alt="Compartir"> **Compartir** · abre tu PC a tus amigos con un interruptor. | <img src="docs/img/accesos.jpg" alt="Accesos"> **Accesos** · qué puede hacer cada persona en tu PC. |

<sub>Capturas generadas con datos de ejemplo.</sub>

## Seguridad

- **Cifrado.** La conexión va cifrada de punta a punta, y cada equipo se empareja una sola vez con tu cuenta.
- **Servidor.** Solo se encarga de las cuentas, los amigos, las invitaciones y el progreso. Si dos equipos no pueden conectarse directamente, hace de relevo, pero no ve la partida.
- **Actualizaciones.** Llegan firmadas y se instalan solas, nunca a mitad de una partida.

## Para desarrolladores

Rust (edición 2024) con egui. `app/` es la aplicación (Windows y Mac), `crates/` el protocolo y el servidor, y `servidor/` el despliegue con Docker. Los clientes de Android y PS Vita están, de momento, en las ramas `android` y `vita`. Las compilaciones oficiales se hacen con GitHub Actions.
