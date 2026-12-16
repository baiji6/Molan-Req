#!/usr/bin/env bash
# 打 Android 安装包并签名（需要 Android SDK + JDK + Flutter）
# 用法：MOLAN_KEYSTORE=../sign/白姬9527.jks MOLAN_STOREPASS=... ./scripts/build_apk.sh
set -euo pipefail
cd "$(dirname "$0")/../app"

: "${MOLAN_KEYSTORE:?需要 MOLAN_KEYSTORE 指向 .jks}"
: "${MOLAN_STOREPASS:?需要 MOLAN_STOREPASS（密钥库口令，别写进仓库）}"
alias_name="${MOLAN_KEYALIAS:-白姬9527}"

[ -d android ] || flutter create --platforms=android --project-name molan_req .
flutter build apk --release

APK=build/app/outputs/flutter-apk/app-release-unsigned.apk
[ -f "$APK" ] || APK=build/app/outputs/flutter-apk/app-release.apk
BT=$(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V | tail -1)
"$BT/zipalign" -f 4 "$APK" build/app/outputs/flutter-apk/aligned.apk
"$BT/apksigner" sign --ks "$MOLAN_KEYSTORE" --ks-key-alias "$alias_name" \
  --ks-pass "env:MOLAN_STOREPASS" --key-pass "env:MOLAN_STOREPASS" \
  --out build/app/outputs/flutter-apk/molan-req-release.apk \
  build/app/outputs/flutter-apk/aligned.apk
"$BT/apksigner" verify --print-certs build/app/outputs/flutter-apk/molan-req-release.apk | head -5
echo "产物: app/build/app/outputs/flutter-apk/molan-req-release.apk"
