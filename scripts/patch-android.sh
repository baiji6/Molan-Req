#!/usr/bin/env bash
# 把 packaging/android 下的清单、原生代码、加密核心、加固 so 覆盖进
# CI 用 flutter create 生成的工程。
#
# 注意：jniLibs 里**只放** libmolan_guard.so，核心是 assets 里的 .pak 密文，
# 运行时由 guard 解密到私有目录再 dlopen —— 这就是 SO 加固的落地方式。
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP="$ROOT/app"
MAIN="$APP/android/app/src/main"

[ -d "$MAIN" ] || { echo "没有 $MAIN，先跑 flutter create" >&2; exit 1; }

cp "$ROOT/packaging/android/AndroidManifest.xml" "$MAIN/AndroidManifest.xml"
echo "manifest -> $MAIN/AndroidManifest.xml"

PKG="$(grep -oE 'namespace[[:space:]]*=[[:space:]]*"[^"]+"' "$APP/android/app/build.gradle.kts" | head -1 | sed 's/.*"\(.*\)"/\1/')"
[ -n "$PKG" ] || PKG="com.example.molan_req"
echo "namespace: $PKG"

KTDIR="$MAIN/kotlin/$(echo "$PKG" | tr '.' '/')"
mkdir -p "$KTDIR"
sed "s/^package __PACKAGE__/package $PKG/" "$ROOT/packaging/android/MainActivity.kt" > "$KTDIR/MainActivity.kt"
echo "MainActivity -> $KTDIR/MainActivity.kt"

# 1) 加固后的核心密文进 Flutter 资源。
#    一个 APK 只放自己那份，避免双 ABI 各背 5MB 别人的核心。
#    MOLAN_ABI 由 CI 指定（arm64-v8a / armeabi-v7a），不指定就放两个。
RUNTIME="$APP/assets/runtime"
rm -rf "$RUNTIME"
mkdir -p "$RUNTIME"
TARGETS="${MOLAN_ABI:-arm64-v8a armeabi-v7a}"
count_pak=0
for abi in $TARGETS; do
  pak="$ROOT/packaging/android/assets/molan_core-$abi.pak"
  if [ -f "$pak" ]; then
    cp "$pak" "$RUNTIME/molan_core-$abi.pak"
    count_pak=$((count_pak+1))
    echo "核心密文 $abi -> $(du -h "$RUNTIME/molan_core-$abi.pak" | cut -f1)"
  else
    echo "::error::缺少 $pak（先跑 scripts/build-android-core.sh）"
  fi
done
echo "assets/runtime: $count_pak 个加密核心"
[ "$count_pak" -ge 1 ] || { echo "核心密文缺失" >&2; exit 1; }

# 2) 加载器 so 进 jniLibs（核心 so 故意不放）
rm -rf "$MAIN/jniLibs"
count=0
for abi in arm64-v8a armeabi-v7a; do
  guard="$ROOT/packaging/android/jniLibs/$abi/libmolan_guard.so"
  if [ -f "$guard" ]; then
    mkdir -p "$MAIN/jniLibs/$abi"
    cp "$guard" "$MAIN/jniLibs/$abi/libmolan_guard.so"
    count=$((count+1))
  else
    echo "::error::缺少 $guard"
  fi
done
echo "jniLibs: $count 个 ABI（只有加载器）"
[ "$count" -eq 2 ] || { echo "加载器 so 不全" >&2; exit 1; }

# 3) R8 / 体积相关 Gradle 配置
GRADLE="$APP/android/app/build.gradle.kts"
if ! grep -q "molan-r8" "$GRADLE"; then
  python3 - "$GRADLE" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
# (a) release 打开 R8 + 资源压缩 + ABI 过滤
if 'isMinifyEnabled' not in s:
    s = s.replace("""buildTypes {""", """buildTypes {
        // molan-r8: 打开 R8 代码压缩/混淆 + 资源压缩，release 包体积能掉一截
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }""", 1)
# (b) 只出两个 ABI（Gradle 侧再兜一层，flutter 那边也限了）
if 'ndk {' not in s:
    s = s.replace("""android {""", """android {
    // molan-r8: 只要两个 ABI，别把 x86_64 打进来
    defaultConfig {
        ndk {
            abiFilters += listOf("arm64-v8a", "armeabi-v7a")
        }
    }""", 1)
open(p, 'w').write(s)
print("build.gradle.kts 已打补丁")
PY
else
  echo "build.gradle.kts 已打过补丁"
fi

# 4) proguard 规则：Flutter 嵌入层 + 我们的原生通道要留
RULES="$APP/android/app/proguard-rules.pro"
cat > "$RULES" <<'RULES'
# Flutter 嵌入层
-keep class io.flutter.** { *; }
-dontwarn io.flutter.**
# 我们的原生通道（MethodChannel 反射调用）
-keep class * extends io.flutter.embedding.android.FlutterActivity { *; }
# 加固层是 C 实现，R8 管不到；这里只是别被误删 JNI 名
-keepclasseswithmembernames class * { native <methods>; }
RULES
echo "proguard 规则 -> $RULES"
