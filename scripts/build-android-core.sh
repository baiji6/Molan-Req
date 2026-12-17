#!/usr/bin/env bash
# 用 NDK 把核心交叉编译成 Android 的 .so（arm64-v8a / armeabi-v7a / x86_64）。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API="${ANDROID_API:-24}"

NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
  SDK="${ANDROID_SDK_ROOT:-$ANDROID_HOME}"
  NDK="$(ls -d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -1)"
fi
[ -d "$NDK" ] || { echo "找不到 NDK，ANDROID_NDK_HOME=$NDK" >&2; exit 1; }
echo "NDK: $NDK"

TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -d "$TOOLCHAIN" ] || TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x64/bin"

export PATH="$HOME/.cargo/bin:$PATH"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android

build_one() {
  local abi="$1" target="$2" clang="$3"
  local linker="$TOOLCHAIN/$clang"
  [ -x "$linker" ] || { echo "::warning::缺少链接器 $linker，跳过 $abi"; return 0; }
  local upper
  upper="$(echo "$target" | tr 'a-z-' 'A-Z_')"
  echo "--- $abi / $target"
  env "CARGO_TARGET_${upper}_LINKER=$linker" \
      "CC_${target}=$linker" \
      "AR_${target}=$TOOLCHAIN/llvm-ar" \
      cargo build --release --target "$target" --manifest-path "$ROOT/core/Cargo.toml"
  ls -la "$ROOT/core/target/$target/release/libmolan_core.so"
}

build_one arm64-v8a aarch64-linux-android "aarch64-linux-android${API}-clang"
build_one armeabi-v7a armv7-linux-androideabi "armv7a-linux-androideabi${API}-clang"
build_one x86_64 x86_64-linux-android "x86_64-linux-android${API}-clang"
echo "done"
