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
