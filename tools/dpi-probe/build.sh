#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译 DPI 探针（Windows 64 位），输出到 target/dpi-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/dpi-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Wno-cast-function-type -o "$out/dpi-probe.exe" "$here/probe.c" -lgdi32 -luser32
