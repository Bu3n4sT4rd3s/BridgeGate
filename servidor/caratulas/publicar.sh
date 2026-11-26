#!/bin/bash
# Copia el catálogo de carátulas a donde lo sirve el servidor (/v1/actualizacion/caratulas/).
set -euo pipefail
D="$(cd "$(dirname "$0")" && pwd)"
OUT="$D/../actualizaciones/caratulas"
mkdir -p "$OUT"
cp -f "$D"/img/*.jpg "$OUT"/ 2>/dev/null || true
cp -f "$D/img/indice.json" "$OUT/indice.json.tmp" && mv "$OUT/indice.json.tmp" "$OUT/indice.json"
chmod 755 "$OUT"; find "$OUT" -type f -exec chmod 644 {} +
echo "catálogo publicado: $(ls "$OUT" | wc -l) archivos"
