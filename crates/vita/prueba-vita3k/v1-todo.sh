#!/bin/sh
# Instala el VPK recién compilado en Vita3K y ejecuta v1.sh (desde la raíz del repo).
#   V = carpeta de Vita3K (ver LEEME); el anfitrión de pruebas debe estar ya en marcha.
set -e
V=${V:?carpeta de Vita3K}
/bin/cp -f crates/vita/target/armv7-sony-vita-newlibeabihf/release/puente-vita.vpk crates/vita/prueba-vita3k/v1.sh "$V/"
docker run --rm --security-opt seccomp=unconfined -e XDG_RUNTIME_DIR=/tmp -v "$V":/v -v "$V/home":/root vita3k-arch sh -c 'timeout 45 xvfb-run -a /v/nat/Vita3K /v/puente-vita.vpk > /v/inst.log 2>&1; grep -c "installed successfully" /v/inst.log' || true
/bin/rm -f "$V"/v1-*.png
docker run --rm --network host --security-opt seccomp=unconfined -e XDG_RUNTIME_DIR=/tmp -v "$V":/v -v "$V/home":/root -w /v vita3k-arch sh -c ./v1.sh
