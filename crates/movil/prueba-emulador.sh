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
adb shell am start -W -n $PKG/android.app.NativeActivity
sleep 25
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
# botones del mando: A, X, cruceta, LB/RB (el PC de pruebas los registra)
for k in BUTTON_A BUTTON_X DPAD_UP DPAD_DOWN BUTTON_L1 BUTTON_R1; do key $k 0.6; done
sleep 4
cap 08-video2
# toque (la sala de la partida se abre con Atrás)
key BACK 3
cap 09-sala
key BACK 2
cap 10-cerrada
adb logcat -d -s puente:V > $O/logcat-puente.txt
adb logcat -d | grep -iE 'puente|FATAL|AndroidRuntime|libc|DEBUG|crash' | tail -400 > $O/logcat.txt
adb exec-out run-as $PKG cat files/puente.log > $O/puente.log 2>/dev/null
adb exec-out run-as $PKG cat files/panic.txt > $O/panic.txt 2>/dev/null
adb shell dumpsys gfxinfo $PKG | head -40 > $O/gfxinfo.txt
ls -la $O
exit 0
