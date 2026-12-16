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
AUTH=()
if [ -n "${GH_TOKEN:-}" ]; then AUTH=(-H "Authorization: Bearer $GH_TOKEN"); fi

JSON=""
for i in 1 2 3; do
  JSON="$(curl -sSL --retry 3 --retry-delay 3 "${AUTH[@]}" \
    -H 'Accept: application/vnd.github+json' -H 'User-Agent: molan-req-ci' "$API" || true)"
  if printf '%s' "$JSON" | grep -q '"assets"'; then break; fi
  echo "第 $i 次取 Python 资产列表失败，重试…" >&2
  sleep 5
done

URL="$(printf '%s' "$JSON" | python3 -c '
import json, re, sys
raw = sys.stdin.read()
try:
    d = json.loads(raw)
except Exception:
    sys.exit(0)
pat = re.compile(r"cpython-(\d+\.\d+\.\d+)\+(\d+)-x86_64-unknown-linux-gnu-install_only\.tar\.gz$")
c = []
for a in d.get("assets", []):
    m = pat.match(a["name"])
    if m:
        c.append((tuple(int(x) for x in m.group(1).split(".")), int(m.group(2)), a["browser_download_url"]))
c.sort()
print(c[-1][2] if c else "")
')"

if [ -z "$URL" ]; then
  echo "没找到 python-build-standalone 资产（GitHub API 可能限流），本次 deb 不打包 Python" >&2
  echo "::warning::Python 运行时未打包"
  exit 0
fi

echo "python url: $URL"
curl -sSL --retry 3 "$URL" -o /tmp/py.tar.gz
rm -rf "$RT/python"
mkdir -p "$RT/python"
tar -xzf /tmp/py.tar.gz -C "$RT/python" --strip-components=1
echo "python -> $("$RT/python/bin/python3" --version)  ($(du -sh "$RT/python" | cut -f1))"
