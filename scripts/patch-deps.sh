#!/usr/bin/env bash
# 构建前修上游 crate 的 32 位 Android 编译错误。
#
# rustpython-vm 0.4.0 的 src/stdlib/io.rs:3991 直接比较：
#     if (status.st_mode & libc::S_IFMT) == libc::S_IFDIR
# 32 位 Android 的 `st_mode` 是 u32，而 libc 里 `S_IFMT` / `S_IFDIR` 是 u16，
# 于是 armeabi-v7a 上直接 mismatched types，编不过。上游（0.4.0）未修。
# 这里把两个常量显式转成 u32：64 位上 `as u32` 是空转，不改变行为。
#
# 幂等，且找不到源码就报错退出——宁可失败，也不要悄悄编出一个没打过补丁的包。
set -euo pipefail

CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
VER="rustpython-vm-0.4.0"
found=0
for f in "$CARGO_HOME_DIR"/registry/src/*/"$VER"/src/stdlib/io.rs; do
  [ -f "$f" ] || continue
  found=1
  if grep -q 'libc::S_IFMT as u32' "$f"; then
    echo "patch-deps: 已打过 $f"
    continue
  fi
  sed -i 's/(status\.st_mode & libc::S_IFMT) == libc::S_IFDIR/(status.st_mode \& (libc::S_IFMT as u32)) == (libc::S_IFDIR as u32)/' "$f"
  grep -q 'libc::S_IFMT as u32' "$f" || { echo "patch-deps: 打补丁失败 $f" >&2; exit 1; }
  echo "patch-deps: 已修 $f"
done
[ "$found" = 1 ] || { echo "patch-deps: 没找到 $VER 的源码，先 cargo fetch" >&2; exit 1; }
