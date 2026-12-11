#!/bin/sh
# 编译 CPU 特性探针：Windows 64 位、32 位，和一个 macOS x86_64 版（直接在 Rosetta 下跑，对照用）。
# 输出到 target/cpu-probe/（不进 git）。
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/../../target/cpu-probe"
mkdir -p "$out"
x86_64-w64-mingw32-gcc -O2 -Wall -Wextra -Wno-parentheses -o "$out/cpu-probe-x86_64.exe" "$here/probe.c"
i686-w64-mingw32-gcc -O2 -Wall -Wextra -Wno-parentheses -msse2 -mfpmath=sse -o "$out/cpu-probe-i686.exe" "$here/probe.c"
clang -arch x86_64 -O2 -Wall -Wextra -Wno-parentheses -o "$out/cpu-probe-macos-x86_64" "$here/probe.c"
