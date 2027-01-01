#!/bin/bash
# Recoge la última versión firmada de GitHub (Release «upd-N» que crea la CI al
# publicar) y la publica en el servidor de señalización.
# Lo ejecuta cron cada 2 minutos. Comprueba que cada paquete es el que
# dice su ultima.txt (tamaño y SHA-256); la firma la comprueba cada PC antes de instalar.
set -euo pipefail
REPO=Bu3n4sT4rd3s/BridgeGate
DIR="$(cd "$(dirname "$0")" && pwd)/actualizaciones"
mkdir -p "$DIR"
# (una bajada lenta pasa de los 2 minutos: que no se pisen dos)
exec 9>"$DIR/../.publicar.lock"
flock -n 9 || exit 0
TMPS=(); limpia() { for t in "${TMPS[@]:-}"; do case "$t" in /tmp/tmp.*) rm -rf -- "$t";; esac; done; }
trap limpia EXIT
nuevo_tmp() { TMP=$(mktemp -d); TMPS+=("$TMP"); }
# aviso en el registro, uno por hora y motivo (esto corre cada 2 minutos)
avisa() {
  local f="$DIR/../.aviso-$1"
  [ -n "$(find "$f" -mmin -60 2>/dev/null)" ] && return 0
  touch "$f"; echo "$(date -Is) ERROR al publicar $1: $2"
}
# ¿el paquete $2 es el que anuncia $1 (ultima.txt)?
cuadra() {
  python3 - "$1" "$2" <<'PY'
import hashlib, json, os, sys
m = json.loads(open(sys.argv[1]).readline())
h = hashlib.sha256()
with open(sys.argv[2], "rb") as f:
    for b in iter(lambda: f.read(1 << 20), b""):
        h.update(b)
sys.exit(0 if m["size"] == os.path.getsize(sys.argv[2]) and m["sha256"].lower() == h.hexdigest() else 1)
PY
}
gh release list -R "$REPO" -L 1 >/dev/null 2>&1 || { avisa github "gh no responde (¿sin internet o sin sesión?)"; exit 0; }
TAGS=$(gh release list -R "$REPO" -L 100 --json tagName -q '.[].tagName' | grep '^upd-[0-9]*$' | sort -t- -k2 -n -r || true)
NUM=$(echo "$TAGS" | head -1 | sed 's/^upd-//')
publica_windows() {
  CUR=$( { head -1 "$DIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
  [ -n "${NUM:-}" ] && [ "${CUR:-0}" -lt "$NUM" ] || return 0
  nuevo_tmp
  # (primero lo pequeño: si aún no está completa, sin bajar el paquete entero)
  gh release download "upd-$NUM" -R "$REPO" -D "$TMP" -p ultima.txt >/dev/null 2>&1 || {
    # (unos minutos sin ella es lo normal: se está firmando)
    [ -f "$DIR/../.espera-$NUM" ] || { rm -f "$DIR"/../.espera-*; touch "$DIR/../.espera-$NUM"; }
    [ -z "$(find "$DIR/../.espera-$NUM" -mmin +30)" ] || avisa windows "upd-$NUM lleva media hora sin ultima.txt (¿ha fallado la firma?)"
    return 0
  }
  gh release download "upd-$NUM" -R "$REPO" -D "$TMP" -p "puente-$NUM.zip" >/dev/null 2>&1 || { avisa windows "no se pudo bajar puente-$NUM.zip"; return 0; }
  gh release download "upd-$NUM" -R "$REPO" -D "$TMP" -p notas.json >/dev/null 2>&1 || true
  cuadra "$TMP/ultima.txt" "$TMP/puente-$NUM.zip" || { avisa windows "puente-$NUM.zip no cuadra con su ultima.txt: no se publica"; return 0; }
  # (dentro de una función llamada con «||», set -e no para: cada paso que importa, a mano)
  mv "$TMP/puente-$NUM.zip" "$DIR/" && chmod 644 "$DIR/puente-$NUM.zip" || return 1
  # notas de versión (opcional: las compilaciones antiguas no las traen)
  if [ -f "$TMP/notas.json" ]; then
    mv "$TMP/notas.json" "$DIR/notas.json.tmp" && mv "$DIR/notas.json.tmp" "$DIR/notas.json" || true
  fi
  mv "$TMP/ultima.txt" "$DIR/ultima.txt.tmp" && mv "$DIR/ultima.txt.tmp" "$DIR/ultima.txt" || return 1
  find "$DIR" -maxdepth 1 -type f -exec chmod 644 {} +
  # Conservar solo los 3 últimos paquetes
  ls -1t "$DIR"/puente-*.zip | tail -n +4 | xargs -r rm -f
  echo "$(date -Is) publicada la compilación $NUM"
}
# (si falla, el Mac y Android siguen)
publica_windows || avisa windows "fallo inesperado"
# Mac: Release «mac-N» (la crea mac.yml a mano) → actualizaciones/mac/ (+ Puente-mac.zip, la
# última, para descargarla la primera vez)
MDIR="$DIR/mac"
mkdir -p "$MDIR"
MTAGS=$(gh release list -R "$REPO" -L 100 --json tagName -q '.[].tagName' | grep '^mac-[0-9]*$' | sort -t- -k2 -n -r || true)
MNUM=$(echo "$MTAGS" | head -1 | sed 's/^mac-//')
if [ -n "${MNUM:-}" ]; then
  MCUR=$( { head -1 "$MDIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
  if [ "${MCUR:-0}" -lt "$MNUM" ]; then
    nuevo_tmp
    if gh release download "mac-$MNUM" -R "$REPO" -D "$TMP" 2>/dev/null && [ -f "$TMP/ultima.txt" ] && [ -f "$TMP/puente-mac-$MNUM.zip" ] && cuadra "$TMP/ultima.txt" "$TMP/puente-mac-$MNUM.zip"; then
      cp "$TMP/puente-mac-$MNUM.zip" "$MDIR/Puente-mac.zip.tmp" && mv "$MDIR/Puente-mac.zip.tmp" "$MDIR/Puente-mac.zip"
      mv "$TMP/puente-mac-$MNUM.zip" "$MDIR/"
      mv "$TMP/ultima.txt" "$MDIR/ultima.txt.tmp" && mv "$MDIR/ultima.txt.tmp" "$MDIR/ultima.txt"
      find "$MDIR" -maxdepth 1 -type f -exec chmod 644 {} +
      ls -1t "$MDIR"/puente-mac-*.zip | tail -n +3 | xargs -r rm -f
      echo "$(date -Is) publicada la compilación de Mac $MNUM"
    else
      avisa mac "mac-$MNUM está incompleta o no cuadra"
    fi
  fi
  echo "$MTAGS" | tail -n +4 | while read -r t; do
    [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
  done
fi
# Android: Release «android-N» (la crea android.yml al publicar; la Vita está aparcada: no se añade
# aquí todavía) → actualizaciones/<sistema>/ (paquete + ultima.txt firmado)
for SIS in android; do
  SDIR="$DIR/$SIS"
  STAGS=$(gh release list -R "$REPO" -L 100 --json tagName -q '.[].tagName' | grep "^$SIS-[0-9]*$" | sort -t- -k2 -n -r || true)
  SNUM=$(echo "$STAGS" | head -1 | sed "s/^$SIS-//")
  [ -n "${SNUM:-}" ] || continue
  mkdir -p "$SDIR"
  SCUR=$( { head -1 "$SDIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
  nuevo_tmp; STMP=$TMP
  if [ "${SCUR:-0}" -lt "$SNUM" ] && gh release download "$SIS-$SNUM" -R "$REPO" -D "$STMP" 2>/dev/null && [ -f "$STMP/ultima.txt" ] && cuadra "$STMP/ultima.txt" "$(ls "$STMP"/puente-$SIS-$SNUM.* 2>/dev/null | head -1)"; then
    mv "$STMP"/puente-$SIS-$SNUM.* "$SDIR/"
    # sus notas (si las trae), antes de anunciar la versión
    if [ -f "$STMP/notas.json" ]; then
      mv "$STMP/notas.json" "$SDIR/notas.json.tmp" && mv "$SDIR/notas.json.tmp" "$SDIR/notas.json" || true
    fi
    mv "$STMP/ultima.txt" "$SDIR/ultima.txt.tmp" && mv "$SDIR/ultima.txt.tmp" "$SDIR/ultima.txt"
    find "$SDIR" -maxdepth 1 -type f -exec chmod 644 {} +
    ls -1t "$SDIR"/puente-$SIS-* | tail -n +3 | xargs -r rm -f
    echo "$(date -Is) publicada la compilación de $SIS $SNUM"
  elif [ "${SCUR:-0}" -lt "$SNUM" ]; then
    avisa "$SIS" "$SIS-$SNUM está incompleta o no cuadra"
  fi
  echo "$STAGS" | tail -n +4 | while read -r t; do
    [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
  done
done
# En GitHub, solo las 5 últimas Releases de actualización
echo "$TAGS" | tail -n +6 | while read -r t; do
  [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
done
