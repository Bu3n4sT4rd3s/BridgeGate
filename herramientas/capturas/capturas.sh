#!/bin/bash
# Capturas y GIF del README (docs/) en el servidor, sin Windows: Puente para Linux en una pantalla
# virtual (Xvfb), sin red y con datos de ejemplo, manejado por las órdenes de la prueba total (orden.txt).
# Uso: herramientas/capturas/capturas.sh [en|es]   (en → docs/, es → docs/es/; antes: cargo build --release -p puente en puente-comprobar)
set -e
R=$(cd "$(dirname "$0")/../.." && pwd); H=$R/herramientas/capturas
IDIOMA=${1:-en}; D=$R/docs; [ "$IDIOMA" = es ] && D=$R/docs/es; mkdir -p "$D/img"
W=$(mktemp -d); trap 'docker rm -f pvista >/dev/null 2>&1' EXIT
docker build -q -t puente-vista "$H" >/dev/null
lanzar() { # TAM [ENV...]
  local tam=$1; shift; local extra=(); for e in "$@"; do extra+=(-e "$e"); done
  docker rm -f pvista >/dev/null 2>&1 || true
  rm -f "$W/estado.json" "$W/orden.txt"
  docker run -d --name pvista --network none -v /root/.cache/puente-comprobar:/cache -v "$W":/out -e PUENTE_SIN_MSAA=1 -e LIBGL_ALWAYS_SOFTWARE=1 -e LD_LIBRARY_PATH=/opt/ffmpeg-linux/lib -e HOME=/out/home -e PUENTE_PRUEBA_TOTAL=/out -e PUENTE_PRUEBA=1 -e PUENTE_P5_FORZAR=1 -e PUENTE_P5_MUESTRA=1 -e PUENTE_VENTANA_TAM=$tam "${extra[@]}" puente-vista sh -c "Xvfb :5 -screen 0 ${tam}x24 +extension GLX >/dev/null 2>&1 & sleep 2; DISPLAY=:5 /cache/target/release/puente" >/dev/null
  printf 'nada\nidioma %s\nquieto\n' "$IDIOMA" > "$W/arranque.txt"; python3 "$H/drive.py" "$W" "$W/arranque.txt" >/dev/null
}
# pantallas
lanzar 1920x1080; python3 "$H/drive.py" "$W" "$H/pantallas.txt" >/dev/null
printf 'nada\nesperar 1500\nquieto\nfoto sala\nesperar 1500\nnada\n' > "$W/sala.txt"
lanzar 1920x1080 PUENTE_P5_SALA=1 PUENTE_P5_OCHO=1; python3 "$H/drive.py" "$W" "$W/sala.txt" >/dev/null
for n in menu biblioteca conectar perfil amigos juego compartir accesos pc ajustes sala; do
  python3 -c "from PIL import Image;Image.open('$W/fotos/$n.jpg').convert('RGB').resize((1600,900),Image.LANCZOS).save('$D/img/$n.jpg',quality=85,optimize=True)"
done
# GIF: grabación (sin -transdiff, GitHub dejaba restos de un fotograma en el siguiente) de la pantalla virtual mientras se navega
lanzar 1280x720
docker exec -d pvista sh -c "ffmpeg -loglevel error -f x11grab -framerate 30 -video_size 1280x720 -i :5 -c:v libx264 -preset ultrafast -crf 16 /out/rec.mp4"
python3 "$H/drive.py" "$W" "$H/gif.txt" >/dev/null
docker exec pvista pkill -INT ffmpeg; sleep 3
docker run --rm -v "$W":/w -v "$D":/d puente-vista ffmpeg -loglevel error -y -ss 1 -i /w/rec.mp4 -filter_complex "fps=10,scale=720:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=32[p];[b][p]paletteuse=dither=none" -gifflags -transdiff /d/demo.gif

# esquemas (*.svg, con las fuentes de la app; el técnico a 1.25)
for f in "$D"/*.svg; do
  n=$(basename "$f" .svg); z=1; case $n in banner|sesion|descargas-cabecera) z=1.5 ;; tecnico) z=1.25 ;; esac
  docker run --rm -v "$R/app/assets/p5":/usr/share/fonts/app -v "$D":/d puente-vista sh -c "fc-cache -f >/dev/null; rsvg-convert -z $z -o /d/$n.png /d/$n.svg"
done
echo "listo: $D"
