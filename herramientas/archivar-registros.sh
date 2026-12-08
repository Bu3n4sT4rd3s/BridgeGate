#!/bin/bash
# Guarda cada sesión de Bridge;Gate de los registros que suben los PCs: puente.log empieza de cero en
# cada arranque (y al actualizarse), así que se copia a servidor/registros-archivo/<PC>/ con la hora
# de arranque en el nombre. Se borra lo de más de 14 días. Lo lanza cron cada minuto.
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
for d in "$RAIZ"/servidor/registros/*/; do
  pc=$(basename "$d")
  f="$d/puente.log"
  [ -s "$f" ] || continue
  inicio=$(head -c 19 "$f" | tr -d ':-' | tr 'T' '-')
  [[ "$inicio" =~ ^[0-9]{8}-[0-9]{6}$ ]] || continue
  dst="$RAIZ/servidor/registros-archivo/$pc"
  mkdir -p "$dst"
  # (solo si ha crecido: el archivo de esa sesión se va completando)
  if [ ! -f "$dst/puente-$inicio.log" ] || [ "$(stat -c %s "$f")" -gt "$(stat -c %s "$dst/puente-$inicio.log")" ]; then
    cp "$f" "$dst/puente-$inicio.log"
  fi
done
find "$RAIZ/servidor/registros-archivo" -name 'puente-*.log' -mtime +14 -delete 2>/dev/null
