#!/bin/sh
# 用 mingw-w64 编译全屏探针（B80），输出到 target/fullscreen-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/fullscreen-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/fullscreen-probe-x86_64.exe" "$here/probe.c" -ld3d11 -ldxgi -ldxguid -luuid
ls -l "$out"
