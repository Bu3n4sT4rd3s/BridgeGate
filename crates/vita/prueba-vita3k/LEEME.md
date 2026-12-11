# Probar el VPK en Vita3K sin pantalla (servidor Linux)

Los AppImage de Vita3K no van en el servidor (núcleo 3.10: no crean contexto GL ni Vulkan), así
que se usa la versión `ubuntu-latest.zip` dentro de Arch (glibc y Qt recientes) con llvmpipe.

1. Descargar en una carpeta `V`:
   - `ubuntu-latest.zip` de la Release `continuous` de Vita3K/Vita3K y descomprimir en `V/nat`;
   - el firmware oficial `PSVUPDAT.PUP` (3.74) y el paquete de fuentes `PSP2UPDAT.PUP` de los
     servidores de Sony (enlaces en la guía «Quickstart» de vita3k.org).
2. `docker build -t vita3k-arch .`
3. Instalar el firmware y el VPK (una vez; `HOME` persistente en `V/home`):
   `docker run --rm --security-opt seccomp=unconfined -v V:/v -v V/home:/root vita3k-arch sh -c 'xvfb-run -a /v/nat/Vita3K --firmware /v/PSVUPDAT.PUP; xvfb-run -a /v/nat/Vita3K --firmware /v/PSP2UPDAT.PUP'`
   y luego `... /v/nat/Vita3K /v/puente-vita.vpk` (instala y arranca; ciérralo).
   En `V/home/.config/Vita3K/config.yml`: `backend-renderer: OpenGL`, `show-welcome: false`.
4. `docker run --rm --security-opt seccomp=unconfined -e XDG_RUNTIME_DIR=/tmp -v V:/v -v V/home:/root -w /v vita3k-arch sh -c ./interaccion.sh`
   → capturas `i0..i4.png` (cruceta, ✕, toques). Teclas de Vita3K: flechas = cruceta, X = ✕,
   C = ◯; el ratón es la táctil delantera.

## V1: de punta a punta (cuenta, conectar, vídeo y mando)

1. Vídeo de prueba (no está en git):
   `ffmpeg -f lavfi -i testsrc2=size=960x544:rate=30 -t 4 -c:v libx264 -profile:v main -tune zerolatency -g 30 -bf 0 -x264-params aud=1:repeat-headers=1 -pix_fmt yuv420p -b:v 3M -f h264 prueba-vita3k/anfitrion/prueba.h264`
2. Compilar (VPK y el binario de Linux) con la imagen `ghcr.io/vita-rust/vitasdk-rs`:
   `cargo vita build vpk -- --release` y `cargo build --release`.
3. PC de pruebas (cuenta de pruebas del servidor real, prefijo `zzprueba`: se borra sola a las 2 h):
   `docker run -d --name vita-anfitrion --network host -v $PWD/../..:/src -v V:/v -w /src/crates/vita ghcr.io/vita-rust/vitasdk-rs ./target/release/puente-vita anfitrion /v/anfitrion zzpruebavita1 <contraseña> prueba-vita3k/anfitrion/prueba.h264`
4. Desde la raíz del repo: `V=<carpeta> crates/vita/prueba-vita3k/v1-todo.sh` → capturas `V/v1-*.png`
   (bienvenida → vincular → Inicio → Conectar → vídeo) y en `docker logs vita-anfitrion` los
   botones que llegan.

El teclado en pantalla de Vita3K no recibe texto de xdotool: para la prueba, la app lee lo que
«se escribe» de `ux0:data/puente/prueba-teclado.txt` (una línea por campo); en una Vita real ese
archivo no existe y sale el teclado de la Vita.

## V2: sonido, resto de pantallas y sala

1. Sonido de prueba (no está en git):
   `ffmpeg -f lavfi -i "sine=frequency=440:duration=3,aformat=channel_layouts=stereo" -ar 48000 -c:a libopus -b:a 64k -frame_duration 10 -application lowdelay prueba-vita3k/anfitrion/prueba.ogg`
2. PC de pruebas como en la V1, con `-e PUENTE_AUDIO=/src/crates/vita/prueba-vita3k/anfitrion/prueba.ogg`
   (manda ese Opus en bucle; responde a la biblioteca con 4 juegos de prueba y registra los
   paquetes de micrófono y las órdenes de juego que llegan). Cuenta nueva (p. ej. `zzpruebavita2`)
   y carpeta nueva si la anterior ya caducó.
3. Instalar el VPK (como en V1) y `... vita3k-arch sh -c ./v2.sh` → capturas `V/v2-*.png`:
   Inicio, Biblioteca, Amigos, Perfil, Medallas, Ajustes, Avisos, vídeo, sala (START + SELECT =
   Intro + Mayús derecha en Vita3K), pestaña JUEGOS, abrir un juego, IMAGEN Y SONIDO (voz),
   desconectar y la Biblioteca ya con los juegos del PC de pruebas. En el Inicio se toca la
   opción (la pantalla recuerda la última elegida).

## Windows (Vita3K con GPU real, aunque la sesión esté bloqueada)

Con la sesión de Windows bloqueada no se puede capturar la ventana del juego ni mandarle teclas,
así que la app tiene un modo de pruebas por archivo (`src/prueba.rs`): si existe
`ux0:data/puente/prueba-ordenes.txt` lo lee, lo borra y ejecuta sus órdenes (`boton x`,
`boton start+select 300`, `toque 480 300`, `trasero izq`, `stick 0 128`, `espera 1000`,
`captura nombre` → `ux0:data/puente/capturas/nombre.bmp`). En una Vita real no existe.

Scripts en `windows/` (PowerShell, se ejecutan en el PC desde una carpeta con el VPK en `vpk\`):
- `instalar.ps1`: descarga Vita3K (`%USERPROFILE%\Vita3K-puente`), instala el firmware
  (`PSVUPDAT.PUP`, `PSP2UPDAT.PUP` junto al script) y el VPK. Si el firmware principal falla a la
  primera (se cierra en 4 s), repetir `--firmware`.
- `ronda.ps1 [-instalar 1] [-espera s] [-teclado archivo]`: (re)instala, arranca Bridge;Gate si no
  está abierto, copia `o.txt` como órdenes, espera y convierte las capturas a PNG en `fotos\`.
En `config.yml` de Vita3K: `backend-renderer: OpenGL` y `disable-surface-sync: false` (si no, las
capturas salen negras).
