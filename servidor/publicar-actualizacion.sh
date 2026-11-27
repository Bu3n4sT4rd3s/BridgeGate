#!/bin/bash
# Recoge la última versión firmada de GitHub (Release «upd-N» que crea la CI tras pasar la
# autoprueba) y la publica en el servidor de señalización.
# Lo ejecuta cron cada 2 minutos. Solo copia: la firma la comprueba cada PC antes de instalar.
set -euo pipefail
REPO=Bu3n4sT4rd3s/puente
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
  mv "$TMP/ultima.txt" "$DIR/ultima.txt.tmp" && mv "$DIR/ultima.txt.tmp" "$DIR/ultima.txt"
  find "$DIR" -maxdepth 1 -type f -exec chmod 644 {} +
  # Conservar solo los 3 últimos paquetes
  ls -1t "$DIR"/puente-*.zip | tail -n +4 | xargs -r rm -f
  echo "$(date -Is) publicada la compilación $NUM"
fi
# En GitHub, solo las 5 últimas Releases de actualización
echo "$TAGS" | tail -n +6 | while read -r t; do
  [ -n "$t" ] && gh release delete "$t" -R "$REPO" -y --cleanup-tag >/dev/null 2>&1 || true
done
