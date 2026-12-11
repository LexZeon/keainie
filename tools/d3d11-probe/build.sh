#!/bin/sh
# 用 mingw-w64 编译 64 位和 32 位的探针，输出到 target/d3d11-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/d3d11-probe"
mkdir -p "$out"
for t in x86_64 i686; do
    "$t-w64-mingw32-gcc" -O2 -Wall -Wextra -o "$out/d3d11-probe-$t.exe" "$here/probe.c" -ld3d11 -ldxgi -ldxguid -luuid
done
ls -l "$out"
