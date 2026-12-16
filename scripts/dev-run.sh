#!/usr/bin/env bash
# 本地起核心 + 客户端（桌面）
set -euo pipefail
cd "$(dirname "$0")/.."
( cd core && cargo run -- --proxy 127.0.0.1:9090 --api 127.0.0.1:9091 --data-dir ./data ) &
CORE_PID=$!
trap 'kill $CORE_PID 2>/dev/null || true' EXIT
sleep 2
cd app && flutter run -d "${1:-linux}"
