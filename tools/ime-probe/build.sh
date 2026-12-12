#!/bin/sh
# SPDX-License-Identifier: MIT
# 编译输入法探针（Windows 64 位和 32 位）和送按键的工具（macOS 原生），输出到 target/ime-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/ime-probe"
mkdir -p "$out"
for arch in x86_64 i686; do
    "$arch-w64-mingw32-gcc" -O2 -Wall -Wextra -municode -o "$out/ime-probe-$arch.exe" "$here/probe.c" -limm32 -lgdi32 -luser32
done
clang -fobjc-arc -O2 -Wall -Wextra -o "$out/ime-keys" "$here/ime-keys.m" -framework AppKit
