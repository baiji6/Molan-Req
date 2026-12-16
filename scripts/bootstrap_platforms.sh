#!/usr/bin/env bash
# 生成各平台脚手架（android/ios/linux/macos/windows），不会覆盖 lib/ 与 test/。
set -euo pipefail
cd "$(dirname "$0")/../app"
flutter create --platforms=android,ios,linux,macos,windows --project-name rea_cross .
flutter pub get
