#!/bin/bash
# Recoge la última versión firmada de GitHub y la publica en el servidor de señalización.
# Lo ejecuta cron cada 2 minutos. Solo copia: la firma la comprueba cada PC antes de instalar.
set -euo pipefail
REPO=Bu3n4sT4rd3s/puente
DIR="$(cd "$(dirname "$0")" && pwd)/actualizaciones"
mkdir -p "$DIR"
read -r ID NUM < <(gh run list -R "$REPO" -w build -b main -e push -s success -L 1 \
  --json databaseId,number -q '.[0] | "\(.databaseId) \(.number)"')
[ -n "${NUM:-}" ] || exit 0
CUR=$( { head -1 "$DIR/ultima.txt" 2>/dev/null || true; } | sed -n 's/.*"build":\([0-9]*\).*/\1/p')
[ "${CUR:-0}" -lt "$NUM" ] || exit 0
TMP=$(mktemp -d); trap 'rm -rf "$TMP"' EXIT
gh run download "$ID" -R "$REPO" -n puente-actualizacion -D "$TMP" 2>/dev/null || exit 0
[ -f "$TMP/ultima.txt" ] && [ -f "$TMP/puente-$NUM.zip" ] || exit 0
mv "$TMP/puente-$NUM.zip" "$DIR/"
mv "$TMP/ultima.txt" "$DIR/ultima.txt.tmp" && mv "$DIR/ultima.txt.tmp" "$DIR/ultima.txt"
find "$DIR" -maxdepth 1 -type f -exec chmod 644 {} +
# Conservar solo los 3 últimos paquetes
ls -1t "$DIR"/puente-*.zip | tail -n +4 | xargs -r rm -f
echo "$(date -Is) publicada la compilación $NUM"
