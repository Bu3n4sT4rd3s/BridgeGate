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
