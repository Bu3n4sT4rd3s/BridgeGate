# Solución de problemas

Antes de empezar, **actualiza Bridge;Gate en los dos equipos** y ejecuta *Ajustes › Comprobar que todo va bien*. Esta comprobación revisa la captura, el codificador, el sonido, los mandos, el cortafuegos y la conexión.

[← Volver a la portada](../../README.es.md) · [English](../troubleshooting.md)

**Contenido:** [Conexión](#conexión) · [Rendimiento](#rendimiento) · [Imagen](#imagen) · [Mandos](#mandos) · [Juegos y emuladores](#juegos-y-emuladores) · [Sonido](#sonido) · [Encendido a distancia](#encendido-a-distancia) · [Instalación](#instalación) · [Soporte](#soporte)

## Conexión

| Problema | Solución |
|---|---|
| **El otro PC no aparece** | Inicia sesión con la misma cuenta en los dos equipos y comprueba que Bridge;Gate está abierto en el anfitrión. Puede estar minimizado junto al reloj. |
| **Aparece, pero no conecta** | Acepta el aviso del cortafuegos de Windows. Algunas redes de empresas, hoteles o residencias bloquean el tráfico UDP: prueba con otra. |
| **Se desconecta al cabo de un rato** | Revisa las opciones de energía de Windows para que el anfitrión no entre en suspensión. |

## Rendimiento

Muestra las estadísticas con `Ctrl+Mayús+I`:

- **Pérdida o retraso elevados:** el origen es la red.
  - Conecta el anfitrión por cable. Es la medida más eficaz.
  - Con Wi-Fi, utiliza la banda de 5 GHz y reduce la distancia al router.
  - Baja la calidad en la ficha del PC. Una imagen estable a 30 fps suele resultar más cómoda que una irregular a 60.
  - Con datos móviles, las pausas breves son habituales y dependen de la red.
- **Pérdida y retraso normales:** comprueba si el juego funciona con fluidez en el propio anfitrión y actualiza los controladores de la gráfica. En NVIDIA, el codificador propio requiere la versión 522 o posterior.

## Imagen

| Problema | Solución |
|---|---|
| **No se ve el escritorio** | El anfitrión puede no haberte concedido ese permiso. Abre un juego de la lista. |
| **No se ve nada mientras se abre el juego** | Es el comportamiento previsto: evita mostrar el resto del PC. |
| **La imagen se queda en negro** | Windows no permite capturar los avisos de administrador ni la pantalla de bloqueo. Acéptalos o desbloquea el anfitrión. Algunas aplicaciones también impiden su captura. |
| **No se puede capturar en un portátil con dos gráficas** | Cambia, en la configuración de gráficos de Windows, la gráfica que utiliza el juego, o conecta la pantalla a la otra. |

## Mandos

| Problema | Solución |
|---|---|
| **El juego no detecta ningún mando** | El anfitrión necesita ViGEmBus. Bridge;Gate lo instala al recibir el primer mando: acepta el permiso. También se incluye en la descarga en zip. |
| **Faltan mandos o cambian de orden en un juego de Steam** | Suele deberse a Steam Input. En Steam, abre *Propiedades › Mando* del juego, desactívalo y reinicia el juego. |
| **Dos personajes responden al mismo jugador** | Revisa en la sala las plazas asignadas y quién tiene el teclado. |

## Juegos y emuladores

| Problema | Solución |
|---|---|
| **No aparece un juego** | En la *Biblioteca*, pulsa *+ Añadir juego* y selecciona su `.exe`. Si procede de una tienda como Steam o Epic, abre la tienda al menos una vez. |
| **Se abre con otro emulador** | Elige el emulador en los ajustes del juego. |

## Sonido

| Problema | Solución |
|---|---|
| **No se oye el juego** | El sonido se envía solo con un juego abierto. Si ya lo está, desactiva *Silenciar mis altavoces* en el anfitrión (*Ajustes › Compartir*). |
| **No se oye el micrófono** | Está desactivado al empezar. Actívalo con `Ctrl+Alt+Mayús+N` o desde el menú de la sala. |

## Encendido a distancia

Depende del hardware de cada equipo. Bridge;Gate analiza el PC e indica qué falta por configurar.

- **Conexión:** utiliza cable. La mayoría de los equipos no se pueden encender por Wi-Fi si están apagados.
- **BIOS:** activa el encendido por red (*Wake on LAN* o *Power On By PCI-E*) y desactiva *ErP*.
- **Windows:** permite que la tarjeta de red reactive el equipo.

## Instalación

Windows puede mostrar el aviso «Windows protegió su PC» porque la aplicación aún es poco conocida. Descárgala únicamente desde la [página oficial](https://github.com/Bu3n4sT4rd3s/BridgeGate/releases/latest) y pulsa *Más información › Ejecutar de todas formas*.

## Soporte

Si el problema continúa, abre un ticket en *Ajustes › Avanzado › Mis tickets*. Indica qué estabas haciendo, la hora aproximada y la versión de cada equipo, y adjunta el diagnóstico.
