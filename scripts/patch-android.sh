#!/usr/bin/env bash
# 把 packaging/android 下的清单与原生代码覆盖进 CI 用 flutter create 生成的工程，
# 并把编译好的 libmolan_core.so 放进 jniLibs。
# 用法：bash scripts/patch-android.sh   （在仓库根目录执行，需先 flutter create 出 app/android）
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/app"
MAIN="$APP/android/app/src/main"

[ -d "$MAIN" ] || { echo "没有 $MAIN，先跑 flutter create" >&2; exit 1; }

cp "$ROOT/packaging/android/AndroidManifest.xml" "$MAIN/AndroidManifest.xml"
echo "manifest -> $MAIN/AndroidManifest.xml"

# 命名空间从 build.gradle.kts 里读，避免和 flutter create 生成的不一致
PKG="$(grep -oE 'namespace[[:space:]]*=[[:space:]]*"[^"]+"' "$APP/android/app/build.gradle.kts" | head -1 | sed 's/.*"\(.*\)"/\1/')"
[ -n "$PKG" ] || PKG="com.example.molan_req"
echo "namespace: $PKG"

KTDIR="$MAIN/kotlin/$(echo "$PKG" | tr '.' '/')"
mkdir -p "$KTDIR"
sed "s/^package __PACKAGE__/package $PKG/" "$ROOT/packaging/android/MainActivity.kt" > "$KTDIR/MainActivity.kt"
echo "MainActivity -> $KTDIR/MainActivity.kt"

# 核心 so 落在 jniLibs，Gradle 会自动打进 APK
CIDIR="$ROOT/core/target"
count=0
for abi in arm64-v8a armeabi-v7a x86_64; do
  case "$abi" in
    arm64-v8a) t=aarch64-linux-android ;;
    armeabi-v7a) t=armv7-linux-androideabi ;;
    x86_64) t=x86_64-linux-android ;;
  esac
  so="$CIDIR/$t/release/libmolan_core.so"
  if [ -f "$so" ]; then
    mkdir -p "$MAIN/jniLibs/$abi"
    cp "$so" "$MAIN/jniLibs/$abi/libmolan_core.so"
    count=$((count+1))
  else
    echo "::warning::缺少 $so"
  fi
done
echo "jniLibs: $count 个 ABI"
[ "$count" -gt 0 ] || { echo "一个 ABI 都没有，APK 里不会带核心" >&2; exit 1; }
