#!/bin/bash
# Recoge la última versión firmada de GitHub (Release «upd-N» que crea la CI tras pasar la
# autoprueba) y la publica en el servidor de señalización.
# Lo ejecuta cron cada 2 minutos. Solo copia: la firma la comprueba cada PC antes de instalar.
set -euo pipefail
REPO=Bu3n4sT4rd3s/BridgeGate
DIR="$(cd "$(dirname "$0")" && pwd)/actualizaciones"
mkdir -p "$DIR"
TAGS=$(gh release list -R "$REPO" -L 30 --json tagName -q '.[].tagName' | grep '^upd-[0-9]*$' | sort -t- -k2 -n -r || true)
NUM=$(echo "$TAGS" | head -1 | sed 's/^upd-//')
[ -n "${NUM:-}" ] || exit 0
CUR=$( { head -1 "$DIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
if [ "${CUR:-0}" -lt "$NUM" ]; then
  TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
  gh release download "upd-$NUM" -R "$REPO" -D "$TMP" 2>/dev/null || exit 0
  [ -f "$TMP/ultima.txt" ] && [ -f "$TMP/puente-$NUM.zip" ] || exit 0
  mv "$TMP/puente-$NUM.zip" "$DIR/"
  # notas de versión (opcional: las compilaciones antiguas no las traen)
  if [ -f "$TMP/notas.json" ]; then
    mv "$TMP/notas.json" "$DIR/notas.json.tmp" && mv "$DIR/notas.json.tmp" "$DIR/notas.json" || true
  fi
  mv "$TMP/ultima.txt" "$DIR/ultima.txt.tmp" && mv "$DIR/ultima.txt.tmp" "$DIR/ultima.txt"
  find "$DIR" -maxdepth 1 -type f -exec chmod 644 {} +
  # Conservar solo los 3 últimos paquetes
  ls -1t "$DIR"/puente-*.zip | tail -n +4 | xargs -r rm -f
  echo "$(date -Is) publicada la compilación $NUM"
fi
# Mac: Release «mac-N» (la crea mac.yml a mano) → actualizaciones/mac/ (+ Puente-mac.zip, la
# última, para descargarla la primera vez)
MDIR="$DIR/mac"
mkdir -p "$MDIR"
MTAGS=$(gh release list -R "$REPO" -L 30 --json tagName -q '.[].tagName' | grep '^mac-[0-9]*$' | sort -t- -k2 -n -r || true)
MNUM=$(echo "$MTAGS" | head -1 | sed 's/^mac-//')
if [ -n "${MNUM:-}" ]; then
  MCUR=$( { head -1 "$MDIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
  if [ "${MCUR:-0}" -lt "$MNUM" ]; then
    MTMP=$(mktemp -d)
    TMP=$MTMP
    if gh release download "mac-$MNUM" -R "$REPO" -D "$TMP" 2>/dev/null && [ -f "$TMP/ultima.txt" ] && [ -f "$TMP/puente-mac-$MNUM.zip" ]; then
      cp "$TMP/puente-mac-$MNUM.zip" "$MDIR/Puente-mac.zip.tmp" && mv "$MDIR/Puente-mac.zip.tmp" "$MDIR/Puente-mac.zip"
      mv "$TMP/puente-mac-$MNUM.zip" "$MDIR/"
      mv "$TMP/ultima.txt" "$MDIR/ultima.txt.tmp" && mv "$MDIR/ultima.txt.tmp" "$MDIR/ultima.txt"
      find "$MDIR" -maxdepth 1 -type f -exec chmod 644 {} +
      ls -1t "$MDIR"/puente-mac-*.zip | tail -n +3 | xargs -r rm -f
      echo "$(date -Is) publicada la compilación de Mac $MNUM"
    fi
    rm -rf "$MTMP"
  fi
  echo "$MTAGS" | tail -n +4 | while read -r t; do
    [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
  done
fi
# PS Vita y Android: Release «vita-N» / «android-N» (las crean vita.yml y android.yml al publicar
# esas ramas) → actualizaciones/<sistema>/ (paquete + ultima.txt firmado)
for SIS in vita android; do
  SDIR="$DIR/$SIS"
  STAGS=$(gh release list -R "$REPO" -L 30 --json tagName -q '.[].tagName' | grep "^$SIS-[0-9]*$" | sort -t- -k2 -n -r || true)
  SNUM=$(echo "$STAGS" | head -1 | sed "s/^$SIS-//")
  [ -n "${SNUM:-}" ] || continue
  mkdir -p "$SDIR"
  SCUR=$( { head -1 "$SDIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
  STMP=$(mktemp -d)
  if [ "${SCUR:-0}" -lt "$SNUM" ] && gh release download "$SIS-$SNUM" -R "$REPO" -D "$STMP" 2>/dev/null && [ -f "$STMP/ultima.txt" ] && ls "$STMP"/puente-$SIS-$SNUM.* >/dev/null 2>&1; then
    mv "$STMP"/puente-$SIS-$SNUM.* "$SDIR/"
    mv "$STMP/ultima.txt" "$SDIR/ultima.txt.tmp" && mv "$SDIR/ultima.txt.tmp" "$SDIR/ultima.txt"
    find "$SDIR" -maxdepth 1 -type f -exec chmod 644 {} +
    ls -1t "$SDIR"/puente-$SIS-* | tail -n +3 | xargs -r rm -f
    echo "$(date -Is) publicada la compilación de $SIS $SNUM"
  fi
  rm -rf "$STMP"
  echo "$STAGS" | tail -n +4 | while read -r t; do
    [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
  done
done
# En GitHub, solo las 5 últimas Releases de actualización
echo "$TAGS" | tail -n +6 | while read -r t; do
  [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
done
