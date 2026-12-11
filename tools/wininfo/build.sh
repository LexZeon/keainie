#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译列窗口工具（Windows 64 位），输出到 target/wininfo/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/wininfo"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/wininfo.exe" "$here/wininfo.c" -luser32
