# Cómo funciona

Recorrido de la imagen desde el PC anfitrión hasta la pantalla de quien juega, y respuesta de Bridge;Gate cuando la red no acompaña.

[← Volver a la portada](../../README.es.md) · [English](../how-it-works.md)

**Contenido**

- [Recorrido de la imagen](#recorrido-de-la-imagen)
- [Respuesta ante una mala red](#respuesta-ante-una-mala-red)
- [Salas con varios jugadores](#salas-con-varios-jugadores)
- [Técnicas experimentales](#técnicas-experimentales): [esqueleto](#esqueleto), [nitidez](#nitidez) y [textos quietos](#textos-quietos)
- [Metodología de pruebas](#metodología-de-pruebas)

## Recorrido de la imagen

<p align="center"><img src="camino-imagen.png" alt="El camino de una imagen: captura, codificación, envío, red, decodificación y pantalla; los controles y la voz recorren el camino inverso" width="100%"></p>

1. **Conexión.** Los dos equipos prueban a la vez todas las rutas posibles y eligen la mejor: la red local, una conexión directa por internet o, en último caso, el servidor de retransmisión.
2. **Captura.** El anfitrión captura únicamente la ventana del juego. La imagen permanece en la memoria de la gráfica, sin copias innecesarias.
3. **Codificación.** La gráfica comprime cada imagen. En NVIDIA se utiliza un codificador propio para HEVC y H.264; en el resto, el que ofrezca cada fabricante.
4. **Envío.** Los paquetes de cada imagen se reparten en el tiempo en lugar de enviarse de golpe, ya que las ráfagas saturan las redes Wi-Fi y provocan pérdidas. Viajan por UDP, cifrados con ChaCha20-Poly1305.
5. **Decodificación y presentación.** La gráfica del cliente decodifica el vídeo y muestra siempre la imagen más reciente. Si se acumulan varias, descarta las anteriores para no añadir retraso.
6. **Respuesta.** Los mandos, el teclado, el ratón y el micrófono recorren el camino inverso.

## Respuesta ante una mala red

<p align="center"><img src="mala-red.png" alt="Cuatro situaciones: los paquetes perdidos se rehacen, una imagen perdida se retoma desde la última buena, la red llena reduce el caudal y una pausa corta no baja la calidad" width="100%"></p>

| Situación | Respuesta |
|---|---|
| **Se pierden paquetes** | Se reconstruyen con los datos de reparación que acompañan a cada imagen (códigos Reed-Solomon), sin volver a solicitarlos. |
| **Se pierde una imagen entera** | Con el codificador NVIDIA y HEVC, la siguiente se calcula a partir de la última recibida correctamente. Se evita enviar una imagen completa, mucho más pesada. |
| **La red se satura** | El retraso acumulado se mide de forma continua. Al aumentar, se reduce el caudal y, si es necesario, la resolución. Ambos se recuperan después. |
| **La red se detiene un instante** | Las pausas breves, habituales en redes móviles, se distinguen de la saturación y no reducen la calidad. |
| **Se pierde una orden o un mensaje** | Las órdenes de la sala y el chat se numeran y se repiten hasta recibir confirmación. Cada una se ejecuta una sola vez. |
| **La imagen llega a menor resolución** | Las gráficas NVIDIA RTX e Intel la amplían con su reescalado inteligente. |
| **La gráfica del anfitrión se bloquea** | Un sistema de vigilancia lo detecta en unos segundos y reinicia la captura. |

## Salas con varios jugadores

<p align="center"><img src="jugar-juntos.png" alt="Varios invitados: el anfitrión codifica una vez y envía a todos o, con poca subida, a uno que lo reenvía al resto" width="100%"></p>

- **Codificación compartida.** Quienes ven el mismo juego comparten captura y codificación, por lo que añadir un invitado apenas aumenta la carga de la gráfica.
- **Calidad independiente.** Si la conexión de un invitado es mucho peor, recibe un vídeo aparte y no afecta al resto.
- **Reenvío entre invitados.** Si la subida del anfitrión no alcanza para todos, uno de los invitados reenvía el vídeo, cifrado, a los demás. Quien empeore con este método vuelve automáticamente a la conexión directa.

## Técnicas experimentales

> [!NOTE]
> El **esqueleto** se incluye en la versión de Windows, desactivado. La **nitidez** y los **textos quietos** todavía no forman parte de la versión descargable.

Con poco caudal, el vídeo convencional obliga a elegir entre fluidez y definición. Estas tres técnicas se combinan para conservar ambas.

### Esqueleto

**Objetivo: que la imagen no se detenga cuando el vídeo se retrasa.**

<p align="center"><img src="esqueleto.png" alt="Esqueleto: cuando faltan imágenes del vídeo normal, se completan con el movimiento de una versión reducida que sí llega" width="100%"></p>

Junto al vídeo normal, o *detalle*, se envía una versión muy reducida de cada imagen, el *esqueleto*: 480×270 píxeles y entre 100 y 200 kbps. Por su tamaño suele caber en un solo paquete, que se envía con prioridad y por duplicado.

Si el detalle llega a tiempo, el esqueleto no se muestra. Si se retrasa, se construye una imagen intermedia:

1. Se calcula el movimiento de la escena entre los últimos esqueletos.
2. Se aplica ese movimiento, zona a zona, a la última imagen nítida.
3. Las zonas nuevas, sin correspondencia, se completan con el esqueleto ampliado.

El resultado es una imagen algo menos definida durante unos instantes, pero en movimiento.

<p align="center"><img src="resultados.png" alt="Tirones sin y con esqueleto: 2 y 0 con pérdidas moderadas, 8 y 1 con pérdidas fuertes, 17 y 0 en el menú de un juego" width="100%"></p>

| Prueba | Sin esqueleto | Con esqueleto |
|---|---|---|
| Pérdidas moderadas (15 s) | 2 tirones · 0,4 s detenida | 0 tirones |
| Pérdidas fuertes (15 s) | 8 tirones · 1,4 s detenida | 1 tirón · 0,1 s detenida |
| Juego comercial en su menú, pérdidas fuertes (30 s) | 17 tirones · 3,3 s detenida | 0 tirones |

<sub>Dos PCs conectados por internet, con pérdidas provocadas. Cada fila compara dos tramos consecutivos de la misma conexión. Se considera tirón un intervalo de más de 100 ms sin imagen nueva.</sub>

**Limitaciones.** Si la red se interrumpe por completo, el esqueleto tampoco llega. Por eso, con datos móviles la mejora es menor y no siempre se aprecia.

### Nitidez

**Objetivo: obtener más definición con el mismo caudal.**

<p align="center"><img src="nitidez.png" alt="Nitidez: el vídeo encoge menos, se amplía mejor y reparte mejor el caudal" width="100%"></p>

Con poco caudal, la compresión excesiva y un ampliado simple son lo que más deteriora la imagen. La nitidez actúa en tres puntos:

- **Resolución.** El vídeo se reduce menos que antes para un mismo caudal.
- **Ampliado.** Se aplica un filtro bicúbico y un realce de bordes limitado, que evita los halos.
- **Reparto del caudal.** Las imágenes más complejas pueden ocupar algo más. El esqueleto cubre la espera adicional.

En una comparación con el vídeo original, a 1 Mbps y con pérdidas, la proporción de detalle fino conservado pasó de 0,29 a 0,45 y de 0,39 a 0,54 en dos escenas, y se mantuvo en 0,40 en una tercera.

**Coste.** En un portátil con gráfica modesta, a pantalla completa, unos 7 ms de gráfica por imagen; a 60 fps, entre 3 y 4 ms más de retraso. Si la gráfica no alcanza, primero se desactiva el realce y después toda la función.

### Textos quietos

**Objetivo: que los marcadores y menús se lean incluso a 0,5 Mbps.**

<p align="center"><img src="textos-quietos.png" alt="Textos quietos: las zonas que no cambian, como la vida o la munición, se envían una sola vez a tamaño completo" width="100%"></p>

La vida, la munición o las misiones suelen permanecer inmóviles, pero el vídeo las comprime una y otra vez hasta emborronarlas. Esta técnica divide la pantalla en zonas de 32×32 píxeles. Cuando una zona deja de cambiar, se envía **una sola vez** a resolución completa y se mantiene en pantalla hasta que vuelve a cambiar.

<p align="center"><img src="textos-comparacion.png" alt="Panel de misiones a 0,5 Mbps: sin textos quietos, la letra pequeña es ilegible; con ellos, se lee" width="100%"></p>

<sub>Panel ampliado de la aplicación de pruebas de Bridge;Gate, a 0,5 Mbps. Ambas imágenes con la nitidez activada.</sub>

**Limitaciones.** No mejora los textos situados junto a elementos en movimiento. Por ahora solo funciona con un único invitado y conexión directa.

### Alternativas descartadas

| Alternativa | Motivo |
|---|---|
| Dos vídeos, uno para el fondo y otro para el detalle | Duplica parte de los datos. |
| Codificar la mitad de las imágenes y generar el resto | Mejora unos juegos y empeora otros. |
| Acumular detalle de imágenes anteriores | Sin mejora apreciable. |
| Señales continuas para mantener activa la red móvil | No evita las pausas. |

## Metodología de pruebas

- **Pruebas automáticas.** Verifican cada componente (protocolo, control de la calidad, recuperación) antes de publicar.
- **Red simulada.** Reproduce siempre las mismas condiciones adversas para comparar dos versiones en igualdad.
- **Prueba cruzada.** Dos PCs reales se conectan entre sí, por la red local o por internet, y verifican unas 80 funciones: conexión, juegos, mandos, chat, invitados, archivos y capturas, entre otras. También miden el retraso y los tirones.

<sub>Los resultados proceden de un número reducido de pruebas en equipos concretos. Son orientativos y no garantizan el mismo comportamiento en otros equipos o redes.</sub>
