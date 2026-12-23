<p align="center">
  <img src="docs/es/banner.png" alt="Bridge;Gate: juega a los juegos de tu PC desde Windows, Mac, Android o PS Vita" width="100%">
</p>

<p align="center"><a href="README.md">English</a> · <strong>Español</strong></p>

<p align="center">
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"><img alt="Descargar" src="https://img.shields.io/badge/DESCARGAR-%C3%9ALTIMA%20VERSI%C3%93N-f2f0eb?style=for-the-badge&labelColor=141414"></a>
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/actions/workflows/build.yml"><img alt="Compilación" src="https://img.shields.io/github/actions/workflow/status/Bu3n4sT4rd3s/BridgeGate/build.yml?label=COMPILACI%C3%93N&style=for-the-badge&labelColor=141414&color=3a3a3a"></a>
  <a href="https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest"><img alt="Descargas" src="https://img.shields.io/github/downloads/Bu3n4sT4rd3s/BridgeGate/total?label=DESCARGAS&style=for-the-badge&labelColor=141414&color=3a3a3a"></a>
</p>

<p align="center">
  <a href="#qué-es">Qué es</a> ·
  <a href="#plataformas">Plataformas</a> ·
  <a href="#salas">Salas</a> ·
  <a href="#pantallas">Pantallas</a> ·
  <a href="#seguridad-y-privacidad">Seguridad</a> ·
  <a href="docs/es/como-funciona.md">Cómo funciona</a> ·
  <a href="docs/es/problemas.md">Solución de problemas</a> ·
  <a href="#para-desarrolladores">Desarrolladores</a>
</p>

<p align="center">
  <img src="docs/es/demo.gif" alt="Bridge;Gate: menú, biblioteca y perfil" width="800">
</p>

## Qué es

Bridge;Gate es una aplicación de juego remoto. El PC donde están instalados los juegos actúa como **anfitrión**: ejecuta el juego y envía la imagen y el sonido en tiempo real a otro dispositivo, que devuelve las órdenes de mando, teclado y ratón. Funciona en la red local y por internet.

Está pensada también para jugar en grupo. Varias personas pueden conectarse al mismo anfitrión, cada una desde su dispositivo y con su propio mando virtual, de modo que los juegos con multijugador local se pueden jugar a distancia.

## Plataformas

<p align="center"><img src="docs/es/tecnico.png" alt="Arquitectura: el PC anfitrión con Windows captura el juego y envía vídeo y audio por UDP cifrado a Windows, Mac, Android y PS Vita, que devuelven mandos, teclado, ratón y micrófono; el servidor se encarga de las cuentas y el emparejamiento" width="100%"></p>

| Plataforma | Anfitrión | Cliente | Notas |
|---|:---:|:---:|---|
| **Windows** | Sí | Sí | Todas las funciones. |
| **Mac** (Apple Silicon) | — | Sí | Acceso a tus PCs y a las salas de tus amigos. |
| **Android** · beta | — | Sí | En horizontal, con controles táctiles o mando. |
| **PS Vita** · beta | — | Sí | La consola hace de mando. |

Todas comparten la misma cuenta, con tus equipos, amigos, perfil y ajustes.

## Salas

Una sala es el sitio donde varias personas juegan juntas en el mismo PC anfitrión.

<p align="center"><img src="docs/es/sesion.png" alt="Sala: varias personas juegan a la vez en el mismo PC anfitrión, cada una con su mando, y otras miran como espectadores" width="100%"></p>

| | |
|---|---|
| **Jugadores** | Hasta 8, cada uno con su mando virtual. Los mandos se asignan siempre en orden (J1, J2, J3…). |
| **Espectadores** | Ven y oyen la partida sin participar. |
| **Administrador** | Elige el juego, reparte las plazas y decide quién usa el teclado y el ratón. Puede bloquear mandos y expulsar jugadores. |
| **Acceso** | Por invitación, con un código o mediante solicitud. |
| **Comunicación** | Chat y votaciones para cambiar de juego o expulsar a alguien. |
| **Sala local** | El anfitrión juega delante de su PC y los demás se conectan a distancia. |

## Funciones

**Biblioteca.** Reúne los juegos instalados, los de Steam y Epic y los de los emuladores del PC. Si varios emuladores tienen el mismo juego, aparece una sola vez y se puede elegir con cuál se abre.

**Control de accesos.** Decides quién puede entrar en tu PC y con qué permisos: abrir juegos, ver el escritorio, en qué horario y durante cuánto tiempo.

**Encendido a distancia.** Los PCs compatibles y preparados para ello se pueden encender desde otro dispositivo.

**Menú de la sala.** Con `Ctrl+Mayús+O` se abren, sin salir del juego, los jugadores, el chat, los mandos y la calidad.

**Capturas y clips.** Guarda una captura (`Ctrl+Mayús+P`) o los últimos segundos en vídeo (`Ctrl+Mayús+G`), sin iniciar antes una grabación.

**Perfil.** Niveles, medallas, tareas, clasificación entre amigos y horas de juego, también las de Steam y RetroAchievements si vinculas tus cuentas. Opcionalmente, muestra tu actividad en Discord.

## Imagen y sonido

- **Codificación por hardware.** H.264, HEVC o AV1, según las gráficas de ambos equipos. En NVIDIA se utiliza un codificador propio, compatible con controladores desde la versión 522.
- **Calidad adaptable.** La resolución, los fotogramas y el caudal se ajustan a la red. También se pueden fijar manualmente para cada PC.
- **Reescalado inteligente.** Si la imagen llega a menor resolución que la pantalla, las gráficas NVIDIA RTX e Intel la amplían con su propia tecnología.
- **Pantalla virtual.** El juego puede ejecutarse a la resolución y frecuencia de tu pantalla, aunque la del anfitrión sea distinta.
- **Audio en los dos sentidos.** Recibes el sonido del juego, y tu micrófono llega al anfitrión como un micrófono virtual.
- **Portapapeles y archivos** compartidos entre los dos equipos.

## Redes inestables

Bridge;Gate está diseñado para mantener la partida fluida también con Wi-Fi irregular, poca subida o datos móviles:

<p align="center"><img src="docs/es/mala-red.png" alt="Cuatro situaciones: los paquetes perdidos se rehacen, una imagen perdida se retoma desde la última buena, la red llena reduce el caudal y una pausa corta no baja la calidad" width="100%"></p>

- **Corrección de errores.** Con cada imagen se envían datos de reparación que reconstruyen los paquetes perdidos.
- **Recuperación rápida.** Con el codificador NVIDIA, tras perder una imagen el vídeo continúa desde la última correcta, sin esperar a una completa.
- **Control de la congestión.** La calidad se reduce en cuanto empieza a acumularse retraso y se recupera después. Las pausas breves, habituales en redes móviles, no la reducen.
- **Subida compartida.** Si la conexión del anfitrión no alcanza para todos, un invitado reenvía el vídeo cifrado a los demás.

También hay tres técnicas **experimentales** para caudales muy bajos: *esqueleto*, *nitidez* y *textos quietos*. La primera se incluye desactivada; las otras dos todavía no forman parte de la versión descargable.

El funcionamiento completo, con resultados y limitaciones, está en **[Cómo funciona](docs/es/como-funciona.md)**.

## Pantallas

| | |
|---|---|
| <img src="docs/es/img/menu.jpg" alt="Menú"> **Menú** · navegación con teclado, ratón o mando. | <img src="docs/es/img/biblioteca.jpg" alt="Biblioteca"> **Biblioteca** · tus juegos con carátula y horas, los de tus otros PCs y los de Steam y Epic. |
| <img src="docs/es/img/conectar.jpg" alt="Conectar"> **Conectar** · tus PCs en el radar: en línea, apagados o por encender. | <img src="docs/es/img/sala.jpg" alt="Sala"> **Sala** · jugadores, espectadores, chat y estado de la conexión. |
| <img src="docs/es/img/perfil.jpg" alt="Perfil"> **Perfil** · nivel, rango, medallas, favoritos y actividad. | <img src="docs/es/img/amigos.jpg" alt="Amigos"> **Amigos** · quién está en línea y a qué juega; únete a su sesión. |
| <img src="docs/es/img/compartir.jpg" alt="Compartir"> **Compartir** · permite el acceso de tus amigos a tu PC. | <img src="docs/es/img/accesos.jpg" alt="Accesos"> **Accesos** · qué puede hacer cada persona en tu PC. |

<sub>Capturas generadas con datos de ejemplo.</sub>

## Seguridad y privacidad

- **Cifrado de extremo a extremo.** El servidor gestiona las cuentas, los amigos y las invitaciones. Si dos equipos no pueden conectarse directamente, retransmite los datos sin poder leerlos.
- **Solo el juego.** Al compartir un juego, los demás no ven ni oyen el resto del PC, tampoco mientras se está abriendo. Compartir el escritorio requiere permiso.
- **Invitados verificados.** Se comprueba la identidad de cada invitado y se limita lo que puede enviar. Al retirar un equipo de tu cuenta, pierde el acceso de inmediato.
- **Registro local.** La información técnica de cada partida se guarda en tu PC. Solo la envían los equipos de prueba autorizados o tú, si la adjuntas a una solicitud de soporte.
- **Actualizaciones firmadas.** Se instalan automáticamente, nunca durante una partida.

## Documentación

| | |
|---|---|
| **[Descargas](https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest)** | Instaladores y pasos para cada plataforma. |
| **[Cómo funciona](docs/es/como-funciona.md)** | El recorrido de la imagen, la respuesta ante una mala red y las técnicas en pruebas. |
| **[Solución de problemas](docs/es/problemas.md)** | Conexión, rendimiento, imagen, mandos, sonido y encendido a distancia. |

## Para desarrolladores

Bridge;Gate está escrito en Rust (edición 2024), con egui para la interfaz.

| Carpeta | Contenido |
|---|---|
| `app/` | Aplicación de Windows y Mac. |
| `crates/` | Protocolo y servidor. |
| `servidor/` | Despliegue con Docker. |
| `herramientas/` | Comprobaciones y utilidades de desarrollo. |

Los clientes de Android y PS Vita se desarrollan en las ramas `android` y `vita`. Las compilaciones oficiales se generan con GitHub Actions.
