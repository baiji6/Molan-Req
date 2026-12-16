#!/usr/bin/env bash
# 把最新 Node.js LTS 与 python-build-standalone 打进 deb 的运行时目录。
# 用法：bash scripts/fetch-runtimes.sh [目标目录]
set -euo pipefail

RT="${1:-packaging/deb/usr/lib/molan-req/runtime}"
mkdir -p "$RT"

# ---- Node.js：setup-node 已经装好，整个目录搬进来即可（自包含）----
NODE_BIN="$(command -v node)"
NODE_DIR="$(dirname "$(dirname "$NODE_BIN")")"
rm -rf "$RT/node"
cp -a "$NODE_DIR" "$RT/node"
echo "node  -> $("$RT/node/bin/node" --version)  ($(du -sh "$RT/node" | cut -f1))"

# ---- Python：python-build-standalone 的 install_only 构建，可重定位 ----
API="https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest"
URL="$(curl -sSL ${GH_TOKEN:+-H "Authorization: Bearer $GH_TOKEN"} "$API" | python3 - <<'PY'
import json, re, sys
d = json.load(sys.stdin)
pat = re.compile(r'cpython-(?P<ver>\d+\.\d+\.\d+)\+(?P<date>\d+)-x86_64-unknown-linux-gnu-install_only\.tar\.gz$')
cands = []
for a in d.get('assets', []):
    m = pat.match(a['name'])
    if m:
        ver = tuple(int(x) for x in m.group('ver').split('.'))
        cands.append((ver, int(m.group('date')), a['browser_download_url']))
cands.sort()
print(cands[-1][2] if cands else '')
PY
)"
[ -n "$URL" ] || { echo "没找到 python-build-standalone 资产" >&2; exit 1; }
echo "python url: $URL"
curl -sSL "$URL" -o /tmp/py.tar.gz
rm -rf "$RT/python"
mkdir -p "$RT/python"
tar -xzf /tmp/py.tar.gz -C "$RT/python" --strip-components=1
echo "python -> $("$RT/python/bin/python3" --version)  ($(du -sh "$RT/python" | cut -f1))"
