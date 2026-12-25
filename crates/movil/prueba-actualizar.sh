#!/bin/bash
# Actualizar desde la propia app en el emulador de Android: se instala la beta anterior
# (crates/movil/apk/anterior.apk), se vincula a la cuenta de pruebas, sale «HAY VERSIÓN NUEVA», se
# acepta y tiene que quedar la versión publicada, con la cuenta puesta. Capturas en fotos/.
set -x
O=fotos; mkdir -p $O
PKG=net.bridgegate.puente
cap() { adb exec-out screencap -p > "$O/$1.png"; }
key() { adb shell input keyevent "$1"; sleep "${2:-1}"; }
reg() { adb exec-out run-as $PKG cat files/puente.log; }
ver() { adb shell dumpsys package $PKG | grep -oE 'versionCode=[0-9]+' | head -1 | cut -d= -f2; }
cuenta() { adb exec-out run-as $PKG cat files/cuenta.json | grep -oE '"name":"[^"]*"'; }
# pulsa en la pantalla del sistema el botón con uno de estos textos
pulsa() {
  adb shell uiautomator dump /sdcard/u.xml >/dev/null; adb exec-out cat /sdcard/u.xml > $O/u.xml
  p=$(python3 - "$1" <<'P'
import re,sys
s=open('fotos/u.xml',encoding='utf8',errors='replace').read()
for m in re.finditer(r'<node [^>]*?text="([^"]*)"[^>]*?bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"',s):
    if re.fullmatch(sys.argv[1],m[1],re.I):
        print((int(m[2])+int(m[4]))//2,(int(m[3])+int(m[5]))//2); break
P
)
  [ -n "$p" ] && adb shell input tap $p
}
adb install -r crates/movil/apk/anterior.apk || exit 1
V0=$(ver)
# (el permiso «instalar apps desconocidas», que en un móvil se da a mano la primera vez)
adb shell appops set $PKG REQUEST_INSTALL_PACKAGES allow
adb shell settings put global hide_error_dialogs 1
adb shell am start -W -n $PKG/android.app.NativeActivity; sleep 25
adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS >/dev/null 2>&1; sleep 1
# (un cambio que la app no gestiona: Android cierra su pantalla y abre otra en el mismo proceso)
adb shell settings put secure font_weight_adjustment 300; sleep 12; cap 00-otra-pantalla
key DPAD_RIGHT; key ENTER 3
adb shell input text "$CUENTA"; sleep 1
key ENTER 2; key DPAD_DOWN; key ENTER 20
C0=$(cuenta)
sleep 15; cap 01-aviso
adb shell input tap 1778 960; sleep 3; cap 01-notas   # VER NOTAS: solo las del móvil
key BACK 3; cap 01-notas-cerradas
adb shell input tap 1654 960; sleep 3; cap 02-descargando   # ACTUALIZAR YA
for i in $(seq 12); do
  sleep 5; cap 03-paso-$i
  # (la primera vez, Android pide permitir que esta app instale)
  if pulsa 'Settings|Ajustes'; then sleep 3; cap 03-permiso; pulsa 'Allow from this source|Permitir.*'; sleep 2; key BACK 3; continue; fi
  pulsa 'Update|Install|Actualizar|Instalar'
  [ "$(ver)" != "$V0" ] && break
done
V1=$(ver); cap 04-instalada
reg > $O/antes.log; L0=$(wc -l < $O/antes.log)
sleep 4; adb shell am force-stop $PKG; adb shell am start -W -n $PKG/android.app.NativeActivity; sleep 35
cap 05-nueva; C1=$(cuenta); reg > $O/puente.log
ok() { if eval "$2"; then echo "$1 OK"; else echo "$1 FALTA"; fi; }
{ echo "versión: $V0 → $V1 (publicada: $NUEVA)"
  ok "actualizada desde la app" "[ '$V1' = '$NUEVA' ]"
  ok "una sola descarga" "[ $(grep -c 'se abre el instalador' $O/antes.log) = 1 ]"
  ok "una sola sesión con el servidor" "! grep -q 'misma identidad' $O/antes.log"
  echo "pantallas abiertas en el mismo proceso: $(grep -c 'Bridge;Gate para Android' $O/antes.log)"
  ok "la cuenta se conserva" "[ -n '$C0' ] && [ '$C0' = '$C1' ]"
  ok "arranca la nueva" "grep -q 'compilación $NUEVA' $O/puente.log"
  ok "ya no ofrece nada" "! tail -n +$((L0+1)) $O/puente.log | grep -q 'se ofrece la compilación'"; } | tee $O/resultado.txt
exit 0
