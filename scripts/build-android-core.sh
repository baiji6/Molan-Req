#!/usr/bin/env bash
# 用 NDK 把核心交叉编译成 Android 的 .so，只出 arm64-v8a / armeabi-v7a 两个 ABI，
# 然后用自研加固工具（tools/molan-guard）加密成 .pak，并编出加载器 libmolan_guard.so。
#
# 产物：
#   packaging/android/assets/molan_core.pak       核心密文（APK 里只有这个）
#   packaging/android/jniLibs/<abi>/libmolan_guard.so  解密加载器
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
API="${ANDROID_API:-24}"
GUARD="$ROOT/tools/molan-guard"

NDK="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [ -z "$NDK" ] || [ ! -d "$NDK" ]; then
  SDK="${ANDROID_SDK_ROOT:-$ANDROID_HOME}"
  NDK="$(ls -d "$SDK"/ndk/* 2>/dev/null | sort -V | tail -1)"
fi
[ -d "$NDK" ] || { echo "找不到 NDK，ANDROID_NDK_HOME=$NDK" >&2; exit 1; }
echo "NDK: $NDK"

TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
[ -d "$TOOLCHAIN" ] || TOOLCHAIN="$NDK/toolchains/llvm/prebuilt/linux-x64/bin"
STRIP="$TOOLCHAIN/llvm-strip"

export PATH="$HOME/.cargo/bin:$PATH"
rustup target add aarch64-linux-android armv7-linux-androideabi

# 先把依赖抓到本地，再修上游 crate 的 32 位 Android 编译错误（rustpython-vm io.rs 的
# u32/u16 比较），否则 armeabi-v7a 一定编不过。详见 scripts/patch-deps.sh。
cargo fetch --manifest-path "$ROOT/core/Cargo.toml" >/dev/null 2>&1 || true
bash "$ROOT/scripts/patch-deps.sh"

build_one() {
  local abi="$1" target="$2" clang="$3"
  local linker="$TOOLCHAIN/$clang"
  [ -x "$linker" ] || { echo "缺少链接器 $linker" >&2; return 1; }
  local upper
  upper="$(echo "$target" | tr 'a-z-' 'A-Z_')"
  echo "--- $abi / $target"
  env "CARGO_TARGET_${upper}_LINKER=$linker" \
      "CC_${target}=$linker" \
      "AR_${target}=$TOOLCHAIN/llvm-ar" \
      cargo build --release --target "$target" --manifest-path "$ROOT/core/Cargo.toml"
  local so="$ROOT/core/target/$target/release/libmolan_core.so"
  [ -f "$so" ] || { echo "没产出 $so" >&2; return 1; }
  # 去符号表：静态分析少一半信息
  [ -x "$STRIP" ] && "$STRIP" --strip-unneeded "$so" || true
  ls -la "$so"
}

# 1) 核心 so
build_one arm64-v8a aarch64-linux-android "aarch64-linux-android${API}-clang"
build_one armeabi-v7a armv7-linux-androideabi "armv7a-linux-androideabi${API}-clang"

# 2) 加固层 so（加载器 + 虚拟机 + 环境检查）
for pair in "arm64-v8a aarch64-linux-android" "armeabi-v7a armv7-linux-androideabi"; do
  set -- $pair
  abi="$1"; target="$2"
  case "$target" in
    aarch64-linux-android) clang="aarch64-linux-android${API}-clang" ;;
    *) clang="armv7a-linux-androideabi${API}-clang" ;;
  esac
  upper="$(echo "$target" | tr 'a-z-' 'A-Z_')"
  echo "--- guard $abi"
  env "CARGO_TARGET_${upper}_LINKER=$TOOLCHAIN/$clang" \
      "CC_${target}=$TOOLCHAIN/$clang" \
      "AR_${target}=$TOOLCHAIN/llvm-ar" \
      cargo build --release --target "$target" --manifest-path "$GUARD/Cargo.toml"
  mkdir -p "$ROOT/packaging/android/jniLibs/$abi"
  cp "$GUARD/target/$target/release/libmolan_guard.so" \
     "$ROOT/packaging/android/jniLibs/$abi/libmolan_guard.so"
  [ -x "$STRIP" ] && "$STRIP" --strip-unneeded "$ROOT/packaging/android/jniLibs/$abi/libmolan_guard.so" || true
done

# 3) 打包核心 so -> .pak（两个 ABI 各一份，用 ABI 后缀区分）
mkdir -p "$ROOT/packaging/android/assets"
cargo run --release --quiet --manifest-path "$GUARD/Cargo.toml" -- \
  pack --in "$ROOT/core/target/aarch64-linux-android/release/libmolan_core.so" \
       --out "$ROOT/packaging/android/assets/molan_core-arm64-v8a.pak"
cargo run --release --quiet --manifest-path "$GUARD/Cargo.toml" -- \
  pack --in "$ROOT/core/target/armv7-linux-androideabi/release/libmolan_core.so" \
       --out "$ROOT/packaging/android/assets/molan_core-armeabi-v7a.pak"

# 4) 校验一遍（解出来要和原 so 字节一致）
for abi in arm64-v8a armeabi-v7a; do
  cargo run --release --quiet --manifest-path "$GUARD/Cargo.toml" -- \
    verify --in "$ROOT/packaging/android/assets/molan_core-$abi.pak"
done
echo "done：核心已加密，jniLibs 里只放加载器"
