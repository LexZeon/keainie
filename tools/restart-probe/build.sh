#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译重启探针（Windows 64 位、32 位），输出到 target/restart-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/restart-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/restart-probe-x86_64.exe" "$here/probe.c"
i686-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/restart-probe-i686.exe" "$here/probe.c"
