#!/bin/bash
# Empaqueta y firma el APK con lo que dejó compilar.sh en apk/lib/<abi>/libpuente.so.
# Necesita ANDROID_HOME (build-tools y una plataforma 34+). Firma con ANDROID_KEYSTORE (+ _PASS)
# si existe; si no, con una clave de depuración nueva (entonces, para actualizar, hay que desinstalar).
set -ex
cd "$(dirname "$0")"
SDK=${ANDROID_HOME:-$ANDROID_SDK_ROOT}
BT=$(ls -d $SDK/build-tools/* | sort -V | tail -1)
PLAT=$(ls -d $SDK/platforms/android-* | grep -E "android-[0-9]+$" | sort -V | tail -1)
VER=${PUENTE_BUILD:-1}
rm -rf apk/res-c apk/*.apk && mkdir -p apk/res-c
sed "s/android:versionCode=\"1\"/android:versionCode=\"$VER\"/; s/android:versionName=\"0.1\"/android:versionName=\"0.$VER\"/" AndroidManifest.xml > apk/AndroidManifest.xml
$BT/aapt2 compile --dir res -o apk/res-c/res.zip
$BT/aapt2 link -o apk/base.apk --manifest apk/AndroidManifest.xml -I $PLAT/android.jar \
  --min-sdk-version 28 --target-sdk-version 34 apk/res-c/res.zip
(cd apk && zip -q -r base.apk lib)
$BT/zipalign -f -p 4 apk/base.apk apk/alineado.apk
{ set +x; } 2>/dev/null  # (la contraseña de la clave no sale en el registro ni en la orden)
KS=${ANDROID_KEYSTORE:-apk/depuracion.keystore}
PASS=${ANDROID_KEYSTORE_PASS:-android}
[ -f "$KS" ] || keytool -genkeypair -keystore "$KS" -storepass "$PASS" -keypass "$PASS" -alias puente \
  -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=BridgeGate"
export PASS
$BT/apksigner sign --ks "$KS" --ks-pass env:PASS --ks-key-alias puente --out apk/puente-android.apk apk/alineado.apk
rm -f apk/base.apk apk/alineado.apk
$BT/apksigner verify --print-certs apk/puente-android.apk | grep -E "certificate DN|SHA-256 digest" || true
ls -la apk/puente-android.apk
