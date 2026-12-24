#!/bin/bash
# Prueba en el simulador de iPhone (la lanza ios.yml con el PC de pruebas ya en marcha con la cuenta
# $CUENTA). simctl no sabe tocar la pantalla: las órdenes van por el archivo PUENTE_PRUEBA (ver
# crates/movil/src/ios.rs); los dedos entran por el mismo sitio que los de UIKit. Capturas en fotos/.
set -x
O=fotos; mkdir -p $O
APP=crates/movil/ios/salida/simulador/Puente.app
ID=net.bridgegate.puente
R=$O/resultado.txt; : > $R
UDID=$(xcrun simctl list devices available -j | python3 -c '
import json,sys
d=json.load(sys.stdin)["devices"]
x=[(k,i["name"],i["udid"]) for k,v in sorted(d.items()) if "iOS" in k for i in v if i["name"].startswith("iPhone")]
print(x[-1],file=sys.stderr); print(x[-1][2])')
[ -n "$UDID" ] || exit 1
xcrun simctl boot $UDID; xcrun simctl bootstatus $UDID -b
xcrun simctl install $UDID $APP || exit 1
# (sin el aviso de bienvenida del teclado, que tapa la pantalla)
xcrun simctl spawn $UDID defaults write com.apple.keyboard.preferences DidShowContinuousPathIntroduction -bool true
xcrun simctl privacy $UDID grant microphone $ID
P=/tmp/ordenes.txt
abrir() { : > $P; SIMCTL_CHILD_PUENTE_PRUEBA=$P xcrun simctl launch --terminate-running-process $UDID $ID; }
o() { echo "$1" >> $P; sleep "${2:-1}"; }
cap() { xcrun simctl io $UDID screenshot --type=png $O/$1.png >/dev/null 2>&1; }
ok() { if eval "$2"; then echo "$1 OK"; else echo "$1 FALTA"; fi | tee -a $R; }
H=/tmp/anfitrion.log
abrir; sleep 20
DATOS=$(xcrun simctl get_app_container $UDID $ID data)
REG="$DATOS/Documents/puente.log"
cap 01-arranque
ok "arranque" "grep -q 'pantalla ' '$REG'"
# VINCULAR A MI CUENTA y escribir la cuenta de pruebas
o "tecla ArrowRight"; o "tecla Enter" 3
cap 02-campo
o "texto ${CUENTA:-zzpruebaios}"; o "tecla Enter" 2
cap 03-escrito
o "tecla ArrowDown"; o "tecla Enter" 6
cap 04-pedido
sleep 15
cap 05-inicio
o "tecla ArrowDown"; o "tecla Enter" 5
cap 06-conectar
o "tecla Enter" 25
cap 07-video
ok "vídeo decodificado" "grep -q 'primer fotograma' '$REG'"
# mando táctil: cada control medio segundo; el PC de pruebas tiene que recibirlo
N0=$(grep -c 'mando: botones' $H)
o "der 2105 625 500" 1.2; o "der 2245 495 500" 1.2; o "der 1965 495 500" 1.2; o "der 2105 365 500" 1.2
o "izq 280 208 500" 1.2; o "der 2120 208 500" 1.2; o "izq 705 700 500" 3
grep 'mando: botones' $H | tail -n +$((N0+1)) > $O/mando-tactil.txt
for b in 1000 2000 4000 8000 0100 0200 0001; do ok "táctil $b" "grep -q 'botones $b' $O/mando-tactil.txt"; done
# los sticks: arrastrar a la derecha y arriba
o "izq 300 450 700 90 0" 1.5; o "izq 300 450 700 0 -90" 1.5; o "der 1680 830 700 90 0" 1.5; o "der 1680 830 700 0 -90" 3
grep 'mando: botones' $H | tail -n +$((N0+1)) > $O/mando-tactil.txt
ok "stick izquierdo" "grep -qE 'izq \([1-9][0-9]{4}, 0\)' $O/mando-tactil.txt && grep -qE 'izq \(0, [1-9][0-9]{4}\)' $O/mando-tactil.txt"
ok "stick derecho" "grep -qE 'der \([1-9][0-9]{4}, 0\)' $O/mando-tactil.txt && grep -qE 'der \(0, [1-9][0-9]{4}\)' $O/mando-tactil.txt"
# la sala
o "izq 1200 38" 3   # (la pestaña va pegada arriba, no al lienzo centrado)
cap 08-sala
for m in mando teclado tactil; do o "modo $m" 2; cap 08-sala-$m; done
o "sala muestra" 2.5; cap 09-sala-muestra
o "sala nada" 1.5
# chat y órdenes con pérdidas a propósito: cada una llega, una sola vez y en orden
for n in 1 2 3 4 5; do o "toca 1626 888"; o "texto mensaje$n" 0.8; o "tecla Enter"; done
sleep 8; cap 10-chat
# (OPCIONES desde otra pestaña: tiene que verse, no bloquear la sala)
o "toca 932 706" 2; cap 10-otra-pestana
o "toca 330 420" 2.5
for n in 1 2 3; do o "toca 2158 282" 2.5; done
sleep 4; cap 11-opciones
# CERRAR (justo encima del campo del chat): no lo enfoca. Si lo enfocara, este texto saldría en el chat
o "toca 1500 892" 2; cap 11-cerrada
o "texto atravesado" 1; o "tecla Enter" 3
ok "cerrar opciones no toca el chat" "! grep -q '^orden hecha: chat atravesado' $H"
C=$(grep '^orden hecha: chat' $H | awk '{print $4}' | tr '\n' ' ' | sed 's/ $//')
S=$(grep '^orden hecha: sala' $H | grep -oE 'true|false' | tr '\n' ' ' | sed 's/ $//')
ok "chat con pérdidas" "[ '$C' = 'mensaje1 mensaje2 mensaje3 mensaje4 mensaje5' ]"
ok "órdenes de la sala con pérdidas" "[ '$S' = 'true false true' ]"
echo "sin confirmar: $(grep -c 'SIN confirmar' $H)" | tee -a $R
ok "la sala se abre al tocarla" "[ -n '$S$C' ]"
o "atras" 2
# un mando físico (simulado): A
N0=$(grep -c 'mando: botones' $H)
o "mando 1000 500" 3
ok "mando físico A" "grep 'mando: botones' $H | tail -n +$((N0+1)) | grep -q 'botones 1000'"
cap 12-video2
# segundo plano y vuelta: la app sigue viva y el vídeo se recupera
xcrun simctl launch $UDID com.apple.Preferences; sleep 6
xcrun simctl launch $UDID $ID; sleep 10
cap 13-vuelta
N0=$(grep -c 'mando: botones' $H)
o "mando 2000 500" 3
ok "sigue conectado al volver del segundo plano" "grep 'mando: botones' $H | tail -n +$((N0+1)) | grep -q 'botones 2000'"
# otra vez desde el Inicio, ya vinculado
abrir; sleep 20
cap 14-inicio
o "tecla Enter" 4; cap 15-biblioteca
o "tecla Escape" 3
for i in 1 2 3 4 5; do o "tecla ArrowDown" 0.5; done
o "tecla Enter" 4; cap 16-ajustes
o "tecla E" 2; o "tecla E" 2; cap 17-ajustes-compartir
# quitar el aparato de la cuenta (el último botón de Cuenta; pide confirmar) → otra vez la Bienvenida
o "tecla E" 2; o "tecla E" 2; o "tecla E" 2   # (Compartir → Avisos → Atajos → Cuenta)
for i in 1 2 3 4 5 6; do o "tecla ArrowDown" 0.4; done
cap 18-quitar
o "tecla Enter" 2; cap 19-seguro
o "tecla Enter" 25; cap 20-bienvenida
ok "quitar de la cuenta" "grep '^cuenta .*equipos' $H | tail -1 | grep -qv iPhone"
ok "resumen de red" "grep -q 'red (1[0-9] s)' '$REG'"
ok "sonidos de los menús" "! grep -q 'sin altavoz' '$REG'"
ok "registro sin IPs" "grep -q 'IP local' '$REG' && ! grep -qE '([0-9]{1,3}\.){3}[0-9]{1,3}:' '$REG'"
cp "$REG" $O/puente.log; cp "$DATOS/Documents/panic.txt" $O/ 2>/dev/null
xcrun simctl spawn $UDID log show --last 15m --style compact --predicate 'process == "puente"' 2>/dev/null | tail -300 > $O/sistema.txt
cp ~/Library/Logs/DiagnosticReports/puente* $O/ 2>/dev/null
ok "sin cierres inesperados" "[ ! -e $O/panic.txt ] && ! ls $O/puente*.ips >/dev/null 2>&1"
xcrun simctl shutdown $UDID
cat $R
! grep -q FALTA $R
