# Bridge;Gate

Juego remoto entre tus propios PCs: juega en cualquier ordenador de casa (o fuera de ella) a los juegos instalados en otro, con baja latencia, mandos, audio y micrófono.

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
