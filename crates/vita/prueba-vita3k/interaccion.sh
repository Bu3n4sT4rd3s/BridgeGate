#!/bin/sh
Xvfb :5 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
export DISPLAY=:5
/v/nat/Vita3K --frontend sdl -r BRGT00001 > /v/salida.log 2>&1 &
P=$!
sleep 35
import -window root /v/i0.png
W=$(xdotool search --onlyvisible --name . | tail -1); xdotool windowactivate $W 2>/dev/null; xdotool windowfocus $W 2>/dev/null
for k in Down Down; do xdotool keydown $k; sleep 0.25; xdotool keyup $k; sleep 0.6; done
import -window root /v/i1.png
xdotool keydown x; sleep 0.25; xdotool keyup x; sleep 1
import -window root /v/i2.png
# toque en el botón TOCAR (ventana 960x544 centrada en 1280x800: origen 160,128)
xdotool mousemove 263 540 mousedown 1; sleep 0.3; xdotool mouseup 1; sleep 1.5
xdotool mousemove 263 540 mousedown 1; sleep 0.3; xdotool mouseup 1; sleep 1.5
import -window root /v/i3.png
# toque en la placa PERFIL
xdotool mousemove 300 407 mousedown 1; sleep 0.3; xdotool mouseup 1; sleep 1.2
import -window root /v/i4.png
kill $P
