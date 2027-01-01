#!/bin/bash
# Comprueba en 1-3 min que Puente compila para Windows (y pasa los tests de Linux) antes de subirlo.
# Uso: herramientas/comprobar.sh [check|test|all]   (por defecto: all). Sale con error si algo falla.
set -eo pipefail
cd "$(dirname "$0")/.."
IMG=puente-comprobar
docker image inspect $IMG >/dev/null 2>&1 && docker run --rm $IMG test -d /opt/ffmpeg-linux || docker build -q -t $IMG -f herramientas/Dockerfile.comprobar herramientas >/dev/null
mkdir -p /root/.cache/puente-comprobar
RUN="docker run --rm -v $PWD:/src -v /root/.cache/puente-comprobar:/cache $IMG"
what=${1:-all}
if [ "$what" = check ] || [ "$what" = all ]; then
  echo "== cargo check (Windows)"
  $RUN cargo check -q -p puente --target x86_64-pc-windows-gnu 2>&1 | { grep -v "^\s*$" || true; } | tail -60
fi
if [ "$what" = test ] || [ "$what" = all ]; then
  echo "== cargo test (Linux)"
  RUNL="docker run --rm -v $PWD:/src -v /root/.cache/puente-comprobar:/cache -e FFMPEG_DIR=/opt/ffmpeg-linux -e LD_LIBRARY_PATH=/opt/ffmpeg-linux/lib $IMG"
  $RUNL cargo test -q -p puente-proto -p puente-signal -p puente 2>&1 | { grep -E "^test result|FAILED|panicked|^error" || true; } | tail -40
fi
