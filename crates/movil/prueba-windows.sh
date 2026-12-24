#!/bin/bash
# La app de Android (emulador) contra un Bridge;Gate de Windows de verdad (windows-real.yml), con la
# cuenta de pruebas $CUENTA: vincular, conectar, ver el escritorio, mando táctil, abrir el juego de
# prueba desde el móvil y desconectar. Capturas y registro en fotos/.
set -x
O=fotos; mkdir -p $O
PKG=net.bridgegate.puente
cap() { adb exec-out screencap -p > "$O/$1.png"; }
key() { adb shell input keyevent "$1"; sleep "${2:-1}"; }
tap() { adb shell input swipe $1 $2 $1 $2 ${3:-500}; sleep 0.7; }
reg() { adb exec-out run-as $PKG cat files/puente.log; }
adb install -r crates/movil/apk/puente-android.apk || exit 1
adb shell settings put global hide_error_dialogs 1
adb shell am start -W -n $PKG/android.app.NativeActivity; sleep 25
adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null 2>&1; sleep 1
key DPAD_RIGHT; key ENTER 3
adb shell input text "$CUENTA"; sleep 1
key ENTER 2; key DPAD_DOWN; key ENTER 6
cap 01-pedido
# (el Windows puede tardar en crear la cuenta: se vuelve a pedir)
for i in 1 2 3; do
  sleep 20; cap 02-inicio
  adb exec-out run-as $PKG cat files/cuenta.json 2>/dev/null | grep -q "$CUENTA" && break
  key ENTER 3
done
sleep 5
key DPAD_DOWN; key ENTER 6; cap 03-conectar
key ENTER 30; cap 04-video
tap 2105 625; tap 2245 495; tap 280 208   # A, B, L1
adb shell input swipe 300 450 390 450 900; sleep 1   # stick izquierdo
adb shell input tap 1200 38; sleep 3; cap 05-sala
adb shell input tap 1073 338; sleep 4; cap 06-juegos
adb shell input tap 1416 516; sleep 3; cap 07-elegido
key ENTER 15; cap 08-abierto
key BACK 3; sleep 5; cap 09-juego
tap 2105 625; tap 2245 495
sleep 40; cap 10-luego
reg > $O/puente.log
ok() { if eval "$2"; then echo "$1 OK"; else echo "$1 FALTA"; fi; }
{ ok "conectado" "grep -q 'conectado con' $O/puente.log"; ok "vídeo" "grep -q 'primer fotograma' $O/puente.log"; ok "sin cierres" "! adb exec-out run-as $PKG ls files | grep -q panic"; } | tee $O/resultado.txt
adb shell input tap 1200 38; sleep 2; adb shell input tap 440 536; sleep 1.5; adb shell input tap 440 536; sleep 4; cap 11-desconectado
exit 0
