#!/bin/sh
# Prueba de la V2 en Vita3K (dentro del contenedor vita3k-arch, con red del anfitrión): vincular
# a la cuenta de pruebas, recorrer Biblioteca (vacía), Amigos, Perfil (+ Medallas), Ajustes y
# Avisos; conectarse al PC de pruebas (vídeo + sonido + biblioteca), abrir la sala con
# START + SELECT, encender el micrófono, abrir un juego desde la pestaña JUEGOS, salir y ver la
# Biblioteca ya con los juegos de ese PC. Capturas v2-*.png en /v.
#   CUENTA = cuenta de pruebas (zzprueba…), la misma que usa el anfitrión.
CUENTA=${CUENTA:-zzpruebavita2}
rm -rf /root/.local/share/Vita3K/Vita3K/ux0/data/puente
D=/root/.local/share/Vita3K/Vita3K/ux0/data/puente
mkdir -p $D && printf '%s\n' "$CUENTA" > $D/prueba-teclado.txt
Xvfb :5 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
export DISPLAY=:5
# sin tarjeta de sonido en el contenedor: el driver «disk» de SDL guarda lo que suena en un
# archivo (para comprobar que llega el sonido del PC de pruebas) y lee el micrófono de otro
export SDL_AUDIO_DRIVER=disk SDL_AUDIO_DISK_OUTPUT_FILE=/v/v2-sonido.raw SDL_AUDIO_DISK_INPUT_FILE=/v/v2-micro.raw
/v/nat/Vita3K --frontend sdl -r BRGT00001 > /v/salida.log 2>&1 &
P=$!
shot() { import -window root "/v/v2-$1.png"; }
key() { xdotool keydown "$1"; sleep 0.2; xdotool keyup "$1"; sleep "${2:-0.8}"; }
# START + SELECT a la vez (Enter + Mayús derecha en Vita3K)
ss() { xdotool keydown Shift_R; xdotool keydown Return; sleep 0.3; xdotool keyup Return; xdotool keyup Shift_R; sleep "${1:-2}"; }
sleep 40
W=$(xdotool search --onlyvisible --name . | tail -1); xdotool windowactivate "$W" 2>/dev/null; xdotool windowfocus "$W" 2>/dev/null
# vincular (como en v1.sh)
key Right; key x 3
key Down 1
key x 6
sleep 15
shot 01-inicio
# (el Inicio recuerda la opción elegida: se toca la opción en la pantalla táctil)
# ventana 960x544 centrada en 1280x800 (origen 160,128): x,y de la Vita + origen
tap() { xdotool mousemove $((160 + $1)) $((128 + $2)) mousedown 1; sleep 0.25; xdotool mouseup 1; sleep "${3:-3}"; }
op() { tap 200 $((144 + $1 * 52)) 1.2; tap 200 $((144 + $1 * 52)) 4; }
op 0
shot 02-biblioteca-vacia
key c 3
op 3
shot 03-amigos
key c 3
op 4
shot 04-perfil
tap 748 154 4
shot 05-medallas
key c 3
key c 3
op 5
shot 06-ajustes
key e 2
shot 07-ajustes-jugar
key c 3
# AVISOS (△)
key v 3
shot 08-avisos
key c 3
# CONECTAR y el PC de pruebas
op 1
# (la lista recuerda el último PC elegido: se toca la fila del PC de pruebas, la primera)
tap 652 326 2
key x 25
shot 09-video
# sala de la partida
ss 3
shot 10-sala
# pestaña JUEGOS (R)
key e 3
shot 11-sala-juegos
key x 4
shot 12-juego-abierto
# IMAGEN Y SONIDO: hablar con los demás (voz)
key e 3
key x 3
shot 13-sala-imagen
# cerrar la sala y ver el vídeo; botones al juego
ss 3
for k in x Up; do key "$k" 0.6; done
sleep 5
shot 14-video2
# sala → BRIDGE;GATE (4.ª pestaña) → DESCONECTAR → confirmar
ss 3
key e 2; key e 2; key e 2; key e 2
key Down 1
shot 15-bridgegate
key x 3
shot 16-desconectar
key x 8
# tras desconectar se vuelve a CONECTAR: ○ al Inicio y Biblioteca con los juegos del PC de pruebas
key c 3
op 0
shot 17-biblioteca
kill $P
