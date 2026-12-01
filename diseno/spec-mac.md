# Cliente de Puente para Mac (2026-12-01)

Objetivo: jugar desde un Mac a un PC2 con Windows. El Mac solo es **cliente** (no comparte juegos).
El usuario no tiene Mac: se compila en GitHub (macos-latest) y se prueba la misma lógica en el PC1.

## Idea clave: un «cliente portátil» común

- Módulo nuevo `app/src/portatil/`, sin Win32: vídeo dentro de la **ventana de eframe** (en macOS
  las ventanas solo pueden vivir en el hilo principal), entrada desde los eventos de egui, sonido con
  cpal, decodificación con FFmpeg (VideoToolbox en Mac, D3D11VA→copia en Windows, software si no).
- Se compila en **Windows, macOS y Linux**. En Windows no sustituye al cliente actual (`client.rs`):
  solo se usa con `PUENTE_PORTATIL=1` → así se prueba de verdad en el PC1 contra el PC2 (prueba
  cruzada con el pc1a en modo portátil) sin tener Mac.
- En macOS/Linux, el backend `cfg(not(windows))` de `ui.rs` llama al cliente portátil.
- No toca el protocolo: mismo Hello/Config/Video/Audio/Input; las teclas se traducen a códigos de
  escaneo de PC (`portatil/teclas.rs`), Cmd hace de Ctrl en los atajos.
- `client.rs` no se toca (riesgo cero para Windows). Parte del bucle de red se duplica; unificar después.

## Fases

- **M1** (en curso): sesión (red, vídeo, sonido, teclado/ratón, ping/feedback, IDR, perfil, biblioteca
  y estado del juego), pantalla de vídeo en la ventana de Puente con overlay (Cmd/Ctrl+Mayús+O),
  modo `PUENTE_PORTATIL` en Windows, compila en Linux (comprobar.sh) y en macOS (CI manual).
- **M2**: mandos (SDL3 .dylib), voz/micrófono, portapapeles, archivos, chat de la partida.
- **M3**: paquete `.app` (FFmpeg/SDL dentro, sin firma de Apple → «clic derecho › Abrir» la primera
  vez), actualizaciones automáticas para Mac, descarga desde la web.

## Coste de CI

Repo privado: cada minuto de macOS cuenta x10 en el plan gratuito (2000 min/mes ≈ 200 min de Mac).
El trabajo `mac` solo corre a mano (`workflow_dispatch`) o al publicar, nunca en cada push.

## Limitaciones conocidas

- Sin firma de Apple (99 $/año) macOS avisa de «desarrollador no identificado».
- Primera versión: frame decodificado → RGBA (swscale) → textura de egui. Si va justo, M3 pasa a
  NV12 con shader propio.
