#!/bin/bash
# Copia el catálogo de carátulas a donde lo sirve el servidor (/v1/actualizacion/caratulas/).
set -euo pipefail
D="$(cd "$(dirname "$0")" && pwd)"
OUT="$D/../actualizaciones/caratulas"
mkdir -p "$OUT"
cp -f "$D"/img/*.jpg "$OUT"/
# (fuera las que ya no están en el catálogo)
for f in "$OUT"/*.jpg; do [ -e "$D/img/$(basename "$f")" ] || rm -f "$f"; done
[ -f "$D/img/controles.json" ] && cp -f "$D/img/controles.json" "$OUT/controles.json"
cp -f "$D/img/indice.json" "$OUT/indice.json.tmp" && mv "$OUT/indice.json.tmp" "$OUT/indice.json"
chmod 755 "$OUT"; find "$OUT" -type f -exec chmod 644 {} +
echo "catálogo publicado: $(ls "$OUT" | wc -l) archivos"
