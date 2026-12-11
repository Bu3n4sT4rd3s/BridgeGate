#!/bin/sh
# Prueba de punta a punta de la V1 en Vita3K (dentro del contenedor vita3k-arch, con red del
# anfitrión): la Vita pide vincularse a la cuenta de pruebas, el PC de pruebas (anfitrion) la
# acepta, la Vita lo ve en Conectar, se conecta y enseña su vídeo; luego se pulsan botones (el
# anfitrión los registra). Capturas v1-*.png en /v.
#   CUENTA = cuenta de pruebas (zzprueba…), la misma que usa el anfitrión.
CUENTA=${CUENTA:-zzpruebavita1}
# el teclado de Vita3K no recibe texto de xdotool: la app lee lo «escrito» de este archivo
# (cada prueba empieza como una Vita nueva: sin identidad ni cuenta)
rm -rf /root/.local/share/Vita3K/Vita3K/ux0/data/puente
D=/root/.local/share/Vita3K/Vita3K/ux0/data/puente
mkdir -p $D && printf '%s\n' "$CUENTA" > $D/prueba-teclado.txt
Xvfb :5 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
export DISPLAY=:5
/v/nat/Vita3K --frontend sdl -r BRGT00001 > /v/salida.log 2>&1 &
P=$!
shot() { import -window root "/v/v1-$1.png"; }
key() { xdotool keydown "$1"; sleep 0.2; xdotool keyup "$1"; sleep "${2:-0.8}"; }
sleep 40
W=$(xdotool search --onlyvisible --name . | tail -1); xdotool windowactivate "$W" 2>/dev/null; xdotool windowfocus "$W" 2>/dev/null
shot 1-bienvenida
# VINCULAR A MI CUENTA (→ y ✕); el campo de la cuenta recibe el texto (archivo de prueba)
key Right; key x 3
shot 2-escrito
# PEDIR VINCULAR
key Down 1
shot 3-boton
key x 6
shot 5-pedido
# (el anfitrión acepta solo; la Vita pasa al Inicio)
sleep 15
shot 6-inicio
# CONECTAR (2.ª opción del Inicio) y el PC de pruebas
key Down; key x 4
shot 7-conectar
key x 25
shot 8-video
# botones: ✕, □, cruceta, L/R
for k in x z Up Down q e; do key "$k" 0.6; done
sleep 4
shot 9-video2
kill $P
