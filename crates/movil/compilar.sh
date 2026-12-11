#!/bin/bash
# Compila libpuente.so para Android con el NDK (ANDROID_NDK_HOME) y, si hay SDK (ANDROID_HOME con
# build-tools y una plataforma), empaqueta y firma el APK: herramientas en apk.sh.
# Uso: crates/movil/compilar.sh [check|build] [abi...]   (abi: arm64-v8a x86_64; por defecto los dos)
set -e
cd "$(dirname "$0")"
NDK=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-/root/android-sdk/android-ndk-r27d}}
API=28
export ANDROID_NDK_HOME=$NDK ANDROID_NDK_ROOT=$NDK LIBOPUS_NO_PKG=1 LIBOPUS_STATIC=1 CMAKE_POLICY_VERSION_MINIMUM=3.5
command -v cmake >/dev/null || export PATH=/root/android-sdk/cmake-3.31.6-linux-x86_64/bin:$PATH
TC=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
what=${1:-build}; shift || true
abis=${*:-arm64-v8a x86_64}
for abi in $abis; do
  case $abi in
    arm64-v8a) t=aarch64-linux-android ;;
    x86_64) t=x86_64-linux-android ;;
    *) echo "abi desconocida: $abi"; exit 1 ;;
  esac
  T=$(echo $t | tr a-z- A-Z_)
  export CARGO_TARGET_${T}_LINKER=$TC/${t}${API}-clang
  export EGL_NO_PKG_CONFIG=1
  export CC_${t//-/_}=$TC/${t}${API}-clang
  export CXX_${t//-/_}=$TC/${t}${API}-clang++
  export AR_${t//-/_}=$TC/llvm-ar
  export RANLIB_${t//-/_}=$TC/llvm-ranlib
  if [ "$what" = check ]; then
    cargo check --target $t --release
  else
    cargo build --target $t --release
    mkdir -p apk/lib/$abi
    cp target/$t/release/libpuente.so apk/lib/$abi/
    $TC/llvm-strip apk/lib/$abi/libpuente.so
    # libc++_shared no hace falta (sin C++); sí libEGL/libGLESv3/libmediandk/libaaudio, que son del sistema
  fi
done
