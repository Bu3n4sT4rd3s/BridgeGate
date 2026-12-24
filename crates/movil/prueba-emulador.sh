#!/bin/bash
# Prueba en el emulador de Android (lo lanza android.yml con el emulador ya arrancado y el PC de
# pruebas en marcha con la cuenta $CUENTA): arranca la app, pide vincularse a la cuenta, el PC de
# pruebas lo acepta, conecta y enseña su vídeo; luego pulsa botones del mando (el PC los
# registra). Capturas y registros en fotos/.
set -x
O=fotos
mkdir -p $O
PKG=net.bridgegate.puente
cap() { adb exec-out screencap -p > "$O/$1.png"; }
key() { adb shell input keyevent "$1"; sleep "${2:-1}"; }
adb shell getprop ro.product.cpu.abilist
adb install -r crates/movil/apk/puente-android.apk || exit 1
adb logcat -c
adb shell cmd alarm set-timezone Europe/Madrid; adb shell date; date -u
# (el emulador a veces enseña «Pixel Launcher isn't responding» y se come las teclas: sin diálogos)
adb shell settings put global hide_error_dialogs 1
cerrar_dialogos() { adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null 2>&1; }
cerrar_dialogos
adb shell am start -W -n $PKG/android.app.NativeActivity
sleep 25
cerrar_dialogos; sleep 1
cap 01-arranque
# VINCULAR A MI CUENTA (→ e Intro) y escribir la cuenta de pruebas
key DPAD_RIGHT
key ENTER 3
cap 02-campo
adb shell input text "${CUENTA:-zzpruebaandroid}"
sleep 1
key ENTER 2
cap 03-escrito
# PEDIR VINCULAR
key DPAD_DOWN
key ENTER 6
cap 04-pedido
# (el PC de pruebas acepta solo; la app pasa al Inicio)
sleep 15
cap 05-inicio
# CONECTAR (2.ª opción del Inicio) y el PC de pruebas
key DPAD_DOWN
key ENTER 5
cap 06-conectar
key ENTER 25
cap 07-video
# mando táctil (sin mando físico todavía): mantener cada control medio segundo con el dedo; el PC
# de pruebas tiene que recibir cada botón (spec-android §1)
tap() { adb shell input swipe $1 $2 $1 $2 ${3:-500}; sleep 0.7; }
N0=$(grep -c 'mando: botones' /tmp/anfitrion.log 2>/dev/null || echo 0)
cap 07a-mando-tactil
tap 2105 625   # A
tap 2245 495   # B
tap 1965 495   # X
tap 2105 365   # Y
tap 280 208    # L1
tap 2120 208   # R1
tap 795 658    # cruceta arriba (la pantalla deja 128 px a la izquierda: escala 0,947)
sleep 3
grep 'mando: botones' /tmp/anfitrion.log | tail -n +$((N0+1)) > $O/mando-tactil.txt
for b in 1000 2000 4000 8000 0100 0200 0001; do
  if grep -q "botones $b" $O/mando-tactil.txt; then echo "táctil $b OK"; else echo "táctil $b FALTA"; fi
done | tee $O/mando-tactil-resultado.txt
# pestaña SESIÓN (arriba en el centro) = la sala
adb shell input tap 1200 38; sleep 3
cap 07b-sesion
# la sala en los tres modos de teclas (spec-android §3): táctil (sin letras), mando (sus botones) y
# teclado físico (las letras del PC). El emulador no tiene teclado físico: se fija con una propiedad.
for m in tactil mando teclado; do
  adb shell setprop debug.puente.modo $m; sleep 2.5
  cap 07c-sala-$m
done
adb shell setprop debug.puente.modo tactil; sleep 1.5; adb shell setprop debug.puente.modo nada; sleep 1.2
# la sala del móvil (spec-android §4): PARTIDA, la ficha de un jugador (Intro sobre el elegido),
# y JUEGOS (E = pestaña siguiente)
# (el PC de pruebas no tiene sala: una de muestra con jugadores, espectador, chat y juegos; los
# toques van al lienzo de 2400×1080, que en el emulador queda en x = 128 + 0,947·X, y = 28 + 0,947·Y)
adb shell setprop debug.puente.sala muestra; sleep 2.5
cap 07d-sala-partida
toca() { adb shell input tap $(( 128 + $1 * 947 / 1000 )) $(( 28 + $2 * 947 / 1000 )); sleep "${3:-2}"; }
toca 1526 292 2.5   # la ficha de ANA (J1)
cap 07e-sala-ficha
toca 1871 308 1.2   # HACERLE ADMIN (peligrosa): primer toque, se arma
cap 07e-sala-ficha-armada
toca 1734 680 2     # CERRAR (abajo de la ficha)
toca 330 420 2.5    # OPCIONES DE LA SALA (tarjeta del móvil, spec-android §5)
cap 07e-sala-opciones
toca 300 1000 1.5   # fuera: se cierran
toca 998 328 2.5    # pestaña JUEGOS
cap 07f-sala-juegos
# pestañas con la lista genérica (spec §5): IMAGEN Y SONIDO, PC y BRIDGE;GATE
toca 976 454 2.5    # IMAGEN Y SONIDO
cap 07g-sala-imagen
toca 954 580 2.5    # PC
cap 07g-sala-pc
toca 932 706 2.5    # BRIDGE;GATE
cap 07g-sala-bg
toca 998 202 2      # pestaña PARTIDA
# la franja de una votación (sin votar y ya votada) y la de una petición (spec §5)
for v in voto votado peticion; do
  adb shell setprop debug.puente.sala $v; sleep 2.5
  cap 07h-sala-$v
done
adb shell setprop debug.puente.sala nada; sleep 1.2
# chat y órdenes con la sala del PC de pruebas, que pierde la mitad de los paquetes de órdenes y de
# confirmaciones: cada una tiene que llegar, una sola vez y en orden
for n in 1 2 3 4 5; do
  adb shell input tap 1668 869; sleep 1
  adb shell input text "mensaje$n"; sleep 0.7
  key ENTER 1
done
sleep 8
cap 07i-chat
# (OPCIONES desde otra pestaña: tiene que verse; antes se abría sin verse y bloqueaba la sala)
toca 932 706 2.5
cap 07i-otra-pestana
toca 330 420 2.5    # OPCIONES DE LA SALA
for n in 1 2 3; do adb shell input tap 2172 295; sleep 2.5; done   # No dejar entrar a nadie más: sí, no, sí
sleep 4
cap 07j-opciones
toca 300 1000 1.5
{
  grep '^orden hecha: chat' /tmp/anfitrion.log | awk '{print $4}' | tr '\n' ' ' | sed 's/ $//' > /tmp/chat.txt
  [ "$(cat /tmp/chat.txt)" = "mensaje1 mensaje2 mensaje3 mensaje4 mensaje5" ] && echo "chat con pérdidas OK" || echo "chat con pérdidas FALTA: $(cat /tmp/chat.txt)"
  grep '^orden hecha: sala' /tmp/anfitrion.log | grep -oE 'true|false' | tr '\n' ' ' | sed 's/ $//' > /tmp/sala.txt
  [ "$(cat /tmp/sala.txt)" = "true false true" ] && echo "órdenes de la sala con pérdidas OK" || echo "órdenes de la sala FALTA: $(cat /tmp/sala.txt)"
  echo "perdidas a propósito: $(grep -c 'perdida a propósito' /tmp/anfitrion.log) · repetidas sin hacer: $(grep -c 'repetida, no se hace' /tmp/anfitrion.log) · sin confirmar: $(grep -c 'SIN confirmar' /tmp/anfitrion.log)"
} | tee $O/ordenes-resultado.txt
key BACK 2
# botones de un mando físico: A, X, LB/RB (el PC de pruebas los registra; la cruceta ya va en el táctil)
for k in BUTTON_A BUTTON_X BUTTON_L1 BUTTON_R1; do key $k 0.6; done
sleep 4
cap 08-video2
# toque (la sala de la partida se abre con Atrás)
key BACK 3
cap 09-sala
key BACK 2
cap 10-cerrada
# otra vez desde el Inicio (ya vinculado): Biblioteca con sus atajos como botones (opción A)
adb shell am force-stop $PKG; sleep 2
adb shell am start -W -n $PKG/android.app.NativeActivity; sleep 20
cerrar_dialogos; sleep 1
cap 11-inicio
key ENTER 4
cap 12-biblioteca
for m in mando teclado; do
  adb shell setprop debug.puente.modo $m; sleep 2.5
  cap 12-biblioteca-$m
done
adb shell setprop debug.puente.modo tactil; sleep 1.5; adb shell setprop debug.puente.modo nada; sleep 1.2
key BACK 3
# Ajustes (6.ª opción) → pestaña Jugar → Mandos → MIS CONTROLES (editor sobre fondo neutro)
for i in 1 2 3 4 5; do key DPAD_DOWN 0.5; done
key ENTER 4
cap 13-ajustes
key E 2
cap 14-ajustes-jugar
# sonidos de los menús: con una tecla se abre un altavoz (uso «juego») y, callado 1 s, se cierra
altavoz() { adb shell dumpsys audio | grep -E 'AudioPlaybackConfiguration' | grep 'USAGE_GAME'; }
key DPAD_DOWN 0.2; altavoz | tee $O/sfx-suena.txt; sleep 4; altavoz | tee $O/sfx-callado.txt
key DPAD_UP 1
adb shell dumpsys audio > $O/audio.txt
{ grep -q 'state:started' $O/sfx-suena.txt && ! grep -q 'state:started' $O/sfx-callado.txt && echo "sonidos de los menús OK" || echo "sonidos de los menús FALTA"; } | tee $O/sfx-resultado.txt
# DE SERIE: Fotogramas a 60 (→) y el botón lo devuelve a 30
fps() { adb exec-out run-as $PKG cat files/vita.json | tr -d ' \r' | grep -oE '"fps":[0-9]+' | cut -d: -f2; }
key DPAD_RIGHT 1.5; F1=$(fps)
cap 14-ajustes-60fps
adb shell input tap 2263 960; sleep 1.5; F2=$(fps)
cap 14-ajustes-de-serie
{ [ "$F1" = 60 ] && [ "$F2" = 30 ] && echo "DE SERIE OK (60 → 30)" || echo "DE SERIE FALTA («$F1» → «$F2»)"; } | tee $O/de-serie-resultado.txt
# (la vista previa de cada ajuste, con su valor de serie)
for i in 1 2 3; do key DPAD_DOWN 0.6; cap 14-ajustes-jugar-$i; done
cap 15-mis-controles
key ENTER 3
cap 16-editor-neutro
adb shell input tap 1288 732; sleep 2
cap 17-guardado
adb logcat -d -s puente:V > $O/logcat-puente.txt
adb logcat -d | grep -iE 'puente|FATAL|AndroidRuntime|libc|DEBUG|crash' | tail -400 > $O/logcat.txt
adb exec-out run-as $PKG cat files/puente.log > $O/puente.log 2>/dev/null
{ grep -q 'IP local' $O/puente.log && ! grep -qE '([0-9]{1,3}\.){3}[0-9]{1,3}:' $O/puente.log && echo "registro sin IPs OK" || echo "registro sin IPs FALTA"; } | tee $O/ips-resultado.txt
adb exec-out run-as $PKG cat files/panic.txt > $O/panic.txt 2>/dev/null
adb shell dumpsys gfxinfo $PKG | head -40 > $O/gfxinfo.txt
ls -la $O
exit 0
