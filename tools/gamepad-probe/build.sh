#!/bin/sh
# 用 mingw-w64 编译手柄探针（B86），输出到 target/gamepad-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/gamepad-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -o "$out/gamepad-probe-x86_64.exe" "$here/probe.c" -ldinput8 -ldxguid -luuid -lhid -lsetupapi
ls -l "$out"
