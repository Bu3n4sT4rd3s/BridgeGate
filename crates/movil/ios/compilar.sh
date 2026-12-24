#!/bin/bash
# Compila la app de iOS (hace falta un Mac con Xcode). Sin proyecto de Xcode: la biblioteca estática
# de Rust, ios/*.m con clang y el .app a mano.
# Uso: crates/movil/ios/compilar.sh simulador|movil      → ios/salida/<cual>/Puente.app
# (movil: además ios/salida/puente-ios.ipa SIN firmar; la firma quien la instala: AltStore, Sideloadly…)
set -euo pipefail
cd "$(dirname "$0")/.."
case ${1:-} in
  simulador) t=aarch64-apple-ios-sim; sdk=iphonesimulator; plat=iPhoneSimulator; trip=arm64-apple-ios15.0-simulator ;;
  movil) t=aarch64-apple-ios; sdk=iphoneos; plat=iPhoneOS; trip=arm64-apple-ios15.0 ;;
  *) echo "uso: $0 simulador|movil"; exit 1 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET=15.0 LIBOPUS_NO_PKG=1 LIBOPUS_STATIC=1 CMAKE_POLICY_VERSION_MINIMUM=3.5
cargo rustc --release --target $t --lib --crate-type staticlib
S=ios/salida/$1; APP=$S/Puente.app
rm -rf "$S"; mkdir -p "$APP"
xcrun -sdk $sdk clang -target $trip -fobjc-arc -O2 -Wall -Iios ios/main.m ios/video.m ios/audio.m \
  target/$t/release/libpuente.a -dead_strip -o "$APP/puente" \
  -framework UIKit -framework Foundation -framework CoreGraphics -framework QuartzCore -framework OpenGLES -framework GameController \
  -framework VideoToolbox -framework CoreMedia -framework CoreVideo -framework AudioToolbox -framework AVFoundation -framework Security
xcrun -sdk $sdk strip -x "$APP/puente"
sed -e "s/@N@/${PUENTE_BUILD:-0}/g; s/@PLATAFORMA@/$plat/; s/@SDK@/$sdk/" ios/Info.plist > "$APP/Info.plist"
plutil -lint "$APP/Info.plist"
for x in "60x60@2x 120" "60x60@3x 180" "76x76@2x~ipad 152"; do
  set -- "$1" $x
  sips -s format png -z $3 $3 ../../app/assets/icono.png --out "$APP/AppIcon$2.png" >/dev/null
done
printf 'APPL????' > "$APP/PkgInfo"
if [ $sdk = iphonesimulator ]; then
  codesign --force -s - "$APP"
else
  rm -rf ios/salida/Payload; mkdir ios/salida/Payload; cp -R "$APP" ios/salida/Payload/
  (cd ios/salida && rm -f puente-ios.ipa && zip -qry puente-ios.ipa Payload && rm -rf Payload)
  ls -l ios/salida/puente-ios.ipa
fi
