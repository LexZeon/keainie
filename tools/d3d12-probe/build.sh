#!/bin/sh
# 用 mingw-w64 编 64 位的 D3D12 能力探针，输出到 target/d3d12-probe/（不进 git）。D3D12 只有 64 位的游戏要紧，先不编 32 位。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/d3d12-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/d3d12-probe-x86_64.exe" "$here/probe.c" -ld3d12 -ldxguid -luuid
ls -l "$out"
