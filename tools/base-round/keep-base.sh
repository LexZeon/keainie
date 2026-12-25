#!/bin/bash
# SPDX-License-Identifier: MIT
# 留一份底座，改完以后拿来比前后（ADR 0266 那一轮的流程改进）。底座运行时先在自己旁边找替身 ntdll.so、win32u.so、winemac.so，
# 没有才用编出来的那一份（OUT_DIR）：只拷 keainie-base 和 libbase_host.dylib 的话，旧底座用的是新编的替身，比不出差别
# （那一轮就是这样：改前改后查域名都成功，白查了一阵）。这里把替身也拷到旁边。
#
# 用法：tools/base-round/keep-base.sh <留到哪个文件夹>
#   CARGO_TARGET_DIR  编底座用的（默认 base/target），从 x86_64-apple-darwin/release 里拿
# 之后：TRY_BASE=<文件夹>/keainie-base tools/base-round/try.sh …
set -euo pipefail
to=${1:?用法：keep-base.sh <留到哪个文件夹>}
here=$(cd "$(dirname "$0")/../.." && pwd)
release=${CARGO_TARGET_DIR:-$here/base/target}/x86_64-apple-darwin/release
[ -x "$release/keainie-base" ] || { echo "没编过 release：$release/keainie-base" >&2; exit 1; }
# 编出来的替身在哪：就是编进 libbase_host.dylib 的 OUT_DIR（cargo 的目录布局各版不一样，编过几次还会有几个，照它最准）
out=$(strings -a "$release/libbase_host.dylib" | grep -oE '/[^[:space:]]*/build/base-host[^/]*(/[0-9a-f]+)?/out' | head -1)
[ -f "$out/ntdll.so" ] || { echo "找不到编出来的替身：${out:-libbase_host.dylib 里没有 OUT_DIR}/ntdll.so" >&2; exit 1; }
mkdir -p "$to"
cp "$release/keainie-base" "$release/libbase_host.dylib" "$out/ntdll.so" "$out/win32u.so" "$out/winemac.so" "$to/"
echo "留在 ${to}：keainie-base、libbase_host.dylib、替身 ntdll.so、win32u.so、winemac.so（替身来自 ${out}）"
